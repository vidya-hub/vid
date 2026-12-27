//! Reads articles from a real vid-hub on this computer, through touches only.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::ui::Action::{self, *};
use vid::ui::HEIGHT;
use vid_hal::touch::Touch;

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
}

/// Waiting never takes longer than this, however slow the server is.
const PROMPT: Duration = Duration::from_millis(400);

impl Hand {
    /// A server folder with three articles, and a Kindle that has seen nothing.
    fn new(name: &str) -> Hand {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("vid-articles-{name}-{}-{number}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for part in ["server/pics", "books", "kindle"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        let long = "Many words make a long article that needs more than one page. ".repeat(120);
        let write = |name: &str, text: &str| std::fs::write(folder.join("server").join(name), text).unwrap();
        write("first.md", &format!("---\ntitle: First one\nsite: Here\ndate: 2026-12-20\n---\n{long}"));
        write("Second: two?.html", "<title>Second two</title><p>Short words.</p><img src='pics/a.png'>");
        write("third.md", "---\ndate: 2026-01-02\n---\n# Third one\n\nShort.");
        std::fs::write(folder.join("server/pics/a.png"), "not really a picture").unwrap();
        let now = Instant::now();
        Hand { app: App::new(setup(&folder), now).unwrap(), now, folder }
    }

    fn serve(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap().to_string();
        let folder = vid_hub::Folder::new(&self.folder.join("server")).unwrap();
        std::thread::spawn(move || vid_hub::serve(&listener, folder));
        at
    }

    fn use_hub(&mut self, at: &str) {
        std::fs::write(self.folder.join("vid-hub.txt"), format!("http://{at}\n")).unwrap();
        self.restart();
    }

    fn restart(&mut self) {
        self.app = App::new(setup(&self.folder), self.now).unwrap();
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
    }

    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on the screen")).0;
        if area.w == 0 {
            // Lists turn with a finger and have nothing to tap for that.
            let x = if action == PageBack { 800 } else { 270 };
            self.app.touch(Touch::Down { x: 536, y: 700 }, self.now);
            self.app.touch(Touch::Up { x, y: 700 }, self.now);
            self.app.tick(self.now);
            return;
        }
        let y = if action == NextPage && area.h == HEIGHT { HEIGHT - 200 } else { area.y + area.h / 2 };
        let x = if action == NextPage { area.right() - 60 } else { area.x + area.w / 2 };
        let started = Instant::now();
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        assert!(started.elapsed() < PROMPT, "{action:?} took {:?}", started.elapsed());
        self.app.tick(self.now);
    }

