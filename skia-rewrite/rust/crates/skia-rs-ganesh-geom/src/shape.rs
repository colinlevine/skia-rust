//! Safe Rust port of `src/gpu/ganesh/geometry/GrShape.cpp` & `GrStyledShape.cpp`.

use skia_rs_geometry::rrect::{TYPE_EMPTY, TYPE_OVAL, TYPE_RECT};
use skia_rs_geometry::{
    cpp_max_f32, cpp_min_f32, scalar_nearly_equal, Point, RRect, Rect, SK_SCALAR_NEARLY_ZERO,
    SK_SCALAR_PI,
};

#[inline]
fn rrect_make_rect_xy(rect: Rect, rx: f32, ry: f32) -> RRect {
    let mut rr = RRect::make_empty();
    rr.set_rect_xy(rect, rx, ry);
    rr
}

pub const SIMPLIFY_SIMPLE_FILL: u32 = 0b001;
pub const SIMPLIFY_IGNORE_WINDING: u32 = 0b010;
pub const SIMPLIFY_MAKE_CANONICAL: u32 = 0b100;
pub const SIMPLIFY_ALL: u32 = 0b111;

pub const LINE_SEGMENT_MASK: u32 = 1 << 0;
pub const QUAD_SEGMENT_MASK: u32 = 1 << 1;
pub const CONIC_SEGMENT_MASK: u32 = 1 << 2;
pub const CUBIC_SEGMENT_MASK: u32 = 1 << 3;

pub const MAX_KEY_FROM_DATA_VERB_CNT: usize = 10;
pub const INHERITED_KEY_LIMIT: usize = 1024;

pub const DEFAULT_DIR_CW: bool = true;
pub const DEFAULT_START: u8 = 0;

/// Matches `GrShape::Type`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ShapeType {
    #[default]
    Empty = 0,
    Point = 1,
    Rect = 2,
    RRect = 3,
    Path = 4,
    Arc = 5,
    Line = 6,
}

impl ShapeType {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Empty,
            1 => Self::Point,
            2 => Self::Rect,
            3 => Self::RRect,
            4 => Self::Path,
            5 => Self::Arc,
            _ => Self::Line,
        }
    }
}

/// Matches `GrStyledShape::FillInversion`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FillInversion {
    Preserve = 0,
    Flip = 1,
    ForceNoninverted = 2,
    ForceInverted = 3,
}

impl FillInversion {
    #[inline]
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Preserve,
            1 => Self::Flip,
            2 => Self::ForceNoninverted,
            _ => Self::ForceInverted,
        }
    }
}

/// Matches `GrLineSegment`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LineSegment {
    pub p1: Point,
    pub p2: Point,
}

/// Matches `SkArc` (`fOval`, `fStartAngle`, `fSweepAngle`, `fType`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Arc {
    pub oval: Rect,
    pub start_angle: f32,
    pub sweep_angle: f32,
    pub is_wedge: bool,
}

/// Matches `SkStrokeRec::Style` (`kHairline=0, kFill=1, kStroke=2, kStrokeAndFill=3`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StrokeStyle {
    Hairline = 0,
    Fill = 1,
    Stroke = 2,
    StrokeAndFill = 3,
}

/// Matches `SkPaint::Cap` (`kButt=0, kRound=1, kSquare=2`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PaintCap {
    Butt = 0,
    Round = 1,
    Square = 2,
}

/// Matches `SkPaint::Join` (`kMiter=0, kRound=1, kBevel=2`).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PaintJoin {
    Miter = 0,
    Round = 1,
    Bevel = 2,
}

/// Pure non-path geometry payload for `GrShape`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct ShapeData {
    pub shape_type: ShapeType,
    pub start: u8,
    pub cw: bool,
    pub inverted: bool,
    pub point: Point,
    pub rect: Rect,
    pub rrect: RRect,
    pub arc: Arc,
    pub line: LineSegment,
}

