//! Safe Rust implementation of all 10 SkSL Constructor IR modules:
//! - `SkSLConstructor.cpp`
//! - `SkSLConstructorArray.cpp`
//! - `SkSLConstructorArrayCast.cpp`
//! - `SkSLConstructorCompound.cpp`
//! - `SkSLConstructorCompoundCast.cpp`
//! - `SkSLConstructorDiagonalMatrix.cpp`
//! - `SkSLConstructorMatrixResize.cpp`
//! - `SkSLConstructorScalarCast.cpp`
//! - `SkSLConstructorSplat.cpp`
//! - `SkSLConstructorStruct.cpp`

use crate::ComparisonResult;

// ============================================================================
// Constructor::Convert top-level dispatch
// ============================================================================

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructorDispatch {
    ErrorCannotConstruct = 0,
    ReturnArg0 = 1,
    ScalarCast = 2,
    Compound = 3,
    Array = 4,
    Struct = 5,
}

/// Exact port of `Constructor::Convert` dispatch in `SkSLConstructor.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_constructor_convert(
    args_len: usize,
    arg0_matches_type: bool,
    type_component_opaque: bool,
    type_is_scalar: bool,
    type_is_vector: bool,
    type_is_matrix: bool,
    type_is_array: bool,
    type_columns: i32,
    type_is_struct: bool,
    type_field_count: usize,
) -> ConstructorDispatch {
    if args_len == 1 && arg0_matches_type && !type_component_opaque {
        return ConstructorDispatch::ReturnArg0;
    }
    if type_is_scalar {
        return ConstructorDispatch::ScalarCast;
    }
    if type_is_vector || type_is_matrix {
        return ConstructorDispatch::Compound;
    }
    if type_is_array && type_columns > 0 {
        return ConstructorDispatch::Array;
    }
    if type_is_struct && type_field_count > 0 {
        return ConstructorDispatch::Struct;
    }
    ConstructorDispatch::ErrorCannotConstruct
}

pub fn format_cannot_construct_error(type_display: &str) -> String {
    format!("cannot construct '{}'", type_display)
}

// ============================================================================
// convert_compound_constructor
// ============================================================================

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompoundSingleArgPlan {
    FallthroughMultiArg = 0,
    ErrorVectorSlice = 1,
    Splat = 2,
    DiagonalMatrix = 3,
    CompoundCast = 4,
    MatrixCastAndResize = 5,
    Matrix2x2ToVec4 = 6,
}

/// Exact port of the single-argument special cases in `convert_compound_constructor`.
#[allow(clippy::too_many_arguments)]
pub fn plan_compound_single_arg(
    type_is_vector: bool,
    type_is_matrix: bool,
    type_columns: i32,
    type_slot_count: usize,
    arg_is_scalar: bool,
    arg_is_vector: bool,
    arg_is_matrix: bool,
    arg_columns: i32,
    arg_slot_count: usize,
    arg_component_matches_type_component: bool,
) -> CompoundSingleArgPlan {
    if type_is_vector
        && arg_is_vector
        && arg_component_matches_type_component
        && arg_slot_count > type_slot_count
    {
        return CompoundSingleArgPlan::ErrorVectorSlice;
    }
    if arg_is_scalar {
        return if type_is_matrix {
            CompoundSingleArgPlan::DiagonalMatrix
        } else {
            CompoundSingleArgPlan::Splat
        };
    }
    if arg_is_vector {
        if type_is_vector && arg_columns == type_columns {
            return CompoundSingleArgPlan::CompoundCast;
        }
        return CompoundSingleArgPlan::FallthroughMultiArg;
    }
    if arg_is_matrix {
        if type_is_matrix {
            return CompoundSingleArgPlan::MatrixCastAndResize;
        }
        if type_is_vector && type_columns == 4 && arg_slot_count == 4 {
            return CompoundSingleArgPlan::Matrix2x2ToVec4;
        }
    }
    CompoundSingleArgPlan::FallthroughMultiArg
}

pub fn format_vector_slice_error(
    arg_display: &str,
    type_display: &str,
    type_slot_count: usize,
) -> String {
    let swizzle_hint = match type_slot_count {
        2 => "; use '.xy' instead",
        3 => "; use '.xyz' instead",
        _ => "",
    };
    format!(
        "'{}' is not a valid parameter to '{}' constructor{}",
        arg_display, type_display, swizzle_hint
    )
}

