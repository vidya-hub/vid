//! Shaped text. Letters missing from a font, such as those of India, come from another.

use crate::{Canvas, Image};
use ab_glyph_rasterizer::{Point, Rasterizer, point};
use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder};
use rustybuzz::{Direction, Face, Script, ShapePlan, UnicodeBuffer};
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    /// Titles and anything from a book.
    Serif,
    /// Labels and numbers.
    Sans,
    /// Every letter is as wide as the others, for the Terminal.
    Mono = 3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub font: Font,
    /// Height of the letters' design square in pixels.
    pub size: f32,
    pub grey: u8,
}

/// Those of [`Font`], and one for every other alphabet.
const FONTS: [&[u8]; 15] = [
    include_bytes!("../../../vid-fonts/NotoSerif-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSans-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifTelugu-Regular.otf"),
    include_bytes!("../../../vid-fonts/Go-Mono.ttf"),
    include_bytes!("../../../vid-fonts/NotoSerifDevanagari-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifBengali-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifGurmukhi-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifGujarati-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifOriya-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifTamil-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifKannada-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSerifMalayalam-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoNaskhArabic-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSansMeeteiMayek-Regular.otf"),
    include_bytes!("../../../vid-fonts/NotoSansOlChiki-Regular.otf"),
];

/// The font for an alphabet of India, by the letter's place in Unicode.
fn alphabet(letter: char) -> Option<usize> {
    Some(match letter {
        '\u{900}'..='\u{97f}' | '\u{1cd0}'..='\u{1cff}' | '\u{a8e0}'..='\u{a8ff}' => 4,
        '\u{980}'..='\u{9ff}' => 5,
        '\u{a00}'..='\u{a7f}' => 6,
        '\u{a80}'..='\u{aff}' => 7,
        '\u{b00}'..='\u{b7f}' => 8,
        '\u{b80}'..='\u{bff}' => 9,
        '\u{c00}'..='\u{c7f}' => 2,
        '\u{c80}'..='\u{cff}' => 10,
        '\u{d00}'..='\u{d7f}' => 11,
        '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}' => 12,
        '\u{aae0}'..='\u{aaff}' | '\u{abc0}'..='\u{abff}' => 13,
        '\u{1c50}'..='\u{1c7f}' => 14,
        _ => return None,
    })
}

/// Read when the first letter needs it: most titles need only one or two of them.
#[derive(Default)]
struct Faces([OnceCell<Face<'static>>; FONTS.len()]);

impl Faces {
    fn get(&self, font: usize) -> &Face<'static> {
        self.0[font].get_or_init(|| Face::from_slice(FONTS[font], 0).expect("the built-in fonts are valid"))
    }
}

/// Text in one font and one direction.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    start: usize,
    end: usize,
    font: usize,
    /// How deep it is inside parts of the other direction. Odd ones go from right to left.
    level: u8,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    Right,
    /// Urdu, Sindhi and Kashmiri.
    Left,
    /// Goes to the right, and stays among the words before it.
    Number,
}

/// None for spaces and signs, which go along with what is around them.
fn way(letter: char) -> Option<Way> {
    match letter {
        '0'..='9' | '\u{660}'..='\u{669}' | '\u{6f0}'..='\u{6f9}' => Some(Way::Number),
        _ if alphabet(letter) == Some(12) => Some(Way::Left),
        _ => letter.is_alphanumeric().then_some(Way::Right),
    }
}

fn turns(text: &str) -> bool {
    text.chars().any(|letter| way(letter) == Some(Way::Left))
}

struct Glyph {
    mask: Vec<u8>,
    width: usize,
    /// From the pen to the top left of the mask.
    left: i32,
    top: i32,
}

/// One shaped letter group: which font, which glyph, and where.
struct Placed {
    font: usize,
    glyph: u16,
    x: f32,
    y: f32,
    /// Where the letters before it end.
    pen: f32,
    /// Where its text starts, for cutting between letter groups.
    start: usize,
}

/// Letters of a line, and how long it is.
type Line = Rc<(Vec<Placed>, f32)>;

/// Lines by font and size, and then by their text.
type Lines = HashMap<(usize, u32), HashMap<Box<str>, Line>>;

/// Lines kept, and dots of finished pictures. Then all are forgotten and made
/// again, which is simpler than knowing which are old.
const LINES: usize = 3000;
const DOTS: usize = 12 << 20;

