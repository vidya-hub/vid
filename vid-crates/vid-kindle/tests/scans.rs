//! Turning the pages of a scanned book faster than the Kindle can draw them.
//! In a program of its own, because the delay is for every book.

mod pretend;

use pretend::*;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use vid_hal::epdc::Waveform;
use vid_kindle::run::{End, News};

/// The scan is the large book on Home.
#[test]
fn a_slow_scan_never_gets_stuck() {
    let ended = with("scan", |hand| {
        // About what a page of the scan takes on the Kindle.
        vid_reader::SLOWER.store(1000, Ordering::Relaxed);
        hand.press(BOOK.0, BOOK.1);
        wait(9000);
        // The next pages are ready, so a reader at a brisk pace never waits.
        for _ in 0..4 {
            let (before, tapped) = (hand.screen.count(), Instant::now());
            hand.tap(NEXT.0, NEXT.1);
            wait(900);
            let state = hand.screen.state();
            assert_eq!(state.refreshes.len(), before + 1, "one refresh a page");
            let took = state.refreshes[before].3 - tapped;
            assert!(took < Duration::from_millis(250), "a prepared page took {took:?}");
        }
        // Now much faster than pages can be drawn, and past those that are ready.
        let tapped = Instant::now();
        for _ in 0..12 {
            hand.tap(NEXT.0, NEXT.1);
            wait(180);
        }
        let stopped = Instant::now();
        hand.save("skimming");
        let before = hand.screen.count();
        wait(3500);
        hand.save("skimmed");
        let state = hand.screen.state();
        let shown: Vec<_> = state.refreshes.iter().filter(|refresh| refresh.3 > tapped).collect();
        // Something answers each second, and no more than the last page is waited for.
        for pair in shown.windows(2).take_while(|pair| pair[1].3 < stopped) {
            assert!(
                pair[1].3 - pair[0].3 < Duration::from_millis(900),
                "nothing moved for {:?}",
                pair[1].3 - pair[0].3
            );
        }
        assert!(shown.iter().any(|refresh| refresh.1 == Waveform::Du && refresh.0.h < 60), "the number never moved");
        let last = shown.last().unwrap();
        assert!(last.1 != Waveform::Du);
        assert!(last.3 - stopped < Duration::from_millis(2400), "the last page took {:?}", last.3 - stopped);
        assert!(state.refreshes.len() - before <= 3, "pages nobody asked for were shown");
        drop(state);
        // The taps are all used up: nothing goes on turning by itself.
        let (still, seen) = (hand.screen.count(), hand.screen.seen());
        wait(2500);
        assert!(hand.screen.count() == still && hand.screen.seen() == seen, "pages turned by themselves");
        vid_reader::SLOWER.store(0, Ordering::Relaxed);
        hand.news(News::Drive);
    });
    let Some((end, log, last)) = ended else { return };
    assert_eq!(end, End::Drive);
    assert!(log.contains("touches answered in"), "{log}");
    assert!(last.iter().any(|&grey| grey < 120), "the last page is blank");
}
