//! Local Key Store for Trust-On-First-Use (TOFU) mechanism
//!
//! Provides secure storage and management of public keys for tool providers
//! to prevent man-in-the-middle and key substitution attacks.

use serde_json;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;
use std::sync::{Arc, RwLock};

use super::types::{KeyStoreConfig, KeyStoreError, PinnedKey};

/// Thread-safe local key store implementing TOFU mechanism
#[derive(Debug)]
pub struct LocalKeyStore {
    /// Configuration for the key store
    config: KeyStoreConfig,
    /// In-memory cache of pinned keys
    keys: Arc<RwLock<HashMap<String, PinnedKey>>>,
}

impl LocalKeyStore {
    /// Create a new key store with default configuration
    pub fn new() -> Result<Self, KeyStoreError> {
        Self::with_config(KeyStoreConfig::default())
    }

    /// Create a new key store with custom configuration
    pub fn with_config(config: KeyStoreConfig) -> Result<Self, KeyStoreError> {
        let store = Self {
            config,
            keys: Arc::new(RwLock::new(HashMap::new())),
        };

        // Load existing keys from file
        store.load_from_file()?;

        Ok(store)
    }

    /// Pin a new key for the given identifier (TOFU logic)
    /// Returns an error if a different key is already pinned for this identifier
    pub fn pin_key(&self, key: PinnedKey) -> Result<(), KeyStoreError> {
        let mut keys = self.keys.write().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire write lock: {}", e),
        })?;

        // Check if key already exists for this identifier
        if let Some(existing_key) = keys.get(&key.identifier) {
            // TOFU: If key already exists, it must match exactly
            if existing_key.public_key != key.public_key
                || existing_key.fingerprint != key.fingerprint
            {
                return Err(KeyStoreError::KeyMismatch {
                    identifier: key.identifier.clone(),
                });
            }
            // Key already exists and matches - this is fine
            return Ok(());
        }

        // Closed-world (provisioned-only) mode: an un-provisioned identifier is
        // NOT trusted on first use — closes A-10 first-use poisoning. The one
        // prod caller (MCP first-contact pin) enforces this automatically when
        // the operator sets `closed_world` after provisioning the trust bundle.
        if self.config.closed_world {
            return Err(KeyStoreError::KeyNotFound {
                identifier: key.identifier,
            });
        }

        // Pin the new key
        keys.insert(key.identifier.clone(), key);
        drop(keys); // Release lock before file I/O

        // Persist to file
        self.save_to_file()
    }

    /// Strict (closed-world) pin: re-affirm an ALREADY-provisioned key, never
    /// trust-on-first-use. Closes A-10 first-use poisoning — an attacker who
    /// reaches an un-provisioned identifier first is rejected (`KeyNotFound`)
    /// instead of silently pinned. Provision genuine keys out-of-band via
    /// `pin_key` at setup, then verify with this in operation; a mismatched key
    /// for a provisioned identifier still trips `KeyMismatch` (swap-after-pin).
    pub fn pin_key_strict(&self, key: PinnedKey) -> Result<(), KeyStoreError> {
        if !self.has_key(&key.identifier)? {
            return Err(KeyStoreError::KeyNotFound {
                identifier: key.identifier,
            });
        }
        self.pin_key(key)
    }

    /// Retrieve a pinned key by identifier
    pub fn get_key(&self, identifier: &str) -> Result<PinnedKey, KeyStoreError> {
        let keys = self.keys.read().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire read lock: {}", e),
        })?;

        keys.get(identifier)
            .cloned()
            .ok_or_else(|| KeyStoreError::KeyNotFound {
                identifier: identifier.to_string(),
            })
    }

    /// Check if a key is pinned for the given identifier
    pub fn has_key(&self, identifier: &str) -> Result<bool, KeyStoreError> {
        let keys = self.keys.read().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire read lock: {}", e),
        })?;

        Ok(keys.contains_key(identifier))
    }

    /// Remove a pinned key by identifier
    pub fn remove_key(&self, identifier: &str) -> Result<Option<PinnedKey>, KeyStoreError> {
        let mut keys = self.keys.write().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire write lock: {}", e),
        })?;

        let removed_key = keys.remove(identifier);
        drop(keys); // Release lock before file I/O

        if removed_key.is_some() {
            self.save_to_file()?;
        }

        Ok(removed_key)
    }

    /// List all pinned key identifiers
    pub fn list_identifiers(&self) -> Result<Vec<String>, KeyStoreError> {
        let keys = self.keys.read().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire read lock: {}", e),
        })?;

        Ok(keys.keys().cloned().collect())
    }

    /// Get all pinned keys
    pub fn list_keys(&self) -> Result<Vec<PinnedKey>, KeyStoreError> {
        let keys = self.keys.read().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire read lock: {}", e),
        })?;

        Ok(keys.values().cloned().collect())
    }

    /// Clear all pinned keys
    pub fn clear(&self) -> Result<(), KeyStoreError> {
        let mut keys = self.keys.write().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire write lock: {}", e),
        })?;

        keys.clear();
        drop(keys); // Release lock before file I/O

        self.save_to_file()
    }

    /// Verify that a key matches the pinned key for an identifier
    pub fn verify_key(
        &self,
        identifier: &str,
        public_key: &str,
        fingerprint: &str,
    ) -> Result<bool, KeyStoreError> {
        let pinned_key = self.get_key(identifier)?;
        Ok(pinned_key.public_key == public_key && pinned_key.fingerprint == fingerprint)
    }

    /// Load keys from the store file
    fn load_from_file(&self) -> Result<(), KeyStoreError> {
        if !self.config.store_path.exists() {
            if self.config.create_if_missing {
                // Create parent directories if they don't exist
                if let Some(parent) = self.config.store_path.parent() {
                    fs::create_dir_all(parent).map_err(|e| KeyStoreError::IoError {
                        reason: format!("Failed to create parent directories: {}", e),
                    })?;
                }
                // Create empty store file
                self.save_to_file()?;
                return Ok(());
            } else {
                return Err(KeyStoreError::StoreFileNotFound {
                    path: self.config.store_path.display().to_string(),
                });
            }
        }

        let file = File::open(&self.config.store_path).map_err(|e| KeyStoreError::ReadFailed {
            reason: format!("Failed to open store file: {}", e),
        })?;

        let reader = BufReader::new(file);
        let loaded_keys: HashMap<String, PinnedKey> =
            serde_json::from_reader(reader).map_err(|e| KeyStoreError::SerializationFailed {
                reason: format!("Failed to deserialize keys: {}", e),
            })?;

        let mut keys = self.keys.write().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire write lock: {}", e),
        })?;

        *keys = loaded_keys;

        Ok(())
    }

    /// Save keys to the store file
    fn save_to_file(&self) -> Result<(), KeyStoreError> {
        let keys = self.keys.read().map_err(|e| KeyStoreError::IoError {
            reason: format!("Failed to acquire read lock: {}", e),
        })?;

        // Create parent directories if they don't exist
        if let Some(parent) = self.config.store_path.parent() {
            fs::create_dir_all(parent).map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to create parent directories: {}", e),
            })?;
        }

        let directory = match self.config.store_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };

        // Serialize writers across processes on a sibling lock file. The
        // store itself is replaced by rename, so it cannot carry the lock.
        let mut lock_name = self
            .config
            .store_path
            .file_name()
            .map(|name| name.to_os_string())
            .unwrap_or_default();
        lock_name.push(".lock");
        let lock_file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(lock_name))
            .map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to open store lock file: {}", e),
            })?;
        let mut lock = fd_lock::RwLock::new(lock_file);
        let _guard = lock.write().map_err(|e| KeyStoreError::WriteFailed {
            reason: format!("Failed to lock store for writing: {}", e),
        })?;

        // Write a complete copy beside the store, then rename it into place.
        // A crash or a full disk leaves the previous pins intact instead of
        // a truncated file that would read as "nothing is pinned".
        let mut temp =
            tempfile::NamedTempFile::new_in(directory).map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to create temporary store file: {}", e),
            })?;

        // Set file permissions on Unix systems
        #[cfg(unix)]
        if let Some(permissions) = self.config.file_permissions {
            use std::os::unix::fs::PermissionsExt;
            temp.as_file()
                .set_permissions(fs::Permissions::from_mode(permissions))
                .map_err(|e| KeyStoreError::PermissionDenied {
                    reason: format!("Failed to set file permissions: {}", e),
                })?;
        }

        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            serde_json::to_writer_pretty(&mut writer, &*keys).map_err(|e| {
                KeyStoreError::SerializationFailed {
                    reason: format!("Failed to serialize keys: {}", e),
                }
            })?;
            writer.flush().map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to flush writer: {}", e),
            })?;
        }
        temp.as_file()
            .sync_all()
            .map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to sync store file: {}", e),
            })?;
        temp.persist(&self.config.store_path)
            .map_err(|e| KeyStoreError::WriteFailed {
                reason: format!("Failed to replace store file: {}", e),
            })?;

        Ok(())
    }

    /// Get the path to the store file
    pub fn store_path(&self) -> &Path {
        &self.config.store_path
    }
}

