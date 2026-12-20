//! FFI exports for `skia-rs-raster` (Layer 3.3).

use std::slice;

use skia_rs_color::blend_mode::BlendMode;
use skia_rs_color::image_info::{AlphaType, ColorType};
use skia_rs_geometry::rect::{IRect, Rect};
use skia_rs_raster::{
    blit_mask, blit_row,
    blitter::{self, AntiRectDispatch, BwMaskRowParams, ClipAntiSpanPlan, FatAntiRectParams},
    blitter_a8::{self, A8BlendOp},
    blitter_argb32, memset,
    raster_pipeline::{self, ConstantColorClassification, MaskPlaneAddress},
};

#[inline]
fn opt_blend_mode(has: bool, val: i32) -> Option<BlendMode> {
    if has {
        BlendMode::from_i32(val)
    } else {
        None
    }
}

#[inline]
unsafe fn for_each_row<T>(
    dst: *mut T,
    dst_rb: usize,
    width: i32,
    height: i32,
    mut f: impl FnMut(&mut [T]),
) {
    if width <= 0 || height <= 0 || dst.is_null() {
        return;
    }
    let w = width as usize;
    let mut row = dst as *mut u8;
    for _ in 0..height {
        f(slice::from_raw_parts_mut(row as *mut T, w));
        row = row.add(dst_rb);
    }
}

#[inline]
unsafe fn for_each_row_pair<D, S>(
    dst: *mut D,
    dst_rb: usize,
    src: *const S,
    src_rb: usize,
    width: i32,
    height: i32,
    mut f: impl FnMut(&mut [D], &[S]),
) {
    if width <= 0 || height <= 0 || dst.is_null() || src.is_null() {
        return;
    }
    let w = width as usize;
    let mut dst_row = dst as *mut u8;
    let mut src_row = src as *const u8;
    for _ in 0..height {
        f(
            slice::from_raw_parts_mut(dst_row as *mut D, w),
            slice::from_raw_parts(src_row as *const S, w),
        );
        dst_row = dst_row.add(dst_rb);
        src_row = src_row.add(src_rb);
    }
}

#[inline]
unsafe fn walk_anti_runs<T>(
    mut dst: *mut T,
    mut aa: *const u8,
    mut runs: *const i16,
    mut f: impl FnMut(&mut [T], u8),
) {
    if dst.is_null() || aa.is_null() || runs.is_null() {
        return;
    }
    loop {
        let count = *runs;
        if count <= 0 {
            return;
        }
        let n = count as usize;
        f(slice::from_raw_parts_mut(dst, n), *aa);
        runs = runs.add(n);
        aa = aa.add(n);
        dst = dst.add(n);
    }
}

// ============================================================================
// SkMemset_opts.cpp
// ============================================================================

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx2() -> bool {
    std::is_x86_feature_detected!("avx2")
}

#[cfg(target_arch = "x86_64")]
#[inline]
fn has_avx512() -> bool {
    std::is_x86_feature_detected!("avx512f")
        && std::is_x86_feature_detected!("avx512bw")
        && std::is_x86_feature_detected!("avx512vl")
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_memset16(dst: *mut u16, value: u16, count: i32) {
    if count > 0 && !dst.is_null() {
        let row = slice::from_raw_parts_mut(dst, count as usize);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            memset::memset16_avx512(row, value);
            return;
        } else if has_avx2() {
            memset::memset16_avx2(row, value);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            memset::memset16_neon(row, value);
            return;
        }
        #[allow(unreachable_code)]
        memset::memset16(row, value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_memset32(dst: *mut u32, value: u32, count: i32) {
    if count > 0 && !dst.is_null() {
        let row = slice::from_raw_parts_mut(dst, count as usize);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            memset::memset32_avx512(row, value);
            return;
        } else if has_avx2() {
            memset::memset32_avx2(row, value);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            memset::memset32_neon(row, value);
            return;
        }
        #[allow(unreachable_code)]
        memset::memset32(row, value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_memset64(dst: *mut u64, value: u64, count: i32) {
    if count > 0 && !dst.is_null() {
        let row = slice::from_raw_parts_mut(dst, count as usize);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            memset::memset64_avx512(row, value);
            return;
        } else if has_avx2() {
            memset::memset64_avx2(row, value);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            memset::memset64_neon(row, value);
            return;
        }
        #[allow(unreachable_code)]
        memset::memset64(row, value);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rect_memset16(
    dst: *mut u16,
    value: u16,
    count: i32,
    row_bytes: usize,
    height: i32,
) {
    #[cfg(target_arch = "x86_64")]
    if has_avx512() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset16_avx512(row, value)
        });
        return;
    } else if has_avx2() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset16_avx2(row, value)
        });
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset16_neon(row, value)
        });
        return;
    }
    #[allow(unreachable_code)]
    for_each_row(dst, row_bytes, count, height, |row| {
        memset::memset16(row, value)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rect_memset32(
    dst: *mut u32,
    value: u32,
    count: i32,
    row_bytes: usize,
    height: i32,
) {
    #[cfg(target_arch = "x86_64")]
    if has_avx512() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset32_avx512(row, value)
        });
        return;
    } else if has_avx2() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset32_avx2(row, value)
        });
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset32_neon(row, value)
        });
        return;
    }
    #[allow(unreachable_code)]
    for_each_row(dst, row_bytes, count, height, |row| {
        memset::memset32(row, value)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rect_memset64(
    dst: *mut u64,
    value: u64,
    count: i32,
    row_bytes: usize,
    height: i32,
) {
    #[cfg(target_arch = "x86_64")]
    if has_avx512() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset64_avx512(row, value)
        });
        return;
    } else if has_avx2() {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset64_avx2(row, value)
        });
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        for_each_row(dst, row_bytes, count, height, |row| {
            memset::memset64_neon(row, value)
        });
        return;
    }
    #[allow(unreachable_code)]
    for_each_row(dst, row_bytes, count, height, |row| {
        memset::memset64(row, value)
    });
}

