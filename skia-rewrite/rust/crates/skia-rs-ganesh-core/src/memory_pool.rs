//! Safe Rust port of `src/gpu/ganesh/GrMemoryPool.cpp`.

use std::collections::HashSet;

/// Matches `GrMemoryPool::kMinAllocationSize` (`1 << 10`).
pub const MIN_ALLOCATION_SIZE: usize = 1 << 10;

/// Matches `SkBlockAllocator::kAssignedMarker` (`0xBEEFF00D` -> check or pass from C++).
pub const ASSIGNED_MARKER: u32 = 0xBEEF_F00D;
/// Matches `SkBlockAllocator::kFreedMarker`.
pub const FREED_MARKER: u32 = 0xDEAD_BEEF;

/// Pinning logic matching `GrMemoryPool::Make`.
#[inline]
pub fn pin_pool_sizes(
    prealloc_size: usize,
    min_alloc_size: usize,
    min_allocation_size: usize,
    max_allocation_size: usize,
) -> (usize, usize) {
    let pre = prealloc_size.clamp(min_allocation_size, max_allocation_size);
    let min = min_alloc_size.clamp(min_allocation_size, max_allocation_size);
    (pre, min)
}

/// Computes the inline headroom passed to `SkBlockAllocator` in `GrMemoryPool::GrMemoryPool`.
#[inline]
pub const fn compute_head_inline_bytes(
    prealloc_size: usize,
    allocator_offset: usize,
    allocator_size: usize,
) -> usize {
    prealloc_size - allocator_offset - allocator_size
}

/// Action returned by `plan_release` matching `GrMemoryPool::release`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReleaseAction {
    /// `alive == 1`: this was the last live allocation in the block, so release the entire block.
    ReleaseBlock = 0,
    /// `alive > 1`: decrement metadata to `alive - 1` and release `[start, end)` within the block.
    ReleaseRange = 1,
}

#[inline]
pub const fn plan_release(alive: i32) -> (ReleaseAction, i32) {
    if alive == 1 {
        (ReleaseAction::ReleaseBlock, 0)
    } else {
        (ReleaseAction::ReleaseRange, alive - 1)
    }
}

/// Exact port of `GrMemoryPool::reportLeaks` formatting.
/// Returns `None` if `ids` is empty, otherwise the exact message printed by Skia.
pub fn format_leak_report(ids: &[i32]) -> Option<String> {
    if ids.is_empty() {
        return None;
    }
    let n = ids.len();
    let mut out = String::new();
    for (idx, &id) in ids.iter().enumerate() {
        let i = idx + 1;
        if i == 1 {
            out.push_str(&format!(
                "Leaked {} IDs (in no particular order): {}{}",
                n,
                id,
                if n == i { "\n" } else { "" }
            ));
        } else if i < 11 {
            out.push_str(&format!(", {}{}", id, if n == i { "\n" } else { "" }));
        } else if i == 11 {
            out.push_str(", ...\n");
            break;
        }
    }
    Some(out)
}

/// Safe Rust block-based memory pool model with allocation/release accounting & leak detection.
#[derive(Debug)]
pub struct SafeMemoryPool {
    prealloc_size: usize,
    min_alloc_size: usize,
    alignment: usize,
    blocks: Vec<PoolBlock>,
    live_ids: HashSet<i32>,
    next_id: i32,
}

#[derive(Debug)]
struct PoolBlock {
    capacity: usize,
    cursor: usize,
    live_count: usize,
    data: Vec<u8>,
}

/// Opaque handle representing a live allocation in [`SafeMemoryPool`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PoolAllocation {
    pub block_index: usize,
    pub offset: usize,
    pub size: usize,
    pub id: i32,
}

