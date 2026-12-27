//! The Library, and the screens for bringing books and articles into it.

use crate::import::{Folder, Import, Shop, State};
use crate::screens::{
    ACROSS, COVERS, END, Note, Reading, SEARCH, Searching, Stage, cover_area, header, many, nothing, pager, title,
};
use crate::search::Search;
use crate::shelf::{Format, NoteShelf, NoteSort, Popup, Shelf, Sort, Tab, stage_name};
use crate::sources::Source;
use crate::storage::size;
use crate::ui::{Action, BAR, EDGE, Painter, ROUND, TOUCH, WIDTH, off, sans, serif, soft};
use std::path::Path;
use vid_gfx::{BLACK, Rect, Style, WHITE};

/// Lines on a page.
pub const LINES: usize = 5;
/// Where the second row of the top starts, and where the books start below it.
const SECOND: i32 = 122;
pub const BELOW: i32 = SECOND + TOUCH + 6;
/// How long the words in the second row can get.
const WORDS: i32 = ACROSS - 270;
/// Lines of choices on a page of the popup.
const CHOICES: usize = 7;

/// Every book, as the reader has arranged them.
pub fn library(p: &mut Painter, books: &[Reading], shelf: Shelf, page: usize) {
    let found = shelf.order(books);
    let words = in_words(shelf, false);
    top(p, Tab::Books, (!books.is_empty()).then_some(&words), Some(shelf.grid));
    if books.is_empty() {
        p.left(EDGE, 270, "No books yet", serif(44));
        let button = Rect::new(EDGE - 5, 320, 360, TOUCH + 10);
        p.button(button, "Add books", true, Action::Import);
        return;
    }

    let shown = if shelf.grid {
        for (place, &i) in found.iter().skip(page * COVERS).take(COVERS).enumerate() {
            cover(p, i, &books[i], cover_area(place));
        }
        COVERS
    } else {
        let tall = (END - BELOW) / LINES as i32;
        for (row, &i) in found.iter().skip(page * LINES).take(LINES).enumerate() {
            line(p, i, &books[i], Rect::new(EDGE, BELOW + row as i32 * tall, ACROSS, tall));
        }
        LINES
    };
    if found.is_empty() {
        nothing_left(p, BELOW, "book", shelf);
    }
    pager(p, BAR, page, found.len().div_ceil(shown), false);
}

/// Why there is nothing, and the way back to all of them.
pub fn nothing_left(p: &mut Painter, y: i32, thing: &str, shelf: Shelf) {
    if shelf.is_whole() {
        return nothing(p, y, thing, None);
    }
    let names: Vec<&str> = shelf.stage.map(stage_name).into_iter().chain(shelf.format.map(Format::name)).collect();
    p.left(EDGE, y + 90, &format!("Nothing under \u{201c}{}\u{201d}", names.join(", ")), serif(44));
    p.button(Rect::new(EDGE - 5, y + 150, 300, TOUCH + 10), "Show all", true, Action::Unfilter);
}

/// The top of the Library. First its three parts, with a line under the one that
/// is shown, search, and a plus for more. Below, in words, the order and what is
/// filtered, and covers or lines if there is a choice. An empty part has only
/// the names.
pub fn top(p: &mut Painter, tab: Tab, words: Option<&str>, grid: Option<bool>) {
    let mut x = EDGE;
    for (other, name, action) in Tab::ALL {
        let style = serif(48);
        let wide = p.text.width(name, style);
        p.left(x, 90, name, if other == tab { style } else { soft(style) });
        if other == tab {
            p.canvas.round(Rect::new(x, 107, wide, 6), 3, BLACK);
        }
        p.on(Rect::new((x - 24).max(0), 0, wide + 48, SECOND), action);
        x += wide + 48;
    }
    let Some(words) = words else { return };
    let right = WIDTH - EDGE;
    let add = match tab {
        Tab::Books => Some(Action::Import),
        Tab::Articles => Some(Action::ImportArticles),
        // They are made in the books.
        Tab::Notes => None,
    };
    if let Some(add) = add {
        p.glass(right - 144, 54);
        p.on(Rect::new(WIDTH - 249, 0, 104, SECOND), Action::Search);
        p.plus(right - 21, 74, 21);
        p.on(Rect::new(WIDTH - 145, 0, 145, SECOND), add);
    } else {
        p.glass(right - 42, 54);
        p.on(Rect::new(WIDTH - 145, 0, 145, SECOND), Action::Search);
    }

    let words = p.text.shorten(words, sans(32), WORDS);
    let end = EDGE + p.left(EDGE, SECOND + 62, &words, sans(32));
    p.fold(end + 16, SECOND + 44, false);
    let area = words_area(p, &words);
    p.on(area, Action::Popup(Popup::Sort));
    if let Some(grid) = grid {
        view_switch(p, grid);
    }
}

