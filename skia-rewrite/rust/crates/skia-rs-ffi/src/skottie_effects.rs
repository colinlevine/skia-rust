//! C++/Rust FFI bindings for `skia-rs-skottie-effects` (`P5.18`:
//! all 31 files in `modules/skottie/src/effects/`).

use std::ptr;
use std::slice;

use skia_rs_skottie_effects::{
    color::{
        black_and_white_coeffs, build_levels_lut, compute_brightness_contrast, compute_cc_toner,
        compute_color_overlay_matrix, compute_fill_color, compute_hue_saturation, compute_invert,
        compute_shift_channels, compute_tint_weight, compute_tritone_weight,
        easy_levels_channel_mask, LevelsChannelMapper, LevelsClipInfo, BLACK_AND_WHITE_SKSL,
        BRIGHTNESS_EFFECT_SKSL, CONTRAST_EFFECT_SKSL, SATURATE_SKSL, THRESHOLD_SKSL,
    },
    dispatch::{find_effect_kind, find_style_kind},
    filters::{
        compute_corner_pin_quads, compute_directional_blur, compute_drop_shadow,
        compute_gaussian_blur, compute_glow_style, compute_gradient_ramp, compute_linear_wipe,
        compute_motion_tile, compute_radial_wipe, compute_shadow_style, compute_sharpen_kernel,
        compute_transform_effect, compute_venetian_blinds,
    },
    shaders::{
        build_fractal_noise_sksl, build_sphere_sksl, classify_sksl_prop, compute_bulge_uniforms,
        compute_displacement_uniforms, compute_fractal_noise, compute_sphere,
        displacement_to_pos, displacement_to_selector, fractal_noise_bin,
        is_valid_sksl_uniform_copy, FractalNoiseInput, SphereInput, BULGE_DISPLACEMENT_SKSL,
        DISPLACEMENT_SKSL,
    },
};

// ============================================================================
// C-ABI structs
// ============================================================================

#[repr(C)]
pub struct FfiBrightnessContrastParams {
    pub legacy_matrix: [f32; 20],
    pub contrast_coeffs: [f32; 3],
    pub brightness_coeff: f32,
    pub is_legacy: bool,
    pub has_brightness: bool,
    pub has_contrast: bool,
}

#[repr(C)]
pub struct FfiHueSaturationParams {
    pub hue_matrix: [f32; 20],
    pub light_matrix: [f32; 20],
    pub chroma_scale: f32,
    pub active: bool,
    pub has_hue: bool,
    pub has_sat: bool,
    pub has_light: bool,
}

#[repr(C)]
pub struct FfiDropShadowParams {
    pub color_argb: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub sigma: f32,
    pub shadow_only: bool,
}

#[repr(C)]
pub struct FfiGlowStyleParams {
    pub mask_cm: [f32; 20],
    pub choke_cm: [f32; 20],
    pub color_cm: [f32; 20],
    pub sigma: f32,
    pub requires_alpha_choke: bool,
    pub is_inner: bool,
}

#[repr(C)]
pub struct FfiLinearWipeParams {
    pub kind: u32,
    pub pts: [f32; 4],
    pub pos: [f32; 2],
}

#[repr(C)]
pub struct FfiMotionTileParams {
    pub tile_rect: [f32; 4],
    pub output_rect: [f32; 4],
    pub phase_shift: [f32; 2],
    pub mask_pts: [f32; 4],
    pub has_phase: bool,
}

#[repr(C)]
pub struct FfiRadialWipeParams {
    pub kind: u32,
    pub start_angle: f32,
    pub end_angle: f32,
    pub mask_sigma: f32,
    pub swap_colors: bool,
}

#[repr(C)]
pub struct FfiShadowStyleParams {
    pub cm: [f32; 20],
    pub sigma: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub has_offset: bool,
    pub is_inner: bool,
}

#[repr(C)]
pub struct FfiVenetianBlindsParams {
    pub kind: u32,
    pub g01: f32,
    pub g23: f32,
    pub pos: [f32; 4],
    pub pts: [f32; 4],
}

