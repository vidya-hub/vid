//! Home: a grid of cells that the reader fills with widgets, such as the
//! current book or a row of covers. Each has a place and a size in
//! cells, and draws itself to fit whatever size it is given.

use crate::add::{self, Ways};
use crate::screens::{
    ACROSS, Article, Note, Reading, Stage, Status, article_cover, bar, header, in_order, now_reading, pager,
};
use crate::ui::{Action, BAR, EDGE, HEIGHT, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use crate::wifi::waves;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use vid_gfx::{BLACK, Canvas, LINE, Rect, WHITE};
use vid_sync::json::Json;

/// The version of the file that Home is kept in.
const FORMAT: i32 = 1;

/// The grid. Cells are nearly square, and the rows reach to the bar. Widgets
/// have no boxes, so the gaps are wide enough to keep them apart.
const COLUMNS: i32 = 4;
const ROWS: i32 = 5;
const TOP: i32 = 140;
const CELL: (i32, i32) = (199, 203);
const GAP: (i32, i32) = (44, 36);
/// The buttons above it reach down to here.
const BUTTONS: i32 = 112;
/// Room for the dots that say which page of a widget is shown.
const DOTS: i32 = 28;
/// How far a finger moves before it drags something.
const DRAG: i32 = 24;
/// The line around a chosen widget is this far from it.
const AROUND: i32 = 16;
/// How close to the corner a finger has to land.
const NEAR: i32 = 56;
/// The library shows this many widgets on a page.
const SHOWN: usize = 4;
/// More pages of a widget are no use to anyone.
const PAGES: usize = 50;
/// More dots than this are only noise.
const MOST_DOTS: i32 = 24;

/// Where something is, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Place {
    const fn new(x: i32, y: i32, w: i32, h: i32) -> Place {
        Place { x, y, w, h }
    }

    fn area(self) -> Rect {
        let (across, down) = (CELL.0 + GAP.0, CELL.1 + GAP.1);
        Rect::new(EDGE + self.x * across, TOP + self.y * down, self.w * across - GAP.0, self.h * down - GAP.1)
    }

    fn on_grid(self) -> bool {
        self.x >= 0 && self.y >= 0 && self.w > 0 && self.h > 0 && self.x + self.w <= COLUMNS && self.y + self.h <= ROWS
    }

    fn meets(self, other: Place) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }
}

/// Home as it comes.
fn usual() -> Vec<Part> {
    let part = |show, x, y, w, h| Part::new(show, Place::new(x, y, w, h));
    vec![part(Show::Book, 0, 0, 4, 3), part(Show::Books, 0, 3, 4, 2)]
}

/// The same widgets at the same places.
fn same(a: &[Part], b: &[Part]) -> bool {
    a.len() == b.len() && a.iter().all(|a| b.iter().any(|b| a.show == b.show && a.place == b.place))
}

/// Where a new widget of this size can go.
fn room(parts: &[Part], (w, h): (i32, i32)) -> Option<Place> {
    let starts = (0..=ROWS - h).flat_map(|y| (0..=COLUMNS - w).map(move |x| Place { x, y, w, h }));
    starts.into_iter().find(|place| parts.iter().all(|part| !part.place.meets(*place)))
}

/// These widgets and one more. It is as large as it usually is if there is room,
/// or a little smaller. On a full Home the largest that can gives up a row or
/// a column for it.
fn with(parts: &[Part], show: Show) -> Option<Vec<Part>> {
    let (usual, least) = show.sizes();
    let sizes = (least.1..=usual.1).flat_map(|h| (least.0..=usual.0).map(move |w| (w, h)));
    let mut sizes: Vec<(i32, i32)> = sizes.collect();
    sizes.sort_by_key(|(w, h)| -w * h);
    let add = |mut parts: Vec<Part>| {
        let place = sizes.iter().find_map(|size| room(&parts, *size))?;
        parts.push(Part::new(show.clone(), place));
        Some(parts)
    };
    let mut largest: Vec<usize> = (0..parts.len()).collect();
    largest.sort_by_key(|&i| -parts[i].place.w * parts[i].place.h);
    let smaller = largest.into_iter().flat_map(|i| [(i, 0, 1), (i, 1, 0)]).filter_map(|(i, w, h)| {
        let mut parts = parts.to_vec();
        let (_, least) = parts[i].show.sizes();
        let place = &mut parts[i].place;
        (place.w, place.h) = (place.w - w, place.h - h);
        (place.w >= least.0 && place.h >= least.1).then_some(parts)
    });
    std::iter::once(parts.to_vec()).chain(smaller).find_map(add)
}

/// Whatever a changed file says, nothing is there twice or on top of something
/// else.
fn read_parts(list: &[Json]) -> Vec<Part> {
    let words = |json: &Json, name: &str| json.step(name).and_then(Json::words).unwrap_or_default();
    let number = |json: &Json, name: &str| words(json, name).parse().unwrap_or(-1);
    let mut parts: Vec<Part> = Vec::new();
    for part in list {
        let Some(show) = Show::from_words(&words(part, "show"), words(part, "of")) else { continue };
        let (x, y) = (number(part, "column"), number(part, "row"));
        let place = Place { x, y, w: number(part, "columns"), h: number(part, "rows") };
        // Numbers this small cannot run over in the sums of on_grid.
        let sound = (0..COLUMNS).contains(&x) && place.w <= COLUMNS && place.h <= ROWS && y < ROWS && place.on_grid();
        if sound && parts.iter().all(|part| part.show != show && !part.place.meets(place)) {
            parts.push(Part::new(show, place));
        }
    }
    parts
}

fn write_parts(parts: &[Part]) -> Json {
    let number = |number: i32| Json::Number(number.to_string());
    let part = |part: &Part| {
        let (show, of) = part.show.words();
        Json::map([
            ("show", Json::text(show)),
            ("of", Json::text(of)),
            ("column", number(part.place.x)),
            ("row", number(part.place.y)),
            ("columns", number(part.place.w)),
            ("rows", number(part.place.h)),
        ])
    };
    Json::List(parts.iter().map(part).collect())
}

/// What a widget shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Show {
    /// The book being read.
    Book,
    /// One book that stays, by its file.
    OneBook(String),
    /// All books as covers, the last opened first.
    Books,
    BookList,
    /// The next article on this Kindle.
    Next,
    /// One article that stays, by its file.
    OneArticle(String),
    Articles,
    ArticleList,
    Highlights,
    Day,
    /// The places to bring things in from, as small pictures.
    Add,
}

/// A widget that shows the same thing for everyone, with its name in the file.
const PLAIN: [(Show, &str, &str); 9] = [
    (Show::Book, "book", "Current book"),
    (Show::Add, "add", "Add books and articles"),
    (Show::Books, "books", "Books, as covers"),
    (Show::BookList, "book-list", "Books, as a list"),
    (Show::Next, "next", "Next article"),
    (Show::Articles, "articles", "Articles, as covers"),
    (Show::ArticleList, "article-list", "Articles, as a list"),
    (Show::Highlights, "highlights", "Highlights"),
    (Show::Day, "day", "Date"),
];

