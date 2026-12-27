//! vidpdf, vid's book engine: EPUB, PDF, MOBI, FB2, CBZ and text.
//!
//! A small safe layer over MuPDF. A book is laid out one chapter at a time, so
//! opening a long one does not wait for the rest of it.

mod parts;

use std::ffi::{CStr, CString, c_char, c_float, c_int, c_ulong, c_void};
use std::fmt;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};

#[repr(C)]
struct RawBook {
    _private: [u8; 0],
}

unsafe extern "C" {
    // From zlib, which the engine uses itself.
    fn compressBound(long: c_ulong) -> c_ulong;
    fn compress2(to: *mut u8, room: *mut c_ulong, from: *const u8, long: c_ulong, level: c_int) -> c_int;
    fn uncompress(to: *mut u8, room: *mut c_ulong, from: *const u8, long: c_ulong) -> c_int;

    fn vp_new(cache_bytes: usize) -> *mut RawBook;
    fn vp_open(book: *mut RawBook, path: *const c_char, index: *const c_char, w: c_float, h: c_float) -> c_int;
    fn vp_open_parts(
        book: *mut RawBook,
        folder: *const c_char,
        names: *const *const c_char,
        data: *const *const u8,
        sizes: *const usize,
        count: c_int,
        index: *const c_char,
        w: c_float,
        h: c_float,
    ) -> c_int;
    fn vp_html(book: *mut RawBook, size: *mut usize) -> *const u8;
    fn vp_style(book: *mut RawBook, css: *const c_char, publisher_css: c_int, em: c_float) -> c_int;
    fn vp_chapters(book: *mut RawBook) -> c_int;
    fn vp_chapter_pages(book: *mut RawBook, chapter: c_int) -> c_int;
    fn vp_draw(book: *mut RawBook, chapter: c_int, page: c_int, grey: *mut u8) -> c_int;
    fn vp_detail(book: *mut RawBook, key: *const c_char, text: *mut c_char, size: c_int) -> c_int;
    fn vp_contents(book: *mut RawBook, add: AddEntry, list: *mut c_void) -> c_int;
    fn vp_link(book: *mut RawBook, uri: *const c_char, chapter: *mut c_int, page: *mut c_int, y: *mut c_float)
    -> c_int;
    fn vp_links(book: *mut RawBook, chapter: c_int, page: c_int, add: AddLink, list: *mut c_void) -> c_int;
    fn vp_words(book: *mut RawBook, chapter: c_int, page: c_int, add: AddWord, list: *mut c_void) -> c_int;
    fn vp_view(book: *mut RawBook, zoom: c_float, left: c_float, top: c_float);
    fn vp_reflowable(book: *mut RawBook) -> c_int;
    fn vp_save_index(book: *mut RawBook, path: *const c_char) -> c_int;
    fn vp_error(book: *mut RawBook) -> *const c_char;
    fn vp_close(book: *mut RawBook);
}

type AddEntry = extern "C" fn(*mut c_void, c_int, *const c_char, *const c_char, c_int, c_int);
#[rustfmt::skip]
type AddWord = extern "C" fn(*mut c_void, *const c_char, c_int, c_int, c_int, c_float, c_float, c_float, c_float);

type AddLink = extern "C" fn(*mut c_void, *const c_char, c_int, c_float, c_float, c_float, c_float);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error(String);

impl Error {
    pub fn new(message: impl Into<String>) -> Error {
        Error(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A page: its chapter and its place in that chapter, both from zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub chapter: u32,
    pub page: u32,
}

/// A place in the text that stays right when the text size changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place {
    pub chapter: u32,
    /// Letters before it in the chapter. Fixed pages each start a new hundred thousand.
    pub letter: u32,
}

/// The part of a fixed page that is looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct View {
    /// 100 shows the whole page.
    pub percent: u32,
    /// The top left corner, in pixels of the enlarged page.
    pub x: i32,
    pub y: i32,
}

impl Default for View {
    fn default() -> View {
        View { percent: 100, x: 0, y: 0 }
    }
}

const FIXED_PAGE: u32 = 100_000;

/// Makes bytes shorter, quickly rather than as short as they can be.
pub fn pack(bytes: &[u8]) -> Vec<u8> {
    // SAFETY: zlib is told how much room there is, which is as much as it asks for.
    unsafe {
        let mut long = compressBound(bytes.len() as c_ulong);
        let mut packed = vec![0; long as usize];
        let done = compress2(packed.as_mut_ptr(), &mut long, bytes.as_ptr(), bytes.len() as c_ulong, 2);
        assert_eq!(done, 0, "there is no memory left");
        packed.truncate(long as usize);
        packed
    }
}

