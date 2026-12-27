//! Turns a web page into a Markdown article, in two steps: find the article
//! among everything else on the page, then write its elements as Markdown.
//!
//! The first step scores paragraphs, as the reading views of browsers do: long
//! ones with commas and few links are the text, and what holds most of them is
//! the article.

use crate::clean::{Article, Tag, about, entities, partner, tags};

/// Never part of an article, with everything inside them.
const DROPPED: [&str; 28] = [
    "script",
    "style",
    "nav",
    "footer",
    "aside",
    "form",
    "button",
    "iframe",
    "svg",
    "noscript",
    "template",
    "select",
    "object",
    "video",
    "audio",
    "canvas",
    "dialog",
    "head",
    "input",
    "textarea",
    "embed",
    "menu",
    "annotation",
    "annotation-xml",
    "link",
    "meta",
    "title",
    "rt",
];
/// Words in the class or id of what is around an article.
const AROUND: [&str; 52] = [
    "ad",
    "ads",
    "advert",
    "advertisement",
    "ambox",
    "banner",
    "breadcrumb",
    "breadcrumbs",
    "catlinks",
    "comment",
    "comments",
    "consent",
    "cookie",
    "cookies",
    "disqus",
    "editsection",
    "footer",
    "hatnote",
    "infobox",
    "lineno",
    "masthead",
    "menu",
    "modal",
    "nav",
    "navbar",
    "navbox",
    "navigation",
    "newsletter",
    "noprint",
    "outbrain",
    "pager",
    "pagination",
    "popup",
    "print",
    "promo",
    "recirculation",
    "recommended",
    "reflist",
    "related",
    "share",
    "sharing",
    "sidebar",
    "signup",
    "sistersitebox",
    "social",
    "sponsor",
    "sponsored",
    "subscribe",
    "subscription",
    "taboola",
    "toc",
    "toolbar",
];
const ROLES: [&str; 9] =
    ["navigation", "complementary", "banner", "contentinfo", "search", "dialog", "alert", "menu", "menubar"];
const VOID: [&str; 13] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];
/// Elements that start a line of their own.
const BLOCKS: [&str; 40] = [
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "thead",
    "tr",
    "ul",
];
/// Deeper pages are made flatter, so that no page can use up the memory.
const DEEPEST: usize = 120;
/// Text of an article that is long enough to be one.
const ENOUGH: usize = 500;

struct Node<'a> {
    parent: usize,
    /// In small letters; empty for text.
    name: String,
    tag: Option<Tag<'a>>,
    text: String,
    kids: Vec<usize>,
    /// Not part of the article.
    gone: bool,
    /// How many letters are inside, how many of them in links, and how many commas.
    letters: usize,
    linked: usize,
    commas: usize,
    /// Something inside starts a line of its own.
    blocks: bool,
}

impl Node<'_> {
    fn is(&self, names: &[&str]) -> bool {
        names.contains(&self.name.as_str())
    }

    fn value(&self, name: &str) -> Option<String> {
        self.tag.as_ref()?.value(name)
    }

    /// How much of the text only leads elsewhere.
    fn links(&self) -> f32 {
        self.linked as f32 / self.letters.max(1) as f32
    }

    /// The words of its class and id, also of names like "shareBar" and "post__nav".
    fn words(&self) -> Vec<String> {
        let mut words = vec![String::new()];
        for name in ["class", "id"].iter().filter_map(|name| self.value(name)) {
            let mut small = false;
            for letter in name.chars().chain([' ']) {
                if !letter.is_alphanumeric() || (letter.is_uppercase() && small) {
                    words.push(String::new());
                }
                small = letter.is_lowercase();
                if letter.is_alphanumeric()
                    && let Some(word) = words.last_mut()
                {
                    word.extend(letter.to_lowercase());
                }
            }
        }
        words.retain(|word| !word.is_empty());
        words
    }
}

struct Tree<'a> {
    nodes: Vec<Node<'a>>,
}

