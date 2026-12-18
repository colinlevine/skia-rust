//! Structured XML operation stream emitted by Rust and replayed onto `SkXMLWriter`.

use crate::format::format_scalar;

/// A single XML writer operation matching `SkXMLWriter` methods.
#[derive(Debug, Clone, PartialEq)]
pub enum XmlOp {
    StartElement(&'static str),
    AttrStr {
        name: &'static str,
        value: String,
    },
    AttrS32 {
        name: &'static str,
        value: i32,
    },
    AttrScalar {
        name: &'static str,
        value: f32,
    },
    Text(Vec<u8>),
    EndElement,
}

/// Ordered buffer of XML operations produced by Rust SVG emitters.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct XmlOpList {
    ops: Vec<XmlOp>,
}

impl XmlOpList {
    pub const fn new() -> Self {
        Self { ops: Vec::new() }
    }

    pub fn clear(&mut self) {
        self.ops.clear();
    }

    pub fn ops(&self) -> &[XmlOp] {
        &self.ops
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn start_element(&mut self, name: &'static str) {
        self.ops.push(XmlOp::StartElement(name));
    }

    pub fn attr_str(&mut self, name: &'static str, value: impl Into<String>) {
        self.ops.push(XmlOp::AttrStr {
            name,
            value: value.into(),
        });
    }

    pub fn attr_s32(&mut self, name: &'static str, value: i32) {
        self.ops.push(XmlOp::AttrS32 { name, value });
    }

    pub fn attr_scalar(&mut self, name: &'static str, value: f32) {
        self.ops.push(XmlOp::AttrScalar { name, value });
    }

    pub fn text_bytes(&mut self, bytes: Vec<u8>) {
        self.ops.push(XmlOp::Text(bytes));
    }

    pub fn end_element(&mut self) {
        self.ops.push(XmlOp::EndElement);
    }

    /// Pure-Rust XML serializer mirroring `SkXMLStreamWriter` (with `kNoPretty_Flag` when
    /// `pretty == false`) used for end-to-end Rust unit tests.
    pub fn render_xml(&self, pretty: bool) -> String {
        struct ElemState {
            name: &'static str,
            has_children: bool,
            has_text: bool,
        }

        fn push_newline(out: &mut String, pretty: bool) {
            if pretty {
                out.push('\n');
            }
        }

        fn push_tabs(out: &mut String, level: usize, pretty: bool) {
            if pretty {
                for _ in 0..level {
                    out.push('\t');
                }
            }
        }

        fn push_escaped_attr_value(out: &mut String, val: &str) {
            let bytes = val.as_bytes();
            let mut first = None;
            let mut offset = 0usize;
            for chunk in bytes.chunks_exact(16) {
                let mut hit = false;
                for &b in chunk {
                    hit |= (b == b'<') | (b == b'>') | (b == b'&');
                }
                if hit {
                    for (i, &b) in chunk.iter().enumerate() {
                        if b == b'<' || b == b'>' || b == b'&' {
                            first = Some(offset + i);
                            break;
                        }
                    }
                    break;
                }
                offset += 16;
            }
            if first.is_none() {
                for (i, &b) in bytes[offset..].iter().enumerate() {
                    if b == b'<' || b == b'>' || b == b'&' {
                        first = Some(offset + i);
                        break;
                    }
                }
            }
            let Some(first) = first else {
                out.push_str(val);
                return;
            };
            let mut span_start = 0usize;
            let mut i = first;
            while i < bytes.len() {
                let repl = match bytes[i] {
                    b'<' => "&lt;",
                    b'>' => "&gt;",
                    b'&' => "&amp;",
                    _ => {
                        i += 1;
                        continue;
                    }
                };
                if span_start < i {
                    out.push_str(&val[span_start..i]);
                }
                out.push_str(repl);
                i += 1;
                span_start = i;
            }
            if span_start < bytes.len() {
                out.push_str(&val[span_start..]);
            }
        }

        let mut out = String::new();
        let mut stack: Vec<ElemState> = Vec::new();

        for op in &self.ops {
            match op {
                XmlOp::StartElement(name) => {
                    let level = stack.len();
                    if let Some(parent) = stack.last_mut() {
                        if !parent.has_children {
                            parent.has_children = true;
                            out.push('>');
                            push_newline(&mut out, pretty);
                        }
                    }
                    push_tabs(&mut out, level, pretty);
                    out.push('<');
                    out.push_str(name);
                    stack.push(ElemState {
                        name,
                        has_children: false,
                        has_text: false,
                    });
                }
                XmlOp::AttrStr { name, value } => {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    push_escaped_attr_value(&mut out, value);
                    out.push('"');
                }
                XmlOp::AttrS32 { name, value } => {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    out.push_str(&value.to_string());
                    out.push('"');
                }
                XmlOp::AttrScalar { name, value } => {
                    out.push(' ');
                    out.push_str(name);
                    out.push_str("=\"");
                    out.push_str(&format_scalar(*value));
                    out.push('"');
                }
                XmlOp::Text(bytes) => {
                    let depth = stack.len();
                    if let Some(elem) = stack.last_mut() {
                        if !elem.has_children && !elem.has_text {
                            out.push('>');
                            push_newline(&mut out, pretty);
                        }
                        push_tabs(&mut out, depth + 1, pretty);
                        out.push_str(&String::from_utf8_lossy(bytes));
                        push_newline(&mut out, pretty);
                        elem.has_text = true;
                    }
                }
                XmlOp::EndElement => {
                    if let Some(elem) = stack.pop() {
                        if elem.has_children || elem.has_text {
                            push_tabs(&mut out, stack.len(), pretty);
                            out.push_str("</");
                            out.push_str(elem.name);
                            out.push('>');
                        } else {
                            out.push_str("/>");
                        }
                        push_newline(&mut out, pretty);
                    }
                }
            }
        }
        out
    }
}
