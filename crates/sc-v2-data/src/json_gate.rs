//! Strict lexical & structural pure-integer JSON gate (`06_final_design.md §3.1`).
//!
//! Guarantees:
//! - Rejects ANY JSON float literal (`.`, `e`, `E`) strictly on numeric tokens (NEVER falsely
//!   rejecting `.` or `e` inside string values!).
//! - Rejects ANY integer outside `i64::MIN..=i64::MAX`.
//! - Rejects duplicate keys in ANY JSON object at exact `(file, JSON Pointer)`.
//! - Produces deterministic `serde_json::Value` backed by ordered keys.

use std::collections::BTreeSet;

use serde_json::{Map, Number, Value};

use crate::DataCompileError;

struct Parser<'a> {
    file: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

fn escape_pointer_segment(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

fn join_ptr(base: &str, seg: &str) -> String {
    let esc = escape_pointer_segment(seg);
    if base.is_empty() {
        format!("/{esc}")
    } else {
        format!("{base}/{esc}")
    }
}

impl<'a> Parser<'a> {
    fn new(file: &'a str, input: &'a str) -> Self {
        Self {
            file,
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn err(&self, ptr: &str, msg: impl Into<String>) -> DataCompileError {
        DataCompileError::JsonGate {
            file: self.file.to_string(),
            pointer: if ptr.is_empty() {
                "/".to_string()
            } else {
                ptr.to_string()
            },
            message: msg.into(),
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, ptr: &str, depth: usize) -> Result<Value, DataCompileError> {
        if depth > 64 {
            return Err(self.err(ptr, "JSON nesting exceeds maximum depth 64"));
        }
        self.skip_ws();
        let Some(b) = self.peek() else {
            return Err(self.err(ptr, "unexpected end of JSON input"));
        };
        match b {
            b'{' => self.parse_object(ptr, depth + 1),
            b'[' => self.parse_array(ptr, depth + 1),
            b'"' => self.parse_string(ptr).map(Value::String),
            b't' => self.parse_literal(b"true", Value::Bool(true), ptr),
            b'f' => self.parse_literal(b"false", Value::Bool(false), ptr),
            b'n' => self.parse_literal(b"null", Value::Null, ptr),
            b'-' | b'0'..=b'9' => self.parse_integer(ptr),
            other => Err(self.err(
                ptr,
                format!("unexpected byte 0x{other:02x} ('{}')", other as char),
            )),
        }
    }

    fn parse_literal(
        &mut self,
        expected: &[u8],
        val: Value,
        ptr: &str,
    ) -> Result<Value, DataCompileError> {
        if self.bytes[self.pos..].starts_with(expected) {
            self.pos += expected.len();
            Ok(val)
        } else {
            Err(self.err(
                ptr,
                format!("expected literal '{}'", String::from_utf8_lossy(expected)),
            ))
        }
    }

    fn parse_string(&mut self, ptr: &str) -> Result<String, DataCompileError> {
        let start = self.pos;
        if self.peek() != Some(b'"') {
            return Err(self.err(ptr, "expected '\"' to start string"));
        }
        self.pos += 1;
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'\\' {
                self.pos += 2;
                if self.pos > self.bytes.len() {
                    return Err(self.err(ptr, "unterminated escape sequence in string"));
                }
                continue;
            }
            if b == b'"' {
                self.pos += 1;
                let slice = std::str::from_utf8(&self.bytes[start..self.pos])
                    .map_err(|e| self.err(ptr, format!("invalid UTF-8 string: {e}")))?;
                return serde_json::from_str::<String>(slice)
                    .map_err(|e| self.err(ptr, format!("invalid JSON string literal: {e}")));
            }
            if b < 0x20 {
                return Err(self.err(ptr, "unescaped control character in string"));
            }
            self.pos += 1;
        }
        Err(self.err(ptr, "unterminated JSON string"))
    }

    fn parse_integer(&mut self, ptr: &str) -> Result<Value, DataCompileError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(self.err(ptr, "leading zero is invalid in JSON number"));
                }
            }
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.err(ptr, "expected digit in JSON number")),
        }
        let _ = digit_start;

        // Strict lexical float/exponent rejection ONLY on numeric tokens!
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            // Consume remaining numeric characters for clear error message.
            while matches!(
                self.peek(),
                Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
            ) {
                self.pos += 1;
            }
            let raw = String::from_utf8_lossy(&self.bytes[start..self.pos]);
            return Err(self.err(
                ptr,
                format!(
                    "floating-point or scientific-notation literal `{raw}` is forbidden in V2 pure-integer JSON"
                ),
            ));
        }

        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|e| self.err(ptr, format!("invalid UTF-8 number: {e}")))?;
        let parsed = raw.parse::<i64>().map_err(|_| {
            self.err(
                ptr,
                format!("integer `{raw}` exceeds signed 64-bit i64 range"),
            )
        })?;
        Ok(Value::Number(Number::from(parsed)))
    }

    fn parse_array(&mut self, ptr: &str, depth: usize) -> Result<Value, DataCompileError> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        let mut idx: usize = 0;
        loop {
            let elem_ptr = join_ptr(ptr, &idx.to_string());
            let v = self.parse_value(&elem_ptr, depth)?;
            items.push(v);
            idx += 1;
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.err(&elem_ptr, "expected ',' or ']' in array")),
            }
        }
        Ok(Value::Array(items))
    }

    fn parse_object(&mut self, ptr: &str, depth: usize) -> Result<Value, DataCompileError> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut map = Map::new();
        let mut seen = BTreeSet::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string(ptr)?;
            let child_ptr = join_ptr(ptr, &key);
            if !seen.insert(key.clone()) {
                return Err(self.err(&child_ptr, format!("duplicate object key `{key}`")));
            }
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(self.err(&child_ptr, "expected ':' after object key"));
            }
            self.pos += 1;
            let val = self.parse_value(&child_ptr, depth)?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.err(&child_ptr, "expected ',' or '}' in object")),
            }
        }
        Ok(Value::Object(map))
    }
}

/// Parse a JSON document enforcing: zero floats, `i64`-bounded integers, zero duplicate keys.
pub fn parse_strict_integer_json(file: &str, src: &str) -> Result<Value, DataCompileError> {
    let mut p = Parser::new(file, src);
    let val = p.parse_value("", 0)?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(p.err("/", "trailing characters after top-level JSON value"));
    }
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_floats_and_scientific_notation_only_on_numbers() {
        assert!(parse_strict_integer_json("a.json", r#"{"x": 1.0}"#).is_err());
        assert!(parse_strict_integer_json("a.json", r#"{"x": 1e3}"#).is_err());
        assert!(parse_strict_integer_json("a.json", r#"{"x": 1E-2}"#).is_err());
        assert!(parse_strict_integer_json("a.json", r#"{"x": 9223372036854775808}"#).is_err());
        // Dots and scientific text inside strings MUST be accepted!
        let ok = parse_strict_integer_json(
            "ok.json",
            r#"{"desc": "Mk.1 v1.0 1e3 energy", "bp": -5000, "big": 9223372036854775807}"#,
        )
        .unwrap();
        assert_eq!(ok["bp"].as_i64(), Some(-5000));
        assert_eq!(ok["desc"].as_str(), Some("Mk.1 v1.0 1e3 energy"));
    }

    #[test]
    fn rejects_duplicate_keys_with_json_pointer() {
        let err = parse_strict_integer_json("dup.json", r#"{"a": {"k": 1, "k": 2}}"#).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("dup.json"));
        assert!(msg.contains("/a/k"));
        assert!(msg.contains("duplicate"));
    }
}
