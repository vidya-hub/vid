//! Fetches from the open internet, for lists of free books and the books
//! themselves. The machine's own `curl` does it: it brings secure connections
//! along, and a mistake in it cannot take vid down.

use crate::{Error, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// Said when there is no way to the internet at all.
pub const OFFLINE: &str = "There is no connection. Is Wi-Fi on?";
/// Said when the site does not have it.
pub const GONE: &str = "It is not there any more.";
/// Said when [`Web::stop`] ended it.
pub const STOPPED: &str = "It was stopped.";

const MOST_LIST: u64 = 4 << 20;
const MOST_BOOK: u64 = 200 << 20;

#[derive(Clone)]
pub struct Web(Arc<Inner>);

struct Inner {
    curl: PathBuf,
    /// The certificates to trust, if curl does not know them by itself.
    roots: Option<PathBuf>,
    prepare: fn(&mut Command),
    now: Mutex<Now>,
    changed: Condvar,
}

#[derive(Default)]
struct Now {
    running: usize,
    /// Goes up with every stop, so that whatever ran before it ends.
    stops: u64,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

impl Web {
    /// None if there is no curl here. `prepare` makes it end when vid does.
    pub fn new(curl: PathBuf, roots: Option<PathBuf>, prepare: fn(&mut Command)) -> Option<Web> {
        let roots = roots.filter(|roots| roots.is_file());
        let there = curl.is_file();
        let inner = Inner { curl, roots, prepare, now: Mutex::default(), changed: Condvar::new() };
        there.then(|| Web(Arc::new(inner)))
    }

    /// How often it was stopped so far. What is begun with this number ends at once if
    /// there was another stop before it could start.
    pub fn stops(&self) -> u64 {
        self.0.lock().stops
    }

    /// A list, as text.
    pub fn list(&self, address: &str) -> Result<String> {
        self.list_since(address, self.stops())
    }

    pub fn list_since(&self, address: &str, stops: u64) -> Result<String> {
        let name = format!("vid-web-{}-{:?}", std::process::id(), std::thread::current().id());
        let file = std::env::temp_dir().join(name);
        let answer = self.run(address, &file, MOST_LIST, 40, stops).and_then(|()| {
            let mut bytes = Vec::new();
            File::open(&file)?.take(MOST_LIST).read_to_end(&mut bytes)?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        });
        let _ = fs::remove_file(&file);
        answer
    }

    /// An EPUB, from the first address that has it. If the file is there
    /// afterwards, it is complete.
    pub fn book(&self, addresses: &[String], to: &Path) -> Result<()> {
        let part = part(to);
        if let Some(folder) = to.parent() {
            fs::create_dir_all(folder)?;
        }
        let mut answer = Err("There is no such book.".into());
        for address in addresses {
            answer = self.run(address, &part, MOST_BOOK, 900, self.stops()).and_then(|()| {
                let mut start = [0; 4];
                let mut file = File::open(&part)?;
                if file.read_exact(&mut start).is_err() || start != *b"PK\x03\x04" {
                    return Err("What came was not a book.".into());
                }
                file.sync_all()?;
                fs::rename(&part, to).map_err(Error::from)
            });
            if answer.is_ok() || answer.as_ref().is_err_and(|error| [OFFLINE, STOPPED].contains(&&*error.to_string())) {
                break;
            }
        }
        if answer.is_err() {
            let _ = fs::remove_file(&part);
        }
        answer
    }

    /// Any file, of `most` bytes at the most. What came is there even if it is not all.
    pub fn file_since(&self, address: &str, to: &Path, most: u64, stops: u64) -> Result<()> {
        self.run(address, to, most, 1800, stops)
    }

    /// Ends whatever is on its way, and returns when it has ended.
    pub fn stop(&self) {
        let mut now = self.0.lock();
        now.stops += 1;
        self.0.changed.notify_all();
        let _ = self.0.changed.wait_timeout_while(now, Duration::from_secs(3), |now| now.running > 0);
    }

    fn run(&self, address: &str, to: &Path, most: u64, seconds: u32, stops: u64) -> Result<()> {
        let mut command = Command::new(&self.0.curl);
        // Settings that others left on this machine do not count.
        command.args(["-q", "--silent", "--globoff", "--location", "--max-redirs", "6"]);
        command.args(["--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "20"]);
        // Some books are only put together when they are asked for.
        command.args(["--speed-limit", "100", "--speed-time", "180"]);
        command.args(["--max-time", &seconds.to_string(), "--max-filesize", &most.to_string()]);
        command.args([
            "--user-agent",
            concat!("vid/", env!("CARGO_PKG_VERSION"), " (e-reader)"),
            "--write-out",
            "%{http_code} %{errormsg}",
        ]);
        if let Some(roots) = &self.0.roots {
            command.arg("--cacert").arg(roots);
        }
        command.arg("--output").arg(to).arg("--url").arg(address);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        (self.0.prepare)(&mut command);

        let mut now = self.0.lock();
        if now.stops != stops {
            return Err(STOPPED.into());
        }
        let mut child = command.spawn()?;
        now.running += 1;
        let ended = loop {
            match child.try_wait() {
                Ok(None) if now.stops != stops => {
                    end(&mut child);
                    break Err(STOPPED.into());
                }
                Ok(None) => {}
                Ok(Some(ended)) => break Ok(ended.code().unwrap_or(-1)),
                Err(error) => {
                    end(&mut child);
                    break Err(Error::from(error));
                }
            }
            let wait = self.0.changed.wait_timeout(now, Duration::from_millis(50));
            now = wait.unwrap_or_else(|broken| broken.into_inner()).0;
        };
        now.running -= 1;
        drop(now);
        self.0.changed.notify_all();

        let mut status = String::new();
        if let Some(mut out) = child.stdout.take() {
            out.read_to_string(&mut status)?;
        }
        let (status, why) = status.trim().split_once(' ').unwrap_or((status.trim(), ""));
        judge(ended?, status, why)
    }
}

/// What the site and curl said, in words that help.
fn judge(code: i32, status: &str, said: &str) -> Result<()> {
    let why = match (code, status) {
        (0, "200") => return Ok(()),
        (0, "404" | "410") => GONE,
        (0, "429" | "502" | "503" | "504") => "The site is busy. Try again in a while.",
        (5..=7, _) => OFFLINE,
        (28, _) => "The site took too long. Try again in a while.",
        (35 | 51 | 58 | 60 | 77, _) => {
            eprintln!("no safe connection: curl ended with {code}, {said}");
            // A wrong date makes every certificate look expired.
            if said.contains("expired") || said.contains("not yet valid") {
                "No safe connection. Is the date on this Kindle right?"
            } else {
                "No safe connection. The site could not prove who it is."
            }
        }
        (63, _) => "It is too large for the Kindle.",
        (23, _) => "It could not be written. Is the drive full?",
        _ => {
            eprintln!("curl ended with {code}, the site said {status}, {said}");
            "The connection broke off. Try again in a while."
        }
    };
    Err(why.into())
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Where a file grows until it is complete.
pub fn part(to: &Path) -> PathBuf {
    let mut part = to.to_owned().into_os_string();
    part.push(".part");
    part.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    /// Answers by the address, as curl would.
    const CURL: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in --output) out=$2 ;; --url) url=$2 ;; esac; shift; done
case "$url" in
    *list) printf 'a list' > "$out"; printf 200 ;;
    *book) printf 'PK\003\004 and so on' > "$out"; printf 200 ;;
    *page) printf '<html>' > "$out"; printf 200 ;;
    *gone) printf 404 ;;
    *old) printf '000 SSL certificate problem: certificate has expired'; exit 60 ;;
    *odd) printf '000 SSL certificate problem: self signed certificate in certificate chain'; exit 60 ;;
    *slow) printf half > "$out"; exec sleep 30 ;;
    *) exit 6 ;;
