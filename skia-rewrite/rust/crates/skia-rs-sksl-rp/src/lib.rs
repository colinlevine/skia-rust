#![forbid(unsafe_code)]

//! Safe Rust implementation of SkSL Raster Pipeline Builder & Code Generator
//! (Phase 3 Module P3.7: `SkSLRasterPipelineBuilder.cpp` + `SkSLRasterPipelineCodeGenerator.cpp`).

pub mod builder;
pub mod codegen;
pub mod float_fmt;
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
    use crate::builder::{
        compute_slot_layout, dump_program, make_stages, resolve_branch_offsets,
        temp_stack_max_depths, DumpDebugTrace, DumpSlotDebugInfo, MakeStagesConfig, RpBuilder,
        StageContext,
    };
    use crate::codegen::{
        generate_raster_pipeline_program, IrExpr, IrExprKind, IrField, IrFunction, IrGlobalVarDecl,
        IrPos, IrProgram, IrStmt, IrStmtKind, IrType, IrVariable,
    };
    use crate::float_fmt::{format_imm, to_string_f32};
    use crate::types::{
        BlockKind, BuilderOp, IntrinsicKind, NumberKind, ProgramOp, ReturnComplexity,
        SkSlotHashSet, SlotRange, TypeKind, NA,
    };

    fn dump_builder(
        b: &RpBuilder,
        value_slots: i32,
        uniform_slots: i32,
        imm_slots: i32,
        write_count: bool,
    ) -> String {
        let depths = temp_stack_max_depths(&b.instrs);
        assert!(!depths.underflow);
        let cfg = MakeStagesConfig {
            num_value_slots: value_slots,
            num_uniform_slots: uniform_slots,
            num_immutable_slots: imm_slots,
            num_labels: b.num_labels,
            stride_n: 8,
            emit_non_tailcall_rewinds: false,
        };
        dump_program(&b.instrs, &depths.depths, cfg, None, write_count)
    }

    #[test]
    fn test_float_formatting_exact() {
        assert_eq!(format_imm(0, true), "0");
        assert_eq!(format_imm(0x8000_0000, true), "0x80000000 (-0.0)");
        assert_eq!(format_imm(1.0f32.to_bits(), true), "0x3F800000 (1.0)");
        assert_eq!(format_imm(0.5f32.to_bits(), true), "0x3F000000 (0.5)");
        assert_eq!(format_imm(1.0f32.to_bits(), false), "0x3F800000");
        assert_eq!(format_imm(f32::NAN.to_bits(), true), "0x7FC00000");
        assert_eq!(format_imm(f32::INFINITY.to_bits(), true), "0x7F800000");
        assert_eq!(to_string_f32(1.0), "1.0");
        assert_eq!(to_string_f32(-0.0), "-0.0");
        assert_eq!(to_string_f32(0.0001), "0.0001");
        assert_eq!(to_string_f32(0.00001), "1e-05");
        assert_eq!(to_string_f32(12345678.0), "12345678.0");
        assert_eq!(to_string_f32(10000000.0), "1e+07");
    }

    #[test]
    fn test_builder_basic_dump_matches_skia_test() {
        let mut b = RpBuilder::new();
        b.store_src_rg(SlotRange::new(0, 2));
        b.store_src(SlotRange::new(2, 4));
        b.store_dst(SlotRange::new(4, 4));
        b.store_device_xy01(SlotRange::new(6, 4));
        b.init_lane_masks();
        b.enable_execution_mask_writes();
        b.mask_off_return_mask();
        b.mask_off_loop_mask();
        b.reenable_loop_mask(SlotRange::new(4, 1));
        b.disable_execution_mask_writes();
        b.load_src(SlotRange::new(1, 4));
        b.load_dst(SlotRange::new(3, 4));

        let out = dump_builder(&b, 10, 0, 0, false);
        assert_eq!(
            out,
            concat!(
                "store_src_rg                   v0..1 = src.rg\n",
                "store_src                      v2..5 = src.rgba\n",
                "store_dst                      v4..7 = dst.rgba\n",
                "store_device_xy01              v6..9 = DeviceCoords.xy01\n",
                "init_lane_masks                CondMask = LoopMask = RetMask = true\n",
                "mask_off_return_mask           RetMask &= ~(CondMask & LoopMask & RetMask)\n",
                "mask_off_loop_mask             LoopMask &= ~(CondMask & LoopMask & RetMask)\n",
                "reenable_loop_mask             LoopMask |= v4\n",
                "load_src                       src.rgba = v1..4\n",
                "load_dst                       dst.rgba = v3..6\n",
            )
        );
    }

    #[test]
    fn test_builder_peepholes_immediate_and_pop() {
        // Test push_slots + push_constant + sub_n_floats + pop_slots_unmasked -> in-place add_imm_float
        let mut b = RpBuilder::new();
        b.push_slots(SlotRange::new(2, 1));
        b.push_constant_f(1.0);
        b.binary_op(BuilderOp::sub_n_floats, 1);
        b.pop_slots_unmasked(SlotRange::new(2, 1));

        let out = dump_builder(&b, 4, 0, 0, false);
        assert_eq!(out, "add_imm_float                  v2 += 0xBF800000 (-1.0)\n");

        // Test sub_n_ints with i32::MIN does NOT convert to add_imm_int (would overflow)
        let mut b2 = RpBuilder::new();
        b2.push_slots(SlotRange::new(0, 1));
        b2.push_constant_i(i32::MIN, 1);
        b2.binary_op(BuilderOp::sub_n_ints, 1);
        b2.discard_stack_current(1);
        assert_eq!(b2.instrs[2].op, BuilderOp::sub_n_ints);

        // Test pop_slots_unmasked simplification: constant + uniform + self-copy + slot copy
        let mut b3 = RpBuilder::new();
        b3.push_constant_f(2.0);
        b3.push_uniform(SlotRange::new(0, 1));
        b3.push_slots(SlotRange::new(2, 1)); // self-copy to v2 -> eliminated!
        b3.push_slots(SlotRange::new(5, 1));
        b3.pop_slots_unmasked(SlotRange::new(0, 4));

        let out3 = dump_builder(&b3, 6, 1, 0, false);
        assert_eq!(
            out3,
            concat!(
                "copy_constant                  v0 = 0x40000000 (2.0)\n",
                "copy_uniform                   v1 = u0\n",
                "copy_slot_unmasked             v3 = v5\n",
            )
        );
    }

    #[test]
    fn test_builder_peepholes_branches_and_masks() {
        let mut b = RpBuilder::new();
        b.enable_execution_mask_writes();
        let l0 = b.next_label_id();
        let l1 = b.next_label_id();
        b.jump(l0);
        b.jump(l1); // eliminated (follows jump)
        b.label(l0); // eliminates preceding jump(l0)!
        b.branch_if_no_lanes_active(l1);
        b.branch_if_no_lanes_active(l1); // eliminated duplicate
        b.push_condition_mask();
        b.pop_condition_mask();
        b.push_condition_mask(); // becomes pad_stack(1)
        b.pop_condition_mask();
        b.mask_off_return_mask();
        b.pop_return_mask(); // eliminates mask_off_return_mask
        b.label(l1);
        b.disable_execution_mask_writes();

        // Check label(l0) eliminated the jump(l0)
        assert_eq!(b.instrs[0].op, BuilderOp::label);
        assert_eq!(b.instrs[0].imm_a, l0);
        // Check mask_off_return_mask was removed before pop_return_mask
        assert!(!b.instrs.iter().any(|i| i.op == BuilderOp::mask_off_return_mask));
    }

    #[test]
    fn test_builder_swizzle_and_matrix_ops() {
        let mut b = RpBuilder::new();
        b.push_slots(SlotRange::new(0, 4));
        // Identity prefix .xy -> discards 2 slots, no swizzle op!
        b.swizzle(4, &[0, 1]);
        b.discard_stack_current(2);
        // Should cancel out completely!
        assert!(b.instrs.is_empty());

        let mut b2 = RpBuilder::new();
        b2.push_slots(SlotRange::new(0, 4));
        b2.transpose(2, 2);
        b2.pop_slots_unmasked(SlotRange::new(4, 4));
        let out = dump_builder(&b2, 8, 0, 0, false);
        assert!(out.contains("swizzle_3"));

        // Big swizzle (> 4 elements) -> shuffle
        let mut b3 = RpBuilder::new();
        b3.push_slots(SlotRange::new(0, 9));
        b3.transpose(3, 3);
        b3.discard_stack_current(9);
        assert!(b3.instrs.iter().any(|i| i.op == BuilderOp::shuffle));
    }

    #[test]
    fn test_builder_zero_slots_coalesce_and_overlap_guard() {
        let mut b = RpBuilder::new();
        b.zero_slots_unmasked(SlotRange::new(4, 2));
        b.zero_slots_unmasked(SlotRange::new(6, 2)); // after
        b.zero_slots_unmasked(SlotRange::new(2, 2)); // before
        assert_eq!(b.instrs.len(), 1);
        assert_eq!(b.instrs[0].slot_a, 2);
        assert_eq!(b.instrs[0].imm_a, 6);

        // copy_slots_unmasked overlap guard
        let mut b2 = RpBuilder::new();
        b2.copy_slots_unmasked(SlotRange::new(0, 1), SlotRange::new(1, 1));
        b2.copy_slots_unmasked(SlotRange::new(1, 1), SlotRange::new(2, 1));
        // Merging would make dst=0..2 overlap src=1..3, so must NOT merge!
        assert_eq!(b2.instrs.len(), 2);
    }

    #[test]
    fn test_stack_depth_and_slot_layout_and_branch_patching() {
        let mut b = RpBuilder::new();
        b.set_current_stack(0);
        b.push_constant_i(1, 4);
        b.set_current_stack(1);
        b.push_constant_i(2, 2);
        b.discard_stack_current(2);
        b.set_current_stack(0);
        b.discard_stack_current(4);
        // All cancelled by discard_stack peephole! Use opaque ops instead:
        let mut b2 = RpBuilder::new();
        b2.set_current_stack(0);
        b2.push_src_rgba();
        b2.set_current_stack(1);
        b2.push_dst_rgba();
        b2.pop_dst_rgba();
        b2.set_current_stack(0);
        b2.pop_src_rgba();

        let res = temp_stack_max_depths(&b2.instrs);
        assert_eq!(res.depths, vec![4, 4]);
        assert_eq!(res.total_temp_stack_slots, 8);
        assert!(!res.underflow);

        let layout = compute_slot_layout(10, 2, 8, 4, 1, 8).unwrap();
        assert_eq!(layout.values_float_count, 80);
        assert_eq!(layout.stack_float_count, 64);
        assert_eq!(layout.immutable_float_count, 4);
        assert_eq!(layout.alloc_size, (10 + 8) * 8 * 4 + 4 * 4);
        assert_eq!(layout.alignment, 32);

        // Overflow check
        assert!(compute_slot_layout(i32::MAX, 0, 0, 0, 0, 8).is_none());
        assert!(compute_slot_layout(-1, 0, 0, 0, 0, 8).is_none());

        // Branch offset resolution
        let rel = resolve_branch_offsets(&[2, 10], &[0, 1], &[7, 4]);
        assert_eq!(rel, vec![5, -6]);
    }

    #[test]
    fn test_make_stages_backwards_branch_rewind_and_immutable_splat() {
        let mut b = RpBuilder::new();
        b.store_immutable_value_i(0, 1.0f32.to_bits() as i32);
        b.store_immutable_value_i(1, 1.0f32.to_bits() as i32);
        b.store_immutable_value_i(2, 2.0f32.to_bits() as i32);

        let l0 = b.next_label_id();
        b.label(l0);
        b.push_immutable(SlotRange::new(0, 2)); // splattable! -> splat_2_constants
        b.pop_slots_unmasked(SlotRange::new(0, 2));
        b.push_immutable(SlotRange::new(1, 2)); // non-splattable -> copy_2_immutables_unmasked
        b.pop_slots_unmasked(SlotRange::new(2, 2));
        b.jump(l0);

        let depths = temp_stack_max_depths(&b.instrs);
        let cfg = MakeStagesConfig {
            num_value_slots: 4,
            num_uniform_slots: 0,
            num_immutable_slots: 3,
            num_labels: b.num_labels,
            stride_n: 8,
            emit_non_tailcall_rewinds: true,
        };
        let lowered = make_stages(&b.instrs, &depths.depths, cfg);
        assert!(lowered.stages.iter().any(|s| s.op == ProgramOp::splat_2_constants));
        assert!(lowered
            .stages
            .iter()
            .any(|s| s.op == ProgramOp::copy_2_immutables_unmasked));
        assert!(lowered.stages.iter().any(|s| s.op == ProgramOp::stack_rewind));

        let dump = dump_program(&b.instrs, &depths.depths, cfg, None, true);
        assert!(dump.contains("[immutable slots]\n"));
        assert!(dump.contains("i0 = 0x3F800000 (1.0)\n"));
        assert!(dump.contains("instructions\n\n"));
        assert!(dump.contains("stack_rewind\n"));
    }

    #[test]
    fn test_dump_unique_slot_subscripts() {
        let mut b = RpBuilder::new();
        b.zero_slots_unmasked(SlotRange::new(0, 1));
        b.copy_constant(1, 1.0f32.to_bits() as i32);

        let dt = DumpDebugTrace {
            slot_info: vec![
                DumpSlotDebugInfo {
                    name: String::from("x"),
                    columns: 1,
                    rows: 1,
                    component_index: 0,
                    group_index: 0,
                    number_kind: NumberKind::Float,
                    pos_start_offset: 10,
                    pos_valid: true,
                    fn_return_value: -1,
                },
                DumpSlotDebugInfo {
                    name: String::from("x"),
                    columns: 1,
                    rows: 1,
                    component_index: 0,
                    group_index: 0,
                    number_kind: NumberKind::Float,
                    pos_start_offset: 25,
                    pos_valid: true,
                    fn_return_value: -1,
                },
            ],
            uniform_info: vec![],
            func_names: vec![],
        };
        let depths = temp_stack_max_depths(&b.instrs);
        let cfg = MakeStagesConfig {
            num_value_slots: 2,
            num_uniform_slots: 0,
            num_immutable_slots: 0,
            num_labels: 0,
            stride_n: 8,
            emit_non_tailcall_rewinds: false,
        };
        let dump = dump_program(&b.instrs, &depths.depths, cfg, Some(&dt), false);
        assert!(dump.contains("copy_constant                  x = 0\n"));
        assert!(dump.contains("copy_constant                  x₁ = 0x3F800000 (1.0)\n"));
    }

    #[test]
    fn test_sk_slot_hash_set_basic() {
        let mut set = SkSlotHashSet::new();
        for i in 0..20 {
            set.add(i);
        }
        assert_eq!(set.count(), 20);
        for i in 0..20 {
            assert!(set.contains(i));
        }
        assert!(!set.contains(99));
    }

    #[test]
    fn test_codegen_simple_shader_with_uniform_and_intrinsic() {
        // half4 main(float2 coords) { return half4(abs(coords), u, 1.0); }
        let mut ir = IrProgram {
            source: String::from("uniform float u;\nhalf4 main(float2 c) { return half4(abs(c), u, 1.0); }\n"),
            has_debug_trace: true,
            write_trace_ops: false,
            trace_coord_x: 0,
            trace_coord_y: 0,
            use_rsqrt_in_normalize: false,
            ..IrProgram::default()
        };

        // Types: 0=float, 1=float2, 2=half4
        ir.types.push(IrType {
            type_kind: TypeKind::Scalar,
            number_kind: NumberKind::Float,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 1,
            rows: 1,
            slot_count: 1,
            fields: vec![],
            description: String::from("float"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 2,
            rows: 1,
            slot_count: 2,
            fields: vec![],
            description: String::from("float2"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 4,
            rows: 1,
            slot_count: 4,
            fields: vec![],
            description: String::from("half4"),
        });

        // Vars: 0=u (uniform float), 1=c (param float2)
        ir.vars.push(IrVariable {
            name: String::from("u"),
            pos: IrPos { start_offset: 14, valid: true },
            type_id: 0,
            is_uniform: true,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 0,
            initial_value: None,
        });
        ir.vars.push(IrVariable {
            name: String::from("c"),
            pos: IrPos { start_offset: 35, valid: true },
            type_id: 1,
            is_uniform: false,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 0,
            initial_value: None,
        });

        ir.globals.push(IrGlobalVarDecl {
            var_id: 0,
            value: None,
            constant_value_for_var: None,
        });

        // Exprs:
        // 0: VarRef(c)
        // 1: abs(c)
        // 2: VarRef(u)
        // 3: Literal(1.0)
        // 4: ConstructorCompound(half4)(1, 2, 3)
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 1,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: false,
            is_trivial: true,
            immutable_bits: None,
            description: String::from("c"),
            kind: IrExprKind::VariableReference {
                var_id: 1,
                constant_value_expr: None,
            },
        });
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 1,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: false,
            is_trivial: false,
            immutable_bits: None,
            description: String::from("abs(c)"),
            kind: IrExprKind::FunctionCall {
                is_intrinsic: true,
                intrinsic_kind: IntrinsicKind::k_abs,
                func_id: None,
                call_site_id: 1,
                args: vec![0],
            },
        });
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 0,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: None,
            description: String::from("u"),
            kind: IrExprKind::VariableReference {
                var_id: 0,
                constant_value_expr: None,
            },
        });
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 0,
            has_constant_value: true,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: Some(vec![1.0f32.to_bits() as i32]),
            description: String::from("1.0"),
            kind: IrExprKind::Literal {
                value_bits: 1.0f32.to_bits() as i32,
            },
        });
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 2,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: false,
            is_trivial: false,
            immutable_bits: None,
            description: String::from("half4(abs(c), u, 1.0)"),
            kind: IrExprKind::ConstructorCompound {
                args: vec![1, 2, 3],
            },
        });

        // Stmts: 0=Return(4), 1=Block([0])
        ir.stmts.push(IrStmt {
            pos: IrPos { start_offset: 40, valid: true },
            kind: IrStmtKind::Return { expr: Some(4) },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Block {
                block_kind: BlockKind::BracedScope,
                children: vec![0],
            },
        });

        ir.funcs.push(IrFunction {
            name: String::from("main"),
            description: String::from("half4 main(float2 c)"),
            pos: IrPos { start_offset: 17, valid: true },
            return_type_id: 2,
            params: vec![1],
            is_main: true,
            main_coords_param: Some(1),
            main_input_color_param: None,
            main_dest_color_param: None,
            return_complexity: ReturnComplexity::SingleSafeReturn,
            body: 1,
        });
        ir.main_func_id = 0;
        ir.main_call_site_id = 0;

        let out = generate_raster_pipeline_program(ir).expect("codegen should succeed");
        assert_eq!(out.num_value_slots, 6); // c(2) + [main].result(4)
        assert_eq!(out.num_uniform_slots, 1);
        assert_eq!(out.num_immutable_slots, 0);
        assert_eq!(out.func_debug_names, vec!["half4 main(float2 c)"]);
        assert_eq!(out.slot_debug_info.len(), 6);
        assert_eq!(out.uniform_debug_info.len(), 1);

        let depths = temp_stack_max_depths(&out.instructions);
        assert!(!depths.underflow);
        let cfg = MakeStagesConfig {
            num_value_slots: out.num_value_slots,
            num_uniform_slots: out.num_uniform_slots,
            num_immutable_slots: out.num_immutable_slots,
            num_labels: out.num_labels,
            stride_n: 8,
            emit_non_tailcall_rewinds: false,
        };
        let dt = DumpDebugTrace {
            slot_info: out.slot_debug_info,
            uniform_info: out.uniform_debug_info,
            func_names: out.func_debug_names,
        };
        let dump = dump_program(&out.instructions, &depths.depths, cfg, Some(&dt), false);
        assert_eq!(
            dump,
            concat!(
                "store_src_rg                   c = src.rg\n",
                "init_lane_masks                CondMask = LoopMask = RetMask = true\n",
                "copy_2_slots_unmasked          $0..1 = c\n",
                "bitwise_and_imm_2_ints         $0..1 &= 0x7FFFFFFF (nan)\n",
                "copy_uniform                   $2 = u\n",
                "copy_constant                  $3 = 0x3F800000 (1.0)\n",
                "load_src                       src.rgba = $0..3\n",
            )
            .replace(" (nan)", "")
        );
        // Verify StageContext type used in test
        let lowered = make_stages(&out.instructions, &depths.depths, cfg);
        assert!(matches!(
            lowered.stages[0].ctx,
            StageContext::PtrOffset(0)
        ));
        let _ = (NA, IrField { name: String::new(), type_id: 0 });
    }

    #[test]
    fn test_codegen_immutable_deduplication_and_control_flow() {
        use crate::codegen::IrSwitchCase;
        use crate::types::OperatorKind;

        let mut ir = IrProgram {
            source: String::from("half4 main(float2 c) { ... }\n"),
            has_debug_trace: false,
            write_trace_ops: false,
            trace_coord_x: 0,
            trace_coord_y: 0,
            use_rsqrt_in_normalize: false,
            ..IrProgram::default()
        };

        // Types: 0=float, 1=float2, 2=half4, 3=int, 4=bool
        ir.types.push(IrType {
            type_kind: TypeKind::Scalar,
            number_kind: NumberKind::Float,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 1,
            rows: 1,
            slot_count: 1,
            fields: vec![],
            description: String::from("float"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 2,
            rows: 1,
            slot_count: 2,
            fields: vec![],
            description: String::from("float2"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 4,
            rows: 1,
            slot_count: 4,
            fields: vec![],
            description: String::from("half4"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Scalar,
            number_kind: NumberKind::Signed,
            component_number_kind: NumberKind::Signed,
            component_type_id: 3,
            columns: 1,
            rows: 1,
            slot_count: 1,
            fields: vec![],
            description: String::from("int"),
        });
        ir.types.push(IrType {
            type_kind: TypeKind::Scalar,
            number_kind: NumberKind::Boolean,
            component_number_kind: NumberKind::Boolean,
            component_type_id: 4,
            columns: 1,
            rows: 1,
            slot_count: 1,
            fields: vec![],
            description: String::from("bool"),
        });

        // Vars: 0=c(float2), 1=a(half4 imm), 2=b(half4 imm dup!), 3=k(int)
        ir.vars.push(IrVariable {
            name: String::from("c"),
            pos: IrPos::default(),
            type_id: 1,
            is_uniform: false,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 0,
            initial_value: None,
        });
        ir.vars.push(IrVariable {
            name: String::from("a"),
            pos: IrPos::default(),
            type_id: 2,
            is_uniform: false,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 1,
            initial_value: Some(0),
        });
        ir.vars.push(IrVariable {
            name: String::from("b"),
            pos: IrPos::default(),
            type_id: 2,
            is_uniform: false,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 1,
            initial_value: Some(0),
        });
        ir.vars.push(IrVariable {
            name: String::from("k"),
            pos: IrPos::default(),
            type_id: 3,
            is_uniform: false,
            is_out: false,
            is_inout: false,
            builtin: -1,
            read_count: 1,
            write_count: 2,
            initial_value: None,
        });

        let bits4 = vec![
            1.0f32.to_bits() as i32,
            2.0f32.to_bits() as i32,
            3.0f32.to_bits() as i32,
            4.0f32.to_bits() as i32,
        ];
        // Expr 0: half4(1,2,3,4) immutable compound
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 2,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: false,
            immutable_bits: Some(bits4),
            description: String::from("half4(1,2,3,4)"),
            kind: IrExprKind::ConstructorCompound { args: vec![] },
        });
        // Expr 1: int literal 1
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 3,
            has_constant_value: true,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: Some(vec![1]),
            description: String::from("1"),
            kind: IrExprKind::Literal { value_bits: 1 },
        });
        // Expr 2: VarRef(k)
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 3,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: false,
            is_trivial: true,
            immutable_bits: None,
            description: String::from("k"),
            kind: IrExprKind::VariableReference {
                var_id: 3,
                constant_value_expr: None,
            },
        });
        // Expr 3: VarRef(a)
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 2,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: None,
            description: String::from("a"),
            kind: IrExprKind::VariableReference {
                var_id: 1,
                constant_value_expr: None,
            },
        });
        // Expr 4: VarRef(b)
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 2,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: None,
            description: String::from("b"),
            kind: IrExprKind::VariableReference {
                var_id: 2,
                constant_value_expr: None,
            },
        });
        // Expr 5: a + b
        ir.exprs.push(IrExpr {
            pos: IrPos::default(),
            type_id: 2,
            has_constant_value: false,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: false,
            immutable_bits: None,
            description: String::from("a + b"),
            kind: IrExprKind::Binary {
                left: 3,
                op: OperatorKind::PLUS,
                right: 4,
            },
        });

        // Stmts:
        // 0: VarDecl a = half4(1,2,3,4)
        // 1: VarDecl b = half4(1,2,3,4) (should deduplicate to same 4 immutable slots!)
        // 2: VarDecl k = 1
        // 3: Break
        // 4: Switch (k) { case 1: break; default: return a + b; }
        // 5: Return a + b
        // 6: Block([0, 1, 2, 4, 5])
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::VarDeclaration {
                var_id: 1,
                value: Some(0),
                constant_value_for_var: Some(0),
            },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::VarDeclaration {
                var_id: 2,
                value: Some(0),
                constant_value_for_var: Some(0),
            },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::VarDeclaration {
                var_id: 3,
                value: Some(1),
                constant_value_for_var: None,
            },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Break,
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Switch {
                value: 2,
                cases: vec![
                    IrSwitchCase {
                        is_default: false,
                        value: 1,
                        stmt: 3,
                    },
                    IrSwitchCase {
                        is_default: true,
                        value: 0,
                        stmt: 5,
                    },
                ],
            },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Return { expr: Some(5) },
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Block {
                block_kind: BlockKind::BracedScope,
                children: vec![0, 1, 2, 4, 5],
            },
        });

        ir.funcs.push(IrFunction {
            name: String::from("main"),
            description: String::from("half4 main(float2 c)"),
            pos: IrPos::default(),
            return_type_id: 2,
            params: vec![0],
            is_main: true,
            main_coords_param: Some(0),
            main_input_color_param: None,
            main_dest_color_param: None,
            return_complexity: ReturnComplexity::EarlyReturns,
            body: 6,
        });
        ir.main_func_id = 0;
        ir.main_call_site_id = 0;

        let out = generate_raster_pipeline_program(ir).expect("codegen should succeed");
        // Both a and b share the exact same 4 immutable slots!
        assert_eq!(out.num_immutable_slots, 4);
        let depths = temp_stack_max_depths(&out.instructions);
        assert!(!depths.underflow);

        let cfg = MakeStagesConfig {
            num_value_slots: out.num_value_slots,
            num_uniform_slots: out.num_uniform_slots,
            num_immutable_slots: out.num_immutable_slots,
            num_labels: out.num_labels,
            stride_n: 8,
            emit_non_tailcall_rewinds: false,
        };
        let dump = dump_program(&out.instructions, &depths.depths, cfg, None, true);
        assert!(dump.contains("case_op"));
        assert!(dump.contains("mask_off_return_mask"));
        assert!(dump.contains("add_4_floats"));
        assert!(dump.contains("copy_4_immutables_unmasked"));
    }

    #[test]
    fn test_codegen_unsupported_bailout() {
        let mut ir = IrProgram::default();
        ir.types.push(IrType {
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            component_number_kind: NumberKind::Float,
            component_type_id: 0,
            columns: 4,
            rows: 1,
            slot_count: 4,
            fields: vec![],
            description: String::from("half4"),
        });
        ir.stmts.push(IrStmt {
            pos: IrPos::default(),
            kind: IrStmtKind::Unsupported,
        });
        ir.funcs.push(IrFunction {
            name: String::from("main"),
            description: String::from("half4 main()"),
            pos: IrPos::default(),
            return_type_id: 0,
            params: vec![],
            is_main: true,
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
            return_complexity: ReturnComplexity::SingleSafeReturn,
            body: 0,
        });
        assert!(generate_raster_pipeline_program(ir).is_none());
    }
}
