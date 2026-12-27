//! What vid remembers: places, bookmarks, highlights and settings.
//! Every change is on disk before the call returns, so a sudden restart loses nothing.

use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::Path;
use vidpdf::Place;

pub type Result<T> = rusqlite::Result<T>;

pub struct Store {
    db: Connection,
    /// Turns the time of the world into the time here, for the database.
    zone: String,
}

/// A book and where the reader left it.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBook {
    pub id: i64,
    /// Its path inside the books folder.
    pub file: String,
    /// Changes when the file does.
    pub stamp: String,
    pub title: String,
    pub author: String,
    /// None until it is first opened.
    pub place: Option<Place>,
    pub part: f32,
    pub chapter: String,
    pub within: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bookmark,
    Highlight,
}

/// Something marked in a book, from `place` up to the letter `end`.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub id: i64,
    pub book: i64,
    pub kind: Kind,
    pub place: Place,
    pub end: u32,
    pub words: String,
    pub remark: String,
    /// The chapter it is in, as shown to the reader.
    pub chapter: String,
    /// "Today", "Yesterday" or "22 Dec".
    pub day: String,
}

impl Store {
    /// Opens the database, making it if needed. A damaged one is set aside, not
    /// deleted, and a new one is started.
    pub fn open(path: &Path) -> Result<Store> {
        match Store::try_open(path) {
            Err(error) if damaged(&error) => {
                let aside = path.with_extension("damaged");
                std::fs::rename(path, aside).map_err(|_| error)?;
                Store::try_open(path)
            }
            result => result,
        }
    }