impl Show {
    /// Columns and rows: the usual size, and the smallest that can be read.
    fn sizes(&self) -> ((i32, i32), (i32, i32)) {
        match self {
            Show::Book => ((4, 3), (1, 1)),
            Show::OneBook(_) => ((2, 2), (1, 1)),
            Show::Books => ((4, 2), (2, 1)),
            Show::BookList | Show::Articles | Show::ArticleList => ((4, 2), (2, 2)),
            Show::Next | Show::OneArticle(_) => ((2, 2), (2, 1)),
            Show::Highlights => ((4, 1), (2, 1)),
            Show::Day => ((2, 1), (1, 1)),
            Show::Add => ((4, 1), (1, 1)),
        }
    }

    /// Its name in the file, and what it is about.
    fn words(&self) -> (&str, &str) {
        match self {
            Show::OneBook(file) => ("one-book", file),
            Show::OneArticle(file) => ("one-article", file),
            plain => (PLAIN.iter().find(|known| known.0 == *plain).map_or("", |known| known.1), ""),
        }
    }

    fn from_words(name: &str, of: String) -> Option<Show> {
        match name {
            "one-book" => Some(Show::OneBook(of)),
            "one-article" => Some(Show::OneArticle(of)),
            name => PLAIN.into_iter().find(|known| known.1 == name).map(|known| known.0),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Part {
    show: Show,
    place: Place,
    /// The page it shows, and how many it has. Not kept.
    page: usize,
    pages: usize,
}

impl Part {
    fn new(show: Show, place: Place) -> Part {
        Part { show, place, page: 0, pages: 1 }
    }
}

/// The shelves of the widget library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Widgets,
    Books,
    Articles,
}

/// What a touch asks for while Home is being arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tap {
    /// Start arranging. Home stays as it was until it is saved.
    Start,
    Save,
    /// Leave without saving; asks first if something would be lost.
    Cancel,
    Throw,
    /// Back to arranging, from the question or the library.
    Back,
    Undo,
    /// Home as it comes. This can be undone too.
    Reset,
    Choose(usize),
    Remove,
    /// Open the library.
    Add(Kind),
    /// Put this one from the library on Home.
    Put(usize),
}

enum Doing {
    Board { chosen: Option<usize> },
    Adding { kind: Kind, page: usize },
    Leaving,
}

/// Home while it is being arranged.
struct Draft {
    /// What is shown again if nothing is saved.
    saved: Vec<Part>,
    /// How it was before each change.
    undo: Vec<Vec<Part>>,
}

/// More steps back than this are not kept.
const STEPS: usize = 50;

/// A finger that drags a widget, or its corner.
struct Pull {
    part: usize,
    corner: bool,
    from: (i32, i32),
    /// Cells moved across and down so far.
    by: (i32, i32),
    /// Where everything goes if the finger lets go now. None if there is no room.
    lands: Option<Vec<Place>>,
    /// The screen without the dotted lines, once the finger has moved.
    under: Vec<u8>,
}

/// The middle of the corner to pull, on the line around a chosen widget.
fn corner(area: Rect) -> (i32, i32) {
    (area.right() + AROUND, area.bottom() + AROUND)
}

/// Everything widgets can show.
pub struct Things<'a> {
    pub status: &'a Status,
    pub books: &'a [Reading],
    pub articles: &'a [Article],
    pub notes: &'a [&'a Note],
    pub today: i64,
    pub ways: Ways,
}

pub struct Home {
    file: PathBuf,
    /// What is shown: the draft, while there is one.
    parts: Vec<Part>,
    draft: Option<Draft>,
    due: bool,
    doing: Doing,
    pull: Option<Pull>,
    /// What the page of the library that was drawn last offers.
    offered: Vec<Show>,
    pub said: Option<&'static str>,
}

const FULL: &str = "There is no room for that. Make something smaller or take it off Home first.";

impl Home {
    pub fn load(file: PathBuf) -> Home {
        let doing = Doing::Board { chosen: None };
        let mut home =
            Home { file, parts: usual(), draft: None, due: false, doing, pull: None, offered: Vec::new(), said: None };
        let json = std::fs::read_to_string(&home.file).ok().and_then(|text| Json::read(&text).ok());
        if let Some(json) = json.filter(|json| json.step("vid").and_then(Json::words) == Some(FORMAT.to_string()))
            && let Some(Json::List(parts)) = json.step("widgets")
        {
            home.parts = read_parts(parts);
        }
        home
    }

    /// Writes Home. What is not saved yet is only in memory.
    pub fn save(&mut self) -> io::Result<()> {
        if self.due {
            let saved = self.draft.as_ref().map_or(&self.parts, |draft| &draft.saved);
            let home = [("vid", Json::Number(FORMAT.to_string())), ("widgets", write_parts(saved))];
            write(&self.file, &(Json::map(home).write() + "\n"))?;
            self.due = false;
        }
        Ok(())
    }

    pub fn has_articles(&self) -> bool {
        let about = |show: &Show| matches!(show, Show::Next | Show::OneArticle(_) | Show::Articles | Show::ArticleList);
        self.parts.iter().any(|part| about(&part.show))
    }

    /// The widget under a finger.
    pub fn at(&self, x: i32, y: i32) -> Option<usize> {
        self.parts.iter().position(|part| part.place.area().contains(x, y))
    }

    /// Shows the next or the last page of a widget; true if there is one.
    pub fn flip(&mut self, part: usize, forward: bool) -> bool {
        let Some(part) = self.parts.get_mut(part) else { return false };
        let page = if forward { part.page + 1 } else { part.page.wrapping_sub(1) };
        let there = page < part.pages;
        if there {
            part.page = page;
        }
        there
    }

    /// Turns a page of the library.
    pub fn turn(&mut self, forward: bool) {
        if let Doing::Adding { page, .. } = &mut self.doing {
            *page = if forward { *page + 1 } else { page.saturating_sub(1) };
        }
    }

    // Arranging

    /// It is being arranged.
    pub fn arranging(&self) -> bool {
        self.draft.is_some()
    }

    /// The reader looks for something to put on Home.
    pub fn adding(&self) -> bool {
        self.draft.is_some() && matches!(self.doing, Doing::Adding { .. })
    }

