//! The folder of articles.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use vid_sync::clean::{self, Article, join};
use vid_sync::{HELLO, Item, file_name};

/// Only the newest are listed; the Kindle's drive and list are small.
const MOST: usize = 500;
/// Larger files are not articles, and larger pictures not for a Kindle.
const MOST_BYTES: u64 = 10 << 20;
const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "gif", "bmp", "svg", "webp"];

pub struct Folder {
    root: PathBuf,
    /// What was found in each file, so that asking for the list again is quick.
    known: Mutex<HashMap<String, Known>>,
}

/// What an article says about itself. Its pictures are looked for every time,
/// because they may be sent later than the article.
#[derive(Clone)]
struct Known {
    item: Item,
    wanted: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Markdown,
    Html,
    Picture,
}

fn kind(path: &str) -> Option<Kind> {
    let ending = path.rsplit_once('.')?.1.to_lowercase();
    match ending.as_str() {
        "md" => Some(Kind::Markdown),
        "html" | "htm" => Some(Kind::Html),
        ending => PICTURES.contains(&ending).then_some(Kind::Picture),
    }
}

impl Folder {
    pub fn new(root: &Path) -> std::io::Result<Folder> {
        let root = root.canonicalize()?;
        fs::read_dir(&root)?;
        Ok(Folder { root, known: Mutex::default() })
    }

    /// The whole list, newest first, as vid reads it.
    pub fn list(&self) -> String {
        let mut files = Vec::new();
        self.look(String::new(), 0, &mut files);
        // The newest, and among those of the same second by name.
        files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        files.truncate(MOST);
        let old = std::mem::take(&mut *self.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        let mut known = HashMap::new();
        let mut items = Vec::new();
        for (path, changed, size) in files {
            let stamp = format!("{size}-{changed}");
            let about = match old.get(&path) {
                Some(about) if about.item.stamp == stamp => about.clone(),
                _ => match self.article(&path) {
                    Some(article) => about(&path, stamp, changed, article),
                    None => continue,
                },
            };
            items.push(self.with_pictures(&about));
            known.insert(path, about);
        }
        *self.known.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = known;
        items.sort_by(|a, b| b.day.cmp(&a.day));
        let lines = items.iter().map(|item| item.line() + "\n");
        format!("{HELLO}\n{}", lines.collect::<String>())
    }

    /// An article, cleaned, or a picture as it is. None for anything else.
    pub fn file(&self, path: &str) -> Option<Vec<u8>> {
        match kind(path)? {
            Kind::Picture => self.read(path),
            _ => self.article(path).map(|article| article.text.into_bytes()),
        }
    }

    fn with_pictures(&self, about: &Known) -> Item {
        let (there, gone): (Vec<&String>, Vec<&String>) = about.wanted.iter().partition(|path| self.has(path));
        let mut item = about.item.clone();
        item.pictures = there.into_iter().cloned().collect();
        if !gone.is_empty() {
            // When they come, the article counts as changed, and is fetched again.
            item.stamp = format!("{}-{}", item.stamp, gone.len());
        }
        item
    }

    fn has(&self, picture: &str) -> bool {
        kind(picture) == Some(Kind::Picture) && self.find(picture).is_some()
    }

    fn article(&self, path: &str) -> Option<Article> {
        let bytes = self.read(path)?;
        // Very old pages are in neither Unicode nor, usually, anything but this.
        let text = String::from_utf8(bytes)
            .unwrap_or_else(|error| error.as_bytes().iter().map(|&byte| char::from(byte)).collect());
        let there = |name: &str| join(folder_of(path), name).is_some_and(|picture| self.has(&picture));
        match kind(path)? {
            Kind::Markdown => Some(clean::markdown(&text, &there)),
            Kind::Html => Some(clean::html(&text, &there)),
            Kind::Picture => None,
        }
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        fs::read(self.find(path)?).ok()
    }

    /// The real file behind a path from outside. It must be a plain path, and
    /// lead to a file that is really inside the folder, not through a link.
    fn find(&self, path: &str) -> Option<PathBuf> {
        file_name(path)?;
        let full = self.root.join(path).canonicalize().ok()?;
        let about = full.metadata().ok()?;
        (full.starts_with(&self.root) && about.is_file() && about.len() <= MOST_BYTES).then_some(full)
    }

    fn look(&self, inside: String, depth: u32, files: &mut Vec<(String, u64, u64)>) {
        for entry in fs::read_dir(self.root.join(&inside)).into_iter().flatten().flatten() {
            let Ok(name) = entry.file_name().into_string() else { continue };
            let path = if inside.is_empty() { name } else { format!("{inside}/{name}") };
            let Ok(about) = entry.metadata() else { continue };
            if about.is_dir() && depth < 6 && file_name(&path).is_some() {
                self.look(path, depth + 1, files);
            } else if about.is_file()
                && kind(&path).is_some_and(|kind| kind != Kind::Picture)
                && self.find(&path).is_some()
            {
                let changed = about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                files.push((path, changed.map_or(0, |time| time.as_secs()), about.len()));
            }
        }
    }
}

fn folder_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

fn about(path: &str, stamp: String, changed: u64, article: Article) -> Known {
    let (words, opening) = clean::opening(&article, kind(path) == Some(Kind::Markdown));
    let mut wanted: Vec<String> = Vec::new();
    for picture in article.pictures.iter().filter_map(|name| join(folder_of(path), name)) {
        if !wanted.contains(&picture) {
            wanted.push(picture);
        }
    }
    let name = || {
        let name = path.rsplit('/').next().unwrap_or(path);
        name.rsplit_once('.').map_or(name, |(name, _)| name).replace(['-', '_'], " ")
    };
    let item = Item {
        path: path.to_owned(),
        stamp,
        day: Some(article.day).filter(|day| !day.is_empty()).unwrap_or_else(|| day(changed)),
        title: Some(article.title).filter(|title| !title.trim().is_empty()).unwrap_or_else(name),
        site: article.site,
        pictures: Vec::new(),
        words,
        opening,
    };
    Known { item, wanted }
}

/// The day of a time in seconds, such as "2026-12-25".
fn day(seconds: u64) -> String {
    // Howard Hinnant's method: years that start in March put the leap day last.
    let days = seconds / 86_400 + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    format!("{:04}-{month:02}-{date:02}", year + era * 400 + next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_right() {
        for (seconds, expected) in [
            (0, "1970-01-01"),
            (951_782_400, "2000-02-29"),
            (1_798_156_800, "2026-12-25"),
            (1_798_761_599, "2026-12-31"),
            (4_107_542_400, "2100-03-01"),
        ] {
            assert_eq!(day(seconds), expected);
        }
    }

    #[test]
    fn pictures_may_come_after_the_article() {
        let root = std::env::temp_dir().join(format!("vid-hub-later-{}", std::process::id()));
        fs::create_dir_all(root.join("pics")).unwrap();
        fs::write(root.join("a.md"), "# A\n\n![chart](pics/b.png)").unwrap();
        let folder = Folder::new(&root).unwrap();
        let look = || vid_sync::read_list(&folder.list()).unwrap().remove(0);
        let text = || String::from_utf8(folder.file("a.md").unwrap()).unwrap();
        let before = look();
        assert!(before.pictures.is_empty() && text().contains("Picture missing: chart"));
        assert_eq!(look(), before);
        fs::write(root.join("pics/b.png"), "picture").unwrap();
        let after = look();
        assert_eq!(after.pictures, ["pics/b.png"]);
        assert!(after.stamp != before.stamp && text().contains("![chart](pics/b.png)"));
        fs::remove_dir_all(&root).unwrap();
    }
}
