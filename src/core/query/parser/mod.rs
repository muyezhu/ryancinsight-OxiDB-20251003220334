// src/core/query/parser/mod.rs

use crate::core::common::error::DbError;
use crate::core::query::commands::{Command, Key, Value};

/// Parses a string into a `Command`.
///
/// This function implements the initial version of the query parser. It handles
/// simple, space-separated commands and converts them into the internal `Command` enum.
///
/// # Supported Commands
///
/// * `GET <key>`
/// * `INSERT <key> <value>`
/// * `DELETE <key>`
///
/// # Arguments
///
/// * `query_str` - The raw string query to parse.
///
/// # Returns
///
/// * `Ok(Command)` if parsing is successful.
/// * `Err(DbError::InvalidQuery)` if the syntax is incorrect, the command is unknown,
///   or arguments are malformed.
pub fn parse_query_string(query_str: &str) -> Result<Command, DbError> {
    let parts: Vec<&str> = query_str.trim().split_whitespace().collect();
    if parts.is_empty() {
        return Err(DbError::InvalidQuery("Query cannot be empty".to_string()));
    }

    let command = parts[0].to_uppercase();

    match command.as_str() {
        "GET" => {
            if parts.len() != 2 {
                return Err(DbError::InvalidQuery(
                    "GET command expects exactly one argument: GET <key>".to_string(),
                ));
            }
            let key: Key = parts[1].as_bytes().to_vec();
            Ok(Command::Get { key })
        }
        "INSERT" => {
            if parts.len() != 3 {
                return Err(DbError::InvalidQuery(
                    "INSERT command expects exactly two arguments: INSERT <key> <value>"
                        .to_string(),
                ));
            }
            let key: Key = parts[1].as_bytes().to_vec();
            let value: Value = parts[2].as_bytes().to_vec();
            Ok(Command::Insert { key, value })
        }
        "DELETE" => {
            if parts.len() != 2 {
                return Err(DbError::InvalidQuery(
                    "DELETE command expects exactly one argument: DELETE <key>".to_string(),
                ));
            }
            let key: Key = parts[1].as_bytes().to_vec();
            Ok(Command::Delete { key })
        }
        _ => Err(DbError::InvalidQuery(format!(
            "Unknown command: {}",
            parts[0]
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::common::error::DbError;
    use crate::core::query::commands::Command;

    #[test]
    fn test_parse_get_success() {
        let result = parse_query_string("GET mykey");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: b"mykey".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_get_case_insensitive() {
        let result = parse_query_string("get mykey");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: b"mykey".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_get_extra_whitespace() {
        let result = parse_query_string("  GET   mykey  ");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: b"mykey".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_get_wrong_arg_count() {
        let result = parse_query_string("GET mykey anotherval");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result_no_key = parse_query_string("GET");
        assert!(result_no_key.is_err());
        match result_no_key.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
    }

    #[test]
    fn test_parse_insert_success() {
        let result = parse_query_string("INSERT mykey myvalue");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: b"mykey".to_vec(),
                value: b"myvalue".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_insert_case_insensitive() {
        let result = parse_query_string("insert mykey myvalue");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: b"mykey".to_vec(),
                value: b"myvalue".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_insert_wrong_arg_count() {
        let result = parse_query_string("INSERT mykey");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result_extra_arg = parse_query_string("INSERT mykey myvalue extra");
        assert!(result_extra_arg.is_err());
        match result_extra_arg.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
    }

    #[test]
    fn test_parse_delete_success() {
        let result = parse_query_string("DELETE mykey");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Delete {
                key: b"mykey".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_delete_case_insensitive() {
        let result = parse_query_string("delete mykey");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Delete {
                key: b"mykey".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_delete_wrong_arg_count() {
        let result = parse_query_string("DELETE");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result_extra_arg = parse_query_string("DELETE mykey extra");
        assert!(result_extra_arg.is_err());
        match result_extra_arg.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
    }

    #[test]
    fn test_parse_unknown_command() {
        let result = parse_query_string("UPDATE mykey myvalue");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(msg) => assert!(msg.contains("Unknown command")),
            _ => panic!("Expected InvalidQuery error for unknown command"),
        }
    }

    #[test]
    fn test_parse_empty_query() {
        let result = parse_query_string("");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(msg) => assert!(msg.contains("Query cannot be empty")),
            _ => panic!("Expected InvalidQuery error for empty query"),
        }
    }

    #[test]
    fn test_parse_whitespace_query() {
        let result = parse_query_string("   ");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(msg) => assert!(msg.contains("Query cannot be empty")),
            _ => panic!("Expected InvalidQuery error for whitespace-only query"),
        }
    }
}