//! The right time without anybody setting it. The machine knows which time zone it
//! is in, and can ask the internet what time it is.

use crate::articles::work;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

/// What the machine can do about its clock.
#[derive(Clone, Copy)]
pub struct Keeper {
    /// Minutes from the time of the world to the time here, as the machine has it.
    pub zone: fn() -> Option<i32>,
    /// Sets the clock from the internet if that was not done lately. May take minutes.
    pub check: fn(),
}

/// While Wi-Fi is connected all the time, the clock is looked at this often.
const AGAIN: Duration = Duration::from_secs(6 * 3600);

pub struct Clock {
    keeper: Option<Keeper>,
    background: fn(),
    /// The time zone of the machine.
    pub zone: i32,
    /// To be checked as soon as there is a connection.
    due: bool,
    checked: Option<Instant>,
    answer: Option<Receiver<(Option<i32>, i64)>>,
}

impl Clock {
    /// `guess` is used if the machine cannot say what its time zone is.
    pub fn new(keeper: Option<Keeper>, guess: i32, background: fn()) -> Clock {
        let known = keeper.and_then(|keeper| (keeper.zone)());
        if keeper.is_some() {
            eprintln!("clock: the time zone is {known:?} minutes from UTC, vid's own guess is {guess}");
        }
        Clock { keeper, background, zone: known.unwrap_or(guess), due: true, checked: None, answer: None }
    }

    /// It may be wrong by now, as after a long sleep.
    pub fn doubt(&mut self) {
        self.due = true;
    }

    /// Checks the clock when it is time to. True if one has just been finished, so
    /// that the time zone or the time may be another one.
    pub fn look(&mut self, connected: bool, now: Instant) -> bool {
        let done = match self.answer.as_ref().map(Receiver::try_recv) {
            Some(Ok((zone, moved))) => {
                self.zone = zone.unwrap_or(self.zone);
                if moved != 0 {
                    eprintln!("clock: it was wrong by {moved} seconds");
                }
                true
            }
            Some(Err(TryRecvError::Disconnected)) => true,
            Some(Err(TryRecvError::Empty)) => return false,
            None => false,
        };
        if done {
            self.answer = None;
        }
        self.due |= self.checked.is_some_and(|checked| now.duration_since(checked) > AGAIN);
        if connected
            && self.due
            && let Some(keeper) = self.keeper
        {
            (self.due, self.checked) = (false, Some(now));
            self.answer = work(self.background, move || {
                let (clock, really) = (SystemTime::now(), Instant::now());
                (keeper.check)();
                ((keeper.zone)(), moved(clock, SystemTime::now(), really.elapsed()))
            });
        }
        done
    }
}

/// By how many seconds a clock was moved while `passed` went by.
fn moved(before: SystemTime, after: SystemTime, passed: Duration) -> i64 {
    let seconds = match after.duration_since(before) {
        Ok(on) => on.as_secs_f64(),
        Err(back) => -back.duration().as_secs_f64(),
    };
    (seconds - passed.as_secs_f64()).round() as i64
}

/// Reads "+0530" as 330 minutes.
pub fn offset(text: &str) -> Option<i32> {
    let text = text.trim();
    let digits = text
        .strip_prefix(['+', '-'])
        .filter(|rest| rest.len() == 4 && rest.bytes().all(|byte| byte.is_ascii_digit()))?;
    let (hours, minutes) = (digits[..2].parse::<u8>().ok()?, digits[2..].parse::<u8>().ok()?);
    let far = i32::from(hours) * 60 + i32::from(minutes);
    (hours <= 14 && minutes < 60).then_some(if text.starts_with('-') { -far } else { far })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_zones_are_read() {
        for (text, minutes) in [("+0530\n", 330), ("-0930", -570), ("+0000", 0), ("+1400", 840), ("-0330", -210)] {
            assert_eq!(offset(text), Some(minutes), "{text}");
        }
        for text in ["", "IST", "0530", "+530", "+05:30", "+9900", "+0575", "+०५३०", "++530", "+-530"] {
            assert_eq!(offset(text), None, "{text}");
        }
    }

    #[test]
    fn a_moved_clock_is_noticed() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let after = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!(moved(start, after(3), Duration::from_secs(3)), 0);
        assert_eq!(moved(start, after(3603), Duration::from_secs(3)), 3600);
        assert_eq!(moved(after(100), start, Duration::from_secs(3)), -103);
    }

    #[test]
    fn it_is_checked_once_for_each_connection() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static CHECKS: AtomicU32 = AtomicU32::new(0);
        let keeper = Keeper {
            zone: || Some(330 + CHECKS.load(Ordering::Relaxed) as i32 * 30),
            check: || {
                CHECKS.fetch_add(1, Ordering::Relaxed);
            },
        };
        let now = Instant::now();
        let mut clock = Clock::new(Some(keeper), 0, || {});
        assert_eq!(clock.zone, 330);
        let finish = |clock: &mut Clock, now| {
            (0..200).any(|_| {
                std::thread::sleep(Duration::from_millis(2));
                clock.look(true, now)
            })
        };
        assert!(!clock.look(false, now));
        assert_eq!(CHECKS.load(Ordering::Relaxed), 0);
        assert!(finish(&mut clock, now));
        assert_eq!((clock.zone, CHECKS.load(Ordering::Relaxed)), (360, 1));
        assert!((0..5).all(|_| !clock.look(true, now)));
        clock.doubt();
        assert!(finish(&mut clock, now));
        assert!(finish(&mut clock, now + AGAIN + Duration::from_secs(1)));
        assert_eq!(CHECKS.load(Ordering::Relaxed), 3);
        // A machine that cannot say anything keeps to the guess.
        let mut none = Clock::new(None, 60, || {});
        assert!(none.zone == 60 && !none.look(true, now));
    }
}
