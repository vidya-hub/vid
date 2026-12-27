//! New versions of vid. Each comes with a small text that says what it is, signed
//! with a key that only its maker has. vid runs with all rights on the Kindle, so
//! nothing is unpacked or started that this text does not vouch for.
//!
//! The signature is checked by the machine's own `openssl`, just as its `curl`
//! fetches the files.

use crate::web::STOPPED;
use crate::{Result, Web};
use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The first line. An older vid leaves a text alone that starts in another way.
const START: &str = "vid update 1";
/// The names of the two files of a version.
const TEXT: &str = "vid-update.txt";
const PACKED: &str = "vid-kindle.gz";
/// Larger is no program of vid's.
const MOST: u64 = 100 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    /// Reads "1.0.1" or "1.1", and nothing else.
    pub fn read(text: &str) -> Option<Version> {
        let mut numbers = [0; 3];
        let parts: Vec<&str> = text.split('.').collect();
        if !(2..=3).contains(&parts.len()) {
            return None;
        }
        for (number, part) in numbers.iter_mut().zip(parts) {
            let plain = part.bytes().all(|byte| byte.is_ascii_digit()) && (part == "0" || !part.starts_with('0'));
            *number = part.parse().ok().filter(|_| plain)?;
        }
        Some(Version(numbers[0], numbers[1], numbers[2]))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "{}.{}", self.0, self.1)?;
        if self.2 > 0 { write!(out, ".{}", self.2) } else { Ok(()) }
    }
}

/// How long a file is, and its SHA-256.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Proof {
    size: u64,
    sum: String,
}

/// What the text of a version says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    /// What is new, one thing in each.
    pub news: Vec<String>,
    program: Proof,
    packed: Proof,
}

impl Update {
    fn read(text: &str) -> Option<Update> {
        let mut lines = text.lines();
        if lines.next()? != START {
            return None;
        }
        let (mut version, mut program, mut packed, mut news) = (None, None, None, Vec::new());
        for line in lines {
            let (what, rest) = line.split_once(' ')?;
            match what {
                "version" => version = Some(Version::read(rest)?),
                "program" => program = Some(proof(rest)?),
                "packed" => packed = Some(proof(rest)?),
                "new" => news.push(rest.to_owned()),
                // From a later vid, for those that know it.
                _ => {}
            }
        }
        Some(Update { version: version?, news, program: program?, packed: packed? })
    }

    /// Bytes to fetch.
    pub fn size(&self) -> u64 {
        self.packed.size
    }
}

fn proof(text: &str) -> Option<Proof> {
    let (size, sum) = text.split_once(' ')?;
    let size = size.parse().ok().filter(|size| (1..=MOST).contains(size))?;
    let right = sum.len() == 64 && sum.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    right.then(|| Proof { size, sum: sum.to_owned() })
}

/// Where everything is.
pub struct Source {
    pub web: Web,
    /// The page with all versions, without a slash at the end.
    pub address: String,
    /// The maker's public key, as `openssl` writes it.
    pub key: &'static str,
    /// vid's own program, and a folder for the files on the way.
    pub program: PathBuf,
    pub folder: PathBuf,
    pub openssl: PathBuf,
    pub gunzip: PathBuf,
    pub prepare: fn(&mut Command),
}

#[derive(Clone)]
pub struct Updater(Arc<Inner>);

struct Inner {
    source: Source,
    /// Goes up with every stop.
    stops: AtomicU64,
}

/// One piece of work, which ends with the next stop, even if it has not begun by then.
pub struct Job {
    inner: Arc<Inner>,
    stops: u64,
    web_stops: u64,
}

impl Updater {
    /// None if this machine lacks what it takes.
    pub fn new(source: Source) -> Option<Updater> {
        let there = source.openssl.is_file() && source.gunzip.is_file() && source.program.is_file();
        there.then(|| Updater(Arc::new(Inner { source, stops: AtomicU64::new(0) })))
    }

    /// For a thread that is about to start.
    pub fn job(&self) -> Job {
        let (stops, web_stops) = (self.0.stops.load(Ordering::SeqCst), self.0.source.web.stops());
        Job { inner: self.0.clone(), stops, web_stops }
    }

