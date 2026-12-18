//! Complete SkSL RasterPipeline VM bytecode executor (`SK_RASTER_PIPELINE_OPS_SKSL`),
//! matching `src/opts/SkRasterPipeline_opts.h` lines 4300–5426 bit-for-bit.

use crate::math::{
    acos_f, approx_exp, approx_log, approx_log2, approx_pow2, approx_powf, asin_f, atan2_f, atan_f,
    ceil_f, clamp_01_f, cond_mask, cos_f, floor_f, if_then_else_i32, lerp_f, mad, max_f, min_f,
    nmad, sin_f, sqrt_f, tan_f,
};
use crate::memory::HighpMemory;
use crate::ops::{BinaryOpKind, TernaryOpKind, UnaryOpKind, HIGHP_N, SLOT_BYTES};
use crate::pipeline::{HighpRegs, SEED_IOTA};

#[inline(always)]
pub fn execution_mask(regs: &HighpRegs) -> [i32; HIGHP_N] {
    let mut out = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        out[i] = regs.a[i].to_bits() as i32;
    }
    out
}

#[inline(always)]
pub fn update_execution_mask(regs: &mut HighpRegs) {
    for i in 0..HIGHP_N {
        let bits = regs.r[i].to_bits() & regs.g[i].to_bits() & regs.b[i].to_bits();
        regs.a[i] = f32::from_bits(bits);
    }
}

#[inline(always)]
pub fn any_mask(m: &[i32; HIGHP_N]) -> bool {
    let mut acc = 0i32;
    for i in 0..HIGHP_N {
        acc |= m[i];
    }
    acc != 0
}

#[inline(always)]
pub fn all_mask(m: &[i32; HIGHP_N]) -> bool {
    let mut acc = -1i32;
    for i in 0..HIGHP_N {
        acc &= m[i];
    }
    acc == -1
}

// ============================================================================
// Lane masks & control flow
// ============================================================================

#[inline(always)]
pub fn init_lane_masks<M: HighpMemory>(mem: &M, tail_id: usize, regs: &mut HighpRegs) {
    let tail = mem.read_tail(tail_id) as u32;
    for i in 0..HIGHP_N {
        let f = f32::from_bits(cond_mask((i as u32) < tail) as u32);
        regs.r[i] = f;
        regs.g[i] = f;
        regs.b[i] = f;
        regs.a[i] = f;
    }
}

#[inline(always)]
pub fn store_device_xy01<M: HighpMemory>(mem: &mut M, ptr_id: usize, dx: usize, dy: usize) {
    let fdx = (dx as i32) as f32;
    let fdy = (dy as i32) as f32 + 0.5;
    let mut x = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        x[i] = fdx + SEED_IOTA[i];
    }
    mem.store_slot_f32(ptr_id, 0, x);
    mem.store_slot_f32(ptr_id, SLOT_BYTES, [fdy; HIGHP_N]);
    mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, [1.0; HIGHP_N]);
}

#[inline(always)]
pub fn exchange_src<M: HighpMemory>(mem: &mut M, ptr_id: usize, regs: &mut HighpRegs) {
    let nr = mem.load_slot_f32(ptr_id, 0);
    let ng = mem.load_slot_f32(ptr_id, SLOT_BYTES);
    let nb = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
    let na = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
    mem.store_slot_f32(ptr_id, 0, regs.r);
    mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.g);
    mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, regs.b);
    mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, regs.a);
    regs.r = nr;
    regs.g = ng;
    regs.b = nb;
    regs.a = na;
}

#[inline(always)]
pub fn load_condition_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    regs.r = mem.load_slot_f32(ptr_id, 0);
    update_execution_mask(regs);
}

#[inline(always)]
pub fn store_condition_mask<M: HighpMemory>(mem: &mut M, ptr_id: usize, regs: &HighpRegs) {
    mem.store_slot_f32(ptr_id, 0, regs.r);
}

#[inline(always)]
pub fn merge_condition_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    let m0 = mem.load_slot(ptr_id, 0);
    let m1 = mem.load_slot(ptr_id, SLOT_BYTES);
    for i in 0..HIGHP_N {
        regs.r[i] = f32::from_bits(m0[i] & m1[i]);
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn merge_inv_condition_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    let m0 = mem.load_slot(ptr_id, 0);
    let m1 = mem.load_slot(ptr_id, SLOT_BYTES);
    for i in 0..HIGHP_N {
        regs.r[i] = f32::from_bits(m0[i] & !m1[i]);
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn load_loop_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    regs.g = mem.load_slot_f32(ptr_id, 0);
    update_execution_mask(regs);
}

#[inline(always)]
pub fn store_loop_mask<M: HighpMemory>(mem: &mut M, ptr_id: usize, regs: &HighpRegs) {
    mem.store_slot_f32(ptr_id, 0, regs.g);
}

#[inline(always)]
pub fn mask_off_loop_mask(regs: &mut HighpRegs) {
    for i in 0..HIGHP_N {
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() & !regs.a[i].to_bits());
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn reenable_loop_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    let m = mem.load_slot(ptr_id, 0);
    for i in 0..HIGHP_N {
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() | m[i]);
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn merge_loop_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    let m = mem.load_slot(ptr_id, 0);
    for i in 0..HIGHP_N {
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() & m[i]);
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn continue_op<M: HighpMemory>(mem: &mut M, ptr_id: usize, regs: &mut HighpRegs) {
    let mut cont = mem.load_slot(ptr_id, 0);
    for i in 0..HIGHP_N {
        let exec = regs.a[i].to_bits();
        cont[i] |= exec;
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() & !exec);
    }
    mem.store_slot(ptr_id, 0, cont);
    update_execution_mask(regs);
}

#[inline(always)]
pub fn case_op<M: HighpMemory>(
    mem: &mut M,
    expected_value: i32,
    offset: u32,
    regs: &mut HighpRegs,
) {
    let base_id = regs.base_id;
    let off = offset as usize;
    let actual = mem.load_base_slot_i32(base_id, off);
    let mut default_mask = mem.load_base_slot(base_id, off + SLOT_BYTES);
    for i in 0..HIGHP_N {
        let matches = cond_mask(actual[i] == expected_value) as u32;
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() | matches);
        default_mask[i] &= !matches;
    }
    update_execution_mask(regs);
    mem.store_base_slot(base_id, off + SLOT_BYTES, default_mask);
}

#[inline(always)]
pub fn load_return_mask<M: HighpMemory>(mem: &M, ptr_id: usize, regs: &mut HighpRegs) {
    regs.b = mem.load_slot_f32(ptr_id, 0);
    update_execution_mask(regs);
}

#[inline(always)]
pub fn store_return_mask<M: HighpMemory>(mem: &mut M, ptr_id: usize, regs: &HighpRegs) {
    mem.store_slot_f32(ptr_id, 0, regs.b);
}

#[inline(always)]
pub fn mask_off_return_mask(regs: &mut HighpRegs) {
    for i in 0..HIGHP_N {
        regs.b[i] = f32::from_bits(regs.b[i].to_bits() & !regs.a[i].to_bits());
    }
    update_execution_mask(regs);
}

#[inline(always)]
pub fn branch_if_all_lanes_active<M: HighpMemory>(
    mem: &M,
    offset: i32,
    tail_id: usize,
    regs: &HighpRegs,
) -> isize {
    let tail = mem.read_tail(tail_id) as u32;
    let exec = execution_mask(regs);
    let mut combined = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        combined[i] = exec[i] | cond_mask(tail <= (i as u32));
    }
    if all_mask(&combined) {
        offset as isize
    } else {
        1
    }
}

