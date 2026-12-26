//! The IP filter's sources, bans and routes. The filter itself -- parsing,
//! lookup, the checks on every connection -- is `typhon_engine::ipfilter`.
//!
//! Two inputs, combined into the one list the engine checks:
//! - **Sources**: block lists, from a file on this node or an http(s) URL, in
//!   PeerGuardian P2P, eMule `.dat` or CIDR form, gzip- or zip-compressed or
//!   not. Reloaded every `refresh_hours`, and at once when the settings change.
//!   Only while the filter is enabled.
//! - **Bans**: addresses or ranges an operator named, kept in the store. Always
//!   applied: someone who banned a peer by hand did not mean "unless the block
//!   lists are off".
//!
//! A source that fails to load keeps its last good copy rather than dropping
//! out: a block list server being down for an hour must not open the filter
//! for an hour. That copy is kept on disk for a downloaded list, so a restart
//! does not open it either, and a source that failed is tried again within
//! minutes.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use typhon_engine::ipfilter::{IpFilter, ParseStats};

use crate::api::AppState;

const SETTINGS_KEY: &str = "ip_filter";
/// A block list bigger than this is not a block list.
const MAX_SOURCE_BYTES: usize = 256 * 1024 * 1024;
/// Entries one list may have: past this it is not a block list either, and its
/// ranges would take far more memory than its text.
const MAX_ENTRIES: usize = 5_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default = "default_refresh")]
    pub refresh_hours: u64,
}

