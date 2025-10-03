//! Query parser module for parsing string-based queries into internal `Command` structures.
//! 
//! This module provides functionality to convert human-readable string queries into 
//! the internal command representation used by the database engine.

use crate::core::common::error::DbError;
use crate::core::query::commands::Command;

/// Parses a string query into a database `Command`.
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
/// * `query_str` - The string query to parse
/// 
/// # Returns
/// 
/// * `Ok(Command)` - The parsed command ready for execution
/// * `Err(DbError::InvalidQuery)` - If the query syntax is invalid
/// 
/// # Examples
/// 
/// ```
/// # use oxidb::core::query::parser::parse_query_string;
/// # use oxidb::core::query::commands::Command;
/// let cmd = parse_query_string("GET user:123").unwrap();
/// assert!(matches!(cmd, Command::Get { .. }));
/// 
/// let cmd = parse_query_string("INSERT name John").unwrap();
/// assert!(matches!(cmd, Command::Insert { .. }));
/// 
/// let cmd = parse_query_string("INSERT greeting \"Hello World\"").unwrap();
/// assert!(matches!(cmd, Command::Insert { .. }));
/// ```
pub fn parse_query_string(query_str: &str) -> Result<Command, DbError> {
    let query_str = query_str.trim();
    
    if query_str.is_empty() {
        return Err(DbError::InvalidQuery("Empty query".to_string()));
    }
    
    // Tokenize the input, respecting quoted strings
    let tokens = tokenize(query_str)?;
    
    if tokens.is_empty() {
        return Err(DbError::InvalidQuery("Empty query after tokenization".to_string()));
    }
    
    // Get the command type (case-insensitive)
    let command_type = tokens[0].to_uppercase();
    
    match command_type.as_str() {
        "GET" => {
            if tokens.len() != 2 {
                return Err(DbError::InvalidQuery(
                    format!("GET command expects exactly 1 argument, got {}", tokens.len() - 1)
                ));
            }
            let key = tokens[1].as_bytes().to_vec();
            Ok(Command::Get { key })
        }
        "INSERT" => {
            if tokens.len() != 3 {
                return Err(DbError::InvalidQuery(
                    format!("INSERT command expects exactly 2 arguments, got {}", tokens.len() - 1)
                ));
            }
            let key = tokens[1].as_bytes().to_vec();
            let value = tokens[2].as_bytes().to_vec();
            Ok(Command::Insert { key, value })
        }
        "DELETE" => {
            if tokens.len() != 2 {
                return Err(DbError::InvalidQuery(
                    format!("DELETE command expects exactly 1 argument, got {}", tokens.len() - 1)
                ));
            }
            let key = tokens[1].as_bytes().to_vec();
            Ok(Command::Delete { key })
        }
        _ => Err(DbError::InvalidQuery(
            format!("Unknown command: '{}'", tokens[0])
        ))
    }
}

