//! Has vid start by itself when the Kindle is turned on. A script does that, and
//! can take it back; see vid-device/vid-install.sh.

use crate::articles::work;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, TryRecvError};

/// What the machine offers for it.
#[derive(Clone)]
pub struct Starter {
    /// Called with `on`. Its last line says how it went.
    pub script: PathBuf,
    /// Is there while vid starts by itself.
    pub sign: PathBuf,
}

pub struct Alone {
    starter: Option<Starter>,
    background: fn(),
    /// Whether it does, and None if that cannot be changed here.
    pub on: Option<bool>,
    changing: Option<Receiver<Result<String, String>>>,
}

/// How a change went.
#[derive(Debug, PartialEq, Eq)]
pub enum Changed {
    /// Now it starts by itself.
    On,
    /// Something else, to be said as it is.
    Say(String),
}

impl Alone {
    pub fn new(starter: Option<Starter>, background: fn()) -> Alone {
        let starter = starter.filter(|starter| starter.script.is_file());
        let on = starter.as_ref().map(|starter| starter.sign.exists());
        Alone { starter, background, on, changing: None }
    }

    /// Has it start by itself from now on, unless that is being done already.
    pub fn turn_on(&mut self) {
        let Some(starter) = self.starter.as_ref().filter(|_| self.changing.is_none()) else { return };
        let mut script = Command::new("sh");
        script.arg(&starter.script).arg("on");
        // The script's own words are for the reader, anything else for the log.
        script.stdin(Stdio::null()).stderr(Stdio::inherit());
        let answer = work(self.background, move || {
            let out = script.output().map_err(|error| error.to_string())?;
            let said = String::from_utf8_lossy(&out.stdout).trim().lines().last().unwrap_or_default().to_owned();
            eprintln!("starting by itself, done: {}, {said}", out.status.success());
            match (out.status.success(), said.is_empty()) {
                (true, _) => Ok(said),
                (false, false) => Err(said),
                (false, true) => Err("That did not work.".into()),
            }
        });
        self.changing = answer;
    }

    /// How the change went, once it is over.
    pub fn look(&mut self) -> Option<Changed> {
        let answer = match self.changing.as_ref()?.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("That did not work.".into()),
            Ok(answer) => answer,
        };
        self.changing = None;
        self.on = self.starter.as_ref().map(|starter| starter.sign.exists());
        Some(match answer {
            Ok(_) => Changed::On,
            Err(said) => Changed::Say(said),
        })
    }
}
