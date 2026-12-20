//! SkSL `Symbol` and `SymbolTable` scoping, lookup, duplicate checks, and instantiation rules
//! (`SkSLSymbol.cpp`, `SkSLSymbolTable.cpp`).

use crate::FxHashMap;

/// Mirror of `SkSL::ProgramElementKind`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

/// Mirror of `SkSL::SymbolKind` (starts at `ProgramElementKind::kLast + 1 = 7`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    External = 7,
    Field = 8,
    FunctionDeclaration = 9,
    Type = 10,
    Variable = 11,
}

impl SymbolKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            7 => Some(Self::External),
            8 => Some(Self::Field),
            9 => Some(Self::FunctionDeclaration),
            10 => Some(Self::Type),
            11 => Some(Self::Variable),
            _ => None,
        }
    }
}

/// Mirror of `SkSL::StatementKind` (starts at `SymbolKind::kLast + 1 = 12`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementKind {
    Block = 12,
    Break = 13,
    Continue = 14,
    Discard = 15,
    Do = 16,
    Expression = 17,
    For = 18,
    If = 19,
    Nop = 20,
    Return = 21,
    Switch = 22,
    SwitchCase = 23,
    VarDeclaration = 24,
}

/// Mirror of `SkSL::ExpressionKind` (starts at `StatementKind::kLast + 1 = 25`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpressionKind {
    Binary = 25,
    ChildCall = 26,
    ConstructorArray = 27,
    ConstructorArrayCast = 28,
    ConstructorCompound = 29,
    ConstructorCompoundCast = 30,
    ConstructorDiagonalMatrix = 31,
    ConstructorMatrixResize = 32,
    ConstructorScalarCast = 33,
    ConstructorSplat = 34,
    ConstructorStruct = 35,
    Empty = 36,
    FieldAccess = 37,
    FunctionReference = 38,
    FunctionCall = 39,
    Index = 40,
    Literal = 41,
    MethodReference = 42,
    Poison = 43,
    Postfix = 44,
    Prefix = 45,
    Setting = 46,
    Swizzle = 47,
    Ternary = 48,
    TypeReference = 49,
    VariableReference = 50,
}

/// Action to take in `Symbol::instantiate`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolInstantiateAction {
    Unsupported = 0,
    FunctionReference = 1,
    VariableReference = 2,
    FieldAccess = 3,
    TypeReference = 4,
}

/// Maps `Symbol::Kind` to its instantiation action (`SkSLSymbol.cpp`).
pub fn symbol_instantiate_action(kind: SymbolKind) -> SymbolInstantiateAction {
    match kind {
        SymbolKind::FunctionDeclaration => SymbolInstantiateAction::FunctionReference,
        SymbolKind::Variable => SymbolInstantiateAction::VariableReference,
        SymbolKind::Field => SymbolInstantiateAction::FieldAccess,
        SymbolKind::Type => SymbolInstantiateAction::TypeReference,
        SymbolKind::External => SymbolInstantiateAction::Unsupported,
    }
}

/// Formats `SymbolTable::addWithoutOwnership` duplicate error message.
pub fn format_duplicate_symbol_error(name: &str) -> String {
    format!("symbol '{name}' was already defined")
}

/// Formats `SymbolTable::instantiateSymbolRef` unknown identifier error message.
pub fn format_unknown_identifier_error(name: &str) -> String {
    format!("unknown identifier '{name}'")
}

/// Decision for `SymbolTable::addWithoutOwnership(Symbol*)`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolAddDecision {
    /// Nameless symbol: return true without inserting into map.
    IgnoreNameless = 0,
    /// Chain function declaration onto existing function overload and insert.
    ChainFunctionOverload = 1,
    /// Duplicate symbol found in parent across module boundary: reject (return false).
    RejectModuleBoundaryDuplicate = 2,
    /// Insert into local map; succeeds iff no prior symbol existed at that key.
    InsertLocal = 3,
}

/// Evaluates `SymbolTable::addWithoutOwnership(Symbol*)` policy rules.
pub fn decide_symbol_add(
    name_is_empty: bool,
    is_function_decl: bool,
    existing_in_chain_is_func_decl: bool,
    at_module_boundary: bool,
    parent_has_symbol: bool,
) -> SymbolAddDecision {
    if name_is_empty {
        return SymbolAddDecision::IgnoreNameless;
    }
    if is_function_decl && existing_in_chain_is_func_decl {
        return SymbolAddDecision::ChainFunctionOverload;
    }
    if at_module_boundary && parent_has_symbol {
        return SymbolAddDecision::RejectModuleBoundaryDuplicate;
    }
    SymbolAddDecision::InsertLocal
}

/// Decides whether `SymbolTable::addArrayDimension` should hoist to its parent table.
pub fn should_hoist_array_dimension(
    has_parent: bool,
    at_module_boundary: bool,
    is_builtin_code: bool,
    type_is_builtin: bool,
) -> bool {
    has_parent && !at_module_boundary && !is_builtin_code && type_is_builtin
}