/// Port of `GrShape::stateKey`.
#[inline]
pub fn shape_state_key(
    shape_type: ShapeType,
    path_fill_type: u32,
    inverted: bool,
    start: u8,
    cw: bool,
) -> u32 {
    let mut key = if shape_type == ShapeType::Path {
        path_fill_type
    } else if inverted {
        1
    } else {
        0
    };
    key |= (shape_type as u32) << 2;
    key |= (start as u32) << 5;
    key |= (if cw { 1u32 } else { 0u32 }) << 8;
    key
}

/// Matches C++ `std::fmod(x, y)`.
#[inline]
fn fmod_f32(x: f32, y: f32) -> f32 {
    x % y
}

/// Port of `GrShape::simplifyPoint`.
pub fn simplify_point(data: &mut ShapeData, pt: Point, flags: u32) {
    if (flags & SIMPLIFY_SIMPLE_FILL) != 0 {
        data.shape_type = ShapeType::Empty;
    } else if data.shape_type != ShapeType::Point {
        data.shape_type = ShapeType::Point;
        data.point = pt;
    }
}

/// Port of `GrShape::simplifyLine`.
pub fn simplify_line(data: &mut ShapeData, p1: Point, p2: Point, flags: u32) {
    if (flags & SIMPLIFY_SIMPLE_FILL) != 0 {
        data.shape_type = ShapeType::Empty;
    } else if p1 == p2 {
        simplify_point(data, p1, 0);
    } else {
        if data.shape_type != ShapeType::Line {
            data.shape_type = ShapeType::Line;
            data.line.p1 = p1;
            data.line.p2 = p2;
        }
        if (flags & SIMPLIFY_MAKE_CANONICAL) != 0
            && (data.line.p2.y < data.line.p1.y
                || (data.line.p2.y == data.line.p1.y && data.line.p2.x < data.line.p1.x))
        {
            std::mem::swap(&mut data.line.p1, &mut data.line.p2);
        }
    }
}

/// Port of `GrShape::simplifyRect`.
pub fn simplify_rect(data: &mut ShapeData, rect: Rect, cw: bool, start: u8, flags: u32) {
    if rect.width() == 0.0 || rect.height() == 0.0 {
        if (flags & SIMPLIFY_SIMPLE_FILL) != 0 {
            data.shape_type = ShapeType::Empty;
        } else if (rect.width() == 0.0) ^ (rect.height() == 0.0) {
            let mut p1 = Point::new(rect.left, rect.top);
            let mut p2 = Point::new(rect.right, rect.bottom);
            if start >= 2 && (flags & SIMPLIFY_IGNORE_WINDING) == 0 {
                std::mem::swap(&mut p1, &mut p2);
            }
            simplify_line(data, p1, p2, flags);
        } else {
            simplify_point(data, Point::new(rect.left, rect.top), flags);
        }
    } else {
        if data.shape_type != ShapeType::Rect {
            data.shape_type = ShapeType::Rect;
            data.rect = rect;
            data.cw = cw;
            data.start = start;
        }
        if (flags & SIMPLIFY_MAKE_CANONICAL) != 0 {
            data.rect = data.rect.make_sorted();
        }
    }
}

/// Port of `GrShape::simplifyRRect`.
pub fn simplify_rrect(data: &mut ShapeData, rrect: RRect, cw: bool, start: u8, flags: u32) {
    if rrect.rtype == TYPE_EMPTY || rrect.rtype == TYPE_RECT {
        let rect_start = (((start as u32) + 1) / 2) % 4;
        simplify_rect(data, rrect.rect, cw, rect_start as u8, flags);
    } else if data.shape_type != ShapeType::RRect {
        data.shape_type = ShapeType::RRect;
        data.rrect = rrect;
        data.cw = cw;
        data.start = start;
    }
}

