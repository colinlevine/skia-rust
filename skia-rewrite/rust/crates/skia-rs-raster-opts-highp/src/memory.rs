//! Safe memory, gather, slot-storage, sampler, mipmap, gradient, callback, and
//! trace-hook abstraction for `skia-rs-raster-opts-highp`.
//!
//! `skia-rs-raster-opts-highp` is `#![forbid(unsafe_code)]`; `skia-rs-ffi` implements
//! `HighpMemory` over raw C++ `SkRasterPipelineContexts::*` pointers (plus x86 SSE
//! `rcp_fast` / `rcp_precise` / `rsqrt` overrides for bit-exact `ml3` parity), while
//! `SliceMemory` provides a 100% safe `Vec`-backed implementation for pure-Rust tests.

use crate::math::{
    ceil_f, cond_mask, floor_f, lerp_f, mad, max_f, min_f, sqrt_f, to_unorm_simple,
};
use crate::ops::{
    GatherDesc, HotFloatBinOp, HotFloatUnaryOp, HotIntBinOp, IndirectDesc, MipmapField,
    PerlinNoiseParams, SamplerField, ShuffleDesc, SwizzleCopyDesc, TraceVarDesc, TransferFn,
    HIGHP_N, SLOT_BYTES,
};

#[inline(always)]
fn swap_rb_u32_mem(p: u32) -> u32 {
    (p & 0xFF00_FF00) | ((p & 0x00FF_0000) >> 16) | ((p & 0x0000_00FF) << 16)
}

#[inline(always)]
fn fast_unpremul_8888_chunk_portable(px: [u32; HIGHP_N], swap_rb: bool) -> [u32; HIGHP_N] {
    let mut all_opaque = 0xFF00_0000u32;
    let mut any_alpha = 0u32;
    for i in 0..HIGHP_N {
        all_opaque &= px[i];
        any_alpha |= px[i];
    }
    if all_opaque == 0xFF00_0000 {
        if swap_rb {
            let mut out = [0u32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = swap_rb_u32_mem(px[i]);
            }
            return out;
        }
        return px;
    }
    if (any_alpha & 0xFF00_0000) == 0 {
        return [0u32; HIGHP_N];
    }

    let mut out = [0u32; HIGHP_N];
    for i in 0..HIGHP_N {
        let p = px[i];
        let r = ((p & 0xFF) as f32) * (1.0 / 255.0);
        let g = (((p >> 8) & 0xFF) as f32) * (1.0 / 255.0);
        let b = (((p >> 16) & 0xFF) as f32) * (1.0 / 255.0);
        let a = ((p >> 24) as f32) * (1.0 / 255.0);

        let inv_a = 1.0 / a;
        let scale = if inv_a < f32::INFINITY { inv_a } else { 0.0 };
        let ur = r * scale;
        let ug = g * scale;
        let ub = b * scale;

        let (or, ob) = if swap_rb { (ub, ur) } else { (ur, ub) };
        out[i] = to_unorm_simple(or, 255)
            | (to_unorm_simple(ug, 255) << 8)
            | (to_unorm_simple(ob, 255) << 16)
            | (p & 0xFF00_0000);
    }
    out
}

#[inline(always)]
fn apply_hot_f32_binop(d: &mut [u32; HIGHP_N], s: &[u32; HIGHP_N], op: HotFloatBinOp) {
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
                d[i] = min_f(f32::from_bits(d[i]), f32::from_bits(s[i])).to_bits();
            }
        }
        HotFloatBinOp::Max => {
            for i in 0..HIGHP_N {
                d[i] = max_f(f32::from_bits(d[i]), f32::from_bits(s[i])).to_bits();
            }
        }
        HotFloatBinOp::Cmplt => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(f32::from_bits(d[i]) < f32::from_bits(s[i])) as u32;
            }
        }
        HotFloatBinOp::Cmple => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(f32::from_bits(d[i]) <= f32::from_bits(s[i])) as u32;
            }
        }
        HotFloatBinOp::Cmpeq => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(f32::from_bits(d[i]) == f32::from_bits(s[i])) as u32;
            }
        }
        HotFloatBinOp::Cmpne => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(f32::from_bits(d[i]) != f32::from_bits(s[i])) as u32;
            }
        }
    }
}

#[inline(always)]
fn apply_hot_i32_binop(d: &mut [u32; HIGHP_N], s: &[u32; HIGHP_N], op: HotIntBinOp) {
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
                d[i] = cond_mask((d[i] as i32) < (s[i] as i32)) as u32;
            }
        }
        HotIntBinOp::Cmple => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask((d[i] as i32) <= (s[i] as i32)) as u32;
            }
        }
        HotIntBinOp::Cmpeq => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(d[i] == s[i]) as u32;
            }
        }
        HotIntBinOp::Cmpne => {
            for i in 0..HIGHP_N {
                d[i] = cond_mask(d[i] != s[i]) as u32;
            }
        }
    }
}

/// Safe AArch64 NEON 8-wide approximate reciprocal matching upstream `SkRasterPipeline_opts.h`:
/// `e = vrecpeq_f32(v); vrecpsq_f32(v, e) * e`.
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn rcp_fast_8_neon(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use core::arch::aarch64::{
        vdupq_n_f32, vgetq_lane_f32, vmulq_f32, vrecpeq_f32, vrecpsq_f32, vsetq_lane_f32,
    };
    let mut out = [0.0f32; HIGHP_N];
    for half in [0usize, 4usize] {
        let x = vdupq_n_f32(v[half]);
        let x = vsetq_lane_f32::<1>(v[half + 1], x);
        let x = vsetq_lane_f32::<2>(v[half + 2], x);
        let x = vsetq_lane_f32::<3>(v[half + 3], x);
        let e = vrecpeq_f32(x);
        let r = vmulq_f32(vrecpsq_f32(x, e), e);
        out[half] = vgetq_lane_f32::<0>(r);
        out[half + 1] = vgetq_lane_f32::<1>(r);
        out[half + 2] = vgetq_lane_f32::<2>(r);
        out[half + 3] = vgetq_lane_f32::<3>(r);
    }
    out
}

/// Safe AArch64 NEON 8-wide precise reciprocal matching upstream `SkRasterPipeline_opts.h`:
/// two `vrecpsq_f32` Newton-Raphson refinement steps.
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn rcp_precise_8_neon(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use core::arch::aarch64::{
        vdupq_n_f32, vgetq_lane_f32, vmulq_f32, vrecpeq_f32, vrecpsq_f32, vsetq_lane_f32,
    };
    let mut out = [0.0f32; HIGHP_N];
    for half in [0usize, 4usize] {
        let x = vdupq_n_f32(v[half]);
        let x = vsetq_lane_f32::<1>(v[half + 1], x);
        let x = vsetq_lane_f32::<2>(v[half + 2], x);
        let x = vsetq_lane_f32::<3>(v[half + 3], x);
        let e0 = vrecpeq_f32(x);
        let e1 = vmulq_f32(vrecpsq_f32(x, e0), e0);
        let r = vmulq_f32(vrecpsq_f32(x, e1), e1);
        out[half] = vgetq_lane_f32::<0>(r);
        out[half + 1] = vgetq_lane_f32::<1>(r);
        out[half + 2] = vgetq_lane_f32::<2>(r);
        out[half + 3] = vgetq_lane_f32::<3>(r);
    }
    out
}