#[inline(always)]
pub fn branch_if_any_lanes_active(offset: i32, regs: &HighpRegs) -> isize {
    let exec = execution_mask(regs);
    if any_mask(&exec) {
        offset as isize
    } else {
        1
    }
}

#[inline(always)]
pub fn branch_if_no_lanes_active(offset: i32, regs: &HighpRegs) -> isize {
    let exec = execution_mask(regs);
    if any_mask(&exec) {
        1
    } else {
        offset as isize
    }
}

#[inline(always)]
pub fn branch_if_no_active_lanes_eq<M: HighpMemory>(
    mem: &M,
    offset: i32,
    value: i32,
    ptr_id: usize,
    regs: &HighpRegs,
) -> isize {
    let exec = execution_mask(regs);
    let vals = mem.load_slot_i32(ptr_id, 0);
    let mut m = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        m[i] = cond_mask(vals[i] == value) & exec[i];
    }
    if any_mask(&m) {
        1
    } else {
        offset as isize
    }
}

// ============================================================================
// Copy / splat / swizzle / shuffle / indirect
// ============================================================================

#[inline(always)]
pub fn copy_uniform<M: HighpMemory>(mem: &mut M, dst_ptr_id: usize, src_ptr_id: usize, count: u8) {
    match count {
        1 => {
            let v0 = mem.load_scalar_u32(src_ptr_id, 0);
            mem.store_slot(dst_ptr_id, 0, [v0; HIGHP_N]);
        }
        2 => {
            let v0 = mem.load_scalar_u32(src_ptr_id, 0);
            let v1 = mem.load_scalar_u32(src_ptr_id, 4);
            mem.store_slot(dst_ptr_id, 0, [v0; HIGHP_N]);
            mem.store_slot(dst_ptr_id, SLOT_BYTES, [v1; HIGHP_N]);
        }
        3 => {
            let v0 = mem.load_scalar_u32(src_ptr_id, 0);
            let v1 = mem.load_scalar_u32(src_ptr_id, 4);
            let v2 = mem.load_scalar_u32(src_ptr_id, 8);
            mem.store_slot(dst_ptr_id, 0, [v0; HIGHP_N]);
            mem.store_slot(dst_ptr_id, SLOT_BYTES, [v1; HIGHP_N]);
            mem.store_slot(dst_ptr_id, 2 * SLOT_BYTES, [v2; HIGHP_N]);
        }
        4 => {
            let v0 = mem.load_scalar_u32(src_ptr_id, 0);
            let v1 = mem.load_scalar_u32(src_ptr_id, 4);
            let v2 = mem.load_scalar_u32(src_ptr_id, 8);
            let v3 = mem.load_scalar_u32(src_ptr_id, 12);
            mem.store_slot(dst_ptr_id, 0, [v0; HIGHP_N]);
            mem.store_slot(dst_ptr_id, SLOT_BYTES, [v1; HIGHP_N]);
            mem.store_slot(dst_ptr_id, 2 * SLOT_BYTES, [v2; HIGHP_N]);
            mem.store_slot(dst_ptr_id, 3 * SLOT_BYTES, [v3; HIGHP_N]);
        }
        _ => {
            for k in 0..(count as usize) {
                let v = mem.load_scalar_u32(src_ptr_id, k * 4);
                mem.store_slot(dst_ptr_id, k * SLOT_BYTES, [v; HIGHP_N]);
            }
        }
    }
}

#[inline(always)]
pub fn splat_constant<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    value: i32,
    dst: u32,
    count: u8,
) {
    mem.splat_base_constant(base_id, dst as usize, value as u32, count);
}

#[inline(always)]
pub fn copy_slots_unmasked<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    src: u32,
    count: u8,
) {
    mem.copy_base_slots_unmasked(base_id, dst as usize, src as usize, count);
}

#[inline(always)]
pub fn copy_immutables_unmasked<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    src: u32,
    count: u8,
) {
    mem.copy_base_immutables_unmasked(base_id, dst as usize, src as usize, count);
}

#[inline(always)]
pub fn copy_slots_masked<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    src: u32,
    count: u8,
    regs: &HighpRegs,
) {
    mem.copy_base_slots_masked(base_id, dst as usize, src as usize, count, &regs.a);
}

#[inline(always)]
pub fn swizzle_slots<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    offsets: [u8; 4],
    count: u8,
) {
    mem.swizzle_base_slots(base_id, dst as usize, offsets, count);
}

#[cold]
#[inline(never)]
pub fn shuffle<M: HighpMemory>(mem: &mut M, shuffle_id: usize) {
    let desc = mem.shuffle_desc(shuffle_id);
    let mut scratch = [[0u32; HIGHP_N]; 16];
    let n = desc.count.min(16);
    for k in 0..n {
        scratch[k] = mem.load_slot(desc.ptr_id, desc.offsets[k] as usize);
    }
    for k in 0..n {
        mem.store_slot(desc.ptr_id, k * SLOT_BYTES, scratch[k]);
    }
}

#[inline(always)]
pub fn swizzle_copy_masked<M: HighpMemory>(
    mem: &mut M,
    swiz_id: usize,
    count: u8,
    regs: &HighpRegs,
) {
    let desc = mem.swizzle_copy_desc(swiz_id);
    let mask = execution_mask(regs);
    for k in 0..(count as usize) {
        let s = mem.load_slot_i32(desc.src_ptr_id, k * SLOT_BYTES);
        let d_off = desc.offsets[k] as usize;
        let mut d = mem.load_slot_i32(desc.dst_ptr_id, d_off);
        for i in 0..HIGHP_N {
            d[i] = if_then_else_i32(mask[i], s[i], d[i]);
        }
        mem.store_slot_i32(desc.dst_ptr_id, d_off, d);
    }
}

#[cold]
#[inline(never)]
pub fn copy_from_indirect_unmasked<M: HighpMemory>(mem: &mut M, indirect_id: usize) {
    let desc = mem.indirect_desc(indirect_id);
    let mut offsets = mem.load_slot(desc.indirect_offset_ptr_id, 0);
    for i in 0..HIGHP_N {
        offsets[i] = offsets[i]
            .min(desc.indirect_limit)
            .wrapping_mul(HIGHP_N as u32)
            .wrapping_add(i as u32);
    }
    for s in 0..(desc.slots as usize) {
        let gathered = mem.gather_slot_u32(desc.src_ptr_id, s * SLOT_BYTES, &offsets);
        mem.store_slot(desc.dst_ptr_id, s * SLOT_BYTES, gathered);
    }
}

#[cold]
#[inline(never)]
pub fn copy_from_indirect_uniform_unmasked<M: HighpMemory>(mem: &mut M, indirect_id: usize) {
    let desc = mem.indirect_desc(indirect_id);
    let mut offsets = mem.load_slot(desc.indirect_offset_ptr_id, 0);
    for i in 0..HIGHP_N {
        offsets[i] = offsets[i].min(desc.indirect_limit);
    }
    for s in 0..(desc.slots as usize) {
        let gathered = mem.gather_slot_u32(desc.src_ptr_id, s * 4, &offsets);
        mem.store_slot(desc.dst_ptr_id, s * SLOT_BYTES, gathered);
    }
}

