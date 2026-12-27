//! Wi-Fi and the other switches: a panel that comes down over any screen, and
//! the list of networks. All asking is done in the background.

use crate::articles::work;
use crate::library::switch;
use crate::screens::{ACROSS, Light, Status, header, pager, typed_line};
use crate::settings::light_bar;
use crate::ui::{Action, EDGE, HEIGHT, KEYBOARD, Painter, ROUND, TOUCH, WIDTH, sans, serif, soft};
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};
use vid_gfx::{BLACK, LINE, Rect, SOFT, Style, WHITE};
use vid_sync::wifi::{Network, Radio, State};

/// Networks on a page.
pub const LINES: usize = 7;
const LINE_HEIGHT: i32 = 128;
/// The longest password.
const MOST: usize = 63;
/// Until vid asks again how it stands.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Look,
    On,
    Off,
    Search,
    Join(String),
    Forget,
}

/// What was found out: how it stands, and the networks if they were asked for.
struct News {
    state: State,
    networks: Option<Vec<Network>>,
    trouble: Option<String>,
}

/// Which signs the keyboard shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keys {
    #[default]
    Small,
    Capitals,
    Signs,
}

/// A password being typed. It is never written to the log or to a disk.
#[derive(Default)]
pub struct Password {
    pub text: String,
    pub keys: Keys,
}

/// Something to do in the background, which may find networks.
type Step = Box<dyn FnOnce(&Radio) -> Result<Option<Vec<Network>>, String> + Send>;

pub struct Wifi {
    radio: Option<Radio>,
    background: fn(),
    pub state: State,
    pub networks: Vec<Network>,
    /// They have been looked for at least once.
    pub searched: bool,
    job: Option<Job>,
    answer: Option<Receiver<News>>,
    asked: Option<Instant>,
    /// What was asked for while something else was being done.
    next: VecDeque<(Job, Step)>,
    /// The network whose password is typed, or that is asked about.
    pub chosen: Option<Network>,
    pub password: Password,
    /// How the last job ended, if badly.
    pub said: String,
}

impl Wifi {
    pub fn new(radio: Option<Radio>, background: fn()) -> Wifi {
        Wifi {
            radio,
            background,
            state: State::default(),
            networks: Vec::new(),
            searched: false,
            job: None,
            answer: None,
            asked: None,
            next: VecDeque::new(),
            chosen: None,
            password: Password::default(),
            said: String::new(),
        }
    }

    pub fn is_here(&self) -> bool {
        self.radio.is_some()
    }

    /// Switched on, or about to be.
    pub fn is_on(&self) -> bool {
        match self.doing() {
            Some(Job::On) => true,
            Some(Job::Off) => false,
            _ => self.state.on,
        }
    }

    /// The sign for Home. None if this machine has no Wi-Fi, or it is off.
    pub fn sign(&self) -> Option<bool> {
        (self.is_here() && self.is_on()).then_some(self.state.network.is_some())
    }

    /// In a few words, how it stands.
    pub fn standing(&self) -> &str {
        match (self.doing(), &self.state) {
            (Some(Job::On), _) => "Turning on\u{2026}",
            (Some(Job::Off), _) => "Turning off\u{2026}",
            (Some(Job::Join(_)), _) => "Connecting\u{2026}",
            (_, State { on: false, .. }) => "Off",
            (_, State { network: Some(network), .. }) => network,
            (_, State { joining: true, .. }) => "Connecting\u{2026}",
            _ => "Not connected",
        }
    }

