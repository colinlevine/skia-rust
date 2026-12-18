//! Graphite Sparse Strips rendering logic:
//! - `EndCapRenderStep` and `WideTileRenderStep` shader snippets & instance packing
//! - `AlphaAtlasManager` 2-page + spillover null-buffer state machine
//! - `Flatten` Levien parabolic quad flattening, cubic-to-quad lowering, Floater conic bisection,
//!   and viewport culling/simplification
//! - `StripGenerator` tile-grid clip snapping and winding histogram sizing
//!
//! Replaces logic from:
//! - `src/gpu/graphite/render/EndCapRenderStep.cpp`
//! - `src/gpu/graphite/render/WideTileRenderStep.cpp`
//! - `src/gpu/graphite/sparse_strips/AlphaAtlasManager.cpp`
//! - `src/gpu/graphite/sparse_strips/Flatten.cpp`
//! - `src/gpu/graphite/sparse_strips/StripGenerator.cpp`

/// Sparse strips configuration constants matching `SparseStripConfig`.
pub mod config {
    pub const TILE_WIDTH: i32 = 8;
    pub const TILE_HEIGHT: i32 = 8;
    pub const ATLAS_BYTES_PER_TEXEL: i32 = 4;
    pub const ATLAS_WIDTH: i32 = 8192;
    pub const ATLAS_WIDTH_BYTES: i32 = ATLAS_WIDTH * ATLAS_BYTES_PER_TEXEL;
    pub const INITIAL_ATLAS_ROWS: i32 = 1;
    pub const MAX_ATLAS_ROWS: i32 = 8192;
    pub const MAX_ATLAS_BYTES: i32 = ATLAS_WIDTH * MAX_ATLAS_ROWS * ATLAS_BYTES_PER_TEXEL;
    pub const MAX_TEXTURE_PAGES: i32 = 2;
    pub const NULL_SLOT: u16 = MAX_TEXTURE_PAGES as u16;
    pub const INVALID_SLOT: i32 = -1;
}

// ============================================================================
// 1. EndCapRenderStep & WideTileRenderStep
// ============================================================================

pub const ENDCAP_VERTEX_SKSL: &str =
    "float2 position = float2(sk_VertexID < 2 ? tileBounds.x : tileBounds.z,\
(sk_VertexID % 2) == 0 ? tileBounds.y : tileBounds.w);\
float2 rectCoordAttr = float2(sk_VertexID < 2 ? 0.0 : (tileBounds.z - tileBounds.x),\
(sk_VertexID % 2) == 0 ? 0.0 : (tileBounds.w - tileBounds.y));\
float4 devPosition = endcap_vertex_fn(position, rectCoordAttr, depth, mask, texPage, \
maskIndex, texPageVarying, rectCoord);\
float3x3 invM = float3x3(mat0, mat1, mat2);\
float3 localCoords = invM * float3(position, 1.0);\
stepLocalCoords = localCoords.xy / localCoords.z;";

pub const ENDCAP_FRAGMENT_COVERAGE_SKSL: &str =
    "outputCoverage = endcap_coverage_fn(rectCoord,\
alpha_text_0,\
alpha_text_1,\
maskIndex,\
texPageVarying);";

pub const WIDETILE_VERTEX_SKSL: &str =
    "float2 position = float2(sk_VertexID < 2 ? tileBounds.x : tileBounds.z,\
(sk_VertexID % 2) == 0 ? tileBounds.y : tileBounds.w);\
float4 devPosition = float4(position, depth, 1.0);\
float3x3 invM = float3x3(mat0, mat1, mat2);\
float3 localCoords = invM * float3(position, 1.0);\
stepLocalCoords = localCoords.xy / localCoords.z;";

/// Packed instance payload for `EndCapRenderStep` (17 32-bit slots).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EndCapInstance {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub alpha_index: u32,
    pub tex_page: u32,
    pub mat0: [f32; 3],
    pub mat1: [f32; 3],
    pub mat2: [f32; 3],
}

/// Packed instance payload for `WideTileRenderStep` (15 32-bit slots).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WideTileInstance {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat0: [f32; 3],
    pub mat1: [f32; 3],
    pub mat2: [f32; 3],
}

/// Extracts the 3x3 inverse local-coord matrix columns from a column-major `SkM44` (`[f32; 16]`).
/// `invM.rc(r, c)` = `m[c * 4 + r]`:
/// - `mat0 = [rc(0,0), rc(1,0), rc(3,0)]`
/// - `mat1 = [rc(0,1), rc(1,1), rc(3,1)]`
/// - `mat2 = [rc(0,3), rc(1,3), rc(3,3)]`
pub const fn extract_inv_m33(inv_m44_col_major: &[f32; 16]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let mat0 = [
        inv_m44_col_major[0],
        inv_m44_col_major[1],
        inv_m44_col_major[3],
    ];
    let mat1 = [
        inv_m44_col_major[4],
        inv_m44_col_major[5],
        inv_m44_col_major[7],
    ];
    let mat2 = [
        inv_m44_col_major[12],
        inv_m44_col_major[13],
        inv_m44_col_major[15],
    ];
    (mat0, mat1, mat2)
}

pub fn pack_endcap_instance(
    x: i32,
    y: i32,
    width: i32,
    depth: f32,
    ssbo_index: u32,
    alpha_index: u32,
    tex_page: u16,
    inv_m44_col_major: &[f32; 16],
) -> EndCapInstance {
    let l = x as f32;
    let t = y as f32;
    let r = l + (width as f32);
    let b = t + (config::TILE_HEIGHT as f32);
    let (mat0, mat1, mat2) = extract_inv_m33(inv_m44_col_major);
    EndCapInstance {
        l,
        t,
        r,
        b,
        depth,
        ssbo_index,
        alpha_index,
        tex_page: tex_page as u32,
        mat0,
        mat1,
        mat2,
    }
}

