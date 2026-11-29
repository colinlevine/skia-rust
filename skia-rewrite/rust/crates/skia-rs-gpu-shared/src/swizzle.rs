//! Safe Rust port of `src/gpu/Swizzle.cpp` and `src/gpu/Swizzle.h`.

/// Packed 16-bit RGBA channel swizzle matching `skgpu::Swizzle`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Swizzle {
    key: u16,
}

/// Raster pipeline stage plan for `Swizzle::apply(SkRasterPipeline*)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SwizzlePipelineAction {
    None,
    SwapRB,
    AlphaToGray,
    ForceOpaque,
    SwapRBThenForceOpaque,
    AlphaToRed,
    /// Generic 4-channel swizzle packing the 4 ASCII characters into a `u32` context.
    Generic(u32),
}

impl Default for Swizzle {
    #[inline]
    fn default() -> Self {
        Self::RGBA()
    }
}

impl Swizzle {
    #[inline]
    pub const fn from_key(key: u16) -> Self {
        Self { key }
    }

    #[inline]
    pub const fn as_key(self) -> u16 {
        self.key
    }

    #[inline]
    pub const fn c_to_i(c: u8) -> u16 {
        match c {
            b'r' => 0,
            b'g' => 1,
            b'b' => 2,
            b'a' => 3,
            b'0' => 4,
            b'1' => 5,
            _ => 0,
        }
    }

    #[inline]
    pub const fn i_to_c(idx: u16) -> u8 {
        match idx {
            0 => b'r',
            1 => b'g',
            2 => b'b',
            3 => b'a',
            4 => b'0',
            5 => b'1',
            _ => b'r',
        }
    }

    #[inline]
    pub const fn from_chars(r: u8, g: u8, b: u8, a: u8) -> Self {
        let key = (Self::c_to_i(r) << 0)
            | (Self::c_to_i(g) << 4)
            | (Self::c_to_i(b) << 8)
            | (Self::c_to_i(a) << 12);
        Self { key }
    }

    #[inline]
    pub const fn from_bytes(c: [u8; 4]) -> Self {
        Self::from_chars(c[0], c[1], c[2], c[3])
    }

    #[allow(non_snake_case)]
    #[inline]
    pub const fn RGBA() -> Self {
        Self { key: 0x3210 }
    }

    #[allow(non_snake_case)]
    #[inline]
    pub const fn BGRA() -> Self {
        Self::from_bytes(*b"bgra")
    }

    #[allow(non_snake_case)]
    #[inline]
    pub const fn RRRA() -> Self {
        Self::from_bytes(*b"rrra")
    }

    #[allow(non_snake_case)]
    #[inline]
    pub const fn RGB1() -> Self {
        Self::from_bytes(*b"rgb1")
    }

    #[inline]
    pub const fn is_non_identity(self) -> bool {
        self.key != 0x3210
    }

    #[inline]
    pub const fn channel_index(self, i: usize) -> u16 {
        debug_assert!(i < 4);
        (self.key >> (4 * i)) & 0xf
    }

    #[inline]
    pub const fn channel_char(self, i: usize) -> u8 {
        Self::i_to_c(self.channel_index(i))
    }

    #[inline]
    pub const fn select_channel_in_r(self, i: usize) -> Self {
        let c0 = Self::c_to_i(b'0');
        Self {
            key: self.channel_index(i) | (c0 << 4) | (c0 << 8) | (c0 << 12),
        }
    }

    pub const fn concat(a: Self, b: Self) -> Self {
        let mut key = 0u16;
        let mut i = 0u32;
        while i < 4 {
            let mut idx = (b.key >> (4 * i)) & 0xf;
            if idx != Self::c_to_i(b'0') && idx != Self::c_to_i(b'1') {
                idx = (a.key >> (4 * idx)) & 0xf;
            }
            key |= idx << (4 * i);
            i += 1;
        }
        Self { key }
    }

    pub const fn invert(self) -> Self {
        let mut key = Self::from_bytes(*b"0001").key;
        let mut mask = 0u16;
        let mut i = 0u16;
        while i < 4 {
            let idx = (self.key >> (4 * i)) & 0xf;
            if idx <= 3 {
                let channel_mask = (0xfu16 << (4 * idx)) & !mask;
                key = (key & !channel_mask) | ((i << (4 * idx)) & channel_mask);
                mask |= 0xfu16 << (4 * idx);
            } else {
                let channel_mask = (0xfu16 << (4 * i)) & !mask;
                key = (key & !channel_mask) | ((idx << (4 * i)) & channel_mask);
            }
            i += 1;
        }
        Self { key }
    }

