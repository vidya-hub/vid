//! Searching everything, deleting, the Terminal, and the taps that open the menu of a
//! book, all through touches. The books are copies, because some are deleted.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::ui::Action::{self, *};
use vid_hal::touch::Touch;

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
}

const STORY: &str = "The lamp was lit. A zebra walked past the window, and nobody but the gardener saw it. ";

impl Hand {
    fn new(name: &str) -> Hand {
        Hand::with(name, |_| {})
    }

    fn with(name: &str, more: impl FnOnce(&Path)) -> Hand {
        let folder = std::env::temp_dir().join(format!("vid-everywhere-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for inside in ["books/deep", "vid-articles", "drive", "cache"] {
            std::fs::create_dir_all(folder.join(inside)).unwrap();
        }
        let write = |file: &str, text: String| std::fs::write(folder.join(file), text).unwrap();
        write("books/Garden.txt", format!("CHAPTER I\n\n{}", (STORY.to_owned() + "\n\n").repeat(90)));
        write("books/deep/Other.txt", "Nothing of the kind is in here.\n\n".repeat(200));
        write("vid-articles/zebras.md", "# On zebras\n\nThey have stripes.\n".into());
        write("vid-articles/news.md", format!("# News\n\nQuiet today.\n\n{STORY}\n"));
        let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks");
        for book in ["war-and-peace.epub", "alice-scan.pdf", "kanyasulkam-telugu.epub"] {
            if real.join(book).exists() {
                std::fs::copy(real.join(book), folder.join("books").join(book)).unwrap();
            }
        }
        more(&folder);
        let now = Instant::now();
        let mut hand = Hand { app: App::new(setup(&folder, name == "terminal"), now).unwrap(), now, folder };
        hand.wait(1500);
        hand
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Hand) -> bool) {
        let begun = Instant::now();
        while !done(self) {
            assert!(begun.elapsed() < Duration::from_secs(30), "never came: {what}");
            self.wait(20);
        }
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    fn all(&self, wanted: impl Fn(&Action) -> bool) -> Vec<Action> {
        self.app.areas().iter().map(|area| area.1).filter(wanted).collect()
    }

    fn middle(&self, action: Action) -> (i32, i32) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on the screen")).0;
        (area.x + area.w / 2, area.y + area.h / 2)
    }

    fn at(&mut self, (x, y): (i32, i32)) {
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        self.wait(40);
    }

    fn tap(&mut self, action: Action) {
        self.at(self.middle(action));
    }

    fn hold(&mut self, action: Action) {
        let (x, y) = self.middle(action);
        self.app.touch(Touch::Down { x, y }, self.now);
        self.wait(700);
        self.app.touch(Touch::Up { x, y }, self.now);
        self.wait(40);
    }

    fn write(&mut self, text: &str) {
        text.chars().for_each(|key| self.tap(Key(key)));
    }

    /// Types without ever tapping "Search".
    fn search(&mut self, text: &str, inside: bool) {
        self.tap(Library);
        self.tap(Books);
        self.tap(Search);
        self.tap(Inside(inside));
        self.write(text);
        assert_eq!(self.app.doing(), "results");
    }

    fn results(&self) -> usize {
        self.all(|action| matches!(action, Result(_))).len()
    }

    /// Until nothing new comes, on the page without the keyboard.
    fn settle(&mut self) {
        self.wait(500);
        if self.sees(Done) {
            self.tap(Done);
        }
        let mut before = None;
        while before.as_ref() != Some(&self.app.picture().pixels) {
            before = Some(self.app.picture().pixels.clone());
            self.wait(1200);
        }
    }

    /// Letters typed quickly, one every `ms`.
    fn hurry(&mut self, text: &str, ms: u64) {
        for key in text.chars() {
            let (x, y) = self.middle(Key(key));
            self.app.touch(Touch::Down { x, y }, self.now);
            self.app.touch(Touch::Up { x, y }, self.now);
            self.wait(ms);
        }
    }

