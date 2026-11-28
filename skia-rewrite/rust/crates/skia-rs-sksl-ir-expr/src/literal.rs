//! Safe Rust implementation of SkSL `Literal` formatting and comparison
//! (`src/sksl/ir/SkSLLiteral.cpp`) and `Expression::isIncomplete` (`src/sksl/ir/SkSLExpression.cpp`).

use crate::{ComparisonResult, ExpressionKind, NumberKind};

/// Formats a finite `f64` identically to C/C++ classic-locale `printf("%.*g", precision, value)`.
fn format_general_f64(value: f64, precision: usize) -> String {
    debug_assert!(precision >= 1);

    if value.is_nan() {
        return if value.is_sign_negative() {
            String::from("-nan")
        } else {
            String::from("nan")
        };
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            String::from("-inf")
        } else {
            String::from("inf")
        };
    }

    let neg = value.is_sign_negative();
    let abs = value.abs();

    if abs == 0.0 {
        return if neg {
            String::from("-0")
        } else {
            String::from("0")
        };
    }

    let sci = format!("{:.prec$e}", abs, prec = precision - 1);
    let e_pos = sci.find('e').expect("scientific format contains 'e'");
    let mantissa = &sci[..e_pos];
    let exp: i32 = sci[e_pos + 1..]
        .parse()
        .expect("scientific format exponent is valid i32");

    let mut digits = Vec::with_capacity(precision);
    for b in mantissa.bytes() {
        if b.is_ascii_digit() {
            digits.push(b);
        }
    }

    let mut out = String::with_capacity(precision + 10);
    if neg {
        out.push('-');
    }

    if exp < -4 || exp >= precision as i32 {
        let mut last_nonzero = digits.len();
        while last_nonzero > 1 && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        out.push(digits[0] as char);
        if last_nonzero > 1 {
            out.push('.');
            for &d in &digits[1..last_nonzero] {
                out.push(d as char);
            }
        }
        out.push('e');
        if exp < 0 {
            out.push('-');
        } else {
            out.push('+');
        }
        let abs_exp = exp.unsigned_abs();
        if abs_exp < 10 {
            out.push('0');
        }
        out.push_str(&abs_exp.to_string());
    } else if exp < 0 {
        let mut last_nonzero = digits.len();
        while last_nonzero > 0 && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        out.push_str("0.");
        for _ in 0..((-exp - 1) as usize) {
            out.push('0');
        }
        for &d in &digits[..last_nonzero] {
            out.push(d as char);
        }
    } else {
        let int_digits = (exp + 1) as usize;
        for &d in &digits[..int_digits] {
            out.push(d as char);
        }
        let mut last_nonzero = digits.len();
        while last_nonzero > int_digits && digits[last_nonzero - 1] == b'0' {
            last_nonzero -= 1;
        }
        if last_nonzero > int_digits {
            out.push('.');
            for &d in &digits[int_digits..last_nonzero] {
                out.push(d as char);
            }
        }
    }

    out
}

/// Exact port of `skstd::to_string(float)` used by `Literal::description`.
pub fn format_sksl_float(value: f32) -> String {
    let mut text = format_general_f64(value as f64, 7);
    if value.is_finite() {
        let roundtripped = text.parse::<f64>().unwrap_or(f64::NAN) as f32;
        if value != roundtripped {
            text = format_general_f64(value as f64, 9);
        }
    }
    if !text.contains('.') && !text.contains('e') {
        text.push_str(".0");
    }
    text
}

/// Exact port of `Literal::description(OperatorPrecedence)`.
pub fn format_literal_description(number_kind: NumberKind, value: f64) -> String {
    match number_kind {
        NumberKind::Boolean => {
            if value != 0.0 {
                String::from("true")
            } else {
                String::from("false")
            }
        }
        NumberKind::Signed | NumberKind::Unsigned => {
            // C++: `std::to_string(this->intValue())` where `intValue()` casts `double` -> `int64_t`.
            (value as i64).to_string()
        }
        NumberKind::Float | NumberKind::Nonnumeric => {
            // C++: `skstd::to_string(this->floatValue())` where `floatValue()` casts `double` -> `float`.
            format_sksl_float(value as f32)
        }
    }
}

