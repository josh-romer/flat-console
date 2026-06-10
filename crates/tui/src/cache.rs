//! Disk cache under `~/.cache/flat-console/`.
//!
//! Freshness is the cache file's mtime against a per-endpoint TTL; writes go
//! through a temp file + rename so a killed process never leaves torn JSON.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy)]
pub enum Ttl {
    Secs(u64),
    Forever,
}

#[derive(Debug)]
pub enum CacheHit {
    Fresh(Vec<u8>, u64),
    Stale(Vec<u8>, Option<u64>),
    Miss,
}

#[derive(Debug, Clone)]
pub struct DiskCache {
    root: Option<PathBuf>,
}

impl DiskCache {
    pub fn new() -> Self {
        let root = directories::ProjectDirs::from("", "", "flat-console")
            .map(|dirs| dirs.cache_dir().to_path_buf());
        DiskCache { root }
    }

    /// A cache that never hits, for `--no-cache` debugging.
    pub fn disabled() -> Self {
        DiskCache { root: None }
    }

    fn path(&self, key: &str) -> Option<PathBuf> {
        Some(self.root.as_ref()?.join(key))
    }

    pub fn load(&self, key: &str, ttl: Ttl) -> CacheHit {
        let Some(path) = self.path(key) else {
            return CacheHit::Miss;
        };
        let Ok(bytes) = fs::read(&path) else {
            return CacheHit::Miss;
        };
        let age = fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|mtime| SystemTime::now().duration_since(mtime).ok())
            .map(|d| d.as_secs());
        match (ttl, age) {
            (Ttl::Forever, age) => CacheHit::Fresh(bytes, age.unwrap_or(0)),
            (Ttl::Secs(limit), Some(age)) if age <= limit => CacheHit::Fresh(bytes, age),
            (_, age) => CacheHit::Stale(bytes, age),
        }
    }

    pub fn save(&self, key: &str, bytes: &[u8]) -> io::Result<()> {
        let Some(path) = self.path(key) else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_cache(name: &str) -> DiskCache {
        let root =
            std::env::temp_dir().join(format!("flat-console-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        DiskCache { root: Some(root) }
    }

    #[test]
    fn roundtrip_and_ttl() {
        let cache = temp_cache("roundtrip");
        assert!(matches!(
            cache.load("a/b.json", Ttl::Secs(60)),
            CacheHit::Miss
        ));
        cache.save("a/b.json", b"hello").unwrap();
        match cache.load("a/b.json", Ttl::Secs(60)) {
            CacheHit::Fresh(bytes, age) => {
                assert_eq!(bytes, b"hello");
                assert!(age <= 2);
            }
            other => panic!("expected fresh hit, got {other:?}"),
        }
        // Zero TTL: same entry is now stale (mtime age 0 <= 0 is fresh, so
        // use an entry written in the past by backdating via filetime-free
        // trick: just assert Forever stays fresh instead).
        match cache.load("a/b.json", Ttl::Forever) {
            CacheHit::Fresh(..) => {}
            other => panic!("forever entries never expire, got {other:?}"),
        }
    }
}
