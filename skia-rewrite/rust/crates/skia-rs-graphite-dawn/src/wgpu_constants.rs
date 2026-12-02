//! Exact WebGPU / Dawn numeric constants, bitmasks, and Graphite Dawn binding constants.
//!
//! All values match the generated Dawn header `dawn/webgpu.h` and `webgpu/webgpu_cpp.h`
//! and are cross-checked with `static_assert` in the C++ bridge shims.

/// `wgpu::TextureFormat` values (`uint32_t`).
pub mod wgpu_texture_format {
    pub const UNDEFINED: u32 = 0x0000_0000;
    pub const R8_UNORM: u32 = 0x0000_0001;
    pub const R8_SNORM: u32 = 0x0000_0002;
    pub const R8_UINT: u32 = 0x0000_0003;
    pub const R8_SINT: u32 = 0x0000_0004;
    pub const R16_UNORM: u32 = 0x0000_0005;
    pub const R16_SNORM: u32 = 0x0000_0006;
    pub const R16_UINT: u32 = 0x0000_0007;
    pub const R16_SINT: u32 = 0x0000_0008;
    pub const R16_FLOAT: u32 = 0x0000_0009;
    pub const RG8_UNORM: u32 = 0x0000_000A;
    pub const RG8_SNORM: u32 = 0x0000_000B;
    pub const RG8_UINT: u32 = 0x0000_000C;
    pub const RG8_SINT: u32 = 0x0000_000D;
    pub const R32_FLOAT: u32 = 0x0000_000E;
    pub const R32_UINT: u32 = 0x0000_000F;
    pub const R32_SINT: u32 = 0x0000_0010;
    pub const RG16_UNORM: u32 = 0x0000_0011;
    pub const RG16_SNORM: u32 = 0x0000_0012;
    pub const RG16_UINT: u32 = 0x0000_0013;
    pub const RG16_SINT: u32 = 0x0000_0014;
    pub const RG16_FLOAT: u32 = 0x0000_0015;
    pub const RGBA8_UNORM: u32 = 0x0000_0016;
    pub const RGBA8_UNORM_SRGB: u32 = 0x0000_0017;
    pub const RGBA8_SNORM: u32 = 0x0000_0018;
    pub const RGBA8_UINT: u32 = 0x0000_0019;
    pub const RGBA8_SINT: u32 = 0x0000_001A;
    pub const BGRA8_UNORM: u32 = 0x0000_001B;
    pub const BGRA8_UNORM_SRGB: u32 = 0x0000_001C;
    pub const RGB10A2_UINT: u32 = 0x0000_001D;
    pub const RGB10A2_UNORM: u32 = 0x0000_001E;
    pub const RG11B10_UFLOAT: u32 = 0x0000_001F;
    pub const RGB9E5_UFLOAT: u32 = 0x0000_0020;
    pub const RG32_FLOAT: u32 = 0x0000_0021;
    pub const RG32_UINT: u32 = 0x0000_0022;
    pub const RG32_SINT: u32 = 0x0000_0023;
    pub const RGBA16_UNORM: u32 = 0x0000_0024;
    pub const RGBA16_SNORM: u32 = 0x0000_0025;
    pub const RGBA16_UINT: u32 = 0x0000_0026;
    pub const RGBA16_SINT: u32 = 0x0000_0027;
    pub const RGBA16_FLOAT: u32 = 0x0000_0028;
    pub const RGBA32_FLOAT: u32 = 0x0000_0029;
    pub const RGBA32_UINT: u32 = 0x0000_002A;
    pub const RGBA32_SINT: u32 = 0x0000_002B;
    pub const STENCIL8: u32 = 0x0000_002C;
    pub const DEPTH16_UNORM: u32 = 0x0000_002D;
    pub const DEPTH24_PLUS: u32 = 0x0000_002E;
    pub const DEPTH24_PLUS_STENCIL8: u32 = 0x0000_002F;
    pub const DEPTH32_FLOAT: u32 = 0x0000_0030;
    pub const DEPTH32_FLOAT_STENCIL8: u32 = 0x0000_0031;
    pub const BC1_RGBA_UNORM: u32 = 0x0000_0032;
    pub const BC1_RGBA_UNORM_SRGB: u32 = 0x0000_0033;
    pub const ETC2_RGB8_UNORM: u32 = 0x0000_0040;
    pub const ETC2_RGB8_UNORM_SRGB: u32 = 0x0000_0041;
    // Dawn-native multiplanar / external formats
    pub const R8_BG8_BIPLANAR_420_UNORM: u32 = 0x0005_0000;
    pub const R10X6_BG10X6_BIPLANAR_420_UNORM: u32 = 0x0005_0001;
    pub const R8_BG8_A8_TRIPLANAR_420_UNORM: u32 = 0x0005_0002;
    pub const R8_BG8_BIPLANAR_422_UNORM: u32 = 0x0005_0003;
    pub const R8_BG8_BIPLANAR_444_UNORM: u32 = 0x0005_0004;
    pub const R10X6_BG10X6_BIPLANAR_422_UNORM: u32 = 0x0005_0005;
    pub const R10X6_BG10X6_BIPLANAR_444_UNORM: u32 = 0x0005_0006;
    pub const OPAQUE_YCBCR_ANDROID: u32 = 0x0005_0007;
}

