//! Complete SkSL constant-folding engine (`SkSLConstantFolder.cpp`) in safe Rust.
//!
//! Handles scalar/vector/matrix arithmetic, 32-bit/64-bit integer overflow and shift-range
//! checks, division-by-zero checks, matrix-matrix/matrix-vector/vector-matrix multiplication,
//! algebraic identities, short-circuit boolean simplifications, reciprocal strength reduction,
//! and matrix-by-scalar division rewrites — matching Skia's C++ behavior byte-for-byte.

use crate::types::{ComparisonResult, NumberKind, OperatorKind, TypeKind};

const FLT_MAX_F64: f64 = f32::MAX as f64;

/// A single compile-time slot value (`std::optional<double>`).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotValue {
    pub value: f64,
    pub has_value: bool,
    pub pad: [u8; 7],
}

impl SlotValue {
    pub const NONE: Self = Self {
        value: 0.0,
        has_value: false,
        pad: [0; 7],
    };

    pub fn some(value: f64) -> Self {
        Self {
            value,
            has_value: true,
            pad: [0; 7],
        }
    }

    pub fn as_option(self) -> Option<f64> {
        if self.has_value {
            Some(self.value)
        } else {
            None
        }
    }
}

/// Operand metadata extracted from a C++ `SkSL::Expression` for constant folding.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct FoldOperand {
    pub comp_min: f64,
    pub comp_max: f64,
    pub int_val: i64,
    pub float_val: f32,
    pub columns: i32,
    pub rows: i32,
    pub slot_count: i32,
    pub type_kind: i8,
    pub comp_number_kind: i8,
    pub is_bool_literal: bool,
    pub bool_val: bool,
    pub is_int_literal: bool,
    pub is_float_literal: bool,
    pub is_compile_time_constant: bool,
    pub has_side_effects: bool,
}

impl FoldOperand {
    pub fn type_kind_enum(&self) -> TypeKind {
        TypeKind::from_i8(self.type_kind).unwrap_or(TypeKind::Other)
    }

    pub fn comp_number_kind_enum(&self) -> NumberKind {
        NumberKind::from_i8(self.comp_number_kind).unwrap_or(NumberKind::Nonnumeric)
    }
}

/// Full input bundle to `ConstantFolder::Simplify`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ConstantFoldInput {
    pub left: FoldOperand,
    pub right: FoldOperand,
    pub result_min: f64,
    pub result_max: f64,
    pub compare_constant: i32,
    pub op: u8,
    pub result_type_kind: i8,
    pub result_is_number: bool,
    pub is_same_expr_tree: bool,
    pub types_match: bool,
    pub left_comp_matches_right: bool,
    pub right_comp_matches_left: bool,
    pub left_matches_result: bool,
    pub right_matches_result: bool,
    pub optimize: bool,
    pub pad: [u8; 2],
}

/// Discriminant of the action the C++ bridge should take after `simplify()`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldAction {
    NoChange = 0,
    Error = 1,
    CloneLeft = 2,
    CloneRight = 3,
    BoolLiteral = 4,
    NumericLiteral = 5,
    CompoundMatrixMul = 6,
    CompoundLeftType = 7,
    CompoundRightType = 8,
    CastLeft = 9,
    CastRight = 10,
    CastLeftUpdateRead = 11,
    ZeroResult = 12,
    NegateLeft = 13,
    NegateRight = 14,
    MulLeftByReciprocal = 15,
    MatrixDivByScalar = 16,
}

/// Specific constant-folding diagnostic error.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldError {
    None = 0,
    DivisionByZero = 1,
    ArithmeticOverflow = 2,
    ShiftOutOfRange = 3,
}

impl FoldError {
    pub fn message(self) -> &'static str {
        match self {
            Self::None => "",
            Self::DivisionByZero => "division by zero",
            Self::ArithmeticOverflow => "arithmetic overflow",
            Self::ShiftOutOfRange => "shift value out of range",
        }
    }
}

/// Output of `simplify()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstantFoldResult {
    pub values: [f64; 16],
    pub action: i32,
    pub error: i32,
    pub out_columns: i32,
    pub out_rows: i32,
    pub value_count: i32,
    pub bool_value: bool,
    pub is_assignment: bool,
    pub pad: [u8; 2],
}

