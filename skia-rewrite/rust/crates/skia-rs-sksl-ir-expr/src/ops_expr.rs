//! Safe Rust implementation of SkSL expression operators:
//! - `BinaryExpression` (`src/sksl/ir/SkSLBinaryExpression.cpp`)
//! - `PrefixExpression` (`src/sksl/ir/SkSLPrefixExpression.cpp`)
//! - `PostfixExpression` (`src/sksl/ir/SkSLPostfixExpression.cpp`)
//! - `TernaryExpression` (`src/sksl/ir/SkSLTernaryExpression.cpp`)

use crate::{ExpressionKind, OperatorKind, OperatorPrecedence, VariableRefKind};

// ============================================================================
// BinaryExpression
// ============================================================================

/// Error position selection for binary expression validation.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryErrorPos {
    ExprPos = 0,
    LeftPos = 1,
    RightPos = 2,
}

/// Validation result for `BinaryExpression::Convert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryConvertValidation {
    pub ok: bool,
    pub error_pos: BinaryErrorPos,
    pub error_message: String,
}

/// Determines the `VariableRefKind` to apply to the LHS of an assignment operator.
pub fn binary_assignment_ref_kind(op: OperatorKind) -> Option<VariableRefKind> {
    if !op.is_assignment() {
        return None;
    }
    if op != OperatorKind::Eq {
        Some(VariableRefKind::ReadWrite)
    } else {
        Some(VariableRefKind::Write)
    }
}

/// Validates a binary expression after `op.determineBinaryType(...)` has been queried.
#[allow(clippy::too_many_arguments)]
pub fn validate_binary_convert(
    op: OperatorKind,
    binary_type_ok: bool,
    left_display: &str,
    right_display: &str,
    left_resolved_component_opaque: bool,
    left_resolved_contains_atomic: bool,
    strict_es2: bool,
    left_resolved_contains_array: bool,
    right_resolved_contains_array: bool,
) -> BinaryConvertValidation {
    if !binary_type_ok {
        return BinaryConvertValidation {
            ok: false,
            error_pos: BinaryErrorPos::ExprPos,
            error_message: format!(
                "type mismatch: '{}' cannot operate on '{}', '{}'",
                op.tight_operator_name(),
                left_display,
                right_display
            ),
        };
    }

    if op.is_assignment() && (left_resolved_component_opaque || left_resolved_contains_atomic) {
        return BinaryConvertValidation {
            ok: false,
            error_pos: BinaryErrorPos::ExprPos,
            error_message: format!(
                "assignments to opaque type '{}' are not permitted",
                left_display
            ),
        };
    }

    if strict_es2 && !op.is_allowed_in_strict_es2_mode() {
        return BinaryConvertValidation {
            ok: false,
            error_pos: BinaryErrorPos::ExprPos,
            error_message: format!("operator '{}' is not allowed", op.tight_operator_name()),
        };
    }

    if strict_es2 || op == OperatorKind::Comma {
        if left_resolved_contains_array {
            return BinaryConvertValidation {
                ok: false,
                error_pos: BinaryErrorPos::LeftPos,
                error_message: format!(
                    "operator '{}' can not operate on arrays (or structs containing arrays)",
                    op.tight_operator_name()
                ),
            };
        }
        if right_resolved_contains_array {
            return BinaryConvertValidation {
                ok: false,
                error_pos: BinaryErrorPos::RightPos,
                error_message: format!(
                    "operator '{}' can not operate on arrays (or structs containing arrays)",
                    op.tight_operator_name()
                ),
            };
        }
    }

    BinaryConvertValidation {
        ok: true,
        error_pos: BinaryErrorPos::ExprPos,
        error_message: String::new(),
    }
}

/// Formats `BinaryExpression::description(OperatorPrecedence)`.
pub fn format_binary_description(
    op: OperatorKind,
    parent_precedence: OperatorPrecedence,
    left_desc: &str,
    right_desc: &str,
) -> String {
    let op_prec = op.binary_precedence();
    let needs_parens = op_prec >= parent_precedence;
    let mut out = String::with_capacity(
        left_desc.len() + right_desc.len() + op.operator_name().len() + if needs_parens { 2 } else { 0 },
    );
    if needs_parens {
        out.push('(');
    }
    out.push_str(left_desc);
    out.push_str(op.operator_name());
    out.push_str(right_desc);
    if needs_parens {
        out.push(')');
    }
    out
}

