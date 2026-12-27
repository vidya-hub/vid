//! Times what a reader waits for when a file is opened: `vid-open-times <file> [chapter]`
use std::time::Instant;
use vidpdf::{Book, Spot, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("which file?")?;
    let chapter = args.next().map_or(Ok(0), |chapter| chapter.parse())?;
    let start = Instant::now();
    let mut book = Book::open(path.as_ref(), None, 1072, 1448, &Style::default())?;
    let opened = start.elapsed();
    let contents = book.contents()?.len();
    let page = Spot { chapter, page: 0 };
    book.draw(page)?;
    let words = book.words(page)?.len();
    println!("opened after {opened:.0?}, first page after {:.0?}, with {words} words", start.elapsed());
    let mut most = (0, 0);
    let mut pages = 0;
    let start = Instant::now();
    for chapter in 0..book.chapters() {
        let count = book.chapter_pages(chapter)?;
        (pages, most) = (pages + count, most.max((count, chapter)));
    }
    println!(
        "{} chapters, {pages} pages, the longest {most:?}, {contents} lines of contents, counted in {:.0?}",
        book.chapters(),
        start.elapsed()
    );
    Ok(())
}
