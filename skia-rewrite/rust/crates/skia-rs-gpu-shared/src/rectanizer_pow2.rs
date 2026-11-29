//! Safe Rust port of `src/gpu/RectanizerPow2.cpp` and `src/gpu/RectanizerPow2.h`.

pub const MIN_HEIGHT_POW2: i32 = 2;
pub const MAX_EXPONENT: usize = 16;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Pow2Row {
    pub loc_x: i16,
    pub loc_y: i16,
    pub row_height: i32,
}

impl Pow2Row {
    #[inline]
    pub const fn can_add_width(&self, width: i32, container_width: i32) -> bool {
        (self.loc_x as i32) + width <= container_width
    }
}

#[inline]
const fn next_pow2(value: i32) -> i32 {
    debug_assert!(value > 0);
    1i32 << (32 - ((value as u32) - 1).leading_zeros())
}

#[inline]
const fn height_to_row_index(height: i32) -> usize {
    debug_assert!(height >= MIN_HEIGHT_POW2);
    let idx = (32 - ((height - 1) as u32).leading_zeros()) as usize;
    debug_assert!(idx < MAX_EXPONENT);
    idx
}

/// Core `RectanizerPow2::addRect` algorithm operating on explicit state fields,
/// allowing both standalone Rust ownership and in-place synchronization with C++ `RectanizerPow2`.
pub fn add_rect_in_place(
    container_width: i32,
    container_height: i32,
    rows: &mut [Pow2Row; MAX_EXPONENT],
    next_strip_y: &mut i32,
    area_so_far: &mut i32,
    width: i32,
    mut height: i32,
) -> Option<(i16, i16)> {
    if (width as u32) > (container_width as u32) || (height as u32) > (container_height as u32) {
        return None;
    }

    let area = width.wrapping_mul(height);

    if height < MIN_HEIGHT_POW2 {
        height = MIN_HEIGHT_POW2;
    } else {
        height = next_pow2(height);
    }

    let row_idx = height_to_row_index(height);
    let row = &mut rows[row_idx];
    debug_assert!(row.row_height == 0 || row.row_height == height);

    if row.row_height == 0 {
        if *next_strip_y + height > container_height {
            return None;
        }
        row.loc_x = 0;
        row.loc_y = *next_strip_y as i16;
        row.row_height = height;
        *next_strip_y += height;
    } else if !row.can_add_width(width, container_width) {
        if *next_strip_y + height > container_height {
            return None;
        }
        row.loc_x = 0;
        row.loc_y = *next_strip_y as i16;
        row.row_height = height;
        *next_strip_y += height;
    }

    debug_assert!(row.row_height == height);
    debug_assert!(row.can_add_width(width, container_width));
    let out = (row.loc_x, row.loc_y);
    row.loc_x = ((row.loc_x as i32) + width) as i16;

    debug_assert!((row.loc_x as i32) <= container_width);
    debug_assert!((row.loc_y as i32) <= container_height);
    debug_assert!(*next_strip_y <= container_height);
    *area_so_far = area_so_far.wrapping_add(area);
    Some(out)
}

/// Complete safe Rust `RectanizerPow2` rectangle bin-packer.
#[derive(Clone, Debug)]
pub struct RectanizerPow2 {
    width: i32,
    height: i32,
    rows: [Pow2Row; MAX_EXPONENT],
    next_strip_y: i32,
    area_so_far: i32,
}

impl RectanizerPow2 {
    pub fn new(width: i32, height: i32) -> Self {
        debug_assert!(width >= 0 && height >= 0);
        Self {
            width,
            height,
            rows: [Pow2Row::default(); MAX_EXPONENT],
            next_strip_y: 0,
            area_so_far: 0,
        }
    }

    pub fn reset(&mut self) {
        self.next_strip_y = 0;
        self.area_so_far = 0;
        self.rows = [Pow2Row::default(); MAX_EXPONENT];
    }

    #[inline]
    pub const fn width(&self) -> i32 {
        self.width
    }

    #[inline]
    pub const fn height(&self) -> i32 {
        self.height
    }

    pub fn add_rect(&mut self, width: i32, height: i32) -> Option<(i16, i16)> {
        add_rect_in_place(
            self.width,
            self.height,
            &mut self.rows,
            &mut self.next_strip_y,
            &mut self.area_so_far,
            width,
            height,
        )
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
    fn pow2_packing_and_overflow() {
        let mut r = RectanizerPow2::new(64, 64);
        assert_eq!(r.add_rect(65, 10), None);
        assert_eq!(r.add_rect(-1, 10), None);
        assert_eq!(r.add_rect(10, 3), Some((0, 0))); // row height 4
        assert_eq!(r.add_rect(20, 4), Some((10, 0))); // same row
        assert_eq!(r.add_rect(10, 5), Some((0, 4))); // new row height 8
        assert_eq!(r.add_rect(40, 4), Some((0, 12))); // spills old row-4, starts new row-4 at y=12
        assert!(r.percent_full() > 0.0);

        // Fill remaining space until failure
        let mut count = 0;
        while r.add_rect(32, 16).is_some() {
            count += 1;
        }
        assert!(count > 0);
        r.reset();
        assert_eq!(r.percent_full(), 0.0);
        assert_eq!(r.add_rect(64, 64), Some((0, 0)));
    }
}
