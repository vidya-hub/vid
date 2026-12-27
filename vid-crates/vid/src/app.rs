//! The whole of vid apart from the machine it runs on: touches go in, and a
//! picture of the screen comes out.

use crate::add::{self, Ways};
use crate::alone::{Alone, Changed};
use crate::articles::{Articles, News, Tap};
use crate::book::{Card, chapter_name, file_title, line_name};
use crate::clock::Clock;
use crate::everywhere::{self, Everywhere, Item, Target};
use crate::home::{Home, Tap as Arrange, Things, count_day, write};
use crate::import::{Arrived, Folder, Import, State};
use crate::library;
use crate::pages;
use crate::receive::{self, Receive};
use crate::rest::{self, Kind as RestKind, Rest};
use crate::screens::{self, Article, Handles, LINES, Light, Line, Look, Note, Page, Reading, Searching, Stage, Status};
use crate::search::{Search, matcher};
use crate::settings;
use crate::shelf::{KINDS, NoteShelf, NoteSort, Popup, Shelf, Tab};
use crate::storage::{self, Disk, Known, Storage};
use crate::tail::{Job, Tail};
use crate::terminal::{self, Terminal};
use crate::ui::{Action, BAR, EDGE, HEIGHT, Painter, WIDTH, touched};
use crate::update::{State as UpdateState, Updates};
use crate::wifi::{self, Job as WifiJob, Keys, Wifi};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vid_gfx::{Canvas, Image, Rect, Type};
use vid_hal::touch::Touch;
use vid_reader::{Found, Goal, Landed, Reader, Request, Turn, sentence};
use vid_store::{Kind, Mark, SavedBook, Store};
use vid_sync::wifi::Radio;
use vid_sync::{Hub, Tailscale, Web, read_list};
use vidpdf::{Entry, Place, Style, View as Part, Word};

/// Where vid keeps things, and what only the machine knows.
#[derive(Clone)]
pub struct Setup {
    /// The folder with the reader's books. Books are added to it, never changed, and
    /// only deleted when the reader says so.
    pub books: PathBuf,
    /// The folder of saved articles.
    pub articles: PathBuf,
    /// The whole drive, whose other folders may hold books as well.
    pub drive: PathBuf,
    /// The way to free libraries, if this machine has one.
    pub web: Option<Web>,
    /// A file with the address of the reader's server. It need not exist.
    pub hub: PathBuf,
    /// Tailscale, if it is on this machine.
    pub tailscale: Option<Tailscale>,
    /// Wi-Fi, if vid can control it here.
    pub wifi: Option<Radio>,
    /// A folder for the database, on a disk that survives a sudden restart.
    pub data: PathBuf,
    /// A folder for covers and page counts, which can be made again.
    pub cache: PathBuf,
    /// Everything that is vid's own, to say how much room it takes.
    pub own: Vec<PathBuf>,
    /// Free and total bytes of the drive that holds a path.
    pub disk: Disk,
    pub battery: u32,
    pub charging: bool,
    /// The folder with the reader's pictures for the sleep screen.
    pub sleep: PathBuf,
    /// How to have vid start by itself, if the machine can do that.
    pub starter: Option<crate::alone::Starter>,
    /// Where new versions of vid come from, if this machine can take them.
    pub updater: Option<vid_sync::update::Updater>,
    /// How others in the same Wi-Fi can send files, if that works here.
    pub receive: Option<crate::receive::Door>,
    /// What this machine can do about the time, if anything.
    pub clock: Option<crate::clock::Keeper>,
    /// None if the screen has no light of its own.
    pub light: Option<Light>,
    /// Runs first on every background thread, for example to lower its priority.
    pub background: fn(),
    /// The same thread runs this when the reader waits for what it does next.
    pub awaited: fn(),
    /// Whether the Terminal is there. Only on the reader's own Kindle: elsewhere others,
    /// or a test, could run something with it.
    pub commands: bool,
}

type Error = Box<dyn std::error::Error>;

const TEXT: [f32; 6] = [32.0, 37.0, 42.0, 48.0, 55.0, 64.0];
const SPACING: [f32; 6] = [1.2, 1.3, 1.4, 1.55, 1.7, 1.9];
const MARGIN: [u32; 6] = [40, 72, 104, 136, 168, 200];
/// Steps of the text size that follow each other faster than this are shown as
/// one change of the page.
const STEPS: Duration = Duration::from_millis(380);
/// How long a page may take before vid says that it is being opened.
const PATIENCE: Duration = Duration::from_millis(180);
/// What is known of Wi-Fi for this long is still true.
const LATELY: Duration = Duration::from_secs(5);
/// How far a finger goes across a page or a widget to turn it.
const SWIPE: i32 = 120;
/// How far it goes over a list to turn it. That happens at once, while the finger is
/// still on its way. Enough that no tap is taken for it.
const SCROLL: i32 = 80;
/// A finger that comes down from above this brings the panel.
const TOP: i32 = 90;
/// Two fingers have to spread this much for the next text size.
const SPREAD: f32 = 1.22;
/// How large a page can get, in percent.
const LARGEST: f32 = 400.0;
/// How long a finger rests on a word before it is highlighted.
const HOLD: Duration = Duration::from_millis(500);
/// How long until saving is tried again when it did not work, as on a full disk.
const AGAIN: Duration = Duration::from_secs(60);
/// The longest address of a page that can be typed.
/// Letters that can be typed to search for.
const MOST_TYPED: usize = 60;
const MOST_ADDRESS: usize = 400;
/// How long a book may take to open before the screen says so, and at the start of vid.
const OPENS: Duration = Duration::from_millis(700);
const START: Duration = Duration::from_secs(4);
/// Longer waits for a page are written to the log.
const SLOW: Duration = Duration::from_millis(300);

/// Something only the machine can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Sleep,
    Restart,
    TurnOff,
    /// To start vid again, which is a newer one by then.
    Update,
}

/// The times of the world, in minutes from the one in Greenwich.
const ZONES: [i32; 38] = [
    -720, -660, -600, -570, -540, -480, -420, -360, -300, -240, -210, -180, -120, -60, 0, 60, 120, 180, 210, 240, 270,
    300, 330, 345, 360, 390, 420, 480, 525, 540, 570, 600, 630, 660, 720, 765, 780, 840,
];
/// The way back from a link stays for this many pages.
const STAYS: u32 = 3;
/// Written down in place of a time zone when the reader has not chosen one.
const AUTOMATIC: i64 = 10_000;
/// The reader is told when the battery has come down to these.
const LOW: [u32; 2] = [10, 5];
/// How long the power button's menu stays. The Kindle does not sleep meanwhile.
const CHOOSING: Duration = Duration::from_secs(30);
/// The picture for the sleep screen is made when nobody waits for anything else.
const LATER: Duration = Duration::from_secs(5);
/// The setting that says which version's news were read.
const NEWS_READ: &str = "news-read";

enum Screen {
    Home,
    /// Home while its parts are being changed.
    Arrange,
    Library {
        page: usize,
    },
    /// The places books or articles can come from.
    Import,
    /// Waiting for files from others in the same Wi-Fi.
    Receive,
    Folders {
        page: usize,
    },
    /// One folder, by its name.
    Folder {
        name: String,
        page: usize,
    },
    /// A free library.
    Shop {
        page: usize,
        search: Option<(Search, bool)>,
    },
    /// Typing the address of a page of the internet, or waiting for it.
    WebPage {
        typing: bool,
        capitals: bool,
    },
    Notes {
        page: usize,
    },
    /// What was found among everything.
    Results {
        page: usize,
    },
    Settings,
    /// Choosing the sleep screen.
    SleepScreens,
    /// Typing the words for it.
    SleepWords {
        words: String,
        keys: Keys,
    },
    Tools,
    Storage,
    Terminal,
    Tailscale,
    /// Typing the key.
    Key,
    /// Typing the address of the server.
    Server,
    /// The networks around.
    Wifi {
        page: usize,
    },
    /// Typing the password of one.
    Password,
    Articles {
        page: usize,
    },
    Reader {
        menu: bool,
    },
    Contents {
        page: usize,
        bookmarks: bool,
    },
    /// Search inside the book; the search itself is kept with the book.
    Find {
        page: usize,
        typing: bool,
    },
}

/// The book or article being read. It is always the first on its shelf.
/// Something said over the screen, until it is answered.
enum Message {
    Say(String),
    /// About a network the Kindle knows, and if it is in it.
    Network(String, bool),
    /// The reader has come to the end of an article.
    End(End),
    /// Sleep, restart or turn off, asked at that time.
    Power(Instant),
    /// Whether vid should start by itself from now on.
    Alone,
    /// It does now.
    Started,
    /// What this version brings, the first time it is on Home.
    News,
    /// The battery has only so much left.
    Low(u32),
    /// A link leads to this address of the internet.
    Outside(String),
    /// A book of this name is being opened.
    Opening(String),
    /// Whether to delete these.
    Delete(Vec<Doomed>),
}

/// A book or article that may be deleted.
struct Doomed {
    article: bool,
    id: i64,
}

/// A book that takes a while to open.
struct Opening {
    reader: Reader,
    article: bool,
    id: i64,
    since: Instant,
    then: Option<Then>,
}

/// What to do when a book is open.
enum Then {
    /// Show these letters, in a chapter.
    Show(u32, u32, u32),
    /// Search in it.
    Find(Search),
}

struct End {
    title: String,
    /// What to read next, by the name of its file.
    next: Option<(String, String)>,
    finished: usize,
    all: usize,
}

struct Open {
    article: bool,
    reader: Reader,
    page: Arc<vid_reader::Page>,
    contents: Arc<Vec<Entry>>,
    bookmarks: Vec<Mark>,
    highlights: Vec<Mark>,
    /// The place to keep when the text size changes, so that trying several
    /// sizes does not drift away from it.
    anchor: Place,
    /// When the text style was changed, if its page is still to be shown.
    restyled: Option<Instant>,
    /// When the reader last asked for another page, until it is shown.
    moved: Option<Instant>,
    /// The screen says that a page is being opened.
    opening: bool,
    saved: bool,
    /// Letters under the reader's finger, from and to.
    chosen: Option<(u32, u32)>,
    adjusting: Option<Adjusting>,
    /// Letters found by the search, in a chapter.
    shown: Option<(u32, u32, u32)>,
    /// Where the links were that were followed, the last one at the end.
    trail: Vec<Place>,
    /// How many pages were turned since.
    turned: u32,
    /// The page was drawn with its number in the whole book.
    numbered: bool,
    /// The letter a link has led to, on this page.
    target: Option<u32>,
    search: Search,
    found: Option<Found>,
}

struct Press {
    from: (i32, i32),
    at: (i32, i32),
    since: Instant,
    action: Option<Action>,
    held: bool,
    grip: Option<Grip>,
    /// The bar it began on. It may go anywhere from there.
    bar: Option<Rect>,
}

/// A finger on one of a highlight's two handles.
#[derive(Clone, Copy)]
struct Grip {
    /// The word at the other end, which stays where it is.
    other: usize,
    /// From the finger to the middle of the text line, so that the finger does
    /// not have to cover the words.
    away: (i32, i32),
}

/// Two fingers on the screen, or what they asked for until it is shown.
struct Pinch {
    /// How far apart they were at first, and are now.
    from: i32,
    apart: i32,
    /// The point between them.
    at: (i32, i32),
    /// They have left, and the page is on its way.
    over: bool,
}

impl Pinch {
    fn ratio(&self) -> f32 {
        self.apart.max(40) as f32 / self.from.max(40) as f32
    }
}

/// The highlight whose handles are shown.
#[derive(Clone, Copy)]
struct Adjusting {
    id: i64,
    from: u32,
    to: u32,
}

/// A book that has been looked at for the first time.
struct Seen {
    id: i64,
    file: String,
    stamp: String,
    card: Card,
}

pub struct App {
    setup: Setup,
    store: Store,
    canvas: Canvas,
    text: Type,
    touch: Vec<(Rect, Action)>,
    shelf: Vec<Reading>,
    /// How the Library shows them.
    arranged: Shelf,
    arranged_articles: Shelf,
    arranged_notes: NoteShelf,
    /// The part of the Library that was shown last.
    tab: Tab,
    popup: Popup,
    import: Import,
    receive: Receive,
    /// When it was last tried to open it.
    receive_tried: Instant,
    /// The address of a page, while it is typed, and what is wrong with it.
    address: String,
    odd: &'static str,
    articles: Articles,
    tail: Tail,
    wifi: Wifi,
    clock: Clock,
    /// The time zone that the reader has chosen instead of the machine's.
    own_zone: Option<i32>,
    /// The panel with the switches is over the screen.
    panel: bool,
    /// Where the networks were opened from.
    before: Option<Screen>,
    storage: Storage,
    terminal: Terminal,
    /// The last search among everything, and the page of its list.
    everywhere: Option<Everywhere>,
    results: usize,
    /// It looks inside the books, and not for their names.
    look_inside: bool,
    alone: Alone,
    updates: Updates,
    /// What this version brings was not shown yet.
    news_waits: bool,
    /// When a finger was on the screen last.
    touched: Instant,
    /// The page of Settings that is open.
    group: Option<settings::Group>,
    home: Home,
    /// Today, in days since 1970.
    today: i64,
    /// Titles of every book ever seen, for notes in books that are gone.
    titles: HashMap<i64, String>,
    notes: Vec<(Mark, Note)>,
    seen: Receiver<Seen>,
    /// For the threads that look at new books.
    see: Sender<Seen>,
    look: Look,
    /// What the pages were laid out with. The other can be ahead while a finger is on a bar.
    styled: Look,
    status: Status,
    status_read: Instant,
    /// When something could not be saved, until it is.
    unsaved: Option<Instant>,
    wish: Option<Wish>,
    rest: Rest,
    /// When its picture can be made.
    rest_after: Instant,
    /// What the disk knows of the reader being in a book: 1, or 2 for an article.
    reading: i64,
    screen: Screen,
    message: Option<Message>,
    open: Option<Open>,
    /// What will be open next.
    opening: Option<Opening>,
    /// Books that are still being closed.
    leaving: Vec<JoinHandle<()>>,
    press: Option<Press>,
    pinch: Option<Pinch>,
    /// The only widget on Home that has to be drawn again.
    only: Option<usize>,
}

impl App {
    pub fn new(setup: Setup, now: Instant) -> Result<App, Error> {
        std::fs::create_dir_all(&setup.data)?;
        std::fs::create_dir_all(&setup.cache)?;
        let mut store = Store::open(&setup.data.join("vid.db"))?;
        let clock = Clock::new(setup.clock, store.zone()?, setup.background);
        let own_zone = store.setting("zone-own")?.map(|zone| zone as i32).filter(|zone| ZONES.contains(zone));
        store.set_zone(own_zone.unwrap_or(clock.zone));
        let step = |name: &str, usual: u32| -> Result<u32, Error> {
            let saved = store.setting(name)?.and_then(|step| u32::try_from(step).ok());
            Ok(saved.filter(|step| (1..=6).contains(step)).unwrap_or(usual))
        };
        let look = Look { text: step("text", 3)?, line: step("line", 3)?, margin: step("margin", 2)?, steps: 6 };
        let (see, seen) = channel();
        let shelf = shelve(&setup, &store, &see)?;
        let shelf_of = |name| Ok::<_, Error>(store.setting(name)?.map_or_else(Shelf::default, Shelf::from_number));
        let (arranged, arranged_articles) = (shelf_of("library")?, shelf_of("library-articles")?);
        let sort = store.setting("library-notes")?.map_or_else(NoteSort::default, NoteSort::from_number);
        let tab = store.setting("library-tab")?.map_or_else(Tab::default, Tab::from_number);
        let import = Import::new(&setup);
        let receive = Receive::new(&setup);
        let articles = Articles::load(&setup, &store)?;
        let key = setup.hub.with_file_name("vid-tailscale-key.txt");
        if let Some(tailscale) = &setup.tailscale {
            tailscale.switch(store.setting("tailscale")? != Some(0));
        }
        let tail = Tail::new(setup.tailscale.clone(), key, setup.background);
        let wifi = Wifi::new(setup.wifi.clone(), setup.background);
        let storage = Storage::new(&setup);
        let terminal = Terminal::new(&setup.drive, now);
        let alone = Alone::new(setup.starter.clone(), setup.background);
        let updates = Updates::new(setup.updater.clone(), setup.background);
        let read = store.text(NEWS_READ)?;
        let news_waits = !updates.news.is_empty() && read != Some(updates.here.to_string());
        let today = count_day(&store.today()?).unwrap_or_default();
        let home = Home::load(setup.data.join("vid-home.json"));
        let status = Status {
            time: store.clock()?,
            battery: setup.battery,
            charging: setup.charging,
            light: setup.light,
            wifi: None,
        };
        let mut rest = Rest::new(setup.sleep.clone(), setup.background);
        rest.kind = store.setting("sleep-screen")?.map_or_else(RestKind::default, RestKind::from_number);
        rest.words = store.text("sleep-words")?.unwrap_or(rest.words);
        rest.fixed = store.text("sleep-picture")?.unwrap_or_default();
        rest.turn = store.setting("sleep-turn")?.unwrap_or(0) as usize;
        let reading = store.setting("reading")?.unwrap_or(0);
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        canvas.dark = store.setting("dark")? == Some(1);
        let mut app = App {
            setup,
            store,
            canvas,
            text: Type::new(),
            touch: Vec::new(),
            shelf,
            arranged,
            arranged_articles,
            arranged_notes: NoteShelf { sort, book: None },
            tab,
            popup: Popup::Away,
            import,
            receive,
            address: String::new(),
            odd: "",
            articles,
            tail,
            wifi,
            clock,
            own_zone,
            panel: false,
            before: None,
            storage,
            alone,
            updates,
            news_waits,
            touched: now,
            group: None,
            home,
            today,
            titles: HashMap::new(),
            notes: Vec::new(),
            seen,
            see,
            look,
            styled: look,
            status,
            status_read: now,
            unsaved: None,
            wish: None,
            rest,
            rest_after: now + LATER,
            reading,
            terminal,
            everywhere: None,
            results: 0,
            look_inside: false,
            screen: Screen::Home,
            message: None,
            open: None,
            opening: None,
            leaving: Vec::new(),
            press: None,
            pinch: None,
            only: None,
            receive_tried: now,
        };
        app.load_notes()?;
        app.draw();
        Ok(app)
    }

