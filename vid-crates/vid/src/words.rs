//! The words of a book, kept in a file of their own, so that looking through it again
//! takes a moment. Reading them out of the book takes much longer.
//!
//! Every part of a book has its words twice: as they are compared, one after the other,
//! and packed, as they are shown. Only parts where something was found are unpacked.

use crate::search::{Wanted, key, tokens};
use std::ops::Range;
use std::path::Path;
use vid_reader::{Hit, hit};
use vidpdf::{Book, Spot, Style, Word, pack, unpack};

const SIGN: &[u8] = b"vid words 1\n";
/// The words of a book are the same on a screen of any size.
const SIZE: (u32, u32) = (1072, 1448);
/// After so many words it is clear whether a book is in English letters.
const CLEAR: usize = 1000;
/// Numbers before the words of every part. The third is not used any more.
const NUMBERS: usize = 6;

pub struct Kept {
    bytes: Vec<u8>,
    parts: Vec<Part>,
}

struct Part {
    spot: Spot,
    key: Range<usize>,
    packed: Range<usize>,
    /// How long they are when they are unpacked.
    long: usize,
}

/// The words are being read out of a book, one part after the other.
pub struct Making {
    book: Book,
    at: Spot,
    bytes: Vec<u8>,
    /// Words so far, and those in other letters.
    words: usize,
    others: usize,
}

impl Making {
    /// None if the book cannot be read. It says so itself when it is opened.
    pub fn start(path: &Path) -> Option<Making> {
        let book = Book::open(path, None, SIZE.0, SIZE.1, &Style::default()).ok()?;
        Some(Making { book, at: Spot::default(), bytes: SIGN.to_vec(), words: 0, others: 0 })
    }

    /// Reads the next part. False if there is none, or if the book is in other letters
    /// than English, and nothing in it can be found.
    pub fn step(&mut self) -> bool {
        let Spot { chapter, page } = self.at;
        if chapter >= self.book.chapters() {
            return false;
        }
        let whole = self.book.reflowable();
        let words = if whole { self.book.chapter_text(chapter) } else { self.book.words(self.at) };
        self.put(&words.unwrap_or_default());
        if self.words >= CLEAR && self.others * 4 > self.words * 3 {
            self.bytes.truncate(SIGN.len());
            return false;
        }
        let last = whole || page + 1 >= self.book.chapter_pages(chapter).unwrap_or(0);
        self.at = if last { Spot { chapter: chapter + 1, page: 0 } } else { Spot { chapter, page: page + 1 } };
        true
    }

    fn put(&mut self, words: &[Word]) {
        let (key, all, others) = key(words);
        self.words += all;
        self.others += others;
        if all == others {
            return;
        }
        let plain = to_bytes(words);
        let packed = pack(&plain);
        let numbers = [self.at.chapter, self.at.page, 0, key.len() as u32, packed.len() as u32, plain.len() as u32];
        self.bytes.extend(numbers.into_iter().flat_map(u32::to_le_bytes));
        self.bytes.extend(key.as_bytes());
        self.bytes.extend(packed);
    }

    pub fn finish(self) -> Kept {
        Kept::from(self.bytes).expect("it was just made")
    }
}

impl Kept {
    /// None if there is no such file, or if it is damaged.
    pub fn read(path: &Path) -> Option<Kept> {
        Kept::from(std::fs::read(path).ok()?)
    }

    fn from(bytes: Vec<u8>) -> Option<Kept> {
        let mut parts = Vec::new();
        let mut at = SIGN.len();
        if bytes.get(..at)? != SIGN {
            return None;
        }
        while at < bytes.len() {
            let numbers = bytes.get(at..at + 4 * NUMBERS)?;
            let number = |i: usize| u32::from_le_bytes(numbers[4 * i..4 * i + 4].try_into().expect("four"));
            let start = at + 4 * NUMBERS;
            let middle = start.checked_add(number(3) as usize)?;
            at = middle.checked_add(number(4) as usize)?;
            // Checked once here, so that it can be trusted later.
            std::str::from_utf8(bytes.get(start..middle)?).ok()?;
            bytes.get(middle..at)?;
            parts.push(Part {
                spot: Spot { chapter: number(0), page: number(1) },
                key: start..middle,
                packed: middle..at,
                long: number(5) as usize,
            });
        }
        Some(Kept { bytes, parts })
    }

