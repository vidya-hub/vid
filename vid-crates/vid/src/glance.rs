//! What an article's cover shows: a picture from it, its first words, and how
//! long it takes to read.

use crate::app::{load_cover, save_cover};
use std::path::Path;
use vid_gfx::{Image, Rect};
use vid_sync::clean::{html, join, markdown, opening};
use vid_sync::file_name;
use vidpdf::{Book, Spot, Style};

/// The picture on a cover.
pub const PICTURE: (usize, usize) = (260, 156);
/// Larger files take too long, and too much memory, for a small picture.
const MOST_BYTES: u64 = 4 << 20;
/// Smaller ones are logos and dots.
const LEAST_BYTES: u64 = 2 << 10;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Glance {
    /// 0 if that is not known.
    pub words: u32,
    pub opening: String,
    pub picture: Option<Image>,
}

impl Glance {
    /// Looks into an article, or remembers what was seen the last time. `kept`
    /// is where that is, without its ending.
    pub fn of(folder: &Path, file: &str, kept: &Path) -> Glance {
        let (note, cover) = (kept.with_extension("glance"), kept.with_extension("cover"));
        if let Some((words, opening)) = std::fs::read_to_string(&note).ok().as_deref().and_then(|t| t.split_once('\n'))
        {
            return Glance {
                words: words.parse().unwrap_or(0),
                opening: opening.to_owned(),
                picture: load_cover(&cover),
            };
        }
        let glance = Glance::look(folder, file);
        // The note is written last, so if it is there, the picture is as well.
        // Without them everything is only looked up again.
        let kept = glance.picture.as_ref().map_or(Ok(()), |picture| save_cover(&cover, picture));
        let kept = kept.and_then(|()| std::fs::write(&note, format!("{}\n{}", glance.words, glance.opening)));
        if let Err(error) = kept {
            eprintln!("the cover of {file}: {error}");
        }
        glance
    }

    fn look(folder: &Path, file: &str) -> Glance {
        let Ok(bytes) = std::fs::read(folder.join(file)) else { return Glance::default() };
        let text = String::from_utf8_lossy(&bytes);
        let marked = file.to_lowercase().ends_with(".md");
        let article = if marked { markdown(&text, &|_| true) } else { html(&text, &|_| true) };
        let (words, opening) = opening(&article, marked);
        let inside = file.rsplit_once('/').map_or("", |(inside, _)| inside);
        // The article's own folder already has the Kindle's kind of name.
        let pictures = article.pictures.iter().filter_map(|name| {
            let name = name.split('/').map(|part| match part {
                "" | "." | ".." => Some(part.to_owned()),
                part => file_name(part),
            });
            Some(folder.join(join(inside, &name.collect::<Option<Vec<_>>>()?.join("/"))?))
        });
        Glance { words, opening, picture: pictures.take(6).find_map(|path| picture(&path)) }
    }
}

/// A picture file, cut to fit a cover. None if it is no good for one.
fn picture(path: &Path) -> Option<Image> {
    // Drawings in SVG are nearly always logos.
    if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("svg")) {
        return None;
    }
    let bytes = path.metadata().ok()?.len();
    if !(LEAST_BYTES..=MOST_BYTES).contains(&bytes) {
        return None;
    }
    const SIDE: usize = 640;
    let mut file = Book::open(path, None, SIDE as u32, SIDE as u32, &Style::default()).ok()?;
    let page = Image::new(SIDE, SIDE, file.draw(Spot::default()).ok()?);
    let page = page.crop(inked(&page)?);
    // Much wider or taller than a cover leaves too little of it.
    (page.width >= PICTURE.0 && page.height * 2 >= PICTURE.1).then(|| page.filled(PICTURE.0, PICTURE.1))
}

/// The part of a page that is not white.
fn inked(page: &Image) -> Option<Rect> {
    const PAPER: u8 = 248;
    let (mut left, mut top, mut right, mut bottom) = (page.width, page.height, 0, 0);
    for (y, row) in page.pixels.chunks_exact(page.width).enumerate() {
        let Some(first) = row.iter().position(|&pixel| pixel < PAPER) else { continue };
        let last = row.iter().rposition(|&pixel| pixel < PAPER).unwrap_or(first);
        (left, right, top, bottom) = (left.min(first), right.max(last + 1), top.min(y), y + 1);
    }
    (right > left).then(|| Rect::new(left as i32, top as i32, (right - left) as i32, (bottom - top) as i32))
}
