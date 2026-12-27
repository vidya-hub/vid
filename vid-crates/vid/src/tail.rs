//! Tailscale and the reader's server, set up on vid's own screens.

use crate::articles::work;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError};
use vid_sync::{Tailscale, check_key};

/// Longer than any key.
const MOST: usize = 96;
/// The longest address of a server.
const MOST_ADDRESS: usize = 80;
/// Every key starts like this, so nobody has to type it.
const START: &str = "tskey-auth-";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Job {
    SignIn,
    SignOut,
    Try,
}

/// A key being typed. It is never written to the log or to a disk.
pub struct Key {
    pub text: String,
    /// The next letter goes here.
    pub at: usize,
    pub capitals: bool,
}

impl Default for Key {
    fn default() -> Key {
        Key { text: START.into(), at: START.len(), capitals: false }
    }
}

impl Key {
    pub fn put(&mut self, letter: char) {
        if self.text.len() < MOST && (letter.is_ascii_alphanumeric() || letter == '-') {
            self.text.insert(self.at, letter);
            self.at += 1;
        }
    }

    pub fn erase(&mut self) {
        if self.at > 0 {
            self.at -= 1;
            self.text.remove(self.at);
        }
    }

    pub fn go_to(&mut self, at: usize) {
        self.at = at.min(self.text.len());
    }
}

pub struct Tail {
    pub program: Option<Tailscale>,
    /// A key can also come over USB, in this file.
    file: PathBuf,
    background: fn(),
    /// This Kindle's address, when signed in.
    pub address: Option<String>,
    pub key: Key,
    pub job: Option<Job>,
    answer: Option<Receiver<vid_sync::Result<String>>>,
    /// The address of the server, while it is typed.
    pub server: String,
    /// How the last job ended.
    pub said: String,
    /// Sign out was tapped once.
    pub sure: bool,
}

impl Tail {
    pub fn new(program: Option<Tailscale>, file: PathBuf, background: fn()) -> Tail {
        let address = program.as_ref().and_then(Tailscale::signed_in);
        Tail {
            program,
            file,
            background,
            address,
            key: Key::default(),
            job: None,
            answer: None,
            server: String::new(),
            said: String::new(),
            sure: false,
        }
    }

    /// There is a key, and it is to be used.
    pub fn is_on(&self) -> bool {
        self.address.is_some() && self.program.as_ref().is_some_and(Tailscale::is_on)
    }

    pub fn put_address(&mut self, letter: char) {
        if self.server.len() < MOST_ADDRESS && (letter.is_ascii_alphanumeric() || "-.:".contains(letter)) {
            self.server.push(letter.to_ascii_lowercase());
        }
    }

    pub fn has_file(&self) -> bool {
        self.file.is_file()
    }

    /// The reader has gone elsewhere, so the key must not stay about.
    pub fn leave(&mut self) {
        self.key = Key::default();
        self.sure = false;
        if self.job.is_none() {
            self.said.clear();
        }
    }

    /// True if the typed key is on its way.
    pub fn sign_in(&mut self) -> bool {
        match check_key(&self.key.text) {
            Ok(key) => {
                let key = key.to_owned();
                self.start(Job::SignIn, move |tailscale| tailscale.sign_in(&key))
            }
            Err(error) => {
                self.said = error.to_string();
                false
            }
        }
    }

    /// Uses the key in the file, which is removed once it has worked.
    pub fn sign_in_from_file(&mut self) {
        let file = self.file.clone();
        self.start(Job::SignIn, move |tailscale| {
            let address = tailscale.sign_in(&std::fs::read_to_string(&file)?)?;
            std::fs::remove_file(&file)?;
            Ok(address)
        });
    }

    pub fn sign_out(&mut self) {
        if !std::mem::replace(&mut self.sure, true) {
            return;
        }
        self.start(Job::SignOut, |tailscale| {
            Ok(if tailscale.sign_out()? {
                "The key is removed."
            } else {
                "The key is removed here. Also remove vid-kindle on Tailscale\u{2019}s Machines page."
            }
            .into())
        });
    }

    pub fn start(
        &mut self,
        job: Job,
        what: impl FnOnce(&Tailscale) -> vid_sync::Result<String> + Send + 'static,
    ) -> bool {
        let Some(tailscale) = self.program.clone().filter(|_| self.job.is_none()) else { return false };
        self.said.clear();
        self.sure = false;
        self.answer = work(self.background, move || what(&tailscale));
        self.job = self.answer.is_some().then_some(job);
        self.job.is_some()
    }

    /// The job that has just ended, and whether it worked.
    pub fn look(&mut self) -> Option<(Job, bool)> {
        let answer = match self.answer.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("It stopped by mistake.".into()),
            Ok(answer) => answer,
        };
        self.answer = None;
        let job = self.job.take()?;
        let worked = answer.is_ok();
        self.address = self.program.as_ref().and_then(Tailscale::signed_in);
        self.said = match answer {
            Ok(_) if job == Job::SignIn => {
                self.key = Key::default();
                "The key works. You will not need to type it again.".into()
            }
            Ok(said) => said,
            Err(error) => {
                let mut said = error.to_string();
                if let Some(first) = said.get(..1).map(str::to_uppercase) {
                    said.replace_range(..1, &first);
                }
                if !said.ends_with(['.', '?']) {
                    said.push('.');
                }
                said
            }
        };
        Some((job, worked))
    }
}