    /// What the screen should show. If it is dark, every dot is to be turned around on
    /// the way there.
    pub fn picture(&self) -> &Canvas {
        &self.canvas
    }

    /// The areas that can be touched now.
    pub fn areas(&self) -> &[(Rect, Action)] {
        &self.touch
    }

    /// How bright the reader wants the light.
    pub fn light(&self) -> Option<Light> {
        self.status.light
    }

    /// What the reader wants the machine to do. It is only told once.
    pub fn wish(&mut self) -> Option<Wish> {
        self.wish.take()
    }

    /// True if the picture changed.
    pub fn set_battery(&mut self, battery: u32) -> bool {
        let old = std::mem::replace(&mut self.status.battery, battery);
        let low = LOW.iter().any(|&low| battery <= low && low < old) && !self.status.charging;
        if low && self.message.is_none() {
            self.message = Some(Message::Low(battery));
            return self.draw();
        }
        old != battery && self.shows_battery() && self.draw()
    }

    /// True if the picture changed.
    pub fn set_charging(&mut self, charging: bool) -> bool {
        let changed = std::mem::replace(&mut self.status.charging, charging) != charging;
        // Then nobody has to be asked for it any more.
        let asked = self.message.take_if(|message| charging && matches!(message, Message::Low(_))).is_some();
        (asked || changed && self.shows_battery()) && self.draw()
    }

    fn shows_battery(&self) -> bool {
        matches!(self.screen, Screen::Home) || self.panel
    }

    /// The power button is held: asks what to do.
    pub fn ask_power(&mut self, now: Instant) {
        // The finger may be on the screen as well.
        let kept = self.let_go();
        self.report(kept);
        self.home.give_up();
        (self.press, self.pinch, self.panel) = (None, None, false);
        self.message = Some(Message::Power(now));
        self.draw();
    }

    pub fn asks_power(&self) -> bool {
        matches!(self.message, Some(Message::Power(_)))
    }

    /// Goes on where the reader was when vid ended, if that was in a book.
    pub fn go_on(&mut self, now: Instant) {
        let article = self.reading == 2;
        let shelf = if article { &self.articles.saved } else { &self.shelf };
        if self.reading > 0 && shelf.first().is_some_and(|book| book.part.is_some()) {
            // The picture for the start is still there meanwhile.
            let opened = self.open_within(START, article, 0, None, now);
            self.report(opened);
            self.draw();
        }
    }

    /// The book that was read last, for the sleep screen.
    fn last_book(&self) -> Option<PathBuf> {
        self.shelf.first().filter(|book| book.part.is_some()).map(|book| self.path(book))
    }

    /// Draws the sleep screen. The picture stays until `wake`.
    pub fn rest(&mut self) -> &Canvas {
        let path = self.last_book();
        self.rest.hurry(path.as_deref());
        let book = path.as_deref().zip(self.shelf.first().map(|book| &book.card));
        let mut painter = Painter::new(&mut self.canvas, &mut self.text);
        rest::asleep(&mut painter, &self.rest.face(book, None));
        self.touch.clear();
        &self.canvas
    }

    /// The old page is still shown, and only a small part of the screen says
    /// what is to come.
    fn catching_up(&self) -> bool {
        self.open.as_ref().is_some_and(|open| open.restyled.is_some() || open.opening)
    }

    /// Shows the page the reader has asked for, once it is ready. A new text
    /// size is only shown when no step has followed the last one for a moment.
    fn catch_up(&mut self, now: Instant) -> bool {
        let Some(open) = &mut self.open else { return false };
        if open.moved.is_none() && open.restyled.is_none_or(|since| now.duration_since(since) < STEPS) {
            return false;
        }
        let Some(page) = open.reader.ready() else { return false };
        let (moved, anchor) = (open.moved.take(), open.anchor);
        (open.opening, open.restyled) = (false, None);
        self.pinch = self.pinch.take().filter(|pinch| !pinch.over);
        let stayed = moved.is_some() && page.as_ref().is_ok_and(|page| Arc::ptr_eq(page, &open.page));
        let ended = open.reader.ended() == Some(Turn::Next);
        let landed = open.reader.landed();
        if let Some(wait) = moved.map(|since| now.duration_since(since)).filter(|wait| *wait > SLOW) {
            eprintln!("a page came {} ms after the last tap", wait.as_millis());
        }
        match page {
            Ok(_) if stayed => {}
            Ok(page) => self.arrive(page),
            Err(error) => self.report(Err(error.into())),
        }
        if let (None, Some(open)) = (moved, &mut self.open) {
            open.anchor = anchor;
        }
        if let (Some(landed), Some(open)) = (landed, &mut self.open) {
            match landed {
                Landed::At(letter) => open.target = letter,
                Landed::Nowhere => {
                    self.message = Some(Message::Say("This link leads to something that is not in the book.".into()))
                }
            }
            if landed == Landed::Nowhere || stayed {
                // Nothing to go back to.
                open.trail.pop();
            }
        }
        self.describe();
        if stayed && ended {
            self.message = Some(self.the_end());
        }
        true
    }

    /// True when the pages have just been counted and the one on the screen has no number.
    fn look_at_numbers(&mut self) -> bool {
        let shown = matches!(self.screen, Screen::Reader { .. });
        let Some(open) = &mut self.open else { return false };
        let counted = open.reader.numbers(open.page.spot).is_some();
        let new = counted && !open.numbered && open.moved.is_none() && open.restyled.is_none();
        open.numbered = if new { true } else { open.numbered && counted };
        new && shown
    }

    /// What to say on the last page. Articles are short, so another may follow.
    fn the_end(&self) -> Message {
        let article = self.articles.saved.first().filter(|_| self.open.as_ref().is_some_and(|open| open.article));
        let Some(article) = article else { return Message::Say("This is the end of the book.".into()) };
        let all = self.articles.shown();
        let next = screens::in_order(&all).into_iter().map(|i| &all[i]).find(|other| {
            other.stage() != Stage::Finished && other.file.as_ref().is_some_and(|file| *file != article.file)
        });
        Message::End(End {
            title: article.card.title.clone(),
            next: next.and_then(|next| Some((next.file.clone()?, next.title.clone()))),
            finished: all.iter().filter(|article| article.stage() == Stage::Finished).count(),
            all: all.len(),
        })
    }

    /// Follows the reader to another page. If that takes long, the old page
    /// stays, and says so.
    fn follow(&mut self, now: Instant) {
        let Some(open) = &mut self.open else { return };
        (open.shown, open.target) = (None, None);
        if open.moved.replace(now).is_none() {
            open.reader.wait(PATIENCE);
        }
        if !self.catch_up(now)
            && let Some(open) = &mut self.open
        {
            open.opening = true;
        }
    }

    /// The page the reader asked for is not on the screen yet.
    pub fn late(&self) -> bool {
        let moves = self.open.as_ref().is_some_and(|open| open.moved.is_some() || open.restyled.is_some());
        moves || self.opening.is_some()
    }

    /// The page on the screen has its number in the whole book.
    pub fn numbered(&self) -> bool {
        self.open.as_ref().is_none_or(|open| open.numbered)
    }

    /// Words are being typed. Between two of them there is time to smooth them.
    pub fn typing(&self) -> bool {
        match self.screen {
            Screen::Shop { search: Some((_, typing)), .. } => typing,
            Screen::Results { .. } => self.everywhere.as_ref().is_some_and(|all| all.typing),
            Screen::Find { typing, .. } | Screen::WebPage { typing, .. } => typing,
            Screen::Key | Screen::Server | Screen::SleepWords { .. } => true,
            Screen::Password => self.wifi.doing().is_none(),
            Screen::Terminal => self.terminal.typing,
            _ => false,
        }
    }

    /// The picture follows a finger, or a page is on its way.
    pub fn held(&self) -> bool {
        let pinching = self.pinch.as_ref().is_some_and(|pinch| !pinch.over);
        pinching
            || self.home.pulling()
            || self.catching_up()
            || self.press.as_ref().is_some_and(|press| press.held || press.grip.is_some())
    }

    /// The picture follows a finger or a keyboard, so it should be shown quickly.
    pub fn moving(&self) -> bool {
        self.typing() || self.held() || self.press.as_ref().is_some_and(|press| press.bar.is_some())
    }

    /// The screen is about to be put away. Everything is on the disk afterwards.
    pub fn sleep(&mut self) {
        let kept = self.let_go();
        self.report(kept);
        self.home.give_up();
        self.pinch = None;
        if self.asks_power() {
            self.message = None;
            self.draw();
        }
        self.describe();
        let saved = self.save().and(self.save_home());
        self.report(saved);
        self.terminal.end();
        // A computer may be about to take the drive.
        self.leaving.extend(self.everywhere.as_mut().and_then(Everywhere::stop));
        self.leaving.extend(self.updates.stop());
        self.import.stop();
        self.receive.end();
        if let Some(tailscale) = &self.setup.tailscale {
            tailscale.stop();
        }
    }

    /// The screen is back.
    pub fn wake(&mut self) {
        if let Some(open) = &mut self.open {
            open.chosen = None;
        }
        self.status.time = self.store.clock().unwrap_or_default();
        self.clock.doubt();
        if matches!(self.screen, Screen::Receive) {
            self.receive.start();
        }
        // It may have slept past midnight.
        self.set_today();
        self.rest.turn = self.rest.turn.wrapping_add(1) % (1 << 20);
        let kept = self.store.set("sleep-turn", self.rest.turn as i64);
        self.report(kept.map_err(Error::from));
        self.draw();
    }

    /// Where the two handles of a highlight can be held, while they are shown.
    pub fn handles(&self) -> Option<[(i32, i32); 2]> {
        let (first, last) = handles(self.open.as_ref()?)?.ends?;
        Some([screens::leaf_middle(first, false), screens::leaf_middle(last, true)])
    }

