//! Settings: a bar for the light, round buttons, and a small page behind some of them.

use crate::rest::Kind;
use crate::screens::{ACROSS, Light, Look, header, look_rows, steps, title, top};
use crate::ui::{Action, EDGE, Painter, TOUCH, sans, serif, soft};
use crate::update::{self, Updates};
use vid_gfx::{BLACK, Rect, Style, WHITE};

/// What has a page of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Text,
    Time,
    Updates,
}

/// What Settings shows.
pub struct Choices<'a> {
    pub open: Option<Group>,
    pub look: &'a Look,
    pub light: Option<Light>,
    pub dark: bool,
    /// Whether Wi-Fi is on and what it does; None if there is none.
    pub wifi: Option<(bool, &'a str)>,
    pub sleep: Kind,
    /// Whether vid starts by itself, if it can.
    pub alone: Option<bool>,
    pub time: &'a str,
    /// Minutes from UTC, and whether the machine has set it.
    pub zone: (i32, bool),
    pub updates: &'a Updates,
}

/// The signs in the buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sign {
    Theme,
    Wifi,
    Text,
    Home,
    Moon,
    Clock,
    Power,
    Flask,
    Drive,
    Net,
    Prompt,
    Update,
}

/// How tall a bar is. A finger has more room than that, a whole row.
const SLIM: i32 = 54;
/// Half as wide as a button.
pub const ROUND: i32 = 78;
/// The middle of the first row, right under the title.
pub const FIRST: i32 = 148 + ROUND;
/// From one row of buttons to the next.
const ROW: i32 = 320;

pub fn settings(p: &mut Painter, has: &Choices) {
    let automatic = if has.zone.1 { format!("{}, automatic", has.time) } else { has.time.to_owned() };
    match has.open {
        None => {}
        Some(Group::Text) => {
            header(p, "Settings", Action::Settings);
            title(p, "Text", "");
            look_rows(p, 270, has.look);
            return;
        }
        Some(Group::Time) => {
            header(p, "Settings", Action::Settings);
            title(p, "Time", &automatic);
            let area = Rect::new(EDGE, 270, ACROSS, TOUCH);
            p.line(area.x, area.y, area.w);
            p.left(area.x, area.y + 65, "Time zone", sans(36));
            let (less, more) = steps(p, area, Action::Zone);
            let zone = has.zone.0;
            let sign = if zone < 0 { '\u{2212}' } else { '+' };
            let zone = format!("UTC {sign}{}:{:02}", zone.abs() / 60, zone.abs() % 60);
            p.middle(Rect { x: less.right(), w: more.x - less.right(), ..area }, &zone, sans(32));
            return;
        }
        Some(Group::Updates) => return update::screen(p, has.updates),
    }
    top(p, "Settings", "");
    let mut y = FIRST;
    if let Some(light) = has.light {
        light_bar(p, 136, light);
        y = 136 + TOUCH + 30 + ROUND;
    }
    let sleep = match has.sleep {
        Kind::Cover => "Book cover",
        Kind::Pictures => "Your pictures",
        Kind::Page => "Your page",
        Kind::Words => "Your words",
    };
    let size = format!("Size {}", has.look.text);
    let (version, new) = (has.updates.brief(), has.updates.is_new());
    let buttons = [
        Some((Sign::Theme, "Dark", if has.dark { "On" } else { "Off" }, has.dark, Action::Dark(!has.dark))),
        has.wifi.map(|(on, words)| (Sign::Wifi, "Wi-Fi", words, on, Action::Wifi)),
        Some((Sign::Text, "Text", &*size, false, Action::Group(Group::Text))),
        Some((Sign::Home, "Home", "Arrange widgets", false, Action::Arrange(crate::home::Tap::Start))),
        Some((Sign::Moon, "Sleep screen", sleep, false, Action::SleepScreens)),
        Some((Sign::Clock, "Time", &*automatic, false, Action::Group(Group::Time))),
        Some((Sign::Power, "Power", "Sleep, restart, off", false, Action::Power)),
        has.updates.is_here().then_some((Sign::Update, "Updates", &*version, new, Action::Group(Group::Updates))),
        // Once it does, that is how the Kindle works, and no setting any more.
        (has.alone == Some(false)).then_some((Sign::Flask, "Start by itself", "Off", false, Action::Alone)),
    ];
    grid(p, y, buttons.into_iter().flatten());
}

