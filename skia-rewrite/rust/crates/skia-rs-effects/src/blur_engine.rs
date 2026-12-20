//! Safe Rust implementation of `SkBlurEngine` & `SkShaderBlurAlgorithm` (`src/core/SkBlurEngine.cpp`):
//! - 1D / 2D Gaussian blur kernel & offset generation
//! - 1D linear-filtering blur kernel & interleaved offset/weight generation
//! - StableKey bucket mapping for known runtime blur effects
//! - CPU blur passes: `GaussianPass` (A8 & 8888), `A8Pass`, `ThreeBoxApproxPass`, `TentPass`
//! - 2D separable pass driver (`eval_blur_passes_a8`, `eval_blur_passes_8888`)
//! - Shader blur fast/strict rect & intermediate pass planning

use crate::path_effects::{float_ceil_to_int, float_floor_to_int};
use skia_rs_geometry::{IRect, ISize, Size, V4, SK_SCALAR_PI};
use std::cell::Cell;

pub const MAX_SAMPLES: usize = 28;
pub const MAX_LINEAR_SIGMA: f32 = 4.0;
pub const MAX_RASTER_SIGMA: f32 = 135.0;

#[inline]
pub fn is_effectively_identity(sigma: f32) -> bool {
    sigma <= 0.03
}

#[inline]
pub fn sigma_to_radius(sigma: f32) -> i32 {
    if is_effectively_identity(sigma) {
        0
    } else {
        float_ceil_to_int(3.0 * sigma)
    }
}

#[inline]
pub fn kernel_width(radius: i32) -> i32 {
    2 * radius + 1
}

#[inline]
pub fn linear_kernel_width(radius: i32) -> i32 {
    radius + 1
}

/// Exact port of `SkBlurEngine::BoxBlurWindow`.
#[inline]
pub fn box_blur_window(sigma: f32) -> i32 {
    let possible = float_floor_to_int(sigma * 3.0 * (2.0 * SK_SCALAR_PI).sqrt() / 4.0 + 0.5);
    possible.max(1)
}

/// Exact port of `SkBlurEngine::A8Pass` window calculation (double precision).
#[inline]
fn a8_box_blur_window(sigma: f32) -> i32 {
    let possible = ((sigma as f64) * 3.0 * (2.0 * std::f64::consts::PI).sqrt() / 4.0 + 0.5)
        .floor() as i32;
    possible.max(1)
}

// ============================================================================
// SkShaderBlurAlgorithm kernel & offset computations
// ============================================================================

/// Exact port of `SkShaderBlurAlgorithm::Compute2DBlurKernel`.
pub fn compute_2d_blur_kernel(sigma: Size, radius: ISize, kernel: &mut [f32]) {
    let width = kernel_width(radius.width) as usize;
    let height = kernel_width(radius.height) as usize;
    let kernel_size = width * height;
    debug_assert!(kernel_size <= kernel.len());

    let two_sigma_sqrd_x = 2.0_f32 * sigma.width * sigma.width;
    let two_sigma_sqrd_y = 2.0_f32 * sigma.height * sigma.height;
    let sigma_x_denom = if radius.width > 0 {
        1.0_f32 / two_sigma_sqrd_x
    } else {
        1.0_f32
    };
    let sigma_y_denom = if radius.height > 0 {
        1.0_f32 / two_sigma_sqrd_y
    } else {
        1.0_f32
    };

    let mut sum = 0.0_f32;
    for x in 0..width {
        let mut x_term = (x as i32 - radius.width) as f32;
        x_term = x_term * x_term * sigma_x_denom;
        for y in 0..height {
            let y_term = (y as i32 - radius.height) as f32;
            let xy_term = (-(x_term + y_term * y_term * sigma_y_denom)).exp();
            kernel[y * width + x] = xy_term;
            sum += xy_term;
        }
    }

    let scale = 1.0_f32 / sum;
    for val in kernel.iter_mut().take(kernel_size) {
        *val *= scale;
    }
    for val in kernel.iter_mut().skip(kernel_size) {
        *val = 0.0;
    }
}

/// Exact port of `SkShaderBlurAlgorithm::Compute1DBlurKernel`.
#[inline]
pub fn compute_1d_blur_kernel(sigma: f32, radius: i32, kernel: &mut [f32]) {
    compute_2d_blur_kernel(
        Size { width: sigma, height: 0.0 },
        ISize { width: radius, height: 0 },
        kernel,
    );
}

/// Exact port of `SkShaderBlurAlgorithm::Compute2DBlurOffsets`.
pub fn compute_2d_blur_offsets(radius: ISize, offsets: &mut [V4; MAX_SAMPLES / 2]) {
    let kernel_area = (kernel_width(radius.width) * kernel_width(radius.height)) as usize;
    debug_assert!(kernel_area <= MAX_SAMPLES);

    let mut flat = [0.0_f32; MAX_SAMPLES * 2];
    let mut i = 0usize;
    for y in -radius.height..=radius.height {
        for x in -radius.width..=radius.width {
            flat[2 * i] = x as f32;
            flat[2 * i + 1] = y as f32;
            i += 1;
        }
    }
    debug_assert_eq!(i, kernel_area);
    let last_valid = 2 * (kernel_area - 1);
    while i < MAX_SAMPLES {
        flat[2 * i] = flat[last_valid];
        flat[2 * i + 1] = flat[last_valid + 1];
        i += 1;
    }
    for k in 0..(MAX_SAMPLES / 2) {
        offsets[k] = V4 {
            x: flat[4 * k],
            y: flat[4 * k + 1],
            z: flat[4 * k + 2],
            w: flat[4 * k + 3],
        };
    }
}

/// Exact port of `SkShaderBlurAlgorithm::Compute1DBlurLinearKernel`.
pub fn compute_1d_blur_linear_kernel(
    sigma: f32,
    radius: i32,
    offsets_and_kernel: &mut [V4; MAX_SAMPLES / 2],
) {
    let get_new_weight = |wi: f32, wj: f32| -> (f32, f32) { (wi + wj, wj / (wi + wj)) };

    const MAX_KERNEL_WIDTH: usize = 2 * (MAX_SAMPLES - 1) + 1;
    let kw = kernel_width(radius) as usize;
    let mut full_kernel = [0.0_f32; MAX_KERNEL_WIDTH];
    compute_1d_blur_kernel(sigma, radius, &mut full_kernel[..kw]);

    let mut kernel = [0.0_f32; MAX_SAMPLES];
    let mut offsets = [0.0_f32; MAX_SAMPLES];

    let half_size = linear_kernel_width(radius) as usize;
    let half_radius = half_size / 2;
    let mut low_index = half_radius as i32 - 1;
    let mut index = radius as usize;

    if (radius & 1) != 0 {
        let (w, off) = get_new_weight(full_kernel[index] * 0.5, full_kernel[index + 1]);
        kernel[half_radius] = w;
        offsets[half_radius] = off;
        kernel[low_index as usize] = w;
        offsets[low_index as usize] = -off;
        index += 1;
        low_index -= 1;
    } else {
        kernel[half_radius] = full_kernel[index];
        offsets[half_radius] = 0.0;
    }
    index += 1;

    let mut i = half_radius + 1;
    while i < half_size {
        let (w, mut off) = get_new_weight(full_kernel[index], full_kernel[index + 1]);
        off += (index as i32 - radius) as f32;
        kernel[i] = w;
        offsets[i] = off;
        kernel[low_index as usize] = w;
        offsets[low_index as usize] = -off;
        index += 2;
        i += 1;
        low_index -= 1;
    }

    for slot in kernel.iter_mut().skip(half_size) {
        *slot = 0.0;
    }
    let last_off = offsets[half_size - 1];
    for slot in offsets.iter_mut().skip(half_size) {
        *slot = last_off;
    }

    for k in 0..(MAX_SAMPLES / 2) {
        offsets_and_kernel[k] = V4 {
            x: offsets[2 * k],
            y: kernel[2 * k],
            z: offsets[2 * k + 1],
            w: kernel[2 * k + 1],
        };
    }
}

/// Exact port of `to_stablekey` offset calculation in `SkBlurEngine.cpp`.
pub fn stable_key_offset(kernel_width: i32) -> u32 {
    match kernel_width {
        2..=4 => 0,
        5..=8 => 1,
        9..=12 => 2,
        13..=16 => 3,
        17..=20 => 4,
        21..=28 => 5,
        _ => 0,
    }
}

// ============================================================================
// ShaderBlurAlgorithm rect planning
// ============================================================================

/// Result of `plan_render_blur_rects` matching `SkShaderBlurAlgorithm::renderBlur`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderBlurPlan {
    pub fast_dst_rect: IRect,
    pub fast_tile_mode: i32,
    pub strict_border_count: i32,
    pub strict_borders: [IRect; 4],
}

/// Plans fast interior draw and up to 4 strict border draws for `SkShaderBlurAlgorithm::renderBlur`.
/// `tile_mode`: 0 = Clamp, 1 = Repeat, 2 = Mirror, 3 = Decal (`SkTileMode`).
pub fn plan_render_blur_rects(
    src_rect: IRect,
    backing_dims: ISize,
    radii: ISize,
    dst_rect: IRect,
    tile_mode: i32,
) -> RenderBlurPlan {
    let safe_src_rect = IRect::make_ltrb(
        src_rect.left + radii.width,
        src_rect.top + radii.height,
        src_rect.right - radii.width,
        src_rect.bottom - radii.height,
    );
    let mut fast_dst_rect = dst_rect;
    let backing_rect = IRect::make_ltrb(0, 0, backing_dims.width, backing_dims.height);

    if src_rect != backing_rect {
        let mut inter = IRect::make_ltrb(0, 0, 0, 0);
        if inter.intersect_pair(fast_dst_rect, safe_src_rect) {
            fast_dst_rect = inter;
            if fast_dst_rect != dst_rect
                && (fast_dst_rect.width() as i64) * (fast_dst_rect.height() as i64) < 128 * 128
            {
                fast_dst_rect = IRect::make_ltrb(0, 0, 0, 0);
            }
        } else {
            fast_dst_rect = IRect::make_ltrb(0, 0, 0, 0);
        }
    }

    let untiled_src_rect = IRect::make_ltrb(
        src_rect.left + 1,
        src_rect.top + 1,
        src_rect.right - 1,
        src_rect.bottom - 1,
    );
    let contains_fast = !untiled_src_rect.is_empty()
        && !fast_dst_rect.is_empty()
        && untiled_src_rect.left <= fast_dst_rect.left
        && untiled_src_rect.top <= fast_dst_rect.top
        && untiled_src_rect.right >= fast_dst_rect.right
        && untiled_src_rect.bottom >= fast_dst_rect.bottom;
    let fast_tile_mode = if contains_fast { 0 /* Clamp */ } else { tile_mode };

    let mut strict_borders = [IRect::make_ltrb(0, 0, 0, 0); 4];
    let mut strict_border_count = 0i32;

    if fast_dst_rect.is_empty() {
        strict_borders[0] = dst_rect;
        strict_border_count = 1;
    } else if fast_dst_rect != dst_rect {
        let candidates = [
            IRect::make_ltrb(dst_rect.left, dst_rect.top, fast_dst_rect.left, dst_rect.bottom),
            IRect::make_ltrb(fast_dst_rect.right, dst_rect.top, dst_rect.right, dst_rect.bottom),
            IRect::make_ltrb(fast_dst_rect.left, dst_rect.top, fast_dst_rect.right, fast_dst_rect.top),
            IRect::make_ltrb(fast_dst_rect.left, fast_dst_rect.bottom, fast_dst_rect.right, dst_rect.bottom),
        ];
        for r in candidates {
            if !r.is_empty() {
                strict_borders[strict_border_count as usize] = r;
                strict_border_count += 1;
            }
        }
    }

    RenderBlurPlan {
        fast_dst_rect,
        fast_tile_mode,
        strict_border_count,
        strict_borders,
    }
}

/// Computes `intermediateDstRect` for the X pass of a 2-pass 1D shader blur in
/// `SkShaderBlurAlgorithm::blur`. Returns `None` if the intermediate rect becomes empty.
pub fn plan_shader_blur_intermediate_dst(
    src_rect: IRect,
    dst_rect: IRect,
    radius_y: i32,
    tile_mode: i32,
) -> Option<IRect> {
    let mut intermediate = dst_rect;
    if radius_y > 0 {
        // Repeat = 1, Mirror = 2
        if tile_mode == 1 || tile_mode == 2 {
            let period = src_rect.height() * if tile_mode == 2 { 2 } else { 1 };
            if (dst_rect.top - src_rect.top).abs() % period != 0
                || dst_rect.height() != src_rect.height()
            {
                intermediate.top -= radius_y;
                intermediate.bottom += radius_y;
            }
        } else {
            intermediate.top -= radius_y;
            intermediate.bottom += radius_y;
            intermediate.top = intermediate.top.max(src_rect.top);
            intermediate.bottom = intermediate.bottom.min(src_rect.bottom);
            if intermediate.top >= intermediate.bottom {
                return None;
            }
        }
    }
    Some(intermediate)
}

// ============================================================================
// RasterBlurEngine passes (GaussianPass, A8Pass, ThreeBoxApproxPass, TentPass)
// ============================================================================

/// Exact mirror of `skvx::ScaledDividerU32`.
#[derive(Debug, Clone, Copy)]
struct ScaledDividerU32 {
    divisor_factor: u32,
    half: u32,
}

impl ScaledDividerU32 {
    #[inline]
    fn new(divisor: u32) -> Self {
        debug_assert!(divisor > 1);
        let factor = ((1.0_f64 / (divisor as f64)) * ((1u64 << 32) as f64)).round() as u32;
        Self {
            divisor_factor: factor,
            half: (divisor + 1) >> 1,
        }
    }

    #[inline]
    fn divide(&self, numerator: u32) -> u32 {
        (((numerator as u64) * (self.divisor_factor as u64)) >> 32) as u32
    }

    #[inline]
    fn half(&self) -> u32 {
        self.half
    }
}

/// Computes the window size for an A8 pass on a single axis (`RasterA8BlurAlgorithm`).
#[inline]
pub fn raster_a8_window(sigma: f32) -> i32 {
    if sigma < 2.0 {
        2 * sigma_to_radius(sigma) + 1
    } else {
        a8_box_blur_window(sigma)
    }
}

/// Computes the window size for an 8888 pass on a single axis (`Raster8888BlurAlgorithm`).
#[inline]
pub fn raster_8888_window(sigma: f32) -> i32 {
    if sigma < 2.0 {
        return 2 * sigma_to_radius(sigma) + 1;
    }
    let w = box_blur_window(sigma);
    if w < 255 {
        w
    } else {
        3 * w / 2
    }
}

const MAX_GAUSSIAN_WINDOW: usize = 13;
const MAX_TLS_SCRATCH_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct BlurScratch {
    pad_f: Vec<f32>,
    ring_u32x8: Vec<[u32; 8]>,
    ring_u32x4: Vec<[u32; 4]>,
    ring_u32: Vec<u32>,
    col_a8: Vec<u8>,
    col_rgba: Vec<[u8; 4]>,
}

impl BlurScratch {
    #[inline]
    fn trim_to_cap(&mut self) {
        if self.pad_f.capacity() * 4 > MAX_TLS_SCRATCH_BYTES {
            self.pad_f = Vec::new();
        }
        if self.ring_u32x8.capacity() * 32 > MAX_TLS_SCRATCH_BYTES {
            self.ring_u32x8 = Vec::new();
        }
        if self.ring_u32x4.capacity() * 16 > MAX_TLS_SCRATCH_BYTES {
            self.ring_u32x4 = Vec::new();
        }
        if self.ring_u32.capacity() * 4 > MAX_TLS_SCRATCH_BYTES {
            self.ring_u32 = Vec::new();
        }
        if self.col_a8.capacity() > MAX_TLS_SCRATCH_BYTES {
            self.col_a8 = Vec::new();
        }
        if self.col_rgba.capacity() * 4 > MAX_TLS_SCRATCH_BYTES {
            self.col_rgba = Vec::new();
        }
    }
}

thread_local! {
    static BLUR_SCRATCH: Cell<Option<BlurScratch>> = const { Cell::new(None) };
}

struct BlurScratchGuard(Option<BlurScratch>);

impl BlurScratchGuard {
    #[inline]
    fn acquire() -> Self {
        let s = BLUR_SCRATCH
            .with(|cell| cell.take())
            .unwrap_or_default();
        Self(Some(s))
    }

