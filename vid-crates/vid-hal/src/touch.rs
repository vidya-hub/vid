//! Turns the touch panel's raw events into finger positions.

/// A finger landing on, moving across, or leaving the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down {
        x: i32,
        y: i32,
    },
    Move {
        x: i32,
        y: i32,
    },
    Up {
        x: i32,
        y: i32,
    },
    /// Two fingers: how far apart they are, and the point between them. After
    /// this, the touch that began with one of them is no longer one.
    Pinch {
        apart: i32,
        x: i32,
        y: i32,
    },
    /// One of the two has left the screen.
    PinchEnd,
}

/// Size of the kernel's `input_event` on this 32-bit kernel. The C library's
/// own type is larger, because it uses 64-bit times.
pub const EVENT_BYTES: usize = 16;

const EV_SYN: u16 = 0;
const EV_ABS: u16 = 3;
/// The kernel had more to say than it could keep, and dropped it.
const DROPPED: u16 = 3;
const SLOT: u16 = 0x2f;
const X: u16 = 0x35;
const Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;

#[derive(Clone, Copy, Default)]
struct Finger {
    /// The kernel leaves out coordinates that have not changed, so the last
    /// position is kept between touches.
    x: Option<i32>,
    y: Option<i32>,
    down: bool,
}

impl Finger {
    fn at(self) -> Option<(i32, i32)> {
        if self.down { Some((self.x?, self.y?)) } else { None }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Doing {
    #[default]
    Nothing,
    /// The finger in this slot is being followed.
    One(usize),
    Two,
    /// Whatever is still on the screen no longer counts.
    Over,
}

/// Follows one finger, or two that pinch. A touch whose position is not known
/// yet is ignored rather than guessed.
#[derive(Default)]
pub struct Tracker {
    slot: usize,
    fingers: [Finger; 2],
    doing: Doing,
    moved: bool,
    /// Events are missing, so the rest of this report means nothing.
    lost: bool,
}

impl Tracker {
    /// Takes one raw event; returns a touch once the kernel completes a report.
    pub fn feed(&mut self, event: &[u8; EVENT_BYTES]) -> Option<Touch> {
        let kind = u16::from_le_bytes([event[8], event[9]]);
        let code = u16::from_le_bytes([event[10], event[11]]);
        let value = i32::from_le_bytes([event[12], event[13], event[14], event[15]]);
        match (kind, code) {
            (EV_SYN, DROPPED) => return self.lose(),
            (EV_SYN, 0) if self.lost => self.lost = false,
            _ if self.lost => {}
            (EV_ABS, SLOT) => self.slot = usize::try_from(value).unwrap_or(usize::MAX),
            (EV_ABS, _) => {
                // More fingers than two are left out.
                let finger = self.fingers.get_mut(self.slot)?;
                match code {
                    X => self.moved |= finger.x.replace(value) != Some(value),
                    Y => self.moved |= finger.y.replace(value) != Some(value),
                    TRACKING_ID => finger.down = value >= 0,
                    _ => {}
                }
            }
            (EV_SYN, 0) => return self.report(),
            _ => {}
        }
        None
    }

    /// Nobody can say which fingers are still there, so none are. Otherwise one
    /// could stay for ever, and every later tap would be a pinch.
    fn lose(&mut self) -> Option<Touch> {
        let old = std::mem::replace(self, Tracker { slot: self.slot, lost: true, ..Tracker::default() });
        match old.doing {
            Doing::One(slot) => Some(Touch::Up { x: old.fingers[slot].x?, y: old.fingers[slot].y? }),
            Doing::Two => Some(Touch::PinchEnd),
            Doing::Nothing | Doing::Over => None,
        }
    }

    fn report(&mut self) -> Option<Touch> {
        let moved = std::mem::take(&mut self.moved);
        let [first, second] = self.fingers;
        let none = !first.down && !second.down;
        let over = if none { Doing::Nothing } else { Doing::Over };
        let pinch = first.at().zip(second.at()).map(|(a, b)| Touch::Pinch {
            apart: f64::from(a.0 - b.0).hypot(f64::from(a.1 - b.1)) as i32,
            x: (a.0 + b.0) / 2,
            y: (a.1 + b.1) / 2,
        });
        match self.doing {
            Doing::Nothing | Doing::One(_) if pinch.is_some() => {
                self.doing = Doing::Two;
                pinch
            }
            Doing::Nothing if none => None,
            Doing::Nothing => {
                let slot = usize::from(!first.down);
                let at = self.fingers[slot].at();
                self.doing = if at.is_some() { Doing::One(slot) } else { Doing::Over };
                at.map(|(x, y)| Touch::Down { x, y })
            }
            Doing::One(slot) => match self.fingers[slot] {
                Finger { x: Some(x), y: Some(y), down: true } => moved.then_some(Touch::Move { x, y }),
                Finger { x, y, .. } => {
                    self.doing = over;
                    Some(Touch::Up { x: x?, y: y? })
                }
            },
            Doing::Two if pinch.is_none() => {
                self.doing = over;
                Some(Touch::PinchEnd)
            }
            Doing::Two => pinch.filter(|_| moved),
            Doing::Over => {
                self.doing = over;
                None
            }
        }
    }
}

/// What a raw event says about the power button: true when it is pressed, false
/// when it is let go.
pub fn pressed(event: &[u8; EVENT_BYTES]) -> Option<bool> {
    const EV_KEY: u16 = 1;
    const KEY_POWER: u16 = 116;
    let number = |at: usize| u16::from_le_bytes([event[at], event[at + 1]]);
    // A 2 would mean that it is still held.
    ((number(8), number(10)) == (EV_KEY, KEY_POWER) && event[12] < 2).then_some(event[12] == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(tracker: &mut Tracker, events: &[(u16, u16, i32)]) -> Vec<Touch> {
        let raw = |&(kind, code, value): &(u16, u16, i32)| {
            let mut event = [0u8; EVENT_BYTES];
            event[8..10].copy_from_slice(&kind.to_le_bytes());
            event[10..12].copy_from_slice(&code.to_le_bytes());
            event[12..].copy_from_slice(&value.to_le_bytes());
            event
        };
        events.iter().filter_map(|event| tracker.feed(&raw(event))).collect()
    }

    #[test]
    fn the_power_button_is_understood() {
        let event = |kind: u8, code: u8, value: u8| {
            let mut event = [0u8; EVENT_BYTES];
            (event[8], event[10], event[12]) = (kind, code, value);
            event
        };
        assert_eq!([1, 0, 2].map(|value| pressed(&event(1, 116, value))), [Some(true), Some(false), None]);
        assert_eq!((pressed(&event(1, 115, 1)), pressed(&event(0, 0, 0))), (None, None));
    }

    #[test]
    fn tap_then_tap_in_the_same_column() {
        let mut tracker = Tracker::default();
        let first = [(3, TRACKING_ID, 7), (3, X, 900), (3, Y, 700), (0, 0, 0), (3, TRACKING_ID, -1), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &first), [Touch::Down { x: 900, y: 700 }, Touch::Up { x: 900, y: 700 }]);
        // x has not changed, so the kernel leaves it out.
        let second = [(3, TRACKING_ID, 8), (3, Y, 90), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &second), [Touch::Down { x: 900, y: 90 }]);
    }

    #[test]
    fn a_finger_can_move() {
        let mut tracker = Tracker::default();
        let events = [(3, TRACKING_ID, 7), (3, X, 90), (3, Y, 70), (0, 0, 0), (0, 0, 0), (3, X, 95), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &events), [Touch::Down { x: 90, y: 70 }, Touch::Move { x: 95, y: 70 }]);
    }