    /// The draft differs from what was saved.
    fn changed(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| !same(&draft.saved, &self.parts))
    }

    /// Goes on with other widgets, and remembers the ones before.
    fn change(&mut self, parts: Vec<Part>) {
        if same(&parts, &self.parts) {
            return;
        }
        let before = std::mem::replace(&mut self.parts, parts);
        if let Some(draft) = &mut self.draft {
            draft.undo.push(before);
            if draft.undo.len() > STEPS {
                draft.undo.remove(0);
            }
        }
    }

    /// Where everything would go with one widget at a new place. What is in its
    /// way moves to the nearest free cells. None if there are not enough.
    fn make_room(&self, part: usize, place: Place) -> Option<Vec<Place>> {
        if !place.on_grid() {
            return None;
        }
        let mut places: Vec<Place> = self.parts.iter().map(|part| part.place).collect();
        places[part] = place;
        let mut away: Vec<usize> = (0..places.len()).filter(|&i| i != part && places[i].meets(place)).collect();
        // The largest are the hardest to place.
        away.sort_by_key(|&i| -places[i].w * places[i].h);
        while !away.is_empty() {
            let i = away.remove(0);
            let old = places[i];
            let cells = (0..=ROWS - old.h).flat_map(|y| (0..=COLUMNS - old.w).map(move |x| Place { x, y, ..old }));
            let free = |new: &Place| (0..places.len()).all(|j| j == i || away.contains(&j) || !places[j].meets(*new));
            places[i] = cells.filter(free).min_by_key(|new| (new.x - old.x).abs() + (new.y - old.y).abs())?;
        }
        Some(places)
    }

    /// A finger has landed while Home is arranged; it may start to drag.
    pub fn grab(&mut self, x: i32, y: i32) {
        let Doing::Board { chosen } = self.doing else { return };
        let near = |part: &usize| {
            let Some(part) = self.parts.get(*part) else { return false };
            let (cx, cy) = corner(part.place.area());
            (cx - x).pow(2) + (cy - y).pow(2) <= NEAR.pow(2)
        };
        let corner = chosen.filter(near);
        self.pull = corner.or_else(|| self.at(x, y)).map(|part| Pull {
            part,
            corner: corner.is_some(),
            from: (x, y),
            by: (0, 0),
            lands: None,
            under: Vec::new(),
        });
    }

    /// Something is being dragged.
    pub fn pulling(&self) -> bool {
        self.pull.as_ref().is_some_and(|pull| !pull.under.is_empty())
    }

    /// Where the widget would be after moving by some cells.
    fn pulled(&self, pull: &Pull, (across, down): (i32, i32)) -> Place {
        let Part { show, place, .. } = &self.parts[pull.part];
        let (_, least) = show.sizes();
        let (x, y) = (place.x + across, place.y + down);
        if pull.corner {
            let w = (place.w + across).clamp(least.0, COLUMNS - place.x);
            Place { w, h: (place.h + down).clamp(least.1, ROWS - place.y), ..*place }
        } else {
            Place { x: x.clamp(0, COLUMNS - place.w), y: y.clamp(0, ROWS - place.h), ..*place }
        }
    }

    /// The finger has moved. Only the dotted lines are drawn, on a copy of the
    /// screen, so that this takes no longer with full widgets. True if they moved.
    pub fn pull(&mut self, (x, y): (i32, i32), canvas: &mut Canvas) -> bool {
        let Some(mut pull) = self.pull.take() else { return false };
        let far = ((x - pull.from.0) as f32, (y - pull.from.1) as f32);
        let begins = pull.under.is_empty();
        if begins && far.0.abs().max(far.1.abs()) < DRAG as f32 {
            self.pull = Some(pull);
            return false;
        }
        if begins {
            canvas.fade(self.parts[pull.part].place.area().inset(-AROUND - 20));
            pull.under.clone_from(&canvas.pixels);
            self.doing = Doing::Board { chosen: Some(pull.part) };
        }
        // Past the middle of the next cell, so that a still finger does not
        // make it jump to and fro.
        let step = |far: f32, cell: i32, now: i32| {
            let cells = far / cell as f32;
            if (cells - now as f32).abs() > 0.62 { cells.round() as i32 } else { now }
        };
        let by = (step(far.0, CELL.0 + GAP.0, pull.by.0), step(far.1, CELL.1 + GAP.1, pull.by.1));
        let moved = by != pull.by || begins;
        if moved {
            pull.by = by;
            let to = self.pulled(&pull, by);
            pull.lands = self.make_room(pull.part, to);
            canvas.pixels.copy_from_slice(&pull.under);
            for (i, part) in self.parts.iter().enumerate() {
                let new = pull.lands.as_ref().map_or(part.place, |places| places[i]);
                if i == pull.part {
                    // White beside the dots, so that they show on any cover.
                    canvas.outline(to.area().inset(-6), ROUND + 4, 14, 0, WHITE);
                    let dash = if pull.lands.is_some() { 24 } else { 8 };
                    canvas.outline(to.area().inset(-4), ROUND + 2, 8, dash, BLACK);
                } else if new != part.place {
                    canvas.outline(new.area().inset(6), ROUND, 9, 0, WHITE);
                    canvas.outline(new.area().inset(8), ROUND, 4, 12, BLACK);
                }
            }
        }
        self.pull = Some(pull);
        moved
    }

    /// The finger has left the screen; true if it had dragged something.
    pub fn let_go(&mut self) -> bool {
        let Some(pull) = self.pull.take().filter(|pull| !pull.under.is_empty()) else { return false };
        match pull.lands {
            Some(places) => {
                let mut parts = self.parts.clone();
                parts.iter_mut().zip(places).for_each(|(part, place)| part.place = place);
                self.change(parts);
            }
            None => self.said = Some(FULL),
        }
        true
    }

    /// Puts back whatever is being dragged.
    pub fn give_up(&mut self) -> bool {
        let pulled = self.pulling();
        self.pull = None;
        pulled
    }

    pub fn act(&mut self, tap: Tap) {
        match tap {
            Tap::Start => {
                if self.draft.is_none() {
                    self.draft = Some(Draft { saved: self.parts.clone(), undo: Vec::new() });
                }
                self.doing = Doing::Board { chosen: None };
            }
            Tap::Back => self.doing = Doing::Board { chosen: None },
            Tap::Save => {
                self.due |= self.changed();
                self.draft = None;
            }
            Tap::Cancel if self.changed() => self.doing = Doing::Leaving,
            Tap::Cancel | Tap::Throw => {
                if let Some(draft) = self.draft.take() {
                    self.parts = draft.saved;
                }
            }
            Tap::Undo => {
                if let Some(before) = self.draft.as_mut().and_then(|draft| draft.undo.pop()) {
                    self.parts = before;
                }
                self.doing = Doing::Board { chosen: None };
            }
            Tap::Reset => {
                self.change(usual());
                self.doing = Doing::Board { chosen: None };
            }
            Tap::Choose(part) => {
                let before = if let Doing::Board { chosen } = self.doing { chosen } else { None };
                self.doing = Doing::Board { chosen: Some(part).filter(|part| Some(*part) != before) };
            }
            Tap::Add(kind) => self.doing = Doing::Adding { kind, page: 0 },
            Tap::Remove => {
                let Doing::Board { chosen: Some(part) } = self.doing else { return };
                if part < self.parts.len() {
                    let mut parts = self.parts.clone();
                    parts.remove(part);
                    self.change(parts);
                    self.doing = Doing::Board { chosen: None };
                }
            }
            Tap::Put(at) => {
                let Some(show) = self.offered.get(at).cloned() else { return };
                match with(&self.parts, show) {
                    Some(parts) => {
                        self.change(parts);
                        self.doing = Doing::Board { chosen: Some(self.parts.len() - 1) };
                    }
                    None => self.said = Some(FULL),
                }
            }
        }
    }

    // Drawing

    pub fn draw(&mut self, p: &mut Painter, things: &Things) {
        p.left(EDGE, 78, &things.status.time, sans(34));
        p.battery(WIDTH - EDGE, 54, things.status.battery, things.status.charging);
        if let Some(joined) = things.status.wifi {
            waves(p, WIDTH - EDGE - 172, 77, if joined { 4 } else { 0 }, 0.62);
        }
        p.on(Rect::new(0, 0, WIDTH, 130), Action::Panel(true));
        if self.parts.is_empty() {
            p.left(EDGE, 190, "Hold a finger here to add something.", soft(sans(34)));
        }
        for part in 0..self.parts.len() {
            self.draw_part(p, things, part);
        }
    }

    /// Draws one widget again, over itself.
    pub fn redraw(&mut self, p: &mut Painter, things: &Things, part: usize) {
        let Some(area) = self.parts.get(part).map(|part| part.place.area()) else { return };
        p.canvas.fill(area, WHITE);
        p.touch.retain(|(touch, _)| !area.contains(touch.x + touch.w / 2, touch.y + touch.h / 2));
        self.draw_part(p, things, part);
    }

    fn draw_part(&mut self, p: &mut Painter, things: &Things, i: usize) {
        // The current book is only among the others if it has no widget.
        let first = usize::from(self.parts.iter().any(|part| part.show == Show::Book));
        let part = &mut self.parts[i];
        let place = Placed { area: part.place.area(), page: part.page, first };
        part.pages = widget(p, things, &part.show, &place).clamp(1, PAGES);
        if part.page >= part.pages {
            // There is less in it than there was.
            part.page = part.pages - 1;
            p.canvas.fill(place.area, WHITE);
            widget(p, things, &part.show, &Placed { page: part.page, ..place });
        }
    }

    /// Home while it is being arranged: the real thing, but touches choose.
    pub fn arrange(&mut self, p: &mut Painter, things: &Things) {
        let chosen = match self.doing {
            Doing::Adding { kind, page } => return self.library(p, things, kind, page),
            Doing::Board { chosen } => chosen.filter(|&part| part < self.parts.len()),
            Doing::Leaving => None,
        };
        for part in 0..self.parts.len() {
            self.draw_part(p, things, part);
        }
        // The bar stays where it is, and does nothing until this is done.
        bar(p, Action::Home);
        p.canvas.fade(Rect::new(0, BAR, WIDTH, HEIGHT - BAR));
        p.touch.clear();
        // Beside everything, nothing is chosen any more.
        p.on(p.canvas.area(), Action::Arrange(Tap::Back));
        for cell in 0..COLUMNS * ROWS {
            let place = Place::new(cell % COLUMNS, cell / COLUMNS, 1, 1);
            if self.parts.iter().all(|part| !part.place.meets(place)) {
                p.canvas.outline(place.area(), ROUND, 3, 8, LINE);
            }
        }
        for (i, part) in self.parts.iter().enumerate() {
            p.on(part.place.area(), Action::Arrange(Tap::Choose(i)));
        }
        p.left(EDGE, 78, "Cancel", sans(34));
        p.on(Rect::new(0, 0, 240, BUTTONS), Action::Arrange(Tap::Cancel));
        p.button(Rect::new(WIDTH - EDGE - 145, 14, 150, TOUCH), "Save", true, Action::Arrange(Tap::Save));
        p.plus(WIDTH - 300, 66, 19);
        p.on(Rect::new(WIDTH - 355, 0, 110, BUTTONS), Action::Arrange(Tap::Add(Kind::Widgets)));
        if self.draft.as_ref().is_some_and(|draft| !draft.undo.is_empty()) {
            p.undo(WIDTH - 420, 66, 19);
            p.on(Rect::new(WIDTH - 475, 0, 110, BUTTONS), Action::Arrange(Tap::Undo));
        }
        if matches!(self.doing, Doing::Leaving) {
            return leaving(p);
        }
        let Some(part) = chosen.map(|part| &self.parts[part]) else { return };
        let area = part.place.area().inset(-AROUND);
        p.canvas.outline(area, ROUND + 6, 4, 0, BLACK);
        let (x, y) = corner(part.place.area());
        p.canvas.round(Rect::new(x - 17, y - 17, 34, 34), 17, BLACK);
        p.canvas.round_box(Rect::new(area.x - 22, area.y - 22, 44, 44), 22, 4, BLACK, WHITE);
        p.cross(area.x, area.y, 9.0);
        let top = (area.y - 48).max(BUTTONS);
        p.on(Rect::new(area.x - 48, top, 96, area.y + 48 - top), Action::Arrange(Tap::Remove));
    }

    /// The widgets that are not on Home yet, each as it would look there.
    fn library(&mut self, p: &mut Painter, things: &Things, kind: Kind, page: usize) {
        header(p, "Back", Action::Arrange(Tap::Back));
        let kinds = [(Kind::Widgets, "Widgets"), (Kind::Books, "Books"), (Kind::Articles, "Articles")];
        p.right(WIDTH - EDGE, 78, "Reset Home", sans(34));
        p.on(Rect::new(WIDTH - 320, 0, 320, BUTTONS), Action::Arrange(Tap::Reset));
        for (i, (shelf, name)) in kinds.into_iter().enumerate() {
            let x = EDGE + i as i32 * (CELL.0 + GAP.0);
            let style = if shelf == kind { sans(34) } else { soft(sans(34)) };
            p.left(x, 186, name, style);
            if shelf == kind {
                p.canvas.fill(Rect::new(x, 204, p.text.width(name, style), 4), BLACK);
            }
            p.on(Rect::new(x - 20, BUTTONS, CELL.0 + GAP.0, 120), Action::Arrange(Tap::Add(shelf)));
        }
        let all: Vec<Show> = match kind {
            Kind::Widgets => PLAIN.into_iter().map(|known| known.0).collect(),
            Kind::Books => things.books.iter().map(|book| Show::OneBook(book.file.clone())).collect(),
            Kind::Articles => {
                let order = in_order(things.articles).into_iter();
                order.filter_map(|i| things.articles[i].file.clone()).map(Show::OneArticle).collect()
            }
        };
        let any = !all.is_empty();
        let mut missing: Vec<Show> =
            all.into_iter().filter(|show| self.parts.iter().all(|part| part.show != *show)).collect();
        let pages = missing.len().div_ceil(SHOWN);
        let page = page.min(pages.saturating_sub(1));
        self.doing = Doing::Adding { kind, page };
        self.offered = missing.drain(..).skip(page * SHOWN).take(SHOWN).collect();
        if self.offered.is_empty() {
            let text = match kind {
                _ if any => "Everything there is, is on Home already.",
                Kind::Widgets => "",
                Kind::Books => "Books you copy to the Kindle can be put on Home from here.",
                Kind::Articles => {
                    "Articles that are on the Kindle can be put on Home from here. Open one in the Library first."
                }
            };
            p.block((EDGE, 340), ACROSS, 4, text, serif(40), 58);
        }
        for (i, show) in self.offered.iter().enumerate() {
            let (column, row) = (i as i32 % 2, i as i32 / 2);
            let area = Rect::new(EDGE + column * (ACROSS / 2 + 16), 262 + row * 540, ACROSS / 2 - 16, 440);
            let count = p.touch.len();
            // One is a tile itself; a line around it would be a second one.
            let inside = if *show == Show::Add { area } else { area.inset(26) };
            if inside != area {
                p.canvas.outline(area, ROUND, 2, 0, LINE);
            }
            widget(p, things, show, &Placed { area: inside, page: 0, first: 0 });
            p.touch.truncate(count);
            // The others say themselves what they are.
            if let Some(known) = PLAIN.iter().find(|known| known.0 == *show) {
                p.short(area.x, area.bottom() + 46, area.w, known.2, sans(30));
            }
            p.on(Rect { h: area.h + 60, ..area }, Action::Arrange(Tap::Put(i)));
        }
        pager(p, HEIGHT, page, pages, false);
    }
}

