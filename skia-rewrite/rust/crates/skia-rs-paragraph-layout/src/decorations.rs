//! Safe Rust port of `Decorations.cpp`: thickness, position, paint/dash config,
//! wavy quadratic Bezier geometry, gap path cutting, and full decoration paint plan.

use crate::font_metrics_flags;
use crate::painter::{line_as_rect, DashPathEffect, COLOR_TRANSPARENT};
use crate::text_decoration;
use crate::{Rect, TextDecorationMode, TextDecorationStyle};

/// Spacing between the two strokes of a double decoration (`kDoubleDecorationSpacing`).
pub const DOUBLE_DECORATION_SPACING: f32 = 3.0_f32;

/// Subset of `SkFontMetrics` required by `Decorations`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DecorationFontMetrics {
    pub flags: u32,
    pub x_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

/// Resolved paint configuration from `Decorations::calculatePaint`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DecorationPaintConfig {
    pub color: u32,
    pub stroke_width: f32,
    pub dash: Option<DashPathEffect>,
}

/// One relative quadratic Bezier segment (`rQuadTo(dx1, dy1, dx2, dy2)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WaveQuad {
    pub dx1: f32,
    pub dy1: f32,
    pub dx2: f32,
    pub dy2: f32,
}

/// Horizontal line segment `[x0, x1]` at `y` produced by `Decorations::calculateGaps`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapSegment {
    pub x0: f32,
    pub x1: f32,
    pub y: f32,
}

/// A single decoration pass computed by `plan_decorations`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecorationDrawOp {
    /// Draw wavy path offset by `(x, y)` (path computed with `calculate_waves(clip_width, thickness)`).
    Wavy {
        x: f32,
        y: f32,
        clip_width: f32,
        paint: DecorationPaintConfig,
    },
    /// Draw filled rect (`draw_line_as_rect`).
    FilledRect {
        rect: Rect,
        paint: DecorationPaintConfig,
    },
    /// Draw dashed/dotted line from `(x0, y)` to `(x1, y)`.
    Line {
        x0: f32,
        y: f32,
        x1: f32,
        paint: DecorationPaintConfig,
    },
    /// Translate by `(text_shift, 0)`, then compute and draw 1 or 2 gap paths.
    Gaps {
        text_shift: f32,
        rect1: Rect,
        has_rect2: bool,
        rect2: Rect,
        halo: f32,
        paint: DecorationPaintConfig,
    },
}

/// Matches `Decorations::calculateThickness`.
pub fn calculate_thickness(
    font_size: f32,
    metrics: &DecorationFontMetrics,
    dec_type: u32,
    thickness_multiplier: f32,
) -> f32 {
    let mut thickness = font_size / 14.0_f32;

    if (metrics.flags & font_metrics_flags::UNDERLINE_THICKNESS_VALID) != 0
        && metrics.underline_thickness > 0.0_f32
    {
        thickness = metrics.underline_thickness;
    }

    if dec_type == text_decoration::LINE_THROUGH
        && (metrics.flags & font_metrics_flags::STRIKEOUT_THICKNESS_VALID) != 0
        && metrics.strikeout_thickness > 0.0_f32
    {
        thickness = metrics.strikeout_thickness;
    }

    thickness * thickness_multiplier
}

/// Matches `Decorations::calculatePosition`.
pub fn calculate_position(
    decoration: u32,
    ascent: f32,
    metrics: &DecorationFontMetrics,
    thickness: f32,
) -> f32 {
    match decoration {
        text_decoration::UNDERLINE => {
            let pos = if (metrics.flags & font_metrics_flags::UNDERLINE_POSITION_VALID) != 0
                && metrics.underline_position > 0.0_f32
            {
                metrics.underline_position
            } else {
                thickness
            };
            pos - ascent
        }
        text_decoration::OVERLINE => -ascent,
        text_decoration::LINE_THROUGH => {
            let pos = if (metrics.flags & font_metrics_flags::STRIKEOUT_POSITION_VALID) != 0 {
                metrics.strikeout_position
            } else {
                metrics.x_height / -2.0_f32
            };
            pos - ascent
        }
        _ => 0.0_f32,
    }
}

