//! What the screen shows while nobody reads: when the Kindle sleeps, is turned
//! off, or is a drive for a computer. The sleep screen is the reader's choice.

use crate::book::{Card, front, photo};
use crate::screens::{ACROSS, header, title, typed_line};
use crate::ui::{Action, EDGE, HEIGHT, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use crate::wifi::{Keys, keyboard};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;
use vid_gfx::{BLACK, Canvas, Image, Rect, SOFT, WHITE};

/// What the sleep screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// The front of the book that was read last.
    #[default]
    Cover,
    /// The reader's own pictures.
    Pictures,
    /// Whatever was on the screen.
    Page,
    /// The reader's own words.
    Words,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Cover, Kind::Pictures, Kind::Page, Kind::Words];

    pub fn from_number(number: i64) -> Kind {
        Kind::ALL.into_iter().find(|&kind| kind as i64 == number).unwrap_or_default()
    }

    fn name(self) -> &'static str {
        match self {
            Kind::Cover => "Book cover",
            Kind::Pictures => "Your pictures",
            Kind::Page => "The page you are on",
            Kind::Words => "Your words",
        }
    }
}

pub const PICTURES: [&str; 3] = ["jpg", "jpeg", "png"];
/// What is shown until the reader has typed something else.
pub const FIRST_WORDS: &str = "vid";
pub const MOST_WORDS: usize = 120;
/// How long the sleep screen waits for a picture that is not ready.
const PATIENCE: Duration = Duration::from_millis(1500);

/// The reader's choice, and the picture for the next time.
pub struct Rest {
    /// The folder with the reader's pictures.
    folder: PathBuf,
    background: fn(),
    pub kind: Kind,
    pub words: String,
    /// The one picture to show, or empty for another one each time.
    pub fixed: String,
    /// Which of them comes next.
    pub turn: usize,
    pub files: Vec<String>,
    /// None if it could not be read, or has no picture.
    ready: Option<(PathBuf, Option<Image>)>,
    coming: Option<(PathBuf, Receiver<Option<Image>>)>,
}

impl Rest {
    pub fn new(folder: PathBuf, background: fn()) -> Rest {
        // It is there to be found from a computer.
        let _ = std::fs::create_dir_all(&folder);
        let mut rest = Rest {
            folder,
            background,
            kind: Kind::default(),
            words: FIRST_WORDS.into(),
            fixed: String::new(),
            turn: 0,
            files: Vec::new(),
            ready: None,
            coming: None,
        };
        rest.look();
        rest
    }

    /// Sees which pictures there are.
    pub fn look(&mut self) {
        let files = std::fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let files = files.filter_map(|file| file.file_name().into_string().ok());
        let kind = |name: &str| Path::new(name).extension().map(|kind| kind.to_string_lossy().to_lowercase());
        self.files = files
            .filter(|name| !name.starts_with('.') && kind(name).is_some_and(|kind| PICTURES.contains(&&*kind)))
            .collect();
        self.files.sort();
    }

    /// The picture that is shown next time, by its name.
    pub fn file(&self) -> Option<&String> {
        let fixed = self.files.iter().find(|file| **file == self.fixed);
        fixed.or_else(|| self.files.get(self.turn % self.files.len().max(1)))
    }

    /// Goes through the pictures, to always show that one.
    pub fn choose(&mut self, by: i8) {
        let count = self.files.len() as i32;
        let at = self.file().and_then(|file| self.files.iter().position(|other| other == file));
        if let Some(at) = at {
            self.fixed = self.files[(at as i32 + i32::from(by)).rem_euclid(count) as usize].clone();
        }
    }

    /// The file to be drawn for the sleep screen, given the book read last.
    fn wanted(&self, book: Option<&Path>) -> Option<PathBuf> {
        match self.kind {
            Kind::Cover => book.map(Path::to_owned),
            Kind::Pictures => self.file().map(|file| self.folder.join(file)),
            Kind::Page | Kind::Words => None,
        }
    }