/// Brings them back. None if they are damaged, or not as long as they were.
pub fn unpack(packed: &[u8], long: usize) -> Option<Vec<u8>> {
    // Nothing gets shorter than a thousandth, so a larger number is wrong.
    if long / 1100 > packed.len() {
        return None;
    }
    let mut bytes = vec![0; long];
    let mut room = long as c_ulong;
    // SAFETY: zlib is told how much room there is, and how much it may read.
    let done = unsafe { uncompress(bytes.as_mut_ptr(), &mut room, packed.as_ptr(), packed.len() as c_ulong) };
    (done == 0 && room as usize == long).then_some(bytes)
}

/// A piece of text without spaces, and where it is on its page.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// Empty for a picture.
    pub text: String,
    /// True if no space separates it from the piece before.
    pub joined: bool,
    pub letter: u32,
    pub page: u32,
    /// Left, top, width and height in pixels.
    pub area: [i32; 4],
}

impl Word {
    /// The letter after its last one.
    pub fn end(&self) -> u32 {
        self.letter + (self.text.chars().count() as u32).max(1)
    }
}

/// Words or a picture on a page that lead somewhere.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Left, top, width and height in pixels.
    pub area: [i32; 4],
    /// For [`Book::target`], or an address.
    pub to: String,
    /// It leads out of the book, such as to the internet.
    pub outside: bool,
}

/// A line in the table of contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// 0 for a top-level entry, 1 for one inside it, and so on.
    pub depth: u32,
    pub title: String,
    /// The start of the file the entry points into.
    pub spot: Spot,
    /// The exact place, for [`Book::follow`].
    pub link: String,
}

/// How reflowable books look. Books with fixed pages ignore it.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Text size in pixels.
    pub text: f32,
    pub line_height: f32,
    /// Side margins in pixels.
    pub margin: u32,
    pub justify: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style { text: 42.0, line_height: 1.4, margin: 72, justify: true }
    }
}

impl Style {
    fn css(&self, unhyphenated: bool, width: u32, article: bool) -> String {
        // With few letters on a line, straight right edges tear the words apart.
        let long = width.saturating_sub(2 * self.margin) as f32 >= 19.0 * self.text;
        let align = if self.justify && long && !unhyphenated { "justify" } else { "left" };
        format!(
            "@page {{ margin: {TOP}px {m}px 110px {m}px }} body {{ margin: 0; line-height: {l}; text-align: {align}; hyphens: auto }} \
             a:link {{ color: black; text-decoration: underline }}{more}",
            m = self.margin,
            l = self.line_height,
            more = if article { ARTICLE } else { "" }
        )
    }
}

/// Above the text of a page, in pixels.
const TOP: u32 = 64;

/// Saved articles have no styles of their own, and the engine's are for a
/// screen with colours.
const ARTICLE: &str = " body { font-family: serif } h1, h2, h3, h4, h5, h6, th, td, pre { text-align: left } \
    blockquote { color: black; border-left: none; margin: 1em 0 1em 1.5em; padding: 0 } \
    table { border-collapse: collapse; margin: 1em 0 } tr, th, td { background-color: white } th, td { border: 1px solid gray; padding: 0.25em 0.5em } \
    pre, code { background-color: white; font-weight: bold } \
    pre { padding: 0 0 0 1em; font-size: 0.8em; white-space: pre-wrap; overflow-wrap: break-word }";

/// Indian languages have no hyphenation here, so straight right edges would
/// stretch the spaces between their long words.
fn unhyphenated(language: &str) -> bool {
    const CODES: [&str; 21] = [
        "as", "bn", "gu", "hi", "kn", "kok", "ks", "mai", "ml", "mni", "mr", "ne", "or", "pa", "sa", "sat", "sd", "si",
        "ta", "te", "ur",
    ];
    let code = language.split(['-', '_', ' ']).next().unwrap_or_default().to_lowercase();
    CODES.contains(&code.as_str())
}

/// Markdown cannot say its language, but its letters do.
fn indian(path: &Path) -> bool {
    use std::io::Read;
    let mut start = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(8 << 10).read_to_end(&mut start));
    let text = String::from_utf8_lossy(&start);
    let letters = || text.chars().filter(|letter| !letter.is_ascii());
    let known = |letter: &char| matches!(letter, '\u{600}'..='\u{77f}' | '\u{900}'..='\u{dff}' | '\u{1c50}'..='\u{1c7f}' | '\u{abc0}'..='\u{abff}');
    let indian = letters().filter(known).count();
    read.is_ok() && indian > 50 && indian * 2 > letters().count()
}

