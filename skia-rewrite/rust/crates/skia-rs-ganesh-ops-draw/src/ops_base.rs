//! Safe Rust port of:
//! - `src/gpu/ganesh/ops/GrOp.cpp`
//! - `src/gpu/ganesh/ops/GrMeshDrawOp.cpp`
//! - `src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.cpp`
//! - `src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.cpp`
//! - `src/gpu/ganesh/ops/ClearOp.cpp`
//! - `src/gpu/ganesh/ops/DrawableOp.cpp`

use crate::{irect_contains_irect, MAX_NUM_AA_QUADS, MAX_NUM_NON_AA_QUADS, PMColor4f};
use skia_rs_ganesh_geom::quad::AAType;
use skia_rs_geometry::IRect;

/// Matches `GrOp::CombineResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum CombineResult {
    /// `this` absorbed `that`.
    Merged = 0,
    /// `this` and `that` can be chained together.
    MayChain = 1,
    /// `this` and `that` cannot be combined.
    CannotCombine = 2,
}

/// Matches `GrDrawOp::FixedFunctionFlags`.
pub const FIXED_FUNCTION_NONE: u32 = 0;
pub const FIXED_FUNCTION_USES_HWAA: u32 = 1 << 0;
pub const FIXED_FUNCTION_USES_STENCIL: u32 = 1 << 1;

/// Matches `GrPipeline::InputFlags` bits.
pub const PIPELINE_INPUT_NONE: u32 = 0;
pub const PIPELINE_INPUT_SNAP_VERTICES_TO_PIXEL_CENTERS: u32 = 1 << 0;
pub const PIPELINE_INPUT_WIREFRAME: u32 = 1 << 1;
pub const PIPELINE_INPUT_CONSERVATIVE_RASTER: u32 = 1 << 2;

/// Matches `GrAATypeIsHW(GrAAType)`.
#[inline]
pub fn aa_type_is_hw(aa: AAType) -> bool {
    matches!(aa, AAType::Msaa)
}

/// Matches `GrMeshDrawOp::CanUpgradeAAOnMerge(aa1, aa2)`.
#[inline]
pub fn can_upgrade_aa_on_merge(aa1: AAType, aa2: AAType) -> bool {
    (aa1 == AAType::None && aa2 == AAType::Coverage)
        || (aa1 == AAType::Coverage && aa2 == AAType::None)
}

/// Matches `GrMeshDrawOp::CombinedQuadCountWillOverflow`.
#[inline]
pub fn combined_quad_count_will_overflow(
    aa_type: AAType,
    will_be_upgraded_to_aa: bool,
    combined_quad_count: i32,
) -> bool {
    let will_be_aa = (aa_type == AAType::Coverage) || will_be_upgraded_to_aa;
    combined_quad_count > if will_be_aa { MAX_NUM_AA_QUADS } else { MAX_NUM_NON_AA_QUADS }
}

/// Matches `GrMeshDrawOp::PatternHelper::init` validation of vertex count overflow.
/// Returns `Some(vertex_count)` if valid, or `None` if overflow / invalid.
#[inline]
pub fn pattern_helper_validate_vertex_count(
    vertices_per_repetition: i32,
    repeat_count: i32,
) -> Option<i32> {
    if vertices_per_repetition <= 0 {
        return None;
    }
    if repeat_count < 0 || repeat_count > i32::MAX / vertices_per_repetition {
        return None;
    }
    Some(vertices_per_repetition * repeat_count)
}

/// Matches `GrSimpleMeshDrawOpHelper::fixedFunctionFlags()`.
#[inline]
pub fn simple_helper_fixed_function_flags(aa_type: AAType) -> u32 {
    if aa_type_is_hw(aa_type) {
        FIXED_FUNCTION_USES_HWAA
    } else {
        FIXED_FUNCTION_NONE
    }
}

/// Matches `GrSimpleMeshDrawOpHelperWithStencil::fixedFunctionFlags()`.
#[inline]
pub fn simple_helper_with_stencil_fixed_function_flags(
    aa_type: AAType,
    has_stencil: bool,
) -> u32 {
    let mut flags = simple_helper_fixed_function_flags(aa_type);
    if has_stencil {
        flags |= FIXED_FUNCTION_USES_STENCIL;
    }
    flags
}