/// Pure-Rust scoped symbol table mirroring `SkSL::SymbolTable` semantics.
#[derive(Debug, Clone)]
pub struct SymbolEntry {
    pub id: usize,
    pub kind: SymbolKind,
    pub name: String,
    pub next_overload: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct RustSymbolTable {
    pub builtin: bool,
    pub at_module_boundary: bool,
    pub symbols: FxHashMap<String, usize>,
    pub entries: Vec<SymbolEntry>,
    pub parent: Option<Box<RustSymbolTable>>,
}

impl RustSymbolTable {
    pub fn new(builtin: bool) -> Self {
        Self {
            builtin,
            at_module_boundary: false,
            symbols: FxHashMap::default(),
            entries: Vec::new(),
            parent: None,
        }
    }

    pub fn with_parent(parent: Box<RustSymbolTable>, builtin: bool) -> Self {
        Self {
            builtin,
            at_module_boundary: false,
            symbols: FxHashMap::default(),
            entries: Vec::new(),
            parent: Some(parent),
        }
    }

    pub fn is_builtin(&self) -> bool {
        self.builtin
    }

    pub fn mark_module_boundary(&mut self) {
        self.at_module_boundary = true;
    }

    pub fn count(&self) -> usize {
        self.symbols.len()
    }

    pub fn find(&self, name: &str) -> Option<&SymbolEntry> {
        if let Some(&idx) = self.symbols.get(name) {
            return self.entries.get(idx);
        }
        self.parent.as_deref().and_then(|p| p.find(name))
    }

    pub fn find_builtin_symbol(&self, name: &str) -> Option<&SymbolEntry> {
        if !self.builtin {
            return self
                .parent
                .as_deref()
                .and_then(|p| p.find_builtin_symbol(name));
        }
        self.find(name)
    }

    pub fn is_type(&self, name: &str) -> bool {
        self.find(name)
            .map(|s| s.kind == SymbolKind::Type)
            .unwrap_or(false)
    }

    pub fn is_builtin_type(&self, name: &str) -> bool {
        if !self.builtin {
            return self
                .parent
                .as_deref()
                .map(|p| p.is_builtin_type(name))
                .unwrap_or(false);
        }
        self.is_type(name)
    }

    pub fn would_shadow_symbols_from(&self, other: &RustSymbolTable) -> bool {
        let (smaller, larger) = if self.count() > other.count() {
            (other, self)
        } else {
            (self, other)
        };
        smaller
            .symbols
            .keys()
            .any(|k| larger.symbols.contains_key(k))
    }

    pub fn add_symbol(&mut self, id: usize, kind: SymbolKind, name: &str) -> Result<(), String> {
        let existing_in_chain_is_func = self
            .find(name)
            .map(|s| s.kind == SymbolKind::FunctionDeclaration)
            .unwrap_or(false);
        let parent_has = self
            .parent
            .as_deref()
            .and_then(|p| p.find(name))
            .is_some();

        match decide_symbol_add(
            name.is_empty(),
            kind == SymbolKind::FunctionDeclaration,
            existing_in_chain_is_func,
            self.at_module_boundary,
            parent_has,
        ) {
            SymbolAddDecision::IgnoreNameless => Ok(()),
            SymbolAddDecision::ChainFunctionOverload => {
                let prev_id = self.find(name).map(|s| s.id);
                let idx = self.entries.len();
                self.entries.push(SymbolEntry {
                    id,
                    kind,
                    name: name.to_string(),
                    next_overload: prev_id,
                });
                self.symbols.insert(name.to_string(), idx);
                Ok(())
            }
            SymbolAddDecision::RejectModuleBoundaryDuplicate => {
                Err(format_duplicate_symbol_error(name))
            }
            SymbolAddDecision::InsertLocal => {
                let idx = self.entries.len();
                self.entries.push(SymbolEntry {
                    id,
                    kind,
                    name: name.to_string(),
                    next_overload: None,
                });
                let prev = self.symbols.insert(name.to_string(), idx);
                if prev.is_some() {
                    Err(format_duplicate_symbol_error(name))
                } else {
                    Ok(())
                }
            }
        }
    }

    pub fn inject_symbol(&mut self, id: usize, kind: SymbolKind, name: &str) {
        let idx = self.entries.len();
        self.entries.push(SymbolEntry {
            id,
            kind,
            name: name.to_string(),
            next_overload: None,
        });
        self.symbols.insert(name.to_string(), idx);
    }

    pub fn remove_symbol(&mut self, name: &str) -> Option<SymbolEntry> {
        self.symbols
            .remove(name)
            .and_then(|idx| self.entries.get(idx).cloned())
    }

    pub fn rename_symbol(&mut self, old_name: &str, new_name: &str) -> Result<(), String> {
        let idx = match self.symbols.get(old_name).copied() {
            Some(i) => i,
            None => return Ok(()),
        };
        let (id, kind) = {
            let entry = &mut self.entries[idx];
            entry.name = new_name.to_string();
            (entry.id, entry.kind)
        };
        // Note: per SkSLSymbolTable.h, old_name continues to exist in the table and point to the symbol.
        self.add_symbol(id, kind, new_name)
    }

    pub fn get_all_symbols(&self) -> Vec<(&str, &SymbolEntry)> {
        let mut out: Vec<(&str, &SymbolEntry)> = self
            .symbols
            .iter()
            .filter_map(|(k, &idx)| self.entries.get(idx).map(|e| (k.as_str(), e)))
            .collect();
        out.sort_by_key(|(k, _)| *k);
        out
    }
}