/// Finds the article on a page and writes it as Markdown. `address` is where the
/// page is, for the links that only make sense there.
pub fn markdown_of(page: &str, address: &str) -> Article {
    let tags = tags(page);
    let (mut title, site, day) = about(page, &tags);
    let mut tree = Tree::read(page, &tags);
    tree.measure();
    // The heading of a page is its title without the name of the site.
    let headings: Vec<String> =
        (0..tree.nodes.len()).filter(|&i| tree.nodes[i].is(&["h1", "h2"])).map(|i| tree.plain(i)).collect();
    let better = headings.iter().find(|heading| heading.chars().count() > 3 && title.starts_with(heading.as_str()));
    if let Some(better) = better {
        title.clone_from(better);
    } else if !site.is_empty() {
        for sign in [" | ", " - ", " \u{2013} ", " \u{2014} ", ": "] {
            let short = title.strip_suffix(&format!("{sign}{site}"));
            let short = short.or_else(|| title.strip_prefix(&format!("{site}{sign}")));
            if let Some(short) = short.map(str::to_owned) {
                title = short;
            }
        }
    }
    let write = |tree: &Tree| Writer { tree, title: &title, address }.article(&tree.article());
    let whole = write(&tree);
    tree.drop_what_is_around();
    tree.measure();
    let mut text = write(&tree);
    // If hardly anything is left, the names on this page mean something else.
    if text.len() < ENOUGH && whole.len() > text.len() * 2 {
        text = whole;
    }
    if !title.is_empty() {
        text = format!("# {}\n\n{text}", escape(&title));
    }
    Article { title, site, day, text, pictures: Vec::new() }
}

