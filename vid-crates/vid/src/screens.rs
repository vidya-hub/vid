//! Every screen, drawn from plain data. Each leaves behind the areas that can be touched.

use crate::book::Card;
use crate::glance::{Glance, PICTURE};
use crate::library::{BELOW, in_words, main_button, notes_in_words, nothing_left, switch, top as library_top};
use crate::motif;
use crate::search::Search;
use crate::settings::slider;
use crate::shelf::{NoteShelf, Shelf, Tab};
use crate::storage::size;
use crate::ui::{Action, BAR, EDGE, HEIGHT, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use std::sync::Arc;
use vid_gfx::{BLACK, LINE, Rect, SOFT, Style, WHITE};
use vid_reader::{Found, Hit, MOST_HITS};
use vidpdf::Place;

/// A book and where the reader is in it.
#[derive(Default)]
pub struct Reading {
    pub id: i64,
    pub file: String,
    /// The version of the file.
    pub stamp: String,
    pub article: bool,
    pub place: Place,
    pub card: Card,
    /// From 0 to 1; None if it has not been opened yet.
    pub part: Option<f32>,
    pub chapter: String,
    /// The larger part the chapter belongs to, if it needs saying.
    pub within: String,
}

impl Reading {
    /// "Book Six: 1808 - 10, Chapter XIV"
    pub fn whole_place(&self) -> String {
        if self.within.is_empty() { self.chapter.clone() } else { format!("{}, {}", self.within, self.chapter) }
    }

    /// Without what stands in brackets, such as the edition.
    pub fn short_title(&self) -> &str {
        self.card.title.split(" (").next().unwrap_or_default()
    }

    pub fn stage(&self) -> Stage {
        match self.part {
            None => Stage::New,
            Some(part) if part >= 0.995 => Stage::Finished,
            Some(_) => Stage::Started,
        }
    }

    pub fn status(&self) -> String {
        match self.part {
            None => "New".into(),
            Some(part) if part >= 0.995 => "Finished".into(),
            Some(part) if part < 0.005 => "Just started".into(),
            Some(part) => format!("{:.0}%", part * 100.0),
        }
    }
}

pub struct Status {
    pub time: String,
    pub battery: u32,
    /// It is being charged.
    pub charging: bool,
    pub light: Option<Light>,
    /// Wi-Fi is on, and if it has a network.
    pub wifi: Option<bool>,
}

/// The front light, from 0 to `most`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Light {
    pub level: u32,
    pub most: u32,
}

impl Light {
    /// Eyes notice small changes in a dim light only, so the dim levels get more room.
    const CURVE: f32 = 1.7;

    /// How far along its bar the light is, from 0 to 1.
    pub fn part(self) -> f32 {
        (self.level as f32 / self.most.max(1) as f32).clamp(0.0, 1.0).powf(1.0 / Light::CURVE)
    }

    /// The same for a bar, which is empty when the light is off.
    pub fn shown(self) -> Option<f32> {
        (self.level > 0).then(|| self.part())
    }

    /// The light at a place along the bar. Only the very start of it is off.
    pub fn with_part(self, part: f32) -> Light {
        let part = part.clamp(0.0, 1.0);
        let level = (part.powf(Light::CURVE) * self.most as f32).round() as u32;
        Light { level: if part > 0.03 { level.max(1) } else { 0 }, ..self }
    }
}

pub const ACROSS: i32 = WIDTH - 2 * EDGE;

pub fn now_reading(p: &mut Painter, book: &Reading, area: Rect) {
    let cover = p.cover_at_top(&book.card, Rect { w: 420.min(area.h * 2 / 3), ..area });
    let (x, width) = (cover.right() + 48, area.right() - cover.right() - 48);
    let y = p.block((x, cover.y + 62), width, 4, &book.card.title, serif(72), 86);
    p.block((x, y - 14), width, 2, &book.card.author, soft(sans(34)), 46);

    let bottom = cover.bottom();
    p.short(x, bottom - 124, width, &book.within, soft(sans(30)));
    p.short(x, bottom - 74, width, &book.chapter, serif(38));
    if let Some(part) = book.part {
        p.progress(x, bottom - 46, width, part);
    }
    if book.part.is_some() {
        p.left(x, bottom - 2, &book.status(), sans(30));
    }
}

pub fn many(count: u32, thing: &str) -> String {
    match count {
        0 => format!("No {thing}s yet"),
        1 => format!("1 {thing}"),
        _ => format!("{count} {thing}s"),
    }
}

/// Where words are typed to search for, on every screen.
pub const SEARCH: Rect = Rect { x: EDGE, y: 132, w: ACROSS, h: 88 };

/// A search on a list screen. While typing, the keyboard covers the lower half.
pub struct Searching<'a> {
    pub search: &'a Search,
    pub typing: bool,
}

/// The four main screens. The bar is the same on all of them, and marks the one
/// that is shown.
const PLACES: [(&str, Action); 4] =
    [("Home", Action::Home), ("Library", Action::Library), ("Apps", Action::Tools), ("Settings", Action::Settings)];

pub fn bar(p: &mut Painter, at: Action) {
    let wide = WIDTH / PLACES.len() as i32;
    p.canvas.fill(Rect::new(0, BAR, WIDTH, 2), LINE);
    for (i, (name, action)) in PLACES.into_iter().enumerate() {
        let area = Rect::new(i as i32 * wide, BAR, wide, HEIGHT - BAR);
        let here = action == at;
        let middle = area.x + wide / 2;
        if here {
            p.canvas.round(Rect::new(middle - 44, BAR, 88, 7), 3, BLACK);
        }
        sign(p, action, (middle, BAR + 47), here);
        let style = sans(27);
        p.left(middle - p.text.width(name, style) / 2, BAR + 103, name, style);
        p.on(area, action);
    }
}

