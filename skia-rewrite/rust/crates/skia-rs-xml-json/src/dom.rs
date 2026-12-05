//! Safe Rust implementation of `SkDOM` (`src/xml/SkDOM.cpp`).
//!
//! Owns the XML DOM tree builder, contiguous NUL-terminated string arena, node/attribute storage,
//! tree traversal, and `SkParse`-compatible attribute parsing (`findS32`, `findScalars`,
//! `findHex`, `findBool`, `findList`, `hasAttr`, `hasS32`, `hasScalar`, `hasHex`, `hasBool`).

/// Matches `SkDOM::Type`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeType {
    Element = 0,
    Text = 1,
}

/// Attribute entry storing offsets and lengths into `XmlDom::strings` (NUL-terminated).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomAttr {
    pub name_offset: usize,
    pub name_len: usize,
    pub value_offset: usize,
    pub value_len: usize,
}

/// Node entry stored in `XmlDom::nodes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DomNode {
    pub name_offset: usize,
    pub name_len: usize,
    pub first_child: Option<u32>,
    pub next_sibling: Option<u32>,
    pub attr_start: u32,
    pub attr_count: u16,
    pub node_type: NodeType,
}

/// Builder receiving SAX events (`start_element`, `end_element`, `on_text`) from `SkXMLParser`
/// (backed by `third_party/expat`) and producing an immutable [`XmlDom`].
#[derive(Debug, Default)]
pub struct XmlDomBuilder {
    nodes: Vec<DomNode>,
    attrs: Vec<DomAttr>,
    strings: Vec<u8>,
    parent_stack: Vec<u32>,
    root: Option<u32>,
}

impl XmlDomBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    fn intern_cstr(&mut self, s: &[u8]) -> (usize, usize) {
        let offset = self.strings.len();
        self.strings.extend_from_slice(s);
        self.strings.push(0);
        (offset, s.len())
    }

    fn append_node(
        &mut self,
        name: &[u8],
        attributes: &[(&[u8], &[u8])],
        node_type: NodeType,
    ) -> u32 {
        let attr_start = self.attrs.len() as u32;
        let attr_count = attributes.len().min(u16::MAX as usize) as u16;
        for &(k, v) in &attributes[..attr_count as usize] {
            let (name_offset, name_len) = self.intern_cstr(k);
            let (value_offset, value_len) = self.intern_cstr(v);
            self.attrs.push(DomAttr {
                name_offset,
                name_len,
                value_offset,
                value_len,
            });
        }

        let (name_offset, name_len) = self.intern_cstr(name);
        let node_idx = self.nodes.len() as u32;

        let next_sibling = if self.root.is_none() {
            self.root = Some(node_idx);
            None
        } else if let Some(&parent_idx) = self.parent_stack.last() {
            // Prepend in reverse order; reversed to document order in `end_element`,
            // matching `SkDOMParser::appendNode` / `onEndElement`.
            let prev_first = self.nodes[parent_idx as usize].first_child;
            self.nodes[parent_idx as usize].first_child = Some(node_idx);
            prev_first
        } else {
            None
        };

        self.nodes.push(DomNode {
            name_offset,
            name_len,
            first_child: None,
            next_sibling,
            attr_start,
            attr_count,
            node_type,
        });

        node_idx
    }

    pub fn start_element(&mut self, elem: &[u8], attributes: &[(&[u8], &[u8])]) {
        let idx = self.append_node(elem, attributes, NodeType::Element);
        self.parent_stack.push(idx);
    }

    pub fn end_element(&mut self) {
        let Some(parent_idx) = self.parent_stack.pop() else {
            return;
        };
        let mut child = self.nodes[parent_idx as usize].first_child;
        let mut prev = None;
        while let Some(c_idx) = child {
            let next = self.nodes[c_idx as usize].next_sibling;
            self.nodes[c_idx as usize].next_sibling = prev;
            prev = Some(c_idx);
            child = next;
        }
        self.nodes[parent_idx as usize].first_child = prev;
    }

    pub fn on_text(&mut self, text: &[u8]) {
        self.append_node(text, &[], NodeType::Text);
    }

    pub fn finish(self) -> XmlDom {
        XmlDom {
            nodes: self.nodes.into_boxed_slice(),
            attrs: self.attrs.into_boxed_slice(),
            strings: self.strings.into_boxed_slice(),
            root: self.root,
        }
    }
}