/// `wgpu::TextureUsage` bitmask flags (`uint64_t`).
pub mod wgpu_texture_usage {
    pub const NONE: u64 = 0x00;
    pub const COPY_SRC: u64 = 0x01;
    pub const COPY_DST: u64 = 0x02;
    pub const TEXTURE_BINDING: u64 = 0x04;
    pub const STORAGE_BINDING: u64 = 0x08;
    pub const RENDER_ATTACHMENT: u64 = 0x10;
    pub const TRANSIENT_ATTACHMENT: u64 = 0x20;
    pub const STORAGE_ATTACHMENT: u64 = 0x40;
}

/// `wgpu::TextureAspect` values (`uint32_t`).
pub mod wgpu_texture_aspect {
    pub const UNDEFINED: u32 = 0x0000_0000;
    pub const ALL: u32 = 0x0000_0001;
    pub const STENCIL_ONLY: u32 = 0x0000_0002;
    pub const DEPTH_ONLY: u32 = 0x0000_0003;
    pub const PLANE0_ONLY: u32 = 0x0005_0000;
    pub const PLANE1_ONLY: u32 = 0x0005_0001;
    pub const PLANE2_ONLY: u32 = 0x0005_0002;
}

/// `wgpu::BufferUsage` bitmask flags (`uint64_t`).
pub mod wgpu_buffer_usage {
    pub const NONE: u64 = 0x000;
    pub const MAP_READ: u64 = 0x001;
    pub const MAP_WRITE: u64 = 0x002;
    pub const COPY_SRC: u64 = 0x004;
    pub const COPY_DST: u64 = 0x008;
    pub const INDEX: u64 = 0x010;
    pub const VERTEX: u64 = 0x020;
    pub const UNIFORM: u64 = 0x040;
    pub const STORAGE: u64 = 0x080;
    pub const INDIRECT: u64 = 0x100;
    pub const QUERY_RESOLVE: u64 = 0x200;
}

/// `wgpu::BufferMapState` values (`uint32_t`).
pub mod wgpu_buffer_map_state {
    pub const UNMAPPED: u32 = 1;
    pub const PENDING: u32 = 2;
    pub const MAPPED: u32 = 3;
}

/// `wgpu::MapMode` bitmask flags (`uint64_t`).
pub mod wgpu_map_mode {
    pub const NONE: u64 = 0x0;
    pub const READ: u64 = 0x1;
    pub const WRITE: u64 = 0x2;
}

/// `wgpu::MapAsyncStatus` values (`uint32_t`).
pub mod wgpu_map_async_status {
    pub const SUCCESS: u32 = 1;
    pub const CALLBACK_CANCELLED: u32 = 2;
    pub const ERROR: u32 = 3;
    pub const ABORTED: u32 = 4;
}

/// `wgpu::FilterMode` values (`uint32_t`).
pub mod wgpu_filter_mode {
    pub const UNDEFINED: u32 = 0;
    pub const NEAREST: u32 = 1;
    pub const LINEAR: u32 = 2;
}

/// `wgpu::MipmapFilterMode` values (`uint32_t`).
pub mod wgpu_mipmap_filter_mode {
    pub const UNDEFINED: u32 = 0;
    pub const NEAREST: u32 = 1;
    pub const LINEAR: u32 = 2;
}

/// `wgpu::AddressMode` values (`uint32_t`).
pub mod wgpu_address_mode {
    pub const UNDEFINED: u32 = 0;
    pub const CLAMP_TO_EDGE: u32 = 1;
    pub const REPEAT: u32 = 2;
    pub const MIRROR_REPEAT: u32 = 3;
}

