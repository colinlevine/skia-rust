//! Safe Rust port of `AtlasProvider.cpp`, `DrawAtlas.cpp`, `PathAtlas.cpp`,
//! `RasterPathAtlas.cpp`, `RasterPathUtils.cpp`, and `ComputePathAtlas.cpp`.

use std::sync::atomic::{AtomicU32, Ordering};

use skia_rs_geometry::{IPoint, IRect, ISize};
use skia_rs_gpu_shared::rectanizer_skyline::RectanizerSkyline;
use skia_rs_graphite_geom::rect::GraphiteRect;
use skia_rs_graphite_geom::transform::TransformType;

use crate::{
    float_floor2int, float_to_bits, grect_area, grect_as_irect, grect_round_out, grect_size,
    ipoint, irect_xywh, isize_new, prev_pow2_u32, scalar_fraction, scalar_to_fixed,
};

// ============================================================================
// AtlasProvider helpers (`AtlasProvider.cpp`)
// ============================================================================

/// Packs the 64-bit key used by `AtlasProvider::getAtlasTexture`:
/// `(width << 48) | (height << 32) | (colorType << 16) | identifier`.
#[inline]
pub const fn atlas_texture_pool_key(
    width: u16,
    height: u16,
    color_type: i32,
    identifier: u16,
) -> u64 {
    ((width as u64) << 48)
        | ((height as u64) << 32)
        | (((color_type as u64) & 0xFFFF_FFFF_FFFF_FFFF) << 16)
        | (identifier as u64)
}

// ============================================================================
// DrawAtlas constants, IDs, pixel copy, compaction & plot math (`DrawAtlas.cpp`)
// ============================================================================

/// Number of atlas-related flushes beyond which a plot is considered unused.
pub const PLOT_RECENTLY_USED_COUNT: i32 = 32;
/// Number of flushes before evicting a plot from a sparsely used last page.
pub const PLOT_USED_COUNT_BEFORE_EVICT: i32 = 8;
/// Number of flushes beyond which an atlas is considered unused.
pub const ATLAS_RECENTLY_USED_COUNT: i32 = 128;
/// Maximum number of multitexture pages (`kMaxMultitexturePages`).
pub const MAX_MULTITEXTURE_PAGES: usize = 4;

static NEXT_ATLAS_ID: AtomicU32 = AtomicU32::new(1);
static NEXT_PLOT_ID: AtomicU32 = AtomicU32::new(1);