/// The small pictures in the bar: filled for the screen that is shown, and
/// only their lines for the others.
fn sign(p: &mut Painter, action: Action, (x, y): (i32, i32), full: bool) {
    let paper = if full { BLACK } else { WHITE };
    let mut shape = |corners: &[(f32, f32)], grey: u8| {
        let corners: Vec<(f32, f32)> = corners.iter().map(|(dx, dy)| (x as f32 + dx, y as f32 + dy)).collect();
        p.canvas.shape(&corners, grey);
    };
    let block = |x: f32, y: f32, w: f32, h: f32| [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    match action {
        Action::Home => {
            let house =
                [(0.0, -23.0), (24.0, -2.0), (17.0, -2.0), (17.0, 20.0), (-17.0, 20.0), (-17.0, -2.0), (-24.0, -2.0)];
            shape(&house, BLACK);
            shape(&[(0.0, -18.0), (13.0, -6.5), (13.0, 16.0), (-13.0, 16.0), (-13.0, -6.5)], paper);
            shape(&block(-5.0, 4.0, 10.0, if full { 16.0 } else { 12.0 }), if full { WHITE } else { BLACK });
        }
        Action::Library => {
            for left in [-23.0, -9.0] {
                shape(&block(left, -20.0, 12.0, 40.0), BLACK);
                shape(&block(left + 3.5, -16.5, 5.0, 33.0), paper);
            }
            // The last one leans on the others.
            let lean = |x: f32, y: f32| (6.0 + x * 0.96 + (20.0 - y) * -0.02 + (y + 20.0) * 0.26, y + x * -0.26 + 1.0);
            shape(&[lean(0.0, -20.0), lean(11.0, -20.0), lean(11.0, 20.0), lean(0.0, 20.0)], BLACK);
            shape(&[lean(3.5, -16.5), lean(7.5, -16.5), lean(7.5, 16.5), lean(3.5, 16.5)], paper);
        }
        // Four apps. One is round, so that it is not the sign for a grid of books.
        Action::Tools => {
            for (right, down, radius) in [(-22, -22, 5), (3, -22, 10), (-22, 3, 5), (3, 3, 5)] {
                p.canvas.round_box(Rect::new(x + right, y + down, 20, 20), radius, 4, BLACK, paper);
            }
        }
        _ => {
            for (down, knob) in [(-14, 9), (0, -9), (14, 4)] {
                p.canvas.fill(Rect::new(x - 22, y + down - 2, 44, 4), BLACK);
                p.canvas.round_box(Rect::new(x + knob - 7, y + down - 7, 14, 14), 7, 4, BLACK, paper);
            }
        }
    }
}

/// The name of a main screen, and how much there is.
pub(crate) fn top(p: &mut Painter, name: &str, detail: &str) {
    p.left(EDGE, 98, name, serif(64));
    p.left(EDGE + p.text.width(name, serif(64)) + 28, 98, detail, soft(sans(30)));
}

/// Says why a list is empty.
pub fn nothing(p: &mut Painter, top: i32, thing: &str, searching: Option<&Searching>) {
    match searching {
        Some(searching) if !searching.search.text.trim().is_empty() => {
            let text = format!("No {thing} matches \u{201c}{}\u{201d}", searching.search.text.trim());
            p.block((EDGE, top + 90), ACROSS, 2, &text, serif(44), 60);
        }
        _ => {
            p.left(EDGE, top + 90, &many(0, thing), serif(44));
        }
    }
}

/// Where the reader is in a list that needs several pages. `more` means that it can
/// go on, and nobody knows how far.
pub fn pager(p: &mut Painter, bottom: i32, page: usize, pages: usize, more: bool) {
    let pages = pages + usize::from(more && pages > 0);
    p.rail((WIDTH - 32, 250, bottom - 24), page, pages, [Action::PageBack, Action::NextPage]);
}

/// Something marked in a book.
pub struct Note {
    /// The book or article it is in, by its number, and where.
    pub from: i64,
    pub at: Place,
    pub words: String,
    /// What the reader wrote about it, or empty.
    pub remark: String,
    pub book: String,
    pub place: String,
    pub day: String,
}

pub const NOTE_ROWS: usize = 5;

/// Every highlight, or those of one book, as the reader has arranged them.
pub fn notes(p: &mut Painter, notes: &[&Note], shelf: NoteShelf, page: usize) {
    let found = shelf.order(notes);
    let words = notes_in_words(shelf, notes);
    library_top(p, Tab::Notes, (!notes.is_empty()).then_some(&words), None);
    if notes.is_empty() {
        p.left(EDGE, 270, "No highlights yet", serif(44));
        p.block((EDGE, 334), ACROSS, 2, "Hold a finger on a word while reading to highlight it.", soft(sans(32)), 46);
        return;
    }
    let (top, rows) = (BELOW, NOTE_ROWS);
    let tall = ((END - top) / rows as i32).min(214);
    for (row, &i) in found.iter().skip(page * rows).take(rows).enumerate() {
        let note = notes[i];
        let area = Rect::new(EDGE, top + row as i32 * tall, ACROSS, tall);
        // The bar marks the book's words; the reader's own have none.
        let lines = if note.remark.is_empty() { 2 } else { 1 };
        let y = p.block((area.x + 30, area.y + 48), area.w - 30, lines, &note.words, serif(38), 54);
        p.canvas.round(Rect::new(area.x, area.y + 14, 6, y - area.y - 60), 3, BLACK);
        if !note.remark.is_empty() {
            p.short(area.x + 30, y + 2, area.w - 30, &note.remark, sans(34));
        }
        let from = if note.remark.is_empty() { y - 4 } else { y + 48 };
        let day = p.text.width(&note.day, soft(sans(28)));
        p.right(area.right(), from, &note.day, soft(sans(28)));
        // The words at the top already say which book, if it is only one.
        let place = match (shelf.book, note.place.as_str()) {
            (Some(_), place) => place.to_owned(),
            (None, place) if place.is_empty() || place == note.book => note.book.clone(),
            (None, place) => format!("{}, {place}", note.book),
        };
        p.short(area.x + 30, from, area.w - day - 60, &place, soft(sans(28)));
        p.on(area, Action::Note(i));
    }
    if found.is_empty() {
        nothing(p, top, "highlight", None);
    }
    pager(p, BAR, page, found.len().div_ceil(rows), false);
}

/// An article in the list.
pub struct Article {
    pub title: String,
    pub site: String,
    pub day: String,
    pub status: String,
    /// It is on the Kindle, so it opens without Wi-Fi.
    pub here: bool,
    /// Its name on the Kindle.
    pub file: Option<String>,
    /// From 0 to 1; None if it has not been opened yet.
    pub part: Option<f32>,
    /// The server has a newer version.
    pub newer: bool,
    /// On its way to the Kindle.
    pub busy: bool,
    pub glance: Arc<Glance>,
    /// The one opened last is 0.
    pub recent: usize,
}

/// How far the reader is with an article, in the order to go on with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Started,
    New,
    /// Still on the server.
    Away,
    Finished,
}

impl Article {
    pub fn stage(&self) -> Stage {
        match self.part {
            _ if !self.here => Stage::Away,
            None => Stage::New,
            Some(part) if part < 0.995 => Stage::Started,
            Some(_) if self.newer => Stage::New,
            Some(_) => Stage::Finished,
        }
    }
}

/// Words that most people read in a minute.
const PACE: f32 = 220.0;

impl Article {
    /// What is left to read: "12 min left".
    pub fn time(&self) -> String {
        if self.busy || self.newer {
            return self.status.clone();
        }
        let minutes = |part: f32| ((self.glance.words as f32 * (1.0 - part) / PACE).ceil() as u32).max(1);
        match (self.stage(), self.glance.words) {
            (Stage::Finished, _) | (_, 0) => self.status.clone(),
            (Stage::Away, _) => format!("{} min, on server", minutes(0.0)),
            (Stage::New, _) => format!("{} min", minutes(0.0)),
            (Stage::Started, _) => format!("{} min left", minutes(self.part.unwrap_or(0.0))),
        }
    }
}

/// The articles in the order to go on with them: those that were started, last
/// opened first, then new ones, newest first, and at the end the finished ones.
pub fn in_order(articles: &[Article]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..articles.len()).collect();
    order.sort_by_key(|&i| {
        let stage = articles[i].stage();
        (stage, if matches!(stage, Stage::New | Stage::Away) { i } else { articles[i].recent })
    });
    order
}

/// Where the last line of a list ends above the bar.
pub const END: i32 = BAR - 16;

/// Covers on a screen, in rows of three.
pub const COVERS: usize = 6;

/// Where the covers of books and articles go, and the words below them.
pub fn cover_area(place: usize) -> Rect {
    let (top, high, tall) = (BELOW + 4, 424, 536);
    let (column, row) = (place as i32 % 3, place as i32 / 3);
    // As wide as a cover without a picture, and as far apart as they can be.
    let wide = high * 2 / 3;
    Rect::new(EDGE + column * (ACROSS - wide) / 2, top + row * tall, wide, high)
}

/// Every saved article, as the reader has arranged them. `empty` is said when
/// there are none.
pub fn articles(p: &mut Painter, articles: &[Article], shelf: Shelf, page: usize, empty: &str) {
    let found = shelf.order_articles(articles);
    let words = in_words(shelf, true);
    library_top(p, Tab::Articles, (!articles.is_empty()).then_some(&words), Some(shelf.grid));
    let (top, shown) = (BELOW, COVERS);
    let tall = (END - top) / COVERS as i32;
    for (place, &i) in found.iter().skip(page * shown).take(shown).enumerate() {
        let area = if shelf.grid {
            let area = cover_area(place);
            article_cover(p, &articles[i], area);
            Rect { h: area.h + 96, ..area }
        } else {
            let area = Rect::new(EDGE, top + place as i32 * tall, ACROSS, tall);
            article_line(p, &articles[i], area);
            area
        };
        p.on(area, Action::Article(i));
    }
    if articles.is_empty() {
        let y = p.block((EDGE, 270), ACROSS, 5, empty, serif(44), 60);
        p.button(Rect::new(EDGE - 5, y - 10, 360, TOUCH + 10), "Add articles", true, Action::ImportArticles);
    } else if found.is_empty() {
        nothing_left(p, top, "article", shelf);
    }
    pager(p, BAR, page, found.len().div_ceil(shown), false);
}

/// An article in one line, with where it is from below, and how long it takes.
pub fn article_line(p: &mut Painter, article: &Article, area: Rect) {
    let wide = area.w - 280;
    let lines = if p.text.width(&article.title, serif(40)) > wide { 2 } else { 1 };
    let y = area.y + area.h / 2 + if lines == 2 { -30 } else { -4 };
    let y = p.block((area.x, y), wide, lines, &article.title, serif(40), 48);
    let from = if article.site.is_empty() { &article.day } else { &article.site };
    p.short(area.x, y - 2, wide, from, soft(sans(28)));
    p.right(area.right(), area.y + area.h / 2 + 11, &article.time(), soft(sans(30)));
}

/// A card with the article's title, where it is from, and its picture if it has
/// one. How long it takes stands below.
pub fn article_cover(p: &mut Painter, article: &Article, area: Rect) {
    let part = article.part.filter(|_| article.stage() == Stage::Started);
    let picture = article.glance.picture.as_ref().map(|picture| picture.number);
    let words = (&article.title, &article.site, &article.day);
    p.once(&(words, article.here, part.map(f32::to_bits), picture, area.w, area.h), area, |p| {
        new_article_cover(p, article, area);
        area
    });
    let style = if article.here { sans(27) } else { soft(sans(27)) };
    p.short(area.x, area.bottom() + 46, area.w, &article.time(), style);
}

