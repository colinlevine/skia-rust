//! Phase 3 Module P3.4 (`skia-rs-sksl-parser`): Safe Rust SkSL compiler frontend.
//!
//! Replaces 4 core SkSL C++ frontend files:
//! - `src/sksl/SkSLConstantFolder.cpp` (`constant_folder`)
//! - `src/sksl/SkSLCompiler.cpp` (`compiler`)
//! - `src/sksl/SkSLInliner.cpp` (`inliner`)
//! - `src/sksl/SkSLParser.cpp` (`parser`)

#![forbid(unsafe_code)]

pub mod compiler;
pub mod constant_folder;
pub mod inliner;
pub mod parser;
pub mod types;

/// Fast, deterministic, `#![forbid(unsafe_code)]` FxHash for internal SkSL maps/sets.
#[derive(Default)]
pub struct FxHasher {
    hash: u64,
}

impl FxHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn add_to_hash(&mut self, i: u64) {
        self.hash = (self.hash.rotate_left(5) ^ i).wrapping_mul(Self::K);
    }
}

impl std::hash::Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }
    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let (chunk, rest) = bytes.split_at(8);
            self.add_to_hash(u64::from_ne_bytes(chunk.try_into().unwrap()));
            bytes = rest;
        }
        if bytes.len() >= 4 {
            let (chunk, rest) = bytes.split_at(4);
            self.add_to_hash(u32::from_ne_bytes(chunk.try_into().unwrap()) as u64);
            bytes = rest;
        }
        if bytes.len() >= 2 {
            let (chunk, rest) = bytes.split_at(2);
            self.add_to_hash(u16::from_ne_bytes(chunk.try_into().unwrap()) as u64);
            bytes = rest;
        }
        if let Some(&b) = bytes.first() {
            self.add_to_hash(b as u64);
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u16(&mut self, i: u16) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_u64(&mut self, i: u64) { self.add_to_hash(i); }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.add_to_hash(i as u64); }
    #[inline]
    fn write_i32(&mut self, i: i32) { self.add_to_hash(i as u32 as u64); }
    #[inline]
    fn write_i64(&mut self, i: i64) { self.add_to_hash(i as u64); }
}

