//! Turns saved web pages into Markdown: `vid-convert <address> <page.html> <out.md>`

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut words = std::env::args().skip(1);
    let mut next = || words.next().ok_or("vid-convert <address> <page.html> <out.md>");
    let (address, from, to) = (next()?, next()?, next()?);
    let text = String::from_utf8_lossy(&std::fs::read(from)?).into_owned();
    let started = std::time::Instant::now();
    let page = vid::pages::web(&address, &text)?;
    println!("{} | {} | {} | {:?}", page.title, page.site, page.text.len(), started.elapsed());
    Ok(std::fs::write(to, page.text)?)
}