    /// They are the other half of the Library.
    fn articles(&mut self) {
        if !self.sees(Articles) {
            self.tap(Library);
        }
        self.tap(Articles);
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    fn rows(&self) -> usize {
        self.app.areas().iter().filter(|(_, action)| matches!(action, Article(_))).count()
    }

    fn list(&mut self) {
        if self.sees(Menu) {
            self.tap(Menu);
        }
        self.articles();
        self.wait(300);
    }

    fn picture(&self) -> Vec<u8> {
        self.app.picture().pixels.clone()
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn setup(folder: &std::path::Path) -> Setup {
    Setup {
        books: folder.join("books"),
        articles: folder.join("kindle"),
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
        commands: false,
    }
}

#[test]
fn articles_are_fetched_read_and_kept() {
    let mut hand = Hand::new("read");
    let at = hand.serve();
    hand.use_hub(&at);
    hand.list();
    assert_eq!(hand.rows(), 3);
    assert_eq!(hand.app.doing(), "articles");

    // The newest is first: the page without a date was made today.
    hand.tap(Article(1));
    hand.wait(400);
    assert_eq!(hand.app.doing(), "page");
    let first = hand.picture();
    hand.tap(NextPage);
    hand.wait(100);
    let second = hand.picture();
    assert!(first != second);

    // Back to the list, then to another and back again.
    hand.list();
    hand.tap(Article(0));
    hand.wait(400);
    assert_eq!(hand.app.doing(), "page");
    assert!(hand.folder.join("kindle/Second%3A two%3F.html").exists());
    assert!(hand.folder.join("kindle/pics/a.png").exists());
    hand.list();
    hand.tap(Article(1));
    hand.wait(300);
    assert!(hand.picture() == second, "the place was lost");

    // Without the server, after a restart, the list and what was read are there.
    hand.use_hub("127.0.0.1:9");
    hand.list();
    assert_eq!(hand.rows(), 3);
    hand.tap(Article(1));
    hand.wait(300);
    assert_eq!(hand.app.doing(), "page");
    assert!(hand.picture() == second);
    hand.list();
    hand.tap(Article(2));
    hand.wait(400);
    assert!(hand.sees(Close), "an article that cannot be fetched should say so");
    hand.tap(Close);
    assert_eq!((hand.app.doing(), hand.rows()), ("articles", 3));

    // Books and articles stay apart.
    hand.tap(Home);
    assert!(!hand.app.areas().iter().any(|(_, action)| matches!(action, Open(_))));
}

#[test]
fn a_newer_version_replaces_one_without_highlights() {
    let mut hand = Hand::new("newer");
    let at = hand.serve();
    hand.use_hub(&at);
    hand.list();
    hand.tap(Article(2));
    hand.wait(300);
    let old = hand.picture();
    let change = |hand: &Hand, words: &str| {
        let text = format!("---\ndate: 2026-01-02\n---\n# Third one\n\n{words}");
        std::fs::write(hand.folder.join("server/third.md"), text).unwrap();
    };
    change(&hand, "A new and longer version.");
    hand.now += Duration::from_secs(120);
    hand.list();
    hand.tap(Article(2));
    hand.wait(400);
    let new = hand.picture();
    assert!(hand.app.doing() == "page" && new != old, "the new version was not shown");

    // A highlight belongs to the words it was made in.
    let word = (300, 300);
    let word = (word.0..700).step_by(20).flat_map(|x| (150..700).step_by(20).map(move |y| (x, y)));
    for (x, y) in word {
        hand.app.touch(Touch::Down { x, y }, hand.now);
        hand.now += Duration::from_millis(600);
        hand.app.tick(hand.now);
        hand.app.touch(Touch::Up { x, y }, hand.now);
        if hand.sees(Keep) {
            break;
        }
        // It may have been a page turn or the controls.
        if hand.app.doing() == "controls" {
            hand.tap(Menu);
        }
    }
    hand.tap(Keep);
    hand.wait(100);
    let marked = hand.picture();
    change(&hand, "Yet another version, which is longer again than the one before.");
    hand.now += Duration::from_secs(120);
    hand.list();
    hand.tap(Article(2));
    hand.wait(400);
    assert!(hand.picture() == marked, "a highlighted article was replaced");

    // The highlight leads back to it from Notes.
    hand.list();
    hand.tap(Home);
    hand.tap(Library);
    hand.tap(Notes);
    hand.tap(Note(0));
    hand.wait(300);
    assert!(hand.picture() == marked);
}

#[test]
fn a_silent_server_never_makes_a_tap_wait() {
    let mut hand = Hand::new("silent");
    // The list is known, but then the server takes calls and says nothing.
    let at = hand.serve();
    hand.use_hub(&at);
    hand.list();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    hand.use_hub(&silent.local_addr().unwrap().to_string());
    hand.list();
    assert_eq!(hand.rows(), 3);
    for article in [0, 1, 2, 1, 0] {
        hand.tap(Article(article));
        hand.wait(40);
    }
    assert_eq!(hand.app.doing(), "articles");
    hand.tap(Search);
    "third".chars().for_each(|key| hand.tap(Key(key)));
    hand.wait(420);
    assert_eq!(hand.rows(), 1);
    hand.tap(Leave);
    hand.tap(Home);
    hand.tap(Library);
    hand.tap(Books);
    hand.wait(100);
    assert_eq!(hand.app.doing(), "library");
}

#[test]
fn files_copied_by_hand_need_no_server() {
    let mut hand = Hand::new("copied");
    hand.list();
    assert_eq!((hand.rows(), hand.app.doing()), (0, "articles"));
    std::fs::write(hand.folder.join("kindle/my_note.md"), "# My note\n\nWords.").unwrap();
    // An address that makes no sense must not hide them.
    std::fs::write(hand.folder.join("vid-hub.txt"), "https://nowhere").unwrap();
    hand.restart();
    hand.list();
    assert_eq!(hand.rows(), 1);
    hand.tap(Article(0));
    hand.wait(300);
    assert_eq!(hand.app.doing(), "page");
}

#[test]
fn long_lines_of_code_stay_on_the_page() {
    let mut hand = Hand::new("code");
    let line = format!("curl https://example.com/{} | sh", "a_very_long_name/".repeat(20));
    let text = format!("# Code\n\n```\n{line}\n```\n\nAnd `{line}` in a sentence.");
    std::fs::create_dir_all(hand.folder.join("kindle")).unwrap();
    std::fs::write(hand.folder.join("kindle/code.md"), text).unwrap();
    hand.restart();
    hand.list();
    hand.tap(Article(0));
    hand.wait(300);
    assert_eq!(hand.app.doing(), "page");
    let picture = hand.picture();
    assert!(picture.chunks(1072).all(|row| row[1010..].iter().all(|&grey| grey > 200)));
}

#[test]
fn links_lead_on_and_back() {
    let mut hand = Hand::new("links");
    std::fs::create_dir_all(hand.folder.join("kindle")).unwrap();
    let mut page = |text: &str| {
        std::fs::write(hand.folder.join("kindle/links.md"), format!("# Links\n\n{text}")).unwrap();
        hand.restart();
        hand.list();
        hand.tap(Article(0));
        hand.wait(300);
        assert_eq!(hand.app.doing(), "page");
        hand.picture()
    };
    // They are underlined, and nothing else about them is different.
    let plain = page("Many words in one line");
    let linked = page("Many [words](https://example.com) in one line");
    let new: Vec<usize> = (0..plain.len()).filter(|&i| plain[i] != linked[i]).map(|i| i / 1072).collect();
    assert!(!new.is_empty() && new[new.len() - 1] - new[0] < 6, "{:?}", (new.first(), new.last()));
    // Without the internet there is nothing to save, but the reader sees where it leads.
    hand.tap(Link(0));
    assert!(hand.sees(Close) && !hand.sees(GetLink));
    hand.tap(Close);

    // Within the article, to a line further on, and back.
    let long = "Words that fill the page. ".repeat(160);
    let text = format!(
        "Go to [the end](#the-end) or [nowhere](#gone) or [out](other.md).\n\n{long}\n\n## Between\n\nShort.\n\n## The end\n\nOver."
    );
    std::fs::write(hand.folder.join("kindle/links.md"), format!("# Links\n\n{text}")).unwrap();
    hand.restart();
    hand.list();
    hand.tap(Article(0));
    hand.wait(300);
    let start = hand.picture();
    assert!(!hand.sees(LinkBack));
    hand.tap(Link(0));
    hand.wait(300);
    assert!(hand.sees(LinkBack) && hand.picture() != start);
    hand.tap(LinkBack);
    hand.wait(300);
    assert!(!hand.sees(LinkBack) && hand.picture() == start);
    // What is not there says so, and the reader stays.
    hand.tap(Link(2));
    hand.wait(300);
    assert!(hand.sees(Close));
    hand.tap(Close);
    assert!(!hand.sees(LinkBack) && hand.picture() == start);
}

#[test]
fn everything_on_the_server_can_be_fetched_at_once() {
    let mut hand = Hand::new("all");
    // Without a server, its address is asked for.
    hand.articles();
    hand.tap(ImportArticles);
    assert!(hand.sees(TypeServer) && !hand.sees(GetAll) && !hand.sees(TypePage));
    let at = hand.serve();
    hand.use_hub(&at);
    hand.articles();
    hand.tap(ImportArticles);
    hand.wait(300);
    hand.tap(GetAll);
    hand.wait(500);
    assert_eq!(hand.app.doing(), "import", "nothing opens by itself");
    assert!(!hand.sees(GetAll), "everything is here");
    for file in ["first.md", "third.md", "Second%3A two%3F.html", "pics/a.png"] {
        assert!(hand.folder.join("kindle").join(file).exists(), "{file}");
    }

    // The server goes away in between: said once, and offered again.
    std::fs::remove_file(hand.folder.join("kindle/first.md")).unwrap();
    std::fs::remove_file(hand.folder.join("kindle/third.md")).unwrap();
    hand.restart();
    hand.articles();
    hand.wait(300);
    std::fs::write(hand.folder.join("vid-hub.txt"), "http://127.0.0.1:9\n").unwrap();
    hand.restart();
    hand.articles();
    hand.tap(ImportArticles);
    hand.wait(300);
    assert!(!hand.sees(GetAll) && !hand.sees(Close));
}

#[test]
fn covers_lead_from_one_article_to_the_next() {
    let mut hand = Hand::new("lab");
    let at = hand.serve();
    hand.use_hub(&at);
    hand.articles();
    hand.wait(300);
    // Nothing is on the Kindle yet: the newest is offered, fetched and opened.
    assert_eq!((hand.app.doing(), hand.rows()), ("articles", 3));
    hand.tap(Article(1));
    hand.wait(400);
    assert_eq!(hand.app.doing(), "page");
    hand.tap(NextPage);
    hand.tap(Menu);
    hand.articles();
    let started = hand.app.areas().iter().find(|(_, action)| matches!(action, Article(_))).unwrap().1;
    assert_eq!(started, Article(1), "the started article comes first");
    hand.tap(Article(1));

    let read = |hand: &mut Hand| {
        for _ in 0..100 {
            if hand.sees(Close) {
                return;
            }
            hand.tap(NextPage);
            hand.wait(40);
        }
        panic!("the article never ends");
    };
    read(&mut hand);
    // Closing it stays on the last page, which ends again.
    hand.tap(Close);
    assert_eq!(hand.app.doing(), "page");
    read(&mut hand);
    hand.tap(NextArticle);
    hand.wait(400);
    assert!(hand.app.doing() == "page" && hand.folder.join("kindle/Second%3A two%3F.html").exists());
    read(&mut hand);
    hand.tap(NextArticle);
    hand.wait(400);
    assert!(hand.app.doing() == "page" && hand.folder.join("kindle/third.md").exists());
    read(&mut hand);
    assert!(!hand.sees(NextArticle), "everything has been read");
    hand.articles();
    assert_eq!((hand.app.doing(), hand.rows()), ("articles", 3));

    // The room these take can be seen, and all that were finished can go at once.
    hand.tap(Tools);
    hand.tap(Storage);
    hand.wait(200);
    assert_eq!(hand.app.doing(), "storage");
    assert!(hand.sees(DeleteFinished) && hand.sees(DeleteListed(0)));
    hand.tap(DeleteFinished);
    hand.tap(Close);
    assert!(hand.folder.join("kindle/third.md").exists());
    hand.tap(DeleteFinished);
    hand.tap(Delete);
    assert!(!hand.folder.join("kindle/third.md").exists() && !hand.sees(DeleteFinished));
    hand.tap(Tools);
    assert_eq!(hand.app.doing(), "tools");
}