fn view_switch(p: &mut Painter, grid: bool) {
    let area = Rect::new(WIDTH - EDGE - 168, SECOND + 19, 168, 64);
    halves(p, area, 20, grid, [|p, x, y, ink| p.tiles(x, y, ink), |p, x, y, ink| p.lines(x, y, ink)]);
    let middle = area.x + area.w / 2;
    p.on(Rect::new(middle - TOUCH, SECOND, TOUCH, TOUCH), Action::Grid(true));
    p.on(Rect::new(middle, SECOND, WIDTH - middle, TOUCH), Action::Grid(false));
}

/// Draws something around a point, in a grey.
type Sign = fn(&mut Painter, i32, i32, u8);

/// Two signs, joined. Black fills the half that is in use.
pub fn halves(p: &mut Painter, area: Rect, bend: i32, first: bool, signs: [Sign; 2]) {
    let half = Rect { w: area.w / 2, ..area };
    p.canvas.round_box(area, bend, 3, BLACK, WHITE);
    let used = if first { half } else { Rect { x: half.right(), ..half } };
    p.canvas.round(used, bend, BLACK);
    // Square where the halves meet.
    let seam = if first { half.right() - bend } else { half.right() };
    p.canvas.fill(Rect::new(seam, used.y, bend, used.h), BLACK);
    for (i, sign) in signs.into_iter().enumerate() {
        let ink = if first == (i == 0) { WHITE } else { BLACK };
        sign(p, half.x + half.w / 2 + i as i32 * half.w, half.y + half.h / 2, ink);
    }
}

/// "Last opened, Finished, PDF": what is filtered is said, or books would seem to
/// be missing.
pub fn in_words(shelf: Shelf, articles: bool) -> String {
    let filters = shelf.stage.map(stage_name).into_iter().chain(shelf.format.map(Format::name));
    std::iter::once(shelf.sort.name(articles)).chain(filters).collect::<Vec<_>>().join(", ")
}

/// The same for notes: "Newest first, War and Peace".
pub fn notes_in_words(shelf: NoteShelf, notes: &[&Note]) -> String {
    let book = notes.iter().find(|note| Some(note.from) == shelf.book);
    book.map_or(shelf.sort.name().into(), |note| format!("{}, {}", shelf.sort.name(), note.book))
}

fn words_area(p: &mut Painter, words: &str) -> Rect {
    Rect::new(EDGE - 20, SECOND, p.text.width(words, sans(32)) + 90, TOUCH)
}

/// One choice: its name, what it does, and if it is the present one.
type Choice<'a> = (&'a str, Action, bool);

/// A part of the popup that unfolds.
pub struct Part<'a> {
    name: &'static str,
    popup: Popup,
    choices: Vec<Choice<'a>>,
}

