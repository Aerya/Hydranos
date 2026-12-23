//! Which pieces are known to be good, and the check of the others before they
//! are sent.
//!
//! A torrent added without a check, or whose files were edited after it, can
//! hold pieces that do not match their hash. Before the first block of a piece
//! goes out, the piece is read whole and hashed, unless it is already proven
//! AND its files still have the size and the date they had then. One that
//! fails is not sent: it leaves what the torrent holds, and the torrent's
//! error says so.
//!
//! What this does not see: a file changed without its size or its date moving
//! (a tool that puts the old date back, a disk that flips a bit). Only a
//! recheck reads everything again. Nor an edit made by another program while
//! this torrent is downloading into the same file: our own writes move the
//! date too. An edit made before the first of them is seen (`before_write`).

use std::collections::HashMap;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::{OnceCell, Semaphore};

use super::meta::{now_secs, TorrentMeta, TorrentState};
use super::TorrentStatus;
use crate::disk::PieceRead;

/// How long a look at a file's size and date is good for.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How long a piece that could not be checked goes without another try.
const UNKNOWN_FOR: Duration = Duration::from_secs(60);
/// How long a piece whose file was being written is refused for.
const CHANGING_FOR: Duration = Duration::from_secs(5);
/// How long a file must have been left alone before a piece of it that does
/// not match is taken for false: a slow copy into a file already at its full
/// size can go seconds without a write.
const CALM_FOR: Duration = Duration::from_secs(60);
/// Memory the pieces being checked may take together, in MiB.
const BUDGET_MIB: u32 = 256;

static ON: AtomicBool = AtomicBool::new(true);

/// `[daemon] verify_on_upload`, applied live.
pub fn set_verify_on_upload(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Pieces checked before being sent, by verdict, and files found changed.
pub static GOOD: AtomicU64 = AtomicU64::new(0);
pub static BAD: AtomicU64 = AtomicU64::new(0);
pub static UNKNOWN: AtomicU64 = AtomicU64::new(0);
pub static CHANGED_FILES: AtomicU64 = AtomicU64::new(0);

fn budget() -> Arc<Semaphore> {
    static B: std::sync::OnceLock<Arc<Semaphore>> = std::sync::OnceLock::new();
    B.get_or_init(|| Arc::new(Semaphore::new(BUDGET_MIB as usize)))
        .clone()
}

/// A file's size and modification date, in nanoseconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub len: u64,
    pub mtime: i64,
}

impl Stamp {
    /// Touches the disk: never on the async runtime.
    pub fn of(path: &std::path::Path) -> std::io::Result<Stamp> {
        let m = std::fs::metadata(path)?;
        let mtime = match m.modified()?.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
            Err(e) => i64::try_from(e.duration().as_nanos()).map_or(i64::MIN, |n| -n),
        };
        Ok(Stamp {
            len: m.len(),
            mtime,
        })
    }
}

/// A file some proven piece is in.
struct Seen {
    file: u32,
    /// `None` = we wrote to it since it was last looked at, so its date says
    /// nothing: the pieces written were hashed on their way down.
    stamp: Option<Stamp>,
    /// Last look, `None` = not since this start.
    looked: Option<Instant>,
    /// Last write of ours, `None` = none since `stamp` was taken.
    written: Option<Instant>,
}

enum Slot {
    /// Being checked: everyone who asks waits for the one verdict.
    Running(Arc<OnceCell<Verdict>>),
    /// Not checked, and not tried again before this.
    Held(Instant, Verdict),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Good,
    Bad,
    /// It could not be checked (no metainfo, the disk refused). Sent as it
    /// would be without this check, whose read then says what is wrong.
    Unknown,
    /// Not whole, but its file is missing or was written a moment ago: not
    /// sent, and not condemned.
    Changing,
}

impl Verdict {
    fn sends(self) -> bool {
        matches!(self, Verdict::Good | Verdict::Unknown)
    }
}

enum Need {
    Nothing,
    /// Proven, but these files were not looked at for a while.
    Look(Range<usize>),
    Wait(Arc<OnceCell<Verdict>>),
    Said(Verdict),
}

#[derive(Default)]
struct Inner {
    /// One bit per piece. Empty when none is proven, or all are.
    bits: Vec<u8>,
    all: bool,
    count: u32,
    /// Sorted by file.
    files: Vec<Seen>,
    /// When a piece was last proven, unix seconds.
    checked_at: i64,
    slots: HashMap<u32, Slot>,
    /// Held by whoever looks at files: the others wait for what it finds.
    gate: Arc<tokio::sync::Mutex<()>>,
    /// Moves with anything the record keeps.
    generation: u64,
}

impl Inner {
    fn has(&self, piece: u32) -> bool {
        self.all
            || self
                .bits
                .get(piece as usize / 8)
                .is_some_and(|b| b & (0x80 >> (piece % 8)) != 0)
    }

    fn set(&mut self, piece: u32, total: u32) {
        if piece >= total || self.has(piece) {
            return;
        }
        if self.bits.is_empty() {
            self.bits = vec![0; (total as usize).div_ceil(8)];
        }
        self.bits[piece as usize / 8] |= 0x80 >> (piece % 8);
        self.count += 1;
        if self.count == total {
            self.all = true;
            self.bits = Vec::new();
        }
        self.generation += 1;
    }

    fn clear(&mut self, piece: u32, total: u32) {
        if piece >= total || !self.has(piece) {
            return;
        }
        if self.all {
            self.all = false;
            self.bits = super::full_bitfield(total);
        }
        self.bits[piece as usize / 8] &= !(0x80 >> (piece % 8));
        self.count -= 1;
        self.generation += 1;
    }

    fn seen(&mut self, file: u32) -> &mut Seen {
        let at = match self.files.binary_search_by_key(&file, |s| s.file) {
            Ok(at) => at,
            Err(at) => {
                self.files.insert(
                    at,
                    Seen {
                        file,
                        stamp: None,
                        looked: None,
                        written: None,
                    },
                );
                at
            }
        };
        &mut self.files[at]
    }

    /// Whether one of `files` was not looked at for a while.
    fn stale(&self, meta: &TorrentMeta, files: Range<usize>, now: Instant) -> bool {
        files.filter(|i| meta.files[*i].length > 0).any(|i| {
            self.stamp_of(i as u32)
                .and_then(|s| s.looked)
                .is_none_or(|at| now.saturating_duration_since(at) >= LOOK_EVERY)
        })
    }

    fn stamp_of(&self, file: u32) -> Option<&Seen> {
        self.files
            .binary_search_by_key(&file, |s| s.file)
            .ok()
            .map(|at| &self.files[at])
    }
}

