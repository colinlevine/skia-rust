//! Graphite Metal resource planners:
//! - `MtlBuffer.mm` (storage mode, purgeability, map/unmap behavior)
//! - `MtlTexture.mm` (validation, mip level count, texture type, transience)
//! - `MtlSampler.mm` (descriptor mapping + debug label formatting)
//! - `MtlSharedContext.mm` (depth/stencil descriptor planning + 25-entry prebuilt catalog)
//! - `MtlBackendSemaphore.mm` & `MtlBackendTexture.mm` (backend metadata validation)

use crate::types::{
    mtl_resource_options, mtl_texture_usage, AccessPattern, CompareOp, FilterMode, MipmapMode,
    MtlCompareFunction, MtlSamplerAddressMode, MtlSamplerMinMagFilter, MtlSamplerMipFilter,
    MtlStencilOperation, MtlStorageMode, MtlTextureType, SampleCount, StencilOp, TileMode,
};

// ============================================================================
// 1. MtlBuffer (`MtlBuffer.mm`)
// ============================================================================

/// Planned allocation and mapping behavior for `MtlBuffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlBufferPlan {
    pub should_allocate: bool,
    pub resource_options: u32,
    pub storage_mode: MtlStorageMode,
    pub reusable_requires_purgeable: bool,
}

/// Mirrors `MtlBuffer::Make` storage-mode selection and `MtlBuffer` constructor flags.
pub const fn plan_buffer_alloc(
    size: usize,
    access_pattern: AccessPattern,
    is_mac_build: bool,
    is_mac_gpu: bool,
) -> MtlBufferPlan {
    if size == 0 {
        return MtlBufferPlan {
            should_allocate: false,
            resource_options: 0,
            storage_mode: MtlStorageMode::Private,
            reusable_requires_purgeable: false,
        };
    }

    let (resource_options, storage_mode) = match access_pattern {
        AccessPattern::HostVisible => {
            if is_mac_build && is_mac_gpu {
                (
                    mtl_resource_options::STORAGE_MODE_MANAGED,
                    MtlStorageMode::Managed,
                )
            } else {
                (
                    mtl_resource_options::STORAGE_MODE_SHARED,
                    MtlStorageMode::Shared,
                )
            }
        }
        AccessPattern::GpuOnly | AccessPattern::GpuOnlyCopySrc => (
            mtl_resource_options::STORAGE_MODE_PRIVATE,
            MtlStorageMode::Private,
        ),
    };

    let reusable_requires_purgeable = !matches!(storage_mode, MtlStorageMode::Private);
    MtlBufferPlan {
        should_allocate: true,
        resource_options,
        storage_mode,
        reusable_requires_purgeable,
    }
}

/// Mirrors `MtlBuffer::onMap()` — private buffers cannot be CPU-mapped.
pub const fn buffer_can_map(storage_mode: u32) -> bool {
    storage_mode != (MtlStorageMode::Private as u32)
}

/// Mirrors `MtlBuffer::onUnmap()` — macOS managed buffers require `didModifyRange:`.
pub const fn buffer_needs_did_modify_range(is_mac_build: bool, storage_mode: u32) -> bool {
    is_mac_build && storage_mode == (MtlStorageMode::Managed as u32)
}

// ============================================================================
// 2. MtlTexture (`MtlTexture.mm`)
// ============================================================================

/// Mirrors `SkMipmap::ComputeLevelCount(dimensions) + 1`.
pub const fn compute_mipmap_level_count(width: i32, height: i32, mipmapped: bool) -> u32 {
    if !mipmapped {
        return 1;
    }
    if width <= 0 || height <= 0 {
        return 1;
    }
    let max_dim = if width > height { width } else { height } as u32;
    32 - max_dim.leading_zeros()
}

/// Planned `MTLTextureDescriptor` parameters for `MtlTexture::MakeMtlTexture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlTextureDescriptorPlan {
    pub valid: bool,
    pub texture_type: MtlTextureType,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mipmap_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub usage: u32,
    pub storage_mode: u32,
    pub is_transient: bool,
}