#[cold]
#[inline(never)]
pub fn copy_to_indirect_masked<M: HighpMemory>(
    mem: &mut M,
    indirect_id: usize,
    regs: &HighpRegs,
) {
    let desc = mem.indirect_desc(indirect_id);
    let mut offsets = mem.load_slot(desc.indirect_offset_ptr_id, 0);
    for i in 0..HIGHP_N {
        offsets[i] = offsets[i]
            .min(desc.indirect_limit)
            .wrapping_mul(HIGHP_N as u32)
            .wrapping_add(i as u32);
    }
    let mask = execution_mask(regs);
    for s in 0..(desc.slots as usize) {
        let vals = mem.load_slot(desc.src_ptr_id, s * SLOT_BYTES);
        mem.scatter_slot_masked_u32(desc.dst_ptr_id, s * SLOT_BYTES, &offsets, &vals, &mask);
    }
}

#[cold]
#[inline(never)]
pub fn swizzle_copy_to_indirect_masked<M: HighpMemory>(
    mem: &mut M,
    indirect_id: usize,
    regs: &HighpRegs,
) {
    let desc = mem.indirect_desc(indirect_id);
    let mut offsets = mem.load_slot(desc.indirect_offset_ptr_id, 0);
    for i in 0..HIGHP_N {
        offsets[i] = offsets[i]
            .min(desc.indirect_limit)
            .wrapping_mul(HIGHP_N as u32)
            .wrapping_add(i as u32);
    }
    let mask = execution_mask(regs);
    for s in 0..(desc.slots as usize) {
        let vals = mem.load_slot(desc.src_ptr_id, s * SLOT_BYTES);
        let d_off = desc.offsets[s] as usize;
        mem.scatter_slot_masked_u32(desc.dst_ptr_id, d_off, &offsets, &vals, &mask);
    }
}

// ============================================================================
// Unary operations (`match kind` hoisted outside slot loop, zero closure bloat)
// ============================================================================

macro_rules! unary_loop {
    ($mem:expr, $ptr_id:expr, $count:expr, |$src:ident| $body:expr) => {{
        let n = $count as usize;
        let mut k = 0usize;
        while k < n {
            let off = k * SLOT_BYTES;
            let $src = $mem.load_slot($ptr_id, off);
            let mut dst = [0u32; HIGHP_N];
            for i in 0..HIGHP_N {
                let s = $src[i];
                dst[i] = {
                    let $src = s;
                    $body
                };
            }
            $mem.store_slot($ptr_id, off, dst);
            k += 1;
        }
    }};
}

#[inline(always)]
fn exec_unary_cold_impl<M: HighpMemory>(
    mem: &mut M,
    kind: UnaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    match kind {
        UnaryOpKind::SinFloat => unary_loop!(mem, ptr_id, count, |s| sin_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::CosFloat => unary_loop!(mem, ptr_id, count, |s| cos_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::TanFloat => unary_loop!(mem, ptr_id, count, |s| tan_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::AsinFloat => unary_loop!(mem, ptr_id, count, |s| asin_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::AcosFloat => unary_loop!(mem, ptr_id, count, |s| acos_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::AtanFloat => unary_loop!(mem, ptr_id, count, |s| atan_f(f32::from_bits(s)).to_bits()),
        UnaryOpKind::ExpFloat => unary_loop!(mem, ptr_id, count, |s| approx_exp(f32::from_bits(s)).to_bits()),
        UnaryOpKind::Exp2Float => unary_loop!(mem, ptr_id, count, |s| approx_pow2(f32::from_bits(s)).to_bits()),
        UnaryOpKind::LogFloat => unary_loop!(mem, ptr_id, count, |s| approx_log(f32::from_bits(s)).to_bits()),
        UnaryOpKind::Log2Float => unary_loop!(mem, ptr_id, count, |s| approx_log2(f32::from_bits(s)).to_bits()),
        _ => {}
    }
}

#[cold]
#[inline(never)]
fn exec_unary_cold_scalar<M: HighpMemory>(
    mem: &mut M,
    kind: UnaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    exec_unary_cold_impl(mem, kind, ptr_id, count);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn exec_unary_cold_avx2<M: HighpMemory>(
    mem: &mut M,
    kind: UnaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    exec_unary_cold_impl(mem, kind, ptr_id, count);
}

#[inline(always)]
fn exec_unary_hot<M: HighpMemory>(
    mem: &mut M,
    kind: UnaryOpKind,
    ptr_id: usize,
    count: u8,
) -> bool {
    match kind {
        UnaryOpKind::CastToFloatFromInt => {
            unary_loop!(mem, ptr_id, count, |s| ((s as i32) as f32).to_bits());
        }
        UnaryOpKind::CastToFloatFromUint => {
            unary_loop!(mem, ptr_id, count, |s| (s as f32).to_bits());
        }
        UnaryOpKind::CastToIntFromFloat => {
            unary_loop!(mem, ptr_id, count, |s| (f32::from_bits(s) as i32) as u32);
        }
        UnaryOpKind::CastToUintFromFloat => {
            unary_loop!(mem, ptr_id, count, |s| f32::from_bits(s) as u32);
        }
        UnaryOpKind::AbsInt => {
            unary_loop!(mem, ptr_id, count, |s| (s as i32).wrapping_abs() as u32);
        }
        UnaryOpKind::FloorFloat => {
            unary_loop!(mem, ptr_id, count, |s| floor_f(f32::from_bits(s)).to_bits());
        }
        UnaryOpKind::CeilFloat => {
            unary_loop!(mem, ptr_id, count, |s| ceil_f(f32::from_bits(s)).to_bits());
        }
        UnaryOpKind::InvsqrtFloat => {
            let n = count as usize;
            let mut k = 0usize;
            while k < n {
                let off = k * SLOT_BYTES;
                let f = mem.load_slot_f32(ptr_id, off);
                let r = mem.rsqrt_8(f);
                mem.store_slot_f32(ptr_id, off, r);
                k += 1;
            }
        }
        UnaryOpKind::SqrtFloat => {
            unary_loop!(mem, ptr_id, count, |s| sqrt_f(f32::from_bits(s)).to_bits());
        }
        _ => return false,
    }
    true
}

#[inline(always)]
pub fn exec_unary_slot<M: HighpMemory>(mem: &mut M, kind: UnaryOpKind, ptr_id: usize, count: u8) {
    if !exec_unary_hot(mem, kind, ptr_id, count) {
        exec_unary_cold_scalar(mem, kind, ptr_id, count);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
pub fn exec_unary_slot_avx2<M: HighpMemory>(
    mem: &mut M,
    kind: UnaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    if !exec_unary_hot(mem, kind, ptr_id, count) {
        exec_unary_cold_avx2(mem, kind, ptr_id, count);
    }
}

// ============================================================================
// Matrix inverse (`inverse_mat2`, `inverse_mat3`, `inverse_mat4`)
// ============================================================================

#[inline(always)]
fn inverse_mat2_impl<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let a00 = mem.load_slot_f32(ptr_id, 0);
    let a01 = mem.load_slot_f32(ptr_id, SLOT_BYTES);
    let a10 = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
    let a11 = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
    let mut det = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        det[i] = nmad(a01[i], a10[i], a00[i] * a11[i]);
    }
    let invdet = mem.rcp_precise_8(det);
    let mut o0 = [0.0f32; HIGHP_N];
    let mut o1 = [0.0f32; HIGHP_N];
    let mut o2 = [0.0f32; HIGHP_N];
    let mut o3 = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let id = invdet[i];
        o0[i] = id * a11[i];
        o1[i] = -id * a01[i];
        o2[i] = -id * a10[i];
        o3[i] = id * a00[i];
    }
    mem.store_slot_f32(ptr_id, 0, o0);
    mem.store_slot_f32(ptr_id, SLOT_BYTES, o1);
    mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, o2);
    mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, o3);
}

#[cold]
#[inline(never)]
pub fn inverse_mat2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat2_impl(mem, ptr_id);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn inverse_mat2_avx2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat2_impl(mem, ptr_id);
}

#[inline(always)]
fn inverse_mat3_impl<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let mut m = [[0.0f32; HIGHP_N]; 9];
    for k in 0..9 {
        m[k] = mem.load_slot_f32(ptr_id, k * SLOT_BYTES);
    }
    let mut b01 = [0.0f32; HIGHP_N];
    let mut b11 = [0.0f32; HIGHP_N];
    let mut b21 = [0.0f32; HIGHP_N];
    let mut det = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let (a00, a01, a02) = (m[0][i], m[1][i], m[2][i]);
        let (a10, a11, a12) = (m[3][i], m[4][i], m[5][i]);
        let (a20, a21, a22) = (m[6][i], m[7][i], m[8][i]);

        b01[i] = nmad(a12, a21, a22 * a11);
        b11[i] = nmad(a22, a10, a12 * a20);
        b21[i] = nmad(a11, a20, a21 * a10);
        det[i] = mad(a00, b01[i], mad(a01, b11[i], a02 * b21[i]));
    }
    let invdet = mem.rcp_precise_8(det);
    let mut out = [[0.0f32; HIGHP_N]; 9];
    for i in 0..HIGHP_N {
        let (a00, a01, a02) = (m[0][i], m[1][i], m[2][i]);
        let (a10, a11, a12) = (m[3][i], m[4][i], m[5][i]);
        let (a20, a21, a22) = (m[6][i], m[7][i], m[8][i]);
        let id = invdet[i];

        out[0][i] = id * b01[i];
        out[1][i] = id * nmad(a22, a01, a02 * a21);
        out[2][i] = id * nmad(a02, a11, a12 * a01);
        out[3][i] = id * b11[i];
        out[4][i] = id * nmad(a02, a20, a22 * a00);
        out[5][i] = id * nmad(a12, a00, a02 * a10);
        out[6][i] = id * b21[i];
        out[7][i] = id * nmad(a21, a00, a01 * a20);
        out[8][i] = id * nmad(a01, a10, a11 * a00);
    }
    for k in 0..9 {
        mem.store_slot_f32(ptr_id, k * SLOT_BYTES, out[k]);
    }
}