/// Safe AArch64 NEON 8-wide approximate inverse square root matching upstream `SkRasterPipeline_opts.h`:
/// `e = vrsqrteq_f32(v); vrsqrtsq_f32(v, e * e) * e`.
#[cfg(target_arch = "aarch64")]
#[inline]
pub fn rsqrt_8_neon(v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
    use core::arch::aarch64::{
        vdupq_n_f32, vgetq_lane_f32, vmulq_f32, vrsqrteq_f32, vrsqrtsq_f32, vsetq_lane_f32,
    };
    let mut out = [0.0f32; HIGHP_N];
    for half in [0usize, 4usize] {
        let x = vdupq_n_f32(v[half]);
        let x = vsetq_lane_f32::<1>(v[half + 1], x);
        let x = vsetq_lane_f32::<2>(v[half + 2], x);
        let x = vsetq_lane_f32::<3>(v[half + 3], x);
        let e = vrsqrteq_f32(x);
        let r = vmulq_f32(vrsqrtsq_f32(x, vmulq_f32(e, e)), e);
        out[half] = vgetq_lane_f32::<0>(r);
        out[half + 1] = vgetq_lane_f32::<1>(r);
        out[half + 2] = vgetq_lane_f32::<2>(r);
        out[half + 3] = vgetq_lane_f32::<3>(r);
    }
    out
}

/// Complete memory, context, hardware-reciprocal, callback, and trace interface for `highp`.
pub trait HighpMemory {
    // ---- Hardware reciprocal / rsqrt hooks (overridden in FFI on x86_64 for ml3 parity) ----

    #[inline(always)]
    fn rcp_fast(&self, v: f32) -> f32 {
        #[cfg(target_arch = "aarch64")]
        {
            rcp_fast_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            1.0 / v
        }
    }

    #[inline(always)]
    fn rcp_precise(&self, v: f32) -> f32 {
        #[cfg(target_arch = "aarch64")]
        {
            rcp_precise_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            1.0 / v
        }
    }

    #[inline(always)]
    fn rsqrt(&self, v: f32) -> f32 {
        #[cfg(target_arch = "aarch64")]
        {
            rsqrt_8_neon([v; HIGHP_N])[0]
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            1.0 / v.sqrt()
        }
    }