fn new_article_cover(p: &mut Painter, article: &Article, area: Rect) {
    let here = article.here;
    p.canvas.round_box(area, 14, if here { 3 } else { 2 }, if here { BLACK } else { LINE }, WHITE);
    let (x, wide) = (area.x + 24, area.w - 48);
    let mut bottom = area.bottom() - 30;
    if let (Stage::Started, Some(part)) = (article.stage(), article.part) {
        p.progress(x, bottom - 4, wide, part);
        bottom -= 30;
    }
    let from = if article.site.is_empty() { &article.day } else { &article.site };
    p.short(x, bottom, wide, from, soft(sans(24)));
    bottom -= 44;

    let mut y = area.y + 26;
    if let Some(picture) = &article.glance.picture {
        // Smaller only where the cover is, as on Home.
        let small = (picture.width as i32 > area.w - 28).then(|| picture.fitted(area.w as usize - 28, PICTURE.1));
        let picture = small.as_ref().unwrap_or(picture);
        let left = area.x + (area.w - picture.width as i32) / 2;
        let shown = Rect::new(left, area.y + 14, picture.width as i32, picture.height as i32);
        p.canvas.picture(picture, shown.x, shown.y);
        p.canvas.trim(shown, 8, WHITE);
        y = area.y + 14 + if small.is_some() { shown.h } else { PICTURE.1 as i32 } + 10;
    } else if area.h >= 380 {
        // Everything from one place has the same pattern.
        let band = Rect::new(area.x + 14, area.y + 14, area.w - 28, (area.w - 28) * 2 / 5);
        motif::draw(p.canvas, band, 5, from, if here { BLACK } else { LINE });
        p.canvas.trim(band, 8, WHITE);
        y = band.bottom() + 22;
    }
    // The largest lettering in which no word has to be cut, and all of them fit.
    let lines = |size: i32| ((bottom - y - size) / (size * 5 / 4) + 1).max(1);
    let words = |p: &mut Painter, size: i32| {
        let style = serif(size);
        let fit = article.title.split_whitespace().all(|word| p.text.width(word, style) <= wide);
        // Lines are never quite full.
        fit && p.text.width(&article.title, style) * 6 / 5 <= wide * lines(size)
    };
    let size = [44, 40, 36, 32].into_iter().find(|&size| words(p, size)).unwrap_or(28);
    p.block((x, y + size), wide, lines(size) as usize, &article.title, serif(size), size * 5 / 4);
}

/// How it stands with Tailscale and the reader's server.
pub struct Tail<'a> {
    pub installed: bool,
    /// This Kindle's address, when there is a key.
    pub address: Option<&'a str>,
    /// Off means that it is never started.
    pub on: bool,
    /// The address of the server.
    pub server: Option<&'a str>,
    /// What is being done now.
    pub busy: Option<&'a str>,
    /// How the last thing ended.
    pub said: &'a str,
    /// A key has come over USB.
    pub file: bool,
    /// Removing the key was tapped once.
    pub sure: bool,
}

/// Tailscale: a switch, the key, the server and a try.
pub fn tailscale(p: &mut Painter, tail: &Tail) {
    header(p, "Apps", Action::Tools);
    title(p, "Tailscale", "");
    let text = match (tail.installed, tail.address, tail.on) {
        (false, ..) => "Tailscale is not on this Kindle. Copy its folder, vid-tailscale, to the drive over USB.",
        (_, None, _) => {
            "A private way from this Kindle to your own server, wherever you are. It needs a key once: create an \
             auth key on Tailscale\u{2019}s website, under Settings, Keys."
        }
        (_, _, true) => "On. It runs only while vid is fetching something.",
        _ => "Off. It never runs, and your key is kept.",
    };
    let with_key = tail.installed && tail.address.is_some();
    if with_key {
        switch(p, WIDTH - EDGE, 190, tail.on);
        if tail.busy.is_none() {
            p.on(Rect::new(WIDTH - 260, 130, 260, 130), Action::Switch);
        }
    }
    let mut y = p.block((EDGE, 300), ACROSS, 5, text, serif(38), 56) + 10;
    if tail.installed && !with_key && tail.busy.is_none() {
        main_button(p, y, "Type the key", Action::TypeKey);
        y += TOUCH + 46;
    }

    let mut rows = Vec::new();
    if with_key {
        rows.push(("This Kindle", tail.address.unwrap_or_default(), None));
    }
    rows.push(("Your server", tail.server.unwrap_or("Not set"), Some(Action::TypeServer)));
    if with_key && tail.on {
        rows.push(("Try the connection", "", Some(Action::Try)));
    }
    if with_key {
        rows.push((
            if tail.sure { "Tap again to remove the key" } else { "Remove the key" },
            "",
            Some(Action::SignOut),
        ));
    } else if tail.installed && tail.file {
        rows.push(("Use the key from the file", "", Some(Action::SignInFromFile)));
    }
    let tall = TOUCH + 12;
    for (name, detail, action) in rows {
        let area = Rect::new(EDGE, y, ACROSS, tall);
        p.line(area.x, y, area.w);
        p.left(area.x, y + 71, name, sans(36));
        let room = area.w - p.text.width(name, sans(36)) - 90;
        let detail = p.text.shorten(detail, sans(32), room);
        // Nothing else can be begun while something is being done.
        let action = action.filter(|_| tail.busy.is_none());
        p.right(area.right() - if action.is_some() { 48 } else { 0 }, y + 70, &detail, soft(sans(32)));
        if let Some(action) = action {
            p.arrow(area.right() - 20, y + 41, 34, false);
            p.on(area, action);
        }
        y += tall;
    }
    p.line(EDGE, y, ACROSS);
    p.block((EDGE, y + 74), ACROSS, 4, tail.busy.unwrap_or(tail.said), serif(38), 56);
}

/// One line of what is typed. The end of a long one matters more than its start.
pub fn typed_line(p: &mut Painter, typed: &str, style: Style) {
    let mut starts = typed.char_indices().map(|(at, _)| &typed[at..]);
    let shown = starts.find(|text| p.text.width(text, style) <= ACROSS - 20).unwrap_or_default().to_owned();
    let end = if shown.is_empty() { EDGE } else { EDGE + p.left(EDGE, 370, &shown, style) + 6 };
    p.canvas.fill(Rect::new(end, 318, 4, 66), BLACK);
    p.line(EDGE, 404, ACROSS);
}

/// Typing the address of a page of the internet. `capitals` is None while the
/// page is fetched.
pub fn web_page(p: &mut Painter, back: (&str, Action), address: &str, capitals: Option<bool>, said: &str) {
    header(p, back.0, back.1);
    title(p, "A web page", "");
    let Some(capitals) = capitals else {
        p.block((EDGE, 340), ACROSS, 1, "Fetching the page\u{2026}", serif(44), 60);
        p.short(EDGE, 400, ACROSS, address, soft(sans(30)));
        p.block(
            (EDGE, 480),
            ACROSS,
            2,
            "It opens when it is here. You can go on reading meanwhile.",
            soft(sans(30)),
            46,
        );
        return;
    };
    typed_line(p, address, serif(46));
    let hint = "Its address, such as example.com/story. The Aa key also changes the signs beside the button.";
    let (text, style) = if said.is_empty() { (hint, soft(sans(30))) } else { (said, serif(38)) };
    p.block((EDGE, 476), ACROSS, 3, text, style, 50);
    p.key_keyboard(Some(capitals), if capitals { "&%#~:" } else { "./_?=" }, ("Get", Action::GetPage));
}

/// Typing the address of the server.
pub fn server_address(p: &mut Painter, address: &str, said: &str) {
    header(p, "Tailscale", Action::Tailscale);
    title(p, "Your server", "");
    typed_line(p, address, serif(54));
    let hint =
        "The address of the machine that runs vid-hub, such as 100.64.0.7 or its name. Leave it empty for no server.";
    let (text, style) = if said.is_empty() { (hint, soft(sans(30))) } else { (said, serif(38)) };
    p.block((EDGE, 476), ACROSS, 3, text, style, 50);
    p.key_keyboard(None, ".:", ("Save", Action::SaveServer));
}

/// Letters of a key in a group, and groups in a line. Groups make it easier to
/// compare the key with the one on another screen.
const GROUP: usize = 4;
const GROUPS: usize = 6;

/// Typing a key. `at` is where the next letter goes.
pub fn tailscale_key(p: &mut Painter, key: &str, at: usize, capitals: bool, said: &str) {
    header(p, "Tailscale", Action::Tailscale);
    title(p, "Type the key", "");
    let (top, tall) = (250, TOUCH);
    let (cell, group) = (34, ACROSS / GROUPS as i32);
    let place = |i: usize| {
        let (line, i) = (i / (GROUP * GROUPS), i % (GROUP * GROUPS));
        (EDGE + (i / GROUP) as i32 * group + (i % GROUP) as i32 * cell, top + line as i32 * tall)
    };
    let letters: Vec<char> = key.chars().collect();
    for (i, letter) in letters.iter().enumerate() {
        let (x, y) = place(i);
        p.middle(Rect::new(x, y, cell, tall), letter.encode_utf8(&mut [0; 4]), serif(46));
        if i.is_multiple_of(GROUP) {
            let end = (i + GROUP).min(letters.len());
            p.on(Rect::new(x, y, group, tall), Action::Caret(end));
        }
    }
    // At the end of a line it stands at the start of the next one.
    let (x, y) = place(at);
    p.canvas.fill(Rect::new(x - 2, y + 22, 4, 62), BLACK);
    let hint = "Capital and small letters are different. Tap a group of letters to correct it.";
    let (text, style) = if said.is_empty() { (hint, soft(sans(30))) } else { (said, serif(38)) };
    p.block((EDGE, crate::ui::KEYBOARD - 100), ACROSS, 2, text, style, 48);
    p.key_keyboard(Some(capitals), "", ("Use this key", Action::SignIn));
}

