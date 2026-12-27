//! What the library knows about a book.

use std::path::Path;
use vid_gfx::{Image, Rect};
use vidpdf::{Book, Entry, Result, Spot, Style, View};

#[derive(Default)]
pub struct Card {
    pub title: String,
    pub author: String,
    /// None when the book has no picture on its first page.
    pub cover: Option<Image>,
}

/// A title for a book that does not give one.
pub fn file_title(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().replace(['-', '_'], " ")
}

pub const COVER: (usize, usize) = (420, 620);

impl Card {
    pub fn read(path: &Path, width: u32, height: u32) -> Result<Card> {
        let mut book = Book::open(path, None, width, height, &Style::default())?;
        let title = Some(book.title()).filter(|title| !title.is_empty()).unwrap_or_else(|| file_title(path));
        let page = book.draw(Spot::default()).map(|page| Image::new(width as usize, height as usize, page));
        Ok(Card { title, author: tidy_author(&book.author()), cover: page.ok().and_then(cover) })
    }
}

/// The picture on a book's first page as large as the screen allows, if it has one.
pub fn front(path: &Path, width: u32, height: u32) -> Result<Option<Image>> {
    let style = Style { margin: 0, ..Style::default() };
    let page = Book::open(path, None, width, height, &style)?.draw(Spot::default())?;
    let page = Image::new(width as usize, height as usize, page);
    Ok(picture_on(&page).map(|area| page.crop(area)))
}

/// How many lines at each of two sides are blank.
fn blank(lines: usize, is_blank: impl Fn(usize) -> bool) -> usize {
    let first = (0..lines).take_while(|&line| is_blank(line)).count();
    first.min((0..lines).rev().take_while(|&line| is_blank(line)).count())
}

/// A photo that fills the screen. What does not fit is left out at two sides.
pub fn photo(path: &Path, width: u32, height: u32) -> Result<Image> {
    let mut book = Book::open(path, None, width, height, &Style::default())?;
    let (w, h) = (width as usize, height as usize);
    let mut page = book.draw(Spot::default())?;
    // It was fitted onto white paper, so one side touches the screen's edges.
    let above = blank(h, |y| page[y * w..][..w].iter().all(|&grey| grey == 255));
    let beside = blank(w, |x| page.iter().skip(x).step_by(w).all(|&grey| grey == 255));
    let (inside_w, inside_h) = (w - 2 * beside.min(w / 2 - 1), h - 2 * above.min(h / 2 - 1));
    let grow = (w as f32 / inside_w as f32).max(h as f32 / inside_h as f32);
    // White on all sides belongs to the picture. A very wide one is shown whole.
    if above.min(beside) == 0 && grow > 1.0 && grow <= 2.2 {
        let percent = (grow * 100.0).ceil() as u32;
        let over = |size: u32| (size * (percent - 100) / 200) as i32;
        book.view(View { percent, x: over(width), y: over(height) });
        page = book.draw(Spot::default())?;
    }
    Ok(Image::new(w, h, page))
}

/// The name of a line of the contents, with the part of the book it belongs to
/// when its own name is only a number: ("Chapter XIV", "Book Six: 1808 - 10").
pub fn chapter_name(book: &str, contents: &[Entry], at: Option<usize>) -> (String, String) {
    let Some(at) = at else { return Default::default() };
    let kind = first_word(&contents[at].title);
    let numbered = ["chapter", "canto", "section"].contains(&kind.as_str());
    let part = contents[..at].iter().rev().find(|before| first_word(&before.title) != kind);
    let part = part.filter(|_| numbered).map_or(String::new(), |part| line_name(book, part));
    (line_name(book, &contents[at]), part)
}

/// A line of the contents without the book's own title or shouting capitals.
pub fn line_name(book: &str, entry: &Entry) -> String {
    let title = &entry.title;
    let rest = title.strip_prefix(book).map(|rest| rest.trim_start_matches(['/', ':', ' ']));
    calm(rest.filter(|rest| !rest.is_empty()).unwrap_or(title))
}

fn first_word(title: &str) -> String {
    title.split_whitespace().next().unwrap_or_default().to_lowercase()
}

