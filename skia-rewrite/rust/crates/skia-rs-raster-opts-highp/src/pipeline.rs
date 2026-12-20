//! 8-wide chunked safe Rust executor for Skia's complete `highp` (`f32`) `SkRasterPipeline`
//! engine + SkRP bytecode VM (`src/opts/SkRasterPipeline_opts.h`).

use crate::blend;
use crate::math::{
    abs_f, alpha_coverage_from_rgb_coverage, apply_sign, approx_powf, bicubic_wts, clamp_01_f,
    compute_gather_indices, compute_perlin_vector, cond_mask, cos_f, css_hsl_to_srgb_scalar,
    eval_gamma, eval_hlginvish, eval_hlgish, eval_parametric, eval_pqish, floor_f, fract_f,
    from_10101010_xr, from_1010102, from_1010102_xr, from_10x6, from_1616, from_16161616,
    from_4444, from_565, from_88, from_8888, from_byte, from_half, from_short, inv_f, iround_i32,
    lerp_f, mad, max_f, min_f, nmad, sin_f, sqrt_f, strip_sign, to_half, to_unorm, to_unorm_simple,
    trunc_u32, two_f, SK_FLOAT_PI,
};
use crate::memory::HighpMemory;
use crate::ops::{
    BinaryOpKind, GatherDesc, HighpStage, HotFloatBinOp, HotFloatUnaryOp, HotIntBinOp,
    IndirectDesc, MipmapField, PerlinNoiseParams, SamplerField, ShuffleDesc, SwizzleCopyDesc,
    TernaryOpKind, TileParams, TraceVarDesc, TransferFn, UnaryOpKind, HIGHP_N, SLOT_BYTES,
};
use crate::skrp_vm;

pub const SEED_IOTA: [f32; HIGHP_N] = [0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5];

/// The 8 8-lane `f32` pixel registers plus current SkSL `base` pointer ID carried through a chunk.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HighpRegs {
    pub r: [f32; HIGHP_N],
    pub g: [f32; HIGHP_N],
    pub b: [f32; HIGHP_N],
    pub a: [f32; HIGHP_N],
    pub dr: [f32; HIGHP_N],
    pub dg: [f32; HIGHP_N],
    pub db: [f32; HIGHP_N],
    pub da: [f32; HIGHP_N],
    pub base_id: usize,
}

// ============================================================================
// Fused `Load8888 -> [SwapRb] -> Unpremul -> [SwapRb] -> Store8888` fast paths
// ============================================================================

#[inline(always)]
fn try_run_fast_highp<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) -> bool {
    match stages {
        [HighpStage::Load8888 { mem_id: src }, HighpStage::Store8888 { mem_id: dst }] => {
            mem.fast_copy_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, false);
            true
        }
        [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] =>
        {
            mem.fast_copy_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, true);
            true
        }
        [HighpStage::Load8888 { mem_id: src }, HighpStage::Unpremul, HighpStage::Store8888 { mem_id: dst }]
        | [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Unpremul, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] =>
        {
            mem.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, false);
            true
        }
        [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Unpremul, HighpStage::Store8888 { mem_id: dst }]
        | [HighpStage::Load8888 { mem_id: src }, HighpStage::Unpremul, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] =>
        {
            mem.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, true);
            true
        }
        _ => false,
    }
}

// ============================================================================
// Pipeline classification & top-level entry points
// ============================================================================

#[inline]
fn has_vm_ops(stages: &[HighpStage]) -> bool {
    for s in stages {
        if matches!(
            s,
            HighpStage::InitLaneMasks { .. }
                | HighpStage::StoreDeviceXy01 { .. }
                | HighpStage::ExchangeSrc { .. }
                | HighpStage::LoadConditionMask { .. }
                | HighpStage::StoreConditionMask { .. }
                | HighpStage::MergeConditionMask { .. }
                | HighpStage::MergeInvConditionMask { .. }
                | HighpStage::LoadLoopMask { .. }
                | HighpStage::StoreLoopMask { .. }
                | HighpStage::MaskOffLoopMask
                | HighpStage::ReenableLoopMask { .. }
                | HighpStage::MergeLoopMask { .. }
                | HighpStage::CaseOp { .. }
                | HighpStage::ContinueOp { .. }
                | HighpStage::LoadReturnMask { .. }
                | HighpStage::StoreReturnMask { .. }
                | HighpStage::MaskOffReturnMask
                | HighpStage::BranchIfAllLanesActive { .. }
                | HighpStage::BranchIfAnyLanesActive { .. }
                | HighpStage::BranchIfNoLanesActive { .. }
                | HighpStage::BranchIfNoActiveLanesEq { .. }
                | HighpStage::Jump { .. }
                | HighpStage::CopyUniform { .. }
                | HighpStage::SplatConstant { .. }
                | HighpStage::CopySlotsMasked { .. }
                | HighpStage::CopySlotsUnmasked { .. }
                | HighpStage::CopyImmutablesUnmasked { .. }
                | HighpStage::SwizzleCopyMasked { .. }
                | HighpStage::SwizzleSlots { .. }
                | HighpStage::Shuffle { .. }
                | HighpStage::CopyFromIndirectUnmasked { .. }
                | HighpStage::CopyFromIndirectUniformUnmasked { .. }
                | HighpStage::CopyToIndirectMasked { .. }
                | HighpStage::SwizzleCopyToIndirectMasked { .. }
                | HighpStage::UnarySlot { .. }
                | HighpStage::InverseMat2 { .. }
                | HighpStage::InverseMat3 { .. }
                | HighpStage::InverseMat4 { .. }
                | HighpStage::BinaryAdjacent { .. }
                | HighpStage::BinaryPacked { .. }
                | HighpStage::BinaryImm { .. }
                | HighpStage::TernaryAdjacent { .. }
                | HighpStage::TernaryPacked { .. }
                | HighpStage::DotFloats { .. }
                | HighpStage::MatrixMultiply { .. }
                | HighpStage::Refract4Floats { .. }
                | HighpStage::TraceLine { .. }
                | HighpStage::TraceVar { .. }
                | HighpStage::TraceEnter { .. }
                | HighpStage::TraceExit { .. }
                | HighpStage::TraceScope { .. }
        ) {
            return true;
        }
    }
    false
}

/// Dynamic-dispatch adapter used by `#[cold]` stages and the x86_64 scalar fallback so
/// cold/scalar code compiles ONCE without monomorphizing or inlining `FfiHighpMemory<USE_AVX2>`
/// methods across every stage arm.
struct DynHighpMem<'a>(&'a mut dyn HighpMemory);

impl HighpMemory for DynHighpMem<'_> {
    fn rcp_fast(&self, v: f32) -> f32 {
        self.0.rcp_fast(v)
    }
    fn rcp_precise(&self, v: f32) -> f32 {
        self.0.rcp_precise(v)
    }
    fn rsqrt(&self, v: f32) -> f32 {
        self.0.rsqrt(v)
    }
    fn rcp_fast_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        self.0.rcp_fast_8(v)
    }
    fn rcp_precise_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        self.0.rcp_precise_8(v)
    }
    fn rsqrt_8(&self, v: [f32; HIGHP_N]) -> [f32; HIGHP_N] {
        self.0.rsqrt_8(v)
    }
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u8; HIGHP_N]) {
        self.0.load_u8(mem_id, dx, dy, count, out);
    }
    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u8; HIGHP_N]) {
        self.0.store_u8(mem_id, dx, dy, count, vals);
    }
    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; HIGHP_N]) {
        self.0.load_u16(mem_id, dx, dy, count, out);
    }
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; HIGHP_N],
    ) {
        self.0.store_u16(mem_id, dx, dy, count, vals);
    }
    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; HIGHP_N]) {
        self.0.load_u32(mem_id, dx, dy, count, out);
    }
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; HIGHP_N],
    ) {
        self.0.store_u32(mem_id, dx, dy, count, vals);
    }
    fn load_u64(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u64; HIGHP_N]) {
        self.0.load_u64(mem_id, dx, dy, count, out);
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
        self.0.load_u16x2(mem_id, dx, dy, count, r, g);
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
        self.0.store_u16x2(mem_id, dx, dy, count, r, g);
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
        self.0.load_u16x4(mem_id, dx, dy, count, r, g, b, a);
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
        self.0.store_u16x4(mem_id, dx, dy, count, r, g, b, a);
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
        self.0.load_f32x4(mem_id, dx, dy, count, r, g, b, a);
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
        self.0.store_f32x4(mem_id, dx, dy, count, r, g, b, a);
    }
    fn gather_desc(&self, gather_id: usize) -> GatherDesc {
        self.0.gather_desc(gather_id)
    }
    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u8; HIGHP_N],
    ) {
        self.0.gather_u8(gather_id, ix, count, out);
    }
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u16; HIGHP_N],
    ) {
        self.0.gather_u16(gather_id, ix, count, out);
    }
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u32; HIGHP_N],
    ) {
        self.0.gather_u32(gather_id, ix, count, out);
    }
    fn gather_u64(
        &self,
        gather_id: usize,
        ix: &[u32; HIGHP_N],
        count: usize,
        out: &mut [u64; HIGHP_N],
    ) {
        self.0.gather_u64(gather_id, ix, count, out);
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
        self.0.gather_f32x4(gather_id, ix, count, r, g, b, a);
    }
    fn gradient_stop_count(&self, grad_id: usize) -> usize {
        self.0.gradient_stop_count(grad_id)
    }
    fn gradient_t(&self, grad_id: usize, stop: usize) -> f32 {
        self.0.gradient_t(grad_id, stop)
    }
    fn gradient_factor_bias(&self, grad_id: usize, idx: usize) -> ([f32; 4], [f32; 4]) {
        self.0.gradient_factor_bias(grad_id, idx)
    }
    fn gradient_2stop(&self, grad2_id: usize) -> ([f32; 4], [f32; 4]) {
        self.0.gradient_2stop(grad2_id)
    }
    fn table_lookup(&self, table_id: usize, channel: usize, idx: u32) -> u8 {
        self.0.table_lookup(table_id, channel, idx)
    }
    fn perlin_params(&self, perlin_id: usize) -> PerlinNoiseParams {
        self.0.perlin_params(perlin_id)
    }
    fn perlin_lattice(&self, perlin_id: usize, idx: u8) -> u8 {
        self.0.perlin_lattice(perlin_id, idx)
    }
    fn perlin_noise_u32(&self, perlin_id: usize, channel: usize, idx: u8) -> u32 {
        self.0.perlin_noise_u32(perlin_id, channel, idx)
    }
    fn sampler_load(&self, sampler_id: usize, field: SamplerField) -> [f32; HIGHP_N] {
        self.0.sampler_load(sampler_id, field)
    }
    fn sampler_store(&mut self, sampler_id: usize, field: SamplerField, val: [f32; HIGHP_N]) {
        self.0.sampler_store(sampler_id, field, val);
    }
    fn sampler_weights(&self, sampler_id: usize) -> [f32; 16] {
        self.0.sampler_weights(sampler_id)
    }
    fn mipmap_load(&self, mipmap_id: usize, field: MipmapField) -> [f32; HIGHP_N] {
        self.0.mipmap_load(mipmap_id, field)
    }
    fn mipmap_store(&mut self, mipmap_id: usize, field: MipmapField, val: [f32; HIGHP_N]) {
        self.0.mipmap_store(mipmap_id, field, val);
    }
    fn mipmap_params(&self, mipmap_id: usize) -> (f32, f32, f32) {
        self.0.mipmap_params(mipmap_id)
    }
    fn decal_xy_params(&self, decal_id: usize) -> (f32, f32, f32, f32) {
        self.0.decal_xy_params(decal_id)
    }
    fn matrix_f32(&self, mat_id: usize) -> [f32; 20] {
        self.0.matrix_f32(mat_id)
    }
    fn transfer_fn(&self, tf_id: usize) -> TransferFn {
        self.0.transfer_fn(tf_id)
    }
    fn invoke_callback(
        &mut self,
        cb_id: usize,
        r: &mut [f32; HIGHP_N],
        g: &mut [f32; HIGHP_N],
        b: &mut [f32; HIGHP_N],
        a: &mut [f32; HIGHP_N],
    ) {
        self.0.invoke_callback(cb_id, r, g, b, a);
    }
    fn load_slot(&self, ptr_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        self.0.load_slot(ptr_id, byte_off)
    }
    fn store_slot(&mut self, ptr_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        self.0.store_slot(ptr_id, byte_off, val);
    }
    fn load_slot_f32(&self, ptr_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        self.0.load_slot_f32(ptr_id, byte_off)
    }
    fn store_slot_f32(&mut self, ptr_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        self.0.store_slot_f32(ptr_id, byte_off, val);
    }
    fn load_slot_i32(&self, ptr_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        self.0.load_slot_i32(ptr_id, byte_off)
    }
    fn store_slot_i32(&mut self, ptr_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        self.0.store_slot_i32(ptr_id, byte_off, val);
    }
    fn load_scalar_u32(&self, ptr_id: usize, byte_off: usize) -> u32 {
        self.0.load_scalar_u32(ptr_id, byte_off)
    }
    fn set_base_ptr(&mut self, base_id: usize) {
        self.0.set_base_ptr(base_id);
    }
    fn load_base_slot(&self, base_id: usize, byte_off: usize) -> [u32; HIGHP_N] {
        self.0.load_base_slot(base_id, byte_off)
    }
    fn store_base_slot(&mut self, base_id: usize, byte_off: usize, val: [u32; HIGHP_N]) {
        self.0.store_base_slot(base_id, byte_off, val);
    }
    fn load_base_slot_f32(&self, base_id: usize, byte_off: usize) -> [f32; HIGHP_N] {
        self.0.load_base_slot_f32(base_id, byte_off)
    }
    fn store_base_slot_f32(&mut self, base_id: usize, byte_off: usize, val: [f32; HIGHP_N]) {
        self.0.store_base_slot_f32(base_id, byte_off, val);
    }
    fn load_base_slot_i32(&self, base_id: usize, byte_off: usize) -> [i32; HIGHP_N] {
        self.0.load_base_slot_i32(base_id, byte_off)
    }
    fn store_base_slot_i32(&mut self, base_id: usize, byte_off: usize, val: [i32; HIGHP_N]) {
        self.0.store_base_slot_i32(base_id, byte_off, val);
    }
    fn load_base_scalar_u32(&self, base_id: usize, byte_off: usize) -> u32 {
        self.0.load_base_scalar_u32(base_id, byte_off)
    }
    fn copy_base_slots_unmasked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        self.0.copy_base_slots_unmasked(base_id, dst_off, src_off, count);
    }
    fn copy_base_slots_masked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
        mask: &[f32; HIGHP_N],
    ) {
        self.0.copy_base_slots_masked(base_id, dst_off, src_off, count, mask);
    }
    fn swizzle_base_slots(
        &mut self,
        base_id: usize,
        dst_off: usize,
        offsets: [u8; 4],
        count: u8,
    ) {
        self.0.swizzle_base_slots(base_id, dst_off, offsets, count);
    }
    fn copy_base_immutables_unmasked(
        &mut self,
        base_id: usize,
        dst_off: usize,
        src_off: usize,
        count: u8,
    ) {
        self.0.copy_base_immutables_unmasked(base_id, dst_off, src_off, count);
    }
    fn splat_base_constant(&mut self, base_id: usize, dst_off: usize, val: u32, count: u8) {
        self.0.splat_base_constant(base_id, dst_off, val, count);
    }
    fn slot_binary_adj_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatBinOp) {
        self.0.slot_binary_adj_f32(ptr_id, count, op);
    }
    fn slot_binary_imm_f32(&mut self, base_id: usize, dst_off: usize, val: u32, op: HotFloatBinOp) {
        self.0.slot_binary_imm_f32(base_id, dst_off, val, op);
    }
    fn slot_binary_adj_i32(&mut self, ptr_id: usize, op: HotIntBinOp) {
        self.0.slot_binary_adj_i32(ptr_id, op);
    }
    fn slot_binary_imm_i32(&mut self, base_id: usize, dst_off: usize, val: u32, op: HotIntBinOp) {
        self.0.slot_binary_imm_i32(base_id, dst_off, val, op);
    }
    fn slot_unary_f32(&mut self, ptr_id: usize, count: u8, op: HotFloatUnaryOp) {
        self.0.slot_unary_f32(ptr_id, count, op);
    }
    fn slot_mix_f32(&mut self, ptr_id: usize, count: u8) {
        self.0.slot_mix_f32(ptr_id, count);
    }
    fn slot_dot_f32(&mut self, ptr_id: usize, count: u8) {
        self.0.slot_dot_f32(ptr_id, count);
    }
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
        self.0.fast_copy_8888_rows(x0, y0, xlimit, ylimit, src, dst, swap_rb);
    }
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
        self.0.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, src, dst, swap_rb);
    }
    fn gather_slot_u32(
        &self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
    ) -> [u32; HIGHP_N] {
        self.0.gather_slot_u32(ptr_id, byte_off, indices)
    }
    fn scatter_slot_masked_u32(
        &mut self,
        ptr_id: usize,
        byte_off: usize,
        indices: &[u32; HIGHP_N],
        vals: &[u32; HIGHP_N],
        mask: &[i32; HIGHP_N],
    ) {
        self.0.scatter_slot_masked_u32(ptr_id, byte_off, indices, vals, mask);
    }
    fn shuffle_desc(&self, shuffle_id: usize) -> ShuffleDesc {
        self.0.shuffle_desc(shuffle_id)
    }
    fn swizzle_copy_desc(&self, swiz_id: usize) -> SwizzleCopyDesc {
        self.0.swizzle_copy_desc(swiz_id)
    }
    fn indirect_desc(&self, indirect_id: usize) -> IndirectDesc {
        self.0.indirect_desc(indirect_id)
    }
    fn trace_var_desc(&self, tv_id: usize) -> TraceVarDesc {
        self.0.trace_var_desc(tv_id)
    }
    fn set_tail(&mut self, tail: u8) {
        self.0.set_tail(tail);
    }
    fn read_tail(&self, tail_id: usize) -> u8 {
        self.0.read_tail(tail_id)
    }
    fn trace_line(&mut self, hook_id: usize, line_num: i32) {
        self.0.trace_line(hook_id, line_num);
    }
    fn trace_var(&mut self, hook_id: usize, slot: i32, val: i32) {
        self.0.trace_var(hook_id, slot, val);
    }
    fn trace_enter(&mut self, hook_id: usize, fn_idx: i32) {
        self.0.trace_enter(hook_id, fn_idx);
    }
    fn trace_exit(&mut self, hook_id: usize, fn_idx: i32) {
        self.0.trace_exit(hook_id, fn_idx);
    }
    fn trace_scope(&mut self, hook_id: usize, delta: i32) {
        self.0.trace_scope(hook_id, delta);
    }
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn run_pipeline_scalar_dyn(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut dyn HighpMemory,
) {
    let has_vm = has_vm_ops(stages);
    let mut dmem = DynHighpMem(mem);
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            let is_tail = has_vm && count < HIGHP_N;
            if is_tail {
                dmem.set_tail(count as u8);
            }
            let mut regs = HighpRegs::default();
            run_chunk_scalar_dyn(dx, dy, count, stages, &mut dmem, &mut regs);
            if is_tail {
                dmem.set_tail(0xFF);
            }
            dx += count;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn run_chunk_scalar_dyn(
    dx: usize,
    dy: usize,
    count: usize,
    stages: &[HighpStage],
    mem: &mut DynHighpMem<'_>,
    regs: &mut HighpRegs,
) {
    let len = stages.len();
    let mut pc = 0usize;
    while pc < len {
        let delta = exec_vm_or_raster_scalar_dyn(stages[pc], dx, dy, count, mem, regs);
        pc = pc.wrapping_add_signed(delta);
    }
}

/// Execute a compiled `highp` pipeline over the 2D rectangle `[x0, xlimit) x [y0, ylimit)`.
#[cold]
#[inline(never)]
pub fn run_pipeline<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // On x86_64, `run_pipeline_avx2` handles the active AVX2+FMA path. Keep the
        // pre-Haswell scalar fallback ultra-compact via a single non-generic `dyn` loop.
        run_pipeline_scalar_dyn(x0, y0, xlimit, ylimit, stages, mem);
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        if try_run_fast_highp(x0, y0, xlimit, ylimit, stages, mem) {
            return;
        }
        if has_vm_ops(stages) {
            run_vm_pipeline_scalar(x0, y0, xlimit, ylimit, stages, mem);
        } else {
            run_raster_pipeline_scalar(x0, y0, xlimit, ylimit, stages, mem);
        }
    }
}

// ============================================================================
// Pre-compiled `CompiledHighpProgram` (compiles `VmInst` & fast plans ONCE!)
// ============================================================================

#[derive(Clone, Copy)]
enum HighpFusedMatrix {
    Identity,
    Translate([f32; 2]),
    ScaleTranslate([f32; 4]),
    Affine2x3(usize),
}

#[derive(Clone, Copy)]
enum HighpFusedTile {
    None,
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Clone, Copy)]
enum HighpFusedDst {
    Store8888(usize),
    SrcOverRgba8888(usize),
}

#[derive(Clone, Copy)]
struct HighpFusedGrad2StopPlan {
    matrix: HighpFusedMatrix,
    radial: bool,
    tile: HighpFusedTile,
    grad2_id: usize,
    clamp01: bool,
    dst: HighpFusedDst,
}

enum HighpPlanKind {
    Empty,
    FastCopy8888 {
        src: usize,
        dst: usize,
        swap_rb: bool,
    },
    FastUnpremul8888 {
        src: usize,
        dst: usize,
        swap_rb: bool,
    },
    FusedGrad2Stop(HighpFusedGrad2StopPlan),
    PureRaster,
    Vm {
        insts: Vec<VmInst>,
    },
}

/// Pre-compiled `highp` pipeline holding decoded stages plus pre-analyzed fast plan
/// or pre-compiled 16-byte `VmInst` bytecode (eliminating per-span `has_vm_ops` scans,
/// TLS scratch churn, and `VmInst` recompilation on RuntimeEffects / Lottie / GMs).
pub struct CompiledHighpProgram {
    stages: Vec<HighpStage>,
    kind: HighpPlanKind,
}

