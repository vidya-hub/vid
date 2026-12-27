#!/usr/bin/env python3
"""Makes the short films and the pictures people see on GitHub, for each thing vid can do:
    vid-draw-films.py <the built example vid-films> <empty folder to work in> [films...]
vid itself runs in them, on this computer. The blue dot is a finger, and only there while it
touches the screen. The screen changes as slowly as the Kindle's does. Needs Pillow and ffmpeg."""
import json
import random
import shutil
import subprocess
import sys
import zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from PIL import Image, ImageChops, ImageDraw

root = Path(__file__).resolve().parent.parent
FILMS = ["home", "library", "search", "reading", "notes", "languages", "receive", "update"]
STILLS = ["still-more", "still-home-1", "still-home-2", "still-india", "still-news"]
# What the pictures are cut from: something a film kept on its way, or a still.
PICTURES = {
    "home": "still-more/home", "page": "reading/page", "dark": "reading/dark", "menu": "reading/menu",
    "home-1": "still-home-1/home", "home-2": "still-home-2/home",
    "articles": "still-more/articles", "sort": "library/sort",
    "find-names": "search/find-names", "find-words": "search/find-words",
    "highlight": "notes/highlight", "notes": "notes/notes",
    "india-page": "still-india/india-page", "india-library": "still-india/india-library",
    "add-books": "still-more/add-books", "offer": "receive/offer",
    "update": "update/found", "news": "still-news/news",
    "panel": "still-more/panel", "sleep": "still-more/sleep", "storage": "still-more/storage",
}
WIDE, RATE, EDGE = 400, 12.5, 2
BLUE = (30, 110, 245)
HIGH = WIDE * 1448 // 1072
SHOWN = root / "vid-docs/vid-pictures"
SCALE = WIDE / 1072

# Old enough to belong to everybody. Only their beginnings, for the covers in the Library.
BOOKS = [
    ("Pride and Prejudice", "Jane Austen", "It is a truth universally acknowledged, that a single man in possession of a good fortune, must be in want of a wife."),
    ("The Time Machine", "H. G. Wells", "The Time Traveller (for so it will be convenient to speak of him) was expounding a recondite matter to us."),
    ("Moby Dick", "Herman Melville", "Call me Ishmael."),
    ("Gitanjali", "Rabindranath Tagore", "Thou hast made me endless, such is thy pleasure."),
    ("A Tale of Two Cities", "Charles Dickens", "It was the best of times, it was the worst of times."),
]
ARTICLES = {
    "Why paper feels calm": "A page does not ask for anything. It stays where it is, and waits until you are done with it.",
    "A garden in winter": "Nothing seems to happen in a garden in January. Below the ground, most of the year is being decided.",
    "Notes on slow software": "Most waiting is not caused by hard work. It is caused by work that nobody needed.",
    "The last tram": "It left at ten past twelve, always with the same driver, and almost never with more than three of us.",
    "Bread": "Flour, water, salt and a night of patience. The recipe is short because the waiting is long.",
}


