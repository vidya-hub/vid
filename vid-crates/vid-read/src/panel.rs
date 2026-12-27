//! The e-ink panel: the real one on the Kindle, simulated times elsewhere.

pub use device::{Panel, background, hands_on, peak_memory_mb};

pub const WIDTH: u32 = 1072;
pub const HEIGHT: u32 = 1448;

/// Black or white for the fast refresh, which cannot show grey.
fn sharpen(page: &[u8], width: usize, stride: usize, frame: &mut [u8]) {
    for (row, out) in page.chunks_exact(width).zip(frame.chunks_exact_mut(stride)) {
        for (&grey, out) in row.iter().zip(out) {
            *out = if grey < 160 { 0 } else { 255 };
        }
    }
}

#[cfg(target_os = "linux")]
mod device {
    use super::{HEIGHT, WIDTH, sharpen};
    use std::fmt::Write;
    use std::io::{Error, Result};
    use std::time::{Duration, Instant};
    use vid_hal::epdc::{Rect, Waveform};
    use vid_hal::fb::Screen;
    use vid_hal::touch::Touch;
    use vid_reader::{Reader, Turn};

    type AnyResult = std::result::Result<(), Box<dyn std::error::Error>>;

    pub struct Panel {
        screen: Screen,
        frame: Vec<u8>,
        before: Vec<u8>,
    }

    impl Panel {
        pub fn open() -> Result<Panel> {
            let screen = Screen::open()?;
            if (screen.width, screen.height) != (WIDTH, HEIGHT) {
                return Err(Error::other("unexpected screen size"));
            }
            let mut before = vec![0; screen.frame_len()];
            screen.read(&mut before);
            Ok(Panel { frame: before.clone(), before, screen })
        }

        /// Shows a page in black and white; returns once it is visible.
        pub fn show_fast(&mut self, page: &[u8]) -> Result<()> {
            sharpen(page, WIDTH as usize, self.screen.stride, &mut self.frame);
            self.send(Waveform::Du, false)
        }

        /// Replaces the fast version of the page with smooth grey text.
        pub fn show_clean(&mut self, page: &[u8]) -> Result<()> {
            let rows = self.frame.chunks_exact_mut(self.screen.stride);
            for (row, out) in page.as_chunks::<{ WIDTH as usize }>().0.iter().zip(rows) {
                out[..row.len()].copy_from_slice(row);
            }
            self.send(Waveform::Gc16, false)
        }

        fn send(&mut self, waveform: Waveform, flash: bool) -> Result<()> {
            self.screen.write(&self.frame);
            let marker = self.screen.refresh(Rect { x: 0, y: 0, w: WIDTH, h: HEIGHT }, waveform, flash)?;
            self.screen.wait(marker)
        }
    }

    impl Drop for Panel {
        fn drop(&mut self) {
            self.frame.copy_from_slice(&self.before);
            let _ = self.send(Waveform::Gc16, true);
        }
    }

    /// Lets a person turn pages: right side next, left third back, top edge to
    /// leave. Also leaves after two quiet minutes.
    pub fn hands_on(panel: &mut Panel, reader: &Reader, report: &mut String) -> AnyResult {
        let mut touch = vid_hal::input::Panel::open()?;
        let mut times = Vec::new();
        let mut rough = true;
        let ended;
        panel.show_fast(&reader.page()?.pixels)?;
        loop {
            let limit = if rough { Duration::from_millis(400) } else { Duration::from_secs(120) };
            let (x, y) = match touch.next(limit)? {
                Some(Touch::Down { x, y }) => (x, y),
                Some(_) => continue,
                None if rough => {
                    panel.show_clean(&reader.page()?.pixels)?;
                    rough = false;
                    continue;
                }
                None => {
                    ended = "two quiet minutes".to_owned();
                    break;
                }
            };
            if y < 150 {
                ended = format!("a tap at {x}, {y}");
                break;
            }
            let start = Instant::now();
            let turn = if x < WIDTH as i32 / 3 { Turn::Back } else { Turn::Next };
            if let Some(page) = reader.turn(turn)? {
                panel.show_fast(&page.pixels)?;
                rough = true;
                times.push(start.elapsed().as_millis());
            }
        }
        writeln!(report, "your taps, touch to visible: {times:?} ms; closed by {ended}")?;
        Ok(())
    }

    pub fn background(awaited: bool) {
        if awaited { vid_hal::sys::usual_priority() } else { vid_hal::sys::lower_priority() }
    }

    pub fn peak_memory_mb() -> u64 {
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        let line = status.lines().find(|line| line.starts_with("VmHWM"));
        line.and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024
    }
}

#[cfg(not(target_os = "linux"))]
mod device {
    use super::{HEIGHT, WIDTH, sharpen};
    use std::io::Result;
    use std::time::Duration;
    use vid_reader::Reader;

    pub struct Panel {
        frame: Vec<u8>,
    }

    impl Panel {
        pub fn open() -> Result<Panel> {
            Ok(Panel { frame: vec![0; (WIDTH * HEIGHT) as usize] })
        }

        pub fn show_fast(&mut self, page: &[u8]) -> Result<()> {
            sharpen(page, WIDTH as usize, WIDTH as usize, &mut self.frame);
            std::thread::sleep(Duration::from_millis(383));
            Ok(())
        }

        pub fn show_clean(&mut self, page: &[u8]) -> Result<()> {
            self.frame.copy_from_slice(page);
            std::thread::sleep(Duration::from_millis(666));
            Ok(())
        }
    }

    pub fn hands_on(_: &mut Panel, _: &Reader, _: &mut String) -> Result<()> {
        Ok(())
    }

    pub fn background(_: bool) {}

    pub fn peak_memory_mb() -> u64 {
        0
    }
}
