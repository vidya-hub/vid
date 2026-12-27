//! vid on the Kindle: `vid-kindle <vid folder> [again]`. The folder holds
//! `vid-books`, and `vid-data` for everything vid remembers. With `again`, vid
//! goes on in the book that was open.
//!
//! Ends with 0 when the system told it to, 10 when a computer takes the drive, 11
//! to restart the Kindle, 12 to turn it off, 13 when a newer vid is in its place, and
//! anything else when it failed and
//! should be started again.

#[cfg(target_os = "linux")]
fn main() {
    use std::process::exit;
    match start() {
        Ok(code) => exit(code),
        Err(error) => {
            eprintln!("vid: {error}");
            exit(1);
        }
    }
}

#[cfg(target_os = "linux")]
fn start() -> Result<i32, Box<dyn std::error::Error>> {
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};
    use vid::app::{App, Setup};
    use vid::rest::Still;
    use vid_hal::sys;
    use vid_kindle::kindle::{Kindle, screen};
    use vid_kindle::panel::Panel;
    use vid_kindle::run::{BEATS, End, run};

    let started = Instant::now();
    let folder = std::path::PathBuf::from(std::env::args().nth(1).ok_or("usage: vid-kindle <vid folder>")?);
    sys::stop_gently();
    let mut screen = screen()?;
    let (mut kindle, news) = Kindle::start()?;
    let (light, battery, charging) = (kindle.light, kindle.battery, kindle.charging);
    let again = std::env::args().nth(2).is_some_and(|word| word == "again");
    // Touches only reach vid now, so a vid that is stuck must not stay.
    std::thread::Builder::new().name("vid-watch".into()).stack_size(128 << 10).spawn(|| {
        loop {
            let before = BEATS.load(Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(45));
            if BEATS.load(Ordering::Relaxed) == before {
                eprintln!("vid: stuck for 45 seconds, starting again");
                sys::full_speed(false);
                std::process::abort();
            }
        }
    })?;

    let data = folder.join("vid-data");
    let tailscale = vid_sync::Tailscale::new(vid_sync::Places {
        program: folder.with_file_name("vid-tailscale"),
        state: "/var/local/vid-tailscale".into(),
        run: "/tmp/vid-tailscale-run".into(),
        door: 1055,
        prepare: |command| {
            sys::end_with_me(command);
        },
        idle: Duration::from_secs(45),
    });
    let web = vid_sync::Web::new("/usr/bin/curl".into(), Some(roots()), |command| {
        sys::end_with_me(command);
    });
    let updater = web.clone().and_then(|web| {
        vid_sync::update::Updater::new(vid_sync::update::Source {
            web,
            address: vid_kindle::UPDATES.into(),
            key: include_str!("vid-update-public.txt"),
            program: folder.join("vid-kindle"),
            folder: data.join("vid-update"),
            openssl: "/usr/bin/openssl".into(),
            gunzip: "/bin/gunzip".into(),
            prepare: |command| {
                sys::end_with_me(command);
            },
        })
    });
    let setup = Setup {
        books: folder.join("vid-books"),
        articles: folder.join("vid-articles"),
        drive: folder.parent().unwrap_or(&folder).to_owned(),
        web,
        hub: folder.join("vid-hub.txt"),
        tailscale,
        wifi: radio(),
        cache: data.join("vid-cache"),
        own: vec![folder.clone(), folder.with_file_name("vid-tailscale")],
        disk: |path| {
            let space = sys::disk_space(path.to_str()?).map_err(|error| eprintln!("the drive's room: {error}"));
            space.ok().map(|(free, all)| (free << 20, all << 20))
        },
        data,
        battery,
        charging,
        sleep: folder.join("vid-sleep"),
        starter: Some(vid::alone::Starter { script: folder.join("vid-install.sh"), sign: "/var/local/vid/on".into() }),
        updater,
        clock: Some(vid::clock::Keeper { zone, check: check_clock }),
        receive: Some(vid::receive::Door { name: "vid Kindle", port: DOOR, open: door }),
        light,
        background: sys::lower_priority,
        awaited: sys::usual_priority,
        commands: true,
    };
    let read = || -> Result<(End, bool), Box<dyn std::error::Error>> {
        let mut app = App::new(setup, Instant::now())?;
        if again {
            app.go_on(Instant::now());
        }
        eprintln!("started in {} ms, battery {battery}%, light {light:?}", started.elapsed().as_millis());
        let mut panel = Panel::new(&mut screen, Instant::now());
        std::thread::Builder::new().name("vid-care".into()).stack_size(256 << 10).spawn(|| {
            sys::lower_priority();
            sys::stay_in_memory();
            let before = BEATS.load(Ordering::Relaxed);
            std::thread::sleep(Duration::from_secs(20));
            // At least two for each second, even asleep.
            if BEATS.load(Ordering::Relaxed) > before + 20 {
                runs_well();
            }
            eprintln!("busiest programs, in hundredths: {:?}", sys::busiest(Duration::from_secs(20)));
        })?;
        // After the threads above, so that they do not get it as well.
        sys::raise_priority();
        let end = run(&mut app, &mut panel, &mut kindle, &news, &mut std::io::stderr())?;
        Ok((end, app.picture().dark))
    };
    let result = read();
    sys::full_speed(false);
    eprintln!("ended: {result:?} after {} s, most memory {} MB", started.elapsed().as_secs(), sys::peak_memory_mb());
    match result {
        Ok((end, dark)) => {
            runs_well();
            if end == End::Update {
                // The page stays until the new one is there.
                screen.finish();
                return Ok(13);
            }
            // Everything vid had open is closed by now.
            let (code, still) = match end {
                End::Drive => (10, Still::Computer),
                End::Restart => (11, Still::Restarting),
                End::TurnOff | End::Update => (12, Still::Off),
                // Nobody asked for that, so most likely the battery has run down.
                End::Closed if vid_kindle::kindle::battery().is_some_and(|left| left <= 5) => (0, Still::Empty),
                End::Closed => (0, Still::Off),
            };
            show(&mut screen, still, dark)?;
            // The computer waits for the drive, and the screen does not need vid any more.
            if code != 10 {
                screen.finish();
            }
            Ok(code)
        }
        Err(error) => Err(error),
    }
}

