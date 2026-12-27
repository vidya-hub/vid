//! Libraries on the internet with books and articles that are free to download
//! and keep. For
//! each: where to ask, and how to read the answer.

use crate::pages::wikipedia_file;
use vid_sync::json::Json;
use vid_sync::percent;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Gutenberg,
    Wikisource,
    Archive,
    /// The only one with articles.
    Wikipedia,
}

/// A book or an article that can be fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub title: String,
    /// Who wrote it, or for an article what it is about.
    pub author: String,
    /// Where it is; if it is not at the first address, at the next.
    pub addresses: Vec<String>,
    /// The name it is kept under. The same book always gets the same one.
    pub file: String,
}

/// Part of a list, and where it goes on.
#[derive(Debug, Default)]
pub struct Batch {
    pub offers: Vec<Offer>,
    pub next: Option<String>,
}

const GUTENBERG: &str = "https://www.gutenberg.org";
/// The books that the volunteers of the Telugu Wikisource have finished.
const READY: &str = "వర్గం:దింపుకొనదగిన పుస్తకాలు";
/// Scans by libraries. What anybody may upload is left out, because nobody
/// checks whether it is free.
const SCANS: &str = "mediatype:texts AND format:EPUB AND NOT access-restricted-item:true AND \
                     collection:(americana OR toronto OR europeanlibraries)";
const SCANS_ASKED: usize = 25;
const WIKIPEDIA: &str = "https://en.wikipedia.org/w/api.php?format=json&formatversion=2&action=query";

impl Source {
    pub const BOOKS: [Source; 3] = [Source::Gutenberg, Source::Wikisource, Source::Archive];

    pub fn name(self) -> &'static str {
        match self {
            Source::Gutenberg => "Project Gutenberg",
            Source::Wikisource => "Telugu Wikisource",
            Source::Archive => "Internet Archive",
            Source::Wikipedia => "Wikipedia",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Source::Gutenberg => "Classics, most in English",
            Source::Wikisource => "Telugu novels and poems",
            Source::Archive => "Old library books, scanned",
            Source::Wikipedia => "Articles in English",
        }
    }

    /// The whole list comes at once, so it is searched here. Telugu can then be
    /// found in English letters.
    pub fn whole(self) -> bool {
        self == Source::Wikisource
    }

    /// The address of its list: the books most people want, or those that match.
    pub fn ask(self, words: &str) -> String {
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        match self {
            Source::Gutenberg if words.is_empty() => format!("{GUTENBERG}/ebooks/search.opds/?sort_order=downloads"),
            Source::Gutenberg => format!("{GUTENBERG}/ebooks/search.opds/?query={}", percent(&words)),
            Source::Wikisource => format!(
                "https://te.wikisource.org/w/api.php?format=json&formatversion=2&action=query&list=categorymembers\
                 &cmlimit=500&cmnamespace=0&cmtitle={}",
                percent(READY)
            ),
            Source::Archive => {
                let wanted = if words.is_empty() {
                    SCANS.to_owned()
                } else {
                    format!("(title:({words}) OR creator:({words})) AND {SCANS}")
                };
                let fields = "fl[]=identifier&fl[]=title&fl[]=creator&sort[]=downloads+desc&output=json";
                let query = percent(&wanted);
                format!("https://archive.org/advancedsearch.php?q={query}&{fields}&rows={SCANS_ASKED}&page=1")
            }
            Source::Wikipedia => {
                // Without words: the best ones, those that most others lead to first.
                let (wanted, order) = match words.as_str() {
                    "" => ("incategory:\"Featured articles\"", "&gsrsort=incoming_links_desc"),
                    words => (words, ""),
                };
                let list = "generator=search&gsrlimit=25&gsrnamespace=0&prop=description";
                format!("{WIKIPEDIA}&{list}{order}&gsrsearch={}", percent(wanted))
            }
        }
    }

    /// Reads the answer that came from an address.
    pub fn read(self, address: &str, text: &str) -> Result<Batch, String> {
        match self {
            Source::Gutenberg => gutenberg(text),
            Source::Wikisource => wikisource(text),
            Source::Archive => archive(address, text),
            Source::Wikipedia => wikipedia(address, text),
        }
    }
}

const ODD: &str = "The site has changed how it answers.";

