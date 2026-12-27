//! Runs vid's main loop in real time against a pretend Kindle: a screen that
//! takes as long as the real one, a finger, sleep, a cable, and Amazon's
//! programs drawing underneath. Skipped if the test books are missing.

mod pretend;

use pretend::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vid_hal::epdc::Waveform;
use vid_hal::touch::Touch;
use vid_kindle::run::{End, News};

#[test]
fn reading_is_quick_and_then_smooth() {
    let ended = with("reading", |hand| {
        hand.press(NOVEL.0, NOVEL.1);
        hand.settle();
        hand.save("novel");
        assert!(hand.screen.seen().iter().any(|grey| (30..220).contains(grey)), "the page was never smoothed");
        let first = hand.screen.seen();
        let before = hand.screen.count();
        for _ in 0..9 {
            let tapped = Instant::now();
            hand.tap(NEXT.0, NEXT.1);
            wait(250);
            hand.save("quick");
            wait(950);
            let state = hand.screen.state();
            let quick = state.refreshes.iter().find(|refresh| refresh.3 > tapped).unwrap();
            assert!(quick.1 != Waveform::Du, "the page is not smooth at once");
            let took = quick.3 - tapped - Duration::from_millis(70);
            assert!(took < Duration::from_millis(150), "a page took {took:?} to be sent");
        }
        let state = hand.screen.state();
        let turns = &state.refreshes[before..];
        // One tap, one refresh. The first pages of a book can be a few lines far apart,
        // which are shown at the same moment.
        let moments = turns.windows(2).filter(|pair| pair[1].3 - pair[0].3 > Duration::from_millis(40)).count() + 1;
        assert_eq!(moments, 9);
        // Pages take away the traces of the page before. After them comes a list of
        // chapters, where much of the text stays, and that must not be seen to move.
        assert!(turns[..4].iter().all(|refresh| refresh.1 == Waveform::Reagl), "{turns:?}");
        assert!(turns.iter().all(|refresh| !refresh.2 && refresh.1 != Waveform::Du));
        drop(state);
        for _ in 0..9 {
            hand.tap(BACK.0, BACK.1);
            wait(500);
        }
        wait(1500);
        let flashes = hand.screen.state().refreshes[before..].iter().filter(|refresh| refresh.2).count();
        assert_eq!(flashes, 0, "flashes in eighteen pages");
        assert!(hand.screen.seen() == first, "nine pages on and nine back is not the same page");
        assert!(hand.fast.load(Ordering::Relaxed));
        wait(3500);
        assert!(!hand.fast.load(Ordering::Relaxed), "the processor never rests");
        hand.news(News::Drive);
    });
    let Some((end, log, last)) = ended else { return };
    assert_eq!(end, End::Drive);
    assert!(log.contains("touches answered in") && log.contains("the screen needs about"), "{log}");
    assert!(last.contains(&0));
}

#[test]
fn quick_taps_are_all_counted_but_not_all_shown() {
    let ended = with("quick", |hand| {
        hand.press(BOOK.0, BOOK.1);
        hand.press(NEXT.0, NEXT.1);
        let before = hand.screen.count();
        for _ in 0..6 {
            hand.tap(NEXT.0, NEXT.1);
            wait(50);
        }
        wait(2500);
        let shown = hand.screen.count() - before;
        assert!(shown <= 5, "{shown} refreshes for six quick taps");
        let there = hand.screen.seen();
        hand.save("before-taps");
        // Slowly there and back again must agree.
        hand.press(NEXT.0, NEXT.1);
        assert!(hand.screen.seen() != there);
        hand.press(BACK.0, BACK.1);
        assert!(hand.screen.seen() == there);
        for turn in [BACK, NEXT] {
            // At this pace some taps land while the screen is being smoothed.
            for _ in 0..6 {
                hand.tap(turn.0, turn.1);
                wait(450);
            }
        }
        wait(1500);
        hand.save("after-taps");
        assert!(hand.screen.seen() == there, "a quick tap was lost");
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(end, ..)| end == End::Drive));
}

#[test]
fn only_the_sleep_screen_is_drawn_while_asleep() {
    let ended = with("sleep", |hand| {
        hand.press(BOOK.0, BOOK.1);
        hand.press(NEXT.0, NEXT.1);
        let page = hand.screen.seen();
        hand.news(News::Sleep);
        hand.awake.store(false, Ordering::Relaxed);
        wait(2000);
        let asleep = hand.screen.seen();
        hand.save("asleep");
        assert!(asleep != page && hand.screen.state().refreshes.last().unwrap().2, "no sleep screen");
        let before = hand.screen.count();
        hand.press(NEXT.0, NEXT.1);
        hand.news(News::Battery(9));
        hand.news(News::Charging(true));
        hand.news(News::Held);
        wait(2500);
        assert_eq!(hand.screen.count(), before, "vid drew over the sleep screen");
        hand.awake.store(true, Ordering::Relaxed);
        hand.news(News::Wake);
        wait(1500);
        assert!(hand.screen.seen() == page, "another page after waking");
        hand.news(News::Drive);
    });
    let Some((_, log, _)) = ended else { return };
    assert!(log.contains("asleep, sleep screen after") && log.contains("awake, page back"), "{log}");
}