/// Mirrors `MtlTexture::MakeMtlTexture` validation & descriptor setup.
#[allow(clippy::too_many_arguments)]
pub const fn plan_texture_descriptor(
    width: i32,
    height: i32,
    max_texture_size: i32,
    sample_count: SampleCount,
    mipmapped: bool,
    pixel_format: u32,
    usage: u32,
    storage_mode: u32,
    framebuffer_only: bool,
    is_texturable: bool,
    is_renderable: bool,
    is_storage: bool,
) -> MtlTextureDescriptorPlan {
    let is_transient = storage_mode == (MtlStorageMode::Memoryless as u32);
    let invalid = MtlTextureDescriptorPlan {
        valid: false,
        texture_type: MtlTextureType::Type2D,
        pixel_format,
        width: 0,
        height: 0,
        depth: 1,
        mipmap_level_count: 1,
        sample_count: sample_count as u32,
        array_length: 1,
        usage,
        storage_mode,
        is_transient,
    };

    if width <= 0 || height <= 0 || width > max_texture_size || height > max_texture_size {
        return invalid;
    }
    if framebuffer_only {
        return invalid;
    }
    if (usage & mtl_texture_usage::SHADER_READ) != 0 && !is_texturable {
        return invalid;
    }
    if (usage & mtl_texture_usage::RENDER_TARGET) != 0 && !is_renderable {
        return invalid;
    }
    if (usage & mtl_texture_usage::SHADER_WRITE) != 0 && !is_storage {
        return invalid;
    }

    let texture_type = if (sample_count as u8) > 1 {
        MtlTextureType::Type2DMultisample
    } else {
        MtlTextureType::Type2D
    };

    let mipmap_level_count = compute_mipmap_level_count(width, height, mipmapped);

    MtlTextureDescriptorPlan {
        valid: true,
        texture_type,
        pixel_format,
        width: width as u32,
        height: height as u32,
        depth: 1,
        mipmap_level_count,
        sample_count: sample_count as u32,
        array_length: 1,
        usage,
        storage_mode,
        is_transient,
    }
}

/// Mirrors `has_transient_usage` in `MtlTexture.mm`.
pub const fn texture_is_transient(storage_mode: u32) -> bool {
    storage_mode == (MtlStorageMode::Memoryless as u32)
}

// ============================================================================
// 3. MtlSampler (`MtlSampler.mm`)
// ============================================================================

/// Mirrors `tile_mode_to_mtl_sampler_address` in `MtlSampler.mm`.
pub const fn tile_mode_to_mtl_address(tile_mode: TileMode, clamp_to_border_support: bool) -> MtlSamplerAddressMode {
    match tile_mode {
        TileMode::Clamp => MtlSamplerAddressMode::ClampToEdge,
        TileMode::Repeat => MtlSamplerAddressMode::Repeat,
        TileMode::Mirror => MtlSamplerAddressMode::MirrorRepeat,
        TileMode::Decal => {
            if clamp_to_border_support {
                MtlSamplerAddressMode::ClampToBorderColor
            } else {
                MtlSamplerAddressMode::ClampToEdge
            }
        }
    }
}

pub const fn filter_mode_to_mtl(filter: FilterMode) -> MtlSamplerMinMagFilter {
    match filter {
        FilterMode::Nearest => MtlSamplerMinMagFilter::Nearest,
        FilterMode::Linear => MtlSamplerMinMagFilter::Linear,
    }
}

pub const fn mipmap_mode_to_mtl(mipmap: MipmapMode) -> MtlSamplerMipFilter {
    match mipmap {
        MipmapMode::None => MtlSamplerMipFilter::NotMipmapped,
        MipmapMode::Nearest => MtlSamplerMipFilter::Nearest,
        MipmapMode::Linear => MtlSamplerMipFilter::Linear,
    }
}

