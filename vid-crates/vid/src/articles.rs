//! Saved articles: the ones on the Kindle, the ones on the reader's server, and
//! what is on its way between them. Nothing here ever makes a touch wait.

use crate::app::{Setup, list_files, reading, stamp};
use crate::book::file_title;
use crate::glance::Glance;
use crate::screens::{Article, Reading};
use crate::storage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::time::{Duration, Instant};
use vid_store::Store;
use vid_sync::{Hub, Item, Tailscale, file_name, read_list};

type Error = Box<dyn std::error::Error>;

pub const KINDS: [&str; 3] = ["md", "html", "htm"];
/// The database keeps books and articles together. No file name has a colon.
const KEY: &str = "article:";
/// The list is asked for again when the screen is opened after this long.
const FRESH: Duration = Duration::from_secs(60);
/// Fetching for less than this is not worth a word.
const PATIENCE: Duration = Duration::from_millis(180);

pub struct Articles {
    folder: PathBuf,
    /// The last list from the server, for when it cannot be reached.
    list_file: PathBuf,
    background: fn(),
    cache: PathBuf,
    /// What the covers show, for those on the Kindle.
    glances: HashMap<i64, Arc<Glance>>,
    glancing: Option<Receiver<Vec<(i64, Glance)>>>,
    hub: Option<Hub>,
    /// Set if the server is reached through it.
    tailscale: Option<Tailscale>,
    items: Vec<Item>,
    /// Those on the Kindle. The open one is always the first.
    pub saved: Vec<Reading>,
    asked: Option<Instant>,
    listing: Option<Receiver<vid_sync::Result<String>>>,
    fetching: Option<(Item, Receiver<vid_sync::Result<()>>)>,
    /// To be fetched next.
    queue: Vec<Item>,
    /// The one to open when it arrives.
    wanted: Option<String>,
    /// The reader has asked for everything on the server.
    all: bool,
    /// Why the server's list is not here.
    trouble: Option<String>,
}

/// What a touch on an article leads to.
pub enum Tap {
    /// Open this one of `saved`.
    Open(usize),
    /// It is being fetched, and opened when it is here.
    Wait,
}

/// What has happened since the last look.
#[derive(Default)]
pub struct News {
    pub changed: bool,
    /// Now on the Kindle, and the reader is waiting for it.
    pub open: Option<usize>,
    /// Files that were replaced.
    pub replaced: Vec<i64>,
    pub trouble: Option<String>,
}

/// An article on the server, on the Kindle, or on both.
struct Row {
    item: Option<usize>,
    saved: Option<usize>,
}

impl Articles {
    pub fn load(setup: &Setup, store: &Store) -> Result<Articles, Error> {
        let (folder, background) = (&setup.articles, setup.background);
        let (hub, through, trouble) = server(setup);
        let list_file = setup.cache.join("vid-articles.list");
        let items = std::fs::read_to_string(&list_file).ok().and_then(|text| read_list(&text).ok());
        let mut files = Vec::new();
        list_files(folder, Path::new(""), 0, &KINDS, &mut files);
        let known: HashMap<String, i64> = store.books()?.into_iter().map(|book| (book.file, book.id)).collect();
        for (file, _) in &files {
            let key = format!("{KEY}{file}");
            if !known.contains_key(&key) {
                store.put_book(&key, "", &file_title(Path::new(file)), "")?;
            }
        }
        let there = |file: &str| files.iter().any(|(name, _)| name == file);
        let saved = store.books()?.into_iter().filter_map(|mut book| {
            book.file = book.file.strip_prefix(KEY).filter(|file| there(file))?.to_owned();
            Some(Reading { article: true, ..reading(book) })
        });
        let mut articles = Articles {
            folder: folder.clone(),
            cache: setup.cache.clone(),
            glances: HashMap::new(),
            glancing: None,
            list_file,
            background,
            // Without a server, its old list leads nowhere.
            items: items.filter(|_| hub.is_some()).unwrap_or_default(),
            hub,
            tailscale: through,
            saved: saved.collect(),
            asked: None,
            listing: None,
            fetching: None,
            queue: Vec::new(),
            wanted: None,
            all: false,
            trouble,
        };
        articles.glance();
        Ok(articles)
    }

