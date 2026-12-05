//! SVG filter attribute parsers matching every `SkSVGAttributeParser::parse<T>`
//! specialization defined across the 17 filter `.cpp` files.

use crate::types::{
    ColorChannel, FeBlendMode, FeColorMatrixType, FeCompositeOperator, FeFuncType, FeInputTypeKind,
    FeMorphologyOperator, FeTurbulenceType,
};

#[inline]
fn is_ws(b: u8) -> bool {
    (1..=32).contains(&b)
}

#[inline]
fn is_sep(b: u8) -> bool {
    is_ws(b) || b == b',' || b == b';'
}

/// Parses a `f32` matching `SkParse::FindScalar` (skips leading `is_ws`,
/// parses a C `strtod`-compatible float prefix, converts `f64 -> f32`).
fn find_scalar(bytes: &[u8]) -> Option<(f32, usize)> {
    let mut i = 0;
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let start = i;
    if bytes[i] == b'+' || bytes[i] == b'-' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }

    let rem = &bytes[i..];
    if rem.len() >= 3 && rem[..3].eq_ignore_ascii_case(b"inf") {
        let neg = bytes[start] == b'-';
        let end = if rem.len() >= 8 && rem[..8].eq_ignore_ascii_case(b"infinity") {
            i + 8
        } else {
            i + 3
        };
        return Some((if neg { f32::NEG_INFINITY } else { f32::INFINITY }, end));
    }
    if rem.len() >= 3 && rem[..3].eq_ignore_ascii_case(b"nan") {
        let mut end = i + 3;
        if end < bytes.len() && bytes[end] == b'(' {
            let mut j = end + 1;
            while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b')' {
                end = j + 1;
            }
        }
        return Some((f32::NAN, end));
    }

    let mut has_digits = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        has_digits = true;
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            has_digits = true;
            i += 1;
        }
    }
    if !has_digits {
        return None;
    }

    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let exp_digit_start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_digit_start {
            i = j;
        }
    }

    let s = core::str::from_utf8(&bytes[start..i]).ok()?;
    let val_f64: f64 = s.parse().ok()?;
    Some((val_f64 as f32, i))
}

