//! C++/Rust FFI bindings for `skia-rs-wasm-canvaskit` (`P6B.8`:
//! CanvasKit core, Bidi, Paragraph, Skottie, Debugger, GM, Viewer, WASM SIMD,
//! and WebGL native interface).

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;

use skia_rs_wasm_canvaskit::{
    bidi,
    color_matrix::{self, Color4f, EncodeFormat, IRect},
    paragraph::{self, ShapedLineAccumulator, TextBoxInput},
    path_cmds::{self, PathCommand},
    runtime_effect::{self, UniformDesc, UniformType},
    skottie::{self, SkottieAssetIndex},
    tools::{
        self, DebuggerPlayerState, GmRunnerState, PixelSearchState, SimdLaneType, SimdOp,
        WasmTestBackend,
    },
    webgl,
};

// ============================================================================
// Owned buffer helpers
// ============================================================================

#[repr(C)]
pub struct WasmCanvasKitBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl WasmCanvasKitBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_free_bytes(buf: WasmCanvasKitBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WasmCanvasKitFloats {
    pub ptr: *mut f32,
    pub len: usize,
    pub cap: usize,
}

impl WasmCanvasKitFloats {
    fn from_vec(mut v: Vec<f32>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_free_floats(buf: WasmCanvasKitFloats) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn bytes_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn str_from_c_len<'a>(ptr: *const c_char, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        let bytes = slice::from_raw_parts(ptr as *const u8, len);
        std::str::from_utf8(bytes).unwrap_or("")
    }
}

#[inline]
unsafe fn str_from_cstr<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        ""
    } else {
        CStr::from_ptr(ptr).to_str().unwrap_or("")
    }
}

