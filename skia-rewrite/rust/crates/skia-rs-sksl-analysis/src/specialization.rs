//! Function specialization analysis (`SkSLSpecialization.cpp`).

use crate::{FxHashMap, FxHashSet};

use crate::types::{TypeKey, VariableStorage, UNSPECIALIZED};

/// Represents an expression eligible for specialization: either a `VariableReference`
/// or a `FieldAccess` whose base is a `VariableReference`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SpecializedExpr {
    /// Original C++ `const Expression*` stored as `usize` for mapping output.
    pub expr_ptr: usize,
    /// `TypeKey` of the expression itself (`arg.type()`).
    pub type_key: TypeKey,
    /// `TypeKey` of the base expression if `is_field_access == true`.
    pub base_type_key: TypeKey,
    /// `const Variable*` of the referenced variable (or base variable for `FieldAccess`).
    pub var_id: usize,
    /// `FieldAccess::fieldIndex()` when `is_field_access == true`.
    pub field_index: i32,
    pub is_field_access: bool,
    pub _pad: [u8; 3],
}

impl SpecializedExpr {
    /// Exact equivalent of `Analysis::IsSameExpressionTree(*left, *right)` for
    /// `VariableReference` and `FieldAccess(VariableReference)`.
    pub fn same_tree(&self, other: &Self) -> bool {
        if self.is_field_access != other.is_field_access || self.type_key != other.type_key {
            return false;
        }
        if self.is_field_access {
            self.field_index == other.field_index
                && self.base_type_key == other.base_type_key
                && self.var_id == other.var_id
        } else {
            self.var_id == other.var_id
        }
    }
}

/// Argument descriptor at a non-intrinsic `FunctionCall` site.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SpecCallArg {
    pub expr: SpecializedExpr,
    /// `const Variable*` of the callee's corresponding parameter.
    pub param_var_id: usize,
    /// `VariableStorage` of `argBase`.
    pub arg_base_storage: i8,
    /// Whether `arg` is a `VariableReference` or `FieldAccess(VariableReference)`.
    pub is_eligible_arg: bool,
    /// Result of `parameterMatchesFn(*param)`.
    pub param_matches: bool,
    pub _pad: [u8; 5],
}

/// A non-intrinsic `FunctionCall` inside a function body (in preorder).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SpecCallSite {
    /// `call.stablePointer()` as `usize`.
    pub call_stable_ptr: usize,
    /// Index into `SpecFunction` slice for the callee (`u32::MAX` if no definition).
    pub callee_func_idx: u32,
    pub first_arg: u32,
    pub arg_count: u32,
    pub _pad: u32,
}

/// A `FunctionDefinition` in the program.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct SpecFunction {
    /// `const FunctionDeclaration*` as `usize`.
    pub decl_ptr: usize,
    pub first_call: u32,
    pub call_count: u32,
    pub is_main: bool,
    pub has_any_matching_param: bool,
    pub _pad: [u8; 6],
}

/// Output entry for `SpecializationMap`: one `(param_var_id, expr_ptr)` binding inside a
/// function's specialization at index `specialization_index`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SpecMapEntry {
    pub func_decl_ptr: usize,
    pub param_var_id: usize,
    pub expr_ptr: usize,
    pub specialization_index: i32,
    pub _pad: i32,
}

/// Output entry for `SpecializedCallMap`: `(call_stable_ptr, parent_spec_index) -> target_spec_index`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SpecCallMapEntry {
    pub call_stable_ptr: usize,
    pub parent_spec_index: i32,
    pub target_spec_index: i32,
}

/// Complete result of `find_functions_to_specialize`.
#[derive(Clone, Debug, Default)]
pub struct SpecializationOutput {
    /// Every `func_decl_ptr` that must exist in `SpecializationMap` (even if 0 specializations).
    pub map_func_decls: Vec<usize>,
    /// Number of specializations for each `func_decl_ptr` in `map_func_decls` (parallel slice).
    pub map_func_spec_counts: Vec<u32>,
    /// Flattened `(func_decl_ptr, specialization_index, param_var_id, expr_ptr)` entries.
    pub map_entries: Vec<SpecMapEntry>,
    /// All entries for `SpecializedCallMap`.
    pub call_map_entries: Vec<SpecCallMapEntry>,
}

