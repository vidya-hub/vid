//! The pieces every screen is built from.

use crate::book::Card;
use crate::motif;
use std::hash::{DefaultHasher, Hash, Hasher};
use vid_gfx::{BLACK, Canvas, Font, Image, LINE, Rect, SOFT, Style, TRACK, Type, WHITE};

pub const WIDTH: i32 = 1072;
pub const HEIGHT: i32 = 1448;
/// Space at the left and right of every screen.
pub const EDGE: i32 = 72;
/// The smallest height that is easy to hit with a thumb, about 9 mm.
pub const TOUCH: i32 = 104;
/// Where the bar at the bottom starts, on the screens that have it.
pub const BAR: i32 = HEIGHT - 124;
/// How round boxes, buttons and panels are.
pub const ROUND: i32 = 22;
/// Where the keyboard starts when it is showing.
pub const KEYBOARD: i32 = 906;

pub const fn serif(size: i32) -> Style {
    Style { font: Font::Serif, size: size as f32, grey: BLACK }
}

pub const fn sans(size: i32) -> Style {
    Style { font: Font::Sans, size: size as f32, grey: BLACK }
}

pub const fn soft(style: Style) -> Style {
    Style { grey: SOFT, ..style }
}

/// For things that are switched off.
pub const fn off(style: Style) -> Style {
    Style { grey: LINE, ..style }
}