/// Immutable XML DOM arena owned by `SkDOM`.
///
/// Every string stored in `strings` is NUL-terminated and backed by a fixed heap allocation
/// (`Box<[u8]>`), so string pointers remain valid for the entire lifetime of `XmlDom`.
#[derive(Debug, Clone)]
pub struct XmlDom {
    nodes: Box<[DomNode]>,
    attrs: Box<[DomAttr]>,
    strings: Box<[u8]>,
    root: Option<u32>,
}

impl XmlDom {
    pub fn root(&self) -> Option<u32> {
        self.root
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn nodes(&self) -> &[DomNode] {
        &self.nodes
    }

    pub fn attrs(&self) -> &[DomAttr] {
        &self.attrs
    }

    pub fn strings(&self) -> &[u8] {
        &self.strings
    }

    pub fn node(&self, idx: u32) -> Option<&DomNode> {
        self.nodes.get(idx as usize)
    }

    pub fn get_type(&self, idx: u32) -> Option<NodeType> {
        self.node(idx).map(|n| n.node_type)
    }

    pub fn get_name(&self, idx: u32) -> Option<&[u8]> {
        let n = self.node(idx)?;
        Some(&self.strings[n.name_offset..n.name_offset + n.name_len])
    }

    pub fn get_name_str(&self, idx: u32) -> Option<&str> {
        std::str::from_utf8(self.get_name(idx)?).ok()
    }

    pub fn get_name_offset(&self, idx: u32) -> Option<usize> {
        self.node(idx).map(|n| n.name_offset)
    }

    pub fn get_first_child(&self, idx: u32, elem: Option<&[u8]>) -> Option<u32> {
        let mut child = self.node(idx)?.first_child;
        if let Some(target) = elem {
            while let Some(c_idx) = child {
                if self.get_name(c_idx) == Some(target) {
                    return Some(c_idx);
                }
                child = self.nodes[c_idx as usize].next_sibling;
            }
            None
        } else {
            child
        }
    }

    pub fn get_next_sibling(&self, idx: u32, elem: Option<&[u8]>) -> Option<u32> {
        let mut sibling = self.node(idx)?.next_sibling;
        if let Some(target) = elem {
            while let Some(s_idx) = sibling {
                if self.get_name(s_idx) == Some(target) {
                    return Some(s_idx);
                }
                sibling = self.nodes[s_idx as usize].next_sibling;
            }
            None
        } else {
            sibling
        }
    }

    pub fn count_children(&self, idx: u32, elem: Option<&[u8]>) -> i32 {
        let mut count = 0i32;
        let mut cur = self.get_first_child(idx, elem);
        while let Some(c) = cur {
            count += 1;
            cur = self.get_next_sibling(c, elem);
        }
        count
    }

    pub fn node_attrs(&self, idx: u32) -> &[DomAttr] {
        match self.node(idx) {
            Some(n) => {
                let start = n.attr_start as usize;
                let end = start + n.attr_count as usize;
                &self.attrs[start..end]
            }
            None => &[],
        }
    }

    pub fn attr_name<'a>(&'a self, attr: &DomAttr) -> &'a [u8] {
        &self.strings[attr.name_offset..attr.name_offset + attr.name_len]
    }

    pub fn attr_value<'a>(&'a self, attr: &DomAttr) -> &'a [u8] {
        &self.strings[attr.value_offset..attr.value_offset + attr.value_len]
    }

    /// Finds the attribute value bytes (and its NUL-terminated offset in `strings`).
    pub fn find_attr_with_offset(&self, idx: u32, name: &[u8]) -> Option<(&[u8], usize)> {
        for attr in self.node_attrs(idx) {
            if self.attr_name(attr) == name {
                return Some((self.attr_value(attr), attr.value_offset));
            }
        }
        None
    }

    pub fn find_attr(&self, idx: u32, name: &[u8]) -> Option<&[u8]> {
        self.find_attr_with_offset(idx, name).map(|(v, _)| v)
    }

    pub fn find_s32(&self, idx: u32, name: &[u8]) -> Option<i32> {
        let v = self.find_attr(idx, name)?;
        parse_s32(v).map(|(val, _)| val)
    }

    pub fn find_scalars(&self, idx: u32, name: &[u8], out: &mut [f32]) -> bool {
        let Some(v) = self.find_attr(idx, name) else {
            return false;
        };
        parse_scalars(v, out)
    }

    pub fn find_scalar(&self, idx: u32, name: &[u8]) -> Option<f32> {
        let mut val = [0.0f32; 1];
        if self.find_scalars(idx, name, &mut val) {
            Some(val[0])
        } else {
            None
        }
    }

    pub fn find_hex(&self, idx: u32, name: &[u8]) -> Option<u32> {
        let v = self.find_attr(idx, name)?;
        parse_hex(v).map(|(val, _)| val)
    }

    pub fn find_bool(&self, idx: u32, name: &[u8]) -> Option<bool> {
        let v = self.find_attr(idx, name)?;
        parse_bool(v)
    }

    pub fn find_list(&self, idx: u32, name: &[u8], list: &[u8]) -> i32 {
        match self.find_attr(idx, name) {
            Some(v) => find_in_list(v, list),
            None => -1,
        }
    }

    pub fn has_attr(&self, idx: u32, name: &[u8], value: &[u8]) -> bool {
        self.find_attr(idx, name) == Some(value)
    }

    pub fn has_s32(&self, idx: u32, name: &[u8], target: i32) -> bool {
        self.find_s32(idx, name) == Some(target)
    }

    pub fn has_scalar(&self, idx: u32, name: &[u8], target: f32) -> bool {
        self.find_scalar(idx, name) == Some(target)
    }

    pub fn has_hex(&self, idx: u32, name: &[u8], target: u32) -> bool {
        self.find_hex(idx, name) == Some(target)
    }

    pub fn has_bool(&self, idx: u32, name: &[u8], target: bool) -> bool {
        self.find_bool(idx, name) == Some(target)
    }
}