/// An open book. Stays on the thread that opened it.
pub struct Book {
    raw: NonNull<RawBook>,
    width: u32,
    height: u32,
    chapters: u32,
    css: CString,
    article: bool,
    /// Written in letters of India, though the file does not say so.
    indian: bool,
    epub: bool,
    /// A single file that is read as if it had chapters.
    parts: bool,
}

impl Book {
    /// Opens a book for a screen of `width` x `height` pixels. `index` is where
    /// [`Book::save_index`] saved page counts; it may not exist yet.
    pub fn open(path: &Path, index: Option<&Path>, width: u32, height: u32, style: &Style) -> Result<Book> {
        Book::open_as(path, index, (width, height), style, false)
    }

    /// As one chapter, however large it is, for tests to compare with.
    #[doc(hidden)]
    pub fn open_whole(path: &Path, width: u32, height: u32, style: &Style) -> Result<Book> {
        Book::open_as(path, None, (width, height), style, true)
    }

    fn open_as(
        path: &Path,
        index: Option<&Path>,
        (width, height): (u32, u32),
        style: &Style,
        whole: bool,
    ) -> Result<Book> {
        const CACHE_BYTES: usize = 16 << 20;
        let kind = path.extension().unwrap_or_default().to_ascii_lowercase();
        let epub = kind == "epub";
        let article = ["md", "html", "htm"].iter().any(|article| kind == *article);
        let indian = article && indian(path);
        let text = if kind == "txt" && !whole { std::fs::read(path).ok() } else { None };
        let folder = c_path(path.parent().unwrap_or(path))?;
        let path = c_path(path)?;
        let index = index.filter(|index| index.exists()).map(c_path).transpose()?;
        // SAFETY: vp_new has no preconditions.
        let raw = NonNull::new(unsafe { vp_new(CACHE_BYTES) }).ok_or_else(|| Error("out of memory".into()))?;
        let mut book =
            Book { raw, width, height, chapters: 0, css: CString::default(), article, indian, epub, parts: false };
        let index = index.as_ref().map_or(std::ptr::null(), |index| index.as_ptr());
        // SAFETY: the book is live and the strings outlive the calls.
        unsafe {
            let raw = raw.as_ptr();
            let (width, height) = (width as f32, height as f32);
            // A large file is read in parts, because the engine would lay it out as a whole.
            let mut parts = text.and_then(|text| parts::split_text(std::str::from_utf8(&text).ok()?));
            if parts.is_none() {
                book.check(vp_open(raw, path.as_ptr(), index, width, height))?;
                parts = if whole { None } else { book.html().and_then(|html| parts::split(html, &kind)) };
            }
            if let Some(parts) = parts {
                let names: Vec<_> = parts.iter().map(|(name, _)| c_path(name.as_ref())).collect::<Result<_>>()?;
                let names: Vec<_> = names.iter().map(|name| name.as_ptr()).collect();
                let data: Vec<_> = parts.iter().map(|(_, text)| text.as_ptr()).collect();
                let sizes: Vec<_> = parts.iter().map(|(_, text)| text.len()).collect();
                let (names, data, sizes, count) = (names.as_ptr(), data.as_ptr(), sizes.as_ptr(), parts.len() as c_int);
                book.check(vp_open_parts(raw, folder.as_ptr(), names, data, sizes, count, index, width, height))?;
                book.parts = true;
            }
        }
        book.restyle(style)?;
        // SAFETY: the book is live.
        unsafe {
            book.chapters = book.check(vp_chapters(raw.as_ptr()))?;
        }
        Ok(book)
    }

    /// Changes the text style. Chapters are laid out again when they are needed;
    /// a new text size alone does not even read them again.
    pub fn restyle(&mut self, style: &Style) -> Result<()> {
        // Only an EPUB says it. Others would be laid out just for the question, without
        // the style, and then once more with it.
        let unhyphenated = self.indian || self.epub && unhyphenated(&self.detail(c"info:Language"));
        let css = style.css(unhyphenated, self.width, self.article);
        let css = CString::new(css).expect("styles have no zero bytes");
        let changed = if css == self.css { std::ptr::null() } else { css.as_ptr() };
        // SAFETY: the book is live and the text outlives the call.
        self.check(unsafe { vp_style(self.raw.as_ptr(), changed, 1, style.text) })?;
        self.css = css;
        Ok(())
    }

