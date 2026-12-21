//! The player's save file, `save.json` in the working directory: what outlives a run (for now his
//! money). Each missing or bad key falls back to its default; it is written only on change.

use std::path::PathBuf;

use serde_json::Value;

pub const SAVE_PATH: &str = "save.json";
/// Euros earned for each goal reached.
pub const EARN: u64 = 10;

/// One field per key; add keys here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Save {
    pub money: u64,
}

impl Save {
    pub fn earn(&mut self) {
        self.money = self.money.saturating_add(EARN);
    }
}

pub fn parse_save(text: &str) -> Save {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    Save {
        money: json["money"].as_u64().unwrap_or(0),
    }
}

pub fn save_json(save: &Save) -> String {
    let json = serde_json::json!({ "money": save.money });
    serde_json::to_string_pretty(&json).expect("plain JSON") + "\n"
}

pub struct SaveFile {
    pub save: Save,
    /// The save last read from or written to the file.
    saved: Save,
    path: PathBuf,
    /// Smoke UI shots read the file but never write it.
    writes: bool,
}

impl SaveFile {
    /// A missing or unreadable file gives the default save.
    pub fn load(path: impl Into<PathBuf>, writes: bool) -> Self {
        let path = path.into();
        let save = std::fs::read_to_string(&path)
            .map(|text| parse_save(&text))
            .unwrap_or_default();
        SaveFile {
            saved: save.clone(),
            save,
            path,
            writes,
        }
    }

    /// Writes the save if it changed since it was last read or written.
    pub fn store(&mut self) {
        if !self.writes || self.save == self.saved {
            return;
        }
        self.saved = self.save.clone();
        if let Err(error) = std::fs::write(&self.path, save_json(&self.save)) {
            eprintln!("could not save {}: {error}", self.path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn money(money: u64) -> Save {
        Save { money }
    }

    #[test]
    fn save_round_trips() {
        assert_eq!(save_json(&money(120)), "{\n  \"money\": 120\n}\n");
        assert_eq!(parse_save(&save_json(&money(120))), money(120));
    }

    #[test]
    fn each_save_key_falls_back() {
        for bad in [
            "",
            "{",
            "[]",
            "null",
            "{}",
            r#"{"money":-5}"#,
            r#"{"money":1.5}"#,
            r#"{"money":"10"}"#,
        ] {
            assert_eq!(parse_save(bad), Save::default(), "{bad}");
        }
        assert_eq!(parse_save(r#"{"money":120,"later":1}"#), money(120));
    }

    #[test]
    fn earn_adds_ten_and_saturates() {
        let mut save = money(120);
        save.earn();
        assert_eq!(save, money(130));
        let mut rich = money(u64::MAX - 3);
        rich.earn();
        assert_eq!(rich, money(u64::MAX));
    }

    #[test]
    fn store_writes_only_on_change() {
        let dir = std::env::temp_dir().join(format!("osm_walker_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(SAVE_PATH);
        let read = || std::fs::read_to_string(&path).ok();

        let mut file = SaveFile::load(&path, true);
        file.store();
        assert_eq!(read(), None, "an unchanged save was written");
        file.save.earn();
        file.store();
        assert_eq!(read(), Some(save_json(&money(10))));
        assert_eq!(SaveFile::load(&path, true).save, money(10));
        std::fs::remove_file(&path).unwrap();
        file.store();
        assert_eq!(read(), None, "an unchanged save was written again");

        let mut file = SaveFile::load(&path, false);
        file.save.earn();
        file.store();
        assert_eq!(read(), None, "a read-only save was written");

        std::fs::write(&path, "{\"money\": ").unwrap();
        let mut file = SaveFile::load(&path, true);
        assert_eq!(file.save, Save::default());
        file.store();
        assert_eq!(read().as_deref(), Some("{\"money\": "));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