pub fn pack_widetile_instance(
    x: i32,
    y: i32,
    width: i32,
    depth: f32,
    ssbo_index: u32,
    inv_m44_col_major: &[f32; 16],
) -> WideTileInstance {
    let l = x as f32;
    let t = y as f32;
    let r = (x + width) as f32;
    let b = (y + config::TILE_HEIGHT) as f32;
    let (mat0, mat1, mat2) = extract_inv_m33(inv_m44_col_major);
    WideTileInstance {
        l,
        t,
        r,
        b,
        depth,
        ssbo_index,
        mat0,
        mat1,
        mat2,
    }
}

// ============================================================================
// 2. AlphaAtlasManager state machine & page planning
// ============================================================================

/// Computes the row count for a new atlas page given the current `next_page_row_count`
/// and optional `min_required_bytes`.
/// Returns `Some((rows, next_doubled_rows))` or `None` if `min_required_bytes` exceeds max atlas.
pub fn compute_new_page_rows(next_page_row_count: i32, min_required_bytes: i32) -> Option<(i32, i32)> {
    let mut rows = next_page_row_count;
    if min_required_bytes > 0 {
        let needed_rows = (min_required_bytes + config::ATLAS_WIDTH_BYTES - 1)
            / config::ATLAS_WIDTH_BYTES;
        if needed_rows > config::MAX_ATLAS_ROWS {
            return None;
        }
        rows = rows.max(needed_rows);
    }
    rows = rows.min(config::MAX_ATLAS_ROWS);
    let next_rows = config::MAX_ATLAS_ROWS.min(rows.saturating_mul(2));
    Some((rows, next_rows))
}

/// Snapshot of a single atlas page's counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AtlasPageSnapshot {
    pub valid: bool,
    pub row_count: i32,
    pub capacity_bytes: i32,
    pub used_bytes: i32,
    pub uploaded_rows: i32,
    pub buffer_size: i32,
}

/// Action returned when planning `AlphaAtlasManager::requestAlphaSpace`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestSpaceAction {
    Invalid,
    AppendNull,
    CreateAndAppend { slot: i32, min_bytes: i32 },
    AppendSlot { slot: i32 },
    SwitchToNullAndAppend,
}

pub fn plan_request_alpha_space(
    active_slot: i32,
    pages: &[AtlasPageSnapshot; 2],
    num_bytes: i32,
) -> RequestSpaceAction {
    if num_bytes <= 0 || num_bytes > config::MAX_ATLAS_BYTES {
        return RequestSpaceAction::Invalid;
    }
    if active_slot == config::NULL_SLOT as i32 {
        return RequestSpaceAction::AppendNull;
    }
    if !(0..config::MAX_TEXTURE_PAGES).contains(&active_slot) {
        return RequestSpaceAction::Invalid;
    }
    let idx = active_slot as usize;
    if !pages[idx].valid {
        return RequestSpaceAction::CreateAndAppend {
            slot: active_slot,
            min_bytes: num_bytes,
        };
    }
    if pages[idx].used_bytes >= pages[idx].capacity_bytes {
        let next_slot = active_slot ^ 1;
        if pages[next_slot as usize].valid {
            return RequestSpaceAction::SwitchToNullAndAppend;
        }
        return RequestSpaceAction::CreateAndAppend {
            slot: next_slot,
            min_bytes: num_bytes,
        };
    }
    RequestSpaceAction::AppendSlot { slot: active_slot }
}

/// Action returned when planning `AlphaAtlasManager::finalizeRun`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalizeRunAction {
    Failed,
    CommitNull {
        run_start_idx: i32,
        new_null_used: i32,
    },
    CommitInPlace {
        slot: u16,
        run_start_idx: i32,
        new_used_bytes: i32,
    },
    SpillToNull {
        from_slot: i32,
        run_start_idx: i32,
        run_bytes: i32,
    },
    SpillToNextSlot {
        from_slot: i32,
        next_slot: i32,
        run_start_idx: i32,
        run_bytes: i32,
    },
}

pub fn plan_finalize_run(
    active_slot: i32,
    pages: &[AtlasPageSnapshot; 2],
    null_buffer_size: i32,
    null_buffer_used_bytes: i32,
) -> FinalizeRunAction {
    if active_slot == config::NULL_SLOT as i32 {
        return FinalizeRunAction::CommitNull {
            run_start_idx: null_buffer_used_bytes,
            new_null_used: null_buffer_size,
        };
    }
    if !(0..config::MAX_TEXTURE_PAGES).contains(&active_slot) {
        return FinalizeRunAction::Failed;
    }
    let idx = active_slot as usize;
    let active = pages[idx];
    if !active.valid {
        return FinalizeRunAction::Failed;
    }
    let run_start_idx = active.used_bytes;
    let run_bytes = active.buffer_size - active.used_bytes;
    if active.buffer_size <= active.capacity_bytes {
        return FinalizeRunAction::CommitInPlace {
            slot: active_slot as u16,
            run_start_idx,
            new_used_bytes: active.buffer_size,
        };
    }
    let next_slot = active_slot ^ 1;
    if pages[next_slot as usize].valid {
        FinalizeRunAction::SpillToNull {
            from_slot: active_slot,
            run_start_idx,
            run_bytes,
        }
    } else {
        FinalizeRunAction::SpillToNextSlot {
            from_slot: active_slot,
            next_slot,
            run_start_idx,
            run_bytes,
        }
    }
}

/// Upload plan for a single texture page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageUploadPlan {
    pub needs_upload: bool,
    pub start_row: i32,
    pub total_used_rows: i32,
    pub pending_rows: i32,
    pub padded_size: i32,
    pub zero_pad_bytes: i32,
}

