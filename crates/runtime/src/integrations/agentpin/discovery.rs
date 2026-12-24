//! Discovery Document Cache for AgentPin
//!
//! Caches discovery documents at `~/.symbiont/agentpin_discovery/` with a
//! configurable TTL to avoid fetching on every verification.

use agentpin::types::discovery::DiscoveryDocument;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::types::AgentPinError;

/// File-backed discovery document cache
#[derive(Debug, Clone)]
pub struct DiscoveryCache {
    /// Directory where cached documents are stored
    cache_dir: PathBuf,
    /// Time-to-live for cached entries
    ttl: Duration,
}

/// A cached discovery document with timestamp
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct CachedEntry {
    /// The cached discovery document
    document: DiscoveryDocument,
    /// Unix timestamp when the entry was cached
    cached_at: u64,
}

impl DiscoveryCache {
    /// Create a new discovery cache at the given directory path
    pub fn new(cache_dir: &Path, ttl_secs: u64) -> Result<Self, AgentPinError> {
        // Cached documents carry the keys used to verify agents, so other
        // local users must not be able to read or replace them.
        // Windows has no mode bits; the directory inherits the profile's ACL.
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        builder.mode(0o700);
        builder
            .create(cache_dir)
            .and_then(|()| {
                #[cfg(unix)]
                fs::set_permissions(cache_dir, fs::Permissions::from_mode(0o700))?;
                Ok(())
            })
            .map_err(|e| AgentPinError::IoError {
                reason: format!("Failed to create discovery cache directory: {}", e),
            })?;

        Ok(Self {
            cache_dir: cache_dir.to_path_buf(),
            ttl: Duration::from_secs(ttl_secs),
        })
    }

