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
    let actual = mem.load_slot_i32(base_id, off);
    let mut default_mask = mem.load_slot(base_id, off + SLOT_BYTES);
    for i in 0..HIGHP_N {
        let matches = cond_mask(actual[i] == expected_value) as u32;
        regs.g[i] = f32::from_bits(regs.g[i].to_bits() | matches);
        default_mask[i] &= !matches;
    }
    update_execution_mask(regs);
    mem.store_slot(base_id, off + SLOT_BYTES, default_mask);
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
    for k in 0..(count as usize) {
        let v = mem.load_scalar_u32(src_ptr_id, k * 4);
        mem.store_slot(dst_ptr_id, k * SLOT_BYTES, [v; HIGHP_N]);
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
    let v = [value as u32; HIGHP_N];
    let dst_off = dst as usize;
    for k in 0..(count as usize) {
        mem.store_slot(base_id, dst_off + k * SLOT_BYTES, v);
    }
}

#[inline(always)]
pub fn copy_slots_unmasked<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    src: u32,
    count: u8,
) {
    let n = count as usize;
    let mut tmp = [[0u32; HIGHP_N]; 4];
    let src_off = src as usize;
    let dst_off = dst as usize;
    for k in 0..n {
        tmp[k] = mem.load_slot(base_id, src_off + k * SLOT_BYTES);
    }
    for k in 0..n {
        mem.store_slot(base_id, dst_off + k * SLOT_BYTES, tmp[k]);
    }
}

#[inline(always)]
pub fn copy_immutables_unmasked<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    src: u32,
    count: u8,
) {
    let n = count as usize;
    let mut vals = [0u32; 4];
    let src_off = src as usize;
    let dst_off = dst as usize;
    for k in 0..n {
        vals[k] = mem.load_scalar_u32(base_id, src_off + k * 4);
    }
    for k in 0..n {
        mem.store_slot(base_id, dst_off + k * SLOT_BYTES, [vals[k]; HIGHP_N]);
    }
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
    let mask = execution_mask(regs);
    let src_off = src as usize;
    let dst_off = dst as usize;
    for k in 0..(count as usize) {
        let s = mem.load_slot_i32(base_id, src_off + k * SLOT_BYTES);
        let mut d = mem.load_slot_i32(base_id, dst_off + k * SLOT_BYTES);
        for i in 0..HIGHP_N {
            d[i] = if_then_else_i32(mask[i], s[i], d[i]);
        }
        mem.store_slot_i32(base_id, dst_off + k * SLOT_BYTES, d);
    }
}

#[inline(always)]
pub fn swizzle_slots<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    dst: u32,
    offsets: [u8; 4],
    count: u8,
) {
    let n = count as usize;
    let dst_off = dst as usize;
    let mut scratch = [[0u32; HIGHP_N]; 4];
    for k in 0..n {
        scratch[k] = mem.load_slot(base_id, dst_off + offsets[k] as usize);
    }
    for k in 0..n {
        mem.store_slot(base_id, dst_off + k * SLOT_BYTES, scratch[k]);
    }
}

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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
// Unary operations
// ============================================================================