/// Port of `GrShape::simplifyArc`.
pub fn simplify_arc(data: &mut ShapeData, flags: u32) -> bool {
    let arc = data.arc;
    let was_closed = arc.is_wedge;
    if arc.oval.is_empty() || arc.sweep_angle == 0.0 {
        if (flags & SIMPLIFY_SIMPLE_FILL) != 0 {
            data.shape_type = ShapeType::Empty;
        } else if arc.sweep_angle == 0.0 {
            let center = Point::new(arc.oval.center_x(), arc.oval.center_y());
            let start_rad = arc.start_angle * (SK_SCALAR_PI / 180.0);
            let start = Point::new(
                center.x + 0.5 * arc.oval.width() * start_rad.cos(),
                center.y + 0.5 * arc.oval.height() * start_rad.sin(),
            );
            if arc.is_wedge {
                simplify_line(data, center, start, flags);
            } else {
                simplify_point(data, start, flags);
            }
        } else {
            data.shape_type = ShapeType::Empty;
        }
    } else {
        if (flags & SIMPLIFY_SIMPLE_FILL) != 0
            || ((flags & SIMPLIFY_IGNORE_WINDING) != 0 && !arc.is_wedge)
        {
            if arc.sweep_angle <= -360.0 || arc.sweep_angle >= 360.0 {
                simplify_rrect(
                    data,
                    RRect::make_oval(arc.oval),
                    DEFAULT_DIR_CW,
                    DEFAULT_START,
                    flags,
                );
                return true;
            }
        }
        if (flags & SIMPLIFY_MAKE_CANONICAL) != 0 {
            if data.arc.sweep_angle < 0.0 {
                data.arc.start_angle += data.arc.sweep_angle;
                data.arc.sweep_angle = -data.arc.sweep_angle;
            }
            if data.arc.start_angle < 0.0 || data.arc.start_angle >= 360.0 {
                data.arc.start_angle = fmod_f32(data.arc.start_angle, 360.0);
            }
        }
    }
    was_closed
}

/// Simplify any non-path `ShapeData` (for `ShapeType::Path`, the caller inspects the `SkPath`
/// and invokes the matching simplify helper, then calls `finalize_simplify_winding`).
pub fn simplify_non_path(data: &mut ShapeData, flags: u32) -> bool {
    let was_closed = match data.shape_type {
        ShapeType::Empty => false,
        ShapeType::Point => {
            let pt = data.point;
            simplify_point(data, pt, flags);
            false
        }
        ShapeType::Line => {
            let l = data.line;
            simplify_line(data, l.p1, l.p2, flags);
            false
        }
        ShapeType::Rect => {
            let r = data.rect;
            let cw = data.cw;
            let s = data.start;
            simplify_rect(data, r, cw, s, flags);
            true
        }
        ShapeType::RRect => {
            let rr = data.rrect;
            let cw = data.cw;
            let s = data.start;
            simplify_rrect(data, rr, cw, s, flags);
            true
        }
        ShapeType::Arc => simplify_arc(data, flags),
        ShapeType::Path => false,
    };
    finalize_simplify_winding(data, flags);
    was_closed
}

/// Port of the winding-reset tail of `GrShape::simplify`.
#[inline]
pub fn finalize_simplify_winding(data: &mut ShapeData, flags: u32) {
    if (flags & SIMPLIFY_IGNORE_WINDING) != 0
        || (data.shape_type != ShapeType::Rect && data.shape_type != ShapeType::RRect)
    {
        data.cw = DEFAULT_DIR_CW;
        data.start = DEFAULT_START;
    }
}

/// Port of `GrShape::bounds` for all non-path shapes.
pub fn shape_bounds(data: &ShapeData) -> Rect {
    const INVERTED: Rect = Rect::new(1.0, 1.0, -1.0, -1.0);
    match data.shape_type {
        ShapeType::Empty => INVERTED,
        ShapeType::Point => Rect::new(data.point.x, data.point.y, data.point.x, data.point.y),
        ShapeType::Rect => data.rect.make_sorted(),
        ShapeType::RRect => data.rrect.rect,
        ShapeType::Arc => data.arc.oval,
        ShapeType::Line => Rect::new(data.line.p1.x, data.line.p1.y, data.line.p2.x, data.line.p2.y)
            .make_sorted(),
        ShapeType::Path => INVERTED,
    }
}

