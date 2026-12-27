# The Library, and adding books and articles

The Library has three parts, Books, Articles and Notes. The bar at the bottom leads to the one that was shown last, also after a restart. Apps holds only tools: Storage, Tailscale and the Terminal.

## Arranging books

The top has two rows:

| Where | What |
|---|---|
| First row | Books, Articles and Notes, search, and a plus for more books or articles |
| Second row, left | The order in words, such as "Last opened". A tap opens one popup for order and filters. Filters are added to the words: "Last opened, Finished, PDF" |
| Second row, right | One joined switch: covers side by side, or one in a line. Black fills the half in use |

The popup:

- **Sort by:** last opened (for articles: unfinished first), date added, A to Z.
- **Show:** all, not started, reading, finished; for articles also those still on the server.
- **Format,** for books: only the formats you have.

A part with only one choice is left out. An empty result has a "Show all" button. Books and articles each remember their order and view. Filters are forgotten when vid starts, so no book seems to be missing.

### Notes

Every highlight, with the book and the chapter it is from. A tap opens the book there. There is no plus, because notes are made while reading: hold a finger on a word.

- **Sort by:** newest first, oldest first, by book. Within a book they come as in the book.
- **Show:** all, or one book, once there are notes in two or more. Seven choices fit on a page of the popup.
- The search looks through the notes of all books.

### Covers without a picture

vid draws a pattern from the title, so a book always gets the same one. Articles get theirs from the site they are from. The code is in `vid/src/motif.rs`.

### What the design is based on

