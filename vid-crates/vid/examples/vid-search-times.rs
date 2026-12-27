//! Times the search inside books: `vid-search-times <book> <words>...`
//! First how long its words take to be read and kept, and then every search.

use std::time::Instant;
use vid::search::Wanted;
use vid::words::{Kept, Making};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let book = args.next().ok_or("which book?")?;
    let file = std::env::temp_dir().join(format!("vid-search-times-{}.words", std::process::id()));
    let start = Instant::now();
    let mut making = Making::start(book.as_ref()).ok_or("it cannot be read")?;
    while making.step() {}
    making.finish().write(&file)?;
    println!("kept after {:.0?}, {} KB", start.elapsed(), file.metadata()?.len() / 1024);
    for typed in args {
        let start = Instant::now();
        let kept = Kept::read(&file).ok_or("it was not kept")?;
        let read = start.elapsed();
        let (_, count) = kept.look(&Wanted::new(&typed), 2, 100);
        println!("{typed}: {count} after {:.1?}, {read:.1?} of it for the file", start.elapsed());
    }
    std::fs::remove_file(file)?;
    Ok(())
}
