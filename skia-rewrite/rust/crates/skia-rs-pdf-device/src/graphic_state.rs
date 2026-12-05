//! Safe Rust port of `src/pdf/SkPDFGraphicState.cpp`.

use skia_rs_pdf_core::utils::blend_mode_name;

/// `SkBlendMode::kSrcOver` discriminant.
pub const BLEND_MODE_SRC_OVER: i32 = 3;
/// `SkBlendMode::kXor` discriminant.
pub const BLEND_MODE_XOR: i32 = 11;
/// `SkBlendMode::kPlus` discriminant.
pub const BLEND_MODE_PLUS: i32 = 12;

/// PostScript Type 4 invert transfer function used for inverted SMasks.
/// Acrobat crashes on type 0, kpdf crashes on type 2, so Skia uses type 4.
pub const PS_INVERT_FUNCTION: &[u8] = b"{1 exch sub}";

/// PDF soft mask mode (`SkPDFGraphicState::SkPDFSMaskMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum SMaskMode {
    Alpha = 0,
    Luminosity = 1,
}

impl SMaskMode {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Alpha),
            1 => Some(Self::Luminosity),
            _ => None,
        }
    }

    pub fn pdf_name(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Luminosity => "Luminosity",
        }
    }
}

/// Maps `SkPaint::Cap` to PDF line cap style (PDF32000 8.4.3.3).
/// 0 = Butt, 1 = Round, 2 = Square.
#[inline]
pub fn to_stroke_cap(cap: u8) -> i32 {
    match cap {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 0,
    }
}

/// Maps `SkPaint::Join` to PDF line join style (PDF32000 8.4.3.4).
/// 0 = Miter, 1 = Round, 2 = Bevel.
#[inline]
pub fn to_stroke_join(join: u8) -> i32 {
    match join {
        0 => 0,
        1 => 1,
        2 => 2,
        _ => 0,
    }
}

/// Normalizes an `SkBlendMode` discriminant to a PDF-supported blend mode discriminant.
/// Unsupported modes (including `kXor` and `kPlus`) fall back to `kSrcOver` (3).
#[inline]
pub fn pdf_blend_mode(mode: i32) -> u8 {
    if blend_mode_name(mode).is_none() || mode == BLEND_MODE_XOR || mode == BLEND_MODE_PLUS {
        BLEND_MODE_SRC_OVER as u8
    } else {
        mode as u8
    }
}

/// Returns the PDF blend mode `/BM` name for an already-normalized PDF blend mode discriminant.
#[inline]
pub fn as_pdf_blend_mode_name(mode: u8) -> &'static str {
    blend_mode_name(mode as i32).unwrap_or("Normal")
}

/// Canonical fill graphic state key (`SkPDFFillGraphicState`).
#[derive(Debug, Clone, Copy)]
pub struct FillGraphicState {
    pub alpha: f32,
    pub blend_mode: u8,
}

impl PartialEq for FillGraphicState {
    fn eq(&self, other: &Self) -> bool {
        self.bits_eq(other)
    }
}
impl Eq for FillGraphicState {}
impl std::hash::Hash for FillGraphicState {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.alpha.to_bits().hash(state);
        self.blend_mode.hash(state);
    }
}

impl FillGraphicState {
    pub fn from_paint(alpha: f32, blend_mode: i32) -> Self {
        Self {
            alpha,
            blend_mode: pdf_blend_mode(blend_mode),
        }
    }

    pub fn blend_mode_name(&self) -> &'static str {
        as_pdf_blend_mode_name(self.blend_mode)
    }

    /// Bitwise equality matching Skia's `memcmp` on `SkPDFFillGraphicState`.
    pub fn bits_eq(&self, other: &Self) -> bool {
        self.alpha.to_bits() == other.alpha.to_bits() && self.blend_mode == other.blend_mode
    }
}

/// Canonical stroke graphic state key (`SkPDFStrokeGraphicState`).
#[derive(Debug, Clone, Copy)]
pub struct StrokeGraphicState {
    pub stroke_width: f32,
    pub stroke_miter: f32,
    pub alpha: f32,
    pub stroke_cap: u8,
    pub stroke_join: u8,
    pub blend_mode: u8,
}

impl PartialEq for StrokeGraphicState {
    fn eq(&self, other: &Self) -> bool {
        self.bits_eq(other)
    }
}
impl Eq for StrokeGraphicState {}
impl std::hash::Hash for StrokeGraphicState {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.stroke_width.to_bits().hash(state);
        self.stroke_miter.to_bits().hash(state);
        self.alpha.to_bits().hash(state);
        self.stroke_cap.hash(state);
        self.stroke_join.hash(state);
        self.blend_mode.hash(state);
    }
}