/// `wgpu::CompareFunction` values (`uint32_t`).
pub mod wgpu_compare_function {
    pub const UNDEFINED: u32 = 0;
    pub const NEVER: u32 = 1;
    pub const LESS: u32 = 2;
    pub const EQUAL: u32 = 3;
    pub const LESS_EQUAL: u32 = 4;
    pub const GREATER: u32 = 5;
    pub const NOT_EQUAL: u32 = 6;
    pub const GREATER_EQUAL: u32 = 7;
    pub const ALWAYS: u32 = 8;
}

/// `wgpu::StencilOperation` values (`uint32_t`).
pub mod wgpu_stencil_operation {
    pub const UNDEFINED: u32 = 0;
    pub const KEEP: u32 = 1;
    pub const ZERO: u32 = 2;
    pub const REPLACE: u32 = 3;
    pub const INVERT: u32 = 4;
    pub const INCREMENT_CLAMP: u32 = 5;
    pub const DECREMENT_CLAMP: u32 = 6;
    pub const INCREMENT_WRAP: u32 = 7;
    pub const DECREMENT_WRAP: u32 = 8;
}

/// `wgpu::VertexFormat` values (`uint32_t`).
pub mod wgpu_vertex_format {
    pub const UINT8: u32 = 0x01;
    pub const UINT8X2: u32 = 0x02;
    pub const UINT8X4: u32 = 0x03;
    pub const SINT8: u32 = 0x04;
    pub const SINT8X2: u32 = 0x05;
    pub const SINT8X4: u32 = 0x06;
    pub const UNORM8: u32 = 0x07;
    pub const UNORM8X2: u32 = 0x08;
    pub const UNORM8X4: u32 = 0x09;
    pub const SNORM8: u32 = 0x0A;
    pub const SNORM8X2: u32 = 0x0B;
    pub const SNORM8X4: u32 = 0x0C;
    pub const UINT16: u32 = 0x0D;
    pub const UINT16X2: u32 = 0x0E;
    pub const UINT16X4: u32 = 0x0F;
    pub const SINT16: u32 = 0x10;
    pub const SINT16X2: u32 = 0x11;
    pub const SINT16X4: u32 = 0x12;
    pub const UNORM16: u32 = 0x13;
    pub const UNORM16X2: u32 = 0x14;
    pub const UNORM16X4: u32 = 0x15;
    pub const SNORM16: u32 = 0x16;
    pub const SNORM16X2: u32 = 0x17;
    pub const SNORM16X4: u32 = 0x18;
    pub const FLOAT16: u32 = 0x19;
    pub const FLOAT16X2: u32 = 0x1A;
    pub const FLOAT16X4: u32 = 0x1B;
    pub const FLOAT32: u32 = 0x1C;
    pub const FLOAT32X2: u32 = 0x1D;
    pub const FLOAT32X3: u32 = 0x1E;
    pub const FLOAT32X4: u32 = 0x1F;
    pub const UINT32: u32 = 0x20;
    pub const UINT32X2: u32 = 0x21;
    pub const UINT32X3: u32 = 0x22;
    pub const UINT32X4: u32 = 0x23;
    pub const SINT32: u32 = 0x24;
    pub const SINT32X2: u32 = 0x25;
    pub const SINT32X3: u32 = 0x26;
    pub const SINT32X4: u32 = 0x27;
}

/// `wgpu::VertexStepMode` values (`uint32_t`).
pub mod wgpu_vertex_step_mode {
    pub const UNDEFINED: u32 = 0;
    pub const VERTEX: u32 = 1;
    pub const INSTANCE: u32 = 2;
}

/// `wgpu::BlendFactor` values (`uint32_t`).
pub mod wgpu_blend_factor {
    pub const UNDEFINED: u32 = 0x00;
    pub const ZERO: u32 = 0x01;
    pub const ONE: u32 = 0x02;
    pub const SRC: u32 = 0x03;
    pub const ONE_MINUS_SRC: u32 = 0x04;
    pub const SRC_ALPHA: u32 = 0x05;
    pub const ONE_MINUS_SRC_ALPHA: u32 = 0x06;
    pub const DST: u32 = 0x07;
    pub const ONE_MINUS_DST: u32 = 0x08;
    pub const DST_ALPHA: u32 = 0x09;
    pub const ONE_MINUS_DST_ALPHA: u32 = 0x0A;
    pub const SRC_ALPHA_SATURATED: u32 = 0x0B;
    pub const CONSTANT: u32 = 0x0C;
    pub const ONE_MINUS_CONSTANT: u32 = 0x0D;
    pub const SRC1: u32 = 0x0E;
    pub const ONE_MINUS_SRC1: u32 = 0x0F;
    pub const SRC1_ALPHA: u32 = 0x10;
    pub const ONE_MINUS_SRC1_ALPHA: u32 = 0x11;
}