#[cold]
#[inline(never)]
pub fn inverse_mat3<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat3_impl(mem, ptr_id);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn inverse_mat3_avx2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat3_impl(mem, ptr_id);
}

#[inline(always)]
fn inverse_mat4_impl<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let mut m = [[0.0f32; HIGHP_N]; 16];
    for k in 0..16 {
        m[k] = mem.load_slot_f32(ptr_id, k * SLOT_BYTES);
    }
    let mut b = [[0.0f32; HIGHP_N]; 12];
    let mut det = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let (a00, a01, a02, a03) = (m[0][i], m[1][i], m[2][i], m[3][i]);
        let (a10, a11, a12, a13) = (m[4][i], m[5][i], m[6][i], m[7][i]);
        let (a20, a21, a22, a23) = (m[8][i], m[9][i], m[10][i], m[11][i]);
        let (a30, a31, a32, a33) = (m[12][i], m[13][i], m[14][i], m[15][i]);

        b[0][i] = nmad(a01, a10, a00 * a11);
        b[1][i] = nmad(a02, a10, a00 * a12);
        b[2][i] = nmad(a03, a10, a00 * a13);
        b[3][i] = nmad(a02, a11, a01 * a12);
        b[4][i] = nmad(a03, a11, a01 * a13);
        b[5][i] = nmad(a03, a12, a02 * a13);
        b[6][i] = nmad(a21, a30, a20 * a31);
        b[7][i] = nmad(a22, a30, a20 * a32);
        b[8][i] = nmad(a23, a30, a20 * a33);
        b[9][i] = nmad(a22, a31, a21 * a32);
        b[10][i] = nmad(a23, a31, a21 * a33);
        b[11][i] = nmad(a23, a32, a22 * a33);
        det[i] = mad(b[0][i], b[11][i], b[5][i] * b[6][i])
            + mad(b[2][i], b[9][i], b[3][i] * b[8][i])
            - mad(b[1][i], b[10][i], b[4][i] * b[7][i]);
    }
    let invdet = mem.rcp_precise_8(det);
    let mut out = [[0.0f32; HIGHP_N]; 16];
    for i in 0..HIGHP_N {
        let (a00, a01, a02, a03) = (m[0][i], m[1][i], m[2][i], m[3][i]);
        let (a10, a11, a12, a13) = (m[4][i], m[5][i], m[6][i], m[7][i]);
        let (a20, a21, a22, a23) = (m[8][i], m[9][i], m[10][i], m[11][i]);
        let (a30, a31, a32, a33) = (m[12][i], m[13][i], m[14][i], m[15][i]);
        let id = invdet[i];

        let b00 = b[0][i] * id;
        let b01 = b[1][i] * id;
        let b02 = b[2][i] * id;
        let b03 = b[3][i] * id;
        let b04 = b[4][i] * id;
        let b05 = b[5][i] * id;
        let b06 = b[6][i] * id;
        let b07 = b[7][i] * id;
        let b08 = b[8][i] * id;
        let b09 = b[9][i] * id;
        let b10 = b[10][i] * id;
        let b11 = b[11][i] * id;

        out[0][i] = mad(a13, b09, nmad(a12, b10, a11 * b11));
        out[1][i] = nmad(a03, b09, nmad(a01, b11, a02 * b10));
        out[2][i] = mad(a33, b03, nmad(a32, b04, a31 * b05));
        out[3][i] = nmad(a23, b03, nmad(a21, b05, a22 * b04));
        out[4][i] = nmad(a13, b07, nmad(a10, b11, a12 * b08));
        out[5][i] = mad(a03, b07, nmad(a02, b08, a00 * b11));
        out[6][i] = nmad(a33, b01, nmad(a30, b05, a32 * b02));
        out[7][i] = mad(a23, b01, nmad(a22, b02, a20 * b05));
        out[8][i] = mad(a13, b06, nmad(a11, b08, a10 * b10));
        out[9][i] = nmad(a03, b06, nmad(a00, b10, a01 * b08));
        out[10][i] = mad(a33, b00, nmad(a31, b02, a30 * b04));
        out[11][i] = nmad(a23, b00, nmad(a20, b04, a21 * b02));
        out[12][i] = nmad(a12, b06, nmad(a10, b09, a11 * b07));
        out[13][i] = mad(a02, b06, nmad(a01, b07, a00 * b09));
        out[14][i] = nmad(a32, b00, nmad(a30, b03, a31 * b01));
        out[15][i] = mad(a22, b00, nmad(a21, b01, a20 * b03));
    }
    for k in 0..16 {
        mem.store_slot_f32(ptr_id, k * SLOT_BYTES, out[k]);
    }
}

#[cold]
#[inline(never)]
pub fn inverse_mat4<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat4_impl(mem, ptr_id);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn inverse_mat4_avx2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    inverse_mat4_impl(mem, ptr_id);
}