fn default_refresh() -> u64 {
    24
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            sources: Vec::new(),
            refresh_hours: default_refresh(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct SourceStatus {
    pub source: String,
    pub ranges: usize,
    pub unreadable: usize,
    pub loaded_at: i64,
    pub error: String,
}

#[derive(Default)]
struct Loaded {
    /// The settings the sources below were loaded for.
    settings: Option<Settings>,
    lists: Vec<(String, IpFilter)>,
    status: Vec<SourceStatus>,
    loaded_at: i64,
}

static LOADED: Mutex<Option<Loaded>> = Mutex::new(None);

pub fn settings(state: &AppState) -> Settings {
    read_settings(state).unwrap_or_default()
}

/// The settings, or why they could not be read: that is not a filter turned
/// off. None saved is.
fn read_settings(state: &AppState) -> anyhow::Result<Settings> {
    let store = state
        .store
        .lock()
        .map_err(|_| anyhow::anyhow!("the store is unavailable"))?;
    Ok(match store.setting(SETTINGS_KEY)? {
        Some(v) => serde_json::from_str(&v)?,
        None => Settings::default(),
    })
}

/// Bytes of a list, decompressed if they are gzip or zip. The cap is on the
/// whole output, across every zip entry: a small archive must not expand
/// without bound.
fn decompress(bytes: Vec<u8>) -> Result<String, String> {
    use std::io::Read;
    let too_big = || {
        format!(
            "larger than {} MB once decompressed",
            MAX_SOURCE_BYTES / 1024 / 1024
        )
    };
    let raw = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&bytes[..])
            .take(MAX_SOURCE_BYTES as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip: {e}"))?;
        if out.len() > MAX_SOURCE_BYTES {
            return Err(too_big());
        }
        out
    } else if bytes.starts_with(b"PK\x03\x04") {
        let mut zip =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| format!("zip: {e}"))?;
        let mut out = Vec::new();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).map_err(|e| format!("zip: {e}"))?;
            if f.is_file() {
                let room = MAX_SOURCE_BYTES.saturating_sub(out.len()) as u64;
                (&mut f)
                    .take(room + 1)
                    .read_to_end(&mut out)
                    .map_err(|e| format!("zip: {e}"))?;
                if out.len() > MAX_SOURCE_BYTES {
                    return Err(too_big());
                }
                out.push(b'\n');
            }
        }
        out
    } else {
        bytes
    };
    // No second full-size copy when the list is already UTF-8.
    Ok(String::from_utf8(raw)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn is_url(src: &str) -> bool {
    src.starts_with("http://") || src.starts_with("https://")
}

/// A source as it may appear in a log: a URL masked, a local path as it is.
fn shown(src: &str) -> String {
    if is_url(src) {
        crate::rss::mask_url(src)
    } else {
        src.to_string()
    }
}

/// What to read for a source: a URL as it is, a local path in the canonical
/// form [`allowed_local`] judged (opening the path as written would follow a
/// link changed since). The same refusal for every local path not allowed.
async fn confine_source(state: &AppState, src: &str) -> Result<String, String> {
    if is_url(src) {
        return Ok(src.to_string());
    }
    let (st, p) = (state.clone(), src.to_string());
    tokio::task::spawn_blocking(move || allowed_local(&st, &p))
        .await
        .unwrap_or_else(|e| Err(e.to_string()))
}

pub(crate) async fn fetch(source: &str) -> Result<Vec<u8>, String> {
    fetch_via(source, &[], typhon_engine::webseed::is_internal_ip).await
}

/// `fetch` with `hosts` names resolved to fixed addresses instead of by DNS,
/// and `is_internal` deciding which addresses count as internal (the seam a
/// test uses to give a name a local address).
async fn fetch_via(
    source: &str,
    hosts: &[(&str, std::net::IpAddr)],
    is_internal: fn(std::net::IpAddr) -> bool,
) -> Result<Vec<u8>, String> {
    let too_big = || format!("larger than {} MB", MAX_SOURCE_BYTES / 1024 / 1024);
    if source.starts_with("http://") || source.starts_with("https://") {
        // The daemon's own way out (`typhon_engine::egress`), or the default
        // route for a host listed in `[daemon] bypass`.
        // A list on the operator's own network is read as any other; one out
        // on the internet may not send the download on to an internal address
        // (`egress::client_resolving`).
        let guard = std::sync::Arc::new(typhon_engine::webseed::StartGuard::for_url(source));
        let route = typhon_engine::egress::route_for(&typhon_engine::egress::route(), source);
        let client = typhon_engine::egress::client_resolving(&route, hosts, guard, is_internal)?;
        let mut resp = client
            .get(source)
            .timeout(Duration::from_secs(120))
            .send()
            .await
            // The error never names the URL: a list's account and PIN are
            // often in it, and this text is logged.
            .map_err(|e| format!("download: {}", e.without_url()))?;
        if !resp.status().is_success() {
            return Err(format!("download: HTTP {}", resp.status().as_u16()));
        }
        if resp
            .content_length()
            .is_some_and(|n| n > MAX_SOURCE_BYTES as u64)
        {
            return Err(too_big());
        }
        // Counted as the bytes arrive: the body is never held past the cap.
        let mut body = Vec::new();
        while let Some(chunk) = resp
            .chunk()
            .await
            .map_err(|e| format!("download: {}", e.without_url()))?
        {
            if body.len() + chunk.len() > MAX_SOURCE_BYTES {
                return Err(too_big());
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    } else {
        let path = source.to_string();
        tokio::task::spawn_blocking(move || {
            use std::io::Read;
            // A regular file only: a device or a FIFO reports a length of 0
            // whatever it will deliver, and reading one never ends or blocks.
            // One answer for a missing path, a directory, a device and a file
            // that cannot be read: the status row is not a way to probe the
            // filesystem. The cause goes to the log.
            let unreadable = || UNREADABLE.to_string();
            let meta = std::fs::metadata(&path).map_err(|e| {
                tracing::debug!(error = %e, "ip filter source not readable");
                unreadable()
            })?;
            if !meta.is_file() {
                return Err(unreadable());
            }
            if meta.len() > MAX_SOURCE_BYTES as u64 {
                return Err(too_big());
            }
            // The read itself is capped too, whatever the stat said.
            let mut out = Vec::new();
            std::fs::File::open(&path)
                .and_then(|f| f.take(MAX_SOURCE_BYTES as u64 + 1).read_to_end(&mut out))
                .map_err(|e| {
                    tracing::debug!(error = %e, "ip filter source not readable");
                    unreadable()
                })?;
            if out.len() > MAX_SOURCE_BYTES {
                return Err(too_big());
            }
            Ok(out)
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

/// The one answer for a local source that is refused or cannot be read.
const UNREADABLE: &str = "cannot read this file";

/// The folder, under the data folder, that holds list files meant for the IP
/// filter: always allowed, whatever `download_roots` says.
const LISTS_DIR: &str = "ipfilter";

/// A local source's canonical path if it lies under a folder the daemon allows:
/// `<data_dir>/ipfilter/`, or the download roots (`pathroots::within_roots`).
/// Blocking. The same refusal for every other case, the cause kept for the log.
fn allowed_local(state: &AppState, path: &str) -> Result<String, String> {
    let canon = std::fs::canonicalize(path).map_err(|_| UNREADABLE.to_string())?;
    let own = std::fs::canonicalize(state.boot_roots.data_dir.join(LISTS_DIR))
        .ok()
        .filter(|d| d.parent().is_some());
    let ok = own.is_some_and(|d| canon.starts_with(d))
        || crate::pathroots::within_roots(state, &canon.to_string_lossy()).is_ok();
    if !ok {
        tracing::debug!("ip filter source outside the allowed folders");
        return Err(UNREADABLE.to_string());
    }
    canon
        .to_str()
        .map(str::to_string)
        .ok_or_else(|| UNREADABLE.to_string())
}

/// A list's ranges from its bytes. `remote`: what a server answered.
///
/// A text with no range in it is not a list: an "expired subscription" page,
/// a captive portal, an empty answer. Taking it would open the filter. A list
/// whose entries all allow is one, and so is a file on this node its owner
/// emptied.
fn read_list(bytes: Vec<u8>, remote: bool) -> Result<(IpFilter, ParseStats), String> {
    let text = decompress(bytes)?;
    // Counted before the ranges are built: one entry is a few bytes of text
    // and up to 32 of memory.
    let entries = |l: &&str| !l.trim().is_empty() && !l.trim_start().starts_with('#');
    if text.lines().filter(entries).nth(MAX_ENTRIES).is_some() {
        return Err(format!("more than {MAX_ENTRIES} entries"));
    }
    let (list, st) = IpFilter::parse(&text);
    let nothing = st.ranges == 0 && st.allowed == 0 && (remote || st.unreadable > 0);
    if nothing || text.trim_start().starts_with('<') {
        return Err("no address range in it: not a block list".into());
    }
    Ok((list, st))
}

/// The folder, under the data folder, of the last good copy of each list
/// downloaded: what the filter holds from a restart to the first download.
const COPIES_DIR: &str = "ipfilter-cache";

/// Where a URL's last copy is kept, named by a digest: the URL can hold an
/// account. `None` for a local source, which is already a file on this node.
fn copy_path(state: &AppState, src: &str) -> Option<PathBuf> {
    use sha2::{Digest, Sha256};
    let data = &state.boot_roots.data_dir;
    if !is_url(src) || data.as_os_str().is_empty() {
        return None;
    }
    let name = typhon_engine::torrent::hex_encode_bytes(&Sha256::digest(src.as_bytes()));
    Some(data.join(COPIES_DIR).join(format!("{name}.list")))
}

/// `read_list` for what was just fetched, kept at `copy` when it is a list.
fn read_and_keep(
    bytes: Vec<u8>,
    remote: bool,
    copy: Option<PathBuf>,
) -> Result<(IpFilter, ParseStats), String> {
    let written = copy.and_then(|to| {
        let tmp = to.with_extension("new");
        let r = std::fs::create_dir_all(to.parent()?)
            .and_then(|()| crate::privfiles::write_secret(&tmp, &bytes));
        if let Err(e) = &r {
            tracing::warn!(error = %e, "ip filter: this list cannot be kept for the next start");
        }
        r.is_ok().then_some((tmp, to))
    });
    let read = read_list(bytes, remote);
    if let Some((tmp, to)) = written {
        let kept = if read.is_ok() {
            std::fs::rename(&tmp, &to)
        } else {
            std::fs::remove_file(&tmp)
        };
        if let Err(e) = kept {
            tracing::warn!(error = %e, "ip filter: this list cannot be kept for the next start");
        }
    }
    read
}

/// The sources named by `s`, trimmed.
fn sources(s: &Settings) -> impl Iterator<Item = &str> {
    s.sources.iter().map(|x| x.trim()).filter(|x| !x.is_empty())
}

/// Nothing loaded yet in this process: start from the copies kept on disk.
/// Blocking.
fn restore(state: &AppState) {
    if LOADED.lock().map_or(true, |g| g.is_some()) {
        return;
    }
    let s = settings(state);
    if !s.enabled {
        return;
    }
    let lists: Vec<(String, IpFilter)> = sources(&s)
        .filter_map(|src| {
            let bytes = std::fs::read(copy_path(state, src)?).ok()?;
            let (list, _) = read_list(bytes, true).ok()?;
            Some((src.to_string(), list))
        })
        .collect();
    if lists.is_empty() {
        return;
    }
    if let Ok(mut g) = LOADED.lock() {
        // No `settings`: the sources themselves are still to be read.
        g.get_or_insert_with(|| Loaded {
            lists,
            ..Default::default()
        });
    }
}

/// Drop the copies of the lists the settings no longer name. Blocking.
fn prune_copies(state: &AppState, s: &Settings) {
    let wanted: Vec<PathBuf> = sources(s).filter_map(|x| copy_path(state, x)).collect();
    let dir = state.boot_roots.data_dir.join(COPIES_DIR);
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = f.path();
        if p.extension().is_some_and(|e| e == "list") && !wanted.contains(&p) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Load every source again, keeping the last good copy of any that fails.
pub async fn reload(state: &AppState) {
    reload_sources(state, false).await
}

/// [`reload`], or with `only_failed` the sources that did not load last time,
/// the others staying as they are.
async fn reload_sources(state: &AppState, only_failed: bool) {
    let s = match read_settings(state) {
        Ok(s) => s,
        Err(e) => {
            // What is in force stays, and so do the copies on disk.
            tracing::warn!(error = %e, "ip filter: its settings cannot be read, nothing is changed");
            return;
        }
    };
    {
        let state = state.clone();
        let _ = tokio::task::spawn_blocking(move || restore(&state)).await;
    }
    let (previous, before) = LOADED
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|l| (l.lists.clone(), l.status.clone())))
        .unwrap_or_default();
    let mut lists = Vec::new();
    let mut status = Vec::new();
    if s.enabled {
        let all: Vec<String> = sources(&s).map(str::to_string).collect();
        for src in all {
            let held = previous.iter().find(|(p, _)| *p == src);
            if only_failed {
                let fine = before
                    .iter()
                    .find(|r| r.source == src && r.error.is_empty());
                if let (Some(row), Some(list)) = (fine, held) {
                    status.push(row.clone());
                    lists.push(list.clone());
                    continue;
                }
            }
            let fetched = match confine_source(state, &src).await {
                Ok(target) => fetch(&target).await,
                Err(e) => Err(e),
            };
            let parsed = match fetched {
                Ok(bytes) => {
                    let (remote, copy) = (is_url(&src), copy_path(state, &src));
                    tokio::task::spawn_blocking(move || read_and_keep(bytes, remote, copy))
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                }
                Err(e) => Err(e),
            };
            match parsed {
                Ok((f, st)) => {
                    status.push(SourceStatus {
                        source: src.clone(),
                        ranges: st.ranges,
                        unreadable: st.unreadable,
                        loaded_at: crate::store::now_secs(),
                        error: String::new(),
                    });
                    lists.push((src, f));
                }
                Err(e) => {
                    tracing::warn!(source = %shown(&src), error = %e, "ip filter source failed to load");
                    let kept = held.map(|(_, f)| f.clone());
                    status.push(SourceStatus {
                        source: src.clone(),
                        ranges: kept.as_ref().map_or(0, |f| f.len()),
                        error: if kept.is_some() {
                            format!("{e} (kept the last copy)")
                        } else {
                            e
                        },
                        ..Default::default()
                    });
                    if let Some(f) = kept {
                        lists.push((src, f));
                    }
                }
            }
        }
    }
    {
        let (state, s) = (state.clone(), s.clone());
        let _ = tokio::task::spawn_blocking(move || prune_copies(&state, &s)).await;
    }
    if let Ok(mut g) = LOADED.lock() {
        *g = Some(Loaded {
            settings: Some(s),
            lists,
            status,
            loaded_at: crate::store::now_secs(),
        });
    }
    rebuild(state);
}

/// Combine the loaded lists and the bans, and hand the result to the engine.
pub fn rebuild(state: &AppState) {
    let mut parts: Vec<IpFilter> = LOADED
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref()
                .map(|l| l.lists.iter().map(|(_, f)| f.clone()).collect())
        })
        .unwrap_or_default();
    let bans = state
        .store
        .lock()
        .ok()
        .and_then(|s| s.bans().ok())
        .unwrap_or_default();
    let text: String = bans.iter().map(|(ip, _, _)| format!("{ip}\n")).collect();
    parts.push(IpFilter::parse(&text).0);
    let all = IpFilter::union(&parts);
    tracing::info!(ranges = all.len(), bans = bans.len(), "ip filter installed");
    typhon_engine::ipfilter::install(Some(all));
    // The peers already connected: each session re-checks on its next turn,
    // and these are woken so the next turn is now.
    let woken: usize = state
        .engines
        .engines()
        .iter()
        .map(|e| e.manager.wake_filtered_peers())
        .sum();
    if woken > 0 {
        tracing::info!(
            peers = woken,
            "ip filter: disconnecting peers it now blocks"
        );
    }
}

/// Reload at start, every `refresh_hours`, and within a minute of a change
/// to the settings.
pub fn spawn(state: AppState) {
    // The bans at once, before a list download that can take a minute. A
    // peer that connected in between is dropped when the full list lands:
    // every install moves the generation the sessions watch. The lists kept
    // from the last download too.
    restore(&state);
    rebuild(&state);
    tokio::spawn(async move {
        reload(&state).await;
        let mut timer = Timer {
            last: crate::store::now_secs(),
            ..Default::default()
        };
        loop {
            if !crate::shutdown::sleep(Duration::from_secs(60)).await {
                return;
            }
            tick(&state, &mut timer, crate::store::now_secs()).await;
        }
    });
}

/// The longest wait before a source that failed is tried again.
const MAX_RETRY_SECS: i64 = 3600;

/// When the sources were last read, and when those that failed are due again.
#[derive(Default)]
struct Timer {
    last: i64,
    /// Turns in a row that ended with a source not loaded.
    failures: u32,
    retry_at: i64,
}

/// Whether a source of the last load did not load.
fn some_failed() -> bool {
    LOADED.lock().is_ok_and(|g| {
        g.as_ref()
            .is_some_and(|l| l.status.iter().any(|r| !r.error.is_empty()))
    })
}

/// One turn of the loop of [`spawn`], `now` being the time it is.
async fn tick(state: &AppState, timer: &mut Timer, now: i64) {
    let s = settings(state);
    let changed = LOADED
        .lock()
        .ok()
        .map(|g| g.as_ref().and_then(|l| l.settings.clone()) != Some(s.clone()))
        .unwrap_or(true);
    let due = s.enabled && now - timer.last >= s.refresh_hours.max(1) as i64 * 3600;
    if changed || due {
        reload(state).await;
        timer.last = now;
        timer.failures = 0;
    } else if s.enabled && some_failed() && now >= timer.retry_at {
        // After 1 minute, then 2, 4... up to an hour: soon enough after a
        // start before the network, without hammering a server that is down.
        reload_sources(state, true).await;
    } else {
        return;
    }
    if some_failed() {
        timer.retry_at = now + (60i64 << timer.failures.min(6)).min(MAX_RETRY_SECS);
        timer.failures += 1;
    } else {
        timer.failures = 0;
    }
}

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

fn unauthorised() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({"error": "Invalid or missing API key"})),
    )
        .into_response()
}

fn bad(msg: impl std::fmt::Display) -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(serde_json::json!({"error": msg.to_string()})),
    )
        .into_response()
}

