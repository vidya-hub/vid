//! Updates as the reader sees them: found, put in place and started. The site is a
//! folder, and the files on it come from the maker's own tools.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use vid::app::{App, Setup, Wish};
use vid::settings::Group;
use vid::ui::Action::{self, *};
use vid_hal::touch::Touch;
use vid_sync::Web;
use vid_sync::update::{Source, Updater};

const CURL: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in --output) out=$2 ;; --url) url=$2 ;; esac; shift; done
echo "${url##*/}" >> "${0%/*}/asked"
[ -e "${0%/*}/offline" ] && exit 6
file=${0%/*}/site/${url##*/}
[ -e "$file" ] || { printf 404; exit 0; }
cp "$file" "$out" && printf 200
"#;

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
}

fn run(program: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(program).args(args).output().unwrap();
    assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

fn setup(folder: &Path, battery: u32) -> Setup {
    let public = run("/usr/bin/openssl", &["rsa", "-in", folder.join("key").to_str().unwrap(), "-pubout"]);
    let web = Web::new(folder.join("curl"), None, |_| {});
    let updater = Updater::new(Source {
        web: web.clone().unwrap(),
        address: "https://a/releases".into(),
        key: String::from_utf8(public).unwrap().leak(),
        program: folder.join("vid-kindle"),
        folder: folder.join("vid-update"),
        openssl: "/usr/bin/openssl".into(),
        gunzip: "/usr/bin/gunzip".into(),
        prepare: |_| {},
    });
    Setup {
        books: folder.join("books"),
        articles: folder.join("vid-articles"),
        drive: folder.into(),
        web,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: vid_sync::wifi::Radio::find(folder.join("wifi"), Duration::ZERO),
        data: folder.into(),
        cache: folder.join("cache"),
        own: vec![folder.into()],
        disk: |_| Some((2_600_000_000, 3_250_000_000)),
        battery,
        charging: false,
        sleep: folder.join("vid-sleep"),
        starter: None,
        updater,
        receive: None,
        clock: None,
        light: None,
        background: || {},
        awaited: || {},
        commands: false,
    }
}

impl Hand {
    fn new(name: &str, battery: u32) -> Hand {
        let folder = std::env::temp_dir().join(format!("vid-updates-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for inside in ["books", "site", "wifi"] {
            std::fs::create_dir_all(folder.join(inside)).unwrap();
        }
        run("/usr/bin/openssl", &["genrsa", "-out", folder.join("key").to_str().unwrap(), "2048"]);
        std::fs::write(folder.join("curl"), CURL).unwrap();
        run("/bin/chmod", &["755", folder.join("curl").to_str().unwrap()]);
        std::fs::write(folder.join("vid-kindle"), "the first vid").unwrap();
        // Connected, as the Kindle's own programs say it.
        for (tool, says) in [
            ("lipc-get-prop", "case $* in *cmState) echo CONNECTED;; *) echo 1;; esac"),
            ("lipc-set-prop", ":"),
            ("lipc-hash-prop", "printf 'Hash Index: 0\\n\\tessid = \"home\"\\n\\tnetid = (0)\\n'"),
        ] {
            let tool = folder.join("wifi").join(tool);
            std::fs::write(&tool, format!("#!/bin/sh\n{says}\n")).unwrap();
            run("/bin/chmod", &["755", tool.to_str().unwrap()]);
        }
        let now = Instant::now();
        Hand { app: App::new(setup(&folder, battery), now).unwrap(), now, folder }
    }

    fn publish(&self, version: &str, news: &[&str]) {
        let path = |name: &str| self.folder.join(name).to_str().unwrap().to_owned();
        std::fs::write(path("program"), format!("vid {version}")).unwrap();
        let tool = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vid-tools/vid-sign.sh");
        let (program, key, site) = (path("program"), path("key"), path("site"));
        run("/bin/sh", &[&[tool, &program, version, &key, &site], news].concat());
    }

    /// vid ends, and what is in its place now starts.
    fn start_again(&mut self) {
        self.app.sleep();
        self.app = App::new(setup(&self.folder, 80), self.now).unwrap();
    }

    /// Nobody touches it for so long.
    fn rest(&mut self, minutes: u64) {
        (0..minutes * 6).for_each(|_| self.wait(10_000));
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|area| area.1 == action)
    }

    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|area| area.1 == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not there")).0;
        let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        self.wait(1);
    }

    fn wait(&mut self, ms: u64) {
        self.now += Duration::from_millis(ms);
        self.app.tick(self.now);
    }

    /// Until it is so, which must not take long.
    fn until(&mut self, what: &str, done: impl Fn(&Hand) -> bool) {
        let begun = Instant::now();
        while !done(self) {
            assert!(begun.elapsed() < Duration::from_secs(10), "never: {what}");
            std::thread::sleep(Duration::from_millis(10));
            self.wait(10);
        }
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.join(name)).unwrap_or_default()
    }

    fn picture(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let file = [b"P5 1072 1448 255\n".to_vec(), self.app.picture().seen()].concat();
            std::fs::write(Path::new(&folder).join(format!("update-{name}.pgm")), file).unwrap();
        }
    }

    fn open(&mut self) {
        self.tap(Settings);
        self.tap(Group(Group::Updates));
    }

    /// Asks for a look, and waits for what it says.
    fn check(&mut self) {
        self.open();
        self.tap(Update);
        self.until("an answer", |hand| hand.sees(Update));
    }

    /// The wish is only there for a moment.
    fn starts(&mut self) {
        let begun = Instant::now();
        while self.app.wish() != Some(Wish::Update) {
            assert!(begun.elapsed() < Duration::from_secs(10), "it never starts");
            std::thread::sleep(Duration::from_millis(5));
            self.wait(5);
        }
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn nothing_happens_unless_the_reader_asks() {
    let mut hand = Hand::new("alone", 80);
    hand.publish("1.4.2", &["Books open faster"]);
    // On Home, in Settings, on the page itself, and after a start.
    let quiet = |hand: &mut Hand| {
        hand.rest(7 * 60);
        // Long enough for a thread to have asked, had there been one.
        std::thread::sleep(Duration::from_millis(100));
        hand.wait(10);
        assert_eq!((&*hand.read("asked"), hand.app.wish()), ("", None));
    };
    quiet(&mut hand);
    hand.tap(Settings);
    quiet(&mut hand);
    hand.tap(Group(Group::Updates));
    hand.picture("asks");
    quiet(&mut hand);
    hand.start_again();
    quiet(&mut hand);
    // Told that there is one, vid leaves it at that.
    hand.check();
    hand.picture("found");
    hand.rest(7 * 60);
    hand.tap(Settings);
    hand.tap(Home);
    hand.rest(7 * 60);
    assert_eq!((&*hand.read("asked"), hand.app.wish()), ("vid-update.txt\n", None));
    assert_eq!(hand.read("vid-kindle"), "the first vid");
}

#[test]
fn a_new_version_comes_and_starts_when_the_reader_says_so() {
    let mut hand = Hand::new("asked", 80);
    std::fs::write(hand.folder.join("offline"), "").unwrap();
    // Nothing is out yet, or there is no way to know.
    hand.check();
    hand.picture("offline");
    std::fs::remove_file(hand.folder.join("offline")).unwrap();
    hand.check();
    hand.picture("nothing");
    hand.publish("1.0", &[]);
    hand.check();
    hand.picture("newest");
    // An old one is never taken, although it is signed.
    hand.publish("0.9", &[]);
    hand.check();
    hand.publish("1.4", &["Books open faster"]);
    hand.check();
    assert_eq!((&*hand.read("vid-kindle"), hand.app.wish()), ("the first vid", None));
    // It starts right away, because the reader waits for it.
    hand.tap(Update);
    hand.starts();
    assert_eq!((&*hand.read("vid-kindle"), &*hand.read("vid-kindle.before")), ("vid 1.4", "the first vid"));
}

#[test]
fn whoever_reads_on_is_not_disturbed_by_it() {
    let mut hand = Hand::new("reads", 80);
    hand.publish("1.4", &["Books open faster"]);
    hand.check();
    hand.tap(Update);
    hand.tap(Home);
    hand.until("it is in its place", |hand| hand.read("vid-kindle") == "vid 1.4");
    std::thread::sleep(Duration::from_millis(100));
    hand.rest(7 * 60);
    assert_eq!(hand.app.wish(), None);
    hand.tap(Settings);
    hand.picture("settings");
    hand.tap(Group(Group::Updates));
    hand.picture("ready");
    hand.rest(1);
    assert_eq!(hand.app.wish(), None);
    hand.tap(Update);
    hand.starts();
}

#[test]
fn one_that_did_not_run_well_is_only_tried_again_when_asked() {
    let mut hand = Hand::new("back", 80);
    hand.publish("1.4", &["Books open faster"]);
    hand.check();
    hand.tap(Update);
    hand.starts();
    // The start script brings the old one back after three crashes. This vid is it.
    std::fs::rename(hand.folder.join("vid-kindle.before"), hand.folder.join("vid-kindle")).unwrap();
    std::fs::write(hand.folder.join("asked"), "").unwrap();
    hand.start_again();
    hand.open();
    hand.picture("back");
    hand.tap(Update);
    hand.until("an answer", |hand| hand.sees(Update));
    hand.rest(30);
    assert_eq!((&*hand.read("vid-kindle"), &*hand.read("asked")), ("the first vid", "vid-update.txt\n"));
    // The next one is another matter.
    hand.publish("1.4.1", &["It starts again"]);
    hand.start_again();
    hand.check();
    hand.tap(Update);
    hand.starts();
    assert_eq!(hand.read("vid-kindle"), "vid 1.4.1");
}

#[test]
fn nothing_is_changed_with_an_empty_battery() {
    let mut hand = Hand::new("battery", 12);
    hand.publish("1.4", &["Books open faster"]);
    hand.check();
    hand.tap(Update);
    hand.picture("battery");
    assert!(!hand.sees(Update) && hand.read("vid-kindle") == "the first vid");
    // With the cable in, there is no reason to wait.
    hand.tap(Close);
    hand.app.set_charging(true);
    hand.tap(Update);
    hand.starts();
    assert_eq!(hand.read("vid-kindle"), "vid 1.4");
}

#[test]
fn a_computer_gets_the_drive_at_once() {
    let mut hand = Hand::new("drive", 80);
    hand.publish("1.4", &["Books open faster"]);
    for wait in [0, 10, 30, 60, 90] {
        hand.check();
        hand.tap(Update);
        std::thread::sleep(Duration::from_millis(wait));
        let begun = Instant::now();
        hand.start_again();
        assert!(begun.elapsed() < Duration::from_secs(2), "{:?}", begun.elapsed());
        assert!(["the first vid", "vid 1.4"].contains(&&*hand.read("vid-kindle")));
    }
    // It does not go on by itself, but it can be had again.
    std::fs::write(hand.folder.join("asked"), "").unwrap();
    hand.rest(7 * 60);
    assert_eq!(hand.read("asked"), "");
    hand.check();
    hand.tap(Update);
    hand.starts();
    assert_eq!(hand.read("vid-kindle"), "vid 1.4");
}

#[test]
fn what_is_new_is_shown_once_after_an_update() {
    let mut hand = Hand::new("news", 80);
    // Somebody copied this vid there with the cable, so there is nothing to tell.
    hand.wait(100);
    assert!(!hand.sees(Close));
    // This very version comes as an update.
    let news = [
        "After an update, vid shows once what it brings",
        "The page of updates has a heading for what is new, and room for two lines of it",
        "This is a test of updates over Wi-Fi",
    ];
    hand.publish(env!("CARGO_PKG_VERSION"), &news);
    std::fs::create_dir_all(hand.folder.join("vid-update")).unwrap();
    std::fs::copy(hand.folder.join("site/vid-update.txt"), hand.folder.join("vid-update/vid-update.txt")).unwrap();
    hand.start_again();
    hand.until("it says what is new", |hand| hand.sees(Close));
    hand.picture("news");
    // It was not read, so it comes again after the next start.
    hand.start_again();
    hand.until("it says it again", |hand| hand.sees(Close));
    hand.tap(Close);
    assert!(!hand.sees(Close) && hand.sees(Settings));
    hand.start_again();
    hand.rest(1);
    assert!(!hand.sees(Close));
    // The page still has it.
    hand.open();
    hand.picture("news-page");
}
