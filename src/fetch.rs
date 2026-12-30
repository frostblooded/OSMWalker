//! Downloads, caches and decodes map tiles on worker threads. A failed TileJSON answers every tile
//! asked for before it, so being offline fails once and not tile by tile.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::cell::{Cell, build_cell};
use crate::{DecodedTile, MAX_TILE_ZOOM, TileId, decode_tile};

/// Free vector tiles, no key needed. The TileJSON names the current tile set.
const TILEJSON_URL: &str = "https://tiles.openfreemap.org/planet";
const USER_AGENT: &str = "OSMWalker/0.1";
const WORKERS: usize = 4;
/// The longest one request may take, body included: ureq itself would wait forever.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// A decoded tile, with its street graph cell when it is a z14 tile.
pub type TileResult = (TileId, Result<(DecodedTile, Option<Cell>), String>);

/// Downloads, caches and decodes tiles, and builds street graph cells, on background threads.
pub struct TileFetcher {
    /// Each tile with the time it was asked for.
    requests: Sender<(TileId, Instant)>,
    results: Receiver<TileResult>,
}

impl TileFetcher {
    /// Starts the workers; downloaded tiles are saved under `cache_dir`.
    pub fn start(cache_dir: PathBuf) -> Self {
        let (request_sender, request_receiver) = channel();
        let (result_sender, result_receiver) = channel();
        let shared_requests = Arc::new(Mutex::new(request_receiver));
        let url_template = Arc::new(Mutex::new(Template::default()));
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
        let _ = self.requests.send((tile, Instant::now()));
    }

    /// Results that arrived since the last call, without waiting.
    pub fn finished(&self) -> impl Iterator<Item = TileResult> + '_ {
        self.results.try_iter()
    }

    /// Waits for the next result; `None` when none comes within `timeout`.
    pub fn wait(&self, timeout: Duration) -> Option<TileResult> {
        self.results.recv_timeout(timeout).ok()
    }
}

fn run_worker(
    requests: &Mutex<Receiver<(TileId, Instant)>>,
    results: &Sender<TileResult>,
    url_template: &Mutex<Template>,
    cache_dir: &Path,
) {
    loop {
        let next = requests.lock().unwrap().recv();

        let Ok((tile, asked)) = next else {
            return;
        };

        let decoded = load_tile(tile, asked, url_template, cache_dir).map(|data| {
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
    asked: Instant,
    url_template: &Mutex<Template>,
    cache_dir: &Path,
) -> Result<DecodedTile, String> {
    let cache_path = cache_path(cache_dir, tile);

    // A broken or empty file is downloaded again: he would never spawn on its streets.
    if let Ok(bytes) = std::fs::read(&cache_path)
        && !bytes.is_empty()
        && let Ok(data) = decode_tile(bytes)
    {
        return Ok(data);
    }

    let template = tile_url_template(url_template, asked, || download(TILEJSON_URL))?;

    let url = template
        .replace("{z}", &tile.z.to_string())
        .replace("{x}", &tile.x.to_string())
        .replace("{y}", &tile.y.to_string());

    let bytes = download(&url)?;
    let data = decode_tile(bytes.clone())?;

    // A failed cache write only costs a download next run. The file is replaced in one step, so a
    // crash never leaves half of it; apps that share the cache each write their own.
    let folder = cache_path.parent().unwrap();
    let temporary = cache_path.with_extension(format!("{}.tmp", std::process::id()));
    let _ = std::fs::create_dir_all(folder);
    let _ =
        std::fs::write(&temporary, &bytes).and_then(|()| std::fs::rename(&temporary, cache_path));

    Ok(data)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    ureq::get(url)
        .config()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build()
        .header("User-Agent", USER_AGENT)
        .call()
        .and_then(|mut response| response.body_mut().read_to_vec())
        .map_err(|error| format!("{url}: {error}"))
}

pub fn cache_path(cache_dir: &Path, tile: TileId) -> PathBuf {
    let file_name = format!("{}.pbf", tile.y);

    cache_dir
        .join(tile.z.to_string())
        .join(tile.x.to_string())
        .join(file_name)
}

/// The tile URL from the TileJSON, and the last failure to get it.
#[derive(Default)]
struct Template {
    url: Option<String>,
    failed: Option<(Instant, String)>,
}

/// The tile URL, fetched once and kept; the lock makes other workers wait for it. A failure answers
/// every tile `asked` for before it, so offline they don't time out one after another.
fn tile_url_template(
    cached: &Mutex<Template>,
    asked: Instant,
    download: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let mut cached = cached.lock().unwrap();

    if let Some(template) = &cached.url {
        return Ok(template.clone());
    }
    if let Some((at, error)) = &cached.failed
        && asked <= *at
    {
        return Err(error.clone());
    }

    let template = download().and_then(|bytes| parse_tilejson(&bytes));
    match &template {
        Ok(url) => cached.url = Some(url.clone()),
        Err(error) => cached.failed = Some((Instant::now(), error.clone())),
    }
    template
}

fn parse_tilejson(bytes: &[u8]) -> Result<String, String> {
    let tilejson: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let first_url = tilejson["tiles"][0].as_str();

    Ok(first_url.ok_or("TileJSON has no tiles URL")?.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    #[test]
    fn a_broken_cached_tile_is_downloaded_again() {
        let whole = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
        let tile = TileId {
            z: 14,
            x: 9253,
            y: 6039,
        };
        let dir = std::env::temp_dir().join(format!("osm_walker_tiles_{}", std::process::id()));
        let path = cache_path(&dir, tile);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let template = Mutex::new(Template {
            url: Some(format!("http://{}", server.local_addr().unwrap())),
            failed: None,
        });
        let load = || load_tile(tile, Instant::now(), &template, &dir);
        for broken in [&whole[..0], &whole[..1000], &whole[..whole.len() - 1]] {
            std::fs::write(&path, broken).unwrap();
            let data = thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut client, _) = server.accept().unwrap();
                    let _ = client.read(&mut [0; 4096]);
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        whole.len()
                    );
                    client.write_all(head.as_bytes()).unwrap();
                    client.write_all(&whole).unwrap();
                });
                load()
            });
            assert!(data.is_ok(), "{} bytes", broken.len());
            assert_eq!(std::fs::read(&path).unwrap(), whole);
        }
        // Whole, it needs no server.
        drop(server);
        assert!(load().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_tilejson_answers_the_tiles_asked_for_before_it() {
        let cached = Mutex::new(Template::default());
        let offline = || Err("offline".to_string());
        let not_again = || panic!("downloaded again");
        let asked = Instant::now();
        let first = tile_url_template(&cached, asked, offline);
        assert_eq!(first, Err("offline".into()));
        let waiting = tile_url_template(&cached, asked, not_again);
        assert_eq!(waiting, Err("offline".into()));
        // Retry asks later, so it does try again, and the URL is kept.
        let later = Instant::now() + Duration::from_secs(1);
        let online = || Ok(br#"{"tiles":["https://t/{z}"]}"#.to_vec());
        for download in [&online as &dyn Fn() -> _, &not_again] {
            let url = tile_url_template(&cached, later, download);
            assert_eq!(url, Ok("https://t/{z}".into()));
        }
    }
}