/// What the filter holds and has done.
pub fn status_json(state: &AppState) -> serde_json::Value {
    let (sources, loaded_at) = LOADED
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|l| (l.status.clone(), l.loaded_at)))
        .unwrap_or_default();
    let bans: Vec<serde_json::Value> = state
        .store
        .lock()
        .ok()
        .and_then(|s| s.bans().ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(ip, reason, at)| serde_json::json!({"ip": ip, "reason": reason, "added_at": at}))
        .collect();
    use std::sync::atomic::Ordering::Relaxed;
    serde_json::json!({
        "settings": settings(state),
        "ranges": typhon_engine::ipfilter::installed_len(),
        "sources": sources,
        "loaded_at": loaded_at,
        "bans": bans,
        "blocked_in": typhon_engine::ipfilter::BLOCKED_IN.load(Relaxed),
        "blocked_out": typhon_engine::ipfilter::BLOCKED_OUT.load(Relaxed),
        "dropped": typhon_engine::ipfilter::DROPPED.load(Relaxed),
    })
}

async fn status(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !crate::api::authorised(&state, &headers, &q.unwrap_or_default()) {
        return unauthorised();
    }
    Json(status_json(&state)).into_response()
}

async fn put_settings(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
    body: String,
) -> Response {
    if !crate::api::authorised(&state, &headers, &q.unwrap_or_default()) {
        return unauthorised();
    }
    let s: Settings = match serde_json::from_str(&body) {
        Ok(s) => s,
        Err(e) => return bad(e),
    };
    for src in &s.sources {
        let src = src.trim();
        // `is_absolute`, not a leading `/`: `C:\lists\level1.p2p` on Windows.
        if !(src.starts_with("http://")
            || src.starts_with("https://")
            || std::path::Path::new(src).is_absolute())
        {
            return bad(format!(
                "{src:?}: a source is an absolute path on this node or an http(s) URL"
            ));
        }
    }
    let json = serde_json::to_string(&s).unwrap_or_default();
    if let Err(e) = state
        .store
        .lock()
        .map_err(|_| "store lock".to_string())
        .and_then(|st| {
            st.put_setting(SETTINGS_KEY, &json)
                .map_err(|e| e.to_string())
        })
    {
        return bad(e);
    }
    // Applied now rather than at the next minute: the operator is looking.
    reload(&state).await;
    Json(status_json(&state)).into_response()
}