pub fn format_invalid_ctor_param_error(arg_display: &str, type_display: &str) -> String {
    format!(
        "'{}' is not a valid parameter to '{}' constructor",
        arg_display, type_display
    )
}

pub fn format_compound_scalar_count_error(
    type_display: &str,
    expected: i32,
    actual: i32,
) -> String {
    format!(
        "invalid arguments to '{}' constructor (expected {} scalars, but found {})",
        type_display, expected, actual
    )
}

// ============================================================================
// AnyConstructor helpers
// ============================================================================

/// Resolves slot `n` inside a multi-argument constructor given each argument's `slotCount()`.
/// Returns `Some((arg_index, local_slot))`.
pub fn resolve_constructor_slot(arg_slot_counts: &[i32], mut n: i32) -> Option<(usize, i32)> {
    if n < 0 {
        return None;
    }
    for (idx, &slots) in arg_slot_counts.iter().enumerate() {
        if n < slots {
            return Some((idx, n));
        }
        n -= slots;
    }
    None
}

/// Compares constant slot values element-by-element (`AnyConstructor::compareConstant`).
pub fn compare_constant_slots(
    lhs: &[Option<f64>],
    rhs: &[Option<f64>],
) -> ComparisonResult {
    if lhs.len() != rhs.len() {
        return ComparisonResult::Unknown;
    }
    for (l, r) in lhs.iter().zip(rhs.iter()) {
        match (l, r) {
            (Some(lv), Some(rv)) => {
                if *lv != *rv {
                    return ComparisonResult::NotEqual;
                }
            }
            _ => return ComparisonResult::Unknown,
        }
    }
    ComparisonResult::Equal
}

/// Formats `AnyConstructor::description(OperatorPrecedence)`.
pub fn format_constructor_description(type_desc: &str, arg_descs: &[&str]) -> String {
    let mut cap = type_desc.len() + 2;
    for a in arg_descs {
        cap += a.len() + 2;
    }
    let mut out = String::with_capacity(cap);
    out.push_str(type_desc);
    out.push('(');
    for (i, a) in arg_descs.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(a);
    }
    out.push(')');
    out
}