/// Matches `GrSimpleMeshDrawOpHelper::isCompatible()` non-processor checks.
#[inline]
pub fn simple_helper_is_compatible(
    has_procs_a: bool,
    has_procs_b: bool,
    procs_equal: bool,
    pipeline_flags_a: u32,
    pipeline_flags_b: u32,
    aa_type_a: AAType,
    aa_type_b: AAType,
    ignore_aa_type: bool,
) -> bool {
    if has_procs_a != has_procs_b {
        return false;
    }
    if has_procs_a && !procs_equal {
        return false;
    }
    pipeline_flags_a == pipeline_flags_b && (ignore_aa_type || aa_type_a == aa_type_b)
}

/// Matches `GrSimpleMeshDrawOpHelper::finalizeProcessors` wideColor check.
#[inline]
pub fn color_needs_wide(color: PMColor4f) -> bool {
    !color.fits_in_bytes()
}

/// Matches `dump_pipeline_flags` + AA type section of `GrSimpleMeshDrawOpHelper::dumpInfo()`.
pub fn dump_simple_helper_info(
    processor_dump: &str,
    aa_type: AAType,
    pipeline_flags: u32,
) -> String {
    let mut out = String::from(processor_dump);
    out.push_str("AA Type: ");
    match aa_type {
        AAType::None => out.push_str(" none\n"),
        AAType::Coverage => out.push_str(" coverage\n"),
        AAType::Msaa => out.push_str(" msaa\n"),
    }
    if pipeline_flags != PIPELINE_INPUT_NONE {
        if (pipeline_flags & PIPELINE_INPUT_SNAP_VERTICES_TO_PIXEL_CENTERS) != 0 {
            out.push_str("Snap vertices to pixel center.\n");
        }
        if (pipeline_flags & PIPELINE_INPUT_WIREFRAME) != 0 {
            out.push_str("Wireframe enabled.\n");
        }
        if (pipeline_flags & PIPELINE_INPUT_CONSERVATIVE_RASTER) != 0 {
            out.push_str("Conservative raster enabled.\n");
        }
    } else {
        out.push_str("No pipeline flags\n");
    }
    out
}

/// Matches `GrSimpleMeshDrawOpHelperWithStencil::dumpInfo()`.
pub fn dump_simple_helper_with_stencil_info(
    base_dump: &str,
    has_stencil_ptr: bool,
) -> String {
    let mut out = String::from(base_dump);
    out.push_str("Stencil settings: ");
    out.push_str(if has_stencil_ptr { "yes\n" } else { "no\n" });
    out
}

/// Matches `ClearOp::Buffer` bitmask.
pub const CLEAR_BUFFER_COLOR: u32 = 0b01;
pub const CLEAR_BUFFER_STENCIL_CLIP: u32 = 0b10;
pub const CLEAR_BUFFER_BOTH: u32 = 0b11;

/// Scissor state matching `GrScissorState` for `ClearOp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClearScissor {
    pub rect: IRect,
    pub enabled: bool,
}

impl ClearScissor {
    /// Matches `contains_scissor(a, b)` in `ClearOp.cpp`.
    #[inline]
    pub fn contains(self, other: Self) -> bool {
        !self.enabled || (other.enabled && irect_contains_irect(self.rect, other.rect))
    }
}

/// Complete state of a `ClearOp`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClearOpState {
    pub scissor: ClearScissor,
    pub color: [f32; 4],
    pub stencil_inside_mask: bool,
    pub buffer: u32,
}

