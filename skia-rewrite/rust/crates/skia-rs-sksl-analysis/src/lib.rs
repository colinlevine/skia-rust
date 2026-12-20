//! Safe Rust implementation of SkSL static analysis passes (Phase 3 Module P3.5).
//!
//! Replaces `src/sksl/SkSLAnalysis.cpp` and all 17 `src/sksl/analysis/*.cpp` passes.
//! Zero `unsafe` code and zero external crates.io dependencies.

#![forbid(unsafe_code)]

pub mod control_flow;
pub mod expr_predicates;
pub mod finalization;
pub mod loop_unroll;
pub mod program_structure;
pub mod program_usage;
pub mod specialization;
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
    use crate::control_flow::*;
    use crate::expr_predicates::*;
    use crate::finalization::*;
    use crate::loop_unroll::*;
    use crate::program_structure::*;
    use crate::program_usage::*;
    use crate::specialization::*;
    use crate::types::*;

    // ------------------------------------------------------------------------
    // Helpers to construct flat arenas in tests
    // ------------------------------------------------------------------------

    struct StmtBuilder {
        nodes: Vec<StmtNode>,
        children: Vec<u32>,
    }

    impl StmtBuilder {
        fn new() -> Self {
            Self {
                nodes: Vec::new(),
                children: Vec::new(),
            }
        }

        fn add(&mut self, kind: StatementKind, kids: &[u32], is_scope: bool, is_default: bool) -> u32 {
            let first_child = self.children.len() as u32;
            self.children.extend_from_slice(kids);
            let idx = self.nodes.len() as u32;
            self.nodes.push(StmtNode {
                kind: kind as i32,
                is_scope,
                is_default,
                _pad: [0; 2],
                first_child,
                child_count: kids.len() as u32,
            });
            idx
        }

        fn leaf(&mut self, kind: StatementKind) -> u32 {
            self.add(kind, &[], false, false)
        }

        fn block(&mut self, kids: &[u32], is_scope: bool) -> u32 {
            self.add(StatementKind::Block, kids, is_scope, false)
        }

        fn switch_case(&mut self, stmt: u32, is_default: bool) -> u32 {
            self.add(StatementKind::SwitchCase, &[stmt], false, is_default)
        }

        fn switch_stmt(&mut self, cases: &[u32]) -> u32 {
            let cb = self.block(cases, true);
            self.add(StatementKind::Switch, &[cb], false, false)
        }
    }

    struct ExprBuilder {
        nodes: Vec<ExprNode>,
        children: Vec<u32>,
    }

    impl ExprBuilder {
        fn new() -> Self {
            Self {
                nodes: Vec::new(),
                children: Vec::new(),
            }
        }

        fn add(&mut self, mut node: ExprNode, kids: &[u32]) -> u32 {
            node.first_child = self.children.len() as u32;
            node.child_count = kids.len() as u32;
            self.children.extend_from_slice(kids);
            let idx = self.nodes.len() as u32;
            self.nodes.push(node);
            idx
        }

        fn int_lit(&mut self, val: f64, type_id: usize) -> u32 {
            self.add(
                ExprNode {
                    kind: ExpressionKind::Literal as i32,
                    literal_value: val,
                    is_int_literal: true,
                    type_slot_count: 1,
                    type_key: TypeKey {
                        resolved_id: type_id,
                        array_columns: 0,
                        is_array: false,
                        _pad: [0; 3],
                    },
                    ..Default::default()
                },
                &[],
            )
        }

        fn var_ref(
            &mut self,
            var_id: usize,
            modifier_flags: i32,
            storage: VariableStorage,
            type_id: usize,
        ) -> u32 {
            self.add(
                ExprNode {
                    kind: ExpressionKind::VariableReference as i32,
                    var_id,
                    modifier_flags,
                    var_storage: storage as i8,
                    type_slot_count: 1,
                    type_key: TypeKey {
                        resolved_id: type_id,
                        array_columns: 0,
                        is_array: false,
                        _pad: [0; 3],
                    },
                    ..Default::default()
                },
                &[],
            )
        }
    }

    // ------------------------------------------------------------------------
    // 1. Control flow tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_can_exit_without_returning_value() {
        // Void function never fails.
        let mut b = StmtBuilder::new();
        let nop = b.leaf(StatementKind::Nop);
        assert!(!can_exit_without_returning_value(true, &b.nodes, &b.children, nop));
        assert!(can_exit_without_returning_value(false, &b.nodes, &b.children, nop));

        // If-else where both branches return -> cannot exit without returning.
        let r1 = b.leaf(StatementKind::Return);
        let r2 = b.leaf(StatementKind::Return);
        let if_both = b.add(StatementKind::If, &[r1, r2], false, false);
        assert!(!can_exit_without_returning_value(false, &b.nodes, &b.children, if_both));

        // If without else -> can exit without returning.
        let if_one = b.add(StatementKind::If, &[r1], false, false);
        assert!(can_exit_without_returning_value(false, &b.nodes, &b.children, if_one));

        // Switch with fallthrough into default return -> cannot exit without returning.
        let c1 = b.switch_case(nop, false);
        let c2 = b.switch_case(r1, true);
        let sw_ok = b.switch_stmt(&[c1, c2]);
        assert!(!can_exit_without_returning_value(false, &b.nodes, &b.children, sw_ok));

        // Switch with break in one case -> can exit without returning.
        let brk = b.leaf(StatementKind::Break);
        let c_brk = b.switch_case(brk, false);
        let sw_brk = b.switch_stmt(&[c_brk, c2]);
        assert!(can_exit_without_returning_value(false, &b.nodes, &b.children, sw_brk));

        // Switch without default -> can exit without returning.
        let c_ret_non_default = b.switch_case(r1, false);
        let sw_nodef = b.switch_stmt(&[c_ret_non_default]);
        assert!(can_exit_without_returning_value(false, &b.nodes, &b.children, sw_nodef));

        // For loop whose body always returns (even with initializer) -> cannot exit.
        let init = b.leaf(StatementKind::VarDeclaration);
        let for_ret = b.add(StatementKind::For, &[init, r1], false, false);
        assert!(!can_exit_without_returning_value(false, &b.nodes, &b.children, for_ret));
    }

    #[test]
    fn test_get_loop_control_flow_info() {
        let mut b = StmtBuilder::new();
        let brk = b.leaf(StatementKind::Break);
        let cont = b.leaf(StatementKind::Continue);
        let ret = b.leaf(StatementKind::Return);

        // Nested for absorbs break/continue, but NOT return!
        let inner_body = b.block(&[brk, cont, ret], true);
        let inner_for = b.add(StatementKind::For, &[inner_body], false, false);
        let info = get_loop_control_flow_info(&b.nodes, &b.children, inner_for);
        assert_eq!(
            info,
            LoopControlFlowInfo {
                has_continue: false,
                has_break: false,
                has_return: true,
            }
        );

        // Top-level block with break + continue -> both true.
        let outer = b.block(&[brk, cont], true);
        let info2 = get_loop_control_flow_info(&b.nodes, &b.children, outer);
        assert_eq!(
            info2,
            LoopControlFlowInfo {
                has_continue: true,
                has_break: true,
                has_return: false,
            }
        );
    }

    #[test]
    fn test_switch_case_contains_exit() {
        let mut b = StmtBuilder::new();
        let brk = b.leaf(StatementKind::Break);
        let cont = b.leaf(StatementKind::Continue);
        let ret = b.leaf(StatementKind::Return);

        // Direct break in case: unconditional = true, conditional = false.
        let sc_brk = b.switch_case(brk, false);
        assert!(switch_case_contains_exit(&b.nodes, &b.children, sc_brk, false));
        assert!(!switch_case_contains_exit(&b.nodes, &b.children, sc_brk, true));

        // Conditional break inside `if`: unconditional = false, conditional = true.
        let if_brk = b.add(StatementKind::If, &[brk], false, false);
        let sc_if_brk = b.switch_case(if_brk, false);
        assert!(!switch_case_contains_exit(&b.nodes, &b.children, sc_if_brk, false));
        assert!(switch_case_contains_exit(&b.nodes, &b.children, sc_if_brk, true));

        // Break/continue inside inner `for` do NOT escape the switch, but `return` does (conditionally).
        let brk_cont_blk = b.block(&[brk, cont], true);
        let for_brk_cont = b.add(StatementKind::For, &[brk_cont_blk], false, false);
        assert!(!switch_case_contains_exit(&b.nodes, &b.children, for_brk_cont, false));
        assert!(!switch_case_contains_exit(&b.nodes, &b.children, for_brk_cont, true));

        let for_ret = b.add(StatementKind::For, &[ret], false, false);
        assert!(!switch_case_contains_exit(&b.nodes, &b.children, for_ret, false));
        assert!(switch_case_contains_exit(&b.nodes, &b.children, for_ret, true));
    }

    #[test]
    fn test_get_return_complexity() {
        // Single return at end of function block -> kSingleSafeReturn.
        let mut b = StmtBuilder::new();
        let nop = b.leaf(StatementKind::Nop);
        let ret = b.leaf(StatementKind::Return);
        let body = b.block(&[nop, ret], true);
        assert_eq!(
            get_return_complexity(&b.nodes, &b.children, body),
            ReturnComplexity::SingleSafeReturn
        );

        // Return in both branches of final if/else -> kScopedReturns.
        let r1 = b.leaf(StatementKind::Return);
        let r2 = b.leaf(StatementKind::Return);
        let if_end = b.add(StatementKind::If, &[r1, r2], false, false);
        let body_scoped = b.block(&[if_end], true);
        assert_eq!(
            get_return_complexity(&b.nodes, &b.children, body_scoped),
            ReturnComplexity::ScopedReturns
        );

        // Early return before another statement -> kEarlyReturns.
        let early_body = b.block(&[r1, nop, r2], true);
        assert_eq!(
            get_return_complexity(&b.nodes, &b.children, early_body),
            ReturnComplexity::EarlyReturns
        );

        // Single return inside nested scoped block with a var decl -> kScopedReturns.
        let vd = b.leaf(StatementKind::VarDeclaration);
        let inner = b.block(&[vd, r1], true);
        let outer = b.block(&[inner], true);
        assert_eq!(
            get_return_complexity(&b.nodes, &b.children, outer),
            ReturnComplexity::ScopedReturns
        );
    }

    // ------------------------------------------------------------------------
    // 2. Loop unroll tests
    // ------------------------------------------------------------------------

    fn make_valid_int_loop(start: f64, end: f64, op: OperatorKind, delta: f64) -> LoopUnrollInput {
        LoopUnrollInput {
            loop_termination_limit: DEFAULT_LOOP_TERMINATION_LIMIT,
            has_init: true,
            init_is_var_decl: true,
            init_base_type_is_number: true,
            init_base_type_is_integer: true,
            init_base_type_is_float: false,
            init_has_value: true,
            init_const_ok: true,
            init_array_size: 0,
            init_const_value: start,
            has_test: true,
            test_is_binary: true,
            test_left_is_loop_index: true,
            test_op: op as u8,
            test_right_const_ok: true,
            test_right_const_value: end,
            has_next: true,
            next_target_is_loop_index: true,
            next_op: OperatorKind::PlusEq as u8,
            next_right_const_ok: true,
            next_kind: ExpressionKind::Binary as i32,
            next_right_const_value: delta,
            body_writes_to_index: false,
            index_component_is_float: false,
            ..Default::default()
        }
    }

    #[test]
    fn test_loop_unroll_int_and_float_math() {
        // for (int i = 0; i < 10; i += 2) -> 5 iterations
        let res = analyze_loop_unroll(&make_valid_int_loop(0.0, 10.0, OperatorKind::Lt, 2.0));
        assert!(res.ok);
        assert_eq!(res.count, 5);
        assert_eq!(res.start, 0.0);
        assert_eq!(res.delta, 2.0);

        // for (int i = 0; i <= 10; i += 2) -> 6 iterations
        let res = analyze_loop_unroll(&make_valid_int_loop(0.0, 10.0, OperatorKind::LtEq, 2.0));
        assert!(res.ok);
        assert_eq!(res.count, 6);

        // for (int i = 10; i > 0; i += -3) -> 4 iterations (10, 7, 4, 1)
        let res = analyze_loop_unroll(&make_valid_int_loop(10.0, 0.0, OperatorKind::Gt, -3.0));
        assert!(res.ok);
        assert_eq!(res.count, 4);

        // for (int i = 0; i != 10; i += 3) -> never hits 10 -> fails termination limit!
        let res = analyze_loop_unroll(&make_valid_int_loop(0.0, 10.0, OperatorKind::Neq, 3.0));
        assert!(!res.ok);
        assert_eq!(res.error_code, LoopUnrollErrorCode::ExceedsTerminationLimit as i32);

        // for (int i = 0; i != 10; i += 2) -> 5 iterations
        let res = analyze_loop_unroll(&make_valid_int_loop(0.0, 10.0, OperatorKind::Neq, 2.0));
        assert!(res.ok);
        assert_eq!(res.count, 5);

        // Float `!=` loop rewrites to `<` or `>`
        let mut fl = make_valid_int_loop(1.0, 0.0, OperatorKind::Neq, -0.25);
        fl.init_base_type_is_integer = false;
        fl.init_base_type_is_float = true;
        fl.index_component_is_float = true;
        let res = analyze_loop_unroll(&fl);
        assert!(res.ok);
        assert_eq!(res.count, 4);
        assert_eq!(res.rewrite_neq_op, OperatorKind::Gt as u8);

        // Integer overflow detection: for (int i = 2147483640; i < 2147483647; i += 10)
        let res = analyze_loop_unroll(&make_valid_int_loop(
            2147483640.0,
            2147483647.0,
            OperatorKind::Lt,
            10.0,
        ));
        assert!(!res.ok);
        assert_eq!(res.error_code, LoopUnrollErrorCode::ExceedsTerminationLimit as i32);

        // Body writes to index -> exact error message
        let mut bw = make_valid_int_loop(0.0, 5.0, OperatorKind::Lt, 1.0);
        bw.body_writes_to_index = true;
        let res = analyze_loop_unroll(&bw);
        assert!(!res.ok);
        assert_eq!(
            LoopUnrollErrorCode::from_raw(res.error_code).unwrap().message(),
            "loop index must not be modified within body of the loop"
        );
    }

    // ------------------------------------------------------------------------
    // 3. Program structure (call-graph cycle & depth) tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_check_program_structure_cycle_and_depth() {
        // Cycle: main -> a -> b -> a
        let funcs = [
            CallGraphFunction {
                description: "void main()",
                callees: &[1],
            },
            CallGraphFunction {
                description: "void a()",
                callees: &[2],
            },
            CallGraphFunction {
                description: "void b()",
                callees: &[1],
            },
        ];
        let errs = check_program_structure(&funcs, &[0, 1, 2]);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].func_index, 1);
        assert_eq!(
            errs[0].message,
            "potential recursion (function call cycle) not allowed:\n\tvoid a()\n\tvoid b()\n\tvoid a()"
        );

        // Chain of 51 functions exceeds depth limit (50).
        let descs: Vec<String> = (0..51).map(|i| format!("void f{}()", i)).collect();
        let callee_vecs: Vec<Vec<u32>> = (0..51)
            .map(|i| if i < 50 { vec![(i + 1) as u32] } else { vec![] })
            .collect();
        let chain: Vec<CallGraphFunction<'_>> = (0..51)
            .map(|i| CallGraphFunction {
                description: &descs[i],
                callees: &callee_vecs[i],
            })
            .collect();
        let errs = check_program_structure(&chain, &[0]);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].func_index, 50);
        assert!(errs[0].message.starts_with("exceeded max function call depth:\n\tvoid f0()"));
        assert!(errs[0].message.ends_with("\n\tvoid f50()"));
    }

    // ------------------------------------------------------------------------
    // 4. Finalization & symbol table correctness tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_finalization_checks() {
        let events = [
            FinalizationEvent::GlobalVar {
                pos_index: 1,
                name: "big",
                slot_count: 100_000,
            },
            FinalizationEvent::InterfaceBlock {
                pos_index: 2,
                set: 0,
                binding: 1,
            },
            FinalizationEvent::InterfaceBlock {
                pos_index: 3,
                set: 0,
                binding: 1,
            },
            FinalizationEvent::FunctionOutParamCheck {
                pos_index: 4,
                func_name: "foo",
                param_name: "x",
                modifier_flags: modifier_flag::OUT,
                write_count: 0,
            },
            FinalizationEvent::Expression {
                pos_index: 5,
                kind: ExpressionKind::FunctionCall as i32,
                call_is_builtin_or_defined: false,
                call_description: "void missing()",
                type_is_invalid: false,
            },
        ];

        let errs = do_finalization_checks(ProgramKind::RuntimeShader, &events);
        assert_eq!(errs.len(), 4);
        assert_eq!(errs[0].message, "global variable 'big' exceeds the size limit");
        assert_eq!(errs[1].message, "layout(set=0, binding=1) has already been defined");
        assert_eq!(
            errs[2].message,
            "function 'foo' never assigns a value to out parameter 'x'"
        );
        assert_eq!(errs[3].message, "function 'void missing()' is not defined");

        // Compute shader missing workgroup size
        let comp_errs = do_finalization_checks(ProgramKind::Compute, &[]);
        assert_eq!(comp_errs.len(), 1);
        assert_eq!(comp_errs[0].pos_index, EMPTY_POS_INDEX);
        assert_eq!(
            comp_errs[0].message,
            "compute programs must specify a workgroup size"
        );
    }

    #[test]
    fn test_symbol_table_correctness() {
        let root = [100usize];
        let inner = [200usize];
        let events = [
            SymbolTableCheckEvent::CheckVarDecl {
                pos_index: 1,
                var_id: 100,
                var_name: "ok_root",
            },
            SymbolTableCheckEvent::PushScope { symbol_ids: &inner },
            SymbolTableCheckEvent::CheckVarDecl {
                pos_index: 2,
                var_id: 100,
                var_name: "wrong_scope",
            },
            SymbolTableCheckEvent::PopScope,
        ];
        let errs = check_symbol_table_correctness(&root, &events);
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].pos_index, 2);
        assert_eq!(
            errs[0].message,
            "internal error (variable 'wrong_scope' is incorrectly scoped)"
        );
    }

    // ------------------------------------------------------------------------
    // 5. Expression predicate tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_expression_predicates() {
        let mut eb = ExprBuilder::new();
        let lit1 = eb.int_lit(42.0, 1);
        let lit2 = eb.int_lit(42.0, 1);
        let const_var = eb.var_ref(10, modifier_flag::CONST, VariableStorage::Local, 1);
        let uniform_var = eb.var_ref(11, modifier_flag::UNIFORM, VariableStorage::Global, 1);
        let plain_var = eb.var_ref(12, modifier_flag::NONE, VariableStorage::Local, 1);
        let assign_expr = eb.add(
            ExprNode {
                kind: ExpressionKind::Binary as i32,
                op: OperatorKind::Eq as u8,
                ..Default::default()
            },
            &[plain_var, lit1],
        );

        assert!(!has_side_effects(&eb.nodes, &eb.children, lit1));
        assert!(has_side_effects(&eb.nodes, &eb.children, assign_expr));

        assert!(is_compile_time_constant(&eb.nodes, &eb.children, lit1));
        assert!(!is_compile_time_constant(&eb.nodes, &eb.children, const_var));

        assert!(is_constant_expression(&eb.nodes, &eb.children, const_var, None));
        assert!(!is_constant_expression(&eb.nodes, &eb.children, uniform_var, None));

        assert!(is_dynamically_uniform_expression(&eb.nodes, &eb.children, uniform_var));
        assert!(!is_dynamically_uniform_expression(&eb.nodes, &eb.children, plain_var));

        assert!(is_same_expression_tree(
            &eb.nodes,
            &eb.children,
            lit1,
            &eb.nodes,
            &eb.children,
            lit2
        ));
        assert!(!is_same_expression_tree(
            &eb.nodes,
            &eb.children,
            lit1,
            &eb.nodes,
            &eb.children,
            plain_var
        ));

        // IsTrivialExpression: literal, var, constant index are trivial; assignment is not.
        let idx_const = eb.add(
            ExprNode {
                kind: ExpressionKind::Index as i32,
                ..Default::default()
            },
            &[plain_var, lit1],
        );
        assert!(is_trivial_expression(&eb.nodes, &eb.children, idx_const));
        assert!(!is_trivial_expression(&eb.nodes, &eb.children, assign_expr));

        // IsAssignable: duplicate swizzle + const var produces BOTH errors!
        let bad_swiz = eb.add(
            ExprNode {
                kind: ExpressionKind::Swizzle as i32,
                swizzle_len: 2,
                swizzle_comps: [0, 0, 0, 0],
                ..Default::default()
            },
            &[const_var],
        );
        let assign_res = analyze_is_assignable(&eb.nodes, &eb.children, bad_swiz);
        assert!(!assign_res.ok);
        assert_eq!(assign_res.errors.len(), 2);
        assert_eq!(assign_res.errors[0].kind, AssignableErrorKind::SwizzleDuplicate as i32);
        assert_eq!(assign_res.errors[1].kind, AssignableErrorKind::ImmutableVariable as i32);
    }

    // ------------------------------------------------------------------------
    // 6. ProgramUsage delta & equality tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_program_usage_deltas_and_equality() {
        let events = [
            UsageEvent {
                id: 1,
                count: 1,
                kind: UsageEventKind::VarDecl as i8,
                ref_kind: 0,
                has_init_value: true,
                _pad: 0,
            },
            UsageEvent {
                id: 1,
                count: 1,
                kind: UsageEventKind::VariableRef as i8,
                ref_kind: VariableRefKind::ReadWrite as i8,
                has_init_value: false,
                _pad: 0,
            },
            UsageEvent {
                id: 99,
                count: 0, // 0 is treated as 1
                kind: UsageEventKind::FunctionCall as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            },
        ];

        let mut u1 = ProgramUsageState::default();
        u1.apply_events(&events, 1);
        assert_eq!(
            u1.get_var(1),
            Some(VariableCounts {
                var_exists: 1,
                read: 1,
                write: 2,
            })
        );
        assert_eq!(u1.get_call(99), 1);
        assert!(!is_variable_dead(0, false, true, u1.get_var(1).unwrap()));

        // Removing the same events zeroes counts; empty ProgramUsageState still equals it!
        u1.apply_events(&events, -1);
        let empty = ProgramUsageState::default();
        assert!(u1.equals(&empty));
        assert!(is_variable_dead(
            0,
            false,
            true,
            VariableCounts {
                var_exists: 1,
                read: 0,
                write: 1,
            }
        ));
        assert!(!is_variable_dead(
            modifier_flag::UNIFORM,
            false,
            false,
            VariableCounts::default()
        ));
    }

    #[test]
    fn test_program_usage_weighted_and_small_batch_fast_path() {
        let weighted = [
            UsageEvent {
                id: 10,
                count: 43_663,
                kind: UsageEventKind::FunctionCall as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            },
            UsageEvent {
                id: 20,
                count: 43_668,
                kind: UsageEventKind::StructUse as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            },
            UsageEvent {
                id: 21,
                count: 4_192_224,
                kind: UsageEventKind::StructUse as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            },
            UsageEvent {
                id: 20,
                count: 2,
                kind: UsageEventKind::StructUse as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            },
        ];

        let mut got_calls = Vec::new();
        let mut got_structs = Vec::new();
        crate::program_usage::compute_usage_deltas_with(&weighted, 1, |vars, calls, structs| {
            assert!(vars.is_empty());
            got_calls.extend_from_slice(calls);
            got_structs.extend_from_slice(structs);
        });
        assert_eq!(got_calls.len(), 1);
        assert_eq!(got_calls[0].symbol_id, 10);
        assert_eq!(got_calls[0].count_delta, 43_663);

        let mut struct_map = std::collections::HashMap::new();
        for s in got_structs {
            struct_map.insert(s.symbol_id, s.count_delta);
        }
        assert_eq!(struct_map.get(&20), Some(&43_670));
        assert_eq!(struct_map.get(&21), Some(&4_192_224));

        // Verify negative delta (remove) matches positive delta cancellation.
        let mut state = ProgramUsageState::default();
        state.apply_events(&weighted, 1);
        assert_eq!(state.get_call(10), 43_663);
        assert_eq!(state.get_struct(20), 43_670);
        assert_eq!(state.get_struct(21), 4_192_224);
        state.apply_events(&weighted, -1);
        assert!(state.equals(&ProgramUsageState::default()));

        // Verify large batch (>16) produces identical totals via compute_usage_deltas_with.
        let mut large = Vec::new();
        for i in 0..32usize {
            large.push(UsageEvent {
                id: (i % 5) + 1,
                count: 3,
                kind: UsageEventKind::StructUse as i8,
                ref_kind: 0,
                has_init_value: false,
                _pad: 0,
            });
        }
        let expected = compute_usage_deltas(&large, 1);
        let mut actual_map = std::collections::HashMap::new();
        crate::program_usage::compute_usage_deltas_with(&large, 1, |_, _, structs| {
            for s in structs {
                actual_map.insert(s.symbol_id, s.count_delta);
            }
        });
        assert_eq!(actual_map.len(), expected.structs.len());
        for s in expected.structs {
            assert_eq!(actual_map.get(&s.symbol_id), Some(&s.count_delta));
        }
    }

    // ------------------------------------------------------------------------
    // 7. Specialization propagation tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_specialization_transitive_propagation() {
        let uniform_type = TypeKey {
            resolved_id: 500,
            array_columns: 0,
            is_array: false,
            _pad: [0; 3],
        };
        let u1_expr = SpecializedExpr {
            expr_ptr: 0x1001,
            type_key: uniform_type,
            base_type_key: TypeKey::default(),
            var_id: 1001,
            field_index: 0,
            is_field_access: false,
            _pad: [0; 3],
        };
        let u2_expr = SpecializedExpr {
            expr_ptr: 0x1002,
            type_key: uniform_type,
            base_type_key: TypeKey::default(),
            var_id: 1002,
            field_index: 0,
            is_field_access: false,
            _pad: [0; 3],
        };
        let param_a_expr = SpecializedExpr {
            expr_ptr: 0x2001,
            type_key: uniform_type,
            base_type_key: TypeKey::default(),
            var_id: 2001, // param of foo
            field_index: 0,
            is_field_access: false,
            _pad: [0; 3],
        };

        // main calls foo(u1) and foo(u2); foo(p_foo) calls bar(p_foo); unused(p_unused) has matching param.
        let funcs = [
            SpecFunction {
                decl_ptr: 1, // main
                first_call: 0,
                call_count: 2,
                is_main: true,
                has_any_matching_param: false,
                _pad: [0; 6],
            },
            SpecFunction {
                decl_ptr: 2, // foo
                first_call: 2,
                call_count: 1,
                is_main: false,
                has_any_matching_param: true,
                _pad: [0; 6],
            },
            SpecFunction {
                decl_ptr: 3, // bar
                first_call: 3,
                call_count: 0,
                is_main: false,
                has_any_matching_param: true,
                _pad: [0; 6],
            },
            SpecFunction {
                decl_ptr: 4, // unused
                first_call: 3,
                call_count: 0,
                is_main: false,
                has_any_matching_param: true,
                _pad: [0; 6],
            },
        ];

        let calls = [
            SpecCallSite {
                call_stable_ptr: 10, // main -> foo(u1)
                callee_func_idx: 1,
                first_arg: 0,
                arg_count: 1,
                _pad: 0,
            },
            SpecCallSite {
                call_stable_ptr: 11, // main -> foo(u2)
                callee_func_idx: 1,
                first_arg: 1,
                arg_count: 1,
                _pad: 0,
            },
            SpecCallSite {
                call_stable_ptr: 12, // foo -> bar(p_foo)
                callee_func_idx: 2,
                first_arg: 2,
                arg_count: 1,
                _pad: 0,
            },
        ];

        let args = [
            SpecCallArg {
                expr: u1_expr,
                param_var_id: 2001,
                arg_base_storage: VariableStorage::Global as i8,
                is_eligible_arg: true,
                param_matches: true,
                _pad: [0; 5],
            },
            SpecCallArg {
                expr: u2_expr,
                param_var_id: 2001,
                arg_base_storage: VariableStorage::Global as i8,
                is_eligible_arg: true,
                param_matches: true,
                _pad: [0; 5],
            },
            SpecCallArg {
                expr: param_a_expr,
                param_var_id: 3001,
                arg_base_storage: VariableStorage::Parameter as i8,
                is_eligible_arg: true,
                param_matches: true,
                _pad: [0; 5],
            },
        ];

        let out = find_functions_to_specialize(&funcs, &calls, &args).unwrap();

        // Unused function must still appear in specialization map with count 0.
        let unused_pos = out.map_func_decls.iter().position(|&d| d == 4).unwrap();
        assert_eq!(out.map_func_spec_counts[unused_pos], 0);

        // foo and bar should each have 2 specializations (0 -> u1, 1 -> u2).
        let foo_pos = out.map_func_decls.iter().position(|&d| d == 2).unwrap();
        let bar_pos = out.map_func_decls.iter().position(|&d| d == 3).unwrap();
        assert_eq!(out.map_func_spec_counts[foo_pos], 2);
        assert_eq!(out.map_func_spec_counts[bar_pos], 2);

        // Call site 12 (foo -> bar) maps parent 0 -> 0 and parent 1 -> 1.
        assert_eq!(find_specialization_index_for_call(&out.call_map_entries, 12, 0), 0);
        assert_eq!(find_specialization_index_for_call(&out.call_map_entries, 12, 1), 1);
        assert_eq!(
            find_specialization_index_for_call(&out.call_map_entries, 12, UNSPECIALIZED),
            UNSPECIALIZED
        );
    }

    #[test]
    fn test_validate_indexing_es2_and_sample_usage_and_alpha() {
        // ES2 indexing: loop index is valid inside loop, invalid after pop!
        let mut eb = ExprBuilder::new();
        let loop_var_expr = eb.var_ref(77, modifier_flag::NONE, VariableStorage::Local, 1);
        let events_ok = [
            Es2IndexEvent {
                var_id: 77,
                kind: Es2IndexEventKind::PushLoopVar as i32,
                expr_root: 0,
                pos_index: 0,
                _pad: 0,
            },
            Es2IndexEvent {
                var_id: 0,
                kind: Es2IndexEventKind::CheckIndexExpr as i32,
                expr_root: loop_var_expr,
                pos_index: 5,
                _pad: 0,
            },
            Es2IndexEvent {
                var_id: 77,
                kind: Es2IndexEventKind::PopLoopVar as i32,
                expr_root: 0,
                pos_index: 0,
                _pad: 0,
            },
        ];
        assert_eq!(validate_indexing_for_es2(&events_ok, &eb.nodes, &eb.children), None);

        let events_bad = [
            events_ok[0],
            events_ok[2],
            Es2IndexEvent {
                var_id: 0,
                kind: Es2IndexEventKind::CheckIndexExpr as i32,
                expr_root: loop_var_expr,
                pos_index: 9,
                _pad: 0,
            },
        ];
        assert_eq!(validate_indexing_for_es2(&events_bad, &eb.nodes, &eb.children), Some(9));

        // SampleUsage merge: PassThrough + elided coord when writesToSampleCoords == false
        let su_events = [
            SampleUsageEvent {
                kind: SampleUsageEventKind::ChildCall as i32,
                first_arg_is_float2: true,
                first_arg_is_main_coords: true,
                _pad: [0; 2],
            },
            SampleUsageEvent {
                kind: SampleUsageEventKind::ChildCall as i32,
                first_arg_is_float2: false,
                first_arg_is_main_coords: false,
                _pad: [0; 2],
            },
        ];
        let su_res = compute_sample_usage(&su_events, false);
        assert_eq!(su_res.kind, SampleUsageKind::PassThrough as i32);
        assert_eq!(su_res.elided_sample_coord_count, 1);

        let su_res2 = compute_sample_usage(&su_events, true);
        assert_eq!(su_res2.kind, SampleUsageKind::Explicit as i32);
        assert_eq!(su_res2.elided_sample_coord_count, 0);

        // ReturnsInputAlpha: `return half4(1, 0, 0, input.a)` -> true
        let mut eb2 = ExprBuilder::new();
        let inp = eb2.var_ref(42, modifier_flag::NONE, VariableStorage::Parameter, 10);
        let swiz_a = eb2.add(
            ExprNode {
                kind: ExpressionKind::Swizzle as i32,
                swizzle_len: 1,
                swizzle_comps: [3, 0, 0, 0],
                ..Default::default()
            },
            &[inp],
        );
        let one = eb2.int_lit(1.0, 1);
        let ctor = eb2.add(
            ExprNode {
                kind: ExpressionKind::ConstructorCompound as i32,
                ..Default::default()
            },
            &[one, swiz_a],
        );
        assert!(returns_input_alpha(
            1,
            4,
            true,
            0,
            42,
            &[ctor],
            &eb2.nodes,
            &eb2.children
        ));
        assert!(!returns_input_alpha(
            1,
            4,
            true,
            1,
            42,
            &[ctor],
            &eb2.nodes,
            &eb2.children
        ));

        // ReturnsOpaqueColor
        assert!(returns_opaque_color(&[ReturnOpaqueSite {
            const_val3: 1.0,
            slot_count: 4,
            has_expr: true,
            has_const_val3: true,
            _pad: [0; 2],
        }]));
        assert!(!returns_opaque_color(&[ReturnOpaqueSite {
            const_val3: 0.5,
            slot_count: 4,
            has_expr: true,
            has_const_val3: true,
            _pad: [0; 2],
        }]));

        // DetectVarDeclarationWithoutScope
        assert!(detect_var_declaration_without_scope(
            StatementKind::VarDeclaration as i32,
            false,
            false,
            false
        ));
        assert!(detect_var_declaration_without_scope(
            StatementKind::Block as i32,
            false,
            false,
            true
        ));
        assert!(!detect_var_declaration_without_scope(
            StatementKind::Block as i32,
            true,
            false,
            true
        ));
    }
}
