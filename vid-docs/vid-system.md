# vid as the Kindle's system

vid can be started from the library, or start by itself with the Kindle. Both work on the Kindle. **Twenty
restarts in a row and the ways back have only been tried on a computer so far, not on the Kindle.**

## What runs

Amazon's kernel, drivers and small services for power, Wi-Fi, USB and light stay. Its screens (home
screen, clock bar, keyboard, store) are shut down by `vid-device/vid.sh` before vid starts, with
`stop lab126_gui` and `stop x`. No file of Amazon's is changed. **A restart brings its screens back**,
and the vid icon in the library starts vid again.

Amazon's home screen (its program is called KPPMainApp) crashes whenever it is told to stop. Amazon's
crash reporter then held everything up for about 20 seconds and put a report of 3 MB into the library,
so `vid.sh` stops it first (`stop stackdumpd`). It comes back with a restart too.

`vid.sh` runs from a copy in memory (`/tmp/vid.sh`), so a computer can have the drive. vid tells it
what to do by the number it ends with:

| Number | Meaning | What follows |
|---|---|---|
| 10 | A computer takes the drive | Waits until the drive is back, then vid goes on in the open book |
| 11, 12 | Restart, turn off | The Kindle does |
| 13 | An update is in the place of this program | It starts at once |
| 0 | The system told it to stop | Nothing, or vid starts again if the system goes on after all |
| other | It failed | Starts again in the open book; the second time on Home; after the third the Kindle restarts |

## Starting by itself

Settings, Start by itself, which is only there until it was done. It runs `vid/vid-install.sh on`, which puts one small file, `vid.conf`, into
`/etc/upstart`. That is the only thing vid ever writes to Amazon's system. It needs half a battery, the
system this was made for (5.16.2.1.1), and room; it is written under another name, compared and then
renamed, and taken away again if the Kindle does not understand it.

Amazon's start-up runs as always up to its screens, which are the job `x` and everything after it. `x`
waits for the job in `vid.conf` to end, and that runs `vid.sh boot`. **If vid ends or was never there,
Amazon's screens simply start.** [Inkwell](https://github.com/pragyaangaur/Inkwell) holds back a job the same way on this model.

Ways back, each tried by `vid-tools/vid-test-boot.sh` on a pretend Kindle:

| What happens | What the Kindle does |
|---|---|
| vid hung or the power failed within 20 seconds of the last start | Amazon's screens, until vid has run well from their library |
| vid stops three times in a row | Restarts with Amazon's screens, this once |
| Either of these with a version that has never run well | The version before it comes back (`vid-kindle.before`), the new one is kept as `vid-kindle.bad` |
| An empty file `vid-off.txt` at the top of the drive | Amazon's screens for as long as it is there |
| `vid.sh` is missing | Amazon's screens |
| The cable is in, and a computer takes the drive | vid says so and waits until the Kindle is unplugged. This is no mistake |
| “vid: do not start by itself” in Amazon's library | The file is taken away |

Holding the power button for 40 seconds restarts the Kindle whatever it does.

Notes in `/var/local/vid`: `on`, `starting` (the program started last, until it has run for 20 seconds or
ended as it should), `good` (the program that has), `amazon` (the next start is for Amazon's screens),
`vid.sh` and `late` (for a start while a computer has the drive), `boot` (copies of the pictures) and
`picture` (the first picture of the start is vid's), `theirs` (the one that was there before).

What Amazon's screens did at the start and `vid.sh` now does for them: turn the light on (`flStartup`),
and tell everybody `FrameworkStarted` ten seconds after vid is up. Without that the drive service never
lends the drive to a computer.

**With the cable in while it starts**, the drive service does not wait for that: on 2026-12-25 the Mac had
the drive 25 seconds after the restart began, just as vid was to be started from it. The three tries that
failed were counted as crashes. Now `vid.sh` asks the drive service first, waits, and never counts a stop
as a mistake if the drive is gone. `vid.conf` takes the copy of `vid.sh` in `/var/local/vid` then. What
happened meanwhile is kept there in `late`, and written to the log when the drive is back.

### The picture

Amazon's start-up draws the first picture itself, long before vid can run (`f_display` in
`/etc/upstart/functions`). It takes `/var/local/eink/images/splash.png` if there is one, and its own
picture otherwise. So vid puts its picture there. **No file of Amazon's is changed or removed**, and
nothing is written to the system partition.

**The danger:** if that picture could not be drawn, Amazon's start-up would stop there, and neither vid
nor Amazon's screens would come. So `vid.sh` puts it there only after `eips -f -g`, the command the
start-up uses, has just drawn the same file on this Kindle without a mistake. It is written under another
name, compared and renamed.

**Amazon uses that folder too.** When a language is chosen, `langpicker` makes pictures with words in that
language in `/var/local/blanket/low_level_screens/images`, and `install_boot_images` turns
`/var/local/eink/images` into a link to them. The first version of `vid.sh` left a picture that was there
alone and did not say so, and the Kindle most likely went on starting with Amazon's because of that (25
December). Now that one is kept in `/var/local/vid/theirs`, and comes back when Start by itself is
turned off. The other pictures in the folder stay as they are.

- The first start after the copy still shows Amazon's picture, and vid's after it. Then only vid's.
- vid also draws it itself at every start, as soon as `vid.sh` runs. A version that trusted the start-up
  to have shown it left Amazon's on the screen until Home came (26 December).
- The log says `from now on the Kindle starts with vid's picture` once, and `drew vid's picture for the
  start` each time. If a step does not work, it says which, and what is in the folder.
- Turning Start by itself off takes the picture away.

