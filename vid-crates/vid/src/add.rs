//! The widget that brings things in: one tile, with a small picture for each
//! place books and articles can come from.

use crate::sources::Source;
use crate::ui::{Action, Painter, ROUND, off, sans, serif};
use vid_gfx::{LINE, Rect, Style, WHITE};

/// The places, the most useful first. The tile shows all of them if it can.
const ALL: [(&str, Action); 8] = [
    ("Receive", Action::Receive),
    ("Web page", Action::TypePage),
    ("Folders", Action::Folders),
    ("Your server", Action::ImportArticles),
    ("Gutenberg", Action::Shop(Source::Gutenberg)),
    ("Wikisource", Action::Shop(Source::Wikisource)),
    ("Archive", Action::Shop(Source::Archive)),
    ("Wikipedia", Action::Shop(Source::Wikipedia)),
];
/// A small tile has the libraries behind one picture.
const FEW: [(&str, Action); 4] = [ALL[0], ALL[1], ALL[2], ("Free books", Action::Import)];

/// Whether something from Home brings in articles; None if it is about
/// something else.
pub fn brings_articles(action: Action) -> Option<bool> {
    match action {
        Action::TypePage | Action::Shop(Source::Wikipedia) => Some(true),
        Action::Receive | Action::Folders | Action::Shop(_) => Some(false),
        _ => None,
    }
}

/// What works on this machine.
#[derive(Clone, Copy, Debug)]
pub struct Ways {
    pub web: bool,
    pub nearby: bool,
}

/// How many beside each other, and how many rows, for a tile of this size.
fn fit(area: Rect) -> (i32, i32) {
    let (wide, tall) = ((area.w / 200).max(1), (area.h / 200).max(1));
    let columns = match wide {
        1 => 1,
        2 if tall == 1 => 3,
        2 => 2,
        _ => 4,
    };
    let all = ALL.len() as i32;
    let rows = if columns * tall >= all { all / columns } else { tall.min((FEW.len() as i32 + columns - 1) / columns) };
    (columns, rows)
}

pub fn tile(p: &mut Painter, ways: Ways, area: Rect) {
    p.canvas.round_box(area, ROUND + 8, 3, LINE, WHITE);
    let (columns, rows) = fit(area);
    let places = if columns * rows >= ALL.len() as i32 { &ALL[..] } else { &FEW[..] };
    let inside = area.inset(10);
    let (wide, tall) = (inside.w / columns, inside.h / rows);
    let size = (wide.min(tall) as f32 / 140.0).clamp(1.15, 1.7);
    for (i, &(name, action)) in places.iter().take((columns * rows) as usize).enumerate() {
        let (column, row) = (i as i32 % columns, i as i32 / columns);
        let cell = Rect::new(inside.x + column * wide, inside.y + row * tall, wide, tall);
        let works = match action {
            Action::Receive => ways.nearby,
            Action::TypePage | Action::Shop(_) => ways.web,
            _ => true,
        };
        let style = if works { sans(27) } else { off(sans(27)) };
        // The picture and its name together are in the middle.
        let (x, high) = (cell.x + wide / 2, (24.0 * size) as i32);
        let top = cell.y + (tall - (2 * high + 48)) / 2;
        sign(p, action, (x, top + high), size, style.grey);
        p.left(x - p.text.width(name, style) / 2, top + 2 * high + 42, name, style);
        if works {
            p.on(cell, action);
        }
    }
}

