//! How much room is left on the drive, what takes it, and making room. Only books,
//! articles and what vid can make again are ever deleted, and nothing outside their
//! folders.

use crate::app::{Setup, stamp};
use crate::articles::work;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

/// Free and total bytes of the drive that holds a path.
pub type Disk = fn(&Path) -> Option<(u64, u64)>;

pub struct Storage {
    books: PathBuf,
    articles: PathBuf,
    own: Vec<PathBuf>,
    cache: PathBuf,
    disk: Disk,
    background: fn(),
    /// Free and total bytes, once known.
    pub drive: Option<(u64, u64)>,
    pub sizes: Option<Sizes>,
    /// Whether everything is being added up, and the answer.
    looking: Option<(bool, Receiver<Answer>)>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub books: u64,
    pub articles: u64,
    /// vid itself, with its places, notes and covers.
    pub own: u64,
    /// The files of both folders, as they are named there, the largest first.
    pub files: Vec<File>,
    /// What vid has kept and can make again.
    pub spare: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct File {
    pub article: bool,
    pub name: String,
    pub size: u64,
}

/// Every book and article: its number, and where it is.
pub type Known = Vec<(i64, PathBuf)>;

type Answer = (Option<(u64, u64)>, Option<Sizes>);

impl Storage {
    pub fn new(setup: &Setup) -> Storage {
        let mut storage = Storage {
            books: setup.books.clone(),
            articles: setup.articles.clone(),
            own: setup.own.clone(),
            cache: setup.cache.clone(),
            disk: setup.disk,
            background: setup.background,
            drive: None,
            sizes: None,
            looking: None,
        };
        storage.start(None, false);
        storage
    }

    /// Asks for the free space, and for the size of everything if it is told what
    /// there is. The first answer about a drive may take the system a moment. With
    /// `clear`, what vid can make again is deleted before that.
    pub fn start(&mut self, known: Option<Known>, clear: bool) {
        let all = known.is_some();
        if self.looking.as_ref().is_some_and(|(looking, _)| (*looking || !all) && !clear) {
            return;
        }
        let (books, articles, own, disk) = (self.books.clone(), self.articles.clone(), self.own.clone(), self.disk);
        let cache = self.cache.clone();
        let answer = work(self.background, move || {
            let sizes = known.map(|known| {
                let mut kept = spare(&cache, &known);
                if clear {
                    kept.retain(|(path, _)| std::fs::remove_file(path).is_err());
                }
                let (mut found, mut others) = (Vec::new(), Vec::new());
                walk(&books, Path::new(""), &[], 0, &mut found);
                let in_books = total(&found);
                walk(&articles, Path::new(""), &[], 0, &mut others);
                let in_articles = total(&others);
                let file = |article| move |(name, size)| File { article, name, size };
                let mut files: Vec<File> = found.into_iter().map(file(false)).collect();
                files.extend(std::mem::take(&mut others).into_iter().map(file(true)));
                for folder in &own {
                    walk(folder, Path::new(""), &[&books, &articles], 0, &mut others);
                }
                files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
                Sizes {
                    books: in_books,
                    articles: in_articles,
                    own: total(&others),
                    files,
                    spare: kept.iter().map(|file| file.1).sum(),
                }
            });
            (disk(&books), sizes)
        });
        self.looking = answer.map(|answer| (all, answer));
    }

    /// Gives a quick answer the chance to come before anything is drawn.
    pub fn wait(&mut self, patience: Duration) {
        let answer = self.looking.as_ref().and_then(|(_, answer)| answer.recv_timeout(patience).ok());
        if let Some(answer) = answer {
            self.take(answer);
        }
    }

    /// True if something on the screen may have changed.
    pub fn look(&mut self) -> bool {
        match self.looking.as_ref().map(|(_, answer)| answer.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => false,
            Some(Err(TryRecvError::Disconnected)) => {
                self.looking = None;
                false
            }
            Some(Ok(answer)) => self.take(answer),
        }
    }

    fn take(&mut self, (drive, sizes): Answer) -> bool {
        self.looking = None;
        let before = self.free();
        let news = sizes.is_some() && sizes != self.sizes;
        self.drive = drive;
        self.sizes = sizes.or(self.sizes.take());
        news || self.free() != before
    }

    /// Such as "2.6 GB free".
    pub fn free(&self) -> String {
        self.drive.map_or("Room on the drive".into(), |(free, _)| format!("{} free", size(free)))
    }
}

fn total(files: &[(String, u64)]) -> u64 {
    files.iter().map(|file| file.1).sum()
}

/// Every file inside a folder and the room it takes, without following links.
fn walk(root: &Path, inside: &Path, but: &[&Path], depth: u32, files: &mut Vec<(String, u64)>) {
    let folder = root.join(inside);
    if but.contains(&folder.as_path()) {
        return;
    }
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(about) = entry.metadata() else { continue };
        let path = inside.join(entry.file_name());
        if about.is_dir() && depth < 12 {
            walk(root, &path, but, depth + 1, files);
        } else if about.is_file() {
            files.push((path.to_string_lossy().into_owned(), about.blocks() * 512));
        }
    }
}

