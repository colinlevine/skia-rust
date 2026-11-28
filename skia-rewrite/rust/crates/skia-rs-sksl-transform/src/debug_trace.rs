//! Complete safe Rust implementation of `SkSLDebugTracePriv` (`SkSLDebugTracePriv.cpp`),
//! `SkSLTraceHook` / `Tracer` (`SkSLTraceHook.cpp`), and SkSL debug trace JSON
//! serialization/deserialization (`version = "20220209"`).

use std::fmt::Write as _;

use crate::types::{NumberKind, TraceInfo, TraceOp};

pub const TRACE_JSON_VERSION: &str = "20220209";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDebugInfo {
    pub name: String,
    pub columns: u8,
    pub rows: u8,
    pub component_index: u8,
    pub group_index: i32,
    pub number_kind: i8,
    pub line: i32,
    pub fn_return_value: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionDebugInfo {
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugTraceData {
    pub source: Vec<String>,
    pub slots: Vec<SlotDebugInfo>,
    pub functions: Vec<FunctionDebugInfo>,
    pub trace: Vec<TraceInfo>,
}

// ============================================================================
// Slot formatting & bit interpretation (matches SkSLDebugTracePriv.cpp)
// ============================================================================

/// Returns a slot's component as a variable-name suffix, e.g. `""`, `".x"`, or `"[2][2]"`.
/// Matches `DebugTracePriv::getSlotComponentSuffix`.
pub fn get_slot_component_suffix(columns: u8, rows: u8, component_index: u8) -> String {
    if rows > 1 {
        format!("[{}][{}]", component_index / rows, component_index % rows)
    } else if columns > 1 {
        match component_index {
            0 => ".x".to_string(),
            1 => ".y".to_string(),
            2 => ".z".to_string(),
            3 => ".w".to_string(),
            _ => "[???]".to_string(),
        }
    } else {
        String::new()
    }
}

/// Bit-casts a 32-bit slot value into `f64`, honoring the slot's `NumberKind`.
/// Matches `DebugTracePriv::interpretValueBits`.
#[inline]
pub fn interpret_value_bits(number_kind: i8, value_bits: i32) -> f64 {
    match NumberKind::from_i8(number_kind) {
        NumberKind::Unsigned => (value_bits as u32) as f64,
        NumberKind::Float => f32::from_bits(value_bits as u32) as f64,
        _ => value_bits as f64,
    }
}

/// Formats `f64` identically to C `snprintf(buf, 32, "%.8g", value)`.
pub fn format_g8(value: f64) -> String {
    let neg = value.is_sign_negative();
    if value.is_nan() {
        return if neg {
            "-nan".to_string()
        } else {
            "nan".to_string()
        };
    }
    if value.is_infinite() {
        return if neg {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let abs = value.abs();
    if abs == 0.0 {
        return if neg {
            "-0".to_string()
        } else {
            "0".to_string()
        };
    }

    // Rust's `{:.7e}` uses exact shortest/round-half-to-even decimal conversion
    // to 8 significant digits (`d.ddddddd e X`), matching IEEE-754 / C printf `%.8g`.
    let sci = format!("{:.7e}", abs);
    let (mantissa, exp_str) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp_str.parse().unwrap_or(0);

    let mut digits = [b'0'; 8];
    let mut di = 0usize;
    for &b in mantissa.as_bytes() {
        if b != b'.' && di < 8 {
            digits[di] = b;
            di += 1;
        }
    }

    let mut out = String::with_capacity(24);
    if neg {
        out.push('-');
    }

    if !(-4..8).contains(&exp) {
        // Scientific notation: `d[.ddddddd]e[+-]XX`
        out.push(digits[0] as char);
        let mut last = 7usize;
        while last > 0 && digits[last] == b'0' {
            last -= 1;
        }
        if last > 0 {
            out.push('.');
            for &d in &digits[1..=last] {
                out.push(d as char);
            }
        }
        out.push('e');
        if exp >= 0 {
            out.push('+');
        } else {
            out.push('-');
        }
        let abs_exp = exp.unsigned_abs();
        let _ = write!(out, "{:02}", abs_exp);
    } else if exp < 0 {
        // Fixed notation < 1: `0.000...digits` with trailing zeros stripped
        out.push_str("0.");
        let leading_zeros = (-exp - 1) as usize;
        for _ in 0..leading_zeros {
            out.push('0');
        }
        let mut last = 7usize;
        while last > 0 && digits[last] == b'0' {
            last -= 1;
        }
        for &d in &digits[0..=last] {
            out.push(d as char);
        }
    } else {
        // Fixed notation >= 1: `int_digits[.frac_digits]` with trailing fractional zeros stripped
        let int_len = (exp + 1) as usize;
        for &d in &digits[0..int_len] {
            out.push(d as char);
        }
        if int_len < 8 {
            let mut last = 7usize;
            while last >= int_len && digits[last] == b'0' {
                if last == 0 {
                    break;
                }
                last -= 1;
            }
            if last >= int_len && digits[last] != b'0' {
                out.push('.');
                for &d in &digits[int_len..=last] {
                    out.push(d as char);
                }
            }
        }
    }

    out
}

/// Converts a numeric value into text based on the slot's `NumberKind`.
/// Matches `DebugTracePriv::slotValueToString`.
pub fn slot_value_to_string(number_kind: i8, value: f64) -> String {
    match NumberKind::from_i8(number_kind) {
        NumberKind::Boolean => {
            if value != 0.0 {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        _ => format_g8(value),
    }
}

/// Bit-casts a slot's value and converts it to text.
/// Matches `DebugTracePriv::getSlotValue`.
pub fn get_slot_value(number_kind: i8, value_bits: i32) -> String {
    slot_value_to_string(number_kind, interpret_value_bits(number_kind, value_bits))
}

/// Splits source text on `'\n'` identically to `DebugTracePriv::setSource`
/// (`while (stream.good()) { getline(stream, line, '\n'); }`).
pub fn split_source_lines(source: &str) -> Vec<String> {
    source.split('\n').map(|s| s.to_string()).collect()
}

/// Generates a human-readable dump of the debug trace.
/// Matches `DebugTracePriv::dump(SkWStream*)` byte-for-byte.
pub fn dump_trace(
    slots: &[SlotDebugInfo],
    funcs: &[FunctionDebugInfo],
    trace: &[TraceInfo],
) -> String {
    let mut out = String::new();

    for (index, info) in slots.iter().enumerate() {
        let type_str = match NumberKind::from_i8(info.number_kind) {
            NumberKind::Float => "float",
            NumberKind::Signed => "int",
            NumberKind::Unsigned => "uint",
            NumberKind::Boolean => "bool",
            NumberKind::Nonnumeric => "???",
        };
        let _ = write!(out, "${} = {} ({}", index, info.name, type_str);
        let total = (info.rows as u32) * (info.columns as u32);
        if total > 1 {
            let _ = write!(out, "{}", info.columns);
            if info.rows != 1 {
                let _ = write!(out, "x{}", info.rows);
            }
            let _ = write!(out, " : slot {}/{}", (info.component_index as u32) + 1, total);
        }
        let _ = writeln!(out, ", L{})", info.line);
    }

    for (index, info) in funcs.iter().enumerate() {
        let _ = writeln!(out, "F{} = {}", index, info.name);
    }

    out.push('\n');

    if !trace.is_empty() {
        let mut indent = String::new();
        for trace_info in trace {
            let data0 = trace_info.data[0];
            let data1 = trace_info.data[1];
            match TraceOp::from_i32(trace_info.op) {
                Some(TraceOp::Line) => {
                    let _ = write!(out, "{}line {}", indent, data0);
                }
                Some(TraceOp::Var) => {
                    if let Some(slot) = slots.get(data0 as usize) {
                        let suffix =
                            get_slot_component_suffix(slot.columns, slot.rows, slot.component_index);
                        let val = get_slot_value(slot.number_kind, data1);
                        let _ = write!(out, "{}{}{} = {}", indent, slot.name, suffix, val);
                    }
                }
                Some(TraceOp::Enter) => {
                    let fname = funcs
                        .get(data0 as usize)
                        .map(|f| f.name.as_str())
                        .unwrap_or("");
                    let _ = write!(out, "{}enter {}", indent, fname);
                    indent.push_str("  ");
                }
                Some(TraceOp::Exit) => {
                    indent.truncate(indent.len().saturating_sub(2));
                    let fname = funcs
                        .get(data0 as usize)
                        .map(|f| f.name.as_str())
                        .unwrap_or("");
                    let _ = write!(out, "{}exit {}", indent, fname);
                }
                Some(TraceOp::Scope) => {
                    if data0 < 0 {
                        let shrink = (-data0) as usize;
                        indent.truncate(indent.len().saturating_sub(shrink));
                    }
                    let sign = if data0 >= 0 { "+" } else { "" };
                    let _ = write!(out, "{}scope {}{}", indent, sign, data0);
                    if data0 > 0 {
                        for _ in 0..(data0 as usize) {
                            indent.push(' ');
                        }
                    }
                }
                None => {}
            }
            out.push('\n');
        }
    }

    out
}

// ============================================================================
// Tracer op builders (matches SkSLTraceHook.cpp)
// ============================================================================

#[inline]
pub const fn make_line_op(line_num: i32) -> TraceInfo {
    TraceInfo::new(TraceOp::Line, line_num, 0)
}

#[inline]
pub const fn make_var_op(slot: i32, val: i32) -> TraceInfo {
    TraceInfo::new(TraceOp::Var, slot, val)
}

#[inline]
pub const fn make_enter_op(fn_idx: i32) -> TraceInfo {
    TraceInfo::new(TraceOp::Enter, fn_idx, 0)
}

#[inline]
pub const fn make_exit_op(fn_idx: i32) -> TraceInfo {
    TraceInfo::new(TraceOp::Exit, fn_idx, 0)
}

#[inline]
pub const fn make_scope_op(delta: i32) -> TraceInfo {
    TraceInfo::new(TraceOp::Scope, delta, 0)
}

// ============================================================================
// JSON serialization & deserialization (matches SkSLTraceUtils / SkSLDebugTraceTest)
// ============================================================================

fn write_json_escaped_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Serializes `DebugTraceData` to Skia's compact JSON trace format (`version = "20220209"`).
pub fn write_trace_json(src: &DebugTraceData) -> String {
    let mut out = String::new();
    out.push_str("{\"version\":");
    write_json_escaped_string(&mut out, TRACE_JSON_VERSION);

    out.push_str(",\"source\":[");
    for (i, line) in src.source.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_json_escaped_string(&mut out, line);
    }
    out.push_str("],\"slots\":[");

    for (i, info) in src.slots.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        write_json_escaped_string(&mut out, &info.name);
        let _ = write!(
            out,
            ",\"columns\":{},\"rows\":{},\"index\":{}",
            info.columns, info.rows, info.component_index
        );
        if info.group_index != info.component_index as i32 {
            let _ = write!(out, ",\"groupIdx\":{}", info.group_index);
        }
        let _ = write!(out, ",\"kind\":{},\"line\":{}", info.number_kind, info.line);
        if info.fn_return_value >= 0 {
            let _ = write!(out, ",\"retval\":{}", info.fn_return_value);
        }
        out.push('}');
    }

    out.push_str("],\"functions\":[");
    for (i, func) in src.functions.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"name\":");
        write_json_escaped_string(&mut out, &func.name);
        out.push('}');
    }

    out.push_str("],\"trace\":[");
    for (i, t) in src.trace.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{}", t.op);
        let mut last_idx: isize = 1;
        while last_idx >= 0 && t.data[last_idx as usize] == 0 {
            last_idx -= 1;
        }
        for data_idx in 0..=last_idx {
            let _ = write!(out, ",{}", t.data[data_idx as usize]);
        }
        out.push(']');
    }

    out.push_str("]}");
    out
}

#[derive(Debug)]
#[allow(dead_code)]
enum JsonVal {
    Object(Vec<(String, JsonVal)>),
    Array(Vec<JsonVal>),
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
}

impl JsonVal {
    fn as_object(&self) -> Option<&[(String, JsonVal)]> {
        match self {
            JsonVal::Object(v) => Some(v),
            _ => None,
        }
    }
    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Array(v) => Some(v),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_num(&self) -> Option<f64> {
        match self {
            JsonVal::Num(n) => Some(*n),
            _ => None,
        }
    }
}

fn obj_get<'a>(fields: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    fields.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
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

    fn parse_value(&mut self) -> Option<JsonVal> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonVal::Str),
            b't' => self.consume_literal(b"true", JsonVal::Bool(true)),
            b'f' => self.consume_literal(b"false", JsonVal::Bool(false)),
            b'n' => self.consume_literal(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(JsonVal::Num),
            _ => None,
        }
    }

    fn consume_literal(&mut self, lit: &[u8], val: JsonVal) -> Option<JsonVal> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Some(val)
        } else {
            None
        }
    }

    fn parse_object(&mut self) -> Option<JsonVal> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut fields = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonVal::Object(fields));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return None;
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value()?;
            fields.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonVal::Object(fields));
                }
                _ => return None,
            }
        }
    }

    fn parse_array(&mut self) -> Option<JsonVal> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(JsonVal::Array(items));
        }
        loop {
            let val = self.parse_value()?;
            items.push(val);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(JsonVal::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let s = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).ok()?;
        self.pos += 4;
        u16::from_str_radix(s, 16).ok()
    }

    fn parse_string(&mut self) -> Option<String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return None;
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return None;
                            }
                            let cp = 0x10000
                                + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                            out.push(char::from_u32(cp)?);
                        } else {
                            out.push(char::from_u32(code as u32)?);
                        }
                    }
                    _ => return None,
                }
            } else {
                let rest = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = rest.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_number(&mut self) -> Option<f64> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => self.pos += 1,
            b'1'..=b'9' => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return None;
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let num_str = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        num_str.parse::<f64>().ok()
    }
}

