//! C++/Rust FFI bindings for `skia-rs-pdf-device` (`P5.9`: the remaining 8 active
//! rendering/document/shader/bitmap files in `src/pdf/`).

use std::ffi::{c_char, c_void};
use std::ptr;
use std::slice;

use skia_rs_pdf_core::metadata::DateTime;
use skia_rs_pdf_device::{
    bitmap::{self, StreamFormat},
    device::{self, CompositePlan, GlyphPositioner},
    document::{self, PageGeometry, PageTreeNodeDesc},
    form_xobject,
    gradient::{self, GradientInfo, GradientType},
    graphic_state::{self, GraphicStateSpec, SMaskMode},
    shader::{self, FallbackShaderParams, ImageShaderLayout},
    stack_state::{
        self, ClipRectElement, GraphicStackState, Rect, StackEntry, MAX_STACK_DEPTH,
    },
};

// ============================================================================
// Owned byte buffer helper
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfDevBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl SkiaRsPdfDevBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn from_string(s: String) -> Self {
        Self::from_vec(s.into_bytes())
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
pub unsafe extern "C" fn skia_rs_pdf_dev_bytes_free(bytes: SkiaRsPdfDevBytes) {
    if !bytes.ptr.is_null() && bytes.cap > 0 {
        drop(Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap));
    }
}

#[inline]
unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

// ============================================================================
// 1. SkPDFGraphicState
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfDevGraphicStateSpec {
    pub is_fill: bool,
    pub alpha: f32,
    pub line_cap: i32,
    pub line_join: i32,
    pub line_width: f32,
    pub miter_limit: f32,
    pub stroke_adjust: bool,
    pub blend_mode: u8,
    pub blend_mode_name_ptr: *const c_char,
}

