#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkShaderUtils.cpp`.

struct GlslPrettyPrint<'a> {
    input: &'a [u8],
    index: usize,
    tabs: i32,
    freshline: bool,
    in_parse_until_newline: bool,
    in_parse_until: bool,
    in_parse_until_token: &'static [u8],
    pretty: Vec<u8>,
}

impl<'a> GlslPrettyPrint<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            index: 0,
            tabs: 0,
            freshline: true,
            in_parse_until_newline: false,
            in_parse_until: false,
            in_parse_until_token: b"",
            pretty: Vec::with_capacity(input.len()),
        }
    }

    fn prettify(mut self) -> Vec<u8> {
        let mut parens_depth = 0i32;

        while self.input.len() > self.index {
            if self.in_parse_until_newline {
                self.parse_until_newline();
                continue;
            }
            if self.in_parse_until {
                let tok = self.in_parse_until_token;
                self.parse_until(tok);
                continue;
            }
            if self.has_token(b"#") || self.has_token(b"//") {
                self.parse_until_newline();
                continue;
            }
            if self.has_token(b"/*") {
                self.parse_until(b"*/");
                continue;
            }
            if self.input[self.index] == b'{' {
                self.newline();
                self.append_char();
                self.tabs += 1;
                self.newline();
                continue;
            }
            if self.input[self.index] == b'}' {
                self.tabs -= 1;
                self.newline();
                self.append_char();
                self.newline();
                continue;
            }
            if self.freshline && self.input[self.index] == b';' {
                self.undo_newline_after(b'}');
                self.append_char();
                self.newline();
                continue;
            }
            if self.freshline && self.input[self.index] == b',' {
                self.undo_newline_after(b'}');
                self.append_char();
                continue;
            }
            if self.has_token(b")") {
                parens_depth -= 1;
                continue;
            }
            if self.has_token(b"(") {
                parens_depth += 1;
                continue;
            }
            if parens_depth == 0 && self.has_token(b";") {
                self.newline();
                continue;
            }
            let c = self.input[self.index];
            if c == b'\t' || c == b'\n' || (self.freshline && c == b' ') {
                self.index += 1;
                continue;
            }
            self.append_char();
        }

        self.pretty
    }

    fn append_char(&mut self) {
        self.tab_string();
        self.pretty.push(self.input[self.index]);
        self.index += 1;
        self.freshline = false;
    }

    /// Exact match for `GLSLPrettyPrint::hasToken`.
    fn has_token(&mut self, token: &[u8]) -> bool {
        let mut i = self.index;
        let mut j = 0usize;
        while j < token.len() && self.input.len() > i {
            if token[j] != self.input[i] {
                return false;
            }
            i += 1;
            j += 1;
        }
        self.tab_string();
        self.index = i;
        self.pretty.extend_from_slice(token);
        self.freshline = false;
        true
    }

    fn parse_until_newline(&mut self) {
        while self.input.len() > self.index {
            if self.input[self.index] == b'\n' {
                self.index += 1;
                self.newline();
                self.in_parse_until_newline = false;
                break;
            }
            self.pretty.push(self.input[self.index]);
            self.index += 1;
            self.in_parse_until_newline = true;
        }
    }

    fn parse_until(&mut self, token: &'static [u8]) {
        while self.input.len() > self.index {
            if self.input[self.index] == b'\n' {
                self.newline();
                self.tab_string();
                self.index += 1;
            }
            if self.has_token(token) {
                self.in_parse_until = false;
                break;
            }
            self.freshline = false;
            self.pretty.push(self.input[self.index]);
            self.index += 1;
            self.in_parse_until = true;
            self.in_parse_until_token = token;
        }
    }

    fn tab_string(&mut self) {
        if self.freshline {
            for _ in 0..self.tabs {
                self.pretty.push(b'\t');
            }
        }
    }

    fn newline(&mut self) {
        if !self.freshline {
            self.freshline = true;
            self.pretty.push(b'\n');
        }
    }

    fn undo_newline_after(&mut self, c: u8) {
        if self.freshline && self.pretty.len() >= 2 {
            let n = self.pretty.len();
            if self.pretty[n - 1] == b'\n' && self.pretty[n - 2] == c {
                self.freshline = false;
                self.pretty.pop();
            }
        }
    }
}