// ============================================================================
// 1. CanvasKit Core (`CanvasKitCore_rust.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitRRect {
    pub rect: WasmCanvasKitRect,
    pub radii: [f32; 8],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitWebGlColorSettings {
    pub color_type: i32,
    pub pix_format: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitEncodeOptions {
    pub format: i32,
    pub quality: i32,
    pub webp_lossless: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitPathCmd {
    pub verb: i32,
    pub args: [f32; 6],
}

pub struct WasmCanvasKitPathCmdList {
    inner: Vec<PathCommand>,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitUniformDesc {
    pub uniform_type: i32,
    pub count: i32,
    pub offset_bytes: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitUniformLayout {
    pub columns: i32,
    pub rows: i32,
    pub slot: i32,
    pub is_integer: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitFontMetricsOut {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub has_underline_thickness: bool,
    pub underline_thickness: f32,
    pub has_underline_position: bool,
    pub underline_position: f32,
    pub has_strikeout_thickness: bool,
    pub strikeout_thickness: f32,
    pub has_strikeout_position: bool,
    pub strikeout_position: f32,
    pub has_bounds: bool,
    pub bounds: [f32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_color4f_to_sk_color(
    color: *const WasmCanvasKitColor4f,
) -> u32 {
    let Some(c) = color.as_ref() else {
        return 0;
    };
    Color4f::new(c.r, c.g, c.b, c.a).to_sk_color()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_sk_color_to_color4f(
    color: u32,
    out: *mut WasmCanvasKitColor4f,
) {
    if let Some(dst) = out.as_mut() {
        let c = Color4f::from_sk_color(color);
        *dst = WasmCanvasKitColor4f {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_unpack_rrect(
    twelve_floats: *const f32,
    out: *mut WasmCanvasKitRRect,
) -> bool {
    if twelve_floats.is_null() || out.is_null() {
        return false;
    }
    let mut raw = [0.0f32; 12];
    raw.copy_from_slice(slice::from_raw_parts(twelve_floats, 12));
    let rr = color_matrix::unpack_rrect(&raw);
    *out = WasmCanvasKitRRect {
        rect: WasmCanvasKitRect {
            left: rr.rect.left,
            top: rr.rect.top,
            right: rr.rect.right,
            bottom: rr.rect.bottom,
        },
        radii: [
            rr.radii[0][0],
            rr.radii[0][1],
            rr.radii[1][0],
            rr.radii[1][1],
            rr.radii[2][0],
            rr.radii[2][1],
            rr.radii[3][0],
            rr.radii[3][1],
        ],
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_optional_matrix(
    m_ptr: *const f32,
    out9: *mut f32,
) -> bool {
    if out9.is_null() {
        return false;
    }
    let opt = if m_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(m_ptr, 9))
    };
    let m = color_matrix::Matrix3x3::from_optional_slice(opt);
    slice::from_raw_parts_mut(out9, 9).copy_from_slice(&m.values);
    !m_ptr.is_null()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_webgl_color_settings(
    is_srgb_or_null: bool,
    out: *mut WasmCanvasKitWebGlColorSettings,
) {
    if let Some(dst) = out.as_mut() {
        let s = color_matrix::resolve_webgl_color_settings(is_srgb_or_null);
        *dst = WasmCanvasKitWebGlColorSettings {
            color_type: s.color_type,
            pix_format: s.pix_format,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_supported_for_gradients(color_type: i32) -> bool {
    color_matrix::supported_for_gradients(color_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_convert_gradient_colors(
    color_type: i32,
    raw_ptr: *const c_void,
    count: usize,
    out_colors: *mut WasmCanvasKitColor4f,
) -> bool {
    if count == 0 {
        return color_matrix::supported_for_gradients(color_type);
    }
    if raw_ptr.is_null() || out_colors.is_null() {
        return false;
    }
    let converted = if color_type == color_matrix::SK_COLOR_TYPE_RGBA_8888 {
        let u32_slice = slice::from_raw_parts(raw_ptr as *const u32, count);
        color_matrix::convert_gradient_colors(color_type, u32_slice, &[], count)
    } else if color_type == color_matrix::SK_COLOR_TYPE_RGBA_F32 {
        let Some(n_floats) = count.checked_mul(4) else {
            return false;
        };
        let f32_slice = slice::from_raw_parts(raw_ptr as *const f32, n_floats);
        color_matrix::convert_gradient_colors(color_type, &[], f32_slice, count)
    } else {
        None
    };
    let Some(colors) = converted else {
        return false;
    };
    let dst = slice::from_raw_parts_mut(out_colors, count);
    for (d, c) in dst.iter_mut().zip(colors.iter()) {
        *d = WasmCanvasKitColor4f {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gradient_in_premul(flags: u32) -> bool {
    color_matrix::gradient_in_premul(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_normalize_encode_options(
    format: i32,
    quality: i32,
    out: *mut WasmCanvasKitEncodeOptions,
) {
    if let Some(dst) = out.as_mut() {
        // format: 0 = PNG, 1 = JPEG, 2 = WEBP
        let fmt = match format {
            0 => EncodeFormat::Png,
            1 => EncodeFormat::Jpeg,
            _ => EncodeFormat::Webp,
        };
        let norm = color_matrix::normalize_encode_options(fmt, quality);
        *dst = WasmCanvasKitEncodeOptions {
            format,
            quality: norm.quality,
            webp_lossless: norm.webp_lossless,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_sniff_image_format(
    data: *const u8,
    len: usize,
) -> i32 {
    color_matrix::sniff_image_format(bytes_from_raw(data, len)) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_validate_glyph_intercepts(
    num_glyphs: usize,
    num_pos_floats: usize,
) -> bool {
    color_matrix::validate_glyph_intercept_counts(num_glyphs, num_pos_floats)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_parse_path_cmds(
    cmds: *const f32,
    num_cmds: usize,
) -> *mut WasmCanvasKitPathCmdList {
    let slice_in = if cmds.is_null() || num_cmds == 0 {
        &[]
    } else {
        slice::from_raw_parts(cmds, num_cmds)
    };
    match path_cmds::parse_path_cmds(slice_in) {
        Ok(parsed) => Box::into_raw(Box::new(WasmCanvasKitPathCmdList { inner: parsed })),
        Err(_) => ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_path_cmd_list_destroy(
    list: *mut WasmCanvasKitPathCmdList,
) {
    if !list.is_null() {
        drop(Box::from_raw(list));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_path_cmd_list_len(
    list: *const WasmCanvasKitPathCmdList,
) -> usize {
    list.as_ref().map(|l| l.inner.len()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_path_cmd_list_get(
    list: *const WasmCanvasKitPathCmdList,
    index: usize,
    out: *mut WasmCanvasKitPathCmd,
) -> bool {
    let (Some(l), Some(dst)) = (list.as_ref(), out.as_mut()) else {
        return false;
    };
    let Some(&cmd) = l.inner.get(index) else {
        return false;
    };
    *dst = match cmd {
        PathCommand::Move { x, y } => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_MOVE,
            args: [x, y, 0.0, 0.0, 0.0, 0.0],
        },
        PathCommand::Line { x, y } => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_LINE,
            args: [x, y, 0.0, 0.0, 0.0, 0.0],
        },
        PathCommand::Quad { x1, y1, x2, y2 } => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_QUAD,
            args: [x1, y1, x2, y2, 0.0, 0.0],
        },
        PathCommand::Conic { x1, y1, x2, y2, w } => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_CONIC,
            args: [x1, y1, x2, y2, w, 0.0],
        },
        PathCommand::Cubic {
            x1,
            y1,
            x2,
            y2,
            x3,
            y3,
        } => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_CUBIC,
            args: [x1, y1, x2, y2, x3, y3],
        },
        PathCommand::Close => WasmCanvasKitPathCmd {
            verb: path_cmds::VERB_CLOSE,
            args: [0.0; 6],
        },
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_verbs_points_weights_to_cmds(
    verbs: *const u8,
    num_verbs: usize,
    pts_xy: *const f32,
    num_pts: usize,
    weights: *const f32,
    num_wts: usize,
    out_floats: *mut WasmCanvasKitFloats,
) -> bool {
    if out_floats.is_null() {
        return false;
    }
    *out_floats = WasmCanvasKitFloats::empty();
    let v_slice = if verbs.is_null() || num_verbs == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, num_verbs)
    };
    let p_slice = if pts_xy.is_null() || num_pts == 0 {
        &[]
    } else {
        let Some(n) = num_pts.checked_mul(2) else {
            return false;
        };
        slice::from_raw_parts(pts_xy, n)
    };
    let w_slice = if weights.is_null() || num_wts == 0 {
        &[]
    } else {
        slice::from_raw_parts(weights, num_wts)
    };
    match path_cmds::verbs_points_weights_to_cmds(v_slice, p_slice, w_slice) {
        Some(floats) => {
            *out_floats = WasmCanvasKitFloats::from_vec(floats);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_from_uniform(
    desc: *const WasmCanvasKitUniformDesc,
    out: *mut WasmCanvasKitUniformLayout,
) -> bool {
    let (Some(d), Some(dst)) = (desc.as_ref(), out.as_mut()) else {
        return false;
    };
    let Some(ty) = UniformType::from_raw(d.uniform_type) else {
        return false;
    };
    let layout = runtime_effect::from_uniform(UniformDesc {
        uniform_type: ty,
        count: d.count,
        offset_bytes: d.offset_bytes,
    });
    *dst = WasmCanvasKitUniformLayout {
        columns: layout.columns,
        rows: layout.rows,
        slot: layout.slot,
        is_integer: layout.is_integer,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_cast_uniforms(
    data: *mut f32,
    data_len_bytes: usize,
    expected_bytes: usize,
    uniforms: *const WasmCanvasKitUniformDesc,
    uniform_count: usize,
) -> bool {
    if data.is_null() || data_len_bytes != expected_bytes || data_len_bytes % 4 != 0 {
        return false;
    }
    let float_slice = slice::from_raw_parts_mut(data, data_len_bytes / 4);
    let raw_uniforms = if uniforms.is_null() || uniform_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(uniforms, uniform_count)
    };
    let mut descs = Vec::with_capacity(raw_uniforms.len());
    for u in raw_uniforms {
        if let Some(ty) = UniformType::from_raw(u.uniform_type) {
            descs.push(UniformDesc {
                uniform_type: ty,
                count: u.count,
                offset_bytes: u.offset_bytes,
            });
        }
    }
    runtime_effect::cast_uniforms_in_place(float_slice, expected_bytes, &descs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_extract_font_metrics(
    flags: u32,
    ascent: f32,
    descent: f32,
    leading: f32,
    underline_thickness: f32,
    underline_position: f32,
    strikeout_thickness: f32,
    strikeout_position: f32,
    x_min: f32,
    top: f32,
    x_max: f32,
    bottom: f32,
    out: *mut WasmCanvasKitFontMetricsOut,
) {
    if let Some(dst) = out.as_mut() {
        let fm = runtime_effect::extract_js_font_metrics(
            flags,
            ascent,
            descent,
            leading,
            underline_thickness,
            underline_position,
            strikeout_thickness,
            strikeout_position,
            x_min,
            top,
            x_max,
            bottom,
        );
        *dst = WasmCanvasKitFontMetricsOut {
            ascent: fm.ascent,
            descent: fm.descent,
            leading: fm.leading,
            has_underline_thickness: fm.underline_thickness.is_some(),
            underline_thickness: fm.underline_thickness.unwrap_or(0.0),
            has_underline_position: fm.underline_position.is_some(),
            underline_position: fm.underline_position.unwrap_or(0.0),
            has_strikeout_thickness: fm.strikeout_thickness.is_some(),
            strikeout_thickness: fm.strikeout_thickness.unwrap_or(0.0),
            has_strikeout_position: fm.strikeout_position.is_some(),
            strikeout_position: fm.strikeout_position.unwrap_or(0.0),
            has_bounds: fm.bounds.is_some(),
            bounds: fm.bounds.unwrap_or([0.0; 4]),
        };
    }
}

// ============================================================================
// 2. CanvasKit Bidi (`CanvasKitBidi_rust.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_dir_is_ltr(dir: i32) -> bool {
    bidi::direction_from_canvaskit_dir(dir) == bidi::BidiDirection::Ltr
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_regions_buf_len(text_len: usize) -> usize {
    bidi::bidi_regions_buffer_len(text_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_pack_region(
    out_regions: *mut i32,
    region_index: usize,
    start: i32,
    end: i32,
    level: u8,
) {
    if out_regions.is_null() {
        return;
    }
    let base = region_index * 3;
    *out_regions.add(base) = start;
    *out_regions.add(base + 1) = end;
    *out_regions.add(base + 2) = level as i32;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_validate_levels(
    run_levels: *const u8,
    count: i32,
) -> bool {
    if run_levels.is_null() || count <= 0 {
        return false;
    }
    bidi::validate_reorder_levels(slice::from_raw_parts(run_levels, count as usize))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_finalize_reorder(
    logical_from_visual: *mut i32,
    count: i32,
) -> bool {
    if logical_from_visual.is_null() || count <= 0 {
        return false;
    }
    bidi::finalize_native_reorder(slice::from_raw_parts_mut(
        logical_from_visual,
        count as usize,
    ))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_reorder_visual(
    run_levels: *const u8,
    count: i32,
    logical_from_visual: *mut i32,
) -> bool {
    if run_levels.is_null() || logical_from_visual.is_null() || count <= 0 {
        return false;
    }
    let n = count as usize;
    bidi::reorder_visual(
        slice::from_raw_parts(run_levels, n),
        slice::from_raw_parts_mut(logical_from_visual, n),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_bidi_pack_code_unit_flags(
    src_flags: *const u32,
    count: usize,
    dst_flags: *mut u16,
) -> bool {
    if count == 0 {
        return true;
    }
    if src_flags.is_null() || dst_flags.is_null() {
        return false;
    }
    bidi::pack_code_unit_flags(
        slice::from_raw_parts(src_flags, count),
        slice::from_raw_parts_mut(dst_flags, count),
    )
}

// ============================================================================
// 3. CanvasKit Paragraph (`CanvasKitParagraph_rust.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitStrutStyleResolved {
    pub has_font_size: bool,
    pub font_size: f32,
    pub has_height: bool,
    pub height: f32,
    pub height_override: bool,
    pub half_leading: bool,
    pub has_leading: bool,
    pub leading: f32,
    pub strut_enabled: bool,
    pub force_strut_height: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitTextStyleFlags {
    pub has_font_size: bool,
    pub has_letter_spacing: bool,
    pub has_word_spacing: bool,
    pub has_height: bool,
    pub has_decoration_thickness: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitParagraphStyleFlags {
    pub has_ellipsis: bool,
    pub has_height: bool,
    pub has_max_lines: bool,
    pub has_soft_hyphen_string: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitTextBoxIn {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub is_rtl: bool,
}

pub struct WasmCanvasKitShapedLineAcc {
    inner: ShapedLineAccumulator,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitShapedLineSummary {
    pub first_offset: u32,
    pub last_offset: u32,
    pub top: f32,
    pub bottom: f32,
    pub baseline: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitClientLineBreak {
    pub position: usize,
    pub is_hard: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_pack_four_byte_tag(
    axis: *const c_char,
    axis_len: usize,
    out_tag: *mut u32,
) -> bool {
    if axis.is_null() || out_tag.is_null() {
        return false;
    }
    let bytes = slice::from_raw_parts(axis as *const u8, axis_len);
    match paragraph::pack_four_byte_tag(bytes) {
        Some(tag) => {
            *out_tag = tag;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_resolve_strut_style(
    font_size: f32,
    height_multiplier: f32,
    half_leading: bool,
    leading: f32,
    strut_enabled: bool,
    force_strut_height: bool,
    out: *mut WasmCanvasKitStrutStyleResolved,
) {
    if let Some(dst) = out.as_mut() {
        let r = paragraph::resolve_strut_style(
            font_size,
            height_multiplier,
            half_leading,
            leading,
            strut_enabled,
            force_strut_height,
        );
        *dst = WasmCanvasKitStrutStyleResolved {
            has_font_size: r.has_font_size,
            font_size: r.font_size,
            has_height: r.has_height,
            height: r.height,
            height_override: r.height_override,
            half_leading: r.half_leading,
            has_leading: r.has_leading,
            leading: r.leading,
            strut_enabled: r.strut_enabled,
            force_strut_height: r.force_strut_height,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_resolve_text_style_flags(
    font_size: f32,
    letter_spacing: f32,
    word_spacing: f32,
    height_multiplier: f32,
    decoration_thickness: f32,
    out: *mut WasmCanvasKitTextStyleFlags,
) {
    if let Some(dst) = out.as_mut() {
        let r = paragraph::resolve_text_style_flags(
            font_size,
            letter_spacing,
            word_spacing,
            height_multiplier,
            decoration_thickness,
        );
        *dst = WasmCanvasKitTextStyleFlags {
            has_font_size: r.has_font_size,
            has_letter_spacing: r.has_letter_spacing,
            has_word_spacing: r.has_word_spacing,
            has_height: r.has_height,
            has_decoration_thickness: r.has_decoration_thickness,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_resolve_paragraph_style_flags(
    ellipsis_len: usize,
    height_multiplier: f32,
    max_lines: usize,
    has_soft_hyphen_ptr: bool,
    out: *mut WasmCanvasKitParagraphStyleFlags,
) {
    if let Some(dst) = out.as_mut() {
        let r = paragraph::resolve_paragraph_style_flags(
            ellipsis_len,
            height_multiplier,
            max_lines,
            has_soft_hyphen_ptr,
        );
        *dst = WasmCanvasKitParagraphStyleFlags {
            has_ellipsis: r.has_ellipsis,
            has_height: r.has_height,
            has_max_lines: r.has_max_lines,
            has_soft_hyphen_string: r.has_soft_hyphen_string,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_pack_text_boxes(
    boxes: *const WasmCanvasKitTextBoxIn,
    count: usize,
    out_floats: *mut f32,
    out_cap: usize,
) -> usize {
    if boxes.is_null() || out_floats.is_null() || count == 0 || out_cap == 0 {
        return 0;
    }
    let raw = slice::from_raw_parts(boxes, count);
    let converted: Vec<TextBoxInput> = raw
        .iter()
        .map(|b| TextBoxInput {
            left: b.left,
            top: b.top,
            right: b.right,
            bottom: b.bottom,
            is_rtl: b.is_rtl,
        })
        .collect();
    paragraph::pack_text_boxes(&converted, slice::from_raw_parts_mut(out_floats, out_cap))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_text_dir_to_js(is_rtl: bool) -> i32 {
    paragraph::text_direction_to_js_int(is_rtl)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_shaped_line_acc_create(
) -> *mut WasmCanvasKitShapedLineAcc {
    Box::into_raw(Box::new(WasmCanvasKitShapedLineAcc {
        inner: ShapedLineAccumulator::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_shaped_line_acc_destroy(
    acc: *mut WasmCanvasKitShapedLineAcc,
) {
    if !acc.is_null() {
        drop(Box::from_raw(acc));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_shaped_line_acc_begin_if_changed(
    acc: *mut WasmCanvasKitShapedLineAcc,
    line_num: i32,
) -> bool {
    acc.as_mut()
        .map(|a| a.inner.begin_line_if_changed(line_num))
        .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_shaped_line_acc_record_run(
    acc: *mut WasmCanvasKitShapedLineAcc,
    ascent: f32,
    descent: f32,
    origin_y: f32,
    first_utf8: u32,
    last_utf8: u32,
) {
    if let Some(a) = acc.as_mut() {
        a.inner
            .record_run(ascent, descent, origin_y, first_utf8, last_utf8);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_shaped_line_acc_finish(
    acc: *const WasmCanvasKitShapedLineAcc,
    out: *mut WasmCanvasKitShapedLineSummary,
) -> bool {
    let (Some(a), Some(dst)) = (acc.as_ref(), out.as_mut()) else {
        return false;
    };
    let s = a.inner.finish_line();
    *dst = WasmCanvasKitShapedLineSummary {
        first_offset: s.first_offset,
        last_offset: s.last_offset,
        top: s.top,
        bottom: s.bottom,
        baseline: s.baseline,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_translate_run_positions(
    pos_xy: *const f32,
    glyph_count: usize,
    origin_x: f32,
    origin_y: f32,
    advance_x: f32,
    out_xy: *mut f32,
    out_floats_cap: usize,
) -> bool {
    if out_xy.is_null() || out_floats_cap == 0 {
        return false;
    }
    let in_slice = if pos_xy.is_null() || glyph_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pos_xy, glyph_count.saturating_mul(2))
    };
    paragraph::translate_run_positions(
        in_slice,
        glyph_count,
        origin_x,
        origin_y,
        advance_x,
        slice::from_raw_parts_mut(out_xy, out_floats_cap),
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_unpack_client_line_breaks(
    raw_pairs: *const usize,
    raw_len: usize,
    out_entries: *mut WasmCanvasKitClientLineBreak,
    out_cap: usize,
) -> usize {
    if raw_pairs.is_null() || out_entries.is_null() || raw_len < 2 || out_cap == 0 {
        return 0;
    }
    let pairs = slice::from_raw_parts(raw_pairs, raw_len);
    let unpacked = paragraph::unpack_client_line_breaks(pairs);
    let n = unpacked.len().min(out_cap);
    let dst = slice::from_raw_parts_mut(out_entries, n);
    for (d, e) in dst.iter_mut().zip(unpacked.iter().take(n)) {
        *d = WasmCanvasKitClientLineBreak {
            position: e.position,
            is_hard: e.break_type == paragraph::ClientLineBreakType::Hard,
        };
    }
    n
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_validate_shape_text_runs(
    text_len: usize,
    run_lens: *const usize,
    run_count: usize,
) -> i32 {
    let lens = if run_lens.is_null() || run_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(run_lens, run_count)
    };
    paragraph::validate_shape_text_runs(text_len, lens) as i32
}

// ============================================================================
// 4. CanvasKit Skottie (`CanvasKitSkottie_rust.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitSkottieTransform {
    pub anchor: [f32; 2],
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub skew: f32,
    pub skew_axis: f32,
}

pub struct WasmCanvasKitSkottieAssetIndex {
    inner: SkottieAssetIndex,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_para_align_to_halign(
    para_align: i32,
) -> i32 {
    skottie::para_align_to_skottie_halign(para_align)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_halign_to_para_align(halign: i32) -> i32 {
    skottie::skottie_halign_to_para_align(halign)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_linebreak_to_policy(lb: i32) -> i32 {
    skottie::line_break_to_shaper_policy(lb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_policy_to_linebreak(policy: i32) -> i32 {
    skottie::shaper_policy_to_line_break(policy)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_para_dir_to_shaper(dir: i32) -> i32 {
    skottie::para_dir_to_shaper_dir(dir)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_shaper_dir_to_para(dir: i32) -> i32 {
    skottie::shaper_dir_to_para_dir(dir)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_pack_color_slot(
    has_color: bool,
    color: u32,
    out4: *mut f32,
) {
    if !out4.is_null() {
        let packed = skottie::pack_color_slot(if has_color { Some(color) } else { None });
        slice::from_raw_parts_mut(out4, 4).copy_from_slice(&packed);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_pack_vec2_slot(
    has_vec2: bool,
    x: f32,
    y: f32,
    out3: *mut f32,
) {
    if !out3.is_null() {
        let packed = skottie::pack_vec2_slot(if has_vec2 { Some([x, y]) } else { None });
        slice::from_raw_parts_mut(out3, 3).copy_from_slice(&packed);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_unpack_transform(
    nine_floats: *const f32,
    out: *mut WasmCanvasKitSkottieTransform,
) -> bool {
    if nine_floats.is_null() || out.is_null() {
        return false;
    }
    let mut raw = [0.0f32; 9];
    raw.copy_from_slice(slice::from_raw_parts(nine_floats, 9));
    let t = skottie::SkottieTransform::from_array(raw);
    *out = WasmCanvasKitSkottieTransform {
        anchor: t.anchor,
        position: t.position,
        scale: t.scale,
        rotation: t.rotation,
        skew: t.skew,
        skew_axis: t.skew_axis,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_map_editor_key(
    key: *const c_char,
    key_len: usize,
) -> i32 {
    skottie::map_editor_key_to_unichar(str_from_c_len(key, key_len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_logger_method(
    is_error: bool,
) -> *const c_char {
    const ERR_FN: &[u8] = b"onError\0";
    const WRN_FN: &[u8] = b"onWarning\0";
    if skottie::logger_method_name(is_error) == "onError" {
        ERR_FN.as_ptr() as *const c_char
    } else {
        WRN_FN.as_ptr() as *const c_char
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_asset_index_create(
) -> *mut WasmCanvasKitSkottieAssetIndex {
    Box::into_raw(Box::new(WasmCanvasKitSkottieAssetIndex {
        inner: SkottieAssetIndex::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_asset_index_destroy(
    idx: *mut WasmCanvasKitSkottieAssetIndex,
) {
    if !idx.is_null() {
        drop(Box::from_raw(idx));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_asset_index_push(
    idx: *mut WasmCanvasKitSkottieAssetIndex,
    name: *const c_char,
    name_len: usize,
) -> usize {
    let Some(table) = idx.as_mut() else {
        return 0;
    };
    table
        .inner
        .push(str_from_c_len(name, name_len).to_string())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_skottie_asset_index_find(
    idx: *const WasmCanvasKitSkottieAssetIndex,
    name: *const c_char,
) -> i32 {
    let Some(table) = idx.as_ref() else {
        return -1;
    };
    match table.inner.find(str_from_cstr(name)) {
        Some(i) => i as i32,
        None => -1,
    }
}

// ============================================================================
// 5. Tools: Debugger, GM, Viewer, SIMD (`CanvasKitTools_rust.cpp`)
// ============================================================================

pub struct WasmCanvasKitDebuggerState {
    inner: DebuggerPlayerState,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct WasmCanvasKitPixelSearch {
    pub lower_bound: i32,
    pub upper_bound: i32,
    pub target_color: u32,
}

pub struct WasmCanvasKitGmState {
    inner: GmRunnerState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_is_multi_frame_skp(
    data: *const u8,
    len: usize,
) -> bool {
    tools::is_multi_frame_skp(bytes_from_raw(data, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_state_create(
) -> *mut WasmCanvasKitDebuggerState {
    Box::into_raw(Box::new(WasmCanvasKitDebuggerState {
        inner: DebuggerPlayerState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_state_destroy(
    st: *mut WasmCanvasKitDebuggerState,
) {
    if !st.is_null() {
        drop(Box::from_raw(st));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_push_frame(
    st: *mut WasmCanvasKitDebuggerState,
    bounds: *const WasmCanvasKitIRect,
    cmd_count: i32,
) {
    if let (Some(s), Some(b)) = (st.as_mut(), bounds.as_ref()) {
        s.inner.push_frame(
            IRect {
                left: b.left,
                top: b.top,
                right: b.right,
                bottom: b.bottom,
            },
            cmd_count,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_change_frame(
    st: *mut WasmCanvasKitDebuggerState,
    index: i32,
) {
    if let Some(s) = st.as_mut() {
        s.inner.change_frame(index);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_current_frame(
    st: *const WasmCanvasKitDebuggerState,
) -> i32 {
    st.as_ref().map(|s| s.inner.current_frame()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_set_inspected_layer(
    st: *mut WasmCanvasKitDebuggerState,
    node_id: i32,
) {
    if let Some(s) = st.as_mut() {
        s.inner.set_inspected_layer(node_id);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_inspected_layer(
    st: *const WasmCanvasKitDebuggerState,
) -> i32 {
    st.as_ref().map(|s| s.inner.inspected_layer()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_bounds_for_frame(
    st: *const WasmCanvasKitDebuggerState,
    frame: i32,
    out: *mut WasmCanvasKitIRect,
) -> bool {
    let (Some(s), Some(dst)) = (st.as_ref(), out.as_mut()) else {
        return false;
    };
    let Some(b) = s.inner.bounds_for_frame(frame) else {
        return false;
    };
    *dst = WasmCanvasKitIRect {
        left: b.left,
        top: b.top,
        right: b.right,
        bottom: b.bottom,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_debugger_constrain_command(
    st: *const WasmCanvasKitDebuggerState,
    index: i32,
    cmdlen: i32,
) -> i32 {
    st.as_ref()
        .map(|s| s.inner.constrain_frame_command(index, cmdlen))
        .unwrap_or(index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_pixel_search_init(
    command_index: i32,
    final_color: u32,
    out: *mut WasmCanvasKitPixelSearch,
) {
    if let Some(dst) = out.as_mut() {
        let p = PixelSearchState::new(command_index, final_color);
        *dst = WasmCanvasKitPixelSearch {
            lower_bound: p.lower_bound,
            upper_bound: p.upper_bound,
            target_color: p.target_color,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_pixel_search_next_probe(
    st: *const WasmCanvasKitPixelSearch,
    out_mid: *mut i32,
) -> bool {
    let (Some(s), Some(mid_dst)) = (st.as_ref(), out_mid.as_mut()) else {
        return false;
    };
    let ps = PixelSearchState {
        lower_bound: s.lower_bound,
        upper_bound: s.upper_bound,
        target_color: s.target_color,
    };
    match ps.next_probe() {
        Some(m) => {
            *mid_dst = m;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_pixel_search_step(
    st: *mut WasmCanvasKitPixelSearch,
    probed_cmd: i32,
    observed_color: u32,
) {
    if let Some(s) = st.as_mut() {
        let mut ps = PixelSearchState {
            lower_bound: s.lower_bound,
            upper_bound: s.upper_bound,
            target_color: s.target_color,
        };
        ps.step(probed_cmd, observed_color);
        s.lower_bound = ps.lower_bound;
        s.upper_bound = ps.upper_bound;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_encode_png_data_uri(
    png_data: *const u8,
    png_len: usize,
    out_bytes: *mut WasmCanvasKitBytes,
) -> bool {
    if out_bytes.is_null() {
        return false;
    }
    *out_bytes = WasmCanvasKitBytes::empty();
    let uri = tools::encode_png_data_uri(bytes_from_raw(png_data, png_len));
    *out_bytes = WasmCanvasKitBytes::from_vec(uri.into_bytes());
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_format_md5_hex(
    digest16: *const u8,
    out_hex33: *mut c_char,
) -> bool {
    if digest16.is_null() || out_hex33.is_null() {
        return false;
    }
    let mut d = [0u8; 16];
    d.copy_from_slice(slice::from_raw_parts(digest16, 16));
    let hex = tools::format_md5_hex(&d);
    let dst = slice::from_raw_parts_mut(out_hex33 as *mut u8, 33);
    dst[..32].copy_from_slice(hex.as_bytes());
    dst[32] = 0;
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_state_create() -> *mut WasmCanvasKitGmState {
    Box::into_raw(Box::new(WasmCanvasKitGmState {
        inner: GmRunnerState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_state_destroy(st: *mut WasmCanvasKitGmState) {
    if !st.is_null() {
        drop(Box::from_raw(st));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_load_known_digest(
    st: *mut WasmCanvasKitGmState,
    md5: *const c_char,
    len: usize,
) {
    if let Some(s) = st.as_mut() {
        s.inner
            .load_known_digest(str_from_c_len(md5, len).to_string());
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_record_digest_is_novel(
    st: *mut WasmCanvasKitGmState,
    md5: *const c_char,
    len: usize,
) -> bool {
    let Some(s) = st.as_mut() else {
        return true;
    };
    s.inner.record_digest_is_novel(str_from_c_len(md5, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_context_is_gl(backend_id: i32) -> bool {
    let backend = match backend_id {
        0 => WasmTestBackend::OpenGl,
        1 => WasmTestBackend::Mock,
        2 => WasmTestBackend::Vulkan,
        3 => WasmTestBackend::Metal,
        4 => WasmTestBackend::Direct3D,
        5 => WasmTestBackend::Dawn,
        _ => WasmTestBackend::Other,
    };
    tools::wasm_context_is_supported_gl(backend)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_gm_context_is_mock(backend_id: i32) -> bool {
    let backend = match backend_id {
        0 => WasmTestBackend::OpenGl,
        1 => WasmTestBackend::Mock,
        2 => WasmTestBackend::Vulkan,
        3 => WasmTestBackend::Metal,
        4 => WasmTestBackend::Direct3D,
        5 => WasmTestBackend::Dawn,
        _ => WasmTestBackend::Other,
    };
    tools::wasm_context_is_supported_mock(backend)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_resolve_viewer_slide(
    name: *const c_char,
    len: usize,
) -> i32 {
    tools::resolve_viewer_slide(str_from_c_len(name, len)) as i32
}

fn simd_op_from_raw(raw: i32) -> Option<SimdOp> {
    use SimdOp::*;
    Some(match raw {
        0 => Join,
        1 => Add,
        2 => Sub,
        3 => Mul,
        4 => Div,
        5 => BitXor,
        6 => BitAnd,
        7 => BitOr,
        8 => LogicalNot,
        9 => Neg,
        10 => BitNot,
        11 => Shl,
        12 => Shr,
        13 => Eq,
        14 => Ne,
        15 => Le,
        16 => Ge,
        17 => Lt,
        18 => Gt,
        19 => Any,
        20 => All,
        21 => Max,
        22 => Min,
        23 => Pow,
        24 => Atan,
        25 => Ceil,
        26 => Floor,
        27 => Trunc,
        28 => Round,
        29 => Sqrt,
        30 => Abs,
        31 => Sin,
        32 => Cos,
        33 => Tan,
        34 => Lrint,
        35 => Rcp,
        36 => Rsqrt,
        37 => IfThenElse,
        38 => Shuffle,
        39 => Fma,
        40 => Fract,
        _ => return None,
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_query_simd_capability(
    lane_type: i32,
    op: i32,
) -> i32 {
    let lane = if lane_type == 0 {
        SimdLaneType::Float32x4
    } else {
        SimdLaneType::Int32x4
    };
    let Some(simd_op) = simd_op_from_raw(op) else {
        return tools::SimdCapabilityStatus::NotApplicable as i32;
    };
    tools::query_simd_capability(lane, simd_op) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_eval_simd_f32x4(
    op: i32,
    a4: *const f32,
    b4: *const f32,
    out4: *mut f32,
) -> bool {
    if a4.is_null() || b4.is_null() || out4.is_null() {
        return false;
    }
    let Some(simd_op) = simd_op_from_raw(op) else {
        return false;
    };
    let mut a = [0.0f32; 4];
    let mut b = [0.0f32; 4];
    a.copy_from_slice(slice::from_raw_parts(a4, 4));
    b.copy_from_slice(slice::from_raw_parts(b4, 4));
    let Some(res) = tools::eval_f32x4_op(simd_op, a, b) else {
        return false;
    };
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&res);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_eval_simd_i32x4(
    op: i32,
    a4: *const i32,
    b4: *const i32,
    out4: *mut i32,
) -> bool {
    if a4.is_null() || b4.is_null() || out4.is_null() {
        return false;
    }
    let Some(simd_op) = simd_op_from_raw(op) else {
        return false;
    };
    let mut a = [0i32; 4];
    let mut b = [0i32; 4];
    a.copy_from_slice(slice::from_raw_parts(a4, 4));
    b.copy_from_slice(slice::from_raw_parts(b4, 4));
    let Some(res) = tools::eval_i32x4_op(simd_op, a, b) else {
        return false;
    };
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&res);
    true
}

// ============================================================================
// 6. WebGL Native Interface (`WebGlInterface_rust.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_webgl_resolve_proc(name: *const c_char) -> i32 {
    webgl::resolve_webgl_native_proc(str_from_cstr(name)) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_webgl_parse_version(
    version: *const c_char,
) -> i32 {
    webgl::parse_webgl_version(str_from_cstr(version)) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_wasm_canvaskit_webgl_is_core_proc(name: *const c_char) -> bool {
    webgl::is_known_webgl_core_proc(str_from_cstr(name))
}
