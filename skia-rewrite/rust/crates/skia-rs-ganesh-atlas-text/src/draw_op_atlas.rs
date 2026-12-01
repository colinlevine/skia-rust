//! Safe Rust port of `src/gpu/ganesh/GrDrawOpAtlas.cpp` and `src/gpu/ganesh/GrDrawOpAtlas.h`.

use crate::atlas_types::{
    AtlasGenerationCounter, AtlasLocator, BulkUsePlotUpdater, Plot, PlotLocator, Token,
    MAX_MULTITEXTURE_PAGES, MAX_PLOTS,
};
use skia_rs_geometry::{IPoint, ISize};
use skia_rs_gpu_text::GpuMaskFormat;

/// Maximum atlas texture dimension (matches `GrDrawOpAtlasConfig::kMaxAtlasDim`).
pub const MAX_ATLAS_DIM: i32 = 2048;

/// Number of atlas-related flushes beyond which a plot is considered unused.
pub const PLOT_RECENTLY_USED_COUNT: i32 = 32;

/// Number of flushes beyond which an inactive atlas still attempts compaction.
pub const ATLAS_RECENTLY_USED_COUNT: i32 = 128;

/// Mirrors `GrDrawOpAtlas::ErrorCode`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AtlasErrorCode {
    Error = 0,
    Succeeded = 1,
    TryAgain = 2,
}

/// Mirrors `GrDrawOpAtlas::AllowMultitexturing`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AllowMultitexturing {
    No = 0,
    Yes = 1,
}

impl AllowMultitexturing {
    #[inline]
    pub const fn max_pages(self) -> u32 {
        match self {
            Self::Yes => MAX_MULTITEXTURE_PAGES as u32,
            Self::No => 1,
        }
    }
}

/// Mirrors `GrDrawOpAtlasConfig`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawOpAtlasConfig {
    pub argb_dimensions: ISize,
    pub max_texture_size: i32,
}

impl DrawOpAtlasConfig {
    const ARGB_DIMENSIONS: [ISize; 6] = [
        ISize { width: 256, height: 256 },   // maxBytes < 2^19
        ISize { width: 512, height: 256 },   // 2^19 <= maxBytes < 2^20
        ISize { width: 512, height: 512 },   // 2^20 <= maxBytes < 2^21
        ISize { width: 1024, height: 512 },  // 2^21 <= maxBytes < 2^22
        ISize { width: 1024, height: 1024 }, // 2^22 <= maxBytes < 2^23
        ISize { width: 2048, height: 1024 }, // 2^23 <= maxBytes
    ];

    /// Mirrors `GrDrawOpAtlasConfig::GrDrawOpAtlasConfig(int maxTextureSize, size_t maxBytes)`.
    pub fn new(max_texture_size: i32, max_bytes: usize) -> Self {
        let shifted = max_bytes >> 18;
        let max_idx = (Self::ARGB_DIMENSIONS.len() - 1) as i32;
        let index = if shifted > 0 {
            (shifted.ilog2() as i32).clamp(0, max_idx) as usize
        } else {
            0
        };

        let dim = Self::ARGB_DIMENSIONS[index];
        debug_assert!(dim.width <= MAX_ATLAS_DIM);
        debug_assert!(dim.height <= MAX_ATLAS_DIM);

        Self {
            argb_dimensions: ISize {
                width: dim.width.min(max_texture_size),
                height: dim.height.min(max_texture_size),
            },
            max_texture_size: max_texture_size.min(MAX_ATLAS_DIM),
        }
    }

    /// Mirrors `GrDrawOpAtlasConfig::GrDrawOpAtlasConfig()` (minimum-sized test config).
    pub fn min_for_testing() -> Self {
        Self::new(MAX_ATLAS_DIM, 0)
    }

    /// Mirrors `GrDrawOpAtlasConfig::atlasDimensions(skgpu::MaskFormat)`.
    pub fn atlas_dimensions(&self, mask_format: GpuMaskFormat) -> ISize {
        if mask_format == GpuMaskFormat::A8 {
            ISize {
                width: (2 * self.argb_dimensions.width).min(self.max_texture_size),
                height: (2 * self.argb_dimensions.height).min(self.max_texture_size),
            }
        } else {
            self.argb_dimensions
        }
    }

