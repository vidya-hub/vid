//! A pretend LocalSend app offers files to vid, properly and otherwise.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use vid_sync::json::Json;
use vid_sync::nearby::{Nearby, Setup, Standing};

struct Place {
    folder: PathBuf,
    took: Arc<Mutex<Vec<PathBuf>>>,
    nearby: Option<Nearby>,
}

static DOOR: AtomicU32 = AtomicU32::new(0);

impl Place {
    fn new(name: &str) -> Place {
        Place::with(name, 1 << 40, |_| Ok(()))
    }

    fn with(name: &str, room: u64, door: fn(bool) -> Result<(), String>) -> Place {
        let folder = std::env::temp_dir().join(format!("vid-nearby-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (books, took) = (folder.join("books"), Arc::new(Mutex::new(Vec::new())));
        let theirs = Arc::clone(&took);
        let nearby = Nearby::open(Setup {
            name: "vid Kindle".into(),
            port: 0,
            id: folder.join("id"),
            place: Box::new(move |name| name.ends_with(".epub").then(|| books.clone())),
            took: Box::new(move |path| theirs.lock().unwrap().push(path.to_owned())),
            room: Box::new(move || Some(room)),
            door,
            background: || {},
        });
        Place { folder, took, nearby: Some(nearby.unwrap()) }
    }

    fn nearby(&self) -> &Nearby {
        self.nearby.as_ref().unwrap()
    }

    fn ask(&self, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        self.send(
            &format!("{method} /api/localsend/v2/{path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n", body.len()),
            body,
        )
    }

    fn send(&self, head: &str, body: &[u8]) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.nearby().port())).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        // The other side may have hung up already.
        let _ = stream.write_all(body);
        let mut text = String::new();
        let _ = stream.read_to_string(&mut text);
        let status = text.get(9..12).and_then(|code| code.parse().ok()).unwrap_or(0);
        (status, text.split_once("\r\n\r\n").map(|(_, body)| body.to_owned()).unwrap_or_default())
    }

    /// Offers files, and answers on the Kindle.
    fn offer(&self, files: &[(&str, &str, usize)], yes: bool) -> (u16, String) {
        std::thread::scope(|scope| {
            let sender = scope.spawn(|| self.ask("POST", "prepare-upload", offer(files).as_bytes()));
            self.until(|standing| matches!(standing, Standing::Asked { .. }));
            self.nearby().answer(yes);
            sender.join().unwrap()
        })
    }

    /// Offers files, and tells the address for each.
    fn accepted(&self, files: &[(&str, &str, usize)]) -> (String, Vec<String>) {
        let (status, answer) = self.offer(files, true);
        assert_eq!(status, 200, "{answer}");
        let json = Json::read(&answer).unwrap();
        let session = json.go("sessionId").and_then(Json::words).unwrap();
        let address = |id: &str| {
            let token = json.step("files").unwrap().step(id).and_then(Json::words)?;
            Some(format!("upload?sessionId={session}&fileId={id}&token={token}"))
        };
        (session.clone(), files.iter().filter_map(|file| address(file.0)).collect())
    }

    fn until(&self, right: impl Fn(&Standing) -> bool) -> Standing {
        let since = Instant::now();
        loop {
            let standing = self.nearby().standing();
            if right(&standing) {
                return standing;
            }
            assert!(since.elapsed() < Duration::from_secs(5), "{standing:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn files(&self) -> Vec<String> {
        let names = std::fs::read_dir(self.folder.join("books")).into_iter().flatten().flatten();
        let mut names: Vec<String> = names.map(|file| file.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.nearby = None;
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// As the app writes it.
fn offer(files: &[(&str, &str, usize)]) -> String {
    let about = r#"{"alias":"Fast Mango","version":"2.1","deviceModel":"Pixel","deviceType":"mobile","fingerprint":"F","port":53317,"protocol":"https","download":false}"#;
    let files: Vec<String> = files
        .iter()
        .map(|(id, name, size)| {
            let name = Json::text(*name).write();
            format!(r#""{id}":{{"id":"{id}","fileName":{name},"size":{size},"fileType":"application/epub+zip","sha256":null,"preview":null}}"#)
        })
        .collect();
    format!(r#"{{"info":{about},"files":{{{}}}}}"#, files.join(","))
}

#[test]
fn files_come_after_a_yes() {
    let place = Place::new("yes");
    let (status, about) = place.ask("POST", "register", b"{}");
    let about = Json::read(&about).unwrap();
    assert_eq!((status, about.go("alias")), (200, Some(&Json::text("vid Kindle"))));
    assert_eq!(place.ask("GET", "info", b"").0, 200);

    let book = vec![7u8; 300_000];
    let files = [("a", "Moby Dick.epub", book.len()), ("b", "song.mp3", 5), ("c", "\u{0c15}\u{0c25}.epub", 3)];
    let (_, addresses) = place.accepted(&files);
    assert_eq!(addresses.len(), 2, "the song is not wanted");
    assert!(matches!(place.nearby().standing(), Standing::Coming { done: 0, all: 2, percent: 0, .. }));
    assert_eq!(place.ask("POST", &addresses[0], &book).0, 200);
    assert!(matches!(place.nearby().standing(), Standing::Coming { done: 1, all: 2, percent: 99, .. }));
    // The app sends in pieces when it does not say how much there is.
    let head = format!("POST /api/localsend/v2/{} HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n", addresses[1]);
    assert_eq!(place.send(&head, b"1\r\nx\r\n2;more\r\nyz\r\n0\r\n\r\n").0, 200);
    assert_eq!(place.nearby().standing(), Standing::Waiting);
    assert_eq!(place.files(), ["Moby Dick.epub", "\u{0c15}\u{0c25}.epub"]);
    assert_eq!(std::fs::read(place.folder.join("books/Moby Dick.epub")).unwrap(), book);
    assert_eq!(std::fs::read(place.folder.join("books/\u{0c15}\u{0c25}.epub")).unwrap(), b"xyz");
    assert_eq!(place.took.lock().unwrap().len(), 2);
    // Nothing more can come now.
    assert_eq!(place.ask("POST", &addresses[0], &book).0, 403);
}

#[test]
fn nothing_comes_without_a_yes() {
    let place = Place::new("no");
    assert_eq!(place.ask("POST", "upload?sessionId=a&fileId=a&token=a", b"x").0, 403);
    assert_eq!(place.ask("POST", "upload", b"x").0, 400);
    assert_eq!(place.offer(&[("a", "a.epub", 1)], false).0, 403);
    // Only things vid cannot open: the reader is not asked, but told.
    assert_eq!(place.ask("POST", "prepare-upload", offer(&[("a", "a.mp3", 1)]).as_bytes()).0, 403);
    assert!(place.nearby().said().unwrap().contains("Fast Mango"));
    let (_, addresses) = place.accepted(&[("a", "a.epub", 1)]);
    // Somebody else has to wait, and a wrong token opens nothing.
    assert_eq!(place.ask("POST", "prepare-upload", offer(&[("a", "a.epub", 1)]).as_bytes()).0, 409);
    assert_eq!(place.ask("POST", &format!("{}0", addresses[0]), b"x").0, 403);
    for nonsense in ["", "[]", "{", r#"{"info":{"alias":"x"},"files":{}}"#, r#"{"info":{},"files":{"a":{}}}"#] {
        assert_eq!(place.ask("POST", "prepare-upload", nonsense.as_bytes()).0, 400, "{nonsense}");
    }
    assert_eq!(place.ask("GET", "../../etc/passwd", b"").0, 404);
    assert!(place.files().is_empty());
}

#[test]
fn names_stay_in_the_folder() {
    let place = Place::new("names");
    let names =
        ["../../up.epub", "/etc/x.epub", "a\\b\\c:d?.epub", ".hidden.epub", &format!("{}.epub", "long".repeat(90))];
    for name in names {
        let (_, addresses) = place.accepted(&[("a", name, 1)]);
        assert_eq!(place.ask("POST", &addresses[0], b"x").0, 200, "{name}");
    }
    assert_eq!(place.files().len(), names.len(), "{:?}", place.files());
    for path in place.took.lock().unwrap().iter() {
        assert_eq!(path.parent(), Some(&*place.folder.join("books")));
    }
    assert!(place.files().contains(&"up.epub".to_owned()) && place.files().contains(&"c%3Ad%3F.epub".to_owned()));
}

#[test]
fn a_book_is_never_replaced() {
    let place = Place::new("same");
    let both = [("a", "a.epub", 3), ("b", "folder/A.epub", 3)];
    let (_, addresses) = place.accepted(&both);
    assert_eq!(place.ask("POST", &addresses[0], b"one").0, 200);
    assert_eq!(place.ask("POST", &addresses[1], b"two").0, 200);
    for (text, files) in [(b"one", 2), (b"new", 3), (b"new", 3)] {
        let (_, addresses) = place.accepted(&[("a", "a.epub", 3)]);
        assert_eq!(place.ask("POST", &addresses[0], text).0, 200);
        assert_eq!(place.files().len(), files);
    }
    assert_eq!(std::fs::read(place.folder.join("books/a.epub")).unwrap(), b"one");
}

#[test]
fn what_is_cut_short_is_not_kept() {
    let place = Place::new("short");
    let read = |standing: &Standing| matches!(standing, Standing::Coming { percent: 1.., .. });
    let begin = |address: &str| {
        let mut stream = TcpStream::connect(("127.0.0.1", place.nearby().port())).unwrap();
        let head = format!("POST /api/localsend/v2/{address} HTTP/1.1\r\nContent-Length: 1000\r\n\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&[1; 500]).unwrap();
        stream
    };
    // The phone is gone.
    let (_, addresses) = place.accepted(&[("a", "a.epub", 1000)]);
    let stream = begin(&addresses[0]);
    place.until(read);
    drop(stream);
    place.until(|standing| *standing == Standing::Waiting);
    assert!(place.nearby().said().unwrap().contains("did not arrive"));
    // The sender stops it.
    let (session, addresses) = place.accepted(&[("a", "a.epub", 1000)]);
    let _stream = begin(&addresses[0]);
    place.until(read);
    assert_eq!(place.ask("POST", &format!("cancel?sessionId={session}"), b"").0, 200);
    assert_eq!(place.nearby().standing(), Standing::Waiting);
    assert!(place.nearby().said().unwrap().contains("stopped"));
    // The reader stops it.
    let (_, addresses) = place.accepted(&[("a", "a.epub", 1000), ("b", "b.epub", 1)]);
    let _stream = begin(&addresses[0]);
    place.until(read);
    place.nearby().stop();
    assert_eq!(place.ask("POST", &addresses[1], b"x").0, 403);
    // More comes than was said.
    let (_, addresses) = place.accepted(&[("a", "a.epub", 10)]);
    assert_eq!(place.ask("POST", &addresses[0], &[0; 5000]).0, 500);
    std::thread::sleep(Duration::from_millis(100));
    assert!(place.files().is_empty(), "{:?}", place.files());
}

#[test]
fn the_sender_can_change_its_mind() {
    let place = Place::new("mind");
    let mut stream = TcpStream::connect(("127.0.0.1", place.nearby().port())).unwrap();
    let text = offer(&[("a", "a.epub", 1)]);
    let head =
        format!("POST /api/localsend/v2/prepare-upload HTTP/1.1\r\nContent-Length: {}\r\n\r\n{text}", text.len());
    stream.write_all(head.as_bytes()).unwrap();
    place.until(|standing| matches!(standing, Standing::Asked { .. }));
    drop(stream);
    place.until(|standing| *standing == Standing::Waiting);
}

#[test]
fn a_full_drive_is_noticed_before() {
    let place = Place::with("full", 60 << 20, |_| Ok(()));
    let text = offer(&[("a", "a.epub", 20 << 20)]);
    assert_eq!(place.ask("POST", "prepare-upload", text.as_bytes()).0, 403);
    assert!(place.nearby().said().unwrap().contains("no room"));
}

#[test]
fn everything_is_closed_at_the_end() {
    fn door(open: bool) -> Result<(), String> {
        DOOR.fetch_add(if open { 1 } else { 100 }, Ordering::Relaxed);
        Ok(())
    }
    let mut place = Place::with("end", 1 << 40, door);
    let port = place.nearby().port();
    let (_, addresses) = place.accepted(&[("a", "a.epub", 1000)]);
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let head = format!("POST /api/localsend/v2/{} HTTP/1.1\r\nContent-Length: 1000\r\n\r\nabc", addresses[0]);
    stream.write_all(head.as_bytes()).unwrap();
    place.until(|_| Path::new(&place.folder.join("books/a.epub.part")).exists());
    let since = Instant::now();
    place.nearby = None;
    assert!(since.elapsed() < Duration::from_secs(1));
    assert!(place.files().is_empty());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    assert_eq!(DOOR.load(Ordering::Relaxed), 101);
}
