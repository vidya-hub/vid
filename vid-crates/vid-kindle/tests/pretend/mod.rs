//! A pretend Kindle: a screen that takes as long as the real one, a finger,
//! sleep, a cable, and Amazon's programs drawing underneath.
#![allow(dead_code)] // Not every test uses all of it.

#[path = "../../../vid/tests/copies/mod.rs"]
mod copies;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::screens::Light;
use vid_hal::epdc::{Rect, Waveform};
use vid_hal::touch::Touch;
use vid_kindle::panel::{Glass, Panel};
use vid_kindle::run::{End, Machine, News, run};

pub const WIDE: usize = 1072;
pub const TALL: usize = 1448;
pub const STRIDE: usize = 1088;

pub struct State {
    pub memory: Vec<u8>,
    /// What a person would see.
    pub seen: Vec<u8>,
    /// What the panel believes there is. A fast refresh can leave it wrong.
    pub known: Vec<u8>,
    pub refreshes: Vec<(Rect, Waveform, bool, Instant)>,
    /// When each of them is over.
    ends: Vec<Instant>,
    /// Where the screen's memory is kept for every refresh, if somebody wants to look.
    record: Option<PathBuf>,
}

#[derive(Clone)]
pub struct Screen {
    pub state: Arc<Mutex<State>>,
    /// The panel has taken the last picture.
    taken: bool,
}

impl Screen {
    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Another program draws, as Amazon's clock or home screen would.
    pub fn scribble(&self, rows: std::ops::Range<usize>) {
        let mut state = self.state();
        state.memory[rows.start * STRIDE..rows.end * STRIDE].fill(77);
        state.seen[rows.start * STRIDE..rows.end * STRIDE].fill(77);
        state.known[rows.start * STRIDE..rows.end * STRIDE].fill(77);
    }

    pub fn seen(&self) -> Vec<u8> {
        self.state().seen.chunks(STRIDE).flat_map(|row| row[..WIDE].to_vec()).collect()
    }

    pub fn count(&self) -> usize {
        self.state().refreshes.len()
    }
}

impl Glass for Screen {
    fn stride(&self) -> usize {
        STRIDE
    }

    fn taken(&mut self) {
        self.taken = true;
    }

    fn finished(&mut self, marker: u32) {
        let end = self.state().ends[marker as usize];
        std::thread::sleep(end.saturating_duration_since(Instant::now()));
    }

    fn write_rows(&mut self, frame: &[u8], first: usize, end: usize, turn: u8) {
        // Rows of areas shown at the same time are never the same ones.
        let state = self.state();
        let same = |rows: &Rect| (rows.y as usize) < end && first < (rows.y + rows.h) as usize;
        let last = state.refreshes.last().filter(|_| !self.taken).map(|refresh| refresh.0);
        assert!(!last.as_ref().is_some_and(same), "the picture changed before the screen had taken it");
        drop(state);
        let rows = first * STRIDE..end * STRIDE;
        let mut state = self.state();
        let dots = state.memory[rows.clone()].iter_mut().zip(&frame[rows]);
        dots.for_each(|(to, from)| *to = from ^ turn);
    }

    fn read_row(&self, row: usize, into: &mut [u8]) {
        into.copy_from_slice(&self.state().memory[row * STRIDE..][..STRIDE]);
    }

    fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> std::io::Result<u32> {
        assert_eq!(area.clipped(WIDE as u32, TALL as u32), Some(area));
        let mut state = self.state();
        for y in area.y as usize..(area.y + area.h) as usize {
            let row = y * STRIDE + area.x as usize..y * STRIDE + (area.x + area.w) as usize;
            let row = state.memory[row.clone()].iter().copied().zip(row).collect::<Vec<_>>();
            for (grey, at) in row {
                // The fast refresh leaves greys as they are, whatever is asked. Black that
                // is said to be almost black stays black.
                if matches!(waveform, Waveform::Du | Waveform::DuFirm) && !matches!(grey >> 4, 0 | 15) {
                    let almost = grey == 0x11 && state.known[at] >> 4 == 0;
                    let (new, old) = (grey >> 4, state.known[at] >> 4);
                    assert!(almost || new == old, "it cannot show a new grey: {old} to {new} at {at}");
                } else if flash || grey != state.known[at] {
                    state.seen[at] = grey;
                }
                state.known[at] = grey;
            }
        }
        // The panel works on areas side by side, but one place has to wait for what
        // is under way there. These two modes would spoil it.
        let now = Instant::now();
        let under = state.refreshes.iter().zip(&state.ends).filter(|(there, _)| there.0.touches(area));
        let fast = |waveform| matches!(waveform, Waveform::Du | Waveform::DuFirm);
        // The greys of a page come while its letters are still on their way.
        let under = under.filter(|(there, _)| !(there.1 == Waveform::DuFirm && waveform == Waveform::Gl16Dark));
        let start = under.map(|(_, end)| *end).max().map_or(now, |end| end.max(now));
        let fussy = matches!(waveform, Waveform::Reagl | Waveform::Gc16);
        assert!(!fussy || start == now, "{waveform:?} over something unfinished");
        if let Some(folder) = &state.record {
            std::fs::create_dir_all(folder).unwrap();
            let name =
                format!("{:03}-{waveform:?}-{flash}-{}-{}-{}-{}", state.ends.len(), area.x, area.y, area.w, area.h);
            std::fs::write(folder.join(name), &state.memory).unwrap();
        }
        let end = start + Duration::from_millis(if fast(waveform) { 383 } else { 666 });
        state.refreshes.push((area, waveform, flash, now));
        state.ends.push(end);
        let marker = state.ends.len() as u32 - 1;
        drop(state);
        self.taken = false;
        Ok(marker)
    }
}

struct Pretend {
    fast: Arc<AtomicBool>,
    awake: Arc<AtomicBool>,
    light: Arc<Mutex<u32>>,
    stays: Arc<AtomicBool>,
    naps: Arc<AtomicU32>,
}

impl Machine for Pretend {
    fn awake(&mut self) -> bool {
        self.awake.load(Ordering::Relaxed)
    }
    fn set_light(&mut self, level: u32) {
        *self.light.lock().unwrap() = level;
    }
    fn in_use(&mut self) {}
    fn stay(&mut self, awake: bool) {
        self.stays.store(awake, Ordering::Relaxed);
    }
    fn nap(&mut self) {
        self.naps.fetch_add(1, Ordering::Relaxed);
    }
    fn hurry(&mut self, on: bool) {
        self.fast.store(on, Ordering::Relaxed);
    }
    fn told_to_stop(&self) -> bool {
        false
    }
}

/// The person holding the Kindle.
pub struct Hand {
    pub send: Sender<(News, Instant)>,
    pub screen: Screen,
    pub awake: Arc<AtomicBool>,
    pub light: Arc<Mutex<u32>>,
    /// The processor runs at full speed.
    pub fast: Arc<AtomicBool>,
    /// The Kindle must not sleep.
    pub stays: Arc<AtomicBool>,
    /// How often it was told to.
    pub naps: Arc<AtomicU32>,
}

impl Hand {
    pub fn news(&self, news: News) {
        self.send.send((news, Instant::now())).unwrap();
    }

    pub fn tap(&self, x: i32, y: i32) {
        self.news(News::Touch(Touch::Down { x, y }));
        wait(70);
        self.news(News::Touch(Touch::Up { x, y }));
    }

    /// Saves what can be seen, if somebody wants to look.
    pub fn save(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let mut file = b"P5 1072 1448 255\n".to_vec();
            file.extend(self.screen.seen());
            std::fs::write(Path::new(&folder).join(format!("{name}.pgm")), file).unwrap();
        }
    }

    /// Until nothing new is shown. A slow computer counts the pages of a long book for
    /// some seconds, and a tap at the moment when their number comes has to wait for it.
    pub fn settle(&self) {
        let last = || self.screen.state().refreshes.last().map(|refresh| refresh.3);
        while last().is_some_and(|last| last.elapsed() < Duration::from_millis(2500)) {
            wait(150);
        }
    }

    /// A tap and time to look at the result.
    pub fn press(&self, x: i32, y: i32) {
        self.tap(x, y);
        wait(1700);
    }
}

