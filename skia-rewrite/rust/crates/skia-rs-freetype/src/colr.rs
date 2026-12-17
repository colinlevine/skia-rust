#![forbid(unsafe_code)]

//! COLRv0 / COLRv1 paint preparation, gradient stop normalization, conical
//! negative-radius truncation/projection, sweep gradient angle conversion,
//! COLRv1 transforms, ClipBox bounds, and OT-SVG matrix math matching
//! `src/ports/SkFontHost_FreeType_common.cpp` bit-for-bit.

use crate::fixed::{ft_fixed_to_scalar, ft_pos_fdot6_to_scalar};
use skia_rs_geometry::{
    scalar_nearly_zero, Matrix, Point, Rect, SK_SCALAR_NEARLY_ZERO, SK_SCALAR_PI,
};

pub const FOREGROUND_COLOR_PALETTE_INDEX: u16 = 0xFFFF;

/// `FT_PaintExtend` values (from `ftcolor.h`).
pub const FT_COLR_PAINT_EXTEND_PAD: u32 = 0;
pub const FT_COLR_PAINT_EXTEND_REPEAT: u32 = 1;
pub const FT_COLR_PAINT_EXTEND_REFLECT: u32 = 2;

/// `SkTileMode` values (from `include/core/SkTileMode.h`).
pub const SK_TILE_MODE_CLAMP: u8 = 0;
pub const SK_TILE_MODE_REPEAT: u8 = 1;
pub const SK_TILE_MODE_MIRROR: u8 = 2;

/// `SkBlendMode` values (from `include/core/SkBlendMode.h`).
pub const SK_BLEND_CLEAR: u8 = 0;
pub const SK_BLEND_SRC: u8 = 1;
pub const SK_BLEND_DST: u8 = 2;
pub const SK_BLEND_SRC_OVER: u8 = 3;
pub const SK_BLEND_DST_OVER: u8 = 4;
pub const SK_BLEND_SRC_IN: u8 = 5;
pub const SK_BLEND_DST_IN: u8 = 6;
pub const SK_BLEND_SRC_OUT: u8 = 7;
pub const SK_BLEND_DST_OUT: u8 = 8;
pub const SK_BLEND_SRC_ATOP: u8 = 9;
pub const SK_BLEND_DST_ATOP: u8 = 10;
pub const SK_BLEND_XOR: u8 = 11;
pub const SK_BLEND_PLUS: u8 = 12;
pub const SK_BLEND_SCREEN: u8 = 14;
pub const SK_BLEND_OVERLAY: u8 = 15;
pub const SK_BLEND_DARKEN: u8 = 16;
pub const SK_BLEND_LIGHTEN: u8 = 17;
pub const SK_BLEND_COLOR_DODGE: u8 = 18;
pub const SK_BLEND_COLOR_BURN: u8 = 19;
pub const SK_BLEND_HARD_LIGHT: u8 = 20;
pub const SK_BLEND_SOFT_LIGHT: u8 = 21;
pub const SK_BLEND_DIFFERENCE: u8 = 22;
pub const SK_BLEND_EXCLUSION: u8 = 23;
pub const SK_BLEND_MULTIPLY: u8 = 24;
pub const SK_BLEND_HUE: u8 = 25;
pub const SK_BLEND_SATURATION: u8 = 26;
pub const SK_BLEND_COLOR: u8 = 27;
pub const SK_BLEND_LUMINOSITY: u8 = 28;

/// Exact match for `SkColrV1AlphaToFloat(uint16_t alpha)` (`alpha / 16384.0f`).
#[inline]
pub fn colrv1_alpha_to_float(alpha: u16) -> f32 {
    (alpha as f32) / 16384.0_f32
}

/// Exact match for `SkColor4f::FromColor(SkColor)`.
#[inline]
pub fn color4f_from_sk_color(c: u32) -> [f32; 4] {
    const INV_255: f32 = 1.0_f32 / 255.0_f32;
    let a = ((c >> 24) & 0xFF) as f32 * INV_255;
    let r = ((c >> 16) & 0xFF) as f32 * INV_255;
    let g = ((c >> 8) & 0xFF) as f32 * INV_255;
    let b = (c & 0xFF) as f32 * INV_255;
    [r, g, b, a]
}

/// Exact match for `ToSkTileMode(FT_PaintExtend)`.
#[inline]
pub fn to_sk_tile_mode(extend: u32) -> u8 {
    match extend {
        FT_COLR_PAINT_EXTEND_REPEAT => SK_TILE_MODE_REPEAT,
        FT_COLR_PAINT_EXTEND_REFLECT => SK_TILE_MODE_MIRROR,
        _ => SK_TILE_MODE_CLAMP,
    }
}