type SpecializedParams = FxHashMap<usize, SpecializedExpr>;

fn parameter_mappings_are_equal(left: &SpecializedParams, right: &SpecializedParams) -> bool {
    if left.len() != right.len() {
        return false;
    }
    for (key, left_expr) in left {
        match right.get(key) {
            Some(right_expr) if left_expr.same_tree(right_expr) => {}
            _ => return false,
        }
    }
    true
}

/// Exact port of `SkSL::Analysis::FindFunctionsToSpecialize`.
///
/// Returns `Err("Specialization requires a uniform or parameter variable")` if a matching
/// parameter is passed a local/interface-block variable (matching `SK_ABORT` in C++).
pub fn find_functions_to_specialize(
    functions: &[SpecFunction],
    call_sites: &[SpecCallSite],
    call_args: &[SpecCallArg],
) -> Result<SpecializationOutput, &'static str> {
    struct Searcher<'a> {
        functions: &'a [SpecFunction],
        call_sites: &'a [SpecCallSite],
        call_args: &'a [SpecCallArg],
        spec_map: FxHashMap<usize, Vec<SpecializedParams>>,
        call_map: FxHashMap<(usize, i32), i32>,
        visited_functions: FxHashSet<usize>,
        inherited_specs: SpecializedParams,
        inherited_spec_index: i32,
    }

    impl<'a> Searcher<'a> {
        fn visit_function(&mut self, func_idx: u32) -> Result<(), &'static str> {
            let Some(func) = self.functions.get(func_idx as usize) else {
                return Ok(());
            };
            let start = func.first_call as usize;
            let end = start
                .saturating_add(func.call_count as usize)
                .min(self.call_sites.len());
            if start > end {
                return Ok(());
            }

            for call_idx in start..end {
                let call = self.call_sites[call_idx];
                let callee_idx = call.callee_func_idx;
                let Some(callee) = self.functions.get(callee_idx as usize) else {
                    continue;
                };
                let callee_decl_ptr = callee.decl_ptr;

                let arg_start = call.first_arg as usize;
                let arg_end = arg_start
                    .saturating_add(call.arg_count as usize)
                    .min(self.call_args.len());

                let mut specialization: SpecializedParams = FxHashMap::default();
                if arg_start <= arg_end {
                    for arg in &self.call_args[arg_start..arg_end] {
                        if !arg.is_eligible_arg || !arg.param_matches {
                            continue;
                        }
                        match VariableStorage::from_raw(arg.arg_base_storage) {
                            Some(VariableStorage::Global) => {
                                specialization.insert(arg.param_var_id, arg.expr);
                            }
                            Some(VariableStorage::Parameter) => {
                                let uniform_expr = self
                                    .inherited_specs
                                    .get(&arg.expr.var_id)
                                    .copied()
                                    .ok_or(
                                        "Specialization requires a uniform or parameter variable",
                                    )?;
                                specialization.insert(arg.param_var_id, uniform_expr);
                            }
                            _ => {
                                return Err(
                                    "Specialization requires a uniform or parameter variable",
                                );
                            }
                        }
                    }
                }

                if !specialization.is_empty() {
                    let call_key = (call.call_stable_ptr, self.inherited_spec_index);
                    let existing_idx = {
                        let specs = self.spec_map.entry(callee_decl_ptr).or_default();
                        specs
                            .iter()
                            .position(|entry| parameter_mappings_are_equal(&specialization, entry))
                    };

                    if let Some(found_i) = existing_idx {
                        self.call_map.insert(call_key, found_i as i32);
                        continue;
                    }

                    let mut spec_index = {
                        let specs = self.spec_map.entry(callee_decl_ptr).or_default();
                        let idx = specs.len() as i32;
                        specs.push(specialization.clone());
                        idx
                    };
                    self.call_map.insert(call_key, spec_index);

                    std::mem::swap(&mut self.inherited_specs, &mut specialization);
                    std::mem::swap(&mut self.inherited_spec_index, &mut spec_index);

                    let res = self.visit_function(callee_idx);

                    std::mem::swap(&mut self.inherited_spec_index, &mut spec_index);
                    std::mem::swap(&mut self.inherited_specs, &mut specialization);

                    res?;
                } else if self.visited_functions.insert(callee_decl_ptr) {
                    self.visit_function(callee_idx)?;
                }
            }
            Ok(())
        }
    }

    let mut spec_map: FxHashMap<usize, Vec<SpecializedParams>> = FxHashMap::default();
    let mut call_map: FxHashMap<(usize, i32), i32> = FxHashMap::default();

    for (idx, func) in functions.iter().enumerate() {
        if func.is_main {
            let mut searcher = Searcher {
                functions,
                call_sites,
                call_args,
                spec_map: std::mem::take(&mut spec_map),
                call_map: std::mem::take(&mut call_map),
                visited_functions: FxHashSet::default(),
                inherited_specs: FxHashMap::default(),
                inherited_spec_index: UNSPECIALIZED,
            };
            let res = searcher.visit_function(idx as u32);
            spec_map = searcher.spec_map;
            call_map = searcher.call_map;
            res?;
            continue;
        }
        if func.has_any_matching_param {
            spec_map.entry(func.decl_ptr).or_default();
        }
    }

    let mut out = SpecializationOutput::default();
    for (func_decl_ptr, specs) in spec_map {
        out.map_func_decls.push(func_decl_ptr);
        out.map_func_spec_counts.push(specs.len() as u32);
        for (spec_i, params) in specs.into_iter().enumerate() {
            for (param_var_id, expr) in params {
                out.map_entries.push(SpecMapEntry {
                    func_decl_ptr,
                    param_var_id,
                    expr_ptr: expr.expr_ptr,
                    specialization_index: spec_i as i32,
                    _pad: 0,
                });
            }
        }
    }
    for ((call_stable_ptr, parent_spec_index), target_spec_index) in call_map {
        out.call_map_entries.push(SpecCallMapEntry {
            call_stable_ptr,
            parent_spec_index,
            target_spec_index,
        });
    }
    Ok(out)
}

