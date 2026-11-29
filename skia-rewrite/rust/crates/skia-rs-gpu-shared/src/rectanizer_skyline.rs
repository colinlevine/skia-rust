//! Safe Rust port of `src/gpu/RectanizerSkyline.cpp` and `src/gpu/RectanizerSkyline.h`.

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SkylineSegment {
    pub x: i32,
    pub y: i32,
    pub width: i32,
}

/// Checks whether a `width x height` rect fits starting at `skyline_index`.
/// Matches `RectanizerSkyline::rectangleFits`.
pub fn rectangle_fits(
    skyline: &[SkylineSegment],
    container_width: i32,
    container_height: i32,
    skyline_index: usize,
    width: i32,
    height: i32,
) -> Option<i32> {
    let x = skyline[skyline_index].x;
    if x + width > container_width {
        return None;
    }

    let mut width_left = width;
    let mut i = skyline_index;
    let mut y = skyline[skyline_index].y;
    while width_left > 0 {
        y = y.max(skyline[i].y);
        if y + height > container_height {
            return None;
        }
        width_left -= skyline[i].width;
        i += 1;
        debug_assert!(i < skyline.len() || width_left <= 0);
    }

    Some(y)
}

/// Updates the skyline to include a `width x height` rect at `(x, y)` inserted at `skyline_index`.
/// Matches `RectanizerSkyline::addSkylineLevel`.
pub fn add_skyline_level(
    skyline: &mut Vec<SkylineSegment>,
    container_width: i32,
    container_height: i32,
    skyline_index: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) {
    let new_segment = SkylineSegment {
        x,
        y: y + height,
        width,
    };
    debug_assert!(new_segment.x + new_segment.width <= container_width);
    debug_assert!(new_segment.y <= container_height);
    skyline.insert(skyline_index, new_segment);

    // Shrink or remove following segments subsumed by the new segment
    let i = skyline_index + 1;
    while i < skyline.len() {
        debug_assert!(skyline[i - 1].x <= skyline[i].x);
        if skyline[i].x < skyline[i - 1].x + skyline[i - 1].width {
            let shrink = skyline[i - 1].x + skyline[i - 1].width - skyline[i].x;
            skyline[i].x += shrink;
            skyline[i].width -= shrink;
            if skyline[i].width <= 0 {
                skyline.remove(i);
                continue;
            } else {
                break;
            }
        } else {
            break;
        }
    }

    // Merge adjacent segments with equal y
    let mut j = 0usize;
    while j + 1 < skyline.len() {
        if skyline[j].y == skyline[j + 1].y {
            skyline[j].width += skyline[j + 1].width;
            skyline.remove(j + 1);
        } else {
            j += 1;
        }
    }
}

/// Result of attempting to add a rectangle to a skyline.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SkylineAddResult {
    /// Input dimensions exceeded container bounds (C++ returns false without modifying `loc`).
    OutOfBounds,
    /// No position fit (C++ zeros `loc` to `(0, 0)` and returns false).
    NoFit,
    /// Added successfully at `(x, y)`.
    Placed(i16, i16),
}

/// Core `RectanizerSkyline::addRect` algorithm on an explicit `Vec<SkylineSegment>`.
pub fn add_rect_on_vec(
    skyline: &mut Vec<SkylineSegment>,
    container_width: i32,
    container_height: i32,
    area_so_far: &mut i32,
    width: i32,
    height: i32,
) -> SkylineAddResult {
    if (width as u32) > (container_width as u32) || (height as u32) > (container_height as u32) {
        return SkylineAddResult::OutOfBounds;
    }

    let mut best_width = container_width + 1;
    let mut best_x = 0i32;
    let mut best_y = container_height + 1;
    let mut best_index: Option<usize> = None;

    for i in 0..skyline.len() {
        if let Some(y) = rectangle_fits(skyline, container_width, container_height, i, width, height)
        {
            if y < best_y || (y == best_y && skyline[i].width < best_width) {
                best_index = Some(i);
                best_width = skyline[i].width;
                best_x = skyline[i].x;
                best_y = y;
            }
        }
    }

    if let Some(idx) = best_index {
        add_skyline_level(
            skyline,
            container_width,
            container_height,
            idx,
            best_x,
            best_y,
            width,
            height,
        );
        *area_so_far = area_so_far.wrapping_add(width.wrapping_mul(height));
        SkylineAddResult::Placed(best_x as i16, best_y as i16)
    } else {
        SkylineAddResult::NoFit
    }
}

/// Complete safe Rust `RectanizerSkyline` rectangle bin-packer.
#[derive(Clone, Debug)]
pub struct RectanizerSkyline {
    width: i32,
    height: i32,
    skyline: Vec<SkylineSegment>,
    area_so_far: i32,
}

impl RectanizerSkyline {
    pub fn new(width: i32, height: i32) -> Self {
        debug_assert!(width >= 0 && height >= 0);
        let mut s = Self {
            width,
            height,
            skyline: Vec::new(),
            area_so_far: 0,
        };
        s.reset();
        s
    }

    pub fn reset(&mut self) {
        self.area_so_far = 0;
        self.skyline.clear();
        self.skyline.push(SkylineSegment {
            x: 0,
            y: 0,
            width: self.width,
        });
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
    pub fn segments(&self) -> &[SkylineSegment] {
        &self.skyline
    }

    pub fn add_rect_status(&mut self, width: i32, height: i32) -> SkylineAddResult {
        add_rect_on_vec(
            &mut self.skyline,
            self.width,
            self.height,
            &mut self.area_so_far,
            width,
            height,
        )
    }

    pub fn add_rect(&mut self, width: i32, height: i32) -> Option<(i16, i16)> {
        match self.add_rect_status(width, height) {
            SkylineAddResult::Placed(x, y) => Some((x, y)),
            _ => None,
        }
    }

    pub fn add_padded_rect(&mut self, width: i32, height: i32, padding: i16) -> Option<(i16, i16)> {
        let p = padding as i32;
        self.add_rect(width + 2 * p, height + 2 * p)
            .map(|(x, y)| (x + padding, y + padding))
    }

    #[inline]
    pub fn percent_full(&self) -> f32 {
        (self.area_so_far as f32) / ((self.width as f32) * (self.height as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skyline_exact_packing_and_merging() {
        let mut r = RectanizerSkyline::new(100, 100);
        // Pack 4 quarters -> 100% full, merged into single segment (0, 100, 100)
        assert_eq!(r.add_rect(50, 50), Some((0, 0)));
        assert_eq!(r.add_rect(50, 50), Some((50, 0)));
        assert_eq!(r.segments(), &[SkylineSegment { x: 0, y: 50, width: 100 }]);
        assert_eq!(r.add_rect(50, 50), Some((0, 50)));
        assert_eq!(r.add_rect(50, 50), Some((50, 50)));
        assert_eq!(r.segments(), &[SkylineSegment { x: 0, y: 100, width: 100 }]);
        assert!((r.percent_full() - 1.0).abs() < 1e-6);
        assert_eq!(r.add_rect_status(1, 1), SkylineAddResult::NoFit);
        assert_eq!(r.add_rect_status(101, 1), SkylineAddResult::OutOfBounds);

        r.reset();
        assert_eq!(r.segments(), &[SkylineSegment { x: 0, y: 0, width: 100 }]);
        // Tie-break: prefer narrower segment at same y
        assert_eq!(r.add_rect(30, 10), Some((0, 0)));
        assert_eq!(r.add_rect(70, 20), Some((30, 0)));
        assert_eq!(r.add_rect(20, 10), Some((0, 10)));
    }
}