impl Default for LocalKeyStore {
    fn default() -> Self {
        Self::new().expect("Failed to create default key store")
    }
}

// Implement Clone for LocalKeyStore to allow sharing between threads
impl Clone for LocalKeyStore {
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            keys: Arc::clone(&self.keys),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tempfile::TempDir;

    fn create_test_key_store() -> (LocalKeyStore, TempDir) {
        let temp_dir = TempDir::new().unwrap();
        let store_path = temp_dir.path().join("test_keys.json");

        let config = KeyStoreConfig {
            store_path,
            create_if_missing: true,
            file_permissions: Some(0o600),
            closed_world: false,
        };

        let store = LocalKeyStore::with_config(config).unwrap();
        (store, temp_dir)
    }

    fn create_test_key(identifier: &str) -> PinnedKey {
        PinnedKey::new(
            identifier.to_string(),
            format!("public_key_for_{}", identifier),
            "Ed25519".to_string(),
            format!("fingerprint_for_{}", identifier),
        )
    }

    #[test]
    fn test_pin_and_get_key() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");

        // Pin the key
        store.pin_key(key.clone()).unwrap();

        // Retrieve the key
        let retrieved_key = store.get_key("example.com").unwrap();
        assert_eq!(retrieved_key.identifier, key.identifier);
        assert_eq!(retrieved_key.public_key, key.public_key);
        assert_eq!(retrieved_key.fingerprint, key.fingerprint);
    }

    #[test]
    fn test_tofu_key_mismatch() {
        let (store, _temp_dir) = create_test_key_store();
        let key1 = create_test_key("example.com");
        let mut key2 = create_test_key("example.com");
        key2.public_key = "different_public_key".to_string();

        // Pin the first key
        store.pin_key(key1).unwrap();

        // Try to pin a different key for the same identifier
        let result = store.pin_key(key2);
        assert!(matches!(result, Err(KeyStoreError::KeyMismatch { .. })));
    }

    #[test]
    fn test_tofu_same_key_twice() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");

        // Pin the key twice - should succeed
        store.pin_key(key.clone()).unwrap();
        store.pin_key(key).unwrap();
    }

    #[test]
    fn test_has_key() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");

        assert!(!store.has_key("example.com").unwrap());
        store.pin_key(key).unwrap();
        assert!(store.has_key("example.com").unwrap());
    }

    fn key_store_config(store_path: std::path::PathBuf, closed_world: bool) -> KeyStoreConfig {
        KeyStoreConfig {
            store_path,
            create_if_missing: true,
            file_permissions: Some(0o600),
            closed_world,
        }
    }

    #[test]
    fn test_closed_world_rejects_first_use() {
        // A-10: in closed-world mode an un-provisioned identifier is not trusted
        // on first use — pin_key rejects it instead of silently TOFU-pinning.
        let temp_dir = TempDir::new().unwrap();
        let config = key_store_config(temp_dir.path().join("keys.json"), true);
        let store = LocalKeyStore::with_config(config).unwrap();

        let result = store.pin_key(create_test_key("attacker.example"));
        assert!(matches!(result, Err(KeyStoreError::KeyNotFound { .. })));
        assert!(!store.has_key("attacker.example").unwrap());
    }

    #[test]
    fn test_closed_world_reaffirms_provisioned_key() {
        // A genuine key provisioned out-of-band is loaded by a closed-world
        // store, which then re-affirms the same key (matching-key early return).
        let temp_dir = TempDir::new().unwrap();
        let store_path = temp_dir.path().join("keys.json");
        let key = create_test_key("example.com");

        // Provision in open mode.
        let store =
            LocalKeyStore::with_config(key_store_config(store_path.clone(), false)).unwrap();
        store.pin_key(key.clone()).unwrap();

        // Reload in closed-world mode; re-affirming the provisioned key succeeds.
        let closed = LocalKeyStore::with_config(key_store_config(store_path, true)).unwrap();
        closed.pin_key(key).unwrap();
    }

    #[test]
    fn test_pin_key_strict_rejects_unprovisioned() {
        // pin_key_strict never trusts on first use, independent of closed_world.
        let (store, _temp_dir) = create_test_key_store();
        let result = store.pin_key_strict(create_test_key("example.com"));
        assert!(matches!(result, Err(KeyStoreError::KeyNotFound { .. })));
        assert!(!store.has_key("example.com").unwrap());
    }

    #[test]
    fn test_pin_key_strict_reaffirms_and_detects_swap() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");
        store.pin_key(key.clone()).unwrap(); // provision out-of-band

        // Re-affirming the same provisioned key succeeds.
        store.pin_key_strict(key).unwrap();

        // A swapped key for the provisioned identifier is rejected (swap-after-pin).
        let mut swapped = create_test_key("example.com");
        swapped.public_key = "swapped_public_key".to_string();
        let result = store.pin_key_strict(swapped);
        assert!(matches!(result, Err(KeyStoreError::KeyMismatch { .. })));
    }

    #[test]
    fn test_remove_key() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");

        store.pin_key(key.clone()).unwrap();
        assert!(store.has_key("example.com").unwrap());

        let removed_key = store.remove_key("example.com").unwrap();
        assert!(removed_key.is_some());
        assert_eq!(removed_key.unwrap().identifier, key.identifier);
        assert!(!store.has_key("example.com").unwrap());
    }

    #[test]
    fn test_list_keys() {
        let (store, _temp_dir) = create_test_key_store();
        let key1 = create_test_key("example.com");
        let key2 = create_test_key("test.org");

        store.pin_key(key1).unwrap();
        store.pin_key(key2).unwrap();

        let identifiers = store.list_identifiers().unwrap();
        assert_eq!(identifiers.len(), 2);
        assert!(identifiers.contains(&"example.com".to_string()));
        assert!(identifiers.contains(&"test.org".to_string()));

        let keys = store.list_keys().unwrap();
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn test_clear() {
        let (store, _temp_dir) = create_test_key_store();
        let key1 = create_test_key("example.com");
        let key2 = create_test_key("test.org");

        store.pin_key(key1).unwrap();
        store.pin_key(key2).unwrap();
        assert_eq!(store.list_identifiers().unwrap().len(), 2);

        store.clear().unwrap();
        assert_eq!(store.list_identifiers().unwrap().len(), 0);
    }

    #[test]
    fn test_verify_key() {
        let (store, _temp_dir) = create_test_key_store();
        let key = create_test_key("example.com");

        store.pin_key(key.clone()).unwrap();

        // Verify with correct key
        assert!(store
            .verify_key("example.com", &key.public_key, &key.fingerprint)
            .unwrap());

        // Verify with incorrect key
        assert!(!store
            .verify_key("example.com", "wrong_key", &key.fingerprint)
            .unwrap());
        assert!(!store
            .verify_key("example.com", &key.public_key, "wrong_fingerprint")
            .unwrap());
    }

    #[test]
    fn test_persistence() {
        let temp_dir = TempDir::new().unwrap();
        let store_path = temp_dir.path().join("test_keys.json");

        let config = KeyStoreConfig {
            store_path: store_path.clone(),
            create_if_missing: true,
            file_permissions: Some(0o600),
            closed_world: false,
        };

        // Create store and add a key
        {
            let store = LocalKeyStore::with_config(config.clone()).unwrap();
            let key = create_test_key("example.com");
            store.pin_key(key).unwrap();
        }

        // Create new store instance and verify key persisted
        {
            let store = LocalKeyStore::with_config(config).unwrap();
            assert!(store.has_key("example.com").unwrap());
            let retrieved_key = store.get_key("example.com").unwrap();
            assert_eq!(retrieved_key.identifier, "example.com");
        }
    }

    #[test]
    fn test_save_replaces_store_atomically() {
        let temp_dir = TempDir::new().unwrap();
        let store_path = temp_dir.path().join("test_keys.json");
        let config = KeyStoreConfig {
            store_path: store_path.clone(),
            create_if_missing: true,
            file_permissions: Some(0o600),
            closed_world: false,
        };
        let store = LocalKeyStore::with_config(config.clone()).unwrap();
        store.pin_key(create_test_key("first.example")).unwrap();
        store.pin_key(create_test_key("second.example")).unwrap();

        // Only the store and its lock file remain: no temporary file is
        // left behind, and the store on disk is a complete document.
        let mut names: Vec<String> = fs::read_dir(temp_dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, vec!["test_keys.json", "test_keys.json.lock"]);
        let on_disk: HashMap<String, PinnedKey> =
            serde_json::from_slice(&fs::read(&store_path).unwrap()).unwrap();
        assert_eq!(on_disk.len(), 2);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&store_path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // A second instance sees the complete store.
        let reopened = LocalKeyStore::with_config(config).unwrap();
        assert!(reopened.has_key("first.example").unwrap());
        assert!(reopened.has_key("second.example").unwrap());
    }

    #[test]
    fn test_key_not_found() {
        let (store, _temp_dir) = create_test_key_store();

        let result = store.get_key("nonexistent.com");
        assert!(matches!(result, Err(KeyStoreError::KeyNotFound { .. })));
    }

    #[test]
    fn test_pinned_key_with_metadata() {
        let (store, _temp_dir) = create_test_key_store();

        let mut metadata = HashMap::new();
        metadata.insert(
            "version".to_string(),
            serde_json::Value::String("1.0.0".to_string()),
        );
        metadata.insert(
            "source".to_string(),
            serde_json::Value::String("test".to_string()),
        );

        let key = PinnedKey::with_metadata(
            "example.com".to_string(),
            "test_public_key".to_string(),
            "Ed25519".to_string(),
            "test_fingerprint".to_string(),
            metadata.clone(),
        );

        store.pin_key(key).unwrap();

        let retrieved_key = store.get_key("example.com").unwrap();
        assert!(retrieved_key.metadata.is_some());
        let retrieved_metadata = retrieved_key.metadata.unwrap();
        assert_eq!(retrieved_metadata.get("version"), metadata.get("version"));
        assert_eq!(retrieved_metadata.get("source"), metadata.get("source"));
    }
}
