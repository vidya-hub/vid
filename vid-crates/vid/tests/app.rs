//! Uses vid the way a reader does, through touches only, with the real test
//! books. Skipped if they are missing.

mod copies;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup, Wish};
use vid::rest::Kind;
use vid::screens::Light;
use vid::shelf::{NoteSort, Popup as Unfolded};
use vid::ui::Action::{self, *};
use vid::ui::{HEIGHT, WIDTH};
use vid_hal::touch::Touch;

/// A finger, an eye and a clock.
struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
    books: PathBuf,
}

impl Hand {
    fn new(name: &str) -> Option<Hand> {
        let books = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks");
        if !books.join("war-and-peace.epub").exists() {
            return None;
        }
        Some(Hand::with(name, books))
    }

    fn with(name: &str, books: PathBuf) -> Hand {
        let folder = std::env::temp_dir().join(format!("vid-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let real = books.join("war-and-peace.epub").exists();
        let books = if real { copies::copy(&books, &folder) } else { books };
        let now = Instant::now();
        let mut hand = Hand { app: App::new(setup(&books, &folder), now).unwrap(), now, folder, books };
        hand.wait(1500);
        hand
    }

    /// Real time for the background threads, and the same on vid's clock.
    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
    }

    /// Until the pages are counted. Their number is on the page only then.
    fn count(&mut self) {
        let begun = Instant::now();
        while !self.app.numbered() {
            assert!(begun.elapsed() < Duration::from_secs(60), "the pages were never counted");
            self.wait(20);
        }
    }

    /// Taps the bar of a text setting so many steps from where it is.
    fn step(&mut self, action: Action, by: i32) {
        let look = self.app.look();
        let now = [(TextSize, look.text), (LineSpace, look.line), (Margins, look.margin)];
        let now = now.iter().find(|(other, _)| *other == action).expect("a text setting").1 as i32;
        let most = look.steps as i32 - 1;
        let bar = self.app.areas().iter().rev().find(|(_, other)| *other == action).expect("its bar").0;
        let x = bar.x + 27 + (bar.w - 54) * (now - 1 + by).clamp(0, most) / most;
        self.at(x, bar.y + bar.h / 2);
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    fn at(&mut self, x: i32, y: i32) {
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        self.app.tick(self.now);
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
        // The page's areas overlap, so aim below the others.
        let y = if action == NextPage && area.h == HEIGHT { HEIGHT - 200 } else { area.y + area.h / 2 };
        self.at(if action == NextPage { area.right() - 60 } else { area.x + area.w / 2 }, y);
        // On a busy computer a page may come late. Taps do not wait for it, but
        // whoever looks at the page does.
        let mut waited = 0;
        while self.app.late() {
            self.wait(20);
            waited += 1;
            assert!(waited < 500, "the page never came after {action:?}");
        }
        // The page is shown first and saved right after that.
        if waited > 0 {
            self.wait(20);
        }
    }

    fn write(&mut self, text: &str) {
        text.chars().for_each(|key| self.tap(Key(key)));
    }

    /// Opens a book from the library by searching for it.
    fn open(&mut self, name: &str) {
        self.tap(Library);
        self.tap(Books);
        self.tap(Search);
        self.write(name);
        self.wait(420);
        let book = self.app.areas().iter().find(|(_, action)| matches!(action, Open(_))).expect("no such book").1;
        self.tap(book);
    }

    fn picture(&self) -> Vec<u8> {
        self.app.picture().pixels.clone()
    }

    /// As if the power went out: nothing gets to close properly.
    /// Keeps the picture for a person to look at, if they want any.
    fn keep(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let file = [b"P5 1072 1448 255\n".to_vec(), self.picture()].concat();
            std::fs::write(Path::new(&folder).join(format!("{name}.pgm")), file).unwrap();
        }
    }

    fn restart(&mut self) {
        let next = App::new(setup(&self.books, &self.folder), self.now).unwrap();
        std::mem::forget(std::mem::replace(&mut self.app, next));
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn setup(books: &Path, folder: &Path) -> Setup {
    Setup {
        books: books.into(),
        articles: folder.join("vid-articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.into(),
        cache: folder.join("cache"),
        own: Vec::new(),
        disk: |_| None,
        battery: 50,
        light: Some(Light { level: 0, most: 24 }),
        charging: false,
        sleep: folder.join("vid-sleep"),
        starter: Some(vid::alone::Starter { script: folder.join("vid-install.sh"), sign: folder.join("sign") }),
        updater: None,
        receive: Some(vid::receive::Door { name: "vid Kindle", port: 0, open: |_| Ok(()) }),
        background: || {},
        clock: None,
        awaited: || {},
        commands: false,
    }
}

#[test]
fn the_place_survives_a_sudden_restart() {
    let Some(mut hand) = Hand::new("restart") else { return };
    for name in ["peace", "kanya", "alice"] {
        hand.open(name);
        for _ in 0..7 {
            hand.tap(NextPage);
        }
        let page = hand.picture();
        hand.restart();
        // The book being read is the first one on Home.
        hand.tap(Open(0));
        assert!(hand.picture() == page, "{name} opened at another page");
        hand.tap(Menu);
        hand.tap(Home);
    }
}

#[test]
fn text_size_changes_do_not_move_the_reader() {
    let Some(mut hand) = Hand::new("size") else { return };
    hand.open("peace");
    hand.tap(Menu);
    hand.tap(Contents);
    hand.tap(NextPage);
    hand.tap(Line(14));
    hand.tap(NextPage);
    hand.tap(NextPage);
    hand.tap(Menu);
    hand.tap(Bookmark);
    let before = hand.picture();
    for by in [1, 1, 1, 1, -1, -1, -1, -1, -1, -1, 1] {
        hand.step(TextSize, by);
        hand.wait(100);
    }
    // The page under the menu, without the dots.
    let page = |picture: &[u8]| picture[200 * 1072..700 * 1072].to_vec();
    hand.wait(1000);
    assert!(page(&hand.picture()) != page(&before));
    hand.step(TextSize, 1);
    hand.wait(1000);
    assert!(hand.picture() == before, "ended on another page, or lost the bookmark");
    hand.step(LineSpace, 1);
    hand.step(Margins, 1);
    hand.wait(1000);
    assert!(page(&hand.picture()) != page(&before));
    // The bar follows the finger, and the page changes when that is gone.
    let old = hand.picture();
    let bar = hand.app.areas().iter().find(|(_, action)| *action == TextSize).unwrap().0;
    let y = bar.y + bar.h / 2;
    hand.app.touch(Touch::Down { x: bar.x + 27, y }, hand.now);
    let mut seen = vec![hand.app.look().text];
    for x in (bar.x..bar.right() + 60).step_by(5) {
        hand.app.touch(Touch::Move { x, y: y - x / 4 }, hand.now);
        hand.app.tick(hand.now);
        assert!(hand.app.moving() && page(&hand.picture()) == page(&old));
        seen.push(hand.app.look().text);
    }
    seen.dedup();
    assert_eq!(seen, (1..=hand.app.look().steps).collect::<Vec<_>>());
    hand.app.touch(Touch::Up { x: bar.right(), y }, hand.now);
    hand.wait(1000);
    assert!(!hand.app.moving() && page(&hand.picture()) != page(&old));
    hand.keep("bars");
    hand.restart();
    hand.tap(Settings);
    hand.tap(Group(vid::settings::Group::Text));
    let kept = hand.picture();
    hand.keep("bars-settings");
    hand.step(LineSpace, -1);
    hand.step(LineSpace, 1);
    assert!(hand.picture() == kept);
}

#[test]
fn bookmarks_and_highlights_come_back() {
    let Some(mut hand) = Hand::new("marks") else { return };
    hand.open("peace");
    hand.tap(Menu);
    hand.tap(Contents);
    hand.tap(Line(6));
    hand.tap(NextPage);
    let plain = hand.picture();

    // Hold a word, then drag two lines down.
    hand.app.touch(Touch::Down { x: 300, y: 420 }, hand.now);
    hand.wait(600);
    hand.app.touch(Touch::Move { x: 500, y: 540 }, hand.now);
    hand.app.touch(Touch::Up { x: 500, y: 540 }, hand.now);
    // The handles are there until the reader is done with them.
    assert!(hand.sees(Remove) && hand.sees(Keep) && !hand.sees(NextPage));
    hand.tap(Keep);
    let marked = hand.picture();
    assert!(marked != plain);
    hand.tap(Menu);
    hand.tap(Bookmark);
    hand.tap(Contents);
    hand.tap(Bookmarks);
    assert!(hand.sees(Line(0)) && !hand.sees(Line(1)));
    hand.tap(Contents);
    hand.tap(Line(2));
    hand.tap(Menu);
    hand.tap(Home);
    hand.restart();

    // The note leads back to the page, with its highlight and bookmark.
    hand.tap(Library);
    hand.tap(Notes);
    assert!(hand.sees(Note(0)) && !hand.sees(Note(1)));
    hand.tap(Note(0));
    hand.tap(Menu);
    hand.tap(Bookmark);
    hand.tap(Menu);
    assert!(hand.picture() == marked);

    // Holding it again brings the handles back.
    for answer in [Keep, Remove] {
        hand.app.touch(Touch::Down { x: 300, y: 420 }, hand.now);
        hand.wait(600);
        hand.app.touch(Touch::Up { x: 300, y: 420 }, hand.now);
        hand.tap(answer);
        assert!(hand.picture() == if answer == Keep { marked.clone() } else { plain.clone() });
    }
}

#[test]
fn notes_are_a_part_of_the_library() {
    let Some(mut hand) = Hand::new("notes") else { return };
    let save = |hand: &Hand, name: &str| {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let file = [b"P5 1072 1448 255\n".to_vec(), hand.picture()].concat();
            std::fs::write(Path::new(&folder).join(format!("library-notes{name}.pgm")), file).unwrap();
        }
    };
    let notes = |hand: &Hand| -> Vec<usize> {
        let note = |action: &Action| if let Note(i) = action { Some(*i) } else { None };
        hand.app.areas().iter().filter_map(|(_, action)| note(action)).collect()
    };
    hand.tap(Library);
    hand.tap(Notes);
    assert!(notes(&hand).is_empty() && !hand.sees(Search) && hand.sees(Books));
    save(&hand, "-none");
    for (name, pages) in [("peace", 14), ("kanya", 9)] {
        hand.open(name);
        (0..pages).for_each(|_| hand.tap(NextPage));
        for y in [420, 900] {
            hand.app.touch(Touch::Down { x: 300, y }, hand.now);
            hand.wait(600);
            hand.app.touch(Touch::Move { x: 500, y: y + 120 }, hand.now);
            hand.app.touch(Touch::Up { x: 500, y: y + 120 }, hand.now);
            hand.tap(Keep);
        }
        hand.tap(Menu);
        hand.tap(Home);
    }

    // No covers, and nothing to add.
    hand.tap(Library);
    hand.tap(Notes);
    assert_eq!(notes(&hand), [0, 1, 2, 3]);
    assert!(hand.sees(Search) && !hand.sees(Grid(true)) && !hand.sees(Import) && !hand.sees(ImportArticles));
    save(&hand, "");
    hand.tap(Popup(Unfolded::Sort));
    save(&hand, "-sort");
    hand.tap(SortNotes(NoteSort::Oldest));
    assert_eq!(notes(&hand), [], "the popup is over them");
    hand.tap(Popup(Unfolded::Away));
    assert_eq!(notes(&hand), [3, 2, 1, 0]);

    // One book only.
    hand.tap(Popup(Unfolded::Sort));
    hand.tap(Popup(Unfolded::Book(0)));
    save(&hand, "-books");
    let books: Vec<Action> =
        hand.app.areas().iter().map(|(_, action)| *action).filter(|it| matches!(it, NotesOf(Some(_)))).collect();
    assert_eq!(books.len(), 2);
    hand.tap(books[1]);
    hand.tap(Popup(Unfolded::Away));
    assert_eq!(notes(&hand), [3, 2], "the first two are the older ones");
    save(&hand, "-one-book");
    // Leaving a search leads back here.
    hand.tap(Search);
    assert_eq!(hand.app.doing(), "results");
    hand.tap(Leave);
    assert_eq!((hand.app.doing(), notes(&hand).len()), ("notes", 2));

    // The bar leads back to the notes, also after a restart. The order is kept, but
    // no book is.
    hand.tap(Home);
    hand.tap(Library);
    assert_eq!((hand.app.doing(), notes(&hand).len()), ("notes", 2));
    hand.restart();
    hand.tap(Library);
    assert_eq!((hand.app.doing(), notes(&hand)), ("notes", vec![3, 2, 1, 0]));

    // Without its last note a book is no longer asked for.
    hand.tap(Popup(Unfolded::Sort));
    hand.tap(Popup(Unfolded::Book(0)));
    hand.tap(books[0]);
    hand.tap(Popup(Unfolded::Away));
    for y in [420, 900] {
        let first = notes(&hand)[0];
        hand.tap(Note(first));
        hand.app.touch(Touch::Down { x: 300, y }, hand.now);
        hand.wait(600);
        hand.app.touch(Touch::Up { x: 300, y }, hand.now);
        hand.tap(Remove);
        hand.tap(Menu);
        hand.tap(Home);
        hand.tap(Library);
    }
    assert_eq!(notes(&hand), [1, 0], "those from the other book");
}

#[test]
fn handles_adjust_a_highlight() {
    let Some(mut hand) = Hand::new("handles") else { return };
    hand.open("peace");
    hand.tap(Menu);
    hand.tap(Contents);
    hand.tap(Line(6));
    hand.tap(NextPage);
    let plain = hand.picture();
    let hold = |hand: &mut Hand, x: i32, y: i32| {
        hand.app.touch(Touch::Down { x, y }, hand.now);
        hand.wait(600);
        assert!(hand.app.moving());
        hand.app.touch(Touch::Up { x, y }, hand.now);
        assert!(!hand.app.moving());
    };
    let saved = |hand: &Hand| {
        let store = vid_store::Store::open(&hand.folder.join("vid.db")).unwrap();
        store.marks(vid_store::Kind::Highlight, None).unwrap()
    };
    hold(&mut hand, 500, 620);
    let one = saved(&hand).pop().unwrap();
    assert!(!one.words.contains(' '), "{:?} is not one word", one.words);

    let drag = |hand: &mut Hand, from: (i32, i32), by: (i32, i32)| {
        hand.app.touch(Touch::Down { x: from.0, y: from.1 }, hand.now);
        for step in 1..=10 {
            hand.app.touch(Touch::Move { x: from.0 + by.0 * step / 10, y: from.1 + by.1 * step / 10 }, hand.now);
        }
        hand.app.touch(Touch::Up { x: from.0 + by.0, y: from.1 + by.1 }, hand.now);
        // Long enough to count as a hold, if the finger were still there.
        hand.wait(600);
    };
    let at = hand.app.handles().unwrap();
    // There is something black to hold on to, and it is outside the words.
    for (x, y) in at {
        let picture = hand.picture();
        let black = |x: i32, y: i32| picture[(y * 1072 + x) as usize] < 60;
        let count = (-15..15).flat_map(|b| (-15..15).map(move |a| (a, b))).filter(|(a, b)| black(x + a, y + b)).count();
        assert!(count > 250, "only {count} black pixels at {x}, {y}");
    }
    drag(&mut hand, at[1], (0, 130));
    let longer = saved(&hand);
    assert_eq!(longer.len(), 1);
    assert!(longer[0].words.starts_with(&one.words) && longer[0].words.len() > 60, "{:?}", longer[0].words);
    drag(&mut hand, at[0], (-300, 0));
    let both = saved(&hand);
    assert!(both[0].words.ends_with(&longer[0].words) && both[0].words.len() > longer[0].words.len());
    // One end can be pulled past the other.
    let ends = hand.app.handles().unwrap();
    drag(&mut hand, ends[1], (0, -400));
    let turned = saved(&hand);
    assert_eq!(turned.len(), 1);
    assert!(turned[0].place.letter < both[0].place.letter && turned[0].end < both[0].end);

    // Holding a word that is partly marked makes the highlight grow.
    hand.tap(Keep);
    let done = hand.picture();
    let (x, y) = (500, 620);
    hand.app.touch(Touch::Down { x, y }, hand.now);
    hand.wait(600);
    hand.app.touch(Touch::Move { x: 300, y: 250 }, hand.now);
    hand.app.touch(Touch::Up { x: 300, y: 250 }, hand.now);
    let grown = saved(&hand);
    assert_eq!(grown.len(), 1, "two highlights over the same words");
    assert!(grown[0].end > turned[0].end);
    // What was adjusted is there after a restart, and can be removed.
    hand.tap(Keep);
    assert!(hand.picture() != done);
    let last = hand.picture();
    hand.restart();
    hand.tap(Open(0));
    assert!(hand.picture() == last);
    hold(&mut hand, 500, 620);
    hand.tap(Remove);
    assert!(hand.picture() == plain && saved(&hand).is_empty());
    // A tap turns the page again.
    hand.tap(NextPage);
    assert!(hand.picture() != plain);
}

#[test]
fn sleep_light_and_leaving() {
    let Some(mut hand) = Hand::new("sleep") else { return };
    hand.open("peace");
    hand.tap(NextPage);
    hand.tap(Menu);
    hand.tap(LightAt);
    assert_eq!(hand.app.light().unwrap().level, 7);
    hand.tap(Menu);
    let page = hand.picture();
    hand.now += Duration::from_secs(60);
    hand.app.sleep();
    hand.now += Duration::from_secs(8 * 3600);
    hand.app.wake();
    assert!(hand.picture() == page);
    hand.tap(Menu);
    hand.tap(Home);
    hand.tap(Settings);
    hand.tap(Power);
    assert_eq!(hand.app.wish(), None);
    hand.tap(TurnOff);
    assert_eq!((hand.app.wish(), hand.app.wish()), (Some(Wish::TurnOff), None));
}

#[test]
fn the_power_menu_can_wait_only_so_long() {
    let mut hand = Hand::with("power", std::env::temp_dir().join("vid-no-books"));
    // Without the clock, which may go on meanwhile.
    let below = |hand: &Hand| hand.picture()[130 * WIDTH as usize..].to_vec();
    let home = below(&hand);
    let now = hand.now;
    hand.app.ask_power(now);
    assert!(hand.app.asks_power() && hand.sees(Restart) && !hand.sees(Settings));
    // Beside it closes it.
    hand.at(50, 50);
    assert!(!hand.app.asks_power() && below(&hand) == home);
    hand.app.ask_power(now);
    hand.now += Duration::from_secs(29);
    hand.app.tick(hand.now);
    assert!(hand.app.asks_power());
    hand.now += Duration::from_secs(2);
    assert!(hand.app.tick(hand.now) && !hand.app.asks_power());
    // Sleeping takes it away as well, and waking does not bring it back.
    hand.app.ask_power(hand.now);
    hand.app.sleep();
    hand.app.wake();
    assert!(!hand.app.asks_power() && below(&hand) == home);
}

#[test]
fn the_battery_speaks_up_in_time() {
    let mut hand = Hand::with("battery", std::env::temp_dir().join("vid-no-books"));
    let home = hand.picture();
    assert!(!hand.app.set_battery(50));
    assert!(hand.app.set_charging(true) && hand.picture() != home);
    // Not while it is charged.
    hand.app.set_battery(8);
    assert!(!hand.sees(Close));
    hand.app.set_battery(11);
    hand.app.set_charging(false);
    // The cable is the answer to it.
    hand.app.set_battery(9);
    assert!(hand.sees(Close) && hand.app.set_charging(true) && !hand.sees(Close));
    hand.app.set_battery(11);
    hand.app.set_charging(false);
    for (level, said) in [(10, true), (9, false), (6, false), (4, true), (3, false)] {
        hand.app.set_battery(level);
        assert_eq!(hand.sees(Close), said, "at {level}%");
        if said {
            hand.tap(Close);
        }
    }
}

#[test]
fn the_sleep_screen_is_the_readers_choice() {
    let Some(mut hand) = Hand::new("rest") else { return };
    // Two photos, a wide one and a tall one, and something that is no picture.
    let folder = hand.folder.join("vid-sleep");
    let photo = |name: &str, w: usize, h: usize| {
        let mut file = format!("P5 {w} {h} 255\n").into_bytes();
        file.extend((0..w * h).map(|at| (at % w * 200 / w) as u8));
        std::fs::write(folder.join(name), file).unwrap();
    };
    photo("a.jpg", 300, 400);
    photo("b.PNG", 400, 300);
    std::fs::write(folder.join("c.jpg"), "nothing").unwrap();
    std::fs::write(folder.join("notes.txt"), "nothing").unwrap();
    hand.open("alice");
    let page = hand.picture();
    let asleep = |hand: &mut Hand| {
        hand.app.sleep();
        let picture = hand.app.rest().pixels.clone();
        hand.app.wake();
        picture
    };
    let cover = asleep(&mut hand);
    assert!(hand.picture() == page && cover != page);
    // The cover is as large as the screen.
    assert!(cover[700 * WIDTH as usize..][..WIDTH as usize].iter().any(|&grey| grey < 200));
    let mut seen = vec![cover];
    hand.tap(Menu);
    hand.tap(Home);
    hand.tap(Settings);
    hand.tap(SleepScreens);
    hand.tap(SleepScreen(Kind::Pictures));
    hand.wait(400);
    // Another one each time. The third cannot be shown, which is no reason to fail.
    let turns: Vec<_> = (0..6).map(|_| asleep(&mut hand)).collect();
    assert!((0..3).all(|at| turns[at] == turns[at + 3] && turns[at] != turns[(at + 1) % 3]));
    // Both photos fill the screen from edge to edge.
    let full = |picture: &Vec<u8>| [0, WIDTH as usize * 700].iter().all(|&at| picture[at] < 60);
    assert_eq!(turns[..3].iter().filter(|picture| full(picture)).count(), 2);
    // The next one is the one that cannot be shown.
    hand.tap(SleepPicture(1));
    hand.tap(SleepPicture(1));
    let one = asleep(&mut hand);
    assert!(asleep(&mut hand) == one);
    seen.push(one);
    hand.tap(SleepScreen(Kind::Words));
    seen.push(asleep(&mut hand));
    hand.tap(TypeWords);
    for _ in 0..3 {
        hand.tap(Erase);
    }
    for key in "sleep".chars() {
        hand.tap(Key(key));
    }
    hand.tap(SaveWords);
    let words = asleep(&mut hand);
    seen.push(words.clone());
    // All of it is remembered.
    hand.restart();
    assert!(asleep(&mut hand) == words);
    hand.tap(Settings);
    hand.tap(SleepScreens);
    hand.tap(SleepScreen(Kind::Page));
    seen.push(asleep(&mut hand));
    assert!((0..seen.len()).all(|at| !seen[..at].contains(&seen[at])));
}

#[test]
fn it_goes_on_in_the_open_book() {
    let Some(mut hand) = Hand::new("again") else { return };
    hand.restart();
    let home = hand.picture();
    let now = hand.now;
    hand.app.go_on(now);
    assert!(hand.picture() == home, "nothing was open");
    hand.open("peace");
    hand.tap(NextPage);
    let page = hand.picture();
    hand.app.sleep();
    hand.restart();
    hand.app.go_on(now);
    assert!(hand.picture() == page);
    hand.tap(Menu);
    hand.tap(Home);
    hand.app.sleep();
    hand.restart();
    let home = hand.picture();
    hand.app.go_on(now);
    assert!(hand.picture() == home, "it was closed");
}

#[test]
fn vid_can_start_by_itself() {
    let mut hand = Hand::with("alone", std::env::temp_dir().join("vid-no-books"));
    hand.tap(Settings);
    assert!(!hand.sees(Alone), "this machine cannot do it");
    // A script that leaves a sign, and fails when it is told to.
    let sign = hand.folder.join("sign");
    let text = format!(
        "[ $1 = on ] || exit 1\n[ -e '{0}-no' ] && {{ echo 'Please charge it.'; exit 1; }}\n: > '{0}'; echo done",
        sign.display()
    );
    std::fs::write(hand.folder.join("vid-install.sh"), text).unwrap();
    hand.restart();
    hand.tap(Settings);
    hand.keep("alone-off");
    let off = hand.picture();
    hand.tap(Alone);
    hand.keep("alone-ask");
    hand.tap(Close);
    assert!(!sign.exists() && hand.picture() == off);
    // What the script says is shown, and it stays off.
    std::fs::write(hand.folder.join("sign-no"), "").unwrap();
    hand.tap(Alone);
    hand.tap(TurnAlone);
    hand.wait(1500);
    hand.keep("alone-failed");
    assert!(!sign.exists() && hand.sees(Close) && !hand.sees(Restart));
    hand.tap(Close);
    std::fs::remove_file(hand.folder.join("sign-no")).unwrap();
    hand.tap(Alone);
    hand.tap(TurnAlone);
    hand.wait(1500);
    hand.keep("alone-done");
    assert!(sign.exists() && hand.sees(Restart));
    hand.tap(Close);
    // From now on it is no setting any more.
    hand.keep("alone-on");
    assert!(hand.picture() != off && !hand.sees(Alone));
    hand.restart();
    hand.tap(Settings);
    assert!(!hand.sees(Alone));
}

/// What the LocalSend app does. Returns the status and the answer.
fn send(port: u16, path: &str, body: &[u8]) -> (String, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head = format!("POST /api/localsend/v2/{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(&[head.as_bytes(), body].concat()).unwrap();
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text);
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or_default();
    (head.get(9..12).unwrap_or_default().to_owned(), body.to_owned())
}

#[test]
fn books_and_articles_come_from_a_phone() {
    use vid_sync::json::Json;
    let Some(mut hand) = Hand::new("receive") else { return };
    // New ones go into a folder of their own.
    hand.books = hand.folder.join("books");
    std::fs::create_dir_all(&hand.books).unwrap();
    hand.restart();
    if vid_sync::nearby::own_address().is_none() {
        return;
    }
    hand.tap(Library);
    hand.tap(Import);
    hand.keep("receive-import");
    hand.tap(Receive);
    hand.keep("receive-waiting");
    assert!(hand.app.receives());
    let waiting = hand.picture();
    let port = hand.app.receive_port().unwrap();
    let book = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks/kanyasulkam-telugu.epub"))
        .unwrap();
    let page = b"# A walk in Hyderabad\n\nIt was early.";
    let offer = |more: &str| {
        format!(
            r#"{{"info":{{"alias":"Fast Mango"}},"files":{{"a":{{"fileName":"Kanyasulkam.epub","size":{}}},"b":{{"fileName":"walk.md","size":{}}}{more}}}}}"#,
            book.len(),
            page.len()
        )
    };
    let ask = |hand: &mut Hand, text: String, answer: Action| {
        let sender = std::thread::spawn(move || send(port, "prepare-upload", text.as_bytes()));
        for _ in 0..100 {
            hand.wait(20);
            if hand.sees(answer) {
                break;
            }
        }
        sender
    };
    let many: String = (0..9).map(|i| format!(r#","{i}":{{"fileName":"holiday {i}.mp3","size":5}}"#)).collect();
    let sender = ask(&mut hand, offer(&many), Take(false));
    hand.keep("receive-asked");
    hand.tap(Take(false));
    assert_eq!(sender.join().unwrap().0, "403");
    hand.wait(100);
    assert!(hand.picture() == waiting);

    let sender = ask(&mut hand, offer(""), Take(true));
    hand.tap(Take(true));
    let (status, answer) = sender.join().unwrap();
    assert_eq!(status, "200");
    let json = Json::read(&answer).unwrap();
    let word = |path: &str| json.go(path).and_then(Json::words).unwrap();
    let address =
        |id: &str| format!("upload?sessionId={}&fileId={id}&token={}", word("sessionId"), word(&format!("files.{id}")));
    hand.wait(100);
    hand.keep("receive-coming");
    assert!(hand.sees(StopReceiving));
    // It goes on while the reader is elsewhere.
    hand.tap(Library);
    assert!(hand.app.receives());
    assert_eq!(send(port, &address("a"), &book).0, "200");
    assert_eq!(send(port, &address("b"), page).0, "200");
    hand.wait(300);
    assert!(hand.sees(Open(0)));
    assert!(!hand.app.receives(), "nobody can send anything when the reader does not look");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
    hand.tap(Import);
    hand.tap(Receive);
    hand.keep("receive-here");
    // The article came last.
    hand.tap(Arrived(0));
    hand.keep("receive-article");
    assert!(hand.sees(Menu) || hand.sees(NextPage) || hand.app.doing() == "page");
    hand.wait(100);
    assert!(!hand.app.receives());
}

#[test]
fn receiving_ends_with_sleep() {
    let mut hand = Hand::with("receive-sleep", std::env::temp_dir().join("vid-no-books"));
    if vid_sync::nearby::own_address().is_none() {
        return;
    }
    hand.tap(Library);
    hand.tap(Import);
    hand.tap(Receive);
    assert!(hand.app.receives());
    hand.app.sleep();
    assert!(!hand.app.receives());
    hand.app.wake();
    assert!(hand.app.receives());
    hand.tap(Import);
    hand.wait(50);
    assert!(!hand.app.receives());
}

#[test]
fn the_theme_changes_everything_and_is_kept() {
    // The clock in Settings has to be the same at the end.
    while std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() % 60 > 50 {
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut hand = Hand::with("dark", std::env::temp_dir().join("vid-no-books"));
    // How bright the screen is, from 0 to 255.
    let bright = |hand: &Hand| {
        let seen = hand.app.picture().seen();
        seen.iter().map(|&dot| u64::from(dot)).sum::<u64>() / seen.len() as u64
    };
    hand.tap(Settings);
    let light = hand.picture();
    assert!(bright(&hand) > 200);
    hand.tap(Dark(true));
    for place in [Library, Home, Settings] {
        hand.tap(place);
        assert!(bright(&hand) < 55, "{place:?} is not dark");
    }
    hand.restart();
    assert!(bright(&hand) < 55, "the theme was forgotten");
    // The panel from the top changes it too, and stays open meanwhile.
    hand.app.touch(Touch::Down { x: 500, y: 10 }, hand.now);
    hand.app.touch(Touch::Move { x: 500, y: 300 }, hand.now);
    hand.app.touch(Touch::Up { x: 500, y: 300 }, hand.now);
    hand.tap(Dark(false));
    assert!(hand.sees(Dark(true)) && bright(&hand) > 200);
    hand.tap(Panel(false));
    hand.tap(Settings);
    assert!(hand.picture() == light);
}

#[test]
fn the_light_follows_a_finger_on_its_bar() {
    let mut hand = Hand::with("light", std::env::temp_dir().join("vid-no-books"));
    let light = |hand: &Hand| hand.app.light().unwrap().level;
    // In Settings, and in the panel from the top.
    for panel in [false, true] {
        hand.tap(Settings);
        if panel {
            hand.app.touch(Touch::Down { x: 536, y: 10 }, hand.now);
            hand.app.touch(Touch::Up { x: 536, y: 400 }, hand.now);
        }
        assert_eq!(hand.sees(Panel(false)), panel);
        let changed = hand.app.touch(Touch::Down { x: 100, y: 200 }, hand.now);
        assert!(light(&hand) == 0 && changed == panel, "the light answers to the finger at once");
        let mut seen = vec![0];
        for x in (100..1000).step_by(6) {
            let changed = hand.app.touch(Touch::Move { x, y: 200 + x / 3 }, hand.now);
            assert!(hand.app.moving() && changed == (light(&hand) != *seen.last().unwrap()));
            if changed {
                seen.push(light(&hand));
            }
        }
        assert_eq!(seen, (0..=24).collect::<Vec<_>>());
        hand.app.touch(Touch::Up { x: 1000, y: 700 }, hand.now);
        assert!(light(&hand) == 24 && !hand.app.moving() && hand.app.doing() == "settings");
        assert_eq!(hand.sees(Panel(false)), panel, "the panel stays while the light is changed");
        // A tap in the middle.
        hand.at(536, 200);
        assert_eq!(light(&hand), 7);
        hand.keep(if panel { "light-panel" } else { "light-settings" });
        if !panel {
            hand.at(120, 200);
            assert_eq!(light(&hand), 0);
            hand.at(536, 200);
        }
    }
}

#[test]
fn the_time_zone_moves_the_clock() {
    let mut hand = Hand::with("zone", std::env::temp_dir().join("vid-no-books"));
    hand.tap(Settings);
    hand.tap(Group(vid::settings::Group::Time));
    let before = hand.picture();
    hand.tap(Zone(1));
    let later = hand.picture();
    assert!(later != before);
    hand.restart();
    hand.tap(Settings);
    hand.tap(Group(vid::settings::Group::Time));
    assert!(hand.picture() == later);
    for _ in 0..50 {
        hand.tap(Zone(-1));
    }
}

#[test]
fn links_in_a_book_lead_to_their_page_and_back() {
    let Some(mut hand) = Hand::new("links") else { return };
    let links = |hand: &Hand| {
        let all = hand.app.areas().iter().filter_map(|(_, action)| if let Link(i) = action { Some(*i) } else { None });
        all.max().map_or(0, |most| most + 1)
    };
    // The book's own contents, as links.
    hand.open("war");
    while links(&hand) < 8 {
        hand.tap(NextPage);
    }
    hand.keep("links-contents");
    let contents = hand.picture();
    hand.tap(Link(6));
    hand.keep("links-there");
    let there = hand.picture();
    assert!(there != contents && hand.sees(LinkBack));
    // Reading on for a while means that nobody wants to go back.
    for left in [true, true, true, false] {
        hand.tap(NextPage);
        assert_eq!(hand.sees(LinkBack), left);
    }
    (0..4).for_each(|_| hand.tap(PageBack));
    hand.tap(Menu);
    hand.tap(Home);
}

/// An EPUB of these chapters, each a file of its own. It is a ZIP file without
/// compression, whose check sums the engine does not ask for.
fn write_book(path: &Path, chapters: &[(&str, String)]) {
    let list = |line: &dyn Fn(&str) -> String| chapters.iter().map(|(name, _)| line(name)).collect::<String>();
    let items = list(&|name| format!("<item id='{name}' href='{name}.xhtml' media-type='application/xhtml+xml'/>"));
    let spine = list(&|name| format!("<itemref idref='{name}'/>"));
    let mut files = vec![
        ("mimetype".to_owned(), "application/epub+zip".to_owned()),
        (
            "META-INF/container.xml".into(),
            "<container><rootfiles><rootfile full-path='book/book.opf'/></rootfiles></container>".into(),
        ),
        (
            "book/book.opf".into(),
            format!(
                "<package version='2.0'><metadata><title>Notes</title></metadata><manifest>{items}</manifest><spine>{spine}</spine></package>"
            ),
        ),
    ];
    for (name, text) in chapters {
        files.push((
            format!("book/{name}.xhtml"),
            format!("<html><head><title>x</title></head><body>{text}</body></html>"),
        ));
    }
    let (mut zip, mut ends) = (Vec::new(), Vec::new());
    for (name, text) in &files {
        let size = (text.len() as u32).to_le_bytes();
        let sizes = [&[0; 4][..], &size, &size, &(name.len() as u16).to_le_bytes(), &[0; 2]].concat();
        let start = [&b"PK\x03\x04\x0a\0\0\0\0\0\0\0\0\0"[..], &sizes, name.as_bytes(), text.as_bytes()].concat();
        let at = (zip.len() as u32).to_le_bytes();
        ends.extend([&b"PK\x01\x02\x0a\0\x0a\0\0\0\0\0\0\0\0\0"[..], &sizes, &[0; 10], &at, name.as_bytes()].concat());
        zip.extend(start);
    }
    let (at, size, count) =
        ((zip.len() as u32).to_le_bytes(), (ends.len() as u32).to_le_bytes(), (files.len() as u16).to_le_bytes());
    zip.extend([&ends[..], b"PK\x05\x06\0\0\0\0", &count, &count, &size, &at, &[0; 2]].concat());
    std::fs::write(path, zip).unwrap();
}

#[test]
fn the_number_of_a_note_leads_to_the_note() {
    let books = std::env::temp_dir().join(format!("vid-app-noted-{}", std::process::id()));
    std::fs::create_dir_all(&books).unwrap();
    let story: String = (1..=40)
        .map(|i| {
            let note = format!("<a id='from{i}' href='notes.xhtml#note{i}'><sup>{i}</sup></a>");
            format!("<p>A sentence of the story that is long enough to fill about two lines of the page, with a note{note} in it.</p>")
        })
        .collect();
    let notes: String = (1..=40)
        .map(|i| format!("<p id='note{i}'><a href='story.xhtml#from{i}'>{i}</a>. What there is to say about sentence {i}, at some length, so that it goes on over the end of the line.</p>"))
        .collect();
    let between =
        |i: i32| format!("<h1>Part {i}</h1>{}", "<p>Something else happens here for quite a while.</p>".repeat(60));
    let chapters =
        [("story", story), ("two", between(2)), ("three", between(3)), ("notes", format!("<h1>Notes</h1>{notes}"))];
    write_book(&books.join("noted.epub"), &chapters);
    let mut hand = Hand::with("notes-in-a-book", books.clone());
    hand.tap(Open(0));
    hand.tap(NextPage);
    hand.wait(300);
    let number = hand.picture();
    hand.keep("links-note");
    let small = hand.app.areas().iter().rev().find(|(_, action)| *action == Link(3)).unwrap().0;
    assert!(small.w < 60 && small.h < 60, "the number itself is small: {small:?}");
    // A finger that lands beside it, on the paper, still means the note.
    let started = Instant::now();
    hand.at(small.x + small.w + 14, small.y + small.h / 2);
    while hand.app.late() {
        hand.wait(20);
    }
    assert!(started.elapsed() < Duration::from_millis(800), "a note took {:?}", started.elapsed());
    hand.keep("links-note-there");
    let there = hand.picture();
    assert!(hand.sees(LinkBack) && there != number);
    assert!(!hand.app.late());
    // A bar beside the note says which one it is: the margin is empty everywhere else.
    let bars: Vec<usize> = (100..1300).filter(|y| there[y * 1072 + 50] == 0).collect();
    assert!((30..70).contains(&bars.len()) && bars[bars.len() - 1] - bars[0] < 70, "{} rows of bars", bars.len());
    hand.tap(LinkBack);
    assert!(!hand.sees(LinkBack) && hand.picture() == number);
    // The other way back is the note's own link, and it can be gone back from as well.
    hand.tap(Link(3));
    hand.tap(NextPage);
    hand.tap(PageBack);
    hand.tap(Link(0));
    assert!(hand.sees(LinkBack));
    hand.tap(LinkBack);
    hand.tap(LinkBack);
    assert!(!hand.sees(LinkBack) && hand.picture() == number);
    // Swiping over a link turns the page.
    hand.app.touch(Touch::Down { x: small.x + 4, y: small.y + 4 }, hand.now);
    hand.app.touch(Touch::Up { x: small.x - 300, y: small.y + 4 }, hand.now);
    hand.wait(300);
    assert!(hand.picture() != number && !hand.sees(LinkBack));
    drop(hand);
    std::fs::remove_dir_all(books).unwrap();
}

#[test]
fn telugu_words_can_be_highlighted() {
    let Some(mut hand) = Hand::new("telugu") else { return };
    hand.open("kanya");
    hand.tap(Menu);
    hand.tap(Seek);
    hand.tap(Menu);
    hand.tap(NextPage);
    hand.count();
    let plain = hand.picture();
    hand.app.touch(Touch::Down { x: 200, y: 420 }, hand.now);
    hand.wait(600);
    hand.app.touch(Touch::Up { x: 200, y: 420 }, hand.now);
    hand.tap(Keep);
    let marked = hand.picture();
    // One word, not the whole line: some pixels changed, in a small area.
    let changed: Vec<usize> = (0..plain.len()).filter(|&at| plain[at] != marked[at]).collect();
    let across = changed.iter().map(|at| at % 1072);
    let (left, right) = (across.clone().min().unwrap(), across.max().unwrap());
    assert!(left <= 200 && right >= 200 && right - left < 500, "marked from {left} to {right}");
    hand.restart();
    hand.tap(Library);
    hand.tap(Notes);
    hand.tap(Note(0));
    hand.count();
    assert!(hand.picture() == marked);
    if let Ok(folder) = std::env::var("VID_PICTURES") {
        let mut file = b"P5 1072 1448 255\n".to_vec();
        file.extend(&marked);
        std::fs::write(Path::new(&folder).join("telugu-highlight.pgm"), file).unwrap();
    }
}

#[test]
fn searching_a_book_leads_to_the_words() {
    let Some(mut hand) = Hand::new("find") else { return };
    for (name, typed) in [("peace", "prince vasili"), ("kanya", "girisam")] {
        hand.open(name);
        hand.tap(Menu);
        hand.tap(Find);
        hand.write(typed);
        hand.tap(Done);
        hand.wait(1500);
        for line in 0..5 {
            assert!(hand.sees(Line(line)), "{name} has fewer than {line}");
        }
        hand.tap(Line(3));
        let found = hand.picture();
        hand.tap(NextPage);
        hand.tap(PageBack);
        assert!(hand.picture() != found, "the words were not underlined");
        hand.tap(Menu);
        hand.tap(Home);
    }
}

#[test]
fn the_whole_book_can_be_read_to_the_end() {
    let Some(mut hand) = Hand::new("end") else { return };
    hand.open("kanya");
    let mut pages = 0;
    while !hand.sees(Close) {
        hand.tap(NextPage);
        pages += 1;
        assert!(pages < 2000);
    }
    assert!(pages > 60, "only {pages} pages");
    hand.tap(Close);
    hand.tap(Menu);
    hand.tap(Home);
    assert!(hand.sees(Library));
}

#[test]
fn broken_and_missing_books_say_so() {
    let books = std::env::temp_dir().join(format!("vid-app-broken-books-{}", std::process::id()));
    std::fs::create_dir_all(books.join("inside")).unwrap();
    std::fs::write(books.join("inside/broken_book.epub"), "not a book").unwrap();
    std::fs::write(books.join("letter.txt"), "Hello there.\n\nThis is a short letter.").unwrap();
    std::fs::write(books.join("photo.jpg"), "ignored").unwrap();
    let mut hand = Hand::with("broken", books.clone());
    hand.open("broken");
    assert!(hand.sees(Close), "no message");
    hand.tap(Close);
    hand.tap(Leave);
    hand.tap(Home);
    hand.open("letter");
    hand.tap(NextPage);
    assert!(hand.sees(Close), "a one-page book should end at once");
    hand.tap(Close);
    hand.app.touch(Touch::Down { x: 120, y: 95 }, hand.now);
    hand.wait(600);
    hand.app.touch(Touch::Up { x: 120, y: 95 }, hand.now);
    std::fs::remove_file(books.join("letter.txt")).unwrap();
    hand.restart();
    hand.tap(Library);
    hand.tap(Notes);
    hand.tap(Note(0));
    assert!(hand.sees(Close), "the note's book is gone, and nothing says so");
    std::fs::remove_dir_all(books).unwrap();
}

#[test]
fn random_taps_never_break_it() {
    let Some(mut hand) = Hand::new("random") else { return };
    let mut seed = 20261225u64;
    let mut next = |most: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % most) as i32
    };
    for _ in 0..1500 {
        let (x, y) = (next(1072), next(1448));
        match next(12) {
            0 => {
                hand.app.touch(Touch::Down { x, y }, hand.now);
                hand.now += Duration::from_millis(600);
                hand.app.tick(hand.now);
                hand.app.touch(Touch::Move { x: next(1072), y: next(1448) }, hand.now);
                hand.app.touch(Touch::Up { x: next(1072), y: next(1448) }, hand.now);
            }
            _ => hand.at(x, y),
        }
        assert!(!hand.app.areas().is_empty());
    }
}