    /// Asks how it stands, if that was not done just now.
    pub fn look_again(&mut self, now: Instant, after: Duration) {
        if self.asked.is_none_or(|asked| now.duration_since(asked) >= after) {
            self.asked = Some(now);
            self.start(Job::Look, |_| Ok(None));
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.look_again(now, AGAIN);
    }

    pub fn turn(&mut self, on: bool) {
        let job = if on { Job::On } else { Job::Off };
        self.start(job, move |radio| {
            radio.switch(on)?;
            if on { radio.search().map(Some) } else { Ok(Some(Vec::new())) }
        });
    }

    pub fn search(&mut self) {
        if self.state.on {
            self.start(Job::Search, |radio| radio.search().map(Some));
        }
    }

    /// Joins the chosen network, with what was typed if it needs a password.
    pub fn join(&mut self, typed: bool) {
        let Some(network) = self.chosen.clone() else { return };
        let password = typed.then(|| self.password.text.clone());
        self.start(Job::Join(network.name.clone()), move |radio| {
            radio.join(&network, password.as_deref())?;
            // The Kindle knows it now.
            radio.search().map(Some).or(Ok(None))
        });
    }

    pub fn forget(&mut self) {
        let Some(network) = self.chosen.take() else { return };
        self.start(Job::Forget, move |radio| {
            radio.forget(&network);
            radio.search().map(Some)
        });
    }

    /// What is being done, or will be next. A look does not count.
    pub fn doing(&self) -> Option<&Job> {
        self.next.back().map(|next| &next.0).or(self.job.as_ref()).filter(|job| **job != Job::Look)
    }

    fn start(&mut self, job: Job, what: impl FnOnce(&Radio) -> Result<Option<Vec<Network>>, String> + Send + 'static) {
        if self.radio.is_none() {
            return;
        }
        let asked = !matches!(job, Job::Look | Job::Search);
        if asked {
            self.said.clear();
        }
        if self.job.as_ref().is_none_or(|job| *job == Job::Look && asked) {
            // A look can be given up.
            self.run(job, Box::new(what));
        } else if asked {
            // Of two of a kind, or before a switch, only the last one counts.
            let turn = |job: &Job| matches!(job, Job::On | Job::Off);
            self.next.retain(|(other, _)| turn(other) && !turn(&job));
            self.next.push_back((job, Box::new(what)));
        }
    }

    fn run(&mut self, job: Job, what: Step) {
        let Some(radio) = self.radio.clone() else { return };
        self.answer = work(self.background, move || {
            let done = what(&radio);
            let state = radio.state();
            let trouble = done.as_ref().err().or(state.as_ref().err()).cloned();
            News { state: state.unwrap_or_default(), networks: done.ok().flatten(), trouble }
        });
        self.job = self.answer.is_some().then_some(job);
    }

    pub fn put(&mut self, letter: char) {
        if self.password.text.len() < MOST && (letter == ' ' || letter.is_ascii_graphic()) {
            self.password.text.push(letter);
        }
        if self.password.keys == Keys::Capitals {
            self.password.keys = Keys::Small;
        }
    }

    /// The reader has gone elsewhere, so the password must not stay about.
    pub fn leave(&mut self) {
        self.password = Password::default();
        self.chosen = None;
        self.said.clear();
    }

    /// Takes in what was found out. The job that has just ended, whether it
    /// worked, and if anything looks different now.
    pub fn hear(&mut self) -> Option<(Job, bool, bool)> {
        let news = match self.answer.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => {
                News { state: self.state.clone(), networks: None, trouble: Some("It stopped by mistake.".into()) }
            }
            Ok(news) => news,
        };
        self.answer = None;
        let job = self.job.take()?;
        let changed = job != Job::Look || news.state != self.state;
        self.state = news.state;
        if let Some(networks) = news.networks {
            self.networks = networks;
            self.searched = self.state.on;
        }
        let worked = news.trouble.is_none();
        if job != Job::Look {
            // Names of networks do not belong in the log.
            let name = match job {
                Job::Join(_) => "join",
                Job::On => "on",
                Job::Off => "off",
                Job::Forget => "forget",
                Job::Look | Job::Search => "search",
            };
            let state = (self.state.on, self.state.network.is_some());
            eprintln!("Wi-Fi: {name}, worked: {worked}, (on, connected): {state:?}");
        }
        if let Some(trouble) = news.trouble.filter(|_| job != Job::Look) {
            self.said = trouble;
        }
        if let Some((job, what)) = self.next.pop_front() {
            self.run(job, what);
        }
        Some((job, worked, changed))
    }