/// What can be changed about books or articles.
pub fn shelf_parts(shelf: Shelf, stages: &[Stage], formats: &[Format], articles: bool) -> Vec<Part<'static>> {
    let sorts = Sort::ALL.map(|sort| (sort.name(articles), Action::Sort(sort), shelf.sort == sort));
    let mut parts = vec![Part { name: "Sort by", popup: Popup::Sort, choices: sorts.into() }];
    if !stages.is_empty() || shelf.stage.is_some() {
        let some = stages.iter().map(|&it| (stage_name(it), Action::Stage(Some(it)), shelf.stage == Some(it)));
        let all = ("All", Action::Stage(None), shelf.stage.is_none());
        parts.push(Part { name: "Show", popup: Popup::Stage, choices: std::iter::once(all).chain(some).collect() });
    }
    if !formats.is_empty() || shelf.format.is_some() {
        let some = formats.iter().map(|&it| (it.name(), Action::Format(Some(it)), shelf.format == Some(it)));
        let all = ("All", Action::Format(None), shelf.format.is_none());
        parts.push(Part { name: "Format", popup: Popup::Format, choices: std::iter::once(all).chain(some).collect() });
    }
    parts
}

/// And about notes. The books unfold at the page with the present one.
pub fn note_parts<'a>(shelf: NoteShelf, notes: &[&'a Note]) -> Vec<Part<'a>> {
    let sorts = NoteSort::ALL.map(|sort| (sort.name(), Action::SortNotes(sort), shelf.sort == sort));
    let mut parts = vec![Part { name: "Sort by", popup: Popup::Sort, choices: sorts.into() }];
    let books = NoteShelf::books(notes);
    if !books.is_empty() {
        let some = books.into_iter().map(|(id, title)| (title, Action::NotesOf(Some(id)), shelf.book == Some(id)));
        let all = ("All", Action::NotesOf(None), shelf.book.is_none());
        let choices: Vec<Choice> = std::iter::once(all).chain(some).collect();
        let page = choices.iter().position(|choice| choice.2).unwrap_or(0) / CHOICES;
        parts.push(Part { name: "Show", popup: Popup::Book(page), choices });
    }
    parts
}

/// The order and the filters, below the words that say them. Each unfolds in its
/// place, and what a tap changes can be seen beside them.
pub fn popup(p: &mut Painter, words: &str, parts: &[Part], open: Popup) {
    // The short names of formats fit side by side.
    let beside = if open == Popup::Format { 2 } else { 1 };
    let page = if let Popup::Book(page) = open { page } else { 0 };
    let is_open = |part: &Part| std::mem::discriminant(&part.popup) == std::mem::discriminant(&open);
    let lines = |part: &Part| part.choices.chunks(beside).skip(page * CHOICES).take(CHOICES).count();
    let pages = |part: &Part| part.choices.len().div_ceil(beside * CHOICES);
    let unfolded = |part: &Part| if is_open(part) { lines(part) } else { 0 };
    let rows: usize = parts.iter().map(|part| 1 + unfolded(part)).sum();

    let area = Rect::new(EDGE - 36, SECOND + 94, 580, rows as i32 * TOUCH + 28);
    // Anywhere else puts it away, and so do the words.
    p.touch.clear();
    p.on(Rect::new(0, 0, WIDTH, BAR), Action::Popup(Popup::Away));
    let words = p.text.shorten(words, sans(32), WORDS);
    let words = words_area(p, &words);
    p.on(words, Action::Popup(Popup::Away));
    p.canvas.round_box(area, 2 * ROUND, 3, BLACK, WHITE);
    // It points at them.
    let tip = |lower: f32| {
        let (x, y) = ((EDGE + 70) as f32, area.y as f32 + 3.0);
        [(x - 20.0 + lower, y), (x, y - 20.0 + lower), (x + 20.0 - lower, y)]
    };
    p.canvas.shape(&tip(0.0), BLACK);
    p.canvas.shape(&tip(4.0), WHITE);

    let (left, right) = (area.x + 40, area.right() - 40);
    let mut row = Rect::new(area.x, area.y + 14, area.w, TOUCH);
    for part in parts {
        let here = is_open(part);
        p.left(left, row.y + 65, part.name, soft(sans(34)));
        p.fold(right - 30, row.y + 44, here);
        if !here {
            let value = part.choices.iter().find(|choice| choice.2).map_or("", |choice| choice.0);
            let value = p.text.shorten(value, sans(34), 310);
            p.right(right - 54, row.y + 65, &value, sans(34));
        }
        p.on(row, Action::Popup(if here { Popup::Folded } else { part.popup }));
        row.y += TOUCH;
        if !here {
            continue;
        }
        for line in part.choices.chunks(beside).skip(page * CHOICES).take(CHOICES) {
            for (i, &(name, action, chosen)) in line.iter().enumerate() {
                let wide = area.w / beside as i32;
                let cell = Rect { x: area.x + i as i32 * wide, w: wide, ..row };
                p.short(cell.x + 96, row.y + 65, wide - 96 - 36, name, sans(36));
                if chosen {
                    p.tick(cell.x + 44, row.y + 40);
                }
                p.on(cell, action);
            }
            row.y += TOUCH;
        }
        let turn = [Popup::Book(page.saturating_sub(1)), Popup::Book(page + 1)].map(Action::Popup);
        p.rail((area.right() - 20, row.y - lines(part) as i32 * TOUCH, row.y), page, pages(part), turn);
    }
}

