//! `ovoz.conf`, next to the program: `name = value` lines.

use std::path::{Path, PathBuf};

/// A key press as the keyboard hook sees it. Fn itself is handled inside the keyboard and never reaches Windows, so
/// Fn+Home is known only by the code it produces on this keyboard (learned by `ovoz setup`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub vk: u32,
    pub scan: u32,
    pub extended: bool,
    /// Ctrl = 1, Alt = 2, Shift = 4, Win = 8.
    pub mods: u32,
}

impl Key {
    fn parse(s: &str) -> Option<Key> {
        let v: Vec<u32> = s.split(',').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        let [vk, scan, extended, mods] = v[..] else { return None };
        Some(Key { vk, scan, extended: extended != 0, mods })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub hotkey: Option<Key>,
    /// Recognizer file in the models folder, without `.gz`.
    pub model: String,
    /// Language codes of that model, separated by commas.
    pub lang: String,
    /// The folder Claude works in.
    pub folder: PathBuf,
}

impl Config {
    pub fn new(home: &Path) -> Config {
        Config { hotkey: None, model: "uz.tzf".into(), lang: "uz-Latn".into(), folder: home.join("Ovoz") }
    }

    /// Settings in `text` over the defaults.
    pub fn parse(text: &str, home: &Path) -> Result<Config, String> {
        let mut c = Config::new(home);
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let bad = || format!("ovoz.conf, {}-qator tushunarsiz: {line}", i + 1);
            let (name, value) = line.split_once('=').ok_or_else(bad)?;
            let value = value.trim();
            match name.trim() {
                "hotkey" => c.hotkey = Some(Key::parse(value).ok_or_else(bad)?),
                "model" => c.model = value.into(),
                "lang" => c.lang = value.into(),
                "folder" => c.folder = value.into(),
                _ => return Err(bad()),
            }
        }
        Ok(c)
    }

    pub fn text(&self) -> String {
        let mut s = String::from("# hotkey ni qo'lda yozmang: `ovoz setup` ni ishga tushiring\n");
        if let Some(k) = self.hotkey {
            s += &format!("hotkey = {},{},{},{}\n", k.vk, k.scan, k.extended as u32, k.mods);
        }
        s + &format!("model = {}\nlang = {}\nfolder = {}\n", self.model, self.lang, self.folder.display())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut c = Config::new(Path::new("home"));
        c.hotkey = Some(Key { vk: 19, scan: 69, extended: false, mods: 1 });
        assert_eq!(Config::parse(&c.text(), Path::new("other")).unwrap(), c);
    }

    #[test]
    fn mistakes_are_reported() {
        for s in ["hotkey = 1,2", "nonsense", "colour = red"] {
            assert!(Config::parse(s, Path::new("")).unwrap_err().contains(s));
        }
    }
}