/// The fonts, with every letter drawn so far kept for reuse.
pub struct Type {
    fonts: Faces,
    glyphs: HashMap<(usize, u16, u32), Glyph>,
    /// How each font shapes each script, which takes long to find out.
    plans: RefCell<HashMap<(usize, Script, bool), ShapePlan>>,
    /// The same words are on the screen again after almost every touch.
    lines: RefCell<Lines>,
    lines_kept: Cell<usize>,
    /// Covers and other things that take long to draw, by what they show.
    finished: HashMap<u64, Image>,
    dots: usize,
}

impl Default for Type {
    fn default() -> Self {
        Type::new()
    }
}

impl Type {
    pub fn new() -> Type {
        Type {
            fonts: Faces::default(),
            glyphs: HashMap::new(),
            plans: RefCell::default(),
            lines: RefCell::default(),
            lines_kept: Cell::new(0),
            finished: HashMap::new(),
            dots: 0,
        }
    }

    /// Splits text by the font that has its letters, and by direction, in the order in
    /// which the parts stand from left to right.
    fn runs(&self, text: &str, main: usize) -> Vec<Run> {
        let has = |font: usize, letter: char| self.fonts.get(font).glyph_index(letter).is_some();
        let turns = turns(text);
        let first = text.chars().filter_map(way).find(|&way| way != Way::Number);
        let whole = u8::from(turns && first == Some(Way::Left));
        let mut runs: Vec<Run> = Vec::new();
        // The last letter went to the left.
        let mut left = whole == 1;
        let mut level = whole;
        for (at, letter) in text.char_indices() {
            let end = at + letter.len_utf8();
            if turns {
                level = match way(letter) {
                    Some(Way::Left) => 1,
                    Some(Way::Right) => 2 * whole,
                    Some(Way::Number) => {
                        if left {
                            2
                        } else {
                            2 * whole
                        }
                    }
                    None => match text[end..].chars().find_map(way) {
                        Some(Way::Left | Way::Number) if left => 1,
                        Some(Way::Right | Way::Number) if !left => 2 * whole,
                        _ => whole,
                    },
                };
                left = match way(letter) {
                    Some(Way::Left) => true,
                    Some(Way::Right) => false,
                    _ => left,
                };
            }
            // Marks and joiners stay with the letters before them, or shaping would break,
            // and so do spaces and the full stop that several alphabets share.
            let joins = matches!(letter, '\u{200c}' | '\u{200d}') || letter.is_whitespace();
            let shared = matches!(letter, '।' | '॥');
            let font = match runs.last() {
                Some(run) if joins || shared && has(run.font, letter) => run.font,
                _ if has(main, letter) => main,
                _ => alphabet(letter).filter(|&font| has(font, letter)).unwrap_or(main),
            };
            match runs.last_mut() {
                Some(run) if run.font == font && run.level == level => run.end = end,
                _ => runs.push(Run { start: at, end, font, level }),
            }
        }
        for deep in [2, 1] {
            for part in runs.chunk_by_mut(|a, b| (a.level >= deep) == (b.level >= deep)) {
                if part[0].level >= deep {
                    part.reverse();
                }
            }
        }
        runs
    }

    /// Something drawn before, or None if it has to be drawn now.
    pub fn finished(&self, what: u64) -> Option<&Image> {
        self.finished.get(&what)
    }

    pub fn finish(&mut self, what: u64, image: Image) {
        self.dots += image.pixels.len();
        if self.dots > DOTS {
            self.finished.clear();
            self.dots = image.pixels.len();
        }
        self.finished.insert(what, image);
    }

    fn shape(&self, text: &str, style: Style) -> Line {
        let kind = (style.font as usize, style.size.to_bits());
        if let Some(line) = self.lines.borrow().get(&kind).and_then(|lines| lines.get(text)) {
            return Rc::clone(line);
        }
        let line = Rc::new(self.shape_now(text, style));
        // A whole book in one line is not worth keeping.
        if text.len() < 400 {
            let mut lines = self.lines.borrow_mut();
            if self.lines_kept.get() >= LINES {
                lines.clear();
                self.lines_kept.set(0);
            }
            lines.entry(kind).or_default().insert(text.into(), Rc::clone(&line));
            self.lines_kept.set(self.lines_kept.get() + 1);
        }
        line
    }

