//! The Paperwhite 3 itself. Amazon's screens do not run, but its small programs
//! for power, light, battery and the drive do.

#[cfg(target_os = "linux")]
pub use device::{Device, Kindle, battery, screen};

/// The source of an event and what to listen for.
pub type Source = (&'static str, &'static str);

pub const POWER: Source = ("com.lab126.powerd", "goingToScreenSaver,outOfScreenSaver,charging,notCharging");
/// Only for the log: how the Kindle goes to its deepest sleep, and comes back.
pub const DEEP: Source = ("com.lab126.powerd", "readyToSuspend,suspending,resuming,wakeupFromSuspend");
/// Sent before Amazon's system takes the drive away from every program.
pub const DRIVE: Source = ("com.lab126.volumd", "userstoreIsLikelyToUnMount,driveModeStateChanged");
pub const CABLE: Source = ("com.lab126.hal", "usbConfigured");

/// What a line from Amazon's event listener means to vid.
pub fn news(line: &str) -> Option<crate::run::News> {
    use crate::run::News;
    let names = [
        ("goingToScreenSaver", News::Sleep),
        ("outOfScreenSaver", News::Wake),
        ("userstoreIsLikelyToUnMount", News::Drive),
        ("usbConfigured", News::Drive),
        ("notCharging", News::Charging(false)),
        ("charging", News::Charging(true)),
    ];
    if line.contains("driveModeStateChanged") {
        // Followed by 1 when the drive goes, 0 when it is back.
        return line.trim().ends_with('1').then_some(News::Drive);
    }
    names.into_iter().find(|(name, _)| line.contains(name)).map(|(_, news)| news)
}

