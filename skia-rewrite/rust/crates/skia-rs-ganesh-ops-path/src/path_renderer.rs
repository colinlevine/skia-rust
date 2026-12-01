//! Safe Rust port of `PathRenderer.cpp`, `PathRendererChain.cpp`, and `GrDrawOpTest.cpp`.

use crate::matrix_map_rect;
use crate::types::{
    CanDrawPath, DrawType, StencilSupport, GPU_PATH_RENDERER_AA_CONVEX,
    GPU_PATH_RENDERER_AA_HAIRLINE, GPU_PATH_RENDERER_AA_LINEARIZING, GPU_PATH_RENDERER_ATLAS,
    GPU_PATH_RENDERER_DASH_LINE, GPU_PATH_RENDERER_SMALL, GPU_PATH_RENDERER_TESSELLATION,
    GPU_PATH_RENDERER_TRIANGULATING,
};
use skia_rs_geometry::{ISize, Matrix, Rect};

/// Identifies a concrete path renderer in `PathRendererChain` construction order.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum ChainRendererKind {
    DashLine = 0,
    AAConvex = 1,
    AAHairline = 2,
    AALinearizing = 3,
    Atlas = 4,
    Small = 5,
    Triangulating = 6,
    Tessellation = 7,
    Default = 8,
}

/// Matches `PathRenderer::GetPathDevBounds`.
/// Inverse-filled paths return `[0, 0, dev_size.width, dev_size.height]`; otherwise transforms
/// `path_bounds` by `matrix`.
pub fn get_path_dev_bounds(
    path_bounds: Rect,
    is_inverse_fill: bool,
    dev_size: ISize,
    matrix: &Matrix,
) -> Rect {
    if is_inverse_fill {
        return Rect::from_ltrb(0.0, 0.0, dev_size.width as f32, dev_size.height as f32);
    }
    matrix_map_rect(matrix, path_bounds)
}

/// Determines the ordered list of path renderers enabled for `PathRendererChain` constructor.
/// Matches `PathRendererChain::PathRendererChain(GrRecordingContext*, const Options&)`.
pub fn build_chain_order(
    gpu_path_renderers_mask: u32,
    atlas_supported: bool,
    tessellation_supported: bool,
    optimize_size: bool,
) -> Vec<ChainRendererKind> {
    let mut chain = Vec::with_capacity(9);
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_DASH_LINE) != 0 {
        chain.push(ChainRendererKind::DashLine);
    }
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_AA_CONVEX) != 0 {
        chain.push(ChainRendererKind::AAConvex);
    }
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_AA_HAIRLINE) != 0 {
        chain.push(ChainRendererKind::AAHairline);
    }
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_AA_LINEARIZING) != 0 {
        chain.push(ChainRendererKind::AALinearizing);
    }
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_ATLAS) != 0 && atlas_supported {
        chain.push(ChainRendererKind::Atlas);
    }
    if !optimize_size {
        if (gpu_path_renderers_mask & GPU_PATH_RENDERER_SMALL) != 0 {
            chain.push(ChainRendererKind::Small);
        }
        if (gpu_path_renderers_mask & GPU_PATH_RENDERER_TRIANGULATING) != 0 {
            chain.push(ChainRendererKind::Triangulating);
        }
    }
    if (gpu_path_renderers_mask & GPU_PATH_RENDERER_TESSELLATION) != 0 && tessellation_supported {
        chain.push(ChainRendererKind::Tessellation);
    }
    // We always include the default path renderer (as well as SW), so we can draw any path.
    chain.push(ChainRendererKind::Default);
    chain
}

/// Returns the minimum required `StencilSupport` for a given `PathRendererChain::DrawType`.
#[inline]
pub const fn min_stencil_support(draw_type: DrawType) -> StencilSupport {
    match draw_type {
        DrawType::Stencil => StencilSupport::StencilOnly,
        DrawType::StencilAndColor => StencilSupport::NoRestriction,
        DrawType::Color => StencilSupport::NoSupport,
    }
}

