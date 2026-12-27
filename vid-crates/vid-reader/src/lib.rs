//! Keeps the pages around the reader's place drawn and ready, so a page turn
//! only has to copy one to the screen.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use vidpdf::{Book, Entry, Error, Link, Place, Result, Spot, Style, View, Word};

/// What to open and how.
pub struct Request {
    pub path: PathBuf,
    /// Where page counts are kept between openings.
    pub index: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    pub style: Style,
    pub start: Place,
}

/// Text settings to change to, and the place to keep.
#[derive(Clone)]
struct Styling {
    style: Style,
    index: Option<PathBuf>,
    place: Place,
    /// Tells it apart from a later one.
    number: u32,
}

/// Makes every page take this many milliseconds longer, so that tests can be as
/// slow as a scanned book on the Kindle.
#[doc(hidden)]
pub static SLOWER: AtomicU64 = AtomicU64::new(0);

/// How many pages are kept ready in the direction of reading, and behind. A
/// scanned page can take a second to draw, and a page turn much less.
const AHEAD: usize = 6;
const BEHIND: usize = 2;

/// How long the book is not counted after its style has changed. The reader may
/// well try another one, and should not have to wait for a chapter in between.
const QUIET: Duration = Duration::from_secs(3);

/// A page, ready to show.
pub struct Page {
    pub spot: Spot,
    /// Grey bytes, 255 being white.
    pub pixels: Vec<u8>,
    pub words: Vec<Word>,
    /// What can be tapped to go elsewhere.
    pub links: Vec<Link>,
    pub place: Place,
    /// The letter after the last one on the page.
    pub end: u32,
    /// How many pages its chapter has.
    pub pages: u32,
    /// The line of the contents this page belongs to.
    pub entry: Option<usize>,
}

/// Somewhere to jump to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Place(Place),
    /// A line of the contents.
    Entry(usize),
    /// Where a link on this page leads, by its number.
    Link(usize),
    /// From 0 to 1 through the book.
    Part(f32),
    /// The start of the next chapter; or of this one, then of the one before.
    Chapter(Turn),
}

/// Where a link has led to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    /// The letter its line begins with, unless that is at the top of the page.
    At(Option<u32>),
    /// The book does not have what it leads to.
    Nowhere,
}

/// Finds text among words, as ranges of their positions.
pub type Matcher = Arc<dyn Fn(&[Word]) -> Vec<Range<usize>> + Send + Sync>;

/// Something found, with the words around it and any spaces between.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hit {
    pub spot: Spot,
    pub place: Place,
    pub end: u32,
    pub before: String,
    pub words: String,
    pub after: String,
    pub entry: Option<usize>,
}

/// More would be no use to anyone and would fill the memory.
pub const MOST_HITS: usize = 300;

/// A search through the whole book, one chapter at a time.
struct Finding {
    matcher: Matcher,
    /// None once finished.
    next: Option<Spot>,
    hits: Vec<Hit>,
}

/// How a search is going.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub done: bool,
    /// From 0 to 1.
    pub part: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    Next,
    Back,
}

impl Turn {
    fn reverse(self) -> Turn {
        match self {
            Turn::Next => Turn::Back,
            Turn::Back => Turn::Next,
        }
    }
}

enum Job {
    Style(Styling),
    Draw(Spot, View),
    Link(Spot, Turn),
    Go(Goal),
    Find(Spot, Matcher),
    Count(u32),
}

struct State {
    spot: Spot,
    /// The way the reader is going, which is prepared first.
    heading: Turn,
    /// The part of the page the reader looks at. Always the whole of it unless
    /// the pages are fixed.
    view: View,
    /// Pages, and the part of each that was drawn.
    pages: HashMap<Spot, (View, Result<Arc<Page>>)>,
    links: HashMap<(Spot, Turn), Option<Spot>>,
    opened: Option<Result<()>>,
    contents: Arc<Vec<Entry>>,
    fixed: bool,
    /// Pages in each chapter, as far as they have been counted.
    counts: Vec<Option<u32>>,
    /// The counts in the style before this one, while there are no new ones.
    guess: Option<Vec<u32>>,
    /// When counting may go on.
    quiet: Instant,
    styling: Option<Styling>,
    styles: u32,
    going: Option<Goal>,
    /// Pages still to be turned, forward or back.
    steps: i32,
    /// The last turn ran into this end of the book.
    ended: Option<Turn>,
    /// Where the last link has led to.
    landed: Option<Landed>,
    finding: Option<Finding>,
    closing: bool,
}