/// Tells the start script that this program can be started again. Otherwise the
/// next start is for the version before it, or for Amazon's screens.
#[cfg(target_os = "linux")]
fn runs_well() {
    if let (Some(starting), Some(good)) = (std::env::var_os("VID_STARTING"), std::env::var_os("VID_GOOD"))
        && std::fs::rename(starting, good).is_ok()
    {
        eprintln!("runs well");
        vid_hal::sys::save_all();
    }
}

/// Shows the last picture, which stays when vid does not run.
#[cfg(target_os = "linux")]
fn show(screen: &mut vid_kindle::kindle::Device, still: vid::rest::Still, dark: bool) -> std::io::Result<()> {
    use vid::ui::{HEIGHT, Painter, WIDTH};
    let (mut canvas, mut text) = (vid_gfx::Canvas::new(WIDTH, HEIGHT), vid_gfx::Type::new());
    canvas.dark = dark;
    vid::rest::still(&mut Painter::new(&mut canvas, &mut text), still);
    let mut panel = vid_kindle::panel::Panel::new(&mut *screen, std::time::Instant::now());
    panel.darken(dark);
    panel.show_all(&canvas.pixels)
}

/// Whom to trust on the internet, from Mozilla's list. The Kindle's own list is years
/// old and does not know who vouches for Project Gutenberg now.
#[cfg(target_os = "linux")]
fn roots() -> std::path::PathBuf {
    let file = std::path::PathBuf::from("/tmp/vid-roots.txt");
    match std::fs::write(&file, include_bytes!("vid-roots.txt")) {
        Ok(()) => file,
        Err(error) => {
            eprintln!("the list of whom to trust: {error}");
            "/etc/ssl/certs/ca-certificates.crt".into()
        }
    }
}

/// Where LocalSend sends to.
#[cfg(target_os = "linux")]
const DOOR: u16 = 53317;

/// The Kindle turns away everybody who comes from outside. While files are
/// awaited, those from the same Wi-Fi may knock at this one door. A restart
/// closes it too.
#[cfg(target_os = "linux")]
fn door(open: bool) -> Result<(), String> {
    let rule = |change: &str| {
        let mut tables = std::process::Command::new("/usr/sbin/iptables");
        tables.arg(change).args(["INPUT", "-i", "wlan0", "-p", "tcp", "--dport", &DOOR.to_string(), "-j", "ACCEPT"]);
        tables.output().map_err(|error| format!("iptables: {error}"))
    };
    // Also what an earlier vid may have left open.
    for _ in 0..5 {
        if !rule("-D")?.status.success() {
            break;
        }
    }
    if open {
        let out = rule("-I")?;
        if !out.status.success() {
            return Err(format!("iptables: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    eprintln!("nearby: the door is {}", if open { "open" } else { "closed" });
    Ok(())
}

/// The Kindle's time zone. Its own programs know it. The part of vid that would find
/// it out does not understand every file that the Kindle writes about that.
#[cfg(target_os = "linux")]
fn zone() -> Option<i32> {
    let out = std::process::Command::new("/bin/date").arg("+%z").output().ok()?;
    vid::clock::offset(&String::from_utf8_lossy(&out.stdout))
}

/// Amazon's script sets both of the Kindle's clocks from the internet, once a day at
/// the most. It must not be stopped half-way, because it would never start again.
#[cfg(target_os = "linux")]
fn check_clock() {
    use std::process::{Command, Stdio};
    let mut script = Command::new("/usr/sbin/updatetime");
    script.current_dir("/").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match script.status() {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("clock: it could not be checked: {status}"),
        Err(error) => eprintln!("clock: it cannot be checked here: {error}"),
    }
}

/// Amazon's programs for Wi-Fi, wherever they are.
#[cfg(target_os = "linux")]
fn radio() -> Option<vid_sync::wifi::Radio> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::env::split_paths(&path).chain(["/usr/bin".into()]);
    let pause = std::time::Duration::from_millis(250);
    let radio = folders.into_iter().find_map(|folder| vid_sync::wifi::Radio::find(folder, pause));
    if radio.is_none() {
        eprintln!("Wi-Fi: the Kindle's programs for it are not here");
    }
    radio
}

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("This is vid for the Kindle. On this computer, use vid-tools/vid-try.sh instead.");
}
