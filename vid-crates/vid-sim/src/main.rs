//! Runs vid in a browser window on this computer, at the Kindle's pace.
//!
//! `vid-sim <books folder> <data folder> [port]`, then open http://localhost:4710
//! It only answers this computer.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::screens::Light;
use vid_hal::touch::Touch;

/// The latest picture and its number.
struct Screen {
    now: Mutex<(u64, Arc<Vec<u8>>)>,
    changed: Condvar,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (Some(books), Some(data)) = (args.next(), args.next()) else {
        return Err("usage: vid-sim <books folder> <data folder> [port]".into());
    };
    let port: u16 = args.next().map_or(Ok(4710), |port| port.parse())?;
    let data = std::path::PathBuf::from(data);
    let setup = Setup {
        books: books.into(),
        articles: data.join("vid-articles"),
        drive: data.join("drive"),
        web: vid_sync::Web::new("/usr/bin/curl".into(), None, |_| {}),
        hub: data.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        cache: data.join("cache"),
        own: vec![data.clone()],
        disk: |_| Some((2_600_000_000, 3_250_000_000)),
        sleep: data.join("vid-sleep"),
        starter: None,
        updater: None,
        receive: Some(vid::receive::Door { name: "vid Kindle", port: 53318, open: |_| Ok(()) }),
        data,
        battery: 82,
        light: Some(Light { level: 6, most: 24 }),
        charging: false,
        background: || {},
        clock: None,
        awaited: || {},
        commands: false,
    };
    let mut app = App::new(setup, Instant::now())?;

    let screen = Arc::new(Screen { now: Mutex::new((1, picture(&app))), changed: Condvar::new() });
    let (send, touches) = channel();
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("vid is at http://localhost:{port}");
    let theirs = Arc::clone(&screen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (screen, send) = (Arc::clone(&theirs), send.clone());
            std::thread::spawn(move || answer(stream, &screen, &send));
        }
    });

    let show = |app: &App| {
        let mut now = screen.now.lock().expect("no thread panics while holding this");
        *now = (now.0 + 1, picture(app));
        screen.changed.notify_all();
    };
    loop {
        let changed = match touches.recv_timeout(Duration::from_millis(50)) {
            Ok(touch) => app.touch(touch, Instant::now()),
            Err(RecvTimeoutError::Timeout) => false,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        if changed {
            show(&app);
        }
        if app.tick(Instant::now()) {
            show(&app);
        }
    }
}

fn picture(app: &App) -> Arc<Vec<u8>> {
    Arc::new(app.picture().seen())
}

fn answer(stream: TcpStream, screen: &Screen, send: &Sender<Touch>) {
    // A closed window is no reason to complain.
    let _ = try_answer(stream, screen, send);
}

fn try_answer(mut stream: TcpStream, screen: &Screen, send: &Sender<Touch>) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?.take(16 << 10));
    let mut request = String::new();
    lines.read_line(&mut request)?;
    let mut ours = false;
    loop {
        let mut header = String::new();
        if lines.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        // Other websites must not be able to reach this through the browser.
        if let Some(host) = header.to_lowercase().strip_prefix("host:") {
            let host = host.trim().split(':').next().unwrap_or_default();
            ours = ["localhost", "127.0.0.1"].contains(&host);
        }
    }
    let mut words = request.split_whitespace();
    let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let mut parts = path.trim_start_matches('/').split('/');
    let mut number = || parts.next().and_then(|part| part.parse::<u64>().ok());
    if !ours {
        return reply(&mut stream, "403 Forbidden", "text/plain", &[], b"");
    }
    if method == "GET" && path == "/" {
        return reply(&mut stream, "200 OK", "text/html; charset=utf-8", &[], include_bytes!("vid-sim.html"));
    }
    if method == "GET"
        && let Some(seen) = number()
    {
        // Answers as soon as there is a newer picture than the one seen.
        let now = screen.now.lock().expect("no thread panics while holding this");
        let wait = Duration::from_secs(20);
        let (now, _) = screen.changed.wait_timeout_while(now, wait, |now| now.0 == seen).expect("as above");
        let (count, pixels) = (now.0, Arc::clone(&now.1));
        drop(now);
        return reply(&mut stream, "200 OK", "application/octet-stream", &[("X-Picture", count)], &pixels);
    }
    let mut parts = path.trim_start_matches('/').split('/');
    let kind = parts.next().unwrap_or_default();
    let mut number = || parts.next().and_then(|part| part.parse::<i32>().ok());
    if let ("POST", Some(x), Some(y)) = (method, number(), number()) {
        let touch = match kind {
            "down" => Some(Touch::Down { x, y }),
            "move" => Some(Touch::Move { x, y }),
            "up" => Some(Touch::Up { x, y }),
            // The distance between the fingers comes third.
            "pinch" => number().map(|apart| Touch::Pinch { apart, x, y }),
            "pinched" => Some(Touch::PinchEnd),
            _ => None,
        };
        if let Some(touch) = touch {
            let _ = send.send(touch);
            return reply(&mut stream, "204 No Content", "text/plain", &[], b"");
        }
    }
    reply(&mut stream, "404 Not Found", "text/plain", &[], b"")
}

fn reply(out: &mut TcpStream, status: &str, kind: &str, extra: &[(&str, u64)], body: &[u8]) -> std::io::Result<()> {
    let extra: String = extra.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
    let length = body.len();
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n{extra}Cache-Control: no-store\r\nConnection: close\r\n\r\n"
    )?;
    out.write_all(body)
}
