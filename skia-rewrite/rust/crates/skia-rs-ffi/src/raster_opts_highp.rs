//! C++/Rust FFI bindings for `skia-rs-raster-opts-highp` (`P6A.10b`:
//! complete `highp` 32-bit `f32` software `SkRasterPipeline` engine + SkRP bytecode VM).
//!
//! All `unsafe` raw-pointer decoding of `SkRasterPipelineContexts::*` structs, scanline
//! pixel buffers, C callbacks, and x86 SSE reciprocal intrinsics lives strictly inside
//! this file; the entire stage engine and SkRP VM execute inside `#![forbid(unsafe_code)]`
//! `skia-rs-raster-opts-highp`.

use std::ffi::c_void;
use std::ptr;

use skia_rs_raster_opts_highp::{
    has_highp_op, run_pipeline, BinaryOpKind, GatherDesc, HighpMemory, HighpOp, HighpStage,
    IndirectDesc, MipmapField, PerlinNoiseParams, SamplerField, ShuffleDesc, SwizzleCopyDesc,
    TernaryOpKind, TileParams, TraceVarDesc, TransferFn, UnaryOpKind, HIGHP_N, JUST_RETURN_TAG,
    NUM_HIGHP_OPS,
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
// Zero-allocation inline list for common-case pipelines
// ============================================================================

struct SmallList<T: Copy, const CAP: usize> {
    inline: [T; CAP],
    len: usize,
    overflow: Vec<T>,
}

impl<T: Copy, const CAP: usize> SmallList<T, CAP> {
    #[inline]
    fn new(default_val: T) -> Self {
        Self {
            inline: [default_val; CAP],
            len: 0,
            overflow: Vec::new(),
        }
    }

    #[inline]
    fn push(&mut self, val: T) -> usize {
        if self.overflow.is_empty() {
            if self.len < CAP {
                let id = self.len;
                self.inline[id] = val;
                self.len += 1;
                return id;
            }
            self.overflow.reserve(CAP * 2);
            self.overflow.extend_from_slice(&self.inline[..self.len]);
        }
        let id = self.overflow.len();
        self.overflow.push(val);
        id
    }

    #[inline]
    fn as_slice(&self) -> &[T] {
        if self.overflow.is_empty() {
            &self.inline[..self.len]
        } else {
            &self.overflow
        }
    }

    #[inline]
    fn get(&self, idx: usize) -> T {
        if self.overflow.is_empty() {
            self.inline[idx]
        } else {
            self.overflow[idx]
        }
    }
}

// ============================================================================
// Raw-pointer `HighpMemory` implementation (with x86_64 ml3 rcp/rsqrt parity)
// ============================================================================

struct FfiHighpMemory {
    mems: SmallList<RasterOptsHighpCMemoryCtx, 8>,
    gathers: SmallList<RasterOptsHighpCGatherCtx, 4>,
    grads: SmallList<RasterOptsHighpCGradientCtx, 4>,
    grads2: SmallList<([f32; 4], [f32; 4]), 2>,
    tables: SmallList<RasterOptsHighpCTablesCtx, 2>,
    perlins: SmallList<RasterOptsHighpCPerlinNoiseCtx, 2>,
    samplers: SmallList<*mut RasterOptsHighpCSamplerCtx, 2>,
    mipmaps: SmallList<*mut RasterOptsHighpCMipmapCtx, 2>,
    decals: SmallList<(f32, f32, f32, f32), 2>,
    matrices: SmallList<[f32; 20], 4>,
    tfs: SmallList<TransferFn, 4>,
    callbacks: SmallList<*mut RasterOptsHighpCCallbackCtx, 2>,
    slot_ptrs: SmallList<*mut u8, 32>,
    shuffles: SmallList<ShuffleDesc, 4>,
    swizzle_copies: SmallList<SwizzleCopyDesc, 4>,
    indirects: SmallList<IndirectDesc, 4>,
    trace_vars: SmallList<TraceVarDesc, 4>,
    tail_ptrs: SmallList<*mut u8, 4>,
    trace_hooks: SmallList<*mut c_void, 2>,
    tail_ptr: *mut u8,
    trace_fns: RasterOptsHighpTraceFns,
}

impl FfiHighpMemory {
    #[inline]
    fn new(tail_ptr: *mut u8, trace_fns: RasterOptsHighpTraceFns) -> Self {
        Self {
            mems: SmallList::new(RasterOptsHighpCMemoryCtx::default()),
            gathers: SmallList::new(RasterOptsHighpCGatherCtx::default()),
            grads: SmallList::new(RasterOptsHighpCGradientCtx::default()),
            grads2: SmallList::new(([0.0; 4], [0.0; 4])),
            tables: SmallList::new(RasterOptsHighpCTablesCtx::default()),
            perlins: SmallList::new(RasterOptsHighpCPerlinNoiseCtx::default()),
            samplers: SmallList::new(ptr::null_mut()),
            mipmaps: SmallList::new(ptr::null_mut()),
            decals: SmallList::new((0.0, 0.0, 0.0, 0.0)),
            matrices: SmallList::new([0.0; 20]),
            tfs: SmallList::new(TransferFn::default()),
            callbacks: SmallList::new(ptr::null_mut()),
            slot_ptrs: SmallList::new(ptr::null_mut()),
            shuffles: SmallList::new(ShuffleDesc::default()),
            swizzle_copies: SmallList::new(SwizzleCopyDesc::default()),
            indirects: SmallList::new(IndirectDesc::default()),
            trace_vars: SmallList::new(TraceVarDesc::default()),
            tail_ptrs: SmallList::new(ptr::null_mut()),
            trace_hooks: SmallList::new(ptr::null_mut()),
            tail_ptr,
            trace_fns,
        }
    }

    #[inline(always)]
    fn mem_ptr_at(&self, mem_id: usize, dx: usize, dy: usize, bpp: usize) -> *mut u8 {
        let ctx = self.mems.get(mem_id);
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

impl HighpMemory for FfiHighpMemory {
    // ---- Hardware x86_64 ml3-exact rcp_fast / rcp_precise / rsqrt ----

    #[inline(always)]
    fn rcp_fast(&self, v: f32) -> f32 {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::{_mm_cvtss_f32, _mm_rcp_ss, _mm_set_ss};
            _mm_cvtss_f32(_mm_rcp_ss(_mm_set_ss(v)))
        }
        #[cfg(not(target_arch = "x86_64"))]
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
        #[cfg(not(target_arch = "x86_64"))]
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
        #[cfg(not(target_arch = "x86_64"))]
        {
            1.0 / v.sqrt()
        }
    }

    // ---- Contiguous pixel buffer loads & stores ----

    #[inline(always)]
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u8; HIGHP_N]) {
        if count < HIGHP_N {
            *out = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 1);
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr(), count);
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
        unsafe {
            ptr::copy_nonoverlapping(vals.as_ptr(), dst, count);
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
        if count < HIGHP_N {
            *out = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 2);
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, count * 2);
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
        unsafe {
            ptr::copy_nonoverlapping(vals.as_ptr() as *const u8, dst, count * 2);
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
        if count < HIGHP_N {
            *out = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 4);
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, count * 4);
        }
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
        unsafe {
            ptr::copy_nonoverlapping(vals.as_ptr() as *const u8, dst, count * 4);
        }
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
        if count < HIGHP_N {
            *out = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 8);
        unsafe {
            ptr::copy_nonoverlapping(src, out.as_mut_ptr() as *mut u8, count * 8);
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
        if count < HIGHP_N {
            *r = [0; HIGHP_N];
            *g = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 4) as *const u16;
        unsafe {
            for i in 0..count {
                r[i] = ptr::read_unaligned(src.add(2 * i));
                g[i] = ptr::read_unaligned(src.add(2 * i + 1));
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
            for i in 0..count {
                ptr::write_unaligned(dst.add(2 * i), r[i]);
                ptr::write_unaligned(dst.add(2 * i + 1), g[i]);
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
        if count < HIGHP_N {
            *r = [0; HIGHP_N];
            *g = [0; HIGHP_N];
            *b = [0; HIGHP_N];
            *a = [0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 8) as *const u16;
        unsafe {
            for i in 0..count {
                r[i] = ptr::read_unaligned(src.add(4 * i));
                g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                a[i] = ptr::read_unaligned(src.add(4 * i + 3));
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
            for i in 0..count {
                ptr::write_unaligned(dst.add(4 * i), r[i]);
                ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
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
        if count < HIGHP_N {
            *r = [0.0; HIGHP_N];
            *g = [0.0; HIGHP_N];
            *b = [0.0; HIGHP_N];
            *a = [0.0; HIGHP_N];
        }
        let src = self.mem_ptr_at(mem_id, dx, dy, 16) as *const f32;
        unsafe {
            for i in 0..count {
                r[i] = ptr::read_unaligned(src.add(4 * i));
                g[i] = ptr::read_unaligned(src.add(4 * i + 1));
                b[i] = ptr::read_unaligned(src.add(4 * i + 2));
                a[i] = ptr::read_unaligned(src.add(4 * i + 3));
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
            for i in 0..count {
                ptr::write_unaligned(dst.add(4 * i), r[i]);
                ptr::write_unaligned(dst.add(4 * i + 1), g[i]);
                ptr::write_unaligned(dst.add(4 * i + 2), b[i]);
                ptr::write_unaligned(dst.add(4 * i + 3), a[i]);
            }
        }
    }

    // ---- Gather textures ----

    #[inline(always)]
    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        let g = self.gathers.get(gather_id);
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
        *out = [0; HIGHP_N];
        let base = self.gathers.get(gather_id).pixels as *const u8;
        unsafe {
            for i in 0..count {
                out[i] = *base.wrapping_add(ix[i] as usize);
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
        *out = [0; HIGHP_N];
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
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        let base = self.gathers.get(gather_id).pixels as *const u32;
        unsafe {
            for i in 0..count {
                out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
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
        *out = [0; HIGHP_N];
        let base = self.gathers.get(gather_id).pixels as *const u64;
        unsafe {
            for i in 0..count {
                out[i] = ptr::read_unaligned(base.wrapping_add(ix[i] as usize));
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
        *r = [0.0; HIGHP_N];
        *g = [0.0; HIGHP_N];
        *b = [0.0; HIGHP_N];
        *a = [0.0; HIGHP_N];
        let base = self.gathers.get(gather_id).pixels as *const f32;
        unsafe {
            for i in 0..count {
                let off = (ix[i] as usize).wrapping_mul(4);
                r[i] = ptr::read_unaligned(base.wrapping_add(off));
                g[i] = ptr::read_unaligned(base.wrapping_add(off + 1));
                b[i] = ptr::read_unaligned(base.wrapping_add(off + 2));
                a[i] = ptr::read_unaligned(base.wrapping_add(off + 3));
            }
        }
    }

    // ---- Gradients ----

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
        self.grads2.get(grad2_id)
    }

    // ---- Tables, Perlin, Sampler, Mipmap, DecalXY, Matrices, TransferFn ----

    #[inline(always)]
    fn table_lookup(&self, table_id: usize, channel: usize, idx: u32) -> u8 {
        let t = self.tables.get(table_id);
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
        let p = self.perlins.get(perlin_id);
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
        let p = self.perlins.get(perlin_id).lattice_selector;
        unsafe { *p.add(idx as usize) }
    }

    #[inline(always)]
    fn perlin_noise_u32(&self, perlin_id: usize, channel: usize, idx: u8) -> u32 {
        let base = self.perlins.get(perlin_id).noise_data as *const u32;
        unsafe { ptr::read_unaligned(base.add(channel * 256 + idx as usize)) }
    }

    #[inline(always)]
    fn sampler_load(&self, sampler_id: usize, field: SamplerField) -> [f32; HIGHP_N] {
        let ptr = Self::sampler_field_ptr(self.samplers.get(sampler_id), field);
        let mut out = [0.0f32; HIGHP_N];
        unsafe {
            ptr::copy_nonoverlapping(ptr, out.as_mut_ptr(), HIGHP_N);
        }
        out
    }

    #[inline(always)]
    fn sampler_store(&mut self, sampler_id: usize, field: SamplerField, val: [f32; HIGHP_N]) {
        let ptr = Self::sampler_field_ptr(self.samplers.get(sampler_id), field);
        unsafe {
            ptr::copy_nonoverlapping(val.as_ptr(), ptr, HIGHP_N);
        }
    }

    #[inline(always)]
    fn sampler_weights(&self, sampler_id: usize) -> [f32; 16] {
        let s = self.samplers.get(sampler_id);
        unsafe { (*s).weights }
    }

    #[inline(always)]
    fn mipmap_load(&self, mipmap_id: usize, field: MipmapField) -> [f32; HIGHP_N] {
        let ptr = Self::mipmap_field_ptr(self.mipmaps.get(mipmap_id), field);
        let mut out = [0.0f32; HIGHP_N];
        unsafe {
            ptr::copy_nonoverlapping(ptr, out.as_mut_ptr(), HIGHP_N);
        }
        out
    }

    #[inline(always)]
    fn mipmap_store(&mut self, mipmap_id: usize, field: MipmapField, val: [f32; HIGHP_N]) {
        let ptr = Self::mipmap_field_ptr(self.mipmaps.get(mipmap_id), field);
        unsafe {
            ptr::copy_nonoverlapping(val.as_ptr(), ptr, HIGHP_N);
        }
    }

    #[inline(always)]
    fn mipmap_params(&self, mipmap_id: usize) -> (f32, f32, f32) {
        let m = self.mipmaps.get(mipmap_id);
        unsafe { ((*m).scale_x, (*m).scale_y, (*m).lower_weight) }
    }

    #[inline(always)]
    fn decal_xy_params(&self, decal_id: usize) -> (f32, f32, f32, f32) {
        self.decals.get(decal_id)
    }

    #[inline(always)]
    fn matrix_f32(&self, mat_id: usize) -> [f32; 20] {
        self.matrices.get(mat_id)
    }

    #[inline(always)]
    fn transfer_fn(&self, tf_id: usize) -> TransferFn {
        self.tfs.get(tf_id)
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
        let cb = self.callbacks.get(cb_id);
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

    // ---- Unified slot & scratch memory ----

    #[inline(always)]
    fn load_slot(&self, ptr_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        let p = self.slot_ptrs.get(ptr_id).wrapping_add(byte_off);
        let mut out = [0u32; HIGHP_N];
        unsafe {
            ptr::copy_nonoverlapping(p, out.as_mut_ptr() as *mut u8, HIGHP_N * 4);
        }
        out
    }

    #[inline(always)]
    fn store_slot(&mut self, ptr_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        let p = self.slot_ptrs.get(ptr_id).wrapping_add(byte_off);
        unsafe {
            ptr::copy_nonoverlapping(val.as_ptr() as *const u8, p, HIGHP_N * 4);
        }
    }

    #[inline(always)]
    fn load_scalar_u32(&self, ptr_id: usize, byte_off: usize) -> u32 {
        let p = self.slot_ptrs.get(ptr_id).wrapping_add(byte_off) as *const u32;
        unsafe { ptr::read_unaligned(p) }
    }

    #[inline(always)]
    fn gather_slot_u32(
        &self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
    ) -> [u32; HIGHP_N] {
        let base = self.slot_ptrs.get(ptr_id).wrapping_add(byte_off) as *const u32;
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
        let base = self.slot_ptrs.get(ptr_id).wrapping_add(byte_off) as *mut u32;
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
        self.shuffles.get(shuffle_id)
    }

    #[inline(always)]
    fn swizzle_copy_desc(&self, swiz_id: usize) -> SwizzleCopyDesc {
        self.swizzle_copies.get(swiz_id)
    }

    #[inline(always)]
    fn indirect_desc(&self, indirect_id: usize) -> IndirectDesc {
        self.indirects.get(indirect_id)
    }

    #[inline(always)]
    fn trace_var_desc(&self, tv_id: usize) -> TraceVarDesc {
        self.trace_vars.get(tv_id)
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
        let p = self.tail_ptrs.get(tail_id);
        if p.is_null() {
            0xFF
        } else {
            unsafe { *p }
        }
    }

    #[inline(always)]
    fn trace_line(&mut self, hook_id: usize, line_num: i32) {
        let hook = self.trace_hooks.get(hook_id);
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.line {
                unsafe { f(hook, line_num) };
            }
        }
    }

    #[inline(always)]
    fn trace_var(&mut self, hook_id: usize, slot: i32, val: i32) {
        let hook = self.trace_hooks.get(hook_id);
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.var {
                unsafe { f(hook, slot, val) };
            }
        }
    }

    #[inline(always)]
    fn trace_enter(&mut self, hook_id: usize, fn_idx: i32) {
        let hook = self.trace_hooks.get(hook_id);
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.enter {
                unsafe { f(hook, fn_idx) };
            }
        }
    }

    #[inline(always)]
    fn trace_exit(&mut self, hook_id: usize, fn_idx: i32) {
        let hook = self.trace_hooks.get(hook_id);
        if !hook.is_null() {
            if let Some(f) = self.trace_fns.exit {
                unsafe { f(hook, fn_idx) };
            }
        }
    }

    #[inline(always)]
    fn trace_scope(&mut self, hook_id: usize, delta: i32) {
        let hook = self.trace_hooks.get(hook_id);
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
unsafe fn read_mem_ctx(ctx: *mut c_void, mem: &mut FfiHighpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.mems.push(ptr::read_unaligned(
        ctx as *const RasterOptsHighpCMemoryCtx,
    )))
}

#[inline]
unsafe fn read_gather_ctx(ctx: *mut c_void, mem: &mut FfiHighpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.gathers.push(ptr::read_unaligned(
        ctx as *const RasterOptsHighpCGatherCtx,
    )))
}

#[inline]
unsafe fn read_grad_ctx(ctx: *mut c_void, mem: &mut FfiHighpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    Some(mem.grads.push(ptr::read_unaligned(
        ctx as *const RasterOptsHighpCGradientCtx,
    )))
}

#[inline]
unsafe fn read_matrix(ctx: *mut c_void, len: usize, mem: &mut FfiHighpMemory) -> Option<usize> {
    if ctx.is_null() {
        return None;
    }
    let mut vals = [0.0f32; 20];
    ptr::copy_nonoverlapping(ctx as *const f32, vals.as_mut_ptr(), len);
    Some(mem.matrices.push(vals))
}

#[inline]
unsafe fn read_tf(ctx: *mut c_void, mem: &mut FfiHighpMemory) -> Option<usize> {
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
fn reg_ptr(ctx: *mut c_void, mem: &mut FfiHighpMemory) -> Option<usize> {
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

    let mut stages: SmallList<HighpStage, 64> = SmallList::new(HighpStage::Clear);
    let mut mem = FfiHighpMemory::new(tail_ptr, tfns);

    let mut i = 0usize;
    loop {
        let raw = *program.add(i);
        i += 1;

        if raw.fn_tag == JUST_RETURN_TAG || raw.fn_tag == 0 {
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
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformColorCtx);
                HighpStage::UniformColor([c.r, c.g, c.b, c.a])
            }
            HighpOp::UniformColorDst => {
                if ctx.is_null() {
                    return;
                }
                let c = ptr::read_unaligned(ctx as *const RasterOptsHighpCUniformColorCtx);
                HighpStage::UniformColorDst([c.r, c.g, c.b, c.a])
            }
            HighpOp::SeedShader => HighpStage::SeedShader,
            HighpOp::Dither => {
                if ctx.is_null() {
                    return;
                }
                HighpStage::Dither(ptr::read_unaligned(ctx as *const f32))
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
                HighpStage::Scale1Float(ptr::read_unaligned(ctx as *const f32))
            }
            HighpOp::ScaleNative => HighpStage::ScaleNative { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::LerpU8 => HighpStage::LerpU8 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Lerp565 => HighpStage::Lerp565 { mem_id: need!(read_mem_ctx(ctx, &mut mem)) },
            HighpOp::Lerp1Float => {
                if ctx.is_null() { return; }
                HighpStage::Lerp1Float(ptr::read_unaligned(ctx as *const f32))
            }
            HighpOp::LerpNative => HighpStage::LerpNative { ptr_id: need!(reg_ptr(ctx, &mut mem)) },
            HighpOp::Emboss => {
                if ctx.is_null() { return; }
                let e = ptr::read_unaligned(ctx as *const RasterOptsHighpCEmbossCtx);
                HighpStage::Emboss {
                    mul_mem_id: mem.mems.push(e.mul),
                    add_mem_id: mem.mems.push(e.add),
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

    run_pipeline(x0, y0, xlimit, ylimit, stages.as_slice(), &mut mem);
}