/// Planned `MTLSamplerDescriptor` values for `MtlSampler::Make`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GraphiteMtlSamplerPlan {
    pub r_address_mode: MtlSamplerAddressMode,
    pub s_address_mode: MtlSamplerAddressMode,
    pub t_address_mode: MtlSamplerAddressMode,
    pub min_filter: MtlSamplerMinMagFilter,
    pub mag_filter: MtlSamplerMinMagFilter,
    pub mip_filter: MtlSamplerMipFilter,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub max_anisotropy: u32,
    pub normalized_coordinates: bool,
    pub compare_function: MtlCompareFunction,
}

/// Mirrors `MtlSampler::Make` descriptor configuration.
pub const fn plan_graphite_sampler(
    filter: FilterMode,
    mipmap: MipmapMode,
    x_tile_mode: TileMode,
    y_tile_mode: TileMode,
    clamp_to_border_support: bool,
) -> GraphiteMtlSamplerPlan {
    let min_mag = filter_mode_to_mtl(filter);
    GraphiteMtlSamplerPlan {
        r_address_mode: MtlSamplerAddressMode::ClampToEdge,
        s_address_mode: tile_mode_to_mtl_address(x_tile_mode, clamp_to_border_support),
        t_address_mode: tile_mode_to_mtl_address(y_tile_mode, clamp_to_border_support),
        min_filter: min_mag,
        mag_filter: min_mag,
        mip_filter: mipmap_mode_to_mtl(mipmap),
        lod_min_clamp: 0.0,
        lod_max_clamp: f32::MAX,
        max_anisotropy: 1,
        normalized_coordinates: true,
        compare_function: MtlCompareFunction::Never,
    }
}

/// Formats the debug label emitted under `SK_ENABLE_MTL_DEBUG_INFO` in `MtlSampler::Make`.
pub fn format_sampler_debug_label(
    x_tile_mode: TileMode,
    y_tile_mode: TileMode,
    filter: FilterMode,
    mipmap: MipmapMode,
) -> String {
    let tile_str = |m: TileMode| match m {
        TileMode::Clamp => "Clamp",
        TileMode::Repeat => "Repeat",
        TileMode::Mirror => "Mirror",
        TileMode::Decal => "Decal",
    };
    let filter_str = match filter {
        FilterMode::Nearest => "Nearest",
        FilterMode::Linear => "Linear",
    };
    let mip_str = match mipmap {
        MipmapMode::None => "MipNone",
        MipmapMode::Nearest => "MipNearest",
        MipmapMode::Linear => "MipLinear",
    };
    format!(
        "X{}Y{}{}{}",
        tile_str(x_tile_mode),
        tile_str(y_tile_mode),
        filter_str,
        mip_str
    )
}

// ============================================================================
// 4. MtlSharedContext DepthStencilSettings (`MtlSharedContext.mm`)
// ============================================================================

/// Mirrors `compare_op_name` in `MtlSharedContext.mm`.
pub const fn compare_op_name(op: CompareOp) -> &'static str {
    match op {
        CompareOp::Always => "T",
        CompareOp::Never => "F",
        CompareOp::Greater => ">",
        CompareOp::GEqual => ">=",
        CompareOp::Less => "<",
        CompareOp::LEqual => "<=",
        CompareOp::Equal => "==",
        CompareOp::NotEqual => "!=",
    }
}

/// Mirrors `compare_op_to_mtl` in `MtlSharedContext.mm`.
pub const fn compare_op_to_mtl(op: CompareOp) -> MtlCompareFunction {
    match op {
        CompareOp::Always => MtlCompareFunction::Always,
        CompareOp::Never => MtlCompareFunction::Never,
        CompareOp::Greater => MtlCompareFunction::Greater,
        CompareOp::GEqual => MtlCompareFunction::GreaterEqual,
        CompareOp::Less => MtlCompareFunction::Less,
        CompareOp::LEqual => MtlCompareFunction::LessEqual,
        CompareOp::Equal => MtlCompareFunction::Equal,
        CompareOp::NotEqual => MtlCompareFunction::NotEqual,
    }
}

