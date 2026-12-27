//! The touch panel.

use crate::touch::{EVENT_BYTES, Touch, Tracker};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result};
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

const ABS_MT_POSITION_X: u32 = 0x35;
const ABS_MT_POSITION_Y: u32 = 0x36;

/// The kernel's `input_absinfo`.
#[repr(C)]
#[derive(Default)]
struct AbsInfo {
    value: i32,
    minimum: i32,
    maximum: i32,
    fuzz: i32,
    flat: i32,
    resolution: i32,
}

/// The largest x and y the device reports, or an error if it is not a touch panel.
pub fn touch_range(path: &str) -> Result<(i32, i32)> {
    let file = File::open(path)?;
    let axis = |axis: u32| -> Result<i32> {
        let mut info = AbsInfo::default();
        let request = 0x8018_4540u32 + axis; // EVIOCGABS(axis)
        // SAFETY: the request encodes 24 bytes, the size of AbsInfo.
        if unsafe { libc::ioctl(file.as_raw_fd(), request as _, &mut info) } < 0 {
            return Err(Error::last_os_error());
        }
        Ok(info.maximum)
    };
    let range = (axis(ABS_MT_POSITION_X)?, axis(ABS_MT_POSITION_Y)?);
    if range.0 <= 0 || range.1 <= 0 {
        return Err(Error::other("no touch axes"));
    }
    Ok(range)
}

/// The power button. Amazon's power service watches it as well.
pub struct Button(File);

impl Button {
    pub fn open() -> Result<Button> {
        const KEY_POWER: usize = 116;
        let files = (0..8).filter_map(|n| File::open(format!("/dev/input/event{n}")).ok());
        let has_it = |file: &File| {
            let mut keys = [0u8; 96];
            let request = 0x8060_4521u32; // EVIOCGBIT(EV_KEY, 96)
            // SAFETY: the request encodes the size of the buffer.
            let length = unsafe { libc::ioctl(file.as_raw_fd(), request as _, keys.as_mut_ptr()) };
            length > (KEY_POWER / 8) as libc::c_int && keys[KEY_POWER / 8] & 1 << (KEY_POWER % 8) != 0
        };
        files.into_iter().find(has_it).map(Button).ok_or_else(|| Error::other("no power button"))
    }

    /// Waits until it is pressed or let go, for `limit` at the most: true for
    /// pressed, None if nothing happened.
    pub fn next(&mut self, limit: Duration) -> Result<Option<bool>> {
        let end = Instant::now() + limit;
        while wait_for(&self.0, end)? {
            let mut event = [0u8; EVENT_BYTES];
            self.0.read_exact(&mut event)?;
            if let Some(pressed) = crate::touch::pressed(&event) {
                return Ok(Some(pressed));
            }
        }
        Ok(None)
    }
}

/// Waits until there is something to read from a device; false when `end` came first.
fn wait_for(file: &File, end: Instant) -> Result<bool> {
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(false);
        }
        let mut poll = libc::pollfd { fd: file.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd is passed.
        match unsafe { libc::poll(&mut poll, 1, left.as_millis().min(1 << 30) as i32 + 1) } {
            0 => return Ok(false),
            n if n < 0 => {
                let error = Error::last_os_error();
                if error.kind() != ErrorKind::Interrupted {
                    return Err(error);
                }
            }
            _ => return Ok(true),
        }
    }
}

/// The touch panel, reserved for this program while it is open, so that taps do
/// not also reach Amazon's interface.
pub struct Panel {
    file: File,
    tracker: Tracker,
    ready: VecDeque<Touch>,
}

impl Panel {
    pub fn open() -> Result<Panel> {
        const EVIOCGRAB: u32 = 0x4004_4590;
        let path = (0..8).map(|n| format!("/dev/input/event{n}")).find(|path| touch_range(path).is_ok());
        let file = File::open(path.ok_or_else(|| Error::other("no touch panel"))?)?;
        // SAFETY: the request takes a plain integer. Closing the file undoes it.
        if unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 1) } < 0 {
            return Err(Error::last_os_error());
        }
        Ok(Panel { file, tracker: Tracker::default(), ready: VecDeque::new() })
    }

    /// The next touch, or None after `limit`.
    pub fn next(&mut self, limit: Duration) -> Result<Option<Touch>> {
        let end = Instant::now() + limit;
        loop {
            if let Some(touch) = self.ready.pop_front() {
                return Ok(Some(touch));
            }
            if !wait_for(&self.file, end)? {
                return Ok(None);
            }
            // The kernel only ever returns whole events.
            let mut events = [0u8; EVENT_BYTES * 32];
            let length = self.file.read(&mut events)?;
            let (events, _) = events[..length].as_chunks::<EVENT_BYTES>();
            self.ready.extend(events.iter().filter_map(|event| self.tracker.feed(event)));
        }
    }
}
