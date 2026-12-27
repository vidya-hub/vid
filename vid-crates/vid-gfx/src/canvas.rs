//! Grey pixels, 0 being black and 255 white.

use ab_glyph_rasterizer::{Rasterizer, point};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    pub const fn right(self) -> i32 {
        self.x + self.w
    }

    pub const fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub const fn inset(self, by: i32) -> Rect {
        Rect::new(self.x + by, self.y + by, self.w - 2 * by, self.h - 2 * by)
    }

    /// The part of it that lies in another one.
    pub fn within(self, other: Rect) -> Rect {
        self.overlap(other)
    }

    fn overlap(self, other: Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        if right <= x || bottom <= y { Rect::default() } else { Rect::new(x, y, right - x, bottom - y) }
    }
}

/// A picture such as a cover.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    /// Another number for every picture, so that it can be known again without
    /// looking at all of it. A copy has the same one.
    pub number: u64,
}

impl PartialEq for Image {
    fn eq(&self, other: &Image) -> bool {
        (self.width, self.height, &self.pixels) == (other.width, other.height, &other.pixels)
    }
}

impl Eq for Image {}

impl Image {
    pub fn new(width: usize, height: usize, pixels: Vec<u8>) -> Image {
        assert_eq!(pixels.len(), width * height);
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        Image { width, height, pixels, number: NUMBER.fetch_add(1, Ordering::Relaxed) }
    }

    pub fn crop(&self, area: Rect) -> Image {
        let area = area.overlap(Rect::new(0, 0, self.width as i32, self.height as i32));
        let columns = area.x as usize..area.right() as usize;
        let rows = self.pixels.chunks_exact(self.width.max(1)).skip(area.y as usize).take(area.h as usize);
        let pixels = rows.flat_map(|row| &row[columns.clone()]).copied().collect();
        Image::new(area.w as usize, area.h as usize, pixels)
    }

    /// Shrinks to fill `width` x `height`, leaving out what does not fit: the
    /// bottom, or both sides. A smaller picture stays smaller.
    pub fn filled(&self, width: usize, height: usize) -> Image {
        let scale = (width as f32 / self.width as f32).max(height as f32 / self.height as f32).min(1.0);
        let w = ((width as f32 / scale).round() as usize).min(self.width);
        let h = ((height as f32 / scale).round() as usize).min(self.height);
        self.crop(Rect::new((self.width - w) as i32 / 2, 0, w as i32, h as i32)).fitted(width, height)
    }

    /// Uses only the sixteen greys of the screen, and spreads what is lost over the
    /// dots around, so that skies and faces have no steps.
    pub fn for_paper(mut self) -> Image {
        let wide = self.width;
        // What the rows still have to make up for, in sixteenths of a grey.
        let (mut here, mut below) = (vec![0i32; wide + 2], vec![0i32; wide + 2]);
        for row in self.pixels.chunks_exact_mut(wide.max(1)) {
            for (x, pixel) in row.iter_mut().enumerate() {
                let wanted = (i32::from(*pixel) + here[x + 1] / 16).clamp(0, 255);
                let shown = (wanted + 8) / 17 * 17;
                *pixel = shown as u8;
                let lost = wanted - shown;
                here[x + 2] += 7 * lost;
                below[x] += 3 * lost;
                below[x + 1] += 5 * lost;
                below[x + 2] += lost;
            }
            std::mem::swap(&mut here, &mut below);
            below.fill(0);
        }
        self
    }