// ============================================================================
// Binary operations (`match kind` hoisted OUTSIDE slot loops, 1..=4 unrolled!)
// ============================================================================

#[inline(always)]
fn bin_add_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (f32::from_bits(dst[i]) + f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_add_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (dst[i] as i32).wrapping_add(src[i] as i32) as u32;
    }
}
#[inline(always)]
fn bin_sub_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (f32::from_bits(dst[i]) - f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_sub_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (dst[i] as i32).wrapping_sub(src[i] as i32) as u32;
    }
}
#[inline(always)]
fn bin_mul_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (f32::from_bits(dst[i]) * f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_mul_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (dst[i] as i32).wrapping_mul(src[i] as i32) as u32;
    }
}
#[inline(always)]
fn bin_div_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (f32::from_bits(dst[i]) / f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_div_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        let d = dst[i] as i32;
        let s = src[i] as i32;
        let r = if s == 0 || (d == i32::MIN && s == -1) {
            i32::MIN
        } else {
            d / s
        };
        dst[i] = r as u32;
    }
}
#[inline(always)]
fn bin_div_u(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        let d = dst[i];
        let s = src[i];
        dst[i] = if s == 0 { 0x8000_0000 } else { d / s };
    }
}
#[inline(always)]
fn bin_and_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] &= src[i];
    }
}
#[inline(always)]
fn bin_or_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] |= src[i];
    }
}
#[inline(always)]
fn bin_xor_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] ^= src[i];
    }
}
#[inline(always)]
fn bin_mod_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        let d = f32::from_bits(dst[i]);
        let s = f32::from_bits(src[i]);
        dst[i] = nmad(s, floor_f(d / s), d).to_bits();
    }
}
#[inline(always)]
fn bin_min_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = min_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_min_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (dst[i] as i32).min(src[i] as i32) as u32;
    }
}
#[inline(always)]
fn bin_min_u(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = dst[i].min(src[i]);
    }
}
#[inline(always)]
fn bin_max_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = max_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_max_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = (dst[i] as i32).max(src[i] as i32) as u32;
    }
}
#[inline(always)]
fn bin_max_u(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = dst[i].max(src[i]);
    }
}
#[inline(always)]
fn bin_cmplt_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(f32::from_bits(dst[i]) < f32::from_bits(src[i])) as u32;
    }
}
#[inline(always)]
fn bin_cmplt_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask((dst[i] as i32) < (src[i] as i32)) as u32;
    }
}
#[inline(always)]
fn bin_cmplt_u(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(dst[i] < src[i]) as u32;
    }
}
#[inline(always)]
fn bin_cmple_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(f32::from_bits(dst[i]) <= f32::from_bits(src[i])) as u32;
    }
}
#[inline(always)]
fn bin_cmple_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask((dst[i] as i32) <= (src[i] as i32)) as u32;
    }
}
#[inline(always)]
fn bin_cmple_u(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(dst[i] <= src[i]) as u32;
    }
}
#[inline(always)]
fn bin_cmpeq_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(f32::from_bits(dst[i]) == f32::from_bits(src[i])) as u32;
    }
}
#[inline(always)]
fn bin_cmpeq_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(dst[i] == src[i]) as u32;
    }
}
#[inline(always)]
fn bin_cmpne_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(f32::from_bits(dst[i]) != f32::from_bits(src[i])) as u32;
    }
}
#[inline(always)]
fn bin_cmpne_i(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = cond_mask(dst[i] != src[i]) as u32;
    }
}
#[inline(always)]
fn bin_atan2_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = atan2_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
    }
}
#[inline(always)]
fn bin_pow_f(dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        dst[i] = approx_powf(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
    }
}

/// Unrolled 1..=4 adjacent binary op helper: eliminates dynamic outer loops so LLVM
/// never emits multi-kilobyte runtime alias checks, keeping YMM ops straight-line!
macro_rules! bin_adj_1to4 {
    ($mem:expr, $ptr_id:expr, $count:expr, $op:ident) => {{
        let n = $count as usize;
        let delta = n * SLOT_BYTES;
        let mut d0 = $mem.load_slot($ptr_id, 0);
        let s0 = $mem.load_slot($ptr_id, delta);
        $op(&mut d0, &s0);
        $mem.store_slot($ptr_id, 0, d0);
        if n > 1 {
            let mut d1 = $mem.load_slot($ptr_id, SLOT_BYTES);
            let s1 = $mem.load_slot($ptr_id, SLOT_BYTES + delta);
            $op(&mut d1, &s1);
            $mem.store_slot($ptr_id, SLOT_BYTES, d1);
            if n > 2 {
                let mut d2 = $mem.load_slot($ptr_id, 2 * SLOT_BYTES);
                let s2 = $mem.load_slot($ptr_id, 2 * SLOT_BYTES + delta);
                $op(&mut d2, &s2);
                $mem.store_slot($ptr_id, 2 * SLOT_BYTES, d2);
                if n > 3 {
                    let mut d3 = $mem.load_slot($ptr_id, 3 * SLOT_BYTES);
                    let s3 = $mem.load_slot($ptr_id, 3 * SLOT_BYTES + delta);
                    $op(&mut d3, &s3);
                    $mem.store_slot($ptr_id, 3 * SLOT_BYTES, d3);
                }
            }
        }
    }};
}

macro_rules! bin_imm_1to4 {
    ($mem:expr, $base_id:expr, $src:expr, $dst_off:expr, $count:expr, $op:ident) => {{
        let base = $dst_off as usize;
        let n = $count as usize;
        let mut d0 = $mem.load_base_slot($base_id, base);
        $op(&mut d0, $src);
        $mem.store_base_slot($base_id, base, d0);
        if n > 1 {
            let mut d1 = $mem.load_base_slot($base_id, base + SLOT_BYTES);
            $op(&mut d1, $src);
            $mem.store_base_slot($base_id, base + SLOT_BYTES, d1);
            if n > 2 {
                let mut d2 = $mem.load_base_slot($base_id, base + 2 * SLOT_BYTES);
                $op(&mut d2, $src);
                $mem.store_base_slot($base_id, base + 2 * SLOT_BYTES, d2);
                if n > 3 {
                    let mut d3 = $mem.load_base_slot($base_id, base + 3 * SLOT_BYTES);
                    $op(&mut d3, $src);
                    $mem.store_base_slot($base_id, base + 3 * SLOT_BYTES, d3);
                }
            }
        }
    }};
}

macro_rules! bin_packed_loop {
    ($mem:expr, $base_id:expr, $dst_off:expr, $src_off:expr, $op:ident) => {{
        let mut d = $dst_off as usize;
        let mut s = $src_off as usize;
        let end = s;
        loop {
            let mut dst = $mem.load_base_slot($base_id, d);
            let src = $mem.load_base_slot($base_id, s);
            $op(&mut dst, &src);
            $mem.store_base_slot($base_id, d, dst);
            d += SLOT_BYTES;
            s += SLOT_BYTES;
            if d >= end {
                break;
            }
        }
    }};
}

