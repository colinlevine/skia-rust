//! Safe Rust port of `src/pdf/SkPDFShader.cpp`.

use crate::stack_state::Rect;

/// `SkTileMode` discriminants.
pub const TILE_MODE_CLAMP: i32 = 0;
pub const TILE_MODE_REPEAT: i32 = 1;
pub const TILE_MODE_MIRROR: i32 = 2;
pub const TILE_MODE_DECAL: i32 = 3;

/// Maximum bitmap area for fallback shader rasterization (`1024 * 1024`).
pub const MAX_FALLBACK_BITMAP_AREA: i32 = 1024 * 1024;

#[inline]
pub fn is_tiled(tile_mode: i32) -> bool {
    tile_mode == TILE_MODE_MIRROR || tile_mode == TILE_MODE_REPEAT
}

/// Exact port of `adjust_color` in `SkPDFShader.cpp`.
#[inline]
pub fn adjust_color(is_alpha_only_image: bool, paint_color: [f32; 4]) -> [f32; 4] {
    if is_alpha_only_image {
        paint_color
    } else {
        [0.0, 0.0, 0.0, paint_color[3]]
    }
}

/// Computed layout and pattern parameters for `make_image_shader`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ImageShaderLayout {
    pub device_bounds: Rect,
    pub pattern_bbox: Rect,
    pub pattern_device_w: i32,
    pub pattern_device_h: i32,
    pub canvas_translate_x: f32,
    pub canvas_translate_y: f32,
    pub pre_translate_x: f32,
    pub pre_translate_y: f32,
    pub tile_x: bool,
    pub tile_y: bool,
}

/// Computes `deviceBounds`, `patternDeviceSize`, `patternBBox`, and translations
/// for `make_image_shader` in `SkPDFShader.cpp`.
pub fn compute_image_shader_layout(
    mut device_bounds: Rect,
    img_w: i32,
    img_h: i32,
    tile_mode_x: i32,
    tile_mode_y: i32,
) -> ImageShaderLayout {
    let width = img_w as f32;
    let height = img_h as f32;
    let tiled_x = is_tiled(tile_mode_x);
    let tiled_y = is_tiled(tile_mode_y);

    if tiled_x || tiled_y {
        // SkRect::join with bitmapBounds (0, 0, width, height)
        if width > 0.0 && height > 0.0 {
            if device_bounds.is_empty() {
                device_bounds = Rect {
                    left: 0.0,
                    top: 0.0,
                    right: width,
                    bottom: height,
                };
            } else {
                device_bounds.left = device_bounds.left.min(0.0);
                device_bounds.top = device_bounds.top.min(0.0);
                device_bounds.right = device_bounds.right.max(width);
                device_bounds.bottom = device_bounds.bottom.max(height);
            }
        }
    }

    let db_w = device_bounds.right - device_bounds.left;
    let db_h = device_bounds.bottom - device_bounds.top;
    let pattern_device_w = db_w.ceil() as i32;
    let pattern_device_h = db_h.ceil() as i32;

    let mut pattern_bbox = Rect {
        left: -device_bounds.left,
        top: -device_bounds.top,
        right: width - device_bounds.left,
        bottom: height - device_bounds.top,
    };

    if tile_mode_x == TILE_MODE_MIRROR {
        pattern_bbox.right += width;
    }
    if tile_mode_y == TILE_MODE_MIRROR {
        pattern_bbox.bottom += height;
    }

    if tile_mode_x == TILE_MODE_CLAMP || tile_mode_x == TILE_MODE_DECAL {
        if device_bounds.left < 0.0 {
            pattern_bbox.left = 0.0;
        }
        if device_bounds.right > width {
            pattern_bbox.right = db_w;
        }
    }

    if tile_mode_y == TILE_MODE_CLAMP || tile_mode_y == TILE_MODE_DECAL {
        if device_bounds.top < 0.0 {
            pattern_bbox.top = 0.0;
        }
        if device_bounds.bottom > height {
            pattern_bbox.bottom = db_h;
        }
    }

    ImageShaderLayout {
        device_bounds,
        pattern_bbox,
        pattern_device_w,
        pattern_device_h,
        canvas_translate_x: -device_bounds.left,
        canvas_translate_y: -device_bounds.top,
        pre_translate_x: device_bounds.left,
        pre_translate_y: device_bounds.top,
        tile_x: tiled_x,
        tile_y: tiled_y,
    }
}

