//! Graphite Vello compute pipeline descriptors, resource binding layouts,
//! coordinate/paint conversion, and dispatch-group planning.
//!
//! Replaces logic from:
//! - `src/gpu/graphite/compute/VelloComputeSteps.cpp`
//! - `src/gpu/graphite/compute/VelloRenderer.cpp`

/// Shared resource slot indices matching `kVelloSlot_*` in `VelloComputeSteps.h`.
pub mod slots {
    pub const CONFIG_UNIFORM: i32 = 0;
    pub const SCENE: i32 = 1;
    pub const TAG_MONOID: i32 = 2;
    pub const PATHTAG_REDUCE_OUTPUT: i32 = 3;
    pub const LARGE_PATHTAG_REDUCE_FIRST_PASS_OUTPUT: i32 = 3;
    pub const LARGE_PATHTAG_REDUCE_SECOND_PASS_OUTPUT: i32 = 4;
    pub const LARGE_PATHTAG_SCAN_FIRST_PASS_OUTPUT: i32 = 5;
    pub const PATH_BBOXES: i32 = 6;
    pub const LINES: i32 = 7;
    pub const DRAW_REDUCE_OUTPUT: i32 = 8;
    pub const DRAW_MONOID: i32 = 9;
    pub const INFO_BIN_DATA: i32 = 10;
    pub const CLIP_INPUT: i32 = 11;
    pub const CLIP_BICYCLIC: i32 = 12;
    pub const CLIP_ELEMENT: i32 = 13;
    pub const CLIP_BBOXES: i32 = 14;
    pub const DRAW_BBOXES: i32 = 15;
    pub const BUMP_ALLOC: i32 = 16;
    pub const BIN_HEADER: i32 = 17;
    pub const PATH: i32 = 18;
    pub const TILE: i32 = 19;
    pub const SEGMENT_COUNTS: i32 = 20;
    pub const SEGMENTS: i32 = 21;
    pub const PTCL: i32 = 22;
    pub const OUTPUT_IMAGE: i32 = 23;
    pub const GRADIENT_IMAGE: i32 = 24;
    pub const IMAGE_ATLAS: i32 = 25;
    pub const INDIRECT_COUNT: i32 = 26;
    pub const MASK_LUT: i32 = 27;
}

/// Resource type enum matching `ComputeStep::ResourceType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VelloResourceType {
    UniformBuffer = 0,
    StorageBuffer = 1,
    ReadOnlyStorageBuffer = 2,
    IndirectBuffer = 3,
    WriteOnlyStorageTexture = 4,
    ReadOnlyTexture = 5,
    SampledTexture = 6,
}

/// Resource policy enum matching `ComputeStep::ResourcePolicy`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VelloResourcePolicy {
    None = 0,
    Clear = 1,
    Mapped = 2,
}

/// Resource descriptor for a single compute step binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VelloResourceDesc {
    pub resource_type: VelloResourceType,
    pub policy: VelloResourcePolicy,
    pub slot: i32,
}

/// Native shader format matching `ComputeStep::NativeShaderFormat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VelloNativeShaderFormat {
    Wgsl = 0,
    Msl = 1,
}

/// Returns the entry point name for the requested native shader format.
pub const fn native_shader_entry_point(format: VelloNativeShaderFormat) -> &'static str {
    match format {
        VelloNativeShaderFormat::Wgsl => "main",
        VelloNativeShaderFormat::Msl => "main_",
    }
}

/// All Vello compute step kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VelloStepKind {
    PathtagReduce = 0,
    PathtagScanSmall = 1,
    PathtagReduce2 = 2,
    PathtagScan1 = 3,
    PathtagScanLarge = 4,
    BboxClear = 5,
    Flatten = 6,
    DrawReduce = 7,
    DrawLeaf = 8,
    ClipReduce = 9,
    ClipLeaf = 10,
    Binning = 11,
    TileAlloc = 12,
    PathCountSetup = 13,
    PathCount = 14,
    BackdropDyn = 15,
    Coarse = 16,
    PathTilingSetup = 17,
    PathTiling = 18,
    FineArea = 19,
    FineMsaa16 = 20,
    FineMsaa8 = 21,
}

