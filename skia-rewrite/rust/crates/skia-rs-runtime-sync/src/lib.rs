#![forbid(unsafe_code)]

//! Safe Rust runtime synchronization, threading, CPU feature detection, and timing
//! primitives for Skia (Phase 6A.2: `skia-rs-runtime-sync`).
//!
//! Covers:
//! - `SkSpinlock` (`spinlock`)
//! - `SkSemaphore` (`semaphore`)
//! - `SkSharedMutex` (`shared_mutex`)
//! - `SkThreadID` (`thread_id`)
//! - `SkTime` (`time`)
//! - `SkCpu` (`cpu`)
//! - `SkExecutor` / `SkExecutors` (`executor`)
//! - `SkTaskGroup` (`task_group`)
//! - `SkIDChangeListener` (`id_change_listener`)
//! - `SkSharedState` (`shared_state`)

pub mod cpu;
pub mod executor;
pub mod id_change_listener;
pub mod semaphore;
pub mod shared_mutex;
pub mod shared_state;
pub mod spinlock;
pub mod task_group;
pub mod thread_id;
pub mod time;
