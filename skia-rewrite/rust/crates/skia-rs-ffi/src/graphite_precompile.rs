//! C++/Rust FFI exports for `skia-rs-graphite-precompile`.
//!
//! Thin `extern "C"` boundary delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia-rs-graphite-precompile`.

use core::slice;

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;

use skia_rs_graphite_precompile::blender::{
    self, BlenderInputDesc, BlenderListPlan, BlenderListSelection,
};
use skia_rs_graphite_precompile::color_filter;
use skia_rs_graphite_precompile::context::{self, StatOptions};
use skia_rs_graphite_precompile::image_filter;
use skia_rs_graphite_precompile::mask_filter;
use skia_rs_graphite_precompile::paint_option;
use skia_rs_graphite_precompile::paint_options::{self, SelectedBlender};
use skia_rs_graphite_precompile::public_precompile::{
    self, PassMatchProps, RendererMatchProps, MAX_PRECOMPILE_PASS_STEPS,
};
use skia_rs_graphite_precompile::runtime_effect;
use skia_rs_graphite_precompile::shader::{
    self, YuvTilingMode, GRADIENT_MAX_STOP_VARIANTS, YUV_MAX_TILING_MODES,
};
use skia_rs_graphite_precompile::types::{
    self, Coverage, PrecompileBaseType, RuntimeChildType, TileMode,
};

#[inline]
fn bm(v: i32) -> BlendMode {
    BlendMode::from_i32(v).unwrap_or(BlendMode::SrcOver)
}

#[inline]
fn cov(v: i32) -> Coverage {
    Coverage::from_i32(v).unwrap_or(Coverage::None)
}

#[inline]
unsafe fn slice_or_empty<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 { &[] } else { slice::from_raw_parts(p, n) }
}

