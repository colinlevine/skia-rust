//! Safe Rust port of `src/gpu/graphite/compute/ComputeStep.cpp` and `DispatchGroup.cpp`.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::types::MAX_COMPUTE_DATA_FLOW_SLOTS;

static NEXT_COMPUTE_STEP_ID: AtomicU32 = AtomicU32::new(0);

/// Exact port of `ComputeStep`'s atomic `next_id()`.
#[inline]
pub fn next_compute_step_id() -> u32 {
    NEXT_COMPUTE_STEP_ID.fetch_add(1, Ordering::Relaxed)
}

/// Mirror of `skgpu::graphite::ComputeStep::DataFlow`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum DataFlow {
    Private = 0,
    Shared = 1,
}

impl DataFlow {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Private),
            1 => Some(Self::Shared),
            _ => None,
        }
    }
}

/// Mirror of `skgpu::graphite::ComputeStep::ResourceType`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ComputeResourceType {
    UniformBuffer = 0,
    StorageBuffer = 1,
    ReadOnlyStorageBuffer = 2,
    IndirectBuffer = 3,
    WriteOnlyStorageTexture = 4,
    ReadOnlyTexture = 5,
    SampledTexture = 6,
}

impl ComputeResourceType {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::UniformBuffer),
            1 => Some(Self::StorageBuffer),
            2 => Some(Self::ReadOnlyStorageBuffer),
            3 => Some(Self::IndirectBuffer),
            4 => Some(Self::WriteOnlyStorageTexture),
            5 => Some(Self::ReadOnlyTexture),
            6 => Some(Self::SampledTexture),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_buffer(self) -> bool {
        matches!(
            self,
            Self::UniformBuffer
                | Self::StorageBuffer
                | Self::ReadOnlyStorageBuffer
                | Self::IndirectBuffer
        )
    }

    #[inline]
    pub const fn is_texture(self) -> bool {
        matches!(
            self,
            Self::WriteOnlyStorageTexture | Self::ReadOnlyTexture | Self::SampledTexture
        )
    }
}

/// Mirror of `skgpu::graphite::ComputeStep::ResourcePolicy`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ResourcePolicy {
    None = 0,
    Clear = 1,
    Mapped = 2,
}

impl ResourcePolicy {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Clear),
            2 => Some(Self::Mapped),
            _ => None,
        }
    }
}

/// Mirror of `ComputeStep::ResourceDesc` (without the C++ `const char* fSkSL`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ComputeResourceDesc {
    pub res_type: ComputeResourceType,
    pub flow: DataFlow,
    pub policy: ResourcePolicy,
    pub slot: i32,
}

/// Validates that shared slot assignments within a `ComputeStep` are in bounds and unique,
/// matching the debug checks in `ComputeStep::ComputeStep`.
pub fn validate_compute_step_slots(resources: &[ComputeResourceDesc]) -> bool {
    let mut used = [false; MAX_COMPUTE_DATA_FLOW_SLOTS];
    for r in resources {
        if r.flow == DataFlow::Shared {
            if r.slot < 0 || (r.slot as usize) >= MAX_COMPUTE_DATA_FLOW_SLOTS {
                return false;
            }
            let idx = r.slot as usize;
            if used[idx] {
                return false;
            }
            used[idx] = true;
        }
    }
    true
}

/// Resource kind currently held in a shared slot or allocated by `allocateResource`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SlotResourceKind {
    Empty = 0,
    Buffer = 1,
    Texture = 2,
    Sampler = 3,
}

impl SlotResourceKind {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Empty),
            1 => Some(Self::Buffer),
            2 => Some(Self::Texture),
            3 => Some(Self::Sampler),
            _ => None,
        }
    }
}

/// Action planned for a single resource declaration inside `DispatchGroup::Builder::appendStepInternal`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ResourceSlotAction {
    /// Allocate a private resource (never writes to `fOutputTable`).
    AllocatePrivate = 0,
    /// Shared slot is empty: allocate and store into `fOutputTable.fSharedSlots[slot]`.
    AllocateShared = 1,
    /// Shared slot is already populated: reuse it (no allocation).
    ReuseShared = 2,
    /// Shared slot is a texture and this resource is `kSampledTexture`: reuse texture AND
    /// allocate a sampler bound at `sampler_binding_index`.
    ReuseSharedTextureAndAllocateSampler = 3,
}

/// Binding index assignment state machine matching `DispatchGroup::Builder::appendStepInternal`.
#[derive(Copy, Clone, Debug)]
pub struct BindingIndexAssigner {
    pub separate_sampler: bool,
    pub textures_use_distinct_idx_ranges: bool,
    pub buffer_or_global_index: u32,
    pub tex_index: u32,
}

impl BindingIndexAssigner {
    #[inline]
    pub const fn new(separate_sampler: bool, textures_use_distinct_idx_ranges: bool) -> Self {
        debug_assert!(!(separate_sampler && textures_use_distinct_idx_ranges));
        Self {
            separate_sampler,
            textures_use_distinct_idx_ranges,
            buffer_or_global_index: 0,
            tex_index: 0,
        }
    }