impl<'a> Tree<'a> {
    fn read(page: &'a str, tags: &[Tag<'a>]) -> Tree<'a> {
        let root = Node {
            parent: 0,
            name: "html".into(),
            tag: None,
            text: String::new(),
            kids: Vec::new(),
            gone: false,
            letters: 0,
            linked: 0,
            commas: 0,
            blocks: true,
        };
        let mut tree = Tree { nodes: vec![root] };
        let mut open = vec![0];
        let (mut at, mut skip) = (0, 0);
        for (i, tag) in tags.iter().enumerate() {
            if i < skip {
                continue;
            }
            tree.add(&open, None, &page[at.min(tag.from)..tag.from]);
            at = tag.to;
            let name = tag.name.to_ascii_lowercase();
            if name.starts_with(['!', '?']) {
                continue;
            }
            if tag.closing {
                tree.close(&mut open, &name);
                continue;
            }
            if DROPPED.contains(&name.as_str()) {
                if let Some(close) = partner(tags, i).filter(|_| !VOID.contains(&name.as_str())) {
                    (at, skip) = (tags[close].to, close + 1);
                }
                continue;
            }
            tree.make_room(&mut open, &name);
            let node = tree.add(&open, Some(*tag), "");
            if !VOID.contains(&name.as_str()) && open.len() < DEEPEST {
                open.push(node);
            }
        }
        tree.add(&open, None, &page[at.min(page.len())..]);
        tree.drop_hidden();
        tree
    }

    fn add(&mut self, open: &[usize], tag: Option<Tag<'a>>, text: &str) -> usize {
        let parent = open.last().copied().unwrap_or(0);
        if tag.is_none() && text.is_empty() {
            return parent;
        }
        let at = self.nodes.len();
        self.nodes.push(Node {
            parent,
            name: tag.map_or(String::new(), |tag| tag.name.to_ascii_lowercase()),
            tag,
            text: entities(text),
            kids: Vec::new(),
            gone: false,
            letters: 0,
            linked: 0,
            commas: 0,
            blocks: false,
        });
        self.nodes[parent].kids.push(at);
        at
    }

    /// Ends the innermost open element with one of these names, unless it is
    /// outside one of `walls`.
    fn end(&self, open: &mut Vec<usize>, names: &[&str], walls: &[&str]) {
        for depth in (1..open.len()).rev() {
            let node = &self.nodes[open[depth]];
            if node.is(names) {
                return open.truncate(depth);
            }
            if node.is(walls) {
                return;
            }
        }
    }

    fn close(&self, open: &mut Vec<usize>, name: &str) {
        let walls: &[&str] = match name {
            "li" => &["ul", "ol"],
            "td" | "th" | "tr" | "tbody" | "thead" => &["table"],
            name if BLOCKS.contains(&name) => &["td", "th"],
            // A forgotten sign inside a paragraph does not end more than that.
            _ => &["p", "li", "td", "th", "div", "section", "blockquote"],
        };
        self.end(open, &[name], walls);
    }

    /// Many elements end where the next one starts.
    fn make_room(&self, open: &mut Vec<usize>, name: &str) {
        let boxes = ["div", "section", "article", "main", "blockquote", "li", "td", "th", "table", "body"];
        match name {
            "li" => self.end(open, &["li"], &["ul", "ol"]),
            "dt" | "dd" => self.end(open, &["dt", "dd"], &["dl"]),
            "td" | "th" => self.end(open, &["td", "th"], &["tr", "table"]),
            "tr" => self.end(open, &["tr"], &["table"]),
            "tbody" | "thead" | "tfoot" => self.end(open, &["tbody", "thead", "tfoot"], &["table"]),
            name if BLOCKS.contains(&name) => self.end(open, &["p"], &boxes),
            _ => {}
        }
    }

    fn drop_hidden(&mut self) {
        for node in &mut self.nodes[1..] {
            let style = node.value("style").unwrap_or_default().replace(' ', "").to_ascii_lowercase();
            // Formulas are hidden for some readers, and written out next to it.
            let hidden = node.value("hidden").is_some()
                || style.contains("display:none")
                || (node.value("aria-hidden").as_deref() == Some("true") && !node.is(&["math"]));
            node.gone = hidden || node.value("role").is_some_and(|role| ROLES.contains(&role.as_str()));
        }
    }

    fn drop_what_is_around(&mut self) {
        let all = self.nodes[0].letters;
        for i in 1..self.nodes.len() {
            let node = &self.nodes[i];
            // Whatever it is called, most of a page is not beside the point.
            let small = node.letters * 5 < all * 2;
            let words = if small && node.tag.is_some() { node.words() } else { Vec::new() };
            let around = words.iter().any(|word| AROUND.contains(&word.as_str()));
            self.nodes[i].gone |= around && !self.inside(i, &["pre", "code", "h1"]);
        }
        // Lists and boxes that are little more than links.
        for i in 1..self.nodes.len() {
            let node = &self.nodes[i];
            let list = node.is(&["ul", "ol", "div", "section", "table", "header"]);
            self.nodes[i].gone |= list && node.links() > 0.7 && node.commas < 10 && node.letters < ENOUGH;
        }
    }

    fn inside(&self, mut at: usize, names: &[&str]) -> bool {
        while at != 0 {
            if self.nodes[at].is(names) {
                return true;
            }
            at = self.nodes[at].parent;
        }
        false
    }

    fn measure(&mut self) {
        for node in &mut self.nodes {
            let count = |text: &str| text.split_whitespace().map(str::len).sum();
            node.letters = if node.gone { 0 } else { count(&node.text) };
            node.commas = if node.gone { 0 } else { node.text.matches([',', '\u{60c}', '\u{3001}']).count() };
            (node.linked, node.blocks) = (0, false);
        }
        // What is inside comes after what it is inside of.
        for i in (1..self.nodes.len()).rev() {
            let node = &self.nodes[i];
            if node.gone {
                continue;
            }
            let (parent, letters, commas) = (node.parent, node.letters, node.commas);
            let linked = if node.name == "a" { letters } else { node.linked };
            let blocks = node.blocks || node.is(&BLOCKS);
            let parent = &mut self.nodes[parent];
            // Nothing counts that is inside something that is gone.
            if !parent.gone {
                parent.letters += letters;
                parent.commas += commas;
                parent.linked += linked;
                parent.blocks |= blocks;
            }
        }
    }

    /// The elements that make up the article, in their order.
    fn article(&self) -> Vec<usize> {
        let all = self.nodes[0].letters;
        let enough = |i: &usize| self.nodes[*i].letters > ENOUGH || self.nodes[*i].letters * 5 > all * 2;
        let largest = |name: &str| {
            let named = (1..self.nodes.len()).filter(|&i| self.nodes[i].name == name && !self.nodes[i].gone);
            named.max_by_key(|&i| self.nodes[i].letters).filter(enough)
        };
        // The page says it itself. A front page has many of them, all small.
        if let Some(article) = largest("article") {
            return vec![article];
        }
        let area = largest("main").unwrap_or(0);
        let scores = self.scores(area);
        let Some(mut best) = (1..scores.len()).max_by(|&a, &b| scores[a].total_cmp(&scores[b])) else {
            return vec![area];
        };
        if scores[best] <= 0.0 {
            return vec![area];
        }
        let top = scores[best];
        // The text may be spread over several boxes in a larger one.
        while best != area && self.nodes[best].parent != 0 && scores[self.nodes[best].parent] > top * 0.75 {
            best = self.nodes[best].parent;
        }
        if best == area {
            return vec![area];
        }
        let parent = self.nodes[best].parent;
        let belongs = |&i: &usize| {
            let node = &self.nodes[i];
            let text = node.name == "p" && node.letters > 80 && node.links() < 0.25;
            let heading = node.is(&["h1", "h2", "h3", "header"]);
            i == best || !node.gone && (scores[i] > (top * 0.2).max(10.0) || text || heading)
        };
        let found: Vec<usize> = self.nodes[parent].kids.iter().copied().filter(belongs).collect();
        let size: usize = found.iter().map(|&i| self.nodes[i].letters).sum();
        // Better too much than half of it.
        if area != 0 && size * 2 < self.nodes[area].letters { vec![area] } else { found }
    }

    fn scores(&self, area: usize) -> Vec<f32> {
        let mut scores = vec![0.0f32; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            let text = node.is(&["p", "pre", "blockquote"]) || node.is(&["div", "td", "section"]) && !node.blocks;
            if !text || node.gone || node.letters < 25 || !(area == 0 || self.is_in(i, area)) {
                continue;
            }
            let points = 1.0 + node.commas as f32 + (node.letters / 100).min(3) as f32;
            let (mut at, mut share) = (node.parent, 1.0);
            for level in 1..5 {
                scores[at] += points * share;
                share = 1.0 / (level as f32 * 2.0);
                if at == area || at == 0 {
                    break;
                }
                at = self.nodes[at].parent;
            }
        }
        for (score, node) in scores.iter_mut().zip(&self.nodes) {
            *score *= if node.gone { 0.0 } else { 1.0 - node.links().min(1.0) };
        }
        scores[0] = 0.0;
        scores
    }

    fn is_in(&self, mut at: usize, area: usize) -> bool {
        while at != area && at != 0 {
            at = self.nodes[at].parent;
        }
        at == area
    }

    /// The words inside, without any signs.
    fn plain(&self, at: usize) -> String {
        self.raw(at).split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The text inside as it was written, for code.
    fn raw(&self, at: usize) -> String {
        let node = &self.nodes[at];
        if node.gone {
            return String::new();
        }
        if node.name == "br" {
            return "\n".into();
        }
        let mut text = node.text.clone();
        for &kid in &node.kids {
            text.push_str(&self.raw(kid));
        }
        text
    }
}

