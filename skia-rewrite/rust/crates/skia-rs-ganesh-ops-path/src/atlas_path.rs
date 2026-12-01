//! Safe Rust port of `AtlasInstancedHelper.cpp`, `AtlasPathRenderer.cpp`,
//! `AtlasRenderTask.cpp`, and `DrawAtlasPathOp.cpp`.

use crate::types::{AaType, CanDrawPath, FillRule};
use crate::{next_pow2, prev_pow2};
use skia_rs_geometry::{cpp_min_f32, IPoint, IRect, Matrix, Rect};

/// Matches `AtlasInstancedHelper::ShaderFlags`.
pub const ATLAS_FLAG_NONE: u32 = 0;
pub const ATLAS_FLAG_INVERT_COVERAGE: u32 = 1 << 0;
pub const ATLAS_FLAG_CHECK_BOUNDS: u32 = 1 << 1;
pub const ATLAS_NUM_SHADER_FLAGS: i32 = 2;

/// Constants matching `AtlasPathRenderer.cpp`.
pub const ATLAS_INITIAL_SIZE: i32 = 512;
pub const ATLAS_MAX_PATH_HEIGHT: i32 = 256;
pub const ATLAS_MAX_PATH_HEIGHT_WITH_MSAA_FALLBACK: i32 = 128;
pub const ATLAS_MAX_PATH_WIDTH: i32 = 1024;
pub const ATLAS_DEFAULT_MAX_SIZE: f32 = 2048.0;

/// Matches `GrModulateAtlasCoverageEffect::Flags`.
pub const MODULATE_ATLAS_FLAG_NONE: u32 = 0;
pub const MODULATE_ATLAS_FLAG_INVERT_COVERAGE: u32 = 1 << 0;
pub const MODULATE_ATLAS_FLAG_CHECK_BOUNDS: u32 = 1 << 1;

/// Matches `AtlasInstancedHelper::writeInstanceData`.
/// Returns `(floats, float_count)` where `float_count` is 4 (no `kCheckBounds`) or 6 (`kCheckBounds`).
pub fn pack_atlas_instance_data(
    shader_flags: u32,
    loc_x: i16,
    loc_y: i16,
    path_dev_ibounds: IRect,
    transposed_in_atlas: bool,
) -> ([f32; 6], usize) {
    let encoded_x = if transposed_in_atlas {
        (-(loc_x as i32) - 1) as f32
    } else {
        ((loc_x as i32) + 1) as f32
    };
    let mut out = [
        encoded_x,
        loc_y as f32,
        path_dev_ibounds.left as f32,
        path_dev_ibounds.top as f32,
        0.0,
        0.0,
    ];
    if (shader_flags & ATLAS_FLAG_CHECK_BOUNDS) != 0 {
        out[4] = path_dev_ibounds.width() as f32;
        out[5] = path_dev_ibounds.height() as f32;
        (out, 6)
    } else {
        (out, 4)
    }
}

/// Matches `AtlasInstancedHelper::setUniformData`.
#[inline]
pub fn compute_atlas_adjust_uniform(atlas_width: i32, atlas_height: i32) -> [f32; 2] {
    [1.0_f32 / (atlas_width as f32), 1.0_f32 / (atlas_height as f32)]
}

/// Generated SkSL pieces for `AtlasInstancedHelper::injectShaderCode`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AtlasInjectedSksl {
    pub vert_main: String,
    pub vert_bounds: String,
    pub frag_prefix: String,
    pub frag_lookup_coord: String,
    pub frag_suffix: String,
    pub frag_output: String,
}

