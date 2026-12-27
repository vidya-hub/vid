//! Bringing books and articles into the Library: copied from other folders of
//! the drive, or fetched from the internet. Everything happens in the
//! background, one after the other. The files that are copied are left as they are.

use crate::app::Setup;
use crate::articles::{KINDS as ARTICLES, work};
use crate::book::file_title;
use crate::pages::{self, Page};
use crate::search::Search;
use crate::shelf::{Format, KINDS};
use crate::sources::{Batch, Offer, Source};
use crate::ui::Action;
use std::fs::{self, File};
use std::io::{Error, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;
use vid_sync::{OFFLINE, STOPPED, Web, clean, part};

/// Folders on the drive that hold no books, only parts of Amazon's system.
const NOT_BOOKS: [&str; 3] = ["system", "fonts", "extensions"];
/// So that an odd folder cannot keep it looking for ever.
const MOST_FILES: usize = 2000;
/// More of an article is not looked at for its title.
const MOST_READ: u64 = 4 << 20;

/// A folder with files that can be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Its place on the drive.
    pub name: String,
    pub files: Vec<Found>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub size: u64,
}

/// How it stands with something that can be brought in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Away,
    Waiting,
    Coming,
    /// In the Library, at this place on its shelf.
    Here(usize),
}

enum From {
    Folder(PathBuf),
    Web(Vec<String>),
    Wikipedia(String),
    /// A page whose address was typed.
    Page(String),
}

struct Want {
    article: bool,
    /// Its name in its folder, or the address of a page.
    file: String,
    title: String,
    from: From,
}

/// Something that is now in the books or articles folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arrived {
    pub article: bool,
    pub file: String,
    /// Known for articles only; books are looked into later.
    pub title: String,
    pub site: String,
}

/// The list of one source.
pub struct Shop {
    pub source: Source,
    pub offers: Vec<Offer>,
    /// What was asked for; empty for the books most people want.
    pub words: String,
    next: Option<String>,
    asking: Option<Receiver<Result<Batch, String>>>,
    pub trouble: Option<String>,
}

impl Shop {
    pub fn asking(&self) -> bool {
        self.asking.is_some()
    }

    /// The list goes on where it was fetched from.
    pub fn more(&self) -> bool {
        self.next.is_some()
    }

    /// The offers to show. A list that came whole is searched here.
    pub fn found(&self, search: &Search) -> Vec<usize> {
        let fits = |offer: &Offer| !self.source.whole() || search.finds(&[&offer.title, &offer.author]);
        (0..self.offers.len()).filter(|&i| fits(&self.offers[i])).collect()
    }
}

/// What has happened since the last look.
#[derive(Debug, Default)]
pub struct News {
    pub changed: bool,
    pub arrived: Option<Arrived>,
    /// The address of the page that has arrived, if it is one.
    pub page: Option<String>,
    pub trouble: Option<String>,
}

pub struct Import {
    /// Articles are looked for now, and not books.
    pub articles: bool,
    /// It began at the tile on Home, and leads back there.
    pub from_home: bool,
    books: PathBuf,
    kept: PathBuf,
    drive: PathBuf,
    /// vid's own folders, whose files are no news.
    own: Vec<PathBuf>,
    pub web: Option<Web>,
    background: fn(),
    /// None until they have been looked through.
    pub folders: Option<Vec<Folder>>,
    looking: Option<Receiver<Vec<Folder>>>,
    pub shop: Option<Shop>,
    queue: Vec<Want>,
    doing: Option<(Want, Receiver<Result<Arrived, String>>)>,
    /// Ends the copy that is being made.
    halt: Arc<AtomicBool>,
}

impl Import {
    pub fn new(setup: &Setup) -> Import {
        tidy(&setup.books);
        tidy(&setup.articles);
        let own = setup.own.iter().chain([&setup.books, &setup.articles, &setup.data, &setup.cache]);
        Import {
            articles: false,
            from_home: false,
            books: setup.books.clone(),
            kept: setup.articles.clone(),
            drive: setup.drive.clone(),
            own: own.cloned().collect(),
            web: setup.web.clone(),
            background: setup.background,
            folders: None,
            looking: None,
            shop: None,
            queue: Vec::new(),
            doing: None,
            halt: Arc::default(),
        }
    }

