//! Brings books into the Library from folders and from a pretend internet, and
//! arranges them, through touches only.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::shelf::{Format as Kind, Popup as Unfolded, Sort as Order};
use vid::sources::Source;
use vid::ui::Action::{self, *};
use vid::ui::{HEIGHT, WIDTH};
use vid_hal::touch::Touch;
use vid_sync::Web;

/// Answers like the real sites. Each request is written down.
const CURL: &str = r##"#!/bin/sh
D=$(dirname "$0")
while [ $# -gt 0 ]; do case "$1" in --output) out=$2 ;; --url) url=$2 ;; esac; shift; done
echo "$url" >> "$D/asked"
[ -f "$D/offline" ] && exit 6
entry() { echo "<entry><title>$2</title><content type=\"text\">$3</content><link href=\"/ebooks/$1.opds\"/></entry>"; }
W="Many words that are worth reading on paper make a good article, and this one has just enough of them."
case "$url" in
    *prop=extracts*) echo '{"query":{"pages":[{"title":"Paper","extract":"<p>'"$W"'</p>"}]}}' > "$out" ;;
    *en.wikipedia.org*) echo '{"batchcomplete":true,"query":{"pages":[{"title":"Ink","index":2},{"title":"Paper","index":1,"description":"Thin sheets"}]}}' > "$out" ;;
    https://example.com/Story) echo "<html><head><title>A story</title></head><body><p>$W</p></body></html>" > "$out" ;;
    https://example.com/empty) echo "<html><body>Turn on JavaScript</body></html>" > "$out" ;;
    https://example.com/slow) exec sleep 20 ;;
    *query=nothing*) echo '<feed></feed>' > "$out" ;;
    *query=alice*) { echo '<feed>'; entry 11 "Alice&#39;s Adventures" "Lewis Carroll"; echo '</feed>'; } > "$out" ;;
    *start_index=8*) { echo '<feed>'; for i in 8 9; do entry $i "Book $i" "Someone"; done; echo '</feed>'; } > "$out" ;;
    *search.opds*) { echo '<feed><link rel="next" href="/ebooks/search.opds/?sort_order=downloads&amp;start_index=8"/>'
        for i in 1 2 3 4 5 6 7; do entry $i "Book $i" "Someone"; done; echo '</feed>'; } > "$out" ;;
    *wikisource.org*) echo '{"query":{"categorymembers":[{"title":"కన్యాశుల్కము"},{"title":"గణపతి"}]}}' > "$out" ;;
    */ebooks/3.epub*) printf 404; exit 0 ;;
    */ebooks/5.epub*) exec sleep 20 ;;
    *) sleep 0.2; cp "$D/book.epub" "$out" ;;
esac
printf 200
"##;

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
}

