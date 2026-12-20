//! Safe memory, gather, scratch, and gradient access abstraction for `lowp`.
//!
//! `skia-rs-raster-opts-lowp` is `#![forbid(unsafe_code)]`; `skia-rs-ffi` implements
//! `LowpMemory` over raw C++ `MemoryCtx` / `GatherCtx` / `GradientCtx` pointers,
//! while `SliceMemory` provides a 100% safe `Vec`-backed implementation for pure-Rust
//! callers and unit tests.

use crate::ops::{GatherDesc, LOWP_N};

/// Memory, texture gather, scratch slot, and gradient lookup interface used by
/// `run_pipeline` / `run_chunk`.
pub trait LowpMemory {
    /// Load `count` (`1..=16`) `u8` pixels at `(dx, dy)` into `out[0..count]` (zeroing `count..16`).
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]);
    /// Store `count` (`1..=16`) `u8` pixels (clamped to `255`) from `vals[0..count]` to `(dx, dy)`.
    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u16; LOWP_N]);

    /// Load `count` (`1..=16`) `u16` pixels at `(dx, dy)` into `out[0..count]` (zeroing `count..16`).
    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]);
    /// Store `count` (`1..=16`) `u16` pixels from `vals[0..count]` to `(dx, dy)`.
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; LOWP_N],
    );

    /// Load `count` (`1..=16`) `u32` pixels at `(dx, dy)` into `out[0..count]` (zeroing `count..16`).
    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; LOWP_N]);
    /// Store `count` (`1..=16`) `u32` pixels from `vals[0..count]` to `(dx, dy)`.
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; LOWP_N],
    );

    /// Return immutable metadata for a `GatherCtx`.
    fn gather_desc(&self, gather_id: usize) -> GatherDesc;

    /// Gather `count` `u8` texels at linear indices `ix[0..count]` into `out[0..count]`.
    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    );

    /// Gather `count` `u16` texels at linear indices `ix[0..count]` into `out[0..count]`.
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    );

    /// Gather `count` `u32` texels at linear indices `ix[0..count]` into `out[0..count]`.
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    );

    /// Gather `count` `u32` texels from a fixed scanline `row` at X offsets `ax[0..count]`.
    fn gather_u32_row(
        &self,
        gather_id: usize,
        row: i32,
        ax: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    );

    /// Load 16 `u16` lanes from a single-channel scratch buffer (`scale_native`, `lerp_native`, `check_decal_mask`).
    fn load_scratch_1(&self, scratch_id: usize, out: &mut [u16; LOWP_N]);
    /// Store 16 `u16` lanes to a single-channel scratch buffer (`store_src_a`, `decal_*`).
    fn store_scratch_1(&mut self, scratch_id: usize, vals: &[u16; LOWP_N]);

    /// Load 4x16 `u16` lanes from a 4-channel scratch buffer (`load_src`, `load_dst`).
    fn load_scratch_4(
        &self,
        scratch_id: usize,
        r: &mut [u16; LOWP_N],
        g: &mut [u16; LOWP_N],
        b: &mut [u16; LOWP_N],
        a: &mut [u16; LOWP_N],
    );

    /// Store 4x16 `u16` lanes to a 4-channel scratch buffer (`store_src`, `store_dst`).
    fn store_scratch_4(
        &mut self,
        scratch_id: usize,
        r: &[u16; LOWP_N],
        g: &[u16; LOWP_N],
        b: &[u16; LOWP_N],
        a: &[u16; LOWP_N],
    );

    /// Number of stops in a `GradientCtx`.
    fn gradient_stop_count(&self, grad_id: usize) -> usize;
    /// Threshold `ts[stop]` in a `GradientCtx`.
    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32;
    /// Lookup `(factors[0..4][idx], biases[0..4][idx])` in a `GradientCtx`.
    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]);

    /// Update the optional Skia `tailPointer` (`tail` during tail execution, `0xFF` afterwards).
    #[inline]
    fn set_tail(&mut self, _tail: u8) {}

    /// Reciprocal matching `lowp::rcp_precise(z)` (defaults to NEON `vrecpeq_f32` +
    /// 2 Newton-Raphson `vrecpsq_f32` steps on AArch64, exact IEEE `1.0 / z` on other
    /// targets; `skia-rs-ffi` overrides on x86_64 with `_mm_rcp_ps` + FMA Newton-Raphson
    /// to match `ml3::lowp::matrix_perspective` bit-for-bit).
    #[inline]
    fn rcp_precise(&self, z: &[f32; LOWP_N]) -> [f32; LOWP_N] {
        #[cfg(target_arch = "aarch64")]
        {
            crate::math::rcp_precise_16_neon(z)
        }
        #[cfg(not(target_arch = "aarch64"))]
        {
            let mut out = [0.0f32; LOWP_N];
            for i in 0..LOWP_N {
                out[i] = 1.0f32 / z[i];
            }
            out
        }
    }
}

