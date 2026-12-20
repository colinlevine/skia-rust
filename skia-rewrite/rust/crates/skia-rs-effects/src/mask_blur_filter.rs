//! Safe Rust implementation of `SkMaskBlurFilter` (`src/core/SkMaskBlurFilter.cpp`):
//! - Small-sigma (< 2.0) exact 8.8 fixed-point separable Gaussian blur (radius 1..=4)
//! - Large-sigma (>= 2.0) 3-box Gaussian approximation (`PlanGauss`) with transpose
//! - Supports `kBW_Format`, `kA8_Format`, `kARGB32_Format`, `kLCD16_Format`

use skia_rs_core_types::gauss_filter::{GaussFilter, GAUSS_ARRAY_MAX};
use skia_rs_geometry::IPoint;
use std::cell::Cell;

const MAX_MASK_TLS_BYTES: usize = 512 * 1024;

#[derive(Default)]
struct MaskBlurScratch {
    buf_u32x8: Vec<[u32; 8]>,
    buf_u32: Vec<u32>,
    tmp: Vec<u8>,
}

impl MaskBlurScratch {
    #[inline]
    fn trim_to_cap(&mut self) {
        if self.buf_u32x8.capacity() * 32 > MAX_MASK_TLS_BYTES {
            self.buf_u32x8 = Vec::new();
        }
        if self.buf_u32.capacity() * 4 > MAX_MASK_TLS_BYTES {
            self.buf_u32 = Vec::new();
        }
        if self.tmp.capacity() > MAX_MASK_TLS_BYTES {
            self.tmp = Vec::new();
        }
    }
}

thread_local! {
    static MASK_BLUR_SCRATCH: Cell<Option<MaskBlurScratch>> = const { Cell::new(None) };
}

struct MaskScratchGuard(Option<MaskBlurScratch>);

impl MaskScratchGuard {
    #[inline]
    fn acquire() -> Self {
        let s = MASK_BLUR_SCRATCH
            .with(|cell| cell.take())
            .unwrap_or_default();
        Self(Some(s))
    }

    #[inline]
    fn get_mut(&mut self) -> &mut MaskBlurScratch {
        self.0.as_mut().unwrap()
    }
}

impl Drop for MaskScratchGuard {
    fn drop(&mut self) {
        if let Some(mut s) = self.0.take() {
            s.trim_to_cap();
            MASK_BLUR_SCRATCH.with(|cell| {
                if cell.take().is_none() {
                    cell.set(Some(s));
                }
            });
        }
    }
}

/// Mask format matching `SkMask::Format`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaskFormat {
    BW = 0,
    A8 = 1,
    ThreeD = 2,
    ARGB32 = 3,
    LCD16 = 4,
    SDF = 5,
}

impl MaskFormat {
    #[inline]
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::BW),
            1 => Some(Self::A8),
            2 => Some(Self::ThreeD),
            3 => Some(Self::ARGB32),
            4 => Some(Self::LCD16),
            5 => Some(Self::SDF),
            _ => None,
        }
    }
}

/// Safe Rust mirror of `SkMaskBlurFilter`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MaskBlurFilter {
    sigma_w: f64,
    sigma_h: f64,
}

#[inline]
fn pin_f64(x: f64, lo: f64, hi: f64) -> f64 {
    let m = if hi < x { hi } else { x };
    if m < lo { lo } else { m }
}

impl MaskBlurFilter {
    /// Pins `sigma_w` and `sigma_h` to `[0.0, 135.0]`, matching `SkMaskBlurFilter::SkMaskBlurFilter`.
    #[inline]
    pub fn new(sigma_w: f64, sigma_h: f64) -> Self {
        Self {
            sigma_w: pin_f64(sigma_w, 0.0, 135.0),
            sigma_h: pin_f64(sigma_h, 0.0, 135.0),
        }
    }

    #[inline]
    pub fn sigma_w(&self) -> f64 {
        self.sigma_w
    }

    #[inline]
    pub fn sigma_h(&self) -> f64 {
        self.sigma_h
    }

    /// Exact port of `SkMaskBlurFilter::hasNoBlur`.
    #[inline]
    pub fn has_no_blur(&self) -> bool {
        const NO_WINDOW_SIGMA: f64 = 1.0 / 3.0;
        self.sigma_w < NO_WINDOW_SIGMA && self.sigma_h <= NO_WINDOW_SIGMA
    }

    /// Computes `(border_w, border_h)` required to prepare the destination mask.
    pub fn compute_border(&self) -> IPoint {
        if self.sigma_w < 2.0 && self.sigma_h < 2.0 {
            let fx = GaussFilter::new(self.sigma_w);
            let fy = GaussFilter::new(self.sigma_h);
            IPoint { x: fx.radius() as i32, y: fy.radius() as i32 }
        } else {
            let pw = PlanGauss::new(self.sigma_w);
            let ph = PlanGauss::new(self.sigma_h);
            IPoint { x: pw.border(), y: ph.border() }
        }
    }

    /// Executes the blur from `src` into an already-allocated A8 `dst` buffer
    /// (with dimensions `dst_w = src_w + 2 * border.x`, `dst_h = src_h + 2 * border.y`).
    /// Returns the border `(border_w, border_h)` on success, or `IPoint::new(0, 0)` on overflow.
    #[allow(clippy::too_many_arguments)]
    pub fn blur_pixels(
        &self,
        src_format: MaskFormat,
        src: &[u8],
        src_rb: usize,
        src_w: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
        dst_w: usize,
        dst_h: usize,
    ) -> IPoint {
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
            return IPoint { x: 0, y: 0 };
        }
        if self.sigma_w < 2.0 && self.sigma_h < 2.0 {
            small_blur_pixels(
                self.sigma_w,
                self.sigma_h,
                src_format,
                src,
                src_rb,
                src_w,
                src_h,
                dst,
                dst_rb,
                dst_w,
                dst_h,
            )
        } else {
            plan_gauss_blur_pixels(
                self.sigma_w,
                self.sigma_h,
                src_format,
                src,
                src_rb,
                src_w,
                src_h,
                dst,
                dst_rb,
                dst_w,
                dst_h,
            )
        }
    }

    /// Safe AVX2-accelerated `blur_pixels`, 100% bit-exact with scalar `blur_pixels`.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    #[allow(clippy::too_many_arguments)]
    pub fn blur_pixels_avx2(
        &self,
        src_format: MaskFormat,
        src: &[u8],
        src_rb: usize,
        src_w: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
        dst_w: usize,
        dst_h: usize,
    ) -> IPoint {
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
            return IPoint { x: 0, y: 0 };
        }
        if self.sigma_w < 2.0 && self.sigma_h < 2.0 {
            mask_blur_avx2::small_blur_pixels_avx2(
                self.sigma_w,
                self.sigma_h,
                src_format,
                src,
                src_rb,
                src_w,
                src_h,
                dst,
                dst_rb,
                dst_w,
                dst_h,
            )
        } else {
            mask_blur_avx2::plan_gauss_blur_pixels_avx2(
                self.sigma_w,
                self.sigma_h,
                src_format,
                src,
                src_rb,
                src_w,
                src_h,
                dst,
                dst_rb,
                dst_w,
                dst_h,
            )
        }
    }
}

// ============================================================================
// Pixel format to A8 helpers (exact match to SkMask.h & SkMaskBlurFilter.cpp)
// ============================================================================

#[inline]
fn lcd16_to_a8_pixel(rgb: u16) -> u8 {
    let r5 = ((rgb >> 11) & 0x1F) as u32;
    let g6 = ((rgb >> 5) & 0x3F) as u32;
    let b5 = (rgb & 0x1F) as u32;
    let r = (r5 << 3) | (r5 >> 2);
    let g = (g6 << 2) | (g6 >> 4);
    let b = (b5 << 3) | (b5 >> 2);
    ((r + g + b) / 3) as u8
}

#[inline]
fn argb32_to_a8_pixel(rgba: u32) -> u8 {
    (rgba >> 24) as u8
}

#[inline]
fn read_src_alpha(format: MaskFormat, row: &[u8], x: usize) -> u8 {
    match format {
        MaskFormat::BW => {
            let byte = row[x >> 3];
            let bit = 7 - (x & 7);
            if ((byte >> bit) & 1) != 0 {
                0xFF
            } else {
                0x00
            }
        }
        MaskFormat::A8 => row[x],
        MaskFormat::ARGB32 => {
            let off = x * 4;
            let rgba = u32::from_ne_bytes([row[off], row[off + 1], row[off + 2], row[off + 3]]);
            argb32_to_a8_pixel(rgba)
        }
        MaskFormat::LCD16 => {
            let off = x * 2;
            let rgb = u16::from_ne_bytes([row[off], row[off + 1]]);
            lcd16_to_a8_pixel(rgb)
        }
        MaskFormat::ThreeD | MaskFormat::SDF => 0,
    }
}

// ============================================================================
// Small-sigma (< 2.0) exact 8.8 fixed-point separable Gaussian blur
// ============================================================================

type Fp88 = [u16; 8];

const K_HALF: u16 = 0x80;

#[inline]
fn fp88_splat(v: u16) -> Fp88 {
    [v; 8]
}

