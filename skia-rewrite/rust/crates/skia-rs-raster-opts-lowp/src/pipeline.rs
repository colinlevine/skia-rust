//! 16-wide chunked safe Rust executor for Skia's `lowp` `SkRasterPipeline` engine.
//!
//! Matches `lowp::start_pipeline` and every stage in `src/opts/SkRasterPipeline_opts.h`
//! lines 5570–7564 bit-for-bit.

use crate::blend;
use crate::math::{
    abs_f, alpha_coverage_from_rgb_coverage, clamp_01_f, compute_gather_indices, constrained_add,
    div255, div255_accurate, from_4444, from_565, from_88, from_8888, from_float, inv, join_f32,
    lerp, mad, max_f, min_f, round_f_to_u16, scaled_mult, split_f32, to_4444, to_565, to_88,
    to_8888,
};
use crate::memory::LowpMemory;
use crate::ops::{LowpStage, LOWP_N};

const SEED_IOTA: [f32; LOWP_N] = [
    0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5, 11.5, 12.5, 13.5, 14.5, 15.5,
];

/// The 8 16-lane `u16` pixel registers carried through a `lowp` pipeline chunk.
///
/// Geometry stages (`GG` / `GP`) fuse `(r, g)` into `x: [f32; 16]` and `(b, a)`
/// into `y: [f32; 16]` via `join_f32` / `split_f32`, identically to upstream
/// `LOWP_STAGE_GG` / `LOWP_STAGE_GP`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LowpRegs {
    pub r: [u16; LOWP_N],
    pub g: [u16; LOWP_N],
    pub b: [u16; LOWP_N],
    pub a: [u16; LOWP_N],
    pub dr: [u16; LOWP_N],
    pub dg: [u16; LOWP_N],
    pub db: [u16; LOWP_N],
    pub da: [u16; LOWP_N],
}

/// Dynamic-dispatch adapter used by `#[cold]` scalar fallback and debug paths so they
/// compile once without monomorphizing or inlining `FfiLowpMemory`'s load/store helpers
/// across every stage arm.
#[cfg(target_arch = "x86_64")]
struct DynLowpMem<'a>(&'a mut dyn LowpMemory);