/// Port of `GrShape::segmentMask` for all non-path shapes.
pub fn shape_segment_mask(data: &ShapeData) -> u32 {
    match data.shape_type {
        ShapeType::Empty => 0,
        ShapeType::RRect => {
            if data.rrect.rtype == TYPE_EMPTY || data.rrect.rtype == TYPE_RECT {
                LINE_SEGMENT_MASK
            } else if data.rrect.rtype == TYPE_OVAL {
                CONIC_SEGMENT_MASK
            } else {
                CONIC_SEGMENT_MASK | LINE_SEGMENT_MASK
            }
        }
        ShapeType::Arc => {
            if data.arc.is_wedge {
                CONIC_SEGMENT_MASK | LINE_SEGMENT_MASK
            } else {
                CONIC_SEGMENT_MASK
            }
        }
        ShapeType::Point | ShapeType::Line | ShapeType::Rect => LINE_SEGMENT_MASK,
        ShapeType::Path => 0,
    }
}

/// Port of `GrShape::closed` for non-path shapes.
pub fn shape_closed(data: &ShapeData) -> bool {
    match data.shape_type {
        ShapeType::Empty | ShapeType::Rect | ShapeType::RRect => true,
        ShapeType::Arc => data.arc.is_wedge,
        ShapeType::Point | ShapeType::Line | ShapeType::Path => false,
    }
}

/// Port of `GrShape::conservativeContains(SkRect)` for non-path/non-wedge-arc shapes.
pub fn shape_conservative_contains_rect(data: &ShapeData, rect: &Rect) -> bool {
    match data.shape_type {
        ShapeType::Empty | ShapeType::Point | ShapeType::Line => false,
        ShapeType::Rect => data.rect.contains_rect(*rect),
        ShapeType::RRect => data.rrect.contains_rect(*rect),
        ShapeType::Arc | ShapeType::Path => false,
    }
}

/// Port of `GrShape::conservativeContains(SkPoint)` for non-path shapes.
pub fn shape_conservative_contains_point(data: &ShapeData, pt: Point) -> bool {
    match data.shape_type {
        ShapeType::Empty | ShapeType::Point | ShapeType::Line | ShapeType::Arc => false,
        ShapeType::Rect => data.rect.contains_xy(pt.x, pt.y),
        ShapeType::RRect => data.rrect.contains_point(pt),
        ShapeType::Path => false,
    }
}

// ============================================================================
// GrStyledShape helpers & algorithms
// ============================================================================

/// Port of `is_inverted` in `GrStyledShape.cpp`.
#[inline]
pub fn apply_fill_inversion(original_is_inverted: bool, inversion: FillInversion) -> bool {
    match inversion {
        FillInversion::Preserve => original_is_inverted,
        FillInversion::Flip => !original_is_inverted,
        FillInversion::ForceInverted => true,
        FillInversion::ForceNoninverted => false,
    }
}

/// Port of `path_key_from_data_size` in `GrStyledShape.cpp`.
#[inline]
pub fn path_key_from_data_size(verb_cnt: usize, point_cnt: usize, conic_weight_cnt: usize) -> i32 {
    if verb_cnt > MAX_KEY_FROM_DATA_VERB_CNT {
        return -1;
    }
    let aligned_verbs = (verb_cnt + 3) & !3;
    (1 + (aligned_verbs >> 2) + 2 * point_cnt + conic_weight_cnt) as i32
}

