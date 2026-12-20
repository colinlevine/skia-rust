//! Safe Rust port of `src/sksl/codegen/SkSLPipelineStageCodeGenerator.cpp`.
//!
//! Matches Google Skia's PipelineStage output byte-for-byte across uniform/global/struct/
//! function declarations, mangling, function specialization for child effects,
//! main-parameter substitution, and sRGB conversion callbacks.

use crate::FxHashMap;

use crate::types::{
    modifier_flag, swizzle_mask_string, to_string_f32, ElementId, ExprId, ExprIr,
    FieldAccessOwnerKind, FuncDeclId, IntrinsicKind, LiteralValue, ModuleType, OperatorKind,
    OperatorPrecedence, ProgramElementIr, ProgramIr, ProgramKind, SpecializationEntry, StmtId,
    StmtIr, TypeId, TypeKind, VarId,
};

pub const UNSPECIALIZED: i32 = -1;

/// Safe Rust mirror of `SkSL::PipelineStage::Callbacks`.
pub trait PipelineStageCallbacks {
    fn get_main_name(&mut self) -> String {
        "main".to_string()
    }
    fn get_mangled_name(&mut self, name: &str) -> String {
        name.to_string()
    }
    fn define_function(&mut self, declaration: &str, body: &str, is_main: bool);
    fn declare_function(&mut self, declaration: &str);
    fn define_struct(&mut self, definition: &str);
    fn declare_global(&mut self, declaration: &str);
    fn declare_uniform(&mut self, opaque_decl_ptr: usize) -> String;
    fn sample_shader(&mut self, index: i32, coords: &str) -> String;
    fn sample_color_filter(&mut self, index: i32, color: &str) -> String;
    fn sample_blender(&mut self, index: i32, src: &str, dst: &str) -> String;
    fn to_linear_srgb(&mut self, color: &str) -> String;
    fn from_linear_srgb(&mut self, color: &str) -> String;
}

/// Configuration for `convert_program`.
#[derive(Debug, Clone)]
pub struct PipelineStageConfig {
    pub program_kind: ProgramKind,
    pub sample_coords: Option<String>,
    pub input_color: Option<String>,
    pub dest_color: Option<String>,
}

/// Entry point: converts `program` via `callbacks`, matching `SkSL::PipelineStage::ConvertProgram`.
pub fn convert_program(
    program: &ProgramIr,
    config: &PipelineStageConfig,
    callbacks: &mut dyn PipelineStageCallbacks,
) {
    let mut cg = PipelineStageCodeGenerator {
        program,
        config,
        callbacks,
        active_spec_func: None,
        active_spec_index: UNSPECIALIZED,
        variable_names: FxHashMap::default(),
        struct_names: FxHashMap::default(),
        function_names: FxHashMap::default(),
        buffer: String::new(),
        cast_returns_to_half: false,
        current_function: None,
    };
    cg.generate_code();
}

struct PipelineStageCodeGenerator<'a, 'b> {
    program: &'a ProgramIr,
    config: &'a PipelineStageConfig,
    callbacks: &'b mut dyn PipelineStageCallbacks,

    active_spec_func: Option<FuncDeclId>,
    active_spec_index: i32,

    variable_names: FxHashMap<VarId, String>,
    struct_names: FxHashMap<TypeId, String>,
    function_names: FxHashMap<(FuncDeclId, i32), String>,

    buffer: String,
    cast_returns_to_half: bool,
    current_function: Option<FuncDeclId>,
}

impl<'a, 'b> PipelineStageCodeGenerator<'a, 'b> {
    fn write(&mut self, s: &str) {
        self.buffer.push_str(s);
    }

    fn write_line(&mut self, s: &str) {
        self.buffer.push_str(s);
        self.buffer.push('\n');
    }

    fn capture_into_buffer<F: FnOnce(&mut Self)>(&mut self, f: F) -> String {
        let saved = std::mem::take(&mut self.buffer);
        f(self);
        std::mem::replace(&mut self.buffer, saved)
    }