/// Port of `SkShaderUtils::PrettyPrint` operating on raw bytes.
pub fn pretty_print_bytes(input: &[u8]) -> Vec<u8> {
    GlslPrettyPrint::new(input).prettify()
}

/// Port of `SkShaderUtils::PrettyPrint`.
pub fn pretty_print(input: &str) -> String {
    String::from_utf8(pretty_print_bytes(input.as_bytes()))
        .expect("PrettyPrint preserves valid UTF-8")
}

/// Port of `SkShaderUtils::VisitLineByLine` using exact `SkStrSplit(..., "\n", kStrict_SkStrSplitMode)`.
/// Stops at the first NUL byte if present (matching `text.c_str()`).
pub fn visit_line_by_line<F>(text: &[u8], mut visit_fn: F)
where
    F: FnMut(i32, &[u8]),
{
    let text = match text.iter().position(|&b| b == 0) {
        Some(pos) => &text[..pos],
        None => text,
    };
    if text.is_empty() {
        return;
    }

    let mut pos = 0usize;
    let mut line_number = 1i32;
    loop {
        let start = pos;
        while pos < text.len() && text[pos] != b'\n' {
            pos += 1;
        }
        visit_fn(line_number, &text[start..pos]);
        line_number += 1;
        if pos >= text.len() {
            break;
        }
        pos += 1; // skip '\n'
    }
}

/// Port of `SkShaderUtils::SpirvAsHexStream`.
pub fn spirv_as_hex_stream(spirv: &[u32]) -> String {
    const HEADER: &[u8] = concat!(
        "Paste the following SPIR-V binary in https://www.khronos.org/spir/visualizer/\n",
        "      or pass to `spirv-dis` (optionally with `--comment --nested-indent`)\n",
    )
    .as_bytes();
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    const INDICES_PER_ROW: usize = 10;

    let newlines = spirv.len().saturating_sub(1) / INDICES_PER_ROW;
    let mut out = Vec::with_capacity(HEADER.len() + spirv.len() * 11 + newlines);
    out.extend_from_slice(HEADER);

    let mut row_offset = 0usize;
    for &word in spirv {
        if row_offset == INDICES_PER_ROW {
            out.push(b'\n');
            row_offset = 0;
        }
        let buf = [
            b'0',
            b'x',
            HEX[((word >> 28) & 0xF) as usize],
            HEX[((word >> 24) & 0xF) as usize],
            HEX[((word >> 20) & 0xF) as usize],
            HEX[((word >> 16) & 0xF) as usize],
            HEX[((word >> 12) & 0xF) as usize],
            HEX[((word >> 8) & 0xF) as usize],
            HEX[((word >> 4) & 0xF) as usize],
            HEX[(word & 0xF) as usize],
            b',',
        ];
        out.extend_from_slice(&buf);
        row_offset += 1;
    }
    String::from_utf8(out).expect("ASCII hex stream is valid UTF-8")
}

/// Appends `format!("{n:4}\t")` directly into `out` without heap allocation.
#[inline]
fn push_line_prefix(out: &mut Vec<u8>, n: i32) {
    let mut digits = [0u8; 12];
    let mut pos = digits.len();
    let neg = n < 0;
    let mut v = n.unsigned_abs();
    if v == 0 {
        pos -= 1;
        digits[pos] = b'0';
    } else {
        while v > 0 {
            pos -= 1;
            digits[pos] = b'0' + (v % 10) as u8;
            v /= 10;
        }
    }
    if neg {
        pos -= 1;
        digits[pos] = b'-';
    }
    let len = digits.len() - pos;
    for _ in len..4 {
        out.push(b' ');
    }
    out.extend_from_slice(&digits[pos..]);
    out.push(b'\t');
}

/// Port of `SkShaderUtils::BuildShaderErrorMessage`.
pub fn build_shader_error_message(shader: &[u8], errors: &[u8]) -> Vec<u8> {
    let errors = match errors.iter().position(|&b| b == 0) {
        Some(pos) => &errors[..pos],
        None => errors,
    };
    const PREFIX: &[u8] = b"Shader compilation error\n------------------------\n";
    let mut out = Vec::with_capacity(PREFIX.len() + shader.len() + errors.len() + 64);
    out.extend_from_slice(PREFIX);
    visit_line_by_line(shader, |line_number, line_bytes| {
        push_line_prefix(&mut out, line_number);
        out.extend_from_slice(line_bytes);
        out.push(b'\n');
    });
    out.extend_from_slice(b"Errors:\n");
    out.extend_from_slice(errors);
    out
}

