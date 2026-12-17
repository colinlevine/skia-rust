//! Shared cache budget configuration matching `src/core/SkSharedState.cpp`
//! and `include/core/SkContextOptions.h`.

/// Historical default value for `SkContextOptions::fTypefaceCacheCountLimit`.
pub const DEFAULT_TYPEFACE_CACHE_COUNT_LIMIT: i32 = 1024;
/// Default value for `SkContextOptions::fResourceCacheTotalByteLimit` (32 MiB).
pub const DEFAULT_RESOURCE_CACHE_TOTAL_BYTE_LIMIT: usize = 32 * 1024 * 1024;
/// Default value for `SkContextOptions::fResourceCacheSingleAllocationByteLimit`.
pub const DEFAULT_RESOURCE_CACHE_SINGLE_ALLOCATION_BYTE_LIMIT: usize = 0;
/// Default value for `SkContextOptions::fFontCacheCountLimit`.
pub const DEFAULT_FONT_CACHE_COUNT_LIMIT: i32 = 2048;
/// Default value for `SkContextOptions::fFontCacheLimit` (2 MiB).
pub const DEFAULT_FONT_CACHE_LIMIT: usize = 2 * 1024 * 1024;

/// Configuration limits extracted from `SkContextOptions` when constructing `SkSharedState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedStateConfig {
    pub typeface_cache_count_limit: i32,
    pub font_cache_count_limit: i32,
    pub font_cache_limit: usize,
    pub resource_cache_total_byte_limit: usize,
    pub resource_cache_single_allocation_byte_limit: usize,
}

impl Default for SharedStateConfig {
    fn default() -> Self {
        Self {
            typeface_cache_count_limit: DEFAULT_TYPEFACE_CACHE_COUNT_LIMIT,
            font_cache_count_limit: DEFAULT_FONT_CACHE_COUNT_LIMIT,
            font_cache_limit: DEFAULT_FONT_CACHE_LIMIT,
            resource_cache_total_byte_limit: DEFAULT_RESOURCE_CACHE_TOTAL_BYTE_LIMIT,
            resource_cache_single_allocation_byte_limit:
                DEFAULT_RESOURCE_CACHE_SINGLE_ALLOCATION_BYTE_LIMIT,
        }
    }
}

impl SharedStateConfig {
    /// Normalizes a `SharedStateConfig` preserving Skia's exact semantics
    /// (all fields pass through unchanged; `0` single-allocation limit means uncapped).
    #[inline]
    pub const fn normalize(self) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_matches_skia_context_options() {
        let cfg = SharedStateConfig::default();
        assert_eq!(cfg.typeface_cache_count_limit, 1024);
        assert_eq!(cfg.font_cache_count_limit, 2048);
        assert_eq!(cfg.font_cache_limit, 2 * 1024 * 1024);
        assert_eq!(cfg.resource_cache_total_byte_limit, 32 * 1024 * 1024);
        assert_eq!(cfg.resource_cache_single_allocation_byte_limit, 0);
        assert_eq!(cfg.normalize(), cfg);
    }
}