    /// Mirrors `GrDrawOpAtlasConfig::plotDimensions(skgpu::MaskFormat)`.
    pub fn plot_dimensions(&self, mask_format: GpuMaskFormat) -> ISize {
        if mask_format == GpuMaskFormat::A8 {
            let atlas_dims = self.atlas_dimensions(mask_format);
            let plot_width = if atlas_dims.width >= 2048 { 512 } else { 256 };
            let plot_height = if atlas_dims.height >= 2048 { 512 } else { 256 };
            ISize {
                width: plot_width,
                height: plot_height,
            }
        } else {
            ISize {
                width: 256,
                height: 256,
            }
        }
    }
}

/// Validates that `atlas_locator.plot_index()` matches its top-left coordinate within the
/// `(texture_width / plot_width) x (texture_height / plot_height)` plot grid.
/// Mirrors `GrDrawOpAtlas::validate`.
#[inline]
pub const fn validate_atlas_locator(
    texture_width: i32,
    texture_height: i32,
    plot_width: i32,
    plot_height: i32,
    plot_index: u32,
    top_left: IPoint,
) -> bool {
    if plot_width <= 0 || plot_height <= 0 {
        return false;
    }
    let num_plots_x = texture_width / plot_width;
    let num_plots_y = texture_height / plot_height;
    let plot_x = top_left.x / plot_width;
    let plot_y = top_left.y / plot_height;
    let expected = (num_plots_y - plot_y - 1) * num_plots_x + (num_plots_x - plot_x - 1);
    (plot_index as i32) == expected
}

/// Computes the number of plots in an atlas page grid.
#[inline]
pub const fn compute_num_plots(
    texture_width: i32,
    texture_height: i32,
    plot_width: i32,
    plot_height: i32,
) -> u32 {
    if plot_width <= 0 || plot_height <= 0 {
        return 0;
    }
    let nx = texture_width / plot_width;
    let ny = texture_height / plot_height;
    debug_assert!(nx * ny <= MAX_PLOTS as i32);
    debug_assert!(plot_width * nx == texture_width);
    debug_assert!(plot_height * ny == texture_height);
    (nx * ny) as u32
}

/// Decision produced when all currently active pages failed direct subimage insertion in
/// `GrDrawOpAtlas::addToAtlas`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum EvictionActionKind {
    /// Unrecoverable error (e.g., dimensions exceed plot or no active pages).
    Error = 0,
    /// Evict the LRU tail plot of `page_index` (already flushed) and ASAP-upload into it.
    EvictFlushed = 1,
    /// Activate a new page (`num_active_pages < max_pages`) and upload into it.
    ActivateNewPage = 2,
    /// Clone & inline-upload into the LRU tail plot of `page_index` (not used in current draw).
    InlineUpload = 3,
    /// Every LRU tail plot is referenced by the current draw; caller must flush and retry.
    TryAgain = 4,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EvictionDecision {
    pub kind: EvictionActionKind,
    pub page_index: u32,
}

/// Mirrors the fallback eviction / page-activation / inline-upload selection logic in
/// `GrDrawOpAtlas::addToAtlas` after all active pages failed `uploadToPage`.
pub fn select_eviction_action(
    num_active_pages: u32,
    max_pages: u32,
    tail_last_use_tokens: &[Token],
    next_flush_token: Token,
    next_draw_token: Token,
) -> EvictionDecision {
    let active = num_active_pages as usize;
    debug_assert!(tail_last_use_tokens.len() >= active);

    if num_active_pages == max_pages {
        for page_idx in 0..active {
            if tail_last_use_tokens[page_idx] < next_flush_token {
                return EvictionDecision {
                    kind: EvictionActionKind::EvictFlushed,
                    page_index: page_idx as u32,
                };
            }
        }
    } else {
        return EvictionDecision {
            kind: EvictionActionKind::ActivateNewPage,
            page_index: num_active_pages,
        };
    }

    if num_active_pages == 0 {
        return EvictionDecision {
            kind: EvictionActionKind::Error,
            page_index: 0,
        };
    }

    // Reverse page order for inline uploads to counterbalance forward order above.
    for page_idx in (0..active).rev() {
        if tail_last_use_tokens[page_idx] != next_draw_token {
            return EvictionDecision {
                kind: EvictionActionKind::InlineUpload,
                page_index: page_idx as u32,
            };
        }
    }

    EvictionDecision {
        kind: EvictionActionKind::TryAgain,
        page_index: 0,
    }
}

