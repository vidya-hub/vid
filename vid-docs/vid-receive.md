# Receiving files from a phone or computer

Library, Add books (or Add articles), **Receive**. The Kindle then shows up as "vid Kindle" in
[LocalSend](https://localsend.org) on every phone and computer in the same Wi-Fi. vid only receives.
It is written from LocalSend's [public protocol](https://github.com/localsend/protocol), version 2.

| File | What it does |
|---|---|
| `vid-crates/vid-sync/src/nearby.rs` | Announces the Kindle, takes offers and files |
| `vid-crates/vid/src/receive.rs` | The screen, and what goes where |
| `vid-crates/vid-kindle/src/main.rs`, `door` | The Kindle's firewall |

- **Nothing is written before Accept is tapped.** Then only the files that were named, no longer than was
  said, each with a secret from the Kindle, and only from the device that asked.
- EPUB, PDF, MOBI, FB2, CBZ and TXT go to the books, Markdown and HTML to the articles. Everything else is
  shown in grey and never sent. Folders in a file's name are left out.
- A book that is there is never replaced: the same file is not kept twice, another one of that name
  becomes "name (2)". A file that was cut short is removed.
- The firewall lets others in at port 53317, only from Wi-Fi, and only while the screen is open. A transfer
  that has begun goes on when the reader leaves the screen. Sleep and USB end it.
- The Kindle does not go to sleep by itself meanwhile. After ten quiet minutes the screen goes away.

**The files are not encrypted on their way through the Wi-Fi.** The Kindle tells the app so, and the app
goes by that even if its own encryption is on (LocalSend 1.18.2, `answer_announcement` and
`getProtocolType`). Encryption would need a TLS library, which vid does not have.

**The Kindle announces itself every two seconds and does not listen for others.** So the app has to hear
that: a network that keeps its devices apart (guest Wi-Fi) does not work. Typing the Kindle's address into
the app only works while the app's own encryption is off.

In the log: `nearby: the door is open`, `nearby: announced` (or why not), `nearby: an app has found this Kindle`, `nearby: 2 files, 5120 KB`.