    pub fn chapters(&self) -> u32 {
        self.chapters
    }

    /// The title as written in the book, or empty.
    pub fn title(&self) -> String {
        self.detail(c"info:Title")
    }

    /// The author as written in the book, or empty.
    pub fn author(&self) -> String {
        self.detail(c"info:Author")
    }

    /// The HTML that a file without chapters has become.
    fn html(&self) -> Option<&str> {
        let mut size = 0;
        // SAFETY: the book is live, and keeps the text until it is opened in parts,
        // which needs the book for itself.
        let html = unsafe {
            let html = vp_html(self.raw.as_ptr(), &mut size);
            (!html.is_null()).then(|| std::slice::from_raw_parts(html, size))?
        };
        std::str::from_utf8(html).ok().map(|html| html.trim_end_matches('\0'))
    }

    fn detail(&self, key: &CStr) -> String {
        let mut text = [0u8; 512];
        // SAFETY: the book is live, and at most 512 bytes are written, zero included.
        unsafe { vp_detail(self.raw.as_ptr(), key.as_ptr(), text.as_mut_ptr().cast(), text.len() as c_int) };
        let length = text.iter().position(|&byte| byte == 0).unwrap_or(text.len());
        String::from_utf8_lossy(&text[..length]).trim().trim_end_matches('\u{fffd}').to_owned()
    }

    /// The table of contents, empty if the book has none.
    pub fn contents(&mut self) -> Result<Vec<Entry>> {
        extern "C" fn add(
            list: *mut c_void,
            depth: c_int,
            title: *const c_char,
            link: *const c_char,
            chapter: c_int,
            page: c_int,
        ) {
            let (Ok(depth), Ok(chapter), Ok(page)) = (depth.try_into(), chapter.try_into(), page.try_into()) else {
                return;
            };
            // SAFETY: `list` is the vector passed below, and both texts are terminated strings.
            let (list, title, link) =
                unsafe { (&mut *list.cast::<Vec<Entry>>(), CStr::from_ptr(title), CStr::from_ptr(link)) };
            // Direction marks are invisible but break comparing and cutting.
            let title = title.to_string_lossy().replace(['\u{200e}', '\u{200f}', '\u{feff}'], "");
            let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
            let link = link.to_string_lossy().into_owned();
            list.push(Entry { depth, title, spot: Spot { chapter, page }, link });
        }
        let mut list: Vec<Entry> = Vec::new();
        // SAFETY: the book is live, and `add` only runs during this call.
        self.check(unsafe { vp_contents(self.raw.as_ptr(), add, (&raw mut list).cast()) })?;
        Ok(list)
    }

    /// The page a contents entry really points to, laying its chapter out if needed.
    pub fn follow(&mut self, entry: &Entry) -> Result<Spot> {
        if !entry.link.contains('#') || !self.reflowable() {
            return Ok(entry.spot);
        }
        Ok(self.link(&entry.link)?.map_or(entry.spot, |(spot, _)| spot))
    }

    /// The page a link leads to, and how far down on it if that is known.
    fn link(&mut self, to: &str) -> Result<Option<(Spot, f32)>> {
        let to = CString::new(to).map_err(|_| Error("bad link".into()))?;
        let (mut chapter, mut page, mut y) = (0, 0, 0.0);
        // SAFETY: the book is live and the pointers outlive the call.
        self.check(unsafe { vp_link(self.raw.as_ptr(), to.as_ptr(), &mut chapter, &mut page, &mut y) })?;
        let spot = chapter.try_into().ok().zip(page.try_into().ok());
        Ok(spot.map(|(chapter, page)| (Spot { chapter, page }, y)))
    }

    /// Where a link of this book leads, if it is there: the page, and the letter its
    /// line begins with unless that is the first one on the page.
    pub fn target(&mut self, to: &str) -> Result<Option<(Spot, Option<u32>)>> {
        self.view(View::default());
        let Some((spot, y)) = self.link(to)? else { return Ok(None) };
        if y <= 0.0 || spot.page >= self.chapter_pages(spot.chapter)? {
            return Ok(Some((spot, None)));
        }
        let y = y as i32 + if self.reflowable() { TOP as i32 } else { 0 };
        let words = self.words(spot)?;
        let line = words.iter().position(|word| word.area[1] + word.area[3] / 2 > y);
        Ok(Some((spot, line.filter(|&line| line > 0).map(|line| words[line].letter))))
    }

