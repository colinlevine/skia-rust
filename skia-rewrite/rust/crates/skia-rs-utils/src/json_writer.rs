#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkJSONWriter.h` and `src/utils/SkJSONWriter.cpp`.

use skia_rs_math::utf::next_utf8;
use std::fmt::Write as _;

/// Formats `int64_t` matching `%" PRId64 "` in `SkJSONWriter::appendS64`.
pub fn format_s64(value: i64) -> String {
    value.to_string()
}

/// Formats `uint64_t` matching `%" PRIu64 "` in `SkJSONWriter::appendU64`.
pub fn format_u64(value: u64) -> String {
    value.to_string()
}

/// Formats `uint64_t` matching `"0x%" PRIx64 "` in `SkJSONWriter::appendHexU64`.
pub fn format_hex_u64(value: u64) -> String {
    format!("\"0x{value:x}\"")
}

/// Formats `uint32_t` matching `"0x%x"` in `SkJSONWriter::appendHexU32`.
pub fn format_hex_u32(value: u32) -> String {
    format!("\"0x{value:x}\"")
}

/// Output formatting mode matching `SkJSONWriter::Mode`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum JsonMode {
    Fast,
    Pretty,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Scope {
    None,
    Object,
    Array,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum State {
    Start,
    End,
    ObjectBegin,
    ObjectName,
    ObjectValue,
    ArrayBegin,
    ArrayValue,
}

/// Pure-Rust port of `SkJSONWriter` writing into an internal `Vec<u8>` buffer.
#[derive(Clone, Debug)]
pub struct JsonWriter {
    out: Vec<u8>,
    mode: JsonMode,
    state: State,
    scope_stack: Vec<Scope>,
    newline_stack: Vec<bool>,
}

impl JsonWriter {
    pub fn new(mode: JsonMode) -> Self {
        Self {
            out: Vec::new(),
            mode,
            state: State::Start,
            scope_stack: vec![Scope::None],
            newline_stack: vec![true],
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.out
    }

    pub fn as_str(&self) -> Result<&str, std::str::Utf8Error> {
        std::str::from_utf8(&self.out)
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.out
    }

    #[inline]
    fn scope(&self) -> Scope {
        *self.scope_stack.last().expect("scope stack not empty")
    }

    #[inline]
    fn multiline(&self) -> bool {
        *self.newline_stack.last().expect("newline stack not empty")
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        self.out.extend_from_slice(bytes);
    }

    fn separator(&mut self, multiline: bool) {
        if self.mode == JsonMode::Pretty {
            if multiline {
                self.write_bytes(b"\n");
                let depth = self.scope_stack.len().saturating_sub(1);
                for _ in 0..depth {
                    self.write_bytes(b"   ");
                }
            } else {
                self.write_bytes(b" ");
            }
        }
    }

    fn begin_value(&mut self, structure: bool) {
        debug_assert!(
            self.state == State::ObjectName
                || self.state == State::ArrayBegin
                || self.state == State::ArrayValue
                || (structure && self.state == State::Start)
        );
        if self.state == State::ArrayValue {
            self.write_bytes(b",");
        }
        if self.scope() == Scope::Array {
            let ml = self.multiline();
            self.separator(ml);
        } else if self.scope() == Scope::Object && self.mode == JsonMode::Pretty {
            self.write_bytes(b" ");
        }
        if !structure {
            self.state = if self.scope() == Scope::Array {
                State::ArrayValue
            } else {
                State::ObjectValue
            };
        }
    }

    fn pop_scope(&mut self) {
        self.scope_stack.pop();
        self.newline_stack.pop();
        match self.scope() {
            Scope::None => self.state = State::End,
            Scope::Object => self.state = State::ObjectValue,
            Scope::Array => self.state = State::ArrayValue,
        }
    }

    pub fn append_name(&mut self, name: Option<&str>) {
        let Some(name) = name else {
            return;
        };
        debug_assert_eq!(self.scope(), Scope::Object);
        debug_assert!(self.state == State::ObjectBegin || self.state == State::ObjectValue);
        if self.state == State::ObjectValue {
            self.write_bytes(b",");
        }
        let ml = self.multiline();
        self.separator(ml);
        self.write_bytes(b"\"");
        self.write_bytes(name.as_bytes());
        self.write_bytes(b"\":");
        self.state = State::ObjectName;
    }

    pub fn begin_object(&mut self, name: Option<&str>, multiline: bool) {
        self.append_name(name);
        self.begin_value(true);
        self.write_bytes(b"{");
        self.scope_stack.push(Scope::Object);
        self.newline_stack.push(multiline);
        self.state = State::ObjectBegin;
    }

    pub fn end_object(&mut self) {
        debug_assert_eq!(self.scope(), Scope::Object);
        debug_assert!(self.state == State::ObjectBegin || self.state == State::ObjectValue);
        let empty = self.state == State::ObjectBegin;
        let was_multiline = self.multiline();
        self.pop_scope();
        if !empty {
            self.separator(was_multiline);
        }
        self.write_bytes(b"}");
    }

    pub fn begin_array(&mut self, name: Option<&str>, multiline: bool) {
        self.append_name(name);
        self.begin_value(true);
        self.write_bytes(b"[");
        self.scope_stack.push(Scope::Array);
        self.newline_stack.push(multiline);
        self.state = State::ArrayBegin;
    }

    pub fn end_array(&mut self) {
        debug_assert_eq!(self.scope(), Scope::Array);
        debug_assert!(self.state == State::ArrayBegin || self.state == State::ArrayValue);
        let empty = self.state == State::ArrayBegin;
        let was_multiline = self.multiline();
        self.pop_scope();
        if !empty {
            self.separator(was_multiline);
        }
        self.write_bytes(b"]");
    }

    /// Appends a JSON-escaped string matching `SkJSONWriter::appendString(const char*, size_t)`.
    pub fn append_string_bytes(&mut self, value: &[u8]) {
        self.begin_value(false);
        self.write_bytes(b"\"");
        let mut pos = 0usize;
        while pos < value.len() {
            let (u, consumed) = next_utf8(&value[pos..]);
            match u {
                0x22 /* '"' */ => {
                    self.write_bytes(b"\\\"");
                    pos += consumed;
                }
                0x5C /* '\\' */ => {
                    self.write_bytes(b"\\\\");
                    pos += consumed;
                }
                0x08 /* '\b' */ => {
                    self.write_bytes(b"\\b");
                    pos += consumed;
                }
                0x0C /* '\f' */ => {
                    self.write_bytes(b"\\f");
                    pos += consumed;
                }
                0x0A /* '\n' */ => {
                    self.write_bytes(b"\\n");
                    pos += consumed;
                }
                0x0D /* '\r' */ => {
                    self.write_bytes(b"\\r");
                    pos += consumed;
                }
                0x09 /* '\t' */ => {
                    self.write_bytes(b"\\t");
                    pos += consumed;
                }
                _ if u < 0 => {
                    let b = value[pos] as u32;
                    let mut esc = String::with_capacity(6);
                    let _ = write!(&mut esc, "\\u{b:04X}");
                    self.write_bytes(esc.as_bytes());
                    pos += 1;
                }
                _ if u < 0x20 => {
                    let mut esc = String::with_capacity(6);
                    let _ = write!(&mut esc, "\\u{:04X}", u as u32);
                    self.write_bytes(esc.as_bytes());
                    pos += consumed;
                }
                _ => {
                    self.write_bytes(&value[pos..pos + consumed]);
                    pos += consumed;
                }
            }
        }
        self.write_bytes(b"\"");
    }

    pub fn append_string(&mut self, value: &str) {
        self.append_string_bytes(value.as_bytes());
    }

    pub fn append_bool(&mut self, value: bool) {
        self.begin_value(false);
        self.write_bytes(if value { b"true" } else { b"false" });
    }

    pub fn append_s32(&mut self, value: i32) {
        self.begin_value(false);
        let s = value.to_string();
        self.write_bytes(s.as_bytes());
    }

    pub fn append_s64(&mut self, value: i64) {
        self.begin_value(false);
        let s = format_s64(value);
        self.write_bytes(s.as_bytes());
    }

    pub fn append_u32(&mut self, value: u32) {
        self.begin_value(false);
        let s = value.to_string();
        self.write_bytes(s.as_bytes());
    }

    pub fn append_u64(&mut self, value: u64) {
        self.begin_value(false);
        let s = format_u64(value);
        self.write_bytes(s.as_bytes());
    }

    pub fn append_hex_u32(&mut self, value: u32) {
        self.begin_value(false);
        let s = format_hex_u32(value);
        self.write_bytes(s.as_bytes());
    }

    pub fn append_hex_u64(&mut self, value: u64) {
        self.begin_value(false);
        let s = format_hex_u64(value);
        self.write_bytes(s.as_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_helpers() {
        assert_eq!(format_s64(0), "0");
        assert_eq!(format_s64(i64::MIN), "-9223372036854775808");
        assert_eq!(format_s64(i64::MAX), "9223372036854775807");
        assert_eq!(format_u64(0), "0");
        assert_eq!(format_u64(u64::MAX), "18446744073709551615");
        assert_eq!(format_hex_u64(0), "\"0x0\"");
        assert_eq!(format_hex_u64(0xdeadbeef12345678), "\"0xdeadbeef12345678\"");
    }

    #[test]
    fn test_json_writer_fast_and_pretty() {
        let mut w = JsonWriter::new(JsonMode::Fast);
        w.begin_object(None, true);
        w.append_name(Some("a"));
        w.append_s64(-42);
        w.append_name(Some("b"));
        w.append_u64(100);
        w.append_name(Some("h"));
        w.append_hex_u64(0x1a2b);
        w.begin_array(Some("arr"), false);
        w.append_bool(true);
        w.append_bool(false);
        w.append_string("hi\"\\\n\t\x01");
        w.end_array();
        w.end_object();
        assert_eq!(
            w.as_str().unwrap(),
            r#"{"a":-42,"b":100,"h":"0x1a2b","arr":[true,false,"hi\"\\\n\t\u0001"]}"#
        );

        let mut wp = JsonWriter::new(JsonMode::Pretty);
        wp.begin_object(None, true);
        wp.begin_array(Some("x"), false);
        wp.append_s32(1);
        wp.append_s32(2);
        wp.end_array();
        wp.end_object();
        assert_eq!(wp.as_str().unwrap(), "{\n   \"x\": [ 1, 2 ]\n}");
    }

    #[test]
    fn test_json_writer_invalid_utf8_escaping() {
        let mut w = JsonWriter::new(JsonMode::Fast);
        w.begin_array(None, true);
        w.append_string_bytes(&[b'A', 0xFF, b'B']);
        w.end_array();
        assert_eq!(w.as_str().unwrap(), r#"["A\u00FFB"]"#);
    }
}
