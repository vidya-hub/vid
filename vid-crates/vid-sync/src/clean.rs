//! Turns saved pages into plain articles: the text and its pictures, without
//! menus, scripts and the site's own styles.

use crate::unpercent;

/// A cleaned article.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub site: String,
    /// Such as "2026-12-25", or empty.
    pub day: String,
    pub text: String,
    /// Pictures beside the article, as the article names them.
    pub pictures: Vec<String>,
}

/// Things that are not part of an article, with everything inside them.
const DROPPED: [&str; 22] = [
    "script", "style", "nav", "footer", "aside", "form", "button", "iframe", "svg", "noscript", "template", "select",
    "object", "video", "audio", "canvas", "dialog", "head", "input", "textarea", "embed", "menu",
];
/// What is inside these is not HTML.
const RAW: [&str; 4] = ["script", "style", "textarea", "title"];
const KEPT: [&str; 58] = [
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "p",
    "br",
    "hr",
    "div",
    "section",
    "article",
    "main",
    "header",
    "figure",
    "figcaption",
    "blockquote",
    "pre",
    "code",
    "kbd",
    "samp",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "table",
    "caption",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "a",
    "b",
    "strong",
    "i",
    "em",
    "u",
    "s",
    "del",
    "ins",
    "sub",
    "sup",
    "small",
    "mark",
    "q",
    "cite",
    "abbr",
    "span",
    "img",
    "center",
    "tt",
    "var",
    "dfn",
    "address",
];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tag<'a> {
    /// Where it starts and ends in the page.
    pub from: usize,
    pub to: usize,
    pub name: &'a str,
    pub closing: bool,
    /// Everything between the name and the end.
    rest: &'a str,
}

impl Tag<'_> {
    fn is(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }

    /// The value of an attribute, with entities as they were written.
    pub fn value(&self, wanted: &str) -> Option<String> {
        let mut rest = self.rest;
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if rest.is_empty() {
                return None;
            }
            let end = rest.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(rest.len());
            // A stray "=" must not stop us from moving on.
            let (name, after) = rest.split_at(end.max(rest.chars().next().map_or(1, char::len_utf8)));
            let after = after.trim_start();
            let Some(value) = after.strip_prefix('=') else {
                if name.eq_ignore_ascii_case(wanted) {
                    return Some(String::new());
                }
                rest = after;
                continue;
            };
            let value = value.trim_start();
            let (value, after) = match value.chars().next() {
                Some(quote @ ('"' | '\'')) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
                _ => value.split_at(value.find(char::is_whitespace).unwrap_or(value.len())),
            };
            if name.eq_ignore_ascii_case(wanted) {
                return Some(value.to_owned());
            }
            rest = after;
        }
    }
}

/// Finds without caring about capitals; `what` is in small letters.
fn find(page: &str, what: &str, from: usize) -> Option<usize> {
    let (page, what) = (page.as_bytes(), what.as_bytes());
    let first = what[0];
    let starts = from..(page.len() + 1).saturating_sub(what.len()).max(from);
    starts
        .into_iter()
        .find(|&at| page[at].to_ascii_lowercase() == first && page[at..at + what.len()].eq_ignore_ascii_case(what))
}

/// Every tag of a page, without comments and without what is inside scripts.
pub(crate) fn tags(page: &str) -> Vec<Tag<'_>> {
    let bytes = page.as_bytes();
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some(from) = page[at..].find('<').map(|found| at + found) {
        if page[from..].starts_with("<!--") {
            at = page[from + 4..].find("-->").map_or(page.len(), |end| from + 4 + end + 3);
            tags.push(Tag { from, to: at, name: "!", closing: false, rest: "" });
            continue;
        }
        let closing = bytes.get(from + 1) == Some(&b'/');
        let start = from + 1 + usize::from(closing);
        match bytes.get(start) {
            Some(first) if first.is_ascii_alphabetic() || (b"!?".contains(first) && !closing) => {}
            // Only a "less than" sign.
            _ => {
                at = from + 1;
                continue;
            }
        }
        // A ">" inside quotes does not end a tag.
        let (mut end, mut quote) = (start, None);
        while let Some(&byte) = bytes.get(end) {
            match (quote, byte) {
                (None, b'>') => break,
                (None, b'"' | b'\'') if bytes[end - 1] == b'=' || bytes[end - 1].is_ascii_whitespace() => {
                    quote = Some(byte);
                }
                (Some(open), _) if open == byte => quote = None,
                _ => {}
            }
            end += 1;
        }
        let inside = &page[start..end];
        let to = (end + 1).min(page.len());
        let name = inside.find(|c: char| c.is_whitespace() || c == '/').map_or(inside, |cut| &inside[..cut]);
        let tag = Tag { from, to, name, closing, rest: &inside[name.len()..] };
        tags.push(tag);
        at = to;
        if !closing && RAW.iter().any(|raw| tag.is(raw)) {
            at = find(page, &format!("</{}", name.to_ascii_lowercase()), to).unwrap_or(to);
        }
    }
    tags
}

