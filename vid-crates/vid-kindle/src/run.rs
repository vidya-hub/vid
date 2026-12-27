//! The main loop: touches and news from the machine go in, pictures come out.

use crate::panel::{Glass, Panel, Shown};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use vid::app::{App, Wish};
use vid_hal::touch::Touch;

/// Something that happened, and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Touch(Touch),
    /// The Kindle is going to sleep.
    Sleep,
    Wake,
    /// The books are about to be handed to a computer over USB.
    Drive,
    Battery(u32),
    Charging(bool),
    /// The power button has been held for a moment.
    Held,
}

/// What vid asks of the machine apart from the screen.
pub trait Machine {
    /// False while the Kindle sleeps.
    fn awake(&mut self) -> bool;
    fn set_light(&mut self, level: u32);
    /// The reader is here, so the Kindle should not go to sleep.
    fn in_use(&mut self);
    /// Work as fast as possible for now, or save power again.
    fn hurry(&mut self, on: bool);
    /// Whether the Kindle must stay awake, whatever its power button does.
    fn stay(&mut self, awake: bool);
    /// Go to sleep, or wake up, as if the power button was pressed.
    fn nap(&mut self);
    fn told_to_stop(&self) -> bool;
}

/// Why vid ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The system told it to stop.
    Closed,
    /// The computer gets the drive now.
    Drive,
    /// The reader wants the Kindle to restart, or to be turned off.
    Restart,
    TurnOff,
    /// A newer vid is in the place of this one.
    Update,
}

/// Between checks for finished background work, soon after a touch and later on.
const BUSY: Duration = Duration::from_millis(40);
const IDLE: Duration = Duration::from_millis(500);
/// While a page is on its way.
const AWAITED: Duration = Duration::from_millis(8);
/// How long after a touch another one is likely.
const HURRY: Duration = Duration::from_secs(4);
/// After so long without a key, what was typed is smoothed. The next key has to
/// wait for that, so not while somebody is busy typing.
const PAUSE: Duration = Duration::from_millis(900);
/// How often the Kindle is told that somebody is reading.
const IN_USE: Duration = Duration::from_secs(60);
/// How long the Kindle may take to go to sleep when it is told to.
const NAP: Duration = Duration::from_millis(2300);
/// The button is held if it went to sleep only so long ago.
const SAME_PRESS: Duration = Duration::from_millis(1500);
/// Answers slower than this are written to the log one by one.
const SLOW: Duration = Duration::from_millis(300);

/// Counts up while the loop is alive, so that a stuck vid can be noticed.
pub static BEATS: AtomicU64 = AtomicU64::new(0);

