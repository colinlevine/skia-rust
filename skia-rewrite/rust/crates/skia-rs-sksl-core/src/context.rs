//! Safe Rust implementation of `SkSL::Context` invariants (`src/sksl/SkSLContext.cpp`).

use crate::pool;

/// Validates the `SkSL::Context` constructor/destructor precondition (`!Pool::IsAttached()`).
#[inline]
pub fn validate_context_lifecycle() -> bool {
    !pool::is_attached()
}
