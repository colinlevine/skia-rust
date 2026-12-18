//! Shared Metal memory allocator planning & tracking (`src/gpu/mtl/MtlMemoryAllocatorImpl.mm`).
//!
//! Tracks dedicated/suballocated buffer & texture allocations and exposes a clean
//! allocation strategy that matches upstream `MtlMemoryAllocatorImpl` (direct device
//! allocation with tracked `MtlAlloc` tokens, plus reusable heap-sizing/alignment
//! helpers for future suballocation).

use std::collections::HashMap;

/// Strategy chosen for a single Metal resource allocation.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MtlAllocStrategy {
    /// Allocate directly from `id<MTLDevice>` (`newBufferWithLength` / `newTextureWithDescriptor`).
    DedicatedDevice = 0,
    /// Suballocate from a managed `MTLHeap` (reserved for heap-backed allocators).
    SuballocateHeap = 1,
}

/// Kind of Metal allocation recorded by `MtlMemoryAllocatorState`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MtlAllocKind {
    Buffer = 0,
    Texture = 1,
}

/// Request metadata for a Metal buffer allocation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlBufferAllocRequest {
    pub length: usize,
    pub resource_options: u64,
}

/// Request metadata for a Metal texture allocation.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlTextureAllocRequest {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub pixel_format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

/// Allocation plan returned to the Obj-C++ `MtlMemoryAllocatorImpl` adapter.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlAllocPlan {
    pub alloc_id: u64,
    pub strategy: MtlAllocStrategy,
    pub estimated_bytes: usize,
}

/// Live allocation record held inside `MtlMemoryAllocatorState`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlAllocRecord {
    pub id: u64,
    pub kind: MtlAllocKind,
    pub strategy: MtlAllocStrategy,
    pub size_bytes: usize,
    pub resource_options: u64,
}

/// Aggregate allocator statistics.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlAllocatorStats {
    pub active_allocations: usize,
    pub total_allocations: u64,
    pub active_bytes: usize,
    pub peak_bytes: usize,
}

/// Rust-owned state machine for `skgpu::MtlMemoryAllocatorImpl`.
#[derive(Debug, Default)]
pub struct MtlMemoryAllocatorState {
    next_id: u64,
    records: HashMap<u64, MtlAllocRecord>,
    total_allocations: u64,
    active_bytes: usize,
    peak_bytes: usize,
}

impl MtlMemoryAllocatorState {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            records: HashMap::new(),
            total_allocations: 0,
            active_bytes: 0,
            peak_bytes: 0,
        }
    }

    /// Plans and registers a new buffer allocation.
    pub fn plan_buffer_alloc(&mut self, req: MtlBufferAllocRequest) -> MtlAllocPlan {
        let id = self.alloc_next_id();
        let strategy = MtlAllocStrategy::DedicatedDevice;
        let record = MtlAllocRecord {
            id,
            kind: MtlAllocKind::Buffer,
            strategy,
            size_bytes: req.length,
            resource_options: req.resource_options,
        };
        self.insert_record(record);
        MtlAllocPlan {
            alloc_id: id,
            strategy,
            estimated_bytes: req.length,
        }
    }

    /// Plans and registers a new texture allocation.
    pub fn plan_texture_alloc(
        &mut self,
        req: MtlTextureAllocRequest,
        is_mac_build: bool,
    ) -> MtlAllocPlan {
        let id = self.alloc_next_id();
        let strategy = MtlAllocStrategy::DedicatedDevice;
        let estimated = estimate_texture_bytes(&req, is_mac_build);
        let record = MtlAllocRecord {
            id,
            kind: MtlAllocKind::Texture,
            strategy,
            size_bytes: estimated,
            resource_options: (req.storage_mode as u64) << 4,
        };
        self.insert_record(record);
        MtlAllocPlan {
            alloc_id: id,
            strategy,
            estimated_bytes: estimated,
        }
    }

    /// Releases a previously allocated token when `MtlMemoryAllocatorImpl::Alloc` drops.
    pub fn free_alloc(&mut self, alloc_id: u64) -> bool {
        if let Some(rec) = self.records.remove(&alloc_id) {
            self.active_bytes = self.active_bytes.saturating_sub(rec.size_bytes);
            true
        } else {
            false
        }
    }

    pub fn get_record(&self, alloc_id: u64) -> Option<MtlAllocRecord> {
        self.records.get(&alloc_id).copied()
    }

    pub fn stats(&self) -> MtlAllocatorStats {
        MtlAllocatorStats {
            active_allocations: self.records.len(),
            total_allocations: self.total_allocations,
            active_bytes: self.active_bytes,
            peak_bytes: self.peak_bytes,
        }
    }

    fn alloc_next_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn insert_record(&mut self, record: MtlAllocRecord) {
        self.total_allocations = self.total_allocations.saturating_add(1);
        self.active_bytes = self.active_bytes.saturating_add(record.size_bytes);
        if self.active_bytes > self.peak_bytes {
            self.peak_bytes = self.active_bytes;
        }
        self.records.insert(record.id, record);
    }
}

/// Estimates total texture footprint in bytes across mip levels, depth, array slices, and samples.
pub fn estimate_texture_bytes(req: &MtlTextureAllocRequest, is_mac_build: bool) -> usize {
    let bpb = crate::formats::mtl_format_bytes_per_block(req.pixel_format, is_mac_build);
    if bpb == 0 || req.width == 0 || req.height == 0 {
        return 0;
    }
    let is_compressed = crate::formats::mtl_format_is_compressed(req.pixel_format, is_mac_build);
    let levels = req.mip_level_count.max(1);
    let samples = req.sample_count.max(1) as usize;
    let slices = req.array_length.max(1) as usize;
    let mut w = req.width as usize;
    let mut h = req.height as usize;
    let mut d = req.depth.max(1) as usize;
    let mut total = 0usize;
    for _ in 0..levels {
        let blocks = if is_compressed {
            w.div_ceil(4).saturating_mul(h.div_ceil(4))
        } else {
            w.saturating_mul(h)
        };
        let level_bytes = blocks
            .saturating_mul(d)
            .saturating_mul(bpb)
            .saturating_mul(samples)
            .saturating_mul(slices);
        total = total.saturating_add(level_bytes);
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        d = (d / 2).max(1);
    }
    total
}
