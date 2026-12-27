//! How the books, articles and notes in the Library are arranged: as covers or
//! in lines, in which order, and which of them.

use crate::screens::{Article, Note, Reading, Stage, in_order};
use crate::ui::Action;
use std::path::Path;

/// Every kind of file that can be read as a book.
pub const KINDS: [&str; 10] = ["epub", "pdf", "mobi", "fb2", "cbz", "txt", "md", "html", "htm", "xhtml"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Epub,
    Pdf,
    Mobi,
    Fb2,
    Cbz,
    Txt,
    Md,
    Html,
}

impl Format {
    pub const ALL: [(Format, &str); 8] = [
        (Format::Epub, "EPUB"),
        (Format::Pdf, "PDF"),
        (Format::Mobi, "MOBI"),
        (Format::Fb2, "FB2"),
        (Format::Cbz, "CBZ"),
        (Format::Txt, "TXT"),
        (Format::Md, "MD"),
        (Format::Html, "HTML"),
    ];

    /// By the end of a file's name.
    pub fn of(file: &str) -> Option<Format> {
        let end = Path::new(file).extension()?.to_str()?.to_ascii_uppercase();
        let end = if ["HTM", "XHTML"].contains(&end.as_str()) { "HTML" } else { &end };
        Format::ALL.iter().find(|(_, name)| *name == end).map(|(format, _)| *format)
    }

    pub fn name(self) -> &'static str {
        Format::ALL[self as usize].1
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Opened,
    Added,
    Title,
}

impl Sort {
    pub const ALL: [Sort; 3] = [Sort::Opened, Sort::Added, Sort::Title];

    pub fn name(self, articles: bool) -> &'static str {
        let first = if articles { "Unfinished first" } else { "Last opened" };
        [first, "Date added", "A to Z"][self as usize]
    }
}

/// How far the reader is, as the name of a choice.
pub fn stage_name(stage: Stage) -> &'static str {
    match stage {
        Stage::New => "Not started",
        Stage::Started => "Reading",
        Stage::Finished => "Finished",
        Stage::Away => "On the server",
    }
}

/// The order and the filters below their words, with one of them unfolded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Popup {
    #[default]
    Away,
    Folded,
    Sort,
    Stage,
    Format,
    /// The books with notes in them, and which page of these.
    Book(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shelf {
    /// Covers side by side, instead of one in a line.
    pub grid: bool,
    pub sort: Sort,
    /// Only those the reader is that far with.
    pub stage: Option<Stage>,
    /// Only the books of one format.
    pub format: Option<Format>,
}

impl Default for Shelf {
    fn default() -> Shelf {
        Shelf { grid: true, sort: Sort::Opened, stage: None, format: None }
    }
}

impl Shelf {
    /// As one number for the settings. The filters are not kept: books that seem to
    /// be missing the next day would be a riddle.
    pub fn number(self) -> i64 {
        self.sort as i64 * 2 + i64::from(self.grid)
    }

    pub fn from_number(number: i64) -> Shelf {
        let sort = usize::try_from(number / 2).ok().and_then(|sort| Sort::ALL.get(sort)).copied();
        Shelf { grid: number % 2 == 1, sort: sort.unwrap_or_default(), ..Shelf::default() }
    }

    /// Everything again, in the same order.
    pub fn whole(self) -> Shelf {
        Shelf { stage: None, format: None, ..self }
    }

    pub fn is_whole(self) -> bool {
        self == self.whole()
    }

    /// The formats there are, if there is a choice.
    pub fn formats(books: &[Reading]) -> Vec<Format> {
        let there = |format| books.iter().any(|book| Format::of(&book.file) == Some(format));
        let formats: Vec<Format> = Format::ALL.into_iter().map(|(format, _)| format).filter(|&f| there(f)).collect();
        if formats.len() > 1 { formats } else { Vec::new() }
    }

    /// How far the reader is with them, if there is a choice.
    pub fn stages(there: impl Iterator<Item = Stage>) -> Vec<Stage> {
        let there: Vec<Stage> = there.collect();
        let all = [Stage::New, Stage::Started, Stage::Finished, Stage::Away];
        let stages: Vec<Stage> = all.into_iter().filter(|stage| there.contains(stage)).collect();
        if stages.len() > 1 { stages } else { Vec::new() }
    }

    /// The places of the books to show. `books` has the one opened last first,
    /// and those never opened at the end.
    pub fn order(self, books: &[Reading]) -> Vec<usize> {
        let shown = |i: &usize| {
            let book = &books[*i];
            self.format.is_none_or(|only| Format::of(&book.file) == Some(only))
                && self.stage.is_none_or(|only| book.stage() == only)
        };
        let mut order: Vec<usize> = (0..books.len()).filter(shown).collect();
        match self.sort {
            Sort::Opened => {}
            // Each new book gets the next number.
            Sort::Added => order.sort_by_key(|&i| std::cmp::Reverse(books[i].id)),
            Sort::Title => order.sort_by_cached_key(|&i| (books[i].card.title.to_lowercase(), books[i].id)),
        }
        order
    }

    /// The same for articles, of which the newest is the first.
    pub fn order_articles(self, articles: &[Article]) -> Vec<usize> {
        let mut order = in_order(articles);
        order.retain(|&i| self.stage.is_none_or(|only| articles[i].stage() == only));
        match self.sort {
            Sort::Opened => {}
            Sort::Added => order.sort_unstable(),
            Sort::Title => order.sort_by_cached_key(|&i| (articles[i].title.to_lowercase(), i)),
        }
        order
    }
}

/// The three parts of the Library.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Books,
    Articles,
    Notes,
}

