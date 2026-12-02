//! C++/Rust FFI exports for Phase 4B Module P4.21 (`skia-rs-graphite-precompile`).
//!
//! Thin `extern "C"` boundary delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia-rs-graphite-precompile`.

use core::ffi::c_void;
use core::slice;

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;

use skia_rs_graphite_precompile::blender::{
    self, BlenderInputDesc, BlenderListPlan, BlenderListSelection,
};
use skia_rs_graphite_precompile::color_filter;
use skia_rs_graphite_precompile::context::{
    self, PrecompileContextHost, StatOptions,
};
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
fn blend_mode_from_i32(v: i32) -> BlendMode {
    BlendMode::from_i32(v).unwrap_or(BlendMode::SrcOver)
}

#[inline]
fn coverage_from_i32(v: i32) -> Coverage {
    Coverage::from_i32(v).unwrap_or(Coverage::None)
}

// ============================================================================
// General option selection
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_select_option_index(
    counts_ptr: *const i32,
    counts_len: usize,
    desired_option: i32,
    out_index: *mut usize,
    out_child_combo: *mut i32,
) -> bool {
    let counts = if counts_ptr.is_null() || counts_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(counts_ptr, counts_len)
    };
    if let Some((idx, child)) = types::select_option_index(counts, desired_option) {
        if !out_index.is_null() {
            *out_index = idx;
        }
        if !out_child_combo.is_null() {
            *out_child_combo = child;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_sum_option_combos(
    counts_ptr: *const i32,
    counts_len: usize,
) -> i32 {
    if counts_ptr.is_null() || counts_len == 0 {
        return 0;
    }
    types::sum_option_combos(slice::from_raw_parts(counts_ptr, counts_len))
}

// ============================================================================
// PrecompileContext
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_compute_purge_cutoff_ns(
    now_ns: i64,
    ms_not_used: i64,
) -> i64 {
    context::compute_purge_cutoff_ns(now_ns, ms_not_used)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_decide_stats_action(stat_option: i32) -> i32 {
    let opt = StatOptions::from_i32(stat_option).unwrap_or(StatOptions::PipelineCache);
    context::decide_stats_report_action(opt) as i32
}

struct FfiContextHost {
    ctx: *mut c_void,
    deserialize_cb: Option<extern "C" fn(*mut c_void) -> bool>,
    create_handle_cb: Option<extern "C" fn(*mut c_void)>,
    has_step_cb: Option<extern "C" fn(*mut c_void) -> bool>,
    compute_hash_cb: Option<extern "C" fn(*mut c_void) -> u32>,
    format_label_cb: Option<extern "C" fn(*mut c_void)>,
    check_ext_cb: Option<extern "C" fn(*mut c_void, *mut bool) -> bool>,
}

impl PrecompileContextHost for FfiContextHost {
    fn deserialize_pipeline_key(&mut self) -> bool {
        self.deserialize_cb.map_or(false, |cb| cb(self.ctx))
    }
    fn create_precompile_handle(&mut self) {
        if let Some(cb) = self.create_handle_cb {
            cb(self.ctx);
        }
    }
    fn has_render_step(&self) -> bool {
        self.has_step_cb.map_or(false, |cb| cb(self.ctx))
    }
    fn compute_unique_hash(&self) -> u32 {
        self.compute_hash_cb.map_or(0, |cb| cb(self.ctx))
    }
    fn format_pipeline_label(&mut self) {
        if let Some(cb) = self.format_label_cb {
            cb(self.ctx);
        }
    }
    fn check_external_format(&mut self) -> Option<bool> {
        let cb = self.check_ext_cb?;
        let mut has_ext = false;
        if cb(self.ctx, &mut has_ext) {
            Some(has_ext)
        } else {
            None
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_execute_precompile(
    precompile_enabled: bool,
    ctx: *mut c_void,
    deserialize_cb: Option<extern "C" fn(*mut c_void) -> bool>,
    create_handle_cb: Option<extern "C" fn(*mut c_void)>,
) -> bool {
    let mut host = FfiContextHost {
        ctx,
        deserialize_cb,
        create_handle_cb,
        has_step_cb: None,
        compute_hash_cb: None,
        format_label_cb: None,
        check_ext_cb: None,
    };
    context::execute_precompile(&mut host, precompile_enabled)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_execute_get_label(
    precompile_enabled: bool,
    want_hash: bool,
    ctx: *mut c_void,
    deserialize_cb: Option<extern "C" fn(*mut c_void) -> bool>,
    has_step_cb: Option<extern "C" fn(*mut c_void) -> bool>,
    compute_hash_cb: Option<extern "C" fn(*mut c_void) -> u32>,
    format_label_cb: Option<extern "C" fn(*mut c_void)>,
    out_hash: *mut u32,
) -> bool {
    let mut host = FfiContextHost {
        ctx,
        deserialize_cb,
        create_handle_cb: None,
        has_step_cb,
        compute_hash_cb,
        format_label_cb,
        check_ext_cb: None,
    };
    let (ok, hash) = context::execute_get_pipeline_label(&mut host, precompile_enabled, want_hash);
    if !out_hash.is_null() {
        *out_hash = hash;
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_execute_contains_ext_format(
    precompile_enabled: bool,
    ctx: *mut c_void,
    check_ext_cb: Option<extern "C" fn(*mut c_void, *mut bool) -> bool>,
) -> i32 {
    let mut host = FfiContextHost {
        ctx,
        deserialize_cb: None,
        create_handle_cb: None,
        has_step_cb: None,
        compute_hash_cb: None,
        format_label_cb: None,
        check_ext_cb,
    };
    context::execute_contains_external_format(&mut host, precompile_enabled) as i32
}

// ============================================================================
// PublicPrecompile
// ============================================================================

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
        coverage: coverage_from_i32(r_coverage),
        requires_depth: r_requires_depth,
        uses_stencil: r_uses_stencil,
        requires_msaa: r_requires_msaa,
    };
    let p = PassMatchProps {
        draw_types: p_draw_types,
        with_primitive_blender: p_with_prim_blender,
        coverage: coverage_from_i32(p_coverage),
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

#[repr(C)]
#[derive(Copy, Clone)]
pub struct PrecompilePassStepFfi {
    pub kind: i32,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: i32,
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
// PaintOption
// ============================================================================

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
    let ct = ColorType::from_i32(dst_color_type).unwrap_or(ColorType::Unknown);
    paint_option::should_dither(dither_flag, ct, has_shader, shader_is_constant)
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
        blend_mode_from_i32(primitive_blend_mode),
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_prim_blend_is_opaque(
    src_is_opaque: bool,
    primitive_blend_mode: i32,
) -> bool {
    paint_option::primitive_blend_result_is_opaque(
        src_is_opaque,
        blend_mode_from_i32(primitive_blend_mode),
    )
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
    paint_option::compute_effective_coverage(
        coverage_from_i32(renderer_coverage),
        has_clip_shader,
        analytic_clip,
    ) as i32
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FinalBlendDecisionFfi {
    pub effective_coverage: i32,
    pub optimize_src_blend: bool,
    pub final_blend_mode: i32,
    pub use_fixed_blend_mode: bool,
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
        blend_mode_from_i32(initial_blend_mode),
        is_opaque,
        coverage_from_i32(renderer_coverage),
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

// ============================================================================
// PaintOptions
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_shader_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    let s = if counts.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(counts, len)
    };
    paint_options::num_shader_combinations(s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_cf_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    let s = if counts.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(counts, len)
    };
    paint_options::num_color_filter_combinations(s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_blend_combos(
    num_blend_modes: i32,
    blender_child_combos: *const i32,
    len: usize,
) -> i32 {
    let s = if blender_child_combos.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(blender_child_combos, len)
    };
    paint_options::num_blend_combinations(num_blend_modes, s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_num_clip_combos(
    counts: *const i32,
    len: usize,
) -> i32 {
    let s = if counts.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(counts, len)
    };
    paint_options::num_clip_shader_combinations(s)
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
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_paint_combo(
    desired: i32,
    num_clip: i32,
    num_blend: i32,
    num_cf: i32,
    out_shader: *mut i32,
    out_cf: *mut i32,
    out_blend: *mut i32,
    out_clip: *mut i32,
) {
    let d = paint_options::decompose_paint_combination(desired, num_clip, num_blend, num_cf);
    if !out_shader.is_null() {
        *out_shader = d.shader_combo;
    }
    if !out_cf.is_null() {
        *out_cf = d.color_filter_combo;
    }
    if !out_blend.is_null() {
        *out_blend = d.blend_combo;
    }
    if !out_clip.is_null() {
        *out_clip = d.clip_shader_combo;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_select_final_blender(
    num_blend_modes: usize,
    blender_combos: *const i32,
    num_blenders: usize,
    desired_blend: i32,
    out_kind: *mut i32,
    out_index: *mut usize,
    out_child_combo: *mut i32,
) {
    let combos = if blender_combos.is_null() || num_blenders == 0 {
        &[]
    } else {
        slice::from_raw_parts(blender_combos, num_blenders)
    };
    let sel = paint_options::select_final_blender(num_blend_modes, combos, desired_blend);
    match sel {
        SelectedBlender::BlendModeIndex(idx) => {
            if !out_kind.is_null() {
                *out_kind = 0;
            }
            if !out_index.is_null() {
                *out_index = idx;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = 0;
            }
        }
        SelectedBlender::BlenderOption { index, child_combo } => {
            if !out_kind.is_null() {
                *out_kind = 1;
            }
            if !out_index.is_null() {
                *out_index = index;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = child_combo;
            }
        }
        SelectedBlender::DefaultSrcOver => {
            if !out_kind.is_null() {
                *out_kind = 2;
            }
            if !out_index.is_null() {
                *out_index = 0;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = 0;
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_prefer_fixed_src_blend(
    draw_types: u16,
    coverage: i32,
) -> bool {
    paint_options::should_prefer_fixed_src_blend(draw_types, coverage_from_i32(coverage))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_has_analytic_clip(draw_types: u16) -> bool {
    paint_options::has_analytic_clip_flag(draw_types)
}

// ============================================================================
// PrecompileBlender
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BlenderInputDescFfi {
    pub is_null: bool,
    pub has_blend_mode: bool,
    pub blend_mode: i32,
    pub num_combinations: i32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_classify_blend_mode(blend_mode: i32) -> i32 {
    blender::classify_blend_mode(blend_mode_from_i32(blend_mode)) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_from_blenders(
    inputs_ptr: *const BlenderInputDescFfi,
    inputs_len: usize,
    out_has_pd: *mut bool,
    out_has_hslc: *mut bool,
    out_fixed_indices: *mut usize,
    out_fixed_len: *mut usize,
    out_num_combos: *mut i32,
) {
    let raw = if inputs_ptr.is_null() || inputs_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(inputs_ptr, inputs_len)
    };
    let inputs: Vec<BlenderInputDesc> = raw
        .iter()
        .map(|d| BlenderInputDesc {
            is_null: d.is_null,
            as_blend_mode: if d.has_blend_mode {
                Some(blend_mode_from_i32(d.blend_mode))
            } else {
                None
            },
            num_combinations: d.num_combinations,
        })
        .collect();
    let plan = BlenderListPlan::from_blenders(&inputs);
    if !out_has_pd.is_null() {
        *out_has_pd = plan.has_porter_duff;
    }
    if !out_has_hslc.is_null() {
        *out_has_hslc = plan.has_hslc;
    }
    if !out_fixed_indices.is_null() {
        let dst = slice::from_raw_parts_mut(out_fixed_indices, inputs_len);
        for (i, &(orig_idx, _)) in plan.fixed_entries.iter().enumerate() {
            dst[i] = orig_idx;
        }
    }
    if !out_fixed_len.is_null() {
        *out_fixed_len = plan.fixed_entries.len();
    }
    if !out_num_combos.is_null() {
        *out_num_combos = plan.num_combos;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_from_modes(
    modes_ptr: *const i32,
    modes_len: usize,
    out_has_pd: *mut bool,
    out_has_hslc: *mut bool,
    out_fixed_indices: *mut usize,
    out_fixed_len: *mut usize,
    out_num_combos: *mut i32,
) {
    let raw = if modes_ptr.is_null() || modes_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(modes_ptr, modes_len)
    };
    let modes: Vec<BlendMode> = raw.iter().map(|&m| blend_mode_from_i32(m)).collect();
    let plan = BlenderListPlan::from_blend_modes(&modes);
    if !out_has_pd.is_null() {
        *out_has_pd = plan.has_porter_duff;
    }
    if !out_has_hslc.is_null() {
        *out_has_hslc = plan.has_hslc;
    }
    if !out_fixed_indices.is_null() {
        let dst = slice::from_raw_parts_mut(out_fixed_indices, modes_len);
        for (i, &(orig_idx, _)) in plan.fixed_entries.iter().enumerate() {
            dst[i] = orig_idx;
        }
    }
    if !out_fixed_len.is_null() {
        *out_fixed_len = plan.fixed_entries.len();
    }
    if !out_num_combos.is_null() {
        *out_num_combos = plan.num_combos;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_blender_list_select(
    has_pd: bool,
    has_hslc: bool,
    fixed_combos_ptr: *const i32,
    fixed_len: usize,
    desired_combination: i32,
    out_kind: *mut i32,
    out_fixed_index: *mut usize,
    out_child_combo: *mut i32,
) -> bool {
    let fixed_combos = if fixed_combos_ptr.is_null() || fixed_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(fixed_combos_ptr, fixed_len)
    };
    match BlenderListPlan::select_option(has_pd, has_hslc, fixed_combos, desired_combination) {
        Some(BlenderListSelection::PorterDuffRepresentative) => {
            if !out_kind.is_null() {
                *out_kind = 0;
            }
            if !out_fixed_index.is_null() {
                *out_fixed_index = 0;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = 0;
            }
            true
        }
        Some(BlenderListSelection::HslcRepresentative) => {
            if !out_kind.is_null() {
                *out_kind = 1;
            }
            if !out_fixed_index.is_null() {
                *out_fixed_index = 0;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = 0;
            }
            true
        }
        Some(BlenderListSelection::Fixed {
            fixed_index,
            child_combo,
        }) => {
            if !out_kind.is_null() {
                *out_kind = 2;
            }
            if !out_fixed_index.is_null() {
                *out_fixed_index = fixed_index;
            }
            if !out_child_combo.is_null() {
                *out_child_combo = child_combo;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_all_blend_modes(out_modes: *mut i32) -> usize {
    let n = blender::ALL_REPRESENTATIVE_BLEND_MODES.len();
    if !out_modes.is_null() {
        let dst = slice::from_raw_parts_mut(out_modes, n);
        for (i, &bm) in blender::ALL_REPRESENTATIVE_BLEND_MODES.iter().enumerate() {
            dst[i] = bm as i32;
        }
    }
    n
}

// ============================================================================
// PrecompileColorFilter
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_cf_is_empty(
    non_null_flags: *const bool,
    len: usize,
) -> bool {
    if non_null_flags.is_null() || len == 0 {
        return true;
    }
    color_filter::is_option_list_empty(slice::from_raw_parts(non_null_flags, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_compose_cf(
    desired: i32,
    num_outer: i32,
    num_inner: i32,
    out_inner: *mut i32,
    out_outer: *mut i32,
) {
    let (inner, outer) =
        color_filter::decompose_compose_color_filter(desired, num_outer, num_inner);
    if !out_inner.is_null() {
        *out_inner = inner;
    }
    if !out_outer.is_null() {
        *out_outer = outer;
    }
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
    color_filter::blend_mode_color_filter_is_alpha_unchanged(blend_mode_from_i32(blend_mode))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_matrix_cf_is_alpha_unchanged(desired: i32) -> bool {
    color_filter::matrix_color_filter_is_alpha_unchanged(desired)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_cs_xform_cf(
    desired: i32,
    num_src: i32,
    out_src: *mut i32,
    out_dst: *mut i32,
) {
    let (src, dst) = color_filter::decompose_color_space_xform(desired, num_src);
    if !out_src.is_null() {
        *out_src = src;
    }
    if !out_dst.is_null() {
        *out_dst = dst;
    }
}

// ============================================================================
// PrecompileImageFilter
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_simplify_blend_if(
    has_blender: bool,
    has_blend_mode: bool,
    blend_mode: i32,
) -> i32 {
    let opt = if has_blend_mode {
        Some(blend_mode_from_i32(blend_mode))
    } else {
        None
    };
    image_filter::simplify_blend_image_filter(has_blender, opt) as i32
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

// ============================================================================
// PrecompileMaskFilter
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct BlurMaskStageFfi {
    pub kind: i32,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: i32,
    pub blend_mode: i32,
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

// ============================================================================
// PrecompileRuntimeEffect
// ============================================================================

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
        PrecompileBaseType::from_i32(actual_base_type)
    } else {
        None
    };
    if has_opt && actual.is_none() {
        return false;
    }
    runtime_effect::child_option_matches_slot(expected, actual)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_rt_valid_as_child(
    has_opt: bool,
    actual_base_type: i32,
) -> bool {
    let actual = if has_opt {
        PrecompileBaseType::from_i32(actual_base_type)
    } else {
        None
    };
    if has_opt && actual.is_none() {
        return false;
    }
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
    if slot_counts.is_null() || out_slot_opts.is_null() || len == 0 {
        return;
    }
    runtime_effect::decompose_runtime_slots(
        desired,
        slice::from_raw_parts(slot_counts, len),
        slice::from_raw_parts_mut(out_slot_opts, len),
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_rt_child_noop(child_type: i32) -> i32 {
    let ct = RuntimeChildType::from_i32(child_type).unwrap_or(RuntimeChildType::Shader);
    runtime_effect::runtime_child_noop(ct) as i32
}

// ============================================================================
// PrecompileShader
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_color_shader_is_opaque(desired: i32) -> bool {
    shader::color_shader_is_opaque(desired)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_blend_shader(
    desired: i32,
    num_dst: i32,
    num_src: i32,
    out_dst: *mut i32,
    out_src: *mut i32,
    out_blend: *mut i32,
) {
    let d = shader::decompose_blend_shader(desired, num_dst, num_src);
    if !out_dst.is_null() {
        *out_dst = d.dst_combo;
    }
    if !out_src.is_null() {
        *out_src = d.src_combo;
    }
    if !out_blend.is_null() {
        *out_blend = d.blend_combo;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_blend_shader_mode_is_opaque(
    blend_mode: i32,
    src_is_opaque: bool,
    dst_is_opaque: bool,
) -> bool {
    shader::blend_shader_mode_is_opaque(
        blend_mode_from_i32(blend_mode),
        src_is_opaque,
        dst_is_opaque,
    )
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

#[repr(C)]
#[derive(Copy, Clone)]
pub struct ImageShaderComboParamsFfi {
    pub color_info_index: i32,
    pub tile_mode: i32,
    pub hw_tiled: bool,
    pub cubic_sampled: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_image_shader(
    desired: i32,
    tile_modes_ptr: *const i32,
    num_tile_modes: usize,
    num_extra: i32,
    out_params: *mut ImageShaderComboParamsFfi,
) {
    let tile_modes: Vec<TileMode> = if tile_modes_ptr.is_null() || num_tile_modes == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(tile_modes_ptr, num_tile_modes)
            .iter()
            .map(|&v| TileMode::from_i32(v).unwrap_or(TileMode::Clamp))
            .collect()
    };
    let p = shader::decompose_image_shader(desired, &tile_modes, num_extra);
    if !out_params.is_null() {
        *out_params = ImageShaderComboParamsFfi {
            color_info_index: p.color_info_index,
            tile_mode: p.tile_mode as i32,
            hw_tiled: p.hw_tiled,
            cubic_sampled: p.cubic_sampled,
        };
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_yuv_shader(
    desired: i32,
    modes_ptr: *const i32,
    num_modes: i32,
    out_params: *mut YuvShaderComboParamsFfi,
) {
    let mut modes = [YuvTilingMode::ShaderTiled; YUV_MAX_TILING_MODES];
    if !modes_ptr.is_null() {
        let n = (num_modes.max(0) as usize).min(YUV_MAX_TILING_MODES);
        let raw = slice::from_raw_parts(modes_ptr, n);
        for i in 0..n {
            modes[i] = match raw[i] {
                0 => YuvTilingMode::ShaderTiled,
                1 => YuvTilingMode::HwTiledNoSwizzle,
                2 => YuvTilingMode::HwTiledWithSwizzle,
                3 => YuvTilingMode::CubicShaderTiled,
                _ => YuvTilingMode::ShaderTiled,
            };
        }
    }
    let p = shader::decompose_yuv_image_shader(desired, &modes, num_modes);
    if !out_params.is_null() {
        *out_params = YuvShaderComboParamsFfi {
            tiling_mode: p.tiling_mode as i32,
            color_info_index: p.color_info_index,
            cubic_sampled: p.cubic_sampled,
            tile_mode_y: p.tile_mode_y as i32,
            empty_subset: p.empty_subset,
            force_channel2_swizzle: p.force_channel2_swizzle,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_setup_gradient_stops(
    flags: u16,
    out_stops: *mut i32,
) -> usize {
    let (stops, count) = shader::setup_gradient_stop_variants(flags);
    if !out_stops.is_null() {
        let dst = slice::from_raw_parts_mut(out_stops, GRADIENT_MAX_STOP_VARIANTS);
        for i in 0..count {
            dst[i] = stops[i];
        }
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
        let raw = slice::from_raw_parts(stops_ptr, n);
        stops[..n].copy_from_slice(raw);
    }
    shader::gradient_stop_count(desired, &stops, num_stops)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_lm_num_intrinsic(flags: u32) -> i32 {
    shader::local_matrix_num_intrinsic_combos(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_lm(
    desired: i32,
    flags: u32,
    out_with_lm: *mut bool,
    out_wrapped: *mut i32,
) {
    let (with_lm, wrapped) = shader::decompose_local_matrix_shader(desired, flags);
    if !out_with_lm.is_null() {
        *out_with_lm = with_lm;
    }
    if !out_wrapped.is_null() {
        *out_wrapped = wrapped;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_collapse_lm_flags(
    existing_flags: u32,
    is_perspective: bool,
    out_new_flags: *mut u32,
) -> bool {
    if let Some(nf) = shader::collapse_local_matrix_flags(existing_flags, is_perspective) {
        if !out_new_flags.is_null() {
            *out_new_flags = nf;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_cf_shader(
    desired: i32,
    num_shader: i32,
    out_shader: *mut i32,
    out_cf: *mut i32,
) {
    let (s, cf) = shader::decompose_color_filter_shader(desired, num_shader);
    if !out_shader.is_null() {
        *out_shader = s;
    }
    if !out_cf.is_null() {
        *out_cf = cf;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_wcs_shader(
    desired: i32,
    num_shader: i32,
    out_shader: *mut i32,
    out_cs: *mut i32,
) {
    let (s, cs) = shader::decompose_working_color_space_shader(desired, num_shader);
    if !out_shader.is_null() {
        *out_shader = s;
    }
    if !out_cs.is_null() {
        *out_cs = cs;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_blur_shader(
    desired: i32,
    out_stable_key: *mut u32,
    out_wrapped: *mut i32,
) {
    let (key, wrapped) = shader::decompose_blur_shader(desired);
    if !out_stable_key.is_null() {
        *out_stable_key = key;
    }
    if !out_wrapped.is_null() {
        *out_wrapped = wrapped;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_precompile_mc_num_intrinsic(num_raw: i32) -> i32 {
    shader::matrix_convolution_num_intrinsic_combos(num_raw)
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MatrixConvComboParamsFfi {
    pub stable_key: u32,
    pub wrapped_combo: i32,
    pub texture_combo: i32,
    pub uses_texture: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_mc_shader(
    desired: i32,
    num_wrapped: i32,
    out_params: *mut MatrixConvComboParamsFfi,
) {
    let p = shader::decompose_matrix_convolution_shader(desired, num_wrapped);
    if !out_params.is_null() {
        *out_params = MatrixConvComboParamsFfi {
            stable_key: p.stable_key,
            wrapped_combo: p.wrapped_combo,
            texture_combo: p.texture_combo,
            uses_texture: p.uses_texture,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_precompile_decompose_disp_shader(
    desired: i32,
    num_disp: i32,
    out_disp: *mut i32,
    out_color: *mut i32,
) {
    let (d, c) = shader::decompose_displacement_shader(desired, num_disp);
    if !out_disp.is_null() {
        *out_disp = d;
    }
    if !out_color.is_null() {
        *out_color = c;
    }
}
