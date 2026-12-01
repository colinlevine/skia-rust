//! Safe Rust port of `src/gpu/ganesh/GrAtlasTypes.cpp` and `src/gpu/ganesh/GrAtlasTypes.h`.

use skia_rs_geometry::{IPoint, IRect, Point};
use skia_rs_gpu_shared::rectanizer_skyline::RectanizerSkyline;

/// Maximum number of multitexture atlas pages (matches `GrPlotLocator::kMaxMultitexturePages`).
pub const MAX_MULTITEXTURE_PAGES: usize = 4;

/// Maximum number of plots per atlas page (matches `GrPlotLocator::kMaxPlots`).
pub const MAX_PLOTS: usize = 32;

/// Invalid generation ID sentinel (matches `GrAtlasGenerationCounter::kInvalidGeneration`).
pub const INVALID_GENERATION: u64 = 0;

/// Mirrors `skgpu::Token` (`src/gpu/Token.h`).
#[repr(transparent)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Token(pub u64);

impl Token {
    pub const INVALID: Self = Self(0);

    #[inline]
    pub const fn new(v: u64) -> Self {
        Self(v)
    }

    #[inline]
    pub const fn value(self) -> u64 {
        self.0
    }

    #[inline]
    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }

    /// Inclusive interval check `[start, end]` matching `skgpu::Token::inInterval`.
    #[inline]
    pub const fn in_interval(self, start: Self, end: Self) -> bool {
        self.0 >= start.0 && self.0 <= end.0
    }
}

/// Mirrors `GrIRect16`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IRect16 {
    pub left: i16,
    pub top: i16,
    pub right: i16,
    pub bottom: i16,
}

impl IRect16 {
    #[inline]
    pub const fn make_empty() -> Self {
        Self {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }
    }

    #[inline]
    pub const fn make_xywh(x: i16, y: i16, w: i16, h: i16) -> Self {
        Self {
            left: x,
            top: y,
            right: x.wrapping_add(w),
            bottom: y.wrapping_add(h),
        }
    }

    #[inline]
    pub const fn width(self) -> i32 {
        (self.right as i32) - (self.left as i32)
    }

    #[inline]
    pub const fn height(self) -> i32 {
        (self.bottom as i32) - (self.top as i32)
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[inline]
    pub fn offset(&mut self, dx: i16, dy: i16) {
        self.left = self.left.wrapping_add(dx);
        self.top = self.top.wrapping_add(dy);
        self.right = self.right.wrapping_add(dx);
        self.bottom = self.bottom.wrapping_add(dy);
    }

    #[inline]
    pub const fn to_irect(self) -> IRect {
        IRect {
            left: self.left as i32,
            top: self.top as i32,
            right: self.right as i32,
            bottom: self.bottom as i32,
        }
    }
}

/// Mirrors `GrAtlasGenerationCounter`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AtlasGenerationCounter {
    generation: u64,
}

impl Default for AtlasGenerationCounter {
    fn default() -> Self {
        Self::new()
    }
}

impl AtlasGenerationCounter {
    #[inline]
    pub const fn new() -> Self {
        Self { generation: 1 }
    }

    #[inline]
    pub fn next(&mut self) -> u64 {
        let g = self.generation;
        self.generation += 1;
        g
    }

    #[inline]
    pub const fn current(&self) -> u64 {
        self.generation
    }
}

/// Mirrors `GrPlotLocator` (packed 48-bit genID, 8-bit plotIndex, 8-bit pageIndex).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlotLocator {
    pub gen_id: u64,
    pub plot_index: u32,
    pub page_index: u32,
}

impl PlotLocator {
    pub const GEN_ID_MASK: u64 = (1u64 << 48) - 1;

    #[inline]
    pub const fn invalid() -> Self {
        Self {
            gen_id: INVALID_GENERATION,
            plot_index: 0,
            page_index: 0,
        }
    }