    fn keep(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let file = [b"P5 1072 1448 255\n".to_vec(), self.app.picture().pixels.clone()].concat();
            std::fs::write(Path::new(&folder).join(format!("all-{name}.pgm")), file).unwrap();
        }
    }

    fn has(&self, file: &str) -> bool {
        self.folder.join(file).exists()
    }

    fn kept(&self, id: &str) -> usize {
        let files = std::fs::read_dir(self.folder.join("cache")).unwrap();
        files.filter(|file| file.as_ref().unwrap().file_name().to_string_lossy().starts_with(id)).count()
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn setup(folder: &Path, commands: bool) -> Setup {
    Setup {
        books: folder.join("books"),
        articles: folder.join("vid-articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.into(),
        cache: folder.join("cache"),
        own: vec![folder.into()],
        disk: |_| Some((2_600_000_000, 3_250_000_000)),
        battery: 50,
        light: None,
        charging: false,
        sleep: folder.join("vid-sleep"),
        starter: None,
        updater: None,
        receive: None,
        background: || {},
        clock: None,
        awaited: || {},
        commands,
    }
}

#[test]
fn a_word_is_found_in_books_articles_and_notes() {
    let mut hand = Hand::new("found");
    hand.search("zebra", true);
    hand.until("something", |hand| hand.sees(Result(0)));
    hand.keep("typing");
    hand.settle();
    hand.keep("results");
    // The book with two of its 90 places, and the two articles with one each.
    assert_eq!(hand.results(), 7);
    hand.tap(Result(1));
    hand.until("the page", |hand| hand.app.doing() == "page");
    hand.wait(100);
    hand.keep("result-open");
    // The way back is on the page, and in its menu.
    hand.tap(LinkBack);
    assert_eq!((hand.app.doing(), hand.results()), ("results", 7));
    hand.tap(Result(4));
    hand.until("the page", |hand| hand.app.doing() == "page");
    hand.at((536, 724));
    assert_eq!(hand.app.doing(), "controls");
    hand.tap(Results);
    assert_eq!(hand.app.doing(), "results");

    // Reading on for a few pages of the book ends the search.
    hand.tap(Result(2));
    hand.until("the page", |hand| hand.app.doing() == "page");
    for _ in 0..4 {
        hand.at((1010, 1100));
    }
    assert!(!hand.sees(LinkBack));
    hand.at((536, 1420));
    assert!(hand.app.doing() == "controls" && hand.sees(Home) && !hand.sees(Results));
    hand.tap(Home);

    // So does going elsewhere: a book opened there has nothing to go back to.
    hand.search("zebra", true);
    hand.settle();
    hand.tap(Library);
    hand.tap(Open(0));
    hand.until("the page", |hand| hand.app.doing() == "page");
    assert!(!hand.sees(LinkBack));
    hand.at((536, 724));
    hand.tap(Home);

    // Nothing at all, and back to typing with the same words.
    hand.search("qqqq", true);
    hand.settle();
    hand.keep("results-none");
    assert_eq!(hand.results(), 0);
    hand.tap(Search);
    assert!(hand.sees(Key('q')) && hand.app.doing() == "results");
    hand.tap(Leave);
    assert!(hand.sees(Open(0)) && !hand.sees(Leave) && hand.app.doing() == "library");
}

#[test]
fn it_searches_while_the_reader_types() {
    let mut hand = Hand::new("typing");
    let books = |hand: &Hand| hand.all(|action| matches!(action, Open(_) | Article(_))).len();
    hand.search("", false);
    hand.keep("names-empty");
    assert_eq!(books(&hand), 0);
    // Nothing is looked for between two quick letters, but it says that it will be.
    let empty = hand.app.picture().pixels.clone();
    hand.hurry("gar", 120);
    assert!(books(&hand) == 0 && hand.app.picture().pixels != empty);
    hand.keep("names-pause");
    // After a pause the book is there, without a tap on "Search".
    hand.wait(420);
    assert_eq!(books(&hand), 1);
    hand.keep("names");
    // The names of articles are found as well. The old ones stay until the new ones come.
    hand.hurry("d", 60);
    assert_eq!(books(&hand), 1);
    for _ in 0..4 {
        hand.tap(Erase);
    }
    hand.hurry("news", 60);
    hand.wait(450);
    assert!(hand.sees(Article(0)) || hand.sees(Article(1)));
    hand.keep("names-both");

    // The button in the corner puts the keyboard away, and the box brings it back.
    hand.at((100, 1390));
    assert!(!hand.sees(Key('n')) && hand.sees(Home) && books(&hand) > 0);
    hand.keep("names-away");
    hand.tap(Search);
    assert!(hand.sees(Key('n')) && !hand.sees(Home) && books(&hand) > 0);

    // The other half of the switch looks inside, at once, and is kept.
    hand.tap(Clear);
    hand.hurry("gardener", 30);
    hand.wait(420);
    assert_eq!((books(&hand), hand.results()), (0, 0));
    hand.keep("names-none");
    hand.tap(Inside(true));
    hand.until("the places", |hand| hand.results() > 0);
    hand.tap(Leave);
    hand.tap(Search);
    hand.hurry("zebra", 30);
    hand.until("the places", |hand| hand.results() > 0);

    // Letters that come while it looks: only the last search is shown.
    for typed in ["th", "e", " lamp"] {
        hand.hurry(typed, 20);
        hand.wait(410);
    }
    hand.tap(Clear);
    assert!(hand.results() == 0 && hand.sees(Key('a')));
    hand.hurry("nobody but", 20);
    hand.settle();
    assert_eq!(hand.results(), 5, "one book and one article");
    // A second tap on the cross leaves.
    hand.tap(Clear);
    hand.tap(Clear);
    assert_eq!(hand.app.doing(), "library");
}

#[test]
fn a_book_can_be_opened_by_its_name() {
    let mut hand = Hand::new("named");
    hand.search("garden", false);
    hand.wait(420);
    let garden = hand.all(|action| matches!(action, Open(_)))[0];
    hand.tap(garden);
    hand.until("the page", |hand| hand.app.doing() == "page");
    hand.wait(100);
    // Nothing is over the page: it was opened to be read.
    assert!(!hand.sees(LinkBack));
    hand.at((536, 724));
    assert!(!hand.sees(Results));
    hand.tap(Home);
    hand.search("garden", false);
    hand.settle();
    // It can be deleted from here as well.
    let garden = hand.all(|action| matches!(action, Open(_)))[0];
    hand.hold(garden);
    hand.tap(Delete);
    assert!(!hand.has("books/Garden.txt") && hand.app.doing() == "results");
    assert!(hand.all(|action| matches!(action, Open(_))).is_empty());
}

#[test]
fn words_are_kept_for_the_next_time() {
    let mut hand = Hand::new("kept");
    let kept = |hand: &Hand| {
        let files = std::fs::read_dir(hand.folder.join("cache")).unwrap();
        files.filter(|file| file.as_ref().unwrap().path().extension().is_some_and(|end| end == "words")).count()
    };
    assert_eq!(kept(&hand), 0);
    // They are read as soon as the search is opened.
    hand.search("", true);
    let all = ["books", "books/deep", "vid-articles"].map(|folder| {
        let files = std::fs::read_dir(hand.folder.join(folder)).unwrap();
        files.filter(|file| file.as_ref().unwrap().path().is_file()).count()
    });
    let all = all.iter().sum::<usize>();
    hand.until("the words", |hand| kept(hand) == all);
    // From then on the pause is all there is to wait for.
    let begun = Instant::now();
    hand.hurry("zebra", 10);
    hand.until("the places", |hand| hand.results() > 0);
    assert!(begun.elapsed() < Duration::from_millis(1200), "it took {:?}", begun.elapsed());

    // A changed file is read again.
    hand.tap(Leave);
    std::fs::write(hand.folder.join("vid-articles/news.md"), "# News\n\nAn okapi was born today, they say.\n").unwrap();
    hand.tap(Search);
    hand.hurry("okapi", 10);
    hand.settle();
    assert_eq!(hand.results(), 2);
}

#[test]
fn more_places_are_found_in_the_book_itself() {
    let mut hand = Hand::new("more");
    hand.search("gardener", true);
    hand.settle();
    let results = hand.results();
    // In two books: the name with how many there are, and two places. Then in an article.
    assert_eq!(results, 8);
    let garden = if hand.folder.join("books/war-and-peace.epub").exists() { 3 } else { 0 };
    hand.tap(Result(garden));
    hand.until("the search in the book", |hand| hand.app.doing() == "find" && hand.sees(Line(4)));
    hand.keep("results-more");
    // Sleep lets go of every file, and the search goes on afterwards.
    hand.tap(Page);
    hand.tap(LinkBack);
    hand.app.sleep();
    hand.app.wake();
    hand.settle();
    assert_eq!(hand.results(), results);
}

#[test]
fn a_book_is_deleted_only_after_a_yes() {
    let mut hand = Hand::new("delete");
    hand.tap(Library);
    hand.tap(Books);
    let books = |hand: &Hand| hand.all(|action| matches!(action, Open(_))).len();
    // Find the one in the folder by its name.
    hand.tap(Search);
    hand.write("garden");
    hand.wait(420);
    let garden = hand.all(|action| matches!(action, Open(_)))[0];
    hand.tap(garden);
    hand.until("the page", |hand| hand.app.doing() == "page");
    // Highlight a word, so that there is a note to keep.
    let at = (536, 500);
    hand.app.touch(Touch::Down { x: at.0, y: at.1 }, hand.now);
    hand.wait(700);
    hand.app.touch(Touch::Up { x: at.0, y: at.1 }, hand.now);
    hand.wait(60);
    if hand.sees(Keep) {
        hand.tap(Keep);
    }
    hand.at((536, 724));
    hand.tap(Home);
    hand.tap(Library);
    let before = books(&hand);
    hand.hold(Open(0));
    assert!(hand.sees(Delete), "nothing was asked");
    hand.keep("delete");
    hand.tap(Close);
    assert!(hand.has("books/Garden.txt") && books(&hand) == before && hand.app.doing() == "library");
    hand.hold(Open(0));
    hand.tap(Delete);
    assert!(!hand.has("books/Garden.txt") && books(&hand) == before - 1);
    assert_eq!(hand.app.doing(), "library");
    assert!(hand.has("books/deep/Other.txt"));

    // The note stays, and says that the book is gone.
    hand.tap(Notes);
    let note = hand.all(|action| matches!(action, Note(_)));
    assert_eq!(note.len(), 1);
    hand.tap(note[0]);
    assert!(hand.sees(Close));
    hand.keep("delete-note");
    hand.tap(Close);
    // A search finds the note, before anything in a book that is there.
    hand.search("and", true);
    hand.settle();
    hand.keep("note-found");
    hand.tap(Result(1));
    assert!(hand.sees(Close));
    hand.tap(Close);
    hand.tap(Library);

    // An article as well, and nothing comes back after a restart.
    hand.tap(Articles);
    let articles = |hand: &Hand| hand.all(|action| matches!(action, Article(_))).len();
    assert_eq!(articles(&hand), 2);
    hand.hold(Article(0));
    hand.tap(Delete);
    assert_eq!(articles(&hand), 1);
    assert!(hand.has("vid-articles/news.md") != hand.has("vid-articles/zebras.md"));
    let next = App::new(setup(&hand.folder, false), hand.now).unwrap();
    hand.app = next;
    hand.wait(500);
    hand.tap(Library);
    assert_eq!(articles(&hand), 1);
    hand.tap(Books);
    assert_eq!(books(&hand), before - 1);
}

#[test]
fn storage_makes_room() {
    let mut hand = Hand::new("storage");
    // Something from a book that is long gone, and page counts of one that is there.
    std::fs::write(hand.folder.join("cache/900-1-1.cover"), vec![0; 90_000]).unwrap();
    std::fs::write(hand.folder.join("cache/1-1-1-443-parts.index"), vec![0; 9000]).unwrap();
    let covers = std::fs::read_dir(hand.folder.join("cache")).unwrap().count() - 2;
    hand.tap(Tools);
    hand.keep("apps");
    hand.tap(Storage);
    hand.until("the sizes", |hand| hand.sees(ClearSpare));
    hand.keep("storage");
    hand.tap(ClearSpare);
    hand.until("the cleared cache", |hand| !hand.sees(ClearSpare));
    assert_eq!((hand.kept("900-"), hand.has("cache/1-1-1-443-parts.index")), (0, false));
    assert!(std::fs::read_dir(hand.folder.join("cache")).unwrap().count() >= covers.min(1), "covers in use stay");
    // The largest ones, with a question before anything happens.
    let files = |hand: &Hand| std::fs::read_dir(hand.folder.join("books")).unwrap().count();
    let before = files(&hand);
    hand.tap(DeleteListed(0));
    assert!(hand.sees(Delete) && files(&hand) == before);
    hand.keep("storage-ask");
    hand.tap(Delete);
    assert_eq!((files(&hand), hand.app.doing()), (before - 1, "storage"));
    assert!(hand.has("vid.db"));
}

#[test]
fn commands_run_until_the_reader_leaves() {
    let mut hand = Hand::new("terminal");
    hand.tap(Tools);
    hand.tap(Terminal);
    hand.keep("terminal-empty");
    let run = |hand: &mut Hand, command: &str| {
        for key in command.chars() {
            for keys in [vid::wifi::Keys::Small, vid::wifi::Keys::Capitals, vid::wifi::Keys::Signs] {
                if !hand.sees(Key(key)) && hand.sees(Keys(keys)) {
                    hand.tap(Keys(keys));
                }
            }
            if !hand.sees(Key(key)) {
                // Capitals and signs are two taps away from each other.
                hand.tap(Keys(vid::wifi::Keys::Small));
                let keys = if key.is_ascii_uppercase() { vid::wifi::Keys::Capitals } else { vid::wifi::Keys::Signs };
                if !hand.sees(Key(key)) {
                    hand.tap(Keys(keys));
                }
            }
            hand.tap(Key(key));
        }
        hand.tap(Run);
    };
    run(&mut hand, "ls -l /");
    hand.until("its end", |hand| hand.sees(Run) && hand.sees(ClearOutput));
    hand.keep("terminal");
    let sign = hand.folder.join("drive/sign");
    run(&mut hand, "while true; do echo \"x\" >> sign; sleep 0.05; done");
    assert!(hand.sees(StopCommand), "it runs");
    hand.until("the file", |_| sign.exists());
    hand.keep("terminal-runs");
    let size = || sign.metadata().unwrap().len();
    // Leaving ends it.
    hand.tap(Tools);
    hand.wait(300);
    let before = size();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(size(), before);
    hand.tap(Terminal);
    run(&mut hand, "cat /etc/services");
    hand.until("its end", |hand| hand.sees(Run));
    hand.tap(AllOutput(true));
    assert!(hand.sees(PageBack));
    hand.keep("terminal-all");
    // Going to sleep ends it as well.
    hand.tap(AllOutput(false));
    run(&mut hand, "sleep 100");
    hand.app.sleep();
    hand.app.wake();
    assert!(hand.sees(Run) && !hand.sees(StopCommand));
}

#[test]
fn names_are_found_in_every_language_and_words_in_english() {
    // The name of a book, how it is typed, a sentence, and a word of it as it would be typed.
    const BOOKS: [(&str, &str, &str, &str); 11] = [
        ("हिन्दी कहानी", "kahani", "सुबह सरकार ने नई पुस्तकें भेजीं।", "sarkar"),
        ("मराठी गोष्ट", "goshta", "मुले शाळेत निघाली होती.", "shalet"),
        ("বাংলা গল্প", "bangla", "রবীন্দ্রনাথ ঠাকুর লিখেছিলেন।", "thakur"),
        ("தமிழ்க் கதை", "tamil", "மாணவர்கள் நூலகத்தில் படித்தார்கள்.", "manavargal"),
        ("తెలుగు కథ", "telugu", "విద్యార్థులు పుస్తకాలు చదివారు.", "chadivaru"),
        ("ಕನ್ನಡ ಕಥೆ", "kannada", "ವಿದ್ಯಾರ್ಥಿಗಳು ಓದಿದರು.", "odidaru"),
        ("മലയാളം കഥ", "malayalam", "അവർ വായിച്ചു.", "vayichu"),
        ("ગુજરાતી વાર્તા", "gujarati", "બાળકો વાંચતા હતા.", "balako"),
        ("ਪੰਜਾਬੀ ਕਹਾਣੀ", "panjabi", "ਬੱਚੇ ਕਿਤਾਬਾਂ ਪੜ੍ਹਦੇ ਸਨ।", "kitaban"),
        ("ଓଡ଼ିଆ ଗଳ୍ପ", "odia", "ପିଲାମାନେ ବହି ପଢ଼ୁଥିଲେ।", "pilamane"),
        ("اردو کہانی", "", "صبح سورج نکلا۔", ""),
    ];
    let mut hand = Hand::with("india", |folder| {
        for (name, _, line, _) in BOOKS {
            std::fs::write(folder.join(format!("books/{name}.txt")), format!("{line}\n\n").repeat(30)).unwrap();
            std::fs::write(folder.join(format!("vid-articles/{name}.md")), format!("# {name}\n\n{line}\n")).unwrap();
        }
    });
    hand.tap(Library);
    hand.keep("india-library");
    hand.tap(Articles);
    hand.keep("india-articles");
    let books = |hand: &Hand| hand.all(|action| matches!(action, Open(_))).len();
    for (name, typed, _, word) in BOOKS.iter().filter(|book| !book.1.is_empty()) {
        hand.search(typed, false);
        hand.until(name, |hand| books(hand) > 0);
        hand.tap(Leave);
        // Each wait is long, and these three alphabets are enough.
        if ["kahani", "tamil", "telugu"].contains(typed) {
            hand.search(word, true);
            hand.settle();
            assert_eq!(hand.results(), 0, "{word}");
            hand.tap(Leave);
        }
    }
}
