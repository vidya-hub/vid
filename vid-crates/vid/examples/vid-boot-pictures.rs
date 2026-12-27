//! Draws the pictures for the start into a folder, as PGM files.
//! See vid-tools/vid-draw-boot.sh.

use vid::ui::{HEIGHT, Painter, WIDTH, sans, serif, soft};
use vid_gfx::{BLACK, Canvas, Rect, Type, WHITE};

/// A leaf between two points, as wide as `wide` in its middle, with its vein.
fn leaf(p: &mut Painter, from: (f32, f32), to: (f32, f32), wide: f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let long = dx.hypot(dy);
    let side = |t: f32, out: f32| {
        // Fuller near the stem than at the tip.
        let out = out * wide / 2.0 * (std::f32::consts::PI * t.powf(0.85)).sin();
        (from.0 + dx * t - dy / long * out, from.1 + dy * t + dx / long * out)
    };
    let edge = |i: i32| i as f32 / 32.0;
    let around: Vec<_> =
        (0..=32).map(|i| side(edge(i), 1.0)).chain((0..=32).rev().map(|i| side(edge(i), -1.0))).collect();
    p.canvas.shape(&around, BLACK);
    let vein = |i: i32, out: f32| side(0.06 + edge(i) * 0.66, out * 0.07);
    let vein: Vec<_> = (0..=32).map(|i| vein(i, 1.0)).chain((0..=32).rev().map(|i| vein(i, -1.0))).collect();
    p.canvas.shape(&vein, WHITE);
}

/// The name, with a leaf for the dot. `y` is the line it stands on.
fn name(p: &mut Painter, y: i32, size: i32) {
    let style = serif(size);
    let (v, i, d) = (p.text.width("v", style), p.text.width("\u{131}", style), p.text.width("d", style));
    let x = (WIDTH - v - i - d) / 2;
    p.left(x, y, "v", style);
    p.left(x + v, y, "\u{131}", style);
    p.left(x + v + i, y, "d", style);
    let at = |part: f32| part * size as f32;
    let (x, y) = ((x + v) as f32 + i as f32 * 0.42, y as f32);
    leaf(p, (x - at(0.03), y - at(0.60)), (x + at(0.13), y - at(0.83)), at(0.13));
}

/// "OS" below the name, small and with room between the letters.
fn os(p: &mut Painter, y: i32) {
    let (style, gap) = (sans(52), 34);
    let (o, s) = (p.text.width("O", style), p.text.width("S", style));
    // The name leans a little to the left of the middle.
    let x = (WIDTH - o - gap - s) / 2 - 3;
    p.left(x, y, "O", style);
    p.left(x + o + gap, y, "S", style);
}

/// An open book, 1 being 48 pixels wide.
fn open_book(p: &mut Painter, (x, y): (f32, f32), size: f32) {
    let mut page = |corners: &[(f32, f32)], grey: u8| {
        for side in [-1.0, 1.0] {
            let at = |(dx, dy): &(f32, f32)| (x + dx * side * size, y + dy * size);
            p.canvas.shape(&corners.iter().map(at).collect::<Vec<_>>(), grey);
        }
    };
    page(&[(0.0, -12.0), (8.0, -16.0), (24.0, -16.0), (24.0, 13.0), (9.0, 13.0), (0.0, 17.5)], BLACK);
    page(&[(0.9, -10.4), (8.6, -14.1), (22.1, -14.1), (22.1, 11.1), (8.5, 11.1), (0.9, 14.9)], WHITE);
}

fn save(canvas: &Canvas, area: Rect, folder: &str, name: &str) {
    let part = canvas.taken(area).expect("it is on the canvas");
    let mut file = format!("P5 {} {} 255\n", area.w, area.h).into_bytes();
    file.extend(&part.pixels);
    std::fs::write(format!("{folder}/{name}.pgm"), file).unwrap();
}

fn main() {
    let folder = std::env::args().nth(1).expect("vid-boot-pictures <folder>");
    let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
    let whole = canvas.area();
    let mut p = Painter::new(&mut canvas, &mut text);
    // 1: only the name, with OS below it.
    p.canvas.fill(whole, WHITE);
    name(&mut p, 790, 340);
    os(&mut p, 890);
    save(p.canvas, whole, &folder, "vid-boot-1");
    // 2: a book with a leaf in it, and the name.
    p.canvas.fill(whole, WHITE);
    open_book(&mut p, (WIDTH as f32 / 2.0, 640.0), 7.0);
    leaf(&mut p, (536.0, 545.0), (610.0, 372.0), 84.0);
    let style = serif(110);
    p.left((WIDTH - p.text.width("vid", style)) / 2, 930, "vid", style);
    save(p.canvas, whole, &folder, "vid-boot-2");
    // 3: a field of leaves around the name.
    p.canvas.fill(whole, WHITE);
    for row in 0..12 {
        for column in 0..9 {
            let (x, y) = (56 + column * 120, 64 + row * 120);
            if (3..9).contains(&row) && (1..8).contains(&column) {
                continue;
            }
            let (x, y) = (x as f32, y as f32);
            let lean = if (row + column) % 2 == 0 { 1.0 } else { -1.0 };
            leaf(&mut p, (x - 30.0 * lean, y + 36.0), (x + 30.0 * lean, y - 36.0), 46.0);
        }
    }
    name(&mut p, 780, 260);
    save(p.canvas, whole, &folder, "vid-boot-3");
    // What may be said below it, at SAY in vid.sh. That is white in all three.
    let say = Rect::new(136, 950, 800, 144);
    for (file, first, second) in [
        ("drive", "The drive is with a computer", "Unplug the Kindle to start vid"),
        ("stopped", "vid stopped three times", "The Kindle restarts with Amazon\u{2019}s screens"),
    ] {
        p.canvas.fill(whole, WHITE);
        let middle = |p: &Painter, text: &str, style| (WIDTH - p.text.width(text, style)) / 2;
        let x = middle(&p, first, sans(36));
        p.left(x, 60, first, sans(36));
        let x = middle(&p, second, soft(sans(32)));
        p.left(x, 112, second, soft(sans(32)));
        save(p.canvas, Rect { y: 0, ..say }, &folder, &format!("vid-say-{file}"));
    }
}
