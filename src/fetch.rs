use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use crate::cell::{Cell, build_cell};
use crate::{DecodedTile, MAX_TILE_ZOOM, TileId, decode_tile};

/// Free vector tiles, no key needed. The TileJSON names the current tile set.
const TILEJSON_URL: &str = "https://tiles.openfreemap.org/planet";
const USER_AGENT: &str = "OSMWalker/0.1";
const WORKERS: usize = 4;

/// A decoded tile, with its street graph cell when it is a z14 tile.
pub type TileResult = (TileId, Result<(DecodedTile, Option<Cell>), String>);

/// Downloads, caches and decodes tiles, and builds street graph cells, on background threads.
pub struct TileFetcher {
    requests: Sender<TileId>,
    results: Receiver<TileResult>,
}

impl TileFetcher {
    /// Starts the workers; downloaded tiles are saved under `cache_dir`.
    pub fn start(cache_dir: PathBuf) -> Self {
        let (request_sender, request_receiver) = channel();
        let (result_sender, result_receiver) = channel();
        let shared_requests = Arc::new(Mutex::new(request_receiver));
        let url_template = Arc::new(Mutex::new(None));
        let cache_dir = Arc::new(cache_dir);

        for _ in 0..WORKERS {
            let requests = Arc::clone(&shared_requests);
            let results = result_sender.clone();
            let template = Arc::clone(&url_template);
            let cache = Arc::clone(&cache_dir);
            thread::spawn(move || run_worker(&requests, &results, &template, &cache));
        }

        TileFetcher {
            requests: request_sender,
            results: result_receiver,
        }
    }

    pub fn request(&self, tile: TileId) {
        // A send fails only once every worker has exited, which they never do on their own.
        let _ = self.requests.send(tile);
    }

    /// Results that arrived since the last call, without waiting.
    pub fn finished(&self) -> impl Iterator<Item = TileResult> + '_ {
        self.results.try_iter()
    }

    /// Waits for the next result; `None` when none comes within `timeout`.
    pub fn wait(&self, timeout: std::time::Duration) -> Option<TileResult> {
        self.results.recv_timeout(timeout).ok()
    }
}

fn run_worker(
    requests: &Mutex<Receiver<TileId>>,
    results: &Sender<TileResult>,
    url_template: &Mutex<Option<String>>,
    cache_dir: &Path,
) {
    loop {
        let next = requests.lock().unwrap().recv();

        let Ok(tile) = next else {
            return;
        };

        let bytes = load_tile(tile, url_template, cache_dir);
        let decoded = bytes.and_then(decode_tile).map(|data| {
            let cell = (tile.z == MAX_TILE_ZOOM).then(|| build_cell(tile, &data));
            (data, cell)
        });

        if results.send((tile, decoded)).is_err() {
            return;
        }
    }
}

// shortcut: the cache ignores the tile set version and never expires; key it by version when tiles must stay fresh.
fn load_tile(
    tile: TileId,
    url_template: &Mutex<Option<String>>,
    cache_dir: &Path,
) -> Result<Vec<u8>, String> {
    let cache_path = cache_path(cache_dir, tile);

    if let Ok(bytes) = std::fs::read(&cache_path) {
        return Ok(bytes);
    }

    let template = tile_url_template(url_template)?;

    let url = template
        .replace("{z}", &tile.z.to_string())
        .replace("{x}", &tile.x.to_string())
        .replace("{y}", &tile.y.to_string());

    let mut response = ureq::get(&url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| format!("{url}: {error}"))?;

    let body = response.body_mut().read_to_vec();
    let bytes = body.map_err(|error| format!("{url}: {error}"))?;

    // A failed cache write only costs a download next run.
    let folder = cache_path.parent().unwrap();
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(&cache_path, &bytes);

    Ok(bytes)
}

pub fn cache_path(cache_dir: &Path, tile: TileId) -> PathBuf {
    let file_name = format!("{}.pbf", tile.y);

    cache_dir
        .join(tile.z.to_string())
        .join(tile.x.to_string())
        .join(file_name)
}

/// The tile URL from the TileJSON, fetched once and kept; the lock makes other workers wait for it.
fn tile_url_template(cached: &Mutex<Option<String>>) -> Result<String, String> {
    let mut cached = cached.lock().unwrap();

    if let Some(template) = cached.as_ref() {
        return Ok(template.clone());
    }

    let mut response = ureq::get(TILEJSON_URL)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|error| format!("{TILEJSON_URL}: {error}"))?;

    let body = response.body_mut().read_to_string();
    let text = body.map_err(|error| format!("{TILEJSON_URL}: {error}"))?;
    let tilejson: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    let first_url = tilejson["tiles"][0].as_str();
    let template = first_url.ok_or("TileJSON has no tiles URL")?.to_string();
    *cached = Some(template.clone());

    Ok(template)
}