    #[inline]
    pub const fn new(page_index: u32, plot_index: u32, generation: u64) -> Self {
        debug_assert!((page_index as usize) < MAX_MULTITEXTURE_PAGES);
        debug_assert!((plot_index as usize) < MAX_PLOTS);
        debug_assert!(generation < (1u64 << 48));
        Self {
            gen_id: generation & Self::GEN_ID_MASK,
            plot_index: plot_index & 0xFF,
            page_index: page_index & 0xFF,
        }
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.gen_id != INVALID_GENERATION || self.plot_index != 0 || self.page_index != 0
    }

    #[inline]
    pub fn make_invalid(&mut self) {
        self.gen_id = INVALID_GENERATION;
        self.plot_index = 0;
        self.page_index = 0;
    }

    /// Pack into the exact 64-bit bitfield layout used by C++ `GrPlotLocator` on little-endian.
    #[inline]
    pub const fn to_packed_u64(self) -> u64 {
        (self.gen_id & Self::GEN_ID_MASK)
            | (((self.plot_index & 0xFF) as u64) << 48)
            | (((self.page_index & 0xFF) as u64) << 56)
    }

    /// Unpack from C++ `GrPlotLocator` 64-bit bitfield layout.
    #[inline]
    pub const fn from_packed_u64(raw: u64) -> Self {
        Self {
            gen_id: raw & Self::GEN_ID_MASK,
            plot_index: ((raw >> 48) & 0xFF) as u32,
            page_index: ((raw >> 56) & 0xFF) as u32,
        }
    }
}

/// Mirrors `GrAtlasLocator`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AtlasLocator {
    pub plot_locator: PlotLocator,
    pub uvs: [u16; 4],
}

impl AtlasLocator {
    #[inline]
    pub const fn new() -> Self {
        Self {
            plot_locator: PlotLocator::invalid(),
            uvs: [0, 0, 0, 0],
        }
    }

    #[inline]
    pub const fn get_uvs(&self) -> [u16; 4] {
        self.uvs
    }

    #[inline]
    pub fn invalidate_plot_locator(&mut self) {
        self.plot_locator.make_invalid();
    }

    #[inline]
    pub const fn page_index(&self) -> u32 {
        self.plot_locator.page_index
    }

    #[inline]
    pub const fn plot_index(&self) -> u32 {
        self.plot_locator.plot_index
    }

    #[inline]
    pub const fn gen_id(&self) -> u64 {
        self.plot_locator.gen_id
    }

    #[inline]
    pub const fn top_left(&self) -> IPoint {
        IPoint {
            x: (self.uvs[0] & 0x1FFF) as i32,
            y: self.uvs[1] as i32,
        }
    }

    #[inline]
    pub const fn width(&self) -> u16 {
        self.uvs[2].wrapping_sub(self.uvs[0])
    }

    #[inline]
    pub const fn height(&self) -> u16 {
        self.uvs[3].wrapping_sub(self.uvs[1])
    }

    #[inline]
    pub const fn width_height(&self) -> Point {
        Point {
            x: self.width() as f32,
            y: self.height() as f32,
        }
    }

    #[inline]
    pub fn inset_src(&mut self, padding: i32) {
        debug_assert!(2 * padding <= self.width() as i32);
        debug_assert!(2 * padding <= self.height() as i32);
        let p = padding as u16;
        self.uvs[0] = self.uvs[0].wrapping_add(p);
        self.uvs[1] = self.uvs[1].wrapping_add(p);
        self.uvs[2] = self.uvs[2].wrapping_sub(p);
        self.uvs[3] = self.uvs[3].wrapping_sub(p);
    }

    #[inline]
    pub fn update_plot_locator(&mut self, locator: PlotLocator) {
        self.plot_locator = locator;
        debug_assert!(self.plot_locator.page_index <= 3);
        let page = ((self.plot_locator.page_index & 0x3) as u16) << 13;
        self.uvs[0] = (self.uvs[0] & 0x1FFF) | page;
        self.uvs[2] = (self.uvs[2] & 0x1FFF) | page;
    }

