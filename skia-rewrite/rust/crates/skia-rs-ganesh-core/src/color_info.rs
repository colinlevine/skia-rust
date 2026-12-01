//! Safe Rust port of `src/gpu/ganesh/GrColorInfo.cpp` and `src/gpu/ganesh/GrImageInfo.cpp`.

use crate::types::GrColorType;

/// Matches `SkAlphaType` in `include/core/SkAlphaType.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AlphaType {
    Unknown = 0,
    Opaque = 1,
    Premul = 2,
    Unpremul = 3,
}

impl AlphaType {
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Unknown),
            1 => Some(Self::Opaque),
            2 => Some(Self::Premul),
            3 => Some(Self::Unpremul),
            _ => None,
        }
    }
}

/// Pure metadata representation of `GrColorInfo`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ColorInfoMeta {
    pub color_type: GrColorType,
    pub alpha_type: AlphaType,
}

impl Default for ColorInfoMeta {
    fn default() -> Self {
        Self {
            color_type: GrColorType::Unknown,
            alpha_type: AlphaType::Unknown,
        }
    }
}

impl ColorInfoMeta {
    pub const fn new(color_type: GrColorType, alpha_type: AlphaType) -> Self {
        Self { color_type, alpha_type }
    }

    pub const fn is_valid(&self) -> bool {
        !matches!(self.color_type, GrColorType::Unknown)
            && !matches!(self.alpha_type, AlphaType::Unknown)
    }

    pub const fn is_alpha_only(&self) -> bool {
        self.color_type.is_alpha_only()
    }

    pub const fn make_color_type(&self, ct: GrColorType) -> Self {
        Self { color_type: ct, alpha_type: self.alpha_type }
    }

    pub const fn equals(&self, other: &Self, color_spaces_equal: bool) -> bool {
        (self.color_type as u32 == other.color_type as u32)
            && (self.alpha_type as i32 == other.alpha_type as i32)
            && color_spaces_equal
    }

    pub const fn is_linearly_blended(has_color_space: bool, gamma_is_linear: bool) -> bool {
        has_color_space && gamma_is_linear
    }
}

/// Pure metadata representation of `GrImageInfo`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageInfoMeta {
    pub color_info: ColorInfoMeta,
    pub width: i32,
    pub height: i32,
}

impl ImageInfoMeta {
    pub const fn new(color_info: ColorInfoMeta, width: i32, height: i32) -> Self {
        Self { color_info, width, height }
    }

    pub const fn bpp(&self) -> usize {
        self.color_info.color_type.bytes_per_pixel()
    }

    pub const fn min_row_bytes(&self) -> usize {
        if self.width <= 0 {
            0
        } else {
            self.bpp() * (self.width as usize)
        }
    }

    pub const fn is_valid(&self) -> bool {
        self.color_info.is_valid() && self.width > 0 && self.height > 0
    }

    pub const fn make_color_type(&self, ct: GrColorType) -> Self {
        Self {
            color_info: self.color_info.make_color_type(ct),
            width: self.width,
            height: self.height,
        }
    }

    pub const fn make_alpha_type(&self, at: AlphaType) -> Self {
        Self {
            color_info: ColorInfoMeta::new(self.color_info.color_type, at),
            width: self.width,
            height: self.height,
        }
    }

    pub const fn make_wh(&self, width: i32, height: i32) -> Self {
        Self { color_info: self.color_info, width, height }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_and_image_info_meta() {
        let ci = ColorInfoMeta::new(GrColorType::Rgba8888, AlphaType::Premul);
        assert!(ci.is_valid());
        assert!(!ci.is_alpha_only());
        assert!(ci.equals(&ci, true));
        assert!(!ci.equals(&ci, false));
        assert!(ColorInfoMeta::is_linearly_blended(true, true));
        assert!(!ColorInfoMeta::is_linearly_blended(false, true));

        let ii = ImageInfoMeta::new(ci, 16, 8);
        assert!(ii.is_valid());
        assert_eq!(ii.bpp(), 4);
        assert_eq!(ii.min_row_bytes(), 64);
        assert_eq!(ii.make_wh(32, 4).min_row_bytes(), 128);
        assert_eq!(ii.make_color_type(GrColorType::Alpha8).bpp(), 1);
        assert!(!ii.make_wh(0, 8).is_valid());
    }
}
