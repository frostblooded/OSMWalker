//! How every JSON file of the game's own data (`assets/data/`) and the save are read and replaced,
//! by the rules in `assets/data/README.md`.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// The file that environment variable `env` names, for tests and screenshots, else `file` in
/// `assets/data/`.
/// shortcut: read from the source tree, so the game only finds it on this PC; embed it or ship it
/// next to the exe when the game is distributed.
pub fn path(env: &str, file: &str) -> PathBuf {
    std::env::var_os(env).map_or_else(
        || {
            let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/data");
            data.join(file)
        },
        PathBuf::from,
    )
}

/// The properties by id. No file means nothing is set; a broken one is an error, so the editor
/// never overwrites it.
pub fn load(path: &Path) -> Result<BTreeMap<String, Value>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| error.to_string()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error.to_string()),
    }
}

/// Replaces the file in one step, so a crash never leaves half of it. The first one makes the
/// folder.
pub fn save(path: &Path, json: &Value) -> io::Result<()> {
    let text = serde_json::to_string_pretty(json).expect("plain JSON") + "\n";
    let temporary = path.with_extension("json.tmp");
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, path)
}

/// An id that no thing has or had, even a deleted one, as a save may still name it: the time in
/// milliseconds, or one above `highest` when that is ahead of the clock. Newer things have higher
/// ids.
pub fn new_id(highest: Option<u64>) -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |time| time.as_millis() as u64);
    now.max(highest.map_or(0, |id| id + 1))
}

/// A numeric id as `to_string` writes it, so no two keys of a file are the same id. It stays below
/// 2^53, the whole numbers that every JSON tool keeps exact.
pub fn parse_id(key: &str) -> Option<u64> {
    let id: u64 = key.parse().ok()?;
    (id < 1 << 53 && id.to_string() == key).then_some(id)
}

/// `[lat, lon]` on the map: Web Mercator ends at about 85 degrees.
pub fn parse_lat_lon(json: &Value) -> Option<(f64, f64)> {
    let [lat, lon] = json.as_array()?.as_slice() else {
        return None;
    };
    let (lat, lon) = (lat.as_f64()?, lon.as_f64()?);
    (lat.abs() <= 85.0 && lon.abs() <= 180.0).then_some((lat, lon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_id_is_above_every_other() {
        let now = new_id(None);
        assert!(now > 1_700_000_000_000, "{now}");
        assert!(new_id(Some(5)) >= now);
        assert_eq!(new_id(Some(1 << 52)), (1 << 52) + 1);
    }

    #[test]
    fn an_id_is_written_one_way_only() {
        assert_eq!(parse_id("0"), Some(0));
        assert_eq!(parse_id("1735689600000"), Some(1_735_689_600_000));
        for bad in ["", "-1", "+1", "01", " 1", "1.0", "x", "9007199254740992"] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }
}
