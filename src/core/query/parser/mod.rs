//! Query parser for transforming user-provided strings into executable commands.
//!
//! This initial implementation supports a minimal syntax that maps directly to
//! the `Command` enum variants. Queries consist of a command keyword followed by
//! one or two whitespace-separated tokens. Double quotes can be used to wrap a
//! token that contains spaces. Escape sequences within quoted strings currently
//! support only `\"` for including a literal quote character and `\\` for a
//! backslash.

use crate::core::common::error::DbError;
use crate::core::query::commands::Command;

/// Parses a query string into a [`Command`].
///
/// # Supported Syntax
///
/// - `GET <key>`
/// - `INSERT <key> <value>`
/// - `DELETE <key>`
///
/// Keys and values are interpreted as UTF-8 strings and converted into `Vec<u8>`.
/// Values may be wrapped in double quotes to allow spaces. Escape sequences are
/// limited to `\"` and `\\` inside quoted tokens.
///
/// # Errors
///
/// Returns [`DbError::InvalidQuery`] when the query does not match the expected
/// syntax or when tokens cannot be parsed.
pub fn parse_query_string(query_str: &str) -> Result<Command, DbError> {
    let tokens = tokenize(query_str)?;
    if tokens.is_empty() {
        return Err(DbError::InvalidQuery("Empty query".to_string()));
    }

    let command_name = tokens[0].to_ascii_uppercase();
    match command_name.as_str() {
        "GET" => parse_get_command(&tokens),
        "INSERT" => parse_insert_command(&tokens),
        "DELETE" => parse_delete_command(&tokens),
        _ => Err(DbError::InvalidQuery(format!(
            "Unknown command: {}",
            tokens[0]
        ))),
    }
}

fn parse_get_command(tokens: &[String]) -> Result<Command, DbError> {
    if tokens.len() != 2 {
        return Err(DbError::InvalidQuery(
            "GET command expects exactly one argument".to_string(),
        ));
    }
    Ok(Command::Get {
        key: string_to_bytes(&tokens[1]),
    })
}

fn parse_insert_command(tokens: &[String]) -> Result<Command, DbError> {
    if tokens.len() != 3 {
        return Err(DbError::InvalidQuery(
            "INSERT command expects exactly two arguments".to_string(),
        ));
    }
    Ok(Command::Insert {
        key: string_to_bytes(&tokens[1]),
        value: string_to_bytes(&tokens[2]),
    })
}

fn parse_delete_command(tokens: &[String]) -> Result<Command, DbError> {
    if tokens.len() != 2 {
        return Err(DbError::InvalidQuery(
            "DELETE command expects exactly one argument".to_string(),
        ));
    }
    Ok(Command::Delete {
        key: string_to_bytes(&tokens[1]),
    })
}

fn string_to_bytes(input: &str) -> Vec<u8> {
    input.as_bytes().to_vec()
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

    fn as_bytes(input: &str) -> Vec<u8> {
        input.as_bytes().to_vec()
    }

    #[test]
    fn parse_get_command_success() {
        let command = parse_query_string("GET mykey").unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: as_bytes("mykey")
            }
        );
    }

    #[test]
    fn parse_insert_command_success() {
        let command = parse_query_string("INSERT mykey myvalue").unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: as_bytes("mykey"),
                value: as_bytes("myvalue"),
            }
        );
    }

    #[test]
    fn parse_delete_command_success() {
        let command = parse_query_string("DELETE somekey").unwrap();
        assert_eq!(
            command,
            Command::Delete {
                key: as_bytes("somekey")
            }
        );
    }

    #[test]
    fn parse_insert_with_spaces_in_value() {
        let command = parse_query_string("INSERT key \"value with spaces\"").unwrap();
        assert_eq!(
            command,
            Command::Insert {
                key: as_bytes("key"),
                value: as_bytes("value with spaces"),
            }
        );
    }

    #[test]
    fn parse_get_with_quoted_key() {
        let command = parse_query_string("GET \"complex key\"").unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: as_bytes("complex key"),
            }
        );
    }

    #[test]
    fn parse_case_insensitive_commands() {
        let command = parse_query_string("get KeyOne").unwrap();
        assert_eq!(
            command,
            Command::Get {
                key: as_bytes("KeyOne")
            }
        );
    }

    #[test]
    fn reject_unknown_command() {
        let error = parse_query_string("UPDATE key value").unwrap_err();
        match error {
            DbError::InvalidQuery(message) => {
                assert!(message.contains("Unknown command"));
            }
            _ => panic!("Expected InvalidQuery error"),
        }
    }

    #[test]
    fn reject_wrong_argument_count() {
        let error = parse_query_string("GET").unwrap_err();
        assert!(matches!(error, DbError::InvalidQuery(_)));
    }

    #[test]
    fn reject_unterminated_quote() {
        let error = parse_query_string("INSERT key \"value").unwrap_err();
        assert!(matches!(error, DbError::InvalidQuery(_)));
    }

    #[test]
    fn reject_dangling_escape() {
        let error = parse_query_string("INSERT key \"value\\").unwrap_err();
        assert!(matches!(error, DbError::InvalidQuery(_)));
    }

    #[test]
    fn empty_query_is_invalid() {
        let error = parse_query_string("   ").unwrap_err();
        assert!(matches!(error, DbError::InvalidQuery(_)));
    }
}
