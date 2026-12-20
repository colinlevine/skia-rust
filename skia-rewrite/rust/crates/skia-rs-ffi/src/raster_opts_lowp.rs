//! C++/Rust FFI bindings for `skia-rs-raster-opts-lowp` (`P6A.10a`:
//! complete `lowp` 16-bit fixed-point software `SkRasterPipeline` engine).
//!
//! All `unsafe` raw-pointer decoding of `SkRasterPipelineContexts::*` structs and
//! scanline pixel buffers lives strictly inside this file; the entire stage engine
//! executes inside `#![forbid(unsafe_code)]` `skia-rs-raster-opts-lowp`.

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr;

#[cfg(target_arch = "x86_64")]
use skia_rs_raster_opts_lowp::{
    run_pipeline_avx2, run_pipeline_avx512, run_plan_avx2, run_plan_avx512,
};
#[cfg(target_arch = "aarch64")]
use skia_rs_raster_opts_lowp::{run_pipeline_neon, run_plan_neon};
use skia_rs_raster_opts_lowp::{
    analyze_lowp_plan, has_lowp_op, run_pipeline, run_plan, GatherDesc, LowpMemory, LowpOp,
    LowpPlan, LowpStage, JUST_RETURN_TAG, LOWP_N, NUM_LOWP_OPS,
};

// ============================================================================
// Public FFI structs (all prefixed `RasterOptsLowp*`)
// ============================================================================

/// ABI-compatible mirror of C++ `SkRasterPipelineStage { void (*fn)(); void* ctx; }`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RasterOptsLowpStage {
    pub fn_tag: usize,
    pub ctx: *mut c_void,
}

// ============================================================================
// Internal C++ context mirrors (`src/core/SkRasterPipelineOpContexts.h`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsLowpCMemoryCtx {
    pixels: *mut c_void,
    stride: i32,
}

impl Default for RasterOptsLowpCMemoryCtx {
    fn default() -> Self {
        Self {
            pixels: ptr::null_mut(),
            stride: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct RasterOptsLowpCGatherCtx {
    pixels: *const c_void,
    stride: i32,
    width: f32,
    height: f32,
    weights: [f32; 16],
    round_down_at_integer: bool,
}

impl Default for RasterOptsLowpCGatherCtx {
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
#[allow(dead_code)]
struct RasterOptsLowpCDecalTileCtx {
    mask: [u32; 16],
    limit_x: f32,
    limit_y: f32,
    inclusive_edge_x: f32,
    inclusive_edge_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsLowpCCoordClampCtx {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsLowpCGradientCtx {
    stop_count: usize,
    factors: [*const f32; 4],
    biases: [*const f32; 4],
    ts: *const f32,
}

impl Default for RasterOptsLowpCGradientCtx {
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
struct RasterOptsLowpCEvenlySpaced2StopGradientCtx {
    factor: [f32; 4],
    bias: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct RasterOptsLowpCUniformColorCtx {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    rgba: [u16; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RasterOptsLowpCEmbossCtx {
    mul: RasterOptsLowpCMemoryCtx,
    add: RasterOptsLowpCMemoryCtx,
}

// ============================================================================
// Zero-allocation inline list for common-case pipelines
// ============================================================================

struct SmallList<T: Copy, const CAP: usize> {
    inline: [MaybeUninit<T>; CAP],
    len: usize,
    overflow: Vec<T>,
}

impl<T: Copy, const CAP: usize> SmallList<T, CAP> {
    #[inline(always)]
    fn new() -> Self {
        Self {
            inline: [const { MaybeUninit::uninit() }; CAP],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline(always)]
    fn push(&mut self, val: T) -> usize {
        if self.overflow.is_empty() {
            if self.len < CAP {
                let id = self.len;
                self.inline[id].write(val);
                self.len += 1;
                return id;
            }
            self.overflow.reserve(CAP * 2);
            let slice = unsafe {
                std::slice::from_raw_parts(self.inline.as_ptr() as *const T, self.len)
            };
            self.overflow.extend_from_slice(slice);
        }
        let id = self.overflow.len();
        self.overflow.push(val);
        id
    }

    #[inline(always)]
    fn as_slice(&self) -> &[T] {
        if self.overflow.is_empty() {
            unsafe { std::slice::from_raw_parts(self.inline.as_ptr() as *const T, self.len) }
        } else {
            &self.overflow
        }
    }

    #[inline(always)]
    fn as_mut_slice(&mut self) -> &mut [T] {
        if self.overflow.is_empty() {
            unsafe { std::slice::from_raw_parts_mut(self.inline.as_mut_ptr() as *mut T, self.len) }
        } else {
            &mut self.overflow
        }
    }

    #[inline(always)]
    fn get(&self, idx: usize) -> T {
        if self.overflow.is_empty() {
            debug_assert!(idx < self.len);
            unsafe { self.inline.get_unchecked(idx).assume_init() }
        } else {
            self.overflow[idx]
        }
    }

    #[inline(always)]
    fn set(&mut self, idx: usize, val: T) {
        if self.overflow.is_empty() {
            debug_assert!(idx < self.len);
            unsafe {
                self.inline.get_unchecked_mut(idx).write(val);
            }
        } else {
            self.overflow[idx] = val;
        }
    }
}

// ============================================================================
// Zero-`memcpy` inline fixed-size copy helper for `1..=LOWP_N` chunks & tails
// ============================================================================

const _: () = assert!(LOWP_N == 16);

/// Copy `count` elements (`0..=16`, `ELEM_BYTES` bytes per element) using strictly
/// compile-time constant transfer widths so LLVM emits inline SIMD/scalar loads/stores
/// (`vmovdqu` / `movq` / `movl` / `movw` / `movb`) and never lowers to
/// `call memcpy@GLIBC_2.14` + `vzeroupper`.
#[inline(always)]
unsafe fn copy_inline_16<const ELEM_BYTES: usize>(
    mut src: *const u8,
    mut dst: *mut u8,
    count: usize,
) {
    if count >= LOWP_N {
        ptr::copy_nonoverlapping(src, dst, LOWP_N * ELEM_BYTES);
        return;
    }
    if count & 8 != 0 {
        ptr::copy_nonoverlapping(src, dst, 8 * ELEM_BYTES);
        src = src.add(8 * ELEM_BYTES);
        dst = dst.add(8 * ELEM_BYTES);
    }
    if count & 4 != 0 {
        ptr::copy_nonoverlapping(src, dst, 4 * ELEM_BYTES);
        src = src.add(4 * ELEM_BYTES);
        dst = dst.add(4 * ELEM_BYTES);
    }
    if count & 2 != 0 {
        ptr::copy_nonoverlapping(src, dst, 2 * ELEM_BYTES);
        src = src.add(2 * ELEM_BYTES);
        dst = dst.add(2 * ELEM_BYTES);
    }
    if count & 1 != 0 {
        ptr::copy_nonoverlapping(src, dst, ELEM_BYTES);
    }
}

// ============================================================================
// Raw-pointer `LowpMemory` implementation
// ============================================================================

struct FfiLowpMemory {
    mems: SmallList<RasterOptsLowpCMemoryCtx, 8>,
    gathers: SmallList<RasterOptsLowpCGatherCtx, 4>,
    scratches: SmallList<*mut u16, 8>,
    grads: SmallList<RasterOptsLowpCGradientCtx, 4>,
    tail_ptr: *mut u8,
}

impl FfiLowpMemory {
    #[inline(always)]
    fn new(tail_ptr: *mut u8) -> Self {
        Self {
            mems: SmallList::new(),
            gathers: SmallList::new(),
            scratches: SmallList::new(),
            grads: SmallList::new(),
            tail_ptr,
        }
    }

    #[inline(always)]
    fn mem_ptr_at<T>(&self, mem_id: usize, dx: usize, dy: usize) -> *mut u8 {
        let ctx = self.mems.get(mem_id);
        let elem_offset = (dy as isize)
            .wrapping_mul(ctx.stride as isize)
            .wrapping_add(dx as isize);
        let byte_offset = elem_offset.wrapping_mul(std::mem::size_of::<T>() as isize);
        (ctx.pixels as *mut u8).wrapping_offset(byte_offset)
    }
}

impl LowpMemory for FfiLowpMemory {
    #[inline(always)]
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        let src = self.mem_ptr_at::<u8>(mem_id, dx, dy) as *const u8;
        let mut tmp = [0u8; LOWP_N];
        unsafe {
            copy_inline_16::<1>(src, tmp.as_mut_ptr(), count);
        }
        for i in 0..LOWP_N {
            out[i] = tmp[i] as u16;
        }
    }

    #[inline(always)]
    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u16; LOWP_N]) {
        let dst = self.mem_ptr_at::<u8>(mem_id, dx, dy);
        let mut tmp = [0u8; LOWP_N];
        for i in 0..LOWP_N {
            tmp[i] = vals[i].min(255) as u8;
        }
        unsafe {
            copy_inline_16::<1>(tmp.as_ptr(), dst, count);
        }
    }

    #[inline(always)]
    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        if count < LOWP_N {
            *out = [0; LOWP_N];
        }
        let src = self.mem_ptr_at::<u16>(mem_id, dx, dy) as *const u8;
        unsafe {
            copy_inline_16::<2>(src, out.as_mut_ptr() as *mut u8, count);
        }
    }

    #[inline(always)]
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; LOWP_N],
    ) {
        let dst = self.mem_ptr_at::<u16>(mem_id, dx, dy);
        unsafe {
            copy_inline_16::<2>(vals.as_ptr() as *const u8, dst, count);
        }
    }

    #[inline(always)]
    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; LOWP_N]) {
        if count < LOWP_N {
            *out = [0; LOWP_N];
        }
        let src = self.mem_ptr_at::<u32>(mem_id, dx, dy) as *const u8;
        unsafe {
            copy_inline_16::<4>(src, out.as_mut_ptr() as *mut u8, count);
        }
    }

    #[inline(always)]
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; LOWP_N],
    ) {
        let dst = self.mem_ptr_at::<u32>(mem_id, dx, dy);
        unsafe {
            copy_inline_16::<4>(vals.as_ptr() as *const u8, dst, count);
        }
    }

    #[inline(always)]
    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        let g = self.gathers.get(gather_id);
        GatherDesc {
            stride: g.stride,
            width: g.width,
            height: g.height,
            round_down_at_integer: g.round_down_at_integer,
        }
    }

