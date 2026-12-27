//! Articles from the open internet: a page of Wikipedia, or any page whose
//! address the reader types. Both are kept as Markdown, without their pictures.

use crate::articles::day;
use crate::sources::name;
use vid_sync::clean::{self, Article};
use vid_sync::json::Json;
use vid_sync::markdown::{follow, markdown_of};
use vid_sync::percent;

/// An article, ready to be kept.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    pub site: String,
    /// The same page always gets the same name.
    pub file: String,
    pub text: String,
}

/// A page with fewer words is only a frame that a browser would fill.
const FEWEST: u32 = 15;
const NO_TEXT: &str = "There is no text on this page that vid can read.";
/// Where the text of a Wikipedia article ends, and lists for scholars begin.
const ENDS: [&str; 11] = [
    "See also",
    "References",
    "Notes",
    "Notes and references",
    "References and notes",
    "Citations",
    "Footnotes",
    "Bibliography",
    "Sources",
    "Further reading",
    "External links",
];

/// The whole address for what was typed, or None if it cannot be one.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let start = typed.get(..8).unwrap_or(typed).to_ascii_lowercase();
    let rest = &typed[["https://", "http://"].iter().find(|way| start.starts_with(*way)).map_or(0, |way| way.len())..];
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    let parts = name.split('.').count();
    let fine = parts > 1
        && name.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        && host[name.len()..].chars().skip(1).all(|digit| digit.is_ascii_digit())
        && rest.chars().all(|letter| letter.is_ascii_graphic());
    fine.then(|| format!("https://{rest}"))
}

/// "https://www.example.com/a" becomes "example.com".
fn host(address: &str) -> &str {
    let host = address.trim_start_matches("https://").split(['/', '?', '#']).next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host)
}

/// The article on a page of the internet, as Markdown.
pub fn web(address: &str, text: &str) -> Result<Page, String> {
    if text.starts_with("%PDF") || text.starts_with("PK\u{3}\u{4}") || text.contains('\0') {
        return Err("This is a file and not a page.".into());
    }
    let tags = ["<!doctype", "<html", "<body", "<head"];
    let start: String = text.chars().take(4000).collect::<String>().to_ascii_lowercase();
    let mut article = if tags.iter().any(|tag| start.contains(tag)) {
        markdown_of(text, address)
    } else {
        clean::markdown(text, &|_| false)
    };
    if article.title.is_empty() {
        article.title = address.trim_end_matches('/').rsplit('/').next().unwrap_or_default().to_owned();
    }
    if article.site.is_empty() {
        article.site = host(address).to_owned();
    }
    let file = name(&article.title, host(address), "") + ".md";
    finish(article, address, file)
}

/// With where it is from under its title.
fn finish(mut article: Article, address: &str, file: String) -> Result<Page, String> {
    if clean::opening(&article, true).0 < FEWEST {
        return Err(NO_TEXT.into());
    }
    let day = day(&article.day);
    if host(address).ends_with("wikipedia.org") {
        article.text = before_the_end(&article.text).to_owned();
    }
    let link = address.replace('(', "%28").replace(')', "%29");
    let from =
        format!("*[{}]({link}){}{day}*", article.site.replace(['[', ']'], ""), if day.is_empty() { "" } else { ", " });
    let text = match article.text.split_once("\n\n") {
        Some((title, rest)) if title.starts_with("# ") => format!("{title}\n\n{from}\n\n{rest}"),
        _ => article.text,
    };
    Ok(Page { title: article.title, site: article.site, file, text })
}

/// Where a page sends its readers on, if that is all it does.
pub fn forward(address: &str, text: &str) -> Option<String> {
    if text.len() > 4000 {
        return None;
    }
    let refresh = text.to_ascii_lowercase().find("http-equiv=\"refresh\"")?;
    let content = text.get(refresh..)?.split("content=\"").nth(1)?.split('"').next()?;
    let at = content.to_ascii_lowercase().find("url=")?;
    let link = content.get(at + 4..)?.trim_matches(['\'', ' ']);
    follow(address, link).and_then(|next| self::address(&next)).filter(|next| next != address)
}

