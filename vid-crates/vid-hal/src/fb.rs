//! The screen: `/dev/fb0`, 8-bit grey, plus refresh requests.

use crate::epdc::{
    GET_TEMPERATURE, Rect, SEND_UPDATE, TEMP_USE_AMBIENT, UpdateData, WAIT_FOR_UPDATE_COMPLETE,
    WAIT_FOR_UPDATE_SUBMISSION, Waveform, colder,
};
use std::fs::{File, OpenOptions};
use std::io::{Error, Result};
use std::os::fd::AsRawFd;
use std::ptr;

const GET_VAR_INFO: u32 = 0x4600;
const GET_FIX_INFO: u32 = 0x4602;

/// `fb_var_screeninfo` is 40 consecutive 32-bit fields; these are the ones used.
type VarInfo = [u32; 40];
const XRES: usize = 0;
const YRES: usize = 1;
const YOFFSET: usize = 5;
const BITS_PER_PIXEL: usize = 6;
const GRAYSCALE: usize = 7;
const ROTATE: usize = 34;

#[repr(C)]
struct FixInfo {
    id: [u8; 16],
    smem_start: libc::c_ulong,
    smem_len: u32,
    kind: u32,
    type_aux: u32,
    visual: u32,
    xpanstep: u16,
    ypanstep: u16,
    ywrapstep: u16,
    line_length: u32,
    mmio_start: libc::c_ulong,
    mmio_len: u32,
    accel: u32,
    capabilities: u16,
    reserved: [u16; 2],
}

pub struct Screen {
    file: File,
    map: *mut u8,
    map_len: usize,
    offset: usize,
    next_marker: u32,
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub rotate: u32,
    pub grayscale: u32,
}

impl Screen {
    pub fn open() -> Result<Screen> {
        let file = OpenOptions::new().read(true).write(true).open("/dev/fb0")?;
        let mut var: VarInfo = [0; 40];
        // SAFETY: both structures are at least as large as the kernel writes.
        let mut fix: FixInfo = unsafe { std::mem::zeroed() };
        unsafe {
            check(libc::ioctl(file.as_raw_fd(), GET_VAR_INFO as _, var.as_mut_ptr()))?;
            check(libc::ioctl(file.as_raw_fd(), GET_FIX_INFO as _, &mut fix))?;
        }
        if var[BITS_PER_PIXEL] != 8 {
            return Err(Error::other(format!("expected 8 bits per pixel, got {}", var[BITS_PER_PIXEL])));
        }
        let stride = fix.line_length as usize;
        let offset = var[YOFFSET] as usize * stride;
        let map_len = fix.smem_len as usize;
        if stride < var[XRES] as usize || offset + stride * var[YRES] as usize > map_len {
            return Err(Error::other("screen memory is smaller than the screen"));
        }
        // SAFETY: a fresh shared mapping of the whole framebuffer.
        let map = unsafe {
            libc::mmap(
                ptr::null_mut(),
                map_len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(Error::last_os_error());
        }
        Ok(Screen {
            file,
            map: map.cast(),
            map_len,
            offset,
            // Far from the small markers Amazon's own programs count through.
            next_marker: 0x7664_0000,
            width: var[XRES],
            height: var[YRES],
            stride,
            rotate: var[ROTATE],
            grayscale: var[GRAYSCALE],
        })
    }

    /// Bytes in one full screen, including row padding.
    pub fn frame_len(&self) -> usize {
        self.stride * self.height as usize
    }

    /// Copies what the screen memory holds into `frame`.
    pub fn read(&self, frame: &mut [u8]) {
        assert_eq!(frame.len(), self.frame_len());
        // SAFETY: open() checked that offset + frame_len fits in the mapping.
        unsafe { ptr::copy_nonoverlapping(self.map.add(self.offset), frame.as_mut_ptr(), frame.len()) }
    }

    /// Replaces the screen memory with `frame`. Nothing shows until `refresh`.
    pub fn write(&mut self, frame: &[u8]) {
        self.write_rows(frame, 0, self.height as usize, 0);
    }

    /// Replaces the rows from `first` up to `end` with those of `frame`.
    pub fn write_rows(&mut self, frame: &[u8], first: usize, end: usize, turn: u8) {
        assert!(frame.len() == self.frame_len() && first <= end && end <= self.height as usize);
        let rows = &frame[first * self.stride..end * self.stride];
        // The screen's memory is slow, so it is written only once.
        let mut part = [0; 4096];
        for (i, from) in rows.chunks(part.len()).enumerate() {
            let part = &mut part[..from.len()];
            part.iter_mut().zip(from).for_each(|(to, from)| *to = from ^ turn);
            let at = self.offset + first * self.stride + i * 4096;
            // SAFETY: as in read(); the rows lie inside the frame.
            unsafe { ptr::copy_nonoverlapping(part.as_ptr(), self.map.add(at), part.len()) }
        }
    }

    /// Copies one row of the screen memory into `into`, which it must fill exactly.
    pub fn read_row(&self, row: usize, into: &mut [u8]) {
        assert!(into.len() == self.stride && row < self.height as usize);
        // SAFETY: as in read(); the row lies inside the frame.
        unsafe {
            ptr::copy_nonoverlapping(self.map.add(self.offset + row * self.stride), into.as_mut_ptr(), into.len())
        }
    }

    /// Asks the panel to show `area`. Returns a marker for `wait`.
    pub fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<u32> {
        let area =
            area.clipped(self.width, self.height).ok_or_else(|| Error::other("refresh area is off the screen"))?;
        let marker = self.next_marker;
        self.next_marker = marker.wrapping_add(1).max(1);
        let firm = waveform == Waveform::DuFirm;
        let degrees = if firm { self.degrees().and_then(colder) } else { None };
        let update = UpdateData::new(area, waveform, flash, marker, degrees.unwrap_or(TEMP_USE_AMBIENT));
        // SAFETY: update has the exact layout this request number encodes.
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), SEND_UPDATE as _, &update) })?;
        Ok(marker)
    }

    /// How warm the panel is, if the kernel says so.
    pub fn degrees(&self) -> Option<i32> {
        let mut degrees = 0i32;
        // SAFETY: the kernel writes exactly these 4 bytes.
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), GET_TEMPERATURE as _, &mut degrees) }).ok()?;
        Some(degrees)
    }

    /// Blocks until the refresh behind `marker` has finished on the panel.
    pub fn wait(&self, marker: u32) -> Result<()> {
        let mut request = [marker, 0u32];
        // SAFETY: the kernel reads and writes exactly these 8 bytes.
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), WAIT_FOR_UPDATE_COMPLETE as _, request.as_mut_ptr()) })
    }

    /// Blocks until the panel has taken the picture for the refresh behind
    /// `marker`. From then on the screen memory can be changed again.
    pub fn wait_until_taken(&self, marker: u32) -> Result<()> {
        // SAFETY: the kernel reads exactly these 4 bytes.
        check(unsafe { libc::ioctl(self.file.as_raw_fd(), WAIT_FOR_UPDATE_SUBMISSION as _, &marker) })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: map and map_len are what mmap returned, and no borrow outlives self.
        unsafe { libc::munmap(self.map.cast(), self.map_len) };
    }
}

fn check(result: libc::c_int) -> Result<()> {
    if result < 0 { Err(Error::last_os_error()) } else { Ok(()) }
}
