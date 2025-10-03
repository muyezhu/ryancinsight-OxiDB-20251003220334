//! Integration tests for the string-based query parser functionality.

use oxidb::{Oxidb, ExecutionResult};
use tempfile::NamedTempFile;

#[test]
fn test_query_parser_end_to_end() {
    let temp_file = NamedTempFile::new().unwrap();
    let mut db = Oxidb::new(temp_file.path()).unwrap();
    
    // Test basic INSERT and GET
    assert!(matches!(
        db.execute_query_str("INSERT key1 value1"),
        Ok(ExecutionResult::Success)
    ));
    
    assert!(matches!(
        db.execute_query_str("GET key1"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == b"value1"
    ));
    
    // Test quoted values
    assert!(matches!(
        db.execute_query_str("INSERT key2 \"value with spaces\""),
        Ok(ExecutionResult::Success)
    ));
    
    assert!(matches!(
        db.execute_query_str("GET key2"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == b"value with spaces"
    ));
    
    // Test DELETE
    assert!(matches!(
        db.execute_query_str("DELETE key1"),
        Ok(ExecutionResult::Deleted(true))
    ));
    
    assert!(matches!(
        db.execute_query_str("GET key1"),
        Ok(ExecutionResult::Value(None))
    ));
    
    // Test invalid queries
    assert!(db.execute_query_str("INVALID COMMAND").is_err());
    assert!(db.execute_query_str("GET").is_err());
    assert!(db.execute_query_str("INSERT key_only").is_err());
}

#[test]
fn test_persistence_with_string_queries() {
    let temp_file = NamedTempFile::new().unwrap();
    let db_path = temp_file.path();
    
    // Create and populate database
    {
        let mut db = Oxidb::new(db_path).unwrap();
        db.execute_query_str("INSERT persistent_key \"persistent_value\"").unwrap();
        db.execute_query_str("INSERT another_key \"another_value\"").unwrap();
        db.persist().unwrap();
    }
    
    // Reload and verify
    {
        let mut db = Oxidb::new(db_path).unwrap();
        
        assert!(matches!(
            db.execute_query_str("GET persistent_key"),
            Ok(ExecutionResult::Value(Some(ref v))) if v == b"persistent_value"
        ));
        
        assert!(matches!(
            db.execute_query_str("GET another_key"),
            Ok(ExecutionResult::Value(Some(ref v))) if v == b"another_value"
        ));
    }
}

#[test]
fn test_unicode_support_in_string_queries() {
    let temp_file = NamedTempFile::new().unwrap();
    let mut db = Oxidb::new(temp_file.path()).unwrap();
    
    // Test Unicode in keys and values
    db.execute_query_str("INSERT τö¿µê╖ \"σ╝áΣ╕ë\"").unwrap();
    
    assert!(matches!(
        db.execute_query_str("GET τö¿µê╖"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == "σ╝áΣ╕ë".as_bytes()
    ));
    
    // Test emoji support
    db.execute_query_str("INSERT status \"≡ƒÜÇ Ready!\"").unwrap();
    
    assert!(matches!(
        db.execute_query_str("GET status"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == "≡ƒÜÇ Ready!".as_bytes()
    ));
}

#[test]
fn test_complex_keys_with_string_queries() {
    let temp_file = NamedTempFile::new().unwrap();
    let mut db = Oxidb::new(temp_file.path()).unwrap();
    
    // Test namespaced keys
    db.execute_query_str("INSERT user:123:profile \"{name: John, age: 30}\"").unwrap();
    db.execute_query_str("INSERT user:456:profile \"{name: Jane, age: 28}\"").unwrap();
    
    assert!(matches!(
        db.execute_query_str("GET user:123:profile"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == b"{name: John, age: 30}"
    ));
    
    assert!(matches!(
        db.execute_query_str("GET user:456:profile"),
        Ok(ExecutionResult::Value(Some(ref v))) if v == b"{name: Jane, age: 28}"
    ));
    
    // Test deletion of specific namespaced key
    assert!(matches!(
        db.execute_query_str("DELETE user:123:profile"),
        Ok(ExecutionResult::Deleted(true))
    ));
    
    // Other key should still exist
    assert!(matches!(
        db.execute_query_str("GET user:456:profile"),
        Ok(ExecutionResult::Value(Some(_)))
    ));
}