    #[inline]
    pub fn update_rect(&mut self, rect: IRect16) {
        debug_assert!(rect.left <= rect.right);
        debug_assert!(rect.right <= 0x1FFF);
        self.uvs[0] = (self.uvs[0] & 0xE000) | (rect.left as u16);
        self.uvs[1] = rect.top as u16;
        self.uvs[2] = (self.uvs[2] & 0xE000) | (rect.right as u16);
        self.uvs[3] = rect.bottom as u16;
    }
}

/// Entry stored in `BulkUsePlotUpdater`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BulkPlotData {
    pub page_index: u32,
    pub plot_index: u32,
}

/// Mirrors `GrBulkUsePlotUpdater`.
#[derive(Clone, Debug, Default)]
pub struct BulkUsePlotUpdater {
    plots_to_update: Vec<BulkPlotData>,
    plot_already_updated: [u32; MAX_MULTITEXTURE_PAGES],
}

impl BulkUsePlotUpdater {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, locator: &AtlasLocator) -> bool {
        let plot_idx = locator.plot_index() as usize;
        let page_idx = locator.page_index() as usize;
        debug_assert!(plot_idx < MAX_PLOTS);
        debug_assert!(page_idx < MAX_MULTITEXTURE_PAGES);
        if ((self.plot_already_updated[page_idx] >> plot_idx) & 1) != 0 {
            return false;
        }
        self.plot_already_updated[page_idx] |= 1u32 << plot_idx;
        self.plots_to_update.push(BulkPlotData {
            page_index: page_idx as u32,
            plot_index: plot_idx as u32,
        });
        true
    }

    pub fn reset(&mut self) {
        self.plots_to_update.clear();
        self.plot_already_updated = [0; MAX_MULTITEXTURE_PAGES];
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.plots_to_update.len()
    }

    #[inline]
    pub fn plots(&self) -> &[BulkPlotData] {
        &self.plots_to_update
    }
}

/// Result of `plot_prepare_for_upload`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PlotUploadPrep {
    pub has_upload: bool,
    pub aligned_dirty_rect: IRect,
    pub atlas_offset_rect: IRect,
    pub data_byte_offset: usize,
}

/// Computes the joined dirty rect and atlas-space `IRect16` after placing `(loc_x, loc_y, w, h)`
/// inside a plot whose atlas origin is `(offset_x, offset_y)`.
#[inline]
pub fn plot_join_dirty_and_offset_rect(
    dirty_rect: &mut IRect,
    loc_x: i16,
    loc_y: i16,
    width: i32,
    height: i32,
    offset_x: i16,
    offset_y: i16,
) -> IRect16 {
    let mut rect = IRect16::make_xywh(loc_x, loc_y, width as i16, height as i16);
    dirty_rect.join(rect.to_irect());
    rect.offset(offset_x, offset_y);
    rect
}

/// Computes the byte offset within a plot's CPU buffer for an atlas-space point.
/// Mirrors `GrPlot::dataAt`.
#[inline]
pub fn plot_data_byte_offset(
    atlas_x: i32,
    atlas_y: i32,
    offset_x: i16,
    offset_y: i16,
    plot_width: i32,
    plot_height: i32,
    bpp: usize,
) -> Option<usize> {
    let local_x = atlas_x - (offset_x as i32);
    let local_y = atlas_y - (offset_y as i32);
    if local_x < 0 || local_x >= plot_width || local_y < 0 || local_y >= plot_height {
        return None;
    }
    Some(bpp * ((local_y as usize) * (plot_width as usize) + (local_x as usize)))
}