#[cfg(target_arch = "x86_64")]
impl LowpMemory for DynLowpMem<'_> {
    fn load_u8(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        self.0.load_u8(mem_id, dx, dy, count, out);
    }
    fn store_u8(&mut self, mem_id: usize, dx: usize, dy: usize, count: usize, vals: &[u16; LOWP_N]) {
        self.0.store_u8(mem_id, dx, dy, count, vals);
    }
    fn load_u16(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u16; LOWP_N]) {
        self.0.load_u16(mem_id, dx, dy, count, out);
    }
    fn store_u16(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u16; LOWP_N],
    ) {
        self.0.store_u16(mem_id, dx, dy, count, vals);
    }
    fn load_u32(&self, mem_id: usize, dx: usize, dy: usize, count: usize, out: &mut [u32; LOWP_N]) {
        self.0.load_u32(mem_id, dx, dy, count, out);
    }
    fn store_u32(
        &mut self,
        mem_id: usize,
        dx: usize,
        dy: usize,
        count: usize,
        vals: &[u32; LOWP_N],
    ) {
        self.0.store_u32(mem_id, dx, dy, count, vals);
    }
    fn gather_desc(&self, gather_id: usize) -> crate::ops::GatherDesc {
        self.0.gather_desc(gather_id)
    }
    fn gather_u8(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        self.0.gather_u8(gather_id, ix, count, out);
    }
    fn gather_u16(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u16; LOWP_N],
    ) {
        self.0.gather_u16(gather_id, ix, count, out);
    }
    fn gather_u32(
        &self,
        gather_id: usize,
        ix: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        self.0.gather_u32(gather_id, ix, count, out);
    }
    fn gather_u32_row(
        &self,
        gather_id: usize,
        row: i32,
        ax: &[u32; LOWP_N],
        count: usize,
        out: &mut [u32; LOWP_N],
    ) {
        self.0.gather_u32_row(gather_id, row, ax, count, out);
    }
    fn load_scratch_1(&self, scratch_id: usize, out: &mut [u16; LOWP_N]) {
        self.0.load_scratch_1(scratch_id, out);
    }
    fn store_scratch_1(&mut self, scratch_id: usize, vals: &[u16; LOWP_N]) {
        self.0.store_scratch_1(scratch_id, vals);
    }
    fn load_scratch_4(
        &self,
        scratch_id: usize,
        r: &mut [u16; LOWP_N],
        g: &mut [u16; LOWP_N],
        b: &mut [u16; LOWP_N],
        a: &mut [u16; LOWP_N],
    ) {
        self.0.load_scratch_4(scratch_id, r, g, b, a);
    }
    fn store_scratch_4(
        &mut self,
        scratch_id: usize,
        r: &[u16; LOWP_N],
        g: &[u16; LOWP_N],
        b: &[u16; LOWP_N],
        a: &[u16; LOWP_N],
    ) {
        self.0.store_scratch_4(scratch_id, r, g, b, a);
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
    fn set_tail(&mut self, tail: u8) {
        self.0.set_tail(tail);
    }
    fn rcp_precise(&self, z: &[f32; LOWP_N]) -> [f32; LOWP_N] {
        self.0.rcp_precise(z)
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
    stages: &[LowpStage],
    mem: &mut dyn LowpMemory,
) {
    let mut dmem = DynLowpMem(mem);
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let is_tail = count < LOWP_N;
            if is_tail {
                dmem.set_tail(count as u8);
            }
            let mut regs = LowpRegs::default();
            for &stage in stages {
                exec_stage_scalar_dyn(stage, dx, dy, count, &mut dmem, &mut regs);
            }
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
fn exec_stage_scalar_dyn(
    stage: LowpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut DynLowpMem<'_>,
    regs: &mut LowpRegs,
) {
    exec_stage::<true, _>(stage, dx, dy, count, mem, regs);
}

// ============================================================================
// Pre-analyzed `LowpPlan` & fused superinstruction descriptors
// ============================================================================

#[derive(Debug, Clone, Copy)]
enum FusedMatrix {
    Identity,
    Translate([f32; 2]),
    ScaleTranslate([f32; 4]),
    Affine2x3([f32; 6]),
}

#[derive(Debug, Clone, Copy)]
enum FusedCov {
    None,
    /// Stage index of `LowpStage::Scale1Float(_)` so dynamic coverage patches are read live.
    Scale1Float(usize),
    ScaleU8(usize),
}

#[derive(Debug, Clone, Copy)]
enum FusedDst {
    Store8888(usize),
    SrcOverRgba8888(usize),
    LoadDstSrcOverStore8888 { dst_id: usize, out_id: usize },
}

#[derive(Debug, Clone, Copy)]
enum FusedGradGeom {
    Linear,
    Radial,
    Sweep,
}

#[derive(Debug, Clone, Copy)]
enum FusedGradTile {
    None,
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Debug, Clone, Copy)]
enum FusedGradKind {
    TwoStop { factor: [f32; 4], bias: [f32; 4] },
    EvenlySpaced(usize),
    General(usize),
}

#[derive(Debug, Clone, Copy)]
struct FusedBilerpPlan {
    matrix: FusedMatrix,
    gather_id: usize,
    uniform_y: bool,
    swap_rb: bool,
    cov: FusedCov,
    dst: FusedDst,
}

#[derive(Debug, Clone, Copy)]
struct FusedGradientPlan {
    matrix: FusedMatrix,
    geom: FusedGradGeom,
    tile: FusedGradTile,
    grad: FusedGradKind,
    clamp01: bool,
    swap_rb: bool,
    cov: FusedCov,
    dst: FusedDst,
}

/// Pre-analyzed execution plan computed once at `compile()` time so per-span
/// calls skip stage pattern matching and jump directly into fused superinstructions
/// or 64px (`4x16px`) L1 strip-mined execution.
#[derive(Debug, Clone, Copy)]
pub struct LowpPlan {
    kind: LowpPlanKind,
}

impl LowpPlan {
    /// Refreshes any embedded dynamic matrix values (e.g. `SkTransformShader::update`
    /// mutating `matrix_2x3` in-place across triangles/atlas quads).
    #[inline]
    pub fn refresh_dynamic_matrix(&mut self, stages: &[LowpStage]) {
        match &mut self.kind {
            LowpPlanKind::FusedBilerp(plan) => match &mut plan.matrix {
                FusedMatrix::Affine2x3(m) => {
                    if let Some(&LowpStage::Matrix2x3(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::Translate(m) => {
                    if let Some(&LowpStage::MatrixTranslate(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::ScaleTranslate(m) => {
                    if let Some(&LowpStage::MatrixScaleTranslate(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::Identity => {}
            },
            LowpPlanKind::FusedGradient(plan) => match &mut plan.matrix {
                FusedMatrix::Affine2x3(m) => {
                    if let Some(&LowpStage::Matrix2x3(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::Translate(m) => {
                    if let Some(&LowpStage::MatrixTranslate(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::ScaleTranslate(m) => {
                    if let Some(&LowpStage::MatrixScaleTranslate(cur)) = stages.get(1) {
                        *m = cur;
                    }
                }
                FusedMatrix::Identity => {}
            },
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum LowpPlanKind {
    Empty,
    FastSimple,
    FusedBilerp(FusedBilerpPlan),
    FusedGradient(FusedGradientPlan),
    General { can_strip_mine: bool },
}

#[inline]
fn lowp_uses_scratch(stages: &[LowpStage]) -> bool {
    for &s in stages {
        if matches!(
            s,
            LowpStage::LoadSrc { .. }
                | LowpStage::StoreSrc { .. }
                | LowpStage::StoreSrcA { .. }
                | LowpStage::LoadDst { .. }
                | LowpStage::StoreDst { .. }
                | LowpStage::ScaleNative { .. }
                | LowpStage::LerpNative { .. }
                | LowpStage::DecalX { .. }
                | LowpStage::DecalY { .. }
                | LowpStage::DecalXAndY { .. }
                | LowpStage::CheckDecalMask { .. }
        ) {
            return true;
        }
    }
    false
}

/// Parse trailing `[Clamp01] -> [SwapRb] -> [Scale1Float | ScaleU8] -> [SwapRb] -> {Store8888 | SrcOverRgba8888 | Load8888Dst + SrcOver + [Clamp01] + Store8888}`.
#[inline]
fn parse_fused_tail(
    stages: &[LowpStage],
    mut idx: usize,
) -> Option<(bool, bool, FusedCov, FusedDst)> {
    let mut clamp01 = false;
    if matches!(stages.get(idx), Some(LowpStage::Clamp01)) {
        clamp01 = true;
        idx += 1;
    }
    let mut swap_rb = false;
    if matches!(stages.get(idx), Some(LowpStage::SwapRb)) {
        swap_rb = true;
        idx += 1;
    }
    let cov = match stages.get(idx) {
        Some(LowpStage::Scale1Float(_)) => {
            let sidx = idx;
            idx += 1;
            FusedCov::Scale1Float(sidx)
        }
        Some(&LowpStage::ScaleU8 { mem_id }) => {
            idx += 1;
            FusedCov::ScaleU8(mem_id)
        }
        _ => FusedCov::None,
    };
    if !swap_rb && matches!(stages.get(idx), Some(LowpStage::SwapRb)) {
        swap_rb = true;
        idx += 1;
    }
    let dst = match &stages[idx..] {
        [LowpStage::Store8888 { mem_id }] => FusedDst::Store8888(*mem_id),
        [LowpStage::SrcOverRgba8888 { mem_id }] => FusedDst::SrcOverRgba8888(*mem_id),
        [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
        | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] => {
            FusedDst::LoadDstSrcOverStore8888 {
                dst_id: *dst_id,
                out_id: *out_id,
            }
        }
        _ => return None,
    };
    Some((clamp01, swap_rb, cov, dst))
}

#[inline]
fn matches_fast_simple(stages: &[LowpStage]) -> bool {
    if let Some(_rgba) = stages.first().copied().and_then(const_color_stage) {
        let mut rest = &stages[1..];
        if matches!(rest.first(), Some(LowpStage::Clamp01)) {
            rest = &rest[1..];
        }
        return matches!(
            rest,
            [LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::Scale1Float(_), LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Store8888 { .. }]
                | [LowpStage::Scale1Float(_), LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::ScaleU8 { .. }, LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Store8888 { .. }]
                | [LowpStage::ScaleU8 { .. }, LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::LerpU8 { .. }, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::LerpU8 { .. }, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::Lerp1Float(_), LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::Lerp1Float(_), LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::SrcOverRgba8888 { .. }]
                | [LowpStage::Scale1Float(_), LowpStage::SrcOverRgba8888 { .. }]
                | [LowpStage::ScaleU8 { .. }, LowpStage::SrcOverRgba8888 { .. }]
                | [LowpStage::Store8888 { .. }]
        );
    }
    if matches!(stages.first(), Some(LowpStage::Load8888 { .. })) {
        let mut rest = &stages[1..];
        if matches!(rest.first(), Some(LowpStage::Clamp01)) {
            rest = &rest[1..];
        }
        return matches!(
            rest,
            [LowpStage::Store8888 { .. }]
                | [LowpStage::SwapRb, LowpStage::Store8888 { .. }]
                | [LowpStage::ForceOpaque, LowpStage::Store8888 { .. }]
                | [LowpStage::SwapRb, LowpStage::ForceOpaque, LowpStage::Store8888 { .. }]
                | [LowpStage::ForceOpaque, LowpStage::SwapRb, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Store8888 { .. }]
                | [LowpStage::Load8888Dst { .. }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
                | [LowpStage::SrcOverRgba8888 { .. }]
        );
    }
    matches!(
        stages,
        [LowpStage::LoadA8 { .. }, LowpStage::AlphaToGray, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::Clamp01, LowpStage::AlphaToGray, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::AlphaToGray, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::AlphaToGray, LowpStage::SwapRb, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::AlphaToGray, LowpStage::ForceOpaque, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadA8 { .. }, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::Clamp01, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::ForceOpaque, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::SwapRb, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::SwapRb, LowpStage::ForceOpaque, LowpStage::Store8888 { .. }]
            | [LowpStage::LoadRg88 { .. }, LowpStage::ForceOpaque, LowpStage::SwapRb, LowpStage::Store8888 { .. }]
    )
}

/// Analyze a `lowp` stage list once into a pre-compiled [`LowpPlan`].
pub fn analyze_lowp_plan(stages: &[LowpStage]) -> LowpPlan {
    if stages.is_empty() {
        return LowpPlan {
            kind: LowpPlanKind::Empty,
        };
    }
    if matches_fast_simple(stages) {
        return LowpPlan {
            kind: LowpPlanKind::FastSimple,
        };
    }

    // Fused `SeedShader -> [Matrix*] -> {BilerpClamp8888* | Gradient*} -> ... -> Store/SrcOver`
    if matches!(stages.first(), Some(LowpStage::SeedShader)) {
        let mut idx = 1usize;
        let matrix = match stages.get(idx) {
            Some(&LowpStage::MatrixTranslate(m)) => {
                idx += 1;
                FusedMatrix::Translate(m)
            }
            Some(&LowpStage::MatrixScaleTranslate(m)) => {
                idx += 1;
                FusedMatrix::ScaleTranslate(m)
            }
            Some(&LowpStage::Matrix2x3(m)) => {
                idx += 1;
                FusedMatrix::Affine2x3(m)
            }
            _ => FusedMatrix::Identity,
        };

        // Case 1: Fused BilerpClamp8888 / BilerpClamp8888UniformY
        match stages.get(idx) {
            Some(&LowpStage::BilerpClamp8888 { gather_id }) => {
                if let Some((_clamp01, swap_rb, cov, dst)) = parse_fused_tail(stages, idx + 1) {
                    return LowpPlan {
                        kind: LowpPlanKind::FusedBilerp(FusedBilerpPlan {
                            matrix,
                            gather_id,
                            uniform_y: false,
                            swap_rb,
                            cov,
                            dst,
                        }),
                    };
                }
            }
            Some(&LowpStage::BilerpClamp8888UniformY { gather_id }) => {
                if let Some((_clamp01, swap_rb, cov, dst)) = parse_fused_tail(stages, idx + 1) {
                    return LowpPlan {
                        kind: LowpPlanKind::FusedBilerp(FusedBilerpPlan {
                            matrix,
                            gather_id,
                            uniform_y: true,
                            swap_rb,
                            cov,
                            dst,
                        }),
                    };
                }
            }
            _ => {}
        }

        // Case 2: Fused Linear / Radial / Sweep Gradient
        let mut gidx = idx;
        let geom = match stages.get(gidx) {
            Some(LowpStage::XyToRadius) => {
                gidx += 1;
                FusedGradGeom::Radial
            }
            Some(LowpStage::XyToUnitAngle) => {
                gidx += 1;
                FusedGradGeom::Sweep
            }
            _ => FusedGradGeom::Linear,
        };
        let tile = match stages.get(gidx) {
            Some(LowpStage::ClampX1) => {
                gidx += 1;
                FusedGradTile::Clamp
            }
            Some(LowpStage::RepeatX1) => {
                gidx += 1;
                FusedGradTile::Repeat
            }
            Some(LowpStage::MirrorX1) => {
                gidx += 1;
                FusedGradTile::Mirror
            }
            _ => FusedGradTile::None,
        };
        let grad = match stages.get(gidx) {
            Some(&LowpStage::EvenlySpaced2StopGradient { factor, bias }) => {
                gidx += 1;
                Some(FusedGradKind::TwoStop { factor, bias })
            }
            Some(&LowpStage::EvenlySpacedGradient { grad_id }) => {
                gidx += 1;
                Some(FusedGradKind::EvenlySpaced(grad_id))
            }
            Some(&LowpStage::Gradient { grad_id }) => {
                gidx += 1;
                Some(FusedGradKind::General(grad_id))
            }
            _ => None,
        };
        if let Some(grad) = grad {
            if let Some((clamp01, swap_rb, cov, dst)) = parse_fused_tail(stages, gidx) {
                return LowpPlan {
                    kind: LowpPlanKind::FusedGradient(FusedGradientPlan {
                        matrix,
                        geom,
                        tile,
                        grad,
                        clamp01,
                        swap_rb,
                        cov,
                        dst,
                    }),
                };
            }
        }
    }

    LowpPlan {
        kind: LowpPlanKind::General {
            can_strip_mine: stages.len() >= 3 && !lowp_uses_scratch(stages),
        },
    }
}

/// Execute a pre-analyzed [`LowpPlan`] on scalar / non-x86_64 targets (uses safe NEON on `aarch64`).
pub fn run_plan<M: LowpMemory>(
    plan: LowpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || matches!(plan.kind, LowpPlanKind::Empty) {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        let _ = plan;
        run_pipeline_scalar_dyn(x0, y0, xlimit, ylimit, stages, mem);
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        run_plan_non_x86(plan, x0, y0, xlimit, ylimit, stages, mem);
    }
}

#[cfg(not(target_arch = "x86_64"))]
fn run_plan_non_x86<M: LowpMemory>(
    plan: LowpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    match plan.kind {
        LowpPlanKind::Empty => {}
        LowpPlanKind::FastSimple => {
            try_run_fast_lowp(x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::FusedBilerp(fp) => {
            exec_fused_bilerp(fp, x0, y0, xlimit, ylimit, stages, mem, |m, gid, x, y, c, r, uy| {
                let corners = if uy {
                    bilerp_gather_corners::<true, _>(m, gid, x, y, c)
                } else {
                    bilerp_gather_corners::<false, _>(m, gid, x, y, c)
                };
                bilerp_finish_scalar(&corners, r);
            });
        }
        LowpPlanKind::FusedGradient(gp) => {
            exec_fused_gradient(gp, x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::General { can_strip_mine } => {
            run_general_loop(
                can_strip_mine,
                x0,
                y0,
                xlimit,
                ylimit,
                stages,
                mem,
                |m, gid, x, y, c, r, uy| {
                    let corners = if uy {
                        bilerp_gather_corners::<true, _>(m, gid, x, y, c)
                    } else {
                        bilerp_gather_corners::<false, _>(m, gid, x, y, c)
                    };
                    bilerp_finish_scalar(&corners, r);
                },
            );
        }
    }
}

/// Execute a pre-analyzed [`LowpPlan`] on AArch64 NEON.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub fn run_plan_neon<M: LowpMemory>(
    plan: LowpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit {
        return;
    }
    match plan.kind {
        LowpPlanKind::Empty => {}
        LowpPlanKind::FastSimple => {
            try_run_fast_lowp(x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::FusedBilerp(fp) => {
            exec_fused_bilerp(fp, x0, y0, xlimit, ylimit, stages, mem, |m, gid, x, y, c, r, uy| {
                if uy {
                    bilerp_clamp_8888_neon::<true, _>(m, gid, x, y, c, r);
                } else {
                    bilerp_clamp_8888_neon::<false, _>(m, gid, x, y, c, r);
                }
            });
        }
        LowpPlanKind::FusedGradient(gp) => {
            exec_fused_gradient(gp, x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::General { can_strip_mine } => {
            run_general_loop(
                can_strip_mine,
                x0,
                y0,
                xlimit,
                ylimit,
                stages,
                mem,
                |m, gid, x, y, c, r, uy| {
                    if uy {
                        bilerp_clamp_8888_neon::<true, _>(m, gid, x, y, c, r);
                    } else {
                        bilerp_clamp_8888_neon::<false, _>(m, gid, x, y, c, r);
                    }
                },
            );
        }
    }
}

/// AArch64 NEON fast path matching upstream `SkRasterPipeline_opts.h` NEON kernels.
#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
pub fn run_pipeline_neon<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    let plan = analyze_lowp_plan(stages);
    run_plan_neon(plan, x0, y0, xlimit, ylimit, stages, mem);
}

/// Execute a compiled `lowp` pipeline over the 2D rectangle `[x0, xlimit) x [y0, ylimit)`.
#[cold]
#[inline(never)]
pub fn run_pipeline<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    {
        // On x86_64, `run_pipeline_avx2` / `run_pipeline_avx512` handle the active SIMD paths.
        // Keep the pre-Haswell scalar fallback compact via a single non-generic `dyn LowpMemory` loop.
        run_pipeline_scalar_dyn(x0, y0, xlimit, ylimit, stages, mem);
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let plan = analyze_lowp_plan(stages);
        run_plan_non_x86(plan, x0, y0, xlimit, ylimit, stages, mem);
    }
}

/// Execute a pre-analyzed [`LowpPlan`] on AVX2+FMA.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
pub fn run_plan_avx2<M: LowpMemory>(
    plan: LowpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit {
        return;
    }
    match plan.kind {
        LowpPlanKind::Empty => {}
        LowpPlanKind::FastSimple => {
            try_run_fast_lowp(x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::FusedBilerp(fp) => {
            exec_fused_bilerp(fp, x0, y0, xlimit, ylimit, stages, mem, |m, gid, x, y, c, r, uy| {
                if uy {
                    bilerp_clamp_8888_avx2::<true, _>(m, gid, x, y, c, r);
                } else {
                    bilerp_clamp_8888_avx2::<false, _>(m, gid, x, y, c, r);
                }
            });
        }
        LowpPlanKind::FusedGradient(gp) => {
            exec_fused_gradient(gp, x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::General { can_strip_mine } => {
            run_general_loop(
                can_strip_mine,
                x0,
                y0,
                xlimit,
                ylimit,
                stages,
                mem,
                |m, gid, x, y, c, r, uy| {
                    if uy {
                        bilerp_clamp_8888_avx2::<true, _>(m, gid, x, y, c, r);
                    } else {
                        bilerp_clamp_8888_avx2::<false, _>(m, gid, x, y, c, r);
                    }
                },
            );
        }
    }
}

/// AVX2+FMA fast path matching upstream `SkOpts_ml3.cpp` (`-march=haswell`),
/// dispatched at runtime via `is_x86_feature_detected!("avx2") && is_x86_feature_detected!("fma")`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
pub fn run_pipeline_avx2<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    let plan = analyze_lowp_plan(stages);
    run_plan_avx2(plan, x0, y0, xlimit, ylimit, stages, mem);
}

/// Execute a pre-analyzed [`LowpPlan`] on AVX-512F+BW+VL (`32px` ZMM `bilerp` & `srcover`
/// + `64px` L1 strip-mining), dispatched at runtime when AVX-512F+BW+VL are detected.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
pub fn run_plan_avx512<M: LowpMemory>(
    plan: LowpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit {
        return;
    }
    match plan.kind {
        LowpPlanKind::Empty => {}
        LowpPlanKind::FastSimple => {
            if !try_run_fast_lowp_avx512(x0, y0, xlimit, ylimit, stages, mem) {
                try_run_fast_lowp(x0, y0, xlimit, ylimit, stages, mem);
            }
        }
        LowpPlanKind::FusedBilerp(fp) => {
            exec_fused_bilerp_avx512(fp, x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::FusedGradient(gp) => {
            exec_fused_gradient(gp, x0, y0, xlimit, ylimit, stages, mem);
        }
        LowpPlanKind::General { can_strip_mine } => {
            run_general_loop_avx512(can_strip_mine, x0, y0, xlimit, ylimit, stages, mem);
        }
    }
}

/// AVX-512F+BW+VL fast path (`32px` ZMM `lowp`), bit-exact with AVX2 and scalar.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
pub fn run_pipeline_avx512<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    if x0 >= xlimit || y0 >= ylimit || stages.is_empty() {
        return;
    }
    let plan = analyze_lowp_plan(stages);
    run_plan_avx512(plan, x0, y0, xlimit, ylimit, stages, mem);
}

// ============================================================================
// Fused superinstruction executors (`FusedBilerp` & `FusedGradient`)
// ============================================================================

#[inline(always)]
fn eval_fused_coords_chunk(
    matrix: FusedMatrix,
    dx: usize,
    fdy: f32,
    row_ox: f32,
    row_oy: f32,
    need_y: bool,
) -> ([f32; LOWP_N], [f32; LOWP_N]) {
    let fdx = (dx as i32) as f32;
    let mut x = [0.0f32; LOWP_N];
    let mut y = [0.0f32; LOWP_N];
    match matrix {
        FusedMatrix::Identity => {
            for i in 0..LOWP_N {
                x[i] = fdx + SEED_IOTA[i];
            }
            if need_y {
                y = [fdy; LOWP_N];
            }
        }
        FusedMatrix::Translate(m) => {
            for i in 0..LOWP_N {
                x[i] = (fdx + SEED_IOTA[i]) + m[0];
            }
            if need_y {
                y = [fdy + m[1]; LOWP_N];
            }
        }
        FusedMatrix::ScaleTranslate(m) => {
            for i in 0..LOWP_N {
                x[i] = mad(fdx + SEED_IOTA[i], m[0], m[2]);
            }
            if need_y {
                y = [mad(fdy, m[1], m[3]); LOWP_N];
            }
        }
        FusedMatrix::Affine2x3(m) => {
            for i in 0..LOWP_N {
                let sx = fdx + SEED_IOTA[i];
                x[i] = mad(sx, m[0], row_ox);
                if need_y {
                    y[i] = mad(sx, m[3], row_oy);
                }
            }
        }
    }
    (x, y)
}

#[inline(always)]
fn apply_fused_tail_chunk<M: LowpMemory>(
    swap_rb: bool,
    cov: FusedCov,
    cov_f: u16,
    dst: FusedDst,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut LowpRegs,
) {
    if swap_rb {
        core::mem::swap(&mut regs.r, &mut regs.b);
    }
    match cov {
        FusedCov::None => {}
        FusedCov::Scale1Float(_) => {
            for i in 0..LOWP_N {
                regs.r[i] = div255(regs.r[i].wrapping_mul(cov_f));
                regs.g[i] = div255(regs.g[i].wrapping_mul(cov_f));
                regs.b[i] = div255(regs.b[i].wrapping_mul(cov_f));
                regs.a[i] = div255(regs.a[i].wrapping_mul(cov_f));
            }
        }
        FusedCov::ScaleU8(mask_id) => {
            let mut c = [0u16; LOWP_N];
            mem.load_u8(mask_id, dx, dy, count, &mut c);
            for i in 0..LOWP_N {
                let ci = c[i];
                regs.r[i] = div255(regs.r[i].wrapping_mul(ci));
                regs.g[i] = div255(regs.g[i].wrapping_mul(ci));
                regs.b[i] = div255(regs.b[i].wrapping_mul(ci));
                regs.a[i] = div255(regs.a[i].wrapping_mul(ci));
            }
        }
    }
    let mut raw = [0u32; LOWP_N];
    match dst {
        FusedDst::Store8888(out_id) => {
            to_8888(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u32(out_id, dx, dy, count, &raw);
        }
        FusedDst::SrcOverRgba8888(mem_id) => {
            mem.load_u32(mem_id, dx, dy, count, &mut raw);
            from_8888(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db, &mut regs.da);
            for i in 0..LOWP_N {
                let ia = inv(regs.a[i]);
                regs.r[i] = regs.r[i].wrapping_add(div255(regs.dr[i].wrapping_mul(ia)));
                regs.g[i] = regs.g[i].wrapping_add(div255(regs.dg[i].wrapping_mul(ia)));
                regs.b[i] = regs.b[i].wrapping_add(div255(regs.db[i].wrapping_mul(ia)));
                regs.a[i] = regs.a[i].wrapping_add(div255(regs.da[i].wrapping_mul(ia)));
            }
            to_8888(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u32(mem_id, dx, dy, count, &raw);
        }
        FusedDst::LoadDstSrcOverStore8888 { dst_id, out_id } => {
            mem.load_u32(dst_id, dx, dy, count, &mut raw);
            from_8888(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db, &mut regs.da);
            for i in 0..LOWP_N {
                let ia = inv(regs.a[i]);
                regs.r[i] = regs.r[i].wrapping_add(div255_accurate(regs.dr[i].wrapping_mul(ia)));
                regs.g[i] = regs.g[i].wrapping_add(div255_accurate(regs.dg[i].wrapping_mul(ia)));
                regs.b[i] = regs.b[i].wrapping_add(div255_accurate(regs.db[i].wrapping_mul(ia)));
                regs.a[i] = regs.a[i].wrapping_add(div255_accurate(regs.da[i].wrapping_mul(ia)));
            }
            to_8888(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u32(out_id, dx, dy, count, &raw);
        }
    }
}

#[inline(always)]
fn resolve_fused_cov_f(cov: FusedCov, stages: &[LowpStage]) -> u16 {
    if let FusedCov::Scale1Float(sidx) = cov {
        if let LowpStage::Scale1Float(f) = stages[sidx] {
            return from_float(f);
        }
    }
    255
}

#[inline(always)]
fn exec_fused_bilerp<M: LowpMemory, F>(
    plan: FusedBilerpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
    mut do_bilerp: F,
) where
    F: FnMut(&M, usize, &[f32; LOWP_N], &[f32; LOWP_N], usize, &mut LowpRegs, bool),
{
    let cov_f = resolve_fused_cov_f(plan.cov, stages);
    let mut regs = LowpRegs::default();
    for dy in y0..ylimit {
        let fdy = (dy as i32) as f32 + 0.5f32;
        let (row_ox, row_oy) = match plan.matrix {
            FusedMatrix::Affine2x3(m) => (mad(fdy, m[1], m[2]), mad(fdy, m[4], m[5])),
            _ => (0.0, 0.0),
        };
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let (x, y) = eval_fused_coords_chunk(plan.matrix, dx, fdy, row_ox, row_oy, true);
            do_bilerp(mem, plan.gather_id, &x, &y, count, &mut regs, plan.uniform_y);
            apply_fused_tail_chunk(
                plan.swap_rb,
                plan.cov,
                cov_f,
                plan.dst,
                dx,
                dy,
                count,
                mem,
                &mut regs,
            );
            dx += count;
        }
    }
    if (xlimit - x0) % LOWP_N != 0 {
        mem.set_tail(0xFF);
    }
}

#[inline(always)]
fn exec_fused_gradient<M: LowpMemory>(
    plan: FusedGradientPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    let cov_f = resolve_fused_cov_f(plan.cov, stages);
    let need_y = !matches!(plan.geom, FusedGradGeom::Linear);
    let mut regs = LowpRegs::default();
    for dy in y0..ylimit {
        let fdy = (dy as i32) as f32 + 0.5f32;
        let (row_ox, row_oy) = match plan.matrix {
            FusedMatrix::Affine2x3(m) => (mad(fdy, m[1], m[2]), mad(fdy, m[4], m[5])),
            _ => (0.0, 0.0),
        };
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let (mut t, y) = eval_fused_coords_chunk(plan.matrix, dx, fdy, row_ox, row_oy, need_y);

            match plan.geom {
                FusedGradGeom::Linear => {}
                FusedGradGeom::Radial => {
                    for i in 0..LOWP_N {
                        t[i] = t[i].mul_add(t[i], y[i] * y[i]).sqrt();
                    }
                }
                FusedGradGeom::Sweep => {
                    for i in 0..LOWP_N {
                        let xi = t[i];
                        let yi = y[i];
                        let xabs = abs_f(xi);
                        let yabs = abs_f(yi);
                        let slope = min_f(xabs, yabs) / max_f(xabs, yabs);
                        let s = slope * slope;
                        let mut phi = slope
                            * s.mul_add(
                                s.mul_add(
                                    s.mul_add(
                                        -7.0547382347285747528076171875e-3f32,
                                        2.476101927459239959716796875e-2f32,
                                    ),
                                    -5.185396969318389892578125e-2f32,
                                ),
                                0.15912117063999176025390625f32,
                            );
                        if xabs < yabs {
                            phi = 0.25f32 - phi;
                        }
                        if xi < 0.0f32 {
                            phi = 0.5f32 - phi;
                        }
                        if yi < 0.0f32 {
                            phi = 1.0f32 - phi;
                        }
                        if phi != phi {
                            phi = 0.0f32;
                        }
                        t[i] = phi;
                    }
                }
            }

            match plan.tile {
                FusedGradTile::None => {}
                FusedGradTile::Clamp => {
                    for i in 0..LOWP_N {
                        t[i] = clamp_01_f(t[i]);
                    }
                }
                FusedGradTile::Repeat => {
                    for i in 0..LOWP_N {
                        t[i] = clamp_01_f(t[i] - t[i].floor());
                    }
                }
                FusedGradTile::Mirror => {
                    for i in 0..LOWP_N {
                        let xm1 = t[i] - 1.0f32;
                        let fl = (xm1 * 0.5f32).floor();
                        t[i] = clamp_01_f(abs_f(xm1 - (fl + fl) - 1.0f32));
                    }
                }
            }

            match plan.grad {
                FusedGradKind::TwoStop { factor, bias } => {
                    let mut rf = [0.0f32; LOWP_N];
                    let mut gf = [0.0f32; LOWP_N];
                    let mut bf = [0.0f32; LOWP_N];
                    let mut af = [0.0f32; LOWP_N];
                    for i in 0..LOWP_N {
                        let ti = t[i];
                        rf[i] = mad(ti, factor[0], bias[0]);
                        gf[i] = mad(ti, factor[1], bias[1]);
                        bf[i] = mad(ti, factor[2], bias[2]);
                        af[i] = mad(ti, factor[3], bias[3]);
                    }
                    round_f_to_u16(
                        &rf,
                        &gf,
                        &bf,
                        &af,
                        &mut regs.r,
                        &mut regs.g,
                        &mut regs.b,
                        &mut regs.a,
                    );
                }
                FusedGradKind::EvenlySpaced(grad_id) => {
                    let stop_count = mem.gradient_stop_count(grad_id);
                    let scale = (stop_count.saturating_sub(1)) as f32;
                    let mut idx = [0u32; LOWP_N];
                    for i in 0..count {
                        idx[i] = ((t[i] * scale) as i32) as u32;
                    }
                    gradient_lookup(mem, grad_id, &idx, &t, count, &mut regs);
                }
                FusedGradKind::General(grad_id) => {
                    let stop_count = mem.gradient_stop_count(grad_id);
                    let mut idx = [0u32; LOWP_N];
                    for s in 1..stop_count {
                        let ts = mem.gradient_t(grad_id, s);
                        for i in 0..count {
                            if t[i] >= ts {
                                idx[i] += 1;
                            }
                        }
                    }
                    gradient_lookup(mem, grad_id, &idx, &t, count, &mut regs);
                }
            }

            if plan.clamp01 {
                for i in 0..LOWP_N {
                    regs.r[i] = regs.r[i].min(255);
                    regs.g[i] = regs.g[i].min(255);
                    regs.b[i] = regs.b[i].min(255);
                    regs.a[i] = regs.a[i].min(255);
                }
            }

            apply_fused_tail_chunk(
                plan.swap_rb,
                plan.cov,
                cov_f,
                plan.dst,
                dx,
                dy,
                count,
                mem,
                &mut regs,
            );
            dx += count;
        }
    }
    if (xlimit - x0) % LOWP_N != 0 {
        mem.set_tail(0xFF);
    }
}

/// General `lowp` executor with 64px (`4x16px`) L1 strip-mining for multi-stage
/// pipelines without 16-lane scratch stages. Cuts stage dispatch overhead 4x while
/// keeping `4 * sizeof(LowpRegs) = 1 KB` strictly L1-resident.
#[inline(always)]
fn run_general_loop<M: LowpMemory, F>(
    can_strip_mine: bool,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
    mut do_bilerp: F,
) where
    F: FnMut(&M, usize, &[f32; LOWP_N], &[f32; LOWP_N], usize, &mut LowpRegs, bool),
{
    const STRIP: usize = 4;
    const STRIP_PX: usize = STRIP * LOWP_N;

    for dy in y0..ylimit {
        let mut dx = x0;
        if can_strip_mine {
            while dx + STRIP_PX <= xlimit {
                let mut regs = [LowpRegs::default(); STRIP];
                for &stage in stages {
                    match stage {
                        LowpStage::BilerpClamp8888 { gather_id } => {
                            for k in 0..STRIP {
                                let x = join_f32(&regs[k].r, &regs[k].g);
                                let y = join_f32(&regs[k].b, &regs[k].a);
                                do_bilerp(mem, gather_id, &x, &y, LOWP_N, &mut regs[k], false);
                            }
                        }
                        LowpStage::BilerpClamp8888UniformY { gather_id } => {
                            for k in 0..STRIP {
                                let x = join_f32(&regs[k].r, &regs[k].g);
                                let y = join_f32(&regs[k].b, &regs[k].a);
                                do_bilerp(mem, gather_id, &x, &y, LOWP_N, &mut regs[k], true);
                            }
                        }
                        other => {
                            exec_stage_batch(other, dx, dy, LOWP_N, STRIP, mem, &mut regs);
                        }
                    }
                }
                dx += STRIP_PX;
            }
        }
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let is_tail = count < LOWP_N;
            if is_tail {
                mem.set_tail(count as u8);
            }
            let mut regs = LowpRegs::default();
            for &stage in stages {
                match stage {
                    LowpStage::BilerpClamp8888 { gather_id } => {
                        let x = join_f32(&regs.r, &regs.g);
                        let y = join_f32(&regs.b, &regs.a);
                        do_bilerp(mem, gather_id, &x, &y, count, &mut regs, false);
                    }
                    LowpStage::BilerpClamp8888UniformY { gather_id } => {
                        let x = join_f32(&regs.r, &regs.g);
                        let y = join_f32(&regs.b, &regs.a);
                        do_bilerp(mem, gather_id, &x, &y, count, &mut regs, true);
                    }
                    other => exec_stage::<false, _>(other, dx, dy, count, mem, &mut regs),
                }
            }
            if is_tail {
                mem.set_tail(0xFF);
            }
            dx += count;
        }
    }
}

/// Dispatch a single stage across `n_chunks` (`1..=4`) 16px chunks in a 64px L1 strip,
/// amortizing stage dispatch and per-stage constant setup across all 4 chunks without
/// duplicating the full 110-stage match table.
#[inline(always)]
fn exec_stage_batch<M: LowpMemory>(
    stage: LowpStage,
    dx: usize,
    dy: usize,
    count: usize,
    n_chunks: usize,
    mem: &mut M,
    regs: &mut [LowpRegs; 4],
) {
    match stage {
        LowpStage::SeedShader => {
            let fdy = (dy as i32) as f32 + 0.5f32;
            let y = [fdy; LOWP_N];
            for k in 0..n_chunks {
                let fdx = ((dx + k * LOWP_N) as i32) as f32;
                let mut x = [0.0f32; LOWP_N];
                for i in 0..LOWP_N {
                    x[i] = fdx + SEED_IOTA[i];
                }
                split_f32(&x, &mut regs[k].r, &mut regs[k].g);
                split_f32(&y, &mut regs[k].b, &mut regs[k].a);
            }
        }
        LowpStage::MatrixTranslate(m) => {
            for k in 0..n_chunks {
                let mut x = join_f32(&regs[k].r, &regs[k].g);
                let mut y = join_f32(&regs[k].b, &regs[k].a);
                for i in 0..LOWP_N {
                    x[i] += m[0];
                    y[i] += m[1];
                }
                split_f32(&x, &mut regs[k].r, &mut regs[k].g);
                split_f32(&y, &mut regs[k].b, &mut regs[k].a);
            }
        }
        LowpStage::MatrixScaleTranslate(m) => {
            for k in 0..n_chunks {
                let mut x = join_f32(&regs[k].r, &regs[k].g);
                let mut y = join_f32(&regs[k].b, &regs[k].a);
                for i in 0..LOWP_N {
                    x[i] = mad(x[i], m[0], m[2]);
                    y[i] = mad(y[i], m[1], m[3]);
                }
                split_f32(&x, &mut regs[k].r, &mut regs[k].g);
                split_f32(&y, &mut regs[k].b, &mut regs[k].a);
            }
        }
        LowpStage::Matrix2x3(m) => {
            for k in 0..n_chunks {
                let x = join_f32(&regs[k].r, &regs[k].g);
                let y = join_f32(&regs[k].b, &regs[k].a);
                let mut nx = [0.0f32; LOWP_N];
                let mut ny = [0.0f32; LOWP_N];
                for i in 0..LOWP_N {
                    nx[i] = mad(x[i], m[0], mad(y[i], m[1], m[2]));
                    ny[i] = mad(x[i], m[3], mad(y[i], m[4], m[5]));
                }
                split_f32(&nx, &mut regs[k].r, &mut regs[k].g);
                split_f32(&ny, &mut regs[k].b, &mut regs[k].a);
            }
        }
        LowpStage::Load8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            for k in 0..n_chunks {
                mem.load_u32(mem_id, dx + k * LOWP_N, dy, count, &mut raw);
                from_8888(&raw, &mut regs[k].r, &mut regs[k].g, &mut regs[k].b, &mut regs[k].a);
            }
        }
        LowpStage::Load8888Dst { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            for k in 0..n_chunks {
                mem.load_u32(mem_id, dx + k * LOWP_N, dy, count, &mut raw);
                from_8888(&raw, &mut regs[k].dr, &mut regs[k].dg, &mut regs[k].db, &mut regs[k].da);
            }
        }
        LowpStage::Store8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            for k in 0..n_chunks {
                to_8888(&regs[k].r, &regs[k].g, &regs[k].b, &regs[k].a, &mut raw);
                mem.store_u32(mem_id, dx + k * LOWP_N, dy, count, &raw);
            }
        }
        LowpStage::SrcOverRgba8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            for k in 0..n_chunks {
                mem.load_u32(mem_id, dx + k * LOWP_N, dy, count, &mut raw);
                from_8888(&raw, &mut regs[k].dr, &mut regs[k].dg, &mut regs[k].db, &mut regs[k].da);
                for i in 0..LOWP_N {
                    let ia = inv(regs[k].a[i]);
                    regs[k].r[i] = regs[k].r[i].wrapping_add(div255(regs[k].dr[i].wrapping_mul(ia)));
                    regs[k].g[i] = regs[k].g[i].wrapping_add(div255(regs[k].dg[i].wrapping_mul(ia)));
                    regs[k].b[i] = regs[k].b[i].wrapping_add(div255(regs[k].db[i].wrapping_mul(ia)));
                    regs[k].a[i] = regs[k].a[i].wrapping_add(div255(regs[k].da[i].wrapping_mul(ia)));
                }
                to_8888(&regs[k].r, &regs[k].g, &regs[k].b, &regs[k].a, &mut raw);
                mem.store_u32(mem_id, dx + k * LOWP_N, dy, count, &raw);
            }
        }
        LowpStage::SrcOver => {
            for k in 0..n_chunks {
                blend::blend_srcover(&mut regs[k]);
            }
        }
        LowpStage::Scale1Float(f) => {
            let c = from_float(f);
            for k in 0..n_chunks {
                for i in 0..LOWP_N {
                    regs[k].r[i] = div255(regs[k].r[i].wrapping_mul(c));
                    regs[k].g[i] = div255(regs[k].g[i].wrapping_mul(c));
                    regs[k].b[i] = div255(regs[k].b[i].wrapping_mul(c));
                    regs[k].a[i] = div255(regs[k].a[i].wrapping_mul(c));
                }
            }
        }
        LowpStage::ScaleU8 { mem_id } => {
            let mut c = [0u16; LOWP_N];
            for k in 0..n_chunks {
                mem.load_u8(mem_id, dx + k * LOWP_N, dy, count, &mut c);
                for i in 0..LOWP_N {
                    let ci = c[i];
                    regs[k].r[i] = div255(regs[k].r[i].wrapping_mul(ci));
                    regs[k].g[i] = div255(regs[k].g[i].wrapping_mul(ci));
                    regs[k].b[i] = div255(regs[k].b[i].wrapping_mul(ci));
                    regs[k].a[i] = div255(regs[k].a[i].wrapping_mul(ci));
                }
            }
        }
        LowpStage::Clamp01 => {
            for k in 0..n_chunks {
                for i in 0..LOWP_N {
                    regs[k].r[i] = regs[k].r[i].min(255);
                    regs[k].g[i] = regs[k].g[i].min(255);
                    regs[k].b[i] = regs[k].b[i].min(255);
                    regs[k].a[i] = regs[k].a[i].min(255);
                }
            }
        }
        LowpStage::SwapRb => {
            for k in 0..n_chunks {
                core::mem::swap(&mut regs[k].r, &mut regs[k].b);
            }
        }
        LowpStage::SwapRbDst => {
            for k in 0..n_chunks {
                core::mem::swap(&mut regs[k].dr, &mut regs[k].db);
            }
        }
        other => {
            for k in 0..n_chunks {
                exec_stage::<false, _>(other, dx + k * LOWP_N, dy, count, mem, &mut regs[k]);
            }
        }
    }
}

#[inline(always)]
fn const_color_stage(stage: LowpStage) -> Option<[u16; 4]> {
    match stage {
        LowpStage::UniformColor(rgba) => Some(rgba),
        LowpStage::BlackColor => Some([0, 0, 0, 255]),
        LowpStage::WhiteColor => Some([255, 255, 255, 255]),
        _ => None,
    }
}

#[inline(always)]
fn pack_const_8888(rgba: [u16; 4]) -> u32 {
    (rgba[0].min(255) as u32)
        | ((rgba[1].min(255) as u32) << 8)
        | ((rgba[2].min(255) as u32) << 16)
        | ((rgba[3].min(255) as u32) << 24)
}

macro_rules! fast_rect {
    ($x0:expr, $y0:expr, $xlimit:expr, $ylimit:expr, $mem:expr, |$dx:ident, $dy:ident, $count:ident| $body:block) => {{
        let x0 = $x0;
        let y0 = $y0;
        let xlimit = $xlimit;
        let ylimit = $ylimit;
        for $dy in y0..ylimit {
            let mut $dx = x0;
            while $dx + LOWP_N <= xlimit {
                let $count = LOWP_N;
                $body
                $dx += LOWP_N;
            }
            let $count = xlimit - $dx;
            if $count > 0 {
                $body
            }
        }
        if (xlimit - x0) % LOWP_N != 0 {
            $mem.set_tail(0xFF);
        }
    }};
}

#[inline(always)]
fn fast_const_store_8888<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
    mem_id: usize,
    rgba: [u16; 4],
) {
    let raw = [pack_const_8888(rgba); LOWP_N];
    fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
        mem.store_u32(mem_id, dx, dy, count, &raw);
    });
}

#[inline(always)]
fn fast_const_srcover_8888<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
    dst_id: usize,
    out_id: usize,
    rgba: [u16; 4],
) {
    let (sr, sg, sb, sa) = (rgba[0], rgba[1], rgba[2], rgba[3]);
    if sa == 255 {
        fast_const_store_8888(x0, y0, xlimit, ylimit, mem, out_id, rgba);
        return;
    }
    let ia = inv(sa);
    fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
        let mut raw = [0u32; LOWP_N];
        mem.load_u32(dst_id, dx, dy, count, &mut raw);
        let (mut dr, mut dg, mut db, mut da) =
            ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
        from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
        for i in 0..LOWP_N {
            dr[i] = sr.wrapping_add(div255_accurate(dr[i].wrapping_mul(ia)));
            dg[i] = sg.wrapping_add(div255_accurate(dg[i].wrapping_mul(ia)));
            db[i] = sb.wrapping_add(div255_accurate(db[i].wrapping_mul(ia)));
            da[i] = sa.wrapping_add(div255_accurate(da[i].wrapping_mul(ia)));
        }
        to_8888(&dr, &dg, &db, &da, &mut raw);
        mem.store_u32(out_id, dx, dy, count, &raw);
    });
}

#[inline(always)]
fn fast_const_srcover_rgba_8888<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
    mem_id: usize,
    rgba: [u16; 4],
) {
    let (sr, sg, sb, sa) = (rgba[0], rgba[1], rgba[2], rgba[3]);
    if sa == 255 {
        fast_const_store_8888(x0, y0, xlimit, ylimit, mem, mem_id, rgba);
        return;
    }
    let ia = inv(sa);
    fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
        let mut raw = [0u32; LOWP_N];
        mem.load_u32(mem_id, dx, dy, count, &mut raw);
        let (mut dr, mut dg, mut db, mut da) =
            ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
        from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
        for i in 0..LOWP_N {
            dr[i] = sr.wrapping_add(div255(dr[i].wrapping_mul(ia)));
            dg[i] = sg.wrapping_add(div255(dg[i].wrapping_mul(ia)));
            db[i] = sb.wrapping_add(div255(db[i].wrapping_mul(ia)));
            da[i] = sa.wrapping_add(div255(da[i].wrapping_mul(ia)));
        }
        to_8888(&dr, &dg, &db, &da, &mut raw);
        mem.store_u32(mem_id, dx, dy, count, &raw);
    });
}

/// Tight register-resident fast paths for the most frequent 2D/Lottie/SVG/PDF `lowp` pipelines.
/// Uses the exact same `math::*` primitives as `exec_stage` for 100% bit-exact parity.
#[inline(always)]
fn try_run_fast_lowp<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) -> bool {
    // Constant-color fills and blends (`UniformColor`, `BlackColor`, `WhiteColor`),
    // with optional leading `Clamp01` (emitted by Skia right after color stages).
    if let Some(mut rgba) = stages.first().copied().and_then(const_color_stage) {
        let mut rest = &stages[1..];
        if matches!(rest.first(), Some(LowpStage::Clamp01)) {
            rgba = [
                rgba[0].min(255),
                rgba[1].min(255),
                rgba[2].min(255),
                rgba[3].min(255),
            ];
            rest = &rest[1..];
        }
        match rest {
            [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                fast_const_srcover_8888(x0, y0, xlimit, ylimit, mem, *dst_id, *out_id, rgba);
                return true;
            }
            [LowpStage::Scale1Float(f), LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Scale1Float(f), LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                let c = from_float(*f);
                let scaled = [
                    div255(rgba[0].wrapping_mul(c)),
                    div255(rgba[1].wrapping_mul(c)),
                    div255(rgba[2].wrapping_mul(c)),
                    div255(rgba[3].wrapping_mul(c)),
                ];
                fast_const_srcover_8888(x0, y0, xlimit, ylimit, mem, *dst_id, *out_id, scaled);
                return true;
            }
            [LowpStage::ScaleU8 { mem_id: mask_id }, LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::ScaleU8 { mem_id: mask_id }, LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                let (sr, sg, sb, sa) = (rgba[0], rgba[1], rgba[2], rgba[3]);
                let (mask_id, dst_id, out_id) = (*mask_id, *dst_id, *out_id);
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut cov = [0u16; LOWP_N];
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u8(mask_id, dx, dy, count, &mut cov);
                    mem.load_u32(dst_id, dx, dy, count, &mut raw);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        let ci = cov[i];
                        let r = div255(sr.wrapping_mul(ci));
                        let g = div255(sg.wrapping_mul(ci));
                        let b = div255(sb.wrapping_mul(ci));
                        let a = div255(sa.wrapping_mul(ci));
                        let ia = inv(a);
                        dr[i] = r.wrapping_add(div255_accurate(dr[i].wrapping_mul(ia)));
                        dg[i] = g.wrapping_add(div255_accurate(dg[i].wrapping_mul(ia)));
                        db[i] = b.wrapping_add(div255_accurate(db[i].wrapping_mul(ia)));
                        da[i] = a.wrapping_add(div255_accurate(da[i].wrapping_mul(ia)));
                    }
                    to_8888(&dr, &dg, &db, &da, &mut raw);
                    mem.store_u32(out_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::LerpU8 { mem_id: mask_id }, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::LerpU8 { mem_id: mask_id }, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                let (sr, sg, sb, sa) = (rgba[0], rgba[1], rgba[2], rgba[3]);
                let (dst_id, mask_id, out_id) = (*dst_id, *mask_id, *out_id);
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut cov = [0u16; LOWP_N];
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(dst_id, dx, dy, count, &mut raw);
                    mem.load_u8(mask_id, dx, dy, count, &mut cov);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        let c = cov[i];
                        dr[i] = lerp(dr[i], sr, c);
                        dg[i] = lerp(dg[i], sg, c);
                        db[i] = lerp(db[i], sb, c);
                        da[i] = lerp(da[i], sa, c);
                    }
                    to_8888(&dr, &dg, &db, &da, &mut raw);
                    mem.store_u32(out_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::Lerp1Float(f), LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::Lerp1Float(f), LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                let c = from_float(*f);
                let ic = inv(c);
                let src_r = rgba[0].wrapping_mul(c);
                let src_g = rgba[1].wrapping_mul(c);
                let src_b = rgba[2].wrapping_mul(c);
                let src_a = rgba[3].wrapping_mul(c);
                let (dst_id, out_id) = (*dst_id, *out_id);
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(dst_id, dx, dy, count, &mut raw);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        dr[i] = div255(dr[i].wrapping_mul(ic).wrapping_add(src_r));
                        dg[i] = div255(dg[i].wrapping_mul(ic).wrapping_add(src_g));
                        db[i] = div255(db[i].wrapping_mul(ic).wrapping_add(src_b));
                        da[i] = div255(da[i].wrapping_mul(ic).wrapping_add(src_a));
                    }
                    to_8888(&dr, &dg, &db, &da, &mut raw);
                    mem.store_u32(out_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::SrcOverRgba8888 { mem_id }] => {
                fast_const_srcover_rgba_8888(x0, y0, xlimit, ylimit, mem, *mem_id, rgba);
                return true;
            }
            [LowpStage::Scale1Float(f), LowpStage::SrcOverRgba8888 { mem_id }] => {
                let c = from_float(*f);
                let scaled = [
                    div255(rgba[0].wrapping_mul(c)),
                    div255(rgba[1].wrapping_mul(c)),
                    div255(rgba[2].wrapping_mul(c)),
                    div255(rgba[3].wrapping_mul(c)),
                ];
                fast_const_srcover_rgba_8888(x0, y0, xlimit, ylimit, mem, *mem_id, scaled);
                return true;
            }
            [LowpStage::ScaleU8 { mem_id: mask_id }, LowpStage::SrcOverRgba8888 { mem_id: dst_id }] => {
                let (sr, sg, sb, sa) = (rgba[0], rgba[1], rgba[2], rgba[3]);
                let (mask_id, dst_id) = (*mask_id, *dst_id);
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut cov = [0u16; LOWP_N];
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u8(mask_id, dx, dy, count, &mut cov);
                    mem.load_u32(dst_id, dx, dy, count, &mut raw);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        let ci = cov[i];
                        let r = div255(sr.wrapping_mul(ci));
                        let g = div255(sg.wrapping_mul(ci));
                        let b = div255(sb.wrapping_mul(ci));
                        let a = div255(sa.wrapping_mul(ci));
                        let ia = inv(a);
                        dr[i] = r.wrapping_add(div255(dr[i].wrapping_mul(ia)));
                        dg[i] = g.wrapping_add(div255(dg[i].wrapping_mul(ia)));
                        db[i] = b.wrapping_add(div255(db[i].wrapping_mul(ia)));
                        da[i] = a.wrapping_add(div255(da[i].wrapping_mul(ia)));
                    }
                    to_8888(&dr, &dg, &db, &da, &mut raw);
                    mem.store_u32(dst_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::Store8888 { mem_id }] => {
                fast_const_store_8888(x0, y0, xlimit, ylimit, mem, *mem_id, rgba);
                return true;
            }
            _ => {}
        }
    }

    // `Load8888` blit, swizzle, opaque-force, and `SrcOver` pipelines.
    if let Some(&LowpStage::Load8888 { mem_id: src_id }) = stages.first() {
        let mut rest = &stages[1..];
        if matches!(rest.first(), Some(LowpStage::Clamp01)) {
            rest = &rest[1..];
        }
        match rest {
            [LowpStage::Store8888 { mem_id: dst_id }] => {
                let dst_id = *dst_id;
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut raw);
                    mem.store_u32(dst_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::SwapRb, LowpStage::Store8888 { mem_id: dst_id }] => {
                let dst_id = *dst_id;
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut raw);
                    for p in &mut raw {
                        let v = *p;
                        *p = (v & 0xff00_ff00)
                            | ((v & 0x00ff_0000) >> 16)
                            | ((v & 0x0000_00ff) << 16);
                    }
                    mem.store_u32(dst_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::ForceOpaque, LowpStage::Store8888 { mem_id: dst_id }] => {
                let dst_id = *dst_id;
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut raw);
                    for p in &mut raw {
                        *p |= 0xff00_0000;
                    }
                    mem.store_u32(dst_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::SwapRb, LowpStage::ForceOpaque, LowpStage::Store8888 { mem_id: dst_id }]
            | [LowpStage::ForceOpaque, LowpStage::SwapRb, LowpStage::Store8888 { mem_id: dst_id }] =>
            {
                let dst_id = *dst_id;
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut raw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut raw);
                    for p in &mut raw {
                        let v = *p;
                        *p = (v & 0x0000_ff00)
                            | ((v & 0x00ff_0000) >> 16)
                            | ((v & 0x0000_00ff) << 16)
                            | 0xff00_0000;
                    }
                    mem.store_u32(dst_id, dx, dy, count, &raw);
                });
                return true;
            }
            [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                let (dst_id, out_id) = (*dst_id, *out_id);
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut sraw = [0u32; LOWP_N];
                    let mut draw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut sraw);
                    mem.load_u32(dst_id, dx, dy, count, &mut draw);
                    let (mut sr, mut sg, mut sb, mut sa) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&sraw, &mut sr, &mut sg, &mut sb, &mut sa);
                    from_8888(&draw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        let ia = inv(sa[i]);
                        sr[i] = sr[i].wrapping_add(div255_accurate(dr[i].wrapping_mul(ia)));
                        sg[i] = sg[i].wrapping_add(div255_accurate(dg[i].wrapping_mul(ia)));
                        sb[i] = sb[i].wrapping_add(div255_accurate(db[i].wrapping_mul(ia)));
                        sa[i] = sa[i].wrapping_add(div255_accurate(da[i].wrapping_mul(ia)));
                    }
                    to_8888(&sr, &sg, &sb, &sa, &mut draw);
                    mem.store_u32(out_id, dx, dy, count, &draw);
                });
                return true;
            }
            [LowpStage::SrcOverRgba8888 { mem_id: dst_id }] => {
                let dst_id = *dst_id;
                fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                    let mut sraw = [0u32; LOWP_N];
                    let mut draw = [0u32; LOWP_N];
                    mem.load_u32(src_id, dx, dy, count, &mut sraw);
                    mem.load_u32(dst_id, dx, dy, count, &mut draw);
                    let (mut sr, mut sg, mut sb, mut sa) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    let (mut dr, mut dg, mut db, mut da) =
                        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
                    from_8888(&sraw, &mut sr, &mut sg, &mut sb, &mut sa);
                    from_8888(&draw, &mut dr, &mut dg, &mut db, &mut da);
                    for i in 0..LOWP_N {
                        let ia = inv(sa[i]);
                        sr[i] = sr[i].wrapping_add(div255(dr[i].wrapping_mul(ia)));
                        sg[i] = sg[i].wrapping_add(div255(dg[i].wrapping_mul(ia)));
                        sb[i] = sb[i].wrapping_add(div255(db[i].wrapping_mul(ia)));
                        sa[i] = sa[i].wrapping_add(div255(da[i].wrapping_mul(ia)));
                    }
                    to_8888(&sr, &sg, &sb, &sa, &mut draw);
                    mem.store_u32(dst_id, dx, dy, count, &draw);
                });
                return true;
            }
            _ => {}
        }
    }

    // `LoadA8` and `LoadRg88` pixel-conversion fast paths (PDF/mask workloads).
    match stages {
        [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::AlphaToGray, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::Clamp01, LowpStage::AlphaToGray, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::AlphaToGray, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::AlphaToGray, LowpStage::SwapRb, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::AlphaToGray, LowpStage::ForceOpaque, LowpStage::Store8888 { mem_id: dst_id }] =>
        {
            let (src_id, dst_id) = (*src_id, *dst_id);
            fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                let mut a = [0u16; LOWP_N];
                let mut raw = [0u32; LOWP_N];
                mem.load_u8(src_id, dx, dy, count, &mut a);
                for i in 0..LOWP_N {
                    let v = a[i] as u32;
                    raw[i] = v | (v << 8) | (v << 16) | 0xff00_0000;
                }
                mem.store_u32(dst_id, dx, dy, count, &raw);
            });
            true
        }
        [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadA8 { mem_id: src_id }, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: dst_id }] =>
        {
            let (src_id, dst_id) = (*src_id, *dst_id);
            fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                let mut a = [0u16; LOWP_N];
                let mut raw = [0u32; LOWP_N];
                mem.load_u8(src_id, dx, dy, count, &mut a);
                for i in 0..LOWP_N {
                    raw[i] = (a[i] as u32) << 24;
                }
                mem.store_u32(dst_id, dx, dy, count, &raw);
            });
            true
        }
        [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::ForceOpaque, LowpStage::Store8888 { mem_id: dst_id }] =>
        {
            let (src_id, dst_id) = (*src_id, *dst_id);
            fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                let mut rg = [0u16; LOWP_N];
                let mut raw = [0u32; LOWP_N];
                mem.load_u16(src_id, dx, dy, count, &mut rg);
                for i in 0..LOWP_N {
                    raw[i] = (rg[i] as u32) | 0xff00_0000;
                }
                mem.store_u32(dst_id, dx, dy, count, &raw);
            });
            true
        }
        [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::SwapRb, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::SwapRb, LowpStage::ForceOpaque, LowpStage::Store8888 { mem_id: dst_id }]
        | [LowpStage::LoadRg88 { mem_id: src_id }, LowpStage::ForceOpaque, LowpStage::SwapRb, LowpStage::Store8888 { mem_id: dst_id }] =>
        {
            let (src_id, dst_id) = (*src_id, *dst_id);
            fast_rect!(x0, y0, xlimit, ylimit, mem, |dx, dy, count| {
                let mut rg = [0u16; LOWP_N];
                let mut raw = [0u32; LOWP_N];
                mem.load_u16(src_id, dx, dy, count, &mut rg);
                for i in 0..LOWP_N {
                    let v = rg[i] as u32;
                    raw[i] = ((v & 0xff) << 16) | (v & 0xff00) | 0xff00_0000;
                }
                mem.store_u32(dst_id, dx, dy, count, &raw);
            });
            true
        }
        _ => false,
    }
}

