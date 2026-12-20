//! C++/Rust FFI boundary for P5.10 (`skia-rs-paragraph-core`).

use std::ffi::c_void;
use std::slice;

use skia_rs_paragraph_core::cache::{
    good_hash_bytes, good_hash_font_style, good_hash_range, good_hash_u32, hash_font_args_u32,
    mix_hash, relax, CacheBlockKey, CachePlaceholderKey, CacheTextStyleKey, CacheUpdateDecision,
    ParagraphCacheCore, ParagraphCacheKey,
};
use skia_rs_paragraph_core::font_args::{
    font_args_eq_slices, hash_font_args_slices, FontArgs, PaletteOverride, VariationCoordinate,
};
use skia_rs_paragraph_core::font_collection::{
    font_manager_order, join_font_path, match_style_css3_best_index, FaceCacheCore, FaceCacheKey,
    FallbackCacheCore, FallbackCacheKey, VariationCacheCore, VariationCacheKey,
};
use skia_rs_paragraph_core::one_line_shaper::{
    adjust_features_for_range, append_block_features, commit_buffer_decision,
    compute_fake_font_style, fill_gaps, get_emoji_sequence_start, merge_or_append_unresolved,
    plan_finish, plan_shaping_regions_cb, BidiRegionInput, CommitBufferAction,
    FallbackBlockScanner, FallbackCandidate, FinishBlockMeta, IndexRange, PlaceholderRegionInput,
    ResolvedPiece, RunShapingView, ShaperFeature, ShapingRegionStep, UnresolvedMergeAction,
};
use skia_rs_paragraph_core::styles::{
    adjust_font_metrics, effective_align, nearly_equal, utf16_to_utf8_strict, Decoration,
    FontFeature, FontStyle, ParagraphStyleDefaults, PlaceholderStyle, StrutStyle, StyleType,
    TextAlign, TextDirection, TextShadow, TextStyleData, TextStyleFontFields,
    PLACEHOLDER_ALIGNMENT_BASELINE, SCALAR_NEARLY_ZERO,
};

