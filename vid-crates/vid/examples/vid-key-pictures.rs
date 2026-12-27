//! Pictures of the Tailscale screens, drawn from made-up data:
//! `vid-key-pictures <output folder>`

use vid::screens::{Tail, message, server_address, tailscale, tailscale_key};
use vid::ui::{Action, HEIGHT, Painter, WIDTH};
use vid_gfx::{Canvas, Type};

fn main() -> std::io::Result<()> {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("where to?"));
    let mut text = Type::new();
    let mut draw = |name: &str, what: &dyn Fn(&mut Painter)| {
        let mut canvas = Canvas::new(WIDTH, HEIGHT);
        what(&mut Painter::new(&mut canvas, &mut text));
        let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
        file.extend(&canvas.pixels);
        std::fs::write(out.join(format!("{name}.pgm")), file)
    };
    let tail = |address, busy, said, file| Tail {
        installed: true,
        address,
        on: said != "Off",
        server: Some("100.64.0.7:4780"),
        busy,
        said: if said == "Off" { "" } else { said },
        file,
        sure: false,
    };
    draw("key-out", &|p| tailscale(p, &tail(None, None, "", false)))?;
    draw("key-file", &|p| tailscale(p, &tail(None, None, "", true)))?;
    draw("key-in", &|p| {
        tailscale(p, &tail(Some("100.64.0.9"), None, "Your server answers. It has 5 articles.", false));
    })?;
    draw("key-off", &|p| tailscale(p, &tail(Some("100.64.0.9"), None, "Off", false)))?;
    draw("key-server", &|p| server_address(p, "100.64.0.7", ""))?;
    let key = "tskey-auth-kNotReal1CNTRL-IlO0oSB8pretendKEYonly";
    draw("key-typing", &|p| tailscale_key(p, key, key.len(), false, ""))?;
    let said = "Tailscale did not accept this key. It may be mistyped, used before or expired.";
    draw("key-wrong", &|p| tailscale_key(p, key, 20, true, said))?;
    draw("key-message", &|p| message(p, "Done", &[("OK", Action::Close)]))
}