fn setup(folder: &Path) -> Setup {
    Setup {
        books: folder.join("vid/vid-books"),
        articles: folder.join("vid/vid-articles"),
        drive: folder.into(),
        web: Web::new(folder.join(".web/curl"), None, |_| {}),
        hub: folder.join("vid/vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.join("vid/data"),
        cache: folder.join("vid/data/cache"),
        own: vec![folder.join("vid")],
        disk: |_| None,
        battery: 50,
        light: None,
        charging: false,
        sleep: folder.join("vid/vid-sleep"),
        starter: None,
        updater: None,
        receive: None,
        background: || {},
        clock: None,
        awaited: || {},
        commands: false,
    }
}

impl Hand {
    /// A drive with some books in other folders. None without the test books.
    fn new(name: &str) -> Option<Hand> {
        let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks");
        let book = tests.join("war-and-peace.epub");
        if !book.exists() {
            return None;
        }
        let folder = std::env::temp_dir().join(format!("vid-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for part in ["vid/vid-books", ".web", "documents/old", "documents/a.sdr", "system"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        std::fs::copy(&book, folder.join(".web/book.epub")).unwrap();
        std::fs::copy(&book, folder.join("documents/Tolstoy.epub")).unwrap();
        for (file, text) in [
            ("documents/Zebra notes.md", "# Zebras\n\nThey have stripes."),
            ("documents/old/plain.txt", "Just some words."),
            ("documents/old/page.html", "<html><head><title>A page</title></head><body><p>Hello</p></body></html>"),
            // None of these is offered.
            ("documents/amazon.kfx", "x"),
            ("documents/a.sdr/inside.txt", "x"),
            ("documents/.hidden.txt", "x"),
            ("system/licence.txt", "x"),
            ("vid/own.txt", "x"),
            // Left over from the last time.
            ("vid/vid-books/half.epub.part", "x"),
        ] {
            std::fs::write(folder.join(file), text).unwrap();
        }
        std::fs::write(folder.join(".web/curl"), CURL).unwrap();
        std::fs::set_permissions(folder.join(".web/curl"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let now = Instant::now();
        Some(Hand { app: App::new(setup(&folder), now).unwrap(), now, folder })
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    #[track_caller]
    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on {}", self.app.doing())).0;
        let (mut x, mut y) = (area.x + area.w / 2, area.y + area.h / 2);
        let started = Instant::now();
        if area.w == 0 {
            // Lists turn with a finger and have nothing to tap for that.
            let back = matches!(action, PageBack);
            self.app.touch(Touch::Down { x: 536, y: 700 }, self.now);
            (x, y) = (if back { 800 } else { 270 }, 700);
        } else {
            self.app.touch(Touch::Down { x, y }, self.now);
        }
        self.app.touch(Touch::Up { x, y }, self.now);
        assert!(started.elapsed() < Duration::from_millis(400), "{action:?} took {:?}", started.elapsed());
        self.app.tick(self.now);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Hand) -> bool) {
        for _ in 0..400 {
            if done(self) {
                return;
            }
            self.wait(20);
        }
        panic!("waited too long for {what}");
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
    }

    /// Saves what is on the screen, to be looked at.
    fn picture(&self, name: &str) {
        if let Some(folder) = std::env::var_os("VID_PICTURES") {
            let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
            file.extend_from_slice(&self.app.picture().seen());
            std::fs::write(Path::new(&folder).join(format!("library-{name}.pgm")), file).unwrap();
        }
    }

    fn has(&self, book: &str) -> bool {
        self.folder.join("vid/vid-books").join(book).exists()
    }

    fn files(&self) -> usize {
        std::fs::read_dir(self.folder.join("vid/vid-books")).unwrap().count()
    }

    fn asked(&self) -> String {
        std::fs::read_to_string(self.folder.join(".web/asked")).unwrap_or_default()
    }

    /// The books on the screen, by their places on the shelf.
    fn shown(&self) -> Vec<usize> {
        let places = self.app.areas().iter();
        places.filter_map(|(_, action)| if let Open(i) = action { Some(*i) } else { None }).collect()
    }

    fn write(&mut self, text: &str) {
        text.chars().for_each(|key| self.tap(Key(key)));
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn books_come_from_folders_and_can_be_arranged() {
    let Some(mut hand) = Hand::new("folders") else { return };
    assert_eq!(hand.files(), 0, "what was left over is gone");
    hand.tap(Library);
    hand.picture("empty");
    hand.tap(Import);
    hand.picture("sources");
    hand.tap(Folders);
    hand.until("the folders", |hand| hand.sees(Folder(1)));
    assert!(!hand.sees(Folder(2)), "only folders with books of the reader");
    hand.picture("folders");
    hand.tap(Folder(0));
    hand.tap(File(0));
    hand.until("the copy", |hand| hand.has("Tolstoy.epub"));
    hand.wait(400);
    hand.picture("folder");
    assert!(hand.folder.join("documents/Tolstoy.epub").exists(), "the first one stays where it was");
    // Again: now it opens.
    hand.tap(File(0));
    assert_eq!(hand.app.doing(), "page");
    hand.tap(Menu);
    hand.tap(Home);

    hand.tap(Library);
    hand.tap(Popup(Unfolded::Sort));
    assert!(!hand.sees(Popup(Unfolded::Format)), "one format is no choice");
    hand.tap(Popup(Unfolded::Away));
    hand.tap(Import);
    hand.tap(Folders);
    hand.tap(Folder(1));
    hand.tap(AllFiles);
    hand.until("both", |hand| hand.has("page.html") && hand.has("plain.txt"));
    hand.wait(200);
    assert!(!hand.sees(AllFiles));
    hand.tap(Folders);
    hand.tap(Folder(0));
    hand.tap(File(1));
    hand.until("the notes", |hand| hand.has("Zebra notes.md"));
    hand.wait(600);

    // Tolstoy was read, so it is first; the last to come follows.
    hand.tap(Library);
    assert_eq!(hand.shown(), [0, 1, 2, 3]);
    hand.picture("covers");
    hand.tap(Popup(Unfolded::Sort));
    hand.picture("sort");
    assert!(hand.shown().is_empty(), "no book opens by mistake");
    hand.tap(Sort(Order::Added));
    hand.tap(Popup(Unfolded::Format));
    hand.picture("filter");
    hand.tap(Popup(Unfolded::Folded));
    hand.picture("folded");
    hand.tap(Popup(Unfolded::Stage));
    hand.picture("stages");
    hand.tap(Popup(Unfolded::Away));
    assert_eq!(hand.shown(), [1, 2, 3, 0], "newest first");
    hand.tap(Grid(false));
    assert_eq!(hand.shown(), [1, 2, 3, 0]);
    hand.picture("lines");
    hand.tap(Popup(Unfolded::Sort));
    hand.tap(Sort(Order::Title));
    hand.tap(Popup(Unfolded::Away));
    // "A page", "plain", "War and Peace", "Zebra notes"
    assert_eq!(hand.shown()[2..], [0, 1]);
    hand.picture("a-to-z");
    hand.tap(Popup(Unfolded::Sort));
    hand.tap(Popup(Unfolded::Format));
    hand.tap(Format(Some(Kind::Md)));
    hand.picture("filtered");
    hand.tap(Popup(Unfolded::Away));
    assert_eq!(hand.shown(), [1]);
    hand.picture("only-md");
    hand.tap(Open(1));
    assert_eq!(hand.app.doing(), "page", "Markdown opens like any book");
    hand.tap(Menu);
    hand.tap(Home);
    let picture = |hand: &mut Hand| {
        hand.tap(Library);
        hand.app.picture().pixels.clone()
    };
    hand.tap(Library);
    hand.tap(Popup(Unfolded::Sort));
    hand.tap(Popup(Unfolded::Format));
    hand.tap(Format(None));
    let before = picture(&mut hand);
    hand.app = App::new(setup(&hand.folder), hand.now).unwrap();
    assert!(picture(&mut hand) == before, "the arrangement is remembered");
}

#[test]
fn books_come_from_free_libraries() {
    let Some(mut hand) = Hand::new("web") else { return };
    hand.tap(Library);
    hand.tap(Import);
    assert!(hand.asked().is_empty(), "nothing is asked before it is wanted");
    hand.tap(Shop(Source::Gutenberg));
    hand.picture("asking");
    hand.until("the list", |hand| hand.sees(Offer(0)));
    hand.picture("shop");

    // The list goes on.
    hand.tap(NextPage);
    hand.until("the rest", |hand| hand.sees(Offer(8)));
    assert!(!hand.sees(NextPage));
    hand.tap(PageBack);

    // One after the other, while the reader goes on.
    hand.tap(Offer(0));
    hand.tap(Offer(1));
    hand.picture("coming");
    hand.tap(Offer(0));
    hand.until("both books", |hand| hand.has("Book 1 - Someone.epub") && hand.has("Book 2 - Someone.epub"));
    hand.wait(400);
    assert_eq!(hand.asked().matches("/1.epub").count(), 1, "a second tap does not fetch it again");
    hand.tap(Offer(0));
    assert_eq!(hand.app.doing(), "page");
    hand.tap(Menu);
    hand.tap(Home);

    // One that is gone, and a search.
    hand.tap(Library);
    hand.tap(Import);
    hand.tap(Shop(Source::Gutenberg));
    assert!(hand.sees(Offer(2)), "the list is still there");
    hand.tap(Offer(2));
    hand.until("the message", |hand| hand.sees(Close));
    hand.picture("gone");
    hand.tap(Close);
    assert_eq!(hand.files(), 2);
    hand.tap(Search);
    hand.write("alice");
    hand.picture("typing");
    hand.tap(Done);
    hand.until("what was found", |hand| hand.sees(Offer(0)));
    assert!(!hand.sees(Offer(1)));
    hand.picture("found");
    hand.tap(Clear);
    hand.tap(Clear);
    hand.until("the list from before", |hand| hand.sees(Offer(4)));
    hand.tap(Search);
    hand.write("nothing");
    hand.tap(Done);
    hand.wait(300);
    hand.picture("nothing");
    assert!(!hand.sees(Offer(0)) && !hand.sees(NextPage));

    // Telugu is found in English letters.
    hand.tap(Import);
    hand.tap(Shop(Source::Wikisource));
    hand.until("the Telugu list", |hand| hand.sees(Offer(1)));
    hand.tap(Search);
    hand.write("ganap");
    assert!(hand.sees(Offer(1)) && !hand.sees(Offer(0)));
    hand.picture("telugu");
}

#[test]
fn articles_come_from_the_internet_and_from_folders() {
    let Some(mut hand) = Hand::new("articles") else { return };
    let kept = |hand: &Hand, file: &str| hand.folder.join("vid/vid-articles").join(file).exists();
    hand.tap(Library);
    hand.tap(Articles);
    hand.picture("no-articles");
    hand.tap(ImportArticles);
    hand.picture("article-sources");

    // Files of the reader, but no books among them.
    hand.tap(Folders);
    hand.until("the folders", |hand| hand.sees(Folder(1)));
    hand.tap(Folder(1));
    assert!(hand.sees(File(0)) && !hand.sees(File(1)), "plain text is no article");
    hand.picture("article-folder");
    hand.tap(File(0));
    hand.until("the copy", |hand| kept(hand, "page.html"));
    hand.wait(200);
    hand.tap(File(0));
    assert_eq!(hand.app.doing(), "page");
    hand.tap(Menu);
    hand.tap(Articles);
    assert!(hand.sees(Article(0)) && !hand.sees(Article(1)));

    // Wikipedia: got, and then opened.
    hand.tap(ImportArticles);
    hand.tap(Shop(Source::Wikipedia));
    hand.until("the list", |hand| hand.sees(Offer(1)));
    hand.picture("wikipedia");
    hand.tap(Offer(0));
    hand.until("the article", |hand| kept(hand, "Paper - Wikipedia.md"));
    hand.wait(200);
    hand.tap(Offer(0));
    assert_eq!(hand.app.doing(), "page");
    hand.wait(100);
    hand.picture("wikipedia-page");
    hand.tap(Menu);
    hand.tap(Articles);

    // A page by its address, with what can go wrong.
    hand.tap(ImportArticles);
    hand.tap(TypePage);
    hand.write("word");
    hand.tap(GetPage);
    assert!(hand.sees(GetPage), "that is no address");
    hand.picture("odd-address");
    for _ in 0..4 {
        hand.tap(Erase);
    }
    hand.write("example.com/empty");
    hand.tap(GetPage);
    hand.until("the message", |hand| hand.sees(Close));
    hand.tap(Close);
    for _ in 0..5 {
        hand.tap(Erase);
    }
    hand.tap(Shift);
    hand.picture("address-capitals");
    hand.tap(Key('S'));
    hand.tap(Shift);
    hand.write("tory");
    hand.picture("address");
    hand.tap(GetPage);
    hand.picture("fetching-page");
    hand.until("the page", |hand| hand.app.doing() == "page");
    assert!(kept(&hand, "A story - example.com.md"));
    hand.tap(Menu);
    hand.tap(Articles);
    assert!(hand.sees(Article(2)) && !hand.sees(Article(3)));
    hand.wait(300);
    hand.picture("articles");

    // Whoever goes away is not interrupted, and sleep ends a slow one.
    hand.tap(ImportArticles);
    hand.tap(TypePage);
    hand.write("example.com/slow");
    hand.tap(GetPage);
    hand.wait(100);
    hand.app.sleep();
    hand.app.wake();
    hand.wait(100);
    assert!(hand.sees(GetPage) && !hand.sees(Close), "it can be asked for again");

    // Books are looked for again, and articles are not among them.
    hand.tap(ImportArticles);
    hand.tap(Library);
    hand.tap(Books);
    hand.tap(Import);
    hand.tap(Folders);
    hand.until("the folders", |hand| hand.sees(Folder(1)));
    hand.tap(Folder(1));
    assert!(hand.sees(File(1)));
    assert_eq!(hand.files(), 0);

    // All of it is still there after a restart.
    hand.app = App::new(setup(&hand.folder), hand.now).unwrap();
    hand.tap(Library);
    hand.tap(Articles);
    assert!(hand.sees(Article(2)) && !hand.sees(Article(3)));
}

#[test]
fn no_wifi_and_a_taken_drive_do_no_harm() {
    let Some(mut hand) = Hand::new("away") else { return };
    std::fs::write(hand.folder.join(".web/offline"), "").unwrap();
    hand.tap(Library);
    hand.tap(Import);
    hand.tap(Shop(Source::Gutenberg));
    hand.until("the trouble", |hand| hand.sees(Shop(Source::Gutenberg)));
    hand.picture("no-wifi");
    std::fs::remove_file(hand.folder.join(".web/offline")).unwrap();
    hand.tap(Shop(Source::Gutenberg));
    hand.until("the list", |hand| hand.sees(Offer(4)));

    // This one is slow. Sleep ends it at once and leaves nothing behind.
    hand.tap(Offer(4));
    hand.wait(300);
    let started = Instant::now();
    hand.app.sleep();
    assert!(started.elapsed() < Duration::from_secs(1));
    hand.app.wake();
    hand.wait(200);
    assert_eq!(hand.files(), 0);
    assert!(!hand.sees(Close), "that is no trouble worth a word");

    // The same for a large file from a folder, which is still there after.
    let large = hand.folder.join("documents/old/large.txt");
    std::fs::File::create(&large).unwrap().set_len(2_000_000_000).unwrap();
    hand.tap(Import);
    hand.tap(Folders);
    hand.until("the folders", |hand| hand.sees(Folder(1)));
    hand.tap(Folder(1));
    hand.tap(File(0));
    let started = Instant::now();
    hand.app.sleep();
    assert!(started.elapsed() < Duration::from_secs(1));
    hand.app.wake();
    hand.wait(100);
    assert!(hand.files() == 0 && large.exists() && !hand.sees(Close));
    std::fs::remove_file(large).unwrap();
    hand.tap(Folders);
    hand.tap(Import);
    hand.tap(Shop(Source::Gutenberg));

    // Without Wi-Fi it is said once, not for each book.
    std::fs::write(hand.folder.join(".web/offline"), "").unwrap();
    for offer in [0, 1, 2] {
        hand.tap(Offer(offer));
    }
    hand.until("the message", |hand| hand.sees(Close));
    hand.tap(Close);
    hand.wait(400);
    assert!(!hand.sees(Close));
}

impl Hand {
    /// A finger from one place by so much, seen in steps of 30. How often the picture
    /// changed, and whether it had before the finger left.
    fn swipe(&mut self, (x, y): (i32, i32), (across, down): (i32, i32)) -> (usize, bool) {
        self.app.touch(Touch::Down { x, y }, self.now);
        let steps = across.abs().max(down.abs()) / 30;
        let mut changes = 0;
        for step in 1..=steps {
            self.now += Duration::from_millis(8);
            let to = Touch::Move { x: x + across * step / steps, y: y + down * step / steps };
            changes += usize::from(self.app.touch(to, self.now));
        }
        let early = changes > 0;
        let left = Touch::Up { x: x + across, y: y + down };
        (changes + usize::from(self.app.touch(left, self.now)), early)
    }
}

/// Every list of the Library goes on with a finger, and never opens what is under it.
#[test]
fn lists_turn_with_a_finger() {
    let Some(mut hand) = Hand::new("swipe") else { return };
    let books = hand.folder.join("vid/vid-books");
    std::fs::remove_file(books.join("half.epub.part")).ok();
    for i in 0..45 {
        std::fs::write(books.join(format!("Book {i:02}.md")), format!("# Book {i:02}\n\nSome words.")).unwrap();
        std::fs::write(hand.folder.join(format!("documents/Paper {i:02}.md")), "# Paper\n\nWords.").unwrap();
    }
    hand.app = App::new(setup(&hand.folder), hand.now).unwrap();
    hand.wait(1500);
    hand.tap(Library);
    let middle = (536, 800);
    for grid in [true, false] {
        hand.tap(Grid(grid));
        let first = hand.app.picture().pixels.clone();
        let mut seen = hand.shown();
        let page = seen.len();
        assert!(page >= 5 && hand.sees(NextPage) && !hand.sees(PageBack));
        // Before the first page there is nothing, and no book opens.
        assert_eq!(hand.swipe(middle, (0, 400)), (0, false));
        assert_eq!(hand.app.doing(), "library");
        // One page for each time, before the finger has left, however far it goes.
        let mut far = [-90, -600, -300].into_iter().cycle();
        while hand.sees(NextPage) {
            assert_eq!(hand.swipe(middle, (0, far.next().unwrap())), (1, true));
            seen.extend(hand.shown());
        }
        assert_eq!(hand.swipe(middle, (0, -400)), (0, false));
        seen.sort_unstable();
        assert_eq!(seen, (0..45).collect::<Vec<_>>(), "each book once");
        hand.picture(if grid { "last-grid" } else { "last-list" });
        // Down is back, and so is to the right.
        assert_eq!(hand.swipe(middle, (0, 300)), (1, true));
        while hand.sees(PageBack) {
            assert_eq!(hand.swipe(middle, (300, 40)), (1, true));
        }
        assert!(hand.app.picture().pixels == first);
        // So quick that it was only seen to land and to leave.
        hand.app.touch(Touch::Down { x: 536, y: 900 }, hand.now);
        assert!(hand.app.touch(Touch::Up { x: 536, y: 500 }, hand.now) && hand.sees(PageBack));
        assert_eq!(hand.swipe((536, 300), (0, 500)), (1, true));
        // From the top edge comes the panel, and the list stays.
        assert!(hand.swipe((536, 20), (0, 400)).0 == 1 && hand.sees(Panel(false)));
        assert_eq!(hand.swipe((536, 700), (0, -400)).0, 1);
        assert!(hand.app.picture().pixels == first);
        // Behind the popup it stays too.
        hand.tap(Popup(Unfolded::Sort));
        assert_eq!(hand.swipe((536, 1100), (0, -400)), (0, false));
        hand.tap(Popup(Unfolded::Away));
        assert!(hand.app.picture().pixels == first);
        // A finger that trembles still opens a book.
        let (x, y) = {
            let area = hand.app.areas().iter().rev().find(|area| area.1 == Open(0)).unwrap().0;
            (area.x + area.w / 2, area.y + area.h / 2)
        };
        hand.swipe((x, y), (0, 30));
        assert_eq!(hand.app.doing(), "page");
        hand.tap(Menu);
        hand.tap(Home);
        hand.tap(Library);
    }
    // The other lists.
    hand.tap(Import);
    hand.tap(Folders);
    hand.until("the folders", |hand| hand.sees(Folder(0)));
    hand.tap(Folder(0));
    assert!(hand.sees(NextPage) && hand.files() == 45);
    assert_eq!(hand.swipe(middle, (0, -300)), (1, true));
    assert!(hand.sees(PageBack) && hand.files() == 45);
    assert_eq!(hand.swipe(middle, (0, 300)), (1, true));
    // While something is typed, the keys are keys.
    hand.tap(Library);
    hand.tap(Search);
    let key = hand.app.areas().iter().find(|area| area.1 == Key('g')).unwrap().0;
    assert!(!hand.swipe((key.x + 20, key.y + 40), (0, -300)).1);
    let _ = hand.swipe((536, 560), (0, -200));
    assert_eq!(hand.app.doing(), "results");
}
