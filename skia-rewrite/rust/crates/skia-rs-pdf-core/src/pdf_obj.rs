//! Safe Rust PDF object graph and bit-exact serializer matching
//! `src/pdf/SkPDFTypes.cpp` (`SkPDFUnion`, `SkPDFArray`, `SkPDFOptionalArray`,
//! `SkPDFDict`, `SkPDFUtils::RectToArray`, `MatrixToArray`, `PopulateTilingPatternDict`).

use crate::{types, utils};

/// A PDF Name key or value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfName {
    /// Static/known-valid PDF Name (emitted as `/<name>` without escaping, matching
    /// `SkPDFUnion::Name(const char*)`).
    Static(&'static str),
    /// Arbitrary byte slice (emitted as `/` + `types::write_name_escaped`, matching
    /// `SkPDFUnion::Name(SkString)`).
    Escaped(Vec<u8>),
}

impl PdfName {
    #[inline]
    pub fn emit(&self, out: &mut Vec<u8>) {
        out.push(b'/');
        match self {
            PdfName::Static(s) => out.extend_from_slice(s.as_bytes()),
            PdfName::Escaped(bytes) => types::write_name_escaped(out, bytes),
        }
    }
}

/// A PDF value matching `SkPDFUnion` + compound `SkPDFObject`s.
#[derive(Debug, Clone)]
pub enum PdfVal {
    Int(i32),
    ColorComponent(u8),
    ColorComponentF(f32),
    Bool(bool),
    Scalar(f32),
    Name(PdfName),
    ByteString(Vec<u8>),
    TextString(Vec<u8>),
    Ref(i32),
    Array(PdfArray),
    OptionalArray(PdfArray),
    Dict(PdfDict),
    /// Pre-serialized PDF object bytes emitted verbatim.
    Raw(Vec<u8>),
}

impl PdfVal {
    pub fn emit(&self, out: &mut Vec<u8>) {
        match self {
            PdfVal::Int(v) => types::write_int(out, *v),
            PdfVal::ColorComponent(v) => types::write_color_component(out, *v),
            PdfVal::ColorComponentF(v) => types::write_color_component_f(out, *v),
            PdfVal::Bool(v) => types::write_bool(out, *v),
            PdfVal::Scalar(v) => types::write_scalar(out, *v),
            PdfVal::Name(n) => n.emit(out),
            PdfVal::ByteString(b) => types::write_byte_string(out, b),
            PdfVal::TextString(b) => {
                let _ = types::write_text_string(out, b);
            }
            PdfVal::Ref(r) => types::write_indirect_ref(out, *r),
            PdfVal::Array(a) => a.emit(out),
            PdfVal::OptionalArray(a) => a.emit_optional(out),
            PdfVal::Dict(d) => d.emit(out),
            PdfVal::Raw(raw) => out.extend_from_slice(raw),
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.emit(&mut out);
        out
    }
}

/// A PDF array (`[v0 v1 ...]`) matching `SkPDFArray` / `SkPDFOptionalArray`.
#[derive(Debug, Clone, Default)]
pub struct PdfArray {
    values: Vec<PdfVal>,
}

impl PdfArray {
    pub fn new() -> Self {
        Self { values: Vec::new() }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            values: Vec::with_capacity(cap),
        }
    }

    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn push(&mut self, val: PdfVal) {
        self.values.push(val);
    }

    pub fn push_int(&mut self, v: i32) {
        self.values.push(PdfVal::Int(v));
    }

    pub fn push_bool(&mut self, v: bool) {
        self.values.push(PdfVal::Bool(v));
    }

    pub fn push_scalar(&mut self, v: f32) {
        self.values.push(PdfVal::Scalar(v));
    }

    pub fn push_color_component(&mut self, v: u8) {
        self.values.push(PdfVal::ColorComponent(v));
    }

    pub fn push_color_component_f(&mut self, v: f32) {
        self.values.push(PdfVal::ColorComponentF(v));
    }

    /// Matches `SkPDFArray::appendName(const char[])` / `appendName(SkString)`.
    pub fn push_name_escaped(&mut self, bytes: &[u8]) {
        self.values.push(PdfVal::Name(PdfName::Escaped(bytes.to_vec())));
    }

    pub fn push_name_static(&mut self, s: &'static str) {
        self.values.push(PdfVal::Name(PdfName::Static(s)));
    }

    pub fn push_byte_string(&mut self, bytes: &[u8]) {
        self.values.push(PdfVal::ByteString(bytes.to_vec()));
    }

    pub fn push_text_string(&mut self, bytes: &[u8]) {
        self.values.push(PdfVal::TextString(bytes.to_vec()));
    }

    pub fn push_ref(&mut self, obj_num: i32) {
        self.values.push(PdfVal::Ref(obj_num));
    }

