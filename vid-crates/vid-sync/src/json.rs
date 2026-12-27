//! Reads and writes JSON.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    /// As it was written, so that nothing is rounded.
    Number(String),
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
}

/// Deeper than any real answer.
const DEEPEST: u32 = 64;

impl Json {
    pub fn read(text: &str) -> Result<Json, String> {
        let mut reader = Reader { text, at: 0 };
        let json = reader.value(0)?;
        reader.space();
        if reader.at < text.len() { Err(reader.wrong()) } else { Ok(json) }
    }

    pub fn text(text: impl Into<String>) -> Json {
        Json::Text(text.into())
    }

    pub fn map<const N: usize>(fields: [(&str, Json); N]) -> Json {
        Json::Map(fields.into_iter().map(|(name, json)| (name.to_owned(), json)).collect())
    }

    pub fn write(&self) -> String {
        let mut text = String::new();
        self.write_to(&mut text);
        text
    }

    fn write_to(&self, to: &mut String) {
        match self {
            Json::Null => to.push_str("null"),
            Json::Bool(yes) => to.push_str(if *yes { "true" } else { "false" }),
            Json::Number(number) => to.push_str(number),
            Json::Text(text) => quote(text, to),
            Json::List(all) => {
                to.push('[');
                for (i, json) in all.iter().enumerate() {
                    to.push_str(if i > 0 { "," } else { "" });
                    json.write_to(to);
                }
                to.push(']');
            }
            Json::Map(all) => {
                to.push('{');
                for (i, (name, json)) in all.iter().enumerate() {
                    to.push_str(if i > 0 { "," } else { "" });
                    quote(name, to);
                    to.push(':');
                    json.write_to(to);
                }
                to.push('}');
            }
        }
    }

    /// One step into it: a name in a map, or a number in a list.
    pub fn step(&self, name: &str) -> Option<&Json> {
        match self {
            Json::Map(all) => all.iter().find(|(other, _)| other == name).map(|(_, json)| json),
            Json::List(all) => all.get(name.parse::<usize>().ok()?),
            _ => None,
        }
    }

    /// Several steps: "daily.time.0".
    pub fn go(&self, path: &str) -> Option<&Json> {
        path.split('.').try_fold(self, |json, name| json.step(name))
    }

    /// As people read it. Nothing for lists and maps.
    pub fn words(&self) -> Option<String> {
        match self {
            Json::Null => Some(String::new()),
            Json::Bool(yes) => Some(if *yes { "Yes" } else { "No" }.into()),
            Json::Number(text) | Json::Text(text) => Some(text.clone()),
            Json::List(_) | Json::Map(_) => None,
        }
    }
}

