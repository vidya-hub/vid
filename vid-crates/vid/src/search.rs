//! Finding books and notes. The languages of India can be typed in English letters:
//! "kanya" finds కన్యాశుల్కము, and "pustak" finds पुस्तक.

use std::ops::Range;
use vid_reader::Matcher;
use vidpdf::Word;

/// What has been typed so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Search {
    pub text: String,
}

impl Search {
    /// True when every word typed appears somewhere in `fields`.
    pub fn finds(&self, fields: &[&str]) -> bool {
        let plain: Vec<String> = fields.iter().map(|field| sound(field)).collect();
        // Words that are compared in another way, as their language is written.
        let words = fields.iter().flat_map(|field| field.split(|letter: char| !in_word(letter)));
        let heard: Vec<String> = words.filter(|word| family(word) != Family::South).map(heard).collect();
        self.text.split_whitespace().map(Typed::new).all(|word| {
            plain.iter().any(|field| field.contains(&word.sound)) || heard.iter().any(|text| word.is_in(text))
        })
    }
}

/// What was typed, ready to be compared. English words must start the same way, so
/// "war" finds "wars" but not "reward". Languages like Telugu join words together, so there
/// the typed text may be anywhere in a word.
pub struct Wanted {
    texts: Vec<String>,
    sounds: Vec<Typed>,
    /// All of them as they stand in a key.
    phrase: String,
}

/// In a key, before a word in English letters, and in the place of one in others: only
/// English is searched for in all books, because the others take too long. Keys made by
/// an older vid still have such a word after the mark. It is never found.
const PLAIN: char = ' ';
const OTHER: char = '\t';

impl Wanted {
    pub fn new(typed: &str) -> Wanted {
        let typed = Word { text: typed.into(), joined: false, letter: 0, page: 0, area: [0; 4] };
        let texts: Vec<String> = tokens(&[typed]).into_iter().map(|token| token.text).collect();
        let phrase = texts.iter().flat_map(|text| [" ", text]).collect();
        Wanted { sounds: texts.iter().map(|text| Typed::new(text)).collect(), texts, phrase }
    }

    pub fn is_empty(&self) -> bool {
        self.texts.is_empty()
    }

    pub fn len(&self) -> usize {
        self.texts.len()
    }

    /// Whether a word can be the `i`th that was typed.
    fn fits(&self, i: usize, indian: bool, text: &str) -> bool {
        if indian {
            self.sounds[i].is_in(text)
        } else {
            text.starts_with(&self.texts[i]) && (i + 1 == self.len() || text == self.texts[i])
        }
    }

    /// Where it is among the words of a key: the first places, `shown` at most, and how
    /// many there are, `most` at most.
    pub fn places(&self, key: &str, shown: usize, most: usize) -> (Vec<usize>, usize) {
        let (mut first, mut count) = (Vec::new(), 0);
        if self.is_empty() {
            return (first, count);
        }
        // Only the last word may go on, so all of it stands there letter by letter.
        let (mut from, mut words, mut counted) = (0, 0, 0);
        while count < most
            && let Some(at) = key[from..].find(&self.phrase)
        {
            let at = from + at;
            count += 1;
            if first.len() < shown {
                words += key[counted..at].bytes().filter(|&byte| byte == PLAIN as u8 || byte == OTHER as u8).count();
                counted = at;
                first.push(words);
            }
            from = at + 1;
        }
        (first, count)
    }
}

/// The words as they are compared, each after a mark, how many there are, and how many
/// of them are in other letters.
pub fn key(words: &[Word]) -> (String, usize, usize) {
    let (mut key, mut others) = (String::new(), 0);
    let tokens = tokens(words);
    for token in &tokens {
        if token.text.chars().all(is_english) {
            key.push(PLAIN);
            key.push_str(&token.text);
        } else {
            others += 1;
            key.push(OTHER);
        }
    }
    (key, tokens.len(), others)
}

/// The letters English is written in, with those of its neighbours. The keyboard has
/// no others. Old books have "fi" as one letter.
fn is_english(letter: char) -> bool {
    matches!(letter, '\0'..='\u{36f}' | '\u{1e00}'..='\u{1eff}' | '\u{fb00}'..='\u{fb06}')
}

