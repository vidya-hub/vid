//! Searching everything while the reader types: books and articles by their names, or
//! the words inside them and in the notes, one book after the other.
//!
//! A thread looks through the words of all of them. It keeps them in files (see
//! `words`), and makes those that are missing as soon as the search is opened.

use crate::app::{Setup, stamp};
use crate::library;
use crate::screens::{self, ACROSS, Article, Reading, SEARCH, Searching, header, nothing, pager};
use crate::search::{Search, Wanted};
use crate::shelf::Shelf;
use crate::ui::{Action, BAR, EDGE, KEYBOARD, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use crate::words::{Kept, Making};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vid_gfx::{BLACK, Rect, Style, WHITE};
use vid_reader::Hit;

/// Places shown of each book. The others are found by searching in it alone.
pub const SHOWN: usize = 2;
/// More are not counted.
const MOST: usize = 100;
/// After the last letter. Less would search for words that are only half typed.
pub const PAUSE: Duration = Duration::from_millis(400);

/// A book or article to look in.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub article: bool,
    pub id: i64,
    pub title: String,
    pub path: PathBuf,
}

/// A note, by its number in the database and the book it is in.
#[derive(Clone, Debug, PartialEq)]
pub struct Noted {
    pub mark: i64,
    pub from: i64,
    pub book: String,
    pub words: String,
    pub remark: String,
}

/// One line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Above the books, and above the articles, with how many there are.
    Part(&'static str, usize),
    /// By their places on the shelf, and in the list of articles.
    Book(usize),
    Article(usize),
    /// The name above what was found in a book, by its place in the list of targets, or
    /// None if the book is gone, and how often the words are in it.
    Name(Option<usize>, String, usize),
    Note(i64, String),
    Place(usize, Hit),
}

/// What the thread is asked for.
struct Ask {
    /// Goes up with every new search.
    number: u32,
    wanted: Option<Arc<Wanted>>,
    /// The reader does something else, which should not be slowed down.
    waits: bool,
    ends: bool,
}

struct Desk {
    ask: Mutex<Ask>,
    changed: Condvar,
}

impl Desk {
    fn ask(&self) -> MutexGuard<'_, Ask> {
        self.ask.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Ask)) {
        change(&mut self.ask());
        self.changed.notify_all();
    }
}

enum Said {
    /// What is in one of them, for the search with this number.
    Looked { number: u32, target: usize, hits: Vec<Hit>, count: usize },
    /// All that could be looked through at once are done. The words of the others have
    /// to be read first.
    Quick(u32),
}

struct Looker {
    said: Receiver<Said>,
    desk: Arc<Desk>,
    thread: JoinHandle<()>,
}

pub struct Everywhere {
    /// What has been typed, and what the list was made for.
    pub search: Search,
    asked: Search,
    /// The keyboard is there.
    pub typing: bool,
    /// Looks for the words inside, and not for names.
    pub inside: bool,
    /// A place from the list was opened, and the reader can come back to the others.
    pub waits: bool,
    /// When to look for what was typed.
    due: Option<Instant>,
    pub items: Vec<Item>,
    /// They take the place of the old ones all at once.
    coming: Option<Vec<Item>>,
    pub targets: Arc<Vec<Target>>,
    notes: Vec<Noted>,
    number: u32,
    /// How many were looked through, and the same when it was shown last.
    looked: usize,
    said: usize,
    looker: Option<Looker>,
    /// The thread ended by mistake. It is not tried again.
    broken: bool,
    cache: PathBuf,
    background: fn(),
}

impl Everywhere {
    pub fn new(setup: &Setup, inside: bool, targets: Vec<Target>, notes: Vec<Noted>) -> Everywhere {
        let mut all = Everywhere {
            search: Search::default(),
            asked: Search::default(),
            typing: true,
            inside,
            waits: false,
            due: None,
            items: Vec::new(),
            coming: None,
            looked: targets.len(),
            said: targets.len(),
            targets: Arc::new(targets),
            notes,
            number: 0,
            looker: None,
            broken: false,
            cache: setup.cache.clone(),
            background: setup.background,
        };
        all.go_on();
        all
    }

    /// Something was typed: it is looked for after a pause.
    pub fn typed(&mut self, now: Instant) {
        self.due = Some(now + PAUSE);
    }

    /// Looks for what was typed now, unless that is what the list shows already.
    pub fn look_now(&mut self) {
        self.due = None;
        if self.search != self.asked {
            self.begin();
        }
    }

