//! `vid-hub <folder of articles> [address]`, for example
//! `vid-hub ~/articles 100.64.0.7:4780`.
//!
//! Without an address only this computer can ask. Use the address this computer
//! has on Tailscale, not `0.0.0.0`, which would also let the open internet in.

const USAGE: &str = "usage: vid-hub <folder of articles> [address]";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let folder = args.next().ok_or(USAGE)?;
    let address = args.next().map_or(Ok("127.0.0.1:4780".to_owned()), |address| address.into_string());
    let address = address.map_err(|_| "the address makes no sense")?;
    let address = if address.contains(':') { address } else { format!("{address}:4780") };
    let folder = vid_hub::Folder::new(folder.as_ref())?;
    let listener = std::net::TcpListener::bind(&address)?;
    let at = listener.local_addr()?;
    let count = vid_sync::read_list(&folder.list()).map_or(0, |articles| articles.len());
    println!("vid-hub: {} articles at http://{at}", count);
    if at.ip().is_unspecified() {
        println!("vid-hub: WARNING, every network this computer is on can read them");
    }
    vid_hub::serve(&listener, folder);
    Ok(())
}