    /// The networks to show: first the one the Kindle is in.
    pub fn shown(&self) -> Vec<&Network> {
        let inside = |network: &&Network| self.state.network.as_ref() == Some(&network.name);
        self.networks.iter().filter(inside).chain(self.networks.iter().filter(|network| !inside(network))).collect()
    }
}

/// Everything the panel shows.
pub struct Panel<'a> {
    pub status: &'a Status,
    /// The switch and the words of Wi-Fi; None if there is none.
    pub wifi: Option<(bool, &'a str)>,
    pub tailscale: Option<bool>,
    pub light: Option<Light>,
    pub dark: bool,
}

/// The panel from the top of the screen, over whatever is there.
pub fn panel(p: &mut Painter, panel: &Panel) {
    let mut switches = Vec::new();
    if let Some((on, words)) = panel.wifi {
        switches.push(("Wi-Fi", words, on, Action::TurnWifi(!on)));
    }
    if let Some(on) = panel.tailscale {
        switches.push(("Tailscale", if on { "On when needed" } else { "Off" }, on, Action::Switch));
    }
    switches.push((
        "Dark",
        if panel.dark { "White on black" } else { "Black on white" },
        panel.dark,
        Action::Dark(!panel.dark),
    ));
    let row = TOUCH + 8;
    let light = if panel.light.is_some() { TOUCH } else { 0 };
    let tall = 124 + switches.len() as i32 * row + light + 40;
    // Anywhere else puts it away.
    p.touch.clear();
    p.on(Rect::new(0, 0, WIDTH, HEIGHT), Action::Panel(false));
    p.sheet(Rect::new(0, 0, WIDTH, tall));
    p.left(EDGE, 82, &panel.status.time, serif(52));
    p.battery(WIDTH - EDGE, 54, panel.status.battery, panel.status.charging);
    if let Some(light) = panel.light {
        light_bar(p, 120, light);
    }
    let mut area = Rect::new(EDGE, 124 + light, ACROSS, row);
    for (name, words, on, action) in switches {
        let y = area.y + 68;
        p.left(area.x, y, name, sans(36));
        let words = p.text.shorten(words, sans(32), 470);
        let end = 300 + p.left(300, y, &words, soft(sans(32)));
        switch(p, area.right(), area.y + row / 2, on);
        let right = Rect::new(area.right() - 180, area.y, 180, row);
        if !matches!(action, Action::TurnWifi(_)) {
            p.on(area, action);
        } else {
            // The words lead to the networks; the switch works at once.
            p.arrow(end + 18, y - 24, 26, false);
            p.on(Rect { w: area.w - right.w, ..area }, Action::Wifi);
            p.on(right, action);
        }
        area.y += row;
    }
    p.canvas.round(Rect::new(WIDTH / 2 - 50, tall - 22, 100, 6), 3, LINE);
}