/// Maps `SkSL::ProgramKind` (`int8_t`) to banner shader type name matching `SkShaderUtils::PrintShaderBanner`.
/// `kFragment = 0`, `kVertex = 1`, `kGraphiteFragment = 3`, `kGraphiteVertex = 4`.
pub fn shader_banner_type_name(program_kind: i8) -> &'static str {
    match program_kind {
        1 | 4 => "Vertex",
        0 | 3 => "Fragment",
        _ => "Unknown",
    }
}

/// Formats the full banner line matching `SkShaderUtils::PrintShaderBanner`.
pub fn format_shader_banner(program_kind: i8) -> String {
    format!(
        "---- {} shader ----------------------------------------------------\n",
        shader_banner_type_name(program_kind)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pretty_print_basic() {
        let src = "void main() { for (int i = 0; i < 10; i++) { x = i; } }";
        let expected = "void main() \n{\n\tfor (int i = 0; i < 10; i++) \n\t{\n\t\tx = i;\n\t}\n}\n";
        assert_eq!(pretty_print(src), expected);
    }

    #[test]
    fn test_pretty_print_struct_semicolon_and_comma() {
        let src = "struct S { int a; }; int x[2] = { 1, 2 }, y;";
        let expected = "struct S \n{\n\tint a;\n};\nint x[2] = \n{\n\t1, 2 \n}, y;\n";
        assert_eq!(pretty_print(src), expected);
    }

    #[test]
    fn test_pretty_print_edge_cases() {
        // Empty input
        assert_eq!(pretty_print(""), "");
        // Unmatched closing brace (tabs goes negative, should not panic)
        assert_eq!(pretty_print("}a;"), "}\na;\n");
        // Trailing newline inside block comment
        assert_eq!(pretty_print("/* a\n"), "/* a\n*/");
        // Semicolon inside parens (for loop) doesn't break line
        assert_eq!(pretty_print("for(a;b;c)x;"), "for(a;b;c)x;\n");
    }

    #[test]
    fn test_pretty_print_comments_and_preprocessor() {
        let src = "#version 300 es\n// line comment\n/* block\ncomment */void main(){}";
        let expected = "#version 300 es\n// line comment\n/* block\ncomment */void main()\n{\n}\n";
        assert_eq!(pretty_print(src), expected);
    }

    #[test]
    fn test_visit_line_by_line() {
        let mut lines = Vec::new();
        visit_line_by_line(b"", |n, l| lines.push((n, l.to_vec())));
        assert!(lines.is_empty());

        visit_line_by_line(b"first\nsecond\n", |n, l| lines.push((n, l.to_vec())));
        assert_eq!(
            lines,
            vec![
                (1, b"first".to_vec()),
                (2, b"second".to_vec()),
                (3, b"".to_vec()),
            ]
        );
    }

    #[test]
    fn test_spirv_as_hex_stream() {
        let words: Vec<u32> = (0..12).map(|i| 0x0723_0203 + i).collect();
        let hex = spirv_as_hex_stream(&words);
        let lines: Vec<&str> = hex.split('\n').collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[2].starts_with("0x07230203,"));
        assert!(lines[3].starts_with("0x0723020D,0x0723020E,"));
    }

    #[test]
    fn test_build_shader_error_message_and_banner() {
        let msg = String::from_utf8(build_shader_error_message(b"line1\nline2", b"bad token"))
            .unwrap();
        assert_eq!(
            msg,
            "Shader compilation error\n------------------------\n   1\tline1\n   2\tline2\nErrors:\nbad token"
        );
        assert_eq!(shader_banner_type_name(0), "Fragment");
        assert_eq!(shader_banner_type_name(1), "Vertex");
        assert_eq!(shader_banner_type_name(2), "Unknown");
        assert_eq!(shader_banner_type_name(3), "Fragment");
        assert_eq!(shader_banner_type_name(4), "Vertex");
    }
}
