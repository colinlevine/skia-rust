//! Complete SVG attribute parser ported from `SkSVGAttributeParser.cpp`,
//! `SkSVGGradient.cpp` (`SkSVGSpreadMethod`), `SkSVGText.cpp` (`SkSVGXmlSpace`),
//! and `SkSVGDOM.cpp` (`StyleIterator` / `TrimmedString`).

use crate::named_colors::find_named_color;
use crate::types::{
    color_set_argb, color_set_rgb, scalar_round_to_int, ColorType, Colorspace, DashArray,
    DashArrayType, Display, FillRule, FontFamily, FontFamilyType, FontSize, FontSizeType,
    FontStyle, FontWeight, FuncIriType, IriType, Length, LengthUnit, LineCap, LineJoin, Matrix3,
    ObjectBoundingBoxUnits, PaintType, Point, PreserveAspectRatio, PreserveAspectRatioAlign,
    PreserveAspectRatioScale, Rect, SpreadMethod, SvgColor, SvgFuncIri, SvgIri, SvgPaint,
    TextAnchor, Visibility, XmlSpace, SK_COLOR_BLACK,
};

#[inline]
pub fn is_ws(b: u8) -> bool {
    (1..=32).contains(&b)
}

#[inline]
pub fn is_sep(b: u8) -> bool {
    is_ws(b) || b == b',' || b == b';'
}

#[inline]
pub fn is_nl(b: u8) -> bool {
    b == b'\n' || b == b'\r' || b == b'\x0c'
}

#[inline]
pub fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

#[inline]
fn hex_val(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

/// Decodes the next UTF-8 codepoint from `bytes`, matching `SkUTF::NextUTF8`.
/// Returns `Some((codepoint, bytes_consumed))` or `None` on EOF / invalid UTF-8.
fn next_utf8(bytes: &[u8]) -> Option<(u32, usize)> {
    let b0 = *bytes.first()?;
    if b0 < 0x80 {
        return Some((b0 as u32, 1));
    }
    // Check UTF-8 validity on up to 4 bytes using std::str::from_utf8.
    let expected_len = if (b0 & 0xE0) == 0xC0 {
        2
    } else if (b0 & 0xF0) == 0xE0 {
        3
    } else if (b0 & 0xF8) == 0xF0 {
        4
    } else {
        return None;
    };
    if bytes.len() < expected_len {
        return None;
    }
    let s = core::str::from_utf8(&bytes[..expected_len]).ok()?;
    let ch = s.chars().next()?;
    Some((ch as u32, expected_len))
}

/// Parses an `i32` matching `SkParse::FindS32`: skips leading `is_ws`,
/// handles optional `-`, checks overflow against `i32::MIN..=i32::MAX`.
fn find_s32(bytes: &[u8]) -> Option<(i32, usize)> {
    let mut i = 0;
    while i < bytes.len() && is_ws(bytes[i]) {
        i += 1;
    }
    let mut sign: i64 = 1;
    let mut max_abs: i64 = i32::MAX as i64;
    if i < bytes.len() && bytes[i] == b'-' {
        sign = -1;
        max_abs = -(i32::MIN as i64);
        i += 1;
    }
    if i >= bytes.len() || !bytes[i].is_ascii_digit() {
        return None;
    }
    let mut n: i64 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        n = 10 * n + (bytes[i] - b'0') as i64;
        if n > max_abs {
            return None;
        }
        i += 1;
    }
    Some(((sign * n) as i32, i))
}

/// Parses a `f32` matching `SkParse::FindScalar`: skips leading `is_ws`,
/// parses a C `strtod`-compatible floating-point prefix, converts `f64 -> f32`.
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

    // Check inf / infinity / nan (case-insensitive) as strtod accepts them.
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
            while j < bytes.len()
                && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_')
            {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b')' {
                end = j + 1;
            }
        }
        return Some((f32::NAN, end));
    }

    // Decimal floating-point prefix: digits? ('.' digits?)? ([eE] [+-]? digits+)?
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

    // Exponent: ONLY consume if followed by optional sign and at least one digit!
    // (Crucial so "12em" / "5ex" do not consume the 'e'.)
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

    let num_str = core::str::from_utf8(&bytes[start..i]).ok()?;
    let v = num_str.parse::<f64>().ok()?;
    Some((v as f32, i))
}