    /// Shrinks to fit inside `width` x `height`, averaging the pixels.
    pub fn fitted(&self, width: usize, height: usize) -> Image {
        let scale = (width as f32 / self.width as f32).min(height as f32 / self.height as f32).min(1.0);
        let size = |length: usize| ((length as f32 * scale).round() as usize).max(1);
        let (w, h) = (size(self.width), size(self.height));
        let span = |i: usize, small: usize, large: usize| {
            let start = i * large / small;
            start..((i + 1) * large / small).clamp(start + 1, large)
        };
        let mut pixels = Vec::with_capacity(w * h);
        let columns: Vec<_> = (0..w).map(|x| span(x, w, self.width)).collect();
        // Whole rows are added up first, which a processor does many dots at a time.
        let mut sums = vec![0u32; self.width];
        for y in 0..h {
            let rows = span(y, h, self.height);
            let tall = rows.len() as u32;
            sums.fill(0);
            for row in self.pixels[rows.start * self.width..rows.end * self.width].chunks_exact(self.width) {
                sums.iter_mut().zip(row).for_each(|(sum, &pixel)| *sum += u32::from(pixel));
            }
            pixels.extend(
                columns
                    .iter()
                    .map(|columns| (sums[columns.clone()].iter().sum::<u32>() / (columns.len() as u32 * tall)) as u8),
            );
        }
        Image::new(w, h, pixels)
    }
}

/// Everything is drawn in black on white. In a `dark` one black and white change
/// places on the way to the screen, which costs nothing there, because every dot is
/// copied anyway. Pictures are turned around here, and so look as they should then.
pub struct Canvas {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
    pub dark: bool,
}