    /// Has the next picture made in the background; true when it is there.
    pub fn prepare(&mut self, book: Option<&Path>) -> bool {
        let mut news = false;
        if let Some((path, coming)) = &self.coming {
            match coming.try_recv() {
                Err(TryRecvError::Empty) => return false,
                image => {
                    self.ready = Some((path.clone(), image.unwrap_or_default()));
                    self.coming = None;
                    news = true;
                }
            }
        }
        let wanted = self.wanted(book);
        let Some(path) = wanted.filter(|path| self.ready.as_ref().is_none_or(|ready| ready.0 != *path)) else {
            return news;
        };
        let (send, coming) = channel();
        let (background, cover, file) = (self.background, self.kind == Kind::Cover, path.clone());
        let started = std::thread::Builder::new().name("vid-rest".into()).stack_size(4 << 20).spawn(move || {
            background();
            let (width, height) = (WIDTH as u32, HEIGHT as u32);
            let image = if cover { front(&file, width, height) } else { photo(&file, width, height).map(Some) };
            let image = image.inspect_err(|error| eprintln!("the sleep screen: {error}")).ok().flatten();
            // Nobody may be waiting any more.
            let _ = send.send(image.map(Image::for_paper));
        });
        match started {
            Ok(_) => self.coming = Some((path, coming)),
            // As if it had no picture.
            Err(_) => self.ready = Some((path, None)),
        }
        news
    }

    /// Waits a moment for the picture, because it is needed now.
    pub fn hurry(&mut self, book: Option<&Path>) {
        self.prepare(book);
        if let Some((path, coming)) = &self.coming
            && let Ok(image) = coming.recv_timeout(PATIENCE)
        {
            self.ready = Some((path.clone(), image));
            self.coming = None;
        }
    }

    /// The picture is still being made.
    pub fn waits(&self) -> bool {
        self.coming.is_some()
    }

    /// What to draw. `page` is only needed to show beforehand how it will look.
    pub fn face<'a>(&'a self, book: Option<(&Path, &'a Card)>, page: Option<&'a [u8]>) -> Face<'a> {
        let wanted = self.wanted(book.map(|book| book.0));
        let ready = self.ready.as_ref().filter(|ready| Some(&ready.0) == wanted.as_ref());
        match (self.kind, ready.and_then(|ready| ready.1.as_ref()), book) {
            (Kind::Page, ..) => Face::Page(page),
            (_, Some(image), _) => Face::Image(image),
            (Kind::Cover, None, Some((_, card))) => Face::Card(card),
            _ => Face::Words(&self.words),
        }
    }
}