/// Exact port of `SkSL::Analysis::FindSpecializationIndexForCall`.
pub fn find_specialization_index_for_call(
    call_map_entries: &[SpecCallMapEntry],
    call_stable_ptr: usize,
    parent_spec_index: i32,
) -> i32 {
    for e in call_map_entries {
        if e.call_stable_ptr == call_stable_ptr && e.parent_spec_index == parent_spec_index {
            return e.target_spec_index;
        }
    }
    UNSPECIALIZED
}

/// Exact port of `SkSL::Analysis::FindSpecializedParametersForFunction` bit-mask computation.
///
/// Writes `true` into `out_bits[i]` if `func_param_ids[i]` appears in `first_spec_param_ids`.
pub fn find_specialized_parameters_for_function(
    func_param_ids: &[usize],
    first_spec_param_ids: &[usize],
    out_bits: &mut [bool],
) {
    let n = func_param_ids.len().min(out_bits.len());
    for i in 0..n {
        let p = func_param_ids[i];
        out_bits[i] = first_spec_param_ids.contains(&p);
    }
}

/// Exact port of `SkSL::Analysis::GetParameterMappingsForFunction` ordered mapping lookup.
///
/// Invokes `callback(param_index, param_var_id, expr_ptr)` in parameter declaration order.
pub fn get_parameter_mappings_for_function<F>(
    specialization_index: i32,
    func_param_ids: &[usize],
    spec_bindings: &[(usize, usize)],
    mut callback: F,
) where
    F: FnMut(i32, usize, usize),
{
    if specialization_index == UNSPECIALIZED {
        return;
    }
    for (index, &param_id) in func_param_ids.iter().enumerate() {
        if let Some(&(_, expr_ptr)) = spec_bindings.iter().find(|&&(p, _)| p == param_id) {
            callback(index as i32, param_id, expr_ptr);
        }
    }
}