    /// The name of the screen, for the log.
    pub fn doing(&self) -> &'static str {
        match self.screen {
            Screen::Home => "home",
            Screen::Arrange => "arrange",
            Screen::Library { .. } => "library",
            Screen::Import => "import",
            Screen::Receive => "receive",
            Screen::Folders { .. } => "folders",
            Screen::Folder { .. } => "folder",
            Screen::Shop { .. } => "shop",
            Screen::WebPage { .. } => "web-page",
            Screen::Notes { .. } => "notes",
            Screen::Results { .. } => "results",
            Screen::Settings => "settings",
            Screen::SleepScreens => "sleep-screens",
            Screen::SleepWords { .. } => "sleep-words",
            Screen::Tools => "tools",
            Screen::Storage => "storage",
            Screen::Terminal => "terminal",
            Screen::Tailscale => "tailscale",
            Screen::Key => "key",
            Screen::Server => "server",
            Screen::Wifi { .. } => "wifi",
            Screen::Password => "password",
            Screen::Articles { .. } => "articles",
            Screen::Reader { menu: false } => "page",
            Screen::Reader { menu: true } => "controls",
            Screen::Contents { .. } => "contents",
            Screen::Find { .. } => "find",
        }
    }

    /// A finger is on the screen, and it is not known yet what it is there for.
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Whether this screen is a list that can have several pages.
    fn is_list(&self) -> bool {
        match self.screen {
            Screen::Library { .. }
            | Screen::Folders { .. }
            | Screen::Folder { .. }
            | Screen::Shop { .. }
            | Screen::Articles { .. }
            | Screen::Notes { .. }
            | Screen::Results { .. }
            | Screen::Wifi { .. }
            | Screen::Contents { .. }
            | Screen::Find { .. } => true,
            Screen::Arrange => self.home.adding(),
            Screen::Terminal => !self.terminal.typing,
            _ => false,
        }
    }

    /// Turns a list when a finger goes up or down over it, or across, without waiting
    /// until it leaves. None if this is not what the finger does.
    fn scroll(&mut self, now: Instant) -> Option<bool> {
        let press = self.press.as_ref()?;
        let (across, down) = (press.at.0 - press.from.0, press.at.1 - press.from.1);
        let typing = matches!(press.action, Some(Action::Key(_) | Action::Erase));
        // From the top edge down comes the panel, and up again it goes.
        let panel = self.panel || (press.from.1 < TOP && down > across.abs());
        if across.abs().max(down.abs()) < SCROLL || !self.is_list() || self.message.is_some() || typing || panel {
            return None;
        }
        let forward = if across.abs() > down.abs() { across < 0 } else { down < 0 };
        // Whatever comes next, it was no tap on what is under the finger.
        self.press = None;
        let action = match self.popup {
            Popup::Away if forward => Action::NextPage,
            Popup::Away => Action::PageBack,
            Popup::Book(page) if forward => Action::Popup(Popup::Book(page + 1)),
            Popup::Book(page) => Action::Popup(Popup::Book(page.checked_sub(1)?)),
            _ => return Some(false),
        };
        // The list says which way it goes on.
        if !self.touch.iter().any(|&(_, other)| other == action) {
            return Some(false);
        }
        let done = self.act(action, 0, now);
        self.report(done);
        Some(self.draw())
    }

    /// Takes a touch; true if the picture changed.
    pub fn touch(&mut self, touch: Touch, now: Instant) -> bool {
        self.touched = now;
        match touch {
            Touch::Down { x, y } => {
                let action = touched(&self.touch, x, y);
                let grip = self.grip(x, y);
                let slides = |action: &Action| {
                    matches!(action, Action::LightAt | Action::TextSize | Action::LineSpace | Action::Margins)
                };
                let bar = self.touch.iter().rev().find(|(area, _)| area.contains(x, y));
                let bar = bar.filter(|(_, action)| slides(action)).map(|&(area, _)| area);
                if matches!(self.screen, Screen::Arrange) && self.message.is_none() {
                    self.home.grab(x, y);
                }
                self.press = Some(Press { from: (x, y), at: (x, y), since: now, action, held: false, grip, bar });
                self.slide()
            }
            Touch::Move { x, y } => {
                let Some(press) = &mut self.press else { return false };
                press.at = (x, y);
                if press.bar.is_some() {
                    return self.slide();
                }
                if let Some(changed) = self.scroll(now) {
                    return changed;
                }
                let Some(press) = &self.press else { return false };
                if matches!(self.screen, Screen::Arrange) {
                    return self.home.pull((x, y), &mut self.canvas);
                }
                (if press.grip.is_some() { self.pull() } else { press.held && self.choose() }) && self.draw()
            }
            Touch::Up { x, y } => {
                if self.press.as_ref().is_some_and(|press| press.grip.is_some()) {
                    let kept = self.let_go();
                    self.report(kept);
                    return self.draw();
                }
                let Some(press) = &mut self.press else { return false };
                press.at = (x, y);
                if press.bar.is_some() {
                    self.slide();
                    self.press = None;
                    let done = self.lay_out(now);
                    self.report(done);
                    return self.draw();
                }
                // A quick one can be over before it was seen to move.
                if let Some(changed) = self.scroll(now) {
                    return changed;
                }
                let Some(press) = self.press.take() else { return false };
                if self.home.let_go() {
                    // Something else may have been said while it was dragged.
                    let said = self.home.said.take().map(|text| Message::Say(text.into()));
                    self.message = self.message.take().or(said);
                    return self.draw();
                }
                let across = press.at.0 - press.from.0;
                let down = press.at.1 - press.from.1;
                let steep = down.abs() > SWIPE && down.abs() > across.abs();
                if steep && self.message.is_none() && !press.held && !matches!(self.screen, Screen::Arrange) {
                    // From the top edge down, and up again.
                    if down > 0 && press.from.1 < TOP && !self.panel || down < 0 && self.panel {
                        let done = self.act(Action::Panel(down > 0), x, now);
                        self.report(done);
                        return self.draw();
                    }
                }
                let on_home = matches!(self.screen, Screen::Home) && self.message.is_none() && !self.panel;
                if on_home && across.abs().max(down.abs()) > SWIPE {
                    // To the next page of the widget, whichever way it is pushed.
                    let forward = if across.abs() > down.abs() { across < 0 } else { down < 0 };
                    self.only = self.home.at(press.from.0, press.from.1).filter(|&part| self.home.flip(part, forward));
                    return self.only.is_some() && self.draw();
                }
                let on_page = matches!(
                    press.action,
                    Some(Action::NextPage | Action::PageBack | Action::Menu | Action::Link(_) | Action::LinkBack)
                ) && matches!(self.screen, Screen::Reader { menu: false });
                let done = if press.held {
                    self.finish_highlight()
                } else if on_page && self.move_view((across, down), now) {
                    Ok(())
                } else if on_page && across.abs() > SWIPE {
                    self.act(if across < 0 { Action::NextPage } else { Action::PageBack }, x, now)
                } else if press.action == Some(Action::Seek) || touched(&self.touch, x, y) == press.action {
                    press.action.map_or(Ok(()), |action| self.act(action, x, now))
                } else {
                    Ok(())
                };
                self.report(done);
                self.draw()
            }
            Touch::Pinch { apart, x, y } => self.pinch(apart, (x, y)) && self.draw(),
            Touch::PinchEnd => {
                let done = self.pinch_end(now);
                self.report(done);
                self.draw()
            }
        }
    }

    /// Moves a bar to the finger on it; true if the picture changed. The light changes
    /// at once, and the pages when the finger is gone.
    fn slide(&mut self) -> bool {
        let Some(Press { at, action, bar: Some(bar), .. }) = &self.press else { return false };
        let part = settings::along(*bar, at.0);
        let before = (self.status.light, self.look);
        let step = 1 + (part * (self.look.steps - 1) as f32).round() as u32;
        match action {
            Some(Action::LightAt) => self.status.light = self.status.light.map(|light| light.with_part(part)),
            Some(Action::TextSize) => self.look.text = step,
            Some(Action::LineSpace) => self.look.line = step,
            Some(Action::Margins) => self.look.margin = step,
            _ => {}
        }
        (self.status.light, self.look) != before && self.draw()
    }

    /// The text settings in use.
    pub fn look(&self) -> Look {
        self.look
    }

    // Two fingers

    /// Two fingers are on the screen; true if the picture should change.
    fn pinch(&mut self, apart: i32, at: (i32, i32)) -> bool {
        let first = self.pinch.as_ref().is_none_or(|pinch| pinch.over);
        if first {
            // What the first finger had begun is not meant.
            let kept = self.let_go();
            self.report(kept);
            self.press = None;
            let dropped = self.home.give_up();
            let chosen = self.open.as_mut().and_then(|open| open.chosen.take()).is_some();
            self.pinch = Some(Pinch { from: apart, apart, at, over: false });
            return dropped || chosen || self.pinching().is_some();
        }
        let before = self.pinching();
        if let Some(pinch) = &mut self.pinch {
            pinch.apart = apart;
        }
        self.pinching() != before
    }

    /// What two fingers on a page have come to.
    fn pinching(&self) -> Option<screens::Pinching> {
        let (pinch, open) = (self.pinch.as_ref()?, self.open.as_ref()?);
        if !matches!(self.screen, Screen::Reader { .. }) || self.message.is_some() || self.panel {
            return None;
        }
        if pinch.over {
            // The settings have changed already.
            return Some(if open.reader.fixed() {
                screens::Pinching::Zoom(open.reader.view().percent)
            } else {
                screens::Pinching::Text(self.look.text, self.look.steps)
            });
        }
        Some(if open.reader.fixed() {
            let percent = (open.reader.view().percent as f32 * pinch.ratio()).clamp(100.0, LARGEST);
            screens::Pinching::Zoom((percent / 10.0).round() as u32 * 10)
        } else {
            let steps = (pinch.ratio().ln() / SPREAD.ln()).round() as i32;
            let step = (self.look.text as i32 + steps).clamp(1, self.look.steps as i32);
            screens::Pinching::Text(step as u32, self.look.steps)
        })
    }

    /// One of two fingers has left: does what they came to.
    fn pinch_end(&mut self, now: Instant) -> Result<(), Error> {
        let asked = self.pinching();
        let Some(pinch) = self.pinch.take() else { return Ok(()) };
        match asked {
            Some(screens::Pinching::Text(step, _)) if step != self.look.text => {
                self.look.text = step;
                self.lay_out(now)?;
                if let Some(open) = &mut self.open {
                    // No other step will follow, so there is nothing to wait for.
                    open.restyled = open.restyled.and_then(|_| now.checked_sub(STEPS)).or(open.restyled);
                    self.pinch = Some(Pinch { over: true, ..pinch });
                    open.reader.wait(PATIENCE);
                }
                self.catch_up(now);
            }
            Some(screens::Pinching::Zoom(percent)) => {
                let Some(open) = &self.open else { return Ok(()) };
                let old = open.reader.view();
                if percent != old.percent {
                    // What was between the fingers stays there.
                    let grown = percent as f32 / old.percent as f32;
                    let keep = |from: i32, at: i32| ((from + at) as f32 * grown) as i32 - at;
                    let view = Part { percent, x: keep(old.x, pinch.at.0), y: keep(old.y, pinch.at.1) };
                    open.reader.look(on_the_page(view));
                    self.pinch = Some(Pinch { over: true, ..pinch });
                    self.follow(now);
                }
            }
            Some(screens::Pinching::Text(..)) => {}
            None if matches!(self.screen, Screen::Home) && self.message.is_none() && pinch.ratio() < 0.75 => {
                self.act(Action::Arrange(Arrange::Start), 0, now)?;
            }
            None => {}
        }
        Ok(())
    }

    /// Pushes an enlarged page about; false if it is not, or cannot go further.
    fn move_view(&mut self, (across, down): (i32, i32), now: Instant) -> bool {
        let Some(open) = &self.open else { return false };
        let old = open.reader.view();
        if old.percent == 100 || across.abs().max(down.abs()) < 40 {
            return false;
        }
        let view = on_the_page(Part { x: old.x - across, y: old.y - down, ..old });
        if view == old {
            return false;
        }
        open.reader.look(view);
        self.follow(now);
        true
    }

    /// Does whatever is due while nothing is touched. Call it after showing each
    /// picture and at least every tenth of a second. True if the picture changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = self.save_all(now);
        if self.press.is_none() {
            // Something may have come between a finger and its bar.
            let done = self.lay_out(now);
            self.report(done);
        }
        if matches!(self.message, Some(Message::Power(asked)) if now.duration_since(asked) > CHOOSING) {
            self.message = None;
            changed = true;
        }
        if let Some(how) = self.alone.look() {
            self.message = Some(match how {
                Changed::On => Message::Started,
                Changed::Say(said) => Message::Say(said),
            });
            changed = true;
        }
        // On its own screen the picture is awaited.
        let shown = matches!(self.screen, Screen::SleepScreens);
        if shown || now >= self.rest_after {
            let book = self.last_book();
            changed |= self.rest.prepare(book.as_deref()) && shown;
        }
        while let Ok(seen) = self.seen.try_recv() {
            let added = self.add(seen);
            self.report(added);
            changed |= matches!(self.screen, Screen::Home | Screen::Library { .. });
        }
        if let Some(press) = &mut self.press
            && !press.held
            && press.grip.is_none()
            && now.duration_since(press.since) >= HOLD
            && (press.at.0 - press.from.0).abs().max((press.at.1 - press.from.1).abs()) < 30
            && matches!(self.screen, Screen::Reader { menu: false })
            && self.message.is_none()
            && !self.panel
            && self.open.as_ref().is_some_and(|open| open.adjusting.is_none() && open.moved.is_none())
        {
            press.held = true;
            changed |= self.choose();
        }
        if let Some(press) = &self.press
            && matches!(self.screen, Screen::Home)
            && self.message.is_none()
            && !self.panel
            // A slow tap on the bar is still a tap.
            && press.from.1 < BAR
            && now.duration_since(press.since) >= HOLD
            && (press.at.0 - press.from.0).abs().max((press.at.1 - press.from.1).abs()) < 30
        {
            // Letting go must not open what is under the finger, but it can go
            // on to drag it.
            let (x, y) = press.at;
            let done = self.act(Action::Arrange(Arrange::Start), 0, now);
            self.report(done);
            if let Some(widget) = self.home.at(x, y) {
                self.home.act(Arrange::Choose(widget));
            }
            self.home.grab(x, y);
            if let Some(press) = &mut self.press {
                (press.action, press.from) = (None, press.at);
            }
            changed = true;
        }
        if let Some(press) = &self.press
            && let Some(doomed) = self.held_book(press, now)
        {
            // Letting go must not open it.
            self.press = None;
            self.message = Some(Message::Delete(vec![doomed]));
            changed = true;
        }
        changed |= self.look_at_import(now);
        changed |= self.look_at_receive(now);
        changed |= self.look_at_opening(now);
        changed |= self.catch_up(now);
        changed |= self.look_at_numbers();
        changed |= self.look_at_search();
        changed |= self.look_at_results(now);
        if matches!(self.screen, Screen::Terminal) {
            changed |= self.terminal.look(now);
        } else {
            // Nothing runs on when nobody looks.
            self.terminal.end();
        }
        let news = self.articles.look(&self.store);
        changed |= self.hear(news, now);
        changed |= self.look_at_tailscale();
        changed |= self.look_at_wifi(now);
        changed |= self.look_at_clock(now);
        changed |= self.look_at_updates();
        changed |= self.storage.look() && matches!(self.screen, Screen::Tools | Screen::Storage);
        if now.duration_since(self.status_read) > Duration::from_secs(10) {
            self.status_read = now;
            let time = self.store.clock().unwrap_or_default();
            changed |= self.shows_time() && time != self.status.time;
            self.status.time = time;
            changed |= self.set_today() && matches!(self.screen, Screen::Home);
        }
        // While a widget is dragged, the picture with its dotted lines stays.
        // Everything is drawn again as soon as the finger leaves.
        changed && !self.home.pulling() && self.draw()
    }

    /// Writes whatever has changed; true if the picture should say that it could
    /// not. That is said once, and tried again now and then.
    fn save_all(&mut self, now: Instant) -> bool {
        if self.unsaved.is_some_and(|tried| now.duration_since(tried) < AGAIN) {
            return false;
        }
        match self.save().and(self.save_home()) {
            Ok(()) => self.unsaved = None,
            Err(error) => {
                let first = self.unsaved.replace(now).is_none();
                if first {
                    self.report(Err(error));
                }
                return first;
            }
        }
        false
    }

    fn save_home(&mut self) -> Result<(), Error> {
        Ok(self.home.save()?)
    }

    fn shows_time(&self) -> bool {
        self.panel || matches!(self.screen, Screen::Home | Screen::Settings)
    }

    /// Has the clock set over Wi-Fi, and goes by the machine's time zone unless the
    /// reader has chosen another one. True if the picture should change.
    fn look_at_clock(&mut self, now: Instant) -> bool {
        if !self.clock.look(self.wifi.state.network.is_some(), now) {
            return false;
        }
        if self.own_zone.is_none() {
            self.store.set_zone(self.clock.zone);
        }
        let time = self.store.clock().unwrap_or_default();
        let new = time != self.status.time;
        self.status.time = time;
        let day = self.set_today() && matches!(self.screen, Screen::Home);
        new && self.shows_time() || day
    }

    /// Takes in what became of the look or the new version the reader asked for. True if
    /// the picture should change.
    fn look_at_updates(&mut self) -> bool {
        let changed = self.updates.look();
        // Whoever went on to read meanwhile starts it later, with the button there.
        let there = matches!((&self.screen, self.group), (Screen::Settings, Some(settings::Group::Updates)));
        if self.updates.is_awaited() && there {
            self.wish = Some(Wish::Update);
        }
        let on_home = matches!(self.screen, Screen::Home) && self.message.is_none() && !self.panel;
        if on_home && self.press.is_none() && self.news_waits {
            self.news_waits = false;
            self.message = Some(Message::News);
            return true;
        }
        changed && matches!((&self.screen, self.group), (Screen::Settings, None | Some(settings::Group::Updates)))
    }

    /// Free bytes on the drive.
    fn left(&self) -> Option<u64> {
        (self.setup.disk)(&self.setup.drive).map(|(free, _)| free)
    }

    /// True if it is another day than before.
    fn set_today(&mut self) -> bool {
        let today = self.store.today().ok().and_then(|day| count_day(&day)).unwrap_or(self.today);
        std::mem::replace(&mut self.today, today) != today
    }

    fn report(&mut self, result: Result<(), Error>) {
        if let Err(error) = result {
            eprintln!("vid: {error}");
            self.message = Some(Message::Say(format!("Something went wrong: {error}")));
        }
    }

    fn act(&mut self, action: Action, x: i32, now: Instant) -> Result<(), Error> {
        self.answer(action, x, now)?;
        let tab = match self.screen {
            Screen::Library { .. } => Tab::Books,
            Screen::Articles { .. } => Tab::Articles,
            Screen::Notes { .. } => Tab::Notes,
            _ => self.tab,
        };
        if tab != self.tab {
            self.tab = tab;
            self.store.set("library-tab", tab as i64)?;
        }
        Ok(())
    }

    fn answer(&mut self, action: Action, x: i32, now: Instant) -> Result<(), Error> {
        // The bar leads to the part of the Library that was shown last.
        let action = match (action, self.tab) {
            (Action::Library, Tab::Books) => Action::Books,
            (Action::Library, Tab::Articles) => Action::Articles,
            (Action::Library, Tab::Notes) => Action::Notes,
            _ => action,
        };
        let next = match self.message.take() {
            None => None,
            // Only its own answers count while something is said.
            Some(Message::End(end)) if matches!(action, Action::NextArticle | Action::Articles) => end.next,
            Some(Message::Say(_)) if action == Action::Wifi => None,
            Some(Message::Network(..)) if matches!(action, Action::Join | Action::ForgetNetwork) => None,
            Some(Message::Power(_)) if matches!(action, Action::Sleep | Action::Restart | Action::TurnOff) => None,
            Some(Message::Alone) if action == Action::TurnAlone => None,
            Some(Message::Started) if action == Action::Restart => None,
            Some(Message::Outside(address)) if action == Action::GetLink => {
                self.import.about(true);
                self.address = address;
                return self.answer(Action::GetPage, x, now);
            }
            Some(Message::Opening(_)) => {
                self.stop_opening();
                return Ok(());
            }
            Some(Message::Delete(doomed)) if action == Action::Delete => return self.delete(&doomed),
            Some(Message::News) => return Ok(self.store.set_text(NEWS_READ, &self.updates.here.to_string())?),
            Some(_) => return Ok(()),
        };
        if action != Action::SignOut {
            self.tail.sure = false;
        }
        let arranges = |action| {
            use Action::{Format, NotesOf, Sort, SortNotes, Stage};
            matches!(action, Sort(_) | Stage(_) | Format(_) | SortNotes(_) | NotesOf(_))
        };
        if !arranges(action) {
            // Another change of these may follow.
            self.popup = Popup::Away;
        }
        if !matches!(action, Action::TurnWifi(_) | Action::Switch | Action::Dark(_)) {
            self.panel = false;
        }
        if matches!(self.screen, Screen::Home)
            && let Some(articles) = add::brings_articles(action)
        {
            self.import.about(articles);
            self.import.from_home = true;
        }
        match action {
            Action::Panel(shown) => {
                self.panel = shown;
                self.wifi.look_again(now, LATELY);
            }
            Action::Wifi => {
                if !matches!(self.screen, Screen::Wifi { .. } | Screen::Password) {
                    self.before = Some(std::mem::replace(&mut self.screen, Screen::Home));
                }
                self.wifi.leave();
                self.wifi.look_again(now, LATELY);
                self.wifi.search();
                self.screen = Screen::Wifi { page: 0 };
            }
            Action::Back => {
                self.wifi.leave();
                self.screen = self.before.take().unwrap_or(Screen::Settings);
            }
            Action::TurnWifi(on) => self.wifi.turn(on),
            Action::FindNetworks => self.wifi.search(),
            Action::Network(i) => self.choose_network(i),
            Action::AboutNetwork(i) => {
                self.wifi.chosen = self.wifi.shown().get(i).map(|&network| network.clone());
                self.message = self.wifi.chosen.as_ref().map(|network| {
                    Message::Network(network.name.clone(), self.wifi.state.network.as_ref() == Some(&network.name))
                });
            }
            Action::Join => self.wifi.join(matches!(self.screen, Screen::Password)),
            Action::ForgetNetwork => self.wifi.forget(),
            Action::Keys(new) => match &mut self.screen {
                Screen::SleepWords { keys, .. } => *keys = new,
                Screen::Terminal => self.terminal.keys = new,
                _ => self.wifi.password.keys = new,
            },
            Action::Key(_) | Action::Erase if matches!(self.screen, Screen::SleepWords { .. }) => {
                if let Screen::SleepWords { words, .. } = &mut self.screen {
                    match action {
                        Action::Key(letter) if words.chars().count() < rest::MOST_WORDS => words.push(letter),
                        Action::Erase => drop(words.pop()),
                        _ => {}
                    }
                }
            }
            Action::Key(_) | Action::Erase if matches!(self.screen, Screen::Terminal) => match action {
                Action::Key(letter) => self.terminal.put(letter),
                _ => drop(self.terminal.line.pop()),
            },
            Action::Update => {
                let battery = if self.status.charging { 100 } else { self.status.battery };
                let hinders = Updates::hinders(battery, self.left());
                if let Some(why) = hinders.filter(|_| matches!(self.updates.state, UpdateState::Found(_))) {
                    self.message = Some(Message::Say(why.into()));
                } else {
                    self.updates.ask();
                }
            }
            Action::Alone => self.message = Some(Message::Alone),
            Action::TurnAlone => {
                self.alone.turn_on();
                self.message = Some(Message::Say("One moment\u{2026}".into()));
            }
            Action::Dark(dark) => {
                self.canvas.dark = dark;
                self.store.set("dark", i64::from(dark))?;
            }
            Action::Power => self.message = Some(Message::Power(now)),
            Action::Sleep => self.wish = Some(Wish::Sleep),
            Action::Restart => self.wish = Some(Wish::Restart),
            Action::TurnOff => self.wish = Some(Wish::TurnOff),
            Action::Zone(by) => {
                let (here, usual) = (self.store.zone()?, self.clock.zone);
                let zones = ZONES.iter().copied().chain([usual]);
                let next = if by > 0 {
                    zones.filter(|&zone| zone > here).min()
                } else {
                    zones.filter(|&zone| zone < here).max()
                };
                if let Some(zone) = next {
                    // Back at the one of the machine, it is left to the machine again.
                    self.own_zone = (zone != usual).then_some(zone);
                    self.store.set("zone-own", self.own_zone.map_or(AUTOMATIC, i64::from))?;
                    self.store.set_zone(zone);
                    self.status.time = self.store.clock()?;
                    self.set_today();
                }
            }
            Action::SleepScreens => {
                self.rest.look();
                self.show_sleep_screens();
            }
            Action::SleepScreen(kind) => {
                self.rest.kind = kind;
                self.store.set("sleep-screen", kind as i64)?;
                self.show_sleep_screens();
            }
            Action::SleepPicture(by) => {
                self.rest.choose(by);
                self.store.set_text("sleep-picture", &self.rest.fixed)?;
                self.show_sleep_screens();
            }
            Action::EveryPicture => {
                self.rest.fixed.clear();
                self.store.set_text("sleep-picture", "")?;
                self.show_sleep_screens();
            }
            Action::TypeWords => {
                self.screen = Screen::SleepWords { words: self.rest.words.clone(), keys: Keys::default() };
            }
            Action::SaveWords => {
                if let Screen::SleepWords { words, .. } = &self.screen {
                    let words = words.trim();
                    self.rest.words = if words.is_empty() { rest::FIRST_WORDS.into() } else { words.to_owned() };
                    self.store.set_text("sleep-words", &self.rest.words)?;
                }
                self.show_sleep_screens();
            }
            Action::Key(_) | Action::Erase if matches!(self.screen, Screen::Password) => {
                self.wifi.said.clear();
                match action {
                    Action::Key(letter) => self.wifi.put(letter),
                    _ => drop(self.wifi.password.text.pop()),
                }
            }
            Action::Open(book) => self.open_book(false, book, None, now)?,
            Action::Note(note) => self.open_note(note, now)?,
            Action::Home => {
                self.forget_results();
                self.describe();
                self.screen = Screen::Home;
            }
            Action::Library | Action::Books => self.screen = Screen::Library { page: 0 },
            Action::Popup(popup) => self.popup = popup,
            Action::Sort(_) | Action::Grid(_) | Action::Stage(_) | Action::Format(_) | Action::Unfilter => {
                let articles = matches!(self.screen, Screen::Articles { .. });
                let (name, shelf) = if articles {
                    ("library-articles", &mut self.arranged_articles)
                } else {
                    ("library", &mut self.arranged)
                };
                match action {
                    Action::Sort(sort) => shelf.sort = sort,
                    Action::Grid(grid) => shelf.grid = grid,
                    Action::Stage(only) => shelf.stage = only,
                    Action::Format(only) => shelf.format = only,
                    Action::Unfilter => *shelf = shelf.whole(),
                    _ => {}
                }
                self.store.set(name, shelf.number())?;
                if let Screen::Library { page, .. } | Screen::Articles { page, .. } = &mut self.screen {
                    *page = 0;
                }
            }
            Action::SortNotes(_) | Action::NotesOf(_) => {
                match action {
                    Action::SortNotes(sort) => self.arranged_notes.sort = sort,
                    Action::NotesOf(book) => self.arranged_notes.book = book,
                    _ => {}
                }
                self.store.set("library-notes", self.arranged_notes.sort as i64)?;
                if let Screen::Notes { page, .. } = &mut self.screen {
                    *page = 0;
                }
            }
            Action::Import => {
                self.import.from_home = false;
                self.import.about(false);
                self.screen = Screen::Import;
            }
            Action::ImportArticles => {
                self.import.from_home = false;
                self.import.about(true);
                self.articles.ask(now);
                self.screen = Screen::Import;
            }
            Action::Receive => {
                self.receive.start();
                self.receive_tried = now;
                self.screen = Screen::Receive;
            }
            Action::Take(yes) => self.receive.answer(yes),
            Action::StopReceiving => self.receive.stop(),
            Action::Arrived(i) => {
                if let Some((file, _, article)) = self.receive.here.get(i).cloned()
                    && let Some(at) = on_shelf(if article { &self.articles.saved } else { &self.shelf }, &file)
                {
                    self.open_book(article, at, None, now)?;
                }
            }
            Action::GetAll => self.articles.get_all(),
            Action::TypePage => {
                self.odd = "";
                self.screen = Screen::WebPage { typing: true, capitals: false };
            }
            Action::GetPage => match pages::address(&self.address) {
                Some(address) => {
                    self.import.fetch_page(&address);
                    self.address = address;
                    self.screen = Screen::WebPage { typing: false, capitals: false };
                }
                None => self.odd = "This is not an address. It should look like example.com/story.",
            },
            Action::Folders => {
                self.import.look_around();
                self.import.wait_for_folders(PATIENCE);
                self.screen = Screen::Folders { page: 0 };
            }
            Action::Folder(at) => {
                if let Some(folder) = self.import.folders.as_ref().and_then(|folders| folders.get(at)) {
                    self.screen = Screen::Folder { name: folder.name.clone(), page: 0 };
                }
            }
            Action::File(_) | Action::AllFiles => self.add_files(action, now)?,
            Action::Shop(source) => {
                // Asked again if it did not work.
                let words = match &self.screen {
                    Screen::Shop { search: Some((search, _)), .. } => search.text.clone(),
                    _ => String::new(),
                };
                self.import.visit(source, &words);
                if !matches!(self.screen, Screen::Shop { .. }) {
                    self.screen = Screen::Shop { page: 0, search: None };
                }
            }
            Action::Offer(at) => {
                let file = self.import.shop.as_ref().and_then(|shop| shop.offers.get(at)).map(|offer| &offer.file);
                match file.map(|file| self.import.state(file, |file| self.here(file))) {
                    Some(State::Here(at)) => self.open_book(self.import.articles, at, None, now)?,
                    Some(State::Away) => self.import.fetch(at),
                    _ => {}
                }
            }
            Action::Notes => self.screen = Screen::Notes { page: 0 },
            Action::Result(at) => self.open_result(at, now)?,
            Action::Inside(inside) => {
                self.look_inside = inside;
                self.results = 0;
                if let Some(all) = &mut self.everywhere {
                    all.look_inside(inside);
                    self.screen = Screen::Results { page: 0 };
                }
            }
            Action::Results => {
                self.describe();
                self.screen = Screen::Results { page: self.results };
            }
            Action::Settings => {
                self.group = None;
                self.screen = Screen::Settings;
            }
            Action::Group(group) => self.group = Some(group),
            Action::Tools => {
                self.tail.leave();
                self.storage.start(None, false);
                self.screen = Screen::Tools;
            }
            Action::Storage => {
                self.storage.start(Some(self.known()), false);
                self.storage.wait(PATIENCE);
                self.screen = Screen::Storage;
            }
            Action::Terminal | Action::Run if !self.setup.commands => {}
            Action::Terminal => {
                self.terminal.show_all(false);
                self.screen = Screen::Terminal;
            }
            Action::Run => {
                self.terminal.run(now);
                self.terminal.wait(PATIENCE, now);
            }
            Action::StopCommand => {
                self.terminal.stop(now);
                self.terminal.wait(PATIENCE, now);
            }
            Action::Again => self.terminal.again(),
            Action::ClearOutput => self.terminal.clear(),
            Action::AllOutput(all) => self.terminal.show_all(all),
            Action::ClearSpare => {
                self.storage.start(Some(self.known()), true);
                self.storage.wait(PATIENCE);
            }
            Action::DeleteListed(i) => {
                self.message = self.largest().get(i).map(|found| {
                    let shelf = if found.0 { &self.articles.saved } else { &self.shelf };
                    Message::Delete(vec![Doomed { article: found.0, id: shelf[found.1].id }])
                });
            }
            Action::DeleteFinished => {
                let finished = self.finished().into_iter();
                let doomed = finished.map(|at| Doomed { article: true, id: self.articles.saved[at].id });
                self.message = Some(Message::Delete(doomed.collect()));
            }
            // Only an answer to that question.
            Action::Delete => {}
            Action::Arrange(tap) => {
                self.home.act(tap);
                self.message = self.home.said.take().map(|text| Message::Say(text.into()));
                self.screen = if self.home.arranging() { Screen::Arrange } else { Screen::Home };
            }
            Action::NextArticle => {
                // If it has to be fetched first, its cover says so.
                self.describe();
                self.screen = Screen::Articles { page: 0 };
                let row = next.and_then(|(file, _)| {
                    self.articles.shown().iter().position(|article| article.file.as_ref() == Some(&file))
                });
                if let Some(row) = row {
                    self.open_article(row, now)?;
                }
            }
            Action::Tailscale => {
                if matches!(self.screen, Screen::Server) {
                    self.tail.said.clear();
                }
                self.screen = Screen::Tailscale;
            }
            Action::Switch => self.switch_tailscale()?,
            Action::TypeServer => {
                self.tail.said.clear();
                self.tail.server = self.articles.address().unwrap_or_default().trim_end_matches(":4780").to_owned();
                self.screen = Screen::Server;
            }
            Action::SaveServer => self.save_server(),
            Action::TypeKey => {
                self.tail.said.clear();
                self.screen = Screen::Key;
            }
            Action::Shift if matches!(self.screen, Screen::WebPage { .. }) => {
                if let Screen::WebPage { capitals, .. } = &mut self.screen {
                    *capitals = !*capitals;
                }
            }
            Action::Shift => self.tail.key.capitals = !self.tail.key.capitals,
            Action::Caret(at) => self.tail.key.go_to(at),
            Action::SignIn => {
                if self.tail.sign_in() {
                    self.screen = Screen::Tailscale;
                }
            }
            Action::SignInFromFile => self.tail.sign_in_from_file(),
            Action::SignOut => self.tail.sign_out(),
            Action::Try => self.try_server(),
            Action::Articles => {
                self.describe();
                self.articles.ask(now);
                self.screen = Screen::Articles { page: 0 };
            }
            Action::Article(row) => {
                if !matches!(self.screen, Screen::Articles { .. }) {
                    // If it has to be fetched first, its cover in the Library says so.
                    self.screen = Screen::Articles { page: 0 };
                }
                self.open_article(row, now)?;
            }
            Action::NextPage | Action::PageBack => self.turn(action == Action::NextPage, now)?,
            Action::Menu => {
                if let Screen::Reader { menu } = &mut self.screen {
                    *menu = !*menu;
                }
            }
            Action::Page => self.screen = Screen::Reader { menu: false },
            Action::Contents => {
                let entry = self.open.as_ref().and_then(|open| open.page.entry);
                self.screen = Screen::Contents { page: entry.unwrap_or(0) / LINES, bookmarks: false };
            }
            Action::Bookmarks => self.screen = Screen::Contents { page: 0, bookmarks: true },
            Action::Bookmark => self.bookmark()?,
            Action::NextChapter => self.go(Goal::Chapter(Turn::Next), now),
            Action::ChapterBack => self.go(Goal::Chapter(Turn::Back), now),
            Action::Link(link) => self.follow_link(link, now),
            // Only an answer to what was asked about a link.
            Action::GetLink => {}
            Action::LinkBack => {
                if let Some(place) = self.open.as_mut().and_then(|open| open.trail.pop()) {
                    self.jump(Goal::Place(place), now);
                } else if self.results_wait() {
                    return self.answer(Action::Results, x, now);
                }
            }
            Action::Seek => self.go(Goal::Part((x - EDGE) as f32 / screens::SEEK_WIDTH as f32), now),
            Action::Line(line) => self.go_to_line(line, now)?,
            Action::Find => self.screen = Screen::Find { page: 0, typing: true },
            Action::Key(_) | Action::Erase if matches!(self.screen, Screen::Key | Screen::Server) => {
                self.tail.said.clear();
                match (action, matches!(self.screen, Screen::Server)) {
                    (Action::Key(letter), false) => self.tail.key.put(letter),
                    (Action::Key(letter), true) => self.tail.put_address(letter),
                    (_, false) => self.tail.key.erase(),
                    (_, true) => drop(self.tail.server.pop()),
                }
            }
            Action::Key(_) | Action::Erase if matches!(self.screen, Screen::WebPage { .. }) => {
                self.odd = "";
                match action {
                    Action::Key(letter) if self.address.len() < MOST_ADDRESS => self.address.push(letter),
                    Action::Erase => drop(self.address.pop()),
                    _ => {}
                }
            }
            Action::Search | Action::Key(_) | Action::Erase | Action::Clear | Action::Leave | Action::Done => {
                self.type_key(action, now)
            }
            // A finger on a bar is followed in `slide`.
            Action::LightAt | Action::TextSize | Action::LineSpace | Action::Margins => {}
            Action::Remove => {
                if let Some(highlight) = self.open.as_mut().and_then(|open| open.adjusting.take()) {
                    self.store.remove_mark(highlight.id)?;
                    self.load_marks()?;
                }
            }
            Action::Keep => {
                if let Some(open) = &mut self.open {
                    open.adjusting = None;
                }
            }
            Action::Close => {}
        }
        Ok(())
    }

    // Deleting

    /// The book or article a finger has been resting on in the Library.
    fn held_book(&self, press: &Press, now: Instant) -> Option<Doomed> {
        let still = (press.at.0 - press.from.0).abs().max((press.at.1 - press.from.1).abs()) < 30;
        if !still || now.duration_since(press.since) < HOLD || self.message.is_some() || self.panel {
            return None;
        }
        match (&self.screen, press.action?) {
            (Screen::Library { .. } | Screen::Results { .. }, Action::Open(at)) => {
                Some(Doomed { article: false, id: self.shelf.get(at)?.id })
            }
            (Screen::Articles { .. } | Screen::Results { .. }, Action::Article(row)) => {
                // One that is only on the server has nothing to delete here.
                let file = self.articles.shown().into_iter().nth(row).filter(|article| article.here)?.file?;
                let at = on_shelf(&self.articles.saved, &file)?;
                Some(Doomed { article: true, id: self.articles.saved[at].id })
            }
            _ => None,
        }
    }

    fn delete(&mut self, doomed: &[Doomed]) -> Result<(), Error> {
        self.describe();
        self.save()?;
        let mut trouble = None;
        for Doomed { article, id } in doomed {
            let shelf = if *article { &self.articles.saved } else { &self.shelf };
            let Some(at) = shelf.iter().position(|book| book.id == *id) else { continue };
            // The open one is always the first.
            if at == 0 && self.open.as_ref().is_some_and(|open| open.article == *article) {
                self.close();
            }
            let title = shelf_title(if *article { &self.articles.saved } else { &self.shelf }, at);
            let gone = if *article {
                self.articles.remove(at)
            } else {
                storage::remove(&self.setup.books, &self.shelf[at].file).map(|()| drop(self.shelf.remove(at)))
            };
            match gone {
                Ok(()) => storage::forget(&self.setup.cache, *id),
                Err(error) => trouble = Some(format!("\u{201c}{title}\u{201d} could not be deleted: {error}.")),
            }
        }
        self.rest_after = Instant::now();
        // The last page of a list may be empty now.
        loop {
            self.draw();
            let empty = !self.touch.iter().any(|(_, action)| matches!(action, Action::Open(_) | Action::Article(_)));
            match &mut self.screen {
                Screen::Library { page, .. } | Screen::Articles { page, .. } if empty && *page > 0 => *page -= 1,
                _ => break,
            }
        }
        self.message = trouble.map(Message::Say);
        if matches!(self.screen, Screen::Storage) {
            self.storage.start(Some(self.known()), false);
            self.storage.wait(PATIENCE);
        }
        Ok(())
    }

    /// Whether something is to be deleted, in words.
    fn asks_to_delete(&self, doomed: &[Doomed]) -> String {
        let find = |one: &Doomed| {
            let shelf = if one.article { &self.articles.saved } else { &self.shelf };
            shelf.iter().find(|book| book.id == one.id)
        };
        let books: Vec<&Reading> = doomed.iter().filter_map(find).collect();
        let bytes = books.iter().filter_map(|book| self.path(book).metadata().ok()).map(|about| about.len()).sum();
        let what = match books[..] {
            [book] => format!("\u{201c}{}\u{201d}", book.card.title),
            _ => format!("{} articles you have finished", books.len()),
        };
        let mut text = format!("Delete {what} from this Kindle? It takes {}.", storage::size(bytes));
        if books.len() > 1 {
            text = text.replace("It takes", "They take");
        }
        if books.iter().any(|book| self.notes.iter().any(|(mark, _)| mark.book == book.id)) {
            text += " Your highlights are kept.";
        }
        if books.iter().any(|book| book.article && self.articles.on_server(&book.file)) {
            text += " Your server still has it.";
        }
        text
    }

    /// Every book and article, for what is kept about them.
    fn known(&self) -> Known {
        self.shelf.iter().chain(&self.articles.saved).map(|book| (book.id, self.path(book))).collect()
    }

    /// Articles that were read to the end, and in which nothing is highlighted.
    fn finished(&self) -> Vec<usize> {
        let marked = |id| self.notes.iter().any(|(mark, _)| mark.book == id);
        let articles = self.articles.saved.iter().enumerate();
        let finished = articles.filter(|(_, it)| it.stage() == screens::Stage::Finished && !marked(it.id));
        finished.map(|(at, _)| at).collect()
    }

    /// The largest books and articles: whether it is an article, its place on the shelf,
    /// and its size.
    fn largest(&self) -> Vec<(bool, usize, u64)> {
        let files = self.storage.sizes.iter().flat_map(|sizes| &sizes.files);
        let found = files.filter_map(|file| {
            let shelf = if file.article { &self.articles.saved } else { &self.shelf };
            Some((file.article, on_shelf(shelf, &file.name)?, file.size))
        });
        found.take(screens::LARGEST).collect()
    }

    fn room(&self) -> screens::Room {
        let sizes = self.storage.sizes.as_ref();
        let mut delete = Vec::new();
        if let Some(sizes) = sizes {
            if sizes.spare > 0 {
                let detail = "Page counts, words for the search, old covers";
                delete.push(("What vid can make again".into(), detail.into(), sizes.spare, Action::ClearSpare));
            }
            let finished = self.finished();
            if !finished.is_empty() {
                let size = |at: &usize| {
                    let name = &self.articles.saved[*at].file;
                    sizes.files.iter().find(|file| file.article && file.name == *name).map_or(0, |file| file.size)
                };
                let count = screens::many(finished.len() as u32, "article");
                let bytes = finished.iter().map(size).sum();
                delete.push(("Finished articles".into(), count, bytes, Action::DeleteFinished));
            }
            for (i, (article, at, bytes)) in self.largest().into_iter().enumerate() {
                let title = shelf_title(if article { &self.articles.saved } else { &self.shelf }, at);
                let detail = if article { "Article" } else { "Book" };
                delete.push((title, detail.into(), bytes, Action::DeleteListed(i)));
            }
        }
        screens::Room {
            drive: self.storage.drive,
            sizes: sizes.map(|sizes| [sizes.books, sizes.articles, sizes.own]),
            delete,
        }
    }

    fn show_sleep_screens(&mut self) {
        let book = self.last_book();
        self.rest.prepare(book.as_deref());
        self.screen = Screen::SleepScreens;
    }

    // Bringing books in

    /// The folder on the screen, and its place among the others.
    fn folder(&self) -> Option<(usize, &Folder)> {
        let Screen::Folder { name, .. } = &self.screen else { return None };
        self.import.folders.as_ref()?.iter().enumerate().find(|(_, folder)| folder.name == *name)
    }

    fn add_files(&mut self, action: Action, now: Instant) -> Result<(), Error> {
        let Some((at, folder)) = self.folder() else { return Ok(()) };
        let state = |found| self.import.state(&self.import.name_for(found), |file: &str| self.here(file));
        let mut away: Vec<usize> = Vec::new();
        for (i, found) in folder.files.iter().enumerate() {
            match state(found) {
                State::Here(at) if action == Action::File(i) => {
                    return self.open_book(self.import.articles, at, None, now);
                }
                State::Away if action == Action::AllFiles || action == Action::File(i) => away.push(i),
                _ => {}
            }
        }
        for file in away {
            self.import.copy(at, file);
        }
        Ok(())
    }

    /// The place of a book on the shelf, or of an article if those are looked for.
    fn here(&self, file: &str) -> Option<usize> {
        on_shelf(if self.import.articles { &self.articles.saved } else { &self.shelf }, file)
    }

    /// Takes in what is new; true if the picture should change.
    fn look_at_import(&mut self, now: Instant) -> bool {
        let news = self.import.look();
        let arrived = news.arrived.is_some();
        let waiting = matches!(self.screen, Screen::WebPage { typing: false, .. });
        if let Some(arrived) = news.arrived {
            // The reader waits for this one.
            let open = waiting && self.message.is_none() && news.page.as_ref() == Some(&self.address);
            let taken = self.take_in(arrived).and_then(|at| match at {
                Some(at) if open => {
                    self.address.clear();
                    self.open_book(true, at, None, now)
                }
                _ => Ok(()),
            });
            self.report(taken);
        }
        if let Screen::WebPage { typing: typing @ false, .. } = &mut self.screen
            && self.import.state(&self.address, |_| None) == State::Away
        {
            // It did not come, so the address may have to be put right.
            *typing = true;
        }
        let there = matches!(
            self.screen,
            Screen::Import
                | Screen::Folders { .. }
                | Screen::Folder { .. }
                | Screen::Shop { .. }
                | Screen::WebPage { .. }
                | Screen::Articles { .. }
                | Screen::Library { .. }
        );
        if there && self.message.is_none() {
            self.message = news.trouble.map(Message::Say);
        }
        news.changed && (there || waiting || arrived && matches!(self.screen, Screen::Home))
    }

    /// Files are awaited, so the Kindle should not go to sleep by itself.
    pub fn receives(&self) -> bool {
        self.receive.is_open()
    }

    /// Where they come to, for a test.
    pub fn receive_port(&self) -> Option<u16> {
        self.receive.port()
    }

    /// Takes in what others have sent; true if the picture should change.
    fn look_at_receive(&mut self, now: Instant) -> bool {
        let here = matches!(self.screen, Screen::Receive);
        if here && !self.receive.is_open() && now.duration_since(self.receive_tried) > Duration::from_secs(3) {
            // Wi-Fi may be there by now.
            self.receive_tried = now;
            self.receive.start();
            return self.receive.is_open();
        }
        let news = self.receive.look(now);
        let arrived = !news.arrived.is_empty();
        for arrived in news.arrived {
            let taken = self.take_in(arrived);
            self.report(taken.map(|_| ()));
        }
        if let Some(said) = news.said {
            self.message.get_or_insert(Message::Say(said));
            return true;
        }
        if here && news.forgotten {
            self.receive.end();
            self.screen = if self.import.from_home { Screen::Home } else { Screen::Import };
            return true;
        }
        // What is on its way comes in while the reader is elsewhere.
        if !here && self.receive.is_open() && !self.receive.is_busy() {
            self.receive.end();
        }
        let shelf = matches!(self.screen, Screen::Home | Screen::Library { .. } | Screen::Articles { .. });
        news.changed && here || arrived && shelf
    }

    /// Puts something new on its shelf, and tells the place of an article there.
    fn take_in(&mut self, arrived: Arrived) -> Result<Option<usize>, Error> {
        let file = arrived.file;
        if arrived.article {
            return self.articles.add(file, &arrived.title, &arrived.site, &self.store).map(Some);
        }
        let path = self.setup.books.join(&file);
        let Some(stamp) = stamp(&path) else { return Ok(None) };
        let id = self.store.put_book(&file, "", &file_title(&path), "")?;
        if on_shelf(&self.shelf, &file).is_none() {
            // It may have been read before, and then removed from the drive.
            let book = self.store.books()?.into_iter().find(|book| book.id == id).ok_or("it was not saved")?;
            let after = self.shelf.iter().rposition(|book| book.part.is_some()).map_or(0, |last| last + 1);
            self.shelf.insert(after, reading(book));
        }
        see_all(&self.setup, vec![(id, file, stamp)], &self.see)?;
        Ok(None)
    }

    // Tailscale

    /// Finds out whether the way to the server is open.
    fn try_server(&mut self) {
        let line = self.articles.line();
        self.tail.start(Job::Try, move |tailscale| {
            let Some(line) = line else {
                return tailscale.with(|| Ok("Tailscale works. Now give the address of your server above.".into()));
            };
            let count = read_list(&line.ask(|hub| hub.list())?)?.len();
            Ok(format!("Your server answers. It has {count} {}.", if count == 1 { "article" } else { "articles" }))
        });
    }

    /// On, and tried at once, or off.
    fn switch_tailscale(&mut self) -> Result<(), Error> {
        let Some(tailscale) = &self.setup.tailscale else { return Ok(()) };
        let on = !tailscale.is_on();
        tailscale.switch(on);
        self.store.set("tailscale", on.into())?;
        self.tail.said.clear();
        if on {
            self.articles.forget_when_asked();
            self.try_server();
        }
        Ok(())
    }

    /// Keeps the address that was typed, if it is one.
    fn save_server(&mut self) {
        let old = std::fs::read_to_string(&self.setup.hub).unwrap_or_default();
        let kept = Hub::rewrite(&old, &self.tail.server);
        let kept = kept.and_then(|text| if text == old { Ok(()) } else { Ok(write(&self.setup.hub, &text)?) });
        match kept {
            Ok(()) => {
                self.articles.connect(&self.setup);
                self.screen = Screen::Tailscale;
                if self.tail.is_on() && self.articles.has_hub() {
                    self.try_server();
                }
            }
            Err(error) => {
                eprintln!("the server\u{2019}s address: {error}");
                self.tail.said = "This is not an address. It should look like 100.64.0.7 or my-server.".into();
            }
        }
    }

    // Wi-Fi

    /// A tap on a network joins it, if nothing more is needed for that.
    fn choose_network(&mut self, i: usize) {
        let Some(network) = self.wifi.shown().get(i).map(|&network| network.clone()) else { return };
        let inside = self.wifi.state.network.as_ref() == Some(&network.name);
        self.wifi.leave();
        if inside {
            self.message = Some(Message::Network(network.name.clone(), true));
            self.wifi.chosen = Some(network);
        } else if network.known || !network.secured {
            self.wifi.chosen = Some(network);
            self.wifi.join(false);
        } else if network.office {
            let text = "This network also asks for a user name. Join it once on the Kindle\u{2019}s own screens.";
            self.message = Some(Message::Say(text.into()));
        } else {
            self.wifi.chosen = Some(network);
            self.screen = Screen::Password;
        }
    }

    /// Takes in what was found out about Wi-Fi; true if it can be seen.
    fn look_at_wifi(&mut self, now: Instant) -> bool {
        self.wifi.tick(now);
        let Some((job, worked, changed)) = self.wifi.hear() else { return false };
        self.status.wifi = self.wifi.sign();
        let here = matches!(self.screen, Screen::Wifi { .. });
        if changed && self.wifi.state.network.is_some() {
            self.clock.doubt();
            // The server may be in reach now.
            self.articles.forget_when_asked();
        }
        match job {
            WifiJob::Join(_) if worked => {
                if matches!(self.screen, Screen::Password) {
                    self.screen = Screen::Wifi { page: 0 };
                }
                self.wifi.leave();
            }
            // Perhaps it only needs another password.
            WifiJob::Join(_) if here && self.wifi.chosen.as_ref().is_some_and(|network| network.secured) => {
                self.screen = Screen::Password;
            }
            WifiJob::On | WifiJob::Off if !worked && !here && self.message.is_none() => {
                self.message = Some(Message::Say(std::mem::take(&mut self.wifi.said)));
            }
            WifiJob::Look if here && !self.wifi.searched => self.wifi.search(),
            _ => {}
        }
        let there = matches!(self.screen, Screen::Wifi { .. } | Screen::Password | Screen::Settings | Screen::Home);
        changed && (there || self.panel) || self.message.is_some()
    }

    fn look_at_tailscale(&mut self) -> bool {
        let Some((job, worked)) = self.tail.look() else { return false };
        if worked {
            self.articles.forget_when_asked();
        }
        if job == Job::SignIn && worked && self.setup.tailscale.as_ref().is_some_and(|tailscale| !tailscale.is_on()) {
            // Whoever gives it a key wants to use it.
            let switched = self.switch_tailscale();
            self.report(switched);
        }
        if matches!(self.screen, Screen::Tailscale) && job == Job::SignIn && !worked && !self.tail.has_file() {
            // Back to the letters, so that a mistake can be put right.
            self.screen = Screen::Key;
        }
        self.panel || matches!(self.screen, Screen::Tools | Screen::Tailscale | Screen::Key)
    }

    // Reading

    fn style(&self) -> Style {
        let step = |step: u32| step as usize - 1;
        Style {
            text: TEXT[step(self.look.text)],
            line_height: SPACING[step(self.look.line)],
            margin: MARGIN[step(self.look.margin)],
            justify: true,
        }
    }

    /// Where a book's page counts are kept. They only fit one version of the
    /// file and one text style.
    fn index(&self, book: &Reading) -> PathBuf {
        let stamp = stamp(&self.path(book)).unwrap_or_default();
        let look = self.look;
        // Named after the last change to how such pages are laid out.
        let layout = if book.article { "parts" } else { "ragged" };
        let name = format!("{}-{stamp}-{}{}{}-{layout}.index", book.id, look.text, look.line, look.margin);
        self.setup.cache.join(name)
    }

    fn path(&self, book: &Reading) -> PathBuf {
        if book.article { self.articles.path(book) } else { self.setup.books.join(&book.file) }
    }

    fn start(&self, book: &Reading, place: Place) -> vidpdf::Result<Reader> {
        let path = self.path(book);
        let request = Request {
            path,
            index: Some(self.index(book)),
            width: WIDTH as u32,
            height: HEIGHT as u32,
            style: self.style(),
            start: place,
        };
        let (background, awaited) = (self.setup.background, self.setup.awaited);
        Reader::begin(request, move |waits| if waits { awaited() } else { background() })
    }

    /// Opens or fetches an article from the list.
    fn open_article(&mut self, row: usize, now: Instant) -> Result<(), Error> {
        let store = &self.store;
        // If in doubt it has some, and is left alone.
        let marked = |id| store.marks(Kind::Highlight, Some(id)).map_or(true, |marks| !marks.is_empty());
        match self.articles.tap(row, marked) {
            None => {}
            Some(Tap::Open(at)) => self.open_book(true, at, None, now)?,
            Some(Tap::Wait) => {
                let news = self.articles.wait(&self.store);
                self.hear(news, now);
            }
        }
        Ok(())
    }

    /// Acts on news about the articles; true if the picture should change.
    fn hear(&mut self, news: Result<News, Error>, now: Instant) -> bool {
        let there = matches!(self.screen, Screen::Articles { .. });
        let news = match news {
            Ok(news) => news,
            Err(error) => {
                self.report(Err(error));
                return true;
            }
        };
        if !there {
            self.articles.leave();
        }
        if self.open.as_ref().is_some_and(|open| open.article)
            && self.articles.saved.first().is_some_and(|open| news.replaced.contains(&open.id))
            && !matches!(self.screen, Screen::Reader { .. } | Screen::Contents { .. } | Screen::Find { .. })
        {
            // It is still open as it was before, so it has to be read again.
            let saved = self.save();
            self.report(saved);
            self.close();
        }
        if !there {
            // Home may show them too, such as their first words.
            let import = matches!(self.screen, Screen::Import) && self.import.articles;
            if import && self.message.is_none() {
                self.message = news.trouble.map(Message::Say);
            }
            return news.changed && (import || matches!(self.screen, Screen::Home) && self.home.has_articles());
        }
        if news.trouble.is_some() {
            self.message = news.trouble.map(Message::Say);
        } else if let (Some(at), None) = (news.open, &self.message) {
            let opened = self.open_book(true, at, None, now);
            self.report(opened);
        }
        news.changed
    }

    /// Closes the open book, without waiting for it.
    fn close(&mut self) {
        if let Some(open) = self.open.take() {
            self.leave(open.reader);
        }
    }

    fn stop_opening(&mut self) {
        if let Some(opening) = self.opening.take() {
            self.leave(opening.reader);
        }
    }

    fn leave(&mut self, reader: Reader) {
        self.leaving.retain(|book| !book.is_finished());
        self.leaving.extend(reader.leave());
    }

    fn open_book(&mut self, article: bool, at: usize, place: Option<Place>, now: Instant) -> Result<(), Error> {
        self.open_within(OPENS, article, at, place, now)
    }

    /// Opens a book. If that takes longer than `patience`, the screen says so, and it
    /// is shown when it is there.
    fn open_within(
        &mut self,
        patience: Duration,
        article: bool,
        at: usize,
        place: Option<Place>,
        now: Instant,
    ) -> Result<(), Error> {
        self.stop_opening();
        let shelf = if article { &self.articles.saved } else { &self.shelf };
        if at >= shelf.len() {
            return Ok(());
        }
        let same = at == 0 && self.open.as_ref().is_some_and(|open| open.article == article);
        if !same {
            // Only one book is kept in memory.
            self.describe();
            self.save()?;
            self.rest_after = now + LATER;
            self.close();
            let book = if article { &self.articles.saved[at] } else { &self.shelf[at] };
            let (id, title) = (book.id, book.card.title.clone());
            let reader = self.start(book, place.unwrap_or(book.place)).and_then(|reader| {
                let there = reader.opened(patience)?;
                Ok((reader, there))
            });
            return match reader {
                Ok((reader, true)) => self.opened(reader, article, id),
                Ok((reader, false)) => {
                    self.message = Some(Message::Opening(title));
                    self.opening = Some(Opening { reader, article, id, since: now, then: None });
                    Ok(())
                }
                Err(error) => {
                    self.message = Some(unopened(&title, &error));
                    Ok(())
                }
            };
        }
        if let Some(place) = place {
            self.go(Goal::Place(place), now);
        }
        self.screen = Screen::Reader { menu: false };
        Ok(())
    }

    /// Shows a book that has taken a while to open; true if the picture should change.
    fn look_at_opening(&mut self, now: Instant) -> bool {
        let Some(opening) = &self.opening else { return false };
        let there = opening.reader.opened(Duration::ZERO);
        if there == Ok(false) {
            return false;
        }
        let title = match &mut self.message {
            Some(Message::Opening(title)) => std::mem::take(title),
            _ => String::new(),
        };
        self.message = self.message.take().filter(|message| !matches!(message, Message::Opening(_)));
        let Some(Opening { reader, article, id, since, then }) = self.opening.take() else { return true };
        eprintln!("a book was open {} ms after the tap", now.duration_since(since).as_millis());
        match there {
            Ok(_) => {
                let shown = self.opened(reader, article, id);
                self.report(shown);
                self.then(then);
            }
            Err(error) => self.message = Some(unopened(&title, &error)),
        }
        true
    }

    /// Shows a book whose first page is there.
    fn opened(&mut self, reader: Reader, article: bool, id: i64) -> Result<(), Error> {
        let shelf = if article { &mut self.articles.saved } else { &mut self.shelf };
        // It may have been deleted meanwhile.
        if let Some(at) = shelf.iter().position(|book| book.id == id) {
            let page = reader.page()?;
            self.store.opened(id)?;
            shelf[..=at].rotate_right(1);
            self.open = Some(Open {
                article,
                contents: reader.contents(),
                reader,
                bookmarks: Vec::new(),
                highlights: Vec::new(),
                anchor: page.place,
                restyled: None,
                moved: None,
                opening: false,
                page,
                saved: false,
                chosen: None,
                adjusting: None,
                shown: None,
                trail: Vec::new(),
                turned: 0,
                numbered: false,
                target: None,
                search: Search::default(),
                found: None,
            });
            self.load_marks()?;
            self.describe();
            self.screen = Screen::Reader { menu: false };
        }
        Ok(())
    }

    fn open_note(&mut self, note: usize, now: Instant) -> Result<(), Error> {
        let Some((mark, _)) = self.notes.get(note) else { return Ok(()) };
        let (book, place) = (mark.book, mark.place);
        let find = |shelf: &[Reading]| shelf.iter().position(|reading| reading.id == book);
        match (find(&self.shelf), find(&self.articles.saved)) {
            (Some(at), _) => self.open_book(false, at, Some(place), now),
            (_, Some(at)) => self.open_book(true, at, Some(place), now),
            _ => {
                let title = self.titles.get(&book).map_or("", String::as_str);
                let text = format!("\u{201c}{title}\u{201d} is no longer on the Kindle. The note is kept.");
                self.message = Some(Message::Say(text));
                Ok(())
            }
        }
    }

    fn turn(&mut self, forward: bool, now: Instant) -> Result<(), Error> {
        let page = match &mut self.screen {
            Screen::Arrange => {
                self.home.turn(forward);
                return Ok(());
            }
            Screen::Reader { .. } => {
                if let Some(open) = &mut self.open {
                    open.turned += 1;
                    let on = open.turned > STAYS;
                    if on {
                        open.trail.clear();
                    }
                    open.reader.step(if forward { Turn::Next } else { Turn::Back });
                    if on {
                        // It is being read now.
                        self.forget_results();
                    }
                }
                self.follow(now);
                return Ok(());
            }
            Screen::Terminal => {
                self.terminal.turn(forward);
                return Ok(());
            }
            Screen::Shop { page, search } => {
                *page = if forward { *page + 1 } else { page.saturating_sub(1) };
                let (page, nothing) = (*page, Search::default());
                let search = search.as_ref().map_or(&nothing, |(search, _)| search);
                // The next part of the list is asked for before it is needed.
                let shop = self.import.shop.as_ref();
                if shop.is_some_and(|shop| shop.found(search).len() < (page + 2) * library::FILES) {
                    self.import.ask_more();
                }
                return Ok(());
            }
            Screen::Library { page, .. }
            | Screen::Folders { page }
            | Screen::Folder { page, .. }
            | Screen::Articles { page, .. }
            | Screen::Notes { page, .. }
            | Screen::Results { page }
            | Screen::Wifi { page }
            | Screen::Contents { page, .. }
            | Screen::Find { page, .. } => page,
            Screen::Home
            | Screen::Import
            | Screen::Receive
            | Screen::WebPage { .. }
            | Screen::Settings
            | Screen::Password
            | Screen::Tools
            | Screen::Storage
            | Screen::Tailscale
            | Screen::Key
            | Screen::Server
            | Screen::SleepScreens
            | Screen::SleepWords { .. } => {
                return Ok(());
            }
        };
        // The list says which way it goes on.
        *page = if forward { *page + 1 } else { page.saturating_sub(1) };
        Ok(())
    }

    /// Goes somewhere of the reader's own choice.
    fn go(&mut self, goal: Goal, now: Instant) {
        if let Some(open) = &mut self.open {
            open.trail.clear();
        }
        self.jump(goal, now);
    }

    fn jump(&mut self, goal: Goal, now: Instant) {
        if let Some(open) = &mut self.open {
            open.turned = 0;
            open.reader.jump(goal);
        }
        self.follow(now);
    }

    fn follow_link(&mut self, link: usize, now: Instant) {
        // While another page is on its way, this one is no longer what the reader is at.
        let Some(open) = self.open.as_mut().filter(|open| open.moved.is_none() && open.restyled.is_none()) else {
            return;
        };
        let Some(to) = open.page.links.get(link) else { return };
        if !to.outside {
            open.trail.push(open.page.place);
            return self.jump(Goal::Link(link), now);
        }
        let web = to.to.starts_with("http") && self.import.web.is_some();
        self.message = Some(match pages::address(&to.to).filter(|_| web) {
            Some(address) => Message::Outside(address),
            None => Message::Say(format!("This link leads out of the book, to {}", brief(&to.to))),
        });
    }

    /// Shows a page the reader has moved to.
    fn arrive(&mut self, page: Arc<vid_reader::Page>) {
        let Some(open) = &mut self.open else { return };
        open.anchor = page.place;
        open.page = page;
        open.chosen = None;
        open.adjusting = None;
        self.describe();
    }

    /// Updates what Home and Library say about the open book.
    fn describe(&mut self) {
        let Some(open) = &mut self.open else { return };
        let shelf = if open.article { &mut self.articles.saved } else { &mut self.shelf };
        let Some(book) = shelf.first_mut() else { return };
        book.place = open.anchor;
        book.part = Some(open.reader.part());
        (book.chapter, book.within) = chapter_name(&book.card.title, &open.contents, open.page.entry);
        open.saved = false;
    }

    /// Writes the reader's place to the disk, if it has changed.
    fn save(&mut self) -> Result<(), Error> {
        let inside = matches!(self.screen, Screen::Reader { .. } | Screen::Contents { .. } | Screen::Find { .. });
        let reading = self.open.as_ref().filter(|_| inside).map_or(0, |open| 1 + i64::from(open.article));
        if reading != self.reading {
            self.store.set("reading", reading)?;
            self.reading = reading;
        }
        let Some(open) = &mut self.open else { return Ok(()) };
        let Some(book) = current(open, &self.shelf, &self.articles) else { return Ok(()) };
        if !open.saved {
            self.store.save_place(book.id, book.place, book.part.unwrap_or(0.0), &book.chapter, &book.within)?;
            open.saved = true;
        }
        Ok(())
    }

    /// Lays the pages out as the text settings are now, if they are not yet.
    fn lay_out(&mut self, now: Instant) -> Result<(), Error> {
        let look = self.look;
        if look == self.styled {
            return Ok(());
        }
        self.styled = look;
        for (name, step) in [("text", look.text), ("line", look.line), ("margin", look.margin)] {
            self.store.set(name, step.into())?;
        }
        let Some(open) = &self.open else { return Ok(()) };
        if open.reader.fixed() {
            return Ok(());
        }
        let index = current(open, &self.shelf, &self.articles).map(|book| self.index(book));
        open.reader.restyle(self.style(), index, open.anchor);
        if let Some(open) = &mut self.open {
            open.restyled = Some(now);
            open.found = None;
        }
        Ok(())
    }

    // Marks

    fn load_marks(&mut self) -> Result<(), Error> {
        if let Some(open) = &mut self.open
            && let Some(book) = current(open, &self.shelf, &self.articles)
        {
            open.bookmarks = self.store.marks(Kind::Bookmark, Some(book.id))?;
            open.highlights = self.store.marks(Kind::Highlight, Some(book.id))?;
        }
        self.load_notes()
    }

    fn load_notes(&mut self) -> Result<(), Error> {
        self.titles = self.store.books()?.into_iter().map(|book| (book.id, book.title)).collect();
        let note = |mark: Mark| {
            let note = Note {
                from: mark.book,
                at: mark.place,
                words: mark.words.clone(),
                remark: mark.remark.clone(),
                book: self.titles.get(&mark.book).cloned().unwrap_or_default(),
                place: mark.chapter.clone(),
                day: mark.day.clone(),
            };
            (mark, note)
        };
        self.notes = self.store.marks(Kind::Highlight, None)?.into_iter().map(note).collect();
        Ok(())
    }

    fn bookmark(&mut self) -> Result<(), Error> {
        let Some(open) = &self.open else { return Ok(()) };
        let Some(book) = current(open, &self.shelf, &self.articles) else { return Ok(()) };
        let here: Vec<i64> = on_page(&open.bookmarks, &open.page).map(|mark| mark.id).collect();
        for id in &here {
            self.store.remove_mark(*id)?;
        }
        if here.is_empty() {
            let page = &open.page;
            let words = sentence(&page.words[..page.words.len().min(40)]);
            self.store.add_mark(book.id, Kind::Bookmark, page.place, page.end, &words, &book.whole_place())?;
        }
        self.load_marks()
    }

    /// Chooses the words between where the finger landed and where it is now.
    fn choose(&mut self) -> bool {
        let (Some(open), Some(press)) = (&mut self.open, &self.press) else { return false };
        let words = &open.page.words;
        let Some(first) = word_at(words, press.from, 40) else { return false };
        let last = word_at(words, press.at, i32::MAX).unwrap_or(first);
        let chosen = Some(between(words, first, last));
        std::mem::replace(&mut open.chosen, chosen) != chosen
    }

    /// Keeps the chosen words, and shows handles to adjust them with.
    fn finish_highlight(&mut self) -> Result<(), Error> {
        let Some(open) = &mut self.open else { return Ok(()) };
        let Some(book) = current(open, &self.shelf, &self.articles) else { return Ok(()) };
        let Some((mut from, mut to)) = open.chosen.take() else { return Ok(()) };
        // Holding part of a highlight means that highlight; it grows if needed.
        let page = &open.page;
        let old: Vec<&Mark> =
            on_page(&open.highlights, page).filter(|mark| mark.place.letter < to && from < mark.end).collect();
        let id = match old.first() {
            Some(mark) if mark.place.letter <= from && to <= mark.end => {
                (from, to) = (mark.place.letter, mark.end);
                mark.id
            }
            Some(first) => {
                // One highlight instead of several over the same words.
                for mark in &old {
                    (from, to) = (from.min(mark.place.letter), to.max(mark.end));
                }
                for mark in &old[1..] {
                    self.store.remove_mark(mark.id)?;
                }
                self.store.change_mark(first.id, from, to, &words(page, from, to))?;
                first.id
            }
            None => {
                let place = Place { letter: from, ..page.place };
                self.store.add_mark(book.id, Kind::Highlight, place, to, &words(page, from, to), &book.whole_place())?
            }
        };
        open.adjusting = Some(Adjusting { id, from, to });
        self.load_marks()
    }

    /// The handle under a finger, if there is one.
    fn grip(&self, x: i32, y: i32) -> Option<Grip> {
        if self.message.is_some() || self.panel || !matches!(self.screen, Screen::Reader { menu: false }) {
            return None;
        }
        let open = self.open.as_ref()?;
        let handles = handles(open)?;
        let highlight = open.adjusting?;
        let ends = handles.ends?;
        // The buttons come first where they are close to a handle.
        let area = self.touch.iter().rev().find(|(area, _)| area.contains(x, y))?.0;
        if area != self.canvas.area() {
            return None;
        }
        let near = |end: Rect, below: bool| {
            let (leaf_x, leaf_y) = screens::leaf_middle(end, below);
            (leaf_x - x).pow(2) + (leaf_y - y).pow(2)
        };
        let (start, end) = (near(ends.0, false), near(ends.1, true));
        if start.min(end) > screens::REACH.pow(2) {
            return None;
        }
        let words = &open.page.words;
        let first = words.iter().position(|word| word.end() > highlight.from)?;
        let last = words.iter().rposition(|word| word.letter < highlight.to)?;
        let (held, other) = if start < end { (ends.0, last) } else { (ends.1, first) };
        Some(Grip { other, away: (held.x - x, held.y + held.h / 2 - y) })
    }

    /// Moves the end of the highlight that is under the finger.
    fn pull(&mut self) -> bool {
        let (Some(open), Some(press)) = (&mut self.open, &self.press) else { return false };
        let (Some(grip), Some(highlight)) = (press.grip, &mut open.adjusting) else { return false };
        let words = &open.page.words;
        let Some(word) = word_at(words, (press.at.0 + grip.away.0, press.at.1 + grip.away.1), i32::MAX) else {
            return false;
        };
        let (from, to) = between(words, grip.other, word);
        let changed = (from, to) != (highlight.from, highlight.to);
        (highlight.from, highlight.to) = (from, to);
        changed
    }

    /// The finger is off the screen: keeps what its handle was moved to.
    fn let_go(&mut self) -> Result<(), Error> {
        let Some(Press { grip: Some(_), .. }) = self.press.take() else { return Ok(()) };
        let Some(open) = &self.open else { return Ok(()) };
        let Some(Adjusting { id, from, to }) = open.adjusting else { return Ok(()) };
        self.store.change_mark(id, from, to, &words(&open.page, from, to))?;
        self.load_marks()
    }

    // Lists and searches

    fn go_to_line(&mut self, line: usize, now: Instant) -> Result<(), Error> {
        let Some(open) = &self.open else { return Ok(()) };
        let mut shown = None;
        let goal = match &self.screen {
            Screen::Contents { bookmarks: true, .. } => open.bookmarks.get(line).map(|mark| Goal::Place(mark.place)),
            Screen::Contents { .. } => Some(Goal::Entry(line)),
            _ => open.found.as_ref().and_then(|found| found.hits.get(line)).map(|hit| {
                shown = Some((hit.place.chapter, hit.place.letter, hit.end));
                Goal::Place(hit.place)
            }),
        };
        if let Some(goal) = goal {
            self.go(goal, now);
        }
        if let Some(open) = &mut self.open {
            open.shown = shown;
        }
        self.screen = Screen::Reader { menu: false };
        Ok(())
    }

    /// Everything that can be searched, most recently read first, and first of all what
    /// is in the part of the Library that is shown.
    fn search_everywhere(&mut self) {
        self.forget_results();
        let target = |article: bool, book: &Reading| Target {
            article,
            id: book.id,
            title: book.card.title.clone(),
            path: self.path(book),
        };
        let books = self.shelf.iter().map(|book| target(false, book));
        let articles = self.articles.saved.iter().map(|book| target(true, book));
        let targets =
            if self.tab == Tab::Articles { articles.chain(books).collect() } else { books.chain(articles).collect() };
        let notes = self.notes.iter().map(|(mark, note)| everywhere::noted(mark.id, note)).collect();
        self.everywhere = Some(Everywhere::new(&self.setup, self.look_inside, targets, notes));
        self.results = 0;
        self.screen = Screen::Results { page: 0 };
    }

    /// The page that is read was found there.
    fn results_wait(&self) -> bool {
        self.everywhere.as_ref().is_some_and(|all| all.waits)
    }

    fn forget_results(&mut self) {
        if let Some(mut all) = self.everywhere.take() {
            self.leaving.retain(|thread| !thread.is_finished());
            self.leaving.extend(all.stop());
        }
    }

    /// Looks for what was typed, and takes in what was found; true if that changes the
    /// screen.
    fn look_at_results(&mut self, now: Instant) -> bool {
        let Some(all) = &mut self.everywhere else { return false };
        let page = match &mut self.screen {
            Screen::Results { page } => page,
            // The page being read comes first.
            Screen::Reader { .. }
            | Screen::Contents { .. }
            | Screen::Find { .. }
            | Screen::Wifi { .. }
            | Screen::Password => {
                if all.waits {
                    all.wait();
                } else {
                    // A book was opened by its name, to be read.
                    self.forget_results();
                }
                return false;
            }
            // The reader has gone elsewhere.
            _ => {
                self.forget_results();
                return false;
            }
        };
        all.waits = false;
        all.go_on();
        let (changed, new) = all.look(*page, now);
        if new {
            *page = 0;
        }
        self.results = *page;
        changed
    }

    fn open_result(&mut self, at: usize, now: Instant) -> Result<(), Error> {
        let Some(all) = &mut self.everywhere else { return Ok(()) };
        // Coming back, there is more to see without the keyboard.
        (all.typing, all.waits) = (false, true);
        self.results = all.page_of(at);
        let (target, place, then) = match all.items.get(at) {
            Some(Item::Note(mark, _)) => {
                let note = self.notes.iter().position(|(note, _)| note.id == *mark);
                return note.map_or(Ok(()), |note| self.open_note(note, now));
            }
            // All of its places, unless they are in the list already.
            Some(Item::Name(Some(target), _, count)) => {
                let find = *count > everywhere::SHOWN;
                (target, None, find.then(|| Then::Find(all.asked().clone())))
            }
            Some(Item::Place(target, hit)) => {
                (target, Some(hit.place), Some(Then::Show(hit.place.chapter, hit.place.letter, hit.end)))
            }
            _ => return Ok(()),
        };
        let (article, id) = (all.targets[*target].article, all.targets[*target].id);
        let shelf = if article { &self.articles.saved } else { &self.shelf };
        let Some(at) = shelf.iter().position(|book| book.id == id) else {
            self.message = Some(Message::Say("It is no longer on the Kindle.".into()));
            return Ok(());
        };
        self.open_book(article, at, place, now)?;
        match &mut self.opening {
            Some(opening) => opening.then = then,
            None if matches!(self.screen, Screen::Reader { .. }) => self.then(then),
            None => {}
        }
        Ok(())
    }

    /// Does what a book was opened for.
    fn then(&mut self, then: Option<Then>) {
        let Some(open) = &mut self.open else { return };
        match then {
            None => {}
            Some(Then::Show(chapter, from, to)) => open.shown = Some((chapter, from, to)),
            Some(Then::Find(search)) => {
                open.reader.find(matcher(&search.text));
                (open.search, open.found) = (search, Some(Found::default()));
                self.screen = Screen::Find { page: 0, typing: false };
            }
        }
    }

    fn type_key(&mut self, action: Action, now: Instant) {
        if matches!(self.screen, Screen::Library { .. } | Screen::Articles { .. } | Screen::Notes { .. }) {
            if action == Action::Search {
                self.search_everywhere();
            }
            return;
        }
        if let (Screen::Results { page }, Some(all)) = (&mut self.screen, &mut self.everywhere) {
            match action {
                Action::Key(key) if all.search.text.chars().count() < MOST_TYPED => all.search.text.push(key),
                Action::Erase if !all.search.text.is_empty() => drop(all.search.text.pop()),
                Action::Clear if !all.search.text.is_empty() => {
                    all.search.text.clear();
                    all.look_now();
                    (all.typing, *page) = (true, 0);
                    return;
                }
                // A second tap on the cross leaves the search.
                Action::Leave | Action::Clear => {
                    self.forget_results();
                    self.screen = match self.tab {
                        Tab::Books => Screen::Library { page: 0 },
                        Tab::Articles => Screen::Articles { page: 0 },
                        Tab::Notes => Screen::Notes { page: 0 },
                    };
                    return;
                }
                Action::Search | Action::Done => {
                    if all.typing != (action == Action::Search) {
                        (all.typing, *page) = (!all.typing, 0);
                    }
                    if action == Action::Done {
                        all.look_now();
                    }
                    return;
                }
                _ => return,
            }
            return all.typed(now);
        }
        let (search, typing, page) = match &mut self.screen {
            Screen::Shop { search, page } => {
                if action == Action::Leave {
                    *search = None;
                    *page = 0;
                    return;
                }
                let (text, typing) = search.get_or_insert_with(|| (Search::default(), true));
                (text, typing, page)
            }
            Screen::Find { page, typing } => {
                let Some(open) = &mut self.open else { return };
                if action == Action::Done && !open.search.text.trim().is_empty() {
                    open.reader.find(matcher(&open.search.text));
                    open.found = Some(Found::default());
                }
                (&mut open.search, typing, page)
            }
            _ => return,
        };
        *page = 0;
        match action {
            Action::Key(key) if search.text.chars().count() < MOST_TYPED => search.text.push(key),
            Action::Erase => drop(search.text.pop()),
            Action::Clear if search.text.is_empty() => {
                // A second tap on the cross leaves the search.
                match &mut self.screen {
                    Screen::Shop { search, .. } => *search = None,
                    _ => self.screen = Screen::Reader { menu: false },
                }
            }
            Action::Clear => {
                search.text.clear();
                *typing = true;
            }
            Action::Search => *typing = true,
            Action::Done => *typing = false,
            _ => {}
        }
        if let (Screen::Shop { search, .. }, Some(source)) =
            (&mut self.screen, self.import.shop.as_ref().map(|shop| shop.source))
            && !search.as_ref().is_some_and(|(_, typing)| *typing)
        {
            // Without words it is the list from before.
            *search = search.take().filter(|(search, _)| !search.text.trim().is_empty());
            let words = search.as_ref().map_or(String::new(), |(search, _)| search.text.clone());
            self.import.visit(source, &words);
        }
    }

    /// Takes in new search results; true if they would change the screen.
    fn look_at_search(&mut self) -> bool {
        let Screen::Find { page, typing: false } = self.screen else { return false };
        let Some(open) = &mut self.open else { return false };
        let (Some(new), Some(old)) = (open.reader.found(), &open.found) else { return false };
        let shown = (page + 1) * screens::FOUND_ROWS;
        // Refreshing for every chapter would make the screen flicker.
        let changed =
            new.done != old.done || new.hits.len().min(shown) != old.hits.len().min(shown) || new.part > old.part + 0.2;
        if changed {
            open.found = Some(new);
        }
        changed
    }

    /// Puts a newly read book on the shelf.
    fn add(&mut self, seen: Seen) -> Result<(), Error> {
        if !self.shelf.iter().any(|book| book.id == seen.id) {
            // It was deleted while somebody looked at it.
            return Ok(());
        }
        if let Some(cover) = &seen.card.cover {
            save_cover(&cover_file(&self.setup.cache, seen.id, &seen.stamp), cover)?;
        }
        self.store.put_book(&seen.file, &seen.stamp, &seen.card.title, &seen.card.author)?;
        self.titles.insert(seen.id, seen.card.title.clone());
        if let Some(book) = self.shelf.iter_mut().find(|book| book.id == seen.id) {
            book.card = seen.card;
        }
        Ok(())
    }

    /// Draws the current screen. Always true, for the functions above.
    fn draw(&mut self) -> bool {
        // One widget alone, if nothing else can have changed.
        let plain = matches!(self.screen, Screen::Home) && self.message.is_none() && !self.panel;
        let only = self.only.take().filter(|_| plain);
        if only.is_none() {
            self.canvas.fill(self.canvas.area(), vid_gfx::WHITE);
        }
        let pinching = self.pinching();
        let asked = match &self.message {
            Some(Message::Delete(doomed)) => Some(self.asks_to_delete(doomed)),
            _ => None,
        };
        let room = matches!(self.screen, Screen::Storage).then(|| self.room());
        let results_wait = self.results_wait();
        let last = matches!(self.screen, Screen::SleepScreens).then(|| self.last_book()).flatten();
        let mut painter = Painter::new(&mut self.canvas, &mut self.text);
        if only.is_some() {
            painter.touch = std::mem::take(&mut self.touch);
        }
        let p = &mut painter;
        fn searching(search: &Option<(Search, bool)>) -> Option<Searching<'_>> {
            search.as_ref().map(|(search, typing)| Searching { search, typing: *typing })
        }
        // The keyboard is not in the way of the bar.
        let typed = |search: &Option<(Search, bool)>| !search.as_ref().is_some_and(|search| search.1);
        let book = self.open.as_ref().and_then(|open| current(open, &self.shelf, &self.articles));
        let title = book.map_or("", |book| book.card.title.as_str());
        let look_in = if self.import.articles { &self.articles.saved } else { &self.shelf };
        match (&self.screen, &self.open) {
            (Screen::Library { page }, _) => {
                library::library(p, &self.shelf, self.arranged, *page);
                if self.popup != Popup::Away {
                    let stages = Shelf::stages(self.shelf.iter().map(Reading::stage));
                    let parts = library::shelf_parts(self.arranged, &stages, &Shelf::formats(&self.shelf), false);
                    library::popup(p, &library::in_words(self.arranged, false), &parts, self.popup);
                }
            }
            (Screen::Import, _) if self.import.articles => {
                let (standing, get) = self.articles.standing();
                let server = match self.articles.address() {
                    None => ("Give its address, and get what you save there", Some(Action::TypeServer)),
                    Some(_) => (&*standing, get.then_some(Action::GetAll)),
                };
                library::article_sources(p, self.import.web.is_some(), self.receive.is_here(), server)
            }
            (Screen::Import, _) => library::sources(p, self.import.web.is_some(), self.receive.is_here()),
            (Screen::Receive, _) => receive::screen(p, &self.receive, self.import.back(), self.wifi.is_here()),
            (Screen::WebPage { typing, capitals }, _) => {
                screens::web_page(p, self.import.back(), &self.address, typing.then_some(*capitals), self.odd)
            }
            (Screen::Folders { page }, _) => {
                library::folders(p, self.import.folders.as_deref(), self.import.articles, self.import.back(), *page)
            }
            (Screen::Folder { name, page }, _) => {
                let folder = self.import.folders.iter().flatten().find(|folder| folder.name == *name);
                let gone = Folder { name: name.clone(), files: Vec::new() };
                let here = |file: &str| on_shelf(look_in, file);
                library::folder(p, &self.import, folder.unwrap_or(&gone), *page, here)
            }
            (Screen::Shop { page, search }, _) => {
                if let Some(shop) = &self.import.shop {
                    let here = |file: &str| on_shelf(look_in, file);
                    library::shop(p, &self.import, shop, *page, searching(search).as_ref(), self.wifi.is_here(), here)
                }
            }
            (Screen::Notes { page }, _) => {
                let notes: Vec<&Note> = self.notes.iter().map(|(_, note)| note).collect();
                let shelf = self.arranged_notes.checked(&notes);
                screens::notes(p, &notes, shelf, *page);
                if self.popup != Popup::Away {
                    let words = library::notes_in_words(shelf, &notes);
                    library::popup(p, &words, &library::note_parts(shelf, &notes), self.popup);
                }
            }
            (Screen::Terminal, _) => terminal::screen(p, &self.terminal),
            (Screen::Results { page }, _) => {
                if let Some(all) = &self.everywhere {
                    everywhere::screen(p, all, &self.shelf, &self.articles.shown(), *page)
                }
            }
            (Screen::Tools, _) => {
                let tail = &self.tail;
                let signed = match (tail.job, &tail.program, &tail.address) {
                    (Some(Job::SignIn), ..) => "Trying the key\u{2026}",
                    (_, None, _) => "Not installed",
                    (.., None) => "No key yet",
                    _ if tail.is_on() => "On",
                    _ => "Off",
                };
                screens::tools(p, &self.storage.free(), (signed, tail.is_on()), self.setup.commands)
            }
            (Screen::Storage, _) => {
                if let Some(room) = &room {
                    screens::storage(p, room)
                }
            }
            (Screen::Server, _) => screens::server_address(p, &self.tail.server, &self.tail.said),
            (Screen::Key, _) => {
                let key = &self.tail.key;
                screens::tailscale_key(p, &key.text, key.at, key.capitals, &self.tail.said)
            }
            (Screen::Tailscale, _) => {
                let tail = screens::Tail {
                    installed: self.tail.program.is_some(),
                    address: self.tail.address.as_deref(),
                    on: self.tail.is_on(),
                    server: self.articles.address(),
                    busy: self.tail.job.map(|job| match job {
                        Job::SignIn => "Trying the key\u{2026} This can take a minute.",
                        Job::SignOut => "Removing the key\u{2026}",
                        Job::Try => "Trying the connection\u{2026}",
                    }),
                    said: &self.tail.said,
                    file: self.tail.has_file(),
                    sure: self.tail.sure,
                };
                screens::tailscale(p, &tail)
            }
            (Screen::Articles { page }, _) => {
                let articles = &self.articles;
                let (all, empty) = (articles.shown(), articles.empty());
                screens::articles(p, &all, self.arranged_articles, *page, &empty);
                if self.popup != Popup::Away {
                    let stages = Shelf::stages(all.iter().map(Article::stage));
                    let parts = library::shelf_parts(self.arranged_articles, &stages, &[], true);
                    library::popup(p, &library::in_words(self.arranged_articles, true), &parts, self.popup);
                }
            }
            (Screen::Settings, _) => {
                let wifi = self.wifi.is_here().then(|| (self.wifi.is_on(), self.wifi.standing()));
                let zone = self.store.zone().unwrap_or(0);
                let has = settings::Choices {
                    open: self.group,
                    look: &self.look,
                    light: self.status.light,
                    dark: p.canvas.dark,
                    wifi,
                    sleep: self.rest.kind,
                    alone: self.alone.on,
                    time: &self.status.time,
                    zone: (zone, self.own_zone.is_none()),
                    updates: &self.updates,
                };
                settings::settings(p, &has)
            }
            (Screen::SleepScreens, open) => {
                let path = last.as_deref();
                let book = path.zip(self.shelf.first().map(|book| &book.card));
                rest::choices(p, &self.rest, book, open.as_ref().map(|open| &*open.page.pixels))
            }
            (Screen::SleepWords { words, keys }, _) => rest::type_words(p, words, *keys),
            (Screen::Wifi { page }, _) => wifi::wifi(p, &self.wifi, *page),
            (Screen::Password, _) => wifi::password(p, &self.wifi),
            (Screen::Reader { menu }, Some(open)) if book.is_some() => {
                let book = book.expect("just checked");
                let page = Page {
                    book,
                    pixels: &open.page.pixels,
                    pictures: pictures(open, &book.file),
                    number: open.page.spot.page + 1,
                    pages: open.page.pages,
                    whole: open.reader.numbers(open.page.spot),
                    bookmarked: on_page(&open.bookmarks, &open.page).next().is_some(),
                    fixed: open.reader.fixed(),
                    marked: marked(open),
                    handles: handles(open),
                    found: open
                        .shown
                        .filter(|shown| shown.0 == open.page.place.chapter)
                        .map_or(Vec::new(), |(_, from, to)| bands(&open.page.words, from, to)),
                    opening: open.opening.then(|| open.reader.number()),
                    links: open.page.links.iter().map(|link| area(link.area)).collect(),
                    target: open.target.and_then(|letter| bands(&open.page.words, letter, letter + 1).first().copied()),
                    back: !open.trail.is_empty() || results_wait,
                    results: results_wait,
                };
                if *menu {
                    screens::reader_menu(p, &page, &self.look, self.status.light)
                } else {
                    screens::reader(p, &page)
                }
                if let Some(pinching) = pinching {
                    screens::pinching(p, pinching);
                }
            }
            (Screen::Contents { page, bookmarks }, Some(open)) => {
                screens::contents(p, &lines(open, title, *bookmarks), *page, *bookmarks)
            }
            (Screen::Find { page, typing }, Some(open)) => {
                let name = |entry| {
                    let (chapter, within) = chapter_name(title, &open.contents, entry);
                    if within.is_empty() { chapter } else { format!("{within}, {chapter}") }
                };
                let searching = Searching { search: &open.search, typing: *typing };
                screens::find(p, &searching, open.found.as_ref(), *page, name)
            }
            _ => {
                let articles = self.articles.shown();
                let notes: Vec<&Note> = self.notes.iter().map(|(_, note)| note).collect();
                let things = Things {
                    status: &self.status,
                    books: &self.shelf,
                    articles: &articles,
                    notes: &notes,
                    today: self.today,
                    ways: Ways { web: self.import.web.is_some(), nearby: self.receive.is_here() },
                };
                if matches!(self.screen, Screen::Arrange) {
                    self.home.arrange(p, &things);
                } else if let Some(only) = only {
                    self.home.redraw(p, &things, only);
                } else {
                    self.home.draw(p, &things);
                }
            }
        }
        let place = match &self.screen {
            Screen::Home => Some(Action::Home),
            Screen::Shop { search, .. } => typed(search).then_some(Action::Library),
            Screen::Results { .. } => {
                let typing = self.everywhere.as_ref().is_some_and(|all| all.typing);
                (!typing).then_some(Action::Library)
            }
            Screen::Library { .. } | Screen::Notes { .. } | Screen::Articles { .. } => Some(Action::Library),
            Screen::Import | Screen::Receive | Screen::Folders { .. } | Screen::Folder { .. } => Some(Action::Library),
            Screen::WebPage { typing, .. } => (!typing).then_some(Action::Library),
            Screen::Tools => Some(Action::Tools),
            Screen::Settings => Some(Action::Settings),
            _ => None,
        };
        if let Some(place) = place.filter(|_| only.is_none()) {
            screens::bar(p, place);
        }
        if self.panel {
            let panel = wifi::Panel {
                status: &self.status,
                wifi: self.wifi.is_here().then(|| (self.wifi.is_on(), self.wifi.standing())),
                tailscale: self.tail.address.is_some().then(|| self.tail.is_on()),
                light: self.status.light,
                dark: p.canvas.dark,
            };
            wifi::panel(p, &panel);
        }
        match &self.message {
            None => {}
            // Whoever is asked about it wants to get there.
            Some(Message::Say(text)) if self.wifi.is_here() && text.contains("Is Wi-Fi on?") => {
                screens::message(p, text, &[("Wi-Fi", Action::Wifi), ("Close", Action::Close)])
            }
            Some(Message::Say(text)) => screens::message(p, text, &[("OK", Action::Close)]),
            Some(Message::Power(_)) => rest::power(p),
            Some(Message::Alone) => {
                let text = "vid will start by itself when the Kindle is turned on. This adds one small file to the Kindle\u{2019}s system.";
                screens::message(p, text, &[("Start by itself", Action::TurnAlone), ("Cancel", Action::Close)])
            }
            Some(Message::Started) => {
                let text = "Done. From the next start, vid is there by itself.";
                screens::message(p, text, &[("Restart now", Action::Restart), ("Later", Action::Close)])
            }
            Some(Message::News) => crate::update::whats_new(p, &self.updates),
            Some(Message::Low(battery)) => {
                let text = format!("The battery is down to {battery}%. Please charge the Kindle soon.");
                screens::message(p, &text, &[("OK", Action::Close)]);
            }
            Some(Message::Network(name, true)) => {
                let text = format!("The Kindle is connected to \u{201c}{name}\u{201d}.");
                screens::message(p, &text, &[("OK", Action::Close), ("Forget it", Action::ForgetNetwork)])
            }
            Some(Message::Network(name, false)) => {
                let text = format!("The Kindle knows the password of \u{201c}{name}\u{201d}.");
                screens::message(p, &text, &[("Join", Action::Join), ("Forget it", Action::ForgetNetwork)])
            }
            Some(Message::Outside(address)) => {
                let text = format!("This link leads to a page of the internet: {}", brief(address));
                screens::message(p, &text, &[("Save as article", Action::GetLink), ("Close", Action::Close)])
            }
            Some(Message::Opening(title)) => {
                screens::message(p, &format!("Opening \u{201c}{title}\u{201d}\u{2026}"), &[("Cancel", Action::Close)]);
                // Another tap of an impatient finger beside it must not undo the first.
                p.touch.remove(0);
            }
            Some(Message::Delete(_)) => {
                let text = asked.unwrap_or_default();
                screens::message(p, &text, &[("Delete", Action::Delete), ("Cancel", Action::Close)])
            }
            Some(Message::End(end)) => {
                screens::the_end(p, &end.title, end.next.as_ref().map(|next| next.1.as_str()), end.finished, end.all)
            }
        }
        self.touch = painter.touch;
        true
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.describe();
        if let Err(error) = self.save().and(self.save_home()) {
            eprintln!("vid: {error}");
        }
        self.forget_results();
        self.leaving.extend(self.updates.stop());
        self.import.stop();
        if let Some(tailscale) = &self.setup.tailscale {
            tailscale.stop();
        }
        // A computer can only have the drive when no book of it is open.
        self.leaving.drain(..).for_each(|book| drop(book.join()));
    }
}