    /// Whole or not at all, should the battery be empty in between.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let new = path.with_extension("words.new");
        std::fs::write(&new, &self.bytes).and_then(|()| std::fs::rename(&new, path)).inspect_err(|_| {
            let _ = std::fs::remove_file(&new);
        })
    }

    /// The first places, `shown` at most, and how many there are, `most` at most.
    pub fn look(&self, wanted: &Wanted, shown: usize, most: usize) -> (Vec<Hit>, usize) {
        let (mut hits, mut count) = (Vec::new(), 0);
        for part in &self.parts {
            let key = std::str::from_utf8(&self.bytes[part.key.clone()]).unwrap_or_default();
            let (first, here) = wanted.places(key, shown - hits.len(), most - count);
            count += here;
            if !first.is_empty()
                && let Some(words) = unpack(&self.bytes[part.packed.clone()], part.long)
            {
                let words = from_bytes(&words, part.spot.page);
                let tokens = tokens(&words);
                for at in first {
                    if let Some(found) = tokens.get(at..at + wanted.len()) {
                        let range = found[0].words.start..found[found.len() - 1].words.end;
                        hits.push(hit(&words, range, part.spot.chapter));
                    }
                }
            }
            if count == most {
                break;
            }
        }
        (hits, count)
    }
}

/// Each word with the distance from the one before, whether it is joined to it, and
/// how long it is.
fn to_bytes(words: &[Word]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(words.len() * 8);
    let mut end = 0;
    for word in words.iter().filter(|word| !word.text.is_empty()) {
        // Letters are counted from the start of a part, and only ever go on.
        number(&mut bytes, word.letter.wrapping_sub(end));
        number(&mut bytes, (word.text.len() as u32) << 1 | u32::from(word.joined));
        bytes.extend(word.text.as_bytes());
        end = word.end();
    }
    bytes
}

fn from_bytes(bytes: &[u8], page: u32) -> Vec<Word> {
    let (mut words, mut at, mut end) = (Vec::new(), 0, 0u32);
    while at < bytes.len() {
        let letter = end.wrapping_add(next_number(bytes, &mut at));
        let long = next_number(bytes, &mut at);
        let Some(text) = bytes.get(at..at + (long >> 1) as usize) else { break };
        at += text.len();
        let text = String::from_utf8_lossy(text).into_owned();
        let word = Word { text, joined: long & 1 == 1, letter, page, area: [0; 4] };
        end = word.end();
        words.push(word);
    }
    words
}

/// Small numbers take one byte.
fn number(bytes: &mut Vec<u8>, mut number: u32) {
    while number >= 0x80 {
        bytes.push(number as u8 | 0x80);
        number >>= 7;
    }
    bytes.push(number as u8);
}

