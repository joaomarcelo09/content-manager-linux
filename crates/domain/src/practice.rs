//! The vanilla single-car Practice subset verified in G01.
use crate::content::{ContentIndex, LayoutKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub car: String,
    pub skin: String,
    pub track: String,
    pub layout: String,
    pub minutes: u8,
    pub weather: String,
}

const INVALID: &str =
    "Select a current car, skin and default track layout with supported conditions.";
const BASE:&str="Use a single-car vanilla Practice with a default track layout in Steam first. Check race.ini for duplicate or unsupported entries.";

impl Selection {
    pub fn validate(&self, index: &ContentIndex) -> Result<(), &'static str> {
        let car = index
            .cars
            .iter()
            .find(|c| c.id.0 == self.car)
            .ok_or(INVALID)?;
        let track = index
            .tracks
            .iter()
            .find(|t| t.id.0 == self.track)
            .ok_or(INVALID)?;
        if !car
            .skins
            .iter()
            .any(|s| s.id.car == car.id && s.id.folder == self.skin)
            || !matches!(track.layouts.as_slice(), [l] if l.id.track==track.id && l.id.kind==LayoutKind::Default)
        {
            return Err(INVALID);
        }
        self.check()
    }
    fn check(&self) -> Result<(), &'static str> {
        if self.layout != "Default"
            || !matches!(self.minutes, 10 | 20)
            || !matches!(self.weather.as_str(), "3_clear" | "4_mid_clear")
            || [&self.car, &self.skin, &self.track].iter().any(|v| {
                v.is_empty()
                    || v.len() > 255
                    || !v
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
            })
        {
            return Err(INVALID);
        }
        Ok(())
    }
    pub fn preview(&self, bytes: &[u8]) -> Result<Vec<u8>, &'static str> {
        self.check()?;
        let text = std::str::from_utf8(bytes).map_err(|_| BASE)?;
        let mut output = String::new();
        let mut section = String::new();
        let mut sections = HashSet::new();
        let mut keys = HashSet::new();
        let duration = self.minutes.to_string();
        let mut edits = std::collections::HashMap::from([
            ("RACE.MODEL", self.car.as_str()),
            ("RACE.TRACK", self.track.as_str()),
            ("CAR_0.SKIN", self.skin.as_str()),
            ("SESSION_0.DURATION_MINUTES", duration.as_str()),
            ("WEATHER.NAME", self.weather.as_str()),
        ]);
        let mut required = std::collections::HashMap::from([
            ("RACE.CONFIG_TRACK", ""),
            ("RACE.CARS", "1"),
            ("SESSION_0.TYPE", "1"),
            ("SESSION_0.SPAWN_SET", "PIT"),
            ("CAR_0.MODEL", "-"),
            ("REMOTE.ACTIVE", "0"),
            ("REPLAY.ACTIVE", "0"),
            ("BENCHMARK.ACTIVE", "0"),
        ]);
        let body = if let Some(s) = text.strip_prefix('\u{feff}') {
            output.push('\u{feff}');
            s
        } else {
            text
        };
        for line in body.split_inclusive('\n') {
            let raw = line
                .strip_suffix("\r\n")
                .or_else(|| line.strip_suffix('\n'))
                .unwrap_or(line);
            if raw.chars().any(|c| {
                (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}')
            }) {
                return Err(BASE);
            }
            let trim = raw.trim();
            if trim.is_empty() || trim.starts_with([';', '#']) {
                output.push_str(line);
                continue;
            }
            if raw.starts_with(char::is_whitespace) {
                return Err(BASE);
            }
            if trim.starts_with('[') {
                section = trim
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .ok_or(BASE)?
                    .to_ascii_uppercase();
                if section.is_empty()
                    || section.trim() != section
                    || section.contains(['[', ']'])
                    || !sections.insert(section.clone())
                    || section == "DEFAULT"
                    || (section.starts_with("SESSION_") && section != "SESSION_0")
                    || (section.starts_with("CAR_") && section != "CAR_0")
                {
                    return Err(BASE);
                }
            } else {
                let (name, value) = raw.split_once('=').ok_or(BASE)?;
                let name = name.trim_end().to_ascii_uppercase();
                if name.is_empty()
                    || name.contains([':', '[', ']', '.'])
                    || section.is_empty()
                    || !keys.insert((section.clone(), name.clone()))
                {
                    return Err(BASE);
                }
                let field = format!("{section}.{name}");
                let plain = value.split([';', '#']).next().unwrap_or_default();
                if let Some(expected) = required.remove(field.as_str()) {
                    if plain.trim() != expected {
                        return Err(BASE);
                    }
                }
                if let Some(new) = edits.remove(field.as_str()) {
                    let old = plain.trim();
                    if old.is_empty() {
                        return Err(BASE);
                    }
                    let start = raw.len() - value.len() + plain.len() - plain.trim_start().len();
                    output.push_str(&line[..start]);
                    output.push_str(new);
                    output.push_str(&line[start + old.len()..]);
                    continue;
                }
            }
            output.push_str(line);
        }
        if !edits.is_empty() || !required.is_empty() {
            return Err(BASE);
        }
        Ok(output.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const INPUT:&str="\u{feff}[RACE]\r\nMODEL = old  ; retained\r\nTRACK=prior\nCONFIG_TRACK=\nCARS=1\n[CAR_0]\nMODEL=-\nSKIN=white\n[SESSION_0]\nTYPE=1\nSPAWN_SET=PIT\nDURATION_MINUTES=0\n[WEATHER]\nNAME=other\n[REMOTE]\nACTIVE=0\n[REPLAY]\nACTIVE=0\n[BENCHMARK]\nACTIVE=0\n[Unknown]\nKey=ç=a";
    fn example() -> Selection {
        Selection {
            car: "car".into(),
            track: "test".into(),
            skin: "red".into(),
            layout: "Default".into(),
            minutes: 10,
            weather: "3_clear".into(),
        }
    }
    #[test]
    fn exact_edits() {
        let s = example();
        let out = s.preview(INPUT.as_bytes()).unwrap();
        assert_eq!(
            out,
            INPUT
                .replace("old", "car")
                .replace("prior", "test")
                .replace("white", "red")
                .replace("MINUTES=0", "MINUTES=10")
                .replace("other", "3_clear")
                .as_bytes()
        );
        assert_eq!(s.preview(&out).unwrap(), out);
    }
    #[test]
    fn unsafe_input() {
        let mut s = example();
        for extra in ["\n[race]", "\nkey=x", "\n[SESSION_1]", "\n x=b", "\r", "\0"] {
            assert!(s.preview(format!("{INPUT}{extra}").as_bytes()).is_err());
        }
        assert!(s.preview(&[255]).is_err());
        s.minutes = 21;
        assert!(s.preview(INPUT.as_bytes()).is_err());
        s.minutes = 20;
        s.skin = "../".into();
        assert!(s.preview(INPUT.as_bytes()).is_err());
    }
}