/// Per-plot metadata passed in LRU head-to-tail order for `compute_compaction_plan`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CompactPlotMeta {
    pub page_index: u32,
    pub plot_index: u32,
    pub last_use_token: u64,
    pub flushes_since_last_use: i32,
}

/// A plot selected for eviction (`processEvictionAndResetRects`) during compaction.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CompactEviction {
    pub page_index: u32,
    pub plot_index: u32,
}

/// Result of `compute_compaction_plan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactionPlan {
    pub new_flushes_since_last_use: i32,
    pub new_prev_flush_token: Token,
    pub deactivate_last_page: bool,
    pub evictions: Vec<CompactEviction>,
}

/// Exact safe Rust port of `GrDrawOpAtlas::compact(skgpu::Token startTokenForNextFlush)`.
///
/// `plots_in_lru_order` must contain all plots across pages `0..num_active_pages`, grouped by
/// ascending `page_index` with `num_plots_per_page` entries per page in MRU->LRU (`head` to `tail`)
/// order. Each entry's `flushes_since_last_use` is updated in-place to match C++ state.
pub fn compute_compaction_plan(
    num_active_pages: u32,
    num_plots_per_page: u32,
    prev_flush_token: Token,
    start_token_for_next_flush: Token,
    mut flushes_since_last_use: i32,
    plots_in_lru_order: &mut [CompactPlotMeta],
) -> CompactionPlan {
    if num_active_pages < 1 {
        return CompactionPlan {
            new_flushes_since_last_use: flushes_since_last_use,
            new_prev_flush_token: start_token_for_next_flush,
            deactivate_last_page: false,
            evictions: Vec::new(),
        };
    }

    let n_pages = num_active_pages as usize;
    let n_plots = num_plots_per_page as usize;
    debug_assert_eq!(plots_in_lru_order.len(), n_pages * n_plots);

    // Pass 1: For all plots, reset flushes_since_last_use if used this flush.
    let mut atlas_used_this_flush = false;
    for meta in plots_in_lru_order.iter_mut() {
        let tok = Token::new(meta.last_use_token);
        if tok.in_interval(prev_flush_token, start_token_for_next_flush) {
            meta.flushes_since_last_use = 0;
            atlas_used_this_flush = true;
        }
    }

    if atlas_used_this_flush {
        flushes_since_last_use = 0;
    } else {
        flushes_since_last_use += 1;
    }

    let mut evictions = Vec::new();
    let mut deactivate_last_page = false;

    if atlas_used_this_flush || flushes_since_last_use > ATLAS_RECENTLY_USED_COUNT {
        let last_page_idx = n_pages - 1;
        let mut available_plots: Vec<CompactEviction> = Vec::new();

        // Pages 0 .. last_page_idx: update unused counts and collect available plots.
        for page_idx in 0..last_page_idx {
            let start = page_idx * n_plots;
            let end = start + n_plots;
            for meta in &mut plots_in_lru_order[start..end] {
                let tok = Token::new(meta.last_use_token);
                if !tok.in_interval(prev_flush_token, start_token_for_next_flush) {
                    meta.flushes_since_last_use += 1;
                }
                if meta.flushes_since_last_use > PLOT_RECENTLY_USED_COUNT {
                    available_plots.push(CompactEviction {
                        page_index: meta.page_index,
                        plot_index: meta.plot_index,
                    });
                }
            }
        }

        // Last page: count recently used plots and evict aged-out plots.
        let last_start = last_page_idx * n_plots;
        let last_end = last_start + n_plots;
        let mut used_plots: u32 = 0;
        for meta in &mut plots_in_lru_order[last_start..last_end] {
            let tok = Token::new(meta.last_use_token);
            if !tok.in_interval(prev_flush_token, start_token_for_next_flush) {
                meta.flushes_since_last_use += 1;
            }
            if meta.flushes_since_last_use <= PLOT_RECENTLY_USED_COUNT {
                used_plots += 1;
            } else if tok != Token::INVALID {
                evictions.push(CompactEviction {
                    page_index: meta.page_index,
                    plot_index: meta.plot_index,
                });
            }
        }

        // If recently used plots on last page <= num_plots / 4 and earlier pages have room,
        // migrate by evicting both the last-page plot and an available earlier-page plot.
        if !available_plots.is_empty() && used_plots > 0 && used_plots <= num_plots_per_page / 4 {
            for meta in &plots_in_lru_order[last_start..last_end] {
                if meta.flushes_since_last_use <= PLOT_RECENTLY_USED_COUNT {
                    if let Some(avail) = available_plots.pop() {
                        evictions.push(CompactEviction {
                            page_index: meta.page_index,
                            plot_index: meta.plot_index,
                        });
                        evictions.push(avail);
                        used_plots -= 1;
                    }
                    if used_plots == 0 || available_plots.is_empty() {
                        break;
                    }
                }
            }
        }

        if used_plots == 0 {
            deactivate_last_page = true;
            flushes_since_last_use = 0;
        }
    }

    CompactionPlan {
        new_flushes_since_last_use: flushes_since_last_use,
        new_prev_flush_token: start_token_for_next_flush,
        deactivate_last_page,
        evictions,
    }
}