/// Tokenizes a query string, handling quoted strings properly.
/// 
/// This function splits the input by whitespace while treating quoted strings
/// as single tokens. Quotes within the token are removed.
/// 
/// # Arguments
/// 
/// * `input` - The string to tokenize
/// 
/// # Returns
/// 
/// * `Ok(Vec<String>)` - The list of tokens
/// * `Err(DbError::InvalidQuery)` - If there are unmatched quotes
fn tokenize(input: &str) -> Result<Vec<String>, DbError> {
    let mut tokens = Vec::new();
    let mut current_token = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if !in_quotes {
                    // Starting a quoted string
                    in_quotes = true;
                } else {
                    // Ending a quoted string
                    in_quotes = false;
                    // Push the token even if it's empty (for empty quoted strings)
                    tokens.push(current_token.clone());
                    current_token.clear();
                }
            }
            ' ' | '\t' | '\n' | '\r' if !in_quotes => {
                // Whitespace outside quotes ends current token
                if !current_token.is_empty() {
                    tokens.push(current_token.clone());
                    current_token.clear();
                }
            }
            _ => {
                current_token.push(ch);
            }
        }
    }
    
    // Check for unmatched quotes
    if in_quotes {
        return Err(DbError::InvalidQuery("Unmatched quote in query".to_string()));
    }
    
    // Add the last token if any (for unquoted tokens at the end)
    if !current_token.is_empty() {
        tokens.push(current_token);
    }
    
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_parse_get_command() {
        // Simple key
        let cmd = parse_query_string("GET mykey").unwrap();
        assert_eq!(cmd, Command::Get { key: b"mykey".to_vec() });
        
        // Key with special characters
        let cmd = parse_query_string("GET user:123:profile").unwrap();
        assert_eq!(cmd, Command::Get { key: b"user:123:profile".to_vec() });
        
        // Case insensitive command
        let cmd = parse_query_string("get lowercase").unwrap();
        assert_eq!(cmd, Command::Get { key: b"lowercase".to_vec() });
        
        let cmd = parse_query_string("GeT mixedcase").unwrap();
        assert_eq!(cmd, Command::Get { key: b"mixedcase".to_vec() });
    }
    
    #[test]
    fn test_parse_insert_command() {
        // Simple key and value
        let cmd = parse_query_string("INSERT key1 value1").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"key1".to_vec(),
            value: b"value1".to_vec()
        });
        
        // Value with quoted spaces
        let cmd = parse_query_string("INSERT greeting \"Hello World\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"greeting".to_vec(),
            value: b"Hello World".to_vec()
        });
        
        // Complex key and value
        let cmd = parse_query_string("INSERT user:email:123 \"john.doe@example.com\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"user:email:123".to_vec(),
            value: b"john.doe@example.com".to_vec()
        });
        
        // Case insensitive
        let cmd = parse_query_string("insert k v").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"k".to_vec(),
            value: b"v".to_vec()
        });
    }
    
    #[test]
    fn test_parse_delete_command() {
        // Simple key
        let cmd = parse_query_string("DELETE mykey").unwrap();
        assert_eq!(cmd, Command::Delete { key: b"mykey".to_vec() });
        
        // Complex key
        let cmd = parse_query_string("DELETE session:user:12345").unwrap();
        assert_eq!(cmd, Command::Delete { key: b"session:user:12345".to_vec() });
        
        // Case insensitive
        let cmd = parse_query_string("delete key").unwrap();
        assert_eq!(cmd, Command::Delete { key: b"key".to_vec() });
        
        let cmd = parse_query_string("DeLeTe MixedCase").unwrap();
        assert_eq!(cmd, Command::Delete { key: b"MixedCase".to_vec() });
    }
    
    #[test]
    fn test_parse_with_extra_whitespace() {
        // Leading/trailing whitespace
        let cmd = parse_query_string("  GET   key   ").unwrap();
        assert_eq!(cmd, Command::Get { key: b"key".to_vec() });
        
        // Multiple spaces between tokens
        let cmd = parse_query_string("INSERT    key    value").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"key".to_vec(),
            value: b"value".to_vec()
        });
        
        // Tabs and newlines
        let cmd = parse_query_string("DELETE\t\nkey").unwrap();
        assert_eq!(cmd, Command::Delete { key: b"key".to_vec() });
    }
    
    #[test]
    fn test_parse_quoted_values() {
        // Empty quoted value
        let cmd = parse_query_string("INSERT key \"\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"key".to_vec(),
            value: b"".to_vec()
        });
        
        // Quoted value with multiple spaces
        let cmd = parse_query_string("INSERT msg \"  spaces   preserved  \"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"msg".to_vec(),
            value: b"  spaces   preserved  ".to_vec()
        });
        
        // Quoted value with special characters (no escape sequences in this version)
        let cmd = parse_query_string("INSERT json \"{key: value}\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"json".to_vec(),
            value: b"{key: value}".to_vec()
        });
    }
    
    #[test]
    fn test_parse_invalid_queries() {
        // Empty query
        assert!(matches!(
            parse_query_string(""),
            Err(DbError::InvalidQuery(_))
        ));
        
        // Whitespace only
        assert!(matches!(
            parse_query_string("   \t\n  "),
            Err(DbError::InvalidQuery(_))
        ));
        
        // Unknown command
        assert!(matches!(
            parse_query_string("UNKNOWN key"),
            Err(DbError::InvalidQuery(_))
        ));
        
        // GET with wrong number of arguments
        assert!(matches!(
            parse_query_string("GET"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            parse_query_string("GET key extra"),
            Err(DbError::InvalidQuery(_))
        ));
        
        // INSERT with wrong number of arguments
        assert!(matches!(
            parse_query_string("INSERT"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            parse_query_string("INSERT key"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            parse_query_string("INSERT key value extra"),
            Err(DbError::InvalidQuery(_))
        ));
        
        // DELETE with wrong number of arguments
        assert!(matches!(
            parse_query_string("DELETE"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            parse_query_string("DELETE key extra"),
            Err(DbError::InvalidQuery(_))
        ));
        
        // Unmatched quotes
        assert!(matches!(
            parse_query_string("INSERT key \"unmatched"),
            Err(DbError::InvalidQuery(_))
        ));
        assert!(matches!(
            parse_query_string("INSERT key unmatched\""),
            Err(DbError::InvalidQuery(_))
        ));
    }
    
    #[test]
    fn test_tokenize_function() {
        // Simple tokens
        let tokens = tokenize("GET mykey").unwrap();
        assert_eq!(tokens, vec!["GET", "mykey"]);
        
        // Multiple spaces
        let tokens = tokenize("INSERT   key   value").unwrap();
        assert_eq!(tokens, vec!["INSERT", "key", "value"]);
        
        // Quoted string
        let tokens = tokenize("INSERT key \"value with spaces\"").unwrap();
        assert_eq!(tokens, vec!["INSERT", "key", "value with spaces"]);
        
        // Empty quoted string
        let tokens = tokenize("INSERT key \"\"").unwrap();
        assert_eq!(tokens, vec!["INSERT", "key", ""]);
        
        // Unmatched quote error
        assert!(tokenize("INSERT key \"unmatched").is_err());
    }
    
    #[test]
    fn test_utf8_handling() {
        // Unicode characters in keys and values
        let cmd = parse_query_string("INSERT τö¿µê╖ \"Σ╜áσÑ╜Σ╕ûτòî\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: "τö¿µê╖".as_bytes().to_vec(),
            value: "Σ╜áσÑ╜Σ╕ûτòî".as_bytes().to_vec()
        });
        
        // Emoji
        let cmd = parse_query_string("INSERT emoji \"≡ƒÄë≡ƒÄè\"").unwrap();
        assert_eq!(cmd, Command::Insert {
            key: b"emoji".to_vec(),
            value: "≡ƒÄë≡ƒÄè".as_bytes().to_vec()
        });
        
        // Mixed ASCII and Unicode
        let cmd = parse_query_string("GET user_σÉìσëì").unwrap();
        assert_eq!(cmd, Command::Get {
            key: "user_σÉìσëì".as_bytes().to_vec()
        });
    }
}
