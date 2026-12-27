//! Facts about the Kindle, and how fast its screen is. Nothing here records
//! the serial number, Wi-Fi details or book names.

use crate::report::Report;
use std::fs;
use std::time::Instant;
use vid_hal::epdc::{Rect, Waveform};
use vid_hal::fb::Screen;
use vid_hal::{input, sys};

pub fn describe(report: &mut Report) {
    report.section("device");
    report.line(format_args!("kernel: {}", sys::kernel().unwrap_or_else(|e| e.to_string())));
    report.line(format_args!("running as root: {}", sys::is_root()));
    report.line(format_args!("cores: {}", std::thread::available_parallelism().map_or(0, |n| n.get())));
    copy_lines(report, "/proc/cpuinfo", &["Processor", "model name", "Features", "BogoMIPS", "CPU part", "Hardware"]);
    copy_lines(report, "/proc/meminfo", &["MemTotal", "MemFree", "Cached", "SwapTotal"]);
    copy_lines(report, "/proc/bus/input/devices", &["N: Name", "H: Handlers"]);

    report.section("storage");
    copy_lines(report, "/proc/partitions", &[""]);
    copy_lines(report, "/proc/mounts", &["/dev/", "tmpfs", "rootfs", "fsp"]);
    for path in ["/", "/mnt/us", "/mnt/base-us", "/var/local", "/tmp"] {
        match sys::disk_space(path) {
            Ok((free, total)) => report.line(format_args!("{path}: {free} of {total} MB free")),
            Err(error) => report.line(format_args!("{path}: {error}")),
        }
    }
    let filesystems = fs::read_to_string("/proc/filesystems").unwrap_or_default();
    let names: Vec<_> = filesystems.lines().filter_map(|line| line.split_whitespace().last()).collect();
    report.line(format_args!("filesystems: {}", names.join(" ")));

    report.section("hardware controls");
    for folder in
        ["/sys/class/backlight", "/sys/class/power_supply", "/sys/class/rtc", "/sys/class/net", "/etc/upstart"]
    {
        report.line(format_args!("{folder}: {}", list(folder)));
    }
    for file in [
        "/sys/power/state",
        "/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_governors",
        "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor",
        "/sys/devices/system/cpu/cpu0/cpufreq/scaling_available_frequencies",
    ] {
        report.line(format_args!("{file}: {}", fs::read_to_string(file).unwrap_or_else(|e| e.to_string()).trim()));
    }
    let drivers = fs::read_to_string("/proc/modules").unwrap_or_default();
    let names: Vec<_> = drivers.lines().filter_map(|line| line.split_whitespace().next()).collect();
    report.line(format_args!("drivers: {}", names.join(" ")));
    let programs = [
        "/usr/sbin/wpa_supplicant",
        "/usr/bin/wpa_supplicant",
        "/sbin/udhcpc",
        "/usr/sbin/udhcpc",
        "/usr/sbin/eips",
        "/usr/bin/lipc-set-prop",
    ];
    let present: Vec<_> = programs.into_iter().filter(|path| fs::metadata(path).is_ok()).collect();
    report.line(format_args!("programs: {}", present.join(" ")));

    report.check("touch panel", || {
        let found = (0..8).find_map(|n| {
            let path = format!("/dev/input/event{n}");
            input::touch_range(&path).ok().map(|(x, y)| format!("{path}, x to {x}, y to {y}"))
        });
        found.ok_or_else(|| "none found".into())
    });
}

/// Copies the lines of `path` that start with one of `prefixes`.
fn copy_lines(report: &mut Report, path: &str, prefixes: &[&str]) {
    match fs::read_to_string(path) {
        Ok(text) => {
            for line in text.lines().filter(|line| prefixes.iter().any(|prefix| line.starts_with(prefix))) {
                report.line(line);
            }
        }
        Err(error) => report.line(format_args!("{path}: {error}")),
    }
}

fn list(folder: &str) -> String {
    let Ok(entries) = fs::read_dir(folder) else { return "none".into() };
    let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    names.sort_unstable();
    names.join(" ")
}

pub fn time_screen(report: &mut Report) {
    report.section("screen");
    let mut screen = match Screen::open() {
        Ok(screen) => screen,
        Err(error) => {
            report.check("open the screen", || Err(error.into()));
            return;
        }
    };
    report.line(format_args!(
        "{} x {}, {} bytes a row, rotate {}, grayscale {}",
        screen.width, screen.height, screen.stride, screen.rotate, screen.grayscale
    ));

    let mut before = vec![0u8; screen.frame_len()];
    screen.read(&mut before);
    let megabytes = before.len() as f64 / 1e6;
    let speed = |start: Instant, times: u32| megabytes * times as f64 / start.elapsed().as_secs_f64();

    let mut copy = vec![0u8; before.len()];
    let start = Instant::now();
    for _ in 0..20 {
        copy.copy_from_slice(std::hint::black_box(&before));
        std::hint::black_box(&mut copy);
    }
    report.line(format_args!("copy memory to memory: {:.0} MB/s", speed(start, 20)));
    let start = Instant::now();
    for _ in 0..5 {
        screen.write(&before);
    }
    report.line(format_args!("write to screen memory: {:.0} MB/s", speed(start, 5)));
    let start = Instant::now();
    for _ in 0..3 {
        screen.read(&mut copy);
    }
    report.line(format_args!("read from screen memory: {:.0} MB/s", speed(start, 3)));

    let all = Rect { x: 0, y: 0, w: screen.width, h: screen.height };
    let mut dark = false;
    for waveform in [Waveform::A2, Waveform::Du, Waveform::Gl16, Waveform::Gc16] {
        report.check(&format!("refresh {waveform:?}"), || {
            let mut times = Vec::new();
            for _ in 0..3 {
                dark = !dark;
                draw_bars(&mut copy, screen.stride, dark);
                let start = Instant::now();
                screen.write(&copy);
                let marker = screen.refresh(all, waveform, false)?;
                let sent = start.elapsed();
                screen.wait(marker)?;
                times.push(format!(
                    "{:.0}+{:.0}",
                    sent.as_secs_f64() * 1e3,
                    (start.elapsed() - sent).as_secs_f64() * 1e3
                ));
            }
            Ok(format!("draw+panel ms: {}", times.join(", ")))
        });
    }
    report.check("put the screen back", || {
        screen.write(&before);
        let marker = screen.refresh(all, Waveform::Gc16, true)?;
        screen.wait(marker)?;
        Ok(String::new())
    });
}

/// Wide black and white bars, so every refresh changes the whole panel.
fn draw_bars(frame: &mut [u8], stride: usize, dark_first: bool) {
    for (y, row) in frame.chunks_exact_mut(stride).enumerate() {
        row.fill(if (y / 90) % 2 == dark_first as usize { 0x00 } else { 0xFF });
    }
}
