//! The Kindle's Wi-Fi, through the small programs of Amazon's system. They
//! answer in blocks of `key = "text"` and `key = (number)`.
//!
//! A password only ever goes into a program's input: never into its arguments,
//! where other programs could see it, and never into a log.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
type Block = BTreeMap<String, String>;

const WIFID: &str = "com.lab126.wifid";
const CMD: &str = "com.lab126.cmd";
/// Longest wait for one program.
const ANSWER: Duration = Duration::from_secs(8);
// The other waits are counted in pauses, of which there are four in a second.
/// For a search, and until a network has let us in.
const SEARCH: u32 = 80;
const JOIN: u32 = 160;
/// A network that has done nothing for this long will not let us in.
const QUIET: u32 = 32;
/// For a known network after switching on.
const COME_BACK: u32 = 48;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub on: bool,
    /// On its way into a network.
    pub joining: bool,
    /// The network this Kindle is in.
    pub network: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    /// From 1 to 4.
    pub strength: u32,
    pub secured: bool,
    /// Needs a user's name as well, as in offices.
    pub office: bool,
    /// The Kindle knows its password.
    pub known: bool,
    /// Its number among the known ones.
    pub number: Option<String>,
}

/// Where Amazon's programs are.
#[derive(Clone, Debug)]
pub struct Radio {
    programs: PathBuf,
    /// Between two questions while waiting.
    pause: Duration,
}

impl Radio {
    /// None if this machine has no such programs.
    pub fn find(programs: PathBuf, pause: Duration) -> Option<Radio> {
        let all = ["lipc-get-prop", "lipc-set-prop", "lipc-hash-prop"].map(|name| programs.join(name));
        all.iter().all(|program| program.is_file()).then_some(Radio { programs, pause })
    }

    pub fn state(&self) -> Result<State> {
        let off = |service, name| self.get(&["-i", service, name]).map(|value| value == "0");
        let (flight, off) = (off(CMD, "wirelessEnable"), off(WIFID, "enable"));
        if flight.is_err() && off.is_err() {
            return Err("The Kindle\u{2019}s Wi-Fi does not answer.".into());
        }
        if flight == Ok(true) || off == Ok(true) {
            return Ok(State::default());
        }
        let now = self.get(&[WIFID, "cmState"]).unwrap_or_default();
        let network = if now == "CONNECTED" { self.current() } else { None };
        Ok(State { on: true, joining: now == "PENDING", network })
    }

    fn current(&self) -> Option<String> {
        let mut blocks = self.read("currentEssid").ok()?;
        blocks.first_mut()?.remove("essid").filter(|name| !name.is_empty())
    }

    /// Switches Wi-Fi on or off. Going on, it waits a little for a network that
    /// is known.
    pub fn switch(&self, on: bool) -> Result<()> {
        let mut steps = [(CMD, "wirelessEnable"), (WIFID, "enable")];
        if !on {
            steps.reverse();
        }
        let value = if on { "1" } else { "0" };
        let done = steps.map(|(service, name)| self.set(&["-i", service, name, value]));
        if done.iter().all(Result::is_err) {
            return Err("The Kindle did not switch its Wi-Fi.".into());
        }
        let since = Instant::now();
        while on && since.elapsed() < self.pause * COME_BACK && self.state()?.network.is_none() {
            std::thread::sleep(self.pause);
        }
        Ok(())
    }

    /// The networks in reach: the ones that are known first, then the strongest.
    pub fn search(&self) -> Result<Vec<Network>> {
        self.set(&["-s", WIFID, "scan", ""])?;
        let since = Instant::now();
        loop {
            // It takes a moment until the search has begun.
            std::thread::sleep(self.pause);
            if self.get(&[WIFID, "scanState"])? == "idle" {
                break;
            }
            if since.elapsed() > self.pause * SEARCH {
                return Err("The search for networks took too long.".into());
            }
        }
        let blocks = self.read("scanList")?;
        let found = networks(&blocks);
        eprintln!("Wi-Fi: {} networks in {} blocks", found.len(), blocks.len());
        Ok(found)
    }

