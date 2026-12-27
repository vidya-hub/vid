//! Decides what to refresh and how. Every change is shown with one refresh,
//! without flashing. Only what follows a finger or a keyboard is shown in quick
//! black and white first, and smoothed when that is over.
//!
//! In the dark every change is two refreshes at once: the fast one for what becomes
//! black or white, which begins at once, and the smooth one for the greys at the edges
//! of letters. It also cleans up behind the letters, see `READY`.
//!
//! Parts of the screen that lie apart are refreshed side by side: the panel can
//! do that, and a tap in one place does not have to wait for another.

use std::io::{Result, Write};
use std::time::{Duration, Instant};
use vid::ui::{HEIGHT, WIDTH};
use vid_hal::epdc::{Rect, Waveform};

/// Rows the screen has.
pub const ROWS: u32 = HEIGHT as u32;

const WIDE: usize = WIDTH as usize;
const TALL: usize = HEIGHT as usize;
const ALL: u32 = (WIDE * TALL) as u32;

/// How long the panel takes for a quick refresh and for a smooth one, at first.
/// It depends on how warm it is, so vid goes by what it sees.
const QUICK: Duration = Duration::from_millis(383);
const SMOOTH: Duration = Duration::from_millis(666);
/// Areas are kept apart if so many rows between them stay as they are.
const APART: usize = 24;
/// And not more of them, because each has to be handed to the panel.
const AREAS: usize = 4;
/// Traces are only taken away where this part of the screen changes. A whole
/// screen has 100.
const WORTH: u32 = 6;
/// What e-ink leaves behind adds up. After so much of it, a large change is shown
/// with a flash. A page that takes traces away counts 25, one that may leave them 100.
/// In the dark there is never one, because all of the screen would turn white for a
/// moment, as if the theme changed. Sleeping and waking draw everything anew anyway.
const TRACES: u32 = 2400;
/// Where white letters were, the black dots beside them stay a little too light: they
/// were not to change, so nothing was done to them. The panel can be told that such a
/// dot is almost black. The fast refresh takes note of that, but does nothing (its
/// table has no pulse for it, at any temperature). When the letter goes, the way from
/// almost black to black is a short push to black and nothing else. Black on white,
/// as everything here.
const READY: u8 = 0xEE;
/// Shortest and longest time between looks at whether the screen is still ours.
const LOOK: Duration = Duration::from_secs(1);
const LOOK_RARELY: Duration = Duration::from_secs(64);

/// The screen's memory and its refresh requests.
pub trait Glass {
    /// Bytes from one row to the next.
    fn stride(&self) -> usize;
    /// Returns once the panel has taken the picture for the last refresh, so that
    /// the memory can be changed again.
    fn taken(&mut self);
    /// Returns once a refresh has finished.
    fn finished(&mut self, marker: u32);
    /// Every dot is changed with `turn` on the way, see `vid_gfx::turned`.
    fn write_rows(&mut self, frame: &[u8], first: usize, end: usize, turn: u8);
    fn read_row(&self, row: usize, into: &mut [u8]);
    /// Starts showing an area. Returns a marker for `finished`.
    fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<u32>;
}

impl<G: Glass> Glass for &mut G {
    fn stride(&self) -> usize {
        (**self).stride()
    }
    fn taken(&mut self) {
        (**self).taken();
    }
    fn finished(&mut self, marker: u32) {
        (**self).finished(marker);
    }
    fn write_rows(&mut self, frame: &[u8], first: usize, end: usize, turn: u8) {
        (**self).write_rows(frame, first, end, turn);
    }
    fn read_row(&self, row: usize, into: &mut [u8]) {
        (**self).read_row(row, into);
    }
    fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<u32> {
        (**self).refresh(area, waveform, flash)
    }
}

/// What became of a new picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// It is the same as before.
    Same,
    Yes,
    /// The panel is still busy there. Ask again then.
    Later(Instant),
}

/// A refresh under way.
#[derive(Clone, Copy)]
struct Flight {
    area: Rect,
    waveform: Waveform,
    marker: u32,
    sent: Instant,
}