impl VelloStepKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::PathtagReduce),
            1 => Some(Self::PathtagScanSmall),
            2 => Some(Self::PathtagReduce2),
            3 => Some(Self::PathtagScan1),
            4 => Some(Self::PathtagScanLarge),
            5 => Some(Self::BboxClear),
            6 => Some(Self::Flatten),
            7 => Some(Self::DrawReduce),
            8 => Some(Self::DrawLeaf),
            9 => Some(Self::ClipReduce),
            10 => Some(Self::ClipLeaf),
            11 => Some(Self::Binning),
            12 => Some(Self::TileAlloc),
            13 => Some(Self::PathCountSetup),
            14 => Some(Self::PathCount),
            15 => Some(Self::BackdropDyn),
            16 => Some(Self::Coarse),
            17 => Some(Self::PathTilingSetup),
            18 => Some(Self::PathTiling),
            19 => Some(Self::FineArea),
            20 => Some(Self::FineMsaa16),
            21 => Some(Self::FineMsaa8),
            _ => None,
        }
    }
}

const fn buf(
    slot: i32,
    resource_type: VelloResourceType,
    policy: VelloResourcePolicy,
) -> VelloResourceDesc {
    VelloResourceDesc {
        resource_type,
        policy,
        slot,
    }
}

use slots::*;
use VelloResourcePolicy as Pol;
use VelloResourceType as Ty;

static PATHTAG_REDUCE_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::Mapped),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::Mapped),
    buf(PATHTAG_REDUCE_OUTPUT, Ty::StorageBuffer, Pol::None),
];

static PATHTAG_SCAN_SMALL_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATHTAG_REDUCE_OUTPUT, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TAG_MONOID, Ty::StorageBuffer, Pol::None),
];

static PATHTAG_REDUCE2_RES: &[VelloResourceDesc] = &[
    buf(
        LARGE_PATHTAG_REDUCE_FIRST_PASS_OUTPUT,
        Ty::ReadOnlyStorageBuffer,
        Pol::None,
    ),
    buf(
        LARGE_PATHTAG_REDUCE_SECOND_PASS_OUTPUT,
        Ty::StorageBuffer,
        Pol::None,
    ),
];

static PATHTAG_SCAN1_RES: &[VelloResourceDesc] = &[
    buf(
        LARGE_PATHTAG_REDUCE_FIRST_PASS_OUTPUT,
        Ty::ReadOnlyStorageBuffer,
        Pol::None,
    ),
    buf(
        LARGE_PATHTAG_REDUCE_SECOND_PASS_OUTPUT,
        Ty::ReadOnlyStorageBuffer,
        Pol::None,
    ),
    buf(
        LARGE_PATHTAG_SCAN_FIRST_PASS_OUTPUT,
        Ty::StorageBuffer,
        Pol::None,
    ),
];

static PATHTAG_SCAN_LARGE_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(
        LARGE_PATHTAG_SCAN_FIRST_PASS_OUTPUT,
        Ty::ReadOnlyStorageBuffer,
        Pol::None,
    ),
    buf(TAG_MONOID, Ty::StorageBuffer, Pol::None),
];

static BBOX_CLEAR_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::StorageBuffer, Pol::None),
];

static FLATTEN_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TAG_MONOID, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::StorageBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::Clear),
    buf(LINES, Ty::StorageBuffer, Pol::None),
];

static DRAW_REDUCE_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_REDUCE_OUTPUT, Ty::StorageBuffer, Pol::None),
];

static DRAW_LEAF_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_REDUCE_OUTPUT, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_MONOID, Ty::StorageBuffer, Pol::None),
    buf(INFO_BIN_DATA, Ty::StorageBuffer, Pol::None),
    buf(CLIP_INPUT, Ty::StorageBuffer, Pol::None),
];