#[inline(always)]
fn exec_binary_adj_other_impl<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    match kind {
        BinaryOpKind::AddInt => bin_adj_1to4!(mem, ptr_id, count, bin_add_i),
        BinaryOpKind::SubInt => bin_adj_1to4!(mem, ptr_id, count, bin_sub_i),
        BinaryOpKind::MulInt => bin_adj_1to4!(mem, ptr_id, count, bin_mul_i),
        BinaryOpKind::BitwiseAndInt => bin_adj_1to4!(mem, ptr_id, count, bin_and_i),
        BinaryOpKind::BitwiseOrInt => bin_adj_1to4!(mem, ptr_id, count, bin_or_i),
        BinaryOpKind::BitwiseXorInt => bin_adj_1to4!(mem, ptr_id, count, bin_xor_i),
        BinaryOpKind::MinInt => bin_adj_1to4!(mem, ptr_id, count, bin_min_i),
        BinaryOpKind::MinUint => bin_adj_1to4!(mem, ptr_id, count, bin_min_u),
        BinaryOpKind::MaxInt => bin_adj_1to4!(mem, ptr_id, count, bin_max_i),
        BinaryOpKind::MaxUint => bin_adj_1to4!(mem, ptr_id, count, bin_max_u),
        BinaryOpKind::CmpltInt => bin_adj_1to4!(mem, ptr_id, count, bin_cmplt_i),
        BinaryOpKind::CmpltUint => bin_adj_1to4!(mem, ptr_id, count, bin_cmplt_u),
        BinaryOpKind::CmpleInt => bin_adj_1to4!(mem, ptr_id, count, bin_cmple_i),
        BinaryOpKind::CmpleUint => bin_adj_1to4!(mem, ptr_id, count, bin_cmple_u),
        BinaryOpKind::CmpeqInt => bin_adj_1to4!(mem, ptr_id, count, bin_cmpeq_i),
        BinaryOpKind::CmpneInt => bin_adj_1to4!(mem, ptr_id, count, bin_cmpne_i),
        BinaryOpKind::DivInt => bin_adj_1to4!(mem, ptr_id, count, bin_div_i),
        BinaryOpKind::DivUint => bin_adj_1to4!(mem, ptr_id, count, bin_div_u),
        BinaryOpKind::ModFloat => bin_adj_1to4!(mem, ptr_id, count, bin_mod_f),
        BinaryOpKind::Atan2Float => bin_adj_1to4!(mem, ptr_id, count, bin_atan2_f),
        BinaryOpKind::PowFloat => bin_adj_1to4!(mem, ptr_id, count, bin_pow_f),
        _ => {}
    }
}

#[cold]
#[inline(never)]
fn exec_binary_adj_other_scalar<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    exec_binary_adj_other_impl(mem, kind, ptr_id, count);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn exec_binary_adj_other_avx2<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    exec_binary_adj_other_impl(mem, kind, ptr_id, count);
}

#[inline(always)]
fn exec_binary_adjacent_hot<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) -> bool {
    match kind {
        BinaryOpKind::AddFloat => bin_adj_1to4!(mem, ptr_id, count, bin_add_f),
        BinaryOpKind::SubFloat => bin_adj_1to4!(mem, ptr_id, count, bin_sub_f),
        BinaryOpKind::MulFloat => bin_adj_1to4!(mem, ptr_id, count, bin_mul_f),
        BinaryOpKind::DivFloat => bin_adj_1to4!(mem, ptr_id, count, bin_div_f),
        BinaryOpKind::MinFloat => bin_adj_1to4!(mem, ptr_id, count, bin_min_f),
        BinaryOpKind::MaxFloat => bin_adj_1to4!(mem, ptr_id, count, bin_max_f),
        BinaryOpKind::CmpltFloat => bin_adj_1to4!(mem, ptr_id, count, bin_cmplt_f),
        BinaryOpKind::CmpleFloat => bin_adj_1to4!(mem, ptr_id, count, bin_cmple_f),
        BinaryOpKind::CmpeqFloat => bin_adj_1to4!(mem, ptr_id, count, bin_cmpeq_f),
        BinaryOpKind::CmpneFloat => bin_adj_1to4!(mem, ptr_id, count, bin_cmpne_f),
        _ => return false,
    }
    true
}

#[inline(always)]
pub fn exec_binary_adjacent<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    if !exec_binary_adjacent_hot(mem, kind, ptr_id, count) {
        exec_binary_adj_other_scalar(mem, kind, ptr_id, count);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
pub fn exec_binary_adjacent_avx2<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    if !exec_binary_adjacent_hot(mem, kind, ptr_id, count) {
        exec_binary_adj_other_avx2(mem, kind, ptr_id, count);
    }
}

#[inline(always)]
fn exec_binary_packed_impl<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    dst_off: u32,
    src_off: u32,
) {
    match kind {
        BinaryOpKind::AddFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_add_f),
        BinaryOpKind::SubFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_sub_f),
        BinaryOpKind::MulFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_mul_f),
        BinaryOpKind::DivFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_div_f),
        BinaryOpKind::MinFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_min_f),
        BinaryOpKind::MaxFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_max_f),
        BinaryOpKind::AddInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_add_i),
        BinaryOpKind::SubInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_sub_i),
        BinaryOpKind::MulInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_mul_i),
        BinaryOpKind::DivInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_div_i),
        BinaryOpKind::DivUint => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_div_u),
        BinaryOpKind::BitwiseAndInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_and_i),
        BinaryOpKind::BitwiseOrInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_or_i),
        BinaryOpKind::BitwiseXorInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_xor_i),
        BinaryOpKind::ModFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_mod_f),
        BinaryOpKind::MinInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_min_i),
        BinaryOpKind::MinUint => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_min_u),
        BinaryOpKind::MaxInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_max_i),
        BinaryOpKind::MaxUint => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_max_u),
        BinaryOpKind::CmpltFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmplt_f),
        BinaryOpKind::CmpltInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmplt_i),
        BinaryOpKind::CmpltUint => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmplt_u),
        BinaryOpKind::CmpleFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmple_f),
        BinaryOpKind::CmpleInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmple_i),
        BinaryOpKind::CmpleUint => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmple_u),
        BinaryOpKind::CmpeqFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmpeq_f),
        BinaryOpKind::CmpeqInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmpeq_i),
        BinaryOpKind::CmpneFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmpne_f),
        BinaryOpKind::CmpneInt => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_cmpne_i),
        BinaryOpKind::Atan2Float => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_atan2_f),
        BinaryOpKind::PowFloat => bin_packed_loop!(mem, base_id, dst_off, src_off, bin_pow_f),
    }
}

#[inline(never)]
pub fn exec_binary_packed<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    dst_off: u32,
    src_off: u32,
) {
    exec_binary_packed_impl(mem, base_id, kind, dst_off, src_off);
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn exec_binary_packed_avx2<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    dst_off: u32,
    src_off: u32,
) {
    exec_binary_packed_impl(mem, base_id, kind, dst_off, src_off);
}

#[inline(always)]
fn exec_binary_imm_other_impl<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) {
    let src = [value as u32; HIGHP_N];
    match kind {
        BinaryOpKind::AddInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_add_i),
        BinaryOpKind::SubInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_sub_i),
        BinaryOpKind::MulInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_mul_i),
        BinaryOpKind::BitwiseAndInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_and_i),
        BinaryOpKind::BitwiseOrInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_or_i),
        BinaryOpKind::BitwiseXorInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_xor_i),
        BinaryOpKind::MinInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_min_i),
        BinaryOpKind::MinUint => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_min_u),
        BinaryOpKind::MaxInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_max_i),
        BinaryOpKind::MaxUint => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_max_u),
        BinaryOpKind::CmpltInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmplt_i),
        BinaryOpKind::CmpltUint => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmplt_u),
        BinaryOpKind::CmpleInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmple_i),
        BinaryOpKind::CmpleUint => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmple_u),
        BinaryOpKind::CmpeqInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmpeq_i),
        BinaryOpKind::CmpneInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmpne_i),
        BinaryOpKind::DivInt => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_div_i),
        BinaryOpKind::DivUint => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_div_u),
        BinaryOpKind::ModFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_mod_f),
        BinaryOpKind::Atan2Float => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_atan2_f),
        BinaryOpKind::PowFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_pow_f),
        _ => {}
    }
}