/// Finds typed words inside a book.
pub fn matcher(typed: &str) -> Matcher {
    let wanted = Wanted::new(typed);
    std::sync::Arc::new(move |words: &[Word]| {
        if wanted.is_empty() {
            return Vec::new();
        }
        let tokens = tokens(words);
        let fits = |(i, token): (usize, &Token)| {
            let indian = token.text.chars().any(is_indian);
            if indian { wanted.fits(i, true, &heard(&token.text)) } else { wanted.fits(i, false, &token.text) }
        };
        let hits = tokens.windows(wanted.len()).filter(|phrase| phrase.iter().enumerate().all(fits));
        hits.map(|phrase| phrase[0].words.start..phrase[phrase.len() - 1].words.end).collect()
    })
}

/// A whole word: books store them in pieces, cut where a line may break.
pub struct Token {
    /// Small letters, without accents or punctuation.
    text: String,
    pub words: Range<usize>,
}

pub fn tokens(words: &[Word]) -> Vec<Token> {
    let mut tokens: Vec<Token> = Vec::new();
    let mut inside = false;
    for (i, word) in words.iter().enumerate() {
        inside &= word.joined;
        for letter in word.text.chars().flat_map(char::to_lowercase) {
            if matches!(letter, '\'' | '’' | '\u{200c}'..='\u{200f}' | '\u{ad}') {
                continue;
            }
            if !in_word(letter) {
                inside = false;
                continue;
            }
            if !std::mem::replace(&mut inside, true) {
                tokens.push(Token { text: String::new(), words: i..i + 1 });
            }
            let token = tokens.last_mut().expect("just added");
            token.text.push(plain(letter));
            token.words.end = i + 1;
        }
    }
    tokens
}

/// Letters and signs of the nine alphabets that share one order.
fn is_indian(letter: char) -> bool {
    ('\u{900}'..='\u{d7f}').contains(&letter) && !matches!(letter, '।' | '॥' | '॰')
}

fn in_word(letter: char) -> bool {
    // Signs above and below Urdu's and Manipuri's letters are part of the word too.
    letter.is_alphanumeric()
        || is_indian(letter)
        || matches!(letter, '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{aaf5}' | '\u{abec}' | '\u{abed}')
}

/// How a language writes what is heard.
#[derive(Clone, Copy, PartialEq)]
enum Family {
    /// Telugu, Kannada and Malayalam: as it is spoken. English and all others go here.
    South,
    /// Hindi, Marathi, Bengali, Gujarati, Punjabi, Odia: an "a" is written that nobody
    /// says, as in सरकार, "sarkar", and nobody knows which one.
    North,
    /// Tamil has one letter for "k" and "g", and one for "t" and "d".
    Tamil,
}

fn family(word: &str) -> Family {
    match word.chars().find(|&letter| is_indian(letter)) {
        Some('\u{900}'..='\u{b7f}') => Family::North,
        Some('\u{b80}'..='\u{bff}') => Family::Tamil,
        _ => Family::South,
    }
}

/// Before what is heard of a word, if it is to be compared in the way of its family.
const NORTH: char = '~';
const TAMIL: char = '^';

/// A word as it is kept, to be compared with what was typed.
fn heard(word: &str) -> String {
    let sound = sound(word);
    match family(word) {
        Family::South => sound,
        Family::North => format!("{NORTH}{}", bare(&sound)),
        Family::Tamil => format!("{TAMIL}{}", hard(&sound)),
    }
}

/// Without any "a" but the first letter.
fn bare(sound: &str) -> String {
    sound.char_indices().filter(|&(at, letter)| at == 0 || letter != 'a').map(|(_, letter)| letter).collect()
}

fn hard(sound: &str) -> String {
    let one = |letter| match letter {
        'g' => 'k',
        'd' => 't',
        'b' => 'p',
        'j' | 'c' => 's',
        _ => letter,
    };
    sound.chars().map(one).collect()
}

/// A typed word, as each family would hear it.
struct Typed {
    sound: String,
    bare: String,
    hard: String,
}

impl Typed {
    fn new(word: &str) -> Typed {
        let sound = sound(word);
        Typed { bare: bare(&sound), hard: hard(&sound), sound }
    }

    /// Whether a word that was [`heard`] can be the typed one.
    fn is_in(&self, heard: &str) -> bool {
        match heard.strip_prefix([NORTH, TAMIL]) {
            // So little is left of these that they have to start the same way.
            Some(text) if heard.starts_with(NORTH) => text.starts_with(&self.bare),
            Some(text) => text.contains(&self.hard),
            None => heard.contains(&self.sound),
        }
    }
}