#[derive(Deserialize)]
struct BanBody {
    ip: String,
    #[serde(default)]
    reason: String,
}

async fn ban(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
    body: String,
) -> Response {
    if !crate::api::authorised(&state, &headers, &q.unwrap_or_default()) {
        return unauthorised();
    }
    let b: BanBody = match serde_json::from_str(&body) {
        Ok(b) => b,
        Err(e) => return bad(e),
    };
    let ip = b.ip.trim();
    // One address, one CIDR or one range -- exactly one, or it is a typo.
    let (_, st) = IpFilter::parse(ip);
    if st.ranges != 1 || st.unreadable != 0 {
        return bad(format!("{ip:?} is not an address, a CIDR or a range"));
    }
    if let Err(e) = state
        .store
        .lock()
        .map_err(|_| "store lock".to_string())
        .and_then(|s| s.put_ban(ip, &b.reason).map_err(|e| e.to_string()))
    {
        return bad(e);
    }
    rebuild(&state);
    Json(serde_json::json!({"status": "ok", "ip": ip})).into_response()
}

async fn unban(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
    body: String,
) -> Response {
    let query = q.unwrap_or_default();
    if !crate::api::authorised(&state, &headers, &query) {
        return unauthorised();
    }
    let b: BanBody = match serde_json::from_str(&body) {
        Ok(b) => b,
        Err(e) => return bad(e),
    };
    let gone = state
        .store
        .lock()
        .ok()
        .map(|s| s.delete_ban(b.ip.trim()).unwrap_or(false))
        .unwrap_or(false);
    if !gone {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({"error": "no such ban"})),
        )
            .into_response();
    }
    rebuild(&state);
    Json(serde_json::json!({"status": "ok"})).into_response()
}