/// Builds exact SkSL fragments matching `AtlasInstancedHelper::injectShaderCode`.
pub fn build_atlas_injected_sksl(
    shader_flags: u32,
    dev_coord_var: &str,
    atlas_coord_vs_out: &str,
    atlas_coord_fs_in: &str,
    atlas_bounds_vs_out: &str,
    atlas_bounds_fs_in: &str,
    atlas_adjust_name: &str,
    output_coverage: &str,
) -> AtlasInjectedSksl {
    let vert_main = format!(
        "float2 atlasTopLeft = float2(abs(locations.x) - 1, locations.y);\
         float2 devTopLeft = locations.zw;\
         bool transposed = locations.x < 0;\
         float2 atlasCoord = {dev} - devTopLeft;\
         if (transposed) {{\
         atlasCoord = atlasCoord.yx;\
         }}\
         atlasCoord += atlasTopLeft;\
         {vs_out} = atlasCoord * {adj};",
        dev = dev_coord_var,
        vs_out = atlas_coord_vs_out,
        adj = atlas_adjust_name
    );

    let (vert_bounds, frag_prefix, frag_lookup_coord, frag_suffix) =
        if (shader_flags & ATLAS_FLAG_CHECK_BOUNDS) != 0 {
            (
                format!(
                    "float4 atlasBounds = atlasTopLeft.xyxy + (transposed ? sizeInAtlas.00yx: sizeInAtlas.00xy);\
                     {b_out} = atlasBounds * {adj}.xyxy;",
                    b_out = atlas_bounds_vs_out,
                    adj = atlas_adjust_name
                ),
                format!(
                    "half atlasCoverage = 0;\
                     float2 atlasCoord = {c_in};\
                     float4 atlasBounds = {b_in};\
                     if (all(greaterThan(atlasCoord, atlasBounds.xy)) &&\
                     all(lessThan(atlasCoord, atlasBounds.zw))) {{\
                     atlasCoverage = ",
                    c_in = atlas_coord_fs_in,
                    b_in = atlas_bounds_fs_in
                ),
                "atlasCoord".to_string(),
                ".a;}".to_string(),
            )
        } else {
            (
                String::new(),
                "half atlasCoverage = ".to_string(),
                atlas_coord_fs_in.to_string(),
                ".a;".to_string(),
            )
        };

    let frag_output = if (shader_flags & ATLAS_FLAG_INVERT_COVERAGE) != 0 {
        format!("{} *= (1 - atlasCoverage);", output_coverage)
    } else {
        format!("{} *= atlasCoverage;", output_coverage)
    };

    AtlasInjectedSksl {
        vert_main,
        vert_bounds,
        frag_prefix,
        frag_lookup_coord,
        frag_suffix,
        frag_output,
    }
}

/// Generated vertex SkSL for `DrawAtlasPathShader::Impl::onEmitCode`.
pub fn build_draw_atlas_path_vertex_sksl(
    vertex_id_support: bool,
    uses_local_coords: bool,
) -> String {
    let mut s = String::new();
    if vertex_id_support {
        s.push_str("float2 unitCoord = float2(sk_VertexID & 1, sk_VertexID >> 1);");
    }
    s.push_str("float2 devCoord = mix(fillBounds.xy, fillBounds.zw, unitCoord);");
    if uses_local_coords {
        s.push_str(
            "float2x2 M = float2x2(affineMatrix.xy, affineMatrix.zw);\
             float2 localCoord = inverse(M) * (devCoord - translate);",
        );
    }
    s
}

/// Atlas sizing parameters initialized by `AtlasPathRenderer::AtlasPathRenderer(GrDirectContext*)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AtlasSizeConfig {
    pub atlas_max_size: f32,
    pub atlas_max_path_width: f32,
    pub atlas_initial_size: i32,
}

/// Computes `fAtlasMaxSize`, `fAtlasMaxPathWidth`, `fAtlasInitialSize` matching `AtlasPathRenderer` ctor.
pub fn compute_atlas_size_config(
    max_texture_atlas_size: f32,
    max_preferred_render_target_size: i32,
) -> AtlasSizeConfig {
    let clamped = cpp_min_f32(max_texture_atlas_size, max_preferred_render_target_size as f32);
    let atlas_max_size = prev_pow2(clamped as i32) as f32;
    let atlas_max_path_width = cpp_min_f32(ATLAS_MAX_PATH_WIDTH as f32, atlas_max_size);
    let atlas_initial_size = next_pow2(ATLAS_INITIAL_SIZE.min(atlas_max_size as i32));
    AtlasSizeConfig {
        atlas_max_size,
        atlas_max_path_width,
        atlas_initial_size,
    }
}