#[test]
fn the_power_menu_makes_it_sleep() {
    let ended = with("power", |hand| {
        // Without the clock, which may go on meanwhile.
        let seen = || hand.screen.seen()[130 * WIDE..].to_vec();
        let home = seen();
        let naps = || hand.naps.load(Ordering::Relaxed);
        hand.news(News::Held);
        wait(1500);
        hand.save("power");
        assert!(hand.stays.load(Ordering::Relaxed), "letting the button go would make it sleep");
        hand.press(60, 700); // Beside the menu
        assert!(!hand.stays.load(Ordering::Relaxed) && seen() == home);
        hand.news(News::Held);
        wait(1500);
        hand.tap(SLEEP.0, SLEEP.1);
        wait(1000);
        // The Kindle has not listened yet, but the reader sees that vid has.
        assert!(naps() == 1 && !hand.stays.load(Ordering::Relaxed));
        assert!(hand.screen.state().refreshes.last().unwrap().2 && seen() != home);
        wait(2200);
        assert_eq!(naps(), 2, "it should be told again");
        hand.awake.store(false, Ordering::Relaxed);
        hand.news(News::Sleep);
        wait(3000);
        assert_eq!(naps(), 2, "another press would wake it");
        hand.awake.store(true, Ordering::Relaxed);
        hand.news(News::Wake);
        wait(1500);
        assert!(seen() == home);
        // A Kindle that does not sleep at all goes on being used.
        hand.news(News::Held);
        wait(1500);
        hand.tap(SLEEP.0, SLEEP.1);
        wait(9000);
        assert!(naps() == 5 && seen() == home);
        // Another one sleeps as soon as the button is down, and has to be woken.
        hand.news(News::Sleep);
        wait(800);
        hand.news(News::Held);
        wait(300);
        assert_eq!(naps(), 6);
        hand.news(News::Wake);
        wait(1500);
        assert!(hand.stays.load(Ordering::Relaxed));
        hand.press(RESTART.0, RESTART.1);
    });
    assert!(ended.is_none_or(|(end, log, _)| end == End::Restart && log.contains("does not go to sleep")));
}

#[test]
fn other_programs_are_drawn_over_again() {
    let ended = with("cover", |hand| {
        let home = hand.screen.seen();
        hand.screen.scribble(0..60); // a status bar
        wait(2500);
        assert!(hand.screen.seen() == home, "the status bar stayed");
        let before = hand.screen.count();
        let repair = hand.screen.state().refreshes[before - 1];
        assert!(!repair.2 && repair.0.y == 0 && repair.0.h < 80, "the repair was {repair:?}");
        wait(2500);
        assert_eq!(hand.screen.count(), before, "the screen refreshes for no reason");
        // A program that never gives up must not make the screen flicker forever.
        for _ in 0..40 {
            hand.screen.scribble(0..60);
            wait(150);
        }
        let fights = hand.screen.count() - before;
        assert!((1..=3).contains(&fights), "{fights} refreshes in six seconds");
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(_, log, _)| log.contains("another program")));
}

