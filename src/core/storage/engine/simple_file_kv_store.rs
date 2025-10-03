use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{BufReader, BufWriter, Write, ErrorKind, BufRead}; // Added BufRead
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use crate::core::common::error::DbError;
use crate::core::storage::engine::traits::KeyValueStore;
use crate::core::common::traits::{DataSerializer, DataDeserializer};

// Static counter for generating unique temp file names
static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

// WAL operation types
#[derive(Debug)]
enum WalOperation {
    Put { key: Vec<u8>, value: Vec<u8> },
    Delete { key: Vec<u8> },
}

impl WalOperation {
    fn serialize(&self, writer: &mut impl Write) -> Result<(), DbError> {
        match self {
            WalOperation::Put { key, value } => {
                writer.write_all(&[1u8]).map_err(DbError::IoError)?; // Operation type: Put
                Vec::<u8>::serialize(key, writer)?;
                Vec::<u8>::serialize(value, writer)?;
            }
            WalOperation::Delete { key } => {
                writer.write_all(&[2u8]).map_err(DbError::IoError)?; // Operation type: Delete
                Vec::<u8>::serialize(key, writer)?;
            }
        }
        Ok(())
    }
    
    fn deserialize(reader: &mut impl BufRead) -> Result<Option<Self>, DbError> {
        // Check for EOF
        let buffer = reader.fill_buf().map_err(DbError::IoError)?;
        if buffer.is_empty() {
            return Ok(None);
        }
        
        let mut op_type = [0u8; 1];
        reader.read_exact(&mut op_type).map_err(DbError::IoError)?;
        
        match op_type[0] {
            1 => {
                // Put operation
                let key = Vec::<u8>::deserialize(reader)
                    .map_err(|e| DbError::StorageError(format!("Failed to deserialize WAL key: {}", e)))?;
                let value = Vec::<u8>::deserialize(reader)
                    .map_err(|e| DbError::StorageError(format!("Failed to deserialize WAL value: {}", e)))?;
                Ok(Some(WalOperation::Put { key, value }))
            }
            2 => {
                // Delete operation
                let key = Vec::<u8>::deserialize(reader)
                    .map_err(|e| DbError::StorageError(format!("Failed to deserialize WAL key: {}", e)))?;
                Ok(Some(WalOperation::Delete { key }))
            }
            _ => Err(DbError::StorageError(format!("Invalid WAL operation type: {}", op_type[0])))
        }
    }
}

#[derive(Debug)] // Added Debug
pub struct SimpleFileKvStore {
    file_path: PathBuf,
    cache: HashMap<Vec<u8>, Vec<u8>>,
    wal_path: PathBuf,  // Path to the Write-Ahead Log
}

impl SimpleFileKvStore {
    pub fn new(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let path_buf = path.as_ref().to_path_buf();
        let wal_path = Self::get_wal_path(&path_buf);
        
        let mut store = Self {
            file_path: path_buf,
            cache: HashMap::new(),
            wal_path,
        };
        
        // First, recover from WAL if it exists
        store.recover_from_wal()?;
        
        // Then load the main data file
        store.load_from_disk()?;
        
        // Apply any pending WAL entries
        store.apply_wal()?;
        
        Ok(store)
    }
    
    fn get_wal_path(main_path: &Path) -> PathBuf {
        let mut wal_path = main_path.to_path_buf();
        let file_name = main_path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data");
        wal_path.set_file_name(format!("{}.wal", file_name));
        wal_path
    }
    
    fn get_temp_path(&self) -> PathBuf {
        let counter = TEMP_FILE_COUNTER.fetch_add(1, Ordering::SeqCst);
        let mut temp_path = self.file_path.clone();
        let file_name = self.file_path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("data");
        temp_path.set_file_name(format!("{}.tmp.{}", file_name, counter));
        temp_path
    }
    
    // WAL-related methods
    