/// Exact port of `Literal::compareConstant`.
pub fn compare_literal_constant(
    lhs_kind: NumberKind,
    lhs_value: f64,
    rhs_is_literal: bool,
    rhs_kind: NumberKind,
    rhs_value: f64,
) -> ComparisonResult {
    if !rhs_is_literal || lhs_kind != rhs_kind {
        return ComparisonResult::Unknown;
    }
    if lhs_value == rhs_value {
        ComparisonResult::Equal
    } else {
        ComparisonResult::NotEqual
    }
}

/// Result of `Expression::isIncomplete`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IncompleteExprCheck {
    pub is_incomplete: bool,
    /// When `true`, report error at `pos.after()`, otherwise at `pos`.
    pub use_after_pos: bool,
    pub error_message: &'static str,
}

/// Exact port of `Expression::isIncomplete(const Context&)`.
pub fn check_expression_incomplete(
    kind: ExpressionKind,
    is_sk_caps_type: bool,
) -> IncompleteExprCheck {
    match kind {
        ExpressionKind::FunctionReference => IncompleteExprCheck {
            is_incomplete: true,
            use_after_pos: true,
            error_message: "expected '(' to begin function call",
        },
        ExpressionKind::MethodReference => IncompleteExprCheck {
            is_incomplete: true,
            use_after_pos: true,
            error_message: "expected '(' to begin method call",
        },
        ExpressionKind::TypeReference => IncompleteExprCheck {
            is_incomplete: true,
            use_after_pos: true,
            error_message: "expected '(' to begin constructor invocation",
        },
        ExpressionKind::VariableReference if is_sk_caps_type => IncompleteExprCheck {
            is_incomplete: true,
            use_after_pos: false,
            error_message: "invalid expression",
        },
        _ => IncompleteExprCheck {
            is_incomplete: false,
            use_after_pos: false,
            error_message: "",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literal_formatting_matches_sksl() {
        assert_eq!(format_literal_description(NumberKind::Boolean, 1.0), "true");
        assert_eq!(format_literal_description(NumberKind::Boolean, 0.0), "false");
        assert_eq!(format_literal_description(NumberKind::Signed, -42.0), "-42");
        assert_eq!(
            format_literal_description(NumberKind::Unsigned, 4294967295.0),
            "4294967295"
        );
        assert_eq!(format_literal_description(NumberKind::Float, 0.0), "0.0");
        assert_eq!(format_literal_description(NumberKind::Float, 1.0), "1.0");
        assert_eq!(format_literal_description(NumberKind::Float, 0.5), "0.5");
        assert_eq!(
            format_literal_description(NumberKind::Float, -0.0),
            "-0.0"
        );
        assert_eq!(
            format_literal_description(NumberKind::Float, 1e20),
            "1e+20"
        );
    }

    #[test]
    fn literal_compare_constant_semantics() {
        assert_eq!(
            compare_literal_constant(NumberKind::Float, 1.0, true, NumberKind::Float, 1.0),
            ComparisonResult::Equal
        );
        assert_eq!(
            compare_literal_constant(NumberKind::Float, 1.0, true, NumberKind::Float, 2.0),
            ComparisonResult::NotEqual
        );
        assert_eq!(
            compare_literal_constant(NumberKind::Float, 1.0, false, NumberKind::Float, 1.0),
            ComparisonResult::Unknown
        );
        assert_eq!(
            compare_literal_constant(NumberKind::Float, 1.0, true, NumberKind::Signed, 1.0),
            ComparisonResult::Unknown
        );
    }

    #[test]
    fn incomplete_expression_messages() {
        let f = check_expression_incomplete(ExpressionKind::FunctionReference, false);
        assert!(f.is_incomplete && f.use_after_pos);
        assert_eq!(f.error_message, "expected '(' to begin function call");

        let m = check_expression_incomplete(ExpressionKind::MethodReference, false);
        assert!(m.is_incomplete && m.use_after_pos);
        assert_eq!(m.error_message, "expected '(' to begin method call");

        let t = check_expression_incomplete(ExpressionKind::TypeReference, false);
        assert!(t.is_incomplete && t.use_after_pos);
        assert_eq!(t.error_message, "expected '(' to begin constructor invocation");

        let c = check_expression_incomplete(ExpressionKind::VariableReference, true);
        assert!(c.is_incomplete && !c.use_after_pos);
        assert_eq!(c.error_message, "invalid expression");

        let ok = check_expression_incomplete(ExpressionKind::VariableReference, false);
        assert!(!ok.is_incomplete);
    }
}
