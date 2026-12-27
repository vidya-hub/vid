//! Arranges Home and pinches pages, through touches only. With VID_PICTURES set
//! to a folder, pictures of the screens are saved there.

mod copies;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::home::{Kind, Tap::*};
use vid::ui::Action::{self, Arrange, Home, Menu, Open, Settings};
use vid::ui::{EDGE, HEIGHT, WIDTH};
use vid_gfx::Rect;
use vid_hal::touch::Touch;

struct Hand {
    app: App,
    folder: PathBuf,
    now: Instant,
    /// It can reach the internet, and others can send files to it.
    online: bool,
}

/// The middle of a cell of the grid.
fn cell(column: i32, row: i32) -> (i32, i32) {
    (EDGE + column * 243 + 99, 140 + row * 239 + 101)
}

impl Hand {
    /// A Kindle with the test books, and some articles.
    fn new(name: &str) -> Option<Hand> {
        let folder = std::env::temp_dir().join(format!("vid-home-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let books = copies::test_books(&folder)?;
        for part in ["articles", "data"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        for (i, title) in
            ["Why paper feels calm", "A garden in winter", "Notes on slow software", "The last tram", "Bread"]
                .into_iter()
                .enumerate()
        {
            let words = format!("The opening words of article {i} are here to be read. ").repeat(60);
            std::fs::write(folder.join(format!("articles/{title}.md")), format!("# {title}\n\n{words}")).unwrap();
        }
        let now = Instant::now();
        let mut hand = Hand { app: App::new(setup(&books, &folder), now).unwrap(), folder, now, online: false };
        hand.wait(1800);
        Some(hand)
    }

    fn restart(&mut self) {
        let mut setup = setup(&self.folder.join("copies"), &self.folder);
        if self.online {
            setup.web = vid_sync::Web::new("/usr/bin/false".into(), None, |_| {});
            setup.receive = Some(vid::receive::Door { name: "vid Kindle", port: 0, open: |_| Ok(()) });
        }
        self.app = App::new(setup, self.now).unwrap();
        self.wait(100);
    }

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

    /// The same without really waiting, for what only looks at the clock.
    fn later(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.app.tick(self.now);
    }

    fn touch(&mut self, touch: Touch) -> bool {
        self.app.touch(touch, self.now)
    }

    fn at(&mut self, (x, y): (i32, i32)) {
        self.touch(Touch::Down { x, y });
        self.touch(Touch::Up { x, y });
        self.app.tick(self.now);
    }

    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on the screen")).0;
        self.at((area.x + area.w / 2, area.y + area.h / 2));
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    /// Drags in steps, as a finger does.
    fn drag(&mut self, from: (i32, i32), to: (i32, i32), picture: Option<&str>) {
        self.touch(Touch::Down { x: from.0, y: from.1 });
        for step in 1..=10 {
            self.touch(Touch::Move {
                x: from.0 + (to.0 - from.0) * step / 10,
                y: from.1 + (to.1 - from.1) * step / 10,
            });
        }
        if let Some(name) = picture {
            assert!(self.app.moving(), "dragging is shown quickly");
            self.picture(name);
        }
        self.touch(Touch::Up { x: to.0, y: to.1 });
        self.app.tick(self.now);
        // A slow computer may still be drawing the part of a scan that was asked for.
        for _ in 0..50 {
            if self.app.moving() {
                self.wait(20);
            }
        }
        assert!(!self.app.moving());
    }

    fn pinch(&mut self, from: i32, to: i32, at: (i32, i32), picture: Option<&str>) {
        self.touch(Touch::Down { x: at.0 - from / 2, y: at.1 });
        for step in 0..=8 {
            self.touch(Touch::Pinch { apart: from + (to - from) * step / 8, x: at.0, y: at.1 });
        }
        assert!(self.app.moving());
        if let Some(name) = picture {
            self.picture(name);
        }
        self.touch(Touch::PinchEnd);
        self.wait(800);
    }

    fn pinch_home(&mut self) {
        for apart in [900, 500, 300] {
            self.touch(Touch::Pinch { apart, x: 500, y: 700 });
        }
        self.touch(Touch::PinchEnd);
    }

    fn pixels(&self) -> Vec<u8> {
        self.app.picture().pixels.clone()
    }

    fn picture(&self, name: &str) {
        if let Some(folder) = std::env::var_os("VID_PICTURES") {
            let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
            file.extend(&self.app.picture().seen());
            std::fs::write(PathBuf::from(folder).join(format!("home-{name}.pgm")), file).unwrap();
        }
    }

    fn kept(&self) -> String {
        std::fs::read_to_string(self.folder.join("data/vid-home.json")).unwrap()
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
        articles: folder.join("articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.join("data"),
        cache: folder.join("cache"),
        own: Vec::new(),
        disk: |_| None,
        battery: 80,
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
fn home_is_arranged_by_dragging() {
    let Some(mut hand) = Hand::new("arranged") else { return };
    hand.picture("usual");
    // The bar leads from every main screen to every other.
    for (to, name) in [(Action::Library, "library"), (Action::Tools, "tools"), (Settings, "settings"), (Home, "home")] {
        hand.tap(to);
        assert_eq!(hand.app.doing(), name);
        hand.picture(&format!("bar-{name}"));
        for place in [Home, Action::Library, Action::Tools, Settings] {
            assert!(hand.sees(place), "no way from {name} to {place:?}");
        }
    }
    hand.tap(Action::Library);
    hand.tap(Action::Articles);
    hand.picture("bar-articles");
    hand.tap(Home);
    hand.tap(Action::Library);
    assert_eq!(hand.app.doing(), "articles", "the bar leads to the part that was shown last");
    hand.tap(Action::Books);
    hand.tap(Action::Search);
    hand.picture("bar-typing");
    assert!(!hand.sees(Settings), "the keyboard is there");
    hand.tap(Action::Leave);
    hand.tap(Home);
    // Two fingers moving together do the same as holding one.
    hand.pinch_home();
    assert_eq!(hand.app.doing(), "arrange");
    hand.tap(Arrange(Cancel));
    assert_eq!(hand.app.doing(), "home", "nothing has changed, so nothing is asked");
    // Holding a finger on the covers picks them up, and it can go on dragging.
    let (x, y) = cell(1, 3);
    hand.touch(Touch::Down { x, y });
    hand.later(600);
    assert_eq!(hand.app.doing(), "arrange");
    hand.picture("arrange");
    let (x, y) = cell(1, 0);
    hand.touch(Touch::Move { x, y });
    hand.picture("drag");
    hand.touch(Touch::Up { x, y });
    hand.app.tick(hand.now);

    // The book makes way, and gets smaller by its corner.
    hand.at(cell(1, 3));
    let corner = (EDGE + 940, 140 + 5 * 239 - 24);
    hand.drag(corner, (corner.0 - 486, corner.1 - 239), Some("resize"));

    // Then other widgets take the room.
    hand.tap(Arrange(Add(Kind::Widgets)));
    hand.picture("library");
    let first = hand.app.areas().iter().filter(|(_, action)| matches!(action, Arrange(Put(_)))).count();
    assert_eq!(first, 4);
    hand.tap(Arrange(Put(2)));
    hand.tap(Arrange(Add(Kind::Widgets)));
    hand.tap(Arrange(Add(Kind::Articles)));
    hand.picture("library-articles");
    hand.tap(Arrange(Put(0)));
    hand.picture("added");
    // Going back to the usual Home is one step, and so is undoing it.
    hand.at((20, 700));
    let arranged = hand.pixels();
    hand.tap(Arrange(Add(Kind::Widgets)));
    hand.tap(Arrange(Reset));
    hand.picture("reset");
    hand.tap(Arrange(Undo));
    assert!(hand.pixels() == arranged);
    hand.tap(Arrange(Cancel));
    hand.picture("leaving");
    hand.tap(Arrange(Back));
    hand.tap(Arrange(Save));
    hand.app.tick(hand.now);
    assert_eq!(hand.app.doing(), "home");
    hand.picture("arranged");
    for part in [
        "\"show\":\"book\",\"of\":\"\",\"column\":0,\"row\":2,\"columns\":2,\"rows\":2",
        "\"show\":\"books\",\"of\":\"\",\"column\":0,\"row\":0,\"columns\":4,\"rows\":2",
    ] {
        assert!(hand.kept().contains(part), "{}", hand.kept());
    }
    // Books that were never opened go by their names once those are known.
    hand.restart();
    let before = hand.pixels();
    hand.restart();
    assert!(hand.pixels() == before, "it is the same after a restart");
}

#[test]
fn widgets_are_used_where_they_are() {
    let Some(mut hand) = Hand::new("used") else { return };
    let part = |show: &str, of: &str, at: [i32; 4]| {
        format!(
            "{{\"show\":\"{show}\",\"of\":\"{of}\",\"column\":{},\"row\":{},\"columns\":{},\"rows\":{}}}",
            at[0], at[1], at[2], at[3]
        )
    };
    let homes = [
        (
            "one",
            vec![
                part("article-list", "", [0, 0, 4, 2]),
                part("articles", "", [0, 2, 4, 2]),
                part("one-book", "war-and-peace.epub", [0, 4, 2, 1]),
                part("day", "", [2, 4, 2, 1]),
            ],
        ),
        (
            "two",
            vec![
                part("books", "", [0, 0, 4, 2]),
                part("article-list", "", [0, 2, 2, 2]),
                part("one-book", "alice-scan.pdf", [2, 2, 2, 1]),
                part("day", "", [2, 3, 2, 1]),
                part("highlights", "", [0, 4, 4, 1]),
            ],
        ),
        (
            "three",
            vec![
                part("book-list", "", [0, 0, 4, 2]),
                part("next", "", [0, 2, 2, 2]),
                part("articles", "", [2, 2, 2, 3]),
                part("one-article", "The last tram.md", [0, 4, 2, 1]),
            ],
        ),
        (
            "four",
            vec![
                part("articles", "", [0, 0, 2, 3]),
                part("books", "", [2, 0, 2, 3]),
                part("next", "", [0, 3, 2, 1]),
                part("one-article", "Bread.md", [2, 3, 2, 1]),
                part("one-book", "alice-scan.pdf", [0, 4, 2, 1]),
                part("book", "", [2, 4, 1, 1]),
                part("day", "", [3, 4, 1, 1]),
            ],
        ),
    ];
    let file = hand.folder.join("data/vid-home.json");
    for (name, parts) in homes {
        std::fs::write(&file, format!("{{\"vid\":1,\"widgets\":[{}]}}", parts.join(","))).unwrap();
        hand.restart();
        hand.picture(name);
        for (area, action) in hand.app.areas() {
            let inside = area.x >= 0 && area.y >= 0 && area.right() <= WIDTH && area.bottom() <= HEIGHT;
            assert!(inside && area.w >= 90 && area.h >= 90, "{name}: {action:?} is hard to hit: {area:?}");
        }
        if name != "one" {
            continue;
        }
        // See the other articles by a push, and come back.
        let before = hand.pixels();
        let (from, to) = (cell(3, 0), cell(1, 0));
        let started = Instant::now();
        hand.drag(from, to, None);
        println!("to the next page of a widget: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        hand.picture("flipped");
        let flipped = hand.pixels();
        assert!(flipped != before, "a push shows the next page");
        assert!(flipped[WIDTH as usize * 600..] == before[WIDTH as usize * 600..], "and only of that widget");
        // Drawing it alone comes to the same as drawing everything.
        hand.tap(Settings);
        let started = Instant::now();
        hand.tap(Home);
        println!("all of Home: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        assert!(hand.pixels() == flipped);
        hand.drag(to, from, None);
        assert!(hand.pixels() == before);
        // A push the other way has nothing to show, and opens nothing.
        hand.drag(to, from, None);
        assert_eq!(hand.app.doing(), "home");
        let started = Instant::now();
        hand.at(cell(3, 0));
        println!("opening an article from Home: {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(hand.app.doing(), "page");
    }
}

/// How many dots are below a widget, and which one is full.
fn dots(seen: &[u8], (x, w): (i32, i32), bottom: i32) -> (usize, Vec<usize>) {
    let dark = |x: i32| seen[((bottom - 7) * WIDTH + x) as usize] < 60;
    // Along their middle, the line of an empty one is met twice, and a full one is dark all through.
    let mut runs: Vec<(i32, i32)> = Vec::new();
    for x in x..x + w {
        match runs.last_mut() {
            Some((_, end)) if dark(x) && *end == x => *end += 1,
            _ if dark(x) => runs.push((x, x + 1)),
            _ => {}
        }
    }
    let (mut count, mut full, mut half) = (0, Vec::new(), false);
    for (from, end) in runs {
        if end - from >= 8 {
            full.push(count);
            count += 1;
        } else {
            half = !half;
            count += usize::from(!half);
        }
    }
    (count, full)
}

/// The books a widget shows, by their numbers.
fn shown(hand: &Hand, area: Rect) -> Vec<usize> {
    let inside = |area: Rect, at: Rect| area.contains(at.x + at.w / 2, at.y + at.h / 2);
    let books = hand.app.areas().iter().filter(|(at, _)| inside(area, *at));
    books.filter_map(|(_, action)| if let Open(i) = action { Some(*i) } else { None }).collect()
}

/// Goes through all pages of a row of books and back. What is marked must be what is shown.
fn walk(hand: &mut Hand, area: Rect, others: usize, name: &str) {
    // Slow enough for a push, and inside of the widget however small it is.
    let y = area.y + 90;
    let (right, left) = ((area.right() - 12, y), (area.x + 12, y));
    let look = |hand: &Hand| dots(&hand.pixels(), (area.x, area.w), area.bottom());
    let all = shown(hand, area).len();
    let mut last = shown(hand, area);
    assert_eq!(last[0], others, "{name} does not begin with the first book");
    let pages = (BOOKS - others).div_ceil(all);
    let check = |hand: &Hand, page: usize| {
        let books = shown(hand, area);
        assert_eq!((books[0] - others) / all, page, "{name}: {books:?}");
        if pages > 1 {
            assert_eq!(look(hand), (pages, vec![page]), "{name}: the dot is not at {books:?}");
        }
    };
    check(hand, 0);
    let mut page = 0;
    loop {
        hand.drag(right, left, None);
        let now = shown(hand, area);
        if now == last {
            break;
        }
        (page, last) = (page + 1, now);
        check(hand, page);
        if page == 2 {
            hand.picture(&format!("dots-{name}"));
        }
    }
    assert_eq!(pages, page + 1, "{name} has pages nobody can reach");
    assert_eq!(last.last(), Some(&(BOOKS - 1)), "{name} does not end with the last book");
    for page in (0..page).rev() {
        hand.drag(left, right, None);
        check(hand, page);
    }
}

const BOOKS: usize = 12;

#[test]
fn the_full_dot_is_the_page_that_is_shown() {
    let Some(mut hand) = Hand::new("dots") else { return };
    for i in 3..BOOKS {
        std::fs::write(hand.folder.join(format!("copies/Book {i:02}.txt")), "A few words.").unwrap();
    }
    hand.restart();
    hand.wait(600);
    let file = hand.folder.join("data/vid-home.json");
    let part = |show: &str, [x, y, w, h]: [i32; 4]| {
        format!("{{\"show\":\"{show}\",\"of\":\"\",\"column\":{x},\"row\":{y},\"columns\":{w},\"rows\":{h}}}")
    };
    let cells = |[x, y, w, h]: [i32; 4]| Rect::new(EDGE + x * 243, 140 + y * 239, w * 243 - 44, h * 239 - 36);
    for w in 1..=4 {
        for h in 1..=4 {
            // Against the right side. With a widget for the current book, the others begin after it.
            for (others, y) in [(0, 0), (1, 1)] {
                let place = [4 - w, y, w, h];
                let mut parts = vec![part("books", place)];
                if others == 1 {
                    parts.push(part("book", [0, 0, 4, 1]));
                }
                std::fs::write(&file, format!("{{\"vid\":1,\"widgets\":[{}]}}", parts.join(","))).unwrap();
                hand.restart();
                walk(&mut hand, cells(place), others, &format!("{w}x{h}-{others}"));
            }
        }
    }
    // Made smaller and larger again by its corner, while a later page is shown.
    std::fs::write(&file, format!("{{\"vid\":1,\"widgets\":[{}]}}", part("books", [0, 0, 4, 2]))).unwrap();
    hand.restart();
    for _ in 0..2 {
        hand.drag(cell(3, 0), cell(1, 0), None);
    }
    // Two columns are the least it can have.
    for (from, to) in [(4, 3), (3, 2), (2, 4), (4, 2), (2, 3)] {
        let (x, y) = cell(0, 0);
        hand.touch(Touch::Down { x, y });
        hand.later(600);
        hand.touch(Touch::Up { x, y });
        let corner = |w: i32| (EDGE + w * 243 - 44, 140 + 2 * 239 - 36);
        hand.drag(corner(from), corner(to), None);
        hand.tap(Arrange(Save));
        hand.picture(&format!("dots-from-{from}-to-{to}"));
        let area = cells([0, 0, to, 2]);
        let books = shown(&hand, area);
        let (pages, full) = dots(&hand.pixels(), (area.x, area.w), area.bottom());
        assert_eq!(pages, BOOKS.div_ceil(to as usize), "{from} to {to} columns, {books:?}");
        assert_eq!(full, [books[0] / to as usize], "{from} to {to} columns, {books:?}");
    }
}

#[test]
fn one_tile_brings_things_in() {
    let Some(mut hand) = Hand::new("add") else { return };
    // The usual Home is full, and still there is room for it.
    hand.online = true;
    hand.restart();
    hand.tap(Settings);
    hand.tap(Arrange(Start));
    hand.tap(Arrange(Add(Kind::Widgets)));
    hand.picture("add-library");
    hand.tap(Arrange(Put(0)));
    hand.picture("add-put");
    hand.tap(Arrange(Save));
    hand.picture("add");
    assert!(hand.kept().contains("\"show\":\"add\",\"of\":\"\",\"column\":0,\"row\":2,\"columns\":4,\"rows\":1"));
    // Whatever it opens leads back to Home.
    for (action, doing) in [(Action::Receive, "receive"), (Action::Folders, "folders")] {
        hand.tap(action);
        assert_eq!(hand.app.doing(), doing);
        hand.picture(&format!("add-{doing}"));
        let back = hand.app.areas().iter().find(|(area, _)| area.y == 0 && area.x == 0).unwrap().1;
        assert_eq!(back, Home);
        hand.tap(Home);
        assert_eq!(hand.app.doing(), "home");
    }
    // From the Library the same screen leads back to the Library's list.
    hand.tap(Action::Library);
    hand.tap(Action::Import);
    hand.tap(Action::Folders);
    assert!(hand.sees(Action::Import) && !hand.app.areas().iter().any(|(area, action)| area.y == 0 && *action == Home));
    hand.tap(Home);
    // Every size.
    for (name, w, h) in [("large", 4, 2), ("square", 2, 2), ("small", 2, 1), ("one", 1, 1)] {
        let widgets = format!(
            r#"{{"vid":1,"widgets":[{{"show":"add","of":"","column":0,"row":0,"columns":{w},"rows":{h}}},{{"show":"books","of":"","column":0,"row":3,"columns":4,"rows":2}}]}}"#
        );
        std::fs::write(hand.folder.join("data/vid-home.json"), widgets).unwrap();
        hand.restart();
        hand.picture(&format!("add-{name}"));
        assert!(hand.sees(Action::Receive), "{name}");
    }
}

#[test]
fn dragging_costs_the_same_however_full_home_is() {
    let Some(mut hand) = Hand::new("cost") else { return };
    hand.tap(Settings);
    hand.tap(Arrange(Start));
    let (x, y) = cell(1, 1);
    hand.touch(Touch::Down { x, y });
    hand.touch(Touch::Move { x, y: y + 60 });
    let started = Instant::now();
    let mut shown = 0;
    for step in 0..200 {
        shown += u32::from(hand.touch(Touch::Move { x, y: y + 60 + step * 4 }));
    }
    let each = started.elapsed() / shown;
    println!("one step of a drag: {:.2} ms, {shown} of 200 moves shown", each.as_secs_f64() * 1000.0);
    assert!(shown <= 4, "the picture only changes at another cell");
}

#[test]
fn a_pinch_changes_the_text_size() {
    let Some(mut hand) = Hand::new("text") else { return };
    let book = hand.app.areas().iter().filter(|(_, action)| matches!(action, Open(_))).count();
    assert_eq!(book, 3);
    hand.tap(Action::Library);
    let at = (0..3).find(|&i| {
        hand.tap(Open(i));
        hand.wait(300);
        hand.at((WIDTH / 2, 60));
        let text = hand.sees(Action::TextSize);
        hand.at((WIDTH / 2, 700));
        hand.at((WIDTH / 2, 60));
        hand.tap(Home);
        hand.tap(Action::Library);
        text
    });
    // The first is now the last one opened.
    assert!(at.is_some());
    hand.tap(Open(0));
    hand.wait(500);
    for _ in 0..3 {
        hand.at((WIDTH - 100, 900));
    }
    hand.count();
    let before = hand.pixels();
    hand.pinch(300, 460, (500, 700), Some("pinch-text"));
    let larger = hand.pixels();
    hand.picture("larger");
    assert!(before != larger, "the text is larger");
    assert_eq!(hand.app.doing(), "page", "and nothing else has happened");
    hand.pinch(460, 300, (500, 700), None);
    hand.count();
    assert!(hand.pixels() == before, "and back at the same place");
    // Two fingers that stay as they are change nothing.
    hand.pinch(400, 405, (500, 700), None);
    hand.count();
    assert!(hand.pixels() == before);
    // It can not get smaller than the smallest.
    hand.pinch(900, 80, (500, 700), None);
    hand.pinch(900, 80, (500, 700), None);
    assert_eq!(hand.app.doing(), "page");
}

#[test]
fn a_pinch_enlarges_a_fixed_page() {
    let Some(mut hand) = Hand::new("zoom") else { return };
    hand.tap(Action::Library);
    let scan = (0..3).find(|&i| {
        hand.tap(Open(i));
        hand.wait(300);
        hand.at((WIDTH / 2, 60));
        let fixed = !hand.sees(Action::TextSize);
        hand.tap(Menu);
        if !fixed {
            hand.at((WIDTH / 2, 60));
            hand.tap(Home);
            hand.tap(Action::Library);
        }
        fixed
    });
    assert!(scan.is_some());
    for _ in 0..6 {
        hand.at((WIDTH - 100, 900));
        hand.wait(200);
    }
    let whole = hand.pixels();
    hand.picture("page");
    hand.pinch(300, 600, (536, 500), Some("pinch-page"));
    let large = hand.pixels();
    hand.picture("zoomed");
    assert!(large != whole);
    // The middle of the fingers stays where it was: twice as large around it.
    let grey = |pixels: &[u8], x: i32, y: i32, size: i32| {
        let sum: u32 = (y..y + size)
            .flat_map(|y| (x..x + size).map(move |x| (x, y)))
            .map(|(x, y)| u32::from(pixels[(y * WIDTH + x) as usize]))
            .sum();
        sum as f32 / (size * size) as f32
    };
    let mut away = 0.0f32;
    for (dx, dy) in [(-100, -100), (0, -100), (-100, 0), (0, 0), (100, 50)] {
        away += (grey(&whole, 536 + dx, 500 + dy, 40) - grey(&large, 536 + 2 * dx, 500 + 2 * dy, 80)).abs();
    }
    assert!(away / 5.0 < 14.0, "the page jumped: {away}");
    // Pushing it about shows other parts of it, and never turns the page.
    hand.drag((600, 900), (400, 500), None);
    hand.wait(500);
    let pushed = hand.pixels();
    hand.picture("pushed");
    assert!(pushed != large);
    let same = |x: i32, y: i32| grey(&large, x + 200, y + 400, 60) - grey(&pushed, x, y, 60);
    assert!([(100, 300), (400, 300), (300, 600)].iter().all(|&(x, y)| same(x, y).abs() < 3.0));
    // The next page is as large, from its top.
    hand.at((WIDTH - 100, 900));
    hand.wait(600);
    hand.picture("next");
    assert!(hand.pixels() != pushed);
    hand.at((40, 900));
    hand.wait(600);
    hand.pinch(600, 200, (536, 500), None);
    assert!(hand.pixels() == whole, "pinching it together shows the whole page again");
}

#[test]
fn random_fingers_break_nothing() {
    std::thread::scope(|scope| {
        for luck in 0..4_u64 {
            scope.spawn(move || {
                let Some(mut hand) = Hand::new(&format!("random-{luck}")) else { return };
                // Half of them have the tile that brings things in.
                hand.online = luck % 2 == 0;
                if hand.online {
                    let tile =
                        r#"{"vid":1,"widgets":[{"show":"add","of":"","column":0,"row":0,"columns":4,"rows":2}]}"#;
                    std::fs::write(hand.folder.join("data/vid-home.json"), tile).unwrap();
                    hand.restart();
                }
                let mut seed = 5 + luck;
                let mut next = |most: i32| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    ((seed >> 33) % most as u64) as i32
                };
                let mut seen = std::collections::HashMap::new();
                for step in 0..700 {
                    let (x, y) = (next(WIDTH), next(HEIGHT));
                    match next(10) {
                        0 => {
                            hand.touch(Touch::Down { x, y });
                            hand.later(600);
                            let (x, y) = (next(WIDTH), next(HEIGHT));
                            hand.touch(Touch::Move { x, y });
                            hand.touch(Touch::Up { x, y });
                        }
                        1..=3 => {
                            hand.touch(Touch::Down { x, y });
                            let (x, y) = (next(WIDTH), next(HEIGHT));
                            hand.touch(Touch::Move { x, y });
                            // Sometimes another finger comes in between.
                            if next(3) == 0 {
                                hand.touch(Touch::Pinch { apart: next(1500), x, y });
                                hand.touch(Touch::Pinch { apart: next(1500), x, y });
                                hand.touch(Touch::PinchEnd);
                            } else {
                                hand.touch(Touch::Up { x, y });
                            }
                        }
                        _ => {
                            let areas = hand.app.areas();
                            let (area, _) = areas[next(areas.len() as i32) as usize];
                            hand.at((area.x + area.w / 2, area.y + area.h / 2));
                        }
                    }
                    hand.app.tick(hand.now);
                    *seen.entry(hand.app.doing()).or_insert(0) += 1;
                    // Reading, and other screens that are hard to leave, end here.
                    if step % 50 == 49 {
                        hand.app.sleep();
                        hand.app.wake();
                        hand.restart();
                        if next(3) > 0 {
                            hand.tap(Settings);
                            hand.tap(Arrange(Start));
                        }
                    }
                }
                assert!(seen["arrange"] > 40, "{seen:?}");
            });
        }
    });
}

#[test]
fn a_slow_tap_on_the_bar_is_still_a_tap() {
    let Some(mut hand) = Hand::new("slow-tap") else { return };
    let library = hand.app.areas().iter().find(|(_, action)| *action == Action::Library).unwrap().0;
    let (x, y) = (library.x + library.w / 2, library.y + library.h / 2);
    hand.touch(Touch::Down { x, y });
    hand.later(700);
    assert_eq!(hand.app.doing(), "home", "it was not meant to arrange anything");
    hand.touch(Touch::Up { x, y });
    assert_eq!(hand.app.doing(), "library");
}

#[test]
fn a_full_disk_is_said_once_and_nothing_is_lost() {
    let Some(mut hand) = Hand::new("full") else { return };
    // A folder where the new file should go is as good as a full disk.
    let blocked = hand.folder.join("data/vid-home.json-new");
    std::fs::create_dir(&blocked).unwrap();
    hand.tap(Settings);
    hand.tap(Arrange(Start));
    hand.at(cell(1, 3));
    hand.tap(Arrange(Remove));
    hand.tap(Arrange(Save));
    assert!(hand.sees(Action::Close), "nothing says that it could not be saved");
    hand.tap(Action::Close);
    for _ in 0..20 {
        hand.later(10_000);
        assert!(!hand.sees(Action::Close), "it is said again and again");
    }
    hand.tap(Action::Library);
    assert_eq!(hand.app.doing(), "library");
    // It is tried again, and works once there is room.
    std::fs::remove_dir(&blocked).unwrap();
    hand.later(60_000);
    assert!(!hand.kept().contains("\"books\""), "{}", hand.kept());
}

#[test]
fn everything_is_kept_before_it_sleeps() {
    let Some(mut hand) = Hand::new("sleeps") else { return };
    hand.tap(Settings);
    hand.tap(Arrange(Start));
    hand.at(cell(1, 3));
    hand.tap(Arrange(Remove));
    let save = hand.app.areas().iter().rev().find(|(_, action)| *action == Arrange(Save)).unwrap().0;
    let (x, y) = (save.x + 60, save.y + 60);
    hand.touch(Touch::Down { x, y });
    hand.touch(Touch::Up { x, y });
    // No time for anything else: a computer may take the drive now.
    hand.app.sleep();
    assert!(!hand.kept().contains("\"books\""), "{}", hand.kept());
}

#[test]
fn news_does_not_disturb_a_drag() {
    let Some(mut hand) = Hand::new("news") else { return };
    // One of the three books has text that can be made larger.
    let text = (0..3).any(|book| {
        hand.tap(Action::Library);
        hand.tap(Open(book));
        hand.wait(500);
        hand.at((WIDTH / 2, 60));
        let text = hand.sees(Action::TextSize);
        if !text {
            hand.tap(Home);
        }
        text
    });
    assert!(text);
    hand.tap(Action::TextSize);
    hand.tap(Home);
    hand.tap(Settings);
    hand.tap(Arrange(Start));
    let ((x, y), to) = (cell(1, 3), cell(1, 1));
    hand.touch(Touch::Down { x, y });
    hand.touch(Touch::Move { x: to.0, y: to.1 });
    let dragged = hand.pixels();
    // The page in its new size comes only now.
    std::thread::sleep(Duration::from_millis(1500));
    hand.later(450);
    assert!(hand.pixels() == dragged, "the dotted lines are gone");
    hand.touch(Touch::Up { x: to.0, y: to.1 });
    assert!(hand.pixels() != dragged);
}