/// Matches `Decorations::calculatePaint`.
pub fn calculate_paint(
    font_size: f32,
    dec_style: TextDecorationStyle,
    dec_color: u32,
    text_color: u32,
    thickness: f32,
) -> DecorationPaintConfig {
    let scale_factor = font_size / 14.0_f32;
    let dash = match dec_style {
        TextDecorationStyle::Dotted => Some(DashPathEffect::new(
            1.0_f32 * scale_factor,
            1.5_f32 * scale_factor,
        )),
        TextDecorationStyle::Dashed => Some(DashPathEffect::new(
            4.0_f32 * scale_factor,
            2.0_f32 * scale_factor,
        )),
        _ => None,
    };
    let color = if dec_color == COLOR_TRANSPARENT {
        text_color
    } else {
        dec_color
    };
    DecorationPaintConfig {
        color,
        stroke_width: thickness,
        dash,
    }
}

/// Matches `Decorations::calculateWaves` (starting from `moveTo(0, 0)`).
pub fn calculate_waves(clip_width: f32, thickness: f32) -> Vec<WaveQuad> {
    let mut quads = Vec::new();
    let mut wave_count: i32 = 0;
    let mut x_start: f32 = 0.0;
    let quarter_wave: f32 = thickness;

    if quarter_wave > 0.0_f32 {
        while x_start + quarter_wave * 2.0_f32 < clip_width {
            let dy1 = if wave_count % 2 != 0 {
                quarter_wave
            } else {
                -quarter_wave
            };
            quads.push(WaveQuad {
                dx1: quarter_wave,
                dy1,
                dx2: quarter_wave * 2.0_f32,
                dy2: 0.0_f32,
            });
            x_start += quarter_wave * 2.0_f32;
            wave_count += 1;
        }
    }

    let remaining = clip_width - x_start;
    if remaining > 0.0_f32 {
        let rem_d = remaining as f64;
        let qw_d = quarter_wave as f64;
        let sign = if wave_count % 2 == 0 { -1.0_f64 } else { 1.0_f64 };
        let x1 = rem_d / 2.0_f64;
        let y1 = (rem_d / 2.0_f64) * sign;
        let x2 = rem_d;
        let y2 = (rem_d - rem_d * rem_d / (qw_d * 2.0_f64)) * sign;
        quads.push(WaveQuad {
            dx1: x1 as f32,
            dy1: y1 as f32,
            dx2: x2 as f32,
            dy2: y2 as f32,
        });
    }
    quads
}

/// Computes the shifted vertical intercept bounds `[rect.top - baseline, rect.bottom - baseline]`.
#[inline]
pub fn gap_intercept_bounds(rect: Rect, baseline: f32) -> [f32; 2] {
    [rect.top - baseline, rect.bottom - baseline]
}

/// Matches `Decorations::calculateGaps` path construction from `getIntercepts` pairs.
/// Each returned `GapSegment` corresponds to a visible horizontal stroke from `x0` to `x1` at `y`.
/// Note: matching Skia's `SkPathBuilder`: `moveTo(rect.left, rect.top)` followed by `lineTo(end, top).moveTo(start, top)`
/// for each accepted gap, and final `lineTo(rect.right, top)` if `intersections.is_empty() || rect.right - start > halo`.
pub fn calculate_gap_segments(
    rect: Rect,
    halo: f32,
    intersections: &[f32],
) -> (f32, f32, Vec<GapSegment>, Option<f32>) {
    // Returns (initial_move_x, y, segments, trailing_move_x) so C++ can emit exact moveTo/lineTo verbs.
    let y = rect.top;
    let mut start = rect.left;
    let mut segments = Vec::new();
    let mut trailing_move_x: Option<f32> = None;

    let mut i = 0usize;
    while i + 1 < intersections.len() {
        let end = intersections[i] - halo;
        if end - start >= halo {
            let seg_start = start;
            start = intersections[i + 1] + halo;
            segments.push(GapSegment {
                x0: seg_start,
                x1: end,
                y,
            });
            trailing_move_x = Some(start);
        }
        i += 2;
    }

    if intersections.is_empty() || rect.right - start > halo {
        segments.push(GapSegment {
            x0: start,
            x1: rect.right,
            y,
        });
        trailing_move_x = None;
    }

    (rect.left, y, segments, trailing_move_x)
}

