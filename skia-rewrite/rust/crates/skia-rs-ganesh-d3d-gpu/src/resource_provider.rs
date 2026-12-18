//! Resource provider sampler mapping, constant upload alignment, LRU cache tracking,
//! descriptor-table range planning, and mipmap compute HLSL source (`GrD3DResourceProvider.cpp`).

use std::collections::{HashMap, VecDeque};

use crate::d3d_constants::{
    SamplerFilter, SamplerMipmapMode, SamplerWrapMode, D3D12_FILTER_ANISOTROPIC,
    D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT, D3D12_FILTER_MIN_MAG_MIP_LINEAR,
    D3D12_FILTER_MIN_MAG_MIP_POINT, D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR,
    D3D12_TEXTURE_ADDRESS_MODE_BORDER, D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
    D3D12_TEXTURE_ADDRESS_MODE_MIRROR, D3D12_TEXTURE_ADDRESS_MODE_WRAP,
};
use crate::pipeline_builder::align_constant_buffer_size;

/// Maximum descriptor ranges copied at once in `DescriptorTableCache`.
pub const DESCRIPTOR_TABLE_CACHE_CAPACITY: usize = 64;
pub const DESCRIPTOR_TABLE_MAX_RANGE_SIZES: usize = 8;

/// Planned D3D12 sampler creation parameters (`findOrCreateCompatibleSampler`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SamplerDescPlan {
    pub filter: u32,
    pub max_lod: f32,
    pub max_anisotropy: u32,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
}

/// Maps `GrSamplerState::WrapMode` to `D3D12_TEXTURE_ADDRESS_MODE`.
pub const fn wrap_mode_to_d3d_address_mode(wrap: SamplerWrapMode) -> u32 {
    match wrap {
        SamplerWrapMode::Clamp => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        SamplerWrapMode::Repeat => D3D12_TEXTURE_ADDRESS_MODE_WRAP,
        SamplerWrapMode::MirrorRepeat => D3D12_TEXTURE_ADDRESS_MODE_MIRROR,
        SamplerWrapMode::ClampToBorder => D3D12_TEXTURE_ADDRESS_MODE_BORDER,
    }
}

/// Maps `GrSamplerState` filtering properties to `D3D12_FILTER`.
pub const fn sampler_to_d3d_filter(
    is_aniso: bool,
    filter: SamplerFilter,
    mipmap_mode: SamplerMipmapMode,
) -> u32 {
    if is_aniso {
        return D3D12_FILTER_ANISOTROPIC;
    }
    match mipmap_mode {
        // When the mode is kNone we disable filtering using maxLOD = 0.
        SamplerMipmapMode::None | SamplerMipmapMode::Nearest => match filter {
            SamplerFilter::Nearest => D3D12_FILTER_MIN_MAG_MIP_POINT,
            SamplerFilter::Linear => D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT,
        },
        SamplerMipmapMode::Linear => match filter {
            SamplerFilter::Nearest => D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR,
            SamplerFilter::Linear => D3D12_FILTER_MIN_MAG_MIP_LINEAR,
        },
    }
}

/// Plans `D3D12_SAMPLER_DESC` creation parameters for `findOrCreateCompatibleSampler`.
pub const fn plan_sampler_desc(
    wrap_x: SamplerWrapMode,
    wrap_y: SamplerWrapMode,
    filter: SamplerFilter,
    mipmap_mode: SamplerMipmapMode,
    is_aniso: bool,
    max_aniso: u32,
) -> SamplerDescPlan {
    let mipmapped = !matches!(mipmap_mode, SamplerMipmapMode::None);
    SamplerDescPlan {
        filter: sampler_to_d3d_filter(is_aniso, filter, mipmap_mode),
        max_lod: if mipmapped { f32::MAX } else { 0.0 },
        max_anisotropy: max_aniso,
        address_mode_u: wrap_mode_to_d3d_address_mode(wrap_x),
        address_mode_v: wrap_mode_to_d3d_address_mode(wrap_y),
    }
}

/// Planned constant buffer suballocation size and GPU virtual address calculation.
pub const fn plan_constant_upload_size(size: usize) -> usize {
    align_constant_buffer_size(size)
}

/// Computes GPU virtual address of a constant ring buffer slice.
pub const fn compute_constant_gpu_address(base_gpu_addr: u64, slice_offset: usize) -> u64 {
    base_gpu_addr.wrapping_add(slice_offset as u64)
}

/// Safe Rust LRU cache state for descriptor tables (`DescriptorTableCache`),
/// mapping a vector of CPU descriptor handle addresses (`usize`) to an opaque cached token (`u64`).
#[derive(Debug, Clone)]
pub struct DescriptorTableLruCache {
    capacity: usize,
    entries: HashMap<Vec<usize>, u64>,
    lru_order: VecDeque<Vec<usize>>,
}