/// One word on a torrent that proved nothing, which is most of a library.
#[derive(Default)]
pub struct Proofs(Mutex<Option<Box<Inner>>>);

/// The files, by index, whose bytes are in `piece`. Empty files are in the
/// range when they sit between two others; callers skip them.
fn files_of(meta: &TorrentMeta, piece: u32) -> Range<usize> {
    let from = piece as u64 * meta.piece_length as u64;
    let to = from + meta.piece_size(piece) as u64;
    let start = meta.files.partition_point(|f| f.offset + f.length <= from);
    let end = meta.files.partition_point(|f| f.offset < to);
    start..end.max(start)
}

/// The pieces with a byte of file `i`.
fn pieces_of(meta: &TorrentMeta, i: usize) -> Range<u32> {
    let plen = meta.piece_length as u64;
    match meta.files.get(i) {
        Some(f) if f.length > 0 && plen > 0 => {
            (f.offset / plen) as u32..((f.offset + f.length - 1) / plen) as u32 + 1
        }
        _ => 0..0,
    }
}

impl Proofs {
    fn lock(&self) -> MutexGuard<'_, Option<Box<Inner>>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Moves with anything `save` would write differently, 0 for nothing.
    pub fn generation(&self) -> u64 {
        self.lock().as_ref().map_or(0, |i| i.generation)
    }

    /// How many pieces are proven.
    pub fn count(&self) -> u32 {
        self.lock().as_ref().map_or(0, |i| i.count)
    }

    pub fn is_proven(&self, piece: u32) -> bool {
        self.lock().as_ref().is_some_and(|i| i.has(piece))
    }

    /// What must happen before `piece` is sent. Touches no disk.
    fn need(&self, meta: &TorrentMeta, piece: u32, now: Instant) -> Need {
        let mut g = self.lock();
        let inner = g.get_or_insert_with(Default::default);
        if inner.has(piece) {
            let files = files_of(meta, piece);
            return if inner.stale(meta, files.clone(), now) {
                Need::Look(files)
            } else {
                Need::Nothing
            };
        }
        match inner.slots.get(&piece) {
            Some(Slot::Running(cell)) => return Need::Wait(cell.clone()),
            Some(Slot::Held(until, v)) if now < *until => return Need::Said(*v),
            _ => {}
        }
        // The holds that ran out go here, so the map stays the size of what
        // is being asked for.
        inner
            .slots
            .retain(|_, s| !matches!(s, Slot::Held(until, _) if now >= *until));
        let cell = Arc::new(OnceCell::new());
        inner.slots.insert(piece, Slot::Running(cell.clone()));
        Need::Wait(cell)
    }

    fn gate(&self) -> Arc<tokio::sync::Mutex<()>> {
        self.lock()
            .get_or_insert_with(Default::default)
            .gate
            .clone()
    }