/// Matches `AtlasPathRenderer::IsSupported`.
#[inline]
pub const fn is_atlas_supported(
    is_direct_context: bool,
    internal_multisample_count: i32,
    tessellation_supported: bool,
) -> bool {
    is_direct_context && internal_multisample_count > 1 && tessellation_supported
}

/// Matches `AtlasPathRenderer::pathFitsInAtlas`.
pub fn path_fits_in_atlas(
    path_dev_bounds: Rect,
    fallback_aa_type: AaType,
    atlas_max_path_width: f32,
) -> bool {
    let max_h = if matches!(fallback_aa_type, AaType::Msaa) {
        ATLAS_MAX_PATH_HEIGHT_WITH_MSAA_FALLBACK as f32
    } else {
        ATLAS_MAX_PATH_HEIGHT as f32
    };
    let atlas_max_path_height_p2 = max_h * max_h;
    let w = path_dev_bounds.right.ceil() - path_dev_bounds.left.floor();
    let h = path_dev_bounds.bottom.ceil() - path_dev_bounds.top.floor();
    w <= atlas_max_path_width && h <= atlas_max_path_width && (w * h) <= atlas_max_path_height_p2
}

/// Matches `is_visible` in `AtlasPathRenderer.cpp` (NaN-safe positive logic).
#[inline]
pub fn is_visible(path_dev_bounds: Rect, clip_bounds: IRect) -> bool {
    if !(path_dev_bounds.left < path_dev_bounds.right
        && path_dev_bounds.top < path_dev_bounds.bottom)
    {
        return false;
    }
    path_dev_bounds.left < (clip_bounds.right as f32)
        && path_dev_bounds.top < (clip_bounds.bottom as f32)
        && path_dev_bounds.right > (clip_bounds.left as f32)
        && path_dev_bounds.bottom > (clip_bounds.top as f32)
}

/// Matches `AtlasPathRenderer::AtlasPathKey` (40 bytes / 10 `u32` words).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AtlasPathKeyData {
    pub path_gen_id: u64,
    pub affine_matrix: [f32; 6],
    pub fill_rule: u32,
    pub padding: u32,
}

/// Matches `AtlasPathRenderer::AtlasPathKey::set`.
pub fn build_atlas_path_key(m: &Matrix, path_gen_id: u32, fill_rule: FillRule) -> AtlasPathKeyData {
    let mat = m.mat;
    AtlasPathKeyData {
        path_gen_id: path_gen_id as u64,
        affine_matrix: [mat[0], mat[1], mat[2], mat[3], mat[4], mat[5]],
        fill_rule: fill_rule as u32,
        padding: 0,
    }
}

/// Placement dimensions computed in `AtlasPathRenderer::addPathToAtlas`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct AtlasPlacement {
    pub dev_ibounds: IRect,
    pub width_in_atlas: i32,
    pub height_in_atlas: i32,
    pub transposed_in_atlas: bool,
}

/// Computes `devIBounds`, `widthInAtlas`, `heightInAtlas`, and `transposedInAtlas`.
pub fn compute_atlas_placement(path_dev_bounds: Rect) -> AtlasPlacement {
    let dev_ibounds = path_dev_bounds.round_out();
    let mut width_in_atlas = dev_ibounds.width();
    let mut height_in_atlas = dev_ibounds.height();
    let transposed_in_atlas = if next_pow2(width_in_atlas) == next_pow2(height_in_atlas) {
        width_in_atlas > height_in_atlas
    } else {
        height_in_atlas > width_in_atlas
    };
    if transposed_in_atlas {
        std::mem::swap(&mut height_in_atlas, &mut width_in_atlas);
    }
    AtlasPlacement {
        dev_ibounds,
        width_in_atlas,
        height_in_atlas,
        transposed_in_atlas,
    }
}