fn gutenberg(text: &str) -> Result<Batch, String> {
    if !text.contains("<feed") {
        return Err(ODD.into());
    }
    let mut entries = text.split("<entry>");
    let head = entries.next().unwrap_or_default();
    let next =
        head.split("<link ").find(|link| link.contains("rel=\"next\"")).and_then(|link| between(link, "href=\"", "\""));
    let next = next.map(plain).filter(|next| next.starts_with('/')).map(|next| GUTENBERG.to_owned() + &next);
    let offer = |entry: &str| {
        // Lists of authors and subjects stand between the books.
        let number = between(entry, "href=\"/ebooks/", ".opds")?;
        if number.is_empty() || !number.bytes().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        let title = plain(between(entry, "<title>", "</title>")?);
        let author = between(entry, "<content type=\"text\">", "</content>").map(plain).unwrap_or_default();
        // Said instead of an author when none is known.
        let author = if author.ends_with(" downloads") { String::new() } else { author };
        let address = |kind: &str| format!("{GUTENBERG}/ebooks/{number}.epub.{kind}");
        Some(Offer {
            file: file(&title, &author, ""),
            title,
            author,
            addresses: vec![address("images"), address("noimages")],
        })
    };
    Ok(Batch { offers: entries.filter_map(offer).collect(), next })
}

fn wikisource(text: &str) -> Result<Batch, String> {
    let json = Json::read(text)?;
    let Some(Json::List(pages)) = json.go("query.categorymembers") else { return Err(ODD.into()) };
    let offer = |page: &Json| {
        let title = page.step("title")?.words()?;
        let address = format!("https://ws-export.wmcloud.org/?format=epub&lang=te&page={}", percent(&title));
        Some(Offer { file: file(&title, "", ""), title, author: String::new(), addresses: vec![address] })
    };
    Ok(Batch { offers: pages.iter().filter_map(offer).collect(), next: None })
}

fn archive(address: &str, text: &str) -> Result<Batch, String> {
    let json = Json::read(text)?;
    let Some(Json::List(books)) = json.go("response.docs") else { return Err(ODD.into()) };
    let first = |json: &Json| json.words().or_else(|| json.step("0")?.words());
    let offer = |book: &Json| {
        let id = book.step("identifier")?.words()?;
        let title = clean(&book.step("title").and_then(first)?);
        let author = book.step("creator").and_then(first).map_or(String::new(), |name| person(&name));
        let at = percent(&id);
        Some(Offer {
            // It has many editions of the same book.
            file: file(&title, &author, &id),
            title,
            author,
            addresses: vec![format!("https://archive.org/download/{at}/{at}.epub")],
        })
    };
    let more = address.rsplit_once("&page=").and_then(|(rest, page)| Some((rest, page.parse::<usize>().ok()?)));
    let all = json.go("response.numFound").and_then(Json::words).and_then(|all| all.parse().ok()).unwrap_or(0);
    let next =
        more.filter(|(_, page)| page * SCANS_ASKED < all).map(|(rest, page)| format!("{rest}&page={}", page + 1));
    Ok(Batch { offers: books.iter().filter_map(offer).collect(), next })
}

fn wikipedia(address: &str, text: &str) -> Result<Batch, String> {
    let json = Json::read(text)?;
    // It leaves the list out when there is nothing in it.
    let none = json.step("batchcomplete").is_some() && json.step("query").is_none();
    let pages = match json.go("query.pages") {
        Some(Json::List(pages)) => &pages[..],
        _ if none => &[],
        _ => return Err(ODD.into()),
    };
    let mut offers: Vec<(usize, Offer)> = pages
        .iter()
        .filter_map(|page| {
            let words = |name| page.step(name).and_then(Json::words);
            let title = words("title")?;
            let place = words("index").and_then(|place| place.parse().ok()).unwrap_or(usize::MAX);
            let offer = Offer {
                file: wikipedia_file(&title),
                author: words("description").unwrap_or_default(),
                addresses: vec![format!("{WIKIPEDIA}&prop=extracts&redirects=1&titles={}", percent(&title))],
                title,
            };
            Some((place, offer))
        })
        .collect();
    // They come in the order of their numbers, not of how well they fit.
    offers.sort_by_key(|(place, _)| *place);
    let start = address.split("&gsroffset=").next().unwrap_or(address);
    let next = json.go("continue.gsroffset").and_then(Json::words).map(|at| format!("{start}&gsroffset={at}"));
    Ok(Batch { offers: offers.into_iter().map(|(_, offer)| offer).collect(), next })
}

