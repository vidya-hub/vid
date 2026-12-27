//! Uses vid as a reader would and keeps everything that is seen, for the short films
//! people see on GitHub: `vid-films <books> <articles> <output folder> <which film>`.
//! vid-tools/vid-draw-films.py makes the films of it. A phone, the internet and Wi-Fi
//! are only pretended, everything else is vid itself.

use std::fmt::Write as _;
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::home::{Kind, Tap::*};
use vid::screens::Light;
use vid::settings::Group;
use vid::ui::Action::{self, *};
use vid::ui::{EDGE, HEIGHT, WIDTH};
use vid_hal::touch::Touch;
use vid_sync::Web;
use vid_sync::update::{Source, Updater};

type Fine<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Film {
    app: App,
    folder: PathBuf,
    out: PathBuf,
    begun: Instant,
    now: Instant,
    seen: Vec<u8>,
    pictures: usize,
    /// What happened when: `picture <ms> <number>`, `finger <ms> <x> <y> <down>` and the like.
    said: String,
    finger: (i32, i32),
}

/// The middle of a cell of Home.
fn cell(column: i32, row: i32) -> (i32, i32) {
    (EDGE + column * 243 + 99, 140 + row * 239 + 101)
}

fn tool(path: &Path, text: &str) -> Fine<()> {
    std::fs::write(path, format!("#!/bin/sh\n{text}\n"))?;
    Command::new("/bin/chmod").arg("755").arg(path).status()?;
    Ok(())
}

fn run(program: &str, args: &[&str]) -> Fine<Vec<u8>> {
    let done = Command::new(program).args(args).output()?;
    if done.status.success() { Ok(done.stdout) } else { Err(format!("{program} failed").into()) }
}

