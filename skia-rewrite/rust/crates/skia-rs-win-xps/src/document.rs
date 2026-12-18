//! XPS document & sheet coordinate scaling, PPM mask conversion, image-rect clipping,
//! and clip/save-layer opacity state tracking.

use crate::types::{
    matrix_map_rect, matrix_post_scale, matrix_rect_to_rect_or_identity, SkIRectVal, SkLtrbRect,
    XpsMatrix, XpsSize,
};

/// XPS physical resolution is fixed at 96 DPI (XPS Spec 11.1).
pub const XPS_DPI: f32 = 96.0;

/// Exact inches per meter (`10000 / 254` = `1 / 0.0254`).
pub const INCHES_PER_METER: f32 = 10000.0 / 254.0;

/// Target XPS physical units per meter (`96 * 10000 / 254`).
pub const TARGET_UNITS_PER_METER: f32 = XPS_DPI * INCHES_PER_METER;

/// Default PDF/XPS point density (`72 * 10000 / 254 = 360000 / 127` points per meter).
pub const POINTS_PER_METER: f64 = 360000.0 / 127.0;

/// Default device dimensions used by `SkXPSDocument` (`10000 x 10000`).
pub const XPS_DOCUMENT_DEVICE_EXTENT: i32 = 10000;

/// Document-level units/pixels per meter metrics computed in `SkXPSDocument::SkXPSDocument`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsDocumentMetrics {
    pub units_per_meter_x: f32,
    pub units_per_meter_y: f32,
    pub pixels_per_meter_x: f32,
    pub pixels_per_meter_y: f32,
}

/// Computes `SkXPSDocument`'s `fUnitsPerMeter` and `fPixelsPerMeter` from `Options::dpi`.
///
/// Mirrors `SkXPSDocument.cpp`:
/// - `kPointsPerMeter = 360000.0 / 127.0`
/// - `pixelsPerMeterScale = dpi * 5000.0 / 127.0`
pub fn compute_document_metrics(dpi: f32) -> XpsDocumentMetrics {
    let units = POINTS_PER_METER as f32;
    let pixels = (dpi as f64 * 5000.0 / 127.0) as f32;
    XpsDocumentMetrics {
        units_per_meter_x: units,
        units_per_meter_y: units,
        pixels_per_meter_x: pixels,
        pixels_per_meter_y: pixels,
    }
}

/// Page scale matrix & physical page dimensions computed in `SkXPSDevice::endSheet`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsSheetEndPlan {
    pub scale_x: f32,
    pub scale_y: f32,
    pub geom_to_phys: XpsMatrix,
    pub page_size: XpsSize,
}

/// Computes the geometry-to-physical scale canvas transform and final XPS `pageSize`.
///
/// Mirrors `SkXPSDevice::endSheet` (XPS Spec 11.1: 96 DPI).
pub fn compute_sheet_end_plan(
    units_per_meter_x: f32,
    units_per_meter_y: f32,
    canvas_width: f32,
    canvas_height: f32,
) -> XpsSheetEndPlan {
    let scale_x = TARGET_UNITS_PER_METER / units_per_meter_x;
    let scale_y = TARGET_UNITS_PER_METER / units_per_meter_y;
    XpsSheetEndPlan {
        scale_x,
        scale_y,
        geom_to_phys: XpsMatrix::scale(scale_x, scale_y),
        page_size: XpsSize::new(canvas_width * scale_x, canvas_height * scale_y),
    }
}

/// Result of `SkXPSDevice::convertToPpm` for mask-filter rasterization.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsPpmPlan {
    pub ppu_scale_x: f32,
    pub ppu_scale_y: f32,
    pub scaled_matrix: [f32; 9],
    pub clip_irect: SkIRectVal,
}

/// Converts unit-space transform and device clip bounds to physical pixel-per-meter space.
///
/// Mirrors `SkXPSDevice::convertToPpm`:
/// - `ppuScale = pixelsPerMeter / unitsPerMeter`
/// - `matrix.postScale(ppuScale.x, ppuScale.y)`
/// - `clipRect = clip * ppuScale`, then `roundOut` (`floor` on left/top, `ceil` on right/bottom).
pub fn convert_to_ppm(
    pixels_per_meter_x: f32,
    pixels_per_meter_y: f32,
    units_per_meter_x: f32,
    units_per_meter_y: f32,
    matrix: &[f32; 9],
    clip: SkIRectVal,
) -> XpsPpmPlan {
    let ppu_x = pixels_per_meter_x / units_per_meter_x;
    let ppu_y = pixels_per_meter_y / units_per_meter_y;
    let scaled_matrix = matrix_post_scale(matrix, ppu_x, ppu_y);

    let left = (clip.left as f32 * ppu_x).floor() as i32;
    let top = (clip.top as f32 * ppu_y).floor() as i32;
    let right = (clip.right as f32 * ppu_x).ceil() as i32;
    let bottom = (clip.bottom as f32 * ppu_y).ceil() as i32;

    XpsPpmPlan {
        ppu_scale_x: ppu_x,
        ppu_scale_y: ppu_y,
        scaled_matrix,
        clip_irect: SkIRectVal {
            left,
            top,
            right,
            bottom,
        },
    }
}