#[repr(C)]
pub struct FfiBulgeUniforms {
    pub center: [f32; 2],
    pub radius: [f32; 2],
    pub radius_inv: [f32; 2],
    pub h: f32,
    pub rcp_r: f32,
    pub rcp_asin_inv_r: f32,
    pub selector: f32,
    pub active: bool,
}

#[repr(C)]
pub struct FfiDisplacementUniforms {
    pub selector_matrix: [f32; 16],
    pub selector_offset: [f32; 4],
    pub displ_matrix: [f32; 9],
    pub active: bool,
    pub displ_tile_repeat: bool,
}

#[repr(C)]
pub struct FfiFractalNoiseInput {
    pub offset: [f32; 2],
    pub sub_offset: [f32; 2],
    pub fractal_type: f32,
    pub noise_type: f32,
    pub rotation: f32,
    pub uniform_scaling: f32,
    pub scale: f32,
    pub scale_width: f32,
    pub scale_height: f32,
    pub complexity: f32,
    pub sub_influence: f32,
    pub sub_scale: f32,
    pub sub_rotation: f32,
    pub evolution: f32,
    pub cycle_evolution: f32,
    pub cycle_revolutions: f32,
    pub random_seed: f32,
}

#[repr(C)]
pub struct FfiFractalNoiseOutput {
    pub noise_planes: [f32; 2],
    pub noise_weight: f32,
    pub octaves: f32,
    pub persistence: f32,
    pub filter: u32,
    pub fractal: u32,
    pub shader_matrix: [f32; 9],
    pub sub_matrix_uniform: [f32; 9],
}

#[repr(C)]
pub struct FfiSphereInput {
    pub offset: [f32; 2],
    pub radius: f32,
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub rot_order: f32,
    pub render: f32,
    pub light_color: [f32; 3],
    pub light_intensity: f32,
    pub light_height: f32,
    pub light_direction: f32,
    pub ambient: f32,
    pub diffuse: f32,
    pub specular: f32,
    pub roughness: f32,
}

#[repr(C)]
pub struct FfiSphereOutput {
    pub center: [f32; 2],
    pub radius: f32,
    pub side: u32,
    pub rot_matrix: [f32; 9],
    pub light_vec: [f32; 3],
    pub light_color: [f32; 3],
    pub ambient_light: f32,
    pub diffuse_light: f32,
    pub specular_light: f32,
    pub specular_exp: f32,
    pub bounds_ltrb: [f32; 4],
    pub has_fancy_light: bool,
}