    fn shape_now(&self, text: &str, style: Style) -> (Vec<Placed>, f32) {
        let runs = self.runs(text, style.font as usize);
        let mut placed = Vec::new();
        let mut pen = 0.0;
        for Run { start, end, font, level } in runs {
            let leftwards = level == 1;
            let face = self.fonts.get(font);
            let scale = style.size / face.units_per_em() as f32;
            let mut buffer = UnicodeBuffer::new();
            buffer.push_str(&text[start..end]);
            buffer.guess_segment_properties();
            let direction = if leftwards { Direction::RightToLeft } else { Direction::LeftToRight };
            buffer.set_direction(direction);
            let script = buffer.script();
            let mut plans = self.plans.borrow_mut();
            let plan = plans
                .entry((font, script, leftwards))
                .or_insert_with(|| ShapePlan::new(face, direction, Some(script), None, &[]));
            let shaped = rustybuzz::shape_with_plan(face, plan, buffer);
            for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
                placed.push(Placed {
                    font,
                    glyph: info.glyph_id as u16,
                    x: pen + position.x_offset as f32 * scale,
                    y: position.y_offset as f32 * scale,
                    pen,
                    start: start + info.cluster as usize,
                });
                pen += position.x_advance as f32 * scale;
            }
        }
        (placed, pen)
    }

    pub fn width(&self, text: &str, style: Style) -> i32 {
        self.shape(text, style).1.ceil() as i32
    }

    /// Draws one line with its baseline at `y`; returns its width.
    pub fn draw(&mut self, canvas: &mut Canvas, x: i32, y: i32, text: &str, style: Style) -> i32 {
        let line = self.shape(text, style);
        let (placed, width) = &*line;
        for item in placed {
            let face = self.fonts.get(item.font);
            let key = (item.font, item.glyph, style.size.to_bits());
            let glyph = self.glyphs.entry(key).or_insert_with(|| outline(face, item.glyph, style.size));
            let (x, y) = (x + item.x.round() as i32 + glyph.left, y - item.y.round() as i32 + glyph.top);
            canvas.stamp(&glyph.mask, glyph.width, x, y, style.grey);
        }
        width.ceil() as i32
    }

    /// Cuts text to `width`, ending in … when something is left out.
    pub fn shorten(&self, text: &str, style: Style, width: i32) -> String {
        let line = self.shape(text, style);
        let (placed, full) = &*line;
        if *full <= width as f32 {
            return text.to_owned();
        }
        if turns(text) {
            // Its letters do not stand in the order in which they are read.
            let cuts: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
            let cut = |at: usize| format!("{}…", text[..at].trim_end());
            let fits = cuts.partition_point(|&at| self.shape_now(&cut(at), style).1 <= width as f32);
            return cut(cuts[fits.saturating_sub(1)]);
        }
        let room = width as f32 - self.shape("…", style).1;
        let cut = placed.iter().filter(|item| item.x <= room).map(|item| item.start).max().unwrap_or(0);
        format!("{}…", text[..cut].trim_end())
    }

    /// Breaks text into at most `most` lines no wider than `width`.
    pub fn wrap(&self, text: &str, style: Style, width: i32, most: usize) -> Vec<String> {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() || most == 0 {
            return Vec::new();
        }
        if turns(&text) {
            return self.wrap_words(&text, style, width, most);
        }
        // Measured once as a whole, because measuring every line again for
        // each word takes too long for long texts.
        let line = self.shape(&text, style);
        let (placed, full) = (&line.0, line.1);
        let mut pens = placed.iter().map(|item| (item.start, item.pen)).peekable();
        let space = self.shape(" ", style).1;
        let ends = text.match_indices(' ').map(|(at, _)| at).chain([text.len()]);
        let mut lines: Vec<String> = Vec::new();
        // Where the line starts, and the last word that fits ends.
        let (mut from, mut left) = (0, 0.0);
        let mut fits: Option<(usize, f32)> = None;
        for end in ends {
            while pens.next_if(|&(start, _)| start < end).is_some() {}
            let right = if end == text.len() { full } else { pens.peek().map_or(full, |&(_, pen)| pen) };
            if let Some((last, _)) = fits.filter(|_| right - left > width as f32) {
                if lines.len() + 1 == most {
                    break;
                }
                let line = &text[from..last];
                // Only a word on its own can be too wide.
                lines.push(if line.contains(' ') { line.to_owned() } else { self.shorten(line, style, width) });
                from = last + 1;
                // The space between them belongs to neither line.
                left = fits.map_or(0.0, |(_, pen)| pen) + space;
            }
            fits = Some((end, right));
        }
        lines.push(self.shorten(&text[from..], style, width));
        lines
    }

    /// Word by word, for text that goes both ways.
    fn wrap_words(&self, text: &str, style: Style, width: i32, most: usize) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let (mut from, mut fits) = (0, None);
        for end in text.match_indices(' ').map(|(at, _)| at).chain([text.len()]) {
            if let Some(last) = fits.filter(|_| self.shape_now(&text[from..end], style).1 > width as f32) {
                if lines.len() + 1 == most {
                    break;
                }
                lines.push(self.shorten(&text[from..last], style, width));
                from = last + 1;
            }
            fits = Some(end);
        }
        lines.push(self.shorten(&text[from..], style, width));
        lines
    }
}