/// Everything that is not reading.
pub fn tools(p: &mut Painter, storage: &str, tailscale: (&str, bool), terminal: bool) {
    use crate::settings::{FIRST, Sign, grid};
    top(p, "Apps", "");
    let buttons = [
        (Sign::Drive, "Storage", storage, false, Action::Storage),
        (Sign::Net, "Tailscale", tailscale.0, tailscale.1, Action::Tailscale),
        (Sign::Prompt, "Terminal", "Run a command", false, Action::Terminal),
    ];
    grid(p, FIRST, buttons.into_iter().take(if terminal { 3 } else { 2 }));
}

/// What takes the room on the drive, in bytes.
pub struct Room {
    /// Free and in all.
    pub drive: Option<(u64, u64)>,
    /// Books, articles and vid itself; None until they are added up.
    pub sizes: Option<[u64; 3]>,
    /// What can be deleted here: its name, more about it, and how much room it takes.
    pub delete: Vec<(String, String, u64, Action)>,
}

pub const LARGEST: usize = 3;

/// The room on the drive, and what can be deleted to make more.
pub fn storage(p: &mut Painter, room: &Room) {
    header(p, "Apps", Action::Tools);
    title(p, "Storage", &room.drive.map_or(String::new(), |(_, all)| format!("{} in all", size(all))));
    let sizes = room.sizes.unwrap_or_default();
    let (free, all) = room.drive.unwrap_or_default();
    let others = all.saturating_sub(free).saturating_sub(sizes.iter().sum());
    let known = |bytes: u64, known: bool| if known { size(bytes) } else { "\u{2026}".into() };
    let (added, drive) = (room.sizes.is_some(), room.drive.is_some());
    let rows = [
        ("Books", sizes[0], added, BLACK),
        ("Articles", sizes[1], added, SOFT),
        ("vid, with your places and notes", sizes[2], added, 0x88),
        ("Everything else", others, added && drive, 0xBB),
        ("Free", free, drive, WHITE),
    ];

    let bar = Rect::new(EDGE, 262, ACROSS, 48);
    p.canvas.round_box(bar, 12, 2, SOFT, WHITE);
    if added && drive && all > 0 {
        let inside = bar.inset(6);
        let mut x = inside.x;
        for (_, bytes, _, grey) in rows.iter().take(4).filter(|row| row.1 > 0) {
            // The smallest can still be seen.
            let wide = ((*bytes as f64 / all as f64 * inside.w as f64) as i32).max(6).min(inside.right() - x);
            p.canvas.fill(Rect::new(x, inside.y, wide, inside.h), *grey);
            x += wide + 2;
        }
    }
    let (top, tall) = (336, 80);
    for (i, (name, bytes, known_now, grey)) in rows.iter().enumerate() {
        let y = top + i as i32 * tall;
        p.canvas.round_box(Rect::new(EDGE, y + 22, 36, 36), 8, 2, SOFT, *grey);
        p.left(EDGE + 64, y + 53, name, serif(38));
        p.right(EDGE + ACROSS, y + 53, &known(*bytes, *known_now), sans(34));
    }

    let top = top + 5 * tall + 66;
    if !room.delete.is_empty() {
        p.left(EDGE, top, "Make room", soft(sans(30)));
    }
    let tall = 112;
    for (i, (name, detail, bytes, action)) in room.delete.iter().enumerate() {
        let area = Rect::new(EDGE, top + 20 + i as i32 * tall, ACROSS, tall);
        p.line(area.x, area.y, area.w);
        p.short(area.x, area.y + 52, area.w - 250, name, serif(38));
        p.short(area.x, area.y + 92, area.w - 250, detail, soft(sans(26)));
        p.right(area.right() - 64, area.y + 68, &size(*bytes), sans(32));
        p.cross(area.right() - 16, area.y + 56, 13.0);
        p.on(area, *action);
    }
    p.left(EDGE, HEIGHT - 28, "To delete a book or an article, hold it in the Library.", soft(sans(28)));
}

/// The way back, at the top left of a screen.
pub fn header(p: &mut Painter, back: &str, action: Action) {
    p.arrow(EDGE, 48, 34, true);
    p.left(EDGE + 40, 78, back, sans(34));
    p.on(Rect::new(0, 0, 360, 130), action);
}

pub fn title(p: &mut Painter, name: &str, detail: &str) {
    p.left(EDGE, 214, name, serif(72));
    p.right(WIDTH - EDGE, 214, detail, soft(sans(32)));
}

/// A line of the contents, or a bookmark.
pub struct Line {
    pub name: String,
    /// The first words of a bookmarked page.
    pub detail: String,
    pub depth: u32,
    /// The reader is here.
    pub here: bool,
}

pub const LINES: usize = 11;

/// The contents of the open book, or its bookmarks.
pub fn contents(p: &mut Painter, lines: &[Line], page: usize, bookmarks: bool) {
    header(p, "Page", Action::Page);
    let (name, other, action) = match bookmarks {
        false => ("Contents", "Bookmarks", Action::Bookmarks),
        true => ("Bookmarks", "Contents", Action::Contents),
    };
    p.right(WIDTH - EDGE, 78, other, sans(34));
    p.on(Rect::new(WIDTH - 330, 0, 330, 130), action);
    title(p, name, &if bookmarks { many(lines.len() as u32, "bookmark") } else { String::new() });

    let top = 256;
    for (row, (i, line)) in lines.iter().enumerate().skip(page * LINES).take(LINES).enumerate() {
        let area = Rect::new(EDGE, top + row as i32 * TOUCH, ACROSS, TOUCH);
        p.line(area.x, area.y, area.w);
        if line.here {
            p.canvas.round(Rect::new(area.x, area.y + 28, 6, TOUCH - 54), 3, BLACK);
        }
        let x = area.x + 30 + 44 * line.depth.min(5) as i32;
        let room = area.right() - x;
        if line.detail.is_empty() {
            p.short(x, area.y + 66, room, &line.name, serif(40));
        } else {
            p.short(x, area.y + 48, room, &line.name, serif(36));
            p.short(x, area.y + 86, room, &line.detail, soft(sans(28)));
        }
        p.on(area, Action::Line(i));
    }
    if lines.is_empty() {
        let text = match bookmarks {
            true => "No bookmarks in this book yet. Tap the ribbon at the top of a page to add one.",
            false => "This book has no table of contents.",
        };
        p.block((EDGE, top + 90), ACROSS, 3, text, serif(44), 62);
    } else {
        let shown = lines.len().saturating_sub(page * LINES).min(LINES) as i32;
        p.line(EDGE, top + shown * TOUCH, ACROSS);
    }
    pager(p, HEIGHT, page, lines.len().div_ceil(LINES), false);
}

pub const FOUND_ROWS: usize = 5;

/// Search inside the open book. `name` gives the chapter for a line of the contents.
pub fn find(
    p: &mut Painter,
    searching: &Searching,
    found: Option<&Found>,
    page: usize,
    name: impl Fn(Option<usize>) -> String,
) {
    header(p, "Page", Action::Page);
    let count = match found {
        Some(found) if !found.done => format!("Looking\u{2026} {:.0}%", found.part * 100.0),
        Some(found) if found.hits.len() == MOST_HITS => format!("First {MOST_HITS} found"),
        Some(found) if !found.hits.is_empty() => format!("{} found", found.hits.len()),
        _ => String::new(),
    };
    p.right(WIDTH - EDGE, 78, &count, soft(sans(32)));
    p.search_box(SEARCH, &searching.search.text, "Search this book", searching.typing);
    if searching.typing {
        p.keyboard();
        return;
    }
    let Some(found) = found else { return };
    let (top, tall) = (256, 214);
    for (row, (i, hit)) in found.hits.iter().enumerate().skip(page * FOUND_ROWS).take(FOUND_ROWS).enumerate() {
        let area = Rect::new(EDGE, top + row as i32 * tall, ACROSS, tall);
        p.line(area.x, area.y, area.w);
        passage(p, area, hit, &name(hit.entry));
        p.on(area, Action::Line(i));
    }
    if found.hits.is_empty() {
        if found.done {
            nothing(p, top, "place in this book", Some(searching));
        }
    } else {
        let shown = found.hits.len().saturating_sub(page * FOUND_ROWS).min(FOUND_ROWS) as i32;
        p.line(EDGE, top + shown * tall, ACROSS);
    }
    pager(p, HEIGHT, page, found.hits.len().div_ceil(FOUND_ROWS), false);
}

/// Words that were found, with those around them and where they are.
fn passage(p: &mut Painter, area: Rect, hit: &Hit, from: &str) {
    words_around(p, (area.x, area.y + 60), area.w, hit, 52);
    p.short(area.x, area.bottom() - 28, area.w, from, soft(sans(28)));
}

/// The words themselves, black on two lines among those around them.
pub fn words_around(p: &mut Painter, at: (i32, i32), wide: i32, hit: &Hit, step: i32) {
    // The last few words before it, so that it is always on the first line.
    let before: Vec<&str> = hit.before.split_whitespace().rev().take(4).collect();
    let before =
        before.into_iter().rev().collect::<Vec<_>>().join(" ") + if hit.before.ends_with(' ') { " " } else { "" };
    let runs = [(&*before, soft(serif(36))), (&*hit.words, serif(36)), (&*hit.after, soft(serif(36)))];
    p.passage(at, wide, 2, &runs, step);
}

