//! Complete safe Rust implementation of `SkSL::MakeRasterPipelineProgram`
//! (`src/sksl/codegen/SkSLRasterPipelineCodeGenerator.cpp`).

use crate::{FxHashMap, FxHashSet};

use crate::builder::{DumpSlotDebugInfo, RpBuilder};
use crate::types::{
    BlockKind, BuilderOp, Instruction, IntrinsicKind, NumberKind, OperatorKind, ReturnComplexity,
    SkSlotHashSet, SlotRange, TypeKind, SK_FRAGCOORD_BUILTIN,
};

pub type TypeId = u32;
pub type VarId = u32;
pub type FuncId = u32;
pub type StmtId = u32;
pub type ExprId = u32;
pub type CallSiteId = u32;

pub type ImmutableBits = i32;

/// Source position for debug trace line/variable metadata.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IrPos {
    pub start_offset: i32,
    pub valid: bool,
}

#[derive(Clone, Debug)]
pub struct IrField {
    pub name: String,
    pub type_id: TypeId,
}

#[derive(Clone, Debug)]
pub struct IrType {
    pub type_kind: TypeKind,
    pub number_kind: NumberKind,
    pub component_number_kind: NumberKind,
    pub component_type_id: TypeId,
    pub columns: i32,
    pub rows: i32,
    pub slot_count: usize,
    pub fields: Vec<IrField>,
    pub description: String,
}

impl IrType {
    #[inline]
    pub fn is_scalar(&self) -> bool {
        self.type_kind == TypeKind::Scalar
    }
    #[inline]
    pub fn is_vector(&self) -> bool {
        self.type_kind == TypeKind::Vector
    }
    #[inline]
    pub fn is_matrix(&self) -> bool {
        self.type_kind == TypeKind::Matrix
    }
    #[inline]
    pub fn is_struct(&self) -> bool {
        self.type_kind == TypeKind::Struct
    }
    #[inline]
    pub fn is_array(&self) -> bool {
        self.type_kind == TypeKind::Array
    }
    #[inline]
    pub fn is_float(&self) -> bool {
        self.number_kind == NumberKind::Float
    }
    #[inline]
    pub fn is_boolean(&self) -> bool {
        self.number_kind == NumberKind::Boolean
    }
    #[inline]
    pub fn is_effect_child(&self) -> bool {
        self.type_kind.is_effect_child()
    }
}

#[derive(Clone, Debug)]
pub struct IrVariable {
    pub name: String,
    pub pos: IrPos,
    pub type_id: TypeId,
    pub is_uniform: bool,
    pub is_out: bool,
    pub is_inout: bool,
    pub builtin: i32,
    pub read_count: i32,
    pub write_count: i32,
    pub initial_value: Option<ExprId>,
}

#[derive(Clone, Copy, Debug)]
pub struct IrGlobalVarDecl {
    pub var_id: VarId,
    pub value: Option<ExprId>,
    pub constant_value_for_var: Option<ExprId>,
}

#[derive(Clone, Debug)]
pub struct IrFunction {
    pub name: String,
    pub description: String,
    pub pos: IrPos,
    pub return_type_id: TypeId,
    pub params: Vec<VarId>,
    pub is_main: bool,
    pub main_coords_param: Option<VarId>,
    pub main_input_color_param: Option<VarId>,
    pub main_dest_color_param: Option<VarId>,
    pub return_complexity: ReturnComplexity,
    pub body: StmtId,
}

#[derive(Clone, Copy, Debug)]
pub struct IrSwitchCase {
    pub is_default: bool,
    pub value: i32,
    pub stmt: StmtId,
}

#[derive(Clone, Debug)]
pub struct IrStmt {
    pub pos: IrPos,
    pub kind: IrStmtKind,
}

#[derive(Clone, Debug)]
pub enum IrStmtKind {
    Block {
        block_kind: BlockKind,
        children: Vec<StmtId>,
    },
    Break,
    Continue,
    Do {
        stmt: StmtId,
        test: ExprId,
        has_continue: bool,
    },
    Expression {
        expr: ExprId,
    },
    For {
        initializer: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        stmt: StmtId,
        unroll_count: Option<i32>,
        has_continue: bool,
        has_break: bool,
        has_return: bool,
    },
    If {
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
    },
    Nop,
    Return {
        expr: Option<ExprId>,
    },
    Switch {
        value: ExprId,
        cases: Vec<IrSwitchCase>,
    },
    VarDeclaration {
        var_id: VarId,
        value: Option<ExprId>,
        constant_value_for_var: Option<ExprId>,
    },
    Unsupported,
}

#[derive(Clone, Debug)]
pub struct IrExpr {
    pub pos: IrPos,
    pub type_id: TypeId,
    pub has_constant_value: bool,
    pub has_side_effects: bool,
    pub is_dynamically_uniform: bool,
    pub is_trivial: bool,
    pub immutable_bits: Option<Vec<ImmutableBits>>,
    pub description: String,
    pub kind: IrExprKind,
}

#[derive(Clone, Debug)]
pub enum IrExprKind {
    Binary {
        left: ExprId,
        op: OperatorKind,
        right: ExprId,
    },
    ChildCall {
        child_var_id: VarId,
        args: Vec<ExprId>,
    },
    ConstructorCompound {
        args: Vec<ExprId>,
    },
    ConstructorCast {
        arg: ExprId,
    },
    ConstructorDiagonalMatrix {
        arg: ExprId,
    },
    ConstructorMatrixResize {
        arg: ExprId,
    },
    ConstructorSplat {
        arg: ExprId,
    },
    Empty,
    FieldAccess {
        base: ExprId,
        initial_slot: i32,
    },
    FunctionCall {
        is_intrinsic: bool,
        intrinsic_kind: IntrinsicKind,
        func_id: Option<FuncId>,
        call_site_id: CallSiteId,
        args: Vec<ExprId>,
    },
    Index {
        base: ExprId,
        index: ExprId,
        const_index: Option<i64>,
        rewritten_swizzle: Option<ExprId>,
    },
    Literal {
        value_bits: i32,
    },
    Prefix {
        op: OperatorKind,
        operand: ExprId,
    },
    Postfix {
        op: OperatorKind,
        operand: ExprId,
    },
    Swizzle {
        base: ExprId,
        components: Vec<i8>,
    },
    Ternary {
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
    },
    VariableReference {
        var_id: VarId,
        constant_value_expr: Option<ExprId>,
    },
    Unsupported,
}

/// Complete lowered SkSL IR program ready for Raster Pipeline codegen.
#[derive(Clone, Debug, Default)]
pub struct IrProgram {
    pub source: String,
    pub has_debug_trace: bool,
    pub write_trace_ops: bool,
    pub trace_coord_x: i32,
    pub trace_coord_y: i32,
    pub use_rsqrt_in_normalize: bool,
    pub types: Vec<IrType>,
    pub vars: Vec<IrVariable>,
    pub globals: Vec<IrGlobalVarDecl>,
    pub funcs: Vec<IrFunction>,
    pub main_func_id: FuncId,
    pub main_call_site_id: CallSiteId,
    pub stmts: Vec<IrStmt>,
    pub exprs: Vec<IrExpr>,
}

/// Output produced by `generate_raster_pipeline_program`.
#[derive(Clone, Debug)]
pub struct CodegenOutput {
    pub instructions: Vec<Instruction>,
    pub num_value_slots: i32,
    pub num_uniform_slots: i32,
    pub num_immutable_slots: i32,
    pub num_labels: i32,
    pub slot_debug_info: Vec<DumpSlotDebugInfo>,
    pub uniform_debug_info: Vec<DumpSlotDebugInfo>,
    pub func_debug_names: Vec<String>,
}

// ============================================================================
// SlotManager
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum SlotKey {
    Var(VarId),
    CallSite(CallSiteId),
}

struct SlotManager {
    slot_map: FxHashMap<SlotKey, SlotRange>,
    slot_count: i32,
    overflowed: bool,
    collect_debug_info: bool,
    debug_info: Vec<DumpSlotDebugInfo>,
}

impl SlotManager {
    fn new(collect_debug_info: bool) -> Self {
        Self {
            slot_map: FxHashMap::default(),
            slot_count: 0,
            overflowed: false,
            collect_debug_info,
            debug_info: Vec::new(),
        }
    }

    fn add_slot_debug_info_for_group(
        &mut self,
        types: &[IrType],
        name_buf: &mut String,
        type_id: TypeId,
        pos: IrPos,
        group_index: &mut i32,
        is_function_return_value: bool,
    ) {
        use std::fmt::Write;
        let ty = &types[type_id as usize];
        match ty.type_kind {
            TypeKind::Array => {
                let nslots = ty.columns;
                let elem_type = ty.component_type_id;
                let base_len = name_buf.len();
                for slot in 0..nslots {
                    name_buf.truncate(base_len);
                    let _ = write!(name_buf, "[{}]", slot);
                    self.add_slot_debug_info_for_group(
                        types,
                        name_buf,
                        elem_type,
                        pos,
                        group_index,
                        is_function_return_value,
                    );
                }
                name_buf.truncate(base_len);
            }
            TypeKind::Struct => {
                let base_len = name_buf.len();
                for field in &ty.fields {
                    name_buf.truncate(base_len);
                    name_buf.push('.');
                    name_buf.push_str(&field.name);
                    self.add_slot_debug_info_for_group(
                        types,
                        name_buf,
                        field.type_id,
                        pos,
                        group_index,
                        is_function_return_value,
                    );
                }
                name_buf.truncate(base_len);
            }
            _ => {
                let number_kind = ty.component_number_kind;
                let nslots = ty.slot_count;
                let cols = ty.columns as u8;
                let rows = ty.rows as u8;
                for slot in 0..nslots {
                    let gi = *group_index;
                    *group_index += 1;
                    self.debug_info.push(DumpSlotDebugInfo {
                        name: name_buf.clone(),
                        columns: cols,
                        rows,
                        component_index: slot as u8,
                        group_index: gi,
                        number_kind,
                        pos_start_offset: pos.start_offset,
                        pos_valid: pos.valid,
                        fn_return_value: if is_function_return_value { 1 } else { -1 },
                    });
                }
            }
        }
    }

    fn create_slots(
        &mut self,
        types: &[IrType],
        name: &str,
        type_id: TypeId,
        pos: IrPos,
        is_function_return_value: bool,
    ) -> SlotRange {
        let nslots = types[type_id as usize].slot_count;
        if nslots == 0 {
            return SlotRange::default();
        }
        let new_slot_count = (self.slot_count as usize).checked_add(nslots);
        let Some(new_count) = new_slot_count.filter(|&c| c <= i32::MAX as usize) else {
            self.overflowed = true;
            return SlotRange::new(0, nslots.min(i32::MAX as usize) as i32);
        };

        if self.collect_debug_info {
            debug_assert_eq!(self.debug_info.len(), self.slot_count as usize);
            self.debug_info.reserve(nslots);
            let mut group_index = 0;
            let mut name_buf = String::with_capacity(name.len() + 32);
            name_buf.push_str(name);
            self.add_slot_debug_info_for_group(
                types,
                &mut name_buf,
                type_id,
                pos,
                &mut group_index,
                is_function_return_value,
            );
            debug_assert_eq!(self.debug_info.len(), new_count);
        }

        let result = SlotRange::new(self.slot_count, nslots as i32);
        self.slot_count = new_count as i32;
        result
    }

    fn map_variable_to_slots(&mut self, var_id: VarId, range: SlotRange) -> Option<SlotRange> {
        self.slot_map.insert(SlotKey::Var(var_id), range)
    }

    fn unmap_variable_slots(&mut self, var_id: VarId) {
        self.slot_map.remove(&SlotKey::Var(var_id));
    }

    fn get_variable_slots(&mut self, types: &[IrType], vars: &[IrVariable], var_id: VarId) -> SlotRange {
        if let Some(&range) = self.slot_map.get(&SlotKey::Var(var_id)) {
            return range;
        }
        let var = &vars[var_id as usize];
        let range = self.create_slots(types, &var.name, var.type_id, var.pos, false);
        self.map_variable_to_slots(var_id, range);
        range
    }

    fn get_function_slots(
        &mut self,
        types: &[IrType],
        call_site_id: CallSiteId,
        func: &IrFunction,
    ) -> SlotRange {
        if let Some(&range) = self.slot_map.get(&SlotKey::CallSite(call_site_id)) {
            return range;
        }
        let range = if self.collect_debug_info {
            let name = format!("[{}].result", func.name);
            self.create_slots(types, &name, func.return_type_id, func.pos, true)
        } else {
            self.create_slots(types, "", func.return_type_id, func.pos, true)
        };
        self.slot_map.insert(SlotKey::CallSite(call_site_id), range);
        range
    }
}

// ============================================================================
// TypedOps tables
// ============================================================================

#[derive(Clone, Copy)]
struct TypedOps {
    float_op: BuilderOp,
    signed_op: BuilderOp,
    unsigned_op: BuilderOp,
    boolean_op: BuilderOp,
}

const K_ADD_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::add_n_floats,
    signed_op: BuilderOp::add_n_ints,
    unsigned_op: BuilderOp::add_n_ints,
    boolean_op: BuilderOp::unsupported,
};
const K_SUBTRACT_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::sub_n_floats,
    signed_op: BuilderOp::sub_n_ints,
    unsigned_op: BuilderOp::sub_n_ints,
    boolean_op: BuilderOp::unsupported,
};
const K_MULTIPLY_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::mul_n_floats,
    signed_op: BuilderOp::mul_n_ints,
    unsigned_op: BuilderOp::mul_n_ints,
    boolean_op: BuilderOp::unsupported,
};
const K_DIVIDE_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::div_n_floats,
    signed_op: BuilderOp::div_n_ints,
    unsigned_op: BuilderOp::div_n_uints,
    boolean_op: BuilderOp::unsupported,
};
const K_LESS_THAN_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::cmplt_n_floats,
    signed_op: BuilderOp::cmplt_n_ints,
    unsigned_op: BuilderOp::cmplt_n_uints,
    boolean_op: BuilderOp::unsupported,
};
const K_LESS_THAN_EQUAL_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::cmple_n_floats,
    signed_op: BuilderOp::cmple_n_ints,
    unsigned_op: BuilderOp::cmple_n_uints,
    boolean_op: BuilderOp::unsupported,
};
const K_EQUAL_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::cmpeq_n_floats,
    signed_op: BuilderOp::cmpeq_n_ints,
    unsigned_op: BuilderOp::cmpeq_n_ints,
    boolean_op: BuilderOp::cmpeq_n_ints,
};
const K_NOT_EQUAL_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::cmpne_n_floats,
    signed_op: BuilderOp::cmpne_n_ints,
    unsigned_op: BuilderOp::cmpne_n_ints,
    boolean_op: BuilderOp::cmpne_n_ints,
};
const K_MOD_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::mod_n_floats,
    signed_op: BuilderOp::unsupported,
    unsigned_op: BuilderOp::unsupported,
    boolean_op: BuilderOp::unsupported,
};
const K_MIN_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::min_n_floats,
    signed_op: BuilderOp::min_n_ints,
    unsigned_op: BuilderOp::min_n_uints,
    boolean_op: BuilderOp::min_n_uints,
};
const K_MAX_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::max_n_floats,
    signed_op: BuilderOp::max_n_ints,
    unsigned_op: BuilderOp::max_n_uints,
    boolean_op: BuilderOp::max_n_uints,
};
const K_MIX_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::mix_n_floats,
    signed_op: BuilderOp::unsupported,
    unsigned_op: BuilderOp::unsupported,
    boolean_op: BuilderOp::unsupported,
};
const K_INVERSE_SQRT_OPS: TypedOps = TypedOps {
    float_op: BuilderOp::invsqrt_float,
    signed_op: BuilderOp::unsupported,
    unsigned_op: BuilderOp::unsupported,
    boolean_op: BuilderOp::unsupported,
};