    fn stale(&self, meta: &TorrentMeta, files: Range<usize>, now: Instant) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|i| i.stale(meta, files, now))
    }

    /// The disk would not say: not asked again for a while. The read that
    /// follows reports it.
    fn could_not_look(&self, files: Range<usize>, now: Instant) {
        if let Some(inner) = self.lock().as_mut() {
            for i in files {
                inner.seen(i as u32).looked = Some(now);
            }
        }
    }

    /// The files of `piece` whose date we know: a write must compare it first.
    pub fn dated(&self, meta: &TorrentMeta, piece: u32) -> Vec<u32> {
        let g = self.lock();
        let Some(inner) = g.as_ref() else {
            return Vec::new();
        };
        files_of(meta, piece)
            .map(|i| i as u32)
            .filter(|i| inner.stamp_of(*i).is_some_and(|s| s.stamp.is_some()))
            .collect()
    }

    fn has_date(&self, file: u32) -> bool {
        self.lock()
            .as_ref()
            .and_then(|i| i.stamp_of(file))
            .is_some_and(|s| s.stamp.is_some())
    }

    /// We are about to write to `files`: their dates are ours from here.
    fn writing(&self, files: &[u32]) {
        let now = Instant::now();
        if let Some(inner) = self.lock().as_mut() {
            for i in files {
                let s = inner.seen(*i);
                s.stamp = None;
                s.written = Some(now);
                inner.generation += 1;
            }
        }
    }

    /// Files just looked at. One whose stamp moved takes its pieces' proofs
    /// with it. Returns the files that changed.
    fn looked(&self, meta: &TorrentMeta, stamps: &[(u32, Stamp)], now: Instant) -> Vec<u32> {
        let mut g = self.lock();
        let inner = g.get_or_insert_with(Default::default);
        let mut changed = Vec::new();
        for (file, stamp) in stamps {
            let s = inner.seen(*file);
            // Written by us a moment ago: the date is still moving.
            let ours = s.stamp.is_none()
                && s.written
                    .is_some_and(|at| now.saturating_duration_since(at) < LOOK_EVERY);
            if ours {
                continue;
            }
            let was = s.stamp.replace(*stamp);
            s.looked = Some(now);
            s.written = None;
            if was == Some(*stamp) {
                continue;
            }
            inner.generation += 1;
            if was.is_some() {
                for p in pieces_of(meta, *file as usize) {
                    inner.clear(p, meta.num_pieces());
                }
                changed.push(*file);
            }
        }
        changed
    }

    /// `piece` was read and matched, its files at `stamps` before the read.
    /// Not recorded when one of them moved since: the proof is of bytes that
    /// may be gone.
    fn proved(&self, meta: &TorrentMeta, piece: u32, stamps: &[(u32, Stamp)]) {
        let mut g = self.lock();
        let inner = g.get_or_insert_with(Default::default);
        let same = stamps.iter().all(|(file, stamp)| {
            inner
                .stamp_of(*file)
                .is_some_and(|s| s.stamp.is_none_or(|was| was == *stamp))
        });
        if same {
            inner.set(piece, meta.num_pieces());
            inner.checked_at = now_secs();
        }
    }

    /// A piece of a download was hashed and written: it is proven, and its
    /// files' dates are ours until the writes stop.
    pub fn wrote(&self, meta: &TorrentMeta, piece: u32) {
        let mut g = self.lock();
        let inner = g.get_or_insert_with(Default::default);
        let now = Instant::now();
        for i in files_of(meta, piece).filter(|i| meta.files[*i].length > 0) {
            let s = inner.seen(i as u32);
            s.stamp = None;
            s.looked = Some(now);
            s.written = Some(now);
        }
        inner.set(piece, meta.num_pieces());
        inner.checked_at = now_secs();
    }

    /// A download ended: its files are at these stamps. Only fills in the
    /// ones we wrote; another keeps what it was proven against.
    pub fn settle(&self, stamps: &[(u32, Stamp)]) {
        let mut g = self.lock();
        let Some(inner) = g.as_mut() else { return };
        for (file, stamp) in stamps {
            let s = inner.seen(*file);
            if s.stamp.is_none() {
                s.stamp = Some(*stamp);
                s.written = None;
                inner.generation += 1;
            }
        }
    }

    /// A check read `range` whole and found `verified` good, the files at
    /// `stamps` before it read them.
    pub fn rechecked(
        &self,
        meta: &TorrentMeta,
        range: Range<u32>,
        verified: &[u32],
        stamps: &[(u32, Stamp)],
    ) {
        let total = meta.num_pieces();
        let mut g = self.lock();
        let inner = g.get_or_insert_with(Default::default);
        for (file, stamp) in stamps {
            let s = inner.seen(*file);
            let moved = s.stamp.is_some_and(|was| was != *stamp);
            s.stamp = Some(*stamp);
            s.written = None;
            // Looked at when the check began, which may be hours ago.
            s.looked = None;
            if moved {
                for p in pieces_of(meta, *file as usize) {
                    inner.clear(p, total);
                }
            }
        }
        for p in range {
            inner.clear(p, total);
            inner.slots.remove(&p);
        }
        for p in verified {
            // A file that could not be looked at has no date to be held to.
            let dated = files_of(meta, *p)
                .filter(|i| meta.files[*i].length > 0)
                .all(|i| inner.stamp_of(i as u32).is_some_and(|s| s.stamp.is_some()));
            if dated {
                inner.set(*p, total);
            }
        }
        inner.checked_at = now_secs();
        inner.generation += 1;
    }

    /// The files are somewhere else now: look at them before the next piece.
    pub fn moved(&self) {
        if let Some(inner) = self.lock().as_mut() {
            for s in &mut inner.files {
                if s.stamp.is_some() {
                    s.looked = None;
                }
            }
        }
    }

    fn end(&self, piece: u32, cell: &Arc<OnceCell<Verdict>>, v: Verdict, now: Instant) {
        let mut g = self.lock();
        let Some(inner) = g.as_mut() else { return };
        // Everyone who waited comes here; the first one settles it.
        if !matches!(inner.slots.get(&piece), Some(Slot::Running(c)) if Arc::ptr_eq(c, cell)) {
            return;
        }
        let hold = match v {
            Verdict::Unknown => Some(UNKNOWN_FOR),
            Verdict::Changing => Some(CHANGING_FOR),
            Verdict::Good | Verdict::Bad => None,
        };
        match hold {
            Some(d) => inner.slots.insert(piece, Slot::Held(now + d, v)),
            None => inner.slots.remove(&piece),
        };
    }

    /// For the record: `1;<unix seconds>;<* or the bits in hex>;<file>:<size>:<date>,...`
    /// '' when nothing is proven. A piece in a file with no stamp (being
    /// written) is left out: nothing could tell, after a restart, whether the
    /// file is still the one that was read.
    pub fn save(&self, meta: &TorrentMeta) -> String {
        let g = self.lock();
        let Some(inner) = g.as_ref().filter(|i| i.count > 0) else {
            return String::new();
        };
        let total = meta.num_pieces();
        let mut bits = if inner.all {
            super::full_bitfield(total)
        } else {
            inner.bits.clone()
        };
        let mut whole = inner.all;
        for s in inner.files.iter().filter(|s| s.stamp.is_none()) {
            for p in pieces_of(meta, s.file as usize) {
                bits[p as usize / 8] &= !(0x80 >> (p % 8));
                whole = false;
            }
        }
        if bits.iter().all(|b| *b == 0) {
            return String::new();
        }
        let bits = if whole {
            "*".to_string()
        } else {
            super::hex_encode_bytes(&bits)
        };
        let files: Vec<String> = inner
            .files
            .iter()
            .filter_map(|s| s.stamp.map(|t| format!("{}:{}:{}", s.file, t.len, t.mtime)))
            .collect();
        format!("1;{};{};{}", inner.checked_at, bits, files.join(","))
    }

    /// Back from the record. One that does not read, or does not fit the
    /// torrent, proves nothing: its pieces are checked again as they are
    /// asked for.
    pub fn restore(&self, meta: &TorrentMeta, saved: &str) {
        if saved.is_empty() {
            return;
        }
        let read = Self::parse(meta, saved);
        if read.is_none() {
            tracing::warn!(torrent = %meta.name, "the saved piece checks could not be read; pieces are checked again before being sent");
        }
        *self.lock() = read.map(Box::new);
    }

    fn parse(meta: &TorrentMeta, saved: &str) -> Option<Inner> {
        let mut parts = saved.split(';');
        if parts.next()? != "1" {
            return None;
        }
        let checked_at = parts.next()?.parse().ok()?;
        let (bits, files) = (parts.next()?, parts.next()?);
        let total = meta.num_pieces();
        let mut inner = Inner {
            checked_at,
            ..Default::default()
        };
        for f in files.split(',').filter(|f| !f.is_empty()) {
            let mut n = f.split(':');
            let file: u32 = n.next()?.parse().ok()?;
            let stamp = Stamp {
                len: n.next()?.parse().ok()?,
                mtime: n.next()?.parse().ok()?,
            };
            if n.next().is_some() || file as usize >= meta.files.len() {
                return None;
            }
            inner.seen(file).stamp = Some(stamp);
        }
        if bits == "*" {
            inner.all = total > 0;
            inner.count = total;
        } else {
            let bits = super::hex_decode_bytes(bits);
            if bits.len() != (total as usize).div_ceil(8) {
                return None;
            }
            for p in 0..total {
                if bits[p as usize / 8] & (0x80 >> (p % 8)) != 0 {
                    inner.set(p, total);
                }
            }
        }
        // Every proven piece must have its files' stamps.
        let dated = (0..meta.files.len())
            .filter(|i| meta.files[*i].length > 0)
            .filter(|i| inner.stamp_of(*i as u32).is_none())
            .all(|i| pieces_of(meta, i).all(|p| !inner.has(p)));
        if !dated {
            return None;
        }
        inner.generation = 0;
        Some(inner)
    }
}

/// The stamps of `files`, or the first error. Touches the disk.
fn look(t: &TorrentState, files: Range<usize>) -> std::io::Result<Vec<(u32, Stamp)>> {
    let save = t.save_path.read().clone();
    files
        .filter(|i| t.meta.files[*i].length > 0)
        .map(|i| {
            let path = t.meta.disk_path(&save, i);
            match Stamp::of(&path) {
                Ok(s) => Ok((i as u32, s)),
                Err(e) => Err(std::io::Error::new(e.kind(), format!("stat {path:?}: {e}"))),
            }
        })
        .collect()
}