    /// Ends whatever is on its way soon. It can be tried again later.
    pub fn stop(&self) {
        self.0.stops.fetch_add(1, Ordering::SeqCst);
        self.0.source.web.stop();
    }

    /// The version that was installed last. If vid is an older one, the start script
    /// has gone back, because it did not run well.
    pub fn last(&self) -> Option<Update> {
        let text = fs::read_to_string(self.0.source.folder.join(TEXT)).ok()?;
        Update::read(&text)
    }
}

impl Job {
    /// The newest version there is, once its signature was found to be right.
    pub fn newest(&self) -> Result<Update> {
        let source = &self.inner.source;
        let address = format!("{}/latest/download/{TEXT}", source.address);
        self.vouched(&source.web.list_since(&address, self.web_stops)?)
    }

    fn stopped(&self) -> bool {
        self.inner.stops.load(Ordering::SeqCst) != self.stops
    }

    /// Runs one of the machine's programs until it ends or everything is stopped.
    fn run(&self, command: &mut Command) -> Result<(bool, String)> {
        (self.inner.source.prepare)(command);
        let mut child = command.stderr(Stdio::null()).spawn()?;
        let ended = loop {
            if self.stopped() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(STOPPED.into());
            }
            if let Some(ended) = child.try_wait()? {
                break ended;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // Short enough to have waited in the pipe.
        let mut said = String::new();
        if let Some(mut out) = child.stdout.take() {
            out.read_to_string(&mut said)?;
        }
        Ok((ended.success(), said))
    }

    /// What a text says, if the maker of vid has signed it.
    fn vouched(&self, text: &str) -> Result<Update> {
        const ODD: &str = "The update could not prove who made it, so it was left alone.";
        let source = &self.inner.source;
        let Some((said, signature)) = text.rsplit_once("signature ") else { return Err(ODD.into()) };
        let signature = bytes(signature.trim()).ok_or(ODD)?;
        fs::create_dir_all(&source.folder)?;
        let file = |name: &str| source.folder.join(name);
        let files = [file("vid-said.txt"), file("vid-signature"), file("vid-key.pem")];
        fs::write(&files[0], said)?;
        fs::write(&files[1], signature)?;
        fs::write(&files[2], source.key)?;
        let mut openssl = Command::new(&source.openssl);
        openssl.args(["dgst", "-sha256", "-verify"]).arg(&files[2]).arg("-signature").arg(&files[1]).arg(&files[0]);
        let answer = self.run(openssl.stdin(Stdio::null()).stdout(Stdio::piped()));
        for file in &files {
            let _ = fs::remove_file(file);
        }
        let (well, answer) = answer?;
        if !well || answer.trim() != "Verified OK" {
            eprintln!("update: the signature is wrong");
            return Err(ODD.into());
        }
        Update::read(said).ok_or_else(|| "This update is for a later vid.".into())
    }

    fn proves(&self, file: &Path, proof: &Proof) -> Result<bool> {
        if !fs::metadata(file).is_ok_and(|about| about.len() == proof.size) {
            return Ok(false);
        }
        let mut openssl = Command::new(&self.inner.source.openssl);
        openssl.args(["dgst", "-sha256"]).arg(file);
        let (well, answer) = self.run(openssl.stdin(Stdio::null()).stdout(Stdio::piped()))?;
        Ok(well && answer.trim().rsplit(' ').next() == Some(&proof.sum))
    }

    /// Fetches a version and puts it in the place of the present one, which is kept
    /// beside it. The program that runs is not touched.
    pub fn install(&self, update: &Update) -> Result<()> {
        let source = &self.inner.source;
        let new = beside(&source.program, ".new");
        // It may have been fetched before, and stopped after that.
        if !self.proves(&new, &update.program)? {
            let packed = source.folder.join(PACKED);
            let done = self.fetch(update, &packed, &new);
            let _ = fs::remove_file(&packed);
            if done.is_err() {
                let _ = fs::remove_file(&new);
            }
            done?;
        }
        // One of the two is whole at every moment, should the battery be empty in between.
        let (before, copy) = (beside(&source.program, ".before"), beside(&source.program, ".before.new"));
        let kept = self.copy(&source.program, &copy);
        if kept.is_err() {
            let _ = fs::remove_file(&copy);
        }
        kept?;
        fs::rename(&copy, &before)?;
        fs::rename(&new, &source.program)?;
        if let Err(error) = fs::write(source.folder.join(TEXT), written(update)) {
            eprintln!("update: what was installed could not be written down: {error}");
        }
        if let Some(folder) = source.program.parent() {
            let _ = File::open(folder).and_then(|folder| folder.sync_all());
        }
        eprintln!("update: {} is in its place", update.version);
        Ok(())
    }

    fn fetch(&self, update: &Update, packed: &Path, new: &Path) -> Result<()> {
        const BROKEN: &str = "The update did not arrive whole. Try again in a while.";
        let source = &self.inner.source;
        fs::create_dir_all(&source.folder)?;
        let version = update.version;
        let address = format!("{}/download/v{}.{}.{}/{PACKED}", source.address, version.0, version.1, version.2);
        source.web.file_since(&address, packed, update.packed.size, self.web_stops)?;
        // Before it is unpacked, too: nobody knows how large it would become.
        if !self.proves(packed, &update.packed)? {
            return Err(BROKEN.into());
        }
        let mut gunzip = Command::new(&source.gunzip);
        gunzip.arg("-c").stdin(File::open(packed)?).stdout(File::create(new)?);
        let (well, _) = self.run(&mut gunzip)?;
        File::open(new)?.sync_all()?;
        if !well || !self.proves(new, &update.program)? {
            return Err(BROKEN.into());
        }
        // The Kindle's drive knows no rights, and lets everything be started.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(new, fs::Permissions::from_mode(0o755));
        }
        Ok(())
    }

