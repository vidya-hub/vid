//! Splits a large HTML, Markdown or text file at its headings into the files of an
//! EPUB, in memory. The engine has turned the last two into HTML by then.
//!
//! The engine lays such a file out as a whole before it can show a page of it, which
//! takes the Kindle ten seconds for a novel in one file. Of an EPUB it only lays out
//! the part that is read.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::fmt::Write;
use std::ops::Range;

/// Smaller files are quick enough as they are.
const LARGE: usize = 200 << 10;
/// A part begins at a heading once the one before it is as long as this,
const SHORT: usize = 16 << 10;
/// and at any paragraph once it is this long.
const LONG: usize = 160 << 10;
/// Text files have no headings that are sure to be found.
const LONG_TEXT: usize = 64 << 10;

/// What a part can be cut inside of: it is closed, and opened again in the next.
const AROUND: [&str; 4] = ["div", "section", "article", "main"];
/// What ends a paragraph that was never closed.
#[rustfmt::skip]
const BLOCKS: [&str; 24] = [
    "address", "article", "aside", "blockquote", "center", "div", "dl", "figure", "footer", "h1", "h2", "h3", "h4", "h5", "h6",
    "header", "hr", "main", "ol", "p", "pre", "section", "table", "ul",
];
/// These have nothing inside.
#[rustfmt::skip]
const EMPTY: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// What is inside of these is not HTML.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];

struct Tag {
    name: String,
    /// From its < to behind its >.
    at: Range<usize>,
    closes: bool,
    /// Closed in itself.
    whole: bool,
}

/// The next tag from `from` on. Comments and the like are passed over.
fn next_tag(html: &str, mut from: usize) -> Option<Tag> {
    let bytes = html.as_bytes();
    loop {
        let start = from + bytes.get(from..)?.iter().position(|&byte| byte == b'<')?;
        let rest = &html[start..];
        if rest.starts_with("<!--") {
            from = start + rest.find("-->")? + 3;
            continue;
        }
        let closes = rest.starts_with("</");
        let name = start + 1 + usize::from(closes);
        let letters = bytes[name..].iter().take_while(|byte| byte.is_ascii_alphanumeric()).count();
        if letters == 0 {
            // A < in the text, or <! and <?, which hold nothing that matters here.
            from = start + 1;
            continue;
        }
        let mut quote = None;
        let end = bytes[name..].iter().position(|&byte| match quote {
            Some(open) => {
                quote = quote.filter(|_| byte != open);
                false
            }
            None => {
                quote = Some(byte).filter(|byte| matches!(byte, b'"' | b'\''));
                byte == b'>'
            }
        })?;
        let end = name + end + 1;
        return Some(Tag {
            name: html[name..name + letters].to_ascii_lowercase(),
            at: start..end,
            closes,
            whole: bytes[end - 2] == b'/',
        });
    }
}

/// Where the value of an attribute is in the file, without its quotes.
fn attribute(html: &str, tag: &Tag, wanted: &str) -> Option<Range<usize>> {
    let bytes = html.as_bytes();
    let end = tag.at.end - 1;
    let mut at = tag.at.start + 1 + tag.name.len();
    let skip = |at: &mut usize, what: fn(u8) -> bool| {
        while *at < end && what(bytes[*at]) {
            *at += 1;
        }
    };
    while at < end {
        skip(&mut at, |byte| byte.is_ascii_whitespace() || byte == b'/');
        let name = at;
        skip(&mut at, |byte| !byte.is_ascii_whitespace() && !matches!(byte, b'=' | b'/'));
        let name = name..at;
        skip(&mut at, |byte| byte.is_ascii_whitespace());
        if at >= end || bytes[at] != b'=' {
            if name.is_empty() {
                at += 1;
            }
            continue;
        }
        at += 1;
        skip(&mut at, |byte| byte.is_ascii_whitespace());
        let value = match bytes[at] {
            quote @ (b'"' | b'\'') => {
                let from = at + 1;
                let long = bytes[from..end].iter().position(|&byte| byte == quote).unwrap_or(end.saturating_sub(from));
                at = (from + long + 1).min(end);
                from..from + long
            }
            _ => {
                let from = at;
                skip(&mut at, |byte| !byte.is_ascii_whitespace());
                from..at
            }
        };
        if html[name].eq_ignore_ascii_case(wanted) {
            return Some(value);
        }
    }
    None
}

