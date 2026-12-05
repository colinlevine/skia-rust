//! Safe Rust state & layout math for `SkTextBlobBuilderRunHandler` (`SkShaper.cpp`).

use crate::{FontMetrics, Point};

/// Layout and cluster-offset state mirroring `SkTextBlobBuilderRunHandler`'s fields.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlobRunHandlerState {
    pub cluster_offset: i32,
    pub glyph_count: i32,
    pub max_run_ascent: f32,
    pub max_run_descent: f32,
    pub max_run_leading: f32,
    pub current_position: Point,
    pub offset: Point,
}

/// Allocation parameters computed by [`BlobRunHandlerState::prepare_run_buffer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RunBufferAlloc {
    pub glyph_count: i32,
    pub utf8_range_size: i32,
    pub position: Point,
}

impl BlobRunHandlerState {
    pub const fn new(offset: Point) -> Self {
        Self {
            cluster_offset: 0,
            glyph_count: 0,
            max_run_ascent: 0.0,
            max_run_descent: 0.0,
            max_run_leading: 0.0,
            current_position: Point::ZERO,
            offset,
        }
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::beginLine()`.
    pub fn begin_line(&mut self) {
        self.current_position = self.offset;
        self.max_run_ascent = 0.0;
        self.max_run_descent = 0.0;
        self.max_run_leading = 0.0;
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::runInfo()`.
    /// Uses C++ `std::min` / `std::max` comparison order (`b < a` / `a < b`).
    pub fn run_info(&mut self, metrics: FontMetrics) {
        if metrics.ascent < self.max_run_ascent {
            self.max_run_ascent = metrics.ascent;
        }
        if self.max_run_descent < metrics.descent {
            self.max_run_descent = metrics.descent;
        }
        if self.max_run_leading < metrics.leading {
            self.max_run_leading = metrics.leading;
        }
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::commitRunInfo()`.
    pub fn commit_run_info(&mut self) {
        self.current_position.y -= self.max_run_ascent;
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::runBuffer()` sizing and state update.
    pub fn prepare_run_buffer(
        &mut self,
        glyph_count: usize,
        utf8_begin: usize,
        utf8_size: usize,
    ) -> RunBufferAlloc {
        let clamped_glyphs = if glyph_count <= i32::MAX as usize {
            glyph_count as i32
        } else {
            i32::MAX
        };
        let clamped_utf8 = if utf8_size <= i32::MAX as usize {
            utf8_size as i32
        } else {
            i32::MAX
        };
        self.glyph_count = clamped_glyphs;
        self.cluster_offset = utf8_begin as i32;

        RunBufferAlloc {
            glyph_count: clamped_glyphs,
            utf8_range_size: clamped_utf8,
            position: self.current_position,
        }
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::commitRunBuffer()`.
    pub fn commit_run_buffer(&mut self, clusters: &mut [u32], advance: Point) {
        debug_assert!(self.cluster_offset >= 0);
        let offset = self.cluster_offset as u32;
        let count = (self.glyph_count.max(0) as usize).min(clusters.len());
        for c in &mut clusters[..count] {
            debug_assert!(*c >= offset);
            *c = c.wrapping_sub(offset);
        }
        self.current_position.add_assign(advance);
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::commitLine()`.
    pub fn commit_line(&mut self) {
        self.offset.y += self.max_run_descent + self.max_run_leading - self.max_run_ascent;
    }

    /// Mirrors `SkTextBlobBuilderRunHandler::endPoint()`.
    #[inline]
    pub const fn end_point(&self) -> Point {
        self.offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiline_positioning_and_clusters() {
        let mut h = BlobRunHandlerState::new(Point::new(10.0, 20.0));

        // Line 1 with two runs of differing metrics
        h.begin_line();
        h.run_info(FontMetrics {
            ascent: -12.0,
            descent: 3.0,
            leading: 1.0,
        });
        h.run_info(FontMetrics {
            ascent: -16.0,
            descent: 4.0,
            leading: 0.5,
        });
        h.commit_run_info();
        assert_eq!(h.current_position, Point::new(10.0, 36.0)); // 20 - (-16)

        let alloc1 = h.prepare_run_buffer(3, 5, 3);
        assert_eq!(alloc1.glyph_count, 3);
        assert_eq!(alloc1.utf8_range_size, 3);
        assert_eq!(alloc1.position, Point::new(10.0, 36.0));
        let mut clusters = [5u32, 6, 7];
        h.commit_run_buffer(&mut clusters, Point::new(25.0, 0.0));
        assert_eq!(clusters, [0, 1, 2]);
        assert_eq!(h.current_position, Point::new(35.0, 36.0));

        h.commit_line();
        // offset.y = 20 + (4 + 1 - (-16)) = 41
        assert_eq!(h.end_point(), Point::new(10.0, 41.0));

        // Line 2 with 0 glyphs (empty run)
        h.begin_line();
        h.commit_run_info();
        assert_eq!(h.current_position, Point::new(10.0, 41.0));
        h.commit_line();
        assert_eq!(h.end_point(), Point::new(10.0, 41.0));
    }

    #[test]
    fn clamps_large_counts() {
        let mut h = BlobRunHandlerState::new(Point::ZERO);
        let alloc = h.prepare_run_buffer(usize::MAX, 0, usize::MAX);
        assert_eq!(alloc.glyph_count, i32::MAX);
        assert_eq!(alloc.utf8_range_size, i32::MAX);
    }
}
