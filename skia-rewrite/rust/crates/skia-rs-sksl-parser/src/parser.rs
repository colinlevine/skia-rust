//! Complete SkSL recursive-descent parser (`SkSLParser.cpp`) in safe Rust.
//!
//! Operates on raw `&[u8]` slices (matching C++ `std::string_view` so even arbitrary
//! non-UTF-8 bytes in fuzz/error tests are handled safely and byte-for-byte identically).
//!
//! Implements the entire SkSL grammar, token stream & pushback buffer, speculative
//! checkpoints, parse-depth enforcement (`kMaxParseDepth = 50`), `#version` / `#extension`
//! directives, `layout(...)` qualifier parsing, modifier parsing & duplicate detection,
//! all declaration/statement/expression rules (15 precedence levels + `.000r` float swizzles),
//! literal integer/float parsing (`stoi`/`stod`), and byte-for-byte SkSL error diagnostics.

use crate::types::{
    layout_flag, modifier_flag, BlockKind, FfiLayout, FfiModifiers, FfiPosition, OperatorKind,
    ProgramKind, RawToken, TokenKind, VariableStorage, Version, MAX_PARSE_DEPTH,
    POSITION_MAX_OFFSET,
};

/// Opaque handle types representing C++ IR objects owned or borrowed across `ParserHost`.
/// `0` always represents `nullptr`.
pub type ExprHandle = usize;
pub type StmtHandle = usize;
pub type TypeHandle = usize;
pub type VarHandle = usize;
pub type FuncDeclHandle = usize;
pub type SymTabHandle = usize;

/// Mirrors `SkSL::Field` passed to `StructDefinition::Convert` / `InterfaceBlock::Convert`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiParsedField {
    pub pos: FfiPosition,
    pub layout: FfiLayout,
    pub modifier_flags: i32,
    pub name_offset: i32,
    pub name_len: i32,
    pub type_handle: TypeHandle,
}

/// Mirrors `SkSL::ForLoopPositions`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FfiForLoopPositions {
    pub init_pos: FfiPosition,
    pub condition_pos: FfiPosition,
    pub next_pos: FfiPosition,
}

/// Result of `ParserHost::resolve_type`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeLookupStatus {
    FoundValidType = 0,
    NoSuchSymbol = 1,
    SymbolIsNotType = 2,
    VerifyTypeFailed = 3,
}

/// Metadata returned by `ParserHost::resolve_type`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiTypeLookup {
    pub type_handle: TypeHandle,
    pub status: i32,
    pub is_interface_block: bool,
    pub is_invalid_type: bool,
    pub pad: [u8; 2],
}

/// Host abstraction bridging the safe Rust recursive-descent parser to either C++ SkSL IR
/// factories (production FFI) or a pure-Rust mock IR builder (unit tests).
pub trait ParserHost {
    fn lexer_next(&mut self) -> RawToken;
    #[inline]
    fn lexer_next_non_whitespace(&mut self) -> RawToken {
        loop {
            let tok = self.lexer_next();
            if !is_whitespace_token(tok.token_kind()) {
                return tok;
            }
        }
    }
    fn lexer_checkpoint(&self) -> i32;
    fn lexer_rewind(&mut self, offset: i32);

    fn report_error(&mut self, pos: FfiPosition, msg: &[u8]);

    fn push_checkpoint(&mut self) -> usize;
    fn accept_checkpoint(&mut self, id: usize);
    fn rewind_checkpoint(&mut self, id: usize);

    fn set_required_sksl_version(&mut self, version: Version);

    fn is_builtin_type(&self, name: &[u8]) -> bool;
    fn is_type(&self, name: &[u8]) -> bool;
    fn resolve_type(
        &mut self,
        pos: FfiPosition,
        qualifier_range: FfiPosition,
        modifiers: Option<&mut FfiModifiers>,
        name: &[u8],
    ) -> FfiTypeLookup;
    fn invalid_type(&self) -> TypeHandle;
    fn poison_type(&self) -> TypeHandle;

    fn array_type(&mut self, base: TypeHandle, count: i32, pos: FfiPosition) -> TypeHandle;
    fn unsized_array_type(&mut self, base: TypeHandle, pos: FfiPosition) -> TypeHandle;

    fn push_symbol_table(&mut self) -> SymTabHandle;
    fn pop_symbol_table(&mut self);
    fn free_symbol_table(&mut self, symtab: SymTabHandle);
    fn add_decl_params_to_symbol_table(&mut self, decl: FuncDeclHandle, symtab: SymTabHandle);

    fn add_extension(&mut self, pos: FfiPosition, name: &[u8], behavior: &[u8]);
    fn add_modifiers_declaration(&mut self, mods: &FfiModifiers) -> bool;
    fn convert_function_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        name: &[u8],
        params: &[VarHandle],
        start_pos: FfiPosition,
        return_type: TypeHandle,
    ) -> FuncDeclHandle;
    fn add_function_prototype(&mut self, decl: FuncDeclHandle) -> bool;
    fn define_function(&mut self, pos: FfiPosition, decl: FuncDeclHandle, body: StmtHandle)
        -> bool;

    fn add_global_var_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        initializer: ExprHandle,
    );
    fn convert_local_var_declaration(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        var_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        initializer: ExprHandle,
    ) -> StmtHandle;
    fn make_compound_statement(&mut self, existing: StmtHandle, additional: StmtHandle)
        -> StmtHandle;

    fn convert_struct_definition(
        &mut self,
        pos: FfiPosition,
        name: &[u8],
        fields: &[FfiParsedField],
    ) -> TypeHandle;
    fn convert_parameter(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        param_type: TypeHandle,
        name_pos: FfiPosition,
        name: &[u8],
        storage: VariableStorage,
    ) -> VarHandle;
    fn convert_interface_block(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        type_name: &[u8],
        fields: &[FfiParsedField],
        instance_name: &[u8],
        array_size: i64,
    ) -> bool;

    fn make_nop(&mut self) -> StmtHandle;
    fn statement_or_nop(&mut self, pos: FfiPosition, stmt: StmtHandle) -> StmtHandle;
    fn make_block(
        &mut self,
        pos: FfiPosition,
        stmts: &[StmtHandle],
        block_kind: BlockKind,
        symtab: SymTabHandle,
        force_real_block: bool,
    ) -> StmtHandle;
    fn convert_if(
        &mut self,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: StmtHandle,
        if_false: StmtHandle,
    ) -> StmtHandle;
    fn convert_do(&mut self, pos: FfiPosition, body: StmtHandle, test: ExprHandle) -> StmtHandle;
    fn convert_while(&mut self, pos: FfiPosition, test: ExprHandle, body: StmtHandle)
        -> StmtHandle;
    fn convert_for(
        &mut self,
        pos: FfiPosition,
        loop_positions: FfiForLoopPositions,
        initializer: StmtHandle,
        test: ExprHandle,
        next: ExprHandle,
        body: StmtHandle,
        symtab: SymTabHandle,
    ) -> StmtHandle;
    fn convert_switch(
        &mut self,
        pos: FfiPosition,
        value: ExprHandle,
        case_values: &[ExprHandle],
        case_blocks: &[StmtHandle],
        symtab: SymTabHandle,
    ) -> StmtHandle;
    fn make_return(&mut self, pos: FfiPosition, expr: ExprHandle) -> StmtHandle;
    fn make_break(&mut self, pos: FfiPosition) -> StmtHandle;
    fn make_continue(&mut self, pos: FfiPosition) -> StmtHandle;
    fn convert_discard(&mut self, pos: FfiPosition) -> StmtHandle;
    fn convert_expression_statement(&mut self, expr: ExprHandle) -> StmtHandle;

    fn make_poison(&mut self, pos: FfiPosition) -> ExprHandle;
    fn expr_or_poison(&mut self, pos: FfiPosition, expr: ExprHandle) -> ExprHandle;
    fn expr_position(&self, expr: ExprHandle) -> FfiPosition;
    fn set_expr_position(&mut self, expr: ExprHandle, pos: FfiPosition);
    fn expr_is_poison(&self, expr: ExprHandle) -> bool;
    fn expr_get_constant_int(&self, expr: ExprHandle) -> Option<i64>;

    fn instantiate_symbol_ref(&mut self, name: &[u8], pos: FfiPosition) -> ExprHandle;
    fn make_int_literal(&mut self, pos: FfiPosition, val: i64) -> ExprHandle;
    fn make_float_literal(&mut self, pos: FfiPosition, val: f32) -> ExprHandle;
    fn make_bool_literal(&mut self, pos: FfiPosition, val: bool) -> ExprHandle;
    fn convert_binary(
        &mut self,
        pos: FfiPosition,
        left: ExprHandle,
        op: OperatorKind,
        right: ExprHandle,
    ) -> ExprHandle;
    fn convert_ternary(
        &mut self,
        pos: FfiPosition,
        test: ExprHandle,
        if_true: ExprHandle,
        if_false: ExprHandle,
    ) -> ExprHandle;
    fn convert_prefix(
        &mut self,
        pos: FfiPosition,
        op: OperatorKind,
        operand: ExprHandle,
    ) -> ExprHandle;
    fn convert_postfix(
        &mut self,
        pos: FfiPosition,
        operand: ExprHandle,
        op: OperatorKind,
    ) -> ExprHandle;
    fn convert_index(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        index: ExprHandle,
    ) -> ExprHandle;
    fn convert_swizzle_or_field(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        mask: &[u8],
        mask_pos: FfiPosition,
    ) -> ExprHandle;
    fn convert_call(
        &mut self,
        pos: FfiPosition,
        base: ExprHandle,
        args: &[ExprHandle],
    ) -> ExprHandle;

    fn free_expr(&mut self, expr: ExprHandle);
    fn free_stmt(&mut self, stmt: StmtHandle);
    fn free_var(&mut self, var: VarHandle);
}