/// A message over whatever is on the screen, with up to two answers.
pub fn message(p: &mut Painter, text: &str, answers: &[(&str, Action)]) {
    let lines = p.text.wrap(text, serif(42), 720, 8).len() as i32;
    let tall = 90 + lines * 58 + 150;
    let area = Rect::new((WIDTH - 840) / 2, (HEIGHT - tall) / 2, 840, tall);
    p.canvas.round_box(area, 2 * ROUND, 4, BLACK, WHITE);
    p.block((area.x + 60, area.y + 96), 720, 8, text, serif(42), 58);
    answer(p, area, answers);
}

/// The buttons at the bottom of a message. Anywhere else closes it.
pub fn answer(p: &mut Painter, area: Rect, answers: &[(&str, Action)]) {
    p.touch.clear();
    p.on(p.canvas.area(), Action::Close);
    let mut right = area.right() - 40;
    for (i, &(name, action)) in answers.iter().enumerate() {
        let wide = p.text.width(name, sans(36)) + 88;
        let button = Rect::new(right - wide, area.bottom() - 136, wide, TOUCH);
        let shown = button.inset(4);
        if i == 0 {
            p.canvas.round(shown, ROUND, BLACK);
            p.middle(shown, name, vid_gfx::Style { grey: WHITE, ..sans(36) });
        } else {
            p.canvas.round_box(shown, ROUND, 2, SOFT, WHITE);
            p.middle(shown, name, sans(36));
        }
        p.on(button, action);
        right = button.x - 16;
    }
}

/// Shown after the last page of an article, with the one to read next.
pub fn the_end(p: &mut Painter, name: &str, next: Option<&str>, finished: usize, all: usize) {
    let (wide, inside) = (840, 720);
    let lines = p.text.wrap(name, serif(52), inside, 2).len() as i32;
    let more = next.map_or(0, |next| p.text.wrap(next, serif(40), inside, 2).len() as i32);
    let tall = 118 + lines * 64 + 74 + if more > 0 { 74 + more * 52 } else { 0 } + 150;
    let area = Rect::new((WIDTH - wide) / 2, (HEIGHT - tall) / 2, wide, tall);
    p.canvas.round_box(area, 2 * ROUND, 4, BLACK, WHITE);
    let x = area.x + 60;
    p.left(x, area.y + 78, "The end", soft(sans(30)));
    let y = p.block((x, area.y + 146), inside, 2, name, serif(52), 64);
    // A bar for how many are done.
    p.progress(x, y - 26, inside, finished as f32 / all.max(1) as f32);
    p.left(x, y + 28, &format!("{finished} of {} finished", many(all as u32, "article")), soft(sans(28)));
    if let Some(next) = next {
        p.left(x, y + 102, "Next", soft(sans(30)));
        p.block((x, y + 154), inside, 2, next, serif(40), 52);
    }
    let answers = [("Read next", Action::NextArticle), ("Articles", Action::Articles)];
    answer(p, area, if next.is_some() { &answers } else { &answers[1..] });
}

/// The page being read.
pub struct Page<'a> {
    pub book: &'a Reading,
    pub pixels: &'a [u8],
    /// Where it has pictures.
    pub pictures: Vec<Rect>,
    /// From 1, within the chapter.
    pub number: u32,
    pub pages: u32,
    /// The same in the whole book, once its pages are counted.
    pub whole: Option<(u32, u32)>,
    pub bookmarked: bool,
    /// The pages are fixed, so text settings do not apply.
    pub fixed: bool,
    /// Highlighted areas.
    pub marked: Vec<Rect>,
    pub handles: Option<Handles>,
    /// Words found by a search.
    pub found: Vec<Rect>,
    /// Another page is being opened, with its number if that is known.
    pub opening: Option<Option<u32>>,
    pub links: Vec<Rect>,
    /// The line a link has led to, if it is not the first one.
    pub target: Option<Rect>,
    /// The reader has followed a link and can go back.
    pub back: bool,
    /// It was opened from a list of what was found.
    pub results: bool,
}

/// What can be tapped for links: a finger is wider than the number of a footnote. Each
/// has its own area on top, so that one never takes a tap from another.
fn link_areas(links: &[Rect]) -> impl Iterator<Item = (Rect, Action)> {
    let around = |area: &Rect| {
        let (x, y) = (((76 - area.w) / 2).max(12), ((72 - area.h) / 2).max(8));
        Rect::new(area.x - x, area.y - y, area.w + 2 * x, area.h + 2 * y)
    };
    let all = move |grow: bool| {
        links.iter().enumerate().map(move |(i, area)| (if grow { around(area) } else { *area }, Action::Link(i)))
    };
    all(true).chain(all(false))
}

/// The button that leads back to where a link was, in place of the book's name.
const BACK: Rect = Rect::new(EDGE - 24, HEIGHT - 84, 168, 64);

/// The highlight that can be adjusted.
#[derive(Clone, Copy, Debug)]
pub struct Handles {
    /// Its first line and the edge after its last word. None if part of it is
    /// on another page.
    pub ends: Option<(Rect, Rect)>,
    pub top: i32,
    pub bottom: i32,
}

/// How far from the middle of a handle's leaf a finger may land.
pub const REACH: i32 = 80;
/// How far a leaf reaches from its text line, down and across.
const LEAF: i32 = 40;

/// The middle of a handle's leaf. Leaves grow away from the highlighted words:
/// up and to the left of the first, down and to the right of the last.
pub fn leaf_middle(end: Rect, below: bool) -> (i32, i32) {
    let half = LEAF / 2;
    if below { (end.x + half, end.bottom() + half) } else { (end.x - half, end.y - half) }
}

/// A leaf on a thin stem that runs along the edge of the highlight.
fn leaf(p: &mut Painter, end: Rect, below: bool) {
    let way = if below { 1.0 } else { -1.0 };
    let root = (end.x as f32, if below { end.bottom() } else { end.y } as f32);
    // `along` goes from the root (0) to the tip (1), `aside` is in pixels.
    let at = |along: f32, aside: f32| {
        let far = along * LEAF as f32;
        // The leaf bends a little, as if it hung from its stem.
        let bend = 5.0 * (along * std::f32::consts::PI).sin();
        let slant = std::f32::consts::FRAC_1_SQRT_2;
        (root.0 + way * (far - (aside + bend) * slant), root.1 + way * (far + (aside + bend) * slant))
    };
    // Widest before the middle, and pointed at the tip.
    let half = |along: f32| 37.0 * along.powf(0.75) * (1.0 - along).powf(0.95);
    let outline = |more: f32| -> Vec<(f32, f32)> {
        let steps = (0..=20).map(|step| step as f32 / 20.0);
        let one = steps.clone().map(|along| at(along, half(along) + more));
        one.chain(steps.rev().map(|along| at(along, -half(along) - more))).collect()
    };
    // White around it keeps it apart from the letters it lies on.
    p.canvas.shape(&outline(4.0), WHITE);
    p.canvas.fill(Rect::new(end.x - 2, end.y, 5, end.h), BLACK);
    p.canvas.shape(&outline(0.0), BLACK);
    // The vein.
    let vein = |aside: f32| (4..=16).map(move |step| (step as f32 / 20.0, aside * (1.0 - step as f32 / 24.0)));
    let sides: Vec<(f32, f32)> = vein(1.6).chain(vein(-1.6).rev()).map(|(along, aside)| at(along, aside)).collect();
    p.canvas.shape(&sides, WHITE);
}

/// Two handles to drag, and what else can be done with the highlight.
fn adjust(p: &mut Painter, handles: &Handles) {
    p.touch.clear();
    p.on(p.canvas.area(), Action::Keep);
    if let Some((start, end)) = handles.ends {
        for (end, below) in [(start, false), (end, true)] {
            leaf(p, end, below);
        }
    }
    // Below the highlight if there is room, clear of the leaves.
    let (wide, away) = (560, LEAF + 26);
    let below = handles.bottom + away;
    let above = handles.top - away - TOUCH;
    let y = if below + TOUCH < HEIGHT - 90 {
        below
    } else if above > 20 {
        above
    } else {
        (HEIGHT - TOUCH) / 2
    };
    let bar = Rect::new((WIDTH - wide) / 2, y, wide, TOUCH);
    p.canvas.round_box(bar, ROUND, 3, BLACK, WHITE);
    p.canvas.fill(Rect::new(WIDTH / 2 - 1, y + 24, 2, TOUCH - 48), SOFT);
    for (x, name, action) in [(bar.x, "Remove", Action::Remove), (WIDTH / 2, "Done", Action::Keep)] {
        let button = Rect::new(x, y, wide / 2, TOUCH);
        p.middle(button, name, sans(36));
        p.on(button, action);
    }
}

fn opening(number: Option<u32>, pages: u32) -> String {
    number.map_or("Opening\u{2026}".into(), |number| format!("Opening {number} of {pages}"))
}