pub fn run<G: Glass>(
    app: &mut App,
    panel: &mut Panel<G>,
    machine: &mut impl Machine,
    news: &Receiver<(News, Instant)>,
    log: &mut impl Write,
) -> std::io::Result<End> {
    let mut asleep = false;
    let mut queue = VecDeque::new();
    let mut times = Times::default();
    // The touch waiting for an answer.
    let mut asked: Option<Instant> = None;
    // The picture has changed since it was last shown, and when to try again if the
    // screen was busy.
    let (mut show, mut again) = (false, Instant::now());
    let mut hurrying = true;
    machine.hurry(true);
    // What vid itself needed for the last answer.
    let mut worked = Duration::ZERO;
    let mut touched = Instant::now();
    let mut told: Option<Instant> = None;
    // The Kindle is kept awake while the reader chooses what to do.
    let mut staying = false;
    // When the Kindle was told to sleep, and how often, until it does.
    let mut napping: Option<(Instant, u32)> = None;
    // Since when it sleeps, and whether it wakes up to show the power menu.
    let (mut slept, mut held) = (Instant::now(), false);
    panel.darken(app.picture().dark);
    panel.show_all(&app.picture().pixels)?;
    loop {
        BEATS.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();
        let busy = !panel.settled() || now.duration_since(touched) < Duration::from_secs(5);
        let mut limit = if busy && !asleep { BUSY } else { IDLE };
        if show {
            limit = limit.min(again.saturating_duration_since(now));
        } else if app.late() {
            limit = AWAITED;
        }
        match news.recv_timeout(limit) {
            Ok(first) => queue.push_back(first),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(std::io::Error::other("the touch panel stopped")),
        }
        if machine.told_to_stop() {
            machine.hurry(false);
            times.write(log)?;
            return Ok(End::Closed);
        }
        if let Some((since, tries)) = napping
            && since.elapsed() > NAP
        {
            if !machine.awake() {
                // Another press would wake it.
                napping = None;
            } else if tries < 3 {
                machine.nap();
                napping = Some((Instant::now(), tries + 1));
            } else {
                writeln!(log, "the Kindle does not go to sleep")?;
                queue.push_back((News::Wake, Instant::now()));
            }
        }

        // Everything that has happened is taken in before anything is shown, so
        // vid never falls behind a finger. Opening a page can take a while, so
        // look for more each time: a finger that has left is not holding.
        loop {
            queue.extend(news.try_iter());
            let Some((what, when)) = queue.pop_front() else { break };
            match what {
                News::Touch(Touch::Move { .. })
                    if matches!(queue.front(), Some((News::Touch(Touch::Move { .. }), _))) => {}
                News::Touch(Touch::Pinch { .. })
                    if matches!(queue.front(), Some((News::Touch(Touch::Pinch { .. }), _))) => {}
                News::Touch(_) if asleep => {}
                News::Touch(touch) => {
                    touched = when;
                    if !hurrying {
                        // The finger is still down, so the answer comes at full speed.
                        hurrying = true;
                        machine.hurry(true);
                    }
                    let begun = Instant::now();
                    let waiting = app.pressed();
                    let changed = app.touch(touch, when);
                    worked = begun.elapsed();
                    if changed && !show {
                        (show, again) = (true, begun);
                    } else if changed && !matches!(touch, Touch::Move { .. } | Touch::Pinch { .. }) {
                        // It may be somewhere else, where the screen is not busy.
                        again = begun;
                    }
                    // A list turns while the finger is still there. Nothing more
                    // follows then when it leaves.
                    let turned = changed && waiting && !app.pressed();
                    if turned || waiting && matches!(touch, Touch::Up { .. }) || touch == Touch::PinchEnd {
                        asked = Some(when);
                    }
                }
                News::Sleep if !asleep => {
                    (asleep, slept, held) = (true, Instant::now(), false);
                    (show, asked, hurrying) = (false, None, false);
                    app.sleep();
                    panel.darken(app.picture().dark);
                    panel.show_all(&app.rest().pixels)?;
                    machine.hurry(false);
                    times.write(log)?;
                    panel.write_times(log)?;
                    writeln!(log, "asleep, sleep screen after {} ms", when.elapsed().as_millis())?;
                }
                News::Wake if asleep => {
                    (asleep, napping) = (false, None);
                    (touched, hurrying) = (Instant::now(), true);
                    machine.hurry(true);
                    app.wake();
                    if std::mem::take(&mut held) {
                        machine.stay(true);
                        staying = true;
                        app.ask_power(when);
                    }
                    panel.show_all(&app.picture().pixels)?;
                    writeln!(log, "awake, page back after {} ms", when.elapsed().as_millis())?;
                }
                // vid had it from the reader already.
                News::Sleep => napping = None,
                News::Wake => {}
                News::Held if !asleep => {
                    // Before the button is let go, which would otherwise mean sleep.
                    machine.stay(true);
                    staying = true;
                    app.ask_power(when);
                    (show, again) = (true, Instant::now());
                }
                // The Kindle has taken the beginning of the same press for a short one.
                News::Held if !held && slept.elapsed() < SAME_PRESS => {
                    held = true;
                    machine.nap();
                }
                News::Held => {}
                News::Drive => {
                    machine.hurry(false);
                    app.sleep();
                    times.write(log)?;
                    panel.write_times(log)?;
                    return Ok(End::Drive);
                }
                News::Battery(level) => show |= app.set_battery(level) && !asleep,
                News::Charging(on) => show |= app.set_charging(on) && !asleep,
            }
        }
        if staying && !app.asks_power() {
            staying = false;
            machine.stay(false);
        }
        match app.wish() {
            None => {}
            Some(Wish::Sleep) => {
                machine.nap();
                napping = Some((Instant::now(), 1));
                // The sleep screen does not have to wait for the Kindle.
                queue.push_back((News::Sleep, Instant::now()));
                continue;
            }
            Some(wish) => {
                machine.hurry(false);
                app.sleep();
                times.write(log)?;
                panel.write_times(log)?;
                return Ok(match wish {
                    Wish::Restart => End::Restart,
                    Wish::Update => End::Update,
                    Wish::TurnOff | Wish::Sleep => End::TurnOff,
                });
            }
        }
        if asleep {
            continue;
        }

        let now = Instant::now();
        if show && panel.darken(app.picture().dark) {
            // Once with a flash, or the old one would be seen through the new one.
            panel.show_all(&app.picture().pixels)?;
            show = false;
            if let Some(asked) = asked.take() {
                times.add(asked.elapsed(), worked, app.doing(), log)?;
            }
        }
        if show && now >= again {
            match panel.show(&app.picture().pixels, app.moving(), now)? {
                Shown::Later(when) => again = when,
                shown => {
                    show = false;
                    if let (Shown::Yes, Some(asked)) = (shown, asked.take()) {
                        times.add(asked.elapsed(), worked, app.doing(), log)?;
                    }
                }
            }
        }
        if hurrying && now.duration_since(touched) > HURRY {
            hurrying = false;
            machine.hurry(false);
        }
        if let Some(light) = app.light() {
            machine.set_light(light.level);
        }
        // The page is on its way to the screen; now there is time to save it.
        if app.tick(Instant::now()) {
            (show, again) = (true, Instant::now());
        }
        if !show && !app.held() && (!app.typing() || now.duration_since(touched) > PAUSE) {
            panel.settle(Instant::now())?;
        }

        let now = Instant::now();
        if told.is_none_or(|told| (touched > told || app.receives()) && now.duration_since(told) > IN_USE) {
            told = Some(now);
            machine.in_use();
        }
        if !show && let Some(rows) = panel.covered(now) {
            if machine.awake() {
                writeln!(log, "another program drew on rows {} to {}; putting them back", rows.y, rows.y + rows.h)?;
                panel.repair(rows)?;
            } else {
                queue.push_back((News::Sleep, now));
            }
        }
    }
}

/// How long touches waited until their answer was sent to the screen.
#[derive(Default)]
struct Times(Vec<u32>);

impl Times {
    fn add(&mut self, time: Duration, work: Duration, screen: &str, log: &mut impl Write) -> std::io::Result<()> {
        if time > SLOW {
            writeln!(log, "slow: {screen} took {} ms, of which vid {} ms", time.as_millis(), work.as_millis())?;
        }
        self.0.push(time.as_millis() as u32);
        Ok(())
    }

    fn write(&mut self, log: &mut impl Write) -> std::io::Result<()> {
        self.0.sort_unstable();
        if let (Some(worst), count) = (self.0.last(), self.0.len()) {
            let (middle, most) = (self.0[count / 2], self.0[count * 9 / 10]);
            writeln!(log, "{count} touches answered in {middle} ms (9 in 10 within {most}, worst {worst})")?;
        }
        self.0.clear();
        Ok(())
    }
}