    /// Get a cached discovery document for the given domain, if it exists and hasn't expired.
    /// Opens the file directly (no exists() check) to avoid TOCTOU races.
    pub fn get(&self, domain: &str) -> Option<DiscoveryDocument> {
        let path = self.cache_file_path(domain);

        // Open directly — handles ENOENT without a separate exists() check
        let file = match File::open(&path) {
            Ok(f) => f,
            Err(e) => {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("Failed to open AgentPin cache file: {}", e);
                }
                return None;
            }
        };
        let reader = BufReader::new(file);
        let entry: CachedEntry = match serde_json::from_reader(reader) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("Failed to parse AgentPin cache entry: {}", e);
                return None;
            }
        };

        // Check TTL
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        // A timestamp in the future would never expire; an entry stored under
        // another entity's name is not this domain's document. Treat both as
        // stale, the same as an expired entry.
        if entry.cached_at > now
            || !entry.document.entity.eq_ignore_ascii_case(domain)
            || now.saturating_sub(entry.cached_at) > self.ttl.as_secs()
        {
            // Stale — remove and ignore ENOENT (another thread may have removed it)
            if let Err(e) = fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("Failed to remove stale AgentPin cache: {}", e);
                }
            }
            return None;
        }

        Some(entry.document)
    }

    /// Store a discovery document in the cache
    pub fn put(&self, domain: &str, document: &DiscoveryDocument) -> Result<(), AgentPinError> {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let entry = CachedEntry {
            document: document.clone(),
            cached_at: now,
        };

        let path = self.cache_file_path(domain);

        let mut options = OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        options.mode(0o600);
        let mut file = options.open(&path).map_err(|e| AgentPinError::IoError {
            reason: format!("Failed to open cache file for writing: {}", e),
        })?;
        // `mode` only applies to a newly created file.
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| AgentPinError::IoError {
                reason: format!("Failed to restrict cache file permissions: {}", e),
            })?;

        serde_json::to_writer_pretty(&mut file, &entry).map_err(|e| AgentPinError::IoError {
            reason: format!("Failed to write cache entry: {}", e),
        })?;

        file.flush().map_err(|e| AgentPinError::IoError {
            reason: format!("Failed to flush cache file: {}", e),
        })?;

        Ok(())
    }

    /// Remove a cached entry for a domain.
    /// Removes directly without exists() check to avoid TOCTOU.
    pub fn invalidate(&self, domain: &str) -> Result<(), AgentPinError> {
        let path = self.cache_file_path(domain);
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AgentPinError::IoError {
                reason: format!("Failed to remove cache entry: {}", e),
            }),
        }
    }

    /// Clear all cached entries
    pub fn clear(&self) -> Result<(), AgentPinError> {
        if self.cache_dir.exists() {
            for entry in (fs::read_dir(&self.cache_dir).map_err(|e| AgentPinError::IoError {
                reason: format!("Failed to read cache directory: {}", e),
            })?)
            .flatten()
            {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) == Some("json") {
                    let _ = fs::remove_file(&path);
                }
            }
        }
        Ok(())
    }

    /// Compute the cache file path for a domain.
    /// The name is the SHA-256 of the domain: a safe filename that two
    /// different domains can never share.
    fn cache_file_path(&self, domain: &str) -> PathBuf {
        use sha2::{Digest, Sha256};
        let name = hex::encode(Sha256::digest(domain.as_bytes()));
        self.cache_dir.join(format!("{}.json", name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_test_discovery() -> DiscoveryDocument {
        make_discovery_for("test.example.com")
    }

    fn make_discovery_for(entity: &str) -> DiscoveryDocument {
        agentpin::discovery::build_discovery_document(
            entity,
            agentpin::types::discovery::EntityType::Maker,
            vec![],
            vec![],
            3,
            "2026-02-06T00:00:00Z",
        )
    }

    #[test]
    fn test_cache_miss() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        assert!(cache.get("nonexistent.com").is_none());
    }

    #[test]
    fn test_cache_hit() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        let doc = make_test_discovery();

        cache.put("test.example.com", &doc).unwrap();
        let cached = cache.get("test.example.com");
        assert!(cached.is_some());
        assert_eq!(cached.unwrap().entity, "test.example.com");
    }

    #[test]
    fn test_cache_expiry() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        let doc = make_test_discovery();

        // Manually write an entry with an old timestamp
        let path = cache.cache_file_path("test.example.com");
        let entry = super::CachedEntry {
            document: doc,
            cached_at: 0, // Unix epoch = long expired
        };
        let mut file = std::fs::File::create(&path).unwrap();
        serde_json::to_writer(&mut file, &entry).unwrap();

        assert!(cache.get("test.example.com").is_none());
    }

    #[test]
    fn test_cache_invalidate() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        let doc = make_test_discovery();

        cache.put("test.example.com", &doc).unwrap();
        assert!(cache.get("test.example.com").is_some());

        cache.invalidate("test.example.com").unwrap();
        assert!(cache.get("test.example.com").is_none());
    }

    #[test]
    fn test_cache_clear() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        let doc = make_test_discovery();

        cache.put("a.example.com", &doc).unwrap();
        cache.put("b.example.com", &doc).unwrap();

        cache.clear().unwrap();

        assert!(cache.get("a.example.com").is_none());
        assert!(cache.get("b.example.com").is_none());
    }

    #[test]
    fn test_domain_sanitization() {
        let temp_dir = TempDir::new().unwrap();
        let cache = DiscoveryCache::new(temp_dir.path(), 3600).unwrap();
        let doc = make_discovery_for("weird/domain:8080");

        // Domain with odd chars should not break filesystem
        cache.put("weird/domain:8080", &doc).unwrap();
        assert!(cache.get("weird/domain:8080").is_some());
    }

    #[test]
    fn test_cache_rejects_forged_entries_and_stays_private() {
        let temp_dir = TempDir::new().unwrap();
        let dir = temp_dir.path().join("cache");
        let cache = DiscoveryCache::new(&dir, 3600).unwrap();
        assert_eq!(
            fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );

        // Names that the old sanitizer collapsed to one file stay distinct.
        assert_ne!(
            cache.cache_file_path("a_b.example.com"),
            cache.cache_file_path("a/b.example.com")
        );

        cache
            .put("test.example.com", &make_test_discovery())
            .unwrap();
        let path = cache.cache_file_path("test.example.com");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A document for another entity is not served for this domain.
        cache
            .put("other.example.com", &make_test_discovery())
            .unwrap();
        assert!(cache.get("other.example.com").is_none());

        // A timestamp in the future never expires, so it is refused.
        let entry = CachedEntry {
            document: make_test_discovery(),
            cached_at: u64::MAX,
        };
        serde_json::to_writer(File::create(&path).unwrap(), &entry).unwrap();
        assert!(cache.get("test.example.com").is_none());
    }
}