    #[inline(always)]
    fn rcp_fast_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "aarch64")]
        {
            rcp_fast_8_neon(v)
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = self.rcp_fast(v[i]);
            }
            out
        }
    }

    #[inline(always)]
    fn rcp_precise_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "aarch64")]
        {
            rcp_precise_8_neon(v)
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = self.rcp_precise(v[i]);
            }
            out
        }
    }

    #[inline(always)]
    fn rsqrt_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        #[cfg(target_arch = "aarch64")]
        {
            rsqrt_8_neon(v)
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = self.rsqrt(v[i]);
            }
            out
        }
    }

    // ---- Contiguous pixel buffer loads & stores (`count` in `1..=HIGHP_N`) ----

    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u8; HIGHP_N]);
    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u8; HIGHP_N]);

    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; HIGHP_N]);
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; HIGHP_N],
    );

    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; HIGHP_N]);
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; HIGHP_N],
    );

    fn load_u64(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u64; HIGHP_N]);

    fn load_u16x2(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &mut [u16; HIGHP_N],
        g: &mut [u16; HIGHP_N],
    );
    fn store_u16x2(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &[u16; HIGHP_N],
        g: &[u16; HIGHP_N],
    );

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
    );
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
    );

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
    );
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
    );

    // ---- Gather textures ----

    fn gather_desc(&self, gather_id: usize) -> GatherDesc;

    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u8; HIGHP_N],
    );
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u16; HIGHP_N],
    );
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u32; HIGHP_N],
    );
    fn gather_u64(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u64; HIGHP_N],
    );
    fn gather_f32x4(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    );

    // ---- Gradients ----

    fn gradient_stop_count(&self, grad_id: usize) -> usize;
    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32;
    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]);
    fn gradient_2stop(&self, grad2_id: usize) -> ([f32; 4], [f32; 4]);

    // ---- Byte tables, Perlin noise, SamplerCtx, MipmapCtx, DecalXY, Matrices, TransferFn ----

    fn table_lookup(&self, table_id: usize, channel: usize, idx: u32) -> u8;

    fn perlin_params(&self, perlin_id: usize) -> PerlinNoiseParams;
    fn perlin_lattice(&self, perlin_id: usize, idx: u8) -> u8;
    fn perlin_noise_u32(&self, perlin_id: usize, channel: usize, idx: u8) -> u32;

    fn sampler_load(&self, sampler_id: usize, field: SamplerField) -> [f32; HIGHP_N];
    fn sampler_store(&mut self, sampler_id: usize, field: SamplerField, val: [f32; HIGHP_N]);
    fn sampler_weights(&self, sampler_id: usize) -> [f32; 16];

    fn mipmap_load(&self, mipmap_id: usize, field: MipmapField) -> [f32; HIGHP_N];
    fn mipmap_store(&mut self, mipmap_id: usize, field: MipmapField, val: [f32; HIGHP_N]);
    fn mipmap_params(&self, mipmap_id: usize) -> (f32, f32, f32);

    fn decal_xy_params(&self, decal_id: usize) -> (f32, f32, f32, f32);
    fn matrix_f32(&self, mat_id: usize) -> [f32; 20];
    fn transfer_fn(&self, tf_id: usize) -> TransferFn;

    // ---- Stage callback (`SkRasterPipelineContexts::CallbackCtx`) ----

    fn invoke_callback(
        &mut self,
        cb_id: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    );

    // ---- Unified slot & scratch memory (for SkSL VM, load/store_src/dst, masks) ----

    fn load_slot(&self, ptr_id: usize, byte_off: usize) -> [u32; HIGHP_N];
    fn store_slot(&mut self, ptr_id: usize, byte_off: usize, val: [u32; HIGHP_N]);

    #[inline(always)]
    fn load_slot_f32(&self, ptr_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        let bits = self.load_slot(ptr_id, byte_off);
        let mut out = [0.0f32; HIGHP_N];
        for i in 0..HIGHP_N {
            out[i] = f32::from_bits(bits[i]);
        }
        out
    }

    #[inline(always)]
    fn store_slot_f32(&mut self, ptr_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        let mut bits = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            bits[i] = val[i].to_bits();
        }
        self.store_slot(ptr_id, byte_off, bits);
    }

    #[inline(always)]
    fn load_slot_i32(&self, ptr_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        let bits = self.load_slot(ptr_id, byte_off);
        let mut out = [0i32; HIGHP_N];
        for i in 0..HIGHP_N {
            out[i] = bits[i] as i32;
        }
        out
    }

    #[inline(always)]
    fn store_slot_i32(&mut self, ptr_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        let mut bits = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            bits[i] = val[i] as u32;
        }
        self.store_slot(ptr_id, byte_off, bits);
    }

    fn load_scalar_u32(&self, ptr_id: usize, byte_off: usize) -> u32;

    // ---- Cached SkSL `base` pointer fast path (overridden in FFI with raw active_base_ptr) ----

    #[inline(always)]
    fn set_base_ptr(&mut self, _base_id: usize) {}

    #[inline(always)]
    fn load_base_slot(&self, base_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        self.load_slot(base_id, byte_off)
    }

    #[inline(always)]
    fn store_base_slot(&mut self, base_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        self.store_slot(base_id, byte_off, val);
    }

    #[inline(always)]
    fn load_base_slot_f32(&self, base_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        let bits = self.load_base_slot(base_id, byte_off);
        let mut out = [0.0f32; HIGHP_N];
        for i in 0..HIGHP_N {
            out[i] = f32::from_bits(bits[i]);
        }
        out
    }

    #[inline(always)]
    fn store_base_slot_f32(&mut self, base_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        let mut bits = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            bits[i] = val[i].to_bits();
        }
        self.store_base_slot(base_id, byte_off, bits);
    }

    #[inline(always)]
    fn load_base_slot_i32(&self, base_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        let bits = self.load_base_slot(base_id, byte_off);
        let mut out = [0i32; HIGHP_N];
        for i in 0..HIGHP_N {
            out[i] = bits[i] as i32;
        }
        out
    }

    #[inline(always)]
    fn store_base_slot_i32(&mut self, base_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        let mut bits = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            bits[i] = val[i] as u32;
        }
        self.store_base_slot(base_id, byte_off, bits);
    }

    #[inline(always)]
    fn load_base_scalar_u32(&self, base_id: usize, byte_off: usize) -> u32 {
        self.load_scalar_u32(base_id, byte_off)
    }

    #[inline(always)]
    fn copy_base_slots_unmasked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        match count {
            1 => {
                let v0 = self.load_base_slot(base_id, src_off);
                self.store_base_slot(base_id, dst_off, v0);
            }
            2 => {
                let v0 = self.load_base_slot(base_id, src_off);
                let v1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                self.store_base_slot(base_id, dst_off, v0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v1);
            }
            3 => {
                let v0 = self.load_base_slot(base_id, src_off);
                let v1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                let v2 = self.load_base_slot(base_id, src_off + 2 * SLOT_BYTES);
                self.store_base_slot(base_id, dst_off, v0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, v2);
            }
            4 => {
                let v0 = self.load_base_slot(base_id, src_off);
                let v1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                let v2 = self.load_base_slot(base_id, src_off + 2 * SLOT_BYTES);
                let v3 = self.load_base_slot(base_id, src_off + 3 * SLOT_BYTES);
                self.store_base_slot(base_id, dst_off, v0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, v2);
                self.store_base_slot(base_id, dst_off + 3 * SLOT_BYTES, v3);
            }
            _ => {
                for k in 0..(count as usize) {
                    let v = self.load_base_slot(base_id, src_off + k * SLOT_BYTES);
                    self.store_base_slot(base_id, dst_off + k * SLOT_BYTES, v);
                }
            }
        }
    }

    #[inline(always)]
    fn copy_base_slots_masked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
        mask: &[f32; HIGHP_N],
    ) {
        #[inline(always)]
        fn blend_u32(
            d: &mut [u32; HIGHP_N],
            s: &[u32; HIGHP_N],
            mask: &[f32; HIGHP_N],
        ) {
            for i in 0..HIGHP_N {
                if (mask[i].to_bits() as i32) < 0 {
                    d[i] = s[i];
                }
            }
        }
        match count {
            1 => {
                let s0 = self.load_base_slot(base_id, src_off);
                let mut d0 = self.load_base_slot(base_id, dst_off);
                blend_u32(&mut d0, &s0, mask);
                self.store_base_slot(base_id, dst_off, d0);
            }
            2 => {
                let s0 = self.load_base_slot(base_id, src_off);
                let s1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                let mut d0 = self.load_base_slot(base_id, dst_off);
                let mut d1 = self.load_base_slot(base_id, dst_off + SLOT_BYTES);
                blend_u32(&mut d0, &s0, mask);
                blend_u32(&mut d1, &s1, mask);
                self.store_base_slot(base_id, dst_off, d0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, d1);
            }
            3 => {
                let s0 = self.load_base_slot(base_id, src_off);
                let s1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                let s2 = self.load_base_slot(base_id, src_off + 2 * SLOT_BYTES);
                let mut d0 = self.load_base_slot(base_id, dst_off);
                let mut d1 = self.load_base_slot(base_id, dst_off + SLOT_BYTES);
                let mut d2 = self.load_base_slot(base_id, dst_off + 2 * SLOT_BYTES);
                blend_u32(&mut d0, &s0, mask);
                blend_u32(&mut d1, &s1, mask);
                blend_u32(&mut d2, &s2, mask);
                self.store_base_slot(base_id, dst_off, d0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, d1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, d2);
            }
            4 => {
                let s0 = self.load_base_slot(base_id, src_off);
                let s1 = self.load_base_slot(base_id, src_off + SLOT_BYTES);
                let s2 = self.load_base_slot(base_id, src_off + 2 * SLOT_BYTES);
                let s3 = self.load_base_slot(base_id, src_off + 3 * SLOT_BYTES);
                let mut d0 = self.load_base_slot(base_id, dst_off);
                let mut d1 = self.load_base_slot(base_id, dst_off + SLOT_BYTES);
                let mut d2 = self.load_base_slot(base_id, dst_off + 2 * SLOT_BYTES);
                let mut d3 = self.load_base_slot(base_id, dst_off + 3 * SLOT_BYTES);
                blend_u32(&mut d0, &s0, mask);
                blend_u32(&mut d1, &s1, mask);
                blend_u32(&mut d2, &s2, mask);
                blend_u32(&mut d3, &s3, mask);
                self.store_base_slot(base_id, dst_off, d0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, d1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, d2);
                self.store_base_slot(base_id, dst_off + 3 * SLOT_BYTES, d3);
            }
            _ => {
                for k in 0..(count as usize) {
                    let s = self.load_base_slot(base_id, src_off + k * SLOT_BYTES);
                    let mut d = self.load_base_slot(base_id, dst_off + k * SLOT_BYTES);
                    blend_u32(&mut d, &s, mask);
                    self.store_base_slot(base_id, dst_off + k * SLOT_BYTES, d);
                }
            }
        }
    }

    #[inline(always)]
    fn swizzle_base_slots(
        &mut self,
        base_id: usize,
        dst_off: usize,
        offsets: [u8; 4],
        count: u8,
    ) {
        match count {
            1 => {
                let s0 = self.load_base_slot(base_id, dst_off + offsets[0] as usize);
                self.store_base_slot(base_id, dst_off, s0);
            }
            2 => {
                let s0 = self.load_base_slot(base_id, dst_off + offsets[0] as usize);
                let s1 = self.load_base_slot(base_id, dst_off + offsets[1] as usize);
                self.store_base_slot(base_id, dst_off, s0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, s1);
            }
            3 => {
                let s0 = self.load_base_slot(base_id, dst_off + offsets[0] as usize);
                let s1 = self.load_base_slot(base_id, dst_off + offsets[1] as usize);
                let s2 = self.load_base_slot(base_id, dst_off + offsets[2] as usize);
                self.store_base_slot(base_id, dst_off, s0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, s1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, s2);
            }
            4 => {
                let s0 = self.load_base_slot(base_id, dst_off + offsets[0] as usize);
                let s1 = self.load_base_slot(base_id, dst_off + offsets[1] as usize);
                let s2 = self.load_base_slot(base_id, dst_off + offsets[2] as usize);
                let s3 = self.load_base_slot(base_id, dst_off + offsets[3] as usize);
                self.store_base_slot(base_id, dst_off, s0);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, s1);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, s2);
                self.store_base_slot(base_id, dst_off + 3 * SLOT_BYTES, s3);
            }
            _ => {}
        }
    }

    #[inline(always)]
    fn copy_base_immutables_unmasked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        match count {
            1 => {
                let v0 = self.load_base_scalar_u32(base_id, src_off);
                self.store_base_slot(base_id, dst_off, [v0; HIGHP_N]);
            }
            2 => {
                let v0 = self.load_base_scalar_u32(base_id, src_off);
                let v1 = self.load_base_scalar_u32(base_id, src_off + 4);
                self.store_base_slot(base_id, dst_off, [v0; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, [v1; HIGHP_N]);
            }
            3 => {
                let v0 = self.load_base_scalar_u32(base_id, src_off);
                let v1 = self.load_base_scalar_u32(base_id, src_off + 4);
                let v2 = self.load_base_scalar_u32(base_id, src_off + 8);
                self.store_base_slot(base_id, dst_off, [v0; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, [v1; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, [v2; HIGHP_N]);
            }
            4 => {
                let v0 = self.load_base_scalar_u32(base_id, src_off);
                let v1 = self.load_base_scalar_u32(base_id, src_off + 4);
                let v2 = self.load_base_scalar_u32(base_id, src_off + 8);
                let v3 = self.load_base_scalar_u32(base_id, src_off + 12);
                self.store_base_slot(base_id, dst_off, [v0; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, [v1; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, [v2; HIGHP_N]);
                self.store_base_slot(base_id, dst_off + 3 * SLOT_BYTES, [v3; HIGHP_N]);
            }
            _ => {
                for k in 0..(count as usize) {
                    let v = self.load_base_scalar_u32(base_id, src_off + k * 4);
                    self.store_base_slot(base_id, dst_off + k * SLOT_BYTES, [v; HIGHP_N]);
                }
            }
        }
    }

    #[inline(always)]
    fn splat_base_constant(&mut self, base_id: usize, dst_off: usize, val: u32, count: u8) {
        let v = [val; HIGHP_N];
        match count {
            1 => self.store_base_slot(base_id, dst_off, v),
            2 => {
                self.store_base_slot(base_id, dst_off, v);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v);
            }
            3 => {
                self.store_base_slot(base_id, dst_off, v);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, v);
            }
            4 => {
                self.store_base_slot(base_id, dst_off, v);
                self.store_base_slot(base_id, dst_off + SLOT_BYTES, v);
                self.store_base_slot(base_id, dst_off + 2 * SLOT_BYTES, v);
                self.store_base_slot(base_id, dst_off + 3 * SLOT_BYTES, v);
            }
            _ => {
                for k in 0..(count as usize) {
                    self.store_base_slot(base_id, dst_off + k * SLOT_BYTES, v);
                }
            }
        }
    }

    // ---- Specialized hot VM slot arithmetic (overridden in FFI with single-ptr AVX2) ----

    #[inline(always)]
    fn slot_binary_adj_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatBinOp) {
        let n = count as usize;
        let delta = n * SLOT_BYTES;
        for k in 0..n {
            let off = k * SLOT_BYTES;
            let mut d = self.load_slot(ptr_id, off);
            let s = self.load_slot(ptr_id, off + delta);
            apply_hot_f32_binop(&mut d, &s, op);
            self.store_slot(ptr_id, off, d);
        }
    }

    #[inline(always)]
    fn slot_binary_imm_f32(&mut self, base_id: usize, dst_off: usize, val: u32, op: HotFloatBinOp) {
        let s = [val; HIGHP_N];
        let mut d = self.load_base_slot(base_id, dst_off);
        apply_hot_f32_binop(&mut d, &s, op);
        self.store_base_slot(base_id, dst_off, d);
    }

    #[inline(always)]
    fn slot_binary_adj_i32(&mut self, ptr_id: usize, op: HotIntBinOp) {
        let mut d = self.load_slot(ptr_id, 0);
        let s = self.load_slot(ptr_id, SLOT_BYTES);
        apply_hot_i32_binop(&mut d, &s, op);
        self.store_slot(ptr_id, 0, d);
    }

    #[inline(always)]
    fn slot_binary_imm_i32(&mut self, base_id: usize, dst_off: usize, val: u32, op: HotIntBinOp) {
        let s = [val; HIGHP_N];
        let mut d = self.load_base_slot(base_id, dst_off);
        apply_hot_i32_binop(&mut d, &s, op);
        self.store_base_slot(base_id, dst_off, d);
    }

    #[inline(always)]
    fn slot_unary_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatUnaryOp) {
        let n = count as usize;
        for k in 0..n {
            let off = k * SLOT_BYTES;
            match op {
                HotFloatUnaryOp::Floor => {
                    let mut v = self.load_slot_f32(ptr_id, off);
                    for i in 0..HIGHP_N {
                        v[i] = floor_f(v[i]);
                    }
                    self.store_slot_f32(ptr_id, off, v);
                }
                HotFloatUnaryOp::Ceil => {
                    let mut v = self.load_slot_f32(ptr_id, off);
                    for i in 0..HIGHP_N {
                        v[i] = ceil_f(v[i]);
                    }
                    self.store_slot_f32(ptr_id, off, v);
                }
                HotFloatUnaryOp::Sqrt => {
                    let mut v = self.load_slot_f32(ptr_id, off);
                    for i in 0..HIGHP_N {
                        v[i] = sqrt_f(v[i]);
                    }
                    self.store_slot_f32(ptr_id, off, v);
                }
                HotFloatUnaryOp::Invsqrt => {
                    let v = self.load_slot_f32(ptr_id, off);
                    let r = self.rsqrt_8(v);
                    self.store_slot_f32(ptr_id, off, r);
                }
                HotFloatUnaryOp::CastToFloatFromInt => {
                    let src = self.load_slot_i32(ptr_id, off);
                    let mut out = [0.0f32; HIGHP_N];
                    for i in 0..HIGHP_N {
                        out[i] = src[i] as f32;
                    }
                    self.store_slot_f32(ptr_id, off, out);
                }
            }
        }
    }

    #[inline(always)]
    fn slot_mix_f32(&mut self, ptr_id: usize, count: u8) {
        let n = count as usize;
        let delta = n * SLOT_BYTES;
        for k in 0..n {
            let off = k * SLOT_BYTES;
            let a = self.load_slot_f32(ptr_id, off);
            let x = self.load_slot_f32(ptr_id, off + delta);
            let y = self.load_slot_f32(ptr_id, off + 2 * delta);
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = lerp_f(x[i], y[i], a[i]);
            }
            self.store_slot_f32(ptr_id, off, out);
        }
    }

    #[inline(always)]
    fn slot_dot_f32(&mut self, ptr_id: usize, count: u8) {
        match count {
            2 => {
                let a0 = self.load_slot_f32(ptr_id, 0);
                let a1 = self.load_slot_f32(ptr_id, SLOT_BYTES);
                let b0 = self.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
                let b1 = self.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = mad(a0[i], b0[i], a1[i] * b1[i]);
                }
                self.store_slot_f32(ptr_id, 0, out);
            }
            3 => {
                let a0 = self.load_slot_f32(ptr_id, 0);
                let a1 = self.load_slot_f32(ptr_id, SLOT_BYTES);
                let a2 = self.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
                let b0 = self.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
                let b1 = self.load_slot_f32(ptr_id, 4 * SLOT_BYTES);
                let b2 = self.load_slot_f32(ptr_id, 5 * SLOT_BYTES);
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = mad(a0[i], b0[i], mad(a1[i], b1[i], a2[i] * b2[i]));
                }
                self.store_slot_f32(ptr_id, 0, out);
            }
            _ => {
                let a0 = self.load_slot_f32(ptr_id, 0);
                let a1 = self.load_slot_f32(ptr_id, SLOT_BYTES);
                let a2 = self.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
                let a3 = self.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
                let b0 = self.load_slot_f32(ptr_id, 4 * SLOT_BYTES);
                let b1 = self.load_slot_f32(ptr_id, 5 * SLOT_BYTES);
                let b2 = self.load_slot_f32(ptr_id, 6 * SLOT_BYTES);
                let b3 = self.load_slot_f32(ptr_id, 7 * SLOT_BYTES);
                let mut out = [0.0f32; HIGHP_N];
                for i in 0..HIGHP_N {
                    out[i] = mad(
                        a0[i],
                        b0[i],
                        mad(a1[i], b1[i], mad(a2[i], b2[i], a3[i] * b3[i])),
                    );
                }
                self.store_slot_f32(ptr_id, 0, out);
            }
        }
    }

    // ---- Row-hoisted fused 8888 copy & unpremul fast paths (overridden in FFI) ----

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
        for dy in y0..ylimit {
            let mut dx = x0;
            while dx + HIGHP_N <= xlimit {
                let mut px = [0u32; HIGHP_N];
                self.load_u32(src, dx, dy, HIGHP_N, &mut px);
                if swap_rb {
                    for i in 0..HIGHP_N {
                        px[i] = swap_rb_u32_mem(px[i]);
                    }
                }
                self.store_u32(dst, dx, dy, HIGHP_N, &px);
                dx += HIGHP_N;
            }
            let tail = xlimit - dx;
            if tail > 0 {
                let mut px = [0u32; HIGHP_N];
                self.load_u32(src, dx, dy, tail, &mut px);
                if swap_rb {
                    for i in 0..HIGHP_N {
                        px[i] = swap_rb_u32_mem(px[i]);
                    }
                }
                self.store_u32(dst, dx, dy, tail, &px);
            }
        }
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
        for dy in y0..ylimit {
            let mut dx = x0;
            while dx + HIGHP_N <= xlimit {
                let mut px = [0u32; HIGHP_N];
                self.load_u32(src, dx, dy, HIGHP_N, &mut px);
                let out = fast_unpremul_8888_chunk_portable(px, swap_rb);
                self.store_u32(dst, dx, dy, HIGHP_N, &out);
                dx += HIGHP_N;
            }
            let tail = xlimit - dx;
            if tail > 0 {
                let mut px = [0u32; HIGHP_N];
                self.load_u32(src, dx, dy, tail, &mut px);
                let out = fast_unpremul_8888_chunk_portable(px, swap_rb);
                self.store_u32(dst, dx, dy, tail, &out);
            }
        }
    }

    fn gather_slot_u32(
        &self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
    ) -> [u32; HIGHP_N];

    fn scatter_slot_masked_u32(
        &mut self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
        vals: &[u32; HIGHP_N],
        mask: &[i32; HIGHP_N],
    );

    // ---- SkSL side descriptors ----

    fn shuffle_desc(&self, shuffle_id: usize) -> ShuffleDesc;
    fn swizzle_copy_desc(&self, swiz_id: usize) -> SwizzleCopyDesc;
    fn indirect_desc(&self, indirect_id: usize) -> IndirectDesc;
    fn trace_var_desc(&self, tv_id: usize) -> TraceVarDesc;

    // ---- Tail pointer & SkSL TraceHook ----

    #[inline(always)]
    fn set_tail(&mut self, _tail: u8) {}

    fn read_tail(&self, tail_id: usize) -> u8;

    fn trace_line(&mut self, _hook_id: usize, _line_num: i32) {}
    fn trace_var(&mut self, _hook_id: usize, _slot: i32, _val: i32) {}
    fn trace_enter(&mut self, _hook_id: usize, _fn_idx: i32) {}
    fn trace_exit(&mut self, _hook_id: usize, _fn_idx: i32) {}
    fn trace_scope(&mut self, _hook_id: usize, _delta: i32) {}
}

