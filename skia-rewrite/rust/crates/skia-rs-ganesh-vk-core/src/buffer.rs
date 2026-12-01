//! Safe Rust implementation of `src/gpu/ganesh/vk/GrVkBuffer.cpp` planning logic.
//!
//! Covers buffer protection/mappability/usage flag resolution, memory allocator
//! `BufferUsage` selection, `vkCmdUpdateBuffer` vs transfer-buffer upload routing,
//! and map/unmap read/flush range planning.

use skia_rs_gpu_vk_shared::vk_types::BufferUsage;

use crate::vk_constants::{
    VK_BUFFER_CREATE_PROTECTED_BIT, VK_BUFFER_USAGE_INDEX_BUFFER_BIT,
    VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT, VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    VK_BUFFER_USAGE_TRANSFER_SRC_BIT, VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
    VK_BUFFER_USAGE_VERTEX_BUFFER_BIT,
};

/// Mirrors `GrGpuBufferType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GrGpuBufferType {
    Vertex = 0,
    Index = 1,
    DrawIndirect = 2,
    XferCpuToGpu = 3,
    XferGpuToCpu = 4,
    Uniform = 5,
}

impl GrGpuBufferType {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Index),
            2 => Some(Self::DrawIndirect),
            3 => Some(Self::XferCpuToGpu),
            4 => Some(Self::XferGpuToCpu),
            5 => Some(Self::Uniform),
            _ => None,
        }
    }
}

/// Mirrors `GrAccessPattern`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum GrAccessPattern {
    Dynamic = 0,
    Static = 1,
    Stream = 2,
}

impl GrAccessPattern {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Dynamic),
            1 => Some(Self::Static),
            2 => Some(Self::Stream),
            _ => None,
        }
    }
}

/// Plan for creating a `VkBuffer` and allocating its Vulkan memory, matching `GrVkBuffer::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct VkBufferCreatePlan {
    pub is_protected: bool,
    pub requires_mappable: bool,
    pub alloc_usage: u32,
    pub vk_create_flags: u32,
    pub vk_usage_flags: u32,
}

/// Computes `VkBufferCreatePlan` for `GrVkBuffer::Make`.
#[inline]
pub const fn plan_vk_buffer_create(
    buffer_type: GrGpuBufferType,
    access_pattern: GrAccessPattern,
    protected_context: bool,
    gpu_only_buffers_more_performant: bool,
) -> VkBufferCreatePlan {
    let is_protected = protected_context
        && matches!(access_pattern, GrAccessPattern::Static)
        && !matches!(
            buffer_type,
            GrGpuBufferType::Vertex | GrGpuBufferType::Index | GrGpuBufferType::DrawIndirect
        );

    let requires_mappable = !is_protected
        && (matches!(
            access_pattern,
            GrAccessPattern::Dynamic | GrAccessPattern::Stream
        ) || !gpu_only_buffers_more_performant);

    let alloc_usage = match buffer_type {
        GrGpuBufferType::XferCpuToGpu => BufferUsage::TransfersFromCpuToGpu,
        GrGpuBufferType::XferGpuToCpu => BufferUsage::TransfersFromGpuToCpu,
        _ => {
            if requires_mappable {
                BufferUsage::CpuWritesGpuReads
            } else {
                BufferUsage::GpuOnly
            }
        }
    };

    let vk_create_flags = if is_protected {
        VK_BUFFER_CREATE_PROTECTED_BIT
    } else {
        0
    };

    let mut vk_usage_flags = match buffer_type {
        GrGpuBufferType::Vertex => {
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        GrGpuBufferType::Index => {
            VK_BUFFER_USAGE_INDEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        }
        GrGpuBufferType::DrawIndirect => VK_BUFFER_USAGE_INDIRECT_BUFFER_BIT,
        GrGpuBufferType::Uniform => VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT,
        GrGpuBufferType::XferCpuToGpu => VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
        GrGpuBufferType::XferGpuToCpu => VK_BUFFER_USAGE_TRANSFER_DST_BIT,
    };

    if !requires_mappable {
        vk_usage_flags |= VK_BUFFER_USAGE_TRANSFER_DST_BIT;
    }

    VkBufferCreatePlan {
        is_protected,
        requires_mappable,
        alloc_usage: alloc_usage as u32,
        vk_create_flags,
        vk_usage_flags,
    }
}

/// Returns true if `GrVkBuffer::copyCpuDataToGpuBuffer` should use `vkCmdUpdateBuffer`
/// instead of allocating a transfer buffer.
#[inline]
pub const fn can_use_vk_cmd_update_buffer(
    offset: usize,
    size: usize,
    avoid_update_buffers: bool,
) -> bool {
    size <= 65536 && (size & 3) == 0 && (offset & 3) == 0 && !avoid_update_buffers
}

/// Computes `readSize` for `GrVkBuffer::onMap(MapType)` (`kRead == 0`, `kWriteDiscard == 1`).
#[inline]
pub const fn buffer_map_read_size(is_read_map: bool, buffer_size: usize) -> usize {
    if is_read_map {
        buffer_size
    } else {
        0
    }
}

/// Computes `flushSize` for `GrVkBuffer::onUnmap(MapType)`.
#[inline]
pub const fn buffer_unmap_flush_size(is_write_discard: bool, buffer_size: usize) -> usize {
    if is_write_discard {
        buffer_size
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_create_plans() {
        // Static vertex buffer on discrete GPU -> GpuOnly + TRANSFER_DST
        let p = plan_vk_buffer_create(GrGpuBufferType::Vertex, GrAccessPattern::Static, false, true);
        assert!(!p.is_protected);
        assert!(!p.requires_mappable);
        assert_eq!(p.alloc_usage, BufferUsage::GpuOnly as u32);
        assert_eq!(
            p.vk_usage_flags,
            VK_BUFFER_USAGE_VERTEX_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        );

        // Static uniform buffer in protected context -> protected + non-mappable + TRANSFER_DST
        let u = plan_vk_buffer_create(GrGpuBufferType::Uniform, GrAccessPattern::Static, true, false);
        assert!(u.is_protected);
        assert!(!u.requires_mappable);
        assert_eq!(u.vk_create_flags, VK_BUFFER_CREATE_PROTECTED_BIT);
        assert_eq!(
            u.vk_usage_flags,
            VK_BUFFER_USAGE_UNIFORM_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT
        );

        // Static vertex buffer in protected context is NOT protected (per Skia rule)
        let pv = plan_vk_buffer_create(GrGpuBufferType::Vertex, GrAccessPattern::Static, true, false);
        assert!(!pv.is_protected);
        assert!(pv.requires_mappable);

        // Transfer buffers always select matching alloc usage
        let xfer = plan_vk_buffer_create(
            GrGpuBufferType::XferCpuToGpu,
            GrAccessPattern::Dynamic,
            false,
            true,
        );
        assert_eq!(xfer.alloc_usage, BufferUsage::TransfersFromCpuToGpu as u32);
        assert_eq!(xfer.vk_usage_flags, VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    }

    #[test]
    fn update_buffer_threshold_and_alignment() {
        assert!(can_use_vk_cmd_update_buffer(0, 65536, false));
        assert!(!can_use_vk_cmd_update_buffer(0, 65540, false));
        assert!(!can_use_vk_cmd_update_buffer(2, 64, false));
        assert!(!can_use_vk_cmd_update_buffer(0, 62, false));
        assert!(!can_use_vk_cmd_update_buffer(0, 64, true));
    }
}