impl SafeMemoryPool {
    pub fn new(prealloc_size: usize, min_alloc_size: usize, alignment: usize) -> Self {
        let align = alignment.max(1).next_power_of_two();
        let (pre, min) = pin_pool_sizes(prealloc_size, min_alloc_size, MIN_ALLOCATION_SIZE, 1 << 29);
        let head = PoolBlock {
            capacity: pre,
            cursor: 0,
            live_count: 0,
            data: vec![0u8; pre],
        };
        Self {
            prealloc_size: pre,
            min_alloc_size: min,
            alignment: align,
            blocks: vec![head],
            live_ids: HashSet::new(),
            next_id: 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.live_ids.is_empty() && self.blocks.iter().all(|b| b.live_count == 0)
    }

    pub fn prealloc_size(&self) -> usize {
        self.prealloc_size
    }

    pub fn heap_size(&self) -> usize {
        self.blocks.iter().skip(1).map(|b| b.capacity).sum()
    }

    pub fn allocate(&mut self, size: usize) -> PoolAllocation {
        let align_mask = self.alignment - 1;
        let last_idx = self.blocks.len() - 1;
        let aligned_offset = (self.blocks[last_idx].cursor + align_mask) & !align_mask;

        let block_idx = if aligned_offset.checked_add(size).is_some_and(|e| e <= self.blocks[last_idx].capacity) {
            last_idx
        } else {
            let cap = self.min_alloc_size.max(size + self.alignment);
            self.blocks.push(PoolBlock {
                capacity: cap,
                cursor: 0,
                live_count: 0,
                data: vec![0u8; cap],
            });
            self.blocks.len() - 1
        };

        let block = &mut self.blocks[block_idx];
        let offset = (block.cursor + align_mask) & !align_mask;
        block.cursor = offset + size;
        block.live_count += 1;

        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.live_ids.insert(id);

        PoolAllocation { block_index: block_idx, offset, size, id }
    }

    pub fn slice_mut(&mut self, alloc: PoolAllocation) -> &mut [u8] {
        &mut self.blocks[alloc.block_index].data[alloc.offset..alloc.offset + alloc.size]
    }

    pub fn release(&mut self, alloc: PoolAllocation) -> bool {
        if !self.live_ids.remove(&alloc.id) {
            return false;
        }
        let block = &mut self.blocks[alloc.block_index];
        let (action, new_alive) = plan_release(block.live_count as i32);
        match action {
            ReleaseAction::ReleaseBlock => {
                block.live_count = 0;
                block.cursor = 0;
            }
            ReleaseAction::ReleaseRange => {
                block.live_count = new_alive as usize;
                // If releasing the tail allocation, reclaim cursor
                if alloc.offset + alloc.size == block.cursor {
                    block.cursor = alloc.offset;
                }
            }
        }
        // Trim trailing empty non-head blocks
        while self.blocks.len() > 1 && self.blocks.last().is_some_and(|b| b.live_count == 0) {
            self.blocks.pop();
        }
        true
    }

    pub fn validate(&self) -> bool {
        let block_sum: usize = self.blocks.iter().map(|b| b.live_count).sum();
        block_sum == self.live_ids.len() && (block_sum > 0 || self.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_pinning_and_leak_formatting() {
        assert_eq!(pin_pool_sizes(16, 16, 1024, 65536), (1024, 1024));
        assert_eq!(pin_pool_sizes(100_000, 2048, 1024, 65536), (65536, 2048));
        assert_eq!(format_leak_report(&[]), None);
        assert_eq!(
            format_leak_report(&[42]).as_deref(),
            Some("Leaked 1 IDs (in no particular order): 42\n")
        );
        let many: Vec<i32> = (1..=15).collect();
        let msg = format_leak_report(&many).unwrap();
        assert!(msg.starts_with("Leaked 15 IDs (in no particular order): 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, ...\n"));
    }

    #[test]
    fn safe_memory_pool_lifecycle() {
        let mut pool = SafeMemoryPool::new(1024, 1024, 16);
        assert!(pool.is_empty());
        let a = pool.allocate(64);
        let b = pool.allocate(2048);
        assert!(pool.heap_size() >= 2048);
        assert!(pool.validate());
        pool.slice_mut(a)[0] = 0xAB;
        assert!(pool.release(b));
        assert_eq!(pool.heap_size(), 0);
        assert!(pool.release(a));
        assert!(pool.is_empty());
        assert!(pool.validate());
    }
}