/// What a dot is changed with on its way to the screen.
pub const fn turned(dark: bool) -> u8 {
    if dark { 0xFF } else { 0 }
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Canvas {
        Canvas { width, height, pixels: vec![255; (width * height) as usize], dark: false }
    }

    pub fn area(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    fn rows(&mut self, area: Rect) -> impl Iterator<Item = &mut [u8]> {
        let area = area.overlap(self.area());
        let columns = area.x as usize..area.right() as usize;
        let rows = self.pixels.chunks_exact_mut(self.width as usize);
        rows.skip(area.y as usize).take(area.h as usize).map(move |row| &mut row[columns.clone()])
    }

    pub fn fill(&mut self, area: Rect, grey: u8) {
        self.rows(area).for_each(|row| row.fill(grey));
    }

    /// The dots as the screen shows them.
    pub fn seen(&self) -> Vec<u8> {
        let turn = turned(self.dark);
        self.pixels.iter().map(|pixel| pixel ^ turn).collect()
    }

    /// Swaps black and white.
    pub fn invert(&mut self, area: Rect) {
        self.rows(area).flatten().for_each(|pixel| *pixel = 255 - *pixel);
    }

    /// Draws the inside edge of `area`.
    pub fn frame(&mut self, area: Rect, thick: i32, grey: u8) {
        self.fill(Rect { h: thick, ..area }, grey);
        self.fill(Rect { y: area.bottom() - thick, h: thick, ..area }, grey);
        self.fill(Rect { w: thick, ..area }, grey);
        self.fill(Rect { x: area.right() - thick, w: thick, ..area }, grey);
    }

    /// Darkens an area like a marker pen: white becomes `grey`, black stays.
    pub fn shade(&mut self, area: Rect, grey: u8) {
        self.rows(area).flatten().for_each(|pixel| *pixel = (*pixel as u32 * grey as u32 / 255) as u8);
    }

    /// Fills `area` with rounded corners.
    pub fn round(&mut self, area: Rect, radius: i32, grey: u8) {
        let r = radius.clamp(0, area.w.min(area.h).max(0) / 2);
        self.fill(Rect::new(area.x + r, area.y, area.w - 2 * r, area.h), grey);
        self.fill(Rect::new(area.x, area.y + r, r, area.h - 2 * r), grey);
        self.fill(Rect::new(area.right() - r, area.y + r, r, area.h - 2 * r), grey);
        self.corners(area, r, grey, false);
    }

    /// A rounded box with an outline `thick` wide.
    pub fn round_box(&mut self, area: Rect, radius: i32, thick: i32, line: u8, inside: u8) {
        self.round(area, radius, line);
        self.round(area.inset(thick), radius - thick, inside);
    }

    /// Rounds off something already drawn, by painting `paper` over its corners.
    pub fn trim(&mut self, area: Rect, radius: i32, paper: u8) {
        self.corners(area, radius, paper, true);
    }

    /// A rounded line along the inside edge of `area`, which keeps what is in it.
    /// With `dash` more than 0, the straight sides are that long and as far apart.
    pub fn outline(&mut self, area: Rect, radius: i32, thick: i32, dash: i32, grey: u8) {
        let r = radius.clamp(0, area.w.min(area.h).max(0) / 2);
        let sides = [(area.w - 2 * r, true), (area.h - 2 * r, false)];
        for (long, across) in sides {
            // An odd number of pieces, so that each side is even.
            let pieces = if dash > 0 { ((long / dash).max(1) - 1) / 2 * 2 + 1 } else { 1 };
            for i in (0..pieces).step_by(2) {
                let (from, to) = (long * i / pieces, long * (i + 1) / pieces);
                for far in [false, true] {
                    let side = if across {
                        let y = if far { area.bottom() - thick } else { area.y };
                        Rect::new(area.x + r + from, y, to - from, thick)
                    } else {
                        let x = if far { area.right() - thick } else { area.x };
                        Rect::new(x, area.y + r + from, thick, to - from)
                    };
                    self.fill(side, grey);
                }
            }
        }
        self.bends(area, r, grey, |inside| {
            let edge = |r: f32| (r - inside + 0.5).clamp(0.0, 1.0);
            edge(r as f32) - edge((r - thick) as f32)
        });
    }

    /// Makes every other dot white, so that something looks half there.
    pub fn fade(&mut self, area: Rect) {
        for (y, row) in self.rows(area).enumerate() {
            row.iter_mut().skip(y % 2).step_by(2).for_each(|pixel| *pixel = 255);
        }
    }

    fn corners(&mut self, area: Rect, r: i32, grey: u8, outside: bool) {
        self.bends(area, r, grey, |away| {
            let inside = (r as f32 - away + 0.5).clamp(0.0, 1.0);
            if outside { 1.0 - inside } else { inside }
        });
    }

    /// Paints the four corners. `ink` says how much, by the distance from the
    /// centre of the corner's circle.
    fn bends(&mut self, area: Rect, r: i32, grey: u8, ink: impl Fn(f32) -> f32) {
        for (right, below) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut mask = Vec::with_capacity((r * r) as usize);
            for j in 0..r {
                for i in 0..r {
                    let across = if right { i as f32 + 0.5 } else { (r - i) as f32 - 0.5 };
                    let down = if below { j as f32 + 0.5 } else { (r - j) as f32 - 0.5 };
                    mask.push((ink(across.hypot(down)) * 255.0) as u8);
                }
            }
            let x = if right { area.right() - r } else { area.x };
            let y = if below { area.bottom() - r } else { area.y };
            self.stamp(&mask, r as usize, x, y, grey);
        }
    }

    /// What has been drawn in an area, if all of it is on the canvas.
    pub fn taken(&self, area: Rect) -> Option<Image> {
        if area.w <= 0 || area.h <= 0 || area.overlap(self.area()) != area {
            return None;
        }
        let columns = area.x as usize..area.right() as usize;
        let rows = self.pixels.chunks_exact(self.width as usize).skip(area.y as usize).take(area.h as usize);
        let pixels = rows.flat_map(|row| &row[columns.clone()]).copied().collect();
        Some(Image::new(area.w as usize, area.h as usize, pixels))
    }

    /// A picture, which looks the same in the dark.
    pub fn picture(&mut self, image: &Image, x: i32, y: i32) {
        self.put(image, x, y);
        if self.dark {
            self.invert(Rect::new(x, y, image.width as i32, image.height as i32));
        }
    }

    /// Something that was drawn on a canvas like this one.
    pub fn put(&mut self, image: &Image, x: i32, y: i32) {
        let shown = Rect::new(x, y, image.width as i32, image.height as i32).overlap(self.area());
        let (left, top) = ((shown.x - x) as usize, (shown.y - y) as usize);
        for (row, out) in self.rows(shown).enumerate() {
            let start = (top + row) * image.width + left;
            out.copy_from_slice(&image.pixels[start..start + out.len()]);
        }
    }

    /// Fills a closed shape with smooth edges.
    pub fn shape(&mut self, corners: &[(f32, f32)], grey: u8) {
        // Exact enough, and then a shape looks the same wherever it is.
        let corners: Vec<_> =
            corners.iter().map(|c| ((c.0 * 64.0).round() / 64.0, (c.1 * 64.0).round() / 64.0)).collect();
        let low = |pick: fn(&(f32, f32)) -> f32| corners.iter().map(pick).fold(f32::MAX, f32::min).floor();
        let high = |pick: fn(&(f32, f32)) -> f32| corners.iter().map(pick).fold(f32::MIN, f32::max).ceil();
        let (x, y) = (low(|c| c.0), low(|c| c.1));
        let (w, h) = ((high(|c| c.0) - x) as usize + 1, (high(|c| c.1) - y) as usize + 1);
        let mut shape = Rasterizer::new(w, h);
        for (i, a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            shape.draw_line(point(a.0 - x, a.1 - y), point(b.0 - x, b.1 - y));
        }
        let mut cover = vec![0u8; w * h];
        shape.for_each_pixel(|i, amount| cover[i] = (amount.min(1.0) * 255.0) as u8);
        self.stamp(&cover, w, x as i32, y as i32, grey);
    }

    /// Lays ink through a mask, 255 being solid.
    pub(crate) fn stamp(&mut self, mask: &[u8], width: usize, x: i32, y: i32, grey: u8) {
        if width == 0 {
            return;
        }
        let shown = Rect::new(x, y, width as i32, (mask.len() / width) as i32).overlap(self.area());
        let (left, top) = ((shown.x - x) as usize, (shown.y - y) as usize);
        for (row, out) in self.rows(shown).enumerate() {
            let mask = &mask[(top + row) * width + left..];
            for (pixel, &amount) in out.iter_mut().zip(mask) {
                let (old, amount) = (*pixel as i32, amount as i32);
                *pixel = (old + (grey as i32 - old) * amount / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawing_outside_the_canvas_is_clipped() {
        let mut canvas = Canvas::new(10, 10);
        canvas.fill(Rect::new(-5, -5, 8, 8), 0);
        canvas.fill(Rect::new(20, 20, 5, 5), 0);
        canvas.fill(Rect::new(8, 2, -4, 3), 0);
        assert_eq!(canvas.pixels.iter().filter(|&&p| p == 0).count(), 9);
        let image = Image::new(4, 4, vec![7; 16]);
        canvas.picture(&image, 8, 8);
        canvas.picture(&image, -20, 3);
        assert_eq!(canvas.pixels.iter().filter(|&&p| p == 7).count(), 4);
        canvas.shape(&[(-4.0, -4.0), (30.0, -4.0), (30.0, 30.0), (-4.0, 30.0)], 100);
        assert!(canvas.pixels.iter().all(|&p| p == 100));
    }

    #[test]
    fn in_the_dark_only_pictures_stay_as_they_are() {
        let mut canvas = Canvas::new(8, 8);
        canvas.dark = true;
        canvas.fill(Rect::new(0, 0, 8, 1), 0);
        canvas.picture(&Image::new(2, 2, vec![10, 20, 30, 40]), 3, 3);
        let copy = canvas.taken(Rect::new(3, 3, 2, 2)).unwrap();
        canvas.put(&copy, 6, 6);
        let seen = canvas.seen();
        assert_eq!((seen[0], seen[8]), (255, 0));
        assert_eq!([seen[27], seen[28], seen[35], seen[36]], [10, 20, 30, 40]);
        assert_eq!([seen[54], seen[55], seen[62], seen[63]], [10, 20, 30, 40]);
    }

    #[test]
    fn pictures_for_paper_keep_their_brightness() {
        let grey = |level: u8| Image::new(64, 64, vec![level; 64 * 64]).for_paper().pixels;
        for level in [0, 100, 140, 200, 255] {
            let pixels = grey(level);
            assert!(pixels.iter().all(|pixel| pixel % 17 == 0));
            let middle = pixels.iter().map(|&pixel| u32::from(pixel)).sum::<u32>() / pixels.len() as u32;
            assert!(middle.abs_diff(level.into()) <= 1, "{level} became {middle}");
        }
    }

    #[test]
    fn rounded_boxes_keep_their_edges_and_lose_their_corners() {
        let at = |canvas: &Canvas, x: i32, y: i32| canvas.pixels[(y * canvas.width + x) as usize];
        let mut canvas = Canvas::new(60, 40);
        canvas.round_box(Rect::new(5, 5, 50, 30), 10, 3, 0, 200);
        assert_eq!([at(&canvas, 5, 5), at(&canvas, 54, 5), at(&canvas, 5, 34), at(&canvas, 54, 34)], [255; 4]);
        assert_eq!([at(&canvas, 30, 5), at(&canvas, 5, 20), at(&canvas, 54, 20), at(&canvas, 30, 34)], [0; 4]);
        assert_eq!(at(&canvas, 30, 20), 200);
        // Too large a radius makes a pill, and off-screen parts are clipped.
        canvas.round(Rect::new(-30, 30, 200, 40), 500, 9);
        canvas.fill(canvas.area(), 0);
        canvas.trim(Rect::new(0, 0, 60, 40), 12, 255);
        assert_eq!((at(&canvas, 0, 0), at(&canvas, 59, 39), at(&canvas, 12, 0)), (255, 255, 0));
    }

    #[test]
    fn outlines_keep_what_is_inside_and_fading_keeps_half() {
        let at = |canvas: &Canvas, x: i32, y: i32| canvas.pixels[(y * canvas.width + x) as usize];
        let mut canvas = Canvas::new(100, 80);
        canvas.fill(canvas.area(), 100);
        canvas.outline(Rect::new(10, 10, 80, 60), 10, 4, 0, 0);
        assert_eq!([at(&canvas, 50, 10), at(&canvas, 50, 13), at(&canvas, 10, 40), at(&canvas, 89, 40)], [0; 4]);
        assert_eq!([at(&canvas, 50, 14), at(&canvas, 50, 40), at(&canvas, 10, 10), at(&canvas, 20, 20)], [100; 4]);
        canvas.fill(canvas.area(), 255);
        canvas.outline(Rect::new(0, 0, 100, 80), 10, 4, 10, 0);
        let row: Vec<bool> = (10..90).map(|x| at(&canvas, x, 0) == 0).collect();
        assert!(row[0] && row[79] && row.iter().filter(|black| **black).count() < 60);
        canvas.fill(canvas.area(), 0);
        canvas.fade(Rect::new(10, 10, 20, 20));
        assert_eq!(canvas.pixels.iter().filter(|&&pixel| pixel == 255).count(), 200);
    }

    #[test]
    fn shapes_look_the_same_everywhere() {
        let draw = |x: i32, y: i32| {
            let mut canvas = Canvas::new(1000, 400);
            let circle = |i: i32| (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
            let corners = (0..16).map(circle).map(|(a, b)| (x as f32 + 40.0 + a * 33.3, y as f32 + 40.0 + b * 33.3));
            canvas.shape(&corners.collect::<Vec<_>>(), 0);
            canvas.taken(Rect::new(x, y, 80, 80)).unwrap()
        };
        assert!([(3, 9), (500, 20), (919, 319)].iter().all(|&(x, y)| draw(x, y) == draw(0, 0)));
        assert!(Canvas::new(9, 9).taken(Rect::new(1, 1, 9, 2)).is_none());
    }

    #[test]
    fn pictures_shrink_and_crop() {
        let image = Image::new(4, 2, vec![0, 0, 200, 200, 0, 0, 200, 200]);
        assert_eq!(image.fitted(2, 2), Image::new(2, 1, vec![0, 200]));
        assert_eq!(image.crop(Rect::new(1, 1, 2, 9)), Image::new(2, 1, vec![0, 200]));
        assert_eq!(image.fitted(100, 100), image);
    }
}