/// Generates the next non-zero DrawAtlas ID (`DrawAtlas.cpp::next_id`).
pub fn next_atlas_id() -> u32 {
    loop {
        let id = NEXT_ATLAS_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Generates the next non-zero PlotID (`DrawAtlas::Plot::NextPlotID`).
pub fn next_plot_id() -> u32 {
    loop {
        let id = NEXT_PLOT_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Matches `DrawAtlas::Plot::NextEntryID(entryID)` for `i32`-backed EntryID.
/// Wraps `i32::MAX` -> `1` to avoid overflow and sentinel values (`-1` empty, `0` invalid).
#[inline]
pub const fn next_entry_id(entry_id: i32) -> i32 {
    if entry_id == i32::MAX {
        1
    } else {
        entry_id + 1
    }
}

/// Exact port of `DrawAtlas.cpp::copy_pixels`.
/// If `bytes_per_pixel == 4 && bgra_is_native`, performs RGBA<->BGRA byte swizzle per pixel.
pub fn copy_atlas_pixels(
    dst: &mut [u8],
    dst_row_bytes: usize,
    src: &[u8],
    src_row_bytes: usize,
    width: i32,
    height: i32,
    bytes_per_pixel: usize,
    bgra_is_native: bool,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    if bytes_per_pixel == 4 && bgra_is_native {
        for y in 0..h {
            let src_row = &src[y * src_row_bytes..y * src_row_bytes + w * 4];
            let dst_row = &mut dst[y * dst_row_bytes..y * dst_row_bytes + w * 4];
            for x in 0..w {
                let s = x * 4;
                // SkOpts::RGBA_to_BGRA swaps R (byte 0) and B (byte 2)
                dst_row[s] = src_row[s + 2];
                dst_row[s + 1] = src_row[s + 1];
                dst_row[s + 2] = src_row[s];
                dst_row[s + 3] = src_row[s + 3];
            }
        }
    } else {
        for y in 0..h {
            let src_row = &src[y * src_row_bytes..y * src_row_bytes + src_row_bytes];
            let dst_row = &mut dst[y * dst_row_bytes..y * dst_row_bytes + src_row_bytes];
            dst_row.copy_from_slice(src_row);
        }
    }
}

/// Matches `DrawAtlas::Plot::alignedDirtyRect()`.
#[inline]
pub const fn aligned_dirty_rect(dirty: IRect) -> IRect {
    IRect {
        left: dirty.left & !3,
        top: dirty.top,
        right: (dirty.right + 3) & !3,
        bottom: dirty.bottom,
    }
}

/// Matches `DrawAtlas::Plot::dataAt` byte offset calculation.
#[inline]
pub const fn plot_data_offset(local_x: i32, local_y: i32, plot_width: i32, bpp: usize) -> usize {
    bpp * ((local_y as usize) * (plot_width as usize) + (local_x as usize))
}

/// Matches `Token::inInterval(start, end)` (`src/gpu/Token.h`).
#[inline]
pub const fn token_in_interval(token: u64, start: u64, end: u64) -> bool {
    token >= start && token <= end
}

/// Per-plot metadata snapshot for pure-Rust `DrawAtlas::compact` planning.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CompactPlotState {
    pub page_index: u32,
    pub plot_index: u32,
    pub last_use_token: u64,
    pub flushes_since_last_used: i32,
}

/// Action emitted by [`plan_atlas_compaction`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CompactionAction {
    ResetFlushesSinceLastUsed { page_index: u32, plot_index: u32 },
    IncFlushesSinceLastUsed { page_index: u32, plot_index: u32 },
    EvictPlot { page_index: u32, plot_index: u32, free_data: bool },
    DeactivateLastPage,
}

/// Result of [`plan_atlas_compaction`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionPlan {
    pub new_flushes_since_last_use: i32,
    pub actions: Vec<CompactionAction>,
}

/// Pure-Rust implementation of `DrawAtlas::compact` decision logic.
/// `pages_plots` lists plots in head-to-tail order for each active page `[0..num_active_pages)`.
pub fn plan_atlas_compaction(
    pages_plots: &[Vec<CompactPlotState>],
    num_plots_per_page: u32,
    prev_flush_token: u64,
    start_token_for_next_flush: u64,
    flushes_since_last_use: i32,
) -> CompactionPlan {
    let mut actions = Vec::new();
    let num_active_pages = pages_plots.len();
    if num_active_pages < 1 {
        return CompactionPlan {
            new_flushes_since_last_use: flushes_since_last_use,
            actions,
        };
    }

    let mut atlas_used_this_flush = false;
    let mut working: Vec<Vec<CompactPlotState>> = pages_plots.to_vec();

    for page in &mut working {
        for plot in page.iter_mut() {
            if token_in_interval(
                plot.last_use_token,
                prev_flush_token,
                start_token_for_next_flush,
            ) {
                plot.flushes_since_last_used = 0;
                actions.push(CompactionAction::ResetFlushesSinceLastUsed {
                    page_index: plot.page_index,
                    plot_index: plot.plot_index,
                });
                atlas_used_this_flush = true;
            }
        }
    }

    let mut new_flushes_since_last_use = if atlas_used_this_flush {
        0
    } else {
        flushes_since_last_use + 1
    };

    if atlas_used_this_flush || new_flushes_since_last_use > ATLAS_RECENTLY_USED_COUNT {
        let mut available_plots: Vec<(u32, u32)> = Vec::new();
        let last_page_index = num_active_pages - 1;

        for page in &mut working[..last_page_index] {
            for plot in page.iter_mut() {
                if !token_in_interval(
                    plot.last_use_token,
                    prev_flush_token,
                    start_token_for_next_flush,
                ) {
                    plot.flushes_since_last_used += 1;
                    actions.push(CompactionAction::IncFlushesSinceLastUsed {
                        page_index: plot.page_index,
                        plot_index: plot.plot_index,
                    });
                }
                if plot.flushes_since_last_used > PLOT_RECENTLY_USED_COUNT {
                    available_plots.push((plot.page_index, plot.plot_index));
                }
            }
        }

        let mut used_plots: u32 = 0;
        for plot in &mut working[last_page_index] {
            if !token_in_interval(
                plot.last_use_token,
                prev_flush_token,
                start_token_for_next_flush,
            ) {
                plot.flushes_since_last_used += 1;
                actions.push(CompactionAction::IncFlushesSinceLastUsed {
                    page_index: plot.page_index,
                    plot_index: plot.plot_index,
                });
            }
            if plot.flushes_since_last_used <= PLOT_RECENTLY_USED_COUNT {
                used_plots += 1;
            } else if plot.last_use_token != 0 {
                actions.push(CompactionAction::EvictPlot {
                    page_index: plot.page_index,
                    plot_index: plot.plot_index,
                    free_data: false,
                });
            }
        }

        if !available_plots.is_empty() && used_plots > 0 && used_plots <= num_plots_per_page / 4 {
            for plot in &working[last_page_index] {
                let plot_flushes = plot.flushes_since_last_used;
                if (PLOT_USED_COUNT_BEFORE_EVICT..=PLOT_RECENTLY_USED_COUNT)
                    .contains(&plot_flushes)
                {
                    if let Some((avail_page, avail_plot)) = available_plots.pop() {
                        actions.push(CompactionAction::EvictPlot {
                            page_index: plot.page_index,
                            plot_index: plot.plot_index,
                            free_data: true,
                        });
                        actions.push(CompactionAction::EvictPlot {
                            page_index: avail_page,
                            plot_index: avail_plot,
                            free_data: false,
                        });
                        used_plots -= 1;
                    }
                    if used_plots == 0 || available_plots.is_empty() {
                        break;
                    }
                }
            }
        }

        if used_plots == 0 {
            actions.push(CompactionAction::DeactivateLastPage);
            new_flushes_since_last_use = 0;
        }
    }

    CompactionPlan {
        new_flushes_since_last_use,
        actions,
    }
}

/// Pure-Rust `DrawAtlas` plot allocator (manages skyline rectanizer, dirty rect, entries, pixel buffer).
#[derive(Clone, Debug)]
pub struct SafeAtlasPlot {
    pub plot_id: u32,
    pub plot_index: u32,
    pub page_index: i32,
    pub coord_x: i32,
    pub coord_y: i32,
    pub width: i32,
    pub height: i32,
    pub bpp: usize,
    pub last_use_token: u64,
    pub flushes_since_last_used: i32,
    pub dirty_rect: IRect,
    pub is_full: bool,
    prev_entry_id: i32,
    rectanizer: RectanizerSkyline,
    entries: Vec<(i32, IRect)>,
    data: Option<Vec<u8>>,
}

impl SafeAtlasPlot {
    pub fn new(
        page_index: i32,
        coord_x: i32,
        coord_y: i32,
        plot_index: u32,
        width: i32,
        height: i32,
        bpp: usize,
    ) -> Self {
        Self {
            plot_id: next_plot_id(),
            plot_index,
            page_index,
            coord_x,
            coord_y,
            width,
            height,
            bpp,
            last_use_token: 0,
            flushes_since_last_used: 0,
            dirty_rect: IRect::make_empty(),
            is_full: false,
            prev_entry_id: 0,
            rectanizer: RectanizerSkyline::new(width, height),
            entries: Vec::new(),
            data: None,
        }
    }

    #[inline]
    pub fn top_left_in_atlas(&self) -> IPoint {
        ipoint(self.coord_x * self.width, self.coord_y * self.height)
    }

    #[inline]
    pub fn row_bytes(&self) -> usize {
        self.bpp * (self.width as usize)
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.rectanizer.percent_full() == 0.0
    }

    #[inline]
    pub fn needs_upload(&self) -> bool {
        !self.dirty_rect.is_empty()
    }

    pub fn add_rect(
        &mut self,
        w: i32,
        h: i32,
        image: Option<&[u8]>,
        bgra_is_native: bool,
    ) -> Option<(i32, IPoint)> {
        let (lx, ly) = self.rectanizer.add_rect(w, h)?;
        let local_x = lx as i32;
        let local_y = ly as i32;
        self.prev_entry_id = next_entry_id(self.prev_entry_id);
        let local_rect = irect_xywh(local_x, local_y, w, h);
        self.entries.push((self.prev_entry_id, local_rect));

        if let Some(src) = image {
            let row_bytes = self.row_bytes();
            let bpp = self.bpp;
            let total = row_bytes * (self.height as usize);
            let buf = self.data.get_or_insert_with(|| vec![0u8; total]);
            let off = plot_data_offset(local_x, local_y, self.width, bpp);
            copy_atlas_pixels(
                &mut buf[off..],
                row_bytes,
                src,
                (w as usize) * bpp,
                w,
                h,
                bpp,
                bgra_is_native,
            );
        }

        if self.dirty_rect.is_empty() {
            self.dirty_rect = local_rect;
        } else {
            self.dirty_rect = IRect::from_ltrb(
                self.dirty_rect.left.min(local_rect.left),
                self.dirty_rect.top.min(local_rect.top),
                self.dirty_rect.right.max(local_rect.right),
                self.dirty_rect.bottom.max(local_rect.bottom),
            );
        }

        let abs = self.top_left_in_atlas();
        Some((self.prev_entry_id, ipoint(local_x + abs.x, local_y + abs.y)))
    }

    pub fn entry_atlas_rect(&self, entry_id: i32) -> Option<IRect> {
        let (_, r) = self.entries.iter().find(|(id, _)| *id == entry_id)?;
        let tl = self.top_left_in_atlas();
        Some(IRect::from_ltrb(
            r.left + tl.x,
            r.top + tl.y,
            r.right + tl.x,
            r.bottom + tl.y,
        ))
    }

    pub fn prepare_for_upload(&mut self) -> Option<(usize, IRect)> {
        if self.dirty_rect.is_empty() || self.data.is_none() {
            return None;
        }
        let aligned = aligned_dirty_rect(self.dirty_rect);
        let offset =
            self.row_bytes() * (aligned.top as usize) + self.bpp * (aligned.left as usize);
        let tl = self.top_left_in_atlas();
        let offset_rect = IRect::from_ltrb(
            aligned.left + tl.x,
            aligned.top + tl.y,
            aligned.right + tl.x,
            aligned.bottom + tl.y,
        );
        self.dirty_rect = IRect::make_empty();
        self.is_full = false;
        Some((offset, offset_rect))
    }

    pub fn recycle(&mut self, free_data: bool) {
        self.entries.clear();
        self.rectanizer.reset();
        self.plot_id = next_plot_id();
        self.last_use_token = 0;
        self.flushes_since_last_used = 0;
        self.dirty_rect = IRect::make_empty();
        self.is_full = false;
        if free_data {
            self.data = None;
        } else if let Some(buf) = &mut self.data {
            buf.fill(0);
        }
    }
}

// ============================================================================
// PathAtlas & RasterPathAtlas (`PathAtlas.cpp`, `RasterPathAtlas.cpp`)
// ============================================================================

/// Minimum atlas texture size (`PathAtlas.cpp::kMinAtlasTextureSize`).
pub const MIN_PATH_ATLAS_TEXTURE_SIZE: i32 = 512;
/// Default raster path atlas dimension (`RasterPathAtlas.cpp::kDefaultAtlasDim`).
pub const DEFAULT_RASTER_ATLAS_DIM: u32 = 2048;
/// Small path plot width/height (`RasterPathAtlas.cpp`).
pub const SMALL_PATH_PLOT_WIDTH: u32 = 512;
pub const SMALL_PATH_PLOT_HEIGHT: u32 = 256;
/// Maximum width/height to qualify for small path atlas (`RasterPathAtlas.cpp::kMaxSmallPathSize`).
pub const MAX_SMALL_PATH_SIZE: i32 = 162;

/// Computes clamped power-of-two `PathAtlas` dimensions (`PathAtlas::PathAtlas`).
#[inline]
pub fn compute_path_atlas_dimensions(
    requested_width: u32,
    requested_height: u32,
    max_path_atlas_texture_size: i32,
    max_texture_size: i32,
) -> (u32, u32) {
    let mut max_tex = max_path_atlas_texture_size.max(MIN_PATH_ATLAS_TEXTURE_SIZE);
    max_tex = max_tex.min(max_texture_size);
    let max_tex_u32 = max_tex.max(0) as u32;
    let w = prev_pow2_u32(requested_width.min(max_tex_u32));
    let h = prev_pow2_u32(requested_height.min(max_tex_u32));
    (w, h)
}

/// Mask bounds and origin computed by `PathAtlas::addShape`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PathMaskBoundsResult {
    pub mask_bounds: IRect,
    pub mask_size: ISize,
    pub clipped_mask_origin: IPoint,
}