fn is_sliceable_swizzle(components: &[i8]) -> bool {
    for idx in 1..components.len() {
        if components[idx] != components[0] + (idx as i8) {
            return false;
        }
    }
    true
}

fn literal_bits_from_f64(value: f64, number_kind: NumberKind) -> i32 {
    match number_kind {
        NumberKind::Float => (value as f32).to_bits() as i32,
        NumberKind::Signed => (value as i64) as i32,
        NumberKind::Unsigned => (value as i64) as u32 as i32,
        NumberKind::Boolean => {
            if value != 0.0 {
                -1
            } else {
                0
            }
        }
        NumberKind::Nonnumeric => 0,
    }
}

// ============================================================================
// LValue representation (matches C++ LValue hierarchy & cleanup order 1:1)
// ============================================================================

enum LValue {
    Scratch {
        expr_id: ExprId,
        num_slots: i32,
        dedicated_stack: Option<i32>,
    },
    Variable {
        var_id: VarId,
    },
    Immutable {
        var_id: VarId,
    },
    Swizzle {
        parent: Box<LValue>,
        components: [i8; 4],
        len: u8,
    },
    Slice {
        parent: Box<LValue>,
        initial_slot: i32,
        num_slots: i32,
    },
    DynamicIndex {
        parent: Box<LValue>,
        dedicated_stack: Option<i32>,
        result_slot_count: i32,
    },
}

impl LValue {
    fn is_writable(&self, ir: &IrProgram) -> bool {
        match self {
            LValue::Scratch { .. } | LValue::Immutable { .. } => false,
            LValue::Variable { var_id } => !ir.vars[*var_id as usize].is_uniform,
            LValue::Swizzle { parent, .. }
            | LValue::Slice { parent, .. }
            | LValue::DynamicIndex { parent, .. } => parent.is_writable(ir),
        }
    }

    fn swizzle(&self) -> &[i8] {
        match self {
            LValue::Swizzle {
                components, len, ..
            } => &components[..(*len as usize)],
            _ => &[],
        }
    }

    fn dynamic_slot_range(&self) -> Option<i32> {
        match self {
            LValue::Scratch { .. } | LValue::Variable { .. } | LValue::Immutable { .. } => None,
            LValue::Swizzle { parent, .. } | LValue::Slice { parent, .. } => {
                parent.dynamic_slot_range()
            }
            LValue::DynamicIndex {
                dedicated_stack, ..
            } => *dedicated_stack,
        }
    }

    fn fixed_slot_range(&self, gen: &mut Generator) -> SlotRange {
        match self {
            LValue::Scratch { num_slots, .. } => SlotRange::new(0, *num_slots),
            LValue::Variable { var_id } => {
                if gen.ir.vars[*var_id as usize].is_uniform {
                    gen.get_uniform_slots(*var_id)
                } else {
                    gen.get_variable_slots(*var_id)
                }
            }
            LValue::Immutable { var_id } => gen.get_immutable_slots(*var_id),
            LValue::Swizzle { parent, .. } => parent.fixed_slot_range(gen),
            LValue::Slice {
                parent,
                initial_slot,
                num_slots,
            } => {
                let range = parent.fixed_slot_range(gen);
                SlotRange::new(range.index + *initial_slot, *num_slots)
            }
            LValue::DynamicIndex {
                parent,
                result_slot_count,
                ..
            } => {
                let mut range = parent.fixed_slot_range(gen);
                range.count = *result_slot_count;
                range
            }
        }
    }

    fn push_inner(
        &mut self,
        gen: &mut Generator,
        fixed_offset: SlotRange,
        dynamic_offset: Option<i32>,
        swizzle: &[i8],
    ) -> bool {
        match self {
            LValue::Scratch {
                expr_id,
                num_slots,
                dedicated_stack,
            } => {
                let stack_id = if let Some(id) = *dedicated_stack {
                    id
                } else {
                    let id = gen.create_stack();
                    *dedicated_stack = Some(id);
                    let parent_stack = gen.enter_stack(id);
                    let ok = gen.push_expression(*expr_id, true);
                    gen.exit_stack(id, parent_stack);
                    if !ok {
                        return false;
                    }
                    id
                };
                if let Some(dyn_stack) = dynamic_offset {
                    gen.builder.push_clone_indirect_from_stack(
                        fixed_offset,
                        dyn_stack,
                        stack_id,
                        *num_slots,
                    );
                } else {
                    gen.builder
                        .push_clone_from_stack(fixed_offset, stack_id, *num_slots);
                }
                if !swizzle.is_empty() {
                    gen.builder.swizzle(fixed_offset.count, swizzle);
                }
                true
            }
            LValue::Variable { var_id } => {
                let var_id = *var_id;
                let is_uniform = gen.ir.vars[var_id as usize].is_uniform;
                if is_uniform {
                    if let Some(dyn_stack) = dynamic_offset {
                        let limit = gen.get_uniform_slots(var_id);
                        gen.builder
                            .push_uniform_indirect(fixed_offset, dyn_stack, limit);
                    } else {
                        gen.builder.push_uniform(fixed_offset);
                    }
                } else if let Some(dyn_stack) = dynamic_offset {
                    let limit = gen.get_variable_slots(var_id);
                    gen.builder
                        .push_slots_indirect(fixed_offset, dyn_stack, limit);
                } else {
                    gen.builder.push_slots(fixed_offset);
                }
                if !swizzle.is_empty() {
                    gen.builder.swizzle(fixed_offset.count, swizzle);
                }
                true
            }
            LValue::Immutable { var_id } => {
                let var_id = *var_id;
                if let Some(dyn_stack) = dynamic_offset {
                    let limit = gen.get_immutable_slots(var_id);
                    gen.builder
                        .push_immutable_indirect(fixed_offset, dyn_stack, limit);
                } else {
                    gen.builder.push_immutable(fixed_offset);
                }
                if !swizzle.is_empty() {
                    gen.builder.swizzle(fixed_offset.count, swizzle);
                }
                true
            }
            LValue::Swizzle {
                parent,
                components,
                len,
            } => {
                if !swizzle.is_empty() {
                    return false;
                }
                parent.push_inner(
                    gen,
                    fixed_offset,
                    dynamic_offset,
                    &components[..(*len as usize)],
                )
            }
            LValue::Slice { parent, .. } | LValue::DynamicIndex { parent, .. } => {
                parent.push_inner(gen, fixed_offset, dynamic_offset, swizzle)
            }
        }
    }

    fn store_inner(
        &mut self,
        gen: &mut Generator,
        fixed_offset: SlotRange,
        dynamic_offset: Option<i32>,
        swizzle: &[i8],
    ) -> bool {
        match self {
            LValue::Scratch { .. } | LValue::Immutable { .. } => false,
            LValue::Variable { var_id } => {
                let var_id = *var_id;
                debug_assert!(!gen.ir.vars[var_id as usize].is_uniform);
                if swizzle.is_empty() {
                    if let Some(dyn_stack) = dynamic_offset {
                        let limit = gen.get_variable_slots(var_id);
                        gen.builder
                            .copy_stack_to_slots_indirect(fixed_offset, dyn_stack, limit);
                    } else {
                        gen.builder
                            .copy_stack_to_slots(fixed_offset, fixed_offset.count);
                    }
                } else if let Some(dyn_stack) = dynamic_offset {
                    let limit = gen.get_variable_slots(var_id);
                    gen.builder.swizzle_copy_stack_to_slots_indirect(
                        fixed_offset,
                        dyn_stack,
                        limit,
                        swizzle,
                        swizzle.len() as i32,
                    );
                } else {
                    gen.builder.swizzle_copy_stack_to_slots(
                        fixed_offset,
                        swizzle,
                        swizzle.len() as i32,
                    );
                }
                if gen.should_write_trace_ops() {
                    let trace_stack = gen.trace_mask_stack_id();
                    if let Some(dyn_stack) = dynamic_offset {
                        let limit = gen.get_variable_slots(var_id);
                        gen.builder
                            .trace_var_indirect(trace_stack, fixed_offset, dyn_stack, limit);
                    } else {
                        gen.builder.trace_var(trace_stack, fixed_offset);
                    }
                }
                true
            }
            LValue::Swizzle {
                parent,
                components,
                len,
            } => {
                if !swizzle.is_empty() {
                    return false;
                }
                parent.store_inner(
                    gen,
                    fixed_offset,
                    dynamic_offset,
                    &components[..(*len as usize)],
                )
            }
            LValue::Slice { parent, .. } | LValue::DynamicIndex { parent, .. } => {
                parent.store_inner(gen, fixed_offset, dynamic_offset, swizzle)
            }
        }
    }

    /// Exact equivalent of C++ `~LValue()` chain (discards dedicated stacks and recycles stack IDs
    /// in exact member-destruction order).
    fn cleanup(self, gen: &mut Generator) {
        match self {
            LValue::Scratch {
                num_slots,
                dedicated_stack,
                ..
            } => {
                if let Some(stack_id) = dedicated_stack {
                    let parent = gen.enter_stack(stack_id);
                    gen.discard_expression(num_slots);
                    gen.exit_stack(stack_id, parent);
                    gen.recycle_stack(stack_id);
                }
            }
            LValue::Variable { .. } | LValue::Immutable { .. } => {}
            LValue::Swizzle { parent, .. } | LValue::Slice { parent, .. } => {
                parent.cleanup(gen);
            }
            LValue::DynamicIndex {
                parent,
                dedicated_stack,
                ..
            } => {
                if let Some(stack_id) = dedicated_stack {
                    let prev = gen.enter_stack(stack_id);
                    gen.discard_expression(1);
                    gen.exit_stack(stack_id, prev);
                    gen.recycle_stack(stack_id);
                }
                parent.cleanup(gen);
            }
        }
    }
}

/// Non-owning slice view over an existing `&mut LValue` (mirrors `UnownedLValueSlice`).
fn push_lvalue_slice(
    gen: &mut Generator,
    root: &mut LValue,
    initial_slot: i32,
    num_slots: i32,
) -> bool {
    let mut range = root.fixed_slot_range(gen);
    range.index += initial_slot;
    range.count = num_slots;
    let dyn_off = root.dynamic_slot_range();
    root.push_inner(gen, range, dyn_off, &[])
}

// ============================================================================
// Generator
// ============================================================================

struct Generator {
    ir: IrProgram,
    builder: RpBuilder,
    child_effect_map: FxHashMap<VarId, i32>,

    program_slots: SlotManager,
    uniform_slots: SlotManager,
    immutable_slots: SlotManager,
    func_debug_names: Vec<String>,

    trace_mask_stack: Option<i32>,
    current_function: Option<FuncId>,
    current_function_result: SlotRange,
    current_continue_mask_stack: Option<i32>,
    current_break_target: i32,
    current_stack: i32,
    next_stack_id: i32,
    recycled_stacks: Vec<i32>,

    immutable_slot_map: FxHashMap<ImmutableBits, SkSlotHashSet>,
    immutable_variables: FxHashSet<VarId>,
    immutable_var_bits: FxHashMap<VarId, ExprId>,

    inside_compound_statement: i32,
    line_offsets: Vec<i32>,
}

impl Generator {
    fn new(ir: IrProgram) -> Self {
        let collect_debug = ir.has_debug_trace;
        Self {
            ir,
            builder: RpBuilder::new(),
            child_effect_map: FxHashMap::default(),
            program_slots: SlotManager::new(collect_debug),
            uniform_slots: SlotManager::new(collect_debug),
            immutable_slots: SlotManager::new(false),
            func_debug_names: Vec::new(),
            trace_mask_stack: None,
            current_function: None,
            current_function_result: SlotRange::default(),
            current_continue_mask_stack: None,
            current_break_target: -1,
            current_stack: 0,
            next_stack_id: 0,
            recycled_stacks: Vec::new(),
            immutable_slot_map: FxHashMap::default(),
            immutable_variables: FxHashSet::default(),
            immutable_var_bits: FxHashMap::default(),
            inside_compound_statement: 0,
            line_offsets: Vec::new(),
        }
    }

    #[inline]
    fn should_write_trace_ops(&self) -> bool {
        self.ir.has_debug_trace && self.ir.write_trace_ops
    }

    #[inline]
    fn trace_mask_stack_id(&self) -> i32 {
        self.trace_mask_stack.expect("trace mask stack not initialized")
    }

    #[inline]
    fn has_overflowed(&self) -> bool {
        self.program_slots.overflowed
            || self.uniform_slots.overflowed
            || self.immutable_slots.overflowed
    }

    #[inline]
    fn has_variable_slots(&self, var_id: VarId) -> bool {
        !self.ir.vars[var_id as usize].is_uniform && !self.immutable_variables.contains(&var_id)
    }

    fn get_variable_slots(&mut self, var_id: VarId) -> SlotRange {
        debug_assert!(self.has_variable_slots(var_id));
        self.program_slots
            .get_variable_slots(&self.ir.types, &self.ir.vars, var_id)
    }

    fn get_immutable_slots(&mut self, var_id: VarId) -> SlotRange {
        debug_assert!(!self.ir.vars[var_id as usize].is_uniform);
        debug_assert!(self.immutable_variables.contains(&var_id));
        self.immutable_slots
            .get_variable_slots(&self.ir.types, &self.ir.vars, var_id)
    }

    fn get_uniform_slots(&mut self, var_id: VarId) -> SlotRange {
        debug_assert!(self.ir.vars[var_id as usize].is_uniform);
        debug_assert!(!self.immutable_variables.contains(&var_id));
        self.uniform_slots
            .get_variable_slots(&self.ir.types, &self.ir.vars, var_id)
    }

    fn get_function_slots(&mut self, call_site_id: CallSiteId, func_id: FuncId) -> SlotRange {
        let func = &self.ir.funcs[func_id as usize];
        self.program_slots
            .get_function_slots(&self.ir.types, call_site_id, func)
    }

    fn create_stack(&mut self) -> i32 {
        if let Some(id) = self.recycled_stacks.pop() {
            return id;
        }
        self.next_stack_id += 1;
        self.next_stack_id
    }

    fn recycle_stack(&mut self, stack_id: i32) {
        self.recycled_stacks.push(stack_id);
    }

    fn set_current_stack(&mut self, stack_id: i32) {
        if self.current_stack != stack_id {
            self.current_stack = stack_id;
            self.builder.set_current_stack(stack_id);
        }
    }

    fn enter_stack(&mut self, stack_id: i32) -> i32 {
        let prev = self.current_stack;
        self.set_current_stack(stack_id);
        prev
    }

    fn exit_stack(&mut self, stack_id: i32, prev: i32) {
        debug_assert_eq!(self.current_stack, stack_id);
        self.set_current_stack(prev);
    }