// ============================================================================
// Common FFI structs and buffer ownership helpers
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
pub struct SkiaRsParaU64s {
    pub ptr: *mut u64,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaRange {
    pub start: usize,
    pub end: usize,
}

impl From<SkiaRsParaRange> for IndexRange {
    #[inline]
    fn from(r: SkiaRsParaRange) -> Self {
        IndexRange::new(r.start, r.end)
    }
}

impl From<IndexRange> for SkiaRsParaRange {
    #[inline]
    fn from(r: IndexRange) -> Self {
        Self {
            start: r.start,
            end: r.end,
        }
    }
}

#[repr(C)]
pub struct SkiaRsParaRanges {
    pub ptr: *mut SkiaRsParaRange,
    pub len: usize,
    pub cap: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl From<SkiaRsParaFontStyle> for FontStyle {
    #[inline]
    fn from(fs: SkiaRsParaFontStyle) -> Self {
        FontStyle::new(fs.weight, fs.width, fs.slant)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaVariationCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaPaletteOverride {
    pub index: u16,
    pub color: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaFontArgsView {
    pub has_args: bool,
    pub collection_index: i32,
    pub coords_ptr: *const SkiaRsParaVariationCoord,
    pub coords_len: usize,
    pub palette_index: i32,
    pub overrides_ptr: *const SkiaRsParaPaletteOverride,
    pub overrides_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaTextShadow {
    pub color: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_sigma: f64,
}

impl From<SkiaRsParaTextShadow> for TextShadow {
    #[inline]
    fn from(s: SkiaRsParaTextShadow) -> Self {
        TextShadow::new(s.color, s.offset_x, s.offset_y, s.blur_sigma)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaDecoration {
    pub dec_type: u32,
    pub mode: u32,
    pub color: u32,
    pub style: u32,
    pub thickness_multiplier: f32,
}

impl From<SkiaRsParaDecoration> for Decoration {
    #[inline]
    fn from(d: SkiaRsParaDecoration) -> Self {
        Decoration {
            dec_type: d.dec_type,
            mode: d.mode,
            color: d.color,
            style: d.style,
            thickness_multiplier: d.thickness_multiplier,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaFontFeatureView {
    pub name_ptr: *const u8,
    pub name_len: usize,
    pub value: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaPlaceholderStyle {
    pub width: f32,
    pub height: f32,
    pub alignment: u8,
    pub baseline: u8,
    pub baseline_offset: f32,
}

impl From<SkiaRsParaPlaceholderStyle> for PlaceholderStyle {
    #[inline]
    fn from(p: SkiaRsParaPlaceholderStyle) -> Self {
        PlaceholderStyle {
            width: p.width,
            height: p.height,
            alignment: p.alignment,
            baseline: p.baseline,
            baseline_offset: p.baseline_offset,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaStrutStyleView {
    pub families_ptr: *const SkiaRsParaSlice,
    pub families_len: usize,
    pub font_style: SkiaRsParaFontStyle,
    pub font_size: f32,
    pub height: f32,
    pub leading: f32,
    pub force_height: bool,
    pub enabled: bool,
    pub height_override: bool,
    pub half_leading: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaTextStyleView {
    pub is_placeholder: bool,
    pub color: u32,
    pub decoration: SkiaRsParaDecoration,
    pub font_style: SkiaRsParaFontStyle,
    pub families_ptr: *const SkiaRsParaSlice,
    pub families_len: usize,
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub height: f32,
    pub height_override: bool,
    pub half_leading: bool,
    pub baseline_shift: f32,
    pub font_size: f32,
    pub edging: u8,
    pub hinting: u8,
    pub subpixel: bool,
    pub locale_ptr: *const u8,
    pub locale_len: usize,
    pub has_foreground: bool,
    pub has_background: bool,
    pub shadows_ptr: *const SkiaRsParaTextShadow,
    pub shadows_len: usize,
    pub features_ptr: *const SkiaRsParaFontFeatureView,
    pub features_len: usize,
    pub font_args: SkiaRsParaFontArgsView,
}

#[inline]
unsafe fn read_bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn read_slice<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

unsafe fn read_families(ptr: *const SkiaRsParaSlice, len: usize) -> Vec<Vec<u8>> {
    read_slice(ptr, len)
        .iter()
        .map(|s| read_bytes(s.ptr, s.len).to_vec())
        .collect()
}

unsafe fn read_opt_font_args(view: &SkiaRsParaFontArgsView) -> Option<FontArgs> {
    if !view.has_args {
        return None;
    }
    let coords = read_slice(view.coords_ptr, view.coords_len)
        .iter()
        .map(|c| VariationCoordinate {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    let overrides = read_slice(view.overrides_ptr, view.overrides_len)
        .iter()
        .map(|o| PaletteOverride {
            index: o.index,
            color: o.color,
        })
        .collect();
    Some(FontArgs::new(
        view.collection_index,
        coords,
        view.palette_index,
        overrides,
    ))
}

unsafe fn read_text_style_data(view: &SkiaRsParaTextStyleView) -> TextStyleData {
    let shadows = read_slice(view.shadows_ptr, view.shadows_len)
        .iter()
        .map(|&s| TextShadow::from(s))
        .collect();
    let font_features = read_slice(view.features_ptr, view.features_len)
        .iter()
        .map(|f| FontFeature {
            name: read_bytes(f.name_ptr, f.name_len).to_vec(),
            value: f.value,
        })
        .collect();
    TextStyleData {
        is_placeholder: view.is_placeholder,
        color: view.color,
        decoration: Decoration::from(view.decoration),
        font_style: FontStyle::from(view.font_style),
        font_families: read_families(view.families_ptr, view.families_len),
        letter_spacing: view.letter_spacing,
        word_spacing: view.word_spacing,
        height: view.height,
        height_override: view.height_override,
        half_leading: view.half_leading,
        baseline_shift: view.baseline_shift,
        font_size: view.font_size,
        edging: view.edging,
        hinting: view.hinting,
        subpixel: view.subpixel,
        locale: read_bytes(view.locale_ptr, view.locale_len).to_vec(),
        has_foreground: view.has_foreground,
        has_background: view.has_background,
        shadows,
        font_features,
        font_arguments: read_opt_font_args(&view.font_args),
    }
}

unsafe fn read_cache_text_style_key(view: &SkiaRsParaTextStyleView) -> CacheTextStyleKey {
    let font_features = read_slice(view.features_ptr, view.features_len)
        .iter()
        .map(|f| FontFeature {
            name: read_bytes(f.name_ptr, f.name_len).to_vec(),
            value: f.value,
        })
        .collect();
    let effective_height = if view.height_override {
        view.height
    } else {
        0.0
    };
    CacheTextStyleKey {
        is_placeholder: view.is_placeholder,
        font_fields: TextStyleFontFields {
            font_style: FontStyle::from(view.font_style),
            font_families: read_families(view.families_ptr, view.families_len),
            font_arguments: read_opt_font_args(&view.font_args),
            font_size: view.font_size,
            effective_height,
            half_leading: view.half_leading,
            baseline_shift: view.baseline_shift,
            edging: view.edging,
            hinting: view.hinting,
            subpixel: view.subpixel,
            locale: read_bytes(view.locale_ptr, view.locale_len).to_vec(),
        },
        font_features,
        letter_spacing: view.letter_spacing,
        word_spacing: view.word_spacing,
    }
}

unsafe fn read_strut_style(view: &SkiaRsParaStrutStyleView) -> StrutStyle {
    StrutStyle {
        font_families: read_families(view.families_ptr, view.families_len),
        font_style: FontStyle::from(view.font_style),
        font_size: view.font_size,
        height: view.height,
        leading: view.leading,
        force_height: view.force_height,
        enabled: view.enabled,
        height_override: view.height_override,
        half_leading: view.half_leading,
    }
}

fn vec_into_bytes(mut v: Vec<u8>) -> SkiaRsParaBytes {
    let out = SkiaRsParaBytes {
        ptr: v.as_mut_ptr(),
        len: v.len(),
        cap: v.capacity(),
    };
    std::mem::forget(v);
    out
}

fn vec_into_u64s(mut v: Vec<u64>) -> SkiaRsParaU64s {
    let out = SkiaRsParaU64s {
        ptr: v.as_mut_ptr(),
        len: v.len(),
        cap: v.capacity(),
    };
    std::mem::forget(v);
    out
}

fn vec_into_ranges(mut v: Vec<SkiaRsParaRange>) -> SkiaRsParaRanges {
    let out = SkiaRsParaRanges {
        ptr: v.as_mut_ptr(),
        len: v.len(),
        cap: v.capacity(),
    };
    std::mem::forget(v);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_free_bytes(buf: SkiaRsParaBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_free_u64s(buf: SkiaRsParaU64s) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_free_ranges(buf: SkiaRsParaRanges) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// Styles FFI (`ParagraphStyle`, `StrutStyle`, `TextStyle`, `TextShadow`)
// ============================================================================

#[repr(C)]
pub struct SkiaRsParaStrutDefaults {
    pub font_style: SkiaRsParaFontStyle,
    pub font_size: f32,
    pub height: f32,
    pub leading: f32,
    pub force_height: bool,
    pub height_override: bool,
    pub half_leading: bool,
    pub enabled: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_strut_defaults() -> SkiaRsParaStrutDefaults {
    let d = StrutStyle::default();
    SkiaRsParaStrutDefaults {
        font_style: SkiaRsParaFontStyle {
            weight: d.font_style.weight,
            width: d.font_style.width,
            slant: d.font_style.slant,
        },
        font_size: d.font_size,
        height: d.height,
        leading: d.leading,
        force_height: d.force_height,
        height_override: d.height_override,
        half_leading: d.half_leading,
        enabled: d.enabled,
    }
}

#[repr(C)]
pub struct SkiaRsParaStyleDefaults {
    pub text_align: u8,
    pub text_direction: u8,
    pub lines_limit: usize,
    pub height: f32,
    pub text_height_behavior: u32,
    pub hinting_is_on: bool,
    pub replace_tab_characters: bool,
    pub fake_missing_font_styles: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_paragraph_style_defaults() -> SkiaRsParaStyleDefaults {
    let d = ParagraphStyleDefaults::default();
    SkiaRsParaStyleDefaults {
        text_align: d.text_align as u8,
        text_direction: d.text_direction as u8,
        lines_limit: d.lines_limit,
        height: d.height,
        text_height_behavior: d.text_height_behavior,
        hinting_is_on: d.hinting_is_on,
        replace_tab_characters: d.replace_tab_characters,
        fake_missing_font_styles: d.fake_missing_font_styles,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_effective_align(align: u8, direction: u8) -> u8 {
    effective_align(TextAlign::from_u8(align), TextDirection::from_u8(direction)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_utf16_to_utf8(
    ptr: *const u16,
    len: usize,
    out: *mut SkiaRsParaBytes,
) -> bool {
    if out.is_null() {
        return false;
    }
    let units = read_slice(ptr, len);
    match utf16_to_utf8_strict(units) {
        Some(s) => {
            *out = vec_into_bytes(s.into_bytes());
            true
        }
        None => {
            *out = SkiaRsParaBytes {
                ptr: std::ptr::null_mut(),
                len: 0,
                cap: 0,
            };
            false
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_text_shadow_eq(
    a: SkiaRsParaTextShadow,
    b: SkiaRsParaTextShadow,
) -> bool {
    TextShadow::from(a) == TextShadow::from(b)
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_text_shadow_has_shadow(s: SkiaRsParaTextShadow) -> bool {
    TextShadow::from(s).has_shadow()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_placeholder_style_equals(
    a: SkiaRsParaPlaceholderStyle,
    b: SkiaRsParaPlaceholderStyle,
) -> bool {
    PlaceholderStyle::from(a).equals(&PlaceholderStyle::from(b))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_text_style_equals(
    a: *const SkiaRsParaTextStyleView,
    b: *const SkiaRsParaTextStyleView,
    fg_eq: bool,
    bg_eq: bool,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let ta = read_text_style_data(&*a);
    let tb = read_text_style_data(&*b);
    ta.equals(&tb, fg_eq, bg_eq)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_text_style_equals_by_fonts(
    a: *const SkiaRsParaTextStyleView,
    b: *const SkiaRsParaTextStyleView,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let ta = read_text_style_data(&*a);
    let tb = read_text_style_data(&*b);
    ta.equals_by_fonts(&tb)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_text_style_match_one_attribute(
    style_type: u8,
    a: *const SkiaRsParaTextStyleView,
    b: *const SkiaRsParaTextStyleView,
    fg_eq: bool,
    bg_eq: bool,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let Some(st) = StyleType::from_u8(style_type) else {
        return false;
    };
    let va = &*a;
    let vb = &*b;
    match st {
        StyleType::None => false,
        StyleType::Foreground => {
            (!va.has_foreground && !vb.has_foreground && va.color == vb.color)
                || (va.has_foreground && vb.has_foreground && fg_eq)
        }
        StyleType::Background => {
            (!va.has_background && !vb.has_background)
                || (va.has_background && vb.has_background && bg_eq)
        }
        StyleType::Decorations => Decoration::from(va.decoration) == Decoration::from(vb.decoration),
        StyleType::LetterSpacing => va.letter_spacing == vb.letter_spacing,
        StyleType::WordSpacing => va.word_spacing == vb.word_spacing,
        StyleType::Shadow => {
            if va.shadows_len != vb.shadows_len {
                return false;
            }
            let sa = if va.shadows_ptr.is_null() || va.shadows_len == 0 {
                &[]
            } else {
                slice::from_raw_parts(va.shadows_ptr, va.shadows_len)
            };
            let sb = if vb.shadows_ptr.is_null() || vb.shadows_len == 0 {
                &[]
            } else {
                slice::from_raw_parts(vb.shadows_ptr, vb.shadows_len)
            };
            sa.iter()
                .zip(sb.iter())
                .all(|(&x, &y)| TextShadow::from(x) == TextShadow::from(y))
        }
        StyleType::AllAttributes | StyleType::Font => {
            let ta = read_text_style_data(va);
            let tb = read_text_style_data(vb);
            ta.match_one_attribute(st, &tb, fg_eq, bg_eq)
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_text_style_adjust_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    font_size: f32,
    height: f32,
    height_override: bool,
    half_leading: bool,
    baseline_shift: f32,
    out_ascent: *mut f32,
    out_descent: *mut f32,
) {
    let (a, d) = adjust_font_metrics(
        ascent,
        descent,
        leading,
        font_size,
        height,
        height_override,
        half_leading,
        baseline_shift,
    );
    if !out_ascent.is_null() {
        *out_ascent = a;
    }
    if !out_descent.is_null() {
        *out_descent = d;
    }
}

// ============================================================================
// FontArguments FFI
// ============================================================================

unsafe fn with_font_args_slices<R>(
    view: &SkiaRsParaFontArgsView,
    f: impl FnOnce(i32, &[VariationCoordinate], i32, &[PaletteOverride]) -> R,
) -> R {
    let raw_c = read_slice(view.coords_ptr, view.coords_len);
    let raw_o = read_slice(view.overrides_ptr, view.overrides_len);
    if raw_c.len() <= 8 && raw_o.len() <= 8 {
        let mut sc = [VariationCoordinate { axis: 0, value: 0.0 }; 8];
        for (i, c) in raw_c.iter().enumerate() {
            sc[i] = VariationCoordinate {
                axis: c.axis,
                value: c.value,
            };
        }
        let mut so = [PaletteOverride { index: 0, color: 0 }; 8];
        for (i, o) in raw_o.iter().enumerate() {
            so[i] = PaletteOverride {
                index: o.index,
                color: o.color,
            };
        }
        f(
            view.collection_index,
            &sc[..raw_c.len()],
            view.palette_index,
            &so[..raw_o.len()],
        )
    } else {
        let vc: Vec<VariationCoordinate> = raw_c
            .iter()
            .map(|c| VariationCoordinate {
                axis: c.axis,
                value: c.value,
            })
            .collect();
        let vo: Vec<PaletteOverride> = raw_o
            .iter()
            .map(|o| PaletteOverride {
                index: o.index,
                color: o.color,
            })
            .collect();
        f(view.collection_index, &vc, view.palette_index, &vo)
    }
}

unsafe fn with_opt_font_args_slices<R>(
    view: Option<&SkiaRsParaFontArgsView>,
    f: impl FnOnce(Option<(i32, &[VariationCoordinate], i32, &[PaletteOverride])>) -> R,
) -> R {
    match view {
        Some(v) if v.has_args => {
            with_font_args_slices(v, |ci, c, pi, o| f(Some((ci, c, pi, o))))
        }
        _ => f(None),
    }
}

unsafe fn with_family_slices<R>(
    ptr: *const SkiaRsParaSlice,
    len: usize,
    f: impl FnOnce(&[&[u8]]) -> R,
) -> R {
    let raw = read_slice(ptr, len);
    if raw.len() <= 8 {
        let mut stack: [&[u8]; 8] = [&[]; 8];
        for (i, s) in raw.iter().enumerate() {
            stack[i] = read_bytes(s.ptr, s.len);
        }
        f(&stack[..raw.len()])
    } else {
        let v: Vec<&[u8]> = raw.iter().map(|s| read_bytes(s.ptr, s.len)).collect();
        f(&v)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_font_args_eq(
    a: *const SkiaRsParaFontArgsView,
    b: *const SkiaRsParaFontArgsView,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    with_font_args_slices(&*a, |aci, ac, api, ao| {
        with_font_args_slices(&*b, |bci, bc, bpi, bo| {
            font_args_eq_slices(aci, ac, api, ao, bci, bc, bpi, bo)
        })
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_font_args_hash(
    a: *const SkiaRsParaFontArgsView,
) -> usize {
    if a.is_null() {
        return 0;
    }
    with_font_args_slices(&*a, |ci, c, pi, o| hash_font_args_slices(ci, c, pi, o))
}

// ============================================================================
// FontCollection, TypefaceFontProvider, TestFontCollection FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_font_manager_order(
    has_dynamic: bool,
    has_asset: bool,
    has_test: bool,
    has_default: bool,
    enable_font_fallback: bool,
    out_slots: *mut u8,
) -> usize {
    let order = font_manager_order(
        has_dynamic,
        has_asset,
        has_test,
        has_default,
        enable_font_fallback,
    );
    if !out_slots.is_null() {
        for (i, slot) in order.iter().enumerate() {
            *out_slots.add(i) = *slot as u8;
        }
    }
    order.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_face_cache_new() -> *mut FaceCacheCore {
    Box::into_raw(Box::new(FaceCacheCore::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_face_cache_free(cache: *mut FaceCacheCore) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_face_cache_find_cb(
    cache: *const FaceCacheCore,
    families_ptr: *const SkiaRsParaSlice,
    families_len: usize,
    font_style: SkiaRsParaFontStyle,
    font_args: *const SkiaRsParaFontArgsView,
    emit_cb: extern "C" fn(*mut c_void, *const u64, usize),
    emit_ctx: *mut c_void,
) -> bool {
    if cache.is_null() {
        return false;
    }
    let opt_args = if font_args.is_null() {
        None
    } else {
        Some(&*font_args)
    };
    with_family_slices(families_ptr, families_len, |fams| {
        with_opt_font_args_slices(opt_args, |args| {
            match (*cache).find_borrowed(fams, FontStyle::from(font_style), args) {
                Some(slice) => {
                    emit_cb(emit_ctx, slice.as_ptr(), slice.len());
                    true
                }
                None => false,
            }
        })
    })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_face_cache_insert_if_absent_cb(
    cache: *mut FaceCacheCore,
    families_ptr: *const SkiaRsParaSlice,
    families_len: usize,
    font_style: SkiaRsParaFontStyle,
    font_args: *const SkiaRsParaFontArgsView,
    handles_ptr: *const u64,
    handles_len: usize,
    emit_cb: extern "C" fn(*mut c_void, *const u64, usize),
    emit_ctx: *mut c_void,
) -> bool {
    if cache.is_null() {
        return false;
    }
    let key = FaceCacheKey {
        family_names: read_families(families_ptr, families_len),
        font_style: FontStyle::from(font_style),
        font_arguments: if font_args.is_null() {
            None
        } else {
            read_opt_font_args(&*font_args)
        },
    };
    let handles = read_slice(handles_ptr, handles_len).to_vec();
    let (canonical, inserted) = (*cache).insert_if_absent(key, handles);
    if !inserted {
        emit_cb(emit_ctx, canonical.as_ptr(), canonical.len());
    }
    inserted
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_face_cache_reset(
    cache: *mut FaceCacheCore,
    out_drained: *mut SkiaRsParaU64s,
) {
    if cache.is_null() {
        return;
    }
    let drained = (*cache).reset();
    if !out_drained.is_null() {
        *out_drained = vec_into_u64s(drained);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_variation_cache_new() -> *mut VariationCacheCore {
    Box::into_raw(Box::new(VariationCacheCore::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_variation_cache_free(cache: *mut VariationCacheCore) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_variation_cache_find(
    cache: *const VariationCacheCore,
    typeface_id: u32,
    font_args: *const SkiaRsParaFontArgsView,
    out_handle: *mut u64,
) -> bool {
    if cache.is_null() || font_args.is_null() || out_handle.is_null() {
        return false;
    }
    let fa = &*font_args;
    let found = if fa.has_args {
        with_font_args_slices(fa, |ci, c, pi, o| {
            (*cache).find_borrowed(typeface_id, ci, c, pi, o)
        })
    } else {
        (*cache).find_borrowed(typeface_id, 0, &[], 0, &[])
    };
    match found {
        Some(h) => {
            *out_handle = h;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_variation_cache_insert_if_absent(
    cache: *mut VariationCacheCore,
    typeface_id: u32,
    font_args: *const SkiaRsParaFontArgsView,
    handle: u64,
    out_canonical: *mut u64,
) -> bool {
    if cache.is_null() || font_args.is_null() || out_canonical.is_null() {
        return false;
    }
    let args = read_opt_font_args(&*font_args).unwrap_or_default();
    let key = VariationCacheKey {
        typeface_id,
        font_arguments: args,
    };
    let (canonical, inserted) = (*cache).insert_if_absent(key, handle);
    *out_canonical = canonical;
    inserted
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_variation_cache_reset(
    cache: *mut VariationCacheCore,
    out_drained: *mut SkiaRsParaU64s,
) {
    if cache.is_null() {
        return;
    }
    let drained = (*cache).reset();
    if !out_drained.is_null() {
        *out_drained = vec_into_u64s(drained);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_fallback_cache_new() -> *mut FallbackCacheCore {
    Box::into_raw(Box::new(FallbackCacheCore::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_fallback_cache_free(cache: *mut FallbackCacheCore) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_fallback_cache_find(
    cache: *mut FallbackCacheCore,
    unicode: i32,
    emoji: bool,
    has_family: bool,
    family_ptr: *const u8,
    family_len: usize,
    font_style: SkiaRsParaFontStyle,
    locale_ptr: *const u8,
    locale_len: usize,
    out_handle: *mut u64,
) -> bool {
    if cache.is_null() || out_handle.is_null() {
        return false;
    }
    let first_family = if has_family {
        Some(read_bytes(family_ptr, family_len))
    } else {
        None
    };
    let locale = read_bytes(locale_ptr, locale_len);
    match (*cache).find_borrowed(unicode, emoji, first_family, FontStyle::from(font_style), locale) {
        Some(h) => {
            *out_handle = h;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_fallback_cache_insert_if_absent(
    cache: *mut FallbackCacheCore,
    unicode: i32,
    emoji: bool,
    has_family: bool,
    family_ptr: *const u8,
    family_len: usize,
    font_style: SkiaRsParaFontStyle,
    locale_ptr: *const u8,
    locale_len: usize,
    handle: u64,
    out_canonical: *mut u64,
    out_has_evicted: *mut bool,
    out_evicted: *mut u64,
) -> bool {
    if cache.is_null() || out_canonical.is_null() {
        return false;
    }
    let first_family = if has_family {
        Some(read_bytes(family_ptr, family_len).to_vec())
    } else {
        None
    };
    let key = FallbackCacheKey::new(
        unicode,
        emoji,
        first_family,
        FontStyle::from(font_style),
        read_bytes(locale_ptr, locale_len).to_vec(),
    );
    let (canonical, evicted, inserted) = (*cache).insert_if_absent(key, handle);
    *out_canonical = canonical;
    if !out_has_evicted.is_null() {
        *out_has_evicted = evicted.is_some();
    }
    if !out_evicted.is_null() {
        *out_evicted = evicted.unwrap_or(0);
    }
    inserted
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_fallback_cache_reset(
    cache: *mut FallbackCacheCore,
    out_drained: *mut SkiaRsParaU64s,
) {
    if cache.is_null() {
        return;
    }
    let drained = (*cache).reset();
    if !out_drained.is_null() {
        *out_drained = vec_into_u64s(drained);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_css3_match_best_index(
    pattern: SkiaRsParaFontStyle,
    candidates_ptr: *const SkiaRsParaFontStyle,
    candidates_len: usize,
    out_index: *mut usize,
) -> bool {
    if out_index.is_null() {
        return false;
    }
    let cands: Vec<FontStyle> = read_slice(candidates_ptr, candidates_len)
        .iter()
        .map(|&fs| FontStyle::from(fs))
        .collect();
    match match_style_css3_best_index(FontStyle::from(pattern), &cands) {
        Some(idx) => {
            *out_index = idx;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_join_font_path(
    dir_ptr: *const u8,
    dir_len: usize,
    path_ptr: *const u8,
    path_len: usize,
    out: *mut SkiaRsParaBytes,
) {
    if out.is_null() {
        return;
    }
    let joined = join_font_path(read_bytes(dir_ptr, dir_len), read_bytes(path_ptr, path_len));
    *out = vec_into_bytes(joined);
}

// ============================================================================
// ParagraphCache FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaCacheBlockView {
    pub range_start: usize,
    pub range_end: usize,
    pub style: SkiaRsParaTextStyleView,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaCachePlaceholderView {
    pub range_start: usize,
    pub range_end: usize,
    pub style: SkiaRsParaPlaceholderStyle,
    pub text_style: SkiaRsParaTextStyleView,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaCacheKeyView {
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub placeholders_ptr: *const SkiaRsParaCachePlaceholderView,
    pub placeholders_len: usize,
    pub blocks_ptr: *const SkiaRsParaCacheBlockView,
    pub blocks_len: usize,
    pub text_direction: u8,
    pub replace_tab_characters: bool,
    pub fake_missing_font_styles: bool,
    pub letter_spacing_by_css_spec: bool,
    pub strut_style: SkiaRsParaStrutStyleView,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaCacheStats {
    pub total_requests: i32,
    pub cache_misses: i32,
    pub hash_misses: i32,
}

unsafe fn read_cache_key(view: &SkiaRsParaCacheKeyView) -> ParagraphCacheKey {
    let text = read_bytes(view.text_ptr, view.text_len).to_vec();
    let placeholders = read_slice(view.placeholders_ptr, view.placeholders_len)
        .iter()
        .map(|ph| CachePlaceholderKey {
            range_start: ph.range_start,
            range_end: ph.range_end,
            style: PlaceholderStyle::from(ph.style),
            text_style: read_cache_text_style_key(&ph.text_style),
        })
        .collect();
    let text_styles = read_slice(view.blocks_ptr, view.blocks_len)
        .iter()
        .map(|blk| CacheBlockKey {
            range_start: blk.range_start,
            range_end: blk.range_end,
            style: read_cache_text_style_key(&blk.style),
        })
        .collect();
    let strut = read_strut_style(&view.strut_style);
    ParagraphCacheKey::new(
        text,
        placeholders,
        text_styles,
        view.text_direction,
        view.replace_tab_characters,
        view.fake_missing_font_styles,
        view.letter_spacing_by_css_spec,
        strut,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_cache_new() -> *mut ParagraphCacheCore {
    Box::into_raw(Box::new(ParagraphCacheCore::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_free(cache: *mut ParagraphCacheCore) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_turn_on(
    cache: *mut ParagraphCacheCore,
    value: bool,
) {
    if !cache.is_null() {
        (*cache).turn_on(value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_is_on(cache: *const ParagraphCacheCore) -> bool {
    if cache.is_null() {
        false
    } else {
        (*cache).is_on()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_count(cache: *const ParagraphCacheCore) -> i32 {
    if cache.is_null() {
        0
    } else {
        (*cache).count() as i32
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_stats(
    cache: *const ParagraphCacheCore,
) -> SkiaRsParaCacheStats {
    if cache.is_null() {
        return SkiaRsParaCacheStats {
            total_requests: 0,
            cache_misses: 0,
            hash_misses: 0,
        };
    }
    let s = (*cache).stats();
    SkiaRsParaCacheStats {
        total_requests: s.total_requests,
        cache_misses: s.cache_misses,
        hash_misses: s.hash_misses,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_reset(
    cache: *mut ParagraphCacheCore,
    out_drained: *mut SkiaRsParaU64s,
) {
    if cache.is_null() {
        return;
    }
    let drained = (*cache).reset();
    if !out_drained.is_null() {
        *out_drained = vec_into_u64s(drained);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_is_possibly_text_editing(
    cache: *const ParagraphCacheCore,
    text_ptr: *const u8,
    text_len: usize,
) -> bool {
    if cache.is_null() {
        return false;
    }
    (*cache).is_possibly_text_editing(read_bytes(text_ptr, text_len))
}

unsafe fn mix_text_style_view(view: &SkiaRsParaTextStyleView, mut hash: u32) -> u32 {
    let effective_height = if view.height_override {
        view.height
    } else {
        0.0
    };
    hash = mix_hash(hash, good_hash_u32(relax(view.letter_spacing) as u32));
    hash = mix_hash(hash, good_hash_u32(relax(view.word_spacing) as u32));
    hash = mix_hash(hash, good_hash_bytes(read_bytes(view.locale_ptr, view.locale_len)));
    hash = mix_hash(hash, good_hash_u32(relax(effective_height) as u32));
    hash = mix_hash(hash, good_hash_u32(view.half_leading as u32));
    hash = mix_hash(hash, good_hash_u32(relax(view.baseline_shift) as u32));
    for ff in read_slice(view.families_ptr, view.families_len) {
        hash = mix_hash(hash, good_hash_bytes(read_bytes(ff.ptr, ff.len)));
    }
    for feat in read_slice(view.features_ptr, view.features_len) {
        hash = mix_hash(hash, good_hash_u32(feat.value as u32));
        hash = mix_hash(
            hash,
            good_hash_bytes(read_bytes(feat.name_ptr, feat.name_len)),
        );
    }
    let fa_hash = if view.font_args.has_args {
        with_font_args_slices(&view.font_args, |ci, c, pi, o| {
            hash_font_args_u32(ci, c, pi, o)
        })
    } else {
        0
    };
    hash = mix_hash(hash, fa_hash);
    hash = mix_hash(hash, good_hash_font_style(FontStyle::from(view.font_style)));
    hash = mix_hash(hash, good_hash_u32(relax(view.font_size) as u32));
    hash = mix_hash(hash, good_hash_u32(view.edging as u32));
    hash = mix_hash(hash, good_hash_u32(view.hinting as u32));
    hash = mix_hash(hash, good_hash_u32(view.subpixel as u32));
    hash
}

unsafe fn hash_cache_key_view(view: &SkiaRsParaCacheKeyView) -> u32 {
    let mut hash: u32 = 0;
    for ph in read_slice(view.placeholders_ptr, view.placeholders_len) {
        if ph.range_end.saturating_sub(ph.range_start) == 0 {
            continue;
        }
        hash = mix_hash(hash, good_hash_range(ph.range_start, ph.range_end));
        hash = mix_text_style_view(&ph.text_style, hash);
        hash = mix_hash(hash, good_hash_u32(relax(ph.style.height) as u32));
        hash = mix_hash(hash, good_hash_u32(relax(ph.style.width) as u32));
        hash = mix_hash(hash, good_hash_u32(ph.style.alignment as u32));
        hash = mix_hash(hash, good_hash_u32(ph.style.baseline as u32));
        if ph.style.alignment == PLACEHOLDER_ALIGNMENT_BASELINE {
            hash = mix_hash(hash, good_hash_u32(relax(ph.style.baseline_offset) as u32));
        }
    }
    for ts in read_slice(view.blocks_ptr, view.blocks_len) {
        if ts.style.is_placeholder {
            continue;
        }
        hash = mix_text_style_view(&ts.style, hash);
        hash = mix_hash(hash, good_hash_range(ts.range_start, ts.range_end));
    }
    hash = mix_hash(hash, good_hash_u32(view.text_direction as u32));
    hash = mix_hash(
        hash,
        good_hash_u32(if view.replace_tab_characters { 1 } else { 0 }),
    );
    hash = mix_hash(
        hash,
        good_hash_u32(if view.fake_missing_font_styles { 1 } else { 0 }),
    );
    hash = mix_hash(
        hash,
        good_hash_u32(if view.letter_spacing_by_css_spec { 1 } else { 0 }),
    );
    if view.strut_style.enabled {
        let s = &view.strut_style;
        hash = mix_hash(hash, good_hash_u32(relax(s.height) as u32));
        hash = mix_hash(hash, good_hash_u32(relax(s.leading) as u32));
        hash = mix_hash(hash, good_hash_u32(relax(s.font_size) as u32));
        hash = mix_hash(hash, good_hash_u32(s.height_override as u32));
        hash = mix_hash(hash, good_hash_font_style(FontStyle::from(s.font_style)));
        hash = mix_hash(hash, good_hash_u32(s.force_height as u32));
        hash = mix_hash(hash, good_hash_u32(s.half_leading as u32));
        for ff in read_slice(s.families_ptr, s.families_len) {
            hash = mix_hash(hash, good_hash_bytes(read_bytes(ff.ptr, ff.len)));
        }
    }
    hash = mix_hash(hash, good_hash_bytes(read_bytes(view.text_ptr, view.text_len)));
    hash
}

unsafe fn text_style_view_eq_by_fonts(
    view: &SkiaRsParaTextStyleView,
    owned: &CacheTextStyleKey,
) -> bool {
    if view.is_placeholder || owned.is_placeholder {
        return false;
    }
    let f = &owned.font_fields;
    let eff_height = if view.height_override {
        view.height
    } else {
        0.0
    };
    if FontStyle::from(view.font_style) != f.font_style
        || !nearly_equal(view.font_size, f.font_size, SCALAR_NEARLY_ZERO)
        || !nearly_equal(eff_height, f.effective_height, SCALAR_NEARLY_ZERO)
        || view.half_leading != f.half_leading
        || !nearly_equal(view.baseline_shift, f.baseline_shift, SCALAR_NEARLY_ZERO)
        || view.edging != f.edging
        || view.hinting != f.hinting
        || view.subpixel != f.subpixel
        || read_bytes(view.locale_ptr, view.locale_len) != f.locale.as_slice()
        || !nearly_equal(view.letter_spacing, owned.letter_spacing, SCALAR_NEARLY_ZERO)
        || !nearly_equal(view.word_spacing, owned.word_spacing, SCALAR_NEARLY_ZERO)
    {
        return false;
    }
    let fams = read_slice(view.families_ptr, view.families_len);
    if fams.len() != f.font_families.len()
        || !fams
            .iter()
            .zip(f.font_families.iter())
            .all(|(a, b)| read_bytes(a.ptr, a.len) == b.as_slice())
    {
        return false;
    }
    let feats = read_slice(view.features_ptr, view.features_len);
    if feats.len() != owned.font_features.len()
        || !feats
            .iter()
            .zip(owned.font_features.iter())
            .all(|(a, b)| a.value == b.value && read_bytes(a.name_ptr, a.name_len) == b.name.as_slice())
    {
        return false;
    }
    match (view.font_args.has_args, &f.font_arguments) {
        (false, None) => true,
        (true, Some(oa)) => with_font_args_slices(&view.font_args, |ci, c, pi, o| {
            font_args_eq_slices(
                ci,
                c,
                pi,
                o,
                oa.collection_index,
                &oa.coordinates,
                oa.palette_index,
                &oa.palette_overrides,
            )
        }),
        _ => false,
    }
}

unsafe fn strut_view_eq(view: &SkiaRsParaStrutStyleView, owned: &StrutStyle) -> bool {
    if view.enabled != owned.enabled
        || view.height_override != owned.height_override
        || view.force_height != owned.force_height
        || view.half_leading != owned.half_leading
        || !nearly_equal(view.font_size, owned.font_size, SCALAR_NEARLY_ZERO)
        || !nearly_equal(view.height, owned.height, SCALAR_NEARLY_ZERO)
        || !nearly_equal(view.leading, owned.leading, SCALAR_NEARLY_ZERO)
        || FontStyle::from(view.font_style) != owned.font_style
    {
        return false;
    }
    let fams = read_slice(view.families_ptr, view.families_len);
    fams.len() == owned.font_families.len()
        && fams
            .iter()
            .zip(owned.font_families.iter())
            .all(|(a, b)| read_bytes(a.ptr, a.len) == b.as_slice())
}

unsafe fn cache_key_view_eq(view: &SkiaRsParaCacheKeyView, owned: &ParagraphCacheKey) -> bool {
    let text = read_bytes(view.text_ptr, view.text_len);
    if text.len() != owned.text.len()
        || view.placeholders_len != owned.placeholders.len()
        || text != owned.text.as_slice()
        || view.blocks_len != owned.text_styles.len()
        || view.text_direction != owned.text_direction
        || view.replace_tab_characters != owned.replace_tab_characters
        || view.fake_missing_font_styles != owned.fake_missing_font_styles
        || view.letter_spacing_by_css_spec != owned.letter_spacing_by_css_spec
        || !strut_view_eq(&view.strut_style, &owned.strut_style)
    {
        return false;
    }
    let blocks = read_slice(view.blocks_ptr, view.blocks_len);
    for (tsa, tsb) in blocks.iter().zip(owned.text_styles.iter()) {
        if tsa.style.is_placeholder {
            continue;
        }
        if !text_style_view_eq_by_fonts(&tsa.style, &tsb.style) {
            return false;
        }
        if tsa.range_end.wrapping_sub(tsa.range_start)
            != tsb.range_end.wrapping_sub(tsb.range_start)
            || tsa.range_start != tsb.range_start
        {
            return false;
        }
    }
    let phs = read_slice(view.placeholders_ptr, view.placeholders_len);
    for (tsa, tsb) in phs.iter().zip(owned.placeholders.iter()) {
        let wa = tsa.range_end.wrapping_sub(tsa.range_start);
        let wb = tsb.range_end.wrapping_sub(tsb.range_start);
        if wa == 0 && wb == 0 {
            continue;
        }
        if !PlaceholderStyle::from(tsa.style).equals(&tsb.style)
            || !text_style_view_eq_by_fonts(&tsa.text_style, &tsb.text_style)
            || wa != wb
            || tsa.range_start != tsb.range_start
        {
            return false;
        }
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_find(
    cache: *mut ParagraphCacheCore,
    key_view: *const SkiaRsParaCacheKeyView,
    out_handle: *mut u64,
) -> bool {
    if cache.is_null() || key_view.is_null() || out_handle.is_null() {
        return false;
    }
    let kv = &*key_view;
    let hash = hash_cache_key_view(kv);
    match (*cache).find_by(hash, |owned| cache_key_view_eq(kv, owned)) {
        Some(h) => {
            *out_handle = h;
            true
        }
        None => false,
    }
}

/// Returns: 0 = Disabled, 1 = AlreadyCached, 2 = PossiblyTextEditing, 3 = ShouldInsert.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_prepare_update(
    cache: *mut ParagraphCacheCore,
    key_view: *const SkiaRsParaCacheKeyView,
) -> u8 {
    if cache.is_null() || key_view.is_null() {
        return 0;
    }
    let kv = &*key_view;
    let hash = hash_cache_key_view(kv);
    let text = read_bytes(kv.text_ptr, kv.text_len);
    match (*cache).prepare_update_by(hash, text, |owned| cache_key_view_eq(kv, owned)) {
        CacheUpdateDecision::Disabled => 0,
        CacheUpdateDecision::AlreadyCached => 1,
        CacheUpdateDecision::PossiblyTextEditing => 2,
        CacheUpdateDecision::ShouldInsert => 3,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_cache_insert(
    cache: *mut ParagraphCacheCore,
    key_view: *const SkiaRsParaCacheKeyView,
    handle: u64,
    out_has_evicted: *mut bool,
    out_evicted: *mut u64,
) {
    if cache.is_null() || key_view.is_null() {
        return;
    }
    let key = read_cache_key(&*key_view);
    let evicted = (*cache).insert(key, handle);
    if !out_has_evicted.is_null() {
        *out_has_evicted = evicted.is_some();
    }
    if !out_evicted.is_null() {
        *out_evicted = evicted.unwrap_or(0);
    }
}

// ============================================================================
// OneLineShaper FFI
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaEmojiCallbacks {
    pub ctx: *mut c_void,
    pub is_emoji: extern "C" fn(*mut c_void, i32) -> bool,
    pub is_emoji_component: extern "C" fn(*mut c_void, i32) -> bool,
    pub is_regional_indicator: extern "C" fn(*mut c_void, i32) -> bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_get_emoji_sequence_start(
    bytes_ptr: *const u8,
    bytes_len: usize,
    cbs: SkiaRsParaEmojiCallbacks,
    out_consumed: *mut usize,
) -> i32 {
    let bytes = read_bytes(bytes_ptr, bytes_len);
    let ctx = cbs.ctx;
    match get_emoji_sequence_start(
        bytes,
        |cp| (cbs.is_emoji)(ctx, cp),
        |cp| (cbs.is_emoji_component)(ctx, cp),
        |cp| (cbs.is_regional_indicator)(ctx, cp),
    ) {
        Some((cp, consumed)) => {
            if !out_consumed.is_null() {
                *out_consumed = consumed;
            }
            cp
        }
        None => {
            if !out_consumed.is_null() {
                *out_consumed = 0;
            }
            -1
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaRunShapingView {
    pub current_text_start: usize,
    pub run_text_start: usize,
    pub run_text_end: usize,
    pub left_to_right: bool,
    pub glyphs_ptr: *const u16,
    pub glyphs_len: usize,
    pub cluster_indexes_ptr: *const u32,
    pub cluster_indexes_len: usize,
    pub code_unit_props_ptr: *const u32,
    pub code_unit_props_len: usize,
}

unsafe fn to_run_view<'a>(v: &'a SkiaRsParaRunShapingView) -> RunShapingView<'a> {
    RunShapingView {
        current_text_start: v.current_text_start,
        run_text_range: IndexRange::new(v.run_text_start, v.run_text_end),
        left_to_right: v.left_to_right,
        glyphs: read_slice(v.glyphs_ptr, v.glyphs_len),
        cluster_indexes: read_slice(v.cluster_indexes_ptr, v.cluster_indexes_len),
        code_unit_properties: read_slice(v.code_unit_props_ptr, v.code_unit_props_len),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_normalize_text_range(
    view: *const SkiaRsParaRunShapingView,
    glyph_range: SkiaRsParaRange,
) -> SkiaRsParaRange {
    if view.is_null() {
        return SkiaRsParaRange { start: 0, end: 0 };
    }
    let rv = to_run_view(&*view);
    rv.normalize_text_range(glyph_range.into()).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_clustered_text(
    view: *const SkiaRsParaRunShapingView,
    glyphs_io: *mut SkiaRsParaRange,
) -> SkiaRsParaRange {
    if view.is_null() || glyphs_io.is_null() {
        return SkiaRsParaRange { start: 0, end: 0 };
    }
    let rv = to_run_view(&*view);
    let mut g: IndexRange = (*glyphs_io).into();
    let text = rv.clustered_text(&mut g);
    *glyphs_io = g.into();
    text.into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_sort_out_glyphs_cb(
    view: *const SkiaRsParaRunShapingView,
    emit_cb: extern "C" fn(*mut c_void, usize, usize),
    emit_ctx: *mut c_void,
) {
    if view.is_null() {
        return;
    }
    let rv = to_run_view(&*view);
    rv.sort_out_glyphs_cb(|r| emit_cb(emit_ctx, r.start, r.end));
}

/// Returns: 0 = PushNew, 1 = ExtendLastEnd, 2 = Ignore, 3 = UnionLast.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_merge_or_append_unresolved(
    view: *const SkiaRsParaRunShapingView,
    glyph_range: SkiaRsParaRange,
    current_run_index: usize,
    last_has_same_run: bool,
    last_text: SkiaRsParaRange,
    last_glyphs: SkiaRsParaRange,
    out_text: *mut SkiaRsParaRange,
    out_glyphs: *mut SkiaRsParaRange,
) -> u8 {
    if view.is_null() {
        return 2;
    }
    let rv = to_run_view(&*view);
    match merge_or_append_unresolved(
        &rv,
        glyph_range.into(),
        current_run_index,
        last_has_same_run,
        last_text.into(),
        last_glyphs.into(),
    ) {
        UnresolvedMergeAction::PushNew { text, glyphs } => {
            if !out_text.is_null() {
                *out_text = text.into();
            }
            if !out_glyphs.is_null() {
                *out_glyphs = glyphs.into();
            }
            0
        }
        UnresolvedMergeAction::ExtendLastEnd {
            new_text_end,
            new_glyphs_end,
        } => {
            if !out_text.is_null() {
                *out_text = SkiaRsParaRange {
                    start: last_text.start,
                    end: new_text_end,
                };
            }
            if !out_glyphs.is_null() {
                *out_glyphs = SkiaRsParaRange {
                    start: last_glyphs.start,
                    end: new_glyphs_end,
                };
            }
            1
        }
        UnresolvedMergeAction::Ignore => 2,
        UnresolvedMergeAction::UnionLast {
            new_text,
            new_glyphs,
        } => {
            if !out_text.is_null() {
                *out_text = new_text.into();
            }
            if !out_glyphs.is_null() {
                *out_glyphs = new_glyphs.into();
            }
            3
        }
    }
}

/// Returns: 0 = AddFullyResolved, 1 = PreserveFrontRun, 2 = FillGaps.
#[no_mangle]
pub extern "C" fn skia_rs_para_core_ols_commit_decision(
    old_unresolved_count: usize,
    new_unresolved_count: usize,
    run_text_range: SkiaRsParaRange,
    has_last: bool,
    last_unresolved_text: SkiaRsParaRange,
) -> u8 {
    let last = if has_last {
        Some(last_unresolved_text.into())
    } else {
        None
    };
    match commit_buffer_decision(
        old_unresolved_count,
        new_unresolved_count,
        run_text_range.into(),
        last,
    ) {
        CommitBufferAction::AddFullyResolved => 0,
        CommitBufferAction::PreserveFrontRun => 1,
        CommitBufferAction::FillGaps => 2,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaUnresolvedPair {
    pub text: SkiaRsParaRange,
    pub glyphs: SkiaRsParaRange,
}

#[repr(C)]
pub struct SkiaRsParaFillGapsOut {
    pub updated_texts_ptr: *mut SkiaRsParaRange,
    pub updated_texts_len: usize,
    pub updated_texts_cap: usize,
    pub resolved_ptr: *mut SkiaRsParaUnresolvedPair,
    pub resolved_len: usize,
    pub resolved_cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_fill_gaps(
    run_text_range: SkiaRsParaRange,
    run_size: usize,
    left_to_right: bool,
    pairs_ptr: *const SkiaRsParaUnresolvedPair,
    pairs_len: usize,
    out: *mut SkiaRsParaFillGapsOut,
) {
    if out.is_null() {
        return;
    }
    let pairs: Vec<(IndexRange, IndexRange)> = read_slice(pairs_ptr, pairs_len)
        .iter()
        .map(|p| (p.text.into(), p.glyphs.into()))
        .collect();
    let res = fill_gaps(run_text_range.into(), run_size, left_to_right, &pairs);
    let mut updated: Vec<SkiaRsParaRange> = res
        .updated_unresolved_texts
        .into_iter()
        .map(SkiaRsParaRange::from)
        .collect();
    let mut resolved: Vec<SkiaRsParaUnresolvedPair> = res
        .resolved_pieces
        .into_iter()
        .map(|ResolvedPiece { text, glyphs }| SkiaRsParaUnresolvedPair {
            text: text.into(),
            glyphs: glyphs.into(),
        })
        .collect();
    *out = SkiaRsParaFillGapsOut {
        updated_texts_ptr: updated.as_mut_ptr(),
        updated_texts_len: updated.len(),
        updated_texts_cap: updated.capacity(),
        resolved_ptr: resolved.as_mut_ptr(),
        resolved_len: resolved.len(),
        resolved_cap: resolved.capacity(),
    };
    std::mem::forget(updated);
    std::mem::forget(resolved);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_free_fill_gaps(out: SkiaRsParaFillGapsOut) {
    if !out.updated_texts_ptr.is_null() && out.updated_texts_cap > 0 {
        drop(Vec::from_raw_parts(
            out.updated_texts_ptr,
            out.updated_texts_len,
            out.updated_texts_cap,
        ));
    }
    if !out.resolved_ptr.is_null() && out.resolved_cap > 0 {
        drop(Vec::from_raw_parts(
            out.resolved_ptr,
            out.resolved_len,
            out.resolved_cap,
        ));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaFinishBlockIn {
    pub has_run: bool,
    pub run_size: usize,
    pub text: SkiaRsParaRange,
    pub glyphs: SkiaRsParaRange,
    pub source_index: usize,
    pub from_unresolved: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaFinishItemOut {
    pub source_index: usize,
    pub from_unresolved: bool,
    pub text: SkiaRsParaRange,
    pub glyphs: SkiaRsParaRange,
    pub is_fully_resolved: bool,
    pub has_run: bool,
}

#[repr(C)]
pub struct SkiaRsParaFinishPlanOut {
    pub added_unresolved_glyphs: usize,
    pub unresolved_ranges: SkiaRsParaRanges,
    pub items_ptr: *mut SkiaRsParaFinishItemOut,
    pub items_len: usize,
    pub items_cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_plan_finish(
    block_text_start: usize,
    resolved_ptr: *const SkiaRsParaFinishBlockIn,
    resolved_len: usize,
    unresolved_ptr: *const SkiaRsParaFinishBlockIn,
    unresolved_len: usize,
    out: *mut SkiaRsParaFinishPlanOut,
) {
    if out.is_null() {
        return;
    }
    let to_meta = |b: &SkiaRsParaFinishBlockIn| FinishBlockMeta {
        has_run: b.has_run,
        run_size: b.run_size,
        text: b.text.into(),
        glyphs: b.glyphs.into(),
        source_index: b.source_index,
        from_unresolved: b.from_unresolved,
    };
    let res_in: Vec<FinishBlockMeta> = read_slice(resolved_ptr, resolved_len)
        .iter()
        .map(to_meta)
        .collect();
    let unres_in: Vec<FinishBlockMeta> = read_slice(unresolved_ptr, unresolved_len)
        .iter()
        .map(to_meta)
        .collect();

    let plan = plan_finish(block_text_start, &res_in, &unres_in);
    let unres_ranges: Vec<SkiaRsParaRange> = plan
        .unresolved_codepoint_ranges
        .into_iter()
        .map(SkiaRsParaRange::from)
        .collect();
    let mut items: Vec<SkiaRsParaFinishItemOut> = plan
        .sorted_items
        .into_iter()
        .map(|it| SkiaRsParaFinishItemOut {
            source_index: it.source_index,
            from_unresolved: it.from_unresolved,
            text: it.text.into(),
            glyphs: it.glyphs.into(),
            is_fully_resolved: it.is_fully_resolved,
            has_run: it.has_run,
        })
        .collect();

    *out = SkiaRsParaFinishPlanOut {
        added_unresolved_glyphs: plan.added_unresolved_glyphs,
        unresolved_ranges: vec_into_ranges(unres_ranges),
        items_ptr: items.as_mut_ptr(),
        items_len: items.len(),
        items_cap: items.capacity(),
    };
    std::mem::forget(items);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_free_finish_plan(out: SkiaRsParaFinishPlanOut) {
    skia_rs_para_core_free_ranges(out.unresolved_ranges);
    if !out.items_ptr.is_null() && out.items_cap > 0 {
        drop(Vec::from_raw_parts(
            out.items_ptr,
            out.items_len,
            out.items_cap,
        ));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_compute_fake_font_style(
    fake_missing_font_styles: bool,
    wanted: SkiaRsParaFontStyle,
    actual: SkiaRsParaFontStyle,
    out_fake_bold: *mut bool,
    out_skew_x: *mut f32,
) {
    let (bold, skew) = compute_fake_font_style(
        fake_missing_font_styles,
        FontStyle::from(wanted),
        FontStyle::from(actual),
    );
    if !out_fake_bold.is_null() {
        *out_fake_bold = bold;
    }
    if !out_skew_x.is_null() {
        *out_skew_x = skew;
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaShaperFeature {
    pub tag: u32,
    pub value: u32,
    pub start: usize,
    pub end: usize,
}

#[repr(C)]
pub struct SkiaRsParaShaperFeatures {
    pub ptr: *mut SkiaRsParaShaperFeature,
    pub len: usize,
    pub cap: usize,
}

fn vec_into_features(mut v: Vec<SkiaRsParaShaperFeature>) -> SkiaRsParaShaperFeatures {
    let out = SkiaRsParaShaperFeatures {
        ptr: v.as_mut_ptr(),
        len: v.len(),
        cap: v.capacity(),
    };
    std::mem::forget(v);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_free_features(f: SkiaRsParaShaperFeatures) {
    if !f.ptr.is_null() && f.cap > 0 {
        drop(Vec::from_raw_parts(f.ptr, f.len, f.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_build_block_features(
    block_range: SkiaRsParaRange,
    feats_ptr: *const SkiaRsParaFontFeatureView,
    feats_len: usize,
    letter_spacing: f32,
    out: *mut SkiaRsParaShaperFeatures,
) {
    if out.is_null() {
        return;
    }
    let views = read_slice(feats_ptr, feats_len);
    let pairs: Vec<(&[u8], i32)> = views
        .iter()
        .map(|f| (read_bytes(f.name_ptr, f.name_len), f.value))
        .collect();
    let mut built = Vec::new();
    append_block_features(&mut built, block_range.into(), &pairs, letter_spacing);
    let ffi_feats: Vec<SkiaRsParaShaperFeature> = built
        .into_iter()
        .map(|f| SkiaRsParaShaperFeature {
            tag: f.tag,
            value: f.value,
            start: f.start,
            end: f.end,
        })
        .collect();
    *out = vec_into_features(ffi_feats);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_adjust_features(
    feats_ptr: *const SkiaRsParaShaperFeature,
    feats_len: usize,
    unresolved_range: SkiaRsParaRange,
    out: *mut SkiaRsParaShaperFeatures,
) {
    if out.is_null() {
        return;
    }
    let input: Vec<ShaperFeature> = read_slice(feats_ptr, feats_len)
        .iter()
        .map(|f| ShaperFeature {
            tag: f.tag,
            value: f.value,
            start: f.start,
            end: f.end,
        })
        .collect();
    let adjusted: Vec<SkiaRsParaShaperFeature> =
        adjust_features_for_range(&input, unresolved_range.into())
            .into_iter()
            .map(|f| SkiaRsParaShaperFeature {
                tag: f.tag,
                value: f.value,
                start: f.start,
                end: f.end,
            })
            .collect();
    *out = vec_into_features(adjusted);
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaBidiRegion {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkiaRsParaPlaceholderRegion {
    pub text_before: SkiaRsParaRange,
    pub range: SkiaRsParaRange,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_plan_shaping_regions_cb(
    ph_ptr: *const SkiaRsParaPlaceholderRegion,
    ph_len: usize,
    bidi_ptr: *const SkiaRsParaBidiRegion,
    bidi_len: usize,
    emit_cb: extern "C" fn(*mut c_void, bool, usize, usize, u8),
    emit_ctx: *mut c_void,
) {
    let raw_ph = read_slice(ph_ptr, ph_len);
    let raw_bidi = read_slice(bidi_ptr, bidi_len);
    let emit = |s: ShapingRegionStep| match s {
        ShapingRegionStep::TextRegion {
            start,
            end,
            bidi_level,
        } => emit_cb(emit_ctx, false, start, end, bidi_level),
        ShapingRegionStep::Placeholder {
            placeholder_index,
            bidi_level,
        } => emit_cb(emit_ctx, true, placeholder_index, 0, bidi_level),
    };
    if raw_ph.len() <= 8 && raw_bidi.len() <= 8 {
        let mut ph_stack = [PlaceholderRegionInput {
            text_before: IndexRange::default(),
            range: IndexRange::default(),
        }; 8];
        for (i, p) in raw_ph.iter().enumerate() {
            ph_stack[i] = PlaceholderRegionInput {
                text_before: p.text_before.into(),
                range: p.range.into(),
            };
        }
        let mut bidi_stack = [BidiRegionInput {
            start: 0,
            end: 0,
            level: 0,
        }; 8];
        for (i, b) in raw_bidi.iter().enumerate() {
            bidi_stack[i] = BidiRegionInput {
                start: b.start,
                end: b.end,
                level: b.level,
            };
        }
        plan_shaping_regions_cb(
            &ph_stack[..raw_ph.len()],
            &bidi_stack[..raw_bidi.len()],
            emit,
        );
    } else {
        let phs: Vec<PlaceholderRegionInput> = raw_ph
            .iter()
            .map(|p| PlaceholderRegionInput {
                text_before: p.text_before.into(),
                range: p.range.into(),
            })
            .collect();
        let bidis: Vec<BidiRegionInput> = raw_bidi
            .iter()
            .map(|b| BidiRegionInput {
                start: b.start,
                end: b.end,
                level: b.level,
            })
            .collect();
        plan_shaping_regions_cb(&phs, &bidis, emit);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_para_core_ols_scanner_new() -> *mut FallbackBlockScanner {
    Box::into_raw(Box::new(FallbackBlockScanner::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_scanner_free(s: *mut FallbackBlockScanner) {
    if !s.is_null() {
        drop(Box::from_raw(s));
    }
}

/// Returns: 0 = Exhausted, 1 = Codepoint, 2 = Emoji.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_scanner_next(
    scanner: *mut FallbackBlockScanner,
    bytes_ptr: *const u8,
    bytes_len: usize,
    cbs: SkiaRsParaEmojiCallbacks,
    out_cp: *mut i32,
) -> u8 {
    if scanner.is_null() {
        return 0;
    }
    let bytes = read_bytes(bytes_ptr, bytes_len);
    let ctx = cbs.ctx;
    match (*scanner).next_candidate(
        bytes,
        |cp| (cbs.is_emoji)(ctx, cp),
        |cp| (cbs.is_emoji_component)(ctx, cp),
        |cp| (cbs.is_regional_indicator)(ctx, cp),
    ) {
        FallbackCandidate::Exhausted => 0,
        FallbackCandidate::Codepoint(cp) => {
            if !out_cp.is_null() {
                *out_cp = cp;
            }
            1
        }
        FallbackCandidate::Emoji(ep) => {
            if !out_cp.is_null() {
                *out_cp = ep;
            }
            2
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_para_core_ols_scanner_mark_typeface(
    scanner: *mut FallbackBlockScanner,
    typeface_id: u32,
) -> bool {
    if scanner.is_null() {
        return false;
    }
    (*scanner).mark_typeface_tried(typeface_id)
}

#[cfg(test)]
mod borrowed_cache_tests {
    use super::*;

    #[test]
    fn borrowed_cache_key_hash_and_eq_match_owned_exactly() {
        let fam_roboto = b"Roboto";
        let fam_slice = [SkiaRsParaSlice {
            ptr: fam_roboto.as_ptr(),
            len: fam_roboto.len(),
        }];
        let locale = b"en-US";
        let feat_name = b"liga";
        let feats = [SkiaRsParaFontFeatureView {
            name_ptr: feat_name.as_ptr(),
            name_len: feat_name.len(),
            value: 1,
        }];
        let coords = [SkiaRsParaVariationCoord {
            axis: u32::from_be_bytes(*b"wght"),
            value: f32::NAN,
        }];
        let font_args = SkiaRsParaFontArgsView {
            has_args: true,
            collection_index: 0,
            coords_ptr: coords.as_ptr(),
            coords_len: coords.len(),
            palette_index: 0,
            overrides_ptr: std::ptr::null(),
            overrides_len: 0,
        };
        let ts_view = SkiaRsParaTextStyleView {
            is_placeholder: false,
            color: 0xFF00_0000,
            decoration: SkiaRsParaDecoration {
                dec_type: 0,
                mode: 0,
                color: 0,
                style: 0,
                thickness_multiplier: 1.0,
            },
            font_style: SkiaRsParaFontStyle {
                weight: 400,
                width: 5,
                slant: 0,
            },
            families_ptr: fam_slice.as_ptr(),
            families_len: fam_slice.len(),
            letter_spacing: 0.5,
            word_spacing: 1.0,
            height: 1.2,
            height_override: true,
            half_leading: false,
            baseline_shift: 0.0,
            font_size: 16.0,
            edging: 1,
            hinting: 2,
            subpixel: true,
            locale_ptr: locale.as_ptr(),
            locale_len: locale.len(),
            has_foreground: false,
            has_background: false,
            shadows_ptr: std::ptr::null(),
            shadows_len: 0,
            features_ptr: feats.as_ptr(),
            features_len: feats.len(),
            font_args,
        };
        let blocks = [SkiaRsParaCacheBlockView {
            range_start: 0,
            range_end: 11,
            style: ts_view,
        }];
        let phs = [SkiaRsParaCachePlaceholderView {
            range_start: 5,
            range_end: 6,
            style: SkiaRsParaPlaceholderStyle {
                width: 20.0,
                height: 14.0,
                alignment: 0,
                baseline: 0,
                baseline_offset: 2.0,
            },
            text_style: ts_view,
        }];
        let strut = SkiaRsParaStrutStyleView {
            families_ptr: fam_slice.as_ptr(),
            families_len: fam_slice.len(),
            font_style: SkiaRsParaFontStyle {
                weight: 400,
                width: 5,
                slant: 0,
            },
            font_size: 14.0,
            height: 1.1,
            leading: f32::NAN,
            force_height: false,
            enabled: true,
            height_override: true,
            half_leading: false,
        };
        let text = b"Hello world";
        let view = SkiaRsParaCacheKeyView {
            text_ptr: text.as_ptr(),
            text_len: text.len(),
            placeholders_ptr: phs.as_ptr(),
            placeholders_len: phs.len(),
            blocks_ptr: blocks.as_ptr(),
            blocks_len: blocks.len(),
            text_direction: 1,
            replace_tab_characters: false,
            fake_missing_font_styles: true,
            letter_spacing_by_css_spec: false,
            strut_style: strut,
        };

        unsafe {
            let owned = read_cache_key(&view);
            assert_eq!(hash_cache_key_view(&view), owned.hash);
            assert!(cache_key_view_eq(&view, &owned));

            let mut cache = ParagraphCacheCore::new();
            assert_eq!(skia_rs_para_core_cache_prepare_update(&mut cache, &view), 3);
            let mut has_evicted = false;
            let mut evicted = 0u64;
            skia_rs_para_core_cache_insert(&mut cache, &view, 0xCAFE, &mut has_evicted, &mut evicted);
            assert!(!has_evicted);

            let mut found = 0u64;
            assert!(skia_rs_para_core_cache_find(&mut cache, &view, &mut found));
            assert_eq!(found, 0xCAFE);
            assert_eq!(skia_rs_para_core_cache_prepare_update(&mut cache, &view), 1);
        }
    }
}
