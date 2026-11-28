//! C++/Rust FFI exports for Phase 3 Module P3.11 (`skia-rs-sksl-wgsl`).
//!
//! Thin `extern "C"` wrappers delegating all WebGPU Shading Language (`WGSL`) code
//! generation to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_wgsl`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_wgsl::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, IntrinsicKind,
    Layout, LiteralValue, NumberKind, OperatorKind, Position, ProgramElementIr, ProgramIr, SpvDim,
    StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent, TextureAccess, TypeIr, TypeKind, VarIr,
    VariableRefKind, VariableStorage, WgslSettings, WgslShaderCaps, INVALID_ID,
};
use skia_rs_sksl_wgsl::wgsl::generate_wgsl;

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

// ============================================================================
// #[repr(C)] FFI Descriptor Structs
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslFieldDesc {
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
pub struct FfiWgslTypeDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub display_name_ptr: *const u8,
    pub display_name_len: usize,
    pub abbreviated_name_ptr: *const u8,
    pub abbreviated_name_len: usize,
    pub slot_count: usize,
    pub pos: Position,
    pub resolved_type: u32,
    pub component_type: u32,
    pub column_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub texture_access: i8,
    pub builtin_tag: u8,
    pub high_precision: bool,
    pub is_interface_block: bool,
    pub _pad: [u8; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub pos: Position,
    pub var_decl_pos: Position,
    pub layout: Layout,
    pub type_id: u32,
    pub interface_block_type: u32,
    pub modifier_flags: i32,
    pub write_count: i32,
    pub storage: i8,
    pub is_builtin: bool,
    pub _pad: [u8; 2],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslFuncDeclDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub return_type: u32,
    pub modifier_flags: i32,
    pub main_coords_param: u32,
    pub intrinsic_kind: i8,
    pub is_main: bool,
    pub _pad: [u8; 2],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiWgslExprKind {
    Binary = 0,
    ConstructorArray = 1,
    ConstructorStruct = 2,
    ConstructorArrayCast = 3,
    ConstructorCompound = 4,
    ConstructorDiagonalMatrix = 5,
    ConstructorSplat = 6,
    ConstructorMatrixResize = 7,
    ConstructorScalarCast = 8,
    ConstructorCompoundCast = 9,
    Empty = 10,
    FieldAccess = 11,
    FunctionCall = 12,
    Index = 13,
    LiteralBool = 14,
    LiteralInt = 15,
    LiteralFloat = 16,
    Postfix = 17,
    Prefix = 18,
    Setting = 19,
    Swizzle = 20,
    Ternary = 21,
    VariableReference = 22,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslExprDesc {
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub int_val: i64,
    pub float_val: f32,
    pub expr_type: u32,
    pub aux_type_or_func: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub pos: Position,
    pub kind: u8,
    pub op: u8,
    pub owner_kind: i8,
    pub ref_kind: i8,
    pub has_const_int: bool,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslSwitchCaseDesc {
    pub value: i64,
    pub stmt: u32,
    pub is_default: bool,
    pub _pad: [u8; 3],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiWgslStmtKind {
    Block = 0,
    Break = 1,
    Continue = 2,
    Discard = 3,
    Do = 4,
    Expression = 5,
    For = 6,
    If = 7,
    Nop = 8,
    Return = 9,
    Switch = 10,
    VarDeclaration = 11,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslStmtDesc {
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub array_size: i32,
    pub unroll_count: i32,
    pub pos: Position,
    pub kind: u8,
    pub is_empty: bool,
    pub flag: bool,
    pub has_unroll_info: bool,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiWgslElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslElementDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub instance_ptr: *const u8,
    pub instance_len: usize,
    pub pos: Position,
    pub layout: Layout,
    pub a: u32,
    pub b: u32,
    pub array_size: i32,
    pub kind: u8,
    pub _pad: [u8; 7],
}

pub type WgslStringCallback = extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize);
pub type WgslErrorCallback = extern "C" fn(
    ctx: *mut c_void,
    start_offset: i32,
    end_offset: i32,
    msg_ptr: *const u8,
    msg_len: usize,
);

// Compile-time ABI size verification (matched by C++ static_asserts in SkSLWGSLCodeGenerator_rust.cpp)
const _: () = {
    assert!(std::mem::size_of::<Layout>() == 52);
    assert!(std::mem::size_of::<Position>() == 8);
    assert!(std::mem::size_of::<WgslShaderCaps>() == 10);
    assert!(std::mem::size_of::<WgslSettings>() == 20);
    assert!(std::mem::size_of::<FfiWgslFieldDesc>() == 88);
    assert!(std::mem::size_of::<FfiWgslTypeDesc>() == 96);
    assert!(std::mem::size_of::<FfiWgslVarDesc>() == 120);
    assert!(std::mem::size_of::<FfiWgslFuncDeclDesc>() == 48);
    assert!(std::mem::size_of::<FfiWgslExprDesc>() == 64);
    assert!(std::mem::size_of::<FfiWgslSwitchCaseDesc>() == 16);
    assert!(std::mem::size_of::<FfiWgslStmtDesc>() == 36);
    assert!(std::mem::size_of::<FfiWgslElementDesc>() == 112);
};

// ============================================================================
// Extern "C" FFI Functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_wgsl_program_new() -> *mut c_void {
    Box::into_raw(Box::new(ProgramIr::new())) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_program_free(prog: *mut c_void) {
    if !prog.is_null() {
        drop(Box::from_raw(prog as *mut ProgramIr));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_type(
    prog: *mut c_void,
    desc: *const FfiWgslTypeDesc,
    fields: *const FfiWgslFieldDesc,
    field_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let field_slice = slice_from_raw(fields, field_count);
    let mut field_vec = Vec::with_capacity(field_slice.len());
    for f in field_slice {
        field_vec.push(FieldIr {
            pos: f.pos,
            layout: f.layout,
            modifier_flags: f.modifier_flags,
            name: str_from_raw(f.name_ptr, f.name_len).to_owned(),
            type_id: f.type_id,
        });
    }
    prog.add_type(TypeIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        display_name: str_from_raw(d.display_name_ptr, d.display_name_len).to_owned(),
        abbreviated_name: str_from_raw(d.abbreviated_name_ptr, d.abbreviated_name_len).to_owned(),
        pos: d.pos,
        type_kind: TypeKind::from_i8(d.type_kind),
        number_kind: NumberKind::from_i8(d.number_kind),
        texture_access: TextureAccess::from_i8(d.texture_access),
        resolved_type: d.resolved_type,
        component_type: d.component_type,
        column_type: d.column_type,
        columns: d.columns,
        rows: d.rows,
        slot_count: d.slot_count,
        dimensions: SpvDim::from_i32(d.dimensions),
        builtin_tag: BuiltinTypeTag::from_u8(d.builtin_tag),
        high_precision: d.high_precision,
        is_interface_block: d.is_interface_block,
        fields: field_vec,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_var(
    prog: *mut c_void,
    desc: *const FfiWgslVarDesc,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    prog.add_var(VarIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        pos: d.pos,
        var_decl_pos: d.var_decl_pos,
        type_id: d.type_id,
        layout: d.layout,
        modifier_flags: d.modifier_flags,
        storage: VariableStorage::from_i8(d.storage),
        is_builtin: d.is_builtin,
        interface_block_type: d.interface_block_type,
        initial_value: None,
        write_count: d.write_count,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_set_var_initial_value(
    prog: *mut c_void,
    var_id: u32,
    init_expr: u32,
) {
    if prog.is_null() {
        return;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    if (var_id as usize) < prog.vars.len() {
        prog.vars[var_id as usize].initial_value = if init_expr == INVALID_ID {
            None
        } else {
            Some(init_expr)
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_func(
    prog: *mut c_void,
    desc: *const FfiWgslFuncDeclDesc,
    params: *const u32,
    param_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let param_slice = slice_from_raw(params, param_count);
    prog.add_func(FuncDeclIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        return_type: d.return_type,
        modifier_flags: d.modifier_flags,
        intrinsic_kind: IntrinsicKind::from_i8(d.intrinsic_kind),
        is_main: d.is_main,
        params: param_slice.to_vec(),
        main_coords_param: if d.main_coords_param == INVALID_ID {
            None
        } else {
            Some(d.main_coords_param)
        },
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_expr(
    prog: *mut c_void,
    desc: *const FfiWgslExprDesc,
    children: *const u32,
    child_count: usize,
    swizzle: *const i8,
    swizzle_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let child_vec = slice_from_raw(children, child_count).to_vec();
    let swiz_slice = slice_from_raw(swizzle, swizzle_count);

    let kind = match d.kind {
        0 => ExprIr::Binary {
            op: OperatorKind::from_u8(d.op),
            left: d.a,
            right: d.b,
        },
        1 => ExprIr::ConstructorArray {
            type_id: d.aux_type_or_func,
            args: child_vec,
        },
        2 => ExprIr::ConstructorStruct {
            type_id: d.aux_type_or_func,
            args: child_vec,
        },
        3 => ExprIr::ConstructorArrayCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        4 => ExprIr::ConstructorCompound {
            type_id: d.aux_type_or_func,
            args: child_vec,
        },
        5 => ExprIr::ConstructorDiagonalMatrix {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        6 => ExprIr::ConstructorSplat {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        7 => ExprIr::ConstructorMatrixResize {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        8 => ExprIr::ConstructorScalarCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        9 => ExprIr::ConstructorCompoundCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        10 => ExprIr::Empty,
        11 => ExprIr::FieldAccess {
            base: d.a,
            field_index: d.b as usize,
            owner_kind: FieldAccessOwnerKind::from_i8(d.owner_kind),
        },
        12 => ExprIr::FunctionCall {
            func: d.aux_type_or_func,
            args: child_vec,
            const_int_arg: if d.has_const_int {
                Some(d.int_val)
            } else {
                None
            },
        },
        13 => ExprIr::Index {
            base: d.a,
            index: d.b,
        },
        14 => ExprIr::Literal {
            value: LiteralValue::Bool(d.int_val != 0),
        },
        15 => ExprIr::Literal {
            value: LiteralValue::Int(d.int_val),
        },
        16 => ExprIr::Literal {
            value: LiteralValue::Float(d.float_val),
        },
        17 => ExprIr::Postfix {
            op: OperatorKind::from_u8(d.op),
            operand: d.a,
        },
        18 => ExprIr::Prefix {
            op: OperatorKind::from_u8(d.op),
            operand: d.a,
        },
        19 => ExprIr::Setting {
            name: str_from_raw(d.text_ptr, d.text_len).to_owned(),
        },
        20 => ExprIr::Swizzle {
            base: d.a,
            components: swiz_slice
                .iter()
                .map(|&c| SwizzleComponent::from_i8(c))
                .collect(),
        },
        21 => ExprIr::Ternary {
            test: d.a,
            if_true: d.b,
            if_false: d.c,
        },
        22 => ExprIr::VariableReference {
            var: d.aux_type_or_func,
            ref_kind: VariableRefKind::from_i8(d.ref_kind),
        },
        _ => ExprIr::Empty,
    };

    prog.add_expr(ExprNode {
        expr_type: d.expr_type,
        pos: d.pos,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_stmt(
    prog: *mut c_void,
    desc: *const FfiWgslStmtDesc,
    children: *const u32,
    child_count: usize,
    cases: *const FfiWgslSwitchCaseDesc,
    case_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;
    let child_vec = slice_from_raw(children, child_count).to_vec();
    let case_slice = slice_from_raw(cases, case_count);

    let kind = match d.kind {
        0 => StmtIr::Block {
            is_scope: d.flag,
            children: child_vec,
        },
        1 => StmtIr::Break,
        2 => StmtIr::Continue,
        3 => StmtIr::Discard,
        4 => StmtIr::Do {
            stmt: d.a,
            test: d.b,
        },
        5 => StmtIr::Expression { expr: d.a },
        6 => StmtIr::For {
            init: if d.a == INVALID_ID { None } else { Some(d.a) },
            test: if d.b == INVALID_ID { None } else { Some(d.b) },
            next: if d.c == INVALID_ID { None } else { Some(d.c) },
            body: d.d,
            unroll_count: if d.has_unroll_info {
                Some(d.unroll_count)
            } else {
                None
            },
        },
        7 => StmtIr::If {
            test: d.a,
            if_true: d.b,
            if_false: if d.c == INVALID_ID { None } else { Some(d.c) },
        },
        8 => StmtIr::Nop,
        9 => StmtIr::Return {
            expr: if d.a == INVALID_ID { None } else { Some(d.a) },
        },
        10 => {
            let mut case_vec = Vec::with_capacity(case_slice.len());
            for c in case_slice {
                case_vec.push(SwitchCaseIr {
                    is_default: c.is_default,
                    value: c.value,
                    stmt: c.stmt,
                });
            }
            StmtIr::Switch {
                value: d.a,
                cases: case_vec,
            }
        }
        11 => StmtIr::VarDeclaration {
            var: d.a,
            base_type: d.b,
            array_size: d.array_size,
            value: if d.c == INVALID_ID { None } else { Some(d.c) },
        },
        _ => StmtIr::Nop,
    };

    prog.add_stmt(StmtNode {
        is_empty: d.is_empty,
        pos: d.pos,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_add_element(
    prog: *mut c_void,
    desc: *const FfiWgslElementDesc,
    is_shared: bool,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let prog = &mut *(prog as *mut ProgramIr);
    let d = &*desc;

    let elem = match d.kind {
        0 => ProgramElementIr::Extension {
            name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        },
        1 => ProgramElementIr::Function {
            pos: d.pos,
            decl: d.a,
            body: d.b,
        },
        2 => ProgramElementIr::FunctionPrototype { decl: d.a },
        3 => ProgramElementIr::GlobalVar {
            decl: d.a,
            pos: d.pos,
        },
        4 => ProgramElementIr::InterfaceBlock {
            var: d.a,
            type_name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
            struct_type: d.b,
            instance_name: str_from_raw(d.instance_ptr, d.instance_len).to_owned(),
            array_size: d.array_size,
        },
        5 => ProgramElementIr::Modifiers {
            pos: d.pos,
            layout: d.layout,
        },
        6 => ProgramElementIr::StructDefinition { type_id: d.a },
        _ => ProgramElementIr::Modifiers {
            pos: d.pos,
            layout: d.layout,
        },
    };

    prog.add_element(elem, is_shared)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_generate(
    prog: *const c_void,
    caps: *const WgslShaderCaps,
    settings: *const WgslSettings,
    ctx: *mut c_void,
    on_output: WgslStringCallback,
    on_error: WgslErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let prog = &*(prog as *const ProgramIr);
    let caps = &*caps;
    let settings = &*settings;

    let out = generate_wgsl(prog, caps, settings);
    if !out.code.is_empty() {
        on_output(ctx, out.code.as_ptr(), out.code.len());
    }
    for err in &out.errors {
        on_error(
            ctx,
            err.pos.start_offset,
            err.pos.end_offset,
            err.message.as_ptr(),
            err.message.len(),
        );
    }
    out.ok()
}