/// A cover with its title, and how far the reader is.
fn cover(p: &mut Painter, i: usize, book: &Reading, area: Rect) {
    p.cover(&book.card, area);
    p.short(area.x, area.bottom() + 44, area.w, book.short_title(), serif(30));
    if book.part.is_some() {
        p.short(area.x, area.bottom() + 82, area.w, &book.status(), soft(sans(26)));
    }
    p.on(Rect { h: area.h + 96, ..area }, Action::Open(i));
}

/// A book in one line.
pub fn line(p: &mut Painter, i: usize, book: &Reading, area: Rect) {
    p.cover(&book.card, Rect::new(area.x, area.y + 14, 124, area.h - 28));
    let (x, wide) = (area.x + 164, area.w - 164 - 170);
    // The title and the author, in the middle beside the cover.
    let lines = if p.text.width(&book.card.title, serif(42)) > wide { 2 } else { 1 };
    let y = area.y + area.h / 2 + if lines == 2 { -36 } else { -8 };
    let y = p.block((x, y), wide, lines, &book.card.title, serif(42), 52);
    p.short(x, y, wide, &book.card.author, soft(sans(30)));
    if book.part.is_some() {
        p.right(area.right(), area.y + area.h / 2 + 11, &book.status(), soft(sans(32)));
    }
    p.on(area, Action::Open(i));
}

/// Lines that lead somewhere. The grey ones cannot be used.
fn choices(p: &mut Painter, top: i32, tall: i32, rows: &[(&str, &str, Option<Action>)]) -> i32 {
    for (i, &(name, detail, action)) in rows.iter().enumerate() {
        let area = Rect::new(EDGE, top + i as i32 * tall, ACROSS, tall);
        let (first, second) =
            if action.is_some() { (serif(44), soft(sans(30))) } else { (off(serif(44)), off(sans(30))) };
        let middle = area.y + tall / 2 - if detail.is_empty() { -20 } else { 0 };
        p.short(area.x, middle - 6, area.w - 60, name, first);
        p.short(area.x, middle + 42, area.w - 60, detail, second);
        if let Some(action) = action {
            p.arrow(area.right() - 24, middle - 18, 36, false);
            p.on(area, action);
        }
    }
    top + rows.len() as i32 * tall
}

const NEARBY: (&str, &str, Option<Action>) =
    ("Receive", "From a phone or computer, with LocalSend", Some(Action::Receive));

/// Where books can come from.
pub fn sources(p: &mut Painter, web: bool, nearby: bool) {
    header(p, "Library", Action::Books);
    title(p, "Add books", "");
    let mut rows = vec![("This Kindle", "Other folders on the drive", Some(Action::Folders))];
    rows.extend(nearby.then_some(NEARBY));
    rows.extend(Source::BOOKS.map(|source| (source.name(), source.about(), web.then_some(Action::Shop(source)))));
    choices(p, 256, 150, &rows);
}