    fn copy(&self, from: &Path, to: &Path) -> Result<()> {
        let (mut from, mut to) = (File::open(from)?, File::create(to)?);
        let mut piece = vec![0; 256 << 10];
        loop {
            if self.stopped() {
                return Err(STOPPED.into());
            }
            let long = from.read(&mut piece)?;
            if long == 0 {
                break;
            }
            to.write_all(&piece[..long])?;
        }
        #[cfg(unix)]
        to.set_permissions(from.metadata()?.permissions())?;
        Ok(to.sync_all()?)
    }
}

/// The text again, without its signature, to know later what was installed.
fn written(update: &Update) -> String {
    let Update { version, news, program, packed } = update;
    let mut text = format!("{START}\nversion {version}\n");
    text += &format!("program {} {}\npacked {} {}\n", program.size, program.sum, packed.size, packed.sum);
    news.iter().for_each(|new| text += &format!("new {new}\n"));
    text
}

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if digits.is_empty() || !digits.len().is_multiple_of(2) || digits.len() > 4096 {
        return None;
    }
    let digit = |byte: u8| (byte as char).to_digit(16);
    digits.chunks(2).map(|pair| Some((digit(pair[0])? * 16 + digit(pair[1])?) as u8)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::AtomicU32;
    use std::time::Instant;

    /// Takes what is asked for from a folder beside it, by the end of the address.
    const CURL: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in --output) out=$2 ;; --url) url=$2 ;; esac; shift; done