pub type FxBuildHasher = std::hash::BuildHasherDefault<FxHasher>;
pub type FxHashMap<K, V> = std::collections::HashMap<K, V, FxBuildHasher>;
pub type FxHashSet<K> = std::collections::HashSet<K, FxBuildHasher>;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compiler::{
        compute_line_number, finalize_settings, format_error_count, format_error_with_source_caret,
        module_for_program_kind, module_minify_plan, program_finalize_plan, program_optimize_plan,
        CompilerPass, FinalizedSettings, LoaderModuleKind,
    };
    use crate::constant_folder::{
        contains_constant_zero, is_constant_diagonal, is_constant_splat, simplify,
        ConstantFoldInput, ConstantFoldResult, FoldAction, FoldError, FoldOperand, SlotValue,
    };
    use crate::inliner::{
        argument_needs_scratch_variable, candidate_can_be_inlined, classify_call_replacement,
        classify_expr_candidate_visit, classify_return_action, expected_inlined_stmt_count,
        filter_candidates_by_cost, find_parent_statement_index, format_missing_return_error,
        is_safe_to_inline, needs_result_scratch_variable, over_inline_statement_limit,
        parent_requires_scoped_block, resolve_statement_remap, should_visit_binary_rhs,
        ArgScratchInfo, CallReplacementAction, CandidateCostInfo, ExprCandidateVisitMode,
        ParamInlineInfo, ReturnInlineAction,
    };
    use crate::parser::{
        lookup_layout_qualifier, parse_modifier_token, parse_sksl_float, parse_sksl_int,
        range_of_at_least_one_char, ExprHandle, FfiForLoopPositions, FfiParsedField, FfiTypeLookup,
        FuncDeclHandle, ParserEngine, ParserHost, StmtHandle, SymTabHandle, TypeHandle,
        TypeLookupStatus, VarHandle,
    };
    use crate::types::{
        layout_flag, modifier_flag, BlockKind, ComparisonResult, FfiModifiers, FfiPosition,
        NumberKind, OperatorKind, OverrideFlag, ProgramKind, RawToken, ReturnComplexity,
        StatementKind, TokenKind, TypeKind, VariableStorage, Version, DEFAULT_INLINE_THRESHOLD,
        INLINED_STATEMENT_LIMIT,
    };

    // ========================================================================
    // ConstantFolder Tests
    // ========================================================================

    fn int_operand(val: i64) -> FoldOperand {
        FoldOperand {
            comp_min: i32::MIN as f64,
            comp_max: i32::MAX as f64,
            int_val: val,
            float_val: 0.0,
            columns: 1,
            rows: 1,
            slot_count: 1,
            type_kind: TypeKind::Scalar as i8,
            comp_number_kind: NumberKind::Signed as i8,
            is_bool_literal: false,
            bool_val: false,
            is_int_literal: true,
            is_float_literal: false,
            is_compile_time_constant: true,
            has_side_effects: false,
        }
    }

    fn float_operand(val: f32) -> FoldOperand {
        FoldOperand {
            comp_min: -(f32::MAX as f64),
            comp_max: f32::MAX as f64,
            int_val: 0,
            float_val: val,
            columns: 1,
            rows: 1,
            slot_count: 1,
            type_kind: TypeKind::Scalar as i8,
            comp_number_kind: NumberKind::Float as i8,
            is_bool_literal: false,
            bool_val: false,
            is_int_literal: false,
            is_float_literal: true,
            is_compile_time_constant: true,
            has_side_effects: false,
        }
    }

    fn bool_operand(val: bool) -> FoldOperand {
        FoldOperand {
            comp_min: 0.0,
            comp_max: 0.0,
            int_val: 0,
            float_val: 0.0,
            columns: 1,
            rows: 1,
            slot_count: 1,
            type_kind: TypeKind::Scalar as i8,
            comp_number_kind: NumberKind::Boolean as i8,
            is_bool_literal: true,
            bool_val: val,
            is_int_literal: false,
            is_float_literal: false,
            is_compile_time_constant: true,
            has_side_effects: false,
        }
    }

    fn dynamic_operand(kind: TypeKind, cols: i32, rows: i32, side_effects: bool) -> FoldOperand {
        FoldOperand {
            comp_min: -(f32::MAX as f64),
            comp_max: f32::MAX as f64,
            int_val: 0,
            float_val: 0.0,
            columns: cols,
            rows,
            slot_count: cols * rows,
            type_kind: kind as i8,
            comp_number_kind: NumberKind::Float as i8,
            is_bool_literal: false,
            bool_val: false,
            is_int_literal: false,
            is_float_literal: false,
            is_compile_time_constant: false,
            has_side_effects: side_effects,
        }
    }

    fn vec_operand(cols: i32) -> FoldOperand {
        FoldOperand {
            comp_min: -(f32::MAX as f64),
            comp_max: f32::MAX as f64,
            int_val: 0,
            float_val: 0.0,
            columns: cols,
            rows: 1,
            slot_count: cols,
            type_kind: TypeKind::Vector as i8,
            comp_number_kind: NumberKind::Float as i8,
            is_bool_literal: false,
            bool_val: false,
            is_int_literal: false,
            is_float_literal: false,
            is_compile_time_constant: true,
            has_side_effects: false,
        }
    }

    fn mat_operand(cols: i32, rows: i32) -> FoldOperand {
        FoldOperand {
            comp_min: -(f32::MAX as f64),
            comp_max: f32::MAX as f64,
            int_val: 0,
            float_val: 0.0,
            columns: cols,
            rows,
            slot_count: cols * rows,
            type_kind: TypeKind::Matrix as i8,
            comp_number_kind: NumberKind::Float as i8,
            is_bool_literal: false,
            bool_val: false,
            is_int_literal: false,
            is_float_literal: false,
            is_compile_time_constant: true,
            has_side_effects: false,
        }
    }

    fn base_input(left: FoldOperand, op: OperatorKind, right: FoldOperand) -> ConstantFoldInput {
        ConstantFoldInput {
            left,
            right,
            result_min: i32::MIN as f64,
            result_max: i32::MAX as f64,
            compare_constant: ComparisonResult::Unknown as i32,
            op: op as u8,
            result_type_kind: TypeKind::Scalar as i8,
            result_is_number: true,
            is_same_expr_tree: false,
            types_match: true,
            left_comp_matches_right: false,
            right_comp_matches_left: false,
            left_matches_result: true,
            right_matches_result: true,
            optimize: true,
            pad: [0; 2],
        }
    }

    #[test]
    fn constant_folder_integer_ops_and_errors() {
        // 2 + 3 = 5
        let inp = base_input(int_operand(2), OperatorKind::Plus, int_operand(3));
        let res = simplify(&inp, &[SlotValue::some(2.0)], &[SlotValue::some(3.0)]);
        assert_eq!(res.action_enum(), FoldAction::NumericLiteral);
        assert_eq!(res.values[0], 5.0);

        // Division by zero
        let inp_div0 = base_input(int_operand(10), OperatorKind::Slash, int_operand(0));
        let res = simplify(&inp_div0, &[SlotValue::some(10.0)], &[SlotValue::some(0.0)]);
        assert_eq!(res.action_enum(), FoldAction::Error);
        assert_eq!(res.error_enum(), FoldError::DivisionByZero);
        assert_eq!(res.error_enum().message(), "division by zero");

        // i64::MIN / -1 -> arithmetic overflow
        let inp_ovf = base_input(int_operand(i64::MIN), OperatorKind::Slash, int_operand(-1));
        let res = simplify(
            &inp_ovf,
            &[SlotValue::some(i64::MIN as f64)],
            &[SlotValue::some(-1.0)],
        );
        assert_eq!(res.action_enum(), FoldAction::Error);
        assert_eq!(res.error_enum(), FoldError::ArithmeticOverflow);
        assert_eq!(res.error_enum().message(), "arithmetic overflow");

        // Shift out of range
        let inp_shl = base_input(int_operand(1), OperatorKind::Shl, int_operand(32));
        let res = simplify(&inp_shl, &[SlotValue::some(1.0)], &[SlotValue::some(32.0)]);
        assert_eq!(res.action_enum(), FoldAction::Error);
        assert_eq!(res.error_enum(), FoldError::ShiftOutOfRange);
        assert_eq!(res.error_enum().message(), "shift value out of range");

        // Valid shift: 1 << 4 = 16
        let inp_shl_ok = base_input(int_operand(1), OperatorKind::Shl, int_operand(4));
        let res = simplify(&inp_shl_ok, &[SlotValue::some(1.0)], &[SlotValue::some(4.0)]);
        assert_eq!(res.action_enum(), FoldAction::NumericLiteral);
        assert_eq!(res.values[0], 16.0);

        // Overflow outside 32-bit int result range -> NoChange
        let inp_big = base_input(int_operand(i32::MAX as i64), OperatorKind::Plus, int_operand(1));
        let res = simplify(
            &inp_big,
            &[SlotValue::some(i32::MAX as f64)],
            &[SlotValue::some(1.0)],
        );
        assert_eq!(res.action_enum(), FoldAction::NoChange);
    }

    #[test]
    fn constant_folder_float_and_matrix_ops() {
        let mut inp = base_input(float_operand(1.5), OperatorKind::Star, float_operand(2.0));
        inp.result_min = -(f32::MAX as f64);
        inp.result_max = f32::MAX as f64;
        let res = simplify(&inp, &[SlotValue::some(1.5)], &[SlotValue::some(2.0)]);
        assert_eq!(res.action_enum(), FoldAction::NumericLiteral);
        assert_eq!(res.values[0], 3.0);

        // 2x2 matrix * 2x2 matrix (column-major):
        // [1 3] * [5 7] = [1*5+3*6  1*7+3*8] = [23 31]
        // [2 4]   [6 8]   [2*5+4*6  2*7+4*8]   [34 46]
        let mut mat_inp = base_input(mat_operand(2, 2), OperatorKind::Star, mat_operand(2, 2));
        mat_inp.result_type_kind = TypeKind::Matrix as i8;
        let l = [
            SlotValue::some(1.0),
            SlotValue::some(2.0),
            SlotValue::some(3.0),
            SlotValue::some(4.0),
        ];
        let r = [
            SlotValue::some(5.0),
            SlotValue::some(6.0),
            SlotValue::some(7.0),
            SlotValue::some(8.0),
        ];
        let res = simplify(&mat_inp, &l, &r);
        assert_eq!(res.action_enum(), FoldAction::CompoundMatrixMul);
        assert_eq!(res.out_columns, 2);
        assert_eq!(res.out_rows, 2);
        assert_eq!(res.value_count, 4);
        assert_eq!(&res.values[..4], &[23.0, 34.0, 31.0, 46.0]);

        // mat2 * vec2 -> vec2 (outColumns==1 swaps to 2x1)
        let mut mv_inp = base_input(mat_operand(2, 2), OperatorKind::Star, vec_operand(2));
        mv_inp.types_match = false;
        mv_inp.result_type_kind = TypeKind::Vector as i8;
        let v = [SlotValue::some(10.0), SlotValue::some(20.0)];
        let res = simplify(&mv_inp, &l, &v);
        assert_eq!(res.action_enum(), FoldAction::CompoundMatrixMul);
        assert_eq!(res.out_columns, 2);
        assert_eq!(res.out_rows, 1);
        assert_eq!(&res.values[..2], &[70.0, 100.0]);
    }

    #[test]
    fn constant_folder_boolean_and_algebraic_identities() {
        // false && x -> false
        let x = dynamic_operand(TypeKind::Scalar, 1, 1, true);
        let inp = base_input(bool_operand(false), OperatorKind::LogicalAnd, x);
        let res = simplify(&inp, &[SlotValue::some(0.0)], &[SlotValue::NONE]);
        assert_eq!(res.action_enum(), FoldAction::CloneLeft);

        // x && true -> x (even with side effects)
        let inp2 = base_input(x, OperatorKind::LogicalAnd, bool_operand(true));
        let res2 = simplify(&inp2, &[SlotValue::NONE], &[SlotValue::some(1.0)]);
        assert_eq!(res2.action_enum(), FoldAction::CloneLeft);

        // x && false (with side effects) -> cannot eliminate x!
        let inp3 = base_input(x, OperatorKind::LogicalAnd, bool_operand(false));
        let res3 = simplify(&inp3, &[SlotValue::NONE], &[SlotValue::some(0.0)]);
        assert_eq!(res3.action_enum(), FoldAction::NoChange);

        // x && false (no side effects) -> false
        let x_pure = dynamic_operand(TypeKind::Scalar, 1, 1, false);
        let inp4 = base_input(x_pure, OperatorKind::LogicalAnd, bool_operand(false));
        let res4 = simplify(&inp4, &[SlotValue::NONE], &[SlotValue::some(0.0)]);
        assert_eq!(res4.action_enum(), FoldAction::CloneRight);

        // x == x -> true
        let mut eq_self = base_input(x_pure, OperatorKind::EqEq, x_pure);
        eq_self.is_same_expr_tree = true;
        let res_eq = simplify(&eq_self, &[SlotValue::NONE], &[SlotValue::NONE]);
        assert_eq!(res_eq.action_enum(), FoldAction::BoolLiteral);
        assert!(res_eq.bool_value);

        // x + 0 -> CastLeft
        let add0 = base_input(x_pure, OperatorKind::Plus, float_operand(0.0));
        let res_add0 = simplify(&add0, &[SlotValue::NONE], &[SlotValue::some(0.0)]);
        assert_eq!(res_add0.action_enum(), FoldAction::CastLeft);

        // x * 0 -> ZeroResult (no side effects)
        let mul0 = base_input(x_pure, OperatorKind::Star, float_operand(0.0));
        let res_mul0 = simplify(&mul0, &[SlotValue::NONE], &[SlotValue::some(0.0)]);
        assert_eq!(res_mul0.action_enum(), FoldAction::ZeroResult);

        // x / 2.0 -> x * 0.5
        let div2 = base_input(x_pure, OperatorKind::Slash, float_operand(2.0));
        let res_div2 = simplify(&div2, &[SlotValue::NONE], &[SlotValue::some(2.0)]);
        assert_eq!(res_div2.action_enum(), FoldAction::MulLeftByReciprocal);
        assert_eq!(res_div2.values[0], 0.5);
        assert!(!res_div2.is_assignment);

        // mat2 / scalar -> MatrixDivByScalar
        let m_dyn = dynamic_operand(TypeKind::Matrix, 2, 2, false);
        let mut mdiv = base_input(m_dyn, OperatorKind::SlashEq, x_pure);
        mdiv.types_match = false;
        let res_mdiv = simplify(&mdiv, &[SlotValue::NONE; 4], &[SlotValue::NONE]);
        assert_eq!(res_mdiv.action_enum(), FoldAction::MatrixDivByScalar);
        assert!(res_mdiv.is_assignment);

        // Helpers
        assert!(is_constant_splat(
            &[SlotValue::some(1.0), SlotValue::some(1.0)],
            1.0
        ));
        assert!(contains_constant_zero(&[
            SlotValue::some(2.0),
            SlotValue::some(0.0)
        ]));
        assert!(is_constant_diagonal(
            2,
            2,
            &[
                SlotValue::some(3.0),
                SlotValue::some(0.0),
                SlotValue::some(0.0),
                SlotValue::some(3.0)
            ],
            3.0
        ));
    }

    // ========================================================================
    // Compiler Tests
    // ========================================================================

    #[test]
    fn compiler_settings_and_module_mapping() {
        let mut s = FinalizedSettings {
            inline_threshold: 0,
            optimize: false,
            remove_dead_functions: true,
            remove_dead_variables: true,
            allow_narrowing_conversions: false,
        };
        finalize_settings(
            &mut s,
            ProgramKind::RuntimeShader,
            OverrideFlag::On,
            OverrideFlag::On,
        );
        assert!(s.optimize);
        assert_eq!(s.inline_threshold, DEFAULT_INLINE_THRESHOLD);
        assert!(s.remove_dead_functions);
        assert!(s.remove_dead_variables);
        assert!(s.allow_narrowing_conversions);

        // Turning optimizer off disables dependent flags.
        finalize_settings(
            &mut s,
            ProgramKind::Fragment,
            OverrideFlag::Off,
            OverrideFlag::Default,
        );
        assert!(!s.optimize);
        assert_eq!(s.inline_threshold, 0);
        assert!(!s.remove_dead_functions);
        assert!(!s.remove_dead_variables);

        assert_eq!(
            module_for_program_kind(ProgramKind::Fragment),
            LoaderModuleKind::Fragment
        );
        assert_eq!(
            module_for_program_kind(ProgramKind::PrivateRuntimeBlender),
            LoaderModuleKind::PrivateRTShader
        );
        assert_eq!(
            module_for_program_kind(ProgramKind::MeshFragment),
            LoaderModuleKind::Public
        );

        assert_eq!(
            program_optimize_plan(true, false, false),
            vec![
                CompilerPass::RunInlinerOnce,
                CompilerPass::EliminateUnreachableCode,
                CompilerPass::LoopEliminateDeadFunctions,
                CompilerPass::LoopEliminateDeadLocalVariables,
                CompilerPass::LoopEliminateDeadGlobalVariables,
            ]
        );
        assert_eq!(
            module_minify_plan(ProgramKind::RuntimeShader, true).first(),
            Some(&CompilerPass::RenamePrivateSymbols)
        );
        assert!(program_finalize_plan(true).contains(&CompilerPass::ValidateIndexingForES2IfNoErrors));
        assert!(!program_finalize_plan(false).contains(&CompilerPass::ValidateIndexingForES2IfNoErrors));
    }

    #[test]
    fn compiler_error_caret_formatting() {
        let src = b"half4 main() {\n\treturn bad_var;\n}\n";
        // "bad_var" starts at offset 23, ends at 30
        assert_eq!(&src[23..30], b"bad_var");
        assert_eq!(compute_line_number(src, true, 23), 2);

        let formatted = format_error_with_source_caret(
            b"unknown identifier 'bad_var'",
            src,
            true,
            true,
            23,
            30,
        );
        let text = String::from_utf8(formatted).unwrap();
        assert_eq!(
            text,
            "error: 2: unknown identifier 'bad_var'\n    return bad_var;\n           ^^^^^^^\n"
        );

        // Long line truncation (> 100 chars before and after)
        let mut long_line = vec![b'a'; 120];
        long_line.extend_from_slice(b"ERR");
        long_line.extend_from_slice(&vec![b'b'; 120]);
        long_line.push(b'\n');
        let long_fmt =
            format_error_with_source_caret(b"boom", &long_line, true, true, 120, 123);
        let long_str = String::from_utf8(long_fmt).unwrap();
        assert!(long_str.contains("..."));
        assert!(long_str.contains("^^^"));

        assert_eq!(format_error_count(0), "");
        assert_eq!(format_error_count(1), "1 error\n");
        assert_eq!(format_error_count(3), "3 errors\n");
    }

    // ========================================================================
    // Inliner Tests
    // ========================================================================

    #[test]
    fn inliner_heuristics_and_cost_filtering() {
        assert!(!over_inline_statement_limit(false, INLINED_STATEMENT_LIMIT - 1));
        assert!(over_inline_statement_limit(false, INLINED_STATEMENT_LIMIT));
        assert!(!over_inline_statement_limit(true, INLINED_STATEMENT_LIMIT + 500));

        let ok_params = [ParamInlineInfo {
            write_count: 0,
            is_out: true,
            is_array: false,
            is_struct: false,
            pad: 0,
        }];
        assert!(is_safe_to_inline(
            50,
            false,
            0,
            true,
            false,
            ReturnComplexity::ScopedReturns,
            &ok_params
        ));

        let bad_out = [ParamInlineInfo {
            write_count: 1,
            is_out: true,
            is_array: false,
            is_struct: false,
            pad: 0,
        }];
        assert!(!is_safe_to_inline(
            50,
            false,
            0,
            true,
            false,
            ReturnComplexity::SingleSafeReturn,
            &bad_out
        ));

        // Early returns cannot be inlined
        assert!(!is_safe_to_inline(
            50,
            false,
            0,
            true,
            false,
            ReturnComplexity::EarlyReturns,
            &[]
        ));

        // Scratch variable decision
        assert!(!argument_needs_scratch_variable(&ArgScratchInfo {
            param_read_count: 1,
            param_write_count: 0,
            arg_is_trivial: false,
            arg_has_side_effects: false,
            pad: [0; 2],
        }));
        assert!(argument_needs_scratch_variable(&ArgScratchInfo {
            param_read_count: 2,
            param_write_count: 0,
            arg_is_trivial: false,
            arg_has_side_effects: false,
            pad: [0; 2],
        }));
        assert!(!argument_needs_scratch_variable(&ArgScratchInfo {
            param_read_count: 2,
            param_write_count: 0,
            arg_is_trivial: true,
            arg_has_side_effects: false,
            pad: [0; 2],
        }));

        // Opaque arg needing scratch rejects candidate
        assert!(!candidate_can_be_inlined(
            true,
            &[ArgScratchInfo {
                param_read_count: 1,
                param_write_count: 1,
                arg_is_trivial: true,
                arg_has_side_effects: false,
                pad: [0; 2],
            }]
        ));

        // Cost filtering: fn 1 (size 30 * 2 = 60 > 50, usage 2) dropped; fn 2 (inline) kept; fn 3 (usage 1) kept
        let cands = [
            CandidateCostInfo {
                func_decl_id: 1,
                func_size: 30,
                func_usage_count: 2,
                is_inline_modifier: false,
                pad: [0; 7],
            },
            CandidateCostInfo {
                func_decl_id: 1,
                func_size: 30,
                func_usage_count: 2,
                is_inline_modifier: false,
                pad: [0; 7],
            },
            CandidateCostInfo {
                func_decl_id: 2,
                func_size: 100,
                func_usage_count: 5,
                is_inline_modifier: true,
                pad: [0; 7],
            },
            CandidateCostInfo {
                func_decl_id: 3,
                func_size: 100,
                func_usage_count: 1,
                is_inline_modifier: false,
                pad: [0; 7],
            },
        ];
        let mut keep = [false; 4];
        filter_candidates_by_cost(&cands, 50, &mut keep);
        assert_eq!(keep, [false, false, true, true]);

        assert!(!needs_result_scratch_variable(
            ReturnComplexity::SingleSafeReturn,
            false
        ));
        assert!(needs_result_scratch_variable(
            ReturnComplexity::ScopedReturns,
            false
        ));
        assert!(!needs_result_scratch_variable(
            ReturnComplexity::ScopedReturns,
            true
        ));
        assert_eq!(
            classify_return_action(true, ReturnComplexity::SingleSafeReturn),
            ReturnInlineAction::ReplaceResultExpr
        );
        assert_eq!(
            classify_return_action(true, ReturnComplexity::ScopedReturns),
            ReturnInlineAction::AssignToResultVar
        );
        assert_eq!(
            classify_return_action(false, ReturnComplexity::ScopedReturns),
            ReturnInlineAction::EmitNop
        );
        assert_eq!(
            classify_call_replacement(false, false),
            CallReplacementAction::ErrorNoReturnValue
        );
        assert_eq!(
            format_missing_return_error("foo"),
            "inliner found non-void function 'foo' that fails to return a value on any path"
        );
        assert_eq!(expected_inlined_stmt_count(2, 5), 8);
        assert!(parent_requires_scoped_block(
            true,
            true,
            StatementKind::If as i32,
            false
        ));
        assert_eq!(find_parent_statement_index(&[false, true, true, false]), 0);
        assert!(!should_visit_binary_rhs(OperatorKind::LogicalAnd));
        assert!(should_visit_binary_rhs(OperatorKind::Plus));
        assert_eq!(resolve_statement_remap(1, &[1, 2], &[2, 3]), 3);
        assert_eq!(
            classify_expr_candidate_visit(types::ExpressionKind::FunctionCall as i32),
            ExprCandidateVisitMode::FunctionCall
        );
    }

    // ========================================================================
    // Parser Tests (with pure-Rust MockHost + mini lexer)
    // ========================================================================

    struct MiniLexer<'a> {
        src: &'a [u8],
        pos: usize,
    }

    impl<'a> MiniLexer<'a> {
        fn new(src: &'a str) -> Self {
            Self {
                src: src.as_bytes(),
                pos: 0,
            }
        }

        fn next_tok(&mut self) -> RawToken {
            let n = self.src.len();
            if self.pos >= n {
                return RawToken {
                    kind: TokenKind::EndOfFile as i32,
                    offset: self.pos as i32,
                    length: 0,
                };
            }
            let start = self.pos;
            let b = self.src[start];
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                while self.pos < n && matches!(self.src[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
                    self.pos += 1;
                }
                return RawToken {
                    kind: TokenKind::Whitespace as i32,
                    offset: start as i32,
                    length: (self.pos - start) as i32,
                };
            }
            if b == b'#' {
                self.pos += 1;
                while self.pos < n && (self.src[self.pos].is_ascii_alphanumeric() || self.src[self.pos] == b'_') {
                    self.pos += 1;
                }
                return RawToken {
                    kind: TokenKind::Directive as i32,
                    offset: start as i32,
                    length: (self.pos - start) as i32,
                };
            }
            if b.is_ascii_digit() || (b == b'.' && start + 1 < n && self.src[start + 1].is_ascii_digit()) {
                let mut is_float = b == b'.';
                self.pos += 1;
                while self.pos < n && (self.src[self.pos].is_ascii_alphanumeric() || self.src[self.pos] == b'.') {
                    if self.src[self.pos] == b'.' {
                        is_float = true;
                    }
                    self.pos += 1;
                }
                let kind = if is_float {
                    TokenKind::FloatLiteral
                } else {
                    TokenKind::IntLiteral
                };
                return RawToken {
                    kind: kind as i32,
                    offset: start as i32,
                    length: (self.pos - start) as i32,
                };
            }
            if b.is_ascii_alphabetic() || b == b'_' || b == b'$' {
                self.pos += 1;
                while self.pos < n && (self.src[self.pos].is_ascii_alphanumeric() || self.src[self.pos] == b'_') {
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.src[start..self.pos]).unwrap();
                let kind = match text {
                    "if" => TokenKind::If,
                    "else" => TokenKind::Else,
                    "for" => TokenKind::For,
                    "while" => TokenKind::While,
                    "do" => TokenKind::Do,
                    "switch" => TokenKind::Switch,
                    "case" => TokenKind::Case,
                    "default" => TokenKind::Default,
                    "break" => TokenKind::Break,
                    "continue" => TokenKind::Continue,
                    "discard" => TokenKind::Discard,
                    "return" => TokenKind::Return,
                    "in" => TokenKind::In,
                    "out" => TokenKind::Out,
                    "inout" => TokenKind::InOut,
                    "uniform" => TokenKind::Uniform,
                    "const" => TokenKind::Const,
                    "layout" => TokenKind::Layout,
                    "struct" => TokenKind::Struct,
                    "true" => TokenKind::TrueLiteral,
                    "false" => TokenKind::FalseLiteral,
                    "goto" => TokenKind::Reserved,
                    _ if text.starts_with('$') => TokenKind::PrivateIdentifier,
                    _ => TokenKind::Identifier,
                };
                return RawToken {
                    kind: kind as i32,
                    offset: start as i32,
                    length: (self.pos - start) as i32,
                };
            }
            self.pos += 1;
            let two = if self.pos < n {
                Some((b, self.src[self.pos]))
            } else {
                None
            };
            let kind = match two {
                Some((b'=', b'=')) => { self.pos += 1; TokenKind::EqEq }
                Some((b'!', b'=')) => { self.pos += 1; TokenKind::Neq }
                Some((b'+', b'+')) => { self.pos += 1; TokenKind::PlusPlus }
                Some((b'-', b'-')) => { self.pos += 1; TokenKind::MinusMinus }
                Some((b'+', b'=')) => { self.pos += 1; TokenKind::PlusEq }
                Some((b'&', b'&')) => { self.pos += 1; TokenKind::LogicalAnd }
                Some((b'|', b'|')) => { self.pos += 1; TokenKind::LogicalOr }
                _ => match b {
                    b'(' => TokenKind::LParen,
                    b')' => TokenKind::RParen,
                    b'{' => TokenKind::LBrace,
                    b'}' => TokenKind::RBrace,
                    b'[' => TokenKind::LBracket,
                    b']' => TokenKind::RBracket,
                    b'.' => TokenKind::Dot,
                    b',' => TokenKind::Comma,
                    b';' => TokenKind::Semicolon,
                    b':' => TokenKind::Colon,
                    b'?' => TokenKind::Question,
                    b'=' => TokenKind::Eq,
                    b'+' => TokenKind::Plus,
                    b'-' => TokenKind::Minus,
                    b'*' => TokenKind::Star,
                    b'/' => TokenKind::Slash,
                    b'<' => TokenKind::Lt,
                    b'>' => TokenKind::Gt,
                    _ => TokenKind::Invalid,
                },
            };
            RawToken {
                kind: kind as i32,
                offset: start as i32,
                length: (self.pos - start) as i32,
            }
        }
    }

    struct MockHost<'a> {
        lexer: MiniLexer<'a>,
        errors: Vec<String>,
        checkpoint_errors: Vec<Vec<String>>,
        version: Version,
        extensions: Vec<(String, String)>,
        swizzles: Vec<String>,
        binary_ops: Vec<OperatorKind>,
        next_handle: usize,
        expr_positions: Vec<FfiPosition>,
        expr_ints: Vec<Option<i64>>,
    }

    impl<'a> MockHost<'a> {
        fn new(src: &'a str) -> Self {
            Self {
                lexer: MiniLexer::new(src),
                errors: Vec::new(),
                checkpoint_errors: Vec::new(),
                version: Version::V100,
                extensions: Vec::new(),
                swizzles: Vec::new(),
                binary_ops: Vec::new(),
                next_handle: 1,
                expr_positions: vec![FfiPosition::INVALID],
                expr_ints: vec![None],
            }
        }

        fn alloc_expr(&mut self, pos: FfiPosition, int_val: Option<i64>) -> ExprHandle {
            let id = self.expr_positions.len();
            self.expr_positions.push(pos);
            self.expr_ints.push(int_val);
            id
        }

        fn alloc_id(&mut self) -> usize {
            let id = self.next_handle;
            self.next_handle += 1;
            id
        }
    }

    impl<'a> ParserHost for MockHost<'a> {
        fn lexer_next(&mut self) -> RawToken { self.lexer.next_tok() }
        fn lexer_checkpoint(&self) -> i32 { self.lexer.pos as i32 }
        fn lexer_rewind(&mut self, offset: i32) { self.lexer.pos = offset as usize; }
        fn report_error(&mut self, _pos: FfiPosition, msg: &[u8]) {
            let s = String::from_utf8_lossy(msg).into_owned();
            if let Some(buf) = self.checkpoint_errors.last_mut() {
                buf.push(s);
            } else {
                self.errors.push(s);
            }
        }
        fn push_checkpoint(&mut self) -> usize {
            self.checkpoint_errors.push(Vec::new());
            self.checkpoint_errors.len()
        }
        fn accept_checkpoint(&mut self, _id: usize) {
            if let Some(buf) = self.checkpoint_errors.pop() {
                for e in buf {
                    self.report_error(FfiPosition::INVALID, e.as_bytes());
                }
            }
        }
        fn rewind_checkpoint(&mut self, _id: usize) {
            self.checkpoint_errors.pop();
        }
        fn set_required_sksl_version(&mut self, version: Version) { self.version = version; }
        fn is_builtin_type(&self, name: &[u8]) -> bool {
            matches!(
                name,
                b"int" | b"float" | b"half" | b"half4" | b"float2" | b"void" | b"bool"
            )
        }
        fn is_type(&self, name: &[u8]) -> bool { self.is_builtin_type(name) }
        fn resolve_type(
            &mut self,
            _pos: FfiPosition,
            _qr: FfiPosition,
            _mods: Option<&mut FfiModifiers>,
            name: &[u8],
        ) -> FfiTypeLookup {
            if self.is_type(name) {
                FfiTypeLookup {
                    type_handle: 100,
                    status: TypeLookupStatus::FoundValidType as i32,
                    is_interface_block: false,
                    is_invalid_type: false,
                    pad: [0; 2],
                }
            } else {
                FfiTypeLookup {
                    type_handle: 99,
                    status: TypeLookupStatus::NoSuchSymbol as i32,
                    is_interface_block: false,
                    is_invalid_type: true,
                    pad: [0; 2],
                }
            }
        }
        fn invalid_type(&self) -> TypeHandle { 99 }
        fn poison_type(&self) -> TypeHandle { 98 }
        fn array_type(&mut self, base: TypeHandle, _c: i32, _p: FfiPosition) -> TypeHandle { base }
        fn unsized_array_type(&mut self, base: TypeHandle, _p: FfiPosition) -> TypeHandle { base }
        fn push_symbol_table(&mut self) -> SymTabHandle { self.alloc_id() }
        fn pop_symbol_table(&mut self) {}
        fn free_symbol_table(&mut self, _s: SymTabHandle) {}
        fn add_decl_params_to_symbol_table(&mut self, _d: FuncDeclHandle, _s: SymTabHandle) {}
        fn add_extension(&mut self, _pos: FfiPosition, name: &[u8], behavior: &[u8]) {
            self.extensions.push((
                String::from_utf8_lossy(name).into_owned(),
                String::from_utf8_lossy(behavior).into_owned(),
            ));
        }
        fn add_modifiers_declaration(&mut self, _mods: &FfiModifiers) -> bool { true }
        fn convert_function_declaration(
            &mut self,
            _pos: FfiPosition,
            _mods: &FfiModifiers,
            _name: &[u8],
            _params: &[VarHandle],
            _start: FfiPosition,
            _ret: TypeHandle,
        ) -> FuncDeclHandle { self.alloc_id() }
        fn add_function_prototype(&mut self, _decl: FuncDeclHandle) -> bool { true }
        fn define_function(&mut self, _pos: FfiPosition, _decl: FuncDeclHandle, _body: StmtHandle) -> bool { true }
        fn add_global_var_declaration(&mut self, _p: FfiPosition, _m: &FfiModifiers, _t: TypeHandle, _np: FfiPosition, _n: &[u8], _i: ExprHandle) {}
        fn convert_local_var_declaration(&mut self, _p: FfiPosition, _m: &FfiModifiers, _t: TypeHandle, _np: FfiPosition, _n: &[u8], _i: ExprHandle) -> StmtHandle { self.alloc_id() }
        fn make_compound_statement(&mut self, _a: StmtHandle, _b: StmtHandle) -> StmtHandle { self.alloc_id() }
        fn convert_struct_definition(&mut self, _p: FfiPosition, _n: &[u8], _f: &[FfiParsedField]) -> TypeHandle { self.alloc_id() }
        fn convert_parameter(&mut self, _p: FfiPosition, _m: &FfiModifiers, _t: TypeHandle, _np: FfiPosition, _n: &[u8], _s: VariableStorage) -> VarHandle { self.alloc_id() }
        fn convert_interface_block(&mut self, _p: FfiPosition, _m: &FfiModifiers, _tn: &[u8], _f: &[FfiParsedField], _in: &[u8], _sz: i64) -> bool { true }
        fn make_nop(&mut self) -> StmtHandle { self.alloc_id() }
        fn statement_or_nop(&mut self, _p: FfiPosition, s: StmtHandle) -> StmtHandle { if s == 0 { self.alloc_id() } else { s } }
        fn make_block(&mut self, _p: FfiPosition, _s: &[StmtHandle], _k: BlockKind, _st: SymTabHandle, _f: bool) -> StmtHandle { self.alloc_id() }
        fn convert_if(&mut self, _p: FfiPosition, _t: ExprHandle, _it: StmtHandle, _if: StmtHandle) -> StmtHandle { self.alloc_id() }
        fn convert_do(&mut self, _p: FfiPosition, _b: StmtHandle, _t: ExprHandle) -> StmtHandle { self.alloc_id() }
        fn convert_while(&mut self, _p: FfiPosition, _t: ExprHandle, _b: StmtHandle) -> StmtHandle { self.alloc_id() }
        fn convert_for(&mut self, _p: FfiPosition, _lp: FfiForLoopPositions, _i: StmtHandle, _t: ExprHandle, _n: ExprHandle, _b: StmtHandle, _st: SymTabHandle) -> StmtHandle { self.alloc_id() }
        fn convert_switch(&mut self, _p: FfiPosition, _v: ExprHandle, _cv: &[ExprHandle], _cb: &[StmtHandle], _st: SymTabHandle) -> StmtHandle { self.alloc_id() }
        fn make_return(&mut self, _p: FfiPosition, _e: ExprHandle) -> StmtHandle { self.alloc_id() }
        fn make_break(&mut self, _p: FfiPosition) -> StmtHandle { self.alloc_id() }
        fn make_continue(&mut self, _p: FfiPosition) -> StmtHandle { self.alloc_id() }
        fn convert_discard(&mut self, _p: FfiPosition) -> StmtHandle { self.alloc_id() }
        fn convert_expression_statement(&mut self, _e: ExprHandle) -> StmtHandle { self.alloc_id() }
        fn make_poison(&mut self, p: FfiPosition) -> ExprHandle { self.alloc_expr(p, None) }
        fn expr_or_poison(&mut self, p: FfiPosition, e: ExprHandle) -> ExprHandle { if e == 0 { self.alloc_expr(p, None) } else { e } }
        fn expr_position(&self, e: ExprHandle) -> FfiPosition { self.expr_positions[e] }
        fn set_expr_position(&mut self, e: ExprHandle, p: FfiPosition) { self.expr_positions[e] = p; }
        fn expr_is_poison(&self, _e: ExprHandle) -> bool { false }
        fn expr_get_constant_int(&self, e: ExprHandle) -> Option<i64> { self.expr_ints[e] }
        fn instantiate_symbol_ref(&mut self, _n: &[u8], p: FfiPosition) -> ExprHandle { self.alloc_expr(p, None) }
        fn make_int_literal(&mut self, p: FfiPosition, v: i64) -> ExprHandle { self.alloc_expr(p, Some(v)) }
        fn make_float_literal(&mut self, p: FfiPosition, _v: f32) -> ExprHandle { self.alloc_expr(p, None) }
        fn make_bool_literal(&mut self, p: FfiPosition, _v: bool) -> ExprHandle { self.alloc_expr(p, None) }
        fn convert_binary(&mut self, p: FfiPosition, _l: ExprHandle, op: OperatorKind, _r: ExprHandle) -> ExprHandle {
            self.binary_ops.push(op);
            self.alloc_expr(p, None)
        }
        fn convert_ternary(&mut self, p: FfiPosition, _t: ExprHandle, _it: ExprHandle, _if: ExprHandle) -> ExprHandle { self.alloc_expr(p, None) }
        fn convert_prefix(&mut self, p: FfiPosition, _op: OperatorKind, _o: ExprHandle) -> ExprHandle { self.alloc_expr(p, None) }
        fn convert_postfix(&mut self, p: FfiPosition, _o: ExprHandle, _op: OperatorKind) -> ExprHandle { self.alloc_expr(p, None) }
        fn convert_index(&mut self, p: FfiPosition, _b: ExprHandle, _i: ExprHandle) -> ExprHandle { self.alloc_expr(p, None) }
        fn convert_swizzle_or_field(&mut self, p: FfiPosition, _b: ExprHandle, mask: &[u8], _mp: FfiPosition) -> ExprHandle {
            self.swizzles.push(String::from_utf8_lossy(mask).into_owned());
            self.alloc_expr(p, None)
        }
        fn convert_call(&mut self, p: FfiPosition, _b: ExprHandle, _a: &[ExprHandle]) -> ExprHandle { self.alloc_expr(p, None) }
        fn free_expr(&mut self, _e: ExprHandle) {}
        fn free_stmt(&mut self, _s: StmtHandle) {}
        fn free_var(&mut self, _v: VarHandle) {}
    }

    #[test]
    fn parser_directives_layout_modifiers_and_expressions() {
        let src = "#version 300\n#extension GL_EXT_test : enable\nlayout(binding = 2, set = 1, origin_upper_left) uniform float u;\nhalf4 main(float2 p) {\n    int x = 1 + 2 * 3;\n    float y = p.01x;\n    for (int i = 0; i < 4; ++i) { if (i == 2) continue; else break; }\n    switch (x) { case 1: break; default: discard; }\n    do { x += 1; } while (x < 10);\n    while (x > 0) { x = x - 1; }\n    float2(1.0, 2.0);\n    return half4(y);\n}\n";
        let mut engine = ParserEngine::new(src.as_bytes(), ProgramKind::Fragment, MockHost::new(src));
        engine.parse_declarations();
        assert!(engine.host.errors.is_empty(), "unexpected errors: {:?}", engine.host.errors);
        assert_eq!(engine.host.version, Version::V300);
        assert_eq!(
            engine.host.extensions,
            vec![("GL_EXT_test".to_string(), "enable".to_string())]
        );
        // First two binary ops: 2 * 3 evaluated before 1 + (2 * 3)
        assert_eq!(&engine.host.binary_ops[..2], &[OperatorKind::Star, OperatorKind::Plus]);
        // Float-literal swizzle `.01x` combined properly!
        assert_eq!(engine.host.swizzles, vec!["01x".to_string()]);
    }

    #[test]
    fn parser_error_diagnostics_and_limits() {
        // Duplicate modifier & duplicate/invalid layout qualifier
        let src = "layout(location = 0, location = 1, bogus) uniform uniform float x;";
        let mut engine = ParserEngine::new(src.as_bytes(), ProgramKind::Fragment, MockHost::new(src));
        engine.parse_declarations();
        assert!(engine
            .host
            .errors
            .iter()
            .any(|e| e == "layout qualifier 'location' appears more than once"));
        assert!(engine
            .host
            .errors
            .iter()
            .any(|e| e == "'bogus' is not a valid layout qualifier"));
        assert!(engine
            .host
            .errors
            .iter()
            .any(|e| e == "'uniform' appears more than once"));

        // Private identifier forbidden in runtime shader
        let src_priv = "float $priv = 1.0;";
        let mut eng_priv = ParserEngine::new(src_priv.as_bytes(), ProgramKind::RuntimeShader, MockHost::new(src_priv));
        eng_priv.parse_declarations();
        assert!(eng_priv.host.errors.iter().any(|e| e == "name '$priv' is reserved"));

        // Reserved keyword error
        let src_res = "float goto = 1.0;";
        let mut eng_res = ParserEngine::new(src_res.as_bytes(), ProgramKind::Fragment, MockHost::new(src_res));
        eng_res.parse_declarations();
        assert!(eng_res.host.errors.iter().any(|e| e == "name 'goto' is reserved"));

        // Max parse depth (> 50 nested parens)
        let deep = format!("void f() {{ {}; }}", "(".repeat(55) + "1" + &")".repeat(55));
        let mut eng_deep = ParserEngine::new(deep.as_bytes(), ProgramKind::Fragment, MockHost::new(&deep));
        eng_deep.parse_declarations();
        assert!(eng_deep
            .host
            .errors
            .iter()
            .any(|e| e == "exceeded max parse depth"));

        // #version must appear first & unsupported version
        let src_ver = "float x;\n#version 100\n";
        let mut eng_ver = ParserEngine::new(src_ver.as_bytes(), ProgramKind::Fragment, MockHost::new(src_ver));
        eng_ver.parse_declarations();
        assert!(eng_ver
            .host
            .errors
            .iter()
            .any(|e| e == "#version directive must appear before anything else"));

        let src_badver = "#version 200\n";
        let mut eng_badver = ParserEngine::new(src_badver.as_bytes(), ProgramKind::Fragment, MockHost::new(src_badver));
        eng_badver.parse_declarations();
        assert!(eng_badver
            .host
            .errors
            .iter()
            .any(|e| e == "unsupported version number"));

        // Struct + Interface block parsing
        let src_sb = "struct S { float a[4]; int b, c; }; uniform MyBlock { float u; } blk;";
        let mut eng_sb = ParserEngine::new(src_sb.as_bytes(), ProgramKind::Fragment, MockHost::new(src_sb));
        eng_sb.parse_declarations();
        assert!(eng_sb.host.errors.is_empty(), "unexpected errors: {:?}", eng_sb.host.errors);

        // Literal parsers & helper functions
        assert_eq!(parse_sksl_int(b"42u"), Some(42));
        assert_eq!(parse_sksl_int(b"0xFFFFFFFF"), Some(0xFFFF_FFFF));
        assert_eq!(parse_sksl_int(b"0x100000000"), None);
        assert_eq!(parse_sksl_float(b"1.5"), Some(1.5));
        assert_eq!(parse_sksl_float(b"1e40"), None);
        assert_eq!(parse_modifier_token(TokenKind::InOut), modifier_flag::IN | modifier_flag::OUT);
        assert_eq!(lookup_layout_qualifier(b"local_size_x"), Some((layout_flag::LOCAL_SIZE_X, true)));
        assert_eq!(range_of_at_least_one_char(5, 5), FfiPosition::range(5, 6));
    }

    #[test]
    fn ffi_struct_size_parity() {
        use std::mem::size_of;
        assert_eq!(size_of::<SlotValue>(), 16);
        assert_eq!(size_of::<FoldOperand>(), 48);
        assert_eq!(size_of::<ConstantFoldInput>(), 128);
        assert_eq!(size_of::<ConstantFoldResult>(), 152);
        assert_eq!(size_of::<FinalizedSettings>(), 8);
        assert_eq!(size_of::<ParamInlineInfo>(), 8);
        assert_eq!(size_of::<ArgScratchInfo>(), 12);
        assert_eq!(size_of::<CandidateCostInfo>(), 24);
        assert_eq!(size_of::<RawToken>(), 12);
        assert_eq!(size_of::<FfiPosition>(), 8);
        assert_eq!(size_of::<types::FfiLayout>(), 52);
        assert_eq!(size_of::<FfiModifiers>(), 64);
        assert_eq!(size_of::<FfiParsedField>(), 72 + size_of::<usize>());
        assert_eq!(size_of::<FfiForLoopPositions>(), 24);
        assert_eq!(size_of::<FfiTypeLookup>(), size_of::<usize>() + 8);
    }
}