impl ConstantFoldResult {
    pub const NO_CHANGE: Self = Self {
        values: [0.0; 16],
        action: FoldAction::NoChange as i32,
        error: FoldError::None as i32,
        out_columns: 0,
        out_rows: 0,
        value_count: 0,
        bool_value: false,
        is_assignment: false,
        pad: [0; 2],
    };

    fn with_action(action: FoldAction) -> Self {
        Self {
            action: action as i32,
            ..Self::NO_CHANGE
        }
    }

    fn error(err: FoldError) -> Self {
        Self {
            action: FoldAction::Error as i32,
            error: err as i32,
            ..Self::NO_CHANGE
        }
    }

    fn bool_lit(v: bool) -> Self {
        Self {
            action: FoldAction::BoolLiteral as i32,
            bool_value: v,
            ..Self::NO_CHANGE
        }
    }

    fn num_lit(v: f64) -> Self {
        let mut r = Self::with_action(FoldAction::NumericLiteral);
        r.values[0] = v;
        r.value_count = 1;
        r
    }

    pub fn action_enum(&self) -> FoldAction {
        match self.action {
            1 => FoldAction::Error,
            2 => FoldAction::CloneLeft,
            3 => FoldAction::CloneRight,
            4 => FoldAction::BoolLiteral,
            5 => FoldAction::NumericLiteral,
            6 => FoldAction::CompoundMatrixMul,
            7 => FoldAction::CompoundLeftType,
            8 => FoldAction::CompoundRightType,
            9 => FoldAction::CastLeft,
            10 => FoldAction::CastRight,
            11 => FoldAction::CastLeftUpdateRead,
            12 => FoldAction::ZeroResult,
            13 => FoldAction::NegateLeft,
            14 => FoldAction::NegateRight,
            15 => FoldAction::MulLeftByReciprocal,
            16 => FoldAction::MatrixDivByScalar,
            _ => FoldAction::NoChange,
        }
    }

    pub fn error_enum(&self) -> FoldError {
        match self.error {
            1 => FoldError::DivisionByZero,
            2 => FoldError::ArithmeticOverflow,
            3 => FoldError::ShiftOutOfRange,
            _ => FoldError::None,
        }
    }
}

/// Returns true if every slot in `slots` has a constant value equal to `value`.
/// Mirrors `ConstantFolder::IsConstantSplat`.
pub fn is_constant_splat(slots: &[SlotValue], value: f64) -> bool {
    for s in slots {
        match s.as_option() {
            Some(v) if v == value => {}
            _ => return false,
        }
    }
    true
}

/// Returns true if any slot in `slots` has a constant value equal to `0.0`.
/// Mirrors `contains_constant_zero`.
pub fn contains_constant_zero(slots: &[SlotValue]) -> bool {
    slots.iter().any(|s| s.as_option() == Some(0.0))
}

/// Returns true if `slots` represents a square diagonal matrix whose diagonal equals `value`
/// and off-diagonal entries equal `0.0`.
/// Mirrors `is_constant_diagonal`.
pub fn is_constant_diagonal(columns: i32, rows: i32, slots: &[SlotValue], value: f64) -> bool {
    if columns != rows || columns <= 0 {
        return false;
    }
    let cols = columns as usize;
    let rows_u = rows as usize;
    if slots.len() < cols * rows_u {
        return false;
    }
    let mut slot_idx = 0usize;
    for c in 0..cols {
        for r in 0..rows_u {
            let expectation = if c == r { value } else { 0.0 };
            match slots[slot_idx].as_option() {
                Some(v) if v == expectation => {}
                _ => return false,
            }
            slot_idx += 1;
        }
    }
    true
}

/// Returns true if the expression is a scalar, vector, or diagonal matrix containing `value`.
fn is_constant_value(op: &FoldOperand, slots: &[SlotValue], value: f64) -> bool {
    if op.type_kind_enum().is_matrix() {
        is_constant_diagonal(op.columns, op.rows, slots, value)
    } else {
        is_constant_splat(slots, value)
    }
}

fn can_cast_to_result(
    expr: &FoldOperand,
    result_kind: TypeKind,
    expr_matches_result: bool,
) -> bool {
    if expr.type_kind_enum().is_scalar() && (result_kind.is_matrix() || result_kind.is_vector()) {
        return true;
    }
    expr_matches_result
}