/// A Kindle in a folder: connected, with a page of updates that is a folder too.
fn pretend(folder: &Path, updates: bool) -> Fine<Setup> {
    for part in ["wifi", "site", "data", "drive"] {
        std::fs::create_dir_all(folder.join(part))?;
    }
    tool(&folder.join("wifi/lipc-get-prop"), "case $* in *cmState) echo CONNECTED;; *) echo 1;; esac")?;
    tool(&folder.join("wifi/lipc-set-prop"), ":")?;
    tool(&folder.join("wifi/lipc-hash-prop"), "printf 'Hash Index: 0\\n\\tessid = \"Home\"\\n\\tnetid = (0)\\n'")?;
    tool(
        &folder.join("curl"),
        "while [ $# -gt 0 ]; do case \"$1\" in --output) out=$2 ;; --url) url=$2 ;; esac; shift; done
file=${0%/*}/site/${url##*/}; sleep 1
[ -e \"$file\" ] || { printf 404; exit 0; }
cp \"$file\" \"$out\" && printf 200",
    )?;
    let web = Web::new(folder.join("curl"), None, |_| {});
    let mut updater = None;
    if updates {
        let key = folder.join("key").display().to_string();
        if !Path::new(&key).exists() {
            run("/usr/bin/openssl", &["genrsa", "-out", &key, "2048"])?;
        }
        let public = String::from_utf8(run("/usr/bin/openssl", &["rsa", "-in", &key, "-pubout"])?)?;
        std::fs::write(folder.join("vid-kindle"), "the first vid")?;
        updater = Updater::new(Source {
            web: web.clone().ok_or("no curl")?,
            address: "https://a/releases".into(),
            key: public.leak(),
            program: folder.join("vid-kindle"),
            folder: folder.join("vid-update"),
            openssl: "/usr/bin/openssl".into(),
            gunzip: "/usr/bin/gunzip".into(),
            prepare: |_| {},
        });
    }
    Ok(Setup {
        books: folder.join("books"),
        articles: folder.join("articles"),
        drive: folder.join("drive"),
        web,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: vid_sync::wifi::Radio::find(folder.join("wifi"), Duration::ZERO),
        data: folder.join("data"),
        cache: folder.join("cache"),
        own: Vec::new(),
        disk: |_| Some((2_600_000_000, 3_250_000_000)),
        battery: 82,
        charging: false,
        sleep: folder.join("vid-sleep"),
        starter: None,
        updater,
        receive: Some(vid::receive::Door { name: "vid Kindle", port: 0, open: |_| Ok(()) }),
        clock: None,
        light: Some(Light { level: 9, most: 24 }),
        background: || {},
        awaited: || {},
        commands: true,
    })
}

impl Film {
    fn new(folder: PathBuf, out: PathBuf, updates: bool) -> Fine<Film> {
        let now = Instant::now();
        let app = App::new(pretend(&folder, updates)?, now)?;
        let mut film = Film {
            app,
            folder,
            out,
            begun: now,
            now,
            seen: Vec::new(),
            pictures: 0,
            said: String::new(),
            finger: (WIDTH / 2, HEIGHT + 90),
        };
        film.wait(2500);
        Ok(film)
    }

    /// From here on it is in the film.
    fn roll(&mut self) {
        self.said.clear();
        self.seen.clear();
        self.pictures = 0;
        self.begun = self.now;
        self.look();
        self.wait(900);
    }

    fn ms(&self) -> u128 {
        self.now.duration_since(self.begun).as_millis()
    }

    /// Keeps the screen if it is another one.
    fn look(&mut self) {
        let seen = self.app.picture().seen();
        if seen == self.seen {
            return;
        }
        let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
        file.extend(&seen);
        std::fs::write(self.out.join(format!("{:04}.pgm", self.pictures)), file).expect("room for pictures");
        let (ms, moving) = (self.ms(), i32::from(self.app.moving()));
        writeln!(self.said, "picture {ms} {} {moving}", self.pictures).expect("a string takes it");
        self.pictures += 1;
        self.seen = seen;
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
            self.look();
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&mut App) -> bool) -> Fine<()> {
        for _ in 0..1000 {
            if done(&mut self.app) {
                return Ok(());
            }
            self.wait(20);
        }
        Err(format!("this never came: {what}").into())
    }

    /// Keeps what is shown now as a picture of its own.
    fn still(&self, name: &str) -> Fine<()> {
        let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
        file.extend(self.app.picture().seen());
        Ok(std::fs::write(self.out.join(format!("{name}.pgm")), file)?)
    }

    /// Where a finger touches the screen, and with 0 where it left it.
    fn point(&mut self, (x, y): (i32, i32), down: bool) {
        let ms = self.ms();
        writeln!(self.said, "finger {ms} {x} {y} {}", i32::from(down)).expect("a string takes it");
        self.finger = (x, y);
    }

    /// The finger goes to its next place above the screen, where nobody sees it.
    fn reach(&mut self, to: (i32, i32), ms: u64) {
        self.finger = to;
        self.wait(ms);
    }

    /// The finger on its way over the screen.
    fn glide(&mut self, to: (i32, i32), ms: i32) {
        let (from, steps) = (self.finger, ms / 40);
        for step in 1..=steps {
            // Slow at both ends, as a hand is.
            let part = f64::from(step) / f64::from(steps);
            let part = part * part * (3.0 - 2.0 * part);
            let on = |a: i32, b: i32| a + (f64::from(b - a) * part) as i32;
            let at = (on(from.0, to.0), on(from.1, to.1));
            self.point(at, true);
            self.app.touch(Touch::Move { x: at.0, y: at.1 }, self.now);
            self.wait(40);
        }
    }

    fn down(&mut self) {
        let (x, y) = self.finger;
        self.point((x, y), true);
        self.app.touch(Touch::Down { x, y }, self.now);
        self.look();
    }

    fn up(&mut self) {
        let (x, y) = self.finger;
        self.app.touch(Touch::Up { x, y }, self.now);
        self.point((x, y), false);
        self.look();
    }

    fn at(&mut self, to: (i32, i32), after: u64) {
        self.reach(to, 200);
        self.down();
        self.wait(160);
        self.up();
        self.wait(after);
    }

    fn middle(&self, action: Action) -> Fine<(i32, i32)> {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.ok_or_else(|| format!("{action:?} is not on the screen"))?.0;
        // More than what is drawn can be touched. In the films the finger is on what is drawn.
        let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
        let (right, line) = (WIDTH - EDGE, 74);
        let to = match action {
            Grid(true) => (area.right() - 42, area.y + 51),
            Grid(false) => (area.x + 42, area.y + 51),
            Inside(true) => (area.x + 52, y),
            Inside(false) => (area.right() - 52, y),
            Books | Articles | Notes if y < 100 => (x, line),
            Import if y < 100 => (right - 21, line),
            Search if y < 100 => (right - 123, line),
            // At the right of a line across the screen.
            Dark(_) | Arrived(_) if area.w > 600 => (right - 50, y),
            // On the words at its left.
            Sort(_) | Receive => (area.x.max(EDGE) + 130, y),
            // The round button, and not the words below it.
            Group(_) => (x, y - 38),
            _ => (x, y),
        };
        assert!(area.contains(to.0, to.1), "{action:?} would be missed");
        Ok(to)
    }

    fn tap(&mut self, action: Action, after: u64) -> Fine<()> {
        let to = self.middle(action)?;
        self.at(to, after);
        Ok(())
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32), ms: i32, after: u64) {
        self.reach(from, 200);
        self.down();
        self.wait(120);
        self.glide(to, ms);
        self.wait(200);
        self.up();
        self.wait(after);
    }

    fn write(&mut self, text: &str) -> Fine<()> {
        for key in text.chars() {
            let to = self.middle(Key(key))?;
            self.finger = to;
            self.down();
            self.wait(120);
            self.up();
            // The letter is there before the next one is touched.
            self.wait(400);
        }
        Ok(())
    }

    fn pinch(&mut self, from: i32, to: i32, after: u64) {
        let (x, y) = (WIDTH / 2, 640);
        self.app.touch(Touch::Down { x: x - from / 2, y }, self.now);
        for step in 0..=20 {
            let apart = from + (to - from) * step / 20;
            let ms = self.ms();
            writeln!(self.said, "pinch {ms} {x} {y} {apart}").expect("a string takes it");
            self.app.touch(Touch::Pinch { apart, x, y }, self.now);
            self.wait(60);
        }
        self.app.touch(Touch::PinchEnd, self.now);
        writeln!(self.said, "gone {}", self.ms()).expect("a string takes it");
        self.wait(after);
    }

    fn first(&self, wanted: impl Fn(&Action) -> bool) -> Fine<Action> {
        Ok(self.app.areas().iter().find(|(_, action)| wanted(action)).ok_or("nothing like that is there")?.1)
    }

    fn end(&mut self) -> Fine<()> {
        self.wait(1800);
        writeln!(self.said, "end {}", self.ms())?;
        std::fs::write(self.out.join("film.txt"), &self.said)?;
        Ok(())
    }
}