// ============================================================================
// Pure-Rust `SliceMemory` for unit tests and standalone Rust callers
// ============================================================================

#[derive(Debug, Clone)]
pub enum SafeHighpBuffer {
    U8 { data: Vec<u8>, stride: usize },
    U16 { data: Vec<u16>, stride: usize },
    U32 { data: Vec<u32>, stride: usize },
    U64 { data: Vec<u64>, stride: usize },
    F32x4 { data: Vec<[f32; 4]>, stride: usize },
}

#[derive(Debug, Clone)]
pub enum SafeHighpGather {
    U8 { desc: GatherDesc, data: Vec<u8> },
    U16 { desc: GatherDesc, data: Vec<u16> },
    U32 { desc: GatherDesc, data: Vec<u32> },
    U64 { desc: GatherDesc, data: Vec<u64> },
    F32x4 { desc: GatherDesc, data: Vec<[f32; 4]> },
}

#[derive(Debug, Clone)]
pub struct SafeHighpGradient {
    pub stop_count: usize,
    pub factors: [Vec<f32>; 4],
    pub biases: [Vec<f32>; 4],
    pub ts: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct SafeByteTables {
    pub tables: [[u8; 256]; 4],
}

#[derive(Debug, Clone)]
pub struct SafePerlinData {
    pub params: PerlinNoiseParams,
    pub lattice: [u8; 256],
    pub noise_u32: [[u32; 256]; 4],
}

#[derive(Debug, Clone, Default)]
pub struct SafeSamplerState {
    pub x: [f32; HIGHP_N],
    pub y: [f32; HIGHP_N],
    pub fx: [f32; HIGHP_N],
    pub fy: [f32; HIGHP_N],
    pub scalex: [f32; HIGHP_N],
    pub scaley: [f32; HIGHP_N],
    pub weights: [f32; 16],
    pub wx: [[f32; HIGHP_N]; 4],
    pub wy: [[f32; HIGHP_N]; 4],
}

#[derive(Debug, Clone, Default)]
pub struct SafeMipmapState {
    pub x: [f32; HIGHP_N],
    pub y: [f32; HIGHP_N],
    pub r: [f32; HIGHP_N],
    pub g: [f32; HIGHP_N],
    pub b: [f32; HIGHP_N],
    pub a: [f32; HIGHP_N],
    pub scale_x: f32,
    pub scale_y: f32,
    pub lower_weight: f32,
}

/// Trace events recorded by `SliceMemory` during `trace_*` stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceEvent {
    Line(i32),
    Var(i32, i32),
    Enter(i32),
    Exit(i32),
    Scope(i32),
}