fn try_match_fused_grad2stop(stages: &[HighpStage]) -> Option<HighpFusedGrad2StopPlan> {
    if !matches!(stages.first(), Some(HighpStage::SeedShader)) {
        return None;
    }
    let mut idx = 1usize;
    let matrix = match stages.get(idx) {
        Some(&HighpStage::MatrixTranslate(m)) => {
            idx += 1;
            HighpFusedMatrix::Translate(m)
        }
        Some(&HighpStage::MatrixScaleTranslate(m)) => {
            idx += 1;
            HighpFusedMatrix::ScaleTranslate(m)
        }
        Some(&HighpStage::Matrix2x3 { mat_id }) => {
            idx += 1;
            HighpFusedMatrix::Affine2x3(mat_id)
        }
        _ => HighpFusedMatrix::Identity,
    };
    let radial = if matches!(stages.get(idx), Some(HighpStage::XyToRadius)) {
        idx += 1;
        true
    } else {
        false
    };
    let tile = match stages.get(idx) {
        Some(HighpStage::ClampX1) => {
            idx += 1;
            HighpFusedTile::Clamp
        }
        Some(HighpStage::RepeatX1) => {
            idx += 1;
            HighpFusedTile::Repeat
        }
        Some(HighpStage::MirrorX1) => {
            idx += 1;
            HighpFusedTile::Mirror
        }
        _ => HighpFusedTile::None,
    };
    let grad2_id = match stages.get(idx) {
        Some(&HighpStage::EvenlySpaced2StopGradient { grad2_id }) => {
            idx += 1;
            grad2_id
        }
        _ => return None,
    };
    let clamp01 = if matches!(stages.get(idx), Some(HighpStage::Clamp01)) {
        idx += 1;
        true
    } else {
        false
    };
    let dst = match &stages[idx..] {
        [HighpStage::Store8888 { mem_id }] => HighpFusedDst::Store8888(*mem_id),
        [HighpStage::SrcOverRgba8888 { mem_id }] => HighpFusedDst::SrcOverRgba8888(*mem_id),
        _ => return None,
    };
    Some(HighpFusedGrad2StopPlan {
        matrix,
        radial,
        tile,
        grad2_id,
        clamp01,
        dst,
    })
}

/// Compile a decoded `highp` stage list ONCE into a reusable [`CompiledHighpProgram`].
pub fn compile_program(stages: Vec<HighpStage>) -> CompiledHighpProgram {
    let kind = if stages.is_empty() {
        HighpPlanKind::Empty
    } else {
        match stages.as_slice() {
            [HighpStage::Load8888 { mem_id: src }, HighpStage::Store8888 { mem_id: dst }] => {
                HighpPlanKind::FastCopy8888 {
                    src: *src,
                    dst: *dst,
                    swap_rb: false,
                }
            }
            [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] => {
                HighpPlanKind::FastCopy8888 {
                    src: *src,
                    dst: *dst,
                    swap_rb: true,
                }
            }
            [HighpStage::Load8888 { mem_id: src }, HighpStage::Unpremul, HighpStage::Store8888 { mem_id: dst }]
            | [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Unpremul, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] => {
                HighpPlanKind::FastUnpremul8888 {
                    src: *src,
                    dst: *dst,
                    swap_rb: false,
                }
            }
            [HighpStage::Load8888 { mem_id: src }, HighpStage::SwapRb, HighpStage::Unpremul, HighpStage::Store8888 { mem_id: dst }]
            | [HighpStage::Load8888 { mem_id: src }, HighpStage::Unpremul, HighpStage::SwapRb, HighpStage::Store8888 { mem_id: dst }] => {
                HighpPlanKind::FastUnpremul8888 {
                    src: *src,
                    dst: *dst,
                    swap_rb: true,
                }
            }
            _ => {
                if let Some(gp) = try_match_fused_grad2stop(&stages) {
                    HighpPlanKind::FusedGrad2Stop(gp)
                } else if has_vm_ops(&stages) {
                    let mut insts = vec![VmInst::NOP; stages.len()];
                    compile_vm_insts_into(&stages, &mut insts);
                    HighpPlanKind::Vm { insts }
                } else {
                    HighpPlanKind::PureRaster
                }
            }
        }
    };
    CompiledHighpProgram { stages, kind }
}

impl CompiledHighpProgram {
    /// Mutable slice of decoded stages for O(1) dynamic patching of `Scale1Float`,
    /// `Lerp1Float`, and `Dither` between calls.
    #[inline(always)]
    pub fn stages_mut(&mut self) -> &mut [HighpStage] {
        &mut self.stages
    }

    /// Execute on scalar / non-x86_64 targets (uses safe NEON hooks on `aarch64`).
    pub fn run<M: HighpMemory>(
        &self,
        x0: usize,
        y0: usize,
        xlimit: usize,
        ylimit: usize,
        mem: &mut M,
    ) {
        if x0 >= xlimit || y0 >= ylimit {
            return;
        }
        #[cfg(target_arch = "x86_64")]
        {
            match &self.kind {
                HighpPlanKind::Empty => {}
                HighpPlanKind::FastCopy8888 { src, dst, swap_rb } => {
                    mem.fast_copy_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
                }
                HighpPlanKind::FastUnpremul8888 { src, dst, swap_rb } => {
                    mem.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
                }
                _ => run_pipeline_scalar_dyn(x0, y0, xlimit, ylimit, &self.stages, mem),
            }
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            match &self.kind {
                HighpPlanKind::Empty => {}
                HighpPlanKind::FastCopy8888 { src, dst, swap_rb } => {
                    mem.fast_copy_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
                }
                HighpPlanKind::FastUnpremul8888 { src, dst, swap_rb } => {
                    mem.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
                }
                HighpPlanKind::FusedGrad2Stop(gp) => {
                    exec_fused_grad2stop_highp(*gp, x0, y0, xlimit, ylimit, mem);
                }
                HighpPlanKind::PureRaster => {
                    run_raster_pipeline_scalar(x0, y0, xlimit, ylimit, &self.stages, mem);
                }
                HighpPlanKind::Vm { insts } => {
                    run_vm_insts_loop_scalar(x0, y0, xlimit, ylimit, &self.stages, insts, mem);
                }
            }
        }
    }

    /// Execute on AVX2+FMA using the pre-compiled plan / `VmInst` table.
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2,fma")]
    pub fn run_avx2<M: HighpMemory>(
        &self,
        x0: usize,
        y0: usize,
        xlimit: usize,
        ylimit: usize,
        mem: &mut M,
    ) {
        if x0 >= xlimit || y0 >= ylimit {
            return;
        }
        match &self.kind {
            HighpPlanKind::Empty => {}
            HighpPlanKind::FastCopy8888 { src, dst, swap_rb } => {
                mem.fast_copy_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
            }
            HighpPlanKind::FastUnpremul8888 { src, dst, swap_rb } => {
                mem.fast_unpremul_8888_rows(x0, y0, xlimit, ylimit, *src, *dst, *swap_rb);
            }
            HighpPlanKind::FusedGrad2Stop(gp) => {
                exec_fused_grad2stop_highp(*gp, x0, y0, xlimit, ylimit, mem);
            }
            HighpPlanKind::PureRaster => {
                run_raster_pipeline_avx2(x0, y0, xlimit, ylimit, &self.stages, mem);
            }
            HighpPlanKind::Vm { insts } => {
                run_vm_insts_loop_avx2(x0, y0, xlimit, ylimit, &self.stages, insts, mem);
            }
        }
    }

    /// Execute on AVX-512F+BW+VL (`16px` ZMM fused 2-stop gradient, delegating 8-wide
    /// `HIGHP_N` VM & general raster to AVX2+FMA without duplicating the VM switch).
    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
    pub fn run_avx512<M: HighpMemory>(
        &self,
        x0: usize,
        y0: usize,
        xlimit: usize,
        ylimit: usize,
        mem: &mut M,
    ) {
        if x0 >= xlimit || y0 >= ylimit {
            return;
        }
        match &self.kind {
            HighpPlanKind::FusedGrad2Stop(gp) => {
                exec_fused_grad2stop_highp_avx512(*gp, x0, y0, xlimit, ylimit, mem);
            }
            _ => self.run_avx2(x0, y0, xlimit, ylimit, mem),
        }
    }
}

#[inline(always)]
fn eval_grad2stop_chunk_highp<M: HighpMemory>(
    plan: HighpFusedGrad2StopPlan,
    dx: usize,
    dy: usize,
    fdy: f32,
    mat: &[f32; 20],
    row_ox: f32,
    row_oy: f32,
    f: [f32; 4],
    b: [f32; 4],
    count: usize,
    mem: &mut M,
) {
    let fdx = (dx as i32) as f32;
    let mut t = [0.0f32; HIGHP_N];
    let mut y = [0.0f32; HIGHP_N];
    match plan.matrix {
        HighpFusedMatrix::Identity => {
            for i in 0..HIGHP_N {
                t[i] = fdx + SEED_IOTA[i];
            }
            if plan.radial {
                y = [fdy; HIGHP_N];
            }
        }
        HighpFusedMatrix::Translate(m) => {
            for i in 0..HIGHP_N {
                t[i] = (fdx + SEED_IOTA[i]) + m[0];
            }
            if plan.radial {
                y = [fdy + m[1]; HIGHP_N];
            }
        }
        HighpFusedMatrix::ScaleTranslate(m) => {
            for i in 0..HIGHP_N {
                t[i] = mad(fdx + SEED_IOTA[i], m[0], m[2]);
            }
            if plan.radial {
                y = [mad(fdy, m[1], m[3]); HIGHP_N];
            }
        }
        HighpFusedMatrix::Affine2x3(_) => {
            for i in 0..HIGHP_N {
                let sx = fdx + SEED_IOTA[i];
                t[i] = mad(sx, mat[0], row_ox);
                if plan.radial {
                    y[i] = mad(sx, mat[3], row_oy);
                }
            }
        }
    }
    if plan.radial {
        for i in 0..HIGHP_N {
            t[i] = sqrt_f(mad(t[i], t[i], y[i] * y[i]));
        }
    }
    match plan.tile {
        HighpFusedTile::None => {}
        HighpFusedTile::Clamp => {
            for i in 0..HIGHP_N {
                t[i] = clamp_01_f(t[i]);
            }
        }
        HighpFusedTile::Repeat => {
            for i in 0..HIGHP_N {
                t[i] = clamp_01_f(t[i] - floor_f(t[i]));
            }
        }
        HighpFusedTile::Mirror => {
            for i in 0..HIGHP_N {
                let xm1 = t[i] - 1.0;
                let fl = floor_f(xm1 * 0.5);
                t[i] = clamp_01_f(abs_f(xm1 - (fl + fl) - 1.0));
            }
        }
    }
    let mut r = [0.0f32; HIGHP_N];
    let mut g = [0.0f32; HIGHP_N];
    let mut bv = [0.0f32; HIGHP_N];
    let mut a = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        let ti = t[i];
        let mut rv = mad(ti, f[0], b[0]);
        let mut gv = mad(ti, f[1], b[1]);
        let mut bb = mad(ti, f[2], b[2]);
        let mut av = mad(ti, f[3], b[3]);
        if plan.clamp01 {
            rv = clamp_01_f(rv);
            gv = clamp_01_f(gv);
            bb = clamp_01_f(bb);
            av = clamp_01_f(av);
        }
        r[i] = rv;
        g[i] = gv;
        bv[i] = bb;
        a[i] = av;
    }
    let mut px = [0u32; HIGHP_N];
    match plan.dst {
        HighpFusedDst::Store8888(mem_id) => {
            for i in 0..HIGHP_N {
                px[i] = to_unorm_simple(r[i], 255)
                    | (to_unorm_simple(g[i], 255) << 8)
                    | (to_unorm_simple(bv[i], 255) << 16)
                    | (to_unorm_simple(a[i], 255) << 24);
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        HighpFusedDst::SrcOverRgba8888(mem_id) => {
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            for i in 0..HIGHP_N {
                let d = px[i];
                let dr = (d & 0xFF) as f32;
                let dg = ((d >> 8) & 0xFF) as f32;
                let db = ((d >> 16) & 0xFF) as f32;
                let da = (d >> 24) as f32;
                let ia = inv_f(a[i]);
                let nr = mad(dr, ia, r[i] * 255.0);
                let ng = mad(dg, ia, g[i] * 255.0);
                let nb = mad(db, ia, bv[i] * 255.0);
                let na = mad(da, ia, a[i] * 255.0);
                px[i] = to_unorm(nr, 1.0, 0.0, 255)
                    | (to_unorm(ng, 1.0, 0.0, 255) << 8)
                    | (to_unorm(nb, 1.0, 0.0, 255) << 16)
                    | (to_unorm(na, 1.0, 0.0, 255) << 24);
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
    }
}

#[inline(always)]
fn exec_fused_grad2stop_highp<M: HighpMemory>(
    plan: HighpFusedGrad2StopPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
) {
    let (f, b) = mem.gradient_2stop(plan.grad2_id);
    let mat = match plan.matrix {
        HighpFusedMatrix::Affine2x3(id) => mem.matrix_f32(id),
        _ => [0.0; 20],
    };
    for dy in y0..ylimit {
        let fdy = (dy as i32) as f32 + 0.5;
        let (row_ox, row_oy) = match plan.matrix {
            HighpFusedMatrix::Affine2x3(_) => (mad(fdy, mat[1], mat[2]), mad(fdy, mat[4], mat[5])),
            _ => (0.0, 0.0),
        };
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            eval_grad2stop_chunk_highp(
                plan, dx, dy, fdy, &mat, row_ox, row_oy, f, b, count, mem,
            );
            dx += count;
        }
    }
}

/// 16-wide (`2x8px`) AVX-512F fused 2-stop gradient fast path (auto-vectorized into
/// 512-bit ZMM `vfmadd`/`vsqrtps`/`vcvtps2dq`), bit-exact with AVX2 and scalar.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
fn exec_fused_grad2stop_highp_avx512<M: HighpMemory>(
    plan: HighpFusedGrad2StopPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
) {
    const IOTA16: [f32; 16] = [
        0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5, 11.5, 12.5, 13.5, 14.5, 15.5,
    ];
    let (f, b) = mem.gradient_2stop(plan.grad2_id);
    let mat = match plan.matrix {
        HighpFusedMatrix::Affine2x3(id) => mem.matrix_f32(id),
        _ => [0.0; 20],
    };
    for dy in y0..ylimit {
        let fdy = (dy as i32) as f32 + 0.5;
        let (row_ox, row_oy) = match plan.matrix {
            HighpFusedMatrix::Affine2x3(_) => (mad(fdy, mat[1], mat[2]), mad(fdy, mat[4], mat[5])),
            _ => (0.0, 0.0),
        };
        let mut dx = x0;
        while dx + 16 <= xlimit {
            let fdx = (dx as i32) as f32;
            let mut t = [0.0f32; 16];
            let mut y = [0.0f32; 16];
            match plan.matrix {
                HighpFusedMatrix::Identity => {
                    for i in 0..16 {
                        t[i] = fdx + IOTA16[i];
                    }
                    if plan.radial {
                        y = [fdy; 16];
                    }
                }
                HighpFusedMatrix::Translate(m) => {
                    for i in 0..16 {
                        t[i] = (fdx + IOTA16[i]) + m[0];
                    }
                    if plan.radial {
                        y = [fdy + m[1]; 16];
                    }
                }
                HighpFusedMatrix::ScaleTranslate(m) => {
                    for i in 0..16 {
                        t[i] = mad(fdx + IOTA16[i], m[0], m[2]);
                    }
                    if plan.radial {
                        y = [mad(fdy, m[1], m[3]); 16];
                    }
                }
                HighpFusedMatrix::Affine2x3(_) => {
                    for i in 0..16 {
                        let sx = fdx + IOTA16[i];
                        t[i] = mad(sx, mat[0], row_ox);
                        if plan.radial {
                            y[i] = mad(sx, mat[3], row_oy);
                        }
                    }
                }
            }
            if plan.radial {
                for i in 0..16 {
                    t[i] = sqrt_f(mad(t[i], t[i], y[i] * y[i]));
                }
            }
            match plan.tile {
                HighpFusedTile::None => {}
                HighpFusedTile::Clamp => {
                    for i in 0..16 {
                        t[i] = clamp_01_f(t[i]);
                    }
                }
                HighpFusedTile::Repeat => {
                    for i in 0..16 {
                        t[i] = clamp_01_f(t[i] - floor_f(t[i]));
                    }
                }
                HighpFusedTile::Mirror => {
                    for i in 0..16 {
                        let xm1 = t[i] - 1.0;
                        let fl = floor_f(xm1 * 0.5);
                        t[i] = clamp_01_f(abs_f(xm1 - (fl + fl) - 1.0));
                    }
                }
            }
            let mut r = [0.0f32; 16];
            let mut g = [0.0f32; 16];
            let mut bv = [0.0f32; 16];
            let mut a = [0.0f32; 16];
            for i in 0..16 {
                let ti = t[i];
                let mut rv = mad(ti, f[0], b[0]);
                let mut gv = mad(ti, f[1], b[1]);
                let mut bb = mad(ti, f[2], b[2]);
                let mut av = mad(ti, f[3], b[3]);
                if plan.clamp01 {
                    rv = clamp_01_f(rv);
                    gv = clamp_01_f(gv);
                    bb = clamp_01_f(bb);
                    av = clamp_01_f(av);
                }
                r[i] = rv;
                g[i] = gv;
                bv[i] = bb;
                a[i] = av;
            }
            let mut px0 = [0u32; HIGHP_N];
            let mut px1 = [0u32; HIGHP_N];
            match plan.dst {
                HighpFusedDst::Store8888(mem_id) => {
                    for i in 0..HIGHP_N {
                        px0[i] = to_unorm_simple(r[i], 255)
                            | (to_unorm_simple(g[i], 255) << 8)
                            | (to_unorm_simple(bv[i], 255) << 16)
                            | (to_unorm_simple(a[i], 255) << 24);
                    }
                    for i in 0..HIGHP_N {
                        px1[i] = to_unorm_simple(r[i + 8], 255)
                            | (to_unorm_simple(g[i + 8], 255) << 8)
                            | (to_unorm_simple(bv[i + 8], 255) << 16)
                            | (to_unorm_simple(a[i + 8], 255) << 24);
                    }
                    mem.store_u32(mem_id, dx, dy, HIGHP_N, &px0);
                    mem.store_u32(mem_id, dx + HIGHP_N, dy, HIGHP_N, &px1);
                }
                HighpFusedDst::SrcOverRgba8888(mem_id) => {
                    mem.load_u32(mem_id, dx, dy, HIGHP_N, &mut px0);
                    mem.load_u32(mem_id, dx + HIGHP_N, dy, HIGHP_N, &mut px1);
                    for i in 0..HIGHP_N {
                        let d = px0[i];
                        let ia = inv_f(a[i]);
                        let nr = mad((d & 0xFF) as f32, ia, r[i] * 255.0);
                        let ng = mad(((d >> 8) & 0xFF) as f32, ia, g[i] * 255.0);
                        let nb = mad(((d >> 16) & 0xFF) as f32, ia, bv[i] * 255.0);
                        let na = mad((d >> 24) as f32, ia, a[i] * 255.0);
                        px0[i] = to_unorm(nr, 1.0, 0.0, 255)
                            | (to_unorm(ng, 1.0, 0.0, 255) << 8)
                            | (to_unorm(nb, 1.0, 0.0, 255) << 16)
                            | (to_unorm(na, 1.0, 0.0, 255) << 24);
                    }
                    for i in 0..HIGHP_N {
                        let d = px1[i];
                        let ia = inv_f(a[i + 8]);
                        let nr = mad((d & 0xFF) as f32, ia, r[i + 8] * 255.0);
                        let ng = mad(((d >> 8) & 0xFF) as f32, ia, g[i + 8] * 255.0);
                        let nb = mad(((d >> 16) & 0xFF) as f32, ia, bv[i + 8] * 255.0);
                        let na = mad((d >> 24) as f32, ia, a[i + 8] * 255.0);
                        px1[i] = to_unorm(nr, 1.0, 0.0, 255)
                            | (to_unorm(ng, 1.0, 0.0, 255) << 8)
                            | (to_unorm(nb, 1.0, 0.0, 255) << 16)
                            | (to_unorm(na, 1.0, 0.0, 255) << 24);
                    }
                    mem.store_u32(mem_id, dx, dy, HIGHP_N, &px0);
                    mem.store_u32(mem_id, dx + HIGHP_N, dy, HIGHP_N, &px1);
                }
            }
            dx += 16;
        }
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            eval_grad2stop_chunk_highp(
                plan, dx, dy, fdy, &mat, row_ox, row_oy, f, b, count, mem,
            );
            dx += count;
        }
    }
}

/// AVX2+FMA fast path matching upstream `SkOpts_ml3.cpp` (`-march=haswell`),
/// dispatched at runtime via `is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
pub fn run_pipeline_avx2<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    if try_run_fast_highp(x0, y0, xlimit, ylimit, stages, mem) {
        return;
    }
    if let Some(gp) = try_match_fused_grad2stop(stages) {
        exec_fused_grad2stop_highp(gp, x0, y0, xlimit, ylimit, mem);
        return;
    }
    if has_vm_ops(stages) {
        run_vm_pipeline_avx2(x0, y0, xlimit, ylimit, stages, mem);
    } else {
        run_raster_pipeline_avx2(x0, y0, xlimit, ylimit, stages, mem);
    }
}

/// Execute `stages` (including SkSL branches/loops) for a single chunk of `count` (`1..=8`)
/// pixels starting at `(dx, dy)`.
#[inline]
pub fn run_chunk<M: HighpMemory>(
    dx: usize,
    dy: usize,
    count: usize,
    stages: &[HighpStage],
    mem: &mut M,
    regs: &mut HighpRegs,
) {
    #[cfg(target_arch = "x86_64")]
    {
        let mut dmem = DynHighpMem(mem);
        run_chunk_scalar_dyn(dx, dy, count, stages, &mut dmem, regs);
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let len = stages.len();
        let mut pc = 0usize;
        while pc < len {
            let delta = exec_vm_or_raster_scalar(stages[pc], dx, dy, count, mem, regs);
            pc = pc.wrapping_add_signed(delta);
        }
    }
}

// ============================================================================
// Pure raster pipeline loops (no SkRP VM switch bloat, no tail duplication!)
// ============================================================================

