//! Safe Rust port of `src/gpu/ganesh/GrDynamicAtlas.cpp` and `src/gpu/ganesh/GrDynamicAtlas.h`.

use skia_rs_geometry::ISize;
use skia_rs_gpu_shared::{
    rectanizer_pow2::RectanizerPow2, rectanizer_skyline::RectanizerSkyline,
};

/// Padding below and to the right of each placed path (matches `GrDynamicAtlas::kPadding`).
pub const DYNAMIC_ATLAS_PADDING: i32 = 1;

/// Mirrors `GrDynamicAtlas::RectanizerAlgorithm`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RectanizerAlgorithm {
    Skyline = 0,
    Pow2 = 1,
}

impl RectanizerAlgorithm {
    #[inline]
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Pow2,
            _ => Self::Skyline,
        }
    }
}

/// Mirrors `SkNextPow2(int value)` (`src/core/SkMathPriv.h`).
#[inline]
pub const fn next_pow2(value: i32) -> i32 {
    if value <= 1 {
        return 1;
    }
    let u = (value - 1) as u32;
    let lz = u.leading_zeros();
    if lz == 0 {
        i32::MIN
    } else {
        1i32 << (32 - lz)
    }
}

/// Computes reset dimensions clamped to `max_atlas_size`.
#[inline]
pub const fn compute_reset_dims(initial_width: i32, initial_height: i32, max_atlas_size: i32) -> ISize {
    let w = next_pow2(initial_width);
    let h = next_pow2(initial_height);
    ISize {
        width: if w < max_atlas_size { w } else { max_atlas_size },
        height: if h < max_atlas_size { h } else { max_atlas_size },
    }
}

/// Computes the padded dimensions for placing `(w, h)` into a node of size `(node_w, node_h)`.
#[inline]
pub const fn compute_padded_node_dims(w: i32, h: i32, node_w: i32, node_h: i32) -> (i32, i32) {
    let pw = if w < node_w {
        let cand = w + DYNAMIC_ATLAS_PADDING;
        if cand < node_w { cand } else { node_w }
    } else {
        w
    };
    let ph = if h < node_h {
        let cand = h + DYNAMIC_ATLAS_PADDING;
        if cand < node_h { cand } else { node_h }
    } else {
        h
    };
    (pw, ph)
}

/// Growth step produced when doubling a `GrDynamicAtlas`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GrowthStep {
    pub can_grow: bool,
    pub new_width: i32,
    pub new_height: i32,
    pub node_l: i32,
    pub node_t: i32,
    pub node_r: i32,
    pub node_b: i32,
}

/// Mirrors the doubling logic in `GrDynamicAtlas::internalPlaceRect`.
pub const fn compute_growth_step(width: i32, height: i32, max_atlas_size: i32) -> GrowthStep {
    if width >= max_atlas_size && height >= max_atlas_size {
        return GrowthStep {
            can_grow: false,
            new_width: width,
            new_height: height,
            node_l: 0,
            node_t: 0,
            node_r: 0,
            node_b: 0,
        };
    }

    if height <= width {
        let top = height;
        let doubled = height.saturating_mul(2);
        let new_h = if doubled < max_atlas_size { doubled } else { max_atlas_size };
        GrowthStep {
            can_grow: true,
            new_width: width,
            new_height: new_h,
            node_l: 0,
            node_t: top,
            node_r: width,
            node_b: new_h,
        }
    } else {
        let left = width;
        let doubled = width.saturating_mul(2);
        let new_w = if doubled < max_atlas_size { doubled } else { max_atlas_size };
        GrowthStep {
            can_grow: true,
            new_width: new_w,
            new_height: height,
            node_l: left,
            node_t: 0,
            node_r: new_w,
            node_b: height,
        }
    }
}

/// Rectanizer backend for a `DynamicAtlasNode`.
#[derive(Clone, Debug)]
enum NodeRectanizer {
    Skyline(RectanizerSkyline),
    Pow2(RectanizerPow2),
}

impl NodeRectanizer {
    fn new(algo: RectanizerAlgorithm, width: i32, height: i32) -> Self {
        match algo {
            RectanizerAlgorithm::Skyline => Self::Skyline(RectanizerSkyline::new(width, height)),
            RectanizerAlgorithm::Pow2 => Self::Pow2(RectanizerPow2::new(width, height)),
        }
    }

    #[inline]
    fn width(&self) -> i32 {
        match self {
            Self::Skyline(r) => r.width(),
            Self::Pow2(r) => r.width(),
        }
    }

    #[inline]
    fn height(&self) -> i32 {
        match self {
            Self::Skyline(r) => r.height(),
            Self::Pow2(r) => r.height(),
        }
    }

    #[inline]
    fn add_rect(&mut self, w: i32, h: i32) -> Option<(i16, i16)> {
        match self {
            Self::Skyline(r) => r.add_rect(w, h),
            Self::Pow2(r) => r.add_rect(w, h),
        }
    }
}

/// Mirrors `GrDynamicAtlas::Node`.
#[derive(Clone, Debug)]
pub struct DynamicAtlasNode {
    rectanizer: NodeRectanizer,
    x: i32,
    y: i32,
}

impl DynamicAtlasNode {
    pub fn new(algo: RectanizerAlgorithm, l: i32, t: i32, r: i32, b: i32) -> Self {
        Self {
            rectanizer: NodeRectanizer::new(algo, r - l, b - t),
            x: l,
            y: t,
        }
    }

    pub fn add_rect(&mut self, w: i32, h: i32) -> Option<(i16, i16)> {
        let (pw, ph) = compute_padded_node_dims(w, h, self.rectanizer.width(), self.rectanizer.height());
        let (rx, ry) = self.rectanizer.add_rect(pw, ph)?;
        Some((rx.wrapping_add(self.x as i16), ry.wrapping_add(self.y as i16)))
    }
}

