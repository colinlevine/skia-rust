//! C++/Rust FFI exports for Phase 3 Module P3.8 (`skia-rs-sksl-glsl`).
//!
//! Thin `extern "C"` wrappers delegating all GLSL and PipelineStage code generation
//! to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_glsl`.

use std::ffi::c_void;
use std::slice;

use skia_rs_sksl_glsl::glsl::generate_glsl;
use skia_rs_sksl_glsl::pipeline_stage::{
    convert_program, PipelineStageCallbacks, PipelineStageConfig,
};
use skia_rs_sksl_glsl::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, GLSLGeneration,
    GlslSettings, IntrinsicKind, Layout, LiteralValue, ModuleType, NumberKind, OperatorKind,
    Position, ProgramElementIr, ProgramIr, ProgramKind, ShaderCaps, SpecializationEntry, SpvDim,
    StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent, TypeIr, TypeKind, VarIr, INVALID_ID,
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
pub struct FfiFieldDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub layout: Layout,
    pub modifier_flags: i32,
    pub type_id: u32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiTypeDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub display_name_ptr: *const u8,
    pub display_name_len: usize,
    pub resolved_type: u32,
    pub component_type: u32,
    pub columns: i32,
    pub rows: i32,
    pub dimensions: i32,
    pub type_kind: i8,
    pub number_kind: i8,
    pub builtin_tag: u8,
    pub is_effect_child: bool,
    pub is_opaque: bool,
    pub _pad: [u8; 7],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiVarDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub layout: Layout,
    pub type_id: u32,
    pub modifier_flags: i32,
    pub is_builtin: bool,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiFuncDeclDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub mangled_name_ptr: *const u8,
    pub mangled_name_len: usize,
    pub return_type: u32,
    pub modifier_flags: i32,
    pub main_coords_param: u32,
    pub main_input_color_param: u32,
    pub main_dest_color_param: u32,
    pub module_type: i8,
    pub intrinsic_kind: i8,
    pub is_main: bool,
    pub _pad: u8,
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiExprKind {
    Binary = 0,
    ChildCall = 1,
    ConstructorArrayCast = 2,
    ConstructorCompound = 3,
    ConstructorDiagonalMatrix = 4,
    ConstructorAny = 5,
    ConstructorCast = 6,
    Empty = 7,
    FieldAccess = 8,
    FunctionCall = 9,
    Index = 10,
    LiteralBool = 11,
    LiteralInt = 12,
    LiteralFloat = 13,
    Postfix = 14,
    Prefix = 15,
    Setting = 16,
    Swizzle = 17,
    Ternary = 18,
    VariableReference = 19,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiExprDesc {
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
    pub flag: bool,
    pub _pad: [u8; 4],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSwitchCaseDesc {
    pub value: i64,
    pub stmt: u32,
    pub is_default: bool,
    pub _pad: [u8; 3],
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiStmtKind {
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
pub struct FfiStmtDesc {
    pub opaque_decl_ptr: usize,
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
pub enum FfiElementKind {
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
pub struct FfiElementDesc {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub instance_ptr: *const u8,
    pub instance_len: usize,
    pub layout: Layout,
    pub a: u32,
    pub b: u32,
    pub modifier_flags: i32,
    pub array_size: i32,
    pub kind: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiShaderCaps {
    pub version_decl_ptr: *const u8,
    pub version_decl_len: usize,
    pub shader_derivative_ext_ptr: *const u8,
    pub shader_derivative_ext_len: usize,
    pub external_texture_ext_ptr: *const u8,
    pub external_texture_ext_len: usize,
    pub second_external_texture_ext_ptr: *const u8,
    pub second_external_texture_ext_len: usize,
    pub fb_fetch_color_name_ptr: *const u8,
    pub fb_fetch_color_name_len: usize,
    pub glsl_generation: i32,
    pub uses_precision_modifiers: bool,
    pub dual_source_blending_support: bool,
    pub shader_derivative_support: bool,
    pub external_texture_support: bool,
    pub builtin_fma_support: bool,
    pub builtin_determinant_support: bool,
    pub can_use_void_in_sequence_expressions: bool,
    pub can_use_min_and_abs_together: bool,
    pub can_use_fract_for_negative_values: bool,
    pub must_force_negated_atan_param_to_float: bool,
    pub must_force_negated_ldexp_param_to_multiply: bool,
    pub can_use_frag_coord: bool,
    pub rewrite_switch_statements: bool,
    pub no_default_precision_for_external_samplers: bool,
    pub rewrite_matrix_comparisons: bool,
    pub remove_const_from_function_parameters: bool,
    pub float_is_32_bits: bool,
    pub integer_support: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub perlin_noise_rounding_fix: bool,
    pub _pad: [u8; 5],
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpecParamMapping {
    pub expr_desc_ptr: *const u8,
    pub expr_desc_len: usize,
    pub param_var: u32,
    pub target_var: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiPipelineStageConfig {
    pub sample_coords_ptr: *const u8,
    pub sample_coords_len: usize,
    pub input_color_ptr: *const u8,
    pub input_color_len: usize,
    pub dest_color_ptr: *const u8,
    pub dest_color_len: usize,
    pub program_kind: i8,
    pub _pad: [u8; 7],
}

pub type FfiStringCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize)>;

pub type FfiErrorCallback = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        start_offset: i32,
        end_offset: i32,
        msg_ptr: *const u8,
        msg_len: usize,
    ),
>;

pub type FfiReturnStringReceiver =
    unsafe extern "C" fn(ret_ctx: *mut c_void, ptr: *const u8, len: usize);

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FfiPipelineStageCallbacks {
    pub ctx: *mut c_void,
    pub get_main_name: Option<
        unsafe extern "C" fn(ctx: *mut c_void, ret_ctx: *mut c_void, on_ret: FfiReturnStringReceiver),
    >,
    pub get_mangled_name: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            name_ptr: *const u8,
            name_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub define_function: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            decl_ptr: *const u8,
            decl_len: usize,
            body_ptr: *const u8,
            body_len: usize,
            is_main: bool,
        ),
    >,
    pub declare_function:
        Option<unsafe extern "C" fn(ctx: *mut c_void, decl_ptr: *const u8, decl_len: usize)>,
    pub define_struct:
        Option<unsafe extern "C" fn(ctx: *mut c_void, def_ptr: *const u8, def_len: usize)>,
    pub declare_global:
        Option<unsafe extern "C" fn(ctx: *mut c_void, decl_ptr: *const u8, decl_len: usize)>,
    pub declare_uniform: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            opaque_decl_ptr: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub sample_shader: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            index: i32,
            coords_ptr: *const u8,
            coords_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub sample_color_filter: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            index: i32,
            color_ptr: *const u8,
            color_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub sample_blender: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            index: i32,
            src_ptr: *const u8,
            src_len: usize,
            dst_ptr: *const u8,
            dst_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub to_linear_srgb: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            color_ptr: *const u8,
            color_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
    pub from_linear_srgb: Option<
        unsafe extern "C" fn(
            ctx: *mut c_void,
            color_ptr: *const u8,
            color_len: usize,
            ret_ctx: *mut c_void,
            on_ret: FfiReturnStringReceiver,
        ),
    >,
}

unsafe extern "C" fn receive_string(ret_ctx: *mut c_void, ptr: *const u8, len: usize) {
    let out = &mut *(ret_ctx as *mut String);
    out.clear();
    out.push_str(str_from_raw(ptr, len));
}

struct FfiCallbacksAdapter {
    vtable: FfiPipelineStageCallbacks,
}

impl PipelineStageCallbacks for FfiCallbacksAdapter {
    fn get_main_name(&mut self) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.get_main_name {
            unsafe {
                f(
                    self.vtable.ctx,
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn get_mangled_name(&mut self, name: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.get_mangled_name {
            unsafe {
                f(
                    self.vtable.ctx,
                    name.as_ptr(),
                    name.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn define_function(&mut self, declaration: &str, body: &str, is_main: bool) {
        if let Some(f) = self.vtable.define_function {
            unsafe {
                f(
                    self.vtable.ctx,
                    declaration.as_ptr(),
                    declaration.len(),
                    body.as_ptr(),
                    body.len(),
                    is_main,
                );
            }
        }
    }

    fn declare_function(&mut self, declaration: &str) {
        if let Some(f) = self.vtable.declare_function {
            unsafe {
                f(self.vtable.ctx, declaration.as_ptr(), declaration.len());
            }
        }
    }

    fn define_struct(&mut self, definition: &str) {
        if let Some(f) = self.vtable.define_struct {
            unsafe {
                f(self.vtable.ctx, definition.as_ptr(), definition.len());
            }
        }
    }

    fn declare_global(&mut self, declaration: &str) {
        if let Some(f) = self.vtable.declare_global {
            unsafe {
                f(self.vtable.ctx, declaration.as_ptr(), declaration.len());
            }
        }
    }

    fn declare_uniform(&mut self, opaque_decl_ptr: usize) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.declare_uniform {
            unsafe {
                f(
                    self.vtable.ctx,
                    opaque_decl_ptr,
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn sample_shader(&mut self, index: i32, coords: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.sample_shader {
            unsafe {
                f(
                    self.vtable.ctx,
                    index,
                    coords.as_ptr(),
                    coords.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn sample_color_filter(&mut self, index: i32, color: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.sample_color_filter {
            unsafe {
                f(
                    self.vtable.ctx,
                    index,
                    color.as_ptr(),
                    color.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn sample_blender(&mut self, index: i32, src: &str, dst: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.sample_blender {
            unsafe {
                f(
                    self.vtable.ctx,
                    index,
                    src.as_ptr(),
                    src.len(),
                    dst.as_ptr(),
                    dst.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn to_linear_srgb(&mut self, color: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.to_linear_srgb {
            unsafe {
                f(
                    self.vtable.ctx,
                    color.as_ptr(),
                    color.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }

    fn from_linear_srgb(&mut self, color: &str) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.from_linear_srgb {
            unsafe {
                f(
                    self.vtable.ctx,
                    color.as_ptr(),
                    color.len(),
                    (&mut out as *mut String).cast::<c_void>(),
                    receive_string,
                );
            }
        }
        out
    }
}

// ============================================================================
// Exported `extern "C"` Functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_sksl_glsl_program_new() -> *mut c_void {
    Box::into_raw(Box::new(ProgramIr::new())).cast::<c_void>()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_program_free(prog: *mut c_void) {
    if !prog.is_null() {
        drop(Box::from_raw(prog.cast::<ProgramIr>()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_type(
    prog: *mut c_void,
    desc: *const FfiTypeDesc,
    fields: *const FfiFieldDesc,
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
            layout: f.layout,
            modifier_flags: f.modifier_flags,
            name: str_from_raw(f.name_ptr, f.name_len).to_owned(),
            type_id: f.type_id,
        });
    }
    ir.add_type(TypeIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        display_name: str_from_raw(d.display_name_ptr, d.display_name_len).to_owned(),
        type_kind: TypeKind::from_i8(d.type_kind),
        number_kind: NumberKind::from_i8(d.number_kind),
        resolved_type,
        component_type,
        columns: d.columns,
        rows: d.rows,
        dimensions: SpvDim::from_i32(d.dimensions),
        builtin_tag: BuiltinTypeTag::from_u8(d.builtin_tag),
        is_effect_child: d.is_effect_child,
        is_opaque: d.is_opaque,
        fields: rust_fields,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_var(
    prog: *mut c_void,
    desc: *const FfiVarDesc,
) -> u32 {
    if prog.is_null() || desc.is_null() {
        return INVALID_ID;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let d = &*desc;
    ir.add_var(VarIr {
        name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
        mangled_name: str_from_raw(d.mangled_name_ptr, d.mangled_name_len).to_owned(),
        type_id: d.type_id,
        layout: d.layout,
        modifier_flags: d.modifier_flags,
        is_builtin: d.is_builtin,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_func(
    prog: *mut c_void,
    desc: *const FfiFuncDeclDesc,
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
        module_type: ModuleType::from_i8(d.module_type),
        intrinsic_kind: IntrinsicKind::from_i8(d.intrinsic_kind),
        is_main: d.is_main,
        params: slice_from_raw(params, param_count).to_vec(),
        main_coords_param: opt_var(d.main_coords_param),
        main_input_color_param: opt_var(d.main_input_color_param),
        main_dest_color_param: opt_var(d.main_dest_color_param),
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_expr(
    prog: *mut c_void,
    desc: *const FfiExprDesc,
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
            right_contains_rt_adjust: d.flag,
        },
        1 => ExprIr::ChildCall {
            child: d.aux_type_or_func,
            args,
        },
        2 => ExprIr::ConstructorArrayCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        3 => ExprIr::ConstructorCompound {
            type_id: d.aux_type_or_func,
            args,
            first_arg_is_trivial: d.flag,
        },
        4 => ExprIr::ConstructorDiagonalMatrix {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        5 => ExprIr::ConstructorAny {
            type_id: d.aux_type_or_func,
            args,
        },
        6 => ExprIr::ConstructorCast {
            type_id: d.aux_type_or_func,
            arg: d.a,
        },
        7 => ExprIr::Empty,
        8 => ExprIr::FieldAccess {
            base: d.a,
            field_index: d.b as usize,
            owner_kind: FieldAccessOwnerKind::from_i8(d.owner_kind),
        },
        9 => ExprIr::FunctionCall {
            call_site_id: d.a,
            func: d.aux_type_or_func,
            args,
        },
        10 => ExprIr::Index {
            base: d.a,
            index: d.b,
        },
        11 => ExprIr::Literal {
            value: LiteralValue::Bool(d.int_val != 0),
        },
        12 => ExprIr::Literal {
            value: LiteralValue::Int(d.int_val),
        },
        13 => ExprIr::Literal {
            value: LiteralValue::Float(d.float_val),
        },
        14 => ExprIr::Postfix {
            op: OperatorKind::from_u8(d.op),
            operand: d.a,
        },
        15 => ExprIr::Prefix {
            op: OperatorKind::from_u8(d.op),
            operand: d.a,
        },
        16 => ExprIr::Setting {
            name: str_from_raw(d.text_ptr, d.text_len).to_owned(),
        },
        17 => {
            let comps = slice_from_raw(swizzle, swizzle_count)
                .iter()
                .map(|&c| SwizzleComponent::from_i8(c))
                .collect();
            ExprIr::Swizzle {
                base: d.a,
                components: comps,
            }
        }
        18 => ExprIr::Ternary {
            test: d.a,
            if_true: d.b,
            if_false: d.c,
        },
        _ => ExprIr::VariableReference {
            var: d.aux_type_or_func,
            pos: d.pos,
        },
    };
    ir.add_expr(ExprNode {
        expr_type: d.expr_type,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_stmt(
    prog: *mut c_void,
    desc: *const FfiStmtDesc,
    children: *const u32,
    child_count: usize,
    cases: *const FfiSwitchCaseDesc,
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
            pos: d.pos,
            opaque_decl_ptr: d.opaque_decl_ptr,
        },
    };
    ir.add_stmt(StmtNode {
        is_empty: d.is_empty,
        kind,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_add_element(
    prog: *mut c_void,
    desc: *const FfiElementDesc,
    body_children: *const u32,
    body_count: usize,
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
            body_children: slice_from_raw(body_children, body_count).to_vec(),
        },
        2 => ProgramElementIr::FunctionPrototype { decl: d.a },
        3 => ProgramElementIr::GlobalVar { decl: d.a },
        4 => ProgramElementIr::InterfaceBlock {
            var: d.a,
            type_name: str_from_raw(d.name_ptr, d.name_len).to_owned(),
            struct_type: d.b,
            instance_name: str_from_raw(d.instance_ptr, d.instance_len).to_owned(),
            array_size: d.array_size,
        },
        5 => ProgramElementIr::Modifiers {
            layout: d.layout,
            modifier_flags: d.modifier_flags,
        },
        _ => ProgramElementIr::StructDefinition { type_id: d.a },
    };
    ir.add_element(elem, is_shared)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_generate(
    prog: *const c_void,
    caps: *const FfiShaderCaps,
    settings: *const GlslSettings,
    ctx: *mut c_void,
    on_output: FfiStringCallback,
    on_error: FfiErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let ir = &*prog.cast::<ProgramIr>();
    let c = &*caps;
    let rust_caps = ShaderCaps {
        glsl_generation: GLSLGeneration::from_i32(c.glsl_generation),
        uses_precision_modifiers: c.uses_precision_modifiers,
        dual_source_blending_support: c.dual_source_blending_support,
        shader_derivative_support: c.shader_derivative_support,
        external_texture_support: c.external_texture_support,
        builtin_fma_support: c.builtin_fma_support,
        builtin_determinant_support: c.builtin_determinant_support,
        can_use_void_in_sequence_expressions: c.can_use_void_in_sequence_expressions,
        can_use_min_and_abs_together: c.can_use_min_and_abs_together,
        can_use_fract_for_negative_values: c.can_use_fract_for_negative_values,
        must_force_negated_atan_param_to_float: c.must_force_negated_atan_param_to_float,
        must_force_negated_ldexp_param_to_multiply: c.must_force_negated_ldexp_param_to_multiply,
        can_use_frag_coord: c.can_use_frag_coord,
        rewrite_switch_statements: c.rewrite_switch_statements,
        no_default_precision_for_external_samplers: c.no_default_precision_for_external_samplers,
        rewrite_matrix_comparisons: c.rewrite_matrix_comparisons,
        remove_const_from_function_parameters: c.remove_const_from_function_parameters,
        float_is_32_bits: c.float_is_32_bits,
        integer_support: c.integer_support,
        atan2_implemented_as_atan_y_over_x: c.atan2_implemented_as_atan_y_over_x,
        must_do_op_between_floor_and_abs: c.must_do_op_between_floor_and_abs,
        must_guard_division_even_after_explicit_zero_check: c
            .must_guard_division_even_after_explicit_zero_check,
        rewrite_matrix_vector_multiply: c.rewrite_matrix_vector_multiply,
        perlin_noise_rounding_fix: c.perlin_noise_rounding_fix,
        version_decl_string: opt_string_from_raw(c.version_decl_ptr, c.version_decl_len),
        shader_derivative_extension_string: opt_string_from_raw(
            c.shader_derivative_ext_ptr,
            c.shader_derivative_ext_len,
        ),
        external_texture_extension_string: opt_string_from_raw(
            c.external_texture_ext_ptr,
            c.external_texture_ext_len,
        ),
        second_external_texture_extension_string: opt_string_from_raw(
            c.second_external_texture_ext_ptr,
            c.second_external_texture_ext_len,
        ),
        fb_fetch_color_name: opt_string_from_raw(c.fb_fetch_color_name_ptr, c.fb_fetch_color_name_len),
    };

    let output = generate_glsl(ir, &rust_caps, *settings);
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_add_usage_var_name(
    prog: *mut c_void,
    ptr: *const u8,
    len: usize,
) {
    if prog.is_null() {
        return;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    ir.usage_var_names
        .push(str_from_raw(ptr, len).to_owned());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_register_specialized_func(
    prog: *mut c_void,
    func_id: u32,
) {
    if prog.is_null() {
        return;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    ir.specialization
        .func_specializations
        .entry(func_id)
        .or_default();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_add_specialization_entry(
    prog: *mut c_void,
    func_id: u32,
    mappings: *const FfiSpecParamMapping,
    count: usize,
) {
    if prog.is_null() {
        return;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    let slice = slice_from_raw(mappings, count);
    let mut param_mappings = Vec::with_capacity(slice.len());
    for m in slice {
        param_mappings.push((
            m.param_var,
            m.target_var,
            str_from_raw(m.expr_desc_ptr, m.expr_desc_len).to_owned(),
        ));
    }
    ir.specialization
        .func_specializations
        .entry(func_id)
        .or_default()
        .push(SpecializationEntry { param_mappings });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_add_call_specialization(
    prog: *mut c_void,
    call_site_id: u32,
    parent_spec_index: i32,
    target_spec_index: i32,
) {
    if prog.is_null() {
        return;
    }
    let ir = &mut *prog.cast::<ProgramIr>();
    ir.specialization
        .call_map
        .insert((call_site_id, parent_spec_index), target_spec_index);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_convert(
    prog: *const c_void,
    cfg: *const FfiPipelineStageConfig,
    cbs: *const FfiPipelineStageCallbacks,
) {
    if prog.is_null() || cfg.is_null() || cbs.is_null() {
        return;
    }
    let ir = &*prog.cast::<ProgramIr>();
    let c = &*cfg;
    let rust_cfg = PipelineStageConfig {
        program_kind: ProgramKind::from_i8(c.program_kind),
        sample_coords: opt_string_from_raw(c.sample_coords_ptr, c.sample_coords_len),
        input_color: opt_string_from_raw(c.input_color_ptr, c.input_color_len),
        dest_color: opt_string_from_raw(c.dest_color_ptr, c.dest_color_len),
    };
    let mut adapter = FfiCallbacksAdapter { vtable: *cbs };
    convert_program(ir, &rust_cfg, &mut adapter);
}
