//! Joins networks through pretend programs of Amazon's, which take the same
//! words and answer in the same way.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::screens::Light;
use vid::ui::Action::{self, *};
use vid::wifi::Keys as Signs;
use vid_hal::touch::Touch;
use vid_sync::wifi::Radio;

const GET: &str = r#"#!/bin/sh
D=$(dirname "$0"); echo "get $*" >> "$D/asked"
[ -f "$D/broken" ] && exit 1
[ "$1" = -i ] && shift
case "$2" in
    wirelessEnable|enable) cat "$D/$2" ;;
    cmState) if [ -s "$D/inside" ]; then echo CONNECTED; else echo READY; fi ;;
    scanState) if [ -f "$D/scanning" ]; then rm "$D/scanning"; echo scanning; else echo idle; fi ;;
esac
"#;

const SET: &str = r#"#!/bin/sh
D=$(dirname "$0"); echo "set $*" >> "$D/asked"
[ -f "$D/broken" ] && exit 1
case "$3" in
    wirelessEnable|enable) echo "$4" > "$D/$3"
        if [ "$4" = 0 ]; then : > "$D/inside"; elif [ -f "$D/known/Home Sweet Home" ]; then echo "Home Sweet Home" > "$D/inside"; fi ;;
    scan) touch "$D/scanning" ;;
    cmConnect) : > "$D/inside"
        case "$4:$(cat "$D/known/$4" 2>/dev/null)" in
            "Home Sweet Home:right & Good" | "Cafe:open") echo "$4" > "$D/inside" ;;
        esac ;;
    deleteProfile) rm -f "$D/known/$4"; [ "$(cat "$D/inside")" = "$4" ] && : > "$D/inside" ;;
esac
exit 0
"#;

const HASH: &str = r#"#!/bin/sh
D=$(dirname "$0"); echo "hash $*" >> "$D/asked"; input=$(cat)
[ -f "$D/broken" ] && exit 1
net() {
    [ -f "$D/known/$2" ] && known=yes || known=no
    printf 'Hash Index: %s\n\tessid = "%s"\n\tsignal = (%s)\n\tsignal_max = (5)\n\tkey_mgmt = "%s"\n\tknown = "%s"\n' "$1" "$2" "$3" "$4" "$known"
}
case "$2" in
    scanList) net 0 "Cafe" 5 NONE; net 1 "Home Sweet Home" 4 WPA-PSK; net 2 "" 5 WPA-PSK; net 3 "Office" 2 WPA-EAP; net 4 "Neighbour" 1 WPA-PSK ;;
    currentEssid) printf 'Hash Index: 0\n\tessid = "%s"\n\tnetid = (0)\n' "$(cat "$D/inside")" ;;
    createProfile) name=$(echo "$input" | sed 's/.*essid = "\([^"]*\)".*/\1/')
        case "$input" in *psk*) echo "$input" | sed 's/.*psk = "\([^"]*\)".*/\1/' > "$D/known/$name" ;; *) echo open > "$D/known/$name" ;; esac ;;
esac
"#;

struct Hand {
    app: App,
    now: Instant,
    folder: PathBuf,
}