fn c_blend_mode_name(name: &'static str) -> *const c_char {
    match name {
        "Normal" => c"Normal".as_ptr(),
        "Screen" => c"Screen".as_ptr(),
        "Overlay" => c"Overlay".as_ptr(),
        "Darken" => c"Darken".as_ptr(),
        "Lighten" => c"Lighten".as_ptr(),
        "ColorDodge" => c"ColorDodge".as_ptr(),
        "ColorBurn" => c"ColorBurn".as_ptr(),
        "HardLight" => c"HardLight".as_ptr(),
        "SoftLight" => c"SoftLight".as_ptr(),
        "Difference" => c"Difference".as_ptr(),
        "Exclusion" => c"Exclusion".as_ptr(),
        "Multiply" => c"Multiply".as_ptr(),
        "Hue" => c"Hue".as_ptr(),
        "Saturation" => c"Saturation".as_ptr(),
        "Color" => c"Color".as_ptr(),
        "Luminosity" => c"Luminosity".as_ptr(),
        _ => c"Normal".as_ptr(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_graphic_state_spec(
    style: i32,
    alpha: f32,
    stroke_width: f32,
    stroke_miter: f32,
    stroke_cap: u8,
    stroke_join: u8,
    blend_mode: i32,
) -> SkiaRsPdfDevGraphicStateSpec {
    match graphic_state::build_graphic_state_spec(
        style,
        alpha,
        stroke_width,
        stroke_miter,
        stroke_cap,
        stroke_join,
        blend_mode,
    ) {
        GraphicStateSpec::Fill {
            alpha,
            blend_mode,
            blend_mode_name,
        } => SkiaRsPdfDevGraphicStateSpec {
            is_fill: true,
            alpha,
            line_cap: 0,
            line_join: 0,
            line_width: 0.0,
            miter_limit: 0.0,
            stroke_adjust: false,
            blend_mode,
            blend_mode_name_ptr: c_blend_mode_name(blend_mode_name),
        },
        GraphicStateSpec::Stroke {
            alpha,
            line_cap,
            line_join,
            line_width,
            miter_limit,
            stroke_adjust,
            blend_mode,
            blend_mode_name,
        } => SkiaRsPdfDevGraphicStateSpec {
            is_fill: false,
            alpha,
            line_cap,
            line_join,
            line_width,
            miter_limit,
            stroke_adjust,
            blend_mode,
            blend_mode_name_ptr: c_blend_mode_name(blend_mode_name),
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_smask_mode_name(mode: i32) -> *const c_char {
    match SMaskMode::from_i32(mode) {
        Some(SMaskMode::Alpha) => c"Alpha".as_ptr(),
        Some(SMaskMode::Luminosity) => c"Luminosity".as_ptr(),
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_ps_invert_function(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = graphic_state::PS_INVERT_FUNCTION.len();
    }
    graphic_state::PS_INVERT_FUNCTION.as_ptr()
}

// ============================================================================
// 2. SkPDFGraphicStackState
// ============================================================================

#[repr(C)]
pub struct SkiaRsPdfDevStackState {
    pub entries: [StackEntry; MAX_STACK_DEPTH + 1],
    pub stack_depth: i32,
}

impl SkiaRsPdfDevStackState {
    fn to_rust(&self) -> GraphicStackState {
        GraphicStackState {
            entries: self.entries,
            stack_depth: (self.stack_depth.max(0) as usize).min(MAX_STACK_DEPTH),
        }
    }

    fn from_rust(&mut self, state: &GraphicStackState) {
        self.entries = state.entries;
        self.stack_depth = state.stack_depth as i32;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_push(
    state: *mut SkiaRsPdfDevStackState,
) -> SkiaRsPdfDevBytes {
    if state.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(4);
    gs.push(&mut out);
    (*state).from_rust(&gs);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_pop(
    state: *mut SkiaRsPdfDevStackState,
) -> SkiaRsPdfDevBytes {
    if state.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(4);
    gs.pop(&mut out);
    (*state).from_rust(&gs);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_drain(
    state: *mut SkiaRsPdfDevStackState,
) -> SkiaRsPdfDevBytes {
    if state.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(8);
    gs.drain_stack(&mut out);
    (*state).from_rust(&gs);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_update_clip_begin(
    state: *mut SkiaRsPdfDevStackState,
    clip_stack_gen_id: u32,
    out_needs_emit: *mut bool,
) -> SkiaRsPdfDevBytes {
    if state.is_null() {
        if !out_needs_emit.is_null() {
            *out_needs_emit = false;
        }
        return SkiaRsPdfDevBytes::empty();
    }
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(16);
    let needs_emit = gs.update_clip_begin(clip_stack_gen_id, &mut out);
    (*state).from_rust(&gs);
    if !out_needs_emit.is_null() {
        *out_needs_emit = needs_emit;
    }
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_update_matrix(
    state: *mut SkiaRsPdfDevStackState,
    matrix9: *const f32,
) -> SkiaRsPdfDevBytes {
    if state.is_null() || matrix9.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(matrix9, 9));
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(64);
    gs.update_matrix(&m, &mut out);
    (*state).from_rust(&gs);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_stack_update_drawing_state(
    state: *mut SkiaRsPdfDevStackState,
    entry: *const StackEntry,
) -> SkiaRsPdfDevBytes {
    if state.is_null() || entry.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut gs = (*state).to_rust();
    let mut out = Vec::with_capacity(64);
    gs.update_drawing_state(&*entry, &mut out);
    (*state).from_rust(&gs);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_is_simple_rect_clip(
    elems: *const ClipRectElement,
    count: usize,
    bounds: Rect,
    out_rect: *mut Rect,
) -> bool {
    let slice = if elems.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(elems, count)
    };
    match stack_state::is_simple_rect_clip(slice, bounds) {
        Some(r) => {
            if !out_rect.is_null() {
                *out_rect = r;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_append_rect_clip(rect: Rect) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(48);
    stack_state::append_rect_clip(rect, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_append_clip_op_for_fill_type(
    fill_type: u32,
) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(8);
    stack_state::append_clip_op_for_fill_type(fill_type, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

// ============================================================================
// 3. SkPDFFormXObject
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_form_xobject_include_matrix(
    inv_transform9: *const f32,
) -> bool {
    if inv_transform9.is_null() {
        return false;
    }
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(inv_transform9, 9));
    form_xobject::build_form_xobject_spec(&m, false, -1, None).include_matrix
}

// ============================================================================
// 4. SkPDFBitmap
// ============================================================================

pub type SkiaRsPdfDevChunkCb = extern "C" fn(ctx: *mut c_void, data: *const u8, len: usize);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_bitmap_stream_format(compression_level: i32) -> i32 {
    StreamFormat::from_compression_level(compression_level) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_bitmap_filter_name(format: i32) -> *const c_char {
    match format {
        0 => c"DCTDecode".as_ptr(),
        1 => c"FlateDecode".as_ptr(),
        _ => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_bitmap_icc_mismatch(
    icc_channels: i32,
    expected_channels: i32,
) -> bool {
    bitmap::icc_channel_mismatch(icc_channels, expected_channels)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_classify_jpeg(
    jpeg_w: i32,
    jpeg_h: i32,
    expected_w: i32,
    expected_h: i32,
    encoded_color: i32,
    is_top_left_origin: bool,
    out_channels: *mut i32,
) -> *const c_char {
    match bitmap::classify_jpeg_passthrough(
        jpeg_w,
        jpeg_h,
        expected_w,
        expected_h,
        encoded_color,
        is_top_left_origin,
    ) {
        Some((ch, cs)) => {
            if !out_channels.is_null() {
                *out_channels = ch;
            }
            if cs == "DeviceRGB" {
                c"DeviceRGB".as_ptr()
            } else {
                c"DeviceGray".as_ptr()
            }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_extract_bgra_rgb(
    pixels: *const u32,
    width: usize,
    height: usize,
    chunk_cb: Option<SkiaRsPdfDevChunkCb>,
    ctx: *mut c_void,
) {
    let Some(cb) = chunk_cb else {
        return;
    };
    let count = width.saturating_mul(height);
    if pixels.is_null() || count == 0 {
        return;
    }
    let sl = slice::from_raw_parts(pixels, count);
    bitmap::extract_bgra_rgb_chunks(sl, width, height, |chunk| {
        cb(ctx, chunk.as_ptr(), chunk.len());
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_extract_bgra_alpha(
    pixels: *const u32,
    pixel_count: usize,
    chunk_cb: Option<SkiaRsPdfDevChunkCb>,
    ctx: *mut c_void,
) {
    let Some(cb) = chunk_cb else {
        return;
    };
    if pixels.is_null() || pixel_count == 0 {
        return;
    }
    let sl = slice::from_raw_parts(pixels, pixel_count);
    bitmap::extract_bgra_alpha_chunks(sl, |chunk| {
        cb(ctx, chunk.as_ptr(), chunk.len());
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_bitmap_emit_zeros(
    count: usize,
    chunk_cb: Option<SkiaRsPdfDevChunkCb>,
    ctx: *mut c_void,
) {
    let Some(cb) = chunk_cb else {
        return;
    };
    if count == 0 {
        return;
    }
    bitmap::emit_zero_chunks(count, |chunk| {
        cb(ctx, chunk.as_ptr(), chunk.len());
    });
}

// ============================================================================
// 5. SkPDFGradientShader
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_unit_to_points_matrix(
    p0x: f32,
    p0y: f32,
    p1x: f32,
    p1y: f32,
    out_mat9: *mut f32,
) {
    if out_mat9.is_null() {
        return;
    }
    let m = gradient::unit_to_points_matrix([[p0x, p0y], [p1x, p1y]]);
    slice::from_raw_parts_mut(out_mat9, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_fix_up_radius(
    p1x: f32,
    p1y: f32,
    r1: *mut f32,
    p2x: f32,
    p2y: f32,
    r2: *mut f32,
) {
    if r1.is_null() || r2.is_null() {
        return;
    }
    gradient::fix_up_radius([p1x, p1y], &mut *r1, [p2x, p2y], &mut *r2);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_split_perspective(
    in_mat9: *const f32,
    out_affine9: *mut f32,
    out_persp_inv9: *mut f32,
) -> bool {
    if in_mat9.is_null() || out_affine9.is_null() || out_persp_inv9.is_null() {
        return false;
    }
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(in_mat9, 9));
    match gradient::split_perspective(&m) {
        Some((affine, pinv)) => {
            slice::from_raw_parts_mut(out_affine9, 9).copy_from_slice(&affine);
            slice::from_raw_parts_mut(out_persp_inv9, 9).copy_from_slice(&pinv);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_gradient_should_stitch(
    grad_type: i32,
    tile_mode: i32,
    has_perspective: bool,
    premul_interp: bool,
) -> bool {
    gradient::should_use_stitch_functions(
        GradientType::from_i32(grad_type),
        tile_mode,
        has_perspective,
        premul_interp,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_emit_ps(
    grad_type: i32,
    colors_rgba4: *const [f32; 4],
    offsets: *const f32,
    color_count: usize,
    pts4: *const f32,
    radii2: *const f32,
    tile_mode: i32,
    premul_interp: bool,
    persp_inv9: *const f32,
) -> SkiaRsPdfDevBytes {
    if colors_rgba4.is_null()
        || offsets.is_null()
        || color_count == 0
        || pts4.is_null()
        || radii2.is_null()
        || persp_inv9.is_null()
    {
        return SkiaRsPdfDevBytes::empty();
    }
    let colors = slice::from_raw_parts(colors_rgba4, color_count);
    let stops = slice::from_raw_parts(offsets, color_count);
    let p = slice::from_raw_parts(pts4, 4);
    let r = slice::from_raw_parts(radii2, 2);
    let mut pinv = [0.0f32; 9];
    pinv.copy_from_slice(slice::from_raw_parts(persp_inv9, 9));

    let info = GradientInfo {
        colors,
        offsets: stops,
        points: [[p[0], p[1]], [p[2], p[3]]],
        radii: [r[0], r[1]],
        tile_mode,
        premul_interp,
    };
    let bytes = gradient::emit_ps_gradient_code(GradientType::from_i32(grad_type), &info, &pinv);
    SkiaRsPdfDevBytes::from_vec(bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_normalize_stitch_stops(
    in_colors_rgba4: *const [f32; 4],
    in_offsets: *const f32,
    color_count: usize,
    out_colors_rgba4: *mut [f32; 4],
    out_offsets: *mut f32,
) -> usize {
    if in_colors_rgba4.is_null()
        || in_offsets.is_null()
        || out_colors_rgba4.is_null()
        || out_offsets.is_null()
        || color_count == 0
    {
        return 0;
    }
    let colors = slice::from_raw_parts(in_colors_rgba4, color_count);
    let offsets = slice::from_raw_parts(in_offsets, color_count);
    let (norm_c, norm_o) = gradient::normalize_stitch_stops(colors, offsets);
    let out_len = norm_c.len();
    slice::from_raw_parts_mut(out_colors_rgba4, out_len).copy_from_slice(&norm_c);
    slice::from_raw_parts_mut(out_offsets, out_len).copy_from_slice(&norm_o);
    out_len
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_pattern_fill_content(
    gs_index: i32,
    pattern_index: i32,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) -> SkiaRsPdfDevBytes {
    let bytes = gradient::create_pattern_fill_content(
        gs_index,
        pattern_index,
        [left, top, right, bottom],
    );
    SkiaRsPdfDevBytes::from_vec(bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_colors_have_alpha(
    colors_rgba4: *const [f32; 4],
    count: usize,
) -> bool {
    if colors_rgba4.is_null() || count == 0 {
        return false;
    }
    gradient::colors_have_alpha(slice::from_raw_parts(colors_rgba4, count))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_gradient_premul_colors(
    colors_rgba4: *mut [f32; 4],
    count: usize,
) -> bool {
    if colors_rgba4.is_null() || count == 0 {
        return false;
    }
    gradient::premul_colors_in_place(slice::from_raw_parts_mut(colors_rgba4, count))
}

// ============================================================================
// 6. SkPDFShader
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_shader_is_tiled(tile_mode: i32) -> bool {
    shader::is_tiled(tile_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_shader_adjust_color(
    is_alpha_only: bool,
    in_rgba4: *const f32,
    out_rgba4: *mut f32,
) {
    if in_rgba4.is_null() || out_rgba4.is_null() {
        return;
    }
    let mut c = [0.0f32; 4];
    c.copy_from_slice(slice::from_raw_parts(in_rgba4, 4));
    let adj = shader::adjust_color(is_alpha_only, c);
    slice::from_raw_parts_mut(out_rgba4, 4).copy_from_slice(&adj);
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_shader_image_layout(
    device_bounds: Rect,
    img_w: i32,
    img_h: i32,
    tile_mode_x: i32,
    tile_mode_y: i32,
) -> ImageShaderLayout {
    shader::compute_image_shader_layout(device_bounds, img_w, img_h, tile_mode_x, tile_mode_y)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_shader_fallback_params(
    surface_bbox_w: i32,
    surface_bbox_h: i32,
    shader_rect: Rect,
) -> FallbackShaderParams {
    shader::compute_fallback_shader_params(surface_bbox_w, surface_bbox_h, shader_rect)
}

// ============================================================================
// 7. SkPDFDevice
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_struct_mark_begin(
    struct_type: *const u8,
    struct_type_len: usize,
    mcid: i32,
) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(struct_type_len + 32);
    device::emit_struct_mark_begin(slice_from_raw(struct_type, struct_type_len), mcid, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_artifact_mark_begin(
    elem_id: i32,
    out_emitted: *mut bool,
) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(64);
    let emitted = device::emit_artifact_mark_begin(elem_id, &mut out);
    if !out_emitted.is_null() {
        *out_emitted = emitted;
    }
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_emit_mark_end() -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(4);
    device::emit_mark_end(&mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

pub struct SkiaRsPdfDevGlyphPositioner(GlyphPositioner);

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_glyph_positioner_new(
    text_skew_x: f32,
    origin_x: f32,
    origin_y: f32,
) -> *mut SkiaRsPdfDevGlyphPositioner {
    Box::into_raw(Box::new(SkiaRsPdfDevGlyphPositioner(
        GlyphPositioner::new(text_skew_x, origin_x, origin_y),
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_set_font(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
    multi_byte_glyphs: bool,
    converted_to_type3: bool,
    units_per_em: i32,
) -> SkiaRsPdfDevBytes {
    if gp.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut out = Vec::with_capacity(16);
    (*gp)
        .0
        .set_font(multi_byte_glyphs, converted_to_type3, units_per_em, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_write_glyph(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
    glyph: u16,
    advance_width: f32,
    xy_x: f32,
    xy_y: f32,
) -> SkiaRsPdfDevBytes {
    if gp.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut out = Vec::with_capacity(64);
    (*gp)
        .0
        .write_glyph(glyph, advance_width, xy_x, xy_y, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_flush(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
) -> SkiaRsPdfDevBytes {
    if gp.is_null() {
        return SkiaRsPdfDevBytes::empty();
    }
    let mut out = Vec::with_capacity(8);
    (*gp).0.flush(&mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_glyph_positioner_free(
    gp: *mut SkiaRsPdfDevGlyphPositioner,
) {
    if !gp.is_null() {
        drop(Box::from_raw(gp));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_needs_new_font(
    has_font: bool,
    font_has_glyph: bool,
    initial_is_other: bool,
    glyph_is_empty: bool,
    has_unmodified_path: bool,
    font_is_other: bool,
) -> bool {
    device::needs_new_font(
        has_font,
        font_has_glyph,
        initial_is_other,
        glyph_is_empty,
        has_unmodified_path,
        font_is_other,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_treat_as_regular_blend_mode(mode: i32) -> bool {
    device::treat_as_regular_pdf_blend_mode(mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_scoped_need_shape(mode: i32) -> bool {
    device::scoped_entry_need_shape(mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_scoped_need_source(mode: i32) -> bool {
    device::scoped_entry_need_source(mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_points(
    mode: i32,
    points_xy: *const [f32; 2],
    count: usize,
) -> SkiaRsPdfDevBytes {
    if points_xy.is_null() || count == 0 {
        return SkiaRsPdfDevBytes::empty();
    }
    let pts = slice::from_raw_parts(points_xy, count);
    let mut out = Vec::with_capacity(count * 24);
    device::emit_points_content(mode, pts, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_emit_actual_text_begin(
    utf8: *const u8,
    len: usize,
) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(len + 32);
    device::emit_actual_text_begin(slice_from_raw(utf8, len), &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_emit_font_select(
    resource_index: i32,
    text_size: f32,
) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(32);
    device::emit_font_select(resource_index, text_size, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_emit_draw_xobject(resource_index: i32) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(16);
    device::emit_draw_xobject(resource_index, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_path_tolerance(matrix_scale: f32) -> f32 {
    device::path_tolerance(matrix_scale)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_is_integral_rect(l: f32, t: f32, r: f32, b: f32) -> bool {
    device::is_integral_rect(l, t, r, b)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_rect_contains_point(
    l: f32,
    t: f32,
    r: f32,
    b: f32,
    x: f32,
    y: f32,
) -> bool {
    device::rect_contains_point(l, t, r, b, x, y)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_plan_finish_entry(
    mode: i32,
    is_content_empty: bool,
    has_shape: bool,
) -> CompositePlan {
    device::plan_finish_content_entry(mode, is_content_empty, has_shape)
}

// ============================================================================
// 8. SkPDFDocument
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_elem_id_key() -> *const c_char {
    c"PDF_Node_Key".as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_header(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = document::PDF_HEADER.len();
    }
    document::PDF_HEADER.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_end_indirect_object(out_len: *mut usize) -> *const u8 {
    if !out_len.is_null() {
        *out_len = document::END_INDIRECT_OBJECT.len();
    }
    document::END_INDIRECT_OBJECT.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_srgb_icm(out_len: *mut usize) -> *const u8 {
    let profile = document::srgb_icm_profile();
    if !out_len.is_null() {
        *out_len = profile.len();
    }
    profile.as_ptr()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_validate_utf8_cstr(
    data: *const u8,
    len: usize,
    out_valid_len: *mut usize,
) -> bool {
    let sl = slice_from_raw(data, len);
    match document::validate_null_terminated_utf8(sl) {
        Some(valid) => {
            if !out_valid_len.is_null() {
                *out_valid_len = valid.len();
            }
            true
        }
        None => {
            if !out_valid_len.is_null() {
                *out_valid_len = 0;
            }
            false
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_format_begin_obj(ref_num: i32) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(20);
    document::format_begin_indirect_object(ref_num, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_format_xref(
    offsets: *const i32,
    count: usize,
    base_offset: usize,
    current_bytes_written: usize,
    out_xref_offset: *mut i32,
) -> SkiaRsPdfDevBytes {
    let sl = if offsets.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(offsets, count)
    };
    let mut out = Vec::with_capacity(64 + count * 20);
    let xref_offset =
        document::format_cross_reference_table(sl, base_offset, current_bytes_written, &mut out);
    if !out_xref_offset.is_null() {
        *out_xref_offset = xref_offset;
    }
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_format_startxref_eof(xref_file_offset: i32) -> SkiaRsPdfDevBytes {
    let mut out = Vec::with_capacity(32);
    document::format_startxref_eof(xref_file_offset, &mut out);
    SkiaRsPdfDevBytes::from_vec(out)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_next_font_subset_tag(
    counter: *mut u32,
    out_tag7: *mut u8,
) {
    if counter.is_null() || out_tag7.is_null() {
        return;
    }
    let tag = document::next_font_subset_tag(&mut *counter);
    slice::from_raw_parts_mut(out_tag7, 7).copy_from_slice(&tag);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_normalize_metadata(
    raster_dpi: *mut f32,
    encoding_quality: *mut i32,
) {
    if raster_dpi.is_null() || encoding_quality.is_null() {
        return;
    }
    let (dpi, q) = document::normalize_metadata_params(*raster_dpi, *encoding_quality);
    *raster_dpi = dpi;
    *encoding_quality = q;
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_page_geometry(
    width: f32,
    height: f32,
    raster_scale: f32,
    inv_raster_scale: f32,
) -> PageGeometry {
    document::compute_page_geometry(width, height, raster_scale, inv_raster_scale)
}

#[no_mangle]
pub extern "C" fn skia_rs_pdf_dev_format_iso8601(
    time_zone_minutes: i16,
    year: u16,
    month: u8,
    day_of_week: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
) -> SkiaRsPdfDevBytes {
    let dt = DateTime {
        time_zone_minutes,
        year,
        month,
        day_of_week,
        day,
        hour,
        minute,
        second,
    };
    SkiaRsPdfDevBytes::from_string(document::format_iso8601(dt))
}

pub type SkiaRsPdfDevReserveRefCb = extern "C" fn(ctx: *mut c_void) -> i32;
pub type SkiaRsPdfDevEmitLeafCb =
    extern "C" fn(ctx: *mut c_void, leaf_index: usize, ref_num: i32, parent_ref: i32);
pub type SkiaRsPdfDevEmitInternalCb = extern "C" fn(
    ctx: *mut c_void,
    ref_num: i32,
    parent_ref: i32,
    descendant_count: i32,
    kids_refs: *const i32,
    kids_count: usize,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_pdf_dev_plan_page_tree(
    page_refs: *const i32,
    page_count: usize,
    reserve_cb: Option<SkiaRsPdfDevReserveRefCb>,
    emit_leaf_cb: Option<SkiaRsPdfDevEmitLeafCb>,
    emit_internal_cb: Option<SkiaRsPdfDevEmitInternalCb>,
    ctx: *mut c_void,
) -> i32 {
    let (Some(reserve), Some(emit_leaf), Some(emit_internal)) =
        (reserve_cb, emit_leaf_cb, emit_internal_cb)
    else {
        return 0;
    };
    if page_refs.is_null() || page_count == 0 {
        return 0;
    }
    let refs = slice::from_raw_parts(page_refs, page_count);
    let (nodes, root_ref) = document::plan_page_tree(refs, || reserve(ctx));
    for node in nodes {
        match node {
            PageTreeNodeDesc::EmitLeaf {
                leaf_index,
                ref_num,
                parent_ref,
            } => emit_leaf(ctx, leaf_index, ref_num, parent_ref),
            PageTreeNodeDesc::EmitInternal {
                ref_num,
                parent_ref,
                descendant_count,
                kids_refs,
            } => emit_internal(
                ctx,
                ref_num,
                parent_ref,
                descendant_count,
                kids_refs.as_ptr(),
                kids_refs.len(),
            ),
        }
    }
    root_ref
}