/// The only question: what to do with changes that are not saved.
fn leaving(p: &mut Painter) {
    let panel = Rect::new(0, HEIGHT - 300, WIDTH, 300);
    // Anywhere else goes on arranging.
    p.touch.clear();
    p.on(p.canvas.area(), Action::Arrange(Tap::Back));
    p.sheet(panel);
    p.left(EDGE, panel.y + 96, "Save your changes?", serif(48));
    let half = (ACROSS + 10) / 2;
    let button = |i| Rect::new(EDGE - 5 + i * half, panel.y + 146, half, TOUCH + 10);
    p.button(button(0), "Don\u{2019}t save", false, Action::Arrange(Tap::Throw));
    p.button(button(1), "Save", true, Action::Arrange(Tap::Save));
}

fn find_book<'a>(things: &Things<'a>, file: &str) -> Option<(usize, &'a Reading)> {
    things.books.iter().enumerate().find(|(_, book)| book.file == file)
}

fn find_article<'a>(things: &Things<'a>, file: &str) -> Option<(usize, &'a Article)> {
    things.articles.iter().enumerate().find(|(_, article)| article.file.as_deref() == Some(file))
}

/// How far it has been read; a new book speaks for itself.
fn told(book: &Reading) -> String {
    book.part.map(|_| book.status()).unwrap_or_default()
}