// ============================================================================
// SkBlitMask_opts.cpp
// ============================================================================

#[inline]
unsafe fn blit_mask_d32_a8_impl(
    dst: *mut u32,
    dst_rb: usize,
    mask: *const u8,
    mask_rb: usize,
    color: u32,
    w: i32,
    h: i32,
    is_bgra: bool,
) {
    let mode = blit_mask::blit_mask_mode(color, is_bgra);
    #[cfg(target_arch = "x86_64")]
    if has_avx512() {
        match mode {
            blit_mask::BlitMaskMode::Black => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_black_avx512(d, m);
                });
            }
            blit_mask::BlitMaskMode::Opaque(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_opaque_avx512(d, m, pmc);
                });
            }
            blit_mask::BlitMaskMode::General(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_general_avx512(d, m, pmc);
                });
            }
        }
        return;
    } else if has_avx2() {
        match mode {
            blit_mask::BlitMaskMode::Black => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_black_avx2(d, m);
                });
            }
            blit_mask::BlitMaskMode::Opaque(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_opaque_avx2(d, m, pmc);
                });
            }
            blit_mask::BlitMaskMode::General(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_general_avx2(d, m, pmc);
                });
            }
        }
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        match mode {
            blit_mask::BlitMaskMode::Black => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_black_neon(d, m);
                });
            }
            blit_mask::BlitMaskMode::Opaque(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_opaque_neon(d, m, pmc);
                });
            }
            blit_mask::BlitMaskMode::General(pmc) => {
                for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
                    blit_mask::blit_mask_d32_a8_row_general_neon(d, m, pmc);
                });
            }
        }
        return;
    }
    #[allow(unreachable_code)]
    for_each_row_pair(dst, dst_rb, mask, mask_rb, w, h, |d, m| {
        blit_mask::blit_mask_d32_a8_row(d, m, mode);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_mask_d32_a8_rgba(
    dst: *mut u32,
    dst_rb: usize,
    mask: *const u8,
    mask_rb: usize,
    color: u32,
    w: i32,
    h: i32,
) {
    blit_mask_d32_a8_impl(dst, dst_rb, mask, mask_rb, color, w, h, false);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_mask_d32_a8_bgra(
    dst: *mut u32,
    dst_rb: usize,
    mask: *const u8,
    mask_rb: usize,
    color: u32,
    w: i32,
    h: i32,
) {
    blit_mask_d32_a8_impl(dst, dst_rb, mask, mask_rb, color, w, h, true);
}

// ============================================================================
// SkBlitRow_opts.cpp & SkBlitRow_D32.cpp
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_row_color32(dst: *mut u32, count: i32, color: u32) {
    if count > 0 && !dst.is_null() {
        let row = slice::from_raw_parts_mut(dst, count as usize);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            blit_row::blit_row_color32_avx512(row, color);
            return;
        } else if has_avx2() {
            blit_row::blit_row_color32_avx2(row, color);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            blit_row::blit_row_color32_neon(row, color);
            return;
        }
        #[allow(unreachable_code)]
        blit_row::blit_row_color32(row, color);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_row_s32_opaque(
    dst: *mut u32,
    src: *const u32,
    count: i32,
    _alpha: u32,
) {
    if count > 0 && !dst.is_null() && !src.is_null() {
        let n = count as usize;
        blit_row::blit_row_s32_opaque(
            slice::from_raw_parts_mut(dst, n),
            slice::from_raw_parts(src, n),
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_row_s32_blend(
    dst: *mut u32,
    src: *const u32,
    count: i32,
    alpha: u32,
) {
    if count > 0 && !dst.is_null() && !src.is_null() {
        let n = count as usize;
        let d = slice::from_raw_parts_mut(dst, n);
        let s = slice::from_raw_parts(src, n);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            blit_row::blit_row_s32_blend_avx512(d, s, alpha);
            return;
        } else if has_avx2() {
            blit_row::blit_row_s32_blend_avx2(d, s, alpha);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            blit_row::blit_row_s32_blend_neon(d, s, alpha);
            return;
        }
        #[allow(unreachable_code)]
        blit_row::blit_row_s32_blend(d, s, alpha);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_row_s32a_opaque(
    dst: *mut u32,
    src: *const u32,
    count: i32,
    _alpha: u32,
) {
    if count > 0 && !dst.is_null() && !src.is_null() {
        let n = count as usize;
        let d = slice::from_raw_parts_mut(dst, n);
        let s = slice::from_raw_parts(src, n);
        #[cfg(target_arch = "x86_64")]
        if has_avx512() {
            blit_row::blit_row_s32a_opaque_avx512(d, s);
            return;
        } else if has_avx2() {
            blit_row::blit_row_s32a_opaque_avx2(d, s);
            return;
        }
        #[cfg(target_arch = "aarch64")]
        {
            blit_row::blit_row_s32a_opaque_neon(d, s);
            return;
        }
        #[allow(unreachable_code)]
        blit_row::blit_row_s32a_opaque(d, s);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blit_row_s32a_blend(
    dst: *mut u32,
    src: *const u32,
    count: i32,
    alpha: u32,
) {
    if count > 0 && !dst.is_null() && !src.is_null() {
        let n = count as usize;
        blit_row::blit_row_s32a_blend(
            slice::from_raw_parts_mut(dst, n),
            slice::from_raw_parts(src, n),
            alpha,
        );
    }
}

// ============================================================================
// SkBlitter_A8.cpp
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_choose_blitter(
    color_type: i32,
    has_shader: bool,
    has_color_filter: bool,
    has_clip_shader: bool,
    draw_coverage: bool,
    has_blend_mode: bool,
    blend_mode: i32,
) -> i32 {
    let Some(ct) = ColorType::from_i32(color_type) else {
        return 0;
    };
    blitter_a8::choose_a8_blitter(
        ct,
        has_shader,
        has_color_filter,
        has_clip_shader,
        draw_coverage,
        opt_blend_mode(has_blend_mode, blend_mode),
    ) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_coverage_blit_h(dst: *mut u8, width: i32) {
    if width > 0 && !dst.is_null() {
        blitter_a8::a8_coverage_blit_h(slice::from_raw_parts_mut(dst, width as usize));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_coverage_blit_anti_h(
    dst: *mut u8,
    aa: *const u8,
    runs: *const i16,
) {
    walk_anti_runs(dst, aa, runs, blitter_a8::a8_coverage_blit_anti_run);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_coverage_blit_v(
    dst: *mut u8,
    dst_rb: usize,
    height: i32,
    alpha: u8,
) {
    if alpha != 0 {
        for_each_row(dst, dst_rb, 1, height, |row| row[0] = alpha);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_coverage_blit_rect(
    dst: *mut u8,
    dst_rb: usize,
    width: i32,
    height: i32,
) {
    for_each_row(dst, dst_rb, width, height, blitter_a8::a8_coverage_blit_h);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_coverage_blit_mask_a8(
    dst: *mut u8,
    dst_rb: usize,
    mask: *const u8,
    mask_rb: usize,
    width: i32,
    height: i32,
) {
    for_each_row_pair(dst, dst_rb, mask, mask_rb, width, height, |d, m| {
        d.copy_from_slice(m)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_blit_h(dst: *mut u8, width: i32, src: u8, op_kind: i32) {
    if width > 0 && !dst.is_null() {
        if let Some(op) = A8BlendOp::from_i32(op_kind) {
            blitter_a8::a8_row_bw(slice::from_raw_parts_mut(dst, width as usize), src, op);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_blit_anti_h(
    dst: *mut u8,
    aa: *const u8,
    runs: *const i16,
    src: u8,
    op_kind: i32,
) {
    let Some(op) = A8BlendOp::from_i32(op_kind) else {
        return;
    };
    walk_anti_runs(dst, aa, runs, |row, alpha| {
        blitter_a8::a8_blit_anti_run(row, src, alpha, op);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_blit_v(
    dst: *mut u8,
    dst_rb: usize,
    height: i32,
    src: u8,
    aa: u8,
    op_kind: i32,
) {
    if aa == 0 {
        return;
    }
    let Some(op) = A8BlendOp::from_i32(op_kind) else {
        return;
    };
    if aa == 0xFF {
        for_each_row(dst, dst_rb, 1, height, |row| {
            row[0] = op.blend_one(src, row[0])
        });
    } else {
        for_each_row(dst, dst_rb, 1, height, |row| {
            blitter_a8::a8_row_aa(row, src, aa, op)
        });
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_blit_rect(
    dst: *mut u8,
    dst_rb: usize,
    width: i32,
    height: i32,
    src: u8,
    op_kind: i32,
) {
    let Some(op) = A8BlendOp::from_i32(op_kind) else {
        return;
    };
    for_each_row(dst, dst_rb, width, height, |row| {
        blitter_a8::a8_row_bw(row, src, op)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_a8_blit_mask_a8(
    dst: *mut u8,
    dst_rb: usize,
    mask: *const u8,
    mask_rb: usize,
    width: i32,
    height: i32,
    src: u8,
    op_kind: i32,
) {
    let Some(op) = A8BlendOp::from_i32(op_kind) else {
        return;
    };
    for_each_row_pair(dst, dst_rb, mask, mask_rb, width, height, |d, m| {
        blitter_a8::a8_blit_mask_row(d, m, src, op);
    });
}

// ============================================================================
// SkBlitter_ARGB32.cpp
// ============================================================================

#[inline]
fn argb32_blend_pixel(pm_color: u32, dst: u32, alpha: u32, mode: i32) -> u32 {
    match mode {
        0 => blitter_argb32::argb32_blend_pixel_aa(pm_color, dst, alpha),
        1 => blitter_argb32::argb32_opaque_blend_pixel_aa(pm_color, dst, alpha),
        2 => blitter_argb32::argb32_black_blend_pixel_aa(dst, alpha),
        _ => dst,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_anti_h(
    dst: *mut u32,
    aa: *const u8,
    runs: *const i16,
    pm_color: u32,
    mode: i32, // 0 = general, 1 = opaque, 2 = black
) {
    walk_anti_runs(dst, aa, runs, |row, alpha| match mode {
        0 => blitter_argb32::argb32_blit_anti_run(row, pm_color, alpha),
        1 => blitter_argb32::argb32_opaque_blit_anti_run(row, pm_color, alpha),
        2 => blitter_argb32::argb32_black_blit_anti_run(row, alpha),
        _ => {}
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_anti_h2(
    dst: *mut u32,
    pm_color: u32,
    a0: u32,
    a1: u32,
    mode: i32,
) {
    if !dst.is_null() {
        let s = slice::from_raw_parts_mut(dst, 2);
        s[0] = argb32_blend_pixel(pm_color, s[0], a0, mode);
        s[1] = argb32_blend_pixel(pm_color, s[1], a1, mode);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_anti_v2(
    dst: *mut u32,
    dst_rb: usize,
    pm_color: u32,
    a0: u32,
    a1: u32,
    mode: i32,
) {
    if !dst.is_null() {
        let row1 = (dst as *mut u8).add(dst_rb) as *mut u32;
        *dst = argb32_blend_pixel(pm_color, *dst, a0, mode);
        *row1 = argb32_blend_pixel(pm_color, *row1, a1, mode);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_v(
    dst: *mut u32,
    dst_rb: usize,
    height: i32,
    pm_color: u32,
    alpha: u8,
) {
    if alpha == 0 {
        return;
    }
    let (color, dst_scale) = blitter_argb32::argb32_blit_v_params(pm_color, alpha);
    for_each_row(dst, dst_rb, 1, height, |row| {
        row[0] = blitter_argb32::argb32_blit_v_pixel(row[0], color, dst_scale);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_rect(
    dst: *mut u32,
    dst_rb: usize,
    width: i32,
    height: i32,
    pm_color: u32,
) {
    #[cfg(target_arch = "x86_64")]
    if has_avx512() {
        match pm_color >> 24 {
            0 => {}
            255 => for_each_row(dst, dst_rb, width, height, |row| {
                memset::memset32_avx512(row, pm_color)
            }),
            _ => for_each_row(dst, dst_rb, width, height, |row| {
                blit_row::blit_row_color32_avx512(row, pm_color)
            }),
        }
        return;
    } else if has_avx2() {
        match pm_color >> 24 {
            0 => {}
            255 => for_each_row(dst, dst_rb, width, height, |row| {
                memset::memset32_avx2(row, pm_color)
            }),
            _ => for_each_row(dst, dst_rb, width, height, |row| {
                blit_row::blit_row_color32_avx2(row, pm_color)
            }),
        }
        return;
    }
    #[cfg(target_arch = "aarch64")]
    {
        match pm_color >> 24 {
            0 => {}
            255 => for_each_row(dst, dst_rb, width, height, |row| {
                memset::memset32_neon(row, pm_color)
            }),
            _ => for_each_row(dst, dst_rb, width, height, |row| {
                blit_row::blit_row_color32_neon(row, pm_color)
            }),
        }
        return;
    }
    #[allow(unreachable_code)]
    for_each_row(dst, dst_rb, width, height, |row| {
        blit_row::color32(row, pm_color)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_mask_lcd16(
    dst: *mut u32,
    dst_rb: usize,
    mask: *const u16,
    mask_rb: usize,
    color: u32,
    width: i32,
    height: i32,
    is_bgra: bool,
) {
    for_each_row_pair(dst, dst_rb, mask, mask_rb, width, height, |d, m| {
        blitter_argb32::blit_row_lcd16_auto(d, m, color, is_bgra);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_mask_bw(
    dst: *mut u32,
    dst_rb: usize,
    bits: *const u8,
    bits_rb: usize,
    bit_offset: i32,
    width: i32,
    height: i32,
    pm_color: u32,
    opaque: bool,
) {
    if width <= 0 || height <= 0 || dst.is_null() || bits.is_null() {
        return;
    }
    let w = width as usize;
    let off = (bit_offset & 7) as usize;
    let bytes_needed = (off + w + 7) >> 3;
    let dst_scale = blit_row::alpha_255_to_256(255 - (pm_color >> 24));
    let mut dst_row = dst as *mut u8;
    let mut bits_row = bits;
    for _ in 0..height {
        let d = slice::from_raw_parts_mut(dst_row as *mut u32, w);
        let b = slice::from_raw_parts(bits_row, bytes_needed);
        if opaque {
            blitter_argb32::blit_bw_row_solid(d, b, off, pm_color);
        } else {
            blitter_argb32::blit_bw_row_blend(d, b, off, pm_color, dst_scale);
        }
        dst_row = dst_row.add(dst_rb);
        bits_row = bits_row.add(bits_rb);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_blit_mask_argb32(
    dst: *mut u32,
    dst_rb: usize,
    src: *const u32,
    src_rb: usize,
    width: i32,
    height: i32,
    src_color: u32,
) {
    for_each_row_pair(dst, dst_rb, src, src_rb, width, height, |d, s| {
        blitter_argb32::blit_mask_argb32_row(d, s, src_color);
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_shader_blend_row_a8(
    dst: *mut u32,
    mask: *const u8,
    src: *const u32,
    n: i32,
    opaque: bool,
) {
    if n <= 0 || dst.is_null() || mask.is_null() || src.is_null() {
        return;
    }
    let len = n as usize;
    let (d, m, s) = (
        slice::from_raw_parts_mut(dst, len),
        slice::from_raw_parts(mask, len),
        slice::from_raw_parts(src, len),
    );
    if opaque {
        blitter_argb32::shader_blend_row_a8_opaque(d, m, s);
    } else {
        blitter_argb32::shader_blend_row_a8(d, m, s);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_shader_blend_row_lcd16(
    dst: *mut u32,
    mask: *const u16,
    src: *const u32,
    n: i32,
    opaque: bool,
    is_bgra: bool,
) {
    if n <= 0 || dst.is_null() || mask.is_null() || src.is_null() {
        return;
    }
    let len = n as usize;
    let (d, m, s) = (
        slice::from_raw_parts_mut(dst, len),
        slice::from_raw_parts(mask, len),
        slice::from_raw_parts(src, len),
    );
    if opaque {
        blitter_argb32::shader_blend_row_lcd16_opaque(d, m, s, is_bgra);
    } else {
        blitter_argb32::shader_blend_row_lcd16(d, m, s, is_bgra);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_argb32_shader_blit_v_interp(
    src: u32,
    dst: u32,
    alpha: u32,
) -> u32 {
    blitter_argb32::shader_blit_v_interp(src, dst, alpha)
}

// ============================================================================
// SkBlitter.cpp, SkBlitter_Sprite.cpp, SkSpriteBlitter_ARGB32.cpp
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FatAntiRectResult {
    pub valid: bool,
    pub params: FatAntiRectParams,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_compute_fat_anti_rect(rect: Rect) -> FatAntiRectResult {
    match blitter::compute_fat_anti_rect(rect) {
        Some(params) => FatAntiRectResult {
            valid: true,
            params,
        },
        None => FatAntiRectResult {
            valid: false,
            params: FatAntiRectParams {
                bounds: IRect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                },
                top_l: 0,
                top_m: 0,
                top_r: 0,
                mid_l: 0,
                mid_r: 0,
                bot_l: 0,
                bot_m: 0,
                bot_r: 0,
            },
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_bw_mask_row_params(
    clip_left: i32,
    clip_right: i32,
    mask_left: i32,
    mask_right: i32,
) -> BwMaskRowParams {
    blitter::compute_bw_mask_row_params(clip_left, clip_right, mask_left, mask_right)
}

pub type BwRunCallback = unsafe extern "C" fn(ctx: *mut std::ffi::c_void, x: i32, width: i32);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_bw_bits_to_runs(
    x: i32,
    bits: *const u8,
    row_bytes: usize,
    left_mask: u8,
    right_mask: u8,
    cb: BwRunCallback,
    ctx: *mut std::ffi::c_void,
) {
    if bits.is_null() || row_bytes == 0 {
        return;
    }
    blitter::bw_bits_to_runs(
        x,
        slice::from_raw_parts(bits, row_bytes),
        left_mask,
        right_mask,
        |rx, rw| cb(ctx, rx, rw),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_clip_anti_span(
    x: *mut i32,
    y: i32,
    aa: *mut *mut u8,
    runs: *mut *mut i16,
    clip: IRect,
    trim_right: bool,
) -> i32 {
    if x.is_null() || aa.is_null() || runs.is_null() {
        return 0;
    }
    let in_x = *x;
    if y < clip.top || y >= clip.bottom || in_x >= clip.right {
        return 0;
    }
    let (runs_ptr, aa_ptr) = (*runs, *aa);
    if runs_ptr.is_null() || aa_ptr.is_null() {
        return 0;
    }

    let mut width: i32 = 0;
    let mut cur = runs_ptr;
    loop {
        let count = *cur as i32;
        if count <= 0 {
            break;
        }
        width += count;
        cur = cur.add(count as usize);
    }
    if width <= 0 {
        return 0;
    }

    let plan: ClipAntiSpanPlan = blitter::plan_clip_anti_span(in_x, y, width, clip, trim_right);
    if plan.width <= 0 {
        return 0;
    }

    if plan.need_break_left || plan.need_break_right {
        let total = width as usize;
        let runs_slice = slice::from_raw_parts_mut(runs_ptr, total + 1);
        let aa_slice = slice::from_raw_parts_mut(aa_ptr, total);
        let dx = plan.dx as usize;
        if plan.need_break_left {
            blitter::alpha_runs_break_at(runs_slice, aa_slice, dx);
        }
        if plan.need_break_right {
            let w = plan.width as usize;
            blitter::alpha_runs_break_at(&mut runs_slice[dx..], &mut aa_slice[dx..], w);
            runs_slice[dx + w] = 0;
        }
    }

    *x = plan.new_x;
    *runs = runs_ptr.add(plan.dx as usize);
    *aa = aa_ptr.add(plan.dx as usize);
    plan.width
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_alpha_runs_break_at(
    runs: *mut i16,
    aa: *mut u8,
    x: i32,
) {
    if x <= 0 || runs.is_null() || aa.is_null() {
        return;
    }
    let mut pos = 0usize;
    let target = x as usize;
    while pos < target {
        let n = *runs.add(pos) as usize;
        if n == 0 {
            return;
        }
        pos += n;
    }
    blitter::alpha_runs_break_at(
        slice::from_raw_parts_mut(runs, pos + 1),
        slice::from_raw_parts_mut(aa, pos),
        target,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_alpha_runs_break(
    runs: *mut i16,
    aa: *mut u8,
    x: i32,
    count: i32,
) {
    if count > 0 && x >= 0 && !runs.is_null() && !aa.is_null() {
        skia_rs_blitter_alpha_runs_break_at(runs, aa, x);
        skia_rs_blitter_alpha_runs_break_at(runs.add(x as usize), aa.add(x as usize), count);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_write_rgn_gap(
    runs: *mut i16,
    aa: *mut u8,
    offset: i32,
    gap: i32,
) {
    if offset >= 0 && gap > 0 && !runs.is_null() && !aa.is_null() {
        let (off, g) = (offset as usize, gap as usize);
        blitter::write_rgn_clip_gap(
            slice::from_raw_parts_mut(runs.add(off), g),
            slice::from_raw_parts_mut(aa.add(off), g),
            0,
            g,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_clip_h(
    left: i32,
    y: i32,
    width: i32,
    clip: IRect,
    out_left: *mut i32,
    out_width: *mut i32,
) -> bool {
    match blitter::clip_blit_h(left, y, width, clip) {
        Some((l, w)) => {
            *out_left = l;
            *out_width = w;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_clip_v(
    x: i32,
    y: i32,
    height: i32,
    clip: IRect,
    out_y: *mut i32,
    out_height: *mut i32,
) -> bool {
    match blitter::clip_blit_v(x, y, height, clip) {
        Some((ry, rh)) => {
            *out_y = ry;
            *out_height = rh;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_clip_rect_anti_rect(
    left: i32,
    y: i32,
    width: i32,
    height: i32,
    left_alpha: u8,
    right_alpha: u8,
    clip: IRect,
) -> AntiRectDispatch {
    blitter::clip_rect_blit_anti_rect(left, y, width, height, left_alpha, right_alpha, clip)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_dispatch_anti_rect_piece(
    orig_x: i32,
    orig_width: i32,
    piece: IRect,
    left_alpha: u8,
    right_alpha: u8,
) -> AntiRectDispatch {
    blitter::dispatch_clipped_anti_rect_piece(orig_x, orig_width, piece, left_alpha, right_alpha)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_choose_clip_kind(
    clip_is_empty: bool,
    clip_is_rect: bool,
    clip_bounds: IRect,
    ir: *const IRect,
) -> i32 {
    let opt_ir = if ir.is_null() { None } else { Some(*ir) };
    blitter::choose_blitter_clip_kind(clip_is_empty, clip_is_rect, clip_bounds, opt_ir) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_blitter_use_legacy(
    force_raster_pipeline: bool,
    is_dither: bool,
    dst_alpha_type: i32,
    is_src_over: bool,
    has_3d_mask_filter: bool,
    has_color_space: bool,
    is_srgb_color_space: bool,
    has_shader: bool,
    color4f_fits_in_bytes: bool,
    is_n32: bool,
) -> bool {
    let at = AlphaType::from_i32(dst_alpha_type).unwrap_or(AlphaType::Unknown);
    blitter::use_legacy_blitter(
        force_raster_pipeline,
        is_dither,
        at,
        is_src_over,
        has_3d_mask_filter,
        has_color_space,
        is_srgb_color_space,
        has_shader,
        color4f_fits_in_bytes,
        is_n32,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sprite_memcpy_supports(
    dst_ct: i32,
    src_ct: i32,
    has_mask_filter: bool,
    has_color_filter: bool,
    has_image_filter: bool,
    paint_alpha: u8,
    has_blend_mode: bool,
    blend_mode: i32,
    src_is_opaque: bool,
) -> bool {
    let (Some(d_ct), Some(s_ct)) = (ColorType::from_i32(dst_ct), ColorType::from_i32(src_ct))
    else {
        return false;
    };
    blitter::sprite_memcpy_supports(
        d_ct,
        s_ct,
        has_mask_filter,
        has_color_filter,
        has_image_filter,
        paint_alpha,
        opt_blend_mode(has_blend_mode, blend_mode),
        src_is_opaque,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sprite_memcpy_blit_rect(
    dst: *mut u8,
    dst_rb: usize,
    src: *const u8,
    src_rb: usize,
    bytes_to_copy: usize,
    height: i32,
) {
    if bytes_to_copy == 0 || height <= 0 || dst.is_null() || src.is_null() {
        return;
    }
    let mut dst_row = dst;
    let mut src_row = src;
    for _ in 0..height {
        slice::from_raw_parts_mut(dst_row, bytes_to_copy)
            .copy_from_slice(slice::from_raw_parts(src_row, bytes_to_copy));
        dst_row = dst_row.add(dst_rb);
        src_row = src_row.add(src_rb);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sprite_choose_l32_supports(
    has_color_filter: bool,
    has_mask_filter: bool,
    src_is_n32: bool,
    is_src_over: bool,
) -> bool {
    blitter::sprite_choose_l32_supports(has_color_filter, has_mask_filter, src_is_n32, is_src_over)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_sprite_d32_s32_flags(alpha: u8, src_is_opaque: bool) -> u32 {
    blitter::sprite_d32_s32_flags(alpha, src_is_opaque)
}

// ============================================================================
// SkRasterPipeline.cpp & SkRasterPipelineBlitter.cpp
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_is_bounded_rgb(rgb: *const f32) -> bool {
    if rgb.is_null() {
        return false;
    }
    let s = slice::from_raw_parts(rgb, 3);
    raster_pipeline::is_bounded_rgb([s[0], s[1], s[2]])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_classify_constant_color(
    rgba: *const f32,
) -> ConstantColorClassification {
    if rgba.is_null() {
        return ConstantColorClassification {
            kind: 3,
            rgba16: [0; 4],
        };
    }
    let s = slice::from_raw_parts(rgba, 4);
    raster_pipeline::classify_constant_color([s[0], s[1], s[2], s[3]])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_classify_matrix(
    type_mask: u32,
    has_perspective: bool,
) -> i32 {
    raster_pipeline::classify_matrix_stage(type_mask, has_perspective) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_classify_transfer_fn(
    tf_type: i32,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
) -> i32 {
    raster_pipeline::classify_transfer_function(tf_type, a, b, c, d, e, f) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_color_type_is_normalized(ct: i32) -> bool {
    ColorType::from_i32(ct)
        .map(raster_pipeline::color_type_is_normalized)
        .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_stages_needed(num_stages: i32, has_rewind_ctx: bool) -> i32 {
    raster_pipeline::stages_needed(num_stages, has_rewind_ctx)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_can_direct_blit(
    has_shader: bool,
    has_color_filter: bool,
    is_dither: bool,
    has_blend_mode: bool,
    blend_mode: i32,
    alphaf: f32,
) -> bool {
    raster_pipeline::can_direct_blit(
        has_shader,
        has_color_filter,
        is_dither,
        opt_blend_mode(has_blend_mode, blend_mode),
        alphaf,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_dither_rate(ct: i32) -> f32 {
    ColorType::from_i32(ct)
        .map(raster_pipeline::dither_rate_for_color_type)
        .unwrap_or(0.0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_can_use_srcover_8888(
    has_blend_mode: bool,
    blend_mode: i32,
    dst_ct: i32,
    has_dst_cs: bool,
    dst_at: i32,
    dither_rate: f32,
) -> bool {
    let Some(ct) = ColorType::from_i32(dst_ct) else {
        return false;
    };
    let at = AlphaType::from_i32(dst_at).unwrap_or(AlphaType::Unknown);
    raster_pipeline::can_use_srcover_8888_fast_path(
        opt_blend_mode(has_blend_mode, blend_mode),
        ct,
        has_dst_cs,
        at,
        dither_rate,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_should_prescale_coverage(
    has_blend_mode: bool,
    blend_mode: i32,
    rgb_coverage: bool,
) -> bool {
    raster_pipeline::rp_blitter_should_prescale_coverage(
        opt_blend_mode(has_blend_mode, blend_mode),
        rgb_coverage,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_mask_plane_address(
    bounds_left: i32,
    bounds_top: i32,
    row_bytes: usize,
    plane: i32,
    image_size: usize,
    is_lcd16: bool,
) -> MaskPlaneAddress {
    raster_pipeline::compute_mask_plane_address(
        bounds_left,
        bounds_top,
        row_bytes,
        plane,
        image_size,
        is_lcd16,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_rp_can_use_memset2d(
    is_constant: bool,
    has_blend_mode: bool,
    blend_mode: i32,
    bytes_per_pixel: i32,
) -> bool {
    raster_pipeline::can_use_memset2d(
        is_constant,
        opt_blend_mode(has_blend_mode, blend_mode),
        bytes_per_pixel,
    )
}

#[cfg(test)]
mod raster_simd_tests {
    use super::*;

    #[test]
    fn raster_simd_memset_blit_row_and_blit_mask_bit_exact() {
        for len in [0usize, 1, 3, 4, 7, 8, 15, 16, 17, 31, 32, 33, 67] {
            let mut m16_ref = vec![0u16; len];
            let mut m16_ffi = vec![0u16; len];
            memset::memset16(&mut m16_ref, 0x5A3C);
            unsafe { skia_rs_memset16(m16_ffi.as_mut_ptr(), 0x5A3C, len as i32) };
            assert_eq!(m16_ffi, m16_ref);

            let mut m32_ref = vec![0u32; len];
            let mut m32_ffi = vec![0u32; len];
            memset::memset32(&mut m32_ref, 0x89AB_CDEF);
            unsafe { skia_rs_memset32(m32_ffi.as_mut_ptr(), 0x89AB_CDEF, len as i32) };
            assert_eq!(m32_ffi, m32_ref);

            let mut m64_ref = vec![0u64; len];
            let mut m64_ffi = vec![0u64; len];
            memset::memset64(&mut m64_ref, 0x0123_4567_89AB_CDEF);
            unsafe { skia_rs_memset64(m64_ffi.as_mut_ptr(), 0x0123_4567_89AB_CDEF, len as i32) };
            assert_eq!(m64_ffi, m64_ref);

            let dst_init: Vec<u32> = (0..len)
                .map(|i| {
                    let a = 128 + ((i * 17) & 0x7F) as u32;
                    let r = ((i * 29) as u32 % (a + 1)) & 0xFF;
                    let g = ((i * 43) as u32 % (a + 1)) & 0xFF;
                    let b = ((i * 61) as u32 % (a + 1)) & 0xFF;
                    r | (g << 8) | (b << 16) | (a << 24)
                })
                .collect();
            let src_init: Vec<u32> = (0..len)
                .map(|i| {
                    let a = ((i * 37 + 19) & 0xFF) as u32;
                    let r = ((i * 13) as u32 % (a + 1)) & 0xFF;
                    let g = ((i * 53) as u32 % (a + 1)) & 0xFF;
                    let b = ((i * 71) as u32 % (a + 1)) & 0xFF;
                    r | (g << 8) | (b << 16) | (a << 24)
                })
                .collect();
            let mask: Vec<u8> = (0..len).map(|i| ((i * 41 + 11) & 0xFF) as u8).collect();

            // blit_row_color32
            let mut d_ref = dst_init.clone();
            let mut d_ffi = dst_init.clone();
            blit_row::blit_row_color32(&mut d_ref, 0x8030_5070);
            unsafe { skia_rs_blit_row_color32(d_ffi.as_mut_ptr(), len as i32, 0x8030_5070) };
            assert_eq!(d_ffi, d_ref);

            // blit_row_s32_blend
            let mut d_ref = dst_init.clone();
            let mut d_ffi = dst_init.clone();
            blit_row::blit_row_s32_blend(&mut d_ref, &src_init, 173);
            unsafe {
                skia_rs_blit_row_s32_blend(d_ffi.as_mut_ptr(), src_init.as_ptr(), len as i32, 173)
            };
            assert_eq!(d_ffi, d_ref);

            // blit_row_s32a_opaque
            let mut d_ref = dst_init.clone();
            let mut d_ffi = dst_init.clone();
            blit_row::blit_row_s32a_opaque(&mut d_ref, &src_init);
            unsafe {
                skia_rs_blit_row_s32a_opaque(d_ffi.as_mut_ptr(), src_init.as_ptr(), len as i32, 255)
            };
            assert_eq!(d_ffi, d_ref);

            // blit_mask_d32_a8 (Black, Opaque, General)
            for color in [0xFF00_0000u32, 0xFF40_80C0, 0x8030_6090] {
                let mut d_ref = dst_init.clone();
                let mut d_ffi = dst_init.clone();
                let mode = blit_mask::blit_mask_mode(color, false);
                blit_mask::blit_mask_d32_a8_row(&mut d_ref, &mask, mode);
                unsafe {
                    skia_rs_blit_mask_d32_a8_rgba(
                        d_ffi.as_mut_ptr(),
                        len * 4,
                        mask.as_ptr(),
                        len,
                        color,
                        len as i32,
                        1,
                    );
                }
                assert_eq!(d_ffi, d_ref);
            }
        }
    }
}
