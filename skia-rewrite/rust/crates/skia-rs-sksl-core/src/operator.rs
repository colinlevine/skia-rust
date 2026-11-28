//! Safe Rust implementation of `SkSL::Operator` (`src/sksl/SkSLOperator.cpp`).

/// Discriminants matching `SkSL::OperatorKind` in `src/sksl/SkSLOperator.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum OperatorKind {
    Plus = 0,
    Minus = 1,
    Star = 2,
    Slash = 3,
    Percent = 4,
    Shl = 5,
    Shr = 6,
    LogicalNot = 7,
    LogicalAnd = 8,
    LogicalOr = 9,
    LogicalXor = 10,
    BitwiseNot = 11,
    BitwiseAnd = 12,
    BitwiseOr = 13,
    BitwiseXor = 14,
    Eq = 15,
    EqEq = 16,
    Neq = 17,
    Lt = 18,
    Gt = 19,
    LtEq = 20,
    GtEq = 21,
    PlusEq = 22,
    MinusEq = 23,
    StarEq = 24,
    SlashEq = 25,
    PercentEq = 26,
    ShlEq = 27,
    ShrEq = 28,
    BitwiseAndEq = 29,
    BitwiseOrEq = 30,
    BitwiseXorEq = 31,
    PlusPlus = 32,
    MinusMinus = 33,
    Comma = 34,
}

impl OperatorKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Plus),
            1 => Some(Self::Minus),
            2 => Some(Self::Star),
            3 => Some(Self::Slash),
            4 => Some(Self::Percent),
            5 => Some(Self::Shl),
            6 => Some(Self::Shr),
            7 => Some(Self::LogicalNot),
            8 => Some(Self::LogicalAnd),
            9 => Some(Self::LogicalOr),
            10 => Some(Self::LogicalXor),
            11 => Some(Self::BitwiseNot),
            12 => Some(Self::BitwiseAnd),
            13 => Some(Self::BitwiseOr),
            14 => Some(Self::BitwiseXor),
            15 => Some(Self::Eq),
            16 => Some(Self::EqEq),
            17 => Some(Self::Neq),
            18 => Some(Self::Lt),
            19 => Some(Self::Gt),
            20 => Some(Self::LtEq),
            21 => Some(Self::GtEq),
            22 => Some(Self::PlusEq),
            23 => Some(Self::MinusEq),
            24 => Some(Self::StarEq),
            25 => Some(Self::SlashEq),
            26 => Some(Self::PercentEq),
            27 => Some(Self::ShlEq),
            28 => Some(Self::ShrEq),
            29 => Some(Self::BitwiseAndEq),
            30 => Some(Self::BitwiseOrEq),
            31 => Some(Self::BitwiseXorEq),
            32 => Some(Self::PlusPlus),
            33 => Some(Self::MinusMinus),
            34 => Some(Self::Comma),
            _ => None,
        }
    }
}

/// Discriminants matching `SkSL::OperatorPrecedence` in `src/sksl/SkSLOperator.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OperatorPrecedence {
    Parentheses = 1,
    Postfix = 2,
    Prefix = 3,
    Multiplicative = 4,
    Additive = 5,
    Shift = 6,
    Relational = 7,
    Equality = 8,
    BitwiseAnd = 9,
    BitwiseXor = 10,
    BitwiseOr = 11,
    LogicalAnd = 12,
    LogicalXor = 13,
    LogicalOr = 14,
    Ternary = 15,
    Assignment = 16,
    Sequence = 17,
    Statement = 18,
}

/// Mirrors `SkSL::CoercionCost` in `src/sksl/ir/SkSLType.h`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CoercionCost {
    pub normal_cost: i32,
    pub narrowing_cost: i32,
    pub impossible: bool,
}

impl CoercionCost {
    #[inline]
    pub const fn free() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    #[inline]
    pub const fn normal(cost: i32) -> Self {
        Self {
            normal_cost: cost,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    #[inline]
    pub const fn narrowing(cost: i32) -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: cost,
            impossible: false,
        }
    }

