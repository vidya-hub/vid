# Arranging Home

The bar at the bottom always leads to **Home, Library, Apps** and **Settings**, and marks where you are. It is the same on all of them and cannot be moved. It is only away while you read, type or look at something inside Apps.

Above it, Home is a grid of 4 columns and 5 rows. Everything on it is a widget that covers one or more cells and draws itself to fit them.

- **Start:** hold a finger on anything on Home, or pinch Home together with two fingers. **Home in Settings** does the same.
- **Move:** drag a widget. The thick dotted box shows where it will land, and thin ones show where others move to make room. If there is no room, everything goes back.
- **Resize:** tap a widget and pull the dot at its corner, a cell at a time.
- **Remove:** tap a widget, then its **×**.
- **Add:** tap **+** for the library, which shows each widget with your own books and articles in it.
- **Undo:** the arrow appears once you have changed something, and goes back one change at a time, up to 50.
- **Save** or **Cancel:** what you arrange is a draft. Home changes only when you tap **Save**. **Cancel** asks first if you have changed something.
- **Reset:** tap **+**, then **Reset Home** for the usual Home. You can undo it, and it only counts once you save.

If vid stops while you are arranging, Home is as you last saved it.

| Shelf in the library | Widgets |
|---|---|
| Widgets | Add books and articles, current book, books as covers or a list, next article, articles as covers or a list, highlights and date |
| Books | Any one book, to keep in sight |
| Articles | Any one article that is on the Kindle |

**Add books and articles** is one tile with an icon for each source. One row high it has Receive, Web page, Folders and Free books; from about eight cells on it has all of them: your server, Gutenberg, Wikisource, the Internet Archive and Wikipedia too. What it opens leads back to Home. `vid-crates/vid/src/add.rs` draws it.

On a full Home, a new widget gets its room from the largest one, which becomes a row or a column smaller. **Undo** takes both back.

Widgets with more than fits show dots at the bottom, one for each page, and the full one is the page that is shown. More pages than there is room for dots (24 at the most) get a small bar, whose dark part moves along. Push the widget left or right, or up or down, to see the next page. It moves a page at a time, because e-ink would smear anything that glides.

## How it stays quick

- A widget only draws what is already on the Kindle.
- Turning a widget's page draws that widget alone.
- While something is dragged, only the dotted boxes are drawn, and only when they reach another cell.

The arrangement is one file, `vid/vid-data/vid-home.json`.

# Pinching a page

- **Books and articles with text that flows:** spread two fingers for larger text, or bring them together for smaller. A box shows the size while you do.
- **PDFs and scans:** the page itself gets larger, up to 400%, and is drawn again sharp. Drag it to see other parts. Following pages stay as large until you pinch them back.
