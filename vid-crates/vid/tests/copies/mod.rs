//! vid can delete books, and some tests tap anywhere. So no test gets the real books.

use std::path::{Path, PathBuf};

/// Copies the test books into a test's own folder. None if they are missing.
#[allow(dead_code)]
pub fn test_books(folder: &Path) -> Option<PathBuf> {
    let real = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vid-testbooks");
    real.join("war-and-peace.epub").exists().then(|| copy(&real, folder))
}

/// The same for any folder with books, which need not exist.
pub fn copy(books: &Path, folder: &Path) -> PathBuf {
    let mine = folder.join("copies");
    std::fs::create_dir_all(&mine).unwrap();
    for book in std::fs::read_dir(books).into_iter().flatten().flatten() {
        if book.path().is_file() {
            let copy = mine.join(book.file_name());
            std::fs::copy(book.path(), &copy).unwrap();
            // A copy is as old as the book on a Mac, but new on Linux.
            let day = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_766_000_000);
            std::fs::File::options().write(true).open(copy).unwrap().set_modified(day).unwrap();
        }
    }
    mine
}
