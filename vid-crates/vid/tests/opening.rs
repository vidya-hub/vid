//! Opening books that take a long time. In a program of its own, because the delay
//! is for every book.

mod copies;

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::ui::Action::{self, *};
use vid_hal::touch::Touch;

struct Hand {
    app: App,
    now: Instant,
}

impl Hand {
    fn wait(&mut self, ms: u64) {
        for _ in 0..ms / 20 {
            std::thread::sleep(Duration::from_millis(20));
            self.now += Duration::from_millis(20);
            self.app.tick(self.now);
        }
    }

    fn at(&mut self, x: i32, y: i32) {
        self.app.touch(Touch::Down { x, y }, self.now);
        self.app.touch(Touch::Up { x, y }, self.now);
        self.app.tick(self.now);
    }

    fn find(&self, action: Action) -> Option<(i32, i32)> {
        let area = self.app.areas().iter().rev().find(|(_, other)| *other == action)?.0;
        Some((area.x + area.w / 2, area.y + area.h / 2))
    }

    /// How long the screen did not answer.
    fn tap(&mut self, action: Action) -> Duration {
        let (x, y) = self.find(action).unwrap_or_else(|| panic!("{action:?} is not on the screen"));
        let begun = Instant::now();
        self.at(x, y);
        begun.elapsed()
    }

    fn keep(&self, name: &str) {
        if let Ok(folder) = std::env::var("VID_PICTURES") {
            let file = [b"P5 1072 1448 255\n".to_vec(), self.app.picture().pixels.clone()].concat();
            std::fs::write(Path::new(&folder).join(format!("{name}.pgm")), file).unwrap();
        }
    }
}

#[test]
fn a_slow_book_never_freezes_the_screen() {
    let folder = std::env::temp_dir().join(format!("vid-opening-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let Some(books) = copies::test_books(&folder) else { return };
    let now = Instant::now();
    let setup = Setup {
        books,
        articles: folder.join("vid-articles"),
        drive: folder.join("drive"),
        web: None,
        hub: folder.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: folder.clone(),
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
    };
    let mut hand = Hand { app: App::new(setup, now).unwrap(), now };
    hand.wait(1500);
    hand.tap(Library);
    hand.tap(Books);
    let before = hand.app.picture().pixels.clone();

    vid_reader::SLOWER.store(2500, Ordering::Relaxed);
    let soon = Duration::from_millis(1100);
    assert!(hand.tap(Open(0)) < soon, "the screen stood still");
    hand.keep("opening");
    assert!(hand.app.late() && hand.app.doing() == "library" && hand.app.picture().pixels != before);
    // Another tap at the same place does not call it off, but Cancel does, at once.
    hand.at(536, 1300);
    assert!(hand.app.late());
    assert!(hand.tap(Close) < Duration::from_millis(200));
    assert!(!hand.app.late() && hand.app.picture().pixels == before);
    hand.wait(3000);
    assert!(hand.app.picture().pixels == before, "a book came that was called off");

    // Without that it is there by itself.
    hand.tap(Open(0));
    assert_eq!(hand.app.doing(), "library");
    hand.wait(3000);
    assert!(!hand.app.late() && hand.app.doing() == "page");
    // It goes on getting pages ready. Closing it for another book does not wait for that.
    let menu = hand.find(Menu).expect("the middle of a page");
    hand.at(menu.0, menu.1);
    hand.tap(Home);
    hand.tap(Library);
    assert!(hand.tap(Open(1)) < soon, "closing a book stopped everything");
    assert!(hand.app.late());
    hand.wait(3000);
    assert_eq!(hand.app.doing(), "page");
    vid_reader::SLOWER.store(0, Ordering::Relaxed);
    drop(hand);
    let _ = std::fs::remove_dir_all(&folder);
}
