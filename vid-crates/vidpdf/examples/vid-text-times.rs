//! Times how long it takes to read all the words of a file: `vid-text-times <file>`
use std::time::Instant;
use vidpdf::{Book, Spot, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).ok_or("which file?")?;
    let start = Instant::now();
    let mut book = Book::open(path.as_ref(), None, 1072, 1448, &Style::default())?;
    let opened = start.elapsed();
    let (mut words, mut longest) = (0, 0);
    for chapter in 0..book.chapters() {
        let start = Instant::now();
        if book.reflowable() {
            words += book.chapter_text(chapter)?.len();
        } else {
            for page in 0..book.chapter_pages(chapter)? {
                words += book.words(Spot { chapter, page })?.len();
            }
        }
        longest = longest.max(start.elapsed().as_millis());
    }
    println!("opened after {opened:.0?}, {words} words after {:.0?}, the longest part {longest} ms", start.elapsed());
    Ok(())
}
