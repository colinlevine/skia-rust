//! C++/Rust FFI exports for Phase 3 Module P3.10 (`skia-rs-sksl-spirv`).
//!
//! Thin `extern "C"` wrapper converting the unified `CodegenProgram` IR into
//! `skia_rs_sksl_spirv::types::ProgramIr` and delegating SPIR-V 1.3 code
//! generation to `#![forbid(unsafe_code)]` crate `skia_rs_sksl_spirv`.

use std::ffi::c_void;

use crate::sksl_core::{CgLayout, CgPosition, CodegenProgram, CG_INVALID_ID};
use skia_rs_sksl_spirv::codegen::generate_spirv;
use skia_rs_sksl_spirv::types::{
    BuiltinTypeIds, ExprIr, ExprNode, FieldIr, FuncDeclIr, FunctionSpecialization, IntrinsicKind,
    Layout, NumberKind, OperatorKind, Position, ProgramElementIr, ProgramIr, SpecParamMapping,
    SpirvCaps, SpirvSettings, StmtIr, StmtNode, SwitchCaseIr, TextureAccess, TypeIr, TypeKind,
    VarIr, VariableStorage,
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

fn to_spirv_ir(cg: &mut CodegenProgram) -> ProgramIr {
    let mut p = ProgramIr::default();
    let b = &cg.builtins;
    p.builtins = BuiltinTypeIds {
        void_ty: b.void_ty,
        bool_ty: b.bool_ty,
        bool2_ty: b.bool2_ty,
        bool3_ty: b.bool3_ty,
        bool4_ty: b.bool4_ty,
        int_ty: b.int_ty,
        int2_ty: b.int2_ty,
        int3_ty: b.int3_ty,
        int4_ty: b.int4_ty,
        short_ty: b.short_ty,
        short2_ty: b.short2_ty,
        short3_ty: b.short3_ty,
        short4_ty: b.short4_ty,
        uint_ty: b.uint_ty,
        uint2_ty: b.uint2_ty,
        uint3_ty: b.uint3_ty,
        uint4_ty: b.uint4_ty,
        ushort_ty: b.ushort_ty,
        ushort2_ty: b.ushort2_ty,
        ushort3_ty: b.ushort3_ty,
        ushort4_ty: b.ushort4_ty,
        float_ty: b.float_ty,
        float2_ty: b.float2_ty,
        float3_ty: b.float3_ty,
        float4_ty: b.float4_ty,
        half_ty: b.half_ty,
        half2_ty: b.half2_ty,
        half3_ty: b.half3_ty,
        half4_ty: b.half4_ty,
        sampler_ty: b.sampler_ty,
        atomic_uint_ty: b.atomic_uint_ty,
    };
    p.builtin_frag_color_var = opt_id(b.frag_color_var);
    p.builtin_frag_coord_var = opt_id(b.frag_coord_var);
    p.builtin_clockwise_var = opt_id(b.clockwise_var);
    p.builtin_secondary_frag_color_var = opt_id(b.secondary_frag_color_var);
    p.builtin_clockwise_decl = opt_id(b.clockwise_decl);

    p.types.reserve(cg.types.len());
    for t in cg.types.drain(..) {
        p.types.push(TypeIr {
            pos: cvt_pos(t.pos),
            name: t.name,
            display_name: t.display_name,
            resolved_type: t.resolved_type,
            component_type: t.component_type,
            texture_type: t.texture_type,
            columns: t.columns,
            rows: t.rows,
            bit_width: t.bit_width,
            dimensions: t.dimensions,
            type_kind: TypeKind::from_i8(t.type_kind),
            number_kind: NumberKind::from_i8(t.number_kind),
            texture_access: TextureAccess::from_i8(t.texture_access),
            is_depth: t.is_depth,
            is_arrayed_texture: t.is_arrayed_texture,
            is_multisampled: t.is_multisampled,
            fields: t
                .fields
                .into_iter()
                .map(|f| FieldIr {
                    pos: cvt_pos(f.pos),
                    name: f.name,
                    layout: cvt_layout(f.layout),
                    modifier_flags: f.modifier_flags,
                    type_id: f.type_id,
                })
                .collect(),
        });
    }
    p.vars.reserve(cg.vars.len());
    for v in cg.vars.drain(..) {
        p.vars.push(VarIr {
            pos: cvt_pos(v.pos),
            name: v.name,
            layout: cvt_layout(v.layout),
            type_id: v.type_id,
            modifier_flags: v.modifier_flags,
            storage: VariableStorage::from_i8(v.storage),
            is_builtin: v.is_builtin,
        });
    }
    p.funcs.reserve(cg.funcs.len());
    for f in cg.funcs.drain(..) {
        p.funcs.push(FuncDeclIr {
            pos: cvt_pos(f.pos),
            name: f.name,
            mangled_name: f.mangled_name,
            description: f.description,
            return_type: f.return_type,
            params: f.params,
            intrinsic_kind: IntrinsicKind::from_i8(f.intrinsic_kind),
            is_main: f.is_main,
            has_definition: f.has_definition,
        });
    }
    p.exprs.reserve(cg.exprs.len());
    for e in cg.exprs.drain(..) {
        let op = OperatorKind::from_u8(e.op).unwrap_or(OperatorKind::Plus);
        let node = match e.kind {
            0 => ExprNode::Binary { op, left: e.a, right: e.b },
            2 => ExprNode::ConstructorArray { args: e.children },
            3 => ExprNode::ConstructorStruct { args: e.children },
            4 => ExprNode::ConstructorArrayCast { arg: e.a },
            5 => ExprNode::ConstructorCompound { args: e.children },
            6 => ExprNode::ConstructorDiagonalMatrix { arg: e.a },
            7 => ExprNode::ConstructorSplat { arg: e.a },
            8 => ExprNode::ConstructorMatrixResize { arg: e.a },
            9 => ExprNode::ConstructorScalarCast { arg: e.a },
            10 => ExprNode::ConstructorCompoundCast { arg: e.a },
            11 => ExprNode::Empty,
            12 => ExprNode::FieldAccess { base: e.a, field_index: e.b as i32 },
            13 => ExprNode::FunctionCall { func: e.aux_type_or_func, args: e.children },
            14 => ExprNode::Index { base: e.a, index: e.b },
            15 | 16 | 17 => ExprNode::Literal { value: e.double_val },
            18 => ExprNode::Postfix { op, operand: e.a },
            19 => ExprNode::Prefix { op, operand: e.a },
            21 => ExprNode::Swizzle { base: e.a, components: e.swizzle },
            22 => ExprNode::Ternary { test: e.a, if_true: e.b, if_false: e.c },
            23 => ExprNode::VariableReference { var: e.aux_type_or_func, const_value_expr: e.b },
            _ => ExprNode::Empty,
        };
        p.exprs.push(ExprIr {
            pos: cvt_pos(e.pos),
            type_id: e.expr_type,
            is_compile_time_constant: e.is_compile_time_constant,
            has_constant_value: e.has_constant_value,
            has_const_int: e.has_const_int,
            const_int_value: e.int_val,
            node,
        });
    }
    p.stmts.reserve(cg.stmts.len());
    for s in cg.stmts.drain(..) {
        let node = match s.kind {
            0 => StmtNode::Block { children: s.children },
            1 => StmtNode::Break,
            2 => StmtNode::Continue,
            3 => StmtNode::Discard,
            4 => StmtNode::Do { statement: s.a, test: s.b },
            5 => StmtNode::Expression { expr: s.a },
            6 => StmtNode::For {
                initializer: opt_id(s.a),
                test: opt_id(s.b),
                next: opt_id(s.c),
                statement: s.d,
            },
            7 => StmtNode::If {
                test: s.a,
                if_true: s.b,
                if_false: opt_id(s.c),
            },
            8 => StmtNode::Nop,
            9 => StmtNode::Return { expr: opt_id(s.a) },
            10 => StmtNode::Switch {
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
            _ => StmtNode::VarDeclaration {
                var: s.a,
                value: opt_id(s.c),
            },
        };
        p.stmts.push(StmtIr {
            pos: cvt_pos(s.pos),
            is_empty: s.is_empty,
            node,
        });
    }
    p.elements.reserve(cg.elements.len());
    for el in cg.elements.drain(..) {
        let elem = match el.kind {
            0 => ProgramElementIr::Extension { name: el.name },
            1 => ProgramElementIr::Function { func: el.a, body: el.b },
            3 => ProgramElementIr::GlobalVar { pos: cvt_pos(el.pos), var_decl: el.a },
            4 => ProgramElementIr::InterfaceBlock { pos: cvt_pos(el.pos), var: el.a },
            5 => ProgramElementIr::Modifiers { layout: cvt_layout(el.layout) },
            _ => ProgramElementIr::Other,
        };
        p.elements.push(elem);
    }
    for (func_id, entries) in cg.spec_funcs.drain(..) {
        let slot = p.specialization_map.entry(func_id).or_default();
        for entry in entries {
            slot.push(FunctionSpecialization {
                mappings: entry
                    .into_iter()
                    .map(|m| SpecParamMapping {
                        param_var: m.param_var,
                        expr_id: m.expr_id,
                        expr_description: m.desc,
                    })
                    .collect(),
            });
        }
    }
    for (call_expr_id, parent_idx, target_idx) in cg.spec_calls.drain(..) {
        p.specialized_call_map
            .insert((call_expr_id, parent_idx), target_idx);
    }
    p
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvCaps {
    pub force_std430_array_layout: bool,
    pub subgroup_support: bool,
    pub cannot_use_relaxed_precision_on_image_sample: bool,
    pub dual_source_blending_support: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub must_declare_fragment_front_facing: bool,
    pub subgroup_maximal_reconvergence: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FfiSpirvSettings {
    pub rt_flip_offset: i32,
    pub rt_flip_binding: i32,
    pub rt_flip_set: i32,
    pub default_uniform_set: i32,
    pub default_uniform_binding: i32,
    pub kind: i8,
    pub rt_flip_uniform: u8,
    pub force_high_precision: bool,
    pub sharpen_textures: bool,
    pub force_no_rt_flip: bool,
    pub use_vulkan_push_constants_for_ganesh_rt_adjust: bool,
}

pub type FfiWordsCallback = extern "C" fn(ctx: *mut c_void, ptr: *const u32, word_count: usize);
pub type FfiErrorCallback = extern "C" fn(
    ctx: *mut c_void,
    start_offset: i32,
    end_offset: i32,
    msg_ptr: *const u8,
    msg_len: usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sksl_spirv_generate(
    prog: *mut c_void,
    caps: *const FfiSpirvCaps,
    settings: *const FfiSpirvSettings,
    ctx: *mut c_void,
    on_words: FfiWordsCallback,
    on_error: FfiErrorCallback,
) -> bool {
    if prog.is_null() || caps.is_null() || settings.is_null() {
        return false;
    }
    let mut ir = to_spirv_ir(&mut *(prog as *mut CodegenProgram));
    let c = &*caps;
    let s = &*settings;
    let rust_caps = SpirvCaps {
        force_std430_array_layout: c.force_std430_array_layout,
        subgroup_support: c.subgroup_support,
        cannot_use_relaxed_precision_on_image_sample: c
            .cannot_use_relaxed_precision_on_image_sample,
        dual_source_blending_support: c.dual_source_blending_support,
        rewrite_matrix_vector_multiply: c.rewrite_matrix_vector_multiply,
        must_declare_fragment_front_facing: c.must_declare_fragment_front_facing,
        subgroup_maximal_reconvergence: c.subgroup_maximal_reconvergence,
        _pad: 0,
    };
    let rust_settings = SpirvSettings {
        rt_flip_offset: s.rt_flip_offset,
        rt_flip_binding: s.rt_flip_binding,
        rt_flip_set: s.rt_flip_set,
        default_uniform_set: s.default_uniform_set,
        default_uniform_binding: s.default_uniform_binding,
        kind: s.kind,
        rt_flip_uniform: s.rt_flip_uniform,
        force_high_precision: s.force_high_precision,
        sharpen_textures: s.sharpen_textures,
        force_no_rt_flip: s.force_no_rt_flip,
        use_vulkan_push_constants_for_ganesh_rt_adjust: s
            .use_vulkan_push_constants_for_ganesh_rt_adjust,
        _pad: [0; 2],
    };

    let output = generate_spirv(&mut ir, &rust_caps, &rust_settings);
    for (pos, msg) in &output.errors {
        on_error(ctx, pos.start_offset, pos.end_offset, msg.as_ptr(), msg.len());
    }
    on_words(ctx, output.words.as_ptr(), output.words.len());
    output.ok()
}
