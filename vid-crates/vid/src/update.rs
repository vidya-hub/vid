//! New versions of vid, over Wi-Fi. Nothing is looked for, fetched or started unless
//! the reader taps for it.

use crate::library::main_button;
use crate::screens::{ACROSS, header, title};
use crate::ui::{Action, BAR, EDGE, HEIGHT, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use vid_sync::update::{Update, Updater, Version};
use vid_sync::{GONE, STOPPED};

/// The Kindle must not run empty while a version is put in its place.
const LEAST: u32 = 20;
/// Room for the new program, its packed one, and the one before it.
const ROOM: u64 = 80 << 20;
/// More of what is new does not fit on the page.
const MOST_NEWS: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Nothing is known yet.
    Unknown,
    Looking,
    Newest,
    /// There is a newer one.
    Found(Update),
    Coming(Update),
    /// It is in its place, and runs after the next start.
    Ready(Update),
    Trouble(String),
}

enum Answer {
    Looked(Result<Update, String>),
    Installed(Update, Result<(), String>),
}

pub struct Updates {
    updater: Option<Updater>,
    pub here: Version,
    pub state: State,
    /// What is new in the version that runs, if it came as an update.
    pub news: Vec<String>,
    /// This one was installed and did not run well.
    failed: Option<Version>,
    /// The reader waits for it.
    asked: bool,
    working: Option<(Receiver<Answer>, JoinHandle<()>)>,
    background: fn(),
}

impl Updates {
    pub fn new(updater: Option<Updater>, background: fn()) -> Updates {
        let here = Version::read(env!("CARGO_PKG_VERSION")).expect("vid's own version");
        Updates::of(here, updater, background)
    }

    fn of(here: Version, updater: Option<Updater>, background: fn()) -> Updates {
        let last = updater.as_ref().and_then(Updater::last);
        let failed = last.as_ref().map(|last| last.version).filter(|&version| version > here);
        if let Some(failed) = failed {
            eprintln!("update: {failed} did not run well, this is {here} again");
        }
        let news = last.filter(|last| last.version == here).map(|last| last.news).unwrap_or_default();
        Updates { updater, here, state: State::Unknown, news, failed, asked: false, working: None, background }
    }

    pub fn is_here(&self) -> bool {
        self.updater.is_some()
    }

    /// The reader has asked for it, and it is there. Says so once.
    pub fn is_awaited(&mut self) -> bool {
        matches!(self.state, State::Ready(_)) && std::mem::take(&mut self.asked)
    }

    /// A newer version is there.
    pub fn is_new(&self) -> bool {
        match &self.state {
            // vid has gone back from that one, and does not offer it again by itself.
            State::Found(update) => self.failed != Some(update.version),
            state => matches!(state, State::Coming(_) | State::Ready(_)),
        }
    }

    /// In few words, for the button.
    pub fn brief(&self) -> String {
        match &self.state {
            State::Found(update) if self.is_new() => format!("{} available", update.version),
            State::Coming(update) => format!("Getting {}", update.version),
            State::Ready(update) => format!("{} is ready", update.version),
            _ => format!("Version {}", self.here),
        }
    }

    /// The reader wants to know now, or wants the version that was found.
    pub fn ask(&mut self) {
        if self.working.is_some() {
            return;
        }
        self.asked = true;
        match &self.state {
            State::Found(update) => self.install(update.clone()),
            State::Ready(_) => {}
            _ => self.look_for(),
        }
    }

    fn look_for(&mut self) {
        if let Some(job) = self.updater.as_ref().map(Updater::job) {
            self.state = State::Looking;
            self.work(move || Answer::Looked(job.newest().map_err(|error| error.to_string())));
        }
    }

    fn install(&mut self, update: Update) {
        if let Some(job) = self.updater.as_ref().map(Updater::job) {
            self.state = State::Coming(update.clone());
            self.work(move || {
                let done = job.install(&update).map_err(|error| error.to_string());
                Answer::Installed(update, done)
            });
        }
    }

    fn work(&mut self, job: impl FnOnce() -> Answer + Send + 'static) {
        let ((send, answer), background) = (channel(), self.background);
        let run = move || {
            background();
            let _ = send.send(job());
        };
        match std::thread::Builder::new().name("vid-update".into()).stack_size(512 << 10).spawn(run) {
            Ok(thread) => self.working = Some((answer, thread)),
            Err(error) => self.state = State::Trouble(error.to_string()),
        }
    }

    /// Takes in what has happened. True if that changes what is shown.
    pub fn look(&mut self) -> bool {
        let Some((answer, _)) = &self.working else { return false };
        let answer = match answer.try_recv() {
            Err(TryRecvError::Empty) => return false,
            answer => answer.ok(),
        };
        if let Some((_, thread)) = self.working.take() {
            let _ = thread.join();
        }
        match answer {
            Some(Answer::Looked(Ok(update))) if update.version <= self.here => {
                (self.state, self.asked) = (State::Newest, false);
            }
            // Asked for a look, the reader decides after it.
            Some(Answer::Looked(Ok(update))) => (self.state, self.asked) = (State::Found(update), false),
            Some(Answer::Installed(update, Ok(()))) => self.state = State::Ready(update),
            Some(Answer::Looked(Err(why))) => self.went_wrong(why, None),
            Some(Answer::Installed(update, Err(why))) => self.went_wrong(why, Some(update)),
            None => self.went_wrong("It broke off.".into(), None),
        }
        true
    }