/// Matches `AtlasPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
pub fn atlas_can_draw_path(
    is_simple_fill: bool,
    aa_type: AaType,
    proxy_num_samples: i32,
    known_to_be_convex: bool,
    has_path_effect: bool,
    has_perspective: bool,
    path_dev_bounds: Rect,
    atlas_max_path_width: f32,
) -> CanDrawPath {
    let ok = is_simple_fill
        && !matches!(aa_type, AaType::None)
        && (proxy_num_samples == 1 || !known_to_be_convex)
        && !has_path_effect
        && !has_perspective
        && path_fits_in_atlas(path_dev_bounds, aa_type, atlas_max_path_width);
    if ok {
        CanDrawPath::Yes
    } else {
        CanDrawPath::No
    }
}

/// Result of clip atlas matrix + `GrModulateAtlasCoverageEffect::Flags` calculation.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AtlasClipParams {
    pub atlas_matrix: Matrix,
    pub flags: u32,
}

/// Matches `AtlasPathRenderer::makeAtlasClipEffect` matrix & flag computation.
pub fn compute_atlas_clip_params(
    loc_x: i16,
    loc_y: i16,
    dev_ibounds: IRect,
    draw_bounds: IRect,
    transposed_in_atlas: bool,
    is_inverse_fill: bool,
) -> AtlasClipParams {
    let ax = loc_x as f32;
    let ay = loc_y as f32;
    let atlas_matrix = if !transposed_in_atlas {
        Matrix::translate(ax - (dev_ibounds.left as f32), ay - (dev_ibounds.top as f32))
    } else {
        let mut m = Matrix::identity();
        m.set9(&[
            0.0,
            1.0,
            ax - (dev_ibounds.top as f32),
            1.0,
            0.0,
            ay - (dev_ibounds.left as f32),
            0.0,
            0.0,
            1.0,
        ]);
        m
    };

    let mut flags = MODULATE_ATLAS_FLAG_NONE;
    if is_inverse_fill {
        flags |= MODULATE_ATLAS_FLAG_INVERT_COVERAGE;
    }
    let contains = dev_ibounds.left <= draw_bounds.left
        && dev_ibounds.top <= draw_bounds.top
        && dev_ibounds.right >= draw_bounds.right
        && dev_ibounds.bottom >= draw_bounds.bottom
        && !dev_ibounds.is_empty()
        && !draw_bounds.is_empty();
    if !contains {
        flags |= MODULATE_ATLAS_FLAG_CHECK_BOUNDS;
    }
    AtlasClipParams { atlas_matrix, flags }
}

/// Matches `AtlasRenderTask::addPath` matrix adjustment (`pathToAtlasMatrix`).
pub fn compute_path_to_atlas_matrix(
    view_matrix: &Matrix,
    path_dev_top_left: IPoint,
    loc_x: i16,
    loc_y: i16,
    transposed_in_atlas: bool,
) -> Matrix {
    if transposed_in_atlas {
        let mut m = view_matrix.mat;
        m.swap(0, 3);
        m.swap(1, 4);
        let tx = m[2];
        let ty = m[5];
        m[2] = ty - (path_dev_top_left.y as f32) + (loc_x as f32);
        m[5] = tx - (path_dev_top_left.x as f32) + (loc_y as f32);
        let mut out = Matrix::identity();
        out.set9(&m);
        out
    } else {
        let mut out = *view_matrix;
        out.post_translate(
            (loc_x as i32 - path_dev_top_left.x) as f32,
            (loc_y as i32 - path_dev_top_left.y) as f32,
        );
        out
    }
}

/// Matches `AtlasRenderTask::onMakeClosed` clear and cover pass planning.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AtlasClosePlan {
    pub clear_as_draw: bool,
    pub reset_stencil_on_cover: bool,
    pub cover_rect: Rect,
}

