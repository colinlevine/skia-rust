//! Lottie blend-mode mapping (`modules/skottie/src/BlendModes.cpp`).

/// SkBlendMode discriminant constants matching `include/core/SkBlendMode.h`.
pub mod sk_blend_mode {
    pub const CLEAR: u32 = 0;
    pub const SRC: u32 = 1;
    pub const DST: u32 = 2;
    pub const SRC_OVER: u32 = 3;
    pub const DST_OVER: u32 = 4;
    pub const SRC_IN: u32 = 5;
    pub const DST_IN: u32 = 6;
    pub const SRC_OUT: u32 = 7;
    pub const DST_OUT: u32 = 8;
    pub const SRC_ATOP: u32 = 9;
    pub const DST_ATOP: u32 = 10;
    pub const XOR: u32 = 11;
    pub const PLUS: u32 = 12;
    pub const MODULATE: u32 = 13;
    pub const SCREEN: u32 = 14;
    pub const OVERLAY: u32 = 15;
    pub const DARKEN: u32 = 16;
    pub const LIGHTEN: u32 = 17;
    pub const COLOR_DODGE: u32 = 18;
    pub const COLOR_BURN: u32 = 19;
    pub const HARD_LIGHT: u32 = 20;
    pub const SOFT_LIGHT: u32 = 21;
    pub const DIFFERENCE: u32 = 22;
    pub const EXCLUSION: u32 = 23;
    pub const MULTIPLY: u32 = 24;
    pub const HUE: u32 = 25;
    pub const SATURATION: u32 = 26;
    pub const COLOR: u32 = 27;
    pub const LUMINOSITY: u32 = 28;
}

/// Custom Lottie blend mode ID for HardMix (`bm == 17`).
pub const LOTTIE_BLEND_HARD_MIX: usize = 17;

/// Exact SkSL shader source for Lottie HardMix custom blender.
pub const HARD_MIX_SKSL: &str = concat!(
    "half4 main(half4 src, half4 dst) {",
    "src.rgb = unpremul(src).rgb + unpremul(dst).rgb;",
    "src.rgb = min(floor(src.rgb), 1) * src.a;",
    "return src + (1 - src.a)*dst;",
    "}"
);

/// Standard Lottie blend mode map (`bm` in `0..=16`).
const BLEND_MODE_MAP: [u32; 17] = [
    sk_blend_mode::SRC_OVER,    // 0: 'normal'
    sk_blend_mode::MULTIPLY,    // 1: 'multiply'
    sk_blend_mode::SCREEN,      // 2: 'screen'
    sk_blend_mode::OVERLAY,     // 3: 'overlay'
    sk_blend_mode::DARKEN,      // 4: 'darken'
    sk_blend_mode::LIGHTEN,     // 5: 'lighten'
    sk_blend_mode::COLOR_DODGE, // 6: 'color-dodge'
    sk_blend_mode::COLOR_BURN,  // 7: 'color-burn'
    sk_blend_mode::HARD_LIGHT,  // 8: 'hard-light'
    sk_blend_mode::SOFT_LIGHT,  // 9: 'soft-light'
    sk_blend_mode::DIFFERENCE,  // 10: 'difference'
    sk_blend_mode::EXCLUSION,   // 11: 'exclusion'
    sk_blend_mode::HUE,         // 12: 'hue'
    sk_blend_mode::SATURATION,  // 13: 'saturation'
    sk_blend_mode::COLOR,       // 14: 'color'
    sk_blend_mode::LUMINOSITY,  // 15: 'luminosity'
    sk_blend_mode::PLUS,        // 16: 'add'
];

/// Resolution result for a Lottie `"bm"` blend mode integer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlendModeKind {
    /// Mode 0 (`normal` / trivial `src-over`): no blender effect needed.
    Normal,
    /// Expressible directly via `SkBlender::Mode(SkBlendMode)`.
    Standard(u32),
    /// Mode 17 (`hard-mix`): custom runtime blender.
    HardMix,
    /// Unsupported mode index: caller should log a warning and skip blending.
    Unsupported,
}

/// Resolves a Lottie `"bm"` value to a `BlendModeKind`.
#[inline]
pub fn resolve_blend_mode(mode: usize) -> BlendModeKind {
    if mode == 0 {
        return BlendModeKind::Normal;
    }
    if mode < BLEND_MODE_MAP.len() {
        return BlendModeKind::Standard(BLEND_MODE_MAP[mode]);
    }
    if mode == LOTTIE_BLEND_HARD_MIX {
        return BlendModeKind::HardMix;
    }
    BlendModeKind::Unsupported
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_mode_mapping() {
        assert_eq!(resolve_blend_mode(0), BlendModeKind::Normal);
        assert_eq!(
            resolve_blend_mode(1),
            BlendModeKind::Standard(sk_blend_mode::MULTIPLY)
        );
        assert_eq!(
            resolve_blend_mode(2),
            BlendModeKind::Standard(sk_blend_mode::SCREEN)
        );
        assert_eq!(
            resolve_blend_mode(15),
            BlendModeKind::Standard(sk_blend_mode::LUMINOSITY)
        );
        assert_eq!(
            resolve_blend_mode(16),
            BlendModeKind::Standard(sk_blend_mode::PLUS)
        );
        assert_eq!(resolve_blend_mode(17), BlendModeKind::HardMix);
        assert_eq!(resolve_blend_mode(18), BlendModeKind::Unsupported);
        assert_eq!(resolve_blend_mode(999), BlendModeKind::Unsupported);
    }
}