fn between<'a>(text: &'a str, from: &str, to: &str) -> Option<&'a str> {
    Some(text.split_once(from)?.1.split_once(to)?.0)
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text out of XML.
fn plain(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        words.push_str(before);
        let sign = after.split_once(';').filter(|(name, _)| name.len() <= 8).and_then(|(name, after)| {
            let number = |digits: &str, base| u32::from_str_radix(digits, base).ok().and_then(char::from_u32);
            let sign = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => match name.strip_prefix("#x") {
                    Some(digits) => number(digits, 16)?,
                    None => number(name.strip_prefix('#')?, 10)?,
                },
            };
            Some((sign, after))
        });
        match sign {
            Some((sign, after)) => {
                words.push(sign);
                rest = after;
            }
            None => {
                words.push('&');
                rest = after;
            }
        }
    }
    words.push_str(rest);
    clean(&words)
}

/// "Doyle, Arthur Conan, Sir, 1859-1930, author" becomes "Arthur Conan Doyle".
fn person(name: &str) -> String {
    let mut parts = name.split(',').map(str::trim).filter(|part| !part.is_empty());
    let family = parts.next().unwrap_or_default();
    match parts.next().filter(|given| !given.contains(|letter: char| letter.is_ascii_digit())) {
        Some(given) => format!("{given} {family}"),
        None => family.to_owned(),
    }
}

fn file(title: &str, author: &str, mark: &str) -> String {
    name(title, author, mark) + ".epub"
}

