//! vid-hub and vid's side of it, over a real connection on this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use vid_hub::{Folder, serve};
use vid_sync::{Hub, Item, read_list};

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let folder = std::env::temp_dir().join(format!("vid-hub-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Place(folder)
    }

    fn put(&self, path: &str, what: impl AsRef<[u8]>) {
        let path = self.0.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, what).unwrap();
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hub(at: String) -> Hub {
    Hub { at, through: None, patience: Duration::from_secs(5) }
}

fn started(folder: &Path) -> Hub {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    let folder = Folder::new(folder).unwrap();
    std::thread::spawn(move || serve(&listener, folder));
    hub(at)
}

/// Answers every question with the same bytes, and says what it was asked.
fn pretend(answer: &'static [u8]) -> (Hub, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = listener.local_addr().unwrap().to_string();
    let (send, asked) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut first = String::new();
            let mut from = BufReader::new(stream.try_clone().unwrap());
            from.read_line(&mut first).unwrap();
            let mut line = String::new();
            while from.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let _ = send.send(first);
            let _ = stream.write_all(answer);
        }
    });
    (hub(at), asked)
}

#[test]
fn articles_arrive_whole() {
    let (server, kindle) = (Place::new("server"), Place::new("kindle"));
    server.put(
        "a note.md",
        "---\ndate: 2026-12-03\n---\n# A note\n\n![x](pics/one.png) ![gone](no.png) ![out](../out.png)\n",
    );
    server.put("pics/one.png", [0u8, 159, 146, 150, 10, 13]);
    server.put(
        "Tech/Why: \u{c24}\u{c46}\u{c32}\u{c41}\u{c17}\u{c41}?.html",
        "<title>Why</title><nav>Menu</nav><p>Words<img src='../pics/one.png'>",
    );
    server.put("Tech/old.md", "---\ndate: 2001-01-01\n---\nOnly words");
    server.put("secret.txt", "not an article");
    server.put(".hidden.md", "# Hidden");
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hosts", server.0.join("link.md")).unwrap();

    let hub = started(&server.0);
    let items = read_list(&hub.list().unwrap()).unwrap();
    let titles: Vec<&str> = items.iter().map(|item| item.title.as_str()).collect();
    assert_eq!(titles, ["Why", "A note", "old"]);
    assert_eq!(items[1].pictures, ["pics/one.png"]);
    assert_eq!(items[0].pictures, ["pics/one.png"]);

    for item in &items {
        hub.fetch(item, &kindle.0).unwrap();
    }
    let read = |path: &str| std::fs::read(kindle.0.join(path)).unwrap();
    assert_eq!(read("pics/one.png"), [0, 159, 146, 150, 10, 13]);
    assert!(read("a note.md").starts_with(b"# A note"));
    let page = String::from_utf8(read("Tech/Why%3A \u{c24}\u{c46}\u{c32}\u{c41}\u{c17}\u{c41}%3F.html")).unwrap();
    assert!(page.contains("<p>Words<img") && !page.contains("Menu"), "{page}");

    // The list is the same until something changes.
    assert_eq!(read_list(&hub.list().unwrap()).unwrap(), items);
    server.put("Tech/old.md", "# New title\n\nOther words");
    let new = read_list(&hub.list().unwrap()).unwrap();
    let new = new.iter().find(|item| item.path == "Tech/old.md").unwrap();
    assert!(new.title == "New title" && new.stamp != items[2].stamp);
}

#[test]
fn nothing_else_can_be_read() {
    let server = Place::new("closed");
    server.put("in/a.md", "# A");
    server.put("in/notes.txt", "private");
    server.put("outside.md", "# Outside");
    #[cfg(unix)]
    std::os::unix::fs::symlink(server.0.join("outside.md"), server.0.join("in/link.md")).unwrap();
    let hub = started(&server.0.join("in"));
    let ask = |request: &str| {
        let mut stream = TcpStream::connect(&hub.at).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        String::from_utf8_lossy(&answer).into_owned()
    };
    assert!(ask("GET /vid/file/a.md HTTP/1.1\r\n\r\n").ends_with("# A"));
    for path in [
        "/vid/file/../outside.md",
        "/vid/file/%2e%2e/outside.md",
        "/vid/file/%2e%2e%2foutside.md",
        "/vid/file/link.md",
        "/vid/file/notes.txt",
        "/vid/file//etc/hosts",
        "/vid/file/",
        "/vid/file/a.md%00",
        "/etc/hosts",
        "/",
        "x",
    ] {
        let answer = ask(&format!("GET {path} HTTP/1.1\r\n\r\n"));
        assert!(answer.starts_with("HTTP/1.1 404"), "{path}: {answer}");
        assert!(!answer.contains("Outside") && !answer.contains("private"), "{path}: {answer}");
    }
    assert!(ask("DELETE /vid/file/a.md HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 405"));
    assert!(ask("\r\n\r\n").starts_with("HTTP/1.1 405"));
    assert!(server.0.join("in/a.md").exists());
}

#[test]
fn goes_through_a_door_like_tailscales() {
    let (door, asked) =
        pretend(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\na\r\nvid-hub 1\n\r\n5;x=y\r\na.md\t\r\n8\r\n1\td\tT\ts\n\r\n0\r\n\r\n");
    let through = Hub { at: "100.64.0.7:4780".into(), through: Some(door.at), ..door };
    let items = read_list(&through.list().unwrap()).unwrap();
    let item = Item {
        path: "a.md".into(),
        stamp: "1".into(),
        day: "d".into(),
        title: "T".into(),
        site: "s".into(),
        pictures: vec![],
        ..Item::default()
    };
    assert_eq!(items, [item]);
    assert_eq!(asked.recv().unwrap(), "GET http://100.64.0.7:4780/vid/articles HTTP/1.1\r\n");
}

#[test]
fn bad_servers_are_errors_and_leave_nothing_behind() {
    let kindle = Place::new("bad");
    let item = Item { path: "a.md".into(), ..Item::default() };
    let answers: [&[u8]; 9] = [
        b"",
        b"nonsense",
        b"HTTP/1.1 200 OK\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nshort",
        b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
        b"HTTP/1.1 502 Bad Gateway\r\n\r\n",
        b"HTTP/1.1 302 Found\r\nLocation: http://elsewhere/\r\n\r\n",
    ];
    for answer in answers {
        let (hub, _asked) = pretend(answer);
        assert!(hub.list().is_err(), "{}", String::from_utf8_lossy(answer));
        assert!(hub.fetch(&item, &kindle.0).is_err());
    }
    // A sign-in page of a hotel's network is not a list.
    assert!(pretend(b"HTTP/1.1 200 OK\r\n\r\n<html>Sign in</html>").0.list().is_err());
    assert_eq!(std::fs::read_dir(&kindle.0).unwrap().count(), 0);

    // One that says nothing, and one that is not there.
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut hub = hub(silent.local_addr().unwrap().to_string());
    hub.patience = Duration::from_millis(300);
    let started = Instant::now();
    assert!(hub.list().is_err());
    drop(silent);
    assert!(hub.list().is_err());
    assert!(started.elapsed() < Duration::from_secs(3));
}
