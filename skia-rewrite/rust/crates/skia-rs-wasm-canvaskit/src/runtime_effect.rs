//! SkSL RuntimeEffect uniform reflection & float-to-int bit-reinterpretation
//! (`fromUniform`, `castUniforms`) plus `SkFontMetrics` flag helpers
//! (`canvaskit_bindings.cpp`).

/// Matches `SkRuntimeEffect::Uniform::Type` enum order in `include/effects/SkRuntimeEffect.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum UniformType {
    Float = 0,
    Float2 = 1,
    Float3 = 2,
    Float4 = 3,
    Float2x2 = 4,
    Float3x3 = 5,
    Float4x4 = 6,
    Int = 7,
    Int2 = 8,
    Int3 = 9,
    Int4 = 10,
}

impl UniformType {
    pub const fn from_raw(raw: i32) -> Option<Self> {
        match raw {
            0 => Some(Self::Float),
            1 => Some(Self::Float2),
            2 => Some(Self::Float3),
            3 => Some(Self::Float4),
            4 => Some(Self::Float2x2),
            5 => Some(Self::Float3x3),
            6 => Some(Self::Float4x4),
            7 => Some(Self::Int),
            8 => Some(Self::Int2),
            9 => Some(Self::Int3),
            10 => Some(Self::Int4),
            _ => None,
        }
    }
}

/// Input uniform descriptor matching `SkRuntimeEffect::Uniform`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UniformDesc {
    pub uniform_type: UniformType,
    pub count: i32,
    pub offset_bytes: usize,
}

/// Reflected CanvasKit `RuntimeEffectUniform` layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeEffectUniformLayout {
    pub columns: i32,
    pub rows: i32,
    pub slot: i32,
    pub is_integer: bool,
}

/// Computes CanvasKit's `RuntimeEffectUniform` fields from an `SkRuntimeEffect::Uniform`,
/// matching `fromUniform()` in `canvaskit_bindings.cpp`.
pub const fn from_uniform(desc: UniformDesc) -> RuntimeEffectUniformLayout {
    let mut rows = desc.count;
    let mut columns = 1;
    let mut is_integer = false;
    match desc.uniform_type {
        UniformType::Float => {}
        UniformType::Float2 => columns = 2,
        UniformType::Float3 => columns = 3,
        UniformType::Float4 => columns = 4,
        UniformType::Float2x2 => {
            columns = 2;
            rows *= 2;
        }
        UniformType::Float3x3 => {
            columns = 3;
            rows *= 3;
        }
        UniformType::Float4x4 => {
            columns = 4;
            rows *= 4;
        }
        UniformType::Int => is_integer = true,
        UniformType::Int2 => {
            columns = 2;
            is_integer = true;
        }
        UniformType::Int3 => {
            columns = 3;
            is_integer = true;
        }
        UniformType::Int4 => {
            columns = 4;
            is_integer = true;
        }
    }
    let slot = (desc.offset_bytes / core::mem::size_of::<f32>()) as i32;
    RuntimeEffectUniformLayout {
        columns,
        rows,
        slot,
        is_integer,
    }
}

/// Casts integer-typed uniform slots from JS `f32` values into raw `i32` bit patterns
/// inside a float buffer, matching `castUniforms()` in `canvaskit_bindings.cpp`.
///
/// Returns `true` if casting ran (buffer length matched `expected_uniform_bytes`),
/// `false` if lengths mismatched (no-op, matching upstream).
pub fn cast_uniforms_in_place(
    float_data: &mut [f32],
    expected_uniform_bytes: usize,
    uniforms: &[UniformDesc],
) -> bool {
    if core::mem::size_of_val(float_data) != expected_uniform_bytes {
        return false;
    }
    for &u in uniforms {
        let layout = from_uniform(u);
        if layout.is_integer {
            let total = (layout.columns * layout.rows).max(0) as usize;
            let start = layout.slot.max(0) as usize;
            for i in 0..total {
                if let Some(slot_ref) = float_data.get_mut(start + i) {
                    let num_as_int = *slot_ref as i32;
                    *slot_ref = f32::from_bits(num_as_int as u32);
                }
            }
        }
    }
    true
}

