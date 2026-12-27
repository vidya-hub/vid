//! Tailscale, which leads to the reader's server from anywhere. It is a program
//! of its own, started when something is to be fetched and ended soon after.
//!
//! The key is only ever in memory: it is handed over in a file in a folder that
//! is not on a disk, and that file is gone before this returns. What Tailscale
//! remembers instead stays in a folder only the system can read.

use crate::{Error, Hub, Result};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Where things are, and what only the machine knows.
#[derive(Clone)]
pub struct Places {
    /// The folder with `tailscaled` and `tailscale`.
    pub program: PathBuf,
    /// What Tailscale remembers about this Kindle. Not on the drive a computer sees.
    pub state: PathBuf,
    /// For what may be lost at any time. It should be in memory.
    pub run: PathBuf,
    /// The number of its door on this Kindle.
    pub door: u16,
    /// Makes the program end when vid does, however vid ends.
    pub prepare: fn(&mut Command),
    /// How long it stays after it was last needed.
    pub idle: Duration,
}

#[derive(Clone)]
pub struct Tailscale(Arc<Inner>);

struct Inner {
    places: Places,
    now: Mutex<Now>,
    changed: Condvar,
}

struct Now {
    /// The reader wants to use it.
    wanted: bool,
    phase: Phase,
    users: usize,
    /// When it was last needed.
    last: Instant,
}

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Off,
    On,
    Stopping,
}

/// While this is kept, Tailscale stays.
struct Hold<'a>(&'a Inner);

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        let mut now = self.0.lock();
        now.users -= 1;
        now.last = Instant::now();
    }
}

/// Written when signed in, with the Kindle's address.
const SIGNED_IN: &str = "vid-signed-in";
const KEY: &str = "key";

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(|broken| broken.into_inner())
    }
}

impl Tailscale {
    /// None if it is not on this Kindle.
    pub fn new(places: Places) -> Option<Tailscale> {
        let there = ["tailscaled", "tailscale"].iter().all(|name| places.program.join(name).is_file());
        let now = Now { wanted: true, phase: Phase::Off, users: 0, last: Instant::now() };
        there.then(|| Tailscale(Arc::new(Inner { places, now: Mutex::new(now), changed: Condvar::new() })))
    }

    /// This Kindle's address in the reader's network, if it is signed in.
    pub fn signed_in(&self) -> Option<String> {
        fs::read_to_string(self.0.places.state.join(SIGNED_IN)).ok().map(|text| text.trim().to_owned())
    }

    pub fn is_on(&self) -> bool {
        self.0.lock().wanted
    }

    /// Switched off it is never started, and it ends now if it runs. The Kindle
    /// stays in the reader's network and can be switched on again without a key.
    pub fn switch(&self, on: bool) {
        let mut now = self.0.lock();
        now.wanted = on;
        if !on && now.phase == Phase::On {
            now.phase = Phase::Stopping;
            self.0.changed.notify_all();
        }
    }

    /// The server as reached from here: through Tailscale if it is in the
    /// reader's network. True if Tailscale has to be started for it.
    pub fn way(&self, hub: Hub) -> (Hub, bool) {
        let door = format!("localhost:{}", self.0.places.door);
        match &hub.through {
            None if in_network(&hub.at) => (Hub { through: Some(door), ..hub }, true),
            Some(through) if *through == door => (hub, true),
            _ => (hub, false),
        }
    }