async fn reload_route(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !crate::api::authorised(&state, &headers, &q.unwrap_or_default()) {
        return unauthorised();
    }
    reload(&state).await;
    Json(serde_json::json!({"status": "ok", "ranges": typhon_engine::ipfilter::installed_len()}))
        .into_response()
}

pub fn routes() -> axum::Router<AppState> {
    use axum::routing::{get, post};
    axum::Router::new()
        .route("/api/ipfilter", get(status).put(put_settings))
        .route("/api/ipfilter/bans", post(ban).delete(unban))
        .route("/api/ipfilter/reload", post(reload_route))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::testing::{body_json, keyed, state_from, TestState};
    use std::net::IpAddr;

    const KEY: &str = "0123456789abcdef0123456789abcdef";
    /// The filter is one per process: these tests take turns.
    pub(super) static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    pub(super) fn st(tag: &str) -> TestState {
        st_with(tag, "").0
    }

    /// A daemon whose data folder (with its `ipfilter/` folder) is `base/data`,
    /// `extra` being more `[daemon]` lines. Returns the state and `base`.
    fn st_with(tag: &str, extra: &str) -> (TestState, std::path::PathBuf) {
        let base = std::env::temp_dir().join(format!("ipf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let data = base.join("data");
        std::fs::create_dir_all(data.join("ipfilter")).unwrap();
        let toml = format!(
            "[daemon]\napi_key = \"{KEY}\"\ndata_dir = '{}'\n{extra}",
            data.display()
        );
        (state_from(tag, &toml), base)
    }

    /// The folder meant for list files.
    pub(super) fn lists(s: &TestState) -> std::path::PathBuf {
        s.state.boot_roots.data_dir.join("ipfilter")
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    pub(super) async fn put(s: &TestState, body: serde_json::Value) -> Response {
        put_settings(
            State(s.state.clone()),
            RawQuery(None),
            keyed(KEY),
            body.to_string(),
        )
        .await
    }

    /// Neither the logged source nor the download error carries what the URL
    /// holds to prove who is asking.
    #[tokio::test]
    async fn a_failing_url_source_keeps_its_credentials_out_of_the_log() {
        let url = "http://admin:s3cr3t@127.0.0.1:1/list.p2p?pin=hunter2";
        let error = fetch(url).await.expect_err("nothing listens on port 1");
        for text in [shown(url), error] {
            assert!(
                !text.contains("s3cr3t") && !text.contains("hunter2"),
                "{text}"
            );
        }
        assert_eq!(shown("/lists/a.p2p"), "/lists/a.p2p");
    }

    /// ⭐ A list from a file, a gzip one beside it, both applied; a ban on
    /// top; the status says what came from where.
    #[tokio::test]
    async fn sources_and_bans_become_one_filter() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-sources");
        let plain = lists(&s).join("list.p2p");
        std::fs::write(&plain, "Test range:198.51.100.0-198.51.100.127\n").unwrap();
        let gz = lists(&s).join("list.gz");
        {
            use std::io::Write;
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            e.write_all(b"198.51.100.200/30\n").unwrap();
            std::fs::write(&gz, e.finish().unwrap()).unwrap();
        }
        let r = put(
            &s,
            serde_json::json!({"enabled": true, "sources": [plain, gz]}),
        )
        .await;
        assert!(r.status().is_success());
        let v = body_json(r).await;
        assert_eq!(v["sources"][0]["ranges"], 1);
        assert_eq!(v["sources"][1]["ranges"], 1, "the gzip one is read too");
        assert!(typhon_engine::ipfilter::blocked(ip("198.51.100.5")));
        assert!(typhon_engine::ipfilter::blocked(ip("198.51.100.201")));
        assert!(!typhon_engine::ipfilter::blocked(ip("198.51.100.150")));

        let b = ban(
            State(s.state.clone()),
            RawQuery(None),
            keyed(KEY),
            r#"{"ip":"198.51.100.150","reason":"leecher"}"#.into(),
        )
        .await;
        assert!(b.status().is_success());
        assert!(
            typhon_engine::ipfilter::blocked(ip("198.51.100.150")),
            "a ban applies at once"
        );
        let bad_ban = ban(
            State(s.state.clone()),
            RawQuery(None),
            keyed(KEY),
            r#"{"ip":"not-an-ip"}"#.into(),
        )
        .await;
        assert_eq!(bad_ban.status(), StatusCode::BAD_REQUEST);

        // Off: the lists stop applying, the ban does not.
        put(
            &s,
            serde_json::json!({"enabled": false, "sources": [plain]}),
        )
        .await;
        assert!(
            !typhon_engine::ipfilter::blocked(ip("198.51.100.5")),
            "lists off"
        );
        assert!(
            typhon_engine::ipfilter::blocked(ip("198.51.100.150")),
            "a ban by hand is not a list"
        );
        let u = unban(
            State(s.state.clone()),
            RawQuery(None),
            keyed(KEY),
            r#"{"ip":"198.51.100.150"}"#.into(),
        )
        .await;
        assert!(u.status().is_success());
        assert!(!typhon_engine::ipfilter::blocked(ip("198.51.100.150")));
    }

    /// A source that stops loading keeps its last good copy: a list server
    /// down for an hour must not open the filter for an hour.
    #[tokio::test]
    async fn a_source_that_fails_keeps_its_last_copy() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-keep");
        let f = lists(&s).join("keep.txt");
        std::fs::write(&f, "198.51.100.77\n").unwrap();
        put(&s, serde_json::json!({"enabled": true, "sources": [f]})).await;
        assert!(typhon_engine::ipfilter::blocked(ip("198.51.100.77")));
        std::fs::remove_file(&f).unwrap();
        reload(&s.state).await;
        assert!(
            typhon_engine::ipfilter::blocked(ip("198.51.100.77")),
            "still filtered"
        );
        let v = status_json(&s.state);
        assert!(
            v["sources"][0]["error"]
                .as_str()
                .unwrap()
                .contains("kept the last copy"),
            "{v}"
        );
        put(&s, serde_json::json!({"enabled": false, "sources": []})).await;
    }

    #[tokio::test]
    async fn a_source_must_be_a_path_or_a_url_and_the_routes_need_the_key() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-refuse");
        let r = put(
            &s,
            serde_json::json!({"enabled": true, "sources": ["relative/list.txt"]}),
        )
        .await;
        assert_eq!(r.status(), StatusCode::BAD_REQUEST);
        let r = status(State(s.state.clone()), RawQuery(None), HeaderMap::new()).await;
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }

    /// The status row of a source the daemon will not read says the same
    /// thing whether the path exists, is outside the allowed folders, or does
    /// not exist, with no count and no system text.
    fn row_of(v: &serde_json::Value) -> serde_json::Value {
        let mut r = v["sources"][0].clone();
        r["source"] = serde_json::Value::Null;
        r["loaded_at"] = serde_json::Value::Null;
        r
    }

    /// A local source is read only from a folder the daemon allows
    /// (`download_roots`) or from its own `ipfilter/` folder: any other file
    /// it can read is not a list, and the status says nothing about it.
    #[tokio::test]
    async fn a_local_source_is_confined_to_the_allowed_folders() {
        let _one = SERIAL.lock().await;
        let root = std::env::temp_dir().join(format!("ipf-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (s, base) = st_with(
            "ipf-confine",
            &format!("download_roots = ['{}']\n", root.display()),
        );
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();

        let outside = elsewhere.join("outside.txt");
        std::fs::write(&outside, "203.0.113.1\n").unwrap();
        let ghost = elsewhere.join("ghost.txt");
        let in_data = s.state.boot_roots.data_dir.join("not-a-list.txt");
        std::fs::write(&in_data, "203.0.113.2\n").unwrap();
        let in_root = root.join("rooted.txt");
        std::fs::write(&in_root, "203.0.113.3\n").unwrap();
        let in_lists = lists(&s).join("own.txt");
        std::fs::write(&in_lists, "203.0.113.4\n").unwrap();

        let mut rows = Vec::new();
        for p in [&outside, &ghost, &in_data] {
            let r = put(&s, serde_json::json!({"enabled": true, "sources": [p]})).await;
            assert!(r.status().is_success());
            let v = body_json(r).await;
            assert_eq!(v["sources"][0]["error"], "cannot read this file", "{v}");
            assert_eq!(v["sources"][0]["ranges"], 0, "{v}");
            rows.push(row_of(&v));
        }
        assert_eq!(
            rows[0], rows[1],
            "an existing file outside differs from a missing one"
        );
        assert_eq!(
            rows[0], rows[2],
            "the data folder differs from any other refusal"
        );
        assert!(!typhon_engine::ipfilter::blocked(ip("203.0.113.1")));
        assert!(!typhon_engine::ipfilter::blocked(ip("203.0.113.2")));

        for (p, addr) in [(&in_root, "203.0.113.3"), (&in_lists, "203.0.113.4")] {
            let r = put(&s, serde_json::json!({"enabled": true, "sources": [p]})).await;
            let v = body_json(r).await;
            assert_eq!(v["sources"][0]["ranges"], 1, "{v}");
            assert!(
                typhon_engine::ipfilter::blocked(ip(addr)),
                "{addr} not loaded"
            );
        }
        put(&s, serde_json::json!({"enabled": false, "sources": []})).await;
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_zip_list_is_read_like_a_plain_one() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut buf);
            z.start_file("level1.p2p", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"x:10.1.0.0-10.1.0.9\n").unwrap();
            z.finish().unwrap();
        }
        let text = decompress(buf.into_inner()).unwrap();
        assert!(IpFilter::parse(&text).0.contains(ip("10.1.0.3")));
    }
}