echo "${url##*releases/}" >> "${0%/*}/asked"
file=${0%/*}/site/${url##*/}
[ -e "${0%/*}/slow" ] && exec sleep 30
[ -e "$file" ] || { printf 404; exit 0; }
cp "$file" "$out" && printf 200
"#;

    struct Site {
        folder: PathBuf,
        updater: Updater,
    }

    fn run(program: &str, args: &[&str]) -> Vec<u8> {
        let out = Command::new(program).args(args).output().unwrap();
        assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    }

    impl Site {
        fn new() -> Site {
            static COUNT: AtomicU32 = AtomicU32::new(0);
            let name = format!("vid-update-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(folder.join("site")).unwrap();
            let path = |name: &str| folder.join(name).to_str().unwrap().to_owned();
            for key in ["key", "other"] {
                run("/usr/bin/openssl", &["genrsa", "-out", &path(key), "2048"]);
            }
            let public = run("/usr/bin/openssl", &["rsa", "-in", &path("key"), "-pubout"]);
            fs::write(folder.join("curl"), CURL).unwrap();
            fs::set_permissions(folder.join("curl"), fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(folder.join("vid-kindle"), "the first vid").unwrap();
            let updater = Updater::new(Source {
                web: Web::new(folder.join("curl"), None, |_| {}).unwrap(),
                address: "https://a/releases".into(),
                key: String::from_utf8(public).unwrap().leak(),
                program: folder.join("vid-kindle"),
                folder: folder.join("work"),
                openssl: "/usr/bin/openssl".into(),
                gunzip: "/usr/bin/gunzip".into(),
                prepare: |_| {},
            });
            Site { updater: updater.unwrap(), folder }
        }

        /// Puts a version on the site, with the maker's own tool.
        fn publish(&self, version: &str, program: &[u8], key: &str) {
            let path = |name: &str| self.folder.join(name).to_str().unwrap().to_owned();
            fs::write(path("program"), program).unwrap();
            let tool = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vid-tools/vid-sign.sh");
            let news = ["A signature on it", "पुस्तकें"];
            run("/bin/sh", &[tool, &path("program"), version, &path(key), &path("site"), news[0], news[1]]);
        }

        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.folder.join(name)).unwrap_or_default()
        }

        /// The first program is still there, and nothing else.
        fn is_untouched(&self) -> bool {
            let names = ["vid-kindle.new", "vid-kindle.before", "vid-kindle.before.new", "work/vid-kindle.gz"];
            self.read("vid-kindle") == "the first vid" && names.iter().all(|name| !self.folder.join(name).exists())
        }
    }

    impl Drop for Site {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.folder);
        }
    }

    #[test]
    fn versions_are_read_and_compared() {
        for (text, version) in [("1.0", Version(1, 0, 0)), ("1.0.0", Version(1, 0, 0)), ("2.10.3", Version(2, 10, 3))] {
            assert_eq!(Version::read(text), Some(version));
        }
        for text in ["", "1", "1.", ".1", "1.0.0.0", "v1.0", "1.01", "1.-1", "1.+1", "1. 0", "1.0-a", "1.99999999999"] {
            assert_eq!(Version::read(text), None, "{text}");
        }
        assert!(Version(1, 10, 0) > Version(1, 9, 9) && Version(2, 0, 0) > Version(1, 10, 0));
        assert_eq!([Version(1, 0, 0), Version(1, 2, 3)].map(|version| version.to_string()), ["1.0", "1.2.3"]);
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old_one() {
        let site = Site::new();
        assert_eq!(site.updater.job().newest().unwrap_err().to_string(), crate::GONE);
        site.publish("1.2", b"the second vid", "key");
        let update = site.updater.job().newest().unwrap();
        assert_eq!((update.version, update.news.len()), (Version(1, 2, 0), 2));
        assert!(site.is_untouched() && site.updater.last().is_none());
        site.updater.job().install(&update).unwrap();
        assert_eq!([site.read("vid-kindle"), site.read("vid-kindle.before")], ["the second vid", "the first vid"]);
        assert_eq!(site.updater.last(), Some(update));
        assert!(site.read("asked").ends_with("latest/download/vid-update.txt\ndownload/v1.2.0/vid-kindle.gz\n"));
        let left: Vec<_> =
            fs::read_dir(site.folder.join("work")).unwrap().flatten().map(|file| file.file_name()).collect();
        assert_eq!(left, ["vid-update.txt"]);
        assert!(!site.folder.join("vid-kindle.new").exists());
        let rights = fs::metadata(site.folder.join("vid-kindle")).unwrap().permissions().mode();
        assert_eq!(rights & 0o777, 0o755);
    }

    #[test]
    fn nothing_is_taken_from_anybody_else() {
        let site = Site::new();
        let file = site.folder.join("site/vid-update.txt");
        let refused = |text: &str| {
            fs::write(&file, text).unwrap();
            let why = site.updater.job().newest().unwrap_err().to_string();
            assert!(why.contains("could not prove"), "{why}: {text}");
        };
        site.publish("1.2", b"a false vid", "other");
        refused(&site.read("site/vid-update.txt"));
        site.publish("1.2", b"the second vid", "key");
        let text = site.read("site/vid-update.txt");
        let (said, signature) = text.rsplit_once("signature ").unwrap();
        for changed in [
            text.replace("version 1.2", "version 1.3"),
            text.replace("signature on", "signature  on"),
            format!("{said}new more\nsignature {signature}"),
            format!("{said}signature "),
            format!("{said}signature 00"),
            format!("{said}signature zz"),
            said.to_owned(),
            String::new(),
            "<html>".to_owned(),
        ] {
            refused(&changed);
        }
        assert!(site.is_untouched());
        // Signed, but for a vid that does not exist yet.
        fs::write(&file, &text).unwrap();
        assert!(site.updater.job().newest().is_ok());
    }

    #[test]
    fn a_file_that_is_not_the_signed_one_is_thrown_away() {
        let site = Site::new();
        site.publish("1.2", b"the second vid", "key");
        let update = site.updater.job().newest().unwrap();
        let packed = site.folder.join("site/vid-kindle.gz");
        let right = fs::read(&packed).unwrap();
        let mut other = right.clone();
        *other.last_mut().unwrap() ^= 1;
        for wrong in [&right[..right.len() - 1], &other, b"", b"<html>"] {
            fs::write(&packed, wrong).unwrap();
            assert!(site.updater.job().install(&update).is_err());
            assert!(site.is_untouched() && site.updater.last().is_none());
        }
        fs::remove_file(&packed).unwrap();
        assert!(site.updater.job().install(&update).is_err() && site.is_untouched());
        // A whole one that was fetched before is taken, but not a damaged one.
        fs::write(site.folder.join("vid-kindle.new"), "the zecond vid").unwrap();
        assert!(site.updater.job().install(&update).is_err() && site.is_untouched());
        fs::write(site.folder.join("vid-kindle.new"), "the second vid").unwrap();
        site.updater.job().install(&update).unwrap();
        assert_eq!(site.read("vid-kindle"), "the second vid");
    }

    #[test]
    fn it_can_be_stopped_at_any_time() {
        let site = Site::new();
        // Long enough for every step to be hit.
        let program: Vec<u8> = (0..12_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        site.publish("1.2", &program, "key");
        let update = site.updater.job().newest().unwrap();
        let mut stopped = 0;
        for wait in [0, 5, 20, 40, 60, 80, 120, 160, 200, 250, 300] {
            let (job, wanted) = (site.updater.job(), update.clone());
            let thread = std::thread::spawn(move || job.install(&wanted).map_err(|error| error.to_string()));
            std::thread::sleep(Duration::from_millis(wait));
            let begun = Instant::now();
            site.updater.stop();
            let done = thread.join().unwrap();
            assert!(begun.elapsed() < Duration::from_secs(2));
            // Whatever there is under vid's name can be started.
            let there = fs::read(site.folder.join("vid-kindle")).unwrap();
            assert!(there == b"the first vid" || there == program);
            stopped += u32::from(done.is_err());
            assert!(!site.folder.join("vid-kindle.before.new").exists());
            fs::write(site.folder.join("vid-kindle"), "the first vid").unwrap();
        }
        assert!(stopped > 0);
        fs::write(site.folder.join("slow"), "").unwrap();
        let job = site.updater.job();
        let thread = std::thread::spawn(move || job.newest().unwrap_err().to_string());
        std::thread::sleep(Duration::from_millis(200));
        site.updater.stop();
        assert_eq!(thread.join().unwrap(), STOPPED);
        fs::remove_file(site.folder.join("slow")).unwrap();
        // Stopped before it has even begun.
        let (asked, late) = (site.read("asked"), site.updater.job());
        site.updater.stop();
        for why in [late.newest().unwrap_err(), late.install(&update).unwrap_err()] {
            assert_eq!(why.to_string(), STOPPED);
        }
        assert_eq!(site.read("asked"), asked);
        site.updater.job().install(&update).unwrap();
        assert_eq!(fs::read(site.folder.join("vid-kindle")).unwrap(), program);
    }
}