/// The words of a piece of HTML, fit for XML.
fn words(html: &str) -> String {
    let mut text = String::new();
    let mut inside = false;
    for letter in html.chars() {
        match letter {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                text.push(' ');
            }
            _ if !inside => text.push(letter),
            _ => {}
        }
    }
    let known = [
        ("&nbsp;", " "),
        ("&mdash;", "\u{2014}"),
        ("&ndash;", "\u{2013}"),
        ("&hellip;", "\u{2026}"),
        ("&lsquo;", "\u{2018}"),
        ("&rsquo;", "\u{2019}"),
        ("&ldquo;", "\u{201c}"),
        ("&rdquo;", "\u{201d}"),
    ];
    for (name, letter) in known {
        if text.contains(name) {
            text = text.replace(name, letter);
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Something in the file that has to be written differently.
enum Change {
    Insert(String),
    /// A link to this place of the same file.
    Link(String),
}

/// An <a> that only marks a place.
struct Mark<'a> {
    at: Range<usize>,
    id: &'a str,
}

struct Heading {
    level: u8,
    part: usize,
    id: String,
    title: String,
}

/// The engine knows from the name how to read it.
fn file(part: usize, marked: bool) -> String {
    format!("vid-part-{part}.{}", if marked { "md" } else { "html" })
}

/// The files of the EPUB with their names, or None if the file is better left whole.
/// `kind` is the ending of the file the HTML was made from.
pub fn split(html: &str, kind: &OsStr) -> Option<Vec<(String, String)>> {
    match kind.to_str()? {
        _ if html.len() < LARGE => None,
        "html" | "htm" => split_html(html, false),
        // It has no head.
        "md" => split_html(&format!("<html><body>{html}</body></html>"), true),
        _ => None,
    }
}

/// Like the engine makes it of a text file, but it goes through the letters one by one.
const TEXT: &str =
    "<!doctype html><style>body{margin:0}pre{page-break-before:always;margin:0;white-space:pre-wrap}</style><pre>";

fn text_to_html(text: &str) -> String {
    let mut html = String::with_capacity(text.len() + text.len() / 16);
    for line in text.trim_start_matches('\u{feff}').split_inclusive('\n') {
        let mut column = 0;
        for piece in line.split_inclusive(['\t', '\x0c', '<', '>', '&']) {
            let last = piece.chars().next_back().unwrap_or_default();
            let special = match last {
                '\t' | '\x0c' | '<' | '>' | '&' => last,
                _ => {
                    html.push_str(piece);
                    continue;
                }
            };
            let plain = &piece[..piece.len() - 1];
            html.push_str(plain);
            column += plain.chars().count() + 1;
            match special {
                '\t' => {
                    let wide = 8 - (column - 1) % 8;
                    html.extend(std::iter::repeat_n(' ', wide));
                    column += wide - 1;
                }
                '\x0c' => {
                    html.push_str("</pre><pre>\n");
                    column = 0;
                }
                '<' => html.push_str("&lt;"),
                '>' => html.push_str("&gt;"),
                _ => html.push_str("&amp;"),
            }
        }
    }
    html
}

/// The same for a text file. Its text is a single paragraph as wide as the page,
/// which only ends at a form feed.
pub fn split_text(text: &str) -> Option<Vec<(String, String)>> {
    if text.len() < LARGE {
        return None;
    }
    let html = text_to_html(text);
    let mut files = Vec::new();
    let mut headings = Vec::new();
    let mut part = String::from(TEXT);
    let mut blank = true;
    let mut lines = html.split_inclusive('\n').peekable();
    while let Some(line) = lines.next() {
        let empty = line.trim().is_empty();
        let ends = lines.peek().is_none_or(|next| next.trim().is_empty());
        let heading = blank && ends && chapter(line.trim());
        if blank && !empty && (part.len() >= LONG_TEXT || part.len() >= SHORT && heading) {
            part.truncate(part.trim_end().len());
            files.push(std::mem::replace(&mut part, TEXT.into()) + "</pre>");
        }
        if heading {
            let id = format!("vid-{}", headings.len());
            let _ = writeln!(part, "<a id=\"{id}\">{}</a>", line.trim_end());
            headings.push(Heading { level: 1, part: files.len(), id, title: words(line) });
        } else {
            part.push_str(line);
        }
        blank = empty;
    }
    if files.is_empty() {
        return None;
    }
    files.push(part + "</pre>");
    Some(pack(files, false, "", "", &headings))
}

/// A line like "CHAPTER IV. The Garden".
fn chapter(line: &str) -> bool {
    let mut words = line.split([' ', '.', ':']);
    let first = words.next().unwrap_or_default().to_lowercase();
    let number = words.next().unwrap_or_default();
    line.len() <= 80
        && ["chapter", "part", "book", "letter", "canto", "act"].contains(&&*first)
        && !number.is_empty()
        && (number.bytes().all(|byte| byte.is_ascii_digit()) || number.bytes().all(|byte| b"IVXLC".contains(&byte)))
}

fn split_html(html: &str, marked: bool) -> Option<Vec<(String, String)>> {
    let mut at = 0;
    let mut scripts = Vec::new();
    let body = loop {
        let tag = next_tag(html, at)?;
        at = tag.at.end;
        if tag.name == "body" && !tag.closes {
            break tag;
        }
        if RAW.contains(&&*tag.name) && !tag.closes && !tag.whole {
            at += find(&html[at..], &format!("</{}", tag.name))?;
            if tag.name == "script" {
                scripts.push(tag.at.start..at + html[at..].find('>')? + 1);
            }
        }
    };
    // What is before the text goes before every part, for its styles.
    let mut head = String::new();
    let mut from = 0;
    for script in &scripts {
        head.push_str(&html[from..script.start]);
        from = script.end;
    }
    head.push_str(&html[from..body.at.end]);

    // Where each part but the first begins, and what was open around it.
    let mut cuts: Vec<(usize, Vec<Range<usize>>)> = Vec::new();
    let mut changes: Vec<(usize, Change)> = Vec::new();
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut headings: Vec<Heading> = Vec::new();
    let mut open: Vec<Tag> = Vec::new();
    let mut mark = None;
    let mut from = body.at.end;
    let mut end = html.len();
    while let Some(tag) = next_tag(html, at) {
        at = tag.at.end;
        if tag.closes {
            if tag.name == "body" || tag.name == "html" {
                end = tag.at.start;
                break;
            }
            if let Some(inside) = open.iter().rposition(|other| other.name == tag.name) {
                open.truncate(inside);
            }
            continue;
        }
        let block = BLOCKS.contains(&&*tag.name);
        if block && open.last().is_some_and(|other| other.name == "p") {
            open.pop();
        }
        let level = tag.name.strip_prefix('h').and_then(|level| level.parse::<u8>().ok());
        // What links to a heading may name a place just before it, or around it.
        let before = mark.take().filter(|mark: &Mark| {
            let between = &html[mark.at.end..tag.at.start];
            level.is_some() && between.replace("</a>", "").trim().is_empty()
        });
        let around = before.as_ref().is_some_and(|mark| open.last().is_some_and(|last| last.at == mark.at));
        let start = before.as_ref().map_or(tag.at.start, |mark| mark.at.start);
        let outside = &open[..open.len() - usize::from(around)];
        let long = start - from;
        if block
            && (long >= LONG || long >= SHORT && level.is_some())
            && outside.iter().all(|other| AROUND.contains(&&*other.name))
        {
            from = start;
            cuts.push((from, outside.iter().map(|other| other.at.clone()).collect()));
            if let Some(mark) = &before
                && ids.get(mark.id).is_some_and(|&part| part + 1 == cuts.len())
            {
                ids.insert(mark.id, cuts.len());
            }
        }
        let part = cuts.len();
        let id = attribute(html, &tag, "id").map(|id| &html[id]);
        let name = if tag.name == "a" { attribute(html, &tag, "name").map(|name| &html[name]) } else { None };
        for id in id.into_iter().chain(name) {
            ids.entry(id).or_insert(part);
        }
        mark = id.or(name).filter(|_| tag.name == "a").map(|id| Mark { at: tag.at.clone(), id });
        let id = id.or(before.map(|mark| mark.id));
        if tag.name == "a"
            && let Some(to) = attribute(html, &tag, "href")
            && let Some(id) = html[to.clone()].strip_prefix('#')
        {
            changes.push((to.start, Change::Link(id.to_owned())));
        }
        if let Some(level) = level {
            let inside = find(&html[at..], &format!("</{}", tag.name)).map_or("", |long| &html[at..at + long]);
            let title = words(inside);
            if !title.is_empty() && title.len() < 400 {
                let id = id.map_or_else(
                    || {
                        let id = format!("vid-{}", headings.len());
                        changes.push((tag.at.start + 1 + tag.name.len(), Change::Insert(format!(" id=\"{id}\""))));
                        id
                    },
                    str::to_owned,
                );
                headings.push(Heading { level, part, id, title });
            }
        }
        if RAW.contains(&&*tag.name) && !tag.whole {
            at += find(&html[at..], &format!("</{}", tag.name))?;
        } else if !tag.whole && !EMPTY.contains(&&*tag.name) {
            open.push(tag);
        }
    }
    if cuts.is_empty() {
        return None;
    }

    let mut files = Vec::with_capacity(cuts.len() + 1);
    let mut changes = changes.into_iter().peekable();
    let starts = [(body.at.end, Vec::new())].into_iter().chain(cuts);
    let mut starts = starts.enumerate().peekable();
    while let Some((part, (start, around))) = starts.next() {
        let (stop, closing) = starts.peek().map_or((end, &[][..]), |(_, (next, around))| (*next, around));
        let mut text = head.clone();
        around.iter().for_each(|tag| text.push_str(&html[tag.clone()]));
        let mut from = start;
        while let Some((at, change)) = changes.next_if(|(at, _)| *at < stop) {
            text.push_str(&html[from..at]);
            from = at;
            match change {
                Change::Insert(more) => text.push_str(&more),
                Change::Link(id) => {
                    if let Some(there) = ids.get(&*id).filter(|&&there| there != part) {
                        text.push_str(&file(*there, marked));
                    }
                }
            }
        }
        text.push_str(&html[from..stop]);
        for tag in closing.iter().rev() {
            let name = next_tag(html, tag.start)?.name;
            let _ = write!(text, "</{name}>");
        }
        text.push_str("</body></html>");
        files.push(text);
    }
    let title = find(&head, "<title").and_then(|at| {
        let from = at + head[at..].find('>')? + 1;
        Some(words(&head[from..from + find(&head[from..], "</title")?]))
    });
    Some(pack(files, marked, &title.unwrap_or_default(), &author(&head).unwrap_or_default(), &headings))
}

/// Adds what makes an EPUB of the parts.
fn pack(parts: Vec<String>, marked: bool, title: &str, author: &str, headings: &[Heading]) -> Vec<(String, String)> {
    let (items, spine) = (0..parts.len()).fold((String::new(), String::new()), |(mut items, mut spine), part| {
        let _ = write!(items, "<item id=\"p{part}\" href=\"{}\"/>", file(part, marked));
        let _ = write!(spine, "<itemref idref=\"p{part}\"/>");
        (items, spine)
    });
    let parts = parts.into_iter().enumerate();
    let mut files: Vec<_> = parts.map(|(part, text)| (file(part, marked), text)).collect();
    files.push((
        "vid.opf".into(),
        format!(
            "<package version=\"2.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><metadata><dc:title>{title}</dc:title>\
             <dc:creator>{author}</dc:creator></metadata><manifest><item id=\"ncx\" href=\"vid.ncx\"/>{items}</manifest>\
             <spine toc=\"ncx\">{spine}</spine></package>",
        ),
    ));
    files.push(("vid.ncx".into(), contents(headings, marked)));
    files.push((
        "META-INF/container.xml".into(),
        "<container><rootfiles><rootfile full-path=\"vid.opf\"/></rootfiles></container>".into(),
    ));
    files
}

/// The headings, each inside the last larger one.
fn contents(headings: &[Heading], marked: bool) -> String {
    let mut text = String::from("<ncx><navMap>");
    let mut open: Vec<u8> = Vec::new();
    for heading in headings {
        while open.last().is_some_and(|&level| level >= heading.level) {
            open.pop();
            text.push_str("</navPoint>");
        }
        let (title, there, id) = (&heading.title, file(heading.part, marked), &heading.id);
        let _ = write!(text, "<navPoint><navLabel><text>{title}</text></navLabel><content src=\"{there}#{id}\"/>");
        open.push(heading.level);
    }
    open.iter().for_each(|_| text.push_str("</navPoint>"));
    text + "</navMap></ncx>"
}

fn author(head: &str) -> Option<String> {
    let mut at = 0;
    while let Some(tag) = next_tag(head, at) {
        at = tag.at.end;
        let is = attribute(head, &tag, "name").is_some_and(|name| head[name].eq_ignore_ascii_case("author"));
        if tag.name == "meta" && is {
            return attribute(head, &tag, "content").map(|author| words(&head[author]));
        }
    }
    None
}

/// Like `find`, whatever the case. `what` is in small letters.
fn find(html: &str, what: &str) -> Option<usize> {
    let (html, what) = (html.as_bytes(), what.as_bytes());
    let mut from = 0;
    loop {
        let at = from + html.get(from..)?.iter().position(|&byte| byte == what[0])?;
        if html.get(at..at + what.len())?.eq_ignore_ascii_case(what) {
            return Some(at);
        }
        from = at + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn long(words: usize) -> String {
        "word ".repeat(words)
    }

    #[test]
    fn small_and_strange_files_stay_whole() {
        let one = format!("<html><body><p>{}</p></body></html>", long(100));
        assert!(split_html(&one, false).is_none());
        // Nothing to cut at, nothing but text, and tags that never end.
        assert!(
            split_html(&format!("<body><table><tr><td>{}</td></tr></table></body>", long(60_000)), false).is_none()
        );
        assert!(split_html(&long(60_000), false).is_none());
        assert!(split_html(&format!("<body><p>{}<p class=\"", long(60_000)), false).is_none());
        assert!(split_html(&format!("<body><b>{}", format!("<p>{}</p>", long(4_000)).repeat(12)), false).is_none());
        assert!(split_html(&format!("<body><script>{}", long(60_000)), false).is_none());
    }

    #[test]
    fn parts_begin_at_headings_and_keep_every_word() {
        let mut html = String::from(
            "<!DOCTYPE html><HTML><head><title>A &amp; B&nbsp;C</title><script>if (a < b) '<body>'</script>\
             <meta name=author content='Some One'><style>p > b { color: red }</style></head>\
             <body class=\"x\"><div id='all'><!-- <h1>no</h1> -->",
        );
        for chapter in 0..12 {
            // Paragraphs without their ends, as they are often written.
            let tail = if chapter % 2 == 0 { "" } else { "</p>" };
            html += &format!("<H2>Chapter <i>{chapter}</i></H2><h3 id=\"s{chapter}\">Its name</h3>");
            html += &format!("<p>begin{chapter} <a href=\"#s{}\">on</a> {}{tail}", (chapter + 1) % 12, long(5_000));
        }
        html += "</div><p>the end</p></body></html>";
        let files = split_html(&html, false).unwrap();
        let parts: Vec<_> = files.iter().filter(|(name, _)| name.starts_with("vid-part")).collect();
        assert_eq!(parts.len(), 12);
        for (i, (_, text)) in parts.iter().enumerate() {
            assert!(
                text.contains("color: red")
                    && !text.contains("<script")
                    && text.ends_with("</div></body></html>") == (i < 11)
            );
            assert!(text.contains(&format!("begin{i} ")) && text.matches("<div id='all'>").count() == 1);
            assert!(text.contains(&format!("href=\"vid-part-{}.html#s{}\"", (i + 1) % 12, (i + 1) % 12)));
        }
        let count = |text: &str| text.matches("word ").count();
        assert_eq!(parts.iter().map(|part| count(&part.1)).sum::<usize>(), 60_000);
        let get = |name: &str| &files.iter().find(|file| file.0 == name).unwrap().1;
        assert!(get("vid.opf").contains("<dc:title>A &amp; B C</dc:title><dc:creator>Some One</dc:creator>"));
        let first = "<navPoint><navLabel><text>Chapter 0</text></navLabel><content src=\"vid-part-0.html#vid-0\"/><navPoint>\
             <navLabel><text>Its name</text></navLabel><content src=\"vid-part-0.html#s0\"/></navPoint></navPoint><navPoint>";
        assert!(get("vid.ncx").contains(first), "{}", get("vid.ncx"));
    }

    #[test]
    fn long_text_without_headings_is_cut_between_paragraphs() {
        let html = format!("<body>{}</body>", format!("<p>{}</p>", long(100)).repeat(1_000));
        let files = split_html(&html, false).unwrap();
        assert_eq!(files.len(), 4 + 3);
        assert!(files[..4].iter().all(|(_, text)| text.starts_with("<body><p>word") && text.len() < LONG + 2_000));
    }
}