/// A photo or a cover keeps its greys in the dark. A drawing or a formula on white
/// paper would be a glaring box there, so it is turned around like the letters. The
/// area can be wider than the photo in it, which is what comes back.
fn photo(canvas: &vid_gfx::Canvas, area: Rect) -> Option<Rect> {
    let area = area.within(canvas.area());
    let image = canvas.taken(area)?;
    let ink = |pixel: &u8| *pixel < 250;
    let rows: Vec<&[u8]> = image.pixels.chunks(image.width).collect();
    let (top, end) =
        (rows.iter().position(|row| row.iter().any(ink))?, rows.iter().rposition(|row| row.iter().any(ink))?);
    let left = rows.iter().filter_map(|row| row.iter().position(ink)).min()?;
    let right = rows.iter().filter_map(|row| row.iter().rposition(ink)).max()?;
    let inside = || rows[top..=end].iter().flat_map(|row| &row[left..=right]);
    let paper = inside().filter(|&&pixel| pixel > 235).count();
    let photo = Rect::new(area.x + left as i32, area.y + top as i32, (right - left + 1) as i32, (end - top + 1) as i32);
    (paper * 2 < inside().count()).then_some(photo)
}

/// Where a tap on a page opens the menu. The sides stay free for turning pages.
const MIDDLE: Rect = Rect { x: WIDTH / 4, y: HEIGHT / 3, w: WIDTH / 2, h: HEIGHT / 3 };

pub fn reader(p: &mut Painter, page: &Page) {
    p.canvas.pixels.copy_from_slice(page.pixels);
    if p.canvas.dark {
        for &area in &page.pictures {
            if let Some(photo) = photo(p.canvas, area) {
                p.canvas.invert(photo);
            }
        }
    }
    for &area in &page.marked {
        p.canvas.shade(area, MARKER);
    }
    for area in &page.found {
        p.canvas.fill(Rect::new(area.x, area.bottom() + 2, area.w, 5), BLACK);
    }
    if let Some(line) = page.target {
        p.canvas.round(Rect::new((line.x - 26).max(8), line.y, 8, line.h), 4, BLACK);
    }
    let y = HEIGHT - 36;
    if page.back {
        p.canvas.round_box(BACK, 32, 3, BLACK, WHITE);
        p.arrow(BACK.x + 28, BACK.y + 20, 24, true);
        p.left(BACK.x + 58, BACK.y + 43, "Back", sans(32));
    } else {
        p.short(EDGE, y, 660, &page.book.whole_place(), soft(sans(28)));
    }
    if let Some(number) = page.opening {
        // On white, because it is shown quickly, which paper in a scan would spoil.
        let text = opening(number, page.pages);
        let wide = p.text.width(&text, sans(28)) + 48;
        p.canvas.round_box(Rect::new(WIDTH - EDGE + 24 - wide, y - 38, wide, 56), 28, 2, BLACK, WHITE);
        p.right(WIDTH - EDGE, y, &text, sans(28));
    } else {
        // Chapters can be as short as a note, so their own numbers say little.
        let said = match page.whole {
            Some((number, pages)) => format!("{number} of {pages}"),
            None => format!("{:.0}%", page.book.part.unwrap_or(0.0) * 100.0),
        };
        p.right(WIDTH - EDGE, y, &said, soft(sans(28)));
    }
    if page.bookmarked {
        p.bookmark(WIDTH - EDGE - 34, 0, true);
    }
    // Most of the screen turns forward and the left quarter back. The middle, the top
    // and the bottom open the menu.
    p.on(Rect::new(0, 0, WIDTH, HEIGHT), Action::NextPage);
    p.on(Rect::new(0, 0, WIDTH / 4, HEIGHT), Action::PageBack);
    p.on(MIDDLE, Action::Menu);
    p.on(Rect::new(0, 0, WIDTH, 170), Action::Menu);
    p.on(Rect::new(0, HEIGHT - 130, WIDTH, 130), Action::Menu);
    p.touch.extend(link_areas(&page.links));
    if page.back {
        p.on(Rect::new(0, HEIGHT - 130, BACK.right() + 40, 130), Action::LinkBack);
    }
    if let Some(handles) = &page.handles {
        adjust(p, handles);
    }
}

/// What a pinch has come to so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pinching {
    /// The step of the text size, and how many there are.
    Text(u32, u32),
    Zoom(u32),
}

/// Says what letting go will do. Small, because it follows the fingers.
pub fn pinching(p: &mut Painter, pinching: Pinching) {
    let area = Rect::new(WIDTH / 2 - 210, 190, 420, 132);
    p.canvas.round_box(area, ROUND, 3, BLACK, WHITE);
    match pinching {
        Pinching::Zoom(percent) => p.middle(area, &format!("{percent}%"), serif(60)),
        Pinching::Text(step, steps) => {
            p.middle(Rect { h: 76, ..area }, "Text size", sans(32));
            let from = area.x + (area.w - steps as i32 * 44 + 26) / 2;
            for i in 0..steps as i32 {
                let mark = Rect::new(from + i * 44, area.y + 84, 18, 18);
                if i < step as i32 {
                    p.canvas.round(mark, 9, BLACK);
                } else {
                    p.canvas.round_box(mark, 9, 2, BLACK, WHITE);
                }
            }
        }
    }
}

/// The bar for moving through the book starts at EDGE and is this wide.
pub const SEEK_WIDTH: i32 = ACROSS - 130;

/// How dark a highlight is.
const MARKER: u8 = 0xC8;

/// The text settings in use, shown as steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub text: u32,
    pub line: u32,
    pub margin: u32,
    /// How many steps each setting has.
    pub steps: u32,
}

/// The reader with its controls open, over the page.
pub fn reader_menu(p: &mut Painter, page: &Page, look: &Look, light: Option<Light>) {
    reader(p, page);
    // Anywhere else closes the controls again.
    p.touch.clear();
    p.on(p.canvas.area(), Action::Menu);

    let top = Rect::new(0, 0, WIDTH, 130);
    p.sheet(top);
    let back = match page.book.article {
        _ if page.results => ("Results", Action::Results),
        true => ("Articles", Action::Articles),
        false => ("Home", Action::Home),
    };
    header(p, back.0, back.1);
    p.bookmark(WIDTH - EDGE - 34, 40, page.bookmarked);
    p.on(Rect::new(WIDTH - 180, 0, 180, 130), Action::Bookmark);
    let contents = Rect::new(WIDTH / 2 - 170, 0, 340, 130);
    p.middle(contents, "Contents", sans(34));
    p.on(contents, Action::Contents);
    p.glass(WIDTH - 266, 43);
    p.on(Rect::new(WIDTH - 300, 0, 120, 130), Action::Find);

    let tall = 532 + if light.is_some() { TOUCH } else { 0 };
    let panel = Rect::new(0, HEIGHT - tall, WIDTH, tall);
    p.sheet(panel);

    // Where we are, with the chapters either side.
    let row = Rect::new(EDGE, panel.y + 22, ACROSS, TOUCH);
    p.arrow(row.x, row.y + 34, 36, true);
    p.on(Rect::new(0, row.y, 180, row.h), Action::ChapterBack);
    p.arrow(row.right() - 24, row.y + 34, 36, false);
    p.on(Rect::new(WIDTH - 180, row.y, 180, row.h), Action::NextChapter);
    let name = match page.opening {
        None => p.text.shorten(&page.book.chapter, serif(40), ACROSS - 260),
        Some(number) => opening(number, page.pages),
    };
    p.middle(row, &name, serif(40));

    let part = page.book.part.unwrap_or(0.0);
    let bar = Rect::new(EDGE, row.bottom() + 18, SEEK_WIDTH, 6);
    p.progress(bar.x, bar.y, bar.w, part);
    let knob = bar.x + (bar.w as f32 * part) as i32;
    p.canvas.round_box(Rect::new(knob - 20, bar.y - 16, 40, 40), 20, 4, BLACK, WHITE);
    // "Finished" would run into the knob.
    p.right(WIDTH - EDGE, bar.y + 14, &format!("{:.0}%", part * 100.0), sans(32));
    p.on(Rect::new(bar.x - 20, bar.y - 52, bar.w + 40, TOUCH), Action::Seek);

    let top = bar.bottom() + 46;
    let top = light.map_or(top, |light| {
        let area = named(p, top, "Light");
        slider(p, area, light.shown(), 0, Action::LightAt);
        top + TOUCH
    });
    if page.fixed {
        p.line(EDGE, top, ACROSS);
        let text = "This book\u{2019}s pages are fixed, so the text settings do not apply. Spread two fingers on a page to see it larger.";
        p.block((EDGE, top + 74), ACROSS, 3, text, soft(sans(36)), 54);
    } else {
        look_rows(p, top, look);
    }
}

/// Writes the name of a row, and gives the room for its bar.
fn named(p: &mut Painter, top: i32, name: &str) -> Rect {
    p.left(EDGE, top + 65, name, sans(36));
    Rect::new(EDGE + 270, top, ACROSS - 270, TOUCH)
}

pub(crate) fn look_rows(p: &mut Painter, top: i32, look: &Look) {
    let rows = [
        ("Text size", look.text, Action::TextSize),
        ("Line spacing", look.line, Action::LineSpace),
        ("Margins", look.margin, Action::Margins),
    ];
    for (i, (name, step, action)) in rows.into_iter().enumerate() {
        let area = named(p, top + i as i32 * TOUCH, name);
        let part = (step - 1) as f32 / (look.steps - 1) as f32;
        slider(p, area, Some(part), look.steps, action);
    }
}