/// Computes the opacity-mask image brush local transform for `SkXPSDevice::applyMask`.
///
/// Mirrors:
/// ```cpp
/// m.setTranslate(mask.fBounds.fLeft, mask.fBounds.fTop);
/// m.postScale(1.0f / ppuScale.fX, 1.0f / ppuScale.fY);
/// ```
pub fn compute_mask_brush_matrix(
    mask_left: i32,
    mask_top: i32,
    ppu_scale_x: f32,
    ppu_scale_y: f32,
) -> [f32; 9] {
    let inv_x = 1.0 / ppu_scale_x;
    let inv_y = 1.0 / ppu_scale_y;
    [
        inv_x,
        0.0,
        mask_left as f32 * inv_x,
        0.0,
        inv_y,
        mask_top as f32 * inv_y,
        0.0,
        0.0,
        1.0,
    ]
}

/// Computed image-shader transform and clipped destination rect for `SkXPSDevice::drawImageRect`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct XpsImageRectPlan {
    pub matrix: [f32; 9],
    pub actual_dst: SkLtrbRect,
}

/// Computes the source-to-destination transform and clipped destination rect for `drawImageRect`.
///
/// Returns `None` if the requested `src` rect does not intersect the bitmap bounds.
pub fn plan_draw_image_rect(
    bitmap_width: i32,
    bitmap_height: i32,
    src: Option<SkLtrbRect>,
    dst: SkLtrbRect,
) -> Option<XpsImageRectPlan> {
    if bitmap_width <= 0 || bitmap_height <= 0 {
        return None;
    }
    let bitmap_bounds = SkLtrbRect::new(0.0, 0.0, bitmap_width as f32, bitmap_height as f32);
    let src_bounds = src.unwrap_or(bitmap_bounds);
    let matrix = matrix_rect_to_rect_or_identity(src_bounds, dst);

    let actual_dst = match src {
        None => dst,
        Some(s) if bitmap_bounds.contains_rect(s) => dst,
        Some(s) => {
            let clipped = s.intersect(bitmap_bounds)?;
            matrix_map_rect(&matrix, clipped)
        }
    };

    Some(XpsImageRectPlan { matrix, actual_dst })
}

/// Layer opacity & clip tracking stack for XPS save-layer / canvas nesting.
#[derive(Clone, Debug, PartialEq)]
pub struct XpsLayerState {
    pub opacity: f32,
    pub has_clip: bool,
    pub clip_bounds: SkLtrbRect,
}

/// Manages nested canvas layer state (clip bounds + accumulated opacity) for XPS devices.
#[derive(Clone, Debug)]
pub struct XpsLayerStack {
    layers: Vec<XpsLayerState>,
}

impl Default for XpsLayerStack {
    fn default() -> Self {
        Self::new()
    }
}

impl XpsLayerStack {
    pub fn new() -> Self {
        Self {
            layers: vec![XpsLayerState {
                opacity: 1.0,
                has_clip: false,
                clip_bounds: SkLtrbRect::default(),
            }],
        }
    }

    pub fn depth(&self) -> usize {
        self.layers.len()
    }

    pub fn current(&self) -> &XpsLayerState {
        self.layers
            .last()
            .expect("XpsLayerStack always has a root layer")
    }

    /// Pushes a save-layer with a layer alpha (`0..=255`) and optional clip bounds.
    pub fn push_layer(&mut self, alpha: u8, clip: Option<SkLtrbRect>) {
        let parent = self.current().clone();
        let layer_opacity = (alpha as f32 / 255.0).clamp(0.0, 1.0);
        let combined_opacity = (parent.opacity * layer_opacity).clamp(0.0, 1.0);
        let (has_clip, clip_bounds) = match (parent.has_clip, clip) {
            (false, None) => (false, SkLtrbRect::default()),
            (false, Some(c)) => (true, c),
            (true, None) => (true, parent.clip_bounds),
            (true, Some(c)) => (
                true,
                parent.clip_bounds.intersect(c).unwrap_or_default(),
            ),
        };
        self.layers.push(XpsLayerState {
            opacity: combined_opacity,
            has_clip,
            clip_bounds,
        });
    }

    /// Pops the top layer if depth > 1, returning the popped state.
    pub fn pop_layer(&mut self) -> Option<XpsLayerState> {
        if self.layers.len() > 1 {
            self.layers.pop()
        } else {
            None
        }
    }