/// `wgpu::BlendOperation` values (`uint32_t`).
pub mod wgpu_blend_operation {
    pub const UNDEFINED: u32 = 0;
    pub const ADD: u32 = 1;
    pub const SUBTRACT: u32 = 2;
    pub const REVERSE_SUBTRACT: u32 = 3;
    pub const MIN: u32 = 4;
    pub const MAX: u32 = 5;
}

/// `wgpu::ColorWriteMask` bitmask (`uint64_t`).
pub mod wgpu_color_write_mask {
    pub const NONE: u64 = 0x0;
    pub const ALL: u64 = 0xF;
}

/// `wgpu::LoadOp` values (`uint32_t`).
pub mod wgpu_load_op {
    pub const UNDEFINED: u32 = 0x0000_0000;
    pub const LOAD: u32 = 0x0000_0001;
    pub const CLEAR: u32 = 0x0000_0002;
    pub const EXPAND_RESOLVE_TEXTURE: u32 = 0x0005_0003;
}

/// `wgpu::StoreOp` values (`uint32_t`).
pub mod wgpu_store_op {
    pub const UNDEFINED: u32 = 0;
    pub const STORE: u32 = 1;
    pub const DISCARD: u32 = 2;
}

/// `wgpu::PrimitiveTopology` values (`uint32_t`).
pub mod wgpu_primitive_topology {
    pub const UNDEFINED: u32 = 0;
    pub const POINT_LIST: u32 = 1;
    pub const LINE_LIST: u32 = 2;
    pub const LINE_STRIP: u32 = 3;
    pub const TRIANGLE_LIST: u32 = 4;
    pub const TRIANGLE_STRIP: u32 = 5;
}

/// `wgpu::IndexFormat` values (`uint32_t`).
pub mod wgpu_index_format {
    pub const UNDEFINED: u32 = 0;
    pub const UINT16: u32 = 1;
    pub const UINT32: u32 = 2;
}

/// `wgpu::FrontFace` values (`uint32_t`).
pub mod wgpu_front_face {
    pub const UNDEFINED: u32 = 0;
    pub const CCW: u32 = 1;
    pub const CW: u32 = 2;
}

/// `wgpu::CullMode` values (`uint32_t`).
pub mod wgpu_cull_mode {
    pub const UNDEFINED: u32 = 0;
    pub const NONE: u32 = 1;
    pub const FRONT: u32 = 2;
    pub const BACK: u32 = 3;
}

/// `wgpu::ShaderStage` bitmask (`uint64_t`).
pub mod wgpu_shader_stage {
    pub const NONE: u64 = 0x0;
    pub const VERTEX: u64 = 0x1;
    pub const FRAGMENT: u64 = 0x2;
    pub const COMPUTE: u64 = 0x4;
}

/// `wgpu::BufferBindingType` values (`uint32_t`).
pub mod wgpu_buffer_binding_type {
    pub const BINDING_NOT_USED: u32 = 0;
    pub const UNDEFINED: u32 = 1;
    pub const UNIFORM: u32 = 2;
    pub const STORAGE: u32 = 3;
    pub const READ_ONLY_STORAGE: u32 = 4;
}

/// `wgpu::TextureSampleType` values (`uint32_t`).
pub mod wgpu_texture_sample_type {
    pub const BINDING_NOT_USED: u32 = 0;
    pub const UNDEFINED: u32 = 1;
    pub const FLOAT: u32 = 2;
    pub const UNFILTERABLE_FLOAT: u32 = 3;
    pub const DEPTH: u32 = 4;
    pub const SINT: u32 = 5;
    pub const UINT: u32 = 6;
}

/// `wgpu::TextureViewDimension` values (`uint32_t`).
pub mod wgpu_texture_view_dimension {
    pub const UNDEFINED: u32 = 0;
    pub const E1D: u32 = 1;
    pub const E2D: u32 = 2;
    pub const E2D_ARRAY: u32 = 3;
    pub const CUBE: u32 = 4;
    pub const CUBE_ARRAY: u32 = 5;
    pub const E3D: u32 = 6;
}