    /// Looks for the names of books, or inside them.
    pub fn look_inside(&mut self, inside: bool) {
        self.due = None;
        if self.inside != inside || self.search != self.asked {
            (self.inside, self.items) = (inside, Vec::new());
            self.begin();
        }
    }

    fn begin(&mut self) {
        self.asked = self.search.clone();
        self.number += 1;
        (self.looked, self.said, self.coming) = (self.targets.len(), self.targets.len(), None);
        let wanted = Wanted::new(&self.asked.text);
        if !self.inside || wanted.is_empty() {
            self.items = Vec::new();
            self.ask(None);
            return;
        }
        (self.looked, self.said, self.coming) = (0, 0, Some(self.of_gone_books()));
        self.ask(Some(Arc::new(wanted)));
        self.go_on();
    }

    fn ask(&self, wanted: Option<Arc<Wanted>>) {
        if let Some(looker) = &self.looker {
            looker.desk.change(|ask| (ask.number, ask.wanted) = (self.number, wanted));
        }
    }

    /// Looks on where it was stopped, or keeps the words ready.
    pub fn go_on(&mut self) {
        if let Some(looker) = &self.looker {
            let waits = looker.desk.ask().waits;
            if waits {
                looker.desk.change(|ask| ask.waits = false);
            }
            return;
        }
        if self.broken {
            return self.give_up();
        }
        let mut wanted = None;
        if !self.done() {
            // From the start, because the thread does not know what was found already.
            self.number += 1;
            (self.looked, self.said, self.coming) = (0, 0, Some(self.of_gone_books()));
            wanted = Some(Arc::new(Wanted::new(&self.asked.text)));
        }
        let ask = Ask { number: self.number, wanted, waits: false, ends: false };
        let desk = Arc::new(Desk { ask: Mutex::new(ask), changed: Condvar::new() });
        let (send, said) = channel();
        let (targets, cache, mine, background) =
            (self.targets.clone(), self.cache.clone(), desk.clone(), self.background);
        let run = move || {
            background();
            work(&targets, &cache, &mine, &send);
        };
        // The engine needs more room than a thread usually gets here.
        match std::thread::Builder::new().name("vid-everywhere".into()).stack_size(4 << 20).spawn(run) {
            Ok(thread) => self.looker = Some(Looker { said, desk, thread }),
            Err(error) => {
                eprintln!("vid: {error}");
                self.give_up();
            }
        }
    }

    fn give_up(&mut self) {
        self.broken = true;
        self.looked = self.targets.len();
        if let Some(coming) = self.coming.take() {
            self.items = coming;
        }
    }

    /// The reader does something else, which should not be slowed down.
    pub fn wait(&self) {
        if let Some(looker) = &self.looker {
            let waits = looker.desk.ask().waits;
            if !waits {
                looker.desk.change(|ask| ask.waits = true);
            }
        }
    }

    /// Lets go of every file. The thread ends as soon as it can.
    pub fn stop(&mut self) -> Option<JoinHandle<()>> {
        let looker = self.looker.take()?;
        looker.desk.change(|ask| ask.ends = true);
        Some(looker.thread)
    }

    /// What the list was made for.
    pub fn asked(&self) -> &Search {
        &self.asked
    }

    fn done(&self) -> bool {
        self.looked == self.targets.len()
    }

    /// The list is not yet what was typed, or not all of it.
    pub fn searching(&self) -> bool {
        self.due.is_some() || !self.done()
    }