/// Cursor-based filter attribute parser mirroring `SkSVGAttributeParser`.
pub struct FilterAttrParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> FilterAttrParser<'a> {
    #[inline]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    #[inline]
    pub const fn pos(&self) -> usize {
        self.pos
    }

    #[inline]
    pub fn remaining(&self) -> &'a [u8] {
        &self.bytes[self.pos..]
    }

    #[inline]
    pub fn parse_eos_token(&self) -> bool {
        self.pos == self.bytes.len()
    }

    #[inline]
    fn advance_while<F: Fn(u8) -> bool>(&mut self, pred: F) -> bool {
        let initial = self.pos;
        while self.pos < self.bytes.len() && pred(self.bytes[self.pos]) {
            self.pos += 1;
        }
        self.pos != initial
    }

    #[inline]
    fn parse_ws_token(&mut self) -> bool {
        self.advance_while(is_ws)
    }

    #[inline]
    fn parse_sep_token(&mut self) -> bool {
        self.advance_while(is_sep)
    }

    #[inline]
    fn parse_comma_wsp_token(&mut self) -> bool {
        self.parse_ws_token() || self.parse_expected_string_token(b",")
    }

    #[inline]
    fn parse_expected_string_token(&mut self, expected: &[u8]) -> bool {
        let rem = self.remaining();
        if rem.len() >= expected.len() && &rem[..expected.len()] == expected {
            self.pos += expected.len();
            true
        } else {
            false
        }
    }

    #[inline]
    fn parse_enum_map<T: Copy>(&mut self, map: &[(&[u8], T)]) -> Option<T> {
        for &(tok, val) in map {
            if self.parse_expected_string_token(tok) {
                return Some(val);
            }
        }
        None
    }

    #[inline]
    fn parse_scalar_token(&mut self) -> Option<f32> {
        let (v, consumed) = find_scalar(self.remaining())?;
        self.pos += consumed;
        Some(v)
    }

    /// Matches `SkSVGAttributeParser::parse(SkSVGNumberType*)`.
    fn parse_number(&mut self) -> Option<f32> {
        self.parse_ws_token();
        let s = self.parse_scalar_token()?;
        self.parse_sep_token();
        Some(s)
    }

    /// Matches `SkSVGAttributeParser::parse(std::vector<SkSVGNumberType>*)`.
    fn parse_number_list(&mut self) -> Option<Vec<f32>> {
        let mut vals = Vec::new();
        while let Some(v) = self.parse_number() {
            vals.push(v);
            self.parse_comma_wsp_token();
        }
        if !vals.is_empty() && self.parse_eos_token() {
            Some(vals)
        } else {
            None
        }
    }

    /// Matches `SkSVGAttributeParser::parse(SkSVGStringType*)`.
    fn parse_string(&mut self) -> Option<&'a [u8]> {
        if self.parse_eos_token() {
            return None;
        }
        let s = self.remaining();
        self.pos = self.bytes.len();
        if self.parse_eos_token() {
            Some(s)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeInputType` matching `SkSVGFe.cpp`.
    /// Returns `Some((kind, ref_id_bytes))` on success.
    pub fn parse_fe_input_type(&mut self) -> Option<(FeInputTypeKind, Option<&'a [u8]>)> {
        const MAP: [(&[u8], FeInputTypeKind); 6] = [
            (b"SourceGraphic", FeInputTypeKind::SourceGraphic),
            (b"SourceAlpha", FeInputTypeKind::SourceAlpha),
            (b"BackgroundImage", FeInputTypeKind::BackgroundImage),
            (b"BackgroundAlpha", FeInputTypeKind::BackgroundAlpha),
            (b"FillPaint", FeInputTypeKind::FillPaint),
            (b"StrokePaint", FeInputTypeKind::StrokePaint),
        ];

        let parsed = if let Some(kind) = self.parse_enum_map(&MAP) {
            Some((kind, None))
        } else if let Some(id) = self.parse_string() {
            Some((FeInputTypeKind::FilterPrimitiveReference, Some(id)))
        } else {
            None
        };

        if let Some(res) = parsed {
            if self.parse_eos_token() {
                return Some(res);
            }
        }
        None
    }

    /// Parses `SkSVGFeBlend::Mode` matching `SkSVGFeBlend.cpp`.
    pub fn parse_fe_blend_mode(&mut self) -> Option<FeBlendMode> {
        const MAP: [(&[u8], FeBlendMode); 5] = [
            (b"normal", FeBlendMode::Normal),
            (b"multiply", FeBlendMode::Multiply),
            (b"screen", FeBlendMode::Screen),
            (b"darken", FeBlendMode::Darken),
            (b"lighten", FeBlendMode::Lighten),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeColorMatrixType` matching `SkSVGFeColorMatrix.cpp`.
    pub fn parse_fe_color_matrix_type(&mut self) -> Option<FeColorMatrixType> {
        const MAP: [(&[u8], FeColorMatrixType); 4] = [
            (b"matrix", FeColorMatrixType::Matrix),
            (b"saturate", FeColorMatrixType::Saturate),
            (b"hueRotate", FeColorMatrixType::HueRotate),
            (b"luminanceToAlpha", FeColorMatrixType::LuminanceToAlpha),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeFuncType` matching `SkSVGFeComponentTransfer.cpp`.
    pub fn parse_fe_func_type(&mut self) -> Option<FeFuncType> {
        const MAP: [(&[u8], FeFuncType); 5] = [
            (b"identity", FeFuncType::Identity),
            (b"table", FeFuncType::Table),
            (b"discrete", FeFuncType::Discrete),
            (b"linear", FeFuncType::Linear),
            (b"gamma", FeFuncType::Gamma),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeCompositeOperator` matching `SkSVGFeComposite.cpp`.
    pub fn parse_fe_composite_operator(&mut self) -> Option<FeCompositeOperator> {
        const MAP: [(&[u8], FeCompositeOperator); 6] = [
            (b"over", FeCompositeOperator::Over),
            (b"in", FeCompositeOperator::In),
            (b"out", FeCompositeOperator::Out),
            (b"atop", FeCompositeOperator::Atop),
            (b"xor", FeCompositeOperator::Xor),
            (b"arithmetic", FeCompositeOperator::Arithmetic),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeDisplacementMap::ChannelSelector` (`SkColorChannel`)
    /// matching `SkSVGFeDisplacementMap.cpp`.
    pub fn parse_fe_channel_selector(&mut self) -> Option<ColorChannel> {
        const MAP: [(&[u8], ColorChannel); 4] = [
            (b"R", ColorChannel::R),
            (b"G", ColorChannel::G),
            (b"B", ColorChannel::B),
            (b"A", ColorChannel::A),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeMorphology::Operator` matching `SkSVGFeMorphology.cpp`.
    pub fn parse_fe_morphology_operator(&mut self) -> Option<FeMorphologyOperator> {
        const MAP: [(&[u8], FeMorphologyOperator); 2] = [
            (b"dilate", FeMorphologyOperator::Dilate),
            (b"erode", FeMorphologyOperator::Erode),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() {
            Some(v)
        } else {
            None
        }
    }

    /// Parses `SkSVGFeTurbulenceType` matching `SkSVGFeTurbulence.cpp`.
    pub fn parse_fe_turbulence_type(&mut self) -> Option<FeTurbulenceType> {
        let ty = if self.parse_expected_string_token(b"fractalNoise") {
            Some(FeTurbulenceType::FractalNoise)
        } else if self.parse_expected_string_token(b"turbulence") {
            Some(FeTurbulenceType::Turbulence)
        } else {
            None
        };
        if let Some(v) = ty {
            if self.parse_eos_token() {
                return Some(v);
            }
        }
        None
    }

    /// Parses `SkSVGFeTurbulenceBaseFrequency` matching `SkSVGFeTurbulence.cpp`.
    pub fn parse_fe_turbulence_base_frequency(&mut self) -> Option<(f32, f32)> {
        let freq_x = self.parse_number()?;
        self.parse_comma_wsp_token();
        let freq_y = self.parse_number().unwrap_or(freq_x);
        if self.parse_eos_token() {
            Some((freq_x, freq_y))
        } else {
            None
        }
    }

    /// Parses a 1-or-2 number pair (`StdDeviation`, `KernelUnitLength`, `Morphology::Radius`)
    /// matching `SkSVGFeGaussianBlur.cpp`, `SkSVGFeLighting.cpp`, `SkSVGFeMorphology.cpp`.
    pub fn parse_number_pair(&mut self) -> Option<(f32, f32)> {
        let values = self.parse_number_list()?;
        let x = values[0];
        let y = if values.len() > 1 { values[1] } else { x };
        Some((x, y))
    }
}