/// Selection state machine for `PathRendererChain::getPathRenderer`.
/// Allows evaluating candidates lazily in exact chain order without over-evaluating `canDrawPath`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ChainSelectionState {
    pub min_stencil: StencilSupport,
    pub best_index: Option<usize>,
    pub best_stencil_support: StencilSupport,
    pub rejected_early: bool,
}

impl ChainSelectionState {
    /// Initializes selection state. Sets `rejected_early = true` when stenciling is requested
    /// on a non-simple-fill shape (matching `PathRendererChain::getPathRenderer`).
    #[inline]
    pub const fn new(draw_type: DrawType, is_simple_fill: bool) -> Self {
        let min_stencil = min_stencil_support(draw_type);
        let rejected_early =
            !matches!(min_stencil, StencilSupport::NoSupport) && !is_simple_fill;
        Self {
            min_stencil,
            best_index: None,
            best_stencil_support: StencilSupport::NoSupport,
            rejected_early,
        }
    }

    #[inline]
    pub const fn needs_stencil_check(&self) -> bool {
        !matches!(self.min_stencil, StencilSupport::NoSupport)
    }

    /// Returns `true` if `support` meets `min_stencil`.
    #[inline]
    pub fn accepts_stencil_support(&self, support: StencilSupport) -> bool {
        support >= self.min_stencil
    }

    /// Considers candidate `index` with its `can_draw` result and `support`.
    /// Returns `true` if selection is complete (`CanDrawPath::Yes`) and iteration should stop.
    pub fn consider_candidate(
        &mut self,
        index: usize,
        can_draw: CanDrawPath,
        support: StencilSupport,
    ) -> bool {
        match can_draw {
            CanDrawPath::No => false,
            CanDrawPath::AsBackup => {
                if self.best_index.is_some() {
                    return false;
                }
                self.best_index = Some(index);
                self.best_stencil_support = support;
                false
            }
            CanDrawPath::Yes => {
                self.best_index = Some(index);
                self.best_stencil_support = support;
                true
            }
        }
    }
}

/// Evaluates a full slice of precomputed `(StencilSupport, CanDrawPath)` candidates.
pub fn select_path_renderer(
    candidates: &[(StencilSupport, CanDrawPath)],
    draw_type: DrawType,
    is_simple_fill: bool,
) -> Option<(usize, StencilSupport)> {
    let mut state = ChainSelectionState::new(draw_type, is_simple_fill);
    if state.rejected_early {
        return None;
    }
    for (idx, &(support, can_draw)) in candidates.iter().enumerate() {
        let effective_support = if state.needs_stencil_check() {
            if !state.accepts_stencil_support(support) {
                continue;
            }
            support
        } else {
            StencilSupport::NoSupport
        };
        if state.consider_candidate(idx, can_draw, effective_support) {
            break;
        }
    }
    state
        .best_index
        .map(|i| (i, state.best_stencil_support))
}

/// Matches `GrGetRandomStencil` (`src/gpu/ganesh/GrDrawOpTest.cpp`).
/// Index mapping: `0 => kUnused`, `1 => kReads`, `2 => kWrites`, `3 => kReadsAndWrites`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum RandomStencilKind {
    Unused = 0,
    Reads = 1,
    Writes = 2,
    ReadsAndWrites = 3,
}