/// Complete safe Rust `DrawOpAtlas` page & LRU state model (for standalone Rust usage and tests).
#[derive(Clone, Debug)]
pub struct DrawOpAtlasPage {
    pub plots: Vec<Plot>,
    /// Plot indices ordered MRU (front) to LRU (back).
    pub lru_order: Vec<usize>,
}

impl DrawOpAtlasPage {
    pub fn new(
        page_index: u32,
        num_plots_x: i32,
        num_plots_y: i32,
        plot_width: i32,
        plot_height: i32,
        bpp: usize,
        gen_counter: &mut AtlasGenerationCounter,
    ) -> Self {
        let total = (num_plots_x * num_plots_y) as usize;
        let mut plots = Vec::with_capacity(total);
        let mut lru_order = Vec::with_capacity(total);

        let mut r = 0;
        for y in (0..num_plots_y).rev() {
            let mut c = 0;
            for x in (0..num_plots_x).rev() {
                let plot_index = (r * num_plots_x + c) as u32;
                plots.push(Plot::new(
                    page_index,
                    plot_index,
                    gen_counter,
                    x,
                    y,
                    plot_width,
                    plot_height,
                    bpp,
                ));
                // Matches `fPlotList.addToHead(currPlot)` -> later plot indices end up at head.
                lru_order.insert(0, plot_index as usize);
                c += 1;
            }
            r += 1;
        }

        Self { plots, lru_order }
    }

    pub fn make_mru(&mut self, plot_index: usize) {
        if self.lru_order.first() == Some(&plot_index) {
            return;
        }
        if let Some(pos) = self.lru_order.iter().position(|&idx| idx == plot_index) {
            self.lru_order.remove(pos);
            self.lru_order.insert(0, plot_index);
        }
    }

    #[inline]
    pub fn lru_tail_index(&self) -> Option<usize> {
        self.lru_order.last().copied()
    }
}

/// Complete safe Rust `DrawOpAtlas` simulation engine.
#[derive(Clone, Debug)]
pub struct DrawOpAtlas {
    pub texture_width: i32,
    pub texture_height: i32,
    pub plot_width: i32,
    pub plot_height: i32,
    pub bpp: usize,
    pub num_plots: u32,
    pub max_pages: u32,
    pub num_active_pages: u32,
    pub atlas_generation: u64,
    pub prev_flush_token: Token,
    pub flushes_since_last_use: i32,
    pub pages: Vec<DrawOpAtlasPage>,
}