/// What a round button shows: its sign, its name, what it is set to, whether it is on,
/// and what it does.
pub type Button<'a> = (Sign, &'a str, &'a str, bool, Action);

/// Round buttons, three in a row. `y` is the middle of the first row.
pub fn grid<'a>(p: &mut Painter, y: i32, buttons: impl IntoIterator<Item = Button<'a>>) {
    let wide = ACROSS / 3;
    for (i, (sign, name, value, on, action)) in buttons.into_iter().enumerate() {
        let i = i as i32;
        let (x, y) = (EDGE + i % 3 * wide + wide / 2, y + i / 3 * ROW);
        button(p, (x, y), sign, on);
        p.middle(Rect::new(x - wide / 2, y + 96, wide, 44), name, sans(36));
        let value = p.text.shorten(value, sans(27), wide - 24);
        p.middle(Rect::new(x - wide / 2, y + 142, wide, 36), &value, soft(sans(27)));
        p.on(Rect::new(x - wide / 2, y - ROUND - 16, wide, 280), action);
    }
}

/// How far along a bar a finger at `x` is, from 0 to 1. Its round ends count as the
/// first and the last place.
pub fn along(area: Rect, x: i32) -> f32 {
    ((x - area.x - SLIM / 2) as f32 / (area.w - SLIM) as f32).clamp(0.0, 1.0)
}

/// A bar that follows the finger, in the middle of `area`, which is all its own. It is
/// filled up to `part`, or empty. `stops` is how many places it has, if they are few.
pub fn slider(p: &mut Painter, area: Rect, part: Option<f32>, stops: u32, action: Action) {
    let bar = Rect { y: area.y + (area.h - SLIM) / 2, h: SLIM, ..area };
    let place = |part: f32| ((bar.w - SLIM) as f32 * part) as i32;
    p.canvas.round_box(bar, SLIM / 2, 3, BLACK, WHITE);
    for i in 0..stops {
        let x = bar.x + SLIM / 2 + place(i as f32 / (stops - 1) as f32);
        p.canvas.round(Rect::new(x - 4, bar.y + SLIM / 2 - 4, 8, 8), 4, BLACK);
    }
    if let Some(part) = part {
        p.canvas.round(Rect { w: SLIM + place(part), ..bar }, SLIM / 2, BLACK);
    }
    p.on(area, action);
}

/// The bar of the light from edge to edge, with a sun in its left end. It takes a row.
pub fn light_bar(p: &mut Painter, top: i32, light: Light) {
    let area = Rect::new(EDGE, top, ACROSS, TOUCH);
    slider(p, area, light.shown(), 0, Action::LightAt);
    let ink = if light.level > 0 { WHITE } else { BLACK };
    let c = ((area.x + SLIM / 2 + 3) as f32, (area.y + area.h / 2) as f32);
    ring(p, c, 7.0, 0.0, (0.0, 360.0), ink);
    for ray in 0..8 {
        let (dy, dx) = (ray as f32 * 45.0).to_radians().sin_cos();
        let at = |far: f32, side: f32| (c.0 + dx * far - dy * side, c.1 + dy * far + dx * side);
        p.canvas.shape(&[at(10.5, 1.5), at(16.0, 1.5), at(16.0, -1.5), at(10.5, -1.5)], ink);
    }
}

/// A round button, black if what it stands for is on.
fn button(p: &mut Painter, (x, y): (i32, i32), what: Sign, on: bool) {
    let area = Rect::new(x - ROUND, y - ROUND, 2 * ROUND, 2 * ROUND);
    p.once(&(what, on), area, |p| {
        let (ink, paper) = if on { (WHITE, BLACK) } else { (BLACK, WHITE) };
        if what == Sign::Flask {
            let out = ROUND as f32;
            for i in 0..18 {
                let from = i as f32 * 20.0;
                ring(p, (x as f32, y as f32), out, out - 3.5, (from, from + 11.0), 0x55);
            }
        } else {
            p.canvas.round_box(area, ROUND, 3, BLACK, paper);
        }
        sign(p, what, (x, y), ink, paper);
        area
    });
}