    fn push_clone_from_other_stack(&mut self, other_stack_id: i32, slots: i32) {
        self.builder
            .push_clone_from_stack(SlotRange::new(0, slots), other_stack_id, slots);
    }

    fn pop_to_slot_range(&mut self, r: SlotRange) {
        self.builder.pop_slots(r);
        if self.should_write_trace_ops() {
            let sid = self.trace_mask_stack_id();
            self.builder.trace_var(sid, r);
        }
    }

    fn pop_to_slot_range_unmasked(&mut self, r: SlotRange) {
        self.builder.pop_slots_unmasked(r);
        if self.should_write_trace_ops() {
            let sid = self.trace_mask_stack_id();
            self.builder.trace_var(sid, r);
        }
    }

    fn discard_expression(&mut self, slots: i32) {
        self.builder.discard_stack_current(slots);
    }

    fn zero_slot_range_unmasked(&mut self, r: SlotRange) {
        self.builder.zero_slots_unmasked(r);
        if self.should_write_trace_ops() {
            let sid = self.trace_mask_stack_id();
            self.builder.trace_var(sid, r);
        }
    }

    fn needs_return_mask(&self, func_id: FuncId) -> bool {
        self.ir.funcs[func_id as usize].return_complexity >= ReturnComplexity::EarlyReturns
    }

    fn needs_function_result_slots(&self, func_id: FuncId) -> bool {
        self.should_write_trace_ops()
            || self.ir.funcs[func_id as usize].return_complexity > ReturnComplexity::SingleSafeReturn
    }

    fn calculate_line_offsets(&mut self) {
        debug_assert!(self.line_offsets.is_empty());
        self.line_offsets.push(0);
        for (i, b) in self.ir.source.bytes().enumerate() {
            if b == b'\n' {
                self.line_offsets.push(i as i32);
            }
        }
        self.line_offsets.push(self.ir.source.len() as i32);
    }

    fn emit_trace_line(&mut self, pos: IrPos) {
        if self.should_write_trace_ops() && pos.valid && self.inside_compound_statement == 0 {
            // upper_bound(line_offsets, pos.start_offset)
            let idx = self
                .line_offsets
                .partition_point(|&off| off <= pos.start_offset);
            let sid = self.trace_mask_stack_id();
            self.builder.trace_line(sid, idx as i32);
        }
    }

    fn push_trace_scope_mask(&mut self) {
        if self.should_write_trace_ops() {
            self.builder.push_constant_i(0, 1);
            let sid = self.trace_mask_stack_id();
            self.push_clone_from_other_stack(sid, 1);
            self.builder.select(1);
        }
    }

    fn discard_trace_scope_mask(&mut self) {
        if self.should_write_trace_ops() {
            self.discard_expression(1);
        }
    }

    fn emit_trace_scope(&mut self, delta: i32) {
        if self.should_write_trace_ops() {
            let cur = self.current_stack;
            self.builder.trace_scope(cur, delta);
        }
    }

    fn get_function_debug_info(&mut self, func_id: FuncId) -> i32 {
        let raw = self.ir.funcs[func_id as usize].description.as_str();
        let name = raw.strip_prefix("noinline ").unwrap_or(raw);
        for (idx, existing) in self.func_debug_names.iter().enumerate() {
            if existing == name {
                return idx as i32;
            }
        }
        let slot = self.func_debug_names.len() as i32;
        self.func_debug_names.push(name.to_string());
        slot
    }

    fn synth_literal(&mut self, pos: IrPos, val: f64, type_id: TypeId) -> ExprId {
        let number_kind = self.ir.types[type_id as usize].number_kind;
        let bits = literal_bits_from_f64(val, number_kind);
        let id = self.ir.exprs.len() as ExprId;
        self.ir.exprs.push(IrExpr {
            pos,
            type_id,
            has_constant_value: true,
            has_side_effects: false,
            is_dynamically_uniform: true,
            is_trivial: true,
            immutable_bits: Some(vec![bits]),
            description: String::new(),
            kind: IrExprKind::Literal { value_bits: bits },
        });
        id
    }

    // ---- LValue construction & helpers ----

    fn make_lvalue(&mut self, expr_id: ExprId, allow_scratch: bool) -> Option<LValue> {
        let expr = &self.ir.exprs[expr_id as usize];
        let type_id = expr.type_id;
        match &expr.kind {
            IrExprKind::VariableReference { var_id, .. } => {
                let var_id = *var_id;
                if self.immutable_variables.contains(&var_id) {
                    Some(LValue::Immutable { var_id })
                } else {
                    Some(LValue::Variable { var_id })
                }
            }
            IrExprKind::Swizzle { base, components } => {
                let base = *base;
                let sliceable = is_sliceable_swizzle(components);
                let mut comps = [0i8; 4];
                let comp_len = components.len();
                debug_assert!(comp_len <= 4);
                comps[..comp_len].copy_from_slice(components);
                let base_lv = self.make_lvalue(base, allow_scratch)?;
                if sliceable {
                    Some(LValue::Slice {
                        parent: Box::new(base_lv),
                        initial_slot: comps[0] as i32,
                        num_slots: comp_len as i32,
                    })
                } else {
                    Some(LValue::Swizzle {
                        parent: Box::new(base_lv),
                        components: comps,
                        len: comp_len as u8,
                    })
                }
            }
            IrExprKind::FieldAccess { base, initial_slot } => {
                let (base, initial_slot) = (*base, *initial_slot);
                let base_lv = self.make_lvalue(base, allow_scratch)?;
                let slot_count = self.ir.types[type_id as usize].slot_count as i32;
                Some(LValue::Slice {
                    parent: Box::new(base_lv),
                    initial_slot,
                    num_slots: slot_count,
                })
            }
            IrExprKind::Index {
                base,
                index,
                const_index,
                rewritten_swizzle,
            } => {
                let (base, index, const_index, rewritten_swizzle) =
                    (*base, *index, *const_index, *rewritten_swizzle);
                if let Some(rewritten) = rewritten_swizzle {
                    return self.make_lvalue(rewritten, allow_scratch);
                }
                let base_lv = self.make_lvalue(base, allow_scratch)?;
                let num_slots = self.ir.types[type_id as usize].slot_count as i32;
                if let Some(idx_val) = const_index {
                    return Some(LValue::Slice {
                        parent: Box::new(base_lv),
                        initial_slot: (num_slots as i64 * idx_val) as i32,
                        num_slots,
                    });
                }

                // DynamicIndexLValue::evaluateDynamicIndices
                if !base_lv.swizzle().is_empty() {
                    base_lv.cleanup(self);
                    return None;
                }
                let dyn_stack = self.create_stack();
                let parent_dyn_stack = base_lv.dynamic_slot_range();
                let prev = self.enter_stack(dyn_stack);
                if !self.push_expression(index, true) {
                    self.exit_stack(dyn_stack, prev);
                    let dlv = LValue::DynamicIndex {
                        parent: Box::new(base_lv),
                        dedicated_stack: Some(dyn_stack),
                        result_slot_count: num_slots,
                    };
                    dlv.cleanup(self);
                    return None;
                }
                if num_slots != 1 {
                    self.builder.push_constant_i(num_slots, 1);
                    self.builder.binary_op(BuilderOp::mul_n_ints, 1);
                }
                if let Some(parent_dyn) = parent_dyn_stack {
                    self.push_clone_from_other_stack(parent_dyn, 1);
                    self.builder.binary_op(BuilderOp::add_n_ints, 1);
                }
                self.exit_stack(dyn_stack, prev);
                Some(LValue::DynamicIndex {
                    parent: Box::new(base_lv),
                    dedicated_stack: Some(dyn_stack),
                    result_slot_count: num_slots,
                })
            }
            _ => {
                if allow_scratch {
                    let num_slots = self.ir.types[type_id as usize].slot_count as i32;
                    Some(LValue::Scratch {
                        expr_id,
                        num_slots,
                        dedicated_stack: None,
                    })
                } else {
                    None
                }
            }
        }
    }

    fn push_lvalue(&mut self, lv: &mut LValue) -> bool {
        let fixed = lv.fixed_slot_range(self);
        let dyn_off = lv.dynamic_slot_range();
        lv.push_inner(self, fixed, dyn_off, &[])
    }

    fn store_lvalue(&mut self, lv: &mut LValue) -> bool {
        debug_assert!(lv.is_writable(&self.ir));
        let fixed = lv.fixed_slot_range(self);
        let dyn_off = lv.dynamic_slot_range();
        lv.store_inner(self, fixed, dyn_off, &[])
    }

    // ---- Typed op utilities ----

    fn get_typed_op(&self, type_id: TypeId, ops: TypedOps) -> BuilderOp {
        match self.ir.types[type_id as usize].component_number_kind {
            NumberKind::Float => ops.float_op,
            NumberKind::Signed => ops.signed_op,
            NumberKind::Unsigned => ops.unsigned_op,
            NumberKind::Boolean => ops.boolean_op,
            NumberKind::Nonnumeric => BuilderOp::unsupported,
        }
    }

    fn unary_op(&mut self, type_id: TypeId, ops: TypedOps) -> bool {
        let op = self.get_typed_op(type_id, ops);
        if op == BuilderOp::unsupported {
            return false;
        }
        let slots = self.ir.types[type_id as usize].slot_count as i32;
        self.builder.unary_op(op, slots);
        true
    }

    fn binary_op(&mut self, type_id: TypeId, ops: TypedOps) -> bool {
        let op = self.get_typed_op(type_id, ops);
        if op == BuilderOp::unsupported {
            return false;
        }
        let slots = self.ir.types[type_id as usize].slot_count as i32;
        self.builder.binary_op(op, slots);
        true
    }

    fn ternary_op(&mut self, type_id: TypeId, ops: TypedOps) -> bool {
        let op = self.get_typed_op(type_id, ops);
        if op == BuilderOp::unsupported {
            return false;
        }
        let slots = self.ir.types[type_id as usize].slot_count as i32;
        self.builder.ternary_op(op, slots);
        true
    }

    fn fold_with_multi_op(&mut self, op: BuilderOp, mut elements: i32) {
        while elements >= 8 {
            self.builder.binary_op(op, 4);
            elements -= 4;
        }
        while elements >= 6 {
            self.builder.binary_op(op, 3);
            elements -= 3;
        }
        while elements >= 4 {
            self.builder.binary_op(op, 2);
            elements -= 2;
        }
        while elements >= 2 {
            self.builder.binary_op(op, 1);
            elements -= 1;
        }
    }

    fn fold_comparison_op(&mut self, op: OperatorKind, elements: i32) {
        match op {
            OperatorKind::EQEQ => self.fold_with_multi_op(BuilderOp::bitwise_and_n_ints, elements),
            OperatorKind::NEQ => self.fold_with_multi_op(BuilderOp::bitwise_or_n_ints, elements),
            _ => debug_assert!(false, "comparison only allows == and !="),
        }
    }

    // ---- Immutable data deduplication ----

    fn store_immutable_value_to_slots_inner(
        immutable_slot_map: &mut FxHashMap<ImmutableBits, SkSlotHashSet>,
        builder: &mut RpBuilder,
        values: &[ImmutableBits],
        mut slots: SlotRange,
    ) {
        for &bits in values.iter().take(slots.count as usize) {
            let slot = slots.index;
            slots.index += 1;
            builder.store_immutable_value_i(slot, bits);
            immutable_slot_map.entry(bits).or_default().add(slot);
        }
    }

    fn find_preexisting_immutable_data_inner(
        immutable_slot_map: &FxHashMap<ImmutableBits, SkSlotHashSet>,
        values: &[ImmutableBits],
    ) -> Option<SlotRange> {
        if values.is_empty()
            || immutable_slot_map.is_empty()
            || !immutable_slot_map.contains_key(&values[0])
        {
            return None;
        }
        let mut slot_sets: Vec<&SkSlotHashSet> = Vec::with_capacity(values.len());
        for &v in values {
            let set = immutable_slot_map.get(&v)?;
            slot_sets.push(set);
        }

        let mut least_idx = 0usize;
        let mut least_count = usize::MAX;
        for (i, set) in slot_sets.iter().enumerate() {
            if set.count() < least_count {
                least_idx = i;
                least_count = set.count();
            }
        }

        for slot in slot_sets[least_idx].iter() {
            let first_slot = slot - (least_idx as i32);
            let mut found = true;
            for (i, set) in slot_sets.iter().enumerate() {
                if !set.contains(first_slot + (i as i32)) {
                    found = false;
                    break;
                }
            }
            if found {
                return Some(SlotRange::new(first_slot, slot_sets.len() as i32));
            }
        }
        None
    }

    fn push_immutable_data(&mut self, expr_id: ExprId) -> bool {
        let expr = &self.ir.exprs[expr_id as usize];
        let Some(values) = expr.immutable_bits.as_deref() else {
            return false;
        };
        if let Some(preexisting) =
            Self::find_preexisting_immutable_data_inner(&self.immutable_slot_map, values)
        {
            self.builder.push_immutable(preexisting);
            return true;
        }
        let range = self.immutable_slots.create_slots(
            &self.ir.types,
            &expr.description,
            expr.type_id,
            expr.pos,
            false,
        );
        Self::store_immutable_value_to_slots_inner(
            &mut self.immutable_slot_map,
            &mut self.builder,
            values,
            range,
        );
        self.builder.push_immutable(range);
        true
    }

    // ---- Program / Globals / Functions ----

    fn write_program(&mut self) -> bool {
        let main_id = self.ir.main_func_id;
        self.current_function = Some(main_id);

        if self.ir.has_debug_trace && self.ir.write_trace_ops {
            let trace_stack = self.create_stack();
            self.trace_mask_stack = Some(trace_stack);
            let prev = self.enter_stack(trace_stack);
            self.builder.push_device_xy01();
            self.builder.discard_stack_current(2);
            self.builder
                .push_constant_f(self.ir.trace_coord_x as f32 + 0.5);
            self.builder
                .push_constant_f(self.ir.trace_coord_y as f32 + 0.5);
            self.builder.binary_op(BuilderOp::cmpeq_n_floats, 2);
            self.builder.binary_op(BuilderOp::bitwise_and_n_ints, 1);
            self.exit_stack(trace_stack, prev);

            self.calculate_line_offsets();
        }

        let main_param_count = self.ir.funcs[main_id as usize].params.len();
        let main_coords = self.ir.funcs[main_id as usize].main_coords_param;
        let main_input = self.ir.funcs[main_id as usize].main_input_color_param;
        let main_dest = self.ir.funcs[main_id as usize].main_dest_color_param;

        for idx in 0..main_param_count {
            let param = self.ir.funcs[main_id as usize].params[idx];
            if Some(param) == main_coords {
                let frag_coord = self.get_variable_slots(param);
                debug_assert_eq!(frag_coord.count, 2);
                self.builder.store_src_rg(frag_coord);
            } else if Some(param) == main_input {
                let src_color = self.get_variable_slots(param);
                debug_assert_eq!(src_color.count, 4);
                self.builder.store_src(src_color);
            } else if Some(param) == main_dest {
                let dst_color = self.get_variable_slots(param);
                debug_assert_eq!(dst_color.count, 4);
                self.builder.store_dst(dst_color);
            } else {
                return false;
            }
        }

        self.builder.init_lane_masks();

        if !self.write_globals() {
            return false;
        }

        let main_call_site = self.ir.main_call_site_id;
        let Some(main_result) = self.write_function(main_call_site, main_id, None) else {
            return false;
        };

        debug_assert_eq!(main_result.count, 4);
        if self.needs_function_result_slots(main_id) {
            self.builder.load_src(main_result);
        } else {
            self.builder.pop_src_rgba();
        }

        if let Some(trace_stack) = self.trace_mask_stack {
            let prev = self.enter_stack(trace_stack);
            self.builder.discard_stack_current(1);
            self.exit_stack(trace_stack, prev);
        }

        !self.has_overflowed()
    }