/// A file gone parks the torrent, as the read of one of its blocks would.
/// Returns whether that is what `e` says.
fn parked_as_missing(t: &TorrentState, e: &std::io::Error) -> bool {
    let missing = e.kind() == std::io::ErrorKind::NotFound;
    if missing {
        t.mark_error(&e.to_string());
    }
    missing
}

/// Whether none of these files was written lately. A date well ahead of the
/// clock says nothing about that, and counts as an old one.
fn calm(stamps: &[(u32, Stamp)]) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i128);
    stamps
        .iter()
        .all(|(_, s)| (now - s.mtime as i128).unsigned_abs() >= CALM_FOR.as_nanos())
}

/// Before a piece that matched its hash is written: a file with a known date is compared with it
/// once, while the date still says something. What was proven of a file that
/// someone else changed goes; then the date is ours until the writes stop.
pub async fn before_write(t: &TorrentState, piece: u32) {
    if t.proofs.dated(&t.meta, piece).is_empty() {
        return;
    }
    // One at a time: a write let through here would move the date under the
    // comparison of the next one.
    let _turn = t.proofs.gate().lock_owned().await;
    let files = t.proofs.dated(&t.meta, piece);
    if files.is_empty() {
        return;
    }
    let save = t.save_path.read().clone();
    let paths: Vec<_> = files
        .iter()
        .map(|i| (*i, t.meta.disk_path(&save, *i as usize)))
        .collect();
    // One that does not answer has no date in common with the one proven.
    let gone = Stamp {
        len: 0,
        mtime: i64::MIN,
    };
    let stamps = tokio::task::spawn_blocking(move || {
        paths
            .iter()
            .map(|(i, p)| (*i, Stamp::of(p).unwrap_or(gone)))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_else(|_| files.iter().map(|i| (*i, gone)).collect());
    forget_changed(t, &stamps);
    t.proofs.writing(&files);
}

/// The stamps of the files with a byte in `pieces`; one that cannot be looked
/// at is left out. Touches the disk.
pub fn stamps_for(t: &TorrentState, pieces: Range<u32>) -> Vec<(u32, Stamp)> {
    if pieces.is_empty() {
        return Vec::new();
    }
    let files = files_of(&t.meta, pieces.start).start..files_of(&t.meta, pieces.end - 1).end;
    let save = t.save_path.read().clone();
    files
        .filter(|i| t.meta.files[*i].length > 0)
        .filter_map(|i| Some((i as u32, Stamp::of(&t.meta.disk_path(&save, i)).ok()?)))
        .collect()
}

/// Look at `files`, and forget what was proven and cached of those that
/// changed. Touches the disk.
fn look_again(t: &TorrentState, files: Range<usize>) -> std::io::Result<Vec<(u32, Stamp)>> {
    let stamps = look(t, files)?;
    forget_changed(t, &stamps);
    Ok(stamps)
}

fn forget_changed(t: &TorrentState, stamps: &[(u32, Stamp)]) {
    // A file never looked at: the handles are shared by path, and another
    // torrent may have left one on a file replaced since. Read through it,
    // the old bytes would be proven under the new date. The read cache may
    // hold some too, from before the check was switched on.
    let first: Vec<_> = {
        let save = t.save_path.read().clone();
        stamps
            .iter()
            .filter(|(i, _)| !t.proofs.has_date(*i))
            .map(|(i, _)| t.meta.disk_path(&save, *i as usize))
            .collect()
    };
    if !first.is_empty() {
        crate::disk::evict_fds(&first);
        t.forget_cached_reads();
    }
    let changed = t.proofs.looked(&t.meta, stamps, Instant::now());
    if !changed.is_empty() {
        CHANGED_FILES.fetch_add(changed.len() as u64, Ordering::Relaxed);
        let save = t.save_path.read().clone();
        let paths: Vec<_> = changed
            .iter()
            .map(|i| t.meta.disk_path(&save, *i as usize))
            .collect();
        tracing::info!(torrent = %t.meta.name, "{} file(s) changed since their pieces were checked, e.g. {}: checked again before being sent", paths.len(), paths[0].display());
        // A handle may be on the file that was replaced, and the read cache
        // on its bytes.
        crate::disk::evict_fds(&paths);
        t.forget_cached_reads();
    }
}

/// Whether a block of `piece` may be sent: at once when the piece is proven
/// and its files were looked at lately, else once that is settled.
pub async fn may_send(t: &Arc<TorrentState>, piece: u32) -> bool {
    may_send_if(t, piece, ON.load(Ordering::Relaxed)).await
}

async fn may_send_if(t: &Arc<TorrentState>, piece: u32, on: bool) -> bool {
    if !on {
        return true;
    }
    // Twice at most: a proven piece whose file turns out to have changed is
    // no longer proven, and is checked on the second turn.
    for _ in 0..2 {
        match t.proofs.need(&t.meta, piece, Instant::now()) {
            Need::Nothing => return true,
            Need::Said(v) => return v.sends(),
            Need::Look(files) => {
                // Nobody sends on the old proof while the disk is asked: it
                // may be days old, and the disk asleep.
                let _turn = t.proofs.gate().lock_owned().await;
                if !t.proofs.stale(&t.meta, files.clone(), Instant::now()) {
                    continue;
                }
                let (task, range) = (t.clone(), files.clone());
                match tokio::task::spawn_blocking(move || look_again(&task, range)).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) if parked_as_missing(t, &e) => return false,
                    _ => {
                        t.proofs.could_not_look(files, Instant::now());
                        return true;
                    }
                }
            }
            Need::Wait(cell) => {
                // In a task of its own: the peer that asked can leave, the
                // check goes on and its verdict serves the next one.
                let task = t.clone();
                let v = tokio::spawn(async move {
                    let v = *cell.get_or_init(|| check(&task, piece)).await;
                    task.proofs.end(piece, &cell, v, Instant::now());
                    v
                })
                .await;
                return v.unwrap_or(Verdict::Unknown).sends();
            }
        }
    }
    t.proofs.is_proven(piece)
}

