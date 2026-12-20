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

    #[inline]
    fn skip_whitespace_run(&mut self) {
        let bytes = self.text;
        let mut i = self.offset;
        while i < bytes.len() && is_sksl_whitespace(bytes[i]) {
            i += 1;
        }
        self.offset = i;
    }

    #[inline]
    fn skip_ident_continue_run(&mut self) {
        let bytes = self.text;
        let mut i = self.offset;
        while i < bytes.len() && is_ident_continue(bytes[i]) {
            i += 1;
        }
        self.offset = i;
    }

    #[inline]
    fn skip_line_comment_body(&mut self) {
        let bytes = self.text;
        let mut i = self.offset;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        self.offset = i;
    }

    /// Skips whitespace and comments and returns the next non-whitespace token directly.
    /// Produces the exact same token stream as looping `next_token()` while `Whitespace |
    /// LineComment | BlockComment`, including exact `EndOfFile` offset on unterminated `/*`.
    #[inline]
    pub fn next_non_whitespace_token(&mut self) -> RawToken {
        let len = self.text.len();
        loop {
            let start = self.offset;
            if start >= len {
                return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
            }
            let b = self.text[start];
            if is_sksl_whitespace(b) {
                self.offset = start + 1;
                self.skip_whitespace_run();
                continue;
            }
            if b == b'/' && start + 1 < len {
                let next = self.text[start + 1];
                if next == b'/' {
                    self.offset = start + 2;
                    self.skip_line_comment_body();
                    continue;
                }
                if next == b'*' {
                    self.offset = start + 2;
                    let tok = self.lex_block_comment(start);
                    if tok.kind == TokenKind::BlockComment as u8 {
                        continue;
                    }
                    return tok;
                }
            }
            return self.next_token();
        }
    }

    /// AVX2-accelerated variant of `next_non_whitespace_token` (100% safe Rust).
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    pub fn next_non_whitespace_token_avx2(&mut self) -> RawToken {
        let len = self.text.len();
        loop {
            let start = self.offset;
            if start >= len {
                return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
            }
            let b = self.text[start];
            if is_sksl_whitespace(b) {
                self.offset = scan_whitespace_avx2(self.text, start + 1);
                continue;
            }
            if b == b'/' && start + 1 < len {
                let next = self.text[start + 1];
                if next == b'/' {
                    self.offset = scan_until_byte_avx2(self.text, start + 2, b'\n');
                    continue;
                }
                if next == b'*' {
                    self.offset = start + 2;
                    let tok = self.lex_block_comment_avx2(start);
                    if tok.kind == TokenKind::BlockComment as u8 {
                        continue;
                    }
                    return tok;
                }
            }
            return self.next_token_avx2();
        }
    }

    /// AVX2-accelerated variant of `next_token` (100% safe Rust).
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    pub fn next_token_avx2(&mut self) -> RawToken {
        let start = self.offset;
        let len = self.text.len();
        if start >= len {
            return RawToken::new(TokenKind::EndOfFile, start as i32, 0);
        }
        let b = self.text[start];
        if is_sksl_whitespace(b) {
            self.offset = scan_whitespace_avx2(self.text, start + 1);
            return RawToken::new(
                TokenKind::Whitespace,
                start as i32,
                (self.offset - start) as i32,
            );
        }
        if is_ident_start(b) {
            self.offset = scan_ident_continue_avx2(self.text, start + 1);
            let word = &self.text[start..self.offset];
            return RawToken::new(
                classify_identifier(word),
                start as i32,
                (self.offset - start) as i32,
            );
        }
        if b == b'$' {
            self.offset = scan_ident_continue_avx2(self.text, start + 1);
            let word = &self.text[start..self.offset];
            let kind = match word {
                b"$pure" => TokenKind::Pure,
                b"$es3" => TokenKind::Es3,
                b"$export" => TokenKind::Export,
                _ => TokenKind::PrivateIdentifier,
            };
            return RawToken::new(kind, start as i32, (self.offset - start) as i32);
        }
        if b == b'/' && start + 1 < len {
            let next = self.text[start + 1];
            if next == b'/' {
                self.offset = scan_until_byte_avx2(self.text, start + 2, b'\n');
                return RawToken::new(
                    TokenKind::LineComment,
                    start as i32,
                    (self.offset - start) as i32,
                );
            }
            if next == b'*' {
                self.offset = start + 2;
                return self.lex_block_comment_avx2(start);
            }
        }
        self.next_token()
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
            self.offset = start + 1;
            self.skip_whitespace_run();
            return RawToken::new(
                TokenKind::Whitespace,
                start as i32,
                (self.offset - start) as i32,
            );
        }

        // 2. Identifiers, keywords, and reserved words: `[a-zA-Z_][0-9a-zA-Z_]*`
        if is_ident_start(b) {
            self.offset = start + 1;
            self.skip_ident_continue_run();
            let word = &self.text[start..self.offset];
            let kind = classify_identifier(word);
            return RawToken::new(kind, start as i32, (self.offset - start) as i32);
        }

        // 3. Private identifiers and `$` keywords: `$[0-9a-zA-Z_]*`
        if b == b'$' {
            self.offset = start + 1;
            self.skip_ident_continue_run();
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
                    self.offset = start + 2;
                    self.skip_ident_continue_run();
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
                    self.skip_line_comment_body();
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
        let bytes = self.text;
        let len = bytes.len();
        let mut i = self.offset;
        let mut saw_star = false;
        while i < len {
            if !saw_star {
                while i < len && bytes[i] != b'*' {
                    i += 1;
                }
                if i >= len {
                    break;
                }
                i += 1;
                saw_star = true;
            } else {
                let c = bytes[i];
                i += 1;
                if c == b'/' {
                    self.offset = i;
                    return RawToken::new(
                        TokenKind::BlockComment,
                        start as i32,
                        (i - start) as i32,
                    );
                }
                saw_star = false;
            }
        }
        self.offset = len;
        RawToken::new(TokenKind::EndOfFile, start as i32, 0)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    fn lex_block_comment_avx2(&mut self, start: usize) -> RawToken {
        let bytes = self.text;
        let len = bytes.len();
        let mut i = self.offset;
        let mut saw_star = false;
        while i < len {
            if !saw_star {
                i = scan_until_byte_avx2(bytes, i, b'*');
                if i >= len {
                    break;
                }
                i += 1;
                saw_star = true;
            } else {
                let c = bytes[i];
                i += 1;
                if c == b'/' {
                    self.offset = i;
                    return RawToken::new(
                        TokenKind::BlockComment,
                        start as i32,
                        (i - start) as i32,
                    );
                }
                saw_star = false;
            }
        }
        self.offset = len;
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

// Character classification LUT:
// bit 0: whitespace [ \t\n\r]
// bit 1: ident start [a-zA-Z_]
// bit 2: ident continue [0-9a-zA-Z_]
const CC_WS: u8 = 1 << 0;
const CC_IDENT_START: u8 = 1 << 1;
const CC_IDENT_CONT: u8 = 1 << 2;

const CHAR_CLASS: [u8; 256] = {
    let mut t = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let b = i as u8;
        let mut flags = 0u8;
        if b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' {
            flags |= CC_WS;
        }
        if (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || b == b'_' {
            flags |= CC_IDENT_START | CC_IDENT_CONT;
        }
        if b >= b'0' && b <= b'9' {
            flags |= CC_IDENT_CONT;
        }
        t[i] = flags;
        i += 1;
    }
    t
};

#[inline]
fn is_sksl_whitespace(b: u8) -> bool {
    (CHAR_CLASS[b as usize] & CC_WS) != 0
}

#[inline]
fn is_ident_start(b: u8) -> bool {
    (CHAR_CLASS[b as usize] & CC_IDENT_START) != 0
}

#[inline]
fn is_ident_continue(b: u8) -> bool {
    (CHAR_CLASS[b as usize] & CC_IDENT_CONT) != 0
}

#[cfg(target_arch = "x86_64")]
#[inline]
#[target_feature(enable = "avx2")]
fn load_m256i(b: &[u8; 32]) -> core::arch::x86_64::__m256i {
    let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
    let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    let q2 = i64::from_ne_bytes([b[16], b[17], b[18], b[19], b[20], b[21], b[22], b[23]]);
    let q3 = i64::from_ne_bytes([b[24], b[25], b[26], b[27], b[28], b[29], b[30], b[31]]);
    core::arch::x86_64::_mm256_setr_epi64x(q0, q1, q2, q3)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn scan_whitespace_avx2(bytes: &[u8], mut i: usize) -> usize {
    use core::arch::x86_64::*;
    let v_sp = _mm256_set1_epi8(b' ' as i8);
    let v_tab = _mm256_set1_epi8(b'\t' as i8);
    let v_nl = _mm256_set1_epi8(b'\n' as i8);
    let v_cr = _mm256_set1_epi8(b'\r' as i8);
    let len = bytes.len();
    while i + 32 <= len {
        let chunk: &[u8; 32] = bytes[i..i + 32].try_into().unwrap();
        let v = load_m256i(chunk);
        let m1 = _mm256_or_si256(_mm256_cmpeq_epi8(v, v_sp), _mm256_cmpeq_epi8(v, v_tab));
        let m2 = _mm256_or_si256(_mm256_cmpeq_epi8(v, v_nl), _mm256_cmpeq_epi8(v, v_cr));
        let non_ws = !(_mm256_movemask_epi8(_mm256_or_si256(m1, m2)) as u32);
        if non_ws != 0 {
            return i + non_ws.trailing_zeros() as usize;
        }
        i += 32;
    }
    while i < len && is_sksl_whitespace(bytes[i]) {
        i += 1;
    }
    i
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn scan_ident_continue_avx2(bytes: &[u8], mut i: usize) -> usize {
    use core::arch::x86_64::*;
    let v_or20 = _mm256_set1_epi8(0x20);
    let v_a_m1 = _mm256_set1_epi8((b'a' - 1) as i8);
    let v_z = _mm256_set1_epi8(b'z' as i8);
    let v_0_m1 = _mm256_set1_epi8((b'0' - 1) as i8);
    let v_9 = _mm256_set1_epi8(b'9' as i8);
    let v_under = _mm256_set1_epi8(b'_' as i8);
    let len = bytes.len();
    while i + 32 <= len {
        let chunk: &[u8; 32] = bytes[i..i + 32].try_into().unwrap();
        let v = load_m256i(chunk);
        let v_lo = _mm256_or_si256(v, v_or20);
        let is_alpha =
            _mm256_andnot_si256(_mm256_cmpgt_epi8(v_lo, v_z), _mm256_cmpgt_epi8(v_lo, v_a_m1));
        let is_digit =
            _mm256_andnot_si256(_mm256_cmpgt_epi8(v, v_9), _mm256_cmpgt_epi8(v, v_0_m1));
        let is_ident = _mm256_or_si256(
            _mm256_or_si256(is_alpha, is_digit),
            _mm256_cmpeq_epi8(v, v_under),
        );
        let non_ident = !(_mm256_movemask_epi8(is_ident) as u32);
        if non_ident != 0 {
            return i + non_ident.trailing_zeros() as usize;
        }
        i += 32;
    }
    while i < len && is_ident_continue(bytes[i]) {
        i += 1;
    }
    i
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
fn scan_until_byte_avx2(bytes: &[u8], mut i: usize, needle: u8) -> usize {
    use core::arch::x86_64::*;
    let v_needle = _mm256_set1_epi8(needle as i8);
    let len = bytes.len();
    while i + 32 <= len {
        let chunk: &[u8; 32] = bytes[i..i + 32].try_into().unwrap();
        let v = load_m256i(chunk);
        let mask = _mm256_movemask_epi8(_mm256_cmpeq_epi8(v, v_needle)) as u32;
        if mask != 0 {
            return i + mask.trailing_zeros() as usize;
        }
        i += 32;
    }
    while i < len && bytes[i] != needle {
        i += 1;
    }
    i
}

#[inline]
fn classify_identifier(word: &[u8]) -> TokenKind {
    // Fast reject: all keywords and reserved words are lowercase ASCII [a..=w] with len >= 2.
    let len = word.len();
    if len < 2 {
        return TokenKind::Identifier;
    }
    match word[0] {
        b'a' => match word {
            b"asm" | b"atomic" | b"attribute" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'b' => match word {
            b"break" => TokenKind::Break,
            b"buffer" => TokenKind::Buffer,
            _ => TokenKind::Identifier,
        },
        b'c' => match word {
            b"case" => TokenKind::Case,
            b"const" => TokenKind::Const,
            b"continue" => TokenKind::Continue,
            b"cast" | b"class" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'd' => match word {
            b"do" => TokenKind::Do,
            b"default" => TokenKind::Default,
            b"discard" => TokenKind::Discard,
            b"double" | b"dvec2" | b"dvec3" | b"dvec4" | b"dmat2" | b"dmat3" | b"dmat4"
            | b"dmat2x2" | b"dmat2x3" | b"dmat2x4" | b"dmat3x2" | b"dmat3x3" | b"dmat3x4"
            | b"dmat4x2" | b"dmat4x3" | b"dmat4x4" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'e' => match word {
            b"else" => TokenKind::Else,
            b"enum" | b"extern" | b"external" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'f' => match word {
            b"for" => TokenKind::For,
            b"flat" => TokenKind::Flat,
            b"false" => TokenKind::FalseLiteral,
            b"fixed" | b"fvec2" | b"fvec3" | b"fvec4" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'g' => {
            if word.starts_with(b"gl_") || word == b"goto" {
                TokenKind::Reserved
            } else {
                TokenKind::Identifier
            }
        }
        b'h' => match word {
            b"highp" => TokenKind::HighP,
            b"hvec2" | b"hvec3" | b"hvec4" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'i' => match word {
            b"if" => TokenKind::If,
            b"in" => TokenKind::In,
            b"inout" => TokenKind::InOut,
            b"inline" => TokenKind::Inline,
            b"input" | b"interface" | b"invariant" | b"isubpassInput" | b"isubpassInputMS" => {
                TokenKind::Reserved
            }
            _ => {
                if is_reserved_image_or_sampler_i(word) {
                    TokenKind::Reserved
                } else {
                    TokenKind::Identifier
                }
            }
        },
        b'l' => match word {
            b"lowp" => TokenKind::LowP,
            b"layout" => TokenKind::Layout,
            b"long" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'm' => {
            if word == b"mediump" {
                TokenKind::MediumP
            } else {
                TokenKind::Identifier
            }
        }
        b'n' => match word {
            b"noinline" => TokenKind::NoInline,
            b"noperspective" => TokenKind::NoPerspective,
            b"namespace" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'o' => match word {
            b"out" => TokenKind::Out,
            b"output" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'p' => match word {
            b"pixel_local" => TokenKind::PixelLocal,
            b"packed" | b"precision" | b"public" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'r' => match word {
            b"return" => TokenKind::Return,
            b"readonly" => TokenKind::ReadOnly,
            _ => TokenKind::Identifier,
        },
        b's' => match word {
            b"struct" => TokenKind::Struct,
            b"switch" => TokenKind::Switch,
            b"sizeof" | b"static" | b"superp" => TokenKind::Reserved,
            _ => {
                if let Some(rest) = word.strip_prefix(b"sampler") {
                    if is_reserved_sampler_suffix(rest) {
                        return TokenKind::Reserved;
                    }
                }
                TokenKind::Identifier
            }
        },
        b't' => match word {
            b"true" => TokenKind::TrueLiteral,
            b"template" | b"this" | b"typedef" => TokenKind::Reserved,
            _ => {
                if let Some(rest) = word.strip_prefix(b"texture") {
                    if is_reserved_texture_suffix(rest) {
                        return TokenKind::Reserved;
                    }
                }
                TokenKind::Identifier
            }
        },
        b'u' => match word {
            b"uniform" => TokenKind::Uniform,
            b"union" | b"unsigned" | b"using" | b"usubpassInput" | b"usubpassInputMS" => {
                TokenKind::Reserved
            }
            _ => {
                if is_reserved_image_or_sampler_u(word) {
                    TokenKind::Reserved
                } else {
                    TokenKind::Identifier
                }
            }
        },
        b'v' => match word {
            b"varying" | b"volatile" => TokenKind::Reserved,
            _ => TokenKind::Identifier,
        },
        b'w' => match word {
            b"while" => TokenKind::While,
            b"workgroup" => TokenKind::Workgroup,
            b"writeonly" => TokenKind::WriteOnly,
            _ => TokenKind::Identifier,
        },
        _ => TokenKind::Identifier,
    }
}

#[inline]
fn is_full_image_suffix(rest: &[u8]) -> bool {
    matches!(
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
    )
}

#[inline]
fn is_reserved_image_or_sampler_i(word: &[u8]) -> bool {
    if let Some(rest) = word.strip_prefix(b"image") {
        return is_full_image_suffix(rest);
    }
    if let Some(rest) = word.strip_prefix(b"iimage") {
        return is_full_image_suffix(rest);
    }
    if let Some(rest) = word.strip_prefix(b"isampler") {
        return is_full_image_suffix(rest);
    }
    if let Some(rest) = word.strip_prefix(b"itexture") {
        return is_full_image_suffix(rest);
    }
    false
}

#[inline]
fn is_reserved_image_or_sampler_u(word: &[u8]) -> bool {
    if let Some(rest) = word.strip_prefix(b"uimage") {
        return is_full_image_suffix(rest);
    }
    if let Some(rest) = word.strip_prefix(b"usampler") {
        return is_full_image_suffix(rest);
    }
    if let Some(rest) = word.strip_prefix(b"utexture") {
        return is_full_image_suffix(rest);
    }
    false
}

#[inline]
fn is_reserved_sampler_suffix(rest: &[u8]) -> bool {
    matches!(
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
    )
}

#[inline]
fn is_reserved_texture_suffix(rest: &[u8]) -> bool {
    matches!(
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
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lut_char_classes_all_256_bytes() {
        for b in 0u8..=255 {
            assert_eq!(
                is_sksl_whitespace(b),
                matches!(b, b' ' | b'\t' | b'\n' | b'\r'),
                "ws mismatch for byte {b}"
            );
            assert_eq!(
                is_ident_start(b),
                b.is_ascii_alphabetic() || b == b'_',
                "ident_start mismatch for byte {b}"
            );
            assert_eq!(
                is_ident_continue(b),
                b.is_ascii_alphanumeric() || b == b'_',
                "ident_continue mismatch for byte {b}"
            );
        }
    }

    #[test]
    fn test_next_non_whitespace_matches_next_token_loop() {
        let samples: &[&[u8]] = &[
            b"                                        float very_long_graphite_identifier_name_over_32_bytes = 1.0;",
            b"// a very long line comment that exceeds thirty-two bytes easily\n/* a very long block comment * with stars *** and more text over 32 bytes */ half4 main(float2 p) { return half4(1); }",
            b"/*/***/ int x;",
            b"/* unterminated block comment longer than thirty-two bytes without closing",
            b"1e+x 0xG $pure $es3 $export $foo sampler2D texture2D sampler2DShadow image2D gl_Position float4",
        ];

        for &src in samples {
            let mut l1 = Lexer::new(src);
            let mut l2 = Lexer::new(src);
            loop {
                let t1 = loop {
                    let t = l1.next_token();
                    if t.kind != TokenKind::Whitespace as u8
                        && t.kind != TokenKind::LineComment as u8
                        && t.kind != TokenKind::BlockComment as u8
                    {
                        break t;
                    }
                };
                let t2 = l2.next_non_whitespace_token();
                assert_eq!(t1, t2);
                assert_eq!(l1.offset(), l2.offset());
                if t1.kind == TokenKind::EndOfFile as u8 {
                    break;
                }
            }
        }
    }

    #[test]
    fn test_classify_identifier_keywords_and_reserved() {
        assert_eq!(classify_identifier(b"float4"), TokenKind::Identifier);
        assert_eq!(classify_identifier(b"half4"), TokenKind::Identifier);
        assert_eq!(classify_identifier(b"sampler2D"), TokenKind::Identifier);
        assert_eq!(classify_identifier(b"texture2D"), TokenKind::Identifier);
        assert_eq!(classify_identifier(b"x"), TokenKind::Identifier);
        assert_eq!(classify_identifier(b"gl_Position"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"sampler2DShadow"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"image2D"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"utextureCubeArray"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"dmat4x4"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"isubpassInputMS"), TokenKind::Reserved);
        assert_eq!(classify_identifier(b"return"), TokenKind::Return);
        assert_eq!(classify_identifier(b"pixel_local"), TokenKind::PixelLocal);
        assert_eq!(classify_identifier(b"noperspective"), TokenKind::NoPerspective);
    }
}