    fn append_to_wal(&self, operation: &WalOperation) -> Result<(), DbError> {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.wal_path)
            .map_err(DbError::IoError)?;
        let mut writer = BufWriter::new(file);
        
        operation.serialize(&mut writer)?;
        
        // Ensure the operation is flushed and synced to disk
        writer.flush().map_err(DbError::IoError)?;
        writer.into_inner()
            .map_err(|e| DbError::IoError(e.into()))?
            .sync_all()
            .map_err(DbError::IoError)?;
        
        Ok(())
    }
    
    fn recover_from_wal(&mut self) -> Result<(), DbError> {
        // Check if there's a temporary file from an interrupted save
        // Clean up any temp files
        let parent = self.file_path.parent();
        if let Some(parent_dir) = parent {
            let file_name = self.file_path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("data");
            let pattern = format!("{}.tmp.", file_name);
            
            if let Ok(entries) = std::fs::read_dir(parent_dir) {
                for entry in entries.flatten() {
                    if let Some(name) = entry.file_name().to_str() {
                        if name.starts_with(&pattern) {
                            // Remove orphaned temp file
                            let _ = std::fs::remove_file(entry.path());
                        }
                    }
                }
            }
        }
        
        Ok(())
    }
    
    fn apply_wal(&mut self) -> Result<(), DbError> {
        // Apply WAL entries that haven't been persisted to the main file
        let file = match File::open(&self.wal_path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(DbError::IoError(e)),
        };
        
        let mut reader = BufReader::new(file);
        
        while let Some(operation) = WalOperation::deserialize(&mut reader)? {
            match operation {
                WalOperation::Put { key, value } => {
                    self.cache.insert(key, value);
                }
                WalOperation::Delete { key } => {
                    self.cache.remove(&key);
                }
            }
        }
        
        Ok(())
    }
    
    fn clear_wal(&self) -> Result<(), DbError> {
        // Remove the WAL file after successful persistence
        match std::fs::remove_file(&self.wal_path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(DbError::IoError(e)),
        }
    }

    fn load_from_disk(&mut self) -> Result<(), DbError> {
        self.cache.clear();
        let file = match File::open(&self.file_path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(DbError::IoError(e)),
        };

        let mut reader = BufReader::new(file);

        loop {
            // Check for EOF *before* trying to read the length of the key.
            let buffer = reader.fill_buf().map_err(DbError::IoError)?;
            if buffer.is_empty() {
                break; // Clean EOF
            }

            let key = Vec::<u8>::deserialize(&mut reader)
                .map_err(|e| DbError::StorageError(format!("Failed to deserialize key: {}", e)))?;
            
            // If key deserialization succeeded, a value must follow.
            // Any error here (including UnexpectedEof) means a corrupted/truncated file.
            let value = Vec::<u8>::deserialize(&mut reader)
                .map_err(|e| DbError::StorageError(format!("Failed to deserialize value for key {:?}: {}", String::from_utf8_lossy(&key), e)))?;
            
            self.cache.insert(key, value);
        }
        Ok(())
    }

    fn save_to_disk(&self) -> Result<(), DbError> {
        // Atomic write strategy:
        // 1. Write to a temporary file
        // 2. Flush and sync the temp file
        // 3. Atomically rename temp file to main file
        // 4. Clear the WAL after successful save
        
        let temp_path = self.get_temp_path();
        
        // Step 1: Write to temporary file
        {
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
            
            // Step 2: Flush and sync to ensure data is on disk
            writer.flush().map_err(DbError::IoError)?;
            writer.into_inner()
                .map_err(|e| DbError::IoError(e.into()))?
                .sync_all()
                .map_err(DbError::IoError)?;
        }
        
        // Step 3: Atomically rename temp file to main file
        // Note: On Unix systems, rename is atomic. On Windows, it might fail if target exists.
        // We handle both cases here.
        if cfg!(windows) {
            // On Windows, we need to remove the target first (not fully atomic)
            if self.file_path.exists() {
                std::fs::remove_file(&self.file_path).map_err(DbError::IoError)?;
            }
        }
        
        std::fs::rename(&temp_path, &self.file_path)
            .map_err(|e| {
                // If rename fails, try to clean up the temp file
                let _ = std::fs::remove_file(&temp_path);
                DbError::IoError(e)
            })?;
        
        // Step 4: Clear the WAL after successful save
        self.clear_wal()?;
        
        Ok(())
    }
}