/// A sleep screen.
pub enum Face<'a> {
    Image(&'a Image),
    /// A book without a picture on its front.
    Card(&'a Card),
    /// What is on the screen already, or this page.
    Page(Option<&'a [u8]>),
    Words(&'a str),
}

pub fn asleep(p: &mut Painter, face: &Face) {
    let whole = p.canvas.area();
    match face {
        Face::Page(None) => {}
        Face::Page(Some(page)) => p.canvas.pixels.copy_from_slice(page),
        Face::Image(image) => {
            p.canvas.fill(whole, WHITE);
            let left = |room: i32, size: usize| (room - size as i32) / 2;
            p.canvas.picture(image, left(WIDTH, image.width), left(HEIGHT, image.height));
        }
        Face::Card(card) => {
            p.canvas.fill(whole, WHITE);
            p.cover(card, Rect::new(186, 200, 700, 1050));
        }
        Face::Words(words) => {
            p.canvas.fill(whole, WHITE);
            let style = serif(if words.chars().count() < 24 { 96 } else { 64 });
            let step = style.size as i32 * 14 / 10;
            let lines = p.text.wrap(words, style, ACROSS, 8);
            let first = (HEIGHT - lines.len() as i32 * step) / 2;
            for (i, line) in lines.iter().enumerate() {
                p.middle(Rect::new(EDGE, first + i as i32 * step, ACROSS, step), line, style);
            }
        }
    }
    // Otherwise a page would look as if it could be turned.
    let mark = Rect::new((WIDTH - 180) / 2, HEIGHT - 92, 180, 60);
    p.canvas.round_box(mark, 30, 2, SOFT, WHITE);
    p.middle(mark, "Asleep", sans(28));
}

/// Something that stays on the screen while vid itself does not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Still {
    Computer,
    Restarting,
    Off,
    Empty,
}

pub fn still(p: &mut Painter, what: Still) {
    p.canvas.fill(p.canvas.area(), WHITE);
    let (name, more) = match what {
        Still::Computer => ("Connected to a computer", "Eject the Kindle there, or pull the cable, to go on reading."),
        Still::Restarting => ("Restarting", "This takes about a minute."),
        Still::Off => ("Turned off", "Press the button to start again."),
        Still::Empty => ("The battery is empty", "Connect the Kindle to its charger."),
    };
    p.middle(Rect::new(0, 600, WIDTH, 100), name, serif(72));
    p.middle(Rect::new(0, 710, WIDTH, 60), more, soft(sans(32)));
}

/// What the power button offers when it is held.
pub fn power(p: &mut Painter) {
    let rows = [("Sleep", Action::Sleep), ("Restart", Action::Restart), ("Turn off", Action::TurnOff)];
    let (wide, tall) = (640, 132);
    let area = Rect::new((WIDTH - wide) / 2, (HEIGHT - 3 * tall) / 2, wide, 3 * tall);
    p.canvas.round_box(area, 2 * ROUND, 4, BLACK, WHITE);
    p.touch.clear();
    p.on(p.canvas.area(), Action::Close);
    for (i, (name, action)) in rows.into_iter().enumerate() {
        let row = Rect::new(area.x, area.y + i as i32 * tall, wide, tall);
        if i > 0 {
            p.line(row.x + 48, row.y, wide - 96);
        }
        p.middle(row, name, serif(48));
        p.on(row, action);
    }
}

/// The screen for choosing the sleep screen, with a small picture of it.
pub fn choices(p: &mut Painter, rest: &Rest, book: Option<(&Path, &Card)>, page: Option<&[u8]>) {
    header(p, "Settings", Action::Settings);
    title(p, "Sleep screen", "");
    let mut y = 256;
    for kind in Kind::ALL {
        let row = Rect::new(EDGE, y, ACROSS, TOUCH);
        p.line(row.x, row.y, row.w);
        p.left(row.x, row.y + 66, kind.name(), sans(36));
        if kind == rest.kind {
            p.tick(row.right() - 40, row.y + 38);
        }
        p.on(row, Action::SleepScreen(kind));
        y += TOUCH;
    }
    p.line(EDGE, y, ACROSS);

    let (w, h) = (464, 627);
    let shown = Rect::new(EDGE, y + 44, w, h);
    let mut whole = Canvas::new(WIDTH, HEIGHT);
    whole.dark = p.canvas.dark;
    asleep(&mut Painter::new(&mut whole, p.text), &rest.face(book, page));
    let small = Image::new(WIDTH as usize, HEIGHT as usize, whole.pixels).fitted(w as usize, h as usize);
    p.canvas.put(&small, shown.x, shown.y);
    p.canvas.trim(shown, ROUND, WHITE);
    p.canvas.outline(shown, ROUND, 2, 0, SOFT);

    let (x, room) = (shown.right() + 48, ACROSS - w - 48);
    let say = |p: &mut Painter, y: i32, text: &str| p.block((x, y), room, 7, text, soft(sans(30)), 44);
    let first = shown.y + 32;
    match rest.kind {
        Kind::Cover => {
            let text = if rest.waits() { "Getting the cover\u{2026}" } else { "The front of the book you read last." };
            say(p, first, text);
        }
        Kind::Page => {
            say(p, first, "What you were reading stays on the screen, with a small mark.");
        }
        Kind::Words => {
            say(p, first, "Your own words, in large letters.");
            p.button(Rect::new(x, shown.bottom() - TOUCH, room, TOUCH), "Change the words", true, Action::TypeWords);
        }
        Kind::Pictures if rest.files.is_empty() => {
            let text = "Copy pictures (JPG or PNG) from a computer into the folder vid/vid-sleep on the Kindle.";
            say(p, first, text);
        }
        Kind::Pictures => {
            let each = !rest.files.contains(&rest.fixed);
            let (many, file) = (rest.files.len(), rest.file().map_or("", String::as_str));
            let text = if each { "Another picture each time. This one is next." } else { "Always this picture." };
            let y = say(p, first, text);
            p.short(x, y + 16, room, file, sans(30));
            if rest.waits() {
                p.left(x, y + 72, "Getting it ready\u{2026}", soft(sans(28)));
            }
            if many > 1 {
                let half = (room - 16) / 2;
                let y = shown.bottom() - 2 * TOUCH - 12;
                for (x, left) in [(x, true), (x + half + 16, false)] {
                    let area = Rect::new(x, y, half, TOUCH);
                    p.canvas.round_box(area.inset(5), ROUND, 2, SOFT, WHITE);
                    p.arrow(area.x + area.w / 2 - 10, area.y + 35, 34, left);
                    p.on(area, Action::SleepPicture(if left { -1 } else { 1 }));
                }
                let row = Rect::new(x, shown.bottom() - TOUCH, room, TOUCH);
                p.button(row, "Another each time", each, Action::EveryPicture);
            }
        }
    }
}

/// Typing the words for the sleep screen.
pub fn type_words(p: &mut Painter, words: &str, keys: Keys) {
    header(p, "Sleep screen", Action::SleepScreens);
    title(p, "Your words", "");
    typed_line(p, words, serif(50));
    p.left(EDGE, 460, "They are shown while the Kindle sleeps.", soft(sans(30)));
    keyboard(p, keys, ("Save", Action::SaveWords));
}