/// What a touch asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open the book at this place in the list.
    Open(usize),
    Home,
    /// The part of the Library that was shown last.
    Library,
    /// Its books. The other parts are the articles and the notes.
    Books,
    /// The order and the filters of the Library, or away with them again.
    Popup(crate::shelf::Popup),
    Sort(crate::shelf::Sort),
    /// Covers side by side, or one in a line.
    Grid(bool),
    /// Only those the reader is that far with, or all.
    Stage(Option<crate::screens::Stage>),
    /// Only one format, or all.
    Format(Option<crate::shelf::Format>),
    /// No filter any more.
    Unfilter,
    SortNotes(crate::shelf::NoteSort),
    /// Only the notes from one book, or all.
    NotesOf(Option<i64>),
    /// The places books can come from.
    Import,
    /// Let phones and computers in the same Wi-Fi send files.
    Receive,
    /// Yes or no to what somebody wants to send.
    Take(bool),
    StopReceiving,
    /// Open what has come, at this place in the list.
    Arrived(usize),
    /// Folders on the drive.
    Folders,
    /// One of them.
    Folder(usize),
    /// Bring in a file from the folder that is shown, or open it.
    File(usize),
    AllFiles,
    /// A free library.
    Shop(crate::sources::Source),
    /// Bring in one of its books, or open it.
    Offer(usize),
    Notes,
    Settings,
    /// The panel with the switches comes or goes.
    Panel(bool),
    /// The networks around.
    Wifi,
    TurnWifi(bool),
    FindNetworks,
    /// Join the network at this place in the list.
    Network(usize),
    AboutNetwork(usize),
    /// Join the one that is asked about, or whose password was typed.
    Join,
    ForgetNetwork,
    /// Other signs on the keyboard.
    Keys(crate::wifi::Keys),
    /// To the screen from before.
    Back,
    /// The saved articles, as covers.
    Articles,
    /// The places articles can come from.
    ImportArticles,
    /// Everything on the reader's server.
    GetAll,
    /// Type the address of a page of the internet.
    TypePage,
    GetPage,
    /// The apps: everything that is not reading.
    Tools,
    /// Typing commands: run what is typed, stop it, bring back an earlier one, forget
    /// what was said, and show all of it without the keyboard.
    Terminal,
    Run,
    StopCommand,
    Again,
    ClearOutput,
    AllOutput(bool),
    /// What takes the room on the drive.
    Storage,
    /// Something that was found among everything, and back to all of it.
    Result(usize),
    Results,
    /// Search inside books and articles, or for their names.
    Inside(bool),
    /// Look for a new version now, get the one that is there, or start it.
    Update,
    /// Delete what vid can make again.
    ClearSpare,
    /// Delete a file that is listed there, or all articles that were finished. Asks first.
    DeleteListed(usize),
    DeleteFinished,
    /// Yes, delete it.
    Delete,
    /// Something while Home is being arranged.
    Arrange(crate::home::Tap),
    /// Open or fetch the article that was offered at the end of the last one.
    NextArticle,
    Tailscale,
    /// Type a key for Tailscale.
    TypeKey,
    /// Capitals on the keyboard, or small letters again.
    Shift,
    /// Go on typing at this letter.
    Caret(usize),
    /// Use Tailscale, or never start it.
    Switch,
    /// Type the address of the reader's server.
    TypeServer,
    SaveServer,
    /// Use the key that was typed.
    SignIn,
    /// Use the key that came over USB.
    SignInFromFile,
    /// Has to be tapped twice.
    SignOut,
    /// See whether the server answers.
    Try,
    /// Open or fetch the article at this place in the list.
    Article(usize),
    NextPage,
    PageBack,
    Menu,
    Contents,
    /// The list of bookmarks, beside the contents.
    Bookmarks,
    /// Set or remove a bookmark on this page.
    Bookmark,
    /// Back to the page being read.
    Page,
    /// Go to a line of the contents, a bookmark or something found.
    Line(usize),
    /// Go where a link on the page leads, by its number.
    Link(usize),
    /// Back to where the last link was.
    LinkBack,
    /// Save the page of the internet a link leads to.
    GetLink,
    /// Remove the highlight whose handles are shown.
    Remove,
    /// Keep it, and put the handles away.
    Keep,
    /// Close the message on the screen.
    Close,
    NextChapter,
    ChapterBack,
    /// Jump to where the finger is along the bar.
    Seek,
    /// Start searching, or go on typing.
    Search,
    /// Search the words of the open book.
    Find,
    Key(char),
    Erase,
    /// Empty the search box, or leave the search if it is empty.
    Clear,
    /// Leave the search.
    Leave,
    /// Put the keyboard away and keep the results.
    Done,
    /// Open the place a note was made.
    Note(usize),
    TextSize,
    LineSpace,
    Margins,
    /// The time here is another one.
    Zone(i8),
    /// A page of Settings.
    Group(crate::settings::Group),
    /// The light, as bright as the place in its bar.
    LightAt,
    /// White on black, or black on white.
    Dark(bool),
    /// Whether vid starts by itself.
    Alone,
    TurnAlone,
    /// Sleep, restart or turn off.
    Power,
    Sleep,
    Restart,
    TurnOff,
    /// Choose what is shown while the Kindle sleeps.
    SleepScreens,
    SleepScreen(crate::rest::Kind),
    /// Always show the picture before or after this one.
    SleepPicture(i8),
    /// Another picture each time.
    EveryPicture,
    /// Type the words for the sleep screen.
    TypeWords,
    SaveWords,
}

pub struct Painter<'a> {
    pub canvas: &'a mut Canvas,
    pub text: &'a mut Type,
    /// Later entries lie on top of earlier ones.
    pub touch: Vec<(Rect, Action)>,
}

