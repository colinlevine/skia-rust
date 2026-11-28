//! Safe Rust port of `src/sksl/codegen/SkSLGLSLCodeGenerator.cpp`.
//!
//! Matches Google Skia's GLSL output byte-for-byte across all `ShaderCaps`
//! workarounds, GLSL versions, extensions, precision qualifiers, polyfills,
//! and pretty-printing modes.

use crate::types::{
    modifier_flag, rt_flip, swizzle_mask_string, to_string_f32, BuiltinTypeTag, ElementId, ExprId,
    ExprIr, FieldAccessOwnerKind, FuncDeclId, GLSLGeneration, GlslSettings, IntrinsicKind, Layout,
    LiteralValue, OperatorKind, OperatorPrecedence, Position, PrettyPrint, ProgramElementIr,
    ProgramIr, ShaderCaps, SpvDim, StmtId, StmtIr, TypeId, TypeKind, BUILTIN_NONE, INVALID_ID,
    K_SHARPEN_TEXTURES_BIAS_ARG, SKSL_RTFLIP_NAME, SK_CLOCKWISE_BUILTIN, SK_FRAGCOLOR_BUILTIN,
    SK_FRAGCOORD_BUILTIN, SK_INSTANCEID_BUILTIN, SK_LASTFRAGCOLOR_BUILTIN, SK_POINTSIZE_BUILTIN,
    SK_POSITION_BUILTIN, SK_SAMPLEMASKIN_BUILTIN, SK_SAMPLEMASK_BUILTIN,
    SK_SECONDARYFRAGCOLOR_BUILTIN, SK_VERTEXID_BUILTIN, TYPE_UNSIZED_ARRAY,
};

const K_DETERMINANT2: &str = concat!(
    "float _determinant2(mat2 m) {",
    "return m[0].x*m[1].y - m[0].y*m[1].x;",
    "}"
);

const K_DETERMINANT3: &str = concat!(
    "float _determinant3(mat3 m) {",
    "float ",
    "a00 = m[0].x, a01 = m[0].y, a02 = m[0].z,",
    "a10 = m[1].x, a11 = m[1].y, a12 = m[1].z,",
    "a20 = m[2].x, a21 = m[2].y, a22 = m[2].z,",
    "b01 = a22*a11 - a12*a21,",
    "b11 =-a22*a10 + a12*a20,",
    "b21 = a21*a10 - a11*a20;",
    "return a00*b01 + a01*b11 + a02*b21;",
    "}"
);

const K_DETERMINANT4: &str = concat!(
    "mat4 _determinant4(mat4 m) {",
    "float ",
    "a00 = m[0].x, a01 = m[0].y, a02 = m[0].z, a03 = m[0].w,",
    "a10 = m[1].x, a11 = m[1].y, a12 = m[1].z, a13 = m[1].w,",
    "a20 = m[2].x, a21 = m[2].y, a22 = m[2].z, a23 = m[2].w,",
    "a30 = m[3].x, a31 = m[3].y, a32 = m[3].z, a33 = m[3].w,",
    "b00 = a00*a11 - a01*a10,",
    "b01 = a00*a12 - a02*a10,",
    "b02 = a00*a13 - a03*a10,",
    "b03 = a01*a12 - a02*a11,",
    "b04 = a01*a13 - a03*a11,",
    "b05 = a02*a13 - a03*a12,",
    "b06 = a20*a31 - a21*a30,",
    "b07 = a20*a32 - a22*a30,",
    "b08 = a20*a33 - a23*a30,",
    "b09 = a21*a32 - a22*a31,",
    "b10 = a21*a33 - a23*a31,",
    "b11 = a22*a33 - a23*a32;",
    "return b00*b11 - b01*b10 + b02*b09 + b03*b08 - b04*b07 + b05*b06;",
    "}"
);

const K_INVERSE2: &str = concat!(
    "mat2 _inverse2(mat2 m) {",
    "return mat2(m[1].y, -m[0].y, -m[1].x, m[0].x) / (m[0].x * m[1].y - m[0].y * m[1].x);",
    "}"
);

const K_INVERSE3: &str = concat!(
    "mat3 _inverse3(mat3 m) {",
    "float ",
    "a00 = m[0].x, a01 = m[0].y, a02 = m[0].z,",
    "a10 = m[1].x, a11 = m[1].y, a12 = m[1].z,",
    "a20 = m[2].x, a21 = m[2].y, a22 = m[2].z,",
    "b01 = a22*a11 - a12*a21,",
    "b11 =-a22*a10 + a12*a20,",
    "b21 = a21*a10 - a11*a20,",
    "det = a00*b01 + a01*b11 + a02*b21;",
    "return mat3(",
    "b01, (-a22*a01 + a02*a21), ( a12*a01 - a02*a11),",
    "b11, ( a22*a00 - a02*a20), (-a12*a00 + a02*a10),",
    "b21, (-a21*a00 + a01*a20), ( a11*a00 - a01*a10)) / det;",
    "}"
);

const K_INVERSE4: &str = concat!(
    "mat4 _inverse4(mat4 m) {",
    "float ",
    "a00 = m[0].x, a01 = m[0].y, a02 = m[0].z, a03 = m[0].w,",
    "a10 = m[1].x, a11 = m[1].y, a12 = m[1].z, a13 = m[1].w,",
    "a20 = m[2].x, a21 = m[2].y, a22 = m[2].z, a23 = m[2].w,",
    "a30 = m[3].x, a31 = m[3].y, a32 = m[3].z, a33 = m[3].w,",
    "b00 = a00*a11 - a01*a10,",
    "b01 = a00*a12 - a02*a10,",
    "b02 = a00*a13 - a03*a10,",
    "b03 = a01*a12 - a02*a11,",
    "b04 = a01*a13 - a03*a11,",
    "b05 = a02*a13 - a03*a12,",
    "b06 = a20*a31 - a21*a30,",
    "b07 = a20*a32 - a22*a30,",
    "b08 = a20*a33 - a23*a30,",
    "b09 = a21*a32 - a22*a31,",
    "b10 = a21*a33 - a23*a31,",
    "b11 = a22*a33 - a23*a32,",
    "det = b00*b11 - b01*b10 + b02*b09 + b03*b08 - b04*b07 + b05*b06;",
    "return mat4(",
    "a11*b11 - a12*b10 + a13*b09,",
    "a02*b10 - a01*b11 - a03*b09,",
    "a31*b05 - a32*b04 + a33*b03,",
    "a22*b04 - a21*b05 - a23*b03,",
    "a12*b08 - a10*b11 - a13*b07,",
    "a00*b11 - a02*b08 + a03*b07,",
    "a32*b02 - a30*b05 - a33*b01,",
    "a20*b05 - a22*b02 + a23*b01,",
    "a10*b10 - a11*b08 + a13*b06,",
    "a01*b08 - a00*b10 - a03*b06,",
    "a30*b04 - a31*b02 + a33*b00,",
    "a21*b02 - a20*b04 - a23*b00,",
    "a11*b07 - a10*b09 - a12*b06,",
    "a00*b09 - a01*b07 + a02*b06,",
    "a31*b01 - a30*b03 - a32*b00,",
    "a20*b03 - a21*b01 + a22*b00) / det;",
    "}"
);

/// Checks if `identifier` is in GLSL's reserved-word list from section 3.6 of the GLSL 4.60 spec.
pub fn is_reserved_identifier(identifier: &str) -> bool {
    matches!(
        identifier,
        "active"
            | "centroid"
            | "coherent"
            | "common"
            | "filter"
            | "partition"
            | "patch"
            | "precise"
            | "resource"
            | "restrict"
            | "shared"
            | "smooth"
            | "subroutine"
    )
}