#[cfg(not(target_arch = "x86_64"))]
#[inline(never)]
fn run_raster_pipeline_scalar<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            let mut regs = HighpRegs::default();
            for &stage in stages {
                if !exec_hot_raster_stage::<false, _>(stage, dx, dy, count, mem, &mut regs) {
                    exec_cold_raster_stage_dyn(stage, dx, dy, count, mem, &mut regs);
                }
            }
            dx += count;
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn run_raster_pipeline_avx2<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            let mut regs = HighpRegs::default();
            for &stage in stages {
                if !exec_hot_raster_stage::<false, _>(stage, dx, dy, count, mem, &mut regs) {
                    exec_cold_raster_stage_dyn(stage, dx, dy, count, mem, &mut regs);
                }
            }
            dx += count;
        }
    }
}

// ============================================================================
// Flat 16-byte `VmInst` IR & 1-level dispatch SkRP VM pipeline executor
// ============================================================================

/// Compact 16-byte VM instruction compiled once per `run_pipeline` invocation.
///
/// Eliminates the 24-byte `HighpStage` stack copy, store-to-load forwarding (STLF)
/// stall, 2-level nested jump tables, and dynamic `count` branches inside the hot
/// per-chunk SkRP bytecode loop.
#[repr(C)]
#[derive(Clone, Copy)]
struct VmInst {
    op: u16,
    aux: u16,
    a: u32,
    b: u64,
}

const _: () = assert!(core::mem::size_of::<VmInst>() == 16);

impl VmInst {
    const NOP: Self = Self {
        op: vm_op::NOP,
        aux: 0,
        a: 0,
        b: 0,
    };

    #[inline(always)]
    const fn new(op: u16, a: u32, b: u64) -> Self {
        Self { op, aux: 0, a, b }
    }
}

/// Dense 1-level VM opcodes (`0..=135`) so LLVM emits ONE flat jump table.
mod vm_op {
    pub const NOP: u16 = 0;
    pub const SET_BASE_POINTER: u16 = 1;

    // Base-relative unmasked slot copies (1..=4)
    pub const COPY_1_UNMASKED: u16 = 2;
    pub const COPY_2_UNMASKED: u16 = 3;
    pub const COPY_3_UNMASKED: u16 = 4;
    pub const COPY_4_UNMASKED: u16 = 5;

    // Base-relative masked slot copies (1..=4)
    pub const COPY_1_MASKED: u16 = 6;
    pub const COPY_2_MASKED: u16 = 7;
    pub const COPY_3_MASKED: u16 = 8;
    pub const COPY_4_MASKED: u16 = 9;

    // Base-relative swizzles (1..=4)
    pub const SWIZZLE_1: u16 = 10;
    pub const SWIZZLE_2: u16 = 11;
    pub const SWIZZLE_3: u16 = 12;
    pub const SWIZZLE_4: u16 = 13;

    // Base-relative constant splats (1..=4)
    pub const SPLAT_1: u16 = 14;
    pub const SPLAT_2: u16 = 15;
    pub const SPLAT_3: u16 = 16;
    pub const SPLAT_4: u16 = 17;

    // Base-relative immutable copies (1..=4)
    pub const COPY_IMMUT_1: u16 = 18;
    pub const COPY_IMMUT_2: u16 = 19;
    pub const COPY_IMMUT_3: u16 = 20;
    pub const COPY_IMMUT_4: u16 = 21;

    // Hot float binary adjacent ops (1..=4)
    pub const ADD_F1: u16 = 22;
    pub const ADD_F2: u16 = 23;
    pub const ADD_F3: u16 = 24;
    pub const ADD_F4: u16 = 25;

    pub const SUB_F1: u16 = 26;
    pub const SUB_F2: u16 = 27;
    pub const SUB_F3: u16 = 28;
    pub const SUB_F4: u16 = 29;

    pub const MUL_F1: u16 = 30;
    pub const MUL_F2: u16 = 31;
    pub const MUL_F3: u16 = 32;
    pub const MUL_F4: u16 = 33;

    pub const DIV_F1: u16 = 34;
    pub const DIV_F2: u16 = 35;
    pub const DIV_F3: u16 = 36;
    pub const DIV_F4: u16 = 37;

    pub const MIN_F1: u16 = 38;
    pub const MIN_F2: u16 = 39;
    pub const MIN_F3: u16 = 40;
    pub const MIN_F4: u16 = 41;

    pub const MAX_F1: u16 = 42;
    pub const MAX_F2: u16 = 43;
    pub const MAX_F3: u16 = 44;
    pub const MAX_F4: u16 = 45;

    pub const CMPLT_F1: u16 = 46;
    pub const CMPLT_F2: u16 = 47;
    pub const CMPLT_F3: u16 = 48;
    pub const CMPLT_F4: u16 = 49;

    pub const CMPLE_F1: u16 = 50;
    pub const CMPLE_F2: u16 = 51;
    pub const CMPLE_F3: u16 = 52;
    pub const CMPLE_F4: u16 = 53;

    pub const CMPEQ_F1: u16 = 54;
    pub const CMPEQ_F2: u16 = 55;
    pub const CMPEQ_F3: u16 = 56;
    pub const CMPEQ_F4: u16 = 57;

    pub const CMPNE_F1: u16 = 58;
    pub const CMPNE_F2: u16 = 59;
    pub const CMPNE_F3: u16 = 60;
    pub const CMPNE_F4: u16 = 61;

    // Hot float unary ops (1..=4)
    pub const FLOOR_F1: u16 = 62;
    pub const FLOOR_F2: u16 = 63;
    pub const FLOOR_F3: u16 = 64;
    pub const FLOOR_F4: u16 = 65;

    pub const CEIL_F1: u16 = 66;
    pub const CEIL_F2: u16 = 67;
    pub const CEIL_F3: u16 = 68;
    pub const CEIL_F4: u16 = 69;

    pub const SQRT_F1: u16 = 70;
    pub const INVSQRT_F1: u16 = 71;
    pub const INVSQRT_F2: u16 = 72;
    pub const INVSQRT_F3: u16 = 73;
    pub const INVSQRT_F4: u16 = 74;
    pub const CAST_F_FROM_I1: u16 = 75;

    // Hot float mix (1..=4) & dot (2..=4)
    pub const MIX_F1: u16 = 76;
    pub const MIX_F2: u16 = 77;
    pub const MIX_F3: u16 = 78;
    pub const MIX_F4: u16 = 79;

    pub const DOT_2F: u16 = 80;
    pub const DOT_3F: u16 = 81;
    pub const DOT_4F: u16 = 82;

    // Hot immediate float ops (count == 1)
    pub const ADD_IMM_F1: u16 = 83;
    pub const SUB_IMM_F1: u16 = 84;
    pub const MUL_IMM_F1: u16 = 85;
    pub const DIV_IMM_F1: u16 = 86;
    pub const MIN_IMM_F1: u16 = 87;
    pub const MAX_IMM_F1: u16 = 88;
    pub const CMPLT_IMM_F1: u16 = 89;
    pub const CMPLE_IMM_F1: u16 = 90;
    pub const CMPEQ_IMM_F1: u16 = 91;
    pub const CMPNE_IMM_F1: u16 = 92;

    // Hot integer adjacent & immediate ops (count == 1)
    pub const ADD_I1: u16 = 93;
    pub const SUB_I1: u16 = 94;
    pub const MUL_I1: u16 = 95;
    pub const BITWISE_AND_I1: u16 = 96;
    pub const BITWISE_OR_I1: u16 = 97;
    pub const BITWISE_XOR_I1: u16 = 98;
    pub const CMPLT_I1: u16 = 99;
    pub const CMPLE_I1: u16 = 100;
    pub const CMPEQ_I1: u16 = 101;
    pub const CMPNE_I1: u16 = 102;

    pub const ADD_IMM_I1: u16 = 103;
    pub const MUL_IMM_I1: u16 = 104;
    pub const BITWISE_AND_IMM_I1: u16 = 105;
    pub const BITWISE_XOR_IMM_I1: u16 = 106;
    pub const CMPLT_IMM_I1: u16 = 107;
    pub const CMPLE_IMM_I1: u16 = 108;
    pub const CMPEQ_IMM_I1: u16 = 109;
    pub const CMPNE_IMM_I1: u16 = 110;

    // Lane masks, scratch registers, control flow
    pub const INIT_LANE_MASKS: u16 = 111;
    pub const STORE_DEVICE_XY01: u16 = 112;
    pub const EXCHANGE_SRC: u16 = 113;
    pub const LOAD_SRC: u16 = 114;
    pub const STORE_SRC: u16 = 115;
    pub const STORE_SRC_RG: u16 = 116;
    pub const LOAD_SRC_RG: u16 = 117;
    pub const STORE_SRC_A: u16 = 118;
    pub const LOAD_DST: u16 = 119;
    pub const STORE_DST: u16 = 120;
    pub const LOAD_COND_MASK: u16 = 121;
    pub const STORE_COND_MASK: u16 = 122;
    pub const MERGE_COND_MASK: u16 = 123;
    pub const MERGE_INV_COND_MASK: u16 = 124;
    pub const LOAD_LOOP_MASK: u16 = 125;
    pub const STORE_LOOP_MASK: u16 = 126;
    pub const MASK_OFF_LOOP_MASK: u16 = 127;
    pub const REENABLE_LOOP_MASK: u16 = 128;
    pub const MERGE_LOOP_MASK: u16 = 129;
    pub const CONTINUE_OP: u16 = 130;
    pub const LOAD_RETURN_MASK: u16 = 131;
    pub const STORE_RETURN_MASK: u16 = 132;
    pub const MASK_OFF_RETURN_MASK: u16 = 133;
    pub const BRANCH_IF_ALL_ACTIVE: u16 = 134;
    pub const BRANCH_IF_ANY_ACTIVE: u16 = 135;
    pub const BRANCH_IF_NO_ACTIVE: u16 = 136;
    pub const JUMP: u16 = 137;

    // Rare VM ops & raster stages fallback
    pub const GENERIC_STAGE: u16 = 138;
}

const VM_STACK_INST_CAP: usize = 512;
const VM_INST_SCRATCH_MAX_CAP: usize = 4096; // 4096 * 16 B = 64 KB cap per thread

std::thread_local! {
    static VM_INST_SCRATCH: std::cell::Cell<Vec<VmInst>> = const { std::cell::Cell::new(Vec::new()) };
}

struct VmInstScratchGuard(Vec<VmInst>);

impl VmInstScratchGuard {
    #[cold]
    #[inline(never)]
    fn take_compiled(stages: &[HighpStage]) -> Self {
        let mut buf = VM_INST_SCRATCH
            .try_with(|cell| cell.take())
            .unwrap_or_default();
        buf.clear();
        buf.resize(stages.len(), VmInst::NOP);
        compile_vm_insts_into(stages, &mut buf);
        Self(buf)
    }

    #[inline(always)]
    fn as_slice(&self) -> &[VmInst] {
        &self.0
    }
}

impl Drop for VmInstScratchGuard {
    fn drop(&mut self) {
        let mut buf = core::mem::take(&mut self.0);
        buf.clear();
        if buf.capacity() > VM_INST_SCRATCH_MAX_CAP {
            buf.shrink_to(VM_INST_SCRATCH_MAX_CAP);
        }
        let _ = VM_INST_SCRATCH.try_with(|cell| {
            let prev = cell.replace(buf);
            if prev.capacity() > 0 {
                // Rare re-entrancy case: keep whichever buffer has the larger capacity.
                let cur = cell.take();
                cell.set(if prev.capacity() > cur.capacity() { prev } else { cur });
            }
        });
    }
}

#[inline(never)]
fn compile_vm_stage(stage: &HighpStage) -> VmInst {
    match *stage {
        HighpStage::StackCheckpoint | HighpStage::StackRewind => VmInst::NOP,
        HighpStage::SetBasePointer { base_id } => {
            VmInst::new(vm_op::SET_BASE_POINTER, 0, base_id as u64)
        }
        HighpStage::CopySlotsUnmasked {
            dst,
            src,
            count: c @ 1..=4,
        } => VmInst::new(vm_op::COPY_1_UNMASKED + (c as u16 - 1), dst, src as u64),
        HighpStage::CopySlotsMasked {
            dst,
            src,
            count: c @ 1..=4,
        } => VmInst::new(vm_op::COPY_1_MASKED + (c as u16 - 1), dst, src as u64),
        HighpStage::SwizzleSlots {
            dst,
            offsets,
            count: c @ 1..=4,
        } => VmInst::new(
            vm_op::SWIZZLE_1 + (c as u16 - 1),
            dst,
            u32::from_le_bytes(offsets) as u64,
        ),
        HighpStage::SplatConstant {
            value,
            dst,
            count: c @ 1..=4,
        } => VmInst::new(vm_op::SPLAT_1 + (c as u16 - 1), dst, (value as u32) as u64),
        HighpStage::CopyImmutablesUnmasked {
            dst,
            src,
            count: c @ 1..=4,
        } => VmInst::new(vm_op::COPY_IMMUT_1 + (c as u16 - 1), dst, src as u64),

        HighpStage::BinaryAdjacent {
            kind,
            ptr_id,
            count: c @ 1..=4,
        } => {
            let base = match kind {
                BinaryOpKind::AddFloat => Some(vm_op::ADD_F1),
                BinaryOpKind::SubFloat => Some(vm_op::SUB_F1),
                BinaryOpKind::MulFloat => Some(vm_op::MUL_F1),
                BinaryOpKind::DivFloat => Some(vm_op::DIV_F1),
                BinaryOpKind::MinFloat => Some(vm_op::MIN_F1),
                BinaryOpKind::MaxFloat => Some(vm_op::MAX_F1),
                BinaryOpKind::CmpltFloat => Some(vm_op::CMPLT_F1),
                BinaryOpKind::CmpleFloat => Some(vm_op::CMPLE_F1),
                BinaryOpKind::CmpeqFloat => Some(vm_op::CMPEQ_F1),
                BinaryOpKind::CmpneFloat => Some(vm_op::CMPNE_F1),
                _ => None,
            };
            if let Some(op_base) = base {
                VmInst::new(op_base + (c as u16 - 1), 0, ptr_id as u64)
            } else if c == 1 {
                let iop = match kind {
                    BinaryOpKind::AddInt => Some(vm_op::ADD_I1),
                    BinaryOpKind::SubInt => Some(vm_op::SUB_I1),
                    BinaryOpKind::MulInt => Some(vm_op::MUL_I1),
                    BinaryOpKind::BitwiseAndInt => Some(vm_op::BITWISE_AND_I1),
                    BinaryOpKind::BitwiseOrInt => Some(vm_op::BITWISE_OR_I1),
                    BinaryOpKind::BitwiseXorInt => Some(vm_op::BITWISE_XOR_I1),
                    BinaryOpKind::CmpltInt => Some(vm_op::CMPLT_I1),
                    BinaryOpKind::CmpleInt => Some(vm_op::CMPLE_I1),
                    BinaryOpKind::CmpeqInt => Some(vm_op::CMPEQ_I1),
                    BinaryOpKind::CmpneInt => Some(vm_op::CMPNE_I1),
                    _ => None,
                };
                match iop {
                    Some(op) => VmInst::new(op, 0, ptr_id as u64),
                    None => VmInst::new(vm_op::GENERIC_STAGE, 0, 0),
                }
            } else {
                VmInst::new(vm_op::GENERIC_STAGE, 0, 0)
            }
        }

        HighpStage::BinaryImm {
            kind,
            value,
            dst,
            count: 1,
        } => {
            let op = match kind {
                BinaryOpKind::AddFloat => Some(vm_op::ADD_IMM_F1),
                BinaryOpKind::SubFloat => Some(vm_op::SUB_IMM_F1),
                BinaryOpKind::MulFloat => Some(vm_op::MUL_IMM_F1),
                BinaryOpKind::DivFloat => Some(vm_op::DIV_IMM_F1),
                BinaryOpKind::MinFloat => Some(vm_op::MIN_IMM_F1),
                BinaryOpKind::MaxFloat => Some(vm_op::MAX_IMM_F1),
                BinaryOpKind::CmpltFloat => Some(vm_op::CMPLT_IMM_F1),
                BinaryOpKind::CmpleFloat => Some(vm_op::CMPLE_IMM_F1),
                BinaryOpKind::CmpeqFloat => Some(vm_op::CMPEQ_IMM_F1),
                BinaryOpKind::CmpneFloat => Some(vm_op::CMPNE_IMM_F1),
                BinaryOpKind::AddInt => Some(vm_op::ADD_IMM_I1),
                BinaryOpKind::MulInt => Some(vm_op::MUL_IMM_I1),
                BinaryOpKind::BitwiseAndInt => Some(vm_op::BITWISE_AND_IMM_I1),
                BinaryOpKind::BitwiseXorInt => Some(vm_op::BITWISE_XOR_IMM_I1),
                BinaryOpKind::CmpltInt => Some(vm_op::CMPLT_IMM_I1),
                BinaryOpKind::CmpleInt => Some(vm_op::CMPLE_IMM_I1),
                BinaryOpKind::CmpeqInt => Some(vm_op::CMPEQ_IMM_I1),
                BinaryOpKind::CmpneInt => Some(vm_op::CMPNE_IMM_I1),
                _ => None,
            };
            match op {
                Some(op) => VmInst::new(op, dst, (value as u32) as u64),
                None => VmInst::new(vm_op::GENERIC_STAGE, 0, 0),
            }
        }

        HighpStage::UnarySlot {
            kind,
            ptr_id,
            count: c @ 1..=4,
        } => match (kind, c) {
            (UnaryOpKind::FloorFloat, _) => {
                VmInst::new(vm_op::FLOOR_F1 + (c as u16 - 1), 0, ptr_id as u64)
            }
            (UnaryOpKind::CeilFloat, _) => {
                VmInst::new(vm_op::CEIL_F1 + (c as u16 - 1), 0, ptr_id as u64)
            }
            (UnaryOpKind::SqrtFloat, 1) => VmInst::new(vm_op::SQRT_F1, 0, ptr_id as u64),
            (UnaryOpKind::InvsqrtFloat, _) => {
                VmInst::new(vm_op::INVSQRT_F1 + (c as u16 - 1), 0, ptr_id as u64)
            }
            (UnaryOpKind::CastToFloatFromInt, 1) => {
                VmInst::new(vm_op::CAST_F_FROM_I1, 0, ptr_id as u64)
            }
            _ => VmInst::new(vm_op::GENERIC_STAGE, 0, 0),
        },

        HighpStage::TernaryAdjacent {
            kind: TernaryOpKind::MixFloat,
            ptr_id,
            count: c @ 1..=4,
        } => VmInst::new(vm_op::MIX_F1 + (c as u16 - 1), 0, ptr_id as u64),

        HighpStage::DotFloats {
            ptr_id,
            count: c @ 2..=4,
        } => VmInst::new(vm_op::DOT_2F + (c as u16 - 2), 0, ptr_id as u64),

        HighpStage::InitLaneMasks { tail_id } => {
            VmInst::new(vm_op::INIT_LANE_MASKS, 0, tail_id as u64)
        }
        HighpStage::StoreDeviceXy01 { ptr_id } => {
            VmInst::new(vm_op::STORE_DEVICE_XY01, 0, ptr_id as u64)
        }
        HighpStage::ExchangeSrc { ptr_id } => VmInst::new(vm_op::EXCHANGE_SRC, 0, ptr_id as u64),
        HighpStage::LoadSrc { ptr_id } => VmInst::new(vm_op::LOAD_SRC, 0, ptr_id as u64),
        HighpStage::StoreSrc { ptr_id } => VmInst::new(vm_op::STORE_SRC, 0, ptr_id as u64),
        HighpStage::StoreSrcRg { ptr_id } => VmInst::new(vm_op::STORE_SRC_RG, 0, ptr_id as u64),
        HighpStage::LoadSrcRg { ptr_id } => VmInst::new(vm_op::LOAD_SRC_RG, 0, ptr_id as u64),
        HighpStage::StoreSrcA { ptr_id } => VmInst::new(vm_op::STORE_SRC_A, 0, ptr_id as u64),
        HighpStage::LoadDst { ptr_id } => VmInst::new(vm_op::LOAD_DST, 0, ptr_id as u64),
        HighpStage::StoreDst { ptr_id } => VmInst::new(vm_op::STORE_DST, 0, ptr_id as u64),
        HighpStage::LoadConditionMask { ptr_id } => {
            VmInst::new(vm_op::LOAD_COND_MASK, 0, ptr_id as u64)
        }
        HighpStage::StoreConditionMask { ptr_id } => {
            VmInst::new(vm_op::STORE_COND_MASK, 0, ptr_id as u64)
        }
        HighpStage::MergeConditionMask { ptr_id } => {
            VmInst::new(vm_op::MERGE_COND_MASK, 0, ptr_id as u64)
        }
        HighpStage::MergeInvConditionMask { ptr_id } => {
            VmInst::new(vm_op::MERGE_INV_COND_MASK, 0, ptr_id as u64)
        }
        HighpStage::LoadLoopMask { ptr_id } => VmInst::new(vm_op::LOAD_LOOP_MASK, 0, ptr_id as u64),
        HighpStage::StoreLoopMask { ptr_id } => {
            VmInst::new(vm_op::STORE_LOOP_MASK, 0, ptr_id as u64)
        }
        HighpStage::MaskOffLoopMask => VmInst::new(vm_op::MASK_OFF_LOOP_MASK, 0, 0),
        HighpStage::ReenableLoopMask { ptr_id } => {
            VmInst::new(vm_op::REENABLE_LOOP_MASK, 0, ptr_id as u64)
        }
        HighpStage::MergeLoopMask { ptr_id } => {
            VmInst::new(vm_op::MERGE_LOOP_MASK, 0, ptr_id as u64)
        }
        HighpStage::ContinueOp { ptr_id } => VmInst::new(vm_op::CONTINUE_OP, 0, ptr_id as u64),
        HighpStage::LoadReturnMask { ptr_id } => {
            VmInst::new(vm_op::LOAD_RETURN_MASK, 0, ptr_id as u64)
        }
        HighpStage::StoreReturnMask { ptr_id } => {
            VmInst::new(vm_op::STORE_RETURN_MASK, 0, ptr_id as u64)
        }
        HighpStage::MaskOffReturnMask => VmInst::new(vm_op::MASK_OFF_RETURN_MASK, 0, 0),
        HighpStage::BranchIfAllLanesActive { offset, tail_id } => {
            VmInst::new(vm_op::BRANCH_IF_ALL_ACTIVE, offset as u32, tail_id as u64)
        }
        HighpStage::BranchIfAnyLanesActive { offset } => {
            VmInst::new(vm_op::BRANCH_IF_ANY_ACTIVE, offset as u32, 0)
        }
        HighpStage::BranchIfNoLanesActive { offset } => {
            VmInst::new(vm_op::BRANCH_IF_NO_ACTIVE, offset as u32, 0)
        }
        HighpStage::Jump { offset } => VmInst::new(vm_op::JUMP, offset as u32, 0),
        _ => VmInst::new(vm_op::GENERIC_STAGE, 0, 0),
    }
}

