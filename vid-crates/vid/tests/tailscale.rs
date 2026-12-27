//! Types a key and reads an article through a pretend Tailscale. The pretend
//! one takes the same words and gives the same answers as version 1.106.6.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::ui::Action::{self, *};
use vid_hal::touch::Touch;
use vid_sync::{Places, Tailscale};

const GOOD: &str = "tskey-auth-kGooD7CNTRL-aB3dE6gH9jK";

const DAEMON: &str = r#"#!/bin/sh
D=$(dirname "$0")
echo "$*" >> "$D/asked"
echo $$ > "$D/pid"
for word in "$@"; do case "$word" in --statedir=*) echo "${word#*=}" > "$D/where" ;; esac; done
while :; do sleep 0.1; done
"#;

const CLIENT: &str = r#"#!/bin/sh
D=$(dirname "$0"); shift
echo "$*" >> "$D/asked"
[ -f "$D/offline" ] && { sleep "$(cat "$D/offline")"; exit 1; }
state="$(cat "$D/where" 2>/dev/null)/tailscaled.state"
case "$*" in
    up*) for word in "$@"; do case "$word" in --auth-key=file:*) file=${word#--auth-key=file:} ;; esac; done
        ls -l "$file" >> "$D/asked"
        if [ "$(cat "$file")" = tskey-auth-kGooD7CNTRL-aB3dE6gH9jK ]; then echo joined > "$state"
        else echo "backend error: invalid key: API key $(cat "$file") not valid" >&2; exit 1; fi ;;
    status*) if [ -f "$state" ]; then echo '{ "BackendState": "Running" }'; else echo '{ "BackendState": "NeedsLogin" }'; fi ;;
    ip*) echo 100.64.0.9 ;;
    logout) rm -f "$state" ;;
esac
"#;

/// Passes requests for 100.64.0.7 on to a server, as Tailscale's door does.
fn door(server: SocketAddr) -> u16 {
    let listener = TcpListener::bind("localhost:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let (mut head, mut letter) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut letter).unwrap_or(0) > 0 {
                head.push(letter[0]);
            }
            let head = String::from_utf8(head).unwrap();
            let Some(rest) = head.strip_prefix("GET http://100.64.0.7:4780/") else { continue };
            let mut on = TcpStream::connect(server).unwrap();
            on.write_all(format!("GET /{rest}").as_bytes()).unwrap();
            let _ = std::io::copy(&mut on, &mut stream);
        }
    });
    port
}

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
    door: u16,
}

