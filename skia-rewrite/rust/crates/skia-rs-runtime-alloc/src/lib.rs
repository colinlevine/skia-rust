#![forbid(unsafe_code)]

//! Pure-Rust runtime allocation, container growth, arena/block/deque math,
//! binary string search, and hex utility helpers (Phase 6A.1).
//!
//! Covers the algorithmic core of:
//! - `src/ports/SkMemory_malloc.cpp`
//! - `src/core/SkMalloc.cpp`
//! - `src/core/SkContainers.cpp`
//! - `src/core/SkTDArray.cpp`
//! - `src/core/SkTSearch.cpp`
//! - `src/core/SkArenaAlloc.cpp`
//! - `src/core/SkBlockAllocator.cpp`
//! - `src/core/SkDeque.cpp`
//! - `src/core/SkUtils.cpp`

pub mod arena_alloc;
pub mod block_alloc;
pub mod containers;
pub mod deque;
pub mod malloc;
pub mod td_array;
pub mod tsearch;
pub mod utils;
