//! C++/Rust FFI exports for Phase 3 Module P3.8 (`skia-rs-sksl-glsl`).
//!
//! Thin `extern "C"` wrappers converting the unified `CodegenProgram` IR into
//! `skia_rs_sksl_glsl::types::ProgramIr` and delegating GLSL & PipelineStage
//! code generation to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_glsl`.

use std::ffi::c_void;

use crate::sksl_core::{
    cg_opt_string, cg_str, CgLayout, CgPosition, CodegenProgram, CG_INVALID_ID,
};
use skia_rs_sksl_glsl::glsl::generate_glsl;
use skia_rs_sksl_glsl::pipeline_stage::{
    convert_program, PipelineStageCallbacks, PipelineStageConfig,
};
use skia_rs_sksl_glsl::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, GLSLGeneration,
    GlslSettings, IntrinsicKind, Layout, LiteralValue, ModuleType, NumberKind, OperatorKind,
    Position, PrettyPrint, ProgramElementIr, ProgramIr, ProgramKind, ShaderCaps,
    SpecializationEntry, SpvDim, StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent, TypeIr,
    TypeKind, VarIr, INVALID_ID,
};

#[inline]
fn cvt_layout(l: CgLayout) -> Layout {
    Layout {
        flags: l.flags,
        location: l.location,
        offset: l.offset,
        binding: l.binding,
        texture: l.texture,
        sampler: l.sampler,
        index: l.index,
        set: l.set,
        builtin: l.builtin,
        input_attachment_index: l.input_attachment_index,
        local_size_x: l.local_size_x,
        local_size_y: l.local_size_y,
        local_size_z: l.local_size_z,
    }
}

#[inline]
fn cvt_pos(p: CgPosition) -> Position {
    Position {
        start_offset: p.start_offset,
        end_offset: p.end_offset,
    }
}

#[inline]
fn opt_id(v: u32) -> Option<u32> {
    if v == CG_INVALID_ID { None } else { Some(v) }
}