    /// Takes in what was found; true if that changes the screen, and whether the list is
    /// a new one.
    pub fn look(&mut self, page: usize, now: Instant) -> (bool, bool) {
        if self.due.is_some_and(|due| now >= due) {
            self.due = None;
            if self.search != self.asked {
                self.begin();
            }
            if self.done() {
                return (true, true);
            }
        }
        let (mut new, before) = (false, self.items.len());
        let last = pages(&self.items, self.bottom()).len();
        while let Some(looker) = &self.looker {
            match looker.said.try_recv() {
                Ok(Said::Looked { number, target, hits, count }) if number == self.number => {
                    let found = self.of(target, hits, count);
                    self.coming.as_mut().unwrap_or(&mut self.items).extend(found);
                    self.looked += 1;
                }
                Ok(Said::Quick(number)) if number == self.number => {
                    new = self.coming.take().map(|coming| self.items = coming).is_some();
                }
                // From a search before this one.
                Ok(_) => {}
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.looker = None;
                    self.give_up();
                    new = true;
                }
            }
        }
        // Showing every step would make the screen flicker. What was typed since is
        // shown first of all.
        let more = self.items.len() > before && page + 1 >= last;
        let end = self.done() && self.said != self.looked;
        let changed = new || more || end || (self.looked - self.said) * 5 > self.targets.len();
        if changed {
            self.said = self.looked;
        }
        (changed, new)
    }

    /// The lines for one book: its name, the reader's own notes, and the first places.
    fn of(&self, target: usize, hits: Vec<Hit>, count: usize) -> Vec<Item> {
        let book = &self.targets[target];
        let notes = self.notes_in(|note| note.from == book.id);
        if notes.is_empty() && hits.is_empty() {
            return Vec::new();
        }
        let mut items = vec![Item::Name(Some(target), book.title.clone(), count)];
        items.extend(notes);
        items.extend(hits.into_iter().map(|hit| Item::Place(target, hit)));
        items
    }

    fn of_gone_books(&self) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        let gone = |note: &&Noted| !self.targets.iter().any(|book| book.id == note.from);
        let mut books: Vec<(i64, &str)> = Vec::new();
        for note in self.notes.iter().filter(gone) {
            if !books.iter().any(|(id, _)| *id == note.from) {
                books.push((note.from, &note.book));
            }
        }
        for (id, name) in books {
            let notes = self.notes_in(|note| note.from == id);
            if !notes.is_empty() {
                items.push(Item::Name(None, name.into(), 0));
                items.extend(notes);
            }
        }
        items
    }

    fn notes_in(&self, book: impl Fn(&Noted) -> bool) -> Vec<Item> {
        let fits = self.notes.iter().filter(|note| book(note) && self.asked.finds(&[&note.words, &note.remark]));
        let words = |note: &Noted| if note.remark.is_empty() { note.words.clone() } else { note.remark.clone() };
        fits.map(|note| Item::Note(note.mark, words(note))).collect()
    }

    /// The names that fit. They are looked up again every time, because the shelf can
    /// change meanwhile.
    fn names(&self, books: &[Reading], articles: &[Article]) -> Vec<Item> {
        if self.asked.text.trim().is_empty() {
            return Vec::new();
        }
        let of_books = |i: &usize| self.asked.finds(&[&books[*i].card.title, &books[*i].card.author]);
        let of_articles = |i: &usize| self.asked.finds(&[&articles[*i].title, &articles[*i].site]);
        let books: Vec<Item> = Shelf::default().order(books).into_iter().filter(of_books).map(Item::Book).collect();
        let articles: Vec<Item> =
            Shelf::default().order_articles(articles).into_iter().filter(of_articles).map(Item::Article).collect();
        let mut items = Vec::new();
        for (name, found) in [("Books", books), ("Articles", articles)] {
            if !found.is_empty() {
                items.push(Item::Part(name, found.len()));
                items.extend(found);
            }
        }
        items
    }

    fn bottom(&self) -> i32 {
        if self.typing { KEYBOARD } else { BAR }
    }

    /// The page a line is on when the keyboard is gone.
    pub fn page_of(&self, item: usize) -> usize {
        pages(&self.items, BAR).iter().position(|page| page.contains(&item)).unwrap_or(0)
    }
}

/// Where the words of a book are kept, or None if it is gone.
fn file(cache: &Path, target: &Target) -> Option<PathBuf> {
    Some(cache.join(format!("{}-{}.words", target.id, stamp(&target.path)?)))
}

enum Words {
    Missing,
    There(PathBuf),
    /// They could not be written.
    Held(Kept),
    /// Nobody can read it.
    Never,
}

