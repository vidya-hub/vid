//! The page-turn prototype: opens a book, turns pages at a reading pace and
//! reports how long each step took.
//!
//! `vid-read <book> <output folder> [turns] [pause in ms] [first chapter] [touch]`
//! On the Mac the panel is simulated with times measured on the Kindle, and the
//! first pages are saved as pictures.

mod panel;

use panel::Panel;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};
use vid_reader::{Reader, Request, Turn};
use vidpdf::{Book, Place, Style};

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(book), Some(folder)) = (args.next(), args.next()) else {
        eprintln!("usage: vid-read <book> <output folder> [turns] [pause in ms] [first chapter] [touch]");
        return ExitCode::from(2);
    };
    let turns = args.next().and_then(|n| n.parse().ok()).unwrap_or(30);
    let pause = args.next().and_then(|n| n.parse().ok()).unwrap_or(1500);
    let chapter = args.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let hands_on = args.next().as_deref() == Some("touch");
    match run(
        Path::new(&book),
        Path::new(&folder),
        turns,
        Duration::from_millis(pause),
        Place { chapter, letter: 0 },
        hands_on,
    ) {
        Ok(report) => {
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("vid-read: {book}: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(
    book: &Path,
    folder: &Path,
    turns: u32,
    pause: Duration,
    first: Place,
    hands_on: bool,
) -> Result<String, Box<dyn std::error::Error>> {
    let name = book.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let index: PathBuf = folder.join(format!("{name}.index"));
    let _ = std::fs::remove_file(&index);
    let mut panel = Panel::open()?;
    let request = |start| Request {
        path: book.to_owned(),
        index: Some(index.clone()),
        width: panel::WIDTH,
        height: panel::HEIGHT,
        style: Style::default(),
        start,
    };

    let mut report = format!("{name}\n");
    let start = Instant::now();
    let reader = Reader::open(request(first), panel::background)?;
    let ready = start.elapsed();
    panel.show_fast(&reader.page()?.pixels)?;
    writeln!(report, "first open: engine {} ms, text visible {} ms", ready.as_millis(), start.elapsed().as_millis())?;
    save(folder, &name, 0, &reader.page()?.pixels)?;

    // Reading pace: the page is cleaned up, then the reader reads for a while.
    let mut paced = Vec::new();
    for number in 1..=turns {
        panel.show_clean(&reader.page()?.pixels)?;
        std::thread::sleep(pause);
        let start = Instant::now();
        let Some(page) = reader.turn(Turn::Next)? else { break };
        let ready = start.elapsed();
        panel.show_fast(&page.pixels)?;
        paced.push((ready, start.elapsed()));
        if number <= 6 {
            save(folder, &name, number, &page.pixels)?;
        }
    }
    summary(&mut report, "turns at reading pace", &mut paced)?;

    // Skimming: turning again the moment the text appears.
    let mut skim = Vec::new();
    for _ in 0..turns.min(15) {
        let start = Instant::now();
        let Some(page) = reader.turn(Turn::Next)? else { break };
        let ready = start.elapsed();
        panel.show_fast(&page.pixels)?;
        skim.push((ready, start.elapsed()));
    }
    summary(&mut report, "turns when skimming", &mut skim)?;

    let (place, spot) = (reader.page()?.place, reader.spot());
    drop(reader); // saves the index
    let start = Instant::now();
    let reader = Reader::open(request(place), panel::background)?;
    let ready = start.elapsed();
    panel.show_fast(&reader.page()?.pixels)?;
    writeln!(report, "reopen: engine {} ms, text visible {} ms", ready.as_millis(), start.elapsed().as_millis())?;
    drop(reader);

    // Pages nobody prepared, which is what a jump within the book costs.
    let start = Instant::now();
    let mut book = Book::open(book, None, panel::WIDTH, panel::HEIGHT, &Style::default())?;
    write!(report, "unprepared: open {} ms, pages", start.elapsed().as_millis())?;
    let mut spot = spot;
    for _ in 0..5 {
        let start = Instant::now();
        book.draw(spot)?;
        write!(report, " {}", start.elapsed().as_millis())?;
        let Some(next) = book.after(spot)? else { break };
        spot = next;
    }
    writeln!(report, " ms")?;
    drop(book);
    if hands_on {
        panel::hands_on(&mut panel, &Reader::open(request(place), panel::background)?, &mut report)?;
    }
    writeln!(report, "most memory used: {} MB", panel::peak_memory_mb())?;
    let _ = std::fs::remove_file(&index);
    Ok(report)
}

fn summary(report: &mut String, title: &str, times: &mut [(Duration, Duration)]) -> std::fmt::Result {
    if times.is_empty() {
        return writeln!(report, "{title}: none");
    }
    let mut column = |pick: fn(&(Duration, Duration)) -> Duration| {
        times.sort_unstable_by_key(pick);
        let middle = pick(&times[times.len() / 2]).as_secs_f64() * 1000.0;
        (middle, pick(&times[times.len() - 1]).as_secs_f64() * 1000.0)
    };
    let (ready, visible) = (column(|t| t.0), column(|t| t.1));
    writeln!(
        report,
        "{title} ({}): page ready {:.1} ms (worst {:.1}), text visible {:.0} ms (worst {:.0})",
        times.len(),
        ready.0,
        ready.1,
        visible.0,
        visible.1
    )
}

/// Keeps a picture of the page, except on the Kindle.
fn save(folder: &Path, name: &str, number: u32, page: &[u8]) -> std::io::Result<()> {
    if cfg!(target_os = "linux") {
        return Ok(());
    }
    let mut picture = format!("P5 {} {} 255\n", panel::WIDTH, panel::HEIGHT).into_bytes();
    picture.extend_from_slice(page);
    std::fs::write(folder.join(format!("{name}-{number}.pgm")), picture)
}
