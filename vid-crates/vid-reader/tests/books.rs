//! Reads the real books in vid-testbooks, skipping any that are missing.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use vid_reader::{Goal, Reader, Request, Turn};
use vidpdf::{Book, Place, Spot, Style, Word};

fn request(name: &str) -> Option<Request> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks").join(name);
    if !path.exists() {
        eprintln!("skipped: {name} is missing");
        return None;
    }
    Some(Request { path, index: None, width: 1072, height: 1448, style: Style::default(), start: Place::default() })
}

fn ink(page: &[u8]) -> usize {
    page.iter().filter(|&&pixel| pixel < 128).count()
}

fn there_and_back(name: &str, turns: usize) {
    let Some(request) = request(name) else { return };
    let reader = Reader::open(request, |_| {}).unwrap();
    assert!(reader.turn(Turn::Back).unwrap().is_none(), "nothing comes before the first page");
    let mut seen = vec![(reader.spot(), reader.page().unwrap())];
    for _ in 0..turns {
        let page = reader.turn(Turn::Next).unwrap().expect("the book is longer than this");
        assert_eq!(page.pixels.len(), 1072 * 1448);
        seen.push((reader.spot(), page));
    }
    assert!(seen.windows(2).all(|pair| pair[0].0 < pair[1].0), "pages are out of order");
    assert!(seen.iter().filter(|(_, page)| ink(&page.pixels) > 1000).count() > turns / 2, "most pages are blank");
    seen.pop();
    while let Some((spot, page)) = seen.pop() {
        let back = reader.turn(Turn::Back).unwrap().expect("this page was here before");
        assert_eq!(reader.spot(), spot);
        assert!(back.pixels == page.pixels, "{spot:?} looks different on the way back");
    }
}

#[test]
fn long_epub() {
    there_and_back("war-and-peace.epub", 60);
}

#[test]
fn telugu_epub() {
    there_and_back("kanyasulkam-telugu.epub", 40);
}

#[test]
fn scanned_pdf() {
    there_and_back("alice-scan.pdf", 25);
}

#[test]
fn stops_at_the_end() {
    let Some(mut request) = request("alice-scan.pdf") else { return };
    request.start = Place { chapter: 0, letter: u32::MAX };
    let reader = Reader::open(request, |_| {}).unwrap();
    assert_eq!(reader.spot().page, 167);
    assert!(reader.turn(Turn::Next).unwrap().is_none());
}

#[test]
fn a_saved_index_gives_the_same_pages() {
    let Some(request) = request("war-and-peace.epub") else { return };
    let index = std::env::temp_dir().join(format!("vid-index-{}", std::process::id()));
    let open = |index: Option<&PathBuf>| {
        Book::open(&request.path, index.map(PathBuf::as_path), 1072, 1448, &request.style).unwrap()
    };
    let mut book = open(None);
    let counts: Vec<u32> = (0..40).map(|chapter| book.chapter_pages(chapter).unwrap()).collect();
    book.save_index(&index).unwrap();
    let mut again = open(Some(&index));
    let same: Vec<u32> = (0..40).map(|chapter| again.chapter_pages(chapter).unwrap()).collect();
    let page = Spot { chapter: 20, page: 1 };
    assert!(book.draw(page).unwrap() == again.draw(page).unwrap());
    std::fs::remove_file(&index).unwrap();
    assert_eq!(counts, same);
}

