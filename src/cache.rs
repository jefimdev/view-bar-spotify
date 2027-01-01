//! Small persistent disk cache next to `settings.ini` for resolved clip URLs and TTML lyrics.
//! Keys are hashed (FNV-1a 64-bit) so no track names ever appear in filenames.
use crate::settings;
use std::{fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};

const MAX_ENTRY_BYTES: usize = 2_000_000;
const DEFAULT_QUOTA_MB: u64 = 250;
const TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static CLEAR_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LAST_PRUNE: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
static PRUNE_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn generation() -> u64 {
    let local = CLEAR_GEN.load(std::sync::atomic::Ordering::Relaxed);
    let shared = settings::text("cache_gen").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    local.max(shared)
}

fn hash_key(kind: &str, key: &str) -> String {
    let mut h = 0xcbf29ce484222325u64;
    for b in kind.bytes().chain([0]).chain(key.to_lowercase().bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

fn root() -> PathBuf {
    settings::dir().join("cache")
}

fn path(kind: &str, key: &str) -> PathBuf {
    root().join(kind).join(format!("{}.cache", hash_key(kind, key)))
}

pub fn max_bytes() -> u64 {
    let mb = settings::text("cache_max_mb")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_QUOTA_MB)
        .clamp(10, 2000);
    mb * 1024 * 1024
}

const KNOWN_KINDS: [&str; 7] = ["clip", "ttml", "unison", "yrc", "lrc", "motion", "songref"];

fn is_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

fn is_managed_cache_name(name: &str) -> bool {
    let is_hex16 = |s: &str| s.len() == 16 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if let Some(stem) = name.strip_suffix(".cache") {
        return is_hex16(stem);
    }
    if let Some(rest) = name.strip_suffix(".tmp") {
        let mut parts = rest.split('.');
        return parts.next().is_some_and(is_hex16)
            && parts.next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            && parts.next().is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            && parts.next().is_none();
    }
    false
}

fn collect_entries(dir: &Path, out: &mut Vec<(PathBuf, u64, SystemTime)>, strict_names: bool) {
    let Ok(root_meta) = fs::symlink_metadata(dir) else { return };
    if is_reparse_point(&root_meta) || !root_meta.is_dir() { return }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else { continue };
        if is_reparse_point(&meta) { continue }
        if meta.is_file() {
            if strict_names {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !is_managed_cache_name(name) { continue }
            }
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((p, meta.len(), mtime));
        }
    }
}

fn collect_managed(root: &Path, out: &mut Vec<(PathBuf, u64, SystemTime)>) {
    let Ok(root_meta) = fs::symlink_metadata(root) else { return };
    if is_reparse_point(&root_meta) || !root_meta.is_dir() { return }
    for kind in KNOWN_KINDS {
        collect_entries(&root.join(kind), out, true);
    }
}

pub fn stats() -> (u64, usize) {
    let mut files = vec![];
    collect_managed(&root(), &mut files);
    // Include cached GitHub avatars (by fixed filename) so displayed size matches what Clear cache removes.
    collect_entries(&root().join("avatars"), &mut files, false);
    let total = files.iter().map(|f| f.1).sum();
    (total, files.len())
}

pub fn size_label() -> String {
    let (bytes, _) = stats();
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn prune_collected(mut files: Vec<(PathBuf, u64, SystemTime)>, max_bytes: u64) -> u64 {
    let now = SystemTime::now();
    let mut kept = Vec::with_capacity(files.len());
    let mut total = 0u64;
    for (p, len, mtime) in files.drain(..) {
        let expired = match now.duration_since(mtime) {
            Ok(age) => age > TTL,
            // Treat far-future timestamps (clock skew > 10 min) as invalid/expired instead of immortal.
            Err(e) => e.duration() > Duration::from_secs(600),
        };
        if expired {
            let _ = fs::remove_file(&p);
        } else {
            total = total.saturating_add(len);
            kept.push((p, len, mtime));
        }
    }
    if total > max_bytes {
        kept.sort_by_key(|f| f.2);
        for (p, len, _) in kept {
            if total <= max_bytes { break }
            if fs::remove_file(&p).is_ok() {
                total = total.saturating_sub(len);
            }
        }
    }
    total
}

#[cfg(test)]
fn prune_dir(dir: &Path, max_bytes: u64) -> u64 {
    let mut files = vec![];
    collect_entries(dir, &mut files, true);
    prune_collected(files, max_bytes)
}

pub fn prune() {
    PRUNE_DIRTY.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut files = vec![];
    collect_managed(&root(), &mut files);
    let _ = prune_collected(files, max_bytes());
}

pub fn flush_prune() {
    if !PRUNE_DIRTY.load(std::sync::atomic::Ordering::Relaxed) { return }
    let due = LAST_PRUNE.lock().ok().is_some_and(|mut last| {
        if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
            *last = Some(std::time::Instant::now());
            true
        } else {
            false
        }
    });
    if due { prune(); }
}