// ============================================================================
// PrefixExpression
// ============================================================================

/// Validation outcome for `PrefixExpression::Convert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixConvertValidation {
    pub ok: bool,
    pub needs_assignable_check: bool,
    pub error_message: String,
}

/// Validates a prefix expression according to `PrefixExpression::Convert`.
pub fn validate_prefix_convert(
    op: OperatorKind,
    strict_es2: bool,
    base_is_array: bool,
    base_component_is_number: bool,
    base_is_boolean: bool,
    base_component_is_integer: bool,
    base_display: &str,
) -> PrefixConvertValidation {
    match op {
        OperatorKind::Plus => {
            if base_is_array || !base_component_is_number {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!("'+' cannot operate on '{}'", base_display),
                };
            }
            PrefixConvertValidation {
                ok: true,
                needs_assignable_check: false,
                error_message: String::new(),
            }
        }
        OperatorKind::Minus => {
            if base_is_array || !base_component_is_number {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!("'-' cannot operate on '{}'", base_display),
                };
            }
            PrefixConvertValidation {
                ok: true,
                needs_assignable_check: false,
                error_message: String::new(),
            }
        }
        OperatorKind::PlusPlus | OperatorKind::MinusMinus => {
            if base_is_array || !base_component_is_number {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!(
                        "'{}' cannot operate on '{}'",
                        op.tight_operator_name(),
                        base_display
                    ),
                };
            }
            PrefixConvertValidation {
                ok: true,
                needs_assignable_check: true,
                error_message: String::new(),
            }
        }
        OperatorKind::LogicalNot => {
            if !base_is_boolean {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!(
                        "'{}' cannot operate on '{}'",
                        op.tight_operator_name(),
                        base_display
                    ),
                };
            }
            PrefixConvertValidation {
                ok: true,
                needs_assignable_check: false,
                error_message: String::new(),
            }
        }
        OperatorKind::BitwiseNot => {
            if strict_es2 {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!(
                        "operator '{}' is not allowed",
                        op.tight_operator_name()
                    ),
                };
            }
            if base_is_array || !base_component_is_integer {
                return PrefixConvertValidation {
                    ok: false,
                    needs_assignable_check: false,
                    error_message: format!(
                        "'{}' cannot operate on '{}'",
                        op.tight_operator_name(),
                        base_display
                    ),
                };
            }
            PrefixConvertValidation {
                ok: true,
                needs_assignable_check: false,
                error_message: String::new(),
            }
        }
        _ => PrefixConvertValidation {
            ok: false,
            needs_assignable_check: false,
            error_message: String::from("unsupported prefix operator"),
        },
    }
}

/// Negates a constant value (`-value`).
#[inline]
pub fn negate_constant_value(value: f64) -> f64 {
    -value
}

/// Applies bitwise NOT to an integer constant value (`~static_cast<int64_t>(value)`).
#[inline]
pub fn bitwise_not_constant_value(value: f64) -> f64 {
    (!(value as i64)) as f64
}

/// Simplifies `!(a <op> b)` to `a <inverted_op> b` for relational/equality operators.
pub fn invert_comparison_operator(op: OperatorKind) -> Option<OperatorKind> {
    match op {
        OperatorKind::EqEq => Some(OperatorKind::Neq),
        OperatorKind::Neq => Some(OperatorKind::EqEq),
        OperatorKind::Lt => Some(OperatorKind::GtEq),
        OperatorKind::LtEq => Some(OperatorKind::Gt),
        OperatorKind::Gt => Some(OperatorKind::LtEq),
        OperatorKind::GtEq => Some(OperatorKind::Lt),
        _ => None,
    }
}

/// Plan for simplifying a `PrefixExpression::Make(op, base)`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrefixSimplifyPlan {
    KeepPrefix = 0,
    ReturnBase = 1,
    NegateElements = 2,
    UnwrapDoublePrefixClone = 3,
    UnwrapDoublePrefixMove = 4,
    NegateArray = 5,
    NegateDiagonalMatrix = 6,
    InvertBoolLiteral = 7,
    InvertBinaryComparison = 8,
    BitwiseNotElements = 9,
}