// ============================================================================
// Dispatch (`Effects.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_find_effect(
    mn_ptr: *const u8,
    mn_len: usize,
    legacy_ty: i32,
) -> i32 {
    let mn = if !mn_ptr.is_null() {
        std::str::from_utf8(slice::from_raw_parts(mn_ptr, mn_len)).ok()
    } else {
        None
    };
    find_effect_kind(mn, legacy_ty) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_find_style(style_ty: i32) -> i32 {
    find_style_kind(style_ty) as i32
}

// ============================================================================
// Static & formatted SkSL shader source getters
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_sksl_source(
    id: u32,
    out_len: *mut usize,
) -> *const u8 {
    let src: Option<&str> = match id {
        0 => Some(BLACK_AND_WHITE_SKSL),
        1 => Some(CONTRAST_EFFECT_SKSL),
        2 => Some(BRIGHTNESS_EFFECT_SKSL),
        3 => Some(SATURATE_SKSL),
        4 => Some(THRESHOLD_SKSL),
        5 => Some(BULGE_DISPLACEMENT_SKSL),
        6 => Some(DISPLACEMENT_SKSL),
        _ => None,
    };
    match src {
        Some(s) => {
            if !out_len.is_null() {
                *out_len = s.len();
            }
            s.as_ptr()
        }
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            ptr::null()
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_build_fractal_noise_sksl(
    bin_idx: usize,
    filter: u32,
    fractal: u32,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let s = build_fractal_noise_sksl(bin_idx, filter, fractal);
    let bytes = s.as_bytes();
    if !out_buf.is_null() && cap >= bytes.len() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    bytes.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_build_sphere_sksl(
    fancy_light: bool,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let s = build_sphere_sksl(fancy_light);
    let bytes = s.as_bytes();
    if !out_buf.is_null() && cap >= bytes.len() {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    bytes.len()
}

// ============================================================================
// Color effects
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_black_and_white(
    in_coeffs: *const f32,
    out_coeffs: *mut f32,
) {
    if in_coeffs.is_null() || out_coeffs.is_null() {
        return;
    }
    let inp = slice::from_raw_parts(in_coeffs, 6);
    let res = black_and_white_coeffs([inp[0], inp[1], inp[2], inp[3], inp[4], inp[5]]);
    slice::from_raw_parts_mut(out_coeffs, 6).copy_from_slice(&res);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_brightness_contrast(
    brightness: f32,
    contrast: f32,
    use_legacy: f32,
    out: *mut FfiBrightnessContrastParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_brightness_contrast(brightness, contrast, use_legacy);
    *out = FfiBrightnessContrastParams {
        legacy_matrix: r.legacy_matrix,
        contrast_coeffs: r.contrast_coeffs,
        brightness_coeff: r.brightness_coeff,
        is_legacy: r.is_legacy,
        has_brightness: r.has_brightness,
        has_contrast: r.has_contrast,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_cc_toner(
    tone: f32,
    shadows: u32,
    darktones: u32,
    midtones: u32,
    brights: u32,
    highlights: u32,
    blend: f32,
    out_colors: *mut u32,
    out_weight: *mut f32,
) {
    let r = compute_cc_toner(tone, shadows, darktones, midtones, brights, highlights, blend);
    if !out_colors.is_null() {
        slice::from_raw_parts_mut(out_colors, 5).copy_from_slice(&r.colors);
    }
    if !out_weight.is_null() {
        *out_weight = r.weight;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_color_overlay(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    opacity_pct: f32,
    out_matrix: *mut f32,
) {
    if out_matrix.is_null() {
        return;
    }
    let m = compute_color_overlay_matrix([r, g, b, a], opacity_pct);
    slice::from_raw_parts_mut(out_matrix, 20).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_fill_color(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    opacity: f32,
) -> u32 {
    compute_fill_color([r, g, b, a], opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_hue_saturation(
    chan_ctrl: f32,
    master_hue: f32,
    master_sat: f32,
    master_light: f32,
    out: *mut FfiHueSaturationParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_hue_saturation(chan_ctrl, master_hue, master_sat, master_light);
    *out = FfiHueSaturationParams {
        hue_matrix: r.hue_matrix,
        light_matrix: r.light_matrix,
        chroma_scale: r.chroma_scale,
        active: r.active,
        has_hue: r.has_hue,
        has_sat: r.has_sat,
        has_light: r.has_light,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_invert(
    channel: f32,
    out_matrix: *mut f32,
    out_is_hsl: *mut bool,
) {
    let r = compute_invert(channel);
    if !out_matrix.is_null() {
        slice::from_raw_parts_mut(out_matrix, 20).copy_from_slice(&r.matrix);
    }
    if !out_is_hsl.is_null() {
        *out_is_hsl = r.is_hsl;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_levels_build_lut(
    in_black: f32,
    in_white: f32,
    out_black: f32,
    out_white: f32,
    gamma: f32,
    clip_black: f32,
    clip_white: f32,
    out_lut: *mut u8,
) -> bool {
    if out_lut.is_null() {
        return false;
    }
    let mapper = LevelsChannelMapper {
        in_black,
        in_white,
        out_black,
        out_white,
        gamma,
    };
    let clip = LevelsClipInfo {
        clip_black,
        clip_white,
    };
    let mut lut = [0u8; 256];
    let ok = build_levels_lut(&mapper, &clip, &mut lut);
    if ok {
        slice::from_raw_parts_mut(out_lut, 256).copy_from_slice(&lut);
    }
    ok
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_easy_levels_mask(channel: f32) -> u8 {
    easy_levels_channel_mask(channel)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_shift_channels(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out_matrix: *mut f32,
    out_expand: *mut bool,
) {
    let res = compute_shift_channels(r, g, b, a);
    if !out_matrix.is_null() {
        slice::from_raw_parts_mut(out_matrix, 20).copy_from_slice(&res.matrix);
    }
    if !out_expand.is_null() {
        *out_expand = res.expand_to_bbox;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_tint_weight(amount: f32) -> f32 {
    compute_tint_weight(amount)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_tritone_weight(blend_amount: f32) -> f32 {
    compute_tritone_weight(blend_amount)
}

// ============================================================================
// Filters, wipes, styles, geometric effects
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_corner_pin(
    layer_w: f32,
    layer_h: f32,
    ul_x: f32,
    ul_y: f32,
    ur_x: f32,
    ur_y: f32,
    ll_x: f32,
    ll_y: f32,
    lr_x: f32,
    lr_y: f32,
    out_src: *mut f32,
    out_dst: *mut f32,
) {
    let q = compute_corner_pin_quads(layer_w, layer_h, [ul_x, ul_y], [ur_x, ur_y], [ll_x, ll_y], [lr_x, lr_y]);
    if !out_src.is_null() {
        slice::from_raw_parts_mut(out_src, 8).copy_from_slice(&q.src);
    }
    if !out_dst.is_null() {
        slice::from_raw_parts_mut(out_dst, 8).copy_from_slice(&q.dst);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_directional_blur(
    direction: f32,
    blur_length: f32,
    out_rot: *mut f32,
    out_neg_rot: *mut f32,
    out_sigma_x: *mut f32,
) {
    let r = compute_directional_blur(direction, blur_length);
    if !out_rot.is_null() {
        *out_rot = r.rot_deg;
    }
    if !out_neg_rot.is_null() {
        *out_neg_rot = r.neg_rot_deg;
    }
    if !out_sigma_x.is_null() {
        *out_sigma_x = r.sigma_x;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_drop_shadow(
    color_argb: u32,
    opacity: f32,
    direction: f32,
    distance: f32,
    softness: f32,
    shadow_only: f32,
    out: *mut FfiDropShadowParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_drop_shadow(color_argb, opacity, direction, distance, softness, shadow_only);
    *out = FfiDropShadowParams {
        color_argb: r.color_argb,
        offset_x: r.offset_x,
        offset_y: r.offset_y,
        sigma: r.sigma,
        shadow_only: r.shadow_only,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_gaussian_blur(
    blurriness: f32,
    dimensions: f32,
    repeat_edge: f32,
    out_sigma_x: *mut f32,
    out_sigma_y: *mut f32,
    out_repeat: *mut bool,
) {
    let r = compute_gaussian_blur(blurriness, dimensions, repeat_edge);
    if !out_sigma_x.is_null() {
        *out_sigma_x = r.sigma_x;
    }
    if !out_sigma_y.is_null() {
        *out_sigma_y = r.sigma_y;
    }
    if !out_repeat.is_null() {
        *out_repeat = r.repeat_edge;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_glow_style(
    is_inner: bool,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    opacity_pct: f32,
    size: f32,
    inner_source: f32,
    choke_pct: f32,
    out: *mut FfiGlowStyleParams,
) {
    if out.is_null() {
        return;
    }
    let res = compute_glow_style(is_inner, [r, g, b, a], opacity_pct, size, inner_source, choke_pct);
    *out = FfiGlowStyleParams {
        mask_cm: res.mask_cm,
        choke_cm: res.choke_cm,
        color_cm: res.color_cm,
        sigma: res.sigma,
        requires_alpha_choke: res.requires_alpha_choke,
        is_inner: res.is_inner,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_gradient_ramp(
    shape: f32,
    start_x: f32,
    start_y: f32,
    end_x: f32,
    end_y: f32,
    out_is_linear: *mut bool,
    out_end_radius: *mut f32,
) {
    let r = compute_gradient_ramp(shape, [start_x, start_y], [end_x, end_y]);
    if !out_is_linear.is_null() {
        *out_is_linear = r.is_linear;
    }
    if !out_end_radius.is_null() {
        *out_end_radius = r.end_radius;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_linear_wipe(
    completion: f32,
    angle_deg: f32,
    feather: f32,
    layer_w: f32,
    layer_h: f32,
    out: *mut FfiLinearWipeParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_linear_wipe(completion, angle_deg, feather, layer_w, layer_h);
    *out = FfiLinearWipeParams {
        kind: r.kind as u32,
        pts: r.pts,
        pos: r.pos,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_motion_tile(
    layer_w: f32,
    layer_h: f32,
    cx: f32,
    cy: f32,
    tile_w: f32,
    tile_h: f32,
    output_w: f32,
    output_h: f32,
    phase: f32,
    horizontal_phase: bool,
    out: *mut FfiMotionTileParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_motion_tile(
        layer_w,
        layer_h,
        [cx, cy],
        tile_w,
        tile_h,
        output_w,
        output_h,
        phase,
        horizontal_phase,
    );
    *out = FfiMotionTileParams {
        tile_rect: r.tile_rect,
        output_rect: r.output_rect,
        phase_shift: r.phase_shift,
        mask_pts: r.mask_pts,
        has_phase: r.has_phase,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_radial_wipe(
    completion: f32,
    start_angle: f32,
    wipe: f32,
    feather: f32,
    out: *mut FfiRadialWipeParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_radial_wipe(completion, start_angle, wipe, feather);
    *out = FfiRadialWipeParams {
        kind: r.kind as u32,
        start_angle: r.start_angle,
        end_angle: r.end_angle,
        mask_sigma: r.mask_sigma,
        swap_colors: r.swap_colors,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_shadow_style(
    is_inner: bool,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    opacity_pct: f32,
    angle_deg: f32,
    size: f32,
    distance: f32,
    out: *mut FfiShadowStyleParams,
) {
    if out.is_null() {
        return;
    }
    let res = compute_shadow_style(is_inner, [r, g, b, a], opacity_pct, angle_deg, size, distance);
    *out = FfiShadowStyleParams {
        cm: res.cm,
        sigma: res.sigma,
        offset_x: res.offset_x,
        offset_y: res.offset_y,
        has_offset: res.has_offset,
        is_inner: res.is_inner,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_sharpen_kernel(
    amount: f32,
    out_kernel: *mut f32,
) {
    if out_kernel.is_null() {
        return;
    }
    let k = compute_sharpen_kernel(amount);
    slice::from_raw_parts_mut(out_kernel, 9).copy_from_slice(&k);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_transform(
    opacity_pct: f32,
    uniform_scale: f32,
    scale_w: f32,
    scale_h: f32,
    out_opacity: *mut f32,
    out_scale_x: *mut f32,
    out_scale_y: *mut f32,
) {
    let r = compute_transform_effect(opacity_pct, uniform_scale, scale_w, scale_h);
    if !out_opacity.is_null() {
        *out_opacity = r.opacity;
    }
    if !out_scale_x.is_null() {
        *out_scale_x = r.scale_x;
    }
    if !out_scale_y.is_null() {
        *out_scale_y = r.scale_y;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_venetian_blinds(
    completion: f32,
    direction: f32,
    width: f32,
    feather: f32,
    layer_w: f32,
    layer_h: f32,
    out: *mut FfiVenetianBlindsParams,
) {
    if out.is_null() {
        return;
    }
    let r = compute_venetian_blinds(completion, direction, width, feather, layer_w, layer_h);
    *out = FfiVenetianBlindsParams {
        kind: r.kind as u32,
        g01: r.g01,
        g23: r.g23,
        pos: r.pos,
        pts: r.pts,
    };
}

// ============================================================================
// RuntimeEffect / Shader effects
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_bulge(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    height: f32,
    out: *mut FfiBulgeUniforms,
) {
    if out.is_null() {
        return;
    }
    let r = compute_bulge_uniforms([cx, cy], [rx, ry], height);
    *out = FfiBulgeUniforms {
        center: r.center,
        radius: r.radius,
        radius_inv: r.radius_inv,
        h: r.h,
        rcp_r: r.rcp_r,
        rcp_asin_inv_r: r.rcp_asin_inv_r,
        selector: r.selector,
        active: r.active,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_displacement_to_pos(v: f32) -> u32 {
    displacement_to_pos(v)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_displacement_to_selector(v: f32) -> u32 {
    displacement_to_selector(v)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_displacement(
    x_sel: u32,
    y_sel: u32,
    scale_x: f32,
    scale_y: f32,
    pos: u32,
    child_w: f32,
    child_h: f32,
    displ_w: f32,
    displ_h: f32,
    out: *mut FfiDisplacementUniforms,
) {
    if out.is_null() {
        return;
    }
    let r = compute_displacement_uniforms(
        x_sel,
        y_sel,
        [scale_x, scale_y],
        pos,
        [child_w, child_h],
        [displ_w, displ_h],
    );
    *out = FfiDisplacementUniforms {
        selector_matrix: r.selector_matrix,
        selector_offset: r.selector_offset,
        displ_matrix: r.displ_matrix,
        active: r.active,
        displ_tile_repeat: r.displ_tile_repeat,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_fractal_noise_bin(
    octaves: f32,
    out_loops: *mut u32,
) -> usize {
    let (bin, loops) = fractal_noise_bin(octaves);
    if !out_loops.is_null() {
        *out_loops = loops;
    }
    bin
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_fractal_noise(
    inp: *const FfiFractalNoiseInput,
    out: *mut FfiFractalNoiseOutput,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let res = compute_fractal_noise(&FractalNoiseInput {
        offset: i.offset,
        sub_offset: i.sub_offset,
        fractal_type: i.fractal_type,
        noise_type: i.noise_type,
        rotation: i.rotation,
        uniform_scaling: i.uniform_scaling,
        scale: i.scale,
        scale_width: i.scale_width,
        scale_height: i.scale_height,
        complexity: i.complexity,
        sub_influence: i.sub_influence,
        sub_scale: i.sub_scale,
        sub_rotation: i.sub_rotation,
        evolution: i.evolution,
        cycle_evolution: i.cycle_evolution,
        cycle_revolutions: i.cycle_revolutions,
        random_seed: i.random_seed,
    });
    *out = FfiFractalNoiseOutput {
        noise_planes: res.noise_planes,
        noise_weight: res.noise_weight,
        octaves: res.octaves,
        persistence: res.persistence,
        filter: res.filter,
        fractal: res.fractal,
        shader_matrix: res.shader_matrix,
        sub_matrix_uniform: res.sub_matrix_uniform,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_sphere(
    inp: *const FfiSphereInput,
    out: *mut FfiSphereOutput,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let res = compute_sphere(&SphereInput {
        offset: i.offset,
        radius: i.radius,
        rot_x: i.rot_x,
        rot_y: i.rot_y,
        rot_z: i.rot_z,
        rot_order: i.rot_order,
        render: i.render,
        light_color: i.light_color,
        light_intensity: i.light_intensity,
        light_height: i.light_height,
        light_direction: i.light_direction,
        ambient: i.ambient,
        diffuse: i.diffuse,
        specular: i.specular,
        roughness: i.roughness,
    });
    *out = FfiSphereOutput {
        center: res.center,
        radius: res.radius,
        side: res.side,
        rot_matrix: res.rot_matrix,
        light_vec: res.light_vec,
        light_color: res.light_color,
        ambient_light: res.ambient_light,
        diffuse_light: res.diffuse_light,
        specular_light: res.specular_light,
        specular_exp: res.specular_exp,
        bounds_ltrb: res.bounds_ltrb,
        has_fancy_light: res.has_fancy_light,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_sksl_prop_kind(ty: i32) -> i32 {
    classify_sksl_prop(ty) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_skottie_effects_sksl_uniform_copy_valid(
    meta_count: i32,
    data_len: usize,
    meta_offset: usize,
    total_bytes: usize,
) -> bool {
    is_valid_sksl_uniform_copy(meta_count, data_len, meta_offset, total_bytes)
}
