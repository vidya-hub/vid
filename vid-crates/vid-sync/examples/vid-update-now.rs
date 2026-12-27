//! Fetches the newest vid as a Kindle does, and puts it in the place of a program:
//! `vid-update-now <program> <folder for files>`. To see that a version that was given
//! out can be had.

use vid_sync::Web;
use vid_sync::update::{Source, Updater};

fn main() -> vid_sync::Result<()> {
    let mut args = std::env::args().skip(1);
    let (program, folder) = (args.next().ok_or("which program?")?, args.next().ok_or("which folder?")?);
    let roots = concat!(env!("CARGO_MANIFEST_DIR"), "/../vid-kindle/src/vid-roots.txt");
    let updater = Updater::new(Source {
        web: Web::new("/usr/bin/curl".into(), Some(roots.into()), |_| {}).ok_or("no curl")?,
        address: "https://github.com/vidya-hub/vid-updates/releases".into(),
        key: include_str!("../../vid-kindle/src/vid-update-public.txt"),
        program: program.into(),
        folder: folder.into(),
        openssl: "/usr/bin/openssl".into(),
        gunzip: "/usr/bin/gunzip".into(),
        prepare: |_| {},
    });
    let updater = updater.ok_or("something is missing")?;
    let update = updater.job().newest()?;
    println!("version {}, {} bytes, new: {:#?}", update.version, update.size(), update.news);
    updater.job().install(&update)
}
