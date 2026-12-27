//! Times every page of a book, and writes a checksum of each if asked:
//! `vid-scan-times <book> [output file]`
use std::time::Instant;
use vidpdf::{Book, Spot, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut book = Book::open(args.next().ok_or("which book?")?.as_ref(), None, 1072, 1448, &Style::default())?;
    let mut out = args.next().map(std::fs::File::create).transpose()?;
    let mut times = Vec::new();
    for page in 0..book.chapter_pages(0)? {
        let start = Instant::now();
        let pixels = book.draw(Spot { chapter: 0, page })?;
        times.push((start.elapsed().as_secs_f64() * 1e3, page));
        if let Some(out) = &mut out {
            std::io::Write::write_all(out, &pixels)?;
        }
    }
    let all: f64 = times.iter().map(|time| time.0).sum();
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("mean {:.1} ms, slowest {:.1?}", all / times.len() as f64, &times[..6.min(times.len())]);
    Ok(())
}