/// Home is held, its widgets are moved, made smaller and added.
fn home(film: &mut Film) -> Fine<()> {
    begin(film)?;
    film.roll();
    // The other books, and back.
    film.drag(cell(3, 3), cell(1, 3), 240, 1300);
    film.drag(cell(1, 3), cell(3, 3), 240, 1200);
    film.reach(cell(1, 3), 200);
    film.down();
    film.wait(700);
    film.glide(cell(1, 0), 900);
    film.wait(300);
    film.up();
    film.wait(1100);
    film.at(cell(1, 3), 900);
    let corner = (EDGE + 940, 140 + 5 * 239 - 24);
    film.drag(corner, (corner.0 - 486, corner.1 - 239), 900, 1000);
    film.tap(Arrange(Add(Kind::Widgets)), 1300)?;
    film.tap(Arrange(Put(2)), 1200)?;
    film.tap(Arrange(Add(Kind::Widgets)), 1000)?;
    film.tap(Arrange(Put(0)), 1300)?;
    film.tap(Arrange(Save), 900)?;
    film.end()
}

/// Covers or lines, another order, a finger through the list, and the other parts.
fn library(film: &mut Film) -> Fine<()> {
    film.tap(Library, 600)?;
    film.roll();
    film.tap(Grid(false), 1300)?;
    film.drag((560, 1080), (560, 760), 300, 1200);
    film.drag((560, 700), (560, 1020), 300, 900);
    film.tap(Grid(true), 1200)?;
    let popup = film.first(|action| matches!(action, Popup(_)))?;
    film.tap(popup, 1200)?;
    film.still("sort")?;
    film.tap(Sort(vid::shelf::Sort::Title), 900)?;
    film.at((880, 1000), 900);
    film.tap(Articles, 1500)?;
    film.end()
}

