//! C++/Rust FFI exports for Phase 3 Module P3.11 (`skia-rs-sksl-wgsl`).
//!
//! Thin `extern "C"` wrapper converting the unified `CodegenProgram` IR into
//! `skia_rs_sksl_wgsl::types::ProgramIr` and delegating WGSL code generation
//! to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_wgsl`.

use std::ffi::c_void;

use crate::sksl_core::{CgLayout, CgPosition, CodegenProgram, CG_INVALID_ID};
use skia_rs_sksl_wgsl::types::{
    BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr, IntrinsicKind,
    Layout, LiteralValue, NumberKind, OperatorKind, Position, ProgramElementIr, ProgramIr, SpvDim,
    StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent, TextureAccess, TypeIr, TypeKind, VarIr,
    VariableRefKind, VariableStorage, WgslSettings, WgslShaderCaps,
};
use skia_rs_sksl_wgsl::wgsl::generate_wgsl;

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

fn to_wgsl_ir(cg: &mut CodegenProgram) -> ProgramIr {
    let mut ir = ProgramIr::new();
    ir.types.reserve(cg.types.len());
    for t in cg.types.drain(..) {
        let builtin_tag = match t.builtin_tag {
            0..=9 => BuiltinTypeTag::from_u8(t.builtin_tag),
            12 => BuiltinTypeTag::Half4,
            13 => BuiltinTypeTag::Float2,
            14 => BuiltinTypeTag::AtomicUInt,
            15 => BuiltinTypeTag::WriteOnlyTexture2D,
            16 => BuiltinTypeTag::ReadOnlyTexture2D,
            _ => BuiltinTypeTag::None,
        };
        ir.add_type(TypeIr {
            name: t.name,
            display_name: t.display_name,
            abbreviated_name: t.abbreviated_name,
            pos: cvt_pos(t.pos),
            type_kind: TypeKind::from_i8(t.type_kind),
            number_kind: NumberKind::from_i8(t.number_kind),
            texture_access: TextureAccess::from_i8(t.texture_access),
            resolved_type: t.resolved_scalar_type,
            component_type: t.component_type,
            column_type: t.column_type,
            columns: t.columns,
            rows: t.rows,
            slot_count: t.slot_count,
            dimensions: SpvDim::from_i32(t.dimensions),
            builtin_tag,
            high_precision: t.high_precision,
            is_interface_block: t.is_interface_block,
            fields: t
                .fields
                .into_iter()
                .map(|f| FieldIr {
                    pos: cvt_pos(f.pos),
                    layout: cvt_layout(f.layout),
                    modifier_flags: f.modifier_flags,
                    name: f.name,
                    type_id: f.type_id,
                })
                .collect(),
        });
    }
    ir.vars.reserve(cg.vars.len());
    for v in cg.vars.drain(..) {
        ir.add_var(VarIr {
            name: v.name,
            mangled_name: v.mangled_name,
            pos: cvt_pos(v.pos),
            var_decl_pos: cvt_pos(v.var_decl_pos),
            type_id: v.type_id,
            layout: cvt_layout(v.layout),
            modifier_flags: v.modifier_flags,
            storage: VariableStorage::from_i8(v.storage),
            is_builtin: v.is_builtin,
            interface_block_type: v.interface_block_type,
            initial_value: v.initial_value,
            write_count: v.write_count,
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
                ref_kind: VariableRefKind::from_i8(e.ref_kind),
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
            5 => StmtIr::Expression { expr: s.a },
            6 => StmtIr::For {
                init: opt_id(s.a),
                test: opt_id(s.b),
                next: opt_id(s.c),
                body: s.d,
                unroll_count: if s.has_unroll_info {
                    Some(s.unroll_count)
                } else {
                    None
                },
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
                pos: cvt_pos(el.pos),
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
            5 => ProgramElementIr::Modifiers {
                pos: cvt_pos(el.pos),
                layout: cvt_layout(el.layout),
            },
            6 => ProgramElementIr::StructDefinition { type_id: el.a },
            _ => continue,
        };
        ir.add_element(elem, el.is_shared);
    }
    ir
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslShaderCaps {
    pub subgroup_support: bool,
    pub subgroup_maximal_reconvergence: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub float_is_32_bits: bool,
    pub integer_support: bool,
    pub builtin_determinant_support: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub perlin_noise_rounding_fix: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiWgslSettings {
    pub default_uniform_binding: i32,
    pub default_uniform_set: i32,
    pub kind: i8,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub optimize: bool,
    pub use_last_frag_color: bool,
    pub output_secondary_color: bool,
    pub use_subgroups: bool,
    pub pretty_print: u8,
    pub include_synthetic_code: u8,
    pub emit_debug_comments: bool,
}

pub type WgslStringCallback = extern "C" fn(ctx: *mut c_void, ptr: *const u8, len: usize);
pub type WgslErrorCallback = extern "C" fn(
    ctx: *mut c_void,
    start_offset: i32,
    end_offset: i32,
    msg_ptr: *const u8,
    msg_len: usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_wgsl_generate(
    prog: *mut c_void,
    caps: *const FfiWgslShaderCaps,
    settings: *const FfiWgslSettings,
    ctx: *mut c_void,
    on_output: WgslStringCallback,
    on_error: WgslErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let ir = to_wgsl_ir(&mut *(prog as *mut CodegenProgram));
    let c = &*caps;
    let s = &*settings;
    let rust_caps = WgslShaderCaps {
        subgroup_support: c.subgroup_support,
        subgroup_maximal_reconvergence: c.subgroup_maximal_reconvergence,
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
    let rust_settings = WgslSettings {
        default_uniform_binding: s.default_uniform_binding,
        default_uniform_set: s.default_uniform_set,
        kind: s.kind,
        force_high_precision: s.force_high_precision,
        sharpen_textures: s.sharpen_textures,
        optimize: s.optimize,
        use_last_frag_color: s.use_last_frag_color,
        output_secondary_color: s.output_secondary_color,
        use_subgroups: s.use_subgroups,
        pretty_print: s.pretty_print,
        include_synthetic_code: s.include_synthetic_code,
        emit_debug_comments: s.emit_debug_comments,
        _pad: [0; 2],
    };

    let out = generate_wgsl(&ir, &rust_caps, &rust_settings);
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