// ============================================================================
// SkParse-compatible attribute parsers (`src/utils/SkParse.cpp`)
// ============================================================================

#[inline]
fn is_sk_ws(b: u8) -> bool {
    (1..=32).contains(&b)
}

#[inline]
fn is_sk_sep(b: u8) -> bool {
    is_sk_ws(b) || b == b',' || b == b';'
}

#[inline]
fn skip_sk_ws(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() && is_sk_ws(s[i]) {
        i += 1;
    }
    &s[i..]
}

#[inline]
fn skip_sk_sep(s: &[u8]) -> &[u8] {
    let mut i = 0;
    while i < s.len() && is_sk_sep(s[i]) {
        i += 1;
    }
    &s[i..]
}

#[inline]
fn to_hex_digit(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

/// Matches `SkParse::FindS32`. Returns `(value, remaining_bytes)`.
pub fn parse_s32(src: &[u8]) -> Option<(i32, &[u8])> {
    let mut s = skip_sk_ws(src);
    let mut sign: i64 = 1;
    let mut max_abs: i64 = i32::MAX as i64;
    if s.first() == Some(&b'-') {
        sign = -1;
        max_abs = -(i32::MIN as i64);
        s = &s[1..];
    }
    if s.first().is_none_or(|b| !b.is_ascii_digit()) {
        return None;
    }
    let mut n: i64 = 0;
    while let Some(&b) = s.first() {
        if !b.is_ascii_digit() {
            break;
        }
        n = n * 10 + (b - b'0') as i64;
        if n > max_abs {
            return None;
        }
        s = &s[1..];
    }
    Some(((sign * n) as i32, s))
}

/// Matches `SkParse::FindHex`. Returns `(value, remaining_bytes)`.
pub fn parse_hex(src: &[u8]) -> Option<(u32, &[u8])> {
    let mut s = skip_sk_ws(src);
    if s.first().and_then(|&b| to_hex_digit(b)).is_none() {
        return None;
    }
    let mut n: u32 = 0;
    let mut remaining_digits = 8i32;
    while let Some(&b) = s.first() {
        let Some(d) = to_hex_digit(b) else {
            break;
        };
        remaining_digits -= 1;
        if remaining_digits < 0 {
            return None;
        }
        n = (n << 4) | d;
        s = &s[1..];
    }
    if s.is_empty() || is_sk_ws(s[0]) {
        Some((n, s))
    } else {
        None
    }
}

/// Matches `SkParse::FindBool`.
pub fn parse_bool(src: &[u8]) -> Option<bool> {
    match src {
        b"yes" | b"1" | b"true" => Some(true),
        b"no" | b"0" | b"false" => Some(false),
        _ => None,
    }
}

/// Matches `SkParse::FindList`. Returns 0-based comma-separated index or `-1`.
pub fn find_in_list(target: &[u8], list: &[u8]) -> i32 {
    for (idx, entry) in list.split(|&b| b == b',').enumerate() {
        if entry == target {
            return idx as i32;
        }
    }
    -1
}

/// Parses a single C `strtod`-style float prefix (locale-independent) and casts to `f32`,
/// matching `SkParse::FindScalar`.
pub fn parse_scalar(src: &[u8]) -> Option<(f32, &[u8])> {
    let s = skip_sk_ws(src);
    if s.is_empty() {
        return None;
    }

    let mut i = 0usize;
    if s[i] == b'+' || s[i] == b'-' {
        i += 1;
    }
    if i >= s.len() {
        return None;
    }

    // Handle inf/infinity/nan (case-insensitive) like C99 strtod
    let rest_after_sign = &s[i..];
    if rest_after_sign.len() >= 3 {
        let low3 = [
            rest_after_sign[0].to_ascii_lowercase(),
            rest_after_sign[1].to_ascii_lowercase(),
            rest_after_sign[2].to_ascii_lowercase(),
        ];
        if low3 == *b"inf" {
            let neg = s[0] == b'-';
            let mut end = i + 3;
            if rest_after_sign.len() >= 8
                && rest_after_sign[3..8].eq_ignore_ascii_case(b"inity")
            {
                end = i + 8;
            }
            let v = if neg {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            };
            return Some((v, &s[end..]));
        }
        if low3 == *b"nan" {
            let mut end = i + 3;
            if end < s.len() && s[end] == b'(' {
                let mut j = end + 1;
                while j < s.len()
                    && (s[j].is_ascii_alphanumeric() || s[j] == b'_')
                {
                    j += 1;
                }
                if j < s.len() && s[j] == b')' {
                    end = j + 1;
                }
            }
            return Some((f32::NAN, &s[end..]));
        }
    }

    let mut has_digits = false;
    while i < s.len() && s[i].is_ascii_digit() {
        has_digits = true;
        i += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_digit() {
            has_digits = true;
            i += 1;
        }
    }
    if !has_digits {
        return None;
    }

    // Optional exponent [eE][+-]?[0-9]+
    let before_exp = i;
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let exp_digits_start = i;
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_digits_start {
            // Invalid/incomplete exponent: backtrack to before 'e'/'E' like strtod.
            i = before_exp;
        }
    }

    let token = std::str::from_utf8(&s[..i]).ok()?;
    let val_f64: f64 = token.parse().ok()?;
    Some((val_f64 as f32, &s[i..]))
}