/// A name, then a word inside every book.
fn search(film: &mut Film) -> Fine<()> {
    // The words of the books are read once, which nobody wants to watch.
    film.tap(Library, 300)?;
    film.tap(Search, 200)?;
    film.tap(Inside(true), 200)?;
    film.write("moscow")?;
    film.until("the words", |app| app.areas().iter().any(|(_, action)| matches!(action, Result(_))))?;
    film.wait(1500);
    film.tap(Inside(false), 200)?;
    film.tap(Leave, 300)?;
    film.roll();
    film.tap(Search, 900)?;
    film.write("mo")?;
    film.wait(1700);
    film.still("find-names")?;
    film.tap(Inside(true), 500)?;
    film.write("scow")?;
    film.wait(1900);
    film.still("find-words")?;
    let place = film.app.areas().iter().filter(|(_, action)| matches!(action, Result(_))).nth(1);
    let place = place.ok_or("nothing was found")?.1;
    film.tap(place, 2000)?;
    film.end()
}

/// Pages, larger text, and the dark.
fn reading(film: &mut Film) -> Fine<()> {
    open(film, "war")?;
    film.tap(Menu, 300)?;
    film.tap(Contents, 300)?;
    film.tap(Line(6), 900)?;
    film.roll();
    for _ in 0..2 {
        film.at((960, 1010), 1100);
    }
    film.still("page")?;
    film.pinch(320, 640, 1500);
    film.at((WIDTH / 2, 640), 1100);
    film.still("menu")?;
    film.at((WIDTH / 2, 420), 900);
    // The panel from the top has the dark.
    film.reach((WIDTH / 2, 8), 200);
    film.down();
    film.glide((WIDTH / 2, 420), 320);
    film.up();
    film.wait(1200);
    film.tap(Dark(true), 1500)?;
    film.at((WIDTH / 2, 1200), 1000);
    film.at((960, 1010), 1200);
    film.still("dark")?;
    film.end()
}

/// A finger held on a word, the leaves pulled, and the note found again.
fn notes(film: &mut Film) -> Fine<()> {
    open(film, "war")?;
    film.tap(Menu, 300)?;
    film.tap(Contents, 300)?;
    film.tap(Line(6), 900)?;
    film.roll();
    film.reach((330, 900), 200);
    film.down();
    film.wait(800);
    film.glide((700, 1010), 800);
    film.wait(200);
    film.up();
    film.wait(1100);
    film.still("highlight")?;
    film.tap(Keep, 1100)?;
    film.tap(Menu, 1000)?;
    film.tap(Home, 1000)?;
    film.tap(Library, 1000)?;
    film.tap(Notes, 1700)?;
    film.still("notes")?;
    film.end()
}

/// Somebody reads War and Peace.
fn begin(film: &mut Film) -> Fine<()> {
    open(film, "war")?;
    film.tap(Menu, 300)?;
    film.tap(Contents, 300)?;
    film.tap(Line(6), 900)?;
    film.tap(Menu, 300)?;
    film.tap(Home, 600)
}