    #[inline(always)]
    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        let base = self.gathers.get(gather_id).pixels as *const u8;
        unsafe {
            for i in 0..count {
                out[i] = *base.wrapping_add(ix[i] as usize) as u16;
            }
        }
    }

    #[inline(always)]
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        let base = self.gathers.get(gather_id).pixels as *const u16;
        unsafe {
            for i in 0..count {
                out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
            }
        }
    }

    #[inline(always)]
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        let base = self.gathers.get(gather_id).pixels as *const u32;
        unsafe {
            for i in 0..count {
                out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
            }
        }
    }

    #[inline(always)]
    fn gather_u32_row(
        &self,
        gather_id: usize,
        row: i32,
        ax: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        let g = self.gathers.get(gather_id);
        let row_offset = (row as isize).wrapping_mul(g.stride as isize);
        let row_ptr = (g.pixels as *const u32).wrapping_offset(row_offset);
        unsafe {
            for i in 0..count {
                out[i] = ptr::read_unaligned(row_ptr.wrapping_add(ax[i] as usize));
            }
        }
    }

    #[inline(always)]
    fn load_scratch_1(&self, scratch_id: usize, out: &mut [u16; LOWP_N]) {
        let src = self.scratches.get(scratch_id) as *const u8;
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, LOWP_N * 2);
        }
    }

    #[inline(always)]
    fn store_scratch_1(&mut self, scratch_id: usize, vals: &[u16; LOWP_N]) {
        let dst = self.scratches.get(scratch_id) as *mut u8;
        unsafe {
            ptr::copy_nonoverlapping(vals.as_ptr() as *const u8, dst, LOWP_N * 2);
        }
    }

    #[inline(always)]
    fn load_scratch_4(
        &self,
        scratch_id: usize,
        r: &mut [u16; LOWP_N],
        g: &mut [u16; LOWP_N],
        b: &mut [u16; LOWP_N],
        a: &mut [u16; LOWP_N],
    ) {
        let src = self.scratches.get(scratch_id) as *const u8;
        let stride_bytes = LOWP_N * 2;
        unsafe {
            ptr::copy_nonoverlapping(src, r.as_mut_ptr() as *mut u8, stride_bytes);
            ptr::copy_nonoverlapping(
                src.add(stride_bytes),
                g.as_mut_ptr() as *mut u8,
                stride_bytes,
            );
            ptr::copy_nonoverlapping(
                src.add(2 * stride_bytes),
                b.as_mut_ptr() as *mut u8,
                stride_bytes,
            );
            ptr::copy_nonoverlapping(
                src.add(3 * stride_bytes),
                a.as_mut_ptr() as *mut u8,
                stride_bytes,
            );
        }
    }

    #[inline(always)]
    fn store_scratch_4(
        &mut self,
        scratch_id: usize,
        r: &[u16; LOWP_N],
        g: &[u16; LOWP_N],
        b: &[u16; LOWP_N],
        a: &[u16; LOWP_N],
    ) {
        let dst = self.scratches.get(scratch_id) as *mut u8;
        let stride_bytes = LOWP_N * 2;
        unsafe {
            ptr::copy_nonoverlapping(r.as_ptr() as *const u8, dst, stride_bytes);
            ptr::copy_nonoverlapping(
                g.as_ptr() as *const u8,
                dst.add(stride_bytes),
                stride_bytes,
            );
            ptr::copy_nonoverlapping(
                b.as_ptr() as *const u8,
                dst.add(2 * stride_bytes),
                stride_bytes,
            );
            ptr::copy_nonoverlapping(
                a.as_ptr() as *const u8,
                dst.add(3 * stride_bytes),
                stride_bytes,
            );
        }
    }

    #[inline(always)]
    fn gradient_stop_count(&self, grad_id: usize) -> usize {
        self.grads.get(grad_id).stop_count
    }

    #[inline(always)]
    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32 {
        let ts = self.grads.get(grad_id).ts;
        if ts.is_null() {
            return 0.0;
        }
        unsafe { *ts.add(stop) }
    }

    #[inline(always)]
    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]) {
        let g = self.grads.get(grad_id);
        unsafe {
            let f = [
                *g.factors[0].add(idx),
                *g.factors[1].add(idx),
                *g.factors[2].add(idx),
                *g.factors[3].add(idx),
            ];
            let b = [
                *g.biases[0].add(idx),
                *g.biases[1].add(idx),
                *g.biases[2].add(idx),
                *g.biases[3].add(idx),
            ];
            (f, b)
        }
    }

    #[inline(always)]
    fn set_tail(&mut self, tail: u8) {
        if !self.tail_ptr.is_null() {
            unsafe {
                *self.tail_ptr = tail;
            }
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[inline(always)]
    fn rcp_precise(&self, z: &[f32; LOWP_N]) -> [f32; LOWP_N] {
        use std::arch::x86_64::{_mm_loadu_ps, _mm_rcp_ps, _mm_storeu_ps};
        let mut out = [0.0f32; LOWP_N];
        unsafe {
            let mut e_arr = [0.0f32; LOWP_N];
            for chunk in 0..4 {
                let v = _mm_loadu_ps(z.as_ptr().add(chunk * 4));
                let e = _mm_rcp_ps(v);
                _mm_storeu_ps(e_arr.as_mut_ptr().add(chunk * 4), e);
            }
            for i in 0..LOWP_N {
                let e = e_arr[i];
                out[i] = (-z[i]).mul_add(e, 2.0f32) * e;
            }
        }
        out
    }

    #[cfg(target_arch = "aarch64")]
    #[inline(always)]
    fn rcp_precise(&self, z: &[f32; LOWP_N]) -> [f32; LOWP_N] {
        // SAFETY: NEON is mandatory on all AArch64 targets.
        unsafe { skia_rs_raster_opts_lowp::math::rcp_precise_16_neon(z) }
    }
}

// ============================================================================
// Stage list decoder (`RasterOptsLowpStage*` -> safe `LowpStage` slice)
// ============================================================================

#[inline]
unsafe fn read_mem_ctx(
    ctx: *mut c_void,
    mem: &mut FfiLowpMemory,
    mut mem_ptrs: Option<&mut SmallList<*const RasterOptsLowpCMemoryCtx, 8>>,
) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let p = ctx as *const RasterOptsLowpCMemoryCtx;
    let c = ptr::read_unaligned(p);
    let id = mem.mems.push(c);
    if let Some(ref mut ptrs) = mem_ptrs {
        ptrs.push(p);
    }
    Some(id)
}