#[cfg(test)]
mod bounds {
    use super::*;

    /// A source that is not a regular file (a device or a FIFO reports a
    /// length of 0 whatever it will deliver) is refused, not read.
    #[tokio::test]
    async fn a_local_source_must_be_a_regular_file() {
        assert!(fetch("/dev/null").await.is_err(), "a device is not a list");
        assert!(fetch("/").await.is_err(), "a directory is not a list");
        let p = std::env::temp_dir().join(format!("ipf-bounds-{}.txt", std::process::id()));
        std::fs::write(&p, "10.0.0.0/8\n").unwrap();
        let got = fetch(p.to_str().unwrap()).await;
        let _ = std::fs::remove_file(&p);
        assert_eq!(got.unwrap(), b"10.0.0.0/8\n");
    }

    /// The status row is shown to whoever holds the key: a path that is
    /// missing, a directory, a device and an unreadable file must read alike,
    /// with no operating-system text, or the filter tells what exists where.
    #[tokio::test]
    async fn a_local_source_refusal_is_one_answer() {
        let dir = std::env::temp_dir().join(format!("ipf-uniform-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("nope.txt");
        let a = fetch(missing.to_str().unwrap()).await.unwrap_err();
        let b = fetch(dir.to_str().unwrap()).await.unwrap_err();
        let c = fetch("/dev/null").await.unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(a, b, "not found and a directory differ");
        assert_eq!(a, c, "not found and a device differ");
        assert!(!a.to_lowercase().contains("os error"), "{a}");
        assert!(!a.contains("ipf-uniform"), "the path is echoed: {a}");
    }

    /// The cap on a decompressed list is a total across the archive, not one
    /// per entry.
    #[test]
    fn a_zip_is_capped_in_total_across_its_entries() {
        use std::io::Write;
        let mut buf = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut buf);
            let opt = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let chunk = vec![b'\n'; 1024 * 1024];
            for n in 0..3 {
                w.start_file(format!("e{n}"), opt).unwrap();
                for _ in 0..90 {
                    w.write_all(&chunk).unwrap();
                }
            }
            w.finish().unwrap();
        }
        let r = decompress(buf.into_inner());
        assert!(
            r.is_err(),
            "270 MiB of output must be refused, got {:?}",
            r.map(|s| s.len())
        );
    }
}