/// Spells text the way it is roughly typed, so that different spellings of the
/// same sounds match: no capitals, accents, long vowels, doubled letters or "h".
fn sound(text: &str) -> String {
    let mut spelled = String::new();
    // An Indian consonant carries an "a" unless a sign after it says otherwise.
    let mut open = false;
    let north = family(text) == Family::North;
    let mut letters = text.chars().flat_map(char::to_lowercase).flat_map(as_telugu).peekable();
    while let Some(letter) = letters.next() {
        // This sign takes its sound from what follows: "n" in "sandhya", "m" in "samsaram".
        let nasal = |next: Option<&char>| match next {
            Some('క'..='న') => After("n"),
            Some('ప'..='మ') => After("m"),
            _ if north => After("n"),
            _ => After("m"),
        };
        let found = if letter == 'ం' { Some(nasal(letters.peek())) } else { telugu(letter) };
        let (part, opens) = match found {
            Some(Sound::Consonant(part)) => (part, true),
            Some(Sound::Sign(part)) => {
                spelled.push_str(part);
                open = false;
                continue;
            }
            Some(Sound::After(part)) => (part, false),
            None => {
                if std::mem::take(&mut open) {
                    spelled.push('a');
                }
                match letter {
                    '\u{200c}' | '\u{200d}' | '\u{200e}' | '\'' | '’' => {}
                    _ => spelled.push(plain(letter)),
                }
                continue;
            }
        };
        if open {
            spelled.push('a');
        }
        spelled.push_str(part);
        open = opens;
    }
    if open {
        spelled.push('a');
    }
    let spelled = spelled
        .replace("ee", "i")
        .replace("oo", "u")
        .replace("ei", "e")
        .replace("zh", "l")
        .replace("jn", "gy")
        .replace('z', "j")
        .replace('w', "v")
        .replace("ph", "f")
        .replace("rao", "rav");
    // As in "qalam". Two of them are no word at all.
    let spelled = if spelled.contains("qq") { spelled } else { spelled.replace('q', "k") };
    let mut key = String::with_capacity(spelled.len());
    for letter in spelled.chars() {
        let digit = letter.is_ascii_digit();
        if letter != 'h' && (digit || !key.ends_with(letter)) {
            key.push(letter);
        }
    }
    key
}

/// The letters of the other alphabets as those of Telugu, which stand in the same order.
/// Letters that Telugu does not have become what they are typed as; those
/// with a dot below are given by number, because an editor may take them apart.
fn as_telugu(letter: char) -> impl Iterator<Item = char> {
    let other = match letter {
        // The dot below, and the sign that doubles the next letter in Punjabi.
        '\u{93c}' | '\u{9bc}' | '\u{a3c}' | '\u{abc}' | '\u{b3c}' | 'ੱ' => "",
        '\u{958}' | '\u{959}' | '\u{a59}' => "క",
        '\u{95a}' | '\u{a5a}' => "గ",
        '\u{95b}' | '\u{a5b}' => "జ",
        '\u{95c}' | '\u{95d}' | '\u{9dc}' | '\u{9dd}' | '\u{a5c}' | '\u{b5c}' | '\u{b5d}' => "డ",
        '\u{95e}' | '\u{a5e}' => "ఫ",
        '\u{95f}' | '\u{9df}' | '\u{b5f}' => "య",
        'ऱ' | 'ৰ' => "ర",
        'ऩ' => "న",
        'ऴ' | 'ழ' | 'ഴ' => "ల",
        'ৱ' | 'ୱ' => "వ",
        'ऍ' | 'ऎ' | 'ઍ' => "ఎ",
        'ऑ' | 'ऒ' | 'ઑ' => "ఒ",
        'ॅ' | 'ॆ' | 'ૅ' => "ె",
        'ॉ' | 'ॊ' | 'ૉ' => "ొ",
        'ং' => "ంగ్",
        'ৎ' => "త్",
        'ੰ' => "ం",
        'ൺ' | 'ൻ' => "న్",
        'ർ' => "ర్",
        'ൽ' | 'ൾ' => "ల్",
        'ൿ' => "క్",
        'ॐ' | 'ૐ' => "ఓం",
        _ => {
            let at = letter as u32;
            let same = if is_indian(letter) { char::from_u32(0xc00 + at % 0x80) } else { Some(letter) };
            let digit = same
                .filter(|same| ('౦'..='౯').contains(same))
                .and_then(|same| char::from_digit(same as u32 - 0xc66, 10));
            return either(digit.or(same), "");
        }
    };
    either(None, other)
}

