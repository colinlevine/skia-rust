#![forbid(unsafe_code)]

//! Safe Rust port of Google Skia's SkSL WGSL code generator (`SkSLWGSLCodeGenerator.cpp`).
//!
//! Phase 3 Module P3.11 (`skia-rs-sksl-wgsl`): zero `unsafe`, zero external crates.io
//! dependencies, byte-for-byte compatible with Skia's `SkSL::ToWGSL`.

pub mod types;
pub mod wgsl;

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

pub use types::{
    BuiltinTypeTag, Diagnostic, ElementId, ExprId, ExprIr, ExprNode, FieldAccessOwnerKind,
    FieldIr, FuncDeclId, FuncDeclIr, IncludeSyntheticCode, IntrinsicKind, Layout, LiteralValue,
    MemoryLayout, MemoryLayoutStandard, NumberKind, OperatorKind, OperatorPrecedence, Position,
    PrettyPrint, ProgramElementIr, ProgramIr, ProgramKind, SpvDim, StmtId, StmtIr, StmtNode,
    SwitchCaseIr, SwizzleComponent, TextureAccess, TypeId, TypeIr, TypeKind, VarId, VarIr,
    VariableRefKind, VariableStorage, WgslOutput, WgslSettings, WgslShaderCaps, INVALID_ID,
};
pub use wgsl::{generate_wgsl, is_reserved_word};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{
        layout_flag, modifier_flag, to_string_f32, SK_FRAGCOORD_BUILTIN, SK_INSTANCEID_BUILTIN,
        SK_LASTFRAGCOLOR_BUILTIN, SK_POINTSIZE_BUILTIN, SK_POSITION_BUILTIN, SK_VERTEXID_BUILTIN,
    };

    // ========================================================================
    // Test IR Builder Helpers
    // ========================================================================

    struct TestBuilder {
        prog: ProgramIr,
        t_void: TypeId,
        t_bool: TypeId,
        t_int: TypeId,
        t_uint: TypeId,
        t_float: TypeId,
        t_half: TypeId,
        t_float2: TypeId,
        t_float3: TypeId,
        t_float4: TypeId,
        t_half2: TypeId,
        t_half4: TypeId,
        t_int2: TypeId,
        t_float2x2: TypeId,
        t_half2x2: TypeId,
        t_float3x3: TypeId,
        t_float4x4: TypeId,
        t_sampler2d: TypeId,
        t_atomic_uint: TypeId,
        t_wo_tex2d: TypeId,
        t_ro_tex2d: TypeId,
    }

    impl TestBuilder {
        fn new() -> Self {
            let mut prog = ProgramIr::new();
            let make_scalar = |prog: &mut ProgramIr,
                               name: &str,
                               abbrev: &str,
                               nk: NumberKind,
                               tag: BuiltinTypeTag,
                               hp: bool| {
                prog.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    abbreviated_name: abbrev.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Scalar,
                    number_kind: nk,
                    texture_access: TextureAccess::Sample,
                    resolved_type: INVALID_ID,
                    component_type: INVALID_ID,
                    column_type: INVALID_ID,
                    columns: 1,
                    rows: 1,
                    slot_count: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: tag,
                    high_precision: hp,
                    is_interface_block: false,
                    fields: Vec::new(),
                })
            };

            let t_void = prog.add_type(TypeIr {
                name: "void".to_owned(),
                display_name: "void".to_owned(),
                abbreviated_name: "v".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Void,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                column_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                is_interface_block: false,
                fields: Vec::new(),
            });
            let t_bool = make_scalar(
                &mut prog,
                "bool",
                "b",
                NumberKind::Boolean,
                BuiltinTypeTag::Bool,
                false,
            );
            let t_int = make_scalar(
                &mut prog,
                "int",
                "i",
                NumberKind::Signed,
                BuiltinTypeTag::Int,
                true,
            );
            let t_uint = make_scalar(
                &mut prog,
                "uint",
                "I",
                NumberKind::Unsigned,
                BuiltinTypeTag::UInt,
                true,
            );
            let t_float = make_scalar(
                &mut prog,
                "float",
                "f",
                NumberKind::Float,
                BuiltinTypeTag::Float,
                true,
            );
            let t_half = make_scalar(
                &mut prog,
                "half",
                "h",
                NumberKind::Float,
                BuiltinTypeTag::Half,
                false,
            );

            let make_vec = |prog: &mut ProgramIr,
                            name: &str,
                            abbrev: &str,
                            comp: TypeId,
                            cols: i32,
                            tag: BuiltinTypeTag,
                            hp: bool| {
                prog.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    abbreviated_name: abbrev.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Vector,
                    number_kind: NumberKind::Nonnumeric,
                    texture_access: TextureAccess::Sample,
                    resolved_type: INVALID_ID,
                    component_type: comp,
                    column_type: INVALID_ID,
                    columns: cols,
                    rows: 1,
                    slot_count: cols as usize,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: tag,
                    high_precision: hp,
                    is_interface_block: false,
                    fields: Vec::new(),
                })
            };

            let t_float2 = make_vec(
                &mut prog,
                "float2",
                "f2",
                t_float,
                2,
                BuiltinTypeTag::Float2,
                true,
            );
            let t_float3 = make_vec(
                &mut prog,
                "float3",
                "f3",
                t_float,
                3,
                BuiltinTypeTag::None,
                true,
            );
            let t_float4 = make_vec(
                &mut prog,
                "float4",
                "f4",
                t_float,
                4,
                BuiltinTypeTag::None,
                true,
            );
            let t_half2 = make_vec(
                &mut prog,
                "half2",
                "h2",
                t_half,
                2,
                BuiltinTypeTag::None,
                false,
            );
            let t_half4 = make_vec(
                &mut prog,
                "half4",
                "h4",
                t_half,
                4,
                BuiltinTypeTag::Half4,
                false,
            );
            let t_int2 = make_vec(
                &mut prog,
                "int2",
                "i2",
                t_int,
                2,
                BuiltinTypeTag::None,
                true,
            );

            let make_mat = |prog: &mut ProgramIr,
                            name: &str,
                            abbrev: &str,
                            comp: TypeId,
                            col_ty: TypeId,
                            c: i32,
                            r: i32,
                            hp: bool| {
                prog.add_type(TypeIr {
                    name: name.to_owned(),
                    display_name: name.to_owned(),
                    abbreviated_name: abbrev.to_owned(),
                    pos: Position::INVALID,
                    type_kind: TypeKind::Matrix,
                    number_kind: NumberKind::Nonnumeric,
                    texture_access: TextureAccess::Sample,
                    resolved_type: INVALID_ID,
                    component_type: comp,
                    column_type: col_ty,
                    columns: c,
                    rows: r,
                    slot_count: (c * r) as usize,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::None,
                    high_precision: hp,
                    is_interface_block: false,
                    fields: Vec::new(),
                })
            };

            let t_float2x2 =
                make_mat(&mut prog, "float2x2", "f22", t_float, t_float2, 2, 2, true);
            let t_half2x2 = make_mat(&mut prog, "half2x2", "h22", t_half, t_half2, 2, 2, false);
            let t_float3x3 =
                make_mat(&mut prog, "float3x3", "f33", t_float, t_float3, 3, 3, true);
            let t_float4x4 =
                make_mat(&mut prog, "float4x4", "f44", t_float, t_float4, 4, 4, true);

            let t_sampler2d = prog.add_type(TypeIr {
                name: "sampler2D".to_owned(),
                display_name: "sampler2D".to_owned(),
                abbreviated_name: "Z".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Sampler,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                column_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: false,
                is_interface_block: false,
                fields: Vec::new(),
            });

            let t_atomic_uint = prog.add_type(TypeIr {
                name: "atomicUint".to_owned(),
                display_name: "atomicUint".to_owned(),
                abbreviated_name: "aI".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Atomic,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                column_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::AtomicUInt,
                high_precision: false,
                is_interface_block: false,
                fields: Vec::new(),
            });

            let t_wo_tex2d = prog.add_type(TypeIr {
                name: "writeonlyTexture2D".to_owned(),
                display_name: "writeonlyTexture2D".to_owned(),
                abbreviated_name: "T".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Texture,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Write,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                column_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::WriteOnlyTexture2D,
                high_precision: false,
                is_interface_block: false,
                fields: Vec::new(),
            });

            let t_ro_tex2d = prog.add_type(TypeIr {
                name: "readonlyTexture2D".to_owned(),
                display_name: "readonlyTexture2D".to_owned(),
                abbreviated_name: "T".to_owned(),
                pos: Position::INVALID,
                type_kind: TypeKind::Texture,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Read,
                resolved_type: INVALID_ID,
                component_type: INVALID_ID,
                column_type: INVALID_ID,
                columns: 1,
                rows: 1,
                slot_count: 0,
                dimensions: SpvDim::Dim2D,
                builtin_tag: BuiltinTypeTag::ReadOnlyTexture2D,
                high_precision: false,
                is_interface_block: false,
                fields: Vec::new(),
            });

            Self {
                prog,
                t_void,
                t_bool,
                t_int,
                t_uint,
                t_float,
                t_half,
                t_float2,
                t_float3,
                t_float4,
                t_half2,
                t_half4,
                t_int2,
                t_float2x2,
                t_half2x2,
                t_float3x3,
                t_float4x4,
                t_sampler2d,
                t_atomic_uint,
                t_wo_tex2d,
                t_ro_tex2d,
            }
        }

        fn make_array(&mut self, comp: TypeId, len: i32) -> TypeId {
            let cty = self.prog.ty(comp).clone();
            self.prog.add_type(TypeIr {
                name: format!("{}[{}]", cty.name, len),
                display_name: format!("{}[{}]", cty.display_name, len),
                abbreviated_name: cty.abbreviated_name,
                pos: Position::INVALID,
                type_kind: TypeKind::Array,
                number_kind: NumberKind::Nonnumeric,
                texture_access: TextureAccess::Sample,
                resolved_type: INVALID_ID,
                component_type: comp,
                column_type: INVALID_ID,
                columns: len,
                rows: 1,
                slot_count: if len > 0 {
                    cty.slot_count * len as usize
                } else {
                    0
                },
                dimensions: SpvDim::DimMax,
                builtin_tag: BuiltinTypeTag::None,
                high_precision: cty.high_precision,
                is_interface_block: false,
                fields: Vec::new(),
            })
        }

        fn add_var(
            &mut self,
            name: &str,
            type_id: TypeId,
            storage: VariableStorage,
            modifier_flags: i32,
            layout: Layout,
        ) -> VarId {
            self.prog.add_var(VarIr {
                name: name.to_owned(),
                mangled_name: name.to_owned(),
                pos: Position::INVALID,
                var_decl_pos: Position::INVALID,
                type_id,
                layout,
                modifier_flags,
                storage,
                is_builtin: false,
                interface_block_type: INVALID_ID,
                initial_value: None,
                write_count: -1,
            })
        }

        fn lit_f32(&mut self, v: f32) -> ExprId {
            self.prog.add_expr(ExprNode {
                expr_type: self.t_float,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Float(v),
                },
            })
        }

        fn lit_f16(&mut self, v: f32) -> ExprId {
            self.prog.add_expr(ExprNode {
                expr_type: self.t_half,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Float(v),
                },
            })
        }

        fn lit_i32(&mut self, v: i64) -> ExprId {
            self.prog.add_expr(ExprNode {
                expr_type: self.t_int,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Int(v),
                },
            })
        }

        fn lit_bool(&mut self, v: bool) -> ExprId {
            self.prog.add_expr(ExprNode {
                expr_type: self.t_bool,
                pos: Position::INVALID,
                kind: ExprIr::Literal {
                    value: LiteralValue::Bool(v),
                },
            })
        }

        fn var_ref(&mut self, var: VarId, ref_kind: VariableRefKind) -> ExprId {
            let ty = self.prog.var(var).type_id;
            self.prog.add_expr(ExprNode {
                expr_type: ty,
                pos: Position::INVALID,
                kind: ExprIr::VariableReference { var, ref_kind },
            })
        }

        fn block(&mut self, is_scope: bool, children: Vec<StmtId>) -> StmtId {
            let is_empty = children.is_empty();
            self.prog.add_stmt(StmtNode {
                is_empty,
                pos: Position::INVALID,
                kind: StmtIr::Block { is_scope, children },
            })
        }

        fn expr_stmt(&mut self, expr: ExprId) -> StmtId {
            self.prog.add_stmt(StmtNode {
                is_empty: false,
                pos: Position::INVALID,
                kind: StmtIr::Expression { expr },
            })
        }
    }

    // ========================================================================
    // Unit Tests
    // ========================================================================

    #[test]
    fn test_header_enables_and_diagnostics() {
        let mut b = TestBuilder::new();
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        let body = b.block(false, Vec::new());
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        settings.use_last_frag_color = true;
        settings.output_secondary_color = true;
        settings.use_subgroups = true;
        let mut caps = WgslShaderCaps::default();
        caps.subgroup_support = true;
        caps.subgroup_maximal_reconvergence = true;

        let out = generate_wgsl(&b.prog, &caps, &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("diagnostic(off, derivative_uniformity);\n"));
        assert!(out.code.contains("diagnostic(off, chromium.unreachable_code);\n"));
        assert!(out.code.contains("enable f16;\n"));
        assert!(out.code.contains("enable chromium_experimental_framebuffer_fetch;\n"));
        assert!(out.code.contains("enable dual_source_blending;\n"));
        assert!(out.code.contains("enable subgroups;\n"));
        assert!(out.code.contains("diagnostic(off, subgroup_uniformity);\n"));

        // With force_high_precision, `enable f16;` must be omitted.
        settings.force_high_precision = true;
        let out_hp = generate_wgsl(&b.prog, &caps, &settings);
        assert!(!out_hp.code.contains("enable f16;"));
    }

    #[test]
    fn test_reserved_word_escaping_and_anonymous_names() {
        assert!(is_reserved_word("fn"));
        assert!(is_reserved_word("let"));
        assert!(is_reserved_word("FSIn"));
        assert!(is_reserved_word("yield"));
        assert!(!is_reserved_word("myVar"));

        let mut b = TestBuilder::new();
        let p0 = b.add_var(
            "fn",
            b.t_float,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let p1 = b.add_var(
            "_skFoo",
            b.t_float,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let p2 = b.add_var(
            "R_bar",
            b.t_float,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let p3 = b.add_var(
            "",
            b.t_float,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let fn_decl = b.prog.add_func(FuncDeclIr {
            name: "match".to_owned(),
            mangled_name: "match".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![p0, p1, p2, p3],
            main_coords_param: None,
        });
        let body = b.block(false, Vec::new());
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: fn_decl,
                body,
            },
            false,
        );

        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &WgslSettings::default());
        assert!(out.ok());
        assert!(out
            .code
            .contains("fn R_match(R_fn: f32, R__skFoo: f32, R_R_bar: f32, _skParam3: f32)"));
    }

    #[test]
    fn test_stage_io_structs_attributes_and_dependencies() {
        let mut b = TestBuilder::new();
        // Fragment input with flat + location, and builtin sk_FragCoord + sk_LastFragColor.
        let mut in_loc = Layout::default();
        in_loc.location = 0;
        let in_int = b.add_var(
            "vInt",
            b.t_int,
            VariableStorage::Global,
            modifier_flag::IN,
            in_loc,
        );
        let in_int_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: in_int,
                base_type: b.t_int,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: in_int_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let mut fc_layout = Layout::default();
        fc_layout.builtin = SK_FRAGCOORD_BUILTIN;
        let fc_var = b.add_var(
            "sk_FragCoord",
            b.t_float4,
            VariableStorage::Global,
            modifier_flag::IN,
            fc_layout,
        );
        let fc_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: fc_var,
                base_type: b.t_float4,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: fc_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let mut lfc_layout = Layout::default();
        lfc_layout.builtin = SK_LASTFRAGCOLOR_BUILTIN;
        let lfc_var = b.add_var(
            "sk_LastFragColor",
            b.t_half4,
            VariableStorage::Global,
            modifier_flag::IN,
            lfc_layout,
        );
        let lfc_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: lfc_var,
                base_type: b.t_half4,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: lfc_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Fragment output with @location(0) @blend_src(0)
        let mut out_layout = Layout::default();
        out_layout.location = 0;
        out_layout.index = 0;
        let out_color = b.add_var(
            "sk_FragColor",
            b.t_half4,
            VariableStorage::Global,
            modifier_flag::OUT,
            out_layout,
        );
        let out_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: out_color,
                base_type: b.t_half4,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: out_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // main assigns sk_FragColor = sk_LastFragColor;
        let lhs = b.var_ref(out_color, VariableRefKind::Write);
        let rhs = b.var_ref(lfc_var, VariableRefKind::Read);
        let assign = b.prog.add_expr(ExprNode {
            expr_type: b.t_half4,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: lhs,
                right: rhs,
            },
        });
        let stmt = b.expr_stmt(assign);
        let body = b.block(false, vec![stmt]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        settings.output_secondary_color = true;
        settings.use_last_frag_color = true;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("struct FSIn {\n"));
        assert!(out
            .code
            .contains("  @location(0) @interpolate(flat, either) vInt: i32,\n"));
        assert!(out.code.contains("  @builtin(position) sk_FragCoord: vec4<f32>,\n"));
        assert!(out.code.contains("  @color(0) sk_LastFragColor: vec4<f16>,\n"));
        assert!(out.code.contains("struct FSOut {\n"));
        assert!(out
            .code
            .contains("  @location(0) @blend_src(0) sk_FragColor: vec4<f16>,\n"));
        assert!(out
            .code
            .contains("fn _skslMain(_stageIn: FSIn, _stageOut: ptr<function, FSOut>) {\n"));
        assert!(out
            .code
            .contains("  (*_stageOut).sk_FragColor = _stageIn.sk_LastFragColor;\n"));
        assert!(out.code.contains("@fragment fn main(_stageIn: FSIn) -> FSOut {\n"));
        assert!(out.code.contains("  _skslMain(_stageIn, &_stageOut);\n"));
    }

    #[test]
    fn test_vertex_builtin_conversions_and_point_size() {
        let mut b = TestBuilder::new();
        let mut vid_layout = Layout::default();
        vid_layout.builtin = SK_VERTEXID_BUILTIN;
        let vid_var = b.add_var(
            "sk_VertexID",
            b.t_int,
            VariableStorage::Global,
            modifier_flag::IN,
            vid_layout,
        );
        let vid_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: vid_var,
                base_type: b.t_int,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: vid_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let mut iid_layout = Layout::default();
        iid_layout.builtin = SK_INSTANCEID_BUILTIN;
        let iid_var = b.add_var(
            "sk_InstanceID",
            b.t_int,
            VariableStorage::Global,
            modifier_flag::IN,
            iid_layout,
        );
        let iid_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: iid_var,
                base_type: b.t_int,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: iid_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // Interface block sk_PerVertex with sk_PointSize (missing sk_Position triggers synthetic one)
        let mut ps_layout = Layout::default();
        ps_layout.builtin = SK_POINTSIZE_BUILTIN;
        let per_vert_ty = b.prog.add_type(TypeIr {
            name: "sk_PerVertex".to_owned(),
            display_name: "sk_PerVertex".to_owned(),
            abbreviated_name: "sk_PerVertex".to_owned(),
            pos: Position::INVALID,
            type_kind: TypeKind::Struct,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            resolved_type: INVALID_ID,
            component_type: INVALID_ID,
            column_type: INVALID_ID,
            columns: 1,
            rows: 1,
            slot_count: 1,
            dimensions: SpvDim::DimMax,
            builtin_tag: BuiltinTypeTag::None,
            high_precision: false,
            is_interface_block: true,
            fields: vec![FieldIr {
                pos: Position::INVALID,
                layout: ps_layout,
                modifier_flags: modifier_flag::NONE,
                name: "sk_PointSize".to_owned(),
                type_id: b.t_float,
            }],
        });
        let pv_var = b.add_var(
            "",
            per_vert_ty,
            VariableStorage::Global,
            modifier_flag::OUT,
            Layout::default(),
        );
        b.prog.vars[pv_var as usize].interface_block_type = per_vert_ty;
        b.prog.add_element(
            ProgramElementIr::InterfaceBlock {
                var: pv_var,
                type_name: "sk_PerVertex".to_owned(),
                struct_type: per_vert_ty,
                instance_name: String::new(),
                array_size: 0,
            },
            false,
        );

        // main reads sk_VertexID + sk_InstanceID and sets sk_PointSize = 1.0
        let r1 = b.var_ref(vid_var, VariableRefKind::Read);
        let r2 = b.var_ref(iid_var, VariableRefKind::Read);
        let sum = b.prog.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Plus,
                left: r1,
                right: r2,
            },
        });
        let local_x = b.add_var("x", b.t_int, VariableStorage::Local, 0, Layout::default());
        let s1 = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: local_x,
                base_type: b.t_int,
                array_size: 0,
                value: Some(sum),
            },
        });

        let pv_ref = b.var_ref(pv_var, VariableRefKind::Write);
        let ps_access = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::FieldAccess {
                base: pv_ref,
                field_index: 0,
                owner_kind: FieldAccessOwnerKind::AnonymousInterfaceBlock,
            },
        });
        let one = b.lit_f32(1.0);
        let ps_assign = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: ps_access,
                right: one,
            },
        });
        let s2 = b.expr_stmt(ps_assign);

        let body = b.block(false, vec![s1, s2]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.kind = ProgramKind::Vertex as i8;
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("@builtin(vertex_index) sk_VertexID: u32,"));
        assert!(out.code.contains("@builtin(instance_index) sk_InstanceID: u32,"));
        assert!(out.code.contains("@builtin(position) sk_Position: vec4<f32>,"));
        assert!(out.code.contains("/* unsupported */ var<private> sk_PointSize: f32;"));
        assert!(out
            .code
            .contains("let x: i32 = i32(_stageIn.sk_VertexID) + i32(_stageIn.sk_InstanceID);"));
        assert!(out.code.contains("sk_PointSize = 1.0;"));
        assert!(out.code.contains("@vertex fn main(_stageIn: VSIn) -> VSOut {"));
    }

    #[test]
    fn test_out_param_pointer_and_swizzle_lvalue_hoisting() {
        let mut b = TestBuilder::new();
        // void helper(inout float2 v) { v += float2(1.0, 2.0); }
        let param_v = b.add_var(
            "v",
            b.t_float2,
            VariableStorage::Parameter,
            modifier_flag::IN | modifier_flag::OUT,
            Layout::default(),
        );
        let helper_decl = b.prog.add_func(FuncDeclIr {
            name: "helper".to_owned(),
            mangled_name: "helper_vf2".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![param_v],
            main_coords_param: None,
        });
        let p_ref = b.var_ref(param_v, VariableRefKind::ReadWrite);
        let c1 = b.lit_f32(1.0);
        let c2 = b.lit_f32(2.0);
        let rhs_vec = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorCompound {
                type_id: b.t_float2,
                args: vec![c1, c2],
            },
        });
        let add_eq = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::PlusEq,
                left: p_ref,
                right: rhs_vec,
            },
        });
        let h_stmt = b.expr_stmt(add_eq);
        let h_body = b.block(false, vec![h_stmt]);
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: helper_decl,
                body: h_body,
            },
            false,
        );

        // main: float4 a; helper(a.zx);
        let var_a = b.add_var("a", b.t_float4, VariableStorage::Local, 0, Layout::default());
        let s_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: var_a,
                base_type: b.t_float4,
                array_size: 0,
                value: None,
            },
        });
        let a_ref = b.var_ref(var_a, VariableRefKind::ReadWrite);
        let swiz = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2,
            pos: Position::INVALID,
            kind: ExprIr::Swizzle {
                base: a_ref,
                components: vec![SwizzleComponent::Z, SwizzleComponent::X],
            },
        });
        let call = b.prog.add_expr(ExprNode {
            expr_type: b.t_void,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: helper_decl,
                args: vec![swiz],
                const_int_arg: None,
            },
        });
        let s_call = b.expr_stmt(call);
        let m_body = b.block(false, vec![s_decl, s_call]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body: m_body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out
            .code
            .contains("fn helper_vf2(v: ptr<function, vec2<f32>>) {"));
        assert!(out
            .code
            .contains("(*v) = (*v) + vec2<f32>(1.0, 2.0);"));
        assert!(out.code.contains("var _skTemp0: vec2<f32> = a.zx;"));
        assert!(out.code.contains("helper_vf2(&_skTemp0);"));
        assert!(out
            .code
            .contains("a = vec4<f32>((_skTemp0), a.yw).yzxw;"));
    }

    #[test]
    fn test_uniform_std140_matrix_and_array_polyfills() {
        let mut b = TestBuilder::new();
        let arr_f_ty = b.make_array(b.t_float, 2);

        let u_mat = b.add_var(
            "uMat",
            b.t_float2x2,
            VariableStorage::Global,
            modifier_flag::UNIFORM,
            Layout::default(),
        );
        let u_mat_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: u_mat,
                base_type: b.t_float2x2,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: u_mat_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let u_arr = b.add_var(
            "uArr",
            arr_f_ty,
            VariableStorage::Global,
            modifier_flag::UNIFORM,
            Layout::default(),
        );
        let u_arr_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: u_arr,
                base_type: b.t_float,
                array_size: 2,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: u_arr_decl,
                pos: Position::INVALID,
            },
            false,
        );

        // main accesses uMat and uArr[0]
        let m_ref = b.var_ref(u_mat, VariableRefKind::Read);
        let a_ref = b.var_ref(u_arr, VariableRefKind::Read);
        let idx0 = b.lit_i32(0);
        let a0 = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::Index {
                base: a_ref,
                index: idx0,
            },
        });
        let mul = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Star,
                left: m_ref,
                right: a0,
            },
        });
        let local_m = b.add_var("m", b.t_float2x2, VariableStorage::Local, 0, Layout::default());
        let s1 = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: local_m,
                base_type: b.t_float2x2,
                array_size: 0,
                value: Some(mul),
            },
        });
        let body = b.block(false, vec![s1]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("struct _GlobalUniforms {\n"));
        assert!(out.code.contains("  uMat: _skMatrix22f,\n"));
        assert!(out.code.contains("  uArr: array<_skArrayElement_f, 2>,\n"));
        assert!(out.code.contains("_skInitializePolyfilledUniforms();"));
        assert!(out.code.contains("struct _skArrayElement_f {\n  @align(16) e : f32\n};"));
        assert!(out.code.contains("struct _skRow2f {\n  @align(16) r : vec2<f32>\n};"));
        assert!(out.code.contains("struct _skMatrix22f {\n  c : array<_skRow2f, 2>\n};"));
        assert!(out.code.contains("var<private> _skUnpacked__globalUniforms_uMat: mat2x2<f32>;"));
        assert!(out.code.contains("var<private> _skUnpacked__globalUniforms_uArr: array<f32, 2>;"));
        assert!(out.code.contains("fn _skInitializePolyfilledUniforms() {\n"));
    }

    #[test]
    fn test_matrix_and_intrinsic_polyfills() {
        let mut b = TestBuilder::new();
        let inv_fn = b.prog.add_func(FuncDeclIr {
            name: "inverse".to_owned(),
            mangled_name: "inverse".to_owned(),
            return_type: b.t_float2x2,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::Inverse,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let op_fn = b.prog.add_func(FuncDeclIr {
            name: "outerProduct".to_owned(),
            mangled_name: "outerProduct".to_owned(),
            return_type: b.t_float2x2,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::OuterProduct,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let mod_fn = b.prog.add_func(FuncDeclIr {
            name: "mod".to_owned(),
            mangled_name: "mod".to_owned(),
            return_type: b.t_float,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::Mod,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let atan_fn = b.prog.add_func(FuncDeclIr {
            name: "atan".to_owned(),
            mangled_name: "atan".to_owned(),
            return_type: b.t_float,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::Atan,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let dfdx_fn = b.prog.add_func(FuncDeclIr {
            name: "dFdx".to_owned(),
            mangled_name: "dFdx".to_owned(),
            return_type: b.t_half,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::DFdx,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });

        let pm = b.add_var("m", b.t_float2x2, VariableStorage::Parameter, 0, Layout::default());
        let pv = b.add_var("v", b.t_float2, VariableStorage::Parameter, 0, Layout::default());
        let px = b.add_var("x", b.t_float, VariableStorage::Parameter, 0, Layout::default());
        let ph = b.add_var("h", b.t_half, VariableStorage::Parameter, 0, Layout::default());

        let m_ref = b.var_ref(pm, VariableRefKind::Read);
        let inv_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: inv_fn,
                args: vec![m_ref],
                const_int_arg: None,
            },
        });
        let v1 = b.var_ref(pv, VariableRefKind::Read);
        let v2 = b.var_ref(pv, VariableRefKind::Read);
        let op_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: op_fn,
                args: vec![v1, v2],
                const_int_arg: None,
            },
        });
        let x1 = b.var_ref(px, VariableRefKind::Read);
        let x2 = b.lit_f32(2.0);
        let mod_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: mod_fn,
                args: vec![x1, x2],
                const_int_arg: None,
            },
        });
        let x3 = b.var_ref(px, VariableRefKind::Read);
        let x4 = b.lit_f32(3.0);
        let atan2_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: atan_fn,
                args: vec![x3, x4],
                const_int_arg: None,
            },
        });
        let h1 = b.var_ref(ph, VariableRefKind::Read);
        let dfdx_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_half,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: dfdx_fn,
                args: vec![h1],
                const_int_arg: None,
            },
        });

        let stmts = vec![
            b.expr_stmt(inv_call),
            b.expr_stmt(op_call),
            b.expr_stmt(mod_call),
            b.expr_stmt(atan2_call),
            b.expr_stmt(dfdx_call),
        ];
        let body = b.block(false, stmts);
        let test_fn = b.prog.add_func(FuncDeclIr {
            name: "test".to_owned(),
            mangled_name: "test".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![pm, pv, px, ph],
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: test_fn,
                body,
            },
            false,
        );

        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &WgslSettings::default());
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("fn inverse_2x2f(m: mat2x2<f32>) -> mat2x2<f32> {"));
        assert!(out
            .code
            .contains("fn outer_product_2x2f(a: vec2<f32>, b: vec2<f32>) -> mat2x2<f32> {"));
        assert!(out.code.contains("inverse_2x2f(m);"));
        assert!(out.code.contains("outer_product_2x2f(v, v);"));
        assert!(out.code.contains("(x - 2.0 * floor(x / 2.0));"));
        assert!(out.code.contains("atan2(x, 3.0);"));
        assert!(out.code.contains("f16(dpdx(f32(h)));"));
    }

    #[test]
    fn test_statements_switch_for_do_short_circuit_and_synthetic_main() {
        let mut b = TestBuilder::new();
        let coords = b.add_var(
            "coords",
            b.t_float2,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let x = b.add_var("x", b.t_int, VariableStorage::Local, 0, Layout::default());
        let init_0 = b.lit_i32(0);
        let decl_x = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: x,
                base_type: b.t_int,
                array_size: 0,
                value: Some(init_0),
            },
        });

        // do { x++; } while (x < 3);
        let x_inc_ref = b.var_ref(x, VariableRefKind::ReadWrite);
        let post_inc = b.prog.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::Postfix {
                op: OperatorKind::PlusPlus,
                operand: x_inc_ref,
            },
        });
        let do_body = b.expr_stmt(post_inc);
        let x_cmp_ref = b.var_ref(x, VariableRefKind::Read);
        let lit_3 = b.lit_i32(3);
        let lt_expr = b.prog.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Lt,
                left: x_cmp_ref,
                right: lit_3,
            },
        });
        let do_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Do {
                stmt: do_body,
                test: lt_expr,
            },
        });

        // switch (x) { case 0: x = 1; /* fallthrough */ case 1: break; }
        let sw_val = b.var_ref(x, VariableRefKind::Read);
        let x_w = b.var_ref(x, VariableRefKind::Write);
        let lit_1 = b.lit_i32(1);
        let assign_1 = b.prog.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: x_w,
                right: lit_1,
            },
        });
        let c0_stmt = b.expr_stmt(assign_1);
        let c1_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Break,
        });
        let sw_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Switch {
                value: sw_val,
                cases: vec![
                    SwitchCaseIr {
                        is_default: false,
                        value: 0,
                        stmt: c0_stmt,
                    },
                    SwitchCaseIr {
                        is_default: false,
                        value: 1,
                        stmt: c1_stmt,
                    },
                ],
            },
        });

        // return half4(1.0h);
        let one_h = b.lit_f16(1.0);
        let ret_val = b.prog.add_expr(ExprNode {
            expr_type: b.t_half4,
            pos: Position::INVALID,
            kind: ExprIr::ConstructorSplat {
                type_id: b.t_half4,
                arg: one_h,
            },
        });
        let ret_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Return {
                expr: Some(ret_val),
            },
        });

        let body = b.block(false, vec![decl_x, do_stmt, sw_stmt, ret_stmt]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_half4,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![coords],
            main_coords_param: Some(coords),
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.kind = ProgramKind::RuntimeShader as i8;
        settings.pretty_print = PrettyPrint::Yes as u8;
        settings.include_synthetic_code = IncludeSyntheticCode::Yes as u8;

        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("loop {\n"));
        assert!(out.code.contains("x = x + i32(1);\n"));
        assert!(out.code.contains("break if x >= 3;\n"));
        assert!(out.code.contains("switch x {\n"));
        assert!(out.code.contains("case 0, 1 {\n"));
        assert!(out.code.contains("case default {}\n"));
        assert!(out.code.contains("return vec4<f16>(1.0h);\n"));
        assert!(out.code.contains(
            "@fragment fn main(@location(0) _coords: vec2<f32>) -> @location(0) vec4<f16> {"
        ));
        assert!(out.code.contains("return _skslMain(_coords);"));
    }

    #[test]
    fn test_short_circuit_logical_and_with_side_effects() {
        let mut b = TestBuilder::new();
        let a = b.add_var("a", b.t_bool, VariableStorage::Parameter, 0, Layout::default());
        let c = b.add_var("c", b.t_bool, VariableStorage::Local, 0, Layout::default());
        let d_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: c,
                base_type: b.t_bool,
                array_size: 0,
                value: None,
            },
        });
        let a_ref = b.var_ref(a, VariableRefKind::Read);
        let c_ref = b.var_ref(c, VariableRefKind::Write);
        let lit_t = b.lit_bool(true);
        let assign_c = b.prog.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: c_ref,
                right: lit_t,
            },
        });
        let land = b.prog.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::LogicalAnd,
                left: a_ref,
                right: assign_c,
            },
        });
        let r_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::Return { expr: Some(land) },
        });
        let body = b.block(false, vec![d_stmt, r_stmt]);
        let f = b.prog.add_func(FuncDeclIr {
            name: "sc".to_owned(),
            mangled_name: "sc".to_owned(),
            return_type: b.t_bool,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![a],
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: f,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out.code.contains("var _skTemp0: bool;\n"));
        assert!(out.code.contains("if a {\n"));
        assert!(out.code.contains("c = true;\n"));
        assert!(out.code.contains("_skTemp0 = c;\n"));
        assert!(out.code.contains("} else {\n"));
        assert!(out.code.contains("_skTemp0 = false;\n"));
        assert!(out.code.contains("return _skTemp0;"));
    }

    #[test]
    fn test_compute_workgroup_size_and_storage_textures() {
        let mut b = TestBuilder::new();
        let mut mod_layout = Layout::default();
        mod_layout.flags =
            layout_flag::LOCAL_SIZE_X | layout_flag::LOCAL_SIZE_Y | layout_flag::LOCAL_SIZE_Z;
        mod_layout.local_size_x = 8;
        mod_layout.local_size_y = 4;
        mod_layout.local_size_z = 2;
        b.prog.add_element(
            ProgramElementIr::Modifiers {
                pos: Position::INVALID,
                layout: mod_layout,
            },
            false,
        );

        let mut tex_layout = Layout::default();
        tex_layout.flags = layout_flag::RGBA8;
        tex_layout.set = 0;
        tex_layout.binding = 1;
        let tex_var = b.add_var(
            "dstTex",
            b.t_wo_tex2d,
            VariableStorage::Global,
            0,
            tex_layout,
        );
        let tex_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: tex_var,
                base_type: b.t_wo_tex2d,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: tex_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let mut ro_layout = Layout::default();
        ro_layout.set = 0;
        ro_layout.binding = 2;
        let ro_var = b.add_var(
            "srcTex",
            b.t_ro_tex2d,
            VariableStorage::Global,
            0,
            ro_layout,
        );
        let ro_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: ro_var,
                base_type: b.t_ro_tex2d,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: ro_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        let body = b.block(false, Vec::new());
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.kind = ProgramKind::Compute as i8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out
            .code
            .contains("@group(0) @binding(1) var dstTex: texture_storage_2d<rgba8unorm, write>;"));
        assert!(out
            .code
            .contains("@group(0) @binding(2) var srcTex: texture_2d<f32>;"));
        assert!(out.code.contains("@compute @workgroup_size(8, 4, 2) fn main() {"));
    }

    #[test]
    fn test_float_formatting() {
        assert_eq!(to_string_f32(0.0), "0.0");
        assert_eq!(to_string_f32(1.0), "1.0");
        assert_eq!(to_string_f32(-0.475), "-0.475");
        assert_eq!(to_string_f32(1e10), "1e+10");
        assert_eq!(to_string_f32(0.00001), "1e-05");
    }

    #[test]
    fn test_memory_layout_wgsl_vs_std140() {
        let b = TestBuilder::new();
        let std140 = MemoryLayout::new(MemoryLayoutStandard::Std140);
        let wgsl_base = MemoryLayout::new(MemoryLayoutStandard::WgslUniformBase);
        let wgsl_f16 = MemoryLayout::new(MemoryLayoutStandard::WgslUniformEnableF16);

        assert_eq!(std140.stride(&b.prog, b.t_float2x2), 16);
        assert_eq!(wgsl_base.stride(&b.prog, b.t_float2x2), 8);
        assert_eq!(wgsl_f16.stride(&b.prog, b.t_half2x2), 4);
        assert_eq!(wgsl_base.stride(&b.prog, b.t_half2x2), 8);
        assert_eq!(wgsl_base.size(&b.prog, b.t_bool), 0);
        assert!(!wgsl_base.is_supported(&b.prog, b.t_bool));
        assert!(std140.is_supported(&b.prog, b.t_bool));
        assert!(wgsl_base.is_supported(&b.prog, b.t_atomic_uint));
        assert_eq!(wgsl_base.size(&b.prog, b.t_atomic_uint), 4);
        assert_eq!(std140.size(&b.prog, b.t_float3x3), 48);
        assert_eq!(std140.size(&b.prog, b.t_float4x4), 64);
        let _ = (b.t_sampler2d, b.t_int2);
    }

    #[test]
    fn test_error_diagnostics_subgroup_and_invalid_modifiers() {
        let mut b = TestBuilder::new();
        let mut bad_mod = Layout::default();
        bad_mod.flags = layout_flag::ORIGIN_UPPER_LEFT;
        b.prog.add_element(
            ProgramElementIr::Modifiers {
                pos: Position::range(10, 20),
                layout: bad_mod,
            },
            false,
        );

        let sg_fn = b.prog.add_func(FuncDeclIr {
            name: "subgroupAdd".to_owned(),
            mangled_name: "subgroupAdd".to_owned(),
            return_type: b.t_float,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::SubgroupAdd,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let arg = b.lit_f32(1.0);
        let call = b.prog.add_expr(ExprNode {
            expr_type: b.t_float,
            pos: Position::range(30, 45),
            kind: ExprIr::FunctionCall {
                func: sg_fn,
                args: vec![arg],
                const_int_arg: None,
            },
        });
        let s = b.expr_stmt(call);
        let body = b.block(false, vec![s]);
        let main_decl = b.prog.add_func(FuncDeclIr {
            name: "main".to_owned(),
            mangled_name: "main".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: Vec::new(),
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: main_decl,
                body,
            },
            false,
        );

        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &WgslSettings::default());
        assert!(!out.ok());
        assert_eq!(out.errors.len(), 2);
        assert_eq!(out.errors[0].message, "unsupported declaration");
        assert_eq!(out.errors[0].pos, Position::range(10, 20));
        assert_eq!(out.errors[1].message, "'subgroupAdd' not supported");
        assert_eq!(out.errors[1].pos, Position::range(30, 45));
        let _ = SK_POSITION_BUILTIN;
    }

    #[test]
    fn test_sample_vec3_sharpen_for_loop_and_find_lsb_uint() {
        let mut b = TestBuilder::new();
        let samp_var = b.add_var(
            "s",
            b.t_sampler2d,
            VariableStorage::Global,
            0,
            Layout::default(),
        );
        let samp_decl = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: samp_var,
                base_type: b.t_sampler2d,
                array_size: 0,
                value: None,
            },
        });
        b.prog.add_element(
            ProgramElementIr::GlobalVar {
                decl: samp_decl,
                pos: Position::INVALID,
            },
            false,
        );

        let sample_fn = b.prog.add_func(FuncDeclIr {
            name: "sample".to_owned(),
            mangled_name: "sample".to_owned(),
            return_type: b.t_half4,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::Sample,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });
        let find_lsb_fn = b.prog.add_func(FuncDeclIr {
            name: "findLSB".to_owned(),
            mangled_name: "findLSB".to_owned(),
            return_type: b.t_int,
            modifier_flags: modifier_flag::PURE,
            intrinsic_kind: IntrinsicKind::FindLSB,
            is_main: false,
            params: Vec::new(),
            main_coords_param: None,
        });

        let p_uv3 = b.add_var(
            "uv3",
            b.t_float3,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let p_u = b.add_var(
            "u",
            b.t_uint,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );
        let p_h2 = b.add_var(
            "h2",
            b.t_half2,
            VariableStorage::Parameter,
            0,
            Layout::default(),
        );

        let s_ref = b.var_ref(samp_var, VariableRefKind::Read);
        let uv3_ref = b.var_ref(p_uv3, VariableRefKind::Read);
        let sample_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_half4,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: sample_fn,
                args: vec![s_ref, uv3_ref],
                const_int_arg: None,
            },
        });
        let u_ref = b.var_ref(p_u, VariableRefKind::Read);
        let lsb_call = b.prog.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::FunctionCall {
                func: find_lsb_fn,
                args: vec![u_ref],
                const_int_arg: None,
            },
        });
        let h2_ref = b.var_ref(p_h2, VariableRefKind::Read);
        let h2_eq = b.prog.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::EqEq,
                left: h2_ref,
                right: h2_ref,
            },
        });

        // Native for loop: for (int i = 0; i < 4; i++) {}
        let i_var = b.add_var("i", b.t_int, VariableStorage::Local, 0, Layout::default());
        let i_init_val = b.lit_i32(0);
        let i_init = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::VarDeclaration {
                var: i_var,
                base_type: b.t_int,
                array_size: 0,
                value: Some(i_init_val),
            },
        });
        let i_r = b.var_ref(i_var, VariableRefKind::Read);
        let lit_4 = b.lit_i32(4);
        let i_cond = b.prog.add_expr(ExprNode {
            expr_type: b.t_bool,
            pos: Position::INVALID,
            kind: ExprIr::Binary {
                op: OperatorKind::Lt,
                left: i_r,
                right: lit_4,
            },
        });
        let i_rw = b.var_ref(i_var, VariableRefKind::ReadWrite);
        let i_next = b.prog.add_expr(ExprNode {
            expr_type: b.t_int,
            pos: Position::INVALID,
            kind: ExprIr::Postfix {
                op: OperatorKind::PlusPlus,
                operand: i_rw,
            },
        });
        let for_body = b.block(true, Vec::new());
        let for_stmt = b.prog.add_stmt(StmtNode {
            is_empty: false,
            pos: Position::INVALID,
            kind: StmtIr::For {
                init: Some(i_init),
                test: Some(i_cond),
                next: Some(i_next),
                body: for_body,
                unroll_count: Some(4),
            },
        });

        let stmts = vec![
            b.expr_stmt(sample_call),
            b.expr_stmt(lsb_call),
            b.expr_stmt(h2_eq),
            for_stmt,
        ];
        let body = b.block(false, stmts);
        let fn_decl = b.prog.add_func(FuncDeclIr {
            name: "foo".to_owned(),
            mangled_name: "foo".to_owned(),
            return_type: b.t_void,
            modifier_flags: 0,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![p_uv3, p_u, p_h2],
            main_coords_param: None,
        });
        b.prog.add_element(
            ProgramElementIr::Function {
                pos: Position::INVALID,
                decl: fn_decl,
                body,
            },
            false,
        );

        let mut settings = WgslSettings::default();
        settings.sharpen_textures = true;
        settings.pretty_print = PrettyPrint::Yes as u8;
        let out = generate_wgsl(&b.prog, &WgslShaderCaps::default(), &settings);
        assert!(out.ok(), "errors: {:?}", out.errors);
        assert!(out
            .code
            .contains("@group(0) @binding(10000) var s_Sampler: sampler;"));
        assert!(out
            .code
            .contains("@group(0) @binding(10001) var s_Texture: texture_2d<f32>;"));
        assert!(out
            .code
            .contains("vec4<f16>(textureSampleBias(s_Texture, s_Sampler, uv3.xy / uv3.z, -0.475));"));
        assert!(out.code.contains("i32(firstTrailingBit(u));"));
        assert!(out.code.contains("for (; i < 4; i = i + i32(1)) {"));
    }
}