/// Copies a subimage row-by-row into a plot's CPU backing buffer, swizzling RGBA<->BGRA
/// when `bpp == 4 && bgra_is_native`.
/// Mirrors `GrPlot::addSubImage`.
pub fn plot_copy_sub_image(
    dst_plot_bytes: &mut [u8],
    dst_byte_offset: usize,
    plot_row_bytes: usize,
    src_image: &[u8],
    width: i32,
    height: i32,
    bpp: usize,
    bgra_is_native: bool,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    let image_rb = w * bpp;

    if bpp == 4 && bgra_is_native {
        for row in 0..h {
            let src_start = row * image_rb;
            let dst_start = dst_byte_offset + row * plot_row_bytes;
            let src_row = &src_image[src_start..src_start + image_rb];
            let dst_row = &mut dst_plot_bytes[dst_start..dst_start + image_rb];
            for col in 0..w {
                let off = col * 4;
                // SkOpts::RGBA_to_BGRA swaps byte 0 (R) and byte 2 (B) in native 32-bit pixels.
                let px = u32::from_ne_bytes([
                    src_row[off],
                    src_row[off + 1],
                    src_row[off + 2],
                    src_row[off + 3],
                ]);
                let swapped =
                    (px & 0xFF00_FF00) | ((px & 0x00FF_0000) >> 16) | ((px & 0x0000_00FF) << 16);
                dst_row[off..off + 4].copy_from_slice(&swapped.to_ne_bytes());
            }
        }
    } else {
        for row in 0..h {
            let src_start = row * image_rb;
            let dst_start = dst_byte_offset + row * plot_row_bytes;
            dst_plot_bytes[dst_start..dst_start + image_rb]
                .copy_from_slice(&src_image[src_start..src_start + image_rb]);
        }
    }
}

/// Computes the 4-byte aligned dirty rect, data offset, and atlas-space upload rect.
/// Mirrors `GrPlot::prepareForUpload`.
pub fn plot_prepare_for_upload(
    has_data: bool,
    mut dirty_rect: IRect,
    offset_x: i16,
    offset_y: i16,
    plot_width: i32,
    bpp: usize,
) -> PlotUploadPrep {
    if !has_data || dirty_rect.is_empty() || bpp == 0 {
        return PlotUploadPrep {
            has_upload: false,
            aligned_dirty_rect: dirty_rect,
            atlas_offset_rect: IRect::make_empty(),
            data_byte_offset: 0,
        };
    }

    // Clamp to 4-byte aligned boundaries.
    let clear_bits = (3usize / bpp) as u32;
    dirty_rect.left = ((dirty_rect.left as u32) & !clear_bits) as i32;
    dirty_rect.right = (((dirty_rect.right as u32).wrapping_add(clear_bits)) & !clear_bits) as i32;
    debug_assert!(dirty_rect.right <= plot_width);

    let row_bytes = (plot_width as usize) * bpp;
    let data_byte_offset =
        row_bytes * (dirty_rect.top as usize) + bpp * (dirty_rect.left as usize);
    let atlas_offset_rect = dirty_rect.make_offset(offset_x as i32, offset_y as i32);

    PlotUploadPrep {
        has_upload: true,
        aligned_dirty_rect: dirty_rect,
        atlas_offset_rect,
        data_byte_offset,
    }
}

/// Complete safe Rust `GrPlot` backing store and rectanizer.
#[derive(Clone, Debug)]
pub struct Plot {
    pub last_upload: Token,
    pub last_use: Token,
    pub flushes_since_last_use: i32,
    gen_id: u64,
    plot_locator: PlotLocator,
    data: Option<Vec<u8>>,
    width: i32,
    height: i32,
    x: i32,
    y: i32,
    rectanizer: RectanizerSkyline,
    offset_x: i16,
    offset_y: i16,
    bpp: usize,
    dirty_rect: IRect,
}

impl Plot {
    pub fn new(
        page_index: u32,
        plot_index: u32,
        gen_counter: &mut AtlasGenerationCounter,
        off_x: i32,
        off_y: i32,
        width: i32,
        height: i32,
        bpp: usize,
    ) -> Self {
        debug_assert!((((width as usize) * bpp) & 0x3) == 0);
        debug_assert!(bpp != 3 && bpp <= 4 && bpp > 0);
        let gen_id = gen_counter.next();
        let plot_locator = PlotLocator::new(page_index, plot_index, gen_id);
        Self {
            last_upload: Token::INVALID,
            last_use: Token::INVALID,
            flushes_since_last_use: 0,
            gen_id,
            plot_locator,
            data: None,
            width,
            height,
            x: off_x,
            y: off_y,
            rectanizer: RectanizerSkyline::new(width, height),
            offset_x: (off_x * width) as i16,
            offset_y: (off_y * height) as i16,
            bpp,
            dirty_rect: IRect::make_empty(),
        }
    }