fn either(letter: Option<char>, others: &'static str) -> impl Iterator<Item = char> {
    letter.into_iter().chain(others.chars())
}

use Sound::After;

enum Sound {
    Consonant(&'static str),
    /// A vowel sign, or the mark that removes the vowel.
    Sign(&'static str),
    /// Follows a finished syllable, or starts one with a vowel.
    After(&'static str),
}

fn telugu(letter: char) -> Option<Sound> {
    use Sound::{Consonant, Sign};
    Some(match letter {
        'అ' | 'ఆ' => After("a"),
        'ఇ' | 'ఈ' => After("i"),
        'ఉ' | 'ఊ' => After("u"),
        'ఋ' | 'ౠ' => After("ru"),
        'ఎ' | 'ఏ' => After("e"),
        'ఐ' => After("ai"),
        'ఒ' | 'ఓ' => After("o"),
        'ఔ' => After("au"),
        'ఁ' => After("n"),
        'ః' => After("h"),
        'క' | 'ఖ' => Consonant("k"),
        'గ' | 'ఘ' => Consonant("g"),
        'చ' | 'ఛ' => Consonant("ch"),
        'జ' | 'ఝ' => Consonant("j"),
        'ట' | 'ఠ' | 'త' | 'థ' => Consonant("t"),
        'డ' | 'ఢ' | 'ద' | 'ధ' => Consonant("d"),
        'ఙ' | 'ఞ' | 'ణ' | 'న' => Consonant("n"),
        'ప' => Consonant("p"),
        'ఫ' => Consonant("f"),
        'బ' | 'భ' => Consonant("b"),
        'మ' => Consonant("m"),
        'య' => Consonant("y"),
        'ర' | 'ఱ' => Consonant("r"),
        'ల' | 'ళ' => Consonant("l"),
        'వ' => Consonant("v"),
        'శ' | 'ష' | 'స' => Consonant("s"),
        'హ' => Consonant("h"),
        'ా' => Sign("a"),
        'ి' | 'ీ' => Sign("i"),
        'ు' | 'ూ' => Sign("u"),
        'ృ' | 'ౄ' => Sign("ru"),
        'ె' | 'ే' => Sign("e"),
        'ై' => Sign("ai"),
        'ొ' | 'ో' => Sign("o"),
        'ౌ' => Sign("au"),
        '్' => Sign(""),
        _ => return None,
    })
}

fn plain(letter: char) -> char {
    match letter {
        'à'..='å' | 'ā' => 'a',
        'ç' => 'c',
        'è'..='ë' | 'ē' => 'e',
        'ì'..='ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ō' => 'o',
        'ù'..='ü' | 'ū' => 'u',
        'ṭ' => 't',
        'ḍ' => 'd',
        'ś' | 'ṣ' => 's',
        _ => letter,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finds(typed: &str, field: &str) -> bool {
        Search { text: typed.into() }.finds(&[field, "graf Leo Tolstoy"])
    }

    #[test]
    fn english_letters_find_telugu() {
        for typed in ["kanya", "Kanyasulkam", "kanyaashulkamu", "sulka", "కన్యా", "శుల్కము", "toli"]
        {
            assert!(finds(typed, "కన్యాశుల్కము (తొలికూర్పు)"), "{typed}");
        }
        for typed in ["gurajada", "apparao", "Apparavu", "gurajaada apparaavu"] {
            assert!(finds(typed, "గురజాడ అప్పారావు"), "{typed}");
        }
        assert!(finds("girisam", "గిరీశం") && finds("sandhya", "సంధ్య") && finds("sambandham", "సంబంధం"));
        assert!(!finds("war", "కన్యాశుల్కము"));
    }

    #[test]
    fn english_letters_find_every_language_of_india() {
        for (typed, field) in [
            ("pustak", "पुस्तक की दुकान"),
            ("sarkar", "सरकार"),
            ("hindi", "हिन्दी की कहानी"),
            ("hindi", "हिंदी"),
            ("kahani", "हिन्दी की कहानी"),
            ("gyan", "ज्ञान"),
            ("zameen", "ज़मीन"),
            ("qalam", "क़लम"),
            ("kitaben", "किताबें"),
            ("vidyarthi", "विद्यार्थी"),
            ("goshta", "मराठीतील एक गोष्ट"),
            ("rabindranath", "রবীন্দ্রনাথ ঠাকুর"),
            ("bangla", "বাংলা গল্প"),
            ("pustakalay", "પુસ્તકાલય"),
            ("gujarati", "ગુજરાતી"),
            ("punjabi", "ਪੁੰਜਾਬੀ"),
            ("kitab", "ਕਿਤਾਬ"),
            ("odia", "ଓଡ଼ିଆ"),
            ("tamil", "தமிழ்க் கதை"),
            ("kadhai", "தமிழ்க் கதை"),
            ("puthagam", "புத்தகம்"),
            ("kannada", "ಕನ್ನಡ ಕಥೆ"),
            ("malayalam", "മലയാളം കഥ"),
            ("avar", "അവർ"),
            ("2026", "२०२६"),
            ("पुस्तक", "पुस्तकालय"),
        ] {
            assert!(finds(typed, field), "{typed} in {field}");
            let words = [Word { text: field.into(), joined: false, letter: 0, page: 0, area: [0; 4] }];
            assert_eq!(matcher(typed)(&words).len(), 1, "{typed} in {field}");
        }
        for (typed, field) in
            [("kitab", "कहानी"), ("qqqq", "कलम"), ("war", "सरकार"), ("peace", "தமிழ்"), ("alice", "বাংলা গল্প")]
        {
            assert!(!finds(typed, field), "{typed} in {field}");
        }
        // Their signs belong to the word, and the full stop does not.
        let words = [Word { text: "किताबें।".into(), joined: false, letter: 0, page: 0, area: [0; 4] }];
        assert_eq!(tokens(&words).len(), 1);
        assert_eq!(tokens(&words)[0].text, "किताबें");
    }

    #[test]
    fn a_key_has_only_english_words() {
        let word = |text: &str| Word { text: text.into(), joined: false, letter: 0, page: 0, area: [0; 4] };
        let words = ["The", "पुस्तक", "“Café”", "книга", "ﬁrst", "war", "కథ", "wars"].map(word);
        let (key, all, others) = key(&words);
        assert_eq!((&*key, all, others), (" the\t cafe\t ﬁrst war\t wars", 8, 3));
        // Each is still at its own place. An older vid wrote the others as they sound.
        for key in [&*key, " the\tpustaka cafe\tkniga ﬁrst war\tkata wars"] {
            let places = |typed: &str| Wanted::new(typed).places(key, 9, 9).0;
            assert_eq!(places("cafe"), [2]);
            assert_eq!(places("war"), [5, 7]);
            assert_eq!(places("first war"), []);
            assert_eq!((places("pustak"), places("पुस्तक"), places("the cafe")), (vec![], vec![], vec![]));
        }
    }

    #[test]
    fn english_ignores_capitals_accents_and_order() {
        assert!(finds("peace WAR", "War and Peace"));
        assert!(finds("tolstoy war", "War and Peace"));
        assert!(finds("rostov", "the Rostóvs"));
        assert!(finds("dont", "Don’t you see"));
        assert!(finds("", "anything"));
        assert!(!finds("alice", "War and Peace"));
        assert!(!finds("1805", "Book Two: 1850"));
        assert!(finds("1800", "Year 1800") && !finds("1800", "Year 180"));
    }

    #[test]
    #[allow(clippy::single_range_in_vec_init)]
    fn words_in_pieces_are_found_in_a_book() {
        let piece = |text: &str, joined| Word { text: text.into(), joined, letter: 0, page: 0, area: [0; 4] };
        let words = [
            piece("“Aus", false),
            piece("ter", true),
            piece("litz", true),
            piece("war", false),
            piece("—I", true),
            piece("don’t", false),
            piece("reward", false),
            piece("కన్యా", false),
            piece("శుల్కము", true),
        ];
        let find = |typed: &str| matcher(typed)(&words);
        assert_eq!(find("austerlitz"), [0..3]);
        assert_eq!(find("Auster"), [0..3]);
        assert_eq!(find("war"), [3..4]);
        assert_eq!(find("Austerlitz war i"), [0..5]);
        assert_eq!(find("auster war"), [], "only the last word may be unfinished");
        assert_eq!(find("don't"), [5..6]);
        for typed in ["kanya", "sulkam", "కన్యాశుల్కము", "శుల్క"] {
            assert_eq!(find(typed), [7..9], "{typed}");
        }
        assert_eq!(find("  "), []);
    }
}