struct Writer<'a> {
    tree: &'a Tree<'a>,
    title: &'a str,
    address: &'a str,
}

impl Writer<'_> {
    fn article(&self, roots: &[usize]) -> String {
        let mut blocks = Vec::new();
        for &root in roots {
            self.block(root, &mut blocks);
        }
        // The title stands above it already.
        let same =
            |block: &String| block.starts_with('#') && block.trim_start_matches('#').trim() == escape(self.title);
        if let Some(at) = blocks.iter().take(6).position(same) {
            blocks.remove(at);
        }
        // Headings with nothing under them, such as "Share" and "Related".
        let level = |block: &str| block.bytes().take_while(|&byte| byte == b'#').count();
        let mut next = 1;
        for i in (0..blocks.len()).rev() {
            let own = level(&blocks[i]);
            if own > 0 && next > 0 && own >= next {
                blocks.remove(i);
            } else {
                next = own;
            }
        }
        blocks.join("\n\n") + "\n"
    }

    /// Everything inside an element, as blocks with an empty line in between.
    fn inside(&self, at: usize) -> Vec<String> {
        let mut blocks = Vec::new();
        self.fill(&self.tree.nodes[at].kids, &mut blocks);
        blocks
    }

    fn fill(&self, kids: &[usize], blocks: &mut Vec<String>) {
        let mut line = String::new();
        for &kid in kids {
            let node = &self.tree.nodes[kid];
            if node.gone {
                continue;
            }
            if node.blocks || node.is(&BLOCKS) {
                blocks.extend(paragraph(&std::mem::take(&mut line)));
                self.block(kid, blocks);
            } else {
                self.inline(kid, &mut line, Inside::default());
            }
        }
        blocks.extend(paragraph(&line));
    }

    fn block(&self, at: usize, blocks: &mut Vec<String>) {
        let node = &self.tree.nodes[at];
        if node.gone {
            return;
        }
        match node.name.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let mut line = String::new();
                self.inline(at, &mut line, Inside { heading: true, ..Inside::default() });
                let line = line.replace('\n', " ");
                let line = line.trim();
                if line.chars().any(char::is_alphanumeric) {
                    // The first level is for the title.
                    let level = node.name[1..].parse().unwrap_or(2).max(2);
                    blocks.push(format!("{} {line}", "#".repeat(level)));
                }
            }
            "ul" | "ol" => blocks.extend(self.list(at)),
            "blockquote" => {
                let text = self.inside(at).join("\n\n");
                let quoted: Vec<String> = text.lines().map(|line| format!("> {line}").trim_end().to_owned()).collect();
                blocks.extend(Some(quoted.join("\n")).filter(|quoted| !quoted.is_empty()));
            }
            "pre" => blocks.extend(self.code(at)),
            "table" => self.table(at, blocks),
            "hr" => blocks.push("* * *".into()),
            "dt" | "summary" => {
                blocks.extend(
                    self.inside(at)
                        .into_iter()
                        .map(|text| if text.contains("**") { text } else { format!("**{text}**") }),
                );
            }
            // Its picture is not here, and a caption alone says little.
            "figure" => {
                let own = |&kid: &usize| self.tree.nodes[kid].name != "figcaption";
                let kids: Vec<usize> = node.kids.iter().copied().filter(own).collect();
                if kids.iter().any(|&kid| self.tree.nodes[kid].letters > 0) {
                    self.fill(&node.kids, blocks);
                }
            }
            "figcaption" => match &self.inside(at)[..] {
                [text] => blocks.push(format!("*{}*", text.trim_matches('*'))),
                many => blocks.extend_from_slice(many),
            },
            // Text that is alone in a box, and boxes in boxes.
            _ => self.fill(&node.kids, blocks),
        }
    }

    fn has(&self, at: usize, names: &[&str]) -> bool {
        self.tree.nodes[at].kids.iter().any(|&kid| {
            let node = &self.tree.nodes[kid];
            !node.gone && (node.is(names) || self.has(kid, names))
        })
    }

    fn list(&self, at: usize) -> Option<String> {
        let node = &self.tree.nodes[at];
        let mut number: u32 = node.value("start").and_then(|start| start.parse().ok()).unwrap_or(1);
        let mut items: Vec<String> = Vec::new();
        let mut tight = true;
        for &kid in &node.kids {
            let blocks = match self.tree.nodes[kid].name.as_str() {
                "" => continue,
                "li" => self.inside(kid),
                // A list right inside a list belongs to the line above it.
                _ => {
                    let mut blocks = Vec::new();
                    self.block(kid, &mut blocks);
                    blocks
                }
            };
            if self.tree.nodes[kid].gone || blocks.is_empty() {
                continue;
            }
            let sign = if node.name == "ol" { format!("{number}. ") } else { "- ".into() };
            number += 1;
            // Only a list may follow without an empty line.
            let listed = |block: &String| block.starts_with("- ") || block.starts_with("1. ");
            let close = blocks.iter().skip(1).all(listed);
            tight &= close;
            let text = blocks.join(if close { "\n" } else { "\n\n" });
            let space = " ".repeat(sign.len());
            let mut item = sign;
            for (i, line) in text.lines().enumerate() {
                if i > 0 {
                    item.push('\n');
                    item.push_str(if line.is_empty() { "" } else { &space });
                }
                item.push_str(line);
            }
            items.push(item);
        }
        (!items.is_empty()).then(|| items.join(if tight { "\n" } else { "\n\n" }))
    }

    fn code(&self, at: usize) -> Option<String> {
        let text = self.tree.raw(at).replace('\t', "    ").replace("\r\n", "\n");
        let text = text.trim_matches('\n').trim_end();
        if text.trim().is_empty() {
            return None;
        }
        // Its language is written on it, on what is in it, or on the box around it.
        let node = &self.tree.nodes[at];
        let names = [Some(at), node.kids.first().copied(), Some(node.parent)].into_iter().flatten();
        let named = names.filter_map(|i| self.tree.nodes[i].value("class")).find_map(|class| {
            let word = |word: &str| {
                let name =
                    ["language-", "lang-", "highlight-source-"].iter().find_map(|start| word.strip_prefix(start))?;
                Some(name.to_owned())
            };
            class.split_whitespace().find_map(word)
        });
        let fine = |name: &String| name.chars().all(|c| c.is_ascii_alphanumeric() || "+#-".contains(c));
        let fence = "`".repeat((longest_run(text, '`') + 1).max(3));
        Some(format!("{fence}{}\n{text}\n{fence}", named.filter(fine).unwrap_or_default()))
    }

    fn table(&self, at: usize, blocks: &mut Vec<String>) {
        let mut rows = Vec::new();
        self.rows(at, &mut rows);
        let cells = |row: usize| {
            let kids = self.tree.nodes[row].kids.iter().copied();
            kids.filter(|&cell| !self.tree.nodes[cell].gone && self.tree.nodes[cell].is(&["td", "th"]))
                .collect::<Vec<_>>()
        };
        let rows: Vec<Vec<usize>> = rows.into_iter().map(cells).filter(|row| !row.is_empty()).collect();
        let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
        let simple = |&cell: &usize| {
            !self.has(cell, &["table", "pre", "ul", "ol", "h1", "h2", "h3"]) && self.tree.nodes[cell].letters < 400
        };
        if wide < 2 || rows.len() < 2 || !rows.iter().flatten().all(simple) {
            // Only there to put things beside each other.
            for cell in rows.into_iter().flatten() {
                self.fill(&self.tree.nodes[cell].kids, blocks);
            }
            return;
        }
        let write = |row: &Vec<usize>| {
            let mut line = String::from("|");
            for i in 0..wide {
                let mut cell = String::new();
                if let Some(&at) = row.get(i) {
                    self.words(at, &mut cell);
                }
                let cell = cell.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "\\|");
                line.push_str(&format!(" {cell} |"));
            }
            line
        };
        let mut lines: Vec<String> = rows.iter().map(write).collect();
        lines.insert(1, format!("|{}", " --- |".repeat(wide)));
        blocks.push(lines.join("\n"));
    }

    /// The rows of a table, but not those of tables inside it.
    fn rows(&self, at: usize, rows: &mut Vec<usize>) {
        for &kid in &self.tree.nodes[at].kids {
            let node = &self.tree.nodes[kid];
            match node.name.as_str() {
                _ if node.gone => {}
                "tr" => rows.push(kid),
                "thead" | "tbody" | "tfoot" => self.rows(kid, rows),
                _ => {}
            }
        }
    }

    /// Everything inside on one line.
    fn words(&self, at: usize, line: &mut String) {
        for &kid in &self.tree.nodes[at].kids {
            let node = &self.tree.nodes[kid];
            if node.blocks || node.is(&BLOCKS) {
                line.push(' ');
                self.words(kid, line);
                line.push(' ');
            } else {
                self.inline(kid, line, Inside::default());
            }
        }
    }

    /// Text inside a line. Line breaks are written as they are, for [`paragraph`].
    fn inline(&self, at: usize, line: &mut String, inside: Inside) {
        let node = &self.tree.nodes[at];
        if node.gone {
            return;
        }
        let all = |line: &mut String, inside: Inside| {
            for &kid in &node.kids {
                self.inline(kid, line, inside);
            }
        };
        let of = |inside: Inside| {
            let mut text = String::new();
            all(&mut text, inside);
            text
        };
        match node.name.as_str() {
            "" => add_words(line, &node.text),
            "br" => line.push('\n'),
            "b" | "strong" if !inside.bold && !inside.heading => wrap(line, &of(Inside { bold: true, ..inside }), "**"),
            "i" | "em" | "cite" | "dfn" | "var" if !inside.italic => {
                wrap(line, &of(Inside { italic: true, ..inside }), "*");
            }
            "del" | "s" | "strike" => wrap(line, &of(inside), "~~"),
            "code" | "kbd" | "samp" | "tt" => {
                let text = self.tree.plain(at);
                let sign = "`".repeat(longest_run(&text, '`') + 1);
                let space = if text.starts_with('`') || text.ends_with('`') { " " } else { "" };
                if !text.is_empty() {
                    line.push_str(&format!("{sign}{space}{text}{space}{sign}"));
                }
            }
            "sup" | "sub" => {
                let text = of(inside);
                let note = self.has(at, &["a"]);
                let text = text.trim();
                // Numbers that lead to notes at the end of the page.
                if !text.is_empty() && !note {
                    line.push_str(&format!("<{0}>{text}</{0}>", node.name));
                }
            }
            "q" => {
                let text = of(inside);
                line.push_str(&format!("\u{201c}{}\u{201d}", text.trim()));
            }
            "a" => {
                let text = of(Inside { link: true, ..inside });
                let address = node.value("href").and_then(|href| self.whole(&entities(&href)));
                // Signs beside headings that lead to the heading itself.
                if !text.chars().any(char::is_alphanumeric) {
                    return if node.value("href").is_some_and(|href| href.starts_with('#')) {
                    } else {
                        line.push_str(&text)
                    };
                }
                match address.filter(|_| !inside.link && !inside.heading && !text.contains('\n')) {
                    Some(address) => {
                        let words = text.trim();
                        let (before, after) = edges(&text);
                        line.push_str(&format!("{before}[{words}]({address}){after}"));
                    }
                    None => line.push_str(&text),
                }
            }
            "img" => {
                // Small pictures of faces and signs are written as such.
                let words = node.value("alt").map(|alt| entities(&alt)).unwrap_or_default();
                if words.chars().count() < 3 {
                    line.push_str(&escape(&words));
                }
            }
            _ => all(line, inside),
        }
    }

    /// A link as it is seen from anywhere.
    fn whole(&self, link: &str) -> Option<String> {
        let link = link.trim();
        let whole = follow(self.address, link)?;
        // To another place on the same page, which is no page any more.
        let place = whole.split_once('#').map(|(page, _)| page.trim_end_matches('/'));
        if place == Some(self.address.trim_end_matches('/')) {
            return None;
        }
        Some(whole.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace(['<', '>', '\\'], ""))
    }
}