/// Screens that need no film. Which ones depends on what is in the folder.
fn stills(film: &mut Film) -> Fine<()> {
    let keep = |film: &Film, name: &str| film.still(name);
    if film.folder.join("news").exists() {
        // This very version, as if it had just come. It says what is new after the next start.
        let path = |name: &str| film.folder.join(name).display().to_string();
        let sign = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vid-tools/vid-sign.sh");
        let (program, key, folder) = (path("program"), path("key"), path("vid-update"));
        std::fs::write(&program, "a new vid")?;
        let news = ["Every version says here what it brings", "It is shown once, and stays in Settings, Updates"];
        run("/bin/sh", &[&[sign, &program, env!("CARGO_PKG_VERSION"), &key, &folder], &news[..]].concat())?;
        film.app.sleep();
        film.app = App::new(pretend(&film.folder, true)?, film.now)?;
        film.until("what is new", |app| app.areas().iter().any(|(_, action)| *action == Close))?;
        film.wait(2000);
        return keep(film, "news");
    }
    if film.folder.join("india").exists() {
        film.tap(Library, 1500)?;
        keep(film, "india-library")?;
        film.tap(Articles, 900)?;
        let page = film.first(|action| matches!(action, Article(_)))?;
        film.tap(page, 1800)?;
        return keep(film, "india-page");
    }
    begin(film)?;
    keep(film, "home")?;
    if film.folder.join("only-home").exists() {
        return Ok(());
    }
    film.tap(Library, 300)?;
    film.tap(Import, 600)?;
    keep(film, "add-books")?;
    film.tap(Library, 300)?;
    film.tap(Articles, 1200)?;
    keep(film, "articles")?;
    film.tap(ImportArticles, 600)?;
    keep(film, "add-articles")?;
    film.tap(Settings, 600)?;
    keep(film, "settings")?;
    film.tap(SleepScreens, 900)?;
    keep(film, "sleep")?;
    film.tap(Settings, 300)?;
    film.tap(Tools, 600)?;
    keep(film, "apps")?;
    film.tap(Storage, 900)?;
    keep(film, "storage")?;
    film.tap(Tools, 300)?;
    film.tap(Home, 300)?;
    film.reach((WIDTH / 2, 8), 200);
    film.down();
    film.glide((WIDTH / 2, 420), 320);
    film.up();
    film.wait(900);
    keep(film, "panel")
}

fn open(film: &mut Film, name: &str) -> Fine<()> {
    film.tap(Library, 300)?;
    film.tap(Search, 300)?;
    film.write(name)?;
    film.wait(900);
    let book = film.first(|action| matches!(action, Open(_)))?;
    film.tap(book, 1500)
}

/// Telugu, found with English letters.
fn languages(film: &mut Film) -> Fine<()> {
    // Its first pages are in English, so somebody has read half of it.
    open(film, "kanya")?;
    film.tap(Menu, 300)?;
    film.tap(Seek, 600)?;
    film.tap(Menu, 300)?;
    film.tap(Menu, 300)?;
    film.tap(Home, 300)?;
    film.tap(Library, 600)?;
    film.roll();
    film.tap(Search, 900)?;
    film.write("kanya")?;
    film.wait(1500);
    let book = film.first(|action| matches!(action, Open(_)))?;
    film.tap(book, 1800)?;
    for _ in 0..3 {
        film.at((960, 1010), 1200);
    }
    film.end()
}