    #[inline]
    pub const fn impossible() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: true,
        }
    }

    #[inline]
    pub const fn is_possible(self, allow_narrowing: bool) -> bool {
        !self.impossible && (self.narrowing_cost == 0 || allow_narrowing)
    }

    #[inline]
    pub fn is_less_than(self, rhs: Self) -> bool {
        (self.impossible, self.narrowing_cost, self.normal_cost)
            < (rhs.impossible, rhs.narrowing_cost, rhs.normal_cost)
    }
}

/// Type traits extracted for binary operator type resolution.
#[derive(Copy, Clone, Debug)]
pub struct OperandTypeInfo {
    pub is_void: bool,
    pub is_opaque: bool,
    pub is_scalar: bool,
    pub is_vector: bool,
    pub is_matrix: bool,
    pub component_is_boolean: bool,
    pub component_is_integer: bool,
    pub columns: i32,
    pub rows: i32,
}

/// All inputs required by `Operator::determine_binary_type`.
#[derive(Copy, Clone, Debug)]
pub struct BinaryTypeInputs {
    pub allow_narrowing: bool,
    pub left: OperandTypeInfo,
    pub right: OperandTypeInfo,
    pub right_to_left: CoercionCost,
    pub left_to_right: CoercionCost,
    pub left_to_bool: CoercionCost,
    pub right_to_bool: CoercionCost,
    pub right_comp_to_left_comp: CoercionCost,
    pub left_comp_to_right_comp: CoercionCost,
}

/// Which concrete type to bind for an output slot of `determine_binary_type`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BinaryTypeChoiceKind {
    Left = 0,
    Right = 1,
    Bool = 2,
    LeftComp = 3,
    RightComp = 4,
    LeftCompCompound = 5,
    RightCompCompound = 6,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BinaryTypeChoice {
    pub kind: BinaryTypeChoiceKind,
    pub columns: i32,
    pub rows: i32,
}

impl BinaryTypeChoice {
    const fn simple(kind: BinaryTypeChoiceKind) -> Self {
        Self {
            kind,
            columns: 0,
            rows: 0,
        }
    }

