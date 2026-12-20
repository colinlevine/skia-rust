//! C++/Rust FFI exports for Phase 3 Module P3.9 (`skia-rs-sksl-metal`).
//!
//! Thin `extern "C"` wrapper converting the unified `CodegenProgram` IR into
//! `skia_rs_sksl_metal::types::ProgramIr` and delegating MSL code generation
//! to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_metal`.

use std::ffi::c_void;

use crate::sksl_core::{cg_opt_string, CgLayout, CgPosition, CodegenProgram, CG_INVALID_ID};
use skia_rs_sksl_metal::metal::generate_metal;
use skia_rs_sksl_metal::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, IntrinsicKind,
    Layout, LiteralValue, MetalSettings, MetalShaderCaps, NumberKind, OperatorKind, Position,
    ProgramElementIr, ProgramIr, SpvDim, StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent,
    TextureAccess, TypeIr, TypeKind, VarIr, VariableStorage,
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

fn to_metal_ir(cg: &mut CodegenProgram) -> ProgramIr {
    let mut ir = ProgramIr::new();
    ir.types.reserve(cg.types.len());
    for t in cg.types.drain(..) {
        let fields = t
            .fields
            .into_iter()
            .map(|f| FieldIr {
                pos: cvt_pos(f.pos),
                layout: cvt_layout(f.layout),
                modifier_flags: f.modifier_flags,
                name: f.name,
                type_id: f.type_id,
            })
            .collect();
        let builtin_tag = match t.builtin_tag {
            0..=9 => BuiltinTypeTag::from_u8(t.builtin_tag),
            12 => BuiltinTypeTag::Half4,
            14 => BuiltinTypeTag::AtomicUInt,
            _ => BuiltinTypeTag::None,
        };
        ir.add_type(TypeIr {
            name: t.name,
            display_name: t.display_name,
            pos: cvt_pos(t.pos),
            type_kind: TypeKind::from_i8(t.type_kind),
            number_kind: NumberKind::from_i8(t.number_kind),
            texture_access: TextureAccess::from_i8(t.texture_access),
            resolved_type: t.resolved_scalar_type,
            component_type: t.component_type,
            texture_type: t.texture_type,
            columns: t.columns,
            rows: t.rows,
            slot_count: t.slot_count,
            dimensions: SpvDim::from_i32(t.dimensions),
            builtin_tag,
            high_precision: t.high_precision,
            fields,
        });
    }
    ir.vars.reserve(cg.vars.len());
    for v in cg.vars.drain(..) {
        ir.add_var(VarIr {
            name: v.name,
            mangled_name: v.mangled_name,
            pos: cvt_pos(v.pos),
            type_id: v.type_id,
            layout: cvt_layout(v.layout),
            modifier_flags: v.modifier_flags,
            storage: VariableStorage::from_i8(v.storage),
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
            intrinsic_kind: IntrinsicKind::from_i8(f.intrinsic_kind),
            is_main: f.is_main,
            params: f.params,
            main_coords_param: opt_id(f.main_coords_param),
        });
    }
    ir.exprs.reserve(cg.exprs.len());
    for e in cg.exprs.drain(..) {
        let kind = match e.kind {
            0 => ExprIr::Binary {
                op: OperatorKind::from_u8(e.op),
                left: e.a,
                right: e.b,
            },
            2 => ExprIr::ConstructorArray {
                type_id: e.aux_type_or_func,
                args: e.children,
            },
            3 => ExprIr::ConstructorStruct {
                type_id: e.aux_type_or_func,
                args: e.children,
            },
            4 => ExprIr::ConstructorArrayCast {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            5 => ExprIr::ConstructorCompound {
                type_id: e.aux_type_or_func,
                args: e.children,
            },
            6 => ExprIr::ConstructorDiagonalMatrix {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            7 => ExprIr::ConstructorSplat {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            8 => ExprIr::ConstructorMatrixResize {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            9 => ExprIr::ConstructorScalarCast {
                type_id: e.aux_type_or_func,
                arg: e.a,
            },
            10 => ExprIr::ConstructorCompoundCast {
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
                func: e.aux_type_or_func,
                args: e.children,
                const_int_arg: if e.has_const_int { Some(e.int_val) } else { None },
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
            23 => ExprIr::VariableReference {
                var: e.aux_type_or_func,
            },
            _ => ExprIr::Empty,
        };
        ir.add_expr(ExprNode {
            expr_type: e.expr_type,
            pos: cvt_pos(e.pos),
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
            },
        };
        ir.add_stmt(StmtNode {
            is_empty: s.is_empty,
            pos: cvt_pos(s.pos),
            kind,
        });
    }
    ir.elements.reserve(cg.elements.len());
    for el in cg.elements.drain(..) {
        let elem = match el.kind {
            0 => ProgramElementIr::Extension { name: el.name },
            1 => ProgramElementIr::Function {
                decl: el.a,
                body: el.b,
            },
            2 => ProgramElementIr::FunctionPrototype { decl: el.a },
            3 => ProgramElementIr::GlobalVar {
                decl: el.a,
                pos: cvt_pos(el.pos),
            },
            4 => ProgramElementIr::InterfaceBlock {
                var: el.a,
                type_name: el.name,
                struct_type: el.b,
                instance_name: el.instance_name,
                array_size: el.array_size,
            },
            5 => ProgramElementIr::Modifiers,
            6 => ProgramElementIr::StructDefinition { type_id: el.a },
            _ => continue,
        };
        ir.add_element(elem, el.is_shared);
    }
    ir
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiMetalSettings {
    pub default_uniform_binding: i32,
    pub default_uniform_set: i32,
    pub kind: i8,
    pub sharpen_textures: bool,
    pub optimize: bool,
    pub frag_color_is_in_out: bool,
    pub rt_flip_uniform: u8,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub pretty_print: u8,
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_metal_generate(
    prog: *mut c_void,
    caps: *const FfiMetalShaderCaps,
    settings: *const FfiMetalSettings,
    ctx: *mut c_void,
    on_output: FfiMetalStringCallback,
    on_error: FfiMetalErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let ir = to_metal_ir(&mut *(prog as *mut CodegenProgram));
    let c = &*caps;
    let s = &*settings;
    let rust_caps = MetalShaderCaps {
        subgroup_support: c.subgroup_support,
        vector_clamp_min_max_support: c.vector_clamp_min_max_support,
        dual_source_blending_support: c.dual_source_blending_support,
        fb_fetch_color_name: cg_opt_string(c.fb_fetch_color_name_ptr, c.fb_fetch_color_name_len),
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
    let rust_settings = MetalSettings {
        default_uniform_binding: s.default_uniform_binding,
        default_uniform_set: s.default_uniform_set,
        kind: s.kind,
        sharpen_textures: s.sharpen_textures,
        optimize: s.optimize,
        frag_color_is_in_out: s.frag_color_is_in_out,
        rt_flip_uniform: s.rt_flip_uniform,
        use_last_frag_color: s.use_last_frag_color,
        output_secondary_color: s.output_secondary_color,
        pretty_print: s.pretty_print,
    };

    let output = generate_metal(&ir, &rust_caps, rust_settings);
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