fn setup(folder: &Path, door: u16) -> Setup {
    let places = Places {
        program: folder.join("vid-tailscale"),
        state: folder.join("private/state"),
        run: folder.join("private/run"),
        door,
        prepare: |_| {},
        idle: Duration::from_millis(600),
    };
    Setup {
        books: folder.join("books"),
        articles: folder.join("kindle"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: Tailscale::new(places),
        wifi: None,
        data: folder.into(),
        cache: folder.join("cache"),
        own: Vec::new(),
        disk: |_| None,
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

impl Hand {
    /// vid-hub answers behind Tailscale's door, and only there.
    fn new(name: &str) -> Hand {
        let folder = std::env::temp_dir().join(format!("vid-tail-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for part in ["server", "books", "kindle", "vid-tailscale"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        for (name, text) in [("tailscaled", DAEMON), ("tailscale", CLIENT)] {
            let file = folder.join("vid-tailscale").join(name);
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        std::fs::write(folder.join("server/far.md"), "# From far away\n\nWords.").unwrap();
        std::fs::write(folder.join("vid-hub.txt"), "http://100.64.0.7:4780").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let door = door(listener.local_addr().unwrap());
        let server = vid_hub::Folder::new(&folder.join("server")).unwrap();
        std::thread::spawn(move || vid_hub::serve(&listener, server));
        let now = Instant::now();
        Hand { app: App::new(setup(&folder, door), now).unwrap(), now, folder, door }
    }

    fn restart(&mut self) {
        self.app = App::new(setup(&self.folder, self.door), self.now).unwrap();
    }

    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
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

    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on the screen")).0;
        let (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
        let started = Instant::now();
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        assert!(started.elapsed() < Duration::from_millis(400), "{action:?} took {:?}", started.elapsed());
        self.app.tick(self.now);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Hand) -> bool) {
        for _ in 0..500 {
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
        panic!("waited too long for {what}");
    }

    fn type_key(&mut self, key: &str) {
        for letter in key.chars() {
            if !self.sees(Key(letter)) {
                self.tap(Shift);
            }
            self.tap(Key(letter));
        }
    }

    fn asked(&self) -> String {
        std::fs::read_to_string(self.folder.join("vid-tailscale/asked")).unwrap_or_default()
    }

    /// The pretend program is running.
    fn runs(&self) -> bool {
        let pid = std::fs::read_to_string(self.folder.join("vid-tailscale/pid")).unwrap_or_default();
        let ps = std::process::Command::new("ps").args(["-o", "stat=", "-p", pid.trim()]).output().unwrap();
        !pid.is_empty() && ps.stdout.first().is_some_and(|state| *state != b'Z')
    }

    /// Every file of vid's that a key could have been left in.
    fn find(&self, text: &str) -> Vec<PathBuf> {
        fn look(folder: &Path, text: &[u8], found: &mut Vec<PathBuf>) {
            // What is gone by the time it is read holds no key any more.
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    look(&path, text, found);
                } else if std::fs::read(&path).unwrap_or_default().windows(text.len()).any(|part| part == text) {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        look(&self.folder, text.as_bytes(), &mut found);
        found.retain(|path| !path.ends_with("vid-tailscale/tailscale"));
        found
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn a_typed_key_opens_the_way_to_the_server() {
    let mut hand = Hand::new("typed");
    hand.articles();
    hand.tap(Tools);
    hand.tap(Tailscale);
    assert!(!hand.sees(Try) && !hand.runs(), "nothing should run before it is needed");
    hand.tap(TypeKey);

    // Not complete: nothing is started.
    hand.type_key("kGooD7");
    hand.tap(SignIn);
    assert!(hand.app.doing() == "key" && hand.asked().is_empty());

    // One wrong letter. The key stays, to be put right.
    hand.type_key("CNTRL-aB3dE6gHxjK");
    hand.tap(SignIn);
    assert_eq!(hand.app.doing(), "tailscale");
    hand.until("the wrong key", |hand| hand.app.doing() == "key");
    assert!(!hand.folder.join("private/state/vid-signed-in").exists());
    // The groups are "gHxj" and "K": go behind the j, and type it again.
    hand.tap(Caret(GOOD.len()));
    for _ in 0..3 {
        hand.tap(Erase);
    }
    hand.type_key("9jK");
    hand.tap(SignIn);
    hand.until("the sign-in", |hand| hand.sees(Try));

    // Where others could not read it while it was there, and gone now.
    assert!(hand.asked().contains("-rw-------"), "{}", hand.asked());
    assert_eq!(hand.find("kGooD7"), Vec::<PathBuf>::new());
    assert!(hand.asked().contains("--shields-up") && !hand.asked().contains("--ssh"));
    let mode = std::fs::metadata(hand.folder.join("private/state")).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);

    // It ends by itself, and starts again for an article.
    hand.until("the end", |hand| !hand.runs());
    hand.tap(Tools);
    hand.articles();
    hand.until("the list", |hand| hand.sees(Article(0)));
    hand.tap(Article(0));
    hand.until("the article", |hand| hand.app.doing() == "page");
    assert!(hand.folder.join("kindle/far.md").exists());

    // Another article is not fetched while it is switched off.
    hand.tap(Menu);
    hand.articles();
    hand.tap(Tools);
    hand.tap(Tailscale);
    hand.tap(Switch);
    assert!(hand.sees(Switch) && !hand.sees(Try));
    hand.until("the end", |hand| !hand.runs());
    let before = hand.asked();
    hand.restart();
    hand.now += Duration::from_secs(120);
    hand.articles();
    hand.wait(300);
    hand.tap(Tools);
    hand.tap(Tailscale);
    assert!(!hand.sees(Try) && hand.asked() == before, "it stays off, and is not started");
    // On again without a key, and tried at once.
    hand.tap(Switch);
    assert!(hand.runs() || !hand.sees(Try));
    hand.until("the answer", |hand| hand.sees(Try));
    assert!(hand.asked().len() > before.len() && !hand.asked()[before.len()..].contains("auth-key"));

    // The drive may be taken away at any time after this.
    hand.app.sleep();
    assert!(!hand.runs());
    hand.app.wake();

    // The server's address can be typed, and a wrong one is not taken.
    hand.tap(TypeServer);
    for _ in 0..12 {
        hand.tap(Erase);
    }
    hand.type_key("a:b");
    hand.tap(SaveServer);
    assert_eq!(hand.app.doing(), "server");
    for _ in 0..3 {
        hand.tap(Erase);
    }
    hand.type_key("100.64.0.7");
    hand.tap(SaveServer);
    assert_eq!(hand.app.doing(), "tailscale");
    let kept = std::fs::read_to_string(hand.folder.join("vid-hub.txt")).unwrap();
    assert_eq!(kept, "http://100.64.0.7:4780\n");
    hand.until("the answer", |hand| hand.sees(Try));

    hand.tap(Try);
    hand.until("the answer", |hand| hand.sees(SignOut));
    hand.tap(SignOut);
    assert!(hand.sees(SignOut), "one tap must not sign out");
    hand.tap(SignOut);
    hand.until("the sign-out", |hand| hand.sees(TypeKey));
    assert!(!hand.folder.join("private/state").exists() && !hand.runs());
}

#[test]
fn a_key_can_come_in_a_file() {
    let mut hand = Hand::new("file");
    let file = hand.folder.join("vid-tailscale-key.txt");
    std::fs::write(&file, "tskey-auth-kWrong7CNTRL-aB3dE6gH9jK\n").unwrap();
    hand.articles();
    hand.tap(Tools);
    hand.tap(Tailscale);
    hand.tap(SignInFromFile);
    hand.until("the wrong key", |hand| hand.sees(SignInFromFile));
    assert!(file.exists(), "a key that did not work is left alone");
    std::fs::write(&file, format!("\u{feff}{GOOD}\r\n")).unwrap();
    hand.tap(SignInFromFile);
    hand.until("the sign-in", |hand| hand.sees(Try));
    assert!(!file.exists() && hand.find("kGooD7").is_empty());
}

#[test]
fn without_wifi_nothing_waits() {
    let mut hand = Hand::new("offline");
    std::fs::write(hand.folder.join("vid-tailscale/offline"), "30").unwrap();
    hand.articles();
    hand.tap(Tools);
    hand.tap(Tailscale);
    hand.tap(TypeKey);
    hand.type_key(&GOOD["tskey-auth-".len()..]);
    hand.tap(SignIn);
    hand.until("the start", Hand::runs);
    // Everything else goes on, and closing vid ends it at once.
    hand.tap(Tools);
    hand.articles();
    hand.tap(Home);
    let started = Instant::now();
    hand.app.sleep();
    assert!(started.elapsed() < Duration::from_secs(1) && !hand.runs());
    hand.until("the answer", |hand| hand.find("kGooD7").is_empty());
}