/// Port of `write_path_key_from_data` in `GrStyledShape.cpp`.
/// Returns number of `u32` words written.
pub fn write_path_key_from_data(
    verbs: &[u8],
    points: &[Point],
    conics: &[f32],
    out_key: &mut [u32],
) -> usize {
    let mut pos = 0usize;
    out_key[pos] = verbs.len() as u32;
    pos += 1;

    let verb_words = (verbs.len() + 3) >> 2;
    for w in 0..verb_words {
        let mut bytes = [0xDEu8; 4];
        for b in 0..4 {
            let idx = w * 4 + b;
            if idx < verbs.len() {
                bytes[b] = verbs[idx];
            }
        }
        out_key[pos] = u32::from_ne_bytes(bytes);
        pos += 1;
    }

    for p in points {
        out_key[pos] = p.x.to_bits();
        out_key[pos + 1] = p.y.to_bits();
        pos += 2;
    }

    for &c in conics {
        out_key[pos] = c.to_bits();
        pos += 1;
    }

    pos
}

/// Port of `GrStyledShape::unstyledKeySize` (when there is no inherited key).
pub fn unstyled_key_size(
    shape_type: ShapeType,
    gen_id: u64,
    path_verb_cnt: usize,
    path_point_cnt: usize,
    path_conic_cnt: usize,
) -> u16 {
    let mut count: u16 = 1; // state flags
    match shape_type {
        ShapeType::Point => count += 2,      // sizeof(SkPoint) / 4
        ShapeType::Rect => count += 4,       // sizeof(SkRect) / 4
        ShapeType::RRect => count += 12,     // SkRRect::kSizeInMemory (48) / 4
        ShapeType::Arc => count += 7,        // sizeof(SkArc) (28) / 4
        ShapeType::Line => count += 4,       // sizeof(GrLineSegment) (16) / 4
        ShapeType::Path => {
            if gen_id == 0 {
                return 0;
            }
            let data_size = path_key_from_data_size(path_verb_cnt, path_point_cnt, path_conic_cnt);
            if data_size >= 0 {
                count += data_size as u16;
            } else {
                count += 2; // sizeof(uint64_t) / 4
            }
        }
        ShapeType::Empty => {}
    }
    count
}

/// Write non-path / non-rrect geometry key payload (after stateKey word).
/// For `RRect`, caller writes `rrect.writeToMemory()` (12 u32s) or passes its 48 bytes.
pub fn write_non_path_unstyled_key(data: &ShapeData, out_key: &mut [u32]) -> usize {
    let mut pos = 0usize;
    out_key[pos] = shape_state_key(data.shape_type, 0, data.inverted, data.start, data.cw);
    pos += 1;
    match data.shape_type {
        ShapeType::Point => {
            out_key[pos] = data.point.x.to_bits();
            out_key[pos + 1] = data.point.y.to_bits();
            pos += 2;
        }
        ShapeType::Rect => {
            out_key[pos] = data.rect.left.to_bits();
            out_key[pos + 1] = data.rect.top.to_bits();
            out_key[pos + 2] = data.rect.right.to_bits();
            out_key[pos + 3] = data.rect.bottom.to_bits();
            pos += 4;
        }
        ShapeType::RRect => {
            // Same layout as SkRRect::writeToMemory: rect (4 floats) + 4 radii (8 floats) = 12 u32s
            out_key[pos] = data.rrect.rect.left.to_bits();
            out_key[pos + 1] = data.rrect.rect.top.to_bits();
            out_key[pos + 2] = data.rrect.rect.right.to_bits();
            out_key[pos + 3] = data.rrect.rect.bottom.to_bits();
            pos += 4;
            for i in 0..4 {
                out_key[pos] = data.rrect.radii[i].x.to_bits();
                out_key[pos + 1] = data.rrect.radii[i].y.to_bits();
                pos += 2;
            }
        }
        ShapeType::Arc => {
            out_key[pos] = data.arc.oval.left.to_bits();
            out_key[pos + 1] = data.arc.oval.top.to_bits();
            out_key[pos + 2] = data.arc.oval.right.to_bits();
            out_key[pos + 3] = data.arc.oval.bottom.to_bits();
            out_key[pos + 4] = data.arc.start_angle.to_bits();
            out_key[pos + 5] = data.arc.sweep_angle.to_bits();
            out_key[pos + 6] = if data.arc.is_wedge { 1 } else { 0 };
            pos += 7;
        }
        ShapeType::Line => {
            out_key[pos] = data.line.p1.x.to_bits();
            out_key[pos + 1] = data.line.p1.y.to_bits();
            out_key[pos + 2] = data.line.p2.x.to_bits();
            out_key[pos + 3] = data.line.p2.y.to_bits();
            pos += 4;
        }
        ShapeType::Empty | ShapeType::Path => {}
    }
    pos
}

