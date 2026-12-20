//! Pure, `#![forbid(unsafe_code)]` Rust port of Skia's SkSL SPIR-V 1.3 binary
//! code generator (`src/sksl/codegen/SkSLSPIRVCodeGenerator.cpp`).

#![forbid(unsafe_code)]

pub mod codegen;
pub mod spirv_defs;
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

pub use codegen::{generate_spirv, SpirvBlob, SpirvOutput, SpvId};
pub use types::{
    BuiltinTypeIds, ExprId, ExprIr, ExprNode, FieldIr, FuncDeclIr, FuncId, FunctionSpecialization,
    IntrinsicKind, Layout, MemoryLayout, MemoryLayoutStandard, NumberKind, OperatorKind, Position,
    ProgramElementIr, ProgramIr, ProgramKind, SpecParamMapping, SpirvCaps, SpirvSettings, StmtId,
    StmtIr, StmtNode, SwitchCaseIr, TextureAccess, TypeId, TypeIr, TypeKind, VarId, VarIr,
    VariableStorage, INVALID_ID, UNSIZED_ARRAY, UNSPECIALIZED,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spirv_defs::{
        addressing_model, builtin_id, capability, decoration, exec_mode, exec_model, glsl_std_450,
        memory_model, reserved_id, spv_dim, spv_op, spv_storage_class, SKSL_MAGIC, SPIRV_VERSION,
        SPV_MAGIC_NUMBER,
    };
    use crate::types::{layout_flag, modifier_flag, SkiaTHashSetU32};

    fn make_scalar(
        name: &str,
        nk: NumberKind,
        bit_width: i32,
    ) -> TypeIr {
        TypeIr {
            pos: Position::invalid(),
            name: name.to_string(),
            display_name: name.to_string(),
            resolved_type: INVALID_ID,
            component_type: INVALID_ID,
            texture_type: INVALID_ID,
            columns: 1,
            rows: 1,
            bit_width,
            dimensions: spv_dim::DIM_MAX,
            type_kind: TypeKind::Scalar,
            number_kind: nk,
            texture_access: TextureAccess::Sample,
            is_depth: false,
            is_arrayed_texture: false,
            is_multisampled: false,
            fields: Vec::new(),
        }
    }

    fn make_vec(name: &str, comp_id: TypeId, cols: i32, bit_width: i32) -> TypeIr {
        TypeIr {
            pos: Position::invalid(),
            name: name.to_string(),
            display_name: name.to_string(),
            resolved_type: INVALID_ID,
            component_type: comp_id,
            texture_type: INVALID_ID,
            columns: cols,
            rows: 1,
            bit_width,
            dimensions: spv_dim::DIM_MAX,
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            is_depth: false,
            is_arrayed_texture: false,
            is_multisampled: false,
            fields: Vec::new(),
        }
    }

    fn make_base_program() -> ProgramIr {
        let mut p = ProgramIr::default();
        let add_ty = |p: &mut ProgramIr, t: TypeIr| -> TypeId {
            let id = p.types.len() as TypeId;
            p.types.push(t);
            id
        };

        p.builtins.void_ty = add_ty(
            &mut p,
            TypeIr {
                pos: Position::invalid(),
                name: "void".to_string(),
                display_name: "void".to_string(),
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                bit_width: 0,
                dimensions: spv_dim::DIM_MAX,
                type_kind: TypeKind::Void,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                is_depth: false,
                is_arrayed_texture: false,
                is_multisampled: false,
                fields: Vec::new(),
            },
        );
        let bool_ty = add_ty(&mut p, make_scalar("bool", NumberKind::Boolean, 1));
        p.builtins.bool_ty = bool_ty;
        p.builtins.bool2_ty = add_ty(&mut p, make_vec("bool2", bool_ty, 2, 1));
        p.builtins.bool3_ty = add_ty(&mut p, make_vec("bool3", bool_ty, 3, 1));
        p.builtins.bool4_ty = add_ty(&mut p, make_vec("bool4", bool_ty, 4, 1));
        let int_ty = add_ty(&mut p, make_scalar("int", NumberKind::Signed, 32));
        p.builtins.int_ty = int_ty;
        p.builtins.int2_ty = add_ty(&mut p, make_vec("int2", int_ty, 2, 32));
        p.builtins.int3_ty = add_ty(&mut p, make_vec("int3", int_ty, 3, 32));
        p.builtins.int4_ty = add_ty(&mut p, make_vec("int4", int_ty, 4, 32));
        let short_ty = add_ty(&mut p, make_scalar("short", NumberKind::Signed, 16));
        p.builtins.short_ty = short_ty;
        p.builtins.short2_ty = add_ty(&mut p, make_vec("short2", short_ty, 2, 16));
        p.builtins.short3_ty = add_ty(&mut p, make_vec("short3", short_ty, 3, 16));
        p.builtins.short4_ty = add_ty(&mut p, make_vec("short4", short_ty, 4, 16));
        let uint_ty = add_ty(&mut p, make_scalar("uint", NumberKind::Unsigned, 32));
        p.builtins.uint_ty = uint_ty;
        p.builtins.uint2_ty = add_ty(&mut p, make_vec("uint2", uint_ty, 2, 32));
        p.builtins.uint3_ty = add_ty(&mut p, make_vec("uint3", uint_ty, 3, 32));
        p.builtins.uint4_ty = add_ty(&mut p, make_vec("uint4", uint_ty, 4, 32));
        let ushort_ty = add_ty(&mut p, make_scalar("ushort", NumberKind::Unsigned, 16));
        p.builtins.ushort_ty = ushort_ty;
        p.builtins.ushort2_ty = add_ty(&mut p, make_vec("ushort2", ushort_ty, 2, 16));
        p.builtins.ushort3_ty = add_ty(&mut p, make_vec("ushort3", ushort_ty, 3, 16));
        p.builtins.ushort4_ty = add_ty(&mut p, make_vec("ushort4", ushort_ty, 4, 16));
        let float_ty = add_ty(&mut p, make_scalar("float", NumberKind::Float, 32));
        p.builtins.float_ty = float_ty;
        p.builtins.float2_ty = add_ty(&mut p, make_vec("float2", float_ty, 2, 32));
        p.builtins.float3_ty = add_ty(&mut p, make_vec("float3", float_ty, 3, 32));
        p.builtins.float4_ty = add_ty(&mut p, make_vec("float4", float_ty, 4, 32));
        let half_ty = add_ty(&mut p, make_scalar("half", NumberKind::Float, 16));
        p.builtins.half_ty = half_ty;
        p.builtins.half2_ty = add_ty(&mut p, make_vec("half2", half_ty, 2, 16));
        p.builtins.half3_ty = add_ty(&mut p, make_vec("half3", half_ty, 3, 16));
        p.builtins.half4_ty = add_ty(&mut p, make_vec("half4", half_ty, 4, 16));
        p.builtins.sampler_ty = add_ty(
            &mut p,
            TypeIr {
                pos: Position::invalid(),
                name: "sampler".to_string(),
                display_name: "sampler".to_string(),
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                bit_width: 0,
                dimensions: spv_dim::DIM_MAX,
                type_kind: TypeKind::SeparateSampler,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                is_depth: false,
                is_arrayed_texture: false,
                is_multisampled: false,
                fields: Vec::new(),
            },
        );
        p.builtins.atomic_uint_ty = add_ty(
            &mut p,
            TypeIr {
                pos: Position::invalid(),
                name: "atomicUint".to_string(),
                display_name: "atomicUint".to_string(),
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                bit_width: 0,
                dimensions: spv_dim::DIM_MAX,
                type_kind: TypeKind::Atomic,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                is_depth: false,
                is_arrayed_texture: false,
                is_multisampled: false,
                fields: Vec::new(),
            },
        );
        p
    }

    fn decode_instructions(words: &[u32]) -> Vec<(u32, Vec<u32>)> {
        let mut out = Vec::new();
        let mut i = 5; // skip 5-word SPIR-V header
        while i < words.len() {
            let hdr = words[i];
            let count = (hdr >> 16) as usize;
            let op = hdr & 0xffff;
            assert!(count >= 1 && i + count <= words.len());
            out.push((op, words[i + 1..i + count].to_vec()));
            i += count;
        }
        out
    }

    #[test]
    fn test_spirv_header_and_empty_fragment_main() {
        let mut prog = make_base_program();
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: true,
            node: StmtNode::Block {
                children: Vec::new(),
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "unexpected errors: {:?}", out.errors);
        assert!(out.words.len() >= 5);
        assert_eq!(out.words[0], SPV_MAGIC_NUMBER);
        assert_eq!(out.words[1], SPIRV_VERSION);
        assert_eq!(out.words[2], SKSL_MAGIC);
        assert!(out.words[3] > reserved_id::FIRST_UNRESERVED);
        assert_eq!(out.words[4], 0);

        let insts = decode_instructions(&out.words);
        assert_eq!(insts[0], (spv_op::CAPABILITY, vec![capability::SHADER]));
        assert_eq!(insts[1].0, spv_op::EXT_INST_IMPORT);
        assert_eq!(
            insts[2],
            (
                spv_op::MEMORY_MODEL,
                vec![addressing_model::LOGICAL, memory_model::GLSL450]
            )
        );
        assert_eq!(insts[3].0, spv_op::ENTRY_POINT);
        assert_eq!(insts[3].1[0], exec_model::FRAGMENT);
        assert_eq!(
            insts[4],
            (
                spv_op::EXECUTION_MODE,
                vec![insts[3].1[1], exec_mode::ORIGIN_UPPER_LEFT]
            )
        );
        // Reserved int + input int* must appear in constants section.
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::TYPE_INT && args == &[reserved_id::TYPE_INT, 32, 1]
        }));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::TYPE_POINTER
                && args
                    == &[
                        reserved_id::TYPE_POINTER_INPUT_INT,
                        spv_storage_class::INPUT,
                        reserved_id::TYPE_INT,
                    ]
        }));
        // Function ends with OpReturn + OpFunctionEnd.
        assert_eq!(insts[insts.len() - 2].0, spv_op::RETURN);
        assert_eq!(insts[insts.len() - 1].0, spv_op::FUNCTION_END);
    }

    #[test]
    fn test_missing_main_diagnostic() {
        let mut prog = make_base_program();
        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(!out.ok());
        assert_eq!(out.errors.len(), 1);
        assert_eq!(
            out.errors[0].1,
            "program does not contain a main() function"
        );
    }

    #[test]
    fn test_memory_layout_std140_and_std430() {
        let mut prog = make_base_program();
        let float_arr_id = prog.types.len() as TypeId;
        prog.types.push(TypeIr {
            pos: Position::invalid(),
            name: "float[4]".to_string(),
            display_name: "float[4]".to_string(),
            resolved_type: INVALID_ID,
            component_type: prog.builtins.float_ty,
            texture_type: INVALID_ID,
            columns: 4,
            rows: 1,
            bit_width: 32,
            dimensions: spv_dim::DIM_MAX,
            type_kind: TypeKind::Array,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            is_depth: false,
            is_arrayed_texture: false,
            is_multisampled: false,
            fields: Vec::new(),
        });

        assert_eq!(MemoryLayout::STD140.alignment(&prog, prog.builtins.float_ty), 4);
        assert_eq!(MemoryLayout::STD140.alignment(&prog, prog.builtins.float3_ty), 16);
        assert_eq!(MemoryLayout::STD140.size(&prog, prog.builtins.float3_ty), 12);
        // std140 rounds array stride up to 16; std430 keeps it at 4.
        assert_eq!(MemoryLayout::STD140.stride(&prog, float_arr_id), 16);
        assert_eq!(MemoryLayout::STD140.size(&prog, float_arr_id), 64);
        assert_eq!(MemoryLayout::STD430.stride(&prog, float_arr_id), 4);
        assert_eq!(MemoryLayout::STD430.size(&prog, float_arr_id), 16);
    }

    #[test]
    fn test_constant_deduplication_and_glsl_ext_inst() {
        let mut prog = make_base_program();
        let float_ty = prog.builtins.float_ty;
        let lit_a = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 1.5 },
        });
        let lit_b = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 1.5 },
        });
        let sin_param = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "x".to_string(),
            layout: Layout::default(),
            type_id: float_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Parameter,
            is_builtin: false,
        });
        let sin_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "sin".to_string(),
            mangled_name: "sin".to_string(),
            description: "float sin(float)".to_string(),
            return_type: float_ty,
            params: vec![sin_param],
            intrinsic_kind: IntrinsicKind::Sin,
            is_main: false,
            has_definition: false,
        });
        let call_a = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::FunctionCall {
                func: sin_fn,
                args: vec![lit_a],
            },
        });
        let add_expr = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::Plus,
                left: call_a,
                right: lit_b,
            },
        });
        let stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: add_expr },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![stmt],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);

        // Exactly ONE OpConstant for 1.5f (deduplicated!).
        let f15_bits = 1.5_f32.to_bits();
        let const_15_count = insts
            .iter()
            .filter(|(op, args)| *op == spv_op::CONSTANT && args.get(2) == Some(&f15_bits))
            .count();
        assert_eq!(const_15_count, 1);

        // OpExtInst GLSLstd450Sin emitted.
        assert!(insts
            .iter()
            .any(|(op, args)| *op == spv_op::EXT_INST && args.get(3) == Some(&glsl_std_450::SIN)));
        // OpFAdd emitted.
        assert!(insts.iter().any(|(op, _)| *op == spv_op::F_ADD));
    }

    #[test]
    fn test_if_else_cfg_and_ubo_decorations() {
        let mut prog = make_base_program();
        let float_ty = prog.builtins.float_ty;
        let bool_ty = prog.builtins.bool_ty;

        // Top-level uniform `uniform float u;` -> synthesized into `_UniformBuffer` with Block + Offset 0.
        let u_var = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "u".to_string(),
            layout: Layout::default(),
            type_id: float_ty,
            modifier_flags: modifier_flag::UNIFORM,
            storage: VariableStorage::Global,
            is_builtin: false,
        });
        let u_decl = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: u_var,
                value: None,
            },
        });
        prog.elements.push(ProgramElementIr::GlobalVar {
            pos: Position::invalid(),
            var_decl: u_decl,
        });

        // `if (u > 0.0) { return; } else { return; }`
        let u_ref = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: u_var,
                const_value_expr: INVALID_ID,
            },
        });
        let zero = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 0.0 },
        });
        let cmp = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: bool_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::Gt,
                left: u_ref,
                right: zero,
            },
        });
        let ret1 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Return { expr: None },
        });
        let ret2 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Return { expr: None },
        });
        let if_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::If {
                test: cmp,
                if_true: ret1,
                if_false: Some(ret2),
            },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![if_stmt],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);

        assert!(insts
            .iter()
            .any(|(op, args)| *op == spv_op::DECORATE && args.get(1) == Some(&decoration::BLOCK)));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::MEMBER_DECORATE
                && args.get(1) == Some(&0)
                && args.get(2) == Some(&decoration::OFFSET)
                && args.get(3) == Some(&0)
        }));
        assert!(insts.iter().any(|(op, _)| *op == spv_op::SELECTION_MERGE));
        assert!(insts
            .iter()
            .any(|(op, _)| *op == spv_op::BRANCH_CONDITIONAL));
    }

    #[test]
    fn test_compute_local_size_and_maximal_reconvergence() {
        let mut prog = make_base_program();
        let mut l = Layout::default();
        l.flags = layout_flag::LOCAL_SIZE_X | layout_flag::LOCAL_SIZE_Y;
        l.local_size_x = 16;
        l.local_size_y = 8;
        prog.elements.push(ProgramElementIr::Modifiers { layout: l });

        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: true,
            node: StmtNode::Block {
                children: Vec::new(),
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let mut caps = SpirvCaps::default();
        caps.subgroup_support = true;
        caps.subgroup_maximal_reconvergence = true;
        let mut settings = SpirvSettings::default();
        settings.kind = ProgramKind::Compute as i8;

        let out = generate_spirv(&mut prog, &caps, &settings);
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);

        assert!(insts.iter().any(|(op, _)| *op == spv_op::EXTENSION));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::EXECUTION_MODE
                && args.get(1) == Some(&exec_mode::LOCAL_SIZE)
                && args.get(2) == Some(&16)
                && args.get(3) == Some(&8)
                && args.get(4) == Some(&1)
        }));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::EXECUTION_MODE
                && args.get(1) == Some(&exec_mode::MAXIMALLY_RECONVERGES_KHR)
        }));
    }

    #[test]
    fn test_skia_thashset_deterministic_order() {
        let mut s = SkiaTHashSetU32::default();
        s.add(capability::GROUP_NON_UNIFORM);
        s.add(capability::GROUP_NON_UNIFORM_ARITHMETIC);
        s.add(capability::GROUP_NON_UNIFORM); // duplicate
        let v: Vec<u32> = s.iter().collect();
        assert_eq!(v.len(), 2);
        assert!(v.contains(&capability::GROUP_NON_UNIFORM));
        assert!(v.contains(&capability::GROUP_NON_UNIFORM_ARITHMETIC));
    }

    #[test]
    fn test_half4_main_entrypoint_adapter() {
        let mut prog = make_base_program();
        let half4_ty = prog.builtins.half4_ty;
        let half_ty = prog.builtins.half_ty;
        let mut fc_layout = Layout::default();
        fc_layout.builtin = builtin_id::SK_FRAGCOLOR;
        let frag_color = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "sk_FragColor".to_string(),
            layout: fc_layout,
            type_id: half4_ty,
            modifier_flags: modifier_flag::OUT,
            storage: VariableStorage::Global,
            is_builtin: true,
        });
        prog.builtin_frag_color_var = Some(frag_color);
        let fc_decl = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: frag_color,
                value: None,
            },
        });
        prog.elements.push(ProgramElementIr::GlobalVar {
            pos: Position::invalid(),
            var_decl: fc_decl,
        });

        let lit = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: half_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 1.0 },
        });
        let splat = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: half4_ty,
            is_compile_time_constant: true,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::ConstructorSplat { arg: lit },
        });
        let ret = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Return { expr: Some(splat) },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![ret],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "half4 main()".to_string(),
            return_type: half4_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);
        // Should emit _entrypoint_v name and call main().
        let fn_count = insts
            .iter()
            .filter(|(op, _)| *op == spv_op::FUNCTION)
            .count();
        assert_eq!(fn_count, 2);
        assert!(insts.iter().any(|(op, _)| *op == spv_op::FUNCTION_CALL));
    }

    #[test]
    fn test_loops_and_switch_collapsing() {
        let mut prog = make_base_program();
        let int_ty = prog.builtins.int_ty;
        let bool_ty = prog.builtins.bool_ty;

        let i_var = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "i".to_string(),
            layout: Layout::default(),
            type_id: int_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Local,
            is_builtin: false,
        });
        let zero = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: int_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: true,
            const_int_value: 0,
            node: ExprNode::Literal { value: 0.0 },
        });
        let ten = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: int_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: true,
            const_int_value: 10,
            node: ExprNode::Literal { value: 10.0 },
        });
        let i_ref = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: int_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: i_var,
                const_value_expr: INVALID_ID,
            },
        });
        let init_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: i_var,
                value: Some(zero),
            },
        });
        let cond_expr = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: bool_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::Lt,
                left: i_ref,
                right: ten,
            },
        });
        let inc_expr = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: int_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Postfix {
                op: OperatorKind::PlusPlus,
                operand: i_ref,
            },
        });
        let empty_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: true,
            node: StmtNode::Nop,
        });
        let brk_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Break,
        });
        let sw_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Switch {
                value: i_ref,
                cases: vec![
                    SwitchCaseIr {
                        value: 1,
                        stmt: empty_stmt,
                        is_default: false,
                    },
                    SwitchCaseIr {
                        value: 2,
                        stmt: brk_stmt,
                        is_default: false,
                    },
                ],
            },
        });
        let for_stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::For {
                initializer: Some(init_stmt),
                test: Some(cond_expr),
                next: Some(inc_expr),
                statement: sw_stmt,
            },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![for_stmt],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);
        assert!(insts.iter().any(|(op, _)| *op == spv_op::LOOP_MERGE));
        // Switch with cases 1 and 2 collapsed to the SAME target label!
        let sw = insts
            .iter()
            .find(|(op, _)| *op == spv_op::SWITCH)
            .expect("expected OpSwitch");
        assert_eq!(sw.1.len(), 6); // val, default, 1, lbl1, 2, lbl2
        assert_eq!(sw.1[2], 1);
        assert_eq!(sw.1[4], 2);
        assert_eq!(sw.1[3], sw.1[5]); // collapsed!
    }

    #[test]
    fn test_swizzle_lvalue_and_logical_phi() {
        let mut prog = make_base_program();
        let float_ty = prog.builtins.float_ty;
        let float2_ty = prog.builtins.float2_ty;
        let float3_ty = prog.builtins.float3_ty;
        let bool_ty = prog.builtins.bool_ty;

        let v_var = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "v".to_string(),
            layout: Layout::default(),
            type_id: float3_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Local,
            is_builtin: false,
        });
        let v_decl = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: v_var,
                value: None,
            },
        });
        let v_ref = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float3_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: v_var,
                const_value_expr: INVALID_ID,
            },
        });
        let swiz_lhs = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float2_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Swizzle {
                base: v_ref,
                components: vec![0, 2], // .xz
            },
        });
        let one = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 1.0 },
        });
        let splat2 = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float2_ty,
            is_compile_time_constant: true,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::ConstructorSplat { arg: one },
        });
        let assign = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float2_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::Eq,
                left: swiz_lhs,
                right: splat2,
            },
        });
        let s1 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: assign },
        });

        // Short-circuit `true && false` -> emits OpPhi
        let b_true = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: bool_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 1.0 },
        });
        let b_false = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: bool_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 0.0 },
        });
        let land = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: bool_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Binary {
                op: OperatorKind::LogicalAnd,
                left: b_true,
                right: b_false,
            },
        });
        let s2 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: land },
        });

        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![v_decl, s1, s2],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &SpirvSettings::default());
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);
        // Swizzle store `v.xz = rhs` shuffles components (3, 1, 4) from virtual (v.x, v.y, v.z, rhs.x, rhs.y).
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::VECTOR_SHUFFLE && args.len() == 7 && &args[4..] == &[3, 1, 4]
        }));
        assert!(insts.iter().any(|(op, _)| *op == spv_op::PHI));
    }

    #[test]
    fn test_subgroup_capability_and_unsupported_error() {
        let mut prog = make_base_program();
        let float_ty = prog.builtins.float_ty;
        let param = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "x".to_string(),
            layout: Layout::default(),
            type_id: float_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Parameter,
            is_builtin: false,
        });
        let sg_add = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "subgroupAdd".to_string(),
            mangled_name: "subgroupAdd".to_string(),
            description: "float subgroupAdd(float)".to_string(),
            return_type: float_ty,
            params: vec![param],
            intrinsic_kind: IntrinsicKind::SubgroupAdd,
            is_main: false,
            has_definition: false,
        });
        let lit = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::Literal { value: 2.0 },
        });
        let call = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::range(10, 24),
            type_id: float_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::FunctionCall {
                func: sg_add,
                args: vec![lit],
            },
        });
        let stmt = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: call },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![stmt],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let mut settings = SpirvSettings::default();
        settings.kind = ProgramKind::Compute as i8;

        // Without subgroup_support -> error!
        let mut p_err = prog.clone();
        let err_out = generate_spirv(&mut p_err, &SpirvCaps::default(), &settings);
        assert!(!err_out.ok());
        assert_eq!(err_out.errors[0].1, "'subgroupAdd' not supported");
        assert_eq!(err_out.errors[0].0, Position::range(10, 24));

        // With subgroup_support -> emits GroupNonUniform + GroupNonUniformArithmetic + OpGroupNonUniformFAdd!
        let mut caps = SpirvCaps::default();
        caps.subgroup_support = true;
        let ok_out = generate_spirv(&mut prog, &caps, &settings);
        assert!(ok_out.ok(), "{:?}", ok_out.errors);
        let insts = decode_instructions(&ok_out.words);
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::CAPABILITY && args == &[capability::GROUP_NON_UNIFORM]
        }));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::CAPABILITY && args == &[capability::GROUP_NON_UNIFORM_ARITHMETIC]
        }));
        assert!(insts
            .iter()
            .any(|(op, _)| *op == spv_op::GROUP_NON_UNIFORM_F_ADD));
    }

    #[test]
    fn test_atomic_and_rtflip_fragcoord() {
        let mut prog = make_base_program();
        let float4_ty = prog.builtins.float4_ty;
        let uint_ty = prog.builtins.uint_ty;
        let atomic_ty = prog.builtins.atomic_uint_ty;

        let mut fc_layout = Layout::default();
        fc_layout.builtin = builtin_id::SK_FRAGCOORD;
        let frag_coord = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "sk_FragCoord".to_string(),
            layout: fc_layout,
            type_id: float4_ty,
            modifier_flags: modifier_flag::IN,
            storage: VariableStorage::Global,
            is_builtin: true,
        });
        prog.builtin_frag_coord_var = Some(frag_coord);
        let fc_decl = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: frag_coord,
                value: None,
            },
        });
        prog.elements.push(ProgramElementIr::GlobalVar {
            pos: Position::invalid(),
            var_decl: fc_decl,
        });

        let wg_atomic = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "counter".to_string(),
            layout: Layout::default(),
            type_id: atomic_ty,
            modifier_flags: modifier_flag::WORKGROUP,
            storage: VariableStorage::Global,
            is_builtin: false,
        });
        let wg_decl = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::VarDeclaration {
                var: wg_atomic,
                value: None,
            },
        });
        prog.elements.push(ProgramElementIr::GlobalVar {
            pos: Position::invalid(),
            var_decl: wg_decl,
        });

        let p0 = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "a".to_string(),
            layout: Layout::default(),
            type_id: atomic_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Parameter,
            is_builtin: false,
        });
        let p1 = prog.vars.len() as VarId;
        prog.vars.push(VarIr {
            pos: Position::invalid(),
            name: "v".to_string(),
            layout: Layout::default(),
            type_id: uint_ty,
            modifier_flags: modifier_flag::NONE,
            storage: VariableStorage::Parameter,
            is_builtin: false,
        });
        let atomic_add_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "atomicAdd".to_string(),
            mangled_name: "atomicAdd".to_string(),
            description: "uint atomicAdd(atomicUint, uint)".to_string(),
            return_type: uint_ty,
            params: vec![p0, p1],
            intrinsic_kind: IntrinsicKind::AtomicAdd,
            is_main: false,
            has_definition: false,
        });

        let fc_ref = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: float4_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: frag_coord,
                const_value_expr: INVALID_ID,
            },
        });
        let wg_ref = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: atomic_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::VariableReference {
                var: wg_atomic,
                const_value_expr: INVALID_ID,
            },
        });
        let one_u = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: uint_ty,
            is_compile_time_constant: true,
            has_constant_value: true,
            has_const_int: true,
            const_int_value: 1,
            node: ExprNode::Literal { value: 1.0 },
        });
        let add_call = prog.exprs.len() as ExprId;
        prog.exprs.push(ExprIr {
            pos: Position::invalid(),
            type_id: uint_ty,
            is_compile_time_constant: false,
            has_constant_value: false,
            has_const_int: false,
            const_int_value: 0,
            node: ExprNode::FunctionCall {
                func: atomic_add_fn,
                args: vec![wg_ref, one_u],
            },
        });
        let s1 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: fc_ref },
        });
        let s2 = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Expression { expr: add_call },
        });
        let body = prog.stmts.len() as StmtId;
        prog.stmts.push(StmtIr {
            pos: Position::invalid(),
            is_empty: false,
            node: StmtNode::Block {
                children: vec![s1, s2],
            },
        });
        let main_fn = prog.funcs.len() as FuncId;
        prog.funcs.push(FuncDeclIr {
            pos: Position::invalid(),
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            description: "void main()".to_string(),
            return_type: prog.builtins.void_ty,
            params: Vec::new(),
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            has_definition: true,
        });
        prog.elements.push(ProgramElementIr::Function {
            func: main_fn,
            body,
        });

        let mut settings = SpirvSettings::default();
        settings.rt_flip_offset = 16;
        settings.rt_flip_binding = 0;
        settings.rt_flip_set = 0;

        let out = generate_spirv(&mut prog, &SpirvCaps::default(), &settings);
        assert!(out.ok(), "{:?}", out.errors);
        let insts = decode_instructions(&out.words);
        assert!(insts.iter().any(|(op, _)| *op == spv_op::ATOMIC_I_ADD));
        assert!(insts.iter().any(|(op, _)| *op == spv_op::F_MUL));
        assert!(insts.iter().any(|(op, _)| *op == spv_op::F_ADD));
        assert!(insts.iter().any(|(op, args)| {
            *op == spv_op::MEMBER_DECORATE
                && args.get(2) == Some(&decoration::OFFSET)
                && args.get(3) == Some(&16)
        }));
    }
}
