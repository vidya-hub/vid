//! Everything vid knows about the Paperwhite 3's hardware and kernel.
//! `unsafe` code lives only here and in `vidpdf`.

pub mod epdc;
#[cfg(target_os = "linux")]
pub mod fb;
#[cfg(target_os = "linux")]
pub mod input;
pub mod shell;
#[cfg(target_os = "linux")]
pub mod sys;
pub mod touch;