fn eliminate_no_op_boolean(
    op: OperatorKind,
    const_val: bool,
    keep_action: FoldAction,
) -> ConstantFoldResult {
    if (op == OperatorKind::LogicalAnd && const_val)
        || (op == OperatorKind::LogicalOr && !const_val)
        || (op == OperatorKind::LogicalXor && !const_val)
        || (op == OperatorKind::EqEq && const_val)
        || (op == OperatorKind::Neq && !const_val)
    {
        return ConstantFoldResult::with_action(keep_action);
    }
    ConstantFoldResult::NO_CHANGE
}

fn short_circuit_boolean(
    op: OperatorKind,
    const_val: bool,
    const_side: FoldAction,
    other_side: FoldAction,
) -> ConstantFoldResult {
    if (op == OperatorKind::LogicalAnd && !const_val)
        || (op == OperatorKind::LogicalOr && const_val)
    {
        return ConstantFoldResult::with_action(const_side);
    }
    eliminate_no_op_boolean(op, const_val, other_side)
}

fn simplify_constant_equality(op: OperatorKind, cmp: ComparisonResult) -> ConstantFoldResult {
    if op == OperatorKind::EqEq || op == OperatorKind::Neq {
        let mut equality = op == OperatorKind::EqEq;
        match cmp {
            ComparisonResult::NotEqual => {
                equality = !equality;
                return ConstantFoldResult::bool_lit(equality);
            }
            ComparisonResult::Equal => {
                return ConstantFoldResult::bool_lit(equality);
            }
            ComparisonResult::Unknown => {}
        }
    }
    ConstantFoldResult::NO_CHANGE
}

fn fold_expression(
    result: f64,
    result_is_number: bool,
    result_min: f64,
    result_max: f64,
) -> ConstantFoldResult {
    if result_is_number && !(result >= result_min && result <= result_max) {
        return ConstantFoldResult::NO_CHANGE;
    }
    ConstantFoldResult::num_lit(result)
}

fn simplify_matrix_multiplication(
    left_slots: &[SlotValue],
    right_slots: &[SlotValue],
    left_columns: i32,
    left_rows: i32,
    right_columns: i32,
    right_rows: i32,
) -> ConstantFoldResult {
    if left_columns != right_rows
        || left_columns <= 0
        || left_rows <= 0
        || right_columns <= 0
        || left_columns > 4
        || left_rows > 4
        || right_columns > 4
    {
        return ConstantFoldResult::NO_CHANGE;
    }

    let lc = left_columns as usize;
    let lr = left_rows as usize;
    let rc = right_columns as usize;
    let rr = right_rows as usize;

    if left_slots.len() < lc * lr || right_slots.len() < rc * rr {
        return ConstantFoldResult::NO_CHANGE;
    }

    let mut left_vals = [[0.0_f64; 4]; 4];
    for c in 0..lc {
        for r in 0..lr {
            match left_slots[c * lr + r].as_option() {
                Some(v) => left_vals[c][r] = v,
                None => return ConstantFoldResult::NO_CHANGE,
            }
        }
    }

    let mut right_vals = [[0.0_f64; 4]; 4];
    for c in 0..rc {
        for r in 0..rr {
            match right_slots[c * rr + r].as_option() {
                Some(v) => right_vals[c][r] = v,
                None => return ConstantFoldResult::NO_CHANGE,
            }
        }
    }

    let mut out_columns = right_columns;
    let mut out_rows = left_rows;

    let mut res = ConstantFoldResult::with_action(FoldAction::CompoundMatrixMul);
    let mut arg_index = 0usize;
    for c in 0..(out_columns as usize) {
        for r in 0..(out_rows as usize) {
            let mut val = 0.0_f64;
            for dot_idx in 0..lc {
                val += left_vals[dot_idx][r] * right_vals[c][dot_idx];
            }
            if val >= -FLT_MAX_F64 && val <= FLT_MAX_F64 {
                res.values[arg_index] = val;
                arg_index += 1;
            } else {
                return ConstantFoldResult::NO_CHANGE;
            }
        }
    }

    if out_columns == 1 {
        std::mem::swap(&mut out_columns, &mut out_rows);
    }

    res.out_columns = out_columns;
    res.out_rows = out_rows;
    res.value_count = arg_index as i32;
    res
}

