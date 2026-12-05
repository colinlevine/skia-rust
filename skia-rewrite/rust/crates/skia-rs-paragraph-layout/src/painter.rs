//! Safe Rust port of `ParagraphPainterImpl.cpp` (`DashPathEffect`, `DecorationStyle`,
//! and `CanvasParagraphPainter` orchestration logic).

use crate::Rect;

/// Default transparent color matching `SK_ColorTRANSPARENT`.
pub const COLOR_TRANSPARENT: u32 = 0x0000_0000;

/// Dash interval pair `(on_length, off_length)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DashPathEffect {
    pub on_length: f32,
    pub off_length: f32,
}

impl DashPathEffect {
    #[inline]
    pub const fn new(on_length: f32, off_length: f32) -> Self {
        Self {
            on_length,
            off_length,
        }
    }

    /// Returns the 4-element dash interval array `[on, off, on, off]` used by `SkDashPathEffect`.
    #[inline]
    pub const fn intervals(&self) -> [f32; 4] {
        [
            self.on_length,
            self.off_length,
            self.on_length,
            self.off_length,
        ]
    }
}

/// Resolved paint parameters for `ParagraphPainter::DecorationStyle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecorationPaintParams {
    pub color: u32,
    pub stroke_width: f32,
    pub has_dash: bool,
    pub dash_intervals: [f32; 4],
    pub anti_alias: bool,
    pub is_stroke: bool,
}

impl DecorationPaintParams {
    /// Matches `ParagraphPainter::DecorationStyle::DecorationStyle()`.
    #[inline]
    pub const fn default_style() -> Self {
        Self::new(COLOR_TRANSPARENT, 0.0, None)
    }

    /// Matches `ParagraphPainter::DecorationStyle::DecorationStyle(color, strokeWidth, dash)`.
    #[inline]
    pub const fn new(color: u32, stroke_width: f32, dash: Option<DashPathEffect>) -> Self {
        match dash {
            Some(d) => Self {
                color,
                stroke_width,
                has_dash: true,
                dash_intervals: d.intervals(),
                anti_alias: true,
                is_stroke: true,
            },
            None => Self {
                color,
                stroke_width,
                has_dash: false,
                dash_intervals: [0.0; 4],
                anti_alias: true,
                is_stroke: true,
            },
        }
    }
}

/// Returns whether `CanvasParagraphPainter::drawTextShadow` attaches a blur mask filter.
#[inline]
pub fn shadow_needs_blur(blur_sigma: f32) -> bool {
    blur_sigma != 0.0_f32
}

/// Converts a butt-capped horizontal line `(x, y, width)` with `stroke_width` into the
/// filled rectangle `{x, y - radius, x + width, y + radius}` used by `draw_line_as_rect`.
#[inline]
pub fn line_as_rect(x: f32, y: f32, width: f32, stroke_width: f32) -> Rect {
    let radius = stroke_width * 0.5_f32;
    Rect::from_ltrb(x, y - radius, x + width, y + radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoration_style_params() {
        let def = DecorationPaintParams::default_style();
        assert_eq!(def.color, 0);
        assert_eq!(def.stroke_width, 0.0);
        assert!(!def.has_dash);
        assert!(def.anti_alias);
        assert!(def.is_stroke);

        let dashed = DecorationPaintParams::new(0xFF112233, 2.0, Some(DashPathEffect::new(4.0, 2.0)));
        assert_eq!(dashed.color, 0xFF112233);
        assert_eq!(dashed.stroke_width, 2.0);
        assert!(dashed.has_dash);
        assert_eq!(dashed.dash_intervals, [4.0, 2.0, 4.0, 2.0]);
    }

    #[test]
    fn shadow_and_line_rect() {
        assert!(!shadow_needs_blur(0.0));
        assert!(shadow_needs_blur(1.5));
        let r = line_as_rect(10.0, 20.0, 50.0, 2.0);
        assert_eq!(r, Rect::from_ltrb(10.0, 19.0, 60.0, 21.0));
    }
}