/// Result of running GLSL code generation.
#[derive(Debug, Clone)]
pub struct GlslOutput {
    pub code: String,
    pub errors: Vec<(Position, String)>,
}

pub struct GlslCodeGenerator<'a> {
    program: &'a ProgramIr,
    caps: &'a ShaderCaps,
    settings: GlslSettings,

    out: String,
    extensions: String,
    globals: String,
    extra_functions: String,
    function_header: String,
    var_count: i32,
    indentation: i32,
    at_line_start: bool,
    current_function: Option<FuncDeclId>,

    found_derivatives: bool,
    found_external_sampler_decl: bool,
    found_rect_sampler_decl: bool,
    setup_clockwise: bool,
    setup_frag_position: bool,
    setup_frag_coord_workaround: bool,

    written_determinant2: bool,
    written_determinant3: bool,
    written_determinant4: bool,
    written_inverse2: bool,
    written_inverse3: bool,
    written_inverse4: bool,
    written_transpose: [[bool; 3]; 3],

    errors: Vec<(Position, String)>,
}

/// Entry point: generates GLSL source code and any codegen errors for `program`.
pub fn generate_glsl(
    program: &ProgramIr,
    caps: &ShaderCaps,
    settings: GlslSettings,
) -> GlslOutput {
    let mut cg = GlslCodeGenerator {
        program,
        caps,
        settings,
        out: String::new(),
        extensions: String::new(),
        globals: String::new(),
        extra_functions: String::new(),
        function_header: String::new(),
        var_count: 0,
        indentation: 0,
        at_line_start: false,
        current_function: None,
        found_derivatives: false,
        found_external_sampler_decl: false,
        found_rect_sampler_decl: false,
        setup_clockwise: false,
        setup_frag_position: false,
        setup_frag_coord_workaround: false,
        written_determinant2: false,
        written_determinant3: false,
        written_determinant4: false,
        written_inverse2: false,
        written_inverse3: false,
        written_inverse4: false,
        written_transpose: [[false; 3]; 3],
        errors: Vec::new(),
    };
    cg.generate_code();
    GlslOutput {
        code: cg.out,
        errors: cg.errors,
    }
}

impl<'a> GlslCodeGenerator<'a> {
    fn write(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if self.at_line_start && self.settings.pretty_print == PrettyPrint::Yes {
            for _ in 0..self.indentation {
                self.out.push_str("    ");
            }
        }
        self.out.push_str(s);
        self.at_line_start = false;
    }

    fn write_line(&mut self, s: &str) {
        self.write(s);
        self.out.push('\n');
        self.at_line_start = true;
    }

    fn finish_line(&mut self) {
        if !self.at_line_start {
            self.write_line("");
        }
    }

    fn write_extension(&mut self, name: &str, require: bool) {
        self.extensions.push_str("#extension ");
        self.extensions.push_str(name);
        self.extensions
            .push_str(if require { " : require\n" } else { " : enable\n" });
    }

    fn uses_precision_modifiers(&self) -> bool {
        self.caps.uses_precision_modifiers
    }

    fn write_identifier(&mut self, identifier: &str) {
        if identifier.contains("__") || identifier.contains("_X") {
            for ch in identifier.chars() {
                if ch == '_' {
                    self.write("_X");
                } else {
                    let mut buf = [0u8; 4];
                    self.write(ch.encode_utf8(&mut buf));
                }
            }
        } else {
            if is_reserved_identifier(identifier) {
                self.write("_skReserved_");
            }
            self.write(identifier);
        }
    }

    fn get_type_name(&self, raw: TypeId) -> String {
        let resolved_id = self.program.ty(raw).resolved_type;
        let ty = self.program.ty(resolved_id);
        match ty.type_kind {
            TypeKind::Vector => {
                let comp = self.program.ty(ty.component_type);
                let prefix = if matches!(
                    comp.builtin_tag,
                    BuiltinTypeTag::Float | BuiltinTypeTag::Half
                ) {
                    "vec"
                } else if comp.is_signed() {
                    "ivec"
                } else if comp.is_unsigned() {
                    "uvec"
                } else if comp.builtin_tag == BuiltinTypeTag::Bool {
                    "bvec"
                } else {
                    "vec"
                };
                format!("{}{}", prefix, ty.columns)
            }
            TypeKind::Matrix => {
                let mut result = format!("mat{}", ty.columns);
                if ty.columns != ty.rows {
                    result.push('x');
                    result.push_str(&ty.rows.to_string());
                }
                result
            }
            TypeKind::Array => {
                let base_name = self.get_type_name(ty.component_type);
                if ty.is_unsized_array() {
                    format!("{}[]", base_name)
                } else {
                    format!("{}[{}]", base_name, ty.columns)
                }
            }
            TypeKind::Scalar => match ty.builtin_tag {
                BuiltinTypeTag::Half => "float".to_string(),
                BuiltinTypeTag::Short => "int".to_string(),
                BuiltinTypeTag::UShort => "uint".to_string(),
                _ => ty.name.clone(),
            },
            _ => ty.name.clone(),
        }
    }

    fn write_type(&mut self, type_id: TypeId) {
        let name = self.get_type_name(type_id);
        self.write_identifier(&name);
    }