#[test]
fn holding_highlights_and_the_light_and_restarting_work() {
    let ended = with("hold", |hand| {
        hand.press(PLAY.0, PLAY.1);
        for _ in 0..3 {
            hand.press(NEXT.0, NEXT.1);
        }
        let plain = hand.screen.seen();
        // A finger reports its position about a hundred times a second.
        hand.news(News::Touch(Touch::Down { x: 300, y: 420 }));
        wait(700);
        for step in 0..100 {
            hand.news(News::Touch(Touch::Move { x: 300 + step * 3, y: 420 + step }));
            wait(10);
        }
        hand.news(News::Touch(Touch::Up { x: 600, y: 520 }));
        wait(2000);
        hand.save("highlight");
        let state = hand.screen.state();
        // Quick while the finger moves, then smooth once.
        assert!(state.refreshes.iter().filter(|refresh| refresh.1 == Waveform::Du).count() > 1);
        assert_eq!(state.refreshes.last().unwrap().1, Waveform::Gl16);
        drop(state);
        assert!(hand.screen.seen() != plain, "no highlight");
        // A tap anywhere puts the handles away; a slow one refreshes once too.
        let before = hand.screen.count();
        hand.news(News::Touch(Touch::Down { x: 540, y: 1300 }));
        wait(300);
        hand.news(News::Touch(Touch::Up { x: 540, y: 1300 }));
        wait(1500);
        let state = hand.screen.state();
        let away = &state.refreshes[before..];
        // At once, even if in several places.
        assert!(!away.is_empty() && away.iter().all(|refresh| refresh.3 - away[0].3 < Duration::from_millis(40)));
        drop(state);
        hand.press(536, 60);
        hand.press(935, 1060);
        hand.save("light");
        assert!((18..24).contains(&*hand.light.lock().unwrap()), "far along the bar of the light");
        hand.press(100, 60); // Home
        hand.press(965, 1390); // Settings
        hand.save("settings");
        hand.press(845, 708); // Power
        hand.press(RESTART.0, RESTART.1);
    });
    assert!(ended.is_none_or(|(end, ..)| end == End::Restart));
}

#[test]
fn steps_of_the_text_size_are_quick_and_never_flash() {
    let ended = with("size", |hand| {
        hand.press(PLAY.0, PLAY.1);
        for _ in 0..3 {
            hand.press(NEXT.0, NEXT.1);
        }
        hand.press(536, 60);
        let page = |seen: &[u8]| seen[200 * WIDE..700 * WIDE].to_vec();
        let old = page(&hand.screen.seen());
        let before = hand.screen.count();
        let tapped = Instant::now();
        for x in [780, 880, 960] {
            hand.tap(x, 1164); // Larger text
            wait(230);
        }
        wait(2500);
        hand.save("larger");
        let state = hand.screen.state();
        let steps = &state.refreshes[before..];
        // The bar follows the finger at once.
        assert!(steps[0].3 - tapped < Duration::from_millis(200), "the first step took {:?}", steps[0].3 - tapped);
        assert!(steps[0].1 == Waveform::Du && steps[0].0.h < 60, "{:?}", steps[0]);
        // The page follows once, smoothly.
        let pages: Vec<_> = steps.iter().filter(|refresh| refresh.0.y < 700).collect();
        assert!(pages.len() == 1 && matches!(pages[0].1, Waveform::Gl16 | Waveform::Reagl), "{pages:?}");
        assert!(steps.iter().all(|refresh| !refresh.2), "a flash");
        assert!(steps.last().unwrap().1 != Waveform::Du);
        drop(state);
        assert!(page(&hand.screen.seen()) != old, "the page did not change");
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(end, _, last)| end == End::Drive && last.contains(&0)));
}

#[test]
fn dragging_and_pinching_are_quick_and_never_flash() {
    let ended = with("drag", |hand| {
        // The covers in the fourth row are held, then pulled to the top.
        hand.news(News::Touch(Touch::Down { x: 410, y: 890 }));
        wait(2200);
        let before = hand.screen.count();
        for step in 0..100 {
            hand.news(News::Touch(Touch::Move { x: 410, y: 890 - step * 7 }));
            wait(10);
        }
        wait(500);
        hand.save("dragging");
        let state = hand.screen.state();
        let drag = &state.refreshes[before..];
        assert!((2..=6).contains(&drag.len()), "{} refreshes", drag.len());
        assert!(drag.iter().all(|refresh| refresh.1 == Waveform::Du && !refresh.2), "{drag:?}");
        drop(state);
        let before = hand.screen.count();
        hand.news(News::Touch(Touch::Up { x: 410, y: 197 }));
        wait(2000);
        let state = hand.screen.state();
        let dropped = &state.refreshes[before..];
        assert!(dropped.len() == 1 && dropped[0].1 != Waveform::Du && !dropped[0].2, "{dropped:?}");
        drop(state);
        hand.press(900, 66); // Save
        hand.press(170, 280); // The first of the covers, now at the top
        let before = hand.screen.count();
        for step in 0..60 {
            hand.news(News::Touch(Touch::Pinch { apart: 300 + step * 3, x: 536, y: 700 }));
            wait(10);
        }
        hand.news(News::Touch(Touch::PinchEnd));
        wait(2500);
        let state = hand.screen.state();
        let pinch = &state.refreshes[before..];
        // Dots while the fingers move, then the page once.
        assert!(pinch.iter().all(|refresh| !refresh.2), "a flash");
        let (last, dots) = pinch.split_last().unwrap();
        assert!(last.1 != Waveform::Du && last.0.h > 900, "{pinch:?}");
        assert!(!dots.is_empty() && dots.iter().all(|refresh| refresh.0.h < 140), "{pinch:?}");
        drop(state);
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(end, log, _)| end == End::Drive && !log.contains("slow")));
}

