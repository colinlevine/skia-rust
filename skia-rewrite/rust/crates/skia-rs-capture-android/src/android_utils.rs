//! Safe Rust implementation for `src/android/SkAndroidFrameworkUtils.cpp`.
//!
//! Covers:
//! - SafetyNet log event tag constant (`0x534e4554`, `"SNET"`).
//! - Legacy linear gradient flag conversion (`gSkGradientShader_Legacy_PremulFlag = 1`).
//! - `ShaderAsALinearGradient` gradient-type check and info conversion.

/// Android SafetyNet log event tag (`0x534e4554` = `'S' 'N' 'E' 'T'`).
pub const SAFETY_NET_LOG_TAG: u32 = 0x534e_4554;

/// Legacy `SkGradientShader::Flags` premultiplied-interpolation bit (`1`).
pub const LEGACY_GRADIENT_PREMUL_FLAG: u32 = 1;

/// Matches `SkShaderBase::GradientType` discriminant for linear gradient check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShaderGradientKind {
    None = 0,
    Linear = 1,
    Radial = 2,
    Sweep = 3,
    Conical = 4,
}

impl ShaderGradientKind {
    pub const fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Self::Linear,
            2 => Self::Radial,
            3 => Self::Sweep,
            4 => Self::Conical,
            _ => Self::None,
        }
    }
}

/// Evaluates `SkAndroidFrameworkUtils::ShaderAsALinearGradient` result & legacy flags.
///
/// Returns `Some(legacy_flags)` if `kind == ShaderGradientKind::Linear`, or `None` otherwise.
pub const fn linear_gradient_legacy_flags(
    kind: ShaderGradientKind,
    premul_interp: bool,
) -> Option<u32> {
    match kind {
        ShaderGradientKind::Linear => Some(if premul_interp {
            LEGACY_GRADIENT_PREMUL_FLAG
        } else {
            0
        }),
        _ => None,
    }
}

/// Unrolls a chain of wrapped canvas nodes until `step` returns `None`,
/// matching `SkAndroidFrameworkUtils::getBaseWrappedCanvas`.
pub fn unwrap_canvas_chain<T: Copy, F>(start: T, mut step: F) -> T
where
    F: FnMut(T) -> Option<T>,
{
    let mut current = start;
    while let Some(next) = step(current) {
        current = next;
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safetynet_tag_is_snet() {
        assert_eq!(SAFETY_NET_LOG_TAG, 0x534e_4554);
        assert_eq!(&SAFETY_NET_LOG_TAG.to_be_bytes(), b"SNET");
    }

    #[test]
    fn linear_gradient_flags_match_skia() {
        assert_eq!(
            linear_gradient_legacy_flags(ShaderGradientKind::Linear, false),
            Some(0)
        );
        assert_eq!(
            linear_gradient_legacy_flags(ShaderGradientKind::Linear, true),
            Some(1)
        );
        for non_linear in [
            ShaderGradientKind::None,
            ShaderGradientKind::Radial,
            ShaderGradientKind::Sweep,
            ShaderGradientKind::Conical,
        ] {
            assert_eq!(linear_gradient_legacy_flags(non_linear, true), None);
            assert_eq!(linear_gradient_legacy_flags(non_linear, false), None);
        }
    }

    #[test]
    fn unwrap_canvas_chain_stops_at_base() {
        // Chain: 3 -> 2 -> 1 -> 0 (base)
        let base = unwrap_canvas_chain(3usize, |id| if id > 0 { Some(id - 1) } else { None });
        assert_eq!(base, 0);

        // Already base
        let single = unwrap_canvas_chain(42usize, |_| None);
        assert_eq!(single, 42);
    }
}
