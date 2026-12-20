//! Safe Rust implementation of SkSL Metal Shading Language (`MSL`) code generation
//! (Phase 3 Module P3.9, replacing `src/sksl/codegen/SkSLMetalCodeGenerator.cpp`).

#![forbid(unsafe_code)]

pub mod metal;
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
    use crate::metal::generate_metal;
    use crate::types::{
        modifier_flag, BuiltinTypeTag, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclIr,
        IntrinsicKind, Layout, LiteralValue, MemoryLayout, MemoryLayoutStandard, MetalSettings,
        MetalShaderCaps, NumberKind, OperatorKind, Position, PrettyPrint, ProgramElementIr,
        ProgramIr, ProgramKind, SpvDim, StmtIr, StmtNode, SwitchCaseIr, SwizzleComponent, TypeId,
        TypeIr, TypeKind, VarId, VarIr, VariableStorage, INVALID_ID, RTFLIP_FRAG_COORD,
        SK_CLOCKWISE_BUILTIN, SK_FRAGCOORD_BUILTIN,
        SK_GLOBALINVOCATIONID_BUILTIN, SK_INSTANCEID_BUILTIN, SK_LASTFRAGCOLOR_BUILTIN,
        SK_POSITION_BUILTIN, SK_SAMPLEMASKIN_BUILTIN, SK_SAMPLEMASK_BUILTIN,
        SK_SECONDARYFRAGCOLOR_BUILTIN, SK_SUBGROUPINVOCATIONID_BUILTIN, SK_VERTEXID_BUILTIN,
        TYPE_UNSIZED_ARRAY,
    };

    struct TestBuilder {
        ir: ProgramIr,
        t_void: TypeId,
        t_bool: TypeId,
        t_float: TypeId,
        t_half: TypeId,
        t_int: TypeId,
        t_uint: TypeId,
        t_ushort: TypeId,
        t_float2: TypeId,
        t_float3: TypeId,
        t_float4: TypeId,
        t_half2: TypeId,
        t_half4: TypeId,
        t_int4: TypeId,
        t_uint3: TypeId,
        t_uint4: TypeId,
        t_float2x2: TypeId,
        t_float3x3: TypeId,
        t_float4x4: TypeId,
        t_float3x2: TypeId,
        t_half2x2: TypeId,
        t_tex2d_sample: TypeId,
        t_tex2d_rw: TypeId,
        t_sampler2d: TypeId,
        t_atomic_uint: TypeId,
    }

    impl TestBuilder {
        fn new() -> Self {
            let mut ir = ProgramIr::new();

            let add_scalar = |ir: &mut ProgramIr,
                              name: &str,
                              nk: NumberKind,
                              hp: bool,
                              tag: BuiltinTypeTag| {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Scalar,
                    number_kind: nk,
                    texture_access: crate::types::TextureAccess::Sample,
                    resolved_type: id,
                    component_type: id,
                    texture_type: INVALID_ID,
                    columns: 1,
                    rows: 1,
                    slot_count: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: tag,
                    high_precision: hp,
                    fields: Vec::new(),
                })
            };

            let add_vec = |ir: &mut ProgramIr,
                           name: &str,
                           comp: TypeId,
                           cols: i32,
                           hp: bool,
                           tag: BuiltinTypeTag| {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Vector,
                    number_kind: NumberKind::Nonnumeric,
                    texture_access: crate::types::TextureAccess::Sample,
                    resolved_type: id,
                    component_type: comp,
                    texture_type: INVALID_ID,
                    columns: cols,
                    rows: 1,
                    slot_count: cols as usize,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: tag,
                    high_precision: hp,
                    fields: Vec::new(),
                })
            };

            let add_mat = |ir: &mut ProgramIr, name: &str, comp: TypeId, cols: i32, rows: i32| {
                let id = ir.types.len() as TypeId;
                let hp = ir.ty(comp).high_precision;
                ir.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Matrix,
                    number_kind: NumberKind::Nonnumeric,
                    texture_access: crate::types::TextureAccess::Sample,
                    resolved_type: id,
                    component_type: comp,
                    texture_type: INVALID_ID,
                    columns: cols,
                    rows,
                    slot_count: (cols * rows) as usize,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::None,
                    high_precision: hp,
                    fields: Vec::new(),
                })
            };

            let t_void_id = ir.types.len() as TypeId;
            let t_void = ir.add_type(TypeIr {
                name: "void".to_owned(),
                display_name: "void".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Void,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: t_void_id,
                component_type: t_void_id,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields: Vec::new(),
            });

            let t_bool = add_scalar(&mut ir, "bool", NumberKind::Boolean, false, BuiltinTypeTag::Bool);
            let t_float = add_scalar(&mut ir, "float", NumberKind::Float, true, BuiltinTypeTag::Float);
            let t_half = add_scalar(&mut ir, "half", NumberKind::Float, false, BuiltinTypeTag::Half);
            let t_int = add_scalar(&mut ir, "int", NumberKind::Signed, true, BuiltinTypeTag::Int);
            let t_uint = add_scalar(&mut ir, "uint", NumberKind::Unsigned, true, BuiltinTypeTag::UInt);
            let t_ushort = add_scalar(&mut ir, "ushort", NumberKind::Unsigned, false, BuiltinTypeTag::UShort);

            let t_float2 = add_vec(&mut ir, "float2", t_float, 2, true, BuiltinTypeTag::None);
            let t_float3 = add_vec(&mut ir, "float3", t_float, 3, true, BuiltinTypeTag::None);
            let t_float4 = add_vec(&mut ir, "float4", t_float, 4, true, BuiltinTypeTag::None);
            let t_half2 = add_vec(&mut ir, "half2", t_half, 2, false, BuiltinTypeTag::None);
            let t_half4 = add_vec(&mut ir, "half4", t_half, 4, false, BuiltinTypeTag::Half4);
            let t_int4 = add_vec(&mut ir, "int4", t_int, 4, true, BuiltinTypeTag::None);
            let t_uint3 = add_vec(&mut ir, "uint3", t_uint, 3, true, BuiltinTypeTag::None);
            let t_uint4 = add_vec(&mut ir, "uint4", t_uint, 4, true, BuiltinTypeTag::None);

            let t_float2x2 = add_mat(&mut ir, "float2x2", t_float, 2, 2);
            let t_float3x3 = add_mat(&mut ir, "float3x3", t_float, 3, 3);
            let t_float4x4 = add_mat(&mut ir, "float4x4", t_float, 4, 4);
            let t_float3x2 = add_mat(&mut ir, "float3x2", t_float, 3, 2);
            let t_half2x2 = add_mat(&mut ir, "half2x2", t_half, 2, 2);

            let tex_id = ir.types.len() as TypeId;
            let t_tex2d_sample = ir.add_type(TypeIr {
                name: "texture2D".to_owned(),
                display_name: "texture2D".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Texture,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: tex_id,
                component_type: tex_id,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields: Vec::new(),
            });

            let tex_rw_id = ir.types.len() as TypeId;
            let t_tex2d_rw = ir.add_type(TypeIr {
                name: "texture2D".to_owned(),
                display_name: "texture2D".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Texture,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::ReadWrite,
                resolved_type: tex_rw_id,
                component_type: tex_rw_id,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields: Vec::new(),
            });

            let smp_id = ir.types.len() as TypeId;
            let t_sampler2d = ir.add_type(TypeIr {
                name: "sampler2D".to_owned(),
                display_name: "sampler2D".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Sampler,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: smp_id,
                component_type: smp_id,
                texture_type: t_tex2d_sample,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields: Vec::new(),
            });

            let atomic_id = ir.types.len() as TypeId;
            let t_atomic_uint = ir.add_type(TypeIr {
                name: "atomicUint".to_owned(),
                display_name: "atomicUint".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Atomic,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: atomic_id,
                component_type: atomic_id,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::AtomicUInt,
                high_precision: true,
                fields: Vec::new(),
            });

            Self {
                ir,
                t_void,
                t_bool,
                t_float,
                t_half,
                t_int,
                t_uint,
                t_ushort,
                t_float2,
                t_float3,
                t_float4,
                t_half2,
                t_half4,
                t_int4,
                t_uint3,
                t_uint4,
                t_float2x2,
                t_float3x3,
                t_float4x4,
                t_float3x2,
                t_half2x2,
                t_tex2d_sample,
                t_tex2d_rw,
                t_sampler2d,
                t_atomic_uint,
            }
        }

        fn add_array_type(&mut self, comp: TypeId, size: i32) -> TypeId {
            let id = self.ir.types.len() as TypeId;
            let comp_slot = self.ir.ty(comp).slot_count;
            let name = if size == TYPE_UNSIZED_ARRAY {
                format!("{}[]", self.ir.ty(comp).name)
            } else {
                format!("{}[{}]", self.ir.ty(comp).name, size)
            };
            self.ir.add_type(TypeIr {
                name: name.clone(),
                display_name: name,
                pos: Position::INVALID,
                type_kind: TypeKind::Array,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: id,
                component_type: comp,
                texture_type: INVALID_ID,
                columns: size,
                rows: 1,
                slot_count: if size > 0 {
                    comp_slot * (size as usize)
                } else {
                    0
                },
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields: Vec::new(),
            })
        }

        fn add_struct_type(&mut self, name: &str, fields: Vec<FieldIr>) -> TypeId {
            let id = self.ir.types.len() as TypeId;
            let slot_count = fields.iter().map(|f| self.ir.ty(f.type_id).slot_count).sum();
            self.ir.add_type(TypeIr {
                name: name.to_owned(),
                display_name: name.to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Struct,
                number_kind: NumberKind::Nonnumeric,
                texture_access: crate::types::TextureAccess::Sample,
                resolved_type: id,
                component_type: id,
                texture_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count,
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                fields,
            })
        }

        fn add_var(
            &mut self,
            name: &str,
            ty: TypeId,
            flags: i32,
            storage: VariableStorage,
            layout: Layout,
        ) -> VarId {
            self.ir.add_var(VarIr {
                name: name.to_owned(),
                mangled_name: name.to_owned(),
                pos: Position::INVALID,
                type_id: ty,
                layout,
                modifier_flags: flags,
                storage,
                is_builtin: layout.builtin != -1,
            })
        }

        fn lit_f32(&mut self, v: f32) -> u32 {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_float,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Float(v),
                },
            })
        }

        fn lit_half(&mut self, v: f32) -> u32 {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_half,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Float(v),
                },
            })
        }

        fn lit_int(&mut self, v: i64) -> u32 {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_int,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Int(v),
                },
            })
        }

        fn lit_uint(&mut self, v: i64) -> u32 {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_uint,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Int(v),
                },
            })
        }

        fn var_ref(&mut self, var: VarId) -> u32 {
            let ty = self.ir.var(var).type_id;
            self.ir.add_expr(ExprNode {
                expr_type: ty,
                pos: Position::INVALID,
                kind: ExprIr::VariableReference { var },
            })
        }

        fn block(&mut self, children: Vec<u32>, is_scope: bool) -> u32 {
            let is_empty = children.iter().all(|&c| self.ir.stmt(c).is_empty);
            self.ir.add_stmt(StmtNode {
                is_empty,
                pos: Position::INVALID,
                kind: StmtIr::Block { is_scope, children },
            })
        }

        fn add_intrinsic(&mut self, name: &str, ret: TypeId, kind: IntrinsicKind) -> u32 {
            self.ir.add_func(FuncDeclIr {
                name: name.to_owned(),
                mangled_name: name.to_owned(),
                return_type: ret,
                modifier_flags: 0,
                intrinsic_kind: kind,
                is_main: false,
                params: Vec::new(),
                main_coords_param: None,
            })
        }
    }

    #[test]
    fn test_fragment_header_structs_and_reserved_words() {
        let mut b = TestBuilder::new();
        // Uniform named `fragment` (reserved word in MSL -> `_fragment`)
        let mut u_layout = Layout::default();
        u_layout.set = 0;
        let u_var = b.add_var("fragment", b.t_half4, modifier_flag::UNIFORM, VariableStorage::Global, u_layout);
        let u_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: u_var,
                base_type: b.t_half4,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: u_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Input with location=0 and flat modifier
        let mut in_layout = Layout::default();
        in_layout.location = 0;
        let in_var = b.add_var(
            "vertex",
            b.t_float2,
            modifier_flag::IN | modifier_flag::FLAT,
            VariableStorage::Global,
            in_layout,
        );
        let in_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: in_var,
                base_type: b.t_float2,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: in_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Main returning half4 uniform
        let ret_expr = b.var_ref(u_var);
        let ret_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Return {
                expr: Some(ret_expr),
            },
        });
        let body = b.block(vec![ret_stmt], true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_half4,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut settings = MetalSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), settings);
        assert!(out.errors.is_empty(), "unexpected errors: {:?}", out.errors);
        assert!(out.code.contains("#include <metal_stdlib>\n#include <simd/simd.h>\n"));
        assert!(out.code.contains("using namespace metal;\n"));
        assert!(out.code.contains("struct Uniforms {\n    half4 _fragment;\n};\n"));
        assert!(out.code.contains("struct Inputs {\n    float2 _vertex [[user(locn0) flat]];\n};\n"));
        assert!(out.code.contains("struct Outputs {\n    half4 sk_FragColor [[color(0)]];\n};\n"));
        assert!(out.code.contains("fragment Outputs fragmentMain(Inputs _in [[stage_in]], constant Uniforms& _uniforms [[buffer(0)]], bool _frontFacing [[front_facing]], float4 _fragCoord [[position]]) {\n"));
        assert!(out.code.contains("    _out.sk_FragColor = _uniforms._fragment;\n"));
        assert!(out.code.contains("    return _out;\n"));
    }

    #[test]
    fn test_memory_layout_metal_and_struct_padding() {
        let mut b = TestBuilder::new();
        let ml = MemoryLayout::new(MemoryLayoutStandard::Metal);
        assert_eq!(ml.size(&b.ir, b.t_bool), 1);
        assert_eq!(ml.size(&b.ir, b.t_half), 2);
        assert_eq!(ml.size(&b.ir, b.t_float), 4);
        assert_eq!(ml.size(&b.ir, b.t_float3), 16);
        assert_eq!(ml.alignment(&b.ir, b.t_float3), 16);
        assert_eq!(ml.size(&b.ir, b.t_float2x2), 16);

        let mut l0 = Layout::default();
        l0.offset = 0;
        let mut l1 = Layout::default();
        l1.offset = 16;
        let st = b.add_struct_type(
            "MyBlock",
            vec![
                FieldIr {
                    pos: Position::INVALID,
                    layout: l0,
                    modifier_flags: 0,
                    name: "a".to_owned(),
                    type_id: b.t_float,
                },
                FieldIr {
                    pos: Position::INVALID,
                    layout: l1,
                    modifier_flags: 0,
                    name: "b".to_owned(),
                    type_id: b.t_float4,
                },
            ],
        );
        b.ir.add_element(ProgramElementIr::StructDefinition { type_id: st }, false);

        let mut settings = MetalSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), settings);
        assert!(out.errors.is_empty());
        assert!(out.code.contains("struct MyBlock {\n    float a;\n    char pad0[12];\n    float4 b;\n};\n"));
    }

    #[test]
    fn test_struct_offset_error_diagnostics() {
        let mut b = TestBuilder::new();
        let mut l0 = Layout::default();
        l0.offset = 0;
        let mut l1 = Layout::default();
        l1.offset = 6; // misaligned for float4 (requires alignment 16)
        let st = b.add_struct_type(
            "BadStruct",
            vec![
                FieldIr {
                    pos: Position::INVALID,
                    layout: l0,
                    modifier_flags: 0,
                    name: "x".to_owned(),
                    type_id: b.t_float,
                },
                FieldIr {
                    pos: Position::INVALID,
                    layout: l1,
                    modifier_flags: 0,
                    name: "y".to_owned(),
                    type_id: b.t_float4,
                },
            ],
        );
        b.ir.add_element(ProgramElementIr::StructDefinition { type_id: st }, false);
        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), MetalSettings::default());
        assert_eq!(out.errors.len(), 1);
        assert_eq!(out.errors[0].1, "offset of field 'y' must be a multiple of 16");
    }

    #[test]
    fn test_sampler2d_polyfill_and_sharpen() {
        let mut b = TestBuilder::new();
        let mut layout = Layout::default();
        layout.binding = 2;
        let s_var = b.add_var("tex", b.t_sampler2d, 0, VariableStorage::Global, layout);
        let decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: s_var,
                base_type: b.t_sampler2d,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl,
                pos: Position::INVALID,
            },
            false,
        );

        let body = b.block(vec![], true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut settings = MetalSettings::default();
        settings.sharpen_textures = true;
        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), settings);
        assert!(out.errors.is_empty());
        assert!(out.code.contains("struct sampler2D {texture2d<half> tex;sampler smp;};"));
        assert!(out.code.contains("float b=-0.475)"));
        assert!(out.code.contains("texture2d<half> tex_Tex [[texture(2)]], sampler tex_Smplr [[sampler(2)]]"));
        assert!(out.code.contains("Globals _globals{{tex_Tex, tex_Smplr}};"));
    }

    #[test]
    fn test_matrix_polyfills_inverse_comp_mult_outer_product_equality_and_division() {
        let mut b = TestBuilder::new();
        let m_var = b.add_var("m", b.t_float2x2, 0, VariableStorage::Local, Layout::default());
        let n_var = b.add_var("n", b.t_float2x2, 0, VariableStorage::Local, Layout::default());
        let v_var = b.add_var("v", b.t_float2, 0, VariableStorage::Local, Layout::default());

        let f_inv = b.add_intrinsic("inverse", b.t_float2x2, IntrinsicKind::Inverse);
        let f_cm = b.add_intrinsic("matrixCompMult", b.t_float2x2, IntrinsicKind::MatrixCompMult);
        let f_op = b.add_intrinsic("outerProduct", b.t_float2x2, IntrinsicKind::OuterProduct);

        let m1 = b.var_ref(m_var);
        let inv_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_inv,
                args: vec![m1],
                const_int_arg: None,
            },
        });
        let m2 = b.var_ref(m_var);
        let n2 = b.var_ref(n_var);
        let cm_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_cm,
                args: vec![m2, n2],
                const_int_arg: None,
            },
        });
        let v1 = b.var_ref(v_var);
        let v2 = b.var_ref(v_var);
        let op_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_op,
                args: vec![v1, v2],
                const_int_arg: None,
            },
        });

        let m3 = b.var_ref(m_var);
        let n3 = b.var_ref(n_var);
        let eq_expr = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::EqEq,
                left: m3,
                right: n3,
            },
        });

        let m4 = b.var_ref(m_var);
        let n4 = b.var_ref(n_var);
        let div_expr = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Slash,
                left: m4,
                right: n4,
            },
        });

        let m5 = b.var_ref(m_var);
        let n5 = b.var_ref(n_var);
        let mul_eq = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::StarEq,
                left: m5,
                right: n5,
            },
        });

        let stmts: Vec<u32> = [inv_call, cm_call, op_call, eq_expr, div_expr, mul_eq]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    pos: Position::INVALID,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();
        let body = b.block(stmts, true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), MetalSettings::default());
        assert!(out.errors.is_empty());
        assert!(out.code.contains("mat2_inverse(m);"));
        assert!(out.code.contains("matrix<T, 2, 2> mat2_inverse(matrix<T, 2, 2> m)"));
        assert!(out.code.contains("matrixCompMult(matrix<T, C, R> a, const matrix<T, C, R> b)"));
        assert!(out.code.contains("outerProduct(const vec<T, R> a, const vec<T, C> b)"));
        assert!(out.code.contains("thread bool operator==(const float2x2 left, const float2x2 right);"));
        assert!(out.code.contains("thread float2x2 operator/(const float2x2 left, const float2x2 right)"));
        assert!(out.code.contains("thread float2x2& operator*=(thread float2x2& left, thread const float2x2& right)"));
    }

    #[test]
    fn test_out_param_hoisting_and_swizzle_compound_assign() {
        let mut b = TestBuilder::new();
        let p_in = b.add_var(
            "x",
            b.t_float2,
            modifier_flag::IN | modifier_flag::OUT,
            VariableStorage::Parameter,
            Layout::default(),
        );
        let helper_fn = b.ir.add_func(FuncDeclIr {
            name: "bump".to_owned(),
            mangled_name: "bump_vf2".to_owned(),
            return_type: b.t_float,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![p_in],
            main_coords_param: None,
        });
        let helper_ret = b.lit_f32(1.0);
        let helper_ret_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Return {
                expr: Some(helper_ret),
            },
        });
        let helper_body = b.block(vec![helper_ret_stmt], true);
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: helper_fn,
                body: helper_body,
            },
            false,
        );

        let v = b.add_var("v", b.t_float4, 0, VariableStorage::Local, Layout::default());
        let v_ref = b.var_ref(v);
        let swiz = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::Swizzle {
                base: v_ref,
                components: vec![SwizzleComponent::X, SwizzleComponent::Y],
            },
        });
        let call = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: helper_fn,
                args: vec![swiz],
                const_int_arg: None,
            },
        });
        let call_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: call,
                has_side_effects: true,
            },
        });

        // Swizzle compound assign: v.xy *= 2.0
        let v_ref2 = b.var_ref(v);
        let swiz2 = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::Swizzle {
                base: v_ref2,
                components: vec![SwizzleComponent::X, SwizzleComponent::Y],
            },
        });
        let two = b.lit_f32(2.0);
        let comp_assign = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::StarEq,
                left: swiz2,
                right: two,
            },
        });
        let ca_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: comp_assign,
                has_side_effects: true,
            },
        });

        // Swizzle index rewrite: v.zyx[i] -> v[uint3(2, 1, 0)[i]]
        let i_var = b.add_var("i", b.t_int, 0, VariableStorage::Local, Layout::default());
        let v_ref3 = b.var_ref(v);
        let swiz3 = b.ir.add_expr(ExprNode {
            expr_type: b.t_float3,
            pos: Position::INVALID,
            kind: ExprIr::Swizzle {
                base: v_ref3,
                components: vec![
                    SwizzleComponent::Z,
                    SwizzleComponent::Y,
                    SwizzleComponent::X,
                ],
            },
        });
        let i_ref = b.var_ref(i_var);
        let idx_expr = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::Index {
                base: swiz3,
                index: i_ref,
            },
        });
        let idx_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: idx_expr,
                has_side_effects: true,
            },
        });

        let main_body = b.block(vec![call_stmt, ca_stmt, idx_stmt], true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body: main_body,
            },
            false,
        );

        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), MetalSettings::default());
        assert!(out.errors.is_empty());
        assert!(out.code.contains("float bump_vf2(thread float2& x)"));
        assert!(out.code.contains("    float2 _skTemp0;\n    float _skTemp1;\n"));
        assert!(out.code.contains("((_skTemp1 = bump_vf2((_skTemp0 = v.xy))), (v.xy = _skTemp0), _skTemp1);"));
        assert!(out.code.contains("v.xy = v.xy * 2.0;"));
        assert!(out.code.contains("v[uint3(2, 1, 0)[i]];"));
    }

    #[test]
    fn test_compute_shader_threadgroups_atomics_and_subgroups() {
        let mut b = TestBuilder::new();

        // Compute builtin input sk_GlobalInvocationID
        let mut gid_layout = Layout::default();
        gid_layout.builtin = SK_GLOBALINVOCATIONID_BUILTIN;
        let gid_var = b.add_var(
            "sk_GlobalInvocationID",
            b.t_uint3,
            modifier_flag::IN,
            VariableStorage::Global,
            gid_layout,
        );
        let gid_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: gid_var,
                base_type: b.t_uint3,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: gid_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Workgroup atomic variable
        let wg_var = b.add_var(
            "counter",
            b.t_atomic_uint,
            modifier_flag::WORKGROUP,
            VariableStorage::Global,
            Layout::default(),
        );
        let wg_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: wg_var,
                base_type: b.t_atomic_uint,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: wg_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Storage buffer with unsized array
        let unsized_f = b.add_array_type(b.t_float, TYPE_UNSIZED_ARRAY);
        let buf_struct = b.add_struct_type(
            "DataBuf",
            vec![FieldIr {
                pos: Position::INVALID,
                layout: Layout::default(),
                modifier_flags: 0,
                name: "values".to_owned(),
                type_id: unsized_f,
            }],
        );
        let mut buf_layout = Layout::default();
        buf_layout.binding = 0;
        let buf_var = b.add_var(
            "buf",
            buf_struct,
            modifier_flag::BUFFER,
            VariableStorage::InterfaceBlock,
            buf_layout,
        );
        b.ir.add_element(
            ProgramElementIr::InterfaceBlock {
                var: buf_var,
                type_name: "DataBuf".to_owned(),
                struct_type: buf_struct,
                instance_name: "buf".to_owned(),
                array_size: 0,
            },
            false,
        );

        let f_atomic_add = b.add_intrinsic("atomicAdd", b.t_uint, IntrinsicKind::AtomicAdd);
        let f_barrier = b.add_intrinsic("workgroupBarrier", b.t_void, IntrinsicKind::WorkgroupBarrier);
        let f_sb = b.add_intrinsic("subgroupBroadcast", b.t_uint, IntrinsicKind::SubgroupBroadcast);

        let wg_ref = b.var_ref(wg_var);
        let one_u = b.lit_uint(1);
        let add_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_atomic_add,
                args: vec![wg_ref, one_u],
                const_int_arg: None,
            },
        });
        let bar_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_void,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_barrier,
                args: vec![],
                const_int_arg: None,
            },
        });
        let lane_val = b.lit_uint(7);
        let lane_idx = b.lit_int(3);
        let sb_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_sb,
                args: vec![lane_val, lane_idx],
                const_int_arg: Some(3),
            },
        });

        let stmts: Vec<u32> = [add_call, bar_call, sb_call]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    pos: Position::INVALID,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();
        let body = b.block(stmts, true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut settings = MetalSettings::default();
        settings.kind = ProgramKind::Compute as i8;
        let mut caps = MetalShaderCaps::default();
        caps.subgroup_support = true;

        let out = generate_metal(&b.ir, &caps, settings);
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert!(out.code.contains("struct Threadgroups {\n    atomic_uint counter;\n};\n"));
        assert!(out.code.contains("float values[1];"));
        assert!(out.code.contains("kernel void computeMain(uint3 sk_GlobalInvocationID [[thread_position_in_grid]], device DataBuf& buf [[buffer(0)]])"));
        assert!(out.code.contains("threadgroup Threadgroups _threadgroups{{}};"));
        assert!(out.code.contains("Inputs _in = { sk_GlobalInvocationID };"));
        assert!(out.code.contains("atomic_fetch_add_explicit(&_threadgroups.counter, 1u, memory_order_relaxed);"));
        assert!(out.code.contains("threadgroup_barrier(mem_flags::mem_threadgroup);"));
        assert!(out.code.contains("simd_broadcast(7u, ushort(3));"));
        assert!(out.code.contains("return;\n"));

        // Verify subgroup error when subgroup_support == false
        caps.subgroup_support = false;
        let err_out = generate_metal(&b.ir, &caps, settings);
        assert_eq!(err_out.errors.len(), 1);
        assert_eq!(err_out.errors[0].1, "'subgroupBroadcast' not supported");
    }

    #[test]
    fn test_rtflip_fragcoord_clockwise_dfdy_and_fbfetch() {
        let mut b = TestBuilder::new();
        let mut fc_layout = Layout::default();
        fc_layout.builtin = SK_FRAGCOORD_BUILTIN;
        let fc_var = b.add_var("sk_FragCoord", b.t_float4, 0, VariableStorage::Global, fc_layout);

        let mut cw_layout = Layout::default();
        cw_layout.builtin = SK_CLOCKWISE_BUILTIN;
        let cw_var = b.add_var("sk_Clockwise", b.t_bool, 0, VariableStorage::Global, cw_layout);

        let mut lfc_layout = Layout::default();
        lfc_layout.builtin = SK_LASTFRAGCOLOR_BUILTIN;
        let lfc_var = b.add_var("sk_LastFragColor", b.t_half4, 0, VariableStorage::Global, lfc_layout);

        let mut smi_layout = Layout::default();
        smi_layout.builtin = SK_SAMPLEMASKIN_BUILTIN;
        let smi_var = b.add_var("sk_SampleMaskIn", b.t_uint, 0, VariableStorage::Global, smi_layout);

        let mut sm_layout = Layout::default();
        sm_layout.builtin = SK_SAMPLEMASK_BUILTIN;
        let sm_var = b.add_var("sk_SampleMask", b.t_uint, 0, VariableStorage::Global, sm_layout);
        let sm_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: sm_var,
                base_type: b.t_uint,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: sm_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let f_dfdy = b.add_intrinsic("dFdy", b.t_float4, IntrinsicKind::DFdy);
        let e_fc = b.var_ref(fc_var);
        let e_dfdy = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_dfdy,
                args: vec![e_fc],
                const_int_arg: None,
            },
        });
        let e_cw = b.var_ref(cw_var);
        let e_lfc = b.var_ref(lfc_var);
        let e_smi = b.var_ref(smi_var);

        let stmts: Vec<u32> = [e_dfdy, e_cw, e_lfc, e_smi]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    pos: Position::INVALID,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();
        let body = b.block(stmts, true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut settings = MetalSettings::default();
        settings.rt_flip_uniform = RTFLIP_FRAG_COORD;
        settings.use_last_frag_color = true;
        settings.output_secondary_color = true;

        let mut caps = MetalShaderCaps::default();
        caps.fb_fetch_color_name = Some("sk_LastFragColor".to_owned());
        caps.dual_source_blending_support = true;

        let out = generate_metal(&b.ir, &caps, settings);
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert!(out.code.contains("struct sksl_synthetic_uniforms {float2 u_skRTFlip;};"));
        assert!(out.code.contains("half4 sk_SecondaryFragColor [[color(0), index(1)]];"));
        assert!(out.code.contains("uint sk_SampleMask [[sample_mask]];"));
        assert!(out.code.contains("constant sksl_synthetic_uniforms& _anonInterface0 [[buffer(1)]]"));
        assert!(out.code.contains(", uint sk_SampleMaskIn [[sample_mask]]"));
        assert!(out.code.contains(", half4 sk_LastFragColor [[color(0)]]\n"));
        assert!(out.code.contains("(_anonInterface0.u_skRTFlip.y * dfdy(float4(_fragCoord.x, _anonInterface0.u_skRTFlip.x + _anonInterface0.u_skRTFlip.y * _fragCoord.y, 0.0, _fragCoord.w)))"));
        assert!(out.code.contains("(_anonInterface0.u_skRTFlip.y < 0 ? _frontFacing : !_frontFacing);"));
    }

    #[test]
    fn test_intrinsics_bitops_pack_mod_scalarized_and_matrix_constructors() {
        let mut b = TestBuilder::new();
        let x_var = b.add_var("x", b.t_int, 0, VariableStorage::Local, Layout::default());
        let u_var = b.add_var("u", b.t_uint, 0, VariableStorage::Local, Layout::default());
        let f_var = b.add_var("f", b.t_float, 0, VariableStorage::Local, Layout::default());
        let v_var = b.add_var("v", b.t_float2, 0, VariableStorage::Local, Layout::default());
        let h2_var = b.add_var("h2", b.t_half2, 0, VariableStorage::Local, Layout::default());
        let m2_var = b.add_var("m2", b.t_float2x2, 0, VariableStorage::Local, Layout::default());
        let arr_f = b.add_array_type(b.t_float, 2);
        let arr_h = b.add_array_type(b.t_half, 2);
        let ah_var = b.add_var("ah", arr_h, 0, VariableStorage::Local, Layout::default());

        let f_mod = b.add_intrinsic("mod", b.t_float, IntrinsicKind::Mod);
        let f_bitcount = b.add_intrinsic("bitCount", b.t_int, IntrinsicKind::BitCount);
        let f_flsb = b.add_intrinsic("findLSB", b.t_int, IntrinsicKind::FindLSB);
        let f_fmsb = b.add_intrinsic("findMSB", b.t_int, IntrinsicKind::FindMSB);
        let f_sign = b.add_intrinsic("sign", b.t_int, IntrinsicKind::Sign);
        let f_min = b.add_intrinsic("min", b.t_float2, IntrinsicKind::Min);
        let f_pack = b.add_intrinsic("packHalf2x16", b.t_uint, IntrinsicKind::PackHalf2x16);

        let e_f1 = b.var_ref(f_var);
        let e_f2 = b.lit_f32(3.0);
        let e_mod = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_mod,
                args: vec![e_f1, e_f2],
                const_int_arg: None,
            },
        });
        let e_u1 = b.var_ref(u_var);
        let e_bc = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_bitcount,
                args: vec![e_u1],
                const_int_arg: None,
            },
        });
        let e_x1 = b.var_ref(x_var);
        let e_lsb = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_flsb,
                args: vec![e_x1],
                const_int_arg: None,
            },
        });
        let e_x2 = b.var_ref(x_var);
        let e_msb = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_fmsb,
                args: vec![e_x2],
                const_int_arg: None,
            },
        });
        let e_x3 = b.var_ref(x_var);
        let e_sign = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_sign,
                args: vec![e_x3],
                const_int_arg: None,
            },
        });
        let e_v1 = b.var_ref(v_var);
        let e_v2 = b.lit_f32(1.0);
        let e_min = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_min,
                args: vec![e_v1, e_v2],
                const_int_arg: None,
            },
        });
        let e_h2 = b.var_ref(h2_var);
        let e_pack = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_pack,
                args: vec![e_h2],
                const_int_arg: None,
            },
        });

        // Matrix resize float2x2 -> float3x3
        let e_m2 = b.var_ref(m2_var);
        let e_mresize = b.ir.add_expr(ExprNode {
            expr_type: b.t_float3x3,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorMatrixResize {
                type_id: b.t_float3x3,
                arg: e_m2,
            },
        });

        // Array cast half[2] -> float[2]
        let e_ah = b.var_ref(ah_var);
        let e_acast = b.ir.add_expr(ExprNode {
            expr_type: arr_f,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorArrayCast {
                type_id: arr_f,
                arg: e_ah,
            },
        });

        // float4(float2x2)
        let e_m2b = b.var_ref(m2_var);
        let e_vfromm = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorCompound {
                type_id: b.t_float4,
                args: vec![e_m2b],
            },
        });

        // Inline matrix compound: float3x2(v, 3.0, 4.0, 5.0, 6.0)
        let e_v3 = b.var_ref(v_var);
        let l3 = b.lit_f32(3.0);
        let l4 = b.lit_f32(4.0);
        let l5 = b.lit_f32(5.0);
        let l6 = b.lit_f32(6.0);
        let e_mcomp = b.ir.add_expr(ExprNode {
            expr_type: b.t_float3x2,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorCompound {
                type_id: b.t_float3x2,
                args: vec![e_v3, l3, l4, l5, l6],
            },
        });

        // Prefix/postfix matrix unary ops: -m2, ++m2, m2--
        let e_m2c = b.var_ref(m2_var);
        let e_neg = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::Prefix {
                op: OperatorKind::Minus,
                operand: e_m2c,
            },
        });
        let e_m2d = b.var_ref(m2_var);
        let e_post = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::Postfix {
                op: OperatorKind::MinusMinus,
                operand: e_m2d,
            },
        });

        let stmts: Vec<u32> = [
            e_mod, e_bc, e_lsb, e_msb, e_sign, e_min, e_pack, e_mresize, e_acast, e_vfromm,
            e_mcomp, e_neg, e_post,
        ]
        .into_iter()
        .map(|e| {
            b.ir.add_stmt(StmtNode {
                is_empty: false,
                pos: Position::INVALID,
                kind: StmtIr::Expression {
                    expr: e,
                    has_side_effects: true,
                },
            })
        })
        .collect();
        let body = b.block(stmts, true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut caps = MetalShaderCaps::default();
        caps.vector_clamp_min_max_support = false;
        let out = generate_metal(&b.ir, &caps, MetalSettings::default());
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert!(out.code.contains("floor(_skTemp0 / _skTemp1))"));
        assert!(out.code.contains("int(popcount(u));"));
        assert!(out.code.contains("select((ctz(_skTemp2)), int(-1), _skTemp2 == int(0)));"));
        assert!(out.code.contains("select(31 - (clz(_skTemp4)), int(-1), _skTemp4 == int(0)));"));
        assert!(out.code.contains("select(select(int(0), int(-1), _skTemp5 < 0), int(1), _skTemp5 > 0));"));
        assert!(out.code.contains("float2(min(v.x, 1.0), min(v.y, 1.0));"));
        assert!(out.code.contains("as_type<uint>(half2(h2));"));
        assert!(out.code.contains("float3x3_from_float2x2(m2);"));
        assert!(out.code.contains("return float3x3(float3(x0[0].xy, 0.0), float3(x0[1].xy, 0.0), float3(0.0, 0.0, 1.0));"));
        assert!(out.code.contains("array_of_float_from_half(ah);"));
        assert!(out.code.contains("float4_from_float2x2(m2);"));
        assert!(out.code.contains("float3x2(v, float2(3.0, 4.0), float2(5.0, 6.0));"));
        assert!(out.code.contains("(-1.0 * m2);"));
        assert!(out.code.contains("-= float2x2(1.0, 1.0, 1.0, 1.0)), _skTemp6);"));
    }

    #[test]
    fn test_vertex_shader_attributes_control_flow_and_literals() {
        let mut b = TestBuilder::new();

        // Vertex input attr
        let mut pos_layout = Layout::default();
        pos_layout.location = 0;
        let pos_var = b.add_var("pos", b.t_float2, modifier_flag::IN, VariableStorage::Global, pos_layout);
        let pos_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: pos_var,
                base_type: b.t_float2,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: pos_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Vertex output with noperspective
        let mut uv_layout = Layout::default();
        uv_layout.location = 1;
        let uv_var = b.add_var(
            "uv",
            b.t_float2,
            modifier_flag::OUT | modifier_flag::NO_PERSPECTIVE,
            VariableStorage::Global,
            uv_layout,
        );
        let uv_decl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: uv_var,
                base_type: b.t_float2,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(
            ProgramElementIr::GlobalVar {
                decl: uv_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // sk_PerVertex field access for sk_Position
        let mut per_v_pos_layout = Layout::default();
        per_v_pos_layout.builtin = SK_POSITION_BUILTIN;
        let per_v_struct = b.add_struct_type(
            "sk_PerVertex",
            vec![FieldIr {
                pos: Position::INVALID,
                layout: per_v_pos_layout,
                modifier_flags: 0,
                name: "sk_Position".to_owned(),
                type_id: b.t_float4,
            }],
        );
        let per_v_var = b.add_var(
            "sk_PerVertex",
            per_v_struct,
            0,
            VariableStorage::InterfaceBlock,
            Layout::default(),
        );
        b.ir.add_element(
            ProgramElementIr::InterfaceBlock {
                var: per_v_var,
                type_name: "sk_PerVertex".to_owned(),
                struct_type: per_v_struct,
                instance_name: String::new(),
                array_size: 0,
            },
            false,
        );

        let mut vid_layout = Layout::default();
        vid_layout.builtin = SK_VERTEXID_BUILTIN;
        let vid_var = b.add_var("sk_VertexID", b.t_int, 0, VariableStorage::Global, vid_layout);

        let mut iid_layout = Layout::default();
        iid_layout.builtin = SK_INSTANCEID_BUILTIN;
        let iid_var = b.add_var("sk_InstanceID", b.t_int, 0, VariableStorage::Global, iid_layout);

        // Switch statement + half literal + ushort literal
        let vid_ref = b.var_ref(vid_var);
        let iid_ref = b.var_ref(iid_var);
        let half_lit = b.lit_half(0.5);
        let half_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: half_lit,
                has_side_effects: true,
            },
        });
        let brk = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Break,
        });
        let case_blk = b.block(vec![half_stmt, brk], false);
        let sw = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Switch {
                value: vid_ref,
                cases: vec![
                    SwitchCaseIr {
                        is_default: false,
                        value: 0,
                        stmt: case_blk,
                    },
                    SwitchCaseIr {
                        is_default: true,
                        value: 0,
                        stmt: brk,
                    },
                ],
            },
        });

        let pv_ref = b.var_ref(per_v_var);
        let fa_pos = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4,
            pos: Position::INVALID,
            kind: ExprIr::FieldAccess {
                base: pv_ref,
                field_index: 0,
                owner_kind: FieldAccessOwnerKind::AnonymousInterfaceBlock,
            },
        });
        let zero_f = b.lit_f32(0.0);
        let pos_splat = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorSplat {
                type_id: b.t_float4,
                arg: zero_f,
            },
        });
        let assign_pos = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: fa_pos,
                right: pos_splat,
            },
        });
        let assign_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: assign_pos,
                has_side_effects: true,
            },
        });
        let iid_stmt = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: iid_ref,
                has_side_effects: true,
            },
        });

        let body = b.block(vec![sw, assign_stmt, iid_stmt], true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let mut settings = MetalSettings::default();
        settings.kind = ProgramKind::Vertex as i8;
        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), settings);
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert!(out.code.contains("float2 pos  [[attribute(0)]];"));
        assert!(out.code.contains("float4 sk_Position [[position]];"));
        assert!(out.code.contains("float2 uv [[user(locn1) center_no_perspective]];"));
        assert!(out.code.contains("float sk_PointSize [[point_size]];"));
        assert!(out.code.contains("vertex Outputs vertexMain(Inputs _in [[stage_in]], uint sk_VertexID [[vertex_id]], uint sk_InstanceID [[instance_id]])"));
        assert!(out.code.contains("0.5h;"));
        assert!(out.code.contains("_out.sk_Position = float4(0.0);"));
        assert!(out.code.contains("sk_InstanceID;"));
    }

    #[test]
    fn test_error_diagnostics_secondary_color_subgroup_builtin_and_return_type() {
        let mut b = TestBuilder::new();
        let mut sec_layout = Layout::default();
        sec_layout.builtin = SK_SECONDARYFRAGCOLOR_BUILTIN;
        let sec_var = b.add_var(
            "sk_SecondaryFragColor",
            b.t_half4,
            0,
            VariableStorage::Global,
            sec_layout,
        );
        let mut sg_layout = Layout::default();
        sg_layout.builtin = SK_SUBGROUPINVOCATIONID_BUILTIN;
        let sg_var = b.add_var(
            "sk_SubgroupInvocationID",
            b.t_uint,
            0,
            VariableStorage::Global,
            sg_layout,
        );

        let e_sec = b.var_ref(sec_var);
        let e_sg = b.var_ref(sg_var);
        let s1 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: e_sec,
                has_side_effects: true,
            },
        });
        let s2 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Expression {
                expr: e_sg,
                has_side_effects: true,
            },
        });
        let bad_ret_expr = b.lit_f32(1.0);
        let s3 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Return {
                expr: Some(bad_ret_expr),
            },
        });
        let body = b.block(vec![s1, s2, s3], true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_float,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), MetalSettings::default());
        assert_eq!(out.errors.len(), 3);
        assert_eq!(out.errors[0].1, "'sk_SecondaryFragColor' not supported");
        assert_eq!(out.errors[1].1, "'sk_SubgroupInvocationID' not supported");
        assert_eq!(out.errors[2].1, "Metal does not support returning 'float' from main()");
    }

    #[test]
    fn test_textures_array_struct_equality_precedence_and_extra_types() {
        let mut b = TestBuilder::new();
        // Global textures (sample & read_write)
        let mut t0_l = Layout::default();
        t0_l.binding = 0;
        let tex_ro = b.add_var("tSample", b.t_tex2d_sample, 0, VariableStorage::Global, t0_l);
        let d0 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: tex_ro,
                base_type: b.t_tex2d_sample,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: d0, pos: Position::INVALID }, false);

        let mut t1_l = Layout::default();
        t1_l.binding = 1;
        let tex_rw = b.add_var("tRW", b.t_tex2d_rw, 0, VariableStorage::Global, t1_l);
        let d1 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: tex_rw,
                base_type: b.t_tex2d_rw,
                array_size: 0,
                value: None,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: d1, pos: Position::INVALID }, false);

        // Struct containing array -> triggers array equality + struct equality helpers
        let arr_i = b.add_array_type(b.t_int, 2);
        let st = b.add_struct_type(
            "Pair",
            vec![
                FieldIr {
                    pos: Position::INVALID,
                    layout: Layout::default(),
                    modifier_flags: 0,
                    name: "vals".to_owned(),
                    type_id: arr_i,
                },
                FieldIr {
                    pos: Position::INVALID,
                    layout: Layout::default(),
                    modifier_flags: 0,
                    name: "flag".to_owned(),
                    type_id: b.t_bool,
                },
            ],
        );
        b.ir.add_element(ProgramElementIr::StructDefinition { type_id: st }, false);

        let s_a = b.add_var("a", st, 0, VariableStorage::Local, Layout::default());
        let s_b = b.add_var("b", st, 0, VariableStorage::Local, Layout::default());
        let m4 = b.add_var("m4", b.t_float4x4, 0, VariableStorage::Local, Layout::default());
        let hm2 = b.add_var("hm2", b.t_half2x2, 0, VariableStorage::Local, Layout::default());
        let i4 = b.add_var("i4", b.t_int4, 0, VariableStorage::Local, Layout::default());
        let u4 = b.add_var("u4", b.t_uint4, 0, VariableStorage::Local, Layout::default());

        let f_inv4 = b.add_intrinsic("inverse", b.t_float4x4, IntrinsicKind::Inverse);
        let f_fmsb4 = b.add_intrinsic("findMSB", b.t_int4, IntrinsicKind::FindMSB);
        let f_tread = b.add_intrinsic("textureRead", b.t_half4, IntrinsicKind::TextureRead);
        let f_twrite = b.add_intrinsic("textureWrite", b.t_void, IntrinsicKind::TextureWrite);
        let f_tsize = b.add_intrinsic("textureSize", b.t_uint4, IntrinsicKind::TextureSize);

        // Pair == Pair
        let sa_r = b.var_ref(s_a);
        let sb_r = b.var_ref(s_b);
        let eq_st = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::EqEq,
                left: sa_r,
                right: sb_r,
            },
        });

        // inverse(m4)
        let m4_r = b.var_ref(m4);
        let inv4 = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4x4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_inv4,
                args: vec![m4_r],
                const_int_arg: None,
            },
        });

        // -hm2 -> (-1.0h * hm2)
        let hm2_r = b.var_ref(hm2);
        let neg_hm2 = b.ir.add_expr(ExprNode {
            expr_type: b.t_half2x2,
            pos: Position::INVALID,
            kind: ExprIr::Prefix {
                op: OperatorKind::Minus,
                operand: hm2_r,
            },
        });

        // findMSB(i4) -> note: vector int4 has is_signed()==false, component is_signed()==true!
        let i4_r = b.var_ref(i4);
        let msb_i4 = b.ir.add_expr(ExprNode {
            expr_type: b.t_int4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_fmsb4,
                args: vec![i4_r],
                const_int_arg: None,
            },
        });

        // ushort literal + logical xor + operator precedence: (1u ^^ (u4 == u4))
        let us_lit = b.ir.add_expr(ExprNode {
            expr_type: b.t_ushort,
            pos: Position::INVALID,
            kind: ExprIr::Literal {
                value: LiteralValue::Int(0x1_0005),
            },
        });
        let u4_a = b.var_ref(u4);
        let u4_b = b.var_ref(u4);
        let u4_eq = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::EqEq,
                left: u4_a,
                right: u4_b,
            },
        });
        let b_true = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Literal {
                value: LiteralValue::Bool(true),
            },
        });
        let lxor = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::LogicalXor,
                left: b_true,
                right: u4_eq,
            },
        });

        // textureRead / textureWrite / textureSize
        let tro_r1 = b.var_ref(tex_ro);
        let c0 = b.lit_uint(0);
        let tr_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_tread,
                args: vec![tro_r1, c0],
                const_int_arg: None,
            },
        });
        let trw_r = b.var_ref(tex_rw);
        let c1 = b.lit_uint(1);
        let tw_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_void,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_twrite,
                args: vec![trw_r, c1, tr_call],
                const_int_arg: None,
            },
        });
        let tro_r2 = b.var_ref(tex_ro);
        let tsz_call = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: f_tsize,
                args: vec![tro_r2],
                const_int_arg: None,
            },
        });

        let stmts: Vec<u32> = [eq_st, inv4, neg_hm2, msb_i4, us_lit, lxor, tw_call, tsz_call]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    pos: Position::INVALID,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();
        let body = b.block(stmts, true);
        let main_fn = b.ir.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: main_fn,
                body,
            },
            false,
        );

        let out = generate_metal(&b.ir, &MetalShaderCaps::default(), MetalSettings::default());
        assert!(out.errors.is_empty(), "errors: {:?}", out.errors);
        assert!(out.code.contains("texture2d<half> tSample [[texture(0)]]"));
        assert!(out.code.contains("texture2d<half, access::read_write> tRW [[texture(1)]]"));
        assert!(out.code.contains("bool operator==(const array_ref<T1> left, const array_ref<T2> right)"));
        assert!(out.code.contains("thread bool operator==(thread const Pair& left, thread const Pair& right)"));
        assert!(out.code.contains("mat4_inverse(m4);"));
        assert!(out.code.contains("(-1.0h * hm2);"));
        assert!(out.code.contains("5u;"));
        assert!(out.code.contains("true != all(u4 == u4);"));
        assert!(out.code.contains("_globals.tRW.write(_globals.tSample.read(0u), 1u);"));
        assert!(out.code.contains("uint2(_globals.tSample.get_width(), _globals.tSample.get_height());"));
    }
}
