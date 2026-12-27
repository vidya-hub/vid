//! One command at a time, typed on the Kindle. It never holds up the screen, and it
//! ends when the reader stops it or leaves.

use crate::screens::{ACROSS, header, pager};
use crate::ui::{Action, EDGE, HEIGHT, KEYBOARD, Painter, TOUCH, WIDTH, sans, soft};
use crate::wifi::{Keys, keyboard_with};
use std::collections::VecDeque;
use std::io::{PipeReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use vid_gfx::{BLACK, Font, Rect, Style};
use vid_hal::shell::{self, Job};

/// Lines that are kept, letters of one, and bytes that wait to be shown.
const KEPT: usize = 2000;
const LONGEST: usize = 4000;
const WAITING: usize = 64 << 10;
/// The longest command that can be typed.
const MOST: usize = 500;
/// New lines are shown this often at most.
const PACE: Duration = Duration::from_millis(500);
/// How long a command has to end by itself after it was asked to.
const MERCY: Duration = Duration::from_secs(2);

/// Letters in a row, and how tall one is. Every letter is as wide as the others.
const COLUMNS: usize = 55;
const ROW: i32 = 38;
const MONO: Style = Style { font: Font::Mono, size: 28.0, grey: BLACK };
const TYPED: Style = Style { font: Font::Mono, size: 38.0, grey: BLACK };
const TOP: i32 = 150;

/// What a command has said and nobody has seen yet.
#[derive(Default)]
struct Said {
    bytes: Mutex<VecDeque<u8>>,
    /// The command has ended, so the rest may come at once.
    ended: AtomicBool,
}

struct Running {
    job: Job,
    said: Arc<Said>,
    /// When it was asked to end.
    stopping: Option<Instant>,
}

pub struct Terminal {
    pub line: String,
    pub keys: Keys,
    /// The keyboard is there. Otherwise the output has the whole screen.
    pub typing: bool,
    /// Pages back from the end of the output.
    back: usize,
    output: Output,
    earlier: Vec<String>,
    /// Which of those is in the line.
    again: usize,
    folder: PathBuf,
    running: Option<Running>,
    shown: Instant,
}

impl Terminal {
    pub fn new(folder: &Path, now: Instant) -> Terminal {
        Terminal {
            line: String::new(),
            keys: Keys::default(),
            typing: true,
            back: 0,
            output: Output::default(),
            earlier: Vec::new(),
            again: 0,
            folder: folder.into(),
            running: None,
            shown: now,
        }
    }

    pub fn put(&mut self, letter: char) {
        if self.line.len() < MOST {
            self.line.push(letter);
        }
        if self.keys == Keys::Capitals {
            self.keys = Keys::Small;
        }
    }

    /// The command before, and the one before that.
    pub fn again(&mut self) {
        if !self.earlier.is_empty() {
            self.again = if self.again == 0 { self.earlier.len() } else { self.again } - 1;
            self.line = self.earlier[self.again].clone();
        }
    }

    pub fn clear(&mut self) {
        self.output = Output::default();
        self.back = 0;
    }

    pub fn runs(&self) -> bool {
        self.running.is_some()
    }

    pub fn run(&mut self, now: Instant) {
        let command = std::mem::take(&mut self.line).trim().to_owned();
        if command.is_empty() || self.runs() {
            return;
        }
        self.earlier.retain(|other| *other != command);
        self.earlier.push(command.clone());
        (self.again, self.back, self.keys) = (self.earlier.len(), 0, Keys::Small);
        self.output.say(&format!("$ {command}"));
        if self.change_folder(&command) {
            return;
        }
        match shell::start(&command, &self.folder) {
            Ok((job, pipe)) => {
                let said = Arc::new(Said::default());
                let theirs = said.clone();
                std::thread::spawn(move || listen(pipe, &theirs));
                self.running = Some(Running { job, said, stopping: None });
                self.shown = now;
            }
            Err(error) => self.output.say(&format!("This could not be started: {error}")),
        }
    }

    /// Every command has a shell of its own, so the folder is kept here.
    fn change_folder(&mut self, command: &str) -> bool {
        let Some(to) = command.strip_prefix("cd").filter(|to| to.is_empty() || to.starts_with(' ')) else {
            return false;
        };
        if to.contains(['&', ';', '|', '$', '`', '*', '\\']) {
            return false;
        }
        let to = to.trim().trim_matches(['"', '\'']);
        let folder = match to {
            "" | "~" => PathBuf::from("/"),
            to => self.folder.join(to),
        };
        match folder.canonicalize() {
            Ok(folder) if folder.is_dir() => {
                self.output.say(&folder.to_string_lossy());
                self.folder = folder;
            }
            _ => self.output.say(&format!("There is no folder {to}")),
        }
        true
    }

    /// Asks the command to end, and later makes it.
    pub fn stop(&mut self, now: Instant) {
        if let Some(running) = &mut self.running
            && running.stopping.is_none()
        {
            running.job.stop();
            running.stopping = Some(now);
        }
    }

    /// Ends it at once: the reader has left, or the Kindle is going to sleep.
    pub fn end(&mut self) {
        if let Some(running) = self.running.take() {
            self.output.feed(&running.said);
            self.output.say("(stopped)");
        }
    }

    /// Gives a quick command the chance to end before anything is drawn.
    pub fn wait(&mut self, patience: Duration, now: Instant) {
        let begun = Instant::now();
        while self.runs() && begun.elapsed() < patience {
            std::thread::sleep(Duration::from_millis(10));
            self.look(now);
        }
    }

    /// Takes in what the command has said; true if there is something new to show.
    pub fn look(&mut self, now: Instant) -> bool {
        let Some(running) = &mut self.running else { return false };
        if running.stopping.is_some_and(|since| now.duration_since(since) > MERCY) {
            running.job.kill();
        }
        if let Some(how) = running.job.ended() {
            // Its last words may still be on their way.
            running.said.ended.store(true, Ordering::Relaxed);
            for _ in 0..30 {
                if Arc::strong_count(&running.said) == 1 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            self.output.feed(&running.said);
            if !self.output.line.is_empty() {
                self.output.finish();
            }
            match how {
                _ if running.stopping.is_some() => self.output.say("(stopped)"),
                Ok(0) => {}
                Ok(code) => self.output.say(&format!("(ended with {code})")),
                Err(signal) => self.output.say(&format!("(ended by signal {signal})")),
            }
            self.running = None;
            return true;
        }
        if now.duration_since(self.shown) < PACE {
            return false;
        }
        self.shown = now;
        self.output.feed(&running.said)
    }

    /// The output cut into rows.
    fn rows(&self) -> Vec<String> {
        let last = (!self.output.line.is_empty()).then(|| String::from_utf8_lossy(&self.output.line).into_owned());
        let mut rows = Vec::new();
        for line in self.output.lines.iter().chain(&last) {
            let letters: Vec<char> = line.chars().collect();
            if letters.is_empty() {
                rows.push(String::new());
            }
            rows.extend(letters.chunks(COLUMNS).map(|row| row.iter().collect::<String>()));
        }
        rows
    }

    /// Turns the output, when it has the whole screen.
    pub fn turn(&mut self, forward: bool) {
        self.back = if forward { self.back.saturating_sub(1) } else { self.back + 1 };
    }

    pub fn show_all(&mut self, all: bool) {
        (self.typing, self.back) = (!all, 0);
    }
}

/// Keeps what a command says until it is shown. A command that says too much has to
/// wait, and only its last words are kept.
fn listen(mut pipe: PipeReader, said: &Said) {
    let mut bytes = [0; 4096];
    while let Ok(count @ 1..) = pipe.read(&mut bytes) {
        let full = {
            let mut said = said.bytes.lock().unwrap_or_else(PoisonError::into_inner);
            said.extend(&bytes[..count]);
            let over = said.len().saturating_sub(WAITING);
            said.drain(..over);
            over > 0
        };
        if full && !said.ended.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum State {
    #[default]
    Text,
    /// After the sign that starts a command for a real terminal, such as a color.
    Escape,
    Control,
    Title,
}

/// What commands have said, without what only a real terminal understands.
#[derive(Default)]
struct Output {
    lines: VecDeque<String>,
    /// The one that is not finished.
    line: Vec<u8>,
    state: State,
    /// The next letter starts the line again, as in a progress bar.
    over: bool,
}

impl Output {
    fn say(&mut self, line: &str) {
        if !self.line.is_empty() {
            self.finish();
        }
        (self.state, self.over) = (State::Text, false);
        self.line.extend(line.bytes());
        self.finish();
    }

    fn finish(&mut self) {
        let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
        self.lines.push_back(line);
        if self.lines.len() > KEPT {
            self.lines.pop_front();
        }
    }

    fn feed(&mut self, said: &Said) -> bool {
        let bytes = std::mem::take(&mut *said.bytes.lock().unwrap_or_else(PoisonError::into_inner));
        bytes.iter().for_each(|&byte| self.take(byte));
        !bytes.is_empty()
    }

    fn take(&mut self, byte: u8) {
        match (self.state, byte) {
            (State::Escape, b'[') => self.state = State::Control,
            (State::Escape, b']') => self.state = State::Title,
            (State::Escape, _) | (State::Control, b'@'..=b'~') | (State::Title, 7) => self.state = State::Text,
            (State::Control | State::Title, _) => {}
            (State::Text, 27) => self.state = State::Escape,
            (State::Text, b'\n') => {
                self.over = false;
                self.finish();
            }
            (State::Text, b'\r') => self.over = true,
            (State::Text, b'\t') => {
                let wide = 8 - self.line.len() % 8;
                self.line.extend(std::iter::repeat_n(b' ', wide));
            }
            (State::Text, 8) => drop(self.line.pop()),
            (State::Text, 0..32 | 127) => {}
            (State::Text, byte) => {
                if std::mem::take(&mut self.over) {
                    self.line.clear();
                }
                self.line.push(byte);
                if self.line.len() >= LONGEST {
                    self.finish();
                }
            }
        }
    }
}

pub fn screen(p: &mut Painter, it: &Terminal) {
    header(p, "Apps", Action::Tools);
    p.middle(Rect::new(WIDTH / 2 - 170, 0, 340, 130), "Terminal", sans(34));
    let rows = it.rows();
    if !rows.is_empty() && !it.runs() {
        let clear = Rect::new(WIDTH - 260, 0, 260, 130);
        p.right(WIDTH - EDGE, 78, "Clear", sans(34));
        p.on(clear, Action::ClearOutput);
    }
    let bottom = if it.typing { KEYBOARD - 130 } else { HEIGHT - 150 };
    let room = ((bottom - TOP) / ROW) as usize;
    let pages = rows.len().div_ceil(room);
    let back = it.back.min(pages.saturating_sub(1));
    // Counted from the end, so that the newest line is always the last one shown.
    let end = rows.len() - (back * room).min(rows.len());
    for (i, row) in rows[end.saturating_sub(room)..end].iter().enumerate() {
        p.left(EDGE, TOP + 28 + i as i32 * ROW, row, MONO);
    }
    if rows.is_empty() {
        let hint = "Type a command, such as df -h. It can change and delete files on the drive, also your books and notes, but not the Kindle\u{2019}s system. It ends when you leave.";
        p.block((EDGE, TOP + 40), ACROSS, 4, hint, soft(sans(32)), 50);
    }

    if !it.typing {
        p.line(EDGE, HEIGHT - 134, ACROSS);
        p.button(Rect::new(EDGE, HEIGHT - 120, 260, TOUCH), "Keyboard", false, Action::AllOutput(false));
        if it.runs() {
            p.button(Rect::new(WIDTH - EDGE - 200, HEIGHT - 120, 200, TOUCH), "Stop", true, Action::StopCommand);
        }
        pager(p, HEIGHT - 134, pages.saturating_sub(back + 1), pages, false);
        return;
    }
    if pages > 0 {
        p.on(Rect::new(0, 130, WIDTH, bottom - 130), Action::AllOutput(true));
    }
    // The end of the line is where the typing happens.
    let y = KEYBOARD - 44;
    let earlier = !it.earlier.is_empty();
    let wide = ACROSS - 40 - if earlier { 150 } else { 0 };
    p.line(EDGE, KEYBOARD - 118, ACROSS);
    let start = p.left(EDGE, y, "$", soft(TYPED)) + EDGE + 22;
    let mut starts = it.line.char_indices().map(|(at, _)| &it.line[at..]);
    let shown = starts.find(|text| p.text.width(text, TYPED) <= wide - 60).unwrap_or_default().to_owned();
    // Spaces at the end count as well.
    let caret = start + p.text.width(&format!("{shown}."), TYPED) - p.text.width(".", TYPED);
    p.left(start, y, &shown, TYPED);
    p.canvas.fill(Rect::new(caret + 4, y - 36, 4, 48), BLACK);
    if earlier {
        let area = Rect::new(WIDTH - EDGE - 150, KEYBOARD - 113, 150, TOUCH);
        p.right(area.right(), y - 2, "Earlier", soft(sans(32)));
        p.on(area, Action::Again);
    }
    let go = if it.runs() { ("Stop", Action::StopCommand) } else { ("Run", Action::Run) };
    keyboard_with(p, it.keys, true, go);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::touched;
    use vid_gfx::{Canvas, Type};

    fn terminal() -> Terminal {
        Terminal::new(Path::new("/"), Instant::now())
    }

    /// Runs a command to its end, or stops it after a while.
    fn run(it: &mut Terminal, command: &str, stop: Option<Duration>) -> Vec<String> {
        it.clear();
        it.line = command.into();
        it.run(Instant::now());
        let begun = Instant::now();
        while it.runs() {
            assert!(begun.elapsed() < Duration::from_secs(20), "{command} never ended");
            if stop.is_some_and(|after| begun.elapsed() > after) {
                it.stop(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(5));
            it.look(Instant::now());
        }
        it.output.lines.iter().skip(1).cloned().collect()
    }

    #[test]
    fn commands_answer() {
        let mut it = terminal();
        assert_eq!(run(&mut it, "echo one; echo two >&2", None), ["one", "two"]);
        assert_eq!(run(&mut it, "printf 'no end'", None), ["no end"]);
        assert_eq!(run(&mut it, "exit 3", None), ["(ended with 3)"]);
        assert_eq!(run(&mut it, "cat", None), [""; 0], "nothing can be typed into a command");
        assert_eq!(run(&mut it, "printf 'a\\033[31mred\\033[0m\\tb\\n10%%\\r20%%\\r\\n'", None), ["ared    b", "20%"]);
        assert_eq!(run(&mut it, "printf '\\377\\001x'", None), ["\u{fffd}x"]);
        assert_eq!(run(&mut it, "cd /usr/bin", None).len(), 1);
        assert!(run(&mut it, "pwd", None)[0].ends_with("/usr/bin"));
        assert_eq!(run(&mut it, "cd /no/such/place", None), ["There is no folder /no/such/place"]);
        it.again();
        it.again();
        assert_eq!(it.line, "pwd");
    }

    #[test]
    fn endless_output_and_stubborn_commands_are_stopped() {
        let mut it = terminal();
        let shortly = Some(Duration::from_millis(300));
        let lines = run(&mut it, "yes", shortly);
        assert!(lines.len() <= KEPT && lines.last().unwrap() == "(stopped)");
        // Only the beginning of too much is lost.
        let lines = run(&mut it, "i=0; while [ $i -lt 40000 ]; do echo line $i; i=$((i+1)); done", None);
        assert_eq!(lines.last().unwrap(), "line 39999");
        assert!(run(&mut it, "head -c 300000 /dev/zero | tr '\\0' x", None).iter().all(|line| line.len() <= LONGEST));

        // It ignores the question, and so does what it has started.
        let sign = std::env::temp_dir().join(format!("vid-terminal-{}", std::process::id()));
        let file = sign.to_string_lossy();
        let stubborn = format!("trap '' TERM; (trap '' TERM; while :; do echo x >> {file}; sleep 0.05; done) & wait");
        let begun = Instant::now();
        assert_eq!(run(&mut it, &stubborn, shortly).last().unwrap(), "(stopped)");
        assert!(begun.elapsed() > MERCY, "it had time to end by itself");
        let size = || sign.metadata().unwrap().len();
        std::thread::sleep(Duration::from_millis(100));
        let before = size();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(size(), before, "something still runs");

        // Nothing is left behind by a command that has ended either.
        run(&mut it, &format!("(while :; do echo x >> {file}; sleep 0.05; done) & sleep 0.2"), None);
        std::thread::sleep(Duration::from_millis(100));
        let before = size();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(size(), before, "something still runs");
        std::fs::remove_file(&sign).unwrap();

        it.line = "sleep 30".into();
        it.run(Instant::now());
        it.end();
        assert!(!it.runs() && it.output.lines.back().unwrap() == "(stopped)");
    }

    #[test]
    fn everything_can_be_typed_and_reached() {
        let mut it = terminal();
        let mut found: Vec<char> = Vec::new();
        for lines in [0, 1, 400] {
            (0..lines).for_each(|i| it.output.say(&format!("{i} {}", "long ".repeat(i % 50))));
            it.earlier = vec!["ls".into(); lines];
            for keys in [Keys::Small, Keys::Capitals, Keys::Signs] {
                for typing in [true, false] {
                    for back in [0, 3, 900] {
                        (it.keys, it.typing, it.back, it.line) = (keys, typing, back, "word ".repeat(lines));
                        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
                        let mut painter = Painter::new(&mut canvas, &mut text);
                        screen(&mut painter, &it);
                        for (area, action) in painter.touch.iter().filter(|(area, _)| area.w > 0) {
                            let middle = (area.x + area.w / 2, area.y + area.h / 2);
                            assert_eq!(touched(&painter.touch, middle.0, middle.1), Some(*action));
                            assert!(area.w >= TOUCH && area.h >= TOUCH && area.bottom() <= HEIGHT, "{action:?}");
                            found.extend(if let Action::Key(key) = action { Some(*key) } else { None });
                        }
                    }
                }
            }
        }
        assert!((' '..='~').all(|letter| found.contains(&letter)));
    }
}
