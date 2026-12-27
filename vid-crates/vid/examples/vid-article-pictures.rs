//! Reads articles from a folder through vid-hub and saves pictures of the
//! screens on the way: `vid-article-pictures <folder of articles> <output folder>`

use std::path::Path;
use std::time::{Duration, Instant};
use vid::app::{App, Setup};
use vid::ui::{Action, HEIGHT, WIDTH};
use vid_hal::touch::Touch;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (folder, out) = (args.next().ok_or("which articles?")?, args.next().ok_or("where to?")?);
    let data = std::env::temp_dir().join(format!("vid-article-pictures-{}", std::process::id()));
    std::fs::create_dir_all(&data)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    std::fs::write(data.join("vid-hub.txt"), listener.local_addr()?.to_string())?;
    let folder = vid_hub::Folder::new(Path::new(&folder))?;
    std::thread::spawn(move || vid_hub::serve(&listener, folder));
    let setup = Setup {
        books: data.join("vid-books"),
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
        light: None,
        charging: false,
        sleep: data.join("vid-sleep"),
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
    use Action::*;
    let mut steps = vec![
        (Library, "library"),
        (Articles, "articles-new"),
        (Tools, "tools"),
        (Storage, "storage"),
        (Tools, "tools"),
        (Library, "library"),
        (Articles, "articles"),
    ];
    for (row, name) in ["first", "second", "third"].into_iter().enumerate() {
        steps.extend([(Article(row), name), (NextPage, "next"), (Menu, "menu"), (Articles, "articles")]);
    }
    steps.extend([(Articles, "articles"), (Article(1), "last")]);
    steps.extend([(NextPage, "end"); 12]);
    steps.extend([(Close, "last"), (Menu, "menu"), (Articles, "articles"), (Search, "typing"), (Leave, "articles")]);
    steps.push((Home, "home"));
    for (action, name) in steps {
        let area = app.areas().iter().rev().find(|(_, other)| *other == action).map(|(area, _)| *area);
        let Some(area) = area else { continue };
        let y = if action == NextPage { HEIGHT - 200 } else { area.y + area.h / 2 };
        let x = if action == NextPage { area.right() - 60 } else { area.x + area.w / 2 };
        app.touch(Touch::Down { x, y }, now);
        app.touch(Touch::Up { x, y }, now);
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(20));
            now += Duration::from_millis(20);
            app.tick(now);
        }
        let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
        file.extend(&app.picture().seen());
        let name = if name == "next" || name == "menu" { format!("{name}-{}", app.doing()) } else { name.into() };
        std::fs::write(Path::new(&out).join(name + ".pgm"), file)?;
    }
    std::fs::remove_dir_all(data)?;
    Ok(())
}