/// Exact port of the bounds calculation in `PathAtlas::addShape`.
pub fn compute_path_mask_bounds(
    transformed_shape_bounds: GraphiteRect,
    scissor: IRect,
) -> Option<PathMaskBoundsResult> {
    let scissor_rect = GraphiteRect::new(
        scissor.left as f32,
        scissor.top as f32,
        scissor.right as f32,
        scissor.bottom as f32,
    );
    let mut mask_bounds = transformed_shape_bounds.make_intersect(scissor_rect);
    if mask_bounds.is_empty_negative_or_nan() {
        return None;
    }

    let mask_area = grect_area(mask_bounds);
    let shape_area = grect_area(transformed_shape_bounds);
    if mask_area >= 0.8f32 * shape_area {
        mask_bounds = transformed_shape_bounds;
    }

    let i_mask_bounds = grect_as_irect(grect_round_out(mask_bounds));
    let i_shape_bounds = grect_as_irect(grect_round_out(transformed_shape_bounds));
    let clipped_mask_origin = ipoint(
        i_mask_bounds.left - i_shape_bounds.left,
        i_mask_bounds.top - i_shape_bounds.top,
    );

    Some(PathMaskBoundsResult {
        mask_bounds: i_mask_bounds,
        mask_size: isize_new(i_mask_bounds.width(), i_mask_bounds.height()),
        clipped_mask_origin,
    })
}