    fn write_globals(&mut self) -> bool {
        let global_count = self.ir.globals.len();
        for idx in 0..global_count {
            let g = self.ir.globals[idx];
            let var = &self.ir.vars[g.var_id as usize];
            let type_id = var.type_id;
            let is_effect_child = self.ir.types[type_id as usize].is_effect_child();
            let builtin = var.builtin;
            let is_uniform = var.is_uniform;

            if is_effect_child {
                let idx = self.child_effect_map.len() as i32;
                self.child_effect_map.insert(g.var_id, idx);
                continue;
            }

            if builtin >= 0 {
                if builtin == SK_FRAGCOORD_BUILTIN {
                    let slots = self.get_variable_slots(g.var_id);
                    self.builder.store_device_xy01(slots);
                    continue;
                }
                return false;
            }

            if is_uniform {
                let uniform_range = self.get_uniform_slots(g.var_id);
                if self.should_write_trace_ops() {
                    let copy_range = self.program_slots.get_variable_slots(
                        &self.ir.types,
                        &self.ir.vars,
                        g.var_id,
                    );
                    self.builder.push_uniform(uniform_range);
                    self.pop_to_slot_range_unmasked(copy_range);
                }
                continue;
            }

            if !self.write_var_declaration(g.var_id, g.value, g.constant_value_for_var) {
                return false;
            }
        }

        !self.has_overflowed()
    }

    #[inline]
    fn call_arg_count(&self, call_expr_id: Option<ExprId>) -> usize {
        match call_expr_id {
            Some(id) => match &self.ir.exprs[id as usize].kind {
                IrExprKind::FunctionCall { args, .. } => args.len(),
                _ => 0,
            },
            None => 0,
        }
    }

    #[inline]
    fn call_arg(&self, call_expr_id: ExprId, index: usize) -> ExprId {
        match &self.ir.exprs[call_expr_id as usize].kind {
            IrExprKind::FunctionCall { args, .. } => args[index],
            _ => unreachable!(),
        }
    }

    fn write_function(
        &mut self,
        call_site_id: CallSiteId,
        func_id: FuncId,
        call_expr_id: Option<ExprId>,
    ) -> Option<SlotRange> {
        let mut func_index = -1i32;
        if self.ir.has_debug_trace {
            func_index = self.get_function_debug_info(func_id);
            debug_assert!(func_index >= 0);
            if self.should_write_trace_ops() {
                let sid = self.trace_mask_stack_id();
                self.builder.trace_enter(sid, func_index);
            }
        }

        let is_main = self.ir.funcs[func_id as usize].is_main;
        let param_count = self.ir.funcs[func_id as usize].params.len();
        let body = self.ir.funcs[func_id as usize].body;
        let arg_count = self.call_arg_count(call_expr_id);

        let mut lvalues: Vec<Option<LValue>> = Vec::new();
        let mut remapped_slot_ranges: Vec<(VarId, Option<SlotRange>)> = Vec::new();

        if is_main {
            if self.should_write_trace_ops() {
                let sid = self.trace_mask_stack_id();
                for idx in 0..param_count {
                    let param = self.ir.funcs[func_id as usize].params[idx];
                    let slots = self.get_variable_slots(param);
                    self.builder.trace_var(sid, slots);
                }
            }
        } else if let Some(cid) = call_expr_id {
            for index in 0..arg_count {
                let arg_id = self.call_arg(cid, index);
                let param_id = self.ir.funcs[func_id as usize].params[index];
                let arg_type_id = self.ir.exprs[arg_id as usize].type_id;

                if self.ir.types[arg_type_id as usize].is_effect_child() {
                    if let IrExprKind::VariableReference { var_id, .. } =
                        self.ir.exprs[arg_id as usize].kind
                    {
                        if let Some(&child_idx) = self.child_effect_map.get(&var_id) {
                            self.child_effect_map.insert(param_id, child_idx);
                        }
                    }
                    continue;
                }

                let param_is_inout = self.ir.vars[param_id as usize].is_inout;
                let param_is_out = self.ir.vars[param_id as usize].is_out;
                if param_is_inout || param_is_out {
                    let Some(mut lv) = self.make_lvalue(arg_id, false) else {
                        for item in lvalues.into_iter().flatten() {
                            item.cleanup(self);
                        }
                        return None;
                    };
                    if param_is_inout {
                        if !self.push_lvalue(&mut lv) {
                            lv.cleanup(self);
                            for item in lvalues.into_iter().flatten() {
                                item.cleanup(self);
                            }
                            return None;
                        }
                        let slots = self.get_variable_slots(param_id);
                        self.pop_to_slot_range_unmasked(slots);
                    }
                    if lvalues.is_empty() {
                        lvalues.resize_with(arg_count, || None);
                    }
                    lvalues[index] = Some(lv);
                    continue;
                }

                let read_count = self.ir.vars[param_id as usize].read_count;
                let write_count = self.ir.vars[param_id as usize].write_count;
                if read_count == 0 {
                    if self.ir.exprs[arg_id as usize].has_side_effects {
                        if !self.push_expression(arg_id, false) {
                            for item in lvalues.into_iter().flatten() {
                                item.cleanup(self);
                            }
                            return None;
                        }
                        let slots = self.ir.types[arg_type_id as usize].slot_count as i32;
                        self.discard_expression(slots);
                    }
                    continue;
                }

                if write_count == 0 {
                    if let IrExprKind::VariableReference { var_id, .. } =
                        self.ir.exprs[arg_id as usize].kind
                    {
                        if self.has_variable_slots(var_id) {
                            let var_slots = self.get_variable_slots(var_id);
                            let original =
                                self.program_slots.map_variable_to_slots(param_id, var_slots);
                            remapped_slot_ranges.push((param_id, original));
                            continue;
                        }
                    }
                }

                if !self.push_expression(arg_id, true) {
                    for item in lvalues.into_iter().flatten() {
                        item.cleanup(self);
                    }
                    return None;
                }
                let param_slots = self.get_variable_slots(param_id);
                self.pop_to_slot_range_unmasked(param_slots);
            }
        }

        let last_function_result = self.current_function_result;
        self.current_function_result = self.get_function_slots(call_site_id, func_id);
        if self.has_overflowed() {
            for item in lvalues.into_iter().flatten() {
                item.cleanup(self);
            }
            return None;
        }

        let needs_ret_mask = self.needs_return_mask(func_id);
        if needs_ret_mask {
            self.builder.enable_execution_mask_writes();
            if !is_main {
                self.builder.push_return_mask();
            }
        }

        if !self.write_statement(body) {
            for item in lvalues.into_iter().flatten() {
                item.cleanup(self);
            }
            return None;
        }

        if needs_ret_mask {
            if !is_main {
                self.builder.pop_return_mask();
            }
            self.builder.disable_execution_mask_writes();
        }

        let function_result = self.current_function_result;
        self.current_function_result = last_function_result;

        if self.should_write_trace_ops() {
            let sid = self.trace_mask_stack_id();
            self.builder.trace_exit(sid, func_index);
        }

        // Copy out- and inout-parameters back to their homes.
        for (index, opt_lv) in lvalues.iter_mut().enumerate() {
            if let Some(lv) = opt_lv {
                let param_id = self.ir.funcs[func_id as usize].params[index];
                let param_slots = self.get_variable_slots(param_id);
                self.builder.push_slots(param_slots);
                if !self.store_lvalue(lv) {
                    for item in lvalues.into_iter().flatten() {
                        item.cleanup(self);
                    }
                    return None;
                }
                let param_type_id = self.ir.vars[param_id as usize].type_id;
                let slot_count = self.ir.types[param_type_id as usize].slot_count as i32;
                self.discard_expression(slot_count);
            }
        }

        for (var_id, orig) in remapped_slot_ranges {
            if let Some(range) = orig {
                self.program_slots.map_variable_to_slots(var_id, range);
            } else {
                self.program_slots.unmap_variable_slots(var_id);
            }
        }

        if let Some(cid) = call_expr_id {
            for index in 0..arg_count {
                let arg_id = self.call_arg(cid, index);
                let arg_type_id = self.ir.exprs[arg_id as usize].type_id;
                if self.ir.types[arg_type_id as usize].is_effect_child() {
                    let param_id = self.ir.funcs[func_id as usize].params[index];
                    self.child_effect_map.remove(&param_id);
                }
            }
        }

        // Match C++ `~TArray<unique_ptr<LValue>>` forward destruction order.
        for item in lvalues.into_iter().flatten() {
            item.cleanup(self);
        }

        Some(function_result)
    }

    // ---- Statements ----

    fn write_statement(&mut self, stmt_id: StmtId) -> bool {
        if self.has_overflowed() {
            return false;
        }
        let pos = self.ir.stmts[stmt_id as usize].pos;
        match &self.ir.stmts[stmt_id as usize].kind {
            IrStmtKind::Block { .. } | IrStmtKind::For { .. } => {}
            _ => self.emit_trace_line(pos),
        }

        match &self.ir.stmts[stmt_id as usize].kind {
            IrStmtKind::Block { block_kind, .. } => {
                let block_kind = *block_kind;
                self.write_block(pos, block_kind, stmt_id)
            }
            IrStmtKind::Break => self.write_break_statement(),
            IrStmtKind::Continue => self.write_continue_statement(),
            IrStmtKind::Do {
                stmt,
                test,
                has_continue,
            } => {
                let (stmt, test, has_continue) = (*stmt, *test, *has_continue);
                self.write_do_statement(stmt, test, has_continue)
            }
            IrStmtKind::Expression { expr } => {
                let expr = *expr;
                self.write_expression_statement(expr)
            }
            IrStmtKind::For {
                initializer,
                test,
                next,
                stmt,
                unroll_count,
                has_continue,
                has_break,
                has_return,
            } => {
                let (
                    initializer,
                    test,
                    next,
                    stmt,
                    unroll_count,
                    has_continue,
                    has_break,
                    has_return,
                ) = (
                    *initializer,
                    *test,
                    *next,
                    *stmt,
                    *unroll_count,
                    *has_continue,
                    *has_break,
                    *has_return,
                );
                self.write_for_statement(
                    pos,
                    initializer,
                    test,
                    next,
                    stmt,
                    unroll_count,
                    has_continue,
                    has_break,
                    has_return,
                )
            }
            IrStmtKind::If {
                test,
                if_true,
                if_false,
            } => {
                let (test, if_true, if_false) = (*test, *if_true, *if_false);
                self.write_if_statement(test, if_true, if_false)
            }
            IrStmtKind::Nop => true,
            IrStmtKind::Return { expr } => {
                let expr = *expr;
                self.write_return_statement(expr)
            }
            IrStmtKind::Switch { value, .. } => {
                let value = *value;
                self.write_switch_statement(value, stmt_id)
            }
            IrStmtKind::VarDeclaration {
                var_id,
                value,
                constant_value_for_var,
            } => {
                let (var_id, value, constant_value_for_var) =
                    (*var_id, *value, *constant_value_for_var);
                self.write_var_declaration(var_id, value, constant_value_for_var)
            }
            IrStmtKind::Unsupported => false,
        }
    }

    fn write_block(&mut self, pos: IrPos, block_kind: BlockKind, stmt_id: StmtId) -> bool {
        if block_kind == BlockKind::CompoundStatement {
            self.emit_trace_line(pos);
            self.inside_compound_statement += 1;
        } else {
            self.push_trace_scope_mask();
            self.emit_trace_scope(1);
        }

        let child_count = match &self.ir.stmts[stmt_id as usize].kind {
            IrStmtKind::Block { children, .. } => children.len(),
            _ => 0,
        };
        for i in 0..child_count {
            let child = match &self.ir.stmts[stmt_id as usize].kind {
                IrStmtKind::Block { children, .. } => children[i],
                _ => unreachable!(),
            };
            if !self.write_statement(child) {
                return false;
            }
        }

        if block_kind == BlockKind::CompoundStatement {
            self.inside_compound_statement -= 1;
        } else {
            self.emit_trace_scope(-1);
            self.discard_trace_scope_mask();
        }
        true
    }

    fn write_break_statement(&mut self) -> bool {
        self.builder
            .branch_if_all_lanes_active(self.current_break_target);
        self.builder.mask_off_loop_mask();
        true
    }

    fn write_continue_statement(&mut self) -> bool {
        let stack_id = self
            .current_continue_mask_stack
            .expect("continue outside loop");
        self.builder.continue_op(stack_id);
        true
    }

    fn write_do_statement(&mut self, stmt: StmtId, test: ExprId, has_continue: bool) -> bool {
        let break_target = self.builder.next_label_id();
        let prev_break_target = self.current_break_target;
        self.current_break_target = break_target;

        self.builder.enable_execution_mask_writes();
        self.builder.push_loop_mask();

        let prev_continue = self.current_continue_mask_stack;
        let continue_stack = if has_continue {
            let id = self.create_stack();
            self.current_continue_mask_stack = Some(id);
            Some(id)
        } else {
            None
        };

        let label_id = self.builder.next_label_id();
        self.builder.label(label_id);

        if let Some(cid) = continue_stack {
            let prev = self.enter_stack(cid);
            self.builder.push_constant_i(0, 1);
            self.exit_stack(cid, prev);
        }

        if !self.write_statement(stmt) {
            if let Some(cid) = continue_stack {
                self.current_continue_mask_stack = prev_continue;
                self.recycle_stack(cid);
            }
            self.current_break_target = prev_break_target;
            return false;
        }

        if let Some(cid) = continue_stack {
            let prev = self.enter_stack(cid);
            self.builder.pop_and_reenable_loop_mask();
            self.exit_stack(cid, prev);
        }

        let test_pos = self.ir.exprs[test as usize].pos;
        self.emit_trace_line(test_pos);

        if !self.push_expression(test, true) {
            if let Some(cid) = continue_stack {
                self.current_continue_mask_stack = prev_continue;
                self.recycle_stack(cid);
            }
            self.current_break_target = prev_break_target;
            return false;
        }

        self.builder.merge_loop_mask();
        self.discard_expression(1);
        self.builder.branch_if_any_lanes_active(label_id);
        self.builder.label(break_target);
        self.builder.pop_loop_mask();
        self.builder.disable_execution_mask_writes();

        if let Some(cid) = continue_stack {
            self.current_continue_mask_stack = prev_continue;
            self.recycle_stack(cid);
        }
        self.current_break_target = prev_break_target;
        true
    }