    /// From now on it is about articles, or about books.
    /// The way back from the screens that bring something in.
    pub fn back(&self) -> (&'static str, Action) {
        match (self.from_home, self.articles) {
            (true, _) => ("Home", Action::Home),
            (_, true) => ("Add articles", Action::ImportArticles),
            _ => ("Add books", Action::Import),
        }
    }

    pub fn about(&mut self, articles: bool) {
        if self.articles != articles {
            self.articles = articles;
            (self.folders, self.looking) = (None, None);
        }
    }

    /// Looks for folders with books or articles on the drive.
    pub fn look_around(&mut self) {
        if self.looking.is_none() {
            let (drive, own) = (self.drive.clone(), self.own.clone());
            let kinds = if self.articles { &ARTICLES[..] } else { &KINDS[..] };
            self.looking = work(self.background, move || {
                let (mut folders, mut most) = (Vec::new(), MOST_FILES);
                walk(&drive, Path::new(""), (&own, kinds), 0, &mut most, &mut folders);
                folders.sort_by_key(|folder: &Folder| folder.name.to_lowercase());
                folders
            });
        }
    }

    /// Gives a quick answer the chance to come before anything is drawn.
    pub fn wait_for_folders(&mut self, patience: Duration) {
        if let Some(Ok(folders)) = self.looking.as_ref().map(|looking| looking.recv_timeout(patience)) {
            self.folders = Some(folders);
            self.looking = None;
        }
    }

    /// Opens a source. Its list stays while the reader goes back and forth.
    pub fn visit(&mut self, source: Source, words: &str) {
        let words = if source.whole() { "" } else { words.trim() };
        let same = self.shop.as_ref().is_some_and(|shop| {
            shop.source == source
                && shop.words == words
                && shop.trouble.is_none()
                && (shop.asking() || !shop.offers.is_empty())
        });
        if !same {
            self.shop = Some(Shop {
                source,
                offers: Vec::new(),
                words: words.to_owned(),
                next: Some(source.ask(words)),
                asking: None,
                trouble: None,
            });
            self.ask_more();
        }
    }

    /// Fetches the next part of the list.
    pub fn ask_more(&mut self) {
        let (Some(shop), Some(web)) = (&mut self.shop, &self.web) else { return };
        if shop.asking.is_some() {
            return;
        }
        if let Some(address) = shop.next.clone() {
            let (web, source) = (web.clone(), shop.source);
            shop.trouble = None;
            shop.asking = work(self.background, move || {
                let text = web.list(&address).map_err(|error| error.to_string())?;
                source.read(&address, &text)
            });
        }
    }

    pub fn state(&self, file: &str, here: impl Fn(&str) -> Option<usize>) -> State {
        let same = |want: &Want| want.article == self.articles && want.file == file;
        if let Some(at) = here(file) {
            State::Here(at)
        } else if self.doing.as_ref().is_some_and(|(want, _)| same(want)) {
            State::Coming
        } else if self.queue.iter().any(same) {
            State::Waiting
        } else {
            State::Away
        }
    }

    /// Fetches an offer.
    pub fn fetch(&mut self, offer: usize) {
        let Some(shop) = &self.shop else { return };
        let Some(offer) = shop.offers.get(offer) else { return };
        let from = match offer.addresses.first() {
            Some(address) if shop.source == Source::Wikipedia => From::Wikipedia(address.clone()),
            _ => From::Web(offer.addresses.clone()),
        };
        self.want(Want { article: self.articles, file: offer.file.clone(), title: offer.title.clone(), from });
    }

    /// Fetches a page of the internet. Its state can be asked for by its address.
    pub fn fetch_page(&mut self, address: &str) {
        let from = From::Page(address.to_owned());
        self.want(Want { article: true, file: address.to_owned(), title: address.to_owned(), from });
    }

    /// Copies a file from a folder.
    pub fn copy(&mut self, folder: usize, file: usize) {
        let Some(folder) = self.folders.as_ref().and_then(|folders| folders.get(folder)) else { return };
        let Some(found) = folder.files.get(file) else { return };
        let name = self.name_for(found);
        let from = From::Folder(self.drive.join(&folder.name).join(&found.name));
        self.want(Want { article: self.articles, file: name, title: found.name.clone(), from });
    }

    fn folder_for(&self, article: bool) -> &Path {
        if article { &self.kept } else { &self.books }
    }