#[inline(always)]
pub fn exec_unary_slot<M: HighpMemory>(mem: &mut M, kind: UnaryOpKind, ptr_id: usize, count: u8) {
    for k in 0..(count as usize) {
        let off = k * SLOT_BYTES;
        let src = mem.load_slot(ptr_id, off);
        let mut dst = [0u32; HIGHP_N];
        match kind {
            UnaryOpKind::CastToFloatFromInt => {
                for i in 0..HIGHP_N {
                    dst[i] = ((src[i] as i32) as f32).to_bits();
                }
            }
            UnaryOpKind::CastToFloatFromUint => {
                for i in 0..HIGHP_N {
                    dst[i] = (src[i] as f32).to_bits();
                }
            }
            UnaryOpKind::CastToIntFromFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = (f32::from_bits(src[i]) as i32) as u32;
                }
            }
            UnaryOpKind::CastToUintFromFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = f32::from_bits(src[i]) as u32;
                }
            }
            UnaryOpKind::AbsInt => {
                for i in 0..HIGHP_N {
                    dst[i] = (src[i] as i32).wrapping_abs() as u32;
                }
            }
            UnaryOpKind::FloorFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = floor_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::CeilFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = ceil_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::InvsqrtFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = mem.rsqrt(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::SinFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = sin_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::CosFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = cos_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::TanFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = tan_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::AsinFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = asin_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::AcosFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = acos_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::AtanFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = atan_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::SqrtFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = sqrt_f(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::ExpFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = approx_exp(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::Exp2Float => {
                for i in 0..HIGHP_N {
                    dst[i] = approx_pow2(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::LogFloat => {
                for i in 0..HIGHP_N {
                    dst[i] = approx_log(f32::from_bits(src[i])).to_bits();
                }
            }
            UnaryOpKind::Log2Float => {
                for i in 0..HIGHP_N {
                    dst[i] = approx_log2(f32::from_bits(src[i])).to_bits();
                }
            }
        }
        mem.store_slot(ptr_id, off, dst);
    }
}

// ============================================================================
// Matrix inverse (`inverse_mat2`, `inverse_mat3`, `inverse_mat4`)
// ============================================================================

#[inline(always)]
pub fn inverse_mat2<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let a00 = mem.load_slot_f32(ptr_id, 0);
    let a01 = mem.load_slot_f32(ptr_id, SLOT_BYTES);
    let a10 = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
    let a11 = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
    let mut o0 = [0.0f32; HIGHP_N];
    let mut o1 = [0.0f32; HIGHP_N];
    let mut o2 = [0.0f32; HIGHP_N];
    let mut o3 = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let det = nmad(a01[i], a10[i], a00[i] * a11[i]);
        let invdet = mem.rcp_precise(det);
        o0[i] = invdet * a11[i];
        o1[i] = -invdet * a01[i];
        o2[i] = -invdet * a10[i];
        o3[i] = invdet * a00[i];
    }
    mem.store_slot_f32(ptr_id, 0, o0);
    mem.store_slot_f32(ptr_id, SLOT_BYTES, o1);
    mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, o2);
    mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, o3);
}

#[inline(always)]
pub fn inverse_mat3<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let mut m = [[0.0f32; HIGHP_N]; 9];
    for k in 0..9 {
        m[k] = mem.load_slot_f32(ptr_id, k * SLOT_BYTES);
    }
    let mut out = [[0.0f32; HIGHP_N]; 9];
    for i in 0..HIGHP_N {
        let (a00, a01, a02) = (m[0][i], m[1][i], m[2][i]);
        let (a10, a11, a12) = (m[3][i], m[4][i], m[5][i]);
        let (a20, a21, a22) = (m[6][i], m[7][i], m[8][i]);

        let b01 = nmad(a12, a21, a22 * a11);
        let b11 = nmad(a22, a10, a12 * a20);
        let b21 = nmad(a11, a20, a21 * a10);
        let det = mad(a00, b01, mad(a01, b11, a02 * b21));
        let invdet = mem.rcp_precise(det);

        out[0][i] = invdet * b01;
        out[1][i] = invdet * nmad(a22, a01, a02 * a21);
        out[2][i] = invdet * nmad(a02, a11, a12 * a01);
        out[3][i] = invdet * b11;
        out[4][i] = invdet * nmad(a02, a20, a22 * a00);
        out[5][i] = invdet * nmad(a12, a00, a02 * a10);
        out[6][i] = invdet * b21;
        out[7][i] = invdet * nmad(a21, a00, a01 * a20);
        out[8][i] = invdet * nmad(a01, a10, a11 * a00);
    }
    for k in 0..9 {
        mem.store_slot_f32(ptr_id, k * SLOT_BYTES, out[k]);
    }
}