    #[inline]
    fn get_mut(&mut self) -> &mut BlurScratch {
        self.0.as_mut().unwrap()
    }
}

impl Drop for BlurScratchGuard {
    fn drop(&mut self) {
        if let Some(mut s) = self.0.take() {
            s.trim_to_cap();
            BLUR_SCRATCH.with(|cell| {
                if cell.take().is_none() {
                    cell.set(Some(s));
                }
            });
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct BlurLineSchedule {
    leading_zeros: usize,
    preload_src: usize,
    preload_zeros: usize,
    main_count: usize,
    drain_count: usize,
}

#[inline]
fn compute_blur_schedule(
    border: i32,
    src_left: i32,
    src_right: i32,
    dst_right: i32,
) -> BlurLineSchedule {
    let src_start = src_left - border;
    let src_end = src_right - border;
    let dst_end = dst_right;
    let mut src_idx = src_start;
    let mut dst_idx = 0i32;

    let mut leading_zeros = 0usize;
    let mut preload_src = 0usize;
    let mut preload_zeros = 0usize;

    if dst_idx < src_idx {
        let common_end = src_idx.min(dst_end);
        if dst_idx < common_end {
            leading_zeros = (common_end - dst_idx) as usize;
            dst_idx = common_end;
        }
    } else if src_idx < dst_idx {
        let common_end = dst_idx.min(src_end);
        if src_idx < common_end {
            preload_src = (common_end - src_idx) as usize;
            src_idx = common_end;
        }
        if src_idx < dst_idx {
            preload_zeros = (dst_idx - src_idx) as usize;
        }
    }

    let common_end = dst_end.min(src_end);
    let mut main_count = 0usize;
    if dst_idx < common_end {
        main_count = (common_end - dst_idx) as usize;
        dst_idx = common_end;
    }

    let drain_count = if dst_idx < dst_end {
        (dst_end - dst_idx) as usize
    } else {
        0
    };

    BlurLineSchedule {
        leading_zeros,
        preload_src,
        preload_zeros,
        main_count,
        drain_count,
    }
}

/// Generic 1D pass driver matching `Pass::blur` in `SkBlurEngine.cpp`.
trait BlurPass1D<P: Copy + Default> {
    fn border(&self) -> i32;
    fn start_blur(&mut self);
    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[P], usize, usize)>,
        dst: Option<(&mut [P], usize, usize)>,
    );

    fn blur_line(
        &mut self,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[P],
        mut src_pos: usize,
        src_stride: usize,
        dst: &mut [P],
        mut dst_pos: usize,
        dst_stride: usize,
    ) {
        self.start_blur();
        let sched = compute_blur_schedule(self.border(), src_left, src_right, dst_right);

        for _ in 0..sched.leading_zeros {
            dst[dst_pos] = P::default();
            dst_pos += dst_stride;
        }
        if sched.preload_src > 0 {
            self.blur_segment(sched.preload_src, Some((src, src_pos, src_stride)), None);
            src_pos += sched.preload_src * src_stride;
        }
        if sched.preload_zeros > 0 {
            self.blur_segment(sched.preload_zeros, None, None);
        }
        if sched.main_count > 0 {
            self.blur_segment(
                sched.main_count,
                Some((src, src_pos, src_stride)),
                Some((dst, dst_pos, dst_stride)),
            );
            dst_pos += sched.main_count * dst_stride;
        }
        if sched.drain_count > 0 {
            self.blur_segment(sched.drain_count, None, Some((dst, dst_pos, dst_stride)));
        }
    }
}

struct GaussianPassA8 {
    radius: i32,
    window: usize,
    kernel: [f32; MAX_GAUSSIAN_WINDOW],
    src_buf: [f32; 2 * MAX_GAUSSIAN_WINDOW],
    base: usize,
}

impl GaussianPassA8 {
    fn new(sigma: f32) -> Self {
        let radius = sigma_to_radius(sigma);
        let window = (2 * radius + 1) as usize;
        debug_assert!(window <= MAX_GAUSSIAN_WINDOW);
        let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
        compute_1d_blur_kernel(sigma, radius, &mut kernel[..window]);
        Self {
            radius,
            window,
            kernel,
            src_buf: [0.0_f32; 2 * MAX_GAUSSIAN_WINDOW],
            base: 0,
        }
    }
}

impl BlurPass1D<u8> for GaussianPassA8 {
    fn border(&self) -> i32 {
        self.radius
    }

    fn start_blur(&mut self) {
        self.src_buf[..2 * self.window].fill(0.0);
        self.base = 0;
    }

    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[u8], usize, usize)>,
        dst: Option<(&mut [u8], usize, usize)>,
    ) {
        let w = self.window;
        let mut base = self.base;
        let kernel = &self.kernel[..w];
        let (src_slice, mut sp, ss) = match src {
            Some((s, p, st)) => (Some(s), p, st),
            None => (None, 0, 0),
        };
        let (mut dst_slice, mut dp, ds) = match dst {
            Some((d, p, st)) => (Some(d), p, st),
            None => (None, 0, 0),
        };

        for _ in 0..n {
            let leading = match src_slice {
                Some(s) => {
                    let v = (s[sp] as f32) * (1.0_f32 / 255.0_f32);
                    sp += ss;
                    v
                }
                None => 0.0_f32,
            };
            let write_idx = if base == 0 { w - 1 } else { base - 1 };
            self.src_buf[write_idx] = leading;
            self.src_buf[write_idx + w] = leading;

            if let Some(ref mut d) = dst_slice {
                let win = &self.src_buf[base..base + w];
                let mut sum = 0.0_f32;
                for i in 0..w {
                    sum += win[i] * kernel[i];
                }
                d[dp] = (sum * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8;
                dp += ds;
            }
            base += 1;
            if base == w {
                base = 0;
            }
        }
        self.base = base;
    }
}

struct A8BoxPass {
    border: i32,
    weight: u64,
    buf0: Vec<u32>,
    buf1: Vec<u32>,
    buf2: Vec<u32>,
    c0: usize,
    c1: usize,
    c2: usize,
    sum0: u32,
    sum1: u32,
    sum2: u32,
}

impl A8BoxPass {
    fn new(window: i32) -> Self {
        let p0 = (window - 1) as usize;
        let p1 = (window - 1) as usize;
        let p2 = if (window & 1) == 1 {
            (window - 1) as usize
        } else {
            window as usize
        };
        let border = if (window & 1) == 1 {
            3 * ((window - 1) / 2)
        } else {
            3 * (window / 2) - 1
        };
        let w2 = (window as i64) * (window as i64);
        let w3 = w2 * (window as i64);
        let divisor = if (window & 1) == 1 { w3 } else { w3 + w2 };
        let weight = ((1.0 / (divisor as f64)) * ((1u64 << 32) as f64)).round() as u64;

        Self {
            border,
            weight,
            buf0: vec![0u32; p0],
            buf1: vec![0u32; p1],
            buf2: vec![0u32; p2],
            c0: 0,
            c1: 0,
            c2: 0,
            sum0: 0,
            sum1: 0,
            sum2: 0,
        }
    }

    #[inline]
    fn final_scale(&self, sum: u32) -> u8 {
        const K_HALF: u64 = 1u64 << 31;
        ((self.weight.wrapping_mul(sum as u64).wrapping_add(K_HALF)) >> 32) as u8
    }

    #[inline]
    fn process_value(&mut self, leading: u32) -> u8 {
        self.sum0 = self.sum0.wrapping_add(leading);
        self.sum1 = self.sum1.wrapping_add(self.sum0);
        self.sum2 = self.sum2.wrapping_add(self.sum1);

        let blurred = self.final_scale(self.sum2);

        self.sum2 = self.sum2.wrapping_sub(self.buf2[self.c2]);
        self.buf2[self.c2] = self.sum1;
        self.c2 += 1;
        if self.c2 >= self.buf2.len() {
            self.c2 = 0;
        }

        self.sum1 = self.sum1.wrapping_sub(self.buf1[self.c1]);
        self.buf1[self.c1] = self.sum0;
        self.c1 += 1;
        if self.c1 >= self.buf1.len() {
            self.c1 = 0;
        }

        self.sum0 = self.sum0.wrapping_sub(self.buf0[self.c0]);
        self.buf0[self.c0] = leading;
        self.c0 += 1;
        if self.c0 >= self.buf0.len() {
            self.c0 = 0;
        }

        blurred
    }
}

impl BlurPass1D<u8> for A8BoxPass {
    fn border(&self) -> i32 {
        self.border
    }

    fn start_blur(&mut self) {
        self.sum0 = 0;
        self.sum1 = 0;
        self.sum2 = 0;
        self.buf0.fill(0);
        self.buf1.fill(0);
        self.buf2.fill(0);
        self.c0 = 0;
        self.c1 = 0;
        self.c2 = 0;
    }

    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[u8], usize, usize)>,
        dst: Option<(&mut [u8], usize, usize)>,
    ) {
        match (src, dst) {
            (None, None) => {
                for _ in 0..n {
                    let _ = self.process_value(0);
                }
            }
            (Some((s, mut sp, ss)), None) => {
                for _ in 0..n {
                    let _ = self.process_value(s[sp] as u32);
                    sp += ss;
                }
            }
            (None, Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    d[dp] = self.process_value(0);
                    dp += ds;
                }
            }
            (Some((s, mut sp, ss)), Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    d[dp] = self.process_value(s[sp] as u32);
                    sp += ss;
                    dp += ds;
                }
            }
        }
    }
}

struct GaussianPass8888 {
    radius: i32,
    window: usize,
    kernel: [f32; MAX_GAUSSIAN_WINDOW],
    src_buf: [[f32; 4]; 2 * MAX_GAUSSIAN_WINDOW],
    base: usize,
}

impl GaussianPass8888 {
    fn new(sigma: f32) -> Self {
        let radius = sigma_to_radius(sigma);
        let window = (2 * radius + 1) as usize;
        debug_assert!(window <= MAX_GAUSSIAN_WINDOW);
        let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
        compute_1d_blur_kernel(sigma, radius, &mut kernel[..window]);
        Self {
            radius,
            window,
            kernel,
            src_buf: [[0.0_f32; 4]; 2 * MAX_GAUSSIAN_WINDOW],
            base: 0,
        }
    }
}

impl BlurPass1D<[u8; 4]> for GaussianPass8888 {
    fn border(&self) -> i32 {
        self.radius
    }

    fn start_blur(&mut self) {
        self.src_buf[..2 * self.window].fill([0.0_f32; 4]);
        self.base = 0;
    }

    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[[u8; 4]], usize, usize)>,
        dst: Option<(&mut [[u8; 4]], usize, usize)>,
    ) {
        let w = self.window;
        let mut base = self.base;
        let kernel = &self.kernel[..w];
        let (src_slice, mut sp, ss) = match src {
            Some((s, p, st)) => (Some(s), p, st),
            None => (None, 0, 0),
        };
        let (mut dst_slice, mut dp, ds) = match dst {
            Some((d, p, st)) => (Some(d), p, st),
            None => (None, 0, 0),
        };

        for _ in 0..n {
            let leading = match src_slice {
                Some(s) => {
                    let px = s[sp];
                    sp += ss;
                    [
                        (px[0] as f32) * (1.0_f32 / 255.0_f32),
                        (px[1] as f32) * (1.0_f32 / 255.0_f32),
                        (px[2] as f32) * (1.0_f32 / 255.0_f32),
                        (px[3] as f32) * (1.0_f32 / 255.0_f32),
                    ]
                }
                None => [0.0_f32; 4],
            };
            let write_idx = if base == 0 { w - 1 } else { base - 1 };
            self.src_buf[write_idx] = leading;
            self.src_buf[write_idx + w] = leading;

            if let Some(ref mut d) = dst_slice {
                let win = &self.src_buf[base..base + w];
                let mut sum = [0.0_f32; 4];
                for i in 0..w {
                    let k = kernel[i];
                    sum[0] += win[i][0] * k;
                    sum[1] += win[i][1] * k;
                    sum[2] += win[i][2] * k;
                    sum[3] += win[i][3] * k;
                }
                d[dp] = [
                    (sum[0] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                    (sum[1] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                    (sum[2] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                    (sum[3] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                ];
                dp += ds;
            }
            base += 1;
            if base == w {
                base = 0;
            }
        }
        self.base = base;
    }
}

struct ThreeBoxPass8888 {
    border: i32,
    divider: ScaledDividerU32,
    buf0: Vec<[u32; 4]>,
    buf1: Vec<[u32; 4]>,
    buf2: Vec<[u32; 4]>,
    c0: usize,
    c1: usize,
    c2: usize,
    sum0: [u32; 4],
    sum1: [u32; 4],
    sum2: [u32; 4],
}

impl ThreeBoxPass8888 {
    fn new(window: i32) -> Self {
        let p = (window - 1) as usize;
        let p2 = if (window & 1) == 1 { p } else { p + 1 };
        let border = if (window & 1) == 1 {
            3 * ((window - 1) / 2)
        } else {
            3 * (window / 2) - 1
        };
        let w2 = window * window;
        let w3 = w2 * window;
        let divisor = if (window & 1) == 1 { w3 } else { w3 + w2 } as u32;
        Self {
            border,
            divider: ScaledDividerU32::new(divisor),
            buf0: vec![[0u32; 4]; p],
            buf1: vec![[0u32; 4]; p],
            buf2: vec![[0u32; 4]; p2],
            c0: 0,
            c1: 0,
            c2: 0,
            sum0: [0; 4],
            sum1: [0; 4],
            sum2: [0; 4],
        }
    }

    #[inline]
    fn process_value(&mut self, leading: [u32; 4]) -> [u8; 4] {
        let mut out = [0u8; 4];
        for c in 0..4 {
            self.sum0[c] = self.sum0[c].wrapping_add(leading[c]);
            self.sum1[c] = self.sum1[c].wrapping_add(self.sum0[c]);
            self.sum2[c] = self.sum2[c].wrapping_add(self.sum1[c]);
            out[c] = self.divider.divide(self.sum2[c]) as u8;
            self.sum2[c] = self.sum2[c].wrapping_sub(self.buf2[self.c2][c]);
            self.buf2[self.c2][c] = self.sum1[c];
            self.sum1[c] = self.sum1[c].wrapping_sub(self.buf1[self.c1][c]);
            self.buf1[self.c1][c] = self.sum0[c];
            self.sum0[c] = self.sum0[c].wrapping_sub(self.buf0[self.c0][c]);
            self.buf0[self.c0][c] = leading[c];
        }
        self.c2 += 1;
        if self.c2 >= self.buf2.len() {
            self.c2 = 0;
        }
        self.c1 += 1;
        if self.c1 >= self.buf1.len() {
            self.c1 = 0;
        }
        self.c0 += 1;
        if self.c0 >= self.buf0.len() {
            self.c0 = 0;
        }
        out
    }
}

impl BlurPass1D<[u8; 4]> for ThreeBoxPass8888 {
    fn border(&self) -> i32 {
        self.border
    }

    fn start_blur(&mut self) {
        self.sum0 = [0; 4];
        self.sum1 = [0; 4];
        let h = self.divider.half();
        self.sum2 = [h; 4];
        self.buf0.fill([0; 4]);
        self.buf1.fill([0; 4]);
        self.buf2.fill([0; 4]);
        self.c0 = 0;
        self.c1 = 0;
        self.c2 = 0;
    }

    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[[u8; 4]], usize, usize)>,
        dst: Option<(&mut [[u8; 4]], usize, usize)>,
    ) {
        match (src, dst) {
            (None, None) => {
                for _ in 0..n {
                    let _ = self.process_value([0; 4]);
                }
            }
            (Some((s, mut sp, ss)), None) => {
                for _ in 0..n {
                    let px = s[sp];
                    let _ = self.process_value([px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32]);
                    sp += ss;
                }
            }
            (None, Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    d[dp] = self.process_value([0; 4]);
                    dp += ds;
                }
            }
            (Some((s, mut sp, ss)), Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    let px = s[sp];
                    d[dp] = self.process_value([px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32]);
                    sp += ss;
                    dp += ds;
                }
            }
        }
    }
}

struct TentPass8888 {
    border: i32,
    divider: ScaledDividerU32,
    buf0: Vec<[u32; 4]>,
    buf1: Vec<[u32; 4]>,
    c0: usize,
    c1: usize,
    sum0: [u32; 4],
    sum1: [u32; 4],
}