    #[inline]
    pub const fn page_index(&self) -> u32 {
        self.plot_locator.page_index
    }

    #[inline]
    pub const fn plot_index(&self) -> u32 {
        self.plot_locator.plot_index
    }

    #[inline]
    pub const fn gen_id(&self) -> u64 {
        self.gen_id
    }

    #[inline]
    pub const fn plot_locator(&self) -> PlotLocator {
        self.plot_locator
    }

    #[inline]
    pub const fn row_bytes(&self) -> usize {
        (self.width as usize) * self.bpp
    }

    #[inline]
    pub fn needs_upload(&self) -> bool {
        !self.dirty_rect.is_empty()
    }

    #[inline]
    pub fn clear_dirty(&mut self) {
        self.dirty_rect = IRect::make_empty();
    }

    pub fn add_rect(&mut self, width: i32, height: i32, locator: &mut AtlasLocator) -> bool {
        debug_assert!(width <= self.width && height <= self.height);
        let Some((loc_x, loc_y)) = self.rectanizer.add_rect(width, height) else {
            return false;
        };
        let rect = plot_join_dirty_and_offset_rect(
            &mut self.dirty_rect,
            loc_x,
            loc_y,
            width,
            height,
            self.offset_x,
            self.offset_y,
        );
        locator.update_rect(rect);
        true
    }

    pub fn add_sub_image(
        &mut self,
        width: i32,
        height: i32,
        image: &[u8],
        locator: &mut AtlasLocator,
        bgra_is_native: bool,
    ) -> bool {
        if !self.add_rect(width, height, locator) {
            return false;
        }
        let top_left = locator.top_left();
        let dst_off = plot_data_byte_offset(
            top_left.x,
            top_left.y,
            self.offset_x,
            self.offset_y,
            self.width,
            self.height,
            self.bpp,
        )
        .expect("rectanizer placed point inside plot");

        let row_bytes = self.row_bytes();
        let total_bytes = row_bytes * (self.height as usize);
        let buf = self.data.get_or_insert_with(|| vec![0u8; total_bytes]);
        plot_copy_sub_image(
            buf,
            dst_off,
            row_bytes,
            image,
            width,
            height,
            self.bpp,
            bgra_is_native,
        );
        true
    }

    pub fn prepare_for_upload(&mut self) -> Option<(&[u8], IRect)> {
        let prep = plot_prepare_for_upload(
            self.data.is_some(),
            self.dirty_rect,
            self.offset_x,
            self.offset_y,
            self.width,
            self.bpp,
        );
        self.dirty_rect = prep.aligned_dirty_rect;
        if !prep.has_upload {
            return None;
        }
        let buf = self.data.as_deref()?;
        Some((&buf[prep.data_byte_offset..], prep.atlas_offset_rect))
    }

    pub fn reset_rects(&mut self, free_data: bool, gen_counter: &mut AtlasGenerationCounter) {
        self.rectanizer.reset();
        self.gen_id = gen_counter.next();
        self.plot_locator = PlotLocator::new(self.page_index(), self.plot_index(), self.gen_id);
        self.last_upload = Token::INVALID;
        self.last_use = Token::INVALID;

        if free_data {
            self.data = None;
        } else if let Some(ref mut buf) = self.data {
            buf.fill(0);
        }

        self.dirty_rect = IRect::make_empty();
    }

