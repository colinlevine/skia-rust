//! Root signature layout builder & compatibility check (`GrD3DRootSignature.cpp`).

use crate::types::{
    D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND, D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER,
    D3D12_DESCRIPTOR_RANGE_TYPE_SRV, D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
    D3D12_ROOT_PARAMETER_TYPE_CBV, D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
    D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT, D3D12_SHADER_VISIBILITY_ALL,
    SPIRV_SAMPLER_TEXTURE_DESCRIPTOR_SET, SPIRV_UNIFORM_DESCRIPTOR_SET,
};

/// Matches `GrD3DRootSignature::ParamIndex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum RootParamIndex {
    ConstantBufferView = 0,
    ShaderViewDescriptorTable = 1,
    SamplerDescriptorTable = 2,
}

pub const ROOT_PARAM_INDEX_COUNT: usize = 3;

/// Mirrors `D3D12_DESCRIPTOR_RANGE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DescriptorRangeSpec {
    pub range_type: u32,
    pub num_descriptors: u32,
    pub base_shader_register: u32,
    pub register_space: u32,
    pub offset_in_descriptors_from_table_start: u32,
}

/// Mirrors `D3D12_ROOT_PARAMETER` (either CBV or DescriptorTable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootParameterSpec {
    pub parameter_type: u32,
    pub shader_visibility: u32,
    /// For CBV: `Descriptor.ShaderRegister`. For table: unused (0).
    pub cbv_shader_register: u32,
    /// For CBV: `Descriptor.RegisterSpace`. For table: unused (0).
    pub cbv_register_space: u32,
    /// For table: 0 = shader_view_ranges, 1 = sampler_ranges.
    pub table_kind: u32,
    /// For table: number of descriptor ranges in the referenced array.
    pub num_descriptor_ranges: u32,
}

pub const TABLE_KIND_SHADER_VIEWS: u32 = 0;
pub const TABLE_KIND_SAMPLERS: u32 = 1;

/// Full root signature description produced by `build_root_signature_layout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootSignatureLayout {
    pub parameters: Vec<RootParameterSpec>,
    pub shader_view_ranges: Vec<DescriptorRangeSpec>,
    pub sampler_ranges: Vec<DescriptorRangeSpec>,
    pub flags: u32,
}

/// Builds the exact D3D12 root signature layout used by `GrD3DRootSignature::Make`.
pub fn build_root_signature_layout(
    num_texture_samplers: i32,
    num_uavs: i32,
) -> RootSignatureLayout {
    let samplers = num_texture_samplers.max(0) as u32;
    let uavs = num_uavs.max(0) as u32;
    let num_shader_views = samplers.saturating_add(uavs);

    let mut parameters = Vec::with_capacity(ROOT_PARAM_INDEX_COUNT);
    // Parameter 0 is always the uniform CBV.
    parameters.push(RootParameterSpec {
        parameter_type: D3D12_ROOT_PARAMETER_TYPE_CBV,
        shader_visibility: D3D12_SHADER_VISIBILITY_ALL,
        cbv_shader_register: 0,
        cbv_register_space: SPIRV_UNIFORM_DESCRIPTOR_SET,
        table_kind: 0,
        num_descriptor_ranges: 0,
    });

    let mut sampler_ranges = Vec::with_capacity(samplers as usize);
    let mut shader_view_ranges = Vec::with_capacity((samplers + u32::from(uavs > 0)) as usize);

    for i in 0..samplers {
        sampler_ranges.push(DescriptorRangeSpec {
            range_type: D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER,
            num_descriptors: 1,
            base_shader_register: 2 * i,
            register_space: SPIRV_SAMPLER_TEXTURE_DESCRIPTOR_SET,
            offset_in_descriptors_from_table_start: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        });
        shader_view_ranges.push(DescriptorRangeSpec {
            range_type: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            num_descriptors: 1,
            base_shader_register: 2 * i + 1,
            register_space: SPIRV_SAMPLER_TEXTURE_DESCRIPTOR_SET,
            offset_in_descriptors_from_table_start: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        });
    }

    if uavs > 0 {
        shader_view_ranges.push(DescriptorRangeSpec {
            range_type: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            num_descriptors: uavs,
            base_shader_register: 2 * samplers,
            register_space: SPIRV_SAMPLER_TEXTURE_DESCRIPTOR_SET,
            offset_in_descriptors_from_table_start: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
        });
    }

    if num_shader_views > 0 {
        parameters.push(RootParameterSpec {
            parameter_type: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            shader_visibility: D3D12_SHADER_VISIBILITY_ALL,
            cbv_shader_register: 0,
            cbv_register_space: 0,
            table_kind: TABLE_KIND_SHADER_VIEWS,
            num_descriptor_ranges: shader_view_ranges.len() as u32,
        });
    }

    if samplers > 0 {
        parameters.push(RootParameterSpec {
            parameter_type: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            shader_visibility: D3D12_SHADER_VISIBILITY_ALL,
            cbv_shader_register: 0,
            cbv_register_space: 0,
            table_kind: TABLE_KIND_SAMPLERS,
            num_descriptor_ranges: sampler_ranges.len() as u32,
        });
    }

    RootSignatureLayout {
        parameters,
        shader_view_ranges,
        sampler_ranges,
        flags: D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT,
    }
}

/// Matches `GrD3DRootSignature::isCompatible`.
pub const fn root_signature_is_compatible(
    stored_texture_samplers: i32,
    stored_uavs: i32,
    req_texture_samplers: i32,
    req_uavs: i32,
) -> bool {
    stored_texture_samplers == req_texture_samplers && stored_uavs == req_uavs
}