/// Where a link on a page leads; None if it is not to a page elsewhere.
pub fn follow(address: &str, link: &str) -> Option<String> {
    let lower = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(link.to_owned());
    }
    let (way, rest) = address.split_once("://")?;
    let site = rest.split(['/', '?', '#']).next()?;
    if let Some(other) = link.strip_prefix("//") {
        return Some(format!("{way}://{other}"));
    }
    if link.starts_with('/') {
        return Some(format!("{way}://{site}{link}"));
    }
    let other = link.find(':').is_some_and(|at| !link[..at].contains(['/', '?']));
    if link.is_empty() || link.starts_with('#') || other {
        return None;
    }
    let path = rest.split(['?', '#']).next()?;
    let folder = path.rfind('/').map_or(site, |end| &path[..end]);
    let mut parts: Vec<&str> = folder.split('/').collect();
    let mut link = link;
    loop {
        if let Some(rest) = link.strip_prefix("./") {
            link = rest;
        } else if let Some(rest) = link.strip_prefix("../") {
            link = rest;
            if parts.len() > 1 {
                parts.pop();
            }
        } else {
            return Some(format!("{way}://{}/{link}", parts.join("/")));
        }
    }
}

/// What a piece of text is already inside of.
#[derive(Clone, Copy, Default)]
struct Inside {
    bold: bool,
    italic: bool,
    link: bool,
    heading: bool,
}