/// Checks if a raster path qualifies for the small-path atlas (`RasterPathAtlas::onAddShape`).
#[inline]
pub fn is_small_raster_path(mask_bounds: IRect) -> bool {
    mask_bounds.width() <= MAX_SMALL_PATH_SIZE && mask_bounds.height() <= MAX_SMALL_PATH_SIZE
}

// ============================================================================
// RasterPathUtils key generation (`RasterPathUtils.cpp`)
// ============================================================================

/// Exact port of `RasterPathUtils.cpp::add_transform_key`.
/// Returns `(matrix_2x2_bits: [sx, sy, kx, ky], frac_bits)`.
#[inline]
pub fn encode_transform_key(
    sx: f32,
    sy: f32,
    kx: f32,
    ky: f32,
    tx: f32,
    ty: f32,
    ignore_frac_translate: bool,
) -> ([u32; 4], u32) {
    let (frac_x, frac_y) = if ignore_frac_translate {
        (0u32, 0u32)
    } else {
        let fx = (scalar_to_fixed(scalar_fraction(tx)) as u32) & 0x0000_FF00;
        let fy = (scalar_to_fixed(scalar_fraction(ty)) as u32) & 0x0000_FF00;
        (fx, fy)
    };
    let words = [
        float_to_bits(sx),
        float_to_bits(sy),
        float_to_bits(kx),
        float_to_bits(ky),
    ];
    let frac_bits = frac_x | (frac_y >> 8);
    (words, frac_bits)
}