    fn active_specialization(&self) -> Option<&'a SpecializationEntry> {
        let func_id = self.active_spec_func?;
        if self.active_spec_index < 0 {
            return None;
        }
        self.program
            .specialization
            .func_specializations
            .get(&func_id)
            .and_then(|specs| specs.get(self.active_spec_index as usize))
    }

    fn active_specialized_var(&self, param_var: VarId) -> Option<VarId> {
        let spec = self.active_specialization()?;
        spec.param_mappings
            .iter()
            .find(|(p, _, _)| *p == param_var)
            .map(|(_, target, _)| *target)
    }

    fn is_param_specialized_in_active(&self, param_var: VarId) -> bool {
        self.active_specialized_var(param_var).is_some()
    }

    fn type_name(&self, raw: TypeId) -> String {
        let resolved_id = self.program.ty(raw).resolved_type;
        let ty = self.program.ty(resolved_id);
        if ty.is_array() {
            let mut array_name = self.type_name(ty.component_type);
            array_name.push('[');
            array_name.push_str(&ty.columns.to_string());
            array_name.push(']');
            return array_name;
        }
        if let Some(mangled) = self.struct_names.get(&resolved_id) {
            return mangled.clone();
        }
        ty.name.clone()
    }

    fn write_type(&mut self, type_id: TypeId) {
        let name = self.type_name(type_id);
        self.write(&name);
    }

    fn modifier_string(flags: i32) -> String {
        let mut result = String::new();
        if (flags & modifier_flag::CONST) != 0 {
            result.push_str("const ");
        }
        let has_in = (flags & modifier_flag::IN) != 0;
        let has_out = (flags & modifier_flag::OUT) != 0;
        if has_in && has_out {
            result.push_str("inout ");
        } else if has_in {
            result.push_str("in ");
        } else if has_out {
            result.push_str("out ");
        }
        result
    }

    fn typed_variable(&self, type_id: TypeId, name: &str) -> String {
        let ty = self.program.ty(type_id);
        let base_type = if ty.is_array() {
            ty.component_type
        } else {
            type_id
        };
        let mut decl = self.type_name(base_type);
        decl.push(' ');
        decl.push_str(name);
        if ty.is_array() {
            decl.push('[');
            decl.push_str(&ty.columns.to_string());
            decl.push(']');
        }
        decl
    }

    fn find_main_parameter(&self, name: &str) -> Option<&str> {
        for param in [
            self.config.sample_coords.as_deref(),
            self.config.input_color.as_deref(),
            self.config.dest_color.as_deref(),
        ] {
            if let Some(p) = param {
                if name == p {
                    return Some(p);
                }
            }
        }
        None
    }

    fn is_name_taken(&self, name: &str) -> bool {
        if self.find_main_parameter(name).is_some() {
            return true;
        }
        if self.program.usage_var_names.iter().any(|n| n == name) {
            return true;
        }
        if self.variable_names.values().any(|n| n == name) {
            return true;
        }
        false
    }

    fn function_name(&mut self, decl_id: FuncDeclId, spec_index: i32) -> String {
        let decl = self.program.func(decl_id);
        if decl.is_main {
            return self.callbacks.get_main_name();
        }
        if decl.intrinsic_kind.is_intrinsic() || decl.module_type == ModuleType::SkslShared {
            return decl.name.clone();
        }
        let key = (decl_id, spec_index);
        if let Some(name) = self.function_names.get(&key) {
            return name.clone();
        }

        let mut specialized_name = decl.name.clone();
        if spec_index != UNSPECIALIZED {
            if let Some(specs) = self
                .program
                .specialization
                .func_specializations
                .get(&decl_id)
            {
                if let Some(entry) = specs.get(spec_index as usize) {
                    for (_, _, expr_desc) in &entry.param_mappings {
                        specialized_name.push('_');
                        specialized_name.push_str(expr_desc);
                    }
                }
            }
        }
        let mangled = self.callbacks.get_mangled_name(&specialized_name);
        self.function_names.insert(key, mangled.clone());
        mangled
    }

    fn function_declaration(&mut self, decl_id: FuncDeclId) -> String {
        let decl = self.program.func(decl_id);
        let inline_str = if (decl.modifier_flags & modifier_flag::INLINE) != 0 {
            "inline "
        } else {
            ""
        };
        let noinline_str = if (decl.modifier_flags & modifier_flag::NO_INLINE) != 0 {
            "noinline "
        } else {
            ""
        };
        let ret_type = self.type_name(decl.return_type);
        let fn_name = self.function_name(decl_id, self.active_spec_index);
        let mut decl_string = format!("{}{}{} {}(", inline_str, noinline_str, ret_type, fn_name);

        let mut first = true;
        for &param_id in &decl.params {
            if !self.is_param_specialized_in_active(param_id) {
                if !first {
                    decl_string.push_str(", ");
                }
                first = false;
                let p = self.program.var(param_id);
                decl_string.push_str(&Self::modifier_string(p.modifier_flags));
                decl_string.push_str(&self.typed_variable(p.type_id, &p.name));
            }
        }
        decl_string.push(')');
        decl_string
    }

    fn for_each_specialization<F: FnMut(&mut Self)>(&mut self, decl_id: FuncDeclId, mut f: F) {
        let prev_func = self.active_spec_func;
        let prev_idx = self.active_spec_index;

        if let Some(specs) = self
            .program
            .specialization
            .func_specializations
            .get(&decl_id)
        {
            for idx in 0..specs.len() {
                self.active_spec_func = Some(decl_id);
                self.active_spec_index = idx as i32;
                f(self);
            }
        } else {
            self.active_spec_func = None;
            self.active_spec_index = UNSPECIALIZED;
            f(self);
        }

        self.active_spec_func = prev_func;
        self.active_spec_index = prev_idx;
    }

    fn write_function_declaration(&mut self, decl_id: FuncDeclId) {
        let decl = self.program.func(decl_id);
        if !decl.is_main && decl.module_type != ModuleType::SkslShared {
            self.for_each_specialization(decl_id, |this| {
                let mut prototype = this.function_declaration(decl_id);
                prototype.push(';');
                this.callbacks.declare_function(&prototype);
            });
        }
    }

    fn write_function(&mut self, decl_id: FuncDeclId, body_children: &[StmtId]) {
        let decl = self.program.func(decl_id);
        if decl.module_type == ModuleType::SkslShared {
            return;
        }
        self.current_function = Some(decl_id);
        if decl.is_main && !self.config.program_kind.is_mesh() {
            self.cast_returns_to_half = true;
        }

        let is_main = decl.is_main;
        self.for_each_specialization(decl_id, |this| {
            let body = this.capture_into_buffer(|inner| {
                for &stmt_id in body_children {
                    inner.write_statement(stmt_id);
                    inner.write_line("");
                }
            });
            let fn_decl = this.function_declaration(decl_id);
            this.callbacks.define_function(&fn_decl, &body, is_main);
        });

        if is_main {
            self.cast_returns_to_half = false;
        }
        self.current_function = None;
    }

    fn write_global_var_declaration(&mut self, decl_stmt: StmtId) {
        let StmtIr::VarDeclaration {
            var: var_id,
            value,
            opaque_decl_ptr,
            ..
        } = self.program.stmt(decl_stmt).kind
        else {
            return;
        };

        let var = self.program.var(var_id);
        let var_ty = self.program.ty(var.type_id);
        if var.is_builtin || var_ty.is_opaque {
            // Don't re-declare builtins or opaque children.
        } else if (var.modifier_flags & modifier_flag::UNIFORM) != 0 {
            let uniform_name = self.callbacks.declare_uniform(opaque_decl_ptr);
            self.variable_names.insert(var_id, uniform_name);
        } else {
            let mangled_name = self.callbacks.get_mangled_name(&var.name);
            let mut declaration = Self::modifier_string(var.modifier_flags);
            declaration.push_str(&self.typed_variable(var.type_id, &mangled_name));
            if let Some(val_expr) = value {
                let expr_text = self.capture_into_buffer(|inner| {
                    inner.write_expression(val_expr, OperatorPrecedence::EXPRESSION);
                });
                declaration.push_str(" = ");
                declaration.push_str(&expr_text);
            }
            declaration.push_str(";\n");
            self.callbacks.declare_global(&declaration);
            self.variable_names.insert(var_id, mangled_name);
        }
    }

    fn write_struct_definition(&mut self, type_id: TypeId) {
        let ty = self.program.ty(type_id);
        let mangled_name = self.callbacks.get_mangled_name(&ty.display_name);
        let mut definition = format!("struct {} {{\n", mangled_name);
        for f in &ty.fields {
            definition.push_str(&self.typed_variable(f.type_id, &f.name));
            definition.push_str(";\n");
        }
        definition.push_str("};\n");
        self.struct_names.insert(type_id, mangled_name);
        self.callbacks.define_struct(&definition);
    }

    fn write_child_call(&mut self, orig_child: VarId, args: &[ExprId]) {
        let child = self.active_specialized_var(orig_child).unwrap_or(orig_child);

        let mut index = 0i32;
        for elem_id in self.program.all_elements() {
            if let ProgramElementIr::GlobalVar { decl } = self.program.element(elem_id) {
                if let StmtIr::VarDeclaration { var, .. } = self.program.stmt(*decl).kind {
                    if var == child {
                        break;
                    } else if self.program.ty(self.program.var(var).type_id).is_effect_child {
                        index += 1;
                    }
                }
            }
        }

        let arg0 = self.capture_into_buffer(|inner| {
            inner.write_expression(args[0], OperatorPrecedence::Sequence);
        });
        let child_kind = self.program.ty(self.program.var(orig_child).type_id).type_kind;
        let sample_output = match child_kind {
            TypeKind::Shader => self.callbacks.sample_shader(index, &arg0),
            TypeKind::ColorFilter => self.callbacks.sample_color_filter(index, &arg0),
            TypeKind::Blender => {
                let arg1 = self.capture_into_buffer(|inner| {
                    inner.write_expression(args[1], OperatorPrecedence::Sequence);
                });
                self.callbacks.sample_blender(index, &arg0, &arg1)
            }
            _ => String::new(),
        };
        self.write(&sample_output);
    }

    fn write_function_call(&mut self, call_site_id: u32, func_id: FuncDeclId, args: &[ExprId]) {
        let func = self.program.func(func_id);
        if matches!(
            func.intrinsic_kind,
            IntrinsicKind::ToLinearSrgb | IntrinsicKind::FromLinearSrgb
        ) {
            let color_arg = self.capture_into_buffer(|inner| {
                inner.write_expression(args[0], OperatorPrecedence::Sequence);
            });
            let result = match func.intrinsic_kind {
                IntrinsicKind::ToLinearSrgb => self.callbacks.to_linear_srgb(&color_arg),
                IntrinsicKind::FromLinearSrgb => self.callbacks.from_linear_srgb(&color_arg),
                _ => unreachable!(),
            };
            self.write(&result);
            return;
        }

        let call_index = self
            .program
            .specialization
            .call_map
            .get(&(call_site_id, self.active_spec_index))
            .copied()
            .unwrap_or(UNSPECIALIZED);

        let specialized_first = self
            .program
            .specialization
            .func_specializations
            .get(&func_id)
            .and_then(|specs| specs.first());

        let name = self.function_name(func_id, call_index);
        self.write(&name);
        self.write("(");
        let mut first = true;
        for (arg_idx, &arg_id) in args.iter().enumerate() {
            if let Some(first_spec) = specialized_first {
                if let Some(&param_var) = func.params.get(arg_idx) {
                    if first_spec
                        .param_mappings
                        .iter()
                        .any(|(p, _, _)| *p == param_var)
                    {
                        continue;
                    }
                }
            }
            if !first {
                self.write(", ");
            }
            first = false;
            self.write_expression(arg_id, OperatorPrecedence::Sequence);
        }
        self.write(")");
    }

    fn write_variable_reference(&mut self, var_id: VarId) {
        if let Some(cur_fn_id) = self.current_function {
            let cur_fn = self.program.func(cur_fn_id);
            if cur_fn.main_coords_param == Some(var_id) {
                if let Some(s) = self.config.sample_coords.as_deref() {
                    self.write(s);
                }
                return;
            }
            if cur_fn.main_input_color_param == Some(var_id) {
                if let Some(s) = self.config.input_color.as_deref() {
                    self.write(s);
                }
                return;
            }
            if cur_fn.main_dest_color_param == Some(var_id) {
                if let Some(s) = self.config.dest_color.as_deref() {
                    self.write(s);
                }
                return;
            }
        }

        if let Some(name) = self.variable_names.get(&var_id).cloned() {
            self.write(&name);
        } else {
            let name = self.program.var(var_id).name.clone();
            self.write(&name);
        }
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

    fn write_binary_expression(
        &mut self,
        op: OperatorKind,
        left: ExprId,
        right: ExprId,
        parent_precedence: OperatorPrecedence,
    ) {
        let precedence = op.binary_precedence();
        if precedence >= parent_precedence {
            self.write("(");
        }
        self.write_expression(left, precedence);
        self.write(op.operator_name());
        self.write_expression(right, precedence);
        if precedence >= parent_precedence {
            self.write(")");
        }
    }

    fn write_expression(&mut self, expr_id: ExprId, parent_precedence: OperatorPrecedence) {
        let node = self.program.expr(expr_id);
        match &node.kind {
            ExprIr::Binary {
                op, left, right, ..
            } => self.write_binary_expression(*op, *left, *right, parent_precedence),
            ExprIr::Literal { value } => match *value {
                LiteralValue::Bool(b) => self.write(if b { "true" } else { "false" }),
                LiteralValue::Int(v) => self.write(&v.to_string()),
                LiteralValue::Float(f) => {
                    let s = to_string_f32(f);
                    self.write(&s);
                }
            },
            ExprIr::Setting { name } => {
                self.write("sk_Caps.");
                self.write(name);
            }
            ExprIr::ChildCall { child, args } => self.write_child_call(*child, args),
            ExprIr::ConstructorArrayCast { type_id, arg }
            | ExprIr::ConstructorDiagonalMatrix { type_id, arg }
            | ExprIr::ConstructorCast { type_id, arg } => {
                self.write_any_constructor(*type_id, &[*arg]);
            }
            ExprIr::ConstructorCompound { type_id, args, .. }
            | ExprIr::ConstructorAny { type_id, args } => {
                self.write_any_constructor(*type_id, args);
            }
            ExprIr::Empty => self.write("false"),
            ExprIr::FieldAccess {
                base,
                field_index,
                owner_kind,
            } => {
                if *owner_kind == FieldAccessOwnerKind::Default {
                    self.write_expression(*base, OperatorPrecedence::Postfix);
                    self.write(".");
                }
                let base_ty = self.program.ty(self.program.expr(*base).expr_type);
                self.write(&base_ty.fields[*field_index].name);
            }
            ExprIr::FunctionCall {
                call_site_id,
                func,
                args,
            } => self.write_function_call(*call_site_id, *func, args),
            ExprIr::Prefix { op, operand } => {
                if OperatorPrecedence::Prefix >= parent_precedence {
                    self.write("(");
                }
                self.write(op.tight_operator_name());
                self.write_expression(*operand, OperatorPrecedence::Prefix);
                if OperatorPrecedence::Prefix >= parent_precedence {
                    self.write(")");
                }
            }
            ExprIr::Postfix { op, operand } => {
                if OperatorPrecedence::Postfix >= parent_precedence {
                    self.write("(");
                }
                self.write_expression(*operand, OperatorPrecedence::Postfix);
                self.write(op.tight_operator_name());
                if OperatorPrecedence::Postfix >= parent_precedence {
                    self.write(")");
                }
            }
            ExprIr::Swizzle { base, components } => {
                self.write_expression(*base, OperatorPrecedence::Postfix);
                self.write(".");
                let mask = swizzle_mask_string(components);
                self.write(&mask);
            }
            ExprIr::VariableReference { var, .. } => self.write_variable_reference(*var),
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                if OperatorPrecedence::Ternary >= parent_precedence {
                    self.write("(");
                }
                self.write_expression(*test, OperatorPrecedence::Ternary);
                self.write(" ? ");
                self.write_expression(*if_true, OperatorPrecedence::Ternary);
                self.write(" : ");
                self.write_expression(*if_false, OperatorPrecedence::Ternary);
                if OperatorPrecedence::Ternary >= parent_precedence {
                    self.write(")");
                }
            }
            ExprIr::Index { base, index } => {
                self.write_expression(*base, OperatorPrecedence::Postfix);
                self.write("[");
                self.write_expression(*index, OperatorPrecedence::EXPRESSION);
                self.write("]");
            }
        }
    }

    fn write_var_declaration(&mut self, var_id: VarId, value: Option<ExprId>) {
        let var = self.program.var(var_id);
        let name = if let Some(param_name) = self.find_main_parameter(&var.name).map(str::to_owned)
        {
            let mut mangled = self.callbacks.get_mangled_name(&param_name);
            let mut index = 0i32;
            while self.is_name_taken(&mangled) {
                let candidate = format!("{}_{}", param_name, index);
                index += 1;
                mangled = self.callbacks.get_mangled_name(&candidate);
            }
            self.variable_names.insert(var_id, mangled.clone());
            mangled
        } else {
            var.name.clone()
        };

        let mods = Self::modifier_string(var.modifier_flags);
        self.write(&mods);
        let typed = self.typed_variable(var.type_id, &name);
        self.write(&typed);
        if let Some(val_expr) = value {
            self.write(" = ");
            self.write_expression(val_expr, OperatorPrecedence::EXPRESSION);
        }
        self.write(";");
    }

    fn write_statement(&mut self, stmt_id: StmtId) {
        let node = self.program.stmt(stmt_id);
        match &node.kind {
            StmtIr::Block { is_scope, children } => {
                let scoped = *is_scope || node.is_empty;
                if scoped {
                    self.write_line("{");
                }
                for &child in children {
                    if !self.program.stmt(child).is_empty {
                        self.write_statement(child);
                        self.write_line("");
                    }
                }
                if scoped {
                    self.write("}");
                }
            }
            StmtIr::Break => self.write("break;"),
            StmtIr::Continue => self.write("continue;"),
            StmtIr::Expression { expr, .. } => {
                self.write_expression(*expr, OperatorPrecedence::Statement);
                self.write(";");
            }
            StmtIr::Do { stmt, test } => {
                self.write("do ");
                self.write_statement(*stmt);
                self.write(" while (");
                self.write_expression(*test, OperatorPrecedence::EXPRESSION);
                self.write(");");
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
            StmtIr::Return { expr } => {
                self.write("return");
                if let Some(e) = *expr {
                    self.write(" ");
                    if self.cast_returns_to_half {
                        self.write("half4(");
                    }
                    self.write_expression(e, OperatorPrecedence::EXPRESSION);
                    if self.cast_returns_to_half {
                        self.write(")");
                    }
                }
                self.write(";");
            }
            StmtIr::Switch { value, cases } => {
                self.write("switch (");
                self.write_expression(*value, OperatorPrecedence::EXPRESSION);
                self.write_line(") {");
                for c in cases {
                    if c.is_default {
                        self.write_line("default:");
                    } else {
                        self.write("case ");
                        self.write(&c.value.to_string());
                        self.write_line(":");
                    }
                    if !self.program.stmt(c.stmt).is_empty {
                        self.write_statement(c.stmt);
                        self.write_line("");
                    }
                }
                self.write_line("");
                self.write("}");
            }
            StmtIr::VarDeclaration { var, value, .. } => {
                self.write_var_declaration(*var, *value);
            }
            StmtIr::Nop => self.write(";"),
            StmtIr::Discard => {}
        }
    }

    fn write_program_element_first_pass(&mut self, elem_id: ElementId) {
        match self.program.element(elem_id) {
            ProgramElementIr::GlobalVar { decl } => self.write_global_var_declaration(*decl),
            ProgramElementIr::Function { decl, .. } => self.write_function_declaration(*decl),
            ProgramElementIr::FunctionPrototype { .. } => {}
            ProgramElementIr::StructDefinition { type_id } => {
                self.write_struct_definition(*type_id);
            }
            ProgramElementIr::Extension { .. }
            | ProgramElementIr::InterfaceBlock { .. }
            | ProgramElementIr::Modifiers { .. } => {}
        }
    }

    fn write_program_element_second_pass(&mut self, elem_id: ElementId) {
        if let ProgramElementIr::Function {
            decl,
            body_children,
        } = self.program.element(elem_id)
        {
            self.write_function(*decl, body_children);
        }
    }

    fn generate_code(&mut self) {
        let all_elems: Vec<ElementId> = self.program.all_elements().collect();
        for &elem_id in &all_elems {
            self.write_program_element_first_pass(elem_id);
        }
        for &elem_id in &all_elems {
            self.write_program_element_second_pass(elem_id);
        }
    }
}