/// FontMetrics validity flag bits matching `SkFontMetrics::FontMetricsFlags`.
pub const FONT_METRICS_UNDERLINE_THICKNESS_VALID: u32 = 1 << 0;
pub const FONT_METRICS_UNDERLINE_POSITION_VALID: u32 = 1 << 1;
pub const FONT_METRICS_STRIKEOUT_THICKNESS_VALID: u32 = 1 << 2;
pub const FONT_METRICS_STRIKEOUT_POSITION_VALID: u32 = 1 << 3;
pub const FONT_METRICS_BOUNDS_INVALID: u32 = 1 << 4;

/// Structured view of `SkFontMetrics` fields exposed to JS by `Font::getMetrics`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JsFontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub underline_thickness: Option<f32>,
    pub underline_position: Option<f32>,
    pub strikeout_thickness: Option<f32>,
    pub strikeout_position: Option<f32>,
    pub bounds: Option<[f32; 4]>,
}

#[allow(clippy::too_many_arguments)]
pub fn extract_js_font_metrics(
    flags: u32,
    ascent: f32,
    descent: f32,
    leading: f32,
    underline_thickness: f32,
    underline_position: f32,
    strikeout_thickness: f32,
    strikeout_position: f32,
    x_min: f32,
    top: f32,
    x_max: f32,
    bottom: f32,
) -> JsFontMetrics {
    JsFontMetrics {
        ascent,
        descent,
        leading,
        underline_thickness: if (flags & FONT_METRICS_UNDERLINE_THICKNESS_VALID) != 0 {
            Some(underline_thickness)
        } else {
            None
        },
        underline_position: if (flags & FONT_METRICS_UNDERLINE_POSITION_VALID) != 0 {
            Some(underline_position)
        } else {
            None
        },
        strikeout_thickness: if (flags & FONT_METRICS_STRIKEOUT_THICKNESS_VALID) != 0 {
            Some(strikeout_thickness)
        } else {
            None
        },
        strikeout_position: if (flags & FONT_METRICS_STRIKEOUT_POSITION_VALID) != 0 {
            Some(strikeout_position)
        } else {
            None
        },
        bounds: if (flags & FONT_METRICS_BOUNDS_INVALID) == 0 {
            Some([x_min, top, x_max, bottom])
        } else {
            None
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_uniform_matrix_and_int_layouts() {
        let m3 = from_uniform(UniformDesc {
            uniform_type: UniformType::Float3x3,
            count: 2,
            offset_bytes: 16,
        });
        assert_eq!(m3.columns, 3);
        assert_eq!(m3.rows, 6);
        assert_eq!(m3.slot, 4);
        assert!(!m3.is_integer);

        let i4 = from_uniform(UniformDesc {
            uniform_type: UniformType::Int4,
            count: 1,
            offset_bytes: 0,
        });
        assert_eq!(i4.columns, 4);
        assert_eq!(i4.rows, 1);
        assert_eq!(i4.slot, 0);
        assert!(i4.is_integer);
    }

    #[test]
    fn cast_uniforms_reinterprets_only_integers() {
        let uniforms = [
            UniformDesc {
                uniform_type: UniformType::Float,
                count: 1,
                offset_bytes: 0,
            },
            UniformDesc {
                uniform_type: UniformType::Int2,
                count: 1,
                offset_bytes: 4,
            },
        ];
        let mut buf = [2.5f32, 42.9f32, -7.2f32];
        assert!(cast_uniforms_in_place(&mut buf, 12, &uniforms));
        assert_eq!(buf[0], 2.5f32);
        assert_eq!(buf[1].to_bits() as i32, 42);
        assert_eq!(buf[2].to_bits() as i32, -7);

        // Size mismatch must be a no-op returning false.
        let mut wrong = [1.0f32, 2.0f32];
        assert!(!cast_uniforms_in_place(&mut wrong, 12, &uniforms));
        assert_eq!(wrong, [1.0f32, 2.0f32]);
    }

    #[test]
    fn font_metrics_optional_flags() {
        let fm = extract_js_font_metrics(
            FONT_METRICS_UNDERLINE_THICKNESS_VALID | FONT_METRICS_BOUNDS_INVALID,
            -10.0,
            3.0,
            1.0,
            1.5,
            2.0,
            1.0,
            -4.0,
            0.0,
            -12.0,
            8.0,
            4.0,
        );
        assert_eq!(fm.underline_thickness, Some(1.5));
        assert_eq!(fm.underline_position, None);
        assert_eq!(fm.bounds, None);
    }
}