/// `wgpu::SamplerBindingType` values (`uint32_t`).
pub mod wgpu_sampler_binding_type {
    pub const BINDING_NOT_USED: u32 = 0;
    pub const UNDEFINED: u32 = 1;
    pub const FILTERING: u32 = 2;
    pub const NON_FILTERING: u32 = 3;
    pub const COMPARISON: u32 = 4;
}

/// `wgpu::StorageTextureAccess` values (`uint32_t`).
pub mod wgpu_storage_texture_access {
    pub const BINDING_NOT_USED: u32 = 0;
    pub const UNDEFINED: u32 = 1;
    pub const WRITE_ONLY: u32 = 2;
    pub const READ_ONLY: u32 = 3;
    pub const READ_WRITE: u32 = 4;
}

/// `wgpu::BackendType` values (`uint32_t`).
pub mod wgpu_backend_type {
    pub const UNDEFINED: u32 = 0;
    pub const NULL: u32 = 1;
    pub const WEBGPU: u32 = 2;
    pub const D3D11: u32 = 3;
    pub const D3D12: u32 = 4;
    pub const METAL: u32 = 5;
    pub const VULKAN: u32 = 6;
    pub const OPENGL: u32 = 7;
    pub const OPENGLES: u32 = 8;
}

/// `wgpu::ErrorType` values (`uint32_t`).
pub mod wgpu_error_type {
    pub const NO_ERROR: u32 = 1;
    pub const VALIDATION: u32 = 2;
    pub const OUT_OF_MEMORY: u32 = 3;
    pub const INTERNAL: u32 = 4;
    pub const UNKNOWN: u32 = 5;
}

/// `wgpu::TextureDimension` values (`uint32_t`).
pub mod wgpu_texture_dimension {
    pub const UNDEFINED: u32 = 0;
    pub const E1D: u32 = 1;
    pub const E2D: u32 = 2;
    pub const E3D: u32 = 3;
}

/// `wgpu::QueryType` values (`uint32_t`).
pub mod wgpu_query_type {
    pub const OCCLUSION: u32 = 1;
    pub const TIMESTAMP: u32 = 2;
}

/// `wgpu::CompilationMessageType` values (`uint32_t`).
pub mod wgpu_compilation_message_type {
    pub const ERROR: u32 = 1;
    pub const WARNING: u32 = 2;
    pub const INFO: u32 = 3;
}

/// Compact bitmask of `wgpu::FeatureName` flags queried by Graphite Dawn.
pub mod dawn_feature_bits {
    pub const CORE_FEATURES_AND_LIMITS: u32 = 1 << 0;
    pub const TEXTURE_FORMATS_TIER1: u32 = 1 << 1;
    pub const TEXTURE_FORMATS_TIER2: u32 = 1 << 2;
    pub const BGRA8_UNORM_STORAGE: u32 = 1 << 3;
    pub const FLOAT32_FILTERABLE: u32 = 1 << 4;
    pub const FLOAT32_BLENDABLE: u32 = 1 << 5;
    pub const RG11B10_UFLOAT_RENDERABLE: u32 = 1 << 6;
    pub const TEXTURE_COMPRESSION_BC: u32 = 1 << 7;
    pub const TEXTURE_COMPRESSION_ETC2: u32 = 1 << 8;
    pub const UNORM16_TEXTURE_FORMATS: u32 = 1 << 9;
    pub const YCBCR_VULKAN_SAMPLERS: u32 = 1 << 10;
    pub const SHADER_F16: u32 = 1 << 11;
    pub const BUFFER_MAP_EXTENDED_USAGES: u32 = 1 << 12;
    pub const MSAA_RENDER_TO_SINGLE_SAMPLED: u32 = 1 << 13;
    pub const TRANSIENT_ATTACHMENTS: u32 = 1 << 14;
    pub const DAWN_LOAD_RESOLVE_TEXTURE: u32 = 1 << 15;
    pub const DAWN_PARTIAL_LOAD_RESOLVE_TEXTURE: u32 = 1 << 16;
    pub const RENDER_PASS_RENDER_AREA: u32 = 1 << 17;
    pub const DAWN_ALLOW_UNDEFINED_LOAD_STORE_OP: u32 = 1 << 18;
    pub const TIMESTAMP_QUERY: u32 = 1 << 19;
    pub const DUAL_SOURCE_BLENDING: u32 = 1 << 20;
    pub const FRAMEBUFFER_FETCH: u32 = 1 << 21;
    pub const SUBGROUPS: u32 = 1 << 22;
    pub const DAWN_TEXEL_COPY_BUFFER_ROW_ALIGNMENT: u32 = 1 << 23;
}

