//! Safe Rust port of `src/gpu/BlendFormula.cpp` and `src/gpu/BlendFormula.h`.

use crate::blend::{
    blend_allows_coverage_as_alpha, blend_coeffs_use_dst_color, blend_coeffs_use_src_color,
    blend_modifies_dst, BlendCoeff, BlendEquation, BlendMode,
};

/// Values the shader can write to primary and secondary outputs, matching
/// `skgpu::BlendFormula::OutputType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OutputType {
    None = 0,
    Coverage = 1,
    Modulate = 2,
    SAModulate = 3,
    ISAModulate = 4,
    ISCModulate = 5,
}

pub const PROP_MODIFIES_DST: u8 = 1 << 0;
pub const PROP_UNAFFECTED_BY_DST: u8 = 1 << 1;
pub const PROP_UNAFFECTED_BY_DST_IF_OPAQUE: u8 = 1 << 2;
pub const PROP_USES_INPUT_COLOR: u8 = 1 << 3;
pub const PROP_CAN_TWEAK_ALPHA_FOR_COVERAGE: u8 = 1 << 4;

/// Unpacked representation of `skgpu::BlendFormula`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BlendFormula {
    pub primary_output: OutputType,
    pub secondary_output: OutputType,
    pub equation: BlendEquation,
    pub src_coeff: BlendCoeff,
    pub dst_coeff: BlendCoeff,
    pub props: u8,
}

impl BlendFormula {
    pub const fn new(
        primary_out: OutputType,
        secondary_out: OutputType,
        equation: BlendEquation,
        src_coeff: BlendCoeff,
        dst_coeff: BlendCoeff,
    ) -> Self {
        let props = Self::compute_properties(
            primary_out,
            secondary_out,
            equation,
            src_coeff,
            dst_coeff,
        );
        Self {
            primary_output: primary_out,
            secondary_output: secondary_out,
            equation,
            src_coeff,
            dst_coeff,
            props,
        }
    }

    pub const fn compute_properties(
        primary_out: OutputType,
        secondary_out: OutputType,
        equation: BlendEquation,
        src_coeff: BlendCoeff,
        dst_coeff: BlendCoeff,
    ) -> u8 {
        let mut p = 0u8;
        if blend_modifies_dst(equation, src_coeff, dst_coeff) {
            p |= PROP_MODIFIES_DST;
        }
        if !blend_coeffs_use_dst_color(src_coeff, dst_coeff, false) {
            p |= PROP_UNAFFECTED_BY_DST;
        }
        if !blend_coeffs_use_dst_color(src_coeff, dst_coeff, true) {
            p |= PROP_UNAFFECTED_BY_DST_IF_OPAQUE;
        }
        let primary_uses_color = (primary_out as u8) >= (OutputType::Modulate as u8)
            && blend_coeffs_use_src_color(src_coeff, dst_coeff);
        let secondary_uses_color = (secondary_out as u8) >= (OutputType::Modulate as u8)
            && dst_coeff.refs_src2();
        if primary_uses_color || secondary_uses_color {
            p |= PROP_USES_INPUT_COLOR;
        }
        let can_tweak = ((primary_out as u8) == (OutputType::Modulate as u8)
            || (primary_out as u8) == (OutputType::None as u8))
            && (secondary_out as u8) == (OutputType::None as u8)
            && blend_allows_coverage_as_alpha(equation, src_coeff, dst_coeff);
        if can_tweak {
            p |= PROP_CAN_TWEAK_ALPHA_FOR_COVERAGE;
        }
        p
    }

    #[inline]
    pub const fn has_secondary_output(&self) -> bool {
        (self.secondary_output as u8) != (OutputType::None as u8)
    }

    #[inline]
    pub const fn modifies_dst(&self) -> bool {
        (self.props & PROP_MODIFIES_DST) != 0
    }

    #[inline]
    pub const fn unaffected_by_dst(&self) -> bool {
        (self.props & PROP_UNAFFECTED_BY_DST) != 0
    }

    #[inline]
    pub const fn unaffected_by_dst_if_opaque(&self) -> bool {
        (self.props & PROP_UNAFFECTED_BY_DST_IF_OPAQUE) != 0
    }

    #[inline]
    pub const fn uses_input_color(&self) -> bool {
        (self.props & PROP_USES_INPUT_COLOR) != 0
    }

    #[inline]
    pub const fn can_tweak_alpha_for_coverage(&self) -> bool {
        (self.props & PROP_CAN_TWEAK_ALPHA_FOR_COVERAGE) != 0
    }
}