/// Keeps an enlarged page from being pushed off the screen.
/// Where the open page has pictures. The engine gives them as words without letters.
/// A comic is nothing else.
fn pictures(open: &Open, file: &str) -> Vec<Rect> {
    if file.to_lowercase().ends_with(".cbz") {
        return vec![Rect::new(0, 0, WIDTH, HEIGHT)];
    }
    let pictures = open.page.words.iter().filter(|word| word.text.is_empty());
    pictures.map(|word| area(word.area)).collect()
}

fn area([x, y, w, h]: [i32; 4]) -> Rect {
    Rect::new(x, y, w, h)
}

/// An address as it is said to the reader. Some have no end.
fn brief(address: &str) -> String {
    let address = address.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("mailto:");
    let start: String = address.chars().take(90).collect();
    if start.len() < address.len() { start + "\u{2026}" } else { start }
}

fn on_the_page(view: Part) -> Part {
    let most = |size: i32| size * (view.percent as i32 - 100) / 100;
    Part { x: view.x.clamp(0, most(WIDTH)), y: view.y.clamp(0, most(HEIGHT)), ..view }
}

fn unopened(title: &str, error: &vidpdf::Error) -> Message {
    Message::Say(format!("\u{201c}{title}\u{201d} could not be opened: {error}."))
}