fn work(targets: &[Target], cache: &Path, desk: &Desk, send: &Sender<Said>) {
    let find = |target: &Target| match file(cache, target) {
        Some(file) if file.exists() => Words::There(file),
        Some(_) => Words::Missing,
        None => Words::Never,
    };
    let mut words: Vec<Words> = targets.iter().map(find).collect();
    let mut making: Option<(usize, Making)> = None;
    // What was looked through for the present search.
    let (mut number, mut wanted) = (u32::MAX, None);
    let (mut looked, mut quick) = (vec![false; targets.len()], false);
    loop {
        // What there is to do: look through words, or read those of another book.
        let next = (0..targets.len()).find(|&i| !looked[i] && !matches!(words[i], Words::Missing));
        let next = next.filter(|_| wanted.is_some());
        if wanted.is_some() && next.is_none() && !quick {
            quick = true;
            if send.send(Said::Quick(number)).is_err() {
                return;
            }
        }
        let missing = making.is_some() || words.iter().any(|words| matches!(words, Words::Missing));
        {
            let mut ask = desk.ask();
            let idle = |ask: &Ask| !ask.ends && (ask.waits || ask.number == number && next.is_none() && !missing);
            while idle(&ask) {
                ask = desk.changed.wait(ask).unwrap_or_else(std::sync::PoisonError::into_inner);
            }
            if ask.ends {
                return;
            }
            if ask.number != number {
                (number, wanted, quick) = (ask.number, ask.wanted.clone(), false);
                looked.fill(false);
                continue;
            }
        }
        if let (Some(i), Some(wanted)) = (next, &wanted) {
            let read;
            let kept = match &words[i] {
                Words::There(file) => {
                    read = Kept::read(file);
                    if read.is_none() {
                        words[i] = Words::Missing;
                        continue;
                    }
                    read.as_ref()
                }
                Words::Held(kept) => Some(kept),
                Words::Missing | Words::Never => None,
            };
            let (hits, count) = kept.map_or_else(Default::default, |kept| kept.look(wanted, SHOWN, MOST));
            looked[i] = true;
            if send.send(Said::Looked { number, target: i, hits, count }).is_err() {
                return;
            }
            continue;
        }
        if making.is_none()
            && let Some(i) = words.iter().position(|words| matches!(words, Words::Missing))
        {
            match Making::start(&targets[i].path) {
                Some(book) => making = Some((i, book)),
                None => words[i] = Words::Never,
            }
        }
        if let Some((i, mut book)) = making.take() {
            if book.step() {
                making = Some((i, book));
                continue;
            }
            let kept = book.finish();
            words[i] = match file(cache, &targets[i]) {
                Some(file) if kept.write(&file).is_ok() => Words::There(file),
                _ => Words::Held(kept),
            };
        }
    }
}

/// The top of the list, and how tall its lines are.
const TOP: i32 = 248;

fn tall(item: &Item) -> i32 {
    match item {
        Item::Part(..) => 76,
        Item::Book(_) => 186,
        Item::Article(_) => 140,
        Item::Name(..) => 104,
        Item::Note(..) | Item::Place(..) => 128,
    }
}

/// Which lines come on which page. A name is never the last line of one.
fn pages(items: &[Item], bottom: i32) -> Vec<Range<usize>> {
    let mut pages: Vec<Range<usize>> = Vec::new();
    let mut y = bottom;
    for (i, item) in items.iter().enumerate() {
        let name = matches!(item, Item::Part(..) | Item::Name(..));
        let next = if name { items.get(i + 1).map_or(0, tall) } else { 0 };
        if y + tall(item) + next > bottom - 8 {
            pages.push(i..i);
            y = TOP;
        }
        y += tall(item);
        pages.last_mut().expect("just added").end = i + 1;
    }
    pages
}

pub fn screen(p: &mut Painter, all: &Everywhere, books: &[Reading], articles: &[Article], page: usize) {
    header(p, "Library", Action::Leave);
    let hint = if all.inside { "Words inside" } else { "Title or author" };
    // Both are as high as each other, and have the same corners.
    let switch = Rect { x: SEARCH.right() - 208, w: 208, ..SEARCH };
    p.search_box(Rect { w: SEARCH.w - switch.w - 24, ..SEARCH }, &all.search.text, hint, all.typing);
    library::halves(
        p,
        switch,
        ROUND,
        !all.inside,
        [|p, x, y, ink| p.book(x, y, ink), |p, x, y, ink| p.words(x, y, ink)],
    );
    let (middle, top, high) = (switch.x + switch.w / 2, switch.y - 12, switch.h + 24);
    p.on(Rect::new(switch.x - 12, top, middle - switch.x + 12, high), Action::Inside(false));
    p.on(Rect::new(middle, top, WIDTH - middle, high), Action::Inside(true));

    let names;
    let items = if all.inside {
        &all.items
    } else {
        names = all.names(books, articles);
        &names
    };
    let bottom = all.bottom();
    let pages = pages(items, bottom);
    let mut y = TOP;
    for i in pages.get(page).cloned().unwrap_or_default() {
        let area = Rect::new(EDGE, y, ACROSS, tall(&items[i]));
        y += area.h;
        line(p, all, &items[i], area, i, books, articles);
    }
    let asked = !all.asked.text.trim().is_empty();
    if items.is_empty() && asked && !all.searching() {
        let searching = Searching { search: &all.asked, typing: false };
        nothing(p, TOP, if all.inside { "text" } else { "title or author" }, Some(&searching));
        if !all.inside {
            let button = Rect::new(EDGE - 5, TOP + 190, 420, TOUCH + 10);
            p.button(button, "Look in the text", true, Action::Inside(true));
        }
    }
    if all.typing {
        p.keyboard();
    }
    pager(p, bottom, page, pages.len(), false);
    if all.searching() && !all.search.text.trim().is_empty() {
        let (looked, of) = (all.looked, all.targets.len());
        let far = if all.due.is_none() { format!(" {} of {of}", looked + 1) } else { String::new() };
        popup(p, bottom, &format!("Searching\u{2026}{far}"));
    }
}