/// Adds text with one space between words, also across elements.
fn add_words(line: &mut String, text: &str) {
    let gap = |line: &String| line.is_empty() || line.ends_with([' ', '\n']);
    if text.starts_with(char::is_whitespace) && !gap(line) {
        line.push(' ');
    }
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    line.push_str(&escape(&words));
    if text.ends_with(char::is_whitespace) && !words.is_empty() {
        line.push(' ');
    }
}

/// The spaces before and after a piece of text.
fn edges(text: &str) -> (&str, &str) {
    let gap = |gap: bool| if gap { " " } else { "" };
    (gap(text.starts_with([' ', '\n'])), gap(text.ends_with([' ', '\n'])))
}

/// Signs around text have to touch it.
fn wrap(line: &mut String, text: &str, sign: &str) {
    let words = text.trim();
    let (before, after) = edges(text);
    line.push_str(before);
    if !words.is_empty() {
        // Over a line break the signs would not work.
        let parts: Vec<String> =
            words.split('\n').map(str::trim).filter(|p| !p.is_empty()).map(|p| format!("{sign}{p}{sign}")).collect();
        line.push_str(&parts.join("\n"));
        line.push_str(after);
    }
}

fn longest_run(text: &str, sign: char) -> usize {
    text.split(|letter| letter != sign).map(str::len).max().unwrap_or(0)
}