/// Matches `SkParse::FindScalars`.
pub fn parse_scalars(src: &[u8], out: &mut [f32]) -> bool {
    let count = out.len();
    if count == 0 {
        return true;
    }
    let mut s = src;
    for (idx, slot) in out.iter_mut().enumerate() {
        let Some((val, rest)) = parse_scalar(s) else {
            return false;
        };
        *slot = val;
        if idx + 1 < count {
            s = skip_sk_sep(rest);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_sample_dom() -> XmlDom {
        let mut b = XmlDomBuilder::new();
        b.start_element(b"root", &[(b"a", b"1"), (b"b", b"2"), (b"flag", b"true")]);
        b.start_element(b"elem1", &[(b"c", b"3"), (b"hex", b"FF00AA")]);
        b.end_element();
        b.start_element(b"elem2", &[(b"d", b"4"), (b"pts", b"1.5, -2.25; 3e1")]);
        b.end_element();
        b.start_element(b"elem3", &[(b"e", b"5"), (b"mode", b"miter")]);
        b.start_element(b"subelem1", &[]);
        b.on_text(b"Some text.");
        b.end_element();
        b.start_element(b"subelem2", &[(b"f", b"6"), (b"g", b"7")]);
        b.end_element();
        b.start_element(b"subelem3", &[]);
        b.on_text(b"Some more text.");
        b.end_element();
        b.end_element();
        b.start_element(b"elem4", &[(b"h", b"8")]);
        b.end_element();
        b.end_element();
        b.finish()
    }

    #[test]
    fn dom_tree_order_and_queries() {
        let dom = build_sample_dom();
        let root = dom.root().unwrap();
        assert_eq!(dom.get_name(root), Some(b"root".as_slice()));
        assert_eq!(dom.get_type(root), Some(NodeType::Element));
        assert_eq!(dom.find_attr(root, b"a"), Some(b"1".as_slice()));
        assert_eq!(dom.find_attr(root, b"b"), Some(b"2".as_slice()));
        assert_eq!(dom.find_attr(root, b"c"), None);
        assert_eq!(dom.count_children(root, None), 4);
        assert_eq!(dom.count_children(root, Some(b"elem3")), 1);

        let e1 = dom.get_first_child(root, None).unwrap();
        assert_eq!(dom.get_name(e1), Some(b"elem1".as_slice()));
        let e2 = dom.get_next_sibling(e1, None).unwrap();
        assert_eq!(dom.get_name(e2), Some(b"elem2".as_slice()));
        let e3 = dom.get_next_sibling(e2, None).unwrap();
        assert_eq!(dom.get_name(e3), Some(b"elem3".as_slice()));
        let e4 = dom.get_next_sibling(e3, None).unwrap();
        assert_eq!(dom.get_name(e4), Some(b"elem4".as_slice()));
        assert_eq!(dom.get_next_sibling(e4, None), None);

        let sub1 = dom.get_first_child(e3, None).unwrap();
        let t1 = dom.get_first_child(sub1, None).unwrap();
        assert_eq!(dom.get_type(t1), Some(NodeType::Text));
        assert_eq!(dom.get_name(t1), Some(b"Some text.".as_slice()));

        let sub2 = dom.get_next_sibling(sub1, None).unwrap();
        let sub3 = dom.get_next_sibling(sub2, None).unwrap();
        let t3 = dom.get_first_child(sub3, None).unwrap();
        assert_eq!(dom.get_type(t3), Some(NodeType::Text));
        assert_eq!(dom.get_name(t3), Some(b"Some more text.".as_slice()));
    }

    #[test]
    fn dom_typed_attribute_parsers() {
        let dom = build_sample_dom();
        let root = dom.root().unwrap();
        assert!(dom.has_attr(root, b"a", b"1"));
        assert!(dom.has_s32(root, b"a", 1));
        assert!(dom.has_bool(root, b"flag", true));
        assert!(!dom.has_bool(root, b"flag", false));

        let e1 = dom.get_first_child(root, Some(b"elem1")).unwrap();
        assert_eq!(dom.find_hex(e1, b"hex"), Some(0xFF00AA));
        assert!(dom.has_hex(e1, b"hex", 0xFF00AA));

        let e2 = dom.get_first_child(root, Some(b"elem2")).unwrap();
        let mut pts = [0.0f32; 3];
        assert!(dom.find_scalars(e2, b"pts", &mut pts));
        assert_eq!(pts, [1.5, -2.25, 30.0]);
        assert!(dom.has_scalar(e2, b"d", 4.0));

        let e3 = dom.get_first_child(root, Some(b"elem3")).unwrap();
        assert_eq!(dom.find_list(e3, b"mode", b"bevel,round,miter"), 2);
        assert_eq!(dom.find_list(e3, b"mode", b"bevel,round"), -1);
    }

    #[test]
    fn skparse_edge_cases() {
        assert_eq!(parse_s32(b"  -2147483648"), Some((i32::MIN, b"".as_slice())));
        assert_eq!(parse_s32(b"2147483647"), Some((i32::MAX, b"".as_slice())));
        assert_eq!(parse_s32(b"2147483648"), None);
        assert_eq!(parse_s32(b"-2147483649"), None);
        assert_eq!(parse_s32(b"+5"), None);

        assert_eq!(parse_hex(b" 0aBcDef1 "), Some((0x0ABC_DEF1, b" ".as_slice())));
        assert_eq!(parse_hex(b"123456789"), None); // > 8 digits
        assert_eq!(parse_hex(b"12g"), None); // trailing non-ws

        assert_eq!(parse_bool(b"yes"), Some(true));
        assert_eq!(parse_bool(b"1"), Some(true));
        assert_eq!(parse_bool(b"true"), Some(true));
        assert_eq!(parse_bool(b"no"), Some(false));
        assert_eq!(parse_bool(b"0"), Some(false));
        assert_eq!(parse_bool(b"false"), Some(false));
        assert_eq!(parse_bool(b" true"), None);

        assert_eq!(parse_scalar(b"  .5e+2px"), Some((50.0, b"px".as_slice())));
        assert_eq!(parse_scalar(b"12e"), Some((12.0, b"e".as_slice())));
        assert_eq!(parse_scalar(b"-Infinity!"), Some((f32::NEG_INFINITY, b"!".as_slice())));
        let (nan_val, nan_rest) = parse_scalar(b"NaN_rest").unwrap();
        assert!(nan_val.is_nan());
        assert_eq!(nan_rest, b"_rest");
    }

    #[test]
    fn dom_empty_and_filtered_traversal() {
        let empty = XmlDomBuilder::new().finish();
        assert_eq!(empty.root(), None);
        assert_eq!(empty.node_count(), 0);

        let mut b = XmlDomBuilder::new();
        b.start_element(b"root", &[]);
        b.start_element(b"item", &[(b"id", b"1")]);
        b.end_element();
        b.start_element(b"other", &[]);
        b.end_element();
        b.start_element(b"item", &[(b"id", b"2")]);
        b.end_element();
        b.end_element();
        let dom = b.finish();
        let root = dom.root().unwrap();

        assert_eq!(dom.count_children(root, Some(b"item")), 2);
        let first = dom.get_first_child(root, Some(b"item")).unwrap();
        assert!(dom.has_s32(first, b"id", 1));
        let second = dom.get_next_sibling(first, Some(b"item")).unwrap();
        assert!(dom.has_s32(second, b"id", 2));
        assert_eq!(dom.get_next_sibling(second, Some(b"item")), None);
    }
}
