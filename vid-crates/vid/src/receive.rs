//! Receives books and articles from phones and computers in the same Wi-Fi, with
//! the LocalSend app there. See [`vid_sync::nearby`].

use crate::app::Setup;
use crate::articles::KINDS as ARTICLES;
use crate::import::{Arrived, about};
use crate::library::main_button;
use crate::screens::{ACROSS, header, title};
use crate::shelf::{Format, KINDS};
use crate::storage::size;
use crate::ui::{Action, BAR, EDGE, Painter, TOUCH, WIDTH, off, sans, serif, soft};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};
use vid_gfx::Rect;
use vid_sync::nearby::{self, Nearby, Offered, Standing};

/// What the machine needs for it.
#[derive(Clone, Copy)]
pub struct Door {
    /// How others see this machine.
    pub name: &'static str,
    pub port: u16,
    /// Lets others in, or no longer.
    pub open: fn(bool) -> Result<(), String>,
}

/// The screen goes away when nothing has come for this long, so that a
/// forgotten Kindle can sleep.
const FORGOTTEN: Duration = Duration::from_secs(600);
/// The bar for what is coming does not move more often.
const CALM: Duration = Duration::from_millis(1500);

pub struct Receive {
    door: Option<Door>,
    books: PathBuf,
    articles: PathBuf,
    id: PathBuf,
    disk: crate::storage::Disk,
    background: fn(),
    open: Option<(Nearby, Receiver<Arrived>)>,
    /// Why it is not open.
    pub trouble: Option<String>,
    /// As it is on the screen.
    pub standing: Standing,
    shown: Instant,
    address: String,
    /// What has come, the newest first: its file, its title, and if it is an article.
    pub here: Vec<(String, String, bool)>,
}

/// What has happened since the last look.
#[derive(Default)]
pub struct News {
    pub changed: bool,
    pub arrived: Vec<Arrived>,
    pub said: Option<String>,
    /// Nobody has used it for a long time.
    pub forgotten: bool,
}

/// The kind of file it is: true for an article, false for a book.
fn is_article(name: &str) -> Option<bool> {
    let kind = Path::new(name).extension()?.to_str()?.to_lowercase();
    KINDS.contains(&kind.as_str()).then(|| ARTICLES.contains(&kind.as_str()))
}

impl Receive {
    pub fn new(setup: &Setup) -> Receive {
        Receive {
            door: setup.receive,
            books: setup.books.clone(),
            articles: setup.articles.clone(),
            id: setup.data.join("vid-nearby.txt"),
            disk: setup.disk,
            background: setup.background,
            open: None,
            trouble: None,
            standing: Standing::Waiting,
            shown: Instant::now(),
            address: String::new(),
            here: Vec::new(),
        }
    }