    /// Joins a network. Without a password it has to be open, or known.
    pub fn join(&self, network: &Network, password: Option<&str>) -> Result<()> {
        let name = &network.name;
        if name.starts_with('-') {
            return Err("vid cannot join a network whose name starts with a dash.".into());
        }
        let new = password.is_some() || !network.known;
        if new {
            let profile = profile(name, password)?;
            if network.known {
                // Its old password would stay.
                self.forget(network);
            }
            self.run("lipc-hash-prop", &[WIFID, "createProfile"], &profile)
                .map_err(|_| "The Kindle did not accept this network.".to_owned())?;
        }
        // It may only come back once it is connected, so what counts is the state.
        let asked = self.set(&["-s", WIFID, "cmConnect", name]);
        let _ = asked.or_else(|_| self.set(&["-s", CMD, "ensureConnection", &format!("wifi:{name}")]));
        if self.wait_for(name) {
            return Ok(());
        }
        if new {
            // Otherwise the Kindle would go on trying a wrong password.
            self.forget(network);
        }
        Err(match (password, network.known) {
            (Some(_), _) => format!("\u{201c}{name}\u{201d} did not let the Kindle in. Is the password right?"),
            (None, true) => format!("\u{201c}{name}\u{201d} did not let the Kindle in. Its password may have changed."),
            (None, false) => format!("\u{201c}{name}\u{201d} did not let the Kindle in."),
        })
    }

    fn wait_for(&self, name: &str) -> bool {
        let (since, mut busy) = (Instant::now(), Instant::now());
        while since.elapsed() < self.pause * JOIN && busy.elapsed() < self.pause * QUIET {
            std::thread::sleep(self.pause);
            match self.state() {
                Ok(state) if state.network.as_deref() == Some(name) => return true,
                Ok(state) if state.joining => busy = Instant::now(),
                _ => {}
            }
        }
        false
    }

    /// Removes a network and its password from the Kindle.
    pub fn forget(&self, network: &Network) {
        if !network.name.starts_with('-') {
            let _ = self.set(&["-s", WIFID, "deleteProfile", &network.name]);
        }
        // Some versions want its number.
        let still = self.read("scanList").map(|blocks| networks(&blocks)).unwrap_or_default();
        let still = still.iter().find(|other| other.name == network.name && other.known);
        if let Some(number) = still.and_then(|other| other.number.as_deref()) {
            let _ = self.set(&["-i", WIFID, "deleteProfile", number]);
        }
    }

    fn get(&self, words: &[&str]) -> Result<String> {
        self.run("lipc-get-prop", words, "").map(|text| text.trim().to_owned())
    }

    fn set(&self, words: &[&str]) -> Result<()> {
        self.run("lipc-set-prop", words, "").map(drop)
    }

    fn read(&self, name: &str) -> Result<Vec<Block>> {
        // Without anything to read it crashes.
        Ok(blocks(&self.run("lipc-hash-prop", &[WIFID, name], "{}\n")?))
    }

    /// Runs one of the programs, but not forever. Mistakes are named without
    /// what was asked, for it may hold names and passwords.
    fn run(&self, program: &str, words: &[&str], input: &str) -> Result<String> {
        // For the log: which property, but never its value.
        let property = words.iter().skip_while(|word| !word.starts_with("com.")).nth(1).copied().unwrap_or_default();
        let failed = || {
            eprintln!("Wi-Fi: {program} {property} failed");
            format!("{program} failed")
        };
        let mut child = Command::new(self.programs.join(program))
            .args(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| failed())?;
        if let Some(mut to) = child.stdin.take() {
            // It may not be interested.
            let _ = to.write_all(input.as_bytes());
        }
        let mut from = child.stdout.take().ok_or_else(failed)?;
        let read = std::thread::Builder::new().stack_size(64 << 10).spawn(move || {
            let mut answer = Vec::new();
            from.by_ref().take(1 << 20).read_to_end(&mut answer).map(|_| answer)
        });
        let since = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) if since.elapsed() < ANSWER => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failed());
                }
            }
        };
        let answer = read.map_err(|_| failed())?.join().map_err(|_| failed())?.map_err(|_| failed())?;
        if status { Ok(String::from_utf8_lossy(&answer).into_owned()) } else { Err(failed()) }
    }
}