/// Mirrors `stencil_op_to_mtl` in `MtlSharedContext.mm`.
pub const fn stencil_op_to_mtl(op: StencilOp) -> MtlStencilOperation {
    match op {
        StencilOp::Keep => MtlStencilOperation::Keep,
        StencilOp::Zero => MtlStencilOperation::Zero,
        StencilOp::Replace => MtlStencilOperation::Replace,
        StencilOp::Invert => MtlStencilOperation::Invert,
        StencilOp::IncWrap => MtlStencilOperation::IncrementWrap,
        StencilOp::DecWrap => MtlStencilOperation::DecrementWrap,
        StencilOp::IncClamp => MtlStencilOperation::IncrementClamp,
        StencilOp::DecClamp => MtlStencilOperation::DecrementClamp,
    }
}

/// Mirrors `StencilSettings::Face`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct StencilFaceSpec {
    pub stencil_fail_op: StencilOp,
    pub depth_fail_op: StencilOp,
    pub depth_stencil_pass_op: StencilOp,
    pub compare_op: CompareOp,
}

impl Default for StencilFaceSpec {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl StencilFaceSpec {
    pub const DEFAULT: Self = Self {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::Keep,
        compare_op: CompareOp::Always,
    };

    pub const fn is_enabled(&self) -> bool {
        !matches!(self.stencil_fail_op, StencilOp::Keep)
            || !matches!(self.depth_fail_op, StencilOp::Keep)
            || !matches!(self.depth_stencil_pass_op, StencilOp::Keep)
            || !matches!(self.compare_op, CompareOp::Always)
    }
}

/// Mirrors `DepthStencilSettings = std::pair<DepthSettings, StencilSettings>`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DepthStencilSpec {
    pub depth_compare_op: CompareOp,
    pub depth_write_enabled: bool,
    pub front_face: StencilFaceSpec,
    pub back_face: StencilFaceSpec,
    pub stencil_ref: u32,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,
}

impl Default for DepthStencilSpec {
    fn default() -> Self {
        Self {
            depth_compare_op: CompareOp::Always,
            depth_write_enabled: false,
            front_face: StencilFaceSpec::DEFAULT,
            back_face: StencilFaceSpec::DEFAULT,
            stencil_ref: 0,
            stencil_read_mask: 0xFFFF_FFFF,
            stencil_write_mask: 0xFFFF_FFFF,
        }
    }
}

impl DepthStencilSpec {
    pub const fn depth_enabled(&self) -> bool {
        !matches!(self.depth_compare_op, CompareOp::Always) || self.depth_write_enabled
    }

    pub const fn stencil_enabled(&self) -> bool {
        self.front_face.is_enabled() || self.back_face.is_enabled()
    }
}

/// Planned `MTLStencilDescriptor` values.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlStencilFacePlan {
    pub compare_function: MtlCompareFunction,
    pub read_mask: u32,
    pub write_mask: u32,
    pub depth_stencil_pass_op: MtlStencilOperation,
    pub depth_failure_op: MtlStencilOperation,
    pub stencil_failure_op: MtlStencilOperation,
}

/// Planned `MTLDepthStencilDescriptor` values for `MtlSharedContext::createCompatibleDepthStencilState`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphiteMtlDepthStencilPlan {
    pub depth_enabled: bool,
    pub depth_compare_function: MtlCompareFunction,
    pub depth_write_enabled: bool,
    pub stencil_enabled: bool,
    pub front: MtlStencilFacePlan,
    pub back: MtlStencilFacePlan,
}

const fn plan_stencil_face(
    face: StencilFaceSpec,
    read_mask: u32,
    write_mask: u32,
) -> MtlStencilFacePlan {
    MtlStencilFacePlan {
        compare_function: compare_op_to_mtl(face.compare_op),
        read_mask,
        write_mask,
        depth_stencil_pass_op: stencil_op_to_mtl(face.depth_stencil_pass_op),
        depth_failure_op: stencil_op_to_mtl(face.depth_fail_op),
        stencil_failure_op: stencil_op_to_mtl(face.stencil_fail_op),
    }
}