fn to_glsl_ir(cg: &mut CodegenProgram) -> ProgramIr {
    let mut ir = ProgramIr::new();
    ir.types.reserve(cg.types.len());
    for t in cg.types.drain(..) {
        let fields = t
            .fields
            .into_iter()
            .map(|f| FieldIr {
                layout: cvt_layout(f.layout),
                modifier_flags: f.modifier_flags,
                name: f.name,
                type_id: f.type_id,
            })
            .collect();
        let builtin_tag = if t.builtin_tag <= 11 {
            BuiltinTypeTag::from_u8(t.builtin_tag)
        } else {
            BuiltinTypeTag::None
        };
        ir.add_type(TypeIr {
            name: t.name,
            display_name: t.display_name,
            type_kind: TypeKind::from_i8(t.type_kind),
            number_kind: NumberKind::from_i8(t.number_kind),
            resolved_type: t.resolved_scalar_type,
            component_type: t.component_type,
            columns: t.columns,
            rows: t.rows,
            dimensions: SpvDim::from_i32(t.dimensions),
            builtin_tag,
            is_effect_child: t.is_effect_child,
            is_opaque: t.is_opaque,
            fields,
        });
    }
    ir.vars.reserve(cg.vars.len());
    for v in cg.vars.drain(..) {
        ir.add_var(VarIr {
            name: v.name,
            mangled_name: v.mangled_name,
            type_id: v.type_id,
            layout: cvt_layout(v.layout),
            modifier_flags: v.modifier_flags,
            is_builtin: v.is_builtin,
        });
    }
    ir.funcs.reserve(cg.funcs.len());
    for f in cg.funcs.drain(..) {
        ir.add_func(FuncDeclIr {
            name: f.name,
            mangled_name: f.mangled_name,
            return_type: f.return_type,
            modifier_flags: f.modifier_flags,
            module_type: ModuleType::from_i8(f.module_type),
            intrinsic_kind: IntrinsicKind::from_i8(f.intrinsic_kind),
            is_main: f.is_main,
            params: f.params,
            main_coords_param: opt_id(f.main_coords_param),
            main_input_color_param: opt_id(f.main_input_color_param),
            main_dest_color_param: opt_id(f.main_dest_color_param),
        });
    }
    ir.exprs.reserve(cg.exprs.len());
    for (idx, e) in cg.exprs.drain(..).enumerate() {
        let kind = match e.kind {
            0 => ExprIr::Binary {
                op: OperatorKind::from_u8(e.op),
                left: e.a,
                right: e.b,
                right_contains_rt_adjust: e.flag,
            },
            1 => ExprIr::ChildCall {
                child: e.aux_type_or_func,
                args: e.children,
            },
            2 | 3 | 7 | 8 => {
                let args = if e.children.is_empty() && e.a != INVALID_ID {
                    vec![e.a]
                } else {
                    e.children
                };
                ExprIr::ConstructorAny {
                    type_id: e.aux_type_or_func,
                    args,
                }
            }
            4 => ExprIr::ConstructorArrayCast {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            5 => ExprIr::ConstructorCompound {
                type_id: e.aux_type_or_func,
                args: e.children,
                first_arg_is_trivial: e.flag,
            },
            6 => ExprIr::ConstructorDiagonalMatrix {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            9 | 10 => ExprIr::ConstructorCast {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            11 => ExprIr::Empty,
            12 => ExprIr::FieldAccess {
                base: e.a,
                field_index: e.b as usize,
                owner_kind: FieldAccessOwnerKind::from_i8(e.owner_kind),
            },
            13 => ExprIr::FunctionCall {
                call_site_id: idx as u32,
                func: e.aux_type_or_func,
                args: e.children,
            },
            14 => ExprIr::Index {
                base: e.a,
                index: e.b,
            },
            15 => ExprIr::Literal {
                value: LiteralValue::Bool(e.int_val != 0),
            },
            16 => ExprIr::Literal {
                value: LiteralValue::Int(e.int_val),
            },
            17 => ExprIr::Literal {
                value: LiteralValue::Float(e.float_val),
            },
            18 => ExprIr::Postfix {
                op: OperatorKind::from_u8(e.op),
                operand: e.a,
            },
            19 => ExprIr::Prefix {
                op: OperatorKind::from_u8(e.op),
                operand: e.a,
            },
            20 => ExprIr::Setting { name: e.text },
            21 => ExprIr::Swizzle {
                base: e.a,
                components: e.swizzle.iter().map(|&c| SwizzleComponent::from_i8(c)).collect(),
            },
            22 => ExprIr::Ternary {
                test: e.a,
                if_true: e.b,
                if_false: e.c,
            },
            _ => ExprIr::VariableReference {
                var: e.aux_type_or_func,
                pos: cvt_pos(e.pos),
            },
        };
        ir.add_expr(ExprNode {
            expr_type: e.expr_type,
            kind,
        });
    }
    ir.stmts.reserve(cg.stmts.len());
    for s in cg.stmts.drain(..) {
        let kind = match s.kind {
            0 => StmtIr::Block {
                is_scope: s.flag,
                children: s.children,
            },
            1 => StmtIr::Break,
            2 => StmtIr::Continue,
            3 => StmtIr::Discard,
            4 => StmtIr::Do {
                stmt: s.a,
                test: s.b,
            },
            5 => StmtIr::Expression {
                expr: s.a,
                has_side_effects: s.flag,
            },
            6 => StmtIr::For {
                init: opt_id(s.a),
                test: opt_id(s.b),
                next: opt_id(s.c),
                body: s.d,
            },
            7 => StmtIr::If {
                test: s.a,
                if_true: s.b,
                if_false: opt_id(s.c),
            },
            8 => StmtIr::Nop,
            9 => StmtIr::Return { expr: opt_id(s.a) },
            10 => StmtIr::Switch {
                value: s.a,
                cases: s
                    .cases
                    .into_iter()
                    .map(|c| SwitchCaseIr {
                        is_default: c.is_default,
                        value: c.value,
                        stmt: c.stmt,
                    })
                    .collect(),
            },
            _ => StmtIr::VarDeclaration {
                var: s.a,
                base_type: s.b,
                array_size: s.array_size,
                value: opt_id(s.c),
                pos: cvt_pos(s.pos),
                opaque_decl_ptr: s.opaque_decl_ptr,
            },
        };
        ir.add_stmt(StmtNode {
            is_empty: s.is_empty,
            kind,
        });
    }
    ir.elements.reserve(cg.elements.len());
    for el in cg.elements.drain(..) {
        let elem = match el.kind {
            0 => ProgramElementIr::Extension { name: el.name },
            1 => {
                let body_children = match ir.stmts.get(el.b as usize) {
                    Some(StmtNode {
                        kind: StmtIr::Block { children, .. },
                        ..
                    }) => children.clone(),
                    _ => Vec::new(),
                };
                ProgramElementIr::Function {
                    decl: el.a,
                    body_children,
                }
            }
            2 => ProgramElementIr::FunctionPrototype { decl: el.a },
            3 => ProgramElementIr::GlobalVar { decl: el.a },
            4 => ProgramElementIr::InterfaceBlock {
                var: el.a,
                type_name: el.name,
                struct_type: el.b,
                instance_name: el.instance_name,
                array_size: el.array_size,
            },
            5 => ProgramElementIr::Modifiers {
                layout: cvt_layout(el.layout),
                modifier_flags: el.modifier_flags,
            },
            6 => ProgramElementIr::StructDefinition { type_id: el.a },
            _ => continue,
        };
        ir.add_element(elem, el.is_shared);
    }
    ir.usage_var_names = std::mem::take(&mut cg.usage_var_names);
    for (func_id, entries) in cg.spec_funcs.drain(..) {
        let slot = ir
            .specialization
            .func_specializations
            .entry(func_id)
            .or_default();
        for entry in entries {
            slot.push(SpecializationEntry {
                param_mappings: entry
                    .into_iter()
                    .map(|m| (m.param_var, m.target_var, m.desc))
                    .collect(),
            });
        }
    }
    for (call_site_id, parent_idx, target_idx) in cg.spec_calls.drain(..) {
        ir.specialization
            .call_map
            .insert((call_site_id, parent_idx), target_idx);
    }
    ir
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiGlslSettings {
    pub kind: i8,
    pub frag_color_is_in_out: bool,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub force_no_rt_flip: bool,
    pub optimize: bool,
    pub rt_flip_uniform: u8,
    pub pretty_print: u8,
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
    out.push_str(cg_str(ptr, len));
}

struct FfiCallbacksAdapter {
    vtable: FfiPipelineStageCallbacks,
}

impl PipelineStageCallbacks for FfiCallbacksAdapter {
    fn get_main_name(&mut self) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.get_main_name {
            unsafe { f(self.vtable.ctx, (&mut out as *mut String).cast(), receive_string) };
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
                    (&mut out as *mut String).cast(),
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
            unsafe { f(self.vtable.ctx, declaration.as_ptr(), declaration.len()) };
        }
    }

    fn define_struct(&mut self, definition: &str) {
        if let Some(f) = self.vtable.define_struct {
            unsafe { f(self.vtable.ctx, definition.as_ptr(), definition.len()) };
        }
    }

    fn declare_global(&mut self, declaration: &str) {
        if let Some(f) = self.vtable.declare_global {
            unsafe { f(self.vtable.ctx, declaration.as_ptr(), declaration.len()) };
        }
    }

    fn declare_uniform(&mut self, opaque_decl_ptr: usize) -> String {
        let mut out = String::new();
        if let Some(f) = self.vtable.declare_uniform {
            unsafe {
                f(
                    self.vtable.ctx,
                    opaque_decl_ptr,
                    (&mut out as *mut String).cast(),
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
                    (&mut out as *mut String).cast(),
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
                    (&mut out as *mut String).cast(),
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
                    (&mut out as *mut String).cast(),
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
                    (&mut out as *mut String).cast(),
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
                    (&mut out as *mut String).cast(),
                    receive_string,
                );
            }
        }
        out
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_glsl_generate(
    prog: *mut c_void,
    caps: *const FfiShaderCaps,
    settings: *const FfiGlslSettings,
    ctx: *mut c_void,
    on_output: FfiStringCallback,
    on_error: FfiErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let ir = to_glsl_ir(&mut *(prog as *mut CodegenProgram));
    let c = &*caps;
    let s = &*settings;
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
        version_decl_string: cg_opt_string(c.version_decl_ptr, c.version_decl_len),
        shader_derivative_extension_string: cg_opt_string(
            c.shader_derivative_ext_ptr,
            c.shader_derivative_ext_len,
        ),
        external_texture_extension_string: cg_opt_string(
            c.external_texture_ext_ptr,
            c.external_texture_ext_len,
        ),
        second_external_texture_extension_string: cg_opt_string(
            c.second_external_texture_ext_ptr,
            c.second_external_texture_ext_len,
        ),
        fb_fetch_color_name: cg_opt_string(c.fb_fetch_color_name_ptr, c.fb_fetch_color_name_len),
    };
    let rust_settings = GlslSettings {
        kind: ProgramKind::from_i8(s.kind),
        frag_color_is_in_out: s.frag_color_is_in_out,
        force_high_precision: s.force_high_precision,
        sharpen_textures: s.sharpen_textures,
        force_no_rt_flip: s.force_no_rt_flip,
        optimize: s.optimize,
        rt_flip_uniform: s.rt_flip_uniform,
        pretty_print: PrettyPrint::from_u8(s.pretty_print),
    };

    let output = generate_glsl(&ir, &rust_caps, rust_settings);
    if let Some(err_cb) = on_error {
        for (pos, msg) in &output.errors {
            err_cb(ctx, pos.start_offset, pos.end_offset, msg.as_ptr(), msg.len());
        }
    }
    if let Some(out_cb) = on_output {
        out_cb(ctx, output.code.as_ptr(), output.code.len());
    }
    output.errors.is_empty()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_stage_convert(
    prog: *mut c_void,
    cfg: *const FfiPipelineStageConfig,
    cbs: *const FfiPipelineStageCallbacks,
) {
    if prog.is_null() || cfg.is_null() || cbs.is_null() {
        return;
    }
    let ir = to_glsl_ir(&mut *(prog as *mut CodegenProgram));
    let c = &*cfg;
    let rust_cfg = PipelineStageConfig {
        program_kind: ProgramKind::from_i8(c.program_kind),
        sample_coords: cg_opt_string(c.sample_coords_ptr, c.sample_coords_len),
        input_color: cg_opt_string(c.input_color_ptr, c.input_color_len),
        dest_color: cg_opt_string(c.dest_color_ptr, c.dest_color_len),
    };
    let mut adapter = FfiCallbacksAdapter { vtable: *cbs };
    convert_program(&ir, &rust_cfg, &mut adapter);
}