/// `skgpu::graphite::DawnFormatFlag` bitmask.
pub mod dawn_format_flag {
    pub const NONE: u32 = 0x000;
    pub const FILTER: u32 = 0x001;
    pub const RENDER: u32 = 0x002;
    pub const BLEND: u32 = 0x004;
    pub const MSAA: u32 = 0x008;
    pub const RESOLVE: u32 = 0x010;
    pub const WRITE_ONLY: u32 = 0x020;
    pub const READ_ONLY: u32 = 0x040;
    pub const READ_WRITE: u32 = 0x080;
}

/// `skgpu::graphite::DawnErrorType` bitmask.
pub mod dawn_error_type {
    pub const NO_ERROR: u32 = 0b0000_0000;
    pub const VALIDATION: u32 = 0b0000_0001;
    pub const OUT_OF_MEMORY: u32 = 0b0000_0010;
    pub const INTERNAL: u32 = 0b0000_0100;
}

/// `skgpu::graphite::DawnGraphicsPipeline` layout constants.
pub mod pipeline_bindings {
    pub const UNIFORM_BUFFER_BIND_GROUP_INDEX: u32 = 0;
    pub const TEXTURE_BIND_GROUP_INDEX: u32 = 1;
    pub const BIND_GROUP_COUNT: usize = 2;

    pub const INTRINSIC_UNIFORM_BUFFER_INDEX: u32 = 0;
    pub const COMBINED_UNIFORM_INDEX: u32 = 1;
    pub const STORAGE_BUFFER_INDEX: u32 = 2;
    pub const MAX_NUM_UNIFORM_BUFFERS: usize = 3;

    pub const INTRINSIC_UNIFORM_SIZE: u32 = 32;

    pub const STATIC_DATA_BUFFER_INDEX: u32 = 0;
    pub const APPEND_DATA_BUFFER_INDEX: u32 = 1;
    pub const NUM_VERTEX_BUFFERS: usize = 2;

    pub const BUFFER_BINDING_SIZE_ALIGNMENT: u32 = 16;
    pub const DEFAULT_MAX_STORAGE_BUFFER_BYTES: u64 = 16 * 1024;
}

/// `skgpu::graphite::Caps::AttachmentSizePolicy : uint8_t`.
pub mod attachment_size_policy {
    pub const EXACT: u8 = 0;
    pub const APPROX: u8 = 1;
    pub const MSAA_RENDER_AREA: u8 = 2;
}

/// `skgpu::GpuStatsFlags : uint32_t`.
pub mod gpu_stats_flags {
    pub const NONE: u32 = 0b00;
    pub const ELAPSED_TIME: u32 = 0b01;
    pub const OCCLUSION_PASS_SAMPLES: u32 = 0b10;
}

/// `skgpu::graphite::LoadOp : uint8_t`.
pub mod load_op {
    pub const LOAD: u8 = 0;
    pub const CLEAR: u8 = 1;
    pub const DISCARD: u8 = 2;
}

/// `skgpu::graphite::StoreOp : uint8_t`.
pub mod store_op {
    pub const STORE: u8 = 0;
    pub const DISCARD: u8 = 1;
}

/// `skgpu::graphite::PipelineCreationFlags : uint8_t`.
pub mod pipeline_creation_flags {
    pub const NONE: u8 = 0x0;
    pub const FOR_PRECOMPILATION: u8 = 0x1;
}

/// `skgpu::graphite::PrimitiveType : uint8_t`.
pub mod primitive_type {
    pub const TRIANGLES: u8 = 0;
    pub const TRIANGLE_STRIP: u8 = 1;
    pub const POINTS: u8 = 2;
}

/// `skgpu::graphite::UniformSlot`.
pub mod uniform_slot {
    pub const COMBINED_UNIFORMS: u8 = 0;
    pub const STORAGE: u8 = 1;
}

/// `skgpu::graphite::ComputeStep::ResourceType`.
pub mod compute_resource_type {
    pub const UNIFORM_BUFFER: u8 = 0;
    pub const STORAGE_BUFFER: u8 = 1;
    pub const READ_ONLY_STORAGE_BUFFER: u8 = 2;
    pub const INDIRECT_BUFFER: u8 = 3;
    pub const WRITE_ONLY_STORAGE_TEXTURE: u8 = 4;
    pub const READ_ONLY_TEXTURE: u8 = 5;
    pub const SAMPLED_TEXTURE: u8 = 6;
}