fn simplify_componentwise(
    op: OperatorKind,
    cmp: ComparisonResult,
    num_slots: usize,
    comp_min: f64,
    comp_max: f64,
    left_vals: &[f64],
    right_vals: &[f64],
    result_action: FoldAction,
) -> ConstantFoldResult {
    let eq_res = simplify_constant_equality(op, cmp);
    if eq_res.action_enum() != FoldAction::NoChange {
        return eq_res;
    }

    if num_slots == 0 || num_slots > 16 || left_vals.len() < num_slots || right_vals.len() < num_slots
    {
        return ConstantFoldResult::NO_CHANGE;
    }

    let mut res = ConstantFoldResult::with_action(result_action);
    for i in 0..num_slots {
        let a = left_vals[i];
        let b = right_vals[i];
        let value = match op {
            OperatorKind::Plus => a + b,
            OperatorKind::Minus => a - b,
            OperatorKind::Star => a * b,
            OperatorKind::Slash => a / b,
            _ => return ConstantFoldResult::NO_CHANGE,
        };
        if value < comp_min || value > comp_max {
            return ConstantFoldResult::NO_CHANGE;
        }
        res.values[i] = value;
    }
    res.value_count = num_slots as i32;
    res
}

fn extract_constant_array(slots: &[SlotValue], count: usize) -> Option<[f64; 16]> {
    if count > 16 || slots.len() < count {
        return None;
    }
    let mut out = [0.0_f64; 16];
    for i in 0..count {
        out[i] = slots[i].as_option()?;
    }
    Some(out)
}

fn make_reciprocal_result(
    right: &FoldOperand,
    right_slots: &[SlotValue],
    is_assignment: bool,
) -> ConstantFoldResult {
    if right.type_kind_enum().is_matrix() || !right.comp_number_kind_enum().is_float() {
        return ConstantFoldResult::NO_CHANGE;
    }
    let nslots = right.slot_count;
    if nslots <= 0 || nslots > 4 || right_slots.len() < nslots as usize {
        return ConstantFoldResult::NO_CHANGE;
    }
    let mut res = ConstantFoldResult::with_action(FoldAction::MulLeftByReciprocal);
    res.is_assignment = is_assignment;
    res.value_count = nslots;
    for i in 0..(nslots as usize) {
        let v = match right_slots[i].as_option() {
            Some(v) => v,
            None => return ConstantFoldResult::NO_CHANGE,
        };
        let recip = 1.0_f64 / v;
        if recip >= -FLT_MAX_F64 && recip <= FLT_MAX_F64 && recip != 0.0 {
            res.values[i] = recip;
        } else {
            return ConstantFoldResult::NO_CHANGE;
        }
    }
    res
}