    const fn compound(kind: BinaryTypeChoiceKind, columns: i32, rows: i32) -> Self {
        Self {
            kind,
            columns,
            rows,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BinaryTypeResult {
    pub left: BinaryTypeChoice,
    pub right: BinaryTypeChoice,
    pub result: BinaryTypeChoice,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Operator(pub OperatorKind);

impl Operator {
    #[inline]
    pub const fn kind(self) -> OperatorKind {
        self.0
    }

    #[inline]
    pub const fn is_equality(self) -> bool {
        matches!(self.0, OperatorKind::EqEq | OperatorKind::Neq)
    }

    /// Returns `None` for unary-only operators (`!`, `~`, `++`, `--`), matching
    /// `SK_ABORT("unsupported binary operator")` in C++.
    pub const fn get_binary_precedence(self) -> Option<OperatorPrecedence> {
        match self.0 {
            OperatorKind::Star | OperatorKind::Slash | OperatorKind::Percent => {
                Some(OperatorPrecedence::Multiplicative)
            }
            OperatorKind::Plus | OperatorKind::Minus => Some(OperatorPrecedence::Additive),
            OperatorKind::Shl | OperatorKind::Shr => Some(OperatorPrecedence::Shift),
            OperatorKind::Lt | OperatorKind::Gt | OperatorKind::LtEq | OperatorKind::GtEq => {
                Some(OperatorPrecedence::Relational)
            }
            OperatorKind::EqEq | OperatorKind::Neq => Some(OperatorPrecedence::Equality),
            OperatorKind::BitwiseAnd => Some(OperatorPrecedence::BitwiseAnd),
            OperatorKind::BitwiseXor => Some(OperatorPrecedence::BitwiseXor),
            OperatorKind::BitwiseOr => Some(OperatorPrecedence::BitwiseOr),
            OperatorKind::LogicalAnd => Some(OperatorPrecedence::LogicalAnd),
            OperatorKind::LogicalXor => Some(OperatorPrecedence::LogicalXor),
            OperatorKind::LogicalOr => Some(OperatorPrecedence::LogicalOr),
            OperatorKind::Eq
            | OperatorKind::PlusEq
            | OperatorKind::MinusEq
            | OperatorKind::StarEq
            | OperatorKind::SlashEq
            | OperatorKind::PercentEq
            | OperatorKind::ShlEq
            | OperatorKind::ShrEq
            | OperatorKind::BitwiseAndEq
            | OperatorKind::BitwiseXorEq
            | OperatorKind::BitwiseOrEq => Some(OperatorPrecedence::Assignment),
            OperatorKind::Comma => Some(OperatorPrecedence::Sequence),
            OperatorKind::LogicalNot
            | OperatorKind::BitwiseNot
            | OperatorKind::PlusPlus
            | OperatorKind::MinusMinus => None,
        }
    }

    /// Returns the null-terminated operator name with tidy whitespace (for FFI `const char*`).
    pub const fn operator_name_cstr(self) -> &'static [u8] {
        match self.0 {
            OperatorKind::Plus => b" + \0",
            OperatorKind::Minus => b" - \0",
            OperatorKind::Star => b" * \0",
            OperatorKind::Slash => b" / \0",
            OperatorKind::Percent => b" % \0",
            OperatorKind::Shl => b" << \0",
            OperatorKind::Shr => b" >> \0",
            OperatorKind::LogicalNot => b"!\0",
            OperatorKind::LogicalAnd => b" && \0",
            OperatorKind::LogicalOr => b" || \0",
            OperatorKind::LogicalXor => b" ^^ \0",
            OperatorKind::BitwiseNot => b"~\0",
            OperatorKind::BitwiseAnd => b" & \0",
            OperatorKind::BitwiseOr => b" | \0",
            OperatorKind::BitwiseXor => b" ^ \0",
            OperatorKind::Eq => b" = \0",
            OperatorKind::EqEq => b" == \0",
            OperatorKind::Neq => b" != \0",
            OperatorKind::Lt => b" < \0",
            OperatorKind::Gt => b" > \0",
            OperatorKind::LtEq => b" <= \0",
            OperatorKind::GtEq => b" >= \0",
            OperatorKind::PlusEq => b" += \0",
            OperatorKind::MinusEq => b" -= \0",
            OperatorKind::StarEq => b" *= \0",
            OperatorKind::SlashEq => b" /= \0",
            OperatorKind::PercentEq => b" %= \0",
            OperatorKind::ShlEq => b" <<= \0",
            OperatorKind::ShrEq => b" >>= \0",
            OperatorKind::BitwiseAndEq => b" &= \0",
            OperatorKind::BitwiseOrEq => b" |= \0",
            OperatorKind::BitwiseXorEq => b" ^= \0",
            OperatorKind::PlusPlus => b"++\0",
            OperatorKind::MinusMinus => b"--\0",
            OperatorKind::Comma => b", \0",
        }
    }

    /// Returns the operator name surrounded by tidy whitespace.
    pub fn operator_name(self) -> &'static str {
        let bytes = self.operator_name_cstr();
        core::str::from_utf8(&bytes[..bytes.len() - 1]).unwrap()
    }

    /// Returns the operator name without leading/trailing whitespace.
    pub fn tight_operator_name(self) -> &'static str {
        let mut s = self.operator_name();
        if let Some(rest) = s.strip_prefix(' ') {
            s = rest;
        }
        if let Some(rest) = s.strip_suffix(' ') {
            s = rest;
        }
        s
    }

    #[inline]
    pub const fn is_assignment(self) -> bool {
        matches!(
            self.0,
            OperatorKind::Eq
                | OperatorKind::PlusEq
                | OperatorKind::MinusEq
                | OperatorKind::StarEq
                | OperatorKind::SlashEq
                | OperatorKind::PercentEq
                | OperatorKind::ShlEq
                | OperatorKind::ShrEq
                | OperatorKind::BitwiseOrEq
                | OperatorKind::BitwiseXorEq
                | OperatorKind::BitwiseAndEq
        )
    }

    #[inline]
    pub const fn is_compound_assignment(self) -> bool {
        self.is_assignment() && !matches!(self.0, OperatorKind::Eq)
    }

    #[inline]
    pub const fn remove_assignment(self) -> Self {
        Self(match self.0 {
            OperatorKind::PlusEq => OperatorKind::Plus,
            OperatorKind::MinusEq => OperatorKind::Minus,
            OperatorKind::StarEq => OperatorKind::Star,
            OperatorKind::SlashEq => OperatorKind::Slash,
            OperatorKind::PercentEq => OperatorKind::Percent,
            OperatorKind::ShlEq => OperatorKind::Shl,
            OperatorKind::ShrEq => OperatorKind::Shr,
            OperatorKind::BitwiseOrEq => OperatorKind::BitwiseOr,
            OperatorKind::BitwiseXorEq => OperatorKind::BitwiseXor,
            OperatorKind::BitwiseAndEq => OperatorKind::BitwiseAnd,
            other => other,
        })
    }

    #[inline]
    pub const fn is_relational(self) -> bool {
        matches!(
            self.0,
            OperatorKind::Lt | OperatorKind::Gt | OperatorKind::LtEq | OperatorKind::GtEq
        )
    }

    #[inline]
    pub const fn is_only_valid_for_integral_types(self) -> bool {
        matches!(
            self.0,
            OperatorKind::Shl
                | OperatorKind::Shr
                | OperatorKind::BitwiseAnd
                | OperatorKind::BitwiseOr
                | OperatorKind::BitwiseXor
                | OperatorKind::Percent
                | OperatorKind::ShlEq
                | OperatorKind::ShrEq
                | OperatorKind::BitwiseAndEq
                | OperatorKind::BitwiseOrEq
                | OperatorKind::BitwiseXorEq
                | OperatorKind::PercentEq
        )
    }

    #[inline]
    pub const fn is_valid_for_matrix_or_vector(self) -> bool {
        matches!(
            self.0,
            OperatorKind::Plus
                | OperatorKind::Minus
                | OperatorKind::Star
                | OperatorKind::Slash
                | OperatorKind::Percent
                | OperatorKind::Shl
                | OperatorKind::Shr
                | OperatorKind::BitwiseAnd
                | OperatorKind::BitwiseOr
                | OperatorKind::BitwiseXor
                | OperatorKind::PlusEq
                | OperatorKind::MinusEq
                | OperatorKind::StarEq
                | OperatorKind::SlashEq
                | OperatorKind::PercentEq
                | OperatorKind::ShlEq
                | OperatorKind::ShrEq
                | OperatorKind::BitwiseAndEq
                | OperatorKind::BitwiseOrEq
                | OperatorKind::BitwiseXorEq
        )
    }

    #[inline]
    pub const fn is_allowed_in_strict_es2_mode(self) -> bool {
        !self.is_only_valid_for_integral_types()
    }

    #[inline]
    pub const fn is_matrix_multiply(
        self,
        left_is_matrix: bool,
        left_is_vector: bool,
        right_is_matrix: bool,
        right_is_vector: bool,
    ) -> bool {
        if !matches!(self.0, OperatorKind::Star | OperatorKind::StarEq) {
            return false;
        }
        if left_is_matrix {
            return right_is_matrix || right_is_vector;
        }
        left_is_vector && right_is_matrix
    }

    /// Helper implementing the scalar-vs-scalar base case (used both directly and for component
    /// recursion in matrix/vector binary operations).
    fn determine_scalar_component_side(
        self,
        allow_narrowing: bool,
        left_is_int: bool,
        right_is_int: bool,
        right_to_left: CoercionCost,
        left_to_right_raw: CoercionCost,
    ) -> Option<bool> {
        // Returns Some(true) if left component wins, Some(false) if right component wins.
        if self.is_only_valid_for_integral_types() && (!left_is_int || !right_is_int) {
            return None;
        }
        let left_to_right = if self.is_assignment() {
            CoercionCost::impossible()
        } else {
            left_to_right_raw
        };
        if right_to_left.is_possible(allow_narrowing) && right_to_left.is_less_than(left_to_right) {
            Some(true)
        } else if left_to_right.is_possible(allow_narrowing) {
            Some(false)
        } else {
            None
        }
    }

    /// Exact port of `Operator::determineBinaryType` from `src/sksl/SkSLOperator.cpp`.
    pub fn determine_binary_type(self, inputs: &BinaryTypeInputs) -> Option<BinaryTypeResult> {
        let allow_narrowing = inputs.allow_narrowing;
        let left = inputs.left;
        let right = inputs.right;

        match self.0 {
            OperatorKind::Eq => {
                if left.is_void {
                    return None;
                }
                if !inputs.right_to_left.is_possible(allow_narrowing) {
                    return None;
                }
                return Some(BinaryTypeResult {
                    left: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                    right: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                    result: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                });
            }
            OperatorKind::EqEq | OperatorKind::Neq => {
                if left.is_void || left.is_opaque {
                    return None;
                }
                if inputs.right_to_left.is_less_than(inputs.left_to_right) {
                    if inputs.right_to_left.is_possible(allow_narrowing) {
                        return Some(BinaryTypeResult {
                            left: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                            right: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                            result: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool),
                        });
                    }
                } else if inputs.left_to_right.is_possible(allow_narrowing) {
                    return Some(BinaryTypeResult {
                        left: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right),
                        right: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right),
                        result: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool),
                    });
                }
                return None;
            }
            OperatorKind::LogicalOr | OperatorKind::LogicalAnd | OperatorKind::LogicalXor => {
                if inputs.left_to_bool.is_possible(allow_narrowing)
                    && inputs.right_to_bool.is_possible(allow_narrowing)
                {
                    return Some(BinaryTypeResult {
                        left: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool),
                        right: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool),
                        result: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool),
                    });
                }
                return None;
            }
            OperatorKind::Comma => {
                if left.is_opaque || right.is_opaque {
                    return None;
                }
                return Some(BinaryTypeResult {
                    left: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                    right: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right),
                    result: BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right),
                });
            }
            _ => {}
        }

        // Boolean types only support `, = == != || && ^^`.
        if left.component_is_boolean || right.component_is_boolean {
            return None;
        }

        let is_assignment = self.is_assignment();

        if self.is_matrix_multiply(
            left.is_matrix,
            left.is_vector,
            right.is_matrix,
            right.is_vector,
        ) {
            let use_left_comp = self.determine_scalar_component_side(
                allow_narrowing,
                left.component_is_integer,
                right.component_is_integer,
                inputs.right_comp_to_left_comp,
                inputs.left_comp_to_right_comp,
            )?;
            let comp_kind = if use_left_comp {
                BinaryTypeChoiceKind::LeftCompCompound
            } else {
                BinaryTypeChoiceKind::RightCompCompound
            };

            let left_cols = left.columns;
            let left_rows = left.rows;
            let mut right_cols = right.columns;
            let mut right_rows = right.rows;
            if right.is_vector {
                core::mem::swap(&mut right_cols, &mut right_rows);
                debug_assert_eq!(right_cols, 1);
            }

            let (res_cols, res_rows) = if right_cols > 1 {
                (right_cols, left_rows)
            } else {
                (left_rows, right_cols)
            };

            if is_assignment && (res_cols != left_cols || res_rows != left_rows) {
                return None;
            }
            if left_cols != right_rows {
                return None;
            }

            return Some(BinaryTypeResult {
                left: BinaryTypeChoice::compound(comp_kind, left.columns, left.rows),
                right: BinaryTypeChoice::compound(comp_kind, right.columns, right.rows),
                result: BinaryTypeChoice::compound(comp_kind, res_cols, res_rows),
            });
        }

        let left_is_vec_or_mat = left.is_vector || left.is_matrix;
        let valid_mat_or_vec_op = self.is_valid_for_matrix_or_vector();

        if left_is_vec_or_mat && valid_mat_or_vec_op && right.is_scalar {
            let use_left_comp = self.determine_scalar_component_side(
                allow_narrowing,
                left.component_is_integer,
                right.component_is_integer,
                inputs.right_comp_to_left_comp,
                inputs.left_comp_to_right_comp,
            )?;
            let (out_left, out_right, out_res_compound) = if use_left_comp {
                (
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::LeftCompCompound,
                        left.columns,
                        left.rows,
                    ),
                    BinaryTypeChoice::simple(BinaryTypeChoiceKind::LeftComp),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::LeftCompCompound,
                        left.columns,
                        left.rows,
                    ),
                )
            } else {
                (
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::RightCompCompound,
                        left.columns,
                        left.rows,
                    ),
                    BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::RightCompCompound,
                        left.columns,
                        left.rows,
                    ),
                )
            };
            let out_result = if self.is_relational() {
                BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool)
            } else {
                out_res_compound
            };
            return Some(BinaryTypeResult {
                left: out_left,
                right: out_right,
                result: out_result,
            });
        }

        let right_is_vec_or_mat = right.is_vector || right.is_matrix;

        if !is_assignment && right_is_vec_or_mat && valid_mat_or_vec_op && left.is_scalar {
            let use_left_comp = self.determine_scalar_component_side(
                allow_narrowing,
                left.component_is_integer,
                right.component_is_integer,
                inputs.right_comp_to_left_comp,
                inputs.left_comp_to_right_comp,
            )?;
            let (out_left, out_right, out_res_compound) = if use_left_comp {
                (
                    BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::LeftCompCompound,
                        right.columns,
                        right.rows,
                    ),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::LeftCompCompound,
                        right.columns,
                        right.rows,
                    ),
                )
            } else {
                (
                    BinaryTypeChoice::simple(BinaryTypeChoiceKind::RightComp),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::RightCompCompound,
                        right.columns,
                        right.rows,
                    ),
                    BinaryTypeChoice::compound(
                        BinaryTypeChoiceKind::RightCompCompound,
                        right.columns,
                        right.rows,
                    ),
                )
            };
            let out_result = if self.is_relational() {
                BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool)
            } else {
                out_res_compound
            };
            return Some(BinaryTypeResult {
                left: out_left,
                right: out_right,
                result: out_result,
            });
        }

        let right_to_left_cost = inputs.right_to_left;
        let left_to_right_cost = if is_assignment {
            CoercionCost::impossible()
        } else {
            inputs.left_to_right
        };

        if (left.is_scalar && right.is_scalar) || (left_is_vec_or_mat && valid_mat_or_vec_op) {
            if self.is_only_valid_for_integral_types()
                && (!left.component_is_integer || !right.component_is_integer)
            {
                return None;
            }
            let chosen = if right_to_left_cost.is_possible(allow_narrowing)
                && right_to_left_cost.is_less_than(left_to_right_cost)
            {
                BinaryTypeChoice::simple(BinaryTypeChoiceKind::Left)
            } else if left_to_right_cost.is_possible(allow_narrowing) {
                BinaryTypeChoice::simple(BinaryTypeChoiceKind::Right)
            } else {
                return None;
            };
            let result = if self.is_relational() {
                BinaryTypeChoice::simple(BinaryTypeChoiceKind::Bool)
            } else {
                chosen
            };
            return Some(BinaryTypeResult {
                left: chosen,
                right: chosen,
                result,
            });
        }

        None
    }
}