#[test]
fn typing_is_quick_and_smooth_in_the_first_pause() {
    let ended = with("typing", |hand| {
        hand.press(402, 1386); // Library
        hand.press(875, 61); // Search
        let before = hand.screen.count();
        for key in [(1017, 1071), (268, 1071), (107, 1177), (268, 1071)] {
            hand.tap(key.0, key.1);
            wait(450);
        }
        let state = hand.screen.state();
        let keys = &state.refreshes[before..];
        assert!(keys.len() >= 4 && keys.iter().all(|refresh| refresh.1 == Waveform::Du && !refresh.2), "{keys:?}");
        drop(state);
        // The search is still open, and nobody has to close it to read the names.
        wait(1500);
        let state = hand.screen.state();
        assert!(state.refreshes.last().unwrap().1 != Waveform::Du, "what was typed stays rough");
        drop(state);
        hand.save("typed");
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(end, _, last)| end == End::Drive && last.contains(&0)));
}

#[test]
fn the_dark_theme_is_as_quick_and_quiet() {
    let ended = with("dark", |hand| {
        let bright = || {
            let seen = hand.screen.seen();
            seen.iter().map(|&dot| u64::from(dot)).sum::<u64>() / seen.len() as u64
        };
        hand.press(965, 1390); // Settings
        assert!(bright() > 200);
        let before = hand.screen.count();
        hand.press(226, 388); // Dark
        hand.save("dark-settings");
        let changes: Vec<bool> = hand.screen.state().refreshes[before..].iter().map(|refresh| refresh.2).collect();
        assert_eq!(changes, [true], "one flash takes the old one away");
        assert!(bright() < 55);
        hand.press(107, 1390); // Home
        hand.press(NOVEL.0, NOVEL.1);
        hand.settle();
        let (first, before) = (hand.screen.seen(), hand.screen.count());
        for _ in 0..6 {
            let tapped = Instant::now();
            hand.tap(1056, 1250); // Beside the text, which has links
            wait(1200);
            let state = hand.screen.state();
            let quick = state.refreshes.iter().find(|refresh| refresh.3 > tapped).unwrap();
            let took = quick.3 - tapped - Duration::from_millis(70);
            assert!(took < Duration::from_millis(150), "a page took {took:?} to be sent");
        }
        let state = hand.screen.state();
        // The panel was told about the dots beside the letters, and they are still black.
        let (mut beside, mut ready) = (0, 0);
        for at in (1..TALL - 1).flat_map(|y| (1..WIDE - 1).map(move |x| y * STRIDE + x)) {
            let around = [at - STRIDE, at, at + STRIDE].into_iter().flat_map(|at| at - 1..=at + 1);
            if state.seen[at] == 0 && around.into_iter().any(|at| state.seen[at] > 0x40) {
                beside += 1;
                ready += u32::from(state.known[at] == 0x11);
            } else {
                assert!(state.known[at] != 0x11 || state.seen[at] == 0, "a dot is almost black and seen");
            }
        }
        // Those where the page before had a letter are only black so far.
        assert!(beside > 10_000 && ready * 10 > beside * 6, "{ready} of {beside} dots are ready");
        drop(state);
        hand.save("dark-page");
        for _ in 0..6 {
            hand.tap(16, 1250);
            wait(700);
        }
        wait(1500);
        assert!(hand.screen.seen() == first && bright() < 80);
        // What another program draws is taken away here as well, and nothing else is.
        hand.screen.scribble(0..60);
        wait(2500);
        assert!(hand.screen.seen() == first, "the status bar stayed");
        let calm = hand.screen.count();
        wait(2500);
        assert_eq!(hand.screen.count(), calm, "the screen refreshes for no reason");
        let state = hand.screen.state();
        // Nothing ever flashes, letters come first, and their greys at the same time.
        let ours = &state.refreshes[before..];
        let known = [Waveform::DuFirm, Waveform::Gl16Dark];
        assert!(ours.iter().all(|refresh| !refresh.2 && known.contains(&refresh.1)), "{ours:?}");
        for pair in ours.windows(2).filter(|pair| pair[1].1 == Waveform::Gl16Dark && pair[0].0 == pair[1].0) {
            assert!(pair[0].1 == Waveform::DuFirm && pair[1].3 - pair[0].3 < Duration::from_millis(60), "{pair:?}");
        }
        drop(state);
        hand.news(News::Drive);
    });
    assert!(ended.is_none_or(|(end, ..)| end == End::Drive));
}
