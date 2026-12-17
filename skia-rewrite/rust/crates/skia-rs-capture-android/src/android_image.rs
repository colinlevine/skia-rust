//! Safe Rust implementation for `src/image/SkImage_AndroidFactories.cpp`.
//!
//! Encodes the pixel copy policy for `SkImages::RasterFromBitmapNoCopy`.

/// Matches `SkCopyPixelsMode` in `src/image/SkImage_Raster.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyPixelsMode {
    IfMutable = 0,
    Always = 1,
    Never = 2,
}

/// Returns the copy mode used by `SkImages::RasterFromBitmapNoCopy`: always `CopyPixelsMode::Never`.
pub const fn raster_from_bitmap_no_copy_mode() -> CopyPixelsMode {
    CopyPixelsMode::Never
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_copy_policy_is_never() {
        assert_eq!(raster_from_bitmap_no_copy_mode(), CopyPixelsMode::Never);
        assert_eq!(raster_from_bitmap_no_copy_mode() as i32, 2);
    }
}
