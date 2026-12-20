//! C++/Rust FFI bindings for `skia-rs-raster-opts-highp` (`P6A.10b`:
//! complete `highp` 32-bit `f32` software `SkRasterPipeline` engine + SkRP bytecode VM).
//!
//! All `unsafe` raw-pointer decoding of `SkRasterPipelineContexts::*` structs, scanline
//! pixel buffers, C callbacks, and x86 SSE reciprocal intrinsics lives strictly inside
//! this file; the entire stage engine and SkRP VM execute inside `#![forbid(unsafe_code)]`
//! `skia-rs-raster-opts-highp`.

use std::cell::Cell;
use std::ffi::c_void;
#[cfg(target_arch = "x86_64")]
use std::mem::MaybeUninit;
use std::ptr;

#[cfg(target_arch = "x86_64")]
use skia_rs_raster_opts_highp::run_pipeline_avx2;
use skia_rs_raster_opts_highp::{
    compile_program, has_highp_op, run_pipeline, BinaryOpKind, CompiledHighpProgram, GatherDesc,
    HighpMemory, HighpOp, HighpStage, HotFloatBinOp, HotFloatUnaryOp, HotIntBinOp, IndirectDesc,
    MipmapField, PerlinNoiseParams, SamplerField, ShuffleDesc, SwizzleCopyDesc, TernaryOpKind,
    TileParams, TraceVarDesc, TransferFn, UnaryOpKind, HIGHP_N, JUST_RETURN_TAG, NUM_HIGHP_OPS,
    SLOT_BYTES,
};

// ============================================================================
// Public FFI structs & callback typedefs (all prefixed `RasterOptsHighp*`)
// ============================================================================

/// ABI-compatible mirror of C++ `SkRasterPipelineStage { void (*fn)(); void* ctx; }`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RasterOptsHighpStage {
    pub fn_tag: usize,
    pub ctx: *mut c_void,
}

/// C trampoline for `SkSL::TraceHook::{line, enter, exit, scope}`.
pub type RasterOptsHighpTraceIntFn = Option<unsafe extern "C" fn(*mut c_void, i32)>;

/// C trampoline for `SkSL::TraceHook::var`.
pub type RasterOptsHighpTraceVarFn = Option<unsafe extern "C" fn(*mut c_void, i32, i32)>;

/// C callback pointer inside `SkRasterPipelineContexts::CallbackCtx`.
pub type RasterOptsHighpStageCallbackFn = Option<unsafe extern "C" fn(*mut c_void, i32)>;

/// Trampoline vtable passed by `RasterOptsHighp_rust.cpp` to invoke C++ `SkSL::TraceHook`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RasterOptsHighpTraceFns {
    pub line: RasterOptsHighpTraceIntFn,
    pub var: RasterOptsHighpTraceVarFn,
    pub enter: RasterOptsHighpTraceIntFn,
    pub exit: RasterOptsHighpTraceIntFn,
    pub scope: RasterOptsHighpTraceIntFn,
}

impl Default for RasterOptsHighpTraceFns {
    fn default() -> Self {
        Self {
            line: None,
            var: None,
            enter: None,
            exit: None,
            scope: None,
        }
    }
}

// ============================================================================
// Internal C++ context mirrors (`src/core/SkRasterPipelineOpContexts.h`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCMemoryCtx {
    pixels: *mut c_void,
    stride: i32,
}