impl<'a> Painter<'a> {
    pub fn new(canvas: &'a mut Canvas, text: &'a mut Type) -> Painter<'a> {
        Painter { canvas, text, touch: Vec::new() }
    }

    pub fn on(&mut self, area: Rect, action: Action) {
        self.touch.push((area, action));
    }

    pub fn left(&mut self, x: i32, y: i32, text: &str, style: Style) -> i32 {
        self.text.draw(self.canvas, x, y, text, style)
    }

    pub fn right(&mut self, x: i32, y: i32, text: &str, style: Style) {
        let width = self.text.width(text, style);
        self.text.draw(self.canvas, x - width, y, text, style);
    }

    pub fn middle(&mut self, area: Rect, text: &str, style: Style) {
        let width = self.text.width(text, style);
        let x = area.x + (area.w - width) / 2;
        // Capitals are about 0.7 of the size, so this centres them.
        let y = area.y + area.h / 2 + (style.size * 0.35) as i32;
        self.text.draw(self.canvas, x, y, text, style);
    }

    /// One line, cut to fit.
    pub fn short(&mut self, x: i32, y: i32, width: i32, text: &str, style: Style) {
        let text = self.text.shorten(text, style, width);
        self.left(x, y, &text, style);
    }

    /// Several lines; returns the baseline below the last one.
    pub fn block(&mut self, at: (i32, i32), width: i32, most: usize, text: &str, style: Style, step: i32) -> i32 {
        let lines = self.text.wrap(text, style, width, most);
        for (i, line) in lines.iter().enumerate() {
            self.left(at.0, at.1 + i as i32 * step, line, style);
        }
        at.1 + lines.len() as i32 * step
    }

    /// Text in several styles, flowing over at most `most` lines. Runs touch
    /// unless there is a space at the end of one or the start of the next.
    pub fn passage(&mut self, at: (i32, i32), width: i32, most: i32, runs: &[(&str, Style)], step: i32) {
        let (mut x, mut line) = (0, 0);
        let mut gap = false;
        for &(text, style) in runs {
            let space = self.text.width("a a", style) - self.text.width("aa", style);
            gap |= text.starts_with(char::is_whitespace);
            for word in text.split_whitespace() {
                x += if std::mem::replace(&mut gap, true) && x > 0 { space } else { 0 };
                let wide = self.text.width(word, style);
                if x > 0 && x + wide > width {
                    (x, line) = (0, line + 1);
                }
                if line == most {
                    return;
                }
                self.short(at.0 + x, at.1 + line * step, width, word, style);
                x += wide;
            }
            gap = text.ends_with(char::is_whitespace);
        }
    }

    pub fn line(&mut self, x: i32, y: i32, width: i32) {
        self.canvas.fill(Rect::new(x, y, width, 2), LINE);
    }

    /// A bar filled to `part`, from 0 to 1.
    pub fn progress(&mut self, x: i32, y: i32, width: i32, part: f32) {
        // The dark greys of the screen are closer to each other than the light ones.
        self.canvas.round(Rect::new(x, y, width, 8), 4, if self.canvas.dark { LINE } else { TRACK });
        let done = (width as f32 * part.clamp(0.0, 1.0)) as i32;
        if done > 0 {
            self.canvas.round(Rect::new(x, y, done.max(8), 8), 4, BLACK);
        }
    }

    /// Two choices side by side, joined. Black fills the one in use.
    pub fn either(&mut self, right: i32, middle: i32, names: [(&str, Action); 2], first: bool) {
        let half = Rect::new(right - 320, middle - 34, 160, 68);
        self.canvas.round_box(Rect { w: 2 * half.w, ..half }, 20, 3, BLACK, WHITE);
        let used = if first { half } else { Rect { x: half.right(), ..half } };
        self.canvas.round(used, 20, BLACK);
        // Square where the halves meet.
        let seam = if first { half.right() - 20 } else { half.right() };
        self.canvas.fill(Rect::new(seam, used.y, 20, used.h), BLACK);
        for (i, (name, action)) in names.into_iter().enumerate() {
            let area = Rect { x: half.x + i as i32 * half.w, ..half };
            let grey = if first == (i == 0) { WHITE } else { BLACK };
            self.middle(area, name, Style { grey, ..sans(32) });
            self.on(Rect { y: middle - TOUCH / 2, h: TOUCH, ..area }, action);
        }
    }

    /// Where the reader is in a list, as a thin line beside it. A finger turns the
    /// pages, so nothing here can be tapped: the actions only say which way it goes.
    pub fn rail(&mut self, (x, top, bottom): (i32, i32, i32), page: usize, pages: usize, turn: [Action; 2]) {
        if pages < 2 {
            return;
        }
        let page = page.min(pages - 1);
        let (room, pages) = (bottom - top, pages as i32);
        let tall = (room / pages).max(48);
        let y = top + (room - tall) * page as i32 / (pages - 1);
        self.canvas.round(Rect::new(x, y, 5, tall), 2, LINE);
        let [back, forward] = turn;
        if page > 0 {
            self.on(Rect::default(), back);
        }
        if page as i32 + 1 < pages {
            self.on(Rect::default(), forward);
        }
    }

    /// An arrow head pointing left or right, `size` high.
    pub fn arrow(&mut self, x: i32, y: i32, size: i32, left: bool) {
        let (x, y, h) = (x as f32, y as f32, size as f32);
        let (w, thick) = (h * 0.5, h * 0.1);
        let place = |dx: f32, dy: f32| (if left { x + dx } else { x + w + thick - dx }, y + dy);
        let corners = [
            place(w, 0.0),
            place(w + thick, thick),
            place(2.0 * thick, h / 2.0),
            place(w + thick, h - thick),
            place(w, h),
            place(0.0, h / 2.0),
        ];
        self.canvas.shape(&corners, BLACK);
    }

    pub fn bookmark(&mut self, x: i32, y: i32, set: bool) {
        let flag = |inset: f32| {
            let (left, right) = (x as f32 + inset, x as f32 + 34.0 - inset);
            let (top, bottom) = (y as f32 + inset, y as f32 + 48.0 - inset * 2.2);
            [(left, top), (right, top), (right, bottom), ((left + right) / 2.0, bottom - 12.0), (left, bottom)]
        };
        self.canvas.shape(&flag(0.0), BLACK);
        if !set {
            self.canvas.shape(&flag(4.0), WHITE);
        }
    }

    /// A magnifying glass, 42 across.
    pub fn glass(&mut self, x: i32, y: i32) {
        let circle = |radius: f32| -> Vec<(f32, f32)> {
            let turn = |i| i as f32 * std::f32::consts::TAU / 48.0;
            let around = |angle: f32| (x as f32 + 16.0 + radius * angle.cos(), y as f32 + 16.0 + radius * angle.sin());
            (0..48).map(|i| around(turn(i))).collect()
        };
        self.canvas.shape(&circle(16.0), BLACK);
        self.canvas.shape(&circle(12.0), WHITE);
        let (x, y) = (x as f32, y as f32);
        self.canvas
            .shape(&[(x + 28.0, y + 25.0), (x + 42.0, y + 39.0), (x + 39.0, y + 42.0), (x + 25.0, y + 28.0)], BLACK);
    }

    /// The box showing what has been typed.
    pub fn search_box(&mut self, area: Rect, typed: &str, hint: &str, typing: bool) {
        self.canvas.round_box(area, ROUND, 3, BLACK, WHITE);
        self.glass(area.x + 26, area.y + area.h / 2 - 21);
        let (x, y) = (area.x + 92, area.y + area.h / 2 + 15);
        self.on(area, Action::Search);
        let mut end = x;
        if typed.is_empty() {
            self.left(x + 12, y, hint, soft(serif(42)));
        } else {
            // While typing, the end of long text matters more than its start.
            let room = area.w - 92 - TOUCH - 20;
            let starts = typed.char_indices().map(|(at, _)| &typed[at..]);
            let shown =
                starts.into_iter().find(|text| self.text.width(text, serif(42)) <= room).unwrap_or_default().to_owned();
            end += self.left(x, y, &shown, serif(42)) + 6;
        }
        if typing {
            self.canvas.fill(Rect::new(end - 2, area.y + area.h / 2 - 27, 4, 54), BLACK);
        }
        let clear = Rect::new(area.right() - TOUCH, area.y, TOUCH, area.h);
        self.cross(clear.x + clear.w / 2, clear.y + clear.h / 2, 14.0);
        self.on(clear, Action::Clear);
    }

    pub fn cross(&mut self, x: i32, y: i32, arm: f32) {
        let (x, y, t) = (x as f32, y as f32, if arm < 12.0 { 1.3 } else { 2.0 });
        for flip in [1.0, -1.0] {
            let at = |dx: f32, dy: f32| (x + dx * flip, y + dy);
            self.canvas.shape(
                &[at(-arm - t, -arm + t), at(-arm + t, -arm - t), at(arm + t, arm - t), at(arm - t, arm + t)],
                BLACK,
            );
        }
    }

    /// A tick, 34 wide.
    pub fn tick(&mut self, x: i32, y: i32) {
        let at = |dx: f32, dy: f32| (x as f32 + dx, y as f32 + dy);
        let corners = [at(0.0, 14.0), at(3.0, 11.0), at(12.0, 20.0), at(31.0, 1.0), at(34.0, 4.0), at(12.0, 26.0)];
        self.canvas.shape(&corners, BLACK);
    }

    /// An arrow head pointing up or down, 30 wide.
    pub fn fold(&mut self, x: i32, y: i32, up: bool) {
        let at = |dx: f32, dy: f32| (x as f32 + dx, y as f32 + if up { 17.0 - dy } else { dy });
        let corners = [at(0.0, 3.0), at(3.0, 0.0), at(15.0, 12.0), at(27.0, 0.0), at(30.0, 3.0), at(15.0, 17.0)];
        self.canvas.shape(&corners, BLACK);
    }

    /// Four tiles around a point.
    pub fn tiles(&mut self, x: i32, y: i32, grey: u8) {
        for (dx, dy) in [(-15, -15), (2, -15), (-15, 2), (2, 2)] {
            self.canvas.round(Rect::new(x + dx, y + dy, 13, 13), 3, grey);
        }
    }

    /// Three lines of a list around a point.
    pub fn lines(&mut self, x: i32, y: i32, grey: u8) {
        for dy in [-13, -2, 9] {
            self.canvas.round(Rect::new(x - 17, y + dy, 5, 5), 2, grey);
            self.canvas.round(Rect::new(x - 8, y + dy, 26, 5), 2, grey);
        }
    }

    /// An open book around a point.
    pub fn book(&mut self, x: i32, y: i32, grey: u8) {
        for side in [-1.0, 1.0] {
            let at = |dx: f32, dy: f32| (x as f32 + side * dx, y as f32 + dy);
            let mut page =
                [at(2.5, -12.0), at(11.0, -18.0), at(26.0, -18.0), at(26.0, 13.0), at(11.0, 13.0), at(2.5, 19.0)];
            if side < 0.0 {
                page.reverse();
            }
            self.canvas.shape(&page, grey);
        }
    }

    /// The lines of a page around a point.
    pub fn words(&mut self, x: i32, y: i32, grey: u8) {
        for (dy, wide) in [(-19, 46), (-8, 46), (3, 46), (14, 26)] {
            self.canvas.round(Rect::new(x - 23, y + dy, wide, 5), 2, grey);
        }
    }

    /// Lines that get shorter, the sign for order and filter, around a point.
    pub fn funnel(&mut self, x: i32, y: i32, grey: u8) {
        for (dy, half) in [(-14, 20), (-2, 13), (10, 6)] {
            self.canvas.round(Rect::new(x - half, y + dy, 2 * half, 4), 2, grey);
        }
    }

    /// A plus around a point.
    pub fn plus(&mut self, x: i32, y: i32, arm: i32) {
        self.canvas.fill(Rect::new(x - arm, y - 2, 2 * arm, 4), BLACK);
        self.canvas.fill(Rect::new(x - 2, y - arm, 4, 2 * arm), BLACK);
    }

    /// An arrow that turns back, around a point.
    pub fn undo(&mut self, x: i32, y: i32, arm: i32) {
        let (x, y, r) = (x as f32, y as f32 + 3.0, arm as f32 - 3.0);
        // From below on the left, around the right, to the top.
        let turn = |r: f32| {
            (0..=24).map(move |i| {
                let angle = (135.0 - 225.0 * i as f32 / 24.0).to_radians();
                (x + r * angle.cos(), y + r * angle.sin())
            })
        };
        let ring: Vec<(f32, f32)> = turn(r + 2.0).chain(turn(r - 2.0).rev()).collect();
        self.canvas.shape(&ring, BLACK);
        self.canvas.shape(&[(x - 14.0, y - r), (x + 1.0, y - r - 10.0), (x + 1.0, y - r + 10.0)], BLACK);
    }

    /// A panel sliding in from the top or bottom, rounded on its open side.
    pub fn sheet(&mut self, area: Rect) {
        let bend = 2 * ROUND;
        // The far side is drawn off the screen, where its corners do not show.
        let whole = if area.y == 0 {
            Rect::new(-3, -2 * bend, area.w + 6, area.h + 2 * bend)
        } else {
            Rect::new(-3, area.y, area.w + 6, area.h + 2 * bend)
        };
        self.canvas.round_box(whole, bend, 3, BLACK, WHITE);
    }

    /// The keyboard for keys and addresses. Letters that look alike elsewhere,
    /// such as I and l, differ in this font. `signs` stand beside the button
    /// that ends the typing.
    pub fn key_keyboard(&mut self, shift: Option<bool>, signs: &str, (done, action): (&str, Action)) {
        let capitals = shift.unwrap_or(false);
        self.sheet(Rect::new(0, KEYBOARD, WIDTH, HEIGHT - KEYBOARD));
        let (wide, tall) = (WIDTH / 10, (HEIGHT - KEYBOARD - 8) / 5);
        let row = |i: i32| KEYBOARD + 6 + i * tall;
        let rows = [("1234567890", 0), ("qwertyuiop", 0), ("asdfghjkl-", 0), ("zxcvbnm", wide + wide / 2)];
        for (i, (keys, from)) in rows.into_iter().enumerate() {
            for (j, key) in keys.chars().enumerate() {
                let key = if capitals { key.to_ascii_uppercase() } else { key };
                let area = Rect::new(1 + from + j as i32 * wide, row(i as i32), wide, tall);
                self.middle(area, key.encode_utf8(&mut [0; 4]), serif(48));
                self.on(area, Action::Key(key));
            }
        }
        // Not everything that is typed has capitals.
        if shift.is_some() {
            let shift = Rect::new(1, row(3), wide + wide / 2, tall);
            let shown = Rect::new(shift.x + 10, shift.y + 12, shift.w - 20, shift.h - 24);
            if capitals {
                self.canvas.round(shown, ROUND, BLACK);
            } else {
                self.canvas.round_box(shown, ROUND, 2, SOFT, WHITE);
            }
            self.middle(shown, "Aa", Style { grey: if capitals { WHITE } else { BLACK }, ..serif(40) });
            self.on(shift, Action::Shift);
        }
        let from = 1 + wide + wide / 2 + 7 * wide;
        let erase = Rect::new(from, row(3), WIDTH - from - 1, tall);
        self.arrow(erase.x + 44, erase.y + tall / 2 - 17, 34, true);
        self.canvas.fill(Rect::new(erase.x + 48, erase.y + tall / 2 - 2, 60, 4), BLACK);
        self.on(erase, Action::Erase);
        let mut from = EDGE;
        for sign in signs.chars() {
            let area = Rect::new(from, row(4), 140, tall);
            self.canvas.round_box(Rect::new(area.x, area.y + 8, 124, tall - 16), ROUND, 2, SOFT, WHITE);
            self.middle(Rect { w: 124, ..area }, sign.encode_utf8(&mut [0; 4]), serif(56));
            self.on(area, Action::Key(sign));
            from += 140;
        }
        let go = Rect::new(from, row(4), WIDTH - EDGE - from, tall);
        self.canvas.round(Rect::new(go.x, go.y + 8, go.w, go.h - 16), ROUND, BLACK);
        self.middle(go, done, Style { grey: WHITE, ..sans(38) });
        self.on(go, action);
    }

    /// Letters and numbers along the bottom. No capitals: search ignores them.
    pub fn keyboard(&mut self) {
        self.sheet(Rect::new(0, KEYBOARD, WIDTH, HEIGHT - KEYBOARD));
        let (wide, tall) = (WIDTH / 10, (HEIGHT - KEYBOARD - 8) / 5);
        let row = |i: i32| KEYBOARD + 6 + i * tall;
        let rows = [("1234567890", 0), ("qwertyuiop", 0), ("asdfghjkl", wide / 2), ("zxcvbnm", wide / 2)];
        for (i, (keys, from)) in rows.into_iter().enumerate() {
            for (j, key) in keys.chars().enumerate() {
                let area = Rect::new(1 + from + j as i32 * wide, row(i as i32), wide, tall);
                self.middle(area, key.encode_utf8(&mut [0; 4]), sans(46));
                self.on(area, Action::Key(key));
            }
        }
        let erase = Rect::new(1 + wide / 2 + 7 * wide, row(3), WIDTH - wide / 2 - 7 * wide - 1, tall);
        self.arrow(erase.x + 84, erase.y + tall / 2 - 17, 34, true);
        self.canvas.fill(Rect::new(erase.x + 88, erase.y + tall / 2 - 2, 60, 4), BLACK);
        self.on(erase, Action::Erase);

        // Putting it away shows what was found, just as "Search" does.
        let away = Rect::new(0, row(4), wide * 2 - 10, tall);
        let shown = Rect::new(20, away.y + 12, wide * 2 - 40, tall - 24);
        self.canvas.round_box(shown, ROUND, 2, SOFT, WHITE);
        self.keyboard_away(shown.x + shown.w / 2, shown.y + shown.h / 2);
        self.on(away, Action::Done);
        let space = Rect::new(wide * 2, row(4), wide * 5 + wide / 2, tall);
        self.canvas.round_box(Rect::new(space.x, space.y + 12, space.w, space.h - 24), ROUND, 2, SOFT, WHITE);
        self.middle(space, "space", soft(sans(32)));
        self.on(space, Action::Key(' '));
        let done = Rect::new(space.right() + 20, row(4), WIDTH - space.right() - 20, tall);
        self.canvas.round(Rect::new(done.x + 10, done.y + 12, done.w - 30, done.h - 24), ROUND, BLACK);
        self.middle(Rect { w: done.w - 10, ..done }, "Search", Style { grey: WHITE, ..sans(38) });
        self.on(done, Action::Done);
    }

    /// A small keyboard with an arrow down, around a point.
    fn keyboard_away(&mut self, x: i32, y: i32) {
        let body = Rect::new(x - 29, y - 27, 58, 34);
        self.canvas.round_box(body, 8, 3, BLACK, WHITE);
        for (dy, keys) in [(8, 5), (15, 5)] {
            for i in 0..keys {
                self.canvas.fill(Rect::new(body.x + 9 + i * 9, body.y + dy, 4, 4), BLACK);
            }
        }
        self.canvas.fill(Rect::new(x - 12, body.y + 23, 24, 4), BLACK);
        self.fold(x - 15, y + 14, false);
    }

    /// A round button in an area to touch.
    pub fn button(&mut self, area: Rect, name: &str, black: bool, action: Action) {
        let shown = area.inset(5);
        if black {
            self.canvas.round(shown, ROUND, BLACK);
        } else {
            self.canvas.round_box(shown, ROUND, 2, SOFT, WHITE);
        }
        self.middle(shown, name, Style { grey: if black { WHITE } else { BLACK }, ..sans(34) });
        self.on(area, action);
    }

    pub fn battery(&mut self, right: i32, y: i32, percent: u32, charging: bool) {
        let body = Rect::new(right - 50, y, 44, 24);
        self.canvas.round_box(body, 7, 3, BLACK, WHITE);
        self.canvas.round(Rect::new(right - 5, y + 7, 5, 10), 2, BLACK);
        let inside = body.inset(6);
        if charging {
            let at = |dx: f32, dy: f32| (body.x as f32 + dx, body.y as f32 + dy);
            let bolt = [at(26.0, 2.0), at(12.0, 14.0), at(21.0, 14.0), at(18.0, 22.0), at(32.0, 10.0), at(23.0, 10.0)];
            self.canvas.shape(&bolt, BLACK);
        } else {
            self.canvas.round(Rect { w: inside.w * percent.min(100) as i32 / 100, ..inside }, 2, BLACK);
        }
        self.right(right - 64, y + 23, &format!("{percent}%"), sans(30));
    }

    /// A cover that starts at the top of an area, for one that stands alone.
    pub fn cover_at_top(&mut self, card: &Card, area: Rect) -> Rect {
        let tall = match &card.cover {
            Some(cover) => (area.w as i64 * cover.height as i64 / (cover.width as i64).max(1)) as i32,
            None => area.w * 3 / 2,
        };
        self.cover(card, Rect { h: tall.clamp(1, area.h), ..area })
    }

    /// A cover inside `w` x `h`, standing on the bottom edge. Books without a
    /// picture get their title set on a plain one.
    pub fn cover(&mut self, card: &Card, area: Rect) -> Rect {
        let what = (&card.title, &card.author, card.cover.as_ref().map(|cover| cover.number), area.w, area.h);
        self.once(&what, area, |p| p.new_cover(card, area))
    }

    /// Draws something that is on the screen again and again, and takes long, only
    /// the first time. `what` tells it from everything else, and `draw` says which
    /// part it filled. That part stands on the bottom edge of `area`, on the left.
    pub fn once(&mut self, what: &impl Hash, area: Rect, draw: impl FnOnce(&mut Self) -> Rect) -> Rect {
        let mut hasher = DefaultHasher::new();
        (what, self.canvas.dark).hash(&mut hasher);
        let what = hasher.finish();
        if let Some(image) = self.text.finished(what) {
            let shown = Rect::new(area.x, area.bottom() - image.height as i32, image.width as i32, image.height as i32);
            self.canvas.put(image, shown.x, shown.y);
            return shown;
        }
        let shown = draw(self);
        debug_assert!(shown.x == area.x && shown.bottom() == area.bottom());
        if let Some(image) = self.canvas.taken(shown) {
            self.text.finish(what, image);
        }
        shown
    }

    fn new_cover(&mut self, card: &Card, area: Rect) -> Rect {
        let bend = (area.w / 18).clamp(8, 18);
        if let Some(cover) = &card.cover {
            let image: Image = cover.fitted(area.w as usize, area.h as usize);
            let shown = Rect::new(area.x, area.bottom() - image.height as i32, image.width as i32, image.height as i32);
            self.canvas.picture(&image, shown.x, shown.y);
            self.canvas.trim(shown, bend, WHITE);
            // A pale one would have no edge.
            self.canvas.outline(shown, bend, 2, 0, SOFT);
            return shown;
        }
        let h = (area.w * 3 / 2).min(area.h);
        let shown = Rect::new(area.x, area.bottom() - h, h * 2 / 3, h);
        let unit = shown.w as f32 / 100.0;
        let at = |part: f32| (part * unit) as i32;
        let large = shown.w >= 180;
        self.canvas.fill(shown, WHITE);
        // Small ones have their title beside them, and the pattern to tell them by.
        let band = Rect { h: if large { shown.w / 2 } else { shown.h }, ..shown };
        motif::draw(self.canvas, band, 4, &card.title, BLACK);
        self.canvas.trim(shown, bend, WHITE);
        self.canvas.outline(shown, bend, 3, 0, BLACK);
        if !large {
            return shown;
        }
        self.canvas.fill(Rect::new(band.x, band.bottom(), band.w, 3), BLACK);
        let (x, width) = (shown.x + at(10.0), at(82.0));
        // A bracketed edition is noise at this size.
        let name = card.title.split(" (").next().unwrap_or(&card.title);
        // The largest lettering in which no word has to be cut.
        let fits = |size: f32| {
            let style = Style { size: size * unit, ..serif(0) };
            name.split_whitespace().all(|word| self.text.width(word, style) <= width)
        };
        let size = [17.0, 15.0, 12.5].into_iter().find(|&size| fits(size)).unwrap_or(10.5);
        let title = Style { size: size * unit, ..serif(0) };
        self.block((x, band.bottom() + at(size * 1.35 + 2.0)), width, 4, name, title, at(size * 1.35));
        let author = Style { size: 7.5 * unit, ..soft(sans(0)) };
        self.short(x, shown.bottom() - at(8.0), width, &card.author, author);
        shown
    }
}

/// What lies under a finger.
pub fn touched(touch: &[(Rect, Action)], x: i32, y: i32) -> Option<Action> {
    touch.iter().rev().find(|(area, _)| area.contains(x, y)).map(|&(_, action)| action)
}