#[inline]
fn fp88_mulhi(a: Fp88, b: Fp88) -> Fp88 {
    let mut out = [0u16; 8];
    for i in 0..8 {
        out[i] = (((a[i] as u32) * (b[i] as u32)) >> 16) as u16;
    }
    out
}

#[inline]
fn fp88_add(a: Fp88, b: Fp88) -> Fp88 {
    let mut out = [0u16; 8];
    for i in 0..8 {
        out[i] = a[i].wrapping_add(b[i]);
    }
    out
}

#[inline]
fn fp88_add_scalar(a: Fp88, s: u16) -> Fp88 {
    let mut out = [0u16; 8];
    for i in 0..8 {
        out[i] = a[i].wrapping_add(s);
    }
    out
}

#[inline]
fn load_fp88_from_format(format: MaskFormat, row: &[u8], x_start: usize, width: usize) -> Fp88 {
    let mut out = [0u16; 8];
    for i in 0..width {
        out[i] = (read_src_alpha(format, row, x_start + i) as u16) << 8;
    }
    out
}

#[inline]
fn load_fp88_a8(slice: &[u8], width: usize) -> Fp88 {
    let mut out = [0u16; 8];
    for i in 0..width {
        out[i] = (slice[i] as u16) << 8;
    }
    out
}

#[inline]
fn store_fp88(dst: &mut [u8], v: Fp88, width: usize) {
    for i in 0..width {
        dst[i] = (v[i] >> 8) as u8;
    }
}

#[inline]
fn blur_x_radius_1(s0: Fp88, g: &[Fp88; 5], d0: &mut Fp88, d8: &mut Fp88) {
    let v1 = fp88_mulhi(s0, g[1]);
    let v0 = fp88_mulhi(s0, g[0]);

    *d0 = fp88_add(*d0, v1);
    *d0 = fp88_add(*d0, [0, v0[0], v0[1], v0[2], v0[3], v0[4], v0[5], v0[6]]);
    *d8 = fp88_add(*d8, [v0[7], 0, 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, v1[0], v1[1], v1[2], v1[3], v1[4], v1[5]]);
    *d8 = fp88_add(*d8, [v1[6], v1[7], 0, 0, 0, 0, 0, 0]);
}

#[inline]
fn blur_x_radius_2(s0: Fp88, g: &[Fp88; 5], d0: &mut Fp88, d8: &mut Fp88) {
    let v0 = fp88_mulhi(s0, g[0]);
    let v1 = fp88_mulhi(s0, g[1]);
    let v2 = fp88_mulhi(s0, g[2]);

    *d0 = fp88_add(*d0, v2);
    *d0 = fp88_add(*d0, [0, v1[0], v1[1], v1[2], v1[3], v1[4], v1[5], v1[6]]);
    *d8 = fp88_add(*d8, [v1[7], 0, 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, v0[0], v0[1], v0[2], v0[3], v0[4], v0[5]]);
    *d8 = fp88_add(*d8, [v0[6], v0[7], 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, v1[0], v1[1], v1[2], v1[3], v1[4]]);
    *d8 = fp88_add(*d8, [v1[5], v1[6], v1[7], 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, v2[0], v2[1], v2[2], v2[3]]);
    *d8 = fp88_add(*d8, [v2[4], v2[5], v2[6], v2[7], 0, 0, 0, 0]);
}

#[inline]
fn blur_x_radius_3(s0: Fp88, g: &[Fp88; 5], d0: &mut Fp88, d8: &mut Fp88) {
    let v0 = fp88_mulhi(s0, g[0]);
    let v1 = fp88_mulhi(s0, g[1]);
    let v2 = fp88_mulhi(s0, g[2]);
    let v3 = fp88_mulhi(s0, g[3]);

    *d0 = fp88_add(*d0, v3);
    *d0 = fp88_add(*d0, [0, v2[0], v2[1], v2[2], v2[3], v2[4], v2[5], v2[6]]);
    *d8 = fp88_add(*d8, [v2[7], 0, 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, v1[0], v1[1], v1[2], v1[3], v1[4], v1[5]]);
    *d8 = fp88_add(*d8, [v1[6], v1[7], 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, v0[0], v0[1], v0[2], v0[3], v0[4]]);
    *d8 = fp88_add(*d8, [v0[5], v0[6], v0[7], 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, v1[0], v1[1], v1[2], v1[3]]);
    *d8 = fp88_add(*d8, [v1[4], v1[5], v1[6], v1[7], 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, 0, v2[0], v2[1], v2[2]]);
    *d8 = fp88_add(*d8, [v2[3], v2[4], v2[5], v2[6], v2[7], 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, 0, 0, v3[0], v3[1]]);
    *d8 = fp88_add(*d8, [v3[2], v3[3], v3[4], v3[5], v3[6], v3[7], 0, 0]);
}

#[inline]
fn blur_x_radius_4(s0: Fp88, g: &[Fp88; 5], d0: &mut Fp88, d8: &mut Fp88) {
    let v0 = fp88_mulhi(s0, g[0]);
    let v1 = fp88_mulhi(s0, g[1]);
    let v2 = fp88_mulhi(s0, g[2]);
    let v3 = fp88_mulhi(s0, g[3]);
    let v4 = fp88_mulhi(s0, g[4]);

    *d0 = fp88_add(*d0, v4);
    *d0 = fp88_add(*d0, [0, v3[0], v3[1], v3[2], v3[3], v3[4], v3[5], v3[6]]);
    *d8 = fp88_add(*d8, [v3[7], 0, 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, v2[0], v2[1], v2[2], v2[3], v2[4], v2[5]]);
    *d8 = fp88_add(*d8, [v2[6], v2[7], 0, 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, v1[0], v1[1], v1[2], v1[3], v1[4]]);
    *d8 = fp88_add(*d8, [v1[5], v1[6], v1[7], 0, 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, v0[0], v0[1], v0[2], v0[3]]);
    *d8 = fp88_add(*d8, [v0[4], v0[5], v0[6], v0[7], 0, 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, 0, v1[0], v1[1], v1[2]]);
    *d8 = fp88_add(*d8, [v1[3], v1[4], v1[5], v1[6], v1[7], 0, 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, 0, 0, v2[0], v2[1]]);
    *d8 = fp88_add(*d8, [v2[2], v2[3], v2[4], v2[5], v2[6], v2[7], 0, 0]);
    *d0 = fp88_add(*d0, [0, 0, 0, 0, 0, 0, 0, v3[0]]);
    *d8 = fp88_add(*d8, [v3[1], v3[2], v3[3], v3[4], v3[5], v3[6], v3[7], 0]);
    *d8 = fp88_add(*d8, v4);
}

#[inline]
fn blur_row_in_place(radius: usize, g: &[Fp88; 5], row: &mut [u8], src_w: usize, dst_w: usize) {
    let mut d0 = fp88_splat(K_HALF);
    let mut d8 = fp88_splat(K_HALF);

    let blur_step = |s0: Fp88, d0: &mut Fp88, d8: &mut Fp88| match radius {
        1 => blur_x_radius_1(s0, g, d0, d8),
        2 => blur_x_radius_2(s0, g, d0, d8),
        3 => blur_x_radius_3(s0, g, d0, d8),
        4 => blur_x_radius_4(s0, g, d0, d8),
        _ => unreachable!(),
    };

    let mut x = 0usize;
    while x + 8 <= src_w {
        let s0 = load_fp88_a8(&row[radius + x..radius + x + 8], 8);
        blur_step(s0, &mut d0, &mut d8);
        store_fp88(&mut row[x..x + 8], d0, 8);
        d0 = d8;
        d8 = fp88_splat(K_HALF);
        x += 8;
    }

    let src_tail = src_w - x;
    if src_tail > 0 {
        let s0 = load_fp88_a8(&row[radius + x..radius + x + src_tail], src_tail);
        blur_step(s0, &mut d0, &mut d8);
        let dst_tail = (dst_w - x).min(8);
        store_fp88(&mut row[x..x + dst_tail], d0, dst_tail);
        d0 = d8;
        x += dst_tail;
    }

    let dst_tail = dst_w - x;
    if dst_tail > 0 {
        store_fp88(&mut row[x..x + dst_tail], d0, dst_tail);
    }
}

