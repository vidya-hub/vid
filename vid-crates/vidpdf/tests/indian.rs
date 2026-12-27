//! Books in the languages of India: letters stay joined, spaces stay open, and Urdu
//! goes from right to left.

use std::path::PathBuf;
use vidpdf::{Book, Spot, Style, Word};

const LINES: [(&str, &str); 13] = [
    ("hi", "क्षितिज पर सूर्य. विद्यार्थियों के लिए नई पुस्तकें"),
    ("mr", "सकाळी पाऊस पडत होता. आजीने गोष्ट सांगितली"),
    ("sa", "धर्मो रक्षति रक्षितः. विद्या ददाति विनयम्"),
    ("bn", "সকালে সূর্য উঠল. বিদ্যালয়ের ছাত্রছাত্রীরা বই পড়ছিল"),
    ("as", "ৰাতিপুৱা সূৰ্য উঠিল. কিতাপ পঢ়িছিল"),
    ("ta", "காலையில் சூரியன் உதித்தது. மாணவர்கள் நூலகத்தில்"),
    ("te", "ఉదయం సూర్యుడు ఉదయించాడు. విద్యార్థులు పుస్తకాలు"),
    ("kn", "ಬೆಳಿಗ್ಗೆ ಸೂರ್ಯ ಉದಯಿಸಿದನು. ವಿದ್ಯಾರ್ಥಿಗಳು ಪುಸ್ತಕಗಳನ್ನು"),
    ("ml", "രാവിലെ സൂര്യൻ ഉദിച്ചു. വിദ്യാർത്ഥികൾ പുസ്തകങ്ങൾ"),
    ("gu", "સવારે સૂર્ય ઊગ્યો. વિદ્યાર્થીઓ પુસ્તકાલયમાં"),
    ("pa", "ਸਵੇਰੇ ਸੂਰਜ ਚੜ੍ਹਿਆ. ਵਿਦਿਆਰਥੀ ਕਿਤਾਬਾਂ ਪੜ੍ਹ ਰਹੇ"),
    ("or", "ସକାଳେ ସୂର୍ଯ୍ୟ ଉଦୟ ହେଲା. ବିଦ୍ୟାର୍ଥୀମାନେ ପୁସ୍ତକାଳୟରେ"),
    ("ur", "صبح سورج نکلا. طالب علم کتابیں پڑھ رہے تھے"),
];

const LEFT: Style = Style { text: 42.0, line_height: 1.4, margin: 72, justify: false };

fn page(name: &str, body: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("vid-indian-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(name);
    std::fs::write(&path, format!("<html><head><meta charset=\"utf-8\"/></head><body>{body}</body></html>")).unwrap();
    path
}

fn open(path: &std::path::Path) -> Book {
    Book::open(path, None, 1072, 1448, &LEFT).unwrap()
}

fn words(book: &mut Book) -> Vec<Word> {
    book.chapter_words(0).unwrap()
}

#[test]
fn letters_stay_joined_in_every_language() {
    for (code, line) in LINES {
        // As its own language, and as books often say wrongly, as English.
        for says in [code, "en"] {
            let path = page(&format!("{code}-{says}.html"), &format!("<p lang=\"{says}\">{line}</p>"));
            // A full stop may be a piece of its own that is joined to the word.
            let mut read = String::new();
            for word in words(&mut open(&path)) {
                assert!(!word.joined || word.text == ".", "{code} as {says}: {} is torn off", word.text);
                read.push_str(if word.joined || read.is_empty() { "" } else { " " });
                read.push_str(&word.text);
            }
            assert_eq!(read, line, "{code} as {says}");
        }
    }
}

#[test]
fn drawing_a_page_does_not_close_the_spaces() {
    for (code, line) in LINES {
        // Large enough to be read in parts. Only the last one has a full stop.
        let many = format!("<h2>vid</h2><p>{}</p>", "one two three ".repeat(40)).repeat(700);
        let path = page(&format!("space-{code}.html"), &format!("{many}<h2>vid</h2><p>{line}</p>"));
        let last = open(&path).chapters() - 1;
        assert!(last > 0);
        let fresh = open(&path).chapter_words(last).unwrap();
        let mut book = open(&path);
        book.draw(Spot { chapter: 0, page: 0 }).unwrap();
        assert_eq!(fresh, book.chapter_words(last).unwrap(), "{code}");
    }
}

#[test]
fn urdu_starts_on_the_right_and_has_room() {
    let line = LINES[12].1;
    let long = [line; 4].join(" ");
    let mut lines = Vec::new();
    for (name, body) in [
        ("urdu.html", format!("<p lang=\"ur\">{long}</p>")),
        ("plain.html", format!("<p>{long}</p>")),
        ("english.html", "<p>One two three four</p>".to_owned()),
    ] {
        let read = words(&mut open(&page(name, &body)));
        let rightmost = read.iter().map(|word| word.area[0] + word.area[2]).max().unwrap();
        if name == "english.html" {
            assert!(read[0].area[0] < read[1].area[0] && read[0].area[0] == 72);
            continue;
        }
        assert!(read[0].area[0] > read[1].area[0], "{name}");
        assert!((995..=1001).contains(&rightmost), "{name} {rightmost}");
        let below = read.iter().find(|word| word.area[1] > read[0].area[1]).unwrap();
        lines.push(below.area[1] - read[0].area[1]);
    }
    assert!(lines[0] >= lines[1] * 5 / 4, "{lines:?}");
}

#[test]
fn bold_is_darker() {
    let dark = |body: String| {
        let mut book = open(&page("bold.html", &body));
        book.draw(Spot { chapter: 0, page: 0 }).unwrap().iter().filter(|&&dot| dot < 128).count()
    };
    for (code, line) in LINES {
        let (thin, bold) = (dark(format!("<p>{line}</p>")), dark(format!("<p><b>{line}</b></p>")));
        assert!(bold > thin * 11 / 10, "{code}: {thin} and {bold}");
    }
}
