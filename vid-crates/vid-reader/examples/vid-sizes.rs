//! Draws one page of a book at every text size, to judge how sharp it is:
//! `vid-sizes <book> <chapter> <output folder> [letter]`

use std::path::Path;
use vid_reader::{Reader, Request};
use vidpdf::{Place, Style};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (book, chapter, out) =
        (args.next().ok_or("book?")?, args.next().ok_or("chapter?")?.parse()?, args.next().ok_or("out?")?);
    let letter: u32 = args.next().map_or(Ok(3000), |letter| letter.parse())?;
    for text in [32.0, 37.0, 42.0, 48.0, 55.0, 64.0] {
        let request = Request {
            path: book.clone().into(),
            index: None,
            width: 1072,
            height: 1448,
            style: Style { text, ..Style::default() },
            start: Place { chapter, letter },
        };
        let page = Reader::open(request, |_| {})?.page()?;
        let inked: Vec<u8> = page.pixels.iter().copied().filter(|&grey| grey < 250).collect();
        let part =
            |low: u8, high: u8| inked.iter().filter(|&&grey| grey >= low && grey < high).count() * 100 / inked.len();
        println!("{text}: {}% black, {}% grey", part(0, 40), part(40, 250));
        let mut file = b"P5 1072 1448 255\n".to_vec();
        file.extend(&page.pixels);
        std::fs::write(Path::new(&out).join(format!("{text}.pgm")), file)?;
    }
    Ok(())
}