esac
"#;

    fn web(name: &str) -> (Web, PathBuf) {
        let folder = std::env::temp_dir().join(format!("vid-web-test-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let curl = folder.join("curl");
        fs::write(&curl, CURL).unwrap();
        fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).unwrap();
        (Web::new(curl, None, |_| {}).unwrap(), folder)
    }

    #[test]
    fn only_whole_books_are_kept() {
        let (web, folder) = web("whole");
        assert_eq!(web.list("https://a/list").unwrap(), "a list");
        assert_eq!(web.list("https://a/gone").unwrap_err().to_string(), "It is not there any more.");
        assert_eq!(web.list("https://a/away").unwrap_err().to_string(), OFFLINE);
        let why = |address: &str| web.list(address).unwrap_err().to_string();
        // The date is only blamed if it may be the reason.
        assert!(why("https://a/old").contains("date") && !why("https://a/odd").contains("date"));
        let to = folder.join("books/a.epub");
        assert!(web.book(&["https://a/page".into()], &to).is_err());
        assert_eq!(fs::read_dir(folder.join("books")).unwrap().count(), 0);
        web.book(&["https://a/gone".into(), "https://a/book".into()], &to).unwrap();
        assert!(fs::read(&to).unwrap().starts_with(b"PK"));
        assert!(Web::new(folder.join("nothing"), None, |_| {}).is_none());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn stopping_leaves_nothing_behind() {
        let (web, folder) = web("stop");
        let to = folder.join("a.epub");
        let (other, file) = (web.clone(), to.clone());
        let thread = std::thread::spawn(move || other.book(&["https://a/slow".into()], &file));
        while !part(&to).exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        let begun = Instant::now();
        web.stop();
        assert!(begun.elapsed() < Duration::from_secs(1));
        assert_eq!(thread.join().unwrap().unwrap_err().to_string(), STOPPED);
        assert!(!part(&to).exists() && !to.exists());
        // It can be used again afterwards.
        assert!(web.list("https://a/list").is_ok());
        fs::remove_dir_all(folder).unwrap();
    }
}