/// The closing tag that belongs to an opening one.
pub(crate) fn partner(tags: &[Tag], open: usize) -> Option<usize> {
    let mut depth = 0;
    (open..tags.len()).find(|&i| {
        if !tags[i].name.eq_ignore_ascii_case(tags[open].name) {
            return false;
        }
        // Some pages write empty things as <svg ... />.
        if tags[i].closing {
            depth -= 1;
        } else if !tags[i].rest.ends_with('/') {
            depth += 1;
        }
        depth <= 0
    })
}

/// How much text there is between two places, without tags.
fn letters(page: &str, tags: &[Tag], from: usize, to: usize) -> usize {
    let (mut count, mut at) = (0, from);
    for tag in tags.iter().filter(|tag| tag.from >= from && tag.from < to) {
        count += page[at.min(tag.from)..tag.from].split_whitespace().map(str::len).sum::<usize>();
        at = tag.to;
    }
    count + page[at.min(to)..to].split_whitespace().map(str::len).sum::<usize>()
}

/// Text as it is read: one space between words, and the common entities as letters.
pub fn plain(text: &str) -> String {
    entities(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The common entities as letters.
pub(crate) fn entities(text: &str) -> String {
    let mut done = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        done.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest[1..].find(';').filter(|&end| end < 10).map(|end| &rest[1..1 + end]);
        let letter = entity.and_then(|entity| match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('\u{2013}'),
            "mdash" => Some('\u{2014}'),
            "lsquo" => Some('\u{2018}'),
            "rsquo" => Some('\u{2019}'),
            "ldquo" => Some('\u{201c}'),
            "rdquo" => Some('\u{201d}'),
            "hellip" => Some('\u{2026}'),
            "middot" => Some('\u{b7}'),
            "bull" => Some('\u{2022}'),
            "copy" => Some('\u{a9}'),
            "reg" => Some('\u{ae}'),
            "trade" => Some('\u{2122}'),
            "deg" => Some('\u{b0}'),
            "times" => Some('\u{d7}'),
            "euro" => Some('\u{20ac}'),
            "pound" => Some('\u{a3}'),
            "sect" => Some('\u{a7}'),
            "laquo" => Some('\u{ab}'),
            "raquo" => Some('\u{bb}'),
            "rarr" => Some('\u{2192}'),
            "larr" => Some('\u{2190}'),
            "ensp" | "emsp" | "thinsp" => Some(' '),
            "eacute" => Some('\u{e9}'),
            "egrave" => Some('\u{e8}'),
            "agrave" => Some('\u{e0}'),
            "ccedil" => Some('\u{e7}'),
            "ntilde" => Some('\u{f1}'),
            "auml" => Some('\u{e4}'),
            "ouml" => Some('\u{f6}'),
            "uuml" => Some('\u{fc}'),
            "szlig" => Some('\u{df}'),
            _ => {
                let number = entity.strip_prefix('#')?;
                let hex = number.strip_prefix(['x', 'X']);
                let number = hex.map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                number.and_then(char::from_u32)
            }
        });
        match (entity, letter) {
            (Some(entity), Some(letter)) => {
                done.push(letter);
                rest = &rest[entity.len() + 2..];
            }
            _ => {
                done.push('&');
                rest = &rest[1..];
            }
        }
    }
    done.push_str(rest);
    done
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// "https://www.example.com/a" becomes "example.com".
fn site_of(address: &str) -> String {
    let host = address.split_once("://").map_or("", |(_, rest)| rest).split(['/', '?', '#']).next().unwrap_or("");
    host.strip_prefix("www.").unwrap_or(host).to_owned()
}

/// The first ten letters, if they are a day.
fn day_of(text: &str) -> String {
    let day = text.trim().get(..10).unwrap_or_default();
    let shape =
        day.bytes().enumerate().all(|(i, byte)| if i == 4 || i == 7 { byte == b'-' } else { byte.is_ascii_digit() });
    if shape && day.len() == 10 { day.to_owned() } else { String::new() }
}

/// A picture beside the article, as a path; None if it is elsewhere.
fn beside(address: &str) -> Option<String> {
    let address = address.trim();
    let scheme = address.find(':').is_some_and(|at| address[..at].chars().all(|c| c.is_ascii_alphanumeric()));
    if address.is_empty() || scheme || address.starts_with(['/', '#']) {
        return None;
    }
    let path = address.split(['?', '#']).next().unwrap_or_default();
    Some(unpercent(path).trim_start_matches("./").to_owned()).filter(|path| !path.is_empty())
}

/// The text of a page's title or first heading.
fn inside(page: &str, tags: &[Tag], name: &str) -> Option<String> {
    let open = tags.iter().position(|tag| tag.is(name) && !tag.closing)?;
    let close = partner(tags, open)?;
    let mut text = String::new();
    let mut at = tags[open].to;
    for tag in &tags[open + 1..=close] {
        text.push_str(&page[at..tag.from]);
        at = tag.to;
    }
    Some(plain(&text)).filter(|text| !text.is_empty())
}

/// What a page says about itself: its title, its site and its day.
pub(crate) fn about(page: &str, tags: &[Tag]) -> (String, String, String) {
    let meta = |wanted: &[&str]| {
        let named = |tag: &&Tag| {
            let name = tag.value("property").or_else(|| tag.value("name")).or_else(|| tag.value("itemprop"));
            tag.is("meta") && name.is_some_and(|name| wanted.iter().any(|w| name.eq_ignore_ascii_case(w)))
        };
        tags.iter()
            .filter(named)
            .filter_map(|tag| tag.value("content"))
            .map(|text| plain(&text))
            .find(|t| !t.is_empty())
    };
    let address = || {
        let canonical = |tag: &&Tag| tag.is("link") && tag.value("rel").is_some_and(|rel| rel == "canonical");
        tags.iter().find(canonical).and_then(|tag| tag.value("href")).or_else(|| meta(&["og:url"]))
    };
    let title = meta(&["og:title"]).or_else(|| inside(page, tags, "title")).or_else(|| inside(page, tags, "h1"));
    let site = meta(&["og:site_name"]).or_else(|| address().map(|address| site_of(&address)));
    let day = meta(&["article:published_time", "date", "datePublished"]);
    let day = day.map(|day| day_of(&day)).unwrap_or_default();
    (title.unwrap_or_default(), site.unwrap_or_default(), day)
}

/// Cleans a saved web page. `there` says whether a picture can be had.
pub fn html(page: &str, there: &dyn Fn(&str) -> bool) -> Article {
    let tags = tags(page);
    let (title, site, day) = about(page, &tags);

    let (from, to) = body(page, &tags);
    let mut text = String::new();
    let mut pictures = Vec::new();
    let mut headed = false;
    let mut at = from;
    let mut i = tags.iter().position(|tag| tag.from >= from).unwrap_or(tags.len());
    while let Some(tag) = tags.get(i).filter(|tag| tag.from < to) {
        text.push_str(&page[at.min(tag.from)..tag.from]);
        at = tag.to;
        i += 1;
        let hidden = tag.value("hidden").is_some() && !tag.closing;
        if DROPPED.iter().any(|name| tag.is(name)) || hidden {
            // Without its end, only the tag itself is dropped.
            if let Some(close) = partner(&tags, i - 1).filter(|&close| !tag.closing && tags[close].to <= to) {
                at = tags[close].to;
                i = close + 1;
            }
            continue;
        }
        let Some(name) = KEPT.iter().find(|name| tag.is(name)) else { continue };
        if tag.closing {
            text.push_str(&format!("</{name}>"));
            continue;
        }
        headed |= *name == "h1";
        if *name == "img" {
            picture(tag, &mut text, &mut pictures, there);
            continue;
        }
        text.push('<');
        text.push_str(name);
        for attribute in ["id", "href", "lang", "dir", "colspan", "rowspan", "start"] {
            if let Some(value) = tag.value(attribute).filter(|value| !value.is_empty()) {
                text.push_str(&format!(" {attribute}=\"{}\"", value.replace('"', "&quot;")));
            }
        }
        text.push('>');
    }
    text.push_str(&page[at.min(to)..to]);

    let name = escape(&title);
    let heading = if headed || title.is_empty() { String::new() } else { format!("<h1>{name}</h1>\n") };
    let language = tags.iter().find(|tag| tag.is("html")).and_then(|tag| tag.value("lang")).unwrap_or_default();
    let language = if language.is_empty() { language } else { format!(" lang=\"{}\"", escape(&language)) };
    let text = format!(
        "<!DOCTYPE html>\n<html{language}><head><meta charset=\"utf-8\"><title>{name}</title></head><body>\n{heading}{}\n</body></html>\n",
        text.trim()
    );
    Article { title, site, day, text, pictures }
}

fn picture(tag: &Tag, text: &mut String, pictures: &mut Vec<String>, there: &dyn Fn(&str) -> bool) {
    // Many pages put the real picture elsewhere until it is scrolled to.
    let sources = ["src", "data-src", "data-original", "data-lazy-src"];
    let source = sources.iter().filter_map(|name| tag.value(name)).map(|source| plain(&source));
    let (mut found, mut whole) = (None, None);
    for source in source {
        if let Some(path) = beside(&source) {
            found = Some((source, path));
            break;
        }
        // A picture written into the page itself. Tiny ones only fill a gap.
        if source.starts_with("data:image/") && source.len() > 400 {
            whole = whole.or(Some(source));
        }
    }
    let words = tag.value("alt").unwrap_or_default();
    let source = match (found, whole) {
        (Some((source, path)), _) => {
            let gone = !there(&path);
            pictures.push(path);
            if gone {
                text.push_str(&format!("<em>{}</em>", missing(&words.replace('<', "&lt;"))));
                return;
            }
            source
        }
        (None, Some(source)) => source,
        (None, None) => return,
    };
    let words = words.replace('"', "&quot;");
    text.push_str(&format!("<img src=\"{}\" alt=\"{words}\">", escape(&source)));
}

/// Said in place of a picture that was not sent with the article.
fn missing(words: &str) -> String {
    let words = words.trim();
    if words.is_empty() { "Picture missing".into() } else { format!("Picture missing: {words}") }
}

/// How many words an article has, and its first ones for a list of articles,
/// without headings, code and tables.
pub fn opening(article: &Article, markdown: bool) -> (u32, String) {
    let (mut count, mut first) = (0, String::new());
    let mut add = |text: &str, reads: bool| {
        let text = plain(text);
        count += text.split(' ').filter(|word| word.chars().any(char::is_alphanumeric)).count() as u32;
        // A single word, or who wrote it, is not the text yet.
        let writer = first.is_empty() && text.starts_with("By ") && text.split(' ').count() < 9;
        if reads && !writer && first.chars().count() < MOST_OPENING && text.contains(' ') {
            first.push_str(if first.is_empty() { "" } else { " " });
            first.push_str(&text);
        }
    };
    if markdown {
        let (mut fenced, mut paragraph) = (false, String::new());
        for line in article.text.lines().chain([""]) {
            let line = line.trim();
            let fence = line.starts_with("```") || line.starts_with("~~~");
            let apart = fence || line.starts_with(['#', '|']) || !line.chars().any(char::is_alphanumeric);
            if fenced || apart {
                add(&words_of(&paragraph), true);
                paragraph.clear();
                add(&words_of(line), false);
                fenced ^= fence;
            } else {
                paragraph.push_str(line.trim_start_matches(['>', '-', '+', ' ']).trim_start_matches("* "));
                paragraph.push('\n');
            }
        }
    } else {
        let tags = tags(&article.text);
        let (mut at, mut quiet, mut block) = (0, 0, String::new());
        for tag in &tags {
            block.push_str(&article.text[at..tag.from]);
            at = tag.to;
            if INLINE.iter().any(|name| tag.is(name)) {
                continue;
            }
            add(&block, quiet == 0);
            block.clear();
            if QUIET.iter().any(|name| tag.is(name)) {
                quiet = if tag.closing { (quiet - 1i32).max(0) } else { quiet + 1 };
            }
        }
        add(&(block + &article.text[at..]), quiet == 0);
    }
    if first.chars().count() > MOST_OPENING {
        let end = first.char_indices().nth(MOST_OPENING).map_or(first.len(), |(at, _)| at);
        let end = first[..end].rfind(' ').unwrap_or(end);
        first.truncate(end);
        first.push('\u{2026}');
    }
    (count, first)
}

const MOST_OPENING: usize = 240;
/// Tags that do not end a paragraph.
const INLINE: [&str; 24] = [
    "a", "b", "strong", "i", "em", "u", "s", "del", "ins", "sub", "sup", "small", "mark", "q", "cite", "abbr", "span",
    "code", "kbd", "samp", "tt", "var", "dfn", "!",
];
/// Not the text itself.
const QUIET: [&str; 12] =
    ["head", "title", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "table", "figcaption", "address"];

/// The words of a piece of a web page.
pub fn without_tags(text: &str) -> String {
    let mut done = String::with_capacity(text.len());
    let mut at = 0;
    for tag in tags(text) {
        done.push_str(&text[at..tag.from]);
        at = tag.to;
    }
    plain(&(done + &text[at..]))
}

/// Markdown without its marks: links keep their words, pictures leave nothing.
fn words_of(text: &str) -> String {
    let mut done = String::with_capacity(text.len());
    let mut at = 0;
    for tag in tags(text) {
        done.push_str(&text[at..tag.from]);
        at = tag.to;
    }
    done.push_str(&text[at..]);
    let mut words = String::with_capacity(done.len());
    let mut rest = done.as_str();
    while let Some(open) = rest.find('[') {
        let picture = rest[..open].ends_with('!');
        words.push_str(&rest[..open - usize::from(picture)]);
        rest = &rest[open + 1..];
        // The inner one of a picture inside a link is dealt with next.
        let Some(middle) = rest.find("](").filter(|&middle| !rest[..middle].contains('[')) else { continue };
        words.push_str(if picture { "" } else { &rest[..middle] });
        rest = rest[middle..].find(')').map_or("", |end| &rest[middle + end + 1..]);
    }
    words.push_str(rest);
    // A lone underscore may be part of a name.
    let words = words.replace(['*', '`'], "");
    words.split_whitespace().map(|word| word.trim_matches('_')).collect::<Vec<_>>().join(" ")
}

/// Where a picture is, seen from the top folder, for an article inside
/// `inside`. None if it is outside.
pub fn join(inside: &str, name: &str) -> Option<String> {
    let mut parts: Vec<&str> = inside.split('/').filter(|part| !part.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The part of a page that is the article.
fn body(page: &str, tags: &[Tag]) -> (usize, usize) {
    let areas = |name: &'static str| {
        let opens = tags.iter().enumerate().filter(move |(_, tag)| tag.is(name) && !tag.closing);
        opens.filter_map(|(i, tag)| Some((tag.to, tags[partner(tags, i)?].from)))
    };
    let whole = areas("body").next().unwrap_or_else(|| {
        let start = tags.iter().find(|tag| tag.is("body") && !tag.closing).map_or(0, |tag| tag.to);
        (start, page.len())
    });
    let size = |area: &(usize, usize)| letters(page, tags, area.0, area.1);
    let all = size(&whole);
    // On a front page the articles are only short pieces of others.
    let enough = |area: &(usize, usize)| size(area) > 500 || size(area) * 5 > all * 2;
    let article = areas("article").max_by_key(size).filter(enough);
    article.or_else(|| areas("main").max_by_key(size).filter(enough)).unwrap_or(whole)
}

/// Tidies a Markdown article: takes the details from its top, and gives it a
/// heading if it has none. `there` says whether a picture can be had.
pub fn markdown(page: &str, there: &dyn Fn(&str) -> bool) -> Article {
    let page = page.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut article = Article::default();
    let mut text = page.as_str();
    let details = page.strip_prefix("---\n").and_then(|rest| {
        let end = if rest.starts_with("---\n") { Some(0) } else { rest.find("\n---\n").map(|end| end + 1) };
        end.map(|end| (&rest[..end], &rest[end + 4..]))
    });
    if let Some((details, rest)) = details {
        text = rest;
        for (name, value) in details.lines().filter_map(|line| line.split_once(':')) {
            let value = value.trim().trim_matches(['"', '\'']).trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "title" => article.title = value.to_owned(),
                "site" | "publisher" => article.site = value.to_owned(),
                "source" | "url" | "link" if article.site.is_empty() => article.site = site_of(value),
                "date" | "published" | "saved" | "created" if article.day.is_empty() => article.day = day_of(value),
                _ => {}
            }
        }
    }
    let text = text.trim_start();
    let mut fenced = false;
    let mut heading = None;
    let mut whole = String::with_capacity(text.len());
    for full in text.split_inclusive('\n') {
        let line = full.trim_start();
        fenced ^= line.starts_with("```") || line.starts_with("~~~");
        if fenced {
            whole.push_str(full);
            continue;
        }
        whole.push_str(&without_missing(full, there));
        let line = line.trim_end();
        heading =
            heading.or_else(|| line.strip_prefix("# ").map(|title| title.trim_end_matches('#').trim().to_owned()));
        article.pictures.extend(markdown_pictures(line).into_iter().filter_map(|(_, _, address)| beside(address)));
    }
    // Many pages on GitHub start with a heading in HTML, or only a logo in one.
    let marked = tags(text);
    let logo = || {
        let open = marked.iter().position(|tag| tag.is("h1") && !tag.closing)?;
        let close = partner(&marked, open)?;
        let words = marked[open..close].iter().find(|tag| tag.is("img"))?.value("alt")?;
        Some(plain(&words)).filter(|words| !words.is_empty())
    };
    let heading = heading.or_else(|| inside(text, &marked, "h1")).or_else(logo);
    let shown = tags(text).into_iter().filter(|tag| tag.is("img")).filter_map(|tag| beside(&plain(&tag.value("src")?)));
    article.pictures.extend(shown);
    article.text = match (&heading, article.title.is_empty()) {
        (None, false) => format!("# {}\n\n{whole}", article.title),
        _ => whole,
    };
    if article.title.is_empty() {
        article.title = heading.unwrap_or_default().replace(['*', '`'], "");
    }
    article
}

/// One line without the pictures that cannot be shown. The words of those that
/// should be beside the article stay; those from other places, mostly badges,
/// go without a word.
fn without_missing(line: &str, there: &dyn Fn(&str) -> bool) -> String {
    let mut done = String::with_capacity(line.len());
    let mut at = 0;
    for (from, words, address) in markdown_pictures(line) {
        // Inside `code` it is only an example.
        if from < at || line[..from].matches('`').count() % 2 == 1 {
            continue;
        }
        let path = beside(address);
        if address.starts_with("data:") || path.as_deref().is_some_and(there) {
            continue;
        }
        let start = address.as_ptr() as usize - line.as_ptr() as usize + address.len();
        let Some(end) = line[start..].find(')') else { continue };
        done.push_str(&line[at..from]);
        if path.is_some() {
            done.push_str(&format!("*{}*", missing(words)));
        }
        at = start + end + 1;
    }
    done.push_str(&line[at..]);
    let gone = |tag: &Tag| tag.value("src").and_then(|src| beside(&plain(&src))).is_some_and(|path| !there(&path));
    let mut whole = String::with_capacity(done.len());
    let mut at = 0;
    for tag in tags(&done).iter().filter(|tag| tag.is("img") && gone(tag)) {
        whole.push_str(&done[at..tag.from]);
        whole.push_str(&tag.value("alt").unwrap_or_default().replace('<', "&lt;"));
        at = tag.to;
    }
    whole + &done[at..]
}

/// The pictures in one line, `![words](picture.png "title")`: where each starts,
/// its words and its address.
fn markdown_pictures(line: &str) -> Vec<(usize, &str, &str)> {
    let mut pictures = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("![") {
        rest = &rest[at + 2..];
        let from = line.len() - rest.len() - 2;
        let Some(middle) = rest.find("](") else { break };
        let (words, target) = (&rest[..middle], rest[middle + 2..].trim_start());
        let address = match target.strip_prefix('<') {
            Some(target) => target.split('>').next(),
            // Brackets may be part of a name, in pairs.
            None => {
                let mut depth = 0;
                let end = target.find(|c: char| {
                    depth += i32::from(c == '(') - i32::from(c == ')');
                    depth < 0 || c.is_whitespace()
                });
                end.map(|end| &target[..end])
            }
        };
        pictures.extend(address.map(|address| (from, words, address)));
    }
    pictures
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!DOCTYPE html><!-- <article>no</article> --><html lang="en"><head>
        <title>A page &amp; more | Site</title><meta property="og:title" content="A page &amp; more">
        <meta property="og:site_name" content='The Site'><meta property="article:published_time" content="2026-11-02T08:00:00Z">
        <style>p > a { color: red }</style><script>if (a < b) document.write("<article>x</article>")</script></head>
        <body class="x"><nav><ul><li><a href="/">Home</a></ul></nav>
        <article data-x="a > b"><header><p style="color:red" id=top>First 1 < 2 words.</p></header>
        <aside>Buy this <aside>now</aside> please</aside>
        <img src="data:image/gif;base64,R0" data-src="pics/a%20b.png?w=200" alt="A &quot;b&quot;">
        <img src="https://ads.example/x.gif"><button>Share</button><font color=red>Kept words</font>
        <a href="https://example.com/?a=1&amp;b=2" onclick="track()">A link</a>
        <table><tr><td colspan=2>Cell</td></tr></table></article><footer>Footer</footer></body></html>"#;

    #[test]
    fn only_the_article_is_left_of_a_saved_page() {
        let article = html(PAGE, &|_| true);
        assert_eq!((article.title.as_str(), article.site.as_str()), ("A page & more", "The Site"));
        assert_eq!(article.day, "2026-11-02");
        assert_eq!(article.pictures, ["pics/a b.png"]);
        let text = &article.text;
        for kept in [
            "<html lang=\"en\">",
            "<h1>A page &amp; more</h1>",
            "<p id=\"top\">First 1 < 2 words.</p>",
            "Kept words",
            "<img src=\"pics/a%20b.png?w=200\" alt=\"A &quot;b&quot;\">",
            "<td colspan=\"2\">Cell</td>",
            "<a href=\"https://example.com/?a=1&amp;b=2\">A link</a>",
        ] {
            assert!(text.contains(kept), "{kept} is missing from {text}");
        }
        for gone in
            ["Home", "Buy", "please", "Share", "Footer", "script", "style", "ads.example", "onclick", "font", "no<"]
        {
            assert!(!text.contains(gone), "{gone} is still in {text}");
        }
    }

    #[test]
    fn broken_pages_do_not_lose_their_words() {
        for (page, words) in [
            ("<p>One <b>two", "One <b>two"),
            ("just words", "just words"),
            ("<body><nav>Never closed <p>Words", "Words"),
            ("<p>1 < 2 and 3 > 2</p><", "1 < 2 and 3 > 2"),
            ("<p title=\"no end>Words</p>", ""),
            ("<svg/><p>Words</p>", "<p>Words</p>"),
            ("<body><article>Short</article><p>A much longer text outside of it.</p></body>", "much longer"),
            ("<!-- no end", ""),
            ("", ""),
        ] {
            let text = html(page, &|_| true).text;
            assert!(text.contains(words), "{page} became {text}");
        }
    }

    #[test]
    fn markdown_gives_its_details() {
        let page = "\u{feff}---\r\ntitle: \"A: note\"\r\nsource: https://www.example.com/a/b\r\ndate: 2026-12-01 10:00\r\n---\r\n\r\nWords ![a](b%20c.png \"t\") ![b](<d (e).png>) ![c](f(1).png)![d](http://x/y.png)\r\n\r\n```\r\n# no ![x](no.png)\r\n```\r\n<img src='g.png'>\r\n";
        let article = markdown(page, &|_| true);
        assert_eq!((article.title.as_str(), article.site.as_str()), ("A: note", "example.com"));
        assert_eq!(article.day, "2026-12-01");
        assert_eq!(article.pictures, ["b c.png", "d (e).png", "f(1).png", "g.png"]);
        assert!(article.text.starts_with("# A: note\n\nWords"), "{}", article.text);
        let article = markdown("Text\n\n# The *title* #\n\n---\nmore", &|_| true);
        assert_eq!(
            (article.title.as_str(), article.text.as_str()),
            ("The title", "Text\n\n# The *title* #\n\n---\nmore")
        );
        assert_eq!(markdown("", &|_| true).text, "");
    }

    #[test]
    fn missing_pictures_are_named() {
        let page = "<h1>\n<img src=\"logo.svg\" alt=\"Bob\">\n</h1>\n\nA ![A \u{c24} chart](a/b.png \"t\"), ![](c.png) and ![kept](d.png).\n[![badge](https://x.example/y.svg)](https://x.example) `![x](no.png)`\n\n```\n![x](no.png)\n```\n";
        let article = markdown(page, &|path| path == "d.png");
        assert_eq!(article.title, "Bob");
        assert_eq!(article.pictures, ["a/b.png", "c.png", "d.png", "no.png", "logo.svg"]);
        let expected = "<h1>\nBob\n</h1>\n\nA *Picture missing: A \u{c24} chart*, *Picture missing* and ![kept](d.png).\n[](https://x.example) `![x](no.png)`\n\n```\n![x](no.png)\n```\n";
        assert_eq!(article.text, expected);
        let article = html("<p>A <img src='a.png' alt='chart'></p>", &|_| false);
        assert!(article.text.contains("<p>A <em>Picture missing: chart</em></p>"), "{}", article.text);
        assert_eq!(article.pictures, ["a.png"]);
        for cut in (0..page.len()).filter(|&cut| page.is_char_boundary(cut)) {
            markdown(&page[..cut], &|_| false);
            markdown(&page[cut..], &|_| false);
        }
    }

    #[test]
    fn pictures_are_found_from_the_article() {
        assert_eq!(join("a/b", "../c/./d.png").unwrap(), "a/c/d.png");
        assert_eq!(join("", "d.png").unwrap(), "d.png");
        assert_eq!(join("a", "../../d.png"), None);
    }

    #[test]
    fn openings_are_the_first_words() {
        let page = "<h1>\n<img src=\"a.svg\" alt=\"Bob\">\n</h1>\n\n# Title of it\n\n*By A Writer, 24 May*\n\n**An engine**, with a [link](http://x) and `some_code`.\nIt goes on.\n\n```\nlet x = 1;\n```\n\n[![badge](b.svg)](http://y)\n\n> Quoted _words_ here";
        let (count, first) = opening(&markdown(page, &|_| true), true);
        assert_eq!(first, "An engine, with a link and some_code. It goes on. Quoted words here");
        assert_eq!(count, 3 + 5 + 8 + 3 + 3 + 3);
        let (count, first) = opening(&html(PAGE, &|_| true), false);
        assert!(first.starts_with("First 1 < 2 words."), "{first}");
        assert!(count > 8);
        let long = opening(&markdown(&"\u{c24}\u{c46} word ".repeat(400), &|_| true), true);
        assert_eq!(long.0, 800);
        assert!(long.1.ends_with("word\u{2026}") || long.1.ends_with("\u{c46}\u{2026}"), "{}", long.1);
        assert!(long.1.chars().count() <= MOST_OPENING + 1);
        for cut in (0..page.len()).filter(|&cut| page.is_char_boundary(cut)) {
            for text in [&page[..cut], &page[cut..]] {
                opening(&markdown(text, &|_| false), true);
                opening(&html(text, &|_| false), false);
            }
        }
        for odd in ["[", "![", "[](", "![](", "[a](", "[[a](b)", "!", "]("] {
            words_of(odd);
        }
    }

    #[test]
    fn nothing_makes_it_crash() {
        // Every beginning of a page, and the page without each of its letters.
        for cut in (0..PAGE.len()).filter(|&cut| PAGE.is_char_boundary(cut)) {
            html(&PAGE[..cut], &|_| true);
            html(&PAGE[cut..], &|_| true);
            markdown(&PAGE[cut..], &|_| true);
        }
        for odd in [
            "<\u{c24}",
            "<a \u{c24}=\u{c46}>",
            "<a ==>",
            "<a = b>",
            "&#xffffffff;&\u{c24};&;",
            "![](",
            "![](<",
            "<img src>",
            "<a href='",
        ] {
            html(odd, &|_| true);
            markdown(odd, &|_| true);
            plain(odd);
        }
    }
}