/// Exact port of the header words generated by `GeneratePathMaskKey` (`RasterPathUtils.cpp`).
/// Matches `SkStrokeRec::Style`: `kHairline = 0, kFill = 1, kStroke = 2, kStrokeAndFill = 3`.
/// Returns the `styleKeySize` header words (8 for hairline/fill, 10 for stroke/stroke-and-fill)
/// that precede `shape.writeKey(&builder[styleKeySize], false)`.
pub fn build_path_mask_key_header(
    mask_origin: IPoint,
    mask_size: ISize,
    sx: f32,
    sy: f32,
    kx: f32,
    ky: f32,
    tx: f32,
    ty: f32,
    stroke_style: u32,
    cap: u32,
    join: u32,
    stroke_width: f32,
    stroke_miter: f32,
    ignore_frac_translate: bool,
) -> Vec<u32> {
    let is_hairline = stroke_style == 0;
    let is_fill = stroke_style == 1;
    let style_key_size: usize = if !is_hairline && !is_fill { 10 } else { 8 };
    let mut header = vec![0u32; style_key_size];

    header[0] = mask_origin.x as u32;
    header[1] = mask_origin.y as u32;
    header[2] = (mask_size.width as u32) | ((mask_size.height as u32) << 16);

    let (xform_words, frac_bits) =
        encode_transform_key(sx, sy, kx, ky, tx, ty, ignore_frac_translate);
    header[3] = xform_words[0];
    header[4] = xform_words[1];
    header[5] = xform_words[2];
    header[6] = xform_words[3];

    let mut style_bits = stroke_style;
    if !is_fill {
        style_bits |= cap << 2;
        style_bits |= join << 4;
        // NOTE: Matches C++ upstream behavior verbatim: for hairline (style_key_size == 8),
        // builder[7] and builder[8] are written ONLY when !is_fill, wait — in C++:
        //   if (!strokeRec.isFillStyle()) {
        //       styleBits |= (strokeRec.getCap() << 2);
        //       styleBits |= (strokeRec.getJoin() << 4);
        //       builder[7] = SkFloat2Bits(strokeRec.getWidth());
        //       builder[8] = SkFloat2Bits(strokeRec.getMiter());
        //   }
        //   builder[styleKeySize - 1] = fracBits | (styleBits << 16);
        // Wait: for hairline, style_key_size is 8, so writing header[8] would overwrite
        // shape key word 0 in C++ only if hairline wasn't fill. For safe Rust, only write
        // width & miter into indices 7, 8 when style_key_size == 10 (i.e. !is_hairline && !is_fill),
        // and for hairline header[7] is overwritten immediately by `header[style_key_size - 1]`.
        if !is_hairline {
            header[7] = float_to_bits(stroke_width);
            header[8] = float_to_bits(stroke_miter);
        }
    }
    header[style_key_size - 1] = frac_bits | (style_bits << 16);
    header
}

