//! SVG text layout logic ported from `SkSVGText.cpp` and `SkSVGTextPriv.h`:
//! font weight/slant resolution, text-anchor alignment factor, xml:space whitespace filtering,
//! cascading positional attribute resolution (x, y, dx, dy, explicit/implicit rotate),
//! textPath startOffset & contour lookup, and glyph RSXform calculation.

use crate::length::LengthContext;
use crate::types::{
    degrees_to_radians, FontStyle, FontWeight, Length, LengthType, LengthUnit, Matrix3, Point,
    RSXform, Tag, TextAnchor, XmlSpace,
};

/// Resolves `SkSVGFontWeight` to Skia `SkFontStyle::Weight` integer value.
pub fn resolve_font_weight(w: FontWeight) -> i32 {
    match w {
        FontWeight::W100 => 100,
        FontWeight::W200 => 200,
        FontWeight::W300 => 300,
        FontWeight::W400 => 400,
        FontWeight::W500 => 500,
        FontWeight::W600 => 600,
        FontWeight::W700 => 700,
        FontWeight::W800 => 800,
        FontWeight::W900 => 900,
        FontWeight::Normal => 400,
        FontWeight::Bold => 700,
        FontWeight::Bolder => 800,
        FontWeight::Lighter => 300,
        FontWeight::Inherit => 400,
    }
}

/// Resolves `SkSVGFontStyle` to Skia `SkFontStyle::Slant` discriminant
/// (`0 = kUpright_Slant`, `1 = kItalic_Slant`, `2 = kOblique_Slant`).
pub fn resolve_font_slant(s: FontStyle) -> i32 {
    match s {
        FontStyle::Normal | FontStyle::Inherit => 0,
        FontStyle::Italic => 1,
        FontStyle::Oblique => 2,
    }
}

/// Computes text chunk horizontal alignment factor matching `ComputeAlignmentFactor`.
pub fn compute_alignment_factor(anchor: TextAnchor) -> f32 {
    match anchor {
        TextAnchor::Start | TextAnchor::Inherit => 0.0,
        TextAnchor::Middle => -0.5,
        TextAnchor::End => -1.0,
    }
}

/// Filters a Unicode codepoint per `xml:space` rules in `SkSVGTextContext::shapeFragment`.
/// Returns `Some(filtered_char)` or `None` if the character is dropped.
pub fn filter_xml_space_char(ch: i32, xs: XmlSpace, prev_char_space: bool) -> Option<i32> {
    if ch < 0 {
        return None;
    }
    match xs {
        XmlSpace::Default => {
            if ch == b'\n' as i32 {
                return None;
            }
            let c = if ch == b'\t' as i32 { b' ' as i32 } else { ch };
            if prev_char_space && c == b' ' as i32 {
                return None;
            }
            Some(c)
        }
        XmlSpace::Preserve => {
            if ch == b'\n' as i32 || ch == b'\t' as i32 {
                Some(b' ' as i32)
            } else {
                Some(ch)
            }
        }
    }
}

/// Sentinel value matching `SkSVGTextContext::PosAttrs::kNone`.
pub const POS_ATTR_NONE: f32 = f32::INFINITY;

/// Per-character resolved positional attributes matching `SkSVGTextContext::PosAttrs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PosAttrs {
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub rotate: f32,
    pub implicit_rotate: bool,
}

impl Default for PosAttrs {
    fn default() -> Self {
        Self::none()
    }
}

impl PosAttrs {
    #[inline]
    pub const fn none() -> Self {
        Self {
            x: POS_ATTR_NONE,
            y: POS_ATTR_NONE,
            dx: POS_ATTR_NONE,
            dy: POS_ATTR_NONE,
            rotate: POS_ATTR_NONE,
            implicit_rotate: false,
        }
    }

    #[inline]
    pub fn has_x(&self) -> bool {
        self.x != POS_ATTR_NONE
    }
    #[inline]
    pub fn has_y(&self) -> bool {
        self.y != POS_ATTR_NONE
    }
    #[inline]
    pub fn has_dx(&self) -> bool {
        self.dx != POS_ATTR_NONE
    }
    #[inline]
    pub fn has_dy(&self) -> bool {
        self.dy != POS_ATTR_NONE
    }
    #[inline]
    pub fn has_rotate(&self) -> bool {
        self.rotate != POS_ATTR_NONE
    }

    #[inline]
    pub fn has_any(&self) -> bool {
        self.has_x() || self.has_y() || self.has_dx() || self.has_dy() || self.has_rotate()
    }

    #[inline]
    pub fn to_position_adjustment(&self) -> PositionAdjustment {
        PositionAdjustment {
            offset_x: if self.has_dx() { self.dx } else { 0.0 },
            offset_y: if self.has_dy() { self.dy } else { 0.0 },
            rotation_rad: if self.has_rotate() {
                degrees_to_radians(self.rotate)
            } else {
                0.0
            },
        }
    }
}

