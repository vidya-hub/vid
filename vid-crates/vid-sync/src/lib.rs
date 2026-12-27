//! How vid gets articles from the reader's own server, `vid-hub`.
//!
//! Two plain requests: `/vid/articles` answers with a list, one article a line,
//! and `/vid/file/<path>` with a file. Tailscale does the encryption, so there
//! is none here.
//!
//! Free books come from the open internet instead, see [`Web`].

pub mod clean;
mod http;
pub mod json;
pub mod markdown;
pub mod nearby;
mod tail;
pub mod update;
mod web;
pub mod wifi;

pub use http::{Answer, percent, unpercent};
pub use tail::{Places, Tailscale, check_key};
pub use web::{GONE, OFFLINE, STOPPED, Web, part};

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub type Error = Box<dyn std::error::Error + Send + Sync>;
pub type Result<T> = std::result::Result<T, Error>;

/// The first line of every list, so that something else that answers at the
/// same address is noticed.
pub const HELLO: &str = "vid-hub 1";

const MOST_LIST: usize = 4 << 20;
const MOST_FILE: usize = 12 << 20;

/// An article on the server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// Where it is on the server, with `/` between folders.
    pub path: String,
    /// Changes when the article does.
    pub stamp: String,
    /// Such as "2026-12-25".
    pub day: String,
    pub title: String,
    pub site: String,
    /// Paths of the pictures it shows.
    pub pictures: Vec<String>,
    /// How long it is; 0 if the server does not say.
    pub words: u32,
    /// Its first words.
    pub opening: String,
}

/// Starts a line with more about the article above it. No article can have this
/// name, so a vid that does not know such lines passes over them.
const ABOUT: &str = ".about";

impl Item {
    /// Its two lines of the list.
    pub fn line(&self) -> String {
        let fields = [&self.path, &self.stamp, &self.day, &self.title, &self.site];
        let fields = fields.into_iter().chain(&self.pictures).map(|field| tidy(field));
        let line = fields.collect::<Vec<_>>().join("\t");
        format!("{line}\n{ABOUT}\t{}\t{}", self.words, tidy(&self.opening))
    }

    fn read(line: &str) -> Option<Item> {
        let mut fields = line.split('\t').map(str::to_owned);
        let item = Item {
            path: fields.next()?,
            stamp: fields.next()?,
            day: fields.next()?,
            title: fields.next()?,
            site: fields.next()?,
            pictures: fields.collect(),
            ..Item::default()
        };
        // Names the Kindle cannot keep are left out rather than guessed at.
        file_name(&item.path)?;
        Some(item)
    }
}

/// Tabs and line ends separate things in the list, so no field may hold one.
fn tidy(field: &str) -> String {
    field
        .split(|letter: char| letter.is_control() || letter == ' ')
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reads a list. An error if something other than vid-hub wrote it.
pub fn read_list(text: &str) -> Result<Vec<Item>> {
    let mut lines = text.lines();
    if lines.next() != Some(HELLO) {
        return Err("the answer did not come from vid-hub".into());
    }
    let mut items: Vec<Item> = Vec::new();
    // One that was left out must not give its words to the one before.
    let mut last = false;
    for line in lines {
        if let Some(about) = line.strip_prefix(ABOUT) {
            let mut fields = about.split('\t').skip(1);
            if let Some(item) = items.last_mut().filter(|_| last) {
                item.words = fields.next().and_then(|words| words.parse().ok()).unwrap_or(0);
                item.opening = fields.next().unwrap_or_default().to_owned();
            }
            continue;
        }
        let item = Item::read(line);
        last = item.is_some();
        items.extend(item);
    }
    Ok(items)
}

/// Where a file from the server is kept, inside the articles folder. The drive
/// cannot hold some letters that other computers can. None for a path that is
/// not a plain one, such as one that leads outside the folder.
pub fn file_name(path: &str) -> Option<String> {
    let mut name = String::with_capacity(path.len());
    for (i, part) in path.split('/').enumerate() {
        if part.is_empty() || part.starts_with('.') || part.chars().any(char::is_control) || part.len() > 200 {
            return None;
        }
        if i > 0 {
            name.push('/');
        }
        for letter in part.chars() {
            match letter {
                '"' | '*' | ':' | '<' | '>' | '?' | '\\' | '|' => name.push_str(&format!("%{:02X}", letter as u32)),
                _ => name.push(letter),
            }
        }
        // Dots and spaces at the end of a name are lost on the drive.
        if name.ends_with(['.', ' ']) {
            let last = name.pop().map_or(0, u32::from);
            name.push_str(&format!("%{last:02X}"));
        }
    }
    Some(name)
}

/// The reader's server, and the way to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hub {
    /// Such as "100.64.0.7:4780".
    pub at: String,
    /// A door to go through, such as Tailscale's at "localhost:1055".
    pub through: Option<String>,
    /// How long to wait for the server to say something.
    pub patience: Duration,
}