#[inline(never)]
fn compile_vm_insts_into(stages: &[HighpStage], out: &mut [VmInst]) {
    for (dst, stage) in out.iter_mut().zip(stages.iter()) {
        *dst = compile_vm_stage(stage);
    }
}

#[inline(always)]
fn run_vm_insts_loop<M: HighpMemory, F>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    vm_insts: &[VmInst],
    mem: &mut M,
    mut exec_generic: F,
) where
    F: FnMut(&HighpStage, usize, usize, usize, &mut M, &mut HighpRegs) -> isize,
{
    let len = vm_insts.len().min(stages.len());
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(HIGHP_N);
            let is_tail = count < HIGHP_N;
            if is_tail {
                mem.set_tail(count as u8);
            }
            let mut regs = HighpRegs::default();
            let mut pc = 0usize;
            while pc < len {
                let inst = &vm_insts[pc];
                match inst.op {
                    vm_op::NOP => {
                        pc += 1;
                    }
                    vm_op::SET_BASE_POINTER => {
                        let base_id = inst.b as usize;
                        regs.base_id = base_id;
                        mem.set_base_ptr(base_id);
                        pc += 1;
                    }

                    // ---- Base-relative unmasked copies (1..=4) ----
                    vm_op::COPY_1_UNMASKED => {
                        mem.copy_base_slots_unmasked(regs.base_id, inst.a as usize, inst.b as usize, 1);
                        pc += 1;
                    }
                    vm_op::COPY_2_UNMASKED => {
                        mem.copy_base_slots_unmasked(regs.base_id, inst.a as usize, inst.b as usize, 2);
                        pc += 1;
                    }
                    vm_op::COPY_3_UNMASKED => {
                        mem.copy_base_slots_unmasked(regs.base_id, inst.a as usize, inst.b as usize, 3);
                        pc += 1;
                    }
                    vm_op::COPY_4_UNMASKED => {
                        mem.copy_base_slots_unmasked(regs.base_id, inst.a as usize, inst.b as usize, 4);
                        pc += 1;
                    }

                    // ---- Base-relative masked copies (1..=4) ----
                    vm_op::COPY_1_MASKED => {
                        mem.copy_base_slots_masked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            1,
                            &regs.a,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_2_MASKED => {
                        mem.copy_base_slots_masked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            2,
                            &regs.a,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_3_MASKED => {
                        mem.copy_base_slots_masked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            3,
                            &regs.a,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_4_MASKED => {
                        mem.copy_base_slots_masked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            4,
                            &regs.a,
                        );
                        pc += 1;
                    }

                    // ---- Base-relative swizzles (1..=4) ----
                    vm_op::SWIZZLE_1 => {
                        mem.swizzle_base_slots(
                            regs.base_id,
                            inst.a as usize,
                            (inst.b as u32).to_le_bytes(),
                            1,
                        );
                        pc += 1;
                    }
                    vm_op::SWIZZLE_2 => {
                        mem.swizzle_base_slots(
                            regs.base_id,
                            inst.a as usize,
                            (inst.b as u32).to_le_bytes(),
                            2,
                        );
                        pc += 1;
                    }
                    vm_op::SWIZZLE_3 => {
                        mem.swizzle_base_slots(
                            regs.base_id,
                            inst.a as usize,
                            (inst.b as u32).to_le_bytes(),
                            3,
                        );
                        pc += 1;
                    }
                    vm_op::SWIZZLE_4 => {
                        mem.swizzle_base_slots(
                            regs.base_id,
                            inst.a as usize,
                            (inst.b as u32).to_le_bytes(),
                            4,
                        );
                        pc += 1;
                    }

                    // ---- Base-relative splats (1..=4) ----
                    vm_op::SPLAT_1 => {
                        mem.splat_base_constant(regs.base_id, inst.a as usize, inst.b as u32, 1);
                        pc += 1;
                    }
                    vm_op::SPLAT_2 => {
                        mem.splat_base_constant(regs.base_id, inst.a as usize, inst.b as u32, 2);
                        pc += 1;
                    }
                    vm_op::SPLAT_3 => {
                        mem.splat_base_constant(regs.base_id, inst.a as usize, inst.b as u32, 3);
                        pc += 1;
                    }
                    vm_op::SPLAT_4 => {
                        mem.splat_base_constant(regs.base_id, inst.a as usize, inst.b as u32, 4);
                        pc += 1;
                    }

                    // ---- Base-relative immutable copies (1..=4) ----
                    vm_op::COPY_IMMUT_1 => {
                        mem.copy_base_immutables_unmasked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            1,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_IMMUT_2 => {
                        mem.copy_base_immutables_unmasked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            2,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_IMMUT_3 => {
                        mem.copy_base_immutables_unmasked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            3,
                        );
                        pc += 1;
                    }
                    vm_op::COPY_IMMUT_4 => {
                        mem.copy_base_immutables_unmasked(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as usize,
                            4,
                        );
                        pc += 1;
                    }

                    // ---- Hot float binary adjacent (1..=4) ----
                    vm_op::ADD_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Add);
                        pc += 1;
                    }
                    vm_op::ADD_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Add);
                        pc += 1;
                    }
                    vm_op::ADD_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Add);
                        pc += 1;
                    }
                    vm_op::ADD_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Add);
                        pc += 1;
                    }
                    vm_op::SUB_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Sub);
                        pc += 1;
                    }
                    vm_op::SUB_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Sub);
                        pc += 1;
                    }
                    vm_op::SUB_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Sub);
                        pc += 1;
                    }
                    vm_op::SUB_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Sub);
                        pc += 1;
                    }
                    vm_op::MUL_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Mul);
                        pc += 1;
                    }
                    vm_op::MUL_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Mul);
                        pc += 1;
                    }
                    vm_op::MUL_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Mul);
                        pc += 1;
                    }
                    vm_op::MUL_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Mul);
                        pc += 1;
                    }
                    vm_op::DIV_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Div);
                        pc += 1;
                    }
                    vm_op::DIV_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Div);
                        pc += 1;
                    }
                    vm_op::DIV_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Div);
                        pc += 1;
                    }
                    vm_op::DIV_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Div);
                        pc += 1;
                    }
                    vm_op::MIN_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Min);
                        pc += 1;
                    }
                    vm_op::MIN_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Min);
                        pc += 1;
                    }
                    vm_op::MIN_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Min);
                        pc += 1;
                    }
                    vm_op::MIN_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Min);
                        pc += 1;
                    }
                    vm_op::MAX_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Max);
                        pc += 1;
                    }
                    vm_op::MAX_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Max);
                        pc += 1;
                    }
                    vm_op::MAX_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Max);
                        pc += 1;
                    }
                    vm_op::MAX_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Max);
                        pc += 1;
                    }
                    vm_op::CMPLT_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Cmplt);
                        pc += 1;
                    }
                    vm_op::CMPLT_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Cmplt);
                        pc += 1;
                    }
                    vm_op::CMPLT_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Cmplt);
                        pc += 1;
                    }
                    vm_op::CMPLT_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Cmplt);
                        pc += 1;
                    }
                    vm_op::CMPLE_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Cmple);
                        pc += 1;
                    }
                    vm_op::CMPLE_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Cmple);
                        pc += 1;
                    }
                    vm_op::CMPLE_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Cmple);
                        pc += 1;
                    }
                    vm_op::CMPLE_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Cmple);
                        pc += 1;
                    }
                    vm_op::CMPEQ_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Cmpeq);
                        pc += 1;
                    }
                    vm_op::CMPEQ_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Cmpeq);
                        pc += 1;
                    }
                    vm_op::CMPEQ_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Cmpeq);
                        pc += 1;
                    }
                    vm_op::CMPEQ_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Cmpeq);
                        pc += 1;
                    }
                    vm_op::CMPNE_F1 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 1, HotFloatBinOp::Cmpne);
                        pc += 1;
                    }
                    vm_op::CMPNE_F2 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 2, HotFloatBinOp::Cmpne);
                        pc += 1;
                    }
                    vm_op::CMPNE_F3 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 3, HotFloatBinOp::Cmpne);
                        pc += 1;
                    }
                    vm_op::CMPNE_F4 => {
                        mem.slot_binary_adj_f32(inst.b as usize, 4, HotFloatBinOp::Cmpne);
                        pc += 1;
                    }

                    // ---- Hot float unary (1..=4) ----
                    vm_op::FLOOR_F1 => {
                        mem.slot_unary_f32(inst.b as usize, 1, HotFloatUnaryOp::Floor);
                        pc += 1;
                    }
                    vm_op::FLOOR_F2 => {
                        mem.slot_unary_f32(inst.b as usize, 2, HotFloatUnaryOp::Floor);
                        pc += 1;
                    }
                    vm_op::FLOOR_F3 => {
                        mem.slot_unary_f32(inst.b as usize, 3, HotFloatUnaryOp::Floor);
                        pc += 1;
                    }
                    vm_op::FLOOR_F4 => {
                        mem.slot_unary_f32(inst.b as usize, 4, HotFloatUnaryOp::Floor);
                        pc += 1;
                    }
                    vm_op::CEIL_F1 => {
                        mem.slot_unary_f32(inst.b as usize, 1, HotFloatUnaryOp::Ceil);
                        pc += 1;
                    }
                    vm_op::CEIL_F2 => {
                        mem.slot_unary_f32(inst.b as usize, 2, HotFloatUnaryOp::Ceil);
                        pc += 1;
                    }
                    vm_op::CEIL_F3 => {
                        mem.slot_unary_f32(inst.b as usize, 3, HotFloatUnaryOp::Ceil);
                        pc += 1;
                    }
                    vm_op::CEIL_F4 => {
                        mem.slot_unary_f32(inst.b as usize, 4, HotFloatUnaryOp::Ceil);
                        pc += 1;
                    }
                    vm_op::SQRT_F1 => {
                        mem.slot_unary_f32(inst.b as usize, 1, HotFloatUnaryOp::Sqrt);
                        pc += 1;
                    }
                    vm_op::INVSQRT_F1 => {
                        mem.slot_unary_f32(inst.b as usize, 1, HotFloatUnaryOp::Invsqrt);
                        pc += 1;
                    }
                    vm_op::INVSQRT_F2 => {
                        mem.slot_unary_f32(inst.b as usize, 2, HotFloatUnaryOp::Invsqrt);
                        pc += 1;
                    }
                    vm_op::INVSQRT_F3 => {
                        mem.slot_unary_f32(inst.b as usize, 3, HotFloatUnaryOp::Invsqrt);
                        pc += 1;
                    }
                    vm_op::INVSQRT_F4 => {
                        mem.slot_unary_f32(inst.b as usize, 4, HotFloatUnaryOp::Invsqrt);
                        pc += 1;
                    }
                    vm_op::CAST_F_FROM_I1 => {
                        mem.slot_unary_f32(inst.b as usize, 1, HotFloatUnaryOp::CastToFloatFromInt);
                        pc += 1;
                    }

                    // ---- Hot mix (1..=4) & dot (2..=4) ----
                    vm_op::MIX_F1 => {
                        mem.slot_mix_f32(inst.b as usize, 1);
                        pc += 1;
                    }
                    vm_op::MIX_F2 => {
                        mem.slot_mix_f32(inst.b as usize, 2);
                        pc += 1;
                    }
                    vm_op::MIX_F3 => {
                        mem.slot_mix_f32(inst.b as usize, 3);
                        pc += 1;
                    }
                    vm_op::MIX_F4 => {
                        mem.slot_mix_f32(inst.b as usize, 4);
                        pc += 1;
                    }
                    vm_op::DOT_2F => {
                        mem.slot_dot_f32(inst.b as usize, 2);
                        pc += 1;
                    }
                    vm_op::DOT_3F => {
                        mem.slot_dot_f32(inst.b as usize, 3);
                        pc += 1;
                    }
                    vm_op::DOT_4F => {
                        mem.slot_dot_f32(inst.b as usize, 4);
                        pc += 1;
                    }

                    // ---- Hot immediate float ops (count == 1) ----
                    vm_op::ADD_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Add,
                        );
                        pc += 1;
                    }
                    vm_op::SUB_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Sub,
                        );
                        pc += 1;
                    }
                    vm_op::MUL_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Mul,
                        );
                        pc += 1;
                    }
                    vm_op::DIV_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Div,
                        );
                        pc += 1;
                    }
                    vm_op::MIN_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Min,
                        );
                        pc += 1;
                    }
                    vm_op::MAX_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Max,
                        );
                        pc += 1;
                    }
                    vm_op::CMPLT_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Cmplt,
                        );
                        pc += 1;
                    }
                    vm_op::CMPLE_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Cmple,
                        );
                        pc += 1;
                    }
                    vm_op::CMPEQ_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Cmpeq,
                        );
                        pc += 1;
                    }
                    vm_op::CMPNE_IMM_F1 => {
                        mem.slot_binary_imm_f32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotFloatBinOp::Cmpne,
                        );
                        pc += 1;
                    }

                    // ---- Hot integer adjacent & immediate ops (count == 1) ----
                    vm_op::ADD_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Add);
                        pc += 1;
                    }
                    vm_op::SUB_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Sub);
                        pc += 1;
                    }
                    vm_op::MUL_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Mul);
                        pc += 1;
                    }
                    vm_op::BITWISE_AND_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::And);
                        pc += 1;
                    }
                    vm_op::BITWISE_OR_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Or);
                        pc += 1;
                    }
                    vm_op::BITWISE_XOR_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Xor);
                        pc += 1;
                    }
                    vm_op::CMPLT_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Cmplt);
                        pc += 1;
                    }
                    vm_op::CMPLE_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Cmple);
                        pc += 1;
                    }
                    vm_op::CMPEQ_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Cmpeq);
                        pc += 1;
                    }
                    vm_op::CMPNE_I1 => {
                        mem.slot_binary_adj_i32(inst.b as usize, HotIntBinOp::Cmpne);
                        pc += 1;
                    }
                    vm_op::ADD_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Add,
                        );
                        pc += 1;
                    }
                    vm_op::MUL_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Mul,
                        );
                        pc += 1;
                    }
                    vm_op::BITWISE_AND_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::And,
                        );
                        pc += 1;
                    }
                    vm_op::BITWISE_XOR_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Xor,
                        );
                        pc += 1;
                    }
                    vm_op::CMPLT_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Cmplt,
                        );
                        pc += 1;
                    }
                    vm_op::CMPLE_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Cmple,
                        );
                        pc += 1;
                    }
                    vm_op::CMPEQ_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Cmpeq,
                        );
                        pc += 1;
                    }
                    vm_op::CMPNE_IMM_I1 => {
                        mem.slot_binary_imm_i32(
                            regs.base_id,
                            inst.a as usize,
                            inst.b as u32,
                            HotIntBinOp::Cmpne,
                        );
                        pc += 1;
                    }

                    // ---- Lane masks, scratch registers & control flow ----
                    vm_op::INIT_LANE_MASKS => {
                        skrp_vm::init_lane_masks(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::STORE_DEVICE_XY01 => {
                        skrp_vm::store_device_xy01(mem, inst.b as usize, dx, dy);
                        pc += 1;
                    }
                    vm_op::EXCHANGE_SRC => {
                        skrp_vm::exchange_src(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::LOAD_SRC => {
                        let ptr_id = inst.b as usize;
                        regs.r = mem.load_slot_f32(ptr_id, 0);
                        regs.g = mem.load_slot_f32(ptr_id, SLOT_BYTES);
                        regs.b = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
                        regs.a = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
                        pc += 1;
                    }
                    vm_op::STORE_SRC => {
                        let ptr_id = inst.b as usize;
                        mem.store_slot_f32(ptr_id, 0, regs.r);
                        mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.g);
                        mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, regs.b);
                        mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, regs.a);
                        pc += 1;
                    }
                    vm_op::STORE_SRC_RG => {
                        let ptr_id = inst.b as usize;
                        mem.store_slot_f32(ptr_id, 0, regs.r);
                        mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.g);
                        pc += 1;
                    }
                    vm_op::LOAD_SRC_RG => {
                        let ptr_id = inst.b as usize;
                        regs.r = mem.load_slot_f32(ptr_id, 0);
                        regs.g = mem.load_slot_f32(ptr_id, SLOT_BYTES);
                        pc += 1;
                    }
                    vm_op::STORE_SRC_A => {
                        mem.store_slot_f32(inst.b as usize, 0, regs.a);
                        pc += 1;
                    }
                    vm_op::LOAD_DST => {
                        let ptr_id = inst.b as usize;
                        regs.dr = mem.load_slot_f32(ptr_id, 0);
                        regs.dg = mem.load_slot_f32(ptr_id, SLOT_BYTES);
                        regs.db = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
                        regs.da = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
                        pc += 1;
                    }
                    vm_op::STORE_DST => {
                        let ptr_id = inst.b as usize;
                        mem.store_slot_f32(ptr_id, 0, regs.dr);
                        mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.dg);
                        mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, regs.db);
                        mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, regs.da);
                        pc += 1;
                    }
                    vm_op::LOAD_COND_MASK => {
                        skrp_vm::load_condition_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::STORE_COND_MASK => {
                        skrp_vm::store_condition_mask(mem, inst.b as usize, &regs);
                        pc += 1;
                    }
                    vm_op::MERGE_COND_MASK => {
                        skrp_vm::merge_condition_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::MERGE_INV_COND_MASK => {
                        skrp_vm::merge_inv_condition_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::LOAD_LOOP_MASK => {
                        skrp_vm::load_loop_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::STORE_LOOP_MASK => {
                        skrp_vm::store_loop_mask(mem, inst.b as usize, &regs);
                        pc += 1;
                    }
                    vm_op::MASK_OFF_LOOP_MASK => {
                        skrp_vm::mask_off_loop_mask(&mut regs);
                        pc += 1;
                    }
                    vm_op::REENABLE_LOOP_MASK => {
                        skrp_vm::reenable_loop_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::MERGE_LOOP_MASK => {
                        skrp_vm::merge_loop_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::CONTINUE_OP => {
                        skrp_vm::continue_op(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::LOAD_RETURN_MASK => {
                        skrp_vm::load_return_mask(mem, inst.b as usize, &mut regs);
                        pc += 1;
                    }
                    vm_op::STORE_RETURN_MASK => {
                        skrp_vm::store_return_mask(mem, inst.b as usize, &regs);
                        pc += 1;
                    }
                    vm_op::MASK_OFF_RETURN_MASK => {
                        skrp_vm::mask_off_return_mask(&mut regs);
                        pc += 1;
                    }
                    vm_op::BRANCH_IF_ALL_ACTIVE => {
                        let delta = skrp_vm::branch_if_all_lanes_active(
                            mem,
                            inst.a as i32,
                            inst.b as usize,
                            &regs,
                        );
                        pc = pc.wrapping_add_signed(delta);
                    }
                    vm_op::BRANCH_IF_ANY_ACTIVE => {
                        let delta = skrp_vm::branch_if_any_lanes_active(inst.a as i32, &regs);
                        pc = pc.wrapping_add_signed(delta);
                    }
                    vm_op::BRANCH_IF_NO_ACTIVE => {
                        let delta = skrp_vm::branch_if_no_lanes_active(inst.a as i32, &regs);
                        pc = pc.wrapping_add_signed(delta);
                    }
                    vm_op::JUMP => {
                        pc = pc.wrapping_add_signed((inst.a as i32) as isize);
                    }

                    // ---- Cold fallback for rare VM & raster stages ----
                    _ => {
                        let delta = exec_generic(&stages[pc], dx, dy, count, mem, &mut regs);
                        pc = pc.wrapping_add_signed(delta);
                    }
                }
            }
            if is_tail {
                mem.set_tail(0xFF);
            }
            dx += count;
        }
    }
}

#[cfg(not(target_arch = "x86_64"))]
#[inline(never)]
fn run_vm_insts_loop_scalar<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    vm_insts: &[VmInst],
    mem: &mut M,
) {
    run_vm_insts_loop(
        x0,
        y0,
        xlimit,
        ylimit,
        stages,
        vm_insts,
        mem,
        exec_generic_vm_stage_scalar,
    );
}

#[cfg(not(target_arch = "x86_64"))]
#[inline(never)]
fn run_vm_pipeline_scalar<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    let mut stack_buf = [VmInst::NOP; VM_STACK_INST_CAP];
    let tls_guard: VmInstScratchGuard;
    let vm_insts: &[VmInst] = if stages.len() <= VM_STACK_INST_CAP {
        compile_vm_insts_into(stages, &mut stack_buf[..stages.len()]);
        &stack_buf[..stages.len()]
    } else {
        tls_guard = VmInstScratchGuard::take_compiled(stages);
        tls_guard.as_slice()
    };
    run_vm_insts_loop_scalar(x0, y0, xlimit, ylimit, stages, vm_insts, mem);
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn run_vm_insts_loop_avx2<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    vm_insts: &[VmInst],
    mem: &mut M,
) {
    run_vm_insts_loop(
        x0,
        y0,
        xlimit,
        ylimit,
        stages,
        vm_insts,
        mem,
        |stage, dx, dy, count, mem, regs| {
            exec_generic_vm_stage_avx2(stage, dx, dy, count, mem, regs)
        },
    );
}

#[cfg(target_arch = "x86_64")]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn run_vm_pipeline_avx2<M: HighpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[HighpStage],
    mem: &mut M,
) {
    let mut stack_buf = [VmInst::NOP; VM_STACK_INST_CAP];
    let tls_guard: VmInstScratchGuard;
    let vm_insts: &[VmInst] = if stages.len() <= VM_STACK_INST_CAP {
        compile_vm_insts_into(stages, &mut stack_buf[..stages.len()]);
        &stack_buf[..stages.len()]
    } else {
        tls_guard = VmInstScratchGuard::take_compiled(stages);
        tls_guard.as_slice()
    };
    run_vm_insts_loop_avx2(x0, y0, xlimit, ylimit, stages, vm_insts, mem);
}