#[inline(always)]
pub fn inverse_mat4<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
    let mut m = [[0.0f32; HIGHP_N]; 16];
    for k in 0..16 {
        m[k] = mem.load_slot_f32(ptr_id, k * SLOT_BYTES);
    }
    let mut out = [[0.0f32; HIGHP_N]; 16];
    for i in 0..HIGHP_N {
        let (a00, a01, a02, a03) = (m[0][i], m[1][i], m[2][i], m[3][i]);
        let (a10, a11, a12, a13) = (m[4][i], m[5][i], m[6][i], m[7][i]);
        let (a20, a21, a22, a23) = (m[8][i], m[9][i], m[10][i], m[11][i]);
        let (a30, a31, a32, a33) = (m[12][i], m[13][i], m[14][i], m[15][i]);

        let mut b00 = nmad(a01, a10, a00 * a11);
        let mut b01 = nmad(a02, a10, a00 * a12);
        let mut b02 = nmad(a03, a10, a00 * a13);
        let mut b03 = nmad(a02, a11, a01 * a12);
        let mut b04 = nmad(a03, a11, a01 * a13);
        let mut b05 = nmad(a03, a12, a02 * a13);
        let mut b06 = nmad(a21, a30, a20 * a31);
        let mut b07 = nmad(a22, a30, a20 * a32);
        let mut b08 = nmad(a23, a30, a20 * a33);
        let mut b09 = nmad(a22, a31, a21 * a32);
        let mut b10 = nmad(a23, a31, a21 * a33);
        let mut b11 = nmad(a23, a32, a22 * a33);
        let det = mad(b00, b11, b05 * b06) + mad(b02, b09, b03 * b08) - mad(b01, b10, b04 * b07);
        let invdet = mem.rcp_precise(det);

        b00 *= invdet;
        b01 *= invdet;
        b02 *= invdet;
        b03 *= invdet;
        b04 *= invdet;
        b05 *= invdet;
        b06 *= invdet;
        b07 *= invdet;
        b08 *= invdet;
        b09 *= invdet;
        b10 *= invdet;
        b11 *= invdet;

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

// ============================================================================
// Binary operations (adjacent, packed N-way, and immediate)
// ============================================================================

#[inline(always)]
fn apply_binary_slot(kind: BinaryOpKind, dst: &mut [u32; HIGHP_N], src: &[u32; HIGHP_N]) {
    match kind {
        BinaryOpKind::AddFloat => {
            for i in 0..HIGHP_N {
                dst[i] = (f32::from_bits(dst[i]) + f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::AddInt => {
            for i in 0..HIGHP_N {
                dst[i] = (dst[i] as i32).wrapping_add(src[i] as i32) as u32;
            }
        }
        BinaryOpKind::SubFloat => {
            for i in 0..HIGHP_N {
                dst[i] = (f32::from_bits(dst[i]) - f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::SubInt => {
            for i in 0..HIGHP_N {
                dst[i] = (dst[i] as i32).wrapping_sub(src[i] as i32) as u32;
            }
        }
        BinaryOpKind::MulFloat => {
            for i in 0..HIGHP_N {
                dst[i] = (f32::from_bits(dst[i]) * f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::MulInt => {
            for i in 0..HIGHP_N {
                dst[i] = (dst[i] as i32).wrapping_mul(src[i] as i32) as u32;
            }
        }
        BinaryOpKind::DivFloat => {
            for i in 0..HIGHP_N {
                dst[i] = (f32::from_bits(dst[i]) / f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::DivInt => {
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
        BinaryOpKind::DivUint => {
            for i in 0..HIGHP_N {
                let d = dst[i];
                let s = src[i];
                dst[i] = if s == 0 { 0x8000_0000 } else { d / s };
            }
        }
        BinaryOpKind::BitwiseAndInt => {
            for i in 0..HIGHP_N {
                dst[i] &= src[i];
            }
        }
        BinaryOpKind::BitwiseOrInt => {
            for i in 0..HIGHP_N {
                dst[i] |= src[i];
            }
        }
        BinaryOpKind::BitwiseXorInt => {
            for i in 0..HIGHP_N {
                dst[i] ^= src[i];
            }
        }
        BinaryOpKind::ModFloat => {
            for i in 0..HIGHP_N {
                let d = f32::from_bits(dst[i]);
                let s = f32::from_bits(src[i]);
                dst[i] = nmad(s, floor_f(d / s), d).to_bits();
            }
        }
        BinaryOpKind::MinFloat => {
            for i in 0..HIGHP_N {
                dst[i] = min_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::MinInt => {
            for i in 0..HIGHP_N {
                dst[i] = (dst[i] as i32).min(src[i] as i32) as u32;
            }
        }
        BinaryOpKind::MinUint => {
            for i in 0..HIGHP_N {
                dst[i] = dst[i].min(src[i]);
            }
        }
        BinaryOpKind::MaxFloat => {
            for i in 0..HIGHP_N {
                dst[i] = max_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::MaxInt => {
            for i in 0..HIGHP_N {
                dst[i] = (dst[i] as i32).max(src[i] as i32) as u32;
            }
        }
        BinaryOpKind::MaxUint => {
            for i in 0..HIGHP_N {
                dst[i] = dst[i].max(src[i]);
            }
        }
        BinaryOpKind::CmpltFloat => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(f32::from_bits(dst[i]) < f32::from_bits(src[i])) as u32;
            }
        }
        BinaryOpKind::CmpltInt => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask((dst[i] as i32) < (src[i] as i32)) as u32;
            }
        }
        BinaryOpKind::CmpltUint => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(dst[i] < src[i]) as u32;
            }
        }
        BinaryOpKind::CmpleFloat => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(f32::from_bits(dst[i]) <= f32::from_bits(src[i])) as u32;
            }
        }
        BinaryOpKind::CmpleInt => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask((dst[i] as i32) <= (src[i] as i32)) as u32;
            }
        }
        BinaryOpKind::CmpleUint => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(dst[i] <= src[i]) as u32;
            }
        }
        BinaryOpKind::CmpeqFloat => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(f32::from_bits(dst[i]) == f32::from_bits(src[i])) as u32;
            }
        }
        BinaryOpKind::CmpeqInt => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(dst[i] == src[i]) as u32;
            }
        }
        BinaryOpKind::CmpneFloat => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(f32::from_bits(dst[i]) != f32::from_bits(src[i])) as u32;
            }
        }
        BinaryOpKind::CmpneInt => {
            for i in 0..HIGHP_N {
                dst[i] = cond_mask(dst[i] != src[i]) as u32;
            }
        }
        BinaryOpKind::Atan2Float => {
            for i in 0..HIGHP_N {
                dst[i] = atan2_f(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
            }
        }
        BinaryOpKind::PowFloat => {
            for i in 0..HIGHP_N {
                dst[i] = approx_powf(f32::from_bits(dst[i]), f32::from_bits(src[i])).to_bits();
            }
        }
    }
}

#[inline(always)]
pub fn exec_binary_adjacent<M: HighpMemory>(
    mem: &mut M,
    kind: BinaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    let n = count as usize;
    let delta = n * SLOT_BYTES;
    for k in 0..n {
        let d_off = k * SLOT_BYTES;
        let mut dst = mem.load_slot(ptr_id, d_off);
        let src = mem.load_slot(ptr_id, d_off + delta);
        apply_binary_slot(kind, &mut dst, &src);
        mem.store_slot(ptr_id, d_off, dst);
    }
}

#[inline(always)]
pub fn exec_binary_packed<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: BinaryOpKind,
    dst_off: u32,
    src_off: u32,
) {
    let mut d = dst_off as usize;
    let mut s = src_off as usize;
    let end = s;
    loop {
        let mut dst = mem.load_slot(base_id, d);
        let src = mem.load_slot(base_id, s);
        apply_binary_slot(kind, &mut dst, &src);
        mem.store_slot(base_id, d, dst);
        d += SLOT_BYTES;
        s += SLOT_BYTES;
        if d >= end {
            break;
        }
    }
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
    let src = [value as u32; HIGHP_N];
    let base = dst_off as usize;
    for k in 0..(count as usize) {
        let off = base + k * SLOT_BYTES;
        let mut dst = mem.load_slot(base_id, off);
        apply_binary_slot(kind, &mut dst, &src);
        mem.store_slot(base_id, off, dst);
    }
}