/// Computed parameters for `make_fallback_shader`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct FallbackShaderParams {
    pub width: i32,
    pub height: i32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub inv_scale_x: f32,
    pub inv_scale_y: f32,
    pub translate_x: f32,
    pub translate_y: f32,
}

/// Exact port of fallback raster size & transform calculation in `make_fallback_shader`.
pub fn compute_fallback_shader_params(
    surface_bbox_w: i32,
    surface_bbox_h: i32,
    shader_rect: Rect,
) -> FallbackShaderParams {
    let bitmap_area = (surface_bbox_w as f32) * (surface_bbox_h as f32);
    let mut raster_scale = 1.0f32;
    if bitmap_area > (MAX_FALLBACK_BITMAP_AREA as f32) {
        raster_scale *= ((MAX_FALLBACK_BITMAP_AREA as f32) / bitmap_area).sqrt();
    }
    let width = ((raster_scale * (surface_bbox_w as f32)).ceil() as i32)
        .clamp(1, MAX_FALLBACK_BITMAP_AREA);
    let height = ((raster_scale * (surface_bbox_h as f32)).ceil() as i32)
        .clamp(1, MAX_FALLBACK_BITMAP_AREA);
    let sr_w = shader_rect.right - shader_rect.left;
    let sr_h = shader_rect.bottom - shader_rect.top;
    let scale_x = (width as f32) / sr_w;
    let scale_y = (height as f32) / sr_h;
    FallbackShaderParams {
        width,
        height,
        scale_x,
        scale_y,
        inv_scale_x: 1.0 / scale_x,
        inv_scale_y: 1.0 / scale_y,
        translate_x: shader_rect.left,
        translate_y: shader_rect.top,
    }
}

/// Serializes a tiling pattern dictionary matching `SkPDFUtils::PopulateTilingPatternDict`.
pub fn serialize_tiling_pattern_dict(
    bbox: Rect,
    tile_x: bool,
    tile_y: bool,
    resources_raw: Vec<u8>,
    matrix9: &[f32; 9],
) -> Vec<u8> {
    skia_rs_pdf_core::pdf_obj::make_tiling_pattern_dict(
        [bbox.left, bbox.top, bbox.right, bbox.bottom],
        tile_x,
        tile_y,
        resources_raw,
        matrix9,
    )
    .to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_tiled_and_adjust_color() {
        assert!(!is_tiled(TILE_MODE_CLAMP));
        assert!(is_tiled(TILE_MODE_REPEAT));
        assert!(is_tiled(TILE_MODE_MIRROR));
        assert!(!is_tiled(TILE_MODE_DECAL));

        assert_eq!(
            adjust_color(true, [0.2, 0.4, 0.6, 0.8]),
            [0.2, 0.4, 0.6, 0.8]
        );
        assert_eq!(
            adjust_color(false, [0.2, 0.4, 0.6, 0.8]),
            [0.0, 0.0, 0.0, 0.8]
        );
    }

    #[test]
    fn test_image_shader_layout_clamp_and_mirror() {
        let db = Rect {
            left: -10.0,
            top: -5.0,
            right: 50.0,
            bottom: 40.0,
        };
        let layout = compute_image_shader_layout(db, 20, 15, TILE_MODE_CLAMP, TILE_MODE_MIRROR);
        assert_eq!(layout.pattern_device_w, 60);
        assert_eq!(layout.pattern_device_h, 45);
        assert!(!layout.tile_x);
        assert!(layout.tile_y);
        assert_eq!(layout.pattern_bbox.left, 0.0);
        assert_eq!(layout.pattern_bbox.right, 60.0);
        assert_eq!(layout.pattern_bbox.top, 5.0);
        assert_eq!(layout.pattern_bbox.bottom, 35.0); // 15 - (-5) + 15
    }

    #[test]
    fn test_fallback_shader_params_clamps_area() {
        let params = compute_fallback_shader_params(
            2048,
            2048,
            Rect {
                left: 10.0,
                top: 20.0,
                right: 110.0,
                bottom: 220.0,
            },
        );
        // area = 4M -> raster_scale = 0.5 -> 1024x1024
        assert_eq!(params.width, 1024);
        assert_eq!(params.height, 1024);
        assert_eq!(params.translate_x, 10.0);
        assert_eq!(params.translate_y, 20.0);
    }
}
