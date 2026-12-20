#![forbid(unsafe_code)]

//! Deterministic zero-dependency C/C++ FFI header generator for `skia-rs-ffi`.
//!
//! Parses `#[repr(C)]` structs, `#[repr(...)]` enums, `pub type` aliases, and
//! `#[no_mangle] pub [unsafe] extern "C" fn` declarations from
//! `skia-rewrite/rust/crates/skia-rs-ffi/src/*.rs` and emits one C/C++-compatible
//! header per FFI module into `skia-rewrite/src/rust_bridge/gen/skia_rs_<mod>.h`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

// ============================================================================
// Lexer
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum TokKind {
    Ident(String),
    Int(String),
    Str(String),
    Punct(String),
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    kind: TokKind,
}

fn tokenize(src: &str) -> Vec<Token> {
    let bytes = src.as_bytes();
    let n = bytes.len();
    let mut i = 0;
    let mut out = Vec::new();

    while i < n {
        let b = bytes[i];

        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // Line comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'/' {
            i += 2;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Nested block comment
        if b == b'/' && i + 1 < n && bytes[i + 1] == b'*' {
            i += 2;
            let mut depth = 1usize;
            while i + 1 < n && depth > 0 {
                if bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            continue;
        }

        // Raw string literal: r#"..."#, r"...", br#"..."#
        if (b == b'r' || (b == b'b' && i + 1 < n && bytes[i + 1] == b'r'))
            && is_raw_string_start(bytes, if b == b'b' { i + 1 } else { i })
        {
            let start_r = if b == b'b' { i + 1 } else { i };
            let mut j = start_r + 1;
            let mut hashes = 0usize;
            while j < n && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            // bytes[j] == b'"'
            j += 1;
            let content_start = j;
            while j < n {
                if bytes[j] == b'"' {
                    let mut k = j + 1;
                    let mut matched = 0usize;
                    while k < n && matched < hashes && bytes[k] == b'#' {
                        matched += 1;
                        k += 1;
                    }
                    if matched == hashes {
                        let s = String::from_utf8_lossy(&bytes[content_start..j]).into_owned();
                        out.push(Token {
                            kind: TokKind::Str(s),
                        });
                        j = k;
                        break;
                    }
                }
                j += 1;
            }
            i = j;
            continue;
        }

        // Byte string literal: b"..."
        if b == b'b' && i + 1 < n && bytes[i + 1] == b'"' {
            let (s, next) = lex_quoted(bytes, i + 1, b'"');
            out.push(Token {
                kind: TokKind::Str(s),
            });
            i = next;
            continue;
        }

        // Byte char literal: b'...'
        if b == b'b' && i + 1 < n && bytes[i + 1] == b'\'' {
            let (_, next) = lex_quoted(bytes, i + 1, b'\'');
            out.push(Token {
                kind: TokKind::Int("0".to_string()),
            });
            i = next;
            continue;
        }

        // Normal string literal
        if b == b'"' {
            let (s, next) = lex_quoted(bytes, i, b'"');
            out.push(Token {
                kind: TokKind::Str(s),
            });
            i = next;
            continue;
        }

        // Lifetime or char literal
        if b == b'\'' {
            if i + 2 < n && bytes[i + 1] == b'\\' {
                let (_, next) = lex_quoted(bytes, i, b'\'');
                out.push(Token {
                    kind: TokKind::Int("0".to_string()),
                });
                i = next;
                continue;
            }
            if i + 2 < n && bytes[i + 2] == b'\'' {
                i += 3;
                out.push(Token {
                    kind: TokKind::Int("0".to_string()),
                });
                continue;
            }
            // Lifetime like 'a or 'static
            let mut j = i + 1;
            while j < n && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let lt = String::from_utf8_lossy(&bytes[i..j]).into_owned();
            out.push(Token {
                kind: TokKind::Punct(lt),
            });
            i = j;
            continue;
        }

        // Identifier (including raw identifier r#ident)
        if b == b'r'
            && i + 2 < n
            && bytes[i + 1] == b'#'
            && (bytes[i + 2].is_ascii_alphabetic() || bytes[i + 2] == b'_')
        {
            let mut j = i + 2;
            while j < n && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let ident = String::from_utf8_lossy(&bytes[i + 2..j]).into_owned();
            out.push(Token {
                kind: TokKind::Ident(ident),
            });
            i = j;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let mut j = i + 1;
            while j < n && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            let ident = String::from_utf8_lossy(&bytes[i..j]).into_owned();
            out.push(Token {
                kind: TokKind::Ident(ident),
            });
            i = j;
            continue;
        }

        // Number literal
        if b.is_ascii_digit() {
            let mut j = i + 1;
            while j < n
                && (bytes[j].is_ascii_alphanumeric()
                    || bytes[j] == b'_'
                    || (bytes[j] == b'.' && j + 1 < n && bytes[j + 1].is_ascii_digit()))
            {
                j += 1;
            }
            let lit = String::from_utf8_lossy(&bytes[i..j]).into_owned();
            out.push(Token {
                kind: TokKind::Int(lit),
            });
            i = j;
            continue;
        }

        // Multi-char punctuation (keep `>` single so nested generics like `Option<Box<T>>` parse cleanly)
        if i + 1 < n {
            let two = &bytes[i..i + 2];
            if matches!(
                two,
                b"::" | b"->" | b"=>" | b"<<" | b"==" | b"!=" | b"<=" | b">=" | b"&&" | b"||"
            ) {
                let s = String::from_utf8_lossy(two).into_owned();
                out.push(Token {
                    kind: TokKind::Punct(s),
                });
                i += 2;
                continue;
            }
        }

        let s = (b as char).to_string();
        out.push(Token {
            kind: TokKind::Punct(s),
        });
        i += 1;
    }

    out.push(Token { kind: TokKind::Eof });
    out
}

fn is_raw_string_start(bytes: &[u8], r_pos: usize) -> bool {
    let mut j = r_pos + 1;
    while j < bytes.len() && bytes[j] == b'#' {
        j += 1;
    }
    j < bytes.len() && bytes[j] == b'"'
}

fn lex_quoted(bytes: &[u8], start_quote: usize, quote: u8) -> (String, usize) {
    let mut j = start_quote + 1;
    let mut s = String::new();
    while j < bytes.len() {
        if bytes[j] == b'\\' && j + 1 < bytes.len() {
            s.push(bytes[j] as char);
            s.push(bytes[j + 1] as char);
            j += 2;
            continue;
        }
        if bytes[j] == quote {
            return (s, j + 1);
        }
        s.push(bytes[j] as char);
        j += 1;
    }
    (s, j)
}

// ============================================================================
// AST
// ============================================================================

#[derive(Debug, Clone)]
enum RustType {
    Unit,
    Path(String), // Final identifier (with std/ffi qualifiers stripped)
    Ptr {
        is_mut: bool,
        inner: Box<RustType>,
    },
    Array {
        elem: Box<RustType>,
        len: String,
    },
    FnPtr {
        params: Vec<(Option<String>, RustType)>,
        ret: Box<RustType>,
    },
}

#[derive(Debug, Clone)]
struct StructField {
    name: String,
    ty: RustType,
}

#[derive(Debug, Clone)]
struct StructDef {
    name: String,
    is_repr_c: bool,
    is_transparent: bool,
    fields: Vec<StructField>,
}

#[derive(Debug, Clone)]
struct EnumVariant {
    name: String,
    discriminant: Option<String>,
}

#[derive(Debug, Clone)]
struct EnumDef {
    name: String,
    repr_ty: String, // e.g. "int32_t", "uint32_t", "uint8_t"
    variants: Vec<EnumVariant>,
}

#[derive(Debug, Clone)]
struct TypeAliasDef {
    name: String,
    ty: RustType,
}

#[derive(Debug, Clone)]
struct FnDecl {
    export_name: String,
    params: Vec<(String, RustType)>,
    ret: RustType,
}

#[derive(Debug, Default)]
struct ParsedFile {
    structs: Vec<StructDef>,
    enums: Vec<EnumDef>,
    type_aliases: Vec<TypeAliasDef>,
    fns: Vec<FnDecl>,
    consts: HashMap<String, i128>,
    type_imports: HashMap<String, String>, // local alias -> original name
}

// ============================================================================
// Parser
// ============================================================================

struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
}