#[cfg(not(target_arch = "x86_64"))]
#[cold]
#[inline(never)]
fn exec_generic_vm_stage_scalar<M: HighpMemory>(
    stage: &HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut HighpRegs,
) -> isize {
    exec_vm_or_raster_scalar(*stage, dx, dy, count, mem, regs)
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
#[target_feature(enable = "avx2,fma")]
fn exec_generic_vm_stage_avx2<M: HighpMemory>(
    stage: &HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut HighpRegs,
) -> isize {
    match *stage {
        HighpStage::CaseOp {
            expected_value,
            offset,
        } => {
            skrp_vm::case_op(mem, expected_value, offset, regs);
        }
        HighpStage::BranchIfNoActiveLanesEq {
            offset,
            value,
            ptr_id,
        } => {
            return skrp_vm::branch_if_no_active_lanes_eq(mem, offset, value, ptr_id, regs);
        }
        HighpStage::CopyUniform {
            dst_ptr_id,
            src_ptr_id,
            count,
        } => {
            skrp_vm::copy_uniform(mem, dst_ptr_id, src_ptr_id, count);
        }
        HighpStage::SplatConstant { value, dst, count } => {
            skrp_vm::splat_constant(mem, regs.base_id, value, dst, count);
        }
        HighpStage::CopySlotsMasked { dst, src, count } => {
            skrp_vm::copy_slots_masked(mem, regs.base_id, dst, src, count, regs);
        }
        HighpStage::CopySlotsUnmasked { dst, src, count } => {
            skrp_vm::copy_slots_unmasked(mem, regs.base_id, dst, src, count);
        }
        HighpStage::CopyImmutablesUnmasked { dst, src, count } => {
            skrp_vm::copy_immutables_unmasked(mem, regs.base_id, dst, src, count);
        }
        HighpStage::SwizzleCopyMasked { swiz_id, count } => {
            skrp_vm::swizzle_copy_masked(mem, swiz_id, count, regs);
        }
        HighpStage::SwizzleSlots {
            dst,
            offsets,
            count,
        } => {
            skrp_vm::swizzle_slots(mem, regs.base_id, dst, offsets, count);
        }
        HighpStage::Shuffle { shuffle_id } => {
            skrp_vm::shuffle(mem, shuffle_id);
        }
        HighpStage::CopyFromIndirectUnmasked { indirect_id } => {
            skrp_vm::copy_from_indirect_unmasked(mem, indirect_id);
        }
        HighpStage::CopyFromIndirectUniformUnmasked { indirect_id } => {
            skrp_vm::copy_from_indirect_uniform_unmasked(mem, indirect_id);
        }
        HighpStage::CopyToIndirectMasked { indirect_id } => {
            skrp_vm::copy_to_indirect_masked(mem, indirect_id, regs);
        }
        HighpStage::SwizzleCopyToIndirectMasked { indirect_id } => {
            skrp_vm::swizzle_copy_to_indirect_masked(mem, indirect_id, regs);
        }
        HighpStage::UnarySlot {
            kind,
            ptr_id,
            count,
        } => {
            skrp_vm::exec_unary_slot_avx2(mem, kind, ptr_id, count);
        }
        HighpStage::InverseMat2 { ptr_id } => {
            skrp_vm::inverse_mat2_avx2(mem, ptr_id);
        }
        HighpStage::InverseMat3 { ptr_id } => {
            skrp_vm::inverse_mat3_avx2(mem, ptr_id);
        }
        HighpStage::InverseMat4 { ptr_id } => {
            skrp_vm::inverse_mat4_avx2(mem, ptr_id);
        }
        HighpStage::BinaryAdjacent {
            kind,
            ptr_id,
            count,
        } => {
            skrp_vm::exec_binary_adjacent_avx2(mem, kind, ptr_id, count);
        }
        HighpStage::BinaryPacked { kind, dst, src } => {
            skrp_vm::exec_binary_packed_avx2(mem, regs.base_id, kind, dst, src);
        }
        HighpStage::BinaryImm {
            kind,
            value,
            dst,
            count,
        } => {
            skrp_vm::exec_binary_imm_avx2(mem, regs.base_id, kind, value, dst, count);
        }
        HighpStage::TernaryAdjacent {
            kind,
            ptr_id,
            count,
        } => {
            skrp_vm::exec_ternary_adjacent(mem, kind, ptr_id, count);
        }
        HighpStage::TernaryPacked { kind, dst, delta } => {
            skrp_vm::exec_ternary_packed_avx2(mem, regs.base_id, kind, dst, delta);
        }
        HighpStage::DotFloats { ptr_id, count } => {
            skrp_vm::dot_floats(mem, ptr_id, count);
        }
        HighpStage::MatrixMultiply {
            dst,
            left_cols,
            left_rows,
            right_cols,
            right_rows,
        } => {
            skrp_vm::matrix_multiply(
                mem,
                regs.base_id,
                dst,
                left_cols,
                left_rows,
                right_cols,
                right_rows,
            );
        }
        HighpStage::Refract4Floats { ptr_id } => {
            skrp_vm::refract_4_floats_avx2(mem, ptr_id);
        }
        HighpStage::TraceLine {
            mask_ptr_id,
            hook_id,
            line_number,
        } => {
            skrp_vm::trace_line(mem, mask_ptr_id, hook_id, line_number, regs);
        }
        HighpStage::TraceVar { trace_var_id } => {
            skrp_vm::trace_var(mem, trace_var_id, regs);
        }
        HighpStage::TraceEnter {
            mask_ptr_id,
            hook_id,
            func_idx,
        } => {
            skrp_vm::trace_enter(mem, mask_ptr_id, hook_id, func_idx, regs);
        }
        HighpStage::TraceExit {
            mask_ptr_id,
            hook_id,
            func_idx,
        } => {
            skrp_vm::trace_exit(mem, mask_ptr_id, hook_id, func_idx, regs);
        }
        HighpStage::TraceScope {
            mask_ptr_id,
            hook_id,
            delta,
        } => {
            skrp_vm::trace_scope(mem, mask_ptr_id, hook_id, delta);
        }
        other @ (HighpStage::MoveSrcDst
        | HighpStage::MoveDstSrc
        | HighpStage::Clamp01
        | HighpStage::ClampA01
        | HighpStage::Premul
        | HighpStage::Unpremul
        | HighpStage::ForceOpaque
        | HighpStage::SwapRb
        | HighpStage::UniformColor(_)
        | HighpStage::UniformColorDst(_)
        | HighpStage::SeedShader
        | HighpStage::Load8888 { .. }
        | HighpStage::Load8888Dst { .. }
        | HighpStage::Store8888 { .. }
        | HighpStage::LoadF32 { .. }
        | HighpStage::StoreF32 { .. }
        | HighpStage::Scale1Float(_)
        | HighpStage::ScaleU8 { .. }
        | HighpStage::Lerp1Float(_)
        | HighpStage::LerpU8 { .. }
        | HighpStage::SrcOver
        | HighpStage::SrcOverRgba8888 { .. }
        | HighpStage::MatrixTranslate(_)
        | HighpStage::MatrixScaleTranslate(_)
        | HighpStage::Matrix2x3 { .. }) => {
            exec_hot_raster_stage::<false, _>(other, dx, dy, count, mem, regs);
        }
        other => {
            let mut dmem = DynHighpMem(mem);
            if !exec_hot_raster_stage_scalar_dyn(other, dx, dy, count, &mut dmem, regs) {
                exec_cold_raster_stage_dyn(other, dx, dy, count, dmem.0, regs);
            }
        }
    }
    1
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn exec_hot_raster_stage_scalar_dyn(
    stage: HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut DynHighpMem<'_>,
    regs: &mut HighpRegs,
) -> bool {
    exec_hot_raster_stage::<true, _>(stage, dx, dy, count, mem, regs)
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn exec_vm_or_raster_scalar_dyn(
    stage: HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut DynHighpMem<'_>,
    regs: &mut HighpRegs,
) -> isize {
    exec_vm_or_raster_scalar(stage, dx, dy, count, mem, regs)
}

#[inline(always)]
fn exec_vm_or_raster_scalar<M: HighpMemory>(
    stage: HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut HighpRegs,
) -> isize {
    match stage {
        HighpStage::SetBasePointer { base_id } => {
            regs.base_id = base_id;
            mem.set_base_ptr(base_id);
        }
        HighpStage::StackCheckpoint | HighpStage::StackRewind => {}
        HighpStage::InitLaneMasks { tail_id } => skrp_vm::init_lane_masks(mem, tail_id, regs),
        HighpStage::StoreDeviceXy01 { ptr_id } => skrp_vm::store_device_xy01(mem, ptr_id, dx, dy),
        HighpStage::ExchangeSrc { ptr_id } => skrp_vm::exchange_src(mem, ptr_id, regs),
        HighpStage::LoadConditionMask { ptr_id } => skrp_vm::load_condition_mask(mem, ptr_id, regs),
        HighpStage::StoreConditionMask { ptr_id } => {
            skrp_vm::store_condition_mask(mem, ptr_id, regs);
        }
        HighpStage::MergeConditionMask { ptr_id } => {
            skrp_vm::merge_condition_mask(mem, ptr_id, regs);
        }
        HighpStage::MergeInvConditionMask { ptr_id } => {
            skrp_vm::merge_inv_condition_mask(mem, ptr_id, regs);
        }
        HighpStage::LoadLoopMask { ptr_id } => skrp_vm::load_loop_mask(mem, ptr_id, regs),
        HighpStage::StoreLoopMask { ptr_id } => skrp_vm::store_loop_mask(mem, ptr_id, regs),
        HighpStage::MaskOffLoopMask => skrp_vm::mask_off_loop_mask(regs),
        HighpStage::ReenableLoopMask { ptr_id } => skrp_vm::reenable_loop_mask(mem, ptr_id, regs),
        HighpStage::MergeLoopMask { ptr_id } => skrp_vm::merge_loop_mask(mem, ptr_id, regs),
        HighpStage::CaseOp {
            expected_value,
            offset,
        } => skrp_vm::case_op(mem, expected_value, offset, regs),
        HighpStage::ContinueOp { ptr_id } => skrp_vm::continue_op(mem, ptr_id, regs),
        HighpStage::LoadReturnMask { ptr_id } => skrp_vm::load_return_mask(mem, ptr_id, regs),
        HighpStage::StoreReturnMask { ptr_id } => skrp_vm::store_return_mask(mem, ptr_id, regs),
        HighpStage::MaskOffReturnMask => skrp_vm::mask_off_return_mask(regs),
        HighpStage::BranchIfAllLanesActive { offset, tail_id } => {
            return skrp_vm::branch_if_all_lanes_active(mem, offset, tail_id, regs);
        }
        HighpStage::BranchIfAnyLanesActive { offset } => {
            return skrp_vm::branch_if_any_lanes_active(offset, regs);
        }
        HighpStage::BranchIfNoLanesActive { offset } => {
            return skrp_vm::branch_if_no_lanes_active(offset, regs);
        }
        HighpStage::BranchIfNoActiveLanesEq {
            offset,
            value,
            ptr_id,
        } => {
            return skrp_vm::branch_if_no_active_lanes_eq(mem, offset, value, ptr_id, regs);
        }
        HighpStage::Jump { offset } => return offset as isize,
        HighpStage::CopyUniform {
            dst_ptr_id,
            src_ptr_id,
            count,
        } => skrp_vm::copy_uniform(mem, dst_ptr_id, src_ptr_id, count),
        HighpStage::SplatConstant { value, dst, count } => {
            skrp_vm::splat_constant(mem, regs.base_id, value, dst, count);
        }
        HighpStage::CopySlotsMasked { dst, src, count } => {
            skrp_vm::copy_slots_masked(mem, regs.base_id, dst, src, count, regs);
        }
        HighpStage::CopySlotsUnmasked { dst, src, count } => {
            skrp_vm::copy_slots_unmasked(mem, regs.base_id, dst, src, count);
        }
        HighpStage::CopyImmutablesUnmasked { dst, src, count } => {
            skrp_vm::copy_immutables_unmasked(mem, regs.base_id, dst, src, count);
        }
        HighpStage::SwizzleCopyMasked { swiz_id, count } => {
            skrp_vm::swizzle_copy_masked(mem, swiz_id, count, regs);
        }
        HighpStage::SwizzleSlots {
            dst,
            offsets,
            count,
        } => skrp_vm::swizzle_slots(mem, regs.base_id, dst, offsets, count),
        HighpStage::Shuffle { shuffle_id } => skrp_vm::shuffle(mem, shuffle_id),
        HighpStage::CopyFromIndirectUnmasked { indirect_id } => {
            skrp_vm::copy_from_indirect_unmasked(mem, indirect_id);
        }
        HighpStage::CopyFromIndirectUniformUnmasked { indirect_id } => {
            skrp_vm::copy_from_indirect_uniform_unmasked(mem, indirect_id);
        }
        HighpStage::CopyToIndirectMasked { indirect_id } => {
            skrp_vm::copy_to_indirect_masked(mem, indirect_id, regs);
        }
        HighpStage::SwizzleCopyToIndirectMasked { indirect_id } => {
            skrp_vm::swizzle_copy_to_indirect_masked(mem, indirect_id, regs);
        }
        HighpStage::UnarySlot {
            kind,
            ptr_id,
            count,
        } => skrp_vm::exec_unary_slot(mem, kind, ptr_id, count),
        HighpStage::InverseMat2 { ptr_id } => skrp_vm::inverse_mat2(mem, ptr_id),
        HighpStage::InverseMat3 { ptr_id } => skrp_vm::inverse_mat3(mem, ptr_id),
        HighpStage::InverseMat4 { ptr_id } => skrp_vm::inverse_mat4(mem, ptr_id),
        HighpStage::BinaryAdjacent {
            kind,
            ptr_id,
            count,
        } => skrp_vm::exec_binary_adjacent(mem, kind, ptr_id, count),
        HighpStage::BinaryPacked { kind, dst, src } => {
            skrp_vm::exec_binary_packed(mem, regs.base_id, kind, dst, src);
        }
        HighpStage::BinaryImm {
            kind,
            value,
            dst,
            count,
        } => skrp_vm::exec_binary_imm(mem, regs.base_id, kind, value, dst, count),
        HighpStage::TernaryAdjacent {
            kind,
            ptr_id,
            count,
        } => skrp_vm::exec_ternary_adjacent(mem, kind, ptr_id, count),
        HighpStage::TernaryPacked { kind, dst, delta } => {
            skrp_vm::exec_ternary_packed(mem, regs.base_id, kind, dst, delta);
        }
        HighpStage::DotFloats { ptr_id, count } => skrp_vm::dot_floats(mem, ptr_id, count),
        HighpStage::MatrixMultiply {
            dst,
            left_cols,
            left_rows,
            right_cols,
            right_rows,
        } => skrp_vm::matrix_multiply(
            mem,
            regs.base_id,
            dst,
            left_cols,
            left_rows,
            right_cols,
            right_rows,
        ),
        HighpStage::Refract4Floats { ptr_id } => skrp_vm::refract_4_floats(mem, ptr_id),
        HighpStage::TraceLine {
            mask_ptr_id,
            hook_id,
            line_number,
        } => skrp_vm::trace_line(mem, mask_ptr_id, hook_id, line_number, regs),
        HighpStage::TraceVar { trace_var_id } => skrp_vm::trace_var(mem, trace_var_id, regs),
        HighpStage::TraceEnter {
            mask_ptr_id,
            hook_id,
            func_idx,
        } => skrp_vm::trace_enter(mem, mask_ptr_id, hook_id, func_idx, regs),
        HighpStage::TraceExit {
            mask_ptr_id,
            hook_id,
            func_idx,
        } => skrp_vm::trace_exit(mem, mask_ptr_id, hook_id, func_idx, regs),
        HighpStage::TraceScope {
            mask_ptr_id,
            hook_id,
            delta,
        } => skrp_vm::trace_scope(mem, mask_ptr_id, hook_id, delta),
        _ => {
            #[cfg(target_arch = "x86_64")]
            {
                let mut dmem = DynHighpMem(mem);
                if !exec_hot_raster_stage_scalar_dyn(stage, dx, dy, count, &mut dmem, regs) {
                    exec_cold_raster_stage_dyn(stage, dx, dy, count, dmem.0, regs);
                }
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                if !exec_hot_raster_stage::<false, _>(stage, dx, dy, count, mem, regs) {
                    exec_cold_raster_stage_dyn(stage, dx, dy, count, mem, regs);
                }
            }
        }
    }
    1
}

// ============================================================================
// Shared raster stage helpers
// ============================================================================

#[inline(always)]
fn exclusive_repeat(v: f32, tp: TileParams) -> f32 {
    nmad(floor_f(v * tp.inv_scale), tp.scale, v)
}

#[inline(always)]
fn exclusive_mirror(v: f32, tp: TileParams) -> f32 {
    let limit = tp.scale;
    let inv_limit = tp.inv_scale;
    let u = nmad(floor_f(v * inv_limit * 0.5), 2.0 * limit, v);
    let s = floor_f(u * inv_limit);
    let m = nmad(2.0 * s, u - limit, u);
    let bias_in_ulps = trunc_u32(s);
    f32::from_bits(
        m.to_bits()
            .wrapping_add((tp.mirror_bias_dir as u32).wrapping_mul(bias_in_ulps)),
    )
}

#[inline(always)]
fn save_xy<M: HighpMemory>(mem: &mut M, sampler_id: usize, r: &[f32; HIGHP_N], g: &[f32; HIGHP_N]) {
    let mut fx = [0.0f32; HIGHP_N];
    let mut fy = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        fx[i] = fract_f(r[i] + 0.5);
        fy[i] = fract_f(g[i] + 0.5);
    }
    mem.sampler_store(sampler_id, SamplerField::X, *r);
    mem.sampler_store(sampler_id, SamplerField::Y, *g);
    mem.sampler_store(sampler_id, SamplerField::Fx, fx);
    mem.sampler_store(sampler_id, SamplerField::Fy, fy);
}

#[inline(always)]
fn bilinear_x<M: HighpMemory>(
    mem: &mut M,
    sampler_id: usize,
    scale_sign: i32,
    r: &mut [f32; HIGHP_N],
) {
    let x = mem.sampler_load(sampler_id, SamplerField::X);
    let fx = mem.sampler_load(sampler_id, SamplerField::Fx);
    let delta = (scale_sign as f32) * 0.5;
    let mut sx = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        r[i] = x[i] + delta;
        sx[i] = if scale_sign < 0 { 1.0 - fx[i] } else { fx[i] };
    }
    mem.sampler_store(sampler_id, SamplerField::ScaleX, sx);
}

#[inline(always)]
fn bilinear_y<M: HighpMemory>(
    mem: &mut M,
    sampler_id: usize,
    scale_sign: i32,
    g: &mut [f32; HIGHP_N],
) {
    let y = mem.sampler_load(sampler_id, SamplerField::Y);
    let fy = mem.sampler_load(sampler_id, SamplerField::Fy);
    let delta = (scale_sign as f32) * 0.5;
    let mut sy = [0.0f32; HIGHP_N];
    for i in 0..HIGHP_N {
        g[i] = y[i] + delta;
        sy[i] = if scale_sign < 0 { 1.0 - fy[i] } else { fy[i] };
    }
    mem.sampler_store(sampler_id, SamplerField::ScaleY, sy);
}

#[inline(always)]
fn bicubic_x<M: HighpMemory>(
    mem: &mut M,
    sampler_id: usize,
    k_scale: i32,
    w_field: SamplerField,
    r: &mut [f32; HIGHP_N],
) {
    let x = mem.sampler_load(sampler_id, SamplerField::X);
    let delta = (k_scale as f32) * 0.5;
    for i in 0..HIGHP_N {
        r[i] = x[i] + delta;
    }
    let sx = mem.sampler_load(sampler_id, w_field);
    mem.sampler_store(sampler_id, SamplerField::ScaleX, sx);
}

#[inline(always)]
fn bicubic_y<M: HighpMemory>(
    mem: &mut M,
    sampler_id: usize,
    k_scale: i32,
    w_field: SamplerField,
    g: &mut [f32; HIGHP_N],
) {
    let y = mem.sampler_load(sampler_id, SamplerField::Y);
    let delta = (k_scale as f32) * 0.5;
    for i in 0..HIGHP_N {
        g[i] = y[i] + delta;
    }
    let sy = mem.sampler_load(sampler_id, w_field);
    mem.sampler_store(sampler_id, SamplerField::ScaleY, sy);
}

#[inline(always)]
fn gradient_lookup<M: HighpMemory>(
    mem: &M,
    grad_id: usize,
    idx: &[u32; HIGHP_N],
    t: &[f32; HIGHP_N],
    regs: &mut HighpRegs,
) {
    for i in 0..HIGHP_N {
        let (f, b) = mem.gradient_factor_bias(grad_id, idx[i] as usize);
        let ti = t[i];
        regs.r[i] = mad(ti, f[0], b[0]);
        regs.g[i] = mad(ti, f[1], b[1]);
        regs.b[i] = mad(ti, f[2], b[2]);
        regs.a[i] = mad(ti, f[3], b[3]);
    }
}

#[cold]
#[inline(never)]
fn for_each_lane(n: usize, f: &mut dyn FnMut(usize)) {
    for i in 0..n {
        f(i);
    }
}

macro_rules! highp_lanes {
    ($cold:expr, |$i:ident| $body:block) => {
        if $cold {
            for_each_lane(HIGHP_N, &mut |$i| $body);
        } else {
            for $i in 0..HIGHP_N $body
        }
    };
}

#[cold]
#[inline(never)]
fn highp_fixed_point_dyn(
    mem: &mut dyn HighpMemory,
    mem_id: usize,
    dx: usize,
    dy: usize,
    count: usize,
    lane: &[f32; HIGHP_N],
) {
    let mut px = [0u32; HIGHP_N];
    for_each_lane(HIGHP_N, &mut |i| {
        let al = abs_f(lane[i]);
        let r2 = trunc_u32(al / 256.0) & 0xFF;
        let g2 = trunc_u32(al) & 0xFF;
        let b2 = trunc_u32(al * 256.0) & 0xFF;
        let a2 = to_unorm_simple(lane[i] * -256.0 * 256.0, 255);
        px[i] = r2 | (g2 << 8) | (b2 << 16) | (a2 << 24);
    });
    mem.store_u32(mem_id, dx, dy, count, &px);
}

// ============================================================================
// Hot raster stages (kept inline and L1i-resident)
// ============================================================================

#[inline(always)]
fn exec_hot_raster_stage<const COLD_SCALAR: bool, M: HighpMemory>(
    stage: HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut HighpRegs,
) -> bool {
    match stage {
        // ---- Register moves / clamps / premul / color setup ----
        HighpStage::MoveSrcDst => {
            regs.dr = regs.r;
            regs.dg = regs.g;
            regs.db = regs.b;
            regs.da = regs.a;
        }
        HighpStage::MoveDstSrc => {
            regs.r = regs.dr;
            regs.g = regs.dg;
            regs.b = regs.db;
            regs.a = regs.da;
        }
        HighpStage::SwapSrcDst => {
            core::mem::swap(&mut regs.r, &mut regs.dr);
            core::mem::swap(&mut regs.g, &mut regs.dg);
            core::mem::swap(&mut regs.b, &mut regs.db);
            core::mem::swap(&mut regs.a, &mut regs.da);
        }
        HighpStage::Clamp01 => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = clamp_01_f(regs.r[i]);
                regs.g[i] = clamp_01_f(regs.g[i]);
                regs.b[i] = clamp_01_f(regs.b[i]);
                regs.a[i] = clamp_01_f(regs.a[i]);
            });
        }
        HighpStage::ClampA01 => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.a[i] = clamp_01_f(regs.a[i]);
            });
        }
        HighpStage::ClampGamut => {
            highp_lanes!(COLD_SCALAR, |i| {
                let a = min_f(max_f(regs.a[i], 0.0), 1.0);
                regs.a[i] = a;
                regs.r[i] = min_f(max_f(regs.r[i], 0.0), a);
                regs.g[i] = min_f(max_f(regs.g[i], 0.0), a);
                regs.b[i] = min_f(max_f(regs.b[i], 0.0), a);
            });
        }
        HighpStage::Premul => {
            highp_lanes!(COLD_SCALAR, |i| {
                let a = regs.a[i];
                regs.r[i] *= a;
                regs.g[i] *= a;
                regs.b[i] *= a;
            });
        }
        HighpStage::PremulDst => {
            highp_lanes!(COLD_SCALAR, |i| {
                let da = regs.da[i];
                regs.dr[i] *= da;
                regs.dg[i] *= da;
                regs.db[i] *= da;
            });
        }
        HighpStage::Unpremul => {
            highp_lanes!(COLD_SCALAR, |i| {
                let inv_a = 1.0 / regs.a[i];
                let scale = if inv_a < f32::INFINITY { inv_a } else { 0.0 };
                regs.r[i] *= scale;
                regs.g[i] *= scale;
                regs.b[i] *= scale;
            });
        }
        HighpStage::UnpremulPolar => {
            highp_lanes!(COLD_SCALAR, |i| {
                let inv_a = 1.0 / regs.a[i];
                let scale = if inv_a < f32::INFINITY { inv_a } else { 0.0 };
                regs.g[i] *= scale;
                regs.b[i] *= scale;
            });
        }
        HighpStage::ForceOpaque => {
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::ForceOpaqueDst => {
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::SetRgb(rgb) => {
            regs.r = [rgb[0]; HIGHP_N];
            regs.g = [rgb[1]; HIGHP_N];
            regs.b = [rgb[2]; HIGHP_N];
        }
        HighpStage::SwapRb => {
            core::mem::swap(&mut regs.r, &mut regs.b);
        }
        HighpStage::SwapRbDst => {
            core::mem::swap(&mut regs.dr, &mut regs.db);
        }
        HighpStage::BlackColor => {
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::WhiteColor => {
            regs.r = [1.0; HIGHP_N];
            regs.g = [1.0; HIGHP_N];
            regs.b = [1.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::UniformColor(rgba) => {
            regs.r = [rgba[0]; HIGHP_N];
            regs.g = [rgba[1]; HIGHP_N];
            regs.b = [rgba[2]; HIGHP_N];
            regs.a = [rgba[3]; HIGHP_N];
        }
        HighpStage::UniformColorDst(rgba) => {
            regs.dr = [rgba[0]; HIGHP_N];
            regs.dg = [rgba[1]; HIGHP_N];
            regs.db = [rgba[2]; HIGHP_N];
            regs.da = [rgba[3]; HIGHP_N];
        }
        HighpStage::SeedShader => {
            let fdx = (dx as i32) as f32;
            let fdy = (dy as i32) as f32 + 0.5;
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = fdx + SEED_IOTA[i];
                regs.g[i] = fdy;
            });
            regs.b = [1.0; HIGHP_N];
            regs.a = [0.0; HIGHP_N];
        }
        HighpStage::Dither(rate) => {
            let y0 = dy as u32;
            highp_lanes!(COLD_SCALAR, |i| {
                let x = (dx as u32).wrapping_add(i as u32);
                let y = y0 ^ x;
                let m = ((y & 1) << 5)
                    | ((x & 1) << 4)
                    | ((y & 2) << 2)
                    | ((x & 2) << 1)
                    | ((y & 4) >> 1)
                    | ((x & 4) >> 2);
                let d = mad(m as f32, 2.0 / 128.0, -63.0 / 128.0);
                let a = regs.a[i];
                regs.r[i] = max_f(0.0, min_f(mad(d, rate, regs.r[i]), a));
                regs.g[i] = max_f(0.0, min_f(mad(d, rate, regs.g[i]), a));
                regs.b[i] = max_f(0.0, min_f(mad(d, rate, regs.b[i]), a));
            });
        }

        // ---- Common pixel format loads / stores / gathers ----
        HighpStage::LoadA8 { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut px);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                regs.a[i] = from_byte(px[i]);
            });
        }
        HighpStage::LoadA8Dst { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut px);
            regs.dr = [0.0; HIGHP_N];
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                regs.da[i] = from_byte(px[i]);
            });
        }
        HighpStage::GatherA8 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u8; HIGHP_N];
            mem.gather_u8(gather_id, &ix, count, &mut px);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                regs.a[i] = from_byte(px[i]);
            });
        }
        HighpStage::StoreA8 { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = to_unorm_simple(regs.a[i], 255) as u8;
            });
            mem.store_u8(mem_id, dx, dy, count, &px);
        }
        HighpStage::StoreR8 { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = to_unorm_simple(regs.r[i], 255) as u8;
            });
            mem.store_u8(mem_id, dx, dy, count, &px);
        }

        HighpStage::Load565 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b) = from_565(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
            });
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::Load565Dst { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b) = from_565(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
            });
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::Gather565 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b) = from_565(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
            });
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::Store565 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = ((to_unorm_simple(regs.r[i], 31) << 11)
                    | (to_unorm_simple(regs.g[i], 63) << 5)
                    | to_unorm_simple(regs.b[i], 31)) as u16;
            });
            mem.store_u16(mem_id, dx, dy, count, &px);
        }

        HighpStage::Load4444 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_4444(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load4444Dst { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_4444(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather4444 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_4444(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store4444 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = ((to_unorm_simple(regs.r[i], 15) << 12)
                    | (to_unorm_simple(regs.g[i], 15) << 8)
                    | (to_unorm_simple(regs.b[i], 15) << 4)
                    | to_unorm_simple(regs.a[i], 15)) as u16;
            });
            mem.store_u16(mem_id, dx, dy, count, &px);
        }

        HighpStage::Load8888 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_8888(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load8888Dst { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_8888(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather8888 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u32; HIGHP_N];
            mem.gather_u32(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_8888(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store8888 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = to_unorm_simple(regs.r[i], 255)
                    | (to_unorm_simple(regs.g[i], 255) << 8)
                    | (to_unorm_simple(regs.b[i], 255) << 16)
                    | (to_unorm_simple(regs.a[i], 255) << 24);
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }

        HighpStage::LoadRg88 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g) = from_88(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
            });
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::LoadRg88Dst { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g) = from_88(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
            });
            regs.db = [0.0; HIGHP_N];
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::GatherRg88 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g) = from_88(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
            });
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::StoreRg88 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = (to_unorm_simple(regs.r[i], 255) | (to_unorm_simple(regs.g[i], 255) << 8))
                    as u16;
            });
            mem.store_u16(mem_id, dx, dy, count, &px);
        }

        HighpStage::LoadF16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            mem.load_u16x4(mem_id, dx, dy, count, &mut rr, &mut gg, &mut bb, &mut aa);
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = from_half(rr[i]);
                regs.g[i] = from_half(gg[i]);
                regs.b[i] = from_half(bb[i]);
                regs.a[i] = from_half(aa[i]);
            });
        }
        HighpStage::LoadF16Dst { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            mem.load_u16x4(mem_id, dx, dy, count, &mut rr, &mut gg, &mut bb, &mut aa);
            highp_lanes!(COLD_SCALAR, |i| {
                regs.dr[i] = from_half(rr[i]);
                regs.dg[i] = from_half(gg[i]);
                regs.db[i] = from_half(bb[i]);
                regs.da[i] = from_half(aa[i]);
            });
        }
        HighpStage::GatherF16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u64; HIGHP_N];
            mem.gather_u64(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let v = px[i];
                regs.r[i] = from_half((v & 0xFFFF) as u16);
                regs.g[i] = from_half(((v >> 16) & 0xFFFF) as u16);
                regs.b[i] = from_half(((v >> 32) & 0xFFFF) as u16);
                regs.a[i] = from_half(((v >> 48) & 0xFFFF) as u16);
            });
        }
        HighpStage::StoreF16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                rr[i] = to_half(regs.r[i]);
                gg[i] = to_half(regs.g[i]);
                bb[i] = to_half(regs.b[i]);
                aa[i] = to_half(regs.a[i]);
            });
            mem.store_u16x4(mem_id, dx, dy, count, &rr, &gg, &bb, &aa);
        }

        HighpStage::LoadF32 { mem_id } => {
            mem.load_f32x4(
                mem_id,
                dx,
                dy,
                count,
                &mut regs.r,
                &mut regs.g,
                &mut regs.b,
                &mut regs.a,
            );
        }
        HighpStage::LoadF32Dst { mem_id } => {
            mem.load_f32x4(
                mem_id,
                dx,
                dy,
                count,
                &mut regs.dr,
                &mut regs.dg,
                &mut regs.db,
                &mut regs.da,
            );
        }
        HighpStage::GatherF32 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            mem.gather_f32x4(
                gather_id,
                &ix,
                count,
                &mut regs.r,
                &mut regs.g,
                &mut regs.b,
                &mut regs.a,
            );
        }
        HighpStage::StoreF32 { mem_id } => {
            mem.store_f32x4(mem_id, dx, dy, count, &regs.r, &regs.g, &regs.b, &regs.a);
        }

        HighpStage::Load16161616 { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_16161616(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load16161616Dst { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_16161616(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather16161616 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u64; HIGHP_N];
            mem.gather_u64(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_16161616(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store16161616 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                rr[i] = to_unorm_simple(regs.r[i], 65535) as u16;
                gg[i] = to_unorm_simple(regs.g[i], 65535) as u16;
                bb[i] = to_unorm_simple(regs.b[i], 65535) as u16;
                aa[i] = to_unorm_simple(regs.a[i], 65535) as u16;
            });
            mem.store_u16x4(mem_id, dx, dy, count, &rr, &gg, &bb, &aa);
        }

        HighpStage::Load1010102 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_1010102(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load1010102Dst { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_1010102(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather1010102 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u32; HIGHP_N];
            mem.gather_u32(gather_id, &ix, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = from_1010102(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store1010102 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                px[i] = to_unorm_simple(regs.r[i], 1023)
                    | (to_unorm_simple(regs.g[i], 1023) << 10)
                    | (to_unorm_simple(regs.b[i], 1023) << 20)
                    | (to_unorm_simple(regs.a[i], 3) << 30);
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }

        // ---- Fused & separable bilinear sampling ----
        HighpStage::BilerpClamp8888 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let cx = regs.r;
            let cy = regs.g;
            let mut fx = [0.0f32; HIGHP_N];
            let mut fy = [0.0f32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                fx[i] = fract_f(cx[i] + 0.5);
                fy[i] = fract_f(cy[i] + 0.5);
            });
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [0.0; HIGHP_N];

            for &py in &[-0.5f32, 0.5f32] {
                for &px in &[-0.5f32, 0.5f32] {
                    let mut x = [0.0f32; HIGHP_N];
                    let mut y = [0.0f32; HIGHP_N];
                    highp_lanes!(COLD_SCALAR, |i| {
                        x[i] = cx[i] + px;
                        y[i] = cy[i] + py;
                    });
                    let ix = compute_gather_indices(&desc, &x, &y, count);
                    let mut raw = [0u32; HIGHP_N];
                    mem.gather_u32(gather_id, &ix, count, &mut raw);
                    highp_lanes!(COLD_SCALAR, |i| {
                        let (sr, sg, sb, sa) = from_8888(raw[i]);
                        let sx = if px > 0.0 { fx[i] } else { 1.0 - fx[i] };
                        let sy = if py > 0.0 { fy[i] } else { 1.0 - fy[i] };
                        let area = sx * sy;
                        regs.r[i] = mad(sr, area, regs.r[i]);
                        regs.g[i] = mad(sg, area, regs.g[i]);
                        regs.b[i] = mad(sb, area, regs.b[i]);
                        regs.a[i] = mad(sa, area, regs.a[i]);
                    });
                }
            }
        }
        HighpStage::BilinearSetup { sampler_id } => {
            save_xy(mem, sampler_id, &regs.r, &regs.g);
            regs.dr = [0.0; HIGHP_N];
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            regs.da = [0.0; HIGHP_N];
        }
        HighpStage::BilinearNx { sampler_id } => bilinear_x(mem, sampler_id, -1, &mut regs.r),
        HighpStage::BilinearPx { sampler_id } => bilinear_x(mem, sampler_id, 1, &mut regs.r),
        HighpStage::BilinearNy { sampler_id } => bilinear_y(mem, sampler_id, -1, &mut regs.g),
        HighpStage::BilinearPy { sampler_id } => bilinear_y(mem, sampler_id, 1, &mut regs.g),
        HighpStage::Accumulate { sampler_id } => {
            let sx = mem.sampler_load(sampler_id, SamplerField::ScaleX);
            let sy = mem.sampler_load(sampler_id, SamplerField::ScaleY);
            highp_lanes!(COLD_SCALAR, |i| {
                let scale = sx[i] * sy[i];
                regs.dr[i] = mad(scale, regs.r[i], regs.dr[i]);
                regs.dg[i] = mad(scale, regs.g[i], regs.dg[i]);
                regs.db[i] = mad(scale, regs.b[i], regs.db[i]);
                regs.da[i] = mad(scale, regs.a[i], regs.da[i]);
            });
        }

        // ---- Register scratch load / store ----
        HighpStage::LoadSrc { ptr_id } => {
            regs.r = mem.load_slot_f32(ptr_id, 0);
            regs.g = mem.load_slot_f32(ptr_id, SLOT_BYTES);
            regs.b = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
            regs.a = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
        }
        HighpStage::StoreSrc { ptr_id } => {
            mem.store_slot_f32(ptr_id, 0, regs.r);
            mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.g);
            mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, regs.b);
            mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, regs.a);
        }
        HighpStage::StoreSrcRg { ptr_id } => {
            mem.store_slot_f32(ptr_id, 0, regs.r);
            mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.g);
        }
        HighpStage::LoadSrcRg { ptr_id } => {
            regs.r = mem.load_slot_f32(ptr_id, 0);
            regs.g = mem.load_slot_f32(ptr_id, SLOT_BYTES);
        }
        HighpStage::StoreSrcA { ptr_id } => {
            mem.store_slot_f32(ptr_id, 0, regs.a);
        }
        HighpStage::LoadDst { ptr_id } => {
            regs.dr = mem.load_slot_f32(ptr_id, 0);
            regs.dg = mem.load_slot_f32(ptr_id, SLOT_BYTES);
            regs.db = mem.load_slot_f32(ptr_id, 2 * SLOT_BYTES);
            regs.da = mem.load_slot_f32(ptr_id, 3 * SLOT_BYTES);
        }
        HighpStage::StoreDst { ptr_id } => {
            mem.store_slot_f32(ptr_id, 0, regs.dr);
            mem.store_slot_f32(ptr_id, SLOT_BYTES, regs.dg);
            mem.store_slot_f32(ptr_id, 2 * SLOT_BYTES, regs.db);
            mem.store_slot_f32(ptr_id, 3 * SLOT_BYTES, regs.da);
        }

        // ---- Coverage scale / lerp ----
        HighpStage::Scale1Float(c) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] *= c;
                regs.g[i] *= c;
                regs.b[i] *= c;
                regs.a[i] *= c;
            });
        }
        HighpStage::ScaleU8 { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let c = from_byte(px[i]);
                regs.r[i] *= c;
                regs.g[i] *= c;
                regs.b[i] *= c;
                regs.a[i] *= c;
            });
        }
        HighpStage::ScaleNative { ptr_id } => {
            let c = mem.load_slot_f32(ptr_id, 0);
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] *= c[i];
                regs.g[i] *= c[i];
                regs.b[i] *= c[i];
                regs.a[i] *= c[i];
            });
        }
        HighpStage::Lerp1Float(c) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = lerp_f(regs.dr[i], regs.r[i], c);
                regs.g[i] = lerp_f(regs.dg[i], regs.g[i], c);
                regs.b[i] = lerp_f(regs.db[i], regs.b[i], c);
                regs.a[i] = lerp_f(regs.da[i], regs.a[i], c);
            });
        }
        HighpStage::LerpNative { ptr_id } => {
            let c = mem.load_slot_f32(ptr_id, 0);
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = lerp_f(regs.dr[i], regs.r[i], c[i]);
                regs.g[i] = lerp_f(regs.dg[i], regs.g[i], c[i]);
                regs.b[i] = lerp_f(regs.db[i], regs.b[i], c[i]);
                regs.a[i] = lerp_f(regs.da[i], regs.a[i], c[i]);
            });
        }
        HighpStage::LerpU8 { mem_id } => {
            let mut px = [0u8; HIGHP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut px);
            highp_lanes!(COLD_SCALAR, |i| {
                let c = from_byte(px[i]);
                regs.r[i] = lerp_f(regs.dr[i], regs.r[i], c);
                regs.g[i] = lerp_f(regs.dg[i], regs.g[i], c);
                regs.b[i] = lerp_f(regs.db[i], regs.b[i], c);
                regs.a[i] = lerp_f(regs.da[i], regs.a[i], c);
            });
        }

        // ---- Common Porter-Duff & separable blend modes + fused srcover_rgba_8888 ----
        HighpStage::Clear => blend::clear(&mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a),
        HighpStage::SrcATop => blend::srcatop(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::DstATop => blend::dstatop(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::SrcIn => blend::srcin(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::DstIn => blend::dstin(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::SrcOut => blend::srcout(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::DstOut => blend::dstout(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::SrcOver => blend::srcover(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::DstOver => blend::dstover(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Modulate => blend::modulate(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Multiply => blend::multiply(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Plus => blend::plus(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Screen => blend::screen(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Xor => blend::xor(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::SrcOverRgba8888 { mem_id } => {
            let mut dst = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut dst);
            highp_lanes!(COLD_SCALAR, |i| {
                let d = dst[i];
                let dr = (d & 0xFF) as f32;
                let dg = ((d >> 8) & 0xFF) as f32;
                let db = ((d >> 16) & 0xFF) as f32;
                let da = (d >> 24) as f32;
                regs.dr[i] = dr;
                regs.dg[i] = dg;
                regs.db[i] = db;
                regs.da[i] = da;

                let ia = inv_f(regs.a[i]);
                let nr = mad(dr, ia, regs.r[i] * 255.0);
                let ng = mad(dg, ia, regs.g[i] * 255.0);
                let nb = mad(db, ia, regs.b[i] * 255.0);
                let na = mad(da, ia, regs.a[i] * 255.0);
                regs.r[i] = nr;
                regs.g[i] = ng;
                regs.b[i] = nb;
                regs.a[i] = na;

                dst[i] = to_unorm(nr, 1.0, 0.0, 255)
                    | (to_unorm(ng, 1.0, 0.0, 255) << 8)
                    | (to_unorm(nb, 1.0, 0.0, 255) << 16)
                    | (to_unorm(na, 1.0, 0.0, 255) << 24);
            });
            mem.store_u32(mem_id, dx, dy, count, &dst);
        }

        // ---- Matrices ----
        HighpStage::MatrixTranslate(m) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] += m[0];
                regs.g[i] += m[1];
            });
        }
        HighpStage::MatrixScaleTranslate(m) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = mad(regs.r[i], m[0], m[2]);
                regs.g[i] = mad(regs.g[i], m[1], m[3]);
            });
        }
        HighpStage::Matrix2x3 { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = mad(x, m[0], mad(y, m[1], m[2]));
                regs.g[i] = mad(x, m[3], mad(y, m[4], m[5]));
            });
        }
        HighpStage::Matrix3x3 { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b) = (regs.r[i], regs.g[i], regs.b[i]);
                regs.r[i] = mad(r, m[0], mad(g, m[3], b * m[6]));
                regs.g[i] = mad(r, m[1], mad(g, m[4], b * m[7]));
                regs.b[i] = mad(r, m[2], mad(g, m[5], b * m[8]));
            });
        }
        HighpStage::Matrix3x4 { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b) = (regs.r[i], regs.g[i], regs.b[i]);
                regs.r[i] = mad(r, m[0], mad(g, m[3], mad(b, m[6], m[9])));
                regs.g[i] = mad(r, m[1], mad(g, m[4], mad(b, m[7], m[10])));
                regs.b[i] = mad(r, m[2], mad(g, m[5], mad(b, m[8], m[11])));
            });
        }
        HighpStage::Matrix4x5 { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let (r, g, b, a) = (regs.r[i], regs.g[i], regs.b[i], regs.a[i]);
                regs.r[i] = mad(r, m[0], mad(g, m[1], mad(b, m[2], mad(a, m[3], m[4]))));
                regs.g[i] = mad(r, m[5], mad(g, m[6], mad(b, m[7], mad(a, m[8], m[9]))));
                regs.b[i] = mad(r, m[10], mad(g, m[11], mad(b, m[12], mad(a, m[13], m[14]))));
                regs.a[i] = mad(r, m[15], mad(g, m[16], mad(b, m[17], mad(a, m[18], m[19]))));
            });
        }
        HighpStage::Matrix4x3 { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = mad(x, m[0], mad(y, m[4], m[8]));
                regs.g[i] = mad(x, m[1], mad(y, m[5], m[9]));
                regs.b[i] = mad(x, m[2], mad(y, m[6], m[10]));
                regs.a[i] = mad(x, m[3], mad(y, m[7], m[11]));
            });
        }
        HighpStage::MatrixPerspective { mat_id } => {
            let m = mem.matrix_f32(mat_id);
            let mut nr = [0.0f32; HIGHP_N];
            let mut ng = [0.0f32; HIGHP_N];
            let mut nz = [0.0f32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                nr[i] = mad(x, m[0], mad(y, m[1], m[2]));
                ng[i] = mad(x, m[3], mad(y, m[4], m[5]));
                nz[i] = mad(x, m[6], mad(y, m[7], m[8]));
            });
            let iz = mem.rcp_precise_8(nz);
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = nr[i] * iz[i];
                regs.g[i] = ng[i] * iz[i];
            });
        }

        // ---- Tiling, decal & coordinate clamps ----
        HighpStage::RepeatX(tp) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = exclusive_repeat(regs.r[i], tp);
            });
        }
        HighpStage::RepeatY(tp) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.g[i] = exclusive_repeat(regs.g[i], tp);
            });
        }
        HighpStage::MirrorX(tp) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = exclusive_mirror(regs.r[i], tp);
            });
        }
        HighpStage::MirrorY(tp) => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.g[i] = exclusive_mirror(regs.g[i], tp);
            });
        }
        HighpStage::ClampX1 => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = clamp_01_f(regs.r[i]);
            });
        }
        HighpStage::RepeatX1 => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = clamp_01_f(regs.r[i] - floor_f(regs.r[i]));
            });
        }
        HighpStage::MirrorX1 => {
            highp_lanes!(COLD_SCALAR, |i| {
                let r = regs.r[i];
                regs.r[i] = clamp_01_f(abs_f((r - 1.0) - two_f(floor_f((r - 1.0) * 0.5)) - 1.0));
            });
        }
        HighpStage::ClampXAndY {
            min_x,
            min_y,
            max_x,
            max_y,
        } => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = min_f(max_x, max_f(min_x, regs.r[i]));
                regs.g[i] = min_f(max_y, max_f(min_y, regs.g[i]));
            });
        }
        HighpStage::DecalX {
            mask_ptr_id,
            limit_x,
            inclusive_edge_x,
        } => {
            let mut mask = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                let r = regs.r[i];
                let ok = (0.0 < r && r < limit_x) || r == inclusive_edge_x;
                mask[i] = cond_mask(ok) as u32;
            });
            mem.store_slot(mask_ptr_id, 0, mask);
        }
        HighpStage::DecalY {
            mask_ptr_id,
            limit_y,
            inclusive_edge_y,
        } => {
            let mut mask = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                let g = regs.g[i];
                let ok = (0.0 < g && g < limit_y) || g == inclusive_edge_y;
                mask[i] = cond_mask(ok) as u32;
            });
            mem.store_slot(mask_ptr_id, 0, mask);
        }
        HighpStage::DecalXAndY {
            mask_ptr_id,
            decal_id,
        } => {
            let (w, h, ex, ey) = mem.decal_xy_params(decal_id);
            let mut mask = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                let r = regs.r[i];
                let g = regs.g[i];
                let ok_x = (0.0 < r && r < w) || r == ex;
                let ok_y = (0.0 < g && g < h) || g == ey;
                mask[i] = cond_mask(ok_x && ok_y) as u32;
            });
            mem.store_slot(mask_ptr_id, 0, mask);
        }
        HighpStage::CheckDecalMask { mask_ptr_id }
        | HighpStage::ApplyVectorMask { mask_ptr_id } => {
            let mask = mem.load_slot(mask_ptr_id, 0);
            highp_lanes!(COLD_SCALAR, |i| {
                let m = mask[i];
                regs.r[i] = f32::from_bits(regs.r[i].to_bits() & m);
                regs.g[i] = f32::from_bits(regs.g[i].to_bits() & m);
                regs.b[i] = f32::from_bits(regs.b[i].to_bits() & m);
                regs.a[i] = f32::from_bits(regs.a[i].to_bits() & m);
            });
        }

        // ---- Gradients ----
        HighpStage::EvenlySpacedGradient { grad_id } => {
            let t = regs.r;
            let stop_count = mem.gradient_stop_count(grad_id);
            let scale = stop_count.saturating_sub(1) as f32;
            let mut idx = [0u32; HIGHP_N];
            highp_lanes!(COLD_SCALAR, |i| {
                idx[i] = trunc_u32(t[i] * scale);
            });
            gradient_lookup(mem, grad_id, &idx, &t, regs);
        }
        HighpStage::Gradient { grad_id } => {
            let t = regs.r;
            let stop_count = mem.gradient_stop_count(grad_id);
            let mut idx = [0u32; HIGHP_N];
            for stop in 1..stop_count {
                let thresh = mem.gradient_t(grad_id, stop);
                highp_lanes!(COLD_SCALAR, |i| {
                    if t[i] >= thresh {
                        idx[i] += 1;
                    }
                });
            }
            gradient_lookup(mem, grad_id, &idx, &t, regs);
        }
        HighpStage::EvenlySpaced2StopGradient { grad2_id } => {
            let (f, b) = mem.gradient_2stop(grad2_id);
            highp_lanes!(COLD_SCALAR, |i| {
                let t = regs.r[i];
                regs.r[i] = mad(t, f[0], b[0]);
                regs.g[i] = mad(t, f[1], b[1]);
                regs.b[i] = mad(t, f[2], b[2]);
                regs.a[i] = mad(t, f[3], b[3]);
            });
        }
        HighpStage::XyToRadius => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = sqrt_f(mad(regs.r[i], regs.r[i], regs.g[i] * regs.g[i]));
            });
        }
        HighpStage::NegateX => {
            highp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = -regs.r[i];
            });
        }

        HighpStage::StackCheckpoint | HighpStage::StackRewind => {}
        HighpStage::SetBasePointer { base_id } => {
            regs.base_id = base_id;
            mem.set_base_ptr(base_id);
        }

        _ => return false,
    }
    true
}