/// A part of a ring, between two angles from the right, clockwise.
fn ring(p: &mut Painter, (x, y): (f32, f32), out: f32, inside: f32, (from, to): (f32, f32), grey: u8) {
    const STEPS: i32 = 40;
    let at = |far: f32, i: i32| {
        let (dy, dx) = (from + (to - from) * i as f32 / STEPS as f32).to_radians().sin_cos();
        (x + far * dx, y + far * dy)
    };
    let mut corners: Vec<_> = (0..=STEPS).map(|i| at(out, i)).collect();
    corners.extend((0..=STEPS).rev().map(|i| at(inside, i)));
    p.canvas.shape(&corners, grey);
}

fn sign(p: &mut Painter, sign: Sign, (x, y): (i32, i32), ink: u8, paper: u8) {
    const ROUND: (f32, f32) = (0.0, 360.0);
    let c = (x as f32, y as f32);
    match sign {
        Sign::Theme => {
            ring(p, c, 25.0, 20.5, ROUND, ink);
            ring(p, c, 21.0, 0.0, (-90.0, 90.0), ink);
        }
        Sign::Wifi => {
            let c = (c.0, c.1 + 17.0);
            for far in [13.0, 25.0, 37.0] {
                ring(p, c, far + 5.0, far, (-135.0, -45.0), ink);
            }
            ring(p, c, 5.5, 0.0, ROUND, ink);
        }
        Sign::Text => p.middle(Rect::new(x - 40, y - 34, 80, 68), "Aa", Style { grey: ink, ..serif(50) }),
        Sign::Home => {
            for (a, b, w, h) in [(-25, -25, 22, 32), (3, -25, 22, 14), (3, -5, 22, 30), (-25, 13, 22, 12)] {
                p.canvas.round_box(Rect::new(x + a, y + b, w, h), 4, 4, ink, paper);
            }
        }
        Sign::Moon => {
            ring(p, c, 24.0, 0.0, ROUND, ink);
            ring(p, (c.0 + 11.0, c.1 - 7.0), 20.0, 0.0, ROUND, paper);
        }
        Sign::Clock => {
            ring(p, c, 25.0, 20.5, ROUND, ink);
            p.canvas.round(Rect::new(x - 2, y - 15, 5, 18), 2, ink);
            p.canvas.round(Rect::new(x - 2, y - 2, 15, 5), 2, ink);
        }
        Sign::Power => {
            ring(p, (c.0, c.1 + 3.0), 24.0, 19.0, (-55.0, 235.0), ink);
            p.canvas.round(Rect::new(x - 2, y - 26, 5, 27), 2, ink);
        }
        Sign::Flask => {
            let at = |dx: f32, dy: f32| (c.0 + dx, c.1 + dy);
            let glass =
                [at(-9.0, -24.0), at(9.0, -24.0), at(9.0, -6.0), at(24.0, 24.0), at(-24.0, 24.0), at(-9.0, -6.0)];
            let empty = [at(-4.5, -20.0), at(4.5, -20.0), at(4.5, -5.0), at(10.0, 6.0), at(-10.0, 6.0), at(-4.5, -5.0)];
            p.canvas.shape(&glass, ink);
            p.canvas.shape(&empty, paper);
        }
        // Two drives, one on the other, each with its light.
        Sign::Drive => {
            for top in [-24, 3] {
                p.canvas.round_box(Rect::new(x - 28, y + top, 56, 22), 7, 4, ink, paper);
                p.canvas.round(Rect::new(x + 13, y + top + 8, 6, 6), 3, ink);
                p.canvas.round(Rect::new(x - 19, y + top + 9, 20, 4), 2, ink);
            }
        }
        // Three machines that see each other.
        Sign::Net => {
            let ends = [(0.0, -20.0), (-22.0, 17.0), (22.0, 17.0)].map(|(dx, dy)| (c.0 + dx, c.1 + dy));
            for i in 0..3 {
                let (a, b) = (ends[i], ends[(i + 1) % 3]);
                let far = (b.0 - a.0).hypot(b.1 - a.1);
                let (dx, dy) = ((b.1 - a.1) / far * 2.0, (a.0 - b.0) / far * 2.0);
                let line = [(a.0 + dx, a.1 + dy), (b.0 + dx, b.1 + dy), (b.0 - dx, b.1 - dy), (a.0 - dx, a.1 - dy)];
                p.canvas.shape(&line, ink);
            }
            for end in ends {
                ring(p, end, 10.0, 0.0, ROUND, ink);
                ring(p, end, 5.5, 0.0, ROUND, paper);
            }
        }
        // Down, into a tray.
        Sign::Update => {
            p.canvas.round(Rect::new(x - 2, y - 27, 5, 34), 2, ink);
            let at = |dx: f32, dy: f32| (c.0 + dx + 0.5, c.1 + dy);
            let arrow = [at(-14.0, -4.0), at(-10.6, -7.4), at(0.0, 3.2), at(10.6, -7.4), at(14.0, -4.0), at(0.0, 10.0)];
            p.canvas.shape(&arrow, ink);
            for (dx, dy, w, h) in [(-24, 8, 5, 18), (20, 8, 5, 18), (-24, 21, 49, 5)] {
                p.canvas.round(Rect::new(x + dx, y + dy, w, h), 2, ink);
            }
        }
        Sign::Prompt => {
            p.canvas.round_box(Rect::new(x - 31, y - 25, 62, 50), 9, 4, ink, paper);
            let at = |dx: f32, dy: f32| (c.0 + dx, c.1 + dy);
            let arrow =
                [at(-18.0, -11.0), at(-14.8, -14.2), at(-3.0, -2.0), at(-14.8, 10.2), at(-18.0, 7.0), at(-9.3, -2.0)];
            p.canvas.shape(&arrow, ink);
            p.canvas.round(Rect::new(x + 1, y + 8, 18, 4), 2, ink);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{BAR, HEIGHT, WIDTH, touched};
    use vid_gfx::{Canvas, Type};

    /// It is there, but nothing asks it for anything.
    fn updater() -> Option<vid_sync::update::Updater> {
        let there = || std::path::PathBuf::from("/bin/sh");
        vid_sync::update::Updater::new(vid_sync::update::Source {
            web: vid_sync::Web::new(there(), None, |_| {})?,
            address: String::new(),
            key: "",
            program: there(),
            folder: std::env::temp_dir().join("vid-no-update"),
            openssl: there(),
            gunzip: there(),
            prepare: |_| {},
        })
    }

    #[test]
    fn every_button_can_be_hit() {
        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
        let look = Look { text: 3, line: 3, margin: 2, steps: 6 };
        let light = Some(Light { level: 6, most: 24 });
        let pages = [(None, 10), (Some(Group::Text), 4), (Some(Group::Time), 3), (Some(Group::Updates), 2)];
        let updates = Updates::new(updater(), || {});
        for (all, dark, alone) in
            [(true, false, false), (true, true, false), (true, false, true), (false, false, false)]
        {
            for (open, count) in pages {
                canvas.fill(canvas.area(), WHITE);
                let mut p = Painter::new(&mut canvas, &mut text);
                let has = Choices {
                    open,
                    look: &look,
                    light: light.filter(|_| all),
                    dark,
                    wifi: all.then_some((true, "A network with a very long name indeed")),
                    sleep: Kind::Pictures,
                    alone: all.then_some(alone),
                    time: "20:05",
                    zone: (-570, all),
                    updates: &updates,
                };
                settings(&mut p, &has);
                let less = if open.is_some() { 0 } else { u32::from(alone) as usize + if all { 0 } else { 3 } };
                assert_eq!(p.touch.len(), count - less);
                for (area, action) in &p.touch {
                    assert!(area.w >= TOUCH && area.h >= TOUCH && area.x >= 0 && area.right() <= WIDTH);
                    assert!(area.bottom() <= BAR, "{action:?} is under the bar");
                    assert_eq!(touched(&p.touch, area.x + area.w / 2, area.y + area.h / 2), Some(*action));
                }
            }
        }
    }

    #[test]
    fn the_light_follows_the_finger() {
        let area = Rect::new(EDGE, 0, ACROSS, TOUCH);
        for most in [24, 10, 3] {
            let light = Light { level: 0, most };
            let at = |x| light.with_part(along(area, x));
            let levels: Vec<u32> = (0..WIDTH).map(|x| at(x).level).collect();
            assert!(levels.is_sorted() && levels[EDGE as usize + 30] == 0 && levels[WIDTH as usize - 1] == most);
            // Every level can be chosen, and none needs a steady hand.
            assert!((0..=most).all(|level| levels.iter().filter(|&&other| other == level).count() > 18));
            // The bar ends under the finger, as near as the levels allow.
            let off = (300..900).map(|x| (at(x).part() - along(area, x)).abs()).fold(0.0, f32::max);
            assert!(most < 10 || off < 0.7 / most as f32 + 0.05, "{most}: {off}");
        }
    }
}
