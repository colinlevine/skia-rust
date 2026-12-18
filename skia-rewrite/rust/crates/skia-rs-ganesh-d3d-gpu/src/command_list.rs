//! Command list barrier batching, recording/submission state machine,
//! redundant state deduplication, and copy/resolve mode planning (`GrD3DCommandList.cpp`).

use skia_rs_ganesh_d3d_core::root_signature::{RootParamIndex, ROOT_PARAM_INDEX_COUNT};

use crate::d3d_constants::{
    CommandListSubmitResult, D3D12_RESOURCE_BARRIER_FLAG_NONE,
    D3D12_RESOURCE_BARRIER_TYPE_ALIASING, D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
    D3D12_RESOURCE_BARRIER_TYPE_UAV,
};

/// A queued D3D12 resource barrier (Transition, UAV, or Aliasing).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingResourceBarrier {
    pub barrier_type: u32,
    pub flags: u32,
    /// Transition: `pResource`; UAV: `pResource`; Aliasing: `pResourceBefore`.
    pub resource_ptr: usize,
    /// Aliasing: `pResourceAfter`; otherwise 0.
    pub resource_after_ptr: usize,
    /// Transition: `Subresource`; otherwise 0.
    pub subresource: u32,
    /// Transition: `StateBefore`; otherwise 0.
    pub state_before: u32,
    /// Transition: `StateAfter`; otherwise 0.
    pub state_after: u32,
}

/// Decision for `GrD3DCommandList::copyBufferToBuffer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum BufferCopyMode {
    CopyResource = 0,
    CopyBufferRegion = 1,
}

/// Decision for `GrD3DCommandList::copyTextureToTexture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum TextureCopyMode {
    CopyResource = 0,
    CopyTextureRegion = 1,
}

/// Decision for `GrD3DDirectCommandList::resolveSubresourceRegion`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ResolveSubresourceMode {
    ResolveSubresource = 0,
    ResolveSubresourceRegion = 1,
}

/// Plans `copyBufferToBuffer`: uses `CopyResource` when full src and dst match `num_bytes`.
pub const fn plan_copy_buffer_to_buffer(
    dst_size: u64,
    src_size: u64,
    num_bytes: u64,
) -> BufferCopyMode {
    if dst_size == src_size && src_size == num_bytes {
        BufferCopyMode::CopyResource
    } else {
        BufferCopyMode::CopyBufferRegion
    }
}

/// Plans `copyTextureToTexture`: uses `CopyResource` when `subresource_index == u32::MAX`.
pub const fn plan_copy_texture_to_texture(subresource_index: u32) -> TextureCopyMode {
    if subresource_index == u32::MAX {
        TextureCopyMode::CopyResource
    } else {
        TextureCopyMode::CopyTextureRegion
    }
}

/// Plans `resolveSubresourceRegion`.
pub const fn plan_resolve_subresource(
    resolve_subregion_supported: bool,
    query_interface_succeeded: bool,
) -> ResolveSubresourceMode {
    if resolve_subregion_supported && query_interface_succeeded {
        ResolveSubresourceMode::ResolveSubresourceRegion
    } else {
        ResolveSubresourceMode::ResolveSubresource
    }
}

/// Matches `GrD3DCommandList::releaseResources` early-out check.
pub const fn should_release_tracked_resources(
    tracked_resources_len: usize,
    tracked_recycled_len: usize,
) -> bool {
    tracked_resources_len > 0 || tracked_recycled_len > 0
}

/// Safe Rust state machine for `GrD3DCommandList` & `GrD3DDirectCommandList`.
///
/// Tracks recording activity, work presence, pending resource barrier batching,
/// and all cached D3D12 graphics/compute pipeline bindings to elide redundant API calls.
#[derive(Debug, Clone)]
pub struct CommandListState {
    is_active: bool,
    has_work: bool,
    resolve_subregion_supported: bool,
    barriers: Vec<PendingResourceBarrier>,

    // Cached direct command list bindings (0 = null/unbound)
    current_pipeline: usize,
    current_graphics_root_sig: usize,
    current_compute_root_sig: usize,
    current_vertex_buffer: usize,
    current_vertex_stride: usize,
    current_instance_buffer: usize,
    current_instance_stride: usize,
    current_index_buffer: usize,
    current_graphics_cbv_addr: u64,
    current_compute_cbv_addr: u64,
    current_graphics_root_desc_tables: [u64; ROOT_PARAM_INDEX_COUNT],
    current_compute_root_desc_tables: [u64; ROOT_PARAM_INDEX_COUNT],
    current_srv_heap: usize,
    current_sampler_heap: usize,
}