    pub fn push_dict(&mut self, dict: PdfDict) {
        self.values.push(PdfVal::Dict(dict));
    }

    pub fn push_array(&mut self, arr: PdfArray) {
        self.values.push(PdfVal::Array(arr));
    }

    pub fn emit(&self, out: &mut Vec<u8>) {
        out.push(b'[');
        for (i, v) in self.values.iter().enumerate() {
            v.emit(out);
            if i + 1 < self.values.len() {
                out.push(b' ');
            }
        }
        out.push(b']');
    }

    pub fn emit_optional(&self, out: &mut Vec<u8>) {
        if self.values.len() == 1 {
            self.values[0].emit(out);
        } else {
            self.emit(out);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.values.len() * 8 + 2);
        self.emit(&mut out);
        out
    }
}

/// A PDF dictionary (`<</K1 V1\n/K2 V2>>`) matching `SkPDFDict`.
#[derive(Debug, Clone, Default)]
pub struct PdfDict {
    records: Vec<(PdfName, PdfVal)>,
}

impl PdfDict {
    pub fn new() -> Self {
        Self {
            records: Vec::new(),
        }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            records: Vec::with_capacity(cap),
        }
    }

    pub fn with_type(type_name: &'static str) -> Self {
        let mut d = Self::new();
        d.insert_name("Type", type_name);
        d
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn insert(&mut self, key: &'static str, val: PdfVal) {
        self.records.push((PdfName::Static(key), val));
    }

    pub fn insert_escaped_key(&mut self, key: &[u8], val: PdfVal) {
        self.records.push((PdfName::Escaped(key.to_vec()), val));
    }

    pub fn insert_int(&mut self, key: &'static str, v: i32) {
        self.insert(key, PdfVal::Int(v));
    }

    pub fn insert_bool(&mut self, key: &'static str, v: bool) {
        self.insert(key, PdfVal::Bool(v));
    }

    pub fn insert_scalar(&mut self, key: &'static str, v: f32) {
        self.insert(key, PdfVal::Scalar(v));
    }

    pub fn insert_color_component_f(&mut self, key: &'static str, v: f32) {
        self.insert(key, PdfVal::ColorComponentF(v));
    }

    pub fn insert_name(&mut self, key: &'static str, name: &'static str) {
        self.insert(key, PdfVal::Name(PdfName::Static(name)));
    }

    pub fn insert_name_escaped(&mut self, key: &'static str, name: &[u8]) {
        self.insert(key, PdfVal::Name(PdfName::Escaped(name.to_vec())));
    }

    pub fn insert_byte_string(&mut self, key: &'static str, bytes: &[u8]) {
        self.insert(key, PdfVal::ByteString(bytes.to_vec()));
    }

    pub fn insert_text_string(&mut self, key: &'static str, bytes: &[u8]) {
        self.insert(key, PdfVal::TextString(bytes.to_vec()));
    }

    pub fn insert_ref(&mut self, key: &'static str, obj_num: i32) {
        self.insert(key, PdfVal::Ref(obj_num));
    }

    pub fn insert_dict(&mut self, key: &'static str, dict: PdfDict) {
        self.insert(key, PdfVal::Dict(dict));
    }

    pub fn insert_array(&mut self, key: &'static str, arr: PdfArray) {
        self.insert(key, PdfVal::Array(arr));
    }

    pub fn insert_optional_array(&mut self, key: &'static str, arr: PdfArray) {
        self.insert(key, PdfVal::OptionalArray(arr));
    }

    pub fn insert_raw(&mut self, key: &'static str, raw: Vec<u8>) {
        self.insert(key, PdfVal::Raw(raw));
    }

    pub fn emit(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"<<");
        for (i, (k, v)) in self.records.iter().enumerate() {
            k.emit(out);
            out.push(b' ');
            v.emit(out);
            if i + 1 < self.records.len() {
                out.push(b'\n');
            }
        }
        out.extend_from_slice(b">>");
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.records.len() * 16 + 4);
        self.emit(&mut out);
        out
    }
}

/// Exact equivalent of `SkPDFUtils::RectToArray`.
pub fn rect_array(left: f32, top: f32, right: f32, bottom: f32) -> PdfArray {
    let mut arr = PdfArray::with_capacity(4);
    arr.push_scalar(left);
    arr.push_scalar(top);
    arr.push_scalar(right);
    arr.push_scalar(bottom);
    arr
}

/// Exact equivalent of `SkPDFUtils::MatrixToArray` for a row-major 3x3 `SkMatrix`.
pub fn matrix_array(m: &[f32; 9]) -> PdfArray {
    let has_persp = m[6] != 0.0 || m[7] != 0.0 || m[8] != 1.0;
    let a = if has_persp {
        [1.0f32, 0.0, 0.0, 1.0, 0.0, 0.0]
    } else {
        [m[0], m[3], m[1], m[4], m[2], m[5]]
    };
    let mut arr = PdfArray::with_capacity(6);
    for v in a {
        arr.push_scalar(v);
    }
    arr
}