    #[inline]
    const fn component_index_to_float(color: [f32; 4], idx: u16) -> f32 {
        match idx {
            0 => color[0],
            1 => color[1],
            2 => color[2],
            3 => color[3],
            4 => 0.0,
            5 => 1.0,
            _ => 0.0,
        }
    }

    pub const fn apply_to(self, color: [f32; 4]) -> [f32; 4] {
        [
            Self::component_index_to_float(color, (self.key >> 0) & 0xf),
            Self::component_index_to_float(color, (self.key >> 4) & 0xf),
            Self::component_index_to_float(color, (self.key >> 8) & 0xf),
            Self::component_index_to_float(color, (self.key >> 12) & 0xf),
        ]
    }

    /// Exact port of `skgpu::Swizzle::asString()` as NUL-terminated 5-byte array.
    pub const fn as_string_bytes(self) -> [u8; 5] {
        [
            Self::i_to_c((self.key >> 0) & 0xf),
            Self::i_to_c((self.key >> 4) & 0xf),
            Self::i_to_c((self.key >> 8) & 0xf),
            Self::i_to_c((self.key >> 12) & 0xf),
            0,
        ]
    }

    pub fn as_string(self) -> String {
        let b = self.as_string_bytes();
        String::from_utf8_lossy(&b[..4]).into_owned()
    }

    /// Exact port of `skgpu::Swizzle::apply(SkRasterPipeline*)` stage selection.
    pub const fn pipeline_action(self) -> SwizzlePipelineAction {
        const KEY_RGBA: u16 = Swizzle::from_bytes(*b"rgba").as_key();
        const KEY_BGRA: u16 = Swizzle::from_bytes(*b"bgra").as_key();
        const KEY_AAA1: u16 = Swizzle::from_bytes(*b"aaa1").as_key();
        const KEY_RGB1: u16 = Swizzle::from_bytes(*b"rgb1").as_key();
        const KEY_BGR1: u16 = Swizzle::from_bytes(*b"bgr1").as_key();
        const KEY_A001: u16 = Swizzle::from_bytes(*b"a001").as_key();

        match self.key {
            KEY_RGBA => SwizzlePipelineAction::None,
            KEY_BGRA => SwizzlePipelineAction::SwapRB,
            KEY_AAA1 => SwizzlePipelineAction::AlphaToGray,
            KEY_RGB1 => SwizzlePipelineAction::ForceOpaque,
            KEY_BGR1 => SwizzlePipelineAction::SwapRBThenForceOpaque,
            KEY_A001 => SwizzlePipelineAction::AlphaToRed,
            _ => {
                let c0 = Self::i_to_c((self.key >> 0) & 0xf) as u32;
                let c1 = Self::i_to_c((self.key >> 4) & 0xf) as u32;
                let c2 = Self::i_to_c((self.key >> 8) & 0xf) as u32;
                let c3 = Self::i_to_c((self.key >> 12) & 0xf) as u32;
                SwizzlePipelineAction::Generic(c0 | (c1 << 8) | (c2 << 16) | (c3 << 24))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swizzle_ops_and_pipeline_actions() {
        assert_eq!(Swizzle::RGBA().as_string(), "rgba");
        assert_eq!(Swizzle::BGRA().as_string(), "bgra");
        assert_eq!(Swizzle::BGRA().pipeline_action(), SwizzlePipelineAction::SwapRB);
        assert_eq!(Swizzle::RGBA().pipeline_action(), SwizzlePipelineAction::None);
        assert_eq!(
            Swizzle::from_bytes(*b"bgr1").pipeline_action(),
            SwizzlePipelineAction::SwapRBThenForceOpaque
        );
        assert_eq!(
            Swizzle::from_bytes(*b"000r").pipeline_action(),
            SwizzlePipelineAction::Generic(
                (b'0' as u32) | ((b'0' as u32) << 8) | ((b'0' as u32) << 16) | ((b'r' as u32) << 24)
            )
        );

        let a = Swizzle::BGRA();
        let b = Swizzle::RGB1();
        assert_eq!(Swizzle::concat(a, b).as_string(), "bgr1");
        assert_eq!(Swizzle::BGRA().invert(), Swizzle::BGRA());
        assert_eq!(
            Swizzle::from_bytes(*b"gba1").apply_to([0.1, 0.2, 0.3, 0.4]),
            [0.2, 0.3, 0.4, 1.0]
        );
    }
}