impl ClearOpState {
    /// Matches `ClearOp::onCombineIfPossible(other)`.
    pub fn combine_if_possible(&mut self, other: &Self) -> CombineResult {
        if other.buffer == self.buffer {
            if other.scissor.contains(self.scissor) {
                self.scissor = other.scissor;
                self.color = other.color;
                self.stencil_inside_mask = other.stencil_inside_mask;
                return CombineResult::Merged;
            } else if other.color == self.color
                && other.stencil_inside_mask == self.stencil_inside_mask
                && self.scissor.contains(other.scissor)
            {
                return CombineResult::Merged;
            }
        } else if other.scissor == self.scissor {
            if (other.buffer & CLEAR_BUFFER_COLOR) != 0 {
                self.color = other.color;
            }
            if (other.buffer & CLEAR_BUFFER_STENCIL_CLIP) != 0 {
                self.stencil_inside_mask = other.stencil_inside_mask;
            }
            self.buffer = CLEAR_BUFFER_BOTH;
            return CombineResult::Merged;
        }
        CombineResult::CannotCombine
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_quad_overflow_limits() {
        assert!(!combined_quad_count_will_overflow(AAType::None, false, 4096));
        assert!(combined_quad_count_will_overflow(AAType::None, false, 4097));
        assert!(!combined_quad_count_will_overflow(AAType::Coverage, false, 512));
        assert!(combined_quad_count_will_overflow(AAType::Coverage, false, 513));
        assert!(combined_quad_count_will_overflow(AAType::None, true, 513));
    }

    #[test]
    fn test_pattern_helper_overflow() {
        assert_eq!(pattern_helper_validate_vertex_count(4, 10), Some(40));
        assert_eq!(pattern_helper_validate_vertex_count(4, -1), None);
        assert_eq!(pattern_helper_validate_vertex_count(4, i32::MAX / 4 + 1), None);
        assert_eq!(pattern_helper_validate_vertex_count(0, 10), None);
    }

    #[test]
    fn test_clear_op_combine_same_buffer_superset() {
        let mut a = ClearOpState {
            scissor: ClearScissor { rect: IRect::from_ltrb(10, 10, 50, 50), enabled: true },
            color: [1.0, 0.0, 0.0, 1.0],
            stencil_inside_mask: false,
            buffer: CLEAR_BUFFER_COLOR,
        };
        let b = ClearOpState {
            scissor: ClearScissor { rect: IRect::from_ltrb(0, 0, 100, 100), enabled: true },
            color: [0.0, 1.0, 0.0, 1.0],
            stencil_inside_mask: false,
            buffer: CLEAR_BUFFER_COLOR,
        };
        assert_eq!(a.combine_if_possible(&b), CombineResult::Merged);
        assert_eq!(a.color, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(a.scissor.rect, IRect::from_ltrb(0, 0, 100, 100));
    }

    #[test]
    fn test_clear_op_combine_same_buffer_subset_same_color() {
        let mut a = ClearOpState {
            scissor: ClearScissor { rect: IRect::from_ltrb(0, 0, 100, 100), enabled: false },
            color: [0.25, 0.5, 0.75, 1.0],
            stencil_inside_mask: false,
            buffer: CLEAR_BUFFER_COLOR,
        };
        let b = ClearOpState {
            scissor: ClearScissor { rect: IRect::from_ltrb(10, 10, 20, 20), enabled: true },
            color: [0.25, 0.5, 0.75, 1.0],
            stencil_inside_mask: false,
            buffer: CLEAR_BUFFER_COLOR,
        };
        assert_eq!(a.combine_if_possible(&b), CombineResult::Merged);
        assert!(!a.scissor.enabled);
    }

    #[test]
    fn test_clear_op_combine_color_and_stencil() {
        let sc = ClearScissor { rect: IRect::from_ltrb(0, 0, 64, 64), enabled: true };
        let mut a = ClearOpState {
            scissor: sc,
            color: [1.0, 0.5, 0.0, 1.0],
            stencil_inside_mask: false,
            buffer: CLEAR_BUFFER_COLOR,
        };
        let b = ClearOpState {
            scissor: sc,
            color: [0.0, 0.0, 0.0, 0.0],
            stencil_inside_mask: true,
            buffer: CLEAR_BUFFER_STENCIL_CLIP,
        };
        assert_eq!(a.combine_if_possible(&b), CombineResult::Merged);
        assert_eq!(a.buffer, CLEAR_BUFFER_BOTH);
        assert_eq!(a.color, [1.0, 0.5, 0.0, 1.0]);
        assert!(a.stencil_inside_mask);
    }

    #[test]
    fn test_dump_simple_helper() {
        let d = dump_simple_helper_info(
            "Procs\n",
            AAType::Coverage,
            PIPELINE_INPUT_SNAP_VERTICES_TO_PIXEL_CENTERS | PIPELINE_INPUT_WIREFRAME,
        );
        assert!(d.contains("AA Type:  coverage\n"));
        assert!(d.contains("Snap vertices to pixel center.\n"));
        assert!(d.contains("Wireframe enabled.\n"));
        let ds = dump_simple_helper_with_stencil_info(&d, true);
        assert!(ds.ends_with("Stencil settings: yes\n"));
    }
}