/// What a source's server answers, and what the filter then holds.
#[cfg(test)]
mod source_tests {
    use super::tests::{lists, put, st, SERIAL};
    use super::*;
    use std::io::{Read, Write};
    use std::net::IpAddr;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn blocked(s: &str) -> bool {
        typhon_engine::ipfilter::blocked(s.parse().unwrap())
    }

    /// A server on `ip` whose answer the test changes, counting its requests.
    struct Server {
        port: u16,
        reply: Arc<Mutex<String>>,
        hits: Arc<AtomicUsize>,
    }

    impl Server {
        fn start(ip: &str, reply: String) -> Server {
            let l = std::net::TcpListener::bind((ip, 0)).unwrap();
            let port = l.local_addr().unwrap().port();
            let reply = Arc::new(Mutex::new(reply));
            let hits = Arc::new(AtomicUsize::new(0));
            let (r, h) = (reply.clone(), hits.clone());
            std::thread::spawn(move || {
                while let Ok((mut sock, _)) = l.accept() {
                    h.fetch_add(1, Ordering::SeqCst);
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        match sock.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    let text = r.lock().unwrap().clone();
                    let _ = sock.write_all(text.as_bytes());
                }
            });
            Server { port, reply, hits }
        }
        fn answer(&self, reply: String) {
            *self.reply.lock().unwrap() = reply;
        }
        fn hits(&self) -> usize {
            self.hits.load(Ordering::SeqCst)
        }
        fn url(&self) -> String {
            format!("http://127.0.0.1:{}/list.p2p", self.port)
        }
    }

    fn ok(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    fn down() -> String {
        "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
    }

    async fn off(s: &crate::api::testing::TestState) {
        put(s, serde_json::json!({"enabled": false, "sources": []})).await;
    }

    /// An answer that holds no range is not a list: the last copy stays.
    #[tokio::test]
    async fn an_answer_without_a_range_keeps_the_last_copy() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-norange");
        let srv = Server::start("127.0.0.1", ok("x:198.51.100.0-198.51.100.9\n"));
        put(
            &s,
            serde_json::json!({"enabled": true, "sources": [srv.url()]}),
        )
        .await;
        assert!(blocked("198.51.100.4"), "loaded");
        for body in ["<html>subscription expired</html>", "", "# nothing here\n"] {
            srv.answer(ok(body));
            reload(&s.state).await;
            assert!(blocked("198.51.100.4"), "{body:?} opened the filter");
            let v = status_json(&s.state);
            let e = v["sources"][0]["error"].as_str().unwrap();
            assert!(e.contains("kept the last copy"), "{body:?}: {v}");
            assert_eq!(v["sources"][0]["ranges"], 1, "{body:?}: {v}");
        }
        off(&s).await;
    }