**The very first picture is another one.** With the file in place Amazon's tree was still seen at every
restart. What `vid-look.sh` saved on 26 December shows why: the small system inside the kernel
(`recovery-util`) draws `/mnt/wfm/images/splash.raw.gz` a few seconds after the Kindle is turned on, about ten
seconds before the picture above. `/mnt/wfm` is a small file system of its own, 4096 × 7233 bytes into the flash
memory, that also has the screen's tables. **Never mount it with Amazon's `wfm_mount`: that formats it when
mounting fails.**

`vid-device/vid-first.sh` puts vid's picture there without mounting it. It writes over the 54 sectors of that one
file with a file of exactly the same size (`vid-draw-first.py` makes it), so names, sizes and tables stay. It only
writes if the battery has 50%, nobody uses that file system, the file is where it was, and its bytes are Amazon's or
vid's own. Amazon's are kept in `/var/local/vid/theirs-first`. What was written is read back from the flash memory,
and the old picture is put back if it differs; then it is not tried again (`first-failed`). `vid.sh` runs it once, 25
seconds after vid has started by itself, and the picture shows from the next start on. Turning Start by itself off
puts Amazon's back.

If that file were damaged, the start would go on: the program asks for its size, unpacks at most one screen from it,
and only writes a line into the log if that fails (`0xb228` in `recovery-util`).

If Amazon's language program makes its pictures anew, its picture comes back in another place, and `vid-first.sh`
says "it is not where it was" and leaves it alone.

`vid-tools/vid-draw-boot.sh 1` draws the pictures into `vid-device/vid-boot`: only the name with its leaf,
and a small OS below it. 2 and 3 are other designs.

### New versions

**A new version** comes over Wi-Fi, see [vid-updates.md](vid-updates.md). With the cable it is copied with the old one kept: `vid-kindle` becomes `vid-kindle.before` first.

### Amazon's updates

`otaupd` and `otav3` start with Amazon's small services, so they run without its screens too, and an
update could put Amazon's system over vid. `vid.sh` stops both as long as vid runs, and writes into the
log whether they are off. No file of Amazon's is changed: a restart starts them for the few seconds
until vid is there, and they stay on if Amazon's screens are opened. Seen on the Kindle on 26 December: "Amazon's updates are off".

### Amazon's store and reports

`vid.sh` also stops what only serves the store or sends reports: `todo`, `tmd`, `phd`, `perfd`, `stackdumpd`,
`rcm` and `archive`. It does so twice, because some start late, and then writes into the log which still run.
From the saved copy of the system: neither the power, Wi-Fi, drive nor clock programs mention them. `powerd` does
mention `appmgrd` and `dynconfig`, so these stay, and `dpmd` stays because it is not clear what it is for.
An empty `vid/vid-keep.txt` on the drive leaves them all running (not the updates).

`vid/vid-starts.txt` gets a line at every start: when, how long after power on, and the battery.

## Sleeping and waking

- Amazon's power service decides: a press of the button, or ten minutes without a touch. vid draws
  the sleep screen when it hears of it, and the same page again on waking.
- That service ignores the button until Amazon's home screen says that it has started, and the part
  that draws the start picture says that the picture is gone. Both are shut down, so `vid.sh` gives
  these two answers in their place (`frameworkStarted` of `com.lab126.kaf`, `load` of
  `com.lab126.blanket`), with the Kindle's own `lua`. Without them the Kindle never slept and its
  light stayed on (first try, 25 December).
- Holding the button for a second opens Sleep, Restart, Turn off. The same is in Settings, Power. The
  Kindle is kept awake while the menu is open, which is 30 seconds at the most.
- Sleep from the menu "presses" the button for the reader. The service does not listen for two
  seconds after a real press, so vid asks up to three times.
- The service turns the Kindle off when the battery is empty. vid warns at 10% and 5%.

## The sleep screen

Settings, Sleep screen: the front of the last book, your pictures, the page you are on, or your own
words. Pictures (JPG or PNG) go into `vid/vid-sleep` on the drive. They fill the screen; what does not
fit is left out at two sides, and very wide ones are shown whole. The picture for the next time is
made in the background five seconds after a book is opened, so going to sleep does not wait for it.

## The clock

Nobody has to set it.

- **The time zone** is the one the Kindle's own `date +%z` answers with: at the start, after waking and
  when Wi-Fi connects. Before, vid worked it out itself, or used one that was once chosen in Settings, and
  showed another time than the Kindle had. That old choice no longer counts.
- **The time** is checked over Wi-Fi with Amazon's `updatetime`, which asks Amazon's time servers and sets
  both clocks of the Kindle, once a day at the most. vid starts it when Wi-Fi connects after the start or
  after waking, and every six hours. Without Wi-Fi the Kindle's own clock goes on.
- Settings, Time says "automatic". − and + choose another one, which stays. Back at the Kindle's own
  zone it is automatic again.
- The log says what the zone is, and by how much the clock was wrong.

## What the log says

- `news: …`: everything the services report, with `readyToSuspend`, `suspending`, `resuming` and
  `wakeupFromSuspend` for the deepest sleep. If `suspending` never comes, the battery will not last.
- `the power button is held`
- `asleep, sleep screen after … ms` and `awake, page back after … ms`
- `the Kindle does not go to sleep`: it was asked three times.
- From `vid.sh`: `the power service has its answers`, or `the power button will not work: …`,
  `a computer gets the drive`, `the drive is back`, `ended with …`

## Not known until it is tried on the Kindle

- The start picture: Amazon's own `f_display` chose vid's file on the Mac, but with a pretend `eips`.
- How USB, Wi-Fi and the light behave when Amazon's screens have never run since the start.
- Whether the power service reaches its deepest sleep without Amazon's screens. KOReader relies on it.
- Whether a long press is reported before the service acts on it. If not, the menu is in Settings.
- Whether vid lets go of the drive quickly enough for the computer.