pub struct Panel<G> {
    pub glass: G,
    /// The picture as vid drew it.
    picture: Vec<u8>,
    /// What we last put in the screen's memory. In the dark that has it turned around,
    /// and here it is still black on white, so everything below works as in the light.
    frame: Vec<u8>,
    /// In the dark: the same in the panel's own greys, with the dots that are `READY`, and
    /// without greys that are yet to come. This is what is in the screen's memory then.
    sent: Vec<u8>,
    turn: u8,
    /// Some of it is still only black and white, and may be smoothed from then on.
    rough: bool,
    smoothing: Instant,
    flights: Vec<Flight>,
    quick: Duration,
    smooth: Duration,
    traces: u32,
    look: Duration,
    looked: Instant,
}

impl<G: Glass> Panel<G> {
    pub fn new(glass: G, now: Instant) -> Panel<G> {
        let frame = vec![255; glass.stride() * TALL];
        Panel {
            glass,
            picture: vec![255; WIDE * TALL],
            sent: frame.clone(),
            frame,
            turn: vid_gfx::turned(false),
            rough: false,
            smoothing: now,
            flights: Vec::new(),
            quick: QUICK,
            smooth: SMOOTH,
            traces: 0,
            look: LOOK,
            looked: now,
        }
    }

    /// White on black from now on, or black on white. True if that is new: then all of
    /// the screen has to be shown again.
    pub fn darken(&mut self, dark: bool) -> bool {
        std::mem::replace(&mut self.turn, vid_gfx::turned(dark)) != self.turn
    }

    fn dark(&self) -> bool {
        self.turn == vid_gfx::turned(true)
    }

    /// The refresh that leaves the paper alone.
    fn still(&self) -> Waveform {
        if self.dark() { Waveform::Gl16Dark } else { Waveform::Gl16 }
    }

    fn takes(&self, waveform: Waveform) -> Duration {
        match waveform {
            Waveform::Du => self.quick,
            Waveform::DuFirm => self.quick.mul_f32(1.25),
            _ => self.smooth,
        }
    }

    /// Until when the panel is busy in one of these areas, if it is.
    fn busy(&mut self, areas: &[Rect], now: Instant) -> Option<Instant> {
        let under = self.flights.iter().filter(|flight| areas.iter().any(|area| area.touches(flight.area)));
        under.map(|flight| flight.sent + self.takes(flight.waveform)).max().filter(|&end| end > now)
    }

    /// Shows what has changed since the last picture. `quick` is for what moves
    /// with a finger. All of it is shown at once, so if the panel is still busy in
    /// a part of it, all of it waits.
    pub fn show(&mut self, picture: &[u8], quick: bool, now: Instant) -> Result<Shown> {
        let stride = self.glass.stride();
        if quick {
            let areas = differences(&self.picture, WIDE, picture);
            if areas.is_empty() {
                return Ok(Shown::Same);
            }
            // An outline can reach across the screen and still be little.
            let size: u32 = areas.iter().map(|area| area.w * area.h).sum();
            if size <= ALL * 6 / 10 || changed(&self.picture, picture) < WIDE * TALL / 4 {
                if let Some(end) = self.busy(&areas, now) {
                    return Ok(Shown::Later(end));
                }
                for &area in &areas {
                    let mut y = area.y as usize;
                    let (old, x) = (&self.picture, area.x as usize);
                    copy(picture, WIDE, &mut self.frame, stride, area, |from, to| {
                        sharpen(from, &old[y * WIDE + x..][..from.len()], to, y);
                        y += 1;
                    });
                    copy(picture, WIDE, &mut self.picture, WIDE, area, |from, to| to.copy_from_slice(from));
                }
                (self.rough, self.smoothing) = (true, now);
                if self.dark() {
                    self.send_dark(&areas, true)?;
                } else {
                    self.send(&areas.iter().map(|&area| (area, Waveform::Du, false)).collect::<Vec<_>>())?;
                }
                return Ok(Shown::Yes);
            }
        }
        // Against what is on the screen, so what is still rough is among it.
        let areas = differences(&self.frame, stride, picture);
        if areas.is_empty() {
            self.picture.copy_from_slice(picture);
            self.rough = false;
            return Ok(Shown::Same);
        }
        if let Some(end) = self.busy(&areas, now) {
            return Ok(Shown::Later(end));
        }
        let was_rough = std::mem::take(&mut self.rough);
        let large = areas.iter().any(|area| area.w * area.h > ALL * 6 / 10);
        if large && !self.dark() && self.traces >= TRACES {
            // This needs all of the screen to itself.
            if let Some(end) = self.busy(&[whole()], now) {
                self.rough = was_rough;
                return Ok(Shown::Later(end));
            }
            self.show_all(picture)?;
            return Ok(Shown::Yes);
        }
        let how = |area: Rect| (area, if self.cleans(area, picture) { Waveform::Reagl } else { self.still() }, false);
        let parts: Vec<_> = areas.iter().map(|&area| how(area)).collect();
        self.picture.copy_from_slice(picture);
        for &area in &areas {
            copy(picture, WIDE, &mut self.frame, stride, area, |from, to| to.copy_from_slice(from));
        }
        if self.dark() {
            self.send_dark(&areas, false)?
        } else {
            self.send(&parts)?
        }
        Ok(Shown::Yes)
    }