// ============================================================================
// Cold / rare raster stages (single shared `#[cold] #[inline(never)]` dyn kernel)
// ============================================================================

#[cold]
#[inline(never)]
fn from_half_8(src: &[u16; HIGHP_N], dst: &mut [f32; HIGHP_N]) {
    let s = core::hint::black_box(&src[..]);
    let d = core::hint::black_box(&mut dst[..]);
    for (o, &v) in d.iter_mut().zip(s.iter()) {
        *o = from_half(v);
    }
}

#[cold]
#[inline(never)]
fn to_half_8(src: &[f32; HIGHP_N], dst: &mut [u16; HIGHP_N]) {
    let s = core::hint::black_box(&src[..]);
    let d = core::hint::black_box(&mut dst[..]);
    for (o, &v) in d.iter_mut().zip(s.iter()) {
        *o = to_half(v);
    }
}

#[cold]
#[inline(never)]
fn eval_tf_channel(
    tf: &TransferFn,
    ch: &mut [f32; HIGHP_N],
    f: fn(&TransferFn, f32) -> f32,
) {
    let s = core::hint::black_box(&mut ch[..]);
    for v in s.iter_mut() {
        *v = f(tf, *v);
    }
}

#[cold]
#[inline(never)]
fn exec_cold_raster_stage_dyn(
    stage: HighpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut dyn HighpMemory,
    regs: &mut HighpRegs,
) {
    let mut dmem = DynHighpMem(mem);
    let mem = &mut dmem;
    match stage {
        // ---- Rare pixel formats ----
        HighpStage::LoadA16 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                regs.a[i] = from_short(px[i]);
            });
        }
        HighpStage::LoadA16Dst { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            regs.dr = [0.0; HIGHP_N];
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                regs.da[i] = from_short(px[i]);
            });
        }
        HighpStage::GatherA16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut px);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                regs.a[i] = from_short(px[i]);
            });
        }
        HighpStage::StoreA16 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = to_unorm_simple(regs.a[i], 65535) as u16;
            });
            mem.store_u16(mem_id, dx, dy, count, &px);
        }

        HighpStage::LoadR16 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = from_short(px[i]);
            });
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::LoadR16Dst { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                regs.dr[i] = from_short(px[i]);
            });
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::GatherR16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = from_short(px[i]);
            });
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::StoreR16 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = to_unorm_simple(regs.r[i], 65535) as u16;
            });
            mem.store_u16(mem_id, dx, dy, count, &px);
        }

        HighpStage::LoadRg1616 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g) = from_1616(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
            });
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::LoadRg1616Dst { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g) = from_1616(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
            });
            regs.db = [0.0; HIGHP_N];
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::GatherRg1616 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u32; HIGHP_N];
            mem.gather_u32(gather_id, &ix, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g) = from_1616(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
            });
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::StoreRg1616 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = to_unorm_simple(regs.r[i], 65535)
                    | (to_unorm_simple(regs.g[i], 65535) << 16);
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }

        HighpStage::Load10x6 { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10x6(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load10x6Dst { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10x6(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather10x6 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u64; HIGHP_N];
            mem.gather_u64(gather_id, &ix, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10x6(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store10x6 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                rr[i] = (to_unorm_simple(regs.r[i], 1023) as u16) << 6;
                gg[i] = (to_unorm_simple(regs.g[i], 1023) as u16) << 6;
                bb[i] = (to_unorm_simple(regs.b[i], 1023) as u16) << 6;
                aa[i] = (to_unorm_simple(regs.a[i], 1023) as u16) << 6;
            });
            mem.store_u16x4(mem_id, dx, dy, count, &rr, &gg, &bb, &aa);
        }

        HighpStage::Load1010102Xr { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_1010102_xr(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load1010102XrDst { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_1010102_xr(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather1010102Xr { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u32; HIGHP_N];
            mem.gather_u32(gather_id, &ix, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_1010102_xr(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store1010102Xr { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = to_unorm(regs.r[i], 510.0, 384.0, 1023)
                    | (to_unorm(regs.g[i], 510.0, 384.0, 1023) << 10)
                    | (to_unorm(regs.b[i], 510.0, 384.0, 1023) << 20)
                    | (to_unorm_simple(regs.a[i], 3) << 30);
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }

        HighpStage::Load10101010Xr { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10101010_xr(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Load10101010XrDst { mem_id } => {
            let mut px = [0u64; HIGHP_N];
            mem.load_u64(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10101010_xr(px[i]);
                regs.dr[i] = r;
                regs.dg[i] = g;
                regs.db[i] = b;
                regs.da[i] = a;
            });
        }
        HighpStage::Gather10101010Xr { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u64; HIGHP_N];
            mem.gather_u64(gather_id, &ix, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b, a) = from_10101010_xr(px[i]);
                regs.r[i] = r;
                regs.g[i] = g;
                regs.b[i] = b;
                regs.a[i] = a;
            });
        }
        HighpStage::Store10101010Xr { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            let mut bb = [0u16; HIGHP_N];
            let mut aa = [0u16; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                rr[i] = (to_unorm(regs.r[i], 510.0, 384.0, 1023) as u16) << 6;
                gg[i] = (to_unorm(regs.g[i], 510.0, 384.0, 1023) as u16) << 6;
                bb[i] = (to_unorm(regs.b[i], 510.0, 384.0, 1023) as u16) << 6;
                aa[i] = (to_unorm(regs.a[i], 510.0, 384.0, 1023) as u16) << 6;
            });
            mem.store_u16x4(mem_id, dx, dy, count, &rr, &gg, &bb, &aa);
        }

        HighpStage::LoadAf16 { mem_id } => {
            let mut aa = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut aa);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            from_half_8(&aa, &mut regs.a);
        }
        HighpStage::LoadAf16Dst { mem_id } => {
            let mut aa = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut aa);
            regs.dr = [0.0; HIGHP_N];
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            from_half_8(&aa, &mut regs.da);
        }
        HighpStage::GatherAf16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut aa = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut aa);
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            from_half_8(&aa, &mut regs.a);
        }
        HighpStage::StoreAf16 { mem_id } => {
            let mut aa = [0u16; HIGHP_N];
            to_half_8(&regs.a, &mut aa);
            mem.store_u16(mem_id, dx, dy, count, &aa);
        }

        HighpStage::LoadRf16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut rr);
            from_half_8(&rr, &mut regs.r);
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::LoadRf16Dst { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut rr);
            from_half_8(&rr, &mut regs.dr);
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::GatherRf16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut rr = [0u16; HIGHP_N];
            mem.gather_u16(gather_id, &ix, count, &mut rr);
            from_half_8(&rr, &mut regs.r);
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::StoreRf16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            to_half_8(&regs.r, &mut rr);
            mem.store_u16(mem_id, dx, dy, count, &rr);
        }

        HighpStage::LoadRgf16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            mem.load_u16x2(mem_id, dx, dy, count, &mut rr, &mut gg);
            from_half_8(&rr, &mut regs.r);
            from_half_8(&gg, &mut regs.g);
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::LoadRgf16Dst { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            mem.load_u16x2(mem_id, dx, dy, count, &mut rr, &mut gg);
            from_half_8(&rr, &mut regs.dr);
            from_half_8(&gg, &mut regs.dg);
            regs.db = [0.0; HIGHP_N];
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::GatherRgf16 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &regs.r, &regs.g, count);
            let mut px = [0u32; HIGHP_N];
            mem.gather_u32(gather_id, &ix, count, &mut px);
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                rr[i] = (px[i] & 0xFFFF) as u16;
                gg[i] = (px[i] >> 16) as u16;
            });
            from_half_8(&rr, &mut regs.r);
            from_half_8(&gg, &mut regs.g);
            regs.b = [0.0; HIGHP_N];
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::StoreRgf16 { mem_id } => {
            let mut rr = [0u16; HIGHP_N];
            let mut gg = [0u16; HIGHP_N];
            to_half_8(&regs.r, &mut rr);
            to_half_8(&regs.g, &mut gg);
            mem.store_u16x2(mem_id, dx, dy, count, &rr, &gg);
        }

        // ---- Channel swizzles, luminance, 565 coverage, emboss, tables ----
        HighpStage::AlphaToGray => {
            regs.r = regs.a;
            regs.g = regs.a;
            regs.b = regs.a;
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::AlphaToGrayDst => {
            regs.dr = regs.da;
            regs.dg = regs.da;
            regs.db = regs.da;
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::AlphaToRed => {
            regs.r = regs.a;
            regs.a = [1.0; HIGHP_N];
        }
        HighpStage::AlphaToRedDst => {
            regs.dr = regs.da;
            regs.da = [1.0; HIGHP_N];
        }
        HighpStage::Bt709LuminanceOrLumaToAlpha => {
            for_each_lane(HIGHP_N, &mut |i| {
                regs.a[i] = mad(regs.b[i], 0.0722, mad(regs.g[i], 0.7152, regs.r[i] * 0.2126));
            });
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
        }
        HighpStage::Bt709LuminanceOrLumaToRgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let l = mad(regs.b[i], 0.0722, mad(regs.g[i], 0.7152, regs.r[i] * 0.2126));
                regs.r[i] = l;
                regs.g[i] = l;
                regs.b[i] = l;
            });
        }
        HighpStage::GaussAToRgba => {
            const C4: f32 = -2.26661229133605957031_f32;
            const C3: f32 = 2.89795351028442382812_f32;
            const C2: f32 = 0.21345567703247070312_f32;
            const C1: f32 = 0.15489584207534790039_f32;
            const C0: f32 = 0.00030726194381713867_f32;
            for_each_lane(HIGHP_N, &mut |i| {
                let a = regs.a[i];
                let v = mad(a, mad(a, mad(a, mad(a, C4, C3), C2), C1), C0);
                regs.r[i] = v;
                regs.g[i] = v;
                regs.b[i] = v;
                regs.a[i] = v;
            });
        }
        HighpStage::Swizzle(swiz) => {
            let ir = regs.r;
            let ig = regs.g;
            let ib = regs.b;
            let ia = regs.a;
            let mut out = [ir, ig, ib, ia];
            for ch in 0..4 {
                match swiz[ch] {
                    b'r' => out[ch] = ir,
                    b'g' => out[ch] = ig,
                    b'b' => out[ch] = ib,
                    b'a' => out[ch] = ia,
                    b'0' => out[ch] = [0.0; HIGHP_N],
                    b'1' => out[ch] = [1.0; HIGHP_N],
                    _ => {}
                }
            }
            regs.r = out[0];
            regs.g = out[1];
            regs.b = out[2];
            regs.a = out[3];
        }
        HighpStage::Scale565 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (cr, cg, cb) = from_565(px[i]);
                let ca = alpha_coverage_from_rgb_coverage(regs.a[i], regs.da[i], cr, cg, cb);
                regs.r[i] *= cr;
                regs.g[i] *= cg;
                regs.b[i] *= cb;
                regs.a[i] *= ca;
            });
        }
        HighpStage::Lerp565 { mem_id } => {
            let mut px = [0u16; HIGHP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut px);
            for_each_lane(HIGHP_N, &mut |i| {
                let (cr, cg, cb) = from_565(px[i]);
                let ca = alpha_coverage_from_rgb_coverage(regs.a[i], regs.da[i], cr, cg, cb);
                regs.r[i] = lerp_f(regs.dr[i], regs.r[i], cr);
                regs.g[i] = lerp_f(regs.dg[i], regs.g[i], cg);
                regs.b[i] = lerp_f(regs.db[i], regs.b[i], cb);
                regs.a[i] = lerp_f(regs.da[i], regs.a[i], ca);
            });
        }
        HighpStage::Emboss {
            mul_mem_id,
            add_mem_id,
        } => {
            let mut m = [0u8; HIGHP_N];
            let mut a = [0u8; HIGHP_N];
            mem.load_u8(mul_mem_id, dx, dy, count, &mut m);
            mem.load_u8(add_mem_id, dx, dy, count, &mut a);
            for_each_lane(HIGHP_N, &mut |i| {
                let mul = from_byte(m[i]);
                let add = from_byte(a[i]);
                regs.r[i] = mad(regs.r[i], mul, add);
                regs.g[i] = mad(regs.g[i], mul, add);
                regs.b[i] = mad(regs.b[i], mul, add);
            });
        }
        HighpStage::ByteTables { table_id } => {
            for_each_lane(HIGHP_N, &mut |i| {
                let ir = to_unorm_simple(regs.r[i], 255);
                let ig = to_unorm_simple(regs.g[i], 255);
                let ib = to_unorm_simple(regs.b[i], 255);
                let ia = to_unorm_simple(regs.a[i], 255);
                regs.r[i] = from_byte(mem.table_lookup(table_id, 0, ir));
                regs.g[i] = from_byte(mem.table_lookup(table_id, 1, ig));
                regs.b[i] = from_byte(mem.table_lookup(table_id, 2, ib));
                regs.a[i] = from_byte(mem.table_lookup(table_id, 3, ia));
            });
        }

        // ---- Complex / non-separable blend modes ----
        HighpStage::Darken => blend::darken(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Lighten => blend::lighten(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Difference => blend::difference(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Exclusion => blend::exclusion(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::ColorBurn => blend::colorburn(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::ColorDodge => blend::colordodge(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::HardLight => blend::hardlight(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Overlay => blend::overlay(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::SoftLight => blend::softlight(
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Hue => blend::hue(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Saturation => blend::saturation(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Color => blend::color(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),
        HighpStage::Luminosity => blend::luminosity(
            mem,
            &mut regs.r,
            &mut regs.g,
            &mut regs.b,
            &mut regs.a,
            &regs.dr,
            &regs.dg,
            &regs.db,
            &regs.da,
        ),

        // ---- Bicubic sampling & mipmaps ----
        HighpStage::BicubicClamp8888 { gather_id } => {
            let desc = mem.gather_desc(gather_id);
            let cx = regs.r;
            let cy = regs.g;
            let w = desc.weights;
            let mut scalex = [[0.0f32; HIGHP_N]; 4];
            let mut scaley = [[0.0f32; HIGHP_N]; 4];
            for_each_lane(HIGHP_N, &mut |i| {
                let fx = fract_f(cx[i] + 0.5);
                let fy = fract_f(cy[i] + 0.5);
                scalex[0][i] = bicubic_wts(fx, w[0], w[4], w[8], w[12]);
                scalex[1][i] = bicubic_wts(fx, w[1], w[5], w[9], w[13]);
                scalex[2][i] = bicubic_wts(fx, w[2], w[6], w[10], w[14]);
                scalex[3][i] = bicubic_wts(fx, w[3], w[7], w[11], w[15]);
                scaley[0][i] = bicubic_wts(fy, w[0], w[4], w[8], w[12]);
                scaley[1][i] = bicubic_wts(fy, w[1], w[5], w[9], w[13]);
                scaley[2][i] = bicubic_wts(fy, w[2], w[6], w[10], w[14]);
                scaley[3][i] = bicubic_wts(fy, w[3], w[7], w[11], w[15]);
            });
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [0.0; HIGHP_N];

            let mut sample_y = [0.0f32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                sample_y[i] = cy[i] - 1.5;
            });
            for yy in 0..4 {
                let mut sample_x = [0.0f32; HIGHP_N];
                for_each_lane(HIGHP_N, &mut |i| {
                    sample_x[i] = cx[i] - 1.5;
                });
                for xx in 0..4 {
                    let ix = compute_gather_indices(&desc, &sample_x, &sample_y, count);
                    let mut raw = [0u32; HIGHP_N];
                    mem.gather_u32(gather_id, &ix, count, &mut raw);
                    for_each_lane(HIGHP_N, &mut |i| {
                        let scale = scalex[xx][i] * scaley[yy][i];
                        let (sr, sg, sb, sa) = from_8888(raw[i]);
                        regs.r[i] = mad(scale, sr, regs.r[i]);
                        regs.g[i] = mad(scale, sg, regs.g[i]);
                        regs.b[i] = mad(scale, sb, regs.b[i]);
                        regs.a[i] = mad(scale, sa, regs.a[i]);
                        sample_x[i] += 1.0;
                    });
                }
                for_each_lane(HIGHP_N, &mut |i| {
                    sample_y[i] += 1.0;
                });
            }
        }
        HighpStage::BicubicSetup { sampler_id } => {
            save_xy(mem, sampler_id, &regs.r, &regs.g);
            let w = mem.sampler_weights(sampler_id);
            let fx = mem.sampler_load(sampler_id, SamplerField::Fx);
            let fy = mem.sampler_load(sampler_id, SamplerField::Fy);
            let mut wx = [[0.0f32; HIGHP_N]; 4];
            let mut wy = [[0.0f32; HIGHP_N]; 4];
            for_each_lane(HIGHP_N, &mut |i| {
                wx[0][i] = bicubic_wts(fx[i], w[0], w[4], w[8], w[12]);
                wx[1][i] = bicubic_wts(fx[i], w[1], w[5], w[9], w[13]);
                wx[2][i] = bicubic_wts(fx[i], w[2], w[6], w[10], w[14]);
                wx[3][i] = bicubic_wts(fx[i], w[3], w[7], w[11], w[15]);
                wy[0][i] = bicubic_wts(fy[i], w[0], w[4], w[8], w[12]);
                wy[1][i] = bicubic_wts(fy[i], w[1], w[5], w[9], w[13]);
                wy[2][i] = bicubic_wts(fy[i], w[2], w[6], w[10], w[14]);
                wy[3][i] = bicubic_wts(fy[i], w[3], w[7], w[11], w[15]);
            });
            mem.sampler_store(sampler_id, SamplerField::Wx0, wx[0]);
            mem.sampler_store(sampler_id, SamplerField::Wx1, wx[1]);
            mem.sampler_store(sampler_id, SamplerField::Wx2, wx[2]);
            mem.sampler_store(sampler_id, SamplerField::Wx3, wx[3]);
            mem.sampler_store(sampler_id, SamplerField::Wy0, wy[0]);
            mem.sampler_store(sampler_id, SamplerField::Wy1, wy[1]);
            mem.sampler_store(sampler_id, SamplerField::Wy2, wy[2]);
            mem.sampler_store(sampler_id, SamplerField::Wy3, wy[3]);
            regs.dr = [0.0; HIGHP_N];
            regs.dg = [0.0; HIGHP_N];
            regs.db = [0.0; HIGHP_N];
            regs.da = [0.0; HIGHP_N];
        }
        HighpStage::BicubicN3x { sampler_id } => {
            bicubic_x(mem, sampler_id, -3, SamplerField::Wx0, &mut regs.r);
        }
        HighpStage::BicubicN1x { sampler_id } => {
            bicubic_x(mem, sampler_id, -1, SamplerField::Wx1, &mut regs.r);
        }
        HighpStage::BicubicP1x { sampler_id } => {
            bicubic_x(mem, sampler_id, 1, SamplerField::Wx2, &mut regs.r);
        }
        HighpStage::BicubicP3x { sampler_id } => {
            bicubic_x(mem, sampler_id, 3, SamplerField::Wx3, &mut regs.r);
        }
        HighpStage::BicubicN3y { sampler_id } => {
            bicubic_y(mem, sampler_id, -3, SamplerField::Wy0, &mut regs.g);
        }
        HighpStage::BicubicN1y { sampler_id } => {
            bicubic_y(mem, sampler_id, -1, SamplerField::Wy1, &mut regs.g);
        }
        HighpStage::BicubicP1y { sampler_id } => {
            bicubic_y(mem, sampler_id, 1, SamplerField::Wy2, &mut regs.g);
        }
        HighpStage::BicubicP3y { sampler_id } => {
            bicubic_y(mem, sampler_id, 3, SamplerField::Wy3, &mut regs.g);
        }
        HighpStage::MipmapLinearInit { mipmap_id } => {
            mem.mipmap_store(mipmap_id, MipmapField::X, regs.r);
            mem.mipmap_store(mipmap_id, MipmapField::Y, regs.g);
        }
        HighpStage::MipmapLinearUpdate { mipmap_id } => {
            mem.mipmap_store(mipmap_id, MipmapField::R, regs.r);
            mem.mipmap_store(mipmap_id, MipmapField::G, regs.g);
            mem.mipmap_store(mipmap_id, MipmapField::B, regs.b);
            mem.mipmap_store(mipmap_id, MipmapField::A, regs.a);
            let x = mem.mipmap_load(mipmap_id, MipmapField::X);
            let y = mem.mipmap_load(mipmap_id, MipmapField::Y);
            let (sx, sy, _) = mem.mipmap_params(mipmap_id);
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = x[i] * sx;
                regs.g[i] = y[i] * sy;
            });
        }
        HighpStage::MipmapLinearFinish { mipmap_id } => {
            let br = mem.mipmap_load(mipmap_id, MipmapField::R);
            let bg = mem.mipmap_load(mipmap_id, MipmapField::G);
            let bb = mem.mipmap_load(mipmap_id, MipmapField::B);
            let ba = mem.mipmap_load(mipmap_id, MipmapField::A);
            let (_, _, w) = mem.mipmap_params(mipmap_id);
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = lerp_f(br[i], regs.r[i], w);
                regs.g[i] = lerp_f(bg[i], regs.g[i], w);
                regs.b[i] = lerp_f(bb[i], regs.b[i], w);
                regs.a[i] = lerp_f(ba[i], regs.a[i], w);
            });
        }

        // ---- Transfer functions & color spaces ----
        HighpStage::Parametric { tf_id } => {
            let tf = mem.transfer_fn(tf_id);
            eval_tf_channel(&tf, &mut regs.r, eval_parametric);
            eval_tf_channel(&tf, &mut regs.g, eval_parametric);
            eval_tf_channel(&tf, &mut regs.b, eval_parametric);
        }
        HighpStage::Gamma(g_val) => {
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = eval_gamma(g_val, regs.r[i]);
                regs.g[i] = eval_gamma(g_val, regs.g[i]);
                regs.b[i] = eval_gamma(g_val, regs.b[i]);
            });
        }
        HighpStage::Pqish { tf_id } => {
            let tf = mem.transfer_fn(tf_id);
            eval_tf_channel(&tf, &mut regs.r, eval_pqish);
            eval_tf_channel(&tf, &mut regs.g, eval_pqish);
            eval_tf_channel(&tf, &mut regs.b, eval_pqish);
        }
        HighpStage::Hlgish { tf_id } => {
            let tf = mem.transfer_fn(tf_id);
            eval_tf_channel(&tf, &mut regs.r, eval_hlgish);
            eval_tf_channel(&tf, &mut regs.g, eval_hlgish);
            eval_tf_channel(&tf, &mut regs.b, eval_hlgish);
        }
        HighpStage::Hlginvish { tf_id } => {
            let tf = mem.transfer_fn(tf_id);
            eval_tf_channel(&tf, &mut regs.r, eval_hlginvish);
            eval_tf_channel(&tf, &mut regs.g, eval_hlginvish);
            eval_tf_channel(&tf, &mut regs.b, eval_hlginvish);
        }
        HighpStage::Ootf(c) => {
            for_each_lane(HIGHP_N, &mut |i| {
                let y = mad(c[2], regs.b[i], mad(c[1], regs.g[i], c[0] * regs.r[i]));
                let (ay, sign) = strip_sign(y);
                let scale = apply_sign(approx_powf(ay, c[3]), sign);
                regs.r[i] *= scale;
                regs.g[i] *= scale;
                regs.b[i] *= scale;
            });
        }
        HighpStage::RgbToHsl => {
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b) = (regs.r[i], regs.g[i], regs.b[i]);
                let mx = max_f(r, max_f(g, b));
                let mn = min_f(r, min_f(g, b));
                let d = mx - mn;
                let d_rcp = 1.0 / d;
                let h = (1.0 / 6.0)
                    * if mx == mn {
                        0.0
                    } else if mx == r {
                        mad(g - b, d_rcp, if g < b { 6.0 } else { 0.0 })
                    } else if mx == g {
                        mad(b - r, d_rcp, 2.0)
                    } else {
                        mad(r - g, d_rcp, 4.0)
                    };
                let l = (mx + mn) * 0.5;
                let s = if mx == mn {
                    0.0
                } else {
                    d / if l > 0.5 { 2.0 - mx - mn } else { mx + mn }
                };
                regs.r[i] = h;
                regs.g[i] = s;
                regs.b[i] = l;
            });
        }
        HighpStage::HslToRgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let (h, s, l) = (regs.r[i], regs.g[i], regs.b[i]);
                let c = (1.0 - abs_f(mad(2.0, l, -1.0))) * s;
                let hue_to_rgb = |hue: f32| {
                    let q = clamp_01_f(abs_f(mad(fract_f(hue), 6.0, -3.0)) - 1.0);
                    mad(q - 0.5, c, l)
                };
                regs.r[i] = hue_to_rgb(h + 0.0 / 3.0);
                regs.g[i] = hue_to_rgb(h + 2.0 / 3.0);
                regs.b[i] = hue_to_rgb(h + 1.0 / 3.0);
            });
        }
        HighpStage::CssLabToXyz => {
            const K: f32 = 24389.0 / 27.0;
            const E: f32 = 216.0 / 24389.0;
            const D50_0: f32 = 0.3457 / 0.3585;
            const D50_1: f32 = 1.0;
            const D50_2: f32 = (1.0 - 0.3457 - 0.3585) / 0.3585;
            for_each_lane(HIGHP_N, &mut |i| {
                let f1 = (regs.r[i] + 16.0) * (1.0 / 116.0);
                let f0 = mad(regs.g[i], 1.0 / 500.0, f1);
                let f2 = nmad(regs.b[i], 1.0 / 200.0, f1);
                let f0c = f0 * f0 * f0;
                let f1c = f1 * f1 * f1;
                let f2c = f2 * f2 * f2;
                let x = if f0c > E {
                    f0c
                } else {
                    mad(116.0, f0, -16.0) * (1.0 / K)
                };
                let y = if regs.r[i] > K * E {
                    f1c
                } else {
                    regs.r[i] * (1.0 / K)
                };
                let z = if f2c > E {
                    f2c
                } else {
                    mad(116.0, f2, -16.0) * (1.0 / K)
                };
                regs.r[i] = x * D50_0;
                regs.g[i] = y * D50_1;
                regs.b[i] = z * D50_2;
            });
        }
        HighpStage::CssOklabToLinearSrgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let (r, g, b) = (regs.r[i], regs.g[i], regs.b[i]);
                let l_ = mad(0.2158037573, b, mad(0.3963377774, g, r));
                let m_ = nmad(0.0638541728, b, nmad(0.1055613458, g, r));
                let s_ = nmad(1.2914855480, b, nmad(0.0894841775, g, r));
                let l = l_ * l_ * l_;
                let m = m_ * m_ * m_;
                let s = s_ * s_ * s_;
                regs.r[i] = mad(0.2309699292, s, mad(4.0767416621, l, -3.3077115913 * m));
                regs.g[i] = mad(-0.3413193965, s, mad(-1.2684380046, l, 2.6097574011 * m));
                regs.b[i] = mad(1.7076147010, s, mad(-0.0041960863, l, -0.7034186147 * m));
            });
        }
        HighpStage::CssOklabGamutMapToLinearSrgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let v = regs.r[i];
                let c = v * v * v;
                regs.r[i] = mad(0.2309699292, c, mad(4.0767416621, c, -3.3077115913 * c));
                regs.g[i] = mad(-0.3413193965, c, mad(-1.2684380046, c, 2.6097574011 * c));
                regs.b[i] = mad(1.7076147010, c, mad(-0.0041960863, c, -0.7034186147 * c));
            });
        }
        HighpStage::CssHclToLab => {
            for_each_lane(HIGHP_N, &mut |i| {
                let h = regs.r[i];
                let c = regs.g[i];
                let l = regs.b[i];
                let rad = h * (SK_FLOAT_PI / 180.0);
                regs.r[i] = l;
                regs.g[i] = c * cos_f(rad);
                regs.b[i] = c * sin_f(rad);
            });
        }
        HighpStage::CssHslToSrgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let (nr, ng, nb) = css_hsl_to_srgb_scalar(regs.r[i], regs.g[i], regs.b[i]);
                regs.r[i] = nr;
                regs.g[i] = ng;
                regs.b[i] = nb;
            });
        }
        HighpStage::CssHwbToSrgb => {
            for_each_lane(HIGHP_N, &mut |i| {
                let h = regs.r[i];
                let w = regs.g[i] * 0.01;
                let bk = regs.b[i] * 0.01;
                let gray = w / (w + bk);
                let (rr, gg, bb) = css_hsl_to_srgb_scalar(h, 100.0, 50.0);
                let scale = 1.0 - w - bk;
                let is_gray = (w + bk) >= 1.0;
                regs.r[i] = if is_gray { gray } else { mad(rr, scale, w) };
                regs.g[i] = if is_gray { gray } else { mad(gg, scale, w) };
                regs.b[i] = if is_gray { gray } else { mad(bb, scale, w) };
            });
        }

        // ---- Conical gradients, sweep angle, Perlin noise ----
        HighpStage::XyToUnitAngle => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                let xabs = abs_f(x);
                let yabs = abs_f(y);
                let slope = min_f(xabs, yabs) / max_f(xabs, yabs);
                let s = slope * slope;
                let mut phi = slope
                    * mad(
                        s,
                        mad(
                            s,
                            mad(
                                s,
                                -7.0547382347285747528076171875e-3_f32,
                                2.476101927459239959716796875e-2_f32,
                            ),
                            -5.185396969318389892578125e-2_f32,
                        ),
                        0.15912117063999176025390625_f32,
                    );
                if xabs < yabs {
                    phi = 0.25 - phi;
                }
                if x < 0.0 {
                    phi = 0.5 - phi;
                }
                if y < 0.0 {
                    phi = 1.0 - phi;
                }
                if phi != phi {
                    phi = 0.0;
                }
                regs.r[i] = phi;
            });
        }
        HighpStage::XyTo2ptConicalStrip(p0) => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = x + sqrt_f(nmad(y, y, p0));
            });
        }
        HighpStage::XyTo2ptConicalFocalOnCircle => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = x + (y * y) / x;
            });
        }
        HighpStage::XyTo2ptConicalWellBehaved(p0) => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = nmad(x, p0, sqrt_f(mad(x, x, y * y)));
            });
        }
        HighpStage::XyTo2ptConicalGreater(p0) => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = nmad(x, p0, sqrt_f(x.mul_add(x, -(y * y))));
            });
        }
        HighpStage::XyTo2ptConicalSmaller(p0) => {
            for_each_lane(HIGHP_N, &mut |i| {
                let x = regs.r[i];
                let y = regs.g[i];
                regs.r[i] = nmad(x, p0, -sqrt_f(x.mul_add(x, -(y * y))));
            });
        }
        HighpStage::Alter2ptConicalCompensateFocal(p1) => {
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] += p1;
            });
        }
        HighpStage::Alter2ptConicalUnswap => {
            for_each_lane(HIGHP_N, &mut |i| {
                regs.r[i] = 1.0 - regs.r[i];
            });
        }
        HighpStage::Mask2ptConicalNan { mask_ptr_id } => {
            let mut mask = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                let t = regs.r[i];
                let degen = t != t;
                regs.r[i] = if degen { 0.0 } else { t };
                mask[i] = cond_mask(!degen) as u32;
            });
            mem.store_slot(mask_ptr_id, 0, mask);
        }
        HighpStage::Mask2ptConicalDegenerates { mask_ptr_id } => {
            let mut mask = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                let t = regs.r[i];
                let degen = t <= 0.0 || t != t;
                regs.r[i] = if degen { 0.0 } else { t };
                mask[i] = cond_mask(!degen) as u32;
            });
            mem.store_slot(mask_ptr_id, 0, mask);
        }
        HighpStage::PerlinNoise { perlin_id } => {
            let params = mem.perlin_params(perlin_id);
            let mut nvx = [0.0f32; HIGHP_N];
            let mut nvy = [0.0f32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                nvx[i] = (regs.r[i] + 0.5) * params.base_frequency_x;
                nvy[i] = (regs.g[i] + 0.5) * params.base_frequency_y;
            });
            regs.r = [0.0; HIGHP_N];
            regs.g = [0.0; HIGHP_N];
            regs.b = [0.0; HIGHP_N];
            regs.a = [0.0; HIGHP_N];
            let mut stitch_x = params.stitch_data_in_x;
            let mut stitch_y = params.stitch_data_in_y;
            let mut ratio = 1.0f32;

            for _ in 0..params.num_octaves {
                for_each_lane(HIGHP_N, &mut |i| {
                    let mut fl_x = floor_f(nvx[i]);
                    let mut fl_y = floor_f(nvy[i]);
                    let mut ce_x = fl_x + 1.0;
                    let mut ce_y = fl_y + 1.0;
                    let fr_x = nvx[i] - fl_x;
                    let fr_y = nvy[i] - fl_y;

                    if params.stitching {
                        if fl_x >= stitch_x {
                            fl_x -= stitch_x;
                        }
                        if fl_y >= stitch_y {
                            fl_y -= stitch_y;
                        }
                        if ce_x >= stitch_x {
                            ce_x -= stitch_x;
                        }
                        if ce_y >= stitch_y {
                            ce_y -= stitch_y;
                        }
                    }

                    let lat_x =
                        mem.perlin_lattice(perlin_id, (iround_i32(fl_x) & 0xFF) as u8) as f32;
                    let lat_y =
                        mem.perlin_lattice(perlin_id, (iround_i32(ce_x) & 0xFF) as u8) as f32;
                    let b00 = (iround_i32(lat_x + fl_y) & 0xFF) as u8;
                    let b10 = (iround_i32(lat_y + fl_y) & 0xFF) as u8;
                    let b01 = (iround_i32(lat_x + ce_y) & 0xFF) as u8;
                    let b11 = (iround_i32(lat_y + ce_y) & 0xFF) as u8;

                    let smooth_x = fr_x * fr_x * nmad(2.0, fr_x, 3.0);
                    let smooth_y = fr_y * fr_y * nmad(2.0, fr_y, 3.0);

                    let mut color = [0.0f32; 4];
                    for ch in 0..4 {
                        let s00 = mem.perlin_noise_u32(perlin_id, ch, b00);
                        let s10 = mem.perlin_noise_u32(perlin_id, ch, b10);
                        let s01 = mem.perlin_noise_u32(perlin_id, ch, b01);
                        let s11 = mem.perlin_noise_u32(perlin_id, ch, b11);

                        let u0 = compute_perlin_vector(s00, fr_x, fr_y);
                        let v0 = compute_perlin_vector(s10, fr_x - 1.0, fr_y);
                        let a_v = lerp_f(u0, v0, smooth_x);

                        let u1 = compute_perlin_vector(s01, fr_x, fr_y - 1.0);
                        let v1 = compute_perlin_vector(s11, fr_x - 1.0, fr_y - 1.0);
                        let b_v = lerp_f(u1, v1, smooth_x);

                        let mut c = lerp_f(a_v, b_v, smooth_y);
                        if !params.is_fractal {
                            c = abs_f(c);
                        }
                        color[ch] = c;
                    }
                    regs.r[i] = mad(color[0], ratio, regs.r[i]);
                    regs.g[i] = mad(color[1], ratio, regs.g[i]);
                    regs.b[i] = mad(color[2], ratio, regs.b[i]);
                    regs.a[i] = mad(color[3], ratio, regs.a[i]);

                    nvx[i] *= 2.0;
                    nvy[i] *= 2.0;
                });
                stitch_x *= 2.0;
                stitch_y *= 2.0;
                ratio *= 0.5;
            }

            if params.is_fractal {
                for_each_lane(HIGHP_N, &mut |i| {
                    regs.r[i] = mad(regs.r[i], 0.5, 0.5);
                    regs.g[i] = mad(regs.g[i], 0.5, 0.5);
                    regs.b[i] = mad(regs.b[i], 0.5, 0.5);
                    regs.a[i] = mad(regs.a[i], 0.5, 0.5);
                });
            }
            for_each_lane(HIGHP_N, &mut |i| {
                let a_unclamped = regs.a[i];
                regs.r[i] = clamp_01_f(regs.r[i]) * a_unclamped;
                regs.g[i] = clamp_01_f(regs.g[i]) * a_unclamped;
                regs.b[i] = clamp_01_f(regs.b[i]) * a_unclamped;
                regs.a[i] = clamp_01_f(a_unclamped);
            });
        }

        // ---- Callback & visualizer debug stages ----
        HighpStage::Callback { cb_id } => {
            mem.invoke_callback(cb_id, &mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a);
        }
        HighpStage::DebugR255 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = to_unorm_simple(regs.r[i], 255) | 0xFF00_0000;
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        HighpStage::DebugG255 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = (to_unorm_simple(regs.g[i], 255) << 8) | 0xFF00_0000;
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        HighpStage::DebugB255 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                px[i] = (to_unorm_simple(regs.b[i], 255) << 16) | 0xFF00_0000;
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        HighpStage::DebugA255 { mem_id } => {
            let mut px = [0u32; HIGHP_N];
            for_each_lane(HIGHP_N, &mut |i| {
                let p = to_unorm_simple(regs.a[i], 255);
                px[i] = p | (p << 8) | (p << 16) | (p << 24);
            });
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        HighpStage::DebugR { mem_id } | HighpStage::DebugX { mem_id } => {
            highp_fixed_point_dyn(mem.0, mem_id, dx, dy, count, &regs.r);
        }
        HighpStage::DebugG { mem_id } | HighpStage::DebugY { mem_id } => {
            highp_fixed_point_dyn(mem.0, mem_id, dx, dy, count, &regs.g);
        }
        HighpStage::DebugB { mem_id } => {
            highp_fixed_point_dyn(mem.0, mem_id, dx, dy, count, &regs.b);
        }
        HighpStage::DebugA { mem_id } => {
            highp_fixed_point_dyn(mem.0, mem_id, dx, dy, count, &regs.a);
        }

        _ => {}
    }
}