/// Element summary passed to [`plan_clip_mask_key`] (`GenerateClipMaskKey`).
#[derive(Copy, Clone, Debug)]
pub struct ClipKeyElementInput {
    pub transform_type: TransformType,
    pub mapped_bounds: GraphiteRect,
    pub sx: f32,
    pub sy: f32,
    pub kx: f32,
    pub ky: f32,
    pub tx: f32,
    pub ty: f32,
    pub op: u32,
    pub shape_key_size: u16,
}

/// Output of [`plan_clip_mask_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipMaskKeyPlan {
    pub uses_path_key: bool,
    pub key_bounds: IRect,
    pub total_key_size: u16,
    /// Per-element 7-word transform/op/rel-origin header (when `uses_path_key == true`).
    pub element_headers: Vec<[u32; 7]>,
    /// Optional 2-word packed bounds tail (when `uses_path_key && include_bounds`).
    pub packed_bounds: Option<[u32; 2]>,
}

/// Maximum number of clip elements eligible for a path-based clip mask key.
pub const MAX_SHAPE_COUNT_FOR_CLIP_KEY: usize = 2;

/// Exact port of `GenerateClipMaskKey` header/bounds planning in `RasterPathUtils.cpp`.
pub fn plan_clip_mask_key(
    elements: &[ClipKeyElementInput],
    mask_device_bounds: IRect,
    include_bounds: bool,
    ignore_frac_translate: bool,
) -> ClipMaskKeyPlan {
    if elements.len() <= MAX_SHAPE_COUNT_FOR_CLIP_KEY {
        let mut unclipped_bounds = GraphiteRect::infinite_inverted();
        let mut can_use_path_key = true;
        for elem in elements {
            if elem.transform_type as u8 >= TransformType::Perspective as u8 {
                can_use_path_key = false;
                break;
            }
            unclipped_bounds = unclipped_bounds.make_join(elem.mapped_bounds);
        }

        let mask_origin_x = float_floor2int(unclipped_bounds.left());
        let mask_origin_y = float_floor2int(unclipped_bounds.top());
        let path_key_bounds = IRect::from_ltrb(
            mask_device_bounds.left.wrapping_sub(mask_origin_x),
            mask_device_bounds.top.wrapping_sub(mask_origin_y),
            mask_device_bounds.right.wrapping_sub(mask_origin_x),
            mask_device_bounds.bottom.wrapping_sub(mask_origin_y),
        );

        let fits_i16 = |v: i32| v >= i16::MIN as i32 && v <= i16::MAX as i32;
        if can_use_path_key
            && fits_i16(path_key_bounds.left)
            && fits_i16(path_key_bounds.top)
            && fits_i16(path_key_bounds.right)
            && fits_i16(path_key_bounds.bottom)
        {
            const XFORM_KEY_SIZE: u16 = 7;
            let mut key_size: u16 = if include_bounds { 2 } else { 0 };
            let mut element_headers = Vec::with_capacity(elements.len());
            for elem in elements {
                key_size += XFORM_KEY_SIZE + elem.shape_key_size;
                let (xform_words, frac_bits) = encode_transform_key(
                    elem.sx,
                    elem.sy,
                    elem.kx,
                    elem.ky,
                    elem.tx,
                    elem.ty,
                    ignore_frac_translate,
                );
                let rel_x = (float_floor2int(elem.tx) as u32).wrapping_sub(mask_origin_x as u32);
                let rel_y = (float_floor2int(elem.ty) as u32).wrapping_sub(mask_origin_y as u32);
                element_headers.push([
                    xform_words[0],
                    xform_words[1],
                    xform_words[2],
                    xform_words[3],
                    frac_bits | (elem.op << 16),
                    rel_x,
                    rel_y,
                ]);
            }

            let packed_bounds = if include_bounds {
                let pack = |lo: i32, hi: i32| -> u32 {
                    ((lo as i16 as u16) as u32) | (((hi as i16 as u16) as u32) << 16)
                };
                Some([
                    pack(path_key_bounds.left, path_key_bounds.top),
                    pack(path_key_bounds.right, path_key_bounds.bottom),
                ])
            } else {
                None
            };

            return ClipMaskKeyPlan {
                uses_path_key: true,
                key_bounds: path_key_bounds,
                total_key_size: key_size,
                element_headers,
                packed_bounds,
            };
        }
    }

    ClipMaskKeyPlan {
        uses_path_key: false,
        key_bounds: IRect::make_empty(),
        total_key_size: 1,
        element_headers: Vec::new(),
        packed_bounds: None,
    }
}