impl TentPass8888 {
    fn new(window: i32) -> Self {
        let p = (window - 1) as usize;
        let border = window - 1;
        let divisor = (window as u32) * (window as u32);
        Self {
            border,
            divider: ScaledDividerU32::new(divisor),
            buf0: vec![[0u32; 4]; p],
            buf1: vec![[0u32; 4]; p],
            c0: 0,
            c1: 0,
            sum0: [0; 4],
            sum1: [0; 4],
        }
    }

    #[inline]
    fn process_value(&mut self, leading: [u32; 4]) -> [u8; 4] {
        let mut out = [0u8; 4];
        for c in 0..4 {
            self.sum0[c] = self.sum0[c].wrapping_add(leading[c]);
            self.sum1[c] = self.sum1[c].wrapping_add(self.sum0[c]);
            out[c] = self.divider.divide(self.sum1[c]) as u8;
            self.sum1[c] = self.sum1[c].wrapping_sub(self.buf1[self.c1][c]);
            self.buf1[self.c1][c] = self.sum0[c];
            self.sum0[c] = self.sum0[c].wrapping_sub(self.buf0[self.c0][c]);
            self.buf0[self.c0][c] = leading[c];
        }
        self.c1 += 1;
        if self.c1 >= self.buf1.len() {
            self.c1 = 0;
        }
        self.c0 += 1;
        if self.c0 >= self.buf0.len() {
            self.c0 = 0;
        }
        out
    }
}

impl BlurPass1D<[u8; 4]> for TentPass8888 {
    fn border(&self) -> i32 {
        self.border
    }

    fn start_blur(&mut self) {
        self.sum0 = [0; 4];
        let h = self.divider.half();
        self.sum1 = [h; 4];
        self.buf0.fill([0; 4]);
        self.buf1.fill([0; 4]);
        self.c0 = 0;
        self.c1 = 0;
    }

    fn blur_segment(
        &mut self,
        n: usize,
        src: Option<(&[[u8; 4]], usize, usize)>,
        dst: Option<(&mut [[u8; 4]], usize, usize)>,
    ) {
        match (src, dst) {
            (None, None) => {
                for _ in 0..n {
                    let _ = self.process_value([0; 4]);
                }
            }
            (Some((s, mut sp, ss)), None) => {
                for _ in 0..n {
                    let px = s[sp];
                    let _ = self.process_value([px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32]);
                    sp += ss;
                }
            }
            (None, Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    d[dp] = self.process_value([0; 4]);
                    dp += ds;
                }
            }
            (Some((s, mut sp, ss)), Some((d, mut dp, ds))) => {
                for _ in 0..n {
                    let px = s[sp];
                    d[dp] = self.process_value([px[0] as u32, px[1] as u32, px[2] as u32, px[3] as u32]);
                    sp += ss;
                    dp += ds;
                }
            }
        }
    }
}

enum A8PassKind {
    Gaussian(GaussianPassA8),
    Box(A8BoxPass),
}