/// Exact match for `ToSkBlendMode(FT_Composite_Mode)`.
#[inline]
pub fn to_sk_blend_mode(composite_mode: u32) -> u8 {
    match composite_mode {
        0 => SK_BLEND_CLEAR,
        1 => SK_BLEND_SRC,
        2 => SK_BLEND_DST,
        3 => SK_BLEND_SRC_OVER,
        4 => SK_BLEND_DST_OVER,
        5 => SK_BLEND_SRC_IN,
        6 => SK_BLEND_DST_IN,
        7 => SK_BLEND_SRC_OUT,
        8 => SK_BLEND_DST_OUT,
        9 => SK_BLEND_SRC_ATOP,
        10 => SK_BLEND_DST_ATOP,
        11 => SK_BLEND_XOR,
        12 => SK_BLEND_PLUS,
        13 => SK_BLEND_SCREEN,
        14 => SK_BLEND_OVERLAY,
        15 => SK_BLEND_DARKEN,
        16 => SK_BLEND_LIGHTEN,
        17 => SK_BLEND_COLOR_DODGE,
        18 => SK_BLEND_COLOR_BURN,
        19 => SK_BLEND_HARD_LIGHT,
        20 => SK_BLEND_SOFT_LIGHT,
        21 => SK_BLEND_DIFFERENCE,
        22 => SK_BLEND_EXCLUSION,
        23 => SK_BLEND_MULTIPLY,
        24 => SK_BLEND_HUE,
        25 => SK_BLEND_SATURATION,
        26 => SK_BLEND_COLOR,
        27 => SK_BLEND_LUMINOSITY,
        _ => SK_BLEND_DST,
    }
}

/// Exact match for `lerpSkColor(SkColor4f c0, SkColor4f c1, float t)`.
#[inline]
pub fn lerp_color4f(c0: [f32; 4], c1: [f32; 4], t: f32) -> [f32; 4] {
    if t < 0.0 {
        return c0;
    }
    if t > 1.0 {
        return c1;
    }
    [
        c0[0] + (c1[0] - c0[0]) * t,
        c0[1] + (c1[1] - c0[1]) * t,
        c0[2] + (c1[2] - c0[2]) * t,
        c0[3] + (c1[3] - c0[3]) * t,
    ]
}

/// Exact match for `truncateToStopInterpolating` (lines 470-499).
pub fn truncate_to_stop_interpolating(
    zero_radius_stop: f32,
    colors: &mut Vec<[f32; 4]>,
    stops: &mut Vec<f32>,
    truncate_start: bool,
) {
    if stops.len() <= 1 || zero_radius_stop < stops[0] || *stops.last().unwrap() < zero_radius_stop
    {
        return;
    }

    let after_index = if truncate_start {
        stops.partition_point(|&s| s < zero_radius_stop)
    } else {
        stops.partition_point(|&s| s <= zero_radius_stop)
    };

    if after_index == 0 || after_index >= stops.len() {
        return;
    }

    let t = (zero_radius_stop - stops[after_index - 1])
        / (stops[after_index] - stops[after_index - 1]);
    let lerp_color = lerp_color4f(colors[after_index - 1], colors[after_index], t);

    if truncate_start {
        stops.drain(0..after_index);
        colors.drain(0..after_index);
        stops.insert(0, 0.0);
        colors.insert(0, lerp_color);
    } else {
        stops.truncate(after_index);
        colors.truncate(after_index);
        stops.push(1.0);
        colors.push(lerp_color);
    }
}

/// Exact match for `SkVectorProjection(SkPoint a, SkPoint b)`.
#[inline]
pub fn vector_projection(a: Point, b: Point) -> Point {
    let length = b.mag();
    if length == 0.0 {
        return Point::new(0.0, 0.0);
    }
    let mut b_norm = b;
    b_norm.normalize();
    let dot = a.x * b.x + a.y * b.y;
    let s = dot / length;
    Point::new(b_norm.x * s, b_norm.y * s)
}

#[derive(Copy, Clone, Debug)]
pub enum ColrTransform {
    Affine {
        xx: i64,
        xy: i64,
        dx: i64,
        yx: i64,
        yy: i64,
        dy: i64,
    },
    Translate {
        dx: i64,
        dy: i64,
    },
    Scale {
        scale_x: i64,
        scale_y: i64,
        center_x: i64,
        center_y: i64,
    },
    Rotate {
        angle: i64,
        center_x: i64,
        center_y: i64,
    },
    Skew {
        x_skew_angle: i64,
        y_skew_angle: i64,
        center_x: i64,
        center_y: i64,
    },
}