/// Read `piece` whole and hash it.
async fn check(t: &Arc<TorrentState>, piece: u32) -> Verdict {
    let mib = t
        .meta
        .piece_size(piece)
        .div_ceil(1 << 20)
        .clamp(1, BUDGET_MIB);
    let _room = budget()
        .acquire_many_owned(mib)
        .await
        .expect("the budget is never closed");
    let (task, range) = (t.clone(), files_of(&t.meta, piece));
    // The hash table is loaded here too: it comes from the store.
    let before = tokio::task::spawn_blocking(move || {
        let stamps = match look_again(&task, range) {
            Ok(s) => s,
            Err(e) if parked_as_missing(&task, &e) => return Err(Verdict::Changing),
            Err(_) => return Err(Verdict::Unknown),
        };
        task.piece_check(piece).ok_or(Verdict::Unknown)?;
        Ok(stamps)
    })
    .await
    .unwrap_or(Err(Verdict::Unknown));
    let verdict = match before {
        Err(v) => v,
        Ok(stamps) => {
            let read = crate::disk::read_piece_on_disk(t, piece).await;
            judge(t, piece, stamps, read).await
        }
    };
    match verdict {
        Verdict::Good => GOOD.fetch_add(1, Ordering::Relaxed),
        Verdict::Bad => BAD.fetch_add(1, Ordering::Relaxed),
        Verdict::Unknown | Verdict::Changing => UNKNOWN.fetch_add(1, Ordering::Relaxed),
    };
    if t.proofs.count() == t.meta.num_pieces() || t.peers_connected.load(Ordering::Relaxed) == 0 {
        release_hashes(t);
    }
    verdict
}

/// Whether a file, at the length it had, ends before `piece` does.
fn cut_short(meta: &TorrentMeta, piece: u32, stamps: &[(u32, Stamp)]) -> bool {
    let end = piece as u64 * meta.piece_length as u64 + meta.piece_size(piece) as u64;
    stamps.iter().any(|(i, s)| {
        let f = &meta.files[*i as usize];
        s.len < end.min(f.offset + f.length).saturating_sub(f.offset)
    })
}

/// What a read of `piece` says of it, its files at `stamps` before.
async fn judge(
    t: &Arc<TorrentState>,
    piece: u32,
    stamps: Vec<(u32, Stamp)>,
    read: PieceRead,
) -> Verdict {
    match read {
        PieceRead::Checked(true) => {
            t.proofs.proved(&t.meta, piece, &stamps);
            return Verdict::Good;
        }
        PieceRead::Unreadable(_) => return Verdict::Unknown,
        // Also what a read answers when the hash table went in between and
        // would not load again: that says nothing of the file.
        PieceRead::Absent if !cut_short(&t.meta, piece, &stamps) => return Verdict::Unknown,
        // Read and wrong, or cut short: not whole either way.
        PieceRead::Checked(false) | PieceRead::Absent => {}
    }
    let (task, files) = (t.clone(), files_of(&t.meta, piece));
    let after = tokio::task::spawn_blocking(move || look(&task, files).ok())
        .await
        .ok()
        .flatten();
    if after.as_ref() == Some(&stamps) && calm(&stamps) {
        condemn(t, piece);
        Verdict::Bad
    } else {
        Verdict::Changing
    }
}

fn condemn(t: &TorrentState, piece: u32) {
    t.retract_pieces(
        &[piece],
        &format!(
            "piece {piece} on disk does not match the torrent: it was not sent, and is no longer \
             counted as held. The file was changed, or was never this torrent's. Recheck this \
             torrent to see what is good"
        ),
    );
}

/// Give the hash table back once nobody is left to ask for a piece. A
/// download and a check keep it: they are using it.
fn release_hashes(t: &TorrentState) {
    if idle(t) {
        t.release_piece_hashes();
    }
}

/// `release_hashes` when a session ends, on the async runtime: it never waits.
/// A check under way does it itself when it ends.
pub fn try_release_hashes(t: &TorrentState) {
    if idle(t) {
        t.try_release_piece_hashes();
    }
}