    /// Where a found file goes. Another book of the same name is not replaced.
    pub fn name_for(&self, found: &Found) -> String {
        let path = Path::new(&found.name);
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let kind = path.extension().unwrap_or_default().to_string_lossy();
        let names = (1..100).map(|i| if i == 1 { found.name.clone() } else { format!("{stem} ({i}).{kind}") });
        let free = |name: &String| {
            fs::metadata(self.folder_for(self.articles).join(name))
                .map_or(true, |there| there.is_file() && there.len() == found.size)
        };
        names.into_iter().find(free).unwrap_or_else(|| found.name.clone())
    }

    fn want(&mut self, want: Want) {
        if self.state(&want.file, |_| None) == State::Away {
            self.queue.push(want);
            self.start_next();
        }
    }

    fn start_next(&mut self) {
        while self.doing.is_none() && !self.queue.is_empty() {
            let want = self.queue.remove(0);
            let folder = self.folder_for(want.article).to_owned();
            let to = folder.join(&want.file);
            let (article, file) = (want.article, want.file.clone());
            let answer = match &want.from {
                From::Folder(from) => {
                    let (from, halt) = (from.clone(), Arc::<AtomicBool>::default());
                    self.halt = halt.clone();
                    work(self.background, move || {
                        copy(&from, &to, &halt)?;
                        let (title, site) = if article { about(&to) } else { Default::default() };
                        Ok(Arrived { article, file, title, site })
                    })
                }
                From::Web(addresses) => {
                    let (Some(web), addresses) = (self.web.clone(), addresses.clone()) else { continue };
                    work(self.background, move || {
                        web.book(&addresses, &to).map_err(|error| error.to_string())?;
                        Ok(Arrived { article, file, ..Arrived::default() })
                    })
                }
                From::Wikipedia(address) | From::Page(address) => {
                    let (Some(web), address) = (self.web.clone(), address.clone()) else { continue };
                    let wikipedia = matches!(want.from, From::Wikipedia(_));
                    work(self.background, move || {
                        let get = |address: &str| web.list(address).map_err(|error| error.to_string());
                        let (mut address, mut text) = (address.clone(), get(&address)?);
                        if let Some(next) = pages::forward(&address, &text).filter(|_| !wikipedia) {
                            text = get(&next)?;
                            address = next;
                        }
                        keep(if wikipedia { pages::wikipedia(&text)? } else { pages::web(&address, &text)? }, &folder)
                    })
                }
            };
            self.doing = answer.map(|answer| (want, answer));
        }
    }

    /// Takes in whatever has come.
    pub fn look(&mut self) -> News {
        let mut news = News::default();
        match self.looking.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(answer) => {
                self.looking = None;
                let folders = Some(answer.unwrap_or_default());
                news.changed |= folders != self.folders;
                self.folders = folders;
            }
        }
        if let Some(shop) = &mut self.shop
            && let Some(asking) = &shop.asking
            && let Some(answer) = came(asking)
        {
            shop.asking = None;
            news.changed = true;
            match answer {
                Ok(batch) => {
                    // The lists move while they are read, so some come twice.
                    let new =
                        batch.offers.into_iter().filter(|offer| !shop.offers.iter().any(|o| o.file == offer.file));
                    let new: Vec<Offer> = new.collect();
                    shop.next = batch.next.filter(|_| !new.is_empty());
                    shop.offers.extend(new);
                }
                Err(error) => {
                    eprintln!("the list of {}: {error}", shop.source.name());
                    shop.trouble = Some(error);
                }
            }
        }
        if let Some((_, answer)) = &self.doing
            && let Some(answer) = came(answer)
            && let Some((want, _)) = self.doing.take()
        {
            news.changed = true;
            match answer {
                Ok(arrived) => {
                    news.page = matches!(want.from, From::Page(_)).then_some(want.file);
                    news.arrived = Some(arrived);
                }
                Err(error) => {
                    eprintln!("{}: {error}", want.file);
                    if error == OFFLINE {
                        // The others would only fail one by one.
                        self.queue.retain(|want| matches!(want.from, From::Folder(_)));
                    }
                    news.trouble = (error != STOPPED)
                        .then(|| format!("\u{201c}{}\u{201d} could not be added. {error}", want.title));
                }
            }
            self.start_next();
        }
        news
    }

    /// The drive may be about to be taken away. Whatever had not arrived is
    /// asked for again by a tap.
    pub fn stop(&mut self) {
        self.queue.clear();
        self.halt.store(true, Ordering::Relaxed);
        if let Some(web) = &self.web {
            web.stop();
        }
        // Until its file is closed. How it ended is told at the next look.
        if let Some((_, answer)) = &mut self.doing
            && let Ok(ended) = answer.recv_timeout(Duration::from_secs(3))
        {
            let (tell, told) = channel();
            let _ = tell.send(ended);
            *answer = told;
        }
    }
}