#[inline]
unsafe fn read_gather_ctx(ctx: *mut c_void, mem: &mut FfiLowpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCGatherCtx);
    Some(mem.gathers.push(c))
}

#[inline]
unsafe fn read_grad_ctx(ctx: *mut c_void, mem: &mut FfiLowpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCGradientCtx);
    Some(mem.grads.push(c))
}

#[inline]
fn register_scratch_ptr(ctx: *mut c_void, mem: &mut FfiLowpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.scratches.push(ctx as *mut u16))
}

// ============================================================================
// Exported C ABI functions
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_lowp_stride() -> usize {
    LOWP_N
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_lowp_num_ops() -> usize {
    NUM_LOWP_OPS
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_lowp_just_return_tag() -> usize {
    JUST_RETURN_TAG
}

#[no_mangle]
pub extern "C" fn skia_rs_raster_opts_lowp_has_op(op_idx: u32) -> bool {
    has_lowp_op(op_idx)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LowpDispatch {
    Scalar,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "x86_64")]
    Avx512,
    #[cfg(target_arch = "aarch64")]
    Neon,
}

#[inline]
fn detect_lowp_dispatch() -> LowpDispatch {
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
        {
            if std::arch::is_x86_feature_detected!("avx512f")
                && std::arch::is_x86_feature_detected!("avx512bw")
                && std::arch::is_x86_feature_detected!("avx512vl")
            {
                return LowpDispatch::Avx512;
            }
            return LowpDispatch::Avx2;
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        return LowpDispatch::Neon;
    }
    #[allow(unreachable_code)]
    LowpDispatch::Scalar
}

/// Pre-compiled `lowp` pipeline handle owned by `SkArenaAlloc` via `SkRasterPipeline::compile()`.
///
/// Decodes stages, analyzes fused superinstruction / 64px strip-mining plans, and detects
/// SIMD ISA ONCE at compile time; per-span calls only refresh the 1–3 dynamic context
/// pointers (`MemoryCtx`, `Scale1Float`, `Lerp1Float`) before jumping straight into the
/// pre-selected kernel.
#[derive(Clone, Copy)]
enum LowpCtxPatch {
    UniformColor(usize, *const RasterOptsLowpCUniformColorCtx),
    UniformColorDst(usize, *const RasterOptsLowpCUniformColorCtx),
    MatrixTranslate(usize, *const [f32; 2]),
    MatrixScaleTranslate(usize, *const [f32; 4]),
    Matrix2x3(usize, *const [f32; 6]),
    MatrixPerspective(usize, *const [f32; 9]),
}

pub struct RasterOptsLowpCompiled {
    stages: SmallList<LowpStage, 16>,
    mem: FfiLowpMemory,
    mem_ptrs: SmallList<*const RasterOptsLowpCMemoryCtx, 8>,
    float_patches: SmallList<(usize, *const f32), 4>,
    ctx_patches: SmallList<LowpCtxPatch, 8>,
    plan: LowpPlan,
    dispatch: LowpDispatch,
}

unsafe fn decode_lowp_program<const CAP: usize>(
    program: *const RasterOptsLowpStage,
    stages: &mut SmallList<LowpStage, CAP>,
    mem: &mut FfiLowpMemory,
    mut mem_ptrs: Option<&mut SmallList<*const RasterOptsLowpCMemoryCtx, 8>>,
    mut float_patches: Option<&mut SmallList<(usize, *const f32), 4>>,
    mut ctx_patches: Option<&mut SmallList<LowpCtxPatch, 8>>,
) -> bool {
    let mut i = 0usize;
    loop {
        let raw = *program.add(i);
        i += 1;

        if raw.fn_tag == JUST_RETURN_TAG || raw.fn_tag == 0 {
            break;
        }
        let op_idx = (raw.fn_tag - 1) as u32;
        let Some(op) = LowpOp::from_u32(op_idx) else {
            return false;
        };
        let ctx = raw.ctx;
        let stage_idx = stages.as_slice().len();

        let stage = match op {
            LowpOp::MoveSrcDst => LowpStage::MoveSrcDst,
            LowpOp::MoveDstSrc => LowpStage::MoveDstSrc,
            LowpOp::SwapSrcDst => LowpStage::SwapSrcDst,
            LowpOp::Clamp01 => LowpStage::Clamp01,
            LowpOp::ClampA01 => LowpStage::ClampA01,
            LowpOp::ClampGamut => LowpStage::ClampGamut,
            LowpOp::Premul => LowpStage::Premul,
            LowpOp::PremulDst => LowpStage::PremulDst,
            LowpOp::ForceOpaque => LowpStage::ForceOpaque,
            LowpOp::ForceOpaqueDst => LowpStage::ForceOpaqueDst,
            LowpOp::SetRgb => {
                if ctx.is_null() {
                    return false;
                }
                LowpStage::SetRgb(ptr::read_unaligned(ctx as *const [f32; 3]))
            }
            LowpOp::SwapRb => LowpStage::SwapRb,
            LowpOp::SwapRbDst => LowpStage::SwapRbDst,
            LowpOp::BlackColor => LowpStage::BlackColor,
            LowpOp::WhiteColor => LowpStage::WhiteColor,
            LowpOp::UniformColor => {
                if ctx.is_null() {
                    return false;
                }
                let cp = ctx as *const RasterOptsLowpCUniformColorCtx;
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::UniformColor(stage_idx, cp));
                }
                let c = ptr::read_unaligned(cp);
                LowpStage::UniformColor(c.rgba)
            }
            LowpOp::UniformColorDst => {
                if ctx.is_null() {
                    return false;
                }
                let cp = ctx as *const RasterOptsLowpCUniformColorCtx;
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::UniformColorDst(stage_idx, cp));
                }
                let c = ptr::read_unaligned(cp);
                LowpStage::UniformColorDst(c.rgba)
            }
            LowpOp::SeedShader => LowpStage::SeedShader,

            LowpOp::LoadA8 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::LoadA8 { mem_id },
                None => return false,
            },
            LowpOp::LoadA8Dst => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::LoadA8Dst { mem_id },
                None => return false,
            },
            LowpOp::StoreA8 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::StoreA8 { mem_id },
                None => return false,
            },
            LowpOp::GatherA8 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::GatherA8 { gather_id },
                None => return false,
            },

            LowpOp::Load565 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load565 { mem_id },
                None => return false,
            },
            LowpOp::Load565Dst => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load565Dst { mem_id },
                None => return false,
            },
            LowpOp::Store565 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Store565 { mem_id },
                None => return false,
            },
            LowpOp::Gather565 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::Gather565 { gather_id },
                None => return false,
            },

            LowpOp::Load4444 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load4444 { mem_id },
                None => return false,
            },
            LowpOp::Load4444Dst => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load4444Dst { mem_id },
                None => return false,
            },
            LowpOp::Store4444 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Store4444 { mem_id },
                None => return false,
            },
            LowpOp::Gather4444 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::Gather4444 { gather_id },
                None => return false,
            },

            LowpOp::Load8888 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load8888 { mem_id },
                None => return false,
            },
            LowpOp::Load8888Dst => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Load8888Dst { mem_id },
                None => return false,
            },
            LowpOp::Store8888 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Store8888 { mem_id },
                None => return false,
            },
            LowpOp::Gather8888 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::Gather8888 { gather_id },
                None => return false,
            },

            LowpOp::LoadRg88 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::LoadRg88 { mem_id },
                None => return false,
            },
            LowpOp::LoadRg88Dst => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::LoadRg88Dst { mem_id },
                None => return false,
            },
            LowpOp::StoreRg88 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::StoreRg88 { mem_id },
                None => return false,
            },
            LowpOp::GatherRg88 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::GatherRg88 { gather_id },
                None => return false,
            },

            LowpOp::StoreR8 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::StoreR8 { mem_id },
                None => return false,
            },

            LowpOp::AlphaToGray => LowpStage::AlphaToGray,
            LowpOp::AlphaToGrayDst => LowpStage::AlphaToGrayDst,
            LowpOp::AlphaToRed => LowpStage::AlphaToRed,
            LowpOp::AlphaToRedDst => LowpStage::AlphaToRedDst,
            LowpOp::Bt709LuminanceOrLumaToAlpha => LowpStage::Bt709LuminanceOrLumaToAlpha,
            LowpOp::Bt709LuminanceOrLumaToRgb => LowpStage::Bt709LuminanceOrLumaToRgb,

            LowpOp::BilerpClamp8888 => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::BilerpClamp8888 { gather_id },
                None => return false,
            },
            LowpOp::BilerpClamp8888UniformY => match read_gather_ctx(ctx, mem) {
                Some(gather_id) => LowpStage::BilerpClamp8888UniformY { gather_id },
                None => return false,
            },

            LowpOp::LoadSrc => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::LoadSrc { scratch_id },
                None => return false,
            },
            LowpOp::StoreSrc => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::StoreSrc { scratch_id },
                None => return false,
            },
            LowpOp::StoreSrcA => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::StoreSrcA { scratch_id },
                None => return false,
            },
            LowpOp::LoadDst => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::LoadDst { scratch_id },
                None => return false,
            },
            LowpOp::StoreDst => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::StoreDst { scratch_id },
                None => return false,
            },

            LowpOp::ScaleU8 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::ScaleU8 { mem_id },
                None => return false,
            },
            LowpOp::Scale565 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Scale565 { mem_id },
                None => return false,
            },
            LowpOp::Scale1Float => {
                if ctx.is_null() {
                    return false;
                }
                let fp = ctx as *const f32;
                if let Some(ref mut patches) = float_patches {
                    patches.push((stage_idx, fp));
                }
                LowpStage::Scale1Float(ptr::read_unaligned(fp))
            }
            LowpOp::ScaleNative => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::ScaleNative { scratch_id },
                None => return false,
            },
            LowpOp::LerpU8 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::LerpU8 { mem_id },
                None => return false,
            },
            LowpOp::Lerp565 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::Lerp565 { mem_id },
                None => return false,
            },
            LowpOp::Lerp1Float => {
                if ctx.is_null() {
                    return false;
                }
                let fp = ctx as *const f32;
                if let Some(ref mut patches) = float_patches {
                    patches.push((stage_idx, fp));
                }
                LowpStage::Lerp1Float(ptr::read_unaligned(fp))
            }
            LowpOp::LerpNative => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::LerpNative { scratch_id },
                None => return false,
            },

            LowpOp::DstATop => LowpStage::DstATop,
            LowpOp::DstIn => LowpStage::DstIn,
            LowpOp::DstOut => LowpStage::DstOut,
            LowpOp::DstOver => LowpStage::DstOver,
            LowpOp::SrcATop => LowpStage::SrcATop,
            LowpOp::SrcIn => LowpStage::SrcIn,
            LowpOp::SrcOut => LowpStage::SrcOut,
            LowpOp::SrcOver => LowpStage::SrcOver,
            LowpOp::Clear => LowpStage::Clear,
            LowpOp::Modulate => LowpStage::Modulate,
            LowpOp::Multiply => LowpStage::Multiply,
            LowpOp::Plus => LowpStage::Plus,
            LowpOp::Screen => LowpStage::Screen,
            LowpOp::Xor => LowpStage::Xor,
            LowpOp::Darken => LowpStage::Darken,
            LowpOp::Difference => LowpStage::Difference,
            LowpOp::Exclusion => LowpStage::Exclusion,
            LowpOp::HardLight => LowpStage::HardLight,
            LowpOp::Lighten => LowpStage::Lighten,
            LowpOp::Overlay => LowpStage::Overlay,

            LowpOp::SrcOverRgba8888 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::SrcOverRgba8888 { mem_id },
                None => return false,
            },

            LowpOp::MatrixTranslate => {
                if ctx.is_null() {
                    return false;
                }
                let mp = ctx as *const [f32; 2];
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::MatrixTranslate(stage_idx, mp));
                }
                LowpStage::MatrixTranslate(ptr::read_unaligned(mp))
            }
            LowpOp::MatrixScaleTranslate => {
                if ctx.is_null() {
                    return false;
                }
                let mp = ctx as *const [f32; 4];
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::MatrixScaleTranslate(stage_idx, mp));
                }
                LowpStage::MatrixScaleTranslate(ptr::read_unaligned(mp))
            }
            LowpOp::Matrix2x3 => {
                if ctx.is_null() {
                    return false;
                }
                let mp = ctx as *const [f32; 6];
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::Matrix2x3(stage_idx, mp));
                }
                LowpStage::Matrix2x3(ptr::read_unaligned(mp))
            }
            LowpOp::MatrixPerspective => {
                if ctx.is_null() {
                    return false;
                }
                let mp = ctx as *const [f32; 9];
                if let Some(ref mut patches) = ctx_patches {
                    patches.push(LowpCtxPatch::MatrixPerspective(stage_idx, mp));
                }
                LowpStage::MatrixPerspective(ptr::read_unaligned(mp))
            }

            LowpOp::DecalX => {
                if ctx.is_null() {
                    return false;
                }
                let d = ptr::read_unaligned(ctx as *const RasterOptsLowpCDecalTileCtx);
                let scratch_id = mem.scratches.push(ctx as *mut u16);
                LowpStage::DecalX {
                    scratch_id,
                    limit_x: d.limit_x,
                }
            }
            LowpOp::DecalY => {
                if ctx.is_null() {
                    return false;
                }
                let d = ptr::read_unaligned(ctx as *const RasterOptsLowpCDecalTileCtx);
                let scratch_id = mem.scratches.push(ctx as *mut u16);
                LowpStage::DecalY {
                    scratch_id,
                    limit_y: d.limit_y,
                }
            }
            LowpOp::DecalXAndY => {
                if ctx.is_null() {
                    return false;
                }
                let d = ptr::read_unaligned(ctx as *const RasterOptsLowpCDecalTileCtx);
                let scratch_id = mem.scratches.push(ctx as *mut u16);
                LowpStage::DecalXAndY {
                    scratch_id,
                    limit_x: d.limit_x,
                    limit_y: d.limit_y,
                }
            }
            LowpOp::CheckDecalMask => match register_scratch_ptr(ctx, mem) {
                Some(scratch_id) => LowpStage::CheckDecalMask { scratch_id },
                None => return false,
            },

            LowpOp::ClampX1 => LowpStage::ClampX1,
            LowpOp::MirrorX1 => LowpStage::MirrorX1,
            LowpOp::RepeatX1 => LowpStage::RepeatX1,
            LowpOp::ClampXAndY => {
                if ctx.is_null() {
                    return false;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCCoordClampCtx);
                LowpStage::ClampXAndY {
                    min_x: c.min_x,
                    min_y: c.min_y,
                    max_x: c.max_x,
                    max_y: c.max_y,
                }
            }

            LowpOp::EvenlySpacedGradient => match read_grad_ctx(ctx, mem) {
                Some(grad_id) => LowpStage::EvenlySpacedGradient { grad_id },
                None => return false,
            },
            LowpOp::Gradient => match read_grad_ctx(ctx, mem) {
                Some(grad_id) => LowpStage::Gradient { grad_id },
                None => return false,
            },
            LowpOp::EvenlySpaced2StopGradient => {
                if ctx.is_null() {
                    return false;
                }
                let c = ptr::read_unaligned(
                    ctx as *const RasterOptsLowpCEvenlySpaced2StopGradientCtx,
                );
                LowpStage::EvenlySpaced2StopGradient {
                    factor: c.factor,
                    bias: c.bias,
                }
            }

            LowpOp::XyToUnitAngle => LowpStage::XyToUnitAngle,
            LowpOp::XyToRadius => LowpStage::XyToRadius,

            LowpOp::Emboss => {
                if ctx.is_null() {
                    return false;
                }
                let e = ctx as *const RasterOptsLowpCEmbossCtx;
                let c = ptr::read_unaligned(e);
                let mul_mem_id = mem.mems.push(c.mul);
                let add_mem_id = mem.mems.push(c.add);
                if let Some(ref mut ptrs) = mem_ptrs {
                    ptrs.push(ptr::addr_of!((*e).mul));
                    ptrs.push(ptr::addr_of!((*e).add));
                }
                LowpStage::Emboss {
                    mul_mem_id,
                    add_mem_id,
                }
            }

            LowpOp::Swizzle => {
                // Upstream: `char swiz[4]; memcpy(swiz, &ctx, sizeof(swiz));`
                let raw_bytes = (ctx as usize).to_ne_bytes();
                LowpStage::Swizzle([raw_bytes[0], raw_bytes[1], raw_bytes[2], raw_bytes[3]])
            }

            LowpOp::DebugX => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugX { mem_id },
                None => return false,
            },
            LowpOp::DebugY => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugY { mem_id },
                None => return false,
            },
            LowpOp::DebugR => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugR { mem_id },
                None => return false,
            },
            LowpOp::DebugG => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugG { mem_id },
                None => return false,
            },
            LowpOp::DebugB => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugB { mem_id },
                None => return false,
            },
            LowpOp::DebugA => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugA { mem_id },
                None => return false,
            },
            LowpOp::DebugR255 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugR255 { mem_id },
                None => return false,
            },
            LowpOp::DebugG255 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugG255 { mem_id },
                None => return false,
            },
            LowpOp::DebugB255 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugB255 { mem_id },
                None => return false,
            },
            LowpOp::DebugA255 => match read_mem_ctx(ctx, mem, mem_ptrs.as_deref_mut()) {
                Some(mem_id) => LowpStage::DebugA255 { mem_id },
                None => return false,
            },
        };

        stages.push(stage);
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_lowp_compile(
    program: *const RasterOptsLowpStage,
    tail_ptr: *mut u8,
) -> *mut RasterOptsLowpCompiled {
    if program.is_null() {
        return ptr::null_mut();
    }
    let mut stages: SmallList<LowpStage, 16> = SmallList::new();
    let mut mem = FfiLowpMemory::new(tail_ptr);
    let mut mem_ptrs: SmallList<*const RasterOptsLowpCMemoryCtx, 8> = SmallList::new();
    let mut float_patches: SmallList<(usize, *const f32), 4> = SmallList::new();
    let mut ctx_patches: SmallList<LowpCtxPatch, 8> = SmallList::new();
    if !decode_lowp_program(
        program,
        &mut stages,
        &mut mem,
        Some(&mut mem_ptrs),
        Some(&mut float_patches),
        Some(&mut ctx_patches),
    ) {
        return ptr::null_mut();
    }
    let plan = analyze_lowp_plan(stages.as_slice());
    let dispatch = detect_lowp_dispatch();
    Box::into_raw(Box::new(RasterOptsLowpCompiled {
        stages,
        mem,
        mem_ptrs,
        float_patches,
        ctx_patches,
        plan,
        dispatch,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_lowp_run_compiled(
    compiled: *mut RasterOptsLowpCompiled,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
) {
    if compiled.is_null() || x0 >= xlimit || y0 >= ylimit {
        return;
    }
    let c = &mut *compiled;
    // Refresh dynamic `MemoryCtx` pointers (e.g. `fDstPtr`, `fMaskPtr`, `fEmbossCtx`).
    for (idx, &p) in c.mem_ptrs.as_slice().iter().enumerate() {
        c.mem.mems.set(idx, ptr::read_unaligned(p));
    }
    // Refresh dynamic scalar floats (`Scale1Float`, `Lerp1Float` — e.g. `fCurrentCoverage`).
    if !c.float_patches.as_slice().is_empty() {
        let stages_mut = c.stages.as_mut_slice();
        for &(stage_idx, p) in c.float_patches.as_slice() {
            let v = ptr::read_unaligned(p);
            match &mut stages_mut[stage_idx] {
                LowpStage::Scale1Float(slot) => *slot = v,
                LowpStage::Lerp1Float(slot) => *slot = v,
                _ => {}
            }
        }
    }
    // Refresh dynamic matrices and uniform colors (e.g. `SkTransformShader`, `drawAtlas`).
    if !c.ctx_patches.as_slice().is_empty() {
        let mut any_mat = false;
        let stages_mut = c.stages.as_mut_slice();
        for &patch in c.ctx_patches.as_slice() {
            match patch {
                LowpCtxPatch::UniformColor(idx, p) => {
                    if let LowpStage::UniformColor(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p).rgba;
                    }
                }
                LowpCtxPatch::UniformColorDst(idx, p) => {
                    if let LowpStage::UniformColorDst(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p).rgba;
                    }
                }
                LowpCtxPatch::MatrixTranslate(idx, p) => {
                    if let LowpStage::MatrixTranslate(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p);
                        any_mat = true;
                    }
                }
                LowpCtxPatch::MatrixScaleTranslate(idx, p) => {
                    if let LowpStage::MatrixScaleTranslate(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p);
                        any_mat = true;
                    }
                }
                LowpCtxPatch::Matrix2x3(idx, p) => {
                    if let LowpStage::Matrix2x3(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p);
                        any_mat = true;
                    }
                }
                LowpCtxPatch::MatrixPerspective(idx, p) => {
                    if let LowpStage::MatrixPerspective(slot) = &mut stages_mut[idx] {
                        *slot = ptr::read_unaligned(p);
                        any_mat = true;
                    }
                }
            }
        }
        if any_mat {
            c.plan.refresh_dynamic_matrix(c.stages.as_slice());
        }
    }
    match c.dispatch {
        #[cfg(target_arch = "x86_64")]
        LowpDispatch::Avx512 => {
            run_plan_avx512(c.plan, x0, y0, xlimit, ylimit, c.stages.as_slice(), &mut c.mem);
        }
        #[cfg(target_arch = "x86_64")]
        LowpDispatch::Avx2 => {
            run_plan_avx2(c.plan, x0, y0, xlimit, ylimit, c.stages.as_slice(), &mut c.mem);
        }
        #[cfg(target_arch = "aarch64")]
        LowpDispatch::Neon => {
            run_plan_neon(c.plan, x0, y0, xlimit, ylimit, c.stages.as_slice(), &mut c.mem);
        }
        LowpDispatch::Scalar => {
            run_plan(c.plan, x0, y0, xlimit, ylimit, c.stages.as_slice(), &mut c.mem);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_lowp_destroy(compiled: *mut RasterOptsLowpCompiled) {
    if !compiled.is_null() {
        drop(Box::from_raw(compiled));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_raster_opts_lowp_run(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    program: *const RasterOptsLowpStage,
    tail_ptr: *mut u8,
) {
    if x0 >= xlimit || y0 >= ylimit || program.is_null() {
        return;
    }

    let mut stages: SmallList<LowpStage, 32> = SmallList::new();
    let mut mem = FfiLowpMemory::new(tail_ptr);
    if !decode_lowp_program(program, &mut stages, &mut mem, None, None, None) {
        return;
    }

    match detect_lowp_dispatch() {
        #[cfg(target_arch = "x86_64")]
        LowpDispatch::Avx512 => {
            run_pipeline_avx512(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
        }
        #[cfg(target_arch = "x86_64")]
        LowpDispatch::Avx2 => {
            run_pipeline_avx2(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
        }
        #[cfg(target_arch = "aarch64")]
        LowpDispatch::Neon => {
            run_pipeline_neon(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
        }
        LowpDispatch::Scalar => {
            run_pipeline(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
        }
    }
}

#[cfg(test)]
mod compiled_lowp_tests {
    use super::*;
    #[cfg(target_arch = "x86_64")]
    use skia_rs_raster_opts_lowp::memory::SafeGradient;
    #[cfg(target_arch = "x86_64")]
    use skia_rs_raster_opts_lowp::{analyze_lowp_plan, run_chunk, LowpRegs, SliceMemory};

    #[test]
    fn compiled_lowp_dynamic_patches_and_fused_paths_match_uncompiled() {
        let w = 133usize;
        let h = 4usize;

        let tex_data: Vec<u32> = (0..16 * 16)
            .map(|i| {
                let r = ((i * 23 + 5) & 0xFF) as u32;
                let g = ((i * 41 + 17) & 0xFF) as u32;
                let b = ((i * 59 + 31) & 0xFF) as u32;
                let a = (140 + ((i * 13) & 0x73)) as u32;
                r.min(a) | (g.min(a) << 8) | (b.min(a) << 16) | (a << 24)
            })
            .collect();
        let gather = RasterOptsLowpCGatherCtx {
            pixels: tex_data.as_ptr() as *const c_void,
            stride: 16,
            width: 16.0,
            height: 16.0,
            weights: [0.0; 16],
            round_down_at_integer: false,
        };
        let mat = [0.17f32, 0.23, -0.35, 0.15];

        let mut dst_comp_a = vec![0xA030_5070u32; w * h];
        let mut dst_comp_b = vec![0xB010_2040u32; w * h];
        let mut dst_ref_a = dst_comp_a.clone();
        let mut dst_ref_b = dst_comp_b.clone();

        let mut cov = 0.35f32;
        let mut dst_ctx = RasterOptsLowpCMemoryCtx {
            pixels: dst_comp_a.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };
        let mut ref_ctx = RasterOptsLowpCMemoryCtx {
            pixels: dst_ref_a.as_mut_ptr() as *mut c_void,
            stride: w as i32,
        };

        let make_prog = |g: &RasterOptsLowpCGatherCtx,
                         m: &[f32; 4],
                         c: *mut f32,
                         d: *mut RasterOptsLowpCMemoryCtx| {
            [
                RasterOptsLowpStage {
                    fn_tag: LowpOp::SeedShader as usize + 1,
                    ctx: ptr::null_mut(),
                },
                RasterOptsLowpStage {
                    fn_tag: LowpOp::MatrixScaleTranslate as usize + 1,
                    ctx: m.as_ptr() as *mut c_void,
                },
                RasterOptsLowpStage {
                    fn_tag: LowpOp::BilerpClamp8888UniformY as usize + 1,
                    ctx: g as *const _ as *mut c_void,
                },
                RasterOptsLowpStage {
                    fn_tag: LowpOp::Clamp01 as usize + 1,
                    ctx: ptr::null_mut(),
                },
                RasterOptsLowpStage {
                    fn_tag: LowpOp::Scale1Float as usize + 1,
                    ctx: c as *mut c_void,
                },
                RasterOptsLowpStage {
                    fn_tag: LowpOp::SrcOverRgba8888 as usize + 1,
                    ctx: d as *mut c_void,
                },
                RasterOptsLowpStage {
                    fn_tag: JUST_RETURN_TAG,
                    ctx: ptr::null_mut(),
                },
            ]
        };

        let prog_comp = make_prog(&gather, &mat, &mut cov, &mut dst_ctx);
        let prog_ref = make_prog(&gather, &mat, &mut cov, &mut ref_ctx);

        let mut tail_c = 0xFFu8;
        let mut tail_r = 0xFFu8;

        unsafe {
            let compiled = skia_rs_raster_opts_lowp_compile(prog_comp.as_ptr(), &mut tail_c);
            assert!(!compiled.is_null());

            // Span 1: buffer A, cov = 0.35
            skia_rs_raster_opts_lowp_run_compiled(compiled, 0, 0, w, 2);
            skia_rs_raster_opts_lowp_run(0, 0, w, 2, prog_ref.as_ptr(), &mut tail_r);
            assert_eq!(dst_comp_a, dst_ref_a);

            // Span 2: mutate BOTH coverage AND destination MemoryCtx pointer!
            ptr::write(&mut cov, 0.875);
            ptr::write(&mut dst_ctx.pixels, dst_comp_b.as_mut_ptr() as *mut c_void);
            ptr::write(&mut ref_ctx.pixels, dst_ref_b.as_mut_ptr() as *mut c_void);
            skia_rs_raster_opts_lowp_run_compiled(compiled, 3, 1, w - 2, h);
            skia_rs_raster_opts_lowp_run(3, 1, w - 2, h, prog_ref.as_ptr(), &mut tail_r);
            assert_eq!(dst_comp_b, dst_ref_b);

            skia_rs_raster_opts_lowp_destroy(compiled);
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn avx2_and_avx512_lowp_fused_and_strip_mined_bit_exact_against_scalar() {
        if !(std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma"))
        {
            return;
        }
        let w = 139usize;
        let h = 3usize;
        let mut base = SliceMemory::new();
        let tex_data: Vec<u32> = (0..16 * 16)
            .map(|i| {
                let r = ((i * 29 + 11) & 0xFF) as u32;
                let g = ((i * 47 + 23) & 0xFF) as u32;
                let b = ((i * 61 + 37) & 0xFF) as u32;
                let a = (128 + ((i * 17) & 0x7F)) as u32;
                r.min(a) | (g.min(a) << 8) | (b.min(a) << 16) | (a << 24)
            })
            .collect();
        let tex = base.add_gather_u32(
            GatherDesc {
                stride: 16,
                width: 16.0,
                height: 16.0,
                round_down_at_integer: false,
            },
            tex_data,
        );
        let dst_id = base.add_u32(vec![0x9040_2010u32; w * h], w);
        let out_id = base.add_u32(vec![0x1122_3344u32; w * h], w);
        let mask_id = base.add_u8((0..w * h).map(|i| ((i * 31) & 0xFF) as u8).collect(), w);
        let grad_id = base.add_gradient(SafeGradient {
            stop_count: 3,
            factors: [
                vec![0.4, -0.3, 0.2],
                vec![-0.2, 0.5, 0.1],
                vec![0.3, 0.1, -0.2],
                vec![0.1, -0.1, 0.2],
            ],
            biases: [
                vec![0.2, 0.5, 0.1],
                vec![0.4, 0.1, 0.3],
                vec![0.1, 0.2, 0.5],
                vec![0.7, 0.8, 0.6],
            ],
            ts: vec![0.0, 0.4, 1.0],
        });

        let cases: Vec<(&str, Vec<LowpStage>, usize)> = vec![
            (
                "fused_bilerp_uniform_y",
                vec![
                    LowpStage::SeedShader,
                    LowpStage::MatrixScaleTranslate([0.13, 0.21, -0.5, 0.2]),
                    LowpStage::BilerpClamp8888UniformY { gather_id: tex },
                    LowpStage::ScaleU8 { mem_id: mask_id },
                    LowpStage::SrcOverRgba8888 { mem_id: dst_id },
                ],
                dst_id,
            ),
            (
                "fused_bilerp_affine_loaddst_srcover",
                vec![
                    LowpStage::SeedShader,
                    LowpStage::Matrix2x3([0.11, -0.04, 1.0, 0.03, 0.17, -0.2]),
                    LowpStage::BilerpClamp8888 { gather_id: tex },
                    LowpStage::SwapRb,
                    LowpStage::Scale1Float(0.71),
                    LowpStage::Load8888Dst { mem_id: dst_id },
                    LowpStage::SrcOver,
                    LowpStage::Store8888 { mem_id: out_id },
                ],
                out_id,
            ),
            (
                "fused_radial_grad",
                vec![
                    LowpStage::SeedShader,
                    LowpStage::MatrixScaleTranslate([0.02, 0.03, -0.8, -0.4]),
                    LowpStage::XyToRadius,
                    LowpStage::RepeatX1,
                    LowpStage::EvenlySpacedGradient { grad_id },
                    LowpStage::SrcOverRgba8888 { mem_id: dst_id },
                ],
                dst_id,
            ),
            (
                "fused_sweep_2stop",
                vec![
                    LowpStage::SeedShader,
                    LowpStage::Matrix2x3([0.02, -0.01, -1.5, 0.01, 0.03, -0.7]),
                    LowpStage::XyToUnitAngle,
                    LowpStage::ClampX1,
                    LowpStage::EvenlySpaced2StopGradient {
                        factor: [0.3, -0.2, 0.4, 0.2],
                        bias: [0.2, 0.5, 0.1, 0.7],
                    },
                    LowpStage::Store8888 { mem_id: out_id },
                ],
                out_id,
            ),
            (
                "strip4_general_multistage",
                vec![
                    LowpStage::SeedShader,
                    LowpStage::MatrixScaleTranslate([0.11, 0.19, 0.3, 0.1]),
                    LowpStage::BilerpClamp8888 { gather_id: tex },
                    LowpStage::Load8888Dst { mem_id: dst_id },
                    LowpStage::Screen,
                    LowpStage::Store8888 { mem_id: out_id },
                ],
                out_id,
            ),
        ];

        let has_512 = std::arch::is_x86_feature_detected!("avx512f")
            && std::arch::is_x86_feature_detected!("avx512bw")
            && std::arch::is_x86_feature_detected!("avx512vl");

        for (name, stages, check_id) in &cases {
            let plan = analyze_lowp_plan(stages);
            for width in [1usize, 15, 16, 17, 32, 64, 65, 139] {
                let mut m_ref = base.clone();
                for dy in 0..h {
                    let mut dx = 0;
                    while dx < width {
                        let count = (width - dx).min(LOWP_N);
                        let mut regs = LowpRegs::default();
                        run_chunk(dx, dy, count, stages, &mut m_ref, &mut regs);
                        dx += count;
                    }
                }
                let mut m_avx2 = base.clone();
                unsafe {
                    run_plan_avx2(plan, 0, 0, width, h, stages, &mut m_avx2);
                }
                assert_eq!(
                    m_avx2.buf_u32(*check_id),
                    m_ref.buf_u32(*check_id),
                    "AVX2 mismatch on {name} width={width}"
                );
                if has_512 {
                    let mut m_512 = base.clone();
                    unsafe {
                        run_plan_avx512(plan, 0, 0, width, h, stages, &mut m_512);
                    }
                    assert_eq!(
                        m_512.buf_u32(*check_id),
                        m_ref.buf_u32(*check_id),
                        "AVX-512 mismatch on {name} width={width}"
                    );
                }
            }
        }
    }
}