const fn make_coeff_formula(src_coeff: BlendCoeff, dst_coeff: BlendCoeff) -> BlendFormula {
    if (src_coeff as u8) == (BlendCoeff::Zero as u8)
        && ((dst_coeff as u8) == (BlendCoeff::Zero as u8)
            || (dst_coeff as u8) == (BlendCoeff::One as u8))
    {
        BlendFormula::new(
            OutputType::None,
            OutputType::None,
            BlendEquation::Add,
            BlendCoeff::Zero,
            dst_coeff,
        )
    } else {
        BlendFormula::new(
            OutputType::Modulate,
            OutputType::None,
            BlendEquation::Add,
            src_coeff,
            dst_coeff,
        )
    }
}

const fn make_sa_modulate_formula(src_coeff: BlendCoeff, dst_coeff: BlendCoeff) -> BlendFormula {
    BlendFormula::new(
        OutputType::SAModulate,
        OutputType::None,
        BlendEquation::Add,
        src_coeff,
        dst_coeff,
    )
}

const fn make_coverage_formula(
    one_minus_dst_coeff_modulate_output: OutputType,
    src_coeff: BlendCoeff,
) -> BlendFormula {
    BlendFormula::new(
        OutputType::Modulate,
        one_minus_dst_coeff_modulate_output,
        BlendEquation::Add,
        src_coeff,
        BlendCoeff::IS2C,
    )
}

const fn make_coverage_src_coeff_zero_formula(
    one_minus_dst_coeff_modulate_output: OutputType,
) -> BlendFormula {
    BlendFormula::new(
        one_minus_dst_coeff_modulate_output,
        OutputType::None,
        BlendEquation::ReverseSubtract,
        BlendCoeff::DC,
        BlendCoeff::One,
    )
}

const fn make_coverage_dst_coeff_zero_formula(src_coeff: BlendCoeff) -> BlendFormula {
    BlendFormula::new(
        OutputType::Modulate,
        OutputType::Coverage,
        BlendEquation::Add,
        src_coeff,
        BlendCoeff::IS2A,
    )
}

const COEFF_MODE_COUNT: usize = (BlendMode::LAST_COEFF_MODE as usize) + 1;

const BLEND_TABLE: [[[BlendFormula; COEFF_MODE_COUNT]; 2]; 2] = [
    // isOpaque == false
    [
        // hasCoverage == false
        [
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::Zero), // clear
            make_coeff_formula(BlendCoeff::One, BlendCoeff::Zero),  // src
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),  // dst
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISA),   // src-over
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),   // dst-over
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::Zero),   // src-in
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::SA),   // dst-in
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::Zero),  // src-out
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::ISA),  // dst-out
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::ISA),    // src-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::SA),    // dst-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::ISA),   // xor
            make_coeff_formula(BlendCoeff::One, BlendCoeff::One),   // plus
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::SC),   // modulate
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISC),   // screen
        ],
        // hasCoverage == true
        [
            make_coverage_src_coeff_zero_formula(OutputType::Coverage), // clear
            make_coverage_dst_coeff_zero_formula(BlendCoeff::One),      // src
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),      // dst
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISA),       // src-over
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),       // dst-over
            make_coverage_dst_coeff_zero_formula(BlendCoeff::DA),       // src-in
            make_coverage_src_coeff_zero_formula(OutputType::ISAModulate), // dst-in
            make_coverage_dst_coeff_zero_formula(BlendCoeff::IDA),      // src-out
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::ISA),      // dst-out
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::ISA),        // src-atop
            make_coverage_formula(OutputType::ISAModulate, BlendCoeff::IDA), // dst-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::ISA),       // xor
            make_coeff_formula(BlendCoeff::One, BlendCoeff::One),       // plus
            make_coverage_src_coeff_zero_formula(OutputType::ISCModulate), // modulate
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISC),       // screen
        ],
    ],
    // isOpaque == true
    [
        // hasCoverage == false
        [
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::Zero), // clear
            make_coeff_formula(BlendCoeff::One, BlendCoeff::Zero),  // src
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),  // dst
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISA),   // src-over
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),   // dst-over
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::Zero),   // src-in
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),  // dst-in
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::Zero),  // src-out
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::Zero), // dst-out
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::Zero),   // src-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),   // dst-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::Zero),  // xor
            make_coeff_formula(BlendCoeff::One, BlendCoeff::One),   // plus
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::SC),   // modulate
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISC),   // screen
        ],
        // hasCoverage == true
        [
            make_coverage_src_coeff_zero_formula(OutputType::Coverage), // clear
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISA),       // src
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),      // dst
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISA),       // src-over
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),       // dst-over
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::ISA),        // src-in
            make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),      // dst-in
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::ISA),       // src-out
            make_coverage_src_coeff_zero_formula(OutputType::Coverage), // dst-out
            make_coeff_formula(BlendCoeff::DA, BlendCoeff::ISA),        // src-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),       // dst-atop
            make_coeff_formula(BlendCoeff::IDA, BlendCoeff::ISA),       // xor
            make_coeff_formula(BlendCoeff::One, BlendCoeff::One),       // plus
            make_coverage_src_coeff_zero_formula(OutputType::ISCModulate), // modulate
            make_coeff_formula(BlendCoeff::One, BlendCoeff::ISC),       // screen
        ],
    ],
];

