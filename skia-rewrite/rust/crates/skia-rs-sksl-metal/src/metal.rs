//! Safe Rust port of `SkSLMetalCodeGenerator.cpp`.
//!
//! Converts an SkSL `ProgramIr` into Metal Shading Language (`MSL`) source text,
//! matching Google Skia's `SkSL::MetalCodeGenerator` byte-for-byte.

use crate::{FxHashMap, FxHashSet};

use crate::types::{
    is_compute_builtin, is_subgroup_builtin, modifier_flag, swizzle_mask_string, to_string_f32,
    BuiltinTypeTag, ElementId, ExprId, ExprIr, FieldAccessOwnerKind, FuncDeclId, IntrinsicKind,
    Layout, LiteralValue, MemoryLayout, MemoryLayoutStandard, MetalSettings, MetalShaderCaps,
    OperatorKind, OperatorPrecedence, Position, PrettyPrint, ProgramElementIr, ProgramIr,
    ProgramKind, SpvDim, StmtId, StmtIr, TextureAccess, TypeId, TypeKind, VarId, VariableStorage,
    BUILTIN_NONE, RTFLIP_NONE, SKSL_RTFLIP_NAME, SK_CLOCKWISE_BUILTIN, SK_FRAGCOLOR_BUILTIN,
    SK_FRAGCOORD_BUILTIN, SK_GLOBALINVOCATIONID_BUILTIN, SK_INSTANCEID_BUILTIN,
    SK_LASTFRAGCOLOR_BUILTIN, SK_LOCALINVOCATIONID_BUILTIN, SK_LOCALINVOCATIONINDEX_BUILTIN,
    SK_NUMWORKGROUPS_BUILTIN, SK_POINTSIZE_BUILTIN, SK_POSITION_BUILTIN, SK_SAMPLEMASKIN_BUILTIN,
    SK_SAMPLEMASK_BUILTIN, SK_SECONDARYFRAGCOLOR_BUILTIN, SK_SUBGROUPID_BUILTIN,
    SK_SUBGROUPINVOCATIONID_BUILTIN, SK_SUBGROUPSIZE_BUILTIN, SK_VERTEXID_BUILTIN,
    SK_WORKGROUPID_BUILTIN,
};

// ============================================================================
// Constants & Polyfill Templates (verbatim from SkSLMetalCodeGenerator.cpp)
// ============================================================================

const K_TEXTURE_SUFFIX: &str = "_Tex";
const K_SAMPLER_SUFFIX: &str = "_Smplr";

const K_RESERVED_WORDS: [&str; 7] = [
    "atan2", "rsqrt", "rint", "dfdx", "dfdy", "vertex", "fragment",
];

const K_INVERSE_2X2: &str = concat!(
    "template <typename T>",
    "matrix<T, 2, 2> mat2_inverse(matrix<T, 2, 2> m) {",
    "return matrix<T, 2, 2>(m[1].y, -m[0].y, -m[1].x, m[0].x) * (1/determinant(m));",
    "}",
);

const K_INVERSE_3X3: &str = concat!(
    "template <typename T>",
    "matrix<T, 3, 3> mat3_inverse(matrix<T, 3, 3> m) {",
    "T ",
    "a00 = m[0].x, a01 = m[0].y, a02 = m[0].z,",
    "a10 = m[1].x, a11 = m[1].y, a12 = m[1].z,",
    "a20 = m[2].x, a21 = m[2].y, a22 = m[2].z,",
    "b01 =  a22*a11 - a12*a21,",
    "b11 = -a22*a10 + a12*a20,",
    "b21 =  a21*a10 - a11*a20,",
    "det = a00*b01 + a01*b11 + a02*b21;",
    "return matrix<T, 3, 3>(",
    "b01, (-a22*a01 + a02*a21), ( a12*a01 - a02*a11),",
    "b11, ( a22*a00 - a02*a20), (-a12*a00 + a02*a10),",
    "b21, (-a21*a00 + a01*a20), ( a11*a00 - a01*a10)) * (1/det);",
    "}",
);

const K_INVERSE_4X4: &str = concat!(
    "template <typename T>",
    "matrix<T, 4, 4> mat4_inverse(matrix<T, 4, 4> m) {",
    "T ",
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
    "return matrix<T, 4, 4>(",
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
    "a20*b03 - a21*b01 + a22*b00) * (1/det);",
    "}",
);

const K_MATRIX_COMP_MULT: &str = concat!(
    "template <typename T, int C, int R>",
    "matrix<T, C, R> matrixCompMult(matrix<T, C, R> a, const matrix<T, C, R> b) {",
    "for (int c = 0; c < C; ++c) { a[c] *= b[c]; }",
    "return a;",
    "}",
);

const K_OUTER_PRODUCT: &str = concat!(
    "template <typename T, int C, int R>",
    "matrix<T, C, R> outerProduct(const vec<T, R> a, const vec<T, C> b) {",
    "matrix<T, C, R> m;",
    "for (int c = 0; c < C; ++c) { m[c] = a * b[c]; }",
    "return m;",
    "}",
);

const K_WORKGROUP_UNIFORM_LOAD: &str = concat!(
    "template <typename T>\n",
    "T workgroupUniformLoad(threadgroup const T* p) {\n",
    "    threadgroup_barrier(mem_flags::mem_threadgroup);\n",
    "    T result = *p;\n",
    "    threadgroup_barrier(mem_flags::mem_threadgroup);\n",
    "    return result;\n",
    "}\n",
);

const K_ARRAY_EQUALITY_PROTOTYPES: &str = concat!(
    "template <typename T1, typename T2>",
    "bool operator==(const array_ref<T1> left, const array_ref<T2> right);",
    "template <typename T1, typename T2>",
    "bool operator!=(const array_ref<T1> left, const array_ref<T2> right);",
);

const K_ARRAY_EQUALITY_FUNCTIONS: &str = concat!(
    "template <typename T1, typename T2>",
    "bool operator==(const array_ref<T1> left, const array_ref<T2> right) {",
    "if (left.size() != right.size()) {",
    "return false;",
    "}",
    "for (size_t index = 0; index < left.size(); ++index) {",
    "if (!all(left[index] == right[index])) {",
    "return false;",
    "}",
    "}",
    "return true;",
    "}",
    "template <typename T1, typename T2>",
    "bool operator!=(const array_ref<T1> left, const array_ref<T2> right) {",
    "return !(left == right);",
    "}",
);

// ============================================================================
// Requirements bitflags
// ============================================================================

type Requirements = u32;
const K_NO_REQUIREMENTS: Requirements = 0;
const K_INPUTS_REQUIREMENT: Requirements = 1 << 0;
const K_OUTPUTS_REQUIREMENT: Requirements = 1 << 1;
const K_UNIFORMS_REQUIREMENT: Requirements = 1 << 2;
const K_GLOBALS_REQUIREMENT: Requirements = 1 << 3;
const K_FRAG_COORD_REQUIREMENT: Requirements = 1 << 4;
const K_SAMPLE_MASK_IN_REQUIREMENT: Requirements = 1 << 5;
const K_VERTEX_ID_REQUIREMENT: Requirements = 1 << 6;
const K_INSTANCE_ID_REQUIREMENT: Requirements = 1 << 7;
const K_THREADGROUPS_REQUIREMENT: Requirements = 1 << 8;

// ============================================================================
// Output struct
// ============================================================================

#[derive(Debug, Clone, Default)]
pub struct MetalOutput {
    pub code: String,
    pub errors: Vec<(Position, String)>,
}

// ============================================================================
// Helper predicates (matching static helpers in SkSLMetalCodeGenerator.cpp)
// ============================================================================

fn operator_name(op: OperatorKind) -> &'static str {
    match op {
        OperatorKind::LogicalXor => " != ",
        _ => op.operator_name(),
    }
}

fn pass_by_reference(ir: &ProgramIr, type_id: TypeId, flags: i32) -> bool {
    (flags & modifier_flag::OUT) != 0 && !ir.ty(type_id).is_unsized_array()
}

fn needs_address_space(ir: &ProgramIr, type_id: TypeId, modifiers: i32) -> bool {
    ir.ty(type_id).is_unsized_array() || pass_by_reference(ir, type_id, modifiers)
}

fn is_buffer(ir: &ProgramIr, var_id: VarId) -> bool {
    (ir.var(var_id).modifier_flags & modifier_flag::BUFFER) != 0
}

fn is_readonly(ir: &ProgramIr, var_id: VarId) -> bool {
    (ir.var(var_id).modifier_flags & modifier_flag::READ_ONLY) != 0
}

fn is_input(ir: &ProgramIr, var_id: VarId) -> bool {
    let var = ir.var(var_id);
    (var.modifier_flags & modifier_flag::IN) != 0
        && (var.layout.builtin == BUILTIN_NONE || is_compute_builtin(var.layout.builtin))
        && ir.ty(var.type_id).type_kind != TypeKind::Texture
}

fn is_output(ir: &ProgramIr, var_id: VarId) -> bool {
    let var = ir.var(var_id);
    (var.modifier_flags & modifier_flag::OUT) != 0
        && (var.modifier_flags & modifier_flag::IN) == 0
        && var.layout.builtin == BUILTIN_NONE
        && ir.ty(var.type_id).type_kind != TypeKind::Texture
}

fn is_uniforms(ir: &ProgramIr, var_id: VarId) -> bool {
    let var = ir.var(var_id);
    (var.modifier_flags & modifier_flag::UNIFORM) != 0
        && ir.ty(var.type_id).type_kind != TypeKind::Sampler
}

fn is_threadgroup(ir: &ProgramIr, var_id: VarId) -> bool {
    (ir.var(var_id).modifier_flags & modifier_flag::WORKGROUP) != 0
}

fn is_in_globals(ir: &ProgramIr, var_id: VarId) -> bool {
    (ir.var(var_id).modifier_flags & modifier_flag::CONST) == 0
}

fn is_block_ending_with_return(ir: &ProgramIr, stmt_id: StmtId) -> bool {
    let stmt = ir.stmt(stmt_id);
    let children = match &stmt.kind {
        StmtIr::Block { children, .. } => children,
        _ => return false,
    };
    for &child_id in children.iter().rev() {
        let child = ir.stmt(child_id);
        match &child.kind {
            StmtIr::Return { .. } => return true,
            StmtIr::Block { .. } => return is_block_ending_with_return(ir, child_id),
            StmtIr::Nop => continue,
            _ => break,
        }
    }
    false
}

fn is_reserved_word(name: &str) -> bool {
    K_RESERVED_WORDS.contains(&name)
}

// ============================================================================
// Index Substitution State
// ============================================================================

struct IndexSubstitutionData {
    map: FxHashMap<ExprId, String>,
    main_stream: usize,
    prefix_stream: usize,
    create_substitutes: bool,
}

// ============================================================================
// MetalCodeGenerator
// ============================================================================

struct MetalCodeGenerator<'a> {
    ir: &'a ProgramIr,
    caps: &'a MetalShaderCaps,
    settings: MetalSettings,
    kind: ProgramKind,
    pretty_print: PrettyPrint,

    /// Stream pool allowing C++ `AutoOutputStream`-equivalent re-entrant stream redirection
    /// without borrow conflicts.
    streams: Vec<String>,
    current_stream: usize,

    interface_block_name_map: FxHashMap<TypeId, String>,
    anon_interface_count: i32,
    padding_count: i32,
    function_header: String,
    extra_functions: String,
    extra_function_prototypes: String,
    var_count: i32,
    indentation: i32,
    at_line_start: bool,
    requirements_cache: FxHashMap<FuncDeclId, Requirements>,
    helpers: FxHashSet<String>,
    uniform_buffer: i32,
    rt_flip_name: String,
    current_function: Option<FuncDeclId>,
    index_substitution_stack: Vec<IndexSubstitutionData>,

    written_inverse2: bool,
    written_inverse3: bool,
    written_inverse4: bool,
    written_matrix_comp_mult: bool,
    written_outer_product: bool,
    written_workgroup_uniform_load: bool,

    errors: Vec<(Position, String)>,
}

impl<'a> MetalCodeGenerator<'a> {
    fn new(ir: &'a ProgramIr, caps: &'a MetalShaderCaps, settings: MetalSettings) -> Self {
        Self {
            ir,
            caps,
            settings,
            kind: ProgramKind::from_i8(settings.kind),
            pretty_print: PrettyPrint::from_u8(settings.pretty_print),
            streams: vec![String::new()],
            current_stream: 0,
            interface_block_name_map: FxHashMap::default(),
            anon_interface_count: 0,
            padding_count: 0,
            function_header: String::new(),
            extra_functions: String::new(),
            extra_function_prototypes: String::new(),
            var_count: 0,
            indentation: 0,
            at_line_start: false,
            requirements_cache: FxHashMap::default(),
            helpers: FxHashSet::default(),
            uniform_buffer: -1,
            rt_flip_name: String::new(),
            current_function: None,
            index_substitution_stack: Vec::new(),
            written_inverse2: false,
            written_inverse3: false,
            written_inverse4: false,
            written_matrix_comp_mult: false,
            written_outer_product: false,
            written_workgroup_uniform_load: false,
            errors: Vec::new(),
        }
    }

    fn alloc_stream(&mut self) -> usize {
        let id = self.streams.len();
        self.streams.push(String::new());
        id
    }

    fn error(&mut self, pos: Position, msg: impl Into<String>) {
        self.errors.push((pos, msg.into()));
    }

    fn write(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        let out = &mut self.streams[self.current_stream];
        if self.at_line_start && self.pretty_print == PrettyPrint::Yes {
            for _ in 0..self.indentation {
                out.push_str("    ");
            }
        }
        out.push_str(s);
        self.at_line_start = false;
    }

    fn write_line(&mut self, s: &str) {
        self.write(s);
        self.streams[self.current_stream].push('\n');
        self.at_line_start = true;
    }

    fn finish_line(&mut self) {
        if !self.at_line_start {
            self.write_line("");
        }
    }