/// Selects a random stencil setting kind using a random value in `[0, 4)` when stencil buffers are
/// not avoided.
#[inline]
pub const fn select_random_stencil(
    avoid_stencil_buffers: bool,
    random_index_0_to_3: u32,
) -> RandomStencilKind {
    if avoid_stencil_buffers {
        return RandomStencilKind::Unused;
    }
    match random_index_0_to_3 % 4 {
        1 => RandomStencilKind::Reads,
        2 => RandomStencilKind::Writes,
        3 => RandomStencilKind::ReadsAndWrites,
        _ => RandomStencilKind::Unused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_get_path_dev_bounds() {
        let pb = Rect::from_ltrb(10.0, 20.0, 30.0, 40.0);
        let mut m = Matrix::identity();
        m.set_scale(2.0, 3.0);
        let r = get_path_dev_bounds(
            pb,
            false,
            ISize { width: 100, height: 200 },
            &m,
        );
        assert_eq!(r, Rect::from_ltrb(20.0, 60.0, 60.0, 120.0));

        let inv = get_path_dev_bounds(
            pb,
            true,
            ISize { width: 100, height: 200 },
            &m,
        );
        assert_eq!(inv, Rect::from_ltrb(0.0, 0.0, 100.0, 200.0));
    }

    #[test]
    fn test_build_chain_order() {
        let all = GPU_PATH_RENDERER_DASH_LINE
            | GPU_PATH_RENDERER_AA_CONVEX
            | GPU_PATH_RENDERER_AA_HAIRLINE
            | GPU_PATH_RENDERER_AA_LINEARIZING
            | GPU_PATH_RENDERER_ATLAS
            | GPU_PATH_RENDERER_SMALL
            | GPU_PATH_RENDERER_TRIANGULATING
            | GPU_PATH_RENDERER_TESSELLATION;
        let order = build_chain_order(all, true, true, false);
        assert_eq!(
            order,
            vec![
                ChainRendererKind::DashLine,
                ChainRendererKind::AAConvex,
                ChainRendererKind::AAHairline,
                ChainRendererKind::AALinearizing,
                ChainRendererKind::Atlas,
                ChainRendererKind::Small,
                ChainRendererKind::Triangulating,
                ChainRendererKind::Tessellation,
                ChainRendererKind::Default,
            ]
        );
        let opt = build_chain_order(all, false, false, true);
        assert!(!opt.contains(&ChainRendererKind::Small));
        assert!(!opt.contains(&ChainRendererKind::Triangulating));
        assert!(!opt.contains(&ChainRendererKind::Atlas));
        assert!(!opt.contains(&ChainRendererKind::Tessellation));
        assert_eq!(*opt.last().unwrap(), ChainRendererKind::Default);
    }

    #[test]
    fn test_select_path_renderer() {
        // Non-simple-fill with stencil draw rejects early
        assert_eq!(
            select_path_renderer(
                &[(StencilSupport::NoRestriction, CanDrawPath::Yes)],
                DrawType::Stencil,
                false
            ),
            None
        );

        // Backup followed by Yes selects Yes; second Backup does not overwrite first Backup
        let cands = [
            (StencilSupport::NoRestriction, CanDrawPath::No),
            (StencilSupport::NoRestriction, CanDrawPath::AsBackup),
            (StencilSupport::NoRestriction, CanDrawPath::AsBackup),
            (StencilSupport::StencilOnly, CanDrawPath::Yes),
        ];
        assert_eq!(
            select_path_renderer(&cands, DrawType::Color, true),
            Some((3, StencilSupport::NoSupport))
        );
        assert_eq!(
            select_path_renderer(&cands, DrawType::StencilAndColor, true),
            Some((1, StencilSupport::NoRestriction))
        );
        assert_eq!(
            select_path_renderer(&cands, DrawType::Stencil, true),
            Some((3, StencilSupport::StencilOnly))
        );
    }

    #[test]
    fn test_select_random_stencil() {
        assert_eq!(select_random_stencil(true, 2), RandomStencilKind::Unused);
        assert_eq!(select_random_stencil(false, 0), RandomStencilKind::Unused);
        assert_eq!(select_random_stencil(false, 1), RandomStencilKind::Reads);
        assert_eq!(select_random_stencil(false, 2), RandomStencilKind::Writes);
        assert_eq!(
            select_random_stencil(false, 3),
            RandomStencilKind::ReadsAndWrites
        );
    }
}