impl State {
    fn ready(&self) -> Option<Result<Arc<Page>>> {
        let arrived = self.styling.is_none() && self.going.is_none() && self.steps == 0;
        self.drawn(self.spot).filter(|_| arrived).cloned()
    }

    /// The part of a page to show: other pages are read from their top.
    fn wanted(&self, spot: Spot) -> View {
        if spot == self.spot { self.view } else { View { y: 0, ..self.view } }
    }

    fn drawn(&self, spot: Spot) -> Option<&Result<Arc<Page>>> {
        self.pages.get(&spot).filter(|page| page.0 == self.wanted(spot)).map(|page| &page.1)
    }

    fn go(&mut self, spot: Spot) {
        self.view = self.wanted(spot);
        self.spot = spot;
    }

    /// Turns as many pages as it can without laying out another chapter.
    fn advance(&mut self) {
        while self.steps != 0 && self.styling.is_none() && self.going.is_none() {
            let turn = if self.steps > 0 { Turn::Next } else { Turn::Back };
            match self.link(self.spot, turn) {
                None => break,
                Some(None) => (self.steps, self.ended) = (0, Some(turn)),
                Some(Some(spot)) => {
                    self.go(spot);
                    self.steps -= self.steps.signum();
                }
            }
        }
        self.trim();
    }

    fn link(&self, spot: Spot, turn: Turn) -> Option<Option<Spot>> {
        // Fixed pages simply follow each other.
        if let (true, [Some(pages)]) = (self.fixed, &self.counts[..]) {
            let page = match turn {
                Turn::Next => Some(spot.page + 1).filter(|page| page < pages),
                Turn::Back => spot.page.checked_sub(1),
            };
            return Some(page.map(|page| Spot { page, ..spot }));
        }
        self.links.get(&(spot, turn)).copied()
    }

    /// What to do next. Anything the reader is waiting for comes first.
    fn next_job(&self) -> Option<Job> {
        if let Some(styling) = &self.styling {
            return Some(Job::Style(styling.clone()));
        }
        if let Some(goal) = self.going {
            return Some(Job::Go(goal));
        }
        if self.steps != 0 {
            return Some(Job::Link(self.spot, if self.steps > 0 { Turn::Next } else { Turn::Back }));
        }
        self.page_job().or_else(|| {
            let finding = self.finding.as_ref();
            let find = finding.and_then(|find| Some(Job::Find(find.next?, Arc::clone(&find.matcher))));
            find.or_else(|| {
                let next = self.counts.iter().position(Option::is_none)?;
                (Instant::now() >= self.quiet).then_some(Job::Count(next as u32))
            })
        })
    }

    /// How far through the book a page is. Exact once every chapter is counted.
    fn part(&self, spot: Spot) -> f32 {
        let pages: Option<Vec<u32>> = self.counts.iter().copied().collect();
        if let Some(pages) = pages {
            let before = pages[..spot.chapter as usize].iter().sum::<u32>() + spot.page;
            let last = pages.iter().sum::<u32>().saturating_sub(1);
            return if last == 0 { 1.0 } else { before as f32 / last as f32 };
        }
        let pages = self.counts[spot.chapter as usize].unwrap_or(1).max(1);
        // The chapters are as long as before compared with each other.
        if let Some(guess) = &self.guess {
            let chapter = spot.chapter as usize;
            let before = guess[..chapter].iter().sum::<u32>() as f32;
            let within = guess[chapter] as f32 * spot.page as f32 / pages as f32;
            return ((before + within) / guess.iter().sum::<u32>().saturating_sub(1).max(1) as f32).min(1.0);
        }
        (spot.chapter as f32 + spot.page as f32 / pages as f32) / self.counts.len().max(1) as f32
    }