/// Parses a hex integer matching `SkParse::FindHex` on a standalone hex string.
fn parse_hex_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let mut n = 0u32;
    for &b in bytes {
        let d = hex_val(b)?;
        n = (n << 4) | d;
    }
    Some(n)
}

/// Stateful cursor-based SVG attribute parser matching `SkSVGAttributeParser`.
pub struct AttributeParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> AttributeParser<'a> {
    #[inline]
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    #[inline]
    pub fn pos(&self) -> usize {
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
    pub fn match_string_token(&self, token: &[u8]) -> Option<usize> {
        let rem = self.remaining();
        if rem.len() >= token.len() && &rem[..token.len()] == token {
            Some(self.pos + token.len())
        } else {
            None
        }
    }

    #[inline]
    pub fn match_hex_token(&self) -> Option<usize> {
        let mut p = self.pos;
        while p < self.bytes.len() && is_hex(self.bytes[p]) {
            p += 1;
        }
        if p != self.pos {
            Some(p)
        } else {
            None
        }
    }

    #[inline]
    pub fn parse_ws_token(&mut self) -> bool {
        self.advance_while(is_ws)
    }

    #[inline]
    pub fn parse_sep_token(&mut self) -> bool {
        self.advance_while(is_sep)
    }

    #[inline]
    pub fn parse_comma_wsp_token(&mut self) -> bool {
        self.parse_ws_token() || self.parse_expected_string_token(b",")
    }

    #[inline]
    pub fn parse_expected_string_token(&mut self, expected: &[u8]) -> bool {
        if let Some(new_pos) = self.match_string_token(expected) {
            self.pos = new_pos;
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn parse_scalar_token(&mut self) -> Option<f32> {
        let (v, consumed) = find_scalar(self.remaining())?;
        self.pos += consumed;
        Some(v)
    }

    #[inline]
    pub fn parse_int32_token(&mut self) -> Option<i32> {
        let (v, consumed) = find_s32(self.remaining())?;
        self.pos += consumed;
        Some(v)
    }

    pub fn parse_escape(&mut self) -> Option<u32> {
        let saved = self.pos;
        if !self.parse_expected_string_token(b"\\") {
            self.pos = saved;
            return None;
        }
        if let Some(mut hex_end) = self.match_hex_token() {
            if hex_end - self.pos > 6 {
                hex_end = self.pos + 6;
            }
            let cp = match parse_hex_u32(&self.bytes[self.pos..hex_end]) {
                Some(cp) if (1..=0x10_FFFF).contains(&cp) && !(0xD800..=0xDFFF).contains(&cp) => cp,
                _ => 0xFFFD,
            };
            self.pos = hex_end;
            self.parse_ws_token();
            Some(cp)
        } else if self.parse_eos_token() || is_nl(self.bytes[self.pos]) {
            self.pos = saved;
            None
        } else if let Some((cp, len)) = next_utf8(self.remaining()) {
            self.pos += len;
            Some(cp)
        } else {
            self.pos = saved;
            None
        }
    }

    pub fn parse_ident_token(&mut self) -> Option<String> {
        let saved = self.pos;
        let mut ident = String::new();

        if self.parse_expected_string_token(b"--") {
            ident.push_str("--");
        } else {
            if self.parse_expected_string_token(b"-") {
                ident.push('-');
            }
            if let Some(cp) = self.parse_escape() {
                ident.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
            } else {
                let Some((cp, len)) = next_utf8(self.remaining()) else {
                    self.pos = saved;
                    return None;
                };
                self.pos += len;
                let valid_start = (b'a' as u32..=b'z' as u32).contains(&cp)
                    || (b'A' as u32..=b'Z' as u32).contains(&cp)
                    || cp == b'_' as u32
                    || (0x80..=0x10_FFFF).contains(&cp);
                if !valid_start {
                    self.pos = saved;
                    return None;
                }
                ident.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
            }
        }

        while self.pos < self.bytes.len() {
            if let Some(cp) = self.parse_escape() {
                ident.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                continue;
            }
            let Some((cp, len)) = next_utf8(self.remaining()) else {
                break;
            };
            let valid_cont = (b'a' as u32..=b'z' as u32).contains(&cp)
                || (b'A' as u32..=b'Z' as u32).contains(&cp)
                || (b'0' as u32..=b'9' as u32).contains(&cp)
                || cp == b'_' as u32
                || cp == b'-' as u32
                || (0x80..=0x10_FFFF).contains(&cp);
            if !valid_cont {
                break;
            }
            ident.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
            self.pos += len;
        }

        Some(ident)
    }

    pub fn parse_length_unit_token(&mut self) -> Option<LengthUnit> {
        const UNITS: [(&[u8], LengthUnit); 9] = [
            (b"%", LengthUnit::Percentage),
            (b"em", LengthUnit::Ems),
            (b"ex", LengthUnit::Exs),
            (b"px", LengthUnit::Px),
            (b"cm", LengthUnit::Cm),
            (b"mm", LengthUnit::Mm),
            (b"in", LengthUnit::In),
            (b"pt", LengthUnit::Pt),
            (b"pc", LengthUnit::Pc),
        ];
        for &(tok, unit) in &UNITS {
            if self.parse_expected_string_token(tok) {
                return Some(unit);
            }
        }
        None
    }

    pub fn parse_named_color_token(&mut self) -> Option<u32> {
        let saved = self.pos;
        let ident = self.parse_ident_token()?;
        if let Some(c) = find_named_color(&ident) {
            Some(c)
        } else {
            self.pos = saved;
            None
        }
    }

    pub fn parse_hex_color_token(&mut self) -> Option<u32> {
        let saved = self.pos;
        if !self.parse_expected_string_token(b"#") {
            self.pos = saved;
            return None;
        }
        let Some(hex_end) = self.match_hex_token() else {
            self.pos = saved;
            return None;
        };
        let hex_slice = &self.bytes[self.pos..hex_end];
        let v = match hex_slice.len() {
            6 => parse_hex_u32(hex_slice)?,
            3 => {
                let raw = parse_hex_u32(hex_slice)?;
                ((raw << 12) & 0x00f0_0000)
                    | ((raw << 8) & 0x000f_f000)
                    | ((raw << 4) & 0x0000_0ff0)
                    | (raw & 0x0000_000f)
            }
            _ => {
                self.pos = saved;
                return None;
            }
        };
        self.pos = hex_end;
        Some(v | 0xFF00_0000)
    }

    pub fn parse_color_component_integral_token(&mut self) -> Option<i32> {
        let (mut c, consumed) = find_s32(self.remaining())?;
        let mut end = self.pos + consumed;
        if end < self.bytes.len() && self.bytes[end] == b'.' {
            return None;
        }
        if end < self.bytes.len() && self.bytes[end] == b'%' {
            c = scalar_round_to_int((c as f32) * 255.0 / 100.0).clamp(0, 255);
            end += 1;
        }
        self.pos = end;
        Some(c)
    }

    pub fn parse_color_component_fractional_token(&mut self) -> Option<i32> {
        let (s, consumed) = find_scalar(self.remaining())?;
        let mut end = self.pos + consumed;
        if end >= self.bytes.len() || self.bytes[end] != b'%' {
            return None;
        }
        end += 1;
        let c = scalar_round_to_int(s * 255.0 / 100.0).clamp(0, 255);
        self.pos = end;
        Some(c)
    }

    pub fn parse_color_component_scalar_token(&mut self) -> Option<i32> {
        let (s, consumed) = find_scalar(self.remaining())?;
        let c = scalar_round_to_int(s * 255.0).clamp(0, 255);
        self.pos += consumed;
        Some(c)
    }

    pub fn parse_color_component_token(&mut self) -> Option<i32> {
        self.parse_color_component_integral_token()
            .or_else(|| self.parse_color_component_fractional_token())
    }

    fn parse_parenthesized<T, F: FnOnce(&mut Self) -> Option<T>>(
        &mut self,
        prefix: Option<&[u8]>,
        f: F,
    ) -> Option<T> {
        let saved = self.pos;
        self.parse_ws_token();
        if let Some(p) = prefix {
            if !self.parse_expected_string_token(p) {
                self.pos = saved;
                return None;
            }
        }
        self.parse_ws_token();
        if !self.parse_expected_string_token(b"(") {
            self.pos = saved;
            return None;
        }
        self.parse_ws_token();

        let res = match f(self) {
            Some(v) => v,
            None => {
                self.pos = saved;
                return None;
            }
        };

        self.parse_ws_token();
        if !self.parse_expected_string_token(b")") {
            self.pos = saved;
            return None;
        }
        Some(res)
    }

    pub fn parse_rgb_color_token(&mut self) -> Option<u32> {
        self.parse_parenthesized(Some(b"rgb"), |p| {
            let r = p.parse_color_component_token()?;
            if !p.parse_sep_token() {
                return None;
            }
            let g = p.parse_color_component_token()?;
            if !p.parse_sep_token() {
                return None;
            }
            let b = p.parse_color_component_token()?;
            Some(color_set_rgb(r as u8, g as u8, b as u8))
        })
    }

    pub fn parse_rgba_color_token(&mut self) -> Option<u32> {
        self.parse_parenthesized(Some(b"rgba"), |p| {
            let r = p.parse_color_component_token()?;
            if !p.parse_sep_token() {
                return None;
            }
            let g = p.parse_color_component_token()?;
            if !p.parse_sep_token() {
                return None;
            }
            let b = p.parse_color_component_token()?;
            if !p.parse_sep_token() {
                return None;
            }
            let a = p.parse_color_component_scalar_token()?;
            Some(color_set_argb(a as u8, r as u8, g as u8, b as u8))
        })
    }

    pub fn parse_color_token(&mut self) -> Option<u32> {
        self.parse_hex_color_token()
            .or_else(|| self.parse_named_color_token())
            .or_else(|| self.parse_rgba_color_token())
            .or_else(|| self.parse_rgb_color_token())
    }

    pub fn parse_svg_color_type_token(&mut self) -> Option<u32> {
        self.parse_color_token()
    }

    pub fn parse_color_type(&mut self) -> Option<u32> {
        self.parse_ws_token();
        let c = self.parse_svg_color_type_token()?;
        self.parse_ws_token();
        if self.parse_eos_token() {
            Some(c)
        } else {
            None
        }
    }

    pub fn parse_svg_color_inner(&mut self, mut vars: Vec<String>) -> Option<SvgColor> {
        const VARS_LIMIT: usize = 32;

        if let Some(c) = self.parse_svg_color_type_token() {
            return Some(SvgColor {
                kind: ColorType::Color,
                color: c,
                vars,
            });
        }
        if self.parse_expected_string_token(b"currentColor") {
            return Some(SvgColor {
                kind: ColorType::CurrentColor,
                color: SK_COLOR_BLACK,
                vars,
            });
        }
        self.parse_parenthesized(Some(b"var"), |p| {
            let ident = p.parse_ident_token()?;
            if !ident.starts_with("--") {
                return None;
            }
            vars.push(ident[2..].to_string());
            p.parse_ws_token();
            if !p.parse_expected_string_token(b",") {
                return Some(SvgColor {
                    kind: ColorType::Color,
                    color: SK_COLOR_BLACK,
                    vars,
                });
            }
            p.parse_ws_token();
            if p.match_string_token(b")").is_some() {
                return Some(SvgColor {
                    kind: ColorType::Color,
                    color: SK_COLOR_BLACK,
                    vars,
                });
            }
            if vars.len() >= VARS_LIMIT {
                return None;
            }
            p.parse_svg_color_inner(vars)
        })
    }

    pub fn parse_svg_color(&mut self) -> Option<SvgColor> {
        self.parse_ws_token();
        let c = self.parse_svg_color_inner(Vec::new())?;
        self.parse_ws_token();
        if self.parse_eos_token() {
            Some(c)
        } else {
            None
        }
    }

    pub fn parse_iri(&mut self) -> Option<SvgIri> {
        self.parse_ws_token();
        let kind = if self.parse_expected_string_token(b"#") {
            IriType::Local
        } else if self.match_string_token(b"data:").is_some() {
            IriType::DataUri
        } else {
            IriType::Nonlocal
        };
        let start = self.pos;
        if !self.advance_while(|b| b != b')') {
            return None;
        }
        let iri = String::from_utf8_lossy(&self.bytes[start..self.pos]).into_owned();
        Some(SvgIri { kind, iri })
    }

    pub fn parse_func_iri_token(&mut self) -> Option<SvgFuncIri> {
        self.parse_parenthesized(Some(b"url"), |p| {
            let iri = p.parse_iri()?;
            Some(SvgFuncIri {
                kind: FuncIriType::Iri,
                iri: Some(iri),
            })
        })
    }

    pub fn parse_string(&mut self) -> Option<String> {
        if self.parse_eos_token() {
            return None;
        }
        let s = String::from_utf8_lossy(self.remaining()).into_owned();
        self.pos = self.bytes.len();
        if self.parse_eos_token() {
            Some(s)
        } else {
            None
        }
    }

    pub fn parse_number(&mut self) -> Option<f32> {
        self.parse_ws_token();
        let s = self.parse_scalar_token()?;
        self.parse_sep_token();
        Some(s)
    }

    pub fn parse_integer(&mut self) -> Option<i32> {
        self.parse_ws_token();
        self.parse_expected_string_token(b"+");
        let i = self.parse_int32_token()?;
        self.parse_sep_token();
        Some(i)
    }

    pub fn parse_length(&mut self) -> Option<Length> {
        let s = self.parse_scalar_token()?;
        let u = if let Some(unit) = self.parse_length_unit_token() {
            unit
        } else if self.parse_sep_token() || self.parse_eos_token() {
            LengthUnit::Number
        } else {
            return None;
        };
        self.parse_sep_token();
        Some(Length::new(s, u))
    }

    pub fn parse_view_box(&mut self) -> Option<Rect> {
        self.parse_ws_token();
        let x = self.parse_scalar_token()?;
        if !self.parse_sep_token() {
            return None;
        }
        let y = self.parse_scalar_token()?;
        if !self.parse_sep_token() {
            return None;
        }
        let w = self.parse_scalar_token()?;
        if !self.parse_sep_token() {
            return None;
        }
        let h = self.parse_scalar_token()?;
        self.parse_ws_token();
        if self.parse_eos_token() {
            Some(Rect::from_xywh(x, y, w, h))
        } else {
            None
        }
    }

    pub fn parse_matrix_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"matrix"), |p| {
            let mut scalars = [0.0_f32; 6];
            for i in 0..6 {
                scalars[i] = p.parse_scalar_token()?;
                if i <= 4 && !p.parse_sep_token() {
                    return None;
                }
            }
            Some(Matrix3::all(
                scalars[0], scalars[2], scalars[4], scalars[1], scalars[3], scalars[5], 0.0, 0.0,
                1.0,
            ))
        })
    }

    pub fn parse_translate_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"translate"), |p| {
            p.parse_ws_token();
            let tx = p.parse_scalar_token()?;
            let ty = if p.parse_sep_token() {
                p.parse_scalar_token().unwrap_or(0.0)
            } else {
                0.0
            };
            Some(Matrix3::translate(tx, ty))
        })
    }

    pub fn parse_scale_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"scale"), |p| {
            let sx = p.parse_scalar_token()?;
            let sy = if p.parse_sep_token() {
                p.parse_scalar_token().unwrap_or(sx)
            } else {
                sx
            };
            Some(Matrix3::scale(sx, sy))
        })
    }

    pub fn parse_rotate_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"rotate"), |p| {
            let angle = p.parse_scalar_token()?;
            let mut cx = 0.0_f32;
            let mut cy = 0.0_f32;
            if p.parse_sep_token() {
                if let Some(x) = p.parse_scalar_token() {
                    cx = x;
                    if !p.parse_sep_token() {
                        return None;
                    }
                    cy = p.parse_scalar_token()?;
                }
            }
            Some(Matrix3::rotate(angle, cx, cy))
        })
    }

    pub fn parse_skew_x_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"skewX"), |p| {
            let angle = p.parse_scalar_token()?;
            Some(Matrix3::skew_x(angle))
        })
    }

    pub fn parse_skew_y_token(&mut self) -> Option<Matrix3> {
        self.parse_parenthesized(Some(b"skewY"), |p| {
            let angle = p.parse_scalar_token()?;
            Some(Matrix3::skew_y(angle))
        })
    }

    pub fn parse_transform(&mut self) -> Option<Matrix3> {
        let mut matrix = Matrix3::identity();
        let mut parsed = false;
        loop {
            let m = self
                .parse_matrix_token()
                .or_else(|| self.parse_translate_token())
                .or_else(|| self.parse_scale_token())
                .or_else(|| self.parse_rotate_token())
                .or_else(|| self.parse_skew_x_token())
                .or_else(|| self.parse_skew_y_token());
            let Some(m) = m else {
                break;
            };
            matrix = matrix.concat(&m);
            parsed = true;
            self.parse_comma_wsp_token();
        }
        self.parse_ws_token();
        if parsed && self.parse_eos_token() {
            Some(matrix)
        } else {
            None
        }
    }

    pub fn parse_paint(&mut self) -> Option<SvgPaint> {
        self.parse_ws_token();
        let paint = if let Some(c) = self.parse_svg_color_inner(Vec::new()) {
            Some(SvgPaint {
                kind: PaintType::Color,
                color: c,
                iri: None,
            })
        } else if self.parse_expected_string_token(b"none") {
            Some(SvgPaint {
                kind: PaintType::None,
                color: SvgColor::default(),
                iri: None,
            })
        } else if let Some(firi) = self.parse_func_iri_token() {
            self.parse_ws_token();
            let fallback = self.parse_svg_color_inner(Vec::new()).unwrap_or_default();
            Some(SvgPaint {
                kind: PaintType::Iri,
                color: fallback,
                iri: firi.iri,
            })
        } else {
            None
        };
        self.parse_ws_token();
        if self.parse_eos_token() {
            paint
        } else {
            None
        }
    }

    pub fn parse_func_iri(&mut self) -> Option<SvgFuncIri> {
        let firi = if self.parse_expected_string_token(b"none") {
            Some(SvgFuncIri {
                kind: FuncIriType::None,
                iri: None,
            })
        } else {
            self.parse_func_iri_token()
        };
        if self.parse_eos_token() {
            firi
        } else {
            None
        }
    }

    fn parse_enum_map<T: Copy>(&mut self, entries: &[(&[u8], T)]) -> Option<T> {
        for &(name, val) in entries {
            if self.parse_expected_string_token(name) {
                return Some(val);
            }
        }
        None
    }

    pub fn parse_line_cap(&mut self) -> Option<LineCap> {
        const MAP: [(&[u8], LineCap); 3] = [
            (b"butt", LineCap::Butt),
            (b"round", LineCap::Round),
            (b"square", LineCap::Square),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_line_join(&mut self) -> Option<LineJoin> {
        const MAP: [(&[u8], LineJoin); 4] = [
            (b"miter", LineJoin::Miter),
            (b"round", LineJoin::Round),
            (b"bevel", LineJoin::Bevel),
            (b"inherit", LineJoin::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_obb_units(&mut self) -> Option<ObjectBoundingBoxUnits> {
        const MAP: [(&[u8], ObjectBoundingBoxUnits); 2] = [
            (b"userSpaceOnUse", ObjectBoundingBoxUnits::UserSpaceOnUse),
            (b"objectBoundingBox", ObjectBoundingBoxUnits::ObjectBoundingBox),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_points(&mut self) -> Option<Vec<Point>> {
        let mut pts = Vec::new();
        self.advance_while(is_ws);
        let mut parsed = false;
        loop {
            if parsed && !self.parse_comma_wsp_token() {
                break;
            }
            let Some(x) = self.parse_scalar_token() else {
                break;
            };
            if !self.parse_comma_wsp_token()
                && !self.parse_eos_token()
                && self.bytes[self.pos] != b'-'
            {
                break;
            }
            let Some(y) = self.parse_scalar_token() else {
                break;
            };
            pts.push(Point::new(x, y));
            parsed = true;
        }
        if parsed && self.parse_eos_token() {
            Some(pts)
        } else {
            None
        }
    }

    pub fn parse_fill_rule(&mut self) -> Option<FillRule> {
        const MAP: [(&[u8], FillRule); 3] = [
            (b"nonzero", FillRule::NonZero),
            (b"evenodd", FillRule::EvenOdd),
            (b"inherit", FillRule::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_visibility(&mut self) -> Option<Visibility> {
        const MAP: [(&[u8], Visibility); 4] = [
            (b"visible", Visibility::Visible),
            (b"hidden", Visibility::Hidden),
            (b"collapse", Visibility::Collapse),
            (b"inherit", Visibility::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_dash_array(&mut self) -> Option<DashArray> {
        let da = if self.parse_expected_string_token(b"none") {
            Some(DashArray {
                kind: DashArrayType::None,
                dashes: Vec::new(),
            })
        } else if self.parse_expected_string_token(b"inherit") {
            Some(DashArray {
                kind: DashArrayType::Inherit,
                dashes: Vec::new(),
            })
        } else {
            let mut dashes = Vec::new();
            while let Some(d) = self.parse_length() {
                dashes.push(d);
            }
            if dashes.is_empty() {
                None
            } else {
                Some(DashArray {
                    kind: DashArrayType::DashArray,
                    dashes,
                })
            }
        };
        if self.parse_eos_token() {
            da
        } else {
            None
        }
    }

    pub fn parse_font_family(&mut self) -> Option<FontFamily> {
        let family = if self.parse_expected_string_token(b"inherit") {
            FontFamily {
                kind: FontFamilyType::Inherit,
                family: String::new(),
            }
        } else {
            let rem = self.remaining();
            let end = rem.iter().position(|&b| b == b',').unwrap_or(rem.len());
            let name = String::from_utf8_lossy(&rem[..end]).into_owned();
            self.pos = self.bytes.len();
            FontFamily {
                kind: FontFamilyType::Family,
                family: name,
            }
        };
        if self.parse_eos_token() {
            Some(family)
        } else {
            None
        }
    }

    pub fn parse_font_size(&mut self) -> Option<FontSize> {
        let fs = if self.parse_expected_string_token(b"inherit") {
            Some(FontSize {
                kind: FontSizeType::Inherit,
                size: Length::number(0.0),
            })
        } else {
            self.parse_length().map(|length| FontSize {
                kind: FontSizeType::Length,
                size: length,
            })
        };
        if self.parse_eos_token() {
            fs
        } else {
            None
        }
    }

    pub fn parse_font_style(&mut self) -> Option<FontStyle> {
        const MAP: [(&[u8], FontStyle); 4] = [
            (b"normal", FontStyle::Normal),
            (b"italic", FontStyle::Italic),
            (b"oblique", FontStyle::Oblique),
            (b"inherit", FontStyle::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_font_weight(&mut self) -> Option<FontWeight> {
        const MAP: [(&[u8], FontWeight); 14] = [
            (b"normal", FontWeight::Normal),
            (b"bold", FontWeight::Bold),
            (b"bolder", FontWeight::Bolder),
            (b"lighter", FontWeight::Lighter),
            (b"100", FontWeight::W100),
            (b"200", FontWeight::W200),
            (b"300", FontWeight::W300),
            (b"400", FontWeight::W400),
            (b"500", FontWeight::W500),
            (b"600", FontWeight::W600),
            (b"700", FontWeight::W700),
            (b"800", FontWeight::W800),
            (b"900", FontWeight::W900),
            (b"inherit", FontWeight::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_text_anchor(&mut self) -> Option<TextAnchor> {
        const MAP: [(&[u8], TextAnchor); 4] = [
            (b"start", TextAnchor::Start),
            (b"middle", TextAnchor::Middle),
            (b"end", TextAnchor::End),
            (b"inherit", TextAnchor::Inherit),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_preserve_aspect_ratio(
        &mut self,
        initial: PreserveAspectRatio,
    ) -> Option<PreserveAspectRatio> {
        const ALIGN_MAP: [(&[u8], PreserveAspectRatioAlign); 10] = [
            (b"none", PreserveAspectRatioAlign::None),
            (b"xMinYMin", PreserveAspectRatioAlign::XMinYMin),
            (b"xMidYMin", PreserveAspectRatioAlign::XMidYMin),
            (b"xMaxYMin", PreserveAspectRatioAlign::XMaxYMin),
            (b"xMinYMid", PreserveAspectRatioAlign::XMinYMid),
            (b"xMidYMid", PreserveAspectRatioAlign::XMidYMid),
            (b"xMaxYMid", PreserveAspectRatioAlign::XMaxYMid),
            (b"xMinYMax", PreserveAspectRatioAlign::XMinYMax),
            (b"xMidYMax", PreserveAspectRatioAlign::XMidYMax),
            (b"xMaxYMax", PreserveAspectRatioAlign::XMaxYMax),
        ];
        const SCALE_MAP: [(&[u8], PreserveAspectRatioScale); 2] = [
            (b"meet", PreserveAspectRatioScale::Meet),
            (b"slice", PreserveAspectRatioScale::Slice),
        ];

        self.parse_expected_string_token(b"defer");
        self.parse_ws_token();

        let align = self.parse_enum_map(&ALIGN_MAP)?;
        self.parse_ws_token();
        let scale = self.parse_enum_map(&SCALE_MAP).unwrap_or(initial.scale);
        if self.parse_eos_token() {
            Some(PreserveAspectRatio { align, scale })
        } else {
            None
        }
    }

    pub fn parse_length_list(&mut self) -> Option<Vec<Length>> {
        let mut vals = Vec::new();
        while let Some(v) = self.parse_length() {
            vals.push(v);
            self.parse_comma_wsp_token();
        }
        if !vals.is_empty() && self.parse_eos_token() {
            Some(vals)
        } else {
            None
        }
    }

    pub fn parse_number_list(&mut self) -> Option<Vec<f32>> {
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

    pub fn parse_colorspace(&mut self) -> Option<Colorspace> {
        const MAP: [(&[u8], Colorspace); 3] = [
            (b"auto", Colorspace::Auto),
            (b"sRGB", Colorspace::SRgb),
            (b"linearRGB", Colorspace::LinearRgb),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_display(&mut self) -> Option<Display> {
        const MAP: [(&[u8], Display); 2] = [
            (b"inline", Display::Inline),
            (b"none", Display::None),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_spread_method(&mut self) -> Option<SpreadMethod> {
        const MAP: [(&[u8], SpreadMethod); 3] = [
            (b"pad", SpreadMethod::Pad),
            (b"reflect", SpreadMethod::Reflect),
            (b"repeat", SpreadMethod::Repeat),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }

    pub fn parse_xml_space(&mut self) -> Option<XmlSpace> {
        const MAP: [(&[u8], XmlSpace); 2] = [
            (b"default", XmlSpace::Default),
            (b"preserve", XmlSpace::Preserve),
        ];
        let v = self.parse_enum_map(&MAP)?;
        if self.parse_eos_token() { Some(v) } else { None }
    }
}

/// Trims ASCII control/space bytes (`b <= b' '`, matching `TrimmedString` in `SkSVGDOM.cpp`
/// where signed `char <= ' '` is checked; for UTF-8 non-ASCII bytes >= 0x80, wait: in C++ on x86_64
/// `char` is signed, so `0x80..=0xFF` are negative and `<= ' '`! To be careful with ASCII style keys
/// and UTF-8 values, trim `0x01..=0x20` or `b <= b' '`—in practice style keys/values are ASCII).
#[inline]
pub fn trim_style_bytes(slice: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = slice.len();
    while start < end && slice[start] <= b' ' {
        start += 1;
    }
    while end > start && slice[end - 1] <= b' ' {
        end -= 1;
    }
    &slice[start..end]
}

/// Splits a CSS `style="foo: bar; baz: ..."` attribute into `(name, value)` byte ranges,
/// matching `StyleIterator` in `SkSVGDOM.cpp` (stops at the first entry with an empty name).
pub fn parse_style_attributes(style: &[u8]) -> Vec<(&[u8], &[u8])> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < style.len() {
        let sep = style[pos..]
            .iter()
            .position(|&b| b == b';')
            .map(|rel| pos + rel)
            .unwrap_or(style.len());
        let segment = &style[pos..sep];
        let colon = segment.iter().position(|&b| b == b':');
        let (name, value) = match colon {
            Some(c) => (
                trim_style_bytes(&segment[..c]),
                trim_style_bytes(&segment[c + 1..]),
            ),
            None => (&[][..], &[][..]),
        };
        if name.is_empty() {
            break;
        }
        out.push((name, value));
        pos = if sep < style.len() { sep + 1 } else { style.len() };
    }
    out
}