#[cold]
#[inline(never)]
fn exec_binary_imm_other_scalar<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) {
    exec_binary_imm_other_impl(mem, base_id, kind, value, dst_off, count);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn exec_binary_imm_other_avx2<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) {
    exec_binary_imm_other_impl(mem, base_id, kind, value, dst_off, count);
}

#[inline(always)]
fn exec_binary_imm_hot<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) -> bool {
    let src = [value as u32; HIGHP_N];
    match kind {
        BinaryOpKind::AddFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_add_f),
        BinaryOpKind::SubFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_sub_f),
        BinaryOpKind::MulFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_mul_f),
        BinaryOpKind::DivFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_div_f),
        BinaryOpKind::MinFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_min_f),
        BinaryOpKind::MaxFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_max_f),
        BinaryOpKind::CmpltFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmplt_f),
        BinaryOpKind::CmpleFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmple_f),
        BinaryOpKind::CmpeqFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmpeq_f),
        BinaryOpKind::CmpneFloat => bin_imm_1to4!(mem, base_id, &src, dst_off, count, bin_cmpne_f),
        _ => return false,
    }
    true
}

#[inline(always)]
pub fn exec_binary_imm<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) {
    if !exec_binary_imm_hot(mem, base_id, kind, value, dst_off, count) {
        exec_binary_imm_other_scalar(mem, base_id, kind, value, dst_off, count);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
pub fn exec_binary_imm_avx2<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    value: i32,
    dst_off: u32,
    count: u8,
) {
    if !exec_binary_imm_hot(mem, base_id, kind, value, dst_off, count) {
        exec_binary_imm_other_avx2(mem, base_id, kind, value, dst_off, count);
    }
}

// ============================================================================
// Dot product, matrix multiply, refract
// ============================================================================

#[inline(always)]
pub fn dot_floats<M: HighpMemory>(mem: &mut M, ptr_id: usize, count: u8) {
    mem.slot_dot_f32(ptr_id, count);
}

#[inline(always)]
pub fn matrix_multiply<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    left_cols: u8,
    left_rows: u8,
    right_cols: u8,
    _right_rows: u8,
) {
    let n = left_cols as usize;
    let out_cols = right_cols as usize;
    let out_rows = left_rows as usize;

    let result_base = dst as usize;
    let left_base = result_base + (out_cols * out_rows) * SLOT_BYTES;
    let right_base = left_base + (n * out_rows) * SLOT_BYTES;

    let mut res_off = result_base;
    for c in 0..out_cols {
        for r in 0..out_rows {
            let mut left_off = left_base + r * SLOT_BYTES;
            let mut right_off = right_base + (c * n) * SLOT_BYTES;

            let lv0 = mem.load_base_slot_f32(base_id, left_off);
            let rv0 = mem.load_base_slot_f32(base_id, right_off);
            let mut elem = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                elem[i] = lv0[i] * rv0[i];
            }
            for _ in 1..n {
                left_off += out_rows * SLOT_BYTES;
                right_off += SLOT_BYTES;
                let lv = mem.load_base_slot_f32(base_id, left_off);
                let rv = mem.load_base_slot_f32(base_id, right_off);
                for i in 0..HIGHP_N {
                    elem[i] = mad(lv[i], rv[i], elem[i]);
                }
            }
            mem.store_base_slot_f32(base_id, res_off, elem);
            res_off += SLOT_BYTES;
        }
    }
}

#[inline(always)]
fn refract_4_floats_impl<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let inc = [
        mem.load_slot_f32(ptr_id, 0),
        mem.load_slot_f32(ptr_id, SLOT_BYTES),
        mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES),
        mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES),
    ];
    let norm = [
        mem.load_slot_f32(ptr_id, 4 * SLOT_BYTES),
        mem.load_slot_f32(ptr_id, 5 * SLOT_BYTES),
        mem.load_slot_f32(ptr_id, 6 * SLOT_BYTES),
        mem.load_slot_f32(ptr_id, 7 * SLOT_BYTES),
    ];
    let eta = mem.load_slot_f32(ptr_id, 8 * SLOT_BYTES);

    let mut dot_ni = [0.0f32; HIGHP_N];
    let mut k = [0.0f32; HIGHP_N];
    let mut sqrt_k = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        dot_ni[i] = mad(
            norm[0][i],
            inc[0][i],
            mad(
                norm[1][i],
                inc[1][i],
                mad(norm[2][i], inc[2][i], norm[3][i] * inc[3][i]),
            ),
        );
        let one_minus_dot2 = nmad(dot_ni[i], dot_ni[i], 1.0);
        k[i] = nmad(eta[i] * eta[i], one_minus_dot2, 1.0);
        sqrt_k[i] = sqrt_f(k[i]);
    }

    for idx in 0..4 {
        let mut out = [0.0f32; HIGHP_N];
        for i in 0..HIGHP_N {
            out[i] = if k[i] >= 0.0 {
                nmad(
                    mad(eta[i], dot_ni[i], sqrt_k[i]),
                    norm[idx][i],
                    eta[i] * inc[idx][i],
                )
            } else {
                0.0
            };
        }
        mem.store_slot_f32(ptr_id, idx * SLOT_BYTES, out);
    }
}

#[cold]
#[inline(never)]
pub fn refract_4_floats<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    refract_4_floats_impl(mem, ptr_id);
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn refract_4_floats_avx2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    refract_4_floats_impl(mem, ptr_id);
}

// ============================================================================
// Ternary operations (`mix_float`, `mix_int`, `smoothstep`) — `match kind` hoisted!
// ============================================================================

#[inline(always)]
fn tern_mix_f(a: &mut [u32; HIGHP_N], x: &[u32; HIGHP_N], y: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        a[i] = lerp_f(
            f32::from_bits(x[i]),
            f32::from_bits(y[i]),
            f32::from_bits(a[i]),
        )
        .to_bits();
    }
}

#[inline(always)]
fn tern_mix_i(a: &mut [u32; HIGHP_N], x: &[u32; HIGHP_N], y: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        a[i] = if_then_else_i32(a[i] as i32, y[i] as i32, x[i] as i32) as u32;
    }
}

#[inline(always)]
fn tern_smoothstep_f(a: &mut [u32; HIGHP_N], x: &[u32; HIGHP_N], y: &[u32; HIGHP_N]) {
    for i in 0..HIGHP_N {
        let edge0 = f32::from_bits(a[i]);
        let edge1 = f32::from_bits(x[i]);
        let xv = f32::from_bits(y[i]);
        let t = clamp_01_f((xv - edge0) / (edge1 - edge0));
        a[i] = (t * t * nmad(2.0, t, 3.0)).to_bits();
    }
}