/// Where articles can come from. The server says how it stands, and what a tap
/// on it does.
pub fn article_sources(p: &mut Painter, web: bool, nearby: bool, (server, action): (&str, Option<Action>)) {
    header(p, "Library", Action::Articles);
    title(p, "Add articles", "");
    let wikipedia = Source::Wikipedia;
    let mut rows = vec![
        ("A web page", "Type its address", web.then_some(Action::TypePage)),
        (wikipedia.name(), wikipedia.about(), web.then_some(Action::Shop(wikipedia))),
        ("Your server", server, action),
        ("This Kindle", "Other folders on the drive", Some(Action::Folders)),
    ];
    rows.extend(nearby.then_some(NEARBY));
    choices(p, 256, 150, &rows);
}

pub const FOLDERS: usize = 6;

/// Folders of the drive with books in them. None while they are looked for.
pub fn folders(
    p: &mut Painter,
    folders: Option<&[Folder]>,
    articles: bool,
    (name, action): (&str, Action),
    page: usize,
) {
    header(p, name, action);
    title(p, "This Kindle", "");
    match folders {
        None => p.block((EDGE, 340), ACROSS, 1, "Looking\u{2026}", serif(44), 60),
        Some([]) => {
            let text = if articles {
                "No other folder has Markdown or HTML files."
            } else {
                "No other folder has books that vid can read. Amazon\u{2019}s own books are left alone."
            };
            p.block((EDGE, 340), ACROSS, 3, text, serif(44), 60)
        }
        Some(folders) => {
            let rows: Vec<(String, String, usize)> = folders
                .iter()
                .enumerate()
                .skip(page * FOLDERS)
                .take(FOLDERS)
                .map(|(i, folder)| (folder_name(folder).into(), many(folder.files.len() as u32, "file"), i))
                .collect();
            let rows: Vec<_> =
                rows.iter().map(|(name, count, i)| (&**name, &**count, Some(Action::Folder(*i)))).collect();
            choices(p, 256, 156, &rows)
        }
    };
    pager(p, BAR, page, folders.map_or(0, |folders| folders.len().div_ceil(FOLDERS)), false);
}

fn folder_name(folder: &Folder) -> &str {
    if folder.name.is_empty() { "Not in a folder" } else { &folder.name }
}

/// A book that can be brought in, in a list.
struct Row<'a> {
    title: &'a str,
    detail: String,
    state: State,
    action: Action,
}

fn row(p: &mut Painter, area: Rect, row: &Row, get: &str) {
    let room = area.w - 200;
    let y = p.block((area.x, area.y + 62), room, 2, row.title, serif(40), 50);
    p.short(area.x, y - 2, room, &row.detail, soft(sans(30)));
    let (text, style) = match row.state {
        State::Away => (get, sans(36)),
        State::Waiting => ("Waiting", soft(sans(30))),
        State::Coming => ("On its way", soft(sans(30))),
        State::Here(_) => ("Open", sans(36)),
    };
    p.right(area.right(), area.y + 62, text, style);
    p.on(area, row.action);
}

pub const FILES: usize = 5;
const FILE: i32 = 192;

/// The files of one folder. `here` finds a book on the shelf by its file.
pub fn folder(p: &mut Painter, import: &Import, folder: &Folder, page: usize, here: impl Fn(&str) -> Option<usize>) {
    header(p, "This Kindle", Action::Folders);
    let states: Vec<State> = folder.files.iter().map(|found| import.state(&import.name_for(found), &here)).collect();
    if states.iter().filter(|state| **state == State::Away).count() > 1 {
        p.right(WIDTH - EDGE, 78, "Add all", sans(34));
        p.on(Rect::new(WIDTH - 260, 0, 260, 130), Action::AllFiles);
    }
    let name = p.text.shorten(folder_name(folder), serif(60), ACROSS);
    p.left(EDGE, 206, &name, serif(60));
    for (at, (i, found)) in folder.files.iter().enumerate().skip(page * FILES).take(FILES).enumerate() {
        let path = Path::new(&found.name);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let kind = Format::of(&found.name).map_or("", Format::name);
        let line = Row {
            title: &stem,
            detail: format!("{kind}, {}", size(found.size)),
            state: states[i],
            action: Action::File(i),
        };
        row(p, Rect::new(EDGE, 246 + at as i32 * FILE, ACROSS, FILE), &line, "Add");
    }
    pager(p, BAR, page, folder.files.len().div_ceil(FILES), false);
}

