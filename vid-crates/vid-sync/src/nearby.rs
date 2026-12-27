//! Receives files from LocalSend, an app for phones and computers in the same
//! Wi-Fi. Written from its public protocol: <https://github.com/localsend/protocol>.
//!
//! While this is open it announces itself every few seconds. An app that hears
//! that answers over HTTP, and can offer files from then on. Nothing is written
//! before the reader has said yes. It does not listen for others, and it says
//! that it does not encrypt, which the app then goes by.

use crate::json::Json;
use crate::{Result, file_name, part, unpercent};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Where everybody listens for announcements.
const GROUP: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 167), 53317);
const ANNOUNCE: Duration = Duration::from_secs(2);
/// The sender does not wait for ever for a yes.
const ANSWER: Duration = Duration::from_secs(120);
/// Nothing for this long, and the sender has gone.
const PATIENCE: Duration = Duration::from_secs(30);
const MOST_GUESTS: usize = 16;
const MOST_FILES: usize = 500;
/// The offer, which names every file.
const MOST_OFFER: usize = 2 << 20;
/// Left free on the drive.
const SPARE: u64 = 50 << 20;

pub type Place = Box<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What the receiver needs from the rest of vid.
pub struct Setup {
    /// How others see this device.
    pub name: String,
    /// 0 is for trying it: any port, which only this machine can reach, and
    /// nobody is told.
    pub port: u16,
    /// A file with a random number, by which the app knows this device again.
    pub id: PathBuf,
    /// The folder for a file of this name; None if vid cannot use it.
    pub place: Place,
    /// A file is here now.
    pub took: Box<dyn Fn(&Path) + Send + Sync>,
    /// Free bytes, if that is known.
    pub room: Box<dyn Fn() -> Option<u64> + Send + Sync>,
    /// Lets others in, or no longer.
    pub door: fn(bool) -> std::result::Result<(), String>,
    pub background: fn(),
}

/// How it stands, for the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Nobody has offered anything.
    Waiting,
    /// Somebody waits for a yes or no.
    Asked { from: String, files: Vec<Offered> },
    /// `percent` of all bytes are here, and `done` files.
    Coming { from: String, file: String, done: usize, all: usize, percent: u8 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub name: String,
    pub size: u64,
    /// vid can use it.
    pub wanted: bool,
}

enum Stage {
    Free,
    Asked { from: String, files: Vec<Offered>, answer: Option<bool> },
    Session(Session),
}

struct Session {
    id: String,
    ip: IpAddr,
    from: String,
    files: Vec<Expected>,
    /// When something of it was heard last.
    heard: Instant,
}

struct Expected {
    id: String,
    token: String,
    folder: PathBuf,
    name: String,
    size: u64,
    got: u64,
    how: How,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    New,
    Coming,
    Here,
    Failed,
}

struct State {
    stage: Stage,
    /// Something to tell the reader.
    said: Option<String>,
    /// Those who are being talked to, so that they can be hung up on.
    guests: Vec<(u64, TcpStream)>,
    next_guest: u64,
    /// When something last happened.
    busy: Instant,
}

struct Shared {
    setup: Setup,
    /// Everything about this device that others are told.
    fingerprint: String,
    port: u16,
    state: Mutex<State>,
    answered: Condvar,
    ended: AtomicBool,
    /// At least one app has answered.
    found: AtomicBool,
}

pub struct Nearby {
    shared: Arc<Shared>,
    door: Option<JoinHandle<()>>,
}