// ============================================================================
// Pure helper functions (usable standalone and via FFI)
// ============================================================================

fn concat_bytes(parts: &[&[u8]]) -> Vec<u8> {
    let total: usize = parts.iter().map(|p| p.len()).sum();
    let mut out = Vec::with_capacity(total);
    for p in parts {
        out.extend_from_slice(p);
    }
    out
}

/// Exact port of `is_whitespace(Token::Kind)` in `SkSLParser.cpp`.
pub fn is_whitespace_token(kind: TokenKind) -> bool {
    matches!(
        kind,
        TokenKind::Whitespace | TokenKind::LineComment | TokenKind::BlockComment
    )
}

/// Exact port of `parse_modifier_token(Token::Kind)` in `SkSLParser.cpp`.
pub fn parse_modifier_token(kind: TokenKind) -> i32 {
    match kind {
        TokenKind::Uniform => modifier_flag::UNIFORM,
        TokenKind::Const => modifier_flag::CONST,
        TokenKind::In => modifier_flag::IN,
        TokenKind::Out => modifier_flag::OUT,
        TokenKind::InOut => modifier_flag::IN | modifier_flag::OUT,
        TokenKind::Flat => modifier_flag::FLAT,
        TokenKind::NoPerspective => modifier_flag::NO_PERSPECTIVE,
        TokenKind::Pure => modifier_flag::PURE,
        TokenKind::Inline => modifier_flag::INLINE,
        TokenKind::NoInline => modifier_flag::NO_INLINE,
        TokenKind::Highp => modifier_flag::HIGHP,
        TokenKind::Mediump => modifier_flag::MEDIUMP,
        TokenKind::Lowp => modifier_flag::LOWP,
        TokenKind::Export => modifier_flag::EXPORT,
        TokenKind::Es3 => modifier_flag::ES3,
        TokenKind::Workgroup => modifier_flag::WORKGROUP,
        TokenKind::ReadOnly => modifier_flag::READ_ONLY,
        TokenKind::WriteOnly => modifier_flag::WRITE_ONLY,
        TokenKind::Buffer => modifier_flag::BUFFER,
        TokenKind::PixelLocal => modifier_flag::PIXEL_LOCAL,
        _ => modifier_flag::NONE,
    }
}

/// Exact port of `sLayoutTokens` lookup in `Parser::layout()`.
/// Returns `(flag_bit, expects_int_value)`.
pub fn lookup_layout_qualifier(name: &[u8]) -> Option<(i32, bool)> {
    match name {
        b"location" => Some((layout_flag::LOCATION, true)),
        b"offset" => Some((layout_flag::OFFSET, true)),
        b"binding" => Some((layout_flag::BINDING, true)),
        b"texture" => Some((layout_flag::TEXTURE, true)),
        b"sampler" => Some((layout_flag::SAMPLER, true)),
        b"index" => Some((layout_flag::INDEX, true)),
        b"set" => Some((layout_flag::SET, true)),
        b"builtin" => Some((layout_flag::BUILTIN, true)),
        b"input_attachment_index" => Some((layout_flag::INPUT_ATTACHMENT_INDEX, true)),
        b"origin_upper_left" => Some((layout_flag::ORIGIN_UPPER_LEFT, false)),
        b"blend_support_all_equations" => Some((layout_flag::BLEND_SUPPORT_ALL_EQUATIONS, false)),
        b"push_constant" => Some((layout_flag::PUSH_CONSTANT, false)),
        b"color" => Some((layout_flag::COLOR, false)),
        b"vulkan" => Some((layout_flag::VULKAN, false)),
        b"metal" => Some((layout_flag::METAL, false)),
        b"webgpu" => Some((layout_flag::WEBGPU, false)),
        b"direct3d" => Some((layout_flag::DIRECT3D, false)),
        b"rgba8" => Some((layout_flag::RGBA8, false)),
        b"rgba32f" => Some((layout_flag::RGBA32F, false)),
        b"r32f" => Some((layout_flag::R32F, false)),
        b"local_size_x" => Some((layout_flag::LOCAL_SIZE_X, true)),
        b"local_size_y" => Some((layout_flag::LOCAL_SIZE_Y, true)),
        b"local_size_z" => Some((layout_flag::LOCAL_SIZE_Z, true)),
        _ => None,
    }
}

/// Assigns a parsed layout integer value into the matching field of `FfiLayout`.
pub fn apply_layout_int(layout: &mut FfiLayout, flag: i32, value: i32) {
    match flag {
        layout_flag::LOCATION => layout.location = value,
        layout_flag::OFFSET => layout.offset = value,
        layout_flag::BINDING => layout.binding = value,
        layout_flag::INDEX => layout.index = value,
        layout_flag::SET => layout.set = value,
        layout_flag::TEXTURE => layout.texture = value,
        layout_flag::SAMPLER => layout.sampler = value,
        layout_flag::BUILTIN => layout.builtin = value,
        layout_flag::INPUT_ATTACHMENT_INDEX => layout.input_attachment_index = value,
        layout_flag::LOCAL_SIZE_X => layout.local_size_x = value,
        layout_flag::LOCAL_SIZE_Y => layout.local_size_y = value,
        layout_flag::LOCAL_SIZE_Z => layout.local_size_z = value,
        _ => {}
    }
}

/// Exact port of `range_of_at_least_one_char(int start, int end)` in `SkSLParser.cpp`.
pub fn range_of_at_least_one_char(start: i32, end: i32) -> FfiPosition {
    FfiPosition::range(start, end.max(start + 1))
}

/// Exact port of `SkSL::stoi(std::string_view s, SKSL_INT* value)`.
pub fn parse_sksl_int(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() {
        return None;
    }
    let mut bytes = bytes;
    if matches!(bytes.last(), Some(b'u') | Some(b'U')) {
        bytes = &bytes[..bytes.len() - 1];
    }

    let mut i = 0;
    let len = bytes.len();
    while i < len && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    if i == len {
        return Some(0);
    }

    let mut negative = false;
    if bytes[i] == b'+' {
        i += 1;
    } else if bytes[i] == b'-' {
        negative = true;
        i += 1;
    }
    if i >= len {
        return None;
    }

    let base: u64 = if bytes[i] == b'0' {
        if i + 1 < len && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
            i += 2;
            if i >= len || !bytes[i].is_ascii_hexdigit() {
                return None;
            }
            16
        } else {
            8
        }
    } else {
        10
    };

    let digit_start = i;
    let mut acc: u64 = 0;
    while i < len {
        let d = match bytes[i] {
            b'0'..=b'9' => (bytes[i] - b'0') as u64,
            b'a'..=b'f' => (bytes[i] - b'a' + 10) as u64,
            b'A'..=b'F' => (bytes[i] - b'A' + 10) as u64,
            _ => return None,
        };
        if d >= base {
            return None;
        }
        acc = acc.checked_mul(base)?.checked_add(d)?;
        i += 1;
    }
    if i == digit_start {
        return None;
    }
    let final_val = if negative { acc.wrapping_neg() } else { acc };
    if final_val <= 0xFFFF_FFFF {
        Some(final_val as i64)
    } else {
        None
    }
}

/// Exact port of `SkSL::stod(std::string_view s, SKSL_FLOAT* value)`.
pub fn parse_sksl_float(bytes: &[u8]) -> Option<f32> {
    let len = bytes.len();
    let mut i = 0;

    while i < len && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    if i >= len {
        return None;
    }

    let num_start = i;
    if bytes[i] == b'+' || bytes[i] == b'-' {
        i += 1;
    }

    let int_start = i;
    while i < len && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let has_int = i > int_start;

    let mut has_frac = false;
    if i < len && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        has_frac = i > frac_start;
    }

    if !has_int && !has_frac {
        return None;
    }

    if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == exp_start {
            return None;
        }
    }

    // All bytes in `num_start..i` are guaranteed ASCII `[+-0-9.eE]`.
    let slice = std::str::from_utf8(&bytes[num_start..i]).ok()?;
    let val: f32 = slice.parse().ok()?;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

/// Maps assignment operator tokens to `OperatorKind`.
pub fn assignment_op_for_token(kind: TokenKind) -> Option<OperatorKind> {
    match kind {
        TokenKind::Eq => Some(OperatorKind::Eq),
        TokenKind::StarEq => Some(OperatorKind::StarEq),
        TokenKind::SlashEq => Some(OperatorKind::SlashEq),
        TokenKind::PercentEq => Some(OperatorKind::PercentEq),
        TokenKind::PlusEq => Some(OperatorKind::PlusEq),
        TokenKind::MinusEq => Some(OperatorKind::MinusEq),
        TokenKind::ShlEq => Some(OperatorKind::ShlEq),
        TokenKind::ShrEq => Some(OperatorKind::ShrEq),
        TokenKind::BitwiseAndEq => Some(OperatorKind::BitwiseAndEq),
        TokenKind::BitwiseXorEq => Some(OperatorKind::BitwiseXorEq),
        TokenKind::BitwiseOrEq => Some(OperatorKind::BitwiseOrEq),
        _ => None,
    }
}

/// Maps prefix unary operator tokens to `OperatorKind`.
pub fn unary_op_for_token(kind: TokenKind) -> Option<OperatorKind> {
    match kind {
        TokenKind::Plus => Some(OperatorKind::Plus),
        TokenKind::Minus => Some(OperatorKind::Minus),
        TokenKind::LogicalNot => Some(OperatorKind::LogicalNot),
        TokenKind::BitwiseNot => Some(OperatorKind::BitwiseNot),
        TokenKind::PlusPlus => Some(OperatorKind::PlusPlus),
        TokenKind::MinusMinus => Some(OperatorKind::MinusMinus),
        _ => None,
    }
}