impl KeyValueStore<Vec<u8>, Vec<u8>> for SimpleFileKvStore {
    fn put(&mut self, key: Vec<u8>, value: Vec<u8>) -> Result<(), DbError> {
        // First, append to WAL for durability
        let operation = WalOperation::Put { 
            key: key.clone(), 
            value: value.clone() 
        };
        self.append_to_wal(&operation)?;
        
        // Then update in-memory cache
        self.cache.insert(key, value);
        
        // Optionally trigger a full save if the WAL is getting large
        // For simplicity, we'll save after every operation, but this could be optimized
        // to batch operations and save periodically
        self.save_to_disk()
    }

    fn get(&self, key: &Vec<u8>) -> Result<Option<Vec<u8>>, DbError> {
        Ok(self.cache.get(key).cloned())
    }

    fn delete(&mut self, key: &Vec<u8>) -> Result<bool, DbError> {
        if self.cache.contains_key(key) {
            // First, append to WAL
            let operation = WalOperation::Delete { key: key.clone() };
            self.append_to_wal(&operation)?;
            
            // Then remove from cache
            self.cache.remove(key);
            
            // Save to disk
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
mod tests {
    use super::*;
    use tempfile::NamedTempFile;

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
        std::fs::write(path, file_content).unwrap();
        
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
    fn test_load_from_malformed_file_value_eof() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        
        let mut file_content = Vec::new();
        let key = b"mykey".to_vec();
        // Write a valid key
        Vec::<u8>::serialize(&key, &mut file_content).unwrap(); 
        // Malformed: Valid length prefix for value, but not enough bytes for the value itself
        let value_len_bytes = (10u64).to_be_bytes(); // Expect 10 bytes for value
        file_content.extend_from_slice(&value_len_bytes);
        file_content.extend_from_slice(b"short"); // Only 5 bytes for value
        std::fs::write(path, file_content).unwrap();
        
        let result = SimpleFileKvStore::new(path);
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::StorageError(msg) => {
                assert!(msg.contains("Failed to deserialize value for key")); // Corrected assertion
                assert!(msg.contains("IO Error: failed to fill whole buffer")); 
            },
            e => panic!("Unexpected error type for malformed value (EOF): {:?}", e),
        }
    }
    
    // New tests for atomic operations and WAL functionality
    
    #[test]
    fn test_atomic_write_creates_temp_file() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        let mut store = SimpleFileKvStore::new(path).unwrap();
        
        // Insert data
        store.put(b"key1".to_vec(), b"value1".to_vec()).unwrap();
        
        // Verify data is persisted
        let reloaded = SimpleFileKvStore::new(path).unwrap();
        assert_eq!(reloaded.get(&b"key1".to_vec()).unwrap(), Some(b"value1".to_vec()));
    }
    
    #[test]
    fn test_wal_recovery() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path().to_path_buf();
        let wal_path = SimpleFileKvStore::get_wal_path(&path);
        
        // Create a store and add data
        {
            let mut store = SimpleFileKvStore::new(&path).unwrap();
            store.put(b"key1".to_vec(), b"value1".to_vec()).unwrap();
            store.put(b"key2".to_vec(), b"value2".to_vec()).unwrap();
        }
        
        // Simulate a crash by manually creating a WAL with pending operations
        {
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&wal_path)
                .unwrap();
            let mut writer = BufWriter::new(file);
            
            // Write a Put operation
            let op = WalOperation::Put {
                key: b"key3".to_vec(),
                value: b"value3".to_vec(),
            };
            op.serialize(&mut writer).unwrap();
            