    /// Joins the reader's network with a key; the address there if it worked.
    pub fn sign_in(&self, key: &str) -> Result<String> {
        let key = check_key(key)?;
        let _hold = self.start()?;
        let file = self.0.places.run.join(KEY);
        let _ = fs::remove_file(&file);
        let written = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&file);
        let answer = written.and_then(|mut file| file.write_all(key.as_bytes())).map_err(Error::from).and_then(|()| {
            let from = format!("--auth-key=file:{}", file.display());
            // Nothing in the network may call the Kindle, and Amazon's settings
            // for names stay as they are.
            let ask = ["up", &from, "--hostname=vid-kindle", "--accept-dns=false", "--shields-up", "--reset"];
            self.ask(&ask, Duration::from_secs(75))
        });
        let _ = fs::remove_file(&file);
        let (worked, said) = answer?;
        if !worked {
            eprintln!("tailscale up: {}", without_keys(&said));
            return Err(self.why(&said));
        }
        let address = self.running(Duration::from_secs(20))?;
        fs::write(self.0.places.state.join(SIGNED_IN), &address)?;
        Ok(address)
    }

    /// Opens the way to the network. The first time after a pause this takes a
    /// few seconds.
    fn connect(&self) -> Result<Hold<'_>> {
        if self.signed_in().is_none() {
            return Err("Tailscale has no key yet, see Apps".into());
        }
        if !self.is_on() {
            return Err("Tailscale is switched off, see Apps".into());
        }
        let hold = self.start()?;
        self.running(Duration::from_secs(30))?;
        Ok(hold)
    }

    /// Does something while the way to the network is open.
    pub fn with<T>(&self, job: impl FnOnce() -> Result<T>) -> Result<T> {
        let _hold = self.connect()?;
        job()
    }

    /// Forgets the network. True if Tailscale was told as well; otherwise the
    /// Kindle is still in the reader's list of machines.
    pub fn sign_out(&self) -> Result<bool> {
        let told = self.start().and_then(|_hold| {
            let _ = self.running(Duration::from_secs(15));
            self.ask(&["logout"], Duration::from_secs(20))
        });
        self.stop();
        match fs::remove_dir_all(&self.0.places.state) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
            _ => Ok(told.is_ok_and(|(worked, _)| worked)),
        }
    }

    /// Ends it, and returns when it has ended.
    pub fn stop(&self) {
        let mut now = self.0.lock();
        if now.phase == Phase::On {
            now.phase = Phase::Stopping;
            self.0.changed.notify_all();
        }
        let most = Duration::from_secs(3);
        let _ = self.0.changed.wait_timeout_while(now, most, |now| now.phase != Phase::Off);
    }

    /// Starts it if needed. It may not answer yet.
    fn start(&self) -> Result<Hold<'_>> {
        let now = self.0.lock();
        let most = Duration::from_secs(5);
        let wait = self.0.changed.wait_timeout_while(now, most, |now| now.phase == Phase::Stopping);
        let (mut now, _) = wait.unwrap_or_else(|broken| broken.into_inner());
        match now.phase {
            Phase::Stopping => return Err("Tailscale does not end".into()),
            Phase::Off => {
                for folder in [&self.0.places.state, &self.0.places.run] {
                    DirBuilder::new().recursive(true).mode(0o700).create(folder)?;
                }
                let inner = Arc::clone(&self.0);
                std::thread::Builder::new()
                    .name("vid-tailscale".into())
                    .stack_size(256 << 10)
                    .spawn(move || inner.keep())?;
                now.phase = Phase::On;
            }
            Phase::On => {}
        }
        now.users += 1;
        now.last = Instant::now();
        Ok(Hold(&self.0))
    }

    /// Waits until the network can be used, and returns this Kindle's address.
    fn running(&self, most: Duration) -> Result<String> {
        let begun = Instant::now();
        loop {
            let (_, said) = self.ask(&["status", "--json", "--peers=false"], Duration::from_secs(10))?;
            match state(&said) {
                Some("Running") => break,
                Some("NeedsMachineAuth") => {
                    return Err("approve this Kindle on Tailscale\u{2019}s Machines page first".into());
                }
                // It says this for a moment after the start, too.
                Some("NeedsLogin") if begun.elapsed() > Duration::from_secs(8).min(most) => {
                    return Err("the key has ended, a new one is needed".into());
                }
                _ if begun.elapsed() > most => return Err("Tailscale could not be reached. Is Wi-Fi on?".into()),
                _ => std::thread::sleep(Duration::from_millis(300)),
            }
        }
        let (_, said) = self.ask(&["ip", "-4"], Duration::from_secs(10))?;
        let address = said.lines().map(str::trim).find(|line| in_network(line));
        Ok(address.unwrap_or_default().to_owned())
    }

    /// Why signing in failed, in words that help.
    fn why(&self, said: &str) -> Error {
        let low = said.to_lowercase();
        if ["invalid key", "not valid", "expired", "unauthorized", "already used"].iter().any(|word| low.contains(word))
        {
            return "Tailscale did not accept this key. It may be mistyped, used before or expired.".into();
        }
        let now = self.ask(&["status", "--json", "--peers=false"], Duration::from_secs(5));
        if now.is_ok_and(|(_, said)| state(&said) == Some("NeedsMachineAuth")) {
            return "Approve this Kindle on Tailscale\u{2019}s Machines page, then sign in again.".into();
        }
        "Tailscale could not be reached. Is Wi-Fi on?".into()
    }

    /// Asks the running Tailscale. True if it worked, and what it said.
    fn ask(&self, words: &[&str], most: Duration) -> Result<(bool, String)> {
        let places = &self.0.places;
        let answer = places.run.join(format!("answer-{:?}", std::thread::current().id()));
        let file = File::create(&answer)?;
        let mut command = Command::new(places.program.join("tailscale"));
        command.arg(format!("--socket={}", places.run.join("socket").display())).args(words);
        command.env("HOME", &places.run).stdin(Stdio::null()).stdout(file.try_clone()?).stderr(file);
        (places.prepare)(&mut command);
        let begun = Instant::now();
        let mut child = command.spawn()?;
        let worked = loop {
            if let Some(ended) = child.try_wait()? {
                break ended.success();
            }
            if begun.elapsed() > most || self.0.lock().phase != Phase::On {
                end(&mut child);
                break false;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        let mut said = Vec::new();
        File::open(&answer)?.take(256 << 10).read_to_end(&mut said)?;
        let _ = fs::remove_file(&answer);
        if self.0.lock().phase != Phase::On {
            return Err("Tailscale was stopped".into());
        }
        Ok((worked, String::from_utf8_lossy(&said).into_owned()))
    }
}

impl Inner {
    /// Runs Tailscale until it is not needed any more. The program belongs to
    /// this thread, which is why the thread stays.
    fn keep(&self) {
        let places = &self.places;
        let door = format!("localhost:{}", places.door);
        let mut command = Command::new(places.program.join("tailscaled"));
        command
            .args(["--tun=userspace-networking", "--port=0", "--no-logs-no-support"])
            .arg(format!("--state={}", places.state.join("tailscaled.state").display()))
            .arg(format!("--statedir={}", places.state.display()))
            .arg(format!("--socket={}", places.run.join("socket").display()))
            .arg(format!("--socks5-server={door}"))
            .arg(format!("--outbound-http-proxy-listen={door}"))
            .env("HOME", &places.run)
            .env("TS_NO_LOGS_NO_SUPPORT", "true")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        (places.prepare)(&mut command);
        let mut child = command.spawn().map_err(|error| eprintln!("tailscaled: {error}")).ok();
        let mut now = self.lock();
        while let Some(running) = &mut child {
            if let Ok(Some(ended)) = running.try_wait() {
                eprintln!("tailscaled ended by itself: {ended}");
                break;
            }
            if now.phase == Phase::Stopping || now.users == 0 && now.last.elapsed() > places.idle {
                now.phase = Phase::Stopping;
                drop(now);
                end(running);
                now = self.lock();
                break;
            }
            let wait = self.changed.wait_timeout(now, Duration::from_millis(250));
            now = wait.unwrap_or_else(|broken| broken.into_inner()).0;
        }
        now.phase = Phase::Off;
        drop(now);
        self.changed.notify_all();
    }
}

/// What it knows is written before it is needed, so there is nothing to wait for.
fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// A key as it should look, without spaces around it.
pub fn check_key(key: &str) -> Result<&str> {
    let key = key.trim_matches(|letter: char| letter.is_whitespace() || letter == '\u{feff}');
    if key.starts_with("tskey-api-") || key.starts_with("tskey-client-") {
        return Err("This is another kind of key. An auth key is needed.".into());
    }
    if !key.starts_with("tskey-") {
        return Err("A key starts with tskey-auth-.".into());
    }
    if key.len() < 20 {
        return Err("The key is not complete yet.".into());
    }
    if key.len() > 200 || !key.chars().all(|letter| letter.is_ascii_alphanumeric() || letter == '-') {
        return Err("A key has only letters, digits and dashes.".into());
    }
    Ok(key)
}

/// For the log.
fn without_keys(said: &str) -> String {
    let words = said.split_whitespace().map(|word| if word.contains("tskey") { "(key)" } else { word });
    words.collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

/// The state in the answer to `status --json`.
fn state(said: &str) -> Option<&str> {
    let (_, rest) = said.split_once("\"BackendState\"")?;
    rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?.split('"').next()
}

/// Tailscale's own addresses, 100.64.0.0 to 100.127.255.255, and its names.
fn in_network(at: &str) -> bool {
    let host = at.rsplit_once(':').map_or(at, |(host, _)| host);
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(address) => address.octets()[0] == 100 && (64..128).contains(&address.octets()[1]),
        Err(_) => host.ends_with(".ts.net"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_checked_before_they_are_sent() {
        assert_eq!(check_key(" tskey-auth-kAbC123CNTRL-xYz987\r\n").unwrap(), "tskey-auth-kAbC123CNTRL-xYz987");
        let long = format!("tskey-auth-{}", "a".repeat(300));
        for wrong in [
            "",
            "tskey-auth-",
            "hello",
            "tskey-api-kAbC123CNTRL-xYz987",
            "tskey-auth-kAbC 123CNTRL-xYz987",
            "tskey-auth-kAbC123CNTRL-x\nYz987",
            &long,
        ] {
            assert!(check_key(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn answers_are_understood() {
        assert_eq!(state("{\n  \"Version\": \"1\",\n  \"BackendState\": \"Running\",\n"), Some("Running"));
        assert_eq!(state("failed to connect"), None);
        assert_eq!(without_keys("bad key tskey-auth-secret  here"), "bad key (key) here");
        assert!(in_network("100.64.0.7:4780") && in_network("100.127.1.1") && in_network("mac.cats.ts.net:4780"));
        assert!(!in_network("192.168.1.4:4780") && !in_network("100.128.0.1") && !in_network("example.com:80"));
    }
}