/// Complete safe Rust port of `GrDynamicAtlas` packing & sizing logic.
#[derive(Clone, Debug)]
pub struct DynamicAtlas {
    max_atlas_size: i32,
    algorithm: RectanizerAlgorithm,
    width: i32,
    height: i32,
    draw_bounds: ISize,
    /// Nodes stored oldest-to-newest; `nodes.last()` is `fTopNode`.
    nodes: Vec<DynamicAtlasNode>,
}

impl DynamicAtlas {
    pub fn new(initial_size: ISize, max_atlas_size: i32, algorithm: RectanizerAlgorithm) -> Self {
        let mut atlas = Self {
            max_atlas_size,
            algorithm,
            width: 0,
            height: 0,
            draw_bounds: ISize { width: 0, height: 0 },
            nodes: Vec::new(),
        };
        atlas.reset(initial_size);
        atlas
    }

    pub fn reset(&mut self, initial_size: ISize) {
        let dims = compute_reset_dims(initial_size.width, initial_size.height, self.max_atlas_size);
        self.width = dims.width;
        self.height = dims.height;
        self.draw_bounds = ISize { width: 0, height: 0 };
        self.nodes.clear();
    }

    #[inline]
    pub const fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> i32 {
        self.height
    }

    #[inline]
    pub const fn draw_bounds(&self) -> ISize {
        self.draw_bounds
    }

    #[inline]
    pub const fn max_atlas_size(&self) -> i32 {
        self.max_atlas_size
    }

    /// Mirrors `GrDynamicAtlas::addRect`.
    pub fn add_rect(&mut self, width: i32, height: i32) -> Option<(i16, i16)> {
        let loc = self.internal_place_rect(width, height)?;
        self.draw_bounds.width = self.draw_bounds.width.max((loc.0 as i32) + width);
        self.draw_bounds.height = self.draw_bounds.height.max((loc.1 as i32) + height);
        Some(loc)
    }

    /// Mirrors `GrDynamicAtlas::internalPlaceRect`.
    pub fn internal_place_rect(&mut self, w: i32, h: i32) -> Option<(i16, i16)> {
        if h.max(w) > self.max_atlas_size {
            return None;
        }
        if h.min(w) <= 0 {
            return Some((0, 0));
        }

        if self.nodes.is_empty() {
            if w > self.width {
                self.width = next_pow2(w).min(self.max_atlas_size);
            }
            if h > self.height {
                self.height = next_pow2(h).min(self.max_atlas_size);
            }
            self.nodes
                .push(DynamicAtlasNode::new(self.algorithm, 0, 0, self.width, self.height));
        }

        // Iterate from fTopNode backwards through previous().
        for node in self.nodes.iter_mut().rev() {
            if let Some(loc) = node.add_rect(w, h) {
                return Some(loc);
            }
        }

        loop {
            let step = compute_growth_step(self.width, self.height, self.max_atlas_size);
            if !step.can_grow {
                return None;
            }
            self.width = step.new_width;
            self.height = step.new_height;
            self.nodes.push(DynamicAtlasNode::new(
                self.algorithm,
                step.node_l,
                step.node_t,
                step.node_r,
                step.node_b,
            ));
            if let Some(loc) = self.nodes.last_mut().unwrap().add_rect(w, h) {
                return Some(loc);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_atlas_skyline_grows_and_tracks_bounds() {
        let mut atlas = DynamicAtlas::new(
            ISize { width: 32, height: 32 },
            128,
            RectanizerAlgorithm::Skyline,
        );
        assert_eq!(atlas.width(), 32);
        assert_eq!(atlas.height(), 32);

        // Empty rect returns (0, 0) without creating nodes
        assert_eq!(atlas.add_rect(0, 10), Some((0, 0)));

        // Place full 32x32 -> no padding added since w == node_w and h == node_h
        assert_eq!(atlas.add_rect(32, 32), Some((0, 0)));
        assert_eq!(atlas.draw_bounds(), ISize { width: 32, height: 32 });

        // Next 32x32 must double height (height <= width -> 32x64, node at y=32..64)
        assert_eq!(atlas.add_rect(32, 32), Some((0, 32)));
        assert_eq!(atlas.width(), 32);
        assert_eq!(atlas.height(), 64);
        assert_eq!(atlas.draw_bounds(), ISize { width: 32, height: 64 });

        // Next 32x32 must double width (height > width -> 64x64, node at x=32..64)
        assert_eq!(atlas.add_rect(32, 32), Some((32, 0)));
        assert_eq!(atlas.width(), 64);
        assert_eq!(atlas.height(), 64);

        // Exceeding max atlas size fails
        assert_eq!(atlas.add_rect(129, 10), None);
    }

    #[test]
    fn dynamic_atlas_pow2_and_reset() {
        let mut atlas = DynamicAtlas::new(
            ISize { width: 17, height: 9 },
            64,
            RectanizerAlgorithm::Pow2,
        );
        // NextPow2(17)=32, NextPow2(9)=16
        assert_eq!(atlas.width(), 32);
        assert_eq!(atlas.height(), 16);

        let p1 = atlas.add_rect(10, 5).expect("fits");
        assert_eq!(p1, (0, 0));
        let p2 = atlas.add_rect(10, 5).expect("fits");
        // Padding adds 1 -> w=11, so second rect starts at x=11
        assert_eq!(p2, (11, 0));

        atlas.reset(ISize { width: 8, height: 8 });
        assert_eq!(atlas.width(), 8);
        assert_eq!(atlas.height(), 8);
        assert_eq!(atlas.draw_bounds(), ISize { width: 0, height: 0 });
    }
}