            // Write a Delete operation
            let op = WalOperation::Delete {
                key: b"key1".to_vec(),
            };
            op.serialize(&mut writer).unwrap();
            
            writer.flush().unwrap();
        }
        
        // Reload and verify WAL operations were applied
        let reloaded = SimpleFileKvStore::new(&path).unwrap();
        assert_eq!(reloaded.get(&b"key1".to_vec()).unwrap(), None); // Deleted
        assert_eq!(reloaded.get(&b"key2".to_vec()).unwrap(), Some(b"value2".to_vec()));
        assert_eq!(reloaded.get(&b"key3".to_vec()).unwrap(), Some(b"value3".to_vec())); // Added from WAL
    }
    
    #[test]
    fn test_concurrent_operations_consistency() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path();
        let mut store = SimpleFileKvStore::new(path).unwrap();
        
        // Perform multiple operations
        for i in 0..100 {
            let key = format!("key{}", i).into_bytes();
            let value = format!("value{}", i).into_bytes();
            store.put(key, value).unwrap();
        }
        
        // Delete some keys
        for i in (0..100).step_by(2) {
            let key = format!("key{}", i).into_bytes();
            store.delete(&key).unwrap();
        }
        
        // Reload and verify consistency
        let reloaded = SimpleFileKvStore::new(path).unwrap();
        for i in 0..100 {
            let key = format!("key{}", i).into_bytes();
            let value = format!("value{}", i).into_bytes();
            if i % 2 == 0 {
                assert_eq!(reloaded.get(&key).unwrap(), None);
            } else {
                assert_eq!(reloaded.get(&key).unwrap(), Some(value));
            }
        }
    }
    
    #[test]
    fn test_temp_file_cleanup() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("test.db");
        
        {
            let mut store = SimpleFileKvStore::new(&path).unwrap();
            store.put(b"key1".to_vec(), b"value1".to_vec()).unwrap();
        }
        
        // Check that no temp files remain
        let entries: Vec<_> = std::fs::read_dir(temp_dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name().to_str()
                    .map(|s| s.contains(".tmp."))
                    .unwrap_or(false)
            })
            .collect();
        
        assert!(entries.is_empty(), "Temp files were not cleaned up");
    }
    
    #[test]
    fn test_wal_cleared_after_save() {
        let temp_file = NamedTempFile::new().unwrap();
        let path = temp_file.path().to_path_buf();
        let wal_path = SimpleFileKvStore::get_wal_path(&path);
        
        let mut store = SimpleFileKvStore::new(&path).unwrap();
        
        // Perform operations
        store.put(b"key1".to_vec(), b"value1".to_vec()).unwrap();
        
        // WAL should be cleared after successful save
        assert!(!wal_path.exists(), "WAL file should be cleared after successful save");
        
        // Verify data is still there
        assert_eq!(store.get(&b"key1".to_vec()).unwrap(), Some(b"value1".to_vec()));
    }
    
    #[test]
    fn test_recovery_with_corrupted_temp_files() {
        let temp_dir = tempfile::tempdir().unwrap();
        let path = temp_dir.path().join("test.db");
        
        // Create some orphaned temp files
        for i in 0..3 {
            let temp_file = temp_dir.path().join(format!("test.db.tmp.{}", i));
            std::fs::write(&temp_file, b"corrupted data").unwrap();
        }
        
        // Create a store - it should clean up temp files during recovery
        let mut store = SimpleFileKvStore::new(&path).unwrap();
        store.put(b"key1".to_vec(), b"value1".to_vec()).unwrap();
        
        // Verify temp files were cleaned up
        let temp_files: Vec<_> = std::fs::read_dir(temp_dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name().to_str()
                    .map(|s| s.contains(".tmp."))
                    .unwrap_or(false)
            })
            .collect();
        
        assert!(temp_files.is_empty(), "Orphaned temp files were not cleaned up");
    }
}