// The widgets. Each draws itself into any area, and says how many pages it has.

struct Placed {
    area: Rect,
    page: usize,
    /// How many of the books are shown elsewhere.
    first: usize,
}

fn widget(p: &mut Painter, things: &Things, show: &Show, at: &Placed) -> usize {
    let area = at.area;
    match show {
        Show::Book => match things.books.first() {
            Some(first) => book(p, 0, first, area),
            None => {
                let text = "Connect the Kindle to a computer and copy EPUB or PDF files into its books folder.";
                nothing(p, area, "No books yet", text);
            }
        },
        Show::OneBook(file) => match find_book(things, file) {
            Some((i, one)) => book(p, i, one, area),
            None => nothing(p, area, file, "This book is no longer on the Kindle."),
        },
        Show::Books => return books(p, things.books, at),
        Show::BookList => {
            let line = |i: usize| {
                let book = &things.books[i];
                (book.short_title().to_owned(), book.card.author.clone(), told(book), Action::Open(i))
            };
            return list(p, at, things.books.len(), "No books yet", line);
        }
        Show::Next => {
            // Only one that is here, so that a tap always opens it.
            let ready = |&i: &usize| things.articles[i].here && things.articles[i].stage() != Stage::Finished;
            match in_order(things.articles).into_iter().find(ready) {
                Some(i) => article(p, i, &things.articles[i], "Next article", area),
                None => {
                    nothing(p, area, "Articles", "There is nothing left to read. Add some in the Library.");
                    p.on(area, Action::Articles);
                }
            }
        }
        Show::OneArticle(file) => match find_article(things, file) {
            Some((i, one)) => article(p, i, one, "", area),
            None => nothing(p, area, file, "This article is no longer on the Kindle."),
        },
        Show::Articles => return articles(p, things.articles, at),
        Show::ArticleList => {
            let order = in_order(things.articles);
            let line = |i: usize| {
                let article = &things.articles[order[i]];
                let from = if article.site.is_empty() { &article.day } else { &article.site };
                (article.title.clone(), from.clone(), article.time(), Action::Article(order[i]))
            };
            return list(p, at, order.len(), "No articles yet", line);
        }
        Show::Highlights => return highlights(p, things.notes, at),
        Show::Day => day(p, things.today, area),
        Show::Add => add::tile(p, things.ways, area),
    }
    1
}

/// Says why there is nothing.
fn nothing(p: &mut Painter, area: Rect, name: &str, text: &str) {
    let (x, wide) = (area.x, area.w);
    let large = area.w > 800 && area.h > 400;
    let (title, step) = if large { (serif(64), 54) } else { (serif(38), 42) };
    p.short(x, area.y + if large { 70 } else { 36 }, wide, name, title);
    let first = area.y + if large { 150 } else { 86 };
    let lines = (area.bottom() - 8 - first) / step + 1;
    if lines > 0 {
        p.block((x, first), wide, lines as usize, text, soft(sans(if large { 36 } else { 28 })), step);
    }
}

/// Which page is shown, at the bottom of a widget: a dot for each, and the one that is
/// shown is full. Too many to count are a bar, and its dark part moves with every page.
fn dots(p: &mut Painter, area: Rect, page: usize, pages: usize) {
    let pages = pages.min(PAGES);
    if pages < 2 {
        return;
    }
    let page = page.min(pages - 1);
    if !fits(area, pages) {
        let (all, part) = position(area, page, pages);
        p.canvas.round(all, all.h / 2, LINE);
        p.canvas.round(part, part.h / 2, BLACK);
        return;
    }
    for i in 0..pages {
        let dot = dot(area, i, pages);
        p.canvas.round_box(dot, dot.w / 2, 2, BLACK, if i == page { BLACK } else { WHITE });
    }
}

/// Whether there is room for a dot for every page.
fn fits(area: Rect, pages: usize) -> bool {
    pages as i32 <= (area.w / 16).min(MOST_DOTS)
}

/// One of the dots. They are closer together where a widget is narrow.
fn dot(area: Rect, i: usize, pages: usize) -> Rect {
    let step = (area.w / pages as i32).min(26);
    let size = (step - 6).min(14);
    let from = area.x + (area.w - step * (pages as i32 - 1) - size) / 2;
    Rect::new(from + i as i32 * step, area.bottom() - 7 - size / 2, size, size)
}

/// The bar, and its dark part.
fn position(area: Rect, page: usize, pages: usize) -> (Rect, Rect) {
    let wide = area.w.min(CELL.0 * 2 + GAP.0);
    let all = Rect::new(area.x + (area.w - wide) / 2, area.bottom() - 10, wide, 6);
    let part = (wide / pages as i32).max(28);
    let from = (wide - part) * page as i32 / (pages as i32 - 1);
    (all, Rect { x: all.x + from, w: part, ..all })
}

fn book(p: &mut Painter, i: usize, book: &Reading, area: Rect) {
    p.on(area, Action::Open(i));
    let title = book.short_title();
    if area.w >= 800 && area.h >= 540 {
        now_reading(p, book, area);
    } else if area.w >= 300 && area.w * 10 >= area.h * 12 {
        // Beside its cover.
        let cover = p.cover_at_top(&book.card, Rect { w: (area.h * 2 / 3).min(area.w * 2 / 5), ..area });
        let (x, width) = (cover.right() + 28, area.right() - cover.right() - 28);
        let size = if area.w > 600 { if area.h > 300 { 60 } else { 48 } } else { 36 };
        let step = size * 5 / 4;
        let y = p.block((x, cover.y + size), width, if area.h > 300 { 3 } else { 2 }, title, serif(size), step);
        p.short(x, y - step + 46, width, &book.card.author, soft(sans(28)));
        let bottom = cover.bottom();
        if area.h > 300 {
            p.short(x, bottom - 66, width, &book.chapter, serif(34));
            p.progress(x, bottom - 44, width, book.part.unwrap_or_default());
        }
        p.left(x, bottom - 4, &told(book), sans(28));
    } else {
        // Below its cover.
        let words = if area.h < 300 { 0 } else { 96 };
        let tall = area.h - words;
        let wide = (tall * 2 / 3).min(area.w);
        let cover = p.cover_at_top(&book.card, Rect::new(area.x, area.y, wide, tall));
        if words > 0 {
            p.short(area.x, cover.bottom() + 46, area.w, title, serif(34));
            let status = told(book);
            let taken = p.text.width(&status, sans(26));
            p.left(area.x, cover.bottom() + 88, &status, sans(26));
            if let Some(part) = book.part {
                p.progress(area.x + taken + 18, cover.bottom() + 76, area.w - taken - 18, part);
            }
        }
    }
}