/// A Mac that saves its battery makes every sleep up to 100 ms longer. Taps meant to be
/// quick were slow then, so the last part of the time is watched instead of slept.
pub fn wait(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    std::thread::sleep(Duration::from_millis(ms.saturating_sub(120)));
    while Instant::now() < until {
        std::thread::sleep(Duration::from_micros(200));
    }
}

pub fn folder(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("vid-kindle-{name}-{}", std::process::id()))
}

/// Runs vid while `person` uses it from another thread. Returns why it ended,
/// the log, and what vid was showing.
pub fn with(name: &str, person: impl FnOnce(&Hand) + Send + 'static) -> Option<(End, String, Vec<u8>)> {
    let folder = folder(name);
    let _ = std::fs::remove_dir_all(&folder);
    let books = copies::test_books(&folder)?;
    let light = Some(Light { level: 0, most: 24 });
    let setup = Setup {
        books,
        articles: folder.join("vid-articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.clone(),
        cache: folder.clone(),
        own: Vec::new(),
        disk: |_| None,
        battery: 50,
        light,
        charging: false,
        sleep: folder.join("vid-sleep"),
        starter: None,
        updater: None,
        receive: None,
        background: || {},
        clock: None,
        awaited: || {},
        commands: false,
    };
    let mut app = App::new(setup, Instant::now()).unwrap();
    // Let the titles and covers arrive first.
    for _ in 0..100 {
        wait(20);
        app.tick(Instant::now());
    }

    let blank = vec![0; STRIDE * TALL];
    let state = State {
        memory: blank.clone(),
        seen: blank.clone(),
        known: blank,
        refreshes: Vec::new(),
        ends: Vec::new(),
        record: std::env::var_os("VID_REFRESHES").map(|folder| Path::new(&folder).join(name)),
    };
    let screen = Screen { state: Arc::new(Mutex::new(state)), taken: true };
    let (send, news): (_, Receiver<_>) = channel();
    let (awake, light) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(0)));
    let fast = Arc::new(AtomicBool::new(false));
    let (stays, naps) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU32::new(0)));
    let mut machine = Pretend {
        fast: Arc::clone(&fast),
        awake: Arc::clone(&awake),
        light: Arc::clone(&light),
        stays: Arc::clone(&stays),
        naps: Arc::clone(&naps),
    };
    let hand = Hand { send, screen: screen.clone(), awake, light, fast, stays, naps };
    let person = std::thread::spawn(move || {
        wait(1000);
        person(&hand);
    });
    let mut log = Vec::new();
    let mut panel = Panel::new(screen, Instant::now());
    let end = run(&mut app, &mut panel, &mut machine, &news, &mut log);
    let end = match (person.join(), end) {
        (Ok(()), end) => end.unwrap(),
        (Err(failed), _) => std::panic::resume_unwind(failed),
    };
    let last = app.picture().pixels.clone();
    drop(app);
    std::fs::remove_dir_all(folder).unwrap();
    Some((end, String::from_utf8(log).unwrap(), last))
}

/// Where things are on the screen. The scan is the large book on Home, the
/// Telugu play and the novel are the small ones below it.
pub const PLAY: (i32, i32) = (170, 940);
pub const NOVEL: (i32, i32) = (410, 940);
pub const BOOK: (i32, i32) = (300, 500);
/// The rows of the power menu.
pub const SLEEP: (i32, i32) = (536, 592);
pub const RESTART: (i32, i32) = (536, 724);
pub const NEXT: (i32, i32) = (900, 800);
pub const BACK: (i32, i32) = (100, 800);