// ============================================================================
// ComputePathAtlas (`ComputePathAtlas.cpp`)
// ============================================================================

pub const COMPUTE_ATLAS_DIM: u16 = 4096;
pub const COMPUTE_BBOX_AREA_THRESHOLD: f32 = (1024 * 512) as f32;
pub const COMPUTE_COORDINATE_THRESHOLD: f32 = 1e10;

/// Exact port of `ComputePathAtlas::isSuitableForAtlasing`.
pub fn is_suitable_for_compute_atlasing(
    atlas_width: u32,
    atlas_height: u32,
    transformed_shape_bounds: GraphiteRect,
    clip_bounds: GraphiteRect,
) -> bool {
    let shape_bounds = grect_round_out(transformed_shape_bounds);
    let mask_bounds = shape_bounds.make_intersect(clip_bounds);
    let mask_size = grect_size(mask_bounds);
    let width = mask_size[0];
    let height = mask_size[1];

    if width > (atlas_width as f32) || height > (atlas_height as f32) {
        return false;
    }
    if width * height > COMPUTE_BBOX_AREA_THRESHOLD {
        return false;
    }
    let unclipped_size = grect_size(shape_bounds);
    if unclipped_size[0].abs() > COMPUTE_COORDINATE_THRESHOLD
        || unclipped_size[1].abs() > COMPUTE_COORDINATE_THRESHOLD
    {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_pool_key_and_ids() {
        let key = atlas_texture_pool_key(2048, 1024, 4, 7);
        assert_eq!(key >> 48, 2048);
        assert_eq!((key >> 32) & 0xFFFF, 1024);
        assert_eq!((key >> 16) & 0xFFFF, 4);
        assert_eq!(key & 0xFFFF, 7);

        assert_ne!(next_atlas_id(), 0);
        assert_ne!(next_plot_id(), 0);
        assert_eq!(next_entry_id(0), 1);
        assert_eq!(next_entry_id(i32::MAX), 1);
    }

    #[test]
    fn copy_pixels_bgra_swizzle_and_memcpy() {
        let src = [10u8, 20, 30, 255, 40, 50, 60, 128];
        let mut dst = [0u8; 8];
        copy_atlas_pixels(&mut dst, 8, &src, 8, 2, 1, 4, true);
        assert_eq!(dst, [30, 20, 10, 255, 60, 50, 40, 128]);

        let mut dst2 = [0u8; 8];
        copy_atlas_pixels(&mut dst2, 8, &src, 8, 2, 1, 4, false);
        assert_eq!(dst2, src);
    }

    #[test]
    fn safe_atlas_plot_add_upload_recycle() {
        let mut plot = SafeAtlasPlot::new(0, 1, 2, 3, 64, 64, 1);
        assert!(plot.is_empty());
        let pixels = vec![0xABu8; 9 * 5];
        let (entry_id, abs_pos) = plot.add_rect(9, 5, Some(&pixels), false).unwrap();
        assert_eq!(entry_id, 1);
        assert_eq!(abs_pos, ipoint(64, 128));
        assert!(plot.needs_upload());
        assert_eq!(
            plot.entry_atlas_rect(entry_id),
            Some(irect_xywh(64, 128, 9, 5))
        );

        let (offset, upload_rect) = plot.prepare_for_upload().unwrap();
        assert_eq!(offset, 0);
        // right=9 aligns up to 12
        assert_eq!(upload_rect, IRect::from_ltrb(64, 128, 76, 133));
        assert!(!plot.needs_upload());

        let old_id = plot.plot_id;
        plot.recycle(false);
        assert_ne!(plot.plot_id, old_id);
        assert!(plot.is_empty());
    }

    #[test]
    fn compaction_deactivates_unused_last_page() {
        let pages = vec![
            vec![CompactPlotState {
                page_index: 0,
                plot_index: 0,
                last_use_token: 10,
                flushes_since_last_used: 0,
            }],
            vec![CompactPlotState {
                page_index: 1,
                plot_index: 0,
                last_use_token: 1,
                flushes_since_last_used: 40,
            }],
        ];
        let plan = plan_atlas_compaction(&pages, 4, 10, 11, 0);
        assert_eq!(plan.new_flushes_since_last_use, 0);
        assert!(plan.actions.contains(&CompactionAction::DeactivateLastPage));
    }

    #[test]
    fn path_atlas_bounds_and_small_check() {
        assert_eq!(compute_path_atlas_dimensions(2048, 2048, 1024, 4096), (1024, 1024));
        assert_eq!(compute_path_atlas_dimensions(2048, 2048, 256, 4096), (512, 512));

        let shape = GraphiteRect::new(10.2, 20.4, 110.8, 120.6);
        // Clip excludes < 20% -> keeps full transformed shape bounds
        let res = compute_path_mask_bounds(shape, IRect::from_ltrb(15, 20, 120, 130)).unwrap();
        assert_eq!(res.mask_bounds, IRect::from_ltrb(10, 20, 111, 121));
        assert_eq!(res.clipped_mask_origin, ipoint(0, 0));
        assert!(is_small_raster_path(res.mask_bounds));
    }

    #[test]
    fn path_and_clip_key_generation() {
        let hdr = build_path_mask_key_header(
            ipoint(5, -3),
            isize_new(100, 50),
            1.0,
            1.0,
            0.0,
            0.0,
            12.25,
            34.5,
            2, // stroke
            1, // round cap
            2, // bevel join
            3.5,
            4.0,
            false,
        );
        assert_eq!(hdr.len(), 10);
        assert_eq!(hdr[0], 5);
        assert_eq!(hdr[1], (-3i32) as u32);
        assert_eq!(hdr[2], 100 | (50 << 16));
        assert_eq!(hdr[7], 3.5f32.to_bits());
        assert_eq!(hdr[8], 4.0f32.to_bits());

        let elems = [ClipKeyElementInput {
            transform_type: TransformType::Identity,
            mapped_bounds: GraphiteRect::new(10.0, 20.0, 110.0, 120.0),
            sx: 1.0,
            sy: 1.0,
            kx: 0.0,
            ky: 0.0,
            tx: 10.5,
            ty: 20.25,
            op: 1,
            shape_key_size: 4,
        }];
        let plan = plan_clip_mask_key(&elems, IRect::from_ltrb(10, 20, 80, 90), true, false);
        assert!(plan.uses_path_key);
        assert_eq!(plan.key_bounds, IRect::from_ltrb(0, 0, 70, 70));
        assert_eq!(plan.total_key_size, 7 + 4 + 2);
        assert!(plan.packed_bounds.is_some());
    }

    #[test]
    fn compute_atlas_suitability() {
        let clip = GraphiteRect::new(0.0, 0.0, 4096.0, 4096.0);
        assert!(is_suitable_for_compute_atlasing(
            4096,
            4096,
            GraphiteRect::new(0.0, 0.0, 512.0, 512.0),
            clip
        ));
        // Exceeds kBboxAreaThreshold (1024 * 512)
        assert!(!is_suitable_for_compute_atlasing(
            4096,
            4096,
            GraphiteRect::new(0.0, 0.0, 1024.0, 1024.0),
            clip
        ));
        // Exceeds kCoordinateThreshold
        assert!(!is_suitable_for_compute_atlasing(
            4096,
            4096,
            GraphiteRect::new(0.0, 0.0, 2e10, 10.0),
            clip
        ));
    }
}