    /// A list file on this node that its owner emptied, or one whose entries
    /// all allow, blocks nothing and is no error; a file of another kind is.
    #[tokio::test]
    async fn an_emptied_local_list_is_accepted_and_another_file_is_not() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-localempty");
        let f = lists(&s).join("own.txt");
        std::fs::write(&f, "198.51.100.21\n").unwrap();
        put(&s, serde_json::json!({"enabled": true, "sources": [f]})).await;
        assert!(blocked("198.51.100.21"));
        for text in [
            "# none for now\n",
            "198.51.100.21 - 198.51.100.21 , 200 , ok\n",
        ] {
            std::fs::write(&f, text).unwrap();
            reload(&s.state).await;
            assert!(!blocked("198.51.100.21"), "{text:?}");
            assert_eq!(status_json(&s.state)["sources"][0]["error"], "", "{text:?}");
        }
        std::fs::write(&f, "198.51.100.21\n").unwrap();
        reload(&s.state).await;
        std::fs::write(&f, "not a list\n").unwrap();
        reload(&s.state).await;
        assert!(blocked("198.51.100.21"), "a page is not an emptied list");
        off(&s).await;
    }

    /// A first load that fails is tried again within minutes, not after
    /// `refresh_hours`, and a source that loaded is not asked again with it.
    #[tokio::test]
    async fn a_failed_load_is_tried_again_soon() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-retry");
        let good = Server::start("127.0.0.1", ok("203.0.113.40\n"));
        let late = Server::start("127.0.0.1", down());
        put(
            &s,
            serde_json::json!({"enabled": true, "sources": [good.url(), late.url()]}),
        )
        .await;
        assert!(blocked("203.0.113.40") && !blocked("203.0.113.50"));
        let t0 = crate::store::now_secs();
        let mut timer = Timer {
            last: t0,
            ..Default::default()
        };
        // Still down: asked again, less and less often.
        for minute in 1..=30 {
            tick(&s.state, &mut timer, t0 + minute * 60).await;
        }
        let asked = late.hits();
        assert!(
            (3..=8).contains(&asked),
            "asked {asked} times in half an hour"
        );
        late.answer(ok("203.0.113.50\n"));
        for minute in 31..=95 {
            tick(&s.state, &mut timer, t0 + minute * 60).await;
        }
        assert!(blocked("203.0.113.50"), "not loaded an hour after it is up");
        assert_eq!(status_json(&s.state)["sources"][1]["error"], "");
        assert_eq!(good.hits(), 1, "a source that loaded is left alone");
        let asked = late.hits();
        for minute in 96..=200 {
            tick(&s.state, &mut timer, t0 + minute * 60).await;
        }
        assert_eq!(late.hits(), asked, "nothing failed: nothing to retry");
        off(&s).await;
    }

    /// Settings that cannot be read are not a filter turned off: the lists in
    /// force stay, and so do their copies on disk.
    #[tokio::test]
    async fn settings_that_cannot_be_read_change_nothing() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-unreadable");
        let srv = Server::start("127.0.0.1", ok("203.0.113.70\n"));
        put(
            &s,
            serde_json::json!({"enabled": true, "sources": [srv.url()]}),
        )
        .await;
        let copy = copy_path(&s.state, &srv.url()).unwrap();
        assert!(blocked("203.0.113.70") && copy.is_file(), "loaded and kept");
        for unreadable in ["x'00'", "'{'"] {
            s.state
                .store
                .lock()
                .unwrap()
                .execute_batch_for_tests(&format!(
                    "UPDATE app_settings SET value = {unreadable} WHERE key = '{SETTINGS_KEY}'"
                ));
            tick(&s.state, &mut Timer::default(), crate::store::now_secs()).await;
            assert!(blocked("203.0.113.70"), "{unreadable} opened the filter");
            assert!(copy.is_file(), "{unreadable} deleted the copy");
        }
        off(&s).await;
    }

    /// The last good copy of a downloaded list outlives a restart.
    #[tokio::test]
    async fn the_last_copy_is_still_applied_after_a_restart() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-restart");
        let srv = Server::start("127.0.0.1", ok("203.0.113.60\n"));
        put(
            &s,
            serde_json::json!({"enabled": true, "sources": [srv.url()]}),
        )
        .await;
        assert!(blocked("203.0.113.60"));
        // What a restart forgets.
        *LOADED.lock().unwrap() = None;
        typhon_engine::ipfilter::install(None);
        srv.answer(down());
        spawn(s.state.clone());
        assert!(
            blocked("203.0.113.60"),
            "in force before the download is tried"
        );
        let tried = || {
            LOADED
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|l| l.settings.is_some())
        };
        for _ in 0..500 {
            if tried() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(tried() && srv.hits() == 2, "the download was tried");
        assert!(blocked("203.0.113.60"), "and after it failed");
        let v = status_json(&s.state);
        assert!(
            v["sources"][0]["error"]
                .as_str()
                .unwrap()
                .contains("kept the last copy"),
            "{v}"
        );
        // A source taken out of the settings leaves nothing behind.
        off(&s).await;
        *LOADED.lock().unwrap() = None;
        put(
            &s,
            serde_json::json!({"enabled": true, "sources": [srv.url()]}),
        )
        .await;
        assert!(!blocked("203.0.113.60"), "a removed source's copy is gone");
        off(&s).await;
    }

    const PUBLIC: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1));
    const INNER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 2));

    fn only_inner(ip: IpAddr) -> bool {
        ip == INNER
    }

    /// A list host out on the internet cannot send the download on to an
    /// internal address, written out or reached by a name; a list that starts
    /// on the operator's network, or stays public, is read as before.
    #[tokio::test]
    async fn a_public_list_is_not_redirected_to_an_internal_address() {
        let hosts = [
            ("lists.example", PUBLIC),
            ("mirror.example", PUBLIC),
            ("inner.example", INNER),
        ];
        let moved = |to: String| {
            format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        };
        let inner = Server::start("127.0.0.2", ok("198.51.100.1\n"));
        for target in ["127.0.0.2", "inner.example"] {
            let outer = Server::start(
                "127.0.0.1",
                moved(format!("http://{target}:{}/l", inner.port)),
            );
            let r = fetch_via(
                &format!("http://lists.example:{}/l", outer.port),
                &hosts,
                only_inner,
            )
            .await;
            assert_eq!(outer.hits(), 1, "{target}: the list host was asked");
            assert_eq!(inner.hits(), 0, "{target}: the internal address was asked");
            assert!(r.is_err(), "{target}");
        }
        let mirror = Server::start("127.0.0.1", ok("198.51.100.1\n"));
        let outer = Server::start(
            "127.0.0.1",
            moved(format!("http://mirror.example:{}/l", mirror.port)),
        );
        for url in [
            format!("http://lists.example:{}/l", outer.port),
            format!("http://inner.example:{}/l", inner.port),
        ] {
            let r = fetch_via(&url, &hosts, only_inner).await;
            assert_eq!(r.as_deref(), Ok(&b"198.51.100.1\n"[..]), "{url}");
        }
    }

    /// A list of more entries than any block list has is refused before its
    /// ranges are built.
    #[tokio::test]
    async fn a_list_with_too_many_entries_is_refused() {
        let _one = SERIAL.lock().await;
        let s = st("ipf-many");
        let f = lists(&s).join("many.txt");
        std::fs::write(&f, "192.0.2.1\n".repeat(5_000_001)).unwrap();
        put(&s, serde_json::json!({"enabled": true, "sources": [f]})).await;
        let v = status_json(&s.state);
        assert!(
            v["sources"][0]["error"]
                .as_str()
                .unwrap()
                .contains("entries"),
            "{v}"
        );
        assert!(!blocked("192.0.2.1"));
        off(&s).await;
        let _ = std::fs::remove_file(&f);
    }
}