impl Default for RasterOptsHighpCMemoryCtx {
    fn default() -> Self {
        Self {
            pixels: ptr::null_mut(),
            stride: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCGatherCtx {
    pixels: *const c_void,
    stride: i32,
    width: f32,
    height: f32,
    weights: [f32; 16],
    round_down_at_integer: bool,
}

impl Default for RasterOptsHighpCGatherCtx {
    fn default() -> Self {
        Self {
            pixels: ptr::null(),
            stride: 0,
            width: 0.0,
            height: 0.0,
            weights: [0.0; 16],
            round_down_at_integer: false,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCSamplerCtx {
    x: [f32; 16],
    y: [f32; 16],
    fx: [f32; 16],
    fy: [f32; 16],
    scalex: [f32; 16],
    scaley: [f32; 16],
    weights: [f32; 16],
    wx: [f32; 64],
    wy: [f32; 64],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTileCtx {
    scale: f32,
    inv_scale: f32,
    mirror_bias_dir: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCDecalTileCtx {
    mask: [u32; 16],
    limit_x: f32,
    limit_y: f32,
    inclusive_edge_x: f32,
    inclusive_edge_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCPerlinNoiseCtx {
    noise_type: i32,
    base_frequency_x: f32,
    base_frequency_y: f32,
    stitch_data_in_x: f32,
    stitch_data_in_y: f32,
    stitching: bool,
    num_octaves: i32,
    lattice_selector: *const u8,
    noise_data: *const u16,
}

impl Default for RasterOptsHighpCPerlinNoiseCtx {
    fn default() -> Self {
        Self {
            noise_type: 0,
            base_frequency_x: 0.0,
            base_frequency_y: 0.0,
            stitch_data_in_x: 0.0,
            stitch_data_in_y: 0.0,
            stitching: false,
            num_octaves: 0,
            lattice_selector: ptr::null(),
            noise_data: ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCMipmapCtx {
    x: [f32; 16],
    y: [f32; 16],
    r: [f32; 16],
    g: [f32; 16],
    b: [f32; 16],
    a: [f32; 16],
    scale_x: f32,
    scale_y: f32,
    lower_weight: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCCoordClampCtx {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCCallbackCtx {
    callback_fn: RasterOptsHighpStageCallbackFn,
    rgba: [f32; 64],
    read_from: *mut f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCGradientCtx {
    stop_count: usize,
    factors: [*const f32; 4],
    biases: [*const f32; 4],
    ts: *const f32,
}

impl Default for RasterOptsHighpCGradientCtx {
    fn default() -> Self {
        Self {
            stop_count: 0,
            factors: [ptr::null(); 4],
            biases: [ptr::null(); 4],
            ts: ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCEvenlySpaced2StopGradientCtx {
    factor: [f32; 4],
    bias: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCConical2PtCtx {
    mask: [u32; 16],
    p0: f32,
    p1: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct RasterOptsHighpCUniformColorCtx {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    rgba: [u16; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCEmbossCtx {
    mul: RasterOptsHighpCMemoryCtx,
    add: RasterOptsHighpCMemoryCtx,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTablesCtx {
    r: *const u8,
    g: *const u8,
    b: *const u8,
    a: *const u8,
}

impl Default for RasterOptsHighpCTablesCtx {
    fn default() -> Self {
        Self {
            r: ptr::null(),
            g: ptr::null(),
            b: ptr::null(),
            a: ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTransferFunction {
    g: f32,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCInitLaneMasksCtx {
    tail: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCConstantCtx {
    value: i32,
    dst: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCUniformCtx {
    dst: *mut i32,
    src: *const i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCBinaryOpCtx {
    dst: u32,
    src: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTernaryOpCtx {
    dst: u32,
    delta: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCMatrixMultiplyCtx {
    dst: u32,
    left_columns: u8,
    left_rows: u8,
    right_columns: u8,
    right_rows: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCSwizzleCtx {
    dst: u32,
    offsets: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCShuffleCtx {
    ptr: *mut i32,
    count: i32,
    offsets: [u16; 16],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCSwizzleCopyCtx {
    dst: *mut i32,
    src: *const i32,
    offsets: [u16; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCCopyIndirectCtx {
    dst: *mut i32,
    src: *const i32,
    indirect_offset: *const u32,
    indirect_limit: u32,
    slots: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCSwizzleCopyIndirectCtx {
    dst: *mut i32,
    src: *const i32,
    indirect_offset: *const u32,
    indirect_limit: u32,
    slots: u32,
    offsets: [u16; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCBranchCtx {
    offset: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCBranchIfAllLanesActiveCtx {
    offset: i32,
    tail: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCBranchIfEqualCtx {
    offset: i32,
    value: i32,
    ptr: *const i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCCaseOpCtx {
    expected_value: i32,
    offset: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTraceFuncCtx {
    trace_mask: *const i32,
    trace_hook: *mut c_void,
    func_idx: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTraceScopeCtx {
    trace_mask: *const i32,
    trace_hook: *mut c_void,
    delta: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTraceLineCtx {
    trace_mask: *const i32,
    trace_hook: *mut c_void,
    line_number: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsHighpCTraceVarCtx {
    trace_mask: *const i32,
    trace_hook: *mut c_void,
    slot_idx: i32,
    num_slots: i32,
    data: *const i32,
    indirect_offset: *const u32,
    indirect_limit: u32,
}

// ============================================================================
// Reusable TLS scratch vector (zero per-span heap allocs on RuntimeEffects!)
// ============================================================================

struct ScratchVec<T>(Vec<T>);

impl<T> ScratchVec<T> {
    #[inline(always)]
    const fn new() -> Self {
        Self(Vec::new())
    }

    #[inline(always)]
    fn push(&mut self, val: T) -> usize {
        let id = self.0.len();
        self.0.push(val);
        id
    }

    #[inline(always)]
    fn as_slice(&self) -> &[T] {
        &self.0
    }

    #[inline(always)]
    fn as_mut_slice(&mut self) -> &mut [T] {
        &mut self.0
    }

    #[inline(always)]
    fn len(&self) -> usize {
        self.0.len()
    }

    #[inline(always)]
    fn into_vec(self) -> Vec<T> {
        self.0
    }

    #[inline(always)]
    fn clear(&mut self) {
        self.0.clear();
    }

    #[inline(always)]
    fn capacity(&self) -> usize {
        self.0.capacity()
    }

    #[inline]
    fn cap_to(&mut self, max_cap: usize) {
        if self.0.capacity() > max_cap {
            self.0.shrink_to(max_cap);
        }
    }
}

// ============================================================================
// Inline AVX2 maskload/maskstore & branchless 4/2/1 helpers (ZERO memcpy!)
// ============================================================================

#[cfg(target_arch = "x86_64")]
static LANE_SLIDING_MASK: [i32; 16] = [-1, -1, -1, -1, -1, -1, -1, -1, 0, 0, 0, 0, 0, 0, 0, 0];

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn load_u32_avx2(src: *const u8, count: usize, out: &mut [u32; HIGHP_N]) {
    use std::arch::x86_64::{
        __m256i, _mm256_loadu_si256, _mm256_maskload_epi32, _mm256_storeu_si256,
    };
    let v = if count == HIGHP_N {
        _mm256_loadu_si256(src as *const __m256i)
    } else {
        let mask = _mm256_loadu_si256(
            LANE_SLIDING_MASK.as_ptr().add(HIGHP_N - count) as *const __m256i,
        );
        _mm256_maskload_epi32(src as *const i32, mask)
    };
    _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, v);
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn store_u32_avx2(dst: *mut u8, count: usize, vals: &[u32; HIGHP_N]) {
    use std::arch::x86_64::{
        __m256i, _mm256_loadu_si256, _mm256_maskstore_epi32, _mm256_storeu_si256,
    };
    let v = _mm256_loadu_si256(vals.as_ptr() as *const __m256i);
    if count == HIGHP_N {
        _mm256_storeu_si256(dst as *mut __m256i, v);
    } else {
        let mask = _mm256_loadu_si256(
            LANE_SLIDING_MASK.as_ptr().add(HIGHP_N - count) as *const __m256i,
        );
        _mm256_maskstore_epi32(dst as *mut i32, mask, v);
    }
}

#[inline(always)]
unsafe fn load_u32_inline(src: *const u8, count: usize, out: &mut [u32; HIGHP_N]) {
    if count == HIGHP_N {
        ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, HIGHP_N * 4);
    } else {
        *out = [0; HIGHP_N];
        let dst = out.as_mut_ptr() as *mut u8;
        let mut off = 0usize;
        if (count & 4) != 0 {
            ptr::copy_nonoverlapping(src, dst, 16);
            off = 16;
        }
        if (count & 2) != 0 {
            ptr::copy_nonoverlapping(src.add(off), dst.add(off), 8);
            off += 8;
        }
        if (count & 1) != 0 {
            ptr::copy_nonoverlapping(src.add(off), dst.add(off), 4);
        }
    }
}

#[inline(always)]
unsafe fn store_u32_inline(dst: *mut u8, count: usize, vals: &[u32; HIGHP_N]) {
    let src = vals.as_ptr() as *const u8;
    if count == HIGHP_N {
        ptr::copy_nonoverlapping(src, dst, HIGHP_N * 4);
    } else {
        let mut off = 0usize;
        if (count & 4) != 0 {
            ptr::copy_nonoverlapping(src, dst, 16);
            off = 16;
        }
        if (count & 2) != 0 {
            ptr::copy_nonoverlapping(src.add(off), dst.add(off), 8);
            off += 8;
        }
        if (count & 1) != 0 {
            ptr::copy_nonoverlapping(src.add(off), dst.add(off), 4);
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn rcp_fast_8_avx2(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_rcp_ps, _mm256_storeu_ps};
    let x = _mm256_loadu_ps(v.as_ptr());
    let r = _mm256_rcp_ps(x);
    let mut out = MaybeUninit::<[f32; HIGHP_N]>::uninit();
    _mm256_storeu_ps(out.as_mut_ptr() as *mut f32, r);
    out.assume_init()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn rcp_precise_8_avx2(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use std::arch::x86_64::{
        _mm256_fnmadd_ps, _mm256_loadu_ps, _mm256_mul_ps, _mm256_rcp_ps, _mm256_set1_ps,
        _mm256_storeu_ps,
    };
    let x = _mm256_loadu_ps(v.as_ptr());
    let e = _mm256_rcp_ps(x);
    let r = _mm256_mul_ps(_mm256_fnmadd_ps(x, e, _mm256_set1_ps(2.0)), e);
    let mut out = MaybeUninit::<[f32; HIGHP_N]>::uninit();
    _mm256_storeu_ps(out.as_mut_ptr() as *mut f32, r);
    out.assume_init()
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn rsqrt_8_avx2(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_rsqrt_ps, _mm256_storeu_ps};
    let x = _mm256_loadu_ps(v.as_ptr());
    let r = _mm256_rsqrt_ps(x);
    let mut out = MaybeUninit::<[f32; HIGHP_N]>::uninit();
    _mm256_storeu_ps(out.as_mut_ptr() as *mut f32, r);
    out.assume_init()
}

// ============================================================================
// Register-resident AVX2+FMA SkRP VM slot helpers (ZERO stack spills!)
// ============================================================================

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn copy_base_slots_unmasked_avx2(base: *mut u8, dst_off: usize, src_off: usize, count: u8) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    let s = base.wrapping_add(src_off) as *const f32;
    let d = base.wrapping_add(dst_off) as *mut f32;
    match count {
        1 => {
            let v0 = _mm256_loadu_ps(s);
            _mm256_storeu_ps(d, v0);
        }
        2 => {
            let v0 = _mm256_loadu_ps(s);
            let v1 = _mm256_loadu_ps(s.add(HIGHP_N));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
        }
        3 => {
            let v0 = _mm256_loadu_ps(s);
            let v1 = _mm256_loadu_ps(s.add(HIGHP_N));
            let v2 = _mm256_loadu_ps(s.add(2 * HIGHP_N));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v2);
        }
        4 => {
            let v0 = _mm256_loadu_ps(s);
            let v1 = _mm256_loadu_ps(s.add(HIGHP_N));
            let v2 = _mm256_loadu_ps(s.add(2 * HIGHP_N));
            let v3 = _mm256_loadu_ps(s.add(3 * HIGHP_N));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v2);
            _mm256_storeu_ps(d.add(3 * HIGHP_N), v3);
        }
        _ => {
            for k in 0..(count as usize) {
                let v = _mm256_loadu_ps(s.add(k * HIGHP_N));
                _mm256_storeu_ps(d.add(k * HIGHP_N), v);
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn blend_ps_no_maskstore(
    dv: std::arch::x86_64::__m256,
    sv: std::arch::x86_64::__m256,
    m: std::arch::x86_64::__m256,
) -> std::arch::x86_64::__m256 {
    let out: std::arch::x86_64::__m256;
    std::arch::asm!(
        "vblendvps {out}, {dv}, {sv}, {m}",
        dv = in(ymm_reg) dv,
        sv = in(ymm_reg) sv,
        m = in(ymm_reg) m,
        out = lateout(ymm_reg) out,
        options(pure, nomem, nostack, preserves_flags),
    );
    out
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn copy_base_slots_masked_avx2(
    base: *mut u8,
    dst_off: usize,
    src_off: usize,
    count: u8,
    mask: &[f32; HIGHP_N],
) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    let s = base.wrapping_add(src_off) as *const f32;
    let d = base.wrapping_add(dst_off) as *mut f32;
    // Emit `vmovups + vblendvps + vmovups` directly (avoiding LLVM's CombineBlendStore
    // turning `_mm256_blendv_ps` + store into microcoded/STLF-stalling `vmaskmovps`).
    let m = _mm256_loadu_ps(mask.as_ptr());
    match count {
        1 => {
            let sv0 = _mm256_loadu_ps(s);
            let dv0 = _mm256_loadu_ps(d);
            _mm256_storeu_ps(d, blend_ps_no_maskstore(dv0, sv0, m));
        }
        2 => {
            let sv0 = _mm256_loadu_ps(s);
            let sv1 = _mm256_loadu_ps(s.add(HIGHP_N));
            let dv0 = _mm256_loadu_ps(d);
            let dv1 = _mm256_loadu_ps(d.add(HIGHP_N));
            _mm256_storeu_ps(d, blend_ps_no_maskstore(dv0, sv0, m));
            _mm256_storeu_ps(d.add(HIGHP_N), blend_ps_no_maskstore(dv1, sv1, m));
        }
        3 => {
            let sv0 = _mm256_loadu_ps(s);
            let sv1 = _mm256_loadu_ps(s.add(HIGHP_N));
            let sv2 = _mm256_loadu_ps(s.add(2 * HIGHP_N));
            let dv0 = _mm256_loadu_ps(d);
            let dv1 = _mm256_loadu_ps(d.add(HIGHP_N));
            let dv2 = _mm256_loadu_ps(d.add(2 * HIGHP_N));
            _mm256_storeu_ps(d, blend_ps_no_maskstore(dv0, sv0, m));
            _mm256_storeu_ps(d.add(HIGHP_N), blend_ps_no_maskstore(dv1, sv1, m));
            _mm256_storeu_ps(d.add(2 * HIGHP_N), blend_ps_no_maskstore(dv2, sv2, m));
        }
        4 => {
            let sv0 = _mm256_loadu_ps(s);
            let sv1 = _mm256_loadu_ps(s.add(HIGHP_N));
            let sv2 = _mm256_loadu_ps(s.add(2 * HIGHP_N));
            let sv3 = _mm256_loadu_ps(s.add(3 * HIGHP_N));
            let dv0 = _mm256_loadu_ps(d);
            let dv1 = _mm256_loadu_ps(d.add(HIGHP_N));
            let dv2 = _mm256_loadu_ps(d.add(2 * HIGHP_N));
            let dv3 = _mm256_loadu_ps(d.add(3 * HIGHP_N));
            _mm256_storeu_ps(d, blend_ps_no_maskstore(dv0, sv0, m));
            _mm256_storeu_ps(d.add(HIGHP_N), blend_ps_no_maskstore(dv1, sv1, m));
            _mm256_storeu_ps(d.add(2 * HIGHP_N), blend_ps_no_maskstore(dv2, sv2, m));
            _mm256_storeu_ps(d.add(3 * HIGHP_N), blend_ps_no_maskstore(dv3, sv3, m));
        }
        _ => {
            for k in 0..(count as usize) {
                let sv = _mm256_loadu_ps(s.add(k * HIGHP_N));
                let dv = _mm256_loadu_ps(d.add(k * HIGHP_N));
                _mm256_storeu_ps(d.add(k * HIGHP_N), blend_ps_no_maskstore(dv, sv, m));
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn swizzle_base_slots_avx2(base: *mut u8, dst_off: usize, offsets: [u8; 4], count: u8) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    let d = base.wrapping_add(dst_off);
    match count {
        1 => {
            let v0 = _mm256_loadu_ps(d.wrapping_add(offsets[0] as usize) as *const f32);
            _mm256_storeu_ps(d as *mut f32, v0);
        }
        2 => {
            let v0 = _mm256_loadu_ps(d.wrapping_add(offsets[0] as usize) as *const f32);
            let v1 = _mm256_loadu_ps(d.wrapping_add(offsets[1] as usize) as *const f32);
            _mm256_storeu_ps(d as *mut f32, v0);
            _mm256_storeu_ps(d.wrapping_add(SLOT_BYTES) as *mut f32, v1);
        }
        3 => {
            let v0 = _mm256_loadu_ps(d.wrapping_add(offsets[0] as usize) as *const f32);
            let v1 = _mm256_loadu_ps(d.wrapping_add(offsets[1] as usize) as *const f32);
            let v2 = _mm256_loadu_ps(d.wrapping_add(offsets[2] as usize) as *const f32);
            _mm256_storeu_ps(d as *mut f32, v0);
            _mm256_storeu_ps(d.wrapping_add(SLOT_BYTES) as *mut f32, v1);
            _mm256_storeu_ps(d.wrapping_add(2 * SLOT_BYTES) as *mut f32, v2);
        }
        4 => {
            let v0 = _mm256_loadu_ps(d.wrapping_add(offsets[0] as usize) as *const f32);
            let v1 = _mm256_loadu_ps(d.wrapping_add(offsets[1] as usize) as *const f32);
            let v2 = _mm256_loadu_ps(d.wrapping_add(offsets[2] as usize) as *const f32);
            let v3 = _mm256_loadu_ps(d.wrapping_add(offsets[3] as usize) as *const f32);
            _mm256_storeu_ps(d as *mut f32, v0);
            _mm256_storeu_ps(d.wrapping_add(SLOT_BYTES) as *mut f32, v1);
            _mm256_storeu_ps(d.wrapping_add(2 * SLOT_BYTES) as *mut f32, v2);
            _mm256_storeu_ps(d.wrapping_add(3 * SLOT_BYTES) as *mut f32, v3);
        }
        _ => {}
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn copy_base_immutables_unmasked_avx2(
    base: *mut u8,
    dst_off: usize,
    src_off: usize,
    count: u8,
) {
    use std::arch::x86_64::{_mm256_broadcast_ss, _mm256_storeu_ps};
    let s = base.wrapping_add(src_off) as *const f32;
    let d = base.wrapping_add(dst_off) as *mut f32;
    match count {
        1 => {
            let v0 = _mm256_broadcast_ss(&*s);
            _mm256_storeu_ps(d, v0);
        }
        2 => {
            let v0 = _mm256_broadcast_ss(&*s);
            let v1 = _mm256_broadcast_ss(&*s.add(1));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
        }
        3 => {
            let v0 = _mm256_broadcast_ss(&*s);
            let v1 = _mm256_broadcast_ss(&*s.add(1));
            let v2 = _mm256_broadcast_ss(&*s.add(2));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v2);
        }
        4 => {
            let v0 = _mm256_broadcast_ss(&*s);
            let v1 = _mm256_broadcast_ss(&*s.add(1));
            let v2 = _mm256_broadcast_ss(&*s.add(2));
            let v3 = _mm256_broadcast_ss(&*s.add(3));
            _mm256_storeu_ps(d, v0);
            _mm256_storeu_ps(d.add(HIGHP_N), v1);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v2);
            _mm256_storeu_ps(d.add(3 * HIGHP_N), v3);
        }
        _ => {
            for k in 0..(count as usize) {
                let v = _mm256_broadcast_ss(&*s.add(k));
                _mm256_storeu_ps(d.add(k * HIGHP_N), v);
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn splat_base_constant_avx2(base: *mut u8, dst_off: usize, val: u32, count: u8) {
    use std::arch::x86_64::{_mm256_castsi256_ps, _mm256_set1_epi32, _mm256_storeu_ps};
    let d = base.wrapping_add(dst_off) as *mut f32;
    let v = _mm256_castsi256_ps(_mm256_set1_epi32(val as i32));
    match count {
        1 => _mm256_storeu_ps(d, v),
        2 => {
            _mm256_storeu_ps(d, v);
            _mm256_storeu_ps(d.add(HIGHP_N), v);
        }
        3 => {
            _mm256_storeu_ps(d, v);
            _mm256_storeu_ps(d.add(HIGHP_N), v);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v);
        }
        4 => {
            _mm256_storeu_ps(d, v);
            _mm256_storeu_ps(d.add(HIGHP_N), v);
            _mm256_storeu_ps(d.add(2 * HIGHP_N), v);
            _mm256_storeu_ps(d.add(3 * HIGHP_N), v);
        }
        _ => {
            for k in 0..(count as usize) {
                _mm256_storeu_ps(d.add(k * HIGHP_N), v);
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn apply_f32_binop_avx2(
    d: std::arch::x86_64::__m256,
    s: std::arch::x86_64::__m256,
    op: HotFloatBinOp,
) -> std::arch::x86_64::__m256 {
    use std::arch::x86_64::*;
    match op {
        HotFloatBinOp::Add => _mm256_add_ps(d, s),
        HotFloatBinOp::Sub => _mm256_sub_ps(d, s),
        HotFloatBinOp::Mul => _mm256_mul_ps(d, s),
        HotFloatBinOp::Div => _mm256_div_ps(d, s),
        HotFloatBinOp::Min => _mm256_min_ps(d, s),
        HotFloatBinOp::Max => _mm256_max_ps(d, s),
        HotFloatBinOp::Cmplt => _mm256_cmp_ps::<_CMP_LT_OQ>(d, s),
        HotFloatBinOp::Cmple => _mm256_cmp_ps::<_CMP_LE_OQ>(d, s),
        HotFloatBinOp::Cmpeq => _mm256_cmp_ps::<_CMP_EQ_OQ>(d, s),
        HotFloatBinOp::Cmpne => _mm256_cmp_ps::<_CMP_NEQ_UQ>(d, s),
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn slot_binary_adj_f32_avx2(p: *mut f32, count: u8, op: HotFloatBinOp) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    match count {
        1 => {
            let d0 = _mm256_loadu_ps(p);
            let s0 = _mm256_loadu_ps(p.add(HIGHP_N));
            _mm256_storeu_ps(p, apply_f32_binop_avx2(d0, s0, op));
        }
        2 => {
            let d0 = _mm256_loadu_ps(p);
            let s0 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            _mm256_storeu_ps(p, apply_f32_binop_avx2(d0, s0, op));
            let d1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let s1 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_binop_avx2(d1, s1, op));
        }
        3 => {
            let d0 = _mm256_loadu_ps(p);
            let s0 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            _mm256_storeu_ps(p, apply_f32_binop_avx2(d0, s0, op));
            let d1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let s1 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_binop_avx2(d1, s1, op));
            let d2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let s2 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            _mm256_storeu_ps(p.add(2 * HIGHP_N), apply_f32_binop_avx2(d2, s2, op));
        }
        4 => {
            let d0 = _mm256_loadu_ps(p);
            let s0 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            _mm256_storeu_ps(p, apply_f32_binop_avx2(d0, s0, op));
            let d1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let s1 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_binop_avx2(d1, s1, op));
            let d2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let s2 = _mm256_loadu_ps(p.add(6 * HIGHP_N));
            _mm256_storeu_ps(p.add(2 * HIGHP_N), apply_f32_binop_avx2(d2, s2, op));
            let d3 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let s3 = _mm256_loadu_ps(p.add(7 * HIGHP_N));
            _mm256_storeu_ps(p.add(3 * HIGHP_N), apply_f32_binop_avx2(d3, s3, op));
        }
        _ => {
            let n = count as usize;
            let delta = n * HIGHP_N;
            for k in 0..n {
                let d = _mm256_loadu_ps(p.add(k * HIGHP_N));
                let s = _mm256_loadu_ps(p.add(k * HIGHP_N + delta));
                _mm256_storeu_ps(p.add(k * HIGHP_N), apply_f32_binop_avx2(d, s, op));
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn slot_binary_imm_f32_avx2(d: *mut f32, val: u32, op: HotFloatBinOp) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_set1_ps, _mm256_storeu_ps};
    let dv = _mm256_loadu_ps(d);
    let sv = _mm256_set1_ps(f32::from_bits(val));
    _mm256_storeu_ps(d, apply_f32_binop_avx2(dv, sv, op));
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn apply_i32_binop_avx2(
    d: std::arch::x86_64::__m256i,
    s: std::arch::x86_64::__m256i,
    op: HotIntBinOp,
) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    match op {
        HotIntBinOp::Add => _mm256_add_epi32(d, s),
        HotIntBinOp::Sub => _mm256_sub_epi32(d, s),
        HotIntBinOp::Mul => _mm256_mullo_epi32(d, s),
        HotIntBinOp::And => _mm256_and_si256(d, s),
        HotIntBinOp::Or => _mm256_or_si256(d, s),
        HotIntBinOp::Xor => _mm256_xor_si256(d, s),
        HotIntBinOp::Cmplt => _mm256_cmpgt_epi32(s, d),
        HotIntBinOp::Cmple => _mm256_xor_si256(_mm256_cmpgt_epi32(d, s), _mm256_set1_epi32(-1)),
        HotIntBinOp::Cmpeq => _mm256_cmpeq_epi32(d, s),
        HotIntBinOp::Cmpne => _mm256_xor_si256(_mm256_cmpeq_epi32(d, s), _mm256_set1_epi32(-1)),
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn slot_binary_adj_i32_avx2(p: *mut i32, op: HotIntBinOp) {
    use std::arch::x86_64::{__m256i, _mm256_loadu_si256, _mm256_storeu_si256};
    let d = _mm256_loadu_si256(p as *const __m256i);
    let s = _mm256_loadu_si256(p.add(HIGHP_N) as *const __m256i);
    _mm256_storeu_si256(p as *mut __m256i, apply_i32_binop_avx2(d, s, op));
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn slot_binary_imm_i32_avx2(d: *mut i32, val: u32, op: HotIntBinOp) {
    use std::arch::x86_64::{__m256i, _mm256_loadu_si256, _mm256_set1_epi32, _mm256_storeu_si256};
    let dv = _mm256_loadu_si256(d as *const __m256i);
    let sv = _mm256_set1_epi32(val as i32);
    _mm256_storeu_si256(d as *mut __m256i, apply_i32_binop_avx2(dv, sv, op));
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn apply_f32_unary_avx2(
    v: std::arch::x86_64::__m256,
    op: HotFloatUnaryOp,
) -> std::arch::x86_64::__m256 {
    use std::arch::x86_64::*;
    match op {
        HotFloatUnaryOp::Floor => _mm256_floor_ps(v),
        HotFloatUnaryOp::Ceil => _mm256_ceil_ps(v),
        HotFloatUnaryOp::Sqrt => _mm256_sqrt_ps(v),
        HotFloatUnaryOp::Invsqrt => _mm256_rsqrt_ps(v),
        HotFloatUnaryOp::CastToFloatFromInt => _mm256_cvtepi32_ps(_mm256_castps_si256(v)),
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn slot_unary_f32_avx2(p: *mut f32, count: u8, op: HotFloatUnaryOp) {
    use std::arch::x86_64::{_mm256_loadu_ps, _mm256_storeu_ps};
    match count {
        1 => {
            let v0 = _mm256_loadu_ps(p);
            _mm256_storeu_ps(p, apply_f32_unary_avx2(v0, op));
        }
        2 => {
            let v0 = _mm256_loadu_ps(p);
            _mm256_storeu_ps(p, apply_f32_unary_avx2(v0, op));
            let v1 = _mm256_loadu_ps(p.add(HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_unary_avx2(v1, op));
        }
        3 => {
            let v0 = _mm256_loadu_ps(p);
            _mm256_storeu_ps(p, apply_f32_unary_avx2(v0, op));
            let v1 = _mm256_loadu_ps(p.add(HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_unary_avx2(v1, op));
            let v2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            _mm256_storeu_ps(p.add(2 * HIGHP_N), apply_f32_unary_avx2(v2, op));
        }
        4 => {
            let v0 = _mm256_loadu_ps(p);
            _mm256_storeu_ps(p, apply_f32_unary_avx2(v0, op));
            let v1 = _mm256_loadu_ps(p.add(HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), apply_f32_unary_avx2(v1, op));
            let v2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            _mm256_storeu_ps(p.add(2 * HIGHP_N), apply_f32_unary_avx2(v2, op));
            let v3 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            _mm256_storeu_ps(p.add(3 * HIGHP_N), apply_f32_unary_avx2(v3, op));
        }
        _ => {
            for k in 0..(count as usize) {
                let v = _mm256_loadu_ps(p.add(k * HIGHP_N));
                _mm256_storeu_ps(p.add(k * HIGHP_N), apply_f32_unary_avx2(v, op));
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn slot_mix_f32_avx2(p: *mut f32, count: u8) {
    use std::arch::x86_64::{_mm256_fmadd_ps, _mm256_loadu_ps, _mm256_storeu_ps, _mm256_sub_ps};
    match count {
        1 => {
            let a0 = _mm256_loadu_ps(p);
            let x0 = _mm256_loadu_ps(p.add(HIGHP_N));
            let y0 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            _mm256_storeu_ps(p, _mm256_fmadd_ps(_mm256_sub_ps(y0, x0), a0, x0));
        }
        2 => {
            let a0 = _mm256_loadu_ps(p);
            let x0 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let y0 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            _mm256_storeu_ps(p, _mm256_fmadd_ps(_mm256_sub_ps(y0, x0), a0, x0));
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let x1 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let y1 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), _mm256_fmadd_ps(_mm256_sub_ps(y1, x1), a1, x1));
        }
        3 => {
            let a0 = _mm256_loadu_ps(p);
            let x0 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let y0 = _mm256_loadu_ps(p.add(6 * HIGHP_N));
            _mm256_storeu_ps(p, _mm256_fmadd_ps(_mm256_sub_ps(y0, x0), a0, x0));
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let x1 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            let y1 = _mm256_loadu_ps(p.add(7 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), _mm256_fmadd_ps(_mm256_sub_ps(y1, x1), a1, x1));
            let a2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let x2 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            let y2 = _mm256_loadu_ps(p.add(8 * HIGHP_N));
            _mm256_storeu_ps(
                p.add(2 * HIGHP_N),
                _mm256_fmadd_ps(_mm256_sub_ps(y2, x2), a2, x2),
            );
        }
        4 => {
            let a0 = _mm256_loadu_ps(p);
            let x0 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            let y0 = _mm256_loadu_ps(p.add(8 * HIGHP_N));
            _mm256_storeu_ps(p, _mm256_fmadd_ps(_mm256_sub_ps(y0, x0), a0, x0));
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let x1 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            let y1 = _mm256_loadu_ps(p.add(9 * HIGHP_N));
            _mm256_storeu_ps(p.add(HIGHP_N), _mm256_fmadd_ps(_mm256_sub_ps(y1, x1), a1, x1));
            let a2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let x2 = _mm256_loadu_ps(p.add(6 * HIGHP_N));
            let y2 = _mm256_loadu_ps(p.add(10 * HIGHP_N));
            _mm256_storeu_ps(
                p.add(2 * HIGHP_N),
                _mm256_fmadd_ps(_mm256_sub_ps(y2, x2), a2, x2),
            );
            let a3 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let x3 = _mm256_loadu_ps(p.add(7 * HIGHP_N));
            let y3 = _mm256_loadu_ps(p.add(11 * HIGHP_N));
            _mm256_storeu_ps(
                p.add(3 * HIGHP_N),
                _mm256_fmadd_ps(_mm256_sub_ps(y3, x3), a3, x3),
            );
        }
        _ => {
            let n = count as usize;
            let delta = n * HIGHP_N;
            for k in 0..n {
                let a = _mm256_loadu_ps(p.add(k * HIGHP_N));
                let x = _mm256_loadu_ps(p.add(k * HIGHP_N + delta));
                let y = _mm256_loadu_ps(p.add(k * HIGHP_N + 2 * delta));
                _mm256_storeu_ps(p.add(k * HIGHP_N), _mm256_fmadd_ps(_mm256_sub_ps(y, x), a, x));
            }
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn slot_dot_f32_avx2(p: *mut f32, count: u8) {
    use std::arch::x86_64::{_mm256_fmadd_ps, _mm256_loadu_ps, _mm256_mul_ps, _mm256_storeu_ps};
    match count {
        2 => {
            let a0 = _mm256_loadu_ps(p);
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let b0 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let b1 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let acc = _mm256_fmadd_ps(a0, b0, _mm256_mul_ps(a1, b1));
            _mm256_storeu_ps(p, acc);
        }
        3 => {
            let a0 = _mm256_loadu_ps(p);
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let a2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let b0 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let b1 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            let b2 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            let acc = _mm256_fmadd_ps(a0, b0, _mm256_fmadd_ps(a1, b1, _mm256_mul_ps(a2, b2)));
            _mm256_storeu_ps(p, acc);
        }
        _ => {
            let a0 = _mm256_loadu_ps(p);
            let a1 = _mm256_loadu_ps(p.add(HIGHP_N));
            let a2 = _mm256_loadu_ps(p.add(2 * HIGHP_N));
            let a3 = _mm256_loadu_ps(p.add(3 * HIGHP_N));
            let b0 = _mm256_loadu_ps(p.add(4 * HIGHP_N));
            let b1 = _mm256_loadu_ps(p.add(5 * HIGHP_N));
            let b2 = _mm256_loadu_ps(p.add(6 * HIGHP_N));
            let b3 = _mm256_loadu_ps(p.add(7 * HIGHP_N));
            let acc = _mm256_fmadd_ps(
                a0,
                b0,
                _mm256_fmadd_ps(a1, b1, _mm256_fmadd_ps(a2, b2, _mm256_mul_ps(a3, b3))),
            );
            _mm256_storeu_ps(p, acc);
        }
    }
}

// ============================================================================
// Row-pointer-hoisted AVX2+FMA 8888 copy & unpremul fast paths (Bug PDF-3!)
// ============================================================================

#[inline(always)]
fn swap_rb_u32_ffi(p: u32) -> u32 {
    (p & 0xFF00_FF00) | ((p & 0x00FF_0000) >> 16) | ((p & 0x0000_00FF) << 16)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn fast_copy_8888_rows_avx2<const SWAP_RB: bool>(
    src_ctx: RasterOptsHighpCMemoryCtx,
    dst_ctx: RasterOptsHighpCMemoryCtx,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
) {
    use std::arch::x86_64::*;
    let width = xlimit - x0;
    let s_stride = src_ctx.stride as isize;
    let d_stride = dst_ctx.stride as isize;
    let mut s_row = (src_ctx.pixels as *const u32)
        .wrapping_offset((y0 as isize).wrapping_mul(s_stride).wrapping_add(x0 as isize));
    let mut d_row = (dst_ctx.pixels as *mut u32)
        .wrapping_offset((y0 as isize).wrapping_mul(d_stride).wrapping_add(x0 as isize));

    let swap_shuf = _mm256_setr_epi8(
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15, 2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8,
        11, 14, 13, 12, 15,
    );
    let tail = width & (HIGHP_N - 1);
    let main_n = width - tail;
    let tail_mask = if tail > 0 {
        _mm256_loadu_si256(LANE_SLIDING_MASK.as_ptr().add(HIGHP_N - tail) as *const __m256i)
    } else {
        _mm256_setzero_si256()
    };

    for _ in y0..ylimit {
        let mut i = 0usize;
        while i < main_n {
            let mut px = _mm256_loadu_si256(s_row.add(i) as *const __m256i);
            if SWAP_RB {
                px = _mm256_shuffle_epi8(px, swap_shuf);
            }
            _mm256_storeu_si256(d_row.add(i) as *mut __m256i, px);
            i += HIGHP_N;
        }
        if tail > 0 {
            let mut px = _mm256_maskload_epi32(s_row.add(main_n) as *const i32, tail_mask);
            if SWAP_RB {
                px = _mm256_shuffle_epi8(px, swap_shuf);
            }
            _mm256_maskstore_epi32(d_row.add(main_n) as *mut i32, tail_mask, px);
        }
        s_row = s_row.wrapping_offset(s_stride);
        d_row = d_row.wrapping_offset(d_stride);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn fast_unpremul_8888_vec_avx2<const SWAP_RB: bool>(
    px: std::arch::x86_64::__m256i,
) -> std::arch::x86_64::__m256i {
    use std::arch::x86_64::*;
    let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
    let mask_ff = _mm256_set1_epi32(0xFF);
    let inv_255 = _mm256_set1_ps(1.0 / 255.0);
    let c255 = _mm256_set1_ps(255.0);
    let one = _mm256_set1_ps(1.0);
    let zero = _mm256_setzero_ps();
    let inf = _mm256_set1_ps(f32::INFINITY);

    let r = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_and_si256(px, mask_ff)), inv_255);
    let g = _mm256_mul_ps(
        _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<8>(px), mask_ff)),
        inv_255,
    );
    let b = _mm256_mul_ps(
        _mm256_cvtepi32_ps(_mm256_and_si256(_mm256_srli_epi32::<16>(px), mask_ff)),
        inv_255,
    );
    let a = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_srli_epi32::<24>(px)), inv_255);

    let inv_a = _mm256_div_ps(one, a);
    let lt_inf = _mm256_cmp_ps::<_CMP_LT_OQ>(inv_a, inf);
    let scale = _mm256_and_ps(inv_a, lt_inf);

    let ur = _mm256_mul_ps(r, scale);
    let ug = _mm256_mul_ps(g, scale);
    let ub = _mm256_mul_ps(b, scale);

    let (or, ob) = if SWAP_RB { (ub, ur) } else { (ur, ub) };

    let ir = _mm256_cvtps_epi32(_mm256_min_ps(
        _mm256_max_ps(zero, _mm256_fmadd_ps(or, c255, zero)),
        c255,
    ));
    let ig = _mm256_cvtps_epi32(_mm256_min_ps(
        _mm256_max_ps(zero, _mm256_fmadd_ps(ug, c255, zero)),
        c255,
    ));
    let ib = _mm256_cvtps_epi32(_mm256_min_ps(
        _mm256_max_ps(zero, _mm256_fmadd_ps(ob, c255, zero)),
        c255,
    ));

    _mm256_or_si256(
        _mm256_or_si256(ir, _mm256_slli_epi32::<8>(ig)),
        _mm256_or_si256(_mm256_slli_epi32::<16>(ib), _mm256_and_si256(px, alpha_mask)),
    )
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn fast_unpremul_8888_rows_avx2<const SWAP_RB: bool>(
    src_ctx: RasterOptsHighpCMemoryCtx,
    dst_ctx: RasterOptsHighpCMemoryCtx,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
) {
    use std::arch::x86_64::*;
    let width = xlimit - x0;
    let s_stride = src_ctx.stride as isize;
    let d_stride = dst_ctx.stride as isize;
    let mut s_row = (src_ctx.pixels as *const u32)
        .wrapping_offset((y0 as isize).wrapping_mul(s_stride).wrapping_add(x0 as isize));
    let mut d_row = (dst_ctx.pixels as *mut u32)
        .wrapping_offset((y0 as isize).wrapping_mul(d_stride).wrapping_add(x0 as isize));

    let alpha_mask = _mm256_set1_epi32(0xFF00_0000u32 as i32);
    let swap_shuf = _mm256_setr_epi8(
        2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15, 2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8,
        11, 14, 13, 12, 15,
    );
    let tail = width & (HIGHP_N - 1);
    let main_n = width - tail;
    let tail_mask = if tail > 0 {
        _mm256_loadu_si256(LANE_SLIDING_MASK.as_ptr().add(HIGHP_N - tail) as *const __m256i)
    } else {
        _mm256_setzero_si256()
    };

    for _ in y0..ylimit {
        let mut i = 0usize;
        while i < main_n {
            let px = _mm256_loadu_si256(s_row.add(i) as *const __m256i);
            let out = if _mm256_testc_si256(px, alpha_mask) != 0 {
                if SWAP_RB {
                    _mm256_shuffle_epi8(px, swap_shuf)
                } else {
                    px
                }
            } else if _mm256_testz_si256(px, alpha_mask) != 0 {
                _mm256_setzero_si256()
            } else {
                fast_unpremul_8888_vec_avx2::<SWAP_RB>(px)
            };
            _mm256_storeu_si256(d_row.add(i) as *mut __m256i, out);
            i += HIGHP_N;
        }
        if tail > 0 {
            let px = _mm256_maskload_epi32(s_row.add(main_n) as *const i32, tail_mask);
            let out = if _mm256_testz_si256(px, alpha_mask) != 0 {
                _mm256_setzero_si256()
            } else {
                fast_unpremul_8888_vec_avx2::<SWAP_RB>(px)
            };
            _mm256_maskstore_epi32(d_row.add(main_n) as *mut i32, tail_mask, out);
        }
        s_row = s_row.wrapping_offset(s_stride);
        d_row = d_row.wrapping_offset(d_stride);
    }
}

#[inline(always)]
unsafe fn fast_copy_8888_rows_scalar(
    src_ctx: RasterOptsHighpCMemoryCtx,
    dst_ctx: RasterOptsHighpCMemoryCtx,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    swap_rb: bool,
) {
    let width = xlimit - x0;
    let s_stride = src_ctx.stride as isize;
    let d_stride = dst_ctx.stride as isize;
    let mut s_row = (src_ctx.pixels as *const u32)
        .wrapping_offset((y0 as isize).wrapping_mul(s_stride).wrapping_add(x0 as isize));
    let mut d_row = (dst_ctx.pixels as *mut u32)
        .wrapping_offset((y0 as isize).wrapping_mul(d_stride).wrapping_add(x0 as isize));
    for _ in y0..ylimit {
        for i in 0..width {
            let p = ptr::read_unaligned(s_row.add(i));
            let out = if swap_rb { swap_rb_u32_ffi(p) } else { p };
            ptr::write_unaligned(d_row.add(i), out);
        }
        s_row = s_row.wrapping_offset(s_stride);
        d_row = d_row.wrapping_offset(d_stride);
    }
}

#[inline(always)]
unsafe fn fast_unpremul_8888_rows_scalar(
    src_ctx: RasterOptsHighpCMemoryCtx,
    dst_ctx: RasterOptsHighpCMemoryCtx,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    swap_rb: bool,
) {
    use skia_rs_raster_opts_highp::math::to_unorm_simple;
    let width = xlimit - x0;
    let s_stride = src_ctx.stride as isize;
    let d_stride = dst_ctx.stride as isize;
    let mut s_row = (src_ctx.pixels as *const u32)
        .wrapping_offset((y0 as isize).wrapping_mul(s_stride).wrapping_add(x0 as isize));
    let mut d_row = (dst_ctx.pixels as *mut u32)
        .wrapping_offset((y0 as isize).wrapping_mul(d_stride).wrapping_add(x0 as isize));
    for _ in y0..ylimit {
        for i in 0..width {
            let p = ptr::read_unaligned(s_row.add(i));
            let a_u8 = p >> 24;
            let out = if a_u8 == 0xFF {
                if swap_rb { swap_rb_u32_ffi(p) } else { p }
            } else if a_u8 == 0 {
                0
            } else {
                let r = ((p & 0xFF) as f32) * (1.0 / 255.0);
                let g = (((p >> 8) & 0xFF) as f32) * (1.0 / 255.0);
                let b = (((p >> 16) & 0xFF) as f32) * (1.0 / 255.0);
                let a = (a_u8 as f32) * (1.0 / 255.0);
                let scale = 1.0 / a;
                let ur = r * scale;
                let ug = g * scale;
                let ub = b * scale;
                let (or, ob) = if swap_rb { (ub, ur) } else { (ur, ub) };
                to_unorm_simple(or, 255)
                    | (to_unorm_simple(ug, 255) << 8)
                    | (to_unorm_simple(ob, 255) << 16)
                    | (p & 0xFF00_0000)
            };
            ptr::write_unaligned(d_row.add(i), out);
        }
        s_row = s_row.wrapping_offset(s_stride);
        d_row = d_row.wrapping_offset(d_stride);
    }
}

// ============================================================================
// Raw-pointer `HighpMemory` builder, TLS scratch pool & flat-slice executor
// ============================================================================

const HIGHP_STAGES_MAX_CAP: usize = 2048; // ~48 KB cap per thread
const HIGHP_SLOT_PTRS_MAX_CAP: usize = 2048; // 16 KB cap per thread
const HIGHP_SIDE_TABLE_MAX_CAP: usize = 32;

struct FfiHighpBuilder {
    mems: ScratchVec<RasterOptsHighpCMemoryCtx>,
    gathers: ScratchVec<RasterOptsHighpCGatherCtx>,
    grads: ScratchVec<RasterOptsHighpCGradientCtx>,
    grads2: ScratchVec<([f32; 4], [f32; 4])>,
    tables: ScratchVec<RasterOptsHighpCTablesCtx>,
    perlins: ScratchVec<RasterOptsHighpCPerlinNoiseCtx>,
    samplers: ScratchVec<*mut RasterOptsHighpCSamplerCtx>,
    mipmaps: ScratchVec<*mut RasterOptsHighpCMipmapCtx>,
    decals: ScratchVec<(f32, f32, f32, f32)>,
    matrices: ScratchVec<[f32; 20]>,
    tfs: ScratchVec<TransferFn>,
    callbacks: ScratchVec<*mut RasterOptsHighpCCallbackCtx>,
    slot_ptrs: ScratchVec<*mut u8>,
    shuffles: ScratchVec<ShuffleDesc>,
    swizzle_copies: ScratchVec<SwizzleCopyDesc>,
    indirects: ScratchVec<IndirectDesc>,
    trace_vars: ScratchVec<TraceVarDesc>,
    tail_ptrs: ScratchVec<*mut u8>,
    trace_hooks: ScratchVec<*mut c_void>,
    mem_ptrs: ScratchVec<*const RasterOptsHighpCMemoryCtx>,
    float_patches: ScratchVec<(usize, *const f32)>,
    mat_patches: ScratchVec<(usize, usize, *const f32)>,
    ucolor_patches: ScratchVec<(usize, bool, *const RasterOptsHighpCUniformColorCtx)>,
    track_patches: bool,
}

impl FfiHighpBuilder {
    #[inline(always)]
    const fn new() -> Self {
        Self {
            mems: ScratchVec::new(),
            gathers: ScratchVec::new(),
            grads: ScratchVec::new(),
            grads2: ScratchVec::new(),
            tables: ScratchVec::new(),
            perlins: ScratchVec::new(),
            samplers: ScratchVec::new(),
            mipmaps: ScratchVec::new(),
            decals: ScratchVec::new(),
            matrices: ScratchVec::new(),
            tfs: ScratchVec::new(),
            callbacks: ScratchVec::new(),
            slot_ptrs: ScratchVec::new(),
            shuffles: ScratchVec::new(),
            swizzle_copies: ScratchVec::new(),
            indirects: ScratchVec::new(),
            trace_vars: ScratchVec::new(),
            tail_ptrs: ScratchVec::new(),
            trace_hooks: ScratchVec::new(),
            mem_ptrs: ScratchVec::new(),
            float_patches: ScratchVec::new(),
            mat_patches: ScratchVec::new(),
            ucolor_patches: ScratchVec::new(),
            track_patches: false,
        }
    }

    #[inline(always)]
    fn clear(&mut self) {
        self.mems.clear();
        self.gathers.clear();
        self.grads.clear();
        self.grads2.clear();
        self.tables.clear();
        self.perlins.clear();
        self.samplers.clear();
        self.mipmaps.clear();
        self.decals.clear();
        self.matrices.clear();
        self.tfs.clear();
        self.callbacks.clear();
        self.slot_ptrs.clear();
        self.shuffles.clear();
        self.swizzle_copies.clear();
        self.indirects.clear();
        self.trace_vars.clear();
        self.tail_ptrs.clear();
        self.trace_hooks.clear();
        self.mem_ptrs.clear();
        self.float_patches.clear();
        self.mat_patches.clear();
        self.ucolor_patches.clear();
    }

    #[inline(always)]
    fn exceeds_cap(&self) -> bool {
        self.slot_ptrs.capacity() > HIGHP_SLOT_PTRS_MAX_CAP
            || self.mems.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.gathers.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.grads.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.grads2.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.tables.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.perlins.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.samplers.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.mipmaps.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.decals.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.matrices.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.tfs.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.callbacks.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.shuffles.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.swizzle_copies.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.indirects.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.trace_vars.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.tail_ptrs.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
            || self.trace_hooks.capacity() > HIGHP_SIDE_TABLE_MAX_CAP
    }

    #[cold]
    #[inline(never)]
    fn shrink_oversized(&mut self) {
        self.slot_ptrs.cap_to(HIGHP_SLOT_PTRS_MAX_CAP);
        self.mems.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.gathers.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.grads.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.grads2.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.tables.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.perlins.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.samplers.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.mipmaps.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.decals.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.matrices.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.tfs.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.callbacks.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.shuffles.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.swizzle_copies.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.indirects.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.trace_vars.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.tail_ptrs.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
        self.trace_hooks.cap_to(HIGHP_SIDE_TABLE_MAX_CAP);
    }

    #[inline(always)]
    fn build<const USE_AVX2: bool>(
        &self,
        tail_ptr: *mut u8,
        trace_fns: RasterOptsHighpTraceFns,
    ) -> FfiHighpMemory<'_, USE_AVX2> {
        FfiHighpMemory {
            mems: self.mems.as_slice(),
            gathers: self.gathers.as_slice(),
            grads: self.grads.as_slice(),
            grads2: self.grads2.as_slice(),
            tables: self.tables.as_slice(),
            perlins: self.perlins.as_slice(),
            samplers: self.samplers.as_slice(),
            mipmaps: self.mipmaps.as_slice(),
            decals: self.decals.as_slice(),
            matrices: self.matrices.as_slice(),
            tfs: self.tfs.as_slice(),
            callbacks: self.callbacks.as_slice(),
            slot_ptrs: self.slot_ptrs.as_slice(),
            active_base_ptr: ptr::null_mut(),
            shuffles: self.shuffles.as_slice(),
            swizzle_copies: self.swizzle_copies.as_slice(),
            indirects: self.indirects.as_slice(),
            trace_vars: self.trace_vars.as_slice(),
            tail_ptrs: self.tail_ptrs.as_slice(),
            trace_hooks: self.trace_hooks.as_slice(),
            tail_ptr,
            trace_fns,
        }
    }
}

struct HighpScratch {
    stages: ScratchVec<HighpStage>,
    mem: FfiHighpBuilder,
}

impl HighpScratch {
    #[cold]
    #[inline(never)]
    fn new_boxed() -> Box<Self> {
        Box::new(Self {
            stages: ScratchVec::new(),
            mem: FfiHighpBuilder::new(),
        })
    }

    #[inline(always)]
    fn clear_and_cap(&mut self) {
        self.stages.clear();
        self.mem.clear();
        if self.stages.capacity() > HIGHP_STAGES_MAX_CAP || self.mem.exceeds_cap() {
            self.shrink_oversized();
        }
    }

    #[cold]
    #[inline(never)]
    fn shrink_oversized(&mut self) {
        self.stages.cap_to(HIGHP_STAGES_MAX_CAP);
        self.mem.shrink_oversized();
    }
}

thread_local! {
    static HIGHP_SCRATCH: Cell<Option<Box<HighpScratch>>> = const { Cell::new(None) };
}

struct HighpScratchGuard(Option<Box<HighpScratch>>);

impl HighpScratchGuard {
    #[inline(always)]
    fn take() -> Self {
        let scratch = HIGHP_SCRATCH
            .try_with(|cell| cell.take())
            .ok()
            .flatten()
            .unwrap_or_else(HighpScratch::new_boxed);
        Self(Some(scratch))
    }

    #[inline(always)]
    fn get_mut(&mut self) -> &mut HighpScratch {
        // SAFETY: `self.0` is always `Some` until `Drop`.
        unsafe { self.0.as_mut().unwrap_unchecked() }
    }
}

impl Drop for HighpScratchGuard {
    #[inline(always)]
    fn drop(&mut self) {
        if let Some(mut scratch) = self.0.take() {
            scratch.clear_and_cap();
            let _ = HIGHP_SCRATCH.try_with(|cell| {
                let prev = cell.replace(Some(scratch));
                if let Some(existing) = prev {
                    // Rare re-entrancy case (e.g. Callback stage re-entering highp_run):
                    // keep whichever scratch retains the larger stage capacity.
                    if let Some(cur) = cell.take() {
                        cell.set(Some(if existing.stages.capacity() > cur.stages.capacity() {
                            existing
                        } else {
                            cur
                        }));
                    }
                }
            });
        }
    }
}

struct FfiHighpMemory<'a, const USE_AVX2: bool> {
    mems: &'a [RasterOptsHighpCMemoryCtx],
    gathers: &'a [RasterOptsHighpCGatherCtx],
    grads: &'a [RasterOptsHighpCGradientCtx],
    grads2: &'a [([f32; 4], [f32; 4])],
    tables: &'a [RasterOptsHighpCTablesCtx],
    perlins: &'a [RasterOptsHighpCPerlinNoiseCtx],
    samplers: &'a [*mut RasterOptsHighpCSamplerCtx],
    mipmaps: &'a [*mut RasterOptsHighpCMipmapCtx],
    decals: &'a [(f32, f32, f32, f32)],
    matrices: &'a [[f32; 20]],
    tfs: &'a [TransferFn],
    callbacks: &'a [*mut RasterOptsHighpCCallbackCtx],
    slot_ptrs: &'a [*mut u8],
    active_base_ptr: *mut u8,
    shuffles: &'a [ShuffleDesc],
    swizzle_copies: &'a [SwizzleCopyDesc],
    indirects: &'a [IndirectDesc],
    trace_vars: &'a [TraceVarDesc],
    tail_ptrs: &'a [*mut u8],
    trace_hooks: &'a [*mut c_void],
    tail_ptr: *mut u8,
    trace_fns: RasterOptsHighpTraceFns,
}

impl<'a, const USE_AVX2: bool> FfiHighpMemory<'a, USE_AVX2> {
    #[inline(always)]
    fn mem_ptr_at(&self, mem_id: usize, dx: usize, dy: usize, bpp: usize) -> *mut u8 {
        let ctx = unsafe { *self.mems.get_unchecked(mem_id) };
        let elem_offset = (dy as isize)
            .wrapping_mul(ctx.stride as isize)
            .wrapping_add(dx as isize);
        let byte_offset = elem_offset.wrapping_mul(bpp as isize);
        (ctx.pixels as *mut u8).wrapping_offset(byte_offset)
    }

    #[inline(always)]
    fn sampler_field_ptr(
        s: *mut RasterOptsHighpCSamplerCtx,
        field: SamplerField,
    ) -> *mut f32 {
        unsafe {
            match field {
                SamplerField::X => (*s).x.as_mut_ptr(),
                SamplerField::Y => (*s).y.as_mut_ptr(),
                SamplerField::Fx => (*s).fx.as_mut_ptr(),
                SamplerField::Fy => (*s).fy.as_mut_ptr(),
                SamplerField::ScaleX => (*s).scalex.as_mut_ptr(),
                SamplerField::ScaleY => (*s).scaley.as_mut_ptr(),
                SamplerField::Wx0 => (*s).wx.as_mut_ptr(),
                SamplerField::Wx1 => (*s).wx.as_mut_ptr().add(16),
                SamplerField::Wx2 => (*s).wx.as_mut_ptr().add(32),
                SamplerField::Wx3 => (*s).wx.as_mut_ptr().add(48),
                SamplerField::Wy0 => (*s).wy.as_mut_ptr(),
                SamplerField::Wy1 => (*s).wy.as_mut_ptr().add(16),
                SamplerField::Wy2 => (*s).wy.as_mut_ptr().add(32),
                SamplerField::Wy3 => (*s).wy.as_mut_ptr().add(48),
            }
        }
    }

    #[inline(always)]
    fn mipmap_field_ptr(m: *mut RasterOptsHighpCMipmapCtx, field: MipmapField) -> *mut f32 {
        unsafe {
            match field {
                MipmapField::X => (*m).x.as_mut_ptr(),
                MipmapField::Y => (*m).y.as_mut_ptr(),
                MipmapField::R => (*m).r.as_mut_ptr(),
                MipmapField::G => (*m).g.as_mut_ptr(),
                MipmapField::B => (*m).b.as_mut_ptr(),
                MipmapField::A => (*m).a.as_mut_ptr(),
            }
        }
    }
}

impl<'a, const USE_AVX2: bool> HighpMemory for FfiHighpMemory<'a, USE_AVX2> {
    // ---- Hardware x86_64 ml3-exact rcp_fast / rcp_precise / rsqrt (scalar & 8-lane AVX2) ----

    #[inline(always)]
    fn rcp_fast(&self, v: f32) -> f32 {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
            _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(v)))
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            skia_rs_raster_opts_highp::memory::rcp_fast_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            1.0 / v
        }
    }

    #[inline(always)]
    fn rcp_precise(&self, v: f32) -> f32 {
        #[cfg(target_arch = "x86_64")]
        {
            let e = self.rcp_fast(v);
            (-v).mul_add(e, 2.0) * e
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            skia_rs_raster_opts_highp::memory::rcp_precise_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            1.0 / v
        }
    }

    #[inline(always)]
    fn rsqrt(&self, v: f32) -> f32 {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::{_mm_cvtss_f32, _mm_rsqrt_ss, _mm_set_ss};
            _mm_cvtss_f32(_mm_rsqrt_ss(_mm_set_ss(v)))
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            skia_rs_raster_opts_highp::memory::rsqrt_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            1.0 / v.sqrt()
        }
    }

    #[inline(always)]
    fn rcp_fast_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "x86_64")]
        {
            if USE_AVX2 {
                return unsafe { rcp_fast_8_avx2(v) };
            }
            unsafe {
                use std::arch::x86_64::{_mm_loadu_ps, _mm_rcp_ps, _mm_storeu_ps};
                let lo = _mm_rcp_ps(_mm_loadu_ps(v.as_ptr()));
                let hi = _mm_rcp_ps(_mm_loadu_ps(v.as_ptr().add(4)));
                let mut out = MaybeUninit::<[f32; HIGHP_N]>::uninit();
                _mm_storeu_ps(out.as_mut_ptr() as *mut f32, lo);
                _mm_storeu_ps((out.as_mut_ptr() as *mut f32).add(4), hi);
                out.assume_init()
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            let _ = USE_AVX2;
            unsafe { skia_rs_raster_opts_highp::memory::rcp_fast_8_neon(v) }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = USE_AVX2;
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = 1.0 / v[i];
            }
            out
        }
    }

    #[inline(always)]
    fn rcp_precise_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "x86_64")]
        {
            if USE_AVX2 {
                return unsafe { rcp_precise_8_avx2(v) };
            }
            let e = self.rcp_fast_8(v);
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = (-v[i]).mul_add(e[i], 2.0) * e[i];
            }
            out
        }
        #[cfg(target_arch = "aarch64")]
        {
            let _ = USE_AVX2;
            unsafe { skia_rs_raster_opts_highp::memory::rcp_precise_8_neon(v) }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = USE_AVX2;
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = 1.0 / v[i];
            }
            out
        }
    }

    #[inline(always)]
    fn rsqrt_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "x86_64")]
        {
            if USE_AVX2 {
                return unsafe { rsqrt_8_avx2(v) };
            }
            unsafe {
                use std::arch::x86_64::{_mm_loadu_ps, _mm_rsqrt_ps, _mm_storeu_ps};
                let lo = _mm_rsqrt_ps(_mm_loadu_ps(v.as_ptr()));
                let hi = _mm_rsqrt_ps(_mm_loadu_ps(v.as_ptr().add(4)));
                let mut out = MaybeUninit::<[f32; HIGHP_N]>::uninit();
                _mm_storeu_ps(out.as_mut_ptr() as *mut f32, lo);
                _mm_storeu_ps((out.as_mut_ptr() as *mut f32).add(4), hi);
                out.assume_init()
            }
        }
        #[cfg(target_arch = "aarch64")]
        {
            let _ = USE_AVX2;
            unsafe { skia_rs_raster_opts_highp::memory::rsqrt_8_neon(v) }
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = USE_AVX2;
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = 1.0 / v[i].sqrt();
            }
            out
        }
    }

    // ---- Contiguous pixel buffer loads & stores (ZERO memcpy / ZERO vzeroupper!) ----

    #[inline(always)]
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u8; HIGHP_N]) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 1);
        unsafe {
            if count == HIGHP_N {
                ptr::copy_nonoverlapping(src, out.as_mut_ptr(), HIGHP_N);
            } else {
                *out = [0; HIGHP_N];
                let dst = out.as_mut_ptr();
                let mut off = 0usize;
                if (count & 4) != 0 {
                    ptr::copy_nonoverlapping(src, dst, 4);
                    off = 4;
                }
                if (count & 2) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 2);
                    off += 2;
                }
                if (count & 1) != 0 {
                    *dst.add(off) = *src.add(off);
                }
            }
        }
    }

    #[inline(always)]
    fn store_u8(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u8; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 1);
        let src = vals.as_ptr();
        unsafe {
            if count == HIGHP_N {
                ptr::copy_nonoverlapping(src, dst, HIGHP_N);
            } else {
                let mut off = 0usize;
                if (count & 4) != 0 {
                    ptr::copy_nonoverlapping(src, dst, 4);
                    off = 4;
                }
                if (count & 2) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 2);
                    off += 2;
                }
                if (count & 1) != 0 {
                    *dst.add(off) = *src.add(off);
                }
            }
        }
    }

    #[inline(always)]
    fn load_u16(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u16; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 2);
        unsafe {
            if count == HIGHP_N {
                ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, HIGHP_N * 2);
            } else {
                *out = [0; HIGHP_N];
                let dst = out.as_mut_ptr() as *mut u8;
                let mut off = 0usize;
                if (count & 4) != 0 {
                    ptr::copy_nonoverlapping(src, dst, 8);
                    off = 8;
                }
                if (count & 2) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 4);
                    off += 4;
                }
                if (count & 1) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 2);
                }
            }
        }
    }

    #[inline(always)]
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 2);
        let src = vals.as_ptr() as *const u8;
        unsafe {
            if count == HIGHP_N {
                ptr::copy_nonoverlapping(src, dst, HIGHP_N * 2);
            } else {
                let mut off = 0usize;
                if (count & 4) != 0 {
                    ptr::copy_nonoverlapping(src, dst, 8);
                    off = 8;
                }
                if (count & 2) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 4);
                    off += 4;
                }
                if (count & 1) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 2);
                }
            }
        }
    }

    #[inline(always)]
    fn load_u32(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 4);
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { load_u32_avx2(src, count, out) };
            return;
        }
        unsafe { load_u32_inline(src, count, out) };
    }

    #[inline(always)]
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 4);
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { store_u32_avx2(dst, count, vals) };
            return;
        }
        unsafe { store_u32_inline(dst, count, vals) };
    }

    #[inline(always)]
    fn load_u64(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u64; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 8);
        unsafe {
            if count == HIGHP_N {
                ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, HIGHP_N * 8);
            } else {
                *out = [0; HIGHP_N];
                let dst = out.as_mut_ptr() as *mut u8;
                let mut off = 0usize;
                if (count & 4) != 0 {
                    ptr::copy_nonoverlapping(src, dst, 32);
                    off = 32;
                }
                if (count & 2) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 16);
                    off += 16;
                }
                if (count & 1) != 0 {
                    ptr::copy_nonoverlapping(src.add(off), dst.add(off), 8);
                }
            }
        }
    }

    #[inline(always)]
    fn load_u16x2(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &mut [u16; HIGHP_N],
        g: &mut [u16; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 4) as *const u16;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    r[i] = ptr::read_unaligned(src.add(2 * i));
                    g[i] = ptr::read_unaligned(src.add(2 * i + 1));
                }
            } else {
                *r = [0; HIGHP_N];
                *g = [0; HIGHP_N];
                for i in 0..count {
                    r[i] = ptr::read_unaligned(src.add(2 * i));
                    g[i] = ptr::read_unaligned(src.add(2 * i + 1));
                }
            }
        }
    }

    #[inline(always)]
    fn store_u16x2(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &[u16; HIGHP_N],
        g: &[u16; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 4) as *mut u16;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    ptr::write_unaligned(dst.add(2 * i), r[i]);
                    ptr::write_unaligned(dst.add(2 * i + 1), g[i]);
                }
            } else {
                for i in 0..count {
                    ptr::write_unaligned(dst.add(2 * i), r[i]);
                    ptr::write_unaligned(dst.add(2 * i + 1), g[i]);
                }
            }
        }
    }

    #[inline(always)]
    fn load_u16x4(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &mut [u16; HIGHP_N],
        g: &mut [u16; HIGHP_N],
        b: &mut [u16; HIGHP_N],
        a: &mut [u16; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 8) as *const u16;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    r[i] = ptr::read_unaligned(src.add(4 * i));
                    g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                    b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                    a[i] = ptr::read_unaligned(src.add(4 * i + 3));
                }
            } else {
                *r = [0; HIGHP_N];
                *g = [0; HIGHP_N];
                *b = [0; HIGHP_N];
                *a = [0; HIGHP_N];
                for i in 0..count {
                    r[i] = ptr::read_unaligned(src.add(4 * i));
                    g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                    b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                    a[i] = ptr::read_unaligned(src.add(4 * i + 3));
                }
            }
        }
    }

    #[inline(always)]
    fn store_u16x4(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &[u16; HIGHP_N],
        g: &[u16; HIGHP_N],
        b: &[u16; HIGHP_N],
        a: &[u16; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 8) as *mut u16;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    ptr::write_unaligned(dst.add(4 * i), r[i]);
                    ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                    ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                    ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
                }
            } else {
                for i in 0..count {
                    ptr::write_unaligned(dst.add(4 * i), r[i]);
                    ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                    ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                    ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
                }
            }
        }
    }

    #[inline(always)]
    fn load_f32x4(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    ) {
        let src = self.mem_ptr_at(mem_id, dx, dy, 16) as *const f32;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    r[i] = ptr::read_unaligned(src.add(4 * i));
                    g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                    b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                    a[i] = ptr::read_unaligned(src.add(4 * i + 3));
                }
            } else {
                *r = [0.0; HIGHP_N];
                *g = [0.0; HIGHP_N];
                *b = [0.0; HIGHP_N];
                *a = [0.0; HIGHP_N];
                for i in 0..count {
                    r[i] = ptr::read_unaligned(src.add(4 * i));
                    g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                    b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                    a[i] = ptr::read_unaligned(src.add(4 * i + 3));
                }
            }
        }
    }

    #[inline(always)]
    fn store_f32x4(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &[f32; HIGHP_N],
        g: &[f32; HIGHP_N],
        b: &[f32; HIGHP_N],
        a: &[f32; HIGHP_N],
    ) {
        let dst = self.mem_ptr_at(mem_id, dx, dy, 16) as *mut f32;
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    ptr::write_unaligned(dst.add(4 * i), r[i]);
                    ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                    ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                    ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
                }
            } else {
                for i in 0..count {
                    ptr::write_unaligned(dst.add(4 * i), r[i]);
                    ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                    ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                    ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
                }
            }
        }
    }

    // ---- Gather textures ----

    #[inline(always)]
    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        let g = unsafe { *self.gathers.get_unchecked(gather_id) };
        GatherDesc {
            stride: g.stride,
            width: g.width,
            height: g.height,
            weights: g.weights,
            round_down_at_integer: g.round_down_at_integer,
        }
    }

    #[inline(always)]
    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u8; HIGHP_N],
    ) {
        let base = unsafe { (*self.gathers.get_unchecked(gather_id)).pixels as *const u8 };
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    out[i] = *base.wrapping_add(ix[i] as usize);
                }
            } else {
                *out = [0; HIGHP_N];
                for i in 0..count {
                    out[i] = *base.wrapping_add(ix[i] as usize);
                }
            }
        }
    }

    #[inline(always)]
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u16; HIGHP_N],
    ) {
        let base = unsafe { (*self.gathers.get_unchecked(gather_id)).pixels as *const u16 };
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            } else {
                *out = [0; HIGHP_N];
                for i in 0..count {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            }
        }
    }

    #[inline(always)]
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        let base = unsafe { (*self.gathers.get_unchecked(gather_id)).pixels as *const u32 };
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            } else {
                *out = [0; HIGHP_N];
                for i in 0..count {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            }
        }
    }

    #[inline(always)]
    fn gather_u64(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u64; HIGHP_N],
    ) {
        let base = unsafe { (*self.gathers.get_unchecked(gather_id)).pixels as *const u64 };
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            } else {
                *out = [0; HIGHP_N];
                for i in 0..count {
                    out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
                }
            }
        }
    }

    #[inline(always)]
    fn gather_f32x4(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    ) {
        let base = unsafe { (*self.gathers.get_unchecked(gather_id)).pixels as *const f32 };
        unsafe {
            if count == HIGHP_N {
                for i in 0..HIGHP_N {
                    let off = (ix[i] as usize).wrapping_mul(4);
                    r[i] = ptr::read_unaligned(base.wrapping_add(off));
                    g[i] = ptr::read_unaligned(base.wrapping_add(off + 1));
                    b[i] = ptr::read_unaligned(base.wrapping_add(off + 2));
                    a[i] = ptr::read_unaligned(base.wrapping_add(off + 3));
                }
            } else {
                *r = [0.0; HIGHP_N];
                *g = [0.0; HIGHP_N];
                *b = [0.0; HIGHP_N];
                *a = [0.0; HIGHP_N];
                for i in 0..count {
                    let off = (ix[i] as usize).wrapping_mul(4);
                    r[i] = ptr::read_unaligned(base.wrapping_add(off));
                    g[i] = ptr::read_unaligned(base.wrapping_add(off + 1));
                    b[i] = ptr::read_unaligned(base.wrapping_add(off + 2));
                    a[i] = ptr::read_unaligned(base.wrapping_add(off + 3));
                }
            }
        }
    }

    // ---- Gradients ----

    #[inline(always)]
    fn gradient_stop_count(&self, grad_id: usize) -> usize {
        unsafe { (*self.grads.get_unchecked(grad_id)).stop_count }
    }

    #[inline(always)]
    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32 {
        let ts = unsafe { (*self.grads.get_unchecked(grad_id)).ts };
        if ts.is_null() {
            return 0.0;
        }
        unsafe { *ts.add(stop) }
    }

    #[inline(always)]
    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]) {
        let g = unsafe { *self.grads.get_unchecked(grad_id) };
        unsafe {
            (
                [
                    *g.factors[0].add(idx),
                    *g.factors[1].add(idx),
                    *g.factors[2].add(idx),
                    *g.factors[3].add(idx),
                ],
                [
                    *g.biases[0].add(idx),
                    *g.biases[1].add(idx),
                    *g.biases[2].add(idx),
                    *g.biases[3].add(idx),
                ],
            )
        }
    }

    #[inline(always)]
    fn gradient_2stop(&self, grad2_id: usize) -> ([f32; 4], [f32; 4]) {
        unsafe { *self.grads2.get_unchecked(grad2_id) }
    }

    // ---- Tables, Perlin, Sampler, Mipmap, DecalXY, Matrices, TransferFn ----

    #[inline(always)]
    fn table_lookup(&self, table_id: usize, channel: usize, idx: u32) -> u8 {
        let t = unsafe { *self.tables.get_unchecked(table_id) };
        let p = match channel {
            0 => t.r,
            1 => t.g,
            2 => t.b,
            _ => t.a,
        };
        unsafe { *p.add(idx as usize) }
    }

    #[inline(always)]
    fn perlin_params(&self, perlin_id: usize) -> PerlinNoiseParams {
        let p = unsafe { *self.perlins.get_unchecked(perlin_id) };
        PerlinNoiseParams {
            is_fractal: p.noise_type == 0,
            base_frequency_x: p.base_frequency_x,
            base_frequency_y: p.base_frequency_y,
            stitch_data_in_x: p.stitch_data_in_x,
            stitch_data_in_y: p.stitch_data_in_y,
            stitching: p.stitching,
            num_octaves: p.num_octaves,
        }
    }

    #[inline(always)]
    fn perlin_lattice(&self, perlin_id: usize, idx: u8) -> u8 {
        let p = unsafe { (*self.perlins.get_unchecked(perlin_id)).lattice_selector };
        unsafe { *p.add(idx as usize) }
    }

    #[inline(always)]
    fn perlin_noise_u32(&self, perlin_id: usize, channel: usize, idx: u8) -> u32 {
        let base = unsafe { (*self.perlins.get_unchecked(perlin_id)).noise_data as *const u32 };
        unsafe { ptr::read_unaligned(base.add(channel * 256 + idx as usize)) }
    }

    #[inline(always)]
    fn sampler_load(&self, sampler_id: usize, field: SamplerField) -> [f32; HIGHP_N] {
        let ptr = Self::sampler_field_ptr(unsafe { *self.samplers.get_unchecked(sampler_id) }, field);
        unsafe { ptr::read_unaligned(ptr as *const [f32; HIGHP_N]) }
    }

    #[inline(always)]
    fn sampler_store(&mut self, sampler_id: usize, field: SamplerField, val: [f32; HIGHP_N]) {
        let ptr = Self::sampler_field_ptr(unsafe { *self.samplers.get_unchecked(sampler_id) }, field);
        unsafe { ptr::write_unaligned(ptr as *mut [f32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn sampler_weights(&self, sampler_id: usize) -> [f32; 16] {
        let s = unsafe { *self.samplers.get_unchecked(sampler_id) };
        unsafe { (*s).weights }
    }

    #[inline(always)]
    fn mipmap_load(&self, mipmap_id: usize, field: MipmapField) -> [f32; HIGHP_N] {
        let ptr = Self::mipmap_field_ptr(unsafe { *self.mipmaps.get_unchecked(mipmap_id) }, field);
        unsafe { ptr::read_unaligned(ptr as *const [f32; HIGHP_N]) }
    }

    #[inline(always)]
    fn mipmap_store(&mut self, mipmap_id: usize, field: MipmapField, val: [f32; HIGHP_N]) {
        let ptr = Self::mipmap_field_ptr(unsafe { *self.mipmaps.get_unchecked(mipmap_id) }, field);
        unsafe { ptr::write_unaligned(ptr as *mut [f32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn mipmap_params(&self, mipmap_id: usize) -> (f32, f32, f32) {
        let m = unsafe { *self.mipmaps.get_unchecked(mipmap_id) };
        unsafe { ((*m).scale_x, (*m).scale_y, (*m).lower_weight) }
    }

    #[inline(always)]
    fn decal_xy_params(&self, decal_id: usize) -> (f32, f32, f32, f32) {
        unsafe { *self.decals.get_unchecked(decal_id) }
    }

    #[inline(always)]
    fn matrix_f32(&self, mat_id: usize) -> [f32; 20] {
        unsafe { *self.matrices.get_unchecked(mat_id) }
    }

    #[inline(always)]
    fn transfer_fn(&self, tf_id: usize) -> TransferFn {
        unsafe { *self.tfs.get_unchecked(tf_id) }
    }

    // ---- Stage callback (`CallbackCtx`) ----

    #[inline(always)]
    fn invoke_callback(
        &mut self,
        cb_id: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    ) {
        let cb = unsafe { *self.callbacks.get_unchecked(cb_id) };
        if cb.is_null() {
            return;
        }
        unsafe {
            for i in 0..HIGHP_N {
                (*cb).rgba[4 * i] = r[i];
                (*cb).rgba[4 * i + 1] = g[i];
                (*cb).rgba[4 * i + 2] = b[i];
                (*cb).rgba[4 * i + 3] = a[i];
            }
            if let Some(f) = (*cb).callback_fn {
                f(cb as *mut c_void, HIGHP_N as i32);
            }
            let src = (*cb).read_from;
            if !src.is_null() {
                for i in 0..HIGHP_N {
                    r[i] = ptr::read_unaligned(src.add(4 * i));
                    g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                    b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                    a[i] = ptr::read_unaligned(src.add(4 * i + 3));
                }
            }
        }
    }

    // ---- Unified slot & scratch memory (zero-branch flat-slice + cached active_base_ptr) ----

    #[inline(always)]
    fn load_slot(&self, ptr_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::read_unaligned(p as *const [u32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_slot(&mut self, ptr_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::write_unaligned(p as *mut [u32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_slot_f32(&self, ptr_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::read_unaligned(p as *const [f32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_slot_f32(&mut self, ptr_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::write_unaligned(p as *mut [f32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_slot_i32(&self, ptr_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::read_unaligned(p as *const [i32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_slot_i32(&mut self, ptr_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) };
        unsafe { ptr::write_unaligned(p as *mut [i32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_scalar_u32(&self, ptr_id: usize, byte_off: usize) -> u32 {
        let p = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) }
            as *const u32;
        unsafe { ptr::read_unaligned(p) }
    }

    #[inline(always)]
    fn set_base_ptr(&mut self, base_id: usize) {
        self.active_base_ptr = unsafe { *self.slot_ptrs.get_unchecked(base_id) };
    }

    #[inline(always)]
    fn load_base_slot(&self, _base_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::read_unaligned(p as *const [u32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_base_slot(&mut self, _base_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::write_unaligned(p as *mut [u32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_base_slot_f32(&self, _base_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::read_unaligned(p as *const [f32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_base_slot_f32(&mut self, _base_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::write_unaligned(p as *mut [f32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_base_slot_i32(&self, _base_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::read_unaligned(p as *const [i32; HIGHP_N]) }
    }

    #[inline(always)]
    fn store_base_slot_i32(&mut self, _base_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        let p = self.active_base_ptr.wrapping_add(byte_off);
        unsafe { ptr::write_unaligned(p as *mut [i32; HIGHP_N], val) }
    }

    #[inline(always)]
    fn load_base_scalar_u32(&self, _base_id: usize, byte_off: usize) -> u32 {
        let p = self.active_base_ptr.wrapping_add(byte_off) as *const u32;
        unsafe { ptr::read_unaligned(p) }
    }

    #[inline(always)]
    fn copy_base_slots_unmasked(
        &mut self,
        _base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        let base = self.active_base_ptr;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { copy_base_slots_unmasked_avx2(base, dst_off, src_off, count) };
            return;
        }
        let s = base.wrapping_add(src_off);
        let d = base.wrapping_add(dst_off);
        unsafe {
            match count {
                1 => {
                    let v0 = ptr::read_unaligned(s as *const [u32; HIGHP_N]);
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], v0);
                }
                2 => {
                    let v0 = ptr::read_unaligned(s as *const [u32; HIGHP_N]);
                    let v1 = ptr::read_unaligned(s.wrapping_add(SLOT_BYTES) as *const [u32; HIGHP_N]);
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], v0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], v1);
                }
                3 => {
                    let v0 = ptr::read_unaligned(s as *const [u32; HIGHP_N]);
                    let v1 = ptr::read_unaligned(s.wrapping_add(SLOT_BYTES) as *const [u32; HIGHP_N]);
                    let v2 = ptr::read_unaligned(
                        s.wrapping_add(2 * SLOT_BYTES) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], v0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], v1);
                    ptr::write_unaligned(d.wrapping_add(2 * SLOT_BYTES) as *mut [u32; HIGHP_N], v2);
                }
                4 => {
                    let v0 = ptr::read_unaligned(s as *const [u32; HIGHP_N]);
                    let v1 = ptr::read_unaligned(s.wrapping_add(SLOT_BYTES) as *const [u32; HIGHP_N]);
                    let v2 = ptr::read_unaligned(
                        s.wrapping_add(2 * SLOT_BYTES) as *const [u32; HIGHP_N],
                    );
                    let v3 = ptr::read_unaligned(
                        s.wrapping_add(3 * SLOT_BYTES) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], v0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], v1);
                    ptr::write_unaligned(d.wrapping_add(2 * SLOT_BYTES) as *mut [u32; HIGHP_N], v2);
                    ptr::write_unaligned(d.wrapping_add(3 * SLOT_BYTES) as *mut [u32; HIGHP_N], v3);
                }
                _ => {
                    for k in 0..(count as usize) {
                        let off = k * SLOT_BYTES;
                        let v = ptr::read_unaligned(s.wrapping_add(off) as *const [u32; HIGHP_N]);
                        ptr::write_unaligned(d.wrapping_add(off) as *mut [u32; HIGHP_N], v);
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn copy_base_slots_masked(
        &mut self,
        _base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
        mask: &[f32; HIGHP_N],
    ) {
        let base = self.active_base_ptr;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { copy_base_slots_masked_avx2(base, dst_off, src_off, count, mask) };
            return;
        }
        #[inline(always)]
        unsafe fn blend_slot(s: *const u8, d: *mut u8, off: usize, mask: &[f32; HIGHP_N]) {
            let sv = ptr::read_unaligned(s.wrapping_add(off) as *const [u32; HIGHP_N]);
            let mut dv = ptr::read_unaligned(d.wrapping_add(off) as *const [u32; HIGHP_N]);
            for i in 0..HIGHP_N {
                if (mask[i].to_bits() as i32) < 0 {
                    dv[i] = sv[i];
                }
            }
            ptr::write_unaligned(d.wrapping_add(off) as *mut [u32; HIGHP_N], dv);
        }

        let s = base.wrapping_add(src_off);
        let d = base.wrapping_add(dst_off);
        unsafe {
            for k in 0..(count as usize) {
                blend_slot(s, d, k * SLOT_BYTES, mask);
            }
        }
    }

    #[inline(always)]
    fn swizzle_base_slots(
        &mut self,
        _base_id: usize,
        dst_off: usize,
        offsets: [u8; 4],
        count: u8,
    ) {
        let base = self.active_base_ptr;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { swizzle_base_slots_avx2(base, dst_off, offsets, count) };
            return;
        }
        let d = base.wrapping_add(dst_off);
        unsafe {
            match count {
                1 => {
                    let s0 = ptr::read_unaligned(
                        d.wrapping_add(offsets[0] as usize) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], s0);
                }
                2 => {
                    let s0 = ptr::read_unaligned(
                        d.wrapping_add(offsets[0] as usize) as *const [u32; HIGHP_N],
                    );
                    let s1 = ptr::read_unaligned(
                        d.wrapping_add(offsets[1] as usize) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], s0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], s1);
                }
                3 => {
                    let s0 = ptr::read_unaligned(
                        d.wrapping_add(offsets[0] as usize) as *const [u32; HIGHP_N],
                    );
                    let s1 = ptr::read_unaligned(
                        d.wrapping_add(offsets[1] as usize) as *const [u32; HIGHP_N],
                    );
                    let s2 = ptr::read_unaligned(
                        d.wrapping_add(offsets[2] as usize) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], s0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], s1);
                    ptr::write_unaligned(d.wrapping_add(2 * SLOT_BYTES) as *mut [u32; HIGHP_N], s2);
                }
                4 => {
                    let s0 = ptr::read_unaligned(
                        d.wrapping_add(offsets[0] as usize) as *const [u32; HIGHP_N],
                    );
                    let s1 = ptr::read_unaligned(
                        d.wrapping_add(offsets[1] as usize) as *const [u32; HIGHP_N],
                    );
                    let s2 = ptr::read_unaligned(
                        d.wrapping_add(offsets[2] as usize) as *const [u32; HIGHP_N],
                    );
                    let s3 = ptr::read_unaligned(
                        d.wrapping_add(offsets[3] as usize) as *const [u32; HIGHP_N],
                    );
                    ptr::write_unaligned(d as *mut [u32; HIGHP_N], s0);
                    ptr::write_unaligned(d.wrapping_add(SLOT_BYTES) as *mut [u32; HIGHP_N], s1);
                    ptr::write_unaligned(d.wrapping_add(2 * SLOT_BYTES) as *mut [u32; HIGHP_N], s2);
                    ptr::write_unaligned(d.wrapping_add(3 * SLOT_BYTES) as *mut [u32; HIGHP_N], s3);
                }
                _ => {}
            }
        }
    }

    #[inline(always)]
    fn copy_base_immutables_unmasked(
        &mut self,
        _base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        let base = self.active_base_ptr;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { copy_base_immutables_unmasked_avx2(base, dst_off, src_off, count) };
            return;
        }
        let s = base.wrapping_add(src_off) as *const u32;
        let d = base.wrapping_add(dst_off);
        unsafe {
            for k in 0..(count as usize) {
                let v = ptr::read_unaligned(s.add(k));
                ptr::write_unaligned(
                    d.wrapping_add(k * SLOT_BYTES) as *mut [u32; HIGHP_N],
                    [v; HIGHP_N],
                );
            }
        }
    }

    #[inline(always)]
    fn splat_base_constant(&mut self, _base_id: usize, dst_off: usize, val: u32, count: u8) {
        let base = self.active_base_ptr;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { splat_base_constant_avx2(base, dst_off, val, count) };
            return;
        }
        let d = base.wrapping_add(dst_off);
        let v = [val; HIGHP_N];
        unsafe {
            for k in 0..(count as usize) {
                ptr::write_unaligned(
                    d.wrapping_add(k * SLOT_BYTES) as *mut [u32; HIGHP_N],
                    v,
                );
            }
        }
    }

    #[inline(always)]
    fn slot_binary_adj_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatBinOp) {
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) } as *mut f32;
            unsafe { slot_binary_adj_f32_avx2(p, count, op) };
            return;
        }
        let n = count as usize;
        let delta = n * SLOT_BYTES;
        let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) };
        for k in 0..n {
            let off = k * SLOT_BYTES;
            let mut d = unsafe { ptr::read_unaligned(p.wrapping_add(off) as *const [u32; HIGHP_N]) };
            let s = unsafe {
                ptr::read_unaligned(p.wrapping_add(off + delta) as *const [u32; HIGHP_N])
            };
            match op {
                HotFloatBinOp::Add => {
                    for i in 0..HIGHP_N {
                        d[i] = (f32::from_bits(d[i]) + f32::from_bits(s[i])).to_bits();
                    }
                }
                HotFloatBinOp::Sub => {
                    for i in 0..HIGHP_N {
                        d[i] = (f32::from_bits(d[i]) - f32::from_bits(s[i])).to_bits();
                    }
                }
                HotFloatBinOp::Mul => {
                    for i in 0..HIGHP_N {
                        d[i] = (f32::from_bits(d[i]) * f32::from_bits(s[i])).to_bits();
                    }
                }
                HotFloatBinOp::Div => {
                    for i in 0..HIGHP_N {
                        d[i] = (f32::from_bits(d[i]) / f32::from_bits(s[i])).to_bits();
                    }
                }
                HotFloatBinOp::Min => {
                    for i in 0..HIGHP_N {
                        let a = f32::from_bits(d[i]);
                        let b = f32::from_bits(s[i]);
                        d[i] = (if a < b { a } else { b }).to_bits();
                    }
                }
                HotFloatBinOp::Max => {
                    for i in 0..HIGHP_N {
                        let a = f32::from_bits(d[i]);
                        let b = f32::from_bits(s[i]);
                        d[i] = (if a > b { a } else { b }).to_bits();
                    }
                }
                HotFloatBinOp::Cmplt => {
                    for i in 0..HIGHP_N {
                        d[i] = if f32::from_bits(d[i]) < f32::from_bits(s[i]) {
                            u32::MAX
                        } else {
                            0
                        };
                    }
                }
                HotFloatBinOp::Cmple => {
                    for i in 0..HIGHP_N {
                        d[i] = if f32::from_bits(d[i]) <= f32::from_bits(s[i]) {
                            u32::MAX
                        } else {
                            0
                        };
                    }
                }
                HotFloatBinOp::Cmpeq => {
                    for i in 0..HIGHP_N {
                        d[i] = if f32::from_bits(d[i]) == f32::from_bits(s[i]) {
                            u32::MAX
                        } else {
                            0
                        };
                    }
                }
                HotFloatBinOp::Cmpne => {
                    for i in 0..HIGHP_N {
                        d[i] = if f32::from_bits(d[i]) != f32::from_bits(s[i]) {
                            u32::MAX
                        } else {
                            0
                        };
                    }
                }
            }
            unsafe { ptr::write_unaligned(p.wrapping_add(off) as *mut [u32; HIGHP_N], d) };
        }
    }

    #[inline(always)]
    fn slot_binary_imm_f32(&mut self, _base_id: usize, dst_off: usize, val: u32, op: HotFloatBinOp) {
        let d_ptr = self.active_base_ptr.wrapping_add(dst_off) as *mut f32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_binary_imm_f32_avx2(d_ptr, val, op) };
            return;
        }
        let s = f32::from_bits(val);
        let mut d = unsafe { ptr::read_unaligned(d_ptr as *const [u32; HIGHP_N]) };
        match op {
            HotFloatBinOp::Add => {
                for i in 0..HIGHP_N {
                    d[i] = (f32::from_bits(d[i]) + s).to_bits();
                }
            }
            HotFloatBinOp::Sub => {
                for i in 0..HIGHP_N {
                    d[i] = (f32::from_bits(d[i]) - s).to_bits();
                }
            }
            HotFloatBinOp::Mul => {
                for i in 0..HIGHP_N {
                    d[i] = (f32::from_bits(d[i]) * s).to_bits();
                }
            }
            HotFloatBinOp::Div => {
                for i in 0..HIGHP_N {
                    d[i] = (f32::from_bits(d[i]) / s).to_bits();
                }
            }
            HotFloatBinOp::Min => {
                for i in 0..HIGHP_N {
                    let a = f32::from_bits(d[i]);
                    d[i] = (if a < s { a } else { s }).to_bits();
                }
            }
            HotFloatBinOp::Max => {
                for i in 0..HIGHP_N {
                    let a = f32::from_bits(d[i]);
                    d[i] = (if a > s { a } else { s }).to_bits();
                }
            }
            HotFloatBinOp::Cmplt => {
                for i in 0..HIGHP_N {
                    d[i] = if f32::from_bits(d[i]) < s { u32::MAX } else { 0 };
                }
            }
            HotFloatBinOp::Cmple => {
                for i in 0..HIGHP_N {
                    d[i] = if f32::from_bits(d[i]) <= s { u32::MAX } else { 0 };
                }
            }
            HotFloatBinOp::Cmpeq => {
                for i in 0..HIGHP_N {
                    d[i] = if f32::from_bits(d[i]) == s { u32::MAX } else { 0 };
                }
            }
            HotFloatBinOp::Cmpne => {
                for i in 0..HIGHP_N {
                    d[i] = if f32::from_bits(d[i]) != s { u32::MAX } else { 0 };
                }
            }
        }
        unsafe { ptr::write_unaligned(d_ptr as *mut [u32; HIGHP_N], d) };
    }

    #[inline(always)]
    fn slot_binary_adj_i32(&mut self, ptr_id: usize, op: HotIntBinOp) {
        let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) } as *mut i32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_binary_adj_i32_avx2(p, op) };
            return;
        }
        let mut d = unsafe { ptr::read_unaligned(p as *const [u32; HIGHP_N]) };
        let s = unsafe { ptr::read_unaligned(p.add(HIGHP_N) as *const [u32; HIGHP_N]) };
        match op {
            HotIntBinOp::Add => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_add(s[i] as i32) as u32;
                }
            }
            HotIntBinOp::Sub => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_sub(s[i] as i32) as u32;
                }
            }
            HotIntBinOp::Mul => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_mul(s[i] as i32) as u32;
                }
            }
            HotIntBinOp::And => {
                for i in 0..HIGHP_N {
                    d[i] &= s[i];
                }
            }
            HotIntBinOp::Or => {
                for i in 0..HIGHP_N {
                    d[i] |= s[i];
                }
            }
            HotIntBinOp::Xor => {
                for i in 0..HIGHP_N {
                    d[i] ^= s[i];
                }
            }
            HotIntBinOp::Cmplt => {
                for i in 0..HIGHP_N {
                    d[i] = if (d[i] as i32) < (s[i] as i32) { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmple => {
                for i in 0..HIGHP_N {
                    d[i] = if (d[i] as i32) <= (s[i] as i32) { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmpeq => {
                for i in 0..HIGHP_N {
                    d[i] = if d[i] == s[i] { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmpne => {
                for i in 0..HIGHP_N {
                    d[i] = if d[i] != s[i] { u32::MAX } else { 0 };
                }
            }
        }
        unsafe { ptr::write_unaligned(p as *mut [u32; HIGHP_N], d) };
    }

    #[inline(always)]
    fn slot_binary_imm_i32(&mut self, _base_id: usize, dst_off: usize, val: u32, op: HotIntBinOp) {
        let d_ptr = self.active_base_ptr.wrapping_add(dst_off) as *mut i32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_binary_imm_i32_avx2(d_ptr, val, op) };
            return;
        }
        let mut d = unsafe { ptr::read_unaligned(d_ptr as *const [u32; HIGHP_N]) };
        match op {
            HotIntBinOp::Add => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_add(val as i32) as u32;
                }
            }
            HotIntBinOp::Sub => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_sub(val as i32) as u32;
                }
            }
            HotIntBinOp::Mul => {
                for i in 0..HIGHP_N {
                    d[i] = (d[i] as i32).wrapping_mul(val as i32) as u32;
                }
            }
            HotIntBinOp::And => {
                for i in 0..HIGHP_N {
                    d[i] &= val;
                }
            }
            HotIntBinOp::Or => {
                for i in 0..HIGHP_N {
                    d[i] |= val;
                }
            }
            HotIntBinOp::Xor => {
                for i in 0..HIGHP_N {
                    d[i] ^= val;
                }
            }
            HotIntBinOp::Cmplt => {
                for i in 0..HIGHP_N {
                    d[i] = if (d[i] as i32) < (val as i32) { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmple => {
                for i in 0..HIGHP_N {
                    d[i] = if (d[i] as i32) <= (val as i32) { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmpeq => {
                for i in 0..HIGHP_N {
                    d[i] = if d[i] == val { u32::MAX } else { 0 };
                }
            }
            HotIntBinOp::Cmpne => {
                for i in 0..HIGHP_N {
                    d[i] = if d[i] != val { u32::MAX } else { 0 };
                }
            }
        }
        unsafe { ptr::write_unaligned(d_ptr as *mut [u32; HIGHP_N], d) };
    }

    #[inline(always)]
    fn slot_unary_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatUnaryOp) {
        let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) } as *mut f32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_unary_f32_avx2(p, count, op) };
            return;
        }
        for k in 0..(count as usize) {
            let slot_p = unsafe { p.add(k * HIGHP_N) };
            match op {
                HotFloatUnaryOp::Floor => {
                    let mut v = unsafe { ptr::read_unaligned(slot_p as *const [f32; HIGHP_N]) };
                    for i in 0..HIGHP_N {
                        v[i] = v[i].floor();
                    }
                    unsafe { ptr::write_unaligned(slot_p as *mut [f32; HIGHP_N], v) };
                }
                HotFloatUnaryOp::Ceil => {
                    let mut v = unsafe { ptr::read_unaligned(slot_p as *const [f32; HIGHP_N]) };
                    for i in 0..HIGHP_N {
                        v[i] = v[i].ceil();
                    }
                    unsafe { ptr::write_unaligned(slot_p as *mut [f32; HIGHP_N], v) };
                }
                HotFloatUnaryOp::Sqrt => {
                    let mut v = unsafe { ptr::read_unaligned(slot_p as *const [f32; HIGHP_N]) };
                    for i in 0..HIGHP_N {
                        v[i] = v[i].sqrt();
                    }
                    unsafe { ptr::write_unaligned(slot_p as *mut [f32; HIGHP_N], v) };
                }
                HotFloatUnaryOp::Invsqrt => {
                    let v = unsafe { ptr::read_unaligned(slot_p as *const [f32; HIGHP_N]) };
                    let r = self.rsqrt_8(v);
                    unsafe { ptr::write_unaligned(slot_p as *mut [f32; HIGHP_N], r) };
                }
                HotFloatUnaryOp::CastToFloatFromInt => {
                    let src = unsafe { ptr::read_unaligned(slot_p as *const [i32; HIGHP_N]) };
                    let mut out = [0.0f32; HIGHP_N];
                    for i in 0..HIGHP_N {
                        out[i] = src[i] as f32;
                    }
                    unsafe { ptr::write_unaligned(slot_p as *mut [f32; HIGHP_N], out) };
                }
            }
        }
    }

    #[inline(always)]
    fn slot_mix_f32(&mut self, ptr_id: usize, count: u8) {
        let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) } as *mut f32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_mix_f32_avx2(p, count) };
            return;
        }
        let n = count as usize;
        let delta = n * HIGHP_N;
        for k in 0..n {
            let off = k * HIGHP_N;
            let a = unsafe { ptr::read_unaligned(p.add(off) as *const [f32; HIGHP_N]) };
            let x = unsafe { ptr::read_unaligned(p.add(off + delta) as *const [f32; HIGHP_N]) };
            let y = unsafe { ptr::read_unaligned(p.add(off + 2 * delta) as *const [f32; HIGHP_N]) };
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = (y[i] - x[i]).mul_add(a[i], x[i]);
            }
            unsafe { ptr::write_unaligned(p.add(off) as *mut [f32; HIGHP_N], out) };
        }
    }

    #[inline(always)]
    fn slot_dot_f32(&mut self, ptr_id: usize, count: u8) {
        let p = unsafe { *self.slot_ptrs.get_unchecked(ptr_id) } as *mut f32;
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe { slot_dot_f32_avx2(p, count) };
            return;
        }
        match count {
            2 => {
                let a0 = unsafe { ptr::read_unaligned(p as *const [f32; HIGHP_N]) };
                let a1 = unsafe { ptr::read_unaligned(p.add(HIGHP_N) as *const [f32; HIGHP_N]) };
                let b0 = unsafe { ptr::read_unaligned(p.add(2 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b1 = unsafe { ptr::read_unaligned(p.add(3 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = a0[i].mul_add(b0[i], a1[i] * b1[i]);
                }
                unsafe { ptr::write_unaligned(p as *mut [f32; HIGHP_N], out) };
            }
            3 => {
                let a0 = unsafe { ptr::read_unaligned(p as *const [f32; HIGHP_N]) };
                let a1 = unsafe { ptr::read_unaligned(p.add(HIGHP_N) as *const [f32; HIGHP_N]) };
                let a2 = unsafe { ptr::read_unaligned(p.add(2 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b0 = unsafe { ptr::read_unaligned(p.add(3 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b1 = unsafe { ptr::read_unaligned(p.add(4 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b2 = unsafe { ptr::read_unaligned(p.add(5 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = a0[i].mul_add(b0[i], a1[i].mul_add(b1[i], a2[i] * b2[i]));
                }
                unsafe { ptr::write_unaligned(p as *mut [f32; HIGHP_N], out) };
            }
            _ => {
                let a0 = unsafe { ptr::read_unaligned(p as *const [f32; HIGHP_N]) };
                let a1 = unsafe { ptr::read_unaligned(p.add(HIGHP_N) as *const [f32; HIGHP_N]) };
                let a2 = unsafe { ptr::read_unaligned(p.add(2 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let a3 = unsafe { ptr::read_unaligned(p.add(3 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b0 = unsafe { ptr::read_unaligned(p.add(4 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b1 = unsafe { ptr::read_unaligned(p.add(5 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b2 = unsafe { ptr::read_unaligned(p.add(6 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let b3 = unsafe { ptr::read_unaligned(p.add(7 * HIGHP_N) as *const [f32; HIGHP_N]) };
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = a0[i].mul_add(
                        b0[i],
                        a1[i].mul_add(b1[i], a2[i].mul_add(b2[i], a3[i] * b3[i])),
                    );
                }
                unsafe { ptr::write_unaligned(p as *mut [f32; HIGHP_N], out) };
            }
        }
    }

    #[inline(always)]
    fn fast_copy_8888_rows(
        &mut self,
        x0: usize,
        y0: usize,
        xlimit: usize,
        ylimit: usize,
        src: usize,
        dst: usize,
        swap_rb: bool,
    ) {
        let src_ctx = unsafe { *self.mems.get_unchecked(src) };
        let dst_ctx = unsafe { *self.mems.get_unchecked(dst) };
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe {
                if swap_rb {
                    fast_copy_8888_rows_avx2::<true>(src_ctx, dst_ctx, x0, y0, xlimit, ylimit);
                } else {
                    fast_copy_8888_rows_avx2::<false>(src_ctx, dst_ctx, x0, y0, xlimit, ylimit);
                }
            }
            return;
        }
        unsafe { fast_copy_8888_rows_scalar(src_ctx, dst_ctx, x0, y0, xlimit, ylimit, swap_rb) };
    }

    #[inline(always)]
    fn fast_unpremul_8888_rows(
        &mut self,
        x0: usize,
        y0: usize,
        xlimit: usize,
        ylimit: usize,
        src: usize,
        dst: usize,
        swap_rb: bool,
    ) {
        let src_ctx = unsafe { *self.mems.get_unchecked(src) };
        let dst_ctx = unsafe { *self.mems.get_unchecked(dst) };
        #[cfg(target_arch = "x86_64")]
        if USE_AVX2 {
            unsafe {
                if swap_rb {
                    fast_unpremul_8888_rows_avx2::<true>(src_ctx, dst_ctx, x0, y0, xlimit, ylimit);
                } else {
                    fast_unpremul_8888_rows_avx2::<false>(src_ctx, dst_ctx, x0, y0, xlimit, ylimit);
                }
            }
            return;
        }
        unsafe {
            fast_unpremul_8888_rows_scalar(src_ctx, dst_ctx, x0, y0, xlimit, ylimit, swap_rb);
        }
    }

    #[inline(always)]
    fn gather_slot_u32(
        &self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
    ) -> [u32; HIGHP_N] {
        let base = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) }
            as *const u32;
        let mut out = [0u32; HIGHP_N];
        unsafe {
            for i in 0..HIGHP_N {
                out[i] = ptr::read_unaligned(base.wrapping_add(indices[i] as usize));
            }
        }
        out
    }

    #[inline(always)]
    fn scatter_slot_masked_u32(
        &mut self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
        vals: &[u32; HIGHP_N],
        mask: &[i32; HIGHP_N],
    ) {
        let base = unsafe { (*self.slot_ptrs.get_unchecked(ptr_id)).wrapping_add(byte_off) }
            as *mut u32;
        unsafe {
            for i in 0..HIGHP_N {
                if mask[i] < 0 {
                    ptr::write_unaligned(base.wrapping_add(indices[i] as usize), vals[i]);
                }
            }
        }
    }

    // ---- SkSL side descriptors ----

    #[inline(always)]
    fn shuffle_desc(&self, shuffle_id: usize) -> ShuffleDesc {
        unsafe { *self.shuffles.get_unchecked(shuffle_id) }
    }

    #[inline(always)]
    fn swizzle_copy_desc(&self, swiz_id: usize) -> SwizzleCopyDesc {
        unsafe { *self.swizzle_copies.get_unchecked(swiz_id) }
    }

    #[inline(always)]
    fn indirect_desc(&self, indirect_id: usize) -> IndirectDesc {
        unsafe { *self.indirects.get_unchecked(indirect_id) }
    }

    #[inline(always)]
    fn trace_var_desc(&self, tv_id: usize) -> TraceVarDesc {
        unsafe { *self.trace_vars.get_unchecked(tv_id) }
    }

    // ---- Tail pointer & SkSL TraceHook ----

    #[inline(always)]
    fn set_tail(&mut self, tail: u8) {
        if !self.tail_ptr.is_null() {
            unsafe {
                *self.tail_ptr = tail;
            }
        }
    }

    #[inline(always)]
    fn read_tail(&self, tail_id: usize) -> u8 {
        let p = unsafe { *self.tail_ptrs.get_unchecked(tail_id) };
        if p.is_null() {
            0xFF
        } else {
            unsafe { *p }
        }
    }

    #[inline(always)]
    fn trace_line(&mut self, hook_id: usize, line_num: i32) {
        let hook = unsafe { *self.trace_hooks.get_unchecked(hook_id) };
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.line {
                unsafe { f(hook, line_num) };
            }
        }
    }

    #[inline(always)]
    fn trace_var(&mut self, hook_id: usize, slot: i32, val: i32) {
        let hook = unsafe { *self.trace_hooks.get_unchecked(hook_id) };
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.var {
                unsafe { f(hook, slot, val) };
            }
        }
    }

    #[inline(always)]
    fn trace_enter(&mut self, hook_id: usize, fn_idx: i32) {
        let hook = unsafe { *self.trace_hooks.get_unchecked(hook_id) };
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.enter {
                unsafe { f(hook, fn_idx) };
            }
        }
    }

    #[inline(always)]
    fn trace_exit(&mut self, hook_id: usize, fn_idx: i32) {
        let hook = unsafe { *self.trace_hooks.get_unchecked(hook_id) };
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.exit {
                unsafe { f(hook, fn_idx) };
            }
        }
    }

    #[inline(always)]
    fn trace_scope(&mut self, hook_id: usize, delta: i32) {
        let hook = unsafe { *self.trace_hooks.get_unchecked(hook_id) };
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.scope {
                unsafe { f(hook, delta) };
            }
        }
    }
}

// ============================================================================
// Context unpack / registration helpers
// ============================================================================

#[inline]
unsafe fn unpack_ctx<T: Copy>(ctx: *mut c_void) -> T {
    if std::mem::size_of::<T>() <= std::mem::size_of::<*mut c_void>() {
        let mut raw = [0u8; std::mem::size_of::<*mut c_void>()];
        let bits = (ctx as usize).to_ne_bytes();
        raw[..bits.len()].copy_from_slice(&bits);
        ptr::read_unaligned(raw.as_ptr() as *const T)
    } else {
        ptr::read_unaligned(ctx as *const T)
    }
}

#[inline]
unsafe fn read_mem_ctx(ctx: *mut c_void, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let p = ctx as *const RasterOptsHighpCMemoryCtx;
    let id = mem.mems.push(ptr::read_unaligned(p));
    if mem.track_patches {
        mem.mem_ptrs.push(p);
    }
    Some(id)
}

#[inline]
unsafe fn read_gather_ctx(ctx: *mut c_void, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.gathers.push(ptr::read_unaligned(
        ctx as *const RasterOptsHighpCGatherCtx,
    )))
}

#[inline]
unsafe fn read_grad_ctx(ctx: *mut c_void, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.grads.push(ptr::read_unaligned(
        ctx as *const RasterOptsHighpCGradientCtx,
    )))
}

#[inline]
unsafe fn read_matrix(ctx: *mut c_void, len: usize, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let mut vals = [0.0f32; 20];
    ptr::copy_nonoverlapping(ctx as *const f32, vals.as_mut_ptr(), len);
    let id = mem.matrices.push(vals);
    if mem.track_patches {
        mem.mat_patches.push((id, len, ctx as *const f32));
    }
    Some(id)
}

#[inline]
unsafe fn read_tf(ctx: *mut c_void, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let t = ptr::read_unaligned(ctx as *const RasterOptsHighpCTransferFunction);
    Some(mem.tfs.push(TransferFn {
        g: t.g,
        a: t.a,
        b: t.b,
        c: t.c,
        d: t.d,
        e: t.e,
        f: t.f,
    }))
}

#[inline]
fn reg_ptr(ctx: *mut c_void, mem: &mut FfiHighpBuilder) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.slot_ptrs.push(ctx as *mut u8))
}

#[inline]
unsafe fn read_tile(ctx: *mut c_void) -> Option<TileParams> {
    if ctx.is_null() {
        return None;
    }
    let t = ptr::read_unaligned(ctx as *const RasterOptsHighpCTileCtx);
    Some(TileParams {
        scale: t.scale,
        inv_scale: t.inv_scale,
        mirror_bias_dir: t.mirror_bias_dir,
    })
}

// ============================================================================
// Exported C ABI functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_highp_stride() -> usize {
    HIGHP_N
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_highp_num_ops() -> usize {
    NUM_HIGHP_OPS
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_highp_just_return_tag() -> usize {
    JUST_RETURN_TAG
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_highp_has_op(op_idx: u32) -> bool {
    has_highp_op(op_idx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HighpDispatch {
    Scalar,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "x86_64")]
    Avx512,
}

#[inline]
fn detect_highp_dispatch() -> HighpDispatch {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
        {
            if std::arch::is_x86_feature_detected!("avx512f")
                && std::arch::is_x86_feature_detected!("avx512bw")
                && std::arch::is_x86_feature_detected!("avx512vl")
            {
                return HighpDispatch::Avx512;
            }
            return HighpDispatch::Avx2;
        }
    }
    HighpDispatch::Scalar
}

/// Pre-compiled `highp` pipeline handle owned by `SkArenaAlloc` via `SkRasterPipeline::compile()`.
///
/// Decodes all C++ stages AND compiles the flat 16-byte `VmInst` table ONCE at compile
/// time, eliminating per-span FFI stage decoding, TLS scratch churn, `has_vm_ops` scans,
/// and `VmInst` recompilation on RuntimeEffects, Lottie, GMs, and blitters.
pub struct RasterOptsHighpCompiled {
    program: CompiledHighpProgram,
    mem: FfiHighpBuilder,
    tail_ptr: *mut u8,
    trace_fns: RasterOptsHighpTraceFns,
    dispatch: HighpDispatch,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_highp_compile(
    program: *const RasterOptsHighpStage,
    tail_ptr: *mut u8,
    trace_fns: *const RasterOptsHighpTraceFns,
) -> *mut RasterOptsHighpCompiled {
    if program.is_null() {
        return ptr::null_mut();
    }
    let tfns = if trace_fns.is_null() {
        RasterOptsHighpTraceFns::default()
    } else {
        ptr::read_unaligned(trace_fns)
    };
    let mut stages = ScratchVec::new();
    let mut mem = FfiHighpBuilder::new();
    mem.track_patches = true;
    let mut ok = false;
    decode_highp_program(program, &mut stages, &mut mem, &mut ok);
    if !ok {
        return ptr::null_mut();
    }
    let compiled = compile_program(stages.into_vec());
    let dispatch = detect_highp_dispatch();
    Box::into_raw(Box::new(RasterOptsHighpCompiled {
        program: compiled,
        mem,
        tail_ptr,
        trace_fns: tfns,
        dispatch,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_highp_run_compiled(
    compiled: *mut RasterOptsHighpCompiled,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
) {
    if compiled.is_null() || x0 >= xlimit || y0 >= ylimit {
        return;
    }
    let c = &mut *compiled;
    // Refresh dynamic `MemoryCtx` pointers (`fDstPtr`, `fMaskPtr`, `fEmbossCtx`, etc.).
    let mems_mut = c.mem.mems.as_mut_slice();
    for (dst, &p) in mems_mut.iter_mut().zip(c.mem.mem_ptrs.as_slice().iter()) {
        *dst = ptr::read_unaligned(p);
    }
    // Refresh dynamic scalar floats (`Scale1Float`, `Lerp1Float`, `Dither`).
    if !c.mem.float_patches.as_slice().is_empty() {
        let stages_mut = c.program.stages_mut();
        for &(stage_idx, p) in c.mem.float_patches.as_slice() {
            let v = ptr::read_unaligned(p);
            match &mut stages_mut[stage_idx] {
                HighpStage::Scale1Float(slot) => *slot = v,
                HighpStage::Lerp1Float(slot) => *slot = v,
                HighpStage::Dither(slot) => *slot = v,
                _ => {}
            }
        }
    }
    // Refresh dynamic matrices (`SkTransformShader`, `SkTriColorShader` mutating 2x3/4x3/perspective in-place).
    if !c.mem.mat_patches.as_slice().is_empty() {
        let mats_mut = c.mem.matrices.as_mut_slice();
        for &(mat_id, len, p) in c.mem.mat_patches.as_slice() {
            ptr::copy_nonoverlapping(p, mats_mut[mat_id].as_mut_ptr(), len);
        }
    }
    // Refresh dynamic uniform colors (`drawAtlas` mutating `UniformColorCtx` in-place).
    if !c.mem.ucolor_patches.as_slice().is_empty() {
        let stages_mut = c.program.stages_mut();
        for &(stage_idx, is_dst, p) in c.mem.ucolor_patches.as_slice() {
            let uc = ptr::read_unaligned(p);
            let rgba = [uc.r, uc.g, uc.b, uc.a];
            if is_dst {
                if let HighpStage::UniformColorDst(slot) = &mut stages_mut[stage_idx] {
                    *slot = rgba;
                }
            } else if let HighpStage::UniformColor(slot) = &mut stages_mut[stage_idx] {
                *slot = rgba;
            }
        }
    }
    match c.dispatch {
        #[cfg(target_arch = "x86_64")]
        HighpDispatch::Avx512 => {
            let mut exec_mem = c.mem.build::<true>(c.tail_ptr, c.trace_fns);
            c.program.run_avx512(x0, y0, xlimit, ylimit, &mut exec_mem);
        }
        #[cfg(target_arch = "x86_64")]
        HighpDispatch::Avx2 => {
            let mut exec_mem = c.mem.build::<true>(c.tail_ptr, c.trace_fns);
            c.program.run_avx2(x0, y0, xlimit, ylimit, &mut exec_mem);
        }
        HighpDispatch::Scalar => {
            let mut exec_mem = c.mem.build::<false>(c.tail_ptr, c.trace_fns);
            c.program.run(x0, y0, xlimit, ylimit, &mut exec_mem);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_highp_destroy(
    compiled: *mut RasterOptsHighpCompiled,
) {
    if !compiled.is_null() {
        drop(Box::from_raw(compiled));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_highp_run(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    program: *const RasterOptsHighpStage,
    tail_ptr: *mut u8,
    trace_fns: *const RasterOptsHighpTraceFns,
) {
    if x0 >= xlimit || y0 >= ylimit || program.is_null() {
        return;
    }

    let tfns = if trace_fns.is_null() {
        RasterOptsHighpTraceFns::default()
    } else {
        ptr::read_unaligned(trace_fns)
    };

    let mut scratch_guard = HighpScratchGuard::take();
    let scratch = scratch_guard.get_mut();
    scratch.mem.track_patches = false;
    let mut ok = false;
    decode_highp_program(program, &mut scratch.stages, &mut scratch.mem, &mut ok);
    if !ok {
        return;
    }

    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
        {
            let mut exec_mem = scratch.mem.build::<true>(tail_ptr, tfns);
            run_pipeline_avx2(
                x0,
                y0,
                xlimit,
                ylimit,
                scratch.stages.as_slice(),
                &mut exec_mem,
            );
            return;
        }
    }
    let mut exec_mem = scratch.mem.build::<false>(tail_ptr, tfns);
    run_pipeline(
        x0,
        y0,
        xlimit,
        ylimit,
        scratch.stages.as_slice(),
        &mut exec_mem,
    );
}

unsafe fn decode_highp_program(
    program: *const RasterOptsHighpStage,
    stages: &mut ScratchVec<HighpStage>,
    mut mem: &mut FfiHighpBuilder,
    ok: &mut bool,
) {
    let mut i = 0usize;
    loop {
        let raw = *program.add(i);
        i += 1;

        if raw.fn_tag == JUST_RETURN_TAG || raw.fn_tag == 0 {
            *ok = true;
            break;
        }
        let op_idx = (raw.fn_tag - 1) as u32;
        let Some(op) = HighpOp::from_u32(op_idx) else {
            return;
        };
        let ctx = raw.ctx;

        macro_rules! need {
            ($opt:expr) => {
                match $opt {
                    Some(v) => v,
                    None => return,
                }
            };
        }

        macro_rules! unary {
            ($kind:expr, $cnt:expr) => {
                HighpStage::UnarySlot {
                    kind: $kind,
                    ptr_id: need!(reg_ptr(ctx, &mut mem)),
                    count: $cnt,
                }
            };
        }

        macro_rules! bin_adj {
            ($kind:expr, $cnt:expr) => {
                HighpStage::BinaryAdjacent {
                    kind: $kind,
                    ptr_id: need!(reg_ptr(ctx, &mut mem)),
                    count: $cnt,
                }
            };
        }

        macro_rules! bin_packed {
            ($kind:expr) => {{
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::BinaryPacked {
                    kind: $kind,
                    dst: c.dst,
                    src: c.src,
                }
            }};
        }

        macro_rules! bin_imm {
            ($kind:expr, $cnt:expr) => {{
                let c = unpack_ctx::<RasterOptsHighpCConstantCtx>(ctx);
                HighpStage::BinaryImm {
                    kind: $kind,
                    value: c.value,
                    dst: c.dst,
                    count: $cnt,
                }
            }};
        }

        macro_rules! tern_adj {
            ($kind:expr, $cnt:expr) => {
                HighpStage::TernaryAdjacent {
                    kind: $kind,
                    ptr_id: need!(reg_ptr(ctx, &mut mem)),
                    count: $cnt,
                }
            };
        }

        macro_rules! tern_packed {
            ($kind:expr) => {{
                let c = unpack_ctx::<RasterOptsHighpCTernaryOpCtx>(ctx);
                HighpStage::TernaryPacked {
                    kind: $kind,
                    dst: c.dst,
                    delta: c.delta,
                }
            }};
        }

        let stage = match op {
            // ---- Register moves / clamps / premul / color setup ----
            HighpOp::MoveSrcDst => HighpStage::MoveSrcDst,
            HighpOp::MoveDstSrc => HighpStage::MoveDstSrc,
            HighpOp::SwapSrcDst => HighpStage::SwapSrcDst,
            HighpOp::Clamp01 => HighpStage::Clamp01,
            HighpOp::ClampA01 => HighpStage::ClampA01,
            HighpOp::ClampGamut => HighpStage::ClampGamut,
            HighpOp::Premul => HighpStage::Premul,
            HighpOp::PremulDst => HighpStage::PremulDst,
            HighpOp::Unpremul => HighpStage::Unpremul,
            HighpOp::UnpremulPolar => HighpStage::UnpremulPolar,
            HighpOp::ForceOpaque => HighpStage::ForceOpaque,
            HighpOp::ForceOpaqueDst => HighpStage::ForceOpaqueDst,
            HighpOp::SetRgb | HighpOp::UnboundedSetRgb => {
                if ctx.is_null() {
                    return;
                }
                HighpStage::SetRgb(ptr::read_unaligned(ctx as *const [f32; 3]))
            }
            HighpOp::SwapRb => HighpStage::SwapRb,
            HighpOp::SwapRbDst => HighpStage::SwapRbDst,
            HighpOp::BlackColor => HighpStage::BlackColor,
            HighpOp::WhiteColor => HighpStage::WhiteColor,
            HighpOp::UniformColor | HighpOp::UnboundedUniformColor => {
                if ctx.is_null() {
                    return;
                }
                let cp = ctx as *const RasterOptsHighpCUniformColorCtx;
                if mem.track_patches {
                    mem.ucolor_patches.push((stages.len(), false, cp));
                }
                let c = ptr::read_unaligned(cp);
                HighpStage::UniformColor([c.r, c.g, c.b, c.a])
            }
            HighpOp::UniformColorDst => {
                if ctx.is_null() {
                    return;
                }
                let cp = ctx as *const RasterOptsHighpCUniformColorCtx;
                if mem.track_patches {
                    mem.ucolor_patches.push((stages.len(), true, cp));
                }
                let c = ptr::read_unaligned(cp);
                HighpStage::UniformColorDst([c.r, c.g, c.b, c.a])
            }
            HighpOp::SeedShader => HighpStage::SeedShader,
            HighpOp::Dither => {
                if ctx.is_null() {
                    return;
                }
                let fp = ctx as *const f32;
                if mem.track_patches {
                    mem.float_patches.push((stages.len(), fp));
                }
                HighpStage::Dither(ptr::read_unaligned(fp))
            }

            // ---- Pixel format loads / stores / gathers ----
            HighpOp::LoadA8 => HighpStage::LoadA8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadA8Dst => HighpStage::LoadA8Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreA8 => HighpStage::StoreA8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherA8 => HighpStage::GatherA8 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },
            HighpOp::StoreR8 => HighpStage::StoreR8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },

            HighpOp::Load565 => HighpStage::Load565 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load565Dst => HighpStage::Load565Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store565 => HighpStage::Store565 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather565 => HighpStage::Gather565 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load4444 => HighpStage::Load4444 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load4444Dst => HighpStage::Load4444Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store4444 => HighpStage::Store4444 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather4444 => HighpStage::Gather4444 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load8888 => HighpStage::Load8888 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load8888Dst => HighpStage::Load8888Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store8888 => HighpStage::Store8888 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather8888 => HighpStage::Gather8888 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadRg88 => HighpStage::LoadRg88 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadRg88Dst => HighpStage::LoadRg88Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreRg88 => HighpStage::StoreRg88 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherRg88 => HighpStage::GatherRg88 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load16161616 => HighpStage::Load16161616 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load16161616Dst => HighpStage::Load16161616Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store16161616 => HighpStage::Store16161616 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather16161616 => HighpStage::Gather16161616 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadA16 => HighpStage::LoadA16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadA16Dst => HighpStage::LoadA16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreA16 => HighpStage::StoreA16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherA16 => HighpStage::GatherA16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadR16 => HighpStage::LoadR16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadR16Dst => HighpStage::LoadR16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreR16 => HighpStage::StoreR16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherR16 => HighpStage::GatherR16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadRg1616 => HighpStage::LoadRg1616 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadRg1616Dst => HighpStage::LoadRg1616Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreRg1616 => HighpStage::StoreRg1616 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherRg1616 => HighpStage::GatherRg1616 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadF16 => HighpStage::LoadF16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadF16Dst => HighpStage::LoadF16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreF16 => HighpStage::StoreF16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherF16 => HighpStage::GatherF16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadAf16 => HighpStage::LoadAf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadAf16Dst => HighpStage::LoadAf16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreAf16 => HighpStage::StoreAf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherAf16 => HighpStage::GatherAf16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadRf16 => HighpStage::LoadRf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadRf16Dst => HighpStage::LoadRf16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreRf16 => HighpStage::StoreRf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherRf16 => HighpStage::GatherRf16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadRgf16 => HighpStage::LoadRgf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadRgf16Dst => HighpStage::LoadRgf16Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreRgf16 => HighpStage::StoreRgf16 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherRgf16 => HighpStage::GatherRgf16 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::LoadF32 => HighpStage::LoadF32 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::LoadF32Dst => HighpStage::LoadF32Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::StoreF32 => HighpStage::StoreF32 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::GatherF32 => HighpStage::GatherF32 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load1010102 => HighpStage::Load1010102 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load1010102Dst => HighpStage::Load1010102Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store1010102 => HighpStage::Store1010102 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather1010102 => HighpStage::Gather1010102 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load1010102Xr => HighpStage::Load1010102Xr { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load1010102XrDst => HighpStage::Load1010102XrDst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store1010102Xr => HighpStage::Store1010102Xr { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather1010102Xr => HighpStage::Gather1010102Xr { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Load10x6 => HighpStage::Load10x6 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load10x6Dst => HighpStage::Load10x6Dst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store10x6 => HighpStage::Store10x6 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Gather10x6 => HighpStage::Gather10x6 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },

            HighpOp::Gather10101010Xr => HighpStage::Gather10101010Xr { gather_id: need!(read_gather_ctx(ctx, &mut mem)) },
            HighpOp::Load10101010Xr => HighpStage::Load10101010Xr { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Load10101010XrDst => HighpStage::Load10101010XrDst { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Store10101010Xr => HighpStage::Store10101010Xr { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },

            // ---- Channel swizzles & luminance ----
            HighpOp::AlphaToGray => HighpStage::AlphaToGray,
            HighpOp::AlphaToGrayDst => HighpStage::AlphaToGrayDst,
            HighpOp::AlphaToRed => HighpStage::AlphaToRed,
            HighpOp::AlphaToRedDst => HighpStage::AlphaToRedDst,
            HighpOp::Bt709LuminanceOrLumaToAlpha => HighpStage::Bt709LuminanceOrLumaToAlpha,
            HighpOp::Bt709LuminanceOrLumaToRgb => HighpStage::Bt709LuminanceOrLumaToRgb,
            HighpOp::GaussAToRgba => HighpStage::GaussAToRgba,
            HighpOp::Swizzle => {
                let bytes = (ctx as usize).to_ne_bytes();
                HighpStage::Swizzle([bytes[0], bytes[1], bytes[2], bytes[3]])
            }

            // ---- Fused & separable image sampling + mipmaps ----
            HighpOp::BilerpClamp8888
            | HighpOp::BilerpClamp8888UniformY
            | HighpOp::BilerpClamp8888ForceHighp => {
                HighpStage::BilerpClamp8888 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) }
            }
            HighpOp::BicubicClamp8888 => {
                HighpStage::BicubicClamp8888 { gather_id: need!(read_gather_ctx(ctx, &mut mem)) }
            }
            HighpOp::BilinearSetup => {
                if ctx.is_null() { return; }
                HighpStage::BilinearSetup { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BilinearNx => {
                if ctx.is_null() { return; }
                HighpStage::BilinearNx { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BilinearPx => {
                if ctx.is_null() { return; }
                HighpStage::BilinearPx { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BilinearNy => {
                if ctx.is_null() { return; }
                HighpStage::BilinearNy { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BilinearPy => {
                if ctx.is_null() { return; }
                HighpStage::BilinearPy { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicSetup => {
                if ctx.is_null() { return; }
                HighpStage::BicubicSetup { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicN3x => {
                if ctx.is_null() { return; }
                HighpStage::BicubicN3x { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicN1x => {
                if ctx.is_null() { return; }
                HighpStage::BicubicN1x { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicP1x => {
                if ctx.is_null() { return; }
                HighpStage::BicubicP1x { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicP3x => {
                if ctx.is_null() { return; }
                HighpStage::BicubicP3x { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicN3y => {
                if ctx.is_null() { return; }
                HighpStage::BicubicN3y { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicN1y => {
                if ctx.is_null() { return; }
                HighpStage::BicubicN1y { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicP1y => {
                if ctx.is_null() { return; }
                HighpStage::BicubicP1y { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::BicubicP3y => {
                if ctx.is_null() { return; }
                HighpStage::BicubicP3y { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::Accumulate => {
                if ctx.is_null() { return; }
                HighpStage::Accumulate { sampler_id: mem.samplers.push(ctx as *mut RasterOptsHighpCSamplerCtx) }
            }
            HighpOp::MipmapLinearInit => {
                if ctx.is_null() { return; }
                HighpStage::MipmapLinearInit { mipmap_id: mem.mipmaps.push(ctx as *mut RasterOptsHighpCMipmapCtx) }
            }
            HighpOp::MipmapLinearUpdate => {
                if ctx.is_null() { return; }
                HighpStage::MipmapLinearUpdate { mipmap_id: mem.mipmaps.push(ctx as *mut RasterOptsHighpCMipmapCtx) }
            }
            HighpOp::MipmapLinearFinish => {
                if ctx.is_null() { return; }
                HighpStage::MipmapLinearFinish { mipmap_id: mem.mipmaps.push(ctx as *mut RasterOptsHighpCMipmapCtx) }
            }

            // ---- Register scratch load / store ----
            HighpOp::LoadSrc => HighpStage::LoadSrc { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::StoreSrc => HighpStage::StoreSrc { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::StoreSrcRg => HighpStage::StoreSrcRg { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::LoadSrcRg => HighpStage::LoadSrcRg { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::StoreSrcA => HighpStage::StoreSrcA { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::LoadDst => HighpStage::LoadDst { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::StoreDst => HighpStage::StoreDst { ptr_id: need!(reg_ptr(ctx, &mut mem)) },

            // ---- Coverage scale / lerp / emboss / byte_tables ----
            HighpOp::ScaleU8 => HighpStage::ScaleU8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Scale565 => HighpStage::Scale565 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Scale1Float => {
                if ctx.is_null() { return; }
                let fp = ctx as *const f32;
                if mem.track_patches {
                    mem.float_patches.push((stages.len(), fp));
                }
                HighpStage::Scale1Float(ptr::read_unaligned(fp))
            }
            HighpOp::ScaleNative => HighpStage::ScaleNative { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::LerpU8 => HighpStage::LerpU8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Lerp565 => HighpStage::Lerp565 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Lerp1Float => {
                if ctx.is_null() { return; }
                let fp = ctx as *const f32;
                if mem.track_patches {
                    mem.float_patches.push((stages.len(), fp));
                }
                HighpStage::Lerp1Float(ptr::read_unaligned(fp))
            }
            HighpOp::LerpNative => HighpStage::LerpNative { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::Emboss => {
                if ctx.is_null() { return; }
                let ep = ctx as *const RasterOptsHighpCEmbossCtx;
                let e = ptr::read_unaligned(ep);
                let mul_mem_id = mem.mems.push(e.mul);
                let add_mem_id = mem.mems.push(e.add);
                if mem.track_patches {
                    mem.mem_ptrs.push(ptr::addr_of!((*ep).mul));
                    mem.mem_ptrs.push(ptr::addr_of!((*ep).add));
                }
                HighpStage::Emboss {
                    mul_mem_id,
                    add_mem_id,
                }
            }
            HighpOp::ByteTables => {
                if ctx.is_null() { return; }
                let t = ptr::read_unaligned(ctx as *const RasterOptsHighpCTablesCtx);
                HighpStage::ByteTables { table_id: mem.tables.push(t) }
            }

            // ---- Blend modes ----
            HighpOp::Clear => HighpStage::Clear,
            HighpOp::SrcATop => HighpStage::SrcATop,
            HighpOp::DstATop => HighpStage::DstATop,
            HighpOp::SrcIn => HighpStage::SrcIn,
            HighpOp::DstIn => HighpStage::DstIn,
            HighpOp::SrcOut => HighpStage::SrcOut,
            HighpOp::DstOut => HighpStage::DstOut,
            HighpOp::SrcOver => HighpStage::SrcOver,
            HighpOp::DstOver => HighpStage::DstOver,
            HighpOp::Modulate => HighpStage::Modulate,
            HighpOp::Multiply => HighpStage::Multiply,
            HighpOp::Plus => HighpStage::Plus,
            HighpOp::Screen => HighpStage::Screen,
            HighpOp::Xor => HighpStage::Xor,
            HighpOp::Darken => HighpStage::Darken,
            HighpOp::Lighten => HighpStage::Lighten,
            HighpOp::Difference => HighpStage::Difference,
            HighpOp::Exclusion => HighpStage::Exclusion,
            HighpOp::ColorBurn => HighpStage::ColorBurn,
            HighpOp::ColorDodge => HighpStage::ColorDodge,
            HighpOp::HardLight => HighpStage::HardLight,
            HighpOp::Overlay => HighpStage::Overlay,
            HighpOp::SoftLight => HighpStage::SoftLight,
            HighpOp::Hue => HighpStage::Hue,
            HighpOp::Saturation => HighpStage::Saturation,
            HighpOp::Color => HighpStage::Color,
            HighpOp::Luminosity => HighpStage::Luminosity,
            HighpOp::SrcOverRgba8888 => {
                HighpStage::SrcOverRgba8888 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) }
            }

            // ---- Matrices ----
            HighpOp::MatrixTranslate => {
                if ctx.is_null() { return; }
                HighpStage::MatrixTranslate(ptr::read_unaligned(ctx as *const [f32; 2]))
            }
            HighpOp::MatrixScaleTranslate => {
                if ctx.is_null() { return; }
                HighpStage::MatrixScaleTranslate(ptr::read_unaligned(ctx as *const [f32; 4]))
            }
            HighpOp::Matrix2x3 => HighpStage::Matrix2x3 { mat_id: need!(read_matrix(ctx, 6, &mut mem)) },
            HighpOp::Matrix3x3 => HighpStage::Matrix3x3 { mat_id: need!(read_matrix(ctx, 9, &mut mem)) },
            HighpOp::Matrix3x4 => HighpStage::Matrix3x4 { mat_id: need!(read_matrix(ctx, 12, &mut mem)) },
            HighpOp::Matrix4x5 => HighpStage::Matrix4x5 { mat_id: need!(read_matrix(ctx, 20, &mut mem)) },
            HighpOp::Matrix4x3 => HighpStage::Matrix4x3 { mat_id: need!(read_matrix(ctx, 12, &mut mem)) },
            HighpOp::MatrixPerspective => {
                HighpStage::MatrixPerspective { mat_id: need!(read_matrix(ctx, 9, &mut mem)) }
            }

            // ---- Transfer functions & color spaces ----
            HighpOp::Parametric => HighpStage::Parametric { tf_id: need!(read_tf(ctx, &mut mem)) },
            HighpOp::Gamma => {
                if ctx.is_null() { return; }
                HighpStage::Gamma(ptr::read_unaligned(ctx as *const f32))
            }
            HighpOp::Pqish => HighpStage::Pqish { tf_id: need!(read_tf(ctx, &mut mem)) },
            HighpOp::Hlgish => HighpStage::Hlgish { tf_id: need!(read_tf(ctx, &mut mem)) },
            HighpOp::Hlginvish => HighpStage::Hlginvish { tf_id: need!(read_tf(ctx, &mut mem)) },
            HighpOp::Ootf => {
                if ctx.is_null() { return; }
                HighpStage::Ootf(ptr::read_unaligned(ctx as *const [f32; 4]))
            }
            HighpOp::RgbToHsl => HighpStage::RgbToHsl,
            HighpOp::HslToRgb => HighpStage::HslToRgb,
            HighpOp::CssLabToXyz => HighpStage::CssLabToXyz,
            HighpOp::CssOklabToLinearSrgb => HighpStage::CssOklabToLinearSrgb,
            HighpOp::CssOklabGamutMapToLinearSrgb => HighpStage::CssOklabGamutMapToLinearSrgb,
            HighpOp::CssHclToLab => HighpStage::CssHclToLab,
            HighpOp::CssHslToSrgb => HighpStage::CssHslToSrgb,
            HighpOp::CssHwbToSrgb => HighpStage::CssHwbToSrgb,

            // ---- Tiling, decal & coordinate clamps ----
            HighpOp::RepeatX => HighpStage::RepeatX(need!(read_tile(ctx))),
            HighpOp::RepeatY => HighpStage::RepeatY(need!(read_tile(ctx))),
            HighpOp::MirrorX => HighpStage::MirrorX(need!(read_tile(ctx))),
            HighpOp::MirrorY => HighpStage::MirrorY(need!(read_tile(ctx))),
            HighpOp::ClampX1 => HighpStage::ClampX1,
            HighpOp::MirrorX1 => HighpStage::MirrorX1,
            HighpOp::RepeatX1 => HighpStage::RepeatX1,
            HighpOp::ClampXAndY => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCCoordClampCtx);
                HighpStage::ClampXAndY {
                    min_x: c.min_x,
                    min_y: c.min_y,
                    max_x: c.max_x,
                    max_y: c.max_y,
                }
            }
            HighpOp::DecalX => {
                if ctx.is_null() { return; }
                let d = ptr::read_unaligned(ctx as *const RasterOptsHighpCDecalTileCtx);
                HighpStage::DecalX {
                    mask_ptr_id: mem.slot_ptrs.push(ctx as *mut u8),
                    limit_x: d.limit_x,
                    inclusive_edge_x: d.inclusive_edge_x,
                }
            }
            HighpOp::DecalY => {
                if ctx.is_null() { return; }
                let d = ptr::read_unaligned(ctx as *const RasterOptsHighpCDecalTileCtx);
                HighpStage::DecalY {
                    mask_ptr_id: mem.slot_ptrs.push(ctx as *mut u8),
                    limit_y: d.limit_y,
                    inclusive_edge_y: d.inclusive_edge_y,
                }
            }
            HighpOp::DecalXAndY => {
                if ctx.is_null() { return; }
                let d = ptr::read_unaligned(ctx as *const RasterOptsHighpCDecalTileCtx);
                HighpStage::DecalXAndY {
                    mask_ptr_id: mem.slot_ptrs.push(ctx as *mut u8),
                    decal_id: mem.decals.push((
                        d.limit_x,
                        d.limit_y,
                        d.inclusive_edge_x,
                        d.inclusive_edge_y,
                    )),
                }
            }
            HighpOp::CheckDecalMask => {
                HighpStage::CheckDecalMask { mask_ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }

            // ---- Gradients, conical & Perlin noise ----
            HighpOp::EvenlySpacedGradient => {
                HighpStage::EvenlySpacedGradient { grad_id: need!(read_grad_ctx(ctx, &mut mem)) }
            }
            HighpOp::Gradient => {
                HighpStage::Gradient { grad_id: need!(read_grad_ctx(ctx, &mut mem)) }
            }
            HighpOp::EvenlySpaced2StopGradient => {
                if ctx.is_null() { return; }
                let g = ptr::read_unaligned(ctx as *const RasterOptsHighpCEvenlySpaced2StopGradientCtx);
                HighpStage::EvenlySpaced2StopGradient {
                    grad2_id: mem.grads2.push((g.factor, g.bias)),
                }
            }
            HighpOp::XyToUnitAngle => HighpStage::XyToUnitAngle,
            HighpOp::XyToRadius => HighpStage::XyToRadius,
            HighpOp::NegateX => HighpStage::NegateX,
            HighpOp::XyTo2ptConicalStrip => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCConical2PtCtx);
                HighpStage::XyTo2ptConicalStrip(c.p0)
            }
            HighpOp::XyTo2ptConicalFocalOnCircle => HighpStage::XyTo2ptConicalFocalOnCircle,
            HighpOp::XyTo2ptConicalWellBehaved => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCConical2PtCtx);
                HighpStage::XyTo2ptConicalWellBehaved(c.p0)
            }
            HighpOp::XyTo2ptConicalSmaller => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCConical2PtCtx);
                HighpStage::XyTo2ptConicalSmaller(c.p0)
            }
            HighpOp::XyTo2ptConicalGreater => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCConical2PtCtx);
                HighpStage::XyTo2ptConicalGreater(c.p0)
            }
            HighpOp::Alter2ptConicalCompensateFocal => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCConical2PtCtx);
                HighpStage::Alter2ptConicalCompensateFocal(c.p1)
            }
            HighpOp::Alter2ptConicalUnswap => HighpStage::Alter2ptConicalUnswap,
            HighpOp::Mask2ptConicalNan => {
                HighpStage::Mask2ptConicalNan { mask_ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::Mask2ptConicalDegenerates => {
                HighpStage::Mask2ptConicalDegenerates { mask_ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::ApplyVectorMask => {
                HighpStage::ApplyVectorMask { mask_ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::PerlinNoise => {
                if ctx.is_null() { return; }
                let p = ptr::read_unaligned(ctx as *const RasterOptsHighpCPerlinNoiseCtx);
                HighpStage::PerlinNoise { perlin_id: mem.perlins.push(p) }
            }

            // ---- Callback & stack management ----
            HighpOp::Callback => {
                if ctx.is_null() { return; }
                HighpStage::Callback {
                    cb_id: mem.callbacks.push(ctx as *mut RasterOptsHighpCCallbackCtx),
                }
            }
            HighpOp::StackCheckpoint => HighpStage::StackCheckpoint,
            HighpOp::StackRewind => HighpStage::StackRewind,
            HighpOp::SetBasePointer => {
                HighpStage::SetBasePointer { base_id: mem.slot_ptrs.push(ctx as *mut u8) }
            }

            // ---- Visualizer debug stages ----
            HighpOp::DebugX => HighpStage::DebugX { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugY => HighpStage::DebugY { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugR => HighpStage::DebugR { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugG => HighpStage::DebugG { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugB => HighpStage::DebugB { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugA => HighpStage::DebugA { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugR255 => HighpStage::DebugR255 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugG255 => HighpStage::DebugG255 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugB255 => HighpStage::DebugB255 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::DebugA255 => HighpStage::DebugA255 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },

            // ---- SkSL RP VM: lane masks & control flow ----
            HighpOp::InitLaneMasks => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCInitLaneMasksCtx);
                HighpStage::InitLaneMasks { tail_id: mem.tail_ptrs.push(c.tail) }
            }
            HighpOp::StoreDeviceXy01 => {
                HighpStage::StoreDeviceXy01 { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::ExchangeSrc => {
                HighpStage::ExchangeSrc { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::LoadConditionMask => {
                HighpStage::LoadConditionMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::StoreConditionMask => {
                HighpStage::StoreConditionMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::MergeConditionMask => {
                HighpStage::MergeConditionMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::MergeInvConditionMask => {
                HighpStage::MergeInvConditionMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::LoadLoopMask => {
                HighpStage::LoadLoopMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::StoreLoopMask => {
                HighpStage::StoreLoopMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::MaskOffLoopMask => HighpStage::MaskOffLoopMask,
            HighpOp::ReenableLoopMask => {
                HighpStage::ReenableLoopMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::MergeLoopMask => {
                HighpStage::MergeLoopMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::CaseOp => {
                let c = unpack_ctx::<RasterOptsHighpCCaseOpCtx>(ctx);
                HighpStage::CaseOp {
                    expected_value: c.expected_value,
                    offset: c.offset,
                }
            }
            HighpOp::ContinueOp => {
                HighpStage::ContinueOp { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::LoadReturnMask => {
                HighpStage::LoadReturnMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::StoreReturnMask => {
                HighpStage::StoreReturnMask { ptr_id: need!(reg_ptr(ctx, &mut mem)) }
            }
            HighpOp::MaskOffReturnMask => HighpStage::MaskOffReturnMask,
            HighpOp::BranchIfAllLanesActive => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCBranchIfAllLanesActiveCtx);
                HighpStage::BranchIfAllLanesActive {
                    offset: c.offset,
                    tail_id: mem.tail_ptrs.push(c.tail),
                }
            }
            HighpOp::BranchIfAnyLanesActive => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCBranchCtx);
                HighpStage::BranchIfAnyLanesActive { offset: c.offset }
            }
            HighpOp::BranchIfNoLanesActive => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCBranchCtx);
                HighpStage::BranchIfNoLanesActive { offset: c.offset }
            }
            HighpOp::BranchIfNoActiveLanesEq => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCBranchIfEqualCtx);
                HighpStage::BranchIfNoActiveLanesEq {
                    offset: c.offset,
                    value: c.value,
                    ptr_id: need!(reg_ptr(c.ptr as *mut c_void, &mut mem)),
                }
            }
            HighpOp::Jump => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCBranchCtx);
                HighpStage::Jump { offset: c.offset }
            }

            // ---- SkSL RP VM: copy / splat / swizzle / shuffle / indirect ----
            HighpOp::CopyUniform => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformCtx);
                HighpStage::CopyUniform {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    count: 1,
                }
            }
            HighpOp::Copy2Uniforms => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformCtx);
                HighpStage::CopyUniform {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    count: 2,
                }
            }
            HighpOp::Copy3Uniforms => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformCtx);
                HighpStage::CopyUniform {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    count: 3,
                }
            }
            HighpOp::Copy4Uniforms => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformCtx);
                HighpStage::CopyUniform {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    count: 4,
                }
            }
            HighpOp::CopyConstant => {
                let c = unpack_ctx::<RasterOptsHighpCConstantCtx>(ctx);
                HighpStage::SplatConstant { value: c.value, dst: c.dst, count: 1 }
            }
            HighpOp::Splat2Constants => {
                let c = unpack_ctx::<RasterOptsHighpCConstantCtx>(ctx);
                HighpStage::SplatConstant { value: c.value, dst: c.dst, count: 2 }
            }
            HighpOp::Splat3Constants => {
                let c = unpack_ctx::<RasterOptsHighpCConstantCtx>(ctx);
                HighpStage::SplatConstant { value: c.value, dst: c.dst, count: 3 }
            }
            HighpOp::Splat4Constants => {
                let c = unpack_ctx::<RasterOptsHighpCConstantCtx>(ctx);
                HighpStage::SplatConstant { value: c.value, dst: c.dst, count: 4 }
            }
            HighpOp::CopySlotMasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsMasked { dst: c.dst, src: c.src, count: 1 }
            }
            HighpOp::Copy2SlotsMasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsMasked { dst: c.dst, src: c.src, count: 2 }
            }
            HighpOp::Copy3SlotsMasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsMasked { dst: c.dst, src: c.src, count: 3 }
            }
            HighpOp::Copy4SlotsMasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsMasked { dst: c.dst, src: c.src, count: 4 }
            }
            HighpOp::CopySlotUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsUnmasked { dst: c.dst, src: c.src, count: 1 }
            }
            HighpOp::Copy2SlotsUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsUnmasked { dst: c.dst, src: c.src, count: 2 }
            }
            HighpOp::Copy3SlotsUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsUnmasked { dst: c.dst, src: c.src, count: 3 }
            }
            HighpOp::Copy4SlotsUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopySlotsUnmasked { dst: c.dst, src: c.src, count: 4 }
            }
            HighpOp::CopyImmutableUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopyImmutablesUnmasked { dst: c.dst, src: c.src, count: 1 }
            }
            HighpOp::Copy2ImmutablesUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopyImmutablesUnmasked { dst: c.dst, src: c.src, count: 2 }
            }
            HighpOp::Copy3ImmutablesUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopyImmutablesUnmasked { dst: c.dst, src: c.src, count: 3 }
            }
            HighpOp::Copy4ImmutablesUnmasked => {
                let c = unpack_ctx::<RasterOptsHighpCBinaryOpCtx>(ctx);
                HighpStage::CopyImmutablesUnmasked { dst: c.dst, src: c.src, count: 4 }
            }
            HighpOp::SwizzleCopySlotMasked
            | HighpOp::SwizzleCopy2SlotsMasked
            | HighpOp::SwizzleCopy3SlotsMasked
            | HighpOp::SwizzleCopy4SlotsMasked => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCSwizzleCopyCtx);
                let count = match op {
                    HighpOp::SwizzleCopySlotMasked => 1,
                    HighpOp::SwizzleCopy2SlotsMasked => 2,
                    HighpOp::SwizzleCopy3SlotsMasked => 3,
                    _ => 4,
                };
                let desc = SwizzleCopyDesc {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    offsets: c.offsets,
                };
                HighpStage::SwizzleCopyMasked {
                    swiz_id: mem.swizzle_copies.push(desc),
                    count,
                }
            }
            HighpOp::Swizzle1 => {
                let c = unpack_ctx::<RasterOptsHighpCSwizzleCtx>(ctx);
                HighpStage::SwizzleSlots { dst: c.dst, offsets: c.offsets, count: 1 }
            }
            HighpOp::Swizzle2 => {
                let c = unpack_ctx::<RasterOptsHighpCSwizzleCtx>(ctx);
                HighpStage::SwizzleSlots { dst: c.dst, offsets: c.offsets, count: 2 }
            }
            HighpOp::Swizzle3 => {
                let c = unpack_ctx::<RasterOptsHighpCSwizzleCtx>(ctx);
                HighpStage::SwizzleSlots { dst: c.dst, offsets: c.offsets, count: 3 }
            }
            HighpOp::Swizzle4 => {
                let c = unpack_ctx::<RasterOptsHighpCSwizzleCtx>(ctx);
                HighpStage::SwizzleSlots { dst: c.dst, offsets: c.offsets, count: 4 }
            }
            HighpOp::Shuffle => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCShuffleCtx);
                let desc = ShuffleDesc {
                    ptr_id: need!(reg_ptr(c.ptr as *mut c_void, &mut mem)),
                    count: c.count.max(0) as usize,
                    offsets: c.offsets,
                };
                HighpStage::Shuffle { shuffle_id: mem.shuffles.push(desc) }
            }
            HighpOp::CopyFromIndirectUnmasked
            | HighpOp::CopyFromIndirectUniformUnmasked
            | HighpOp::CopyToIndirectMasked => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCCopyIndirectCtx);
                let desc = IndirectDesc {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    indirect_offset_ptr_id: need!(reg_ptr(c.indirect_offset as *mut c_void, &mut mem)),
                    indirect_limit: c.indirect_limit,
                    slots: c.slots,
                    offsets: [0; 4],
                };
                let indirect_id = mem.indirects.push(desc);
                match op {
                    HighpOp::CopyFromIndirectUnmasked => HighpStage::CopyFromIndirectUnmasked { indirect_id },
                    HighpOp::CopyFromIndirectUniformUnmasked => HighpStage::CopyFromIndirectUniformUnmasked { indirect_id },
                    _ => HighpStage::CopyToIndirectMasked { indirect_id },
                }
            }
            HighpOp::SwizzleCopyToIndirectMasked => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCSwizzleCopyIndirectCtx);
                let desc = IndirectDesc {
                    dst_ptr_id: need!(reg_ptr(c.dst as *mut c_void, &mut mem)),
                    src_ptr_id: need!(reg_ptr(c.src as *mut c_void, &mut mem)),
                    indirect_offset_ptr_id: need!(reg_ptr(c.indirect_offset as *mut c_void, &mut mem)),
                    indirect_limit: c.indirect_limit,
                    slots: c.slots,
                    offsets: c.offsets,
                };
                HighpStage::SwizzleCopyToIndirectMasked {
                    indirect_id: mem.indirects.push(desc),
                }
            }

            // ---- SkSL RP VM: unary ops ----
            HighpOp::CastToFloatFromInt => unary!(UnaryOpKind::CastToFloatFromInt, 1),
            HighpOp::CastToFloatFrom2Ints => unary!(UnaryOpKind::CastToFloatFromInt, 2),
            HighpOp::CastToFloatFrom3Ints => unary!(UnaryOpKind::CastToFloatFromInt, 3),
            HighpOp::CastToFloatFrom4Ints => unary!(UnaryOpKind::CastToFloatFromInt, 4),
            HighpOp::CastToFloatFromUint => unary!(UnaryOpKind::CastToFloatFromUint, 1),
            HighpOp::CastToFloatFrom2Uints => unary!(UnaryOpKind::CastToFloatFromUint, 2),
            HighpOp::CastToFloatFrom3Uints => unary!(UnaryOpKind::CastToFloatFromUint, 3),
            HighpOp::CastToFloatFrom4Uints => unary!(UnaryOpKind::CastToFloatFromUint, 4),
            HighpOp::CastToIntFromFloat => unary!(UnaryOpKind::CastToIntFromFloat, 1),
            HighpOp::CastToIntFrom2Floats => unary!(UnaryOpKind::CastToIntFromFloat, 2),
            HighpOp::CastToIntFrom3Floats => unary!(UnaryOpKind::CastToIntFromFloat, 3),
            HighpOp::CastToIntFrom4Floats => unary!(UnaryOpKind::CastToIntFromFloat, 4),
            HighpOp::CastToUintFromFloat => unary!(UnaryOpKind::CastToUintFromFloat, 1),
            HighpOp::CastToUintFrom2Floats => unary!(UnaryOpKind::CastToUintFromFloat, 2),
            HighpOp::CastToUintFrom3Floats => unary!(UnaryOpKind::CastToUintFromFloat, 3),
            HighpOp::CastToUintFrom4Floats => unary!(UnaryOpKind::CastToUintFromFloat, 4),
            HighpOp::AbsInt => unary!(UnaryOpKind::AbsInt, 1),
            HighpOp::Abs2Ints => unary!(UnaryOpKind::AbsInt, 2),
            HighpOp::Abs3Ints => unary!(UnaryOpKind::AbsInt, 3),
            HighpOp::Abs4Ints => unary!(UnaryOpKind::AbsInt, 4),
            HighpOp::FloorFloat => unary!(UnaryOpKind::FloorFloat, 1),
            HighpOp::Floor2Floats => unary!(UnaryOpKind::FloorFloat, 2),
            HighpOp::Floor3Floats => unary!(UnaryOpKind::FloorFloat, 3),
            HighpOp::Floor4Floats => unary!(UnaryOpKind::FloorFloat, 4),
            HighpOp::CeilFloat => unary!(UnaryOpKind::CeilFloat, 1),
            HighpOp::Ceil2Floats => unary!(UnaryOpKind::CeilFloat, 2),
            HighpOp::Ceil3Floats => unary!(UnaryOpKind::CeilFloat, 3),
            HighpOp::Ceil4Floats => unary!(UnaryOpKind::CeilFloat, 4),
            HighpOp::InvsqrtFloat => unary!(UnaryOpKind::InvsqrtFloat, 1),
            HighpOp::Invsqrt2Floats => unary!(UnaryOpKind::InvsqrtFloat, 2),
            HighpOp::Invsqrt3Floats => unary!(UnaryOpKind::InvsqrtFloat, 3),
            HighpOp::Invsqrt4Floats => unary!(UnaryOpKind::InvsqrtFloat, 4),
            HighpOp::InverseMat2 => HighpStage::InverseMat2 { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::InverseMat3 => HighpStage::InverseMat3 { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::InverseMat4 => HighpStage::InverseMat4 { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::SinFloat => unary!(UnaryOpKind::SinFloat, 1),
            HighpOp::CosFloat => unary!(UnaryOpKind::CosFloat, 1),
            HighpOp::TanFloat => unary!(UnaryOpKind::TanFloat, 1),
            HighpOp::AsinFloat => unary!(UnaryOpKind::AsinFloat, 1),
            HighpOp::AcosFloat => unary!(UnaryOpKind::AcosFloat, 1),
            HighpOp::AtanFloat => unary!(UnaryOpKind::AtanFloat, 1),
            HighpOp::SqrtFloat => unary!(UnaryOpKind::SqrtFloat, 1),
            HighpOp::ExpFloat => unary!(UnaryOpKind::ExpFloat, 1),
            HighpOp::Exp2Float => unary!(UnaryOpKind::Exp2Float, 1),
            HighpOp::LogFloat => unary!(UnaryOpKind::LogFloat, 1),
            HighpOp::Log2Float => unary!(UnaryOpKind::Log2Float, 1),
            HighpOp::Refract4Floats => HighpStage::Refract4Floats { ptr_id: need!(reg_ptr(ctx, &mut mem)) },

            // ---- SkSL RP VM: matrix_multiply & dot ----
            HighpOp::MatrixMultiply2 | HighpOp::MatrixMultiply3 | HighpOp::MatrixMultiply4 => {
                let c = unpack_ctx::<RasterOptsHighpCMatrixMultiplyCtx>(ctx);
                HighpStage::MatrixMultiply {
                    dst: c.dst,
                    left_cols: c.left_columns,
                    left_rows: c.left_rows,
                    right_cols: c.right_columns,
                    right_rows: c.right_rows,
                }
            }
            HighpOp::Dot2Floats => HighpStage::DotFloats { ptr_id: need!(reg_ptr(ctx, &mut mem)), count: 2 },
            HighpOp::Dot3Floats => HighpStage::DotFloats { ptr_id: need!(reg_ptr(ctx, &mut mem)), count: 3 },
            HighpOp::Dot4Floats => HighpStage::DotFloats { ptr_id: need!(reg_ptr(ctx, &mut mem)), count: 4 },

            // ---- SkSL RP VM: binary ops (bitwise, arithmetic, min/max, mod, atan2, pow, cmp) ----
            HighpOp::BitwiseAndImm4Ints => bin_imm!(BinaryOpKind::BitwiseAndInt, 4),
            HighpOp::BitwiseAndImm3Ints => bin_imm!(BinaryOpKind::BitwiseAndInt, 3),
            HighpOp::BitwiseAndImm2Ints => bin_imm!(BinaryOpKind::BitwiseAndInt, 2),
            HighpOp::BitwiseAndImmInt => bin_imm!(BinaryOpKind::BitwiseAndInt, 1),
            HighpOp::BitwiseAndNInts => bin_packed!(BinaryOpKind::BitwiseAndInt),
            HighpOp::BitwiseAndInt => bin_adj!(BinaryOpKind::BitwiseAndInt, 1),
            HighpOp::BitwiseAnd2Ints => bin_adj!(BinaryOpKind::BitwiseAndInt, 2),
            HighpOp::BitwiseAnd3Ints => bin_adj!(BinaryOpKind::BitwiseAndInt, 3),
            HighpOp::BitwiseAnd4Ints => bin_adj!(BinaryOpKind::BitwiseAndInt, 4),

            HighpOp::BitwiseOrNInts => bin_packed!(BinaryOpKind::BitwiseOrInt),
            HighpOp::BitwiseOrInt => bin_adj!(BinaryOpKind::BitwiseOrInt, 1),
            HighpOp::BitwiseOr2Ints => bin_adj!(BinaryOpKind::BitwiseOrInt, 2),
            HighpOp::BitwiseOr3Ints => bin_adj!(BinaryOpKind::BitwiseOrInt, 3),
            HighpOp::BitwiseOr4Ints => bin_adj!(BinaryOpKind::BitwiseOrInt, 4),

            HighpOp::BitwiseXorImmInt => bin_imm!(BinaryOpKind::BitwiseXorInt, 1),
            HighpOp::BitwiseXorNInts => bin_packed!(BinaryOpKind::BitwiseXorInt),
            HighpOp::BitwiseXorInt => bin_adj!(BinaryOpKind::BitwiseXorInt, 1),
            HighpOp::BitwiseXor2Ints => bin_adj!(BinaryOpKind::BitwiseXorInt, 2),
            HighpOp::BitwiseXor3Ints => bin_adj!(BinaryOpKind::BitwiseXorInt, 3),
            HighpOp::BitwiseXor4Ints => bin_adj!(BinaryOpKind::BitwiseXorInt, 4),

            HighpOp::Atan2NFloats => bin_packed!(BinaryOpKind::Atan2Float),
            HighpOp::PowNFloats => bin_packed!(BinaryOpKind::PowFloat),

            HighpOp::AddImmFloat => bin_imm!(BinaryOpKind::AddFloat, 1),
            HighpOp::AddNFloats => bin_packed!(BinaryOpKind::AddFloat),
            HighpOp::AddFloat => bin_adj!(BinaryOpKind::AddFloat, 1),
            HighpOp::Add2Floats => bin_adj!(BinaryOpKind::AddFloat, 2),
            HighpOp::Add3Floats => bin_adj!(BinaryOpKind::AddFloat, 3),
            HighpOp::Add4Floats => bin_adj!(BinaryOpKind::AddFloat, 4),
            HighpOp::AddImmInt => bin_imm!(BinaryOpKind::AddInt, 1),
            HighpOp::AddNInts => bin_packed!(BinaryOpKind::AddInt),
            HighpOp::AddInt => bin_adj!(BinaryOpKind::AddInt, 1),
            HighpOp::Add2Ints => bin_adj!(BinaryOpKind::AddInt, 2),
            HighpOp::Add3Ints => bin_adj!(BinaryOpKind::AddInt, 3),
            HighpOp::Add4Ints => bin_adj!(BinaryOpKind::AddInt, 4),

            HighpOp::SubNFloats => bin_packed!(BinaryOpKind::SubFloat),
            HighpOp::SubFloat => bin_adj!(BinaryOpKind::SubFloat, 1),
            HighpOp::Sub2Floats => bin_adj!(BinaryOpKind::SubFloat, 2),
            HighpOp::Sub3Floats => bin_adj!(BinaryOpKind::SubFloat, 3),
            HighpOp::Sub4Floats => bin_adj!(BinaryOpKind::SubFloat, 4),
            HighpOp::SubNInts => bin_packed!(BinaryOpKind::SubInt),
            HighpOp::SubInt => bin_adj!(BinaryOpKind::SubInt, 1),
            HighpOp::Sub2Ints => bin_adj!(BinaryOpKind::SubInt, 2),
            HighpOp::Sub3Ints => bin_adj!(BinaryOpKind::SubInt, 3),
            HighpOp::Sub4Ints => bin_adj!(BinaryOpKind::SubInt, 4),

            HighpOp::MulImmFloat => bin_imm!(BinaryOpKind::MulFloat, 1),
            HighpOp::MulNFloats => bin_packed!(BinaryOpKind::MulFloat),
            HighpOp::MulFloat => bin_adj!(BinaryOpKind::MulFloat, 1),
            HighpOp::Mul2Floats => bin_adj!(BinaryOpKind::MulFloat, 2),
            HighpOp::Mul3Floats => bin_adj!(BinaryOpKind::MulFloat, 3),
            HighpOp::Mul4Floats => bin_adj!(BinaryOpKind::MulFloat, 4),
            HighpOp::MulImmInt => bin_imm!(BinaryOpKind::MulInt, 1),
            HighpOp::MulNInts => bin_packed!(BinaryOpKind::MulInt),
            HighpOp::MulInt => bin_adj!(BinaryOpKind::MulInt, 1),
            HighpOp::Mul2Ints => bin_adj!(BinaryOpKind::MulInt, 2),
            HighpOp::Mul3Ints => bin_adj!(BinaryOpKind::MulInt, 3),
            HighpOp::Mul4Ints => bin_adj!(BinaryOpKind::MulInt, 4),

            HighpOp::DivNFloats => bin_packed!(BinaryOpKind::DivFloat),
            HighpOp::DivFloat => bin_adj!(BinaryOpKind::DivFloat, 1),
            HighpOp::Div2Floats => bin_adj!(BinaryOpKind::DivFloat, 2),
            HighpOp::Div3Floats => bin_adj!(BinaryOpKind::DivFloat, 3),
            HighpOp::Div4Floats => bin_adj!(BinaryOpKind::DivFloat, 4),
            HighpOp::DivNInts => bin_packed!(BinaryOpKind::DivInt),
            HighpOp::DivInt => bin_adj!(BinaryOpKind::DivInt, 1),
            HighpOp::Div2Ints => bin_adj!(BinaryOpKind::DivInt, 2),
            HighpOp::Div3Ints => bin_adj!(BinaryOpKind::DivInt, 3),
            HighpOp::Div4Ints => bin_adj!(BinaryOpKind::DivInt, 4),
            HighpOp::DivNUints => bin_packed!(BinaryOpKind::DivUint),
            HighpOp::DivUint => bin_adj!(BinaryOpKind::DivUint, 1),
            HighpOp::Div2Uints => bin_adj!(BinaryOpKind::DivUint, 2),
            HighpOp::Div3Uints => bin_adj!(BinaryOpKind::DivUint, 3),
            HighpOp::Div4Uints => bin_adj!(BinaryOpKind::DivUint, 4),

            HighpOp::MaxImmFloat => bin_imm!(BinaryOpKind::MaxFloat, 1),
            HighpOp::MaxNFloats => bin_packed!(BinaryOpKind::MaxFloat),
            HighpOp::MaxFloat => bin_adj!(BinaryOpKind::MaxFloat, 1),
            HighpOp::Max2Floats => bin_adj!(BinaryOpKind::MaxFloat, 2),
            HighpOp::Max3Floats => bin_adj!(BinaryOpKind::MaxFloat, 3),
            HighpOp::Max4Floats => bin_adj!(BinaryOpKind::MaxFloat, 4),
            HighpOp::MaxNInts => bin_packed!(BinaryOpKind::MaxInt),
            HighpOp::MaxInt => bin_adj!(BinaryOpKind::MaxInt, 1),
            HighpOp::Max2Ints => bin_adj!(BinaryOpKind::MaxInt, 2),
            HighpOp::Max3Ints => bin_adj!(BinaryOpKind::MaxInt, 3),
            HighpOp::Max4Ints => bin_adj!(BinaryOpKind::MaxInt, 4),
            HighpOp::MaxNUints => bin_packed!(BinaryOpKind::MaxUint),
            HighpOp::MaxUint => bin_adj!(BinaryOpKind::MaxUint, 1),
            HighpOp::Max2Uints => bin_adj!(BinaryOpKind::MaxUint, 2),
            HighpOp::Max3Uints => bin_adj!(BinaryOpKind::MaxUint, 3),
            HighpOp::Max4Uints => bin_adj!(BinaryOpKind::MaxUint, 4),

            HighpOp::MinImmFloat => bin_imm!(BinaryOpKind::MinFloat, 1),
            HighpOp::MinNFloats => bin_packed!(BinaryOpKind::MinFloat),
            HighpOp::MinFloat => bin_adj!(BinaryOpKind::MinFloat, 1),
            HighpOp::Min2Floats => bin_adj!(BinaryOpKind::MinFloat, 2),
            HighpOp::Min3Floats => bin_adj!(BinaryOpKind::MinFloat, 3),
            HighpOp::Min4Floats => bin_adj!(BinaryOpKind::MinFloat, 4),
            HighpOp::MinNInts => bin_packed!(BinaryOpKind::MinInt),
            HighpOp::MinInt => bin_adj!(BinaryOpKind::MinInt, 1),
            HighpOp::Min2Ints => bin_adj!(BinaryOpKind::MinInt, 2),
            HighpOp::Min3Ints => bin_adj!(BinaryOpKind::MinInt, 3),
            HighpOp::Min4Ints => bin_adj!(BinaryOpKind::MinInt, 4),
            HighpOp::MinNUints => bin_packed!(BinaryOpKind::MinUint),
            HighpOp::MinUint => bin_adj!(BinaryOpKind::MinUint, 1),
            HighpOp::Min2Uints => bin_adj!(BinaryOpKind::MinUint, 2),
            HighpOp::Min3Uints => bin_adj!(BinaryOpKind::MinUint, 3),
            HighpOp::Min4Uints => bin_adj!(BinaryOpKind::MinUint, 4),

            HighpOp::ModNFloats => bin_packed!(BinaryOpKind::ModFloat),
            HighpOp::ModFloat => bin_adj!(BinaryOpKind::ModFloat, 1),
            HighpOp::Mod2Floats => bin_adj!(BinaryOpKind::ModFloat, 2),
            HighpOp::Mod3Floats => bin_adj!(BinaryOpKind::ModFloat, 3),
            HighpOp::Mod4Floats => bin_adj!(BinaryOpKind::ModFloat, 4),

            HighpOp::CmpltImmFloat => bin_imm!(BinaryOpKind::CmpltFloat, 1),
            HighpOp::CmpltNFloats => bin_packed!(BinaryOpKind::CmpltFloat),
            HighpOp::CmpltFloat => bin_adj!(BinaryOpKind::CmpltFloat, 1),
            HighpOp::Cmplt2Floats => bin_adj!(BinaryOpKind::CmpltFloat, 2),
            HighpOp::Cmplt3Floats => bin_adj!(BinaryOpKind::CmpltFloat, 3),
            HighpOp::Cmplt4Floats => bin_adj!(BinaryOpKind::CmpltFloat, 4),
            HighpOp::CmpltImmInt => bin_imm!(BinaryOpKind::CmpltInt, 1),
            HighpOp::CmpltNInts => bin_packed!(BinaryOpKind::CmpltInt),
            HighpOp::CmpltInt => bin_adj!(BinaryOpKind::CmpltInt, 1),
            HighpOp::Cmplt2Ints => bin_adj!(BinaryOpKind::CmpltInt, 2),
            HighpOp::Cmplt3Ints => bin_adj!(BinaryOpKind::CmpltInt, 3),
            HighpOp::Cmplt4Ints => bin_adj!(BinaryOpKind::CmpltInt, 4),
            HighpOp::CmpltImmUint => bin_imm!(BinaryOpKind::CmpltUint, 1),
            HighpOp::CmpltNUints => bin_packed!(BinaryOpKind::CmpltUint),
            HighpOp::CmpltUint => bin_adj!(BinaryOpKind::CmpltUint, 1),
            HighpOp::Cmplt2Uints => bin_adj!(BinaryOpKind::CmpltUint, 2),
            HighpOp::Cmplt3Uints => bin_adj!(BinaryOpKind::CmpltUint, 3),
            HighpOp::Cmplt4Uints => bin_adj!(BinaryOpKind::CmpltUint, 4),

            HighpOp::CmpleImmFloat => bin_imm!(BinaryOpKind::CmpleFloat, 1),
            HighpOp::CmpleNFloats => bin_packed!(BinaryOpKind::CmpleFloat),
            HighpOp::CmpleFloat => bin_adj!(BinaryOpKind::CmpleFloat, 1),
            HighpOp::Cmple2Floats => bin_adj!(BinaryOpKind::CmpleFloat, 2),
            HighpOp::Cmple3Floats => bin_adj!(BinaryOpKind::CmpleFloat, 3),
            HighpOp::Cmple4Floats => bin_adj!(BinaryOpKind::CmpleFloat, 4),
            HighpOp::CmpleImmInt => bin_imm!(BinaryOpKind::CmpleInt, 1),
            HighpOp::CmpleNInts => bin_packed!(BinaryOpKind::CmpleInt),
            HighpOp::CmpleInt => bin_adj!(BinaryOpKind::CmpleInt, 1),
            HighpOp::Cmple2Ints => bin_adj!(BinaryOpKind::CmpleInt, 2),
            HighpOp::Cmple3Ints => bin_adj!(BinaryOpKind::CmpleInt, 3),
            HighpOp::Cmple4Ints => bin_adj!(BinaryOpKind::CmpleInt, 4),
            HighpOp::CmpleImmUint => bin_imm!(BinaryOpKind::CmpleUint, 1),
            HighpOp::CmpleNUints => bin_packed!(BinaryOpKind::CmpleUint),
            HighpOp::CmpleUint => bin_adj!(BinaryOpKind::CmpleUint, 1),
            HighpOp::Cmple2Uints => bin_adj!(BinaryOpKind::CmpleUint, 2),
            HighpOp::Cmple3Uints => bin_adj!(BinaryOpKind::CmpleUint, 3),
            HighpOp::Cmple4Uints => bin_adj!(BinaryOpKind::CmpleUint, 4),

            HighpOp::CmpeqImmFloat => bin_imm!(BinaryOpKind::CmpeqFloat, 1),
            HighpOp::CmpeqNFloats => bin_packed!(BinaryOpKind::CmpeqFloat),
            HighpOp::CmpeqFloat => bin_adj!(BinaryOpKind::CmpeqFloat, 1),
            HighpOp::Cmpeq2Floats => bin_adj!(BinaryOpKind::CmpeqFloat, 2),
            HighpOp::Cmpeq3Floats => bin_adj!(BinaryOpKind::CmpeqFloat, 3),
            HighpOp::Cmpeq4Floats => bin_adj!(BinaryOpKind::CmpeqFloat, 4),
            HighpOp::CmpeqImmInt => bin_imm!(BinaryOpKind::CmpeqInt, 1),
            HighpOp::CmpeqNInts => bin_packed!(BinaryOpKind::CmpeqInt),
            HighpOp::CmpeqInt => bin_adj!(BinaryOpKind::CmpeqInt, 1),
            HighpOp::Cmpeq2Ints => bin_adj!(BinaryOpKind::CmpeqInt, 2),
            HighpOp::Cmpeq3Ints => bin_adj!(BinaryOpKind::CmpeqInt, 3),
            HighpOp::Cmpeq4Ints => bin_adj!(BinaryOpKind::CmpeqInt, 4),

            HighpOp::CmpneImmFloat => bin_imm!(BinaryOpKind::CmpneFloat, 1),
            HighpOp::CmpneNFloats => bin_packed!(BinaryOpKind::CmpneFloat),
            HighpOp::CmpneFloat => bin_adj!(BinaryOpKind::CmpneFloat, 1),
            HighpOp::Cmpne2Floats => bin_adj!(BinaryOpKind::CmpneFloat, 2),
            HighpOp::Cmpne3Floats => bin_adj!(BinaryOpKind::CmpneFloat, 3),
            HighpOp::Cmpne4Floats => bin_adj!(BinaryOpKind::CmpneFloat, 4),
            HighpOp::CmpneImmInt => bin_imm!(BinaryOpKind::CmpneInt, 1),
            HighpOp::CmpneNInts => bin_packed!(BinaryOpKind::CmpneInt),
            HighpOp::CmpneInt => bin_adj!(BinaryOpKind::CmpneInt, 1),
            HighpOp::Cmpne2Ints => bin_adj!(BinaryOpKind::CmpneInt, 2),
            HighpOp::Cmpne3Ints => bin_adj!(BinaryOpKind::CmpneInt, 3),
            HighpOp::Cmpne4Ints => bin_adj!(BinaryOpKind::CmpneInt, 4),

            // ---- SkSL RP VM: ternary ops ----
            HighpOp::SmoothstepNFloats => tern_packed!(TernaryOpKind::SmoothstepFloat),
            HighpOp::MixNFloats => tern_packed!(TernaryOpKind::MixFloat),
            HighpOp::MixFloat => tern_adj!(TernaryOpKind::MixFloat, 1),
            HighpOp::Mix2Floats => tern_adj!(TernaryOpKind::MixFloat, 2),
            HighpOp::Mix3Floats => tern_adj!(TernaryOpKind::MixFloat, 3),
            HighpOp::Mix4Floats => tern_adj!(TernaryOpKind::MixFloat, 4),
            HighpOp::MixNInts => tern_packed!(TernaryOpKind::MixInt),
            HighpOp::MixInt => tern_adj!(TernaryOpKind::MixInt, 1),
            HighpOp::Mix2Ints => tern_adj!(TernaryOpKind::MixInt, 2),
            HighpOp::Mix3Ints => tern_adj!(TernaryOpKind::MixInt, 3),
            HighpOp::Mix4Ints => tern_adj!(TernaryOpKind::MixInt, 4),

            // ---- SkSL RP VM: trace hooks ----
            HighpOp::TraceLine => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCTraceLineCtx);
                HighpStage::TraceLine {
                    mask_ptr_id: need!(reg_ptr(c.trace_mask as *mut c_void, &mut mem)),
                    hook_id: mem.trace_hooks.push(c.trace_hook),
                    line_number: c.line_number,
                }
            }
            HighpOp::TraceEnter => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCTraceFuncCtx);
                HighpStage::TraceEnter {
                    mask_ptr_id: need!(reg_ptr(c.trace_mask as *mut c_void, &mut mem)),
                    hook_id: mem.trace_hooks.push(c.trace_hook),
                    func_idx: c.func_idx,
                }
            }
            HighpOp::TraceExit => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCTraceFuncCtx);
                HighpStage::TraceExit {
                    mask_ptr_id: need!(reg_ptr(c.trace_mask as *mut c_void, &mut mem)),
                    hook_id: mem.trace_hooks.push(c.trace_hook),
                    func_idx: c.func_idx,
                }
            }
            HighpOp::TraceScope => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCTraceScopeCtx);
                HighpStage::TraceScope {
                    mask_ptr_id: need!(reg_ptr(c.trace_mask as *mut c_void, &mut mem)),
                    hook_id: mem.trace_hooks.push(c.trace_hook),
                    delta: c.delta,
                }
            }
            HighpOp::TraceVar => {
                if ctx.is_null() { return; }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCTraceVarCtx);
                let ind = if c.indirect_offset.is_null() {
                    None
                } else {
                    Some(mem.slot_ptrs.push(c.indirect_offset as *mut u8))
                };
                let desc = TraceVarDesc {
                    trace_mask_ptr_id: need!(reg_ptr(c.trace_mask as *mut c_void, &mut mem)),
                    hook_id: mem.trace_hooks.push(c.trace_hook),
                    slot_idx: c.slot_idx,
                    num_slots: c.num_slots,
                    data_ptr_id: need!(reg_ptr(c.data as *mut c_void, &mut mem)),
                    indirect_offset_ptr_id: ind,
                    indirect_limit: c.indirect_limit,
                };
                HighpStage::TraceVar {
                    trace_var_id: mem.trace_vars.push(desc),
                }
            }
        };

        stages.push(stage);
    }
}

#[cfg(test)]
mod scratch_tests {
    use super::*;

    #[test]
    fn highp_scratch_reuses_buffers_reentrantly_and_caps_memory() {
        // 1. Warm up scratch with RuntimeEffect-scale stage & slot_ptr counts (> 512 / > 256).
        let (stages_ptr_1, slots_ptr_1) = {
            let mut g = HighpScratchGuard::take();
            let s = g.get_mut();
            for _ in 0..768 {
                s.stages.push(HighpStage::Clamp01);
            }
            for k in 0..384usize {
                s.mem.slot_ptrs.push(k as *mut u8);
            }
            (
                s.stages.as_slice().as_ptr(),
                s.mem.slot_ptrs.as_slice().as_ptr(),
            )
        };

        // 2. Subsequent span reuses the exact same allocations (zero heap allocs per span!).
        {
            let mut g = HighpScratchGuard::take();
            let s = g.get_mut();
            assert!(s.stages.as_slice().is_empty());
            assert!(s.mem.slot_ptrs.as_slice().is_empty());
            for _ in 0..768 {
                s.stages.push(HighpStage::Clamp01);
            }
            for k in 0..384usize {
                s.mem.slot_ptrs.push(k as *mut u8);
            }
            assert_eq!(s.stages.as_slice().as_ptr(), stages_ptr_1);
            assert_eq!(s.mem.slot_ptrs.as_slice().as_ptr(), slots_ptr_1);

            // 3. Re-entrant nested take while outer guard is held must not panic or alias.
            let mut nested = HighpScratchGuard::take();
            let ns = nested.get_mut();
            ns.stages.push(HighpStage::BlackColor);
            assert_ne!(ns.stages.as_slice().as_ptr(), stages_ptr_1);
        }

        // 4. Oversized spike (> HIGHP_STAGES_MAX_CAP) is trimmed back on drop.
        {
            let mut g = HighpScratchGuard::take();
            let s = g.get_mut();
            for _ in 0..(HIGHP_STAGES_MAX_CAP + 1024) {
                s.stages.push(HighpStage::Clamp01);
            }
            assert!(s.stages.capacity() > HIGHP_STAGES_MAX_CAP);
        }
        {
            let mut g = HighpScratchGuard::take();
            let s = g.get_mut();
            assert!(s.stages.capacity() <= HIGHP_STAGES_MAX_CAP);
        }
    }

    #[test]
    fn compiled_highp_dynamic_patches_and_vm_match_uncompiled() {
        let w = 29usize;
        let h = 3usize;
        let mut dst_comp_a = vec![0x8020_4060u32; w * h];
        let mut dst_comp_b = vec![0xA050_3010u32; w * h];
        let mut dst_ref_a = dst_comp_a.clone();
        let mut dst_ref_b = dst_comp_b.clone();

        let color = RasterOptsHighpCUniformColorCtx {
            r: 0.75,
            g: 0.35,
            b: 0.2,
            a: 0.85,
            rgba: [191, 89, 51, 217],
        };
        let mut cov = 0.4f32;
        let mut dither = 1.0 / 255.0f32;
        let mut dst_ctx = RasterOptsHighpCMemoryCtx {
            pixels: dst_comp_a.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };
        let mut ref_ctx = RasterOptsHighpCMemoryCtx {
            pixels: dst_ref_a.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };

        let prog_comp = [
            RasterOptsHighpStage {
                fn_tag: HighpOp::UniformColor as usize + 1,
                ctx: &color as *const _ as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::Dither as usize + 1,
                ctx: &mut dither as *mut f32 as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::Scale1Float as usize + 1,
                ctx: &mut cov as *mut f32 as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::SrcOverRgba8888 as usize + 1,
                ctx: &mut dst_ctx as *mut _ as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: JUST_RETURN_TAG,
                ctx: ptr::null_mut(),
            },
        ];
        let prog_ref = [
            RasterOptsHighpStage {
                fn_tag: HighpOp::UniformColor as usize + 1,
                ctx: &color as *const _ as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::Dither as usize + 1,
                ctx: &mut dither as *mut f32 as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::Scale1Float as usize + 1,
                ctx: &mut cov as *mut f32 as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: HighpOp::SrcOverRgba8888 as usize + 1,
                ctx: &mut ref_ctx as *mut _ as *mut c_void,
            },
            RasterOptsHighpStage {
                fn_tag: JUST_RETURN_TAG,
                ctx: ptr::null_mut(),
            },
        ];

        let mut tail_c = 0xFFu8;
        let mut tail_r = 0xFFu8;
        let tfns = RasterOptsHighpTraceFns::default();

        unsafe {
            let compiled = skia_rs_raster_opts_highp_compile(
                prog_comp.as_ptr(),
                &mut tail_c,
                &tfns,
            );
            assert!(!compiled.is_null());

            // Span 1
            skia_rs_raster_opts_highp_run_compiled(compiled, 0, 0, w, 2);
            skia_rs_raster_opts_highp_run(0, 0, w, 2, prog_ref.as_ptr(), &mut tail_r, &tfns);
            assert_eq!(dst_comp_a, dst_ref_a);

            // Span 2: mutate dst MemoryCtx, coverage, and dither rate!
            ptr::write(&mut cov, 0.85);
            ptr::write(&mut dither, 1.0 / 63.0);
            ptr::write(&mut dst_ctx.pixels, dst_comp_b.as_mut_ptr() as *mut c_void);
            ptr::write(&mut ref_ctx.pixels, dst_ref_b.as_mut_ptr() as *mut c_void);
            skia_rs_raster_opts_highp_run_compiled(compiled, 2, 1, w - 1, h);
            skia_rs_raster_opts_highp_run(2, 1, w - 1, h, prog_ref.as_ptr(), &mut tail_r, &tfns);
            assert_eq!(dst_comp_b, dst_ref_b);

            skia_rs_raster_opts_highp_destroy(compiled);
        }

        // Now verify pre-compiled SkSL VM bytecode program across multiple spans.
        let mut slot_mem_c = vec![0u8; 16 * SLOT_BYTES];
        let mut slot_mem_r = vec![0u8; 16 * SLOT_BYTES];
        let mut vm_dst_c = vec![0u32; w * 2];
        let mut vm_dst_r = vec![0u32; w * 2];
        let mut vm_ctx_c = RasterOptsHighpCMemoryCtx {
            pixels: vm_dst_c.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };
        let mut vm_ctx_r = RasterOptsHighpCMemoryCtx {
            pixels: vm_dst_r.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };
        let mut vm_tail_c = 0xFFu8;
        let mut vm_tail_r = 0xFFu8;
        let init_c = RasterOptsHighpCInitLaneMasksCtx { tail: &mut vm_tail_c };
        let init_r = RasterOptsHighpCInitLaneMasksCtx { tail: &mut vm_tail_r };
        let splat_ctx = RasterOptsHighpCConstantCtx {
            value: 0.03125f32.to_bits() as i32,
            dst: (4 * SLOT_BYTES) as u32,
        };
        let pack_const = |c: RasterOptsHighpCConstantCtx| -> *mut c_void {
            let mut bits = [0u8; std::mem::size_of::<usize>()];
            unsafe {
                ptr::copy_nonoverlapping(
                    &c as *const _ as *const u8,
                    bits.as_mut_ptr(),
                    std::mem::size_of::<RasterOptsHighpCConstantCtx>(),
                );
            }
            usize::from_ne_bytes(bits) as *mut c_void
        };
        let make_vm_prog = |base: *mut u8,
                            init: *const RasterOptsHighpCInitLaneMasksCtx,
                            dst: *mut RasterOptsHighpCMemoryCtx| {
            [
                RasterOptsHighpStage {
                    fn_tag: HighpOp::SetBasePointer as usize + 1,
                    ctx: base as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::InitLaneMasks as usize + 1,
                    ctx: init as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::StoreDeviceXy01 as usize + 1,
                    ctx: base as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::Splat4Constants as usize + 1,
                    ctx: pack_const(splat_ctx),
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::Mul4Floats as usize + 1,
                    ctx: base as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::LoadSrc as usize + 1,
                    ctx: base as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::Clamp01 as usize + 1,
                    ctx: ptr::null_mut(),
                },
                RasterOptsHighpStage {
                    fn_tag: HighpOp::Store8888 as usize + 1,
                    ctx: dst as *mut c_void,
                },
                RasterOptsHighpStage {
                    fn_tag: JUST_RETURN_TAG,
                    ctx: ptr::null_mut(),
                },
            ]
        };
        let vm_prog_c = make_vm_prog(slot_mem_c.as_mut_ptr(), &init_c, &mut vm_ctx_c);
        let vm_prog_r = make_vm_prog(slot_mem_r.as_mut_ptr(), &init_r, &mut vm_ctx_r);

        unsafe {
            let compiled = skia_rs_raster_opts_highp_compile(
                vm_prog_c.as_ptr(),
                &mut vm_tail_c,
                &tfns,
            );
            assert!(!compiled.is_null());
            skia_rs_raster_opts_highp_run_compiled(compiled, 0, 0, 13, 1);
            skia_rs_raster_opts_highp_run_compiled(compiled, 13, 0, w, 2);
            skia_rs_raster_opts_highp_run(0, 0, 13, 1, vm_prog_r.as_ptr(), &mut vm_tail_r, &tfns);
            skia_rs_raster_opts_highp_run(13, 0, w, 2, vm_prog_r.as_ptr(), &mut vm_tail_r, &tfns);
            assert_eq!(vm_dst_c, vm_dst_r);
            skia_rs_raster_opts_highp_destroy(compiled);
        }
    }
}