#[inline]
fn blur_y_step(radius: usize, s0: Fp88, g: &[Fp88; 5], d: &mut [Fp88; 8]) -> Fp88 {
    match radius {
        1 => {
            let v0 = fp88_mulhi(s0, g[0]);
            let v1 = fp88_mulhi(s0, g[1]);
            let answer = fp88_add(d[0], v1);
            d[0] = fp88_add(d[1], v0);
            d[1] = fp88_add_scalar(v1, K_HALF);
            answer
        }
        2 => {
            let v0 = fp88_mulhi(s0, g[0]);
            let v1 = fp88_mulhi(s0, g[1]);
            let v2 = fp88_mulhi(s0, g[2]);
            let answer = fp88_add(d[0], v2);
            d[0] = fp88_add(d[1], v1);
            d[1] = fp88_add(d[2], v0);
            d[2] = fp88_add(d[3], v1);
            d[3] = fp88_add_scalar(v2, K_HALF);
            answer
        }
        3 => {
            let v0 = fp88_mulhi(s0, g[0]);
            let v1 = fp88_mulhi(s0, g[1]);
            let v2 = fp88_mulhi(s0, g[2]);
            let v3 = fp88_mulhi(s0, g[3]);
            let answer = fp88_add(d[0], v3);
            d[0] = fp88_add(d[1], v2);
            d[1] = fp88_add(d[2], v1);
            d[2] = fp88_add(d[3], v0);
            d[3] = fp88_add(d[4], v1);
            d[4] = fp88_add(d[5], v2);
            d[5] = fp88_add_scalar(v3, K_HALF);
            answer
        }
        4 => {
            let v0 = fp88_mulhi(s0, g[0]);
            let v1 = fp88_mulhi(s0, g[1]);
            let v2 = fp88_mulhi(s0, g[2]);
            let v3 = fp88_mulhi(s0, g[3]);
            let v4 = fp88_mulhi(s0, g[4]);
            let answer = fp88_add(d[0], v4);
            d[0] = fp88_add(d[1], v3);
            d[1] = fp88_add(d[2], v2);
            d[2] = fp88_add(d[3], v1);
            d[3] = fp88_add(d[4], v0);
            d[4] = fp88_add(d[5], v1);
            d[5] = fp88_add(d[6], v2);
            d[6] = fp88_add(d[7], v3);
            d[7] = fp88_add_scalar(v4, K_HALF);
            answer
        }
        _ => unreachable!(),
    }
}

#[allow(clippy::too_many_arguments)]
fn blur_column(
    format: MaskFormat,
    radius_y: usize,
    radius_x: usize,
    x_col: usize,
    width: usize,
    g: &[Fp88; 5],
    src: &[u8],
    src_rb: usize,
    src_h: usize,
    dst: &mut [u8],
    dst_rb: usize,
) {
    let mut d = [fp88_splat(K_HALF); 8];
    let mut dst_y = 0usize;

    for y in 0..src_h {
        let s = load_fp88_from_format(format, &src[y * src_rb..], x_col, width);
        let b = blur_y_step(radius_y, s, g, &mut d);
        let dst_off = dst_y * dst_rb + radius_x + x_col;
        store_fp88(&mut dst[dst_off..dst_off + width], b, width);
        dst_y += 1;
    }

    for pair in 0..radius_y {
        let off0 = dst_y * dst_rb + radius_x + x_col;
        store_fp88(&mut dst[off0..off0 + width], d[pair * 2], width);
        dst_y += 1;
        let off1 = dst_y * dst_rb + radius_x + x_col;
        store_fp88(&mut dst[off1..off1 + width], d[pair * 2 + 1], width);
        dst_y += 1;
    }
}

#[allow(clippy::too_many_arguments)]
fn small_blur_pixels(
    sigma_x: f64,
    sigma_y: f64,
    src_format: MaskFormat,
    src: &[u8],
    src_rb: usize,
    src_w: usize,
    src_h: usize,
    dst: &mut [u8],
    dst_rb: usize,
    dst_w: usize,
    dst_h: usize,
) -> IPoint {
    let filter_x = GaussFilter::new(sigma_x);
    let filter_y = GaussFilter::new(sigma_y);
    let radius_x = filter_x.radius();
    let radius_y = filter_y.radius();

    let mut gauss_x = [0u16; GAUSS_ARRAY_MAX];
    for (i, &d) in filter_x.factors().iter().enumerate() {
        gauss_x[i] = (d * ((1u32 << 16) as f64)).round() as u16;
    }
    let mut gauss_y = [0u16; GAUSS_ARRAY_MAX];
    for (i, &d) in filter_y.factors().iter().enumerate() {
        gauss_y[i] = (d * ((1u32 << 16) as f64)).round() as u16;
    }

    let gx = [
        fp88_splat(gauss_x[0]),
        fp88_splat(gauss_x[1]),
        fp88_splat(gauss_x[2]),
        fp88_splat(gauss_x[3]),
        fp88_splat(gauss_x[4]),
    ];
    let gy = [
        fp88_splat(gauss_y[0]),
        fp88_splat(gauss_y[1]),
        fp88_splat(gauss_y[2]),
        fp88_splat(gauss_y[3]),
        fp88_splat(gauss_y[4]),
    ];

    // Blur vertically into dst shifted right by radius_x.
    if radius_y == 0 {
        for y in 0..src_h {
            let src_row = &src[y * src_rb..];
            let dst_off = y * dst_rb + radius_x;
            for x in 0..src_w {
                dst[dst_off + x] = read_src_alpha(src_format, src_row, x);
            }
        }
    } else {
        let mut x = 0usize;
        while x + 8 <= src_w {
            blur_column(
                src_format,
                radius_y,
                radius_x,
                x,
                8,
                &gy,
                src,
                src_rb,
                src_h,
                dst,
                dst_rb,
            );
            x += 8;
        }
        let x_tail = src_w - x;
        if x_tail > 0 {
            blur_column(
                src_format,
                radius_y,
                radius_x,
                x,
                x_tail,
                &gy,
                src,
                src_rb,
                src_h,
                dst,
                dst_rb,
            );
        }
    }

    // Blur horizontally in place.
    if radius_x > 0 {
        for y in 0..dst_h {
            let row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
            blur_row_in_place(radius_x, &gx, row, src_w, dst_w);
        }
    }

    IPoint { x: radius_x as i32, y: radius_y as i32 }
}

// ============================================================================
// Large-sigma (>= 2.0) PlanGauss 3-pass box filter with transpose
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct PlanGauss {
    weight: u64,
    border: i32,
    sliding_window: i32,
    pass0_size: usize,
    pass1_size: usize,
    pass2_size: usize,
}

impl PlanGauss {
    fn new(sigma: f64) -> Self {
        let possible_window =
            (sigma * 3.0 * (2.0 * std::f64::consts::PI).sqrt() / 4.0 + 0.5).floor() as i32;
        let window = possible_window.max(1);

        let pass0_size = (window - 1) as usize;
        let pass1_size = (window - 1) as usize;
        let pass2_size = if (window & 1) == 1 {
            (window - 1) as usize
        } else {
            window as usize
        };

        let border = if (window & 1) == 1 {
            3 * ((window - 1) / 2)
        } else {
            3 * (window / 2) - 1
        };
        let sliding_window = 2 * border + 1;

        let window2 = (window as i64) * (window as i64);
        let window3 = window2 * (window as i64);
        let divisor = if (window & 1) == 1 {
            window3
        } else {
            window3 + window2
        };

        let weight = ((1.0 / (divisor as f64)) * ((1u64 << 32) as f64)).round() as u64;

        Self {
            weight,
            border,
            sliding_window,
            pass0_size,
            pass1_size,
            pass2_size,
        }
    }

    #[inline]
    fn border(&self) -> i32 {
        self.border
    }

    #[inline]
    fn buffer_size(&self) -> usize {
        self.pass0_size + self.pass1_size + self.pass2_size
    }

    #[inline]
    fn final_scale(&self, sum: u32) -> u8 {
        const K_HALF: u64 = 1u64 << 31;
        ((self.weight.wrapping_mul(sum as u64).wrapping_add(K_HALF)) >> 32) as u8
    }