    /// Combines an element's alpha with the current accumulated layer opacity.
    pub fn effective_opacity(&self, paint_alpha: u8) -> f32 {
        (self.current().opacity * (paint_alpha as f32 / 255.0)).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_metrics_at_72_and_300_dpi() {
        let m72 = compute_document_metrics(72.0);
        // 72 * 5000 / 127 == 360000 / 127
        assert!((m72.units_per_meter_x - m72.pixels_per_meter_x).abs() < 1e-4);

        let m300 = compute_document_metrics(300.0);
        assert!((m300.pixels_per_meter_x / m300.units_per_meter_x - (300.0 / 72.0)).abs() < 1e-4);
    }

    #[test]
    fn sheet_end_plan_72pt_to_96dpi() {
        let metrics = compute_document_metrics(72.0);
        // Letter page in points: 612 x 792 -> at 96 DPI should be 816 x 1056 (4/3 scale)
        let plan = compute_sheet_end_plan(
            metrics.units_per_meter_x,
            metrics.units_per_meter_y,
            612.0,
            792.0,
        );
        assert!((plan.scale_x - (96.0 / 72.0)).abs() < 1e-5);
        assert!((plan.page_size.width - 816.0).abs() < 1e-3);
        assert!((plan.page_size.height - 1056.0).abs() < 1e-3);
        assert_eq!(plan.geom_to_phys.m11, plan.scale_x);
        assert_eq!(plan.geom_to_phys.m22, plan.scale_y);
    }

    #[test]
    fn convert_to_ppm_scales_matrix_and_rounds_clip_out() {
        let id = [1.0, 0.0, 5.0, 0.0, 1.0, 10.0, 0.0, 0.0, 1.0];
        let clip = SkIRectVal {
            left: 1,
            top: 2,
            right: 11,
            bottom: 22,
        };
        let plan = convert_to_ppm(300.0, 300.0, 72.0, 72.0, &id, clip);
        let ratio = 300.0f32 / 72.0f32;
        assert!((plan.ppu_scale_x - ratio).abs() < 1e-5);
        assert!((plan.scaled_matrix[0] - ratio).abs() < 1e-5);
        assert!((plan.scaled_matrix[2] - 5.0 * ratio).abs() < 1e-4);
        assert_eq!(plan.clip_irect.left, (1.0 * ratio).floor() as i32);
        assert_eq!(plan.clip_irect.right, (11.0 * ratio).ceil() as i32);
    }

    #[test]
    fn mask_brush_matrix_inverts_ppu_scale() {
        let m = compute_mask_brush_matrix(20, 40, 2.0, 4.0);
        assert!((m[0] - 0.5).abs() < 1e-6);
        assert!((m[2] - 10.0).abs() < 1e-6);
        assert!((m[4] - 0.25).abs() < 1e-6);
        assert!((m[5] - 10.0).abs() < 1e-6);
    }

    #[test]
    fn draw_image_rect_clipping_and_disjoint_rejection() {
        // Full bitmap -> dst unchanged
        let dst = SkLtrbRect::new(10.0, 20.0, 110.0, 120.0);
        let full = plan_draw_image_rect(50, 50, None, dst).unwrap();
        assert_eq!(full.actual_dst, dst);

        // Partially out-of-bounds src -> clips actual_dst proportionally
        let src = SkLtrbRect::new(-50.0, 0.0, 50.0, 50.0);
        let partial = plan_draw_image_rect(50, 50, Some(src), dst).unwrap();
        // Visible half [0..50] maps to right half of dst [60..110]
        assert!((partial.actual_dst.left - 60.0).abs() < 1e-4);
        assert!((partial.actual_dst.right - 110.0).abs() < 1e-4);

        // Completely disjoint src -> None
        let disjoint = SkLtrbRect::new(100.0, 100.0, 150.0, 150.0);
        assert!(plan_draw_image_rect(50, 50, Some(disjoint), dst).is_none());
    }

    #[test]
    fn layer_stack_accumulates_opacity_and_clip() {
        let mut stack = XpsLayerStack::new();
        assert_eq!(stack.depth(), 1);
        assert!((stack.effective_opacity(255) - 1.0).abs() < 1e-6);

        stack.push_layer(128, Some(SkLtrbRect::new(0.0, 0.0, 100.0, 100.0)));
        stack.push_layer(128, Some(SkLtrbRect::new(50.0, 50.0, 200.0, 200.0)));
        assert_eq!(stack.depth(), 3);
        assert_eq!(
            stack.current().clip_bounds,
            SkLtrbRect::new(50.0, 50.0, 100.0, 100.0)
        );
        let expected_op = (128.0 / 255.0) * (128.0 / 255.0);
        assert!((stack.current().opacity - expected_op).abs() < 1e-5);

        assert!(stack.pop_layer().is_some());
        assert!(stack.pop_layer().is_some());
        assert!(stack.pop_layer().is_none()); // root stays
    }
}