    /// The address of the server has changed, and its old list means nothing.
    pub fn connect(&mut self, setup: &Setup) {
        (self.hub, self.tailscale, self.trouble) = server(setup);
        self.items.clear();
        self.queue.clear();
        (self.asked, self.listing, self.wanted, self.all) = (None, None, None, false);
        let _ = std::fs::remove_file(&self.list_file);
    }

    /// Where the server is, as the reader wrote it.
    pub fn address(&self) -> Option<&str> {
        self.hub.as_ref().map(|hub| hub.at.as_str())
    }

    /// Makes the covers that are missing, all together, so that the screen
    /// changes only once for them.
    fn glance(&mut self) {
        if self.glancing.is_some() {
            return;
        }
        let missing = self.saved.iter().filter(|article| !self.glances.contains_key(&article.id));
        let missing: Vec<(i64, String, PathBuf)> = missing
            .map(|article| {
                let stamp = stamp(&self.path(article)).unwrap_or_default();
                (article.id, article.file.clone(), self.cache.join(format!("{}-{stamp}", article.id)))
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let folder = self.folder.clone();
        let look = move || missing.iter().map(|(id, file, kept)| (*id, Glance::of(&folder, file, kept))).collect();
        self.glancing = work(self.background, look);
    }

    pub fn path(&self, article: &Reading) -> PathBuf {
        self.folder.join(&article.file)
    }

    /// Asks the server for its list, unless that was done a moment ago.
    pub fn ask(&mut self, now: Instant) {
        if self.hub.is_none()
            || self.listing.is_some()
            || self.asked.is_some_and(|asked| now.duration_since(asked) < FRESH)
        {
            return;
        }
        self.asked = Some(now);
        self.listing = self.server(Hub::list);
    }

    /// The next look at the list asks again, however fresh it is.
    pub fn forget_when_asked(&mut self) {
        self.asked = None;
    }

    /// The server and the way to it, for a thread of its own.
    pub fn line(&self) -> Option<Line> {
        self.hub.clone().map(|hub| Line { hub, tailscale: self.tailscale.clone() })
    }

    /// Asks the server for something on a thread of its own.
    fn server<T: Send + 'static>(
        &self,
        what: impl FnOnce(&Hub) -> vid_sync::Result<T> + Send + 'static,
    ) -> Option<Receiver<vid_sync::Result<T>>> {
        let line = self.line()?;
        work(self.background, move || line.ask(what))
    }

    /// True until the first list has come or failed.
    pub fn waiting(&self) -> bool {
        self.listing.is_some() && self.items.is_empty()
    }

    pub fn has_hub(&self) -> bool {
        self.hub.is_some()
    }

    pub fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// What to say when there are no articles to show.
    pub fn empty(&self) -> String {
        match self.trouble() {
            Some(trouble) => {
                let end = if trouble.ends_with(['.', '?']) { "" } else { "." };
                format!("The server\u{2019}s list could not be read: {trouble}{end}")
            }
            None if self.waiting() => "Asking your server\u{2026}".into(),
            None if self.has_hub() => "Your server has no articles yet.".into(),
            None => "No articles yet".into(),
        }
    }

    /// The server's articles in its order, then those only on the Kindle.
    fn rows(&self) -> Vec<Row> {
        let place: HashMap<&str, usize> =
            self.saved.iter().enumerate().map(|(i, article)| (article.file.as_str(), i)).collect();
        let mut rows = Vec::new();
        let mut listed = vec![false; self.saved.len()];
        for (i, item) in self.items.iter().enumerate() {
            let saved = file_name(&item.path).and_then(|name| place.get(name.as_str()).copied());
            if let Some(saved) = saved {
                listed[saved] = true;
            }
            rows.push(Row { item: Some(i), saved });
        }
        let mut others: Vec<usize> = (0..self.saved.len()).filter(|&i| !listed[i]).collect();
        // Reading one must not move the others about.
        others.sort_by(|&a, &b| self.saved[a].card.title.cmp(&self.saved[b].card.title));
        rows.extend(others.into_iter().map(|i| Row { item: None, saved: Some(i) }));
        rows
    }

    /// Everything the list shows.
    pub fn shown(&self) -> Vec<Article> {
        let on_the_way = |item: &Item| {
            self.fetching.iter().map(|(item, _)| item).chain(&self.queue).any(|other| other.path == item.path)
        };
        let show = |row: Row| {
            let item = row.item.map(|i| &self.items[i]);
            let saved = row.saved.map(|i| &self.saved[i]);
            Article {
                title: item
                    .map(|item| &item.title)
                    .or(saved.map(|saved| &saved.card.title))
                    .cloned()
                    .unwrap_or_default(),
                site: item
                    .map(|item| &item.site)
                    .or(saved.map(|saved| &saved.card.author))
                    .cloned()
                    .unwrap_or_default(),
                day: item.map_or(String::new(), |item| day(&item.day)),
                status: match (item, saved) {
                    (Some(item), _) if on_the_way(item) => "Fetching\u{2026}".into(),
                    (Some(item), Some(saved)) if newer(item, saved) => "Updated".into(),
                    (_, Some(saved)) => saved.status(),
                    _ => "On the server".into(),
                },
                here: saved.is_some(),
                file: saved.map(|saved| saved.file.clone()).or(item.and_then(|item| file_name(&item.path))),
                part: saved.and_then(|saved| saved.part),
                busy: item.is_some_and(on_the_way),
                newer: item.zip(saved).is_some_and(|(item, saved)| newer(item, saved)),
                glance: saved.and_then(|saved| self.glances.get(&saved.id).cloned()).unwrap_or_else(|| {
                    let (words, opening) = item.map_or_else(Default::default, |i| (i.words, i.opening.clone()));
                    Arc::new(Glance { words, opening, picture: None })
                }),
                recent: row.saved.unwrap_or(usize::MAX),
            }
        };
        self.rows().into_iter().map(show).collect()
    }

    /// The reader wants an article. `marked` says whether one has highlights,
    /// which a newer version of the text would push out of place.
    pub fn tap(&mut self, row: usize, marked: impl Fn(i64) -> bool) -> Option<Tap> {
        let row = self.rows().into_iter().nth(row)?;
        let item = row.item.map(|i| self.items[i].clone());
        if let Some(saved) = row.saved {
            let article = &self.saved[saved];
            let update = item.as_ref().is_some_and(|item| newer(item, article));
            if !update || self.hub.is_none() || marked(article.id) {
                self.wanted = None;
                return Some(Tap::Open(saved));
            }
        }
        let item = item?;
        self.wanted = Some(item.path.clone());
        let known = self.fetching.iter().map(|(item, _)| item).chain(&self.queue).any(|other| other.path == item.path);
        if !known {
            self.queue.push(item);
            self.next();
        }
        Some(Tap::Wait)
    }

    /// Those on the server that are not on the Kindle.
    fn away(&self) -> Vec<Item> {
        let rows = self.rows().into_iter().filter(|row| row.saved.is_none());
        rows.filter_map(|row| Some(self.items[row.item?].clone())).collect()
    }

    /// How it stands with the server, and whether there is something to get.
    pub fn standing(&self) -> (String, bool) {
        let away = self.away().len();
        match self.trouble() {
            _ if self.all => (
                format!("Fetching\u{2026} {}", if away == 1 { "1 left".into() } else { format!("{away} left") }),
                false,
            ),
            _ if self.listing.is_some() => ("Asking your server\u{2026}".into(), false),
            Some(_) => ("It cannot be reached now".into(), false),
            None if self.items.is_empty() => ("It has no articles yet".into(), false),
            None if away == 0 => ("All its articles are on this Kindle".into(), false),
            None if away == 1 => ("Get the article that is not here yet".into(), true),
            None => (format!("Get all {away} articles that are not here yet"), true),
        }
    }

    /// Fetches everything that is not on the Kindle, one after the other.
    pub fn get_all(&mut self) {
        let coming = |item: &Item| {
            self.fetching.iter().map(|(item, _)| item).chain(&self.queue).any(|other| other.path == item.path)
        };
        let away: Vec<Item> = self.away().into_iter().filter(|item| !coming(item)).collect();
        self.queue.extend(away);
        self.next();
        self.all = self.fetching.is_some();
    }

    /// The article is still on the server when it is deleted here.
    pub fn on_server(&self, file: &str) -> bool {
        self.items.iter().any(|item| file_name(&item.path).as_deref() == Some(file))
    }

    /// Deletes an article from the Kindle, and its pictures if no other one on it can
    /// show them.
    pub fn remove(&mut self, at: usize) -> std::io::Result<()> {
        let file = self.saved[at].file.clone();
        storage::remove(&self.folder, &file)?;
        let (mine, others): (Vec<&Item>, Vec<&Item>) =
            self.items.iter().partition(|item| file_name(&item.path).as_deref() == Some(&*file));
        for picture in mine.iter().flat_map(|item| &item.pictures) {
            if !others.iter().any(|other| other.pictures.contains(picture))
                && let Some(picture) = file_name(picture)
            {
                // Without its article it is only in the way, but does no harm.
                let _ = storage::remove(&self.folder, &picture);
            }
        }
        let gone = self.saved.remove(at);
        self.glances.remove(&gone.id);
        Ok(())
    }

    /// Takes in an article that came another way, and tells its place in `saved`.
    pub fn add(&mut self, file: String, title: &str, site: &str, store: &Store) -> Result<usize, Error> {
        if let Some(at) = self.saved.iter().position(|article| article.file == file) {
            return Ok(at);
        }
        let id = store.put_book(&format!("{KEY}{file}"), "", title, site)?;
        // It may have been read, and then removed from the drive.
        let book = store.books()?.into_iter().find(|book| book.id == id).ok_or("it was not saved")?;
        self.saved.push(Reading { article: true, file, ..reading(book) });
        self.glance();
        Ok(self.saved.len() - 1)
    }

    /// Starts the next article, if none is on its way.
    fn next(&mut self) {
        if self.fetching.is_some() || self.queue.is_empty() {
            self.all &= self.fetching.is_some();
            return;
        }
        if self.hub.is_none() {
            return self.queue.clear();
        }
        let (item, folder) = (self.queue.remove(0), self.folder.clone());
        let theirs = item.clone();
        self.fetching = self.server(move |hub| hub.fetch(&theirs, &folder)).map(|answer| (item, answer));
    }

    /// The reader has gone elsewhere, so nothing should open by itself.
    pub fn leave(&mut self) {
        self.wanted = None;
    }

    /// Gives a quick server the chance to answer before anything is drawn.
    pub fn wait(&mut self, store: &Store) -> Result<News, Error> {
        let answer = self.fetching.as_ref().map(|(_, answer)| answer.recv_timeout(PATIENCE));
        match answer {
            None | Some(Err(RecvTimeoutError::Timeout)) => Ok(News::default()),
            Some(Err(RecvTimeoutError::Disconnected)) => self.arrived(Err("it stopped by mistake".into()), store),
            Some(Ok(answer)) => self.arrived(answer, store),
        }
    }

    /// Takes in whatever has come.
    pub fn look(&mut self, store: &Store) -> Result<News, Error> {
        let mut news = News::default();
        match self.glancing.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(answer) => {
                self.glancing = None;
                // If that failed, each gets an empty one instead of a new try.
                let made = answer
                    .unwrap_or_else(|_| self.saved.iter().map(|article| (article.id, Glance::default())).collect());
                for (id, glance) in made {
                    self.glances.entry(id).or_insert_with(|| Arc::new(glance));
                }
                news.changed = true;
                self.glance();
            }
        }
        let list = self.listing.as_ref().map(Receiver::try_recv);
        if let Some(list) = list.filter(|list| !matches!(list, Err(TryRecvError::Empty))) {
            self.listing = None;
            let before = self.trouble.take();
            let mut same = true;
            match list.unwrap_or_else(|_| Err("it stopped by mistake".into())) {
                Ok(text) => {
                    let items = read_list(&text).map_err(|error| error.to_string())?;
                    same = items == self.items && !self.items.is_empty();
                    if !same {
                        // Only for the next time without Wi-Fi, so losing it is no harm.
                        let _ = std::fs::write(&self.list_file, text);
                    }
                    self.items = items;
                }
                Err(error) => {
                    eprintln!("the list of articles: {error}");
                    self.trouble = Some(error.to_string());
                    // Asked again the next time the screen is opened.
                    self.asked = None;
                }
            }
            news.changed |= !same || before != self.trouble;
        }
        let answer = self.fetching.as_ref().map(|(_, answer)| answer.try_recv());
        let more = match answer {
            None | Some(Err(TryRecvError::Empty)) => return Ok(news),
            Some(Err(TryRecvError::Disconnected)) => self.arrived(Err("it stopped by mistake".into()), store)?,
            Some(Ok(answer)) => self.arrived(answer, store)?,
        };
        Ok(News { changed: true, ..more })
    }