#[test]
fn damaged_and_missing_books_are_errors() {
    let folder = std::env::temp_dir().join(format!("vid-damaged-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (name, bytes) in [("empty.epub", &b""[..]), ("junk.epub", b"not a book"), ("junk.pdf", b"%PDF-1.4 junk")] {
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        let request =
            Request { path, index: None, width: 1072, height: 1448, style: Style::default(), start: Place::default() };
        assert!(Reader::open(request, |_| {}).is_err(), "{name} opened");
    }
    assert!(Book::open(&folder.join("missing.epub"), None, 1072, 1448, &Style::default()).is_err());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn telugu_details_are_complete() {
    let Some(request) = request("kanyasulkam-telugu.epub") else { return };
    let mut book = Book::open(&request.path, None, 1072, 1448, &request.style).unwrap();
    assert_eq!((book.title().as_str(), book.author().as_str()), ("కన్యాశుల్కము (తొలికూర్పు)", "గురజాడ అప్పారావు"));
    assert!(book.contents().unwrap().iter().any(|entry| entry.title.ends_with("పంచమాంకము")));
}

/// Waits for the background thread to finish something.
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(60), "{what} took too long");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn jumps_land_where_they_should() {
    let Some(request) = request("war-and-peace.epub") else { return };
    let reader = Reader::open(request, |_| {}).unwrap();
    let contents = reader.contents();
    let line = contents.iter().position(|entry| entry.title.starts_with("BOOK SIX")).unwrap();
    let page = reader.go(Goal::Entry(line)).unwrap();
    assert!(page.words.iter().any(|word| word.text == "SIX"), "not the start of book six");
    let chapter = page.entry.unwrap();
    reader.turn(Turn::Next).unwrap();
    assert_eq!(reader.go(Goal::Chapter(Turn::Back)).unwrap().spot, page.spot);
    let next = reader.go(Goal::Chapter(Turn::Next)).unwrap();
    assert!(next.spot > page.spot && next.entry.unwrap() > chapter);
    assert_eq!(reader.go(Goal::Chapter(Turn::Back)).unwrap().spot, page.spot);
    assert_eq!(reader.go(Goal::Place(next.place)).unwrap().spot, next.spot);

    wait("counting", || {
        reader.go(Goal::Part(1.0)).unwrap();
        reader.part() == 1.0
    });
    assert!(reader.turn(Turn::Next).unwrap().is_none(), "the end is not the end");
    reader.go(Goal::Part(0.5)).unwrap();
    assert!((reader.part() - 0.5).abs() < 0.001);
    reader.go(Goal::Part(0.0)).unwrap();
    assert_eq!((reader.part(), reader.spot()), (0.0, Spot::default()));
}

#[test]
fn searches_the_whole_book_while_turning_pages() {
    for (name, wanted) in [("war-and-peace.epub", "war"), ("kanyasulkam-telugu.epub", "గిరీశ")] {
        let Some(request) = request(name) else { return };
        let reader = Reader::open(request, |_| {}).unwrap();
        let start = Instant::now();
        reader.find(Arc::new(move |words: &[Word]| {
            (0..words.len()).filter(|&i| words[i].text.contains(wanted)).map(|i| i..i + 1).collect()
        }));
        for _ in 0..5 {
            reader.turn(Turn::Next).unwrap();
        }
        wait("searching", || reader.found().unwrap().done);
        let found = reader.found().unwrap();
        println!("{name}: {} found in {:?}, {:?}", found.hits.len(), start.elapsed(), found.hits[0]);
        assert!(found.hits.len() > 10 && found.hits.windows(2).all(|pair| pair[0].place < pair[1].place));
        let hit = &found.hits[found.hits.len() / 2];
        let page = reader.go(Goal::Place(hit.place)).unwrap();
        assert_eq!(page.spot, hit.spot);
        assert!(page.words.iter().any(|word| word.letter == hit.place.letter && word.text.contains(wanted)));
    }
}

/// Changing the style of an open book must look exactly like opening it so.
#[test]
fn a_new_style_looks_like_a_fresh_book() {
    for (name, chapter, letter) in [("war-and-peace.epub", 181, 3411), ("kanyasulkam-telugu.epub", 3, 18251)] {
        let Some(first) = request(name) else { return };
        let start = Place { chapter, letter };
        let reader = Reader::open(Request { start, ..first }, |_| {}).unwrap();
        for (text, line_height, margin) in [(55.0, 1.4, 72), (32.0, 1.4, 72), (37.0, 1.9, 72), (64.0, 1.2, 200)] {
            let style = Style { text, line_height, margin, ..Style::default() };
            // One that is overtaken by the next must leave nothing behind.
            reader.restyle(Style { text: 48.0, ..Style::default() }, None, start);
            reader.restyle(Style { ..style }, None, start);
            let fresh = Reader::open(Request { style, start, ..request(name).unwrap() }, |_| {}).unwrap();
            for turn in [None, Some(Turn::Next), Some(Turn::Next), Some(Turn::Back)] {
                let page = |reader: &Reader| match turn {
                    Some(turn) => reader.turn(turn).unwrap().unwrap(),
                    None => reader.page().unwrap(),
                };
                let (changed, fresh) = (page(&reader), page(&fresh));
                assert_eq!(changed.spot, fresh.spot, "{name} at {text}");
                assert_eq!(changed.pages, fresh.pages, "{name} at {text}");
                assert!(changed.pixels == fresh.pixels, "{name} at {text} looks different");
            }
        }
    }
}

/// Turning faster than scans can be drawn must end on the right page.
#[test]
fn many_quick_turns_go_straight_to_the_last_page() {
    for (name, turns) in [("alice-scan.pdf", 40), ("war-and-peace.epub", 40), ("kanyasulkam-telugu.epub", 40)] {
        let Some(request) = request(name) else { return };
        let steps = Reader::open(request, |_| {}).unwrap();
        let one_by_one = Reader::open(self::request(name).unwrap(), |_| {}).unwrap();
        let started = Instant::now();
        for _ in 0..turns {
            steps.step(Turn::Next);
        }
        for _ in 0..5 {
            steps.step(Turn::Back);
        }
        assert!(started.elapsed() < Duration::from_millis(5), "{name}: asking took {:?}", started.elapsed());
        let page = steps.page().unwrap();
        let took = started.elapsed();
        let mut expected = None;
        for _ in 0..turns - 5 {
            expected = one_by_one.turn(Turn::Next).unwrap();
        }
        let expected = expected.unwrap();
        assert_eq!(page.spot, expected.spot, "{name}");
        assert!(page.pixels == expected.pixels, "{name} shows another page");
        assert!(steps.ended().is_none());
        println!("{name}: {turns} turns took {took:?}");
        // Far too many turns stop at the end, and say so once.
        steps.step(Turn::Back);
        steps.jump(Goal::Place(Place::default()));
        steps.step(Turn::Next);
        steps.step(Turn::Back);
        steps.step(Turn::Back);
        assert_eq!(steps.page().unwrap().spot, Spot::default());
        assert_eq!((steps.ended(), steps.ended()), (Some(Turn::Back), None));
    }
}

#[test]
fn pages_are_numbered_through_the_whole_book() {
    let Some(request) = request("war-and-peace.epub") else { return };
    let reader = Reader::open(request, |_| {}).unwrap();
    let begun = Instant::now();
    while reader.numbers(reader.spot()).is_none() {
        assert!(begun.elapsed() < Duration::from_secs(60), "the pages were never counted");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(reader.numbers(reader.spot()).unwrap().0, 1);
    // Over the ends of many short chapters, and to the end of the book.
    for number in 2..60 {
        reader.turn(Turn::Next).unwrap();
        assert_eq!(reader.numbers(reader.spot()).unwrap().0, number);
    }
    assert!(reader.spot().chapter > 1);
    reader.go(Goal::Part(1.0)).unwrap();
    let (last, all) = reader.numbers(reader.spot()).unwrap();
    assert!(last == all && all > 1000, "{last} of {all}");
}
