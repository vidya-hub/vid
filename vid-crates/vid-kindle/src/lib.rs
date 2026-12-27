//! Runs vid on the Kindle: when to refresh the screen and how, and what to do
//! about touches, sleep and the USB cable. The hardware itself is in `vid-hal`.

pub mod kindle;
pub mod panel;
pub mod run;

/// Where new versions of vid come from, see `vid-tools/vid-release.sh`.
pub const UPDATES: &str = "https://github.com/vidya-hub/vid-updates/releases";