/// The networks around, and the switch.
pub fn wifi(p: &mut Painter, wifi: &Wifi, page: usize) {
    header(p, "Back", Action::Back);
    p.left(EDGE, 214, "Wi-Fi", serif(72));
    let on = wifi.is_on();
    switch(p, WIDTH - EDGE, 190, on);
    p.on(Rect::new(WIDTH - EDGE - 200, 134, 200 + EDGE, 116), Action::TurnWifi(!on));
    let mut y = 270;
    if !wifi.said.is_empty() {
        y = p.block((EDGE, y + 44), ACROSS, 3, &wifi.said, serif(36), 48) - 20;
    }
    let shown = wifi.shown();
    let words = match wifi.doing() {
        Some(Job::On | Job::Off) => wifi.standing(),
        _ if !on => "Without Wi-Fi the battery lasts longer. Books and articles that are here can still be read.",
        _ if shown.is_empty() && !wifi.searched => "Looking for networks\u{2026}",
        _ if shown.is_empty() => "No network is near.",
        _ => "",
    };
    if !words.is_empty() {
        p.block((EDGE, y + 70), ACROSS, 3, words, soft(serif(40)), 58);
    } else {
        let room = ((HEIGHT - 24 - y) / LINE_HEIGHT) as usize;
        for (row, (i, network)) in shown.iter().enumerate().skip(page * LINES).take(LINES.min(room)).enumerate() {
            line(p, wifi, i, network, Rect::new(EDGE, y + row as i32 * LINE_HEIGHT, ACROSS, LINE_HEIGHT));
        }
        pager(p, HEIGHT, page, shown.len().div_ceil(LINES), false);
    }
    if on && wifi.job.as_ref().is_none_or(|job| *job == Job::Look) {
        p.right(WIDTH - EDGE, 78, "Search again", sans(34));
        p.on(Rect::new(WIDTH - 340, 0, 340, 130), Action::FindNetworks);
    } else if wifi.job == Some(Job::Search) {
        p.right(WIDTH - EDGE, 78, "Searching\u{2026}", soft(sans(34)));
    }
}

fn line(p: &mut Painter, wifi: &Wifi, i: usize, network: &Network, area: Rect) {
    let inside = wifi.state.network.as_ref() == Some(&network.name);
    let joining = wifi.doing() == Some(&Job::Join(network.name.clone()));
    let words = match () {
        () if joining => "Connecting\u{2026}",
        () if inside => "Connected",
        () if network.known => "Saved",
        () if network.secured => "",
        () => "Open to everyone",
    };
    waves(p, area.x + 24, area.y + 82, network.strength, 1.0);
    let (x, wide) = (area.x + 84, area.w - 84 - 150);
    let y = area.y + if words.is_empty() { 78 } else { 56 };
    p.short(x, y, wide, &network.name, serif(42));
    p.short(x, area.y + 100, wide, words, if inside || joining { sans(28) } else { soft(sans(28)) });
    p.on(area, Action::Network(i));
    if inside || network.known {
        // More about it.
        let (x, y) = (area.right() - 22, area.y + 64);
        for dx in [-16, 0, 16] {
            p.canvas.round(Rect::new(x + dx - 4, y - 4, 9, 9), 4, BLACK);
        }
        p.on(Rect::new(area.right() - 110, area.y, 110 + EDGE, area.h), Action::AboutNetwork(i));
    } else if network.secured {
        lock(p, area.right() - 38, area.y + 46);
    }
}

/// Waves from a point, of which `strength` out of 4 are black, `size` times 43
/// high.
pub fn waves(p: &mut Painter, x: i32, y: i32, strength: u32, size: f32) {
    let arc = |r: f32, thick: f32| {
        let at = |r: f32, i: i32| {
            let angle = (225.0 + 90.0 * i as f32 / 16.0).to_radians();
            (x as f32 + r * angle.cos(), y as f32 + r * angle.sin())
        };
        (0..=16).map(|i| at(r, i)).chain((0..=16).rev().map(|i| at(r - thick, i))).collect::<Vec<_>>()
    };
    for (i, r) in [10.0, 21.0, 32.0, 43.0].into_iter().enumerate() {
        let (r, grey) = (r * size, if (i as u32) < strength { BLACK } else { LINE });
        p.canvas.shape(&arc(r, size * if i == 0 { 10.0 } else { 6.0 }), grey);
    }
}

fn lock(p: &mut Painter, x: i32, y: i32) {
    p.canvas.round_box(Rect::new(x + 4, y, 22, 30), 11, 4, SOFT, WHITE);
    p.canvas.round(Rect::new(x, y + 15, 30, 23), 4, SOFT);
}