/// Serializes a Fill `ExtGState` dictionary matching `SkPDFGraphicState::GetGraphicStateForPaint`.
pub fn serialize_fill_gs_dict(alpha: f32, blend_mode_name: &'static str) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::PdfDict;
    let mut dict = PdfDict::with_capacity(2);
    dict.insert_color_component_f("ca", alpha);
    dict.insert_name("BM", blend_mode_name);
    dict.to_bytes()
}

/// Serializes a Stroke `ExtGState` dictionary matching `SkPDFGraphicState::GetGraphicStateForPaint`.
pub fn serialize_stroke_gs_dict(
    alpha: f32,
    line_cap: i32,
    line_join: i32,
    line_width: f32,
    miter_limit: f32,
    stroke_adjust: bool,
    blend_mode_name: &'static str,
) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::PdfDict;
    let mut dict = PdfDict::with_capacity(8);
    dict.insert_color_component_f("CA", alpha);
    dict.insert_color_component_f("ca", alpha);
    dict.insert_int("LC", line_cap);
    dict.insert_int("LJ", line_join);
    dict.insert_scalar("LW", line_width);
    dict.insert_scalar("ML", miter_limit);
    dict.insert_bool("SA", stroke_adjust);
    dict.insert_name("BM", blend_mode_name);
    dict.to_bytes()
}

/// Serializes the Type 4 invert function dictionary (without `/Filter` or `/Length`).
pub fn serialize_invert_function_dict() -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::{PdfArray, PdfDict};
    let mut dict = PdfDict::with_capacity(3);
    dict.insert_int("FunctionType", 4);
    let mut domain = PdfArray::with_capacity(2);
    domain.push_int(0);
    domain.push_int(1);
    dict.insert_array("Domain", domain);
    let mut range = PdfArray::with_capacity(2);
    range.push_int(0);
    range.push_int(1);
    dict.insert_array("Range", range);
    dict.to_bytes()
}

/// Serializes an SMask `ExtGState` dictionary matching `SkPDFGraphicState::GetSMaskGraphicState`.
pub fn serialize_smask_gs_dict(
    smask_ref: i32,
    invert_fn_ref: Option<i32>,
    smask_mode: i32,
) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::PdfDict;
    let mut smask_dict = PdfDict::with_type("Mask");
    if let Some(m) = SMaskMode::from_i32(smask_mode) {
        smask_dict.insert_name("S", m.pdf_name());
    }
    smask_dict.insert_ref("G", smask_ref);
    if let Some(tr_ref) = invert_fn_ref {
        smask_dict.insert_ref("TR", tr_ref);
    }
    let mut result = PdfDict::with_type("ExtGState");
    result.insert_dict("SMask", smask_dict);
    result.to_bytes()
}

/// Serializes the no-SMask `ExtGState` dictionary (`<</Type /ExtGState\n/SMask /None>>`).
pub fn serialize_no_smask_gs_dict() -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::PdfDict;
    let mut dict = PdfDict::with_type("ExtGState");
    dict.insert_name("SMask", "None");
    dict.to_bytes()
}

impl StrokeGraphicState {
    pub fn from_paint(
        stroke_width: f32,
        stroke_miter: f32,
        alpha: f32,
        stroke_cap: u8,
        stroke_join: u8,
        blend_mode: i32,
    ) -> Self {
        Self {
            stroke_width,
            stroke_miter,
            alpha,
            stroke_cap,
            stroke_join,
            blend_mode: pdf_blend_mode(blend_mode),
        }
    }

    pub fn pdf_line_cap(&self) -> i32 {
        to_stroke_cap(self.stroke_cap)
    }

    pub fn pdf_line_join(&self) -> i32 {
        to_stroke_join(self.stroke_join)
    }

    pub fn blend_mode_name(&self) -> &'static str {
        as_pdf_blend_mode_name(self.blend_mode)
    }

    /// Bitwise equality matching Skia's `memcmp` on `SkPDFStrokeGraphicState`.
    pub fn bits_eq(&self, other: &Self) -> bool {
        self.stroke_width.to_bits() == other.stroke_width.to_bits()
            && self.stroke_miter.to_bits() == other.stroke_miter.to_bits()
            && self.alpha.to_bits() == other.alpha.to_bits()
            && self.stroke_cap == other.stroke_cap
            && self.stroke_join == other.stroke_join
            && self.blend_mode == other.blend_mode
    }
}

/// Describes the PDF ExtGState dictionary entries for a paint.
#[derive(Debug, Clone, Copy)]
pub enum GraphicStateSpec {
    Fill {
        alpha: f32,
        blend_mode: u8,
        blend_mode_name: &'static str,
    },
    Stroke {
        alpha: f32,
        line_cap: i32,
        line_join: i32,
        line_width: f32,
        miter_limit: f32,
        stroke_adjust: bool,
        blend_mode: u8,
        blend_mode_name: &'static str,
    },
}

