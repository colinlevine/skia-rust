//! ES2 loop unrollability analysis (`SkSLGetLoopUnrollInfo.cpp`).

use crate::types::{ExpressionKind, OperatorKind};

/// Which `Position` to pass to `ErrorReporter::error()` on loop-unroll failure.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoopUnrollErrorPos {
    None = 0,
    InitPosOrLoopPos = 1,
    InitStmtPos = 2,
    CondPosOrLoopPos = 3,
    TestPos = 4,
    NextPosOrLoopPos = 5,
    NextExprPos = 6,
    BodyPos = 7,
    LoopPos = 8,
}

/// Error code returned by `analyze_loop_unroll`, convertible via `loop_unroll_error_message`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LoopUnrollErrorCode {
    None = 0,
    MissingInitDeclaration = 1,
    InvalidInitDeclaration = 2,
    InvalidTypeForLoopIndex = 3,
    MissingLoopIndexInitializer = 4,
    InitMustBeConstExpr = 5,
    MissingCondition = 6,
    InvalidCondition = 7,
    ExpectedLoopIndexLhs = 8,
    InvalidRelationalOperator = 9,
    ConditionMustCompareConst = 10,
    MissingLoopExpression = 11,
    ExpectedLoopIndexInNext = 12,
    NextMustModifyByConst = 13,
    InvalidOperatorInNext = 14,
    InvalidLoopExpression = 15,
    LoopIndexModifiedInBody = 16,
    ExceedsTerminationLimit = 17,
}

impl LoopUnrollErrorCode {
    pub fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::MissingInitDeclaration),
            2 => Some(Self::InvalidInitDeclaration),
            3 => Some(Self::InvalidTypeForLoopIndex),
            4 => Some(Self::MissingLoopIndexInitializer),
            5 => Some(Self::InitMustBeConstExpr),
            6 => Some(Self::MissingCondition),
            7 => Some(Self::InvalidCondition),
            8 => Some(Self::ExpectedLoopIndexLhs),
            9 => Some(Self::InvalidRelationalOperator),
            10 => Some(Self::ConditionMustCompareConst),
            11 => Some(Self::MissingLoopExpression),
            12 => Some(Self::ExpectedLoopIndexInNext),
            13 => Some(Self::NextMustModifyByConst),
            14 => Some(Self::InvalidOperatorInNext),
            15 => Some(Self::InvalidLoopExpression),
            16 => Some(Self::LoopIndexModifiedInBody),
            17 => Some(Self::ExceedsTerminationLimit),
            _ => None,
        }
    }

    pub const fn message(self) -> &'static str {
        match self {
            Self::None => "",
            Self::MissingInitDeclaration => "missing init declaration",
            Self::InvalidInitDeclaration => "invalid init declaration",
            Self::InvalidTypeForLoopIndex => "invalid type for loop index",
            Self::MissingLoopIndexInitializer => "missing loop index initializer",
            Self::InitMustBeConstExpr => "loop index initializer must be a constant expression",
            Self::MissingCondition => "missing condition",
            Self::InvalidCondition => "invalid condition",
            Self::ExpectedLoopIndexLhs => "expected loop index on left hand side of condition",
            Self::InvalidRelationalOperator => "invalid relational operator",
            Self::ConditionMustCompareConst => {
                "loop index must be compared with a constant expression"
            }
            Self::MissingLoopExpression => "missing loop expression",
            Self::ExpectedLoopIndexInNext => "expected loop index in loop expression",
            Self::NextMustModifyByConst => "loop index must be modified by a constant expression",
            Self::InvalidOperatorInNext => "invalid operator in loop expression",
            Self::InvalidLoopExpression => "invalid loop expression",
            Self::LoopIndexModifiedInBody => {
                "loop index must not be modified within body of the loop"
            }
            Self::ExceedsTerminationLimit => "loop must guarantee termination in fewer iterations",
        }
    }
}

/// Inputs extracted from a `ForStatement`'s components for ES2 unroll analysis.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct LoopUnrollInput {
    pub loop_termination_limit: i32,

    // Initializer
    pub has_init: bool,
    pub init_is_var_decl: bool,
    pub init_base_type_is_number: bool,
    pub init_base_type_is_integer: bool,
    pub init_base_type_is_float: bool,
    pub init_has_value: bool,
    pub init_const_ok: bool,
    pub _pad0: u8,
    pub init_array_size: i32,
    pub init_const_value: f64,

    // Condition
    pub has_test: bool,
    pub test_is_binary: bool,
    pub test_left_is_loop_index: bool,
    pub test_op: u8,
    pub test_right_const_ok: bool,
    pub _pad1: [u8; 3],
    pub test_right_const_value: f64,

    // Next expression
    pub has_next: bool,
    pub next_target_is_loop_index: bool,
    pub next_op: u8,
    pub next_right_const_ok: bool,
    pub next_kind: i32,
    pub next_right_const_value: f64,

    // Body / type checks
    pub body_writes_to_index: bool,
    pub index_component_is_float: bool,
    pub _pad2: [u8; 6],
}