/// The article in Wikipedia's answer.
pub fn wikipedia(text: &str) -> Result<Page, String> {
    let json = Json::read(text)?;
    let page = json.go("query.pages.0").ok_or("Wikipedia has changed how it answers.")?;
    let words = |name| page.step(name).and_then(Json::words).unwrap_or_default();
    let (title, text) = (words("title"), words("extract"));
    let plain = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;");
    let head =
        format!("<title>{}</title><meta property=\"og:site_name\" content=\"Wikipedia\"><article>", plain(&title));
    let address = format!("https://en.wikipedia.org/wiki/{}", percent(&title.replace(' ', "_")));
    let article = markdown_of(&format!("{head}{text}</article>"), &address);
    finish(article, &address, wikipedia_file(&title))
}

/// The name its article is kept under.
pub fn wikipedia_file(title: &str) -> String {
    name(title, "Wikipedia", "") + ".md"
}

fn before_the_end(text: &str) -> &str {
    let end = |&(at, _): &(usize, &str)| {
        let heading = text[at + 4..].lines().next().unwrap_or_default();
        ENDS.contains(&heading.trim())
    };
    text.match_indices("\n## ").find(end).map_or(text, |(at, _)| &text[..=at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_addresses_become_whole_ones() {
        for (typed, whole) in [
            (" example.com ", "https://example.com"),
            ("http://a.example.com/B?c=d#e", "https://a.example.com/B?c=d#e"),
            ("HTTPS://example.com:8443/", "https://example.com:8443/"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(whole));
        }
        for odd in ["", "word", "two words.com", "a@b.com", "file:///etc/passwd", ".com", "a..b", "b.com:x", "https://"]
        {
            assert_eq!(address(odd), None, "{odd}");
        }
    }

    #[test]
    fn a_page_becomes_its_article() {
        let words = "Many words make a sentence that is worth reading on paper. ".repeat(4);
        let text = format!(
            "<!DOCTYPE html><html><head><title>A page: news</title></head><body><nav>Menu</nav><article><h1>A page</h1>\
             <p>{words}<img src=\"a.png\" alt=\"A cat\"></p></article><script>bad()</script></body></html>"
        );
        let page = web("https://www.example.com/a", &text).unwrap();
        assert_eq!((&*page.title, &*page.site), ("A page", "example.com"));
        assert_eq!(page.file, "A page - example.com.md");
        assert!(page.text.contains("worth reading"));
        for gone in ["Menu", "bad()", "Picture missing", "A cat"] {
            assert!(!page.text.contains(gone), "{gone}");
        }
        assert!(
            page.text.starts_with("# A page\n\n*[example.com](https://www.example.com/a)*\n\nMany"),
            "{}",
            page.text
        );
        // Text that is no web page, such as a README.
        let page = web("https://example.com/x/README.md", &format!("# Read me\n\n{words}")).unwrap();
        assert_eq!((&*page.title, &*page.file), ("Read me", "Read me - example.com.md"));
        for bad in ["%PDF-1.7", "<html><body>Please enable JavaScript.</body></html>", ""] {
            assert!(web("https://example.com", bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_page_that_only_leads_on_is_followed() {
        let page = |link: &str| format!("<meta http-equiv=\"refresh\" content=\"0; url={link}\"><a>Click</a>");
        let to = |link| forward("https://a.com/b/c.html", &page(link));
        assert_eq!(to("https://a.com/b/c/").as_deref(), Some("https://a.com/b/c/"));
        assert_eq!(to("../d").as_deref(), Some("https://a.com/d"));
        assert_eq!(to("http://a.com/b/c.html"), None, "not in circles");
        assert_eq!(to("file:///etc/passwd"), None);
        assert_eq!(forward("https://a.com", "<p>Nothing</p>"), None);
    }

    #[test]
    fn wikipedia_ends_before_its_references() {
        let words = "Electronic paper reflects light in the way that ordinary ink on paper does. ".repeat(3);
        let text = format!(
            r#"{{"query":{{"pages":[{{"title":"R&D","extract":"<p>{words}</p><h2 data-x=\"\">Uses</h2><p>Kindle.</p><h2 data-x=\"y\">See also</h2><ul><li>Bird</li></ul>"}}]}}}}"#
        );
        let page = wikipedia(&text).unwrap();
        assert_eq!((&*page.title, &*page.site), ("R&D", "Wikipedia"));
        assert_eq!(page.file, wikipedia_file("R&D"));
        assert!(page.text.contains("Kindle.") && !page.text.contains("Bird") && !page.text.contains("data-x"));
        assert!(wikipedia(r#"{"query":{"pages":[{"title":"None","missing":true}]}}"#).is_err());
        assert!(wikipedia("<html>Sign in to this network</html>").is_err());
    }
}