    fn arrived(&mut self, answer: vid_sync::Result<()>, store: &Store) -> Result<News, Error> {
        let mut news = News { changed: true, ..News::default() };
        let Some((item, _)) = self.fetching.take() else { return Ok(News::default()) };
        let wanted = self.wanted.as_ref() == Some(&item.path);
        let file = file_name(&item.path).ok_or("the Kindle cannot keep a file with this name")?;
        let mut at = self.saved.iter().position(|article| article.file == file);
        match answer {
            Ok(()) => {
                let id = store.put_book(&format!("{KEY}{file}"), &item.stamp, &item.title, &item.site)?;
                if let Some(at) = at {
                    news.replaced.push(id);
                    let article = &mut self.saved[at];
                    article.stamp = item.stamp;
                    (article.card.title, article.card.author) = (item.title, item.site);
                } else {
                    // It may have been read, and then removed from the drive.
                    let book = store.books()?.into_iter().find(|book| book.id == id).ok_or("it was not saved")?;
                    self.saved.push(Reading { article: true, file, ..reading(book) });
                    at = Some(self.saved.len() - 1);
                }
                self.glances.remove(&id);
                self.glance();
            }
            Err(error) => {
                eprintln!("{}: {error}", item.path);
                // The older version will do; without one the reader has to know.
                if wanted && at.is_none() {
                    news.trouble = Some(format!("\u{201c}{}\u{201d} could not be fetched: {error}.", item.title));
                } else if self.all {
                    // The others would only fail one by one.
                    self.queue.clear();
                    news.trouble = Some(format!("Not everything could be fetched: {error}."));
                }
            }
        }
        if wanted {
            self.wanted = None;
            news.open = at;
        }
        self.next();
        Ok(news)
    }
}