fn fold_two_constants(
    input: &ConstantFoldInput,
    op: OperatorKind,
    left_slots: &[SlotValue],
    right_slots: &[SlotValue],
) -> ConstantFoldResult {
    let left = &input.left;
    let right = &input.right;
    let left_kind = left.type_kind_enum();
    let right_kind = right.type_kind_enum();

    // Pairs of integer literals.
    if left.is_int_literal && right.is_int_literal {
        let l = left.int_val;
        let r = right.int_val;
        let val: f64 = match op {
            OperatorKind::Plus => (l as u64).wrapping_add(r as u64) as i64 as f64,
            OperatorKind::Minus => (l as u64).wrapping_sub(r as u64) as i64 as f64,
            OperatorKind::Star => (l as u64).wrapping_mul(r as u64) as i64 as f64,
            OperatorKind::Slash => {
                if l == i64::MIN && r == -1 {
                    return ConstantFoldResult::error(FoldError::ArithmeticOverflow);
                }
                (l / r) as f64
            }
            OperatorKind::Percent => {
                if l == i64::MIN && r == -1 {
                    return ConstantFoldResult::error(FoldError::ArithmeticOverflow);
                }
                (l % r) as f64
            }
            OperatorKind::BitwiseAnd => (l & r) as f64,
            OperatorKind::BitwiseOr => (l | r) as f64,
            OperatorKind::BitwiseXor => (l ^ r) as f64,
            OperatorKind::EqEq => if l == r { 1.0 } else { 0.0 },
            OperatorKind::Neq => if l != r { 1.0 } else { 0.0 },
            OperatorKind::Gt => if l > r { 1.0 } else { 0.0 },
            OperatorKind::GtEq => if l >= r { 1.0 } else { 0.0 },
            OperatorKind::Lt => if l < r { 1.0 } else { 0.0 },
            OperatorKind::LtEq => if l <= r { 1.0 } else { 0.0 },
            OperatorKind::Shl => {
                if (0..=31).contains(&r) {
                    ((l as u64).wrapping_shl(r as u32) as i64) as f64
                } else {
                    return ConstantFoldResult::error(FoldError::ShiftOutOfRange);
                }
            }
            OperatorKind::Shr => {
                if (0..=31).contains(&r) {
                    (l >> (r as u32)) as f64
                } else {
                    return ConstantFoldResult::error(FoldError::ShiftOutOfRange);
                }
            }
            _ => return ConstantFoldResult::NO_CHANGE,
        };
        return fold_expression(val, input.result_is_number, input.result_min, input.result_max);
    }

    // Pairs of floating-point literals (evaluated in f32 to match `SKSL_FLOAT`).
    if left.is_float_literal && right.is_float_literal {
        let l = left.float_val;
        let r = right.float_val;
        let val: f64 = match op {
            OperatorKind::Plus => (l + r) as f64,
            OperatorKind::Minus => (l - r) as f64,
            OperatorKind::Star => (l * r) as f64,
            OperatorKind::Slash => (l / r) as f64,
            OperatorKind::EqEq => if l == r { 1.0 } else { 0.0 },
            OperatorKind::Neq => if l != r { 1.0 } else { 0.0 },
            OperatorKind::Gt => if l > r { 1.0 } else { 0.0 },
            OperatorKind::GtEq => if l >= r { 1.0 } else { 0.0 },
            OperatorKind::Lt => if l < r { 1.0 } else { 0.0 },
            OperatorKind::LtEq => if l <= r { 1.0 } else { 0.0 },
            _ => return ConstantFoldResult::NO_CHANGE,
        };
        return fold_expression(val, input.result_is_number, input.result_min, input.result_max);
    }

    // Matrix multiplication.
    if op == OperatorKind::Star {
        if left_kind.is_matrix() && right_kind.is_matrix() {
            return simplify_matrix_multiplication(
                left_slots,
                right_slots,
                left.columns,
                left.rows,
                right.columns,
                right.rows,
            );
        }
        if left_kind.is_vector() && right_kind.is_matrix() {
            return simplify_matrix_multiplication(
                left_slots,
                right_slots,
                left.columns,
                1,
                right.columns,
                right.rows,
            );
        }
        if left_kind.is_matrix() && right_kind.is_vector() {
            return simplify_matrix_multiplication(
                left_slots,
                right_slots,
                left.columns,
                left.rows,
                1,
                right.columns,
            );
        }
    }

    let cmp = ComparisonResult::from_i32(input.compare_constant);

    // Componentwise on matching vectors/matrices.
    if left_kind.is_vec_or_mat() && input.types_match {
        let eq_res = simplify_constant_equality(op, cmp);
        if eq_res.action_enum() != FoldAction::NoChange {
            return eq_res;
        }
        let n = left.slot_count.max(0) as usize;
        if let (Some(lv), Some(rv)) = (
            extract_constant_array(left_slots, n),
            extract_constant_array(right_slots, n),
        ) {
            return simplify_componentwise(
                op,
                ComparisonResult::Unknown,
                n,
                left.comp_min,
                left.comp_max,
                &lv[..n],
                &rv[..n],
                FoldAction::CompoundLeftType,
            );
        }
        return ConstantFoldResult::NO_CHANGE;
    }

    // Vector/matrix op scalar (e.g., half4(2) + 2).
    if right_kind.is_scalar() && left_kind.is_vec_or_mat() && input.left_comp_matches_right {
        let n = left.slot_count.max(0) as usize;
        if let (Some(lv), Some(scalar)) = (
            extract_constant_array(left_slots, n),
            right_slots.first().and_then(|s| s.as_option()),
        ) {
            let rv = [scalar; 16];
            let splat_cmp = if op == OperatorKind::EqEq || op == OperatorKind::Neq {
                if lv[..n].iter().all(|&x| x == scalar) {
                    ComparisonResult::Equal
                } else {
                    ComparisonResult::NotEqual
                }
            } else {
                ComparisonResult::Unknown
            };
            return simplify_componentwise(
                op,
                splat_cmp,
                n,
                left.comp_min,
                left.comp_max,
                &lv[..n],
                &rv[..n],
                FoldAction::CompoundLeftType,
            );
        }
        return ConstantFoldResult::NO_CHANGE;
    }

    // Scalar op vector/matrix (e.g., 2 + half4(2)).
    if left_kind.is_scalar() && right_kind.is_vec_or_mat() && input.right_comp_matches_left {
        let n = right.slot_count.max(0) as usize;
        if let (Some(scalar), Some(rv)) = (
            left_slots.first().and_then(|s| s.as_option()),
            extract_constant_array(right_slots, n),
        ) {
            let lv = [scalar; 16];
            let splat_cmp = if op == OperatorKind::EqEq || op == OperatorKind::Neq {
                if rv[..n].iter().all(|&x| x == scalar) {
                    ComparisonResult::Equal
                } else {
                    ComparisonResult::NotEqual
                }
            } else {
                ComparisonResult::Unknown
            };
            return simplify_componentwise(
                op,
                splat_cmp,
                n,
                right.comp_min,
                right.comp_max,
                &lv[..n],
                &rv[..n],
                FoldAction::CompoundRightType,
            );
        }
        return ConstantFoldResult::NO_CHANGE;
    }

    // Pairs of matrices, arrays, or structs equality.
    if (left_kind.is_matrix() && right_kind.is_matrix())
        || (left_kind.is_array() && right_kind.is_array())
        || (left_kind.is_struct() && right_kind.is_struct())
    {
        return simplify_constant_equality(op, cmp);
    }

    ConstantFoldResult::NO_CHANGE
}

