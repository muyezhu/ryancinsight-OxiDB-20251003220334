//! # Oxidb API Module
//!
//! This module provides the public API for interacting with the Oxidb key-value store.
//! It exposes the `Oxidb` struct, which is the main entry point for database operations.

use crate::core::common::error::DbError;
use crate::core::query::commands::{Command, Key, Value};
use crate::core::query::executor::{execute_command, ExecutionResult}; // Added ExecutionResult
use crate::core::query::parser::parse_query_string;
use crate::core::storage::engine::simple_file_kv_store::SimpleFileKvStore;
use std::path::Path;

/// `Oxidb` is the primary structure providing the public API for the key-value store.
///
/// It encapsulates a `SimpleFileKvStore` instance to manage data persistence
/// and provides methods for common database operations like insert, get, and delete.
pub struct Oxidb {
    store: SimpleFileKvStore,
}

impl Oxidb {
    /// Creates a new `Oxidb` instance or loads an existing one from the specified path.
    ///
    /// This method initializes the underlying `SimpleFileKvStore`. If a database file
    /// and/or WAL (Write-Ahead Log) file exists at the given path, they will be loaded.
    /// Otherwise, new files will be created.
    ///
    /// # Arguments
    /// * `path` - A path-like object (e.g., `&str`, `PathBuf`) specifying the location
    ///            of the database file.
    ///
    /// # Errors
    /// Returns `DbError` if the store cannot be initialized, for example, due to
    /// I/O errors or issues during WAL replay.
    pub fn new(path: impl AsRef<Path>) -> Result<Self, DbError> {
        let store = SimpleFileKvStore::new(path)?;
        Ok(Self { store })
    }

    /// Inserts a key-value pair into the database.
    ///
    /// If the key already exists, its value will be overwritten.
    /// This operation is first recorded in the Write-Ahead Log (WAL) for durability
    /// and then applied to the in-memory cache. The data is persisted to the main
    /// data file when `persist` is called or when the `Oxidb` instance (or its
    /// underlying `SimpleFileKvStore`) is dropped.
    ///
    /// # Arguments
    /// * `key` - The key (`Vec<u8>`) to insert.
    /// * `value` - The value (`Vec<u8>`) to associate with the key.
    ///
    /// # Errors
    /// Returns `DbError` if the operation fails, for instance, due to issues
    /// writing to the WAL.
    pub fn insert(&mut self, key: Key, value: Value) -> Result<(), DbError> {
        let command = Command::Insert { key, value };
        match execute_command(&mut self.store, command) {
            Ok(ExecutionResult::Success) => Ok(()),
            Ok(unexpected_result) => Err(DbError::InternalError(format!(
                "Insert: Expected Success, got {:?}",
                unexpected_result
            ))),
            Err(e) => Err(e),
        }
    }

    /// Retrieves the value associated with a given key.
    ///
    /// This method queries the in-memory cache for the key.
    ///
    /// # Arguments
    /// * `key` - The key (`Vec<u8>`) whose value is to be retrieved.
    ///
    /// # Returns
    /// * `Ok(Some(Value))` if the key is found, containing the associated value.
    /// * `Ok(None)` if the key is not found.
    /// * `Err(DbError)` if any other error occurs during the operation.
    pub fn get(&mut self, key: Key) -> Result<Option<Value>, DbError> {
        let command = Command::Get { key };
        match execute_command(&mut self.store, command) {
            Ok(ExecutionResult::Value(value_option)) => Ok(value_option),
            Ok(unexpected_result) => Err(DbError::InternalError(format!(
                "Get: Expected Value, got {:?}",
                unexpected_result
            ))),
            Err(e) => Err(e),
        }
    }