/// Computes upload parameters for a single page and determines which GPU slot (if any) to retire.
pub fn plan_page_upload(page: &AtlasPageSnapshot) -> PageUploadPlan {
    if !page.valid {
        return PageUploadPlan::default();
    }
    let start_row = page.uploaded_rows;
    let total_used_rows =
        (page.used_bytes + config::ATLAS_WIDTH_BYTES - 1) / config::ATLAS_WIDTH_BYTES;
    let pending_rows = total_used_rows - start_row;
    if pending_rows <= 0 {
        return PageUploadPlan::default();
    }
    let padded_size = total_used_rows * config::ATLAS_WIDTH_BYTES;
    let zero_pad_bytes = (padded_size - page.buffer_size).max(0);
    PageUploadPlan {
        needs_upload: true,
        start_row,
        total_used_rows,
        pending_rows,
        padded_size,
        zero_pad_bytes,
    }
}

/// Returns the slot index to retire at flush time when both pages are valid, or `INVALID_SLOT`.
pub fn select_slot_to_retire(
    pages_valid: [bool; 2],
    active_slot: i32,
    last_gpu_slot: i32,
) -> i32 {
    if pages_valid[0] && pages_valid[1] {
        let active_gpu_slot = if active_slot < config::MAX_TEXTURE_PAGES {
            active_slot
        } else {
            last_gpu_slot
        };
        active_gpu_slot ^ 1
    } else {
        config::INVALID_SLOT
    }
}

/// Computes proxy slot assignment mapping `[slot0_source, slot1_source]` matching
/// `AlphaAtlasManager::populateProxies`. Returns `None` if neither page is valid.
pub fn compute_proxy_slot_sources(pages_valid: [bool; 2]) -> Option<[i32; 2]> {
    let start_slot = if pages_valid[0] {
        0
    } else if pages_valid[1] {
        1
    } else {
        return None;
    };
    let mut out = [start_slot; 2];
    let mut last_valid = start_slot;
    for i in 0..2 {
        let slot = (start_slot + i) % 2;
        if pages_valid[slot as usize] {
            last_valid = slot;
        }
        out[slot as usize] = last_valid;
    }
    Some(out)
}

// ============================================================================
// 3. StripGenerator clip & histogram helpers
// ============================================================================

/// Intersects `clip` with `[0, 0, width, height]` and snaps `(left, top)` down to tile boundaries.
/// Returns `None` if the intersection is empty.
pub fn compute_tile_clip(
    width: i32,
    height: i32,
    clip_l: i32,
    clip_t: i32,
    clip_r: i32,
    clip_b: i32,
) -> Option<[i32; 4]> {
    let l = clip_l.max(0);
    let t = clip_t.max(0);
    let r = clip_r.min(width);
    let b = clip_b.min(height);
    if l >= r || t >= b {
        return None;
    }
    let snapped_l = (l / config::TILE_WIDTH) * config::TILE_WIDTH;
    let snapped_t = (t / config::TILE_HEIGHT) * config::TILE_HEIGHT;
    Some([snapped_l, snapped_t, r, b])
}

/// Computes the winding histogram bucket count for `height`.
pub const fn winding_histogram_size(height: i32) -> i32 {
    (height + config::TILE_HEIGHT - 1) / config::TILE_HEIGHT
}

// ============================================================================
// 4. Flatten — Levien parabolic flattening, cubic->quad, conic->cubic, path
// ============================================================================

pub mod flatten {
    pub const EPSILON_D: f64 = 1e-6;
    pub const EPSILON_F: f32 = 1e-6;
    pub const QUAD_ERR_TOLERANCE: f64 = 0.25;
    pub const SQRT_QUAD_TOLERANCE: f64 = 0.5;
    pub const QUAD_TOLERANCE2: f64 = QUAD_ERR_TOLERANCE * QUAD_ERR_TOLERANCE;
    pub const CUBIC_ACCURACY: f32 = 0.1;
    pub const CUBIC_ERR_TOLERANCE: f64 = (CUBIC_ACCURACY as f64) * QUAD_ERR_TOLERANCE;
    pub const QUAD_SUBDIV_THRESHOLD: f32 = (4.0 * QUAD_TOLERANCE2) as f32;
    pub const CUBIC_SUBDIV_THRESHOLD: f32 = ((16.0 / 9.0) * QUAD_TOLERANCE2) as f32;
    pub const MAX_QUADS_FROM_CUBIC: u32 = 16;
    /// `sqrt((1.0 - 0.1) * 0.25)` matching `0x1.e5b9d136c6d96p-2`.
    pub const SQRT_QUAD_FROM_CUBIC_TOL: f64 = 0.4743416490252569;
    pub const CONIC_ACCURACY: f32 = 0.1;
    pub const CONIC_TO_CUBIC_ERR_TOLERANCE: f64 = (CONIC_ACCURACY as f64) * QUAD_ERR_TOLERANCE;
    pub const MAX_BISECTIONS: u32 = 4;
    pub const MAX_CUBICS_FROM_CONIC: u32 = 1 << MAX_BISECTIONS;
    /// `sqrt((1.0 - 0.1 - 0.1) * 0.25)` matching `0x1.c9f25c264ef86p-2`.
    pub const SQRT_QUAD_FROM_CUBIC_TOL_FOR_CONIC: f64 = 0.4472135954999579;
    pub const MAX_QUADS_IN_CTX: usize = (MAX_QUADS_FROM_CUBIC * MAX_CUBICS_FROM_CONIC) as usize;

    pub const INV_CUBIC_ERR_THRESHOLD: f64 =
        1.0 / (432.0 * CUBIC_ERR_TOLERANCE * CUBIC_ERR_TOLERANCE);
    pub const INV_CONIC_TO_CUBIC_TOL: f32 = 1.0 / (CONIC_TO_CUBIC_ERR_TOLERANCE as f32);

    const POW_SIX_LUT: [f64; 16] = [
        1.0,
        64.0,
        729.0,
        4096.0,
        15625.0,
        46656.0,
        117649.0,
        262144.0,
        531441.0,
        1000000.0,
        1771561.0,
        2985984.0,
        4826809.0,
        7529536.0,
        11390625.0,
        16777216.0,
    ];