impl Hub {
    /// Reads the file that names the server:
    ///
    /// ```text
    /// http://100.64.0.7:4780
    /// through localhost:1055
    /// ```
    ///
    /// The second line is optional. Lines that start with `#` are remarks.
    pub fn read(text: &str) -> Result<Option<Hub>> {
        let mut hub: Option<Hub> = None;
        let mut through = None;
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(door) = line.strip_prefix("through ") {
                through = Some(with_port(door.trim(), 1055)?);
            } else if line.starts_with("https://") {
                return Err("vid-hub.txt: use http://, Tailscale does the encryption".into());
            } else if hub.is_none() {
                let at = with_port(line.strip_prefix("http://").unwrap_or(line).trim_end_matches('/'), 4780)?;
                hub = Some(Hub { at, through: None, patience: Duration::from_secs(15) });
            } else {
                return Err(format!("vid-hub.txt: what does \u{201c}{line}\u{201d} mean?").into());
            }
        }
        Ok(hub.map(|hub| Hub { through, ..hub }))
    }

    /// The text of the file with another address in it, or with none. Its other
    /// lines stay.
    pub fn rewrite(text: &str, address: &str) -> Result<String> {
        let address = address.trim();
        let mut lines = Vec::new();
        if !address.is_empty() {
            let hub = Hub::read(address)?.ok_or("This is not an address.")?;
            lines.push(format!("http://{}", hub.at));
        }
        let kept = text.trim_start_matches('\u{feff}').lines().map(str::trim);
        let kept = kept.filter(|line| line.is_empty() || line.starts_with('#') || line.starts_with("through "));
        lines.extend(kept.map(str::to_owned));
        Ok(lines.join("\n").trim_end().to_owned() + "\n")
    }

    /// The same, from a file that need not exist.
    pub fn open(path: &Path) -> Result<Option<Hub>> {
        match fs::read_to_string(path) {
            Ok(text) => Hub::read(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// The list as the server wrote it, for [`read_list`]. Known to be a good one.
    pub fn list(&self) -> Result<String> {
        let text = String::from_utf8(self.get("/vid/articles", MOST_LIST)?)?;
        read_list(&text)?;
        Ok(text)
    }

    /// Fetches an article with its pictures into a folder. The article itself is
    /// written last, so if it is there, it is complete.
    pub fn fetch(&self, item: &Item, folder: &Path) -> Result<()> {
        for picture in &item.pictures {
            // An article without one of its pictures is still worth reading.
            if let Err(error) = self.keep(picture, folder) {
                eprintln!("{picture}: {error}");
            }
        }
        self.keep(&item.path, folder)
    }

    fn keep(&self, path: &str, folder: &Path) -> Result<()> {
        let name = file_name(path).ok_or("the Kindle cannot keep a file with this name")?;
        let bytes = self.get(&format!("/vid/file/{}", percent(path)), MOST_FILE)?;
        let to: PathBuf = folder.join(name);
        fs::create_dir_all(to.parent().unwrap_or(folder))?;
        let mut part = to.clone().into_os_string();
        part.push(".part");
        let written = File::create(&part).and_then(|mut file| {
            file.write_all(&bytes)?;
            file.sync_all()
        });
        // A full drive must not be left fuller by half a file.
        if let Err(error) = written.and_then(|()| fs::rename(&part, &to)) {
            let _ = fs::remove_file(&part);
            return Err(error.into());
        }
        Ok(())
    }

    fn get(&self, path: &str, most: usize) -> Result<Vec<u8>> {
        http::get(self, path, most)?.good()
    }
}

impl Answer {
    /// What was sent, if it is what was asked for.
    fn good(self) -> Result<Vec<u8>> {
        match self.status {
            200 => Ok(self.body),
            404 => Err("it is no longer on the server".into()),
            502..=504 => Err("the server could not be reached".into()),
            status => Err(format!("the server answered with {status}").into()),
        }
    }
}

fn with_port(address: &str, usual: u16) -> Result<String> {
    let plain = !address.is_empty() && !address.contains(['/', ' ', '@']);
    let port = address.rsplit_once(':').filter(|(_, port)| !port.contains(']'));
    match port {
        _ if !plain => Err(format!("vid-hub.txt: \u{201c}{address}\u{201d} is not an address").into()),
        None => Ok(format!("{address}:{usual}")),
        Some((_, port)) if port.parse::<u16>().is_ok_and(|port| port > 0) => Ok(address.to_owned()),
        Some(_) => Err(format!("vid-hub.txt: \u{201c}{address}\u{201d} has no proper port").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_come_back_as_they_were_written() {
        let item = Item {
            path: "Tech/Why? A note.md".into(),
            stamp: "12-34".into(),
            day: "2026-12-25".into(),
            title: "Tabs\tand\nlines,  \u{c24}\u{c46}\u{c32}\u{c41}\u{c17}\u{c41}".into(),
            site: String::new(),
            pictures: vec!["Tech/a.png".into(), "Tech/b c.png".into()],
            words: 1200,
            opening: "The first words.".into(),
        };
        let clean = Item { title: "Tabs and lines, \u{c24}\u{c46}\u{c32}\u{c41}\u{c17}\u{c41}".into(), ..item.clone() };
        let text = format!("{HELLO}\n{}\n../../etc/passwd\t1\t2\t3\t4\nbroken\n", item.line());
        assert_eq!(read_list(&text).unwrap(), [clean]);
        assert!(read_list("<html>Sign in to this network</html>").is_err());
        assert!(read_list("").is_err());
    }

    #[test]
    fn names_stay_inside_the_folder_and_fit_the_drive() {
        assert_eq!(file_name("a/b c.md").unwrap(), "a/b c.md");
        assert_eq!(file_name("Why: what?/x|y.md").unwrap(), "Why%3A what%3F/x%7Cy.md");
        assert_eq!(file_name("Mr./a.md").unwrap(), "Mr%2E/a.md");
        for bad in ["", "/etc/passwd", "../a.md", "a/../../b.md", "a//b.md", ".hidden", "a/.b", "a\nb"] {
            assert_eq!(file_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_address_can_be_written_several_ways() {
        let read = |text: &str| Hub::read(text).unwrap().map(|hub| (hub.at, hub.through));
        assert_eq!(read(""), None);
        assert_eq!(read("# nothing yet\n"), None);
        assert_eq!(read("\u{feff}http://100.64.0.7:4780/\r\n"), Some(("100.64.0.7:4780".into(), None)));
        assert_eq!(
            read("my-server\n\n# Tailscale\nthrough localhost"),
            Some(("my-server:4780".into(), Some("localhost:1055".into())))
        );
        let text = Hub::rewrite("# mine\nhttp://old:1\nthrough localhost\n", " 100.64.0.7 ").unwrap();
        assert_eq!(text, "http://100.64.0.7:4780\n# mine\nthrough localhost\n");
        assert_eq!(Hub::rewrite("http://old:1\n", "").unwrap(), "\n");
        assert!(Hub::rewrite("", "a b").is_err());
        for bad in ["https://a", "http://a/b", "a:b", "a:0", "a\nb", "me@a"] {
            assert!(Hub::read(bad).is_err(), "{bad:?}");
        }
    }
}