/// Exact port of `colrv1_transform` (lines 1157-1222).
pub fn colrv1_transform_to_matrix(t: &ColrTransform) -> Matrix {
    match *t {
        ColrTransform::Affine {
            xx,
            xy,
            dx,
            yx,
            yy,
            dy,
        } => {
            let mut m = Matrix::identity();
            m.set9(&[
                ft_fixed_to_scalar(xx),
                -ft_fixed_to_scalar(xy),
                ft_fixed_to_scalar(dx),
                -ft_fixed_to_scalar(yx),
                ft_fixed_to_scalar(yy),
                -ft_fixed_to_scalar(dy),
                0.0,
                0.0,
                1.0,
            ]);
            m
        }
        ColrTransform::Translate { dx, dy } => {
            Matrix::translate(ft_fixed_to_scalar(dx), -ft_fixed_to_scalar(dy))
        }
        ColrTransform::Scale {
            scale_x,
            scale_y,
            center_x,
            center_y,
        } => {
            let mut m = Matrix::identity();
            m.set_scale_pivot(
                ft_fixed_to_scalar(scale_x),
                ft_fixed_to_scalar(scale_y),
                ft_fixed_to_scalar(center_x),
                -ft_fixed_to_scalar(center_y),
            );
            m
        }
        ColrTransform::Rotate {
            angle,
            center_x,
            center_y,
        } => {
            let mut m = Matrix::identity();
            m.set_rotate_pivot(
                -ft_fixed_to_scalar(angle) * 180.0_f32,
                ft_fixed_to_scalar(center_x),
                -ft_fixed_to_scalar(center_y),
            );
            m
        }
        ColrTransform::Skew {
            x_skew_angle,
            y_skew_angle,
            center_x,
            center_y,
        } => {
            let deg_to_rad = SK_SCALAR_PI / 180.0_f32;
            let x_deg = ft_fixed_to_scalar(x_skew_angle) * 180.0_f32;
            let x_rad = x_deg * deg_to_rad;
            let mut x_tan = x_rad.tan();
            if scalar_nearly_zero(x_tan, SK_SCALAR_NEARLY_ZERO) {
                x_tan = 0.0;
            }

            let y_deg = ft_fixed_to_scalar(y_skew_angle) * 180.0_f32;
            let y_rad = (-y_deg) * deg_to_rad;
            let mut y_tan = y_rad.tan();
            if scalar_nearly_zero(y_tan, SK_SCALAR_NEARLY_ZERO) {
                y_tan = 0.0;
            }

            let mut m = Matrix::identity();
            m.set_skew_pivot(
                x_tan,
                y_tan,
                ft_fixed_to_scalar(center_x),
                -ft_fixed_to_scalar(center_y),
            );
            m
        }
    }
}

/// Raw color stop fetched from FreeType's `FT_Get_Colorline_Stops`.
#[derive(Copy, Clone, Debug)]
pub struct RawColrStop {
    pub stop_offset: i64, // FT_Fixed (16.16)
    pub palette_index: u16,
    pub alpha: u16, // FT_F2Dot14 cast to uint16_t
}

/// Prepared Skia paint ready for `SkCanvas::drawPaint` / `SkCanvas::drawPath`.
#[derive(Clone, Debug, PartialEq)]
pub enum PreparedColrPaint {
    Solid([f32; 4]),
    LinearGradient {
        p0: [f32; 2],
        p1: [f32; 2],
        tile_mode: u8,
        stops: Vec<f32>,
        colors: Vec<[f32; 4]>,
    },
    RadialGradient {
        start: [f32; 2],
        start_radius: f32,
        end: [f32; 2],
        end_radius: f32,
        tile_mode: u8,
        stops: Vec<f32>,
        colors: Vec<[f32; 4]>,
    },
    SweepGradient {
        center: [f32; 2],
        start_angle: f32,
        end_angle: f32,
        tile_mode: u8,
        stops: Vec<f32>,
        colors: Vec<[f32; 4]>,
    },
}

fn resolve_colr_color(
    palette_index: u16,
    alpha: u16,
    palette: &[u32],
    foreground_color: u32,
) -> Option<[f32; 4]> {
    let mut color = if palette_index == FOREGROUND_COLOR_PALETTE_INDEX {
        color4f_from_sk_color(foreground_color)
    } else if (palette_index as usize) >= palette.len() {
        return None;
    } else {
        color4f_from_sk_color(palette[palette_index as usize])
    };
    color[3] *= colrv1_alpha_to_float(alpha);
    Some(color)
}

fn resolve_and_sort_stops(
    raw_stops: &[RawColrStop],
    palette: &[u32],
    foreground_color: u32,
) -> Option<(Vec<f32>, Vec<[f32; 4]>)> {
    if raw_stops.is_empty() {
        return None;
    }
    const COLOR_STOP_SHIFT: f32 = 65536.0_f32; // FT_ColorStop::stop_offset is FT_Fixed (16.16)
    let mut entries = Vec::with_capacity(raw_stops.len());
    for raw in raw_stops {
        let pos = (raw.stop_offset as f32) / COLOR_STOP_SHIFT;
        let color = resolve_colr_color(raw.palette_index, raw.alpha, palette, foreground_color)?;
        entries.push((pos, color));
    }
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut stops = Vec::with_capacity(entries.len());
    let mut colors = Vec::with_capacity(entries.len());
    for (p, c) in entries {
        stops.push(p);
        colors.push(c);
    }
    Some((stops, colors))
}