// ============================================================================
// Dot product, matrix multiply, refract
// ============================================================================

#[inline(always)]
pub fn dot_floats<M: HighpMemory>(mem: &mut M, ptr_id: usize, count: u8) {
    match count {
        2 => {
            let a0 = mem.load_slot_f32(ptr_id, 0);
            let a1 = mem.load_slot_f32(ptr_id, SLOT_BYTES);
            let b0 = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
            let b1 = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = mad(a0[i], b0[i], a1[i] * b1[i]);
            }
            mem.store_slot_f32(ptr_id, 0, out);
        }
        3 => {
            let a0 = mem.load_slot_f32(ptr_id, 0);
            let a1 = mem.load_slot_f32(ptr_id, SLOT_BYTES);
            let a2 = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
            let b0 = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
            let b1 = mem.load_slot_f32(ptr_id, 4 * SLOT_BYTES);
            let b2 = mem.load_slot_f32(ptr_id, 5 * SLOT_BYTES);
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = mad(a0[i], b0[i], mad(a1[i], b1[i], a2[i] * b2[i]));
            }
            mem.store_slot_f32(ptr_id, 0, out);
        }
        _ => {
            let a0 = mem.load_slot_f32(ptr_id, 0);
            let a1 = mem.load_slot_f32(ptr_id, SLOT_BYTES);
            let a2 = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
            let a3 = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
            let b0 = mem.load_slot_f32(ptr_id, 4 * SLOT_BYTES);
            let b1 = mem.load_slot_f32(ptr_id, 5 * SLOT_BYTES);
            let b2 = mem.load_slot_f32(ptr_id, 6 * SLOT_BYTES);
            let b3 = mem.load_slot_f32(ptr_id, 7 * SLOT_BYTES);
            let mut out = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                out[i] = mad(a0[i], b0[i], mad(a1[i], b1[i], mad(a2[i], b2[i], a3[i] * b3[i])));
            }
            mem.store_slot_f32(ptr_id, 0, out);
        }
    }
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

            let lv0 = mem.load_slot_f32(base_id, left_off);
            let rv0 = mem.load_slot_f32(base_id, right_off);
            let mut elem = [0.0f32; HIGHP_N];
            for i in 0..HIGHP_N {
                elem[i] = lv0[i] * rv0[i];
            }
            for _ in 1..n {
                left_off += out_rows * SLOT_BYTES;
                right_off += SLOT_BYTES;
                let lv = mem.load_slot_f32(base_id, left_off);
                let rv = mem.load_slot_f32(base_id, right_off);
                for i in 0..HIGHP_N {
                    elem[i] = mad(lv[i], rv[i], elem[i]);
                }
            }
            mem.store_slot_f32(base_id, res_off, elem);
            res_off += SLOT_BYTES;
        }
    }
}

