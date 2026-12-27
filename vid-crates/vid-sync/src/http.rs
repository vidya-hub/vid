//! Just enough HTTP for one question and one answer.

use crate::{Error, Hub, Result};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Instant;

pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Asks for one file. A body longer than `most` bytes is an error.
pub fn get(hub: &Hub, path: &str, most: usize) -> Result<Answer> {
    let stream = connect(hub)?;
    // A slow server is waited for, but one that sends a drop at a time is not.
    let until = Instant::now() + hub.patience * 8;
    // A door has to be told where to go; the server itself does not.
    let whole = if hub.through.is_some() { format!("http://{}{path}", hub.at) } else { path.to_owned() };
    let request = format!("GET {whole} HTTP/1.1\r\nHost: {}\r\nUser-Agent: vid\r\nConnection: close\r\n\r\n", hub.at);
    (&stream).write_all(request.as_bytes())?;

    let mut from = BufReader::new(&stream);
    let first = line(&mut from)?;
    let status = first.strip_prefix("HTTP/1.").and_then(|rest| rest.get(2..5)).and_then(|code| code.parse().ok());
    let status: u16 = status.ok_or("the server's answer makes no sense")?;
    let (mut length, mut chunked) = (None, false);
    for count in 0.. {
        let header = line(&mut from)?;
        if header.is_empty() {
            break;
        }
        if count > 100 {
            return Err("the server's answer makes no sense".into());
        }
        let Some((name, value)) = header.split_once(':') else { continue };
        match name.trim().to_ascii_lowercase().as_str() {
            "content-length" => length = Some(value.trim().parse::<usize>()?),
            "transfer-encoding" => chunked = value.trim().eq_ignore_ascii_case("chunked"),
            _ => {}
        }
    }

    let mut body = Vec::new();
    if chunked {
        loop {
            let size = line(&mut from)?;
            let size = usize::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16)?;
            if size == 0 {
                break;
            }
            take(&mut from, Some(size), most, until, &mut body)?;
            line(&mut from)?;
        }
    } else {
        take(&mut from, length, most, until, &mut body)?;
    }
    Ok(Answer { status, body })
}

fn connect(hub: &Hub) -> Result<TcpStream> {
    let at = hub.through.as_ref().unwrap_or(&hub.at);
    let mut last: Error = "it has no address".into();
    for address in at.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, hub.patience) {
            Ok(stream) => {
                stream.set_read_timeout(Some(hub.patience))?;
                stream.set_write_timeout(Some(hub.patience))?;
                return Ok(stream);
            }
            Err(error) => last = error.into(),
        }
    }
    Err(last)
}

/// A line without its end.
fn line(from: &mut impl BufRead) -> Result<String> {
    let mut line = Vec::new();
    from.take(8 << 10).read_until(b'\n', &mut line)?;
    if line.pop() != Some(b'\n') {
        return Err("the server stopped in the middle".into());
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Ok(String::from_utf8_lossy(&line).into_owned())
}

/// Adds `length` bytes to the body, or all there are.
fn take(from: &mut impl Read, length: Option<usize>, most: usize, until: Instant, body: &mut Vec<u8>) -> Result<()> {
    let room = most.saturating_sub(body.len());
    if length.is_some_and(|length| length > room) {
        return Err("it is too large".into());
    }
    let end = body.len() + length.unwrap_or(room + 1);
    let mut piece = [0; 16 << 10];
    while body.len() < end {
        let wanted = piece.len().min(end - body.len());
        match from.read(&mut piece[..wanted]) {
            Ok(0) if length.is_none() => return Ok(()),
            Ok(0) => return Err("the server stopped in the middle".into()),
            Ok(count) => body.extend(&piece[..count]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
        if Instant::now() > until {
            return Err("the server is too slow".into());
        }
    }
    if length.is_none() { Err("it is too large".into()) } else { Ok(()) }
}

/// Writes a path so that it fits in an address.
pub fn percent(path: &str) -> String {
    let mut text = String::with_capacity(path.len());
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => text.push(byte.into()),
            _ => text.push_str(&format!("%{byte:02X}")),
        }
    }
    text
}

/// The opposite. A `%` that means nothing stays as it is.
pub fn unpercent(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut plain = Vec::with_capacity(bytes.len());
    let digit = |at: usize| bytes.get(at).and_then(|&byte| char::from(byte).to_digit(16));
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                plain.push((high * 16 + low) as u8);
                at += 3;
            }
            (byte, ..) => {
                plain.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&plain).into_owned()
}
