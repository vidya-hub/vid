# vid

A small, fast reading system for the Kindle Paperwhite 3, written from scratch in Rust. The Kindle starts straight into vid, in place of Amazon's home screen and store.

Finished versions are at [vid-updates](https://github.com/vidya-hub/vid-updates/releases/latest).

<p align="center">
<a href="https://cdn.jsdelivr.net/gh/vidya-hub/vid@2773cdf/vid-docs/vid-pictures/vid-tour.mp4"><img src="vid-docs/vid-pictures/vid-tour.png" width="100%" alt="Watch the tour of vid, a video of 2 minutes with music"></a>
</p>

## What it can do

<!-- tour: vid-tools/vid-news.sh puts this part on the page of the updates too -->
<p>
<img src="vid-docs/vid-pictures/vid-home.png" width="32%" alt="Home with a book and more covers">
<img src="vid-docs/vid-pictures/vid-page.png" width="32%" alt="A page of War and Peace">
<img src="vid-docs/vid-pictures/vid-dark.png" width="32%" alt="The same page in the dark">
</p>

The films show the real vid, running on a computer. The blue dot is a finger touching the screen.

### Home, the way you want it

Hold a finger on Home and move things around. Make them bigger or smaller, add new ones, take others away. If you don't like it, tap **Cancel**, or go back to the usual Home.

You can put there: the book you are reading, your books and articles as covers or a list, one favourite book, the next article, your highlights, the date, and buttons to add new books.

<p>
<img src="vid-docs/vid-pictures/vid-film-home.gif" width="32%" alt="Film: widgets are moved, made smaller and added">
<img src="vid-docs/vid-pictures/vid-home-1.png" width="32%" alt="A Home with covers, articles, buttons and the date">
<img src="vid-docs/vid-pictures/vid-home-2.png" width="32%" alt="Another Home, with the current book and articles">
</p>

### One Library

Books, Articles and Notes are side by side. See them as covers or as a list, sort them, or show only what you haven't finished. A book without a cover gets its own pattern.

<p>
<img src="vid-docs/vid-pictures/vid-film-library.gif" width="32%" alt="Film: covers, a list, sorting and articles">
<img src="vid-docs/vid-pictures/vid-sort.png" width="32%" alt="Sorting by last opened, date added or A to Z">
<img src="vid-docs/vid-pictures/vid-articles.png" width="32%" alt="Saved articles">
</p>

### Search that finds things

Start typing and the results appear. The switch beside the search box chooses where to look: the **names** of books and articles, or the **words inside** all of them. Tap a result to go straight to that page.

<p>
<img src="vid-docs/vid-pictures/vid-film-search.gif" width="32%" alt="Film: a name is found, then a word inside a book">
<img src="vid-docs/vid-pictures/vid-find-names.png" width="32%" alt="Moby Dick found by its first letters">
<img src="vid-docs/vid-pictures/vid-find-words.png" width="32%" alt="Moscow found inside War and Peace">
</p>

### Reading

Tap to turn the page. Pinch for bigger or smaller text. Tap the middle for the light, the text and the chapters. Swipe down from the top for Wi-Fi and the dark theme. PDFs and scanned books can be zoomed.

<p>
<img src="vid-docs/vid-pictures/vid-film-reading.gif" width="32%" alt="Film: turning pages, larger text and the dark theme">
<img src="vid-docs/vid-pictures/vid-menu.png" width="32%" alt="The menu of a page">
<img src="vid-docs/vid-pictures/vid-panel.png" width="32%" alt="The panel from the top">
</p>

### Highlights

Hold a finger on a word and drag. The two little leaves move the start and the end. Every highlight is kept in **Notes**, and a tap there takes you back to the page.

<p>
<img src="vid-docs/vid-pictures/vid-film-notes.gif" width="32%" alt="Film: a sentence is highlighted and found again in Notes">
<img src="vid-docs/vid-pictures/vid-highlight.png" width="32%" alt="A highlight with its two leaves">
<img src="vid-docs/vid-pictures/vid-notes.png" width="32%" alt="The highlight in Notes">
</p>

### Indian languages

Books, articles, titles and lists work in **English, Hindi, Marathi, Sanskrit, Nepali, Bengali, Assamese, Tamil, Telugu, Kannada, Malayalam, Gujarati, Odia, Punjabi, Urdu, Sindhi, Kashmiri, Manipuri** and **Santali**.

For most of them you can type a name in English letters: `kanya` finds కన్యాశుల్కము. Searching the words inside all books at once is for English only.

<p>
<img src="vid-docs/vid-pictures/vid-film-languages.gif" width="32%" alt="Film: a Telugu book is found with English letters and read">
<img src="vid-docs/vid-pictures/vid-india-page.png" width="32%" alt="One page with seven languages">
<img src="vid-docs/vid-pictures/vid-india-library.png" width="32%" alt="Covers in many languages">
</p>

### Send books from your phone

Open **Receive** on the Kindle and send from the free [LocalSend](https://localsend.org) app on a phone or computer in the same Wi-Fi. No cable and no account. Nothing is saved until you tap **Accept**.

vid can also get free books from Project Gutenberg, Telugu Wikisource and the Internet Archive, and save web pages and Wikipedia articles to read later.

<p>
<img src="vid-docs/vid-pictures/vid-film-receive.gif" width="32%" alt="Film: a phone sends a book and an article">
<img src="vid-docs/vid-pictures/vid-offer.png" width="32%" alt="The Kindle asks before it takes anything">
<img src="vid-docs/vid-pictures/vid-add-books.png" width="32%" alt="Everywhere books can come from">
</p>

### Updates over Wi-Fi

New versions come over Wi-Fi, and only when you want them: vid never looks for one or installs it by itself. Tap **Check now**, then **Update now**. The new version starts in less than a second. Every update is signed, and one that keeps crashing is replaced by the version before it.

<p>
<img src="vid-docs/vid-pictures/vid-film-update.gif" width="32%" alt="Film: a new version is found and installed">
<img src="vid-docs/vid-pictures/vid-update.png" width="32%" alt="What a new version brings">
<img src="vid-docs/vid-pictures/vid-news.png" width="32%" alt="After the update, vid says once what is new">
</p>

### And the rest

- **Sleep screen:** the cover of your book, your own pictures, the page you are on, or your own words.
- **Storage:** what takes up space, and buttons to clear it.
- **Tailscale and a terminal** in Apps, for those who want them.
- **Files it opens:** EPUB, PDF, MOBI, FB2, CBZ, TXT, Markdown and HTML.

<p>
<img src="vid-docs/vid-pictures/vid-sleep.png" width="32%" alt="Choosing the sleep screen">
<img src="vid-docs/vid-pictures/vid-storage.png" width="32%" alt="What takes up space">
</p>

<!-- end of the tour -->

## What it runs on

Only a **jailbroken Kindle Paperwhite 3 with firmware 5.16.2.1.1**. The installer refuses any other firmware.

Amazon's kernel, drivers and small services for power, Wi-Fi, USB and light stay in use. Amazon's screens stay on the Kindle but do not start; they are the way back if vid fails. How that works, and every way back: [vid-system.md](vid-docs/vid-system.md).

vid runs with all rights on the Kindle, and changing how a Kindle starts can go wrong. Use it at your own risk.

## Working on it

All of this is for a Mac, from the folder of the project. It needs [rustup](https://rustup.rs), Zig and [cargo-zigbuild](https://github.com/rust-cross/cargo-zigbuild). `rust-toolchain.toml` picks the compiler.

| Step | Command |
|---|---|
| Get the source of the book engine, once | `sh vid-tools/vid-fetch.sh engine` |
| Get the three test books, once | `sh vid-tools/vid-fetch.sh books` |
| Build the engine for the Mac, once | `sh vid-tools/vid-build-pdf.sh mac` |
| Try vid in the browser, at http://localhost:4710 | `sh vid-tools/vid-try.sh` |
| Run every check | `sh vid-tools/vid-test.sh` |
| Build everything for the Kindle into `vid-out` | `sh vid-tools/vid-build.sh` |

`vid-try.sh` runs the real screens at the Kindle's pace, so most changes can be judged without a Kindle.

### On the Kindle

| From `vid-out` | To the Kindle's drive |
|---|---|
| `vid.sh`, `vid-off.sh` | `documents` |
| Everything in `vid`, without `vid-books` | `vid` |

Then eject it and open **vid** in the Kindle's library. **Start by itself** in Settings makes vid start with the Kindle; it is only shown until that is done. After that, new versions come over Wi-Fi when you ask for them. The cable is only needed again if `vid.sh`, its helpers or the start pictures change.

### Giving out a version

```sh
sh vid-tools/vid-next.sh 1.0.3 "What is new, in one line" "And another"
sh vid-tools/vid-rollout.sh
```

The first writes the version down. The second has it tested, built, signed and published on a server of our own. `vid-rollout.sh --try` does the same without publishing. More: [vid-updates.md](vid-docs/vid-updates.md).

## What is where

| Folder | What is in it |
|---|---|
| `vid-crates` | The program, in parts |
| `vid-device` | What runs on the Kindle around it: start script, installer, start pictures |
| `vid-tools` | Building, testing, giving out versions |
| `vid-server` | The services for saved articles and for the pipeline |
| `vid-patches` | Changes to the book engine |
| `vid-fonts` | Fonts, with their licences |
| `vid-docs` | How things work, and why |

The parts in `vid-crates`:

| Part | What it does |
|---|---|
| `vid` | Every screen, drawn from plain data |
| `vid-kindle` | Runs vid on the Kindle: refreshes, touch, sleep, USB |
| `vid-hal` | The hardware |
| `vidpdf` | The book engine, a small safe layer over MuPDF |
| `vid-reader` | Keeps the pages around you drawn and ready |
| `vid-gfx` | Drawing and text |
| `vid-store` | Places, bookmarks, highlights and settings |
| `vid-sync` | Wi-Fi, updates, articles, LocalSend, Tailscale |
| `vid-hub` | Shares a folder of saved articles from your own server |
| `vid-sim` | vid in a browser window |
| `vid-probe`, `vid-read` | First tests of the Kindle and its speed |

## Read more

- [How vid starts, sleeps and recovers](vid-docs/vid-system.md)
- [How it uses the e-ink screen](vid-docs/vid-screen.md)
- [Home and its widgets](vid-docs/vid-home.md), [the Library](vid-docs/vid-library.md), [Apps](vid-docs/vid-apps.md)
- [Languages](vid-docs/vid-languages.md), [receiving files](vid-docs/vid-receive.md), [Wi-Fi](vid-docs/vid-wifi.md)
- [Updates and the pipeline](vid-docs/vid-updates.md), [what is new](vid-docs/vid-news.md)

## Licence

[AGPL 3 or later](LICENSE), because the book engine is based on [MuPDF](https://mupdf.com). The fonts have [their own licences](vid-fonts). The books in the pictures are in the public domain.

The music in the video was made for vid. Its piano is played from the recordings of the [Salamander Grand Piano V3](https://sfzinstruments.github.io/pianos/salamander) by Alexander Holm ([CC BY 3.0](https://creativecommons.org/licenses/by/3.0/), changed in tone), its strings from [VSCO 2 Community Edition](https://versilian-studios.com/vsco-community/) by Versilian Studios (CC0).

vid is not made or supported by Amazon. Kindle is a trademark of Amazon.