    fn get_type_precision(&self, type_id: TypeId) -> &'static str {
        if self.uses_precision_modifiers() {
            let ty = self.program.ty(type_id);
            match ty.type_kind {
                TypeKind::Scalar => match ty.builtin_tag {
                    BuiltinTypeTag::Short | BuiltinTypeTag::UShort | BuiltinTypeTag::Half => {
                        if self.settings.force_high_precision {
                            "highp "
                        } else {
                            "mediump "
                        }
                    }
                    BuiltinTypeTag::Float | BuiltinTypeTag::Int | BuiltinTypeTag::UInt => "highp ",
                    _ => "",
                },
                TypeKind::Vector | TypeKind::Matrix | TypeKind::Array => {
                    if ty.component_type != INVALID_ID {
                        self.get_type_precision(ty.component_type)
                    } else {
                        ""
                    }
                }
                _ => "",
            }
        } else {
            ""
        }
    }

    fn write_type_precision(&mut self, type_id: TypeId) {
        let prec = self.get_type_precision(type_id);
        self.write(prec);
    }

    fn write_modifiers(&mut self, layout: &Layout, flags: i32, global_context: bool) {
        let layout_str = layout.padded_description();
        self.write(&layout_str);

        if (flags & modifier_flag::FLAT) != 0 {
            self.write("flat ");
        }
        if (flags & modifier_flag::NO_PERSPECTIVE) != 0 {
            self.write("noperspective ");
        }
        if (flags & modifier_flag::CONST) != 0 {
            self.write("const ");
        }
        if (flags & modifier_flag::UNIFORM) != 0 {
            self.write("uniform ");
        }
        let has_in = (flags & modifier_flag::IN) != 0;
        let has_out = (flags & modifier_flag::OUT) != 0;
        if has_in && has_out {
            self.write("inout ");
        } else if has_in {
            if global_context && self.caps.glsl_generation < GLSLGeneration::K130 {
                self.write(if self.settings.kind.is_vertex() {
                    "attribute "
                } else {
                    "varying "
                });
            } else {
                self.write("in ");
            }
        } else if has_out {
            if global_context && self.caps.glsl_generation < GLSLGeneration::K130 {
                self.write("varying ");
            } else {
                self.write("out ");
            }
        }
        if (flags & modifier_flag::READ_ONLY) != 0 {
            self.write("readonly ");
        }
        if (flags & modifier_flag::WRITE_ONLY) != 0 {
            self.write("writeonly ");
        }
        if (flags & modifier_flag::BUFFER) != 0 {
            self.write("buffer ");
        }
    }

    fn write_struct_definition(&mut self, type_id: TypeId) {
        let ty = self.program.ty(type_id);
        self.write("struct ");
        self.write_identifier(&ty.name);
        self.write_line(" {");
        self.indentation += 1;
        for f in &ty.fields {
            self.write_modifiers(&f.layout, f.modifier_flags, false);
            self.write_type_precision(f.type_id);
            let field_ty = self.program.ty(f.type_id);
            let base_type = if field_ty.is_array() {
                field_ty.component_type
            } else {
                f.type_id
            };
            self.write_type(base_type);
            self.write(" ");
            self.write_identifier(&f.name);
            if field_ty.is_array() {
                let dim = format!("[{}]", field_ty.columns);
                self.write(&dim);
            }
            self.write_line(";");
        }
        self.indentation -= 1;
        self.write_line("};");
    }

    fn write_interface_block(
        &mut self,
        var_id: u32,
        type_name: &str,
        struct_type: TypeId,
        instance_name: &str,
        array_size: i32,
    ) {
        if type_name == "sk_PerVertex" {
            return;
        }
        let var = self.program.var(var_id);
        self.write_modifiers(&var.layout, var.modifier_flags, true);
        self.write_type(struct_type);
        self.write_line(" {");
        self.indentation += 1;
        let st = self.program.ty(struct_type);
        for f in &st.fields {
            self.write_modifiers(&f.layout, f.modifier_flags, false);
            self.write_type_precision(f.type_id);
            self.write_type(f.type_id);
            self.write(" ");
            self.write_identifier(&f.name);
            self.write_line(";");
        }
        self.indentation -= 1;
        self.write("}");
        if !instance_name.is_empty() {
            self.write(" ");
            self.write_identifier(instance_name);
            if array_size > 0 {
                self.write("[");
                self.write(&array_size.to_string());
                self.write("]");
            }
        }
        self.write_line(";");
    }

    fn is_abs(&self, expr_id: ExprId) -> bool {
        if let ExprIr::FunctionCall { func, .. } = &self.program.expr(expr_id).kind {
            self.program.func(*func).intrinsic_kind == IntrinsicKind::Abs
        } else {
            false
        }
    }

    fn write_min_abs_hack(&mut self, abs_expr: ExprId, other_expr: ExprId) {
        let tmp_var1 = format!("minAbsHackVar{}", self.var_count);
        self.var_count += 1;
        let tmp_var2 = format!("minAbsHackVar{}", self.var_count);
        self.var_count += 1;

        let abs_ty = self.program.expr(abs_expr).expr_type;
        let other_ty = self.program.expr(other_expr).expr_type;
        self.function_header.push_str(&format!(
            "    {}{} {};\n",
            self.get_type_precision(abs_ty),
            self.get_type_name(abs_ty),
            tmp_var1
        ));
        self.function_header.push_str(&format!(
            "    {}{} {};\n",
            self.get_type_precision(other_ty),
            self.get_type_name(other_ty),
            tmp_var2
        ));

        self.write(&format!("(({} = ", tmp_var1));
        self.write_expression(abs_expr, OperatorPrecedence::Assignment);
        self.write(&format!(") < ({} = ", tmp_var2));
        self.write_expression(other_expr, OperatorPrecedence::Assignment);
        self.write(&format!(") ? {} : {})", tmp_var1, tmp_var2));
    }

    fn write_inverse_sqrt_hack(&mut self, x: ExprId) {
        self.write("(1.0 / sqrt(");
        self.write_expression(x, OperatorPrecedence::EXPRESSION);
        self.write("))");
    }

    fn write_determinant_hack(&mut self, mat: ExprId) {
        let ty = self.program.expr(mat).expr_type;
        if self.program.matches_square_float_or_half_mat(ty, 2) {
            self.write("_determinant2(");
            if !self.written_determinant2 {
                self.written_determinant2 = true;
                self.extra_functions.push_str(K_DETERMINANT2);
            }
        } else if self.program.matches_square_float_or_half_mat(ty, 3) {
            self.write("_determinant3(");
            if !self.written_determinant3 {
                self.written_determinant3 = true;
                self.extra_functions.push_str(K_DETERMINANT3);
            }
        } else if self.program.matches_square_float_or_half_mat(ty, 4) {
            self.write("_determinant4(");
            if !self.written_determinant4 {
                self.written_determinant4 = true;
                self.extra_functions.push_str(K_DETERMINANT4);
            }
        } else {
            self.write("determinant(");
        }
        self.write_expression(mat, OperatorPrecedence::EXPRESSION);
        self.write(")");
    }

    fn write_inverse_hack(&mut self, mat: ExprId) {
        let ty = self.program.expr(mat).expr_type;
        if self.program.matches_square_float_or_half_mat(ty, 2) {
            self.write("_inverse2(");
            if !self.written_inverse2 {
                self.written_inverse2 = true;
                self.extra_functions.push_str(K_INVERSE2);
            }
        } else if self.program.matches_square_float_or_half_mat(ty, 3) {
            self.write("_inverse3(");
            if !self.written_inverse3 {
                self.written_inverse3 = true;
                self.extra_functions.push_str(K_INVERSE3);
            }
        } else if self.program.matches_square_float_or_half_mat(ty, 4) {
            self.write("_inverse4(");
            if !self.written_inverse4 {
                self.written_inverse4 = true;
                self.extra_functions.push_str(K_INVERSE4);
            }
        } else {
            self.write("inverse(");
        }
        self.write_expression(mat, OperatorPrecedence::EXPRESSION);
        self.write(")");
    }

    fn write_transpose_hack(&mut self, mat: ExprId) {
        let ty_id = self.program.expr(mat).expr_type;
        let ty = self.program.ty(ty_id);
        let c = ty.columns;
        let r = ty.rows;
        let name = format!("transpose{}{}", c, r);

        debug_assert!((2..=4).contains(&c));
        debug_assert!((2..=4).contains(&r));
        let ci = (c - 2) as usize;
        let ri = (r - 2) as usize;
        if !self.written_transpose[ci][ri] {
            self.written_transpose[ci][ri] = true;
            let type_name = self.get_type_name(ty_id);
            let transposed = if r == c {
                format!("mat{}", r)
            } else {
                format!("mat{}x{}", r, c)
            };
            self.extra_functions.push_str(&format!(
                "{} {}({} m) {{ return {}(",
                transposed, name, type_name, transposed
            ));
            let mut first = true;
            for row in 0..r {
                for column in 0..c {
                    if !first {
                        self.extra_functions.push_str(", ");
                    }
                    first = false;
                    self.extra_functions
                        .push_str(&format!("m[{}][{}]", column, row));
                }
            }
            self.extra_functions.push_str("); }\n");
        }
        self.write(&format!("{}(", name));
        self.write_expression(mat, OperatorPrecedence::EXPRESSION);
        self.write(")");
    }

    fn write_function_call(&mut self, func_id: FuncDeclId, args: &[ExprId]) {
        let func = self.program.func(func_id);
        let mut is_texture_function_with_bias = false;
        let mut name_written = false;
        let mut closing_paren = ")";

        match func.intrinsic_kind {
            IntrinsicKind::Atan => {
                if self.caps.must_force_negated_atan_param_to_float && args.len() == 2 {
                    if let ExprIr::Prefix { op, operand } = self.program.expr(args[1]).kind {
                        if op == OperatorKind::Minus {
                            self.write("atan(");
                            self.write_expression(args[0], OperatorPrecedence::Sequence);
                            self.write(", -1.0 * ");
                            self.write_expression(operand, OperatorPrecedence::Multiplicative);
                            self.write(")");
                            return;
                        }
                    }
                }
            }
            IntrinsicKind::Ldexp => {
                if self.caps.must_force_negated_ldexp_param_to_multiply && args.len() == 2 {
                    if let ExprIr::Prefix { op, operand } = self.program.expr(args[1]).kind {
                        if op == OperatorKind::Minus {
                            self.write("ldexp(");
                            self.write_expression(args[0], OperatorPrecedence::Sequence);
                            self.write(", ");
                            self.write_expression(operand, OperatorPrecedence::Multiplicative);
                            self.write(" * -1)");
                            return;
                        }
                    }
                }
            }
            IntrinsicKind::DFdy | IntrinsicKind::DFdx | IntrinsicKind::Fwidth => {
                if func.intrinsic_kind == IntrinsicKind::DFdy {
                    closing_paren = "))";
                    self.write("(");
                    if !self.settings.force_no_rt_flip {
                        self.write(SKSL_RTFLIP_NAME);
                        self.write(".y * ");
                    }
                    self.write("dFdy");
                    name_written = true;
                }
                if !self.found_derivatives {
                    if let Some(ext) = self.caps.shader_derivative_extension_string.as_deref() {
                        self.write_extension(ext, true);
                        self.found_derivatives = true;
                    }
                }
            }
            IntrinsicKind::Determinant => {
                if !self.caps.builtin_determinant_support {
                    self.write_determinant_hack(args[0]);
                    return;
                }
            }
            IntrinsicKind::Fma => {
                if !self.caps.builtin_fma_support {
                    self.write("((");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write(") * (");
                    self.write_expression(args[1], OperatorPrecedence::Sequence);
                    self.write(") + (");
                    self.write_expression(args[2], OperatorPrecedence::Sequence);
                    self.write("))");
                    return;
                }
            }
            IntrinsicKind::Fract => {
                if !self.caps.can_use_fract_for_negative_values {
                    self.write("(0.5 - sign(");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write(") * (0.5 - fract(abs(");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write("))))");
                    return;
                }
            }
            IntrinsicKind::Inverse => {
                if self.caps.glsl_generation < GLSLGeneration::K140 {
                    self.write_inverse_hack(args[0]);
                    return;
                }
            }
            IntrinsicKind::Inversesqrt => {
                if self.caps.glsl_generation < GLSLGeneration::K130 {
                    self.write_inverse_sqrt_hack(args[0]);
                    return;
                }
            }
            IntrinsicKind::Min => {
                if !self.caps.can_use_min_and_abs_together {
                    if self.is_abs(args[0]) {
                        self.write_min_abs_hack(args[0], args[1]);
                        return;
                    }
                    if self.is_abs(args[1]) {
                        self.write_min_abs_hack(args[1], args[0]);
                        return;
                    }
                }
            }
            IntrinsicKind::Saturate => {
                self.write("clamp(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", 0.0, 1.0)");
                return;
            }
            IntrinsicKind::Sample => {
                let arg0_ty = self.program.ty(self.program.expr(args[0]).expr_type);
                let arg1_ty_id = self.program.expr(args[1]).expr_type;
                let (dim, proj) = match arg0_ty.dimensions {
                    SpvDim::Dim1D => {
                        is_texture_function_with_bias = true;
                        ("1D", !self.program.matches_float_scalar(arg1_ty_id))
                    }
                    SpvDim::Dim2D => {
                        if arg0_ty.builtin_tag != BuiltinTypeTag::SamplerExternalOES {
                            is_texture_function_with_bias = true;
                        }
                        ("2D", !self.program.matches_float_vec(arg1_ty_id, 2))
                    }
                    SpvDim::Dim3D => {
                        is_texture_function_with_bias = true;
                        ("3D", !self.program.matches_float_vec(arg1_ty_id, 3))
                    }
                    SpvDim::DimCube => {
                        is_texture_function_with_bias = true;
                        ("Cube", false)
                    }
                    SpvDim::DimRect => ("2DRect", false),
                    SpvDim::DimBuffer => ("Buffer", false),
                    SpvDim::DimSubpassData => ("SubpassData", false),
                    SpvDim::DimTileImageDataEXT | SpvDim::DimMax => ("", false),
                };
                self.write("texture");
                if self.caps.glsl_generation < GLSLGeneration::K130 {
                    self.write(dim);
                }
                if proj {
                    self.write("Proj");
                }
                name_written = true;
            }
            IntrinsicKind::SampleGrad => {
                self.write("textureGrad");
                name_written = true;
            }
            IntrinsicKind::SampleLod => {
                self.write("textureLod");
                name_written = true;
            }
            IntrinsicKind::Transpose => {
                if self.caps.glsl_generation < GLSLGeneration::K130 {
                    self.write_transpose_hack(args[0]);
                    return;
                }
            }
            _ => {}
        }

        if !name_written {
            self.write_identifier(&func.mangled_name);
        }
        self.write("(");
        let mut first = true;
        for &arg in args {
            if !first {
                self.write(", ");
            }
            first = false;
            self.write_expression(arg, OperatorPrecedence::Sequence);
        }
        if self.settings.sharpen_textures && is_texture_function_with_bias {
            self.write(K_SHARPEN_TEXTURES_BIAS_ARG);
        }
        self.write(closing_paren);
    }

    fn write_constructor_diagonal_matrix(&mut self, type_id: TypeId, arg: ExprId) {
        let ty = self.program.ty(type_id);
        if ty.columns == 4 && ty.rows == 2 {
            self.write("(");
            self.write_type(type_id);
            self.write("(1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0) * ");
            self.write_expression(arg, OperatorPrecedence::Multiplicative);
            self.write(")");
            return;
        }
        self.write_any_constructor(type_id, &[arg]);
    }

    fn write_constructor_compound(
        &mut self,
        type_id: TypeId,
        args: &[ExprId],
        first_arg_is_trivial: bool,
    ) {
        let ty = self.program.ty(type_id);
        if ty.is_matrix() && args.len() == 1 {
            let expr_id = args[0];
            let expr_ty_id = self.program.expr(expr_id).expr_type;
            let expr_ty = self.program.ty(expr_ty_id);
            if expr_ty.is_vector() && expr_ty.columns == 4 {
                if first_arg_is_trivial {
                    self.write_type(type_id);
                    self.write("(");
                    self.write_expression(expr_id, OperatorPrecedence::Postfix);
                    self.write(".xy, ");
                    self.write_expression(expr_id, OperatorPrecedence::Postfix);
                    self.write(".zw)");
                } else {
                    let temp_vec = format!("_tempVec{}", self.var_count);
                    self.var_count += 1;
                    self.function_header.push_str(&format!(
                        "    {}{} {};\n",
                        self.get_type_precision(expr_ty_id),
                        self.get_type_name(expr_ty_id),
                        temp_vec
                    ));
                    self.write("((");
                    self.write(&temp_vec);
                    self.write(" = ");
                    self.write_expression(expr_id, OperatorPrecedence::Assignment);
                    self.write("), ");
                    self.write_type(type_id);
                    self.write("(");
                    self.write(&temp_vec);
                    self.write(".xy, ");
                    self.write(&temp_vec);
                    self.write(".zw))");
                }
                return;
            }
        }
        self.write_any_constructor(type_id, args);
    }

    fn write_cast_constructor(
        &mut self,
        type_id: TypeId,
        arg: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        let arg_ty_id = self.program.expr(arg).expr_type;
        let arg_ty = self.program.ty(arg_ty_id);
        if self.get_type_name(type_id) == self.get_type_name(arg_ty_id)
            || arg_ty.builtin_tag == BuiltinTypeTag::FloatLiteral
        {
            self.write_expression(arg, parent_precedence);
            return;
        }
        self.write_any_constructor(type_id, &[arg]);
    }

    fn write_any_constructor(&mut self, type_id: TypeId, args: &[ExprId]) {
        self.write_type(type_id);
        self.write("(");
        let mut first = true;
        for &arg in args {
            if !first {
                self.write(", ");
            }
            first = false;
            self.write_expression(arg, OperatorPrecedence::Sequence);
        }
        self.write(")");
    }

    fn write_frag_coord(&mut self) {
        if !self.caps.can_use_frag_coord {
            if !self.setup_frag_coord_workaround {
                let precision = if self.uses_precision_modifiers() {
                    "highp "
                } else {
                    ""
                };
                self.function_header.push_str(precision);
                self.function_header
                    .push_str("    float sk_FragCoord_InvW = 1. / sk_FragCoord_Workaround.w;\n");
                self.function_header.push_str(precision);
                self.function_header.push_str(
                    "    vec4 sk_FragCoord_Resolved = vec4(sk_FragCoord_Workaround.xyz * sk_FragCoord_InvW, sk_FragCoord_InvW);\n",
                );
                self.function_header.push_str(
                    "    sk_FragCoord_Resolved.xy = floor(sk_FragCoord_Resolved.xy) + vec2(.5);\n",
                );
                self.setup_frag_coord_workaround = true;
            }
            self.write("sk_FragCoord_Resolved");
            return;
        }

        if !self.setup_frag_position {
            if self.uses_precision_modifiers() {
                self.function_header.push_str("highp ");
            }
            self.function_header
                .push_str("    vec4 sk_FragCoord = vec4(gl_FragCoord.x, ");
            if self.settings.force_no_rt_flip {
                self.function_header.push_str("gl_FragCoord.y, ");
            } else {
                self.function_header.push_str(SKSL_RTFLIP_NAME);
                self.function_header.push_str(".x + ");
                self.function_header.push_str(SKSL_RTFLIP_NAME);
                self.function_header.push_str(".y * gl_FragCoord.y, ");
            }
            self.function_header
                .push_str("gl_FragCoord.z, gl_FragCoord.w);\n");
            self.setup_frag_position = true;
        }
        self.write("sk_FragCoord");
    }

    fn write_variable_reference(&mut self, var_id: u32, pos: Position) {
        let var = self.program.var(var_id);
        match var.layout.builtin {
            SK_FRAGCOLOR_BUILTIN => {
                if self.caps.must_declare_fragment_shader_output() {
                    self.write("sk_FragColor");
                } else {
                    self.write("gl_FragColor");
                }
            }
            SK_SECONDARYFRAGCOLOR_BUILTIN => {
                if self.caps.dual_source_blending_support {
                    self.write("gl_SecondaryFragColorEXT");
                } else {
                    self.errors
                        .push((pos, "'sk_SecondaryFragColor' not supported".to_string()));
                }
            }
            SK_FRAGCOORD_BUILTIN => {
                self.write_frag_coord();
            }
            SK_CLOCKWISE_BUILTIN => {
                if !self.setup_clockwise {
                    self.function_header
                        .push_str("    bool sk_Clockwise = gl_FrontFacing;\n");
                    if !self.settings.force_no_rt_flip {
                        self.function_header.push_str("    if (");
                        self.function_header.push_str(SKSL_RTFLIP_NAME);
                        self.function_header.push_str(
                            ".y < 0.0) {\n        sk_Clockwise = !sk_Clockwise;\n    }\n",
                        );
                    }
                    self.setup_clockwise = true;
                }
                self.write("sk_Clockwise");
            }
            SK_VERTEXID_BUILTIN => self.write("gl_VertexID"),
            SK_INSTANCEID_BUILTIN => self.write("gl_InstanceID"),
            SK_LASTFRAGCOLOR_BUILTIN => {
                if let Some(name) = self.caps.fb_fetch_color_name.as_deref() {
                    self.write(name);
                } else {
                    self.errors
                        .push((pos, "'sk_LastFragColor' not supported".to_string()));
                }
            }
            SK_SAMPLEMASKIN_BUILTIN => self.write("uint(gl_SampleMaskIn[0])"),
            SK_SAMPLEMASK_BUILTIN => self.write("gl_SampleMask[0]"),
            _ => {
                let mangled = var.mangled_name.clone();
                self.write_identifier(&mangled);
            }
        }
    }

    fn write_index_expression(&mut self, base: ExprId, index: ExprId) {
        self.write_expression(base, OperatorPrecedence::Postfix);
        self.write("[");
        self.write_expression(index, OperatorPrecedence::EXPRESSION);
        self.write("]");
    }

    fn is_sk_position(&self, expr_id: ExprId) -> bool {
        if let ExprIr::FieldAccess {
            base, field_index, ..
        } = &self.program.expr(expr_id).kind
        {
            let base_ty = self.program.ty(self.program.expr(*base).expr_type);
            if let Some(field) = base_ty.fields.get(*field_index) {
                return field.layout.builtin == SK_POSITION_BUILTIN;
            }
        }
        false
    }

    fn is_sk_samplemask(&self, expr_id: ExprId) -> bool {
        if let ExprIr::VariableReference { var, .. } = &self.program.expr(expr_id).kind {
            return self.program.var(*var).layout.builtin == SK_SAMPLEMASK_BUILTIN;
        }
        false
    }

    fn write_field_access(
        &mut self,
        base: ExprId,
        field_index: usize,
        owner_kind: FieldAccessOwnerKind,
    ) {
        if owner_kind == FieldAccessOwnerKind::Default {
            self.write_expression(base, OperatorPrecedence::Postfix);
            self.write(".");
        }
        let base_ty = self.program.ty(self.program.expr(base).expr_type);
        let field = &base_ty.fields[field_index];
        match field.layout.builtin {
            SK_POSITION_BUILTIN => self.write("gl_Position"),
            SK_POINTSIZE_BUILTIN => self.write("gl_PointSize"),
            _ => self.write_identifier(&field.name),
        }
    }

    fn write_swizzle(&mut self, base: ExprId, components: &[crate::types::SwizzleComponent]) {
        self.write_expression(base, OperatorPrecedence::Postfix);
        self.write(".");
        let mask = swizzle_mask_string(components);
        self.write(&mask);
    }

    fn write_matrix_comparison_workaround(&mut self, op: OperatorKind, left: ExprId, right: ExprId) {
        let temp_mat1 = format!("_tempMatrix{}", self.var_count);
        self.var_count += 1;
        let temp_mat2 = format!("_tempMatrix{}", self.var_count);
        self.var_count += 1;

        let left_ty = self.program.expr(left).expr_type;
        let right_ty = self.program.expr(right).expr_type;
        self.function_header.push_str(&format!(
            "    {}{} {};\n    {}{} {};\n",
            self.get_type_precision(left_ty),
            self.get_type_name(left_ty),
            temp_mat1,
            self.get_type_precision(right_ty),
            self.get_type_name(right_ty),
            temp_mat2,
        ));
        self.write(&format!("(({} = ", temp_mat1));
        self.write_expression(left, OperatorPrecedence::Assignment);
        self.write(&format!("), ({} = ", temp_mat2));
        self.write_expression(right, OperatorPrecedence::Assignment);
        self.write(&format!("), ({}", temp_mat1));
        self.write(op.operator_name());
        self.write(&format!("{}))", temp_mat2));
    }

    fn write_binary_expression(
        &mut self,
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
        right_contains_rt_adjust: bool,
        parent_precedence: OperatorPrecedence,
    ) {
        let left_ty = self.program.ty(self.program.expr(left).expr_type);
        let right_ty = self.program.ty(self.program.expr(right).expr_type);
        if self.caps.rewrite_matrix_comparisons
            && left_ty.is_matrix()
            && right_ty.is_matrix()
            && op.is_equality()
        {
            self.write_matrix_comparison_workaround(op, left, right);
            return;
        }

        let precedence = op.binary_precedence();
        if precedence >= parent_precedence {
            self.write("(");
        }
        let needs_position_workaround = self.settings.kind.is_vertex()
            && op.is_assignment()
            && self.is_sk_position(left)
            && !right_contains_rt_adjust
            && !self.caps.can_use_frag_coord;
        if needs_position_workaround {
            self.write("sk_FragCoord_Workaround = (");
        }
        self.write_expression(left, precedence);
        self.write(op.operator_name());

        let is_assignment_to_sample_mask = self.settings.kind.is_fragment()
            && op.is_assignment()
            && self.is_sk_samplemask(left);
        if is_assignment_to_sample_mask {
            self.write("int(");
        }
        self.write_expression(right, precedence);
        if is_assignment_to_sample_mask {
            self.write(")");
        }
        if needs_position_workaround {
            self.write(")");
        }
        if precedence >= parent_precedence {
            self.write(")");
        }
    }

    fn write_ternary_expression(
        &mut self,
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        if OperatorPrecedence::Ternary >= parent_precedence {
            self.write("(");
        }
        self.write_expression(test, OperatorPrecedence::Ternary);
        self.write(" ? ");
        self.write_expression(if_true, OperatorPrecedence::Ternary);
        self.write(" : ");
        self.write_expression(if_false, OperatorPrecedence::Ternary);
        if OperatorPrecedence::Ternary >= parent_precedence {
            self.write(")");
        }
    }

    fn write_prefix_expression(
        &mut self,
        op: OperatorKind,
        operand: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        if OperatorPrecedence::Prefix >= parent_precedence {
            self.write("(");
        }
        self.write(op.tight_operator_name());
        self.write_expression(operand, OperatorPrecedence::Prefix);
        if OperatorPrecedence::Prefix >= parent_precedence {
            self.write(")");
        }
    }

    fn write_postfix_expression(
        &mut self,
        op: OperatorKind,
        operand: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        if OperatorPrecedence::Postfix >= parent_precedence {
            self.write("(");
        }
        self.write_expression(operand, OperatorPrecedence::Postfix);
        self.write(op.tight_operator_name());
        if OperatorPrecedence::Postfix >= parent_precedence {
            self.write(")");
        }
    }

    fn write_literal(&mut self, type_id: TypeId, value: LiteralValue) {
        let ty = self.program.ty(type_id);
        match value {
            LiteralValue::Int(v) => {
                if ty.builtin_tag == BuiltinTypeTag::UInt {
                    self.write(&format!("{}u", v & 0xffff_ffff));
                } else if ty.builtin_tag == BuiltinTypeTag::UShort {
                    self.write(&format!("{}u", v & 0xffff));
                } else {
                    self.write(&v.to_string());
                }
            }
            LiteralValue::Bool(b) => {
                self.write(if b { "true" } else { "false" });
            }
            LiteralValue::Float(f) => {
                let s = to_string_f32(f);
                self.write(&s);
            }
        }
    }

    fn write_expression(&mut self, expr_id: ExprId, parent_precedence: OperatorPrecedence) {
        let node = self.program.expr(expr_id);
        let expr_type = node.expr_type;
        match &node.kind {
            ExprIr::Binary {
                op,
                left,
                right,
                right_contains_rt_adjust,
            } => self.write_binary_expression(
                *op,
                *left,
                *right,
                *right_contains_rt_adjust,
                parent_precedence,
            ),
            ExprIr::ConstructorDiagonalMatrix { type_id, arg } => {
                self.write_constructor_diagonal_matrix(*type_id, *arg);
            }
            ExprIr::ConstructorArrayCast { arg, .. } => {
                self.write_expression(*arg, parent_precedence);
            }
            ExprIr::ConstructorCompound {
                type_id,
                args,
                first_arg_is_trivial,
            } => {
                self.write_constructor_compound(*type_id, args, *first_arg_is_trivial);
            }
            ExprIr::ConstructorAny { type_id, args } => {
                self.write_any_constructor(*type_id, args);
            }
            ExprIr::ConstructorCast { type_id, arg } => {
                self.write_cast_constructor(*type_id, *arg, parent_precedence);
            }
            ExprIr::Empty => self.write("false"),
            ExprIr::FieldAccess {
                base,
                field_index,
                owner_kind,
            } => self.write_field_access(*base, *field_index, *owner_kind),
            ExprIr::FunctionCall { func, args, .. } => self.write_function_call(*func, args),
            ExprIr::Literal { value } => self.write_literal(expr_type, *value),
            ExprIr::Prefix { op, operand } => {
                self.write_prefix_expression(*op, *operand, parent_precedence);
            }
            ExprIr::Postfix { op, operand } => {
                self.write_postfix_expression(*op, *operand, parent_precedence);
            }
            ExprIr::Setting { name } => {
                let val = self.caps.lookup_setting(name);
                self.write(if val { "true" } else { "false" });
            }
            ExprIr::Swizzle { base, components } => self.write_swizzle(*base, components),
            ExprIr::VariableReference { var, pos } => self.write_variable_reference(*var, *pos),
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => self.write_ternary_expression(*test, *if_true, *if_false, parent_precedence),
            ExprIr::Index { base, index } => self.write_index_expression(*base, *index),
            ExprIr::ChildCall { .. } => {}
        }
    }

    fn should_rewrite_void_typed_functions(&self, func: Option<FuncDeclId>) -> bool {
        if let Some(id) = func {
            let f = self.program.func(id);
            !f.is_main
                && self.program.ty(f.return_type).is_void()
                && !self.caps.can_use_void_in_sequence_expressions
        } else {
            false
        }
    }

    fn write_function_declaration(&mut self, func_id: FuncDeclId) {
        let f = self.program.func(func_id);
        if self.should_rewrite_void_typed_functions(Some(func_id)) {
            self.write("float ");
        } else {
            self.write_type_precision(f.return_type);
            self.write_type(f.return_type);
            self.write(" ");
        }
        self.write_identifier(&f.mangled_name);
        self.write("(");
        let mut first = true;
        for (index, &param_id) in f.params.iter().enumerate() {
            if f.is_main && f.main_coords_param == Some(param_id) {
                continue;
            }
            if !first {
                self.write(", ");
            }
            first = false;
            let param = self.program.var(param_id);
            let mut flags = param.modifier_flags;
            if self.caps.remove_const_from_function_parameters {
                flags &= !modifier_flag::CONST;
            }
            self.write_modifiers(&param.layout, flags, false);
            let param_ty = self.program.ty(param.type_id);
            let (elem_ty_id, array_size) = if param_ty.is_array() {
                (param_ty.component_type, Some(param_ty.columns))
            } else {
                (param.type_id, None)
            };
            self.write_type_precision(elem_ty_id);
            self.write_type(elem_ty_id);
            self.write(" ");
            if !param.name.is_empty() {
                self.write_identifier(&param.mangled_name);
            } else {
                self.write("_skAnonymousParam");
                self.write(&index.to_string());
            }
            if let Some(s) = array_size {
                self.write("[");
                if s != TYPE_UNSIZED_ARRAY {
                    self.write(&s.to_string());
                }
                self.write("]");
            }
        }
        self.write(")");
    }

    fn write_function(&mut self, decl: FuncDeclId, body_children: &[StmtId]) {
        self.setup_frag_position = false;
        self.setup_frag_coord_workaround = false;
        self.setup_clockwise = false;
        self.current_function = Some(decl);

        self.write_function_declaration(decl);
        self.write_line(" {");
        self.indentation += 1;

        self.function_header.clear();
        let saved_out = std::mem::take(&mut self.out);
        for &stmt_id in body_children {
            if !self.program.stmt(stmt_id).is_empty {
                self.write_statement(stmt_id);
                self.finish_line();
            }
        }
        if self.should_rewrite_void_typed_functions(Some(decl)) {
            self.write_line("return 0.0;");
        }
        self.indentation -= 1;
        self.write_line("}");

        let body_buf = std::mem::replace(&mut self.out, saved_out);
        let header_buf = std::mem::take(&mut self.function_header);
        self.write(&header_buf);
        self.write(&body_buf);

        self.current_function = None;
    }

    fn write_function_prototype(&mut self, decl: FuncDeclId) {
        self.write_function_declaration(decl);
        self.write_line(";");
    }

    fn write_global_var_declaration(&mut self, decl_stmt: StmtId) {
        if let StmtIr::VarDeclaration { var, .. } = &self.program.stmt(decl_stmt).kind {
            match self.program.var(*var).layout.builtin {
                BUILTIN_NONE => {
                    self.write_var_declaration(decl_stmt, true);
                    self.finish_line();
                }
                SK_FRAGCOLOR_BUILTIN => {
                    if self.caps.must_declare_fragment_shader_output() {
                        if self.settings.frag_color_is_in_out {
                            self.write("inout ");
                        } else {
                            self.write("out ");
                        }
                        if self.uses_precision_modifiers() {
                            self.write("mediump ");
                        }
                        self.write_line("vec4 sk_FragColor;");
                    }
                }
                _ => {}
            }
        }
    }

    fn write_var_declaration(&mut self, decl_stmt: StmtId, global: bool) {
        let StmtIr::VarDeclaration {
            var: var_id,
            base_type,
            array_size,
            value,
            pos,
            ..
        } = self.program.stmt(decl_stmt).kind
        else {
            return;
        };

        let var = self.program.var(var_id);
        self.write_modifiers(&var.layout, var.modifier_flags, global);

        if global && (var.modifier_flags & modifier_flag::UNIFORM) == 0 {
            let base_kind = self.program.ty(base_type).type_kind;
            if matches!(
                base_kind,
                TypeKind::Sampler | TypeKind::SeparateSampler | TypeKind::Texture
            ) {
                self.write("uniform ");
            }
        }

        self.write_type_precision(base_type);
        self.write_type(base_type);
        self.write(" ");
        self.write_identifier(&var.mangled_name);
        if array_size > 0 {
            self.write("[");
            self.write(&array_size.to_string());
            self.write("]");
        }
        if let Some(val_expr) = value {
            self.write(" = ");
            self.write_expression(val_expr, OperatorPrecedence::EXPRESSION);
        }

        let var_ty = self.program.ty(var.type_id);
        if !self.found_external_sampler_decl
            && var_ty.builtin_tag == BuiltinTypeTag::SamplerExternalOES
        {
            if !self.caps.external_texture_support {
                self.errors
                    .push((pos, "external texture support is not enabled".to_string()));
            } else {
                if let Some(ext) = self.caps.external_texture_extension_string.as_deref() {
                    self.write_extension(ext, true);
                }
                if let Some(ext2) = self
                    .caps
                    .second_external_texture_extension_string
                    .as_deref()
                {
                    self.write_extension(ext2, true);
                }
                self.found_external_sampler_decl = true;
            }
        }
        if !self.found_rect_sampler_decl && var_ty.builtin_tag == BuiltinTypeTag::Sampler2DRect {
            self.found_rect_sampler_decl = true;
        }
        self.write(";");
    }

    fn write_statement(&mut self, stmt_id: StmtId) {
        let node = self.program.stmt(stmt_id);
        match &node.kind {
            StmtIr::Block { is_scope, children } => {
                self.write_block(*is_scope || node.is_empty, children);
            }
            StmtIr::Expression {
                expr,
                has_side_effects,
            } => {
                if self.settings.optimize && !*has_side_effects {
                    return;
                }
                self.write_expression(*expr, OperatorPrecedence::Statement);
                self.write(";");
            }
            StmtIr::Return { expr } => {
                self.write("return");
                if let Some(e) = *expr {
                    self.write(" ");
                    self.write_expression(e, OperatorPrecedence::EXPRESSION);
                } else if self.should_rewrite_void_typed_functions(self.current_function) {
                    self.write(" 0.0");
                }
                self.write(";");
            }
            StmtIr::VarDeclaration { .. } => {
                self.write_var_declaration(stmt_id, false);
            }
            StmtIr::If {
                test,
                if_true,
                if_false,
            } => {
                self.write("if (");
                self.write_expression(*test, OperatorPrecedence::EXPRESSION);
                self.write(") ");
                self.write_statement(*if_true);
                if let Some(f_stmt) = *if_false {
                    self.write(" else ");
                    self.write_statement(f_stmt);
                }
            }
            StmtIr::For {
                init,
                test,
                next,
                body,
            } => {
                if init.is_none() && test.is_some() && next.is_none() {
                    self.write("while (");
                    self.write_expression(test.unwrap(), OperatorPrecedence::EXPRESSION);
                    self.write(") ");
                    self.write_statement(*body);
                    return;
                }
                self.write("for (");
                if let Some(init_stmt) = *init {
                    if !self.program.stmt(init_stmt).is_empty {
                        self.write_statement(init_stmt);
                    } else {
                        self.write("; ");
                    }
                } else {
                    self.write("; ");
                }
                if let Some(t) = *test {
                    self.write_expression(t, OperatorPrecedence::EXPRESSION);
                }
                self.write("; ");
                if let Some(n) = *next {
                    self.write_expression(n, OperatorPrecedence::EXPRESSION);
                }
                self.write(") ");
                self.write_statement(*body);
            }
            StmtIr::Do { stmt, test } => {
                self.write("do ");
                self.write_statement(*stmt);
                self.write(" while (");
                self.write_expression(*test, OperatorPrecedence::EXPRESSION);
                self.write(");");
            }
            StmtIr::Switch { value, cases } => {
                self.write_switch_statement(*value, cases);
            }
            StmtIr::Break => self.write("break;"),
            StmtIr::Continue => self.write("continue;"),
            StmtIr::Discard => self.write("discard;"),
            StmtIr::Nop => self.write(";"),
        }
    }

    fn write_block(&mut self, is_scope: bool, children: &[StmtId]) {
        if is_scope {
            self.write_line("{");
            self.indentation += 1;
        }
        for &stmt_id in children {
            if !self.program.stmt(stmt_id).is_empty {
                self.write_statement(stmt_id);
                self.finish_line();
            }
        }
        if is_scope {
            self.indentation -= 1;
            self.write("}");
        }
    }

    fn write_switch_statement(&mut self, value: ExprId, cases: &[crate::types::SwitchCaseIr]) {
        if self.caps.rewrite_switch_statements {
            let fallthrough_var = format!("_tmpSwitchFallthrough{}", self.var_count);
            self.var_count += 1;
            let value_var = format!("_tmpSwitchValue{}", self.var_count);
            self.var_count += 1;
            let loop_var = format!("_tmpSwitchLoop{}", self.var_count);
            self.var_count += 1;

            self.write("int ");
            self.write(&value_var);
            self.write(" = ");
            self.write_expression(value, OperatorPrecedence::Assignment);
            self.write(", ");
            self.write(&fallthrough_var);
            self.write_line(" = 0;");
            self.write("for (int ");
            self.write(&loop_var);
            self.write(" = 0; ");
            self.write(&loop_var);
            self.write(" < 1; ");
            self.write(&loop_var);
            self.write_line("++) {");
            self.indentation += 1;

            let mut first_case = true;
            for c in cases {
                if !c.is_default {
                    self.write("if ((");
                    if first_case {
                        first_case = false;
                    } else {
                        self.write(&fallthrough_var);
                        self.write(" > 0) || (");
                    }
                    self.write(&value_var);
                    self.write(" == ");
                    self.write(&c.value.to_string());
                    self.write_line(")) {");
                    self.indentation += 1;

                    self.write_statement(c.stmt);
                    self.finish_line();
                    self.write(&fallthrough_var);
                    self.write(" = 1;");
                    self.write_line("");

                    self.indentation -= 1;
                    self.write_line("}");
                } else {
                    self.write_statement(c.stmt);
                    self.finish_line();
                }
            }

            self.indentation -= 1;
            self.write_line("}");
            return;
        }

        self.write("switch (");
        self.write_expression(value, OperatorPrecedence::EXPRESSION);
        self.write_line(") {");
        self.indentation += 1;

        if cases.len() == 1 && cases[0].is_default {
            self.write_line("case 0:");
        }

        let mut found_empty_case = false;
        for c in cases {
            if c.is_default {
                self.write_line("default:");
            } else {
                self.write("case ");
                self.write(&c.value.to_string());
                self.write_line(":");
            }
            if self.program.stmt(c.stmt).is_empty {
                found_empty_case = true;
            } else {
                found_empty_case = false;
                self.indentation += 1;
                self.write_statement(c.stmt);
                self.finish_line();
                self.indentation -= 1;
            }
        }
        if found_empty_case {
            self.indentation += 1;
            self.write_line("break;");
            self.indentation -= 1;
        }
        self.indentation -= 1;
        self.finish_line();
        self.write("}");
    }

    fn write_header(&mut self) {
        if let Some(ver) = self.caps.version_decl_string.as_deref() {
            self.write(ver);
            self.finish_line();
        }
    }

    fn write_program_element(&mut self, elem_id: ElementId) {
        match self.program.element(elem_id) {
            ProgramElementIr::Extension { name } => self.write_extension(name, true),
            ProgramElementIr::GlobalVar { decl } => self.write_global_var_declaration(*decl),
            ProgramElementIr::InterfaceBlock {
                var,
                type_name,
                struct_type,
                instance_name,
                array_size,
            } => {
                self.write_interface_block(*var, type_name, *struct_type, instance_name, *array_size)
            }
            ProgramElementIr::Function {
                decl,
                body_children,
            } => self.write_function(*decl, body_children),
            ProgramElementIr::FunctionPrototype { decl } => self.write_function_prototype(*decl),
            ProgramElementIr::Modifiers {
                layout,
                modifier_flags,
            } => {
                self.write_modifiers(layout, *modifier_flags, true);
                self.write_line(";");
            }
            ProgramElementIr::StructDefinition { type_id } => {
                self.write_struct_definition(*type_id);
            }
        }
    }

    fn write_input_vars(&mut self) {
        let mut use_rt_flip_uniform = self.settings.rt_flip_uniform;
        if !self.caps.can_use_frag_coord {
            use_rt_flip_uniform &= !rt_flip::FRAG_COORD;
        }
        if use_rt_flip_uniform != rt_flip::NONE {
            let precision = if self.uses_precision_modifiers() {
                "highp "
            } else {
                ""
            };
            self.globals.push_str("uniform ");
            self.globals.push_str(precision);
            self.globals.push_str("vec2 ");
            self.globals.push_str(SKSL_RTFLIP_NAME);
            self.globals.push_str(";\n");
        }
    }

    fn generate_code(&mut self) {
        self.write_header();

        let header_out = std::mem::take(&mut self.out);

        // Pass 1: Write all program elements except FunctionDefinition.
        let all_elems: Vec<ElementId> = self.program.all_elements().collect();
        for &elem_id in &all_elems {
            if !matches!(
                self.program.element(elem_id),
                ProgramElementIr::Function { .. }
            ) {
                self.write_program_element(elem_id);
            }
        }

        // Pass 2: Emit prototypes for every built-in (shared) FunctionDefinition.
        for &elem_id in &self.program.shared_elements {
            if let ProgramElementIr::Function { decl, .. } = self.program.element(elem_id) {
                self.write_function_declaration(*decl);
                self.write_line(";");
            }
        }

        // Pass 3: Write FunctionDefinitions last.
        for &elem_id in &all_elems {
            if matches!(
                self.program.element(elem_id),
                ProgramElementIr::Function { .. }
            ) {
                self.write_program_element(elem_id);
            }
        }

        let body = std::mem::replace(&mut self.out, header_out);

        self.out.push_str(&self.extensions);
        self.write_input_vars();
        self.out.push_str(&self.globals);

        if !self.caps.can_use_frag_coord {
            let layout = Layout::default();
            if self.settings.kind.is_vertex() {
                self.write_modifiers(&layout, modifier_flag::OUT, true);
                if self.uses_precision_modifiers() {
                    self.write("highp ");
                }
                self.write("vec4 sk_FragCoord_Workaround;\n");
            } else if self.settings.kind.is_fragment() {
                self.write_modifiers(&layout, modifier_flag::IN, true);
                if self.uses_precision_modifiers() {
                    self.write("highp ");
                }
                self.write("vec4 sk_FragCoord_Workaround;\n");
            }
        }

        if self.uses_precision_modifiers() {
            let precision = if self.settings.force_high_precision {
                "highp"
            } else {
                "mediump"
            };
            self.write(&format!("precision {} float;\n", precision));
            self.write(&format!("precision {} sampler2D;\n", precision));
            if self.found_external_sampler_decl
                && !self.caps.no_default_precision_for_external_samplers
            {
                self.write(&format!("precision {} samplerExternalOES;\n", precision));
            }
            if self.found_rect_sampler_decl {
                self.write(&format!("precision {} sampler2DRect;\n", precision));
            }
        }

        self.out.push_str(&self.extra_functions);
        self.out.push_str(&body);
    }
}