/// What is kept in the cache for books that are gone or have changed, and page counts
/// and texts, which only take a moment to make again. Never a cover that is in use:
/// those are only made when a book is new.
fn spare(cache: &Path, known: &[(i64, PathBuf)]) -> Vec<(PathBuf, u64)> {
    let used = |(id, path): &(i64, PathBuf)| stamp(path).map(|stamp| format!("{id}-{stamp}."));
    let used: Vec<String> = known.iter().filter_map(used).collect();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(about) = entry.metadata() else { continue };
        let of_a_book = name.split_once('-').is_some_and(|(id, _)| id.parse::<i64>().is_ok());
        let again = [".index", ".text", ".words", ".new", ".part"].iter().any(|ending| name.ends_with(ending));
        if of_a_book && about.is_file() && (again || !used.iter().any(|used| name.starts_with(used))) {
            files.push((entry.path(), about.blocks() * 512));
        }
    }
    files
}

/// Deletes everything that is kept in the cache for one book.
pub fn forget(cache: &Path, id: i64) {
    let start = format!("{id}-");
    for entry in std::fs::read_dir(cache).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with(&start) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Deletes a file in a folder. Refuses whatever could lead out of it.
pub fn remove(folder: &Path, file: &str) -> std::io::Result<()> {
    let refuse = |why: &str| Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, why));
    let name = Path::new(file);
    if file.is_empty() || !name.components().all(|part| matches!(part, Component::Normal(_))) {
        return refuse("it is not in vid\u{2019}s folder");
    }
    let path = folder.join(name);
    if !path.symlink_metadata()?.is_file() {
        return refuse("it is not a file");
    }
    if !path.parent().unwrap_or(folder).canonicalize()?.starts_with(folder.canonicalize()?) {
        return refuse("it is not in vid\u{2019}s folder");
    }
    std::fs::remove_file(path)
}

/// Bytes as people say them, counted in thousands as on the computer.
pub fn size(bytes: u64) -> String {
    match bytes {
        0 => "0 KB".into(),
        1..950_000 => format!("{} KB", bytes.div_ceil(1000)),
        950_000..999_500_000 => format!("{} MB", (bytes + 500_000) / 1_000_000),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_short() {
        for (bytes, words) in [
            (0, "0 KB"),
            (1, "1 KB"),
            (949_000, "949 KB"),
            (950_000, "1 MB"),
            (31_400_000, "31 MB"),
            (999_499_999, "999 MB"),
            (999_500_000, "1.0 GB"),
            (3_260_000_000, "3.3 GB"),
        ] {
            assert_eq!(size(bytes), words);
        }
    }

    #[test]
    fn nothing_outside_the_folder_is_ever_deleted() {
        let root = std::env::temp_dir().join(format!("vid-remove-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("vid-books/deep")).unwrap();
        std::fs::create_dir_all(root.join("other")).unwrap();
        for file in ["vid-books/a.epub", "vid-books/deep/b.pdf", "other/keep.epub", "vid.db"] {
            std::fs::write(root.join(file), "x").unwrap();
        }
        let books = root.join("vid-books");
        std::os::unix::fs::symlink(root.join("other"), books.join("way-out")).unwrap();
        std::os::unix::fs::symlink(root.join("vid.db"), books.join("link.epub")).unwrap();
        let whole = root.join("vid.db").to_string_lossy().into_owned();
        for file in ["", ".", "..", "../vid.db", "deep/../../vid.db", "way-out/keep.epub", "link.epub", "deep", &whole]
        {
            assert!(remove(&books, file).is_err(), "{file} was deleted");
        }
        assert!(root.join("vid.db").exists() && root.join("other/keep.epub").exists());
        remove(&books, "deep/b.pdf").unwrap();
        remove(&books, "a.epub").unwrap();
        assert!(!books.join("a.epub").exists() && !books.join("deep/b.pdf").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn covers_in_use_are_not_spare() {
        let root = std::env::temp_dir().join(format!("vid-spare-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let book = root.join("a.epub");
        std::fs::write(&book, "x").unwrap();
        let stamp = stamp(&book).unwrap();
        let keep =
            [format!("7-{stamp}.cover"), format!("7-{stamp}.glance"), "vid-articles.list".into(), "a.epub".into()];
        let spares = [
            format!("7-{stamp}-443-ragged.index"),
            format!("7-{stamp}.text"),
            "7-1-1.cover".into(),
            "8-1-1.glance".into(),
        ];
        for file in keep.iter().chain(&spares) {
            std::fs::write(root.join(file), "x").unwrap();
        }
        let mut found: Vec<String> = spare(&root, &[(7, book)])
            .into_iter()
            .map(|(path, _)| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        found.sort();
        let mut spares = spares.to_vec();
        spares.sort();
        assert_eq!(found, spares);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn folders_inside_are_counted_once_and_links_not_at_all() {
        let root = std::env::temp_dir().join(format!("vid-storage-{}", std::process::id()));
        for folder in ["vid-books/deep", "vid-articles", "data"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["vid-books/a.epub", "vid-books/deep/b.pdf", "vid-articles/c.md", "data/vid.db"] {
            std::fs::write(root.join(file), vec![1; 50_000]).unwrap();
        }
        std::os::unix::fs::symlink(&root, root.join("data/again")).unwrap();
        let mut files = Vec::new();
        let (books, articles) = (root.join("vid-books"), root.join("vid-articles"));
        walk(&root, Path::new(""), &[&books, &articles], 0, &mut files);
        assert_eq!(files.iter().map(|file| file.0.as_str()).collect::<Vec<_>>(), ["data/vid.db"]);
        assert!((50_000..200_000).contains(&total(&files)));
        files.clear();
        walk(&books, Path::new(""), &[], 0, &mut files);
        assert_eq!(files.len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }
}