pub fn get(kind: &str, key: &str) -> Option<String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let p = path(kind, key);
    let mut f = fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&p).ok()?;
    let meta = f.metadata().ok()?;
    if is_reparse_point(&meta) || !meta.is_file() || meta.len() > MAX_ENTRY_BYTES as u64 { return None }
    let age_ok = match SystemTime::now().duration_since(meta.modified().ok()?) {
        Ok(age) => age <= TTL,
        Err(e) => e.duration() <= Duration::from_secs(600),
    };
    if !age_ok {
        drop(f);
        let _ = fs::remove_file(&p);
        return None;
    }
    let mut data = String::new();
    f.read_to_string(&mut data).ok()?;
    (!data.is_empty() && data.len() <= MAX_ENTRY_BYTES).then_some(data)
}

pub fn set_if_gen(kind: &str, key: &str, value: &str, expected_gen: u64) {
    if generation() != expected_gen { return }
    set(kind, key, value);
}

pub fn set(kind: &str, key: &str, value: &str) {
    if value.is_empty() || value.len() > MAX_ENTRY_BYTES { return }
    let p = path(kind, key);
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let id = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = p.with_extension(format!("{}.{id}.tmp", std::process::id()));
    if fs::write(&tmp, value).is_ok() {
        if fs::rename(&tmp, &p).is_err() {
            let _ = fs::remove_file(&tmp);
        }
        let should_prune = LAST_PRUNE.lock().ok().is_some_and(|mut last| {
            if last.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
                *last = Some(std::time::Instant::now());
                true
            } else {
                PRUNE_DIRTY.store(true, std::sync::atomic::Ordering::Relaxed);
                false
            }
        });
        if should_prune { prune(); }
    }
}

pub fn clear() {
    let next = settings::bump_counter("cache_gen");
    let prev = CLEAR_GEN.load(std::sync::atomic::Ordering::Relaxed);
    CLEAR_GEN.store(next.max(prev.wrapping_add(1)), std::sync::atomic::Ordering::Relaxed);
    let dir = root();
    if dir.is_dir() {
        let _ = fs::remove_dir_all(dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_key_is_case_insensitive_and_safe() {
        assert_eq!(hash_key("ttml", "Artist\tTitle"), hash_key("ttml", "artist\ttitle"));
        assert_ne!(hash_key("ttml", "a"), hash_key("clip", "a"));
        assert_eq!(hash_key("ttml", "../evil/path").len(), 16);
    }

    #[test]
    fn managed_cache_name_ignores_user_files() {
        assert!(is_managed_cache_name("0123456789abcdef.cache"));
        assert!(is_managed_cache_name("0123456789abcdef.1234.5.tmp"));
        assert!(!is_managed_cache_name("personal.tmp"));
        assert!(!is_managed_cache_name("a.cache"));
        assert!(!is_managed_cache_name("notes.xml"));
    }

    #[test]
    fn prune_enforces_quota() {
        let dir = std::env::temp_dir().join(format!("vbs-cache-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = dir.join("000000000000000a.cache");
        let b = dir.join("000000000000000b.cache");
        let keep = dir.join("personal.tmp");
        fs::write(&a, vec![b'a'; 60]).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&b, vec![b'b'; 60]).unwrap();
        fs::write(&keep, vec![b'x'; 20]).unwrap();
        let left = prune_dir(&dir, 80);
        assert!(left <= 80);
        assert!(!a.exists());
        assert!(b.exists());
        assert!(keep.exists(), "unmanaged file must never be pruned");
        let _ = fs::remove_dir_all(&dir);
    }
}