pub type SafeCallbackFn =
    fn(&mut [f32; HIGHP_N], &mut [f32; HIGHP_N], &mut [f32; HIGHP_N], &mut [f32; HIGHP_N]);

/// 100% safe `Vec`-backed `HighpMemory` implementation for pure-Rust pipelines and tests.
#[derive(Default)]
pub struct SliceMemory {
    pub buffers: Vec<SafeHighpBuffer>,
    pub gathers: Vec<SafeHighpGather>,
    pub gradients: Vec<SafeHighpGradient>,
    pub gradients_2stop: Vec<([f32; 4], [f32; 4])>,
    pub tables: Vec<SafeByteTables>,
    pub perlins: Vec<SafePerlinData>,
    pub samplers: Vec<SafeSamplerState>,
    pub mipmaps: Vec<SafeMipmapState>,
    pub decals: Vec<(f32, f32, f32, f32)>,
    pub matrices: Vec<[f32; 20]>,
    pub transfer_fns: Vec<TransferFn>,
    pub callbacks: Vec<SafeCallbackFn>,
    /// Byte-addressable slot buffers; `slot_ptrs[ptr_id]` maps to `(buf_idx, base_byte_off)`.
    pub slot_bufs: Vec<Vec<u8>>,
    pub slot_ptrs: Vec<(usize, usize)>,
    pub shuffles: Vec<ShuffleDesc>,
    pub swizzle_copies: Vec<SwizzleCopyDesc>,
    pub indirects: Vec<IndirectDesc>,
    pub trace_vars: Vec<TraceVarDesc>,
    pub tail: u8,
    pub trace_events: Vec<TraceEvent>,
}