    fn write_name(&mut self, name: &str) {
        if is_reserved_word(name) {
            self.write("_");
        }
        self.write(name);
    }

    fn type_name(&mut self, raw_id: TypeId) -> String {
        let resolved_id = self.ir.ty(raw_id).resolved_type;
        let ty = self.ir.ty(resolved_id);
        match ty.type_kind {
            TypeKind::Array => {
                let comp = ty.component_type;
                let is_unsized = ty.is_unsized_array();
                let cols = ty.columns;
                let elem_name = self.type_name(comp);
                if is_unsized {
                    format!("const device {}*", elem_name)
                } else {
                    format!("array<{}, {}>", elem_name, cols)
                }
            }
            TypeKind::Vector => {
                let comp = ty.component_type;
                let cols = ty.columns;
                format!("{}{}", self.type_name(comp), cols)
            }
            TypeKind::Matrix => {
                let comp = ty.component_type;
                let cols = ty.columns;
                let rows = ty.rows;
                format!("{}{}x{}", self.type_name(comp), cols, rows)
            }
            TypeKind::Sampler => {
                if ty.dimensions != SpvDim::Dim2D {
                    self.error(Position::INVALID, "Unsupported texture dimensions");
                }
                String::from("sampler2D")
            }
            TypeKind::Texture => match ty.texture_access {
                TextureAccess::Sample => String::from("texture2d<half>"),
                TextureAccess::Read => String::from("texture2d<half, access::read>"),
                TextureAccess::Write => String::from("texture2d<half, access::write>"),
                TextureAccess::ReadWrite => String::from("texture2d<half, access::read_write>"),
            },
            TypeKind::Atomic => String::from("atomic_uint"),
            _ => ty.name.clone(),
        }
    }

    fn write_type(&mut self, type_id: TypeId) {
        let name = self.type_name(type_id);
        self.write(&name);
    }

    fn column_type_name(&mut self, matrix_type_id: TypeId) -> String {
        let ty = self.ir.ty(matrix_type_id);
        let comp = ty.component_type;
        let rows = ty.rows;
        if rows == 1 {
            self.type_name(comp)
        } else {
            format!("{}{}", self.type_name(comp), rows)
        }
    }

    fn write_modifiers(&mut self, flags: i32) {
        if self.kind.is_compute() && (flags & (modifier_flag::IN | modifier_flag::OUT)) != 0 {
            self.write("device ");
        } else if (flags & modifier_flag::OUT) != 0 {
            self.write("thread ");
        }
        if (flags & modifier_flag::CONST) != 0 {
            self.write("const ");
        }
    }

    fn get_uniform_binding(&self, layout: &Layout) -> i32 {
        if layout.binding >= 0 {
            layout.binding
        } else {
            self.settings.default_uniform_binding
        }
    }

    fn get_uniform_set(&self, layout: &Layout) -> i32 {
        if layout.set >= 0 {
            layout.set
        } else {
            self.settings.default_uniform_set
        }
    }

    fn get_temp_variable(&mut self, type_id: TypeId) -> String {
        let temp_var = format!("_skTemp{}", self.var_count);
        self.var_count += 1;
        let ty_name = self.type_name(type_id);
        self.function_header.push_str("    ");
        self.function_header.push_str(&ty_name);
        self.function_header.push(' ');
        self.function_header.push_str(&temp_var);
        self.function_header.push_str(";\n");
        temp_var
    }

    fn get_bitcast_intrinsic(&self, out_type: TypeId) -> String {
        format!("as_type<{}>", self.ir.ty(out_type).display_name)
    }

    // ========================================================================
    // Index substitution
    // ========================================================================

    fn write_with_index_substitution<F: FnOnce(&mut Self)>(&mut self, f: F) {
        let main_stream = self.alloc_stream();
        let prefix_stream = self.alloc_stream();
        self.index_substitution_stack.push(IndexSubstitutionData {
            map: FxHashMap::default(),
            main_stream,
            prefix_stream,
            create_substitutes: true,
        });

        let old_stream = self.current_stream;
        self.current_stream = main_stream;
        f(self);
        self.current_stream = old_stream;

        let data = self.index_substitution_stack.pop().unwrap();
        let prefix = std::mem::take(&mut self.streams[data.prefix_stream]);
        let main = std::mem::take(&mut self.streams[data.main_stream]);
        if prefix.is_empty() {
            self.streams[self.current_stream].push_str(&main);
        } else {
            self.write("(");
            self.streams[self.current_stream].push_str(&prefix);
            self.streams[self.current_stream].push_str(&main);
            self.write(")");
        }
    }

    fn write_index_inner_expression(&mut self, expr_id: ExprId) {
        if let Some(top) = self.index_substitution_stack.last() {
            if let Some(existing) = top.map.get(&expr_id) {
                let s = existing.clone();
                self.write(&s);
                return;
            }
            if top.create_substitutes && !self.ir.is_trivial_expression(expr_id) {
                let prefix_stream = top.prefix_stream;
                let expr_type = self.ir.expr(expr_id).expr_type;
                let scratch_var = self.get_temp_variable(expr_type);
                self.write(&scratch_var);

                let old_stream = self.current_stream;
                self.current_stream = prefix_stream;
                self.write(&scratch_var);
                self.write(" = ");
                self.write_expression(expr_id, OperatorPrecedence::Assignment);
                self.write(", ");
                self.current_stream = old_stream;

                if let Some(top_mut) = self.index_substitution_stack.last_mut() {
                    top_mut.map.insert(expr_id, scratch_var);
                }
                return;
            }
        }
        self.write_expression(expr_id, OperatorPrecedence::EXPRESSION);
    }

    // ========================================================================
    // Polyfills & Helpers
    // ========================================================================