    /// Whether this machine can do it at all.
    pub fn is_here(&self) -> bool {
        self.door.is_some()
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Something is coming, or somebody waits for an answer.
    pub fn is_busy(&self) -> bool {
        self.open.as_ref().is_some_and(|(nearby, _)| nearby.standing() != Standing::Waiting)
    }

    pub fn port(&self) -> Option<u16> {
        self.open.as_ref().map(|(nearby, _)| nearby.port())
    }

    pub fn start(&mut self) {
        let Some(door) = self.door.filter(|_| self.open.is_none()) else { return };
        self.trouble = None;
        self.standing = Standing::Waiting;
        self.address = match nearby::own_address() {
            Some(address) => address.to_string(),
            None => {
                self.trouble = Some("The Kindle is not in a Wi-Fi network.".into());
                return;
            }
        };
        let (send, arrived) = channel();
        let send = Mutex::new(send);
        let (books, articles) = (self.books.clone(), self.articles.clone());
        let (disk, room) = (self.disk, self.books.clone());
        let opened = Nearby::open(nearby::Setup {
            name: door.name.into(),
            port: door.port,
            id: self.id.clone(),
            place: Box::new(move |name| {
                is_article(name).map(|article| if article { articles.clone() } else { books.clone() })
            }),
            took: Box::new(move |path| {
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let article = is_article(&file) == Some(true);
                let (title, site) = if article { about(path) } else { Default::default() };
                if let Ok(send) = send.lock() {
                    let _ = send.send(Arrived { article, file, title, site });
                }
            }),
            room: Box::new(move || disk(&room).map(|(free, _)| free)),
            door: door.open,
            background: self.background,
        });
        match opened {
            Ok(nearby) => self.open = Some((nearby, arrived)),
            Err(error) => {
                eprintln!("nearby: {error}");
                self.trouble = Some("Receiving could not be started.".into());
            }
        }
    }

    /// Nobody can send anything from now on.
    pub fn end(&mut self) {
        self.open = None;
        self.standing = Standing::Waiting;
    }

    pub fn answer(&mut self, yes: bool) {
        if let Some((nearby, _)) = &self.open {
            nearby.answer(yes);
            self.standing = Standing::Waiting;
        }
    }

    /// Ends what is coming.
    pub fn stop(&mut self) {
        if let Some((nearby, _)) = &self.open {
            nearby.stop();
            self.standing = Standing::Waiting;
        }
    }

    pub fn look(&mut self, now: Instant) -> News {
        let mut news = News::default();
        let Some((nearby, arrived)) = &self.open else { return news };
        news.arrived = arrived.try_iter().collect();
        news.said = nearby.said();
        news.forgotten = nearby.quiet() > FORGOTTEN;
        let standing = nearby.standing();
        // Only a little more of the same.
        let more = matches!((&standing, &self.standing),
            (Standing::Coming { .. }, Standing::Coming { .. }) if now.duration_since(self.shown) < CALM);
        if standing != self.standing && !more {
            (self.standing, self.shown, news.changed) = (standing, now, true);
        }
        for arrived in &news.arrived {
            let file = Path::new(&arrived.file);
            let title = if arrived.title.is_empty() { crate::book::file_title(file) } else { arrived.title.clone() };
            self.here.retain(|(file, _, article)| (file, *article) != (&arrived.file, arrived.article));
            self.here.insert(0, (arrived.file.clone(), title, arrived.article));
            news.changed = true;
        }
        news
    }
}

/// Files of an offer that are named.
const NAMED: usize = 6;
/// Lines of what has come.
const LINES: usize = 5;

pub fn screen(p: &mut Painter, receive: &Receive, (back, action): (&str, Action), wifi: bool) {
    header(p, back, action);
    title(p, "Receive", "");
    if let Some(trouble) = &receive.trouble {
        p.block((EDGE, 340), ACROSS, 3, trouble, serif(44), 60);
        if wifi {
            main_button(p, 480, "Wi-Fi", Action::Wifi);
        }
        return;
    }
    match &receive.standing {
        Standing::Waiting => {
            let name = receive.door.map_or("", |door| door.name);
            p.left(EDGE, 330, "Open LocalSend on a phone or computer", serif(42));
            let end = p.left(EDGE, 388, "in the same Wi-Fi, and send to ", serif(42));
            p.left(EDGE + end, 388, name, serif(42));
            p.canvas.fill(Rect::new(EDGE + end, 398, p.text.width(name, serif(42)), 3), vid_gfx::BLACK);
            p.left(EDGE, 454, &format!("Books and articles. This Kindle is {}", receive.address), soft(sans(30)));
            let mut y = 560;
            if receive.here.is_empty() {
                return;
            }
            p.left(EDGE, y, "Here now", soft(sans(32)));
            y += 34;
            for (i, (_, title, article)) in receive.here.iter().take(LINES).enumerate() {
                p.line(EDGE, y, ACROSS);
                let area = Rect::new(EDGE, y, ACROSS, 128);
                p.short(EDGE, y + 60, ACROSS - 160, title, serif(42));
                p.short(EDGE, y + 102, ACROSS - 160, if *article { "Article" } else { "Book" }, soft(sans(28)));
                p.right(WIDTH - EDGE, y + 78, "Open", sans(36));
                p.on(area, Action::Arrived(i));
                y += 128;
            }
        }
        Standing::Asked { from, files } => {
            let count = files.iter().filter(|file| file.wanted).count();
            let what = if count == 1 { "a file".into() } else { format!("{count} files") };
            let y = p.block(
                (EDGE, 330),
                ACROSS,
                3,
                &format!("\u{201c}{from}\u{201d} wants to send {what}."),
                serif(48),
                62,
            );
            let y = offered(p, y + 10, files);
            let half = (ACROSS - 24) / 2;
            p.button(Rect::new(EDGE - 5, y + 30, half + 10, TOUCH + 10), "Accept", true, Action::Take(true));
            p.button(Rect::new(EDGE + half + 19, y + 30, half + 10, TOUCH + 10), "Decline", false, Action::Take(false));
        }
        Standing::Coming { from, file, done, all, percent } => {
            p.short(EDGE, 330, ACROSS, &format!("From \u{201c}{from}\u{201d}"), serif(44));
            p.progress(EDGE, 390, ACROSS, f32::from(*percent) / 100.0);
            p.short(EDGE, 454, ACROSS - 260, file, soft(sans(30)));
            p.right(WIDTH - EDGE, 454, &format!("{done} of {all}"), soft(sans(30)));
            p.button(Rect::new(EDGE - 5, 520, 260, TOUCH + 10), "Stop", false, Action::StopReceiving);
        }
    }
}

/// The files of an offer. Returns where they end.
fn offered(p: &mut Painter, top: i32, files: &[Offered]) -> i32 {
    let mut y = top;
    for file in files.iter().take(NAMED) {
        p.line(EDGE, y, ACROSS);
        let (name, detail) = if file.wanted { (serif(40), soft(sans(30))) } else { (off(serif(40)), off(sans(30))) };
        let kind = Format::of(&file.name).map_or("", Format::name);
        let about = if file.wanted { format!("{kind}, {}", size(file.size)) } else { "Cannot be opened".into() };
        let wide = p.text.width(&about, detail);
        p.short(EDGE, y + 62, ACROSS - wide - 40, &file.name, name);
        p.right(WIDTH - EDGE, y + 62, &about, detail);
        y += 100;
    }
    p.line(EDGE, y, ACROSS);
    if files.len() > NAMED {
        p.left(EDGE, y + 50, &format!("and {} more", files.len() - NAMED), soft(sans(30)));
        y += 70;
    }
    debug_assert!(y + 160 < BAR);
    y
}
