//! The e-ink controller's refresh request, as Amazon's 3.0.35 kernel expects it.

/// How the panel moves pixels. Slower modes show more greys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Waveform {
    /// Black and white, clean.
    Du = 1,
    /// All 16 greys.
    Gc16 = 2,
    /// Black and white, fastest.
    A2 = 4,
    /// 16 greys, without disturbing white areas.
    Gl16 = 5,
    /// 16 greys, and the traces of what was there before are taken away without a
    /// flash. Made for turning pages.
    Reagl = 8,
    /// 16 greys, without disturbing black areas: what `Gl16` is for black on white.
    Gl16Dark = 11,
    /// `Du` with the pulses for a colder screen, which last about a fifth longer, so
    /// that black and white are reached for certain. The number is vid's own.
    DuFirm = 0x100,
}

impl Waveform {
    /// What the kernel knows it by.
    const fn number(self) -> u32 {
        if matches!(self, Waveform::DuFirm) { Waveform::Du as u32 } else { self as u32 }
    }
}

/// From how many degrees on each set of pulses is for, in this Kindle's tables.
const DEGREES: [i32; 15] = [0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 33, 38, 43, 48];

/// A temperature for which the pulses are one step longer than for this one.
pub fn colder(degrees: i32) -> Option<i32> {
    let step = DEGREES.windows(2).position(|step| (step[0]..step[1]).contains(&degrees))?;
    Some(DEGREES[step.checked_sub(1)?] + 1)
}

/// An area of the screen in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    pub fn touches(self, other: Rect) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    /// The part of this area that lies on a `width` x `height` screen.
    pub fn clipped(self, width: u32, height: u32) -> Option<Rect> {
        let right = self.x.saturating_add(self.w).min(width);
        let bottom = self.y.saturating_add(self.h).min(height);
        (self.x < right && self.y < bottom).then(|| Rect {
            x: self.x,
            y: self.y,
            w: right - self.x,
            h: bottom - self.y,
        })
    }
}

/// The kernel's `mxcfb_update_data` in Lab126's 72-byte layout.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct UpdateData {
    top: u32,
    left: u32,
    width: u32,
    height: u32,
    waveform: u32,
    mode: u32,
    marker: u32,
    hist_bw_waveform: u32,
    hist_gray_waveform: u32,
    temp: i32,
    flags: u32,
    alt_buffer: [u32; 7],
}

const _: () = assert!(size_of::<UpdateData>() == 72);

pub const TEMP_USE_AMBIENT: i32 = 0x1000;

impl UpdateData {
    pub fn new(area: Rect, waveform: Waveform, flash: bool, marker: u32, temp: i32) -> Self {
        let history = if waveform == Waveform::Reagl { waveform.number() } else { 0 };
        UpdateData {
            top: area.y,
            left: area.x,
            width: area.w,
            height: area.h,
            waveform: waveform.number(),
            // Taking traces away needs every dot of the area, not only what changed.
            mode: u32::from(flash || waveform == Waveform::Reagl),
            marker,
            hist_bw_waveform: history,
            hist_gray_waveform: history,
            temp,
            flags: 0,
            alt_buffer: [0; 7],
        }
    }
}

/// `_IOW('F', 0x2E, 72 bytes)`
pub const SEND_UPDATE: u32 = iow(b'F', 0x2E, size_of::<UpdateData>() as u32);
/// `_IOWR('F', 0x2F, 8 bytes)`
pub const WAIT_FOR_UPDATE_COMPLETE: u32 = iow(b'F', 0x2F, 8) | (2 << 30);

/// `_IOR('F', 0x38, 4 bytes)`
pub const GET_TEMPERATURE: u32 = 0x8004_4638;

/// `_IOW('F', 0x37, 4 bytes)`
pub const WAIT_FOR_UPDATE_SUBMISSION: u32 = iow(b'F', 0x37, 4);

const fn iow(kind: u8, number: u8, size: u32) -> u32 {
    (1 << 30) | (size << 16) | ((kind as u32) << 8) | number as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ioctl_numbers_match_the_kernel() {
        assert_eq!(SEND_UPDATE, 0x4048_462E);
        assert_eq!(WAIT_FOR_UPDATE_COMPLETE, 0xC008_462F);
        assert_eq!(WAIT_FOR_UPDATE_SUBMISSION, 0x4004_4637);
    }

    #[test]
    fn the_firm_refresh_is_one_step_colder() {
        assert_eq!([20, 18, 17, 25, 35, 47].map(colder), [16, 16, 13, 22, 31, 39].map(Some));
        assert_eq!([2, -5, 48, 4096].map(colder), [None; 4]);
        let area = Rect { x: 0, y: 0, w: 1, h: 1 };
        let update = UpdateData::new(area, Waveform::DuFirm, false, 7, 16);
        assert_eq!((update.waveform, update.temp, update.mode), (1, 16, 0));
    }

    #[test]
    fn clipping_keeps_areas_on_screen() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(r(0, 0, 5000, 5000).clipped(1072, 1448), Some(r(0, 0, 1072, 1448)));
        assert_eq!(r(1000, 1400, 100, 100).clipped(1072, 1448), Some(r(1000, 1400, 72, 48)));
        assert_eq!(r(1072, 0, 10, 10).clipped(1072, 1448), None);
        assert_eq!(r(5, 5, 0, 10).clipped(1072, 1448), None);
        assert_eq!(r(1, 1, u32::MAX, u32::MAX).clipped(10, 10), Some(r(1, 1, 9, 9)));
    }
}