/// Computes the exact simplification plan for `PrefixExpression::Make`.
#[allow(clippy::too_many_arguments)]
pub fn plan_prefix_simplify(
    op: OperatorKind,
    const_value_kind: ExpressionKind,
    const_value_is_compile_time_const: bool,
    inner_prefix_op: Option<OperatorKind>,
    inner_binary_op: Option<OperatorKind>,
) -> (PrefixSimplifyPlan, Option<OperatorKind>) {
    match op {
        OperatorKind::Plus => (PrefixSimplifyPlan::ReturnBase, None),
        OperatorKind::Minus => match const_value_kind {
            ExpressionKind::Literal
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorCompound => (PrefixSimplifyPlan::NegateElements, None),
            ExpressionKind::Prefix if inner_prefix_op == Some(OperatorKind::Minus) => {
                (PrefixSimplifyPlan::UnwrapDoublePrefixClone, None)
            }
            ExpressionKind::ConstructorArray if const_value_is_compile_time_const => {
                (PrefixSimplifyPlan::NegateArray, None)
            }
            ExpressionKind::ConstructorDiagonalMatrix if const_value_is_compile_time_const => {
                (PrefixSimplifyPlan::NegateDiagonalMatrix, None)
            }
            _ => (PrefixSimplifyPlan::KeepPrefix, None),
        },
        OperatorKind::LogicalNot => match const_value_kind {
            ExpressionKind::Literal => (PrefixSimplifyPlan::InvertBoolLiteral, None),
            ExpressionKind::Prefix if inner_prefix_op == Some(OperatorKind::LogicalNot) => {
                (PrefixSimplifyPlan::UnwrapDoublePrefixMove, None)
            }
            ExpressionKind::Binary => {
                if let Some(inv) = inner_binary_op.and_then(invert_comparison_operator) {
                    (PrefixSimplifyPlan::InvertBinaryComparison, Some(inv))
                } else {
                    (PrefixSimplifyPlan::KeepPrefix, None)
                }
            }
            _ => (PrefixSimplifyPlan::KeepPrefix, None),
        },
        OperatorKind::BitwiseNot => match const_value_kind {
            ExpressionKind::Literal
            | ExpressionKind::ConstructorSplat
            | ExpressionKind::ConstructorCompound => {
                (PrefixSimplifyPlan::BitwiseNotElements, None)
            }
            ExpressionKind::Prefix if inner_prefix_op == Some(OperatorKind::BitwiseNot) => {
                (PrefixSimplifyPlan::UnwrapDoublePrefixMove, None)
            }
            _ => (PrefixSimplifyPlan::KeepPrefix, None),
        },
        _ => (PrefixSimplifyPlan::KeepPrefix, None),
    }
}

/// Formats `PrefixExpression::description(OperatorPrecedence)`.
pub fn format_prefix_description(
    op: OperatorKind,
    parent_precedence: OperatorPrecedence,
    operand_desc: &str,
) -> String {
    let needs_parens = OperatorPrecedence::Prefix >= parent_precedence;
    let op_str = op.tight_operator_name();
    let mut out = String::with_capacity(
        op_str.len() + operand_desc.len() + if needs_parens { 2 } else { 0 },
    );
    if needs_parens {
        out.push('(');
    }
    out.push_str(op_str);
    out.push_str(operand_desc);
    if needs_parens {
        out.push(')');
    }
    out
}

// ============================================================================
// PostfixExpression
// ============================================================================

/// Validates a postfix expression (`++` / `--`).
pub fn validate_postfix_convert(
    op: OperatorKind,
    base_is_array: bool,
    base_component_is_number: bool,
    base_display: &str,
) -> Result<(), String> {
    if base_is_array || !base_component_is_number {
        return Err(format!(
            "'{}' cannot operate on '{}'",
            op.tight_operator_name(),
            base_display
        ));
    }
    Ok(())
}