#[derive(Default)]
struct ItemAttrs {
    no_mangle: bool,
    export_name: Option<String>,
    repr_c: bool,
    repr_transparent: bool,
    repr_int: Option<String>,
    cfg_test: bool,
}

impl<'a> Parser<'a> {
    fn new(toks: &'a [Token]) -> Self {
        Self { toks, pos: 0 }
    }

    fn peek(&self) -> &TokKind {
        &self.toks[self.pos.min(self.toks.len() - 1)].kind
    }

    fn peek_at(&self, offset: usize) -> &TokKind {
        let idx = (self.pos + offset).min(self.toks.len() - 1);
        &self.toks[idx].kind
    }

    fn bump(&mut self) -> &TokKind {
        let idx = self.pos.min(self.toks.len() - 1);
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        &self.toks[idx].kind
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        if matches!(self.peek(), TokKind::Punct(s) if s == p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn eat_ident(&mut self, id: &str) -> bool {
        if matches!(self.peek(), TokKind::Ident(s) if s == id) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn take_ident(&mut self) -> Option<String> {
        if let TokKind::Ident(s) = self.peek().clone() {
            self.bump();
            Some(s)
        } else {
            None
        }
    }

    fn skip_balanced(&mut self, open: &str, close: &str) {
        if !self.eat_punct(open) {
            return;
        }
        let mut depth = 1usize;
        while !matches!(self.peek(), TokKind::Eof) && depth > 0 {
            if matches!(self.peek(), TokKind::Punct(s) if s == open) {
                depth += 1;
            } else if matches!(self.peek(), TokKind::Punct(s) if s == close) {
                depth -= 1;
            }
            self.bump();
        }
    }

    fn skip_to_semicolon_or_block(&mut self) {
        while !matches!(self.peek(), TokKind::Eof) {
            match self.peek() {
                TokKind::Punct(s) if s == ";" => {
                    self.bump();
                    return;
                }
                TokKind::Punct(s) if s == "{" => {
                    self.skip_balanced("{", "}");
                    return;
                }
                TokKind::Punct(s) if s == "(" => self.skip_balanced("(", ")"),
                TokKind::Punct(s) if s == "[" => self.skip_balanced("[", "]"),
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn parse_attrs(&mut self) -> ItemAttrs {
        let mut attrs = ItemAttrs::default();
        while self.eat_punct("#") {
            let is_inner = self.eat_punct("!");
            if !self.eat_punct("[") {
                continue;
            }
            let start = self.pos;
            let mut depth = 1usize;
            while !matches!(self.peek(), TokKind::Eof) && depth > 0 {
                if matches!(self.peek(), TokKind::Punct(s) if s == "[") {
                    depth += 1;
                } else if matches!(self.peek(), TokKind::Punct(s) if s == "]") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                self.bump();
            }
            let slice = &self.toks[start..self.pos];
            self.eat_punct("]");
            if is_inner || slice.is_empty() {
                continue;
            }
            match &slice[0].kind {
                TokKind::Ident(id) if id == "no_mangle" => {
                    attrs.no_mangle = true;
                }
                TokKind::Ident(id) if id == "unsafe" => {
                    // Rust 2024: #[unsafe(no_mangle)] or #[unsafe(export_name = "...")]
                    if slice.len() >= 3 {
                        if let TokKind::Ident(inner) = &slice[2].kind {
                            if inner == "no_mangle" {
                                attrs.no_mangle = true;
                            } else if inner == "export_name" && slice.len() >= 5 {
                                if let TokKind::Str(val) = &slice[4].kind {
                                    attrs.export_name = Some(val.clone());
                                }
                            }
                        }
                    }
                }
                TokKind::Ident(id) if id == "export_name" => {
                    for t in slice {
                        if let TokKind::Str(val) = &t.kind {
                            attrs.export_name = Some(val.clone());
                        }
                    }
                }
                TokKind::Ident(id) if id == "repr" => {
                    for t in slice.iter().skip(1) {
                        if let TokKind::Ident(r) = &t.kind {
                            match r.as_str() {
                                "C" => attrs.repr_c = true,
                                "transparent" => attrs.repr_transparent = true,
                                "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" => {
                                    attrs.repr_int = Some(r.clone());
                                }
                                _ => {}
                            }
                        }
                    }
                }
                TokKind::Ident(id) if id == "cfg" => {
                    if slice.len() == 4
                        && matches!(&slice[1].kind, TokKind::Punct(p) if p == "(")
                        && matches!(&slice[2].kind, TokKind::Ident(t) if t == "test")
                    {
                        attrs.cfg_test = true;
                    }
                }
                _ => {}
            }
        }
        attrs
    }

    fn parse_visibility(&mut self) -> bool {
        if !self.eat_ident("pub") {
            return false;
        }
        if matches!(self.peek(), TokKind::Punct(s) if s == "(") {
            self.skip_balanced("(", ")");
            return false; // pub(crate), pub(super), etc.
        }
        true
    }

    fn parse_file(&mut self) -> ParsedFile {
        let mut out = ParsedFile::default();
        while !matches!(self.peek(), TokKind::Eof) {
            let attrs = self.parse_attrs();
            if matches!(self.peek(), TokKind::Eof) {
                break;
            }
            if attrs.cfg_test {
                self.skip_to_semicolon_or_block();
                continue;
            }

            let is_pub = self.parse_visibility();

            // `use ...;`
            if self.eat_ident("use") {
                self.parse_use_aliases(&mut out.type_imports);
                continue;
            }

            // `const NAME: TYPE = EXPR;`
            if self.eat_ident("const") {
                if let Some(name) = self.take_ident() {
                    if self.eat_punct(":") {
                        let _ty = self.parse_type();
                        if self.eat_punct("=") {
                            if let Some(val) = self.parse_simple_int_expr(&out.consts) {
                                out.consts.insert(name, val);
                            }
                        }
                    }
                }
                self.skip_to_semicolon_or_block();
                continue;
            }

            // `struct Name`
            if self.eat_ident("struct") {
                if let Some(sdef) = self.parse_struct(attrs.repr_c, attrs.repr_transparent) {
                    if is_pub || attrs.repr_c || attrs.repr_transparent {
                        out.structs.push(sdef);
                    }
                }
                continue;
            }

            // `enum Name`
            if self.eat_ident("enum") {
                if let Some(edef) = self.parse_enum(attrs.repr_c, attrs.repr_int.as_deref()) {
                    if is_pub || attrs.repr_c || attrs.repr_int.is_some() {
                        out.enums.push(edef);
                    }
                }
                continue;
            }

            // `type Name = ...;`
            if self.eat_ident("type") {
                if let Some(name) = self.take_ident() {
                    // Skip generics if any
                    if matches!(self.peek(), TokKind::Punct(s) if s == "<") {
                        self.skip_balanced("<", ">");
                    }
                    if self.eat_punct("=") {
                        if let Some(ty) = self.parse_type() {
                            if is_pub {
                                out.type_aliases.push(TypeAliasDef { name, ty });
                            }
                        }
                    }
                }
                self.skip_to_semicolon_or_block();
                continue;
            }

            // `[unsafe] extern "C" fn name(...) -> ...`
            let saved = self.pos;
            let _is_unsafe = self.eat_ident("unsafe");
            let mut is_extern_c = false;
            if self.eat_ident("extern") {
                if let TokKind::Str(abi) = self.peek().clone() {
                    if abi == "C" || abi == "C-unwind" {
                        self.bump();
                        is_extern_c = true;
                    }
                } else {
                    is_extern_c = true;
                }
            }
            if is_extern_c && self.eat_ident("fn") {
                if is_pub && (attrs.no_mangle || attrs.export_name.is_some()) {
                    if let Some(fdecl) = self.parse_fn(attrs.export_name) {
                        out.fns.push(fdecl);
                    }
                } else {
                    self.skip_to_semicolon_or_block();
                }
                continue;
            }
            self.pos = saved;

            // `mod name { ... }` — skip inner test/private mods cleanly
            if self.eat_ident("mod") {
                let _ = self.take_ident();
                self.skip_to_semicolon_or_block();
                continue;
            }

            // Skip any other top-level item (impl, fn, static, extern "C" { ... }, macro_rules!, etc.)
            self.skip_to_semicolon_or_block();
        }
        out
    }

    fn parse_use_aliases(&mut self, map: &mut HashMap<String, String>) {
        // Capture `use foo::bar::Orig as Alias;` or grouped `{ Orig as Alias }`
        let mut prev_ident: Option<String> = None;
        while !matches!(self.peek(), TokKind::Eof) {
            if self.eat_punct(";") {
                break;
            }
            if self.eat_ident("as") {
                if let (Some(orig), Some(alias)) = (prev_ident.take(), self.take_ident()) {
                    if alias != "_" {
                        map.insert(alias, orig);
                    }
                }
                continue;
            }
            if let TokKind::Ident(id) = self.peek().clone() {
                prev_ident = Some(id);
                self.bump();
            } else {
                self.bump();
            }
        }
    }

    fn parse_simple_int_expr(&mut self, consts: &HashMap<String, i128>) -> Option<i128> {
        let mut lhs = self.parse_int_atom(consts)?;
        while matches!(self.peek(), TokKind::Punct(s) if matches!(s.as_str(), "+" | "-" | "*" | "/"))
        {
            let op = match self.bump() {
                TokKind::Punct(s) => s.clone(),
                _ => break,
            };
            let rhs = self.parse_int_atom(consts)?;
            lhs = match op.as_str() {
                "+" => lhs.checked_add(rhs)?,
                "-" => lhs.checked_sub(rhs)?,
                "*" => lhs.checked_mul(rhs)?,
                "/" => lhs.checked_div(rhs)?,
                _ => return None,
            };
        }
        Some(lhs)
    }

    fn parse_int_atom(&mut self, consts: &HashMap<String, i128>) -> Option<i128> {
        let neg = self.eat_punct("-");
        let val = match self.peek().clone() {
            TokKind::Int(lit) => {
                self.bump();
                parse_rust_int(&lit)?
            }
            TokKind::Ident(id) => {
                self.bump();
                *consts.get(&id)?
            }
            TokKind::Punct(p) if p == "(" => {
                self.bump();
                let v = self.parse_simple_int_expr(consts)?;
                self.eat_punct(")");
                v
            }
            _ => return None,
        };
        Some(if neg { -val } else { val })
    }

    fn parse_struct(&mut self, is_repr_c: bool, is_transparent: bool) -> Option<StructDef> {
        let name = self.take_ident()?;
        // Skip generic params if any (generic structs can't be plain C structs)
        if matches!(self.peek(), TokKind::Punct(s) if s == "<") {
            self.skip_to_semicolon_or_block();
            return None;
        }
        // Unit struct `pub struct Opaque;`
        if self.eat_punct(";") {
            return Some(StructDef {
                name,
                is_repr_c: false,
                is_transparent: false,
                fields: Vec::new(),
            });
        }
        // Tuple struct `pub struct Wrapper(pub T);`
        if matches!(self.peek(), TokKind::Punct(s) if s == "(") {
            self.bump();
            let mut fields = Vec::new();
            let mut idx = 0usize;
            while !matches!(self.peek(), TokKind::Eof) && !self.eat_punct(")") {
                let _ = self.parse_attrs();
                let _ = self.parse_visibility();
                if let Some(ty) = self.parse_type() {
                    fields.push(StructField {
                        name: format!("_{idx}"),
                        ty,
                    });
                    idx += 1;
                }
                if !self.eat_punct(",") {
                    while !matches!(self.peek(), TokKind::Eof)
                        && !matches!(self.peek(), TokKind::Punct(s) if s == ")")
                    {
                        self.bump();
                    }
                }
            }
            self.eat_punct(";");
            return Some(StructDef {
                name,
                is_repr_c,
                is_transparent,
                fields,
            });
        }
        if !self.eat_punct("{") {
            self.skip_to_semicolon_or_block();
            return None;
        }
        let mut fields = Vec::new();
        while !matches!(self.peek(), TokKind::Eof) && !self.eat_punct("}") {
            let _ = self.parse_attrs();
            if self.eat_punct("}") {
                break;
            }
            let _ = self.parse_visibility();
            let Some(fname) = self.take_ident() else {
                self.bump();
                continue;
            };
            if !self.eat_punct(":") {
                continue;
            }
            let Some(ty) = self.parse_type() else {
                // Skip to next comma or brace
                while !matches!(self.peek(), TokKind::Eof)
                    && !matches!(self.peek(), TokKind::Punct(s) if s == "," || s == "}")
                {
                    self.bump();
                }
                self.eat_punct(",");
                continue;
            };
            fields.push(StructField { name: fname, ty });
            self.eat_punct(",");
        }
        Some(StructDef {
            name,
            is_repr_c,
            is_transparent,
            fields,
        })
    }

    fn parse_enum(&mut self, is_repr_c: bool, repr_int: Option<&str>) -> Option<EnumDef> {
        let name = self.take_ident()?;
        if !is_repr_c && repr_int.is_none() {
            self.skip_to_semicolon_or_block();
            return None;
        }
        if !self.eat_punct("{") {
            self.skip_to_semicolon_or_block();
            return None;
        }
        let repr_ty = match repr_int {
            Some("u8") => "uint8_t",
            Some("u16") => "uint16_t",
            Some("u32") => "uint32_t",
            Some("u64") => "uint64_t",
            Some("i8") => "int8_t",
            Some("i16") => "int16_t",
            Some("i32") => "int32_t",
            Some("i64") => "int64_t",
            _ => "int32_t",
        }
        .to_string();

        let mut variants = Vec::new();
        while !matches!(self.peek(), TokKind::Eof) && !self.eat_punct("}") {
            let _ = self.parse_attrs();
            if self.eat_punct("}") {
                break;
            }
            let Some(vname) = self.take_ident() else {
                self.bump();
                continue;
            };
            // Data-carrying enum variant -> not a C-style enum
            if matches!(self.peek(), TokKind::Punct(s) if s == "(" || s == "{") {
                self.skip_balanced("{", "}");
                return None;
            }
            let mut disc = None;
            if self.eat_punct("=") {
                let mut expr = String::new();
                while !matches!(self.peek(), TokKind::Eof)
                    && !matches!(self.peek(), TokKind::Punct(s) if s == "," || s == "}")
                {
                    match self.bump() {
                        TokKind::Int(s) => expr.push_str(&strip_int_suffix(s)),
                        TokKind::Ident(s) => expr.push_str(s),
                        TokKind::Punct(s) => expr.push_str(s),
                        _ => {}
                    }
                }
                if !expr.is_empty() {
                    disc = Some(expr);
                }
            }
            variants.push(EnumVariant {
                name: vname,
                discriminant: disc,
            });
            self.eat_punct(",");
        }
        Some(EnumDef {
            name,
            repr_ty,
            variants,
        })
    }

    fn parse_fn(&mut self, export_name_attr: Option<String>) -> Option<FnDecl> {
        let fn_name = self.take_ident()?;
        let export_name = export_name_attr.unwrap_or(fn_name);
        if matches!(self.peek(), TokKind::Punct(s) if s == "<") {
            self.skip_to_semicolon_or_block();
            return None;
        }
        if !self.eat_punct("(") {
            self.skip_to_semicolon_or_block();
            return None;
        }
        let mut params = Vec::new();
        let mut idx = 0usize;
        while !matches!(self.peek(), TokKind::Eof) && !self.eat_punct(")") {
            let _ = self.parse_attrs();
            if self.eat_punct(")") {
                break;
            }
            let _ = self.eat_ident("mut");
            let pname = match self.take_ident() {
                Some(id) if id != "_" => id,
                _ => format!("arg{idx}"),
            };
            if !self.eat_punct(":") {
                // Skip malformed param
                while !matches!(self.peek(), TokKind::Eof)
                    && !matches!(self.peek(), TokKind::Punct(s) if s == "," || s == ")")
                {
                    self.bump();
                }
                self.eat_punct(",");
                continue;
            }
            let ty = self.parse_type()?;
            params.push((pname, ty));
            idx += 1;
            self.eat_punct(",");
        }
        let ret = if self.eat_punct("->") {
            self.parse_type()?
        } else {
            RustType::Unit
        };
        // Skip `where ...` and body `{ ... }`
        self.skip_to_semicolon_or_block();
        Some(FnDecl {
            export_name,
            params,
            ret,
        })
    }

    fn parse_type(&mut self) -> Option<RustType> {
        // `*const T` or `*mut T`
        if self.eat_punct("*") {
            let is_mut = if self.eat_ident("mut") {
                true
            } else {
                let _ = self.eat_ident("const");
                false
            };
            let inner = self.parse_type()?;
            return Some(RustType::Ptr {
                is_mut,
                inner: Box::new(inner),
            });
        }

        // `[T; N]`
        if self.eat_punct("[") {
            let elem = self.parse_type()?;
            if !self.eat_punct(";") {
                return None;
            }
            let mut len = String::new();
            let mut depth = 0usize;
            while !matches!(self.peek(), TokKind::Eof) {
                if matches!(self.peek(), TokKind::Punct(s) if s == "]") && depth == 0 {
                    self.bump();
                    break;
                }
                match self.bump() {
                    TokKind::Punct(s) if s == "[" || s == "(" => {
                        depth += 1;
                        len.push_str(s);
                    }
                    TokKind::Punct(s) if s == "]" || s == ")" => {
                        depth = depth.saturating_sub(1);
                        len.push_str(s);
                    }
                    TokKind::Int(s) => len.push_str(&strip_int_suffix(s)),
                    TokKind::Ident(s) => len.push_str(s),
                    TokKind::Punct(s) => len.push_str(s),
                    _ => {}
                }
            }
            return Some(RustType::Array {
                elem: Box::new(elem),
                len: len.trim().to_string(),
            });
        }

        // `()` unit type
        if self.eat_punct("(") {
            if self.eat_punct(")") {
                return Some(RustType::Unit);
            }
            // Non-unit tuple: skip
            let mut depth = 1usize;
            while !matches!(self.peek(), TokKind::Eof) && depth > 0 {
                if matches!(self.peek(), TokKind::Punct(s) if s == "(") {
                    depth += 1;
                } else if matches!(self.peek(), TokKind::Punct(s) if s == ")") {
                    depth -= 1;
                }
                self.bump();
            }
            return Some(RustType::Unit);
        }

        // `[unsafe] [extern "C"] fn(...) [-> R]`
        if matches!(self.peek(), TokKind::Ident(s) if s == "unsafe" || s == "extern" || s == "fn") {
            return self.parse_fn_ptr_type();
        }

        // `Option<...>` (usually `Option<unsafe extern "C" fn(...)>` or `Option<NonNull<T>>`)
        if matches!(self.peek(), TokKind::Ident(s) if s == "Option")
            && matches!(self.peek_at(1), TokKind::Punct(p) if p == "<")
        {
            self.bump(); // Option
            self.bump(); // <
            let inner = self.parse_type()?;
            self.eat_punct(">");
            return Some(inner);
        }

        // `NonNull<T>` -> `*mut T`
        if matches!(self.peek(), TokKind::Ident(s) if s == "NonNull")
            && matches!(self.peek_at(1), TokKind::Punct(p) if p == "<")
        {
            self.bump();
            self.bump();
            let inner = self.parse_type()?;
            self.eat_punct(">");
            return Some(RustType::Ptr {
                is_mut: true,
                inner: Box::new(inner),
            });
        }

        // Qualified path `a::b::Type`
        let _ = self.eat_punct("::");
        let mut last = self.take_ident()?;
        while self.eat_punct("::") {
            if let Some(seg) = self.take_ident() {
                last = seg;
            } else {
                break;
            }
        }
        // Handle `std::option::Option<...>` or `core::ptr::NonNull<...>`
        if last == "Option" && self.eat_punct("<") {
            let inner = self.parse_type()?;
            self.eat_punct(">");
            return Some(inner);
        }
        if last == "NonNull" && self.eat_punct("<") {
            let inner = self.parse_type()?;
            self.eat_punct(">");
            return Some(RustType::Ptr {
                is_mut: true,
                inner: Box::new(inner),
            });
        }
        // Skip generic args on path if any
        if matches!(self.peek(), TokKind::Punct(s) if s == "<") {
            self.skip_balanced("<", ">");
        }
        Some(RustType::Path(last))
    }

    fn parse_fn_ptr_type(&mut self) -> Option<RustType> {
        let _ = self.eat_ident("unsafe");
        if self.eat_ident("extern") {
            if let TokKind::Str(_) = self.peek() {
                self.bump();
            }
        }
        if !self.eat_ident("fn") {
            return None;
        }
        if !self.eat_punct("(") {
            return None;
        }
        let mut params = Vec::new();
        while !matches!(self.peek(), TokKind::Eof) && !self.eat_punct(")") {
            // Either `name: Type` or just `Type`
            let pname = if matches!(self.peek(), TokKind::Ident(_))
                && matches!(self.peek_at(1), TokKind::Punct(p) if p == ":")
            {
                let id = self.take_ident();
                self.eat_punct(":");
                id.filter(|s| s != "_")
            } else {
                None
            };
            let ty = self.parse_type()?;
            params.push((pname, ty));
            self.eat_punct(",");
        }
        let ret = if self.eat_punct("->") {
            self.parse_type()?
        } else {
            RustType::Unit
        };
        Some(RustType::FnPtr {
            params,
            ret: Box::new(ret),
        })
    }
}

fn strip_int_suffix(s: &str) -> String {
    let clean = s.replace('_', "");
    for suf in [
        "usize", "isize", "u128", "i128", "u64", "i64", "u32", "i32", "u16", "i16", "u8", "i8",
    ] {
        if let Some(stripped) = clean.strip_suffix(suf) {
            if !stripped.is_empty() {
                return stripped.to_string();
            }
        }
    }
    clean
}

fn parse_rust_int(s: &str) -> Option<i128> {
    let clean = strip_int_suffix(s);
    if let Some(hex) = clean
        .strip_prefix("0x")
        .or_else(|| clean.strip_prefix("0X"))
    {
        i128::from_str_radix(hex, 16).ok()
    } else if let Some(bin) = clean
        .strip_prefix("0b")
        .or_else(|| clean.strip_prefix("0B"))
    {
        i128::from_str_radix(bin, 2).ok()
    } else if let Some(oct) = clean
        .strip_prefix("0o")
        .or_else(|| clean.strip_prefix("0O"))
    {
        i128::from_str_radix(oct, 8).ok()
    } else {
        clean.parse::<i128>().ok()
    }
}

// ============================================================================
// C / C++ Rendering
// ============================================================================

fn rust_primitive_to_c(name: &str) -> Option<&'static str> {
    match name {
        "c_void" => Some("void"),
        "c_char" => Some("char"),
        "c_schar" => Some("signed char"),
        "c_uchar" => Some("unsigned char"),
        "c_short" => Some("short"),
        "c_ushort" => Some("unsigned short"),
        "c_int" => Some("int"),
        "c_uint" => Some("unsigned int"),
        "c_long" => Some("long"),
        "c_ulong" => Some("unsigned long"),
        "c_longlong" => Some("long long"),
        "c_ulonglong" => Some("unsigned long long"),
        "c_float" => Some("float"),
        "c_double" => Some("double"),
        "bool" => Some("bool"),
        "u8" => Some("uint8_t"),
        "i8" => Some("int8_t"),
        "u16" => Some("uint16_t"),
        "i16" => Some("int16_t"),
        "u32" => Some("uint32_t"),
        "i32" => Some("int32_t"),
        "u64" => Some("uint64_t"),
        "i64" => Some("int64_t"),
        "usize" => Some("size_t"),
        "isize" => Some("ptrdiff_t"),
        "f32" => Some("float"),
        "f64" => Some("double"),
        _ => None,
    }
}

fn escape_cpp_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "alignas",
        "alignof",
        "and",
        "and_eq",
        "asm",
        "auto",
        "bitand",
        "bitor",
        "bool",
        "break",
        "case",
        "catch",
        "char",
        "char8_t",
        "char16_t",
        "char32_t",
        "class",
        "compl",
        "concept",
        "const",
        "consteval",
        "constexpr",
        "constinit",
        "const_cast",
        "continue",
        "co_await",
        "co_return",
        "co_yield",
        "decltype",
        "default",
        "delete",
        "do",
        "double",
        "dynamic_cast",
        "else",
        "enum",
        "explicit",
        "export",
        "extern",
        "false",
        "float",
        "for",
        "friend",
        "goto",
        "if",
        "inline",
        "int",
        "long",
        "mutable",
        "namespace",
        "new",
        "noexcept",
        "not",
        "not_eq",
        "nullptr",
        "operator",
        "or",
        "or_eq",
        "private",
        "protected",
        "public",
        "register",
        "reinterpret_cast",
        "requires",
        "return",
        "short",
        "signed",
        "sizeof",
        "static",
        "static_assert",
        "static_cast",
        "struct",
        "switch",
        "template",
        "this",
        "thread_local",
        "throw",
        "true",
        "try",
        "typedef",
        "typeid",
        "typename",
        "union",
        "unsigned",
        "using",
        "virtual",
        "void",
        "volatile",
        "wchar_t",
        "while",
        "xor",
        "xor_eq",
    ];
    if KEYWORDS.contains(&name) {
        format!("{name}_")
    } else {
        name.to_string()
    }
}

fn resolve_const_len(len: &str, consts: &HashMap<String, i128>) -> String {
    if let Ok(n) = len.parse::<i128>() {
        return n.to_string();
    }
    if let Some(n) = consts.get(len) {
        return n.to_string();
    }
    // Check last segment of qualified const like `foo::BAR`
    if let Some((_, tail)) = len.rsplit_once("::") {
        if let Some(n) = consts.get(tail) {
            return n.to_string();
        }
    }
    // Evaluate simple arithmetic expressions like `MAX_STACK_DEPTH+1`
    let toks = tokenize(len);
    let mut p = Parser::new(&toks);
    if let Some(n) = p.parse_simple_int_expr(consts) {
        if matches!(p.peek(), TokKind::Eof) {
            return n.to_string();
        }
    }
    len.to_string()
}

/// Renders a C declarator `decl` (e.g. variable, field, param, or typedef name)
/// with the given Rust type.
fn render_decl(ty: &RustType, name: &str, consts: &HashMap<String, i128>) -> String {
    match ty {
        RustType::Unit => {
            if name.is_empty() {
                "void".to_string()
            } else {
                format!("void {name}")
            }
        }
        RustType::Path(p) => {
            let c_ty = rust_primitive_to_c(p).unwrap_or(p.as_str());
            if name.is_empty() {
                c_ty.to_string()
            } else {
                format!("{c_ty} {name}")
            }
        }
        RustType::Ptr { is_mut, inner } => match inner.as_ref() {
            RustType::Array { .. } | RustType::FnPtr { .. } => {
                let inner_decl = if name.is_empty() {
                    if *is_mut {
                        "(*)".to_string()
                    } else {
                        "(*const)".to_string()
                    }
                } else {
                    format!("(*{name})")
                };
                render_decl(inner, &inner_decl, consts)
            }
            RustType::Ptr { .. } => {
                let base = render_decl(inner, "", consts);
                let qual = if *is_mut { "*" } else { "* const " };
                if name.is_empty() {
                    format!("{base}{}", qual.trim_end())
                } else {
                    format!("{base}{qual}{name}")
                }
            }
            _ => {
                let base = render_decl(inner, "", consts);
                let prefix = if *is_mut { "" } else { "const " };
                if name.is_empty() {
                    format!("{prefix}{base}*")
                } else {
                    format!("{prefix}{base}* {name}")
                }
            }
        },
        RustType::Array { elem, len } => {
            let resolved = resolve_const_len(len, consts);
            let next_name = format!("{name}[{resolved}]");
            render_decl(elem, &next_name, consts)
        }
        RustType::FnPtr { params, ret } => {
            let params_str = if params.is_empty() {
                "void".to_string()
            } else {
                params
                    .iter()
                    .map(|(pname, pty)| {
                        let esc = pname
                            .as_deref()
                            .map(escape_cpp_ident)
                            .unwrap_or_default();
                        render_decl(pty, &esc, consts)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let inner = format!("(*{name})({params_str})");
            render_decl(ret, &inner, consts)
        }
    }
}

fn collect_type_refs(
    ty: &RustType,
    by_value: &mut BTreeSet<String>,
    by_ptr: &mut BTreeSet<String>,
    under_ptr: bool,
) {
    match ty {
        RustType::Unit => {}
        RustType::Path(p) => {
            if rust_primitive_to_c(p).is_none() {
                if under_ptr {
                    by_ptr.insert(p.clone());
                } else {
                    by_value.insert(p.clone());
                }
            }
        }
        RustType::Ptr { inner, .. } => collect_type_refs(inner, by_value, by_ptr, true),
        RustType::Array { elem, .. } => collect_type_refs(elem, by_value, by_ptr, under_ptr),
        RustType::FnPtr { params, ret } => {
            for (_, pty) in params {
                collect_type_refs(pty, by_value, by_ptr, false);
            }
            collect_type_refs(ret, by_value, by_ptr, false);
        }
    }
}

// ============================================================================
// Workspace Scanner & Header Generator
// ============================================================================

struct WorkspaceTypes {
    structs: BTreeMap<String, StructDef>,
    enums: BTreeMap<String, EnumDef>,
    aliases: BTreeMap<String, TypeAliasDef>,
    consts: HashMap<String, i128>,
}

fn walk_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name != "target" {
                walk_rs_files(&p, out);
            }
        } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(p);
        }
    }
}

fn scan_workspace_types(crates_dir: &Path) -> WorkspaceTypes {
    let mut files = Vec::new();
    walk_rs_files(crates_dir, &mut files);

    let mut ws = WorkspaceTypes {
        structs: BTreeMap::new(),
        enums: BTreeMap::new(),
        aliases: BTreeMap::new(),
        consts: HashMap::new(),
    };

    for path in files {
        let Ok(src) = fs::read_to_string(&path) else {
            continue;
        };
        let toks = tokenize(&src);
        let parsed = Parser::new(&toks).parse_file();
        for (k, v) in parsed.consts {
            ws.consts.entry(k).or_insert(v);
        }
        for s in parsed.structs {
            if s.is_repr_c || s.is_transparent {
                ws.structs.entry(s.name.clone()).or_insert(s);
            }
        }
        for e in parsed.enums {
            ws.enums.entry(e.name.clone()).or_insert(e);
        }
        for a in parsed.type_aliases {
            ws.aliases.entry(a.name.clone()).or_insert(a);
        }
    }
    ws
}

fn generate_header(
    mod_name: &str,
    parsed: &ParsedFile,
    ws: &WorkspaceTypes,
) -> Option<String> {
    if parsed.fns.is_empty() && parsed.structs.is_empty() && parsed.enums.is_empty() {
        return None;
    }

    // Merge local consts over workspace consts
    let mut consts = ws.consts.clone();
    for (k, v) in &parsed.consts {
        consts.insert(k.clone(), *v);
    }

    // Build local lookup maps
    let mut local_structs: BTreeMap<String, StructDef> = BTreeMap::new();
    for s in &parsed.structs {
        local_structs.insert(s.name.clone(), s.clone());
    }
    let mut local_enums: BTreeMap<String, EnumDef> = BTreeMap::new();
    for e in &parsed.enums {
        local_enums.insert(e.name.clone(), e.clone());
    }
    let mut local_aliases: BTreeMap<String, TypeAliasDef> = BTreeMap::new();
    for a in &parsed.type_aliases {
        local_aliases.insert(a.name.clone(), a.clone());
    }

    // Collect all referenced types starting from exported fns + local repr(C) structs/aliases
    let mut need_full: BTreeSet<String> = BTreeSet::new();
    let mut need_fwd: BTreeSet<String> = BTreeSet::new();

    for f in &parsed.fns {
        for (_, pty) in &f.params {
            collect_type_refs(pty, &mut need_full, &mut need_fwd, false);
        }
        collect_type_refs(&f.ret, &mut need_full, &mut need_fwd, false);
    }
    for s in &parsed.structs {
        if s.is_repr_c {
            need_full.insert(s.name.clone());
        }
    }
    for e in &parsed.enums {
        need_full.insert(e.name.clone());
    }
    for a in &parsed.type_aliases {
        need_full.insert(a.name.clone());
    }

    // Transitively close `need_full` for structs, enums, and type aliases
    let mut resolved_structs: BTreeMap<String, StructDef> = BTreeMap::new();
    let mut resolved_enums: BTreeMap<String, EnumDef> = BTreeMap::new();
    let mut resolved_aliases: BTreeMap<String, TypeAliasDef> = BTreeMap::new();

    let mut queue: Vec<String> = need_full.iter().cloned().collect();
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(name) = queue.pop() {
        if !seen.insert(name.clone()) {
            continue;
        }
        let orig_name = parsed
            .type_imports
            .get(&name)
            .cloned()
            .unwrap_or_else(|| name.clone());

        if let Some(a) = local_aliases
            .get(&name)
            .or_else(|| ws.aliases.get(&orig_name))
        {
            let mut a_clone = a.clone();
            a_clone.name = name.clone();
            let mut sub_val = BTreeSet::new();
            collect_type_refs(&a_clone.ty, &mut sub_val, &mut need_fwd, false);
            for dep in sub_val {
                if !seen.contains(&dep) {
                    queue.push(dep);
                }
            }
            resolved_aliases.insert(name, a_clone);
            continue;
        }

        if let Some(e) = local_enums.get(&name).or_else(|| ws.enums.get(&orig_name)) {
            let mut e_clone = e.clone();
            e_clone.name = name.clone();
            resolved_enums.insert(name, e_clone);
            continue;
        }

        if let Some(s) = local_structs
            .get(&name)
            .or_else(|| ws.structs.get(&orig_name))
        {
            if s.is_repr_c || s.is_transparent {
                let mut s_clone = s.clone();
                s_clone.name = name.clone();
                for field in &s_clone.fields {
                    let mut sub_val = BTreeSet::new();
                    collect_type_refs(&field.ty, &mut sub_val, &mut need_fwd, false);
                    for dep in sub_val {
                        if !seen.contains(&dep) {
                            queue.push(dep);
                        }
                    }
                }
                resolved_structs.insert(name, s_clone);
            } else {
                need_fwd.insert(name);
            }
            continue;
        }

        // Unknown type referenced by value (rare) -> forward declare if not primitive
        if rust_primitive_to_c(&name).is_none() {
            need_fwd.insert(name);
        }
    }

    // Also resolve any enum, alias, or local `#[repr(C)]` struct referenced only by ptr
    for ptr_ty in need_fwd.clone() {
        let orig_name = parsed
            .type_imports
            .get(&ptr_ty)
            .cloned()
            .unwrap_or_else(|| ptr_ty.clone());
        if let Some(e) = local_enums
            .get(&ptr_ty)
            .or_else(|| ws.enums.get(&orig_name))
        {
            let mut e_clone = e.clone();
            e_clone.name = ptr_ty.clone();
            resolved_enums.entry(ptr_ty.clone()).or_insert(e_clone);
        } else if let Some(a) = local_aliases
            .get(&ptr_ty)
            .or_else(|| ws.aliases.get(&orig_name))
        {
            let mut a_clone = a.clone();
            a_clone.name = ptr_ty.clone();
            resolved_aliases.entry(ptr_ty.clone()).or_insert(a_clone);
        } else if let Some(s) = local_structs.get(&ptr_ty) {
            if s.is_repr_c && !resolved_structs.contains_key(&ptr_ty) {
                resolved_structs.insert(ptr_ty.clone(), s.clone());
            }
        }
    }

    // Compute topological order of `resolved_structs` + `resolved_aliases`
    let mut emitted: HashSet<String> = HashSet::new();
    let mut ordered_types: Vec<String> = Vec::new();

    fn visit_type(
        name: &str,
        resolved_structs: &BTreeMap<String, StructDef>,
        resolved_aliases: &BTreeMap<String, TypeAliasDef>,
        visiting: &mut HashSet<String>,
        emitted: &mut HashSet<String>,
        ordered: &mut Vec<String>,
    ) {
        if emitted.contains(name) || !visiting.insert(name.to_string()) {
            return;
        }
        let mut deps = BTreeSet::new();
        let mut dummy_ptr = BTreeSet::new();
        if let Some(s) = resolved_structs.get(name) {
            for f in &s.fields {
                collect_type_refs(&f.ty, &mut deps, &mut dummy_ptr, false);
            }
        } else if let Some(a) = resolved_aliases.get(name) {
            collect_type_refs(&a.ty, &mut deps, &mut dummy_ptr, false);
        }
        for dep in deps {
            if resolved_structs.contains_key(&dep) || resolved_aliases.contains_key(&dep) {
                visit_type(
                    &dep,
                    resolved_structs,
                    resolved_aliases,
                    visiting,
                    emitted,
                    ordered,
                );
            }
        }
        visiting.remove(name);
        emitted.insert(name.to_string());
        ordered.push(name.to_string());
    }

    let mut all_names: Vec<String> = resolved_structs
        .keys()
        .chain(resolved_aliases.keys())
        .cloned()
        .collect();
    all_names.sort();
    all_names.dedup();

    for name in &all_names {
        let mut visiting = HashSet::new();
        visit_type(
            name,
            &resolved_structs,
            &resolved_aliases,
            &mut visiting,
            &mut emitted,
            &mut ordered_types,
        );
    }

    // Assemble deterministic C/C++ header
    let mut out = String::new();
    out.push_str("// AUTO-GENERATED by `tools/gen_ffi_headers` from\n");
    out.push_str(&format!(
        "// `skia-rewrite/rust/crates/skia-rs-ffi/src/{mod_name}.rs`.\n"
    ));
    out.push_str("// DO NOT EDIT MANUALLY — re-run `gen-ffi-headers` after editing FFI signatures.\n\n");
    out.push_str("#pragma once\n\n");
    out.push_str("#include <stdbool.h>\n");
    out.push_str("#include <stddef.h>\n");
    out.push_str("#include <stdint.h>\n\n");
    out.push_str("#ifdef __cplusplus\n");
    out.push_str("extern \"C\" {\n");
    out.push_str("#endif\n\n");

    // 1. Forward declarations for opaque structs and pointer-referenced structs
    let mut fwd_set: BTreeSet<String> = BTreeSet::new();
    for name in &need_fwd {
        if !resolved_enums.contains_key(name) && !resolved_aliases.contains_key(name) {
            fwd_set.insert(name.clone());
        }
    }
    for name in resolved_structs.keys() {
        fwd_set.insert(name.clone());
    }
    if !fwd_set.is_empty() {
        for name in &fwd_set {
            out.push_str(&format!("#ifndef SKIA_RS_FWD_{name}_DEFINED\n"));
            out.push_str(&format!("#define SKIA_RS_FWD_{name}_DEFINED\n"));
            out.push_str(&format!("typedef struct {name} {name};\n"));
            out.push_str("#endif\n");
        }
        out.push('\n');
    }

    // 2. Enums (emitted as fixed-width typedef + prefixed enum constants to guarantee exact ABI width)
    for (ename, edef) in &resolved_enums {
        out.push_str(&format!("#ifndef SKIA_RS_TYPE_{ename}_DEFINED\n"));
        out.push_str(&format!("#define SKIA_RS_TYPE_{ename}_DEFINED\n"));
        out.push_str(&format!("typedef {} {ename};\n", edef.repr_ty));
        if !edef.variants.is_empty() {
            out.push_str("enum {\n");
            for v in &edef.variants {
                if let Some(d) = &v.discriminant {
                    out.push_str(&format!("    {ename}_{} = {d},\n", v.name));
                } else {
                    out.push_str(&format!("    {ename}_{},\n", v.name));
                }
            }
            out.push_str("};\n");
        }
        out.push_str("#endif\n\n");
    }

    // 3. Structs and type aliases in topological order
    for name in &ordered_types {
        if let Some(s) = resolved_structs.get(name) {
            if s.is_transparent && s.fields.len() == 1 {
                out.push_str(&format!("#ifndef SKIA_RS_TYPE_{name}_DEFINED\n"));
                out.push_str(&format!("#define SKIA_RS_TYPE_{name}_DEFINED\n"));
                out.push_str(&format!(
                    "typedef {};\n",
                    render_decl(&s.fields[0].ty, name, &consts)
                ));
                out.push_str("#endif\n\n");
            } else {
                out.push_str(&format!("#ifndef SKIA_RS_TYPE_{name}_DEFINED\n"));
                out.push_str(&format!("#define SKIA_RS_TYPE_{name}_DEFINED\n"));
                out.push_str(&format!("struct {name} {{\n"));
                if s.fields.is_empty() {
                    out.push_str("    uint8_t _empty;\n");
                } else {
                    for f in &s.fields {
                        let fname = escape_cpp_ident(&f.name);
                        out.push_str(&format!(
                            "    {};\n",
                            render_decl(&f.ty, &fname, &consts)
                        ));
                    }
                }
                out.push_str("};\n");
                out.push_str("#endif\n\n");
            }
        } else if let Some(a) = resolved_aliases.get(name) {
            out.push_str(&format!("#ifndef SKIA_RS_TYPE_{name}_DEFINED\n"));
            out.push_str(&format!("#define SKIA_RS_TYPE_{name}_DEFINED\n"));
            out.push_str(&format!("typedef {};\n", render_decl(&a.ty, name, &consts)));
            out.push_str("#endif\n\n");
        }
    }

    // 4. Function declarations
    for f in &parsed.fns {
        let params_str = if f.params.is_empty() {
            "void".to_string()
        } else {
            f.params
                .iter()
                .map(|(pname, pty)| {
                    let esc = escape_cpp_ident(pname);
                    render_decl(pty, &esc, &consts)
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let sig = render_decl(&f.ret, &format!("{}({params_str})", f.export_name), &consts);
        out.push_str(&format!("{sig};\n"));
    }

    out.push_str("\n#ifdef __cplusplus\n");
    out.push_str("}  // extern \"C\"\n");
    out.push_str("#endif\n");
    Some(out)
}

fn main() -> ExitCode {
    let mut ffi_dir = PathBuf::from("skia-rewrite/rust/crates/skia-rs-ffi/src");
    let mut crates_dir = PathBuf::from("skia-rewrite/rust/crates");
    let mut out_dir = PathBuf::from("skia-rewrite/src/rust_bridge/gen");
    let mut check_only = false;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ffi-dir" => {
                if let Some(v) = args.next() {
                    ffi_dir = PathBuf::from(v);
                }
            }
            "--crates-dir" => {
                if let Some(v) = args.next() {
                    crates_dir = PathBuf::from(v);
                }
            }
            "--out-dir" => {
                if let Some(v) = args.next() {
                    out_dir = PathBuf::from(v);
                }
            }
            "--check" => check_only = true,
            "--help" | "-h" => {
                println!(
                    "Usage: gen-ffi-headers [--ffi-dir DIR] [--crates-dir DIR] [--out-dir DIR] [--check]"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    let ws = scan_workspace_types(&crates_dir);

    let Ok(entries) = fs::read_dir(&ffi_dir) else {
        eprintln!("Failed to read ffi dir: {}", ffi_dir.display());
        return ExitCode::FAILURE;
    };
    let mut rs_files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("rs"))
        .collect();
    rs_files.sort();

    if !check_only {
        if let Err(e) = fs::create_dir_all(&out_dir) {
            eprintln!("Failed to create {}: {e}", out_dir.display());
            return ExitCode::FAILURE;
        }
    }

    let mut generated_names: BTreeSet<String> = BTreeSet::new();
    let mut total_fns = 0usize;
    let mut total_headers = 0usize;
    let mut stale = 0usize;

    for path in &rs_files {
        let mod_name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        // Skip lib.rs (module index) and skcms.rs (uses public modules/skcms/src/skcms_public.h)
        if mod_name == "lib" || mod_name == "skcms" {
            continue;
        }
        let Ok(src) = fs::read_to_string(path) else {
            eprintln!("Failed to read {}", path.display());
            return ExitCode::FAILURE;
        };
        let toks = tokenize(&src);
        let parsed = Parser::new(&toks).parse_file();
        total_fns += parsed.fns.len();

        let Some(header) = generate_header(mod_name, &parsed, &ws) else {
            continue;
        };
        let out_name = format!("skia_rs_{mod_name}.h");
        let out_path = out_dir.join(&out_name);
        generated_names.insert(out_name);
        total_headers += 1;

        let existing = fs::read_to_string(&out_path)
            .ok()
            .map(|s| s.replace("\r\n", "\n"));
        if existing.as_deref() != Some(header.as_str()) {
            if check_only {
                eprintln!("STALE: {}", out_path.display());
                stale += 1;
            } else if let Err(e) = fs::write(&out_path, &header) {
                eprintln!("Failed to write {}: {e}", out_path.display());
                return ExitCode::FAILURE;
            }
        }
    }

    // Remove orphaned headers no longer corresponding to any FFI module
    if let Ok(existing_entries) = fs::read_dir(&out_dir) {
        for entry in existing_entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if fname.starts_with("skia_rs_")
                && fname.ends_with(".h")
                && !generated_names.contains(&fname)
            {
                if check_only {
                    eprintln!("ORPHAN: {}", entry.path().display());
                    stale += 1;
                } else {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }

    if check_only && stale > 0 {
        eprintln!("{stale} FFI header(s) out of date. Run gen-ffi-headers to update.");
        return ExitCode::FAILURE;
    }

    println!(
        "gen-ffi-headers: {total_headers} headers ({total_fns} extern \"C\" fns) in {}",
        out_dir.display()
    );
    ExitCode::SUCCESS
}