/// The − and + at the right of a row, for what has too many steps for a bar.
pub(crate) fn steps(p: &mut Painter, area: Rect, action: fn(i8) -> Action) -> (Rect, Rect) {
    let button = |x| Rect::new(x, area.y, 130, area.h);
    let (less, more) = (button(area.right() - 500), button(area.right() - 130));
    let middle = area.y + area.h / 2;
    let sign = |button: Rect| Rect::new(button.x + 48, middle - 2, 34, 5);
    p.canvas.fill(sign(less), BLACK);
    p.canvas.fill(sign(more), BLACK);
    p.canvas.fill(Rect::new(more.x + 63, middle - 17, 5, 34), BLACK);
    p.on(less, action(-1));
    p.on(more, action(1));
    (less, more)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::add::Ways;
    use crate::library::library;
    use crate::shelf::Shelf;
    use crate::ui::touched;
    use vid_gfx::{Canvas, Type};

    fn books(count: usize) -> Vec<Reading> {
        let names = ["A Very Long Title That Goes On And On Past Every Edge Of The Screen", "కన్యాశుల్కము (తొలికూర్పు)", ""];
        let book = |i: usize| Reading {
            card: Card { title: names[i % 3].into(), author: names[(i + 1) % 3].into(), cover: None },
            id: i as i64,
            part: [None, Some(0.4), Some(1.0)][i % 3],
            chapter: names[i % 3].into(),
            within: names[(i + 1) % 3].into(),
            ..Reading::default()
        };
        (0..count).map(book).collect()
    }

    fn touch(draw: impl FnOnce(&mut Painter)) -> Vec<(Rect, Action)> {
        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
        let mut painter = Painter::new(&mut canvas, &mut text);
        draw(&mut painter);
        let touch = painter.touch;
        for (area, action) in &touch {
            if *area == Rect::default() {
                // Only says that the list can be turned that way.
                continue;
            }
            // Links are where the book has them. More room would take taps from the page.
            let least = if matches!(action, Action::Link(_)) { 14 } else { TOUCH };
            assert!(area.w >= least && area.h >= least, "{action:?} is too small to hit: {area:?}");
            let inside = area.x >= 0 && area.y >= 0 && area.right() <= WIDTH && area.bottom() <= HEIGHT;
            assert!(inside, "{action:?} is off the screen: {area:?}");
        }
        touch
    }

    #[test]
    fn home_and_library_work_with_any_number_of_books() {
        use crate::home::{Home, Things};
        let status = Status { time: "9:05".into(), battery: 100, charging: true, light: None, wifi: Some(true) };
        for count in [0, 1, 2, 3, 12] {
            let books = books(count);
            let things = Things {
                status: &status,
                books: &books,
                articles: &[],
                notes: &[],
                today: 20_812,
                ways: Ways { web: true, nearby: true },
            };
            let areas = touch(|p| Home::load("nothing here".into()).draw(p, &things));
            assert_eq!(areas.iter().filter(|(_, action)| matches!(action, Action::Open(_))).count(), count.min(5));
            for (_, area) in areas.iter().map(|(area, action)| (action, area)) {
                assert!(area.bottom() <= BAR, "Home reaches into the bar");
            }
            let areas = touch(|p| {
                library(p, &books, Shelf::default(), 0);
                bar(p, Action::Library);
            });
            // Nothing on the screen covers the bar, and each place can be hit.
            let hit = [134, 402, 670, 938].map(|x| touched(&areas, x, HEIGHT - 40).unwrap());
            assert_eq!(hit, [Action::Home, Action::Library, Action::Tools, Action::Settings]);
        }
        let lines = Shelf { grid: false, ..Shelf::default() };
        let last = touch(|p| library(p, &books(12), lines, 2));
        assert_eq!(touched(&last, 500, 300), Some(Action::Open(10)));
        assert_eq!(touched(&last, 500, 560), Some(Action::Open(11)));
        assert_eq!(touched(&last, 500, 900), None);
        assert!(last.iter().any(|(_, action)| *action == Action::PageBack));
        assert!(!last.iter().any(|(_, action)| *action == Action::NextPage));
    }

    fn articles_like(kinds: &[(Option<f32>, bool, bool)]) -> Vec<Article> {
        let one = |(i, &(part, here, newer)): (usize, &(Option<f32>, bool, bool))| Article {
            title: format!("Article {i} with a title that is much too long for a single line, or even two of them"),
            site: "example.com".into(),
            day: "5 Dec 2026".into(),
            status: "Status".into(),
            here,
            file: Some(format!("{i}.md")),
            part,
            newer,
            busy: false,
            glance: Arc::new(Glance { words: 1000, opening: "Some words. ".repeat(20), picture: None }),
            recent: kinds.len() - i,
        };
        kinds.iter().enumerate().map(one).collect()
    }

    #[test]
    fn articles_to_go_on_with_come_first() {
        let kinds = [
            (None, false, false),
            (Some(1.0), true, false),
            (Some(0.2), true, false),
            (None, true, false),
            (Some(1.0), true, true),
            (Some(0.9), true, false),
        ];
        let few = articles_like(&kinds);
        assert_eq!(in_order(&few), [5, 2, 3, 4, 0, 1]);
        use crate::shelf::Sort;
        let mut shelf = Shelf::default();
        assert_eq!(shelf.order_articles(&few), in_order(&few));
        assert_eq!(Shelf::stages(few.iter().map(Article::stage)).len(), 4);
        shelf.stage = Some(Stage::Started);
        assert_eq!(shelf.order_articles(&few), [5, 2]);
        for sort in [Sort::Added, Sort::Title] {
            shelf.sort = sort;
            assert_eq!(shelf.order_articles(&few), [2, 5]);
        }
        let times: Vec<String> = few.iter().map(Article::time).collect();
        assert_eq!(times, ["5 min, on server", "Status", "4 min left", "5 min", "Status", "1 min left"]);
    }

    #[test]
    fn the_tools_lead_only_to_what_works() {
        let all = [Action::Storage, Action::Tailscale, Action::Terminal];
        for (terminal, count) in [(true, 3), (false, 2)] {
            let areas = touch(|p| tools(p, "2 GB free", ("On", true), terminal));
            assert_eq!(areas.iter().map(|area| area.1).collect::<Vec<_>>(), all[..count]);
        }
    }

    #[test]
    fn the_end_of_an_article_leads_on() {
        let actions = |next| touch(|p| the_end(p, "An article", next, 3, 7)).into_iter().map(|area| area.1);
        assert_eq!(
            actions(Some("Another")).collect::<Vec<_>>(),
            [Action::Close, Action::NextArticle, Action::Articles]
        );
        assert_eq!(actions(None).collect::<Vec<_>>(), [Action::Close, Action::Articles]);
    }

    #[test]
    fn storage_offers_what_can_be_deleted() {
        for sizes in [None, Some([0; 3]), Some([1 << 40, 5, 1 << 50])] {
            for drive in [None, Some((0, 0)), Some((1 << 30, 3 << 30))] {
                let largest =
                    (0..LARGEST).map(|i| ("A long name ".repeat(20), "Book".into(), 1 << 30, Action::DeleteListed(i)));
                let mut delete = vec![("Page counts".into(), "Again".into(), 5, Action::ClearSpare)];
                delete.push(("Finished articles".into(), "3 articles".into(), 5, Action::DeleteFinished));
                delete.extend(largest);
                let expected: Vec<Action> = [Action::Tools].into_iter().chain(delete.iter().map(|it| it.3)).collect();
                let areas = touch(|p| storage(p, &Room { drive, sizes, delete }));
                assert_eq!(areas.iter().map(|area| area.1).collect::<Vec<_>>(), expected);
                assert!(areas.iter().all(|(area, _)| area.bottom() < HEIGHT - 60), "over the hint");
            }
        }
    }

    #[test]
    fn every_letter_of_a_key_can_be_typed_and_reached() {
        let letters = "tskey-auth-kAbC123CNTRL-".chars().cycle();
        for count in [0, 1, 4, 23, 24, 61, 96] {
            let key: String = letters.clone().take(count).collect();
            for at in [0, count / 2, count] {
                let areas = touch(|p| tailscale_key(p, &key, at, count % 2 == 1, "Not complete yet."));
                assert_eq!(
                    areas.iter().filter(|(_, action)| matches!(action, Action::Caret(_))).count(),
                    count.div_ceil(4)
                );
            }
        }
        let mut found = String::new();
        for capitals in [false, true] {
            let areas = touch(|p| tailscale_key(p, "", 0, capitals, ""));
            found.extend(areas.iter().filter_map(|area| if let Action::Key(key) = area.1 { Some(key) } else { None }));
        }
        assert!(('a'..='z').chain('A'..='Z').chain('0'..='9').chain(['-']).all(|letter| found.contains(letter)));
    }

    #[test]
    fn tailscale_offers_only_what_can_be_done() {
        let actions = |tail: Tail| touch(|p| tailscale(p, &tail)).into_iter().map(|area| area.1).collect::<Vec<_>>();
        let tail = |installed, address, on, busy, file| Tail {
            installed,
            address,
            on,
            server: Some("a-very-long-name-of-a-machine.and-of-a-network-too.ts.net:4780"),
            busy,
            said: "Tailscale did not accept this key. It may be mistyped, used before or expired.",
            file,
            sure: true,
        };
        use Action::*;
        let here = Some("100.64.0.7");
        assert_eq!(actions(tail(false, None, true, None, true)), [Tools, TypeServer]);
        assert_eq!(actions(tail(true, None, true, None, false)), [Tools, TypeKey, TypeServer]);
        assert_eq!(actions(tail(true, None, true, None, true)), [Tools, TypeKey, TypeServer, SignInFromFile]);
        assert_eq!(actions(tail(true, here, true, None, true)), [Tools, Switch, TypeServer, Try, SignOut]);
        assert_eq!(actions(tail(true, here, false, None, true)), [Tools, Switch, TypeServer, SignOut]);
        assert_eq!(actions(tail(true, None, true, Some("Wait\u{2026}"), true)), [Tools]);
    }

    #[test]
    fn an_address_can_be_typed() {
        for address in ["", "100.64.0.7:4780", &"long-name.".repeat(8)] {
            let areas = touch(|p| server_address(p, address, ""));
            let keys: String =
                areas.iter().filter_map(|area| if let Action::Key(key) = area.1 { Some(key) } else { None }).collect();
            assert!(('a'..='z').chain('0'..='9').chain(['.', ':', '-']).all(|letter| keys.contains(letter)));
            assert_eq!(touched(&areas, 900, 1400), Some(Action::SaveServer));
        }
    }

    #[test]
    fn the_address_of_a_page_can_be_typed() {
        for address in ["", "example.com", &"long/".repeat(60)] {
            let mut keys = String::new();
            for capitals in [false, true] {
                let areas =
                    touch(|p| web_page(p, ("Add articles", Action::ImportArticles), address, Some(capitals), ""));
                keys.extend(
                    areas.iter().filter_map(|area| if let Action::Key(key) = area.1 { Some(key) } else { None }),
                );
                assert_eq!(touched(&areas, 960, 1400), Some(Action::GetPage));
            }
            assert!("abzAZ019./_?=&%#~:-".chars().all(|sign| keys.contains(sign)), "{keys}");
            let areas = touch(|p| web_page(p, ("Add articles", Action::ImportArticles), address, None, ""));
            assert_eq!(areas.iter().map(|area| area.1).collect::<Vec<_>>(), [Action::ImportArticles]);
        }
    }

    #[test]
    fn articles_work_with_any_number_and_any_names() {
        let make = |i: usize| Article {
            title: [
                "A Very Long Title That Goes On And On Past Every Edge Of The Screen And Still Further",
                "\u{c15}",
                "",
            ][i % 3]
                .into(),
            site: ["a-very-long-name-of-a-site-that-goes-on-and-on-and-on.example.com", ""][i % 2].into(),
            day: "25 Dec 2026".into(),
            status: ["Fetching\u{2026}", "On the server"][i % 2].into(),
            here: i.is_multiple_of(2),
            file: None,
            part: None,
            newer: false,
            busy: i.is_multiple_of(5),
            glance: Arc::new(Glance {
                words: i as u32 * 100,
                opening: ["Many words that go on. ".repeat(20), String::new()][i % 2].clone(),
                picture: (i % 3 == 1).then(|| vid_gfx::Image::new(PICTURE.0, 60, vec![9; PICTURE.0 * 60])),
            }),
            recent: 0,
        };
        for count in [0, 1, 6, 7, 40] {
            let all: Vec<Article> = (0..count).map(make).collect();
            for grid in [true, false] {
                let shelf = Shelf { grid, ..Shelf::default() };
                let areas = touch(|p| articles(p, &all, shelf, 0, "None"));
                let shown = areas.iter().filter(|(_, action)| matches!(action, Action::Article(_))).count();
                assert_eq!(shown, count.min(COVERS));
            }
        }
    }

    #[test]
    fn notes_can_be_listed() {
        let note = |words: &str, remark: &str| Note {
            from: 1,
            at: Place::default(),
            words: words.into(),
            remark: remark.into(),
            book: "War and Peace".into(),
            place: "Chapter XIV".into(),
            day: "Today".into(),
        };
        let all: Vec<Note> = (0..7).map(|i| note(if i == 6 { "caps were doffed" } else { "too low" }, "")).collect();
        let first = touch(|p| notes(p, &all.iter().collect::<Vec<_>>(), NoteShelf::default(), 0));
        assert!(first.iter().any(|(_, action)| *action == Action::NextPage));
        touch(|p| notes(p, &[&note("long ".repeat(80).trim(), "mine")], NoteShelf::default(), 0));
        touch(|p| notes(p, &[], NoteShelf::default(), 0));
    }

    #[test]
    fn photos_are_told_from_drawings() {
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        canvas.fill(Rect::new(300, 400, 200, 300), 90);
        // Only the photo, though the book gives it the whole width.
        assert_eq!(photo(&canvas, Rect::new(72, 380, 928, 400)), Some(Rect::new(300, 400, 200, 300)));
        assert_eq!(photo(&canvas, Rect::new(72, 800, 928, 400)), None);
        // Lines on white paper.
        (0..20).for_each(|i| canvas.fill(Rect::new(72, 800 + i * 20, 900, 3), BLACK));
        assert_eq!(photo(&canvas, Rect::new(72, 800, 928, 400)), None);
        assert_eq!(photo(&canvas, Rect::new(72, 1400, 928, 400)), None);
    }

    #[test]
    fn reader_touches_do_what_they_look_like() {
        let book = &books(2)[1];
        let pixels = vec![255; (WIDTH * HEIGHT) as usize];
        let page = Page {
            book,
            pixels: &pixels,
            pictures: Vec::new(),
            number: 1,
            pages: 9,
            whole: None,
            bookmarked: false,
            fixed: false,
            marked: Vec::new(),
            handles: None,
            found: Vec::new(),
            opening: None,
            links: Vec::new(),
            target: None,
            back: false,
            results: false,
        };
        let areas = touch(|p| reader(p, &page));
        assert_eq!(touched(&areas, 900, 700), Some(Action::NextPage));
        assert_eq!(touched(&areas, 100, 700), Some(Action::PageBack));
        for (x, y) in [(500, 60), (536, 724), (300, 500), (536, HEIGHT - 60), (1000, HEIGHT - 20)] {
            assert_eq!(touched(&areas, x, y), Some(Action::Menu));
        }
        for y in [200, 700, 1200] {
            assert_eq!([60, 1010].map(|x| touched(&areas, x, y)), [Some(Action::PageBack), Some(Action::NextPage)]);
        }

        // Two notes close to each other, and the way back.
        let near = [Rect::new(500, 600, 14, 22), Rect::new(530, 600, 14, 22)];
        let linked = Page {
            pictures: Vec::new(),
            marked: Vec::new(),
            found: Vec::new(),
            links: near.into(),
            back: true,
            ..page
        };
        let areas = touch(|p| reader(p, &linked));
        assert_eq!([507, 480, 537, 565].map(|x| touched(&areas, x, 611)), [0, 0, 1, 1].map(|i| Some(Action::Link(i))));
        assert_eq!(touched(&areas, 507, 590), Some(Action::Link(1)));
        assert_eq!(touched(&areas, 507, 700), Some(Action::Menu));
        assert_eq!(touched(&areas, 507, 1100), Some(Action::NextPage));
        assert_eq!(touched(&areas, 120, HEIGHT - 50), Some(Action::LinkBack));
        assert_eq!(touched(&areas, 120, HEIGHT - 200), Some(Action::PageBack));
        let page = Page { links: Vec::new(), back: false, ..linked };

        let areas = touch(|p| reader_menu(p, &page, &Look { text: 1, line: 6, margin: 3, steps: 6 }, None));
        assert_eq!(touched(&areas, 100, 60), Some(Action::Home));
        assert_eq!(touched(&areas, 536, 60), Some(Action::Contents));
        assert_eq!(touched(&areas, 1000, 60), Some(Action::Bookmark));
        assert_eq!(touched(&areas, 825, 60), Some(Action::Find));
        assert_eq!(touched(&areas, 500, 500), Some(Action::Menu));
        assert_eq!(touched(&areas, 935, 1164), Some(Action::TextSize));
        assert_eq!(touched(&areas, 565, 1372), Some(Action::Margins));

        // With a light there is one more row, above the others.
        let light = Some(Light { level: 10, most: 24 });
        for fixed in [false, true] {
            let page = Page {
                book,
                pixels: &pixels,
                pictures: Vec::new(),
                marked: Vec::new(),
                found: Vec::new(),
                links: Vec::new(),
                fixed,
                ..page
            };
            let areas = touch(|p| reader_menu(p, &page, &Look { text: 1, line: 6, margin: 3, steps: 6 }, light));
            assert_eq!([350, 536, 980].map(|x| touched(&areas, x, 1060)), [Some(Action::LightAt); 3]);
        }
    }
}