    /// Deletes a key-value pair from the database.
    ///
    /// This operation is first recorded in the Write-Ahead Log (WAL) and then
    /// applied to the in-memory cache. The deletion is made permanent in the main
    /// data file when `persist` is called or when the `Oxidb` instance is dropped.
    ///
    /// # Arguments
    /// * `key` - The key (`Vec<u8>`) to delete.
    ///
    /// # Returns
    /// * `Ok(true)` if the key was found and successfully deleted.
    /// * `Ok(false)` if the key was not found.
    /// * `Err(DbError)` if the operation fails, for example, due to WAL write issues.
    pub fn delete(&mut self, key: Key) -> Result<bool, DbError> {
        let command = Command::Delete { key };
        match execute_command(&mut self.store, command) {
            Ok(ExecutionResult::Deleted(status)) => Ok(status),
            Ok(unexpected_result) => Err(DbError::InternalError(format!(
                "Delete: Expected Deleted, got {:?}",
                unexpected_result
            ))),
            Err(e) => Err(e),
        }
    }

    /// Persists all current in-memory data to the main data file on disk.
    ///
    /// This method explicitly triggers the `save_to_disk` operation on the underlying
    /// `SimpleFileKvStore`. This process involves writing the current cache to a
    /// temporary file, then atomically replacing the main data file with this
    /// temporary file. Upon successful completion, the Write-Ahead Log (WAL) is cleared,
    /// as all its entries are now safely stored in the main data file.
    ///
    /// This is useful for ensuring data durability at specific points, rather than
    /// relying solely on the `Drop` implementation's automatic save.
    ///
    /// # Errors
    /// Returns `DbError` if any part of the saving process fails (e.g., I/O errors,
    /// serialization issues). See `SimpleFileKvStore::save_to_disk` for more details.
    pub fn persist(&mut self) -> Result<(), DbError> {
        self.store.save_to_disk()
    }

    /// Executes a string-based query and returns the result.
    ///
    /// This method parses a string query into an internal `Command` representation
    /// and then executes it against the database.
    ///
    /// # Supported Query Syntax
    ///
    /// * `GET <key>` - Retrieves the value associated with a key
    /// * `INSERT <key> <value>` - Inserts or updates a key-value pair
    /// * `DELETE <key>` - Deletes a key-value pair
    ///
    /// Commands are case-insensitive. Keys and values are treated as UTF-8 strings.
    /// For values containing spaces, use double quotes (e.g., `INSERT mykey "my value"`).
    ///
    /// # Arguments
    ///
    /// * `query_string` - The string query to parse and execute
    ///
    /// # Returns
    ///
    /// * `Ok(ExecutionResult)` - The result of the executed command:
    ///   - `ExecutionResult::Value(Some(Vec<u8>))` for successful GET with a value
    ///   - `ExecutionResult::Value(None)` for GET when key not found
    ///   - `ExecutionResult::Success` for successful INSERT
    ///   - `ExecutionResult::Deleted(true)` for successful DELETE
    ///   - `ExecutionResult::Deleted(false)` for DELETE when key not found
    /// * `Err(DbError)` - If the query is invalid or execution fails
    ///
    /// # Examples
    ///
    /// ```
    /// # use oxidb::api::Oxidb;
    /// # use oxidb::core::query::executor::ExecutionResult;
    /// # use tempfile::NamedTempFile;
    /// # let temp_file = NamedTempFile::new().unwrap();
    /// # let mut db = Oxidb::new(temp_file.path()).unwrap();
    /// // Insert a value
    /// let result = db.execute_query_str("INSERT greeting \"Hello, World!\"").unwrap();
    /// assert!(matches!(result, ExecutionResult::Success));
    ///
    /// // Retrieve the value
    /// let result = db.execute_query_str("GET greeting").unwrap();
    /// if let ExecutionResult::Value(Some(value)) = result {
    ///     assert_eq!(value, b"Hello, World!");
    /// }
    ///
    /// // Delete the value
    /// let result = db.execute_query_str("DELETE greeting").unwrap();
    /// assert!(matches!(result, ExecutionResult::Deleted(true)));
    /// ```
    pub fn execute_query_str(&mut self, query_string: &str) -> Result<ExecutionResult, DbError> {
        let command = parse_query_string(query_string)?;
        execute_command(&mut self.store, command)
    }
}

#[cfg(test)]
mod tests {
    use super::*; // Imports Oxidb, Key, Value etc.
    use tempfile::NamedTempFile; // For creating temporary db files
    use std::path::PathBuf; // Added for derive_wal_path_for_test
    use crate::core::storage::engine::traits::KeyValueStore; // Added for store.contains_key