/// Applies local `(x, y, dx, dy, rotate)` arrays on top of already-resolved ancestor `PosAttrs`,
/// matching `SkSVGTextContext::ScopedPosResolver::resolve`.
pub fn apply_local_pos_attrs(
    mut attrs: PosAttrs,
    local_char_index: usize,
    xs: &[f32],
    ys: &[f32],
    dxs: &[f32],
    dys: &[f32],
    rotates: &[f32],
) -> PosAttrs {
    if local_char_index < xs.len() {
        attrs.x = xs[local_char_index];
    }
    if local_char_index < ys.len() {
        attrs.y = ys[local_char_index];
    }
    if local_char_index < dxs.len() {
        attrs.dx = dxs[local_char_index];
    }
    if local_char_index < dys.len() {
        attrs.dy = dys[local_char_index];
    }

    if !rotates.is_empty() {
        if local_char_index < rotates.len() {
            attrs.rotate = rotates[local_char_index];
            attrs.implicit_rotate = false;
        } else if !attrs.has_rotate() || attrs.implicit_rotate {
            attrs.rotate = *rotates.last().unwrap_or(&POS_ATTR_NONE);
            attrs.implicit_rotate = true;
        }
    }

    attrs
}

/// Deferred per-glyph position adjustment matching `SkSVGTextContext::PositionAdjustment`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionAdjustment {
    pub offset_x: f32,
    pub offset_y: f32,
    pub rotation_rad: f32,
}

/// Resolves `<textPath startOffset="...">` matching `SkSVGTextContext::SkSVGTextContext`.
pub fn resolve_text_path_start_offset(
    offset: Length,
    path_length: f32,
    lctx: LengthContext,
) -> f32 {
    if offset.unit != LengthUnit::Percentage {
        lctx.resolve(offset, LengthType::Horizontal)
    } else {
        offset.value * path_length / 100.0
    }
}

/// Finds which contour and local offset along that contour corresponds to `offset`,
/// matching `SkSVGTextContext::PathData::getMatrixAt`.
pub fn find_contour_at_offset(contour_lengths: &[f32], mut offset: f32) -> Option<(usize, f32)> {
    if offset < 0.0 {
        return None;
    }
    for (idx, &len) in contour_lengths.iter().enumerate() {
        if offset < len {
            return Some((idx, offset));
        }
        offset -= len;
    }
    None
}

/// Computes glyph `RSXform` for regular (non-textPath) text,
/// matching `SkSVGTextContext::computeGlyphXform` when `!fPathData`.
pub fn compute_glyph_xform_linear(
    chunk_pos: Point,
    glyph_pos: Point,
    pos_adjust: PositionAdjustment,
    chunk_advance: Point,
    alignment_factor: f32,
) -> RSXform {
    let x = chunk_pos.x + glyph_pos.x + pos_adjust.offset_x + chunk_advance.x * alignment_factor;
    let y = chunk_pos.y + glyph_pos.y + pos_adjust.offset_y + chunk_advance.y * alignment_factor;
    RSXform::make_from_radians(1.0, pos_adjust.rotation_rad, x, y, 0.0, 0.0)
}

/// Computes the path offset (horizontal glyph center position) for `<textPath>` lookup,
/// matching `SkSVGTextContext::computeGlyphXform`.
#[inline]
pub fn compute_text_path_glyph_offset(
    chunk_pos: Point,
    glyph_pos: Point,
    pos_adjust: PositionAdjustment,
    chunk_advance: Point,
    alignment_factor: f32,
    glyph_width: f32,
) -> f32 {
    let x = chunk_pos.x + glyph_pos.x + pos_adjust.offset_x + chunk_advance.x * alignment_factor;
    x + glyph_width * 0.5
}

/// Composes final glyph `RSXform` from the path tangent/position matrix,
/// matching `SkSVGTextContext::computeGlyphXform` when `fPathData` is present.
pub fn compute_glyph_xform_on_path(
    path_matrix: Matrix3,
    glyph_width: f32,
    pos_adjust: PositionAdjustment,
) -> RSXform {
    let m = path_matrix
        .concat(&Matrix3::translate(-glyph_width * 0.5, pos_adjust.offset_y))
        .concat(&Matrix3::rotate_rad(pos_adjust.rotation_rad));
    RSXform::new(m.m[0], m.m[3], m.m[2], m.m[5])
}

/// Returns whether a child node tag is allowed inside `<text>` / `<tspan>` / `<textPath>`,
/// matching `SkSVGTextContainer::appendChild`.
#[inline]
pub fn is_allowed_text_child_tag(tag: Tag) -> bool {
    matches!(tag, Tag::TextLiteral | Tag::TextPath | Tag::TSpan)
}
