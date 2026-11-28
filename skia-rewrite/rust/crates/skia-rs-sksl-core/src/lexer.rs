//! Safe Rust hand-written SkSL lexer matching `src/sksl/lex/sksl.lex` and
//! `src/sksl/SkSLLexer.cpp` byte-for-byte.

/// Token kind discriminants matching `SkSL::Token::Kind` in `src/sksl/SkSLLexer.h`.
///
/// Note: The generated C++ DFA uses raw `uint8_t` accept value `255` when a non-EOF
/// transition terminates in a non-accepting state (e.g. `1e+x` or `0xG`). We preserve
/// that exact raw kind (`RAW_INVALID_ACCEPT = 255`) across the FFI boundary so the
/// behavior is 100% identical to `SkSLLexer.cpp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    EndOfFile = 0,
    FloatLiteral = 1,
    IntLiteral = 2,
    BadOctal = 3,
    TrueLiteral = 4,
    FalseLiteral = 5,
    If = 6,
    Else = 7,
    For = 8,
    While = 9,
    Do = 10,
    Switch = 11,
    Case = 12,
    Default = 13,
    Break = 14,
    Continue = 15,
    Discard = 16,
    Return = 17,
    In = 18,
    Out = 19,
    InOut = 20,
    Uniform = 21,
    Const = 22,
    Flat = 23,
    NoPerspective = 24,
    Inline = 25,
    NoInline = 26,
    Pure = 27,
    ReadOnly = 28,
    WriteOnly = 29,
    Buffer = 30,
    Struct = 31,
    Layout = 32,
    HighP = 33,
    MediumP = 34,
    LowP = 35,
    Es3 = 36,
    Export = 37,
    Workgroup = 38,
    PixelLocal = 39,
    Reserved = 40,
    PrivateIdentifier = 41,
    Identifier = 42,
    Directive = 43,
    LParen = 44,
    RParen = 45,
    LBrace = 46,
    RBrace = 47,
    LBracket = 48,
    RBracket = 49,
    Dot = 50,
    Comma = 51,
    PlusPlus = 52,
    MinusMinus = 53,
    Plus = 54,
    Minus = 55,
    Star = 56,
    Slash = 57,
    Percent = 58,
    Shl = 59,
    Shr = 60,
    BitwiseOr = 61,
    BitwiseXor = 62,
    BitwiseAnd = 63,
    BitwiseNot = 64,
    LogicalOr = 65,
    LogicalXor = 66,
    LogicalAnd = 67,
    LogicalNot = 68,
    Question = 69,
    Colon = 70,
    Eq = 71,
    EqEq = 72,
    Neq = 73,
    Gt = 74,
    Lt = 75,
    GtEq = 76,
    LtEq = 77,
    PlusEq = 78,
    MinusEq = 79,
    StarEq = 80,
    SlashEq = 81,
    PercentEq = 82,
    ShlEq = 83,
    ShrEq = 84,
    BitwiseOrEq = 85,
    BitwiseXorEq = 86,
    BitwiseAndEq = 87,
    Semicolon = 88,
    Whitespace = 89,
    LineComment = 90,
    BlockComment = 91,
    Invalid = 92,
    None = 93,
}

/// Raw `kAccepts` sentinel emitted by `SkSLLexer.cpp` when a non-accepting DFA state
/// halts before EOF (e.g., `1e+x`, `0xG`).
pub const RAW_NON_ACCEPTING_KIND: u8 = 255;

/// A lexed SkSL token (using raw `u8` kind to preserve exact C++ `kAccepts` values).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RawToken {
    pub kind: u8,
    pub offset: i32,
    pub length: i32,
}

impl RawToken {
    #[inline]
    pub const fn new(kind: TokenKind, offset: i32, length: i32) -> Self {
        Self {
            kind: kind as u8,
            offset,
            length,
        }
    }

    #[inline]
    pub const fn raw(kind: u8, offset: i32, length: i32) -> Self {
        Self {
            kind,
            offset,
            length,
        }
    }
}