/// Owned safe pixel buffer for `SliceMemory`.
#[derive(Debug, Clone)]
pub enum SafeBuffer {
    U8 { data: Vec<u8>, stride: usize },
    U16 { data: Vec<u16>, stride: usize },
    U32 { data: Vec<u32>, stride: usize },
}

/// Owned safe gather texture for `SliceMemory`.
#[derive(Debug, Clone)]
pub enum SafeGather {
    U8 { desc: GatherDesc, data: Vec<u8> },
    U16 { desc: GatherDesc, data: Vec<u16> },
    U32 { desc: GatherDesc, data: Vec<u32> },
}

/// Owned safe gradient table for `SliceMemory`.
#[derive(Debug, Clone)]
pub struct SafeGradient {
    pub stop_count: usize,
    pub factors: [Vec<f32>; 4],
    pub biases: [Vec<f32>; 4],
    pub ts: Vec<f32>,
}

/// 100% safe `Vec`-backed `LowpMemory` implementation for pure-Rust pipelines and tests.
#[derive(Debug, Default, Clone)]
pub struct SliceMemory {
    pub buffers: Vec<SafeBuffer>,
    pub gathers: Vec<SafeGather>,
    pub scratches: Vec<[u16; LOWP_N * 4]>,
    pub gradients: Vec<SafeGradient>,
    pub last_tail: Option<u8>,
}

impl SliceMemory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_u8(&mut self, data: Vec<u8>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeBuffer::U8 { data, stride });
        id
    }

    pub fn add_u16(&mut self, data: Vec<u16>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeBuffer::U16 { data, stride });
        id
    }

    pub fn add_u32(&mut self, data: Vec<u32>, stride: usize) -> usize {
        let id = self.buffers.len();
        self.buffers.push(SafeBuffer::U32 { data, stride });
        id
    }

    pub fn add_gather_u8(&mut self, desc: GatherDesc, data: Vec<u8>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeGather::U8 { desc, data });
        id
    }

    pub fn add_gather_u16(&mut self, desc: GatherDesc, data: Vec<u16>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeGather::U16 { desc, data });
        id
    }

    pub fn add_gather_u32(&mut self, desc: GatherDesc, data: Vec<u32>) -> usize {
        let id = self.gathers.len();
        self.gathers.push(SafeGather::U32 { desc, data });
        id
    }

    pub fn add_scratch(&mut self) -> usize {
        let id = self.scratches.len();
        self.scratches.push([0u16; LOWP_N * 4]);
        id
    }

    pub fn add_gradient(&mut self, grad: SafeGradient) -> usize {
        let id = self.gradients.len();
        self.gradients.push(grad);
        id
    }

    pub fn buf_u8(&self, id: usize) -> &[u8] {
        match &self.buffers[id] {
            SafeBuffer::U8 { data, .. } => data,
            _ => panic!("buffer {id} is not U8"),
        }
    }

    pub fn buf_u16(&self, id: usize) -> &[u16] {
        match &self.buffers[id] {
            SafeBuffer::U16 { data, .. } => data,
            _ => panic!("buffer {id} is not U16"),
        }
    }

    pub fn buf_u32(&self, id: usize) -> &[u32] {
        match &self.buffers[id] {
            SafeBuffer::U32 { data, .. } => data,
            _ => panic!("buffer {id} is not U32"),
        }
    }
}