#[inline(always)]
pub fn refract_4_floats<M: HighpMemory>(mem: &mut M, ptr_id: usize) {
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
                nmad(mad(eta[i], dot_ni[i], sqrt_k[i]), norm[idx][i], eta[i] * inc[idx][i])
            } else {
                0.0
            };
        }
        mem.store_slot_f32(ptr_id, idx * SLOT_BYTES, out);
    }
}

// ============================================================================
// Ternary operations (`mix_float`, `mix_int`, `smoothstep`)
// ============================================================================

#[inline(always)]
fn apply_ternary_slot(
    kind: TernaryOpKind,
    a: &mut [u32; HIGHP_N],
    x: &[u32; HIGHP_N],
    y: &[u32; HIGHP_N],
) {
    match kind {
        TernaryOpKind::MixFloat => {
            for i in 0..HIGHP_N {
                a[i] = lerp_f(
                    f32::from_bits(x[i]),
                    f32::from_bits(y[i]),
                    f32::from_bits(a[i]),
                )
                .to_bits();
            }
        }
        TernaryOpKind::MixInt => {
            for i in 0..HIGHP_N {
                a[i] = if_then_else_i32(a[i] as i32, y[i] as i32, x[i] as i32) as u32;
            }
        }
        TernaryOpKind::SmoothstepFloat => {
            for i in 0..HIGHP_N {
                let edge0 = f32::from_bits(a[i]);
                let edge1 = f32::from_bits(x[i]);
                let xv = f32::from_bits(y[i]);
                let t = clamp_01_f((xv - edge0) / (edge1 - edge0));
                a[i] = (t * t * nmad(2.0, t, 3.0)).to_bits();
            }
        }
    }
}

#[inline(always)]
pub fn exec_ternary_adjacent<M: HighpMemory>(
    mem: &mut M,
    kind: TernaryOpKind,
    ptr_id: usize,
    count: u8,
) {
    let n = count as usize;
    let delta = n * SLOT_BYTES;
    for k in 0..n {
        let d_off = k * SLOT_BYTES;
        let mut a = mem.load_slot(ptr_id, d_off);
        let x = mem.load_slot(ptr_id, d_off + delta);
        let y = mem.load_slot(ptr_id, d_off + 2 * delta);
        apply_ternary_slot(kind, &mut a, &x, &y);
        mem.store_slot(ptr_id, d_off, a);
    }
}

#[inline(always)]
pub fn exec_ternary_packed<M: HighpMemory>(
    mem: &mut M,
    base_id: usize,
    kind: TernaryOpKind,
    dst_off: u32,
    delta: u32,
) {
    let d_bytes = delta as usize;
    let count = d_bytes / SLOT_BYTES;
    let base = dst_off as usize;
    for k in 0..count {
        let off = base + k * SLOT_BYTES;
        let mut a = mem.load_slot(base_id, off);
        let x = mem.load_slot(base_id, off + d_bytes);
        let y = mem.load_slot(base_id, off + 2 * d_bytes);
        apply_ternary_slot(kind, &mut a, &x, &y);
        mem.store_slot(base_id, off, a);
    }
}

// ============================================================================
// Debug trace hooks (`trace_line`, `trace_var`, `trace_enter`, `trace_exit`, `trace_scope`)
// ============================================================================

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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

#[inline(always)]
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