/// Formats `PostfixExpression::description(OperatorPrecedence)`.
pub fn format_postfix_description(
    op: OperatorKind,
    parent_precedence: OperatorPrecedence,
    operand_desc: &str,
) -> String {
    let needs_parens = OperatorPrecedence::Postfix >= parent_precedence;
    let op_str = op.tight_operator_name();
    let mut out = String::with_capacity(
        op_str.len() + operand_desc.len() + if needs_parens { 2 } else { 0 },
    );
    if needs_parens {
        out.push('(');
    }
    out.push_str(operand_desc);
    out.push_str(op_str);
    if needs_parens {
        out.push(')');
    }
    out
}

// ============================================================================
// TernaryExpression
// ============================================================================

/// Error position selection for ternary expression validation.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TernaryErrorPos {
    ExprPos = 0,
    BranchesRangePos = 1,
}

/// Validation result for `TernaryExpression::Convert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TernaryConvertValidation {
    pub ok: bool,
    pub error_pos: TernaryErrorPos,
    pub error_message: String,
}

/// Validates a ternary expression (`TernaryExpression::Convert`).
#[allow(clippy::too_many_arguments)]
pub fn validate_ternary_convert(
    if_true_component_opaque: bool,
    if_true_is_void: bool,
    if_true_display: &str,
    if_false_display: &str,
    types_determined_and_matched: bool,
    true_type_contains_array: bool,
) -> TernaryConvertValidation {
    if if_true_component_opaque {
        return TernaryConvertValidation {
            ok: false,
            error_pos: TernaryErrorPos::ExprPos,
            error_message: format!(
                "ternary expression of opaque type '{}' is not allowed",
                if_true_display
            ),
        };
    }

    if !types_determined_and_matched {
        let msg = if if_true_is_void {
            String::from("ternary expression of type 'void' is not allowed")
        } else {
            format!(
                "ternary operator result mismatch: '{}', '{}'",
                if_true_display, if_false_display
            )
        };
        return TernaryConvertValidation {
            ok: false,
            error_pos: TernaryErrorPos::BranchesRangePos,
            error_message: msg,
        };
    }

    if true_type_contains_array {
        return TernaryConvertValidation {
            ok: false,
            error_pos: TernaryErrorPos::ExprPos,
            error_message: String::from(
                "ternary operator result may not be an array (or struct containing an array)",
            ),
        };
    }

    TernaryConvertValidation {
        ok: true,
        error_pos: TernaryErrorPos::ExprPos,
        error_message: String::new(),
    }
}

/// Simplification plan for `TernaryExpression::Make`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TernaryMakePlan {
    KeepTernary = 0,
    ReturnIfTrue = 1,
    ReturnIfFalse = 2,
    CommaTestAndIfTrue = 3,
    LogicalAndTestIfTrue = 4,
    LogicalOrTestIfFalse = 5,
    LogicalNotTest = 6,
    ScalarCastTest = 7,
}

/// Computes the exact optimization plan for `TernaryExpression::Make`.
#[allow(clippy::too_many_arguments)]
pub fn plan_ternary_make(
    optimize: bool,
    test_is_bool_literal: bool,
    test_bool_value: bool,
    branches_same_tree: bool,
    test_has_side_effects: bool,
    if_true_is_bool_literal: bool,
    if_true_bool_value: bool,
    if_false_is_bool_literal: bool,
    if_false_bool_value: bool,
    if_true_is_literal: bool,
    if_true_value: f64,
    if_false_is_literal: bool,
    if_false_value: f64,
) -> TernaryMakePlan {
    if test_is_bool_literal {
        return if test_bool_value {
            TernaryMakePlan::ReturnIfTrue
        } else {
            TernaryMakePlan::ReturnIfFalse
        };
    }

    if optimize {
        if branches_same_tree {
            return if !test_has_side_effects {
                TernaryMakePlan::ReturnIfTrue
            } else {
                TernaryMakePlan::CommaTestAndIfTrue
            };
        }
        if if_false_is_bool_literal && !if_false_bool_value {
            return TernaryMakePlan::LogicalAndTestIfTrue;
        }
        if if_true_is_bool_literal && if_true_bool_value {
            return TernaryMakePlan::LogicalOrTestIfFalse;
        }
        if if_true_is_bool_literal
            && !if_true_bool_value
            && if_false_is_bool_literal
            && if_false_bool_value
        {
            return TernaryMakePlan::LogicalNotTest;
        }
        if if_true_is_literal
            && if_true_value == 1.0
            && if_false_is_literal
            && if_false_value == 0.0
        {
            return TernaryMakePlan::ScalarCastTest;
        }
    }

    TernaryMakePlan::KeepTernary
}