fn simplify_arithmetic(
    input: &ConstantFoldInput,
    op: OperatorKind,
    left_slots: &[SlotValue],
    right_slots: &[SlotValue],
) -> ConstantFoldResult {
    let left = &input.left;
    let right = &input.right;
    let left_kind = left.type_kind_enum();
    let right_kind = right.type_kind_enum();
    let result_kind = TypeKind::from_i8(input.result_type_kind).unwrap_or(TypeKind::Other);

    let is_scalar_op_matrix = left_kind.is_scalar() && right_kind.is_matrix();
    let is_matrix_op_scalar = right_kind.is_scalar() && left_kind.is_matrix();

    let can_cast_left = can_cast_to_result(left, result_kind, input.left_matches_result);
    let can_cast_right = can_cast_to_result(right, result_kind, input.right_matches_result);

    match op {
        OperatorKind::Plus => {
            if !is_scalar_op_matrix && is_constant_splat(right_slots, 0.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeft);
            }
            if !is_matrix_op_scalar && is_constant_splat(left_slots, 0.0) && can_cast_right {
                return ConstantFoldResult::with_action(FoldAction::CastRight);
            }
        }
        OperatorKind::Star => {
            if is_constant_value(right, right_slots, 1.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeft);
            }
            if is_constant_value(left, left_slots, 1.0) && can_cast_right {
                return ConstantFoldResult::with_action(FoldAction::CastRight);
            }
            if is_constant_value(right, right_slots, 0.0) && !left.has_side_effects {
                return ConstantFoldResult::with_action(FoldAction::ZeroResult);
            }
            if is_constant_value(left, left_slots, 0.0) && !right.has_side_effects {
                return ConstantFoldResult::with_action(FoldAction::ZeroResult);
            }
            if is_constant_value(right, right_slots, -1.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::NegateLeft);
            }
            if is_constant_value(left, left_slots, -1.0) && can_cast_right {
                return ConstantFoldResult::with_action(FoldAction::NegateRight);
            }
        }
        OperatorKind::Minus => {
            if !is_scalar_op_matrix && is_constant_splat(right_slots, 0.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeft);
            }
            if !is_matrix_op_scalar && is_constant_splat(left_slots, 0.0) && can_cast_right {
                return ConstantFoldResult::with_action(FoldAction::NegateRight);
            }
        }
        OperatorKind::Slash => {
            if !is_scalar_op_matrix && is_constant_splat(right_slots, 1.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeft);
            }
            if !left_kind.is_matrix() {
                let recip = make_reciprocal_result(right, right_slots, false);
                if recip.action_enum() != FoldAction::NoChange {
                    return recip;
                }
            }
        }
        OperatorKind::PlusEq | OperatorKind::MinusEq => {
            if is_constant_splat(right_slots, 0.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeftUpdateRead);
            }
        }
        OperatorKind::StarEq => {
            if is_constant_value(right, right_slots, 1.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeftUpdateRead);
            }
        }
        OperatorKind::SlashEq => {
            if is_constant_splat(right_slots, 1.0) && can_cast_left {
                return ConstantFoldResult::with_action(FoldAction::CastLeftUpdateRead);
            }
            let recip = make_reciprocal_result(right, right_slots, true);
            if recip.action_enum() != FoldAction::NoChange {
                return recip;
            }
        }
        _ => {}
    }

    ConstantFoldResult::NO_CHANGE
}