/// The server and the way to it, or why its address cannot be read.
fn server(setup: &Setup) -> (Option<Hub>, Option<Tailscale>, Option<String>) {
    match (Hub::open(&setup.hub), &setup.tailscale) {
        (Err(error), _) => (None, None, Some(error.to_string())),
        (Ok(Some(hub)), Some(tailscale)) => {
            let (hub, needed) = tailscale.way(hub);
            (Some(hub), needed.then(|| tailscale.clone()), None)
        }
        (Ok(hub), _) => (hub, None, None),
    }
}

pub struct Line {
    hub: Hub,
    tailscale: Option<Tailscale>,
}

impl Line {
    pub fn ask<T>(&self, what: impl FnOnce(&Hub) -> vid_sync::Result<T>) -> vid_sync::Result<T> {
        match &self.tailscale {
            Some(tailscale) => tailscale.with(|| what(&self.hub)),
            None => what(&self.hub),
        }
    }
}

/// Fetched before the server's version changed. Files that came another way
/// have no stamp, and are left as they are.
fn newer(item: &Item, saved: &Reading) -> bool {
    !saved.stamp.is_empty() && saved.stamp != item.stamp
}

/// Does something on a thread of its own.
pub fn work<T: Send + 'static>(background: fn(), job: impl FnOnce() -> T + Send + 'static) -> Option<Receiver<T>> {
    let (send, answer) = channel();
    let run = move || {
        background();
        let _ = send.send(job());
    };
    let started = std::thread::Builder::new().name("vid-articles".into()).stack_size(512 << 10).spawn(run);
    started.map_err(|error| eprintln!("vid: {error}")).ok().map(|_| answer)
}

/// "2026-12-05" becomes "5 Dec 2026".
pub fn day(day: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mut parts = day.splitn(3, '-').map(|part| part.parse::<usize>().unwrap_or(0));
    let (year, month, day) = (parts.next(), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let month = month.checked_sub(1).and_then(|month| MONTHS.get(month));
    match (year, month) {
        (Some(year), Some(month)) if day > 0 => format!("{day} {month} {year}"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn days_are_read_as_people_write_them() {
        assert_eq!(super::day("2026-12-05"), "5 Dec 2026");
        for odd in ["", "2026", "2026-13-01", "2026-00-01", "2026-01-00", "x-y-z"] {
            assert_eq!(super::day(odd), "", "{odd}");
        }
    }
}
