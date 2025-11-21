use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{File, OpenOptions, rename, remove_file};
use std::io::{BufReader, BufWriter, Write, ErrorKind, BufRead};
use std::path::{Path, PathBuf};
use crate::core::common::error::DbError;
use crate::core::storage::engine::traits::KeyValueStore;
use crate::core::common::traits::{DataSerializer, DataDeserializer};

#[derive(Debug)]
pub struct SimpleFileKvStore {
    file_path: PathBuf,
    cache: HashMap<Vec<u8>, Vec<u8>>,
}

fn fsync_parent_dir(p: &Path) -> std::io::Result<()> {
    // fsync parent directory helper
    if let Some(dir) = p.parent() {
        // No-op for non-unix systems
        #[cfg(target_family = "unix")]
        {
            // Persist the directory entry created by rename
            let dirf = File::open(dir)?;
            dirf.sync_all()?;
        }
    }
    Ok(())
}

/// Atomically replaces the main database file with a fully written temporary file.
fn atomic_replace(main: &Path, temp: &Path) -> Result<(), DbError> {
    #[cfg(test)]
    {
        // Thread-local injection check
        let fail = INJECT_RENAME_FAIL_TL.with(|c| c.get());
        if fail {
            // Don’t leave a promotable temp if commit failed
            let _ = remove_file(temp);
            return Err(DbError::IoError(std::io::Error::new(
                std::io::ErrorKind::Other,
                "injected rename failure",
            )));
        }
    }

    #[cfg(windows)]
    { let _ = remove_file(main); }

    match rename(temp, main) {
        Ok(_) => {
            fsync_parent_dir(main).map_err(DbError::IoError)?;
            Ok(())
        }
        Err(e) => {
            // Real rename error: also ensure temp can’t be promoted later
            let _ = remove_file(temp);
            Err(DbError::IoError(e))
        }
    }
}


impl SimpleFileKvStore {
    pub fn new(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let path_buf = path.as_ref().to_path_buf();
        let mut store = Self {
            file_path: path_buf,
            cache: HashMap::new(),
        };
        // load_from_disk will handle non-existent files gracefully.
        store.load_from_disk()?;
        Ok(store)
    }

    fn load_from_disk(&mut self) -> Result<(), DbError> {
        // 1) Check for a leftover temp and try to promote it if valid.
        let temp_path = Self::temp_file_path(&self.file_path);
    
        if temp_path.exists() {
            match Self::read_store_file(&temp_path) {
                Ok(temp_cache) => {
                    // Promote temp → main, make rename durable, and adopt cache
                    atomic_replace(&self.file_path, &temp_path)?;
                    self.cache = temp_cache;
                    return Ok(());
                }
                Err(_) => {
                    // Bad temp: discard and fall through to normal main load.
                    let _ = remove_file(&temp_path);
                }
            }
        }
    
        // 2) Normal path: read the main file.
        let cache = Self::read_store_file(&self.file_path)?;
        self.cache = cache;
        Ok(())
    }

    fn save_to_disk(&self) -> Result<(), DbError> {
      let temp_path = Self::temp_file_path(&self.file_path);
      let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&temp_path)
            .map_err(DbError::IoError)?;
        let mut writer = BufWriter::new(file);

        for (key, value) in &self.cache {
            Vec::<u8>::serialize(key, &mut writer)?;
            Vec::<u8>::serialize(value, &mut writer)?;
        }
        writer.flush().map_err(DbError::IoError)?;
        writer
            .get_ref()
            .sync_data()
            .map_err(DbError::IoError)?;
        drop(writer);

        atomic_replace(&self.file_path, &temp_path)?;
        Ok(())
    }

    fn read_store_file(path: &Path) -> Result<HashMap<Vec<u8>, Vec<u8>>, DbError> {
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(HashMap::new()),
            Err(e) => return Err(DbError::IoError(e)),
        };

        let mut reader = BufReader::new(file);
        let mut cache = HashMap::new();

        loop {
            let buffer = reader.fill_buf().map_err(DbError::IoError)?;
            if buffer.is_empty() {
                break;
            }

            let key = Vec::<u8>::deserialize(&mut reader)
                .map_err(|e| DbError::StorageError(format!("Failed to deserialize key: {}", e)))?;

            let value = Vec::<u8>::deserialize(&mut reader).map_err(|e| {
                DbError::StorageError(format!(
                    "Failed to deserialize value for key {:?}: {}",
                    String::from_utf8_lossy(&key),
                    e
                ))
            })?;

            cache.insert(key, value);
        }

        Ok(cache)
    }

    fn temp_file_path(path: &Path) -> PathBuf {
        let mut temp_path = path.to_path_buf();
        let temp_name = path
            .file_name()
            .map(|name| {
                let mut name_with_suffix = OsString::from(name);
                name_with_suffix.push(".tmp");
                name_with_suffix
            })
            .unwrap_or_else(|| OsString::from("oxidb.tmp"));
        temp_path.set_file_name(temp_name);
        temp_path
    }
}