// ============================================================================
// ConstructorArray
// ============================================================================

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstructorArrayConvertAction {
    Error = 0,
    MakeArrayCast = 1,
    ConvertElements = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConstructorArrayConvertResult {
    pub action: ConstructorArrayConvertAction,
    pub error_message: String,
}

/// Exact port of `ConstructorArray::Convert` validation and dispatch.
#[allow(clippy::too_many_arguments)]
pub fn validate_constructor_array_convert(
    strict_es2: bool,
    type_contains_atomic: bool,
    type_columns: i32,
    type_display: &str,
    args_len: usize,
    arg0_is_array: bool,
    arg0_can_coerce_narrowing: bool,
) -> ConstructorArrayConvertResult {
    if strict_es2 {
        return ConstructorArrayConvertResult {
            action: ConstructorArrayConvertAction::Error,
            error_message: format!(
                "construction of array type '{}' is not supported",
                type_display
            ),
        };
    }
    if type_contains_atomic {
        return ConstructorArrayConvertResult {
            action: ConstructorArrayConvertAction::Error,
            error_message: format!(
                "construction of array type '{}' with atomic member is not allowed",
                type_display
            ),
        };
    }
    if args_len == 1 && arg0_is_array && arg0_can_coerce_narrowing {
        return ConstructorArrayConvertResult {
            action: ConstructorArrayConvertAction::MakeArrayCast,
            error_message: String::new(),
        };
    }
    if type_columns as usize != args_len {
        return ConstructorArrayConvertResult {
            action: ConstructorArrayConvertAction::Error,
            error_message: format!(
                "invalid arguments to '{}' constructor (expected {} elements, but found {})",
                type_display, type_columns, args_len
            ),
        };
    }
    ConstructorArrayConvertResult {
        action: ConstructorArrayConvertAction::ConvertElements,
        error_message: String::new(),
    }
}

// ============================================================================
// ConstructorCompound
// ============================================================================

/// Exact port of `is_safe_to_eliminate` in `SkSLConstructorCompound.cpp`.
pub fn compound_is_safe_to_eliminate(
    type_is_scalar: bool,
    type_is_vector: bool,
    arg_matches_type: bool,
) -> bool {
    if type_is_scalar {
        return true;
    }
    type_is_vector && arg_matches_type
}

// ============================================================================
// ConstructorDiagonalMatrix & ConstructorMatrixResize
// ============================================================================

/// Slot resolution for `ConstructorDiagonalMatrix::getConstantValue(n)` and
/// `ConstructorMatrixResize::getConstantValue(n)`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatrixSlotSource {
    ConstantZero = 0,
    ConstantOne = 1,
    ForwardToArgSlot = 2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MatrixSlotLookup {
    pub source: MatrixSlotSource,
    pub arg_slot: i32,
}

/// Exact port of `ConstructorDiagonalMatrix::getConstantValue(int n)`.
pub fn lookup_diagonal_matrix_slot(n: i32, rows: i32, _cols: i32) -> MatrixSlotLookup {
    let row = n % rows;
    let col = n / rows;
    if col == row {
        MatrixSlotLookup {
            source: MatrixSlotSource::ForwardToArgSlot,
            arg_slot: 0,
        }
    } else {
        MatrixSlotLookup {
            source: MatrixSlotSource::ConstantZero,
            arg_slot: 0,
        }
    }
}

/// Exact port of `ConstructorMatrixResize::getConstantValue(int n)`.
pub fn lookup_matrix_resize_slot(
    n: i32,
    dest_rows: i32,
    _dest_cols: i32,
    arg_rows: i32,
    arg_cols: i32,
) -> MatrixSlotLookup {
    let row = n % dest_rows;
    let col = n / dest_rows;
    if col < arg_cols && row < arg_rows {
        MatrixSlotLookup {
            source: MatrixSlotSource::ForwardToArgSlot,
            arg_slot: row + (col * arg_rows),
        }
    } else if col == row {
        MatrixSlotLookup {
            source: MatrixSlotSource::ConstantOne,
            arg_slot: 0,
        }
    } else {
        MatrixSlotLookup {
            source: MatrixSlotSource::ConstantZero,
            arg_slot: 0,
        }
    }
}

/// Exact port of `ConstructorMatrixResize::Make` no-op check.
pub fn matrix_resize_is_noop(
    dest_rows: i32,
    dest_cols: i32,
    arg_rows: i32,
    arg_cols: i32,
) -> bool {
    dest_rows == arg_rows && dest_cols == arg_cols
}

// ============================================================================
// ConstructorScalarCast
// ============================================================================

/// Exact port of `ConstructorScalarCast::Convert` validation.
#[allow(clippy::too_many_arguments)]
pub fn validate_scalar_cast_convert(
    type_display: &str,
    args_len: usize,
    arg0_is_scalar: bool,
    arg0_is_vector: bool,
    arg0_is_matrix: bool,
    arg0_component_matches_type: bool,
    arg0_display: &str,
) -> Result<(), String> {
    if args_len != 1 {
        return Err(format!(
            "invalid arguments to '{}' constructor, (expected exactly 1 argument, but found {})",
            type_display, args_len
        ));
    }
    if !arg0_is_scalar {
        let swizzle_hint = if arg0_component_matches_type {
            if arg0_is_vector {
                "; use '.x' instead"
            } else if arg0_is_matrix {
                "; use '[0][0]' instead"
            } else {
                ""
            }
        } else {
            ""
        };
        return Err(format!(
            "'{}' is not a valid parameter to '{}' constructor{}",
            arg0_display, type_display, swizzle_hint
        ));
    }
    Ok(())
}

// ============================================================================
// ConstructorStruct
// ============================================================================

/// Exact port of `ConstructorStruct::Convert` validation.
pub fn validate_constructor_struct_convert(
    type_display: &str,
    field_count: usize,
    args_len: usize,
    type_contains_atomic: bool,
) -> Result<(), String> {
    if field_count != args_len {
        return Err(format!(
            "invalid arguments to '{}' constructor (expected {} elements, but found {})",
            type_display, field_count, args_len
        ));
    }
    if type_contains_atomic {
        return Err(format!(
            "construction of struct type '{}' with atomic member is not allowed",
            type_display
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructor_dispatch_and_errors() {
        assert_eq!(
            dispatch_constructor_convert(1, true, false, true, false, false, false, 1, false, 0),
            ConstructorDispatch::ReturnArg0
        );
        assert_eq!(
            dispatch_constructor_convert(1, true, true, false, false, false, false, 1, false, 0),
            ConstructorDispatch::ErrorCannotConstruct
        );
        assert_eq!(format_cannot_construct_error("shader"), "cannot construct 'shader'");

        assert_eq!(
            format_vector_slice_error("float4", "float2", 2),
            "'float4' is not a valid parameter to 'float2' constructor; use '.xy' instead"
        );
        assert_eq!(
            format_vector_slice_error("float4", "float3", 3),
            "'float4' is not a valid parameter to 'float3' constructor; use '.xyz' instead"
        );
        assert_eq!(
            format_compound_scalar_count_error("float4", 4, 2),
            "invalid arguments to 'float4' constructor (expected 4 scalars, but found 2)"
        );
    }

    #[test]
    fn scalar_cast_array_struct_validation() {
        assert_eq!(
            validate_scalar_cast_convert("float", 2, true, false, false, true, "float").unwrap_err(),
            "invalid arguments to 'float' constructor, (expected exactly 1 argument, but found 2)"
        );
        assert_eq!(
            validate_scalar_cast_convert("float", 1, false, true, false, true, "float4").unwrap_err(),
            "'float4' is not a valid parameter to 'float' constructor; use '.x' instead"
        );
        assert_eq!(
            validate_scalar_cast_convert("float", 1, false, false, true, true, "float2x2").unwrap_err(),
            "'float2x2' is not a valid parameter to 'float' constructor; use '[0][0]' instead"
        );

        let arr = validate_constructor_array_convert(true, false, 3, "int[3]", 3, false, false);
        assert_eq!(arr.action, ConstructorArrayConvertAction::Error);
        assert_eq!(
            arr.error_message,
            "construction of array type 'int[3]' is not supported"
        );

        let arr_cast = validate_constructor_array_convert(false, false, 3, "half[3]", 1, true, true);
        assert_eq!(arr_cast.action, ConstructorArrayConvertAction::MakeArrayCast);

        assert_eq!(
            validate_constructor_struct_convert("S", 2, 1, false).unwrap_err(),
            "invalid arguments to 'S' constructor (expected 2 elements, but found 1)"
        );
        assert_eq!(
            validate_constructor_struct_convert("S", 1, 1, true).unwrap_err(),
            "construction of struct type 'S' with atomic member is not allowed"
        );
    }

    #[test]
    fn matrix_slot_lookups_and_description() {
        // 3x3 diagonal: slot 0 -> (0,0) arg 0; slot 1 -> (1,0) 0; slot 4 -> (1,1) arg 0
        assert_eq!(
            lookup_diagonal_matrix_slot(0, 3, 3),
            MatrixSlotLookup {
                source: MatrixSlotSource::ForwardToArgSlot,
                arg_slot: 0
            }
        );
        assert_eq!(
            lookup_diagonal_matrix_slot(1, 3, 3).source,
            MatrixSlotSource::ConstantZero
        );
        assert_eq!(
            lookup_diagonal_matrix_slot(4, 3, 3),
            MatrixSlotLookup {
                source: MatrixSlotSource::ForwardToArgSlot,
                arg_slot: 0
            }
        );

        // 2x2 resized to 3x3:
        // col 0 row 1 -> slot 1 -> inner slot 1
        assert_eq!(
            lookup_matrix_resize_slot(1, 3, 3, 2, 2),
            MatrixSlotLookup {
                source: MatrixSlotSource::ForwardToArgSlot,
                arg_slot: 1
            }
        );
        // col 2 row 2 -> slot 8 -> ConstantOne (identity diagonal)
        assert_eq!(
            lookup_matrix_resize_slot(8, 3, 3, 2, 2).source,
            MatrixSlotSource::ConstantOne
        );
        // col 2 row 0 -> slot 6 -> ConstantZero
        assert_eq!(
            lookup_matrix_resize_slot(6, 3, 3, 2, 2).source,
            MatrixSlotSource::ConstantZero
        );

        assert_eq!(
            resolve_constructor_slot(&[1, 2, 1], 2),
            Some((1, 1))
        );
        assert_eq!(
            format_constructor_description("float3", &["1.0", "2.0", "3.0"]),
            "float3(1.0, 2.0, 3.0)"
        );
        assert_eq!(
            compare_constant_slots(&[Some(1.0), Some(2.0)], &[Some(1.0), Some(2.0)]),
            ComparisonResult::Equal
        );
        assert_eq!(
            compare_constant_slots(&[Some(1.0), None], &[Some(1.0), Some(2.0)]),
            ComparisonResult::Unknown
        );
    }
}