/// The book or article that is open.
fn current<'a>(open: &Open, shelf: &'a [Reading], articles: &'a Articles) -> Option<&'a Reading> {
    if open.article { articles.saved.first() } else { shelf.first() }
}

/// Marks that start on, or run into, a page.
fn on_page<'a>(marks: &'a [Mark], page: &'a vid_reader::Page) -> impl Iterator<Item = &'a Mark> {
    let place = page.place;
    marks.iter().filter(move |mark| {
        // A bookmark belongs to the page its first letter is on, whatever the text size.
        let end = if mark.kind == Kind::Bookmark { mark.place.letter + 1 } else { mark.end };
        mark.place.chapter == place.chapter && mark.place.letter < page.end && end > place.letter
    })
}

fn marked(open: &Open) -> Vec<Rect> {
    // The highlight being adjusted may differ from the one on the disk.
    let adjusting = open.adjusting.map(|highlight| (highlight.from, highlight.to));
    let id = open.adjusting.map(|highlight| highlight.id);
    let marks = on_page(&open.highlights, &open.page).filter(|mark| Some(mark.id) != id);
    let marks = marks.map(|mark| (mark.place.letter, mark.end));
    marks.chain(adjusting).chain(open.chosen).flat_map(|(from, to)| bands(&open.page.words, from, to)).collect()
}