fn idle(t: &TorrentState) -> bool {
    let s = t.status.load(Ordering::Relaxed);
    s != TorrentStatus::Downloading as u8 && s != TorrentStatus::Checking as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disk::disk_tests::{fixture_in_pieces, multi_fixture, Fixture};
    use std::sync::atomic::AtomicUsize;

    const PIECE: usize = 32 * 1024;

    fn content(pieces: usize) -> Vec<u8> {
        (0..pieces * PIECE)
            .map(|i| (i / PIECE * 31 + i % 251) as u8)
            .collect()
    }

    /// A torrent trusted whole, as one added without a check, with `on_disk`
    /// as its file. Counts the loads of its metainfo.
    fn trusted(tag: &str, content: &[u8], on_disk: &[u8]) -> (Fixture, Arc<AtomicUsize>) {
        let f = fixture_in_pieces(tag, content, PIECE);
        std::fs::write(f.file("payload.bin"), on_disk).unwrap();
        written_ago(&f.file("payload.bin"), 3600);
        if let Some(p) = f.torrent.picker.get() {
            let all = super::super::full_bitfield(f.torrent.meta.num_pieces());
            p.lock().unwrap().import_bitfield(&all);
        }
        f.torrent
            .status
            .store(TorrentStatus::Seeding as u8, Ordering::Relaxed);
        let loads = f.count_metainfo_loads();
        (f, loads)
    }

    fn written_ago(p: &std::path::Path, secs: u64) {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(std::time::SystemTime::now() - Duration::from_secs(secs))
            .unwrap();
    }

    /// The date moves for sure, whatever the filesystem's clock tick.
    fn touch_later(p: &std::path::Path, secs: u64) {
        let f = std::fs::File::options().write(true).open(p).unwrap();
        let was = f.metadata().unwrap().modified().unwrap();
        f.set_modified(was + Duration::from_secs(secs)).unwrap();
    }

    /// As if the last look was more than a minute ago.
    fn age(t: &TorrentState) {
        if let Some(i) = t.proofs.lock().as_mut() {
            for s in &mut i.files {
                s.looked = None;
            }
        }
    }

    async fn ask(f: &Fixture, piece: u32) -> bool {
        may_send_if(&f.torrent, piece, true).await
    }

    #[tokio::test]
    async fn a_good_piece_is_checked_once_then_sent() {
        let c = content(4);
        let (f, loads) = trusted("proof-good", &c, &c);
        assert!(!f.torrent.proofs.is_proven(1));
        assert!(ask(&f, 1).await);
        assert!(f.torrent.proofs.is_proven(1));
        assert!(!f.torrent.proofs.is_proven(2), "only what was asked for");
        let n = loads.load(Ordering::SeqCst);
        assert!(ask(&f, 1).await);
        assert_eq!(loads.load(Ordering::SeqCst), n, "checked again");
    }

    #[tokio::test]
    async fn a_piece_that_does_not_match_is_not_sent_and_leaves_what_is_held() {
        let c = content(4);
        let mut bad = c.clone();
        bad[2 * PIECE + 100] ^= 1;
        let (f, _) = trusted("proof-bad", &c, &bad);
        assert!(!ask(&f, 2).await, "a false piece was sent");
        assert_eq!(
            f.torrent.status.load(Ordering::Relaxed),
            TorrentStatus::Error as u8
        );
        assert!(f.torrent.data_lost_msg().contains("piece 2 "));
        let held = f.torrent.picker.get().unwrap().lock().unwrap().num_have();
        assert_eq!(held, 3);
        assert!(ask(&f, 1).await, "the good ones are still sent");
    }

    #[tokio::test]
    async fn requests_for_one_piece_share_one_check() {
        let c = content(2);
        let (f, loads) = trusted("proof-shared", &c, &c);
        let now = Instant::now();
        let first = match f.torrent.proofs.need(&f.torrent.meta, 0, now) {
            Need::Wait(cell) => cell,
            _ => panic!("the first request starts a check"),
        };
        for _ in 0..50 {
            match f.torrent.proofs.need(&f.torrent.meta, 0, now) {
                Need::Wait(cell) => assert!(Arc::ptr_eq(&cell, &first)),
                _ => panic!("a request did not wait for the check under way"),
            }
        }
        let asked = (0..50).map(|_| ask(&f, 0));
        assert!(futures::future::join_all(asked).await.iter().all(|ok| *ok));
        assert_eq!(loads.load(Ordering::SeqCst), 1, "more than one check ran");
        assert!(f.torrent.proofs.lock().as_ref().unwrap().slots.is_empty());
    }

    #[tokio::test]
    async fn a_file_changed_after_the_check_is_checked_again() {
        let c = content(4);
        let (f, _) = trusted("proof-edited", &c, &c);
        assert!(ask(&f, 0).await && ask(&f, 3).await);
        let p = f.file("payload.bin");
        let mut edited = c.clone();
        edited[3 * PIECE + 5] ^= 1;
        std::fs::write(&p, &edited).unwrap();
        touch_later(&p, 5);
        age(&f.torrent);
        assert!(ask(&f, 0).await, "this piece did not change");
        assert!(!f.torrent.proofs.is_proven(3), "still taken for proven");
        assert!(!ask(&f, 3).await, "the edited piece was sent");
    }

    /// A copy still going on, slow enough to write nothing while the piece is
    /// read: the piece is refused, the torrent is left alone, and the piece
    /// goes out once the copy is done.
    #[tokio::test]
    async fn a_piece_of_a_file_written_lately_is_refused_not_condemned() {
        let c = content(2);
        let (f, _) = trusted("proof-copying", &c, &vec![0u8; c.len()]);
        let p = f.file("payload.bin");
        written_ago(&p, 10);
        assert!(!ask(&f, 0).await);
        assert_eq!(
            f.torrent.status.load(Ordering::Relaxed),
            TorrentStatus::Seeding as u8,
            "condemned in the middle of a copy"
        );
        std::fs::write(&p, &c).unwrap();
        f.torrent.proofs.lock().as_mut().unwrap().slots.clear();
        assert!(ask(&f, 0).await);
    }

    /// Cut short, the piece is not whole: its first blocks do not go out.
    #[tokio::test]
    async fn a_piece_cut_short_on_disk_is_not_sent() {
        let c = content(2);
        let (f, _) = trusted("proof-short", &c, &c[..PIECE + 20_000]);
        assert!(!ask(&f, 1).await);
        assert!(f.torrent.data_lost_msg().contains("piece 1 "));
        assert!(ask(&f, 0).await);
    }

    /// The store loses the metainfo after the check began: the read has
    /// nothing to compare with, and a sound file is not blamed for it.
    #[tokio::test]
    async fn a_hash_table_lost_during_the_check_condemns_nothing() {
        let c = content(2);
        let (f, _) = trusted("proof-lost-table", &c, &c);
        let stamps = look_again(&f.torrent, 0..1).unwrap();
        f.lose_metainfo();
        let read = crate::disk::read_piece_on_disk(&f.torrent, 0).await;
        assert_eq!(read, PieceRead::Absent);
        assert_eq!(judge(&f.torrent, 0, stamps, read).await, Verdict::Unknown);
        assert_eq!(
            f.torrent.status.load(Ordering::Relaxed),
            TorrentStatus::Seeding as u8
        );
        assert!(!f.torrent.proofs.is_proven(0));
    }

    /// A false piece from a peer writes nothing: the date we know stays, and
    /// an edit made after it is still seen.
    #[tokio::test]
    async fn a_false_piece_received_leaves_the_known_date() {
        let c = content(2);
        let f = fixture_in_pieces("proof-badpeer", &c, PIECE);
        assert!(f
            .disk
            .write_piece(&f.torrent, 0, c[..PIECE].to_vec())
            .await
            .unwrap());
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..2));
        assert!(!f
            .disk
            .write_piece(&f.torrent, 1, vec![9; PIECE])
            .await
            .unwrap());
        assert_eq!(f.torrent.proofs.dated(&f.torrent.meta, 0), [0]);
    }

    /// A file gone parks the torrent, as a read of it does.
    #[tokio::test]
    async fn a_missing_file_parks_the_torrent() {
        let c = content(2);
        let (f, _) = trusted("proof-gone", &c, &c);
        assert!(ask(&f, 0).await);
        std::fs::remove_file(f.file("payload.bin")).unwrap();
        age(&f.torrent);
        assert!(!ask(&f, 0).await, "proven, but gone");
        assert!(!ask(&f, 1).await, "never checked, and gone");
        assert!(f.torrent.serving_suspended.load(Ordering::Relaxed));
        assert_eq!(
            f.torrent
                .picker
                .get()
                .map_or(2, |p| p.lock().unwrap().num_have()),
            2,
            "nothing is taken back: the disk may only be away"
        );
    }

    /// While one request looks at the file, the others wait for what it finds
    /// instead of leaving on the old proof.
    #[tokio::test]
    async fn nobody_is_sent_a_piece_while_its_file_is_looked_at() {
        let c = content(2);
        let (f, _) = trusted("proof-looking", &c, &c);
        assert!(ask(&f, 0).await);
        age(&f.torrent);
        let looking = f.torrent.proofs.gate().lock_owned().await;
        let early = tokio::time::timeout(Duration::from_millis(200), ask(&f, 0)).await;
        assert!(early.is_err(), "sent before the look ended");
        drop(looking);
        assert!(ask(&f, 0).await);
    }

    /// ⭐ An edit made while the download was stopped, before our next write
    /// moves the date over it, takes the file's proofs with it. The second
    /// write compares nothing: the date is ours by then.
    #[tokio::test]
    async fn an_edit_before_our_next_write_is_not_covered_by_it() {
        let c = content(4);
        let f = fixture_in_pieces("proof-resume", &c, PIECE);
        let piece = |p: usize| c[p * PIECE..(p + 1) * PIECE].to_vec();
        for p in 0..2u32 {
            assert!(f
                .disk
                .write_piece(&f.torrent, p, piece(p as usize))
                .await
                .unwrap());
        }
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..4));
        let path = f.file("payload.bin");
        let mut now = std::fs::read(&path).unwrap();
        now[7] ^= 1;
        std::fs::write(&path, &now).unwrap();
        touch_later(&path, 5);

        for p in 2..4u32 {
            assert!(f
                .disk
                .write_piece(&f.torrent, p, piece(p as usize))
                .await
                .unwrap());
        }
        let proven: Vec<bool> = (0..4).map(|p| f.torrent.proofs.is_proven(p)).collect();
        assert_eq!(proven, [false, false, true, true]);
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..4));
        assert!(!ask(&f, 0).await, "the edited piece was sent");
    }

    /// A write waits for the comparison under way: it would move the date
    /// under it, and the file would pass for edited.
    #[tokio::test]
    async fn no_write_starts_while_a_date_is_compared() {
        let c = content(2);
        let f = fixture_in_pieces("proof-write-turn", &c, PIECE);
        let piece = |p: usize| c[p * PIECE..(p + 1) * PIECE].to_vec();
        assert!(f.disk.write_piece(&f.torrent, 0, piece(0)).await.unwrap());
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..2));
        let comparing = f.torrent.proofs.gate().lock_owned().await;
        let early = f.disk.write_piece(&f.torrent, 1, piece(1));
        let early = tokio::time::timeout(Duration::from_millis(200), early).await;
        assert!(early.is_err(), "written under the comparison");
        drop(comparing);
        assert!(f.disk.write_piece(&f.torrent, 1, piece(1)).await.unwrap());
        assert_eq!(f.torrent.proofs.count(), 2);
    }

    /// The same without an edit: resuming a download costs no check.
    #[tokio::test]
    async fn resuming_a_download_keeps_what_was_proven() {
        let c = content(4);
        let f = fixture_in_pieces("proof-resume-ok", &c, PIECE);
        let piece = |p: usize| c[p * PIECE..(p + 1) * PIECE].to_vec();
        assert!(f.disk.write_piece(&f.torrent, 0, piece(0)).await.unwrap());
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..4));
        let writes = (1..4u32).map(|p| f.disk.write_piece(&f.torrent, p, piece(p as usize)));
        for ok in futures::future::join_all(writes).await {
            assert!(ok.unwrap());
        }
        assert_eq!(f.torrent.proofs.count(), 4);
    }

    /// The other way to change a file: another one put under its name. The
    /// handle kept on the old one must not vouch for it.
    #[tokio::test]
    async fn a_file_replaced_under_its_name_is_read_afresh() {
        let c = content(2);
        let (f, _) = trusted("proof-replaced", &c, &c);
        assert!(ask(&f, 0).await);
        assert!(f.disk.read_block(&f.torrent, 0, 0, 16384).await.is_ok());
        let p = f.file("payload.bin");
        let new = p.with_extension("new");
        std::fs::write(&new, vec![0u8; c.len()]).unwrap();
        touch_later(&new, 5);
        std::fs::rename(&new, &p).unwrap();
        age(&f.torrent);
        assert!(!ask(&f, 0).await);
    }

    /// The same before the first check: a handle another torrent of the same
    /// file left behind must not have the old bytes proven.
    #[tokio::test]
    async fn a_handle_left_on_a_replaced_file_proves_nothing() {
        let c = content(2);
        let (f, _) = trusted("proof-oldhandle", &c, &c);
        assert!(f.disk.read_block(&f.torrent, 0, 0, 16384).await.is_ok());
        let p = f.file("payload.bin");
        let new = p.with_extension("new");
        std::fs::write(&new, vec![0u8; c.len()]).unwrap();
        written_ago(&new, 3600);
        std::fs::rename(&new, &p).unwrap();
        assert!(!ask(&f, 0).await, "the old file vouched for the new one");
    }

    /// The other way round: blocks sent with the check off stay in the read
    /// cache, and must not go out once the new file is the one proven.
    #[tokio::test]
    async fn blocks_cached_before_the_first_check_are_not_sent_after_it() {
        let c = content(2);
        let (f, _) = trusted("proof-oldcache", &c, &vec![0u8; c.len()]);
        assert!(f.disk.read_block(&f.torrent, 0, 0, 16384).await.is_ok());
        let p = f.file("payload.bin");
        let new = p.with_extension("new");
        std::fs::write(&new, &c).unwrap();
        std::fs::rename(&new, &p).unwrap();
        assert!(ask(&f, 0).await);
        let sent = f.disk.read_block(&f.torrent, 0, 0, 16384).await.unwrap();
        assert!(sent[..] == c[..16384], "the old bytes were sent");
    }

    /// Only the file that changed loses its proofs.
    #[tokio::test]
    async fn a_changed_file_leaves_its_neighbours_proven() {
        let (a, b) = (vec![1u8; 2 * PIECE], vec![2u8; 2 * PIECE]);
        let f = multi_fixture("proof-multi", &[("a", &a), ("b", &b)], PIECE);
        std::fs::create_dir_all(f.file("multi")).unwrap();
        std::fs::write(f.file("multi/a"), &a).unwrap();
        std::fs::write(f.file("multi/b"), &b).unwrap();
        for p in 0..4 {
            assert!(ask(&f, p).await);
        }
        touch_later(&f.file("multi/b"), 5);
        age(&f.torrent);
        look_again(&f.torrent, 0..2).unwrap();
        let proven: Vec<bool> = (0..4).map(|p| f.torrent.proofs.is_proven(p)).collect();
        assert_eq!(proven, [true, true, false, false]);
    }

    /// A piece the download wrote was hashed on its way down: sent without a
    /// read, though every write moves the file's date.
    #[tokio::test]
    async fn a_download_in_progress_is_not_checked_again() {
        let c = content(4);
        let f = fixture_in_pieces("proof-dl", &c, PIECE);
        let loads = f.count_metainfo_loads();
        for p in 0..3u32 {
            let at = p as usize * PIECE;
            let piece = c[at..at + PIECE].to_vec();
            assert!(f.disk.write_piece(&f.torrent, p, piece).await.unwrap());
            f.torrent.release_piece_hashes();
            let n = loads.load(Ordering::SeqCst);
            for q in 0..=p {
                assert!(f.torrent.proofs.is_proven(q));
                assert!(ask(&f, q).await);
            }
            assert_eq!(
                loads.load(Ordering::SeqCst),
                n,
                "a written piece was read back"
            );
        }
        assert_eq!(
            f.torrent.proofs.save(&f.torrent.meta),
            "",
            "no date to hold it to yet"
        );
        f.torrent.proofs.settle(&stamps_for(&f.torrent, 0..4));
        assert!(f.torrent.proofs.save(&f.torrent.meta).starts_with("1;"));
    }

    /// A download that pauses halfway never ends: once the writes have
    /// stopped for a minute, the next look dates the file, and from then on
    /// an edit is seen.
    #[test]
    fn a_file_we_stopped_writing_is_dated_at_the_next_look() {
        let c = content(4);
        let f = fixture_in_pieces("proof-halfway", &c, PIECE);
        let (m, p) = (&f.torrent.meta, &f.torrent.proofs);
        p.wrote(m, 0);
        let at = |mtime| [(0, Stamp { len: 1, mtime })];
        let now = Instant::now();
        assert!(p.looked(m, &at(1), now).is_empty());
        assert!(
            p.lock().as_ref().unwrap().files[0].stamp.is_none(),
            "still being written"
        );
        let later = now + LOOK_EVERY * 2;
        assert!(matches!(p.need(m, 0, later), Need::Look(_)));
        assert!(p.looked(m, &at(2), later).is_empty());
        assert!(p.is_proven(0));
        assert_eq!(p.looked(m, &at(3), later), [0]);
        assert!(!p.is_proven(0));
    }

    /// ⭐ What was proven outlives a restart, and only that: a piece nobody
    /// checked is still unproven, and a file changed while we were away is
    /// found out.
    #[tokio::test]
    async fn the_record_brings_back_what_was_proven_and_no_more() {
        let c = content(4);
        let (f, _) = trusted("proof-saved", &c, &c);
        assert!(ask(&f, 1).await);
        let meta = &f.torrent.meta;
        let saved = f.torrent.proofs.save(meta);
        let back = Proofs::default();
        back.restore(meta, &saved);
        let proven: Vec<bool> = (0..4).map(|p| back.is_proven(p)).collect();
        assert_eq!(proven, [false, true, false, false]);
        assert_eq!(back.save(meta), saved);
        assert!(
            matches!(back.need(meta, 1, Instant::now()), Need::Look(_)),
            "the file is looked at before the first piece after a start"
        );
        let mut stamps = stamps_for(&f.torrent, 0..4);
        stamps[0].1.mtime += 1;
        assert_eq!(back.looked(meta, &stamps, Instant::now()), [0]);
        assert!(!back.is_proven(1));

        for p in 0..4 {
            assert!(ask(&f, p).await);
        }
        let whole = f.torrent.proofs.save(meta);
        assert_eq!(whole.split(';').nth(2), Some("*"));
        back.restore(meta, &whole);
        assert_eq!(back.count(), 4);
    }

    #[test]
    fn a_record_that_does_not_fit_proves_nothing() {
        let c = content(4);
        let f = fixture_in_pieces("proof-junk", &c, PIECE);
        let len = c.len();
        for junk in [
            "x".to_string(),
            "2;5;*;0:1:1".into(),
            "1;5;*;".into(),
            "1;5;zz;0:1:1".into(),
            "1;5;f0f0;0:1:1".into(),
            "1;5;*;7:1:1".into(),
            "1;5;*;0:1".into(),
            format!("1;5;80;0:{len}"),
        ] {
            let p = Proofs::default();
            p.restore(&f.torrent.meta, &junk);
            assert_eq!(p.count(), 0, "{junk} was believed");
        }
    }

    /// Without its metainfo a piece cannot be judged: it goes out as it did
    /// before this check existed, unproven, and is not tried at every block.
    #[tokio::test]
    async fn a_piece_that_cannot_be_checked_is_sent_unproven() {
        let c = content(2);
        let f = fixture_in_pieces("proof-nometa", &c, PIECE);
        std::fs::write(f.file("payload.bin"), &c).unwrap();
        let loads = f.lose_metainfo();
        assert!(ask(&f, 0).await);
        assert!(!f.torrent.proofs.is_proven(0));
        let n = loads.load(Ordering::SeqCst);
        assert!(ask(&f, 0).await);
        assert_eq!(loads.load(Ordering::SeqCst), n, "tried at every block");
    }

    #[tokio::test]
    async fn switched_off_nothing_is_read() {
        let c = content(2);
        let (f, loads) = trusted("proof-off", &c, &vec![0u8; c.len()]);
        assert!(may_send_if(&f.torrent, 0, false).await);
        assert_eq!(loads.load(Ordering::SeqCst), 0);
        assert!(!f.torrent.proofs.is_proven(0));
    }

    /// The table costs 20 bytes a piece: a seed gives it back once the last
    /// peer is gone, a download keeps it.
    #[tokio::test]
    async fn the_hash_table_goes_with_the_last_peer() {
        let c = content(4);
        let (f, loads) = trusted("proof-table", &c, &c);
        f.torrent.peers_connected.store(1, Ordering::Relaxed);
        assert!(ask(&f, 0).await && ask(&f, 1).await);
        assert_eq!(
            loads.load(Ordering::SeqCst),
            1,
            "kept while a peer is there"
        );
        f.torrent.peers_connected.store(0, Ordering::Relaxed);
        try_release_hashes(&f.torrent);
        assert!(ask(&f, 2).await);
        assert_eq!(loads.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_check_of_one_file_settles_its_pieces_and_leaves_the_others() {
        let (a, b) = (vec![1u8; 2 * PIECE], vec![2u8; 2 * PIECE]);
        let f = multi_fixture("proof-scope", &[("a", &a), ("b", &b)], PIECE);
        let m = &f.torrent.meta;
        let at = |mtime| Stamp { len: 1, mtime };
        let p = Proofs::default();
        p.rechecked(m, 0..4, &[0, 1, 2], &[(0, at(1)), (1, at(1))]);
        assert_eq!(p.count(), 3);
        p.rechecked(m, 2..4, &[3], &[(1, at(2))]);
        let proven: Vec<bool> = (0..4).map(|i| p.is_proven(i)).collect();
        assert_eq!(proven, [true, true, false, true]);
        p.rechecked(m, 0..2, &[0, 1], &[]);
        assert!(p.is_proven(0), "its date is known from before");
        let q = Proofs::default();
        q.rechecked(m, 0..2, &[0, 1], &[]);
        assert_eq!(q.count(), 0, "no date to hold it to");
    }
}