/// Port of margin validation in `GrStyledShape::asNestedRects`.
pub fn check_nested_rects_margins(outer: &Rect, inner: &Rect) -> bool {
    let o = [outer.left, outer.top, outer.right, outer.bottom];
    let n = [inner.left, inner.top, inner.right, inner.bottom];

    let mut all_eq = true;
    let margin = (o[0] - n[0]).abs();
    let mut all_ge_1 = margin >= 1.0;

    for i in 1..4 {
        let temp = (o[i] - n[i]).abs();
        if temp < 1.0 {
            all_ge_1 = false;
        }
        if !scalar_nearly_equal(margin, temp, SK_SCALAR_NEARLY_ZERO) {
            all_eq = false;
        }
    }

    all_eq || all_ge_1
}

/// Compute `GrShape::SimplifyFlags` in `GrStyledShape::simplify`.
#[inline]
pub fn styled_simplify_flags(
    is_simple_fill: bool,
    has_path_effect: bool,
    is_arc: bool,
    cap: PaintCap,
) -> u32 {
    if is_simple_fill {
        SIMPLIFY_ALL
    } else if !has_path_effect {
        let mut flags = 0u32;
        if !is_arc || cap == PaintCap::Butt {
            flags |= SIMPLIFY_IGNORE_WINDING;
        }
        flags |= SIMPLIFY_MAKE_CANONICAL;
        flags
    } else {
        0
    }
}

/// Result of `simplify_stroke` describing exact mutations to apply to C++ `GrShape` and `GrStyle`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SimplifyStrokeResult {
    pub shape_changed: bool,
    pub set_simple_fill: bool,
    pub drop_path_effect: bool,
    pub set_stroke_only: bool,
    pub set_stroke_params: bool,
    pub new_cap: i32,
    pub new_join: i32,
    pub new_closed: bool,
    pub simplified: bool,
}