impl DrawOpAtlas {
    pub fn new(
        texture_width: i32,
        texture_height: i32,
        plot_width: i32,
        plot_height: i32,
        bpp: usize,
        allow_multitexturing: AllowMultitexturing,
        gen_counter: &mut AtlasGenerationCounter,
    ) -> Self {
        let num_plots_x = texture_width / plot_width;
        let num_plots_y = texture_height / plot_height;
        let num_plots = compute_num_plots(texture_width, texture_height, plot_width, plot_height);
        let max_pages = allow_multitexturing.max_pages();
        let atlas_generation = gen_counter.next();
        let mut pages = Vec::with_capacity(max_pages as usize);
        for page_idx in 0..max_pages {
            pages.push(DrawOpAtlasPage::new(
                page_idx,
                num_plots_x,
                num_plots_y,
                plot_width,
                plot_height,
                bpp,
                gen_counter,
            ));
        }

        Self {
            texture_width,
            texture_height,
            plot_width,
            plot_height,
            bpp,
            num_plots,
            max_pages,
            num_active_pages: 0,
            atlas_generation,
            prev_flush_token: Token::INVALID,
            flushes_since_last_use: 0,
            pages,
        }
    }

    pub fn has_id(&self, locator: PlotLocator) -> bool {
        if !locator.is_valid() {
            return false;
        }
        let plot = locator.plot_index as usize;
        let page = locator.page_index as usize;
        if plot >= self.num_plots as usize || page >= self.num_active_pages as usize {
            return false;
        }
        self.pages[page].plots[plot].gen_id() == locator.gen_id
    }

    pub fn set_last_use_token(&mut self, locator: &AtlasLocator, token: Token) {
        let page_idx = locator.page_index() as usize;
        let plot_idx = locator.plot_index() as usize;
        debug_assert!(page_idx < self.num_active_pages as usize);
        debug_assert!(plot_idx < self.num_plots as usize);
        self.pages[page_idx].make_mru(plot_idx);
        self.pages[page_idx].plots[plot_idx].last_use = token;
    }

    pub fn set_last_use_token_bulk(&mut self, updater: &BulkUsePlotUpdater, token: Token) {
        for pd in updater.plots() {
            if pd.page_index < self.num_active_pages {
                let page_idx = pd.page_index as usize;
                let plot_idx = pd.plot_index as usize;
                self.pages[page_idx].make_mru(plot_idx);
                self.pages[page_idx].plots[plot_idx].last_use = token;
            }
        }
    }

    pub fn add_to_atlas(
        &mut self,
        width: i32,
        height: i32,
        image: &[u8],
        bgra_is_native: bool,
        next_flush_token: Token,
        next_draw_token: Token,
        gen_counter: &mut AtlasGenerationCounter,
        locator: &mut AtlasLocator,
    ) -> AtlasErrorCode {
        if width > self.plot_width || height > self.plot_height {
            return AtlasErrorCode::Error;
        }

        // Try existing active pages in order 0..num_active_pages.
        for page_idx in 0..self.num_active_pages as usize {
            if self.try_upload_to_page(
                page_idx,
                width,
                height,
                image,
                bgra_is_native,
                next_flush_token,
                locator,
            ) {
                return AtlasErrorCode::Succeeded;
            }
        }

        let tails: Vec<Token> = (0..self.num_active_pages as usize)
            .map(|p| {
                let tail_idx = self.pages[p].lru_tail_index().expect("page has plots");
                self.pages[p].plots[tail_idx].last_use
            })
            .collect();

        let decision = select_eviction_action(
            self.num_active_pages,
            self.max_pages,
            &tails,
            next_flush_token,
            next_draw_token,
        );

        match decision.kind {
            EvictionActionKind::Error => AtlasErrorCode::Error,
            EvictionActionKind::TryAgain => AtlasErrorCode::TryAgain,
            EvictionActionKind::ActivateNewPage => {
                self.num_active_pages += 1;
                let page_idx = (self.num_active_pages - 1) as usize;
                if self.try_upload_to_page(
                    page_idx,
                    width,
                    height,
                    image,
                    bgra_is_native,
                    next_flush_token,
                    locator,
                ) {
                    AtlasErrorCode::Succeeded
                } else {
                    AtlasErrorCode::Error
                }
            }
            EvictionActionKind::EvictFlushed => {
                let page_idx = decision.page_index as usize;
                let tail_idx = self.pages[page_idx].lru_tail_index().unwrap();
                self.atlas_generation = gen_counter.next();
                let plot = &mut self.pages[page_idx].plots[tail_idx];
                plot.reset_rects(false, gen_counter);
                let ok = plot.add_sub_image(width, height, image, locator, bgra_is_native);
                debug_assert!(ok);
                if plot.last_upload < next_flush_token {
                    plot.last_upload = next_flush_token;
                }
                let pl = plot.plot_locator();
                self.pages[page_idx].make_mru(tail_idx);
                locator.update_plot_locator(pl);
                AtlasErrorCode::Succeeded
            }
            EvictionActionKind::InlineUpload => {
                let page_idx = decision.page_index as usize;
                let tail_idx = self.pages[page_idx].lru_tail_index().unwrap();
                self.atlas_generation = gen_counter.next();
                let mut new_plot = self.pages[page_idx].plots[tail_idx].clone_fresh(gen_counter);
                let ok = new_plot.add_sub_image(width, height, image, locator, bgra_is_native);
                debug_assert!(ok);
                new_plot.last_upload = next_draw_token;
                let pl = new_plot.plot_locator();
                self.pages[page_idx].plots[tail_idx] = new_plot;
                self.pages[page_idx].make_mru(tail_idx);
                locator.update_plot_locator(pl);
                AtlasErrorCode::Succeeded
            }
        }
    }

