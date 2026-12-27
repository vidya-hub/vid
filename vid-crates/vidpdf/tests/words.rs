//! Places in the text, on the real test books. Skipped if they are missing.

use std::path::{Path, PathBuf};
use vidpdf::{Book, Place, Spot, Style, Word};

fn book(name: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks").join(name);
    path.exists().then_some(path)
}

fn open(path: &Path, text: f32) -> Book {
    Book::open(path, None, 1072, 1448, &Style { text, ..Style::default() }).unwrap()
}

#[test]
fn places_survive_a_new_text_size() {
    for (name, chapter) in [("war-and-peace.epub", 121), ("kanyasulkam-telugu.epub", 3)] {
        let Some(path) = book(name) else { return };
        let (mut small, mut large) = (open(&path, 34.0), open(&path, 58.0));
        let (few, many) = (small.chapter_words(chapter).unwrap(), large.chapter_words(chapter).unwrap());
        let text = |words: &[Word]| words.iter().map(|word| word.text.as_str()).collect::<String>();
        assert_eq!(text(&few), text(&many));
        assert!(large.chapter_pages(chapter).unwrap() > small.chapter_pages(chapter).unwrap());
        for page in 0..small.chapter_pages(chapter).unwrap() {
            let spot = Spot { chapter, page };
            let words = small.words(spot).unwrap();
            let place = small.place(spot, &words);
            assert_eq!(small.find(place).unwrap(), spot, "{name}");
            let there = large.find(place).unwrap();
            let shown = large.words(there).unwrap();
            assert!(shown.first().unwrap().letter <= place.letter && place.letter < shown.last().unwrap().end());
        }
    }
}

#[test]
fn words_are_where_they_are_drawn() {
    for (name, spot) in [
        ("war-and-peace.epub", Spot { chapter: 121, page: 1 }),
        ("kanyasulkam-telugu.epub", Spot { chapter: 3, page: 2 }),
        ("alice-scan.pdf", Spot { chapter: 0, page: 20 }),
    ] {
        let Some(path) = book(name) else { return };
        let mut book = open(&path, 42.0);
        let words = book.words(spot).unwrap();
        let page = book.draw(spot).unwrap();
        let dark = |word: &Word| {
            let [x, y, w, h] = word.area;
            let rows = y.max(0)..(y + h).min(1448);
            let row = |y: i32| page[(y * 1072 + x) as usize..(y * 1072 + (x + w).min(1072)) as usize].iter();
            rows.flat_map(row).filter(|&&pixel| pixel < 140).count()
        };
        for word in &words {
            let [x, y, w, h] = word.area;
            assert!(x >= 0 && y >= -8 && x + w <= 1073 && y + h <= 1456, "{name} {word:?}");
        }
        if name.ends_with("pdf") {
            // This page is shorthand, which its machine-read text mistakes for
            // letters. Only the printed heading can be checked, and that well.
            for heading in ["DOWN", "THE", "RABBIT-HOLE"] {
                let word = words.iter().find(|word| word.text == heading).expect(heading);
                let area = (word.area[2] * word.area[3]) as usize;
                assert!(dark(word) * 8 > area, "{name}: {word:?} has little ink");
            }
        } else {
            let mut letters = words.iter().filter(|word| word.text.chars().any(char::is_alphanumeric));
            assert!(letters.clone().count() > 20 && letters.all(|word| dark(word) > 0), "{name}: a word is not there");
        }
    }
}

#[test]
fn fixed_pages_have_places_too() {
    let Some(path) = book("alice-scan.pdf") else { return };
    let mut book = open(&path, 42.0);
    for page in [0, 20, 167] {
        let spot = Spot { chapter: 0, page };
        let words = book.words(spot).unwrap();
        let place = book.place(spot, &words);
        assert_eq!(book.find(place).unwrap(), spot);
    }
    assert_eq!(book.find(Place { chapter: 9, letter: u32::MAX }).unwrap(), Spot { chapter: 0, page: 167 });
}

#[test]
fn markdown_is_read_to_its_last_letter() {
    let path = std::env::temp_dir().join(format!("vid-last-letter-{}.md", std::process::id()));
    for text in ["# A walk\n\nIt was early.", "# A walk\n\nIt was early.\n", "x"] {
        std::fs::write(&path, text).unwrap();
        let words = open(&path, 42.0).chapter_words(0).unwrap();
        let last = words.last().map(|word| word.text.clone());
        assert_eq!(last.as_deref(), Some(if text == "x" { "x" } else { "early." }), "{words:?}");
    }
    std::fs::remove_file(path).unwrap();
}