    pub fn clone_fresh(&self, gen_counter: &mut AtlasGenerationCounter) -> Self {
        Self::new(
            self.page_index(),
            self.plot_index(),
            gen_counter,
            self.x,
            self.y,
            self.width,
            self.height,
            self.bpp,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plot_locator_bitfield_round_trip() {
        let loc = PlotLocator::new(3, 31, 0x0000_ABCD_1234_5678);
        assert!(loc.is_valid());
        let packed = loc.to_packed_u64();
        let unpacked = PlotLocator::from_packed_u64(packed);
        assert_eq!(loc, unpacked);

        let inv = PlotLocator::invalid();
        assert!(!inv.is_valid());
        assert_eq!(inv.to_packed_u64(), 0);
    }

    #[test]
    fn atlas_locator_page_encoding_and_inset() {
        let mut loc = AtlasLocator::new();
        loc.update_rect(IRect16::make_xywh(10, 20, 30, 40));
        loc.update_plot_locator(PlotLocator::new(2, 5, 42));
        assert_eq!(loc.top_left(), IPoint { x: 10, y: 20 });
        assert_eq!(loc.width(), 30);
        assert_eq!(loc.height(), 40);
        assert_eq!(loc.page_index(), 2);
        assert_eq!(loc.uvs[0] >> 13, 2);
        assert_eq!(loc.uvs[2] >> 13, 2);

        loc.inset_src(2);
        assert_eq!(loc.top_left(), IPoint { x: 12, y: 22 });
        assert_eq!(loc.width(), 26);
        assert_eq!(loc.height(), 36);
        assert_eq!(loc.uvs[0] >> 13, 2);
    }

    #[test]
    fn plot_add_sub_image_swizzle_and_prepare_upload_alignment() {
        let mut counter = AtlasGenerationCounter::new();
        let mut plot = Plot::new(0, 0, &mut counter, 1, 2, 16, 16, 1);
        let mut loc = AtlasLocator::new();
        let img = vec![0xAAu8; 3 * 5];
        assert!(plot.add_sub_image(3, 5, &img, &mut loc, false));
        assert_eq!(loc.top_left(), IPoint { x: 16, y: 32 });

        // 1 bpp -> dirty_rect right=3 should be rounded up to 4-byte boundary (4).
        let (slice, rect) = plot.prepare_for_upload().expect("upload");
        assert_eq!(rect, IRect { left: 16, top: 32, right: 20, bottom: 37 });
        assert_eq!(&slice[0..3], &[0xAA, 0xAA, 0xAA]);
        assert_eq!(slice[3], 0x00);

        // 4 bpp with BGRA swizzle
        let mut plot4 = Plot::new(1, 3, &mut counter, 0, 0, 8, 8, 4);
        let mut loc4 = AtlasLocator::new();
        let px = 0x1122_3344u32.to_ne_bytes();
        assert!(plot4.add_sub_image(1, 1, &px, &mut loc4, true));
        let (slice4, rect4) = plot4.prepare_for_upload().expect("upload4");
        assert_eq!(rect4, IRect { left: 0, top: 0, right: 1, bottom: 1 });
        let got = u32::from_ne_bytes([slice4[0], slice4[1], slice4[2], slice4[3]]);
        assert_eq!(got, 0x1144_3322u32);

        let old_gen = plot4.gen_id();
        plot4.reset_rects(true, &mut counter);
        assert_ne!(plot4.gen_id(), old_gen);
        assert!(!plot4.needs_upload());
        assert!(plot4.prepare_for_upload().is_none());
    }

    #[test]
    fn bulk_use_plot_updater_dedups() {
        let mut updater = BulkUsePlotUpdater::new();
        let mut loc = AtlasLocator::new();
        loc.update_plot_locator(PlotLocator::new(1, 7, 10));
        assert!(updater.add(&loc));
        assert!(!updater.add(&loc));
        assert_eq!(updater.count(), 1);
        assert_eq!(
            updater.plots()[0],
            BulkPlotData {
                page_index: 1,
                plot_index: 7
            }
        );
        updater.reset();
        assert_eq!(updater.count(), 0);
        assert!(updater.add(&loc));
    }
}