/// Typing the password of a network.
pub fn password(p: &mut Painter, wifi: &Wifi) {
    header(p, "Wi-Fi", Action::Wifi);
    let name = wifi.chosen.as_ref().map_or("", |network| &network.name);
    let shown = p.text.shorten(name, serif(60), ACROSS);
    p.left(EDGE, 206, &shown, serif(60));
    if let Some(Job::Join(_)) = wifi.doing() {
        p.block((EDGE, 340), ACROSS, 2, "Connecting\u{2026}", serif(44), 60);
        return;
    }
    typed_line(p, &wifi.password.text, serif(50));
    let hint = "Its password. It goes only to the Kindle\u{2019}s own Wi-Fi.";
    let (text, style) = if wifi.said.is_empty() { (hint, soft(sans(30))) } else { (&*wifi.said, serif(38)) };
    p.block((EDGE, 476), ACROSS, 4, text, style, 52);
    keyboard(p, wifi.password.keys, ("Join", Action::Join));
}

/// Everything a password can be made of, apart from what the Kindle's own
/// programs cannot be told.
pub fn keyboard(p: &mut Painter, keys: Keys, done: (&str, Action)) {
    keyboard_with(p, keys, false, done);
}

/// The same, with those two signs as well if `all`.
pub fn keyboard_with(p: &mut Painter, keys: Keys, all: bool, (done, action): (&str, Action)) {
    p.sheet(Rect::new(0, KEYBOARD, WIDTH, HEIGHT - KEYBOARD));
    let (wide, tall) = (WIDTH / 10, (HEIGHT - KEYBOARD - 8) / 5);
    let row = |i: i32| KEYBOARD + 6 + i * tall;
    let rows = match keys {
        Keys::Small => ["1234567890", "qwertyuiop", "asdfghjkl", "zxcvbnm"],
        Keys::Capitals => ["1234567890", "QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"],
        Keys::Signs => ["1234567890", "!@#$%^&*()", "-_=+[]{}|~", ";:'<>?`"],
    };
    let key = |p: &mut Painter, area: Rect, letter: char| {
        p.middle(area, letter.encode_utf8(&mut [0; 4]), serif(48));
        p.on(area, Action::Key(letter));
    };
    for (i, letters) in rows.into_iter().enumerate() {
        let from = if i == 3 { wide + wide / 2 } else { (WIDTH - letters.len() as i32 * wide) / 2 };
        for (j, letter) in letters.chars().enumerate() {
            key(p, Rect::new(from + j as i32 * wide, row(i as i32), wide, tall), letter);
        }
    }
    let change = |p: &mut Painter, area: Rect, name: &str, here: bool, to: Keys| {
        let shown = Rect::new(area.x + 10, area.y + 12, area.w - 20, area.h - 24);
        p.canvas.round_box(shown, ROUND, 2, if here { BLACK } else { SOFT }, if here { BLACK } else { WHITE });
        p.middle(shown, name, Style { grey: if here { WHITE } else { BLACK }, ..serif(38) });
        p.on(area, Action::Keys(to));
    };
    let capitals = keys == Keys::Capitals;
    if keys != Keys::Signs {
        let to = if capitals { Keys::Small } else { Keys::Capitals };
        change(p, Rect::new(1, row(3), wide + wide / 2, tall), "Aa", capitals, to);
    }
    let from = wide + wide / 2 + 7 * wide;
    let erase = Rect::new(from, row(3), WIDTH - from, tall);
    p.arrow(erase.x + 44, erase.y + tall / 2 - 17, 34, true);
    p.canvas.fill(Rect::new(erase.x + 48, erase.y + tall / 2 - 2, 60, 4), BLACK);
    p.on(erase, Action::Erase);

    let signs = keys == Keys::Signs;
    let to = if signs { Keys::Small } else { Keys::Signs };
    change(p, Rect::new(1, row(4), 160, tall), if signs { "abc" } else { "#+=" }, false, to);
    let last = if all && signs { ['"', '\\', '/'] } else { [',', '.', '/'] };
    let space = Rect::new(165, row(4), 300, tall);
    p.canvas.round_box(Rect::new(space.x, space.y + 12, space.w, space.h - 24), ROUND, 2, SOFT, WHITE);
    p.middle(space, "space", soft(sans(32)));
    p.on(space, Action::Key(' '));
    for (i, letter) in last.into_iter().enumerate() {
        key(p, Rect::new(475 + i as i32 * TOUCH, row(4), TOUCH, tall), letter);
    }
    let go = Rect::new(797, row(4), WIDTH - 797, tall);
    let shown = Rect::new(go.x, go.y + 10, go.w - 20, go.h - 20);
    p.canvas.round(shown, ROUND, BLACK);
    p.middle(shown, done, Style { grey: WHITE, ..sans(38) });
    p.on(go, action);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::touched;
    use vid_gfx::{Canvas, Type};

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
            let inside = area.x >= 0 && area.y >= 0 && area.right() <= WIDTH && area.bottom() <= HEIGHT;
            assert!(inside, "{action:?} reaches too far: {area:?}");
        }
        painter.touch
    }

    fn network(name: &str, known: bool, secured: bool) -> Network {
        Network { name: name.into(), strength: 3, known, secured, ..Network::default() }
    }

    #[test]
    fn every_letter_of_a_password_can_be_typed() {
        let mut found: Vec<char> = Vec::new();
        for keys in [Keys::Small, Keys::Capitals, Keys::Signs] {
            let areas = touch(|p| keyboard(p, keys, ("Join", Action::Join)));
            for (area, action) in &areas {
                assert_eq!(touched(&areas, area.x + area.w / 2, area.y + area.h / 2), Some(*action));
            }
            found.extend(areas.iter().filter_map(|area| if let Action::Key(key) = area.1 { Some(key) } else { None }));
        }
        let missing: String = (' '..='~').filter(|letter| !found.contains(letter)).collect();
        assert_eq!(missing, "\"\\");
    }

    #[test]
    fn the_list_works_with_any_number_and_any_names() {
        let mut it = Wifi::new(None, || {});
        it.state.on = true;
        for count in [0, 1, 7, 8, 30] {
            let name = |i: usize| {
                ["Home", "", "A name that goes on and on and on and on, and is never short"][i % 3].to_owned()
            };
            it.networks = (0..count).map(|i| network(&format!("{}{i}", name(i)), i % 2 == 0, i % 5 != 0)).collect();
            it.state.network = (count > 3).then(|| it.networks[3].name.clone());
            for said in ["", "\u{201c}Home\u{201d} did not let the Kindle in. Is the password right?"] {
                it.said = said.into();
                let areas = touch(|p| wifi(p, &it, 0));
                let shown = areas.iter().filter(|area| matches!(area.1, Action::Network(_))).count();
                assert_eq!(shown, count.min(LINES));
            }
            if count > 3 {
                assert_eq!(it.shown()[0].name, it.networks[3].name);
            }
        }
        it.state = State::default();
        assert!(!touch(|p| wifi(p, &it, 0)).iter().any(|area| matches!(area.1, Action::Network(_))));
    }

    #[test]
    fn the_panel_shows_only_what_there_is() {
        let status = Status { time: "9:05".into(), battery: 70, charging: false, light: None, wifi: None };
        let light = Some(Light { level: 3, most: 24 });
        for (wifi, tailscale, light, count) in
            [(None, None, None, 2), (Some((true, "Home")), Some(false), light, 6), (None, Some(true), None, 3)]
        {
            let areas = touch(|p| panel(p, &Panel { status: &status, wifi, tailscale, light, dark: false }));
            assert_eq!(areas.len(), count);
            for (area, action) in &areas[1..] {
                assert_eq!(touched(&areas, area.x + area.w / 2, area.y + area.h / 2), Some(*action));
            }
        }
    }
}