/// Over the list, just above what is below it. It comes with a letter and goes with
/// what was found, so the screen changes no more often because of it.
fn popup(p: &mut Painter, bottom: i32, text: &str) {
    let style = sans(34);
    let wide = p.text.width(text, style) + 96;
    let area = Rect::new((WIDTH - wide) / 2, bottom - 112, wide, 84);
    p.canvas.round_box(area.inset(-8), 50, 8, WHITE, WHITE);
    p.canvas.round(area, 42, BLACK);
    p.middle(area, text, Style { grey: WHITE, ..style });
}

fn line(p: &mut Painter, all: &Everywhere, item: &Item, area: Rect, i: usize, books: &[Reading], articles: &[Article]) {
    match item {
        Item::Part(name, count) => {
            p.left(area.x, area.y + 52, &format!("{name}, {count}"), soft(sans(32)));
            return;
        }
        Item::Book(at) => return library::line(p, *at, &books[*at], area),
        Item::Article(at) => {
            screens::article_line(p, &articles[*at], area);
            return p.on(area, Action::Article(*at));
        }
        Item::Name(target, title, count) => {
            p.line(area.x, area.y + 14, area.w);
            let mut right = area.right();
            if *count > SHOWN {
                p.arrow(right - 16, area.y + 47, 28, false);
                right -= 36;
            }
            let article = target.is_some_and(|target| all.targets[target].article);
            let count = match *count {
                0 => String::new(),
                MOST => format!("{MOST} or more"),
                1 => "1 place".into(),
                count => format!("{count} places"),
            };
            let count = [if article { "Article" } else { "" }, &*count];
            let count = count.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
            let more = if count.is_empty() { 0 } else { p.text.width(&count, sans(30)) + 40 };
            p.short(area.x, area.y + 74, right - area.x - more, title, serif(42));
            p.right(right, area.y + 72, &count, soft(sans(30)));
        }
        Item::Note(_, words) => {
            let end = p.block((area.x + 30, area.y + 46), area.w - 30, 2, words, soft(serif(36)), 50);
            p.canvas.round(Rect::new(area.x, area.y + 14, 6, end - area.y - 64), 3, BLACK);
        }
        Item::Place(_, hit) => screens::words_around(p, (area.x, area.y + 46), area.w, hit, 50),
    }
    p.on(area, Action::Result(i));
}

/// Everything about notes that a search needs.
pub fn noted(mark: i64, note: &screens::Note) -> Noted {
    let (book, words, remark) = (note.book.clone(), note.words.clone(), note.remark.clone());
    Noted { mark, from: note.from, book, words, remark }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_on_one_page_and_no_name_is_left_behind() {
        let kinds = [
            Item::Name(Some(0), String::new(), 9),
            Item::Note(1, String::new()),
            Item::Place(0, Hit::default()),
            Item::Place(0, Hit::default()),
            Item::Part("Books", 1),
            Item::Book(0),
            Item::Article(0),
        ];
        for bottom in [KEYBOARD, BAR] {
            for count in 0..60 {
                let items: Vec<Item> = (0..count).map(|i| kinds[i % kinds.len()].clone()).collect();
                let pages = pages(&items, bottom);
                let lines: Vec<usize> = pages.iter().cloned().flatten().collect();
                assert_eq!(lines, (0..count).collect::<Vec<_>>());
                for page in pages {
                    assert!(TOP + items[page.clone()].iter().map(tall).sum::<i32>() <= bottom);
                    let last = &items[page.end - 1];
                    assert!(page.end == count || !matches!(last, Item::Name(..) | Item::Part(..)));
                }
            }
        }
    }
}