impl Nearby {
    /// Opens the door and starts to announce this device.
    pub fn open(setup: Setup) -> Result<Nearby> {
        let from = if setup.port == 0 { Ipv4Addr::LOCALHOST } else { Ipv4Addr::UNSPECIFIED };
        let listener = TcpListener::bind((from, setup.port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let fingerprint = fingerprint(&setup.id)?;
        (setup.door)(true)?;
        let state = State { stage: Stage::Free, said: None, guests: Vec::new(), next_guest: 0, busy: Instant::now() };
        let shared = Arc::new(Shared {
            setup,
            fingerprint,
            port,
            state: Mutex::new(state),
            answered: Condvar::new(),
            ended: AtomicBool::new(false),
            found: AtomicBool::new(false),
        });
        let theirs = Arc::clone(&shared);
        // Closes the door again if this fails.
        let mut nearby = Nearby { shared, door: None };
        nearby.door = Some(spawn("vid-nearby", move || theirs.keep_open(&listener))?);
        Ok(nearby)
    }

    pub fn port(&self) -> u16 {
        self.shared.port
    }

    pub fn standing(&self) -> Standing {
        match &self.shared.state().stage {
            Stage::Free | Stage::Asked { answer: Some(_), .. } => Standing::Waiting,
            Stage::Asked { from, files, .. } => Standing::Asked { from: from.clone(), files: files.clone() },
            Stage::Session(session) => {
                let files = &session.files;
                let (got, all) = files.iter().fold((0, 0), |(got, all), file| (got + file.got, all + file.size));
                let now = files.iter().find(|file| file.how == How::Coming);
                let now = now.or_else(|| files.iter().find(|file| file.how == How::New)).or(files.last());
                Standing::Coming {
                    from: session.from.clone(),
                    file: now.map(|file| file.name.clone()).unwrap_or_default(),
                    done: files.iter().filter(|file| file.how == How::Here).count(),
                    all: files.len(),
                    percent: (got * 100).checked_div(all).unwrap_or(100).min(100) as u8,
                }
            }
        }
    }

    /// Something for the reader, told once.
    pub fn said(&self) -> Option<String> {
        self.shared.state().said.take()
    }

    /// For how long nothing has happened.
    pub fn quiet(&self) -> Duration {
        self.shared.state().busy.elapsed()
    }

    /// Yes or no to what is offered.
    pub fn answer(&self, yes: bool) {
        if let Stage::Asked { answer, .. } = &mut self.shared.state().stage {
            *answer = Some(yes);
        }
        self.shared.answered.notify_all();
    }

    /// Ends what is coming. The files that are complete stay.
    pub fn stop(&self) {
        let mut state = self.shared.state();
        if matches!(state.stage, Stage::Session(_)) {
            state.stage = Stage::Free;
            state.hang_up();
        }
    }
}

impl Drop for Nearby {
    /// Waits until every file is closed, because the drive may go next.
    fn drop(&mut self) {
        self.shared.ended.store(true, Ordering::Relaxed);
        self.shared.state().hang_up();
        self.shared.answered.notify_all();
        if let Some(door) = self.door.take() {
            let _ = door.join();
        }
        let since = Instant::now();
        while !self.shared.state().guests.is_empty() && since.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if let Err(error) = (self.shared.setup.door)(false) {
            eprintln!("nearby: {error}");
        }
    }
}

impl State {
    fn hang_up(&mut self) {
        for (_, stream) in &self.guests {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    /// The session of this name with this sender.
    fn session(&mut self, id: Option<&String>, ip: IpAddr) -> Option<&mut Session> {
        match &mut self.stage {
            Stage::Session(session) if Some(&session.id) == id && session.ip == ip => Some(session),
            _ => None,
        }
    }

    /// Ends the session once nothing of it is left to come.
    fn settle(&mut self) {
        if let Stage::Session(session) = &self.stage
            && session.files.iter().all(|file| matches!(file.how, How::Here | How::Failed))
        {
            self.stage = Stage::Free;
        }
    }
}

/// Leaves even if answering fails badly.
struct Guest(Arc<Shared>, u64);

impl Drop for Guest {
    fn drop(&mut self) {
        self.0.state().guests.retain(|(guest, _)| *guest != self.1);
    }
}

/// A question, and what comes with it.
struct Request {
    method: String,
    path: String,
    query: Vec<(String, String)>,
    body: Body,
}

impl Request {
    fn query(&self, name: &str) -> Option<&String> {
        self.query.iter().find(|(other, _)| other == name).map(|(_, value)| value)
    }
}

type Status = &'static str;
const OK: Status = "200 OK";
const WRONG: Status = "400 Bad Request";
const NO: Status = "403 Forbidden";
const BUSY: Status = "409 Conflict";
const FAILED: Status = "500 Internal Server Error";

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|broken| broken.into_inner())
    }

    fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// What others are told about this device.
    fn about(&self, more: Vec<(&str, Json)>) -> Json {
        let mut fields = vec![
            ("alias", Json::text(&*self.setup.name)),
            ("version", Json::text("2.1")),
            ("deviceModel", Json::text("vid")),
            ("deviceType", Json::text("mobile")),
            ("fingerprint", Json::text(&*self.fingerprint)),
            ("download", Json::Bool(false)),
        ];
        fields.extend(more);
        Json::Map(fields.into_iter().map(|(name, json)| (name.to_owned(), json)).collect())
    }

    fn keep_open(self: &Arc<Shared>, listener: &TcpListener) {
        let hello = self.about(vec![
            ("port", Json::Number(self.port.to_string())),
            ("protocol", Json::text("http")),
            ("announce", Json::Bool(true)),
        ]);
        let hello = hello.write();
        let mut announced: Option<Instant> = None;
        let mut last = String::new();
        while !self.ended() {
            if announced.is_none_or(|when| when.elapsed() >= ANNOUNCE) {
                announced = Some(Instant::now());
                self.give_up_on_silence();
                if self.setup.port == 0 {
                    continue;
                }
                // Wi-Fi may be off, or come back; then the next one gets through.
                let sent = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
                    .and_then(|socket| socket.send_to(hello.as_bytes(), GROUP))
                    .map_or_else(|error| error.to_string(), |_| "announced".to_owned());
                if sent != last {
                    eprintln!("nearby: {sent}");
                    last = sent;
                }
            }
            match listener.accept() {
                Ok((stream, from)) => self.welcome(stream, from.ip()),
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        }
    }

    /// A sender that has gone away without a word.
    fn give_up_on_silence(&self) {
        let mut state = self.state();
        if let Stage::Session(session) = &state.stage
            && session.heard.elapsed() > PATIENCE
        {
            state.said = Some(format!("\u{201c}{}\u{201d} has stopped sending.", session.from));
            state.stage = Stage::Free;
            state.hang_up();
        }
    }

    fn welcome(self: &Arc<Shared>, stream: TcpStream, ip: IpAddr) {
        let guest = {
            let mut state = self.state();
            let Ok(other) = stream.try_clone() else { return };
            if state.guests.len() >= MOST_GUESTS {
                return;
            }
            state.next_guest += 1;
            let guest = state.next_guest;
            state.guests.push((guest, other));
            Guest(Arc::clone(self), guest)
        };
        let started = spawn("vid-nearby-guest", move || {
            (guest.0.setup.background)();
            if let Err(error) = guest.0.answer(&stream, ip)
                && !guest.0.ended()
            {
                eprintln!("nearby: {error}");
            }
        });
        if let Err(error) = started {
            eprintln!("nearby: {error}");
        }
    }

    fn answer(&self, stream: &TcpStream, ip: IpAddr) -> Result<()> {
        // The door does not wait, and on some systems its guests inherit that.
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let mut from = BufReader::with_capacity(64 << 10, stream);
        let mut request = read_request(&mut from)?;
        let (status, body) = match (&*request.method, &*request.path) {
            ("POST", "/api/localsend/v2/register") => {
                // Hanging up on words that were not read could take the answer with it.
                let _ = request.body.all(&mut from, 64 << 10);
                if !self.found.swap(true, Ordering::Relaxed) {
                    eprintln!("nearby: an app has found this Kindle");
                }
                (OK, Some(self.about(Vec::new())))
            }
            ("GET", "/api/localsend/v2/info") => (OK, Some(self.about(Vec::new()))),
            ("POST", "/api/localsend/v2/prepare-upload") => match request.body.all(&mut from, MOST_OFFER) {
                Ok(text) => self.offer(stream, ip, &text)?,
                Err(_) => (WRONG, None),
            },
            ("POST", "/api/localsend/v2/upload") => (self.upload(ip, &mut request, &mut from), None),
            ("POST", "/api/localsend/v2/cancel") => {
                let mut state = self.state();
                if let Some(session) = state.session(request.query("sessionId"), ip) {
                    state.said = Some(format!("\u{201c}{}\u{201d} has stopped sending.", session.from));
                    state.stage = Stage::Free;
                    // This one still gets its answer.
                    let own = stream.peer_addr().ok();
                    for (_, guest) in state.guests.iter().filter(|(_, guest)| guest.peer_addr().ok() != own) {
                        let _ = guest.shutdown(Shutdown::Both);
                    }
                }
                (OK, None)
            }
            _ => ("404 Not Found", None),
        };
        let body = body.map(|json| json.write()).unwrap_or_default();
        let kind = "Content-Type: application/json; charset=utf-8";
        let head =
            format!("HTTP/1.1 {status}\r\n{kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
        let mut to = stream;
        to.write_all(head.as_bytes())?;
        to.write_all(body.as_bytes())?;
        to.flush()?;
        if status != OK {
            // The rest of an unwanted file is on its way. Hanging up at once
            // would take the answer with it.
            let _ = stream.shutdown(Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = std::io::copy(&mut from.take(4 << 20), &mut std::io::sink());
        }
        Ok(())
    }

    /// Somebody wants to send files. Asks the reader, and waits for that.
    fn offer(&self, stream: &TcpStream, ip: IpAddr, text: &str) -> Result<(Status, Option<Json>)> {
        let Some((from, files)) = Json::read(text).ok().and_then(|json| read_offer(&json)) else {
            return Ok((WRONG, None));
        };
        let mut wanted: Vec<Expected> = Vec::new();
        let mut shown = Vec::new();
        for (id, name, size, message) in files {
            let folder = if message { None } else { (self.setup.place)(&name) };
            shown.push(Offered { name: name.clone(), size, wanted: folder.is_some() });
            if let Some(folder) = folder {
                // Two of the same name do not get in each other's way.
                let taken = |name: &str| {
                    wanted.iter().any(|other| other.folder == folder && other.name.eq_ignore_ascii_case(name))
                };
                let free = numbered(&name).find(|name| !taken(name));
                let name = free.unwrap_or(name);
                wanted.push(Expected { id, token: random()?, folder, name, size, got: 0, how: How::New });
            }
        }
        shown.sort_by_key(|file| !file.wanted);
        let all: u64 = wanted.iter().map(|file| file.size).fold(0, u64::saturating_add);

        let mut state = self.state();
        state.busy = Instant::now();
        if !matches!(state.stage, Stage::Free) {
            return Ok((BUSY, None));
        }
        if wanted.is_empty() {
            state.said = Some(format!(
                "\u{201c}{from}\u{201d} wanted to send something that vid cannot open. It takes EPUB, PDF, MOBI, FB2, CBZ, TXT, Markdown and HTML files."
            ));
            return Ok((NO, None));
        }
        if (self.setup.room)().is_some_and(|room| all.saturating_add(SPARE) > room) {
            state.said = Some(format!("The Kindle has no room for what \u{201c}{from}\u{201d} wanted to send."));
            return Ok((NO, None));
        }
        state.stage = Stage::Asked { from: from.clone(), files: shown, answer: None };
        let since = Instant::now();
        let yes = loop {
            state = self
                .answered
                .wait_timeout(state, Duration::from_millis(300))
                .unwrap_or_else(|broken| broken.into_inner())
                .0;
            let Stage::Asked { answer, .. } = &state.stage else { break false };
            if let Some(answer) = answer {
                break *answer;
            }
            if self.ended() || since.elapsed() > ANSWER || gone(stream) {
                break false;
            }
        };
        state.busy = Instant::now();
        if !yes || self.ended() {
            state.stage = Stage::Free;
            return Ok((NO, None));
        }
        let id = random()?;
        let tokens = wanted.iter().map(|file| (file.id.clone(), Json::text(&*file.token))).collect();
        eprintln!("nearby: {} files, {} KB", wanted.len(), all >> 10);
        state.stage = Stage::Session(Session { id: id.clone(), ip, from, files: wanted, heard: Instant::now() });
        Ok((OK, Some(Json::map([("sessionId", Json::Text(id)), ("files", Json::Map(tokens))]))))
    }

    /// One of the files that were asked for.
    fn upload(&self, ip: IpAddr, request: &mut Request, from: &mut impl BufRead) -> Status {
        let (session, file, token) = (request.query("sessionId"), request.query("fileId"), request.query("token"));
        let (Some(session), Some(file), Some(token)) = (session.cloned(), file.cloned(), token.cloned()) else {
            return WRONG;
        };
        // Finds it again each time, as the session may have ended meanwhile.
        let with = |change: &mut dyn FnMut(&mut Expected)| {
            let mut state = self.state();
            state.busy = Instant::now();
            let session = state.session(Some(&session), ip)?;
            session.heard = Instant::now();
            let file = session.files.iter_mut().find(|other| other.id == file && other.token == token)?;
            change(file);
            Some(())
        };
        let mut found = None;
        with(&mut |file| {
            // Nothing comes twice.
            if file.how == How::New {
                file.how = How::Coming;
                found = Some((file.folder.clone(), file.name.clone(), file.size));
            }
        });
        let Some((folder, name, size)) = found else { return NO };
        let part = part(&folder.join(&name));
        let mut got = 0;
        let written = (|| -> std::io::Result<()> {
            fs::create_dir_all(&folder)?;
            let mut to = File::create(&part)?;
            let mut some = vec![0; 64 << 10];
            loop {
                let count = request.body.read(from, &mut some)?;
                if count == 0 {
                    break;
                }
                got += count as u64;
                if got > size {
                    return Err(std::io::Error::other("it is longer than was said"));
                }
                to.write_all(&some[..count])?;
                if with(&mut |file| file.got = got).is_none() {
                    return Err(ErrorKind::Interrupted.into());
                }
            }
            if got < size {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            to.sync_all()
        })();
        // Under the lock, so that two files cannot get the same name.
        let mut state = self.state();
        let goes_on = state.session(Some(&session), ip).is_some() && !self.ended();
        let kept = written
            .and_then(|()| if goes_on { keep(&part, &folder, &name) } else { Err(ErrorKind::Interrupted.into()) });
        if kept.is_err() {
            let _ = fs::remove_file(&part);
        }
        if let Some(open) = state.session(Some(&session), ip)
            && let Some(file) = open.files.iter_mut().find(|other| other.id == file)
        {
            file.how = if kept.is_ok() { How::Here } else { How::Failed };
            file.got = file.size;
        }
        match kept {
            Ok(path) => {
                state.settle();
                drop(state);
                (self.setup.took)(&path);
                OK
            }
            Err(error) => {
                if goes_on {
                    eprintln!("nearby: {name}: {error}");
                    let why = if error.kind() == ErrorKind::StorageFull { " The drive is full." } else { "" };
                    state.said = Some(format!("\u{201c}{name}\u{201d} did not arrive.{why}"));
                }
                state.settle();
                FAILED
            }
        }
    }
}

/// Gives a complete file its name. One that is there already is not replaced.
fn keep(part: &Path, folder: &Path, name: &str) -> std::io::Result<PathBuf> {
    for name in numbered(name) {
        let to = folder.join(name);
        if !to.exists() {
            fs::rename(part, &to)?;
            return Ok(to);
        }
        if same(part, &to)? {
            fs::remove_file(part)?;
            return Ok(to);
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// "a.epub", "a (2).epub" and so on.
fn numbered(name: &str) -> impl Iterator<Item = String> + '_ {
    let (stem, end) = name.rsplit_once('.').map_or((name, String::new()), |(stem, end)| (stem, format!(".{end}")));
    (1..1000).map(move |i| if i == 1 { name.to_owned() } else { format!("{stem} ({i}){end}") })
}

fn same(one: &Path, other: &Path) -> std::io::Result<bool> {
    let (one, other) = (File::open(one)?, File::open(other)?);
    if one.metadata()?.len() != other.metadata()?.len() {
        return Ok(false);
    }
    let (mut one, mut other) = (BufReader::with_capacity(64 << 10, one), BufReader::with_capacity(64 << 10, other));
    loop {
        let (a, b) = (one.fill_buf()?, other.fill_buf()?);
        let count = a.len().min(b.len());
        if count == 0 {
            return Ok(a.is_empty() && b.is_empty());
        }
        if a[..count] != b[..count] {
            return Ok(false);
        }
        one.consume(count);
        other.consume(count);
    }
}

/// Who offers, and for each file its id, its name, its size, and whether it is
/// only a message.
#[allow(clippy::type_complexity)]
fn read_offer(json: &Json) -> Option<(String, Vec<(String, String, u64, bool)>)> {
    let text = |json: &Json, name: &str| match json.step(name) {
        Some(Json::Text(text)) => Some(text.clone()),
        _ => None,
    };
    let from = text(json.step("info")?, "alias")?;
    let from: String = from.chars().filter(|letter| !letter.is_control()).take(40).collect();
    let Json::Map(files) = json.step("files")? else { return None };
    if files.is_empty() || files.len() > MOST_FILES {
        return None;
    }
    let files = files.iter().map(|(id, file)| {
        let Json::Number(size) = file.step("size")? else { return None };
        let message = text(file, "preview").is_some();
        Some((id.clone(), plain_name(&text(file, "fileName")?)?, size.parse().ok()?, message))
    });
    Some((from, files.collect::<Option<_>>()?))
}

/// The name alone, without the folders it was in, as the drive can hold it.
fn plain_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next()?;
    let clean: String = last.chars().filter(|letter| !letter.is_control()).collect();
    let clean = clean.trim().trim_start_matches('.');
    // Long names are cut before their ending.
    let (stem, end) = clean.rsplit_once('.').unwrap_or((clean, ""));
    let mut stem = stem.to_owned();
    while stem.len() + end.len() > 150 {
        stem.pop()?;
    }
    file_name(&if end.is_empty() { stem } else { format!("{stem}.{end}") })
}

/// The address of this device in the Wi-Fi.
pub fn own_address() -> Option<IpAddr> {
    // Nothing is sent; the system only looks which way it would go.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(SocketAddr::from(GROUP)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// The sender has hung up while it was waiting.
fn gone(stream: &TcpStream) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1)));
    let answer = stream.peek(&mut [0]);
    let _ = stream.set_read_timeout(Some(PATIENCE));
    match answer {
        Ok(count) => count == 0,
        Err(error) => !matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted),
    }
}

fn random() -> std::io::Result<String> {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn fingerprint(file: &Path) -> std::io::Result<String> {
    if let Ok(text) = fs::read_to_string(file)
        && text.len() == 32
        && text.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Ok(text);
    }
    let new = random()?;
    fs::write(file, &new)?;
    Ok(new)
}

fn spawn(name: &str, job: impl FnOnce() + Send + 'static) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).stack_size(256 << 10).spawn(job)
}

fn read_request(from: &mut impl BufRead) -> Result<Request> {
    let first = line(from)?;
    let mut words = first.split_whitespace();
    let (method, target) = (words.next().unwrap_or_default().to_owned(), words.next().unwrap_or_default());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query.split('&').filter_map(|pair| pair.split_once('='));
    let query = query.map(|(name, value)| (unpercent(name), unpercent(value))).collect();
    let path = path.to_owned();
    let mut body = Body { left: 0, chunked: false, first: true };
    for count in 0.. {
        let header = line(from)?;
        if header.is_empty() {
            break;
        }
        if count > 100 {
            return Err("the question makes no sense".into());
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => body.left = value.trim().parse()?,
            "transfer-encoding" => body.chunked = value.trim().eq_ignore_ascii_case("chunked"),
            _ => {}
        }
    }
    if body.chunked {
        body.left = 0;
    }
    Ok(Request { method, path, query, body })
}

/// A line without its end.
fn line(from: &mut impl BufRead) -> std::io::Result<String> {
    let mut line = Vec::new();
    from.take(8 << 10).read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// What comes with a question: a known number of bytes, or pieces that each say
/// how long they are.
struct Body {
    left: u64,
    chunked: bool,
    first: bool,
}

impl Body {
    /// Zero at the end.
    fn read(&mut self, from: &mut impl BufRead, to: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 && self.chunked {
            if !self.first {
                line(from)?;
            }
            self.first = false;
            let size = line(from)?;
            let size = u64::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16);
            self.left = size.map_err(|_| ErrorKind::InvalidData)?;
            self.chunked = self.left > 0;
        }
        let most = to.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        if most == 0 {
            return Ok(0);
        }
        let count = from.read(&mut to[..most])?;
        if count == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.left -= count as u64;
        Ok(count)
    }

    fn all(&mut self, from: &mut impl BufRead, most: usize) -> std::io::Result<String> {
        let (mut all, mut some) = (Vec::new(), vec![0; 16 << 10]);
        loop {
            match self.read(from, &mut some)? {
                0 => return String::from_utf8(all).map_err(|_| ErrorKind::InvalidData.into()),
                count => all.extend(&some[..count]),
            }
            if all.len() > most {
                return Err(ErrorKind::InvalidData.into());
            }
        }
    }
}