impl DescriptorTableLruCache {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: HashMap::with_capacity(cap),
            lru_order: VecDeque::with_capacity(cap),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Looks up a descriptor handle tuple; on hit, moves it to MRU and returns its token.
    pub fn find(&mut self, handles: &[usize]) -> Option<u64> {
        let val = *self.entries.get(handles)?;
        if let Some(pos) = self.lru_order.iter().position(|k| k.as_slice() == handles) {
            if let Some(key) = self.lru_order.remove(pos) {
                self.lru_order.push_back(key);
            }
        }
        Some(val)
    }

    /// Inserts a descriptor handle tuple -> token mapping, returning any evicted token.
    pub fn insert(&mut self, handles: Vec<usize>, token: u64) -> Option<u64> {
        if let Some(existing) = self.entries.insert(handles.clone(), token) {
            if let Some(pos) = self.lru_order.iter().position(|k| k == &handles) {
                self.lru_order.remove(pos);
            }
            self.lru_order.push_back(handles);
            return Some(existing);
        }

        let mut evicted = None;
        if self.lru_order.len() >= self.capacity {
            if let Some(oldest_key) = self.lru_order.pop_front() {
                evicted = self.entries.remove(&oldest_key);
            }
        }
        self.lru_order.push_back(handles);
        evicted
    }

    /// Releases all cached entries (called on `prepForSubmit`), returning all tokens in LRU order.
    pub fn release(&mut self) -> Vec<u64> {
        let mut out = Vec::with_capacity(self.entries.len());
        while let Some(k) = self.lru_order.pop_front() {
            if let Some(v) = self.entries.remove(&k) {
                out.push(v);
            }
        }
        self.entries.clear();
        out
    }
}

/// Pipeline state cache statistics tracker (`PipelineStateCache` debug stats).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PipelineCacheStats {
    pub total_requests: u64,
    pub cache_misses: u64,
}

impl PipelineCacheStats {
    pub fn record_request(&mut self, hit: bool) {
        self.total_requests = self.total_requests.saturating_add(1);
        if !hit {
            self.cache_misses = self.cache_misses.saturating_add(1);
        }
    }

    pub fn miss_percent(&self) -> f32 {
        if self.total_requests > 0 {
            100.0 * (self.cache_misses as f32) / (self.total_requests as f32)
        } else {
            0.0
        }
    }
}

/// Exact HLSL compute shader for mipmap generation (`GrD3DResourceProvider::findOrCreateMipmapPipeline`).
/// NUL-terminated for zero-copy C++ interop.
pub const MIPMAP_COMPUTE_SHADER_HLSL: &str = concat!(
    "SamplerState textureSampler : register(s0, space1);\n",
    "Texture2D<float4> inputTexture : register(t1, space1);\n",
    "RWTexture2D<float4> outUAV : register(u2, space1);\n",
    "\n",
    "cbuffer UniformBuffer : register(b0, space0) {\n",
    "    float2 inverseDims;\n",
    "    uint mipLevel;\n",
    "    uint sampleMode;\n",
    "}\n",
    "\n",
    "[numthreads(8, 8, 1)]\n",
    "void main(uint groupIndex : SV_GroupIndex, uint3 threadID : SV_DispatchThreadID) {\n",
    "    float2 uv = inverseDims * (threadID.xy + 0.5);\n",
    "    float4 mipVal;\n",
    "    switch (sampleMode) {\n",
    "        case 0: {\n",
    "            mipVal = inputTexture.SampleLevel(textureSampler, uv, mipLevel);\n",
    "            break;\n",
    "        }\n",
    "        case 1: {\n",
    "            float2 uvdiff = inverseDims * 0.25;\n",
    "            mipVal = inputTexture.SampleLevel(textureSampler, uv-uvdiff, mipLevel);\n",
    "            mipVal += inputTexture.SampleLevel(textureSampler, uv+uvdiff, mipLevel);\n",
    "            uvdiff.y = -uvdiff.y;\n",
    "            mipVal += inputTexture.SampleLevel(textureSampler, uv-uvdiff, mipLevel);\n",
    "            mipVal += inputTexture.SampleLevel(textureSampler, uv+uvdiff, mipLevel);\n",
    "            mipVal *= 0.25;\n",
    "            break;\n",
    "        }\n",
    "        case 2: {\n",
    "            float2 uvdiff = float2(inverseDims.x * 0.25, 0);\n",
    "            mipVal = inputTexture.SampleLevel(textureSampler, uv-uvdiff, mipLevel);\n",
    "            mipVal += inputTexture.SampleLevel(textureSampler, uv+uvdiff, mipLevel);\n",
    "            mipVal *= 0.5;\n",
    "            break;\n",
    "        }\n",
    "        case 3: {\n",
    "            float2 uvdiff = float2(0, inverseDims.y * 0.25);\n",
    "            mipVal = inputTexture.SampleLevel(textureSampler, uv-uvdiff, mipLevel);\n",
    "            mipVal += inputTexture.SampleLevel(textureSampler, uv+uvdiff, mipLevel);\n",
    "            mipVal *= 0.5;\n",
    "            break;\n",
    "        }\n",
    "    }\n",
    "\n",
    "    outUAV[threadID.xy] = mipVal;\n",
    "}\n\0",
);