    /// The links on a page.
    pub fn links(&mut self, spot: Spot) -> Result<Vec<Link>> {
        #[rustfmt::skip]
        extern "C" fn add(
            list: *mut c_void, to: *const c_char, outside: c_int, x: c_float, y: c_float, w: c_float, h: c_float,
        ) {
            // SAFETY: `list` is the vector passed below, and the text is a terminated string.
            let (list, to) = unsafe { (&mut *list.cast::<Vec<Link>>(), CStr::from_ptr(to)) };
            // The name a link can itself be found by comes as a link without a size.
            if w < 1.0 || h < 1.0 {
                return;
            }
            let area = [x as i32, y as i32, w.ceil() as i32, h.ceil() as i32];
            list.push(Link { area, to: to.to_string_lossy().into_owned(), outside: outside != 0 });
        }
        let mut list: Vec<Link> = Vec::new();
        let (chapter, page) = (spot.chapter as c_int, spot.page as c_int);
        // SAFETY: the book is live, and `add` only runs during this call.
        self.check(unsafe { vp_links(self.raw.as_ptr(), chapter, page, add, (&raw mut list).cast()) })?;
        // The engine begins with the last one.
        list.sort_by_key(|link| (link.area[1] + link.area[3] / 2, link.area[0]));
        Ok(list)
    }

    /// Looks at a part of every fixed page from now on. The areas of its words
    /// move with it.
    pub fn view(&mut self, view: View) {
        // SAFETY: the book is live.
        unsafe { vp_view(self.raw.as_ptr(), view.percent as f32 / 100.0, view.x as f32, view.y as f32) };
    }

    /// Pixels in each row of a drawn page.
    pub fn width(&self) -> usize {
        self.width as usize
    }

    /// True if the text is laid out to fit the screen, false for fixed pages.
    pub fn reflowable(&self) -> bool {
        // SAFETY: the book is live.
        unsafe { vp_reflowable(self.raw.as_ptr()) != 0 }
    }

    /// The words on a page, in reading order.
    pub fn words(&mut self, spot: Spot) -> Result<Vec<Word>> {
        self.collect_words(spot.chapter, spot.page as c_int)
    }

    /// Every word in a chapter. Books with fixed pages have none here; ask page by page.
    pub fn chapter_words(&mut self, chapter: u32) -> Result<Vec<Word>> {
        if self.reflowable() { self.collect_words(chapter, -1) } else { Ok(Vec::new()) }
    }

    /// The same words without their pages and areas, for looking through a whole book:
    /// nothing has to be laid out for them.
    pub fn chapter_text(&mut self, chapter: u32) -> Result<Vec<Word>> {
        if self.reflowable() { self.collect_words(chapter, -2) } else { Ok(Vec::new()) }
    }

    fn collect_words(&mut self, chapter: u32, page: c_int) -> Result<Vec<Word>> {
        struct List {
            words: Vec<Word>,
            fixed: bool,
        }
        #[rustfmt::skip]
        extern "C" fn add(
            list: *mut c_void, text: *const c_char, joined: c_int, letter: c_int, page: c_int,
            x: c_float, y: c_float, w: c_float, h: c_float,
        ) {
            // SAFETY: `list` is the one passed below, and the text is a terminated string.
            let (list, text) = unsafe { (&mut *list.cast::<List>(), CStr::from_ptr(text)) };
            let page = page.max(0) as u32;
            let letter = letter as u32 + if list.fixed { page * FIXED_PAGE } else { 0 };
            let area = [x as i32, y as i32, w.ceil() as i32, h.ceil() as i32];
            list.words.push(Word { text: text.to_string_lossy().into_owned(), joined: joined != 0, letter, page, area });
        }
        if chapter >= self.chapters {
            return Err(Error(format!("no chapter {chapter}")));
        }
        let mut list = List { words: Vec::new(), fixed: !self.reflowable() };
        // SAFETY: the book is live, and `add` only runs during this call.
        self.check(unsafe { vp_words(self.raw.as_ptr(), chapter as c_int, page, add, (&raw mut list).cast()) })?;
        Ok(list.words)
    }