/// Removes what was left of books that were on their way when vid ended.
fn tidy(books: &Path) {
    for entry in fs::read_dir(books).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(".part").is_some_and(|name| Format::of(name).is_some()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// What a thread has answered, if it has.
fn came<T>(answer: &Receiver<Result<T, String>>) -> Option<Result<T, String>> {
    match answer.try_recv() {
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err("It stopped by mistake.".into())),
        Ok(answer) => Some(answer),
    }
}

/// The title of an article and where it is from.
pub(crate) fn about(file: &Path) -> (String, String) {
    let mut text = Vec::new();
    let read = File::open(file).and_then(|file| file.take(MOST_READ).read_to_end(&mut text));
    let text = String::from_utf8_lossy(&text);
    let html = file.extension().is_none_or(|kind| !kind.eq_ignore_ascii_case("md"));
    let article = if html { clean::html(&text, &|_| true) } else { clean::markdown(&text, &|_| true) };
    let title = Some(article.title).filter(|title| read.is_ok() && !title.is_empty());
    (title.unwrap_or_else(|| file_title(file)), article.site)
}

/// Writes an article. One that is there already stays, with its highlights.
fn keep(page: Page, folder: &Path) -> Result<Arrived, String> {
    let to = folder.join(&page.file);
    if !to.exists() {
        let part = part(&to);
        let written = fs::create_dir_all(folder)
            .and_then(|()| File::create(&part))
            .and_then(|mut file| file.write_all(page.text.as_bytes()).and_then(|()| file.sync_all()))
            .and_then(|()| fs::rename(&part, &to));
        if let Err(error) = written {
            let _ = fs::remove_file(&part);
            return Err(format!("It could not be written: {error}."));
        }
    }
    Ok(Arrived { article: true, file: page.file, title: page.title, site: page.site })
}

fn copy(from: &Path, to: &Path, halt: &AtomicBool) -> Result<(), String> {
    let part = part(to);
    let copied = fs::create_dir_all(to.parent().unwrap_or(to))
        .and_then(|()| {
            let (mut from, mut to) = (File::open(from)?, File::create(&part)?);
            let mut some = vec![0; 256 * 1024];
            loop {
                if halt.load(Ordering::Relaxed) {
                    return Err(Error::from(ErrorKind::Interrupted));
                }
                match from.read(&mut some)? {
                    0 => return to.sync_all(),
                    count => to.write_all(&some[..count])?,
                }
            }
        })
        .and_then(|()| fs::rename(&part, to));
    copied.map_err(|error| {
        let _ = fs::remove_file(&part);
        match error.kind() {
            ErrorKind::StorageFull => "The drive is full.".into(),
            ErrorKind::Interrupted if halt.load(Ordering::Relaxed) => STOPPED.into(),
            _ => format!("The file could not be copied: {error}."),
        }
    })
}

/// Collects the folders that hold books.
fn walk(
    drive: &Path,
    inside: &Path,
    (own, kinds): (&[PathBuf], &[&str]),
    depth: u32,
    most: &mut usize,
    folders: &mut Vec<Folder>,
) {
    let mut files = Vec::new();
    for entry in fs::read_dir(drive.join(inside)).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Links are not followed, so nothing is found twice.
        let (Ok(about), path) = (entry.metadata(), inside.join(&name)) else { continue };
        if name.starts_with('.') || *most == 0 {
            continue;
        }
        if about.is_dir() {
            // Amazon keeps what belongs to a book in a folder of this kind.
            let books = !name.ends_with(".sdr") && !(depth == 0 && NOT_BOOKS.contains(&name.as_str()));
            if books && depth < 6 && !own.contains(&drive.join(&path)) {
                walk(drive, &path, (own, kinds), depth + 1, most, folders);
            }
        } else if about.is_file() && about.len() > 0 {
            let kind = Path::new(&name).extension().map(|kind| kind.to_string_lossy().to_lowercase());
            if kind.is_some_and(|kind| kinds.contains(&kind.as_str())) {
                *most -= 1;
                files.push(Found { name, size: about.len() });
            }
        }
    }
    if !files.is_empty() {
        files.sort_by_key(|file| file.name.to_lowercase());
        folders.push(Folder { name: inside.to_string_lossy().into_owned(), files });
    }
}