    /// The page this many turns away, or the turn that has to be found first.
    fn away(&self, turn: Turn, turns: usize) -> std::result::Result<Option<Spot>, Job> {
        let mut spot = self.spot;
        for _ in 0..turns {
            match self.link(spot, turn) {
                None => return Err(Job::Link(spot, turn)),
                Some(None) => return Ok(None),
                Some(Some(next)) => spot = next,
            }
        }
        Ok(Some(spot))
    }

    /// The most useful page to prepare: this page, the next two the way the
    /// reader is going, the one behind, then the others.
    fn page_job(&self) -> Option<Job> {
        let ahead = |turns| (self.heading, turns);
        let behind = |turns| (self.heading.reverse(), turns);
        let order = [ahead(0), ahead(1), ahead(2), behind(1)].into_iter();
        let order = order.chain((3..=AHEAD).map(ahead)).chain((2..=BEHIND).map(behind));
        for (turn, turns) in order {
            match self.away(turn, turns) {
                Err(job) => return Some(job),
                Ok(Some(spot)) if self.drawn(spot).is_none() => return Some(Job::Draw(spot, self.wanted(spot))),
                Ok(_) => {}
            }
        }
        None
    }

    /// Forgets pages that are no longer near the reader.
    fn trim(&mut self) {
        let state = &*self;
        let near = |turn| (1..=AHEAD).filter_map(move |turns| state.away(turn, turns).ok().flatten());
        // The memory only has room for so many. Those behind are worth keeping
        // for as long as they fit, because the reader may turn round.
        let order = [state.spot].into_iter().chain(near(state.heading)).chain(near(state.heading.reverse()));
        let ready = order.filter(|spot| state.drawn(*spot).is_some());
        let keep: Vec<Spot> = ready.take(1 + AHEAD + BEHIND).collect();
        self.pages.retain(|spot, _| keep.contains(spot));
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed.wait(state).unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// An open book and the thread that prepares its pages.
pub struct Reader {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl Reader {
    /// Opens a book and waits for its first page.
    pub fn open(request: Request, pace: impl Fn(bool) + Send + 'static) -> Result<Reader> {
        let reader = Reader::begin(request, pace)?;
        while !reader.opened(Duration::from_secs(1))? {}
        Ok(reader)
    }

    /// Begins to open a book. Before anything else is asked of it, [`Reader::opened`]
    /// has to say that it is open. `pace` runs on the background
    /// thread whenever it changes whether somebody waits for what it does next, for
    /// example to change its priority.
    pub fn begin(request: Request, pace: impl Fn(bool) + Send + 'static) -> Result<Reader> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                spot: Spot::default(),
                heading: Turn::Next,
                view: View::default(),
                pages: HashMap::new(),
                links: HashMap::new(),
                opened: None,
                contents: Arc::default(),
                fixed: false,
                counts: Vec::new(),
                guess: None,
                quiet: Instant::now(),
                styling: None,
                styles: 0,
                going: None,
                steps: 0,
                ended: None,
                landed: None,
                finding: None,
                closing: false,
            }),
            changed: Condvar::new(),
        });
        let theirs = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("vid-pages".into())
            .stack_size(4 << 20)
            .spawn(move || {
                let _guard = CloseOnPanic(Arc::clone(&theirs));
                work(&theirs, &request, pace);
            })
            .map_err(|error| Error::new(error.to_string()))?;
        Ok(Reader { shared, worker: Some(worker) })
    }

    /// Whether the book is open and its first page is there. Waits for that, but not
    /// longer than told.
    pub fn opened(&self, longest: Duration) -> Result<bool> {
        let there = |state: &State| match &state.opened {
            Some(Err(error)) => Err(error.clone()),
            Some(Ok(())) if state.pages.contains_key(&state.spot) => Ok(true),
            _ if state.closing => Err(Error::new("the book could not be opened")),
            _ => Ok(false),
        };
        let state = self.shared.lock();
        let woken = self.shared.changed.wait_timeout_while(state, longest, |state| there(state) == Ok(false));
        there(&woken.unwrap_or_else(|poisoned| poisoned.into_inner()).0)
    }

    /// Closes the book without waiting for what it is just doing, which can take a
    /// while. Its file is closed when the thread has ended. Dropping it waits.
    pub fn leave(mut self) -> Option<thread::JoinHandle<()>> {
        self.worker.take()
    }

    pub fn spot(&self) -> Spot {
        self.shared.lock().spot
    }

    /// The current page.
    pub fn page(&self) -> Result<Arc<Page>> {
        let mut state = self.shared.lock();
        loop {
            if let Some(page) = state.ready() {
                return page;
            }
            if state.closing {
                return Err(Error::new("the book engine stopped"));
            }
            state = self.shared.wait(state);
        }
    }

    /// Moves one page and returns it, or None at either end of the book. A page
    /// that cannot be drawn is an error, but the reader has still moved.
    pub fn turn(&self, turn: Turn) -> Result<Option<Arc<Page>>> {
        self.step(turn);
        let page = self.page();
        if self.ended().is_some() { Ok(None) } else { page.map(Some) }
    }

    /// Starts moving one page, after any moves still under way. The page can be
    /// asked for with [`Reader::ready`].
    pub fn step(&self, turn: Turn) {
        let mut state = self.shared.lock();
        state.heading = turn;
        state.ended = None;
        state.steps += if turn == Turn::Next { 1 } else { -1 };
        state.advance();
        self.shared.changed.notify_all();
    }

    /// The end of the book the last turn ran into, if it did. Only said once.
    pub fn ended(&self) -> Option<Turn> {
        self.shared.lock().ended.take()
    }

    /// Where the link that was followed has led to. Only said once.
    pub fn landed(&self) -> Option<Landed> {
        self.shared.lock().landed.take()
    }

    /// Jumps elsewhere in the book and returns the page there.
    pub fn go(&self, goal: Goal) -> Result<Arc<Page>> {
        self.jump(goal);
        self.page()
    }

    /// Starts jumping elsewhere in the book.
    pub fn jump(&self, goal: Goal) {
        let mut state = self.shared.lock();
        (state.going, state.steps, state.ended, state.landed) = (Some(goal), 0, None, None);
        self.shared.changed.notify_all();
    }

    /// Looks at another part of the page, if the pages are fixed. It can be asked
    /// for with [`Reader::ready`], and following pages are prepared as large.
    pub fn look(&self, view: View) {
        let mut state = self.shared.lock();
        if state.fixed && state.view != view {
            state.view = view;
            state.trim();
            self.shared.changed.notify_all();
        }
    }

    pub fn view(&self) -> View {
        self.shared.lock().view
    }

    /// Waits a moment for the current page. True if it is ready.
    pub fn wait(&self, longest: Duration) -> bool {
        let state = self.shared.lock();
        let waiting = |state: &mut State| state.ready().is_none() && !state.closing;
        let woken = self.shared.changed.wait_timeout_while(state, longest, waiting);
        !woken.unwrap_or_else(|poisoned| poisoned.into_inner()).1.timed_out()
    }

    /// The number the page being opened has, from 1, if that is known already.
    pub fn number(&self) -> Option<u32> {
        let state = self.shared.lock();
        let known = state.fixed && state.steps == 0 && state.going.is_none();
        known.then_some(state.spot.page + 1)
    }

    /// Starts changing the text style, keeping a place. The page there can be
    /// asked for with [`Reader::ready`]. A search is given up.
    pub fn restyle(&self, style: Style, index: Option<PathBuf>, place: Place) {
        let mut state = self.shared.lock();
        state.styles += 1;
        state.styling = Some(Styling { style, index, place, number: state.styles });
        state.finding = None;
        self.shared.changed.notify_all();
    }

    /// The current page if there is no need to wait for it.
    pub fn ready(&self) -> Option<Result<Arc<Page>>> {
        let state = self.shared.lock();
        if state.closing { Some(Err(Error::new("the book engine stopped"))) } else { state.ready() }
    }

    pub fn contents(&self) -> Arc<Vec<Entry>> {
        Arc::clone(&self.shared.lock().contents)
    }

    /// True if the pages are fixed, so text settings do not apply.
    pub fn fixed(&self) -> bool {
        self.shared.lock().fixed
    }

    /// The number of a page in the whole book, from 1, and how many there are. None
    /// until every chapter has been counted.
    pub fn numbers(&self, spot: Spot) -> Option<(u32, u32)> {
        let state = self.shared.lock();
        let counts: Vec<u32> = state.counts.iter().copied().collect::<Option<_>>()?;
        let before: u32 = counts.get(..spot.chapter as usize)?.iter().sum();
        Some((before + spot.page + 1, counts.iter().sum()))
    }

    /// How far through the book the reader is, from 0 to 1.
    pub fn part(&self) -> f32 {
        let state = self.shared.lock();
        state.part(state.spot)
    }

    /// Starts looking through the whole book, replacing any earlier search.
    pub fn find(&self, matcher: Matcher) {
        let mut state = self.shared.lock();
        state.finding = Some(Finding { matcher, next: Some(Spot::default()), hits: Vec::new() });
        self.shared.changed.notify_all();
    }

    pub fn stop_finding(&self) {
        self.shared.lock().finding = None;
    }

    /// What the search has found so far; None if there is none.
    pub fn found(&self) -> Option<Found> {
        let state = self.shared.lock();
        let finding = state.finding.as_ref()?;
        let part = finding.next.map_or(1.0, |next| state.part(next));
        Some(Found { hits: finding.hits.clone(), done: finding.next.is_none(), part })
    }

    /// Waits until every page worth preparing is ready.
    pub fn settle(&self) {
        let mut state = self.shared.lock();
        while !state.closing
            && (state.styling.is_some() || state.going.is_some() || state.steps != 0 || state.page_job().is_some())
        {
            state = self.shared.wait(state);
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.shared.lock().closing = true;
        self.shared.changed.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Wakes anyone waiting if the background thread ends for any reason.
struct CloseOnPanic(Arc<Shared>);

impl Drop for CloseOnPanic {
    fn drop(&mut self) {
        self.0.lock().closing = true;
        self.0.changed.notify_all();
    }
}

/// The book as the background thread sees it.
struct Worker {
    book: Book,
    /// The text size.
    text: f32,
    contents: Arc<Vec<Entry>>,
    /// Where lines of the contents really point, found when needed.
    followed: HashMap<usize, Spot>,
}

impl Worker {
    fn follow(&mut self, entry: usize) -> Spot {
        if let Some(&spot) = self.followed.get(&entry) {
            return spot;
        }
        let line = &self.contents[entry];
        let spot = self.book.follow(line).unwrap_or(line.spot);
        self.followed.insert(entry, spot);
        spot
    }

    /// The last line of the contents at or before a page.
    fn entry(&mut self, spot: Spot) -> Option<usize> {
        let mut best = None;
        for entry in 0..self.contents.len() {
            let mut at = self.contents[entry].spot;
            if at.chapter == spot.chapter {
                at = self.follow(entry);
            }
            if at <= spot && best.is_none_or(|(other, _)| other <= at) {
                best = Some((at, entry));
            }
        }
        best.map(|(_, entry)| entry)
    }

    fn restyle(&mut self, styling: &Styling) -> Result<Spot> {
        self.followed.clear();
        self.text = styling.style.text;
        self.book.restyle(&styling.style)?;
        self.resolve(Goal::Place(styling.place), Spot::default(), None)
    }

    fn page(&mut self, spot: Spot, view: View) -> Result<Page> {
        self.book.view(view);
        let mut pixels = self.book.draw(spot)?;
        let words = self.book.words(spot).unwrap_or_default();
        if self.book.reflowable() {
            white(&mut pixels);
            crisp(&mut pixels, &words, self.book.width(), self.text);
        }
        let place = self.book.place(spot, &words);
        Ok(Page {
            spot,
            pixels,
            place,
            end: words.last().map_or(place.letter + 1, Word::end),
            words,
            links: self.book.links(spot).unwrap_or_default(),
            pages: self.book.chapter_pages(spot.chapter)?,
            entry: self.entry(spot),
        })
    }

    /// `counts` are the pages in each chapter, if all are known.
    fn resolve(&mut self, goal: Goal, now: Spot, counts: Option<Vec<u32>>) -> Result<Spot> {
        let spot = match goal {
            Goal::Place(place) => self.book.find(place)?,
            Goal::Entry(entry) if entry < self.contents.len() => self.follow(entry),
            // Links are looked up by `land`.
            Goal::Entry(_) | Goal::Link(_) => now,
            Goal::Part(part) => self.part(part.clamp(0.0, 1.0), counts)?,
            Goal::Chapter(turn) => self.chapter(turn, now),
        };
        self.settle(spot)
    }

    /// Follows a link on the page `now`.
    fn land(&mut self, link: usize, now: Spot) -> Result<(Spot, Landed)> {
        let links = self.book.links(now)?;
        let target = links.get(link).filter(|link| !link.outside).map(|link| self.book.target(&link.to));
        let Some((spot, letter)) = target.transpose()?.flatten() else { return Ok((now, Landed::Nowhere)) };
        let there = self.settle(spot)?;
        Ok((there, Landed::At(letter.filter(|_| there == spot))))
    }

    fn part(&mut self, part: f32, counts: Option<Vec<u32>>) -> Result<Spot> {
        if let Some(counts) = counts {
            let mut page = (part * counts.iter().sum::<u32>().saturating_sub(1) as f32).round() as u32;
            for (chapter, &pages) in counts.iter().enumerate() {
                if page < pages {
                    return Ok(Spot { chapter: chapter as u32, page });
                }
                page -= pages;
            }
        }
        let along = part * self.book.chapters() as f32;
        let chapter = (along as u32).min(self.book.chapters().saturating_sub(1));
        let page = ((along - chapter as f32) * self.book.chapter_pages(chapter)? as f32) as u32;
        Ok(Spot { chapter, page })
    }

    fn chapter(&mut self, turn: Turn, now: Spot) -> Spot {
        let next = |spot: Spot| match turn {
            Turn::Next => spot > now,
            Turn::Back => spot < now,
        };
        let near = match turn {
            Turn::Next => self.entry(now).map_or(0, |entry| entry + 1)..self.contents.len(),
            Turn::Back => 0..self.entry(now).map_or(0, |entry| entry + 1),
        };
        let mut lines: Vec<usize> = near.collect();
        if turn == Turn::Back {
            lines.reverse();
        }
        for entry in lines {
            let spot = self.follow(entry);
            if next(spot) {
                return spot;
            }
        }
        match turn {
            Turn::Next if self.contents.is_empty() && now.chapter + 1 < self.book.chapters() => {
                Spot { chapter: now.chapter + 1, page: 0 }
            }
            Turn::Next => now,
            Turn::Back if now.page > 0 => Spot { page: 0, ..now },
            Turn::Back => Spot { chapter: now.chapter.saturating_sub(1), page: 0 },
        }
    }

    /// The nearest page that exists.
    fn settle(&mut self, spot: Spot) -> Result<Spot> {
        let chapter = spot.chapter.min(self.book.chapters().saturating_sub(1));
        let pages = self.book.chapter_pages(chapter)?;
        let spot = Spot { chapter, page: spot.page.min(pages.saturating_sub(1)) };
        if pages > 0 {
            return Ok(spot);
        }
        if let Some(next) = self.book.after(spot)? {
            return Ok(next);
        }
        self.book.before(spot)?.ok_or_else(|| Error::new("this book has no pages"))
    }

    /// Searches one chapter, or one fixed page. Returns the hits and what is next.
    fn search(&mut self, at: Spot, matcher: &Matcher) -> (Vec<Hit>, Option<Spot>) {
        let fixed = !self.book.reflowable();
        let words = if fixed { self.book.words(at) } else { self.book.chapter_words(at.chapter) }.unwrap_or_default();
        let mut hits = Vec::new();
        for range in matcher(&words) {
            let hit = hit(&words, range, at.chapter);
            hits.push(Hit { entry: self.entry(hit.spot), ..hit });
        }
        let pages = if fixed { self.book.chapter_pages(at.chapter).unwrap_or(0) } else { 1 };
        let next = if at.page + 1 < pages {
            Some(Spot { page: at.page + 1, ..at })
        } else {
            Some(Spot { chapter: at.chapter + 1, page: 0 }).filter(|next| next.chapter < self.book.chapters())
        };
        (hits, next)
    }
}

/// Some of the words of a chapter, with a few around them.
pub fn hit(words: &[Word], range: Range<usize>, chapter: u32) -> Hit {
    let (first, last) = (&words[range.start], &words[range.end - 1]);
    let gap = |at: usize| if words.get(at).is_some_and(|word| word.joined) { "" } else { " " };
    Hit {
        spot: Spot { chapter, page: first.page },
        place: Place { chapter, letter: first.letter },
        end: last.end(),
        before: sentence(&words[range.start.saturating_sub(14)..range.start]) + gap(range.start),
        words: sentence(&words[range.clone()]),
        after: gap(range.end).to_owned() + &sentence(&words[range.end..words.len().min(range.end + 40)]),
        entry: None,
    }
}

/// Words as they are read, with spaces where the book has them.
pub fn sentence(words: &[Word]) -> String {
    let mut text = String::new();
    for word in words {
        if !word.joined && !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text
}

fn start(request: &Request) -> Result<(Worker, Spot)> {
    let mut book = Book::open(&request.path, request.index.as_deref(), request.width, request.height, &request.style)?;
    let contents = Arc::new(book.contents().unwrap_or_default());
    let mut worker = Worker { book, text: request.style.text, contents, followed: HashMap::new() };
    let spot = worker.resolve(Goal::Place(request.start), Spot::default(), None)?;
    Ok((worker, spot))
}

fn work(shared: &Shared, request: &Request, pace: impl Fn(bool)) {
    pace(true);
    let mut hurrying = true;
    let opened = start(request);
    let mut state = shared.lock();
    let mut worker = match opened {
        Ok((worker, spot)) => {
            state.spot = spot;
            state.contents = Arc::clone(&worker.contents);
            state.fixed = !worker.book.reflowable();
            state.counts = vec![None; worker.book.chapters() as usize];
            state.opened = Some(Ok(()));
            worker
        }
        Err(error) => {
            state.opened = Some(Err(error));
            shared.changed.notify_all();
            return;
        }
    };
    // Counting a whole book takes a while, so it is saved as soon as it is done.
    let mut index = request.index.clone();
    while !state.closing {
        let Some(job) = state.next_job() else {
            let quiet = state.quiet.saturating_duration_since(Instant::now());
            state = if quiet.is_zero() {
                shared.wait(state)
            } else {
                let woken = shared.changed.wait_timeout(state, quiet);
                woken.unwrap_or_else(|poisoned| poisoned.into_inner()).0
            };
            continue;
        };
        let (now, counts) = (state.spot, state.counts.iter().copied().collect());
        let awaited = state.ready().is_none();
        drop(state);
        if awaited != hurrying {
            pace(awaited);
            hurrying = awaited;
        }
        // The slow part runs unlocked, so a turn to a ready page never waits.
        match job {
            Job::Style(styling) => {
                let spot = worker.restyle(&styling);
                index = styling.index;
                state = shared.lock();
                // Another change may have been asked for meanwhile.
                if state.styling.as_ref().is_some_and(|latest| latest.number == styling.number) {
                    state.styling = None;
                    state.go(spot.unwrap_or(now));
                }
                if let Some(counts) = counts {
                    state.guess = Some(counts);
                }
                state.counts.fill(None);
                state.quiet = Instant::now() + QUIET;
                state.pages.clear();
                state.links.clear();
                state.advance();
            }
            Job::Go(goal) => {
                let (spot, landed) = match goal {
                    Goal::Link(link) => {
                        let (spot, landed) = worker.land(link, now).unwrap_or((now, Landed::Nowhere));
                        (Ok(spot), Some(landed))
                    }
                    _ => (worker.resolve(goal, now, counts), None),
                };
                state = shared.lock();
                // A place that cannot be reached leaves the reader where they were.
                if state.going == Some(goal) {
                    (state.going, state.landed) = (None, landed);
                    state.go(spot.unwrap_or(now));
                    state.heading = Turn::Next;
                    state.advance();
                }
            }
            Job::Draw(spot, view) => {
                let page = worker.page(spot, view).map(Arc::new);
                thread::sleep(Duration::from_millis(SLOWER.load(Ordering::Relaxed)));
                state = shared.lock();
                if let Ok(page) = &page {
                    state.counts[spot.chapter as usize] = Some(page.pages);
                }
                state.pages.insert(spot, (view, page));
                state.trim();
            }
            Job::Link(spot, turn) => {
                let found = match turn {
                    Turn::Next => worker.book.after(spot),
                    Turn::Back => worker.book.before(spot),
                };
                state = shared.lock();
                // An unreadable chapter ends the book here rather than looping.
                state.links.insert((spot, turn), found.unwrap_or(None));
                state.advance();
            }
            Job::Find(at, matcher) => {
                let (hits, next) = worker.search(at, &matcher);
                state = shared.lock();
                // The reader may have started another search meanwhile.
                if let Some(finding) = state.finding.as_mut().filter(|f| Arc::ptr_eq(&f.matcher, &matcher)) {
                    finding.hits.extend(hits);
                    finding.next = next.filter(|_| finding.hits.len() < MOST_HITS);
                    finding.hits.truncate(MOST_HITS);
                }
            }
            Job::Count(chapter) => {
                let pages = worker.book.chapter_pages(chapter).unwrap_or(0);
                state = shared.lock();
                state.counts[chapter as usize] = Some(pages);
                if state.counts.iter().all(Option::is_some) {
                    drop(state);
                    if let Some(index) = &index {
                        let _ = worker.book.save_index(index);
                    }
                    state = shared.lock();
                }
            }
        }
        shared.changed.notify_all();
    }
    drop(state);
    if let Some(index) = &index {
        let _ = worker.book.save_index(index);
    }
}
/// Some books put a pale shade behind everything, which e-ink shows as dirt. It
/// becomes white; the corner says how dark it is.
fn white(pixels: &mut [u8]) {
    let shade = pixels[0];
    if (225..255).contains(&shade) {
        pixels.iter_mut().filter(|grey| **grey >= shade).for_each(|grey| *grey = 255);
    }
}

/// Darkens the edges of letters and drops their faintest fringe, which e-ink
/// shows as a blur. Small letters have thin lines that are mostly edge, so they
/// need more of it. Only where there are words, so pictures stay as they are.
fn crisp(pixels: &mut [u8], words: &[Word], width: usize, text: f32) {
    let height = pixels.len() / width;
    // 1 for the smallest text, 0 from the fifth size on.
    let small = ((55.0 - text) / 23.0).clamp(0.0, 1.0);
    let (gain, fringe) = (1.7 + 0.9 * small, 25.5 + 38.0 * small);
    let tone: [u8; 256] = std::array::from_fn(|grey| {
        let ink = 255.0 - grey as f32;
        255 - (ink * gain - fringe).clamp(0.0, 255.0) as u8
    });
    // Letters reach a little outside their area, and areas can overlap. Rows
    // are done once each, from where the last word on them ended.
    let mut done = vec![0usize; height];
    let mut areas: Vec<[i32; 4]> = words.iter().filter(|word| !word.text.is_empty()).map(|word| word.area).collect();
    areas.sort_unstable_by_key(|area| area[0]);
    for [x, y, w, h] in areas {
        let (left, right) = ((x - 6).max(0) as usize, ((x + w + 6).max(0) as usize).min(width));
        let rows = (y - 8).max(0) as usize..((y + h + 8).max(0) as usize).min(height);
        for y in rows {
            let from = left.max(done[y]);
            if from < right {
                pixels[y * width + from..y * width + right].iter_mut().for_each(|grey| *grey = tone[*grey as usize]);
                done[y] = right;
            }
        }
    }
}