/// Output of `analyze_loop_unroll`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LoopUnrollResult {
    pub ok: bool,
    /// `0` = no rewrite; otherwise `OperatorKind::Lt` or `OperatorKind::Gt`.
    /// Note: may be non-zero even when `ok == false` (exceeds termination limit),
    /// matching C++ which rewrites `x != n` before the final termination limit check.
    pub rewrite_neq_op: u8,
    pub _pad0: [u8; 2],
    pub error_pos: i32,
    pub error_code: i32,
    pub count: i32,
    pub start: f64,
    pub delta: f64,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Direction {
    Backwards,
    Forwards,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum LoopType {
    Float,
    Int,
}

/// Exact port of `SkSafeMath` 32-bit signed integer operations.
struct SafeMath {
    ok: bool,
}

impl SafeMath {
    fn new() -> Self {
        Self { ok: true }
    }

    fn fits_i32(v: i64) -> bool {
        v >= (i32::MIN as i64) && v <= (i32::MAX as i64)
    }

    fn add_int(&mut self, a: i32, b: i32) -> i32 {
        let r = (a as i64) + (b as i64);
        if !Self::fits_i32(r) {
            self.ok = false;
        }
        r as i32
    }

    fn sub_int(&mut self, a: i32, b: i32) -> i32 {
        let r = (a as i64) - (b as i64);
        if !Self::fits_i32(r) {
            self.ok = false;
        }
        r as i32
    }

    fn mul_int(&mut self, x: i32, y: i32) -> i32 {
        let r = (x as i64) * (y as i64);
        if !Self::fits_i32(r) {
            self.ok = false;
        }
        r as i32
    }

    fn div_int(&mut self, a: i32, b: i32) -> i32 {
        if b == 0 || (a == i32::MIN && b == -1) {
            self.ok = false;
            return a;
        }
        a / b
    }

    fn mod_int(&mut self, a: i32, b: i32) -> i32 {
        if b == 0 || (a == i32::MIN && b == -1) {
            self.ok = false;
            return a;
        }
        a % b
    }
}

/// Exact port of `sk_double_saturate2int`.
#[inline]
fn double_saturate_to_i32(x: f64) -> i32 {
    if x.is_nan() {
        return i32::MAX;
    }
    let max_f = i32::MAX as f64;
    let min_f = i32::MIN as f64;
    let x = if x < max_f { x } else { max_f };
    let x = if x > min_f { x } else { min_f };
    x as i32
}

#[inline]
fn double_to_i32(x: f64) -> i32 {
    if x.is_finite() && x >= (i64::MIN as f64) && x <= (i64::MAX as f64) {
        (x as i64) as i32
    } else {
        x as i32
    }
}

fn calculate_count_float(start: f64, end: f64, delta: f64, inclusive: bool, limit: i32) -> i32 {
    let iterations = (end - start) / delta;
    let mut count = iterations.ceil();
    if inclusive && (count == iterations) {
        count += 1.0;
    }
    if count > (limit as f64) || !count.is_finite() {
        return limit;
    }
    double_saturate_to_i32(count)
}

fn calculate_count_int(start: i32, end: i32, delta: i32, inclusive: bool, limit: i32) -> i32 {
    if delta == 0 {
        return limit;
    }
    let mut math = SafeMath::new();
    let round_up = if delta > 0 {
        math.sub_int(delta, 1)
    } else {
        math.add_int(delta, 1)
    };
    let width = math.sub_int(end, start);
    let sum = math.add_int(width, round_up);
    let mut iterations = math.div_int(sum, delta);
    if inclusive && math.mod_int(width, delta) == 0 {
        iterations = math.add_int(iterations, 1);
    }
    let prod = math.mul_int(delta, iterations);
    let _ = math.add_int(start, prod);
    if !math.ok || iterations < 0 || iterations > limit {
        return limit;
    }
    iterations
}

fn calculate_count(
    start: f64,
    end: f64,
    delta: f64,
    dir: Direction,
    inclusive: bool,
    loop_type: LoopType,
    limit: i32,
) -> i32 {
    if (dir == Direction::Forwards && start > end) || (dir == Direction::Backwards && start < end) {
        return 0;
    }
    if delta == 0.0
        || (delta > 0.0 && dir == Direction::Backwards)
        || (delta < 0.0 && dir == Direction::Forwards)
    {
        return limit;
    }
    match loop_type {
        LoopType::Int => calculate_count_int(
            double_to_i32(start),
            double_to_i32(end),
            double_to_i32(delta),
            inclusive,
            limit,
        ),
        LoopType::Float => calculate_count_float(start, end, delta, inclusive, limit),
    }
}

fn calculate_count_neq_int(start: i32, end: i32, delta: i32, limit: i32) -> i32 {
    if delta == 0 {
        return limit;
    }
    let mut math = SafeMath::new();
    let diff = math.sub_int(end, start);
    let iterations = math.div_int(diff, delta);
    let prod = math.mul_int(delta, iterations);
    let last_value = math.add_int(start, prod);
    if !math.ok || last_value != end || iterations < 0 || iterations > limit {
        return limit;
    }
    iterations
}

fn calculate_count_neq_float(start: f64, end: f64, delta: f64, limit: i32) -> i32 {
    if delta == 0.0 {
        return limit;
    }
    let iterations = (end - start) / delta;
    let count = iterations.ceil();
    if count < 0.0 || count != iterations || !iterations.is_finite() {
        return limit;
    }
    double_saturate_to_i32(count)
}

fn calculate_count_neq(start: f64, end: f64, delta: f64, loop_type: LoopType, limit: i32) -> i32 {
    match loop_type {
        LoopType::Int => calculate_count_neq_int(
            double_to_i32(start),
            double_to_i32(end),
            double_to_i32(delta),
            limit,
        ),
        LoopType::Float => calculate_count_neq_float(start, end, delta, limit),
    }
}

fn err_result(
    pos: LoopUnrollErrorPos,
    code: LoopUnrollErrorCode,
    rewrite_neq_op: u8,
) -> LoopUnrollResult {
    LoopUnrollResult {
        ok: false,
        rewrite_neq_op,
        _pad0: [0; 2],
        error_pos: pos as i32,
        error_code: code as i32,
        count: 0,
        start: 0.0,
        delta: 0.0,
    }
}

/// Exact port of `SkSL::Analysis::GetLoopUnrollInfo`.
pub fn analyze_loop_unroll(input: &LoopUnrollInput) -> LoopUnrollResult {
    let limit = input.loop_termination_limit;

    // 1. init_declaration: type_specifier identifier = constant_expression
    if !input.has_init {
        return err_result(
            LoopUnrollErrorPos::InitPosOrLoopPos,
            LoopUnrollErrorCode::MissingInitDeclaration,
            0,
        );
    }
    if !input.init_is_var_decl {
        return err_result(
            LoopUnrollErrorPos::InitStmtPos,
            LoopUnrollErrorCode::InvalidInitDeclaration,
            0,
        );
    }
    if !input.init_base_type_is_number || input.init_array_size != 0 {
        return err_result(
            LoopUnrollErrorPos::InitStmtPos,
            LoopUnrollErrorCode::InvalidTypeForLoopIndex,
            0,
        );
    }
    if !input.init_has_value {
        return err_result(
            LoopUnrollErrorPos::InitStmtPos,
            LoopUnrollErrorCode::MissingLoopIndexInitializer,
            0,
        );
    }
    if !input.init_const_ok {
        return err_result(
            LoopUnrollErrorPos::InitStmtPos,
            LoopUnrollErrorCode::InitMustBeConstExpr,
            0,
        );
    }
    let start = input.init_const_value;

    // 2. condition: loop_index relational_operator constant_expression
    if !input.has_test {
        return err_result(
            LoopUnrollErrorPos::CondPosOrLoopPos,
            LoopUnrollErrorCode::MissingCondition,
            0,
        );
    }
    if !input.test_is_binary {
        return err_result(
            LoopUnrollErrorPos::TestPos,
            LoopUnrollErrorCode::InvalidCondition,
            0,
        );
    }
    if !input.test_left_is_loop_index {
        return err_result(
            LoopUnrollErrorPos::TestPos,
            LoopUnrollErrorCode::ExpectedLoopIndexLhs,
            0,
        );
    }
    let test_op = match OperatorKind::from_raw(input.test_op) {
        Some(
            op @ (OperatorKind::Gt
            | OperatorKind::GtEq
            | OperatorKind::Lt
            | OperatorKind::LtEq
            | OperatorKind::EqEq
            | OperatorKind::Neq),
        ) => op,
        _ => {
            return err_result(
                LoopUnrollErrorPos::TestPos,
                LoopUnrollErrorCode::InvalidRelationalOperator,
                0,
            );
        }
    };
    if !input.test_right_const_ok {
        return err_result(
            LoopUnrollErrorPos::TestPos,
            LoopUnrollErrorCode::ConditionMustCompareConst,
            0,
        );
    }
    let loop_end = input.test_right_const_value;

    // 3. next expression: loop_index++, loop_index--, ++loop_index, --loop_index,
    //    loop_index += const, loop_index -= const
    if !input.has_next {
        return err_result(
            LoopUnrollErrorPos::NextPosOrLoopPos,
            LoopUnrollErrorCode::MissingLoopExpression,
            0,
        );
    }
    let delta: f64;
    match ExpressionKind::from_raw(input.next_kind) {
        Some(ExpressionKind::Binary) => {
            if !input.next_target_is_loop_index {
                return err_result(
                    LoopUnrollErrorPos::NextExprPos,
                    LoopUnrollErrorCode::ExpectedLoopIndexInNext,
                    0,
                );
            }
            if !input.next_right_const_ok {
                return err_result(
                    LoopUnrollErrorPos::NextExprPos,
                    LoopUnrollErrorCode::NextMustModifyByConst,
                    0,
                );
            }
            match OperatorKind::from_raw(input.next_op) {
                Some(OperatorKind::PlusEq) => delta = input.next_right_const_value,
                Some(OperatorKind::MinusEq) => delta = -input.next_right_const_value,
                _ => {
                    return err_result(
                        LoopUnrollErrorPos::NextExprPos,
                        LoopUnrollErrorCode::InvalidOperatorInNext,
                        0,
                    );
                }
            }
        }
        Some(ExpressionKind::Prefix | ExpressionKind::Postfix) => {
            if !input.next_target_is_loop_index {
                return err_result(
                    LoopUnrollErrorPos::NextExprPos,
                    LoopUnrollErrorCode::ExpectedLoopIndexInNext,
                    0,
                );
            }
            match OperatorKind::from_raw(input.next_op) {
                Some(OperatorKind::PlusPlus) => delta = 1.0,
                Some(OperatorKind::MinusMinus) => delta = -1.0,
                _ => {
                    return err_result(
                        LoopUnrollErrorPos::NextExprPos,
                        LoopUnrollErrorCode::InvalidOperatorInNext,
                        0,
                    );
                }
            }
        }
        _ => {
            return err_result(
                LoopUnrollErrorPos::NextExprPos,
                LoopUnrollErrorCode::InvalidLoopExpression,
                0,
            );
        }
    }

    // 4. Body must not modify loop index
    if input.body_writes_to_index {
        return err_result(
            LoopUnrollErrorPos::BodyPos,
            LoopUnrollErrorCode::LoopIndexModifiedInBody,
            0,
        );
    }

    // 5. Compute iteration count
    let loop_type = if input.init_base_type_is_integer {
        LoopType::Int
    } else {
        LoopType::Float
    };

    let mut rewrite_neq_op: u8 = 0;
    let count = match test_op {
        OperatorKind::Lt => {
            calculate_count(start, loop_end, delta, Direction::Forwards, false, loop_type, limit)
        }
        OperatorKind::Gt => {
            calculate_count(start, loop_end, delta, Direction::Backwards, false, loop_type, limit)
        }
        OperatorKind::LtEq => {
            calculate_count(start, loop_end, delta, Direction::Forwards, true, loop_type, limit)
        }
        OperatorKind::GtEq => {
            calculate_count(start, loop_end, delta, Direction::Backwards, true, loop_type, limit)
        }
        OperatorKind::Neq => {
            let c = calculate_count_neq(start, loop_end, delta, loop_type, limit);
            if input.index_component_is_float {
                rewrite_neq_op = if delta > 0.0 {
                    OperatorKind::Lt as u8
                } else {
                    OperatorKind::Gt as u8
                };
            }
            c
        }
        OperatorKind::EqEq => {
            if start == loop_end {
                if delta != 0.0 {
                    1
                } else {
                    limit
                }
            } else {
                0
            }
        }
        _ => unreachable!(),
    };

    if count >= limit {
        return err_result(
            LoopUnrollErrorPos::LoopPos,
            LoopUnrollErrorCode::ExceedsTerminationLimit,
            rewrite_neq_op,
        );
    }

    LoopUnrollResult {
        ok: true,
        rewrite_neq_op,
        _pad0: [0; 2],
        error_pos: LoopUnrollErrorPos::None as i32,
        error_code: LoopUnrollErrorCode::None as i32,
        count,
        start,
        delta,
    }
}