/// Plans a `MTLDepthStencilDescriptor` from a `DepthStencilSpec`.
pub const fn plan_depth_stencil_descriptor(spec: &DepthStencilSpec) -> GraphiteMtlDepthStencilPlan {
    GraphiteMtlDepthStencilPlan {
        depth_enabled: spec.depth_enabled(),
        depth_compare_function: compare_op_to_mtl(spec.depth_compare_op),
        depth_write_enabled: spec.depth_write_enabled,
        stencil_enabled: spec.stencil_enabled(),
        front: plan_stencil_face(
            spec.front_face,
            spec.stencil_read_mask,
            spec.stencil_write_mask,
        ),
        back: plan_stencil_face(
            spec.back_face,
            spec.stencil_read_mask,
            spec.stencil_write_mask,
        ),
    }
}

/// Formats the debug label used by `MtlSharedContext::createCompatibleDepthStencilState`.
pub fn format_depth_stencil_label(label: &str, depth_compare_op: CompareOp, depth_write: bool) -> String {
    format!(
        "{}(test:{},write:{})",
        label,
        compare_op_name(depth_compare_op),
        if depth_write { 'T' } else { 'F' }
    )
}

/// Returns the 25 pre-created `(DepthStencilSpec, &'static str)` entries matching
/// `MtlSharedContext::MtlSharedContext` (`src/gpu/graphite/mtl/MtlSharedContext.mm`).
pub fn precreated_depth_stencil_specs() -> Vec<(DepthStencilSpec, &'static str)> {
    const INC_CW: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::IncWrap,
        compare_op: CompareOp::Always,
    };
    const DEC_CCW: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::DecWrap,
        compare_op: CompareOp::Always,
    };
    const INC_ALWAYS: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::IncClamp,
        compare_op: CompareOp::Always,
    };
    const TOGGLE: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::Invert,
        compare_op: CompareOp::Always,
    };
    const PASS_NON_ZERO: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Keep,
        depth_fail_op: StencilOp::Zero,
        depth_stencil_pass_op: StencilOp::Zero,
        compare_op: CompareOp::NotEqual,
    };
    const PASS_ZERO: StencilFaceSpec = StencilFaceSpec {
        stencil_fail_op: StencilOp::Zero,
        depth_fail_op: StencilOp::Keep,
        depth_stencil_pass_op: StencilOp::Keep,
        compare_op: CompareOp::Equal,
    };

    let stencil_presets: [(StencilFaceSpec, StencilFaceSpec, u32, u32, &'static str); 6] = [
        (StencilFaceSpec::DEFAULT, StencilFaceSpec::DEFAULT, 0xFFFF_FFFF, 0xFFFF_FFFF, "direct"),
        (INC_CW, DEC_CCW, 0xFFFF_FFFF, 0xFFFF_FFFF, "winding-stencil"),
        (TOGGLE, TOGGLE, 0xFFFF_FFFF, 0x0000_0001, "evenodd-stencil"),
        (INC_ALWAYS, INC_ALWAYS, 0xFFFF_FFFF, 0xFFFF_FFFF, "increment-stencil"),
        (PASS_NON_ZERO, PASS_NON_ZERO, 0xFFFF_FFFF, 0xFFFF_FFFF, "regular-cover"),
        (PASS_ZERO, PASS_ZERO, 0xFFFF_FFFF, 0xFFFF_FFFF, "inverse-cover"),
    ];

    let mut out = Vec::with_capacity(25);
    for depth_compare_op in [CompareOp::Less, CompareOp::LEqual] {
        for depth_write_enabled in [true, false] {
            for (front, back, read_mask, write_mask, name) in stencil_presets {
                out.push((
                    DepthStencilSpec {
                        depth_compare_op,
                        depth_write_enabled,
                        front_face: front,
                        back_face: back,
                        stencil_ref: 0,
                        stencil_read_mask: read_mask,
                        stencil_write_mask: write_mask,
                    },
                    name,
                ));
            }
        }
    }
    out.push((DepthStencilSpec::default(), "ignore"));
    out
}

/// Checks the minimum OS version requirement from `MtlSharedContext::Make`:
/// macOS 12.0+ or iOS/tvOS 15.0+.
pub const fn check_min_os_version(is_ios_build: bool, major_version: i32) -> bool {
    if is_ios_build {
        major_version >= 15
    } else {
        major_version >= 12
    }
}