    fn blur_line<F>(
        &self,
        src_len: usize,
        read_src: F,
        dst: &mut [u8],
        dst_start: usize,
        dst_stride: usize,
        dst_count: usize,
        buffer: &mut [u32],
    ) where
        F: Fn(usize) -> u8,
    {
        let total = self.buffer_size();
        if total == 0 {
            let n = src_len.min(dst_count);
            for i in 0..n {
                dst[dst_start + i * dst_stride] = read_src(i);
            }
            return;
        }
        let p0_end = self.pass0_size;
        let p1_start = p0_end;
        let p1_end = p1_start + self.pass1_size;
        let p2_start = p1_end;
        let p2_end = p2_start + self.pass2_size;

        buffer[..total].fill(0);

        let mut c0 = 0usize;
        let mut c1 = p1_start;
        let mut c2 = p2_start;

        let mut sum0: u32 = 0;
        let mut sum1: u32 = 0;
        let mut sum2: u32 = 0;

        let mut dst_pos = dst_start;

        // Consume source generating pixels.
        for i in 0..src_len {
            let leading_edge = read_src(i) as u32;
            sum0 = sum0.wrapping_add(leading_edge);
            sum1 = sum1.wrapping_add(sum0);
            sum2 = sum2.wrapping_add(sum1);

            dst[dst_pos] = self.final_scale(sum2);
            dst_pos += dst_stride;

            sum2 = sum2.wrapping_sub(buffer[c2]);
            buffer[c2] = sum1;
            c2 = if c2 + 1 < p2_end { c2 + 1 } else { p2_start };

            sum1 = sum1.wrapping_sub(buffer[c1]);
            buffer[c1] = sum0;
            c1 = if c1 + 1 < p1_end { c1 + 1 } else { p1_start };

            sum0 = sum0.wrapping_sub(buffer[c0]);
            buffer[c0] = leading_edge;
            c0 = if c0 + 1 < p0_end { c0 + 1 } else { 0 };
        }

        // Leading edge off the right side of the mask.
        let no_change_count = if self.sliding_window > (src_len as i32) {
            (self.sliding_window - (src_len as i32)) as usize
        } else {
            0
        };
        for _ in 0..no_change_count {
            let leading_edge: u32 = 0;
            sum0 = sum0.wrapping_add(leading_edge);
            sum1 = sum1.wrapping_add(sum0);
            sum2 = sum2.wrapping_add(sum1);

            dst[dst_pos] = self.final_scale(sum2);
            dst_pos += dst_stride;

            sum2 = sum2.wrapping_sub(buffer[c2]);
            buffer[c2] = sum1;
            c2 = if c2 + 1 < p2_end { c2 + 1 } else { p2_start };

            sum1 = sum1.wrapping_sub(buffer[c1]);
            buffer[c1] = sum0;
            c1 = if c1 + 1 < p1_end { c1 + 1 } else { p1_start };

            sum0 = sum0.wrapping_sub(buffer[c0]);
            buffer[c0] = leading_edge;
            c0 = if c0 + 1 < p0_end { c0 + 1 } else { 0 };
        }

        // Starting from the right, fill in the rest of the buffer.
        buffer[..total].fill(0);
        sum0 = 0;
        sum1 = 0;
        sum2 = 0;

        let mut dst_cursor = dst_start + dst_stride * dst_count;
        let mut src_idx = src_len;
        while dst_cursor > dst_pos {
            dst_cursor -= dst_stride;
            src_idx -= 1;
            let leading_edge = read_src(src_idx) as u32;
            sum0 = sum0.wrapping_add(leading_edge);
            sum1 = sum1.wrapping_add(sum0);
            sum2 = sum2.wrapping_add(sum1);

            dst[dst_cursor] = self.final_scale(sum2);

            sum2 = sum2.wrapping_sub(buffer[c2]);
            buffer[c2] = sum1;
            c2 = if c2 + 1 < p2_end { c2 + 1 } else { p2_start };

            sum1 = sum1.wrapping_sub(buffer[c1]);
            buffer[c1] = sum0;
            c1 = if c1 + 1 < p1_end { c1 + 1 } else { p1_start };

            sum0 = sum0.wrapping_sub(buffer[c0]);
            buffer[c0] = leading_edge;
            c0 = if c0 + 1 < p0_end { c0 + 1 } else { 0 };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_gauss_blur_pixels(
    sigma_w: f64,
    sigma_h: f64,
    src_format: MaskFormat,
    src: &[u8],
    src_rb: usize,
    src_w: usize,
    src_h: usize,
    dst: &mut [u8],
    dst_rb: usize,
    dst_w: usize,
    dst_h: usize,
) -> IPoint {
    let plan_w = PlanGauss::new(sigma_w);
    let plan_h = PlanGauss::new(sigma_h);
    let border_w = plan_w.border();
    let border_h = plan_h.border();

    let tmp_w = src_h;
    let tmp_h = dst_w;
    if tmp_w == 0 || tmp_h > (i32::MAX as usize) / tmp_w {
        return IPoint { x: 0, y: 0 };
    }

    let buffer_size = plan_w.buffer_size().max(plan_h.buffer_size());
    let mut guard = MaskScratchGuard::acquire();
    let scratch = guard.get_mut();
    scratch.buf_u32.resize(buffer_size, 0);
    scratch.tmp.resize(tmp_w * tmp_h, 0);
    let buffer = &mut scratch.buf_u32[..buffer_size];
    let tmp = &mut scratch.tmp[..tmp_w * tmp_h];

    // Blur horizontally and transpose into tmp.
    for y in 0..src_h {
        let row = &src[y * src_rb..];
        plan_w.blur_line(
            src_w,
            |x| read_src_alpha(src_format, row, x),
            tmp,
            y,
            tmp_w,
            tmp_h,
            buffer,
        );
    }

    // Blur vertically and transpose back into dst.
    for y in 0..tmp_h {
        let row = &tmp[y * tmp_w..y * tmp_w + tmp_w];
        plan_h.blur_line(tmp_w, |x| row[x], dst, y, dst_rb, dst_h, buffer);
    }

    IPoint { x: border_w, y: border_h }
}

// ============================================================================
// Safe AVX2 kernels for SkMaskBlurFilter (small_blur & PlanGauss)
// ============================================================================

#[cfg(target_arch = "x86_64")]
mod mask_blur_avx2 {
    use super::*;
    use core::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_m128i(b: &[u8; 16]) -> __m128i {
        let q0 = i64::from_ne_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
        let q1 = i64::from_ne_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
        _mm_set_epi64x(q1, q0)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m128i(v: __m128i, out: &mut [u8; 16]) {
        let b0 = _mm_extract_epi64::<0>(v).to_ne_bytes();
        let b1 = _mm_extract_epi64::<1>(v).to_ne_bytes();
        *out = [
            b0[0], b0[1], b0[2], b0[3], b0[4], b0[5], b0[6], b0[7],
            b1[0], b1[1], b1[2], b1[3], b1[4], b1[5], b1[6], b1[7],
        ];
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_m256i_u32(s: &[u32; 8]) -> __m256i {
        _mm256_setr_epi32(
            s[0] as i32, s[1] as i32, s[2] as i32, s[3] as i32,
            s[4] as i32, s[5] as i32, s[6] as i32, s[7] as i32,
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m256i_u32(v: __m256i, out: &mut [u32; 8]) {
        let lo = _mm256_castsi256_si128(v);
        let hi = _mm256_extracti128_si256::<1>(v);
        let q0 = _mm_extract_epi64::<0>(lo) as u64;
        let q1 = _mm_extract_epi64::<1>(lo) as u64;
        let q2 = _mm_extract_epi64::<0>(hi) as u64;
        let q3 = _mm_extract_epi64::<1>(hi) as u64;
        out[0] = q0 as u32;
        out[1] = (q0 >> 32) as u32;
        out[2] = q1 as u32;
        out[3] = (q1 >> 32) as u32;
        out[4] = q2 as u32;
        out[5] = (q2 >> 32) as u32;
        out[6] = q3 as u32;
        out[7] = (q3 >> 32) as u32;
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u16_to_u8_16(v: __m256i) -> __m128i {
        let p = _mm256_packus_epi16(v, v);
        let lo = _mm256_castsi256_si128(p);
        let hi = _mm256_extracti128_si256::<1>(p);
        _mm_unpacklo_epi64(lo, hi)
    }

    // ------------------------------------------------------------------------
    // Small-sigma (< 2.0) 8.8 fixed-point: 16-wide Y + 2-row 16-wide X
    // ------------------------------------------------------------------------

    #[inline]
    #[target_feature(enable = "avx2")]
    fn blur_y_step_16<const R: usize>(
        s0: __m256i,
        g: &[__m256i; 5],
        half: __m256i,
        d: &mut [__m256i; 8],
    ) -> __m256i {
        match R {
            1 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let answer = _mm256_add_epi16(d[0], v1);
                d[0] = _mm256_add_epi16(d[1], v0);
                d[1] = _mm256_add_epi16(v1, half);
                answer
            }
            2 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                let answer = _mm256_add_epi16(d[0], v2);
                d[0] = _mm256_add_epi16(d[1], v1);
                d[1] = _mm256_add_epi16(d[2], v0);
                d[2] = _mm256_add_epi16(d[3], v1);
                d[3] = _mm256_add_epi16(v2, half);
                answer
            }
            3 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                let v3 = _mm256_mulhi_epu16(s0, g[3]);
                let answer = _mm256_add_epi16(d[0], v3);
                d[0] = _mm256_add_epi16(d[1], v2);
                d[1] = _mm256_add_epi16(d[2], v1);
                d[2] = _mm256_add_epi16(d[3], v0);
                d[3] = _mm256_add_epi16(d[4], v1);
                d[4] = _mm256_add_epi16(d[5], v2);
                d[5] = _mm256_add_epi16(v3, half);
                answer
            }
            4 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                let v3 = _mm256_mulhi_epu16(s0, g[3]);
                let v4 = _mm256_mulhi_epu16(s0, g[4]);
                let answer = _mm256_add_epi16(d[0], v4);
                d[0] = _mm256_add_epi16(d[1], v3);
                d[1] = _mm256_add_epi16(d[2], v2);
                d[2] = _mm256_add_epi16(d[3], v1);
                d[3] = _mm256_add_epi16(d[4], v0);
                d[4] = _mm256_add_epi16(d[5], v1);
                d[5] = _mm256_add_epi16(d[6], v2);
                d[6] = _mm256_add_epi16(d[7], v3);
                d[7] = _mm256_add_epi16(v4, half);
                answer
            }
            _ => unreachable!(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn blur_column_a8_16_avx2<const R: usize>(
        radius_x: usize,
        x_col: usize,
        g: &[__m256i; 5],
        src: &[u8],
        src_rb: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
    ) {
        let half = _mm256_set1_epi16(K_HALF as i16);
        let mut d = [half; 8];
        let mut dst_y = 0usize;

        for y in 0..src_h {
            let off = y * src_rb + x_col;
            let chunk: &[u8; 16] = src[off..off + 16].try_into().unwrap();
            let s0 = _mm256_slli_epi16::<8>(_mm256_cvtepu8_epi16(load_m128i(chunk)));
            let b = blur_y_step_16::<R>(s0, g, half, &mut d);
            let doff = dst_y * dst_rb + radius_x + x_col;
            let out: &mut [u8; 16] = (&mut dst[doff..doff + 16]).try_into().unwrap();
            store_m128i(pack_u16_to_u8_16(_mm256_srli_epi16::<8>(b)), out);
            dst_y += 1;
        }

        for pair in 0..R {
            let off0 = dst_y * dst_rb + radius_x + x_col;
            let out0: &mut [u8; 16] = (&mut dst[off0..off0 + 16]).try_into().unwrap();
            store_m128i(pack_u16_to_u8_16(_mm256_srli_epi16::<8>(d[pair * 2])), out0);
            dst_y += 1;

            let off1 = dst_y * dst_rb + radius_x + x_col;
            let out1: &mut [u8; 16] = (&mut dst[off1..off1 + 16]).try_into().unwrap();
            store_m128i(pack_u16_to_u8_16(_mm256_srli_epi16::<8>(d[pair * 2 + 1])), out1);
            dst_y += 1;
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn blur_y_step_8<const R: usize>(
        s0: __m128i,
        g: &[__m128i; 5],
        half: __m128i,
        d: &mut [__m128i; 8],
    ) -> __m128i {
        match R {
            1 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let answer = _mm_add_epi16(d[0], v1);
                d[0] = _mm_add_epi16(d[1], v0);
                d[1] = _mm_add_epi16(v1, half);
                answer
            }
            2 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                let answer = _mm_add_epi16(d[0], v2);
                d[0] = _mm_add_epi16(d[1], v1);
                d[1] = _mm_add_epi16(d[2], v0);
                d[2] = _mm_add_epi16(d[3], v1);
                d[3] = _mm_add_epi16(v2, half);
                answer
            }
            3 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                let v3 = _mm_mulhi_epu16(s0, g[3]);
                let answer = _mm_add_epi16(d[0], v3);
                d[0] = _mm_add_epi16(d[1], v2);
                d[1] = _mm_add_epi16(d[2], v1);
                d[2] = _mm_add_epi16(d[3], v0);
                d[3] = _mm_add_epi16(d[4], v1);
                d[4] = _mm_add_epi16(d[5], v2);
                d[5] = _mm_add_epi16(v3, half);
                answer
            }
            4 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                let v3 = _mm_mulhi_epu16(s0, g[3]);
                let v4 = _mm_mulhi_epu16(s0, g[4]);
                let answer = _mm_add_epi16(d[0], v4);
                d[0] = _mm_add_epi16(d[1], v3);
                d[1] = _mm_add_epi16(d[2], v2);
                d[2] = _mm_add_epi16(d[3], v1);
                d[3] = _mm_add_epi16(d[4], v0);
                d[4] = _mm_add_epi16(d[5], v1);
                d[5] = _mm_add_epi16(d[6], v2);
                d[6] = _mm_add_epi16(d[7], v3);
                d[7] = _mm_add_epi16(v4, half);
                answer
            }
            _ => unreachable!(),
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_fp88_m128i(dst: &mut [u8], v: __m128i, width: usize) {
        let s = _mm_srli_epi16::<8>(v);
        let p = _mm_packus_epi16(s, s);
        let bytes = _mm_extract_epi64::<0>(p).to_ne_bytes();
        dst[..width].copy_from_slice(&bytes[..width]);
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn blur_column_8_avx2<const R: usize>(
        format: MaskFormat,
        radius_x: usize,
        x_col: usize,
        width: usize,
        g: &[__m128i; 5],
        src: &[u8],
        src_rb: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
    ) {
        let half = _mm_set1_epi16(K_HALF as i16);
        let mut d = [half; 8];
        let mut dst_y = 0usize;

        for y in 0..src_h {
            let row = &src[y * src_rb..];
            let s0 = if format == MaskFormat::A8 && width == 8 {
                let chunk: &[u8; 8] = row[x_col..x_col + 8].try_into().unwrap();
                _mm_slli_epi16::<8>(_mm_cvtepu8_epi16(_mm_cvtsi64_si128(i64::from_ne_bytes(*chunk))))
            } else {
                let mut tmp = [0u8; 8];
                for i in 0..width {
                    tmp[i] = read_src_alpha(format, row, x_col + i);
                }
                _mm_slli_epi16::<8>(_mm_cvtepu8_epi16(_mm_cvtsi64_si128(i64::from_ne_bytes(tmp))))
            };
            let b = blur_y_step_8::<R>(s0, g, half, &mut d);
            let doff = dst_y * dst_rb + radius_x + x_col;
            store_fp88_m128i(&mut dst[doff..doff + width], b, width);
            dst_y += 1;
        }

        for pair in 0..R {
            let off0 = dst_y * dst_rb + radius_x + x_col;
            store_fp88_m128i(&mut dst[off0..off0 + width], d[pair * 2], width);
            dst_y += 1;
            let off1 = dst_y * dst_rb + radius_x + x_col;
            store_fp88_m128i(&mut dst[off1..off1 + width], d[pair * 2 + 1], width);
            dst_y += 1;
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn blur_x_step_2rows<const R: usize>(
        s0: __m256i,
        g: &[__m256i; 5],
        d0: &mut __m256i,
        d8: &mut __m256i,
    ) {
        match R {
            1 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                *d0 = _mm256_add_epi16(*d0, v1);
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<2>(v0));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<14>(v0));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<4>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<12>(v1));
            }
            2 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                *d0 = _mm256_add_epi16(*d0, v2);
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<2>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<14>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<4>(v0));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<12>(v0));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<6>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<10>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<8>(v2));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<8>(v2));
            }
            3 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                let v3 = _mm256_mulhi_epu16(s0, g[3]);
                *d0 = _mm256_add_epi16(*d0, v3);
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<2>(v2));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<14>(v2));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<4>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<12>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<6>(v0));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<10>(v0));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<8>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<8>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<10>(v2));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<6>(v2));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<12>(v3));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<4>(v3));
            }
            4 => {
                let v0 = _mm256_mulhi_epu16(s0, g[0]);
                let v1 = _mm256_mulhi_epu16(s0, g[1]);
                let v2 = _mm256_mulhi_epu16(s0, g[2]);
                let v3 = _mm256_mulhi_epu16(s0, g[3]);
                let v4 = _mm256_mulhi_epu16(s0, g[4]);
                *d0 = _mm256_add_epi16(*d0, v4);
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<2>(v3));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<14>(v3));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<4>(v2));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<12>(v2));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<6>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<10>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<8>(v0));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<8>(v0));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<10>(v1));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<6>(v1));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<12>(v2));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<4>(v2));
                *d0 = _mm256_add_epi16(*d0, _mm256_slli_si256::<14>(v3));
                *d8 = _mm256_add_epi16(*d8, _mm256_srli_si256::<2>(v3));
                *d8 = _mm256_add_epi16(*d8, v4);
            }
            _ => unreachable!(),
        }
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn blur_x_step_1row<const R: usize>(
        s0: __m128i,
        g: &[__m128i; 5],
        d0: &mut __m128i,
        d8: &mut __m128i,
    ) {
        match R {
            1 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                *d0 = _mm_add_epi16(*d0, v1);
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<2>(v0));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<14>(v0));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<4>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<12>(v1));
            }
            2 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                *d0 = _mm_add_epi16(*d0, v2);
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<2>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<14>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<4>(v0));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<12>(v0));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<6>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<10>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<8>(v2));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<8>(v2));
            }
            3 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                let v3 = _mm_mulhi_epu16(s0, g[3]);
                *d0 = _mm_add_epi16(*d0, v3);
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<2>(v2));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<14>(v2));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<4>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<12>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<6>(v0));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<10>(v0));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<8>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<8>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<10>(v2));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<6>(v2));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<12>(v3));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<4>(v3));
            }
            4 => {
                let v0 = _mm_mulhi_epu16(s0, g[0]);
                let v1 = _mm_mulhi_epu16(s0, g[1]);
                let v2 = _mm_mulhi_epu16(s0, g[2]);
                let v3 = _mm_mulhi_epu16(s0, g[3]);
                let v4 = _mm_mulhi_epu16(s0, g[4]);
                *d0 = _mm_add_epi16(*d0, v4);
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<2>(v3));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<14>(v3));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<4>(v2));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<12>(v2));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<6>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<10>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<8>(v0));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<8>(v0));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<10>(v1));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<6>(v1));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<12>(v2));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<4>(v2));
                *d0 = _mm_add_epi16(*d0, _mm_slli_si128::<14>(v3));
                *d8 = _mm_add_epi16(*d8, _mm_srli_si128::<2>(v3));
                *d8 = _mm_add_epi16(*d8, v4);
            }
            _ => unreachable!(),
        }
    }

    #[target_feature(enable = "avx2")]
    fn blur_x_all_rows_avx2<const R: usize>(
        gx: &[u16; GAUSS_ARRAY_MAX],
        dst: &mut [u8],
        dst_rb: usize,
        src_w: usize,
        dst_w: usize,
        dst_h: usize,
    ) {
        let g256 = [
            _mm256_set1_epi16(gx[0] as i16),
            _mm256_set1_epi16(gx[1] as i16),
            _mm256_set1_epi16(gx[2] as i16),
            _mm256_set1_epi16(gx[3] as i16),
            _mm256_set1_epi16(gx[4] as i16),
        ];
        let half256 = _mm256_set1_epi16(K_HALF as i16);

        let mut y = 0usize;
        while y + 2 <= dst_h {
            let (first, rest) = dst[y * dst_rb..].split_at_mut(dst_rb);
            let row0 = &mut first[..dst_w];
            let row1 = &mut rest[..dst_w];

            let mut d0 = half256;
            let mut d8 = half256;
            let mut x = 0usize;

            while x + 8 <= src_w {
                let c0: &[u8; 8] = row0[R + x..R + x + 8].try_into().unwrap();
                let c1: &[u8; 8] = row1[R + x..R + x + 8].try_into().unwrap();
                let s0 = _mm256_slli_epi16::<8>(_mm256_cvtepu8_epi16(_mm_set_epi64x(
                    i64::from_ne_bytes(*c1),
                    i64::from_ne_bytes(*c0),
                )));
                blur_x_step_2rows::<R>(s0, &g256, &mut d0, &mut d8);
                let p = _mm256_packus_epi16(_mm256_srli_epi16::<8>(d0), _mm256_srli_epi16::<8>(d0));
                let b0 = _mm_extract_epi64::<0>(_mm256_castsi256_si128(p)).to_ne_bytes();
                let b1 = _mm_extract_epi64::<0>(_mm256_extracti128_si256::<1>(p)).to_ne_bytes();
                row0[x..x + 8].copy_from_slice(&b0);
                row1[x..x + 8].copy_from_slice(&b1);
                d0 = d8;
                d8 = half256;
                x += 8;
            }

            let src_tail = src_w - x;
            if src_tail > 0 {
                let mut t0 = [0u8; 8];
                let mut t1 = [0u8; 8];
                t0[..src_tail].copy_from_slice(&row0[R + x..R + x + src_tail]);
                t1[..src_tail].copy_from_slice(&row1[R + x..R + x + src_tail]);
                let s0 = _mm256_slli_epi16::<8>(_mm256_cvtepu8_epi16(_mm_set_epi64x(
                    i64::from_ne_bytes(t1),
                    i64::from_ne_bytes(t0),
                )));
                blur_x_step_2rows::<R>(s0, &g256, &mut d0, &mut d8);
                let dst_tail = (dst_w - x).min(8);
                let p = _mm256_packus_epi16(_mm256_srli_epi16::<8>(d0), _mm256_srli_epi16::<8>(d0));
                let b0 = _mm_extract_epi64::<0>(_mm256_castsi256_si128(p)).to_ne_bytes();
                let b1 = _mm_extract_epi64::<0>(_mm256_extracti128_si256::<1>(p)).to_ne_bytes();
                row0[x..x + dst_tail].copy_from_slice(&b0[..dst_tail]);
                row1[x..x + dst_tail].copy_from_slice(&b1[..dst_tail]);
                d0 = d8;
                x += dst_tail;
            }

            let dst_tail = dst_w - x;
            if dst_tail > 0 {
                let p = _mm256_packus_epi16(_mm256_srli_epi16::<8>(d0), _mm256_srli_epi16::<8>(d0));
                let b0 = _mm_extract_epi64::<0>(_mm256_castsi256_si128(p)).to_ne_bytes();
                let b1 = _mm_extract_epi64::<0>(_mm256_extracti128_si256::<1>(p)).to_ne_bytes();
                row0[x..x + dst_tail].copy_from_slice(&b0[..dst_tail]);
                row1[x..x + dst_tail].copy_from_slice(&b1[..dst_tail]);
            }

            y += 2;
        }

        if y < dst_h {
            let g128 = [
                _mm_set1_epi16(gx[0] as i16),
                _mm_set1_epi16(gx[1] as i16),
                _mm_set1_epi16(gx[2] as i16),
                _mm_set1_epi16(gx[3] as i16),
                _mm_set1_epi16(gx[4] as i16),
            ];
            let half128 = _mm_set1_epi16(K_HALF as i16);
            let row = &mut dst[y * dst_rb..y * dst_rb + dst_w];
            let mut d0 = half128;
            let mut d8 = half128;
            let mut x = 0usize;

            while x + 8 <= src_w {
                let c0: &[u8; 8] = row[R + x..R + x + 8].try_into().unwrap();
                let s0 = _mm_slli_epi16::<8>(_mm_cvtepu8_epi16(_mm_cvtsi64_si128(
                    i64::from_ne_bytes(*c0),
                )));
                blur_x_step_1row::<R>(s0, &g128, &mut d0, &mut d8);
                store_fp88_m128i(&mut row[x..x + 8], d0, 8);
                d0 = d8;
                d8 = half128;
                x += 8;
            }

            let src_tail = src_w - x;
            if src_tail > 0 {
                let mut t0 = [0u8; 8];
                t0[..src_tail].copy_from_slice(&row[R + x..R + x + src_tail]);
                let s0 = _mm_slli_epi16::<8>(_mm_cvtepu8_epi16(_mm_cvtsi64_si128(
                    i64::from_ne_bytes(t0),
                )));
                blur_x_step_1row::<R>(s0, &g128, &mut d0, &mut d8);
                let dst_tail = (dst_w - x).min(8);
                store_fp88_m128i(&mut row[x..x + dst_tail], d0, dst_tail);
                d0 = d8;
                x += dst_tail;
            }

            let dst_tail = dst_w - x;
            if dst_tail > 0 {
                store_fp88_m128i(&mut row[x..x + dst_tail], d0, dst_tail);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn blur_y_all_cols_avx2<const R: usize>(
        src_format: MaskFormat,
        radius_x: usize,
        gy: &[u16; GAUSS_ARRAY_MAX],
        src: &[u8],
        src_rb: usize,
        src_w: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
    ) {
        let g256 = [
            _mm256_set1_epi16(gy[0] as i16),
            _mm256_set1_epi16(gy[1] as i16),
            _mm256_set1_epi16(gy[2] as i16),
            _mm256_set1_epi16(gy[3] as i16),
            _mm256_set1_epi16(gy[4] as i16),
        ];
        let g128 = [
            _mm_set1_epi16(gy[0] as i16),
            _mm_set1_epi16(gy[1] as i16),
            _mm_set1_epi16(gy[2] as i16),
            _mm_set1_epi16(gy[3] as i16),
            _mm_set1_epi16(gy[4] as i16),
        ];

        let mut x = 0usize;
        if src_format == MaskFormat::A8 {
            while x + 16 <= src_w {
                blur_column_a8_16_avx2::<R>(radius_x, x, &g256, src, src_rb, src_h, dst, dst_rb);
                x += 16;
            }
        }
        while x + 8 <= src_w {
            blur_column_8_avx2::<R>(
                src_format, radius_x, x, 8, &g128, src, src_rb, src_h, dst, dst_rb,
            );
            x += 8;
        }
        let x_tail = src_w - x;
        if x_tail > 0 {
            blur_column_8_avx2::<R>(
                src_format, radius_x, x, x_tail, &g128, src, src_rb, src_h, dst, dst_rb,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    pub(super) fn small_blur_pixels_avx2(
        sigma_x: f64,
        sigma_y: f64,
        src_format: MaskFormat,
        src: &[u8],
        src_rb: usize,
        src_w: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
        dst_w: usize,
        dst_h: usize,
    ) -> IPoint {
        let filter_x = GaussFilter::new(sigma_x);
        let filter_y = GaussFilter::new(sigma_y);
        let radius_x = filter_x.radius();
        let radius_y = filter_y.radius();

        let mut gauss_x = [0u16; GAUSS_ARRAY_MAX];
        for (i, &d) in filter_x.factors().iter().enumerate() {
            gauss_x[i] = (d * ((1u32 << 16) as f64)).round() as u16;
        }
        let mut gauss_y = [0u16; GAUSS_ARRAY_MAX];
        for (i, &d) in filter_y.factors().iter().enumerate() {
            gauss_y[i] = (d * ((1u32 << 16) as f64)).round() as u16;
        }

        match radius_y {
            0 => {
                if src_format == MaskFormat::A8 {
                    for y in 0..src_h {
                        let s = &src[y * src_rb..y * src_rb + src_w];
                        let d_off = y * dst_rb + radius_x;
                        dst[d_off..d_off + src_w].copy_from_slice(s);
                    }
                } else {
                    for y in 0..src_h {
                        let src_row = &src[y * src_rb..];
                        let dst_off = y * dst_rb + radius_x;
                        for x in 0..src_w {
                            dst[dst_off + x] = read_src_alpha(src_format, src_row, x);
                        }
                    }
                }
            }
            1 => blur_y_all_cols_avx2::<1>(src_format, radius_x, &gauss_y, src, src_rb, src_w, src_h, dst, dst_rb),
            2 => blur_y_all_cols_avx2::<2>(src_format, radius_x, &gauss_y, src, src_rb, src_w, src_h, dst, dst_rb),
            3 => blur_y_all_cols_avx2::<3>(src_format, radius_x, &gauss_y, src, src_rb, src_w, src_h, dst, dst_rb),
            4 => blur_y_all_cols_avx2::<4>(src_format, radius_x, &gauss_y, src, src_rb, src_w, src_h, dst, dst_rb),
            _ => unreachable!(),
        }

        match radius_x {
            0 => {}
            1 => blur_x_all_rows_avx2::<1>(&gauss_x, dst, dst_rb, src_w, dst_w, dst_h),
            2 => blur_x_all_rows_avx2::<2>(&gauss_x, dst, dst_rb, src_w, dst_w, dst_h),
            3 => blur_x_all_rows_avx2::<3>(&gauss_x, dst, dst_rb, src_w, dst_w, dst_h),
            4 => blur_x_all_rows_avx2::<4>(&gauss_x, dst, dst_rb, src_w, dst_w, dst_h),
            _ => unreachable!(),
        }

        IPoint { x: radius_x as i32, y: radius_y as i32 }
    }

    // ------------------------------------------------------------------------
    // Large-sigma (>= 2.0) PlanGauss: 8-line AVX2 with contiguous 8B writes!
    // ------------------------------------------------------------------------

    #[inline]
    #[target_feature(enable = "avx2")]
    fn final_scale_u32x8(sum: __m256i, weight_v: __m256i, k_half: __m256i, shuf: __m256i) -> [u8; 8] {
        let even = _mm256_srli_epi64::<32>(_mm256_add_epi64(_mm256_mul_epu32(sum, weight_v), k_half));
        let odd = _mm256_add_epi64(_mm256_mul_epu32(_mm256_srli_epi64::<32>(sum), weight_v), k_half);
        let blended = _mm256_blend_epi32::<0b1010_1010>(even, odd);
        let p8 = _mm256_shuffle_epi8(blended, shuf);
        let lo = (_mm_cvtsi128_si32(_mm256_castsi256_si128(p8)) as u32).to_ne_bytes();
        let hi = (_mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(p8)) as u32).to_ne_bytes();
        [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]]
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn plan_gauss_8lines_avx2(
        plan: &PlanGauss,
        src_format: MaskFormat,
        src: &[u8],
        src_rb: usize,
        y_start: usize,
        src_len: usize,
        dst: &mut [u8],
        dst_stride: usize,
        dst_count: usize,
        buffer: &mut [[u32; 8]],
    ) {
        let total = plan.buffer_size();
        if total == 0 {
            let n = src_len.min(dst_count);
            for i in 0..n {
                let mut out = [0u8; 8];
                if src_format == MaskFormat::A8 {
                    for r in 0..8 {
                        out[r] = src[(y_start + r) * src_rb + i];
                    }
                } else {
                    for r in 0..8 {
                        out[r] = read_src_alpha(src_format, &src[(y_start + r) * src_rb..], i);
                    }
                }
                let doff = i * dst_stride + y_start;
                dst[doff..doff + 8].copy_from_slice(&out);
            }
            return;
        }

        let p0 = plan.pass0_size;
        let p1 = plan.pass1_size;
        let p2 = plan.pass2_size;
        assert!(p0 > 0 && p1 > 0 && p2 > 0);
        assert!(y_start + 8 <= dst_stride);
        assert!(dst.len() >= dst_count * dst_stride);

        buffer[..total].fill([0; 8]);
        let (b0, rest) = buffer[..total].split_at_mut(p0);
        let (b1, b2) = rest.split_at_mut(p1);

        let weight_v = _mm256_set1_epi32(plan.weight as i32);
        let k_half = _mm256_set1_epi64x(1i64 << 31);
        let shuf = _mm256_setr_epi8(
            0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
            0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
        );
        let vzero = _mm256_setzero_si256();

        let mut c0 = 0usize;
        let mut c1 = 0usize;
        let mut c2 = 0usize;
        let mut sum0 = vzero;
        let mut sum1 = vzero;
        let mut sum2 = vzero;

        let r0 = y_start * src_rb;
        let r1 = r0 + src_rb;
        let r2 = r1 + src_rb;
        let r3 = r2 + src_rb;
        let r4 = r3 + src_rb;
        let r5 = r4 + src_rb;
        let r6 = r5 + src_rb;
        let r7 = r6 + src_rb;

        macro_rules! step_pg {
            ($leading:expr, $dst_row:expr) => {{
                let leading = $leading;
                sum0 = _mm256_add_epi32(sum0, leading);
                sum1 = _mm256_add_epi32(sum1, sum0);
                sum2 = _mm256_add_epi32(sum2, sum1);

                let out = final_scale_u32x8(sum2, weight_v, k_half, shuf);
                $dst_row[y_start..y_start + 8].copy_from_slice(&out);

                let slot2 = &mut b2[c2];
                sum2 = _mm256_sub_epi32(sum2, load_m256i_u32(slot2));
                store_m256i_u32(sum1, slot2);
                c2 += 1;
                if c2 >= b2.len() {
                    c2 = 0;
                }

                let slot1 = &mut b1[c1];
                sum1 = _mm256_sub_epi32(sum1, load_m256i_u32(slot1));
                store_m256i_u32(sum0, slot1);
                c1 += 1;
                if c1 >= b1.len() {
                    c1 = 0;
                }

                let slot0 = &mut b0[c0];
                sum0 = _mm256_sub_epi32(sum0, load_m256i_u32(slot0));
                store_m256i_u32(leading, slot0);
                c0 += 1;
                if c0 >= b0.len() {
                    c0 = 0;
                }
            }};
        }

        let no_change_count = if plan.sliding_window > (src_len as i32) {
            (plan.sliding_window - (src_len as i32)) as usize
        } else {
            0
        };
        let written = src_len + no_change_count;
        let dst_active = &mut dst[..dst_count * dst_stride];

        if src_format == MaskFormat::A8 {
            let s0 = &src[r0..r0 + src_len];
            let s1 = &src[r1..r1 + src_len];
            let s2 = &src[r2..r2 + src_len];
            let s3 = &src[r3..r3 + src_len];
            let s4 = &src[r4..r4 + src_len];
            let s5 = &src[r5..r5 + src_len];
            let s6 = &src[r6..r6 + src_len];
            let s7 = &src[r7..r7 + src_len];

            let mut dst_iter = dst_active.chunks_exact_mut(dst_stride);
            for i in 0..src_len {
                let leading = _mm256_setr_epi32(
                    s0[i] as i32, s1[i] as i32, s2[i] as i32, s3[i] as i32,
                    s4[i] as i32, s5[i] as i32, s6[i] as i32, s7[i] as i32,
                );
                if let Some(drow) = dst_iter.next() {
                    step_pg!(leading, drow);
                }
            }
            for _ in 0..no_change_count {
                if let Some(drow) = dst_iter.next() {
                    step_pg!(vzero, drow);
                }
            }

            // Backward pass from right edge.
            b0.fill([0; 8]);
            b1.fill([0; 8]);
            b2.fill([0; 8]);
            sum0 = vzero;
            sum1 = vzero;
            sum2 = vzero;

            let tail_rows = dst_count.saturating_sub(written);
            if tail_rows > 0 {
                let mut src_idx = src_len;
                for drow in dst_active[written * dst_stride..].chunks_exact_mut(dst_stride).rev() {
                    src_idx -= 1;
                    let leading = _mm256_setr_epi32(
                        s0[src_idx] as i32, s1[src_idx] as i32, s2[src_idx] as i32, s3[src_idx] as i32,
                        s4[src_idx] as i32, s5[src_idx] as i32, s6[src_idx] as i32, s7[src_idx] as i32,
                    );
                    step_pg!(leading, drow);
                }
            }
        } else {
            let mut dst_iter = dst_active.chunks_exact_mut(dst_stride);
            for i in 0..src_len {
                let leading = _mm256_setr_epi32(
                    read_src_alpha(src_format, &src[r0..], i) as i32,
                    read_src_alpha(src_format, &src[r1..], i) as i32,
                    read_src_alpha(src_format, &src[r2..], i) as i32,
                    read_src_alpha(src_format, &src[r3..], i) as i32,
                    read_src_alpha(src_format, &src[r4..], i) as i32,
                    read_src_alpha(src_format, &src[r5..], i) as i32,
                    read_src_alpha(src_format, &src[r6..], i) as i32,
                    read_src_alpha(src_format, &src[r7..], i) as i32,
                );
                if let Some(drow) = dst_iter.next() {
                    step_pg!(leading, drow);
                }
            }
            for _ in 0..no_change_count {
                if let Some(drow) = dst_iter.next() {
                    step_pg!(vzero, drow);
                }
            }

            b0.fill([0; 8]);
            b1.fill([0; 8]);
            b2.fill([0; 8]);
            sum0 = vzero;
            sum1 = vzero;
            sum2 = vzero;

            let tail_rows = dst_count.saturating_sub(written);
            if tail_rows > 0 {
                let mut src_idx = src_len;
                for drow in dst_active[written * dst_stride..].chunks_exact_mut(dst_stride).rev() {
                    src_idx -= 1;
                    let leading = _mm256_setr_epi32(
                        read_src_alpha(src_format, &src[r0..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r1..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r2..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r3..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r4..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r5..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r6..], src_idx) as i32,
                        read_src_alpha(src_format, &src[r7..], src_idx) as i32,
                    );
                    step_pg!(leading, drow);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    pub(super) fn plan_gauss_blur_pixels_avx2(
        sigma_w: f64,
        sigma_h: f64,
        src_format: MaskFormat,
        src: &[u8],
        src_rb: usize,
        src_w: usize,
        src_h: usize,
        dst: &mut [u8],
        dst_rb: usize,
        dst_w: usize,
        dst_h: usize,
    ) -> IPoint {
        let plan_w = PlanGauss::new(sigma_w);
        let plan_h = PlanGauss::new(sigma_h);
        let border_w = plan_w.border();
        let border_h = plan_h.border();

        let tmp_w = src_h;
        let tmp_h = dst_w;
        if tmp_w == 0 || tmp_h > (i32::MAX as usize) / tmp_w {
            return IPoint { x: 0, y: 0 };
        }

        let buffer_size = plan_w.buffer_size().max(plan_h.buffer_size());
        let mut guard = MaskScratchGuard::acquire();
        let scratch = guard.get_mut();
        scratch.buf_u32x8.resize(buffer_size, [0; 8]);
        scratch.buf_u32.resize(buffer_size, 0);
        scratch.tmp.resize(tmp_w * tmp_h, 0);

        let buf8 = &mut scratch.buf_u32x8[..buffer_size];
        let buf1 = &mut scratch.buf_u32[..buffer_size];
        let tmp = &mut scratch.tmp[..tmp_w * tmp_h];

        // Pass 1: Blur horizontally and transpose into tmp (8 rows at a time -> 8B contiguous writes).
        let mut y = 0usize;
        while y + 8 <= src_h {
            plan_gauss_8lines_avx2(
                &plan_w, src_format, src, src_rb, y, src_w, tmp, tmp_w, tmp_h, buf8,
            );
            y += 8;
        }
        while y < src_h {
            let row = &src[y * src_rb..];
            plan_w.blur_line(
                src_w,
                |x| read_src_alpha(src_format, row, x),
                tmp,
                y,
                tmp_w,
                tmp_h,
                buf1,
            );
            y += 1;
        }

        // Pass 2: Blur vertically from tmp and transpose into dst (8 cols at a time -> 8B contiguous writes).
        let mut x = 0usize;
        while x + 8 <= tmp_h {
            plan_gauss_8lines_avx2(
                &plan_h, MaskFormat::A8, tmp, tmp_w, x, tmp_w, dst, dst_rb, dst_h, buf8,
            );
            x += 8;
        }
        while x < tmp_h {
            let row = &tmp[x * tmp_w..x * tmp_w + tmp_w];
            plan_h.blur_line(tmp_w, |i| row[i], dst, x, dst_rb, dst_h, buf1);
            x += 1;
        }

        IPoint { x: border_w, y: border_h }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_no_blur_and_pinning() {
        let f = MaskBlurFilter::new(0.1, 0.1);
        assert!(f.has_no_blur());
        let f2 = MaskBlurFilter::new(1.0 / 3.0, 0.1);
        assert!(!f2.has_no_blur());
        let f3 = MaskBlurFilter::new(0.1, 1.0 / 3.0);
        assert!(f3.has_no_blur());
        let f4 = MaskBlurFilter::new(500.0, 200.0);
        assert_eq!(f4.sigma_w(), 135.0);
        assert_eq!(f4.sigma_h(), 135.0);
    }

    #[test]
    fn test_small_blur_a8_symmetry_and_energy() {
        let filter = MaskBlurFilter::new(1.0, 1.0);
        let border = filter.compute_border();
        assert!(border.x >= 1 && border.x <= 4);

        let src_w = 5usize;
        let src_h = 5usize;
        let mut src = vec![0u8; src_w * src_h];
        src[2 * src_w + 2] = 255;

        let dst_w = src_w + 2 * (border.x as usize);
        let dst_h = src_h + 2 * (border.y as usize);
        let mut dst = vec![0u8; dst_w * dst_h];

        let out_border = filter.blur_pixels(
            MaskFormat::A8,
            &src,
            src_w,
            src_w,
            src_h,
            &mut dst,
            dst_w,
            dst_w,
            dst_h,
        );
        assert_eq!(out_border, border);

        // Peak must be at center and symmetric
        let cx = dst_w / 2;
        let cy = dst_h / 2;
        let center_val = dst[cy * dst_w + cx];
        assert!(center_val > 0);
        assert_eq!(dst[cy * dst_w + cx - 1], dst[cy * dst_w + cx + 1]);
        assert_eq!(dst[(cy - 1) * dst_w + cx], dst[(cy + 1) * dst_w + cx]);

        // Total energy approximately conserved (single 255 impulse)
        let sum: u32 = dst.iter().map(|&v| v as u32).sum();
        assert!(sum >= 240 && sum <= 270, "sum={sum}");
    }

    #[test]
    fn test_plan_gauss_large_sigma_symmetry() {
        let filter = MaskBlurFilter::new(4.0, 4.0);
        let border = filter.compute_border();
        assert!(border.x > 0 && border.y > 0);

        let src_w = 10usize;
        let src_h = 10usize;
        let src = vec![255u8; src_w * src_h];
        let dst_w = src_w + 2 * (border.x as usize);
        let dst_h = src_h + 2 * (border.y as usize);
        let mut dst = vec![0u8; dst_w * dst_h];

        let out_border = filter.blur_pixels(
            MaskFormat::A8,
            &src,
            src_w,
            src_w,
            src_h,
            &mut dst,
            dst_w,
            dst_w,
            dst_h,
        );
        assert_eq!(out_border, border);

        // Horizontal and vertical symmetry of blurred square
        for y in 0..dst_h {
            for x in 0..dst_w {
                assert_eq!(dst[y * dst_w + x], dst[y * dst_w + (dst_w - 1 - x)]);
                assert_eq!(dst[y * dst_w + x], dst[(dst_h - 1 - y) * dst_w + x]);
            }
        }
    }

    #[test]
    fn test_small_and_large_blur_other_formats() {
        // Test BW and ARGB32 and LCD16 formats
        for &sigma in &[0.8, 3.0] {
            let filter = MaskBlurFilter::new(sigma, sigma);
            let b = filter.compute_border();
            let dst_w = 4 + 2 * (b.x as usize);
            let dst_h = 4 + 2 * (b.y as usize);

            let bw = [0xF0u8; 4]; // 4x4 all-ones in top 4 bits
            let mut dst_bw = vec![0u8; dst_w * dst_h];
            filter.blur_pixels(MaskFormat::BW, &bw, 1, 4, 4, &mut dst_bw, dst_w, dst_w, dst_h);

            let a8 = [0xFFu8; 16];
            let mut dst_a8 = vec![0u8; dst_w * dst_h];
            filter.blur_pixels(MaskFormat::A8, &a8, 4, 4, 4, &mut dst_a8, dst_w, dst_w, dst_h);
            assert_eq!(dst_bw, dst_a8);

            let argb_px = 0xFF000000u32.to_ne_bytes();
            let mut argb = Vec::with_capacity(16 * 4);
            for _ in 0..16 {
                argb.extend_from_slice(&argb_px);
            }
            let mut dst_argb = vec![0u8; dst_w * dst_h];
            filter.blur_pixels(
                MaskFormat::ARGB32,
                &argb,
                16,
                4,
                4,
                &mut dst_argb,
                dst_w,
                dst_w,
                dst_h,
            );
            assert_eq!(dst_argb, dst_a8);

            let lcd_px = 0xFFFFu16.to_ne_bytes();
            let mut lcd = Vec::with_capacity(16 * 2);
            for _ in 0..16 {
                lcd.extend_from_slice(&lcd_px);
            }
            let mut dst_lcd = vec![0u8; dst_w * dst_h];
            filter.blur_pixels(
                MaskFormat::LCD16,
                &lcd,
                8,
                4,
                4,
                &mut dst_lcd,
                dst_w,
                dst_w,
                dst_h,
            );
            assert_eq!(dst_lcd, dst_a8);
        }
    }

    #[test]
    fn test_zero_sigma_and_asymmetric_no_panic() {
        let f_zero = MaskBlurFilter::new(0.0, 0.0);
        assert_eq!(f_zero.compute_border(), IPoint { x: 0, y: 0 });
        let src = [10u8, 20, 30, 40];
        let mut dst = [0u8; 4];
        f_zero.blur_pixels(MaskFormat::A8, &src, 2, 2, 2, &mut dst, 2, 2, 2);
        assert_eq!(dst, src);

        let f_asym = MaskBlurFilter::new(0.0, 3.0);
        let b = f_asym.compute_border();
        assert_eq!(b.x, 0);
        assert!(b.y > 0);
        let dst_h = 2 + 2 * (b.y as usize);
        let mut dst_asym = vec![0u8; 2 * dst_h];
        f_asym.blur_pixels(MaskFormat::A8, &src, 2, 2, 2, &mut dst_asym, 2, 2, dst_h);
        assert!(dst_asym.iter().any(|&v| v > 0));
    }
}