/// Covers beside each other, as many as there is room for.
fn books(p: &mut Painter, books: &[Reading], at: &Placed) -> usize {
    let area = at.area;
    let count = books.len().saturating_sub(at.first);
    if count == 0 {
        let text = "The books you opened last will be here.";
        nothing(p, area, if at.first > 0 { "Other books" } else { "No books yet" }, text);
        return 1;
    }
    if area.h < 300 {
        // Low: a cover with its words, two columns of cells wide.
        let columns = (area.w / 400).max(1);
        let wide = (area.w + 32) / columns - 32;
        let pages = count.div_ceil(columns as usize);
        let tall = area.h - if pages > 1 { DOTS } else { 0 };
        let shown = books.iter().enumerate().skip(at.first + at.page * columns as usize).take(columns as usize);
        for (column, (i, one)) in shown.enumerate() {
            book(p, i, one, Rect::new(area.x + column as i32 * (wide + 32), area.y, wide, tall));
        }
        dots(p, area, at.page, pages);
        return pages;
    }
    let grid = Grid::new(area, count, 2.0 / 3.0, 62, 150);
    let shown = books.iter().enumerate().skip(at.first + at.page * grid.shown()).take(grid.shown());
    for (place, (i, book)) in shown.enumerate() {
        let area = grid.area(place);
        let cover = p.cover(&book.card, area);
        p.short(area.x, cover.bottom() + 40, area.w, book.short_title(), serif(28));
        p.on(Rect { h: area.h + 50, ..area }, Action::Open(i));
    }
    dots(p, area, at.page, grid.pages);
    grid.pages
}

fn articles(p: &mut Painter, articles: &[Article], at: &Placed) -> usize {
    if articles.is_empty() {
        nothing(p, at.area, "No articles yet", "Add some in the Library.");
        p.on(at.area, Action::Articles);
        return 1;
    }
    let grid = Grid::new(at.area, articles.len(), 0.72, 62, 205);
    for (place, i) in in_order(articles).into_iter().skip(at.page * grid.shown()).take(grid.shown()).enumerate() {
        let area = grid.area(place);
        article_cover(p, &articles[i], area);
        p.on(Rect { h: area.h + 56, ..area }, Action::Article(i));
    }
    dots(p, at.area, at.page, grid.pages);
    grid.pages
}

/// Covers in rows, spread over an area.
struct Grid {
    area: Rect,
    cover: (i32, i32),
    columns: i32,
    rows: i32,
    /// Room for words below each cover.
    words: i32,
    pages: usize,
}

impl Grid {
    /// `shape` is the width of a cover for a height of 1.
    fn new(area: Rect, count: usize, shape: f32, words: i32, least: i32) -> Grid {
        let fit = |area: Rect| {
            let rows = ((area.h + 160) / 440).max(1);
            let tall = area.h / rows - words;
            let wide = ((tall as f32 * shape) as i32).clamp(least.min(area.w), area.w);
            // Nearly a cell: exactly a cell, in line with what is above and below.
            let near = (CELL.0..CELL.0 + 64).contains(&wide);
            let (wide, tall) = if near { (CELL.0, tall.min((CELL.0 as f32 / shape) as i32)) } else { (wide, tall) };
            let columns = ((area.w + 24) / (wide + 24)).max(1);
            Grid { area, cover: (wide, tall), columns, rows, words, pages: count.div_ceil((columns * rows) as usize) }
        };
        let all = fit(area);
        if all.pages > 1 { fit(Rect { h: area.h - DOTS, ..area }) } else { all }
    }

    fn shown(&self) -> usize {
        (self.columns * self.rows) as usize
    }

    fn area(&self, place: usize) -> Rect {
        let (column, row) = (place as i32 % self.columns, place as i32 / self.columns);
        let left = column * (self.area.w - self.cover.0) / (self.columns - 1).max(1);
        let top = row * (self.cover.1 + self.words);
        Rect::new(self.area.x + left, self.area.y + top, self.cover.0, self.cover.1)
    }
}

/// Lines with a name, what it is from, and something at the right.
fn list(
    p: &mut Painter,
    at: &Placed,
    count: usize,
    empty: &str,
    line: impl Fn(usize) -> (String, String, String, Action),
) -> usize {
    let area = at.area;
    let (x, wide) = (area.x, area.w);
    if count == 0 {
        p.short(x, area.y + 36, wide, empty, serif(38));
        return 1;
    }
    let fit = |tall: i32| ((tall / 100).max(1), tall);
    let (mut rows, mut tall) = fit(area.h);
    if count > rows as usize {
        (rows, tall) = fit(area.h - DOTS);
    }
    let step = (tall / rows).min(124);
    let pages = count.div_ceil(rows as usize);
    for (row, i) in (0..count).skip(at.page * rows as usize).take(rows as usize).enumerate() {
        let (title, from, right, action) = line(i);
        let y = area.y + row as i32 * step;
        if row > 0 {
            p.line(x, y, wide);
        }
        let right = p.text.shorten(&right, sans(26), wide / 3);
        let room = wide - p.text.width(&right, sans(26)) - 24;
        let middle = y + step / 2;
        let base = middle + if from.is_empty() { 12 } else { -2 };
        p.short(x, base, room, &title, serif(36));
        p.right(x + wide, base, &right, soft(sans(26)));
        p.short(x, middle + 34, room, &from, soft(sans(25)));
        p.on(Rect::new(area.x, y, area.w, step), action);
    }
    dots(p, area, at.page, pages);
    pages
}

fn article(p: &mut Painter, i: usize, article: &Article, name: &str, area: Rect) {
    p.on(area, Action::Article(i));
    let (x, wide) = (area.x, area.w);
    let from = if article.site.is_empty() { name } else { &article.site };
    let above = match (from, article.time()) {
        ("", time) => time,
        (from, time) if time.is_empty() => from.to_owned(),
        (from, time) => format!("{from} \u{b7} {time}"),
    };
    p.short(x, area.y + 24, wide, &above, soft(sans(26)));
    let started = article.part.filter(|_| article.stage() == Stage::Started);
    let end = area.bottom() - if started.is_some() { 40 } else { 8 };
    let size = if area.w > 600 { 46 } else { 38 };
    let step = size * 5 / 4;
    let first = area.y + 32 + size;
    let most = ((end - first) / step + 1).clamp(1, 3) as usize;
    let next = p.block((x, first), wide, most, &article.title, serif(size), step) - step + 52;
    let lines = (end - next) / 40 + 1;
    if lines > 0 && next <= end {
        p.block((x, next), wide, lines as usize, &article.glance.opening, soft(serif(29)), 40);
    }
    if let Some(part) = started {
        p.progress(x, area.bottom() - 14, wide, part);
    }
}

