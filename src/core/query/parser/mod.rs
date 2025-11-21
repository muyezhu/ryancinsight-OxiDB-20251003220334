// src/core/query/parser/mod.rs

use crate::core::common::error::DbError;
use crate::core::query::commands::{Command, Key, Value};

/// Parses a string into a `Command`.
///
/// This function implements the initial version of the query parser. It handles
/// simple, space-separated commands and converts them into the internal `Command` enum.
/// Query elements surrounded by double quotes are treated as single arguments.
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
    let parts = tokenize(query_str)?;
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

fn tokenize(input: &str) -> Result<Vec<String>, DbError> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                if in_quotes {
                    // Closing quote
                    tokens.push(current);
                    current = String::new();
                    in_quotes = false;
                    // Consume trailing whitespace after closing quote
                    consume_whitespace(&mut chars);
                } else {
                    if !current.is_empty() {
                        return Err(DbError::InvalidQuery(
                            "Unexpected quote within token".to_string(),
                        ));
                    }
                    in_quotes = true;
                }
            }
            '\\' if in_quotes => match chars.next() {
                Some('"') => current.push('"'),
                Some('\\') => current.push('\\'),
                Some(other) => {
                    current.push('\\');
                    current.push(other);
                }
                None => return Err(DbError::InvalidQuery("Dangling escape".to_string())),
            },
            ch if ch.is_whitespace() && !in_quotes => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            other => {
                current.push(other);
            }
        }
    }

    if in_quotes {
        return Err(DbError::InvalidQuery(
            "Unterminated quoted string".to_string(),
        ));
    }

    if !current.is_empty() {
        tokens.push(current);
    }

    Ok(tokens)
}

fn consume_whitespace(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while matches!(chars.peek(), Some(c) if c.is_whitespace()) {
        chars.next();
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
    fn test_parse_get_with_quotes() {
        let result = parse_query_string("GET \"key with spaces\"");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: b"key with spaces".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_get_invalid_quotes() {
        let result = parse_query_string("GET \"key with spaces");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result = parse_query_string("GET key with spaces\"");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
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
    fn test_parse_insert_with_quotes() {
        let result = parse_query_string("INSERT \"my long key\" myvalue");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: b"my long key".to_vec(),
                value: b"myvalue".to_vec()
            }
        );

        let result = parse_query_string("INSERT mykey \"my long value\"");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: b"mykey".to_vec(),
                value: b"my long value".to_vec()
            }
        );

        let result = parse_query_string("INSERT \"my long key\" \"my long value\"");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: b"my long key".to_vec(),
                value: b"my long value".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_insert_invalid_quotes() {
        let result = parse_query_string("INSERT \"my long key myvalue");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result = parse_query_string("INSERT my long key\" myvalue");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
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
    fn test_parse_delete_with_quotes() {
        let result = parse_query_string("DELETE \"my long key\"");
        assert!(result.is_ok());
        let command = result.unwrap();
        assert_eq!(
            command,
            Command::Delete {
                key: b"my long key".to_vec()
            }
        );
    }

    #[test]
    fn test_parse_delete_invalid_quotes() {
        let result = parse_query_string("DELETE \"my long key");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }

        let result = parse_query_string("DELETE my long key\"");
        assert!(result.is_err());
        match result.unwrap_err() {
            DbError::InvalidQuery(_) => (),
            _ => panic!("Expected InvalidQuery error"),
        }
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
