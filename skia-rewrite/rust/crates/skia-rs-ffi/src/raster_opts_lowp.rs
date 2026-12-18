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
use skia_rs_raster_opts_lowp::run_pipeline_avx2;
use skia_rs_raster_opts_lowp::{
    has_lowp_op, run_pipeline, GatherDesc, LowpMemory, LowpOp, LowpStage, JUST_RETURN_TAG, LOWP_N,
    NUM_LOWP_OPS,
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
    fn get(&self, idx: usize) -> T {
        if self.overflow.is_empty() {
            debug_assert!(idx < self.len);
            unsafe { self.inline.get_unchecked(idx).assume_init() }
        } else {
            self.overflow[idx]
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
}

// ============================================================================
// Stage list decoder (`RasterOptsLowpStage*` -> safe `LowpStage` slice)
// ============================================================================

#[inline]
unsafe fn read_mem_ctx(ctx: *mut c_void, mem: &mut FfiLowpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCMemoryCtx);
    Some(mem.mems.push(c))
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

    let mut i = 0usize;
    loop {
        let raw = *program.add(i);
        i += 1;

        if raw.fn_tag == JUST_RETURN_TAG || raw.fn_tag == 0 {
            break;
        }
        let op_idx = (raw.fn_tag - 1) as u32;
        let Some(op) = LowpOp::from_u32(op_idx) else {
            return;
        };
        let ctx = raw.ctx;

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
                    return;
                }
                LowpStage::SetRgb(ptr::read_unaligned(ctx as *const [f32; 3]))
            }
            LowpOp::SwapRb => LowpStage::SwapRb,
            LowpOp::SwapRbDst => LowpStage::SwapRbDst,
            LowpOp::BlackColor => LowpStage::BlackColor,
            LowpOp::WhiteColor => LowpStage::WhiteColor,
            LowpOp::UniformColor => {
                if ctx.is_null() {
                    return;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCUniformColorCtx);
                LowpStage::UniformColor(c.rgba)
            }
            LowpOp::UniformColorDst => {
                if ctx.is_null() {
                    return;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCUniformColorCtx);
                LowpStage::UniformColorDst(c.rgba)
            }
            LowpOp::SeedShader => LowpStage::SeedShader,

            LowpOp::LoadA8 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::LoadA8 { mem_id },
                None => return,
            },
            LowpOp::LoadA8Dst => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::LoadA8Dst { mem_id },
                None => return,
            },
            LowpOp::StoreA8 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::StoreA8 { mem_id },
                None => return,
            },
            LowpOp::GatherA8 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::GatherA8 { gather_id },
                None => return,
            },

            LowpOp::Load565 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load565 { mem_id },
                None => return,
            },
            LowpOp::Load565Dst => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load565Dst { mem_id },
                None => return,
            },
            LowpOp::Store565 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Store565 { mem_id },
                None => return,
            },
            LowpOp::Gather565 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::Gather565 { gather_id },
                None => return,
            },

            LowpOp::Load4444 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load4444 { mem_id },
                None => return,
            },
            LowpOp::Load4444Dst => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load4444Dst { mem_id },
                None => return,
            },
            LowpOp::Store4444 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Store4444 { mem_id },
                None => return,
            },
            LowpOp::Gather4444 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::Gather4444 { gather_id },
                None => return,
            },

            LowpOp::Load8888 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load8888 { mem_id },
                None => return,
            },
            LowpOp::Load8888Dst => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Load8888Dst { mem_id },
                None => return,
            },
            LowpOp::Store8888 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Store8888 { mem_id },
                None => return,
            },
            LowpOp::Gather8888 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::Gather8888 { gather_id },
                None => return,
            },

            LowpOp::LoadRg88 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::LoadRg88 { mem_id },
                None => return,
            },
            LowpOp::LoadRg88Dst => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::LoadRg88Dst { mem_id },
                None => return,
            },
            LowpOp::StoreRg88 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::StoreRg88 { mem_id },
                None => return,
            },
            LowpOp::GatherRg88 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::GatherRg88 { gather_id },
                None => return,
            },

            LowpOp::StoreR8 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::StoreR8 { mem_id },
                None => return,
            },

            LowpOp::AlphaToGray => LowpStage::AlphaToGray,
            LowpOp::AlphaToGrayDst => LowpStage::AlphaToGrayDst,
            LowpOp::AlphaToRed => LowpStage::AlphaToRed,
            LowpOp::AlphaToRedDst => LowpStage::AlphaToRedDst,
            LowpOp::Bt709LuminanceOrLumaToAlpha => LowpStage::Bt709LuminanceOrLumaToAlpha,
            LowpOp::Bt709LuminanceOrLumaToRgb => LowpStage::Bt709LuminanceOrLumaToRgb,

            LowpOp::BilerpClamp8888 => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::BilerpClamp8888 { gather_id },
                None => return,
            },
            LowpOp::BilerpClamp8888UniformY => match read_gather_ctx(ctx, &mut mem) {
                Some(gather_id) => LowpStage::BilerpClamp8888UniformY { gather_id },
                None => return,
            },

            LowpOp::LoadSrc => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::LoadSrc { scratch_id },
                None => return,
            },
            LowpOp::StoreSrc => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::StoreSrc { scratch_id },
                None => return,
            },
            LowpOp::StoreSrcA => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::StoreSrcA { scratch_id },
                None => return,
            },
            LowpOp::LoadDst => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::LoadDst { scratch_id },
                None => return,
            },
            LowpOp::StoreDst => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::StoreDst { scratch_id },
                None => return,
            },

            LowpOp::ScaleU8 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::ScaleU8 { mem_id },
                None => return,
            },
            LowpOp::Scale565 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Scale565 { mem_id },
                None => return,
            },
            LowpOp::Scale1Float => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::Scale1Float(ptr::read_unaligned(ctx as *const f32))
            }
            LowpOp::ScaleNative => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::ScaleNative { scratch_id },
                None => return,
            },
            LowpOp::LerpU8 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::LerpU8 { mem_id },
                None => return,
            },
            LowpOp::Lerp565 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::Lerp565 { mem_id },
                None => return,
            },
            LowpOp::Lerp1Float => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::Lerp1Float(ptr::read_unaligned(ctx as *const f32))
            }
            LowpOp::LerpNative => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::LerpNative { scratch_id },
                None => return,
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

            LowpOp::SrcOverRgba8888 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::SrcOverRgba8888 { mem_id },
                None => return,
            },

            LowpOp::MatrixTranslate => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::MatrixTranslate(ptr::read_unaligned(ctx as *const [f32; 2]))
            }
            LowpOp::MatrixScaleTranslate => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::MatrixScaleTranslate(ptr::read_unaligned(ctx as *const [f32; 4]))
            }
            LowpOp::Matrix2x3 => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::Matrix2x3(ptr::read_unaligned(ctx as *const [f32; 6]))
            }
            LowpOp::MatrixPerspective => {
                if ctx.is_null() {
                    return;
                }
                LowpStage::MatrixPerspective(ptr::read_unaligned(ctx as *const [f32; 9]))
            }

            LowpOp::DecalX => {
                if ctx.is_null() {
                    return;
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
                    return;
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
                    return;
                }
                let d = ptr::read_unaligned(ctx as *const RasterOptsLowpCDecalTileCtx);
                let scratch_id = mem.scratches.push(ctx as *mut u16);
                LowpStage::DecalXAndY {
                    scratch_id,
                    limit_x: d.limit_x,
                    limit_y: d.limit_y,
                }
            }
            LowpOp::CheckDecalMask => match register_scratch_ptr(ctx, &mut mem) {
                Some(scratch_id) => LowpStage::CheckDecalMask { scratch_id },
                None => return,
            },

            LowpOp::ClampX1 => LowpStage::ClampX1,
            LowpOp::MirrorX1 => LowpStage::MirrorX1,
            LowpOp::RepeatX1 => LowpStage::RepeatX1,
            LowpOp::ClampXAndY => {
                if ctx.is_null() {
                    return;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCCoordClampCtx);
                LowpStage::ClampXAndY {
                    min_x: c.min_x,
                    min_y: c.min_y,
                    max_x: c.max_x,
                    max_y: c.max_y,
                }
            }

            LowpOp::EvenlySpacedGradient => match read_grad_ctx(ctx, &mut mem) {
                Some(grad_id) => LowpStage::EvenlySpacedGradient { grad_id },
                None => return,
            },
            LowpOp::Gradient => match read_grad_ctx(ctx, &mut mem) {
                Some(grad_id) => LowpStage::Gradient { grad_id },
                None => return,
            },
            LowpOp::EvenlySpaced2StopGradient => {
                if ctx.is_null() {
                    return;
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
                    return;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsLowpCEmbossCtx);
                let mul_mem_id = mem.mems.push(c.mul);
                let add_mem_id = mem.mems.push(c.add);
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

            LowpOp::DebugX => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugX { mem_id },
                None => return,
            },
            LowpOp::DebugY => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugY { mem_id },
                None => return,
            },
            LowpOp::DebugR => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugR { mem_id },
                None => return,
            },
            LowpOp::DebugG => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugG { mem_id },
                None => return,
            },
            LowpOp::DebugB => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugB { mem_id },
                None => return,
            },
            LowpOp::DebugA => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugA { mem_id },
                None => return,
            },
            LowpOp::DebugR255 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugR255 { mem_id },
                None => return,
            },
            LowpOp::DebugG255 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugG255 { mem_id },
                None => return,
            },
            LowpOp::DebugB255 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugB255 { mem_id },
                None => return,
            },
            LowpOp::DebugA255 => match read_mem_ctx(ctx, &mut mem) {
                Some(mem_id) => LowpStage::DebugA255 { mem_id },
                None => return,
            },
        };

        stages.push(stage);
    }

    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
        {
            run_pipeline_avx2(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
            return;
        }
    }
    run_pipeline(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
}
