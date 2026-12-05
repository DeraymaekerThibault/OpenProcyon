//! The little JSON the relay needs: a strict parser for one line (RFC 8259, nesting capped) that also remembers where each object
//! member's value sits in the text, so a host's `GameInfo` is checked to be JSON and handed on as it came, never rebuilt. And `quote`
//! for the strings the relay writes. No dependency: the relay is std only (relay/README.md).
use std::ops::Range;

/// Deepest nesting a line may have; deeper is refused (a `GameInfo` is two levels deep).
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<Member>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub key: String,
    pub value: Json,
    /// Where the value is in the parsed text.
    pub raw: Range<usize>,
}

/// One JSON value filling the whole text (surrounding whitespace allowed), or None.
pub fn parse(text: &str) -> Option<Json> {
    let mut p = Parser { s: text.as_bytes(), i: 0 };
    let v = p.value(0)?;
    p.ws();
    (p.i == p.s.len()).then_some(v)
}

impl Json {
    pub fn member(&self, key: &str) -> Option<&Member> {
        match self {
            Json::Obj(ms) => ms.iter().find(|m| m.key == key),
            _ => None,
        }
    }
    pub fn get(&self, key: &str) -> Option<&Json> {
        self.member(key).map(|m| &m.value)
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    /// A whole number from 0 to 2^53.
    pub fn as_uint(&self) -> Option<u64> {
        match *self {
            Json::Num(n) if n >= 0.0 && n.fract() == 0.0 && n <= 9_007_199_254_740_992.0 => Some(n as u64),
            _ => None,
        }
    }
    pub fn is_obj(&self) -> bool {
        matches!(self, Json::Obj(_))
    }
}

/// `s` as a JSON string literal.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }
    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.i += 1;
        Some(b)
    }
    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn lit(&mut self, word: &[u8], v: Json) -> Option<Json> {
        if self.s[self.i..].starts_with(word) {
            self.i += word.len();
            Some(v)
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.ws();
        match self.peek()? {
            b'{' => {
                self.i += 1;
                let mut ms = Vec::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Some(Json::Obj(ms));
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    self.ws();
                    (self.next()? == b':').then_some(())?;
                    self.ws();
                    let start = self.i;
                    let value = self.value(depth + 1)?;
                    ms.push(Member { key, value, raw: start..self.i });
                    self.ws();
                    match self.next()? {
                        b',' => continue,
                        b'}' => return Some(Json::Obj(ms)),
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Some(Json::Arr(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.next()? {
                        b',' => continue,
                        b']' => return Some(Json::Arr(items)),
                        _ => return None,
                    }
                }
            }
            b'"' => self.string().map(Json::Str),
            b't' => self.lit(b"true", Json::Bool(true)),
            b'f' => self.lit(b"false", Json::Bool(false)),
            b'n' => self.lit(b"null", Json::Null),
            b'-' | b'0'..=b'9' => self.number(),
            _ => None,
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        self.i - start
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        match self.peek()? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                self.digits();
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            (self.digits() > 0).then_some(())?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            (self.digits() > 0).then_some(())?;
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        // Rust reads a number past f64's range as infinity; the game's reader refuses it, so the relay must too, or a host's
        // `info` holding `1e400` would make every `list` answer unreadable.
        text.parse::<f64>().ok().filter(|n| n.is_finite()).map(Json::Num)
    }

    fn hex4(&mut self) -> Option<u32> {
        let h = self.s.get(self.i..self.i + 4)?;
        // Exactly four hex digits: `from_str_radix` alone also takes a leading `+` (`\u+041`), which JSON does not.
        h.iter().all(u8::is_ascii_hexdigit).then_some(())?;
        let v = u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?;
        self.i += 4;
        Some(v)
    }

    fn string(&mut self) -> Option<String> {
        (self.next()? == b'"').then_some(())?;
        let mut out = Vec::new();
        loop {
            match self.next()? {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let c = match self.next()? {
                        b'"' => '"',
                        b'\\' => '\\',
                        b'/' => '/',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'u' => {
                            let hi = self.hex4()?;
                            let code = if (0xD800..0xDC00).contains(&hi) {
                                // A surrogate pair: the low half must follow.
                                (self.next()? == b'\\' && self.next()? == b'u').then_some(())?;
                                let lo = self.hex4()?;
                                (0xDC00..0xE000).contains(&lo).then_some(())?;
                                0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00)
                            } else {
                                hi
                            };
                            char::from_u32(code)?
                        }
                        _ => return None,
                    };
                    let mut buf = [0; 4];
                    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                }
                b if b < 0x20 => return None,
                b => out.push(b),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_first_line_and_keeps_raw_values() {
        let line = r#"{"relay":1,"op":"host","info":{"name":"A \"b\"","mods":[],"n":-1.5e2}}"#;
        let j = parse(line).unwrap();
        assert_eq!(j.get("relay").and_then(Json::as_uint), Some(1));
        assert_eq!(j.get("op").and_then(Json::as_str), Some("host"));
        let info = j.member("info").unwrap();
        assert_eq!(&line[info.raw.clone()], r#"{"name":"A \"b\"","mods":[],"n":-1.5e2}"#);
        assert_eq!(info.value.get("name").and_then(Json::as_str), Some("A \"b\""));
        assert_eq!(info.value.get("n"), Some(&Json::Num(-150.0)));
    }

    #[test]
    fn refuses_what_is_not_json() {
        for bad in ["", "GET / HTTP/1.1", "{", "{\"a\":1,}", "[1 2]", "{\"a\":01}", "{\"a\":1.}", "\"\\x\"", "\"\\ud800\"", "{\"a\":tru}", "{} {}", "\"a\u{1}\""] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert_eq!(parse(&format!("{}1{}", "[".repeat(40), "]".repeat(40))), None, "too deep");
        assert!(parse(&format!("{}1{}", "[".repeat(10), "]".repeat(10))).is_some());
    }

    /// What the game's reader (serde_json) refuses, the relay refuses too, so no host's `info` can spoil a `list` answer.
    #[test]
    fn refuses_what_the_game_reader_refuses() {
        let long = format!("1{}", "0".repeat(400));
        for bad in [r#""\u+041""#, r#""\u-041""#, r#""\u 041""#, r#""\ud83d\u+e00""#, "1e400", "-1e999", long.as_str()] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        assert_eq!(parse(r#""A""#), Some(Json::Str("A".into())));
        assert_eq!(parse("1e308"), Some(Json::Num(1e308)));
        assert_eq!(parse("1e-400"), Some(Json::Num(0.0)));
    }

    #[test]
    fn strings_round_trip_through_quote() {
        for s in ["", "plain", "q\"b\\s/", "tab\tnl\nbell\u{7}", "é→😀"] {
            assert_eq!(parse(&quote(s)), Some(Json::Str(s.to_string())));
        }
        assert_eq!(parse(r#""\ud83d\ude00""#), Some(Json::Str("😀".into())));
    }

    #[test]
    fn uint_is_whole_and_non_negative() {
        assert_eq!(Json::Num(3.0).as_uint(), Some(3));
        assert_eq!(Json::Num(3.5).as_uint(), None);
        assert_eq!(Json::Num(-1.0).as_uint(), None);
        assert_eq!(Json::Str("3".into()).as_uint(), None);
    }
}
