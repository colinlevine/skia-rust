//! Safe Rust port of `src/gpu/ganesh/ops/DashLinePathRenderer.cpp`.

use crate::types::{AaType, CanDrawPath};

/// Matches `DashOp::AAMode` (`src/gpu/ganesh/ops/DashOp.h`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum DashAaMode {
    None = 0,
    Coverage = 1,
    CoverageWithMsaa = 2,
}

/// Matches `DashLinePathRenderer::onCanDrawPath`.
#[inline]
pub const fn can_draw_path(
    is_dashed: bool,
    is_line: bool,
    can_draw_dash_line: bool,
) -> CanDrawPath {
    if is_dashed && is_line && can_draw_dash_line {
        CanDrawPath::Yes
    } else {
        CanDrawPath::No
    }
}

/// Matches `DashLinePathRenderer::onDrawPath` AA mode mapping.
#[inline]
pub const fn aa_type_to_dash_aa_mode(aa_type: AaType) -> DashAaMode {
    match aa_type {
        AaType::None => DashAaMode::None,
        AaType::Msaa => DashAaMode::CoverageWithMsaa,
        AaType::Coverage => DashAaMode::Coverage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dash_line_pr() {
        assert_eq!(can_draw_path(true, true, true), CanDrawPath::Yes);
        assert_eq!(can_draw_path(true, true, false), CanDrawPath::No);
        assert_eq!(can_draw_path(false, true, true), CanDrawPath::No);
        assert_eq!(aa_type_to_dash_aa_mode(AaType::None), DashAaMode::None);
        assert_eq!(aa_type_to_dash_aa_mode(AaType::Coverage), DashAaMode::Coverage);
        assert_eq!(
            aa_type_to_dash_aa_mode(AaType::Msaa),
            DashAaMode::CoverageWithMsaa
        );
    }
}