    /// Why a version that was found cannot be had now.
    pub fn hinders(battery: u32, room: Option<u64>) -> Option<&'static str> {
        if battery < LEAST {
            Some("Charge the Kindle first. It needs 20% for an update.")
        } else if room.is_some_and(|room| room < ROOM) {
            Some("An update needs 80 MB of room on the drive.")
        } else {
            None
        }
    }

    fn went_wrong(&mut self, why: String, update: Option<Update>) {
        let asked = std::mem::take(&mut self.asked);
        let stopped = why == STOPPED;
        eprintln!("update: {why}");
        let why = if why == GONE { "There are no updates yet.".into() } else { why };
        self.state = match update {
            _ if asked && !stopped => State::Trouble(why),
            Some(update) => State::Found(update),
            None => State::Unknown,
        };
    }

    /// The Kindle sleeps, or a computer gets the drive. The thread ends soon.
    pub fn stop(&mut self) -> Option<JoinHandle<()>> {
        let (_, thread) = self.working.take()?;
        if let Some(updater) = &self.updater {
            updater.stop();
        }
        let update = match &self.state {
            State::Coming(update) => Some(update.clone()),
            _ => None,
        };
        self.went_wrong(STOPPED.into(), update);
        Some(thread)
    }
}

/// The page in Settings.
pub fn screen(p: &mut Painter, updates: &Updates) {
    header(p, "Settings", Action::Settings);
    title(p, "Updates", &format!("Version {}", updates.here));
    let top = 270;
    p.line(EDGE, top, ACROSS);

    let (says, news, button) = match &updates.state {
        State::Looking => ("Looking for a new version\u{2026}".into(), &[][..], None),
        State::Found(update) if updates.failed == Some(update.version) => {
            (went_back(updates), &[][..], Some("Try it again"))
        }
        State::Unknown if updates.failed.is_some() => (went_back(updates), &[][..], Some("Check now")),
        State::Unknown if updates.news.is_empty() => {
            ("Updates only come when you ask.".into(), &[][..], Some("Check now"))
        }
        State::Unknown => (format!("What\u{2019}s new in {}", updates.here), &updates.news[..], Some("Check now")),
        State::Newest => ("vid is up to date".into(), &updates.news[..], Some("Check now")),
        State::Found(update) => (
            format!("Version {} is available, {}", update.version, megabytes(update)),
            &update.news[..],
            Some("Update now"),
        ),
        State::Coming(update) => (format!("Getting version {}\u{2026}", update.version), &update.news[..], None),
        State::Ready(update) => {
            (format!("Version {} is ready", update.version), &update.news[..], Some("Start it now"))
        }
        State::Trouble(why) => (why.clone(), &[][..], Some("Check now")),
    };
    let mut y = p.block((EDGE, top + 76), ACROSS, 3, &says, serif(42), 58);
    if !news.is_empty() {
        // After the look, these are about the version that runs.
        let about = match &updates.state {
            State::Newest => format!("What\u{2019}s new in {}", updates.here),
            State::Unknown => String::new(),
            _ => "What\u{2019}s new".into(),
        };
        if !about.is_empty() {
            p.left(EDGE, y + 14, &about, sans(34));
            y += 76;
        }
        list(p, (EDGE, y), ACROSS, news);
    }
    if let Some(name) = button {
        main_button(p, BAR - TOUCH - 60, name, Action::Update);
    }
}

/// What is new, one line under the other. Returns where it ends.
fn list(p: &mut Painter, (x, mut y): (i32, i32), wide: i32, news: &[String]) -> i32 {
    for new in news.iter().take(MOST_NEWS) {
        p.canvas.round(vid_gfx::Rect::new(x + 4, y - 14, 8, 8), 4, vid_gfx::BLACK);
        y = p.block((x + 34, y), wide - 34, 2, new, soft(sans(32)), 46) + 12;
    }
    y
}

/// Shown once on Home, when a new version has come.
pub fn whats_new(p: &mut Painter, updates: &Updates) {
    let (wide, inside) = (880, 760);
    let lines = |new: &String| p.text.wrap(new, sans(32), inside - 34, 2).len() as i32;
    let tall: i32 = updates.news.iter().take(MOST_NEWS).map(|new| lines(new) * 46 + 12).sum();
    let tall = 190 + tall + 130;
    let area = vid_gfx::Rect::new((WIDTH - wide) / 2, (HEIGHT - tall) / 2, wide, tall);
    p.canvas.round_box(area, 2 * ROUND, 4, vid_gfx::BLACK, vid_gfx::WHITE);
    let x = area.x + 60;
    p.left(x, area.y + 104, &format!("What\u{2019}s new in {}", updates.here), serif(48));
    list(p, (x, area.y + 180), inside, &updates.news);
    crate::screens::answer(p, area, &[("OK", Action::Close)]);
}

fn went_back(updates: &Updates) -> String {
    let failed = updates.failed.map(|version| version.to_string()).unwrap_or_default();
    format!("Version {failed} did not run well here, so vid went back to {}.", updates.here)
}

fn megabytes(update: &Update) -> String {
    format!("{} MB", update.size().div_ceil(1_000_000))
}