    fn try_open(path: &Path) -> Result<Store> {
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS books (
                 id INTEGER PRIMARY KEY, file TEXT NOT NULL UNIQUE, stamp TEXT NOT NULL,
                 title TEXT NOT NULL, author TEXT NOT NULL,
                 chapter INTEGER, letter INTEGER, part REAL NOT NULL DEFAULT 0,
                 name TEXT NOT NULL DEFAULT '', within TEXT NOT NULL DEFAULT '',
                 opened INTEGER NOT NULL DEFAULT 0);
             CREATE TABLE IF NOT EXISTS marks (
                 id INTEGER PRIMARY KEY, book INTEGER NOT NULL REFERENCES books(id), kind INTEGER NOT NULL,
                 chapter INTEGER NOT NULL, letter INTEGER NOT NULL, until INTEGER NOT NULL,
                 words TEXT NOT NULL, remark TEXT NOT NULL DEFAULT '', name TEXT NOT NULL,
                 made TEXT NOT NULL DEFAULT (datetime('now')));
             CREATE INDEX IF NOT EXISTS marks_by_book ON marks(book, chapter, letter);
             CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS texts (name TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        let health: String = db.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
        if health != "ok" {
            return Err(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT), None));
        }
        Ok(Store { db, zone: "localtime".into() })
    }

    /// Every known book, most recently opened first, then the newest of those
    /// that were never opened.
    pub fn books(&self) -> Result<Vec<SavedBook>> {
        let mut query = self.db.prepare(
            "SELECT id, file, stamp, title, author, chapter, letter, part, name, within FROM books
             ORDER BY opened DESC, id DESC",
        )?;
        let row = |row: &Row| {
            let place = row.get::<_, Option<u32>>(5)?.zip(row.get(6)?);
            Ok(SavedBook {
                id: row.get(0)?,
                file: row.get(1)?,
                stamp: row.get(2)?,
                title: row.get(3)?,
                author: row.get(4)?,
                place: place.map(|(chapter, letter)| Place { chapter, letter }),
                part: row.get(7)?,
                chapter: row.get(8)?,
                within: row.get(9)?,
            })
        };
        query.query_map([], row)?.collect()
    }

    /// Adds a book, or updates its details and keeps its place. Returns its id.
    pub fn put_book(&self, file: &str, stamp: &str, title: &str, author: &str) -> Result<i64> {
        self.db.query_row(
            "INSERT INTO books (file, stamp, title, author) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(file) DO UPDATE SET stamp = ?2, title = ?3, author = ?4 RETURNING id",
            params![file, stamp, title, author],
            |row| row.get(0),
        )
    }

    /// Puts a book first in the list.
    pub fn opened(&self, book: i64) -> Result<()> {
        let next = "UPDATE books SET opened = (SELECT max(opened) + 1 FROM books) WHERE id = ?1";
        self.db.execute(next, [book]).map(drop)
    }

    pub fn save_place(&self, book: i64, place: Place, part: f32, chapter: &str, within: &str) -> Result<()> {
        let query = "UPDATE books SET chapter = ?2, letter = ?3, part = ?4, name = ?5, within = ?6 WHERE id = ?1";
        self.db.execute(query, params![book, place.chapter, place.letter, part, chapter, within]).map(drop)
    }

    /// Marks of one kind, newest first; in one book, in reading order.
    pub fn marks(&self, kind: Kind, book: Option<i64>) -> Result<Vec<Mark>> {
        let order = if book.is_some() { "chapter, letter" } else { "id DESC" };
        let mut query = self.db.prepare(&format!(
            "SELECT id, book, chapter, letter, until, words, remark, name,
                 CASE julianday('now', ?3, 'start of day') - julianday(made, ?3, 'start of day')
                     WHEN 0 THEN 'Today' WHEN 1 THEN 'Yesterday'
                     ELSE ltrim(strftime('%d ', made, ?3), '0') ||
                         substr('JanFebMarAprMayJunJulAugSepOctNovDec', strftime('%m', made, ?3) * 3 - 2, 3)
                 END
             FROM marks WHERE kind = ?1 AND (?2 IS NULL OR book = ?2) ORDER BY {order}"
        ))?;
        let row = |row: &Row| {
            Ok(Mark {
                id: row.get(0)?,
                book: row.get(1)?,
                kind,
                place: Place { chapter: row.get(2)?, letter: row.get(3)? },
                end: row.get(4)?,
                words: row.get(5)?,
                remark: row.get(6)?,
                chapter: row.get(7)?,
                day: row.get(8)?,
            })
        };
        query.query_map(params![kind as i64, book, self.zone], row)?.collect()
    }

    pub fn add_mark(&self, book: i64, kind: Kind, at: Place, end: u32, words: &str, chapter: &str) -> Result<i64> {
        self.db.execute(
            "INSERT INTO marks (book, kind, chapter, letter, until, words, name) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![book, kind as i64, at.chapter, at.letter, end, words, chapter],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    /// Moves the ends of a mark within its chapter.
    pub fn change_mark(&self, id: i64, from: u32, end: u32, words: &str) -> Result<()> {
        let query = "UPDATE marks SET letter = ?2, until = ?3, words = ?4 WHERE id = ?1";
        self.db.execute(query, params![id, from, end, words]).map(drop)
    }

    pub fn remove_mark(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM marks WHERE id = ?1", [id]).map(drop)
    }

    pub fn setting(&self, name: &str) -> Result<Option<i64>> {
        self.db.query_row("SELECT value FROM settings WHERE name = ?1", [name], |row| row.get(0)).optional()
    }

    pub fn set(&self, name: &str, value: i64) -> Result<()> {
        let query = "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET value = ?2";
        self.db.execute(query, params![name, value]).map(drop)
    }

    pub fn text(&self, name: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT value FROM texts WHERE name = ?1", [name], |row| row.get(0)).optional()
    }

    pub fn set_text(&self, name: &str, value: &str) -> Result<()> {
        let query = "INSERT INTO texts VALUES (?1, ?2) ON CONFLICT(name) DO UPDATE SET value = ?2";
        self.db.execute(query, params![name, value]).map(drop)
    }

    /// Minutes from the time of the world to the time here.
    pub fn zone(&self) -> Result<i32> {
        let query = "SELECT round((julianday('now', ?1) - julianday('now')) * 1440)";
        self.db.query_row(query, [&self.zone], |row| row.get::<_, f64>(0)).map(|minutes| minutes as i32)
    }

    /// Uses another time than the one this machine is set to.
    pub fn set_zone(&mut self, minutes: i32) {
        self.zone = format!("{minutes:+} minutes");
    }

    /// The date here, such as "2026-12-25".
    pub fn today(&self) -> Result<String> {
        self.db.query_row("SELECT date('now', ?1)", [&self.zone], |row| row.get(0))
    }

    /// The time of day here, such as "21:40".
    pub fn clock(&self) -> Result<String> {
        self.db.query_row("SELECT strftime('%H:%M', 'now', ?1)", [&self.zone], |row| row.get(0))
    }
}

fn damaged(error: &rusqlite::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    matches!(error.sqlite_error_code(), Some(DatabaseCorrupt | NotADatabase))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("vid-store-{name}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        path
    }

    #[test]
    fn everything_is_still_there_after_opening_again() {
        let path = file("again");
        let place = Place { chapter: 3, letter: 1234 };
        {
            let store = Store::open(&path).unwrap();
            let a = store.put_book("a.epub", "1", "Alpha", "").unwrap();
            let b = store.put_book("b.epub", "1", "Beta", "B").unwrap();
            store.opened(a).unwrap();
            store.opened(b).unwrap();
            store.save_place(b, place, 0.5, "Chapter I", "Book One").unwrap();
            // A replaced file keeps its place.
            assert_eq!(store.put_book("b.epub", "2", "Beta 2", "B").unwrap(), b);
            store.add_mark(b, Kind::Highlight, place, 1240, "some words", "Chapter I").unwrap();
            let gone = store.add_mark(b, Kind::Bookmark, place, 1300, "", "Chapter I").unwrap();
            store.remove_mark(gone).unwrap();
            store.set("text", 4).unwrap();
            store.set("text", 5).unwrap();
        }
        let store = Store::open(&path).unwrap();
        let books = store.books().unwrap();
        assert_eq!(books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(), ["Beta 2", "Alpha"]);
        assert_eq!((books[0].place, books[0].part, books[1].place), (Some(place), 0.5, None));
        let marks = store.marks(Kind::Highlight, None).unwrap();
        assert_eq!((marks.len(), marks[0].day.as_str(), marks[0].end), (1, "Today", 1240));
        assert!(store.marks(Kind::Bookmark, Some(books[0].id)).unwrap().is_empty());
        assert_eq!((store.setting("text").unwrap(), store.setting("line").unwrap()), (Some(5), None));
        assert_eq!(store.clock().unwrap().len(), 5);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_time_zone_can_be_chosen() {
        let path = file("zone");
        let mut store = Store::open(&path).unwrap();
        store.set_zone(0);
        assert_eq!(store.zone().unwrap(), 0);
        let minutes = |clock: String| {
            let (hours, minutes) = clock.split_once(':').unwrap();
            hours.parse::<i32>().unwrap() * 60 + minutes.parse::<i32>().unwrap()
        };
        let world = minutes(store.clock().unwrap());
        for zone in [330, -570] {
            store.set_zone(zone);
            assert_eq!(store.zone().unwrap(), zone);
            // The next minute may just have begun.
            assert!([0, 1].contains(&(minutes(store.clock().unwrap()) - world - zone).rem_euclid(1440)));
        }
        store.set_text("words", "Good night").unwrap();
        store.set_text("words", "\u{c28}\u{c3f}").unwrap();
        assert_eq!(store.text("words").unwrap().as_deref(), Some("\u{c28}\u{c3f}"));
        assert_eq!(store.text("other").unwrap(), None);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let path = file("damaged");
        std::fs::write(&path, [7u8; 9000]).unwrap();
        let store = Store::open(&path).unwrap();
        assert!(store.books().unwrap().is_empty());
        let aside = path.with_extension("damaged");
        assert_eq!(std::fs::read(&aside).unwrap(), [7u8; 9000]);
        std::fs::remove_file(aside).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
