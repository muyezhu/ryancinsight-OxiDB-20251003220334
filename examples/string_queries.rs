//! Example demonstrating the use of string-based queries with Oxidb.
//! 
//! This example shows how to use the new `execute_query_str` method
//! to execute string-based SQL-like queries on the database.

use oxidb::{Oxidb, ExecutionResult};
use tempfile::NamedTempFile;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Create a temporary database file
    let temp_file = NamedTempFile::new()?;
    let mut db = Oxidb::new(temp_file.path())?;
    
    println!("=== Oxidb String Query Demo ===\n");
    
    // Example 1: Simple INSERT and GET
    println!("1. Simple key-value operations:");
    db.execute_query_str("INSERT username john_doe")?;
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET username")? {
        println!("  GET username => {}", String::from_utf8_lossy(&value));
    }
    
    // Example 2: Values with spaces (using quotes)
    println!("\n2. Values with spaces:");
    db.execute_query_str("INSERT greeting \"Hello, World!\"")?;
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET greeting")? {
        println!("  GET greeting => {}", String::from_utf8_lossy(&value));
    }
    
    // Example 3: Complex keys (namespaced)
    println!("\n3. Namespaced keys:");
    db.execute_query_str("INSERT user:1:name \"Alice Smith\"")?;
    db.execute_query_str("INSERT user:1:email \"alice@example.com\"")?;
    db.execute_query_str("INSERT user:2:name \"Bob Jones\"")?;
    db.execute_query_str("INSERT user:2:email \"bob@example.com\"")?;
    
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET user:1:name")? {
        println!("  GET user:1:name => {}", String::from_utf8_lossy(&value));
    }
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET user:1:email")? {
        println!("  GET user:1:email => {}", String::from_utf8_lossy(&value));
    }
    
    // Example 4: JSON-like data
    println!("\n4. Storing structured data:");
    let config = "{server: localhost, port: 8080, debug: true}";
    db.execute_query_str(&format!("INSERT config \"{}\"", config))?;
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET config")? {
        println!("  GET config => {}", String::from_utf8_lossy(&value));
    }
    
    // Example 5: Update (overwrite) operation
    println!("\n5. Update operation:");
    db.execute_query_str("INSERT counter \"1\"")?;
    println!("  Initial counter: 1");
    db.execute_query_str("INSERT counter \"2\"")?;
    if let ExecutionResult::Value(Some(value)) = db.execute_query_str("GET counter")? {
        println!("  Updated counter: {}", String::from_utf8_lossy(&value));
    }
    
    // Example 6: DELETE operation
    println!("\n6. Delete operations:");
    db.execute_query_str("INSERT temp_data \"temporary\"")?;
    println!("  Created temp_data");
    
    match db.execute_query_str("DELETE temp_data")? {
        ExecutionResult::Deleted(true) => println!("  Successfully deleted temp_data"),
        ExecutionResult::Deleted(false) => println!("  temp_data was not found"),
        _ => {}
    }
    
    // Verify deletion
    match db.execute_query_str("GET temp_data")? {
        ExecutionResult::Value(None) => println!("  Verified: temp_data no longer exists"),
        _ => {}
    }
    
    // Example 7: Case insensitive commands
    println!("\n7. Case insensitive commands:");
    db.execute_query_str("insert lowercase \"works\"")?;
    db.execute_query_str("INSERT UPPERCASE \"ALSO WORKS\"")?;
    db.execute_query_str("InSeRt MixedCase \"works too\"")?;
    
    if let ExecutionResult::Value(Some(_)) = db.execute_query_str("get lowercase")? {
        println!("  Γ£ô Lowercase commands work");
    }
    if let ExecutionResult::Value(Some(_)) = db.execute_query_str("GET UPPERCASE")? {
        println!("  Γ£ô Uppercase commands work");
    }
    if let ExecutionResult::Value(Some(_)) = db.execute_query_str("GeT MixedCase")? {
        println!("  Γ£ô Mixed case commands work");
    }
    
    // Example 8: Error handling
    println!("\n8. Error handling:");
    match db.execute_query_str("UNKNOWN command") {
        Err(e) => println!("  Expected error for unknown command: {}", e),
        Ok(_) => println!("  Unexpected success"),
    }
    
    match db.execute_query_str("INSERT key_without_value") {
        Err(e) => println!("  Expected error for missing value: {}", e),
        Ok(_) => println!("  Unexpected success"),
    }
    
    // Persist the database
    println!("\n9. Persisting data:");
    db.persist()?;
    println!("  Database persisted successfully!");
    
    Ok(())
}