def epub(path, title, author, words, heavy=0):
    page = '<html xmlns="http://www.w3.org/1999/xhtml"><head><title>{0}</title></head><body><h1>{0}</h1><p>{1}</p></body></html>'
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("mimetype", "application/epub+zip")
        z.writestr("META-INF/container.xml", '<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="b.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
        z.writestr("b.opf", f'<package xmlns="http://www.idpf.org/2007/opf" version="2.0" unique-identifier="i"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{title}</dc:title><dc:creator>{author}</dc:creator><dc:language>en</dc:language><dc:identifier id="i">{title}</dc:identifier></metadata><manifest><item id="p" href="p.html" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="p"/></spine></package>')
        z.writestr("p.html", page.format(title, words))
        if heavy:
            z.writestr("rest.bin", random.Random(1).randbytes(heavy))


def kindle(folder):
    """A Kindle's drive, with something to read on it."""
    shutil.rmtree(folder, ignore_errors=True)
    for part in ["books", "articles"]:
        (folder / part).mkdir(parents=True)
    for file in (root / "vid-testbooks").glob("*.*"):
        shutil.copyfile(file, folder / "books" / file.name)
    for title, author, words in BOOKS:
        if title != "The Time Machine":
            epub(folder / "books" / f"{title}.epub", title, author, words)
    epub(folder / "to-send.epub", *BOOKS[1], heavy=2_400_000)
    (folder / "to-send.md").write_text("# A walk in Hyderabad\n\nThe lanes behind Charminar wake up slowly. First the tea, then the shutters, then everybody at once.\n")
    for title, words in ARTICLES.items():
        (folder / "articles" / f"{title}.md").write_text(f"# {title}\n\n" + f"{words}\n\n" * 12)


# How it looks in one place each. See vid-crates/vid/tests/home.rs.
HOMES = {
    "still-home-1": [("books", "", 0, 0, 4, 2), ("next", "", 0, 2, 2, 2), ("article-list", "", 2, 2, 2, 2), ("add", "", 0, 4, 2, 1), ("day", "", 2, 4, 2, 1)],
    "still-home-2": [("book", "", 0, 0, 4, 2), ("articles", "", 0, 2, 4, 2), ("book-list", "", 0, 4, 2, 1), ("day", "", 2, 4, 2, 1)],
}
# The lines vid-crates/vidpdf/tests/indian.rs looks at.
LINES = [
    ("Hindi", "hi", "क्षितिज पर सूर्य. विद्यार्थियों के लिए नई पुस्तकें"),
    ("Marathi", "mr", "सकाळी पाऊस पडत होता. आजीने गोष्ट सांगितली"),
    ("Bengali", "bn", "সকালে সূর্য উঠল. বিদ্যালয়ের ছাত্রছাত্রীরা বই পড়ছিল"),
    ("Tamil", "ta", "காலையில் சூரியன் உதித்தது. மாணவர்கள் நூலகத்தில்"),
    ("Telugu", "te", "ఉదయం సూర్యుడు ఉదయించాడు. విద్యార్థులు పుస్తకాలు"),
    ("Kannada", "kn", "ಬೆಳಿಗ್ಗೆ ಸೂರ್ಯ ಉದಯಿಸಿದನು. ವಿದ್ಯಾರ್ಥಿಗಳು ಪುಸ್ತಕಗಳನ್ನು"),
    ("Malayalam", "ml", "രാവിലെ സൂര്യൻ ഉദിച്ചു. വിദ്യാർത്ഥികൾ പുസ്തകങ്ങൾ"),
    ("Gujarati", "gu", "સવારે સૂર્ય ઊગ્યો. વિદ્યાર્થીઓ પુસ્તકાલયમાં"),
    ("Punjabi", "pa", "ਸਵੇਰੇ ਸੂਰਜ ਚੜ੍ਹਿਆ. ਵਿਦਿਆਰਥੀ ਕਿਤਾਬਾਂ ਪੜ੍ਹ ਰਹੇ"),
    ("Odia", "or", "ସକାଳେ ସୂର୍ଯ୍ୟ ଉଦୟ ହେଲା. ବିଦ୍ୟାର୍ଥୀମାନେ ପୁସ୍ତକାଳୟରେ"),
    ("Urdu", "ur", "صبح سورج نکلا. طالب علم کتابیں پڑھ رہے تھے"),
]
NAMES = ["हिन्दी कहानी", "বাংলা গল্প", "தமிழ்க் கதை", "తెలుగు కథ", "ಕನ್ನಡ ಕಥೆ", "മലയാളം കഥ", "ગુજરાતી વાર્તા", "ਪੰਜਾਬੀ ਕਹਾਣੀ", "اردو کہانی"]


def special(name, folder):
    """What only one film or picture needs."""
    if name == "search":
        # A scan whose words a machine has read finds odd things.
        (folder / "books/alice-scan.pdf").unlink()
    if name in HOMES:
        (folder / "only-home").touch()
        (folder / "data").mkdir()
        keys = ["show", "of", "column", "row", "columns", "rows"]
        (folder / "data/vid-home.json").write_text(json.dumps({"vid": 1, "widgets": [dict(zip(keys, part)) for part in HOMES[name]]}))
    if name == "still-news":
        (folder / "news").touch()
    if name == "still-india":
        (folder / "india").touch()
        for part in ["books", "articles"]:
            shutil.rmtree(folder / part)
            (folder / part).mkdir()
        for title, line in zip(NAMES, LINES):
            (folder / "books" / f"{title}.txt").write_text(f"{line[2]}\n")
        lines = "".join(f'<p lang="{code}"><small>{name}</small><br/>{line}</p>' for name, code, line in LINES)
        (folder / "articles/Eleven languages.html").write_text(f'<html><head><meta charset="utf-8"/><title>Eleven languages</title></head><body>{lines}</body></html>')


def finger(image, x, y, gone=0.0):
    """Where a finger touches the screen. After it has left, a ring grows and fades."""
    size, left = (46 + 34 * gone) * SCALE, 1 - gone
    at = [x * SCALE - size, y * SCALE - size, x * SCALE + size, y * SCALE + size]
    mask = Image.new("L", image.size, 0)
    ImageDraw.Draw(mask).ellipse(at, fill=0 if gone else 140, outline=int(255 * left), width=3)
    image.paste(BLUE, mask=mask)


def touches(said):
    """Every touch: when it began, when it ended, and where its fingers were."""
    all, now = [], None
    for what, ms, *where in said:
        ms, where = int(ms), [int(part) for part in where]
        if what == "pinch":
            x, y, apart = where
            across, down = int(apart * 0.47), int(apart * 0.17)
            fingers = [(x - across, y + down), (x + across, y - down)]
        elif what == "finger":
            fingers = [(where[0], where[1])]
        elif what != "gone":
            continue
        if now is None:
            now = {"from": ms, "points": []}
        now["to"] = ms
        if what != "gone":
            now["points"].append((ms, fingers))
        if what == "gone" or what == "finger" and not where[2]:
            all.append(now)
            now = None
    return all


def framed(image):
    whole = Image.new(image.mode, (image.width + 2 * EDGE, image.height + 2 * EDGE), 165 if image.mode == "L" else (165, 165, 165))
    whole.paste(image, (EDGE, EDGE))
    return whole


def pictures(work):
    for name, source in PICTURES.items():
        screen = Image.open(work / f"{source}.pgm").convert("L").resize((536, 724), Image.LANCZOS)
        framed(screen).quantize(24).save(SHOWN / f"vid-{name}.png", optimize=True)


def cut(name, work):
    """From what was seen to a film."""
    said = [line.split() for line in (work / name / "film.txt").read_text().splitlines()]
    end = next(int(line[1]) for line in said if line[0] == "end")
    screens, shown, last = {}, [], None
    for line in said:
        if line[0] != "picture":
            continue
        screen = Image.open(work / name / f"{int(line[2]):04}.pgm").convert("L")
        if name == "receive":
            hide(screen, Image.open(work / name / "0002.pgm").convert("L"))
        # A page takes the panel longer than what follows a finger.
        change = 255 if last is None else ImageChops.difference(screen, last).resize((67, 90)).point(lambda v: 255 * (v > 8)).histogram()[255] / 6030
        late = 0 if last is None else 80 if line[3] == "1" else 200 if change < 0.12 else 400
        last = screen
        shown.append((int(line[1]) + late, screen.resize((WIDE, HIGH), Image.LANCZOS)))
    frames = work / name / "frames"
    shutil.rmtree(frames, ignore_errors=True)
    frames.mkdir()
    hands = touches(said)
    for number in range(int(end / 1000 * RATE)):
        # What there is at the end of this frame. A touch is there for three frames at least.
        ms = (number + 1) * 1000 / RATE
        image = [screen for at, screen in shown if at <= ms][-1:] or [shown[0][1]]
        image = image[0].convert("RGB")
        for hand in hands:
            seen = max(hand["to"], hand["from"] + 240)
            if hand["from"] < ms and ms <= seen + 160:
                for x, y in [at for when, at in hand["points"] if when <= ms][-1]:
                    finger(image, x, y, max(0.0, (ms - seen) / 240))
        framed(image).save(frames / f"{number:04}.png", compress_level=1)
    film = SHOWN / f"vid-film-{name}.gif"
    subprocess.run(
        ["ffmpeg", "-v", "error", "-y", "-framerate", str(RATE), "-i", frames / "%04d.png", "-vf",
         "split[a][b];[a]palettegen=max_colors=32:stats_mode=full[p];[b][p]paletteuse=dither=none:diff_mode=rectangle", "-loop", "0", film],
        check=True,
    )
    return f"{name}: {end / 1000:.1f} s, {film.stat().st_size // 1024} KB, {len(shown)} pictures"


def hide(screen, first):
    """The address of this computer in its own network is nobody's business. It stands on the
    screen that waits, which is the third one, and comes again below the same words."""
    words, address = (60, 360, 1012, 415), (343, 420, 760, 470)
    if screen.crop(words).tobytes() == first.crop(words).tobytes():
        screen.paste(255, address)


def make(name, tool, work):
    kindle(work / f"kindle-{name}")
    special(name, work / f"kindle-{name}")
    shutil.rmtree(work / name, ignore_errors=True)
    done = subprocess.run([tool, work / f"kindle-{name}", work, name], capture_output=True, text=True)
    if done.returncode:
        return f"{name}: FAILED {done.stderr.strip().splitlines()[-1:]}"
    return f"{name}: kept" if name in STILLS else cut(name, work)


if __name__ == "__main__":
    SHOWN.mkdir(exist_ok=True)
    tool, work = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    with ThreadPoolExecutor(6) as several:
        for said in several.map(lambda name: make(name, tool, work), sys.argv[3:] or FILMS + STILLS):
            print(said, flush=True)
    pictures(work)
