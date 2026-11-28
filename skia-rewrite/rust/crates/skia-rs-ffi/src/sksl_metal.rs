//! C++/Rust FFI exports for Phase 3 Module P3.9 (`skia-rs-sksl-metal`).
//!
//! Thin `extern "C"` wrappers delegating all Metal Shading Language (`MSL`) code
//! generation to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_metal`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_metal::metal::generate_metal;
use skia_rs_sksl_metal::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, IntrinsicKind,
    Layout, LiteralValue, MetalSettings, MetalShaderCaps, NumberKind, OperatorKind, Position,
    ProgramElementIr, ProgramIr, SpvDim, StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent,
    TextureAccess, TypeIr, TypeKind, VarIr, VariableStorage, INVALID_ID,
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
unsafe fn opt_string_from_raw(ptr: *const u8, len: usize) -> Option<String> {
    if ptr.is_null() {
        None
    } else if len == 0 {
        Some(String::new())
    } else {
        Some(std::str::from_utf8_unchecked(slice::from_raw_parts(ptr, len)).to_owned())
    }
}

// ============================================================================
// #[repr(C)] FFI Descriptor Structs
// ============================================================================

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiMetalFieldDesc {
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
pub struct FfiMetalTypeDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub display_name_ptr: *const u8,
    pub display_name_len: usize,
    pub slot_count: usize,
    pub pos: Position,
    pub resolved_type: u32,
    pub component_type: u32,
    pub texture_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub texture_access: i8,
    pub builtin_tag: u8,
    pub high_precision: bool,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiMetalVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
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
pub struct FfiMetalFuncDeclDesc {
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
pub enum FfiMetalExprKind {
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
pub struct FfiMetalExprDesc {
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
    pub has_const_int: bool,
    pub _pad: [u8; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiMetalSwitchCaseDesc {
    pub value: i64,
    pub stmt: u32,
    pub is_default: bool,
    pub _pad: [u8; 3],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiMetalStmtKind {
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
pub struct FfiMetalStmtDesc {
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
    pub array_size: i32,
    pub pos: Position,
    pub kind: u8,
    pub is_empty: bool,
    pub flag: bool,
    pub _pad: u8,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiMetalElementKind {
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
pub struct FfiMetalElementDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub instance_ptr: *const u8,
    pub instance_len: usize,
    pub pos: Position,
    pub a: u32,
    pub b: u32,
    pub array_size: i32,
    pub kind: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiMetalShaderCaps {
    pub fb_fetch_color_name_ptr: *const u8,
    pub fb_fetch_color_name_len: usize,
    pub subgroup_support: bool,
    pub vector_clamp_min_max_support: bool,
    pub dual_source_blending_support: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub float_is_32_bits: bool,
    pub integer_support: bool,
    pub builtin_determinant_support: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub perlin_noise_rounding_fix: bool,
    pub _pad: [u8; 5],
}

pub type FfiMetalStringCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;

pub type FfiMetalErrorCallback = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        start_offset: i32,
        end_offset: i32,
        msg_ptr: *const u8,
        msg_len: usize,
    ),
>;

// Compile-time ABI size verification (matching static_asserts in SkSLMetalCodeGenerator_rust.cpp)
#[cfg(target_pointer_width = "64")]
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<Layout>() == 52);
    assert!(size_of::<Position>() == 8);
    assert!(size_of::<MetalSettings>() == 16);
    assert!(size_of::<FfiMetalFieldDesc>() == 88);
    assert!(size_of::<FfiMetalTypeDesc>() == 80);
    assert!(size_of::<FfiMetalVarDesc>() == 104);
    assert!(size_of::<FfiMetalFuncDeclDesc>() == 48);
    assert!(size_of::<FfiMetalExprDesc>() == 64);
    assert!(size_of::<FfiMetalSwitchCaseDesc>() == 16);
    assert!(size_of::<FfiMetalStmtDesc>() == 32);
    assert!(size_of::<FfiMetalElementDesc>() == 56);
    assert!(size_of::<FfiMetalShaderCaps>() == 32);
};

// ============================================================================
// Exported `extern "C"` Functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_metal_program_new() -> *mut c_void {
    Box::into_raw(Box::new(ProgramIr::new())).cast::<c_void>()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_program_free(prog: *mut c_void) {
    if !prog.is_null() {
        drop(Box::from_raw(prog.cast::<ProgramIr>()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_type(
    prog: *mut c_void,
    desc: *const FfiMetalTypeDesc,
    fields: *const FfiMetalFieldDesc,
    field_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    let next_id = ir.types.len() as u32;
    let resolved_type = if d.resolved_type == INVALID_ID {
        next_id
    } else {
        d.resolved_type
    };
    let component_type = if d.component_type == INVALID_ID {
        next_id
    } else {
        d.component_type
    };
    let field_slice = slice_from_raw(fields, field_count);
    let mut rust_fields = Vec::with_capacity(field_slice.len());
    for f in field_slice {
        rust_fields.push(FieldIr {
            pos: f.pos,
            layout: f.layout,
            modifier_flags: f.modifier_flags,
            name: str_from_raw(f.name_ptr, f.name_len).to_owned(),
            type_id: f.type_id,
        });
    }
    ir.add_type(TypeIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        display_name: str_from_raw(d.display_name_ptr, d.display_name_len).to_owned(),
        pos: d.pos,
        type_kind: TypeKind::from_i8(d.type_kind),
        number_kind: NumberKind::from_i8(d.number_kind),
        texture_access: TextureAccess::from_i8(d.texture_access),
        resolved_type,
        component_type,
        texture_type: d.texture_type,
        columns: d.columns,
        rows: d.rows,
        slot_count: d.slot_count,
        dimensions: SpvDim::from_i32(d.dimensions),
        builtin_tag: BuiltinTypeTag::from_u8(d.builtin_tag),
        high_precision: d.high_precision,
        fields: rust_fields,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_var(
    prog: *mut c_void,
    desc: *const FfiMetalVarDesc,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    ir.add_var(VarIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        pos: d.pos,
        type_id: d.type_id,
        layout: d.layout,
        modifier_flags: d.modifier_flags,
        storage: VariableStorage::from_i8(d.storage),
        is_builtin: d.is_builtin,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_func(
    prog: *mut c_void,
    desc: *const FfiMetalFuncDeclDesc,
    params: *const u32,
    param_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    let opt_var = |v: u32| if v == INVALID_ID { None } else { Some(v) };
    ir.add_func(FuncDeclIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        return_type: d.return_type,
        modifier_flags: d.modifier_flags,
        intrinsic_kind: IntrinsicKind::from_i8(d.intrinsic_kind),
        is_main: d.is_main,
        params: slice_from_raw(params, param_count).to_vec(),
        main_coords_param: opt_var(d.main_coords_param),
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_expr(
    prog: *mut c_void,
    desc: *const FfiMetalExprDesc,
    children: *const u32,
    child_count: usize,
    swizzle: *const i8,
    swizzle_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    let args = slice_from_raw(children, child_count).to_vec();
    let kind = match d.kind {
        0 => ExprIr::Binary {
            op: OperatorKind::from_u8(d.op),
            left: d.a,
            right: d.b,
        },
        1 => ExprIr::ConstructorArray {
            type_id: d.aux_type_or_func,
            args,
        },
        2 => ExprIr::ConstructorStruct {
            type_id: d.aux_type_or_func,
            args,
        },
        3 => ExprIr::ConstructorArrayCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        4 => ExprIr::ConstructorCompound {
            type_id: d.aux_type_or_func,
            args,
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
            args,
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
        20 => {
            let comps = slice_from_raw(swizzle, swizzle_count)
                .iter()
                .map(|&c| SwizzleComponent::from_i8(c))
                .collect();
            ExprIr::Swizzle {
                base: d.a,
                components: comps,
            }
        }
        21 => ExprIr::Ternary {
            test: d.a,
            if_true: d.b,
            if_false: d.c,
        },
        _ => ExprIr::VariableReference {
            var: d.aux_type_or_func,
        },
    };
    ir.add_expr(ExprNode {
        expr_type: d.expr_type,
        pos: d.pos,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_stmt(
    prog: *mut c_void,
    desc: *const FfiMetalStmtDesc,
    children: *const u32,
    child_count: usize,
    cases: *const FfiMetalSwitchCaseDesc,
    case_count: usize,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    let opt = |v: u32| if v == INVALID_ID { None } else { Some(v) };
    let kind = match d.kind {
        0 => StmtIr::Block {
            is_scope: d.flag,
            children: slice_from_raw(children, child_count).to_vec(),
        },
        1 => StmtIr::Break,
        2 => StmtIr::Continue,
        3 => StmtIr::Discard,
        4 => StmtIr::Do {
            stmt: d.a,
            test: d.b,
        },
        5 => StmtIr::Expression {
            expr: d.a,
            has_side_effects: d.flag,
        },
        6 => StmtIr::For {
            init: opt(d.a),
            test: opt(d.b),
            next: opt(d.c),
            body: d.d,
        },
        7 => StmtIr::If {
            test: d.a,
            if_true: d.b,
            if_false: opt(d.c),
        },
        8 => StmtIr::Nop,
        9 => StmtIr::Return { expr: opt(d.a) },
        10 => {
            let case_list = slice_from_raw(cases, case_count)
                .iter()
                .map(|c| SwitchCaseIr {
                    is_default: c.is_default,
                    value: c.value,
                    stmt: c.stmt,
                })
                .collect();
            StmtIr::Switch {
                value: d.a,
                cases: case_list,
            }
        }
        _ => StmtIr::VarDeclaration {
            var: d.a,
            base_type: d.b,
            array_size: d.array_size,
            value: opt(d.c),
        },
    };
    ir.add_stmt(StmtNode {
        is_empty: d.is_empty,
        pos: d.pos,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_add_element(
    prog: *mut c_void,
    desc: *const FfiMetalElementDesc,
    is_shared: bool,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    let elem = match d.kind {
        0 => ProgramElementIr::Extension {
            name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        },
        1 => ProgramElementIr::Function {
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
        5 => ProgramElementIr::Modifiers,
        _ => ProgramElementIr::StructDefinition { type_id: d.a },
    };
    ir.add_element(elem, is_shared)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_generate(
    prog: *const c_void,
    caps: *const FfiMetalShaderCaps,
    settings: *const MetalSettings,
    ctx: *mut c_void,
    on_output: FfiMetalStringCallback,
    on_error: FfiMetalErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let ir = &*prog.cast::<ProgramIr>();
    let c = &*caps;
    let rust_caps = MetalShaderCaps {
        subgroup_support: c.subgroup_support,
        vector_clamp_min_max_support: c.vector_clamp_min_max_support,
        dual_source_blending_support: c.dual_source_blending_support,
        fb_fetch_color_name: opt_string_from_raw(
            c.fb_fetch_color_name_ptr,
            c.fb_fetch_color_name_len,
        ),
        must_do_op_between_floor_and_abs: c.must_do_op_between_floor_and_abs,
        must_guard_division_even_after_explicit_zero_check: c
            .must_guard_division_even_after_explicit_zero_check,
        atan2_implemented_as_atan_y_over_x: c.atan2_implemented_as_atan_y_over_x,
        float_is_32_bits: c.float_is_32_bits,
        integer_support: c.integer_support,
        builtin_determinant_support: c.builtin_determinant_support,
        rewrite_matrix_vector_multiply: c.rewrite_matrix_vector_multiply,
        perlin_noise_rounding_fix: c.perlin_noise_rounding_fix,
    };

    let output = generate_metal(ir, &rust_caps, *settings);
    if let Some(err_cb) = on_error {
        for (pos, msg) in &output.errors {
            err_cb(
                ctx,
                pos.start_offset,
                pos.end_offset,
                msg.as_ptr(),
                msg.len(),
            );
        }
    }
    if let Some(out_cb) = on_output {
        out_cb(ctx, output.code.as_ptr(), output.code.len());
    }
    output.errors.is_empty()
}