/// Safe Rust SkSL Lexer matching `SkSL::Lexer` in `SkSLLexer.h` / `SkSLLexer.cpp`.
#[derive(Copy, Clone, Debug)]
pub struct Lexer<'a> {
    text: &'a [u8],
    offset: usize,
}

impl<'a> Lexer<'a> {
    #[inline]
    pub fn new(text: &'a [u8]) -> Self {
        Self { text, offset: 0 }
    }

    #[inline]
    pub fn with_offset(text: &'a [u8], offset: usize) -> Self {
        Self { text, offset }
    }

    #[inline]
    pub fn offset(&self) -> usize {
        self.offset
    }

    #[inline]
    pub fn set_offset(&mut self, offset: usize) {
        self.offset = offset;
    }

    #[inline]
    fn peek(&self) -> Option<u8> {
        self.text.get(self.offset).copied()
    }

    #[inline]
    fn peek_at(&self, delta: usize) -> Option<u8> {
        self.text.get(self.offset + delta).copied()
    }

    /// Returns the next token and advances `self.offset`, matching `SkSL::Lexer::next()`
    /// byte-for-byte including non-backtracking DFA edge cases.
    pub fn next_token(&mut self) -> RawToken {
        let start = self.offset;
        let len = self.text.len();
        if start >= len {
            return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
        }

        let b = self.text[start];

        // 1. Whitespace: `\s+` where `\s` is `[ \t\n\r]` (RegexParser::escapeSequence)
        if is_sksl_whitespace(b) {
            self.offset += 1;
            while let Some(c) = self.peek() {
                if is_sksl_whitespace(c) {
                    self.offset += 1;
                } else {
                    break;
                }
            }
            return RawToken::new(
                TokenKind::Whitespace,
                start as i32,
                (self.offset - start) as i32,
            );
        }

        // 2. Identifiers, keywords, and reserved words: `[a-zA-Z_][0-9a-zA-Z_]*`
        if is_ident_start(b) {
            self.offset += 1;
            while let Some(c) = self.peek() {
                if is_ident_continue(c) {
                    self.offset += 1;
                } else {
                    break;
                }
            }
            let word = &self.text[start..self.offset];
            let kind = classify_identifier(word);
            return RawToken::new(kind, start as i32, (self.offset - start) as i32);
        }

        // 3. Private identifiers and `$` keywords: `$[0-9a-zA-Z_]*`
        if b == b'$' {
            self.offset += 1;
            while let Some(c) = self.peek() {
                if is_ident_continue(c) {
                    self.offset += 1;
                } else {
                    break;
                }
            }
            let word = &self.text[start..self.offset];
            let kind = match word {
                b"$pure" => TokenKind::Pure,
                b"$es3" => TokenKind::Es3,
                b"$export" => TokenKind::Export,
                _ => TokenKind::PrivateIdentifier,
            };
            return RawToken::new(kind, start as i32, (self.offset - start) as i32);
        }

        // 4. Directives: `#[a-zA-Z_][0-9a-zA-Z_]*`, else single `#` is `TK_INVALID`.
        if b == b'#' {
            if let Some(next) = self.peek_at(1) {
                if is_ident_start(next) {
                    self.offset += 2;
                    while let Some(c) = self.peek() {
                        if is_ident_continue(c) {
                            self.offset += 1;
                        } else {
                            break;
                        }
                    }
                    return RawToken::new(
                        TokenKind::Directive,
                        start as i32,
                        (self.offset - start) as i32,
                    );
                }
            }
            self.offset += 1;
            return RawToken::new(TokenKind::Invalid, start as i32, 1);
        }

        // 5. Numbers starting with digit `[0-9]`
        if b.is_ascii_digit() {
            return self.lex_number(start);
        }

        // 6. Dot or float literal starting with `.`
        if b == b'.' {
            self.offset += 1;
            if let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    self.offset += 1;
                    while let Some(d) = self.peek() {
                        if d.is_ascii_digit() {
                            self.offset += 1;
                        } else {
                            break;
                        }
                    }
                    return self.finish_float_exponent(start);
                }
            }
            return RawToken::new(TokenKind::Dot, start as i32, 1);
        }

        // 7. Slash, `/=`, line comment `//.*`, block comment `/\*([^*]|\*[^/])*\*/`
        if b == b'/' {
            self.offset += 1;
            match self.peek() {
                Some(b'/') => {
                    self.offset += 1;
                    while let Some(c) = self.peek() {
                        if c == b'\n' {
                            break;
                        }
                        self.offset += 1;
                    }
                    return RawToken::new(
                        TokenKind::LineComment,
                        start as i32,
                        (self.offset - start) as i32,
                    );
                }
                Some(b'*') => {
                    self.offset += 1;
                    return self.lex_block_comment(start);
                }
                Some(b'=') => {
                    self.offset += 1;
                    return RawToken::new(TokenKind::SlashEq, start as i32, 2);
                }
                _ => {
                    return RawToken::new(TokenKind::Slash, start as i32, 1);
                }
            }
        }

        // 8. Punctuation and operators
        self.offset += 1;
        let kind = match b {
            b'(' => TokenKind::LParen,
            b')' => TokenKind::RParen,
            b'{' => TokenKind::LBrace,
            b'}' => TokenKind::RBrace,
            b'[' => TokenKind::LBracket,
            b']' => TokenKind::RBracket,
            b',' => TokenKind::Comma,
            b';' => TokenKind::Semicolon,
            b'~' => TokenKind::BitwiseNot,
            b'?' => TokenKind::Question,
            b':' => TokenKind::Colon,
            b'+' => match self.peek() {
                Some(b'+') => {
                    self.offset += 1;
                    TokenKind::PlusPlus
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::PlusEq
                }
                _ => TokenKind::Plus,
            },
            b'-' => match self.peek() {
                Some(b'-') => {
                    self.offset += 1;
                    TokenKind::MinusMinus
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::MinusEq
                }
                _ => TokenKind::Minus,
            },
            b'*' => match self.peek() {
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::StarEq
                }
                _ => TokenKind::Star,
            },
            b'%' => match self.peek() {
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::PercentEq
                }
                _ => TokenKind::Percent,
            },
            b'<' => match self.peek() {
                Some(b'<') => {
                    self.offset += 1;
                    if self.peek() == Some(b'=') {
                        self.offset += 1;
                        TokenKind::ShlEq
                    } else {
                        TokenKind::Shl
                    }
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::LtEq
                }
                _ => TokenKind::Lt,
            },
            b'>' => match self.peek() {
                Some(b'>') => {
                    self.offset += 1;
                    if self.peek() == Some(b'=') {
                        self.offset += 1;
                        TokenKind::ShrEq
                    } else {
                        TokenKind::Shr
                    }
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::GtEq
                }
                _ => TokenKind::Gt,
            },
            b'|' => match self.peek() {
                Some(b'|') => {
                    self.offset += 1;
                    TokenKind::LogicalOr
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::BitwiseOrEq
                }
                _ => TokenKind::BitwiseOr,
            },
            b'^' => match self.peek() {
                Some(b'^') => {
                    self.offset += 1;
                    TokenKind::LogicalXor
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::BitwiseXorEq
                }
                _ => TokenKind::BitwiseXor,
            },
            b'&' => match self.peek() {
                Some(b'&') => {
                    self.offset += 1;
                    TokenKind::LogicalAnd
                }
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::BitwiseAndEq
                }
                _ => TokenKind::BitwiseAnd,
            },
            b'!' => match self.peek() {
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::Neq
                }
                _ => TokenKind::LogicalNot,
            },
            b'=' => match self.peek() {
                Some(b'=') => {
                    self.offset += 1;
                    TokenKind::EqEq
                }
                _ => TokenKind::Eq,
            },
            // Any other byte (including non-ASCII / control chars) matches `INVALID = .`
            _ => TokenKind::Invalid,
        };

        RawToken::new(kind, start as i32, (self.offset - start) as i32)
    }

    /// Lexes a block comment matching `/\*([^*]|\*[^/])*\*/` identically to the generated DFA.
    ///
    /// Notice that in `/\*([^*]|\*[^/])*\*/`, seeing `*` inside the comment transitions to a
    /// `SawStar` state; seeing `/` there finishes the comment, while seeing any other character
    /// (including another `*`!) consumes the pair `\*[^/]` and returns to `InComment`.
    /// If EOF is reached before closing, `SkSLLexer.cpp` leaves `fOffset == fText.length()` and
    /// returns `Token(TK_END_OF_FILE, startOffset, 0)`.
    fn lex_block_comment(&mut self, start: usize) -> RawToken {
        let mut saw_star = false;
        while let Some(c) = self.peek() {
            self.offset += 1;
            if saw_star {
                if c == b'/' {
                    return RawToken::new(
                        TokenKind::BlockComment,
                        start as i32,
                        (self.offset - start) as i32,
                    );
                }
                saw_star = false;
            } else if c == b'*' {
                saw_star = true;
            }
        }
        RawToken::new(TokenKind::EndOfFile, start as i32, 0)
    }

    /// Lexes integer, bad-octal, hex, or float literals starting at `start` (where `text[start]`
    /// is an ASCII digit).
    fn lex_number(&mut self, start: usize) -> RawToken {
        let first = self.text[start];
        self.offset += 1;

        if first == b'0' {
            match self.peek() {
                Some(b'x') | Some(b'X') => {
                    self.offset += 1;
                    let hex_start = self.offset;
                    while let Some(c) = self.peek() {
                        if c.is_ascii_hexdigit() {
                            self.offset += 1;
                        } else {
                            break;
                        }
                    }
                    if self.offset == hex_start {
                        // Non-accepting DFA state after `0x`/`0X`.
                        if self.offset >= self.text.len() {
                            return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
                        }
                        return RawToken::raw(
                            RAW_NON_ACCEPTING_KIND,
                            start as i32,
                            (self.offset - start) as i32,
                        );
                    }
                    if matches!(self.peek(), Some(b'u') | Some(b'U')) {
                        self.offset += 1;
                    }
                    return RawToken::new(
                        TokenKind::IntLiteral,
                        start as i32,
                        (self.offset - start) as i32,
                    );
                }
                Some(b'u') | Some(b'U') => {
                    self.offset += 1;
                    return RawToken::new(TokenKind::IntLiteral, start as i32, 2);
                }
                Some(b'.') => {
                    self.offset += 1;
                    while let Some(d) = self.peek() {
                        if d.is_ascii_digit() {
                            self.offset += 1;
                        } else {
                            break;
                        }
                    }
                    return self.finish_float_exponent(start);
                }
                Some(b'e') | Some(b'E') => {
                    return self.finish_float_exponent(start);
                }
                Some(c) if c.is_ascii_digit() => {
                    let mut bad_octal = false;
                    while let Some(d) = self.peek() {
                        if d.is_ascii_digit() {
                            if d >= b'8' {
                                bad_octal = true;
                            }
                            self.offset += 1;
                        } else {
                            break;
                        }
                    }
                    match self.peek() {
                        Some(b'.') => {
                            self.offset += 1;
                            while let Some(d) = self.peek() {
                                if d.is_ascii_digit() {
                                    self.offset += 1;
                                } else {
                                    break;
                                }
                            }
                            return self.finish_float_exponent(start);
                        }
                        Some(b'e') | Some(b'E') => {
                            return self.finish_float_exponent(start);
                        }
                        Some(b'u') | Some(b'U') => {
                            self.offset += 1;
                            let kind = if bad_octal {
                                TokenKind::BadOctal
                            } else {
                                TokenKind::IntLiteral
                            };
                            return RawToken::new(
                                kind,
                                start as i32,
                                (self.offset - start) as i32,
                            );
                        }
                        _ => {
                            let kind = if bad_octal {
                                TokenKind::BadOctal
                            } else {
                                TokenKind::IntLiteral
                            };
                            return RawToken::new(
                                kind,
                                start as i32,
                                (self.offset - start) as i32,
                            );
                        }
                    }
                }
                _ => {
                    return RawToken::new(TokenKind::IntLiteral, start as i32, 1);
                }
            }
        }

        // Non-zero decimal start `[1-9][0-9]*`
        while let Some(d) = self.peek() {
            if d.is_ascii_digit() {
                self.offset += 1;
            } else {
                break;
            }
        }

        match self.peek() {
            Some(b'.') => {
                self.offset += 1;
                while let Some(d) = self.peek() {
                    if d.is_ascii_digit() {
                        self.offset += 1;
                    } else {
                        break;
                    }
                }
                self.finish_float_exponent(start)
            }
            Some(b'e') | Some(b'E') => self.finish_float_exponent(start),
            Some(b'u') | Some(b'U') => {
                self.offset += 1;
                RawToken::new(
                    TokenKind::IntLiteral,
                    start as i32,
                    (self.offset - start) as i32,
                )
            }
            _ => RawToken::new(
                TokenKind::IntLiteral,
                start as i32,
                (self.offset - start) as i32,
            ),
        }
    }

    /// Consumes an optional `([eE][+-]?[0-9]+)` exponent suffix, matching the non-backtracking
    /// DFA behavior on malformed exponents (`1e`, `1e+`, `1e+x`).
    fn finish_float_exponent(&mut self, start: usize) -> RawToken {
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.offset += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.offset += 1;
            }
            let exp_digits_start = self.offset;
            while let Some(d) = self.peek() {
                if d.is_ascii_digit() {
                    self.offset += 1;
                } else {
                    break;
                }
            }
            if self.offset == exp_digits_start {
                if self.offset >= self.text.len() {
                    return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
                }
                return RawToken::raw(
                    RAW_NON_ACCEPTING_KIND,
                    start as i32,
                    (self.offset - start) as i32,
                );
            }
        }
        RawToken::new(
            TokenKind::FloatLiteral,
            start as i32,
            (self.offset - start) as i32,
        )
    }
}

