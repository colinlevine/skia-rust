//! Text glyph-run whitespace consolidation, XML escaping, and position list builder
//! matching `SVGTextBuilder` in `src/svg/SkSVGDevice.cpp`.

use crate::format::{append_unichar_utf8, fmt_c99_g_stack};

/// Matches `SK_ScalarNearlyZero = SK_Scalar1 / (1 << 12)`.
const SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / 4096.0_f32;

/// Exact port of `SVGTextBuilder` in `src/svg/SkSVGDevice.cpp`.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgTextBuilder {
    origin_x: f32,
    origin_y: f32,
    text: Vec<u8>,
    pos_x: String,
    pos_y: String,
    const_y_str: String,
    const_y: f32,
    last_char_was_whitespace: bool,
    has_const_y: bool,
}

impl SvgTextBuilder {
    /// Creates a new builder positioned at `origin = (origin_x, origin_y)`.
    /// Starts in whitespace mode to strip leading whitespace (matching `SVGTextBuilder`).
    pub const fn new(origin_x: f32, origin_y: f32) -> Self {
        Self {
            origin_x,
            origin_y,
            text: Vec::new(),
            pos_x: String::new(),
            pos_y: String::new(),
            const_y_str: String::new(),
            const_y: 0.0,
            last_char_was_whitespace: true,
            has_const_y: true,
        }
    }

    /// Resets the builder for a new glyph run while preserving existing buffer capacities.
    #[inline]
    pub fn reset(&mut self, origin_x: f32, origin_y: f32) {
        self.origin_x = origin_x;
        self.origin_y = origin_y;
        self.text.clear();
        self.pos_x.clear();
        self.pos_y.clear();
        self.const_y_str.clear();
        self.const_y = 0.0;
        self.last_char_was_whitespace = true;
        self.has_const_y = true;
    }

    /// Appends one glyph's `SkUnichar` and local `(x, y)` position.
    pub fn append_unichar(&mut self, c: i32, px: f32, py: f32) {
        let mut discard_pos = false;
        let mut is_whitespace = false;

        match c {
            0x20 | 0x09 => {
                // ' ' or '\t': consolidate whitespace to match SVG's xml:space=default munging.
                if self.last_char_was_whitespace {
                    discard_pos = true;
                } else {
                    append_unichar_utf8(c, &mut self.text);
                }
                is_whitespace = true;
            }
            0x00 => {
                // Inconvertible glyph; not legal in XML. Preserve whitespace consolidation state.
                discard_pos = true;
                is_whitespace = self.last_char_was_whitespace;
            }
            0x26 => self.text.extend_from_slice(b"&amp;"),
            0x22 => self.text.extend_from_slice(b"&quot;"),
            0x27 => self.text.extend_from_slice(b"&apos;"),
            0x3C => self.text.extend_from_slice(b"&lt;"),
            0x3E => self.text.extend_from_slice(b"&gt;"),
            _ => append_unichar_utf8(c, &mut self.text),
        }

        self.last_char_was_whitespace = is_whitespace;

        if discard_pos {
            return;
        }

        let x = px + self.origin_x;
        let y = py + self.origin_y;
        let mut num_buf = [0u8; 64];
        let x_len = fmt_c99_g_stack(x as f64, 8, &mut num_buf);
        if let Ok(xs) = core::str::from_utf8(&num_buf[..x_len]) {
            self.pos_x.push_str(xs);
        }
        self.pos_x.push_str(", ");
        let y_len = fmt_c99_g_stack(y as f64, 8, &mut num_buf);
        if let Ok(ys) = core::str::from_utf8(&num_buf[..y_len]) {
            self.pos_y.push_str(ys);
        }
        self.pos_y.push_str(", ");

        if self.const_y_str.is_empty() {
            self.const_y_str.push_str(&self.pos_y);
            self.const_y = y;
        } else {
            self.has_const_y &= (self.const_y - y).abs() <= SCALAR_NEARLY_ZERO;
        }
    }

    /// Appends a slice of `(unichar, x, y)` tuples.
    pub fn append_run(&mut self, unichars: &[i32], positions: &[[f32; 2]]) {
        let count = unichars.len().min(positions.len());
        for i in 0..count {
            self.append_unichar(unichars[i], positions[i][0], positions[i][1]);
        }
    }

    /// Escaped UTF-8 bytes for the `<text>` body.
    #[inline]
    pub fn text_bytes(&self) -> &[u8] {
        &self.text
    }

    /// Formatted `x` attribute string (`"%.8g, "` per kept glyph).
    #[inline]
    pub fn pos_x(&self) -> &str {
        &self.pos_x
    }

    /// Formatted `y` attribute string (single value when all y coords are nearly equal, else list).
    #[inline]
    pub fn pos_y(&self) -> &str {
        if self.has_const_y {
            &self.const_y_str
        } else {
            &self.pos_y
        }
    }
}