pub fn plan_atlas_close(
    draw_rect: Rect,
    perform_color_clears_as_draws: bool,
    perform_stencil_clears_as_draws: bool,
    discard_stencil_values_after_render_pass: bool,
) -> AtlasClosePlan {
    let clear_as_draw = perform_color_clears_as_draws || perform_stencil_clears_as_draws;
    let reset_stencil_on_cover = !discard_stencil_values_after_render_pass;
    let cover_rect = if reset_stencil_on_cover {
        draw_rect.make_inset(-1.0, -1.0)
    } else {
        draw_rect
    };
    AtlasClosePlan {
        clear_as_draw,
        reset_stencil_on_cover,
        cover_rect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_atlas_size_config_and_fit() {
        let cfg = compute_atlas_size_config(2048.0, 4096);
        assert_eq!(cfg.atlas_max_size, 2048.0);
        assert_eq!(cfg.atlas_max_path_width, 1024.0);
        assert_eq!(cfg.atlas_initial_size, 512);

        // 100x100 fits for both MSAA (128^2=16384) and Coverage (256^2=65536)
        let small = Rect::from_ltrb(0.0, 0.0, 100.0, 100.0);
        assert!(path_fits_in_atlas(small, AaType::Msaa, cfg.atlas_max_path_width));
        assert!(path_fits_in_atlas(
            small,
            AaType::Coverage,
            cfg.atlas_max_path_width
        ));

        // 200x200 = 40000 fits for Coverage but NOT MSAA
        let med = Rect::from_ltrb(0.0, 0.0, 200.0, 200.0);
        assert!(!path_fits_in_atlas(med, AaType::Msaa, cfg.atlas_max_path_width));
        assert!(path_fits_in_atlas(
            med,
            AaType::Coverage,
            cfg.atlas_max_path_width
        ));
    }

    #[test]
    fn test_atlas_placement_transpose_rules() {
        // 200 x 30 => next_pow2(200)=256, next_pow2(30)=32 => different bands, h < w => not transposed
        let wide = compute_atlas_placement(Rect::from_ltrb(0.0, 0.0, 200.0, 30.0));
        assert!(!wide.transposed_in_atlas);
        assert_eq!(wide.width_in_atlas, 200);
        assert_eq!(wide.height_in_atlas, 30);

        // 30 x 200 => different bands, h > w => transposed
        let tall = compute_atlas_placement(Rect::from_ltrb(0.0, 0.0, 30.0, 200.0));
        assert!(tall.transposed_in_atlas);
        assert_eq!(tall.width_in_atlas, 200);
        assert_eq!(tall.height_in_atlas, 30);

        // 60 x 50 => both in pow2 band 64 => w > h => transposed to use larger dim as height
        let same_band = compute_atlas_placement(Rect::from_ltrb(0.0, 0.0, 60.0, 50.0));
        assert!(same_band.transposed_in_atlas);
        assert_eq!(same_band.width_in_atlas, 50);
        assert_eq!(same_band.height_in_atlas, 60);
    }

    #[test]
    fn test_pack_instance_data_and_sksl() {
        let (data, n) = pack_atlas_instance_data(
            ATLAS_FLAG_CHECK_BOUNDS,
            0,
            10,
            IRect::from_ltrb(5, 6, 25, 36),
            true,
        );
        assert_eq!(n, 6);
        assert_eq!(data, [-1.0, 10.0, 5.0, 6.0, 20.0, 30.0]);

        let sksl = build_atlas_injected_sksl(
            ATLAS_FLAG_INVERT_COVERAGE | ATLAS_FLAG_CHECK_BOUNDS,
            "devCoord",
            "v_ac",
            "f_ac",
            "v_ab",
            "f_ab",
            "u_adj",
            "outCov",
        );
        assert!(sksl.vert_main.contains("abs(locations.x) - 1"));
        assert!(sksl.vert_bounds.contains("sizeInAtlas.00yx"));
        assert!(sksl.frag_output.contains("1 - atlasCoverage"));
    }

    #[test]
    fn test_is_visible_nan_safe() {
        let clip = IRect::from_ltrb(0, 0, 100, 100);
        assert!(is_visible(Rect::from_ltrb(10.0, 10.0, 20.0, 20.0), clip));
        assert!(!is_visible(Rect::from_ltrb(10.0, 10.0, 10.0, 20.0), clip));
        assert!(!is_visible(Rect::from_ltrb(f32::NAN, 0.0, 10.0, 10.0), clip));
    }
}