impl CommandListState {
    pub fn new(resolve_subregion_supported: bool) -> Self {
        Self {
            is_active: true,
            has_work: false,
            resolve_subregion_supported,
            barriers: Vec::with_capacity(4),
            current_pipeline: 0,
            current_graphics_root_sig: 0,
            current_compute_root_sig: 0,
            current_vertex_buffer: 0,
            current_vertex_stride: 0,
            current_instance_buffer: 0,
            current_instance_stride: 0,
            current_index_buffer: 0,
            current_graphics_cbv_addr: 0,
            current_compute_cbv_addr: 0,
            current_graphics_root_desc_tables: [0; ROOT_PARAM_INDEX_COUNT],
            current_compute_root_desc_tables: [0; ROOT_PARAM_INDEX_COUNT],
            current_srv_heap: 0,
            current_sampler_heap: 0,
        }
    }

    pub const fn is_active(&self) -> bool {
        self.is_active
    }

    pub const fn has_work(&self) -> bool {
        self.has_work
    }

    pub const fn resolve_subregion_supported(&self) -> bool {
        self.resolve_subregion_supported
    }

    pub fn pending_barriers(&self) -> &[PendingResourceBarrier] {
        &self.barriers
    }

    /// Queues a `D3D12_RESOURCE_BARRIER_TYPE_TRANSITION` barrier and marks work.
    pub fn push_transition_barrier(
        &mut self,
        resource_ptr: usize,
        subresource: u32,
        state_before: u32,
        state_after: u32,
    ) {
        self.barriers.push(PendingResourceBarrier {
            barrier_type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
            flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            resource_ptr,
            resource_after_ptr: 0,
            subresource,
            state_before,
            state_after,
        });
        self.has_work = true;
    }

    /// Queues a `D3D12_RESOURCE_BARRIER_TYPE_UAV` barrier and marks work.
    pub fn push_uav_barrier(&mut self, uav_resource_ptr: usize) {
        self.barriers.push(PendingResourceBarrier {
            barrier_type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            resource_ptr: uav_resource_ptr,
            resource_after_ptr: 0,
            subresource: 0,
            state_before: 0,
            state_after: 0,
        });
        self.has_work = true;
    }

    /// Queues a `D3D12_RESOURCE_BARRIER_TYPE_ALIASING` barrier and marks work.
    pub fn push_aliasing_barrier(&mut self, before_ptr: usize, after_ptr: usize) {
        self.barriers.push(PendingResourceBarrier {
            barrier_type: D3D12_RESOURCE_BARRIER_TYPE_ALIASING,
            flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            resource_ptr: before_ptr,
            resource_after_ptr: after_ptr,
            subresource: 0,
            state_before: 0,
            state_after: 0,
        });
        self.has_work = true;
    }

    /// Drains all queued barriers (after the caller submits them to `ID3D12GraphicsCommandList::ResourceBarrier`).
    pub fn clear_barriers(&mut self) {
        self.barriers.clear();
    }

    /// Marks work as being added; returns number of queued barriers that must be flushed first.
    pub fn begin_adding_work(&mut self) -> usize {
        self.has_work = true;
        self.barriers.len()
    }

    /// Begins closing the command list; returns number of queued barriers to flush before `Close()`.
    pub fn begin_close(&mut self) -> usize {
        self.barriers.len()
    }

    /// Completes closing the command list after `Close()` has run.
    pub fn finish_close(&mut self) {
        self.barriers.clear();
        self.is_active = false;
    }

    /// Plans `GrD3DCommandList::submit`.
    pub fn plan_submit(&self) -> CommandListSubmitResult {
        if !self.has_work {
            CommandListSubmitResult::NoWork
        } else {
            CommandListSubmitResult::Success
        }
    }

    /// Resets recording state and all cached direct command list bindings (`GrD3DCommandList::reset` + `onReset`).
    pub fn reset(&mut self) {
        self.barriers.clear();
        self.is_active = true;
        self.has_work = false;
        self.current_pipeline = 0;
        self.current_graphics_root_sig = 0;
        self.current_compute_root_sig = 0;
        self.current_vertex_buffer = 0;
        self.current_vertex_stride = 0;
        self.current_instance_buffer = 0;
        self.current_instance_stride = 0;
        self.current_index_buffer = 0;
        self.current_graphics_cbv_addr = 0;
        self.current_compute_cbv_addr = 0;
        self.current_graphics_root_desc_tables = [0; ROOT_PARAM_INDEX_COUNT];
        self.current_compute_root_desc_tables = [0; ROOT_PARAM_INDEX_COUNT];
        self.current_srv_heap = 0;
        self.current_sampler_heap = 0;
    }