    /// Whether traces should be taken away while an area changes. That touches all
    /// of its dots, and black ones that stay would be seen to move.
    fn cleans(&self, area: Rect, picture: &[u8]) -> bool {
        // It only knows traces on white.
        if self.dark() || area.w * area.h < ALL * WORTH / 100 {
            return false;
        }
        let (stride, x, w) = (self.glass.stride(), area.x as usize, area.w as usize);
        let (mut new, mut dark) = (0, 0);
        // One row in four says enough.
        for y in (area.y as usize..(area.y + area.h) as usize).step_by(4) {
            let rows = self.frame[y * stride + x..][..w].iter().zip(&picture[y * WIDE + x..][..w]);
            // Small sums, which a processor does many of at a time.
            for (new_here, dark_here) in rows.map(|(old, to)| (u8::from(old != to), u8::from(old == to && *to < 128))) {
                new += u32::from(new_here);
                dark += u32::from(dark_here);
            }
        }
        dark * 5 <= new
    }

    /// Smooths what was shown quickly, once the screen is free.
    pub fn settle(&mut self, now: Instant) -> Result<()> {
        if !self.rough || now < self.smoothing {
            return Ok(());
        }
        let stride = self.glass.stride();
        let areas = differences(&self.frame, stride, &self.picture);
        if let Some(end) = self.busy(&areas, now) {
            self.smoothing = end;
            return Ok(());
        }
        self.rough = false;
        for &area in &areas {
            copy(&self.picture, WIDE, &mut self.frame, stride, area, |from, to| to.copy_from_slice(from));
        }
        if self.dark() {
            return self.send_dark(&areas, false);
        }
        // Letters are black already. Only their edges change.
        self.send(&areas.iter().map(|&area| (area, self.still(), false)).collect::<Vec<_>>())
    }

    /// Draws everything again with a flash, which clears every trace. Also for when
    /// something else has used the screen.
    pub fn show_all(&mut self, picture: &[u8]) -> Result<()> {
        self.picture.copy_from_slice(picture);
        self.redraw(whole(), Waveform::Gc16, true)?;
        self.traces = 0;
        Ok(())
    }

    /// Quietly puts back some rows another program has drawn over.
    pub fn repair(&mut self, rows: Rect) -> Result<()> {
        self.redraw(rows, self.still(), false)
    }