static CLIP_REDUCE_RES: &[VelloResourceDesc] = &[
    buf(CLIP_INPUT, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(CLIP_BICYCLIC, Ty::StorageBuffer, Pol::None),
    buf(CLIP_ELEMENT, Ty::StorageBuffer, Pol::None),
];

static CLIP_LEAF_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(CLIP_INPUT, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(CLIP_BICYCLIC, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(CLIP_ELEMENT, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_MONOID, Ty::StorageBuffer, Pol::None),
    buf(CLIP_BBOXES, Ty::StorageBuffer, Pol::None),
];

static BINNING_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(DRAW_MONOID, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(CLIP_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_BBOXES, Ty::StorageBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(INFO_BIN_DATA, Ty::StorageBuffer, Pol::None),
    buf(BIN_HEADER, Ty::StorageBuffer, Pol::None),
];

static TILE_ALLOC_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_BBOXES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(PATH, Ty::StorageBuffer, Pol::None),
    buf(TILE, Ty::StorageBuffer, Pol::None),
];

static PATH_COUNT_SETUP_RES: &[VelloResourceDesc] = &[
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(INDIRECT_COUNT, Ty::StorageBuffer, Pol::None),
];

static PATH_COUNT_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(LINES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TILE, Ty::StorageBuffer, Pol::None),
    buf(SEGMENT_COUNTS, Ty::StorageBuffer, Pol::None),
];

static BACKDROP_DYN_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(PATH, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TILE, Ty::StorageBuffer, Pol::None),
];