    // ------------------------------------------------------------------------
    // Direct command list state-change deduplication
    // ------------------------------------------------------------------------

    pub fn try_bind_pipeline(&mut self, pipeline_ptr: usize) -> bool {
        if pipeline_ptr != self.current_pipeline {
            self.current_pipeline = pipeline_ptr;
            true
        } else {
            false
        }
    }

    pub fn try_bind_graphics_root_signature(&mut self, root_sig_ptr: usize) -> bool {
        if root_sig_ptr != self.current_graphics_root_sig {
            self.current_graphics_root_sig = root_sig_ptr;
            self.current_graphics_root_desc_tables = [0; ROOT_PARAM_INDEX_COUNT];
            true
        } else {
            false
        }
    }

    pub fn try_bind_compute_root_signature(&mut self, root_sig_ptr: usize) -> bool {
        if root_sig_ptr != self.current_compute_root_sig {
            self.current_compute_root_sig = root_sig_ptr;
            self.current_compute_root_desc_tables = [0; ROOT_PARAM_INDEX_COUNT];
            true
        } else {
            false
        }
    }

    pub fn try_bind_vertex_buffers(
        &mut self,
        vertex_buf_ptr: usize,
        vertex_stride: usize,
        instance_buf_ptr: usize,
        instance_stride: usize,
    ) -> bool {
        if self.current_vertex_buffer != vertex_buf_ptr
            || self.current_vertex_stride != vertex_stride
            || self.current_instance_buffer != instance_buf_ptr
            || self.current_instance_stride != instance_stride
        {
            self.current_vertex_buffer = vertex_buf_ptr;
            self.current_vertex_stride = vertex_stride;
            self.current_instance_buffer = instance_buf_ptr;
            self.current_instance_stride = instance_stride;
            true
        } else {
            false
        }
    }

    pub fn try_bind_index_buffer(&mut self, index_buf_ptr: usize) -> bool {
        if self.current_index_buffer != index_buf_ptr {
            self.current_index_buffer = index_buf_ptr;
            true
        } else {
            false
        }
    }

    pub fn try_bind_graphics_cbv(&mut self, root_param_index: u32, gpu_addr: u64) -> bool {
        debug_assert_eq!(root_param_index, RootParamIndex::ConstantBufferView as u32);
        if gpu_addr != self.current_graphics_cbv_addr {
            self.current_graphics_cbv_addr = gpu_addr;
            true
        } else {
            false
        }
    }

    pub fn try_bind_compute_cbv(&mut self, root_param_index: u32, gpu_addr: u64) -> bool {
        debug_assert_eq!(root_param_index, RootParamIndex::ConstantBufferView as u32);
        if gpu_addr != self.current_compute_cbv_addr {
            self.current_compute_cbv_addr = gpu_addr;
            true
        } else {
            false
        }
    }

    pub fn try_bind_graphics_desc_table(
        &mut self,
        root_param_index: u32,
        base_gpu_descriptor: u64,
    ) -> bool {
        let idx = root_param_index as usize;
        if idx >= ROOT_PARAM_INDEX_COUNT {
            return false;
        }
        if self.current_graphics_root_desc_tables[idx] != base_gpu_descriptor {
            self.current_graphics_root_desc_tables[idx] = base_gpu_descriptor;
            true
        } else {
            false
        }
    }

    pub fn try_bind_compute_desc_table(
        &mut self,
        root_param_index: u32,
        base_gpu_descriptor: u64,
    ) -> bool {
        let idx = root_param_index as usize;
        if idx >= ROOT_PARAM_INDEX_COUNT {
            return false;
        }
        if self.current_compute_root_desc_tables[idx] != base_gpu_descriptor {
            self.current_compute_root_desc_tables[idx] = base_gpu_descriptor;
            true
        } else {
            false
        }
    }

    pub fn try_bind_descriptor_heaps(&mut self, srv_heap_ptr: usize, sampler_heap_ptr: usize) -> bool {
        if srv_heap_ptr != self.current_srv_heap || sampler_heap_ptr != self.current_sampler_heap {
            self.current_srv_heap = srv_heap_ptr;
            self.current_sampler_heap = sampler_heap_ptr;
            true
        } else {
            false
        }
    }
}