/// Where the handles of the highlight being adjusted go.
fn handles(open: &Open) -> Option<Handles> {
    let highlight = open.adjusting?;
    let bands = bands(&open.page.words, highlight.from, highlight.to);
    let (first, last) = (*bands.first()?, *bands.last()?);
    let whole = highlight.from >= open.page.place.letter && highlight.to <= open.page.end;
    // After a change of text size, a highlight can go on over the next page.
    let ends = whole.then_some((first, Rect::new(last.right(), last.y, 0, last.h)));
    Some(Handles { ends, top: first.y, bottom: last.bottom() })
}

/// The words of a page between two letters, as text.
fn words(page: &vid_reader::Page, from: u32, to: u32) -> String {
    let words: Vec<Word> = page.words.iter().filter(|word| (from..to).contains(&word.letter)).cloned().collect();
    sentence(&words)
}

/// The letters from one word to another, in either order, with whole words only.
fn between(words: &[Word], one: usize, other: usize) -> (u32, u32) {
    let (mut first, mut last) = (one.min(other), one.max(other));
    while words[first].joined && first > 0 {
        first -= 1;
    }
    while words.get(last + 1).is_some_and(|word| word.joined) {
        last += 1;
    }
    (words[first].letter, words[last].end())
}

/// The areas covering some letters, one for each line.
fn bands(words: &[Word], from: u32, to: u32) -> Vec<Rect> {
    let mut bands: Vec<Rect> = Vec::new();
    for word in words.iter().filter(|word| word.letter < to && word.end() > from) {
        let [x, y, w, h] = word.area;
        match bands.last_mut() {
            Some(band) if (band.y - y).abs() < h / 2 && x >= band.x => band.w = x + w - band.x,
            _ => bands.push(Rect::new(x, y, w, h + 6)),
        }
    }
    bands
}

