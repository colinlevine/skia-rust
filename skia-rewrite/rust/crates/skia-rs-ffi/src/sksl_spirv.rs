//! C++/Rust FFI exports for Phase 3 Module P3.10 (`skia-rs-sksl-spirv`).
//!
//! Thin `extern "C"` wrappers delegating all SPIR-V 1.3 binary code generation
//! to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_spirv`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_spirv::codegen::generate_spirv;
use skia_rs_sksl_spirv::types::{
    BuiltinTypeIds, ExprIr, ExprNode, FieldIr, FuncDeclIr, FunctionSpecialization, IntrinsicKind,
    Layout, NumberKind, OperatorKind, Position, ProgramElementIr, ProgramIr, SpecParamMapping,
    SpirvCaps, SpirvSettings, StmtIr, StmtNode, SwitchCaseIr, TextureAccess, TypeIr, TypeKind,
    VarIr, VariableStorage, INVALID_ID,
};

// ============================================================================
// Raw pointer helpers
// ============================================================================

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len))
    }
}

#[inline]
fn opt_id(id: u32) -> Option<u32> {
    if id == INVALID_ID {
        None
    } else {
        Some(id)
    }
}

// ============================================================================
// #[repr(C)] FFI Descriptor Structs
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvFieldDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub pos: Position,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub type_id: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvTypeDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub display_name_ptr: *const u8,
    pub display_name_len: usize,
    pub pos: Position,
    pub resolved_type: u32,
    pub component_type: u32,
    pub texture_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub bit_width: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub texture_access: i8,
    pub is_depth: bool,
    pub is_arrayed_texture: bool,
    pub is_multisampled: bool,
    pub _pad: [u8; 6],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub pos: Position,
    pub layout: Layout,
    pub type_id: u32,
    pub modifier_flags: i32,
    pub storage: i8,
    pub is_builtin: bool,
    pub _pad: [u8; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvFuncDeclDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub description_ptr: *const u8,
    pub description_len: usize,
    pub pos: Position,
    pub return_type: u32,
    pub intrinsic_kind: i8,
    pub is_main: bool,
    pub has_definition: bool,
    pub _pad: u8,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiSpirvExprKind {
    Binary = 0,
    ConstructorArrayCast = 1,
    ConstructorArray = 2,
    ConstructorStruct = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorMatrixResize = 5,
    ConstructorScalarCast = 6,
    ConstructorSplat = 7,
    ConstructorCompound = 8,
    ConstructorCompoundCast = 9,
    Empty = 10,
    FieldAccess = 11,
    FunctionCall = 12,
    Literal = 13,
    Prefix = 14,
    Postfix = 15,
    Swizzle = 16,
    VariableReference = 17,
    Ternary = 18,
    Index = 19,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvExprDesc {
    pub double_val: f64,
    pub const_int_val: i64,
    pub pos: Position,
    pub expr_type: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub kind: u8,
    pub op: u8,
    pub is_compile_time_constant: bool,
    pub has_constant_value: bool,
    pub has_const_int: bool,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvSwitchCaseDesc {
    pub value: i64,
    pub stmt: u32,
    pub is_default: bool,
    pub _pad: [u8; 3],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiSpirvStmtKind {
    Nop = 0,
    Block = 1,
    Expression = 2,
    Return = 3,
    VarDeclaration = 4,
    If = 5,
    For = 6,
    Do = 7,
    Switch = 8,
    Break = 9,
    Continue = 10,
    Discard = 11,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvStmtDesc {
    pub pos: Position,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub kind: u8,
    pub is_empty: bool,
    pub _pad: [u8; 2],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiSpirvElementKind {
    Extension = 0,
    Function = 1,
    GlobalVar = 2,
    InterfaceBlock = 3,
    Modifiers = 4,
    Other = 5,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvElementDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub pos: Position,
    pub layout: Layout,
    pub a: u32,
    pub b: u32,
    pub kind: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvSpecMappingDesc {
    pub desc_ptr: *const u8,
    pub desc_len: usize,
    pub param_var: u32,
    pub expr_id: u32,
}

pub type FfiWordsCallback = extern "C" fn(ctx: *mut c_void, ptr: *const u32, word_count: usize);
pub type FfiErrorCallback = extern "C" fn(
    ctx: *mut c_void,
    start_offset: i32,
    end_offset: i32,
    msg_ptr: *const u8,
    msg_len: usize,
);

// ============================================================================
// Extern "C" FFI Functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_spirv_program_new() -> *mut c_void {
    Box::into_raw(Box::new(ProgramIr::default())) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_program_free(prog: *mut c_void) {
    if !prog.is_null() {
        drop(Box::from_raw(prog as *mut ProgramIr));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_set_builtins(
    prog: *mut c_void,
    builtins: *const BuiltinTypeIds,
    frag_color_var: u32,
    frag_coord_var: u32,
    clockwise_var: u32,
    secondary_frag_color_var: u32,
    clockwise_decl: u32,
) {
    if prog.is_null() || builtins.is_null() {
        return;
    }
    let p = &mut *(prog as *mut ProgramIr);
    p.builtins = *builtins;
    p.builtin_frag_color_var = opt_id(frag_color_var);
    p.builtin_frag_coord_var = opt_id(frag_coord_var);
    p.builtin_clockwise_var = opt_id(clockwise_var);
    p.builtin_secondary_frag_color_var = opt_id(secondary_frag_color_var);
    p.builtin_clockwise_decl = opt_id(clockwise_decl);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_type(
    prog: *mut c_void,
    desc: *const FfiSpirvTypeDesc,
    fields: *const FfiSpirvFieldDesc,
    field_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let raw_fields = slice_from_raw(fields, field_count);
    let mut field_vec = Vec::with_capacity(raw_fields.len());
    for f in raw_fields {
        field_vec.push(FieldIr {
            pos: f.pos,
            name: str_from_raw(f.name_ptr, f.name_len).to_owned(),
            layout: f.layout,
            modifier_flags: f.modifier_flags,
            type_id: f.type_id,
        });
    }
    let id = p.types.len() as u32;
    p.types.push(TypeIr {
        pos: d.pos,
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        display_name: str_from_raw(d.display_name_ptr, d.display_name_len).to_owned(),
        resolved_type: d.resolved_type,
        component_type: d.component_type,
        texture_type: d.texture_type,
        columns: d.columns,
        rows: d.rows,
        bit_width: d.bit_width,
        dimensions: d.dimensions,
        type_kind: TypeKind::from_i8(d.type_kind),
        number_kind: NumberKind::from_i8(d.number_kind),
        texture_access: TextureAccess::from_i8(d.texture_access),
        is_depth: d.is_depth,
        is_arrayed_texture: d.is_arrayed_texture,
        is_multisampled: d.is_multisampled,
        fields: field_vec,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_var(
    prog: *mut c_void,
    desc: *const FfiSpirvVarDesc,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let id = p.vars.len() as u32;
    p.vars.push(VarIr {
        pos: d.pos,
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        layout: d.layout,
        type_id: d.type_id,
        modifier_flags: d.modifier_flags,
        storage: VariableStorage::from_i8(d.storage),
        is_builtin: d.is_builtin,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_func(
    prog: *mut c_void,
    desc: *const FfiSpirvFuncDeclDesc,
    params: *const u32,
    param_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let id = p.funcs.len() as u32;
    p.funcs.push(FuncDeclIr {
        pos: d.pos,
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        description: str_from_raw(d.description_ptr, d.description_len).to_owned(),
        return_type: d.return_type,
        params: slice_from_raw(params, param_count).to_vec(),
        intrinsic_kind: IntrinsicKind::from_i8(d.intrinsic_kind),
        is_main: d.is_main,
        has_definition: d.has_definition,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_expr(
    prog: *mut c_void,
    desc: *const FfiSpirvExprDesc,
    children: *const u32,
    child_count: usize,
    swizzle: *const i8,
    swizzle_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let child_vec = slice_from_raw(children, child_count).to_vec();
    let swiz_vec = slice_from_raw(swizzle, swizzle_count).to_vec();
    let op = OperatorKind::from_u8(d.op).unwrap_or(OperatorKind::Plus);

    let node = match d.kind {
        0 => ExprNode::Binary {
            op,
            left: d.a,
            right: d.b,
        },
        1 => ExprNode::ConstructorArrayCast { arg: d.a },
        2 => ExprNode::ConstructorArray { args: child_vec },
        3 => ExprNode::ConstructorStruct { args: child_vec },
        4 => ExprNode::ConstructorDiagonalMatrix { arg: d.a },
        5 => ExprNode::ConstructorMatrixResize { arg: d.a },
        6 => ExprNode::ConstructorScalarCast { arg: d.a },
        7 => ExprNode::ConstructorSplat { arg: d.a },
        8 => ExprNode::ConstructorCompound { args: child_vec },
        9 => ExprNode::ConstructorCompoundCast { arg: d.a },
        10 => ExprNode::Empty,
        11 => ExprNode::FieldAccess {
            base: d.a,
            field_index: d.b as i32,
        },
        12 => ExprNode::FunctionCall {
            func: d.a,
            args: child_vec,
        },
        13 => ExprNode::Literal {
            value: d.double_val,
        },
        14 => ExprNode::Prefix { op, operand: d.a },
        15 => ExprNode::Postfix { op, operand: d.a },
        16 => ExprNode::Swizzle {
            base: d.a,
            components: swiz_vec,
        },
        17 => ExprNode::VariableReference {
            var: d.a,
            const_value_expr: d.b,
        },
        18 => ExprNode::Ternary {
            test: d.a,
            if_true: d.b,
            if_false: d.c,
        },
        19 => ExprNode::Index {
            base: d.a,
            index: d.b,
        },
        _ => ExprNode::Empty,
    };

    let id = p.exprs.len() as u32;
    p.exprs.push(ExprIr {
        pos: d.pos,
        type_id: d.expr_type,
        is_compile_time_constant: d.is_compile_time_constant,
        has_constant_value: d.has_constant_value,
        has_const_int: d.has_const_int,
        const_int_value: d.const_int_val,
        node,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_stmt(
    prog: *mut c_void,
    desc: *const FfiSpirvStmtDesc,
    children: *const u32,
    child_count: usize,
    cases: *const FfiSpirvSwitchCaseDesc,
    case_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;

    let node = match d.kind {
        0 => StmtNode::Nop,
        1 => StmtNode::Block {
            children: slice_from_raw(children, child_count).to_vec(),
        },
        2 => StmtNode::Expression { expr: d.a },
        3 => StmtNode::Return {
            expr: opt_id(d.a),
        },
        4 => StmtNode::VarDeclaration {
            var: d.a,
            value: opt_id(d.b),
        },
        5 => StmtNode::If {
            test: d.a,
            if_true: d.b,
            if_false: opt_id(d.c),
        },
        6 => StmtNode::For {
            initializer: opt_id(d.a),
            test: opt_id(d.b),
            next: opt_id(d.c),
            statement: d.d,
        },
        7 => StmtNode::Do {
            statement: d.a,
            test: d.b,
        },
        8 => {
            let raw_cases = slice_from_raw(cases, case_count);
            let mut vec = Vec::with_capacity(raw_cases.len());
            for c in raw_cases {
                vec.push(SwitchCaseIr {
                    value: c.value,
                    stmt: c.stmt,
                    is_default: c.is_default,
                });
            }
            StmtNode::Switch {
                value: d.a,
                cases: vec,
            }
        }
        9 => StmtNode::Break,
        10 => StmtNode::Continue,
        11 => StmtNode::Discard,
        _ => StmtNode::Nop,
    };

    let id = p.stmts.len() as u32;
    p.stmts.push(StmtIr {
        pos: d.pos,
        is_empty: d.is_empty,
        node,
    });
    id
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_element(
    prog: *mut c_void,
    desc: *const FfiSpirvElementDesc,
) {
    if prog.is_null() || desc.is_null() {
        return;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let elem = match d.kind {
        0 => ProgramElementIr::Extension {
            name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        },
        1 => ProgramElementIr::Function {
            func: d.a,
            body: d.b,
        },
        2 => ProgramElementIr::GlobalVar {
            pos: d.pos,
            var_decl: d.a,
        },
        3 => ProgramElementIr::InterfaceBlock {
            pos: d.pos,
            var: d.a,
        },
        4 => ProgramElementIr::Modifiers { layout: d.layout },
        _ => ProgramElementIr::Other,
    };
    p.elements.push(elem);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_mark_specialized_func(
    prog: *mut c_void,
    func_id: u32,
) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut ProgramIr);
    p.specialization_map.entry(func_id).or_default();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_func_specialization(
    prog: *mut c_void,
    func_id: u32,
    mappings: *const FfiSpirvSpecMappingDesc,
    mapping_count: usize,
) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let raw = slice_from_raw(mappings, mapping_count);
    let mut vec = Vec::with_capacity(raw.len());
    for m in raw {
        vec.push(SpecParamMapping {
            param_var: m.param_var,
            expr_id: m.expr_id,
            expr_description: str_from_raw(m.desc_ptr, m.desc_len).to_owned(),
        });
    }
    p.specialization_map
        .entry(func_id)
        .or_default()
        .push(FunctionSpecialization { mappings: vec });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_add_specialized_call(
    prog: *mut c_void,
    call_expr_id: u32,
    parent_spec_index: i32,
    target_spec_index: i32,
) {
    if prog.is_null() {
        return;
    }
    let p = &mut *(prog as *mut ProgramIr);
    p.specialized_call_map
        .insert((call_expr_id, parent_spec_index), target_spec_index);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_generate(
    prog: *mut c_void,
    caps: *const SpirvCaps,
    settings: *const SpirvSettings,
    ctx: *mut c_void,
    on_words: FfiWordsCallback,
    on_error: FfiErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let p = &mut *(prog as *mut ProgramIr);
    let output = generate_spirv(p, &*caps, &*settings);
    for (pos, msg) in &output.errors {
        on_error(ctx, pos.start_offset, pos.end_offset, msg.as_ptr(), msg.len());
    }
    on_words(ctx, output.words.as_ptr(), output.words.len());
    output.ok()
}