    fn redraw(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<()> {
        let stride = self.glass.stride();
        copy(&self.picture, WIDE, &mut self.frame, stride, area, |from, to| to.copy_from_slice(from));
        let rows = area.y as usize * stride..(area.y + area.h) as usize * stride;
        self.sent[rows.clone()].iter_mut().zip(&self.frame[rows]).for_each(|(sent, dot)| *sent = shade(*dot));
        self.rough &= area != whole();
        self.send(&[(area, waveform, flash)])
    }

    /// Shows what is new in the frame, white on black. `quick` is for what has no greys
    /// yet, or will have them later.
    fn send_dark(&mut self, areas: &[Rect], quick: bool) -> Result<()> {
        let stride = self.glass.stride();
        // The dots beside those that change are part of it.
        let grown = |area: &Rect| {
            let (x, y) = (area.x.saturating_sub(1), area.y.saturating_sub(1));
            let (right, bottom) = ((area.x + area.w + 1).min(WIDTH as u32), (area.y + area.h + 1).min(ROWS));
            Rect { x, y, w: right - x, h: bottom - y }
        };
        let areas: Vec<Rect> = areas.iter().map(grown).collect();
        let mut parts = areas.clone();
        parts.retain(|&area| plain(&self.frame, &mut self.sent, stride, area));
        let firm = if quick { Waveform::Du } else { Waveform::DuFirm };
        self.send(&parts.into_iter().map(|area| (area, firm, false)).collect::<Vec<_>>())?;
        if quick {
            return Ok(());
        }
        let mut parts = areas;
        parts.retain(|&area| greys(&self.frame, &mut self.sent, stride, area));
        let greys: Vec<_> = parts.into_iter().map(|area| (area, self.still(), false)).collect();
        // Both work on the same place, but never on the same dots.
        self.send(&greys)
    }

    fn send(&mut self, parts: &[(Rect, Waveform, bool)]) -> Result<()> {
        if parts.is_empty() {
            return Ok(());
        }
        // These two modes need what is there to be finished. For the others the
        // panel itself takes care of that.
        let fussy = |&(area, waveform, _): &(Rect, Waveform, bool)| {
            matches!(waveform, Waveform::Reagl | Waveform::Gc16).then_some(area)
        };
        let fussy: Vec<Rect> = parts.iter().filter_map(fussy).collect();
        let under = self.flights.iter().filter(|flight| fussy.iter().any(|area| area.touches(flight.area)));
        // The last to end comes first, and the others are over then.
        let mut under: Vec<Flight> = under.copied().collect();
        under.sort_by_key(|flight| std::cmp::Reverse(flight.sent + self.takes(flight.waveform)));
        for (i, flight) in under.into_iter().enumerate() {
            if i == 0 { self.wait(flight) } else { self.glass.finished(flight.marker) }
        }
        self.glass.taken();
        for &(area, waveform, flash) in parts {
            let frame = if self.dark() { &self.sent } else { &self.frame };
            self.glass.write_rows(frame, area.y as usize, (area.y + area.h) as usize, self.turn);
            let marker = self.glass.refresh(area, waveform, flash)?;
            // Whatever was under way here is over, or is part of this one.
            self.flights.retain(|flight| !flight.area.touches(area));
            self.flights.push(Flight { area, waveform, marker, sent: Instant::now() });
            let share = area.w * area.h * 100 / ALL;
            self.traces += if waveform == Waveform::Reagl { share / 4 } else { share };
        }
        Ok(())
    }

    /// Waits for a refresh, and learns how long one takes.
    fn wait(&mut self, flight: Flight) {
        let begun = Instant::now();
        self.glass.finished(flight.marker);
        let known = self.takes(flight.waveform);
        let took = flight.sent.elapsed();
        let better = if begun.elapsed() > Duration::from_millis(6) {
            // It ended just now.
            took.clamp(known / 2, known * 2)
        } else if took < known.mul_f32(1.1) {
            // It had ended already, so perhaps it takes less.
            known.mul_f32(0.97).max(Duration::from_millis(200))
        } else {
            known
        };
        match flight.waveform {
            Waveform::Du => self.quick = better,
            // It is longer, so it says less about the others.
            Waveform::DuFirm => {}
            _ => self.smooth = better,
        }
    }

    /// For the log.
    pub fn write_times(&self, log: &mut impl Write) -> Result<()> {
        let (quick, smooth) = (self.quick.as_millis(), self.smooth.as_millis());
        writeln!(log, "the screen needs about {smooth} ms for a page and {quick} ms while typing")
    }

    /// The rows another program has drawn over, if any. Looks now and then, at
    /// one row in eight, and less often if it keeps happening.
    pub fn covered(&mut self, now: Instant) -> Option<Rect> {
        if self.rough || now.duration_since(self.looked) < self.look || self.busy(&[whole()], now).is_some() {
            return None;
        }
        self.looked = now;
        let stride = self.glass.stride();
        let mut row = vec![0; stride];
        let mut covered = (0..TALL).step_by(8).filter(|&y| {
            self.glass.read_row(y, &mut row);
            let frame = if self.dark() { &self.sent } else { &self.frame };
            row[..WIDE].iter().zip(&frame[y * stride..]).any(|(seen, ours)| *seen != ours ^ self.turn)
        });
        let rows = covered.next().map(|first| (first, covered.next_back().unwrap_or(first)));
        self.look = if rows.is_some() { (self.look * 2).min(LOOK_RARELY) } else { (self.look / 2).max(LOOK) };
        // The rows between those that were looked at may be covered as well.
        let (first, last) = rows?;
        let (first, end) = (first.saturating_sub(7), (last + 8).min(TALL));
        Some(Rect { x: 0, y: first as u32, w: WIDTH as u32, h: (end - first) as u32 })
    }

    /// Nothing is waiting to be smoothed.
    pub fn settled(&self) -> bool {
        !self.rough
    }
}

fn whole() -> Rect {
    Rect { x: 0, y: 0, w: WIDTH as u32, h: HEIGHT as u32 }
}

/// The areas outside which two pictures are the same, from top to bottom. The
/// rows of the first are `stride` apart.
fn differences(old: &[u8], stride: usize, new: &[u8]) -> Vec<Rect> {
    assert!(old.len() == stride * TALL && new.len() == WIDE * TALL);
    // The first and last row of each, and how far they reach.
    let mut areas: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (y, (old, new)) in old.chunks_exact(stride).zip(new.as_chunks::<WIDE>().0).enumerate() {
        let old: &[u8; WIDE] = old[..WIDE].try_into().expect("a row is that long");
        if old == new {
            continue;
        }
        if areas.last().is_none_or(|area| y - area.1 > APART) {
            areas.push((y, y, WIDE, 0));
        }
        let (_, last, left, right) = areas.last_mut().expect("there is one now");
        *last = y;
        // Only what lies outside the area so far can make it larger.
        if let Some(at) = (0..*left).find(|&x| old[x] != new[x]) {
            *left = at;
        }
        if let Some(at) = (*right..WIDE).rev().find(|&x| old[x] != new[x]) {
            *right = at + 1;
        }
    }
    let size = |area: &(usize, usize, usize, usize)| (area.1 + 1 - area.0) * (area.3 - area.2);
    // A new page comes as a whole and not in paragraphs. Of other changes, the
    // closest become one until there are few.
    let most = if areas.iter().map(size).sum::<usize>() > WIDE * TALL / 10 { 1 } else { AREAS };
    while areas.len() > most {
        let gap = |i: &usize| areas[i + 1].0 - areas[*i].1;
        let i = (0..areas.len() - 1).min_by_key(gap).expect("there are several");
        let next = areas.remove(i + 1);
        let area = &mut areas[i];
        *area = (area.0, next.1, area.2.min(next.2), area.3.max(next.3));
    }
    let area = |(first, last, left, right): (usize, usize, usize, usize)| Rect {
        x: left as u32,
        y: first as u32,
        w: (right - left) as u32,
        h: (last + 1 - first) as u32,
    };
    areas.into_iter().map(area).collect()
}

/// Hands each row of an area to `each`, with the same row of the other picture.
fn copy(from: &[u8], wide: usize, to: &mut [u8], stride: usize, area: Rect, mut each: impl FnMut(&[u8], &mut [u8])) {
    let (x, w) = (area.x as usize, area.w as usize);
    let rows = area.y as usize..(area.y + area.h) as usize;
    for y in rows {
        each(&from[y * wide + x..][..w], &mut to[y * stride + x..][..w]);
    }
}

/// A dot as the panel shows it, which only knows 16 greys. The darkest but one, in the
/// dark, is kept free for `READY`.
const fn shade(dot: u8) -> u8 {
    let level = dot >> 4;
    let level = if level == READY >> 4 { level - 1 } else { level };
    level << 4 | level
}

/// For the fast refresh in the dark: takes over all dots of an area that are to be black
/// or white, and makes those beside letters `READY`. Greys stay as they are. True if
/// there is anything new.
fn plain(frame: &[u8], sent: &mut [u8], stride: usize, area: Rect) -> bool {
    let (x, w) = (area.x as usize, area.w as usize);
    // The darkest of a dot and those to its left and right, for three rows. Outside of the
    // area nothing has changed, but it may have letters.
    let mut near = [[255u8; WIDE]; 3];
    let fill = |near: &mut [u8; WIDE], y: usize| {
        let row = &frame[y * stride..][..WIDE];
        near.copy_from_slice(row);
        near[1..].iter_mut().zip(row).for_each(|(near, dot)| *near = (*near).min(*dot));
        near[..WIDE - 1].iter_mut().zip(&row[1..]).for_each(|(near, dot)| *near = (*near).min(*dot));
    };
    let (first, end) = (area.y as usize, (area.y + area.h) as usize);
    if first > 0 {
        fill(&mut near[(first - 1) % 3], first - 1);
    }
    fill(&mut near[first % 3], first);
    let mut any = 0;
    for y in first..end {
        if y + 1 < TALL {
            fill(&mut near[(y + 1) % 3], y + 1);
        } else {
            near[(y + 1) % 3] = [255; WIDE];
        }
        let [a, b, c] = near.each_ref().map(|near| &near[x..x + w]);
        let (new, old) = (&frame[y * stride + x..][..w], &mut sent[y * stride + x..][..w]);
        // Written so that a processor does many dots at a time.
        let near = a.iter().zip(b).zip(c).map(|((a, b), c)| *a.min(b).min(c));
        for ((new, old), near) in new.iter().zip(old).zip(near) {
            let (to, from) = (shade(*new), *old);
            // Only what is black already: from white there is no way to almost black.
            let ready = (near < 0xD0) & (from >= READY);
            let paper = if ready { READY } else { 255 };
            let grey = if to == 0 { 0 } else { from };
            let to = if to == 255 { paper } else { grey };
            any |= to ^ from;
            *old = to;
        }
    }
    any != 0
}

/// The rest of it, for the smooth refresh.
fn greys(frame: &[u8], sent: &mut [u8], stride: usize, area: Rect) -> bool {
    let (x, w) = (area.x as usize, area.w as usize);
    let mut any = 0;
    for y in area.y as usize..(area.y + area.h) as usize {
        for (to, sent) in frame[y * stride + x..][..w].iter().zip(&mut sent[y * stride + x..][..w]) {
            let to = shade(*to);
            let new = if to == 0 || to == 255 { *sent } else { to };
            any |= new ^ *sent;
            *sent = new;
        }
    }
    any != 0
}

/// Black or white for the fast refresh, which cannot show grey. Letters keep
/// their shape. Even areas of light grey, such as highlights, become dots. What
/// is the same as in the `old` row stays as it is, so a cover beside something
/// that moves keeps its greys.
fn sharpen(row: &[u8], old: &[u8], out: &mut [u8], y: usize) {
    /// Spreads dots evenly, so that many of them look like a grey.
    const DOTS: [[u8; 4]; 4] = [[15, 135, 45, 165], [195, 75, 225, 105], [60, 180, 30, 150], [240, 120, 210, 90]];
    let grey = |at: usize| row.get(at).copied().unwrap_or(255);
    for (x, (&old, out)) in old.iter().zip(out).enumerate() {
        let here = grey(x);
        if here == old {
            continue;
        }
        let before = grey(x.wrapping_sub(1));
        let black = if (160..236).contains(&here) && here == before {
            (x + y).is_multiple_of(2)
        } else if [before, here, grey(x + 1)].iter().all(|grey| (24..232).contains(grey)) {
            // Inside a picture. Letters are never grey for three dots.
            here < DOTS[y % 4][x % 4]
        } else {
            here < 160
        };
        *out = if black { 0 } else { 255 };
    }
}

/// How many dots differ between two pictures.
fn changed(old: &[u8], new: &[u8]) -> usize {
    old.iter().zip(new).filter(|(old, new)| old != new).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed_is_refreshed() {
        let old = vec![255; WIDE * TALL];
        let same = |new: &[u8]| differences(&old, WIDE, new);
        assert_eq!(same(&old), []);
        let mut new = old.clone();
        new[100 * WIDE + 50] = 0;
        assert_eq!(same(&new), [Rect { x: 50, y: 100, w: 1, h: 1 }]);
        // Close together is one, and apart are two.
        new[120 * WIDE + 7] = 254;
        new[200 * WIDE + 1071] = 0;
        let (close, apart) = (Rect { x: 7, y: 100, w: 44, h: 21 }, Rect { x: 1071, y: 200, w: 1, h: 1 });
        assert_eq!(same(&new), [close, apart]);
        assert!(!close.touches(apart) && close.touches(Rect { x: 0, y: 0, w: 8, h: 121 }));
        // The nearest become one.
        (3..9).for_each(|i| new[i * 100 * WIDE] = 0);
        new[1240 * WIDE] = 0;
        let areas = same(&new);
        assert_eq!(areas.len(), AREAS);
        assert_eq!(areas.last(), Some(&Rect { x: 0, y: 1240, w: 1, h: 1 }));
        // Paragraphs are one page.
        let mut page = old.clone();
        (0..9).for_each(|i| page[(100 + i * 140) * WIDE + 70..][..90 * WIDE].fill(0));
        assert_eq!(same(&page), [Rect { x: 0, y: 100, w: 1072, h: 1211 }]);
        assert_eq!(same(&vec![0; WIDE * TALL]), [whole()]);
        // The screen's own memory has longer rows.
        assert_eq!(differences(&vec![255; (WIDE + 16) * TALL], WIDE + 16, &old), []);
    }

    #[test]
    fn the_quick_picture_keeps_letters_and_highlights_visible() {
        // White, the edge of a letter, black, then a highlight.
        let row = [255, 255, 200, 90, 0, 0, 200, 200, 200, 200, 200, 255];
        let mut out = [9; 12];
        sharpen(&row, &[1; 12], &mut out, 0);
        assert_eq!(out, [255, 255, 255, 0, 0, 0, 255, 255, 0, 255, 0, 255]);
        sharpen(&row, &[1; 12], &mut out, 1);
        assert_eq!(out, [255, 255, 255, 0, 0, 0, 255, 0, 255, 0, 255, 255]);
        // A cover comes back as dots, about as many as it is dark.
        let mut dots = [9; 400];
        (0..4).for_each(|y| sharpen(&[100; 100], &[0; 100], &mut dots[y * 100..][..100], y));
        let black = dots.iter().filter(|dot| **dot == 0).count();
        assert!((200..300).contains(&black), "{black} of 400");
        // Only the last three have changed.
        let mut out = [77; 12];
        sharpen(&row, &[255, 255, 200, 90, 0, 0, 200, 200, 200, 0, 0, 0], &mut out, 0);
        assert_eq!(out, [77, 77, 77, 77, 77, 77, 77, 77, 77, 255, 0, 255]);
    }

    /// Takes note of what it is asked to show, and how.
    #[derive(Default)]
    struct Note(Vec<(Rect, Waveform, bool)>);

    impl Glass for Note {
        fn stride(&self) -> usize {
            WIDE + 16
        }
        fn taken(&mut self) {}
        fn finished(&mut self, _: u32) {}
        fn write_rows(&mut self, _: &[u8], _: usize, _: usize, _: u8) {}
        fn read_row(&self, _: usize, _: &mut [u8]) {}
        fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<u32> {
            self.0.push((area, waveform, flash));
            Ok(self.0.len() as u32)
        }
    }

    #[test]
    fn places_apart_do_not_wait_for_each_other() {
        let now = Instant::now();
        let mut panel = Panel::new(Note::default(), now);
        let mut picture = vec![255; WIDE * TALL];
        let mut show = |panel: &mut Panel<Note>, row: usize, grey: u8, quick: bool, now: Instant| {
            picture[row * WIDE + 100..][..200].fill(grey);
            panel.show(&picture, quick, now).unwrap()
        };
        assert_eq!(show(&mut panel, 100, 0, false, now), Shown::Yes);
        assert_eq!(show(&mut panel, 900, 0, true, now), Shown::Yes);
        assert_eq!(show(&mut panel, 900, 0, true, now), Shown::Same);
        // The first place is still busy, until it is not.
        let Shown::Later(when) = show(&mut panel, 100, 90, false, now) else { panic!("it did not wait") };
        assert!(when > now + QUICK && when < now + SMOOTH + Duration::from_millis(100));
        // What was quick is smoothed when its place is free, and only once.
        panel.settle(now).unwrap();
        assert_eq!(panel.glass.0.len(), 2);
        assert_eq!(show(&mut panel, 100, 90, false, when), Shown::Yes);
        let how: Vec<Waveform> = panel.glass.0.iter().map(|sent| sent.1).collect();
        assert_eq!(how, [Waveform::Gl16, Waveform::Du, Waveform::Gl16]);
    }

    #[test]
    fn pages_leave_no_traces_and_seldom_flash() {
        let mut now = Instant::now();
        let mut panel = Panel::new(Note::default(), now);
        let page = |i: usize| -> Vec<u8> {
            (0..WIDE * TALL)
                .map(|at| if (at / WIDE / 9 + at % WIDE / 5 + i).is_multiple_of(7) { 0 } else { 255 })
                .collect()
        };
        for i in 0..30 {
            now += Duration::from_secs(20);
            assert_eq!(panel.show(&page(i), false, now).unwrap(), Shown::Yes);
        }
        let sent = &panel.glass.0;
        assert_eq!(sent.len(), 30);
        assert_eq!(sent.iter().filter(|sent| sent.2).count(), 0);
        assert!(sent.iter().all(|sent| sent.2 || sent.1 == Waveform::Reagl));
        // Black that stays would be seen to move, so a panel over a page is different.
        let mut dark = vec![0; WIDE * TALL];
        now += Duration::from_secs(20);
        panel.show(&dark, false, now).unwrap();
        (300..900).for_each(|row| dark[row * WIDE..][..400].fill(255));
        now += Duration::from_secs(20);
        panel.show(&dark, false, now).unwrap();
        (300..900).for_each(|row| dark[row * WIDE..][..40].fill(0));
        (890..1100).for_each(|row| dark[row * WIDE..][..1000].fill(if row == 1099 { 255 } else { 0 }));
        now += Duration::from_secs(20);
        panel.show(&dark, false, now).unwrap();
        assert_eq!(panel.glass.0.last().unwrap().1, Waveform::Gl16);
    }

    #[test]
    fn in_the_dark_the_dots_beside_letters_are_made_ready() {
        let stride = WIDE + 16;
        let (mut frame, mut sent) = (vec![255; stride * TALL], vec![255; stride * TALL]);
        // A letter with a soft edge, at the very corner as well.
        let letter = |frame: &mut Vec<u8>, dots: [u8; 2]| {
            for (x, y) in [(100, 50), (0, 0), (WIDE - 2, TALL - 1)] {
                frame[y * stride + x..][..2].copy_from_slice(&dots);
            }
        };
        letter(&mut frame, [0, 0x80]);
        let row = |sent: &[u8], y: usize| sent[y * stride + 98..][..6].to_vec();
        assert!(plain(&frame, &mut sent, stride, whole()));
        assert_eq!(row(&sent, 50), [255, READY, 0, 255, READY, 255], "the grey comes later");
        assert_eq!(row(&sent, 49), [255, READY, READY, READY, READY, 255]);
        assert_eq!((sent[stride], sent[(TALL - 2) * stride + WIDE - 1]), (READY, READY));
        assert!(!plain(&frame, &mut sent, stride, whole()), "nothing is new");
        assert!(greys(&frame, &mut sent, stride, whole()) && !greys(&frame, &mut sent, stride, whole()));
        assert_eq!(row(&sent, 50), [255, READY, 0, 0x88, READY, 255]);
        // It moves: what was a letter goes all the way to black, never to almost black.
        letter(&mut frame, [0x80, 255]);
        frame[50 * stride + 99] = 0;
        assert!(plain(&frame, &mut sent, stride, whole()));
        assert_eq!(row(&sent, 50), [READY, 0, 0, 255, 255, 255]);
        assert!(greys(&frame, &mut sent, stride, whole()));
        assert_eq!(row(&sent, 50), [READY, 0, 0x88, 255, 255, 255]);
        // All of it goes away.
        frame.fill(255);
        assert!(plain(&frame, &mut sent, stride, whole()) && sent.iter().all(|&dot| dot == 255));
    }
}
