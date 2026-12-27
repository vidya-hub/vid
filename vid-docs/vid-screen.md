# How vid uses the screen

E-ink is slow and remembers: a refresh takes 383 ms in black and white and 666 ms in greys, and
leaves a trace of what was there before. This is what vid does about both. The code is in
`vid-crates/vid-kindle/src/panel.rs`.

## Which refresh

| Change | Refresh | Why |
|---|---|---|
| A page, or another screen | REAGL (8) | 16 greys, takes away the traces of the old page, no flash |
| Something small, or much of the black stays | GL16 (5) | Only touches what changed, so nothing that stays is seen to move |
| What follows a finger or a keyboard | DU (1) | Black and white, but quick |
| Smoothing after that | GL16 (5) | When the finger is gone, or 0.9 s after the last key |
| Now and then, on start and on waking | GC16 (2) with a flash | Clears everything |

Traces add up. A page with REAGL counts 25, any other change of the whole screen 100, and smaller
ones their share. At 2,400 the next large change is shown with a flash, so while reading that is
every 96 pages.

REAGL has to be asked for as a full update, with the same mode for the picture before it. It must
not start over an unfinished refresh.

## Dark

Dark in Settings, or the panel from the top. Everything is still drawn black on white. The dots are turned
around while they are copied into the screen's memory, which has to be done for every picture anyway, so
the dark theme draws nothing twice and compares and sharpens exactly as the light one. Covers
and photos are turned around once more when they are drawn, so they look as they should; drawings on white
paper inside books are not, or they would be glaring boxes. In PDFs the whole page is turned around, with
its pictures. The change itself flashes once, because the old theme would be seen through the new one.

The refreshes are others, though. REAGL and GL16 are made for black on white: they bring white back cleanly
and leave black alone, so on black every old letter stayed behind as a ghost (26 December). In the dark vid
uses GL16_INV (11) in place of both, which does it the other way round. Amazon's `eips` of this firmware
knows it as `gl16inv`, and KOReader uses it for its night mode on this generation of Kindle.

**No flash while it is used.** One used to come every eight or nine pages. The panel's own tables show
that it pushes every black dot nearly to white and back, which looks as if the theme changed for a moment.
Only sleeping, waking and changing the theme draw everything anew.

**Two refreshes at once.** The first, DU, is for every dot that becomes black or white and moves them at
once; GL16 lets a quarter of a second pass before it begins with a letter. It is asked for with the pulses
for a screen one step colder, which are about a fifth longer, so that black is black. The second, GL16_INV,
follows as soon as the panel has taken the first and is only for the greys: the edges of letters, and
pictures. The two never touch the same dot, so neither waits for the other.

**No ghosts of letters.** What stayed behind was not the letter but the black dots around it. They were
black before and after, so nothing was done to them, though the letter's edge had made them lighter. Now
the panel is told that they are almost black (level 1 of 15). DU takes note of that and does nothing, as
its table has no pulse for it at any of the 14 temperatures. When the letter goes, the way from almost
black to black is a short push to black, and nothing is seen. That is about 1.2 pulses of 12 ms per dot
in twenty pages. For this, level 1 is never used for a real grey in the dark.

## Not waiting

- Up to four areas are refreshed side by side. A tap only waits if the same place is still busy.
- A new page is always one area, or it would appear in paragraphs.
- The screen memory can be changed as soon as the panel has taken the picture (ioctl `0x40044637`).
  If a Kindle does not know that call, vid waits for the end of each refresh, as before, and says so
  in its log.
- How long the panel takes depends on how warm it is. vid learns it, and writes it to the log.

## Being quick before that

- Covers and shaped lines of text are kept after they are drawn once.
- A touch switches the processor to full speed for four seconds, because it otherwise notices only
  after the work is done. It is back to saving power after that, asleep, and when vid ends.
- vid's drawing and touch threads go before Amazon's programs. A page somebody waits for does too;
  pages prepared in advance go last.
- The program stays in memory, so a tap never waits for parts of it to be read from the drive.

## Amazon's screens

They used to draw over vid. Now `vid.sh` shuts them down before vid starts; see
[vid-system.md](vid-system.md).

## What the log says

- `slow: page took 420 ms, of which vid 12 ms`: the rest is waiting for the panel.
- `the screen needs about 640 ms for a page and 370 ms while typing`
- `another program drew on rows …`: should not happen any more.
- `busiest programs, in hundredths: …`: who else uses the processor, once after each start.
