//! Drawing for vid: a grey canvas and shaped text, including Telugu.

mod canvas;
mod text;

pub use canvas::{Canvas, Image, Rect, turned};
pub use text::{Font, Style, Type};

pub const BLACK: u8 = 0;
/// Secondary text. Dark enough to stay crisp on e-ink.
pub const SOFT: u8 = 0x55;
/// Thin dividing lines.
pub const LINE: u8 = 0xAA;
/// The empty part of a progress bar.
pub const TRACK: u8 = 0xCC;
pub const WHITE: u8 = 0xFF;
