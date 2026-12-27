//! Draws the first page of every chapter: vid-pages book folder

use std::path::Path;
use vidpdf::{Book, Spot, Style};

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(book), Some(folder)) = (args.next(), args.next()) else {
        eprintln!("usage: vid-pages book folder");
        std::process::exit(2);
    };
    let mut book = Book::open_whole(Path::new(&book), 1072, 1448, &Style::default()).expect("the book opens");
    for chapter in 0..book.chapters() {
        let page = book.draw(Spot { chapter, page: 0 }).expect("the page draws");
        let mut picture = b"P5 1072 1448 255\n".to_vec();
        picture.extend(page);
        std::fs::write(Path::new(&folder).join(format!("{chapter:02}.pgm")), picture).expect("the picture is written");
    }
}