fn next_number(bytes: &[u8], at: &mut usize) -> u32 {
    let (mut number, mut shift) = (0u32, 0);
    while let Some(&byte) = bytes.get(*at) {
        *at += 1;
        number |= u32::from(byte & 0x7f).wrapping_shl(shift);
        if byte < 0x80 {
            break;
        }
        shift += 7;
    }
    number
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::matcher;

    fn real(name: &str) -> Option<std::path::PathBuf> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks").join(name);
        path.exists().then_some(path)
    }

    fn made(path: &Path) -> Kept {
        let mut making = Making::start(path).unwrap();
        while making.step() {}
        making.finish()
    }

    #[test]
    fn kept_words_find_the_same_as_the_book_itself() {
        for (name, typed) in [
            ("war-and-peace.epub", vec!["prince", "Prince Andrew", "napoléon bona", "war", "zebra", "th"]),
            ("alice-scan.pdf", vec!["rabbit", "the queen", "alice"]),
        ] {
            let Some(path) = real(name) else { return };
            let kept = made(&path);
            let mut book = Book::open(&path, None, SIZE.0, SIZE.1, &Style::default()).unwrap();
            for typed in typed {
                let matcher = matcher(typed);
                let mut hits = Vec::new();
                for chapter in 0..book.chapters() {
                    let pages = if book.reflowable() { 1 } else { book.chapter_pages(chapter).unwrap() };
                    for page in 0..pages {
                        let words = if book.reflowable() {
                            book.chapter_text(chapter)
                        } else {
                            book.words(Spot { chapter, page })
                        };
                        let mut words = words.unwrap();
                        words.retain(|word| !word.text.is_empty());
                        hits.extend(matcher(&words).into_iter().map(|range| hit(&words, range, chapter)));
                    }
                }
                let (found, count) = kept.look(&Wanted::new(typed), 40, 1_000_000);
                assert_eq!(count, hits.len(), "{typed} in {name}");
                hits.truncate(40);
                assert_eq!(found, hits, "{typed} in {name}");
                let (few, count) = kept.look(&Wanted::new(typed), 2, 100);
                assert_eq!((few.as_slice(), count), (&hits[..hits.len().min(2)], count.min(100)));
            }
        }
    }

    #[test]
    fn a_book_in_other_letters_is_not_read_to_its_end() {
        let folder = std::env::temp_dir().join(format!("vid-letters-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let part = |i: usize, line: &str| format!("<h2>vid {i}</h2><p>{}</p>", format!("{line} ").repeat(1500));
        let write = |name: &str, line: &dyn Fn(usize) -> &'static str| {
            let path = folder.join(name);
            let parts: String = (0..20).map(|i| part(i, line(i))).collect();
            std::fs::write(&path, format!("<html><body>{parts}</body></html>")).unwrap();
            path
        };
        let hindi = write("hindi.html", &|_| "किताब पढ़ी zebra किताब पढ़ी");
        let mut making = Making::start(&hindi).unwrap();
        assert!(making.book.chapters() > 2);
        assert!(!making.step());
        let kept = making.finish();
        assert_eq!((kept.bytes.as_slice(), kept.parts.len()), (SIGN, 0));
        // An English book may start with a chapter in another language, or have words of it.
        let mixed = made(&write("mixed.html", &|i| {
            if i % 2 == 0 { "एक किताब zebra" } else { "one zebra crossed" }
        }));
        assert_eq!(mixed.look(&Wanted::new("zebra"), 1, usize::MAX).1, 30_000);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_made_again() {
        let folder = std::env::temp_dir().join(format!("vid-words-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (book, file) = (folder.join("a.txt"), folder.join("1-2-3.words"));
        std::fs::write(&book, "A zebra walked past.\n\nAnother zebra did not.\n").unwrap();
        let kept = made(&book);
        kept.write(&file).unwrap();
        let bytes = std::fs::read(&file).unwrap();
        assert_eq!(Kept::read(&file).unwrap().look(&Wanted::new("ZEBR"), 5, 100).1, 2);
        assert!(!folder.join("1-2-3.words.new").exists());
        for cut in 0..bytes.len() {
            // Only the bare start and the whole are without fault.
            std::fs::write(&file, &bytes[..cut]).unwrap();
            assert_eq!(Kept::read(&file).is_some(), cut == SIGN.len(), "cut at {cut}");
        }
        for at in 0..bytes.len() {
            let mut bytes = bytes.clone();
            bytes[at] ^= 0x55;
            std::fs::write(&file, &bytes).unwrap();
            if let Some(kept) = Kept::read(&file) {
                kept.look(&Wanted::new("zebra"), 5, 100);
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn numbers_and_words_come_back() {
        let word = |text: &str, joined, letter| Word { text: text.into(), joined, letter, page: 7, area: [0; 4] };
        let words =
            [word("“War", false, 0), word("-like”", true, 4), word("పుస్తకం", false, 300), word("x", false, 90_000)];
        assert_eq!(from_bytes(&to_bytes(&words), 7), words);
        for number_ in [0, 1, 127, 128, 300, u32::MAX] {
            let mut bytes = Vec::new();
            number(&mut bytes, number_);
            assert_eq!(next_number(&bytes, &mut 0), number_);
        }
    }
}
