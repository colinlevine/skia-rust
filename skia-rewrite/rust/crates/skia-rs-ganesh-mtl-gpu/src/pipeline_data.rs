//! Safe Rust Metal uniform data manager planning (`GrMtlPipelineStateDataManager.mm`).

use crate::uniform_handler::{SkSLType, UNIFORM_BINDING};

/// Kinds of uniform setter overrides implemented by `GrMtlPipelineStateDataManager`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum UniformSetKind {
    Int1v = 0,
    Float1v = 1,
    Int2v = 2,
    Float2v = 3,
    Matrix2fv = 4,
}

impl UniformSetKind {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Int1v),
            1 => Some(Self::Float1v),
            2 => Some(Self::Int2v),
            3 => Some(Self::Float2v),
            4 => Some(Self::Matrix2fv),
            _ => None,
        }
    }

    /// Number of scalar elements passed to `GrUniformDataManager::copyUniforms`.
    pub const fn scalar_count(self, array_count: i32) -> i32 {
        match self {
            Self::Int1v | Self::Float1v => array_count,
            Self::Int2v | Self::Float2v => array_count * 2,
            Self::Matrix2fv => array_count * 4,
        }
    }

    /// Checks whether `uniform_type` is valid for this setter kind.
    pub const fn matches_type(self, uniform_type: SkSLType) -> bool {
        match self {
            Self::Int1v => matches!(uniform_type, SkSLType::Int | SkSLType::Short),
            Self::Float1v => matches!(uniform_type, SkSLType::Float | SkSLType::Half),
            Self::Int2v => matches!(uniform_type, SkSLType::Int2 | SkSLType::Short2),
            Self::Float2v => matches!(uniform_type, SkSLType::Float2 | SkSLType::Half2),
            Self::Matrix2fv => matches!(uniform_type, SkSLType::Float2x2 | SkSLType::Half2x2),
        }
    }
}

/// Validates array bounds matching `GrMtlPipelineStateDataManager::set*`.
/// `declared_array_count == 0` corresponds to `GrShaderVar::kNonArray`.
pub const fn validate_uniform_set(
    kind: UniformSetKind,
    uniform_type: SkSLType,
    array_count: i32,
    declared_array_count: i32,
) -> bool {
    kind.matches_type(uniform_type)
        && array_count > 0
        && (array_count <= declared_array_count
            || (array_count == 1 && declared_array_count == 0))
}

/// Upload mechanism selected by `GrMtlPipelineStateDataManager::uploadAndBindUniformBuffers`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum UniformUploadMode {
    None = 0,
    SetBytes = 1,
    RingBuffer = 2,
}

/// Complete upload plan for `uploadAndBindUniformBuffers`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformUploadPlan {
    pub mode: UniformUploadMode,
    pub binding_index: u32,
    pub size: u32,
    pub clear_dirty_flag: bool,
}

/// Plans how uniforms should be uploaded and bound on Metal.
/// Mirrors `GrMtlPipelineStateDataManager::uploadAndBindUniformBuffers`.
pub const fn plan_uniform_upload(
    uniform_size: u32,
    uniforms_dirty: bool,
    max_push_constants_size: u32,
    avail_set_bytes: bool,
) -> UniformUploadPlan {
    if uniform_size == 0 || !uniforms_dirty {
        return UniformUploadPlan {
            mode: UniformUploadMode::None,
            binding_index: UNIFORM_BINDING as u32,
            size: 0,
            clear_dirty_flag: false,
        };
    }

    if avail_set_bytes && uniform_size <= max_push_constants_size {
        UniformUploadPlan {
            mode: UniformUploadMode::SetBytes,
            binding_index: UNIFORM_BINDING as u32,
            size: uniform_size,
            clear_dirty_flag: true,
        }
    } else {
        UniformUploadPlan {
            mode: UniformUploadMode::RingBuffer,
            binding_index: UNIFORM_BINDING as u32,
            size: uniform_size,
            clear_dirty_flag: true,
        }
    }
}