#[inline]
fn is_sksl_whitespace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

#[inline]
fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn classify_identifier(word: &[u8]) -> TokenKind {
    match word {
        b"true" => TokenKind::TrueLiteral,
        b"false" => TokenKind::FalseLiteral,
        b"if" => TokenKind::If,
        b"else" => TokenKind::Else,
        b"for" => TokenKind::For,
        b"while" => TokenKind::While,
        b"do" => TokenKind::Do,
        b"switch" => TokenKind::Switch,
        b"case" => TokenKind::Case,
        b"default" => TokenKind::Default,
        b"break" => TokenKind::Break,
        b"continue" => TokenKind::Continue,
        b"discard" => TokenKind::Discard,
        b"return" => TokenKind::Return,
        b"in" => TokenKind::In,
        b"out" => TokenKind::Out,
        b"inout" => TokenKind::InOut,
        b"uniform" => TokenKind::Uniform,
        b"const" => TokenKind::Const,
        b"flat" => TokenKind::Flat,
        b"noperspective" => TokenKind::NoPerspective,
        b"inline" => TokenKind::Inline,
        b"noinline" => TokenKind::NoInline,
        b"readonly" => TokenKind::ReadOnly,
        b"writeonly" => TokenKind::WriteOnly,
        b"buffer" => TokenKind::Buffer,
        b"struct" => TokenKind::Struct,
        b"layout" => TokenKind::Layout,
        b"highp" => TokenKind::HighP,
        b"mediump" => TokenKind::MediumP,
        b"lowp" => TokenKind::LowP,
        b"workgroup" => TokenKind::Workgroup,
        b"pixel_local" => TokenKind::PixelLocal,
        _ => {
            if is_reserved_word(word) {
                TokenKind::Reserved
            } else {
                TokenKind::Identifier
            }
        }
    }
}