impl Tab {
    pub const ALL: [(Tab, &str, Action); 3] = [
        (Tab::Books, "Books", Action::Books),
        (Tab::Articles, "Articles", Action::Articles),
        (Tab::Notes, "Notes", Action::Notes),
    ];

    pub fn from_number(number: i64) -> Tab {
        usize::try_from(number).ok().and_then(|tab| Tab::ALL.get(tab)).map_or(Tab::Books, |tab| tab.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteSort {
    #[default]
    Newest,
    Oldest,
    Book,
}

impl NoteSort {
    pub const ALL: [NoteSort; 3] = [NoteSort::Newest, NoteSort::Oldest, NoteSort::Book];

    pub fn name(self) -> &'static str {
        ["Newest first", "Oldest first", "By book"][self as usize]
    }

    pub fn from_number(number: i64) -> NoteSort {
        usize::try_from(number).ok().and_then(|sort| NoteSort::ALL.get(sort)).copied().unwrap_or_default()
    }
}

/// How the notes are arranged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoteShelf {
    pub sort: NoteSort,
    /// Only those from this book or article. Not kept, as the filters of books.
    pub book: Option<i64>,
}

impl NoteShelf {
    /// Without a book that has no notes any more.
    pub fn checked(self, notes: &[&Note]) -> NoteShelf {
        NoteShelf { book: self.book.filter(|&book| notes.iter().any(|note| note.from == book)), ..self }
    }

    /// The places of the notes to show. `notes` has the newest first.
    pub fn order(self, notes: &[&Note]) -> Vec<usize> {
        let mut order: Vec<usize> = (0..notes.len()).collect();
        order.retain(|&i| self.book.is_none_or(|only| notes[i].from == only));
        match self.sort {
            NoteSort::Newest => {}
            NoteSort::Oldest => order.reverse(),
            // As they come while reading.
            NoteSort::Book => order.sort_by_cached_key(|&i| (notes[i].book.to_lowercase(), notes[i].from, notes[i].at)),
        }
        order
    }

    /// The books with notes in them, if there is a choice. The one with the newest
    /// note is the first.
    pub fn books<'a>(notes: &[&'a Note]) -> Vec<(i64, &'a str)> {
        let mut books: Vec<(i64, &str)> = Vec::new();
        for note in notes {
            if !books.iter().any(|book| book.0 == note.from) {
                books.push((note.from, &note.book));
            }
        }
        if books.len() > 1 { books } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Card;

    #[test]
    fn notes_can_be_put_in_any_order() {
        let note = |from, book: &str, chapter| Note {
            from,
            at: vidpdf::Place { chapter, letter: 0 },
            book: book.into(),
            words: String::new(),
            remark: String::new(),
            place: String::new(),
            day: String::new(),
        };
        let notes = [note(1, "Peace", 5), note(2, "alice", 3), note(1, "Peace", 2)];
        let notes: Vec<&Note> = notes.iter().collect();
        let order = |sort, book| NoteShelf { sort, book }.order(&notes);
        assert_eq!(order(NoteSort::Newest, None), [0, 1, 2]);
        assert_eq!(order(NoteSort::Oldest, None), [2, 1, 0]);
        assert_eq!(order(NoteSort::Book, None), [1, 2, 0]);
        assert_eq!(order(NoteSort::Newest, Some(1)), [0, 2]);
        assert_eq!(NoteShelf::books(&notes), [(1, "Peace"), (2, "alice")]);
        assert!(NoteShelf::books(&notes[..1]).is_empty());
        // The last note of a book was removed while only that book was shown.
        assert_eq!(NoteShelf { sort: NoteSort::Oldest, book: Some(9) }.checked(&notes).book, None);
        for number in [-1, 0, 2, 9] {
            NoteSort::from_number(number);
            Tab::from_number(number);
        }
        for (i, (tab, ..)) in Tab::ALL.into_iter().enumerate() {
            assert_eq!((tab as usize, Tab::from_number(i as i64)), (i, tab));
        }
    }

    #[test]
    fn books_can_be_put_in_any_order() {
        let book = |id, file: &str, title: &str| Reading {
            id,
            file: file.into(),
            card: Card { title: title.into(), ..Card::default() },
            ..Reading::default()
        };
        let books = [book(2, "b.PDF", "beta"), book(3, "deep/a.epub", "Alpha"), book(1, "c.htm", "కన్యాశుల్కము")];
        let mut shelf = Shelf::default();
        assert_eq!(shelf.order(&books), [0, 1, 2]);
        for sort in [Sort::Added, Sort::Title] {
            shelf.sort = sort;
            assert_eq!(shelf.order(&books), [1, 0, 2]);
        }
        assert_eq!(Shelf::formats(&books), [Format::Epub, Format::Pdf, Format::Html]);
        assert!(Shelf::formats(&books[..1]).is_empty());
        shelf.format = Some(Format::Html);
        assert_eq!(shelf.order(&books), [2]);
    }

    #[test]
    fn the_choice_is_remembered_and_formats_have_their_names() {
        for grid in [false, true] {
            for sort in Sort::ALL {
                let shelf = Shelf { grid, sort, ..Shelf::default() };
                assert_eq!(Shelf::from_number(shelf.number()), shelf);
            }
        }
        assert_eq!(Shelf::from_number(-7).sort, Sort::Opened);
        assert_eq!(Shelf::from_number(99).sort, Sort::Opened);
        for (format, name) in Format::ALL {
            assert_eq!(format.name(), name);
        }
        assert!(KINDS.iter().all(|kind| Format::of(&format!("a.{kind}")).is_some()));
        assert_eq!(Format::of("a.azw3"), None);
    }
}