fn highlights(p: &mut Painter, notes: &[&Note], at: &Placed) -> usize {
    let area = at.area;
    let pages = notes.len().clamp(1, PAGES);
    let Some(note) = notes.get(at.page.min(pages - 1)) else {
        nothing(p, area, "No highlights yet", "Hold a finger on a word while reading to highlight it.");
        return 1;
    };
    let end = area.bottom() - 8 - if pages > 1 { DOTS } else { 0 };
    p.canvas.fill(Rect::new(area.x, area.y + 4, 5, end - area.y), BLACK);
    let (x, wide) = (area.x + 30, area.w - 30);
    let (size, step) = if area.h > 300 { (40, 56) } else { (32, 42) };
    let first = area.y + 4 + size * 3 / 4;
    let lines = ((end - 38 - first) / step + 1).max(1) as usize;
    p.block((x, first), wide, lines, &note.words, serif(size), step);
    p.short(x, end, wide, &note.book, soft(sans(26)));
    p.on(area, Action::Note(at.page));
    dots(p, area, at.page, pages);
    pages
}

fn day(p: &mut Painter, today: i64, area: Rect) {
    const DAYS: [&str; 7] = ["Thursday", "Friday", "Saturday", "Sunday", "Monday", "Tuesday", "Wednesday"];
    let (year, month, day) = split_day(today);
    let month = format!("{} {year}", MONTHS[(month - 1) as usize]);
    let name = DAYS[today.rem_euclid(7) as usize];
    let number = day.to_string();
    let size = (area.h * 6 / 10).min(240);
    let wide = p.text.width(&number, serif(size));
    let words = p.text.width(name, serif(44)).max(p.text.width(&month, sans(28)));
    let middle = area.y + area.h / 2;
    if area.w > wide + words + 36 {
        let x = area.x;
        p.left(x, middle + size * 35 / 100, &number, serif(size));
        p.left(x + wide + 36, middle - 4, name, serif(44));
        p.left(x + wide + 36, middle + 42, &month, soft(sans(28)));
    } else {
        let size = (area.h / 2).min(200);
        p.short(area.x, area.y + 30, area.w, name, serif(34));
        p.left(area.x, middle + size * 35 / 100, &number, serif(size));
        p.short(area.x, area.bottom() - 10, area.w, &month, soft(sans(24)));
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Days from 1 January 1970 to a day such as "2026-12-25".
pub fn count_day(day: &str) -> Option<i64> {
    let mut parts = day.splitn(3, '-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    // Howard Hinnant's method: years that start in March put the leap day last.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, of_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let sound = (1..=12).contains(&month) && (1..=31).contains(&day);
    sound.then(|| era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

/// The year, month and day.
fn split_day(count: i64) -> (i64, i64, i64) {
    let count = count + 719_468;
    let (era, of_era) = (count.div_euclid(146_097), count.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month < 3), month, day)
}

/// Writes a file so that either the old or the new one is there at any time.
pub fn write(path: &Path, text: &str) -> io::Result<()> {
    let mut new = path.to_owned().into_os_string();
    new.push("-new");
    let mut file = std::fs::File::create(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(new, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one() -> Show {
        Show::OneBook("one.epub".into())
    }

    fn home(parts: &[(Show, Place)]) -> Home {
        let mut home = Home::load("nothing here".into());
        home.parts = parts.iter().map(|(show, place)| Part::new(show.clone(), *place)).collect();
        home
    }

    fn other(name: &str) -> Show {
        Show::OneArticle(name.into())
    }

    fn sound(home: &Home) {
        for (i, a) in home.parts.iter().enumerate() {
            assert!(a.place.on_grid(), "{a:?}");
            assert!(home.parts[..i].iter().all(|b| !a.place.meets(b.place)), "{a:?} lies on another");
        }
    }

    #[test]
    fn every_page_has_its_own_mark() {
        for cells in 1..=4 {
            let area = Place::new(0, 0, cells, 1).area();
            for pages in 2..=PAGES {
                let marks: Vec<Rect> = (0..pages)
                    .map(|page| if fits(area, pages) { dot(area, page, pages) } else { position(area, page, pages).1 })
                    .collect();
                // A push always moves it on, and it stays inside of its widget.
                assert!(marks.windows(2).all(|two| two[0].x + 2 < two[1].x), "{cells} cells, {pages} pages");
                assert!(marks.iter().all(|mark| mark.x >= area.x && mark.right() <= area.right() && mark.w >= 8));
                assert!(marks.iter().all(|mark| mark.y >= area.bottom() - DOTS && mark.bottom() <= area.bottom()));
                if fits(area, pages) {
                    assert!(marks.windows(2).all(|two| two[0].right() + 4 <= two[1].x), "they touch");
                }
            }
        }
    }

    #[test]
    fn days_are_counted_as_the_calendar_does() {
        for (day, count) in [("1970-01-01", 0), ("2000-02-29", 11_016), ("2026-12-25", 20_812), ("1969-12-31", -1)] {
            assert_eq!(count_day(day), Some(count));
            let (year, month, date) = split_day(count);
            assert_eq!(format!("{year}-{month:02}-{date:02}"), day);
        }
        assert!(["", "2026", "2026-13-01", "x-y-z"].iter().all(|odd| count_day(odd).is_none()));
    }

    #[test]
    fn the_usual_home_fills_the_grid_and_the_grid_fills_the_screen() {
        let home = Home::load("nothing here".into());
        sound(&home);
        assert_eq!(home.parts.iter().map(|part| part.place.w * part.place.h).sum::<i32>(), COLUMNS * ROWS);
        let all = Place::new(0, 0, COLUMNS, ROWS).area();
        assert_eq!((all.right(), all.bottom()), (WIDTH - EDGE, BAR - 25));
    }

    #[test]
    fn whatever_is_in_the_way_makes_room() {
        // The large one moves down; the covers above it take its place at the top.
        let mut one = Home::load("nothing here".into());
        let places = one.make_room(1, Place::new(0, 0, 4, 2)).unwrap();
        assert_eq!(places[0], Place::new(0, 2, 4, 3));
        for (part, place) in one.parts.iter_mut().zip(places) {
            part.place = place;
        }
        sound(&one);
        // A full screen has no room for something larger.
        assert!(one.make_room(1, Place::new(0, 0, 4, 3)).is_none());
        // Off the grid is no place at all.
        assert!(one.make_room(1, Place::new(1, 0, 4, 1)).is_none());
    }

    #[test]
    fn any_dragging_leaves_everything_whole() {
        let mut home = home(&[
            (one(), Place::new(0, 0, 1, 1)),
            (Show::Book, Place::new(1, 0, 2, 2)),
            (other("a"), Place::new(0, 2, 2, 2)),
            (Show::Day, Place::new(2, 2, 2, 1)),
            (other("b"), Place::new(0, 4, 4, 1)),
        ]);
        let mut seed = 7u32;
        let mut next = |most: i32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 12) as i32 % most
        };
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        let (mut moved, mut refused) = (0, 0);
        for _ in 0..600 {
            home.doing = Doing::Board { chosen: Some(next(5) as usize) };
            home.grab(next(WIDTH), next(1448));
            home.pull((next(WIDTH), next(1448)), &mut canvas);
            home.pull((next(WIDTH), next(1448)), &mut canvas);
            let before = home.parts.clone();
            home.let_go();
            sound(&home);
            moved += usize::from(before != home.parts);
            refused += usize::from(home.said.take().is_some());
            for part in &home.parts {
                let (_, least) = part.show.sizes();
                assert!(part.place.w >= least.0 && part.place.h >= least.1, "{part:?} is too small to read");
            }
        }
        assert!(moved > 100 && refused > 10, "{moved} moved, {refused} refused");
    }

    #[test]
    fn a_drag_goes_by_whole_cells_and_does_not_tremble() {
        let mut home = home(&[(one(), Place::new(0, 0, 1, 1))]);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        home.grab(150, 200);
        assert!(!home.pull((160, 205), &mut canvas) && !home.pulling(), "that is still a tap");
        assert!(home.pull((150 + 243, 200), &mut canvas) && home.pulling());
        // Around the middle between two cells nothing changes.
        assert!(!home.pull((150 + 243 * 3 / 2 + 5, 200), &mut canvas));
        assert!(!home.pull((150 + 243 * 3 / 2 - 5, 200), &mut canvas));
        assert!(home.pull((150 + 2 * 243, 200 + 239), &mut canvas));
        assert!(home.let_go());
        assert_eq!(home.parts[0].place, Place::new(2, 1, 1, 1));
        // Then its corner, both ways at once.
        let (x, y) = corner(home.parts[0].place.area());
        home.grab(x - 10, y + 10);
        assert!(home.pull((x + 900, y + 239), &mut canvas));
        home.let_go();
        assert_eq!(home.parts[0].place, Place::new(2, 1, 2, 2));
    }

    #[test]
    fn it_is_kept_and_survives_changed_files() {
        let file = std::env::temp_dir().join(format!("vid-home-{}.json", std::process::id()));
        let mut first = home(&[
            (other("vid-a"), Place::new(0, 0, 2, 3)),
            (Show::OneBook("a \"b\".epub".into()), Place::new(2, 1, 2, 2)),
            (one(), Place::new(3, 4, 1, 1)),
        ]);
        (first.file, first.due) = (file.clone(), true);
        first.save().unwrap();
        assert_eq!(Home::load(file.clone()).parts, first.parts);
        let day = "{\"show\": \"day\", \"column\": 0, \"row\": 0, \"columns\": 2, \"rows\": 1}";
        let broken = [
            String::new(),
            "{".into(),
            "{\"vid\": 1}".into(),
            format!(
                "{{\"vid\": 1, \"widgets\": [5, {day}, {day}, {{\"show\": \"new thing\"}}, {{\"show\": \"book\"}}]}}"
            ),
            format!("{{\"vid\": 1, \"widgets\": [{}]}}", day.replace("\"rows\": 1", "\"rows\": 2147483647")),
            "{\"vid\": 1, \"widgets\": [{\"show\": \"book\", \"column\": 0, \"row\": 0, \"columns\": 4, \"rows\": 6}]}"
                .into(),
        ];
        for (text, count) in broken.into_iter().zip([2, 2, 2, 1, 0, 0]) {
            std::fs::write(&file, &text).unwrap();
            let home = Home::load(file.clone());
            sound(&home);
            assert_eq!(home.parts.len(), count, "{text}");
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn nothing_changes_until_it_is_saved() {
        let file = std::env::temp_dir().join(format!("vid-draft-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let mut home = Home::load(file.clone());
        let usual = home.parts.clone();
        let remove = |home: &mut Home, part| {
            home.act(Tap::Choose(part));
            home.act(Tap::Remove);
        };
        // Undo goes back a step at a time, and Cancel with nothing left just leaves.
        home.act(Tap::Start);
        remove(&mut home, 0);
        remove(&mut home, 0);
        assert!(home.parts.is_empty());
        home.act(Tap::Undo);
        assert_eq!(home.parts.len(), 1);
        home.act(Tap::Undo);
        home.act(Tap::Undo);
        home.act(Tap::Cancel);
        assert!(!home.arranging() && same(&home.parts, &usual));
        // With changes it asks first.
        home.act(Tap::Start);
        remove(&mut home, 1);
        home.act(Tap::Cancel);
        assert!(home.arranging());
        home.act(Tap::Back);
        assert_eq!(home.parts.len(), 1);
        home.act(Tap::Cancel);
        home.act(Tap::Throw);
        assert!(!home.arranging() && same(&home.parts, &usual));
        // Only what is saved is there the next time.
        home.act(Tap::Start);
        remove(&mut home, 1);
        home.save().unwrap();
        assert!(!file.exists());
        home.act(Tap::Save);
        home.save().unwrap();
        let mut home = Home::load(file.clone());
        assert_eq!(home.parts.len(), 1);
        // Back to the usual one, which can be undone.
        home.act(Tap::Start);
        home.act(Tap::Reset);
        assert!(same(&home.parts, &usual));
        home.act(Tap::Undo);
        assert_eq!(home.parts.len(), 1);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn new_widgets_get_smaller_until_they_fit() {
        let mut home = home(&[
            (one(), Place::new(0, 0, 4, 1)),
            (other("a"), Place::new(0, 1, 4, 2)),
            (other("b"), Place::new(0, 3, 2, 2)),
            (Show::Day, Place::new(2, 4, 2, 1)),
        ]);
        home.act(Tap::Start);
        home.offered = vec![Show::Books, Show::Highlights];
        home.act(Tap::Put(0));
        assert_eq!(home.parts[4].place, Place::new(2, 3, 2, 1));
        // Now the largest gives up a row, and gets it back.
        home.act(Tap::Put(1));
        assert_eq!((home.parts[1].place, home.parts[5].place), (Place::new(0, 1, 4, 1), Place::new(0, 2, 4, 1)));
        sound(&home);
        home.act(Tap::Undo);
        assert_eq!((home.parts.len(), home.parts[1].place), (5, Place::new(0, 1, 4, 2)));
        home.act(Tap::Choose(1));
        home.act(Tap::Remove);
        assert_eq!(home.parts.len(), 4);
    }

    #[test]
    fn the_full_usual_home_makes_room_for_the_tile() {
        let mut usual = Home::load("nothing here".into());
        usual.offered = vec![Show::Add];
        usual.act(Tap::Start);
        usual.act(Tap::Put(0));
        let places: Vec<Place> = usual.parts.iter().map(|part| part.place).collect();
        assert_eq!(places, [Place::new(0, 0, 4, 2), Place::new(0, 3, 4, 2), Place::new(0, 2, 4, 1)]);
        usual.act(Tap::Undo);
        assert!(same(&usual.parts, &super::usual()));
        // It is only full when nothing can get smaller.
        let small = |x, y| (other(&format!("{x} {y}")), Place::new(x, y, 2, 1));
        let all: Vec<_> = (0..ROWS).flat_map(|y| [small(0, y), small(2, y)]).collect();
        let mut full = home(&all);
        full.offered = vec![Show::Add];
        full.act(Tap::Put(0));
        assert!(full.said.take().is_some() && full.parts.len() == 10);
    }
}