/// The word nearest to a point, no further than `reach` pixels away.
fn word_at(words: &[Word], (x, y): (i32, i32), reach: i32) -> Option<usize> {
    let away = |word: &Word| {
        let [left, top, w, h] = word.area;
        let across = (left - x).max(x - left - w).max(0);
        // Another word on the same line beats a closer one on the next.
        let down = (top - y).max(y - top - h).max(0);
        across.saturating_add(down.saturating_mul(6))
    };
    let words = words.iter().enumerate().filter(|(_, word)| !word.text.is_empty());
    words.map(|(i, word)| (away(word), i)).min().filter(|&(away, _)| away <= reach).map(|(_, i)| i)
}

fn lines(open: &Open, book: &str, bookmarks: bool) -> Vec<Line> {
    if bookmarks {
        let line = |mark: &Mark| Line {
            name: Some(&mark.chapter).filter(|name| !name.is_empty()).unwrap_or(&mark.day).clone(),
            detail: mark.words.clone(),
            depth: 0,
            here: on_page(std::slice::from_ref(mark), &open.page).next().is_some(),
        };
        return open.bookmarks.iter().map(line).collect();
    }
    let line = |(i, entry): (usize, &Entry)| Line {
        name: line_name(book, entry),
        detail: String::new(),
        depth: entry.depth,
        here: open.page.entry == Some(i),
    };
    open.contents.iter().enumerate().map(line).collect()
}