// ============================================================================
// Full Recursive-Descent Parser Engine
// ============================================================================

struct VarDeclarationsPrefix {
    pos: FfiPosition,
    modifiers: FfiModifiers,
    var_type: TypeHandle,
    name: RawToken,
}

/// Safe Rust recursive-descent SkSL parser.
pub struct ParserEngine<'a, H: ParserHost> {
    source: &'a [u8],
    kind: ProgramKind,
    pub host: H,
    pub depth: i32,
    pub encountered_fatal_error: bool,
    pub pushback: RawToken,
}

impl<'a, H: ParserHost> ParserEngine<'a, H> {
    pub fn new(source: &'a [u8], kind: ProgramKind, host: H) -> Self {
        Self {
            source,
            kind,
            host,
            depth: 0,
            encountered_fatal_error: false,
            pushback: RawToken::NONE,
        }
    }

    pub fn token_bytes(&self, token: RawToken) -> &'a [u8] {
        if token.offset < 0 || token.length < 0 {
            return &[];
        }
        let start = token.offset as usize;
        let end = start.saturating_add(token.length as usize);
        self.source.get(start..end).unwrap_or(&[])
    }

    pub fn token_position(&self, token: RawToken) -> FfiPosition {
        if token.offset >= 0 {
            FfiPosition::range(token.offset, token.offset + token.length)
        } else {
            FfiPosition::INVALID
        }
    }

    fn error_token(&mut self, token: RawToken, msg: &[u8]) {
        let pos = self.token_position(token);
        self.host.report_error(pos, msg);
    }

    fn error_pos(&mut self, pos: FfiPosition, msg: &[u8]) {
        self.host.report_error(pos, msg);
    }

    fn range_from_pos(&self, start: FfiPosition) -> FfiPosition {
        let offset = if self.pushback.token_kind() != TokenKind::None {
            self.pushback.offset
        } else {
            self.host.lexer_checkpoint()
        };
        FfiPosition::range(start.start_offset, offset)
    }

    fn range_from_token(&self, start: RawToken) -> FfiPosition {
        self.range_from_pos(self.token_position(start))
    }

    fn increase_depth(&mut self, local_depth: &mut i32) -> bool {
        *local_depth += 1;
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            let p = self.peek();
            self.error_token(p, b"exceeded max parse depth");
            self.encountered_fatal_error = true;
            return false;
        }
        true
    }

    fn release_depth(&mut self, local_depth: i32) {
        self.depth -= local_depth;
    }

    #[inline]
    fn process_raw_token(&mut self, token: &mut RawToken) {
        match token.token_kind() {
            TokenKind::PrivateIdentifier => {
                if self.kind.allows_private_identifiers() {
                    token.kind = TokenKind::Identifier as i32;
                } else {
                    let msg = concat_bytes(&[b"name '", self.token_bytes(*token), b"' is reserved"]);
                    self.error_token(*token, &msg);
                    token.kind = TokenKind::Identifier as i32;
                }
            }
            TokenKind::Reserved => {
                let msg = concat_bytes(&[b"name '", self.token_bytes(*token), b"' is reserved"]);
                self.error_token(*token, &msg);
                token.kind = TokenKind::Identifier as i32;
            }
            TokenKind::BadOctal => {
                let msg = concat_bytes(&[
                    b"'",
                    self.token_bytes(*token),
                    b"' is not a valid octal number",
                ]);
                self.error_token(*token, &msg);
            }
            _ => {}
        }
    }

    pub fn next_raw_token(&mut self) -> RawToken {
        if self.pushback.token_kind() != TokenKind::None {
            let tok = self.pushback;
            self.pushback = RawToken::NONE;
            return tok;
        }
        let mut token = self.host.lexer_next();
        self.process_raw_token(&mut token);
        token
    }

    pub fn expect_newline(&mut self) -> bool {
        let token = self.next_raw_token();
        if token.token_kind() == TokenKind::Whitespace {
            let txt = self.token_bytes(token);
            if txt.contains(&b'\r') || txt.contains(&b'\n') {
                return true;
            }
        }
        self.pushback_token(token);
        false
    }

    pub fn next_token(&mut self) -> RawToken {
        if self.pushback.token_kind() != TokenKind::None {
            let tok = self.pushback;
            self.pushback = RawToken::NONE;
            if !is_whitespace_token(tok.token_kind()) {
                return tok;
            }
        }
        let mut token = self.host.lexer_next_non_whitespace();
        self.process_raw_token(&mut token);
        token
    }

    pub fn pushback_token(&mut self, tok: RawToken) {
        debug_assert_eq!(self.pushback.token_kind(), TokenKind::None);
        self.pushback = tok;
    }

    pub fn peek(&mut self) -> RawToken {
        if self.pushback.token_kind() == TokenKind::None {
            self.pushback = self.next_token();
        }
        self.pushback
    }

    pub fn check_next(&mut self, kind: TokenKind) -> Option<RawToken> {
        if self.pushback.token_kind() != TokenKind::None && self.pushback.token_kind() != kind {
            return None;
        }
        let next = self.next_token();
        if next.token_kind() == kind {
            Some(next)
        } else {
            self.pushback_token(next);
            None
        }
    }

    pub fn expect(&mut self, kind: TokenKind, expected: &[u8]) -> Option<RawToken> {
        let next = self.next_token();
        if next.token_kind() == kind {
            Some(next)
        } else {
            let msg = concat_bytes(&[
                b"expected ",
                expected,
                b", but found '",
                self.token_bytes(next),
                b"'",
            ]);
            self.error_token(next, &msg);
            self.encountered_fatal_error = true;
            None
        }
    }

    pub fn expect_identifier(&mut self) -> Option<RawToken> {
        let tok = self.expect(TokenKind::Identifier, b"an identifier")?;
        let text = self.token_bytes(tok);
        if self.host.is_builtin_type(text) {
            let msg = concat_bytes(&[b"expected an identifier, but found type '", text, b"'"]);
            self.error_token(tok, &msg);
            self.encountered_fatal_error = true;
            return None;
        }
        Some(tok)
    }

    pub fn check_identifier(&mut self) -> Option<RawToken> {
        let tok = self.check_next(TokenKind::Identifier)?;
        let text = self.token_bytes(tok);
        if self.host.is_builtin_type(text) {
            self.pushback_token(tok);
            return None;
        }
        Some(tok)
    }

    // ------------------------------------------------------------------------
    // Top-level declarations & directives
    // ------------------------------------------------------------------------

    pub fn parse_declarations(&mut self) {
        self.encountered_fatal_error = false;

        if self.source.len() >= POSITION_MAX_OFFSET {
            self.error_pos(FfiPosition::INVALID, b"program is too large");
            return;
        }

        // Any #version directive must appear as the first thing in a file.
        if self.peek().token_kind() == TokenKind::Directive {
            self.directive(true);
        }

        while !self.encountered_fatal_error {
            match self.peek().token_kind() {
                TokenKind::EndOfFile => return,
                TokenKind::Invalid => {
                    let p = self.peek();
                    self.error_token(p, b"invalid token");
                    return;
                }
                TokenKind::Directive => {
                    self.directive(false);
                }
                _ => {
                    self.declaration();
                }
            }
        }
    }

    pub fn extension_directive(&mut self, start: FfiPosition) {
        let Some(name) = self.expect_identifier() else {
            return;
        };
        if self.expect(TokenKind::Colon, b"':'").is_none() {
            return;
        }
        let Some(behavior) = self.expect(TokenKind::Identifier, b"an identifier") else {
            return;
        };
        if self.expect_newline() {
            let range = self.range_from_pos(start);
            let name_txt = self.token_bytes(name);
            let behavior_txt = self.token_bytes(behavior);
            self.host.add_extension(range, name_txt, behavior_txt);
        } else {
            self.error_pos(start, b"invalid #extension directive");
        }
    }

    pub fn version_directive(&mut self, start: FfiPosition, allow_version: bool) {
        if !allow_version {
            self.error_pos(start, b"#version directive must appear before anything else");
            return;
        }
        let Some(version) = self.int_literal() else {
            return;
        };
        match version {
            100 => self.host.set_required_sksl_version(Version::V100),
            300 => self.host.set_required_sksl_version(Version::V300),
            _ => {
                self.error_pos(start, b"unsupported version number");
                return;
            }
        }
        if !self.expect_newline() {
            self.error_pos(start, b"invalid #version directive");
        }
    }

    pub fn directive(&mut self, allow_version: bool) {
        let Some(start) = self.expect(TokenKind::Directive, b"a directive") else {
            return;
        };
        let text = self.token_bytes(start);
        if text == b"#extension" {
            self.extension_directive(self.token_position(start));
            return;
        }
        if text == b"#version" {
            self.version_directive(self.token_position(start), allow_version);
            return;
        }
        let msg = concat_bytes(&[b"unsupported directive '", text, b"'"]);
        self.error_token(start, &msg);
    }

    pub fn declaration(&mut self) -> bool {
        let start = self.peek();
        if start.token_kind() == TokenKind::Semicolon {
            self.next_token();
            self.error_token(start, b"expected a declaration, but found ';'");
            return false;
        }
        let mut mods = self.modifiers();
        let lookahead = self.peek();
        if lookahead.token_kind() == TokenKind::Identifier
            && !self.host.is_type(self.token_bytes(lookahead))
        {
            return self.interface_block(&mods);
        }
        if lookahead.token_kind() == TokenKind::Semicolon {
            self.next_token();
            return self.host.add_modifiers_declaration(&mods);
        }
        if lookahead.token_kind() == TokenKind::Struct {
            self.struct_var_declaration(self.token_position(start), &mods);
            return true;
        }
        let Some(ty) = self.parse_type(&mut mods) else {
            return false;
        };
        let Some(name) = self.expect_identifier() else {
            return false;
        };
        if self.check_next(TokenKind::LParen).is_some() {
            self.function_declaration_end(self.token_position(start), &mut mods, ty, name)
        } else {
            self.global_var_declaration_end(self.token_position(start), &mods, ty, name);
            true
        }
    }

    fn function_declaration_end(
        &mut self,
        start: FfiPosition,
        mods: &mut FfiModifiers,
        return_type: TypeHandle,
        name: RawToken,
    ) -> bool {
        let lookahead = self.peek();
        let mut valid_params = true;
        let mut params: Vec<VarHandle> = Vec::new();
        if lookahead.token_kind() == TokenKind::RParen {
            // `()`
        } else if lookahead.token_kind() == TokenKind::Identifier
            && self.token_bytes(lookahead) == b"void"
        {
            // `(void)`
            self.next_token();
        } else {
            loop {
                let Some(param) = self.parameter() else {
                    for p in params {
                        if p != 0 {
                            self.host.free_var(p);
                        }
                    }
                    return false;
                };
                valid_params = valid_params && (param != 0);
                params.push(param);
                if self.check_next(TokenKind::Comma).is_none() {
                    break;
                }
            }
        }
        if self.expect(TokenKind::RParen, b"')'").is_none() {
            for p in params {
                if p != 0 {
                    self.host.free_var(p);
                }
            }
            return false;
        }

        let decl = if valid_params {
            let pos = self.range_from_pos(start);
            let name_txt = self.token_bytes(name);
            self.host
                .convert_function_declaration(pos, mods, name_txt, &params, start, return_type)
        } else {
            for p in params {
                if p != 0 {
                    self.host.free_var(p);
                }
            }
            0
        };

        if self.check_next(TokenKind::Semicolon).is_some() {
            if decl == 0 {
                return false;
            }
            self.host.add_function_prototype(decl)
        } else {
            self.define_function(decl)
        }
    }

    fn define_function(&mut self, decl: FuncDeclHandle) -> bool {
        let body_start = self.peek();

        let mut symtab = self.host.push_symbol_table();
        if decl != 0 {
            self.host.add_decl_params_to_symbol_table(decl, symtab);
        }
        let body = self.block(false, Some(&mut symtab)).unwrap_or(0);
        self.host.pop_symbol_table();
        if symtab != 0 {
            self.host.free_symbol_table(symtab);
        }

        if decl == 0 || body == 0 {
            if body != 0 {
                self.host.free_stmt(body);
            }
            return false;
        }

        let pos = self.range_from_token(body_start);
        self.host.define_function(pos, decl, body)
    }

    // ------------------------------------------------------------------------
    // Arrays, initializers, variables, structs, parameters, interface blocks
    // ------------------------------------------------------------------------

    pub fn array_size(&mut self) -> Option<i64> {
        let mut out: i64 = 1;
        let next = self.peek();
        if next.token_kind() == TokenKind::RBracket {
            let pos = self.token_position(next);
            self.error_pos(pos, b"unsized arrays are not permitted here");
            return Some(out);
        }
        let size_expr = self.expression()?;
        if !self.host.expr_is_poison(size_expr) {
            let expr_pos = self.host.expr_position(size_expr);
            match self.host.expr_get_constant_int(size_expr) {
                None => {
                    self.error_pos(expr_pos, b"array size must be an integer");
                    self.host.free_expr(size_expr);
                    return Some(out);
                }
                Some(size) if size > i32::MAX as i64 => {
                    self.error_pos(expr_pos, b"array size out of bounds");
                    self.host.free_expr(size_expr);
                    return Some(out);
                }
                Some(size) if size <= 0 => {
                    self.error_pos(expr_pos, b"array size must be positive");
                    self.host.free_expr(size_expr);
                    return Some(out);
                }
                Some(size) => {
                    out = size;
                }
            }
        }
        self.host.free_expr(size_expr);
        Some(out)
    }

    fn parse_array_dimensions(&mut self, pos: FfiPosition, ty: &mut TypeHandle) -> bool {
        while self.check_next(TokenKind::LBracket).is_some() {
            if self.check_next(TokenKind::RBracket).is_some() {
                if self.kind.allows_unsized_arrays() {
                    let r = self.range_from_pos(pos);
                    *ty = self.host.unsized_array_type(*ty, r);
                } else {
                    let r = self.range_from_pos(pos);
                    self.error_pos(r, b"unsized arrays are not permitted here");
                }
            } else {
                let Some(size) = self.array_size() else {
                    return false;
                };
                if self.expect(TokenKind::RBracket, b"']'").is_none() {
                    return false;
                }
                let r = self.range_from_pos(pos);
                *ty = self.host.array_type(*ty, size as i32, r);
            }
        }
        true
    }

    fn parse_initializer(&mut self) -> Option<ExprHandle> {
        if self.check_next(TokenKind::Eq).is_some() {
            let init = self.assignment_expression()?;
            Some(init)
        } else {
            Some(0)
        }
    }

    fn global_var_declaration_end(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        base_type: TypeHandle,
        name: RawToken,
    ) {
        let mut ty = base_type;
        if !self.parse_array_dimensions(pos, &mut ty) {
            return;
        }
        let Some(initializer) = self.parse_initializer() else {
            return;
        };
        let range = self.range_from_pos(pos);
        let name_pos = self.token_position(name);
        let name_txt = self.token_bytes(name);
        self.host
            .add_global_var_declaration(range, mods, ty, name_pos, name_txt, initializer);

        while self.check_next(TokenKind::Comma).is_some() {
            ty = base_type;
            let Some(ident_name) = self.expect_identifier() else {
                return;
            };
            if !self.parse_array_dimensions(pos, &mut ty) {
                return;
            }
            let Some(another_init) = self.parse_initializer() else {
                return;
            };
            let range2 = self.range_from_token(ident_name);
            let name_pos2 = self.token_position(ident_name);
            let name_txt2 = self.token_bytes(ident_name);
            self.host.add_global_var_declaration(
                range2,
                mods,
                ty,
                name_pos2,
                name_txt2,
                another_init,
            );
        }
        self.expect(TokenKind::Semicolon, b"';'");
    }

    fn local_var_declaration_end(
        &mut self,
        pos: FfiPosition,
        mods: &FfiModifiers,
        base_type: TypeHandle,
        name: RawToken,
    ) -> Option<StmtHandle> {
        let mut ty = base_type;
        if !self.parse_array_dimensions(pos, &mut ty) {
            return None;
        }
        let initializer = self.parse_initializer()?;
        let range = self.range_from_pos(pos);
        let name_pos = self.token_position(name);
        let name_txt = self.token_bytes(name);
        let mut result = self.host.convert_local_var_declaration(
            range,
            mods,
            ty,
            name_pos,
            name_txt,
            initializer,
        );

        loop {
            if self.check_next(TokenKind::Comma).is_none() {
                self.expect(TokenKind::Semicolon, b"';'");
                break;
            }
            ty = base_type;
            let Some(ident_name) = self.expect_identifier() else {
                break;
            };
            if !self.parse_array_dimensions(pos, &mut ty) {
                break;
            }
            let Some(another_init) = self.parse_initializer() else {
                break;
            };
            let range2 = self.range_from_token(ident_name);
            let name_pos2 = self.token_position(ident_name);
            let name_txt2 = self.token_bytes(ident_name);
            let next = self.host.convert_local_var_declaration(
                range2,
                mods,
                ty,
                name_pos2,
                name_txt2,
                another_init,
            );
            result = self.host.make_compound_statement(result, next);
        }

        let full_pos = self.range_from_pos(pos);
        Some(self.host.statement_or_nop(full_pos, result))
    }

    fn var_declarations_prefix(&mut self) -> Option<VarDeclarationsPrefix> {
        let peek_tok = self.peek();
        let pos = self.token_position(peek_tok);
        let mut mods = self.modifiers();
        let var_type = self.parse_type(&mut mods)?;
        let name = self.expect_identifier()?;
        Some(VarDeclarationsPrefix {
            pos,
            modifiers: mods,
            var_type,
            name,
        })
    }

    fn var_declarations(&mut self) -> Option<StmtHandle> {
        let prefix = self.var_declarations_prefix()?;
        self.local_var_declaration_end(prefix.pos, &prefix.modifiers, prefix.var_type, prefix.name)
    }

    fn var_declarations_or_expression_statement(&mut self) -> Option<StmtHandle> {
        let next_tok = self.peek();
        if next_tok.token_kind() == TokenKind::Const {
            return self.var_declarations();
        }
        if matches!(
            next_tok.token_kind(),
            TokenKind::Highp | TokenKind::Mediump | TokenKind::Lowp
        ) || self.host.is_type(self.token_bytes(next_tok))
        {
            let saved_pushback = self.pushback;
            let saved_lexer_offset = self.host.lexer_checkpoint();
            let saved_fatal = self.encountered_fatal_error;
            let cp = self.host.push_checkpoint();

            if let Some(prefix) = self.var_declarations_prefix() {
                self.host.accept_checkpoint(cp);
                return self.local_var_declaration_end(
                    prefix.pos,
                    &prefix.modifiers,
                    prefix.var_type,
                    prefix.name,
                );
            }

            self.host.rewind_checkpoint(cp);
            self.pushback = saved_pushback;
            self.host.lexer_rewind(saved_lexer_offset);
            self.encountered_fatal_error = saved_fatal;
        }
        self.expression_statement()
    }

    fn struct_declaration(&mut self) -> Option<TypeHandle> {
        let mut local_depth = 0;
        let peek_tok = self.peek();
        let start = self.token_position(peek_tok);
        let res = (|| -> Option<TypeHandle> {
            self.expect(TokenKind::Struct, b"'struct'")?;
            let name = self.expect_identifier()?;
            self.expect(TokenKind::LBrace, b"'{'")?;
            if !self.increase_depth(&mut local_depth) {
                return None;
            }
            let mut fields: Vec<FfiParsedField> = Vec::new();
            while self.check_next(TokenKind::RBrace).is_none() {
                let field_start = self.peek();
                let mut mods = self.modifiers();
                let ty = self.parse_type(&mut mods)?;
                loop {
                    let mut actual_type = ty;
                    let member_name = self.expect_identifier()?;
                    while self.check_next(TokenKind::LBracket).is_some() {
                        let size = self.array_size()?;
                        self.expect(TokenKind::RBracket, b"']'")?;
                        let r = self.range_from_pos(self.token_position(field_start));
                        actual_type = self.host.array_type(actual_type, size as i32, r);
                    }
                    fields.push(FfiParsedField {
                        pos: self.range_from_token(field_start),
                        layout: mods.layout,
                        modifier_flags: mods.flags,
                        name_offset: member_name.offset,
                        name_len: member_name.length,
                        type_handle: actual_type,
                    });
                    if self.check_next(TokenKind::Comma).is_none() {
                        break;
                    }
                }
                self.expect(TokenKind::Semicolon, b"';'")?;
            }
            let range = self.range_from_pos(start);
            let name_txt = self.token_bytes(name);
            let ty = self.host.convert_struct_definition(range, name_txt, &fields);
            if ty == 0 {
                None
            } else {
                Some(ty)
            }
        })();
        self.release_depth(local_depth);
        res
    }

    fn struct_var_declaration(&mut self, _start: FfiPosition, mods: &FfiModifiers) {
        let Some(ty) = self.struct_declaration() else {
            return;
        };
        if let Some(name) = self.check_identifier() {
            let r = self.range_from_token(name);
            self.global_var_declaration_end(r, mods, ty, name);
        } else {
            self.expect(TokenKind::Semicolon, b"';'");
        }
    }

    fn parameter(&mut self) -> Option<VarHandle> {
        let peek_tok = self.peek();
        let pos = self.token_position(peek_tok);
        let mut mods = self.modifiers();
        let mut ty = self.parse_type(&mut mods)?;
        let (name_txt, name_pos) = if let Some(name) = self.check_identifier() {
            (self.token_bytes(name), self.token_position(name))
        } else {
            (&[][..], self.range_from_pos(pos))
        };
        if !self.parse_array_dimensions(pos, &mut ty) {
            return None;
        }
        let full_pos = self.range_from_pos(pos);
        let var = self.host.convert_parameter(
            full_pos,
            &mods,
            ty,
            name_pos,
            name_txt,
            VariableStorage::Parameter,
        );
        Some(var)
    }

    // ------------------------------------------------------------------------
    // Layout & Modifiers
    // ------------------------------------------------------------------------

    pub fn layout_int(&mut self) -> i32 {
        if self.expect(TokenKind::Eq, b"'='").is_none() {
            return -1;
        }
        let Some(result_token) = self.expect(TokenKind::IntLiteral, b"a non-negative integer")
        else {
            return -1;
        };
        let frag = self.token_bytes(result_token);
        match parse_sksl_int(frag) {
            Some(v) => v as i32,
            None => {
                let msg = concat_bytes(&[b"value in layout is too large: ", frag]);
                self.error_token(result_token, &msg);
                -1
            }
        }
    }

    pub fn layout_identifier(&mut self) -> &'a [u8] {
        if self.expect(TokenKind::Eq, b"'='").is_none() {
            return &[];
        }
        let Some(result_token) = self.expect_identifier() else {
            return &[];
        };
        self.token_bytes(result_token)
    }

    pub fn layout(&mut self) -> FfiLayout {
        let mut result = FfiLayout::default();
        if self.check_next(TokenKind::Layout).is_some()
            && self.expect(TokenKind::LParen, b"'('").is_some()
        {
            loop {
                let t = self.next_token();
                let text = self.token_bytes(t);
                match lookup_layout_qualifier(text) {
                    None => {
                        let msg = concat_bytes(&[b"'", text, b"' is not a valid layout qualifier"]);
                        self.error_token(t, &msg);
                    }
                    Some((flag, takes_int)) => {
                        if (result.flags & flag) != 0 {
                            let msg = concat_bytes(&[
                                b"layout qualifier '",
                                text,
                                b"' appears more than once",
                            ]);
                            self.error_token(t, &msg);
                        }
                        result.flags |= flag;
                        if takes_int {
                            let val = self.layout_int();
                            apply_layout_int(&mut result, flag, val);
                        }
                    }
                }
                if self.check_next(TokenKind::RParen).is_some() {
                    break;
                }
                if self.expect(TokenKind::Comma, b"','").is_none() {
                    break;
                }
            }
        }
        result
    }

    pub fn modifiers(&mut self) -> FfiModifiers {
        let start = self.peek().offset;
        let layout = self.layout();
        let raw = self.next_raw_token();
        let mut end = raw.offset;
        if !is_whitespace_token(raw.token_kind()) {
            self.pushback_token(raw);
        }
        let mut flags = modifier_flag::NONE;
        loop {
            let p = self.peek();
            let token_flag = parse_modifier_token(p.token_kind());
            if token_flag == modifier_flag::NONE {
                break;
            }
            let modifier = self.next_token();
            let dup = token_flag & flags;
            if dup != 0 {
                let desc = modifier_flag::description(dup);
                let msg = concat_bytes(&[b"'", desc.as_bytes(), b"' appears more than once"]);
                self.error_token(modifier, &msg);
            }
            flags |= token_flag;
            end = self.token_position(modifier).end_offset;
        }
        FfiModifiers {
            pos: FfiPosition::range(start, end),
            layout,
            flags,
        }
    }

    // ------------------------------------------------------------------------
    // Types & Interface Blocks
    // ------------------------------------------------------------------------

    fn find_type(
        &mut self,
        pos: FfiPosition,
        mods: Option<&mut FfiModifiers>,
        name: &[u8],
    ) -> FfiTypeLookup {
        let qualifier_range = match mods {
            Some(ref m) => {
                if m.pos.start_offset == m.pos.end_offset {
                    self.range_from_pos(m.pos)
                } else {
                    m.pos
                }
            }
            None => FfiPosition::INVALID,
        };
        let lookup = self.host.resolve_type(pos, qualifier_range, mods, name);
        match lookup.status {
            1 => {
                let msg = concat_bytes(&[b"no symbol named '", name, b"'"]);
                self.error_pos(pos, &msg);
            }
            2 => {
                let msg = concat_bytes(&[b"symbol '", name, b"' is not a type"]);
                self.error_pos(pos, &msg);
            }
            _ => {}
        }
        lookup
    }

    fn parse_type(&mut self, mods: &mut FfiModifiers) -> Option<TypeHandle> {
        let type_tok = self.expect(TokenKind::Identifier, b"a type")?;
        let type_text = self.token_bytes(type_tok);
        if !self.host.is_type(type_text) {
            let msg = concat_bytes(&[b"no type named '", type_text, b"'"]);
            self.error_token(type_tok, &msg);
            return Some(self.host.invalid_type());
        }
        let type_pos = self.token_position(type_tok);
        let lookup = self.find_type(type_pos, Some(mods), type_text);
        if lookup.is_interface_block {
            let msg = concat_bytes(&[b"expected a type, found '", type_text, b"'"]);
            self.error_token(type_tok, &msg);
            return Some(self.host.invalid_type());
        }
        if lookup.is_invalid_type {
            self.error_token(type_tok, b"invalid type");
            return Some(lookup.type_handle);
        }
        let mut result = lookup.type_handle;
        while let Some(bracket) = self.check_next(TokenKind::LBracket) {
            if self.check_next(TokenKind::RBracket).is_some() {
                if self.kind.allows_unsized_arrays() {
                    let r = self.range_from_token(type_tok);
                    result = self.host.unsized_array_type(result, r);
                } else {
                    let r = self.range_from_token(bracket);
                    self.error_pos(r, b"unsized arrays are not permitted here");
                }
            } else {
                let size = self.array_size()?;
                self.expect(TokenKind::RBracket, b"']'");
                let r = self.range_from_token(type_tok);
                result = self.host.array_type(result, size as i32, r);
            }
        }
        Some(result)
    }

    fn interface_block(&mut self, mods: &FfiModifiers) -> bool {
        let Some(type_name) = self.expect_identifier() else {
            return false;
        };
        if self.peek().token_kind() != TokenKind::LBrace {
            let msg = concat_bytes(&[b"no type named '", self.token_bytes(type_name), b"'"]);
            self.error_token(type_name, &msg);
            return false;
        }
        self.next_token();
        let mut fields: Vec<FfiParsedField> = Vec::new();
        while self.check_next(TokenKind::RBrace).is_none() {
            let peek_tok = self.peek();
            let field_pos = self.token_position(peek_tok);
            let mut field_mods = self.modifiers();
            let Some(ty) = self.parse_type(&mut field_mods) else {
                return false;
            };
            loop {
                let Some(field_name) = self.expect_identifier() else {
                    return false;
                };
                let mut actual_type = ty;
                if self.check_next(TokenKind::LBracket).is_some() {
                    let size_tok = self.peek();
                    if size_tok.token_kind() != TokenKind::RBracket {
                        let Some(size) = self.array_size() else {
                            return false;
                        };
                        actual_type = self.host.array_type(
                            actual_type,
                            size as i32,
                            self.token_position(type_name),
                        );
                    } else if self.kind.allows_unsized_arrays() {
                        actual_type = self
                            .host
                            .unsized_array_type(actual_type, self.token_position(type_name));
                    } else {
                        self.error_token(size_tok, b"unsized arrays are not permitted here");
                    }
                    self.expect(TokenKind::RBracket, b"']'");
                }
                fields.push(FfiParsedField {
                    pos: self.range_from_pos(field_pos),
                    layout: field_mods.layout,
                    modifier_flags: field_mods.flags,
                    name_offset: field_name.offset,
                    name_len: field_name.length,
                    type_handle: actual_type,
                });
                if self.check_next(TokenKind::Comma).is_none() {
                    break;
                }
            }
            if self.expect(TokenKind::Semicolon, b"';'").is_none() {
                return false;
            }
        }
        let mut instance_name: &[u8] = &[];
        let mut size: i64 = 0;
        if let Some(inst_tok) = self.check_identifier() {
            instance_name = self.token_bytes(inst_tok);
            if self.check_next(TokenKind::LBracket).is_some() {
                let Some(s) = self.array_size() else {
                    return false;
                };
                size = s;
                self.expect(TokenKind::RBracket, b"']'");
            }
        }
        self.expect(TokenKind::Semicolon, b"';'");
        let type_pos = self.token_position(type_name);
        let type_name_txt = self.token_bytes(type_name);
        self.host.convert_interface_block(
            type_pos,
            mods,
            type_name_txt,
            &fields,
            instance_name,
            size,
        )
    }

    // ------------------------------------------------------------------------
    // Statements
    // ------------------------------------------------------------------------

    pub fn statement(&mut self, braces_introduce_new_scope: bool) -> Option<StmtHandle> {
        let mut local_depth = 0;
        if !self.increase_depth(&mut local_depth) {
            self.release_depth(local_depth);
            return None;
        }
        let res = match self.peek().token_kind() {
            TokenKind::If => self.if_statement(),
            TokenKind::For => self.for_statement(),
            TokenKind::Do => self.do_statement(),
            TokenKind::While => self.while_statement(),
            TokenKind::Switch => self.switch_statement(),
            TokenKind::Return => self.return_statement(),
            TokenKind::Break => self.break_statement(),
            TokenKind::Continue => self.continue_statement(),
            TokenKind::Discard => self.discard_statement(),
            TokenKind::LBrace => self.block(braces_introduce_new_scope, None),
            TokenKind::Semicolon => {
                self.next_token();
                Some(self.host.make_nop())
            }
            TokenKind::Const => self.var_declarations(),
            TokenKind::Highp | TokenKind::Mediump | TokenKind::Lowp | TokenKind::Identifier => {
                self.var_declarations_or_expression_statement()
            }
            _ => self.expression_statement(),
        };
        self.release_depth(local_depth);
        res
    }

    fn if_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::If, b"'if'")?;
        self.expect(TokenKind::LParen, b"'('")?;
        let test = self.expression()?;
        if self.expect(TokenKind::RParen, b"')'").is_none() {
            self.host.free_expr(test);
            return None;
        }
        let Some(if_true) = self.statement(true) else {
            self.host.free_expr(test);
            return None;
        };
        let mut if_false: StmtHandle = 0;
        if self.check_next(TokenKind::Else).is_some() {
            let Some(f) = self.statement(true) else {
                self.host.free_expr(test);
                self.host.free_stmt(if_true);
                return None;
            };
            if_false = f;
        }
        let pos = self.range_from_token(start);
        let stmt = self.host.convert_if(pos, test, if_true, if_false);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn do_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Do, b"'do'")?;
        let body = self.statement(true)?;
        if self.expect(TokenKind::While, b"'while'").is_none() {
            self.host.free_stmt(body);
            return None;
        }
        if self.expect(TokenKind::LParen, b"'('").is_none() {
            self.host.free_stmt(body);
            return None;
        }
        let Some(test) = self.expression() else {
            self.host.free_stmt(body);
            return None;
        };
        if self.expect(TokenKind::RParen, b"')'").is_none() {
            self.host.free_stmt(body);
            self.host.free_expr(test);
            return None;
        }
        if self.expect(TokenKind::Semicolon, b"';'").is_none() {
            self.host.free_stmt(body);
            self.host.free_expr(test);
            return None;
        }
        let pos = self.range_from_token(start);
        let stmt = self.host.convert_do(pos, body, test);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn while_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::While, b"'while'")?;
        self.expect(TokenKind::LParen, b"'('")?;
        let test = self.expression()?;
        if self.expect(TokenKind::RParen, b"')'").is_none() {
            self.host.free_expr(test);
            return None;
        }
        let Some(body) = self.statement(true) else {
            self.host.free_expr(test);
            return None;
        };
        let pos = self.range_from_token(start);
        let stmt = self.host.convert_while(pos, test, body);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn switch_case_body(
        &mut self,
        values: &mut Vec<ExprHandle>,
        case_blocks: &mut Vec<StmtHandle>,
        case_value: ExprHandle,
    ) -> bool {
        if self.expect(TokenKind::Colon, b"':'").is_none() {
            if case_value != 0 {
                self.host.free_expr(case_value);
            }
            return false;
        }
        let mut stmts: Vec<StmtHandle> = Vec::new();
        while !matches!(
            self.peek().token_kind(),
            TokenKind::RBrace | TokenKind::Case | TokenKind::Default
        ) {
            let Some(s) = self.statement(true) else {
                for st in stmts {
                    self.host.free_stmt(st);
                }
                if case_value != 0 {
                    self.host.free_expr(case_value);
                }
                return false;
            };
            stmts.push(s);
        }
        values.push(case_value);
        let block = self.host.make_block(
            FfiPosition::INVALID,
            &stmts,
            BlockKind::UnbracedBlock,
            0,
            false,
        );
        case_blocks.push(block);
        true
    }

    fn switch_case(
        &mut self,
        values: &mut Vec<ExprHandle>,
        case_blocks: &mut Vec<StmtHandle>,
    ) -> bool {
        if self.expect(TokenKind::Case, b"'case'").is_none() {
            return false;
        }
        let Some(case_value) = self.expression() else {
            return false;
        };
        self.switch_case_body(values, case_blocks, case_value)
    }

    fn switch_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Switch, b"'switch'")?;
        self.expect(TokenKind::LParen, b"'('")?;
        let value = self.expression()?;
        if self.expect(TokenKind::RParen, b"')'").is_none() {
            self.host.free_expr(value);
            return None;
        }
        if self.expect(TokenKind::LBrace, b"'{'").is_none() {
            self.host.free_expr(value);
            return None;
        }

        let mut values: Vec<ExprHandle> = Vec::new();
        let mut case_blocks: Vec<StmtHandle> = Vec::new();
        let symtab = self.host.push_symbol_table();

        let ok = (|| -> bool {
            while self.peek().token_kind() == TokenKind::Case {
                if !self.switch_case(&mut values, &mut case_blocks) {
                    return false;
                }
            }
            if self.check_next(TokenKind::Default).is_some()
                && !self.switch_case_body(&mut values, &mut case_blocks, 0)
            {
                return false;
            }
            self.expect(TokenKind::RBrace, b"'}'").is_some()
        })();

        self.host.pop_symbol_table();

        if !ok {
            self.host.free_expr(value);
            for v in values {
                if v != 0 {
                    self.host.free_expr(v);
                }
            }
            for b in case_blocks {
                if b != 0 {
                    self.host.free_stmt(b);
                }
            }
            self.host.free_symbol_table(symtab);
            return None;
        }

        let pos = self.range_from_token(start);
        let stmt = self
            .host
            .convert_switch(pos, value, &values, &case_blocks, symtab);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn for_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::For, b"'for'")?;
        let lparen = self.expect(TokenKind::LParen, b"'('")?;

        let symtab = self.host.push_symbol_table();
        let mut initializer: StmtHandle = 0;
        let mut test: ExprHandle = 0;
        let mut next: ExprHandle = 0;
        let mut body: StmtHandle = 0;
        let mut first_semi_offset: i32 = 0;
        let mut second_semi = RawToken::NONE;
        let mut rparen = RawToken::NONE;

        let ok = (|| -> bool {
            if self.peek().token_kind() == TokenKind::Semicolon {
                first_semi_offset = self.next_token().offset;
            } else {
                let Some(init) = self.var_declarations_or_expression_statement() else {
                    return false;
                };
                initializer = init;
                first_semi_offset = self.host.lexer_checkpoint() - 1;
            }
            if self.peek().token_kind() != TokenKind::Semicolon {
                let Some(t) = self.expression() else {
                    return false;
                };
                test = t;
            }
            let Some(s2) = self.expect(TokenKind::Semicolon, b"';'") else {
                return false;
            };
            second_semi = s2;
            if self.peek().token_kind() != TokenKind::RParen {
                let Some(n) = self.expression() else {
                    return false;
                };
                next = n;
            }
            let Some(rp) = self.expect(TokenKind::RParen, b"')'") else {
                return false;
            };
            rparen = rp;
            let Some(b) = self.statement(false) else {
                return false;
            };
            body = b;
            true
        })();

        self.host.pop_symbol_table();

        if !ok {
            if initializer != 0 {
                self.host.free_stmt(initializer);
            }
            if test != 0 {
                self.host.free_expr(test);
            }
            if next != 0 {
                self.host.free_expr(next);
            }
            if body != 0 {
                self.host.free_stmt(body);
            }
            self.host.free_symbol_table(symtab);
            return None;
        }

        let pos = self.range_from_token(start);
        let loop_positions = FfiForLoopPositions {
            init_pos: range_of_at_least_one_char(lparen.offset + 1, first_semi_offset),
            condition_pos: range_of_at_least_one_char(first_semi_offset + 1, second_semi.offset),
            next_pos: range_of_at_least_one_char(second_semi.offset + 1, rparen.offset),
        };
        let stmt = self
            .host
            .convert_for(pos, loop_positions, initializer, test, next, body, symtab);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn return_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Return, b"'return'")?;
        let mut expr: ExprHandle = 0;
        if self.peek().token_kind() != TokenKind::Semicolon {
            expr = self.expression()?;
        }
        if self.expect(TokenKind::Semicolon, b"';'").is_none() {
            if expr != 0 {
                self.host.free_expr(expr);
            }
            return None;
        }
        let pos = self.range_from_token(start);
        Some(self.host.make_return(pos, expr))
    }

    fn break_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Break, b"'break'")?;
        self.expect(TokenKind::Semicolon, b"';'")?;
        Some(self.host.make_break(self.token_position(start)))
    }

    fn continue_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Continue, b"'continue'")?;
        self.expect(TokenKind::Semicolon, b"';'")?;
        Some(self.host.make_continue(self.token_position(start)))
    }

    fn discard_statement(&mut self) -> Option<StmtHandle> {
        let start = self.expect(TokenKind::Discard, b"'discard'")?;
        self.expect(TokenKind::Semicolon, b"';'")?;
        let pos = self.token_position(start);
        let stmt = self.host.convert_discard(pos);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    fn block(
        &mut self,
        introduce_new_scope: bool,
        adopt_existing: Option<&mut SymTabHandle>,
    ) -> Option<StmtHandle> {
        debug_assert!(!(introduce_new_scope && adopt_existing.is_some()));

        let mut local_depth = 0;
        let Some(start) = self.expect(TokenKind::LBrace, b"'{'") else {
            return None;
        };
        if !self.increase_depth(&mut local_depth) {
            self.release_depth(local_depth);
            return None;
        }

        let mut new_symtab: SymTabHandle = 0;
        if introduce_new_scope {
            new_symtab = self.host.push_symbol_table();
        }

        let mut stmts: Vec<StmtHandle> = Vec::new();
        let mut ok = true;
        loop {
            match self.peek().token_kind() {
                TokenKind::RBrace => {
                    self.next_token();
                    break;
                }
                TokenKind::EndOfFile => {
                    let p = self.peek();
                    self.error_token(p, b"expected '}', but found end of file");
                    ok = false;
                    break;
                }
                _ => {
                    if let Some(s) = self.statement(true) {
                        stmts.push(s);
                    }
                    if self.encountered_fatal_error {
                        ok = false;
                        break;
                    }
                }
            }
        }

        if introduce_new_scope {
            self.host.pop_symbol_table();
        }
        self.release_depth(local_depth);

        if !ok {
            for s in stmts {
                self.host.free_stmt(s);
            }
            if new_symtab != 0 {
                self.host.free_symbol_table(new_symtab);
            }
            return None;
        }

        let symtab_to_move = if let Some(adopted) = adopt_existing {
            let s = *adopted;
            *adopted = 0;
            s
        } else {
            new_symtab
        };

        let pos = self.range_from_token(start);
        Some(
            self.host
                .make_block(pos, &stmts, BlockKind::BracedScope, symtab_to_move, true),
        )
    }

    fn expression_statement(&mut self) -> Option<StmtHandle> {
        let expr = self.expression()?;
        if self.expect(TokenKind::Semicolon, b"';'").is_none() {
            self.host.free_expr(expr);
            return None;
        }
        let pos = self.host.expr_position(expr);
        let stmt = self.host.convert_expression_statement(expr);
        Some(self.host.statement_or_nop(pos, stmt))
    }

    // ------------------------------------------------------------------------
    // Expressions (15 precedence levels + suffix + term)
    // ------------------------------------------------------------------------

    fn operator_right<F>(
        &mut self,
        local_depth: &mut i32,
        op: OperatorKind,
        right_fn: F,
        expr: &mut ExprHandle,
    ) -> bool
    where
        F: FnOnce(&mut Self) -> Option<ExprHandle>,
    {
        self.next_token();
        if !self.increase_depth(local_depth) {
            return false;
        }
        let Some(right) = right_fn(self) else {
            return false;
        };
        let left_pos = self.host.expr_position(*expr);
        let right_pos = self.host.expr_position(right);
        let pos = left_pos.range_through(right_pos);
        let left = *expr;
        *expr = 0;
        let converted = self.host.convert_binary(pos, left, op, right);
        *expr = self.host.expr_or_poison(pos, converted);
        true
    }

    pub fn expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.assignment_expression()?;
        while self.peek().token_kind() == TokenKind::Comma {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::Comma,
                Self::assignment_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn assignment_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.ternary_expression()?;
        loop {
            let Some(op) = assignment_op_for_token(self.peek().token_kind()) else {
                self.release_depth(local_depth);
                return Some(result);
            };
            if !self.operator_right(
                &mut local_depth,
                op,
                Self::assignment_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn ternary_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let base = self.logical_or_expression()?;
        if self.check_next(TokenKind::Question).is_none() {
            return Some(base);
        }
        if !self.increase_depth(&mut local_depth) {
            self.host.free_expr(base);
            self.release_depth(local_depth);
            return None;
        }
        let Some(true_expr) = self.expression() else {
            self.host.free_expr(base);
            self.release_depth(local_depth);
            return None;
        };
        if self.expect(TokenKind::Colon, b"':'").is_none() {
            self.host.free_expr(base);
            self.host.free_expr(true_expr);
            self.release_depth(local_depth);
            return None;
        }
        let Some(false_expr) = self.assignment_expression() else {
            self.host.free_expr(base);
            self.host.free_expr(true_expr);
            self.release_depth(local_depth);
            return None;
        };
        let pos = self
            .host
            .expr_position(base)
            .range_through(self.host.expr_position(false_expr));
        let converted = self.host.convert_ternary(pos, base, true_expr, false_expr);
        let out = self.host.expr_or_poison(pos, converted);
        self.release_depth(local_depth);
        Some(out)
    }

    pub fn logical_or_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.logical_xor_expression()?;
        while self.peek().token_kind() == TokenKind::LogicalOr {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::LogicalOr,
                Self::logical_xor_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn logical_xor_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.logical_and_expression()?;
        while self.peek().token_kind() == TokenKind::LogicalXor {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::LogicalXor,
                Self::logical_and_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn logical_and_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.bitwise_or_expression()?;
        while self.peek().token_kind() == TokenKind::LogicalAnd {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::LogicalAnd,
                Self::bitwise_or_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn bitwise_or_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.bitwise_xor_expression()?;
        while self.peek().token_kind() == TokenKind::BitwiseOr {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::BitwiseOr,
                Self::bitwise_xor_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn bitwise_xor_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.bitwise_and_expression()?;
        while self.peek().token_kind() == TokenKind::BitwiseXor {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::BitwiseXor,
                Self::bitwise_and_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn bitwise_and_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.equality_expression()?;
        while self.peek().token_kind() == TokenKind::BitwiseAnd {
            if !self.operator_right(
                &mut local_depth,
                OperatorKind::BitwiseAnd,
                Self::equality_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
        self.release_depth(local_depth);
        Some(result)
    }

    pub fn equality_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.relational_expression()?;
        loop {
            let op = match self.peek().token_kind() {
                TokenKind::EqEq => OperatorKind::EqEq,
                TokenKind::Neq => OperatorKind::Neq,
                _ => {
                    self.release_depth(local_depth);
                    return Some(result);
                }
            };
            if !self.operator_right(
                &mut local_depth,
                op,
                Self::relational_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn relational_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.shift_expression()?;
        loop {
            let op = match self.peek().token_kind() {
                TokenKind::Lt => OperatorKind::Lt,
                TokenKind::Gt => OperatorKind::Gt,
                TokenKind::LtEq => OperatorKind::LtEq,
                TokenKind::GtEq => OperatorKind::GtEq,
                _ => {
                    self.release_depth(local_depth);
                    return Some(result);
                }
            };
            if !self.operator_right(&mut local_depth, op, Self::shift_expression, &mut result) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn shift_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.additive_expression()?;
        loop {
            let op = match self.peek().token_kind() {
                TokenKind::Shl => OperatorKind::Shl,
                TokenKind::Shr => OperatorKind::Shr,
                _ => {
                    self.release_depth(local_depth);
                    return Some(result);
                }
            };
            if !self.operator_right(&mut local_depth, op, Self::additive_expression, &mut result) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn additive_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.multiplicative_expression()?;
        loop {
            let op = match self.peek().token_kind() {
                TokenKind::Plus => OperatorKind::Plus,
                TokenKind::Minus => OperatorKind::Minus,
                _ => {
                    self.release_depth(local_depth);
                    return Some(result);
                }
            };
            if !self.operator_right(
                &mut local_depth,
                op,
                Self::multiplicative_expression,
                &mut result,
            ) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn multiplicative_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.unary_expression()?;
        loop {
            let op = match self.peek().token_kind() {
                TokenKind::Star => OperatorKind::Star,
                TokenKind::Slash => OperatorKind::Slash,
                TokenKind::Percent => OperatorKind::Percent,
                _ => {
                    self.release_depth(local_depth);
                    return Some(result);
                }
            };
            if !self.operator_right(&mut local_depth, op, Self::unary_expression, &mut result) {
                if result != 0 {
                    self.host.free_expr(result);
                }
                self.release_depth(local_depth);
                return None;
            }
        }
    }

    pub fn unary_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let start = self.peek();
        let Some(op) = unary_op_for_token(start.token_kind()) else {
            return self.postfix_expression();
        };
        self.next_token();
        if !self.increase_depth(&mut local_depth) {
            self.release_depth(local_depth);
            return None;
        }
        let Some(expr) = self.unary_expression() else {
            self.release_depth(local_depth);
            return None;
        };
        let end_off = self.host.expr_position(expr).end_offset;
        let pos = FfiPosition::range(start.offset, end_off);
        let converted = self.host.convert_prefix(pos, op, expr);
        let out = self.host.expr_or_poison(pos, converted);
        self.release_depth(local_depth);
        Some(out)
    }

    pub fn postfix_expression(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let mut result = self.term()?;
        loop {
            let t = self.peek();
            let is_suffix = match t.token_kind() {
                TokenKind::FloatLiteral => self.token_bytes(t).first() == Some(&b'.'),
                TokenKind::LBracket
                | TokenKind::Dot
                | TokenKind::LParen
                | TokenKind::PlusPlus
                | TokenKind::MinusMinus => true,
                _ => false,
            };
            if !is_suffix {
                self.release_depth(local_depth);
                return Some(result);
            }
            if !self.increase_depth(&mut local_depth) {
                self.host.free_expr(result);
                self.release_depth(local_depth);
                return None;
            }
            let Some(next_res) = self.suffix(result) else {
                self.release_depth(local_depth);
                return None;
            };
            result = next_res;
        }
    }

    fn suffix(&mut self, base: ExprHandle) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let next = self.next_token();
        if !self.increase_depth(&mut local_depth) {
            self.host.free_expr(base);
            self.release_depth(local_depth);
            return None;
        }

        let base_pos = self.host.expr_position(base);
        let res = match next.token_kind() {
            TokenKind::LBracket => {
                if self.check_next(TokenKind::RBracket).is_some() {
                    let err_pos = self.range_from_token(next);
                    self.error_pos(err_pos, b"missing index in '[]'");
                    let pos = self.range_from_pos(base_pos);
                    self.host.free_expr(base);
                    Some(self.host.make_poison(pos))
                } else {
                    let Some(index) = self.expression() else {
                        self.host.free_expr(base);
                        self.release_depth(local_depth);
                        return None;
                    };
                    self.expect(
                        TokenKind::RBracket,
                        b"']' to complete array access expression",
                    );
                    let pos = self.range_from_pos(base_pos);
                    let converted = self.host.convert_index(pos, base, index);
                    Some(self.host.expr_or_poison(pos, converted))
                }
            }
            TokenKind::Dot => {
                if let Some(id_text) = self.identifier() {
                    let pos = self.range_from_pos(base_pos);
                    let mask_pos = self.range_from_pos(self.token_position(next).after());
                    let converted = self.host.convert_swizzle_or_field(pos, base, id_text, mask_pos);
                    Some(self.host.expr_or_poison(pos, converted))
                } else {
                    self.suffix_float_swizzle(base, base_pos, next)
                }
            }
            TokenKind::FloatLiteral => self.suffix_float_swizzle(base, base_pos, next),
            TokenKind::LParen => {
                let mut args: Vec<ExprHandle> = Vec::new();
                if self.peek().token_kind() != TokenKind::RParen {
                    loop {
                        let Some(arg) = self.assignment_expression() else {
                            self.host.free_expr(base);
                            for a in args {
                                self.host.free_expr(a);
                            }
                            self.release_depth(local_depth);
                            return None;
                        };
                        args.push(arg);
                        if self.check_next(TokenKind::Comma).is_none() {
                            break;
                        }
                    }
                }
                self.expect(TokenKind::RParen, b"')' to complete function arguments");
                let pos = self.range_from_pos(base_pos);
                let converted = self.host.convert_call(pos, base, &args);
                Some(self.host.expr_or_poison(pos, converted))
            }
            TokenKind::PlusPlus | TokenKind::MinusMinus => {
                let op = if next.token_kind() == TokenKind::PlusPlus {
                    OperatorKind::PlusPlus
                } else {
                    OperatorKind::MinusMinus
                };
                let pos = self.range_from_pos(base_pos);
                let converted = self.host.convert_postfix(pos, base, op);
                Some(self.host.expr_or_poison(pos, converted))
            }
            _ => {
                let msg = concat_bytes(&[
                    b"expected expression suffix, but found '",
                    self.token_bytes(next),
                    b"'",
                ]);
                self.error_token(next, &msg);
                self.host.free_expr(base);
                None
            }
        };

        self.release_depth(local_depth);
        res
    }

    fn suffix_float_swizzle(
        &mut self,
        base: ExprHandle,
        base_pos: FfiPosition,
        next: RawToken,
    ) -> Option<ExprHandle> {
        let raw_field = self.token_bytes(next);
        let field = raw_field.strip_prefix(b".").unwrap_or(raw_field);
        let mut pos = self.range_from_pos(base_pos);
        let tok_pos = self.token_position(next);
        let start = FfiPosition::range(tok_pos.start_offset + 1, tok_pos.end_offset);
        let mut mask_pos = self.range_from_pos(start);
        let id = self.next_raw_token();
        if id.token_kind() == TokenKind::Identifier {
            pos = self.range_from_pos(base_pos);
            mask_pos = self.range_from_pos(start);
            let combined = concat_bytes(&[field, self.token_bytes(id)]);
            let converted = self
                .host
                .convert_swizzle_or_field(pos, base, &combined, mask_pos);
            return Some(self.host.expr_or_poison(pos, converted));
        }
        if field.is_empty() {
            self.error_pos(pos, b"expected field name or swizzle mask after '.'");
            self.host.free_expr(base);
            return Some(self.host.make_poison(pos));
        }
        self.pushback_token(id);
        let converted = self
            .host
            .convert_swizzle_or_field(pos, base, field, mask_pos);
        Some(self.host.expr_or_poison(pos, converted))
    }

    pub fn term(&mut self) -> Option<ExprHandle> {
        let mut local_depth = 0;
        let t = self.peek();
        let res = match t.token_kind() {
            TokenKind::Identifier => {
                if let Some(txt) = self.identifier() {
                    let pos = self.token_position(t);
                    let expr = self.host.instantiate_symbol_ref(txt, pos);
                    Some(self.host.expr_or_poison(pos, expr))
                } else {
                    None
                }
            }
            TokenKind::IntLiteral => {
                let i = self.int_literal().unwrap_or(0);
                let pos = self.token_position(t);
                let expr = self.host.make_int_literal(pos, i);
                Some(self.host.expr_or_poison(pos, expr))
            }
            TokenKind::FloatLiteral => {
                let f = self.float_literal().unwrap_or(0.0);
                let pos = self.token_position(t);
                let expr = self.host.make_float_literal(pos, f);
                Some(self.host.expr_or_poison(pos, expr))
            }
            TokenKind::TrueLiteral | TokenKind::FalseLiteral => {
                let b = self.bool_literal().unwrap_or(false);
                let pos = self.token_position(t);
                let expr = self.host.make_bool_literal(pos, b);
                Some(self.host.expr_or_poison(pos, expr))
            }
            TokenKind::LParen => {
                self.next_token();
                if !self.increase_depth(&mut local_depth) {
                    self.release_depth(local_depth);
                    return None;
                }
                if let Some(result) = self.expression() {
                    self.expect(TokenKind::RParen, b"')' to complete expression");
                    let pos = self.range_from_pos(self.token_position(t));
                    self.host.set_expr_position(result, pos);
                    Some(result)
                } else {
                    None
                }
            }
            _ => {
                self.next_token();
                let msg = concat_bytes(&[
                    b"expected expression, but found '",
                    self.token_bytes(t),
                    b"'",
                ]);
                self.error_token(t, &msg);
                self.encountered_fatal_error = true;
                None
            }
        };
        self.release_depth(local_depth);
        res
    }

    pub fn int_literal(&mut self) -> Option<i64> {
        let t = self.expect(TokenKind::IntLiteral, b"integer literal")?;
        let s = self.token_bytes(t);
        match parse_sksl_int(s) {
            Some(v) => Some(v),
            None => {
                let msg = concat_bytes(&[b"integer is too large: ", s]);
                self.error_token(t, &msg);
                None
            }
        }
    }

    pub fn float_literal(&mut self) -> Option<f32> {
        let t = self.expect(TokenKind::FloatLiteral, b"float literal")?;
        let s = self.token_bytes(t);
        match parse_sksl_float(s) {
            Some(v) => Some(v),
            None => {
                let msg = concat_bytes(&[b"floating-point value is too large: ", s]);
                self.error_token(t, &msg);
                None
            }
        }
    }

    pub fn bool_literal(&mut self) -> Option<bool> {
        let t = self.next_token();
        match t.token_kind() {
            TokenKind::TrueLiteral => Some(true),
            TokenKind::FalseLiteral => Some(false),
            _ => {
                let msg = concat_bytes(&[
                    b"expected 'true' or 'false', but found '",
                    self.token_bytes(t),
                    b"'",
                ]);
                self.error_token(t, &msg);
                None
            }
        }
    }

    pub fn identifier(&mut self) -> Option<&'a [u8]> {
        let t = self.expect(TokenKind::Identifier, b"identifier")?;
        Some(self.token_bytes(t))
    }
}