/// A name that the drive can hold and people can read, without its ending.
pub fn name(title: &str, author: &str, mark: &str) -> String {
    let tame = |text: &str, most: usize| {
        let letters = text.chars().map(|letter| match letter {
            '"' | '*' | ':' | '<' | '>' | '?' | '\\' | '|' | '/' => ' ',
            _ if letter.is_control() => ' ',
            _ => letter,
        });
        let mut name = String::new();
        for letter in clean(&letters.collect::<String>()).chars() {
            if name.len() + letter.len_utf8() > most {
                break;
            }
            name.push(letter);
        }
        name.trim_matches(['.', ' ']).to_owned()
    };
    let mut name = tame(title, 120);
    if name.is_empty() {
        name.push_str("Book");
    }
    let author = tame(author, 60);
    if !author.is_empty() {
        name = format!("{name} - {author}");
    }
    let mark = tame(mark, 60);
    if !mark.is_empty() {
        name = format!("{name} ({mark})");
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gutenberg_lists_are_read() {
        let text = r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom">
<link rel="next" title="Next Page" type="a" href="/ebooks/search.opds/?query=alice&amp;start_index=26"/>
<entry><title>Subjects</title><link rel="subsection" href="/ebooks/subjects/search.opds/?query=alice"/></entry>
<entry><title>Alice&#39;s &amp;
 Friends: A &#x201c;Tale&#8221;</title><content type="text">Lewis Carroll</content>
<link type="x" rel="subsection" href="/ebooks/11.opds"/></entry>
<entry><title>Laws</title><content type="text">71272 downloads</content><link href="/ebooks/5.opds"/></entry></feed>"#;
        let batch = Source::Gutenberg.read("", text).unwrap();
        assert_eq!(batch.offers.len(), 2);
        let book = &batch.offers[0];
        assert_eq!((&*book.title, &*book.author), ("Alice's & Friends: A “Tale”", "Lewis Carroll"));
        assert_eq!(book.addresses[0], "https://www.gutenberg.org/ebooks/11.epub.images");
        assert_eq!(book.file, "Alice's & Friends A “Tale” - Lewis Carroll.epub");
        assert_eq!(batch.offers[1].author, "");
        assert_eq!(batch.next.unwrap(), "https://www.gutenberg.org/ebooks/search.opds/?query=alice&start_index=26");
        // Nothing found, and something else that answers.
        let none = "<feed><entry><title>No records found.</title><link href=\"/ebooks.opds/\"/></entry></feed>";
        assert!(Source::Gutenberg.read("", none).unwrap().offers.is_empty());
        assert!(Source::Gutenberg.read("", "<html>Sign in to this network</html>").is_err());
    }

    #[test]
    fn telugu_books_are_read() {
        let text = r#"{"batchcomplete":true,"query":{"categorymembers":[
            {"pageid":1,"ns":0,"title":"కన్యాశుల్కము"},{"pageid":2,"ns":0,"title":"గురుజాడలు/కవితలు"}]}}"#;
        let batch = Source::Wikisource.read("", text).unwrap();
        assert_eq!(batch.offers[1].file, "గురుజాడలు కవితలు.epub");
        assert!(batch.offers[0].addresses[0].ends_with("&page=%E0%B0%95%E0%B0%A8%E0%B1%8D%E0%B0%AF%E0%B0%BE%E0%B0%B6%E0%B1%81%E0%B0%B2%E0%B1%8D%E0%B0%95%E0%B0%AE%E0%B1%81"));
        assert!(batch.next.is_none() && Source::Wikisource.whole());
        assert!(Source::Wikisource.read("", "{}").is_err());
        assert!(Source::Wikisource.read("", "<html>").is_err());
    }

    #[test]
    fn scans_are_read_page_by_page() {
        let text = r#"{"response":{"numFound":39,"start":0,"docs":[
            {"identifier":"adventures00doyl","title":"The adventures","creator":["Doyle, Arthur Conan, Sir, 1859-1930","P"]},
            {"identifier":"b","title":["One","Two"]},{"title":"without a number"}]}}"#;
        let first = Source::Archive.ask("  sherlock   holmes ");
        assert!(first.contains("title%3A%28sherlock%20holmes%29") && first.contains("NOT%20access-restricted"));
        let batch = Source::Archive.read(&first, text).unwrap();
        assert_eq!(batch.offers.len(), 2);
        assert_eq!(batch.offers[0].file, "The adventures - Arthur Conan Doyle (adventures00doyl).epub");
        assert_eq!((&*batch.offers[1].title, &*batch.offers[1].author), ("One", ""));
        let next = batch.next.unwrap();
        assert!(next.ends_with("&page=2"));
        assert!(Source::Archive.read(&next, text).unwrap().next.is_none());
    }

    #[test]
    fn wikipedia_is_read_in_the_right_order() {
        let text = r#"{"batchcomplete":true,"continue":{"gsroffset":25,"continue":"gsroffset||"},"query":{"pages":[
            {"title":"Bird","index":2,"description":"Animal"},{"title":"E Ink?","index":1}]}}"#;
        let first = Source::Wikipedia.ask("");
        assert!(first.contains("incategory%3A%22Featured%20articles%22"));
        let batch = Source::Wikipedia.read(&first, text).unwrap();
        assert_eq!((&*batch.offers[0].title, &*batch.offers[1].author), ("E Ink?", "Animal"));
        assert_eq!(batch.offers[0].file, "E Ink - Wikipedia.md");
        let next = batch.next.unwrap();
        assert_eq!(next, format!("{first}&gsroffset=25"));
        let after = Source::Wikipedia.read(&next, &text.replace("25", "50")).unwrap().next.unwrap();
        assert_eq!(after, format!("{first}&gsroffset=50"));
        assert!(Source::Wikipedia.read("", r#"{"batchcomplete":true}"#).unwrap().offers.is_empty());
        assert!(Source::Wikipedia.read("", "{}").is_err());
    }

    #[test]
    fn names_of_people_and_files_are_tidied() {
        assert_eq!(person("Doyle, Arthur Conan, 1859-1930, author"), "Arthur Conan Doyle");
        assert_eq!(person("Plato"), "Plato");
        assert_eq!(person("Homer, 800-700"), "Homer");
        assert_eq!(file("../..", "", ""), "Book.epub");
        assert_eq!(file(".hidden/a:b?", "", ""), "hidden a b.epub");
        let long = file(&"తెలుగు ".repeat(80), &"name ".repeat(80), &"x".repeat(300));
        assert!(long.len() < 255 && long.ends_with(").epub"), "{long}");
        assert_eq!(plain("a & b &bogus; &#0; &#xD800;"), "a & b &bogus; \u{0} &#xD800;".trim());
    }
}