/// "CHAPTER XIV" becomes "Chapter XIV". Titles with small letters are kept.
fn calm(title: &str) -> String {
    if title.chars().any(char::is_lowercase) {
        return title.to_owned();
    }
    let numeral = |word: &str| word.chars().all(|letter| "IVXLC".contains(letter));
    let calmed = title.split(' ').map(|word| {
        let mut letters = word.chars();
        match letters.next() {
            Some(first) if !numeral(word) => first.to_string() + &letters.as_str().to_lowercase(),
            _ => word.to_owned(),
        }
    });
    calmed.collect::<Vec<_>>().join(" ")
}

/// The picture on a book's first page, or None if that page is mostly paper.
fn cover(page: Image) -> Option<Image> {
    Some(page.crop(picture_on(&page)?).fitted(COVER.0, COVER.1))
}

/// Where that picture is on the page.
fn picture_on(page: &Image) -> Option<Rect> {
    const PAPER: u8 = 235;
    let (mut left, mut top, mut right, mut bottom) = (page.width, page.height, 0, 0);
    let mut dark = 0;
    for (y, row) in page.pixels.chunks_exact(page.width).enumerate() {
        // Single specks do not count, or a dusty scan would keep its margins.
        if row.iter().filter(|&&pixel| pixel < PAPER).count() < page.width / 50 {
            continue;
        }
        (top, bottom) = (top.min(y), y + 1);
        for (x, _) in row.iter().enumerate().filter(|(_, pixel)| **pixel < PAPER) {
            (left, right) = (left.min(x), right.max(x + 1));
            dark += 1;
        }
    }
    if dark * 5 < page.width * page.height {
        return None;
    }
    Some(Rect::new(left as i32, top as i32, (right - left) as i32, (bottom - top) as i32))
}

/// "Carroll, Lewis, 1832-1898; Gregg, Georgie" becomes "Lewis Carroll".
fn tidy_author(author: &str) -> String {
    let first = author.split(';').next().unwrap_or_default();
    let parts: Vec<&str> = first
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty() && !part.chars().any(|letter| letter.is_ascii_digit()))
        .collect();
    match parts[..] {
        [family, given] => format!("{given} {family}"),
        _ => parts.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_style_author_names_are_tidied() {
        assert_eq!(tidy_author("Carroll, Lewis, 1832-1898; Gregg, Georgie"), "Lewis Carroll");
        assert_eq!(tidy_author("graf Leo Tolstoy"), "graf Leo Tolstoy");
        assert_eq!(tidy_author("గురజాడ అప్పారావు"), "గురజాడ అప్పారావు");
        assert_eq!(tidy_author(""), "");
    }

    #[test]
    fn chapters_say_which_part_they_are_in() {
        let entry = |title: &str, chapter| Entry {
            depth: 0,
            title: title.into(),
            spot: Spot { chapter, page: 0 },
            link: String::new(),
        };
        let contents = [
            entry("BOOK ONE: 1805", 1),
            entry("CHAPTER I", 1),
            entry("CHAPTER II", 2),
            entry("BOOK TWO: 1805", 3),
            entry("CHAPTER XIV", 9),
        ];
        let name = |at| chapter_name("War and Peace", &contents, at);
        assert_eq!(name(None), (String::new(), String::new()));
        assert_eq!(name(Some(2)), ("Chapter II".into(), "Book One: 1805".into()));
        assert_eq!(name(Some(3)), ("Book Two: 1805".into(), String::new()));
        assert_eq!(name(Some(4)), ("Chapter XIV".into(), "Book Two: 1805".into()));
        let title = "కన్యాశుల్కము (తొలికూర్పు)";
        assert_eq!(line_name(title, &entry("కన్యాశుల్కము (తొలికూర్పు)/ప్రథమాంకము", 0)), "ప్రథమాంకము");
        assert_eq!(line_name(title, &entry(title, 0)), title);
    }

    #[test]
    fn only_picture_pages_become_covers() {
        let mut page = Image::new(1072, 1448, vec![255; 1072 * 1448]);
        assert!(cover(page.clone()).is_none());
        for row in page.pixels.as_chunks_mut::<1072>().0.iter_mut().skip(100).take(1200) {
            row[136..936].fill(40);
        }
        let cover = cover(page).unwrap();
        assert_eq!((cover.width, cover.height), (413, 620));
        assert!(cover.pixels.iter().all(|&pixel| pixel == 40));
    }
}