/// Execute all `stages` for a single chunk of `count` (`1..=16`) pixels starting at `(dx, dy)`.
#[inline]
pub fn run_chunk<M: LowpMemory>(
    dx: usize,
    dy: usize,
    count: usize,
    stages: &[LowpStage],
    mem: &mut M,
    regs: &mut LowpRegs,
) {
    #[cfg(target_arch = "x86_64")]
    {
        let mut dmem = DynLowpMem(mem);
        for &stage in stages {
            exec_stage_scalar_dyn(stage, dx, dy, count, &mut dmem, regs);
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        for &stage in stages {
            exec_stage::<false, _>(stage, dx, dy, count, mem, regs);
        }
    }
}

#[cold]
#[inline(never)]
fn for_each_lane(n: usize, f: &mut dyn FnMut(usize)) {
    for i in 0..n {
        f(i);
    }
}

macro_rules! lowp_lanes {
    ($cold:expr, |$i:ident| $body:block) => {
        if $cold {
            for_each_lane(LOWP_N, &mut |$i| $body);
        } else {
            for $i in 0..LOWP_N $body
        }
    };
}

#[cold]
#[inline(never)]
fn exec_blend_scalar_lowp(
    regs: &mut LowpRegs,
    ch_fn: fn(u16, u16, u16, u16) -> u16,
    srcover_alpha: bool,
) {
    let n = core::hint::black_box(&mut regs.r[..]).len();
    for i in 0..n {
        let sa = regs.a[i];
        let da = regs.da[i];
        regs.r[i] = ch_fn(regs.r[i], regs.dr[i], sa, da);
        regs.g[i] = ch_fn(regs.g[i], regs.dg[i], sa, da);
        regs.b[i] = ch_fn(regs.b[i], regs.db[i], sa, da);
        regs.a[i] = if srcover_alpha {
            sa.wrapping_add(div255(da.wrapping_mul(inv(sa))))
        } else {
            ch_fn(sa, da, sa, da)
        };
    }
}

#[inline(always)]
fn exec_stage<const COLD_SCALAR: bool, M: LowpMemory>(
    stage: LowpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut M,
    regs: &mut LowpRegs,
) {
    match stage {
        // ~~~~~~ Register moves / clamps / premul / color setup ~~~~~~
        LowpStage::MoveSrcDst => {
            regs.dr = regs.r;
            regs.dg = regs.g;
            regs.db = regs.b;
            regs.da = regs.a;
        }
        LowpStage::MoveDstSrc => {
            regs.r = regs.dr;
            regs.g = regs.dg;
            regs.b = regs.db;
            regs.a = regs.da;
        }
        LowpStage::SwapSrcDst => {
            core::mem::swap(&mut regs.r, &mut regs.dr);
            core::mem::swap(&mut regs.g, &mut regs.dg);
            core::mem::swap(&mut regs.b, &mut regs.db);
            core::mem::swap(&mut regs.a, &mut regs.da);
        }
        LowpStage::Clamp01 => {
            lowp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = regs.r[i].min(255);
                regs.g[i] = regs.g[i].min(255);
                regs.b[i] = regs.b[i].min(255);
                regs.a[i] = regs.a[i].min(255);
            });
        }
        LowpStage::ClampA01 => {
            lowp_lanes!(COLD_SCALAR, |i| {
                regs.a[i] = regs.a[i].min(255);
            });
        }
        LowpStage::ClampGamut => {
            lowp_lanes!(COLD_SCALAR, |i| {
                let a = regs.a[i].min(255);
                regs.a[i] = a;
                regs.r[i] = regs.r[i].min(a);
                regs.g[i] = regs.g[i].min(a);
                regs.b[i] = regs.b[i].min(a);
            });
        }
        LowpStage::Premul => {
            lowp_lanes!(COLD_SCALAR, |i| {
                let a = regs.a[i];
                regs.r[i] = div255_accurate(regs.r[i].wrapping_mul(a));
                regs.g[i] = div255_accurate(regs.g[i].wrapping_mul(a));
                regs.b[i] = div255_accurate(regs.b[i].wrapping_mul(a));
            });
        }
        LowpStage::PremulDst => {
            lowp_lanes!(COLD_SCALAR, |i| {
                let da = regs.da[i];
                regs.dr[i] = div255_accurate(regs.dr[i].wrapping_mul(da));
                regs.dg[i] = div255_accurate(regs.dg[i].wrapping_mul(da));
                regs.db[i] = div255_accurate(regs.db[i].wrapping_mul(da));
            });
        }
        LowpStage::ForceOpaque => {
            regs.a = [255; LOWP_N];
        }
        LowpStage::ForceOpaqueDst => {
            regs.da = [255; LOWP_N];
        }
        LowpStage::SetRgb(rgb) => {
            regs.r = [from_float(rgb[0]); LOWP_N];
            regs.g = [from_float(rgb[1]); LOWP_N];
            regs.b = [from_float(rgb[2]); LOWP_N];
        }
        LowpStage::SwapRb => {
            core::mem::swap(&mut regs.r, &mut regs.b);
        }
        LowpStage::SwapRbDst => {
            core::mem::swap(&mut regs.dr, &mut regs.db);
        }
        LowpStage::BlackColor => {
            regs.r = [0; LOWP_N];
            regs.g = [0; LOWP_N];
            regs.b = [0; LOWP_N];
            regs.a = [255; LOWP_N];
        }
        LowpStage::WhiteColor => {
            regs.r = [255; LOWP_N];
            regs.g = [255; LOWP_N];
            regs.b = [255; LOWP_N];
            regs.a = [255; LOWP_N];
        }
        LowpStage::UniformColor(rgba) => {
            regs.r = [rgba[0]; LOWP_N];
            regs.g = [rgba[1]; LOWP_N];
            regs.b = [rgba[2]; LOWP_N];
            regs.a = [rgba[3]; LOWP_N];
        }
        LowpStage::UniformColorDst(rgba) => {
            regs.dr = [rgba[0]; LOWP_N];
            regs.dg = [rgba[1]; LOWP_N];
            regs.db = [rgba[2]; LOWP_N];
            regs.da = [rgba[3]; LOWP_N];
        }

        // ~~~~~~ Geometry seed & matrices ~~~~~~
        LowpStage::SeedShader => {
            let fdx = (dx as i32) as f32;
            let fdy = (dy as i32) as f32 + 0.5f32;
            let mut x = [0.0f32; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = fdx + SEED_IOTA[i];
            });
            let y = [fdy; LOWP_N];
            split_f32(&x, &mut regs.r, &mut regs.g);
            split_f32(&y, &mut regs.b, &mut regs.a);
        }
        LowpStage::MatrixTranslate(m) => {
            let mut x = join_f32(&regs.r, &regs.g);
            let mut y = join_f32(&regs.b, &regs.a);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] += m[0];
                y[i] += m[1];
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
            split_f32(&y, &mut regs.b, &mut regs.a);
        }
        LowpStage::MatrixScaleTranslate(m) => {
            let mut x = join_f32(&regs.r, &regs.g);
            let mut y = join_f32(&regs.b, &regs.a);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = mad(x[i], m[0], m[2]);
                y[i] = mad(y[i], m[1], m[3]);
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
            split_f32(&y, &mut regs.b, &mut regs.a);
        }
        LowpStage::Matrix2x3(m) => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let mut nx = [0.0f32; LOWP_N];
            let mut ny = [0.0f32; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                nx[i] = mad(x[i], m[0], mad(y[i], m[1], m[2]));
                ny[i] = mad(x[i], m[3], mad(y[i], m[4], m[5]));
            });
            split_f32(&nx, &mut regs.r, &mut regs.g);
            split_f32(&ny, &mut regs.b, &mut regs.a);
        }
        LowpStage::MatrixPerspective(m) => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let mut px = [0.0f32; LOWP_N];
            let mut py = [0.0f32; LOWP_N];
            let mut pz = [0.0f32; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                px[i] = mad(x[i], m[0], mad(y[i], m[1], m[2]));
                py[i] = mad(x[i], m[3], mad(y[i], m[4], m[5]));
                pz[i] = mad(x[i], m[6], mad(y[i], m[7], m[8]));
            });
            let inv_z = mem.rcp_precise(&pz);
            let mut nx = [0.0f32; LOWP_N];
            let mut ny = [0.0f32; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                nx[i] = px[i] * inv_z[i];
                ny[i] = py[i] * inv_z[i];
            });
            split_f32(&nx, &mut regs.r, &mut regs.g);
            split_f32(&ny, &mut regs.b, &mut regs.a);
        }

        // ~~~~~~ 8-bit / 16-bit / 32-bit loads, stores, gathers ~~~~~~
        LowpStage::LoadA8 { mem_id } => {
            regs.r = [0; LOWP_N];
            regs.g = [0; LOWP_N];
            regs.b = [0; LOWP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut regs.a);
        }
        LowpStage::LoadA8Dst { mem_id } => {
            regs.dr = [0; LOWP_N];
            regs.dg = [0; LOWP_N];
            regs.db = [0; LOWP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut regs.da);
        }
        LowpStage::StoreA8 { mem_id } => {
            mem.store_u8(mem_id, dx, dy, count, &regs.a);
        }
        LowpStage::GatherA8 { gather_id } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &x, &y, count);
            regs.r = [0; LOWP_N];
            regs.g = [0; LOWP_N];
            regs.b = [0; LOWP_N];
            mem.gather_u8(gather_id, &ix, count, &mut regs.a);
        }
        LowpStage::StoreR8 { mem_id } => {
            mem.store_u8(mem_id, dx, dy, count, &regs.r);
        }

        LowpStage::Load565 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_565(&raw, &mut regs.r, &mut regs.g, &mut regs.b);
            regs.a = [255; LOWP_N];
        }
        LowpStage::Load565Dst { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_565(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db);
            regs.da = [255; LOWP_N];
        }
        LowpStage::Store565 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            to_565(&regs.r, &regs.g, &regs.b, &mut raw);
            mem.store_u16(mem_id, dx, dy, count, &raw);
        }
        LowpStage::Gather565 { gather_id } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &x, &y, count);
            let mut raw = [0u16; LOWP_N];
            mem.gather_u16(gather_id, &ix, count, &mut raw);
            from_565(&raw, &mut regs.r, &mut regs.g, &mut regs.b);
            regs.a = [255; LOWP_N];
        }

        LowpStage::Load4444 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_4444(&raw, &mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a);
        }
        LowpStage::Load4444Dst { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_4444(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db, &mut regs.da);
        }
        LowpStage::Store4444 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            to_4444(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u16(mem_id, dx, dy, count, &raw);
        }
        LowpStage::Gather4444 { gather_id } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &x, &y, count);
            let mut raw = [0u16; LOWP_N];
            mem.gather_u16(gather_id, &ix, count, &mut raw);
            from_4444(&raw, &mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a);
        }

        LowpStage::Load8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut raw);
            from_8888(&raw, &mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a);
        }
        LowpStage::Load8888Dst { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut raw);
            from_8888(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db, &mut regs.da);
        }
        LowpStage::Store8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            to_8888(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u32(mem_id, dx, dy, count, &raw);
        }
        LowpStage::Gather8888 { gather_id } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &x, &y, count);
            let mut raw = [0u32; LOWP_N];
            mem.gather_u32(gather_id, &ix, count, &mut raw);
            from_8888(&raw, &mut regs.r, &mut regs.g, &mut regs.b, &mut regs.a);
        }

        LowpStage::LoadRg88 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_88(&raw, &mut regs.r, &mut regs.g);
            regs.b = [0; LOWP_N];
            regs.a = [255; LOWP_N];
        }
        LowpStage::LoadRg88Dst { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            from_88(&raw, &mut regs.dr, &mut regs.dg);
            regs.db = [0; LOWP_N];
            regs.da = [255; LOWP_N];
        }
        LowpStage::StoreRg88 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            to_88(&regs.r, &regs.g, &mut raw);
            mem.store_u16(mem_id, dx, dy, count, &raw);
        }
        LowpStage::GatherRg88 { gather_id } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let desc = mem.gather_desc(gather_id);
            let ix = compute_gather_indices(&desc, &x, &y, count);
            let mut raw = [0u16; LOWP_N];
            mem.gather_u16(gather_id, &ix, count, &mut raw);
            from_88(&raw, &mut regs.r, &mut regs.g);
            regs.b = [0; LOWP_N];
            regs.a = [255; LOWP_N];
        }

        // ~~~~~~ Gray / red / luma conversions ~~~~~~
        LowpStage::AlphaToGray => {
            regs.r = regs.a;
            regs.g = regs.a;
            regs.b = regs.a;
            regs.a = [255; LOWP_N];
        }
        LowpStage::AlphaToGrayDst => {
            regs.dr = regs.da;
            regs.dg = regs.da;
            regs.db = regs.da;
            regs.da = [255; LOWP_N];
        }
        LowpStage::AlphaToRed => {
            regs.r = regs.a;
            regs.a = [255; LOWP_N];
        }
        LowpStage::AlphaToRedDst => {
            regs.dr = regs.da;
            regs.da = [255; LOWP_N];
        }
        LowpStage::Bt709LuminanceOrLumaToAlpha => {
            lowp_lanes!(COLD_SCALAR, |i| {
                let luma = regs.r[i]
                    .wrapping_mul(54)
                    .wrapping_add(regs.g[i].wrapping_mul(183))
                    .wrapping_add(regs.b[i].wrapping_mul(19))
                    >> 8;
                regs.a[i] = luma;
                regs.r[i] = 0;
                regs.g[i] = 0;
                regs.b[i] = 0;
            });
        }
        LowpStage::Bt709LuminanceOrLumaToRgb => {
            lowp_lanes!(COLD_SCALAR, |i| {
                let luma = regs.r[i]
                    .wrapping_mul(54)
                    .wrapping_add(regs.g[i].wrapping_mul(183))
                    .wrapping_add(regs.b[i].wrapping_mul(19))
                    >> 8;
                regs.r[i] = luma;
                regs.g[i] = luma;
                regs.b[i] = luma;
            });
        }

        // ~~~~~~ Bilinear clamped 8888 sampling ~~~~~~
        LowpStage::BilerpClamp8888 { gather_id } => {
            bilerp_clamp_8888_scalar_dyn(mem, gather_id, count, regs, false);
        }
        LowpStage::BilerpClamp8888UniformY { gather_id } => {
            bilerp_clamp_8888_scalar_dyn(mem, gather_id, count, regs, true);
        }

        // ~~~~~~ Scratch register loads/stores ~~~~~~
        LowpStage::LoadSrc { scratch_id } => {
            mem.load_scratch_4(
                scratch_id,
                &mut regs.r,
                &mut regs.g,
                &mut regs.b,
                &mut regs.a,
            );
        }
        LowpStage::StoreSrc { scratch_id } => {
            mem.store_scratch_4(scratch_id, &regs.r, &regs.g, &regs.b, &regs.a);
        }
        LowpStage::StoreSrcA { scratch_id } => {
            mem.store_scratch_1(scratch_id, &regs.a);
        }
        LowpStage::LoadDst { scratch_id } => {
            mem.load_scratch_4(
                scratch_id,
                &mut regs.dr,
                &mut regs.dg,
                &mut regs.db,
                &mut regs.da,
            );
        }
        LowpStage::StoreDst { scratch_id } => {
            mem.store_scratch_4(scratch_id, &regs.dr, &regs.dg, &regs.db, &regs.da);
        }

        // ~~~~~~ Coverage scales / lerps ~~~~~~
        LowpStage::ScaleU8 { mem_id } => {
            let mut c = [0u16; LOWP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut c);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ci = c[i];
                regs.r[i] = div255(regs.r[i].wrapping_mul(ci));
                regs.g[i] = div255(regs.g[i].wrapping_mul(ci));
                regs.b[i] = div255(regs.b[i].wrapping_mul(ci));
                regs.a[i] = div255(regs.a[i].wrapping_mul(ci));
            });
        }
        LowpStage::LerpU8 { mem_id } => {
            let mut c = [0u16; LOWP_N];
            mem.load_u8(mem_id, dx, dy, count, &mut c);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ci = c[i];
                regs.r[i] = lerp(regs.dr[i], regs.r[i], ci);
                regs.g[i] = lerp(regs.dg[i], regs.g[i], ci);
                regs.b[i] = lerp(regs.db[i], regs.b[i], ci);
                regs.a[i] = lerp(regs.da[i], regs.a[i], ci);
            });
        }
        LowpStage::Scale565 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            let mut cr = [0u16; LOWP_N];
            let mut cg = [0u16; LOWP_N];
            let mut cb = [0u16; LOWP_N];
            from_565(&raw, &mut cr, &mut cg, &mut cb);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ca = alpha_coverage_from_rgb_coverage(
                    regs.a[i], regs.da[i], cr[i], cg[i], cb[i],
                );
                regs.r[i] = div255(regs.r[i].wrapping_mul(cr[i]));
                regs.g[i] = div255(regs.g[i].wrapping_mul(cg[i]));
                regs.b[i] = div255(regs.b[i].wrapping_mul(cb[i]));
                regs.a[i] = div255(regs.a[i].wrapping_mul(ca));
            });
        }
        LowpStage::Lerp565 { mem_id } => {
            let mut raw = [0u16; LOWP_N];
            mem.load_u16(mem_id, dx, dy, count, &mut raw);
            let mut cr = [0u16; LOWP_N];
            let mut cg = [0u16; LOWP_N];
            let mut cb = [0u16; LOWP_N];
            from_565(&raw, &mut cr, &mut cg, &mut cb);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ca = alpha_coverage_from_rgb_coverage(
                    regs.a[i], regs.da[i], cr[i], cg[i], cb[i],
                );
                regs.r[i] = lerp(regs.dr[i], regs.r[i], cr[i]);
                regs.g[i] = lerp(regs.dg[i], regs.g[i], cg[i]);
                regs.b[i] = lerp(regs.db[i], regs.b[i], cb[i]);
                regs.a[i] = lerp(regs.da[i], regs.a[i], ca);
            });
        }
        LowpStage::Scale1Float(f) => {
            let c = from_float(f);
            lowp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = div255(regs.r[i].wrapping_mul(c));
                regs.g[i] = div255(regs.g[i].wrapping_mul(c));
                regs.b[i] = div255(regs.b[i].wrapping_mul(c));
                regs.a[i] = div255(regs.a[i].wrapping_mul(c));
            });
        }
        LowpStage::Lerp1Float(f) => {
            let c = from_float(f);
            lowp_lanes!(COLD_SCALAR, |i| {
                regs.r[i] = lerp(regs.dr[i], regs.r[i], c);
                regs.g[i] = lerp(regs.dg[i], regs.g[i], c);
                regs.b[i] = lerp(regs.db[i], regs.b[i], c);
                regs.a[i] = lerp(regs.da[i], regs.a[i], c);
            });
        }
        LowpStage::ScaleNative { scratch_id } => {
            let mut c = [0u16; LOWP_N];
            mem.load_scratch_1(scratch_id, &mut c);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ci = c[i];
                regs.r[i] = div255(regs.r[i].wrapping_mul(ci));
                regs.g[i] = div255(regs.g[i].wrapping_mul(ci));
                regs.b[i] = div255(regs.b[i].wrapping_mul(ci));
                regs.a[i] = div255(regs.a[i].wrapping_mul(ci));
            });
        }
        LowpStage::LerpNative { scratch_id } => {
            let mut c = [0u16; LOWP_N];
            mem.load_scratch_1(scratch_id, &mut c);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ci = c[i];
                regs.r[i] = lerp(regs.dr[i], regs.r[i], ci);
                regs.g[i] = lerp(regs.dg[i], regs.g[i], ci);
                regs.b[i] = lerp(regs.db[i], regs.b[i], ci);
                regs.a[i] = lerp(regs.da[i], regs.a[i], ci);
            });
        }

        // ~~~~~~ Blend modes ~~~~~~
        LowpStage::DstATop => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::dstatop_channel, false);
            } else {
                blend::blend_dstatop(regs);
            }
        }
        LowpStage::DstIn => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::dstin_channel, false);
            } else {
                blend::blend_dstin(regs);
            }
        }
        LowpStage::DstOut => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::dstout_channel, false);
            } else {
                blend::blend_dstout(regs);
            }
        }
        LowpStage::DstOver => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::dstover_channel, false);
            } else {
                blend::blend_dstover(regs);
            }
        }
        LowpStage::SrcATop => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::srcatop_channel, false);
            } else {
                blend::blend_srcatop(regs);
            }
        }
        LowpStage::SrcIn => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::srcin_channel, false);
            } else {
                blend::blend_srcin(regs);
            }
        }
        LowpStage::SrcOut => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::srcout_channel, false);
            } else {
                blend::blend_srcout(regs);
            }
        }
        LowpStage::SrcOver => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::srcover_channel, false);
            } else {
                blend::blend_srcover(regs);
            }
        }
        LowpStage::Clear => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::clear_channel, false);
            } else {
                blend::blend_clear(regs);
            }
        }
        LowpStage::Modulate => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::modulate_channel, false);
            } else {
                blend::blend_modulate(regs);
            }
        }
        LowpStage::Multiply => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::multiply_channel, false);
            } else {
                blend::blend_multiply(regs);
            }
        }
        LowpStage::Plus => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::plus_channel, false);
            } else {
                blend::blend_plus(regs);
            }
        }
        LowpStage::Screen => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::screen_channel, false);
            } else {
                blend::blend_screen(regs);
            }
        }
        LowpStage::Xor => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::xor_channel, false);
            } else {
                blend::blend_xor(regs);
            }
        }
        LowpStage::Darken => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::darken_channel, true);
            } else {
                blend::blend_darken(regs);
            }
        }
        LowpStage::Difference => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::difference_channel, true);
            } else {
                blend::blend_difference(regs);
            }
        }
        LowpStage::Exclusion => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::exclusion_channel, true);
            } else {
                blend::blend_exclusion(regs);
            }
        }
        LowpStage::HardLight => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::hardlight_channel, true);
            } else {
                blend::blend_hardlight(regs);
            }
        }
        LowpStage::Lighten => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::lighten_channel, true);
            } else {
                blend::blend_lighten(regs);
            }
        }
        LowpStage::Overlay => {
            if COLD_SCALAR {
                exec_blend_scalar_lowp(regs, blend::overlay_channel, true);
            } else {
                blend::blend_overlay(regs);
            }
        }

        // ~~~~~~ Compound srcover_rgba_8888 ~~~~~~
        LowpStage::SrcOverRgba8888 { mem_id } => {
            let mut raw = [0u32; LOWP_N];
            mem.load_u32(mem_id, dx, dy, count, &mut raw);
            from_8888(&raw, &mut regs.dr, &mut regs.dg, &mut regs.db, &mut regs.da);
            lowp_lanes!(COLD_SCALAR, |i| {
                let ia = inv(regs.a[i]);
                regs.r[i] = regs.r[i].wrapping_add(div255(regs.dr[i].wrapping_mul(ia)));
                regs.g[i] = regs.g[i].wrapping_add(div255(regs.dg[i].wrapping_mul(ia)));
                regs.b[i] = regs.b[i].wrapping_add(div255(regs.db[i].wrapping_mul(ia)));
                regs.a[i] = regs.a[i].wrapping_add(div255(regs.da[i].wrapping_mul(ia)));
            });
            to_8888(&regs.r, &regs.g, &regs.b, &regs.a, &mut raw);
            mem.store_u32(mem_id, dx, dy, count, &raw);
        }

        // ~~~~~~ Decal & tile clamping ~~~~~~
        LowpStage::DecalX {
            scratch_id,
            limit_x,
        } => {
            let x = join_f32(&regs.r, &regs.g);
            let mut mask = [0u16; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                mask[i] = if 0.0f32 <= x[i] && x[i] < limit_x {
                    0xFFFF
                } else {
                    0
                };
            });
            mem.store_scratch_1(scratch_id, &mask);
        }
        LowpStage::DecalY {
            scratch_id,
            limit_y,
        } => {
            let y = join_f32(&regs.b, &regs.a);
            let mut mask = [0u16; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                mask[i] = if 0.0f32 <= y[i] && y[i] < limit_y {
                    0xFFFF
                } else {
                    0
                };
            });
            mem.store_scratch_1(scratch_id, &mask);
        }
        LowpStage::DecalXAndY {
            scratch_id,
            limit_x,
            limit_y,
        } => {
            let x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            let mut mask = [0u16; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                mask[i] = if 0.0f32 <= x[i] && x[i] < limit_x && 0.0f32 <= y[i] && y[i] < limit_y {
                    0xFFFF
                } else {
                    0
                };
            });
            mem.store_scratch_1(scratch_id, &mask);
        }
        LowpStage::CheckDecalMask { scratch_id } => {
            let mut mask = [0u16; LOWP_N];
            mem.load_scratch_1(scratch_id, &mut mask);
            lowp_lanes!(COLD_SCALAR, |i| {
                let m = mask[i];
                regs.r[i] &= m;
                regs.g[i] &= m;
                regs.b[i] &= m;
                regs.a[i] &= m;
            });
        }
        LowpStage::ClampX1 => {
            let mut x = join_f32(&regs.r, &regs.g);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = clamp_01_f(x[i]);
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
        }
        LowpStage::RepeatX1 => {
            let mut x = join_f32(&regs.r, &regs.g);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = clamp_01_f(x[i] - x[i].floor());
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
        }
        LowpStage::MirrorX1 => {
            let mut x = join_f32(&regs.r, &regs.g);
            lowp_lanes!(COLD_SCALAR, |i| {
                let xm1 = x[i] - 1.0f32;
                let fl = (xm1 * 0.5f32).floor();
                x[i] = clamp_01_f(abs_f(xm1 - (fl + fl) - 1.0f32));
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
        }
        LowpStage::ClampXAndY {
            min_x,
            min_y,
            max_x,
            max_y,
        } => {
            let mut x = join_f32(&regs.r, &regs.g);
            let mut y = join_f32(&regs.b, &regs.a);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = min_f(max_x, max_f(min_x, x[i]));
                y[i] = min_f(max_y, max_f(min_y, y[i]));
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
            split_f32(&y, &mut regs.b, &mut regs.a);
        }

        // ~~~~~~ Gradients & radial/sweep geometry ~~~~~~
        LowpStage::Gradient { grad_id } => {
            let t = join_f32(&regs.r, &regs.g);
            let stop_count = mem.gradient_stop_count(grad_id);
            let mut idx = [0u32; LOWP_N];
            for s in 1..stop_count {
                let ts = mem.gradient_t(grad_id, s);
                for i in 0..count {
                    if t[i] >= ts {
                        idx[i] += 1;
                    }
                }
            }
            gradient_lookup(mem, grad_id, &idx, &t, count, regs);
        }
        LowpStage::EvenlySpacedGradient { grad_id } => {
            let t = join_f32(&regs.r, &regs.g);
            let stop_count = mem.gradient_stop_count(grad_id);
            let scale = (stop_count.saturating_sub(1)) as f32;
            let mut idx = [0u32; LOWP_N];
            for i in 0..count {
                idx[i] = ((t[i] * scale) as i32) as u32;
            }
            gradient_lookup(mem, grad_id, &idx, &t, count, regs);
        }
        LowpStage::EvenlySpaced2StopGradient { factor, bias } => {
            let t = join_f32(&regs.r, &regs.g);
            let mut rf = [0.0f32; LOWP_N];
            let mut gf = [0.0f32; LOWP_N];
            let mut bf = [0.0f32; LOWP_N];
            let mut af = [0.0f32; LOWP_N];
            lowp_lanes!(COLD_SCALAR, |i| {
                let ti = t[i];
                rf[i] = mad(ti, factor[0], bias[0]);
                gf[i] = mad(ti, factor[1], bias[1]);
                bf[i] = mad(ti, factor[2], bias[2]);
                af[i] = mad(ti, factor[3], bias[3]);
            });
            round_f_to_u16(
                &rf,
                &gf,
                &bf,
                &af,
                &mut regs.r,
                &mut regs.g,
                &mut regs.b,
                &mut regs.a,
            );
        }
        LowpStage::XyToUnitAngle => {
            let mut x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            lowp_lanes!(COLD_SCALAR, |i| {
                let xi = x[i];
                let yi = y[i];
                let xabs = abs_f(xi);
                let yabs = abs_f(yi);
                let slope = min_f(xabs, yabs) / max_f(xabs, yabs);
                let s = slope * slope;
                let mut phi = slope
                    * s.mul_add(
                        s.mul_add(
                            s.mul_add(
                                -7.0547382347285747528076171875e-3f32,
                                2.476101927459239959716796875e-2f32,
                            ),
                            -5.185396969318389892578125e-2f32,
                        ),
                        0.15912117063999176025390625f32,
                    );
                if xabs < yabs {
                    phi = 0.25f32 - phi;
                }
                if xi < 0.0f32 {
                    phi = 0.5f32 - phi;
                }
                if yi < 0.0f32 {
                    phi = 1.0f32 - phi;
                }
                if phi != phi {
                    phi = 0.0f32;
                }
                x[i] = phi;
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
        }
        LowpStage::XyToRadius => {
            let mut x = join_f32(&regs.r, &regs.g);
            let y = join_f32(&regs.b, &regs.a);
            lowp_lanes!(COLD_SCALAR, |i| {
                x[i] = x[i].mul_add(x[i], y[i] * y[i]).sqrt();
            });
            split_f32(&x, &mut regs.r, &mut regs.g);
        }

        // ~~~~~~ Emboss & Swizzle ~~~~~~
        LowpStage::Emboss {
            mul_mem_id,
            add_mem_id,
        } => {
            let mut mul = [0u16; LOWP_N];
            let mut add = [0u16; LOWP_N];
            mem.load_u8(mul_mem_id, dx, dy, count, &mut mul);
            mem.load_u8(add_mem_id, dx, dy, count, &mut add);
            lowp_lanes!(COLD_SCALAR, |i| {
                let m = mul[i];
                let ad = add[i];
                let a = regs.a[i];
                regs.r[i] = div255(regs.r[i].wrapping_mul(m)).wrapping_add(ad).min(a);
                regs.g[i] = div255(regs.g[i].wrapping_mul(m)).wrapping_add(ad).min(a);
                regs.b[i] = div255(regs.b[i].wrapping_mul(m)).wrapping_add(ad).min(a);
            });
        }
        LowpStage::Swizzle(swiz) => {
            let ir = regs.r;
            let ig = regs.g;
            let ib = regs.b;
            let ia = regs.a;
            let pick = |ch: u8, cur: [u16; LOWP_N]| -> [u16; LOWP_N] {
                match ch {
                    b'r' => ir,
                    b'g' => ig,
                    b'b' => ib,
                    b'a' => ia,
                    b'0' => [0; LOWP_N],
                    b'1' => [255; LOWP_N],
                    _ => cur,
                }
            };
            regs.r = pick(swiz[0], regs.r);
            regs.g = pick(swiz[1], regs.g);
            regs.b = pick(swiz[2], regs.b);
            regs.a = pick(swiz[3], regs.a);
        }

        // ~~~~~~ Debug visualizer stages (outlined cold & shared) ~~~~~~
        LowpStage::DebugX { .. }
        | LowpStage::DebugY { .. }
        | LowpStage::DebugR { .. }
        | LowpStage::DebugG { .. }
        | LowpStage::DebugB { .. }
        | LowpStage::DebugA { .. }
        | LowpStage::DebugR255 { .. }
        | LowpStage::DebugG255 { .. }
        | LowpStage::DebugB255 { .. }
        | LowpStage::DebugA255 { .. } => {
            exec_debug_stage_dyn(stage, dx, dy, count, mem, regs);
        }
    }
}

#[cold]
#[inline(never)]
fn exec_debug_stage_dyn(
    stage: LowpStage,
    dx: usize,
    dy: usize,
    count: usize,
    mem: &mut dyn LowpMemory,
    regs: &LowpRegs,
) {
    match stage {
        LowpStage::DebugX { mem_id } => {
            let x = join_f32(&regs.r, &regs.g);
            store_debug_f32(mem, mem_id, dx, dy, count, &x);
        }
        LowpStage::DebugY { mem_id } => {
            let y = join_f32(&regs.b, &regs.a);
            store_debug_f32(mem, mem_id, dx, dy, count, &y);
        }
        LowpStage::DebugR { mem_id } => store_debug_u16(mem, mem_id, dx, dy, count, &regs.r),
        LowpStage::DebugG { mem_id } => store_debug_u16(mem, mem_id, dx, dy, count, &regs.g),
        LowpStage::DebugB { mem_id } => store_debug_u16(mem, mem_id, dx, dy, count, &regs.b),
        LowpStage::DebugA { mem_id } => store_debug_u16(mem, mem_id, dx, dy, count, &regs.a),
        LowpStage::DebugR255 { mem_id } => {
            let mut px = [0u32; LOWP_N];
            for i in 0..LOWP_N {
                px[i] = (regs.r[i].min(255) as u32) | 0xFF00_0000;
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        LowpStage::DebugG255 { mem_id } => {
            let mut px = [0u32; LOWP_N];
            for i in 0..LOWP_N {
                px[i] = ((regs.g[i].min(255) as u32) << 8) | 0xFF00_0000;
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        LowpStage::DebugB255 { mem_id } => {
            let mut px = [0u32; LOWP_N];
            for i in 0..LOWP_N {
                px[i] = ((regs.b[i].min(255) as u32) << 16) | 0xFF00_0000;
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        LowpStage::DebugA255 { mem_id } => {
            let mut px = [0u32; LOWP_N];
            for i in 0..LOWP_N {
                let v = regs.a[i].min(255) as u32;
                px[i] = v | (v << 8) | (v << 16) | (v << 24);
            }
            mem.store_u32(mem_id, dx, dy, count, &px);
        }
        _ => {}
    }
}

#[inline(always)]
fn gradient_lookup<M: LowpMemory>(
    mem: &M,
    grad_id: usize,
    idx: &[u32; LOWP_N],
    t: &[f32; LOWP_N],
    count: usize,
    regs: &mut LowpRegs,
) {
    let stop_count = mem.gradient_stop_count(grad_id);
    if stop_count == 0 {
        regs.r = [0; LOWP_N];
        regs.g = [0; LOWP_N];
        regs.b = [0; LOWP_N];
        regs.a = [0; LOWP_N];
        return;
    }
    let max_idx = stop_count - 1;
    let mut rf = [0.0f32; LOWP_N];
    let mut gf = [0.0f32; LOWP_N];
    let mut bf = [0.0f32; LOWP_N];
    let mut af = [0.0f32; LOWP_N];
    for i in 0..count {
        let clamped_idx = (idx[i] as usize).min(max_idx);
        let (f, b) = mem.gradient_factor_bias(grad_id, clamped_idx);
        let ti = t[i];
        rf[i] = mad(ti, f[0], b[0]);
        gf[i] = mad(ti, f[1], b[1]);
        bf[i] = mad(ti, f[2], b[2]);
        af[i] = mad(ti, f[3], b[3]);
    }
    round_f_to_u16(
        &rf,
        &gf,
        &bf,
        &af,
        &mut regs.r,
        &mut regs.g,
        &mut regs.b,
        &mut regs.a,
    );
}

#[inline(always)]
fn bilerp_lerp_x(left: u16, right: u16, tx: i16) -> u16 {
    let width = (right.wrapping_sub(left) as i16).wrapping_shl(7);
    let middle = right.wrapping_add(left).wrapping_shl(7);
    let v2 = constrained_add(scaled_mult(tx, width), middle).wrapping_add(1);
    v2 >> 1
}

#[inline(always)]
fn bilerp_lerp_y(top: u16, bottom: u16, ty: i16) -> u16 {
    let width = (bottom as i16).wrapping_sub(top as i16);
    let middle = bottom.wrapping_add(top);
    let blend = constrained_add(scaled_mult(ty, width), middle).wrapping_add(0x80);
    blend >> 8
}

struct BilerpCorners {
    tx: [i16; LOWP_N],
    ty: [i16; LOWP_N],
    tl: [u32; LOWP_N],
    tr: [u32; LOWP_N],
    bl: [u32; LOWP_N],
    br: [u32; LOWP_N],
}

#[inline(always)]
fn bilerp_gather_corners<const UNIFORM_Y: bool, M: LowpMemory>(
    mem: &M,
    gather_id: usize,
    x: &[f32; LOWP_N],
    y: &[f32; LOWP_N],
    count: usize,
) -> BilerpCorners {
    let desc = mem.gather_desc(gather_id);
    let w = ((desc.width - 1.0f32) as i32).max(0);
    let h = ((desc.height - 1.0f32) as i32).max(0);

    let mut tx = [0i16; LOWP_N];
    let mut ax0 = [0u32; LOWP_N];
    let mut ax1 = [0u32; LOWP_N];
    for i in 0..count {
        let qx = (x[i].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
        let sx = qx >> 16;
        tx[i] = (qx ^ 0x8000) as i16;
        ax0[i] = sx.max(0).min(w) as u32;
        ax1[i] = sx.wrapping_add(1).max(0).min(w) as u32;
    }

    let mut ty = [0i16; LOWP_N];
    let mut tl = [0u32; LOWP_N];
    let mut tr = [0u32; LOWP_N];
    let mut bl = [0u32; LOWP_N];
    let mut br = [0u32; LOWP_N];

    if UNIFORM_Y {
        let qy0 = (y[0].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
        let sy0 = qy0 >> 16;
        let ty0 = (qy0 ^ 0x8000) as i16;
        ty = [ty0; LOWP_N];

        let row0 = sy0.max(0).min(h);
        let row1 = sy0.wrapping_add(1).max(0).min(h);
        mem.gather_u32_row(gather_id, row0, &ax0, count, &mut tl);
        mem.gather_u32_row(gather_id, row1, &ax0, count, &mut bl);
        mem.gather_u32_row(gather_id, row0, &ax1, count, &mut tr);
        mem.gather_u32_row(gather_id, row1, &ax1, count, &mut br);
    } else {
        let stride = desc.stride as u32;
        let mut ix_tl = [0u32; LOWP_N];
        let mut ix_tr = [0u32; LOWP_N];
        let mut ix_bl = [0u32; LOWP_N];
        let mut ix_br = [0u32; LOWP_N];
        for i in 0..count {
            let qy = (y[i].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
            ty[i] = (qy ^ 0x8000) as i16;
            let sy = qy >> 16;
            let ay0 = (sy.max(0).min(h) as u32).wrapping_mul(stride);
            let ay1 = (sy.wrapping_add(1).max(0).min(h) as u32).wrapping_mul(stride);
            ix_tl[i] = ay0.wrapping_add(ax0[i]);
            ix_tr[i] = ay0.wrapping_add(ax1[i]);
            ix_bl[i] = ay1.wrapping_add(ax0[i]);
            ix_br[i] = ay1.wrapping_add(ax1[i]);
        }
        mem.gather_u32(gather_id, &ix_tl, count, &mut tl);
        mem.gather_u32(gather_id, &ix_tr, count, &mut tr);
        mem.gather_u32(gather_id, &ix_bl, count, &mut bl);
        mem.gather_u32(gather_id, &ix_br, count, &mut br);
    }

    BilerpCorners {
        tx,
        ty,
        tl,
        tr,
        bl,
        br,
    }
}

#[cold]
#[inline(never)]
fn bilerp_clamp_8888_scalar_dyn(
    mem: &dyn LowpMemory,
    gather_id: usize,
    count: usize,
    regs: &mut LowpRegs,
    uniform_y: bool,
) {
    let x = join_f32(&regs.r, &regs.g);
    let y = join_f32(&regs.b, &regs.a);
    let desc = mem.gather_desc(gather_id);
    let w = ((desc.width - 1.0f32) as i32).max(0);
    let h = ((desc.height - 1.0f32) as i32).max(0);

    let mut tx = [0i16; LOWP_N];
    let mut ax0 = [0u32; LOWP_N];
    let mut ax1 = [0u32; LOWP_N];
    for i in 0..count {
        let qx = (x[i].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
        let sx = qx >> 16;
        tx[i] = (qx ^ 0x8000) as i16;
        ax0[i] = sx.max(0).min(w) as u32;
        ax1[i] = sx.wrapping_add(1).max(0).min(w) as u32;
    }

    let mut ty = [0i16; LOWP_N];
    let mut tl = [0u32; LOWP_N];
    let mut tr = [0u32; LOWP_N];
    let mut bl = [0u32; LOWP_N];
    let mut br = [0u32; LOWP_N];

    if uniform_y {
        let qy0 = (y[0].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
        let sy0 = qy0 >> 16;
        let ty0 = (qy0 ^ 0x8000) as i16;
        ty = [ty0; LOWP_N];

        let row0 = sy0.max(0).min(h);
        let row1 = sy0.wrapping_add(1).max(0).min(h);
        mem.gather_u32_row(gather_id, row0, &ax0, count, &mut tl);
        mem.gather_u32_row(gather_id, row1, &ax0, count, &mut bl);
        mem.gather_u32_row(gather_id, row0, &ax1, count, &mut tr);
        mem.gather_u32_row(gather_id, row1, &ax1, count, &mut br);
    } else {
        let stride = desc.stride as u32;
        let mut ix_tl = [0u32; LOWP_N];
        let mut ix_tr = [0u32; LOWP_N];
        let mut ix_bl = [0u32; LOWP_N];
        let mut ix_br = [0u32; LOWP_N];
        for i in 0..count {
            let qy = (y[i].mul_add(65536.0f32, 0.5f32).floor() as i32).wrapping_sub(32768);
            ty[i] = (qy ^ 0x8000) as i16;
            let sy = qy >> 16;
            let ay0 = (sy.max(0).min(h) as u32).wrapping_mul(stride);
            let ay1 = (sy.wrapping_add(1).max(0).min(h) as u32).wrapping_mul(stride);
            ix_tl[i] = ay0.wrapping_add(ax0[i]);
            ix_tr[i] = ay0.wrapping_add(ax1[i]);
            ix_bl[i] = ay1.wrapping_add(ax0[i]);
            ix_br[i] = ay1.wrapping_add(ax1[i]);
        }
        mem.gather_u32(gather_id, &ix_tl, count, &mut tl);
        mem.gather_u32(gather_id, &ix_tr, count, &mut tr);
        mem.gather_u32(gather_id, &ix_bl, count, &mut bl);
        mem.gather_u32(gather_id, &ix_br, count, &mut br);
    }

    let corners = BilerpCorners {
        tx,
        ty,
        tl,
        tr,
        bl,
        br,
    };
    bilerp_finish_scalar(&corners, regs);
}

#[cold]
#[inline(never)]
fn bilerp_finish_scalar(corners: &BilerpCorners, regs: &mut LowpRegs) {
    let (mut lr, mut lg, mut lb, mut la) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut rr, mut rg, mut rb, mut ra) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);

    from_8888(&corners.tl, &mut lr, &mut lg, &mut lb, &mut la);
    from_8888(&corners.tr, &mut rr, &mut rg, &mut rb, &mut ra);
    let mut top_r = [0u16; LOWP_N];
    let mut top_g = [0u16; LOWP_N];
    let mut top_b = [0u16; LOWP_N];
    let mut top_a = [0u16; LOWP_N];
    for_each_lane(LOWP_N, &mut |i| {
        let txi = corners.tx[i];
        top_r[i] = bilerp_lerp_x(lr[i], rr[i], txi);
        top_g[i] = bilerp_lerp_x(lg[i], rg[i], txi);
        top_b[i] = bilerp_lerp_x(lb[i], rb[i], txi);
        top_a[i] = bilerp_lerp_x(la[i], ra[i], txi);
    });

    from_8888(&corners.bl, &mut lr, &mut lg, &mut lb, &mut la);
    from_8888(&corners.br, &mut rr, &mut rg, &mut rb, &mut ra);
    for_each_lane(LOWP_N, &mut |i| {
        let txi = corners.tx[i];
        let tyi = corners.ty[i];
        let bot_r = bilerp_lerp_x(lr[i], rr[i], txi);
        let bot_g = bilerp_lerp_x(lg[i], rg[i], txi);
        let bot_b = bilerp_lerp_x(lb[i], rb[i], txi);
        let bot_a = bilerp_lerp_x(la[i], ra[i], txi);
        regs.r[i] = bilerp_lerp_y(top_r[i], bot_r, tyi);
        regs.g[i] = bilerp_lerp_y(top_g[i], bot_g, tyi);
        regs.b[i] = bilerp_lerp_y(top_b[i], bot_b, tyi);
        regs.a[i] = bilerp_lerp_y(top_a[i], bot_a, tyi);
    });
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn i16x16_to_m256i(a: &[i16; LOWP_N]) -> core::arch::x86_64::__m256i {
    core::arch::x86_64::_mm256_setr_epi16(
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8], a[9], a[10], a[11], a[12], a[13],
        a[14], a[15],
    )
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn u16x16_to_m256i(a: &[u16; LOWP_N]) -> core::arch::x86_64::__m256i {
    core::arch::x86_64::_mm256_setr_epi16(
        a[0] as i16,
        a[1] as i16,
        a[2] as i16,
        a[3] as i16,
        a[4] as i16,
        a[5] as i16,
        a[6] as i16,
        a[7] as i16,
        a[8] as i16,
        a[9] as i16,
        a[10] as i16,
        a[11] as i16,
        a[12] as i16,
        a[13] as i16,
        a[14] as i16,
        a[15] as i16,
    )
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn m256i_to_u16x16(v: core::arch::x86_64::__m256i) -> [u16; LOWP_N] {
    use core::arch::x86_64::_mm256_extract_epi16;
    [
        _mm256_extract_epi16::<0>(v) as u16,
        _mm256_extract_epi16::<1>(v) as u16,
        _mm256_extract_epi16::<2>(v) as u16,
        _mm256_extract_epi16::<3>(v) as u16,
        _mm256_extract_epi16::<4>(v) as u16,
        _mm256_extract_epi16::<5>(v) as u16,
        _mm256_extract_epi16::<6>(v) as u16,
        _mm256_extract_epi16::<7>(v) as u16,
        _mm256_extract_epi16::<8>(v) as u16,
        _mm256_extract_epi16::<9>(v) as u16,
        _mm256_extract_epi16::<10>(v) as u16,
        _mm256_extract_epi16::<11>(v) as u16,
        _mm256_extract_epi16::<12>(v) as u16,
        _mm256_extract_epi16::<13>(v) as u16,
        _mm256_extract_epi16::<14>(v) as u16,
        _mm256_extract_epi16::<15>(v) as u16,
    ]
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn bilerp_lerp_x_vec(
    left: core::arch::x86_64::__m256i,
    right: core::arch::x86_64::__m256i,
    tx: core::arch::x86_64::__m256i,
) -> core::arch::x86_64::__m256i {
    use core::arch::x86_64::{
        _mm256_add_epi16, _mm256_mulhrs_epi16, _mm256_set1_epi16, _mm256_slli_epi16,
        _mm256_srli_epi16, _mm256_sub_epi16,
    };
    let width = _mm256_slli_epi16::<7>(_mm256_sub_epi16(right, left));
    let middle = _mm256_slli_epi16::<7>(_mm256_add_epi16(right, left));
    let v2 = _mm256_add_epi16(
        _mm256_add_epi16(_mm256_mulhrs_epi16(tx, width), middle),
        _mm256_set1_epi16(1),
    );
    _mm256_srli_epi16::<1>(v2)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
fn bilerp_lerp_y_vec(
    top: core::arch::x86_64::__m256i,
    bottom: core::arch::x86_64::__m256i,
    ty: core::arch::x86_64::__m256i,
) -> core::arch::x86_64::__m256i {
    use core::arch::x86_64::{
        _mm256_add_epi16, _mm256_mulhrs_epi16, _mm256_set1_epi16, _mm256_srli_epi16,
        _mm256_sub_epi16,
    };
    let width = _mm256_sub_epi16(bottom, top);
    let middle = _mm256_add_epi16(bottom, top);
    let blend = _mm256_add_epi16(
        _mm256_add_epi16(_mm256_mulhrs_epi16(ty, width), middle),
        _mm256_set1_epi16(0x80),
    );
    _mm256_srli_epi16::<8>(blend)
}

/// Safe AVX2+FMA `bilerp_clamp_8888` using `_mm256_mulhrs_epi16` (`VPMULHRSW`),
/// bit-exact with [`bilerp_clamp_8888_impl`] and upstream `SkOpts_ml3.cpp`.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
fn bilerp_clamp_8888_avx2<const UNIFORM_Y: bool, M: LowpMemory>(
    mem: &M,
    gather_id: usize,
    x: &[f32; LOWP_N],
    y: &[f32; LOWP_N],
    count: usize,
    regs: &mut LowpRegs,
) {
    let corners = bilerp_gather_corners::<UNIFORM_Y, _>(mem, gather_id, x, y, count);
    let tx_v = i16x16_to_m256i(&corners.tx);
    let ty_v = i16x16_to_m256i(&corners.ty);

    let (mut lr, mut lg, mut lb, mut la) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut rr, mut rg, mut rb, mut ra) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);

    from_8888(&corners.tl, &mut lr, &mut lg, &mut lb, &mut la);
    from_8888(&corners.tr, &mut rr, &mut rg, &mut rb, &mut ra);
    let top_r = bilerp_lerp_x_vec(u16x16_to_m256i(&lr), u16x16_to_m256i(&rr), tx_v);
    let top_g = bilerp_lerp_x_vec(u16x16_to_m256i(&lg), u16x16_to_m256i(&rg), tx_v);
    let top_b = bilerp_lerp_x_vec(u16x16_to_m256i(&lb), u16x16_to_m256i(&rb), tx_v);
    let top_a = bilerp_lerp_x_vec(u16x16_to_m256i(&la), u16x16_to_m256i(&ra), tx_v);

    from_8888(&corners.bl, &mut lr, &mut lg, &mut lb, &mut la);
    from_8888(&corners.br, &mut rr, &mut rg, &mut rb, &mut ra);
    let bot_r = bilerp_lerp_x_vec(u16x16_to_m256i(&lr), u16x16_to_m256i(&rr), tx_v);
    let bot_g = bilerp_lerp_x_vec(u16x16_to_m256i(&lg), u16x16_to_m256i(&rg), tx_v);
    let bot_b = bilerp_lerp_x_vec(u16x16_to_m256i(&lb), u16x16_to_m256i(&rb), tx_v);
    let bot_a = bilerp_lerp_x_vec(u16x16_to_m256i(&la), u16x16_to_m256i(&ra), tx_v);

    regs.r = m256i_to_u16x16(bilerp_lerp_y_vec(top_r, bot_r, ty_v));
    regs.g = m256i_to_u16x16(bilerp_lerp_y_vec(top_g, bot_g, ty_v));
    regs.b = m256i_to_u16x16(bilerp_lerp_y_vec(top_b, bot_b, ty_v));
    regs.a = m256i_to_u16x16(bilerp_lerp_y_vec(top_a, bot_a, ty_v));
}

// ============================================================================
// Safe AArch64 NEON `bilerp_clamp_8888` (`vqrdmulhq_s16`)
// ============================================================================

#[cfg(target_arch = "aarch64")]
#[target_feature(enable = "neon")]
#[inline]
fn bilerp_clamp_8888_neon<const UNIFORM_Y: bool, M: LowpMemory>(
    mem: &M,
    gather_id: usize,
    x: &[f32; LOWP_N],
    y: &[f32; LOWP_N],
    count: usize,
    regs: &mut LowpRegs,
) {
    use core::arch::aarch64::{
        int16x8_t, uint16x8_t, vaddq_u16, vdupq_n_s16, vdupq_n_u16, vgetq_lane_u16,
        vqrdmulhq_s16, vreinterpretq_s16_u16, vreinterpretq_u16_s16, vsetq_lane_s16,
        vsetq_lane_u16, vshlq_n_s16, vshlq_n_u16, vshrq_n_u16, vsubq_s16,
    };

    #[target_feature(enable = "neon")]
    #[inline]
    fn load_s16x8(s: &[i16]) -> int16x8_t {
        let v = vdupq_n_s16(s[0]);
        let v = vsetq_lane_s16::<1>(s[1], v);
        let v = vsetq_lane_s16::<2>(s[2], v);
        let v = vsetq_lane_s16::<3>(s[3], v);
        let v = vsetq_lane_s16::<4>(s[4], v);
        let v = vsetq_lane_s16::<5>(s[5], v);
        let v = vsetq_lane_s16::<6>(s[6], v);
        vsetq_lane_s16::<7>(s[7], v)
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn load_u16x8(s: &[u16]) -> uint16x8_t {
        let v = vdupq_n_u16(s[0]);
        let v = vsetq_lane_u16::<1>(s[1], v);
        let v = vsetq_lane_u16::<2>(s[2], v);
        let v = vsetq_lane_u16::<3>(s[3], v);
        let v = vsetq_lane_u16::<4>(s[4], v);
        let v = vsetq_lane_u16::<5>(s[5], v);
        let v = vsetq_lane_u16::<6>(s[6], v);
        vsetq_lane_u16::<7>(s[7], v)
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn store_u16x8(v: uint16x8_t, dst: &mut [u16]) {
        dst[0] = vgetq_lane_u16::<0>(v);
        dst[1] = vgetq_lane_u16::<1>(v);
        dst[2] = vgetq_lane_u16::<2>(v);
        dst[3] = vgetq_lane_u16::<3>(v);
        dst[4] = vgetq_lane_u16::<4>(v);
        dst[5] = vgetq_lane_u16::<5>(v);
        dst[6] = vgetq_lane_u16::<6>(v);
        dst[7] = vgetq_lane_u16::<7>(v);
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn lerp_x(left: uint16x8_t, right: uint16x8_t, tx: int16x8_t) -> uint16x8_t {
        let width = vshlq_n_s16::<7>(vsubq_s16(
            vreinterpretq_s16_u16(right),
            vreinterpretq_s16_u16(left),
        ));
        let middle = vshlq_n_u16::<7>(vaddq_u16(right, left));
        let prod = vreinterpretq_u16_s16(vqrdmulhq_s16(tx, width));
        let v2 = vaddq_u16(vaddq_u16(prod, middle), vdupq_n_u16(1));
        vshrq_n_u16::<1>(v2)
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn lerp_y(top: uint16x8_t, bottom: uint16x8_t, ty: int16x8_t) -> uint16x8_t {
        let width = vsubq_s16(vreinterpretq_s16_u16(bottom), vreinterpretq_s16_u16(top));
        let middle = vaddq_u16(bottom, top);
        let prod = vreinterpretq_u16_s16(vqrdmulhq_s16(ty, width));
        let blend = vaddq_u16(vaddq_u16(prod, middle), vdupq_n_u16(0x80));
        vshrq_n_u16::<8>(blend)
    }

    let corners = bilerp_gather_corners::<UNIFORM_Y, _>(mem, gather_id, x, y, count);

    let (mut lr, mut lg, mut lb, mut la) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut rr, mut rg, mut rb, mut ra) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut blr, mut blg, mut blb, mut bla) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut brr, mut brg, mut brb, mut bra) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);

    from_8888(&corners.tl, &mut lr, &mut lg, &mut lb, &mut la);
    from_8888(&corners.tr, &mut rr, &mut rg, &mut rb, &mut ra);
    from_8888(&corners.bl, &mut blr, &mut blg, &mut blb, &mut bla);
    from_8888(&corners.br, &mut brr, &mut brg, &mut brb, &mut bra);

    for half in [0usize, 8usize] {
        let tx = load_s16x8(&corners.tx[half..half + 8]);
        let ty = load_s16x8(&corners.ty[half..half + 8]);
        let top_r = lerp_x(load_u16x8(&lr[half..half + 8]), load_u16x8(&rr[half..half + 8]), tx);
        let top_g = lerp_x(load_u16x8(&lg[half..half + 8]), load_u16x8(&rg[half..half + 8]), tx);
        let top_b = lerp_x(load_u16x8(&lb[half..half + 8]), load_u16x8(&rb[half..half + 8]), tx);
        let top_a = lerp_x(load_u16x8(&la[half..half + 8]), load_u16x8(&ra[half..half + 8]), tx);

        let bot_r = lerp_x(load_u16x8(&blr[half..half + 8]), load_u16x8(&brr[half..half + 8]), tx);
        let bot_g = lerp_x(load_u16x8(&blg[half..half + 8]), load_u16x8(&brg[half..half + 8]), tx);
        let bot_b = lerp_x(load_u16x8(&blb[half..half + 8]), load_u16x8(&brb[half..half + 8]), tx);
        let bot_a = lerp_x(load_u16x8(&bla[half..half + 8]), load_u16x8(&bra[half..half + 8]), tx);

        store_u16x8(lerp_y(top_r, bot_r, ty), &mut regs.r[half..half + 8]);
        store_u16x8(lerp_y(top_g, bot_g, ty), &mut regs.g[half..half + 8]);
        store_u16x8(lerp_y(top_b, bot_b, ty), &mut regs.b[half..half + 8]);
        store_u16x8(lerp_y(top_a, bot_a, ty), &mut regs.a[half..half + 8]);
    }
}

// ============================================================================
// Safe AVX-512F+BW+VL 32-pixel (`2x16px`) ZMM `lowp` kernels
// ============================================================================

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
fn pair_u16_to_m512i(a: &[u16; LOWP_N], b: &[u16; LOWP_N]) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{_mm512_castsi256_si512, _mm512_inserti64x4};
    _mm512_inserti64x4::<1>(_mm512_castsi256_si512(u16x16_to_m256i(a)), u16x16_to_m256i(b))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
fn pair_i16_to_m512i(a: &[i16; LOWP_N], b: &[i16; LOWP_N]) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{_mm512_castsi256_si512, _mm512_inserti64x4};
    _mm512_inserti64x4::<1>(_mm512_castsi256_si512(i16x16_to_m256i(a)), i16x16_to_m256i(b))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
fn m512i_to_pair_u16(v: core::arch::x86_64::__m512i) -> ([u16; LOWP_N], [u16; LOWP_N]) {
    use core::arch::x86_64::{_mm512_castsi512_si256, _mm512_extracti64x4_epi64};
    (
        m256i_to_u16x16(_mm512_castsi512_si256(v)),
        m256i_to_u16x16(_mm512_extracti64x4_epi64::<1>(v)),
    )
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
#[inline]
fn bilerp_lerp_x_vec512(
    left: core::arch::x86_64::__m512i,
    right: core::arch::x86_64::__m512i,
    tx: core::arch::x86_64::__m512i,
) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{
        _mm512_add_epi16, _mm512_mulhrs_epi16, _mm512_set1_epi16, _mm512_slli_epi16,
        _mm512_srli_epi16, _mm512_sub_epi16,
    };
    let width = _mm512_slli_epi16::<7>(_mm512_sub_epi16(right, left));
    let middle = _mm512_slli_epi16::<7>(_mm512_add_epi16(right, left));
    let v2 = _mm512_add_epi16(
        _mm512_add_epi16(_mm512_mulhrs_epi16(tx, width), middle),
        _mm512_set1_epi16(1),
    );
    _mm512_srli_epi16::<1>(v2)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl")]
#[inline]
fn bilerp_lerp_y_vec512(
    top: core::arch::x86_64::__m512i,
    bottom: core::arch::x86_64::__m512i,
    ty: core::arch::x86_64::__m512i,
) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{
        _mm512_add_epi16, _mm512_mulhrs_epi16, _mm512_set1_epi16, _mm512_srli_epi16,
        _mm512_sub_epi16,
    };
    let width = _mm512_sub_epi16(bottom, top);
    let middle = _mm512_add_epi16(bottom, top);
    let blend = _mm512_add_epi16(
        _mm512_add_epi16(_mm512_mulhrs_epi16(ty, width), middle),
        _mm512_set1_epi16(0x80),
    );
    _mm512_srli_epi16::<8>(blend)
}

/// Safe AVX-512BW 32-pixel (`2x16px`) `bilerp_clamp_8888`, executing 32 lanes per
/// `VPMULHRSW` instruction. 100% bit-exact with AVX2 and scalar.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
#[inline]
fn bilerp_clamp_8888_pair_avx512<const UNIFORM_Y: bool, M: LowpMemory>(
    mem: &M,
    gather_id: usize,
    x0: &[f32; LOWP_N],
    y0: &[f32; LOWP_N],
    x1: &[f32; LOWP_N],
    y1: &[f32; LOWP_N],
    r0: &mut LowpRegs,
    r1: &mut LowpRegs,
) {
    let c0 = bilerp_gather_corners::<UNIFORM_Y, _>(mem, gather_id, x0, y0, LOWP_N);
    let c1 = bilerp_gather_corners::<UNIFORM_Y, _>(mem, gather_id, x1, y1, LOWP_N);
    let tx_v = pair_i16_to_m512i(&c0.tx, &c1.tx);
    let ty_v = pair_i16_to_m512i(&c0.ty, &c1.ty);

    let (mut lr0, mut lg0, mut lb0, mut la0) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut rr0, mut rg0, mut rb0, mut ra0) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut lr1, mut lg1, mut lb1, mut la1) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    let (mut rr1, mut rg1, mut rb1, mut ra1) =
        ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);

    from_8888(&c0.tl, &mut lr0, &mut lg0, &mut lb0, &mut la0);
    from_8888(&c1.tl, &mut lr1, &mut lg1, &mut lb1, &mut la1);
    from_8888(&c0.tr, &mut rr0, &mut rg0, &mut rb0, &mut ra0);
    from_8888(&c1.tr, &mut rr1, &mut rg1, &mut rb1, &mut ra1);

    let top_r = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lr0, &lr1), pair_u16_to_m512i(&rr0, &rr1), tx_v);
    let top_g = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lg0, &lg1), pair_u16_to_m512i(&rg0, &rg1), tx_v);
    let top_b = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lb0, &lb1), pair_u16_to_m512i(&rb0, &rb1), tx_v);
    let top_a = bilerp_lerp_x_vec512(pair_u16_to_m512i(&la0, &la1), pair_u16_to_m512i(&ra0, &ra1), tx_v);

    from_8888(&c0.bl, &mut lr0, &mut lg0, &mut lb0, &mut la0);
    from_8888(&c1.bl, &mut lr1, &mut lg1, &mut lb1, &mut la1);
    from_8888(&c0.br, &mut rr0, &mut rg0, &mut rb0, &mut ra0);
    from_8888(&c1.br, &mut rr1, &mut rg1, &mut rb1, &mut ra1);

    let bot_r = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lr0, &lr1), pair_u16_to_m512i(&rr0, &rr1), tx_v);
    let bot_g = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lg0, &lg1), pair_u16_to_m512i(&rg0, &rg1), tx_v);
    let bot_b = bilerp_lerp_x_vec512(pair_u16_to_m512i(&lb0, &lb1), pair_u16_to_m512i(&rb0, &rb1), tx_v);
    let bot_a = bilerp_lerp_x_vec512(pair_u16_to_m512i(&la0, &la1), pair_u16_to_m512i(&ra0, &ra1), tx_v);

    (r0.r, r1.r) = m512i_to_pair_u16(bilerp_lerp_y_vec512(top_r, bot_r, ty_v));
    (r0.g, r1.g) = m512i_to_pair_u16(bilerp_lerp_y_vec512(top_g, bot_g, ty_v));
    (r0.b, r1.b) = m512i_to_pair_u16(bilerp_lerp_y_vec512(top_b, bot_b, ty_v));
    (r0.a, r1.a) = m512i_to_pair_u16(bilerp_lerp_y_vec512(top_a, bot_a, ty_v));
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
fn exec_fused_bilerp_avx512<M: LowpMemory>(
    plan: FusedBilerpPlan,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    let cov_f = resolve_fused_cov_f(plan.cov, stages);
    let mut r0 = LowpRegs::default();
    let mut r1 = LowpRegs::default();
    for dy in y0..ylimit {
        let fdy = (dy as i32) as f32 + 0.5f32;
        let (row_ox, row_oy) = match plan.matrix {
            FusedMatrix::Affine2x3(m) => (mad(fdy, m[1], m[2]), mad(fdy, m[4], m[5])),
            _ => (0.0, 0.0),
        };
        let mut dx = x0;
        while dx + 2 * LOWP_N <= xlimit {
            let (cx0, cy0) = eval_fused_coords_chunk(plan.matrix, dx, fdy, row_ox, row_oy, true);
            let (cx1, cy1) =
                eval_fused_coords_chunk(plan.matrix, dx + LOWP_N, fdy, row_ox, row_oy, true);
            if plan.uniform_y {
                bilerp_clamp_8888_pair_avx512::<true, _>(
                    mem,
                    plan.gather_id,
                    &cx0,
                    &cy0,
                    &cx1,
                    &cy1,
                    &mut r0,
                    &mut r1,
                );
            } else {
                bilerp_clamp_8888_pair_avx512::<false, _>(
                    mem,
                    plan.gather_id,
                    &cx0,
                    &cy0,
                    &cx1,
                    &cy1,
                    &mut r0,
                    &mut r1,
                );
            }
            apply_fused_tail_chunk(
                plan.swap_rb,
                plan.cov,
                cov_f,
                plan.dst,
                dx,
                dy,
                LOWP_N,
                mem,
                &mut r0,
            );
            apply_fused_tail_chunk(
                plan.swap_rb,
                plan.cov,
                cov_f,
                plan.dst,
                dx + LOWP_N,
                dy,
                LOWP_N,
                mem,
                &mut r1,
            );
            dx += 2 * LOWP_N;
        }
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let (cx, cy) = eval_fused_coords_chunk(plan.matrix, dx, fdy, row_ox, row_oy, true);
            if plan.uniform_y {
                bilerp_clamp_8888_avx2::<true, _>(mem, plan.gather_id, &cx, &cy, count, &mut r0);
            } else {
                bilerp_clamp_8888_avx2::<false, _>(mem, plan.gather_id, &cx, &cy, count, &mut r0);
            }
            apply_fused_tail_chunk(
                plan.swap_rb,
                plan.cov,
                cov_f,
                plan.dst,
                dx,
                dy,
                count,
                mem,
                &mut r0,
            );
            dx += count;
        }
    }
    if (xlimit - x0) % LOWP_N != 0 {
        mem.set_tail(0xFF);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
fn div255_vec512(v: core::arch::x86_64::__m512i) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{_mm512_add_epi16, _mm512_set1_epi16, _mm512_srli_epi16};
    _mm512_srli_epi16::<8>(_mm512_add_epi16(v, _mm512_set1_epi16(255)))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
#[inline]
fn div255_accurate_vec512(v: core::arch::x86_64::__m512i) -> core::arch::x86_64::__m512i {
    use core::arch::x86_64::{_mm512_add_epi16, _mm512_set1_epi16, _mm512_srli_epi16};
    let t = _mm512_add_epi16(v, _mm512_set1_epi16(128));
    _mm512_srli_epi16::<8>(_mm512_add_epi16(t, _mm512_srli_epi16::<8>(t)))
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
fn fast_const_srcover_avx512<const ACCURATE: bool, M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    mem: &mut M,
    dst_id: usize,
    out_id: usize,
    rgba: [u16; 4],
) {
    use core::arch::x86_64::{_mm512_add_epi16, _mm512_mullo_epi16, _mm512_set1_epi16};
    if rgba[3] == 255 {
        fast_const_store_8888(x0, y0, xlimit, ylimit, mem, out_id, rgba);
        return;
    }
    let ia = inv(rgba[3]);
    let sr_v = _mm512_set1_epi16(rgba[0] as i16);
    let sg_v = _mm512_set1_epi16(rgba[1] as i16);
    let sb_v = _mm512_set1_epi16(rgba[2] as i16);
    let sa_v = _mm512_set1_epi16(rgba[3] as i16);
    let ia_v = _mm512_set1_epi16(ia as i16);

    for dy in y0..ylimit {
        let mut dx = x0;
        while dx + 2 * LOWP_N <= xlimit {
            let (mut raw0, mut raw1) = ([0u32; LOWP_N], [0u32; LOWP_N]);
            mem.load_u32(dst_id, dx, dy, LOWP_N, &mut raw0);
            mem.load_u32(dst_id, dx + LOWP_N, dy, LOWP_N, &mut raw1);
            let (mut dr0, mut dg0, mut db0, mut da0) =
                ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
            let (mut dr1, mut dg1, mut db1, mut da1) =
                ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
            from_8888(&raw0, &mut dr0, &mut dg0, &mut db0, &mut da0);
            from_8888(&raw1, &mut dr1, &mut dg1, &mut db1, &mut da1);

            let pr = _mm512_mullo_epi16(pair_u16_to_m512i(&dr0, &dr1), ia_v);
            let pg = _mm512_mullo_epi16(pair_u16_to_m512i(&dg0, &dg1), ia_v);
            let pb = _mm512_mullo_epi16(pair_u16_to_m512i(&db0, &db1), ia_v);
            let pa = _mm512_mullo_epi16(pair_u16_to_m512i(&da0, &da1), ia_v);
            let (qr, qg, qb, qa) = if ACCURATE {
                (
                    div255_accurate_vec512(pr),
                    div255_accurate_vec512(pg),
                    div255_accurate_vec512(pb),
                    div255_accurate_vec512(pa),
                )
            } else {
                (
                    div255_vec512(pr),
                    div255_vec512(pg),
                    div255_vec512(pb),
                    div255_vec512(pa),
                )
            };
            (dr0, dr1) = m512i_to_pair_u16(_mm512_add_epi16(sr_v, qr));
            (dg0, dg1) = m512i_to_pair_u16(_mm512_add_epi16(sg_v, qg));
            (db0, db1) = m512i_to_pair_u16(_mm512_add_epi16(sb_v, qb));
            (da0, da1) = m512i_to_pair_u16(_mm512_add_epi16(sa_v, qa));
            to_8888(&dr0, &dg0, &db0, &da0, &mut raw0);
            to_8888(&dr1, &dg1, &db1, &da1, &mut raw1);
            mem.store_u32(out_id, dx, dy, LOWP_N, &raw0);
            mem.store_u32(out_id, dx + LOWP_N, dy, LOWP_N, &raw1);
            dx += 2 * LOWP_N;
        }
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let mut raw = [0u32; LOWP_N];
            mem.load_u32(dst_id, dx, dy, count, &mut raw);
            let (mut dr, mut dg, mut db, mut da) =
                ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
            from_8888(&raw, &mut dr, &mut dg, &mut db, &mut da);
            for i in 0..LOWP_N {
                if ACCURATE {
                    dr[i] = rgba[0].wrapping_add(div255_accurate(dr[i].wrapping_mul(ia)));
                    dg[i] = rgba[1].wrapping_add(div255_accurate(dg[i].wrapping_mul(ia)));
                    db[i] = rgba[2].wrapping_add(div255_accurate(db[i].wrapping_mul(ia)));
                    da[i] = rgba[3].wrapping_add(div255_accurate(da[i].wrapping_mul(ia)));
                } else {
                    dr[i] = rgba[0].wrapping_add(div255(dr[i].wrapping_mul(ia)));
                    dg[i] = rgba[1].wrapping_add(div255(dg[i].wrapping_mul(ia)));
                    db[i] = rgba[2].wrapping_add(div255(db[i].wrapping_mul(ia)));
                    da[i] = rgba[3].wrapping_add(div255(da[i].wrapping_mul(ia)));
                }
            }
            to_8888(&dr, &dg, &db, &da, &mut raw);
            mem.store_u32(out_id, dx, dy, count, &raw);
            dx += count;
        }
    }
    if (xlimit - x0) % LOWP_N != 0 {
        mem.set_tail(0xFF);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2")]
fn try_run_fast_lowp_avx512<M: LowpMemory>(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) -> bool {
    if let Some(mut rgba) = stages.first().copied().and_then(const_color_stage) {
        let mut rest = &stages[1..];
        if matches!(rest.first(), Some(LowpStage::Clamp01)) {
            rgba = [
                rgba[0].min(255),
                rgba[1].min(255),
                rgba[2].min(255),
                rgba[3].min(255),
            ];
            rest = &rest[1..];
        }
        match rest {
            [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Store8888 { mem_id: out_id }]
            | [LowpStage::Load8888Dst { mem_id: dst_id }, LowpStage::SrcOver, LowpStage::Clamp01, LowpStage::Store8888 { mem_id: out_id }] =>
            {
                fast_const_srcover_avx512::<true, _>(x0, y0, xlimit, ylimit, mem, *dst_id, *out_id, rgba);
                return true;
            }
            [LowpStage::SrcOverRgba8888 { mem_id }] => {
                fast_const_srcover_avx512::<false, _>(x0, y0, xlimit, ylimit, mem, *mem_id, *mem_id, rgba);
                return true;
            }
            _ => {}
        }
    }
    false
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
fn run_general_loop_avx512<M: LowpMemory>(
    can_strip_mine: bool,
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut M,
) {
    const STRIP: usize = 4;
    const STRIP_PX: usize = STRIP * LOWP_N;

    for dy in y0..ylimit {
        let mut dx = x0;
        if can_strip_mine {
            while dx + STRIP_PX <= xlimit {
                let mut regs = [LowpRegs::default(); STRIP];
                for &stage in stages {
                    match stage {
                        LowpStage::BilerpClamp8888 { gather_id } => {
                            let (r01, r23) = regs.split_at_mut(2);
                            let (r0, r1) = r01.split_at_mut(1);
                            let x0 = join_f32(&r0[0].r, &r0[0].g);
                            let y0 = join_f32(&r0[0].b, &r0[0].a);
                            let x1 = join_f32(&r1[0].r, &r1[0].g);
                            let y1 = join_f32(&r1[0].b, &r1[0].a);
                            bilerp_clamp_8888_pair_avx512::<false, _>(
                                mem, gather_id, &x0, &y0, &x1, &y1, &mut r0[0], &mut r1[0],
                            );
                            let (r2, r3) = r23.split_at_mut(1);
                            let x2 = join_f32(&r2[0].r, &r2[0].g);
                            let y2 = join_f32(&r2[0].b, &r2[0].a);
                            let x3 = join_f32(&r3[0].r, &r3[0].g);
                            let y3 = join_f32(&r3[0].b, &r3[0].a);
                            bilerp_clamp_8888_pair_avx512::<false, _>(
                                mem, gather_id, &x2, &y2, &x3, &y3, &mut r2[0], &mut r3[0],
                            );
                        }
                        LowpStage::BilerpClamp8888UniformY { gather_id } => {
                            let (r01, r23) = regs.split_at_mut(2);
                            let (r0, r1) = r01.split_at_mut(1);
                            let x0 = join_f32(&r0[0].r, &r0[0].g);
                            let y0 = join_f32(&r0[0].b, &r0[0].a);
                            let x1 = join_f32(&r1[0].r, &r1[0].g);
                            let y1 = join_f32(&r1[0].b, &r1[0].a);
                            bilerp_clamp_8888_pair_avx512::<true, _>(
                                mem, gather_id, &x0, &y0, &x1, &y1, &mut r0[0], &mut r1[0],
                            );
                            let (r2, r3) = r23.split_at_mut(1);
                            let x2 = join_f32(&r2[0].r, &r2[0].g);
                            let y2 = join_f32(&r2[0].b, &r2[0].a);
                            let x3 = join_f32(&r3[0].r, &r3[0].g);
                            let y3 = join_f32(&r3[0].b, &r3[0].a);
                            bilerp_clamp_8888_pair_avx512::<true, _>(
                                mem, gather_id, &x2, &y2, &x3, &y3, &mut r2[0], &mut r3[0],
                            );
                        }
                        other => {
                            exec_stage_batch(other, dx, dy, LOWP_N, STRIP, mem, &mut regs);
                        }
                    }
                }
                dx += STRIP_PX;
            }
        }
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let is_tail = count < LOWP_N;
            if is_tail {
                mem.set_tail(count as u8);
            }
            let mut regs = LowpRegs::default();
            for &stage in stages {
                match stage {
                    LowpStage::BilerpClamp8888 { gather_id } => {
                        let x = join_f32(&regs.r, &regs.g);
                        let y = join_f32(&regs.b, &regs.a);
                        bilerp_clamp_8888_avx2::<false, _>(mem, gather_id, &x, &y, count, &mut regs);
                    }
                    LowpStage::BilerpClamp8888UniformY { gather_id } => {
                        let x = join_f32(&regs.r, &regs.g);
                        let y = join_f32(&regs.b, &regs.a);
                        bilerp_clamp_8888_avx2::<true, _>(mem, gather_id, &x, &y, count, &mut regs);
                    }
                    other => exec_stage::<false, _>(other, dx, dy, count, mem, &mut regs),
                }
            }
            if is_tail {
                mem.set_tail(0xFF);
            }
            dx += count;
        }
    }
}

#[cold]
#[inline(never)]
fn store_debug_f32(
    mem: &mut dyn LowpMemory,
    mem_id: usize,
    dx: usize,
    dy: usize,
    count: usize,
    lane: &[f32; LOWP_N],
) {
    let mut px = [0u32; LOWP_N];
    for i in 0..LOWP_N {
        let l = lane[i];
        let al = abs_f(l);
        let r2 = ((al / 256.0f32) as u32) & 0xFF;
        let g2 = (al as u32) & 0xFF;
        let b2 = ((al * 256.0f32) as u32) & 0xFF;
        let a2 = min_f(max_f(l * -256.0f32 * 256.0f32, 0.0f32), 255.0f32) as u32;
        px[i] = r2 | (g2 << 8) | (b2 << 16) | (a2 << 24);
    }
    mem.store_u32(mem_id, dx, dy, count, &px);
}

#[cold]
#[inline(never)]
fn store_debug_u16(
    mem: &mut dyn LowpMemory,
    mem_id: usize,
    dx: usize,
    dy: usize,
    count: usize,
    lane: &[u16; LOWP_N],
) {
    let mut px = [0u32; LOWP_N];
    for i in 0..LOWP_N {
        let v = lane[i];
        px[i] = (((v & 0xFF00) >> 8) | ((v & 0x00FF) << 8)) as u32;
    }
    mem.store_u32(mem_id, dx, dy, count, &px);
}