/// Formats `TernaryExpression::description(OperatorPrecedence)`.
pub fn format_ternary_description(
    parent_precedence: OperatorPrecedence,
    test_desc: &str,
    if_true_desc: &str,
    if_false_desc: &str,
) -> String {
    let needs_parens = OperatorPrecedence::Ternary >= parent_precedence;
    let mut out = String::with_capacity(
        test_desc.len() + if_true_desc.len() + if_false_desc.len() + 6 + if needs_parens { 2 } else { 0 },
    );
    if needs_parens {
        out.push('(');
    }
    out.push_str(test_desc);
    out.push_str(" ? ");
    out.push_str(if_true_desc);
    out.push_str(" : ");
    out.push_str(if_false_desc);
    if needs_parens {
        out.push(')');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_validation_and_description() {
        let v = validate_binary_convert(
            OperatorKind::Plus,
            false,
            "int",
            "bool",
            false,
            false,
            false,
            false,
            false,
        );
        assert!(!v.ok);
        assert_eq!(v.error_message, "type mismatch: '+' cannot operate on 'int', 'bool'");

        let v2 = validate_binary_convert(
            OperatorKind::Percent,
            true,
            "int",
            "int",
            false,
            false,
            true,
            false,
            false,
        );
        assert!(!v2.ok);
        assert_eq!(v2.error_message, "operator '%' is not allowed");

        let v3 = validate_binary_convert(
            OperatorKind::Comma,
            true,
            "int[2]",
            "int",
            false,
            false,
            false,
            true,
            false,
        );
        assert!(!v3.ok);
        assert_eq!(v3.error_pos, BinaryErrorPos::LeftPos);
        assert_eq!(
            v3.error_message,
            "operator ',' can not operate on arrays (or structs containing arrays)"
        );

        assert_eq!(
            format_binary_description(OperatorKind::Plus, OperatorPrecedence::Multiplicative, "a", "b"),
            "(a + b)"
        );
        assert_eq!(
            format_binary_description(OperatorKind::Star, OperatorPrecedence::Additive, "a", "b"),
            "a * b"
        );
    }

    #[test]
    fn prefix_postfix_validation_and_plans() {
        let v = validate_prefix_convert(
            OperatorKind::BitwiseNot,
            true,
            false,
            true,
            false,
            true,
            "int",
        );
        assert!(!v.ok);
        assert_eq!(v.error_message, "operator '~' is not allowed");

        assert_eq!(
            plan_prefix_simplify(
                OperatorKind::LogicalNot,
                ExpressionKind::Binary,
                false,
                None,
                Some(OperatorKind::LtEq)
            ),
            (
                PrefixSimplifyPlan::InvertBinaryComparison,
                Some(OperatorKind::Gt)
            )
        );
        assert_eq!(bitwise_not_constant_value(0.0), -1.0);
        assert_eq!(negate_constant_value(5.0), -5.0);

        assert_eq!(
            format_prefix_description(OperatorKind::Minus, OperatorPrecedence::Prefix, "x"),
            "(-x)"
        );
        assert_eq!(
            format_postfix_description(OperatorKind::PlusPlus, OperatorPrecedence::Additive, "i"),
            "i++"
        );
    }

    #[test]
    fn ternary_validation_and_simplification() {
        let v = validate_ternary_convert(false, true, "void", "void", false, false);
        assert!(!v.ok);
        assert_eq!(v.error_pos, TernaryErrorPos::BranchesRangePos);
        assert_eq!(v.error_message, "ternary expression of type 'void' is not allowed");

        assert_eq!(
            plan_ternary_make(
                true, false, false, false, false, false, false, false, false, true, 1.0, true, 0.0
            ),
            TernaryMakePlan::ScalarCastTest
        );
        assert_eq!(
            plan_ternary_make(
                true, false, false, false, false, true, false, true, true, true, 0.0, true, 1.0
            ),
            TernaryMakePlan::LogicalNotTest
        );
        assert_eq!(
            format_ternary_description(OperatorPrecedence::Ternary, "c", "a", "b"),
            "(c ? a : b)"
        );
    }
}
