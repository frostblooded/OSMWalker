//! The numbers of the game's rules that the editor sets: what every order pays.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::data_file;

/// What an order pays before his items and its area change it, in whole euros.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PayRates {
    /// For any order, however short.
    pub base: u64,
    /// For each kilometre from the restaurant to the client.
    pub per_km: u64,
    /// The least an order pays, after everything else.
    pub min: u64,
}

impl Default for PayRates {
    fn default() -> Self {
        PayRates {
            base: 5,
            per_km: 10,
            min: 1,
        }
    }
}

/// One of the `PayRates`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rate {
    Base,
    PerKm,
    Min,
}

impl Rate {
    pub const ALL: [Rate; 3] = [Rate::Base, Rate::PerKm, Rate::Min];

    fn key(self) -> &'static str {
        match self {
            Rate::Base => "base",
            Rate::PerKm => "per_km",
            Rate::Min => "min",
        }
    }

    pub fn default_euros(self) -> u64 {
        PayRates::default().get(self)
    }
}

impl PayRates {
    pub fn get(mut self, rate: Rate) -> u64 {
        *self.get_mut(rate)
    }

    pub fn get_mut(&mut self, rate: Rate) -> &mut u64 {
        match rate {
            Rate::Base => &mut self.base,
            Rate::PerKm => &mut self.per_km,
            Rate::Min => &mut self.min,
        }
    }
}

/// `OSM_WALKER_GAMEPLAY` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_GAMEPLAY", "gameplay/properties.json")
}

pub fn load(path: &Path) -> Result<PayRates, String> {
    let mut rates = PayRates::default();
    for (key, json) in &data_file::load(path)? {
        read(&mut rates, key, json).ok_or_else(|| format!("bad gameplay value {key}: {json}"))?;
    }
    Ok(rates)
}

/// None for anything this version does not know, which the next save would drop.
fn read(rates: &mut PayRates, key: &str, json: &Value) -> Option<()> {
    if key != "pay" {
        return None;
    }
    for (key, euros) in json.as_object()? {
        let rate = Rate::ALL.into_iter().find(|rate| rate.key() == key)?;
        *rates.get_mut(rate) = euros.as_u64()?;
    }
    Some(())
}

pub fn save(path: &Path, rates: &PayRates) -> io::Result<()> {
    let set = Rate::ALL.into_iter();
    let set = set.filter(|&rate| rates.get(rate) != rate.default_euros());
    let pay: Map<_, _> = set
        .map(|rate| (rate.key().to_string(), rates.get(rate).into()))
        .collect();
    let json = if pay.is_empty() {
        json!({})
    } else {
        json!({ "pay": pay })
    };
    data_file::save(path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    #[test]
    fn only_changed_rates_are_saved_and_all_come_back() {
        let path = temp("gameplay");
        let text = || std::fs::read_to_string(&path).unwrap();
        let mut rates = PayRates::default();
        assert_eq!(load(&path), Ok(rates), "no file is the defaults");
        save(&path, &rates).unwrap();
        assert_eq!(text(), "{}\n");
        for (i, rate) in Rate::ALL.into_iter().enumerate() {
            *rates.get_mut(rate) = i as u64 * 7;
            save(&path, &rates).unwrap();
            assert_eq!(load(&path), Ok(rates));
        }
        let expected = json!({ "pay": { "base": 0, "per_km": 7, "min": 14 } });
        assert_eq!(serde_json::from_str::<Value>(&text()).unwrap(), expected);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken-gameplay");
        for broken in [
            "{",
            r#"{"speed": {}}"#,
            r#"{"pay": 5}"#,
            r#"{"pay": {"bonus": 5}}"#,
            r#"{"pay": {"base": -1}}"#,
            r#"{"pay": {"per_km": 1.5}}"#,
        ] {
            std::fs::write(&path, broken).unwrap();
            assert!(load(&path).is_err(), "{broken}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