/// What a new network is described with. The Kindle's programs have no way to
/// write a quotation mark.
fn profile(name: &str, password: Option<&str>) -> Result<String> {
    let odd = |text: &str| text.chars().any(|letter| matches!(letter, '"' | '\\') || letter.is_control());
    if odd(name) {
        return Err(
            "vid cannot write the name of this network. Join it once on the Kindle\u{2019}s own screens.".into()
        );
    }
    let Some(password) = password else {
        return Ok(format!("{{ essid = \"{name}\", secured = \"no\", store_nw_user_pref = (0) }}\n"));
    };
    if !(8..=63).contains(&password.len()) {
        return Err("A Wi-Fi password has 8 to 63 letters.".into());
    }
    if odd(password) || !password.is_ascii() {
        return Err("vid cannot write this password. Join the network once on the Kindle\u{2019}s own screens.".into());
    }
    Ok(format!("{{ essid = \"{name}\", secured = \"yes\", psk = \"{password}\", store_nw_user_pref = (0) }}\n"))
}

/// Reads `Hash Index: 0`, `key = "text"`, `key = (1)`, on lines of their own or
/// in braces.
fn blocks(text: &str) -> Vec<Block> {
    let mut all = Vec::new();
    let mut block = Block::new();
    let mut rest = text;
    while let Some(at) = rest.find(|letter: char| letter.is_ascii_alphabetic() || letter == '{') {
        rest = &rest[at..];
        let end = rest.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_').unwrap_or(rest.len());
        let (key, after) = rest.split_at(end);
        let value = after.trim_start_matches(' ').strip_prefix('=').map(str::trim_start);
        let Some(value) = value.filter(|_| !key.is_empty()) else {
            // Between two of them.
            if matches!(key, "" | "Index") && !block.is_empty() {
                all.push(std::mem::take(&mut block));
            }
            rest = if key.is_empty() { &rest[1..] } else { after };
            continue;
        };
        let (value, after) = if let Some(value) = value.strip_prefix('"') {
            // There may be quotation marks in a name. The last one ends the line,
            // or something else follows it.
            let ends = |&(at, _): &(usize, &str)| {
                let after = value[at + 1..].trim_start_matches([' ', '\t', '\r']);
                after.is_empty() || after.starts_with(['\n', ',', '}'])
            };
            let end = value.match_indices('"').find(ends).map_or(value.len(), |(at, _)| at);
            (&value[..end], value.get(end + 1..).unwrap_or_default())
        } else {
            let value = value.trim_start_matches('(');
            let end = value.find([')', '\n', ',', '}']).unwrap_or(value.len());
            (value[..end].trim(), value.get(end..).unwrap_or_default())
        };
        if block.contains_key(key) {
            all.push(std::mem::take(&mut block));
        }
        block.insert(key.to_owned(), value.to_owned());
        rest = after;
    }
    if !block.is_empty() {
        all.push(block);
    }
    all
}