impl KeyValueStore<Vec<u8>, Vec<u8>> for SimpleFileKvStore {
    fn put(&mut self, key: Vec<u8>, value: Vec<u8>) -> Result<(), DbError> {
        self.cache.insert(key, value);
        self.save_to_disk()
    }

    fn get(&self, key: &Vec<u8>) -> Result<Option<Vec<u8>>, DbError> {
        Ok(self.cache.get(key).cloned())
    }

    fn delete(&mut self, key: &Vec<u8>) -> Result<bool, DbError> {
        if self.cache.remove(key).is_some() {
            self.save_to_disk()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    fn contains_key(&self, key: &Vec<u8>) -> Result<bool, DbError> {
        Ok(self.cache.contains_key(key))
    }
}

#[cfg(test)]
use std::cell::Cell;

#[cfg(test)]
thread_local! {
    static INJECT_RENAME_FAIL_TL: Cell<bool> = Cell::new(false);
}

#[cfg(test)]
pub struct RenameFailScope;

#[cfg(test)]
impl RenameFailScope {
    pub fn enable() -> Self {
        INJECT_RENAME_FAIL_TL.with(|c| c.set(true));
        RenameFailScope
    }
}

#[cfg(test)]
impl Drop for RenameFailScope {
    fn drop(&mut self) {
        INJECT_RENAME_FAIL_TL.with(|c| c.set(false));
    }
}

#[cfg(test)]
mod tests {
    use super::{*, RenameFailScope};
    use std::fs::write;
    use tempfile::{tempdir, NamedTempFile};

    #[test]
    fn test_new_store_empty_and_reload() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        {
            let store = SimpleFileKvStore::new(path).unwrap();
            assert!(store.cache.is_empty());
        } 
        let reloaded_store = SimpleFileKvStore::new(path).unwrap();
        assert!(reloaded_store.cache.is_empty());
    }
    
    #[test]
    fn test_load_from_empty_file() {
        let temp_file = NamedTempFile::new().unwrap();
        // Ensure the file is actually created and empty
        File::create(temp_file.path()).unwrap();
        let store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        assert!(store.cache.is_empty());
    }

    #[test]
    fn test_put_and_get() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        let key1 = b"key1".to_vec();
        let value1 = b"value1".to_vec();
        store.put(key1.clone(), value1.clone()).unwrap();
        assert_eq!(store.get(&key1).unwrap(), Some(value1.clone()));

        let key2 = b"key2".to_vec();
        let value2 = b"value2_long".to_vec();
        store.put(key2.clone(), value2.clone()).unwrap();
        assert_eq!(store.get(&key2).unwrap(), Some(value2.clone()));
        assert_eq!(store.get(&key1).unwrap(), Some(value1.clone()));
    }
    
    #[test]
    fn test_put_update() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        let key1 = b"key1".to_vec();
        let value1 = b"value1".to_vec();
        let value1_updated = b"value1_updated".to_vec();

        store.put(key1.clone(), value1.clone()).unwrap();
        assert_eq!(store.get(&key1).unwrap(), Some(value1.clone()));