/// A book as it was left, without its cover.
pub fn reading(book: SavedBook) -> Reading {
    Reading {
        id: book.id,
        file: book.file,
        stamp: book.stamp,
        article: false,
        place: book.place.unwrap_or_default(),
        card: Card { title: book.title, author: book.author, cover: None },
        part: book.place.map(|_| book.part),
        chapter: book.chapter,
        within: book.within,
    }
}

/// Every book in the folder. Those not seen before are read in the background.
fn shelve(setup: &Setup, store: &Store, see: &Sender<Seen>) -> Result<Vec<Reading>, Error> {
    let mut files = Vec::new();
    list_files(&setup.books, Path::new(""), 0, &KINDS, &mut files);
    files.sort();
    let known: HashMap<String, String> = store.books()?.into_iter().map(|book| (book.file, book.stamp)).collect();
    let mut new = Vec::new();
    // Backwards, because the newest of them comes first.
    for (file, stamp) in files.iter().rev() {
        if known.get(file) != Some(stamp) {
            if !known.contains_key(file) {
                store.put_book(file, "", &file_title(Path::new(file)), "")?;
            }
            new.push((file.clone(), stamp.clone()));
        }
    }
    let stamps: HashMap<&String, &String> = files.iter().map(|(file, stamp)| (file, stamp)).collect();
    let saved = store.books()?;
    let ids: HashMap<&String, i64> = saved.iter().map(|book| (&book.file, book.id)).collect();
    let new: Vec<(i64, String, String)> = new.into_iter().map(|(file, stamp)| (ids[&file], file, stamp)).collect();

    let shelf = saved.iter().filter(|book| stamps.contains_key(&book.file)).map(|book| {
        let mut reading = reading(book.clone());
        reading.card.cover = load_cover(&cover_file(&setup.cache, book.id, &book.stamp));
        reading
    });
    let shelf = shelf.collect();
    see_all(setup, new, see)?;
    Ok(shelf)
}

fn shelf_title(shelf: &[Reading], at: usize) -> String {
    shelf[at].card.title.clone()
}

/// The place of a book on the shelf.
fn on_shelf(shelf: &[Reading], file: &str) -> Option<usize> {
    shelf.iter().position(|book| book.file == file)
}

/// Reads the titles and covers of new books in the background.
fn see_all(setup: &Setup, new: Vec<(i64, String, String)>, see: &Sender<Seen>) -> Result<(), Error> {
    if new.is_empty() {
        return Ok(());
    }
    let send = see.clone();
    let (folder, background) = (setup.books.clone(), setup.background);
    std::thread::Builder::new().name("vid-shelf".into()).stack_size(4 << 20).spawn(move || {
        background();
        for (id, file, stamp) in new {
            let path = folder.join(&file);
            // A book that cannot be read still gets a place; opening it says why.
            let card = Card::read(&path, WIDTH as u32, HEIGHT as u32)
                .unwrap_or_else(|_| Card { title: file_title(&path), ..Card::default() });
            if send.send(Seen { id, file, stamp, card }).is_err() {
                break;
            }
        }
    })?;
    Ok(())
}

/// The files of some kinds in a folder and those inside it, with their stamps.
pub fn list_files(folder: &Path, inside: &Path, depth: u32, kinds: &[&str], files: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(folder.join(inside)).into_iter().flatten().flatten() {
        let path = inside.join(entry.file_name());
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let full = folder.join(&path);
        if full.is_dir() {
            if depth < 4 {
                list_files(folder, &path, depth + 1, kinds, files);
            }
            continue;
        }
        let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase());
        if let (true, Some(file), Some(stamp)) =
            (kind.is_some_and(|kind| kinds.contains(&kind.as_str())), path.to_str(), stamp(&full))
        {
            files.push((file.to_owned(), stamp));
        }
    }
}

/// Changes when a file is replaced.
pub fn stamp(path: &Path) -> Option<String> {
    let file = path.metadata().ok()?;
    let changed = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}-{changed}", file.len()))
}

fn cover_file(cache: &Path, id: i64, stamp: &str) -> PathBuf {
    cache.join(format!("{id}-{stamp}.cover"))
}

/// Width and height, then grey bytes.
pub fn save_cover(path: &Path, cover: &Image) -> std::io::Result<()> {
    let mut bytes = Vec::with_capacity(8 + cover.pixels.len());
    bytes.extend((cover.width as u32).to_le_bytes());
    bytes.extend((cover.height as u32).to_le_bytes());
    bytes.extend(&cover.pixels);
    // Renaming is all or nothing, so a restart cannot leave half a cover.
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    std::fs::rename(part, path)
}

pub fn load_cover(path: &Path) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    let (size, pixels) = bytes.split_at_checked(8)?;
    let number = |at: usize| u32::from_le_bytes([size[at], size[at + 1], size[at + 2], size[at + 3]]) as usize;
    let (width, height) = (number(0), number(4));
    (width > 0 && width.checked_mul(height) == Some(pixels.len())).then(|| Image::new(width, height, pixels.to_vec()))
}