    /// Computes the binding index for a sampler associated with a `kSampledTexture`.
    #[inline]
    pub fn next_sampler_binding_index(&mut self) -> u32 {
        if self.textures_use_distinct_idx_ranges {
            self.tex_index
        } else if self.separate_sampler {
            let idx = self.buffer_or_global_index;
            self.buffer_or_global_index += 1;
            idx
        } else {
            self.buffer_or_global_index
        }
    }

    /// Computes the binding index for a buffer resource.
    #[inline]
    pub fn next_buffer_binding_index(&mut self) -> u32 {
        let idx = self.buffer_or_global_index;
        self.buffer_or_global_index += 1;
        idx
    }

    /// Computes the binding index for a texture resource.
    #[inline]
    pub fn next_texture_binding_index(&mut self) -> u32 {
        if self.textures_use_distinct_idx_ranges {
            let idx = self.tex_index;
            self.tex_index += 1;
            idx
        } else {
            let idx = self.buffer_or_global_index;
            self.buffer_or_global_index += 1;
            idx
        }
    }
}

/// Plans the slot action for one resource in `DispatchGroup::Builder::appendStepInternal`.
#[inline]
pub const fn plan_resource_slot_action(
    res: ComputeResourceDesc,
    existing_slot_kind: SlotResourceKind,
) -> ResourceSlotAction {
    match res.flow {
        DataFlow::Private => ResourceSlotAction::AllocatePrivate,
        DataFlow::Shared => match existing_slot_kind {
            SlotResourceKind::Empty => ResourceSlotAction::AllocateShared,
            _ => {
                if matches!(res.res_type, ComputeResourceType::SampledTexture) {
                    ResourceSlotAction::ReuseSharedTextureAndAllocateSampler
                } else {
                    ResourceSlotAction::ReuseShared
                }
            }
        },
    }
}

/// Determines whether a new `ComputePipelineDesc` must be appended for `step_unique_id`,
/// matching `DispatchGroup::Builder::appendStepInternal`.
#[inline]
pub const fn should_append_compute_pipeline(
    last_pipeline_unique_id: Option<u32>,
    step_unique_id: u32,
) -> bool {
    match last_pipeline_unique_id {
        None => true,
        Some(prev) => prev != step_unique_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_ids_are_monotonic() {
        let a = next_compute_step_id();
        let b = next_compute_step_id();
        assert_eq!(b, a.wrapping_add(1));
    }

    #[test]
    fn slot_validation_checks_bounds_and_duplicates() {
        let valid = [
            ComputeResourceDesc {
                res_type: ComputeResourceType::StorageBuffer,
                flow: DataFlow::Shared,
                policy: ResourcePolicy::None,
                slot: 0,
            },
            ComputeResourceDesc {
                res_type: ComputeResourceType::UniformBuffer,
                flow: DataFlow::Private,
                policy: ResourcePolicy::Mapped,
                slot: -1,
            },
            ComputeResourceDesc {
                res_type: ComputeResourceType::WriteOnlyStorageTexture,
                flow: DataFlow::Shared,
                policy: ResourcePolicy::None,
                slot: 27,
            },
        ];
        assert!(validate_compute_step_slots(&valid));

        let dup = [valid[0], valid[0]];
        assert!(!validate_compute_step_slots(&dup));

        let oob = [ComputeResourceDesc {
            res_type: ComputeResourceType::StorageBuffer,
            flow: DataFlow::Shared,
            policy: ResourcePolicy::None,
            slot: 28,
        }];
        assert!(!validate_compute_step_slots(&oob));
    }

    #[test]
    fn binding_index_assignment_metal_vulkan_dawn() {
        // Metal: texturesUseDistinctIdxRanges = true, separateSampler = false
        let mut metal = BindingIndexAssigner::new(false, true);
        assert_eq!(metal.next_buffer_binding_index(), 0);
        assert_eq!(metal.next_texture_binding_index(), 0);
        // SampledTexture shares tex_index between sampler and texture
        assert_eq!(metal.next_sampler_binding_index(), 1);
        assert_eq!(metal.next_texture_binding_index(), 1);
        assert_eq!(metal.next_buffer_binding_index(), 1);

        // Dawn: separateSampler = true, texturesUseDistinctIdxRanges = false
        let mut dawn = BindingIndexAssigner::new(true, false);
        assert_eq!(dawn.next_buffer_binding_index(), 0);
        assert_eq!(dawn.next_sampler_binding_index(), 1);
        assert_eq!(dawn.next_texture_binding_index(), 2);

        // Vulkan combined image sampler: both false
        let mut vk = BindingIndexAssigner::new(false, false);
        assert_eq!(vk.next_buffer_binding_index(), 0);
        assert_eq!(vk.next_sampler_binding_index(), 1);
        assert_eq!(vk.next_texture_binding_index(), 1);
        assert_eq!(vk.next_buffer_binding_index(), 2);
    }

    #[test]
    fn pipeline_dedup_decision() {
        assert!(should_append_compute_pipeline(None, 5));
        assert!(!should_append_compute_pipeline(Some(5), 5));
        assert!(should_append_compute_pipeline(Some(5), 6));
    }
}