fn simplify_matrix_division(
    left: &FoldOperand,
    op: OperatorKind,
    right: &FoldOperand,
) -> ConstantFoldResult {
    match op {
        OperatorKind::Slash | OperatorKind::SlashEq => {
            if left.type_kind_enum().is_matrix() && right.type_kind_enum().is_scalar() {
                let mut res = ConstantFoldResult::with_action(FoldAction::MatrixDivByScalar);
                res.is_assignment = op.is_assignment();
                return res;
            }
        }
        _ => {}
    }
    ConstantFoldResult::NO_CHANGE
}

/// Complete port of `ConstantFolder::Simplify`.
pub fn simplify(
    input: &ConstantFoldInput,
    left_slots: &[SlotValue],
    right_slots: &[SlotValue],
) -> ConstantFoldResult {
    let op = match OperatorKind::from_u8(input.op) {
        Some(op) => op,
        None => return ConstantFoldResult::NO_CHANGE,
    };

    // Self-assignment `var = var` -> `var`.
    if op == OperatorKind::Eq && input.is_same_expr_tree {
        return ConstantFoldResult::with_action(FoldAction::CloneRight);
    }

    // Both sides are constant Boolean literals.
    if input.left.is_bool_literal && input.right.is_bool_literal {
        let l = input.left.bool_val;
        let r = input.right.bool_val;
        let result = match op {
            OperatorKind::LogicalAnd => l && r,
            OperatorKind::LogicalOr => l || r,
            OperatorKind::LogicalXor => l ^ r,
            OperatorKind::EqEq => l == r,
            OperatorKind::Neq => l != r,
            _ => return ConstantFoldResult::NO_CHANGE,
        };
        return ConstantFoldResult::bool_lit(result);
    }

    // Left side is a Boolean literal -> short-circuit / no-op.
    if input.left.is_bool_literal {
        return short_circuit_boolean(
            op,
            input.left.bool_val,
            FoldAction::CloneLeft,
            FoldAction::CloneRight,
        );
    }

    // Right side is a Boolean literal.
    if input.right.is_bool_literal {
        if !input.left.has_side_effects {
            return short_circuit_boolean(
                op,
                input.right.bool_val,
                FoldAction::CloneRight,
                FoldAction::CloneLeft,
            );
        }
        return eliminate_no_op_boolean(op, input.right.bool_val, FoldAction::CloneLeft);
    }

    // Self-comparison `x == x` -> `true`, `x != x` -> `false`.
    if op == OperatorKind::EqEq && input.is_same_expr_tree {
        return ConstantFoldResult::bool_lit(true);
    }
    if op == OperatorKind::Neq && input.is_same_expr_tree {
        return ConstantFoldResult::bool_lit(false);
    }

    // Division / modulo by zero check.
    if matches!(
        op,
        OperatorKind::Slash
            | OperatorKind::SlashEq
            | OperatorKind::Percent
            | OperatorKind::PercentEq
    ) && contains_constant_zero(right_slots)
    {
        return ConstantFoldResult::error(FoldError::DivisionByZero);
    }

    // Full constant folding when both sides are compile-time constants.
    if input.left.is_compile_time_constant && input.right.is_compile_time_constant {
        return fold_two_constants(input, op, left_slots, right_slots);
    }

    if input.optimize {
        if input.left.is_compile_time_constant || input.right.is_compile_time_constant {
            let arith = simplify_arithmetic(input, op, left_slots, right_slots);
            if arith.action_enum() != FoldAction::NoChange {
                return arith;
            }
        }

        let mat_div = simplify_matrix_division(&input.left, op, &input.right);
        if mat_div.action_enum() != FoldAction::NoChange {
            return mat_div;
        }
    }

    ConstantFoldResult::NO_CHANGE
}