    /// The page that holds a place at the current text size.
    pub fn find(&mut self, place: Place) -> Result<Spot> {
        let mut chapter = place.chapter.min(self.chapters.saturating_sub(1));
        let page = if self.reflowable() {
            let mut words = self.chapter_words(chapter)?;
            let mut letter = place.letter;
            // Kept when this file was still read as a whole.
            while self.parts && chapter + 1 < self.chapters {
                let end = words.last().map_or(0, Word::end);
                if letter < end {
                    break;
                }
                letter -= end;
                chapter += 1;
                words = self.chapter_words(chapter)?;
            }
            let after = words.partition_point(|word| word.letter <= letter);
            after.checked_sub(1).map_or(0, |last| words[last].page)
        } else {
            place.letter / FIXED_PAGE
        };
        Ok(Spot { chapter, page: page.min(self.chapter_pages(chapter)?.saturating_sub(1)) })
    }

    /// The place where a page starts, given its words.
    pub fn place(&self, spot: Spot, words: &[Word]) -> Place {
        let fixed = if self.reflowable() { 0 } else { spot.page * FIXED_PAGE };
        Place { chapter: spot.chapter, letter: words.first().map_or(fixed, |word| word.letter) }
    }

    /// Pages in one chapter. Lays the chapter out if that has not happened yet.
    pub fn chapter_pages(&mut self, chapter: u32) -> Result<u32> {
        if chapter >= self.chapters {
            return Err(Error(format!("no chapter {chapter}")));
        }
        // SAFETY: the book is live and the chapter exists.
        self.check(unsafe { vp_chapter_pages(self.raw.as_ptr(), chapter as c_int) })
    }

    /// The page after `spot`, skipping empty chapters. None at the end.
    pub fn after(&mut self, spot: Spot) -> Result<Option<Spot>> {
        if spot.page + 1 < self.chapter_pages(spot.chapter)? {
            return Ok(Some(Spot { page: spot.page + 1, ..spot }));
        }
        for chapter in spot.chapter + 1..self.chapters {
            if self.chapter_pages(chapter)? > 0 {
                return Ok(Some(Spot { chapter, page: 0 }));
            }
        }
        Ok(None)
    }

    /// The page before `spot`, skipping empty chapters. None at the start.
    pub fn before(&mut self, spot: Spot) -> Result<Option<Spot>> {
        if spot.page > 0 {
            return Ok(Some(Spot { page: spot.page - 1, ..spot }));
        }
        for chapter in (0..spot.chapter).rev() {
            let pages = self.chapter_pages(chapter)?;
            if pages > 0 {
                return Ok(Some(Spot { chapter, page: pages - 1 }));
            }
        }
        Ok(None)
    }

    /// Draws a page as `width * height` grey bytes, 255 being white.
    pub fn draw(&mut self, spot: Spot) -> Result<Vec<u8>> {
        if spot.page >= self.chapter_pages(spot.chapter)? {
            return Err(Error(format!("no page {} in chapter {}", spot.page, spot.chapter)));
        }
        let mut grey = vec![255u8; self.width as usize * self.height as usize];
        // SAFETY: the page exists and the buffer holds width * height bytes.
        let status =
            unsafe { vp_draw(self.raw.as_ptr(), spot.chapter as c_int, spot.page as c_int, grey.as_mut_ptr()) };
        self.check(status)?;
        Ok(grey)
    }

    /// Saves the page counts found so far for a faster opening next time.
    pub fn save_index(&mut self, path: &Path) -> Result<()> {
        // A book that is just being closed may be saving the same one, and another
        // may be about to read it.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        let new = path.with_extension("new");
        let name = c_path(&new)?;
        // SAFETY: the book is live and the string outlives the call.
        self.check(unsafe { vp_save_index(self.raw.as_ptr(), name.as_ptr()) })?;
        match std::fs::rename(&new, path) {
            // Not every kind of book has page counts to save.
            Err(error) if error.kind() != ErrorKind::NotFound => Err(Error(error.to_string())),
            _ => Ok(()),
        }
    }

    fn check(&self, status: c_int) -> Result<u32> {
        u32::try_from(status).map_err(|_| {
            // SAFETY: the message is a terminated string inside the live book.
            let message = unsafe { CStr::from_ptr(vp_error(self.raw.as_ptr())) };
            Error(message.to_string_lossy().into_owned())
        })
    }
}

impl Drop for Book {
    fn drop(&mut self) {
        // SAFETY: the pointer came from vp_new and is closed once.
        unsafe { vp_close(self.raw.as_ptr()) }
    }
}

fn c_path(path: &Path) -> Result<CString> {
    CString::new(path.as_os_str().as_bytes()).map_err(|_| Error("bad file name".into()))
}