/// Books of a free library, five to a page.
pub fn shop(
    p: &mut Painter,
    import: &Import,
    shop: &Shop,
    page: usize,
    searching: Option<&Searching>,
    wifi: bool,
    here: impl Fn(&str) -> Option<usize>,
) {
    let typing = searching.is_some_and(|searching| searching.typing);
    let (name, action) = import.back();
    header(p, name, action);
    let nothing_typed = Search::default();
    let search = searching.map_or(&nothing_typed, |searching| searching.search);
    // The keyboard has no Telugu, and does not need it.
    let hint =
        if shop.source.whole() { "Search in English letters".into() } else { format!("Search {}", shop.source.name()) };
    p.search_box(SEARCH, &search.text, &hint, typing);
    if searching.is_none() {
        // There is nothing to clear, so the cross would only be in the way.
        p.canvas.fill(Rect::new(WIDTH - EDGE - TOUCH, 140, TOUCH - ROUND, 76), WHITE);
        p.touch.retain(|(_, action)| *action != Action::Clear);
    }
    let whole = shop.source.whole();
    let top = 256;
    if typing && !whole {
        // What it had found before is not what is being typed.
        p.keyboard();
        return;
    }
    let found = shop.found(search);
    let rows = if typing { 3 } else { FILES };
    for (at, &i) in found.iter().skip(page * rows).take(rows).enumerate() {
        let offer = &shop.offers[i];
        let line = Row {
            title: &offer.title,
            detail: offer.author.clone(),
            state: import.state(&offer.file, &here),
            action: Action::Offer(i),
        };
        row(p, Rect::new(EDGE, top + at as i32 * FILE, ACROSS, FILE), &line, "Get");
    }
    let shown = found.len().saturating_sub(page * rows).min(rows) as i32;
    if typing {
        p.keyboard();
        return;
    }
    if shown == 0 {
        let text = match &shop.trouble {
            Some(trouble) => trouble.clone(),
            None if shop.asking() => format!("Asking {}\u{2026}", shop.source.name()),
            None if search.text.trim().is_empty() => "There is nothing here.".into(),
            None => format!("Nothing matches \u{201c}{}\u{201d}.", search.text.trim()),
        };
        let y = p.block((EDGE, top + 90), ACROSS, 4, &text, serif(44), 60);
        if shop.trouble.is_some() {
            p.button(Rect::new(EDGE - 5, y, 300, TOUCH + 10), "Try again", true, Action::Shop(shop.source));
            if wifi {
                p.button(Rect::new(EDGE + 315, y, 240, TOUCH + 10), "Wi-Fi", false, Action::Wifi);
            }
        }
    }
    pager(p, BAR, page, found.len().div_ceil(rows), shop.more());
}

/// A switch, on or off, that ends at `right`.
pub fn switch(p: &mut Painter, right: i32, middle: i32, on: bool) {
    let area = Rect::new(right - 92, middle - 26, 92, 52);
    if on {
        p.canvas.round(area, 26, BLACK);
        p.canvas.round(Rect::new(area.right() - 46, area.y + 6, 40, 40), 20, WHITE);
    } else {
        p.canvas.round_box(area, 26, 4, BLACK, WHITE);
        p.canvas.round(Rect::new(area.x + 10, area.y + 10, 32, 32), 16, BLACK);
    }
}