fn quote(text: &str, to: &mut String) {
    to.push('"');
    for letter in text.chars() {
        match letter {
            '"' => to.push_str("\\\""),
            '\\' => to.push_str("\\\\"),
            '\n' => to.push_str("\\n"),
            letter if letter.is_control() => to.push_str(&format!("\\u{:04x}", letter as u32)),
            letter => to.push(letter),
        }
    }
    to.push('"');
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn wrong(&self) -> String {
        let line = self.text[..self.at.min(self.text.len())].matches('\n').count() + 1;
        format!("the data is not proper JSON (line {line})")
    }

    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.at).copied()
    }

    fn space(&mut self) {
        while self.peek().is_some_and(|byte| b" \t\r\n".contains(&byte)) {
            self.at += 1;
        }
    }

    /// The next thing after any space, if it is this.
    fn take(&mut self, byte: u8) -> bool {
        self.space();
        let there = self.peek() == Some(byte);
        self.at += usize::from(there);
        there
    }

    fn value(&mut self, depth: u32) -> Result<Json, String> {
        if depth > DEEPEST {
            return Err("the data has too many levels".into());
        }
        self.space();
        for (word, json) in [("null", Json::Null), ("true", Json::Bool(true)), ("false", Json::Bool(false))] {
            if self.text.as_bytes()[self.at..].starts_with(word.as_bytes()) {
                self.at += word.len();
                return Ok(json);
            }
        }
        match self.peek() {
            Some(b'"') => self.string().map(Json::Text),
            Some(b'[') => {
                self.at += 1;
                let mut all = Vec::new();
                if self.take(b']') {
                    return Ok(Json::List(all));
                }
                loop {
                    all.push(self.value(depth + 1)?);
                    if self.take(b']') {
                        return Ok(Json::List(all));
                    }
                    if !self.take(b',') {
                        return Err(self.wrong());
                    }
                }
            }
            Some(b'{') => {
                self.at += 1;
                let mut all = Vec::new();
                if self.take(b'}') {
                    return Ok(Json::Map(all));
                }
                loop {
                    self.space();
                    let name = self.string()?;
                    if !self.take(b':') {
                        return Err(self.wrong());
                    }
                    all.push((name, self.value(depth + 1)?));
                    if self.take(b'}') {
                        return Ok(Json::Map(all));
                    }
                    if !self.take(b',') {
                        return Err(self.wrong());
                    }
                }
            }
            Some(b'-' | b'0'..=b'9') => {
                let from = self.at;
                while self.peek().is_some_and(|byte| b"+-.eE0123456789".contains(&byte)) {
                    self.at += 1;
                }
                let number = &self.text[from..self.at];
                number.parse::<f64>().map(|_| Json::Number(number.into())).map_err(|_| self.wrong())
            }
            _ => Err(self.wrong()),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if self.peek() != Some(b'"') {
            return Err(self.wrong());
        }
        self.at += 1;
        let mut plain = String::new();
        loop {
            let rest = &self.text[self.at..];
            let end = rest.find(['"', '\\']).ok_or_else(|| self.wrong())?;
            plain.push_str(&rest[..end]);
            self.at += end + 1;
            if rest.as_bytes()[end] == b'"' {
                return Ok(plain);
            }
            let letter = self.peek().ok_or_else(|| self.wrong())?;
            // What follows may be a longer letter, which is wrong here.
            if !letter.is_ascii() {
                return Err(self.wrong());
            }
            self.at += 1;
            plain.push(match letter {
                b'n' => '\n',
                b't' => '\t',
                b'r' | b'b' | b'f' => ' ',
                b'u' => {
                    let first = self.four()?;
                    let pair = (0xD800..0xDC00).contains(&first) && self.text[self.at..].starts_with("\\u");
                    let code = if pair {
                        self.at += 2;
                        let second = self.four()?;
                        0x10000 + ((first - 0xD800) << 10) + (second.wrapping_sub(0xDC00) & 0x3FF)
                    } else {
                        first
                    };
                    char::from_u32(code).unwrap_or('\u{fffd}')
                }
                b'"' | b'\\' | b'/' => char::from(letter),
                _ => return Err(self.wrong()),
            });
        }
    }

    fn four(&mut self) -> Result<u32, String> {
        let digits = self.text.get(self.at..self.at + 4).filter(|text| text.bytes().all(|b| b.is_ascii_hexdigit()));
        let code = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok()).ok_or_else(|| self.wrong())?;
        self.at += 4;
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "{\"a\": [1, -2.50, 1e3, true, null, {\"b\": \"x\\n\\u0c24\\ud83d\\ude00 \\\"\u{c46}\\\"\"}], \"e\": [], \"f\": { } }";

    #[test]
    fn json_is_read() {
        let json = Json::read(TEXT).unwrap();
        assert_eq!(json.go("a.1").unwrap().words().unwrap(), "-2.50");
        assert_eq!(json.go("a.5.b").unwrap().words().unwrap(), "x\n\u{c24}\u{1f600} \"\u{c46}\"");
        assert_eq!(json.go("a.4").unwrap().words().unwrap(), "");
        assert_eq!((json.go("a.9"), json.go("a.b"), json.go("nothing")), (None, None, None));
        assert_eq!(json.go("e").unwrap().words(), None);
        assert_eq!(Json::read(&json.write()).unwrap(), json);
        let odd = Json::text("a\"b\\c\u{1}\u{85}\t\n");
        assert_eq!(Json::read(&odd.write()).unwrap(), odd);
    }

    #[test]
    fn bad_json_is_an_error() {
        for cut in (0..TEXT.len()).filter(|&cut| TEXT.is_char_boundary(cut)) {
            assert!(Json::read(&TEXT[..cut]).is_err(), "{}", &TEXT[..cut]);
        }
        let deep = "[".repeat(100_000);
        for bad in
            ["", "[1,]", "{a:1}", "[1] 2", "\"\\x\"", "\"\\u12\"", "\"\\\u{c24}\"", "--1", "nul", "<html>", &deep]
        {
            assert!(Json::read(bad).is_err());
        }
        assert_eq!(Json::read("\"\\ud83d\"").unwrap().words().unwrap(), "\u{fffd}");
    }
}
