//! Safe Rust Metal uniform layout and binding planner (`GrMtlUniformHandler.mm`)
//! plus shared `SkSLType` ABI definitions.

/// Mirrors `enum class SkSLType : char` in `src/core/SkSLTypeShared.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum SkSLType {
    Void = 0,
    Bool = 1,
    Bool2 = 2,
    Bool3 = 3,
    Bool4 = 4,
    Short = 5,
    Short2 = 6,
    Short3 = 7,
    Short4 = 8,
    UShort = 9,
    UShort2 = 10,
    UShort3 = 11,
    UShort4 = 12,
    Float = 13,
    Float2 = 14,
    Float3 = 15,
    Float4 = 16,
    Float2x2 = 17,
    Float3x3 = 18,
    Float4x4 = 19,
    Half = 20,
    Half2 = 21,
    Half3 = 22,
    Half4 = 23,
    Half2x2 = 24,
    Half3x3 = 25,
    Half4x4 = 26,
    Int = 27,
    Int2 = 28,
    Int3 = 29,
    Int4 = 30,
    UInt = 31,
    UInt2 = 32,
    UInt3 = 33,
    UInt4 = 34,
    Texture2DSampler = 35,
    TextureExternalSampler = 36,
    Texture2DRectSampler = 37,
    Texture2D = 38,
    Sampler = 39,
    Input = 40,
}

pub const SKSL_TYPE_COUNT: usize = 41;

impl SkSLType {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Void),
            1 => Some(Self::Bool),
            2 => Some(Self::Bool2),
            3 => Some(Self::Bool3),
            4 => Some(Self::Bool4),
            5 => Some(Self::Short),
            6 => Some(Self::Short2),
            7 => Some(Self::Short3),
            8 => Some(Self::Short4),
            9 => Some(Self::UShort),
            10 => Some(Self::UShort2),
            11 => Some(Self::UShort3),
            12 => Some(Self::UShort4),
            13 => Some(Self::Float),
            14 => Some(Self::Float2),
            15 => Some(Self::Float3),
            16 => Some(Self::Float4),
            17 => Some(Self::Float2x2),
            18 => Some(Self::Float3x3),
            19 => Some(Self::Float4x4),
            20 => Some(Self::Half),
            21 => Some(Self::Half2),
            22 => Some(Self::Half3),
            23 => Some(Self::Half4),
            24 => Some(Self::Half2x2),
            25 => Some(Self::Half3x3),
            26 => Some(Self::Half4x4),
            27 => Some(Self::Int),
            28 => Some(Self::Int2),
            29 => Some(Self::Int3),
            30 => Some(Self::Int4),
            31 => Some(Self::UInt),
            32 => Some(Self::UInt2),
            33 => Some(Self::UInt3),
            34 => Some(Self::UInt4),
            35 => Some(Self::Texture2DSampler),
            36 => Some(Self::TextureExternalSampler),
            37 => Some(Self::Texture2DRectSampler),
            38 => Some(Self::Texture2D),
            39 => Some(Self::Sampler),
            40 => Some(Self::Input),
            _ => None,
        }
    }

    /// Mirrors `SkSLTypeVecLength` in `src/core/SkSLTypeShared.h`.
    pub const fn vec_length(self) -> i32 {
        match self {
            Self::Float
            | Self::Half
            | Self::Bool
            | Self::Short
            | Self::UShort
            | Self::Int
            | Self::UInt => 1,
            Self::Float2
            | Self::Half2
            | Self::Bool2
            | Self::Short2
            | Self::UShort2
            | Self::Int2
            | Self::UInt2 => 2,
            Self::Float3
            | Self::Half3
            | Self::Bool3
            | Self::Short3
            | Self::UShort3
            | Self::Int3
            | Self::UInt3 => 3,
            Self::Float4
            | Self::Half4
            | Self::Bool4
            | Self::Short4
            | Self::UShort4
            | Self::Int4
            | Self::UInt4 => 4,
            _ => -1,
        }
    }

    /// Mirrors `SkSLTypeCanBeUniformValue` in `src/core/SkSLTypeShared.h`.
    pub const fn can_be_uniform_value(self) -> bool {
        matches!(
            self,
            Self::Float
                | Self::Float2
                | Self::Float3
                | Self::Float4
                | Self::Float2x2
                | Self::Float3x3
                | Self::Float4x4
                | Self::Half
                | Self::Half2
                | Self::Half3
                | Self::Half4
                | Self::Half2x2
                | Self::Half3x3
                | Self::Half4x4
                | Self::Int
                | Self::Int2
                | Self::Int3
                | Self::Int4
                | Self::UInt
                | Self::UInt2
                | Self::UInt3
                | Self::UInt4
        )
    }
}