// ============================================================================
// Shared FFI POD types
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiPairI32 {
    pub a: i32,
    pub b: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiTripleI32 {
    pub a: i32,
    pub b: i32,
    pub c: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiQuadI32 {
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub d: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiOptionSel {
    pub found: bool,
    pub index: usize,
    pub child_combo: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiIndexedSel {
    pub found: bool,
    pub kind: i32,
    pub index: usize,
    pub child_combo: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct PrecompilePassStepFfi {
    pub kind: i32,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct NormalizedPaintOptionFfi {
    pub replace_final_blender_with_src: bool,
    pub opaque_paint_color: bool,
    pub keep_shader: bool,
    pub keep_color_filter: bool,
    pub has_primitive_blender: bool,
    pub dither: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FinalBlendDecisionFfi {
    pub effective_coverage: i32,
    pub optimize_src_blend: bool,
    pub final_blend_mode: i32,
    pub use_fixed_blend_mode: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BlenderInputDescFfi {
    pub is_null: bool,
    pub has_blend_mode: bool,
    pub blend_mode: i32,
    pub num_combinations: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct BlenderListHeaderFfi {
    pub has_pd: bool,
    pub has_hslc: bool,
    pub fixed_len: usize,
    pub num_combos: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BlurMaskStageFfi {
    pub kind: i32,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: i32,
    pub blend_mode: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ImageShaderComboParamsFfi {
    pub color_info_index: i32,
    pub tile_mode: i32,
    pub hw_tiled: bool,
    pub cubic_sampled: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct YuvShaderComboParamsFfi {
    pub tiling_mode: i32,
    pub color_info_index: i32,
    pub cubic_sampled: bool,
    pub tile_mode_y: i32,
    pub empty_subset: bool,
    pub force_channel2_swizzle: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiLmDecomp {
    pub with_lm: bool,
    pub wrapped: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBlurDecomp {
    pub stable_key: u32,
    pub wrapped: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MatrixConvComboParamsFfi {
    pub stable_key: u32,
    pub wrapped_combo: i32,
    pub texture_combo: i32,
    pub uses_texture: bool,
}

// ============================================================================
// General option selection & PrecompileContext / PublicPrecompile
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_select_option_index(
    counts_ptr: *const i32,
    counts_len: usize,
    desired_option: i32,
) -> FfiOptionSel {
    match types::select_option_index(slice_or_empty(counts_ptr, counts_len), desired_option) {
        Some((index, child_combo)) => FfiOptionSel { found: true, index, child_combo },
        None => FfiOptionSel::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_sum_option_combos(
    counts_ptr: *const i32,
    counts_len: usize,
) -> i32 {
    types::sum_option_combos(slice_or_empty(counts_ptr, counts_len))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_compute_purge_cutoff_ns(
    now_ns: i64,
    ms_not_used: i64,
) -> i64 {
    context::compute_purge_cutoff_ns(now_ns, ms_not_used)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_stats_action(stat_option: i32) -> i32 {
    context::decide_stats_report_action(
        StatOptions::from_i32(stat_option).unwrap_or(StatOptions::PipelineCache),
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_renderer_matches_pass(
    r_draw_types: u16,
    r_emits_prim_color: bool,
    r_coverage: i32,
    r_requires_depth: bool,
    r_uses_stencil: bool,
    r_requires_msaa: bool,
    p_draw_types: u16,
    p_with_prim_blender: bool,
    p_coverage: i32,
    p_ds_has_depth: bool,
    p_ds_has_stencil: bool,
    p_is_single_sampled: bool,
) -> bool {
    let r = RendererMatchProps {
        draw_types: r_draw_types,
        emits_primitive_color: r_emits_prim_color,
        coverage: cov(r_coverage),
        requires_depth: r_requires_depth,
        uses_stencil: r_uses_stencil,
        requires_msaa: r_requires_msaa,
    };
    let p = PassMatchProps {
        draw_types: p_draw_types,
        with_primitive_blender: p_with_prim_blender,
        coverage: cov(p_coverage),
        ds_has_depth: p_ds_has_depth,
        ds_has_stencil: p_ds_has_stencil,
        is_single_sampled: p_is_single_sampled,
    };
    public_precompile::renderer_matches_pass(&r, &p)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_step_paint_id(
    performs_shading: bool,
    unique_id: u32,
    invalid_id: u32,
) -> u32 {
    public_precompile::step_paint_params_id(performs_shading, unique_id, invalid_id)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_compute_load_ops(
    requires_msaa: bool,
    msaa_rtss: bool,
    load_op_affects_msaa: bool,
    out_ops: *mut u8,
) -> usize {
    let (ops, count) =
        public_precompile::compute_load_ops(requires_msaa, msaa_rtss, load_op_affects_msaa);
    if !out_ops.is_null() {
        let dst = slice::from_raw_parts_mut(out_ops, count);
        for i in 0..count {
            dst[i] = ops[i] as u8;
        }
    }
    count
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_build_pass_plan(
    draw_types: u16,
    ds_flags: i32,
    out_steps: *mut PrecompilePassStepFfi,
) -> usize {
    let (steps, len) = public_precompile::build_precompile_pass_plan(draw_types, ds_flags);
    if !out_steps.is_null() {
        let dst = slice::from_raw_parts_mut(out_steps, MAX_PRECOMPILE_PASS_STEPS);
        for i in 0..len {
            dst[i] = PrecompilePassStepFfi {
                kind: steps[i].kind as i32,
                draw_types: steps[i].draw_types,
                with_primitive_blender: steps[i].with_primitive_blender,
                coverage: steps[i].coverage as i32,
            };
        }
    }
    len
}

// ============================================================================
// PaintOption & PaintOptions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_normalize_paint_option(
    opaque_paint_color: bool,
    final_blender_is_clear: bool,
    has_shader: bool,
    shader_is_constant: bool,
    has_color_filter: bool,
    has_primitive_blender: bool,
    dither: bool,
) -> NormalizedPaintOptionFfi {
    let n = paint_option::normalize_paint_option(
        opaque_paint_color,
        final_blender_is_clear,
        has_shader,
        shader_is_constant,
        has_color_filter,
        has_primitive_blender,
        dither,
    );
    NormalizedPaintOptionFfi {
        replace_final_blender_with_src: n.replace_final_blender_with_src,
        opaque_paint_color: n.opaque_paint_color,
        keep_shader: n.keep_shader,
        keep_color_filter: n.keep_color_filter,
        has_primitive_blender: n.has_primitive_blender,
        dither: n.dither,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_should_dither(
    dither_flag: bool,
    dst_color_type: i32,
    has_shader: bool,
    shader_is_constant: bool,
) -> bool {
    paint_option::should_dither(
        dither_flag,
        ColorType::from_i32(dst_color_type).unwrap_or(ColorType::Unknown),
        has_shader,
        shader_is_constant,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_prim_color(
    has_primitive_blender: bool,
    skip_color_xform: bool,
    primitive_blend_mode: i32,
) -> i32 {
    paint_option::decide_primitive_color_mode(
        has_primitive_blender,
        skip_color_xform,
        bm(primitive_blend_mode),
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_prim_blend_is_opaque(
    src_is_opaque: bool,
    primitive_blend_mode: i32,
) -> bool {
    paint_option::primitive_blend_result_is_opaque(src_is_opaque, bm(primitive_blend_mode))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_paint_alpha(
    has_shader: bool,
    has_primitive_blender: bool,
    opaque_paint_color: bool,
) -> i32 {
    paint_option::decide_paint_alpha_mode(has_shader, has_primitive_blender, opaque_paint_color)
        as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_effective_coverage(
    renderer_coverage: i32,
    has_clip_shader: bool,
    analytic_clip: bool,
) -> i32 {
    paint_option::compute_effective_coverage(cov(renderer_coverage), has_clip_shader, analytic_clip)
        as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_resolve_final_blend(
    initial_blend_mode: i32,
    is_opaque: bool,
    renderer_coverage: i32,
    has_clip_shader: bool,
    analytic_clip: bool,
    key_gen_flags_bits: u8,
    can_use_hw_blending: bool,
) -> FinalBlendDecisionFfi {
    let d = paint_option::resolve_final_blend(
        bm(initial_blend_mode),
        is_opaque,
        cov(renderer_coverage),
        has_clip_shader,
        analytic_clip,
        key_gen_flags_bits,
        can_use_hw_blending,
    );
    FinalBlendDecisionFfi {
        effective_coverage: d.effective_coverage as i32,
        optimize_src_blend: d.optimize_src_blend,
        final_blend_mode: d.final_blend_mode as i32,
        use_fixed_blend_mode: d.use_fixed_blend_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_clip_mode(
    analytic_clip: bool,
    has_clip_shader: bool,
) -> i32 {
    paint_option::decide_clip_mode(analytic_clip, has_clip_shader) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_shader_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    paint_options::num_shader_combinations(slice_or_empty(counts, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_cf_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    paint_options::num_color_filter_combinations(slice_or_empty(counts, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_blend_combos(
    num_blend_modes: i32,
    blender_child_combos: *const i32,
    len: usize,
) -> i32 {
    paint_options::num_blend_combinations(num_blend_modes, slice_or_empty(blender_child_combos, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_clip_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    paint_options::num_clip_shader_combinations(slice_or_empty(counts, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_num_total_combos(
    num_shaders: i32,
    num_cfs: i32,
    num_blends: i32,
    num_clips: i32,
) -> i32 {
    paint_options::num_total_combinations(num_shaders, num_cfs, num_blends, num_clips)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_paint_combo(
    desired: i32,
    num_clip: i32,
    num_blend: i32,
    num_cf: i32,
) -> FfiQuadI32 {
    let d = paint_options::decompose_paint_combination(desired, num_clip, num_blend, num_cf);
    FfiQuadI32 {
        a: d.shader_combo,
        b: d.color_filter_combo,
        c: d.blend_combo,
        d: d.clip_shader_combo,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_select_final_blender(
    num_blend_modes: usize,
    blender_combos: *const i32,
    num_blenders: usize,
    desired_blend: i32,
) -> FfiIndexedSel {
    match paint_options::select_final_blender(
        num_blend_modes,
        slice_or_empty(blender_combos, num_blenders),
        desired_blend,
    ) {
        SelectedBlender::BlendModeIndex(index) => {
            FfiIndexedSel { found: true, kind: 0, index, child_combo: 0 }
        }
        SelectedBlender::BlenderOption { index, child_combo } => {
            FfiIndexedSel { found: true, kind: 1, index, child_combo }
        }
        SelectedBlender::DefaultSrcOver => {
            FfiIndexedSel { found: true, kind: 2, index: 0, child_combo: 0 }
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_prefer_fixed_src_blend(
    draw_types: u16,
    coverage: i32,
) -> bool {
    paint_options::should_prefer_fixed_src_blend(draw_types, cov(coverage))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_has_analytic_clip(draw_types: u16) -> bool {
    paint_options::has_analytic_clip_flag(draw_types)
}

// ============================================================================
// PrecompileBlender, ColorFilter, ImageFilter, MaskFilter, RuntimeEffect
// ============================================================================

#[inline]
unsafe fn finish_blender_list(
    plan: BlenderListPlan,
    max_len: usize,
    out_fixed_indices: *mut usize,
) -> BlenderListHeaderFfi {
    if !out_fixed_indices.is_null() {
        let dst = slice::from_raw_parts_mut(out_fixed_indices, max_len);
        for (i, &(orig_idx, _)) in plan.fixed_entries.iter().enumerate() {
            dst[i] = orig_idx;
        }
    }
    BlenderListHeaderFfi {
        has_pd: plan.has_porter_duff,
        has_hslc: plan.has_hslc,
        fixed_len: plan.fixed_entries.len(),
        num_combos: plan.num_combos,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_from_blenders(
    inputs_ptr: *const BlenderInputDescFfi,
    inputs_len: usize,
    out_fixed_indices: *mut usize,
) -> BlenderListHeaderFfi {
    let inputs: Vec<BlenderInputDesc> = slice_or_empty(inputs_ptr, inputs_len)
        .iter()
        .map(|d| BlenderInputDesc {
            is_null: d.is_null,
            as_blend_mode: d.has_blend_mode.then(|| bm(d.blend_mode)),
            num_combinations: d.num_combinations,
        })
        .collect();
    finish_blender_list(BlenderListPlan::from_blenders(&inputs), inputs_len, out_fixed_indices)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_from_modes(
    modes_ptr: *const i32,
    modes_len: usize,
    out_fixed_indices: *mut usize,
) -> BlenderListHeaderFfi {
    let modes: Vec<BlendMode> =
        slice_or_empty(modes_ptr, modes_len).iter().map(|&m| bm(m)).collect();
    finish_blender_list(BlenderListPlan::from_blend_modes(&modes), modes_len, out_fixed_indices)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_select(
    has_pd: bool,
    has_hslc: bool,
    fixed_combos_ptr: *const i32,
    fixed_len: usize,
    desired_combination: i32,
) -> FfiIndexedSel {
    match BlenderListPlan::select_option(
        has_pd,
        has_hslc,
        slice_or_empty(fixed_combos_ptr, fixed_len),
        desired_combination,
    ) {
        Some(BlenderListSelection::PorterDuffRepresentative) => {
            FfiIndexedSel { found: true, kind: 0, index: 0, child_combo: 0 }
        }
        Some(BlenderListSelection::HslcRepresentative) => {
            FfiIndexedSel { found: true, kind: 1, index: 0, child_combo: 0 }
        }
        Some(BlenderListSelection::Fixed { fixed_index, child_combo }) => {
            FfiIndexedSel { found: true, kind: 2, index: fixed_index, child_combo }
        }
        None => FfiIndexedSel::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_all_blend_modes(out_modes: *mut i32) -> usize {
    let n = blender::ALL_REPRESENTATIVE_BLEND_MODES.len();
    if !out_modes.is_null() {
        let dst = slice::from_raw_parts_mut(out_modes, n);
        for (i, &m) in blender::ALL_REPRESENTATIVE_BLEND_MODES.iter().enumerate() {
            dst[i] = m as i32;
        }
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_cf_is_empty(
    non_null_flags: *const bool,
    len: usize,
) -> bool {
    color_filter::is_option_list_empty(slice_or_empty(non_null_flags, len))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_compose_cf(
    desired: i32,
    num_outer: i32,
    num_inner: i32,
) -> FfiPairI32 {
    let (a, b) = color_filter::decompose_compose_color_filter(desired, num_outer, num_inner);
    FfiPairI32 { a, b }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_compose_cf_action(
    has_inner: bool,
    has_outer: bool,
) -> i32 {
    color_filter::decide_compose_color_filter_action(has_inner, has_outer) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_blend_cf_is_alpha_unchanged(blend_mode: i32) -> bool {
    color_filter::blend_mode_color_filter_is_alpha_unchanged(bm(blend_mode))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_matrix_cf_is_alpha_unchanged(desired: i32) -> bool {
    color_filter::matrix_color_filter_is_alpha_unchanged(desired)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_cs_xform_cf(
    desired: i32,
    num_src: i32,
) -> FfiPairI32 {
    let (a, b) = color_filter::decompose_color_space_xform(desired, num_src);
    FfiPairI32 { a, b }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_simplify_blend_if(
    has_blender: bool,
    has_blend_mode: bool,
    blend_mode: i32,
) -> i32 {
    image_filter::simplify_blend_image_filter(has_blender, has_blend_mode.then(|| bm(blend_mode)))
        as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_cf_if(
    has_cf: bool,
    has_input: bool,
    input_is_cf_node: bool,
) -> i32 {
    image_filter::decide_color_filter_image_filter(has_cf, has_input, input_is_cf_node) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_if_can_as_cf(
    has_cf_node: bool,
    has_input_0: bool,
) -> bool {
    image_filter::can_treat_as_color_filter(has_cf_node, has_input_0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blur_mask_stages(
    out_stages: *mut BlurMaskStageFfi,
) -> usize {
    let n = mask_filter::BLUR_MASK_PIPELINE_STAGES.len();
    if !out_stages.is_null() {
        let dst = slice::from_raw_parts_mut(out_stages, n);
        for (i, s) in mask_filter::BLUR_MASK_PIPELINE_STAGES.iter().enumerate() {
            dst[i] = BlurMaskStageFfi {
                kind: s.kind as i32,
                draw_types: s.draw_types,
                with_primitive_blender: s.with_primitive_blender,
                coverage: s.coverage as i32,
                blend_mode: s.blend_mode as i32,
            };
        }
    }
    n
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_rt_child_matches(
    expected_child_type: i32,
    has_opt: bool,
    actual_base_type: i32,
) -> bool {
    let Some(expected) = RuntimeChildType::from_i32(expected_child_type) else {
        return false;
    };
    let actual = if has_opt {
        let Some(a) = PrecompileBaseType::from_i32(actual_base_type) else { return false; };
        Some(a)
    } else {
        None
    };
    runtime_effect::child_option_matches_slot(expected, actual)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_rt_valid_as_child(
    has_opt: bool,
    actual_base_type: i32,
) -> bool {
    let actual = if has_opt {
        let Some(a) = PrecompileBaseType::from_i32(actual_base_type) else { return false; };
        Some(a)
    } else {
        None
    };
    runtime_effect::is_valid_as_runtime_child(actual)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_rt_total_child_combos(
    slot_counts: *const i32,
    len: usize,
) -> i32 {
    if slot_counts.is_null() || len == 0 {
        return 1;
    }
    runtime_effect::total_runtime_child_combinations(slice::from_raw_parts(slot_counts, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_rt_decompose_slots(
    desired: i32,
    slot_counts: *const i32,
    len: usize,
    out_slot_opts: *mut i32,
) {
    if !slot_counts.is_null() && !out_slot_opts.is_null() && len > 0 {
        runtime_effect::decompose_runtime_slots(
            desired,
            slice::from_raw_parts(slot_counts, len),
            slice::from_raw_parts_mut(out_slot_opts, len),
        );
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_rt_child_noop(child_type: i32) -> i32 {
    runtime_effect::runtime_child_noop(
        RuntimeChildType::from_i32(child_type).unwrap_or(RuntimeChildType::Shader),
    ) as i32
}

// ============================================================================
// PrecompileShader
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_color_shader_is_opaque(desired: i32) -> bool {
    shader::color_shader_is_opaque(desired)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_blend_shader(
    desired: i32,
    num_dst: i32,
    num_src: i32,
) -> FfiTripleI32 {
    let d = shader::decompose_blend_shader(desired, num_dst, num_src);
    FfiTripleI32 { a: d.dst_combo, b: d.src_combo, c: d.blend_combo }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_blend_shader_mode_is_opaque(
    blend_mode: i32,
    src_is_opaque: bool,
    dst_is_opaque: bool,
) -> bool {
    shader::blend_shader_mode_is_opaque(bm(blend_mode), src_is_opaque, dst_is_opaque)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_image_extra_combos(flags: u16) -> i32 {
    shader::image_extra_sampling_tiling_combos(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_image_default_color_infos(
    has_client_color_infos: bool,
    raw: bool,
    flags: u16,
) -> i32 {
    shader::select_image_default_color_infos(has_client_color_infos, raw, flags) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_raw_image_flags(flags: u16) -> u16 {
    shader::raw_image_effective_flags(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_image_num_intrinsic(
    num_color_infos: i32,
    num_tile_modes: i32,
    num_extra: i32,
) -> i32 {
    shader::image_shader_num_intrinsic_combos(num_color_infos, num_tile_modes, num_extra)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_image_color_info_index(
    desired: i32,
    num_tile_modes: i32,
    num_extra: i32,
) -> i32 {
    shader::image_shader_color_info_index(desired, num_tile_modes, num_extra)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_image_shader(
    desired: i32,
    tile_modes_ptr: *const i32,
    num_tile_modes: usize,
    num_extra: i32,
) -> ImageShaderComboParamsFfi {
    let tile_modes: Vec<TileMode> = slice_or_empty(tile_modes_ptr, num_tile_modes)
        .iter()
        .map(|&v| TileMode::from_i32(v).unwrap_or(TileMode::Clamp))
        .collect();
    let p = shader::decompose_image_shader(desired, &tile_modes, num_extra);
    ImageShaderComboParamsFfi {
        color_info_index: p.color_info_index,
        tile_mode: p.tile_mode as i32,
        hw_tiled: p.hw_tiled,
        cubic_sampled: p.cubic_sampled,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_setup_yuv_tiling_modes(
    flags: u16,
    out_modes: *mut i32,
) -> usize {
    let (modes, count) = shader::setup_yuv_tiling_modes(flags);
    if !out_modes.is_null() {
        let dst = slice::from_raw_parts_mut(out_modes, YUV_MAX_TILING_MODES);
        for i in 0..count {
            dst[i] = modes[i] as i32;
        }
    }
    count
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_yuv_shader(
    desired: i32,
    modes_ptr: *const i32,
    num_modes: i32,
) -> YuvShaderComboParamsFfi {
    let mut modes = [YuvTilingMode::ShaderTiled; YUV_MAX_TILING_MODES];
    if !modes_ptr.is_null() {
        let n = (num_modes.max(0) as usize).min(YUV_MAX_TILING_MODES);
        for (i, &v) in slice::from_raw_parts(modes_ptr, n).iter().enumerate() {
            modes[i] = match v {
                1 => YuvTilingMode::HwTiledNoSwizzle,
                2 => YuvTilingMode::HwTiledWithSwizzle,
                3 => YuvTilingMode::CubicShaderTiled,
                _ => YuvTilingMode::ShaderTiled,
            };
        }
    }
    let p = shader::decompose_yuv_image_shader(desired, &modes, num_modes);
    YuvShaderComboParamsFfi {
        tiling_mode: p.tiling_mode as i32,
        color_info_index: p.color_info_index,
        cubic_sampled: p.cubic_sampled,
        tile_mode_y: p.tile_mode_y as i32,
        empty_subset: p.empty_subset,
        force_channel2_swizzle: p.force_channel2_swizzle,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_setup_gradient_stops(
    flags: u16,
    out_stops: *mut i32,
) -> usize {
    let (stops, count) = shader::setup_gradient_stop_variants(flags);
    if !out_stops.is_null() {
        slice::from_raw_parts_mut(out_stops, count).copy_from_slice(&stops[..count]);
    }
    count
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_gradient_num_intrinsic(num_stops: i32) -> i32 {
    shader::gradient_num_intrinsic_combos(num_stops)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_gradient_is_opaque(
    desired: i32,
    num_stops: i32,
) -> bool {
    shader::gradient_is_opaque(desired, num_stops)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_gradient_stop_count(
    desired: i32,
    stops_ptr: *const i32,
    num_stops: i32,
) -> i32 {
    let mut stops = [0i32; GRADIENT_MAX_STOP_VARIANTS];
    if !stops_ptr.is_null() {
        let n = (num_stops.max(0) as usize).min(GRADIENT_MAX_STOP_VARIANTS);
        stops[..n].copy_from_slice(slice::from_raw_parts(stops_ptr, n));
    }
    shader::gradient_stop_count(desired, &stops, num_stops)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_lm_num_intrinsic(flags: u32) -> i32 {
    shader::local_matrix_num_intrinsic_combos(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_lm(
    desired: i32,
    flags: u32,
) -> FfiLmDecomp {
    let (with_lm, wrapped) = shader::decompose_local_matrix_shader(desired, flags);
    FfiLmDecomp { with_lm, wrapped }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_collapse_lm_flags(
    existing_flags: u32,
    is_perspective: bool,
    out_new_flags: *mut u32,
) -> bool {
    match shader::collapse_local_matrix_flags(existing_flags, is_perspective) {
        Some(nf) => {
            if !out_new_flags.is_null() { *out_new_flags = nf; }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_cf_shader(
    desired: i32,
    num_shader: i32,
) -> FfiPairI32 {
    let (a, b) = shader::decompose_color_filter_shader(desired, num_shader);
    FfiPairI32 { a, b }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_wcs_shader(
    desired: i32,
    num_shader: i32,
) -> FfiPairI32 {
    let (a, b) = shader::decompose_working_color_space_shader(desired, num_shader);
    FfiPairI32 { a, b }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_blur_shader(
    desired: i32,
) -> FfiBlurDecomp {
    let (stable_key, wrapped) = shader::decompose_blur_shader(desired);
    FfiBlurDecomp { stable_key, wrapped }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_mc_num_intrinsic(num_raw: i32) -> i32 {
    shader::matrix_convolution_num_intrinsic_combos(num_raw)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_mc_shader(
    desired: i32,
    num_wrapped: i32,
) -> MatrixConvComboParamsFfi {
    let p = shader::decompose_matrix_convolution_shader(desired, num_wrapped);
    MatrixConvComboParamsFfi {
        stable_key: p.stable_key,
        wrapped_combo: p.wrapped_combo,
        texture_combo: p.texture_combo,
        uses_texture: p.uses_texture,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decompose_disp_shader(
    desired: i32,
    num_disp: i32,
) -> FfiPairI32 {
    let (a, b) = shader::decompose_displacement_shader(desired, num_disp);
    FfiPairI32 { a, b }
}