impl SliceMemory {
    pub fn new() -> Self {
        Self {
            tail: 0xFF,
            ..Self::default()
        }
    }

    pub fn add_u8(&mut self, data: Vec<u8>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeHighpBuffer::U8 { data, stride });
        id
    }

    pub fn add_u16(&mut self, data: Vec<u16>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeHighpBuffer::U16 { data, stride });
        id
    }

    pub fn add_u32(&mut self, data: Vec<u32>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeHighpBuffer::U32 { data, stride });
        id
    }

    pub fn add_u64(&mut self, data: Vec<u64>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeHighpBuffer::U64 { data, stride });
        id
    }

    pub fn add_f32x4(&mut self, data: Vec<[f32; 4]>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeHighpBuffer::F32x4 { data, stride });
        id
    }

    pub fn add_gather_u8(&mut self, desc: GatherDesc, data: Vec<u8>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeHighpGather::U8 { desc, data });
        id
    }

    pub fn add_gather_u16(&mut self, desc: GatherDesc, data: Vec<u16>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeHighpGather::U16 { desc, data });
        id
    }

    pub fn add_gather_u32(&mut self, desc: GatherDesc, data: Vec<u32>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeHighpGather::U32 { desc, data });
        id
    }

    pub fn add_gather_u64(&mut self, desc: GatherDesc, data: Vec<u64>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeHighpGather::U64 { desc, data });
        id
    }

    pub fn add_gather_f32x4(&mut self, desc: GatherDesc, data: Vec<[f32; 4]>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeHighpGather::F32x4 { desc, data });
        id
    }

    /// Allocate a zeroed byte buffer for SkSL slots and return its `buf_idx` and base `ptr_id`.
    pub fn add_slot_buffer(&mut self, num_bytes: usize) -> (usize, usize) {
        let buf_idx = self.slot_bufs.len();
        self.slot_bufs.push(vec![0u8; num_bytes]);
        let ptr_id = self.slot_ptrs.len();
        self.slot_ptrs.push((buf_idx, 0));
        (buf_idx, ptr_id)
    }

    /// Create a `ptr_id` pointing at `byte_off` inside an existing `slot_bufs[buf_idx]`.
    pub fn add_slot_subptr(&mut self, buf_idx: usize, byte_off: usize) -> usize {
        let ptr_id = self.slot_ptrs.len();
        self.slot_ptrs.push((buf_idx, byte_off));
        ptr_id
    }

    pub fn add_matrix(&mut self, vals: &[f32]) -> usize {
        let mut arr = [0.0f32; 20];
        let n = vals.len().min(20);
        arr[..n].copy_from_slice(&vals[..n]);
        let id = self.matrices.len();
        self.matrices.push(arr);
        id
    }

    pub fn add_transfer_fn(&mut self, tf: TransferFn) -> usize {
        let id = self.transfer_fns.len();
        self.transfer_fns.push(tf);
        id
    }

    pub fn u8_slice(&self, mem_id: usize) -> &[u8] {
        match &self.buffers[mem_id] {
            SafeHighpBuffer::U8 { data, .. } => data,
            _ => panic!("expected U8 buffer"),
        }
    }

    pub fn u16_slice(&self, mem_id: usize) -> &[u16] {
        match &self.buffers[mem_id] {
            SafeHighpBuffer::U16 { data, .. } => data,
            _ => panic!("expected U16 buffer"),
        }
    }

    pub fn u32_slice(&self, mem_id: usize) -> &[u32] {
        match &self.buffers[mem_id] {
            SafeHighpBuffer::U32 { data, .. } => data,
            _ => panic!("expected U32 buffer"),
        }
    }

    pub fn u64_slice(&self, mem_id: usize) -> &[u64] {
        match &self.buffers[mem_id] {
            SafeHighpBuffer::U64 { data, .. } => data,
            _ => panic!("expected U64 buffer"),
        }
    }

    pub fn f32x4_slice(&self, mem_id: usize) -> &[[f32; 4]] {
        match &self.buffers[mem_id] {
            SafeHighpBuffer::F32x4 { data, .. } => data,
            _ => panic!("expected F32x4 buffer"),
        }
    }
}