static COARSE_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SCENE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(DRAW_MONOID, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(BIN_HEADER, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(INFO_BIN_DATA, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TILE, Ty::StorageBuffer, Pol::None),
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(PTCL, Ty::StorageBuffer, Pol::None),
];

static PATH_TILING_SETUP_RES: &[VelloResourceDesc] = &[
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(INDIRECT_COUNT, Ty::StorageBuffer, Pol::None),
    buf(PTCL, Ty::StorageBuffer, Pol::None),
];

static PATH_TILING_RES: &[VelloResourceDesc] = &[
    buf(BUMP_ALLOC, Ty::StorageBuffer, Pol::None),
    buf(SEGMENT_COUNTS, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(LINES, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PATH, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(TILE, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(SEGMENTS, Ty::StorageBuffer, Pol::None),
];

static FINE_AREA_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SEGMENTS, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PTCL, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(INFO_BIN_DATA, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(OUTPUT_IMAGE, Ty::WriteOnlyStorageTexture, Pol::None),
];

static FINE_MSAA_RES: &[VelloResourceDesc] = &[
    buf(CONFIG_UNIFORM, Ty::UniformBuffer, Pol::None),
    buf(SEGMENTS, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(PTCL, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(INFO_BIN_DATA, Ty::ReadOnlyStorageBuffer, Pol::None),
    buf(OUTPUT_IMAGE, Ty::WriteOnlyStorageTexture, Pol::None),
    buf(MASK_LUT, Ty::ReadOnlyStorageBuffer, Pol::Mapped),
];

/// Returns the static resource binding descriptor table for a Vello compute step.
pub fn step_resources(step: VelloStepKind) -> &'static [VelloResourceDesc] {
    match step {
        VelloStepKind::PathtagReduce => PATHTAG_REDUCE_RES,
        VelloStepKind::PathtagScanSmall => PATHTAG_SCAN_SMALL_RES,
        VelloStepKind::PathtagReduce2 => PATHTAG_REDUCE2_RES,
        VelloStepKind::PathtagScan1 => PATHTAG_SCAN1_RES,
        VelloStepKind::PathtagScanLarge => PATHTAG_SCAN_LARGE_RES,
        VelloStepKind::BboxClear => BBOX_CLEAR_RES,
        VelloStepKind::Flatten => FLATTEN_RES,
        VelloStepKind::DrawReduce => DRAW_REDUCE_RES,
        VelloStepKind::DrawLeaf => DRAW_LEAF_RES,
        VelloStepKind::ClipReduce => CLIP_REDUCE_RES,
        VelloStepKind::ClipLeaf => CLIP_LEAF_RES,
        VelloStepKind::Binning => BINNING_RES,
        VelloStepKind::TileAlloc => TILE_ALLOC_RES,
        VelloStepKind::PathCountSetup => PATH_COUNT_SETUP_RES,
        VelloStepKind::PathCount => PATH_COUNT_RES,
        VelloStepKind::BackdropDyn => BACKDROP_DYN_RES,
        VelloStepKind::Coarse => COARSE_RES,
        VelloStepKind::PathTilingSetup => PATH_TILING_SETUP_RES,
        VelloStepKind::PathTiling => PATH_TILING_RES,
        VelloStepKind::FineArea => FINE_AREA_RES,
        VelloStepKind::FineMsaa16 | VelloStepKind::FineMsaa8 => FINE_MSAA_RES,
    }
}

/// Converts a 3x3 SkMatrix (`[m0..m8]`) into Vello's 2x3 column-major affine `[m0, m3, m1, m4, m2, m5]`.
pub const fn matrix_to_vello_affine(m: &[f32; 9]) -> [f32; 6] {
    [m[0], m[3], m[1], m[4], m[2], m[5]]
}

/// Converts a clamped unpremultiplied RGBA float color to `[r, g, b, a]` bytes,
/// matching `SkColor4f::toSkColor()`.
pub fn color4f_to_rgba8(r: f32, g: f32, b: f32, a: f32) -> [u8; 4] {
    #[inline]
    fn to_u8(v: f32) -> u8 {
        let clamped = if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) };
        (clamped * 255.0 + 0.5) as u8
    }
    [to_u8(r), to_u8(g), to_u8(b), to_u8(a)]
}

/// Maps `SkPathFillType` (`0=Winding, 1=EvenOdd, 2=InverseWinding, 3=InverseEvenOdd`)
/// to Vello fill rule (`0=NonZero, 1=EvenOdd`).
pub const fn map_fill_type(sk_fill_type: i32) -> i32 {
    match sk_fill_type {
        1 | 3 => 1, // EvenOdd
        _ => 0,     // NonZero
    }
}

/// Computes conic-to-quad approximation tolerance in local space (`0.25 / max_scale_factor`).
pub fn conic_tolerance(max_scale_factor: f32) -> f32 {
    0.25 / max_scale_factor
}

/// Validates and clamps render target dimensions against texture dimensions.
/// Returns `Some((clamped_w, clamped_h))` if valid and non-empty.
pub fn clamp_render_dimensions(
    scene_empty: bool,
    param_w: u32,
    param_h: u32,
    target_w: i32,
    target_h: i32,
) -> Option<(u32, u32)> {
    if scene_empty || param_w == 0 || param_h == 0 || target_w <= 0 || target_h <= 0 {
        return None;
    }
    Some((param_w.min(target_w as u32), param_h.min(target_h as u32)))
}

/// 3D workgroup count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkgroupCount {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

impl WorkgroupCount {
    pub const fn scalar_size(self) -> u64 {
        (self.x as u64) * (self.y as u64) * (self.z as u64)
    }
}

/// Antialiasing mode matching `VelloAaConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum VelloAaConfig {
    AnalyticArea = 0,
    Msaa16 = 1,
    Msaa8 = 2,
}

impl VelloAaConfig {
    pub const fn fine_step(self) -> VelloStepKind {
        match self {
            Self::AnalyticArea => VelloStepKind::FineArea,
            Self::Msaa16 => VelloStepKind::FineMsaa16,
            Self::Msaa8 => VelloStepKind::FineMsaa8,
        }
    }
}

/// Input dispatch counts for all Vello pipeline stages.
#[derive(Debug, Clone, Copy, Default)]
pub struct VelloDispatchInfo {
    pub use_large_path_scan: bool,
    pub path_reduce: WorkgroupCount,
    pub path_reduce2: WorkgroupCount,
    pub path_scan1: WorkgroupCount,
    pub path_scan: WorkgroupCount,
    pub bbox_clear: WorkgroupCount,
    pub flatten: WorkgroupCount,
    pub draw_reduce: WorkgroupCount,
    pub draw_leaf: WorkgroupCount,
    pub clip_reduce: WorkgroupCount,
    pub clip_leaf: WorkgroupCount,
    pub binning: WorkgroupCount,
    pub tile_alloc: WorkgroupCount,
    pub path_count_setup: WorkgroupCount,
    pub backdrop: WorkgroupCount,
    pub coarse: WorkgroupCount,
    pub path_tiling_setup: WorkgroupCount,
    pub fine: WorkgroupCount,
}

/// Input buffer sizes computed by Vello's render config.
#[derive(Debug, Clone, Copy, Default)]
pub struct VelloBufferSizes {
    pub bump_alloc: usize,
    pub path_monoids: usize,
    pub path_reduced: usize,
    pub path_reduced2: usize,
    pub path_reduced_scan: usize,
    pub path_bboxes: usize,
    pub lines: usize,
    pub draw_reduced: usize,
    pub draw_monoids: usize,
    pub bin_data: usize,
    pub clip_inps: usize,
    pub clip_bboxes: usize,
    pub clip_bics: usize,
    pub clip_els: usize,
    pub draw_bboxes: usize,
    pub bin_headers: usize,
    pub paths: usize,
    pub tiles: usize,
    pub indirect_count: usize,
    pub seg_counts: usize,
    pub segments: usize,
    pub ptcl: usize,
}

/// Ordered action in a Vello `DispatchGroup` construction plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VelloPlanOp {
    /// Allocate a scratch storage buffer of `size` bytes, assign to `slot`, optionally clearing it.
    AllocScratch {
        handle_id: u8,
        slot: i32,
        size: usize,
        clear: bool,
    },
    /// Allocate an indirect storage buffer (always cleared) and assign to `slot`.
    AllocIndirect { slot: i32, size: usize },
    /// Release a scratch buffer allocator (`BufferSubAllocator::reset()`).
    ReleaseScratch { handle_id: u8 },
    /// Append a direct compute dispatch step.
    DispatchDirect {
        step: VelloStepKind,
        wg: WorkgroupCount,
    },
    /// Append an indirect compute dispatch step using the allocated indirect buffer.
    DispatchIndirect { step: VelloStepKind },
    /// Assign the shared output image texture to `kVelloSlot_OutputImage`.
    AssignOutputTexture { slot: i32 },
}

/// Scratch buffer handle IDs used by `build_vello_dispatch_plan`.
pub mod scratch_ids {
    pub const BUMP: u8 = 0;
    pub const TAG_MONOIDS: u8 = 1;
    pub const PATHTAG_REDUCE_OUT: u8 = 2;
    pub const REDUCED2: u8 = 3;
    pub const REDUCED_SCAN: u8 = 4;
    pub const PATH_BBOXES: u8 = 5;
    pub const LINES: u8 = 6;
    pub const DRAW_REDUCED: u8 = 7;
    pub const DRAW_MONOIDS: u8 = 8;
    pub const BIN_DATA: u8 = 9;
    pub const CLIP_INPUT: u8 = 10;
    pub const CLIP_BBOXES: u8 = 11;
    pub const CLIP_BIC: u8 = 12;
    pub const CLIP_ELS: u8 = 13;
    pub const DRAW_BBOXES: u8 = 14;
    pub const BIN_HEADERS: u8 = 15;
    pub const PATHS: u8 = 16;
    pub const TILES: u8 = 17;
    pub const SEG_COUNTS: u8 = 18;
    pub const SEGMENTS: u8 = 19;
    pub const PTCL: u8 = 20;
    pub const COUNT: usize = 21;
}

/// Builds the complete ordered Vello compute dispatch plan, matching
/// `VelloRenderer::renderScene` in exact allocation, release, and dispatch order.
pub fn build_vello_dispatch_plan(
    dispatch: &VelloDispatchInfo,
    sizes: &VelloBufferSizes,
    aa_config: VelloAaConfig,
) -> Vec<VelloPlanOp> {
    use scratch_ids as S;
    let mut ops = Vec::with_capacity(64);

    // Bump buffer allocated early and cleared ahead of entire DispatchGroup.
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::BUMP,
        slot: BUMP_ALLOC,
        size: sizes.bump_alloc,
        clear: true,
    });

    // path_reduce + scan
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::TAG_MONOIDS,
        slot: TAG_MONOID,
        size: sizes.path_monoids,
        clear: false,
    });
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::PATHTAG_REDUCE_OUT,
        slot: PATHTAG_REDUCE_OUTPUT,
        size: sizes.path_reduced,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::PathtagReduce,
        wg: dispatch.path_reduce,
    });

    if dispatch.use_large_path_scan {
        ops.push(VelloPlanOp::AllocScratch {
            handle_id: S::REDUCED2,
            slot: LARGE_PATHTAG_REDUCE_SECOND_PASS_OUTPUT,
            size: sizes.path_reduced2,
            clear: false,
        });
        ops.push(VelloPlanOp::AllocScratch {
            handle_id: S::REDUCED_SCAN,
            slot: LARGE_PATHTAG_SCAN_FIRST_PASS_OUTPUT,
            size: sizes.path_reduced_scan,
            clear: false,
        });
        ops.push(VelloPlanOp::DispatchDirect {
            step: VelloStepKind::PathtagReduce2,
            wg: dispatch.path_reduce2,
        });
        ops.push(VelloPlanOp::DispatchDirect {
            step: VelloStepKind::PathtagScan1,
            wg: dispatch.path_scan1,
        });
        ops.push(VelloPlanOp::DispatchDirect {
            step: VelloStepKind::PathtagScanLarge,
            wg: dispatch.path_scan,
        });
        ops.push(VelloPlanOp::ReleaseScratch {
            handle_id: S::REDUCED_SCAN,
        });
        ops.push(VelloPlanOp::ReleaseScratch {
            handle_id: S::REDUCED2,
        });
    } else {
        ops.push(VelloPlanOp::DispatchDirect {
            step: VelloStepKind::PathtagScanSmall,
            wg: dispatch.path_scan,
        });
    }
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::PATHTAG_REDUCE_OUT,
    });

    // bbox_clear
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::PATH_BBOXES,
        slot: PATH_BBOXES,
        size: sizes.path_bboxes,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::BboxClear,
        wg: dispatch.bbox_clear,
    });

    // flatten
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::LINES,
        slot: LINES,
        size: sizes.lines,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::Flatten,
        wg: dispatch.flatten,
    });
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::TAG_MONOIDS,
    });

    // draw_reduce
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::DRAW_REDUCED,
        slot: DRAW_REDUCE_OUTPUT,
        size: sizes.draw_reduced,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::DrawReduce,
        wg: dispatch.draw_reduce,
    });

    // draw_leaf
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::DRAW_MONOIDS,
        slot: DRAW_MONOID,
        size: sizes.draw_monoids,
        clear: false,
    });
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::BIN_DATA,
        slot: INFO_BIN_DATA,
        size: sizes.bin_data,
        clear: false,
    });
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::CLIP_INPUT,
        slot: CLIP_INPUT,
        size: sizes.clip_inps,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::DrawLeaf,
        wg: dispatch.draw_leaf,
    });
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::DRAW_REDUCED,
    });

    // clip_reduce, clip_leaf
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::CLIP_BBOXES,
        slot: CLIP_BBOXES,
        size: sizes.clip_bboxes,
        clear: false,
    });
    let do_clip_reduce = dispatch.clip_reduce.scalar_size() > 0;
    let do_clip_leaf = dispatch.clip_leaf.scalar_size() > 0;
    if do_clip_reduce || do_clip_leaf {
        ops.push(VelloPlanOp::AllocScratch {
            handle_id: S::CLIP_BIC,
            slot: CLIP_BICYCLIC,
            size: sizes.clip_bics,
            clear: false,
        });
        ops.push(VelloPlanOp::AllocScratch {
            handle_id: S::CLIP_ELS,
            slot: CLIP_ELEMENT,
            size: sizes.clip_els,
            clear: false,
        });
        if do_clip_reduce {
            ops.push(VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipReduce,
                wg: dispatch.clip_reduce,
            });
        }
        if do_clip_leaf {
            ops.push(VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipLeaf,
                wg: dispatch.clip_leaf,
            });
        }
        ops.push(VelloPlanOp::ReleaseScratch {
            handle_id: S::CLIP_ELS,
        });
        ops.push(VelloPlanOp::ReleaseScratch {
            handle_id: S::CLIP_BIC,
        });
    }
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::CLIP_INPUT,
    });

    // binning
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::DRAW_BBOXES,
        slot: DRAW_BBOXES,
        size: sizes.draw_bboxes,
        clear: false,
    });
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::BIN_HEADERS,
        slot: BIN_HEADER,
        size: sizes.bin_headers,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::Binning,
        wg: dispatch.binning,
    });
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::PATH_BBOXES,
    });
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::CLIP_BBOXES,
    });

    // tile_alloc
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::PATHS,
        slot: PATH,
        size: sizes.paths,
        clear: false,
    });
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::TILES,
        slot: TILE,
        size: sizes.tiles,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::TileAlloc,
        wg: dispatch.tile_alloc,
    });
    ops.push(VelloPlanOp::ReleaseScratch {
        handle_id: S::DRAW_BBOXES,
    });

    // path_count_setup
    ops.push(VelloPlanOp::AllocIndirect {
        slot: INDIRECT_COUNT,
        size: sizes.indirect_count,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::PathCountSetup,
        wg: dispatch.path_count_setup,
    });

    // path_count
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::SEG_COUNTS,
        slot: SEGMENT_COUNTS,
        size: sizes.seg_counts,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchIndirect {
        step: VelloStepKind::PathCount,
    });

    // backdrop
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::BackdropDyn,
        wg: dispatch.backdrop,
    });

    // coarse
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::PTCL,
        slot: PTCL,
        size: sizes.ptcl,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::Coarse,
        wg: dispatch.coarse,
    });

    // path_tiling_setup
    ops.push(VelloPlanOp::DispatchDirect {
        step: VelloStepKind::PathTilingSetup,
        wg: dispatch.path_tiling_setup,
    });

    // path_tiling
    ops.push(VelloPlanOp::AllocScratch {
        handle_id: S::SEGMENTS,
        slot: SEGMENTS,
        size: sizes.segments,
        clear: false,
    });
    ops.push(VelloPlanOp::DispatchIndirect {
        step: VelloStepKind::PathTiling,
    });

    // fine
    ops.push(VelloPlanOp::AssignOutputTexture { slot: OUTPUT_IMAGE });
    ops.push(VelloPlanOp::DispatchDirect {
        step: aa_config.fine_step(),
        wg: dispatch.fine,
    });

    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_resource_counts_match_upstream() {
        assert_eq!(step_resources(VelloStepKind::PathtagReduce).len(), 3);
        assert_eq!(step_resources(VelloStepKind::PathtagScanSmall).len(), 4);
        assert_eq!(step_resources(VelloStepKind::PathtagReduce2).len(), 2);
        assert_eq!(step_resources(VelloStepKind::PathtagScan1).len(), 3);
        assert_eq!(step_resources(VelloStepKind::PathtagScanLarge).len(), 4);
        assert_eq!(step_resources(VelloStepKind::Flatten).len(), 6);
        assert_eq!(step_resources(VelloStepKind::Flatten)[4].policy, Pol::Clear);
        assert_eq!(step_resources(VelloStepKind::Coarse).len(), 9);
        assert_eq!(step_resources(VelloStepKind::FineArea).len(), 5);
        assert_eq!(step_resources(VelloStepKind::FineMsaa16).len(), 6);
        assert_eq!(step_resources(VelloStepKind::FineMsaa8).len(), 6);
        assert_eq!(step_resources(VelloStepKind::FineMsaa8)[5].slot, MASK_LUT);
    }

    #[test]
    fn shader_entry_points_and_conversions() {
        assert_eq!(
            native_shader_entry_point(VelloNativeShaderFormat::Wgsl),
            "main"
        );
        assert_eq!(
            native_shader_entry_point(VelloNativeShaderFormat::Msl),
            "main_"
        );
        assert_eq!(
            matrix_to_vello_affine(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 0.0, 1.0]),
            [1.0, 4.0, 2.0, 5.0, 3.0, 6.0]
        );
        assert_eq!(color4f_to_rgba8(1.0, 0.5, 0.0, 1.0), [255, 128, 0, 255]);
        assert_eq!(color4f_to_rgba8(-1.0, 2.0, f32::NAN, 0.0), [0, 255, 0, 0]);
        assert_eq!(map_fill_type(0), 0);
        assert_eq!(map_fill_type(1), 1);
        assert_eq!(map_fill_type(2), 0);
        assert_eq!(map_fill_type(3), 1);
    }

    #[test]
    fn clamp_dimensions_validation() {
        assert_eq!(clamp_render_dimensions(true, 100, 100, 100, 100), None);
        assert_eq!(clamp_render_dimensions(false, 0, 100, 100, 100), None);
        assert_eq!(clamp_render_dimensions(false, 100, 100, 0, 100), None);
        assert_eq!(clamp_render_dimensions(false, 100, 100, -1, 100), None);
        assert_eq!(
            clamp_render_dimensions(false, 500, 200, 300, 400),
            Some((300, 200))
        );
    }

    #[test]
    fn dispatch_plan_small_vs_large_and_clips() {
        let mut d = VelloDispatchInfo {
            use_large_path_scan: false,
            path_reduce: WorkgroupCount { x: 1, y: 1, z: 1 },
            path_scan: WorkgroupCount { x: 1, y: 1, z: 1 },
            fine: WorkgroupCount { x: 4, y: 4, z: 1 },
            ..Default::default()
        };
        let sizes = VelloBufferSizes::default();
        let small = build_vello_dispatch_plan(&d, &sizes, VelloAaConfig::AnalyticArea);
        assert!(small.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::PathtagScanSmall,
                ..
            }
        )));
        assert!(!small.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipReduce | VelloStepKind::ClipLeaf,
                ..
            }
        )));
        assert!(matches!(
            small.last(),
            Some(VelloPlanOp::DispatchDirect {
                step: VelloStepKind::FineArea,
                ..
            })
        ));

        d.use_large_path_scan = true;
        d.clip_reduce = WorkgroupCount { x: 2, y: 1, z: 1 };
        d.clip_leaf = WorkgroupCount { x: 2, y: 1, z: 1 };
        let large = build_vello_dispatch_plan(&d, &sizes, VelloAaConfig::Msaa16);
        assert!(large.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::PathtagScanLarge,
                ..
            }
        )));
        assert!(large.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipReduce,
                ..
            }
        )));
        assert!(large.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipLeaf,
                ..
            }
        )));
        assert!(matches!(
            large.last(),
            Some(VelloPlanOp::DispatchDirect {
                step: VelloStepKind::FineMsaa16,
                ..
            })
        ));
    }

    #[test]
    fn step_kind_from_i32_and_msaa8_dispatch() {
        for i in 0..=21 {
            assert!(VelloStepKind::from_i32(i).is_some());
            assert!(!step_resources(VelloStepKind::from_i32(i).unwrap()).is_empty());
        }
        assert!(VelloStepKind::from_i32(-1).is_none());
        assert!(VelloStepKind::from_i32(22).is_none());

        let d = VelloDispatchInfo {
            clip_reduce: WorkgroupCount { x: 0, y: 0, z: 0 },
            clip_leaf: WorkgroupCount { x: 1, y: 1, z: 1 },
            ..Default::default()
        };
        let plan = build_vello_dispatch_plan(&d, &VelloBufferSizes::default(), VelloAaConfig::Msaa8);
        assert!(!plan.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipReduce,
                ..
            }
        )));
        assert!(plan.iter().any(|op| matches!(
            op,
            VelloPlanOp::DispatchDirect {
                step: VelloStepKind::ClipLeaf,
                ..
            }
        )));
        assert!(matches!(
            plan.last(),
            Some(VelloPlanOp::DispatchDirect {
                step: VelloStepKind::FineMsaa8,
                ..
            })
        ));
        assert!((conic_tolerance(2.0) - 0.125).abs() < 1e-6);
    }
}