    fn get_inverse_polyfill(&mut self, args: &[ExprId]) -> &'static str {
        let ty = self.ir.ty(self.ir.expr(args[0]).expr_type);
        if ty.is_matrix() && ty.rows == ty.columns {
            match ty.rows {
                2 => {
                    if !self.written_inverse2 {
                        self.written_inverse2 = true;
                        self.extra_functions.push_str(K_INVERSE_2X2);
                    }
                    return "mat2_inverse";
                }
                3 => {
                    if !self.written_inverse3 {
                        self.written_inverse3 = true;
                        self.extra_functions.push_str(K_INVERSE_3X3);
                    }
                    return "mat3_inverse";
                }
                4 => {
                    if !self.written_inverse4 {
                        self.written_inverse4 = true;
                        self.extra_functions.push_str(K_INVERSE_4X4);
                    }
                    return "mat4_inverse";
                }
                _ => {}
            }
        }
        "inverse"
    }

    fn write_matrix_comp_mult(&mut self) {
        if !self.written_matrix_comp_mult {
            self.written_matrix_comp_mult = true;
            self.extra_functions.push_str(K_MATRIX_COMP_MULT);
        }
    }

    fn write_outer_product(&mut self) {
        if !self.written_outer_product {
            self.written_outer_product = true;
            self.extra_functions.push_str(K_OUTER_PRODUCT);
        }
    }

    fn write_workgroup_uniform_load(&mut self) {
        if !self.written_workgroup_uniform_load {
            self.written_workgroup_uniform_load = true;
            self.extra_functions.push_str(K_WORKGROUP_UNIFORM_LOAD);
        }
    }

    fn assemble_matrix_from_matrix(&mut self, source_matrix_id: TypeId, columns: i32, rows: i32) {
        let src = self.ir.ty(source_matrix_id);
        let src_cols = src.columns;
        let src_rows = src.rows;
        let comp_name = self.type_name(src.component_type);

        let mut separator = "";
        for c in 0..columns {
            self.extra_functions
                .push_str(&format!("{}{}{}(", separator, comp_name, rows));
            separator = "), ";

            let swizzle_len = if c < src_cols {
                rows.min(src_rows)
            } else {
                0
            };

            let mut first_item = match swizzle_len {
                0 => true,
                1 => {
                    self.extra_functions.push_str(&format!("x0[{}].x", c));
                    false
                }
                2 => {
                    self.extra_functions.push_str(&format!("x0[{}].xy", c));
                    false
                }
                3 => {
                    self.extra_functions.push_str(&format!("x0[{}].xyz", c));
                    false
                }
                4 => {
                    self.extra_functions.push_str(&format!("x0[{}].xyzw", c));
                    false
                }
                _ => true,
            };

            for r in swizzle_len..rows {
                if !first_item {
                    self.extra_functions.push_str(", ");
                }
                self.extra_functions
                    .push_str(if r == c { "1.0" } else { "0.0" });
                first_item = false;
            }
        }
        self.extra_functions.push(')');
    }

    fn assemble_matrix_from_expressions(
        &mut self,
        ctor_type_id: TypeId,
        args: &[ExprId],
        columns: i32,
        rows: i32,
    ) {
        let comp_name = self.type_name(self.ir.ty(ctor_type_id).component_type);
        let mut arg_index: usize = 0;
        let mut arg_position: i32 = 0;
        const SWIZZLE: &[u8] = b"xyzw";

        let mut separator = "";
        for _c in 0..columns {
            self.extra_functions
                .push_str(&format!("{}{}{}(", separator, comp_name, rows));
            separator = "), ";

            let mut col_sep = "";
            let mut r = 0;
            while r < rows {
                self.extra_functions.push_str(col_sep);
                col_sep = ", ";

                if arg_index < args.len() {
                    let arg_type = self.ir.ty(self.ir.expr(args[arg_index]).expr_type);
                    match arg_type.type_kind {
                        TypeKind::Scalar => {
                            self.extra_functions.push_str(&format!("x{}", arg_index));
                            r += 1;
                            arg_position += 1;
                        }
                        TypeKind::Vector => {
                            self.extra_functions.push_str(&format!("x{}.", arg_index));
                            loop {
                                self.extra_functions
                                    .push(SWIZZLE[arg_position as usize] as char);
                                r += 1;
                                arg_position += 1;
                                if !(r < rows && arg_position < arg_type.columns) {
                                    break;
                                }
                            }
                        }
                        TypeKind::Matrix => {
                            self.extra_functions.push_str(&format!(
                                "x{}[{}].",
                                arg_index,
                                arg_position / arg_type.rows
                            ));
                            loop {
                                self.extra_functions
                                    .push(SWIZZLE[(arg_position as usize) % 4] as char);
                                r += 1;
                                arg_position += 1;
                                if !(r < rows && (arg_position % arg_type.rows) != 0) {
                                    break;
                                }
                            }
                        }
                        _ => {
                            self.extra_functions.push_str("<error>");
                            r += 1;
                        }
                    }

                    if arg_position >= arg_type.columns * arg_type.rows {
                        arg_index += 1;
                        arg_position = 0;
                    }
                } else {
                    self.extra_functions.push_str("<error>");
                    r += 1;
                }
            }
        }

        if arg_position != 0 || arg_index != args.len() {
            self.extra_functions.push_str(", <error>");
        }
        self.extra_functions.push(')');
    }

    fn get_matrix_construct_helper(&mut self, type_id: TypeId, args: &[ExprId]) -> String {
        let ty = self.ir.ty(type_id);
        let columns = ty.columns;
        let rows = ty.rows;
        let ty_name = self.type_name(type_id);

        let mut name = format!("{}_from", ty_name);
        let mut arg_type_names = Vec::with_capacity(args.len());
        for &arg in args {
            let at = self.type_name(self.ir.expr(arg).expr_type);
            name.push('_');
            name.push_str(&at);
            arg_type_names.push(at);
        }

        if !self.helpers.contains(&name) {
            self.helpers.insert(name.clone());
            self.extra_functions
                .push_str(&format!("{} {}(", ty_name, name));
            let mut arg_sep = "";
            for (idx, at) in arg_type_names.iter().enumerate() {
                self.extra_functions
                    .push_str(&format!("{}{} x{}", arg_sep, at, idx));
                arg_sep = ", ";
            }
            self.extra_functions
                .push_str(&format!(") {{\n    return {}(", ty_name));

            if args.len() == 1 && self.ir.ty(self.ir.expr(args[0]).expr_type).is_matrix() {
                self.assemble_matrix_from_matrix(
                    self.ir.expr(args[0]).expr_type,
                    columns,
                    rows,
                );
            } else {
                self.assemble_matrix_from_expressions(type_id, args, columns, rows);
            }
            self.extra_functions.push_str(");\n}\n");
        }
        name
    }

    fn matrix_construct_helper_is_needed(&self, type_id: TypeId, args: &[ExprId]) -> bool {
        let mat_rows = self.ir.ty(type_id).rows;
        let mut position = 0;
        for &arg in args {
            let arg_ty = self.ir.ty(self.ir.expr(arg).expr_type);
            if arg_ty.is_matrix() {
                return true;
            }
            position += arg_ty.columns;
            if position > mat_rows {
                return true;
            }
            if position == mat_rows {
                position = 0;
            }
        }
        false
    }

    fn get_vector_from_mat2x2_constructor_helper(&mut self, matrix_type_id: TypeId) -> String {
        let base_type = self.type_name(self.ir.ty(matrix_type_id).component_type);
        let name = format!("{}4_from_{}2x2", base_type, base_type);
        if !self.helpers.contains(&name) {
            self.helpers.insert(name.clone());
            self.extra_functions.push_str(&format!(
                "{0}4 {1}({0}2x2 x) {{return {0}4(x[0].xy, x[1].xy);}}",
                base_type, name
            ));
        }
        name
    }

    fn write_matrix_times_equal_helper(&mut self, left: TypeId, right: TypeId, result: TypeId) {
        let left_name = self.type_name(left);
        let right_name = self.type_name(right);
        let key = format!("Matrix *= {}:{}", left_name, right_name);
        if !self.helpers.contains(&key) {
            self.helpers.insert(key);
            let result_name = self.type_name(result);
            self.extra_functions.push_str(&format!(
                "thread {}& operator*=(thread {}& left, thread const {}& right) {{\n    left = left * right;\n    return left;\n}}\n",
                result_name, left_name, right_name
            ));
        }
    }

    fn write_matrix_equality_helpers(&mut self, left: TypeId, right: TypeId) {
        let left_name = self.type_name(left);
        let right_name = self.type_name(right);
        let key = format!("Matrix == {}:{}", left_name, right_name);
        if !self.helpers.contains(&key) {
            self.helpers.insert(key);
            self.extra_function_prototypes.push_str(&format!(
                "thread bool operator==(const {0} left, const {1} right);thread bool operator!=(const {0} left, const {1} right);",
                left_name, right_name
            ));
            self.extra_functions.push_str(&format!(
                "thread bool operator==(const {} left, const {} right) {{return ",
                left_name, right_name
            ));
            let cols = self.ir.ty(left).columns;
            let mut sep = "";
            for idx in 0..cols {
                self.extra_functions
                    .push_str(&format!("{}all(left[{}] == right[{}])", sep, idx, idx));
                sep = " && ";
            }
            self.extra_functions.push_str(&format!(
                ";}}thread bool operator!=(const {} left, const {} right) {{return !(left == right);}}",
                left_name, right_name
            ));
        }
    }

    fn write_matrix_division_helpers(&mut self, type_id: TypeId) {
        let ty_name = self.type_name(type_id);
        let key = format!("Matrix / {}", ty_name);
        if !self.helpers.contains(&key) {
            self.helpers.insert(key);
            self.extra_functions.push_str(&format!(
                "thread {0} operator/(const {0} left, const {0} right) {{\n    return {0}(",
                ty_name
            ));
            let cols = self.ir.ty(type_id).columns;
            let mut sep = "";
            for idx in 0..cols {
                self.extra_functions
                    .push_str(&format!("{}left[{}] / right[{}]", sep, idx, idx));
                sep = ", ";
            }
            self.extra_functions.push_str(&format!(
                ");\n}}\nthread {0}& operator/=(thread {0}& left, thread const {0}& right) {{\n    left = left / right;\n    return left;\n}}\n",
                ty_name
            ));
        }
    }

    fn write_array_equality_helpers(&mut self, type_id: TypeId) {
        let comp = self.ir.ty(type_id).component_type;
        self.write_equality_helpers(comp, comp);

        let key = String::from("ArrayEquality []");
        if !self.helpers.contains(&key) {
            self.helpers.insert(key);
            self.extra_function_prototypes
                .push_str(K_ARRAY_EQUALITY_PROTOTYPES);
            self.extra_functions.push_str(K_ARRAY_EQUALITY_FUNCTIONS);
        }
    }

    fn write_struct_equality_helpers(&mut self, type_id: TypeId) {
        let ty_name = self.type_name(type_id);
        let key = format!("StructEquality {}", ty_name);
        if !self.helpers.contains(&key) {
            self.helpers.insert(key);
            let field_types: Vec<TypeId> =
                self.ir.ty(type_id).fields.iter().map(|f| f.type_id).collect();
            for ft in field_types {
                self.write_equality_helpers(ft, ft);
            }

            self.extra_function_prototypes.push_str(&format!(
                "thread bool operator==(thread const {0}& left, thread const {0}& right);thread bool operator!=(thread const {0}& left, thread const {0}& right);",
                ty_name
            ));
            self.extra_functions.push_str(&format!(
                "thread bool operator==(thread const {0}& left, thread const {0}& right) {{return ",
                ty_name
            ));
            let mut sep = "";
            for field in &self.ir.ty(type_id).fields {
                if self.ir.ty(field.type_id).is_array() {
                    self.extra_functions.push_str(&format!(
                        "{0}(make_array_ref(left.{1}) == make_array_ref(right.{1}))",
                        sep, field.name
                    ));
                } else {
                    self.extra_functions.push_str(&format!(
                        "{0}all(left.{1} == right.{1})",
                        sep, field.name
                    ));
                }
                sep = " && ";
            }
            self.extra_functions.push_str(&format!(
                ";}}thread bool operator!=(thread const {0}& left, thread const {0}& right) {{return !(left == right);}}",
                ty_name
            ));
        }
    }

    fn write_equality_helpers(&mut self, left_type: TypeId, right_type: TypeId) {
        let l = self.ir.ty(left_type);
        let r = self.ir.ty(right_type);
        if l.is_array() && r.is_array() {
            self.write_array_equality_helpers(left_type);
        } else if l.is_struct() && r.is_struct() {
            self.write_struct_equality_helpers(left_type);
        } else if l.is_matrix() && r.is_matrix() {
            self.write_matrix_equality_helpers(left_type, right_type);
        }
    }

    fn splat_matrix_of_1(&mut self, type_id: TypeId) -> String {
        let mut s = self.type_name(type_id);
        s.push('(');
        let slots = self.ir.ty(type_id).slot_count;
        for i in 0..slots {
            if i > 0 {
                s.push_str(", ");
            }
            s.push_str("1.0");
        }
        s.push(')');
        s
    }

    fn write_number_as_matrix(&mut self, expr_id: ExprId, matrix_type_id: TypeId) {
        self.write("(");
        let splat = self.splat_matrix_of_1(matrix_type_id);
        self.write(&splat);
        self.write(" * ");
        self.write_expression(expr_id, OperatorPrecedence::Multiplicative);
        self.write(")");
    }

    // ========================================================================
    // Expressions
    // ========================================================================

    fn write_expression(&mut self, expr_id: ExprId, parent_precedence: OperatorPrecedence) {
        let expr = self.ir.expr(expr_id);
        match &expr.kind {
            ExprIr::Binary { op, left, right } => {
                self.write_binary_expression(expr.expr_type, *op, *left, *right, parent_precedence);
            }
            ExprIr::ConstructorArray { type_id, args }
            | ExprIr::ConstructorStruct { type_id, args } => {
                let args = args.clone();
                self.write_any_constructor(*type_id, &args, "{", "}");
            }
            ExprIr::ConstructorArrayCast { type_id, arg } => {
                self.write_constructor_array_cast(*type_id, *arg);
            }
            ExprIr::ConstructorCompound { type_id, args } => {
                let args = args.clone();
                self.write_constructor_compound(*type_id, &args, expr.pos);
            }
            ExprIr::ConstructorDiagonalMatrix { type_id, arg }
            | ExprIr::ConstructorSplat { type_id, arg }
            | ExprIr::ConstructorScalarCast { type_id, arg }
            | ExprIr::ConstructorCompoundCast { type_id, arg } => {
                let args = [*arg];
                self.write_any_constructor(*type_id, &args, "(", ")");
            }
            ExprIr::ConstructorMatrixResize { type_id, arg } => {
                self.write_constructor_matrix_resize(*type_id, *arg);
            }
            ExprIr::Empty => {
                self.write("false");
            }
            ExprIr::FieldAccess {
                base,
                field_index,
                owner_kind,
            } => {
                self.write_field_access(*base, *field_index, *owner_kind);
            }
            ExprIr::Literal { value } => {
                self.write_literal(expr.expr_type, *value);
            }
            ExprIr::FunctionCall {
                func,
                args,
                const_int_arg,
            } => {
                let args = args.clone();
                self.write_function_call(
                    expr.expr_type,
                    expr.pos,
                    *func,
                    &args,
                    *const_int_arg,
                );
            }
            ExprIr::Prefix { op, operand } => {
                self.write_prefix_expression(expr.expr_type, *op, *operand, parent_precedence);
            }
            ExprIr::Postfix { op, operand } => {
                self.write_postfix_expression(*op, *operand, parent_precedence);
            }
            ExprIr::Setting { name } => {
                let val = self.caps.evaluate_setting(name);
                self.write(if val { "true" } else { "false" });
            }
            ExprIr::Swizzle { base, components } => {
                let mask = swizzle_mask_string(components);
                self.write_expression(*base, OperatorPrecedence::Postfix);
                self.write(".");
                self.write(&mask);
            }
            ExprIr::VariableReference { var } => {
                self.write_variable_reference(*var, expr.pos);
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.write_ternary_expression(*test, *if_true, *if_false, parent_precedence);
            }
            ExprIr::Index { base, index } => {
                self.write_index_expression(*base, *index);
            }
        }
    }

    fn write_argument_list(&mut self, args: &[ExprId]) {
        self.write("(");
        let mut sep = "";
        for &arg in args {
            self.write(sep);
            sep = ", ";
            self.write_expression(arg, OperatorPrecedence::Sequence);
        }
        self.write(")");
    }

    fn write_simple_intrinsic(&mut self, func_id: FuncDeclId, args: &[ExprId]) {
        let name = self.ir.func(func_id).name.clone();
        self.write(&name);
        self.write_argument_list(args);
    }

    fn write_scalarized_intrinsic_call(&mut self, func_id: FuncDeclId, args: &[ExprId]) {
        let primary_type = self.ir.expr(args[0]).expr_type;
        let columns = self.ir.ty(primary_type).columns;
        let mangled = self.ir.func(func_id).mangled_name.clone();
        const SWIZZLE_CHARS: [&str; 4] = ["x", "y", "z", "w"];

        self.write_with_index_substitution(|this| {
            this.write_type(primary_type);
            this.write("(");
            for i in 0..columns {
                if i > 0 {
                    this.write(", ");
                }
                this.write(&mangled);
                this.write("(");
                for (j, &arg) in args.iter().enumerate() {
                    if j > 0 {
                        this.write(", ");
                    }
                    if this.ir.ty(this.ir.expr(arg).expr_type).is_scalar() {
                        this.write_expression(arg, OperatorPrecedence::Sequence);
                    } else {
                        this.write_index_inner_expression(arg);
                        this.write(".");
                        this.write(SWIZZLE_CHARS[i as usize]);
                    }
                }
                this.write(")");
            }
            this.write(")");
        });
    }

    fn write_texture_target(&mut self, arg_id: ExprId) {
        self.write_expression(arg_id, OperatorPrecedence::EXPRESSION);
        if self.ir.ty(self.ir.expr(arg_id).expr_type).type_kind == TypeKind::Sampler {
            self.write(".tex");
        }
    }

    fn resolve_const_int(&self, expr_id: ExprId, precomputed: Option<i64>) -> i64 {
        if let Some(v) = precomputed {
            return v;
        }
        if let ExprIr::Literal {
            value: LiteralValue::Int(v),
        } = self.ir.expr(expr_id).kind
        {
            return v;
        }
        0
    }

    fn write_intrinsic_call(
        &mut self,
        call_type: TypeId,
        pos: Position,
        func_id: FuncDeclId,
        args: &[ExprId],
        const_int_arg: Option<i64>,
        kind: IntrinsicKind,
    ) -> bool {
        if kind.is_subgroup() && !self.caps.subgroup_support {
            let fname = self.ir.func(func_id).name.clone();
            self.error(pos, format!("'{}' not supported", fname));
            return true;
        }
        match kind {
            IntrinsicKind::SubgroupAll => {
                self.write("simd_all");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupAny => {
                self.write("simd_any");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupBallot => {
                self.write("uint4(as_type<uint2>(static_cast<simd_vote::vote_t>(simd_ballot(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("))), 0u, 0u)");
                true
            }
            IntrinsicKind::SubgroupBroadcast => {
                let id = self.resolve_const_int(args[1], const_int_arg);
                self.write("simd_broadcast(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(&format!(", ushort({}))", id));
                true
            }
            IntrinsicKind::SubgroupBroadcastFirst => {
                self.write("simd_broadcast_first");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupShuffle => {
                self.write("simd_shuffle(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ushort(");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write("))");
                true
            }
            IntrinsicKind::SubgroupAdd => {
                self.write("simd_sum");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupMin => {
                self.write("simd_min");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupMax => {
                self.write("simd_max");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupInclusiveAdd => {
                self.write("simd_prefix_inclusive_sum");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::SubgroupExclusiveAdd => {
                self.write("simd_prefix_exclusive_sum");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::TextureRead => {
                self.write_texture_target(args[0]);
                self.write(".read(");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::TextureWrite => {
                self.write_expression(args[0], OperatorPrecedence::EXPRESSION);
                self.write(".write(");
                self.write_expression(args[2], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::TextureSize => {
                self.write("uint2(");
                self.write_texture_target(args[0]);
                self.write(".get_width(), ");
                self.write_texture_target(args[0]);
                self.write(".get_height())");
                true
            }
            IntrinsicKind::TextureWidth => {
                self.write_texture_target(args[0]);
                self.write(".get_width()");
                true
            }
            IntrinsicKind::TextureHeight => {
                self.write_texture_target(args[0]);
                self.write(".get_height()");
                true
            }
            IntrinsicKind::Mod => {
                let tmp_x = self.get_temp_variable(self.ir.expr(args[0]).expr_type);
                let tmp_y = self.get_temp_variable(self.ir.expr(args[1]).expr_type);
                self.write(&format!("({} = ", tmp_x));
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(&format!(", {} = ", tmp_y));
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(&format!(
                    ", {0} - {1} * floor({0} / {1}))",
                    tmp_x, tmp_y
                ));
                true
            }
            IntrinsicKind::Pow => {
                self.write("powr(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::Distance => {
                if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    self.write("abs(");
                    self.write_expression(args[0], OperatorPrecedence::Additive);
                    self.write(" - ");
                    self.write_expression(args[1], OperatorPrecedence::Additive);
                    self.write(")");
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::Dot => {
                if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    self.write("(");
                    self.write_expression(args[0], OperatorPrecedence::Multiplicative);
                    self.write(" * ");
                    self.write_expression(args[1], OperatorPrecedence::Multiplicative);
                    self.write(")");
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::Faceforward => {
                if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    self.write("((((");
                    self.write_expression(args[2], OperatorPrecedence::Sequence);
                    self.write(") * (");
                    self.write_expression(args[1], OperatorPrecedence::Sequence);
                    self.write(") < 0) ? 1 : -1) * (");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write("))");
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::Length => {
                self.write(if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    "abs("
                } else {
                    "length("
                });
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::Normalize => {
                self.write(if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    "sign("
                } else {
                    "normalize("
                });
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::PackUnorm2x16 => {
                self.write("pack_float_to_unorm2x16(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::UnpackUnorm2x16 => {
                self.write("unpack_unorm2x16_to_float(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::PackSnorm2x16 => {
                self.write("pack_float_to_snorm2x16(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::UnpackSnorm2x16 => {
                self.write("unpack_snorm2x16_to_float(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::PackUnorm4x8 => {
                self.write("pack_float_to_unorm4x8(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::UnpackUnorm4x8 => {
                self.write("unpack_unorm4x8_to_float(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::PackSnorm4x8 => {
                self.write("pack_float_to_snorm4x8(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::UnpackSnorm4x8 => {
                self.write("unpack_snorm4x8_to_float(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::PackHalf2x16 => {
                self.write("as_type<uint>(half2(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("))");
                true
            }
            IntrinsicKind::UnpackHalf2x16 => {
                self.write("float2(as_type<half2>(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("))");
                true
            }
            IntrinsicKind::FloatBitsToInt
            | IntrinsicKind::FloatBitsToUint
            | IntrinsicKind::IntBitsToFloat
            | IntrinsicKind::UintBitsToFloat => {
                let bitcast = self.get_bitcast_intrinsic(call_type);
                self.write(&bitcast);
                self.write("(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::Degrees => {
                self.write("((");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(") * 57.2957795)");
                true
            }
            IntrinsicKind::Radians => {
                self.write("((");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(") * 0.0174532925)");
                true
            }
            IntrinsicKind::DFdx => {
                self.write("dfdx");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::DFdy => {
                if !self.rt_flip_name.is_empty() {
                    let prefix = format!("({}.y * dfdy", self.rt_flip_name);
                    self.write(&prefix);
                } else {
                    self.write("(dfdy");
                }
                self.write_argument_list(args);
                self.write(")");
                true
            }
            IntrinsicKind::Inverse => {
                let polyfill = self.get_inverse_polyfill(args);
                self.write(polyfill);
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::Inversesqrt => {
                self.write("rsqrt");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::Atan => {
                self.write(if args.len() == 2 { "atan2" } else { "atan" });
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::Reflect => {
                if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    let tmp_i = self.get_temp_variable(self.ir.expr(args[0]).expr_type);
                    let tmp_n = self.get_temp_variable(self.ir.expr(args[1]).expr_type);
                    self.write(&format!("({} = ", tmp_i));
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write(&format!(", {} = ", tmp_n));
                    self.write_expression(args[1], OperatorPrecedence::Sequence);
                    self.write(&format!(
                        ", {0} - 2 * {1} * {0} * {1})",
                        tmp_i, tmp_n
                    ));
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::Refract => {
                if self.ir.ty(self.ir.expr(args[0]).expr_type).columns == 1 {
                    self.write("(refract(float2(");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write(", 0), float2(");
                    self.write_expression(args[1], OperatorPrecedence::Sequence);
                    self.write(", 0), ");
                    self.write_expression(args[2], OperatorPrecedence::Sequence);
                    self.write(").x)");
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::RoundEven => {
                self.write("rint");
                self.write_argument_list(args);
                true
            }
            IntrinsicKind::BitCount => {
                let arg0_ty = self.ir.ty(self.ir.expr(args[0]).expr_type);
                if !self.ir.ty(arg0_ty.component_type).is_signed() {
                    let ret_ty = self.type_name(call_type);
                    self.write(&ret_ty);
                }
                self.write("(popcount(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("))");
                true
            }
            IntrinsicKind::FindLSB => {
                let arg0_type_id = self.ir.expr(args[0]).expr_type;
                let sk_temp = self.get_temp_variable(arg0_type_id);
                let signed_type = self.type_name(call_type);
                let expr_type = self.type_name(arg0_type_id);
                let arg0_comp_signed = self
                    .ir
                    .ty(self.ir.ty(arg0_type_id).component_type)
                    .is_signed();

                self.write("(");
                self.write(&sk_temp);
                self.write(" = (");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("), select(");
                if !arg0_comp_signed {
                    self.write(&signed_type);
                }
                self.write("(ctz(");
                self.write(&sk_temp);
                self.write(")), ");
                self.write(&signed_type);
                self.write("(-1), ");
                self.write(&sk_temp);
                self.write(" == ");
                self.write(&expr_type);
                self.write("(0)))");
                true
            }
            IntrinsicKind::FindMSB => {
                let arg0_type_id = self.ir.expr(args[0]).expr_type;
                let sk_temp1 = self.get_temp_variable(arg0_type_id);
                let signed_type = self.type_name(call_type);
                let expr_type = self.type_name(arg0_type_id);
                // Matches C++ line 1327 (`arguments[0]->type().isSigned()`) and line 1344
                // (`!arguments[0]->type().componentType().isSigned()`) verbatim.
                let arg0_is_signed = self.ir.ty(arg0_type_id).is_signed();
                let arg0_comp_signed = self
                    .ir
                    .ty(self.ir.ty(arg0_type_id).component_type)
                    .is_signed();

                self.write("(");
                self.write(&sk_temp1);
                self.write(" = (");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write("), ");

                let sk_temp2 = if arg0_is_signed {
                    let t2 = self.get_temp_variable(arg0_type_id);
                    self.write(&t2);
                    self.write(" = (select(");
                    self.write(&sk_temp1);
                    self.write(", ~");
                    self.write(&sk_temp1);
                    self.write(", ");
                    self.write(&sk_temp1);
                    self.write(" < 0)), ");
                    t2
                } else {
                    sk_temp1
                };

                self.write("select(31 - ");
                if !arg0_comp_signed {
                    self.write(&signed_type);
                }
                self.write("(clz(");
                self.write(&sk_temp2);
                self.write(")), ");
                self.write(&signed_type);
                self.write("(-1), ");
                self.write(&sk_temp2);
                self.write(" == ");
                self.write(&expr_type);
                self.write("(0)))");
                true
            }
            IntrinsicKind::Sign => {
                let arg0_type_id = self.ir.expr(args[0]).expr_type;
                let comp_is_int = self
                    .ir
                    .ty(self.ir.ty(arg0_type_id).component_type)
                    .is_integer();
                if comp_is_int {
                    let sk_temp = self.get_temp_variable(arg0_type_id);
                    let expr_type = self.type_name(arg0_type_id);

                    self.write("(");
                    self.write(&sk_temp);
                    self.write(" = (");
                    self.write_expression(args[0], OperatorPrecedence::Sequence);
                    self.write("), ");

                    self.write("select(select(");
                    self.write(&expr_type);
                    self.write("(0), ");
                    self.write(&expr_type);
                    self.write("(-1), ");
                    self.write(&sk_temp);
                    self.write(" < 0), ");
                    self.write(&expr_type);
                    self.write("(1), ");
                    self.write(&sk_temp);
                    self.write(" > 0))");
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::MatrixCompMult => {
                self.write_matrix_comp_mult();
                self.write_simple_intrinsic(func_id, args);
                true
            }
            IntrinsicKind::OuterProduct => {
                self.write_outer_product();
                self.write_simple_intrinsic(func_id, args);
                true
            }
            IntrinsicKind::Mix => {
                let arg2_comp = self.ir.ty(self.ir.expr(args[2]).expr_type).component_type;
                if self.ir.ty(arg2_comp).is_boolean() {
                    self.write("select");
                    self.write_argument_list(args);
                } else {
                    self.write_simple_intrinsic(func_id, args);
                }
                true
            }
            IntrinsicKind::Equal
            | IntrinsicKind::GreaterThan
            | IntrinsicKind::GreaterThanEqual
            | IntrinsicKind::LessThan
            | IntrinsicKind::LessThanEqual
            | IntrinsicKind::NotEqual => {
                self.write("(");
                self.write_expression(args[0], OperatorPrecedence::Relational);
                self.write(match kind {
                    IntrinsicKind::Equal => " == ",
                    IntrinsicKind::NotEqual => " != ",
                    IntrinsicKind::LessThan => " < ",
                    IntrinsicKind::LessThanEqual => " <= ",
                    IntrinsicKind::GreaterThan => " > ",
                    IntrinsicKind::GreaterThanEqual => " >= ",
                    _ => unreachable!(),
                });
                self.write_expression(args[1], OperatorPrecedence::Relational);
                self.write(")");
                true
            }
            IntrinsicKind::StorageBarrier => {
                self.write("threadgroup_barrier(mem_flags::mem_device)");
                true
            }
            IntrinsicKind::WorkgroupBarrier => {
                self.write("threadgroup_barrier(mem_flags::mem_threadgroup)");
                true
            }
            IntrinsicKind::WorkgroupUniformLoad => {
                self.write_workgroup_uniform_load();
                self.write("workgroupUniformLoad(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                true
            }
            IntrinsicKind::AtomicAdd => {
                self.write("atomic_fetch_add_explicit(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(", memory_order_relaxed)");
                true
            }
            IntrinsicKind::AtomicLoad => {
                self.write("atomic_load_explicit(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", memory_order_relaxed)");
                true
            }
            IntrinsicKind::AtomicMax => {
                self.write("atomic_fetch_max_explicit(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(", memory_order_relaxed)");
                true
            }
            IntrinsicKind::AtomicMin => {
                self.write("atomic_fetch_min_explicit(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(", memory_order_relaxed)");
                true
            }
            IntrinsicKind::AtomicStore => {
                self.write("atomic_store_explicit(&");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(", ");
                self.write_expression(args[1], OperatorPrecedence::Sequence);
                self.write(", memory_order_relaxed)");
                true
            }
            IntrinsicKind::Min | IntrinsicKind::Max | IntrinsicKind::Clamp => {
                if self.caps.vector_clamp_min_max_support || !self.ir.ty(call_type).is_vector() {
                    self.write_simple_intrinsic(func_id, args);
                } else {
                    self.write_scalarized_intrinsic_call(func_id, args);
                }
                true
            }
            _ => false,
        }
    }

    fn write_function_call(
        &mut self,
        call_type: TypeId,
        pos: Position,
        func_id: FuncDeclId,
        args: &[ExprId],
        const_int_arg: Option<i64>,
    ) {
        let func = self.ir.func(func_id);
        if func.is_intrinsic()
            && self.write_intrinsic_call(
                call_type,
                pos,
                func_id,
                args,
                const_int_arg,
                func.intrinsic_kind,
            )
        {
            return;
        }

        let params: Vec<VarId> = self.ir.func(func_id).params.clone();
        let mut found_out_param = false;
        let mut scratch_var_name = vec![String::new(); args.len()];

        for i in 0..args.len() {
            if (self.ir.var(params[i]).modifier_flags & modifier_flag::OUT) != 0 {
                scratch_var_name[i] = self.get_temp_variable(self.ir.expr(args[i]).expr_type);
                found_out_param = true;
            }
        }

        let mangled = self.ir.func(func_id).mangled_name.clone();
        let return_is_void = self.ir.ty(self.ir.func(func_id).return_type).is_void();

        if found_out_param {
            self.write_with_index_substitution(|this| {
                this.write("((");

                let mut scratch_result_name = String::new();
                if !return_is_void {
                    scratch_result_name = this.get_temp_variable(call_type);
                    this.write(&scratch_result_name);
                    this.write(" = ");
                }

                this.write(&mangled);
                this.write("(");

                let mut sep = "";
                this.write_function_requirement_args(func_id, &mut sep);

                for i in 0..args.len() {
                    this.write(sep);
                    sep = ", ";
                    let p_flags = this.ir.var(params[i]).modifier_flags;
                    if (p_flags & modifier_flag::OUT) != 0 {
                        if (p_flags & modifier_flag::IN) != 0 {
                            this.write("(");
                            this.write(&scratch_var_name[i]);
                            this.write(" = ");
                            this.write_expression(args[i], OperatorPrecedence::Assignment);
                            this.write(")");
                        } else {
                            this.write(&scratch_var_name[i]);
                        }
                    } else {
                        this.write_expression(args[i], OperatorPrecedence::Sequence);
                    }
                }

                this.write("))");

                for i in 0..args.len() {
                    if !scratch_var_name[i].is_empty() {
                        this.write(", (");
                        this.write_expression(args[i], OperatorPrecedence::Assignment);
                        this.write(" = ");
                        this.write(&scratch_var_name[i]);
                        this.write(")");
                    }
                }

                if !scratch_result_name.is_empty() {
                    this.write(", ");
                    this.write(&scratch_result_name);
                }

                this.write(")");
            });
        } else {
            self.write(&mangled);
            self.write("(");
            let mut sep = "";
            self.write_function_requirement_args(func_id, &mut sep);
            for &arg in args {
                self.write(sep);
                sep = ", ";
                self.write_expression(arg, OperatorPrecedence::Sequence);
            }
            self.write(")");
        }
    }

    fn write_constructor_matrix_resize(&mut self, type_id: TypeId, arg: ExprId) {
        let args = [arg];
        let helper = self.get_matrix_construct_helper(type_id, &args);
        self.write(&helper);
        self.write("(");
        self.write_expression(arg, OperatorPrecedence::Sequence);
        self.write(")");
    }

    fn write_constructor_compound(&mut self, type_id: TypeId, args: &[ExprId], pos: Position) {
        let ty = self.ir.ty(type_id);
        if ty.is_vector() {
            self.write_constructor_compound_vector(type_id, args);
        } else if ty.is_matrix() {
            self.write_constructor_compound_matrix(type_id, args);
        } else {
            self.error(pos, "unsupported compound constructor");
        }
    }

    fn write_constructor_array_cast(&mut self, type_id: TypeId, arg: ExprId) {
        let in_type = self.ir.ty(self.ir.expr(arg).expr_type).component_type;
        let out_type = self.ir.ty(type_id).component_type;
        let in_type_name = self.type_name(in_type);
        let out_type_name = self.type_name(out_type);

        let name = format!("array_of_{}_from_{}", out_type_name, in_type_name);
        if !self.helpers.contains(&name) {
            self.helpers.insert(name.clone());
            self.extra_functions.push_str(&format!(
                "template <size_t N>array<{0}, N> {1}(thread const array<{2}, N>& x) {{array<{0}, N> result;for (int i = 0; i < N; ++i) {{result[i] = {0}(x[i]);}}return result;}}",
                out_type_name, name, in_type_name
            ));
        }

        self.write(&name);
        self.write("(");
        self.write_expression(arg, OperatorPrecedence::Sequence);
        self.write(")");
    }

    fn write_constructor_compound_vector(&mut self, type_id: TypeId, args: &[ExprId]) {
        if self.ir.ty(type_id).columns == 4 && args.len() == 1 {
            let arg_type = self.ir.expr(args[0]).expr_type;
            if self.ir.ty(arg_type).is_matrix() {
                let helper = self.get_vector_from_mat2x2_constructor_helper(arg_type);
                self.write(&helper);
                self.write("(");
                self.write_expression(args[0], OperatorPrecedence::Sequence);
                self.write(")");
                return;
            }
        }
        self.write_any_constructor(type_id, args, "(", ")");
    }

    fn write_constructor_compound_matrix(&mut self, type_id: TypeId, args: &[ExprId]) {
        if self.matrix_construct_helper_is_needed(type_id, args) {
            let helper = self.get_matrix_construct_helper(type_id, args);
            self.write(&helper);
            self.write("(");
            let mut sep = "";
            for &arg in args {
                self.write(sep);
                sep = ", ";
                self.write_expression(arg, OperatorPrecedence::Sequence);
            }
            self.write(")");
            return;
        }

        let mat_rows = self.ir.ty(type_id).rows;
        let col_type_name = self.column_type_name(type_id);

        self.write_type(type_id);
        self.write("(");
        let mut sep = "";
        let mut scalar_count = 0;
        for &arg in args {
            self.write(sep);
            sep = ", ";
            let arg_cols = self.ir.ty(self.ir.expr(arg).expr_type).columns;
            if arg_cols < mat_rows {
                if scalar_count == 0 {
                    self.write(&col_type_name);
                    self.write("(");
                }
                scalar_count += arg_cols;
            }
            self.write_expression(arg, OperatorPrecedence::Sequence);
            if scalar_count != 0 && scalar_count == mat_rows {
                self.write(")");
                scalar_count = 0;
            }
        }
        self.write(")");
    }

    fn write_any_constructor(
        &mut self,
        type_id: TypeId,
        args: &[ExprId],
        left_bracket: &str,
        right_bracket: &str,
    ) {
        self.write_type(type_id);
        self.write(left_bracket);
        let mut sep = "";
        for &arg in args {
            self.write(sep);
            sep = ", ";
            self.write_expression(arg, OperatorPrecedence::Sequence);
        }
        self.write(right_bracket);
    }

    fn write_frag_coord(&mut self) {
        if !self.rt_flip_name.is_empty() {
            let flip = self.rt_flip_name.clone();
            self.write("float4(_fragCoord.x, ");
            self.write(&flip);
            self.write(".x + ");
            self.write(&flip);
            self.write(".y * _fragCoord.y, 0.0, _fragCoord.w)");
        } else {
            self.write("float4(_fragCoord.x, _fragCoord.y, 0.0, _fragCoord.w)");
        }
    }

    fn write_variable_reference(&mut self, var_id: VarId, pos: Position) {
        let builtin = self.ir.var(var_id).layout.builtin;
        if is_subgroup_builtin(builtin) && !self.caps.subgroup_support {
            let name = self.ir.var(var_id).name.clone();
            self.error(pos, format!("'{}' not supported", name));
            return;
        }
        match builtin {
            SK_FRAGCOLOR_BUILTIN => self.write("_out.sk_FragColor"),
            SK_SAMPLEMASK_BUILTIN => self.write("_out.sk_SampleMask"),
            SK_SECONDARYFRAGCOLOR_BUILTIN => {
                if self.caps.dual_source_blending_support {
                    self.write("_out.sk_SecondaryFragColor");
                } else {
                    self.error(pos, "'sk_SecondaryFragColor' not supported");
                }
            }
            SK_FRAGCOORD_BUILTIN => self.write_frag_coord(),
            SK_SAMPLEMASKIN_BUILTIN => self.write("sk_SampleMaskIn"),
            SK_VERTEXID_BUILTIN => self.write("sk_VertexID"),
            SK_INSTANCEID_BUILTIN => self.write("sk_InstanceID"),
            SK_CLOCKWISE_BUILTIN => {
                if !self.rt_flip_name.is_empty() {
                    let s = format!("({}.y < 0 ? _frontFacing : !_frontFacing)", self.rt_flip_name);
                    self.write(&s);
                } else {
                    self.write("_frontFacing");
                }
            }
            SK_LASTFRAGCOLOR_BUILTIN => {
                if let Some(ref name) = self.caps.fb_fetch_color_name {
                    self.write(name);
                } else {
                    self.error(pos, "'sk_LastFragColor' not supported");
                }
            }
            _ => {
                let var = self.ir.var(var_id);
                if var.storage == VariableStorage::Global {
                    if is_input(self.ir, var_id) {
                        self.write("_in.");
                    } else if is_output(self.ir, var_id) {
                        self.write("_out.");
                    } else if is_uniforms(self.ir, var_id) {
                        self.write("_uniforms.");
                    } else if is_threadgroup(self.ir, var_id) {
                        self.write("_threadgroups.");
                    } else if is_in_globals(self.ir, var_id) {
                        self.write("_globals.");
                    }
                }
                let mangled = self.ir.var(var_id).mangled_name.clone();
                self.write_name(&mangled);
            }
        }
    }

    fn write_index_expression(&mut self, base: ExprId, index: ExprId) {
        if let ExprIr::Swizzle {
            base: swiz_base,
            components,
        } = &self.ir.expr(base).kind
        {
            if components.len() > 1 {
                let swiz_base = *swiz_base;
                let comps = components.clone();
                self.write_expression(swiz_base, OperatorPrecedence::Postfix);
                self.write(&format!("[uint{}(", comps.len()));
                for (i, comp) in comps.iter().enumerate() {
                    if i > 0 {
                        self.write(", ");
                    }
                    self.write(&comp.as_i8().to_string());
                }
                self.write(")[");
                self.write_index_inner_expression(index);
                self.write("]]");
                return;
            }
        }
        self.write_expression(base, OperatorPrecedence::Postfix);
        self.write("[");
        self.write_index_inner_expression(index);
        self.write("]");
    }

    fn write_field_access(
        &mut self,
        base: ExprId,
        field_index: usize,
        owner_kind: FieldAccessOwnerKind,
    ) {
        let base_type = self.ir.expr(base).expr_type;
        let field = &self.ir.ty(base_type).fields[field_index];
        let builtin = field.layout.builtin;
        let field_name = field.name.clone();

        if owner_kind == FieldAccessOwnerKind::Default {
            self.write_expression(base, OperatorPrecedence::Postfix);
            self.write(".");
        }
        match builtin {
            SK_POSITION_BUILTIN => self.write("_out.sk_Position"),
            SK_POINTSIZE_BUILTIN => self.write("_out.sk_PointSize"),
            _ => {
                if owner_kind == FieldAccessOwnerKind::AnonymousInterfaceBlock {
                    self.write("_globals.");
                    let ib_name = self
                        .interface_block_name_map
                        .get(&base_type)
                        .cloned()
                        .unwrap_or_default();
                    self.write(&ib_name);
                    self.write("->");
                }
                self.write_name(&field_name);
            }
        }
    }

    fn write_binary_expression_element(
        &mut self,
        expr_id: ExprId,
        op: OperatorKind,
        other_id: ExprId,
        precedence: OperatorPrecedence,
    ) {
        let expr_ty_id = self.ir.expr(expr_id).expr_type;
        let other_ty_id = self.ir.expr(other_id).expr_type;
        let expr_ty = self.ir.ty(expr_ty_id);
        let other_ty = self.ir.ty(other_ty_id);

        let need_matrix_splat_on_scalar = other_ty.is_matrix()
            && expr_ty.is_number()
            && op.is_valid_for_matrix_or_vector()
            && op.remove_assignment() != OperatorKind::Star;

        if need_matrix_splat_on_scalar {
            self.write_number_as_matrix(expr_id, other_ty_id);
        } else if op.is_equality() && expr_ty.is_array() {
            self.write("make_array_ref(");
            self.write_expression(expr_id, precedence);
            self.write(")");
        } else {
            self.write_expression(expr_id, precedence);
        }
    }

    fn write_binary_expression(
        &mut self,
        result_type: TypeId,
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        let left_type = self.ir.expr(left).expr_type;
        let right_type = self.ir.expr(right).expr_type;
        let precedence = op.binary_precedence();
        let mut need_parens = precedence >= parent_precedence;

        match op {
            OperatorKind::EqEq => {
                self.write_equality_helpers(left_type, right_type);
                if self.ir.ty(left_type).is_vector() {
                    self.write("all");
                    need_parens = true;
                }
            }
            OperatorKind::Neq => {
                self.write_equality_helpers(left_type, right_type);
                if self.ir.ty(left_type).is_vector() {
                    self.write("any");
                    need_parens = true;
                }
            }
            _ => {}
        }

        let l_is_mat = self.ir.ty(left_type).is_matrix();
        let r_is_mat = self.ir.ty(right_type).is_matrix();
        let l_is_scalar = self.ir.ty(left_type).is_scalar();
        let r_is_scalar = self.ir.ty(right_type).is_scalar();

        if l_is_mat && r_is_mat && op == OperatorKind::StarEq {
            self.write_matrix_times_equal_helper(left_type, right_type, result_type);
        }
        if op.remove_assignment() == OperatorKind::Slash
            && ((l_is_mat && r_is_mat) || (l_is_scalar && r_is_mat) || (l_is_mat && r_is_scalar))
        {
            self.write_matrix_division_helpers(if l_is_mat { left_type } else { right_type });
        }

        if need_parens {
            self.write("(");
        }

        let left_is_swizzle = matches!(self.ir.expr(left).kind, ExprIr::Swizzle { .. });
        if op.is_compound_assignment() && left_is_swizzle {
            self.write_with_index_substitution(|this| {
                this.write_expression(left, precedence);
                this.write(" = ");
                this.write_expression(left, OperatorPrecedence::Assignment);
                this.write(operator_name(op.remove_assignment()));

                if let Some(top) = this.index_substitution_stack.last_mut() {
                    top.create_substitutes = false;
                }

                this.write_binary_expression_element(
                    right,
                    op,
                    left,
                    op.remove_assignment().binary_precedence(),
                );
            });
        } else {
            self.write_binary_expression_element(left, op, right, precedence);
            self.write(operator_name(op));
            self.write_binary_expression_element(right, op, left, precedence);
        }

        if need_parens {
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
        expr_type: TypeId,
        op: OperatorKind,
        operand: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        let operand_type = self.ir.expr(operand).expr_type;
        match op {
            OperatorKind::Plus => {
                self.write_expression(operand, OperatorPrecedence::Prefix);
                return;
            }
            OperatorKind::Minus => {
                if self.ir.ty(operand_type).is_matrix() {
                    let hp = self.ir.ty(self.ir.ty(expr_type).component_type).high_precision;
                    self.write(if hp { "(-1.0 * " } else { "(-1.0h * " });
                    self.write_expression(operand, OperatorPrecedence::Multiplicative);
                    self.write(")");
                    return;
                }
            }
            OperatorKind::PlusPlus | OperatorKind::MinusMinus => {
                if self.ir.ty(operand_type).is_matrix() {
                    self.write("(");
                    self.write_expression(operand, OperatorPrecedence::Assignment);
                    self.write(if op == OperatorKind::PlusPlus {
                        " += "
                    } else {
                        " -= "
                    });
                    let splat = self.splat_matrix_of_1(operand_type);
                    self.write(&splat);
                    self.write(")");
                    return;
                }
            }
            _ => {}
        }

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
        let operand_type = self.ir.expr(operand).expr_type;
        if matches!(op, OperatorKind::PlusPlus | OperatorKind::MinusMinus)
            && self.ir.ty(operand_type).is_matrix()
        {
            let temp_matrix = self.get_temp_variable(operand_type);
            self.write("((");
            self.write(&temp_matrix);
            self.write(" = ");
            self.write_expression(operand, OperatorPrecedence::Assignment);
            self.write("), (");
            self.write_expression(operand, OperatorPrecedence::Assignment);
            self.write(if op == OperatorKind::PlusPlus {
                " += "
            } else {
                " -= "
            });
            let splat = self.splat_matrix_of_1(operand_type);
            self.write(&splat);
            self.write("), ");
            self.write(&temp_matrix);
            self.write(")");
            return;
        }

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
        let ty = self.ir.ty(type_id);
        match value {
            LiteralValue::Float(f) => {
                let s = to_string_f32(f);
                self.write(&s);
                if !ty.high_precision {
                    self.write("h");
                }
            }
            LiteralValue::Int(i) => match ty.builtin_tag {
                BuiltinTypeTag::UInt => {
                    let s = (i & 0xffff_ffff_i64).to_string();
                    self.write(&s);
                    self.write("u");
                }
                BuiltinTypeTag::UShort => {
                    let s = (i & 0xffff_i64).to_string();
                    self.write(&s);
                    self.write("u");
                }
                _ => {
                    let s = i.to_string();
                    self.write(&s);
                }
            },
            LiteralValue::Bool(b) => {
                self.write(if b { "true" } else { "false" });
            }
        }
    }

    // ========================================================================
    // Requirements Analysis
    // ========================================================================

    fn requirements_for_expr(&mut self, expr_id: ExprId, out: &mut Requirements) {
        let expr = self.ir.expr(expr_id);
        match &expr.kind {
            ExprIr::FunctionCall { func, args, .. } => {
                *out |= self.requirements_for_func(*func);
                let args = args.clone();
                for arg in args {
                    self.requirements_for_expr(arg, out);
                }
            }
            ExprIr::FieldAccess {
                base, owner_kind, ..
            } => {
                if *owner_kind == FieldAccessOwnerKind::AnonymousInterfaceBlock {
                    *out |= K_GLOBALS_REQUIREMENT;
                    return;
                }
                self.requirements_for_expr(*base, out);
            }
            ExprIr::VariableReference { var } => {
                let v = self.ir.var(*var);
                match v.layout.builtin {
                    SK_FRAGCOORD_BUILTIN => {
                        *out |= K_GLOBALS_REQUIREMENT | K_FRAG_COORD_REQUIREMENT;
                    }
                    SK_SAMPLEMASKIN_BUILTIN => {
                        *out |= K_SAMPLE_MASK_IN_REQUIREMENT;
                    }
                    SK_SAMPLEMASK_BUILTIN => {
                        *out |= K_OUTPUTS_REQUIREMENT;
                    }
                    SK_VERTEXID_BUILTIN => {
                        *out |= K_VERTEX_ID_REQUIREMENT;
                    }
                    SK_INSTANCEID_BUILTIN => {
                        *out |= K_INSTANCE_ID_REQUIREMENT;
                    }
                    _ if v.storage == VariableStorage::Global => {
                        if is_input(self.ir, *var) {
                            *out |= K_INPUTS_REQUIREMENT;
                        } else if is_output(self.ir, *var) {
                            *out |= K_OUTPUTS_REQUIREMENT;
                        } else if is_uniforms(self.ir, *var) {
                            *out |= K_UNIFORMS_REQUIREMENT;
                        } else if is_threadgroup(self.ir, *var) {
                            *out |= K_THREADGROUPS_REQUIREMENT;
                        } else if is_in_globals(self.ir, *var) {
                            *out |= K_GLOBALS_REQUIREMENT;
                        }
                    }
                    _ => {}
                }
            }
            ExprIr::Binary { left, right, .. } => {
                self.requirements_for_expr(*left, out);
                self.requirements_for_expr(*right, out);
            }
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorStruct { args, .. }
            | ExprIr::ConstructorCompound { args, .. } => {
                let args = args.clone();
                for arg in args {
                    self.requirements_for_expr(arg, out);
                }
            }
            ExprIr::ConstructorArrayCast { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorCompoundCast { arg, .. } => {
                self.requirements_for_expr(*arg, out);
            }
            ExprIr::Index { base, index } => {
                self.requirements_for_expr(*base, out);
                self.requirements_for_expr(*index, out);
            }
            ExprIr::Prefix { operand, .. } | ExprIr::Postfix { operand, .. } => {
                self.requirements_for_expr(*operand, out);
            }
            ExprIr::Swizzle { base, .. } => {
                self.requirements_for_expr(*base, out);
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.requirements_for_expr(*test, out);
                self.requirements_for_expr(*if_true, out);
                self.requirements_for_expr(*if_false, out);
            }
            ExprIr::Empty | ExprIr::Literal { .. } | ExprIr::Setting { .. } => {}
        }
    }

    fn requirements_for_stmt(&mut self, stmt_id: StmtId, out: &mut Requirements) {
        match &self.ir.stmt(stmt_id).kind {
            StmtIr::Block { children, .. } => {
                let children = children.clone();
                for c in children {
                    self.requirements_for_stmt(c, out);
                }
            }
            StmtIr::Do { stmt, test } => {
                self.requirements_for_stmt(*stmt, out);
                self.requirements_for_expr(*test, out);
            }
            StmtIr::Expression { expr, .. } => {
                self.requirements_for_expr(*expr, out);
            }
            StmtIr::For {
                init,
                test,
                next,
                body,
            } => {
                if let Some(i) = init {
                    self.requirements_for_stmt(*i, out);
                }
                if let Some(t) = test {
                    self.requirements_for_expr(*t, out);
                }
                if let Some(n) = next {
                    self.requirements_for_expr(*n, out);
                }
                self.requirements_for_stmt(*body, out);
            }
            StmtIr::If {
                test,
                if_true,
                if_false,
            } => {
                self.requirements_for_expr(*test, out);
                self.requirements_for_stmt(*if_true, out);
                if let Some(f) = if_false {
                    self.requirements_for_stmt(*f, out);
                }
            }
            StmtIr::Return { expr } => {
                if let Some(e) = expr {
                    self.requirements_for_expr(*e, out);
                }
            }
            StmtIr::Switch { value, cases } => {
                self.requirements_for_expr(*value, out);
                let case_stmts: Vec<StmtId> = cases.iter().map(|c| c.stmt).collect();
                for s in case_stmts {
                    self.requirements_for_stmt(s, out);
                }
            }
            StmtIr::VarDeclaration { value, .. } => {
                if let Some(v) = value {
                    self.requirements_for_expr(*v, out);
                }
            }
            StmtIr::Break | StmtIr::Continue | StmtIr::Discard | StmtIr::Nop => {}
        }
    }

    fn requirements_for_func(&mut self, func_id: FuncDeclId) -> Requirements {
        if let Some(&found) = self.requirements_cache.get(&func_id) {
            return found;
        }
        self.requirements_cache.insert(func_id, K_NO_REQUIREMENTS);
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::Function { decl, body } = self.ir.element(elem_id) {
                if *decl == func_id {
                    let mut reqs = K_NO_REQUIREMENTS;
                    self.requirements_for_stmt(*body, &mut reqs);
                    self.requirements_cache.insert(func_id, reqs);
                    return reqs;
                }
            }
        }
        K_NO_REQUIREMENTS
    }

    // ========================================================================
    // Functions & Declarations
    // ========================================================================

    fn write_function_requirement_args(&mut self, func_id: FuncDeclId, sep: &mut &'static str) {
        let reqs = self.requirements_for_func(func_id);
        if (reqs & K_INPUTS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_in");
            *sep = ", ";
        }
        if (reqs & K_OUTPUTS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_out");
            *sep = ", ";
        }
        if (reqs & K_UNIFORMS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_uniforms");
            *sep = ", ";
        }
        if (reqs & K_GLOBALS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_globals");
            *sep = ", ";
        }
        if (reqs & K_FRAG_COORD_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_fragCoord");
            *sep = ", ";
        }
        if (reqs & K_SAMPLE_MASK_IN_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("sk_SampleMaskIn");
            *sep = ", ";
        }
        if (reqs & K_VERTEX_ID_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("sk_VertexID");
            *sep = ", ";
        }
        if (reqs & K_INSTANCE_ID_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("sk_InstanceID");
            *sep = ", ";
        }
        if (reqs & K_THREADGROUPS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("_threadgroups");
            *sep = ", ";
        }
    }

    fn write_function_requirement_params(&mut self, func_id: FuncDeclId, sep: &mut &'static str) {
        let reqs = self.requirements_for_func(func_id);
        if (reqs & K_INPUTS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("Inputs _in");
            *sep = ", ";
        }
        if (reqs & K_OUTPUTS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("thread Outputs& _out");
            *sep = ", ";
        }
        if (reqs & K_UNIFORMS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("Uniforms _uniforms");
            *sep = ", ";
        }
        if (reqs & K_GLOBALS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("thread Globals& _globals");
            *sep = ", ";
        }
        if (reqs & K_FRAG_COORD_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("float4 _fragCoord");
            *sep = ", ";
        }
        if (reqs & K_SAMPLE_MASK_IN_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("uint sk_SampleMaskIn");
            *sep = ", ";
        }
        if (reqs & K_VERTEX_ID_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("uint sk_VertexID");
            *sep = ", ";
        }
        if (reqs & K_INSTANCE_ID_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("uint sk_InstanceID");
            *sep = ", ";
        }
        if (reqs & K_THREADGROUPS_REQUIREMENT) != 0 {
            self.write(sep);
            self.write("threadgroup Threadgroups& _threadgroups");
            *sep = ", ";
        }
    }

    fn write_function_declaration(&mut self, func_id: FuncDeclId) -> bool {
        self.rt_flip_name = if self.settings.rt_flip_uniform != RTFLIP_NONE {
            format!("_globals._anonInterface0->{}", SKSL_RTFLIP_NAME)
        } else {
            String::new()
        };

        let mut sep = "";
        let is_main = self.ir.func(func_id).is_main;
        if is_main {
            if self.kind.is_fragment() {
                self.write("fragment Outputs fragmentMain(");
            } else if self.kind.is_vertex() {
                self.write("vertex Outputs vertexMain(");
            } else if self.kind.is_compute() {
                self.write("kernel void computeMain(");
            } else {
                self.error(Position::INVALID, "unsupported kind of program");
                return false;
            }
            if !self.kind.is_compute() {
                self.write("Inputs _in [[stage_in]]");
                sep = ", ";
            }
            if self.uniform_buffer != -1 {
                self.write(sep);
                let s = format!("constant Uniforms& _uniforms [[buffer({})]]", self.uniform_buffer);
                self.write(&s);
                sep = ", ";
            }

            let elems: Vec<ElementId> = self.ir.all_elements().collect();
            for elem_id in elems {
                match self.ir.element(elem_id) {
                    ProgramElementIr::GlobalVar { decl, pos } => {
                        let decl_pos = *pos;
                        let var_id = match self.ir.stmt(*decl).kind {
                            StmtIr::VarDeclaration { var, .. } => var,
                            _ => continue,
                        };
                        let var = self.ir.var(var_id);
                        let var_type_id = var.type_id;
                        let var_kind = self.ir.ty(var_type_id).type_kind;
                        if var_kind == TypeKind::Sampler || var_kind == TypeKind::Texture {
                            if self.ir.ty(var_type_id).dimensions != SpvDim::Dim2D {
                                self.error(decl_pos, "Unsupported texture dimensions");
                                return false;
                            }
                            let binding = self.get_uniform_binding(&var.layout);
                            let mangled = var.mangled_name.clone();
                            self.write(sep);
                            sep = ", ";
                            if var_kind == TypeKind::Sampler {
                                let tex_ty = self.ir.ty(var_type_id).texture_type;
                                self.write_type(tex_ty);
                                self.write(" ");
                                self.write_name(&mangled);
                                self.write(K_TEXTURE_SUFFIX);
                                self.write(" [[texture(");
                                self.write(&binding.to_string());
                                self.write(")]], sampler ");
                                self.write_name(&mangled);
                                self.write(K_SAMPLER_SUFFIX);
                                self.write(" [[sampler(");
                                self.write(&binding.to_string());
                                self.write(")]]");
                            } else {
                                self.write_type(var_type_id);
                                self.write(" ");
                                self.write_name(&mangled);
                                self.write(" [[texture(");
                                self.write(&binding.to_string());
                                self.write(")]]");
                            }
                        } else if self.kind.is_compute() {
                            let attr = match var.layout.builtin {
                                SK_NUMWORKGROUPS_BUILTIN => " [[threadgroups_per_grid]]",
                                SK_WORKGROUPID_BUILTIN => " [[threadgroup_position_in_grid]]",
                                SK_LOCALINVOCATIONID_BUILTIN => {
                                    " [[thread_position_in_threadgroup]]"
                                }
                                SK_GLOBALINVOCATIONID_BUILTIN => " [[thread_position_in_grid]]",
                                SK_LOCALINVOCATIONINDEX_BUILTIN => {
                                    " [[thread_index_in_threadgroup]]"
                                }
                                SK_SUBGROUPSIZE_BUILTIN => " [[threads_per_simdgroup]]",
                                SK_SUBGROUPID_BUILTIN => " [[simdgroup_index_in_threadgroup]]",
                                SK_SUBGROUPINVOCATIONID_BUILTIN => {
                                    " [[thread_index_in_simdgroup]]"
                                }
                                _ => "",
                            };
                            if !attr.is_empty() {
                                let vname = var.name.clone();
                                self.write(sep);
                                self.write_type(var_type_id);
                                self.write(" ");
                                self.write(&vname);
                                self.write(attr);
                                sep = ", ";
                            }
                        }
                    }
                    ProgramElementIr::InterfaceBlock { var, type_name, .. } => {
                        if type_name == "sk_PerVertex" {
                            continue;
                        }
                        let var_id = *var;
                        let var_ty = self.ir.var(var_id).type_id;
                        let binding = self.get_uniform_binding(&self.ir.var(var_id).layout);
                        let ib_name = self
                            .interface_block_name_map
                            .get(&var_ty)
                            .cloned()
                            .unwrap_or_default();
                        self.write(sep);
                        if is_readonly(self.ir, var_id) {
                            self.write("const ");
                        }
                        self.write(if is_buffer(self.ir, var_id) {
                            "device "
                        } else {
                            "constant "
                        });
                        self.write_type(var_ty);
                        self.write("& ");
                        self.write(&ib_name);
                        self.write(" [[buffer(");
                        self.write(&binding.to_string());
                        self.write(")]]");
                        sep = ", ";
                    }
                    _ => {}
                }
            }

            if self.kind.is_fragment() {
                if self.settings.rt_flip_uniform != RTFLIP_NONE
                    && self.interface_block_name_map.is_empty()
                {
                    self.write(sep);
                    self.write("constant sksl_synthetic_uniforms& _anonInterface0 [[buffer(1)]]");
                    self.rt_flip_name = format!("_anonInterface0.{}", SKSL_RTFLIP_NAME);
                    sep = ", ";
                }
                self.write(sep);
                self.write("bool _frontFacing [[front_facing]], float4 _fragCoord [[position]]");
                if (self.requirements_for_func(func_id) & K_SAMPLE_MASK_IN_REQUIREMENT) != 0 {
                    self.write(", uint sk_SampleMaskIn [[sample_mask]]");
                }
                if self.settings.use_last_frag_color {
                    if let Some(ref fb_name) = self.caps.fb_fetch_color_name {
                        let s = format!(", half4 {} [[color(0)]]\n", fb_name);
                        self.write(&s);
                    }
                }
                sep = ", ";
            } else if self.kind.is_vertex() {
                self.write(sep);
                self.write("uint sk_VertexID [[vertex_id]], uint sk_InstanceID [[instance_id]]");
                sep = ", ";
            }
        } else {
            let ret_type = self.ir.func(func_id).return_type;
            let mangled = self.ir.func(func_id).mangled_name.clone();
            self.write_type(ret_type);
            self.write(" ");
            self.write_name(&mangled);
            self.write("(");
            self.write_function_requirement_params(func_id, &mut sep);
        }

        let params = self.ir.func(func_id).params.clone();
        let main_coords_param = self.ir.func(func_id).main_coords_param;
        for param_id in params {
            if is_main && main_coords_param == Some(param_id) {
                continue;
            }
            let p = self.ir.var(param_id);
            let p_flags = p.modifier_flags;
            let p_type = p.type_id;
            let p_mangled = p.mangled_name.clone();
            self.write(sep);
            sep = ", ";
            self.write_modifiers(p_flags);
            self.write_type(p_type);
            if pass_by_reference(self.ir, p_type, p_flags) {
                self.write("&");
            }
            self.write(" ");
            self.write_name(&p_mangled);
        }
        self.write(")");
        true
    }

    fn write_function_prototype(&mut self, func_id: FuncDeclId) {
        self.write_function_declaration(func_id);
        self.write_line(";");
    }

    fn write_compute_main_inputs(&mut self) {
        self.write("Inputs _in = { ");
        let mut sep = "";
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    if is_input(self.ir, var) {
                        self.write(sep);
                        sep = ", ";
                        let mangled = self.ir.var(var).mangled_name.clone();
                        self.write_name(&mangled);
                    }
                }
            }
        }
        self.write_line(" };");
    }

    fn write_function(&mut self, func_id: FuncDeclId, body_stmt_id: StmtId) {
        if !self.write_function_declaration(func_id) {
            return;
        }
        let prev_func = self.current_function;
        self.current_function = Some(func_id);

        self.write_line(" {");

        let is_main = self.ir.func(func_id).is_main;
        if is_main {
            self.indentation += 1;
            self.write_global_init();
            if self.kind.is_compute() {
                self.write_threadgroup_init();
                self.write_compute_main_inputs();
            } else {
                self.write_line("Outputs _out;");
                self.write_line("(void)_out;");
            }
            self.indentation -= 1;
        }

        self.function_header.clear();
        let buf_stream = self.alloc_stream();
        let old_stream = self.current_stream;
        self.current_stream = buf_stream;
        self.indentation += 1;

        let children = match &self.ir.stmt(body_stmt_id).kind {
            StmtIr::Block { children, .. } => children.clone(),
            _ => Vec::new(),
        };
        for stmt_id in children {
            if !self.ir.stmt(stmt_id).is_empty {
                self.write_statement(stmt_id);
                self.finish_line();
            }
        }
        if is_main && !is_block_ending_with_return(self.ir, body_stmt_id) {
            self.write_return_statement_from_main();
            self.finish_line();
        }
        self.indentation -= 1;
        self.write_line("}");

        self.current_stream = old_stream;
        let header = std::mem::take(&mut self.function_header);
        let buf = std::mem::take(&mut self.streams[buf_stream]);
        self.write(&header);
        self.write(&buf);

        self.current_function = prev_func;
    }

    // ========================================================================
    // Structs, Fields, Interface Blocks, Uniforms, Inputs, Outputs, Globals
    // ========================================================================

    fn write_fields(&mut self, type_id: TypeId) {
        let memory_layout = MemoryLayout::new(MemoryLayoutStandard::Metal);
        let parent_pos = self.ir.ty(type_id).pos;
        let fields = self.ir.ty(type_id).fields.clone();
        let mut current_offset: i32 = 0;

        for field in fields {
            let field_offset = field.layout.offset;
            let field_type = field.type_id;
            if !memory_layout.is_supported(self.ir, field_type) {
                let fname = self.ir.ty(field_type).name.clone();
                self.error(
                    parent_pos,
                    format!("type '{}' is not permitted here", fname),
                );
                return;
            }
            if field_offset != -1 {
                if current_offset > field_offset {
                    self.error(
                        field.pos,
                        format!(
                            "offset of field '{}' must be at least {}",
                            field.name, current_offset
                        ),
                    );
                    return;
                } else if current_offset < field_offset {
                    self.write("char pad");
                    let pad_idx = self.padding_count;
                    self.padding_count += 1;
                    self.write(&pad_idx.to_string());
                    self.write("[");
                    self.write(&(field_offset - current_offset).to_string());
                    self.write_line("];");
                    current_offset = field_offset;
                }
                let alignment = memory_layout.alignment(self.ir, field_type) as i32;
                if field_offset % alignment != 0 {
                    self.error(
                        field.pos,
                        format!(
                            "offset of field '{}' must be a multiple of {}",
                            field.name, alignment
                        ),
                    );
                    return;
                }
            }
            if self.ir.ty(field_type).is_unsized_array() {
                let comp = self.ir.ty(field_type).component_type;
                self.write_modifiers(field.modifier_flags);
                self.write_type(comp);
                self.write(" ");
                self.write_name(&field.name);
                self.write("[1]");
            } else {
                let field_size = memory_layout.size(self.ir, field_type);
                if field_size > (i32::MAX - current_offset) as usize {
                    self.error(parent_pos, "field offset overflow");
                    return;
                }
                current_offset += field_size as i32;
                self.write_modifiers(field.modifier_flags);
                self.write_type(field_type);
                self.write(" ");
                self.write_name(&field.name);
            }
            self.write_line(";");
        }
    }

    fn write_struct_definition(&mut self, type_id: TypeId) {
        let disp = self.ir.ty(type_id).display_name.clone();
        self.write_line(&format!("struct {} {{", disp));
        self.indentation += 1;
        self.write_fields(type_id);
        self.indentation -= 1;
        self.write_line("};");
    }

    fn write_interface_block(
        &mut self,
        var_id: VarId,
        type_name: &str,
        struct_type: TypeId,
        instance_name: &str,
        array_size: i32,
    ) {
        if type_name == "sk_PerVertex" {
            return;
        }
        let var = self.ir.var(var_id);
        let var_type = var.type_id;
        let var_flags = var.modifier_flags;
        self.write_modifiers(var_flags);
        self.write("struct ");
        self.write_type(struct_type);
        self.write_line(" {");
        self.indentation += 1;
        self.write_fields(struct_type);
        if self.settings.rt_flip_uniform != RTFLIP_NONE {
            self.write_line(&format!("float2 {};", SKSL_RTFLIP_NAME));
        }
        self.indentation -= 1;
        self.write("}");
        if !instance_name.is_empty() {
            self.write(" ");
            self.write(instance_name);
            if array_size > 0 {
                self.write("[");
                self.write(&array_size.to_string());
                self.write("]");
            }
            self.interface_block_name_map
                .insert(var_type, instance_name.to_owned());
        } else {
            let anon = format!("_anonInterface{}", self.anon_interface_count);
            self.anon_interface_count += 1;
            self.interface_block_name_map.insert(var_type, anon);
        }
        self.write_line(";");
    }

    fn write_header(&mut self) {
        self.write_line("#include <metal_stdlib>");
        self.write_line("#include <simd/simd.h>");
        self.write_line("#ifdef __clang__");
        self.write_line("#pragma clang diagnostic ignored \"-Wall\"");
        self.write_line("#endif");
        self.write_line("using namespace metal;");
    }

    fn write_sampler2d_polyfill(&mut self) {
        let mut has_sampler = false;
        for elem_id in self.ir.all_elements() {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { base_type, .. } = self.ir.stmt(*decl).kind {
                    if self.ir.ty(base_type).type_kind == TypeKind::Sampler {
                        has_sampler = true;
                        break;
                    }
                }
            }
        }
        if !has_sampler {
            return;
        }
        let bias = if self.settings.sharpen_textures {
            "-0.475"
        } else {
            "0"
        };
        let polyfill = format!(
            concat!(
                "struct sampler2D {{",
                "texture2d<half> tex;",
                "sampler smp;",
                "}};",
                "half4 sample(sampler2D i, float2 p, float b={0}) {{ return i.tex.sample(i.smp, p, bias(b)); }}",
                "half4 sample(sampler2D i, float3 p, float b={0}) {{ return i.tex.sample(i.smp, p.xy / p.z, bias(b)); }}",
                "half4 sampleLod(sampler2D i, float2 p, float lod) {{ return i.tex.sample(i.smp, p, level(lod)); }}",
                "half4 sampleLod(sampler2D i, float3 p, float lod) {{",
                "return i.tex.sample(i.smp, p.xy / p.z, level(lod));",
                "}}",
                "half4 sampleGrad(sampler2D i, float2 p, float2 dPdx, float2 dPdy) {{",
                "return i.tex.sample(i.smp, p, gradient2d(dPdx, dPdy));",
                "}}",
            ),
            bias
        );
        self.write(&polyfill);
    }

    fn write_constant_variables(&mut self) {
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                let decl_id = *decl;
                if let StmtIr::VarDeclaration {
                    var,
                    base_type,
                    value,
                    ..
                } = self.ir.stmt(decl_id).kind
                {
                    let base_kind = self.ir.ty(base_type).type_kind;
                    if base_kind == TypeKind::Sampler || base_kind == TypeKind::Texture {
                        continue;
                    }
                    let v = self.ir.var(var);
                    if (v.modifier_flags & !modifier_flag::CONST) == 0
                        && v.layout.builtin == BUILTIN_NONE
                        && !is_in_globals(self.ir, var)
                    {
                        self.write("constant ");
                        self.write_var_declaration(var, value);
                        self.finish_line();
                    }
                }
            }
        }
    }

    fn write_struct_definitions(&mut self) {
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::StructDefinition { type_id } = self.ir.element(elem_id) {
                self.write_struct_definition(*type_id);
            }
        }
    }

    fn write_uniform_struct(&mut self) {
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, pos } = self.ir.element(elem_id) {
                let decl_pos = *pos;
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    let v = self.ir.var(var);
                    if (v.modifier_flags & modifier_flag::UNIFORM) != 0 {
                        let uniform_set = self.get_uniform_set(&v.layout);
                        if self.uniform_buffer == -1 {
                            self.write("struct Uniforms {\n");
                            self.uniform_buffer = uniform_set;
                        } else if uniform_set != self.uniform_buffer {
                            self.error(
                                decl_pos,
                                "Metal backend requires all uniforms to have the same 'layout(set=...)'",
                            );
                        }
                        let ty = v.type_id;
                        let mangled = v.mangled_name.clone();
                        self.write("    ");
                        self.write_type(ty);
                        self.write(" ");
                        self.write_name(&mangled);
                        self.write(";\n");
                    }
                }
            }
        }
        if self.uniform_buffer != -1 {
            self.write("};\n");
        }
    }

    fn write_interpolated_attributes(&mut self, var_id: VarId) {
        let var = self.ir.var(var_id);
        let loc = var.layout.location;
        let flags = var.modifier_flags;
        self.write(" [[user(locn");
        self.write(&loc.to_string());
        self.write(")");
        if (flags & modifier_flag::FLAT) != 0 {
            self.write(" flat");
        } else if (flags & modifier_flag::NO_PERSPECTIVE) != 0 {
            self.write(" center_no_perspective");
        }
        self.write("]]");
    }

    fn write_input_struct(&mut self) {
        self.write("struct Inputs {\n");
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    if is_input(self.ir, var) {
                        let v = self.ir.var(var);
                        let v_type = v.type_id;
                        let v_flags = v.modifier_flags;
                        let v_loc = v.layout.location;
                        let mangled = v.mangled_name.clone();
                        self.write("    ");
                        if self.kind.is_compute() && needs_address_space(self.ir, v_type, v_flags) {
                            self.write("device ");
                        }
                        self.write_type(v_type);
                        if pass_by_reference(self.ir, v_type, v_flags) {
                            self.write("&");
                        }
                        self.write(" ");
                        self.write_name(&mangled);
                        if v_loc != -1 {
                            if self.kind.is_vertex() {
                                self.write(&format!("  [[attribute({})]]", v_loc));
                            } else if self.kind.is_fragment() {
                                self.write_interpolated_attributes(var);
                            }
                        }
                        self.write(";\n");
                    }
                }
            }
        }
        self.write("};\n");
    }

    fn write_output_struct(&mut self) {
        self.write("struct Outputs {\n");
        if self.kind.is_vertex() {
            self.write("    float4 sk_Position [[position]];\n");
        } else if self.kind.is_fragment() {
            self.write("    half4 sk_FragColor [[color(0)]];\n");
            if self.settings.output_secondary_color {
                self.write("    half4 sk_SecondaryFragColor [[color(0), index(1)]];\n");
            }
        }
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    let v = self.ir.var(var);
                    if v.layout.builtin == SK_SAMPLEMASK_BUILTIN {
                        self.write("    uint sk_SampleMask [[sample_mask]];\n");
                        continue;
                    }
                    if is_output(self.ir, var) {
                        let v_type = v.type_id;
                        let v_flags = v.modifier_flags;
                        let v_pos = v.pos;
                        let location = v.layout.location;
                        let color_index = v.layout.index;
                        let mangled = v.mangled_name.clone();

                        self.write("    ");
                        if self.kind.is_compute() && needs_address_space(self.ir, v_type, v_flags) {
                            self.write("device ");
                        }
                        self.write_type(v_type);
                        if self.kind.is_compute() && pass_by_reference(self.ir, v_type, v_flags) {
                            self.write("&");
                        }
                        self.write(" ");
                        self.write_name(&mangled);

                        if !self.kind.is_compute()
                            && location < 0
                            && self.ir.ty(v_type).type_kind != TypeKind::Texture
                        {
                            self.error(
                                v_pos,
                                "Metal out variables must have 'layout(location=...)'",
                            );
                        } else if self.kind.is_vertex() {
                            self.write_interpolated_attributes(var);
                        } else if self.kind.is_fragment() {
                            self.write(&format!(" [[color({})", location));
                            if color_index != 0 {
                                self.write(&format!(", index({})", color_index));
                            }
                            self.write("]]");
                        }
                        self.write(";\n");
                    }
                }
            }
        }
        if self.kind.is_vertex() {
            self.write("    float sk_PointSize [[point_size]];\n");
        }
        self.write("};\n");
    }

    fn write_interface_blocks(&mut self) {
        let mut wrote_interface_block = false;
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::InterfaceBlock {
                var,
                type_name,
                struct_type,
                instance_name,
                array_size,
            } = self.ir.element(elem_id)
            {
                let tn = type_name.clone();
                let inst = instance_name.clone();
                self.write_interface_block(*var, &tn, *struct_type, &inst, *array_size);
                wrote_interface_block = true;
            }
        }
        if !wrote_interface_block && self.settings.rt_flip_uniform != RTFLIP_NONE {
            self.write_line(&format!(
                "struct sksl_synthetic_uniforms {{float2 {};}};",
                SKSL_RTFLIP_NAME
            ));
        }
    }

    fn write_global_struct(&mut self) {
        let mut first = true;
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            match self.ir.element(elem_id) {
                ProgramElementIr::InterfaceBlock { var, type_name, .. } => {
                    if type_name == "sk_PerVertex" {
                        continue;
                    }
                    if first {
                        self.write("struct Globals {\n");
                        first = false;
                    }
                    let var_id = *var;
                    let var_ty = self.ir.var(var_id).type_id;
                    let block_name = self
                        .interface_block_name_map
                        .get(&var_ty)
                        .cloned()
                        .unwrap_or_default();
                    let tn = type_name.clone();
                    self.write("    ");
                    if is_readonly(self.ir, var_id) {
                        self.write("const ");
                    }
                    self.write(if is_buffer(self.ir, var_id) {
                        "device "
                    } else {
                        "constant "
                    });
                    self.write(&tn);
                    self.write("* ");
                    self.write_name(&block_name);
                    self.write(";\n");
                }
                ProgramElementIr::GlobalVar { decl, .. } => {
                    if let StmtIr::VarDeclaration { var, base_type, .. } = self.ir.stmt(*decl).kind
                    {
                        let base_kind = self.ir.ty(base_type).type_kind;
                        let v = self.ir.var(var);
                        let mangled = v.mangled_name.clone();
                        let v_type = v.type_id;
                        let v_flags = v.modifier_flags;
                        if base_kind == TypeKind::Sampler {
                            if first {
                                self.write("struct Globals {\n");
                                first = false;
                            }
                            self.write("    sampler2D ");
                            self.write_name(&mangled);
                            self.write(";\n");
                        } else if base_kind == TypeKind::Texture {
                            if first {
                                self.write("struct Globals {\n");
                                first = false;
                            }
                            self.write("    ");
                            self.write_type(v_type);
                            self.write(" ");
                            self.write_name(&mangled);
                            self.write(";\n");
                        } else if (v_flags & !modifier_flag::CONST) == 0
                            && v.layout.builtin == BUILTIN_NONE
                            && is_in_globals(self.ir, var)
                        {
                            if first {
                                self.write("struct Globals {\n");
                                first = false;
                            }
                            self.write("    ");
                            self.write_modifiers(v_flags);
                            self.write_type(v_type);
                            self.write(" ");
                            self.write_name(&mangled);
                            self.write(";\n");
                        }
                    }
                }
                _ => {}
            }
        }
        if !first {
            self.write_line("};");
        }
    }

    fn write_global_init(&mut self) {
        let mut first = true;
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            match self.ir.element(elem_id) {
                ProgramElementIr::InterfaceBlock { var, type_name, .. } => {
                    if type_name == "sk_PerVertex" {
                        continue;
                    }
                    if first {
                        self.write("Globals _globals{");
                        first = false;
                    } else {
                        self.write(", ");
                    }
                    let var_ty = self.ir.var(*var).type_id;
                    let block_name = self
                        .interface_block_name_map
                        .get(&var_ty)
                        .cloned()
                        .unwrap_or_default();
                    self.write("&");
                    self.write_name(&block_name);
                }
                ProgramElementIr::GlobalVar { decl, .. } => {
                    if let StmtIr::VarDeclaration {
                        var,
                        base_type,
                        value,
                        ..
                    } = self.ir.stmt(*decl).kind
                    {
                        let base_kind = self.ir.ty(base_type).type_kind;
                        let v = self.ir.var(var);
                        let mangled = v.mangled_name.clone();
                        if base_kind == TypeKind::Sampler {
                            if first {
                                self.write("Globals _globals{");
                                first = false;
                            } else {
                                self.write(", ");
                            }
                            self.write("{");
                            self.write_name(&mangled);
                            self.write(K_TEXTURE_SUFFIX);
                            self.write(", ");
                            self.write_name(&mangled);
                            self.write(K_SAMPLER_SUFFIX);
                            self.write("}");
                        } else if base_kind == TypeKind::Texture {
                            if first {
                                self.write("Globals _globals{");
                                first = false;
                            } else {
                                self.write(", ");
                            }
                            self.write_name(&mangled);
                        } else if (v.modifier_flags & !modifier_flag::CONST) == 0
                            && v.layout.builtin == BUILTIN_NONE
                            && is_in_globals(self.ir, var)
                        {
                            if first {
                                self.write("Globals _globals{");
                                first = false;
                            } else {
                                self.write(", ");
                            }
                            if let Some(val_expr) = value {
                                self.write_expression(val_expr, OperatorPrecedence::EXPRESSION);
                            } else {
                                self.write("{}");
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if !first {
            self.write_line("};");
            self.write_line("(void)_globals;");
        }
    }

    fn write_threadgroup_struct(&mut self) {
        let mut first = true;
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    let v = self.ir.var(var);
                    if (v.modifier_flags & modifier_flag::WORKGROUP) != 0 {
                        if first {
                            self.write("struct Threadgroups {\n");
                            first = false;
                        }
                        let v_flags = v.modifier_flags;
                        let v_type = v.type_id;
                        let mangled = v.mangled_name.clone();
                        self.write("    ");
                        self.write_modifiers(v_flags);
                        self.write_type(v_type);
                        self.write(" ");
                        self.write_name(&mangled);
                        self.write(";\n");
                    }
                }
            }
        }
        if !first {
            self.write_line("};");
        }
    }

    fn write_threadgroup_init(&mut self) {
        let mut first = true;
        let elems: Vec<ElementId> = self.ir.all_elements().collect();
        for elem_id in elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = self.ir.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.ir.stmt(*decl).kind {
                    if (self.ir.var(var).modifier_flags & modifier_flag::WORKGROUP) != 0 {
                        if first {
                            self.write("threadgroup Threadgroups _threadgroups{");
                            first = false;
                        } else {
                            self.write(", ");
                        }
                        self.write("{}");
                    }
                }
            }
        }
        if !first {
            self.write_line("};");
            self.write_line("(void)_threadgroups;");
        }
    }

    // ========================================================================
    // Statements
    // ========================================================================

    fn write_var_declaration(&mut self, var_id: VarId, value: Option<ExprId>) {
        let v = self.ir.var(var_id);
        let flags = v.modifier_flags;
        let ty = v.type_id;
        let mangled = v.mangled_name.clone();
        self.write_modifiers(flags);
        self.write_type(ty);
        self.write(" ");
        self.write_name(&mangled);
        if let Some(val_expr) = value {
            self.write(" = ");
            self.write_expression(val_expr, OperatorPrecedence::EXPRESSION);
        }
        self.write(";");
    }

    fn write_statement(&mut self, stmt_id: StmtId) {
        let stmt = self.ir.stmt(stmt_id);
        let pos = stmt.pos;
        match &stmt.kind {
            StmtIr::Block { is_scope, children } => {
                let is_scope = *is_scope || stmt.is_empty;
                let children = children.clone();
                if is_scope {
                    self.write_line("{");
                    self.indentation += 1;
                }
                for child in children {
                    if !self.ir.stmt(child).is_empty {
                        self.write_statement(child);
                        self.finish_line();
                    }
                }
                if is_scope {
                    self.indentation -= 1;
                    self.write("}");
                }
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
                self.write_return_statement(*expr, pos);
            }
            StmtIr::VarDeclaration { var, value, .. } => {
                self.write_var_declaration(*var, *value);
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
                if let Some(f) = if_false {
                    self.write(" else ");
                    self.write_statement(*f);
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
                if let Some(i) = init {
                    if !self.ir.stmt(*i).is_empty {
                        self.write_statement(*i);
                    } else {
                        self.write("; ");
                    }
                } else {
                    self.write("; ");
                }
                if let Some(t) = test {
                    self.write_expression(*t, OperatorPrecedence::EXPRESSION);
                }
                self.write("; ");
                if let Some(n) = next {
                    self.write_expression(*n, OperatorPrecedence::EXPRESSION);
                }
                self.write(") ");
                self.write_statement(*body);
            }
            StmtIr::Do { stmt: body, test } => {
                self.write("do ");
                self.write_statement(*body);
                self.write(" while (");
                self.write_expression(*test, OperatorPrecedence::EXPRESSION);
                self.write(");");
            }
            StmtIr::Switch { value, cases } => {
                let cases = cases.clone();
                self.write("switch (");
                self.write_expression(*value, OperatorPrecedence::EXPRESSION);
                self.write_line(") {");
                self.indentation += 1;
                for c in cases {
                    if c.is_default {
                        self.write_line("default:");
                    } else {
                        self.write("case ");
                        self.write(&c.value.to_string());
                        self.write_line(":");
                    }
                    if !self.ir.stmt(c.stmt).is_empty {
                        self.indentation += 1;
                        self.write_statement(c.stmt);
                        self.finish_line();
                        self.indentation -= 1;
                    }
                }
                self.indentation -= 1;
                self.write("}");
            }
            StmtIr::Break => self.write("break;"),
            StmtIr::Continue => self.write("continue;"),
            StmtIr::Discard => self.write("discard_fragment();"),
            StmtIr::Nop => self.write(";"),
        }
    }

    fn write_return_statement_from_main(&mut self) {
        if self.kind.is_vertex() || self.kind.is_fragment() {
            self.write("return _out;");
        } else if self.kind.is_compute() {
            self.write("return;");
        }
    }

    fn write_return_statement(&mut self, expr: Option<ExprId>, pos: Position) {
        if let Some(cur_fn) = self.current_function {
            if self.ir.func(cur_fn).is_main {
                if let Some(e) = expr {
                    let e_ty = self.ir.ty(self.ir.expr(e).expr_type);
                    let is_half4 = e_ty.builtin_tag == BuiltinTypeTag::Half4
                        || (e_ty.type_kind == TypeKind::Vector
                            && e_ty.columns == 4
                            && self.ir.ty(e_ty.component_type).builtin_tag == BuiltinTypeTag::Half);
                    if is_half4 {
                        self.write("_out.sk_FragColor = ");
                        self.write_expression(e, OperatorPrecedence::EXPRESSION);
                        self.write_line(";");
                    } else {
                        let desc = e_ty.display_name.clone();
                        self.error(
                            pos,
                            format!("Metal does not support returning '{}' from main()", desc),
                        );
                    }
                }
                self.write_return_statement_from_main();
                return;
            }
        }

        self.write("return");
        if let Some(e) = expr {
            self.write(" ");
            self.write_expression(e, OperatorPrecedence::EXPRESSION);
        }
        self.write(";");
    }

    // ========================================================================
    // Program Elements & Top-Level Generation
    // ========================================================================

    fn write_program_element(&mut self, elem_id: ElementId) {
        match self.ir.element(elem_id) {
            ProgramElementIr::Extension { .. }
            | ProgramElementIr::GlobalVar { .. }
            | ProgramElementIr::InterfaceBlock { .. }
            | ProgramElementIr::StructDefinition { .. }
            | ProgramElementIr::Modifiers => {}
            ProgramElementIr::Function { decl, body } => {
                self.write_function(*decl, *body);
            }
            ProgramElementIr::FunctionPrototype { decl } => {
                self.write_function_prototype(*decl);
            }
        }
    }

    fn generate_code(mut self) -> MetalOutput {
        // Header stream (resets indentation to 0 like AutoOutputStream(..., &fIndentation))
        let header_stream = self.alloc_stream();
        {
            let old_stream = self.current_stream;
            let old_indent = self.indentation;
            self.current_stream = header_stream;
            self.indentation = 0;

            self.write_header();
            self.write_constant_variables();
            self.write_sampler2d_polyfill();
            self.write_struct_definitions();
            self.write_uniform_struct();
            self.write_input_struct();
            if !self.kind.is_compute() {
                self.write_output_struct();
            }
            self.write_interface_blocks();
            self.write_global_struct();
            self.write_threadgroup_struct();

            // Emit prototypes for every built-in (shared) function
            let shared_elems = self.ir.shared_elements.clone();
            for elem_id in shared_elems {
                if let ProgramElementIr::Function { decl, .. } = self.ir.element(elem_id) {
                    self.write_function_declaration(*decl);
                    self.write_line(";");
                }
            }

            self.current_stream = old_stream;
            self.indentation = old_indent;
        }

        // Body stream
        let body_stream = self.alloc_stream();
        {
            let old_stream = self.current_stream;
            let old_indent = self.indentation;
            self.current_stream = body_stream;
            self.indentation = 0;

            let all_elems: Vec<ElementId> = self.ir.all_elements().collect();
            for elem_id in all_elems {
                self.write_program_element(elem_id);
            }

            self.current_stream = old_stream;
            self.indentation = old_indent;
        }

        let header = std::mem::take(&mut self.streams[header_stream]);
        let body = std::mem::take(&mut self.streams[body_stream]);
        let mut code = String::with_capacity(
            header.len()
                + self.extra_function_prototypes.len()
                + self.extra_functions.len()
                + body.len(),
        );
        code.push_str(&header);
        code.push_str(&self.extra_function_prototypes);
        code.push_str(&self.extra_functions);
        code.push_str(&body);

        MetalOutput {
            code,
            errors: self.errors,
        }
    }
}

/// Entry point: generates Metal Shading Language (`MSL`) source code from a lowered `ProgramIr`.
pub fn generate_metal(
    program: &ProgramIr,
    caps: &MetalShaderCaps,
    settings: MetalSettings,
) -> MetalOutput {
    let generator = MetalCodeGenerator::new(program, caps, settings);
    generator.generate_code()
}