    fn try_upload_to_page(
        &mut self,
        page_idx: usize,
        width: i32,
        height: i32,
        image: &[u8],
        bgra_is_native: bool,
        next_flush_token: Token,
        locator: &mut AtlasLocator,
    ) -> bool {
        let order = self.pages[page_idx].lru_order.clone();
        for plot_idx in order {
            if self.pages[page_idx].plots[plot_idx].add_sub_image(
                width,
                height,
                image,
                locator,
                bgra_is_native,
            ) {
                let plot = &mut self.pages[page_idx].plots[plot_idx];
                if plot.last_upload < next_flush_token {
                    plot.last_upload = next_flush_token;
                }
                let pl = plot.plot_locator();
                self.pages[page_idx].make_mru(plot_idx);
                locator.update_plot_locator(pl);
                return true;
            }
        }
        false
    }

    pub fn compact(
        &mut self,
        start_token_for_next_flush: Token,
        gen_counter: &mut AtlasGenerationCounter,
    ) -> Vec<PlotLocator> {
        let mut metas = Vec::with_capacity((self.num_active_pages * self.num_plots) as usize);
        for page_idx in 0..self.num_active_pages as usize {
            for &plot_idx in &self.pages[page_idx].lru_order {
                let plot = &self.pages[page_idx].plots[plot_idx];
                metas.push(CompactPlotMeta {
                    page_index: page_idx as u32,
                    plot_index: plot_idx as u32,
                    last_use_token: plot.last_use.value(),
                    flushes_since_last_use: plot.flushes_since_last_use,
                });
            }
        }

        let plan = compute_compaction_plan(
            self.num_active_pages,
            self.num_plots,
            self.prev_flush_token,
            start_token_for_next_flush,
            self.flushes_since_last_use,
            &mut metas,
        );

        // Write back updated flushes_since_last_use counters.
        for meta in &metas {
            self.pages[meta.page_index as usize].plots[meta.plot_index as usize]
                .flushes_since_last_use = meta.flushes_since_last_use;
        }

        let mut evicted = Vec::with_capacity(plan.evictions.len());
        for ev in &plan.evictions {
            let plot = &mut self.pages[ev.page_index as usize].plots[ev.plot_index as usize];
            evicted.push(plot.plot_locator());
            self.atlas_generation = gen_counter.next();
            plot.reset_rects(false, gen_counter);
        }

        if plan.deactivate_last_page && self.num_active_pages > 0 {
            let last_page_idx = (self.num_active_pages - 1) as usize;
            let page = &mut self.pages[last_page_idx];
            page.lru_order.clear();
            for plot_idx in 0..page.plots.len() {
                page.plots[plot_idx].reset_rects(false, gen_counter);
                page.plots[plot_idx].flushes_since_last_use = 0;
                page.lru_order.insert(0, plot_idx);
            }
            self.num_active_pages -= 1;
        }

        self.flushes_since_last_use = plan.new_flushes_since_last_use;
        self.prev_flush_token = plan.new_prev_flush_token;
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atlas_config_dimensions_match_skia_table() {
        // Minimum / 0 bytes -> 256x256 ARGB, 512x512 A8
        let min_cfg = DrawOpAtlasConfig::new(2048, 0);
        assert_eq!(min_cfg.atlas_dimensions(GpuMaskFormat::Argb), ISize { width: 256, height: 256 });
        assert_eq!(min_cfg.atlas_dimensions(GpuMaskFormat::A565), ISize { width: 256, height: 256 });
        assert_eq!(min_cfg.atlas_dimensions(GpuMaskFormat::A8), ISize { width: 512, height: 512 });
        assert_eq!(min_cfg.plot_dimensions(GpuMaskFormat::A8), ISize { width: 256, height: 256 });

        // 8MB (2^23) with 4096 max texture -> ARGB 2048x1024, A8 2048x2048, A8 plots 512x512
        let large_cfg = DrawOpAtlasConfig::new(4096, 1 << 23);
        assert_eq!(large_cfg.atlas_dimensions(GpuMaskFormat::Argb), ISize { width: 2048, height: 1024 });
        assert_eq!(large_cfg.atlas_dimensions(GpuMaskFormat::A8), ISize { width: 2048, height: 2048 });
        assert_eq!(large_cfg.plot_dimensions(GpuMaskFormat::A8), ISize { width: 512, height: 512 });
        assert_eq!(large_cfg.plot_dimensions(GpuMaskFormat::Argb), ISize { width: 256, height: 256 });

        // 4MB (2^22) -> ARGB 1024x1024, A8 2048x2048 -> plots 512x512
        let mid_cfg = DrawOpAtlasConfig::new(2048, 1 << 22);
        assert_eq!(mid_cfg.atlas_dimensions(GpuMaskFormat::Argb), ISize { width: 1024, height: 1024 });
        assert_eq!(mid_cfg.atlas_dimensions(GpuMaskFormat::A8), ISize { width: 2048, height: 2048 });
        assert_eq!(mid_cfg.plot_dimensions(GpuMaskFormat::A8), ISize { width: 512, height: 512 });

        // 2MB (2^21) -> ARGB 1024x512, A8 2048x1024 -> plots 512x256
        let mid2_cfg = DrawOpAtlasConfig::new(2048, 1 << 21);
        assert_eq!(mid2_cfg.atlas_dimensions(GpuMaskFormat::A8), ISize { width: 2048, height: 1024 });
        assert_eq!(mid2_cfg.plot_dimensions(GpuMaskFormat::A8), ISize { width: 512, height: 256 });

        // Small max texture size clamps both
        let tiny_cfg = DrawOpAtlasConfig::new(512, 1 << 23);
        assert_eq!(tiny_cfg.atlas_dimensions(GpuMaskFormat::Argb), ISize { width: 512, height: 512 });
        assert_eq!(tiny_cfg.atlas_dimensions(GpuMaskFormat::A8), ISize { width: 512, height: 512 });
    }

    #[test]
    fn draw_op_atlas_allocation_eviction_and_compaction() {
        let mut gen = AtlasGenerationCounter::new();
        // 32x32 atlas with 16x16 plots (4 plots per page), multitexturing enabled (4 pages max)
        let mut atlas = DrawOpAtlas::new(32, 32, 16, 16, 1, AllowMultitexturing::Yes, &mut gen);
        let img = vec![0x7Fu8; 16 * 16];

        // Fill page 0 (4 plots) and spill onto page 1 (1 plot)
        let mut locators = Vec::new();
        for _ in 0..5 {
            let mut loc = AtlasLocator::new();
            let rc = atlas.add_to_atlas(16, 16, &img, false, Token::new(1), Token::new(1), &mut gen, &mut loc);
            assert_eq!(rc, AtlasErrorCode::Succeeded);
            atlas.set_last_use_token(&loc, Token::new(1));
            assert!(validate_atlas_locator(32, 32, 16, 16, loc.plot_index(), loc.top_left()));
            assert!(atlas.has_id(loc.plot_locator));
            locators.push(loc);
        }
        assert_eq!(atlas.num_active_pages, 2);

        // Keep touching page 0 plot 0 for > PLOT_RECENTLY_USED_COUNT flushes so page 1 ages out
        for flush in 2..=(PLOT_RECENTLY_USED_COUNT as u64 + 4) {
            atlas.set_last_use_token(&locators[0], Token::new(flush));
            atlas.compact(Token::new(flush), &mut gen);
        }
        // Page 1 should have been deactivated!
        assert_eq!(atlas.num_active_pages, 1);
        assert!(!atlas.has_id(locators[4].plot_locator));
        assert!(atlas.has_id(locators[0].plot_locator));
    }

    #[test]
    fn eviction_selection_try_again_and_inline_upload() {
        let tails = [Token::new(5), Token::new(5)];
        // Both tails used in current draw (token 5) -> TryAgain
        let d = select_eviction_action(2, 2, &tails, Token::new(5), Token::new(5));
        assert_eq!(d.kind, EvictionActionKind::TryAgain);

        // Next draw token advanced to 6 -> inline upload on last page (reverse order: page 1)
        let d2 = select_eviction_action(2, 2, &tails, Token::new(5), Token::new(6));
        assert_eq!(d2, EvictionDecision { kind: EvictionActionKind::InlineUpload, page_index: 1 });

        // Next flush token advanced to 6 -> evict flushed on first page (forward order: page 0)
        let d3 = select_eviction_action(2, 2, &tails, Token::new(6), Token::new(7));
        assert_eq!(d3, EvictionDecision { kind: EvictionActionKind::EvictFlushed, page_index: 0 });
    }

    #[test]
    fn compaction_migrates_quarter_full_last_page_into_earlier_page() {
        // 2 pages, 4 plots per page (quarter = 1 plot)
        let mut metas = [
            // Page 0: 2 plots recently used, 2 plots stale (> 32 flushes)
            CompactPlotMeta { page_index: 0, plot_index: 0, last_use_token: 10, flushes_since_last_use: 0 },
            CompactPlotMeta { page_index: 0, plot_index: 1, last_use_token: 10, flushes_since_last_use: 0 },
            CompactPlotMeta { page_index: 0, plot_index: 2, last_use_token: 1, flushes_since_last_use: 40 },
            CompactPlotMeta { page_index: 0, plot_index: 3, last_use_token: 1, flushes_since_last_use: 45 },
            // Page 1 (last page): 1 plot recently used (<= 4/4 = 1), 3 stale plots (1 valid token, 2 invalid)
            CompactPlotMeta { page_index: 1, plot_index: 0, last_use_token: 10, flushes_since_last_use: 0 },
            CompactPlotMeta { page_index: 1, plot_index: 1, last_use_token: 2, flushes_since_last_use: 40 },
            CompactPlotMeta { page_index: 1, plot_index: 2, last_use_token: 0, flushes_since_last_use: 40 },
            CompactPlotMeta { page_index: 1, plot_index: 3, last_use_token: 0, flushes_since_last_use: 40 },
        ];

        let plan = compute_compaction_plan(2, 4, Token::new(9), Token::new(10), 0, &mut metas);
        // Should evict:
        // 1) aged-out valid plot (page 1, plot 1)
        // 2) migrated last-page plot (page 1, plot 0) paired with last available plot from page 0 (page 0, plot 3)
        // And since used_plots drops from 1 to 0, deactivate_last_page = true!
        assert!(plan.deactivate_last_page);
        assert_eq!(plan.new_flushes_since_last_use, 0);
        assert_eq!(
            plan.evictions,
            vec![
                CompactEviction { page_index: 1, plot_index: 1 },
                CompactEviction { page_index: 1, plot_index: 0 },
                CompactEviction { page_index: 0, plot_index: 3 },
            ]
        );
    }

    #[test]
    fn compaction_runs_after_atlas_inactivity_threshold() {
        let mut metas = [
            CompactPlotMeta { page_index: 0, plot_index: 0, last_use_token: 1, flushes_since_last_use: 40 },
            CompactPlotMeta { page_index: 0, plot_index: 1, last_use_token: 0, flushes_since_last_use: 40 },
        ];
        // flushes_since_last_use = 128 -> incremented to 129 > 128 -> triggers compaction & deactivates page 0
        let plan = compute_compaction_plan(1, 2, Token::new(10), Token::new(11), ATLAS_RECENTLY_USED_COUNT, &mut metas);
        assert!(plan.deactivate_last_page);
        assert_eq!(plan.new_flushes_since_last_use, 0);
        assert_eq!(plan.evictions, vec![CompactEviction { page_index: 0, plot_index: 0 }]);
    }
}