/// Exact port of `FT_COLR_PAINTFORMAT_SOLID` in `colrv1_configure_skpaint`.
pub fn prepare_solid_paint(
    palette_index: u16,
    alpha: u16,
    palette: &[u32],
    foreground_color: u32,
) -> Option<PreparedColrPaint> {
    resolve_colr_color(palette_index, alpha, palette, foreground_color)
        .map(PreparedColrPaint::Solid)
}

/// Exact port of `FT_COLR_PAINTFORMAT_LINEAR_GRADIENT` in `colrv1_configure_skpaint`.
#[allow(clippy::too_many_arguments)]
pub fn prepare_linear_gradient(
    p0_ft: [i64; 2],
    p1_ft: [i64; 2],
    p2_ft: [i64; 2],
    extend: u32,
    raw_stops: &[RawColrStop],
    palette: &[u32],
    foreground_color: u32,
) -> Option<PreparedColrPaint> {
    let (mut stops, mut colors) = resolve_and_sort_stops(raw_stops, palette, foreground_color)?;
    if stops.len() == 1 {
        return Some(PreparedColrPaint::Solid(colors[0]));
    }

    let p0 = Point::new(ft_fixed_to_scalar(p0_ft[0]), -ft_fixed_to_scalar(p0_ft[1]));
    let p1 = Point::new(ft_fixed_to_scalar(p1_ft[0]), -ft_fixed_to_scalar(p1_ft[1]));
    let p2 = Point::new(ft_fixed_to_scalar(p2_ft[0]), -ft_fixed_to_scalar(p2_ft[1]));

    let d1 = Point::new(p1.x - p0.x, p1.y - p0.y);
    let d2 = Point::new(p2.x - p0.x, p2.y - p0.y);
    let cross = d1.x * d2.y - d1.y * d2.x;
    if p1 == p0 || p2 == p0 || cross == 0.0 {
        return Some(PreparedColrPaint::Solid(colors[0]));
    }

    let perp_p2_p0 = Point::new(d2.y, -d2.x);
    let proj = vector_projection(d1, perp_p2_p0);
    let p3 = Point::new(p0.x + proj.x, p0.y + proj.y);

    let mut line0 = p0;
    let mut line1 = p3;

    let tile_mode = to_sk_tile_mode(extend);
    let mut color_stop_range = *stops.last().unwrap() - stops[0];
    if color_stop_range == 0.0 {
        if tile_mode != SK_TILE_MODE_CLAMP {
            return Some(PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));
        } else {
            stops.push(*stops.last().unwrap() + 1.0);
            colors.push(*colors.last().unwrap());
            color_stop_range = 1.0;
        }
    }

    if color_stop_range != 1.0 || stops[0] != 0.0 {
        let p0p3 = Point::new(p3.x - p0.x, p3.y - p0.y);
        let first_stop = stops[0];
        let last_stop = *stops.last().unwrap();
        line0 = Point::new(p0.x + p0p3.x * first_stop, p0.y + p0p3.y * first_stop);
        line1 = Point::new(p0.x + p0p3.x * last_stop, p0.y + p0p3.y * last_stop);

        let scale_factor = 1.0_f32 / color_stop_range;
        for s in &mut stops {
            *s = (*s - first_stop) * scale_factor;
        }
    }

    Some(PreparedColrPaint::LinearGradient {
        p0: [line0.x, line0.y],
        p1: [line1.x, line1.y],
        tile_mode,
        stops,
        colors,
    })
}

