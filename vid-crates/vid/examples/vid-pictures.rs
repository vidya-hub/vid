//! Uses vid as a reader would and saves a picture of every screen:
//! `vid-pictures <books folder> <output folder> [folder with photos to sleep behind] [dark]`

use std::path::Path;
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::rest::{Kind, Still};
use vid::screens::Light;
use vid::ui::{Action, HEIGHT, Painter, WIDTH};
use vid_gfx::{Canvas, Type};
use vid_hal::touch::Touch;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (books, out) = (args.next().ok_or("which books?")?, args.next().ok_or("where to?")?);
    let out = Path::new(&out);
    let photos = args.next().filter(|folder| !folder.is_empty());
    let dark = args.next().is_some_and(|theme| theme == "dark");
    let data = std::env::temp_dir().join(format!("vid-pictures-{}", std::process::id()));
    let setup = Setup {
        books: books.into(),
        articles: data.join("vid-articles"),
        drive: data.join("drive"),
        web: None,
        hub: data.join("vid-hub.txt"),
        tailscale: None,
        wifi: None,
        data: data.clone(),
        cache: data.clone(),
        own: vec![data.clone()],
        disk: |_| Some((2_600_000_000, 3_250_000_000)),
        battery: 82,
        light: Some(Light { level: 6, most: 24 }),
        charging: false,
        sleep: photos.map_or_else(|| data.join("vid-sleep"), Into::into),
        starter: None,
        updater: None,
        receive: None,
        background: || {},
        clock: None,
        awaited: || {},
        commands: false,
    };
    let mut now = Instant::now();
    let mut app = App::new(setup, now)?;

    // Every button on the way, and the name of the picture where there is one.
    use Action::*;
    let mut steps: Vec<(Option<Action>, &str)> = Vec::new();
    if dark {
        steps.extend([(Some(Settings), ""), (Some(Dark(true)), ""), (Some(Home), "")]);
    }
    steps.extend([(None, "home-new"), (Some(Open(2)), "reader-first")]);
    steps.extend([(Some(NextPage), ""); 3]);
    steps.extend([
        (Some(Menu), "reader-menu"),
        (Some(Contents), "contents"),
        (Some(NextPage), ""),
        (Some(Line(12)), ""),
    ]);
    steps.extend([
        (Some(NextPage), "reader"),
        (Some(Menu), ""),
        (Some(Bookmark), "reader-marked"),
        (Some(Contents), ""),
    ]);
    steps.extend([(Some(Bookmarks), "bookmarks"), (Some(Page), ""), (Some(Menu), ""), (Some(Find), "find-typing")]);
    steps.extend("moscow".chars().map(|key| (Some(Key(key)), "")));
    steps.extend([(Some(Done), "find"), (Some(Line(1)), "found"), (Some(Menu), ""), (Some(TextSize), "larger")]);
    steps.extend([
        (Some(Menu), ""),
        (None, "hold"),
        (Some(Keep), ""),
        (Some(Menu), ""),
        (Some(Home), ""),
        (Some(Open(2)), "telugu"),
    ]);
    steps.extend([(Some(Menu), ""), (Some(TextSize), ""), (Some(Seek), "telugu-menu"), (Some(Menu), "")]);
    steps.extend([(None, "hold"), (Some(Keep), ""), (Some(Menu), ""), (Some(Find), "")]);
    steps.extend("girisam".chars().map(|key| (Some(Key(key)), "")));
    steps.extend([(Some(Done), "find-telugu"), (Some(Page), ""), (Some(Menu), ""), (Some(Home), "home")]);
    steps.extend([(Some(Library), "library"), (Some(Search), ""), (Some(Key('k')), ""), (Some(Key('a')), "")]);
    steps.extend([(Some(Done), "library-found"), (Some(Leave), ""), (Some(Notes), "notes")]);
    steps.extend([(Some(Search), "notes-search"), (Some(Leave), ""), (Some(Home), "")]);
    steps.extend([
        (Some(Library), ""),
        (Some(Articles), "articles"),
        (Some(Tools), "tools"),
        (Some(Storage), "storage"),
        (Some(Tools), ""),
        (Some(Home), ""),
    ]);
    steps.extend([
        (Some(Settings), "settings"),
        (Some(Group(vid::settings::Group::Text)), "settings-text"),
        (Some(Settings), ""),
        (Some(Group(vid::settings::Group::Time)), "settings-time"),
        (Some(Settings), ""),
        (Some(Power), "power"),
        (Some(Close), ""),
        (Some(SleepScreens), "sleep-cover"),
        (Some(SleepScreen(Kind::Pictures)), "sleep-pictures"),
        (Some(SleepScreen(Kind::Page)), "sleep-page"),
        (Some(SleepScreen(Kind::Words)), "sleep-words"),
        (Some(TypeWords), "sleep-typing"),
        (Some(SleepScreens), ""),
    ]);

    let save = |name: &str, pixels: &[u8]| {
        let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
        file.extend_from_slice(pixels);
        std::fs::write(out.join(format!("{name}.pgm")), file)
    };
    for (action, name) in steps {
        let (mut x, mut y) = (300, 420);
        // There may be no word under the finger to highlight.
        let there = app.areas().iter().any(|(_, other)| *other == Action::Keep);
        if action == Some(Action::Keep) && !there {
            continue;
        }
        if let Some(action) = action {
            let area = app.areas().iter().rev().find(|(_, other)| *other == action).map(|(area, _)| *area);
            let area = area.ok_or_else(|| format!("{action:?} is not on the screen before {name:?}"))?;
            (x, y) = (area.x + area.w / 2, area.y + area.h / 2);
            if area.w == 0 {
                // A list: a finger from right to left.
                app.touch(Touch::Down { x: 800, y: 700 }, now);
                (x, y) = (270, 700);
                app.touch(Touch::Up { x, y }, now);
                app.tick(now);
                continue;
            }
            if action == Action::NextPage {
                x = area.right() - 80;
            }
        }
        if action.is_some() || name == "hold" {
            app.touch(Touch::Down { x, y }, now);
            if name == "hold" {
                now += Duration::from_secs(1);
                app.tick(now);
                app.touch(Touch::Move { x: 700, y: 480 }, now);
                (x, y) = (700, 480);
            }
            app.touch(Touch::Up { x, y }, now);
        }
        // Long enough for books to be read and searches to finish.
        let ticks = match name {
            "" => 1,
            "home-new" | "find" | "find-telugu" => 60,
            _ => 5,
        };
        for _ in 0..ticks {
            std::thread::sleep(Duration::from_millis(if ticks == 1 { 0 } else { 20 }));
            now += Duration::from_millis(400);
            app.tick(now);
        }
        if !name.is_empty() {
            save(name, &app.picture().seen())?;
        }
    }
    for kind in Kind::ALL {
        let area = app.areas().iter().find(|(_, other)| *other == SleepScreen(kind)).ok_or("no such row")?.0;
        app.touch(Touch::Down { x: area.x + 60, y: area.y + 50 }, now);
        app.touch(Touch::Up { x: area.x + 60, y: area.y + 50 }, now);
        app.sleep();
        save(&format!("asleep-{kind:?}"), &app.rest().seen())?;
        app.wake();
    }
    for still in [Still::Computer, Still::Restarting, Still::Off, Still::Empty] {
        let (mut canvas, mut text) = (Canvas::new(WIDTH, HEIGHT), Type::new());
        canvas.dark = dark;
        vid::rest::still(&mut Painter::new(&mut canvas, &mut text), still);
        save(&format!("still-{still:?}"), &canvas.seen())?;
    }
    drop(app);
    std::fs::remove_dir_all(data)?;
    Ok(())
}