impl A8PassKind {
    fn new(sigma: f32) -> Self {
        if sigma < 2.0 {
            Self::Gaussian(GaussianPassA8::new(sigma))
        } else {
            Self::Box(A8BoxPass::new(a8_box_blur_window(sigma)))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blur_line(
        &mut self,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[u8],
        src_pos: usize,
        src_stride: usize,
        dst: &mut [u8],
        dst_pos: usize,
        dst_stride: usize,
    ) {
        match self {
            Self::Gaussian(p) => p.blur_line(
                src_left, src_right, dst_right, src, src_pos, src_stride, dst, dst_pos, dst_stride,
            ),
            Self::Box(p) => p.blur_line(
                src_left, src_right, dst_right, src, src_pos, src_stride, dst, dst_pos, dst_stride,
            ),
        }
    }
}

enum RgbaPassKind {
    Gaussian(GaussianPass8888),
    ThreeBox(ThreeBoxPass8888),
    Tent(TentPass8888),
}

impl RgbaPassKind {
    fn new(sigma: f32) -> Self {
        if sigma < 2.0 {
            return Self::Gaussian(GaussianPass8888::new(sigma));
        }
        let w = box_blur_window(sigma);
        if w < 255 {
            Self::ThreeBox(ThreeBoxPass8888::new(w))
        } else {
            Self::Tent(TentPass8888::new(3 * w / 2))
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn blur_line(
        &mut self,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[[u8; 4]],
        src_pos: usize,
        src_stride: usize,
        dst: &mut [[u8; 4]],
        dst_pos: usize,
        dst_stride: usize,
    ) {
        match self {
            Self::Gaussian(p) => p.blur_line(
                src_left, src_right, dst_right, src, src_pos, src_stride, dst, dst_pos, dst_stride,
            ),
            Self::ThreeBox(p) => p.blur_line(
                src_left, src_right, dst_right, src, src_pos, src_stride, dst, dst_pos, dst_stride,
            ),
            Self::Tent(p) => p.blur_line(
                src_left, src_right, dst_right, src, src_pos, src_stride, dst, dst_pos, dst_stride,
            ),
        }
    }
}

#[cfg_attr(target_arch = "x86_64", cold)]
#[allow(clippy::too_many_arguments)]
fn eval_blur_passes_a8_scalar(
    sigma: Size,
    src: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
    scratch: &mut BlurScratch,
) {
    let win_x = raster_a8_window(sigma.width);
    let win_y = raster_a8_window(sigma.height);

    let mut src_bounds = original_src_bounds;
    let mut dst_bounds = allocated_dst_bounds;

    let mut loop_start = src_bounds.left.max(dst_bounds.left);
    let mut loop_end = src_bounds.right.min(dst_bounds.right);
    let mut dst_y_offset = 0usize;
    let mut y_from_dst = false;

    if win_x > 1 {
        let y_start = src_bounds.top.max(dst_bounds.top);
        let y_end = src_bounds.bottom.min(dst_bounds.bottom);
        if y_start < y_end {
            let mut pass_x = A8PassKind::new(sigma.width);
            let mut src_off = ((y_start - src_bounds.top) as usize) * src_row_pixels;
            let mut dst_off = ((y_start - dst_bounds.top) as usize) * dst_row_pixels;
            for _ in y_start..y_end {
                pass_x.blur_line(
                    src_bounds.left - dst_bounds.left,
                    src_bounds.right - dst_bounds.left,
                    dst_bounds.width(),
                    src,
                    src_off,
                    1,
                    dst,
                    dst_off,
                    1,
                );
                src_off += src_row_pixels;
                dst_off += dst_row_pixels;
            }
        }
        y_from_dst = true;
        loop_start = original_dst_bounds.left;
        loop_end = original_dst_bounds.right;
        dst_y_offset = (original_dst_bounds.top - dst_bounds.top) as usize;
        src_bounds = dst_bounds;
        dst_bounds = original_dst_bounds;
    }

    if win_y > 1 && loop_start < loop_end {
        let mut pass_y = A8PassKind::new(sigma.height);
        if y_from_dst {
            let col_len = src_bounds.height() as usize;
            scratch.col_a8.resize(col_len, 0);
            let col_tmp = &mut scratch.col_a8[..col_len];
            for x in loop_start..loop_end {
                let src_col_x = (x - src_bounds.left) as usize;
                let dst_col_x = (x - dst_bounds.left) as usize;
                for row in 0..col_len {
                    col_tmp[row] = dst[row * dst_row_pixels + src_col_x];
                }
                pass_y.blur_line(
                    src_bounds.top - dst_bounds.top,
                    src_bounds.bottom - dst_bounds.top,
                    dst_bounds.height(),
                    col_tmp,
                    0,
                    1,
                    dst,
                    dst_y_offset * dst_row_pixels + dst_col_x,
                    dst_row_pixels,
                );
            }
        } else {
            for x in loop_start..loop_end {
                let src_col_x = (x - src_bounds.left) as usize;
                let dst_col_x = (x - dst_bounds.left) as usize;
                pass_y.blur_line(
                    src_bounds.top - dst_bounds.top,
                    src_bounds.bottom - dst_bounds.top,
                    dst_bounds.height(),
                    src,
                    src_col_x,
                    src_row_pixels,
                    dst,
                    dst_y_offset * dst_row_pixels + dst_col_x,
                    dst_row_pixels,
                );
            }
        }
    }
}

#[cfg_attr(target_arch = "x86_64", cold)]
#[allow(clippy::too_many_arguments)]
fn eval_blur_passes_8888_scalar(
    sigma: Size,
    src_bytes: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst_bytes: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
    scratch: &mut BlurScratch,
) {
    let win_x = raster_8888_window(sigma.width);
    let win_y = raster_8888_window(sigma.height);

    let (src_px, _) = src_bytes.as_chunks::<4>();
    let (dst_px, _) = dst_bytes.as_chunks_mut::<4>();

    let mut src_bounds = original_src_bounds;
    let mut dst_bounds = allocated_dst_bounds;

    let mut loop_start = src_bounds.left.max(dst_bounds.left);
    let mut loop_end = src_bounds.right.min(dst_bounds.right);
    let mut dst_y_offset = 0usize;
    let mut y_from_dst = false;

    if win_x > 1 {
        let y_start = src_bounds.top.max(dst_bounds.top);
        let y_end = src_bounds.bottom.min(dst_bounds.bottom);
        if y_start < y_end {
            let mut pass_x = RgbaPassKind::new(sigma.width);
            let mut src_off = ((y_start - src_bounds.top) as usize) * src_row_pixels;
            let mut dst_off = ((y_start - dst_bounds.top) as usize) * dst_row_pixels;
            for _ in y_start..y_end {
                pass_x.blur_line(
                    src_bounds.left - dst_bounds.left,
                    src_bounds.right - dst_bounds.left,
                    dst_bounds.width(),
                    src_px,
                    src_off,
                    1,
                    dst_px,
                    dst_off,
                    1,
                );
                src_off += src_row_pixels;
                dst_off += dst_row_pixels;
            }
        }
        y_from_dst = true;
        loop_start = original_dst_bounds.left;
        loop_end = original_dst_bounds.right;
        dst_y_offset = (original_dst_bounds.top - dst_bounds.top) as usize;
        src_bounds = dst_bounds;
        dst_bounds = original_dst_bounds;
    }

    if win_y > 1 && loop_start < loop_end {
        let mut pass_y = RgbaPassKind::new(sigma.height);
        if y_from_dst {
            let col_len = src_bounds.height() as usize;
            scratch.col_rgba.resize(col_len, [0; 4]);
            let col_tmp = &mut scratch.col_rgba[..col_len];
            for x in loop_start..loop_end {
                let src_col_x = (x - src_bounds.left) as usize;
                let dst_col_x = (x - dst_bounds.left) as usize;
                for row in 0..col_len {
                    col_tmp[row] = dst_px[row * dst_row_pixels + src_col_x];
                }
                pass_y.blur_line(
                    src_bounds.top - dst_bounds.top,
                    src_bounds.bottom - dst_bounds.top,
                    dst_bounds.height(),
                    col_tmp,
                    0,
                    1,
                    dst_px,
                    dst_y_offset * dst_row_pixels + dst_col_x,
                    dst_row_pixels,
                );
            }
        } else {
            for x in loop_start..loop_end {
                let src_col_x = (x - src_bounds.left) as usize;
                let dst_col_x = (x - dst_bounds.left) as usize;
                pass_y.blur_line(
                    src_bounds.top - dst_bounds.top,
                    src_bounds.bottom - dst_bounds.top,
                    dst_bounds.height(),
                    src_px,
                    src_col_x,
                    src_row_pixels,
                    dst_px,
                    dst_y_offset * dst_row_pixels + dst_col_x,
                    dst_row_pixels,
                );
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod blur_avx2 {
    use super::*;
    use core::arch::x86_64::*;

    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuf_u32x8_to_u8() -> __m256i {
        _mm256_setr_epi8(
            0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
            0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1,
        )
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn shuf_u32x4_to_u8() -> __m128i {
        _mm_setr_epi8(0, 4, 8, 12, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_m256_f32(s: &[f32; 8]) -> __m256 {
        _mm256_setr_ps(s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7])
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m256_f32(v: __m256, out: &mut [f32; 8]) {
        let vi = _mm256_castps_si256(v);
        let lo = _mm256_castsi256_si128(vi);
        let hi = _mm256_extracti128_si256::<1>(vi);
        let q0 = _mm_extract_epi64::<0>(lo) as u64;
        let q1 = _mm_extract_epi64::<1>(lo) as u64;
        let q2 = _mm_extract_epi64::<0>(hi) as u64;
        let q3 = _mm_extract_epi64::<1>(hi) as u64;
        out[0] = f32::from_bits(q0 as u32);
        out[1] = f32::from_bits((q0 >> 32) as u32);
        out[2] = f32::from_bits(q1 as u32);
        out[3] = f32::from_bits((q1 >> 32) as u32);
        out[4] = f32::from_bits(q2 as u32);
        out[5] = f32::from_bits((q2 >> 32) as u32);
        out[6] = f32::from_bits(q3 as u32);
        out[7] = f32::from_bits((q3 >> 32) as u32);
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
    fn load_m128i_u32(s: &[u32; 4]) -> __m128i {
        _mm_setr_epi32(s[0] as i32, s[1] as i32, s[2] as i32, s[3] as i32)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn store_m128i_u32(v: __m128i, out: &mut [u32; 4]) {
        let q0 = _mm_extract_epi64::<0>(v) as u64;
        let q1 = _mm_extract_epi64::<1>(v) as u64;
        out[0] = q0 as u32;
        out[1] = (q0 >> 32) as u32;
        out[2] = q1 as u32;
        out[3] = (q1 >> 32) as u32;
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_u8x8_to_u32x8(b: &[u8; 8]) -> __m256i {
        let q = i64::from_ne_bytes(*b);
        _mm256_cvtepu8_epi32(_mm_cvtsi64_si128(q))
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_px2_to_u32x8(p0: [u8; 4], p1: [u8; 4]) -> __m256i {
        let lo = u32::from_ne_bytes(p0) as u64;
        let hi = u32::from_ne_bytes(p1) as u64;
        _mm256_cvtepu8_epi32(_mm_cvtsi64_si128((lo | (hi << 32)) as i64))
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn load_px1_to_u32x4(p: [u8; 4]) -> __m128i {
        _mm_cvtepu8_epi32(_mm_cvtsi32_si128(u32::from_ne_bytes(p) as i32))
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u32x8_to_u8x8(v: __m256i, shuf: __m256i) -> [u8; 8] {
        let p8 = _mm256_shuffle_epi8(v, shuf);
        let lo = (_mm_cvtsi128_si32(_mm256_castsi256_si128(p8)) as u32).to_ne_bytes();
        let hi = (_mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(p8)) as u32).to_ne_bytes();
        [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2], hi[3]]
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u32x8_to_px2(v: __m256i, shuf: __m256i) -> ([u8; 4], [u8; 4]) {
        let p8 = _mm256_shuffle_epi8(v, shuf);
        let lo = (_mm_cvtsi128_si32(_mm256_castsi256_si128(p8)) as u32).to_ne_bytes();
        let hi = (_mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(p8)) as u32).to_ne_bytes();
        (lo, hi)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn pack_u32x4_to_px1(v: __m128i, shuf: __m128i) -> [u8; 4] {
        let p8 = _mm_shuffle_epi8(v, shuf);
        (_mm_cvtsi128_si32(p8) as u32).to_ne_bytes()
    }

    /// Bit-exact `(((num as u64) * (factor as u64)) >> 32) as u32` across 8 lanes.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn divide_u32x8(num: __m256i, factor: __m256i) -> __m256i {
        let even = _mm256_srli_epi64::<32>(_mm256_mul_epu32(num, factor));
        let odd = _mm256_mul_epu32(_mm256_srli_epi64::<32>(num), factor);
        _mm256_blend_epi32::<0b1010_1010>(even, odd)
    }

    /// Bit-exact `(((num as u64) * (factor as u64)) >> 32) as u32` across 4 lanes.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn divide_u32x4(num: __m128i, factor: __m128i) -> __m128i {
        let even = _mm_srli_epi64::<32>(_mm_mul_epu32(num, factor));
        let odd = _mm_mul_epu32(_mm_srli_epi64::<32>(num), factor);
        _mm_blend_epi32::<0b1010>(even, odd)
    }

    /// Bit-exact `((weight * (sum as u64) + (1u64 << 31)) >> 32) as u32` across 8 lanes.
    #[inline]
    #[target_feature(enable = "avx2")]
    fn a8_final_scale_u32x8(sum: __m256i, weight: __m256i, k_half: __m256i) -> __m256i {
        let even = _mm256_srli_epi64::<32>(_mm256_add_epi64(_mm256_mul_epu32(sum, weight), k_half));
        let odd = _mm256_add_epi64(_mm256_mul_epu32(_mm256_srli_epi64::<32>(sum), weight), k_half);
        _mm256_blend_epi32::<0b1010_1010>(even, odd)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn f32x8_to_u8x8(
        sum: __m256,
        v255: __m256,
        vhalf: __m256,
        vzero: __m256,
        shuf: __m256i,
    ) -> [u8; 8] {
        let scaled = _mm256_add_ps(_mm256_mul_ps(sum, v255), vhalf);
        let clamped = _mm256_min_ps(_mm256_max_ps(scaled, vzero), v255);
        pack_u32x8_to_u8x8(_mm256_cvttps_epi32(clamped), shuf)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn f32x8_to_px2(
        sum: __m256,
        v255: __m256,
        vhalf: __m256,
        vzero: __m256,
        shuf: __m256i,
    ) -> ([u8; 4], [u8; 4]) {
        let scaled = _mm256_add_ps(_mm256_mul_ps(sum, v255), vhalf);
        let clamped = _mm256_min_ps(_mm256_max_ps(scaled, vzero), v255);
        pack_u32x8_to_px2(_mm256_cvttps_epi32(clamped), shuf)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    fn f32x4_to_px1(
        sum: __m128,
        v255: __m128,
        vhalf: __m128,
        vzero: __m128,
        shuf: __m128i,
    ) -> [u8; 4] {
        let scaled = _mm_add_ps(_mm_mul_ps(sum, v255), vhalf);
        let clamped = _mm_min_ps(_mm_max_ps(scaled, vzero), v255);
        pack_u32x4_to_px1(_mm_cvttps_epi32(clamped), shuf)
    }

    // ------------------------------------------------------------------------
    // GaussianPassA8 — X pass (const-W unrolled, 16px/iter + 8px + tail)
    // ------------------------------------------------------------------------

    #[inline]
    #[target_feature(enable = "avx2")]
    fn convolve_a8_row_w<const W: usize>(
        pad: &[f32],
        kernel: &[f32; MAX_GAUSSIAN_WINDOW],
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        dst_row: &mut [u8],
    ) {
        let dst_w = dst_row.len();
        let v255 = _mm256_set1_ps(255.0_f32);
        let vhalf = _mm256_set1_ps(0.5_f32);
        let vzero = _mm256_setzero_ps();
        let shuf = shuf_u32x8_to_u8();

        let mut x = 0usize;
        while x + 16 <= dst_w {
            let win = &pad[x..x + W + 15];
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            for i in 0..W {
                let k = kv[i];
                let c0: &[f32; 8] = win[i..i + 8].try_into().unwrap();
                let c1: &[f32; 8] = win[i + 8..i + 16].try_into().unwrap();
                sum0 = _mm256_add_ps(sum0, _mm256_mul_ps(load_m256_f32(c0), k));
                sum1 = _mm256_add_ps(sum1, _mm256_mul_ps(load_m256_f32(c1), k));
            }
            let b0 = f32x8_to_u8x8(sum0, v255, vhalf, vzero, shuf);
            let b1 = f32x8_to_u8x8(sum1, v255, vhalf, vzero, shuf);
            dst_row[x..x + 8].copy_from_slice(&b0);
            dst_row[x + 8..x + 16].copy_from_slice(&b1);
            x += 16;
        }
        if x + 8 <= dst_w {
            let win = &pad[x..x + W + 7];
            let mut sum = vzero;
            for i in 0..W {
                let c0: &[f32; 8] = win[i..i + 8].try_into().unwrap();
                sum = _mm256_add_ps(sum, _mm256_mul_ps(load_m256_f32(c0), kv[i]));
            }
            let b0 = f32x8_to_u8x8(sum, v255, vhalf, vzero, shuf);
            dst_row[x..x + 8].copy_from_slice(&b0);
            x += 8;
        }
        while x < dst_w {
            let win = &pad[x..x + W];
            let mut sum = 0.0_f32;
            for i in 0..W {
                sum += win[i] * kernel[i];
            }
            dst_row[x] = (sum * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8;
            x += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_a8_x_avx2(
        sigma: f32,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[u8],
        src_row_pixels: usize,
        mut src_off: usize,
        dst: &mut [u8],
        dst_row_pixels: usize,
        mut dst_off: usize,
        rows: usize,
        pad_f: &mut Vec<f32>,
    ) {
        if dst_right <= 0 || rows == 0 {
            return;
        }
        let radius = sigma_to_radius(sigma);
        let w = (2 * radius + 1) as usize;
        let dst_w = dst_right as usize;
        let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
        compute_1d_blur_kernel(sigma, radius, &mut kernel[..w]);

        let mut kv = [_mm256_setzero_ps(); MAX_GAUSSIAN_WINDOW];
        for i in 0..w {
            kv[i] = _mm256_set1_ps(kernel[i]);
        }

        let pad_len = dst_w + w - 1;
        pad_f.resize(pad_len + 16, 0.0);
        let pad = &mut pad_f[..pad_len + 16];

        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);
        let p_start = (src_left as i64 + radius as i64).max(0);
        let p_end = (src_right as i64 + radius as i64).min(pad_len as i64);
        let has_overlap = src_right > src_left && p_start < p_end;

        for _ in 0..rows {
            if !has_overlap {
                dst[dst_off..dst_off + dst_w].fill(0);
                src_off += src_row_pixels;
                dst_off += dst_row_pixels;
                continue;
            }
            let ps = p_start as usize;
            let pe = p_end as usize;
            let k_start = (p_start - (src_left as i64 + radius as i64)) as usize;
            let count = pe - ps;

            if ps > 0 {
                pad[..ps].fill(0.0);
            }
            pad[pe..].fill(0.0);

            let src_row = &src[src_off + k_start..src_off + k_start + count];
            let pad_dst = &mut pad[ps..pe];
            let mut j = 0usize;
            while j + 8 <= count {
                let b: &[u8; 8] = src_row[j..j + 8].try_into().unwrap();
                let vf = _mm256_mul_ps(_mm256_cvtepi32_ps(load_u8x8_to_u32x8(b)), inv255);
                let out: &mut [f32; 8] = (&mut pad_dst[j..j + 8]).try_into().unwrap();
                store_m256_f32(vf, out);
                j += 8;
            }
            while j < count {
                pad_dst[j] = (src_row[j] as f32) * (1.0_f32 / 255.0_f32);
                j += 1;
            }

            let dst_row = &mut dst[dst_off..dst_off + dst_w];
            match w {
                3 => convolve_a8_row_w::<3>(pad, &kernel, &kv, dst_row),
                5 => convolve_a8_row_w::<5>(pad, &kernel, &kv, dst_row),
                7 => convolve_a8_row_w::<7>(pad, &kernel, &kv, dst_row),
                9 => convolve_a8_row_w::<9>(pad, &kernel, &kv, dst_row),
                11 => convolve_a8_row_w::<11>(pad, &kernel, &kv, dst_row),
                13 => convolve_a8_row_w::<13>(pad, &kernel, &kv, dst_row),
                _ => unreachable!(),
            }

            src_off += src_row_pixels;
            dst_off += dst_row_pixels;
        }
    }

    // ------------------------------------------------------------------------
    // GaussianPassA8 — Y pass (const-W unrolled, 8 cols/iter row-by-row)
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_a8_y_8cols_w_avx2<const IN_PLACE: bool, const W: usize>(
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        sched: BlurLineSchedule,
        src: &[u8],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [u8],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
    ) {
        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);
        let v255 = _mm256_set1_ps(255.0_f32);
        let vhalf = _mm256_set1_ps(0.5_f32);
        let vzero = _mm256_setzero_ps();
        let shuf = shuf_u32x8_to_u8();

        let mut ring = [vzero; 2 * MAX_GAUSSIAN_WINDOW];
        let mut base = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            let off = dst_row * dst_row_pixels + dst_col_x;
            dst[off..off + 8].fill(0);
            dst_row += 1;
        }

        for _ in 0..sched.preload_src {
            let b: &[u8; 8] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 8].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 8].try_into().unwrap()
            };
            let leading = _mm256_mul_ps(_mm256_cvtepi32_ps(load_u8x8_to_u32x8(b)), inv255);
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring[wi] = leading;
            ring[wi + W] = leading;
            base += 1;
            if base == W {
                base = 0;
            }
            src_row += 1;
        }

        for _ in 0..sched.preload_zeros {
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring[wi] = vzero;
            ring[wi + W] = vzero;
            base += 1;
            if base == W {
                base = 0;
            }
        }

        for _ in 0..sched.main_count {
            let b: &[u8; 8] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 8].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 8].try_into().unwrap()
            };
            let leading = _mm256_mul_ps(_mm256_cvtepi32_ps(load_u8x8_to_u32x8(b)), inv255);
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring[wi] = leading;
            ring[wi + W] = leading;

            let win = &ring[base..base + W];
            let mut sum = vzero;
            for i in 0..W {
                sum = _mm256_add_ps(sum, _mm256_mul_ps(win[i], kv[i]));
            }
            let out_bytes = f32x8_to_u8x8(sum, v255, vhalf, vzero, shuf);
            let doff = dst_row * dst_row_pixels + dst_col_x;
            dst[doff..doff + 8].copy_from_slice(&out_bytes);

            base += 1;
            if base == W {
                base = 0;
            }
            src_row += 1;
            dst_row += 1;
        }

        for _ in 0..sched.drain_count {
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring[wi] = vzero;
            ring[wi + W] = vzero;

            let win = &ring[base..base + W];
            let mut sum = vzero;
            for i in 0..W {
                sum = _mm256_add_ps(sum, _mm256_mul_ps(win[i], kv[i]));
            }
            let out_bytes = f32x8_to_u8x8(sum, v255, vhalf, vzero, shuf);
            let doff = dst_row * dst_row_pixels + dst_col_x;
            dst[doff..doff + 8].copy_from_slice(&out_bytes);

            base += 1;
            if base == W {
                base = 0;
            }
            dst_row += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_a8_y_8cols_avx2<const IN_PLACE: bool>(
        w: usize,
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        sched: BlurLineSchedule,
        src: &[u8],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [u8],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
    ) {
        match w {
            3 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 3>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            5 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 5>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            7 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 7>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            9 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 9>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            11 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 11>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            13 => gaussian_a8_y_8cols_w_avx2::<IN_PLACE, 13>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            _ => unreachable!(),
        }
    }

    // ------------------------------------------------------------------------
    // A8BoxPass — X pass (8 rows/iter) & Y pass (8 cols/iter)
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn a8_box_x_8rows_avx2(
        window: i32,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[u8],
        src_row_pixels: usize,
        mut src_off: usize,
        dst: &mut [u8],
        dst_row_pixels: usize,
        mut dst_off: usize,
        rows: usize,
        scratch: &mut BlurScratch,
    ) {
        let p0 = (window - 1) as usize;
        let p1 = p0;
        let p2 = if (window & 1) == 1 { p0 } else { window as usize };
        let border = if (window & 1) == 1 {
            3 * ((window - 1) / 2)
        } else {
            3 * (window / 2) - 1
        };
        let w2 = (window as i64) * (window as i64);
        let w3 = w2 * (window as i64);
        let divisor = if (window & 1) == 1 { w3 } else { w3 + w2 };
        let weight = ((1.0 / (divisor as f64)) * ((1u64 << 32) as f64)).round() as u64;
        let sched = compute_blur_schedule(border, src_left, src_right, dst_right);

        let total = p0 + p1 + p2;
        assert!(p0 > 0 && p1 > 0 && p2 > 0);
        scratch.ring_u32x8.resize(total, [0; 8]);
        let (b0, rest) = scratch.ring_u32x8[..total].split_at_mut(p0);
        let (b1, b2) = rest.split_at_mut(p1);

        let weight_v = _mm256_set1_epi32(weight as i32);
        let k_half = _mm256_set1_epi64x(1i64 << 31);
        let shuf = shuf_u32x8_to_u8();
        let vzero = _mm256_setzero_si256();
        let src_need = sched.preload_src + sched.main_count;

        let mut r = 0usize;
        while r + 8 <= rows {
            b0.fill([0; 8]);
            b1.fill([0; 8]);
            b2.fill([0; 8]);
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            let mut sum2 = vzero;
            let mut c0 = 0usize;
            let mut c1 = 0usize;
            let mut c2 = 0usize;

            let s0 = &src[src_off..src_off + src_need];
            let s1 = &src[src_off + src_row_pixels..src_off + src_row_pixels + src_need];
            let s2 = &src[src_off + 2 * src_row_pixels..src_off + 2 * src_row_pixels + src_need];
            let s3 = &src[src_off + 3 * src_row_pixels..src_off + 3 * src_row_pixels + src_need];
            let s4 = &src[src_off + 4 * src_row_pixels..src_off + 4 * src_row_pixels + src_need];
            let s5 = &src[src_off + 5 * src_row_pixels..src_off + 5 * src_row_pixels + src_need];
            let s6 = &src[src_off + 6 * src_row_pixels..src_off + 6 * src_row_pixels + src_need];
            let s7 = &src[src_off + 7 * src_row_pixels..src_off + 7 * src_row_pixels + src_need];

            let dst_w = dst_right.max(0) as usize;
            let (d0, rest) = dst[dst_off..].split_at_mut(dst_row_pixels);
            let (d1, rest) = rest.split_at_mut(dst_row_pixels);
            let (d2, rest) = rest.split_at_mut(dst_row_pixels);
            let (d3, rest) = rest.split_at_mut(dst_row_pixels);
            let (d4, rest) = rest.split_at_mut(dst_row_pixels);
            let (d5, rest) = rest.split_at_mut(dst_row_pixels);
            let (d6, d7) = rest.split_at_mut(dst_row_pixels);
            let d0 = &mut d0[..dst_w];
            let d1 = &mut d1[..dst_w];
            let d2 = &mut d2[..dst_w];
            let d3 = &mut d3[..dst_w];
            let d4 = &mut d4[..dst_w];
            let d5 = &mut d5[..dst_w];
            let d6 = &mut d6[..dst_w];
            let d7 = &mut d7[..dst_w];

            let mut sx = 0usize;
            let mut dx = 0usize;

            if sched.leading_zeros > 0 {
                let lz = sched.leading_zeros;
                d0[..lz].fill(0);
                d1[..lz].fill(0);
                d2[..lz].fill(0);
                d3[..lz].fill(0);
                d4[..lz].fill(0);
                d5[..lz].fill(0);
                d6[..lz].fill(0);
                d7[..lz].fill(0);
                dx += lz;
            }

            macro_rules! step_box_a8 {
                ($leading:expr, $write:expr) => {{
                    let leading = $leading;
                    sum0 = _mm256_add_epi32(sum0, leading);
                    sum1 = _mm256_add_epi32(sum1, sum0);
                    sum2 = _mm256_add_epi32(sum2, sum1);
                    if $write {
                        let out = pack_u32x8_to_u8x8(
                            a8_final_scale_u32x8(sum2, weight_v, k_half),
                            shuf,
                        );
                        d0[dx] = out[0];
                        d1[dx] = out[1];
                        d2[dx] = out[2];
                        d3[dx] = out[3];
                        d4[dx] = out[4];
                        d5[dx] = out[5];
                        d6[dx] = out[6];
                        d7[dx] = out[7];
                        dx += 1;
                    }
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

            for _ in 0..sched.preload_src {
                let leading = _mm256_setr_epi32(
                    s0[sx] as i32, s1[sx] as i32, s2[sx] as i32, s3[sx] as i32,
                    s4[sx] as i32, s5[sx] as i32, s6[sx] as i32, s7[sx] as i32,
                );
                sx += 1;
                step_box_a8!(leading, false);
            }
            for _ in 0..sched.preload_zeros {
                step_box_a8!(vzero, false);
            }
            for _ in 0..sched.main_count {
                let leading = _mm256_setr_epi32(
                    s0[sx] as i32, s1[sx] as i32, s2[sx] as i32, s3[sx] as i32,
                    s4[sx] as i32, s5[sx] as i32, s6[sx] as i32, s7[sx] as i32,
                );
                sx += 1;
                step_box_a8!(leading, true);
            }
            for _ in 0..sched.drain_count {
                step_box_a8!(vzero, true);
            }

            src_off += 8 * src_row_pixels;
            dst_off += 8 * dst_row_pixels;
            r += 8;
        }

        if r < rows {
            let mut pass = A8BoxPass::new(window);
            while r < rows {
                pass.blur_line(
                    src_left, src_right, dst_right,
                    src, src_off, 1,
                    dst, dst_off, 1,
                );
                src_off += src_row_pixels;
                dst_off += dst_row_pixels;
                r += 1;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn a8_box_y_8cols_avx2<const IN_PLACE: bool>(
        p0: usize,
        p1: usize,
        p2: usize,
        weight: u64,
        sched: BlurLineSchedule,
        src: &[u8],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [u8],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
        ring: &mut [[u32; 8]],
    ) {
        let total = p0 + p1 + p2;
        assert!(p0 > 0 && p1 > 0 && p2 > 0);
        ring[..total].fill([0; 8]);
        let (b0, rest) = ring[..total].split_at_mut(p0);
        let (b1, b2) = rest.split_at_mut(p1);

        let weight_v = _mm256_set1_epi32(weight as i32);
        let k_half = _mm256_set1_epi64x(1i64 << 31);
        let shuf = shuf_u32x8_to_u8();
        let vzero = _mm256_setzero_si256();

        let mut sum0 = vzero;
        let mut sum1 = vzero;
        let mut sum2 = vzero;
        let mut c0 = 0usize;
        let mut c1 = 0usize;
        let mut c2 = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            let off = dst_row * dst_row_pixels + dst_col_x;
            dst[off..off + 8].fill(0);
            dst_row += 1;
        }

        macro_rules! step_y_a8 {
            ($leading:expr, $write:expr) => {{
                let leading = $leading;
                sum0 = _mm256_add_epi32(sum0, leading);
                sum1 = _mm256_add_epi32(sum1, sum0);
                sum2 = _mm256_add_epi32(sum2, sum1);
                if $write {
                    let out = pack_u32x8_to_u8x8(
                        a8_final_scale_u32x8(sum2, weight_v, k_half),
                        shuf,
                    );
                    let doff = dst_row * dst_row_pixels + dst_col_x;
                    dst[doff..doff + 8].copy_from_slice(&out);
                    dst_row += 1;
                }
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

        for _ in 0..sched.preload_src {
            let b: &[u8; 8] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 8].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 8].try_into().unwrap()
            };
            src_row += 1;
            step_y_a8!(load_u8x8_to_u32x8(b), false);
        }
        for _ in 0..sched.preload_zeros {
            step_y_a8!(vzero, false);
        }
        for _ in 0..sched.main_count {
            let b: &[u8; 8] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 8].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 8].try_into().unwrap()
            };
            src_row += 1;
            step_y_a8!(load_u8x8_to_u32x8(b), true);
        }
        for _ in 0..sched.drain_count {
            step_y_a8!(vzero, true);
        }
    }

    // ------------------------------------------------------------------------
    // GaussianPass8888 — X pass (const-W unrolled, 4 RGBA px/iter + 2px + 1px)
    // ------------------------------------------------------------------------

    #[inline]
    #[target_feature(enable = "avx2")]
    fn convolve_8888_row_w<const W: usize>(
        pad: &[f32],
        kernel: &[f32; MAX_GAUSSIAN_WINDOW],
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        dst_row: &mut [[u8; 4]],
    ) {
        let dst_w = dst_row.len();
        let v255 = _mm256_set1_ps(255.0_f32);
        let vhalf = _mm256_set1_ps(0.5_f32);
        let vzero = _mm256_setzero_ps();
        let shuf = shuf_u32x8_to_u8();

        let mut x = 0usize;
        while x + 4 <= dst_w {
            let win = &pad[x * 4..(x + W + 3) * 4];
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            for i in 0..W {
                let k = kv[i];
                let off = i * 4;
                let c0: &[f32; 8] = win[off..off + 8].try_into().unwrap();
                let c1: &[f32; 8] = win[off + 8..off + 16].try_into().unwrap();
                sum0 = _mm256_add_ps(sum0, _mm256_mul_ps(load_m256_f32(c0), k));
                sum1 = _mm256_add_ps(sum1, _mm256_mul_ps(load_m256_f32(c1), k));
            }
            let (p0, p1) = f32x8_to_px2(sum0, v255, vhalf, vzero, shuf);
            let (p2, p3) = f32x8_to_px2(sum1, v255, vhalf, vzero, shuf);
            dst_row[x] = p0;
            dst_row[x + 1] = p1;
            dst_row[x + 2] = p2;
            dst_row[x + 3] = p3;
            x += 4;
        }
        if x + 2 <= dst_w {
            let win = &pad[x * 4..(x + W + 1) * 4];
            let mut sum = vzero;
            for i in 0..W {
                let off = i * 4;
                let c0: &[f32; 8] = win[off..off + 8].try_into().unwrap();
                sum = _mm256_add_ps(sum, _mm256_mul_ps(load_m256_f32(c0), kv[i]));
            }
            let (p0, p1) = f32x8_to_px2(sum, v255, vhalf, vzero, shuf);
            dst_row[x] = p0;
            dst_row[x + 1] = p1;
            x += 2;
        }
        if x < dst_w {
            let win = &pad[x * 4..(x + W) * 4];
            let mut sum = [0.0_f32; 4];
            for i in 0..W {
                let off = i * 4;
                let k = kernel[i];
                sum[0] += win[off] * k;
                sum[1] += win[off + 1] * k;
                sum[2] += win[off + 2] * k;
                sum[3] += win[off + 3] * k;
            }
            dst_row[x] = [
                (sum[0] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                (sum[1] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                (sum[2] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
                (sum[3] * 255.0_f32 + 0.5_f32).clamp(0.0, 255.0) as u8,
            ];
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_8888_x_avx2(
        sigma: f32,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[[u8; 4]],
        src_row_pixels: usize,
        mut src_off: usize,
        dst: &mut [[u8; 4]],
        dst_row_pixels: usize,
        mut dst_off: usize,
        rows: usize,
        pad_f: &mut Vec<f32>,
    ) {
        if dst_right <= 0 || rows == 0 {
            return;
        }
        let radius = sigma_to_radius(sigma);
        let w = (2 * radius + 1) as usize;
        let dst_w = dst_right as usize;
        let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
        compute_1d_blur_kernel(sigma, radius, &mut kernel[..w]);

        let mut kv = [_mm256_setzero_ps(); MAX_GAUSSIAN_WINDOW];
        for i in 0..w {
            kv[i] = _mm256_set1_ps(kernel[i]);
        }

        let pad_px = dst_w + w - 1;
        pad_f.resize(pad_px * 4 + 16, 0.0);
        let pad = &mut pad_f[..pad_px * 4 + 16];

        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);
        let p_start = (src_left as i64 + radius as i64).max(0);
        let p_end = (src_right as i64 + radius as i64).min(pad_px as i64);
        let has_overlap = src_right > src_left && p_start < p_end;

        for _ in 0..rows {
            if !has_overlap {
                dst[dst_off..dst_off + dst_w].fill([0; 4]);
                src_off += src_row_pixels;
                dst_off += dst_row_pixels;
                continue;
            }
            let ps = p_start as usize;
            let pe = p_end as usize;
            let k_start = (p_start - (src_left as i64 + radius as i64)) as usize;
            let count = pe - ps;

            if ps > 0 {
                pad[..ps * 4].fill(0.0);
            }
            pad[pe * 4..].fill(0.0);

            let src_row = &src[src_off + k_start..src_off + k_start + count];
            let pad_dst = &mut pad[ps * 4..pe * 4];
            let mut j = 0usize;
            while j + 2 <= count {
                let vf = _mm256_mul_ps(
                    _mm256_cvtepi32_ps(load_px2_to_u32x8(src_row[j], src_row[j + 1])),
                    inv255,
                );
                let out_off = j * 4;
                let out: &mut [f32; 8] = (&mut pad_dst[out_off..out_off + 8]).try_into().unwrap();
                store_m256_f32(vf, out);
                j += 2;
            }
            if j < count {
                let px = src_row[j];
                let out_off = j * 4;
                pad_dst[out_off] = (px[0] as f32) * (1.0_f32 / 255.0_f32);
                pad_dst[out_off + 1] = (px[1] as f32) * (1.0_f32 / 255.0_f32);
                pad_dst[out_off + 2] = (px[2] as f32) * (1.0_f32 / 255.0_f32);
                pad_dst[out_off + 3] = (px[3] as f32) * (1.0_f32 / 255.0_f32);
            }

            let dst_row = &mut dst[dst_off..dst_off + dst_w];
            match w {
                3 => convolve_8888_row_w::<3>(pad, &kernel, &kv, dst_row),
                5 => convolve_8888_row_w::<5>(pad, &kernel, &kv, dst_row),
                7 => convolve_8888_row_w::<7>(pad, &kernel, &kv, dst_row),
                9 => convolve_8888_row_w::<9>(pad, &kernel, &kv, dst_row),
                11 => convolve_8888_row_w::<11>(pad, &kernel, &kv, dst_row),
                13 => convolve_8888_row_w::<13>(pad, &kernel, &kv, dst_row),
                _ => unreachable!(),
            }

            src_off += src_row_pixels;
            dst_off += dst_row_pixels;
        }
    }

    // ------------------------------------------------------------------------
    // GaussianPass8888 — Y pass (const-W unrolled 4 cols + 1 col remainder)
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_8888_y_4cols_w_avx2<const IN_PLACE: bool, const W: usize>(
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
    ) {
        let inv255 = _mm256_set1_ps(1.0_f32 / 255.0_f32);
        let v255 = _mm256_set1_ps(255.0_f32);
        let vhalf = _mm256_set1_ps(0.5_f32);
        let vzero = _mm256_setzero_ps();
        let shuf = shuf_u32x8_to_u8();

        let mut ring0 = [vzero; 2 * MAX_GAUSSIAN_WINDOW];
        let mut ring1 = [vzero; 2 * MAX_GAUSSIAN_WINDOW];
        let mut base = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            let off = dst_row * dst_row_pixels + dst_col_x;
            dst[off..off + 4].fill([0; 4]);
            dst_row += 1;
        }

        for _ in 0..sched.preload_src {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            let l0 = _mm256_mul_ps(_mm256_cvtepi32_ps(load_px2_to_u32x8(s4[0], s4[1])), inv255);
            let l1 = _mm256_mul_ps(_mm256_cvtepi32_ps(load_px2_to_u32x8(s4[2], s4[3])), inv255);
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring0[wi] = l0;
            ring0[wi + W] = l0;
            ring1[wi] = l1;
            ring1[wi + W] = l1;
            base += 1;
            if base == W {
                base = 0;
            }
            src_row += 1;
        }

        for _ in 0..sched.preload_zeros {
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring0[wi] = vzero;
            ring0[wi + W] = vzero;
            ring1[wi] = vzero;
            ring1[wi + W] = vzero;
            base += 1;
            if base == W {
                base = 0;
            }
        }

        for _ in 0..sched.main_count {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            let l0 = _mm256_mul_ps(_mm256_cvtepi32_ps(load_px2_to_u32x8(s4[0], s4[1])), inv255);
            let l1 = _mm256_mul_ps(_mm256_cvtepi32_ps(load_px2_to_u32x8(s4[2], s4[3])), inv255);
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring0[wi] = l0;
            ring0[wi + W] = l0;
            ring1[wi] = l1;
            ring1[wi + W] = l1;

            let w0 = &ring0[base..base + W];
            let w1 = &ring1[base..base + W];
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            for i in 0..W {
                let k = kv[i];
                sum0 = _mm256_add_ps(sum0, _mm256_mul_ps(w0[i], k));
                sum1 = _mm256_add_ps(sum1, _mm256_mul_ps(w1[i], k));
            }
            let (p0, p1) = f32x8_to_px2(sum0, v255, vhalf, vzero, shuf);
            let (p2, p3) = f32x8_to_px2(sum1, v255, vhalf, vzero, shuf);
            let doff = dst_row * dst_row_pixels + dst_col_x;
            dst[doff..doff + 4].copy_from_slice(&[p0, p1, p2, p3]);

            base += 1;
            if base == W {
                base = 0;
            }
            src_row += 1;
            dst_row += 1;
        }

        for _ in 0..sched.drain_count {
            let wi = if base == 0 { W - 1 } else { base - 1 };
            ring0[wi] = vzero;
            ring0[wi + W] = vzero;
            ring1[wi] = vzero;
            ring1[wi + W] = vzero;

            let w0 = &ring0[base..base + W];
            let w1 = &ring1[base..base + W];
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            for i in 0..W {
                let k = kv[i];
                sum0 = _mm256_add_ps(sum0, _mm256_mul_ps(w0[i], k));
                sum1 = _mm256_add_ps(sum1, _mm256_mul_ps(w1[i], k));
            }
            let (p0, p1) = f32x8_to_px2(sum0, v255, vhalf, vzero, shuf);
            let (p2, p3) = f32x8_to_px2(sum1, v255, vhalf, vzero, shuf);
            let doff = dst_row * dst_row_pixels + dst_col_x;
            dst[doff..doff + 4].copy_from_slice(&[p0, p1, p2, p3]);

            base += 1;
            if base == W {
                base = 0;
            }
            dst_row += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_8888_y_4cols_avx2<const IN_PLACE: bool>(
        w: usize,
        kv: &[__m256; MAX_GAUSSIAN_WINDOW],
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
    ) {
        match w {
            3 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 3>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            5 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 5>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            7 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 7>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            9 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 9>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            11 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 11>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            13 => gaussian_8888_y_4cols_w_avx2::<IN_PLACE, 13>(kv, sched, src, src_col_x, src_row_pixels, dst, dst_y_offset, dst_col_x, dst_row_pixels),
            _ => unreachable!(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn gaussian_8888_y_1col_avx2<const IN_PLACE: bool>(
        w: usize,
        kernel: &[f32; MAX_GAUSSIAN_WINDOW],
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
    ) {
        let mut kv = [_mm_setzero_ps(); MAX_GAUSSIAN_WINDOW];
        for i in 0..w {
            kv[i] = _mm_set1_ps(kernel[i]);
        }
        let inv255 = _mm_set1_ps(1.0_f32 / 255.0_f32);
        let v255 = _mm_set1_ps(255.0_f32);
        let vhalf = _mm_set1_ps(0.5_f32);
        let vzero = _mm_setzero_ps();
        let shuf = shuf_u32x4_to_u8();

        let mut ring = [vzero; 2 * MAX_GAUSSIAN_WINDOW];
        let mut base = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            dst[dst_row * dst_row_pixels + dst_col_x] = [0; 4];
            dst_row += 1;
        }

        for _ in 0..sched.preload_src {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            let l = _mm_mul_ps(_mm_cvtepi32_ps(load_px1_to_u32x4(px)), inv255);
            let wi = if base == 0 { w - 1 } else { base - 1 };
            ring[wi] = l;
            ring[wi + w] = l;
            base += 1;
            if base == w {
                base = 0;
            }
            src_row += 1;
        }

        for _ in 0..sched.preload_zeros {
            let wi = if base == 0 { w - 1 } else { base - 1 };
            ring[wi] = vzero;
            ring[wi + w] = vzero;
            base += 1;
            if base == w {
                base = 0;
            }
        }

        for _ in 0..sched.main_count {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            let l = _mm_mul_ps(_mm_cvtepi32_ps(load_px1_to_u32x4(px)), inv255);
            let wi = if base == 0 { w - 1 } else { base - 1 };
            ring[wi] = l;
            ring[wi + w] = l;

            let mut sum = vzero;
            for i in 0..w {
                sum = _mm_add_ps(sum, _mm_mul_ps(ring[base + i], kv[i]));
            }
            dst[dst_row * dst_row_pixels + dst_col_x] = f32x4_to_px1(sum, v255, vhalf, vzero, shuf);

            base += 1;
            if base == w {
                base = 0;
            }
            src_row += 1;
            dst_row += 1;
        }

        for _ in 0..sched.drain_count {
            let wi = if base == 0 { w - 1 } else { base - 1 };
            ring[wi] = vzero;
            ring[wi + w] = vzero;

            let mut sum = vzero;
            for i in 0..w {
                sum = _mm_add_ps(sum, _mm_mul_ps(ring[base + i], kv[i]));
            }
            dst[dst_row * dst_row_pixels + dst_col_x] = f32x4_to_px1(sum, v255, vhalf, vzero, shuf);

            base += 1;
            if base == w {
                base = 0;
            }
            dst_row += 1;
        }
    }

    // ------------------------------------------------------------------------
    // ThreeBoxPass8888 — X pass (2 rows AVX2 + 1 row SSE) & Y pass (4/2/1 cols)
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn three_box_8888_x_avx2(
        window: i32,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[[u8; 4]],
        src_row_pixels: usize,
        mut src_off: usize,
        dst: &mut [[u8; 4]],
        dst_row_pixels: usize,
        mut dst_off: usize,
        rows: usize,
        scratch: &mut BlurScratch,
    ) {
        let p = (window - 1) as usize;
        let p2 = if (window & 1) == 1 { p } else { p + 1 };
        let border = if (window & 1) == 1 {
            3 * ((window - 1) / 2)
        } else {
            3 * (window / 2) - 1
        };
        let w2 = window * window;
        let w3 = w2 * window;
        let divisor = if (window & 1) == 1 { w3 } else { w3 + w2 } as u32;
        let divider = ScaledDividerU32::new(divisor);
        let sched = compute_blur_schedule(border, src_left, src_right, dst_right);

        let total = 2 * p + p2;
        assert!(p > 0 && p2 > 0);
        let src_need = sched.preload_src + sched.main_count;
        let dst_w = dst_right.max(0) as usize;

        let mut r = 0usize;
        if rows >= 2 {
            scratch.ring_u32x8.resize(total, [0; 8]);
            let (b0, rest) = scratch.ring_u32x8[..total].split_at_mut(p);
            let (b1, b2) = rest.split_at_mut(p);
            let factor_v = _mm256_set1_epi32(divider.divisor_factor as i32);
            let half_v = _mm256_set1_epi32(divider.half() as i32);
            let shuf = shuf_u32x8_to_u8();
            let vzero = _mm256_setzero_si256();

            while r + 2 <= rows {
                b0.fill([0; 8]);
                b1.fill([0; 8]);
                b2.fill([0; 8]);
                let mut sum0 = vzero;
                let mut sum1 = vzero;
                let mut sum2 = half_v;
                let mut c0 = 0usize;
                let mut c1 = 0usize;
                let mut c2 = 0usize;

                let s0 = &src[src_off..src_off + src_need];
                let s1 = &src[src_off + src_row_pixels..src_off + src_row_pixels + src_need];
                let (d0_full, d1_full) = dst[dst_off..].split_at_mut(dst_row_pixels);
                let d0 = &mut d0_full[..dst_w];
                let d1 = &mut d1_full[..dst_w];
                let mut sx = 0usize;
                let mut dx = 0usize;

                if sched.leading_zeros > 0 {
                    d0[..sched.leading_zeros].fill([0; 4]);
                    d1[..sched.leading_zeros].fill([0; 4]);
                    dx += sched.leading_zeros;
                }

                macro_rules! step_3box_2rows {
                    ($leading:expr, $write:expr) => {{
                        let leading = $leading;
                        sum0 = _mm256_add_epi32(sum0, leading);
                        sum1 = _mm256_add_epi32(sum1, sum0);
                        sum2 = _mm256_add_epi32(sum2, sum1);
                        if $write {
                            let (px0, px1) = pack_u32x8_to_px2(divide_u32x8(sum2, factor_v), shuf);
                            d0[dx] = px0;
                            d1[dx] = px1;
                            dx += 1;
                        }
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

                for _ in 0..sched.preload_src {
                    let leading = load_px2_to_u32x8(s0[sx], s1[sx]);
                    sx += 1;
                    step_3box_2rows!(leading, false);
                }
                for _ in 0..sched.preload_zeros {
                    step_3box_2rows!(vzero, false);
                }
                for _ in 0..sched.main_count {
                    let leading = load_px2_to_u32x8(s0[sx], s1[sx]);
                    sx += 1;
                    step_3box_2rows!(leading, true);
                }
                for _ in 0..sched.drain_count {
                    step_3box_2rows!(vzero, true);
                }

                src_off += 2 * src_row_pixels;
                dst_off += 2 * dst_row_pixels;
                r += 2;
            }
        }

        if r < rows {
            scratch.ring_u32x4.resize(total, [0; 4]);
            scratch.ring_u32x4[..total].fill([0; 4]);
            let (b0, rest) = scratch.ring_u32x4[..total].split_at_mut(p);
            let (b1, b2) = rest.split_at_mut(p);

            let factor_v = _mm_set1_epi32(divider.divisor_factor as i32);
            let half_v = _mm_set1_epi32(divider.half() as i32);
            let shuf = shuf_u32x4_to_u8();
            let vzero = _mm_setzero_si128();

            let s0 = &src[src_off..src_off + src_need];
            let d0 = &mut dst[dst_off..dst_off + dst_w];
            let mut sum0 = vzero;
            let mut sum1 = vzero;
            let mut sum2 = half_v;
            let mut c0 = 0usize;
            let mut c1 = 0usize;
            let mut c2 = 0usize;
            let mut sx = 0usize;
            let mut dx = 0usize;

            if sched.leading_zeros > 0 {
                d0[..sched.leading_zeros].fill([0; 4]);
                dx += sched.leading_zeros;
            }

            macro_rules! step_3box_1row {
                ($leading:expr, $write:expr) => {{
                    let leading = $leading;
                    sum0 = _mm_add_epi32(sum0, leading);
                    sum1 = _mm_add_epi32(sum1, sum0);
                    sum2 = _mm_add_epi32(sum2, sum1);
                    if $write {
                        d0[dx] = pack_u32x4_to_px1(divide_u32x4(sum2, factor_v), shuf);
                        dx += 1;
                    }
                    let slot2 = &mut b2[c2];
                    sum2 = _mm_sub_epi32(sum2, load_m128i_u32(slot2));
                    store_m128i_u32(sum1, slot2);
                    c2 += 1;
                    if c2 >= b2.len() {
                        c2 = 0;
                    }
                    let slot1 = &mut b1[c1];
                    sum1 = _mm_sub_epi32(sum1, load_m128i_u32(slot1));
                    store_m128i_u32(sum0, slot1);
                    c1 += 1;
                    if c1 >= b1.len() {
                        c1 = 0;
                    }
                    let slot0 = &mut b0[c0];
                    sum0 = _mm_sub_epi32(sum0, load_m128i_u32(slot0));
                    store_m128i_u32(leading, slot0);
                    c0 += 1;
                    if c0 >= b0.len() {
                        c0 = 0;
                    }
                }};
            }

            for _ in 0..sched.preload_src {
                let leading = load_px1_to_u32x4(s0[sx]);
                sx += 1;
                step_3box_1row!(leading, false);
            }
            for _ in 0..sched.preload_zeros {
                step_3box_1row!(vzero, false);
            }
            for _ in 0..sched.main_count {
                let leading = load_px1_to_u32x4(s0[sx]);
                sx += 1;
                step_3box_1row!(leading, true);
            }
            for _ in 0..sched.drain_count {
                step_3box_1row!(vzero, true);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn three_box_8888_y_4cols_avx2<const IN_PLACE: bool>(
        p: usize,
        p2: usize,
        divider: ScaledDividerU32,
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
        ring: &mut [[u32; 8]],
    ) {
        let total = 2 * p + p2;
        assert!(p > 0 && p2 > 0);
        ring[..2 * total].fill([0; 8]);
        let (ring_pairs, _) = ring[..2 * total].as_chunks_mut::<2>();
        let (b0, rest) = ring_pairs.split_at_mut(p);
        let (b1, b2) = rest.split_at_mut(p);

        let factor_v = _mm256_set1_epi32(divider.divisor_factor as i32);
        let half_v = _mm256_set1_epi32(divider.half() as i32);
        let shuf = shuf_u32x8_to_u8();
        let vzero = _mm256_setzero_si256();

        let mut sum0a = vzero;
        let mut sum0b = vzero;
        let mut sum1a = vzero;
        let mut sum1b = vzero;
        let mut sum2a = half_v;
        let mut sum2b = half_v;
        let mut c0 = 0usize;
        let mut c1 = 0usize;
        let mut c2 = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            let off = dst_row * dst_row_pixels + dst_col_x;
            dst[off..off + 4].fill([0; 4]);
            dst_row += 1;
        }

        macro_rules! step_3box_4cols {
            ($la:expr, $lb:expr, $write:expr) => {{
                let la = $la;
                let lb = $lb;
                sum0a = _mm256_add_epi32(sum0a, la);
                sum0b = _mm256_add_epi32(sum0b, lb);
                sum1a = _mm256_add_epi32(sum1a, sum0a);
                sum1b = _mm256_add_epi32(sum1b, sum0b);
                sum2a = _mm256_add_epi32(sum2a, sum1a);
                sum2b = _mm256_add_epi32(sum2b, sum1b);
                if $write {
                    let (px0, px1) = pack_u32x8_to_px2(divide_u32x8(sum2a, factor_v), shuf);
                    let (px2, px3) = pack_u32x8_to_px2(divide_u32x8(sum2b, factor_v), shuf);
                    let doff = dst_row * dst_row_pixels + dst_col_x;
                    dst[doff..doff + 4].copy_from_slice(&[px0, px1, px2, px3]);
                    dst_row += 1;
                }
                let s2 = &mut b2[c2];
                sum2a = _mm256_sub_epi32(sum2a, load_m256i_u32(&s2[0]));
                sum2b = _mm256_sub_epi32(sum2b, load_m256i_u32(&s2[1]));
                store_m256i_u32(sum1a, &mut s2[0]);
                store_m256i_u32(sum1b, &mut s2[1]);
                c2 += 1;
                if c2 >= b2.len() {
                    c2 = 0;
                }
                let s1 = &mut b1[c1];
                sum1a = _mm256_sub_epi32(sum1a, load_m256i_u32(&s1[0]));
                sum1b = _mm256_sub_epi32(sum1b, load_m256i_u32(&s1[1]));
                store_m256i_u32(sum0a, &mut s1[0]);
                store_m256i_u32(sum0b, &mut s1[1]);
                c1 += 1;
                if c1 >= b1.len() {
                    c1 = 0;
                }
                let s0 = &mut b0[c0];
                sum0a = _mm256_sub_epi32(sum0a, load_m256i_u32(&s0[0]));
                sum0b = _mm256_sub_epi32(sum0b, load_m256i_u32(&s0[1]));
                store_m256i_u32(la, &mut s0[0]);
                store_m256i_u32(lb, &mut s0[1]);
                c0 += 1;
                if c0 >= b0.len() {
                    c0 = 0;
                }
            }};
        }

        for _ in 0..sched.preload_src {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            src_row += 1;
            step_3box_4cols!(load_px2_to_u32x8(s4[0], s4[1]), load_px2_to_u32x8(s4[2], s4[3]), false);
        }
        for _ in 0..sched.preload_zeros {
            step_3box_4cols!(vzero, vzero, false);
        }
        for _ in 0..sched.main_count {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            src_row += 1;
            step_3box_4cols!(load_px2_to_u32x8(s4[0], s4[1]), load_px2_to_u32x8(s4[2], s4[3]), true);
        }
        for _ in 0..sched.drain_count {
            step_3box_4cols!(vzero, vzero, true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn three_box_8888_y_1col_avx2<const IN_PLACE: bool>(
        p: usize,
        p2: usize,
        divider: ScaledDividerU32,
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
        ring: &mut [[u32; 4]],
    ) {
        let total = 2 * p + p2;
        let b1_start = p;
        let b2_start = 2 * p;
        ring[..total].fill([0; 4]);

        let factor_v = _mm_set1_epi32(divider.divisor_factor as i32);
        let half_v = _mm_set1_epi32(divider.half() as i32);
        let shuf = shuf_u32x4_to_u8();
        let vzero = _mm_setzero_si128();

        let mut sum0 = vzero;
        let mut sum1 = vzero;
        let mut sum2 = half_v;
        let mut c0 = 0usize;
        let mut c1 = b1_start;
        let mut c2 = b2_start;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            dst[dst_row * dst_row_pixels + dst_col_x] = [0; 4];
            dst_row += 1;
        }

        macro_rules! step_3box_1col {
            ($leading:expr, $write:expr) => {{
                let leading = $leading;
                sum0 = _mm_add_epi32(sum0, leading);
                sum1 = _mm_add_epi32(sum1, sum0);
                sum2 = _mm_add_epi32(sum2, sum1);
                if $write {
                    dst[dst_row * dst_row_pixels + dst_col_x] =
                        pack_u32x4_to_px1(divide_u32x4(sum2, factor_v), shuf);
                    dst_row += 1;
                }
                sum2 = _mm_sub_epi32(sum2, load_m128i_u32(&ring[c2]));
                store_m128i_u32(sum1, &mut ring[c2]);
                c2 += 1;
                if c2 == total {
                    c2 = b2_start;
                }
                sum1 = _mm_sub_epi32(sum1, load_m128i_u32(&ring[c1]));
                store_m128i_u32(sum0, &mut ring[c1]);
                c1 += 1;
                if c1 == b2_start {
                    c1 = b1_start;
                }
                sum0 = _mm_sub_epi32(sum0, load_m128i_u32(&ring[c0]));
                store_m128i_u32(leading, &mut ring[c0]);
                c0 += 1;
                if c0 == b1_start {
                    c0 = 0;
                }
            }};
        }

        for _ in 0..sched.preload_src {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            src_row += 1;
            step_3box_1col!(load_px1_to_u32x4(px), false);
        }
        for _ in 0..sched.preload_zeros {
            step_3box_1col!(vzero, false);
        }
        for _ in 0..sched.main_count {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            src_row += 1;
            step_3box_1col!(load_px1_to_u32x4(px), true);
        }
        for _ in 0..sched.drain_count {
            step_3box_1col!(vzero, true);
        }
    }

    // ------------------------------------------------------------------------
    // TentPass8888 — X pass (2 rows AVX2 + 1 row SSE) & Y pass (4/2/1 cols)
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn tent_8888_x_avx2(
        window: i32,
        src_left: i32,
        src_right: i32,
        dst_right: i32,
        src: &[[u8; 4]],
        src_row_pixels: usize,
        mut src_off: usize,
        dst: &mut [[u8; 4]],
        dst_row_pixels: usize,
        mut dst_off: usize,
        rows: usize,
        scratch: &mut BlurScratch,
    ) {
        let p = (window - 1) as usize;
        let border = window - 1;
        let divisor = (window as u32) * (window as u32);
        let divider = ScaledDividerU32::new(divisor);
        let sched = compute_blur_schedule(border, src_left, src_right, dst_right);

        let total = 2 * p;
        assert!(p > 0);
        let src_need = sched.preload_src + sched.main_count;
        let dst_w = dst_right.max(0) as usize;

        let mut r = 0usize;
        if rows >= 2 {
            scratch.ring_u32x8.resize(total, [0; 8]);
            let (b0, b1) = scratch.ring_u32x8[..total].split_at_mut(p);
            let factor_v = _mm256_set1_epi32(divider.divisor_factor as i32);
            let half_v = _mm256_set1_epi32(divider.half() as i32);
            let shuf = shuf_u32x8_to_u8();
            let vzero = _mm256_setzero_si256();

            while r + 2 <= rows {
                b0.fill([0; 8]);
                b1.fill([0; 8]);
                let mut sum0 = vzero;
                let mut sum1 = half_v;
                let mut c0 = 0usize;
                let mut c1 = 0usize;

                let s0 = &src[src_off..src_off + src_need];
                let s1 = &src[src_off + src_row_pixels..src_off + src_row_pixels + src_need];
                let (d0_full, d1_full) = dst[dst_off..].split_at_mut(dst_row_pixels);
                let d0 = &mut d0_full[..dst_w];
                let d1 = &mut d1_full[..dst_w];
                let mut sx = 0usize;
                let mut dx = 0usize;

                if sched.leading_zeros > 0 {
                    d0[..sched.leading_zeros].fill([0; 4]);
                    d1[..sched.leading_zeros].fill([0; 4]);
                    dx += sched.leading_zeros;
                }

                macro_rules! step_tent_2rows {
                    ($leading:expr, $write:expr) => {{
                        let leading = $leading;
                        sum0 = _mm256_add_epi32(sum0, leading);
                        sum1 = _mm256_add_epi32(sum1, sum0);
                        if $write {
                            let (px0, px1) = pack_u32x8_to_px2(divide_u32x8(sum1, factor_v), shuf);
                            d0[dx] = px0;
                            d1[dx] = px1;
                            dx += 1;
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

                for _ in 0..sched.preload_src {
                    let leading = load_px2_to_u32x8(s0[sx], s1[sx]);
                    sx += 1;
                    step_tent_2rows!(leading, false);
                }
                for _ in 0..sched.preload_zeros {
                    step_tent_2rows!(vzero, false);
                }
                for _ in 0..sched.main_count {
                    let leading = load_px2_to_u32x8(s0[sx], s1[sx]);
                    sx += 1;
                    step_tent_2rows!(leading, true);
                }
                for _ in 0..sched.drain_count {
                    step_tent_2rows!(vzero, true);
                }

                src_off += 2 * src_row_pixels;
                dst_off += 2 * dst_row_pixels;
                r += 2;
            }
        }

        if r < rows {
            scratch.ring_u32x4.resize(total, [0; 4]);
            scratch.ring_u32x4[..total].fill([0; 4]);
            let (b0, b1) = scratch.ring_u32x4[..total].split_at_mut(p);

            let factor_v = _mm_set1_epi32(divider.divisor_factor as i32);
            let half_v = _mm_set1_epi32(divider.half() as i32);
            let shuf = shuf_u32x4_to_u8();
            let vzero = _mm_setzero_si128();

            let s0 = &src[src_off..src_off + src_need];
            let d0 = &mut dst[dst_off..dst_off + dst_w];
            let mut sum0 = vzero;
            let mut sum1 = half_v;
            let mut c0 = 0usize;
            let mut c1 = 0usize;
            let mut sx = 0usize;
            let mut dx = 0usize;

            if sched.leading_zeros > 0 {
                d0[..sched.leading_zeros].fill([0; 4]);
                dx += sched.leading_zeros;
            }

            macro_rules! step_tent_1row {
                ($leading:expr, $write:expr) => {{
                    let leading = $leading;
                    sum0 = _mm_add_epi32(sum0, leading);
                    sum1 = _mm_add_epi32(sum1, sum0);
                    if $write {
                        d0[dx] = pack_u32x4_to_px1(divide_u32x4(sum1, factor_v), shuf);
                        dx += 1;
                    }
                    let slot1 = &mut b1[c1];
                    sum1 = _mm_sub_epi32(sum1, load_m128i_u32(slot1));
                    store_m128i_u32(sum0, slot1);
                    c1 += 1;
                    if c1 >= b1.len() {
                        c1 = 0;
                    }
                    let slot0 = &mut b0[c0];
                    sum0 = _mm_sub_epi32(sum0, load_m128i_u32(slot0));
                    store_m128i_u32(leading, slot0);
                    c0 += 1;
                    if c0 >= b0.len() {
                        c0 = 0;
                    }
                }};
            }

            for _ in 0..sched.preload_src {
                let leading = load_px1_to_u32x4(s0[sx]);
                sx += 1;
                step_tent_1row!(leading, false);
            }
            for _ in 0..sched.preload_zeros {
                step_tent_1row!(vzero, false);
            }
            for _ in 0..sched.main_count {
                let leading = load_px1_to_u32x4(s0[sx]);
                sx += 1;
                step_tent_1row!(leading, true);
            }
            for _ in 0..sched.drain_count {
                step_tent_1row!(vzero, true);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn tent_8888_y_4cols_avx2<const IN_PLACE: bool>(
        p: usize,
        divider: ScaledDividerU32,
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
        ring: &mut [[u32; 8]],
    ) {
        let total = 2 * p;
        assert!(p > 0);
        ring[..2 * total].fill([0; 8]);
        let (ring_pairs, _) = ring[..2 * total].as_chunks_mut::<2>();
        let (b0, b1) = ring_pairs.split_at_mut(p);

        let factor_v = _mm256_set1_epi32(divider.divisor_factor as i32);
        let half_v = _mm256_set1_epi32(divider.half() as i32);
        let shuf = shuf_u32x8_to_u8();
        let vzero = _mm256_setzero_si256();

        let mut sum0a = vzero;
        let mut sum0b = vzero;
        let mut sum1a = half_v;
        let mut sum1b = half_v;
        let mut c0 = 0usize;
        let mut c1 = 0usize;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            let off = dst_row * dst_row_pixels + dst_col_x;
            dst[off..off + 4].fill([0; 4]);
            dst_row += 1;
        }

        macro_rules! step_tent_4cols {
            ($la:expr, $lb:expr, $write:expr) => {{
                let la = $la;
                let lb = $lb;
                sum0a = _mm256_add_epi32(sum0a, la);
                sum0b = _mm256_add_epi32(sum0b, lb);
                sum1a = _mm256_add_epi32(sum1a, sum0a);
                sum1b = _mm256_add_epi32(sum1b, sum0b);
                if $write {
                    let (px0, px1) = pack_u32x8_to_px2(divide_u32x8(sum1a, factor_v), shuf);
                    let (px2, px3) = pack_u32x8_to_px2(divide_u32x8(sum1b, factor_v), shuf);
                    let doff = dst_row * dst_row_pixels + dst_col_x;
                    dst[doff..doff + 4].copy_from_slice(&[px0, px1, px2, px3]);
                    dst_row += 1;
                }
                let s1 = &mut b1[c1];
                sum1a = _mm256_sub_epi32(sum1a, load_m256i_u32(&s1[0]));
                sum1b = _mm256_sub_epi32(sum1b, load_m256i_u32(&s1[1]));
                store_m256i_u32(sum0a, &mut s1[0]);
                store_m256i_u32(sum0b, &mut s1[1]);
                c1 += 1;
                if c1 >= b1.len() {
                    c1 = 0;
                }
                let s0 = &mut b0[c0];
                sum0a = _mm256_sub_epi32(sum0a, load_m256i_u32(&s0[0]));
                sum0b = _mm256_sub_epi32(sum0b, load_m256i_u32(&s0[1]));
                store_m256i_u32(la, &mut s0[0]);
                store_m256i_u32(lb, &mut s0[1]);
                c0 += 1;
                if c0 >= b0.len() {
                    c0 = 0;
                }
            }};
        }

        for _ in 0..sched.preload_src {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            src_row += 1;
            step_tent_4cols!(load_px2_to_u32x8(s4[0], s4[1]), load_px2_to_u32x8(s4[2], s4[3]), false);
        }
        for _ in 0..sched.preload_zeros {
            step_tent_4cols!(vzero, vzero, false);
        }
        for _ in 0..sched.main_count {
            let s4: &[[u8; 4]; 4] = if IN_PLACE {
                let off = src_row * dst_row_pixels + dst_col_x;
                dst[off..off + 4].try_into().unwrap()
            } else {
                let off = src_row * src_row_pixels + src_col_x;
                src[off..off + 4].try_into().unwrap()
            };
            src_row += 1;
            step_tent_4cols!(load_px2_to_u32x8(s4[0], s4[1]), load_px2_to_u32x8(s4[2], s4[3]), true);
        }
        for _ in 0..sched.drain_count {
            step_tent_4cols!(vzero, vzero, true);
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    fn tent_8888_y_1col_avx2<const IN_PLACE: bool>(
        p: usize,
        divider: ScaledDividerU32,
        sched: BlurLineSchedule,
        src: &[[u8; 4]],
        src_col_x: usize,
        src_row_pixels: usize,
        dst: &mut [[u8; 4]],
        dst_y_offset: usize,
        dst_col_x: usize,
        dst_row_pixels: usize,
        ring: &mut [[u32; 4]],
    ) {
        let total = 2 * p;
        let b1_start = p;
        ring[..total].fill([0; 4]);

        let factor_v = _mm_set1_epi32(divider.divisor_factor as i32);
        let half_v = _mm_set1_epi32(divider.half() as i32);
        let shuf = shuf_u32x4_to_u8();
        let vzero = _mm_setzero_si128();

        let mut sum0 = vzero;
        let mut sum1 = half_v;
        let mut c0 = 0usize;
        let mut c1 = b1_start;
        let mut src_row = 0usize;
        let mut dst_row = dst_y_offset;

        for _ in 0..sched.leading_zeros {
            dst[dst_row * dst_row_pixels + dst_col_x] = [0; 4];
            dst_row += 1;
        }

        macro_rules! step_tent_1col {
            ($leading:expr, $write:expr) => {{
                let leading = $leading;
                sum0 = _mm_add_epi32(sum0, leading);
                sum1 = _mm_add_epi32(sum1, sum0);
                if $write {
                    dst[dst_row * dst_row_pixels + dst_col_x] =
                        pack_u32x4_to_px1(divide_u32x4(sum1, factor_v), shuf);
                    dst_row += 1;
                }
                sum1 = _mm_sub_epi32(sum1, load_m128i_u32(&ring[c1]));
                store_m128i_u32(sum0, &mut ring[c1]);
                c1 += 1;
                if c1 == total {
                    c1 = b1_start;
                }
                sum0 = _mm_sub_epi32(sum0, load_m128i_u32(&ring[c0]));
                store_m128i_u32(leading, &mut ring[c0]);
                c0 += 1;
                if c0 == b1_start {
                    c0 = 0;
                }
            }};
        }

        for _ in 0..sched.preload_src {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            src_row += 1;
            step_tent_1col!(load_px1_to_u32x4(px), false);
        }
        for _ in 0..sched.preload_zeros {
            step_tent_1col!(vzero, false);
        }
        for _ in 0..sched.main_count {
            let px = if IN_PLACE {
                dst[src_row * dst_row_pixels + dst_col_x]
            } else {
                src[src_row * src_row_pixels + src_col_x]
            };
            src_row += 1;
            step_tent_1col!(load_px1_to_u32x4(px), true);
        }
        for _ in 0..sched.drain_count {
            step_tent_1col!(vzero, true);
        }
    }

    // ------------------------------------------------------------------------
    // Top-level AVX2 2D pass drivers
    // ------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    pub(super) fn eval_blur_passes_a8_avx2(
        sigma: Size,
        src: &[u8],
        src_row_pixels: usize,
        original_src_bounds: IRect,
        dst: &mut [u8],
        dst_row_pixels: usize,
        allocated_dst_bounds: IRect,
        original_dst_bounds: IRect,
        scratch: &mut BlurScratch,
    ) {
        let win_x = raster_a8_window(sigma.width);
        let win_y = raster_a8_window(sigma.height);

        let mut src_bounds = original_src_bounds;
        let mut dst_bounds = allocated_dst_bounds;

        let mut loop_start = src_bounds.left.max(dst_bounds.left);
        let mut loop_end = src_bounds.right.min(dst_bounds.right);
        let mut dst_y_offset = 0usize;
        let mut y_from_dst = false;

        if win_x > 1 {
            let y_start = src_bounds.top.max(dst_bounds.top);
            let y_end = src_bounds.bottom.min(dst_bounds.bottom);
            if y_start < y_end {
                let rows = (y_end - y_start) as usize;
                let src_off = ((y_start - src_bounds.top) as usize) * src_row_pixels;
                let dst_off = ((y_start - dst_bounds.top) as usize) * dst_row_pixels;
                let src_left = src_bounds.left - dst_bounds.left;
                let src_right = src_bounds.right - dst_bounds.left;
                let dst_right = dst_bounds.width();

                if sigma.width < 2.0 {
                    gaussian_a8_x_avx2(
                        sigma.width,
                        src_left,
                        src_right,
                        dst_right,
                        src,
                        src_row_pixels,
                        src_off,
                        dst,
                        dst_row_pixels,
                        dst_off,
                        rows,
                        &mut scratch.pad_f,
                    );
                } else {
                    a8_box_x_8rows_avx2(
                        a8_box_blur_window(sigma.width),
                        src_left,
                        src_right,
                        dst_right,
                        src,
                        src_row_pixels,
                        src_off,
                        dst,
                        dst_row_pixels,
                        dst_off,
                        rows,
                        scratch,
                    );
                }
            }
            y_from_dst = true;
            loop_start = original_dst_bounds.left;
            loop_end = original_dst_bounds.right;
            dst_y_offset = (original_dst_bounds.top - dst_bounds.top) as usize;
            src_bounds = dst_bounds;
            dst_bounds = original_dst_bounds;
        }

        if win_y > 1 && loop_start < loop_end {
            let can_inplace = y_from_dst
                && src_bounds.left == dst_bounds.left
                && src_bounds.top <= dst_bounds.top;
            if y_from_dst && !can_inplace {
                // Rare synthetic case where allocated/original bounds differ in X or top: scalar fallback.
                let mut pass_y = A8PassKind::new(sigma.height);
                let col_len = src_bounds.height() as usize;
                scratch.col_a8.resize(col_len, 0);
                let col_tmp = &mut scratch.col_a8[..col_len];
                for x in loop_start..loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    for row in 0..col_len {
                        col_tmp[row] = dst[row * dst_row_pixels + src_col_x];
                    }
                    pass_y.blur_line(
                        src_bounds.top - dst_bounds.top,
                        src_bounds.bottom - dst_bounds.top,
                        dst_bounds.height(),
                        col_tmp,
                        0,
                        1,
                        dst,
                        dst_y_offset * dst_row_pixels + dst_col_x,
                        dst_row_pixels,
                    );
                }
                return;
            }

            let y_src_left = src_bounds.top - dst_bounds.top;
            let y_src_right = src_bounds.bottom - dst_bounds.top;
            let y_dst_right = dst_bounds.height();

            if sigma.height < 2.0 {
                let radius = sigma_to_radius(sigma.height);
                let w = (2 * radius + 1) as usize;
                let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
                compute_1d_blur_kernel(sigma.height, radius, &mut kernel[..w]);
                let mut kv = [_mm256_setzero_ps(); MAX_GAUSSIAN_WINDOW];
                for i in 0..w {
                    kv[i] = _mm256_set1_ps(kernel[i]);
                }
                let sched = compute_blur_schedule(radius, y_src_left, y_src_right, y_dst_right);

                let mut x = loop_start;
                while x + 8 <= loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    if can_inplace {
                        gaussian_a8_y_8cols_avx2::<true>(
                            w, &kv, sched, src, src_col_x, src_row_pixels,
                            dst, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    } else {
                        gaussian_a8_y_8cols_avx2::<false>(
                            w, &kv, sched, src, src_col_x, src_row_pixels,
                            dst, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    }
                    x += 8;
                }
                if x < loop_end {
                    let mut pass_y = GaussianPassA8::new(sigma.height);
                    if can_inplace {
                        let col_len = src_bounds.height() as usize;
                        scratch.col_a8.resize(col_len, 0);
                        let col_tmp = &mut scratch.col_a8[..col_len];
                        while x < loop_end {
                            let col_x = (x - dst_bounds.left) as usize;
                            for row in 0..col_len {
                                col_tmp[row] = dst[row * dst_row_pixels + col_x];
                            }
                            pass_y.blur_line(
                                y_src_left, y_src_right, y_dst_right,
                                col_tmp, 0, 1,
                                dst, dst_y_offset * dst_row_pixels + col_x, dst_row_pixels,
                            );
                            x += 1;
                        }
                    } else {
                        while x < loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            pass_y.blur_line(
                                y_src_left, y_src_right, y_dst_right,
                                src, src_col_x, src_row_pixels,
                                dst, dst_y_offset * dst_row_pixels + dst_col_x, dst_row_pixels,
                            );
                            x += 1;
                        }
                    }
                }
            } else {
                let window = a8_box_blur_window(sigma.height);
                let p0 = (window - 1) as usize;
                let p1 = p0;
                let p2 = if (window & 1) == 1 { p0 } else { window as usize };
                let border = if (window & 1) == 1 {
                    3 * ((window - 1) / 2)
                } else {
                    3 * (window / 2) - 1
                };
                let w2 = (window as i64) * (window as i64);
                let w3 = w2 * (window as i64);
                let divisor = if (window & 1) == 1 { w3 } else { w3 + w2 };
                let weight = ((1.0 / (divisor as f64)) * ((1u64 << 32) as f64)).round() as u64;
                let sched = compute_blur_schedule(border, y_src_left, y_src_right, y_dst_right);

                let total = p0 + p1 + p2;
                scratch.ring_u32x8.resize(total, [0; 8]);

                let mut x = loop_start;
                while x + 8 <= loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    if can_inplace {
                        a8_box_y_8cols_avx2::<true>(
                            p0, p1, p2, weight, sched, src, src_col_x, src_row_pixels,
                            dst, dst_y_offset, dst_col_x, dst_row_pixels,
                            &mut scratch.ring_u32x8,
                        );
                    } else {
                        a8_box_y_8cols_avx2::<false>(
                            p0, p1, p2, weight, sched, src, src_col_x, src_row_pixels,
                            dst, dst_y_offset, dst_col_x, dst_row_pixels,
                            &mut scratch.ring_u32x8,
                        );
                    }
                    x += 8;
                }
                if x < loop_end {
                    let mut pass_y = A8BoxPass::new(window);
                    if can_inplace {
                        let col_len = src_bounds.height() as usize;
                        scratch.col_a8.resize(col_len, 0);
                        let col_tmp = &mut scratch.col_a8[..col_len];
                        while x < loop_end {
                            let col_x = (x - dst_bounds.left) as usize;
                            for row in 0..col_len {
                                col_tmp[row] = dst[row * dst_row_pixels + col_x];
                            }
                            pass_y.blur_line(
                                y_src_left, y_src_right, y_dst_right,
                                col_tmp, 0, 1,
                                dst, dst_y_offset * dst_row_pixels + col_x, dst_row_pixels,
                            );
                            x += 1;
                        }
                    } else {
                        while x < loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            pass_y.blur_line(
                                y_src_left, y_src_right, y_dst_right,
                                src, src_col_x, src_row_pixels,
                                dst, dst_y_offset * dst_row_pixels + dst_col_x, dst_row_pixels,
                            );
                            x += 1;
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[target_feature(enable = "avx2")]
    pub(super) fn eval_blur_passes_8888_avx2(
        sigma: Size,
        src_bytes: &[u8],
        src_row_pixels: usize,
        original_src_bounds: IRect,
        dst_bytes: &mut [u8],
        dst_row_pixels: usize,
        allocated_dst_bounds: IRect,
        original_dst_bounds: IRect,
        scratch: &mut BlurScratch,
    ) {
        let win_x = raster_8888_window(sigma.width);
        let win_y = raster_8888_window(sigma.height);

        let (src_px, _) = src_bytes.as_chunks::<4>();
        let (dst_px, _) = dst_bytes.as_chunks_mut::<4>();

        let mut src_bounds = original_src_bounds;
        let mut dst_bounds = allocated_dst_bounds;

        let mut loop_start = src_bounds.left.max(dst_bounds.left);
        let mut loop_end = src_bounds.right.min(dst_bounds.right);
        let mut dst_y_offset = 0usize;
        let mut y_from_dst = false;

        if win_x > 1 {
            let y_start = src_bounds.top.max(dst_bounds.top);
            let y_end = src_bounds.bottom.min(dst_bounds.bottom);
            if y_start < y_end {
                let rows = (y_end - y_start) as usize;
                let src_off = ((y_start - src_bounds.top) as usize) * src_row_pixels;
                let dst_off = ((y_start - dst_bounds.top) as usize) * dst_row_pixels;
                let src_left = src_bounds.left - dst_bounds.left;
                let src_right = src_bounds.right - dst_bounds.left;
                let dst_right = dst_bounds.width();

                if sigma.width < 2.0 {
                    gaussian_8888_x_avx2(
                        sigma.width,
                        src_left,
                        src_right,
                        dst_right,
                        src_px,
                        src_row_pixels,
                        src_off,
                        dst_px,
                        dst_row_pixels,
                        dst_off,
                        rows,
                        &mut scratch.pad_f,
                    );
                } else {
                    let w = box_blur_window(sigma.width);
                    if w < 255 {
                        three_box_8888_x_avx2(
                            w,
                            src_left,
                            src_right,
                            dst_right,
                            src_px,
                            src_row_pixels,
                            src_off,
                            dst_px,
                            dst_row_pixels,
                            dst_off,
                            rows,
                            scratch,
                        );
                    } else {
                        tent_8888_x_avx2(
                            3 * w / 2,
                            src_left,
                            src_right,
                            dst_right,
                            src_px,
                            src_row_pixels,
                            src_off,
                            dst_px,
                            dst_row_pixels,
                            dst_off,
                            rows,
                            scratch,
                        );
                    }
                }
            }
            y_from_dst = true;
            loop_start = original_dst_bounds.left;
            loop_end = original_dst_bounds.right;
            dst_y_offset = (original_dst_bounds.top - dst_bounds.top) as usize;
            src_bounds = dst_bounds;
            dst_bounds = original_dst_bounds;
        }

        if win_y > 1 && loop_start < loop_end {
            let can_inplace = y_from_dst
                && src_bounds.left == dst_bounds.left
                && src_bounds.top <= dst_bounds.top;
            if y_from_dst && !can_inplace {
                let mut pass_y = RgbaPassKind::new(sigma.height);
                let col_len = src_bounds.height() as usize;
                scratch.col_rgba.resize(col_len, [0; 4]);
                let col_tmp = &mut scratch.col_rgba[..col_len];
                for x in loop_start..loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    for row in 0..col_len {
                        col_tmp[row] = dst_px[row * dst_row_pixels + src_col_x];
                    }
                    pass_y.blur_line(
                        src_bounds.top - dst_bounds.top,
                        src_bounds.bottom - dst_bounds.top,
                        dst_bounds.height(),
                        col_tmp,
                        0,
                        1,
                        dst_px,
                        dst_y_offset * dst_row_pixels + dst_col_x,
                        dst_row_pixels,
                    );
                }
                return;
            }

            let y_src_left = src_bounds.top - dst_bounds.top;
            let y_src_right = src_bounds.bottom - dst_bounds.top;
            let y_dst_right = dst_bounds.height();

            if sigma.height < 2.0 {
                let radius = sigma_to_radius(sigma.height);
                let w = (2 * radius + 1) as usize;
                let mut kernel = [0.0_f32; MAX_GAUSSIAN_WINDOW];
                compute_1d_blur_kernel(sigma.height, radius, &mut kernel[..w]);
                let mut kv = [_mm256_setzero_ps(); MAX_GAUSSIAN_WINDOW];
                for i in 0..w {
                    kv[i] = _mm256_set1_ps(kernel[i]);
                }
                let sched = compute_blur_schedule(radius, y_src_left, y_src_right, y_dst_right);

                let mut x = loop_start;
                while x + 4 <= loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    if can_inplace {
                        gaussian_8888_y_4cols_avx2::<true>(
                            w, &kv, sched, src_px, src_col_x, src_row_pixels,
                            dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    } else {
                        gaussian_8888_y_4cols_avx2::<false>(
                            w, &kv, sched, src_px, src_col_x, src_row_pixels,
                            dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    }
                    x += 4;
                }
                while x < loop_end {
                    let src_col_x = (x - src_bounds.left) as usize;
                    let dst_col_x = (x - dst_bounds.left) as usize;
                    if can_inplace {
                        gaussian_8888_y_1col_avx2::<true>(
                            w, &kernel, sched, src_px, src_col_x, src_row_pixels,
                            dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    } else {
                        gaussian_8888_y_1col_avx2::<false>(
                            w, &kernel, sched, src_px, src_col_x, src_row_pixels,
                            dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                        );
                    }
                    x += 1;
                }
            } else {
                let w = box_blur_window(sigma.height);
                if w < 255 {
                    let p = (w - 1) as usize;
                    let p2 = if (w & 1) == 1 { p } else { p + 1 };
                    let border = if (w & 1) == 1 {
                        3 * ((w - 1) / 2)
                    } else {
                        3 * (w / 2) - 1
                    };
                    let w2 = w * w;
                    let w3 = w2 * w;
                    let divisor = if (w & 1) == 1 { w3 } else { w3 + w2 } as u32;
                    let divider = ScaledDividerU32::new(divisor);
                    let sched = compute_blur_schedule(border, y_src_left, y_src_right, y_dst_right);
                    let total = 2 * p + p2;

                    let mut x = loop_start;
                    if loop_end - x >= 4 {
                        scratch.ring_u32x8.resize(2 * total, [0; 8]);
                        while x + 4 <= loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            if can_inplace {
                                three_box_8888_y_4cols_avx2::<true>(
                                    p, p2, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x8,
                                );
                            } else {
                                three_box_8888_y_4cols_avx2::<false>(
                                    p, p2, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x8,
                                );
                            }
                            x += 4;
                        }
                    }
                    if x < loop_end {
                        scratch.ring_u32x4.resize(total, [0; 4]);
                        while x < loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            if can_inplace {
                                three_box_8888_y_1col_avx2::<true>(
                                    p, p2, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x4,
                                );
                            } else {
                                three_box_8888_y_1col_avx2::<false>(
                                    p, p2, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x4,
                                );
                            }
                            x += 1;
                        }
                    }
                } else {
                    let tw = 3 * w / 2;
                    let p = (tw - 1) as usize;
                    let border = tw - 1;
                    let divisor = (tw as u32) * (tw as u32);
                    let divider = ScaledDividerU32::new(divisor);
                    let sched = compute_blur_schedule(border, y_src_left, y_src_right, y_dst_right);
                    let total = 2 * p;

                    let mut x = loop_start;
                    if loop_end - x >= 4 {
                        scratch.ring_u32x8.resize(2 * total, [0; 8]);
                        while x + 4 <= loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            if can_inplace {
                                tent_8888_y_4cols_avx2::<true>(
                                    p, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x8,
                                );
                            } else {
                                tent_8888_y_4cols_avx2::<false>(
                                    p, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x8,
                                );
                            }
                            x += 4;
                        }
                    }
                    if x < loop_end {
                        scratch.ring_u32x4.resize(total, [0; 4]);
                        while x < loop_end {
                            let src_col_x = (x - src_bounds.left) as usize;
                            let dst_col_x = (x - dst_bounds.left) as usize;
                            if can_inplace {
                                tent_8888_y_1col_avx2::<true>(
                                    p, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x4,
                                );
                            } else {
                                tent_8888_y_1col_avx2::<false>(
                                    p, divider, sched, src_px, src_col_x, src_row_pixels,
                                    dst_px, dst_y_offset, dst_col_x, dst_row_pixels,
                                    &mut scratch.ring_u32x4,
                                );
                            }
                            x += 1;
                        }
                    }
                }
            }
        }
    }
}

/// Evaluates 2D separable CPU blur passes for A8 images, matching `eval_blur_passes<uint8_t>` in
/// `SkBlurEngine.cpp`.
///
/// `dst` must be zero-initialized and sized for `allocated_dst_bounds` (which equals
/// `original_dst_bounds.outset(0, sigma_to_radius(sigma.h))` when `window_x > 1`, or
/// `original_dst_bounds` otherwise).
#[allow(clippy::too_many_arguments)]
pub fn eval_blur_passes_a8(
    sigma: Size,
    src: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
) {
    let mut guard = BlurScratchGuard::acquire();
    eval_blur_passes_a8_scalar(
        sigma,
        src,
        src_row_pixels,
        original_src_bounds,
        dst,
        dst_row_pixels,
        allocated_dst_bounds,
        original_dst_bounds,
        guard.get_mut(),
    );
}

/// Safe AVX2-accelerated `eval_blur_passes_a8`, 100% bit-exact with scalar `eval_blur_passes_a8`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
pub fn eval_blur_passes_a8_avx2(
    sigma: Size,
    src: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
) {
    let mut guard = BlurScratchGuard::acquire();
    blur_avx2::eval_blur_passes_a8_avx2(
        sigma,
        src,
        src_row_pixels,
        original_src_bounds,
        dst,
        dst_row_pixels,
        allocated_dst_bounds,
        original_dst_bounds,
        guard.get_mut(),
    );
}

/// Evaluates 2D separable CPU blur passes for RGBA8/BGRA8 images, matching
/// `eval_blur_passes<uint32_t>` in `SkBlurEngine.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn eval_blur_passes_8888(
    sigma: Size,
    src_bytes: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst_bytes: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
) {
    let mut guard = BlurScratchGuard::acquire();
    eval_blur_passes_8888_scalar(
        sigma,
        src_bytes,
        src_row_pixels,
        original_src_bounds,
        dst_bytes,
        dst_row_pixels,
        allocated_dst_bounds,
        original_dst_bounds,
        guard.get_mut(),
    );
}

/// Safe AVX2-accelerated `eval_blur_passes_8888`, 100% bit-exact with scalar `eval_blur_passes_8888`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
pub fn eval_blur_passes_8888_avx2(
    sigma: Size,
    src_bytes: &[u8],
    src_row_pixels: usize,
    original_src_bounds: IRect,
    dst_bytes: &mut [u8],
    dst_row_pixels: usize,
    allocated_dst_bounds: IRect,
    original_dst_bounds: IRect,
) {
    let mut guard = BlurScratchGuard::acquire();
    blur_avx2::eval_blur_passes_8888_avx2(
        sigma,
        src_bytes,
        src_row_pixels,
        original_src_bounds,
        dst_bytes,
        dst_row_pixels,
        allocated_dst_bounds,
        original_dst_bounds,
        guard.get_mut(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_2d_blur_kernel_normalized() {
        let mut k = [0.0_f32; MAX_SAMPLES];
        let sigma = Size { width: 0.5, height: 0.5 };
        let r = ISize { width: sigma_to_radius(0.5), height: sigma_to_radius(0.5) };
        assert_eq!(r, ISize { width: 2, height: 2 });
        compute_2d_blur_kernel(sigma, r, &mut k);
        let sum: f32 = k[..25].iter().sum();
        assert!((sum - 1.0).abs() < 1e-5, "sum={sum}");
        assert_eq!(k[25], 0.0);
        assert_eq!(k[27], 0.0);
    }

    #[test]
    fn test_compute_1d_linear_kernel_sum() {
        for &sigma in &[0.5_f32, 1.0, 2.0, 4.0] {
            let r = sigma_to_radius(sigma);
            let mut ok = [V4 { x: 0.0, y: 0.0, z: 0.0, w: 0.0 }; MAX_SAMPLES / 2];
            compute_1d_blur_linear_kernel(sigma, r, &mut ok);
            let weight_sum: f32 = ok.iter().map(|v| v.y + v.w).sum();
            assert!((weight_sum - 1.0).abs() < 1e-4, "sigma={sigma} sum={weight_sum}");
        }
    }

    #[test]
    fn test_eval_blur_passes_a8_small_and_large() {
        for &sigma_val in &[1.0_f32, 4.0_f32] {
            let sigma = Size { width: sigma_val, height: sigma_val };
            let w = 16usize;
            let h = 16usize;
            let mut src = vec![0u8; w * h];
            for y in 4..12 {
                for x in 4..12 {
                    src[y * w + x] = 255;
                }
            }
            let src_b = IRect::make_ltrb(0, 0, w as i32, h as i32);
            let orig_dst_b = IRect::make_ltrb(0, 0, w as i32, h as i32);
            let ry = sigma_to_radius(sigma.height);
            let alloc_dst_b = IRect::make_ltrb(0, -ry, w as i32, h as i32 + ry);
            let mut dst = vec![0u8; (alloc_dst_b.width() * alloc_dst_b.height()) as usize];

            eval_blur_passes_a8(sigma, &src, w, src_b, &mut dst, w, alloc_dst_b, orig_dst_b);

            let y_off = (orig_dst_b.top - alloc_dst_b.top) as usize;
            let center = dst[(y_off + 8) * w + 8];
            assert!(center > 100, "sigma={sigma_val} center={center}");
            // Symmetry around (7.5, 7.5)
            assert_eq!(dst[(y_off + 4) * w + 4], dst[(y_off + 11) * w + 11]);
        }
    }

    #[test]
    fn test_eval_blur_passes_8888_all_tiers() {
        // Test Gaussian (<2), ThreeBox (2..135), and Tent (>=136)
        for &sigma_val in &[1.0_f32, 3.0_f32, 150.0_f32] {
            let sigma = Size { width: sigma_val, height: 0.0 };
            let w = 8usize;
            let h = 4usize;
            let src = vec![200u8; w * h * 4];
            let bounds = IRect::make_ltrb(0, 0, w as i32, h as i32);
            let mut dst = vec![0u8; w * h * 4];
            eval_blur_passes_8888(sigma, &src, w, bounds, &mut dst, w, bounds, bounds);
            // Center pixel must be non-zero
            assert!(dst[(2 * w + 4) * 4] > 0, "sigma={sigma_val}");
        }
    }

    #[test]
    fn test_stable_key_offset() {
        assert_eq!(stable_key_offset(2), 0);
        assert_eq!(stable_key_offset(4), 0);
        assert_eq!(stable_key_offset(5), 1);
        assert_eq!(stable_key_offset(28), 5);
    }
}
