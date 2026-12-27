# Updates

vid gets new versions of itself from GitHub, over Wi-Fi. The first one with this is **1.0**.

## On the Kindle

**Settings, Updates** shows the version, what is new, and one button. Nothing happens without it: vid does not look for new versions, fetch or start them by itself.

| Button | What it does |
|---|---|
| **Check now** | Asks GitHub whether there is a newer version |
| **Update now** | Fetches it and starts it right after that |
| **Start it now** | Only there if you left the page while it was fetched, so that nobody is disturbed while reading |

Versions 1.0 to 1.0.2 also had a switch, **Automatic**, which was on. 1.0.3 has no such thing any more.

The new vid takes less than a second to start and comes back on the same page. The Kindle itself does not restart.

vid does not fetch anything with less than 20% in the battery, unless it is being charged, or with less than 80 MB of room. Sleep and the USB cable stop it at any moment; tap **Update now** again after that.

## If something is wrong with it

- **It crashes three times, or does not live for 20 seconds before the next start of the Kindle:** the start script brings the version before it back (`vid-kindle.before`). vid then says so in Settings and only takes that version again if you ask for it.
- **It is not from us, or not whole:** it is thrown away. vid runs with all rights on the Kindle, so it takes nothing without the right signature.
- **It is older than the one that runs:** it is never taken, even with a signature.

## What an update can bring

| Over Wi-Fi | Only with the cable, for now |
|---|---|
| Every screen, button, setting and widget | The start script `vid.sh` and its helpers |
| The book engine, and new kinds of files it can read | The start pictures |
| Fonts and languages | The Tailscale program |
| Speed, repairs, sleep, Wi-Fi, light and the screen's refreshes | |
| Changes to how notes and settings are kept | |
| The list of whom to trust on the internet, and the address of the page with updates | |

An update holds the program only, and those on the left are all inside it. It never touches books, articles, notes or settings by itself, and nothing of Amazon's system. It is always the whole program, about 12 MB, also for a small change.

## What's new

The lines in `vid-news.md` are signed with the version and shown in four places: on the Updates page before it is installed and after that, once in a window on Home after the update, and in the notes of the release on GitHub. Six at the most, each up to 85 letters.

## Giving out a new version

```sh
vid-tools/vid-next.sh 1.0.2 "Books open faster" "The clock is right after a long sleep"
```

This writes the version and what is new into `vid-news.md` and commits it. Then:

```sh
vid-tools/vid-rollout.sh
```

gives it to the pipeline on the server and shows what happens there:

1. every test runs, and the program for the Kindle is built;
2. the version is signed, by another service where nothing else runs;
3. it is published on GitHub, fetched again from outside and compared;
4. the README of the public page and its pictures are brought up to date, from `vid-page.md`, the tour in the README and `vid-pictures`. `vid-tools/vid-draw-films.py` makes the films and pictures.

It goes on if the Mac is closed. `vid-rollout.sh log` shows what it did. If the version is out already, it only tests and builds. If a test fails, nothing goes out. With `--try` everything is done with a made-up key and nothing is given out. What passed that is not tested and built again when it is given out.

`vid-tools/vid-release.sh` does the same on the Mac, if that machine cannot.

| Number | Goes up for | Example |
|---|---|---|
| Last | Repairs | 1.0.1 |
| Middle | Something new | 1.1.0 |
| First | Another vid, such as one that needs a new start script | 2.0.0 |

### The pipeline on a server

`vid-tools/vid-rollout.sh setup` puts it there, or a newer one in its place, from `vid-server/vid-pipeline-*`. Where the machine is stays out of the repository: `git config vid.machine` and `git config vid.machine-key`.

| There | What it is |
|---|---|
| `/srv/vid-pipeline/vid.git` | Where the source is pushed to. `main` is given out, `vid-try/...` only tried |
| `vid-pipeline-build.service` | Tests and builds. A user of its own that sees no home folder, with 3.5 processors and 8 GB at the most, after everything else |
| `vid-pipeline-rollout.service` | Signs and publishes. The only one that gets the key and the token |
| `/etc/vid-pipeline` | The key and the token, for root only |
| `/opt/vid-pipeline`, `/var/lib/vid-pipeline` | The tools, and what the build keeps |

It needs two secrets, once. Both commands are for whoever owns them:

| Command | What it puts there |
|---|---|
| `vid-tools/vid-rollout.sh key` | The key that signs updates |
| `vid-tools/vid-rollout.sh token` | Copy it on GitHub and run this: it takes the token from the clipboard, or asks for it. A fine-grained GitHub token for `vidya-hub/vid-updates` only, with Contents: Read and write. It ends after a year at the latest, and a new one takes its place |

Whoever gets into that machine as its owner can then give out updates to every Kindle with vid.

## The files

The page is named in `vid-crates/vid-kindle/src/lib.rs` (`UPDATES`). It has to be public, or nobody without an account could fetch from it. Each version has four files:

| File | What it is |
|---|---|
| `vid-update.txt` | Version, sizes, SHA-256 sums and what is new, with an RSA signature of all of it in the last line |
| `vid-kindle.gz` | The program |
| `vid-source.tar.gz` | The source it was built from. The licence of the book engine (AGPL) asks for that whenever the program is given to others |
| `LICENSE.txt` | That licence |

The Kindle's own `curl` fetches them and its own `openssl` (1.0.2) checks the signature. The code is in `vid-sync/src/update.rs` and `vid/src/update.rs`.

## The key

The secret half is on the Mac, in `~/.config/vid/vid-update-key.pem`, and on the server for the rollout, where only root can read it. vid knows the other half (`vid-update-public.txt`).

- **Keep a copy somewhere safe.** Without it no Kindle takes another update, and each needs the cable once.
- Whoever has it can put any program on every Kindle with vid. It must never be in a file of the repository.