        store.put(key1.clone(), value1_updated.clone()).unwrap();
        assert_eq!(store.get(&key1).unwrap(), Some(value1_updated.clone()));
    }

    #[test]
    fn test_get_non_existent() {
        let temp_file = NamedTempFile::new().unwrap();
        let store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        assert_eq!(store.get(&b"non_existent_key".to_vec()).unwrap(), None);
    }

    #[test]
    fn test_delete() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        let key1 = b"key1".to_vec();
        let value1 = b"value1".to_vec();
        store.put(key1.clone(), value1.clone()).unwrap();
        assert!(store.delete(&key1).unwrap());
        assert_eq!(store.get(&key1).unwrap(), None);
        assert!(!store.contains_key(&key1).unwrap());
    }

    #[test]
    fn test_delete_non_existent() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        assert!(!store.delete(&b"non_existent_key".to_vec()).unwrap());
    }

    #[test]
    fn test_contains_key() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut store = SimpleFileKvStore::new(temp_file.path()).unwrap();
        let key1 = b"key1".to_vec();
        store.put(key1.clone(), b"value1".to_vec()).unwrap();
        assert!(store.contains_key(&key1).unwrap());
        assert!(!store.contains_key(&b"non_existent_key".to_vec()).unwrap());
    }

    #[test]
    fn test_persistence() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path().to_path_buf();
        let key1 = b"persist_key".to_vec();
        let value1 = b"persist_value".to_vec();
        {
            let mut store = SimpleFileKvStore::new(&path).unwrap();
            store.put(key1.clone(), value1.clone()).unwrap();
        }
        let reloaded_store = SimpleFileKvStore::new(&path).unwrap();
        assert_eq!(reloaded_store.get(&key1).unwrap(), Some(value1));
        assert_eq!(reloaded_store.cache.len(), 1);
    }
    
    #[test]
    fn test_load_from_malformed_file_key_eof() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        // Malformed: Valid length prefix for key, but not enough bytes for the key itself
        let key_len_bytes = (5u64).to_be_bytes(); // Expect 5 bytes for key
        let mut file_content = key_len_bytes.to_vec();
        file_content.extend_from_slice(b"abc"); // Only 3 bytes for key
        write(path, file_content).unwrap();
        
        let result = SimpleFileKvStore::new(path);
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::StorageError(msg) => {
                assert!(msg.contains("Failed to deserialize key")); // Corrected assertion
                assert!(msg.contains("failed to fill whole buffer")); // Error from read_exact in Vec::deserialize
            },
            e => panic!("Unexpected error type for malformed key (EOF): {:?}", e),
        }
    }

    #[test]
    fn test_recover_from_temp_file() {
        let temp_dir = tempdir().unwrap();
        let data_path = temp_dir.path().join("store.db");

        let key = b"temp_key".to_vec();
        let original_value = b"original".to_vec();
        let updated_value = b"updated".to_vec();

        {
            let mut store = SimpleFileKvStore::new(&data_path).unwrap();
            store.put(key.clone(), original_value.clone()).unwrap();
        }

        let temp_path = SimpleFileKvStore::temp_file_path(&data_path);
        let mut temp_contents = Vec::new();
        Vec::<u8>::serialize(&key, &mut temp_contents).unwrap();
        Vec::<u8>::serialize(&updated_value, &mut temp_contents).unwrap();
        write(&temp_path, temp_contents).unwrap();

        let recovered_store = SimpleFileKvStore::new(&data_path).unwrap();
        assert_eq!(recovered_store.get(&key).unwrap(), Some(updated_value));
        assert!(!temp_path.exists());
    }

    #[test]
    fn test_ignore_corrupted_temp_file() {
        let temp_dir = tempdir().unwrap();
        let data_path = temp_dir.path().join("store.db");

        let key = b"temp_key".to_vec();
        let original_value = b"original".to_vec();

        {
            let mut store = SimpleFileKvStore::new(&data_path).unwrap();
            store.put(key.clone(), original_value.clone()).unwrap();
        }

        let temp_path = SimpleFileKvStore::temp_file_path(&data_path);
        let mut corrupt_contents = Vec::new();
        Vec::<u8>::serialize(&key, &mut corrupt_contents).unwrap();
        let claimed_len: u64 = 10;
        u64::serialize(&claimed_len, &mut corrupt_contents).unwrap();
        corrupt_contents.extend_from_slice(b"bad");
        write(&temp_path, corrupt_contents).unwrap();

        let recovered_store = SimpleFileKvStore::new(&data_path).unwrap();
        assert_eq!(recovered_store.get(&key).unwrap(), Some(original_value));
        assert!(!temp_path.exists());
    }
  
    #[test]
    fn test_startup_prefers_valid_temp_over_corrupted_main() {
        use std::io::Write as _;
    
        let tempdir = tempfile::tempdir().unwrap();
        let db_path = tempdir.path().join("db.oxi");
    
        // 1) Use the known-good main file
        {
            let mut store = SimpleFileKvStore::new(&db_path).unwrap();
            store.put(b"a".to_vec(), b"1".to_vec()).unwrap();
            store.save_to_disk().unwrap();
        }
    
        // 2) Build a COMPLETE temp image using the SAME serialization as the engine
        let temp_path = SimpleFileKvStore::temp_file_path(&db_path);
        {
            let f = OpenOptions::new().create(true).write(true).truncate(true).open(&temp_path).unwrap();
            let mut w = BufWriter::new(f);
    
            // two pairs: ("a" -> "2"), ("b" -> "3")
            Vec::<u8>::serialize(&b"a".to_vec(), &mut w).unwrap();
            Vec::<u8>::serialize(&b"2".to_vec(), &mut w).unwrap();
            Vec::<u8>::serialize(&b"b".to_vec(), &mut w).unwrap();
            Vec::<u8>::serialize(&b"3".to_vec(), &mut w).unwrap();
    
            w.flush().unwrap();
        }
      
        assert!(temp_path.exists(), "temp not found: {}", temp_path.display());

        // 3) Simulate a PARTIAL main (what a non-atomic overwrite could leave)
        {
            let f = OpenOptions::new().create(true).write(true).truncate(true).open(&db_path).unwrap();
            let mut w = BufWriter::new(f);
            // Write a deliberately truncated fragment that cannot decode a full key
            w.write_all(&[0u8; 8]).unwrap(); // claims a key of length 0 (or partial header)
            w.flush().unwrap();
        }
    
        // 4) Loader should promote the valid temp and ignore the corrupted main
        let store = SimpleFileKvStore::new(&db_path).unwrap();
        assert_eq!(store.get(&b"a".to_vec()).unwrap(), Some(b"2".to_vec()));
        assert_eq!(store.get(&b"b".to_vec()).unwrap(), Some(b"3".to_vec()));
    
        // Optional: ensure temp got cleaned after promotion
        assert!(!temp_path.exists(), "temp should be removed after successful promotion");
    }
  
    #[test]
    fn test_many_ops_across_checkpoints() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_path_buf();
    
        // Build expected map in parallel
        let mut expected: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    
        {
            let mut store = SimpleFileKvStore::new(&path).unwrap();
            for i in 0..200u32 {
                let k = format!("k{}", i).into_bytes();
                let v = format!("v{}", i).into_bytes();
                store.put(k.clone(), v.clone()).unwrap();
                if i % 3 == 0 { store.delete(&k).unwrap(); expected.remove(&k); }
                else { expected.insert(k, v); }
    
                if i % 25 == 0 { store.save_to_disk().unwrap(); }
            }
            store.save_to_disk().unwrap();
        }
    
        let store = SimpleFileKvStore::new(&path).unwrap();
        for (k, v) in expected {
            assert_eq!(store.get(&k).unwrap(), Some(v));
        }
    }
  
    #[test]
    fn test_empty_db_roundtrip() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_path_buf();
    
        {
            let store = SimpleFileKvStore::new(&path).unwrap();
            assert!(store.cache.is_empty());
            store.save_to_disk().unwrap();
        }
        let store2 = SimpleFileKvStore::new(&path).unwrap();
        assert!(store2.cache.is_empty());
    }

    #[test]
    fn test_large_value_persists() {
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let path = tmp.path().to_path_buf();
        let big = vec![b'a'; 5 * 1024 * 1024]; // 5 MiB
    
        {
            let mut store = SimpleFileKvStore::new(&path).unwrap();
            store.put(b"big".to_vec(), big.clone()).unwrap();
            store.save_to_disk().unwrap();
        }
    
        let store = SimpleFileKvStore::new(&path).unwrap();
        assert_eq!(store.get(&b"big".to_vec()).unwrap(), Some(big));
    }
    #[test]
    fn test_rename_failure_leaves_main_intact() {
        // baseline
        let tmp = tempfile::NamedTempFile::new().unwrap();
        let db = tmp.path().to_path_buf();
    
        let mut s = SimpleFileKvStore::new(&db).unwrap();
        s.put(b"k".to_vec(), b"v".to_vec()).unwrap();
        s.save_to_disk().unwrap();
    
        // attempt change with injection ON — put() will try to save and should fail
        let mut s2 = SimpleFileKvStore::new(&db).unwrap();
        let _err = {
            let _guard = RenameFailScope::enable();
            s2.put(b"k".to_vec(), b"v2".to_vec())       // <-- expect failure here
        }
        .expect_err("rename should fail during put/save");
    
        // ensure no promotable temp survived a failed commit
        let temp = SimpleFileKvStore::temp_file_path(&db);
        assert!(!temp.exists(), "temp still exists after failed save: {}", temp.display());
    
        // old value must remain
        let s3 = SimpleFileKvStore::new(&db).unwrap();
        assert_eq!(s3.get(&b"k".to_vec()).unwrap(), Some(b"v".to_vec()));
    }
}