    const HALF_OVER_N: [f32; 17] = [
        0.0,
        0.5 / 1.0,
        0.5 / 2.0,
        0.5 / 3.0,
        0.5 / 4.0,
        0.5 / 5.0,
        0.5 / 6.0,
        0.5 / 7.0,
        0.5 / 8.0,
        0.5 / 9.0,
        0.5 / 10.0,
        0.5 / 11.0,
        0.5 / 12.0,
        0.5 / 13.0,
        0.5 / 14.0,
        0.5 / 15.0,
        0.5 / 16.0,
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct Point {
        pub x: f32,
        pub y: f32,
    }

    impl Point {
        #[inline]
        pub const fn new(x: f32, y: f32) -> Self {
            Self { x, y }
        }
        #[inline]
        pub fn sub(self, o: Self) -> Self {
            Self::new(self.x - o.x, self.y - o.y)
        }
        #[inline]
        pub fn add(self, o: Self) -> Self {
            Self::new(self.x + o.x, self.y + o.y)
        }
        #[inline]
        pub fn scale(self, s: f32) -> Self {
            Self::new(self.x * s, self.y * s)
        }
        #[inline]
        pub fn dot(self, o: Self) -> f32 {
            self.x * o.x + self.y * o.y
        }
        #[inline]
        pub fn cross(self, o: Self) -> f32 {
            self.x * o.y - self.y * o.x
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct IRect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct FlattenParams {
        pub a0: f64,
        pub da: f64,
        pub u0: f64,
        pub u_scale: f64,
        pub curvature_integral: f64,
    }

    #[inline]
    pub fn approx_parabola_integral(x: f64) -> f64 {
        const D: f64 = 0.67;
        const D4: f64 = D * D * D * D;
        x / (1.0 - D + (D4 + 0.25 * x * x).sqrt().sqrt())
    }

    #[inline]
    pub fn approx_parabola_inv_integral(x: f64) -> f64 {
        const B: f64 = 0.39;
        x * (1.0 - B + (B * B + 0.25 * x * x).sqrt())
    }

    #[inline]
    pub fn estimate_lines_from_quad(pts: [Point; 3], sqrt_err_tol: f64) -> FlattenParams {
        let d01 = pts[1].sub(pts[0]);
        let d12 = pts[2].sub(pts[1]);
        let dd = d01.sub(d12);
        let cross = pts[2].sub(pts[0]).cross(dd) as f64;
        if cross.abs() < EPSILON_D {
            return FlattenParams {
                a0: 0.0,
                da: 0.0,
                u0: 0.0,
                u_scale: 1.0,
                curvature_integral: 0.0,
            };
        }
        let x0 = (d01.dot(dd) as f64) / cross;
        let x2 = (d12.dot(dd) as f64) / cross;
        let dd_sq = dd.dot(dd) as f64;
        let scale = (cross * cross) / (dd_sq.sqrt() * dd_sq);
        let a0 = approx_parabola_integral(x0);
        let a2 = approx_parabola_integral(x2);
        let da = a2 - a0;
        let mut val = 0.0;
        if scale.is_finite() {
            let abs_da = da.abs();
            let sqrt_scale = scale.sqrt();
            if x0.is_sign_negative() == x2.is_sign_negative() {
                val = abs_da * sqrt_scale;
            } else {
                let x_min = sqrt_err_tol / sqrt_scale;
                val = sqrt_err_tol * abs_da / approx_parabola_integral(x_min);
            }
        }
        let u0 = approx_parabola_inv_integral(a0);
        let u2 = approx_parabola_inv_integral(a2);
        let u_scale = 1.0 / (u2 - u0);
        FlattenParams {
            a0,
            da,
            u0,
            u_scale,
            curvature_integral: val,
        }
    }

    #[inline]
    pub fn determine_quad_subdiv_t(params: &FlattenParams, x: f64) -> f64 {
        let a = params.a0 + params.da * x;
        let u = approx_parabola_inv_integral(a);
        (u - params.u0) * params.u_scale
    }

    #[inline]
    pub fn eval_quad(pts: [Point; 3], t: f32) -> Point {
        let mt = 1.0 - t;
        pts[0]
            .scale(mt * mt)
            .add(pts[1].scale(2.0 * mt * t))
            .add(pts[2].scale(t * t))
    }

    #[inline]
    pub fn eval_cubic(pts: [Point; 4], t: f32) -> Point {
        let mt = 1.0 - t;
        let mt2 = mt * mt;
        let t2 = t * t;
        pts[0]
            .scale(mt2 * mt)
            .add(pts[1].scale(3.0 * mt2 * t))
            .add(pts[2].scale(3.0 * mt * t2))
            .add(pts[3].scale(t2 * t))
    }

    #[inline]
    pub fn is_within_dist_sq(p: Point, a: Point, b: Point, err_tol: f32) -> bool {
        let ab = b.sub(a);
        let ap = p.sub(a);
        let len_sq = ab.dot(ab);
        let t_num = ap.dot(ab);
        if len_sq == 0.0 || t_num <= 0.0 {
            return ap.dot(ap) <= err_tol;
        }
        if t_num >= len_sq {
            let bp = p.sub(b);
            return bp.dot(bp) <= err_tol;
        }
        let cross = ap.cross(ab);
        (cross * cross) <= (err_tol * len_sq)
    }

    #[inline]
    pub fn is_completely_culled(pts: &[Point], clip: IRect) -> bool {
        let mut top = true;
        let mut right = true;
        let mut bottom = true;
        for p in pts {
            top &= p.y < clip.top as f32;
            right &= p.x > clip.right as f32;
            bottom &= p.y > clip.bottom as f32;
        }
        top || right || bottom
    }

    #[inline]
    pub fn is_completely_left(pts: &[Point], clip: IRect) -> bool {
        pts.iter().all(|p| p.x < clip.left as f32)
    }

    #[inline]
    pub fn estimate_num_quads_from_cubic(pts: [Point; 4], inv_err_threshold: f64) -> u32 {
        let left_ctrl_x2 = pts[1].scale(3.0).sub(pts[0]);
        let right_ctrl_x2 = pts[2].scale(3.0).sub(pts[3]);
        let err_v = right_ctrl_x2.sub(left_ctrl_x2);
        let err_sq = err_v.dot(err_v) as f64;
        let err_div = err_sq * inv_err_threshold;
        for (i, &threshold) in POW_SIX_LUT.iter().enumerate() {
            if err_div <= threshold {
                return (i + 1) as u32;
            }
        }
        MAX_QUADS_FROM_CUBIC
    }

    /// Equivalent to `skgpu::wangs_formula::nextlog64(x)` = `ceil(log64(x))` for `x > 1`, `0` for `x <= 1`.
    #[inline]
    pub fn nextlog64(x: f32) -> i32 {
        if !(x > 1.0) {
            return 0;
        }
        // ceil(log2(x) / 6)
        let bits = x.to_bits();
        // nextlog2: ceil(log2(x))
        let exp = ((bits >> 23) & 0xFF) as i32 - 127;
        let mantissa = bits & 0x007F_FFFF;
        let next_log2 = if mantissa == 0 { exp } else { exp + 1 };
        (next_log2 + 5) / 6
    }

    /// Floater G1 midpoint conic-to-cubic splitter matching `flatten_utils::split_conic_to_cubics`.
    pub fn split_conic_to_cubics(
        pts: [Point; 3],
        w: f32,
        inv_tol: f32,
    ) -> Vec<[Point; 4]> {
        let alg_factor = if w < 1.0 && w > 0.0 {
            1.0 / (w * w)
        } else {
            1.0
        };
        let err_v = pts[0].sub(pts[1].scale(2.0)).add(pts[2]);
        let err = alg_factor * err_v.dot(err_v).sqrt();
        let bisections = nextlog64(err * inv_tol).clamp(0, MAX_BISECTIONS as i32);

        let mut out = Vec::with_capacity(1usize << (bisections as usize));
        let mut stack: Vec<([Point; 3], f32, i32)> = Vec::with_capacity(MAX_BISECTIONS as usize + 1);
        stack.push((pts, w, bisections));

        while let Some(([p0, p1, p2], cw, level)) = stack.pop() {
            if level == 0 {
                let k = (4.0 / 3.0) * (cw / (1.0 + cw));
                let c1 = p0.add(p1.sub(p0).scale(k));
                let c2 = p2.add(p1.sub(p2).scale(k));
                out.push([p0, c1, c2, p2]);
            } else {
                let inv = 1.0 / (1.0 + cw);
                let p01 = p0.add(p1.scale(cw)).scale(inv);
                let p12 = p1.scale(cw).add(p2).scale(inv);
                let m = p01.add(p12).scale(0.5);
                let new_w = ((1.0 + cw) * 0.5).sqrt();
                stack.push(([m, p12, p2], new_w, level - 1));
                stack.push(([p0, p01, m], new_w, level - 1));
            }
        }
        out
    }

    /// Appends flattened quadratic points (excluding `pts[0]`, ending at `pts[2]`) to `out`.
    pub fn flatten_quad_into(pts: [Point; 3], out: &mut Vec<Point>) {
        let params = estimate_lines_from_quad(pts, SQRT_QUAD_TOLERANCE);
        let num_segments = ((0.5 / SQRT_QUAD_TOLERANCE * params.curvature_integral).ceil() as u32)
            .max(1);
        let step = 1.0 / (num_segments as f64);
        for i in 1..num_segments {
            let u = (i as f64) * step;
            let t = determine_quad_subdiv_t(&params, u) as f32;
            push_dedup(out, eval_quad(pts, t));
        }
        push_dedup(out, pts[2]);
    }

    /// Flattens a slice of cubics (e.g. single cubic or conic-lowered cubics) with given
    /// `sqrt_quad_tol`, returning all points including start and end.
    pub fn flatten_cubics_with_tol(cubics: &[[Point; 4]], sqrt_quad_tol: f64) -> Vec<Point> {
        let mut even_pts: Vec<Point> = Vec::new();
        let mut odd_pts: Vec<Point> = Vec::new();
        let mut quad_params: Vec<FlattenParams> = Vec::new();

        for &cubic in cubics {
            let num_quads = estimate_num_quads_from_cubic(cubic, INV_CUBIC_ERR_THRESHOLD);
            let dt = HALF_OVER_N[num_quads as usize];
            for i in 0..num_quads {
                let t0 = (2 * i) as f32 * dt;
                let t1 = (2 * i + 1) as f32 * dt;
                let t2 = (2 * i + 2) as f32 * dt;
                let p0 = eval_cubic(cubic, t0);
                let p_half = eval_cubic(cubic, t1);
                let p2 = eval_cubic(cubic, t2);
                let p1 = p_half.scale(2.0).sub(p0.add(p2).scale(0.5));
                if even_pts.len() == odd_pts.len() {
                    even_pts.push(p0);
                } else {
                    even_pts[odd_pts.len()] = p0;
                }
                odd_pts.push(p1);
                even_pts.push(p2);
                let mut params = estimate_lines_from_quad([p0, p1, p2], sqrt_quad_tol);
                if !params.curvature_integral.is_finite() {
                    params.curvature_integral = 0.0;
                }
                quad_params.push(params);
            }
        }

        let total_quads = odd_pts.len();
        if total_quads == 0 {
            return Vec::new();
        }

        let mut curvatures: Vec<f32> = Vec::with_capacity(total_quads);
        let mut curvature_sum = 0.0f32;
        for p in &quad_params {
            let v = (p.curvature_integral as f32).max(EPSILON_F);
            curvatures.push(v);
            curvature_sum += v;
        }

        let num_segments =
            (((0.5 * (curvature_sum as f64) / sqrt_quad_tol).ceil()) as u32).max(1) as usize;
        let mut flattened = vec![Point::default(); num_segments + 1];

        let step = curvature_sum / (num_segments as f32);
        let step_recip = 1.0 / step;
        let mut cumulative = 0.0f32;
        let mut last_n: usize = 0;
        let mut x0_base = 0.0f32;

        for i in 0..total_quads {
            let val = curvatures[i];
            cumulative += val;
            let this_n = cumulative * step_recip;
            let this_n_next = 1.0 + this_n.floor();
            let this_n_next_usize = this_n_next as usize;
            let dn = this_n_next_usize.saturating_sub(last_n);
            if dn > 0 {
                let dx = step / val;
                let x0 = x0_base * dx;
                let p0 = even_pts[i];
                let p1 = odd_pts[i];
                let p2 = even_pts[i + 1];
                let a0 = quad_params[i].a0;
                let da = quad_params[i].da;
                let u0 = quad_params[i].u0;
                let u_scale = quad_params[i].u_scale;
                for j in 0..dn {
                    if last_n + j >= num_segments {
                        break;
                    }
                    let x = (x0 + (j as f32) * dx) as f64;
                    let a = a0 + da * x;
                    let u = approx_parabola_inv_integral(a);
                    let t = ((u - u0) * u_scale) as f32;
                    flattened[last_n + j] = eval_quad([p0, p1, p2], t);
                }
            }
            x0_base = this_n_next - this_n;
            last_n = this_n_next_usize;
        }
        flattened[num_segments] = even_pts[total_quads];
        flattened
    }

    #[inline]
    fn push_dedup(out: &mut Vec<Point>, pt: Point) {
        if out.last().map(|&last| last.x != pt.x || last.y != pt.y).unwrap_or(true) {
            out.push(pt);
        }
    }

    #[inline]
    fn push_sentinel(out: &mut Vec<Point>) {
        if let Some(last) = out.last() {
            if !last.x.is_nan() {
                out.push(Point::new(f32::NAN, f32::NAN));
            }
        }
    }

    #[inline]
    fn map_point(ctm: &[f32; 9], is_identity: bool, p: Point) -> Point {
        if is_identity {
            p
        } else {
            Point::new(
                ctm[0] * p.x + ctm[1] * p.y + ctm[2],
                ctm[3] * p.x + ctm[4] * p.y + ctm[5],
            )
        }
    }

    /// Path verb encoding matching `SkPath::Verb`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[repr(u8)]
    pub enum PathVerb {
        Move = 0,
        Line = 1,
        Quad = 2,
        Conic = 3,
        Cubic = 4,
        Close = 5,
    }

    /// Flattens a sequence of Skia path verbs/points/conic-weights into a deduplicated
    /// `Polyline` point stream with `{NaN, NaN}` contour sentinels.
    pub fn flatten_path(
        verbs: &[u8],
        points: &[Point],
        conic_weights: &[f32],
        ctm: &[f32; 9],
        is_identity: bool,
        clip: IRect,
        should_cull: bool,
        should_simplify: bool,
    ) -> Vec<Point> {
        let mut out: Vec<Point> = Vec::new();
        let mut pt_idx: usize = 0;
        let mut wt_idx: usize = 0;

        let mut closed = true;
        let mut need_start_pt = false;
        let mut start_pt = Point::default();
        let mut last_pt = Point::default();

        let close_contour = |out: &mut Vec<Point>,
                             closed: &mut bool,
                             need_start_pt: &mut bool,
                             last_pt: Point,
                             start_pt: Point| {
            if !*closed && (last_pt.x != start_pt.x || last_pt.y != start_pt.y) {
                let close_pts = [last_pt, start_pt];
                if !should_cull || !is_completely_culled(&close_pts, clip) {
                    if *need_start_pt {
                        push_dedup(out, last_pt);
                    }
                    push_dedup(out, start_pt);
                }
            }
            *closed = true;
            *need_start_pt = false;
        };

        for &v in verbs {
            match v {
                0 => {
                    // Move (1 point)
                    if pt_idx >= points.len() {
                        break;
                    }
                    let p0 = map_point(ctm, is_identity, points[pt_idx]);
                    pt_idx += 1;
                    close_contour(&mut out, &mut closed, &mut need_start_pt, last_pt, start_pt);
                    push_sentinel(&mut out);
                    closed = false;
                    last_pt = p0;
                    start_pt = p0;
                    push_dedup(&mut out, p0);
                }
                1 => {
                    // Line (1 point: p1, starts from last_pt)
                    if pt_idx >= points.len() {
                        break;
                    }
                    let p0 = last_pt;
                    let p1 = map_point(ctm, is_identity, points[pt_idx]);
                    pt_idx += 1;
                    if need_start_pt {
                        push_dedup(&mut out, p0);
                        need_start_pt = false;
                    }
                    last_pt = p1;
                    push_dedup(&mut out, p1);
                }
                2 => {
                    // Quad (2 points: p1, p2)
                    if pt_idx + 1 >= points.len() {
                        break;
                    }
                    let p0 = last_pt;
                    let p1 = map_point(ctm, is_identity, points[pt_idx]);
                    let p2 = map_point(ctm, is_identity, points[pt_idx + 1]);
                    pt_idx += 2;
                    let pts = [p0, p1, p2];
                    if should_cull && is_completely_culled(&pts, clip) {
                        if !need_start_pt {
                            push_sentinel(&mut out);
                            need_start_pt = true;
                        }
                    } else {
                        if need_start_pt {
                            push_dedup(&mut out, p0);
                            need_start_pt = false;
                        }
                        if should_simplify
                            && (is_completely_left(&pts, clip)
                                || is_within_dist_sq(p1, p0, p2, QUAD_SUBDIV_THRESHOLD))
                        {
                            push_dedup(&mut out, p2);
                        } else {
                            flatten_quad_into(pts, &mut out);
                        }
                    }
                    last_pt = p2;
                }
                3 => {
                    // Conic (2 points + 1 weight)
                    if pt_idx + 1 >= points.len() || wt_idx >= conic_weights.len() {
                        break;
                    }
                    let p0 = last_pt;
                    let p1 = map_point(ctm, is_identity, points[pt_idx]);
                    let p2 = map_point(ctm, is_identity, points[pt_idx + 1]);
                    let weight = conic_weights[wt_idx];
                    pt_idx += 2;
                    wt_idx += 1;
                    let pts = [p0, p1, p2];
                    if should_cull && is_completely_culled(&pts, clip) {
                        if !need_start_pt {
                            push_sentinel(&mut out);
                            need_start_pt = true;
                        }
                    } else {
                        if need_start_pt {
                            push_dedup(&mut out, p0);
                            need_start_pt = false;
                        }
                        if should_simplify
                            && (is_completely_left(&pts, clip)
                                || is_within_dist_sq(p1, p0, p2, QUAD_SUBDIV_THRESHOLD))
                        {
                            push_dedup(&mut out, p2);
                        } else {
                            let cubics = split_conic_to_cubics(pts, weight, INV_CONIC_TO_CUBIC_TOL);
                            let flat =
                                flatten_cubics_with_tol(&cubics, SQRT_QUAD_FROM_CUBIC_TOL_FOR_CONIC);
                            for &pt in flat.iter().skip(1) {
                                push_dedup(&mut out, pt);
                            }
                        }
                    }
                    last_pt = p2;
                }
                4 => {
                    // Cubic (3 points: p1, p2, p3)
                    if pt_idx + 2 >= points.len() {
                        break;
                    }
                    let p0 = last_pt;
                    let p1 = map_point(ctm, is_identity, points[pt_idx]);
                    let p2 = map_point(ctm, is_identity, points[pt_idx + 1]);
                    let p3 = map_point(ctm, is_identity, points[pt_idx + 2]);
                    pt_idx += 3;
                    let pts = [p0, p1, p2, p3];
                    if should_cull && is_completely_culled(&pts, clip) {
                        if !need_start_pt {
                            push_sentinel(&mut out);
                            need_start_pt = true;
                        }
                    } else {
                        if need_start_pt {
                            push_dedup(&mut out, p0);
                            need_start_pt = false;
                        }
                        if should_simplify
                            && (is_completely_left(&pts, clip)
                                || (is_within_dist_sq(p1, p0, p3, CUBIC_SUBDIV_THRESHOLD)
                                    && is_within_dist_sq(p2, p0, p3, CUBIC_SUBDIV_THRESHOLD)))
                        {
                            push_dedup(&mut out, p3);
                        } else {
                            let flat = flatten_cubics_with_tol(&[pts], SQRT_QUAD_FROM_CUBIC_TOL);
                            for &pt in flat.iter().skip(1) {
                                push_dedup(&mut out, pt);
                            }
                        }
                    }
                    last_pt = p3;
                }
                5 => {
                    // Close
                    close_contour(&mut out, &mut closed, &mut need_start_pt, last_pt, start_pt);
                }
                _ => {}
            }
        }

        close_contour(&mut out, &mut closed, &mut need_start_pt, last_pt, start_pt);
        push_sentinel(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flatten::*;

    #[test]
    fn render_step_instance_packing() {
        let mut inv = [0.0f32; 16];
        inv[0] = 2.0;
        inv[5] = 3.0;
        inv[12] = 10.0;
        inv[13] = 20.0;
        inv[15] = 1.0;
        let ec = pack_endcap_instance(16, 24, 32, 0.5, 7, 128, 1, &inv);
        assert_eq!((ec.l, ec.t, ec.r, ec.b), (16.0, 24.0, 48.0, 32.0));
        assert_eq!(ec.mat0, [2.0, 0.0, 0.0]);
        assert_eq!(ec.mat1, [0.0, 3.0, 0.0]);
        assert_eq!(ec.mat2, [10.0, 20.0, 1.0]);

        let wt = pack_widetile_instance(0, 8, 64, 0.25, 3, &inv);
        assert_eq!((wt.l, wt.t, wt.r, wt.b), (0.0, 8.0, 64.0, 16.0));
    }

    #[test]
    fn atlas_page_sizing_and_transitions() {
        assert_eq!(compute_new_page_rows(1, 0), Some((1, 2)));
        assert_eq!(
            compute_new_page_rows(1, config::ATLAS_WIDTH_BYTES * 3 + 1),
            Some((4, 8))
        );
        assert_eq!(
            compute_new_page_rows(4096, 0),
            Some((4096, config::MAX_ATLAS_ROWS))
        );
        assert_eq!(compute_new_page_rows(1, config::MAX_ATLAS_BYTES + 1), None);

        let empty_pages = [AtlasPageSnapshot::default(); 2];
        assert_eq!(
            plan_request_alpha_space(0, &empty_pages, 64),
            RequestSpaceAction::CreateAndAppend {
                slot: 0,
                min_bytes: 64
            }
        );

        let full_p0 = [
            AtlasPageSnapshot {
                valid: true,
                row_count: 1,
                capacity_bytes: 32768,
                used_bytes: 32768,
                uploaded_rows: 0,
                buffer_size: 32768,
            },
            AtlasPageSnapshot::default(),
        ];
        assert_eq!(
            plan_request_alpha_space(0, &full_p0, 64),
            RequestSpaceAction::CreateAndAppend {
                slot: 1,
                min_bytes: 64
            }
        );

        let both_valid_straddle = [
            AtlasPageSnapshot {
                valid: true,
                row_count: 1,
                capacity_bytes: 32768,
                used_bytes: 32700,
                uploaded_rows: 0,
                buffer_size: 32800,
            },
            AtlasPageSnapshot {
                valid: true,
                row_count: 2,
                capacity_bytes: 65536,
                used_bytes: 65536,
                uploaded_rows: 2,
                buffer_size: 65536,
            },
        ];
        assert_eq!(
            plan_finalize_run(0, &both_valid_straddle, 0, 0),
            FinalizeRunAction::SpillToNull {
                from_slot: 0,
                run_start_idx: 32700,
                run_bytes: 100
            }
        );

        assert_eq!(select_slot_to_retire([true, true], 2, 1), 0);
        assert_eq!(compute_proxy_slot_sources([false, true]), Some([1, 1]));
        assert_eq!(compute_proxy_slot_sources([true, true]), Some([0, 1]));
    }

    #[test]
    fn strip_generator_clip_snapping() {
        assert_eq!(
            compute_tile_clip(100, 100, 13, 19, 90, 80),
            Some([8, 16, 90, 80])
        );
        assert_eq!(compute_tile_clip(100, 100, 120, 0, 150, 50), None);
        assert_eq!(winding_histogram_size(1), 1);
        assert_eq!(winding_histogram_size(8), 1);
        assert_eq!(winding_histogram_size(9), 2);
    }

    #[test]
    fn parabola_integral_roundtrip_and_flattening() {
        for &x in &[-5.0, -1.0, 0.0, 0.5, 3.0, 10.0] {
            let a = approx_parabola_integral(x);
            let inv = approx_parabola_inv_integral(a);
            assert!((inv - x).abs() < 0.05 * (1.0 + x.abs()));
        }

        // Curved quad should subdivide into multiple segments ending at p2.
        let mut pts = Vec::new();
        let quad = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 100.0),
            Point::new(100.0, 0.0),
        ];
        flatten_quad_into(quad, &mut pts);
        assert!(pts.len() > 2);
        assert_eq!(*pts.last().unwrap(), quad[2]);

        // Cubic flattening
        let cubic = [
            Point::new(0.0, 0.0),
            Point::new(30.0, 100.0),
            Point::new(70.0, -50.0),
            Point::new(100.0, 0.0),
        ];
        let flat = flatten_cubics_with_tol(&[cubic], SQRT_QUAD_FROM_CUBIC_TOL);
        assert!(flat.len() > 4);
        assert_eq!(*flat.last().unwrap(), cubic[3]);

        // Conic splitting
        let cubics = split_conic_to_cubics(
            [
                Point::new(0.0, 0.0),
                Point::new(100.0, 0.0),
                Point::new(100.0, 100.0),
            ],
            std::f32::consts::FRAC_1_SQRT_2,
            INV_CONIC_TO_CUBIC_TOL,
        );
        assert!(cubics.len().is_power_of_two());
        assert_eq!(cubics[0][0], Point::new(0.0, 0.0));
        assert_eq!(cubics.last().unwrap()[3], Point::new(100.0, 100.0));
    }

    #[test]
    fn flatten_path_culling_and_closing() {
        let clip = IRect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let verbs = [0u8, 1, 2, 5]; // Move, Line, Quad, Close
        let points = [
            Point::new(10.0, 10.0),
            Point::new(90.0, 10.0),
            Point::new(90.0, 90.0),
            Point::new(10.0, 90.0),
        ];
        let poly = flatten_path(&verbs, &points, &[], &id, true, clip, true, true);
        assert!(poly.len() >= 5);
        assert!(poly.last().unwrap().x.is_nan());
    }

    #[test]
    fn flatten_culls_outside_and_simplifies_left_and_collinear() {
        let clip = IRect {
            left: 10,
            top: 10,
            right: 100,
            bottom: 100,
        };
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        // Completely above clip -> quad culled, closing edge also culled
        let verbs_culled = [0u8, 2, 5];
        let pts_culled = [
            Point::new(20.0, -50.0),
            Point::new(50.0, -100.0),
            Point::new(80.0, -50.0),
        ];
        let poly_culled =
            flatten_path(&verbs_culled, &pts_culled, &[], &id, true, clip, true, true);
        assert!(poly_culled.len() <= 2);

        // Completely left of clip -> simplified to single line segment (preserved for winding)
        let pts_left = [
            Point::new(-50.0, 20.0),
            Point::new(-100.0, 50.0),
            Point::new(-50.0, 80.0),
        ];
        let poly_left = flatten_path(&verbs_culled, &pts_left, &[], &id, true, clip, true, true);
        assert_eq!(poly_left[0], pts_left[0]);
        assert_eq!(poly_left[1], pts_left[2]);

        // Collinear quad produces exactly 1 segment
        let mut collinear_out = Vec::new();
        flatten_quad_into(
            [
                Point::new(0.0, 0.0),
                Point::new(50.0, 50.0),
                Point::new(100.0, 100.0),
            ],
            &mut collinear_out,
        );
        assert_eq!(collinear_out, vec![Point::new(100.0, 100.0)]);
    }

    #[test]
    fn atlas_upload_plan_and_straddle_to_next_slot() {
        let page = AtlasPageSnapshot {
            valid: true,
            row_count: 4,
            capacity_bytes: 4 * config::ATLAS_WIDTH_BYTES,
            used_bytes: config::ATLAS_WIDTH_BYTES + 100,
            uploaded_rows: 1,
            buffer_size: config::ATLAS_WIDTH_BYTES + 100,
        };
        let up = plan_page_upload(&page);
        assert!(up.needs_upload);
        assert_eq!(up.start_row, 1);
        assert_eq!(up.total_used_rows, 2);
        assert_eq!(up.pending_rows, 1);
        assert_eq!(up.padded_size, 2 * config::ATLAS_WIDTH_BYTES);
        assert_eq!(up.zero_pad_bytes, config::ATLAS_WIDTH_BYTES - 100);

        let straddle_to_slot1 = [
            AtlasPageSnapshot {
                valid: true,
                row_count: 1,
                capacity_bytes: config::ATLAS_WIDTH_BYTES,
                used_bytes: config::ATLAS_WIDTH_BYTES - 16,
                uploaded_rows: 0,
                buffer_size: config::ATLAS_WIDTH_BYTES + 48,
            },
            AtlasPageSnapshot::default(),
        ];
        assert_eq!(
            plan_finalize_run(0, &straddle_to_slot1, 0, 0),
            FinalizeRunAction::SpillToNextSlot {
                from_slot: 0,
                next_slot: 1,
                run_start_idx: config::ATLAS_WIDTH_BYTES - 16,
                run_bytes: 64
            }
        );
    }
}