/// Exact port of `FT_COLR_PAINTFORMAT_RADIAL_GRADIENT` in `colrv1_configure_skpaint`.
#[allow(clippy::too_many_arguments)]
pub fn prepare_radial_gradient(
    c0_ft: [i64; 2],
    r0_ft: i64,
    c1_ft: [i64; 2],
    r1_ft: i64,
    extend: u32,
    raw_stops: &[RawColrStop],
    palette: &[u32],
    foreground_color: u32,
) -> Option<PreparedColrPaint> {
    let (mut stops, mut colors) = resolve_and_sort_stops(raw_stops, palette, foreground_color)?;
    if stops.len() == 1 {
        return Some(PreparedColrPaint::Solid(colors[0]));
    }

    let mut start = Point::new(ft_fixed_to_scalar(c0_ft[0]), -ft_fixed_to_scalar(c0_ft[1]));
    let mut start_radius = ft_fixed_to_scalar(r0_ft);
    let mut end = Point::new(ft_fixed_to_scalar(c1_ft[0]), -ft_fixed_to_scalar(c1_ft[1]));
    let mut end_radius = ft_fixed_to_scalar(r1_ft);

    let tile_mode = to_sk_tile_mode(extend);
    let mut color_stop_range = *stops.last().unwrap() - stops[0];
    if color_stop_range == 0.0 {
        if tile_mode != SK_TILE_MODE_CLAMP {
            return Some(PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));
        } else {
            stops.push(*stops.last().unwrap() + 1.0);
            colors.push(*colors.last().unwrap());
            color_stop_range = 1.0;
        }
    }

    if color_stop_range != 1.0 || stops[0] != 0.0 {
        let start_to_end = Point::new(end.x - start.x, end.y - start.y);
        let radius_diff = end_radius - start_radius;
        let scale_factor = 1.0_f32 / color_stop_range;
        let first_stop = stops[0];
        let last_stop = *stops.last().unwrap();

        let start_offset = Point::new(start_to_end.x * first_stop, start_to_end.y * first_stop);
        let end_offset = Point::new(start_to_end.x * last_stop, start_to_end.y * last_stop);

        end = Point::new(start.x + end_offset.x, start.y + end_offset.y);
        start = Point::new(start.x + start_offset.x, start.y + start_offset.y);
        end_radius = start_radius + radius_diff * last_stop;
        start_radius = start_radius + radius_diff * first_stop;

        for s in &mut stops {
            *s = (*s - first_stop) * scale_factor;
        }
    }

    if start_radius < 0.0 || end_radius < 0.0 {
        if start_radius == end_radius && start_radius < 0.0 {
            return Some(PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));
        }

        if tile_mode == SK_TILE_MODE_CLAMP {
            let start_to_end = Point::new(end.x - start.x, end.y - start.y);
            let radius_diff = end_radius - start_radius;
            let mut zero_radius_stop = 0.0_f32;
            let mut truncate_start = true;

            if start_radius < 0.0 {
                truncate_start = true;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                start_radius = 0.0;
                let diff = Point::new(
                    (end.x - start.x) * zero_radius_stop,
                    (end.y - start.y) * zero_radius_stop,
                );
                start = Point::new(start.x + diff.x, start.y + diff.y);
            }

            if end_radius < 0.0 {
                truncate_start = false;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                end_radius = 0.0;
                let diff = Point::new(
                    (end.x - start.x) * (1.0 - zero_radius_stop),
                    (end.y - start.y) * (1.0 - zero_radius_stop),
                );
                end = Point::new(end.x - diff.x, end.y - diff.y);
            }

            if !(start_radius == 0.0 && end_radius == 0.0) {
                truncate_to_stop_interpolating(
                    zero_radius_stop,
                    &mut colors,
                    &mut stops,
                    truncate_start,
                );
            } else if radius_diff > 0.0 {
                end = Point::new(start.x + start_to_end.x, start.y + start_to_end.y);
                end_radius = radius_diff;
                let last_c = *colors.last().unwrap();
                let last_s = *stops.last().unwrap();
                colors.clear();
                stops.clear();
                colors.push(last_c);
                stops.push(last_s);
            } else {
                start = Point::new(start.x - start_to_end.x, start.y - start_to_end.y);
                start_radius = -radius_diff;
                colors.truncate(1);
                stops.truncate(1);
            }
        } else {
            let round_integer_multiple = |factor_zero_crossing: f32, tm: u8| -> i32 {
                let mut rounded = if factor_zero_crossing > 0.0 {
                    factor_zero_crossing.ceil() as i32
                } else {
                    (factor_zero_crossing.floor() as i32) - 1
                };
                if tm == SK_TILE_MODE_MIRROR && rounded % 2 != 0 {
                    rounded += if rounded < 0 { -1 } else { 1 };
                }
                rounded
            };

            let start_to_end = Point::new(end.x - start.x, end.y - start.y);
            let radius_diff = end_radius - start_radius;
            let factor_zero_crossing = start_radius / (start_radius - end_radius);
            let in_range = (0.0..=1.0).contains(&factor_zero_crossing);
            let direction = if in_range && radius_diff < 0.0 {
                -1.0_f32
            } else {
                1.0_f32
            };
            let proj_factor =
                round_integer_multiple(factor_zero_crossing * direction, tile_mode) as f32;
            let delta = Point::new(start_to_end.x * proj_factor, start_to_end.y * proj_factor);
            start_radius += proj_factor * radius_diff;
            end_radius += proj_factor * radius_diff;
            start = Point::new(start.x + delta.x, start.y + delta.y);
            end = Point::new(end.x + delta.x, end.y + delta.y);
        }
    }

    Some(PreparedColrPaint::RadialGradient {
        start: [start.x, start.y],
        start_radius,
        end: [end.x, end.y],
        end_radius,
        tile_mode,
        stops,
        colors,
    })
}