- Readers of [the Kindle's redesign of 2022](https://blog.the-ebook-reader.com/2022/03/25/new-updated-kindle-home-and-library-view-review-video) liked the filters most, and missed pages when the Library became one long list. vid keeps pages.
- **A finger turns the pages:** up or to the left for the next, down or to the right for the one before, one page each time. It happens after 80 pixels, while the finger is still there. The list does not move along with the finger, because the screen needs about 0.6 seconds for a page. This goes for every list: books, articles, notes, folders, Wi-Fi, contents and search results.
- [Kobo](https://help.kobo.com/hc/en-us/articles/360017676993) filters by read and unread, not only by kind.
- A [critique of Apple Books](https://ixd.prattsi.org/2022/09/design-critique-apple-books-desktop-app/) misses a button to add books in the Library, so the plus stays in sight.
- What is being read now is on Home. The Library does not repeat it.

## Searching everything

The glass in all three parts opens the same search. It looks while words are typed: 0.4 seconds after the last letter, without a tap on **Search**. That button, and the small keyboard with an arrow in the corner on the left, only put the keyboard away and do not wait for the pause. A tap on the box brings it back.

A switch with two pictures beside the words, the same as the one for covers and lines, says what is looked for:

| Picture | What it finds |
|---|---|
| A book | Books and articles by title, author or site, under a line for each kind. A tap opens one, and holding a finger on it offers to delete it |
| Lines of a page | English words inside, one book or article after the other: its name with the number of places, the reader's notes in it, and the first two places. The name leads to all places of that book if there are more |

- "Searching…" comes over the list together with a letter, and goes together with the old results when the new ones are there. So the screen changes no more often because of it. While the words of new books are read for the first time it says how far it is.
- The old results stay until the new ones come. Another letter ends a search that is still going on.
- At most 100 places are counted in a book.
- A place opens its page with the words marked. "Back" on the page, or "Results" in its menu, leads to the list again. After more than three pages the search is over, because then the book is being read. A book that was opened by its name has no way back over its page.
- Notes in books that were deleted come first.

**How it keeps up.** Reading the words out of a book takes long, so it is done once. They are kept in `vid-data/vid-cache/<id>-<size>-<time>.words`: each part of the book as it is compared (small letters, no accents), and packed as it is shown. Words in other letters than English are left out, and a book that is mostly in others is given up after a thousand words, to save time. It is still found by its name (`vid-languages.md`). A thread makes the missing files as soon as the search is opened, in between looks through the finished ones, and drops everything for a new search. The code is in `vid/src/everywhere.rs`, `words.rs` and `search.rs`.

| On the Mac, `vid-search-times` | First time | Every search after that | Size of the file |
|---|---|---|---|
| War and Peace | 480 ms | 1 to 2 ms | 4.9 MB |
| Kanyasulkam, in Telugu: given up | 38 ms | less than 0.1 ms | 12 bytes |
| Alice, a scan | 14 ms | less than 1 ms | 33 KB |

The Kindle is about 20 times slower; it has not been measured there. **Make room** in Storage deletes these files, and the next search makes them again.

## Deleting

Hold a finger on a book or an article, and answer the question. More is in [vid-apps.md](vid-apps.md), under Storage.

## The menu of a page

A tap in the middle of a page opens it, and so do the top and the bottom. The left quarter turns back, and the rest turns forward. Links always come first.

## Adding books

The plus opens "Add books".

| Source | What it has | How it is asked |
|---|---|---|
| This Kindle | Books in other folders of the drive | Copied into `vid/vid-books`; the original stays |
| Project Gutenberg | The classics, most in English | Its OPDS list, 25 at a time |
| Telugu Wikisource | 87 finished Telugu books (December 2026) | The whole list at once, searched on the Kindle in English letters |
| Internet Archive | Scans from American, Toronto and European libraries | Its search; the text was read by a machine and has mistakes |

- Books come one after the other, while you read. Sleep ends what is on its way, because a computer may be about to take the drive; tap it again afterwards.
- A book appears in the Library only when it is complete.
- Amazon's own formats (KFX, AZW) are neither shown nor touched.
- `vid/vid-books` over USB still works as before.

Nothing about the reader is sent except the words of a search. Fetching is done by the Kindle's own curl, over HTTPS only. Whom it may trust comes from
`vid-crates/vid-kindle/src/vid-roots.txt`, which is Mozilla's list of 25 September 2026 as curl's makers
publish it (licence MPL 2.0). The Kindle's own list is from years ago and lacks the one that vouches for
Project Gutenberg since then, so Gutenberg could not be reached with it (26 December). The list is part of
the program and has to be renewed now and then. The date is only named as a reason when it may be one.

Lists have no arrows and no page numbers: a finger up or across turns them, and a thin line at the right
says where one is.

**Left out:** Standard Ebooks (its download address answers with a donation page), Open Library (lends, does not give), Gutendex (did not answer in time).

## Adding articles

The plus beside Articles opens "Add articles".

| Source | What happens |
|---|---|
| A web page | You type its address. vid finds the article on the page, keeps it as Markdown and opens it |
| Wikipedia | Search, or the best articles. Text only, without references |
| Your server | Fetches everything saved there that is not on the Kindle yet. A single one is still fetched by a tap on its cover |
| This Kindle | Copies Markdown and HTML files from other folders |

Pictures of web pages and of Wikipedia are not fetched. Pages that need a sign-in, or that only a browser with JavaScript can fill, have no text to keep, and vid says so.

### From a web page to Markdown

Studied first: Mozilla's Readability (Firefox's reading view), Defuddle (Obsidian's web clipper), Turndown and `htmd`. All good ones work in two steps, and so does `vid-sync/src/markdown.rs`. It is written for vid: nothing was copied or installed, and no address is sent to a conversion service.

1. **Find the article.** An `article` element, if the page has a large one. Otherwise paragraphs get points for their length and commas, and the box that holds most points with few links is the article. Menus, comments, share buttons, cookie notices and lists of links go. If hardly anything would be left, the names on that page mean something else, and they stay.
2. **Write it as Markdown.** Headings, lists in lists, quotes, code with its language, tables, bold and italic. Signs in the text that would mean something in Markdown are marked as text.

Tried on eleven real pages, among them blogs, GitHub, MDN, Wikipedia, Wikisource and NASA: a few milliseconds each on the Mac. `vid-convert` in `vid/examples` turns a saved page into Markdown, to look into one that goes wrong.

## Checks

- `vid/tests/library.rs`: everything above through touches, with a pretend curl.
- `vid/tests/sources.rs`: asks the real sites for their lists and three articles; run on request, because sites change.