/// White on black, for the one thing to do on a screen.
pub fn main_button(p: &mut Painter, y: i32, name: &str, action: Action) {
    let area = Rect::new(EDGE, y, ACROSS, TOUCH + 16);
    p.canvas.round(area.inset(2), ROUND, BLACK);
    p.middle(area, name, Style { grey: WHITE, ..sans(36) });
    p.on(area, action);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Card;
    use crate::ui::{HEIGHT, touched};
    use vid_gfx::{Canvas, Type};

    fn books(count: usize) -> Vec<Reading> {
        let kinds = ["epub", "pdf", "mobi", "fb2", "cbz", "txt", "md", "html"];
        let titles = ["A Very Long Title That Goes On And On Past Every Edge", "కన్యాశుల్కము (తొలికూర్పు)", ""];
        let book = |i: usize| Reading {
            id: i as i64,
            file: format!("{i}.{}", kinds[i % 8]),
            card: Card { title: titles[i % 3].into(), author: titles[(i + 1) % 3].into(), cover: None },
            part: [None, Some(0.4), Some(1.0)][i % 3],
            ..Reading::default()
        };
        (0..count).map(book).collect()
    }

    fn touch(draw: impl FnOnce(&mut Painter)) -> Vec<(Rect, Action)> {
        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
        let mut painter = Painter::new(&mut canvas, &mut text);
        draw(&mut painter);
        for (area, action) in &painter.touch {
            if *area == Rect::default() {
                // Only says that the list can be turned that way.
                continue;
            }
            assert!(area.w >= TOUCH && area.h >= TOUCH, "{action:?} is too small to hit: {area:?}");
            let inside = area.x >= 0 && area.y >= 0 && area.right() <= WIDTH && area.bottom() <= BAR;
            assert!(inside, "{action:?} reaches too far: {area:?}");
        }
        painter.touch
    }

    fn opens(areas: &[(Rect, Action)]) -> Vec<usize> {
        areas.iter().filter_map(|area| if let Action::Open(i) = area.1 { Some(i) } else { None }).collect()
    }

    #[test]
    fn covers_and_lines_show_the_same_books() {
        for grid in [false, true] {
            let shelf = Shelf { grid, ..Shelf::default() };
            for count in [0, 1, 2, 6, 7, 40] {
                let books = books(count);
                let (mut seen, mut page) = (Vec::new(), 0);
                loop {
                    let areas = touch(|p| library(p, &books, shelf, page));
                    assert!(areas.iter().any(|area| area.1 == Action::Import));
                    // No book lies under the arrows or the line of formats.
                    let lists = areas.iter().filter(|area| matches!(area.1, Action::Open(_)));
                    assert!(lists.clone().all(|(area, _)| area.y >= 130 && area.bottom() <= END));
                    let own = lists.map(|(a, _)| touched(&areas, a.x + a.w / 2, a.y + a.h / 2)).collect::<Vec<_>>();
                    assert_eq!(own.len(), opens(&areas).len());
                    seen.extend(opens(&areas));
                    page += 1;
                    if !areas.iter().any(|area| area.1 == Action::NextPage) {
                        break;
                    }
                }
                assert_eq!(seen, (0..count).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn every_filter_can_be_chosen() {
        let books = books(8);
        let open = |books: &[Reading], part| {
            touch(|p| {
                library(p, books, Shelf::default(), 0);
                let stages = Shelf::stages(books.iter().map(Reading::stage));
                let parts = shelf_parts(Shelf::default(), &stages, &Shelf::formats(books), false);
                popup(p, "Last opened", &parts, part);
            })
        };
        for (part, choices) in [(Popup::Folded, 0), (Popup::Sort, 3), (Popup::Stage, 4), (Popup::Format, 9)] {
            let areas = open(&books, part);
            // The two that put it away, and three that unfold.
            assert_eq!(areas.len(), 5 + choices);
            // Every choice can be hit, and no book lies under them.
            for (area, action) in &areas[1..] {
                assert_eq!(touched(&areas, area.x + area.w / 2, area.y + area.h / 2), Some(*action));
            }
            assert!(opens(&areas).is_empty());
        }
        for (i, (format, _)) in Format::ALL.into_iter().enumerate() {
            let shelf = Shelf { format: Some(format), ..Shelf::default() };
            assert_eq!(opens(&touch(|p| library(p, &books, shelf, 0))), [i]);
        }
        let shelf = Shelf { stage: Some(Stage::Finished), ..Shelf::default() };
        assert_eq!(opens(&touch(|p| library(p, &books, shelf, 0))), [2, 5]);
        // If nothing is left, there is a way back to the others.
        let areas = touch(|p| library(p, &books[..2], shelf, 0));
        assert!(opens(&areas).is_empty() && areas.iter().any(|area| area.1 == Action::Unfilter));
        // One format, and one stage, is no choice.
        assert_eq!(open(&books[..1], Popup::Sort).len(), 3 + 3);
    }

    #[test]
    fn notes_of_any_book_can_be_chosen() {
        let note = |i: i64| Note {
            from: i,
            at: vidpdf::Place::default(),
            words: "words ".repeat(40),
            remark: String::new(),
            book: "A very long title, ".repeat(i as usize % 4 + 1),
            place: String::new(),
            day: "Today".into(),
        };
        for count in [1, 2, 6, 7, 30] {
            let notes: Vec<Note> = (0..count).map(note).collect();
            let notes: Vec<&Note> = notes.iter().collect();
            for chosen in [None, Some(count - 1)] {
                let shelf = NoteShelf { book: chosen, ..NoteShelf::default() };
                let parts = note_parts(shelf, &notes);
                assert_eq!(parts.len(), if count > 1 { 2 } else { 1 });
                let Some(last) = parts.get(1) else { continue };
                // It unfolds where the present one is.
                let Popup::Book(first) = last.popup else { panic!("not the books") };
                assert_eq!(first, chosen.map_or(0, |book| (book as usize + 1) / CHOICES));
                let mut seen = Vec::new();
                for page in 0..(count as usize + 1).div_ceil(CHOICES) {
                    let words = notes_in_words(shelf, &notes);
                    let areas = touch(|p| popup(p, &words, &parts, Popup::Book(page)));
                    seen.extend(areas.iter().filter_map(|area| match area.1 {
                        Action::NotesOf(book) => Some(book),
                        _ => None,
                    }));
                    let next = areas.iter().any(|area| area.1 == Action::Popup(Popup::Book(page + 1)));
                    assert_eq!(next, (page + 1) * CHOICES < count as usize + 1);
                }
                assert_eq!(seen, std::iter::once(None).chain((0..count).map(Some)).collect::<Vec<_>>());
            }
        }
    }

    #[test]
    fn sources_lead_only_to_what_works() {
        let web = |areas: Vec<(Rect, Action)>| areas.iter().filter(|area| matches!(area.1, Action::Shop(_))).count();
        assert_eq!(web(touch(|p| sources(p, true, true))), 3);
        assert_eq!(web(touch(|p| sources(p, false, true))), 0);
        let server = ("Get all 12 articles that are not here yet", Some(Action::GetAll));
        assert_eq!(touch(|p| article_sources(p, true, true, server)).len(), 6);
        assert_eq!(touch(|p| article_sources(p, false, false, ("", None))).len(), 2);
        touch(|p| folders(p, None, false, ("Home", Action::Home), 0));
        touch(|p| folders(p, Some(&[]), true, ("Home", Action::Home), 0));
        let many: Vec<Folder> = (0..8).map(|i| Folder { name: "deep/".repeat(i * 9), files: Vec::new() }).collect();
        let areas = touch(|p| folders(p, Some(&many), false, ("Home", Action::Home), 1));
        assert_eq!(areas.iter().filter(|area| matches!(area.1, Action::Folder(_))).count(), 2);
    }
}
