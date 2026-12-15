use cm_domain::discovery::DiscoveryError as Error;
use std::str::Chars;

const MAX_DEPTH: usize = 64;
const MAX_ENTRIES: usize = 262_144;

pub(super) enum Value {
    Text(String),
    Object(Vec<(String, Value)>),
}

impl Value {
    pub(super) fn text(&self) -> Result<&str, Error> {
        match self {
            Self::Text(text) => Ok(text),
            Self::Object(_) => Err(Error::Malformed),
        }
    }

    pub(super) fn entries(&self) -> Result<&[(String, Value)], Error> {
        match self {
            Self::Object(entries) => Ok(entries),
            Self::Text(_) => Err(Error::Malformed),
        }
    }

    pub(super) fn field(&self, key: &str) -> Result<&str, Error> {
        let mut matches = self
            .entries()?
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(key));
        let (_, value) = matches.next().ok_or(Error::Malformed)?;
        if matches.next().is_some() {
            return Err(Error::Malformed);
        }
        value.text()
    }
}

pub(super) fn parse(input: &str, section: &str) -> Result<Value, Error> {
    let mut parser = Parser {
        chars: input.trim_start_matches('\u{feff}').chars(),
        remaining: MAX_ENTRIES,
    };
    if !parser.string()?.eq_ignore_ascii_case(section) {
        return Err(Error::Malformed);
    }
    let value = parser.object(1)?;
    if parser.peek().is_some() {
        return Err(Error::Malformed);
    }
    Ok(value)
}

struct Parser<'a> {
    chars: Chars<'a>,
    remaining: usize,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<char> {
        loop {
            while self.chars.as_str().starts_with(char::is_whitespace) {
                self.chars.next();
            }
            if !self.chars.as_str().starts_with("//") {
                return self.chars.clone().next();
            }
            self.chars.find(|&c| c == '\n');
        }
    }

    fn string(&mut self) -> Result<String, Error> {
        if self.peek() != Some('"') {
            return Err(Error::Malformed);
        }
        self.chars.next();
        let mut text = String::new();
        while let Some(c) = self.chars.next() {
            match c {
                '"' => return Ok(text),
                '\\' => match self.chars.next() {
                    Some(escaped @ ('"' | '\\')) => text.push(escaped),
                    _ => return Err(Error::Malformed),
                },
                c if c.is_control() => return Err(Error::Malformed),
                _ => text.push(c),
            }
        }
        Err(Error::Malformed)
    }

    fn object(&mut self, depth: usize) -> Result<Value, Error> {
        if depth > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        if self.peek() != Some('{') {
            return Err(Error::Malformed);
        }
        self.chars.next();
        let mut entries = Vec::new();
        while self.peek() != Some('}') {
            self.remaining = self.remaining.checked_sub(1).ok_or(Error::TooManyEntries)?;
            let key = self.string()?;
            let value = match self.peek() {
                Some('{') => self.object(depth + 1)?,
                _ => Value::Text(self.string()?),
            };
            entries.push((key, value));
        }
        self.chars.next();
        Ok(Value::Object(entries))
    }
}