fn networks(blocks: &[Block]) -> Vec<Network> {
    let mut all: Vec<Network> = Vec::new();
    for block in blocks {
        let text = |key: &str| block.get(key).map(String::as_str).unwrap_or_default();
        let number = |key: &str| text(key).parse::<u32>().ok();
        // Hidden ones have no name.
        if text("essid").trim_matches('\0').is_empty() {
            continue;
        }
        let most = number("signal_max").filter(|&most| most > 0).unwrap_or(5);
        let way = text("key_mgmt").to_ascii_uppercase();
        let network = Network {
            name: text("essid").to_owned(),
            strength: (number("signal").unwrap_or(1) * 4).div_ceil(most).clamp(1, 4),
            secured: text("secured") != "no" && (text("secured") == "yes" || !matches!(&*way, "" | "NONE" | "OPEN")),
            office: way.contains("EAP"),
            known: text("known") == "yes",
            number: number("netid").map(|number| number.to_string()),
        };
        // One name can come from several places in a house.
        match all.iter_mut().find(|other| other.name == network.name) {
            Some(other) => {
                other.strength = other.strength.max(network.strength);
                other.known |= network.known;
                other.number = other.number.take().or(network.number);
            }
            None => all.push(network),
        }
    }
    all.sort_by_key(|network| (!network.known, std::cmp::Reverse(network.strength)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_in_both_ways() {
        let lines = "Hash Index: 0\n\tessid = \"My \"nice\" net, 5G\"\n\tsignal = (3)\n\tknown = \"yes\"\nHash Index: 1\n\tessid = \"\"\n\tsignal = (5)\n";
        let braces =
            "{ essid = \"My \"nice\" net, 5G\", signal = (3), known = \"yes\" } { essid = \"\", signal = (5) }";
        let bare = "essid = \"My \"nice\" net, 5G\"\nsignal = (3)\nknown = \"yes\"\nessid = \"\"\nsignal = (5)";
        for text in [lines, braces, bare] {
            let read = blocks(text);
            assert_eq!(read.len(), 2, "{text}");
            assert_eq!((&*read[0]["essid"], &*read[0]["signal"]), ("My \"nice\" net, 5G", "3"));
            assert_eq!((&*read[1]["essid"], &*read[1]["signal"]), ("", "5"));
            assert_eq!(networks(&read).len(), 1);
        }
        for odd in ["", "{}", "{", "x", "=", "a =", "a = \"", "a = (", "Hash Index: 0", "é = (1)", "a = \"b", "{{{}}}"]
        {
            blocks(odd);
        }
    }

    #[test]
    fn networks_are_put_in_order() {
        let text = |name: &str, signal: u32, more: &str| {
            format!("Hash Index: 0\nessid = \"{name}\"\nsignal = ({signal})\nsignal_max = (5)\n{more}\n")
        };
        let all = [
            text("Far", 1, "secured = \"yes\"\nkey_mgmt = \"WPA-PSK\""),
            text("Cafe", 5, "secured = \"no\"\nkey_mgmt = \"NONE\""),
            text("Home", 2, "secured = \"yes\"\nknown = \"yes\"\nnetid = (3)"),
            text("Home", 4, "secured = \"yes\"\nknown = \"no\""),
            text("Work", 3, "key_mgmt = \"WPA-EAP\""),
        ];
        let found = networks(&blocks(&all.concat()));
        let names: Vec<_> = found.iter().map(|n| (&*n.name, n.strength, n.secured, n.office, n.known)).collect();
        assert_eq!(
            names,
            [
                ("Home", 4, true, false, true),
                ("Cafe", 4, false, false, false),
                ("Work", 3, true, true, false),
                ("Far", 1, true, false, false)
            ]
        );
        assert_eq!(found[0].number.as_deref(), Some("3"));
    }

    #[test]
    fn only_what_can_be_written_is_sent() {
        assert_eq!(
            profile("Home net", Some("pass word&1")).unwrap(),
            "{ essid = \"Home net\", secured = \"yes\", psk = \"pass word&1\", store_nw_user_pref = (0) }\n"
        );
        assert!(profile("Cafe", None).unwrap().contains("secured = \"no\""));
        for (name, password) in
            [("a\"b", "12345678"), ("a", "1234567"), ("a", "1234567\""), ("a", "1234567é"), ("a", "1234567\n")]
        {
            assert!(profile(name, Some(password)).is_err_and(|said| !said.contains(password)), "{password}");
        }
    }
}