macro_rules! tern_adj_1to4 {
    ($mem:expr, $ptr_id:expr, $count:expr, $op:ident) => {{
        let n = $count as usize;
        let delta = n * SLOT_BYTES;
        let mut a0 = $mem.load_slot($ptr_id, 0);
        let x0 = $mem.load_slot($ptr_id, delta);
        let y0 = $mem.load_slot($ptr_id, 2 * delta);
        $op(&mut a0, &x0, &y0);
        $mem.store_slot($ptr_id, 0, a0);
        if n > 1 {
            let mut a1 = $mem.load_slot($ptr_id, SLOT_BYTES);
            let x1 = $mem.load_slot($ptr_id, SLOT_BYTES + delta);
            let y1 = $mem.load_slot($ptr_id, SLOT_BYTES + 2 * delta);
            $op(&mut a1, &x1, &y1);
            $mem.store_slot($ptr_id, SLOT_BYTES, a1);
            if n > 2 {
                let mut a2 = $mem.load_slot($ptr_id, 2 * SLOT_BYTES);
                let x2 = $mem.load_slot($ptr_id, 2 * SLOT_BYTES + delta);
                let y2 = $mem.load_slot($ptr_id, 2 * SLOT_BYTES + 2 * delta);
                $op(&mut a2, &x2, &y2);
                $mem.store_slot($ptr_id, 2 * SLOT_BYTES, a2);
                if n > 3 {
                    let mut a3 = $mem.load_slot($ptr_id, 3 * SLOT_BYTES);
                    let x3 = $mem.load_slot($ptr_id, 3 * SLOT_BYTES + delta);
                    let y3 = $mem.load_slot($ptr_id, 3 * SLOT_BYTES + 2 * delta);
                    $op(&mut a3, &x3, &y3);
                    $mem.store_slot($ptr_id, 3 * SLOT_BYTES, a3);
                }
            }
        }
    }};
}

#[inline(always)]
pub fn exec_ternary_adjacent<M: HighpMemory>(
    mem: &mut M,
    kind: TernaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    match kind {
        TernaryOpKind::MixFloat => tern_adj_1to4!(mem, ptr_id, count, tern_mix_f),
        TernaryOpKind::MixInt => tern_adj_1to4!(mem, ptr_id, count, tern_mix_i),
        TernaryOpKind::SmoothstepFloat => tern_adj_1to4!(mem, ptr_id, count, tern_smoothstep_f),
    }
}

macro_rules! tern_packed_loop {
    ($mem:expr, $base_id:expr, $dst_off:expr, $delta:expr, $op:ident) => {{
        let d_bytes = $delta as usize;
        let count = d_bytes / SLOT_BYTES;
        let base = $dst_off as usize;
        let mut k = 0usize;
        while k < count {
            let off = base + k * SLOT_BYTES;
            let mut a = $mem.load_base_slot($base_id, off);
            let x = $mem.load_base_slot($base_id, off + d_bytes);
            let y = $mem.load_base_slot($base_id, off + 2 * d_bytes);
            $op(&mut a, &x, &y);
            $mem.store_base_slot($base_id, off, a);
            k += 1;
        }
    }};
}

#[inline(always)]
fn exec_ternary_packed_impl<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: TernaryOpKind,
    dst_off: u32,
    delta: u32,
) {
    match kind {
        TernaryOpKind::MixFloat => tern_packed_loop!(mem, base_id, dst_off, delta, tern_mix_f),
        TernaryOpKind::MixInt => tern_packed_loop!(mem, base_id, dst_off, delta, tern_mix_i),
        TernaryOpKind::SmoothstepFloat => {
            tern_packed_loop!(mem, base_id, dst_off, delta, tern_smoothstep_f);
        }
    }
}

#[inline(never)]
pub fn exec_ternary_packed<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: TernaryOpKind,
    dst_off: u32,
    delta: u32,
) {
    exec_ternary_packed_impl(mem, base_id, kind, dst_off, delta);
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
pub fn exec_ternary_packed_avx2<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: TernaryOpKind,
    dst_off: u32,
    delta: u32,
) {
    exec_ternary_packed_impl(mem, base_id, kind, dst_off, delta);
}

// ============================================================================
// Debug trace hooks (`trace_line`, `trace_var`, `trace_enter`, `trace_exit`, `trace_scope`)
// ============================================================================

#[cold]
#[inline(never)]
pub fn trace_line<M: HighpMemory>(
    mem: &mut M,
    mask_ptr_id: usize,
    hook_id: usize,
    line_number: i32,
    regs: &HighpRegs,
) {
    let exec = execution_mask(regs);
    let tm = mem.load_slot_i32(mask_ptr_id, 0);
    let mut combined = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        combined[i] = exec[i] & tm[i];
    }
    if any_mask(&combined) {
        mem.trace_line(hook_id, line_number);
    }
}

#[cold]
#[inline(never)]
pub fn trace_enter<M: HighpMemory>(
    mem: &mut M,
    mask_ptr_id: usize,
    hook_id: usize,
    func_idx: i32,
    regs: &HighpRegs,
) {
    let exec = execution_mask(regs);
    let tm = mem.load_slot_i32(mask_ptr_id, 0);
    let mut combined = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        combined[i] = exec[i] & tm[i];
    }
    if any_mask(&combined) {
        mem.trace_enter(hook_id, func_idx);
    }
}

#[cold]
#[inline(never)]
pub fn trace_exit<M: HighpMemory>(
    mem: &mut M,
    mask_ptr_id: usize,
    hook_id: usize,
    func_idx: i32,
    regs: &HighpRegs,
) {
    let exec = execution_mask(regs);
    let tm = mem.load_slot_i32(mask_ptr_id, 0);
    let mut combined = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        combined[i] = exec[i] & tm[i];
    }
    if any_mask(&combined) {
        mem.trace_exit(hook_id, func_idx);
    }
}

#[cold]
#[inline(never)]
pub fn trace_scope<M: HighpMemory>(
    mem: &mut M,
    mask_ptr_id: usize,
    hook_id: usize,
    delta: i32,
) {
    // Intentionally does NOT incorporate execution_mask() (see SkRasterPipeline_opts.h line 4487).
    let tm = mem.load_slot_i32(mask_ptr_id, 0);
    if any_mask(&tm) {
        mem.trace_scope(hook_id, delta);
    }
}

#[cold]
#[inline(never)]
pub fn trace_var<M: HighpMemory>(mem: &mut M, trace_var_id: usize, regs: &HighpRegs) {
    let desc = mem.trace_var_desc(trace_var_id);
    let exec = execution_mask(regs);
    let tm = mem.load_slot_i32(desc.trace_mask_ptr_id, 0);
    let mut mask = [0i32; HIGHP_N];
    for i in 0..HIGHP_N {
        mask[i] = exec[i] & tm[i];
    }
    if any_mask(&mask) {
        for lane in 0..HIGHP_N {
            if mask[lane] != 0 {
                let mut data_slot = 0usize;
                let mut slot_idx = desc.slot_idx;
                if let Some(ind_ptr) = desc.indirect_offset_ptr_id {
                    let ind_vec = mem.load_slot(ind_ptr, 0);
                    let ind_off = ind_vec[lane].min(desc.indirect_limit);
                    data_slot += ind_off as usize;
                    slot_idx += ind_off as i32;
                }
                for _ in 0..desc.num_slots {
                    let slot_vals = mem.load_slot_i32(desc.data_ptr_id, data_slot * SLOT_BYTES);
                    mem.trace_var(desc.hook_id, slot_idx, slot_vals[lane]);
                    slot_idx += 1;
                    data_slot += 1;
                }
                break;
            }
        }
    }
}