/// What the LocalSend app does. Returns its answer.
fn send(port: u16, path: &str, body: &[u8]) -> String {
    let mut text = String::new();
    if let Ok(mut stream) = std::net::TcpStream::connect(("127.0.0.1", port)) {
        let head = format!("POST /api/localsend/v2/{path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n", body.len());
        let _ = stream.write_all(head.as_bytes());
        // Not all at once, so that one sees it come.
        for part in body.chunks((body.len() / 12).max(1)) {
            if stream.write_all(part).is_err() {
                break;
            }
            if body.len() > 100_000 {
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        let _ = stream.read_to_string(&mut text);
    }
    text.split_once("\r\n\r\n").unwrap_or_default().1.to_owned()
}

/// A phone sends a book and an article.
fn receive(film: &mut Film) -> Fine<()> {
    use vid_sync::json::Json;
    let book = std::fs::read(film.folder.join("to-send.epub"))?;
    let page = std::fs::read(film.folder.join("to-send.md"))?;
    film.tap(Library, 600)?;
    film.roll();
    film.tap(Import, 1200)?;
    film.tap(Receive, 1800)?;
    let port = film.app.receive_port().ok_or("nobody can send")?;
    let offer = format!(
        r#"{{"info":{{"alias":"My phone"}},"files":{{"a":{{"fileName":"The Time Machine.epub","size":{}}},"b":{{"fileName":"A walk in Hyderabad.md","size":{}}}}}}}"#,
        book.len(),
        page.len()
    );
    let phone = std::thread::spawn(move || send(port, "prepare-upload", offer.as_bytes()));
    film.until("the question", |app| app.areas().iter().any(|(_, action)| *action == Take(true)))?;
    film.wait(1500);
    film.still("offer")?;
    film.tap(Take(true), 100)?;
    let answer = phone.join().map_err(|_| "the phone gave up")?;
    let json = Json::read(&answer)?;
    let word = |path: &str| json.go(path).and_then(Json::words).unwrap_or_default();
    let address =
        |id: &str| format!("upload?sessionId={}&fileId={id}&token={}", word("sessionId"), word(&format!("files.{id}")));
    let (a, b) = (address("a"), address("b"));
    std::thread::spawn(move || {
        send(port, &a, &book);
        send(port, &b, &page);
    });
    film.until("both files", |app| app.areas().iter().any(|(_, action)| *action == Arrived(1)))?;
    film.wait(1700);
    film.tap(Arrived(1), 2200)?;
    film.end()
}

/// A new version is found and fetched, and says what it brings after the start.
fn update(film: &mut Film) -> Fine<()> {
    let news = ["Every version says here what it brings", "This one was made for the film"];
    let path = |name: &str| film.folder.join(name).display().to_string();
    let sign = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vid-tools/vid-sign.sh");
    let (program, key, site) = (path("program"), path("key"), path("site"));
    std::fs::write(&program, "a new vid")?;
    // The version this is, because it says what is new only then.
    run("/bin/sh", &[&[sign, &program, "1.1.0", &key, &site], &news[..]].concat())?;
    film.roll();
    film.tap(Settings, 1000)?;
    film.tap(Action::Group(Group::Updates), 1200)?;
    film.tap(Update, 300)?;
    film.until("an answer", |app| app.areas().iter().any(|(_, action)| *action == Update))?;
    film.wait(1900);
    film.still("found")?;
    film.tap(Update, 300)?;
    film.until("the start", |app| app.wish().is_some())?;
    film.wait(300);
    film.end()
}

fn main() -> Fine<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, out, which] = &args[..] else { return Err("vid-films <folder> <output folder> <film>".into()) };
    let out = Path::new(out).join(which);
    std::fs::create_dir_all(&out)?;
    let mut film = Film::new(folder.into(), out, which == "update" || which == "still-news")?;
    match which.as_str() {
        "home" => home(&mut film),
        "library" => library(&mut film),
        "search" => search(&mut film),
        "reading" => reading(&mut film),
        "notes" => notes(&mut film),
        "languages" => languages(&mut film),
        "receive" => receive(&mut film),
        "update" => update(&mut film),
        _ if which.starts_with("still") => stills(&mut film),
        _ => Err("no such film".into()),
    }
}