fn setup(folder: &Path) -> Setup {
    Setup {
        books: folder.join("books"),
        articles: folder.join("articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: Radio::find(folder.join("lipc"), Duration::from_millis(15)),
        data: folder.into(),
        cache: folder.join("cache"),
        own: Vec::new(),
        disk: |_| None,
        battery: 70,
        light: Some(Light { level: 6, most: 24 }),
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
    fn new(name: &str) -> Hand {
        let folder = std::env::temp_dir().join(format!("vid-wifi-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("lipc/known")).unwrap();
        for (name, text) in [("get", GET), ("set", SET), ("hash", HASH)] {
            let file = folder.join(format!("lipc/lipc-{name}-prop"));
            std::fs::write(&file, text).unwrap();
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        for (name, text) in [("wirelessEnable", "0"), ("enable", "0"), ("inside", "")] {
            std::fs::write(folder.join("lipc").join(name), text).unwrap();
        }
        let now = Instant::now();
        Hand { app: App::new(setup(&folder), now).unwrap(), now, folder }
    }

    fn sees(&self, action: Action) -> bool {
        self.app.areas().iter().any(|(_, other)| *other == action)
    }

    fn tap(&mut self, action: Action) {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action);
        let area = area.unwrap_or_else(|| panic!("{action:?} is not on {}", self.app.doing())).0;
        self.swipe((area.x + area.w / 2, area.y + area.h / 2), 0);
    }

    fn swipe(&mut self, (x, y): (i32, i32), down: i32) {
        let started = Instant::now();
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Move { x, y: y + down }, self.now);
        self.app.touch(Touch::Up { x, y: y + down }, self.now);
        assert!(started.elapsed() < Duration::from_millis(400), "took {:?}", started.elapsed());
        self.app.tick(self.now);
    }

    fn until(&mut self, what: &str, done: impl Fn(&Hand) -> bool) {
        for _ in 0..300 {
            if done(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
        self.picture("late");
        panic!("waited too long for {what} on {}:\n{}", self.app.doing(), self.file("asked"));
    }

    fn write(&mut self, text: &str) {
        for letter in text.chars() {
            if !self.sees(Key(letter)) {
                let signs = [Signs::Small, Signs::Capitals, Signs::Signs];
                for keys in signs.into_iter().cycle().take(6) {
                    if self.sees(Keys(keys)) && !self.sees(Key(letter)) {
                        self.tap(Keys(keys));
                    }
                }
            }
            self.tap(Key(letter));
        }
    }

    fn picture(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let picture = self.app.picture();
            let mut file = format!("P5 {} {} 255\n", picture.width, picture.height).into_bytes();
            file.extend(&picture.pixels);
            std::fs::write(Path::new(&folder).join(format!("wifi-{name}.pgm")), file).unwrap();
        }
    }

    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.folder.join("lipc").join(name)).unwrap_or_default()
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn a_network_is_joined_and_forgotten() {
    let mut hand = Hand::new("join");
    // Down from the top edge, and up again.
    hand.swipe((500, 20), 300);
    assert!(hand.sees(TurnWifi(true)) && hand.sees(LightAt));
    hand.picture("panel-off");
    hand.swipe((500, 400), -300);
    assert!(!hand.sees(TurnWifi(true)));
    hand.tap(Panel(true));
    hand.tap(TurnWifi(true));
    assert!(hand.sees(TurnWifi(false)), "the switch does not wait");
    hand.tap(Wifi);
    hand.picture("turning-on");
    hand.until("the networks", |hand| hand.sees(Network(3)));
    hand.picture("networks");
    // Strongest first: Cafe, Home Sweet Home, Office, Neighbour. The one without a name is left out.
    assert!(!hand.sees(Network(4)) && !hand.sees(AboutNetwork(0)));

    // One with a password, first a wrong one.
    hand.tap(Network(1));
    assert_eq!(hand.app.doing(), "password");
    hand.write("short");
    hand.picture("typing");
    hand.tap(Join);
    hand.until("the reason", |hand| hand.sees(Join));
    hand.write("er one");
    hand.tap(Join);
    hand.picture("joining");
    hand.until("the answer", |hand| hand.sees(Join));
    hand.picture("wrong");
    assert_eq!(hand.app.doing(), "password");
    assert!(!hand.folder.join("lipc/known/Home Sweet Home").exists(), "a wrong password is not kept");
    for _ in "shorter one".chars() {
        hand.tap(Erase);
    }
    hand.write("right & Good");
    hand.picture("signs");
    hand.tap(Join);
    hand.until("the network", |hand| hand.app.doing() == "wifi" && hand.sees(AboutNetwork(0)));
    hand.picture("joined");
    let asked = hand.file("asked");
    assert!(!asked.contains("right") && !asked.contains("short"), "no password is where others can see it");
    assert!(!asked.contains("profileData"), "vid never reads the passwords the Kindle keeps");

    // Back is where it was opened from.
    hand.tap(Back);
    assert_eq!(hand.app.doing(), "home");
    hand.picture("home");
    hand.tap(Panel(true));
    hand.picture("panel");
    hand.tap(TurnWifi(false));
    hand.until("off", |hand| hand.file("enable").trim() == "0" && hand.file("wirelessEnable").trim() == "0");
    // Even while the first is not done.
    hand.tap(TurnWifi(true));
    hand.tap(TurnWifi(false));
    hand.until("off again", |hand| hand.sees(TurnWifi(true)));
    hand.tap(Panel(false));
    hand.tap(Settings);
    hand.picture("settings");
    hand.tap(Wifi);
    hand.picture("off");
    hand.until("the switch", |hand| hand.sees(TurnWifi(true)));
    hand.tap(TurnWifi(true));
    hand.until("the network again", |hand| hand.sees(AboutNetwork(0)));

    // An open one, and back by itself to nothing.
    hand.tap(Network(1));
    hand.until("the cafe", |hand| hand.file("inside").trim() == "Cafe" && hand.sees(FindNetworks));
    hand.tap(Network(0));
    hand.picture("about");
    assert!(hand.sees(ForgetNetwork));
    hand.tap(ForgetNetwork);
    hand.until("nothing", |hand| hand.sees(FindNetworks));
    assert!(!hand.folder.join("lipc/known/Cafe").exists());
    hand.tap(Back);
    assert_eq!(hand.app.doing(), "settings");
}

#[test]
fn a_kindle_that_does_not_answer_does_no_harm() {
    let mut hand = Hand::new("broken");
    std::fs::write(hand.folder.join("lipc/broken"), "").unwrap();
    hand.tap(Panel(true));
    hand.tap(TurnWifi(true));
    hand.until("the message", |hand| hand.sees(Close));
    hand.picture("broken");
    hand.tap(Close);
    hand.tap(Panel(false));
    hand.tap(Settings);
    hand.tap(Wifi);
    hand.tap(Back);
    assert_eq!(hand.app.doing(), "settings");
}

#[test]
fn without_the_programs_there_is_no_wifi() {
    let hand = Hand::new("none");
    std::fs::remove_file(hand.folder.join("lipc/lipc-hash-prop")).unwrap();
    let mut app = App::new(setup(&hand.folder), hand.now).unwrap();
    let area = app.areas().iter().find(|area| area.1 == Settings).unwrap().0;
    let (x, y) = (area.x + 20, area.y + 20);
    app.touch(Touch::Down { x, y }, hand.now);
    app.touch(Touch::Up { x, y }, hand.now);
    assert!(app.doing() == "settings" && !app.areas().iter().any(|area| area.1 == Wifi));
}

/// As soon as Wi-Fi is there, the clock is checked, and the time is that of the
/// machine's time zone until the reader wants another one.
#[test]
fn the_time_comes_by_itself() {
    use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed};
    static ZONE: AtomicI32 = AtomicI32::new(330);
    static CHECKS: AtomicU32 = AtomicU32::new(0);
    let keeper = vid::clock::Keeper {
        zone: || Some(ZONE.load(Relaxed)),
        check: || {
            CHECKS.fetch_add(1, Relaxed);
        },
    };
    let with_clock = |folder: &Path| Setup { clock: Some(keeper), ..setup(folder) };
    let mut hand = Hand::new("clock");
    let begin = |hand: &mut Hand| {
        let next = App::new(with_clock(&hand.folder), hand.now).unwrap();
        std::mem::forget(std::mem::replace(&mut hand.app, next));
        hand.tap(Settings);
        hand.tap(Group(vid::settings::Group::Time));
        hand.app.picture().pixels.clone()
    };
    // The same minute has to be on every picture that is compared.
    let seconds = || std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() % 60;
    while seconds() > 48 {
        std::thread::sleep(Duration::from_millis(200));
    }
    // An earlier vid had it chosen by hand; that no longer counts.
    let india = begin(&mut hand);
    hand.picture("clock");
    assert_eq!(CHECKS.load(Relaxed), 0, "without Wi-Fi nobody can be asked");

    // Another one, which stays after a restart, and back to that of the machine.
    hand.tap(Zone(1));
    let nepal = hand.app.picture().pixels.clone();
    hand.picture("clock-own");
    assert!(nepal != india);
    assert!(begin(&mut hand) == nepal);
    hand.tap(Zone(-1));
    assert!(hand.app.picture().pixels == india);
    assert!(begin(&mut hand) == india);

    // It goes with the machine, also to a time that no country has.
    hand.tap(Settings);
    hand.tap(Wifi);
    hand.tap(TurnWifi(true));
    hand.until("the networks", |hand| hand.sees(Network(3)));
    hand.tap(Back);
    hand.tap(Group(vid::settings::Group::Time));
    std::fs::write(hand.folder.join("lipc/inside"), "Cafe").unwrap();
    ZONE.store(337, Relaxed);
    hand.now += Duration::from_secs(61);
    hand.until("a look at the clock", |hand| CHECKS.load(Relaxed) == 1 && hand.app.picture().pixels != india);
    hand.picture("clock-moved");
    hand.tap(Zone(1));
    hand.tap(Zone(-1));
    // Not again until something has happened.
    for _ in 0..20 {
        hand.now += Duration::from_secs(61);
        std::thread::sleep(Duration::from_millis(10));
        hand.app.tick(hand.now);
    }
    assert_eq!(CHECKS.load(Relaxed), 1);
    hand.app.sleep();
    hand.app.wake();
    hand.until("another look after sleeping", |_| CHECKS.load(Relaxed) == 2);
}