const LCD_BLEND_TABLE: [BlendFormula; COEFF_MODE_COUNT] = [
    make_coverage_src_coeff_zero_formula(OutputType::Coverage),      // clear
    make_coverage_formula(OutputType::Coverage, BlendCoeff::One),    // src
    make_coeff_formula(BlendCoeff::Zero, BlendCoeff::One),           // dst
    make_coverage_formula(OutputType::SAModulate, BlendCoeff::One),  // src-over
    make_coeff_formula(BlendCoeff::IDA, BlendCoeff::One),            // dst-over
    make_coverage_formula(OutputType::Coverage, BlendCoeff::DA),     // src-in
    make_coverage_src_coeff_zero_formula(OutputType::ISAModulate),   // dst-in
    make_coverage_formula(OutputType::Coverage, BlendCoeff::IDA),    // src-out
    make_sa_modulate_formula(BlendCoeff::Zero, BlendCoeff::ISC),     // dst-out
    make_coverage_formula(OutputType::SAModulate, BlendCoeff::DA),   // src-atop
    make_coverage_formula(OutputType::ISAModulate, BlendCoeff::IDA), // dst-atop
    make_coverage_formula(OutputType::SAModulate, BlendCoeff::IDA),  // xor
    make_coeff_formula(BlendCoeff::One, BlendCoeff::One),            // plus
    make_coverage_src_coeff_zero_formula(OutputType::ISCModulate),   // modulate
    make_coeff_formula(BlendCoeff::One, BlendCoeff::ISC),            // screen
];

/// Exact port of `skgpu::GetBlendFormula`.
#[inline]
pub const fn get_blend_formula(
    is_opaque: bool,
    has_coverage: bool,
    xfermode: BlendMode,
) -> BlendFormula {
    let idx = xfermode as usize;
    debug_assert!(idx < COEFF_MODE_COUNT);
    BLEND_TABLE[is_opaque as usize][has_coverage as usize][idx]
}

/// Exact port of `skgpu::GetLCDBlendFormula`.
#[inline]
pub const fn get_lcd_blend_formula(xfermode: BlendMode) -> BlendFormula {
    let idx = xfermode as usize;
    debug_assert!(idx < COEFF_MODE_COUNT);
    LCD_BLEND_TABLE[idx]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_table_invariants() {
        // Verify every formula in both tables satisfies all C++ constructor SkASSERT invariants.
        for opaque in [false, true] {
            for cov in [false, true] {
                for m in 0..COEFF_MODE_COUNT as i32 {
                    let mode = BlendMode::from_i32(m).unwrap();
                    let f = get_blend_formula(opaque, cov, mode);
                    assert_eq!(
                        f.primary_output == OutputType::None,
                        !blend_coeffs_use_src_color(f.src_coeff, f.dst_coeff)
                    );
                    assert!(!f.src_coeff.refs_src2());
                    assert_eq!(
                        f.secondary_output == OutputType::None,
                        !f.dst_coeff.refs_src2()
                    );
                    assert!(
                        f.primary_output != f.secondary_output
                            || f.primary_output == OutputType::None
                    );
                    assert!(
                        f.primary_output != OutputType::None
                            || f.secondary_output == OutputType::None
                    );
                }
            }
        }
        for m in 0..COEFF_MODE_COUNT as i32 {
            let mode = BlendMode::from_i32(m).unwrap();
            let f = get_lcd_blend_formula(mode);
            assert_eq!(
                f.primary_output == OutputType::None,
                !blend_coeffs_use_src_color(f.src_coeff, f.dst_coeff)
            );
            assert!(!f.src_coeff.refs_src2());
            assert_eq!(
                f.secondary_output == OutputType::None,
                !f.dst_coeff.refs_src2()
            );
        }
    }

    #[test]
    fn specific_formulas() {
        let src_over = get_blend_formula(false, false, BlendMode::SrcOver);
        assert_eq!(src_over.equation, BlendEquation::Add);
        assert_eq!(src_over.src_coeff, BlendCoeff::One);
        assert_eq!(src_over.dst_coeff, BlendCoeff::ISA);
        assert!(src_over.can_tweak_alpha_for_coverage());
        assert!(src_over.unaffected_by_dst_if_opaque());
        assert!(!src_over.unaffected_by_dst());

        let dst = get_blend_formula(false, false, BlendMode::Dst);
        assert!(!dst.modifies_dst());
        assert_eq!(dst.primary_output, OutputType::None);

        let lcd_src_over = get_lcd_blend_formula(BlendMode::SrcOver);
        assert!(lcd_src_over.has_secondary_output());
        assert_eq!(lcd_src_over.secondary_output, OutputType::SAModulate);
        assert_eq!(lcd_src_over.dst_coeff, BlendCoeff::IS2C);
    }
}