/// Exact port of `FT_COLR_PAINTFORMAT_SWEEP_GRADIENT` in `colrv1_configure_skpaint`.
#[allow(clippy::too_many_arguments)]
pub fn prepare_sweep_gradient(
    center_ft: [i64; 2],
    start_angle_ft: i64,
    end_angle_ft: i64,
    extend: u32,
    raw_stops: &[RawColrStop],
    palette: &[u32],
    foreground_color: u32,
) -> Option<PreparedColrPaint> {
    let (mut stops, mut colors) = resolve_and_sort_stops(raw_stops, palette, foreground_color)?;
    if stops.len() == 1 {
        return Some(PreparedColrPaint::Solid(colors[0]));
    }

    let center = [
        ft_fixed_to_scalar(center_ft[0]),
        -ft_fixed_to_scalar(center_ft[1]),
    ];

    // Matches `SkFixedToScalar(sweepGradient.start_angle * 180.0f) + 180.0f`.
    let start_angle = ((start_angle_ft as f32) * 180.0_f32) * 1.525_878_9e-5_f32 + 180.0_f32;
    let end_angle = ((end_angle_ft as f32) * 180.0_f32) * 1.525_878_9e-5_f32 + 180.0_f32;

    let sector_angle = end_angle - start_angle;
    let tile_mode = to_sk_tile_mode(extend);
    if sector_angle == 0.0 && tile_mode != SK_TILE_MODE_CLAMP {
        return Some(PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));
    }

    let mut start_angle_scaled = start_angle + sector_angle * stops[0];
    let mut end_angle_scaled = start_angle + sector_angle * (*stops.last().unwrap());

    let mut color_stop_range = *stops.last().unwrap() - stops[0];
    if color_stop_range == 0.0 {
        if tile_mode != SK_TILE_MODE_CLAMP {
            return Some(PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));
        } else {
            stops.push(*stops.last().unwrap() + 1.0);
            colors.push(*colors.last().unwrap());
            color_stop_range = 1.0;
        }
    }

    let scale_factor = 1.0_f32 / color_stop_range;
    let start_offset = stops[0];
    for s in &mut stops {
        *s = (*s - start_offset) * scale_factor;
    }

    start_angle_scaled = 360.0_f32 - start_angle_scaled;
    end_angle_scaled = 360.0_f32 - end_angle_scaled;
    if start_angle_scaled >= end_angle_scaled {
        std::mem::swap(&mut start_angle_scaled, &mut end_angle_scaled);
        stops.reverse();
        colors.reverse();
        for s in &mut stops {
            *s = 1.0_f32 - *s;
        }
    }

    Some(PreparedColrPaint::SweepGradient {
        center,
        start_angle: start_angle_scaled,
        end_angle: end_angle_scaled,
        tile_mode,
        stops,
        colors,
    })
}

/// Computes bounding `SkRect` of a 4-corner `FT_ClipBox` (in 26.6 fixed point),
/// matching `SkScalerContext_FreeType::getColrV1Bounds` lines 1291-1306.
pub fn compute_clip_box_bounds(corners: [[i64; 2]; 4]) -> Rect {
    let mut x_min = corners[0][0];
    let mut x_max = corners[0][0];
    let mut y_min = corners[0][1];
    let mut y_max = corners[0][1];
    for &[x, y] in &corners[1..] {
        x_min = x_min.min(x);
        x_max = x_max.max(x);
        y_min = y_min.min(y);
        y_max = y_max.max(y);
    }
    Rect {
        left: ft_pos_fdot6_to_scalar(x_min),
        top: -ft_pos_fdot6_to_scalar(y_max),
        right: ft_pos_fdot6_to_scalar(x_max),
        bottom: -ft_pos_fdot6_to_scalar(y_min),
    }
}

/// Converts a 4-corner `FT_ClipBox` (26.6) into 4 Skia Y-down polygon vertices.
#[inline]
pub fn clip_box_polygon_points(corners: [[i64; 2]; 4]) -> [f32; 8] {
    [
        ft_pos_fdot6_to_scalar(corners[0][0]),
        -ft_pos_fdot6_to_scalar(corners[0][1]),
        ft_pos_fdot6_to_scalar(corners[1][0]),
        -ft_pos_fdot6_to_scalar(corners[1][1]),
        ft_pos_fdot6_to_scalar(corners[2][0]),
        -ft_pos_fdot6_to_scalar(corners[2][1]),
        ft_pos_fdot6_to_scalar(corners[3][0]),
        -ft_pos_fdot6_to_scalar(corners[3][1]),
    ]
}

