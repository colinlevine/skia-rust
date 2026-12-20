#![forbid(unsafe_code)]

//! Safe Rust implementation of Google Skia's SkSL GLSL and PipelineStage code generators
//! (`src/sksl/codegen/SkSLGLSLCodeGenerator.cpp` and
//! `src/sksl/codegen/SkSLPipelineStageCodeGenerator.cpp`).

pub mod glsl;
pub mod pipeline_stage;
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
    use crate::glsl::{generate_glsl, is_reserved_identifier};
    use crate::pipeline_stage::{convert_program, PipelineStageCallbacks, PipelineStageConfig};
    use crate::types::*;

    struct TestBuilder {
        ir: ProgramIr,
        t_void: TypeId,
        t_bool: TypeId,
        t_float: TypeId,
        t_half: TypeId,
        t_int: TypeId,
        t_uint: TypeId,
        t_ushort: TypeId,
        t_float_lit: TypeId,
        t_float2: TypeId,
        t_float4: TypeId,
        t_half4: TypeId,
        t_float2x2: TypeId,
        t_float4x2: TypeId,
        t_float2x3: TypeId,
        t_sampler2d: TypeId,
        t_sampler_ext: TypeId,
        t_sampler_rect: TypeId,
        t_shader: TypeId,
        t_cf: TypeId,
        t_blender: TypeId,
    }

    impl TestBuilder {
        fn new() -> Self {
            let mut ir = ProgramIr::new();
            let mk_scalar = |ir: &mut ProgramIr,
                             name: &str,
                             nk: NumberKind,
                             tag: BuiltinTypeTag|
             -> TypeId {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: name.to_string(),
                    display_name: name.to_string(),
                    type_kind: TypeKind::Scalar,
                    number_kind: nk,
                    resolved_type: id,
                    component_type: id,
                    columns: 1,
                    rows: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: tag,
                    is_effect_child: false,
                    is_opaque: false,
                    fields: vec![],
                })
            };
            let t_void = {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: "void".to_string(),
                    display_name: "void".to_string(),
                    type_kind: TypeKind::Void,
                    number_kind: NumberKind::Nonnumeric,
                    resolved_type: id,
                    component_type: id,
                    columns: 1,
                    rows: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::None,
                    is_effect_child: false,
                    is_opaque: false,
                    fields: vec![],
                })
            };
            let t_bool = mk_scalar(&mut ir, "bool", NumberKind::Boolean, BuiltinTypeTag::Bool);
            let t_float = mk_scalar(&mut ir, "float", NumberKind::Float, BuiltinTypeTag::Float);
            let t_half = mk_scalar(&mut ir, "half", NumberKind::Float, BuiltinTypeTag::Half);
            let t_int = mk_scalar(&mut ir, "int", NumberKind::Signed, BuiltinTypeTag::Int);
            let t_uint = mk_scalar(&mut ir, "uint", NumberKind::Unsigned, BuiltinTypeTag::UInt);
            let t_ushort = mk_scalar(
                &mut ir,
                "ushort",
                NumberKind::Unsigned,
                BuiltinTypeTag::UShort,
            );
            let t_float_lit = {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: "$floatLiteral".to_string(),
                    display_name: "$floatLiteral".to_string(),
                    type_kind: TypeKind::Literal,
                    number_kind: NumberKind::Float,
                    resolved_type: t_float,
                    component_type: id,
                    columns: 1,
                    rows: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::FloatLiteral,
                    is_effect_child: false,
                    is_opaque: false,
                    fields: vec![],
                })
            };
            let mk_vec = |ir: &mut ProgramIr, name: &str, comp: TypeId, cols: i32| -> TypeId {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: name.to_string(),
                    display_name: name.to_string(),
                    type_kind: TypeKind::Vector,
                    number_kind: NumberKind::Nonnumeric,
                    resolved_type: id,
                    component_type: comp,
                    columns: cols,
                    rows: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::None,
                    is_effect_child: false,
                    is_opaque: false,
                    fields: vec![],
                })
            };
            let t_float2 = mk_vec(&mut ir, "float2", t_float, 2);
            let t_float4 = mk_vec(&mut ir, "float4", t_float, 4);
            let t_half4 = mk_vec(&mut ir, "half4", t_half, 4);

            let mk_mat =
                |ir: &mut ProgramIr, name: &str, comp: TypeId, cols: i32, rows: i32| -> TypeId {
                    let id = ir.types.len() as TypeId;
                    ir.add_type(TypeIr {
                        name: name.to_string(),
                        display_name: name.to_string(),
                        type_kind: TypeKind::Matrix,
                        number_kind: NumberKind::Nonnumeric,
                        resolved_type: id,
                        component_type: comp,
                        columns: cols,
                        rows,
                        dimensions: SpvDim::DimMax,
                        builtin_tag: BuiltinTypeTag::None,
                        is_effect_child: false,
                        is_opaque: false,
                        fields: vec![],
                    })
                };
            let t_float2x2 = mk_mat(&mut ir, "float2x2", t_float, 2, 2);
            let t_float4x2 = mk_mat(&mut ir, "float4x2", t_float, 4, 2);
            let t_float2x3 = mk_mat(&mut ir, "float2x3", t_float, 2, 3);

            let mk_sampler =
                |ir: &mut ProgramIr, name: &str, dim: SpvDim, tag: BuiltinTypeTag| -> TypeId {
                    let id = ir.types.len() as TypeId;
                    ir.add_type(TypeIr {
                        name: name.to_string(),
                        display_name: name.to_string(),
                        type_kind: TypeKind::Sampler,
                        number_kind: NumberKind::Nonnumeric,
                        resolved_type: id,
                        component_type: id,
                        columns: 1,
                        rows: 1,
                        dimensions: dim,
                        builtin_tag: tag,
                        is_effect_child: false,
                        is_opaque: true,
                        fields: vec![],
                    })
                };
            let t_sampler2d = mk_sampler(&mut ir, "sampler2D", SpvDim::Dim2D, BuiltinTypeTag::None);
            let t_sampler_ext = mk_sampler(
                &mut ir,
                "samplerExternalOES",
                SpvDim::Dim2D,
                BuiltinTypeTag::SamplerExternalOES,
            );
            let t_sampler_rect = mk_sampler(
                &mut ir,
                "sampler2DRect",
                SpvDim::DimRect,
                BuiltinTypeTag::Sampler2DRect,
            );
            let mk_child = |ir: &mut ProgramIr, name: &str, tk: TypeKind| -> TypeId {
                let id = ir.types.len() as TypeId;
                ir.add_type(TypeIr {
                    name: name.to_string(),
                    display_name: name.to_string(),
                    type_kind: tk,
                    number_kind: NumberKind::Nonnumeric,
                    resolved_type: id,
                    component_type: id,
                    columns: 1,
                    rows: 1,
                    dimensions: SpvDim::DimMax,
                    builtin_tag: BuiltinTypeTag::None,
                    is_effect_child: true,
                    is_opaque: true,
                    fields: vec![],
                })
            };
            let t_shader = mk_child(&mut ir, "shader", TypeKind::Shader);
            let t_cf = mk_child(&mut ir, "colorFilter", TypeKind::ColorFilter);
            let t_blender = mk_child(&mut ir, "blender", TypeKind::Blender);

            Self {
                ir,
                t_void,
                t_bool,
                t_float,
                t_half,
                t_int,
                t_uint,
                t_ushort,
                t_float_lit,
                t_float2,
                t_float4,
                t_half4,
                t_float2x2,
                t_float4x2,
                t_float2x3,
                t_sampler2d,
                t_sampler_ext,
                t_sampler_rect,
                t_shader,
                t_cf,
                t_blender,
            }
        }

        fn add_var(
            &mut self,
            name: &str,
            type_id: TypeId,
            flags: i32,
            builtin: i32,
            is_builtin: bool,
        ) -> VarId {
            let mut layout = Layout::default();
            layout.builtin = builtin;
            self.ir.add_var(VarIr {
                name: name.to_string(),
                mangled_name: name.to_string(),
                type_id,
                layout,
                modifier_flags: flags,
                is_builtin,
            })
        }

        fn lit_f(&mut self, v: f32) -> ExprId {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_float,
                kind: ExprIr::Literal {
                    value: LiteralValue::Float(v),
                },
            })
        }

        fn lit_i(&mut self, v: i64) -> ExprId {
            self.ir.add_expr(ExprNode {
                expr_type: self.t_int,
                kind: ExprIr::Literal {
                    value: LiteralValue::Int(v),
                },
            })
        }

        fn var_ref(&mut self, var: VarId) -> ExprId {
            let ty = self.ir.var(var).type_id;
            self.ir.add_expr(ExprNode {
                expr_type: ty,
                kind: ExprIr::VariableReference {
                    var,
                    pos: Position::INVALID,
                },
            })
        }
    }

    #[test]
    fn test_header_extensions_precision_and_escaping() {
        assert!(is_reserved_identifier("filter"));
        assert!(is_reserved_identifier("smooth"));
        assert!(!is_reserved_identifier("foo"));

        let mut b = TestBuilder::new();
        // Global external sampler + rect sampler + reserved-named uniform + double-underscore var
        let v_ext = b.add_var("uExt", b.t_sampler_ext, 0, BUILTIN_NONE, false);
        let s_ext = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_ext,
                base_type: b.t_sampler_ext,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_ext }, false);

        let v_rect = b.add_var("uRect", b.t_sampler_rect, 0, BUILTIN_NONE, false);
        let s_rect = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_rect,
                base_type: b.t_sampler_rect,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_rect }, false);

        let v_res = b.add_var(
            "filter",
            b.t_half,
            modifier_flag::UNIFORM,
            BUILTIN_NONE,
            false,
        );
        let s_res = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_res,
                base_type: b.t_half,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_res }, false);

        let v_du = b.add_var(
            "a__b",
            b.t_float,
            modifier_flag::UNIFORM,
            BUILTIN_NONE,
            false,
        );
        let s_du = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_du,
                base_type: b.t_float,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_du }, false);

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = Some("#version 300 es".to_string());
        caps.uses_precision_modifiers = true;
        caps.external_texture_support = true;
        caps.external_texture_extension_string = Some("GL_OES_EGL_image_external_essl3".to_string());

        let out = generate_glsl(&b.ir, &caps, GlslSettings::default());
        assert!(out.errors.is_empty());
        assert_eq!(
            out.code,
            concat!(
                "#version 300 es\n",
                "#extension GL_OES_EGL_image_external_essl3 : require\n",
                "precision mediump float;\n",
                "precision mediump sampler2D;\n",
                "precision mediump samplerExternalOES;\n",
                "precision mediump sampler2DRect;\n",
                "uniform samplerExternalOES uExt;\n",
                "uniform sampler2DRect uRect;\n",
                "uniform mediump float _skReserved_filter;\n",
                "uniform highp float a_X_Xb;\n",
            )
        );
    }

    #[test]
    fn test_version_decl_empty_vs_none() {
        let b = TestBuilder::new();
        let mut caps = ShaderCaps::default();
        caps.version_decl_string = Some(String::new());
        let out_empty = generate_glsl(&b.ir, &caps, GlslSettings::default());
        assert_eq!(out_empty.code, "\n");

        caps.version_decl_string = None;
        let out_none = generate_glsl(&b.ir, &caps, GlslSettings::default());
        assert_eq!(out_none.code, "");
    }

    #[test]
    fn test_glsl_workarounds_and_polyfills() {
        let mut b = TestBuilder::new();
        let v_x = b.add_var("x", b.t_float, 0, BUILTIN_NONE, false);
        let v_y = b.add_var("y", b.t_float, 0, BUILTIN_NONE, false);
        let v_m2 = b.add_var("m2", b.t_float2x2, 0, BUILTIN_NONE, false);
        let v_m23 = b.add_var("m23", b.t_float2x3, 0, BUILTIN_NONE, false);
        let v_s2d = b.add_var("s", b.t_sampler2d, modifier_flag::UNIFORM, BUILTIN_NONE, false);
        let v_uv = b.add_var("uv", b.t_float2, 0, BUILTIN_NONE, false);

        let f_atan = b.ir.add_func(FuncDeclIr {
            name: "atan".to_string(),
            mangled_name: "atan".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Atan,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_fract = b.ir.add_func(FuncDeclIr {
            name: "fract".to_string(),
            mangled_name: "fract".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Fract,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_det = b.ir.add_func(FuncDeclIr {
            name: "determinant".to_string(),
            mangled_name: "determinant".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Determinant,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_trans = b.ir.add_func(FuncDeclIr {
            name: "transpose".to_string(),
            mangled_name: "transpose".to_string(),
            return_type: b.t_float2x3,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Transpose,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_sample = b.ir.add_func(FuncDeclIr {
            name: "sample".to_string(),
            mangled_name: "sample".to_string(),
            return_type: b.t_half4,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Sample,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_dfdy = b.ir.add_func(FuncDeclIr {
            name: "dFdy".to_string(),
            mangled_name: "dFdy".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::DFdy,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });

        let ex = b.var_ref(v_x);
        let ey = b.var_ref(v_y);
        let neg_y = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::Prefix {
                op: OperatorKind::Minus,
                operand: ey,
            },
        });
        let c_atan = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 0,
                func: f_atan,
                args: vec![ex, neg_y],
            },
        });
        let c_fract = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 1,
                func: f_fract,
                args: vec![ex],
            },
        });
        let em2 = b.var_ref(v_m2);
        let c_det = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 2,
                func: f_det,
                args: vec![em2],
            },
        });
        let em23 = b.var_ref(v_m23);
        let c_trans = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x3,
            kind: ExprIr::FunctionCall {
                call_site_id: 3,
                func: f_trans,
                args: vec![em23],
            },
        });
        let es = b.var_ref(v_s2d);
        let euv = b.var_ref(v_uv);
        let c_sample = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::FunctionCall {
                call_site_id: 4,
                func: f_sample,
                args: vec![es, euv],
            },
        });
        let c_dfdy = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 5,
                func: f_dfdy,
                args: vec![ex],
            },
        });
        let eq_mat = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            kind: ExprIr::Binary {
                op: OperatorKind::EqEq,
                left: em2,
                right: em2,
                right_contains_rt_adjust: false,
            },
        });
        let diag4x2 = b.ir.add_expr(ExprNode {
            expr_type: b.t_float4x2,
            kind: ExprIr::ConstructorDiagonalMatrix {
                type_id: b.t_float4x2,
                arg: ex,
            },
        });

        let stmts: Vec<StmtId> = [c_atan, c_fract, c_det, c_trans, c_sample, c_dfdy, eq_mat, diag4x2]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();

        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: stmts,
            },
            false,
        );

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        caps.glsl_generation = GLSLGeneration::K110;
        caps.must_force_negated_atan_param_to_float = true;
        caps.can_use_fract_for_negative_values = false;
        caps.builtin_determinant_support = false;
        caps.rewrite_matrix_comparisons = true;
        caps.shader_derivative_support = true;
        caps.shader_derivative_extension_string = Some("GL_OES_standard_derivatives".to_string());

        let mut settings = GlslSettings::default();
        settings.sharpen_textures = true;
        settings.rt_flip_uniform = rt_flip::DERIVATIVE;
        settings.pretty_print = PrettyPrint::Yes;

        let out = generate_glsl(&b.ir, &caps, settings);
        assert!(out.errors.is_empty());
        assert!(out
            .code
            .contains("#extension GL_OES_standard_derivatives : require\n"));
        assert!(out.code.contains("uniform vec2 u_skRTFlip;\n"));
        assert!(out.code.contains("float _determinant2(mat2 m)"));
        assert!(out
            .code
            .contains("mat3x2 transpose23(mat2x3 m) { return mat3x2(m[0][0], m[1][0], m[0][1], m[1][1], m[0][2], m[1][2]); }\n"));
        assert!(out.code.contains("atan(x, -1.0 * y);"));
        assert!(out
            .code
            .contains("(0.5 - sign(x) * (0.5 - fract(abs(x))));"));
        assert!(out.code.contains("_determinant2(m2);"));
        assert!(out.code.contains("transpose23(m23);"));
        assert!(out.code.contains("texture2D(s, uv, -0.475);"));
        assert!(out.code.contains("(u_skRTFlip.y * dFdy(x));"));
        assert!(out
            .code
            .contains("    mat2 _tempMatrix0;\n    mat2 _tempMatrix1;\n"));
        assert!(out
            .code
            .contains("((_tempMatrix0 = m2), (_tempMatrix1 = m2), (_tempMatrix0 == _tempMatrix1));"));
        assert!(out
            .code
            .contains("(mat4x2(1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0) * x);"));
    }

    #[test]
    fn test_switch_rewrite_and_non_rewrite() {
        let mut b = TestBuilder::new();
        let v_x = b.add_var("x", b.t_int, 0, BUILTIN_NONE, false);
        let ex = b.var_ref(v_x);
        let brk = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Break,
        });
        let nop = b.ir.add_stmt(StmtNode {
            is_empty: true,
            kind: StmtIr::Nop,
        });
        let sw = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Switch {
                value: ex,
                cases: vec![
                    SwitchCaseIr {
                        is_default: false,
                        value: 1,
                        stmt: brk,
                    },
                    SwitchCaseIr {
                        is_default: true,
                        value: 0,
                        stmt: nop,
                    },
                ],
            },
        });
        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: vec![sw],
            },
            false,
        );

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        let mut settings = GlslSettings::default();
        settings.pretty_print = PrettyPrint::Yes;

        // Standard switch: empty trailing default gets synthetic `break;` at indent 3 (12 spaces)
        let out_std = generate_glsl(&b.ir, &caps, settings);
        assert!(
            out_std.code.contains("        default:\n            break;\n"),
            "unexpected switch output:\n{}",
            out_std.code
        );

        // Rewritten switch
        caps.rewrite_switch_statements = true;
        let out_rw = generate_glsl(&b.ir, &caps, settings);
        assert!(out_rw
            .code
            .contains("int _tmpSwitchValue1 = x, _tmpSwitchFallthrough0 = 0;\n"));
        assert!(out_rw
            .code
            .contains("for (int _tmpSwitchLoop2 = 0; _tmpSwitchLoop2 < 1; _tmpSwitchLoop2++) {\n"));
        assert!(out_rw.code.contains("if ((_tmpSwitchValue1 == 1)) {\n"));
    }

    #[test]
    fn test_void_rewrite_and_builtins_and_errors() {
        let mut b = TestBuilder::new();
        let v_sec = b.add_var(
            "sk_SecondaryFragColor",
            b.t_half4,
            0,
            SK_SECONDARYFRAGCOLOR_BUILTIN,
            true,
        );
        let v_last = b.add_var(
            "sk_LastFragColor",
            b.t_half4,
            0,
            SK_LASTFRAGCOLOR_BUILTIN,
            true,
        );
        let e_sec = b.var_ref(v_sec);
        let e_last = b.var_ref(v_last);
        let s1 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Expression {
                expr: e_sec,
                has_side_effects: true,
            },
        });
        let s2 = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Expression {
                expr: e_last,
                has_side_effects: true,
            },
        });
        let s_ret = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Return { expr: None },
        });
        let f_helper = b.ir.add_func(FuncDeclIr {
            name: "helper".to_string(),
            mangled_name: "helper_v".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_helper,
                body_children: vec![s1, s2, s_ret],
            },
            false,
        );

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        caps.can_use_void_in_sequence_expressions = false;
        let out = generate_glsl(&b.ir, &caps, GlslSettings::default());
        assert_eq!(out.errors.len(), 2);
        assert_eq!(out.errors[0].1, "'sk_SecondaryFragColor' not supported");
        assert_eq!(out.errors[1].1, "'sk_LastFragColor' not supported");
        assert!(out.code.contains("float helper_v() {\n"));
        assert!(out.code.contains("return 0.0;\nreturn 0.0;\n}\n"));
    }

    #[test]
    fn test_layout_and_modifiers_v110_and_unsigned_literals() {
        let mut layout = Layout::default();
        layout.flags = layout_flag::ORIGIN_UPPER_LEFT | layout_flag::BLEND_SUPPORT_ALL_EQUATIONS;
        layout.location = 2;
        layout.binding = 1;
        assert_eq!(
            layout.padded_description(),
            "layout (location = 2, binding = 1, origin_upper_left, blend_support_all_equations) "
        );

        let mut b = TestBuilder::new();
        let v_in = b.add_var("pos", b.t_float2, modifier_flag::IN, BUILTIN_NONE, false);
        let s_in = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_in,
                base_type: b.t_float2,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_in }, false);

        let e_u = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            kind: ExprIr::Literal {
                value: LiteralValue::Int(42),
            },
        });
        let e_us = b.ir.add_expr(ExprNode {
            expr_type: b.t_ushort,
            kind: ExprIr::Literal {
                value: LiteralValue::Int(7),
            },
        });
        let e_fl = b.ir.add_expr(ExprNode {
            expr_type: b.t_float_lit,
            kind: ExprIr::Literal {
                value: LiteralValue::Float(1.0),
            },
        });
        let e_cast = b.ir.add_expr(ExprNode {
            expr_type: b.t_half,
            kind: ExprIr::ConstructorCast {
                type_id: b.t_half,
                arg: e_fl,
            },
        });
        let stmts: Vec<StmtId> = [e_u, e_us, e_cast]
            .into_iter()
            .map(|e| {
                b.ir.add_stmt(StmtNode {
                    is_empty: false,
                    kind: StmtIr::Expression {
                        expr: e,
                        has_side_effects: true,
                    },
                })
            })
            .collect();
        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: stmts,
            },
            false,
        );

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        caps.glsl_generation = GLSLGeneration::K110;
        let mut settings = GlslSettings::default();
        settings.kind = ProgramKind::Vertex;
        let out = generate_glsl(&b.ir, &caps, settings);
        assert!(out.code.contains("attribute vec2 pos;\n"));
        assert!(out.code.contains("42u;\n7u;\n1.0;\n"));
    }

    #[derive(Default)]
    struct MockCallbacks {
        structs: Vec<String>,
        globals: Vec<String>,
        decl_fns: Vec<String>,
        def_fns: Vec<(String, String, bool)>,
    }

    impl PipelineStageCallbacks for MockCallbacks {
        fn get_main_name(&mut self) -> String {
            "main_stage".to_string()
        }
        fn get_mangled_name(&mut self, name: &str) -> String {
            format!("{}_0", name)
        }
        fn define_function(&mut self, declaration: &str, body: &str, is_main: bool) {
            self.def_fns
                .push((declaration.to_string(), body.to_string(), is_main));
        }
        fn declare_function(&mut self, declaration: &str) {
            self.decl_fns.push(declaration.to_string());
        }
        fn define_struct(&mut self, definition: &str) {
            self.structs.push(definition.to_string());
        }
        fn declare_global(&mut self, declaration: &str) {
            self.globals.push(declaration.to_string());
        }
        fn declare_uniform(&mut self, opaque_decl_ptr: usize) -> String {
            format!("u_uni_{}", opaque_decl_ptr)
        }
        fn sample_shader(&mut self, index: i32, coords: &str) -> String {
            format!("sampleShader_{}({})", index, coords)
        }
        fn sample_color_filter(&mut self, index: i32, color: &str) -> String {
            format!("sampleCF_{}({})", index, color)
        }
        fn sample_blender(&mut self, index: i32, src: &str, dst: &str) -> String {
            format!("sampleBlend_{}({}, {})", index, src, dst)
        }
        fn to_linear_srgb(&mut self, color: &str) -> String {
            format!("toLin({})", color)
        }
        fn from_linear_srgb(&mut self, color: &str) -> String {
            format!("fromLin({})", color)
        }
    }

    #[test]
    fn test_pipeline_stage_end_to_end() {
        let mut b = TestBuilder::new();
        // Uniform + child shader + child colorFilter + child blender + global
        let v_uni = b.add_var(
            "uVal",
            b.t_float,
            modifier_flag::UNIFORM,
            BUILTIN_NONE,
            false,
        );
        let s_uni = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_uni,
                base_type: b.t_float,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 7,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_uni }, false);

        let v_sh = b.add_var("childSh", b.t_shader, modifier_flag::UNIFORM, BUILTIN_NONE, false);
        let s_sh = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_sh,
                base_type: b.t_shader,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_sh }, false);

        let v_cf = b.add_var("childCF", b.t_cf, modifier_flag::UNIFORM, BUILTIN_NONE, false);
        let s_cf = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_cf,
                base_type: b.t_cf,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_cf }, false);

        let v_bl = b.add_var(
            "childBl",
            b.t_blender,
            modifier_flag::UNIFORM,
            BUILTIN_NONE,
            false,
        );
        let s_bl = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_bl,
                base_type: b.t_blender,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_bl }, false);

        let p_coords = b.add_var("xy", b.t_float2, 0, BUILTIN_NONE, false);
        let p_in = b.add_var("src", b.t_half4, 0, BUILTIN_NONE, false);
        let p_dst = b.add_var("dst", b.t_half4, 0, BUILTIN_NONE, false);

        // Local var shadowing `_coords`!
        let v_shadow = b.add_var("_coords", b.t_float, 0, BUILTIN_NONE, false);
        let lit1 = b.lit_f(1.0);
        let s_shadow = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_shadow,
                base_type: b.t_float,
                array_size: 0,
                value: Some(lit1),
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });

        let e_coords = b.var_ref(p_coords);
        let e_sh = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::ChildCall {
                child: v_sh,
                args: vec![e_coords],
            },
        });
        let e_cf = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::ChildCall {
                child: v_cf,
                args: vec![e_sh],
            },
        });
        let e_dst = b.var_ref(p_dst);
        let e_bl = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::ChildCall {
                child: v_bl,
                args: vec![e_cf, e_dst],
            },
        });
        let f_tolin = b.ir.add_func(FuncDeclIr {
            name: "toLinearSrgb".to_string(),
            mangled_name: "toLinearSrgb".to_string(),
            return_type: b.t_half4,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::ToLinearSrgb,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let e_lin = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::FunctionCall {
                call_site_id: 0,
                func: f_tolin,
                args: vec![e_bl],
            },
        });
        let s_ret = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Return { expr: Some(e_lin) },
        });
        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_float4,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![p_coords, p_in, p_dst],
            main_coords_param: Some(p_coords),
            main_input_color_param: Some(p_in),
            main_dest_color_param: Some(p_dst),
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: vec![s_shadow, s_ret],
            },
            false,
        );

        let cfg = PipelineStageConfig {
            program_kind: ProgramKind::RuntimeBlender,
            sample_coords: Some("_coords".to_string()),
            input_color: Some("_inColor".to_string()),
            dest_color: Some("_canvasColor".to_string()),
        };
        let mut cb = MockCallbacks::default();
        convert_program(&b.ir, &cfg, &mut cb);

        assert_eq!(cb.def_fns.len(), 1);
        assert_eq!(
            cb.def_fns[0].0,
            "float4 main_stage(float2 xy, half4 src, half4 dst)"
        );
        assert_eq!(
            cb.def_fns[0].1,
            "float _coords_0 = 1.0;\nreturn half4(toLin(sampleBlend_2(sampleCF_1(sampleShader_0(_coords)), _canvasColor)));\n"
        );
        assert!(cb.def_fns[0].2);
    }

    #[test]
    fn test_pipeline_stage_specialization_and_unreachable_discard() {
        let mut b = TestBuilder::new();
        let v_sh = b.add_var("s0", b.t_shader, modifier_flag::UNIFORM, BUILTIN_NONE, false);
        let s_sh = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::VarDeclaration {
                var: v_sh,
                base_type: b.t_shader,
                array_size: 0,
                value: None,
                pos: Position::INVALID,
                opaque_decl_ptr: 0,
            },
        });
        b.ir.add_element(ProgramElementIr::GlobalVar { decl: s_sh }, false);

        // Specialized helper `helper(shader c, float2 p)`
        let p_c = b.add_var("c", b.t_shader, 0, BUILTIN_NONE, false);
        let p_p = b.add_var("p", b.t_float2, 0, BUILTIN_NONE, false);
        let e_p = b.var_ref(p_p);
        let e_call_child = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::ChildCall {
                child: p_c,
                args: vec![e_p],
            },
        });
        let s_hret = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Return {
                expr: Some(e_call_child),
            },
        });
        let f_helper = b.ir.add_func(FuncDeclIr {
            name: "helper".to_string(),
            mangled_name: "helper".to_string(),
            return_type: b.t_half4,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![p_c, p_p],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_helper,
                body_children: vec![s_hret],
            },
            false,
        );

        // Unreachable specialized function (empty specializations vec -> must be discarded!)
        let p_unused = b.add_var("u", b.t_shader, 0, BUILTIN_NONE, false);
        let f_dead = b.ir.add_func(FuncDeclIr {
            name: "dead".to_string(),
            mangled_name: "dead".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: false,
            params: vec![p_unused],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_dead,
                body_children: vec![],
            },
            false,
        );

        // main calls helper(s0, coords)
        let p_xy = b.add_var("xy", b.t_float2, 0, BUILTIN_NONE, false);
        let e_s0 = b.var_ref(v_sh);
        let e_xy = b.var_ref(p_xy);
        let e_call_h = b.ir.add_expr(ExprNode {
            expr_type: b.t_half4,
            kind: ExprIr::FunctionCall {
                call_site_id: 42,
                func: f_helper,
                args: vec![e_s0, e_xy],
            },
        });
        let s_mret = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Return {
                expr: Some(e_call_h),
            },
        });
        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_half4,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![p_xy],
            main_coords_param: Some(p_xy),
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: vec![s_mret],
            },
            false,
        );

        // Populate specialization table
        b.ir.specialization.func_specializations.insert(
            f_helper,
            vec![SpecializationEntry {
                param_mappings: vec![(p_c, v_sh, "s0".to_string())],
            }],
        );
        b.ir.specialization
            .func_specializations
            .insert(f_dead, vec![]);
        b.ir.specialization.call_map.insert((42, -1), 0);

        let cfg = PipelineStageConfig {
            program_kind: ProgramKind::RuntimeShader,
            sample_coords: Some("_coords".to_string()),
            input_color: None,
            dest_color: None,
        };
        let mut cb = MockCallbacks::default();
        convert_program(&b.ir, &cfg, &mut cb);

        assert_eq!(cb.decl_fns, vec!["half4 helper_s0_0(float2 p);"]);
        assert_eq!(cb.def_fns.len(), 2);
        assert_eq!(cb.def_fns[0].0, "half4 helper_s0_0(float2 p)");
        assert_eq!(cb.def_fns[0].1, "return sampleShader_0(p);\n");
        assert_eq!(cb.def_fns[1].0, "half4 main_stage(float2 xy)");
        assert_eq!(cb.def_fns[1].1, "return half4(helper_s0_0(_coords));\n");
    }

    #[test]
    fn test_float_formatting_and_precedence() {
        assert_eq!(to_string_f32(0.0), "0.0");
        assert_eq!(to_string_f32(1.0), "1.0");
        assert_eq!(to_string_f32(0.5), "0.5");
        assert_eq!(to_string_f32(-0.475), "-0.475");

        let mut b = TestBuilder::new();
        let l1 = b.lit_i(1);
        let l2 = b.lit_i(2);
        let l3 = b.lit_i(3);
        let add = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            kind: ExprIr::Binary {
                op: OperatorKind::Plus,
                left: l1,
                right: l2,
                right_contains_rt_adjust: false,
            },
        });
        let mul = b.ir.add_expr(ExprNode {
            expr_type: b.t_int,
            kind: ExprIr::Binary {
                op: OperatorKind::Star,
                left: add,
                right: l3,
                right_contains_rt_adjust: false,
            },
        });
        let s = b.ir.add_stmt(StmtNode {
            is_empty: false,
            kind: StmtIr::Expression {
                expr: mul,
                has_side_effects: true,
            },
        });
        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: vec![s],
            },
            false,
        );
        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        let out = generate_glsl(&b.ir, &caps, GlslSettings::default());
        assert_eq!(out.code, "void main() {\n(1 + 2) * 3;\n}\n");
    }

    #[test]
    fn test_more_glsl_workarounds_fragcoord_minabs_compound_and_samplemask() {
        let mut b = TestBuilder::new();
        let v_x = b.add_var("x", b.t_float, 0, BUILTIN_NONE, false);
        let v_y = b.add_var("y", b.t_float, 0, BUILTIN_NONE, false);
        let v_v4 = b.add_var("v", b.t_float4, 0, BUILTIN_NONE, false);
        let v_fc = b.add_var("sk_FragCoord", b.t_float4, 0, SK_FRAGCOORD_BUILTIN, true);
        let v_cw = b.add_var("sk_Clockwise", b.t_bool, 0, SK_CLOCKWISE_BUILTIN, true);
        let v_sm = b.add_var("sk_SampleMask", b.t_uint, 0, SK_SAMPLEMASK_BUILTIN, true);

        let f_abs = b.ir.add_func(FuncDeclIr {
            name: "abs".to_string(),
            mangled_name: "abs".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Abs,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_min = b.ir.add_func(FuncDeclIr {
            name: "min".to_string(),
            mangled_name: "min".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Min,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_fma = b.ir.add_func(FuncDeclIr {
            name: "fma".to_string(),
            mangled_name: "fma".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Fma,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_sat = b.ir.add_func(FuncDeclIr {
            name: "saturate".to_string(),
            mangled_name: "saturate".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Saturate,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        let f_ldexp = b.ir.add_func(FuncDeclIr {
            name: "ldexp".to_string(),
            mangled_name: "ldexp".to_string(),
            return_type: b.t_float,
            modifier_flags: 0,
            module_type: ModuleType::SkslShared,
            intrinsic_kind: IntrinsicKind::Ldexp,
            is_main: false,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });

        let ex = b.var_ref(v_x);
        let ey = b.var_ref(v_y);
        let ev4 = b.var_ref(v_v4);
        let efc = b.var_ref(v_fc);
        let ecw = b.var_ref(v_cw);
        let esm = b.var_ref(v_sm);
        let e1u = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            kind: ExprIr::Literal {
                value: LiteralValue::Int(1),
            },
        });
        let e_assign_sm = b.ir.add_expr(ExprNode {
            expr_type: b.t_uint,
            kind: ExprIr::Binary {
                op: OperatorKind::Eq,
                left: esm,
                right: e1u,
                right_contains_rt_adjust: false,
            },
        });
        let e_abs = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 0,
                func: f_abs,
                args: vec![ex],
            },
        });
        let e_min = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 1,
                func: f_min,
                args: vec![ey, e_abs],
            },
        });
        let e_fma = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 2,
                func: f_fma,
                args: vec![ex, ey, ex],
            },
        });
        let e_sat = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 3,
                func: f_sat,
                args: vec![ex],
            },
        });
        let neg_y = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::Prefix {
                op: OperatorKind::Minus,
                operand: ey,
            },
        });
        let e_ldexp = b.ir.add_expr(ExprNode {
            expr_type: b.t_float,
            kind: ExprIr::FunctionCall {
                call_site_id: 4,
                func: f_ldexp,
                args: vec![ex, neg_y],
            },
        });
        let e_mat2_triv = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            kind: ExprIr::ConstructorCompound {
                type_id: b.t_float2x2,
                args: vec![ev4],
                first_arg_is_trivial: true,
            },
        });
        let e_mat2_nontriv = b.ir.add_expr(ExprNode {
            expr_type: b.t_float2x2,
            kind: ExprIr::ConstructorCompound {
                type_id: b.t_float2x2,
                args: vec![ev4],
                first_arg_is_trivial: false,
            },
        });
        let e_setting = b.ir.add_expr(ExprNode {
            expr_type: b.t_bool,
            kind: ExprIr::Setting {
                name: "mustGuardDivisionEvenAfterExplicitZeroCheck".to_string(),
            },
        });

        let stmts: Vec<StmtId> = [
            efc,
            ecw,
            e_assign_sm,
            e_min,
            e_fma,
            e_sat,
            e_ldexp,
            e_mat2_triv,
            e_mat2_nontriv,
            e_setting,
        ]
        .into_iter()
        .map(|e| {
            b.ir.add_stmt(StmtNode {
                is_empty: false,
                kind: StmtIr::Expression {
                    expr: e,
                    has_side_effects: true,
                },
            })
        })
        .collect();

        let f_main = b.ir.add_func(FuncDeclIr {
            name: "main".to_string(),
            mangled_name: "main".to_string(),
            return_type: b.t_void,
            modifier_flags: 0,
            module_type: ModuleType::Program,
            intrinsic_kind: IntrinsicKind::NotIntrinsic,
            is_main: true,
            params: vec![],
            main_coords_param: None,
            main_input_color_param: None,
            main_dest_color_param: None,
        });
        b.ir.add_element(
            ProgramElementIr::Function {
                decl: f_main,
                body_children: stmts,
            },
            false,
        );

        let mut caps = ShaderCaps::default();
        caps.version_decl_string = None;
        caps.can_use_frag_coord = false;
        caps.can_use_min_and_abs_together = false;
        caps.builtin_fma_support = false;
        caps.must_force_negated_ldexp_param_to_multiply = true;
        caps.must_guard_division_even_after_explicit_zero_check = true;

        let mut settings = GlslSettings::default();
        settings.kind = ProgramKind::Fragment;
        settings.rt_flip_uniform = rt_flip::FRAG_COORD; // masked off because !can_use_frag_coord!

        let out = generate_glsl(&b.ir, &caps, settings);
        assert!(out.errors.is_empty());
        assert!(!out.code.contains("uniform vec2 u_skRTFlip"));
        assert!(out.code.contains("in vec4 sk_FragCoord_Workaround;\n"));
        assert!(out
            .code
            .contains("    float sk_FragCoord_InvW = 1. / sk_FragCoord_Workaround.w;\n"));
        assert!(out.code.contains("gl_SampleMask[0] = int(1u);"));
        assert!(out
            .code
            .contains("((minAbsHackVar0 = abs(x)) < (minAbsHackVar1 = y) ? minAbsHackVar0 : minAbsHackVar1);"));
        assert!(out.code.contains("((x) * (y) + (x));"));
        assert!(out.code.contains("clamp(x, 0.0, 1.0);"));
        assert!(out.code.contains("ldexp(x, y * -1);"));
        assert!(out.code.contains("mat2(v.xy, v.zw);"));
        assert!(out
            .code
            .contains("((_tempVec2 = v), mat2(_tempVec2.xy, _tempVec2.zw));"));
        assert!(out.code.contains("true;"));
    }
}
