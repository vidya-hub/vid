//! vid-hub: shares a folder of saved Markdown and HTML articles with vid.
//!
//! It only reads the folder, and only answers with articles and the pictures
//! beside them. It has no login, so it belongs on a private network such as
//! Tailscale, never on the open internet.

mod folder;

pub use folder::Folder;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use vid_sync::unpercent;

/// More at the same time are turned away.
const MOST_GUESTS: usize = 16;

/// Answers for as long as the program runs.
pub fn serve(listener: &TcpListener, folder: Folder) {
    let folder = Arc::new(folder);
    let guests = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming().flatten() {
        if guests.fetch_add(1, Ordering::Relaxed) >= MOST_GUESTS {
            guests.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let guest = Guest(Arc::clone(&guests));
        let folder = Arc::clone(&folder);
        std::thread::spawn(move || {
            let _guest = guest;
            if let Err(error) = answer(&stream, &folder) {
                eprintln!("vid-hub: {error}");
            }
        });
    }
}

/// Leaves even if answering fails badly.
struct Guest(Arc<AtomicUsize>);

impl Drop for Guest {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

fn answer(mut stream: &TcpStream, folder: &Folder) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(60)))?;
    let mut from = BufReader::new(stream).take(16 << 10);
    let mut first = String::new();
    from.read_line(&mut first)?;
    let mut header = String::new();
    while from.read_line(&mut header)? > 2 {
        header.clear();
    }
    let mut words = first.split_whitespace();
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let (status, body) = match (method, path.strip_prefix("/vid/")) {
        ("GET", Some("articles")) => ("200 OK", folder.list().into_bytes()),
        ("GET", Some(path)) => match path.strip_prefix("file/").and_then(|path| folder.file(&unpercent(path))) {
            Some(body) => ("200 OK", body),
            None => ("404 Not Found", b"not here\n".to_vec()),
        },
        ("GET", None) => ("404 Not Found", b"This is vid-hub. It is read by vid on the Kindle.\n".to_vec()),
        _ => ("405 Method Not Allowed", b"vid-hub can only be read\n".to_vec()),
    };
    // The browser must not run anything that was saved with a page.
    let kind = "Content-Type: text/plain; charset=utf-8\r\nX-Content-Type-Options: nosniff";
    let head = format!("HTTP/1.1 {status}\r\n{kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(&body)?;
    stream.flush()
}