/// Uniform binding constants matching `GrMtlUniformHandler`.
pub const UNIFORMS_PER_BLOCK: usize = 8;
pub const UNIFORM_BINDING: usize = 0;
pub const LAST_UNIFORM_BINDING: usize = UNIFORM_BINDING;
pub const UNIFORM_BINDING_COUNT: usize = 1;

/// Returns `(alignment - 1)` bitmask for Metal uniform buffer packing.
/// Mirrors `sksltype_to_alignment_mask` in `GrMtlUniformHandler.mm`.
pub const fn sksl_type_to_alignment_mask(ty: SkSLType) -> Option<u32> {
    match ty {
        SkSLType::Int | SkSLType::UInt | SkSLType::Float => Some(0x3),
        SkSLType::Int2 | SkSLType::UInt2 | SkSLType::Float2 => Some(0x7),
        SkSLType::Int3
        | SkSLType::UInt3
        | SkSLType::Float3
        | SkSLType::Int4
        | SkSLType::UInt4
        | SkSLType::Float4 => Some(0xF),

        SkSLType::Float2x2 => Some(0x7),
        SkSLType::Float3x3 | SkSLType::Float4x4 => Some(0xF),

        SkSLType::Short | SkSLType::UShort | SkSLType::Half => Some(0x1),
        SkSLType::Short2 | SkSLType::UShort2 | SkSLType::Half2 => Some(0x3),
        SkSLType::Short3
        | SkSLType::Short4
        | SkSLType::UShort3
        | SkSLType::UShort4
        | SkSLType::Half3
        | SkSLType::Half4 => Some(0x7),

        SkSLType::Half2x2 => Some(0x3),
        SkSLType::Half3x3 | SkSLType::Half4x4 => Some(0x7),

        _ => None,
    }
}

/// Returns the byte size taken up in Metal buffers for `SkSLType`.
/// Mirrors `sksltype_to_mtl_size` in `GrMtlUniformHandler.mm`.
pub const fn sksl_type_to_mtl_size(ty: SkSLType) -> Option<u32> {
    match ty {
        SkSLType::Int | SkSLType::UInt | SkSLType::Float => Some(4),
        SkSLType::Int2 | SkSLType::UInt2 | SkSLType::Float2 => Some(8),
        SkSLType::Int3
        | SkSLType::UInt3
        | SkSLType::Float3
        | SkSLType::Int4
        | SkSLType::UInt4
        | SkSLType::Float4 => Some(16),

        SkSLType::Float2x2 => Some(16),
        SkSLType::Float3x3 => Some(48),
        SkSLType::Float4x4 => Some(64),

        SkSLType::Short | SkSLType::UShort | SkSLType::Half => Some(2),
        SkSLType::Short2 | SkSLType::UShort2 | SkSLType::Half2 => Some(4),
        SkSLType::Short3
        | SkSLType::Short4
        | SkSLType::UShort3
        | SkSLType::UShort4
        | SkSLType::Half3
        | SkSLType::Half4 => Some(8),

        SkSLType::Half2x2 => Some(8),
        SkSLType::Half3x3 => Some(24),
        SkSLType::Half4x4 => Some(32),

        _ => None,
    }
}