fn is_reserved_word(word: &[u8]) -> bool {
    if word.starts_with(b"gl_") {
        return true;
    }

    match word {
        b"atomic"
        | b"attribute"
        | b"varying"
        | b"precision"
        | b"invariant"
        | b"asm"
        | b"class"
        | b"union"
        | b"enum"
        | b"typedef"
        | b"template"
        | b"this"
        | b"packed"
        | b"goto"
        | b"volatile"
        | b"public"
        | b"static"
        | b"extern"
        | b"external"
        | b"interface"
        | b"long"
        | b"double"
        | b"fixed"
        | b"unsigned"
        | b"superp"
        | b"input"
        | b"output"
        | b"sizeof"
        | b"cast"
        | b"namespace"
        | b"using"
        | b"hvec2"
        | b"hvec3"
        | b"hvec4"
        | b"dvec2"
        | b"dvec3"
        | b"dvec4"
        | b"fvec2"
        | b"fvec3"
        | b"fvec4"
        | b"dmat2"
        | b"dmat3"
        | b"dmat4"
        | b"dmat2x2"
        | b"dmat2x3"
        | b"dmat2x4"
        | b"dmat3x2"
        | b"dmat3x3"
        | b"dmat3x4"
        | b"dmat4x2"
        | b"dmat4x3"
        | b"dmat4x4"
        | b"isubpassInput"
        | b"isubpassInputMS"
        | b"usubpassInput"
        | b"usubpassInputMS" => return true,
        _ => {}
    }

    // (iimage|image|isampler|itexture|uimage|usampler|utexture)
    // (1D|2D|3D|1DArray|2DArray|2DRect|2DMS|2DMSArray|Buffer|Cube|CubeArray)
    const FULL_IMAGE_PREFIXES: &[&[u8]] = &[
        b"iimage",
        b"image",
        b"isampler",
        b"itexture",
        b"uimage",
        b"usampler",
        b"utexture",
    ];
    for prefix in FULL_IMAGE_PREFIXES {
        if let Some(rest) = word.strip_prefix(*prefix) {
            return matches!(
                rest,
                b"1D"
                    | b"2D"
                    | b"3D"
                    | b"1DArray"
                    | b"2DArray"
                    | b"2DRect"
                    | b"2DMS"
                    | b"2DMSArray"
                    | b"Buffer"
                    | b"Cube"
                    | b"CubeArray"
            );
        }
    }

    // (sampler|texture)(1D|1DArray|2DArray|2DMS|2DMSArray|3D|Buffer|Cube|CubeArray)
    // + sampler(1DArrayShadow|1DShadow|2DArrayShadow|2DShadow|2DRectShadow|3DRect|CubeArrayShadow|CubeShadow|Shadow)
    if let Some(rest) = word.strip_prefix(b"sampler") {
        return matches!(
            rest,
            b"1D"
                | b"1DArray"
                | b"2DArray"
                | b"2DMS"
                | b"2DMSArray"
                | b"3D"
                | b"Buffer"
                | b"Cube"
                | b"CubeArray"
                | b"1DArrayShadow"
                | b"1DShadow"
                | b"2DArrayShadow"
                | b"2DShadow"
                | b"2DRectShadow"
                | b"3DRect"
                | b"CubeArrayShadow"
                | b"CubeShadow"
                | b"Shadow"
        );
    }

    if let Some(rest) = word.strip_prefix(b"texture") {
        return matches!(
            rest,
            b"1D"
                | b"1DArray"
                | b"2DArray"
                | b"2DMS"
                | b"2DMSArray"
                | b"3D"
                | b"Buffer"
                | b"Cube"
                | b"CubeArray"
        );
    }

    false
}