/// The small pictures, drawn with lines like those in the bar. At size 1 they
/// reach 24 to each side.
fn sign(p: &mut Painter, action: Action, (x, y): (i32, i32), size: f32, ink: u8) {
    let letter = match action {
        Action::Shop(Source::Wikipedia) => "W",
        Action::Shop(Source::Wikisource) => "\u{c05}",
        _ => "",
    };
    if !letter.is_empty() {
        // The Telugu letter is only as tall as a small one of ours.
        let tall = if letter == "W" { 50.0 } else { 72.0 };
        let style = Style { grey: ink, ..serif((size * tall) as i32) };
        return p.middle(Rect::new(x - 60, y - 30, 120, 60), letter, style);
    }
    let mut shape = |corners: &[(f32, f32)], grey: u8| {
        let at = |(dx, dy): &(f32, f32)| (x as f32 + dx * size, y as f32 + dy * size);
        p.canvas.shape(&corners.iter().map(at).collect::<Vec<_>>(), grey);
    };
    let block = |x: f32, y: f32, w: f32, h: f32| [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
    let round = |w: f32, h: f32| {
        let at = |i: i32| (i as f32 * std::f32::consts::TAU / 48.0).sin_cos();
        (0..48).map(at).map(|(sin, cos)| (w * cos, h * sin)).collect::<Vec<_>>()
    };
    match action {
        Action::Receive => {
            shape(&block(-2.0, -22.0, 4.0, 22.0), ink);
            shape(&[(-10.0, -4.0), (10.0, -4.0), (0.0, 8.0)], ink);
            shape(
                &[
                    (-22.0, 3.0),
                    (-18.0, 3.0),
                    (-18.0, 17.0),
                    (18.0, 17.0),
                    (18.0, 3.0),
                    (22.0, 3.0),
                    (22.0, 21.0),
                    (-22.0, 21.0),
                ],
                ink,
            );
        }
        Action::TypePage => {
            shape(&round(22.0, 22.0), ink);
            shape(&round(18.5, 18.5), WHITE);
            shape(&round(10.5, 20.0), ink);
            shape(&round(7.2, 18.5), WHITE);
            shape(&block(-20.0, -1.7, 40.0, 3.4), ink);
        }
        Action::Folders => {
            shape(&[(-23.0, -18.0), (-7.0, -18.0), (-1.0, -12.0), (23.0, -12.0), (23.0, 18.0), (-23.0, 18.0)], ink);
            shape(&[(-19.0, -14.0), (-8.6, -14.0), (-2.6, -8.0), (19.0, -8.0), (19.0, 14.0), (-19.0, 14.0)], WHITE);
        }
        Action::ImportArticles => {
            for top in [-20.0, 2.0] {
                shape(&block(-22.0, top, 44.0, 18.0), ink);
                shape(&block(-18.5, top + 3.5, 37.0, 11.0), WHITE);
                shape(&block(-14.0, top + 6.5, 5.0, 5.0), ink);
                shape(&block(2.0, top + 7.25, 12.0, 3.5), ink);
            }
        }
        Action::Shop(Source::Archive) => {
            shape(&[(0.0, -22.0), (23.0, -9.0), (23.0, -6.0), (-23.0, -6.0), (-23.0, -9.0)], ink);
            for left in [-17.0, -2.5, 12.0] {
                shape(&block(left, -3.0, 5.0, 17.0), ink);
            }
            shape(&block(-23.0, 17.0, 46.0, 4.0), ink);
        }
        // An open book.
        _ => {
            for side in [-1.0, 1.0] {
                let page = |corners: [(f32, f32); 6]| corners.map(|(x, y)| (x * side, y));
                shape(&page([(0.0, -12.0), (8.0, -17.0), (24.0, -17.0), (24.0, 14.0), (9.0, 14.0), (0.0, 19.0)]), ink);
                shape(&page([(1.8, -9.0), (9.0, -13.2), (20.2, -13.2), (20.2, 10.2), (8.0, 10.2), (1.8, 13.6)]), WHITE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{HEIGHT, WIDTH};
    use vid_gfx::{Canvas, Type};

    fn seen(w: i32, h: i32, web: bool) -> Vec<Action> {
        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
        let mut p = Painter::new(&mut canvas, &mut text);
        // As large as so many cells of Home.
        let area = Rect::new(65, 140, w * 243 - 44, h * 239 - 36);
        tile(&mut p, Ways { web, nearby: true }, area);
        for (i, (touch, action)) in p.touch.iter().enumerate() {
            assert!(touch.w >= 130 && touch.h >= 160, "{action:?} is hard to hit: {touch:?}");
            assert!(
                touch.x >= area.x
                    && touch.y >= area.y
                    && touch.right() <= area.right()
                    && touch.bottom() <= area.bottom()
            );
            let over =
                |b: &Rect| b.x < touch.right() && touch.x < b.right() && b.y < touch.bottom() && touch.y < b.bottom();
            assert!(!p.touch[..i].iter().any(|(other, _)| over(other)));
        }
        p.touch.iter().map(|(_, action)| *action).collect()
    }

    #[test]
    fn the_tile_uses_the_room_it_has() {
        for (w, h, count) in [
            (1, 1, 1),
            (2, 1, 3),
            (3, 1, 4),
            (4, 1, 4),
            (1, 2, 2),
            (1, 5, 4),
            (2, 2, 4),
            (2, 4, 8),
            (3, 2, 8),
            (4, 2, 8),
            (4, 5, 8),
        ] {
            assert_eq!(seen(w, h, true).len(), count, "{w} by {h}");
            assert_eq!(seen(w, h, true)[0], Action::Receive);
        }
        // Without the internet only what does not need it can be tapped.
        assert_eq!(seen(4, 2, false), [Action::Receive, Action::Folders, Action::ImportArticles]);
    }
}