/// The same long text in each of the kinds that are read in parts.
fn large(kind: &str) -> String {
    let mut text = String::from(if kind == "html" { "<!DOCTYPE html><title>Large</title><body><div>" } else { "" });
    for chapter in 0..20 {
        let next = (chapter + 1) % 20;
        text += &match kind {
            // Capitals and missing ends are fine in HTML.
            "html" => {
                format!("<H2 id=c{chapter}>Chapter {chapter}</H2><P>See <a href='#c{next}'>the next</a>.<h3>Name</h3>")
            }
            "md" => format!(
                "\n## Chapter {chapter}\n\nSee [the next](#chapter-{next}) or [this][away].\n\n### Name\n\n\
                 | a | b |\n|---|---|\n| 1 | 2 |\n\n- one\n- two\n\n```\nlet a = <b>;\n\n# no heading\n```\n"
            ),
            _ => format!("\n\nCHAPTER {chapter}. Name\n\n"),
        };
        for line in 0..60 {
            let words = "with several words ".repeat(12);
            text += &match kind {
                "html" => format!("<p>Line {line} &amp; more&nbsp;of <em>it</em>, {words}<br>"),
                "md" => format!("\nLine {line} & more of *it*, {words}\n"),
                _ => format!("\nLine\t{line} é\t& more < of it,\n{words}\n"),
            };
        }
    }
    // Where a link leads may be written at the very end.
    text + if kind == "md" { "\n[away]: https://example.com/\n" } else { "" }
}

/// Large files are read in parts, and nothing may be lost or look different by that.
#[test]
fn a_large_file_reads_the_same_in_parts() {
    for kind in ["html", "md", "txt"] {
        let path = std::env::temp_dir().join(format!("vid-parts-{}.{kind}", std::process::id()));
        std::fs::write(&path, large(kind)).unwrap();
        let mut whole = Book::open_whole(&path, 1072, 1448, &Style::default()).unwrap();
        let mut parts = open(&path, 42.0);
        std::fs::remove_file(&path).unwrap();
        assert!(parts.chapters() >= 10 && whole.chapters() == 1, "{kind}: {} parts", parts.chapters());
        let text = |book: &mut Book| {
            let words: Vec<_> = (0..book.chapters()).flat_map(|chapter| book.chapter_words(chapter).unwrap()).collect();
            words.into_iter().map(|word| (word.text, word.area[2..].to_vec())).collect::<Vec<_>>()
        };
        let (one, other) = (text(&mut parts), text(&mut whole));
        if let Some(at) = (0..one.len().max(other.len())).find(|&at| one.get(at) != other.get(at)) {
            panic!("{kind}: word {at} is {:?} and not {:?}", one.get(at), other.get(at));
        }
        // The first page looks as it always did.
        assert!(parts.draw(Spot::default()).unwrap() == whole.draw(Spot::default()).unwrap(), "{kind}");

        // Places from before are still right.
        let words = whole.chapter_words(0).unwrap();
        for old in [&words[5], &words[words.len() / 2], &words[words.len() - 1]] {
            let spot = parts.find(Place { chapter: 0, letter: old.letter }).unwrap();
            let near = parts.words(spot).unwrap();
            let here = words.iter().position(|word| word.letter == old.letter).unwrap();
            let before: usize = (0..spot.chapter).map(|chapter| parts.chapter_words(chapter).unwrap().len()).sum();
            let first = parts.chapter_words(spot.chapter).unwrap();
            let first = before + first.iter().position(|word| word.page == spot.page).unwrap();
            assert!((first..first + near.len()).contains(&here), "{kind}: {here} is not in {first} + {}", near.len());
        }

        let contents = parts.contents().unwrap();
        assert_eq!(contents.len(), if kind == "txt" { 20 } else { 40 }, "{kind}");
        let last = contents.iter().rfind(|line| line.title.starts_with(['C'])).unwrap();
        let there = parts.follow(last).unwrap();
        assert_eq!(there.chapter, parts.chapters() - 1, "{kind}");
        assert!(parts.words(there).unwrap().iter().any(|word| word.text.starts_with("19")), "{kind}");
        if kind == "txt" {
            continue;
        }
        let lines =
            |lines: Vec<vidpdf::Entry>| lines.into_iter().map(|line| (line.depth, line.title)).collect::<Vec<_>>();
        assert_eq!(lines(contents), lines(whole.contents().unwrap()), "{kind}");
        let links = parts.links(Spot::default()).unwrap();
        let (there, _) = parts.target(&links[0].to).unwrap().unwrap();
        assert!(!links[0].outside && parts.words(there).unwrap().iter().any(|word| word.text == "1"), "{kind}");
        assert!(kind == "html" || links[1].outside);
    }
}

#[test]
fn text_without_pages_is_the_same_text() {
    for name in ["war-and-peace.epub", "kanyasulkam-telugu.epub"] {
        let Some(path) = book(name) else { return };
        let (mut quick, mut whole) = (open(&path, 42.0), open(&path, 42.0));
        for chapter in 0..quick.chapters().min(40) {
            let plain = |words: Vec<Word>| -> Vec<(String, bool, u32)> {
                words.into_iter().map(|word| (word.text, word.joined, word.letter)).collect()
            };
            let text = plain(quick.chapter_text(chapter).unwrap());
            assert_eq!(text, plain(whole.chapter_words(chapter).unwrap()), "{name} {chapter}");
        }
        // The pages can still be made afterwards.
        let spot = Spot { chapter: 3, page: 0 };
        assert!(quick.words(spot).unwrap() == whole.words(spot).unwrap());
    }
}