#[cfg(target_os = "linux")]
mod device {
    use super::{CABLE, DEEP, DRIVE, POWER, Source, news};
    use crate::panel::Glass;
    use crate::run::{Machine, News};
    use std::io::{BufRead, BufReader, Error, Result};
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};
    use vid::screens::Light;
    use vid::ui::{HEIGHT, WIDTH};
    use vid_hal::epdc::{Rect, Waveform};
    use vid_hal::fb::Screen;
    use vid_hal::input::{self, Button};

    const POWERD: &str = "com.lab126.powerd";
    /// How long the power button is down before it is held.
    const HELD: Duration = Duration::from_millis(900);

    fn get(name: &str) -> Option<String> {
        let out = Command::new("lipc-get-prop").args([POWERD, name]).stderr(Stdio::null()).output().ok()?;
        let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
        (out.status.success() && !text.is_empty()).then_some(text)
    }

    fn number(name: &str) -> Option<u32> {
        get(name)?.parse().ok()
    }

    /// What is left in it now, in percent.
    pub fn battery() -> Option<u32> {
        number("battLevel")
    }

    /// If in doubt it is.
    fn awake() -> bool {
        get("state").is_none_or(|state| state == "active")
    }

    pub struct Device {
        screen: Screen,
        last: Option<u32>,
        /// Every refresh has to end before the next.
        slowly: bool,
    }

    pub fn screen() -> Result<Device> {
        let screen = Screen::open()?;
        if (screen.width, screen.height) != (WIDTH as u32, HEIGHT as u32) {
            return Err(Error::other("unexpected screen size"));
        }
        Ok(Device { screen, last: None, slowly: false })
    }

    impl Device {
        /// Waits until the last picture can be seen, because vid is about to end.
        pub fn finish(&mut self) {
            if let Some(marker) = self.last.take() {
                self.finished(marker);
            }
        }
    }

    impl Glass for Device {
        fn stride(&self) -> usize {
            self.screen.stride
        }

        fn taken(&mut self) {
            let Some(marker) = self.last.take() else { return };
            if let Err(error) = self.screen.wait_until_taken(marker) {
                if !std::mem::replace(&mut self.slowly, true) {
                    eprintln!("the screen cannot say when it has taken a picture ({error}), so vid waits longer");
                }
                self.finished(marker);
            }
        }

        fn finished(&mut self, marker: u32) {
            // If this fails, for example across a sleep, there is nothing to wait for.
            let _ = self.screen.wait(marker);
        }

        fn write_rows(&mut self, frame: &[u8], first: usize, end: usize, turn: u8) {
            self.screen.write_rows(frame, first, end, turn);
        }

        fn read_row(&self, row: usize, into: &mut [u8]) {
            self.screen.read_row(row, into);
        }

        fn refresh(&mut self, area: Rect, waveform: Waveform, flash: bool) -> Result<u32> {
            let marker = match self.screen.refresh(area, waveform, flash) {
                Err(error) if matches!(waveform, Waveform::Reagl | Waveform::Gl16Dark) => {
                    // Traces are better than no picture.
                    eprintln!("the screen refused {waveform:?}: {error}");
                    self.screen.refresh(area, Waveform::Gl16, false)?
                }
                sent => sent?,
            };
            self.last = Some(marker);
            Ok(marker)
        }
    }

    /// Everything but the screen.
    pub struct Kindle {
        /// Settings to change, handled in order without holding up the screen.
        set: Sender<(&'static str, u32)>,
        shone: Option<u32>,
        /// The light and the battery when vid started.
        pub light: Option<Light>,
        pub battery: u32,
        pub charging: bool,
    }

    impl Kindle {
        /// Starts listening. Touches no longer reach Amazon's screens.
        pub fn start() -> Result<(Kindle, Receiver<(News, Instant)>)> {
            let (send, received) = channel();
            let mut touch = input::Panel::open()?;
            let to = send.clone();
            thread("vid-touch", move || {
                vid_hal::sys::raise_priority();
                // Ends when vid does, or if the touch panel fails.
                while let Ok(touch) = touch.next(Duration::from_secs(3600)) {
                    if let Some(touch) = touch
                        && to.send((News::Touch(touch), Instant::now())).is_err()
                    {
                        return;
                    }
                }
                // Without touches nobody could use or even close vid.
                eprintln!("vid: the touch panel stopped");
                std::process::exit(3);
            })?;
            match Button::open() {
                Ok(mut button) => {
                    let to = send.clone();
                    thread("vid-button", move || {
                        if let Err(error) = watch(&mut button, &to) {
                            eprintln!("vid: the power button: {error}");
                        }
                    })?;
                }
                // Its menu is in Settings as well.
                Err(error) => eprintln!("vid: holding the power button does nothing: {error}"),
            }
            for source in [POWER, DEEP, DRIVE, CABLE] {
                let to = send.clone();
                thread("vid-news", move || listen(source, &to))?;
            }
            if !awake() {
                // It went to sleep while vid was starting.
                let _ = send.send((News::Sleep, Instant::now()));
            }
            thread("vid-battery", move || {
                loop {
                    std::thread::sleep(Duration::from_secs(60));
                    if let Some(level) = number("battLevel")
                        && send.send((News::Battery(level), Instant::now())).is_err()
                    {
                        break;
                    }
                }
            })?;
            let (set, wanted) = channel::<(&str, u32)>();
            thread("vid-power", move || {
                let mut next = None;
                while let Some((name, mut value)) = next.take().or_else(|| wanted.recv().ok()) {
                    // A finger on the light asks for much more than it can wait for.
                    while let Ok(later) = wanted.try_recv() {
                        if later.0 != name {
                            next = Some(later);
                            break;
                        }
                        value = later.1;
                    }
                    let mut change = Command::new("lipc-set-prop");
                    change.args([POWERD, name, &value.to_string()]).stdout(Stdio::null()).stderr(Stdio::null());
                    let done = change.status();
                    if !done.is_ok_and(|status| status.success()) {
                        eprintln!("vid: could not set {name} to {value}");
                    }
                }
            })?;
            // A vid that ended by mistake may have left it on.
            let _ = set.send(("preventScreenSaver", 0));
            let light = number("flIntensity").zip(number("flMaxIntensity").filter(|&most| most > 0));
            let light = light.map(|(level, most)| Light { level, most });
            let (battery, charging) = (battery().unwrap_or(0), number("isCharging") == Some(1));
            Ok((Kindle { set, shone: light.map(|light| light.level), light, battery, charging }, received))
        }
    }

    impl Machine for Kindle {
        fn awake(&mut self) -> bool {
            awake()
        }

        fn set_light(&mut self, level: u32) {
            if self.shone != Some(level) {
                self.shone = Some(level);
                let _ = self.set.send(("flIntensity", level));
            }
        }

        fn in_use(&mut self) {
            let _ = self.set.send(("touchScreenSaverTimeout", 1));
        }

        fn hurry(&mut self, on: bool) {
            vid_hal::sys::full_speed(on);
        }

        fn stay(&mut self, awake: bool) {
            let _ = self.set.send(("preventScreenSaver", awake.into()));
        }

        fn nap(&mut self) {
            let _ = self.set.send(("powerButton", 1));
        }

        fn told_to_stop(&self) -> bool {
            vid_hal::sys::told_to_stop()
        }
    }

    fn thread(name: &str, work: impl FnOnce() + Send + 'static) -> Result<()> {
        std::thread::Builder::new().name(name.into()).stack_size(256 << 10).spawn(work)?;
        Ok(())
    }

    /// Says when the power button has been down for a moment. A short press is for
    /// Amazon's power service, which has the Kindle sleep or wake.
    fn watch(button: &mut Button, to: &Sender<(News, Instant)>) -> Result<()> {
        loop {
            let pressed = button.next(Duration::from_secs(3600))?;
            if pressed == Some(true) && button.next(HELD)?.is_none() {
                eprintln!("the power button is held");
                if to.send((News::Held, Instant::now())).is_err() {
                    return Ok(());
                }
            }
        }
    }

    /// Passes on Amazon's events for as long as vid runs.
    fn listen((from, names): Source, to: &Sender<(News, Instant)>) {
        loop {
            let mut listener = Command::new("lipc-wait-event");
            // It must not keep vid's log open: the drive could not be handed over.
            listener.args(["-m", from, names]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let child = vid_hal::sys::end_with_me(&mut listener).spawn();
            let mut child = match child {
                Ok(child) => child,
                Err(error) => return eprintln!("vid: cannot listen to {from}: {error}"),
            };
            for line in BufReader::new(child.stdout.take().expect("stdout is piped")).lines().map_while(Result::ok) {
                eprintln!("news: {line}");
                if let Some(news) = news(&line)
                    && to.send((news, Instant::now())).is_err()
                {
                    let _ = child.kill();
                    return;
                }
            }
            let _ = child.wait();
            eprintln!("vid: listening to {from} again");
            std::thread::sleep(Duration::from_secs(2));
            if from == POWERD {
                // Something may have been missed in between.
                let _ = to.send((if awake() { News::Wake } else { News::Sleep }, Instant::now()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::News;

    #[test]
    fn events_are_understood() {
        assert_eq!(news("goingToScreenSaver 2"), Some(News::Sleep));
        assert_eq!(news("outOfScreenSaver 1"), Some(News::Wake));
        assert_eq!(news("userstoreIsLikelyToUnMount"), Some(News::Drive));
        assert_eq!(news("driveModeStateChanged 1"), Some(News::Drive));
        assert_eq!(news("driveModeStateChanged 0"), None);
        assert_eq!(news("usbConfigured"), Some(News::Drive));
        // The other name contains this one's letters, but not its case.
        assert_eq!(news("usbUnconfigured"), None);
        assert_eq!(news("battLevelChanged 50"), None);
        assert_eq!(news("charging"), Some(News::Charging(true)));
        assert_eq!(news("notCharging"), Some(News::Charging(false)));
        assert!(DEEP.1.split(',').all(|name| news(name).is_none()));
        for (_, names) in [POWER, DRIVE, CABLE] {
            assert!(names.split(',').all(|name| news(&format!("{name} 1")).is_some()), "{names}");
        }
    }
}