impl HighpMemory for SliceMemory {
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u8; HIGHP_N]) {
        *out = [0; HIGHP_N];
        if let SafeHighpBuffer::U8 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            out[..count].copy_from_slice(&data[base..base + count]);
        }
    }

    fn store_u8(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u8; HIGHP_N],
    ) {
        if let SafeHighpBuffer::U8 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            data[base..base + count].copy_from_slice(&vals[..count]);
        }
    }

    fn load_u16(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u16; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpBuffer::U16 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            out[..count].copy_from_slice(&data[base..base + count]);
        }
    }

    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; HIGHP_N],
    ) {
        if let SafeHighpBuffer::U16 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            data[base..base + count].copy_from_slice(&vals[..count]);
        }
    }

    fn load_u32(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpBuffer::U32 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            out[..count].copy_from_slice(&data[base..base + count]);
        }
    }

    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; HIGHP_N],
    ) {
        if let SafeHighpBuffer::U32 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            data[base..base + count].copy_from_slice(&vals[..count]);
        }
    }

    fn load_u64(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        out: &mut [u64; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpBuffer::U64 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            out[..count].copy_from_slice(&data[base..base + count]);
        }
    }

    fn load_u16x2(
        &self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &mut [u16; HIGHP_N],
        g: &mut [u16; HIGHP_N],
    ) {
        *r = [0; HIGHP_N];
        *g = [0; HIGHP_N];
        if let SafeHighpBuffer::U32 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            for i in 0..count {
                let px = data[base + i];
                r[i] = (px & 0xFFFF) as u16;
                g[i] = (px >> 16) as u16;
            }
        }
    }

    fn store_u16x2(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        r: &[u16; HIGHP_N],
        g: &[u16; HIGHP_N],
    ) {
        if let SafeHighpBuffer::U32 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = (r[i] as u32) | ((g[i] as u32) << 16);
            }
        }
    }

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
        *r = [0; HIGHP_N];
        *g = [0; HIGHP_N];
        *b = [0; HIGHP_N];
        *a = [0; HIGHP_N];
        if let SafeHighpBuffer::U64 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            for i in 0..count {
                let px = data[base + i];
                r[i] = (px & 0xFFFF) as u16;
                g[i] = ((px >> 16) & 0xFFFF) as u16;
                b[i] = ((px >> 32) & 0xFFFF) as u16;
                a[i] = ((px >> 48) & 0xFFFF) as u16;
            }
        }
    }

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
        if let SafeHighpBuffer::U64 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = (r[i] as u64)
                    | ((g[i] as u64) << 16)
                    | ((b[i] as u64) << 32)
                    | ((a[i] as u64) << 48);
            }
        }
    }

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
        *r = [0.0; HIGHP_N];
        *g = [0.0; HIGHP_N];
        *b = [0.0; HIGHP_N];
        *a = [0.0; HIGHP_N];
        if let SafeHighpBuffer::F32x4 { data, stride } = &self.buffers[mem_id] {
            let base = dy * stride + dx;
            for i in 0..count {
                let px = data[base + i];
                r[i] = px[0];
                g[i] = px[1];
                b[i] = px[2];
                a[i] = px[3];
            }
        }
    }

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
        if let SafeHighpBuffer::F32x4 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = [r[i], g[i], b[i], a[i]];
            }
        }
    }

    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        match &self.gathers[gather_id] {
            SafeHighpGather::U8 { desc, .. }
            | SafeHighpGather::U16 { desc, .. }
            | SafeHighpGather::U32 { desc, .. }
            | SafeHighpGather::U64 { desc, .. }
            | SafeHighpGather::F32x4 { desc, .. } => *desc,
        }
    }

    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u8; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpGather::U8 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u16; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpGather::U16 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpGather::U32 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

    fn gather_u64(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u64; HIGHP_N],
    ) {
        *out = [0; HIGHP_N];
        if let SafeHighpGather::U64 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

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
        if let SafeHighpGather::F32x4 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                let px = data[ix[i] as usize];
                r[i] = px[0];
                g[i] = px[1];
                b[i] = px[2];
                a[i] = px[3];
            }
        }
    }

    fn gradient_stop_count(&self, grad_id: usize) -> usize {
        self.gradients[grad_id].stop_count
    }

    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32 {
        self.gradients[grad_id].ts[stop]
    }

    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]) {
        let g = &self.gradients[grad_id];
        (
            [
                g.factors[0][idx],
                g.factors[1][idx],
                g.factors[2][idx],
                g.factors[3][idx],
            ],
            [
                g.biases[0][idx],
                g.biases[1][idx],
                g.biases[2][idx],
                g.biases[3][idx],
            ],
        )
    }

    fn gradient_2stop(&self, grad2_id: usize) -> ([f32; 4], [f32; 4]) {
        self.gradients_2stop[grad2_id]
    }

    fn table_lookup(&self, table_id: usize, channel: usize, idx: u32) -> u8 {
        self.tables[table_id].tables[channel][idx as usize]
    }

    fn perlin_params(&self, perlin_id: usize) -> PerlinNoiseParams {
        self.perlins[perlin_id].params
    }

    fn perlin_lattice(&self, perlin_id: usize, idx: u8) -> u8 {
        self.perlins[perlin_id].lattice[idx as usize]
    }

    fn perlin_noise_u32(&self, perlin_id: usize, channel: usize, idx: u8) -> u32 {
        self.perlins[perlin_id].noise_u32[channel][idx as usize]
    }

    fn sampler_load(&self, sampler_id: usize, field: SamplerField) -> [f32; HIGHP_N] {
        let s = &self.samplers[sampler_id];
        match field {
            SamplerField::X => s.x,
            SamplerField::Y => s.y,
            SamplerField::Fx => s.fx,
            SamplerField::Fy => s.fy,
            SamplerField::ScaleX => s.scalex,
            SamplerField::ScaleY => s.scaley,
            SamplerField::Wx0 => s.wx[0],
            SamplerField::Wx1 => s.wx[1],
            SamplerField::Wx2 => s.wx[2],
            SamplerField::Wx3 => s.wx[3],
            SamplerField::Wy0 => s.wy[0],
            SamplerField::Wy1 => s.wy[1],
            SamplerField::Wy2 => s.wy[2],
            SamplerField::Wy3 => s.wy[3],
        }
    }

    fn sampler_store(&mut self, sampler_id: usize, field: SamplerField, val: [f32; HIGHP_N]) {
        let s = &mut self.samplers[sampler_id];
        match field {
            SamplerField::X => s.x = val,
            SamplerField::Y => s.y = val,
            SamplerField::Fx => s.fx = val,
            SamplerField::Fy => s.fy = val,
            SamplerField::ScaleX => s.scalex = val,
            SamplerField::ScaleY => s.scaley = val,
            SamplerField::Wx0 => s.wx[0] = val,
            SamplerField::Wx1 => s.wx[1] = val,
            SamplerField::Wx2 => s.wx[2] = val,
            SamplerField::Wx3 => s.wx[3] = val,
            SamplerField::Wy0 => s.wy[0] = val,
            SamplerField::Wy1 => s.wy[1] = val,
            SamplerField::Wy2 => s.wy[2] = val,
            SamplerField::Wy3 => s.wy[3] = val,
        }
    }

    fn sampler_weights(&self, sampler_id: usize) -> [f32; 16] {
        self.samplers[sampler_id].weights
    }

    fn mipmap_load(&self, mipmap_id: usize, field: MipmapField) -> [f32; HIGHP_N] {
        let m = &self.mipmaps[mipmap_id];
        match field {
            MipmapField::X => m.x,
            MipmapField::Y => m.y,
            MipmapField::R => m.r,
            MipmapField::G => m.g,
            MipmapField::B => m.b,
            MipmapField::A => m.a,
        }
    }

    fn mipmap_store(&mut self, mipmap_id: usize, field: MipmapField, val: [f32; HIGHP_N]) {
        let m = &mut self.mipmaps[mipmap_id];
        match field {
            MipmapField::X => m.x = val,
            MipmapField::Y => m.y = val,
            MipmapField::R => m.r = val,
            MipmapField::G => m.g = val,
            MipmapField::B => m.b = val,
            MipmapField::A => m.a = val,
        }
    }

    fn mipmap_params(&self, mipmap_id: usize) -> (f32, f32, f32) {
        let m = &self.mipmaps[mipmap_id];
        (m.scale_x, m.scale_y, m.lower_weight)
    }

    fn decal_xy_params(&self, decal_id: usize) -> (f32, f32, f32, f32) {
        self.decals[decal_id]
    }

    fn matrix_f32(&self, mat_id: usize) -> [f32; 20] {
        self.matrices[mat_id]
    }

    fn transfer_fn(&self, tf_id: usize) -> TransferFn {
        self.transfer_fns[tf_id]
    }

    fn invoke_callback(
        &mut self,
        cb_id: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    ) {
        let f = self.callbacks[cb_id];
        f(r, g, b, a);
    }

    fn load_slot(&self, ptr_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        let (buf_idx, base) = self.slot_ptrs[ptr_id];
        let buf = &self.slot_bufs[buf_idx];
        let off = base + byte_off;
        let mut out = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            let p = off + i * 4;
            out[i] = u32::from_ne_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]);
        }
        out
    }

    fn store_slot(&mut self, ptr_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        let (buf_idx, base) = self.slot_ptrs[ptr_id];
        let buf = &mut self.slot_bufs[buf_idx];
        let off = base + byte_off;
        for i in 0..HIGHP_N {
            let bytes = val[i].to_ne_bytes();
            let p = off + i * 4;
            buf[p..p + 4].copy_from_slice(&bytes);
        }
    }

    fn load_scalar_u32(&self, ptr_id: usize, byte_off: usize) -> u32 {
        let (buf_idx, base) = self.slot_ptrs[ptr_id];
        let buf = &self.slot_bufs[buf_idx];
        let p = base + byte_off;
        u32::from_ne_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]])
    }

    fn gather_slot_u32(
        &self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
    ) -> [u32; HIGHP_N] {
        let (buf_idx, base) = self.slot_ptrs[ptr_id];
        let buf = &self.slot_bufs[buf_idx];
        let off = base + byte_off;
        let mut out = [0u32; HIGHP_N];
        for i in 0..HIGHP_N {
            let p = off + (indices[i] as usize) * 4;
            out[i] = u32::from_ne_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]);
        }
        out
    }

    fn scatter_slot_masked_u32(
        &mut self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
        vals: &[u32; HIGHP_N],
        mask: &[i32; HIGHP_N],
    ) {
        let (buf_idx, base) = self.slot_ptrs[ptr_id];
        let buf = &mut self.slot_bufs[buf_idx];
        let off = base + byte_off;
        for i in 0..HIGHP_N {
            if mask[i] < 0 {
                let p = off + (indices[i] as usize) * 4;
                buf[p..p + 4].copy_from_slice(&vals[i].to_ne_bytes());
            }
        }
    }

    fn shuffle_desc(&self, shuffle_id: usize) -> ShuffleDesc {
        self.shuffles[shuffle_id]
    }

    fn swizzle_copy_desc(&self, swiz_id: usize) -> SwizzleCopyDesc {
        self.swizzle_copies[swiz_id]
    }

    fn indirect_desc(&self, indirect_id: usize) -> IndirectDesc {
        self.indirects[indirect_id]
    }

    fn trace_var_desc(&self, tv_id: usize) -> TraceVarDesc {
        self.trace_vars[tv_id]
    }

    fn set_tail(&mut self, tail: u8) {
        self.tail = tail;
    }

    fn read_tail(&self, _tail_id: usize) -> u8 {
        self.tail
    }

    fn trace_line(&mut self, _hook_id: usize, line_num: i32) {
        self.trace_events.push(TraceEvent::Line(line_num));
    }

    fn trace_var(&mut self, _hook_id: usize, slot: i32, val: i32) {
        self.trace_events.push(TraceEvent::Var(slot, val));
    }

    fn trace_enter(&mut self, _hook_id: usize, fn_idx: i32) {
        self.trace_events.push(TraceEvent::Enter(fn_idx));
    }

    fn trace_exit(&mut self, _hook_id: usize, fn_idx: i32) {
        self.trace_events.push(TraceEvent::Exit(fn_idx));
    }

    fn trace_scope(&mut self, _hook_id: usize, delta: i32) {
        self.trace_events.push(TraceEvent::Scope(delta));
    }
}