/// Plans all draw operations for `Decorations::paint`.
#[allow(clippy::too_many_arguments)]
pub fn plan_decoration_ops(
    dec_type: u32,
    dec_mode: TextDecorationMode,
    dec_style_raw: u32,
    dec_color: u32,
    text_color: u32,
    thickness_multiplier: f32,
    font_size: f32,
    metrics: &DecorationFontMetrics,
    run_correct_ascent: f32,
    run_ascent: f32,
    run_baseline_shift: f32,
    clip: Rect,
    text_shift: f32,
) -> (f32, f32, Vec<DecorationDrawOp>) {
    let mut ops = Vec::new();
    if dec_type == text_decoration::NO_DECORATION {
        return (0.0, 0.0, ops);
    }

    let thickness = calculate_thickness(font_size, metrics, dec_type, thickness_multiplier);
    let mut last_position = 0.0_f32;

    for &decoration in &text_decoration::ALL {
        if (dec_type & decoration) == 0 {
            continue;
        }

        let ascent = if decoration == text_decoration::OVERLINE {
            run_correct_ascent - run_ascent + run_baseline_shift
        } else {
            run_correct_ascent
        };

        let position = calculate_position(decoration, ascent, metrics, thickness);
        last_position = position;

        let dec_style = match TextDecorationStyle::from_u32(dec_style_raw) {
            Some(s) => s,
            None => continue,
        };
        let paint = calculate_paint(font_size, dec_style, dec_color, text_color, thickness);

        let width = clip.width();
        let x = clip.left;
        let y = clip.top + position;

        let draw_gaps =
            dec_mode == TextDecorationMode::Gaps && dec_type == text_decoration::UNDERLINE;

        match dec_style {
            TextDecorationStyle::Wavy => {
                ops.push(DecorationDrawOp::Wavy {
                    x,
                    y,
                    clip_width: width,
                    paint,
                });
            }
            TextDecorationStyle::Double => {
                let bottom = y + DOUBLE_DECORATION_SPACING;
                if draw_gaps {
                    let left = x - text_shift;
                    ops.push(DecorationDrawOp::Gaps {
                        text_shift,
                        rect1: Rect::from_xywh(left, y, width, thickness),
                        has_rect2: true,
                        rect2: Rect::from_xywh(left, bottom, width, thickness),
                        halo: thickness,
                        paint,
                    });
                } else {
                    ops.push(DecorationDrawOp::FilledRect {
                        rect: line_as_rect(x, y, width, paint.stroke_width),
                        paint,
                    });
                    ops.push(DecorationDrawOp::FilledRect {
                        rect: line_as_rect(x, bottom, width, paint.stroke_width),
                        paint,
                    });
                }
            }
            TextDecorationStyle::Dashed | TextDecorationStyle::Dotted => {
                if draw_gaps {
                    let left = x - text_shift;
                    ops.push(DecorationDrawOp::Gaps {
                        text_shift,
                        rect1: Rect::from_xywh(left, y, width, thickness),
                        has_rect2: false,
                        rect2: Rect::empty(),
                        halo: 0.0_f32,
                        paint,
                    });
                } else {
                    ops.push(DecorationDrawOp::Line {
                        x0: x,
                        y,
                        x1: x + width,
                        paint,
                    });
                }
            }
            TextDecorationStyle::Solid => {
                if draw_gaps {
                    let left = x - text_shift;
                    ops.push(DecorationDrawOp::Gaps {
                        text_shift,
                        rect1: Rect::from_xywh(left, y, width, thickness),
                        has_rect2: false,
                        rect2: Rect::empty(),
                        halo: thickness,
                        paint,
                    });
                } else {
                    ops.push(DecorationDrawOp::FilledRect {
                        rect: line_as_rect(x, y, width, paint.stroke_width),
                        paint,
                    });
                }
            }
        }
    }

    (thickness, last_position, ops)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thickness_and_position_calculation() {
        let metrics = DecorationFontMetrics {
            flags: font_metrics_flags::UNDERLINE_THICKNESS_VALID
                | font_metrics_flags::UNDERLINE_POSITION_VALID
                | font_metrics_flags::STRIKEOUT_THICKNESS_VALID
                | font_metrics_flags::STRIKEOUT_POSITION_VALID,
            x_height: -8.0,
            underline_thickness: 1.5,
            underline_position: 2.0,
            strikeout_thickness: 1.25,
            strikeout_position: -4.5,
        };
        assert_eq!(
            calculate_thickness(14.0, &metrics, text_decoration::UNDERLINE, 2.0),
            3.0
        );
        assert_eq!(
            calculate_thickness(14.0, &metrics, text_decoration::LINE_THROUGH, 2.0),
            2.5
        );
        // Combined flags != kLineThrough -> uses underline thickness
        assert_eq!(
            calculate_thickness(
                14.0,
                &metrics,
                text_decoration::UNDERLINE | text_decoration::LINE_THROUGH,
                1.0
            ),
            1.5
        );

        assert_eq!(
            calculate_position(text_decoration::UNDERLINE, -10.0, &metrics, 1.5),
            12.0
        );
        assert_eq!(
            calculate_position(text_decoration::OVERLINE, -10.0, &metrics, 1.5),
            10.0
        );
        assert_eq!(
            calculate_position(text_decoration::LINE_THROUGH, -10.0, &metrics, 1.5),
            5.5
        );

        // Fallback when flags are not valid
        let empty = DecorationFontMetrics {
            x_height: -8.0,
            ..Default::default()
        };
        assert_eq!(
            calculate_thickness(28.0, &empty, text_decoration::UNDERLINE, 1.0),
            2.0
        );
        assert_eq!(
            calculate_position(text_decoration::UNDERLINE, -10.0, &empty, 2.0),
            12.0
        );
        assert_eq!(
            calculate_position(text_decoration::LINE_THROUGH, -10.0, &empty, 2.0),
            14.0
        );
    }

    #[test]
    fn waves_geometry() {
        let quads = calculate_waves(5.0, 1.0);
        // x=0..2 (wave 0, up), x=2..4 (wave 1, down), remaining=1.0 (wave 2, up)
        assert_eq!(quads.len(), 3);
        assert_eq!(quads[0], WaveQuad { dx1: 1.0, dy1: -1.0, dx2: 2.0, dy2: 0.0 });
        assert_eq!(quads[1], WaveQuad { dx1: 1.0, dy1: 1.0, dx2: 2.0, dy2: 0.0 });
        assert_eq!(quads[2], WaveQuad { dx1: 0.5, dy1: -0.5, dx2: 1.0, dy2: -0.5 });
    }

    #[test]
    fn gaps_calculation() {
        let rect = Rect::from_ltrb(0.0, 10.0, 100.0, 12.0);
        // No intersections -> spans entire rect
        let (_, _, segs, trail) = calculate_gap_segments(rect, 2.0, &[]);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0], GapSegment { x0: 0.0, x1: 100.0, y: 10.0 });
        assert!(trail.is_none());

        // With intersection [20, 30] and halo 2: [0, 18] and [32, 100]
        let (_, _, segs, trail) = calculate_gap_segments(rect, 2.0, &[20.0, 30.0]);
        assert_eq!(segs.len(), 2);
        assert_eq!(segs[0], GapSegment { x0: 0.0, x1: 18.0, y: 10.0 });
        assert_eq!(segs[1], GapSegment { x0: 32.0, x1: 100.0, y: 10.0 });
        assert!(trail.is_none());

        // Tail shorter than halo is dropped
        let (_, _, segs, trail) = calculate_gap_segments(rect, 2.0, &[20.0, 97.0]);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0], GapSegment { x0: 0.0, x1: 18.0, y: 10.0 });
        assert_eq!(trail, Some(99.0));
    }

    #[test]
    fn plan_double_solid_and_gaps() {
        let metrics = DecorationFontMetrics::default();
        let (_, _, ops) = plan_decoration_ops(
            text_decoration::UNDERLINE,
            TextDecorationMode::Through,
            TextDecorationStyle::Double as u32,
            0,
            0xFF000000,
            1.0,
            14.0,
            &metrics,
            -10.0,
            -10.0,
            0.0,
            Rect::from_xywh(5.0, 0.0, 40.0, 14.0),
            0.0,
        );
        assert_eq!(ops.len(), 2);
        match ops[0] {
            DecorationDrawOp::FilledRect { rect, paint } => {
                assert_eq!(paint.color, 0xFF000000);
                assert_eq!(rect.left, 5.0);
                assert_eq!(rect.right, 45.0);
            }
            _ => panic!("expected FilledRect"),
        }
    }
}