    fn write_maskless_for_statement(
        &mut self,
        pos: IrPos,
        initializer: StmtId,
        test: ExprId,
        next: ExprId,
        stmt: StmtId,
        unroll_count: i32,
    ) -> bool {
        self.push_trace_scope_mask();
        self.emit_trace_scope(1);

        let loop_exit_id = self.builder.next_label_id();
        let loop_body_id = self.builder.next_label_id();
        self.builder.branch_if_no_lanes_active(loop_exit_id);

        if !self.write_statement(initializer) {
            return false;
        }

        self.builder.label(loop_body_id);

        if !self.write_statement(stmt) {
            return false;
        }

        let next_pos = self.ir.exprs[next as usize].pos;
        let _ = pos;
        self.emit_trace_line(next_pos);

        if unroll_count > 1 {
            if !self.push_expression(next, false) {
                return false;
            }
            let next_type_id = self.ir.exprs[next as usize].type_id;
            let next_slots = self.ir.types[next_type_id as usize].slot_count as i32;
            self.discard_expression(next_slots);

            if !self.push_expression(test, true) {
                return false;
            }
            self.builder
                .branch_if_no_active_lanes_on_stack_top_equal(0, loop_body_id);
            self.discard_expression(1);
        }

        self.builder.label(loop_exit_id);
        self.emit_trace_scope(-1);
        self.discard_trace_scope_mask();
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn write_for_statement(
        &mut self,
        pos: IrPos,
        initializer: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        stmt: StmtId,
        unroll_count: Option<i32>,
        has_continue: bool,
        has_break: bool,
        has_return: bool,
    ) -> bool {
        if unroll_count == Some(0) {
            return true;
        }

        if !has_continue && !has_break && !has_return {
            if let (Some(count), Some(init), Some(t), Some(n)) =
                (unroll_count, initializer, test, next)
            {
                return self.write_maskless_for_statement(pos, init, t, n, stmt, count);
            }
        }

        self.push_trace_scope_mask();
        self.emit_trace_scope(1);

        let break_target = self.builder.next_label_id();
        let prev_break_target = self.current_break_target;
        self.current_break_target = break_target;

        if let Some(init) = initializer {
            if !self.write_statement(init) {
                self.current_break_target = prev_break_target;
                return false;
            }
        } else {
            self.emit_trace_line(pos);
        }

        let prev_continue = self.current_continue_mask_stack;
        let continue_stack = if has_continue {
            let id = self.create_stack();
            self.current_continue_mask_stack = Some(id);
            Some(id)
        } else {
            None
        };

        self.builder.enable_execution_mask_writes();
        self.builder.push_loop_mask();

        let loop_test_id = self.builder.next_label_id();
        let loop_body_id = self.builder.next_label_id();

        self.builder.jump(loop_test_id);
        self.builder.label(loop_body_id);

        if let Some(cid) = continue_stack {
            let prev = self.enter_stack(cid);
            self.builder.push_constant_i(0, 1);
            self.exit_stack(cid, prev);
        }

        if !self.write_statement(stmt) {
            if let Some(cid) = continue_stack {
                self.current_continue_mask_stack = prev_continue;
                self.recycle_stack(cid);
            }
            self.current_break_target = prev_break_target;
            return false;
        }

        if let Some(cid) = continue_stack {
            let prev = self.enter_stack(cid);
            self.builder.pop_and_reenable_loop_mask();
            self.exit_stack(cid, prev);
        }

        if let Some(n) = next {
            let npos = self.ir.exprs[n as usize].pos;
            self.emit_trace_line(npos);
        } else if let Some(t) = test {
            let tpos = self.ir.exprs[t as usize].pos;
            self.emit_trace_line(tpos);
        } else {
            self.emit_trace_line(pos);
        }

        if let Some(n) = next {
            if !self.push_expression(n, false) {
                if let Some(cid) = continue_stack {
                    self.current_continue_mask_stack = prev_continue;
                    self.recycle_stack(cid);
                }
                self.current_break_target = prev_break_target;
                return false;
            }
            let n_type = self.ir.exprs[n as usize].type_id;
            let n_slots = self.ir.types[n_type as usize].slot_count as i32;
            self.discard_expression(n_slots);
        }

        self.builder.label(loop_test_id);
        if let Some(t) = test {
            if !self.push_expression(t, true) {
                if let Some(cid) = continue_stack {
                    self.current_continue_mask_stack = prev_continue;
                    self.recycle_stack(cid);
                }
                self.current_break_target = prev_break_target;
                return false;
            }
            self.builder.merge_loop_mask();
            self.discard_expression(1);
        }

        self.builder.branch_if_any_lanes_active(loop_body_id);
        self.builder.label(break_target);
        self.builder.pop_loop_mask();
        self.builder.disable_execution_mask_writes();

        self.emit_trace_scope(-1);
        self.discard_trace_scope_mask();

        if let Some(cid) = continue_stack {
            self.current_continue_mask_stack = prev_continue;
            self.recycle_stack(cid);
        }
        self.current_break_target = prev_break_target;
        true
    }

    fn write_expression_statement(&mut self, expr_id: ExprId) -> bool {
        if !self.push_expression(expr_id, false) {
            return false;
        }
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        let slots = self.ir.types[type_id as usize].slot_count as i32;
        self.discard_expression(slots);
        true
    }

    fn write_dynamically_uniform_if_statement(
        &mut self,
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
    ) -> bool {
        let false_label_id = self.builder.next_label_id();
        let exit_label_id = self.builder.next_label_id();

        if !self.push_expression(test, true) {
            return false;
        }
        self.builder
            .branch_if_no_active_lanes_on_stack_top_equal(!0, false_label_id);

        if !self.write_statement(if_true) {
            return false;
        }

        if let Some(false_stmt) = if_false {
            self.builder.jump(exit_label_id);
            self.builder.label(false_label_id);
            if !self.write_statement(false_stmt) {
                return false;
            }
            self.builder.label(exit_label_id);
        } else {
            self.builder.label(false_label_id);
        }

        self.discard_expression(1);
        true
    }

    fn write_if_statement(
        &mut self,
        test: ExprId,
        if_true: StmtId,
        if_false: Option<StmtId>,
    ) -> bool {
        if self.ir.exprs[test as usize].is_dynamically_uniform {
            return self.write_dynamically_uniform_if_statement(test, if_true, if_false);
        }

        self.builder.enable_execution_mask_writes();
        self.builder.push_condition_mask();

        if !self.push_expression(test, true) {
            return false;
        }

        self.builder.merge_condition_mask();
        if !self.write_statement(if_true) {
            return false;
        }

        if let Some(false_stmt) = if_false {
            self.builder.merge_inv_condition_mask();
            if !self.write_statement(false_stmt) {
                return false;
            }
        }

        self.discard_expression(1);
        self.builder.pop_condition_mask();
        self.builder.disable_execution_mask_writes();
        true
    }

    fn write_return_statement(&mut self, expr: Option<ExprId>) -> bool {
        let cur_func = self.current_function.expect("return outside function");
        if let Some(expr_id) = expr {
            if !self.push_expression(expr_id, true) {
                return false;
            }
            if self.needs_function_result_slots(cur_func) {
                let res = self.current_function_result;
                self.pop_to_slot_range(res);
            }
        }
        if self.builder.execution_mask_writes_are_enabled() && self.needs_return_mask(cur_func) {
            self.builder.mask_off_return_mask();
        }
        true
    }

    fn write_switch_statement(&mut self, value: ExprId, stmt_id: StmtId) -> bool {
        let break_target = self.builder.next_label_id();
        let prev_break_target = self.current_break_target;
        self.current_break_target = break_target;

        self.builder.enable_execution_mask_writes();
        self.builder.push_loop_mask();

        if !self.push_expression(value, true) {
            self.current_break_target = prev_break_target;
            return false;
        }
        self.builder.push_loop_mask();
        self.builder.mask_off_loop_mask();

        let mut found_default_case = false;
        let case_count = match &self.ir.stmts[stmt_id as usize].kind {
            IrStmtKind::Switch { cases, .. } => cases.len(),
            _ => 0,
        };
        let last_idx = case_count.saturating_sub(1);
        for i in 0..case_count {
            let sc = match &self.ir.stmts[stmt_id as usize].kind {
                IrStmtKind::Switch { cases, .. } => cases[i],
                _ => unreachable!(),
            };
            let skip_label_id = self.builder.next_label_id();
            if sc.is_default {
                found_default_case = true;
                if i != last_idx {
                    self.current_break_target = prev_break_target;
                    return false;
                }
                self.builder.pop_and_reenable_loop_mask();
                self.builder.branch_if_no_lanes_active(skip_label_id);
                if !self.write_statement(sc.stmt) {
                    self.current_break_target = prev_break_target;
                    return false;
                }
            } else {
                self.builder.case_op(sc.value);
                self.builder.branch_if_no_lanes_active(skip_label_id);
                if !self.write_statement(sc.stmt) {
                    self.current_break_target = prev_break_target;
                    return false;
                }
            }
            self.builder.label(skip_label_id);
        }

        self.discard_expression(if found_default_case { 1 } else { 2 });
        self.builder.label(break_target);
        self.builder.pop_loop_mask();
        self.builder.disable_execution_mask_writes();
        self.current_break_target = prev_break_target;
        true
    }

    fn write_immutable_var_declaration(
        &mut self,
        var_id: VarId,
        constant_value_for_var: Option<ExprId>,
    ) -> bool {
        if self.should_write_trace_ops() {
            return false;
        }
        if self.ir.vars[var_id as usize].write_count != 1 {
            return false;
        }
        let Some(init_expr_id) = constant_value_for_var else {
            return false;
        };
        let Some(immutable_values) = self.ir.exprs[init_expr_id as usize]
            .immutable_bits
            .as_deref()
        else {
            return false;
        };

        self.immutable_variables.insert(var_id);
        self.immutable_var_bits.insert(var_id, init_expr_id);

        if let Some(preexisting) =
            Self::find_preexisting_immutable_data_inner(&self.immutable_slot_map, immutable_values)
        {
            self.immutable_slots
                .map_variable_to_slots(var_id, preexisting);
        } else {
            debug_assert!(!self.ir.vars[var_id as usize].is_uniform);
            let slots =
                self.immutable_slots
                    .get_variable_slots(&self.ir.types, &self.ir.vars, var_id);
            Self::store_immutable_value_to_slots_inner(
                &mut self.immutable_slot_map,
                &mut self.builder,
                immutable_values,
                slots,
            );
        }
        true
    }

    fn write_var_declaration(
        &mut self,
        var_id: VarId,
        value: Option<ExprId>,
        constant_value_for_var: Option<ExprId>,
    ) -> bool {
        if let Some(val_id) = value {
            if self.write_immutable_var_declaration(var_id, constant_value_for_var) {
                return true;
            }
            if !self.push_expression(val_id, true) {
                return false;
            }
            let slots = self.get_variable_slots(var_id);
            self.pop_to_slot_range_unmasked(slots);
        } else {
            let slots = self.get_variable_slots(var_id);
            self.zero_slot_range_unmasked(slots);
        }
        true
    }

    // ---- Expressions ----

    fn push_expression(&mut self, expr_id: ExprId, uses_result: bool) -> bool {
        match &self.ir.exprs[expr_id as usize].kind {
            IrExprKind::Binary { left, op, right } => {
                let (left, op, right) = (*left, *op, *right);
                self.push_binary_expression(left, op, right)
            }
            IrExprKind::ChildCall { child_var_id, args } => {
                let child_var_id = *child_var_id;
                let arg0 = args[0];
                let arg1 = args.get(1).copied();
                self.push_child_call(child_var_id, arg0, arg1)
            }
            IrExprKind::ConstructorCompound { .. } => self.push_constructor_compound(expr_id),
            IrExprKind::ConstructorCast { arg } => {
                let arg = *arg;
                self.push_constructor_cast(expr_id, arg)
            }
            IrExprKind::ConstructorDiagonalMatrix { arg } => {
                let arg = *arg;
                self.push_constructor_diagonal_matrix(expr_id, arg)
            }
            IrExprKind::ConstructorMatrixResize { arg } => {
                let arg = *arg;
                self.push_constructor_matrix_resize(expr_id, arg)
            }
            IrExprKind::ConstructorSplat { arg } => {
                let arg = *arg;
                self.push_constructor_splat(expr_id, arg)
            }
            IrExprKind::Empty => true,
            IrExprKind::FieldAccess { .. } => self.push_field_access(expr_id),
            IrExprKind::FunctionCall {
                is_intrinsic,
                intrinsic_kind,
                func_id,
                call_site_id,
                ..
            } => {
                let (is_intrinsic, intrinsic_kind, func_id, call_site_id) =
                    (*is_intrinsic, *intrinsic_kind, *func_id, *call_site_id);
                self.push_function_call(is_intrinsic, intrinsic_kind, func_id, call_site_id, expr_id)
            }
            IrExprKind::Index { .. } => self.push_index_expression(expr_id),
            IrExprKind::Literal { value_bits } => {
                let value_bits = *value_bits;
                self.builder.push_constant_i(value_bits, 1);
                true
            }
            IrExprKind::Prefix { op, operand } => {
                let (op, operand) = (*op, *operand);
                self.push_prefix_expression(op, operand)
            }
            IrExprKind::Postfix { op, operand } => {
                let (op, operand) = (*op, *operand);
                self.push_postfix_expression(expr_id, op, operand, uses_result)
            }
            IrExprKind::Swizzle { base, components } => {
                let base = *base;
                let mut comps = [0i8; 4];
                let comp_len = components.len();
                debug_assert!(comp_len <= 4);
                comps[..comp_len].copy_from_slice(components);
                self.push_swizzle(base, &comps[..comp_len])
            }
            IrExprKind::Ternary {
                test,
                if_true,
                if_false,
            } => {
                let (test, if_true, if_false) = (*test, *if_true, *if_false);
                self.push_ternary_expression(test, if_true, if_false)
            }
            IrExprKind::VariableReference {
                var_id,
                constant_value_expr,
            } => {
                let (var_id, constant_value_expr) = (*var_id, *constant_value_expr);
                self.push_variable_reference(expr_id, var_id, constant_value_expr)
            }
            IrExprKind::Unsupported => false,
        }
    }

    fn push_lvalue_or_expression(&mut self, lvalue: Option<&mut LValue>, expr_id: ExprId) -> bool {
        match lvalue {
            Some(lv) => self.push_lvalue(lv),
            None => self.push_expression(expr_id, true),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push_matrix_multiply(
        &mut self,
        mut lvalue: Option<&mut LValue>,
        left: ExprId,
        right: ExprId,
        left_cols: i32,
        left_rows: i32,
        right_cols: i32,
        right_rows: i32,
    ) -> bool {
        self.builder.pad_stack(right_cols * left_rows);
        if !self.push_lvalue_or_expression(lvalue.as_deref_mut(), left)
            || !self.push_expression(right, true)
        {
            return false;
        }
        self.builder
            .matrix_multiply(left_cols, left_rows, right_cols, right_rows);
        match lvalue {
            Some(lv) => self.store_lvalue(lv),
            None => true,
        }
    }

    fn push_structured_comparison(
        &mut self,
        left_root: &mut LValue,
        left_offset: i32,
        op: OperatorKind,
        right_root: &mut LValue,
        right_offset: i32,
        type_id: TypeId,
    ) -> bool {
        let (is_struct, is_array, columns, slot_count, component_type_id, field_count) = {
            let ty = &self.ir.types[type_id as usize];
            (
                ty.is_struct(),
                ty.is_array(),
                ty.columns,
                ty.slot_count,
                ty.component_type_id,
                ty.fields.len(),
            )
        };
        if is_struct {
            let mut current_slot = 0;
            for field_idx in 0..field_count {
                let field_type_id = self.ir.types[type_id as usize].fields[field_idx].type_id;
                let field_slots = self.ir.types[field_type_id as usize].slot_count as i32;
                if !self.push_structured_comparison(
                    left_root,
                    left_offset + current_slot,
                    op,
                    right_root,
                    right_offset + current_slot,
                    field_type_id,
                ) {
                    return false;
                }
                current_slot += field_slots;
            }
            self.fold_comparison_op(op, field_count as i32);
            return true;
        }

        if is_array {
            let indexed_type_id = component_type_id;
            let indexed_ty = &self.ir.types[indexed_type_id as usize];
            if indexed_ty.number_kind == NumberKind::Nonnumeric {
                let indexed_slots = indexed_ty.slot_count as i32;
                let mut current_slot = 0;
                for _ in 0..columns {
                    if !self.push_structured_comparison(
                        left_root,
                        left_offset + current_slot,
                        op,
                        right_root,
                        right_offset + current_slot,
                        indexed_type_id,
                    ) {
                        return false;
                    }
                    current_slot += indexed_slots;
                }
                self.fold_comparison_op(op, columns);
                return true;
            }
        }

        let num_slots = slot_count as i32;
        if !push_lvalue_slice(self, left_root, left_offset, num_slots)
            || !push_lvalue_slice(self, right_root, right_offset, num_slots)
        {
            return false;
        }
        match op {
            OperatorKind::EQEQ => {
                if !self.binary_op(type_id, K_EQUAL_OPS) {
                    return false;
                }
            }
            OperatorKind::NEQ => {
                if !self.binary_op(type_id, K_NOT_EQUAL_OPS) {
                    return false;
                }
            }
            _ => debug_assert!(false, "comparison only allows == and !="),
        }
        self.fold_comparison_op(op, num_slots);
        true
    }

    fn push_binary_expression(&mut self, left: ExprId, mut op: OperatorKind, right: ExprId) -> bool {
        match op {
            OperatorKind::GT => return self.push_binary_expression(right, OperatorKind::LT, left),
            OperatorKind::GTEQ => {
                return self.push_binary_expression(right, OperatorKind::LTEQ, left);
            }
            OperatorKind::EQEQ | OperatorKind::NEQ => {
                let left_type_id = self.ir.exprs[left as usize].type_id;
                if self.ir.types[left_type_id as usize].is_struct()
                    || self.ir.types[left_type_id as usize].is_array()
                {
                    let Some(mut lv_left) = self.make_lvalue(left, true) else {
                        return false;
                    };
                    let Some(mut lv_right) = self.make_lvalue(right, true) else {
                        lv_left.cleanup(self);
                        return false;
                    };
                    let ok = self.push_structured_comparison(
                        &mut lv_left,
                        0,
                        op,
                        &mut lv_right,
                        0,
                        left_type_id,
                    );
                    // Destroy in C++ reverse declaration order: lv_right, then lv_left.
                    lv_right.cleanup(self);
                    lv_left.cleanup(self);
                    return ok;
                }
                if self.ir.exprs[left as usize].has_constant_value
                    && !self.ir.exprs[right as usize].has_constant_value
                {
                    return self.push_binary_expression(right, op, left);
                }
            }
            OperatorKind::PLUS
            | OperatorKind::STAR
            | OperatorKind::BITWISEAND
            | OperatorKind::BITWISEXOR
            | OperatorKind::LOGICALXOR => {
                if self.ir.exprs[left as usize].has_constant_value
                    && !self.ir.exprs[right as usize].has_constant_value
                {
                    return self.push_binary_expression(right, op, left);
                }
            }
            OperatorKind::COMMA => {
                if self.ir.exprs[left as usize].has_side_effects {
                    if !self.push_expression(left, false) {
                        return false;
                    }
                    let lt = self.ir.exprs[left as usize].type_id;
                    let slots = self.ir.types[lt as usize].slot_count as i32;
                    self.discard_expression(slots);
                }
                return self.push_expression(right, true);
            }
            _ => {}
        }

        let left_type_id = self.ir.exprs[left as usize].type_id;
        let right_type_id = self.ir.exprs[right as usize].type_id;
        let mut vectorize_left = false;
        let mut vectorize_right = false;

        if left_type_id != right_type_id {
            let l_ty = &self.ir.types[left_type_id as usize];
            let r_ty = &self.ir.types[right_type_id as usize];
            if l_ty.component_number_kind != r_ty.component_number_kind {
                return false;
            }
            if l_ty.is_scalar() && (r_ty.is_vector() || r_ty.is_matrix()) {
                vectorize_left = true;
            } else if (l_ty.is_vector() || l_ty.is_matrix()) && r_ty.is_scalar() {
                vectorize_right = true;
            }
        }

        let type_id = if vectorize_left {
            right_type_id
        } else {
            left_type_id
        };

        let mut lvalue: Option<LValue> = None;
        if op.is_assignment() {
            let Some(mut lv) = self.make_lvalue(left, false) else {
                return false;
            };
            if op == OperatorKind::EQ {
                let ok = self.push_expression(right, true) && self.store_lvalue(&mut lv);
                lv.cleanup(self);
                return ok;
            }
            lvalue = Some(lv);
            op = op.remove_assignment();
        }

        if op == OperatorKind::STAR {
            let l_ty = &self.ir.types[left_type_id as usize];
            let r_ty = &self.ir.types[right_type_id as usize];
            let (lc, lr, rc, rr) = (l_ty.columns, l_ty.rows, r_ty.columns, r_ty.rows);
            let mat_dims = if l_ty.is_matrix() && r_ty.is_matrix() {
                Some((lc, lr, rc, rr))
            } else if l_ty.is_vector() && r_ty.is_matrix() {
                Some((lc, 1, rc, rr))
            } else if l_ty.is_matrix() && r_ty.is_vector() {
                Some((lc, lr, 1, rc))
            } else {
                None
            };
            if let Some((a, b, c, d)) = mat_dims {
                let ok = self.push_matrix_multiply(lvalue.as_mut(), left, right, a, b, c, d);
                if let Some(lv) = lvalue {
                    lv.cleanup(self);
                }
                return ok;
            }
        }

        if !vectorize_left && !vectorize_right && type_id != right_type_id {
            if let Some(lv) = lvalue {
                lv.cleanup(self);
            }
            return false;
        }

        match op {
            OperatorKind::LOGICALAND => {
                if self.ir.exprs[right as usize].has_side_effects {
                    if let Some(lv) = lvalue {
                        lv.cleanup(self);
                    }
                    let false_lit = self.synth_literal(IrPos::default(), 0.0, right_type_id);
                    return self.push_ternary_expression(left, right, false_lit);
                }
            }
            OperatorKind::LOGICALOR => {
                if self.ir.exprs[right as usize].has_side_effects {
                    if let Some(lv) = lvalue {
                        lv.cleanup(self);
                    }
                    let true_lit = self.synth_literal(IrPos::default(), 1.0, right_type_id);
                    return self.push_ternary_expression(left, true_lit, right);
                }
            }
            _ => {}
        }

        if !self.push_lvalue_or_expression(lvalue.as_mut(), left) {
            if let Some(lv) = lvalue {
                lv.cleanup(self);
            }
            return false;
        }
        if vectorize_left {
            let rslots = self.ir.types[right_type_id as usize].slot_count as i32;
            self.builder.push_duplicates(rslots - 1);
        }
        if !self.push_expression(right, true) {
            if let Some(lv) = lvalue {
                lv.cleanup(self);
            }
            return false;
        }
        if vectorize_right {
            let lslots = self.ir.types[left_type_id as usize].slot_count as i32;
            self.builder.push_duplicates(lslots - 1);
        }

        let slot_count = self.ir.types[type_id as usize].slot_count as i32;
        let op_ok = match op {
            OperatorKind::PLUS => self.binary_op(type_id, K_ADD_OPS),
            OperatorKind::MINUS => self.binary_op(type_id, K_SUBTRACT_OPS),
            OperatorKind::STAR => self.binary_op(type_id, K_MULTIPLY_OPS),
            OperatorKind::SLASH => self.binary_op(type_id, K_DIVIDE_OPS),
            OperatorKind::LT | OperatorKind::GT => self.binary_op(type_id, K_LESS_THAN_OPS),
            OperatorKind::LTEQ | OperatorKind::GTEQ => {
                self.binary_op(type_id, K_LESS_THAN_EQUAL_OPS)
            }
            OperatorKind::EQEQ => {
                let ok = self.binary_op(type_id, K_EQUAL_OPS);
                if ok {
                    self.fold_comparison_op(op, slot_count);
                }
                ok
            }
            OperatorKind::NEQ => {
                let ok = self.binary_op(type_id, K_NOT_EQUAL_OPS);
                if ok {
                    self.fold_comparison_op(op, slot_count);
                }
                ok
            }
            OperatorKind::LOGICALAND | OperatorKind::BITWISEAND => {
                self.builder
                    .binary_op(BuilderOp::bitwise_and_n_ints, slot_count);
                true
            }
            OperatorKind::LOGICALOR | OperatorKind::BITWISEOR => {
                self.builder
                    .binary_op(BuilderOp::bitwise_or_n_ints, slot_count);
                true
            }
            OperatorKind::LOGICALXOR | OperatorKind::BITWISEXOR => {
                self.builder
                    .binary_op(BuilderOp::bitwise_xor_n_ints, slot_count);
                true
            }
            _ => false,
        };

        let result = if !op_ok {
            false
        } else if let Some(ref mut lv) = lvalue {
            self.store_lvalue(lv)
        } else {
            true
        };
        if let Some(lv) = lvalue {
            lv.cleanup(self);
        }
        result
    }

    fn push_constructor_compound(&mut self, expr_id: ExprId) -> bool {
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        if self.ir.types[type_id as usize].slot_count > 1 && self.push_immutable_data(expr_id) {
            return true;
        }
        let arg_count = match &self.ir.exprs[expr_id as usize].kind {
            IrExprKind::ConstructorCompound { args } => args.len(),
            _ => 0,
        };
        for i in 0..arg_count {
            let arg = match &self.ir.exprs[expr_id as usize].kind {
                IrExprKind::ConstructorCompound { args } => args[i],
                _ => unreachable!(),
            };
            if !self.push_expression(arg, true) {
                return false;
            }
        }
        true
    }

    fn push_child_call(&mut self, child_var_id: VarId, arg0: ExprId, arg1: Option<ExprId>) -> bool {
        let child_idx = *self
            .child_effect_map
            .get(&child_var_id)
            .expect("missing child effect index");

        if !self.push_expression(arg0, true) {
            return false;
        }

        let child_type_id = self.ir.vars[child_var_id as usize].type_id;
        match self.ir.types[child_type_id as usize].type_kind {
            TypeKind::Shader => {
                self.builder.pad_stack(2);
                self.builder.exchange_src();
                self.builder.invoke_shader(child_idx);
            }
            TypeKind::ColorFilter => {
                self.builder.exchange_src();
                self.builder.invoke_color_filter(child_idx);
            }
            TypeKind::Blender => {
                let Some(arg1) = arg1 else {
                    return false;
                };
                if !self.push_expression(arg1, true) {
                    return false;
                }
                self.builder.pop_dst_rgba();
                self.builder.exchange_src();
                self.builder.invoke_blender(child_idx);
            }
            _ => return false,
        }

        self.builder.exchange_src();
        true
    }

    fn push_constructor_cast(&mut self, expr_id: ExprId, inner_id: ExprId) -> bool {
        if !self.push_expression(inner_id, true) {
            return false;
        }
        let inner_type_id = self.ir.exprs[inner_id as usize].type_id;
        let outer_type_id = self.ir.exprs[expr_id as usize].type_id;
        let inner_kind = self.ir.types[inner_type_id as usize].component_number_kind;
        let outer_kind = self.ir.types[outer_type_id as usize].component_number_kind;
        let slot_count = self.ir.types[outer_type_id as usize].slot_count as i32;

        if inner_kind == outer_kind {
            return true;
        }

        match inner_kind {
            NumberKind::Signed => {
                if outer_kind == NumberKind::Unsigned {
                    return true;
                }
                if outer_kind == NumberKind::Float {
                    self.builder
                        .unary_op(BuilderOp::cast_to_float_from_int, slot_count);
                    return true;
                }
            }
            NumberKind::Unsigned => {
                if outer_kind == NumberKind::Signed {
                    return true;
                }
                if outer_kind == NumberKind::Float {
                    self.builder
                        .unary_op(BuilderOp::cast_to_float_from_uint, slot_count);
                    return true;
                }
            }
            NumberKind::Boolean => {
                if outer_kind == NumberKind::Float {
                    self.builder.push_constant_f(1.0);
                } else if outer_kind == NumberKind::Signed || outer_kind == NumberKind::Unsigned {
                    self.builder.push_constant_i(1, 1);
                } else {
                    return false;
                }
                self.builder.push_duplicates(slot_count - 1);
                self.builder
                    .binary_op(BuilderOp::bitwise_and_n_ints, slot_count);
                return true;
            }
            NumberKind::Float => {
                if outer_kind == NumberKind::Signed {
                    self.builder
                        .unary_op(BuilderOp::cast_to_int_from_float, slot_count);
                    return true;
                }
                if outer_kind == NumberKind::Unsigned {
                    self.builder
                        .unary_op(BuilderOp::cast_to_uint_from_float, slot_count);
                    return true;
                }
            }
            NumberKind::Nonnumeric => {}
        }

        if outer_kind == NumberKind::Boolean {
            self.builder.push_zeros(slot_count);
            return self.binary_op(inner_type_id, K_NOT_EQUAL_OPS);
        }
        false
    }

    fn push_constructor_diagonal_matrix(&mut self, expr_id: ExprId, arg_id: ExprId) -> bool {
        if self.push_immutable_data(expr_id) {
            return true;
        }
        self.builder.push_zeros(1);
        if !self.push_expression(arg_id, true) {
            return false;
        }
        let ty = &self.ir.types[self.ir.exprs[expr_id as usize].type_id as usize];
        self.builder.diagonal_matrix(ty.columns, ty.rows);
        true
    }

    fn push_constructor_matrix_resize(&mut self, expr_id: ExprId, arg_id: ExprId) -> bool {
        if !self.push_expression(arg_id, true) {
            return false;
        }
        let arg_ty = &self.ir.types[self.ir.exprs[arg_id as usize].type_id as usize];
        let out_ty = &self.ir.types[self.ir.exprs[expr_id as usize].type_id as usize];
        self.builder
            .matrix_resize(arg_ty.columns, arg_ty.rows, out_ty.columns, out_ty.rows);
        true
    }

    fn push_constructor_splat(&mut self, expr_id: ExprId, arg_id: ExprId) -> bool {
        if !self.push_expression(arg_id, true) {
            return false;
        }
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        let slots = self.ir.types[type_id as usize].slot_count as i32;
        self.builder.push_duplicates(slots - 1);
        true
    }

    fn push_field_access(&mut self, expr_id: ExprId) -> bool {
        let Some(mut lv) = self.make_lvalue(expr_id, true) else {
            return false;
        };
        let ok = self.push_lvalue(&mut lv);
        lv.cleanup(self);
        ok
    }

    fn push_function_call(
        &mut self,
        is_intrinsic: bool,
        intrinsic_kind: IntrinsicKind,
        func_id: Option<FuncId>,
        call_site_id: CallSiteId,
        call_expr_id: ExprId,
    ) -> bool {
        if is_intrinsic {
            let (len, a0, a1, a2) = match &self.ir.exprs[call_expr_id as usize].kind {
                IrExprKind::FunctionCall { args, .. } => (
                    args.len(),
                    args.first().copied().unwrap_or(0),
                    args.get(1).copied().unwrap_or(0),
                    args.get(2).copied().unwrap_or(0),
                ),
                _ => (0, 0, 0, 0),
            };
            return match len {
                1 => self.push_intrinsic_1(intrinsic_kind, a0),
                2 => self.push_intrinsic_2(intrinsic_kind, a0, a1),
                3 => self.push_intrinsic_3(intrinsic_kind, a0, a1, a2),
                _ => false,
            };
        }

        let Some(target_func) = func_id else {
            return false;
        };
        let last_func = self.current_function;
        self.current_function = Some(target_func);

        let skip_label_id = self.builder.next_label_id();
        self.builder.branch_if_no_lanes_active(skip_label_id);

        let Some(r) = self.write_function(call_site_id, target_func, Some(call_expr_id)) else {
            self.current_function = last_func;
            return false;
        };

        if self.needs_function_result_slots(target_func) {
            self.builder.push_slots(r);
        }

        self.current_function = last_func;
        self.builder.label(skip_label_id);
        true
    }

    fn push_index_expression(&mut self, expr_id: ExprId) -> bool {
        let Some(mut lv) = self.make_lvalue(expr_id, true) else {
            return false;
        };
        let ok = self.push_lvalue(&mut lv);
        lv.cleanup(self);
        ok
    }

    // ---- Intrinsics ----

    fn push_length_intrinsic(&mut self, slot_count: i32) -> bool {
        if slot_count == 1 {
            return self.push_abs_float_intrinsic(1);
        }
        self.builder.push_clone(slot_count, 0);
        self.builder.dot_floats(slot_count);
        self.builder.unary_op(BuilderOp::sqrt_float, 1);
        true
    }

    fn push_abs_float_intrinsic(&mut self, slots: i32) -> bool {
        self.builder.push_constant_u(0x7FFF_FFFF, slots);
        self.builder.binary_op(BuilderOp::bitwise_and_n_ints, slots);
        true
    }

    fn push_vectorized_expression(&mut self, expr_id: ExprId, vector_type_id: TypeId) -> bool {
        if !self.push_expression(expr_id, true) {
            return false;
        }
        let expr_slots = self.ir.types[self.ir.exprs[expr_id as usize].type_id as usize].slot_count;
        let vec_slots = self.ir.types[vector_type_id as usize].slot_count;
        if vec_slots > expr_slots {
            debug_assert_eq!(expr_slots, 1);
            self.builder
                .push_duplicates((vec_slots - expr_slots) as i32);
        }
        true
    }

    fn push_intrinsic_unary_typed(&mut self, ops: TypedOps, arg0: ExprId) -> bool {
        if !self.push_expression(arg0, true) {
            return false;
        }
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        self.unary_op(t0, ops)
    }

    fn push_intrinsic_unary_op(&mut self, op: BuilderOp, arg0: ExprId) -> bool {
        if !self.push_expression(arg0, true) {
            return false;
        }
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        let slots = self.ir.types[t0 as usize].slot_count as i32;
        self.builder.unary_op(op, slots);
        true
    }

    fn push_intrinsic_binary_typed(&mut self, ops: TypedOps, arg0: ExprId, arg1: ExprId) -> bool {
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        if !self.push_expression(arg0, true) || !self.push_vectorized_expression(arg1, t0) {
            return false;
        }
        self.binary_op(t0, ops)
    }

    fn push_intrinsic_binary_op(&mut self, op: BuilderOp, arg0: ExprId, arg1: ExprId) -> bool {
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        if !self.push_expression(arg0, true) || !self.push_vectorized_expression(arg1, t0) {
            return false;
        }
        let slots = self.ir.types[t0 as usize].slot_count as i32;
        self.builder.binary_op(op, slots);
        true
    }

    fn push_intrinsic_1(&mut self, intrinsic: IntrinsicKind, arg0: ExprId) -> bool {
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        let comp_t0 = self.ir.types[t0 as usize].component_type_id;
        let comp_is_float = self.ir.types[t0 as usize].component_number_kind == NumberKind::Float;
        let slot_count = self.ir.types[t0 as usize].slot_count as i32;

        match intrinsic {
            IntrinsicKind::k_abs => {
                if comp_is_float {
                    if !self.push_expression(arg0, true) {
                        return false;
                    }
                    return self.push_abs_float_intrinsic(slot_count);
                }
                self.push_intrinsic_unary_op(BuilderOp::abs_int, arg0)
            }
            IntrinsicKind::k_any => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.fold_with_multi_op(BuilderOp::bitwise_or_n_ints, slot_count);
                true
            }
            IntrinsicKind::k_all => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.fold_with_multi_op(BuilderOp::bitwise_and_n_ints, slot_count);
                true
            }
            IntrinsicKind::k_acos => self.push_intrinsic_unary_op(BuilderOp::acos_float, arg0),
            IntrinsicKind::k_asin => self.push_intrinsic_unary_op(BuilderOp::asin_float, arg0),
            IntrinsicKind::k_atan => self.push_intrinsic_unary_op(BuilderOp::atan_float, arg0),
            IntrinsicKind::k_ceil => self.push_intrinsic_unary_op(BuilderOp::ceil_float, arg0),
            IntrinsicKind::k_cos => self.push_intrinsic_unary_op(BuilderOp::cos_float, arg0),
            IntrinsicKind::k_degrees => {
                let lit = self.synth_literal(IrPos::default(), 57.2957795131f32 as f64, comp_t0);
                self.push_binary_expression(arg0, OperatorKind::STAR, lit)
            }
            IntrinsicKind::k_floatBitsToInt
            | IntrinsicKind::k_floatBitsToUint
            | IntrinsicKind::k_intBitsToFloat
            | IntrinsicKind::k_uintBitsToFloat => self.push_expression(arg0, true),
            IntrinsicKind::k_exp => self.push_intrinsic_unary_op(BuilderOp::exp_float, arg0),
            IntrinsicKind::k_exp2 => self.push_intrinsic_unary_op(BuilderOp::exp2_float, arg0),
            IntrinsicKind::k_floor => self.push_intrinsic_unary_op(BuilderOp::floor_float, arg0),
            IntrinsicKind::k_fract => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder.push_clone(slot_count, 0);
                self.builder.unary_op(BuilderOp::floor_float, slot_count);
                self.binary_op(t0, K_SUBTRACT_OPS)
            }
            IntrinsicKind::k_inverse => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                let rows = self.ir.types[t0 as usize].rows;
                self.builder.inverse_matrix(rows);
                true
            }
            IntrinsicKind::k_inversesqrt => {
                self.push_intrinsic_unary_typed(K_INVERSE_SQRT_OPS, arg0)
            }
            IntrinsicKind::k_length => {
                self.push_expression(arg0, true) && self.push_length_intrinsic(slot_count)
            }
            IntrinsicKind::k_log => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder.unary_op(BuilderOp::log_float, slot_count);
                true
            }
            IntrinsicKind::k_log2 => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder.unary_op(BuilderOp::log2_float, slot_count);
                true
            }
            IntrinsicKind::k_normalize => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                if slot_count > 1 {
                    self.builder.push_clone(slot_count, 0);
                    self.builder.push_clone(slot_count, 0);
                    self.builder.dot_floats(slot_count);
                    if self.ir.use_rsqrt_in_normalize {
                        self.builder.unary_op(BuilderOp::invsqrt_float, 1);
                        self.builder.push_duplicates(slot_count - 1);
                        self.binary_op(t0, K_MULTIPLY_OPS)
                    } else {
                        self.builder.unary_op(BuilderOp::sqrt_float, 1);
                        self.builder.push_duplicates(slot_count - 1);
                        self.binary_op(t0, K_DIVIDE_OPS)
                    }
                } else {
                    self.builder.push_clone(slot_count, 0);
                    self.push_abs_float_intrinsic(1) && self.binary_op(t0, K_DIVIDE_OPS)
                }
            }
            IntrinsicKind::k_not => self.push_prefix_expression(OperatorKind::LOGICALNOT, arg0),
            IntrinsicKind::k_radians => {
                let lit = self.synth_literal(IrPos::default(), 0.01745329251f32 as f64, comp_t0);
                self.push_binary_expression(arg0, OperatorKind::STAR, lit)
            }
            IntrinsicKind::k_saturate => {
                let zero = self.synth_literal(IrPos::default(), 0.0, comp_t0);
                let one = self.synth_literal(IrPos::default(), 1.0, comp_t0);
                self.push_intrinsic_3(IntrinsicKind::k_clamp, arg0, zero, one)
            }
            IntrinsicKind::k_sign => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                if comp_is_float {
                    let flt_max = self.synth_literal(IrPos::default(), f32::MAX as f64, comp_t0);
                    if !self.push_vectorized_expression(flt_max, t0) {
                        return false;
                    }
                    if !self.binary_op(t0, K_MULTIPLY_OPS) {
                        return false;
                    }
                }
                let neg1 = self.synth_literal(IrPos::default(), -1.0, comp_t0);
                if !self.push_vectorized_expression(neg1, t0) || !self.binary_op(t0, K_MAX_OPS) {
                    return false;
                }
                let pos1 = self.synth_literal(IrPos::default(), 1.0, comp_t0);
                if !self.push_vectorized_expression(pos1, t0) {
                    return false;
                }
                self.binary_op(t0, K_MIN_OPS)
            }
            IntrinsicKind::k_sin => self.push_intrinsic_unary_op(BuilderOp::sin_float, arg0),
            IntrinsicKind::k_sqrt => self.push_intrinsic_unary_op(BuilderOp::sqrt_float, arg0),
            IntrinsicKind::k_tan => self.push_intrinsic_unary_op(BuilderOp::tan_float, arg0),
            IntrinsicKind::k_transpose => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                let ty = &self.ir.types[t0 as usize];
                self.builder.transpose(ty.columns, ty.rows);
                true
            }
            IntrinsicKind::k_trunc => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder
                    .unary_op(BuilderOp::cast_to_int_from_float, slot_count);
                self.builder
                    .unary_op(BuilderOp::cast_to_float_from_int, slot_count);
                true
            }
            IntrinsicKind::k_fromLinearSrgb | IntrinsicKind::k_toLinearSrgb => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                if intrinsic == IntrinsicKind::k_fromLinearSrgb {
                    self.builder.invoke_from_linear_srgb();
                } else {
                    self.builder.invoke_to_linear_srgb();
                }
                true
            }
            _ => false,
        }
    }

    fn push_intrinsic_2(&mut self, intrinsic: IntrinsicKind, arg0: ExprId, arg1: ExprId) -> bool {
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        let t1 = self.ir.exprs[arg1 as usize].type_id;
        let slot_count0 = self.ir.types[t0 as usize].slot_count as i32;

        match intrinsic {
            IntrinsicKind::k_atan => {
                self.push_intrinsic_binary_op(BuilderOp::atan2_n_floats, arg0, arg1)
            }
            IntrinsicKind::k_cross => {
                let sub_stack = self.create_stack();
                let prev = self.enter_stack(sub_stack);
                if !self.push_expression(arg0, true) {
                    self.exit_stack(sub_stack, prev);
                    self.recycle_stack(sub_stack);
                    return false;
                }
                self.exit_stack(sub_stack, prev);
                self.push_clone_from_other_stack(sub_stack, 3);

                self.builder.swizzle(3, &[1, 2, 0]);
                let prev = self.enter_stack(sub_stack);
                self.builder.swizzle(3, &[2, 0, 1]);
                self.exit_stack(sub_stack, prev);

                let prev = self.enter_stack(sub_stack);
                if !self.push_expression(arg1, true) {
                    self.exit_stack(sub_stack, prev);
                    self.recycle_stack(sub_stack);
                    return false;
                }
                self.exit_stack(sub_stack, prev);
                self.push_clone_from_other_stack(sub_stack, 3);

                self.builder.swizzle(3, &[2, 0, 1]);
                self.builder.binary_op(BuilderOp::mul_n_floats, 3);

                let prev = self.enter_stack(sub_stack);
                self.builder.swizzle(3, &[1, 2, 0]);
                self.builder.binary_op(BuilderOp::mul_n_floats, 3);
                self.exit_stack(sub_stack, prev);

                self.push_clone_from_other_stack(sub_stack, 3);
                self.builder.binary_op(BuilderOp::sub_n_floats, 3);

                let prev = self.enter_stack(sub_stack);
                self.discard_expression(3);
                self.exit_stack(sub_stack, prev);
                self.recycle_stack(sub_stack);
                true
            }
            IntrinsicKind::k_distance => {
                self.push_binary_expression(arg0, OperatorKind::MINUS, arg1)
                    && self.push_length_intrinsic(slot_count0)
            }
            IntrinsicKind::k_dot => {
                if !self.push_expression(arg0, true) || !self.push_expression(arg1, true) {
                    return false;
                }
                self.builder.dot_floats(slot_count0);
                true
            }
            IntrinsicKind::k_equal => self.push_intrinsic_binary_typed(K_EQUAL_OPS, arg0, arg1),
            IntrinsicKind::k_notEqual => {
                self.push_intrinsic_binary_typed(K_NOT_EQUAL_OPS, arg0, arg1)
            }
            IntrinsicKind::k_lessThan => {
                self.push_intrinsic_binary_typed(K_LESS_THAN_OPS, arg0, arg1)
            }
            IntrinsicKind::k_greaterThan => {
                self.push_intrinsic_binary_typed(K_LESS_THAN_OPS, arg1, arg0)
            }
            IntrinsicKind::k_lessThanEqual => {
                self.push_intrinsic_binary_typed(K_LESS_THAN_EQUAL_OPS, arg0, arg1)
            }
            IntrinsicKind::k_greaterThanEqual => {
                self.push_intrinsic_binary_typed(K_LESS_THAN_EQUAL_OPS, arg1, arg0)
            }
            IntrinsicKind::k_min => self.push_intrinsic_binary_typed(K_MIN_OPS, arg0, arg1),
            IntrinsicKind::k_matrixCompMult => {
                self.push_intrinsic_binary_typed(K_MULTIPLY_OPS, arg0, arg1)
            }
            IntrinsicKind::k_max => self.push_intrinsic_binary_typed(K_MAX_OPS, arg0, arg1),
            IntrinsicKind::k_mod => self.push_intrinsic_binary_typed(K_MOD_OPS, arg0, arg1),
            IntrinsicKind::k_pow => {
                self.push_intrinsic_binary_op(BuilderOp::pow_n_floats, arg0, arg1)
            }
            IntrinsicKind::k_reflect => {
                if !self.push_expression(arg0, true) || !self.push_expression(arg1, true) {
                    return false;
                }
                self.builder.push_clone(2 * slot_count0, 0);
                self.builder.dot_floats(slot_count0);
                self.builder.push_constant_f(2.0);
                self.builder.binary_op(BuilderOp::mul_n_floats, 1);
                self.builder.push_duplicates(slot_count0 - 1);
                self.builder.binary_op(BuilderOp::mul_n_floats, slot_count0);
                self.builder.binary_op(BuilderOp::sub_n_floats, slot_count0);
                true
            }
            IntrinsicKind::k_step => {
                if !self.push_vectorized_expression(arg0, t1) || !self.push_expression(arg1, true) {
                    return false;
                }
                if !self.binary_op(t1, K_LESS_THAN_EQUAL_OPS) {
                    return false;
                }
                let comp_t1 = self.ir.types[t1 as usize].component_type_id;
                let pos1 = self.synth_literal(IrPos::default(), 1.0, comp_t1);
                if !self.push_vectorized_expression(pos1, t1) {
                    return false;
                }
                let slots1 = self.ir.types[t1 as usize].slot_count as i32;
                self.builder.binary_op(BuilderOp::bitwise_and_n_ints, slots1);
                true
            }
            _ => false,
        }
    }

    fn push_intrinsic_3(
        &mut self,
        intrinsic: IntrinsicKind,
        arg0: ExprId,
        arg1: ExprId,
        arg2: ExprId,
    ) -> bool {
        let t0 = self.ir.exprs[arg0 as usize].type_id;
        let t2 = self.ir.exprs[arg2 as usize].type_id;
        let slot_count0 = self.ir.types[t0 as usize].slot_count as i32;

        match intrinsic {
            IntrinsicKind::k_clamp => {
                if !self.push_expression(arg0, true) || !self.push_vectorized_expression(arg1, t0) {
                    return false;
                }
                if !self.binary_op(t0, K_MAX_OPS) {
                    return false;
                }
                if !self.push_vectorized_expression(arg2, t0) {
                    return false;
                }
                self.binary_op(t0, K_MIN_OPS)
            }
            IntrinsicKind::k_faceforward => {
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder.push_constant_f(0.0);
                if !self.push_expression(arg1, true) || !self.push_expression(arg2, true) {
                    return false;
                }
                self.builder.dot_floats(slot_count0);
                self.builder.binary_op(BuilderOp::cmple_n_floats, 1);
                self.builder.push_constant_u(0x8000_0000, 1);
                self.builder.binary_op(BuilderOp::bitwise_and_n_ints, 1);
                self.builder.push_duplicates(slot_count0 - 1);
                self.builder
                    .binary_op(BuilderOp::bitwise_xor_n_ints, slot_count0);
                true
            }
            IntrinsicKind::k_mix => {
                let kind2 = self.ir.types[t2 as usize].component_number_kind;
                if kind2 == NumberKind::Float {
                    if !self.push_vectorized_expression(arg2, t0) {
                        return false;
                    }
                    if !self.push_expression(arg0, true) || !self.push_expression(arg1, true) {
                        return false;
                    }
                    return self.ternary_op(t0, K_MIX_OPS);
                }
                if kind2 == NumberKind::Boolean {
                    if !self.push_expression(arg2, true) {
                        return false;
                    }
                    if !self.push_expression(arg0, true) || !self.push_expression(arg1, true) {
                        return false;
                    }
                    self.builder.ternary_op(BuilderOp::mix_n_ints, slot_count0);
                    return true;
                }
                false
            }
            IntrinsicKind::k_refract => {
                let padding = 4 - slot_count0;
                if !self.push_expression(arg0, true) {
                    return false;
                }
                self.builder.push_zeros(padding);
                if !self.push_expression(arg1, true) {
                    return false;
                }
                self.builder.push_zeros(padding);
                if !self.push_expression(arg2, true) {
                    return false;
                }
                self.builder.refract_floats();
                self.builder.discard_stack_current(padding);
                true
            }
            IntrinsicKind::k_smoothstep => {
                if !self.push_vectorized_expression(arg0, t2)
                    || !self.push_vectorized_expression(arg1, t2)
                    || !self.push_expression(arg2, true)
                {
                    return false;
                }
                let slots2 = self.ir.types[t2 as usize].slot_count as i32;
                self.builder
                    .ternary_op(BuilderOp::smoothstep_n_floats, slots2);
                true
            }
            _ => false,
        }
    }

    fn push_postfix_expression(
        &mut self,
        expr_id: ExprId,
        op: OperatorKind,
        operand: ExprId,
        uses_result: bool,
    ) -> bool {
        if !uses_result {
            return self.push_prefix_expression(op, operand);
        }
        let Some(mut lv) = self.make_lvalue(operand, false) else {
            return false;
        };
        if !self.push_lvalue(&mut lv) {
            lv.cleanup(self);
            return false;
        }
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        let slot_count = self.ir.types[type_id as usize].slot_count as i32;
        let comp_type_id = self.ir.types[type_id as usize].component_type_id;
        self.builder.push_clone(slot_count, 0);

        let one = self.synth_literal(IrPos::default(), 1.0, comp_type_id);
        if !self.push_vectorized_expression(one, type_id) {
            lv.cleanup(self);
            return false;
        }

        let op_ok = match op {
            OperatorKind::PLUSPLUS => self.binary_op(type_id, K_ADD_OPS),
            OperatorKind::MINUSMINUS => self.binary_op(type_id, K_SUBTRACT_OPS),
            _ => unreachable!("invalid postfix operator"),
        };
        if !op_ok || !self.store_lvalue(&mut lv) {
            lv.cleanup(self);
            return false;
        }
        self.discard_expression(slot_count);
        lv.cleanup(self);
        true
    }

    fn push_prefix_expression(&mut self, op: OperatorKind, expr_id: ExprId) -> bool {
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        let pos = self.ir.exprs[expr_id as usize].pos;
        let slot_count = self.ir.types[type_id as usize].slot_count as i32;
        let comp_type_id = self.ir.types[type_id as usize].component_type_id;
        let comp_is_float =
            self.ir.types[type_id as usize].component_number_kind == NumberKind::Float;

        match op {
            OperatorKind::BITWISENOT | OperatorKind::LOGICALNOT => {
                if !self.push_expression(expr_id, true) {
                    return false;
                }
                self.builder.push_constant_u(!0u32, slot_count);
                self.builder
                    .binary_op(BuilderOp::bitwise_xor_n_ints, slot_count);
                true
            }
            OperatorKind::MINUS => {
                if !self.push_expression(expr_id, true) {
                    return false;
                }
                if comp_is_float {
                    self.builder.push_constant_u(0x8000_0000, slot_count);
                    self.builder
                        .binary_op(BuilderOp::bitwise_xor_n_ints, slot_count);
                } else {
                    self.builder.push_constant_i(-1, slot_count);
                    self.builder.binary_op(BuilderOp::mul_n_ints, slot_count);
                }
                true
            }
            OperatorKind::PLUSPLUS => {
                let one = self.synth_literal(IrPos::default(), 1.0, comp_type_id);
                self.push_binary_expression(expr_id, OperatorKind::PLUSEQ, one)
            }
            OperatorKind::MINUSMINUS => {
                let neg1 = self.synth_literal(pos, -1.0, comp_type_id);
                self.push_binary_expression(expr_id, OperatorKind::PLUSEQ, neg1)
            }
            _ => false,
        }
    }

    fn push_swizzle(&mut self, base: ExprId, components: &[i8]) -> bool {
        debug_assert!(!components.is_empty() && components.len() <= 4);
        let is_simple_subset = is_sliceable_swizzle(components);
        if is_simple_subset {
            if let IrExprKind::VariableReference { var_id, .. } = self.ir.exprs[base as usize].kind
            {
                return self.push_variable_reference_partial(
                    var_id,
                    SlotRange::new(components[0] as i32, components.len() as i32),
                );
            }
        }
        if !self.push_expression(base, true) {
            return false;
        }
        let base_type_id = self.ir.exprs[base as usize].type_id;
        let base_slots = self.ir.types[base_type_id as usize].slot_count as i32;
        if is_simple_subset && components[0] == 0 {
            let discarded = base_slots - (components.len() as i32);
            debug_assert!(discarded >= 0);
            self.builder.discard_stack_current(discarded);
            return true;
        }
        self.builder.swizzle(base_slots, components);
        true
    }

    fn push_dynamically_uniform_ternary_expression(
        &mut self,
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
    ) -> bool {
        let false_label_id = self.builder.next_label_id();
        let exit_label_id = self.builder.next_label_id();

        let test_stack = self.create_stack();
        let prev = self.enter_stack(test_stack);
        if !self.push_expression(test, true) {
            self.exit_stack(test_stack, prev);
            self.recycle_stack(test_stack);
            return false;
        }
        self.builder
            .branch_if_no_active_lanes_on_stack_top_equal(!0, false_label_id);
        self.exit_stack(test_stack, prev);

        if !self.push_expression(if_true, true) {
            self.recycle_stack(test_stack);
            return false;
        }

        self.builder.jump(exit_label_id);
        let true_type_id = self.ir.exprs[if_true as usize].type_id;
        let true_slots = self.ir.types[true_type_id as usize].slot_count as i32;
        self.discard_expression(true_slots);

        self.builder.label(false_label_id);
        if !self.push_expression(if_false, true) {
            self.recycle_stack(test_stack);
            return false;
        }

        self.builder.label(exit_label_id);

        let prev = self.enter_stack(test_stack);
        self.discard_expression(1);
        self.exit_stack(test_stack, prev);
        self.recycle_stack(test_stack);
        true
    }

    fn push_ternary_expression(&mut self, test: ExprId, if_true: ExprId, if_false: ExprId) -> bool {
        if self.ir.exprs[test as usize].is_dynamically_uniform {
            return self.push_dynamically_uniform_ternary_expression(test, if_true, if_false);
        }

        let if_false_side_effects = self.ir.exprs[if_false as usize].has_side_effects;
        let if_true_side_effects = self.ir.exprs[if_true as usize].has_side_effects;
        let if_true_trivial = self.ir.exprs[if_true as usize].is_trivial;
        let cleanup_label_id = self.builder.next_label_id();

        let true_type_id = self.ir.exprs[if_true as usize].type_id;
        let true_slots = self.ir.types[true_type_id as usize].slot_count as i32;

        if !if_false_side_effects && !if_true_side_effects && if_true_trivial {
            if !self.push_vectorized_expression(test, true_type_id) {
                return false;
            }
            if !self.push_expression(if_false, true) || !self.push_expression(if_true, true) {
                return false;
            }
            self.builder.ternary_op(BuilderOp::mix_n_ints, true_slots);
            return true;
        }

        self.builder.enable_execution_mask_writes();
        let test_stack = self.create_stack();
        let prev = self.enter_stack(test_stack);
        self.builder.push_condition_mask();
        if !self.push_expression(test, true) {
            self.exit_stack(test_stack, prev);
            self.recycle_stack(test_stack);
            return false;
        }
        self.exit_stack(test_stack, prev);

        if !if_false_side_effects {
            if !self.push_expression(if_false, true) {
                self.recycle_stack(test_stack);
                return false;
            }

            let prev = self.enter_stack(test_stack);
            self.builder.merge_condition_mask();
            self.exit_stack(test_stack, prev);

            if !if_true_trivial {
                self.builder.branch_if_no_lanes_active(cleanup_label_id);
            }

            if !self.push_expression(if_true, true) {
                self.recycle_stack(test_stack);
                return false;
            }

            self.builder.select(true_slots);
            self.builder.label(cleanup_label_id);
        } else {
            let prev = self.enter_stack(test_stack);
            self.builder.merge_condition_mask();
            self.exit_stack(test_stack, prev);

            if !self.push_expression(if_true, true) {
                self.recycle_stack(test_stack);
                return false;
            }

            let prev = self.enter_stack(test_stack);
            self.builder.merge_inv_condition_mask();
            self.exit_stack(test_stack, prev);

            if !self.push_expression(if_false, true) {
                self.recycle_stack(test_stack);
                return false;
            }

            self.builder.select(true_slots);
        }

        let prev = self.enter_stack(test_stack);
        self.discard_expression(1);
        self.builder.pop_condition_mask();
        self.exit_stack(test_stack, prev);
        self.recycle_stack(test_stack);

        self.builder.disable_execution_mask_writes();
        true
    }

    fn push_variable_reference(
        &mut self,
        expr_id: ExprId,
        var_id: VarId,
        constant_value_expr: Option<ExprId>,
    ) -> bool {
        let type_id = self.ir.exprs[expr_id as usize].type_id;
        let ty = &self.ir.types[type_id as usize];
        if ty.is_scalar() || ty.is_vector() {
            if let Some(const_expr) = constant_value_expr {
                return self.push_expression(const_expr, true);
            }
            if self.immutable_variables.contains(&var_id) {
                if let Some(init_expr) = self.ir.vars[var_id as usize].initial_value {
                    return self.push_expression(init_expr, true);
                }
            }
        }
        let slot_count = self.ir.types[type_id as usize].slot_count as i32;
        self.push_variable_reference_partial(var_id, SlotRange::new(0, slot_count))
    }

    fn push_variable_reference_partial(&mut self, var_id: VarId, subset: SlotRange) -> bool {
        let is_uniform = self.ir.vars[var_id as usize].is_uniform;
        if is_uniform {
            let mut r = self.get_uniform_slots(var_id);
            if self.has_overflowed() {
                return false;
            }
            r.index += subset.index;
            r.count = subset.count;
            self.builder.push_uniform(r);
        } else if self.immutable_variables.contains(&var_id) {
            if subset.count == 1 {
                if let Some(&init_expr_id) = self.immutable_var_bits.get(&var_id) {
                    if let Some(bits) = self.ir.exprs[init_expr_id as usize]
                        .immutable_bits
                        .as_deref()
                        .and_then(|v| v.get(subset.index as usize))
                        .copied()
                    {
                        self.builder.push_constant_i(bits, 1);
                        return true;
                    }
                }
            }
            let mut r = self.get_immutable_slots(var_id);
            if self.has_overflowed() {
                return false;
            }
            r.index += subset.index;
            r.count = subset.count;
            self.builder.push_immutable(r);
        } else {
            let mut r = self.get_variable_slots(var_id);
            if self.has_overflowed() {
                return false;
            }
            r.index += subset.index;
            r.count = subset.count;
            self.builder.push_slots(r);
        }
        true
    }
}

/// Runs the complete safe Rust Raster Pipeline code generator on `ir`.
/// Returns `None` if the program contains unsupported constructs or overflows slot limits.
pub fn generate_raster_pipeline_program(ir: IrProgram) -> Option<CodegenOutput> {
    let mut gen = Generator::new(ir);
    if !gen.write_program() || gen.has_overflowed() {
        return None;
    }
    debug_assert_eq!(gen.builder.execution_mask_writes_enabled, 0);
    Some(CodegenOutput {
        instructions: gen.builder.instrs,
        num_value_slots: gen.program_slots.slot_count,
        num_uniform_slots: gen.uniform_slots.slot_count,
        num_immutable_slots: gen.immutable_slots.slot_count,
        num_labels: gen.builder.num_labels,
        slot_debug_info: gen.program_slots.debug_info,
        uniform_debug_info: gen.uniform_slots.debug_info,
        func_debug_names: gen.func_debug_names,
    })
}
