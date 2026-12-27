//! Patterns for covers without a picture. A name always gets the same one, so a
//! book can be known by it.

use std::f32::consts::TAU;
use vid_gfx::{Canvas, Rect, WHITE};

const KINDS: u32 = 6;

/// A number that is always the same for a name.
fn seed(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |seed, byte| (seed ^ u32::from(byte)).wrapping_mul(0x0100_0193))
}

/// Fills an area with square tiles, `across` of them side by side.
pub fn draw(canvas: &mut Canvas, area: Rect, across: i32, name: &str, ink: u8) {
    canvas.fill(area, WHITE);
    let mut chance = seed(name) | 1;
    let mut next = move |below: u32| {
        chance ^= chance << 13;
        chance ^= chance >> 17;
        chance ^= chance << 5;
        (chance >> 8) % below
    };
    let kind = next(KINDS);
    let down = (area.h * across + area.w / 2) / area.w;
    for row in 0..down {
        for column in 0..across {
            let (x, y) = (area.x + column * area.w / across, area.y + row * area.h / down);
            let right = area.x + (column + 1) * area.w / across;
            let bottom = area.y + (row + 1) * area.h / down;
            tile(canvas, Rect::new(x, y, right - x, bottom - y), kind, next(4), ink);
        }
    }
}

fn tile(canvas: &mut Canvas, area: Rect, kind: u32, turn: u32, ink: u8) {
    let at = |x: f32, y: f32| (area.x as f32 + x * area.w as f32, area.y as f32 + y * area.h as f32);
    // Part of a circle, in turns from the right and downwards.
    let arc = |(x, y): (f32, f32), r: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=16)
            .map(|i| (from + (to - from) * i as f32 / 16.0) * TAU)
            .map(|a| at(x + r * a.cos(), y + r * a.sin()))
            .collect()
    };
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let corner = |i: u32| corners[(turn + i) as usize % 4];
    match kind {
        // Halves
        0 => canvas.shape(&[0, 1, 2].map(|i| at(corner(i).0, corner(i).1)), ink),
        // Quarters of a circle
        1 => {
            let mut shape = arc(corner(0), 1.0, turn as f32 / 4.0, (turn + 1) as f32 / 4.0);
            shape.push(at(corner(0).0, corner(0).1));
            canvas.shape(&shape, ink);
        }
        // Dots of four sizes
        2 => canvas.shape(&arc((0.5, 0.5), 0.12 + 0.1 * turn as f32, 0.0, 1.0), ink),
        // A weave
        3 => {
            for line in [0.08, 0.41, 0.74] {
                let (a, b) =
                    if turn < 2 { ((0.0, line), (1.0, line + 0.17)) } else { ((line, 0.0), (line + 0.17, 1.0)) };
                canvas.shape(&[at(a.0, a.1), at(b.0, a.1), at(b.0, b.1), at(a.0, b.1)], ink);
            }
        }
        // Arches
        4 => {
            for (r, grey) in [(0.48, ink), (0.33, WHITE), (0.18, ink)] {
                let up = turn < 2;
                let from = if up { 0.5 } else { 0.0 };
                canvas.shape(&arc((0.5, if up { 1.0 } else { 0.0 }), r, from, from + 0.5), grey);
            }
        }
        // Diamonds
        _ => {
            let sizes: &[f32] = if turn.is_multiple_of(2) { &[0.5] } else { &[0.5, 0.3] };
            for (i, &r) in sizes.iter().enumerate() {
                let shape = [at(0.5, 0.5 - r), at(0.5 + r, 0.5), at(0.5, 0.5 + r), at(0.5 - r, 0.5)];
                canvas.shape(&shape, if i == 0 { ink } else { WHITE });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_its_pattern_and_stays_inside() {
        let picture = |name: &str, area: Rect| {
            let mut canvas = Canvas::new(200, 200);
            draw(&mut canvas, area, 4, name, 0);
            canvas.pixels
        };
        let area = Rect::new(20, 30, 120, 61);
        let mut seen = Vec::new();
        for i in 0..40 {
            let name = format!("Book {i}");
            let pixels = picture(&name, area);
            assert!(pixels == picture(&name, area));
            for (at, &pixel) in pixels.iter().enumerate() {
                assert!(pixel == 255 || area.contains(at as i32 % 200, at as i32 / 200), "{name} goes too far");
            }
            assert!(pixels.contains(&0));
            if !seen.contains(&pixels) {
                seen.push(pixels);
            }
        }
        assert!(seen.len() > 35);
        for area in [Rect::new(0, 0, 1, 1), Rect::new(190, 190, 30, 30), Rect::new(0, 0, 3, 200)] {
            picture("", area);
        }
    }
}