fn outline(face: &Face, glyph: u16, size: f32) -> Glyph {
    let scale = size / face.units_per_em() as f32;
    let empty = Glyph { mask: Vec::new(), width: 0, left: 0, top: 0 };
    let Some(bounds) = face.glyph_bounding_box(GlyphId(glyph)) else { return empty };
    let left = (bounds.x_min as f32 * scale).floor() - 1.0;
    let top = (-bounds.y_max as f32 * scale).floor() - 1.0;
    let width = (bounds.x_max as f32 * scale - left).ceil() as usize + 2;
    let height = (-bounds.y_min as f32 * scale - top).ceil() as usize + 2;
    let mut pen =
        Pen { shape: Rasterizer::new(width, height), scale, left, top, start: point(0.0, 0.0), at: point(0.0, 0.0) };
    if face.outline_glyph(GlyphId(glyph), &mut pen).is_none() {
        return empty;
    }
    let mut mask = vec![0u8; width * height];
    pen.shape.for_each_pixel(|i, amount| mask[i] = (crisp(amount) * 255.0).round() as u8);
    Glyph { mask, width, left: left as i32, top: top as i32 }
}

/// Darkens the edges of letters and drops their faintest fringe. E-ink shows
/// light greys as a blur around thin strokes. Takes and gives ink from 0 to 1.
pub fn crisp(ink: f32) -> f32 {
    (ink * 1.7 - 0.1).clamp(0.0, 1.0)
}

struct Pen {
    shape: Rasterizer,
    scale: f32,
    left: f32,
    top: f32,
    start: Point,
    at: Point,
}

impl Pen {
    fn place(&self, x: f32, y: f32) -> Point {
        point(x * self.scale - self.left, -y * self.scale - self.top)
    }
}

impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = self.place(x, y);
        self.start = self.at;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.place(x, y);
        self.shape.draw_line(self.at, to);
        self.at = to;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let to = self.place(x, y);
        self.shape.draw_quad(self.at, self.place(x1, y1), to);
        self.at = to;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let to = self.place(x, y);
        self.shape.draw_cubic(self.at, self.place(x1, y1), self.place(x2, y2), to);
        self.at = to;
    }

    fn close(&mut self) {
        self.shape.draw_line(self.at, self.start);
        self.at = self.start;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TITLE: Style = Style { font: Font::Serif, size: 60.0, grey: 0 };

    #[test]
    fn telugu_is_shaped_not_spelled_out() {
        let text = Type::new();
        // క + ్ + ష is one joined letter, so it takes far less room than its parts.
        let joined = &text.shape("క్ష", TITLE).0;
        assert!(joined.iter().all(|item| item.font == 2 && item.glyph != 0));
        assert!(joined.len() < 3, "{} glyphs", joined.len());
        // Mixed text uses both fonts and has no missing letters.
        let mixed = &text.shape("Vid కన్యాశుల్కము 1895", TITLE).0;
        assert!(mixed.iter().any(|item| item.font == 2) && mixed.iter().any(|item| item.font == 0));
        assert!(mixed.iter().all(|item| item.glyph != 0));
    }

    #[test]
    fn every_alphabet_of_india_is_joined() {
        let text = Type::new();
        // A word of each with joined letters, and the most signs that may take.
        for (word, font, most) in [
            ("क्षत्रिय", 4, 5),
            ("ক্ষমা", 5, 3),
            ("ਪ੍ਰੇਮ", 6, 4),
            ("ક્ષમા", 7, 3),
            ("କ୍ଷମା", 8, 3),
            ("ஸ்ரீ", 9, 1),
            ("క్షమ", 2, 2),
            ("ಕ್ಷಮೆ", 10, 3),
            ("ക്ഷമ", 11, 2),
            ("کتاب", 12, 4),
            ("ꯃꯤꯇꯩ", 13, 4),
            ("ᱥᱟᱱᱛᱟᱲᱤ", 14, 7),
        ] {
            for font_asked in [Font::Serif, Font::Sans] {
                let placed = &text.shape(word, Style { font: font_asked, ..TITLE }).0;
                assert!(placed.iter().all(|item| item.font == font && item.glyph != 0), "{word}");
                assert!(placed.len() <= most, "{word}: {} signs", placed.len());
            }
        }
        // The full stop that they share does not come from another font.
        assert!(text.shape("বাংলা। गल्प।", TITLE).0.iter().all(|item| item.glyph != 0));
    }

    #[test]
    fn urdu_goes_from_right_to_left() {
        let text = Type::new();
        let order = |line: &str| -> Vec<String> {
            text.runs(line, 0).iter().map(|run| line[run.start..run.end].trim().to_owned()).collect()
        };
        assert_eq!(order("اردو vid کتاب"), ["کتاب", "", "vid", "اردو"]);
        assert_eq!(order("vid اردو 12 کتاب end"), ["vid", "کتاب", "", "12", "اردو", "", "end"]);
        assert_eq!(order("War and Peace"), ["War and Peace"]);
        // The first letter is the one furthest to the right.
        let placed = &text.shape("اردو", TITLE).0;
        assert_eq!((placed[0].start, placed.last().unwrap().start), (6, 0));
        let long = "اردو کی ایک بہت لمبی کہانی جو vid پر 2026 میں پڑھی گئی اور سب کو پسند آئی";
        let lines = text.wrap(long, TITLE, 480, 9);
        assert!(lines.len() > 2 && lines.join(" ") == long, "{lines:?}");
        assert!(lines.iter().all(|line| text.width(line, TITLE) <= 480));
        let short = text.shorten(long, TITLE, 480);
        assert!(short.ends_with('…') && (400..=480).contains(&text.width(&short, TITLE)), "{short}");
        assert_eq!(text.wrap(long, TITLE, 480, 2).len(), 2);
    }

    #[test]
    fn long_text_is_wrapped_and_shortened() {
        let text = Type::new();
        let long = "కన్యాశుల్కము మొదటి కూర్పు and a rather long English subtitle after it";
        let lines = text.wrap(long, TITLE, 480, 3);
        assert_eq!(lines.len(), 3);
        assert!(lines[2].ends_with('…'));
        assert!(lines.iter().all(|line| text.width(line, TITLE) <= 480), "{lines:?}");
        assert_eq!(text.wrap("Short", TITLE, 480, 3), ["Short"]);
        assert!(text.wrap("  ", TITLE, 480, 3).is_empty());
        assert!(text.width(&text.shorten("Unbreakableword", TITLE, 200), TITLE) <= 200);
    }

    #[test]
    fn lines_are_full_and_lose_nothing() {
        let text = Type::new();
        let words = [
            "To",
            "కన్యాశుల్కము",
            "AVATAR,",
            "a",
            "Wide",
            "\u{201c}quoted\u{201d}",
            "1895.",
            "f",
            "Unbreakablewordthatislong",
        ];
        let long: Vec<&str> = (0..900).map(|i| words[(i * i / 3 + i) % words.len()]).collect();
        for width in [90, 300, 928] {
            let lines = text.wrap(&long.join("  "), TITLE, width, usize::MAX);
            if width > 700 {
                assert_eq!(lines.join(" "), long.join(" "));
            }
            for (i, line) in lines.iter().enumerate() {
                // Cut words lose the kerning with the next letter.
                let spare = if line.ends_with('…') { 9 } else { 1 };
                assert!(text.width(line, TITLE) <= width + spare, "{line}");
                let next = lines.get(i + 1).and_then(|next| next.split(' ').next()).filter(|next| !next.ends_with('…'));
                if let Some(next) = next {
                    assert!(text.width(&format!("{line} {next}"), TITLE) >= width - 1, "{line} could take {next}");
                }
            }
        }
    }

    #[test]
    fn ink_lands_on_the_canvas() {
        let mut canvas = Canvas::new(300, 100);
        let width = Type::new().draw(&mut canvas, 10, 70, "అ vid", TITLE);
        assert!(width > 100 && width < 290);
        assert!(canvas.pixels.iter().filter(|&&p| p < 64).count() > 500);
    }
}