    #[test]
    fn test_oxidb_insert_and_get() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        let key = b"api_key_1".to_vec();
        let value = b"api_value_1".to_vec();

        // Test insert
        let insert_result = db.insert(key.clone(), value.clone());
        assert!(insert_result.is_ok());

        // Test get
        let get_result = db.get(key.clone());
        assert!(get_result.is_ok());
        assert_eq!(get_result.unwrap(), Some(value));
    }

    #[test]
    fn test_oxidb_get_non_existent() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();
        let key = b"api_non_existent".to_vec();
        let get_result = db.get(key);
        assert!(get_result.is_ok());
        assert_eq!(get_result.unwrap(), None);
    }

    #[test]
    fn test_oxidb_delete() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();
        let key = b"api_delete_key".to_vec();
        let value = b"api_delete_value".to_vec();

        db.insert(key.clone(), value.clone()).unwrap();
        let get_inserted_result = db.get(key.clone());
        assert!(get_inserted_result.is_ok());
        assert_eq!(get_inserted_result.unwrap(), Some(value)); // Verify insert

        let delete_result = db.delete(key.clone());
        assert!(delete_result.is_ok());
        assert_eq!(delete_result.unwrap(), true); // Key existed and was deleted

        let get_deleted_result = db.get(key.clone());
        assert!(get_deleted_result.is_ok());
        assert_eq!(get_deleted_result.unwrap(), None); // Verify deleted
    }
    
    #[test]
    fn test_oxidb_delete_non_existent() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();
        let key = b"api_delete_non_existent".to_vec();

        let delete_result = db.delete(key.clone());
        assert!(delete_result.is_ok());
        assert_eq!(delete_result.unwrap(), false); // Key did not exist
    }

    #[test]
    fn test_oxidb_update() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();
        let key = b"api_update_key".to_vec();
        let value1 = b"value1".to_vec();
        let value2 = b"value2".to_vec();

        db.insert(key.clone(), value1.clone()).unwrap();
        let get_v1_result = db.get(key.clone());
        assert!(get_v1_result.is_ok());
        assert_eq!(get_v1_result.unwrap(), Some(value1));

        db.insert(key.clone(), value2.clone()).unwrap(); // This is an update
        let get_v2_result = db.get(key.clone());
        assert!(get_v2_result.is_ok());
        assert_eq!(get_v2_result.unwrap(), Some(value2));
    }

    // Helper function to derive WAL path from DB path for testing
    fn derive_wal_path_for_test(db_path: &Path) -> PathBuf {
        let mut wal_path = db_path.to_path_buf();
        let original_extension = wal_path.extension().map(|s| s.to_os_string());
        if let Some(ext) = original_extension {
            let mut new_ext = ext;
            new_ext.push(".wal");
            wal_path.set_extension(new_ext);
        } else {
            wal_path.set_extension("wal");
        }
        wal_path
    }

    #[test]
    fn test_oxidb_persist_method() {
        let temp_file = NamedTempFile::new().unwrap();
        let db_path = temp_file.path().to_path_buf(); // Keep PathBuf for derive_wal_path_for_test
        let wal_path = derive_wal_path_for_test(&db_path);

        let key = b"persist_key".to_vec();
        let value = b"persist_value".to_vec();

        {
            let mut db = Oxidb::new(&db_path).unwrap();
            db.insert(key.clone(), value.clone()).unwrap();
            // Data is in WAL and cache. Main file might be empty or have old data.
            // WAL file should exist if inserts happened.
            // (This check depends on SimpleFileKvStore's WAL behavior after insert)
            // For this test, we assume WAL is written to on put.
            if db.store.contains_key(&key).unwrap() { // Check if key is in cache, implying a put happened
                 assert!(wal_path.exists(), "WAL file should exist after insert before persist.");
            }


            let persist_result = db.persist();
            assert!(persist_result.is_ok());

            // After persist, WAL should be cleared, and data should be in the main file.
            assert!(!wal_path.exists(), "WAL file should not exist after persist.");
        }

        // Re-load the database
        let mut reloaded_db = Oxidb::new(&db_path).unwrap();
        let get_result = reloaded_db.get(key.clone());
        assert!(get_result.is_ok());
        assert_eq!(get_result.unwrap(), Some(value));
    }

    #[test]
    fn test_execute_query_str_insert_and_get() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Test INSERT command
        let insert_result = db.execute_query_str("INSERT test_key test_value");
        assert!(insert_result.is_ok());
        assert_eq!(insert_result.unwrap(), ExecutionResult::Success);

        // Test GET command
        let get_result = db.execute_query_str("GET test_key");
        assert!(get_result.is_ok());
        assert_eq!(get_result.unwrap(), ExecutionResult::Value(Some(b"test_value".to_vec())));
    }

    #[test]
    fn test_execute_query_str_with_quoted_values() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Insert value with spaces
        let insert_result = db.execute_query_str("INSERT message \"Hello World from Oxidb\"");
        assert!(insert_result.is_ok());
        assert_eq!(insert_result.unwrap(), ExecutionResult::Success);

        // Retrieve the value
        let get_result = db.execute_query_str("GET message");
        assert!(get_result.is_ok());
        assert_eq!(
            get_result.unwrap(),
            ExecutionResult::Value(Some(b"Hello World from Oxidb".to_vec()))
        );
    }

    #[test]
    fn test_execute_query_str_delete() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Insert a value
        db.execute_query_str("INSERT deleteme somevalue").unwrap();

        // Verify it exists
        let get_result = db.execute_query_str("GET deleteme");
        assert!(matches!(get_result, Ok(ExecutionResult::Value(Some(_)))));

        // Delete the value
        let delete_result = db.execute_query_str("DELETE deleteme");
        assert!(delete_result.is_ok());
        assert_eq!(delete_result.unwrap(), ExecutionResult::Deleted(true));

        // Verify it's gone
        let get_after_delete = db.execute_query_str("GET deleteme");
        assert!(get_after_delete.is_ok());
        assert_eq!(get_after_delete.unwrap(), ExecutionResult::Value(None));
    }

    #[test]
    fn test_execute_query_str_delete_non_existent() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        let delete_result = db.execute_query_str("DELETE nonexistent");
        assert!(delete_result.is_ok());
        assert_eq!(delete_result.unwrap(), ExecutionResult::Deleted(false));
    }

    #[test]
    fn test_execute_query_str_case_insensitive() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Test case variations
        assert!(db.execute_query_str("insert key1 value1").is_ok());
        assert!(db.execute_query_str("INSERT key2 value2").is_ok());
        assert!(db.execute_query_str("InSeRt key3 value3").is_ok());

        assert!(matches!(
            db.execute_query_str("get key1"),
            Ok(ExecutionResult::Value(Some(_)))
        ));
        assert!(matches!(
            db.execute_query_str("GET key2"),
            Ok(ExecutionResult::Value(Some(_)))
        ));
        assert!(matches!(
            db.execute_query_str("GeT key3"),
            Ok(ExecutionResult::Value(Some(_)))
        ));

        assert_eq!(
            db.execute_query_str("delete key1").unwrap(),
            ExecutionResult::Deleted(true)
        );
        assert_eq!(
            db.execute_query_str("DELETE key2").unwrap(),
            ExecutionResult::Deleted(true)
        );
        assert_eq!(
            db.execute_query_str("DeLeTe key3").unwrap(),
            ExecutionResult::Deleted(true)
        );
    }

    #[test]
    fn test_execute_query_str_update() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Insert initial value
        db.execute_query_str("INSERT updatekey initial").unwrap();
        let result = db.execute_query_str("GET updatekey").unwrap();
        assert_eq!(result, ExecutionResult::Value(Some(b"initial".to_vec())));

        // Update the value
        db.execute_query_str("INSERT updatekey updated").unwrap();
        let result = db.execute_query_str("GET updatekey").unwrap();
        assert_eq!(result, ExecutionResult::Value(Some(b"updated".to_vec())));
    }

    #[test]
    fn test_execute_query_str_invalid_queries() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Empty query
        assert!(matches!(
            db.execute_query_str(""),
            Err(DbError::InvalidQuery(_))
        ));

        // Unknown command
        assert!(matches!(
            db.execute_query_str("UNKNOWN key"),
            Err(DbError::InvalidQuery(_))
        ));

        // Wrong number of arguments
        assert!(matches!(
            db.execute_query_str("GET"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            db.execute_query_str("GET key extra"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            db.execute_query_str("INSERT key"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            db.execute_query_str("DELETE"),
            Err(DbError::InvalidQuery(_))
        ));

        // Unmatched quotes
        assert!(matches!(
            db.execute_query_str("INSERT key \"unmatched"),
            Err(DbError::InvalidQuery(_))
        ));
    }

    #[test]
    fn test_execute_query_str_special_characters() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Keys with special characters
        db.execute_query_str("INSERT user:123:email \"user@example.com\"").unwrap();
        let result = db.execute_query_str("GET user:123:email").unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some(b"user@example.com".to_vec()))
        );

        // Unicode in keys and values
        db.execute_query_str("INSERT τö¿µê╖σÉì \"σ╝áΣ╕ë\"").unwrap();
        let result = db.execute_query_str("GET τö¿µê╖σÉì").unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some("σ╝áΣ╕ë".as_bytes().to_vec()))
        );

        // Emojis
        db.execute_query_str("INSERT emoji \"≡ƒÄë≡ƒÜÇ\"").unwrap();
        let result = db.execute_query_str("GET emoji").unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some("≡ƒÄë≡ƒÜÇ".as_bytes().to_vec()))
        );
    }

    #[test]
    fn test_execute_query_str_empty_value() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Insert empty value with quotes
        db.execute_query_str("INSERT emptyval \"\"").unwrap();
        let result = db.execute_query_str("GET emptyval").unwrap();
        assert_eq!(result, ExecutionResult::Value(Some(b"".to_vec())));
    }

    #[test]
    fn test_execute_query_str_whitespace_handling() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Extra whitespace in commands
        db.execute_query_str("   INSERT   spacekey   spacevalue   ").unwrap();
        let result = db.execute_query_str("   GET    spacekey   ").unwrap();
        assert_eq!(result, ExecutionResult::Value(Some(b"spacevalue".to_vec())));

        // Preserve spaces in quoted values
        db.execute_query_str("INSERT spaces \"  leading and trailing  \"").unwrap();
        let result = db.execute_query_str("GET spaces").unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some(b"  leading and trailing  ".to_vec()))
        );
    }

    #[test]
    fn test_execute_query_str_complex_scenario() {
        let temp_file = NamedTempFile::new().unwrap();
        let mut db = Oxidb::new(temp_file.path()).unwrap();

        // Simulate a user session scenario
        let session_id = "session:user:12345:token";
        // Use a simple JSON without escaped quotes to avoid confusion
        let session_data = "{user_id: 12345, expires: 1234567890}";

        // Create session
        let query = format!("INSERT {} \"{}\"", session_id, session_data);
        assert_eq!(db.execute_query_str(&query).unwrap(), ExecutionResult::Success);

        // Verify session exists
        let query = format!("GET {}", session_id);
        let result = db.execute_query_str(&query).unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some(session_data.as_bytes().to_vec()))
        );

        // Update session
        let new_session_data = "{user_id: 12345, expires: 9999999999}";
        let query = format!("INSERT {} \"{}\"", session_id, new_session_data);
        assert_eq!(db.execute_query_str(&query).unwrap(), ExecutionResult::Success);

        // Verify update
        let query = format!("GET {}", session_id);
        let result = db.execute_query_str(&query).unwrap();
        assert_eq!(
            result,
            ExecutionResult::Value(Some(new_session_data.as_bytes().to_vec()))
        );

        // Delete session
        let query = format!("DELETE {}", session_id);
        assert_eq!(
            db.execute_query_str(&query).unwrap(),
            ExecutionResult::Deleted(true)
        );

        // Verify deletion
        let query = format!("GET {}", session_id);
        assert_eq!(
            db.execute_query_str(&query).unwrap(),
            ExecutionResult::Value(None)
        );
    }
}
