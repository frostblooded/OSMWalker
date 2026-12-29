//! Which parts of OpenStreetMap's points of interest (shops, sights, stops) the map shows.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::data_file;

/// Each part on its own; none by default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pois {
    pub icons: bool,
    /// Also of those whose icon or dot is off.
    pub names: bool,
    /// Of those without an icon.
    pub dots: bool,
}

impl Pois {
    pub const ALL: Pois = Pois {
        icons: true,
        names: true,
        dots: true,
    };
}

/// `OSM_WALKER_POIS` names another file, for tests and screenshots.
pub fn path() -> PathBuf {
    data_file::path("OSM_WALKER_POIS", "pois/properties.json")
}

pub fn load(path: &Path) -> Result<Pois, String> {
    let mut pois = Pois::default();
    for (key, json) in &data_file::load(path)? {
        read(&mut pois, key, json).ok_or_else(|| format!("bad POI part {key}: {json}"))?;
    }
    Ok(pois)
}

/// None for anything this version does not know, which the next save would drop.
fn read(pois: &mut Pois, key: &str, json: &Value) -> Option<()> {
    let part = match key {
        "icons" => &mut pois.icons,
        "names" => &mut pois.names,
        "dots" => &mut pois.dots,
        _ => return None,
    };
    let properties = json
        .as_object()
        .filter(|properties| properties.len() == 1)?;
    *part = properties.get("shown")?.as_bool()?;
    Some(())
}

pub fn save(path: &Path, pois: &Pois) -> io::Result<()> {
    let Pois { icons, names, dots } = *pois;
    let parts = [("dots", dots), ("icons", icons), ("names", names)];
    let shown = parts.into_iter().filter(|(_, shown)| *shown);
    // The first one makes the folder.
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    let json = shown.map(|(part, _)| (part, json!({ "shown": true })));
    data_file::save(path, &json.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{name}-{}.json", std::process::id()))
    }

    #[test]
    fn every_choice_survives_a_save_and_load() {
        let folder = temp("pois-folder");
        let path = folder.join("properties.json");
        assert_eq!(load(&path), Ok(Pois::default()), "no file is all off");
        for bits in 0..8 {
            let pois = Pois {
                icons: bits & 1 > 0,
                names: bits & 2 > 0,
                dots: bits & 4 > 0,
            };
            save(&path, &pois).unwrap();
            assert_eq!(load(&path), Ok(pois));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let on = json!({ "shown": true });
        let expected = json!({ "dots": on, "icons": on, "names": on });
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), expected);
        save(&path, &Pois::default()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{}\n");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_broken_file_is_an_error() {
        let path = temp("broken-pois");
        for broken in [
            "{",
            r#"{"shops": {"shown": true}}"#,
            r#"{"icons": true}"#,
            r#"{"icons": {}}"#,
            r#"{"icons": {"shown": 1}}"#,
            r#"{"icons": {"shown": true, "size": 14}}"#,
        ] {
            std::fs::write(&path, broken).unwrap();
            assert!(load(&path).is_err(), "{broken}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