/// Exact port of `SkScalerContextFTUtils::drawSVGGlyph` matrix calculation (lines 1608-1621).
#[allow(clippy::too_many_arguments)]
pub fn compute_svg_glyph_matrix(
    ft_mat_xx: i64,
    ft_mat_xy: i64,
    ft_mat_yx: i64,
    ft_mat_yy: i64,
    ft_delta_x: i64,
    ft_delta_y: i64,
    metrics_x_scale: i64,
    metrics_y_scale: i64,
    is_subpixel: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
) -> [f32; 9] {
    let mut m = Matrix::identity();
    m.set9(&[
        ft_fixed_to_scalar(ft_mat_xx),
        -ft_fixed_to_scalar(ft_mat_xy),
        ft_fixed_to_scalar(ft_delta_x),
        -ft_fixed_to_scalar(ft_mat_yx),
        ft_fixed_to_scalar(ft_mat_yy),
        -ft_fixed_to_scalar(ft_delta_y),
        0.0,
        0.0,
        1.0,
    ]);
    m.post_scale(
        ft_fixed_to_scalar(metrics_x_scale) / 64.0_f32,
        ft_fixed_to_scalar(metrics_y_scale) / 64.0_f32,
    );
    if is_subpixel {
        m.post_translate(
            crate::fixed::fixed_to_scalar(sub_x_fixed),
            crate::fixed::fixed_to_scalar(sub_y_fixed),
        );
    }
    m.mat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed::SK_FIXED_1;

    #[test]
    fn colr_solid_and_foreground_alpha() {
        let pal = [0xFFFF_0000u32]; // opaque red
        let p = prepare_solid_paint(0, 1 << 13, &pal, 0xFF00_00FF).unwrap();
        assert_eq!(p, PreparedColrPaint::Solid([1.0, 0.0, 0.0, 0.5]));

        let fg = prepare_solid_paint(FOREGROUND_COLOR_PALETTE_INDEX, 1 << 14, &pal, 0xFF00_00FF)
            .unwrap();
        assert_eq!(fg, PreparedColrPaint::Solid([0.0, 0.0, 1.0, 1.0]));

        // Out-of-bounds palette index returns None.
        assert!(prepare_solid_paint(5, 1 << 14, &pal, 0xFF00_00FF).is_none());
    }

    #[test]
    fn colr_linear_gradient_projection_and_normalization() {
        let pal = [0xFFFF_0000u32, 0xFF00_00FFu32];
        let stops = [
            RawColrStop {
                stop_offset: SK_FIXED_1 as i64 / 4, // 0.25
                palette_index: 0,
                alpha: 1 << 14,
            },
            RawColrStop {
                stop_offset: (SK_FIXED_1 as i64 * 3) / 4, // 0.75
                palette_index: 1,
                alpha: 1 << 14,
            },
        ];
        // p0=(0,0), p1=(100,0), p2=(0,100) => perp to p2-p0=(0,-100) is (-100,0) => p3=(100,0)
        let res = prepare_linear_gradient(
            [0, 0],
            [100 * (SK_FIXED_1 as i64), 0],
            [0, 100 * (SK_FIXED_1 as i64)],
            FT_COLR_PAINT_EXTEND_PAD,
            &stops,
            &pal,
            0xFF00_0000,
        )
        .unwrap();
        match res {
            PreparedColrPaint::LinearGradient {
                p0,
                p1,
                tile_mode,
                stops,
                ..
            } => {
                assert_eq!(tile_mode, SK_TILE_MODE_CLAMP);
                assert!((p0[0] - 25.0).abs() < 1e-4);
                assert!((p1[0] - 75.0).abs() < 1e-4);
                assert_eq!(stops, vec![0.0, 1.0]);
            }
            other => panic!("expected linear gradient, got {other:?}"),
        }
    }

    #[test]
    fn colr_radial_negative_radius_clamp_truncates() {
        let pal = [0xFFFF_0000u32, 0xFF00_FF00u32];
        let stops = [
            RawColrStop {
                stop_offset: 0,
                palette_index: 0,
                alpha: 1 << 14,
            },
            RawColrStop {
                stop_offset: SK_FIXED_1 as i64,
                palette_index: 1,
                alpha: 1 << 14,
            },
        ];
        // r0 = -10, r1 = 10 => zero radius at t=0.5 => midpoint color (0.5, 0.5, 0, 1)
        let res = prepare_radial_gradient(
            [0, 0],
            -10 * (SK_FIXED_1 as i64),
            [20 * (SK_FIXED_1 as i64), 0],
            10 * (SK_FIXED_1 as i64),
            FT_COLR_PAINT_EXTEND_PAD,
            &stops,
            &pal,
            0xFF00_0000,
        )
        .unwrap();
        match res {
            PreparedColrPaint::RadialGradient {
                start,
                start_radius,
                end,
                end_radius,
                stops,
                colors,
                ..
            } => {
                assert_eq!(start_radius, 0.0);
                assert_eq!(end_radius, 10.0);
                assert!((start[0] - 10.0).abs() < 1e-4);
                assert!((end[0] - 20.0).abs() < 1e-4);
                assert_eq!(stops, vec![0.0, 1.0]);
                assert!((colors[0][0] - 0.5).abs() < 1e-4);
                assert!((colors[0][1] - 0.5).abs() < 1e-4);
            }
            other => panic!("expected radial gradient, got {other:?}"),
        }
    }

    #[test]
    fn colr_sweep_reverses_ccw_to_cw() {
        let pal = [0xFFFF_0000u32, 0xFF00_00FFu32];
        let stops = [
            RawColrStop {
                stop_offset: 0,
                palette_index: 0,
                alpha: 1 << 14,
            },
            RawColrStop {
                stop_offset: SK_FIXED_1 as i64,
                palette_index: 1,
                alpha: 1 << 14,
            },
        ];
        // start=-1.0 (-180 -> 0 deg), end=0.0 (0 -> 180 deg) => reversed to [180, 360] with swapped colors
        let res = prepare_sweep_gradient(
            [0, 0],
            -(SK_FIXED_1 as i64),
            0,
            FT_COLR_PAINT_EXTEND_REPEAT,
            &stops,
            &pal,
            0xFF00_0000,
        )
        .unwrap();
        match res {
            PreparedColrPaint::SweepGradient {
                start_angle,
                end_angle,
                tile_mode,
                colors,
                ..
            } => {
                assert_eq!(tile_mode, SK_TILE_MODE_REPEAT);
                assert!((start_angle - 180.0).abs() < 1e-3);
                assert!((end_angle - 360.0).abs() < 1e-3);
                // Reversed: blue first, red second
                assert_eq!(colors[0], [0.0, 0.0, 1.0, 1.0]);
                assert_eq!(colors[1], [1.0, 0.0, 0.0, 1.0]);
            }
            other => panic!("expected sweep gradient, got {other:?}"),
        }
    }

    #[test]
    fn colr_transforms_and_blend_modes() {
        let tr = colrv1_transform_to_matrix(&ColrTransform::Translate {
            dx: 5 * (SK_FIXED_1 as i64),
            dy: 10 * (SK_FIXED_1 as i64),
        });
        assert_eq!(tr.mat[2], 5.0);
        assert_eq!(tr.mat[5], -10.0);

        let rot90 = colrv1_transform_to_matrix(&ColrTransform::Rotate {
            angle: SK_FIXED_1 as i64 / 2, // 90 deg CCW -> -90 deg in Y-down
            center_x: 0,
            center_y: 0,
        });
        assert!(rot90.mat[0].abs() < 1e-5);
        assert!((rot90.mat[1] - 1.0).abs() < 1e-5);
        assert!((rot90.mat[3] + 1.0).abs() < 1e-5);

        let sk = colrv1_transform_to_matrix(&ColrTransform::Skew {
            x_skew_angle: SK_FIXED_1 as i64 / 4, // 45 deg -> tan = 1.0
            y_skew_angle: 0,
            center_x: 0,
            center_y: 0,
        });
        assert!((sk.mat[1] - 1.0).abs() < 1e-4);
        assert_eq!(sk.mat[3], 0.0);

        assert_eq!(to_sk_blend_mode(3), SK_BLEND_SRC_OVER);
        assert_eq!(to_sk_blend_mode(23), SK_BLEND_MULTIPLY);
        assert_eq!(to_sk_blend_mode(27), SK_BLEND_LUMINOSITY);
        assert_eq!(to_sk_blend_mode(999), SK_BLEND_DST);
    }

    #[test]
    fn colr_radial_repeat_projection_and_svg_clipbox() {
        let pal = [0xFFFF_0000u32, 0xFF00_00FFu32];
        let stops = [
            RawColrStop {
                stop_offset: 0,
                palette_index: 0,
                alpha: 1 << 14,
            },
            RawColrStop {
                stop_offset: SK_FIXED_1 as i64,
                palette_index: 1,
                alpha: 1 << 14,
            },
        ];
        // Both radii negative & equal -> transparent
        let eq_neg = prepare_radial_gradient(
            [0, 0],
            -5 * (SK_FIXED_1 as i64),
            [10 * (SK_FIXED_1 as i64), 0],
            -5 * (SK_FIXED_1 as i64),
            FT_COLR_PAINT_EXTEND_PAD,
            &stops,
            &pal,
            0xFF00_0000,
        )
        .unwrap();
        assert_eq!(eq_neg, PreparedColrPaint::Solid([0.0, 0.0, 0.0, 0.0]));

        // Repeat mode with r0=-5, r1=5 -> projects positive circles
        let rep = prepare_radial_gradient(
            [0, 0],
            -5 * (SK_FIXED_1 as i64),
            [10 * (SK_FIXED_1 as i64), 0],
            5 * (SK_FIXED_1 as i64),
            FT_COLR_PAINT_EXTEND_REPEAT,
            &stops,
            &pal,
            0xFF00_0000,
        )
        .unwrap();
        match rep {
            PreparedColrPaint::RadialGradient {
                start_radius,
                end_radius,
                ..
            } => {
                assert!(start_radius >= 0.0 && end_radius >= 0.0);
            }
            other => panic!("expected radial gradient, got {other:?}"),
        }

        // ClipBox bounds & SVG glyph matrix
        let cb = compute_clip_box_bounds([[0, 0], [0, 640], [320, 640], [320, 0]]);
        assert_eq!(cb, Rect::make_ltrb(0.0, -10.0, 5.0, 0.0));

        let m = compute_svg_glyph_matrix(
            SK_FIXED_1 as i64,
            0,
            0,
            SK_FIXED_1 as i64,
            0,
            0,
            64 * (SK_FIXED_1 as i64),
            64 * (SK_FIXED_1 as i64),
            true,
            SK_FIXED_1 / 2,
            SK_FIXED_1 / 4,
        );
        assert_eq!(m[0], 1.0);
        assert_eq!(m[4], 1.0);
        assert_eq!(m[2], 0.5);
        assert_eq!(m[5], 0.25);
    }
}