impl LowpMemory for SliceMemory {
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        *out = [0; LOWP_N];
        if let SafeBuffer::U8 { data, stride } = &self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                out[i] = data[base + i] as u16;
            }
        }
    }

    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u16; LOWP_N]) {
        if let SafeBuffer::U8 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = vals[i].min(255) as u8;
            }
        }
    }

    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        *out = [0; LOWP_N];
        if let SafeBuffer::U16 { data, stride } = &self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                out[i] = data[base + i];
            }
        }
    }

    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; LOWP_N],
    ) {
        if let SafeBuffer::U16 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = vals[i];
            }
        }
    }

    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; LOWP_N]) {
        *out = [0; LOWP_N];
        if let SafeBuffer::U32 { data, stride } = &self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                out[i] = data[base + i];
            }
        }
    }

    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; LOWP_N],
    ) {
        if let SafeBuffer::U32 { data, stride } = &mut self.buffers[mem_id] {
            let base = dy * *stride + dx;
            for i in 0..count {
                data[base + i] = vals[i];
            }
        }
    }

    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        match &self.gathers[gather_id] {
            SafeGather::U8 { desc, .. }
            | SafeGather::U16 { desc, .. }
            | SafeGather::U32 { desc, .. } => *desc,
        }
    }

    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        if let SafeGather::U8 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize] as u16;
            }
        }
    }

    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        if let SafeGather::U16 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        if let SafeGather::U32 { data, .. } = &self.gathers[gather_id] {
            for i in 0..count {
                out[i] = data[ix[i] as usize];
            }
        }
    }

    fn gather_u32_row(
        &self,
        gather_id: usize,
        row: i32,
        ax: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        *out = [0; LOWP_N];
        if let SafeGather::U32 { desc, data } = &self.gathers[gather_id] {
            let base = (row as isize * desc.stride as isize) as usize;
            for i in 0..count {
                out[i] = data[base + ax[i] as usize];
            }
        }
    }

    fn load_scratch_1(&self, scratch_id: usize, out: &mut [u16; LOWP_N]) {
        out.copy_from_slice(&self.scratches[scratch_id][..LOWP_N]);
    }

    fn store_scratch_1(&mut self, scratch_id: usize, vals: &[u16; LOWP_N]) {
        self.scratches[scratch_id][..LOWP_N].copy_from_slice(vals);
    }

    fn load_scratch_4(
        &self,
        scratch_id: usize,
        r: &mut [u16; LOWP_N],
        g: &mut [u16; LOWP_N],
        b: &mut [u16; LOWP_N],
        a: &mut [u16; LOWP_N],
    ) {
        let s = &self.scratches[scratch_id];
        r.copy_from_slice(&s[0..LOWP_N]);
        g.copy_from_slice(&s[LOWP_N..2 * LOWP_N]);
        b.copy_from_slice(&s[2 * LOWP_N..3 * LOWP_N]);
        a.copy_from_slice(&s[3 * LOWP_N..4 * LOWP_N]);
    }

    fn store_scratch_4(
        &mut self,
        scratch_id: usize,
        r: &[u16; LOWP_N],
        g: &[u16; LOWP_N],
        b: &[u16; LOWP_N],
        a: &[u16; LOWP_N],
    ) {
        let s = &mut self.scratches[scratch_id];
        s[0..LOWP_N].copy_from_slice(r);
        s[LOWP_N..2 * LOWP_N].copy_from_slice(g);
        s[2 * LOWP_N..3 * LOWP_N].copy_from_slice(b);
        s[3 * LOWP_N..4 * LOWP_N].copy_from_slice(a);
    }

    fn gradient_stop_count(&self, grad_id: usize) -> usize {
        self.gradients[grad_id].stop_count
    }

    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32 {
        self.gradients[grad_id].ts[stop]
    }

    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]) {
        let g = &self.gradients[grad_id];
        let f = [
            g.factors[0][idx],
            g.factors[1][idx],
            g.factors[2][idx],
            g.factors[3][idx],
        ];
        let b = [
            g.biases[0][idx],
            g.biases[1][idx],
            g.biases[2][idx],
            g.biases[3][idx],
        ];
        (f, b)
    }

    fn set_tail(&mut self, tail: u8) {
        self.last_tail = Some(tail);
    }
}