/// Builds a `GraphicStateSpec` from paint parameters.
/// `style`: `0` = `kFill_Style`, non-zero = `kStroke_Style` / `kStrokeAndFill_Style`.
pub fn build_graphic_state_spec(
    style: i32,
    alpha: f32,
    stroke_width: f32,
    stroke_miter: f32,
    stroke_cap: u8,
    stroke_join: u8,
    blend_mode: i32,
) -> GraphicStateSpec {
    let bm = pdf_blend_mode(blend_mode);
    let bm_name = as_pdf_blend_mode_name(bm);
    if style == 0 {
        GraphicStateSpec::Fill {
            alpha,
            blend_mode: bm,
            blend_mode_name: bm_name,
        }
    } else {
        GraphicStateSpec::Stroke {
            alpha,
            line_cap: to_stroke_cap(stroke_cap),
            line_join: to_stroke_join(stroke_join),
            line_width: stroke_width,
            miter_limit: stroke_miter,
            stroke_adjust: true,
            blend_mode: bm,
            blend_mode_name: bm_name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_blend_mode_normalization() {
        assert_eq!(pdf_blend_mode(3), 3); // kSrcOver -> kSrcOver
        assert_eq!(pdf_blend_mode(11), 3); // kXor -> kSrcOver
        assert_eq!(pdf_blend_mode(12), 3); // kPlus -> kSrcOver
        assert_eq!(pdf_blend_mode(0), 3); // kClear -> kSrcOver
        assert_eq!(pdf_blend_mode(14), 14); // kScreen
        assert_eq!(pdf_blend_mode(24), 24); // kMultiply
        assert_eq!(as_pdf_blend_mode_name(3), "Normal");
        assert_eq!(as_pdf_blend_mode_name(14), "Screen");
        assert_eq!(as_pdf_blend_mode_name(24), "Multiply");
        assert_eq!(as_pdf_blend_mode_name(28), "Luminosity");
    }

    #[test]
    fn test_caps_and_joins() {
        assert_eq!(to_stroke_cap(0), 0);
        assert_eq!(to_stroke_cap(1), 1);
        assert_eq!(to_stroke_cap(2), 2);
        assert_eq!(to_stroke_cap(99), 0);
        assert_eq!(to_stroke_join(0), 0);
        assert_eq!(to_stroke_join(1), 1);
        assert_eq!(to_stroke_join(2), 2);
        assert_eq!(to_stroke_join(99), 0);
    }

    #[test]
    fn test_smask_mode_and_invert() {
        assert_eq!(SMaskMode::from_i32(0), Some(SMaskMode::Alpha));
        assert_eq!(SMaskMode::from_i32(1), Some(SMaskMode::Luminosity));
        assert_eq!(SMaskMode::from_i32(2), None);
        assert_eq!(SMaskMode::Alpha.pdf_name(), "Alpha");
        assert_eq!(SMaskMode::Luminosity.pdf_name(), "Luminosity");
        assert_eq!(PS_INVERT_FUNCTION, b"{1 exch sub}");
    }

    #[test]
    fn test_graphic_state_specs() {
        match build_graphic_state_spec(0, 0.5, 2.0, 4.0, 1, 2, 24) {
            GraphicStateSpec::Fill {
                alpha,
                blend_mode,
                blend_mode_name,
            } => {
                assert_eq!(alpha, 0.5);
                assert_eq!(blend_mode, 24);
                assert_eq!(blend_mode_name, "Multiply");
            }
            _ => panic!("expected Fill"),
        }
        match build_graphic_state_spec(1, 0.75, 3.0, 5.0, 1, 2, 11) {
            GraphicStateSpec::Stroke {
                alpha,
                line_cap,
                line_join,
                line_width,
                miter_limit,
                stroke_adjust,
                blend_mode,
                blend_mode_name,
            } => {
                assert_eq!(alpha, 0.75);
                assert_eq!(line_cap, 1);
                assert_eq!(line_join, 2);
                assert_eq!(line_width, 3.0);
                assert_eq!(miter_limit, 5.0);
                assert!(stroke_adjust);
                assert_eq!(blend_mode, 3);
                assert_eq!(blend_mode_name, "Normal");
            }
            _ => panic!("expected Stroke"),
        }
    }

    #[test]
    fn test_bits_eq_negative_zero() {
        let a = FillGraphicState::from_paint(0.0, 3);
        let b = FillGraphicState::from_paint(-0.0, 3);
        assert!(!a.bits_eq(&b));
        assert!(a.bits_eq(&FillGraphicState::from_paint(0.0, 3)));
    }
}