/// Text that would mean something in Markdown is marked as text.
fn escape(text: &str) -> String {
    let mut done = String::with_capacity(text.len() + 8);
    let mut before = ' ';
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let after = letters.peek().copied().unwrap_or(' ');
        let marks = match letter {
            '\\' | '*' | '`' | '[' | ']' | '<' => true,
            // In the middle of a name it means nothing.
            '_' => !(before.is_alphanumeric() && after.is_alphanumeric()),
            '~' => after == '~' || before == '~',
            '&' => after.is_ascii_alphabetic() || after == '#',
            _ => false,
        };
        if marks {
            done.push('\\');
        }
        done.push(letter);
        before = letter;
    }
    done
}

/// A finished paragraph, or None if there are no words in it.
fn paragraph(line: &str) -> Option<String> {
    if !line.chars().any(char::is_alphanumeric) {
        return None;
    }
    let lines = line.split('\n').map(str::trim).filter(|line| !line.is_empty()).map(|line| {
        let number = line.trim_start_matches(|digit: char| digit.is_ascii_digit());
        // At the start of a line these would make a heading or a list.
        let marks = line.starts_with(['#', '>', '=', '|']) || ["- ", "+ ", "---"].iter().any(|s| line.starts_with(s));
        if marks {
            format!("\\{line}")
        } else if number.len() < line.len() && (number.starts_with(". ") || number.starts_with(") ")) {
            format!("{}\\{number}", &line[..line.len() - number.len()])
        } else {
            line.to_owned()
        }
    });
    Some(lines.collect::<Vec<_>>().join("\\\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(body: &str) -> String {
        let page = format!("<html><head><title>T</title></head><body>{body}</body></html>");
        markdown_of(&page, "https://example.com/a/b.html").text.strip_prefix("# T\n\n").unwrap().trim_end().to_owned()
    }

    #[test]
    fn every_element_has_its_sign() {
        for (html, markdown) in [
            ("<p>One <b>two </b>three<br>four</p>", "One **two** three\\\nfour"),
            ("<p>Is <i>it</i>, <em><strong>so</strong></em>?</p>", "Is *it*, ***so***?"),
            ("<h2>None</h2><h2>One</h2><p>a<h3><a href='#x'>#</a>Two <b>b</b></h3>b", "## One\n\na\n\n### Two b\n\nb"),
            ("<ul><li>a<li><p>b</p><ul><li>c</ul></ul>", "- a\n- b\n  - c"),
            ("<ol start=9><li>a</li><li><p>b</p><p>c</p></li></ol>", "9. a\n\n10. b\n\n    c"),
            ("<blockquote><p>a</p><p>b</p></blockquote>", "> a\n>\n> b"),
            (
                "<pre><code class='language-rust'>fn a() {\n\n  1 &lt; 2 }\n</code></pre>",
                "```rust\nfn a() {\n\n  1 < 2 }\n```",
            ),
            ("<p>Use <code>a_b*</code> or <code>`</code></p>", "Use `a_b*` or `` ` ``"),
            (
                "<p><a href='c.html'>c</a> <a href='/d (1)'> d </a><a href='#e'>e</a>",
                "[c](https://example.com/a/c.html) [d](https://example.com/d%20%281%29) e",
            ),
            ("<p>x<sup>2</sup> known<sup><a href='#n1'>[1]</a></sup>", "x<sup>2</sup> known"),
            ("<table><tr><th>a<th>b<tr><td>1|2<td><p>c</p></table>", "| a | b |\n| --- | --- |\n| 1\\|2 | c |"),
            ("<table><tr><td>only<td>for show</table>", "only\n\nfor show"),
            ("<figure><img src=a.png><figcaption>A cat</figcaption></figure><p>b</p>", "b"),
            ("<dl><dt>a<dd>b</dl>", "**a**\n\nb"),
            (
                "<p>1. not a list, 2 * 3 [x] a_b _c_ AT&amp;T &amp;lt;</p>",
                "1\\. not a list, 2 \\* 3 \\[x\\] a_b \\_c\\_ AT\\&T \\&lt;",
            ),
            ("<p># no</p>- no<hr>", "\\# no\n\n\\- no\n\n* * *"),
            ("<div>a<div>b</div>c</div>", "a\n\nb\n\nc"),
            ("<p>తెలుగు <b>పుస్తకం</b></p>", "తెలుగు **పుస్తకం**"),
        ] {
            assert_eq!(turn(html), markdown, "{html}");
        }
    }

    #[test]
    fn only_the_article_is_kept() {
        let words = "Long paragraphs, with commas, are what an article is made of, and links are few. ".repeat(3);
        let text = format!("<p>{words}</p><p>{words}</p><h2>More</h2><p>{words}</p>");
        let links = "<ul><li><a href='/1'>Another page</a><li><a href='/2'>And another</a></ul>";
        for (start, end) in
            [("<article>", "</article>"), ("<main><div>", "</div></main>"), ("<div class=x><div>", "</div></div>")]
        {
            let page = format!(
                "<title>The story | Site</title><meta property='og:site_name' content='Site'>\
                 <div class='top-menu'>{links}</div><h1>The story</h1>{start}\
                 {text}<div class='shareButtons'>Share this, now</div><div id='comments'><p>First!, I say, hello there all</p></div>\
                 {links}{end}<div>{links}</div><footer>Copyright</footer>"
            );
            let article = markdown_of(&page, "https://example.com");
            assert_eq!((&*article.title, &*article.site), ("The story", "Site"));
            assert_eq!(article.text.matches("Long paragraphs").count(), 9, "{start}");
            assert!(article.text.starts_with("# The story\n\n") && article.text.contains("## More"));
            assert_eq!(article.text.matches("The story").count(), 1, "{start}");
            for gone in ["Share", "First!", "nother page", "Copyright"] {
                assert!(!article.text.contains(gone), "{gone} in {start}");
            }
        }
    }

    #[test]
    fn odd_pages_do_no_harm() {
        let deep = "<div><b>".repeat(20_000) + "words at the bottom";
        assert!(markdown_of(&deep, "").text.contains("words at the bottom"));
        for odd in ["", "<", "</p></div>", "<table><td>", "<ul><ul><li>", "<a href>", "<p class=\"", "<pre>", "&#x;&"] {
            markdown_of(odd, "nowhere");
        }
        // Names that would drop everything are not believed.
        let words = "The whole text, all of it, is in a box with a strange name here. ".repeat(12);
        let text = markdown_of(&format!("<body class=ad><div class=sidebar><p>{words}</div>"), "").text;
        assert!(text.contains("strange name"));
    }

    #[test]
    fn links_are_followed_from_where_they_are() {
        let at = "https://a.com/b/c?d";
        for (link, whole) in [
            ("e", "https://a.com/b/e"),
            ("../e#f", "https://a.com/e#f"),
            ("../../../e", "https://a.com/e"),
            ("//x.org/y", "https://x.org/y"),
            ("/y", "https://a.com/y"),
            ("http://z.com", "http://z.com"),
        ] {
            assert_eq!(follow(at, link).as_deref(), Some(whole));
        }
        for link in ["", "#x", "mailto:a@b.c", "javascript:void(0)"] {
            assert_eq!(follow(at, link), None);
        }
    }
}