/// Full port of `GrStyledShape::simplifyStroke`.
#[allow(clippy::too_many_arguments)]
pub fn simplify_stroke(
    data: &mut ShapeData,
    has_path_effect: bool,
    has_non_dash_path_effect: bool,
    is_dashed: bool,
    dash_intervals: &[f32],
    is_simple_fill: bool,
    stroke_style: StrokeStyle,
    stroke_width: f32,
    mut cap: PaintCap,
    mut join: PaintJoin,
    miter: f32,
    mut closed: bool,
) -> SimplifyStrokeResult {
    let mut res = SimplifyStrokeResult {
        new_cap: cap as i32,
        new_join: join as i32,
        new_closed: closed,
        ..Default::default()
    };

    const SQRT2: f32 = 1.41421356;

    // 1. Stroke+filled rects -> larger rect or rrect
    if !has_path_effect
        && data.shape_type == ShapeType::Rect
        && stroke_style == StrokeStyle::StrokeAndFill
    {
        if join == PaintJoin::Bevel || (join == PaintJoin::Miter && miter < SQRT2) {
            return res;
        }
        let r = stroke_width / 2.0;
        data.rect = data.rect.make_inset(-r, -r);
        if join == PaintJoin::Round {
            data.shape_type = ShapeType::RRect;
            data.rrect = rrect_make_rect_xy(data.rect, r, r);
            data.cw = DEFAULT_DIR_CW;
            data.start = DEFAULT_START;
        }
        res.shape_changed = true;
        res.set_simple_fill = true;
        res.simplified = true;
        return res;
    }

    // 2. Only points and lines with no non-dash path effect and non-hairline stroke can simplify further
    if (data.shape_type != ShapeType::Point && data.shape_type != ShapeType::Line)
        || has_non_dash_path_effect
        || stroke_style == StrokeStyle::Hairline
    {
        return res;
    }

    let mut style_simplified = false;
    if is_dashed {
        let drop_dash = if data.shape_type == ShapeType::Point {
            !dash_intervals.is_empty() && dash_intervals[0] != 0.0
        } else {
            let mut ok = true;
            let mut i = 1usize;
            while i < dash_intervals.len() {
                if dash_intervals[i] != 0.0 {
                    ok = false;
                    break;
                }
                i += 2;
            }
            ok
        };
        if !drop_dash {
            return res;
        }
        res.drop_path_effect = true;
        closed = false;
        res.new_closed = false;
        style_simplified = true;
    }

    if is_simple_fill {
        data.shape_type = ShapeType::Empty;
        data.cw = DEFAULT_DIR_CW;
        data.start = DEFAULT_START;
        res.shape_changed = true;
        res.simplified = true;
        return res;
    } else if stroke_style == StrokeStyle::StrokeAndFill {
        res.set_stroke_only = true;
        style_simplified = true;
    }

    if closed {
        let new_cap = if data.shape_type == ShapeType::Line && join == PaintJoin::Round {
            PaintCap::Round
        } else {
            PaintCap::Butt
        };
        if new_cap != cap || join != PaintJoin::Miter {
            cap = new_cap;
            join = PaintJoin::Miter; // SkPaint::kDefault_Join == kMiter_Join
            res.set_stroke_params = true;
            res.new_cap = cap as i32;
            res.new_join = join as i32;
            style_simplified = true;
        }
    }

    if data.shape_type == ShapeType::Point {
        if cap == PaintCap::Butt {
            data.shape_type = ShapeType::Empty;
            data.cw = DEFAULT_DIR_CW;
            data.start = DEFAULT_START;
        } else {
            let w = stroke_width / 2.0;
            let r = Rect::new(data.point.x, data.point.y, data.point.x, data.point.y)
                .make_inset(-w, -w);
            if cap == PaintCap::Round {
                data.shape_type = ShapeType::RRect;
                data.rrect = RRect::make_oval(r);
            } else {
                data.shape_type = ShapeType::Rect;
                data.rect = r;
            }
            data.cw = DEFAULT_DIR_CW;
            data.start = DEFAULT_START;
        }
    } else {
        let mut rect;
        let outset_x;
        let outset_y;
        if data.line.p1.y == data.line.p2.y {
            rect = Rect::new(
                cpp_min_f32(data.line.p1.x, data.line.p2.x),
                data.line.p1.y,
                cpp_max_f32(data.line.p1.x, data.line.p2.x),
                data.line.p1.y,
            );
            outset_y = stroke_width / 2.0;
            outset_x = if cap == PaintCap::Butt { 0.0 } else { outset_y };
        } else if data.line.p1.x == data.line.p2.x {
            rect = Rect::new(
                data.line.p1.x,
                cpp_min_f32(data.line.p1.y, data.line.p2.y),
                data.line.p1.x,
                cpp_max_f32(data.line.p1.y, data.line.p2.y),
            );
            outset_x = stroke_width / 2.0;
            outset_y = if cap == PaintCap::Butt { 0.0 } else { outset_x };
        } else {
            res.simplified = style_simplified;
            return res;
        }
        rect = rect.make_inset(-outset_x, -outset_y);
        if rect.is_empty() {
            data.shape_type = ShapeType::Empty;
        } else if cap == PaintCap::Round {
            data.shape_type = ShapeType::RRect;
            data.rrect = rrect_make_rect_xy(rect, outset_x, outset_y);
        } else {
            data.shape_type = ShapeType::Rect;
            data.rect = rect;
        }
        data.cw = DEFAULT_DIR_CW;
        data.start = DEFAULT_START;
    }

    res.shape_changed = true;
    res.set_simple_fill = true;
    res.simplified = true;
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shape_state_key_and_simplify() {
        let k = shape_state_key(ShapeType::Rect, 0, true, 2, true);
        assert_eq!(k, 1 | (2 << 2) | (2 << 5) | (1 << 8));

        // Zero-width rect simplifies to empty on simple fill, or line on stroke
        let mut s = ShapeData {
            shape_type: ShapeType::Rect,
            rect: Rect::new(5.0, 10.0, 5.0, 30.0),
            cw: true,
            start: 0,
            ..Default::default()
        };
        assert!(simplify_non_path(&mut s, SIMPLIFY_MAKE_CANONICAL));
        assert_eq!(s.shape_type, ShapeType::Line);
        assert_eq!(s.line.p1, Point::new(5.0, 10.0));
        assert_eq!(s.line.p2, Point::new(5.0, 30.0));

        // Now simplify with simple fill -> Empty
        simplify_non_path(&mut s, SIMPLIFY_ALL);
        assert_eq!(s.shape_type, ShapeType::Empty);
    }

    #[test]
    fn test_simplify_arc_full_sweep_to_rrect() {
        let mut s = ShapeData {
            shape_type: ShapeType::Arc,
            arc: Arc {
                oval: Rect::new(0.0, 0.0, 20.0, 20.0),
                start_angle: 45.0,
                sweep_angle: 360.0,
                is_wedge: false,
            },
            cw: true,
            ..Default::default()
        };
        assert!(simplify_non_path(&mut s, SIMPLIFY_ALL));
        assert_eq!(s.shape_type, ShapeType::RRect);
        assert_eq!(s.rrect.rtype, TYPE_OVAL);
    }

    #[test]
    fn test_path_key_from_data_padding() {
        let verbs = [0u8, 1u8, 5u8]; // 3 verbs -> 1 word with 0xDE pad
        let pts = [Point::new(1.0, 2.0), Point::new(3.0, 4.0)];
        let size = path_key_from_data_size(verbs.len(), pts.len(), 0);
        assert_eq!(size, 1 + 1 + 4);
        let mut key = vec![0u32; size as usize];
        let written = write_path_key_from_data(&verbs, &pts, &[], &mut key);
        assert_eq!(written, size as usize);
        assert_eq!(key[0], 3);
        assert_eq!(key[1], u32::from_ne_bytes([0, 1, 5, 0xDE]));
        assert_eq!(key[2], 1.0_f32.to_bits());
        assert_eq!(key[5], 4.0_f32.to_bits());
    }

    #[test]
    fn test_simplify_stroke_axis_aligned_line() {
        let mut s = ShapeData {
            shape_type: ShapeType::Line,
            line: LineSegment {
                p1: Point::new(10.0, 20.0),
                p2: Point::new(50.0, 20.0),
            },
            cw: true,
            ..Default::default()
        };
        let res = simplify_stroke(
            &mut s,
            false,
            false,
            false,
            &[],
            false,
            StrokeStyle::Stroke,
            4.0,
            PaintCap::Butt,
            PaintJoin::Miter,
            4.0,
            false,
        );
        assert!(res.simplified);
        assert!(res.set_simple_fill);
        assert_eq!(s.shape_type, ShapeType::Rect);
        assert_eq!(s.rect, Rect::new(10.0, 18.0, 50.0, 22.0));
    }

    #[test]
    fn test_nested_rects_margins() {
        let outer = Rect::new(0.0, 0.0, 100.0, 100.0);
        let inner_eq = Rect::new(0.5, 0.5, 99.5, 99.5);
        assert!(check_nested_rects_margins(&outer, &inner_eq));

        let inner_uneq_big = Rect::new(2.0, 3.0, 96.0, 95.0);
        assert!(check_nested_rects_margins(&outer, &inner_uneq_big));

        let inner_uneq_small = Rect::new(0.25, 2.0, 96.0, 95.0);
        assert!(!check_nested_rects_margins(&outer, &inner_uneq_small));
    }
}