    #[test]
    fn a_touch_without_a_known_position_is_ignored() {
        let mut tracker = Tracker::default();
        // The height matches a touch from before this program was listening.
        let unknown = [(3, TRACKING_ID, 1), (3, X, 900), (0, 0, 0), (3, TRACKING_ID, -1), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &unknown), []);
        let known = [(3, TRACKING_ID, 2), (3, Y, 700), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &known), [Touch::Down { x: 900, y: 700 }]);
    }

    #[test]
    fn two_fingers_pinch_and_then_nothing_counts_until_both_are_gone() {
        let mut tracker = Tracker::default();
        let one = [(3, TRACKING_ID, 1), (3, X, 100), (3, Y, 200), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &one), [Touch::Down { x: 100, y: 200 }]);
        let two = [(3, SLOT, 1), (3, TRACKING_ID, 2), (3, X, 400), (3, Y, 600), (0, 0, 0), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &two), [Touch::Pinch { apart: 500, x: 250, y: 400 }]);
        let wider = [(3, X, 700), (3, Y, 1000), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &wider), [Touch::Pinch { apart: 1000, x: 400, y: 600 }]);
        let one_left = [(3, SLOT, 0), (3, TRACKING_ID, -1), (0, 0, 0), (3, SLOT, 1), (3, X, 500), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &one_left), [Touch::PinchEnd]);
        // The one that stayed does not become a tap, nor does a new one beside it.
        let beside = [(3, SLOT, 0), (3, TRACKING_ID, 3), (3, X, 9), (0, 0, 0), (3, TRACKING_ID, -1), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &beside), []);
        assert_eq!(feed(&mut tracker, &[(3, SLOT, 1), (3, TRACKING_ID, -1), (0, 0, 0)]), []);
        // Then everything is as before, in whichever slot the finger comes.
        let tap = [(3, TRACKING_ID, 4), (3, X, 50), (0, 0, 0), (3, TRACKING_ID, -1), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &tap), [Touch::Down { x: 50, y: 1000 }, Touch::Up { x: 50, y: 1000 }]);
    }

    #[test]
    fn both_fingers_can_land_and_leave_at_once_and_a_third_is_left_out() {
        let mut tracker = Tracker::default();
        let events = [
            (3, SLOT, 0),
            (3, TRACKING_ID, 1),
            (3, X, 0),
            (3, Y, 0),
            (3, SLOT, 1),
            (3, TRACKING_ID, 2),
            (3, X, 30),
            (3, Y, 40),
            (3, SLOT, 2),
            (3, TRACKING_ID, 3),
            (3, X, 999),
            (0, 0, 0),
            (3, SLOT, 0),
            (3, TRACKING_ID, -1),
            (3, SLOT, 1),
            (3, TRACKING_ID, -1),
            (0, 0, 0),
        ];
        assert_eq!(feed(&mut tracker, &events), [Touch::Pinch { apart: 50, x: 15, y: 20 }, Touch::PinchEnd]);
        let tap = [(3, SLOT, 0), (3, TRACKING_ID, 5), (0, 0, 0)];
        assert_eq!(feed(&mut tracker, &tap), [Touch::Down { x: 0, y: 0 }]);
    }

    #[test]
    fn events_the_kernel_had_to_drop_leave_no_finger_behind() {
        const DROPPED: (u16, u16, i32) = (0, 3, 0);
        let one = [(3, TRACKING_ID, 1), (3, X, 100), (3, Y, 200), (0, 0, 0)];
        let two = [(3, SLOT, 1), (3, TRACKING_ID, 2), (3, X, 400), (3, Y, 600), (0, 0, 0)];
        // What comes until the next report is only a part of it.
        let lost = [DROPPED, (3, X, 7), (0, 0, 0)];
        let tap = [(3, SLOT, 0), (3, TRACKING_ID, 9), (3, X, 50), (3, Y, 60), (0, 0, 0)];

        let mut tracker = Tracker::default();
        feed(&mut tracker, &one);
        assert_eq!(feed(&mut tracker, &lost), [Touch::Up { x: 100, y: 200 }]);
        assert_eq!(feed(&mut tracker, &tap), [Touch::Down { x: 50, y: 60 }]);

        let mut tracker = Tracker::default();
        feed(&mut tracker, &one);
        feed(&mut tracker, &two);
        assert_eq!(feed(&mut tracker, &lost), [Touch::PinchEnd]);
        assert_eq!(feed(&mut tracker, &tap), [Touch::Down { x: 50, y: 60 }], "that is one finger, not two");
    }
}