/// Computes the aligned UBO offset for a new uniform and updates `current_offset`
/// and `max_alignment`. Mirrors `get_ubo_aligned_offset` in `GrMtlUniformHandler.mm`.
pub fn get_ubo_aligned_offset(
    current_offset: &mut u32,
    max_alignment: &mut u32,
    ty: SkSLType,
    array_count: i32,
) -> Option<u32> {
    let alignment_mask = sksl_type_to_alignment_mask(ty)?;
    let mtl_size = sksl_type_to_mtl_size(ty)?;
    if alignment_mask > *max_alignment {
        *max_alignment = alignment_mask;
    }
    let mut offset_diff = *current_offset & alignment_mask;
    if offset_diff != 0 {
        offset_diff = alignment_mask - offset_diff + 1;
    }
    let uniform_offset = *current_offset + offset_diff;
    if array_count != 0 {
        *current_offset = uniform_offset + mtl_size.wrapping_mul(array_count as u32);
    } else {
        *current_offset = uniform_offset + mtl_size;
    }
    Some(uniform_offset)
}

/// Computes padded Metal uniform buffer size aligned to the largest element alignment.
/// Mirrors `buffer_size(offset, maxAlignment)` in `GrMtlPipelineStateBuilder.mm`.
pub const fn compute_ubo_buffer_size(offset: u32, max_alignment_mask: u32) -> u32 {
    let mut offset_diff = offset & max_alignment_mask;
    if offset_diff != 0 {
        offset_diff = max_alignment_mask - offset_diff + 1;
    }
    offset + offset_diff
}

/// Determines the uniform variable name prefix (`'u'` or `'\0'`).
/// Mirrors `GrMtlUniformHandler::internalAddUniformArray`.
pub fn uniform_name_prefix(name: &str, no_mangle_prefix: &str) -> u8 {
    if name.starts_with('u') || (!no_mangle_prefix.is_empty() && name.starts_with(no_mangle_prefix)) {
        0
    } else {
        b'u'
    }
}

/// Formats the `offset=<N>` layout qualifier string.
pub fn format_uniform_offset_qualifier(offset: u32) -> String {
    format!("offset={offset}")
}

/// Formats the `metal, binding=<N>` layout qualifier string for samplers.
pub fn format_sampler_binding_qualifier(binding: i32) -> String {
    format!("metal, binding={binding}")
}

/// Formats the uniform buffer block declaration header.
pub fn format_uniform_block_decl(binding: usize, uniforms_body: &str) -> String {
    if uniforms_body.is_empty() {
        String::new()
    } else {
        format!("layout (metal, binding={binding}) uniform uniformBuffer\n{{\n{uniforms_body}\n}};\n")
    }
}

/// Allocation outcome when adding a uniform to `UniformLayoutTracker`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformAllocation {
    pub index: usize,
    pub offset: u32,
    pub new_ubo_offset: u32,
    pub max_alignment_mask: u32,
}

/// Stateful Metal UBO + sampler binding tracker.
#[derive(Clone, Debug, Default)]
pub struct UniformLayoutTracker {
    current_ubo_offset: u32,
    current_ubo_max_alignment: u32,
    uniform_offsets: Vec<u32>,
    sampler_count: usize,
}

impl UniformLayoutTracker {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_uniform(&mut self, ty: SkSLType, array_count: i32) -> Option<UniformAllocation> {
        let offset = get_ubo_aligned_offset(
            &mut self.current_ubo_offset,
            &mut self.current_ubo_max_alignment,
            ty,
            array_count,
        )?;
        let index = self.uniform_offsets.len();
        self.uniform_offsets.push(offset);
        Some(UniformAllocation {
            index,
            offset,
            new_ubo_offset: self.current_ubo_offset,
            max_alignment_mask: self.current_ubo_max_alignment,
        })
    }

    pub fn add_sampler(&mut self) -> usize {
        let binding = self.sampler_count;
        self.sampler_count += 1;
        binding
    }

    pub fn current_ubo_offset(&self) -> u32 {
        self.current_ubo_offset
    }

    pub fn current_ubo_max_alignment(&self) -> u32 {
        self.current_ubo_max_alignment
    }

    pub fn padded_buffer_size(&self) -> u32 {
        compute_ubo_buffer_size(self.current_ubo_offset, self.current_ubo_max_alignment)
    }

    pub fn num_uniforms(&self) -> usize {
        self.uniform_offsets.len()
    }

    pub fn num_samplers(&self) -> usize {
        self.sampler_count
    }

    pub fn uniform_offset(&self, index: usize) -> Option<u32> {
        self.uniform_offsets.get(index).copied()
    }
}