/// Exact equivalent of `SkMatrix::isIdentity` on a row-major 3x3 matrix.
#[inline]
pub fn is_identity_matrix(m: &[f32; 9]) -> bool {
    m[0] == 1.0
        && m[1] == 0.0
        && m[2] == 0.0
        && m[3] == 0.0
        && m[4] == 1.0
        && m[5] == 0.0
        && m[6] == 0.0
        && m[7] == 0.0
        && m[8] == 1.0
}

/// Exact equivalent of `SkPDFUtils::PopulateTilingPatternDict`.
pub fn make_tiling_pattern_dict(
    bbox: [f32; 4],
    tile_x: bool,
    tile_y: bool,
    resources_raw: Vec<u8>,
    matrix: &[f32; 9],
) -> PdfDict {
    let mut pattern = PdfDict::with_type("Pattern");
    pattern.insert_int("PatternType", 1);
    pattern.insert_int("PaintType", 1);
    pattern.insert_int("TilingType", 1);
    pattern.insert_array("BBox", rect_array(bbox[0], bbox[1], bbox[2], bbox[3]));
    pattern.insert_scalar("XStep", (bbox[2] - bbox[0]) + if tile_x { 0.0 } else { 2.0 });
    pattern.insert_scalar("YStep", (bbox[3] - bbox[1]) + if tile_y { 0.0 } else { 2.0 });
    pattern.insert_raw("Resources", resources_raw);
    if !is_identity_matrix(matrix) {
        pattern.insert_array("Matrix", matrix_array(matrix));
    }
    pattern
}

/// Serializes a stream dict + ` stream\n` + data + `\nendstream` directly into `out`,
/// appending `/Filter /FlateDecode` (if `flate`) and `/Length <len>` to `dict_bytes`
/// if `dict` is given.
pub fn format_stream_object(
    dict: &mut PdfDict,
    flate: bool,
    payload: &[u8],
    out: &mut Vec<u8>,
) {
    if flate {
        dict.insert_name("Filter", "FlateDecode");
    }
    dict.insert_int("Length", payload.len() as i32);
    dict.emit(out);
    out.extend_from_slice(b" stream\n");
    out.extend_from_slice(payload);
    out.extend_from_slice(b"\nendstream");
}

/// Appends optional `/Filter /FlateDecode` and `/Length <payload_len>` entries to a
/// pre-serialized PDF dictionary byte slice (`<<...>>` or empty slice for an empty dict).
pub fn append_stream_dict_entries(dict_bytes: &[u8], flate: bool, payload_len: usize) -> Vec<u8> {
    let base = if dict_bytes.len() >= 4 && dict_bytes.starts_with(b"<<") && dict_bytes.ends_with(b">>") {
        &dict_bytes[..dict_bytes.len() - 2]
    } else {
        b"<<"
    };
    let mut out = Vec::with_capacity(base.len() + 48);
    out.extend_from_slice(base);
    let mut has_entries = base.len() > 2;
    if flate {
        if has_entries {
            out.push(b'\n');
        }
        out.extend_from_slice(b"/Filter /FlateDecode");
        has_entries = true;
    }
    if has_entries {
        out.push(b'\n');
    }
    out.extend_from_slice(b"/Length ");
    types::write_int(&mut out, payload_len as i32);
    out.extend_from_slice(b">>");
    out
}

/// Convenience helper for scalar formatting inside `pdf_obj` tests/callers.
pub fn write_scalar_direct(v: f32, out: &mut Vec<u8>) {
    utils::append_scalar(v, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dict_and_array_serialization() {
        let mut dict = PdfDict::with_type("DType");
        assert_eq!(dict.to_bytes(), b"<</Type /DType>>");

        let mut arr = PdfArray::new();
        arr.push_int(42);
        arr.push_scalar(0.5);
        arr.push_bool(true);
        arr.push_name_escaped(b"ThisName");
        arr.push_text_string(b"This String");
        arr.push_ref(7);
        assert_eq!(arr.to_bytes(), b"[42 .5 true /ThisName (This String) 7 0 R]");

        dict.insert_array("Arr", arr);
        assert_eq!(
            dict.to_bytes(),
            b"<</Type /DType\n/Arr [42 .5 true /ThisName (This String) 7 0 R]>>"
        );
    }

    #[test]
    fn test_optional_array_single_and_multi() {
        let mut single = PdfArray::new();
        single.push_int(5);
        let mut out = Vec::new();
        single.emit_optional(&mut out);
        assert_eq!(out, b"5");

        single.push_int(6);
        out.clear();
        single.emit_optional(&mut out);
        assert_eq!(out, b"[5 6]");
    }
}
