//! Asks the real sites, so it needs the internet and is run only on request:
//! `vid-cargo test -p vid --test sources -- --ignored --nocapture`

use vid::pages;
use vid::sources::Source;
use vid_sync::Web;

#[test]
#[ignore = "needs the internet"]
fn the_real_sites_still_answer() {
    let web = Web::new("/usr/bin/curl".into(), None, |_| {}).unwrap();
    for (source, words) in [
        (Source::Gutenberg, ""),
        (Source::Gutenberg, "sherlock holmes"),
        (Source::Wikisource, ""),
        (Source::Archive, ""),
        (Source::Archive, "tagore"),
        (Source::Wikipedia, ""),
        (Source::Wikipedia, "ink on paper"),
    ] {
        let address = source.ask(words);
        let batch = source.read(&address, &web.list(&address).unwrap()).unwrap();
        let first = &batch.offers[0];
        println!("{} {words:?}: {}, first {:?} by {:?}", source.name(), batch.offers.len(), first.title, first.author);
        assert!(batch.offers.len() > 4);
        if let Some(next) = &batch.next {
            let more = source.read(next, &web.list(next).unwrap()).unwrap();
            assert!(!more.offers.is_empty() && more.offers[0] != *first, "the list goes on");
        }
        if source == Source::Wikipedia {
            let page = pages::wikipedia(&web.list(&first.addresses[0]).unwrap()).unwrap();
            println!("  {}: {} letters", page.file, page.text.len());
            assert!(page.text.len() > 2000 && !page.text.contains("External links"));
        }
    }
    let address = pages::address("blog.rust-lang.org/2015/05/15/Rust-1.0.html").unwrap();
    let address = pages::forward(&address, &web.list(&address).unwrap()).expect("it leads on");
    let page = pages::web(&address, &web.list(&address).unwrap()).unwrap();
    println!("{:?} from {:?}: {} letters", page.title, page.site, page.text.len());
}
