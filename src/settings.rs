//! User settings, stored as `key=value` lines in
//! `%APPDATA%\win-screensavers\settings.ini`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::savers::{Control, Setting, LOCK, SAVERS};

/// One text per setting; always complete and valid.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings(BTreeMap<&'static str, String>);

fn all() -> impl Iterator<Item = &'static Setting> {
    SAVERS.iter().flat_map(|s| s.options).chain(&LOCK)
}

impl Setting {
    pub fn default(&self) -> String {
        match self.control {
            Control::Number(.., v, _) | Control::Choice(_, v) => v.to_string(),
            Control::Switch(on) => (on as i32).to_string(),
            Control::Text(_, text) => text.into(),
            Control::Folder | Control::Picture => String::new(),
        }
    }

    /// Lowest and highest value of a number, choice or switch.
    pub fn range(&self) -> (i32, i32) {
        match self.control {
            Control::Number(min, max, ..) => (min, max),
            Control::Choice(names, _) => (0, names.len() as i32 - 1),
            _ => (0, 1),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings(all().map(|s| (s.key, s.default())).collect())
    }
}

impl Settings {
    /// The settings window passes unsaved values to the test run this way.
    pub const ENV: &str = "WIN_SCREENSAVERS_SETTINGS";

    pub fn text(&self, key: &str) -> &str {
        self.0.get(key).unwrap_or_else(|| panic!("unknown setting {key}"))
    }

    /// Same, but the default when there is nothing to see.
    pub fn words(&self, key: &str) -> String {
        let text = self.text(key);
        if text.trim().is_empty() { all().find(|s| s.key == key).unwrap().default() } else { text.into() }
    }

    pub fn int(&self, key: &str) -> i32 {
        self.text(key).parse().unwrap_or(0)
    }

    pub fn on(&self, key: &str) -> bool {
        self.int(key) != 0
    }

    /// A percentage as a factor.
    pub fn factor(&self, key: &str) -> f32 {
        self.int(key) as f32 / 100.0
    }

    /// Invalid values are ignored or moved into range.
    pub fn set(&mut self, key: &str, value: &str) {
        let Some(setting) = all().find(|s| s.key == key) else { return };
        let value = match setting.control {
            Control::Text(max, _) => value.chars().filter(|c| !c.is_control()).take(max).collect(),
            Control::Folder | Control::Picture => value.into(),
            _ => {
                let Ok(v) = value.trim().parse::<i32>() else { return };
                let (min, max) = setting.range();
                v.clamp(min, max).to_string()
            }
        };
        self.0.insert(setting.key, value);
    }

    fn path() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("win-screensavers").join("settings.ini"))
    }

    /// Missing or invalid values fall back to the defaults.
    pub fn load() -> Self {
        if let Ok(text) = std::env::var(Self::ENV) {
            return Self::parse(&text);
        }
        Self::path().and_then(|p| std::fs::read(p).ok()).map_or_else(Self::default, |b| Self::parse(&decode(&b)))
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = Self::path().ok_or(std::io::ErrorKind::NotFound)?;
        crate::system::replace(&path, self.to_text().as_bytes())
    }

    fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            s.set(key.trim(), value);
        }
        s
    }

    pub fn to_text(&self) -> String {
        self.0.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
    }
}

/// Text of a file that may have been saved by any editor.
fn decode(bytes: &[u8]) -> String {
    if let Some(text) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = text.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_from_other_editors() {
        let text = "beziers_shapes=3\r\nmaze_size=12\r\n";
        let utf16: Vec<u8> = "\u{feff}".encode_utf16().chain(text.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        let ansi = [b"marquee_text=caf\xE9\n", text.as_bytes()].concat();
        for bytes in [text.as_bytes().to_vec(), format!("\u{feff}{text}").into_bytes(), utf16, ansi] {
            let s = Settings::parse(&decode(&bytes));
            assert_eq!((s.int("beziers_shapes"), s.int("maze_size")), (3, 12));
        }
    }

    #[test]
    fn round_trip_and_bad_input() {
        let mut s = Settings::default();
        s.set("pipes_speed", "150");
        s.set("maze_objects", "0");
        s.set("marquee_text", "a = b");
        s.set("pictures_folder", r"C:\My pictures");
        assert_eq!(Settings::parse(&s.to_text()), s);
        assert_eq!((s.int("pipes_speed"), s.on("maze_objects"), s.text("marquee_text")), (150, false, "a = b"));

        let s = Settings::parse("pipes_speed=abc\nmaze_size=9999\nnope\nunknown=1");
        assert_eq!((s.int("pipes_speed"), s.int("maze_size")), (100, 30));
    }

    #[test]
    fn keys_are_unique() {
        assert_eq!(Settings::default().0.len(), all().count());
    }
}
