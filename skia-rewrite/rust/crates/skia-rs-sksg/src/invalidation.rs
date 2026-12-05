//! Safe Rust implementation of `sksg::InvalidationController`.

use crate::math::{Matrix3, Rect};

/// Receiver for invalidation events, tracking dirty regions for repaint.
#[derive(Debug, Clone, PartialEq)]
pub struct InvalidationController {
    rects: Vec<Rect>,
    bounds: Rect,
}

impl Default for InvalidationController {
    fn default() -> Self {
        Self::new()
    }
}

impl InvalidationController {
    /// Creates an empty invalidation controller (`fBounds = SkRect::MakeEmpty()`).
    pub fn new() -> Self {
        Self {
            rects: Vec::new(),
            bounds: Rect::EMPTY,
        }
    }

    /// Records a dirty rect transformed by `ctm`. Empty input rects are ignored.
    pub fn inval(&mut self, r: Rect, ctm: &Matrix3) {
        if r.is_empty() {
            return;
        }
        let mapped = ctm.map_rect(r);
        self.rects.push(mapped);
        self.bounds.join(mapped);
    }

    /// Returns the union bounding box of all accumulated dirty rects.
    #[inline]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Returns the list of accumulated dirty rects in order of arrival.
    #[inline]
    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    /// Clears accumulated rects and resets bounds to empty.
    pub fn reset(&mut self) {
        self.rects.clear();
        self.bounds = Rect::EMPTY;
    }
}

/// Stateless helper matching `InvalidationController::inval` for a pre-existing
/// `(bounds, ctm, rect)` state. Returns `Some(mapped)` if `r` was non-empty
/// (and updates `bounds`), or `None` if `r` was empty.
pub fn inval_rect_update(r: Rect, ctm: &Matrix3, bounds: &mut Rect) -> Option<Rect> {
    if r.is_empty() {
        return None;
    }
    let mapped = ctm.map_rect(r);
    bounds.join(mapped);
    Some(mapped)
}
