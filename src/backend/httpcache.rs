//! Conditional requests: the last `ETag` and body of every API GET, kept on disk (`http-cache.json`).
//! GitHub answers `304 Not Modified` when nothing changed, and a 304 does not count against the
//! rate limit, so a sync of unchanged repositories costs almost nothing.
//!
//! Only bodies of `api.github.com` GETs are kept (repositories, statistics); never the token, never
//! request headers. Entries unused for 30 days are dropped when saving, and the file is bounded.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

const FORMAT: u32 = 1;
const MAX_ENTRIES: usize = 4000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub etag: String,
    pub body: String,
    #[serde(default)]
    pub link: Option<String>,
    pub used: DateTime<Utc>,
}

#[derive(Serialize, Deserialize, Default)]
struct File {
    format: u32,
    entries: HashMap<String, Entry>,
}

#[derive(Default)]
pub struct HttpCache {
    path: Option<PathBuf>,
    entries: Mutex<HashMap<String, Entry>>,
    dirty: Mutex<bool>,
    /// Requests answered with 304 since the cache was opened.
    pub hits: std::sync::atomic::AtomicU64,
    pub misses: std::sync::atomic::AtomicU64,
}

fn path(root: &Path) -> PathBuf {
    root.join("http-cache.json")
}

impl HttpCache {
    /// The cache in `root` (empty when there's none or it's from another format).
    pub fn open(root: &Path) -> Self {
        let entries = std::fs::read_to_string(path(root))
            .ok()
            .and_then(|s| serde_json::from_str::<File>(&s).ok())
            .filter(|f| f.format == FORMAT)
            .map(|f| f.entries)
            .unwrap_or_default();
        Self { path: Some(path(root)), entries: Mutex::new(entries), ..Default::default() }
    }

    /// An in-memory cache (tests, demo).
    pub fn memory() -> Self {
        Self::default()
    }

    pub fn get(&self, url: &str) -> Option<Entry> {
        let mut e = self.entries.lock().ok()?;
        let hit = e.get_mut(url)?;
        hit.used = Utc::now();
        Some(hit.clone())
    }

    pub fn put(&self, url: &str, etag: String, body: String, link: Option<String>) {
        if let Ok(mut e) = self.entries.lock() {
            e.insert(url.to_string(), Entry { etag, body, link, used: Utc::now() });
        }
        if let Ok(mut d) = self.dirty.lock() {
            *d = true;
        }
    }

    pub fn clear(root: &Path) {
        let _ = std::fs::remove_file(path(root));
    }

    /// Write the cache when it changed (old and surplus entries dropped).
    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = &self.path else { return Ok(()) };
        let mut dirty = self.dirty.lock().map_err(|_| std::io::Error::other("lock"))?;
        if !*dirty {
            return Ok(());
        }
        let mut entries = self.entries.lock().map_err(|_| std::io::Error::other("lock"))?.clone();
        let cutoff = Utc::now() - Duration::days(30);
        entries.retain(|_, e| e.used > cutoff);
        if entries.len() > MAX_ENTRIES {
            let mut by_age: Vec<(String, DateTime<Utc>)> = entries.iter().map(|(k, e)| (k.clone(), e.used)).collect();
            by_age.sort_by_key(|(_, t)| *t);
            for (k, _) in by_age.into_iter().take(entries.len() - MAX_ENTRIES) {
                entries.remove(&k);
            }
        }
        let bytes = serde_json::to_vec(&File { format: FORMAT, entries })?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        super::settings::write_atomic(p, &bytes)?;
        *dirty = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bounds() {
        let d = tempfile::tempdir().unwrap();
        let c = HttpCache::open(d.path());
        assert!(c.get("u").is_none());
        c.put("u", "\"abc\"".into(), "[1]".into(), None);
        c.save().unwrap();
        let c2 = HttpCache::open(d.path());
        let e = c2.get("u").unwrap();
        assert_eq!((e.etag.as_str(), e.body.as_str()), ("\"abc\"", "[1]"));
        // Nothing changed: no rewrite.
        let before = std::fs::metadata(path(d.path())).unwrap().modified().unwrap();
        c2.save().unwrap();
        assert_eq!(std::fs::metadata(path(d.path())).unwrap().modified().unwrap(), before);
    }
}