/// Parses Skia's JSON debug trace format into `DebugTraceData`.
/// Matches `SkSLTraceUtils::ReadTrace` byte-for-byte.
pub fn read_trace_json(input: &str) -> Option<DebugTraceData> {
    let mut parser = JsonParser::new(input);
    let root_val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return None;
    }
    let root = root_val.as_object()?;

    let version = obj_get(root, "version")?.as_str()?;
    if version != TRACE_JSON_VERSION {
        return None;
    }

    let source_arr = obj_get(root, "source")?.as_array()?;
    let mut dst = DebugTraceData::default();
    for line_val in source_arr {
        dst.source.push(line_val.as_str()?.to_string());
    }

    let slots_arr = obj_get(root, "slots")?.as_array()?;
    for elem in slots_arr {
        let obj = elem.as_object()?;
        let name = obj_get(obj, "name")?.as_str()?.to_string();
        let columns = obj_get(obj, "columns")?.as_num()? as u8;
        let rows = obj_get(obj, "rows")?.as_num()? as u8;
        let component_index = obj_get(obj, "index")?.as_num()? as u8;
        let group_index = match obj_get(obj, "groupIdx") {
            Some(v) => v.as_num()? as i32,
            None => component_index as i32,
        };
        let number_kind = (obj_get(obj, "kind")?.as_num()? as i32) as i8;
        let line = obj_get(obj, "line")?.as_num()? as i32;
        let fn_return_value = match obj_get(obj, "retval") {
            Some(v) => v.as_num()? as i32,
            None => -1,
        };
        dst.slots.push(SlotDebugInfo {
            name,
            columns,
            rows,
            component_index,
            group_index,
            number_kind,
            line,
            fn_return_value,
        });
    }

    let funcs_arr = obj_get(root, "functions")?.as_array()?;
    for elem in funcs_arr {
        let obj = elem.as_object()?;
        let name = obj_get(obj, "name")?.as_str()?.to_string();
        dst.functions.push(FunctionDebugInfo { name });
    }

    let trace_arr = obj_get(root, "trace")?.as_array()?;
    dst.trace.reserve(trace_arr.len());
    for elem in trace_arr {
        let arr = elem.as_array()?;
        if arr.is_empty() || arr.len() > 3 {
            return None;
        }
        let op = arr[0].as_num()? as i32;
        let mut data = [0i32; 2];
        for (i, item) in arr.iter().skip(1).enumerate() {
            data[i] = item.as_num()? as i32;
        }
        dst.trace.push(TraceInfo { op, data });
    }

    Some(dst)
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_g8_matches_c_snprintf() {
        let cases = [
            (0.0, "0"),
            (-0.0, "-0"),
            (1.0, "1"),
            (-1.0, "-1"),
            (0.5, "0.5"),
            (4.0, "4"),
            (123.0, "123"),
            (12345678.0, "12345678"),
            (123456789.0, "1.2345679e+08"),
            (99999999.0, "99999999"),
            (99999999.9, "1e+08"),
            (100000000.0, "1e+08"),
            (0.0001, "0.0001"),
            (9.9999999e-05, "9.9999999e-05"),
            (9.99999999e-05, "0.0001"),
            (1e-05, "1e-05"),
            (3.141592653589793, "3.1415927"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
            (-f64::NAN, "-nan"),
            (1e-100, "1e-100"),
            (1e100, "1e+100"),
            (2147483647.0, "2.1474836e+09"),
            (4294967295.0, "4.2949673e+09"),
            (-2147483648.0, "-2.1474836e+09"),
        ];
        for (val, expected) in cases {
            assert_eq!(format_g8(val), expected, "failed for {val:?}");
        }
    }

    #[test]
    fn test_slot_component_suffix() {
        assert_eq!(get_slot_component_suffix(1, 1, 0), "");
        assert_eq!(get_slot_component_suffix(4, 1, 0), ".x");
        assert_eq!(get_slot_component_suffix(4, 1, 1), ".y");
        assert_eq!(get_slot_component_suffix(4, 1, 2), ".z");
        assert_eq!(get_slot_component_suffix(4, 1, 3), ".w");
        assert_eq!(get_slot_component_suffix(4, 1, 4), "[???]");
        assert_eq!(get_slot_component_suffix(4, 4, 0), "[0][0]");
        assert_eq!(get_slot_component_suffix(4, 4, 5), "[1][1]");
        assert_eq!(get_slot_component_suffix(4, 4, 15), "[3][3]");
    }

    #[test]
    fn test_json_roundtrip_exact_skia_test() {
        let trace = DebugTraceData {
            source: vec![
                "\t// first line".to_string(),
                "// \"second line\"".to_string(),
                "//\\\\//\\\\ third line".to_string(),
            ],
            slots: vec![
                SlotDebugInfo {
                    name: "SkSL_DebugTrace".to_string(),
                    columns: 1,
                    rows: 2,
                    component_index: 3,
                    group_index: 4,
                    number_kind: 5,
                    line: 6,
                    fn_return_value: -1,
                },
                SlotDebugInfo {
                    name: "Unit_Test".to_string(),
                    columns: 6,
                    rows: 7,
                    component_index: 8,
                    group_index: 8,
                    number_kind: 10,
                    line: 11,
                    fn_return_value: 12,
                },
            ],
            functions: vec![FunctionDebugInfo {
                name: "void testFunc();".to_string(),
            }],
            trace: vec![
                make_enter_op(0),
                make_line_op(5),
                make_var_op(10, 15),
                make_exit_op(20),
            ],
        };

        let expected_exact = "{\"version\":\"20220209\",\"source\":[\"\\t// first line\",\"// \\\"second line\\\"\",\"//\\\\\\\\//\\\\\\\\ third line\"],\"slots\":[{\"name\":\"SkSL_DebugTrace\",\"columns\":1,\"rows\":2,\"index\":3,\"groupIdx\":4,\"kind\":5,\"line\":6},{\"name\":\"Unit_Test\",\"columns\":6,\"rows\":7,\"index\":8,\"kind\":10,\"line\":11,\"retval\":12}],\"functions\":[{\"name\":\"void testFunc();\"}],\"trace\":[[2],[0,5],[1,10,15],[3,20]]}";

        let written = write_trace_json(&trace);
        assert_eq!(written, expected_exact);

        let parsed = read_trace_json(&written).expect("valid JSON trace");
        assert_eq!(parsed, trace);
    }

    #[test]
    fn test_dump_trace_formatting() {
        let slots = vec![
            SlotDebugInfo {
                name: "a".to_string(),
                columns: 1,
                rows: 1,
                component_index: 0,
                group_index: 0,
                number_kind: NumberKind::Signed as i8,
                line: 3,
                fn_return_value: -1,
            },
            SlotDebugInfo {
                name: "v".to_string(),
                columns: 2,
                rows: 1,
                component_index: 1,
                group_index: 1,
                number_kind: NumberKind::Float as i8,
                line: 4,
                fn_return_value: -1,
            },
        ];
        let funcs = vec![FunctionDebugInfo {
            name: "half4 main(float2 xy)".to_string(),
        }];
        let trace = vec![
            make_enter_op(0),
            make_scope_op(1),
            make_line_op(3),
            make_var_op(0, 42),
            make_var_op(1, 0.5f32.to_bits() as i32),
            make_scope_op(-1),
            make_exit_op(0),
        ];

        let dumped = dump_trace(&slots, &funcs, &trace);
        let expected = concat!(
            "$0 = a (int, L3)\n",
            "$1 = v (float2 : slot 2/2, L4)\n",
            "F0 = half4 main(float2 xy)\n",
            "\n",
            "enter half4 main(float2 xy)\n",
            "  scope +1\n",
            "   line 3\n",
            "   a = 42\n",
            "   v.y = 0.5\n",
            "  scope -1\n",
            "exit half4 main(float2 xy)\n",
        );
        assert_eq!(dumped, expected);
    }

    #[test]
    fn test_split_source_lines() {
        assert_eq!(split_source_lines(""), vec![""]);
        assert_eq!(split_source_lines("One"), vec!["One"]);
        assert_eq!(split_source_lines("One\n"), vec!["One", ""]);
        assert_eq!(
            split_source_lines("a\n\tb\n\tc"),
            vec!["a", "\tb", "\tc"]
        );
    }

    #[test]
    fn test_json_rejects_wrong_version_and_malformed() {
        assert!(read_trace_json("").is_none());
        assert!(read_trace_json("{}").is_none());
        assert!(read_trace_json(r#"{"version":"19990101","source":[],"slots":[],"functions":[],"trace":[]}"#).is_none());
        assert!(read_trace_json(r#"{"version":"20220209","source":[],"slots":[],"functions":[],"trace":[[0,1,2,3]]}"#).is_none());
    }
}
