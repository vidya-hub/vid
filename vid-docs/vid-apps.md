# Apps

**Apps** in the bar at the bottom holds the tools: Storage, Tailscale and Terminal. Articles are in the [Library](vid-library.md), beside the books.

## Rules for everything in Apps

- What is switched off starts no thread and uses no memory.
- Nothing runs on the thread that handles touch. A tap is answered at once, and the work happens in the background.
- One refresh per change. No clocks, spinners or lists that redraw themselves.

## Articles from your own server

`vid-hub <folder> [address]` serves a plain folder of `.md`, `.html` and `.htm` files with their pictures. vid asks it for the list and for one article at a time, and keeps what it fetched, so it opens without Wi-Fi the next time.

- It listens only on its own computer unless you give another address. **It has no login, so it belongs on a private network only.**
- It sends the newest 500 articles, each up to 10 MB, and nothing outside the folder.
- Web pages are cleaned on the server: menus, scripts and styles are dropped.
- On the Kindle, `vid-hub.txt` in the `vid` folder holds the server's address, for example `http://100.64.0.7:4780`. It can also be typed under Apps, Tailscale.
- Files copied into `vid-articles` over USB are listed too, without any server.
- If the server has a newer version, a tap fetches it, unless the article has highlights: then your copy stays as it is.
- Large pictures are sent as they are, not made smaller.

`vid-server/vid-hub.service` runs it with systemd as a user that owns nothing. Put your own address in it. To try it on a computer: `sh vid-tools/vid-try.sh [books folder] [articles folder]`, then http://localhost:4710.

## Tailscale

It lets the Kindle reach your server from anywhere without opening the server to the internet. Version 1.106.6 works on this Kindle. Go, which it is written in, officially needs a newer Linux than the Kindle's 3.0.35, so a later version may not work: try each one first.

- Amazon's kernel has no tunnel module, so Tailscale runs as an ordinary program with a door at `localhost:1055`, and vid sends its requests there.
- Everything is done on the Kindle, under Apps, Tailscale: the switch, the key and the server's address. A key in `vid/vid-tailscale-key.txt` works as well, and is deleted once it has.
- vid starts it when it fetches something, and ends it 45 seconds after the last use, when the Kindle sleeps, when a computer takes the drive, and when vid closes.
- If the server's address is a Tailscale one (100.64 to 100.127, or a name ending in `.ts.net`), vid goes through Tailscale by itself.
- The key is handed over in a file in memory that only the system can read, and that file is removed at once. It is never written to the log. What Tailscale remembers is in `/var/local/vid-tailscale`, not on the USB drive.
- "Remove the key" needs two taps. If the Kindle is lost, remove it on Tailscale's admin page.
- Nothing in your network may call the Kindle (`--shields-up`), and Tailscale's SSH is never switched on: it would open a login with all rights.
- Use a key that works once, ends soon and has a tag. `vid-tailscale-rule.hujson` is an example of rules that let the Kindle reach `vid-hub` and nothing else.

| Measured on the Kindle | |
|---|---|
| Starts, and answers after | 1.7 to 2.5 s |
| Memory in use, not signed in | 14 MB |
| Work while idle | 0.03 s in 10 s |
| Stops | Within 2 s |

## Storage

What takes up space on the Kindle's own drive, and a list, "Make room":

| Line | What happens |
|---|---|
| What vid can make again | Page counts, the words kept for the search, and old covers. Deleted at once. Covers in use stay, because they are only made when a book is new |
| Finished articles | All that were read to the end and have no highlights, after one question |
| The three largest books or articles | One at a time, after a question |

Any other book or article is deleted by holding a finger on it in the Library. The question gives its size, and says if highlights are kept or if the server still has the article. A book added again finds its place and its highlights.

The code is in `vid/src/storage.rs`. `remove` takes only a file inside vid's own folder of books or of articles, and refuses links and every path that leads outside.

## Terminal

One command at a time, with the shell that is already on the Kindle.

- A command runs as user 4780, which nothing else on the Kindle uses, with at most 128 MB of memory, 10 minutes of the processor and 64 processes. If it cannot be given that user, it does not start. The limits themselves have not been tried on the Kindle.
- **`vid.db` and the books are on the drive, where such a command can delete them.** The screen says so.
- Nothing runs until something is typed on the Kindle, and there is no other way in: not over the network and not from `vid-hub`.
- **Stop** asks a command to end, and after two seconds ends it and everything it started by force. The same happens on leaving the screen, on sleep and when a computer takes the drive.
- `cd` is kept from one command to the next. "Earlier" brings back the last commands. A tap on the output shows all of it without the keyboard.
- Programs that redraw all the time, such as `top`, are not for this screen.

The code is in `vid/src/terminal.rs` and `vid-hal/src/shell.rs`.
