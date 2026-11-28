//! Safe Rust implementation of SkSL module types, dependency metadata, element shrinking rules,
//! and Graphite module data storage (`SkSLModule.cpp`, `SkSLModuleDataDefault.cpp`,
//! `SkSLModuleLoader.cpp`).

use std::sync::{Mutex, OnceLock};

/// Discriminants matching `SkSL::ModuleType` (`int8_t`) in `src/sksl/SkSLModule.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ModuleType {
    Program = 0,
    Unknown = 1,
    SkslShared = 2,
    SkslCompute = 3,
    SkslFrag = 4,
    SkslGpu = 5,
    SkslPublic = 6,
    SkslRtShader = 7,
    SkslVert = 8,
    SkslGraphiteFrag = 9,
    SkslGraphiteVert = 10,
}

impl ModuleType {
    pub const fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Program),
            1 => Some(Self::Unknown),
            2 => Some(Self::SkslShared),
            3 => Some(Self::SkslCompute),
            4 => Some(Self::SkslFrag),
            5 => Some(Self::SkslGpu),
            6 => Some(Self::SkslPublic),
            7 => Some(Self::SkslRtShader),
            8 => Some(Self::SkslVert),
            9 => Some(Self::SkslGraphiteFrag),
            10 => Some(Self::SkslGraphiteVert),
            _ => None,
        }
    }

    /// Null-terminated module name matching `SkSL::ModuleTypeToString` in `SkSLModule.cpp`.
    pub const fn to_cstr(self) -> &'static [u8] {
        match self {
            Self::SkslShared => b"sksl_shared\0",
            Self::SkslCompute => b"sksl_compute\0",
            Self::SkslFrag => b"sksl_frag\0",
            Self::SkslGpu => b"sksl_gpu\0",
            Self::SkslPublic => b"sksl_public\0",
            Self::SkslRtShader => b"sksl_rt_shader\0",
            Self::SkslVert => b"sksl_vert\0",
            Self::SkslGraphiteFrag => b"sksl_graphite_frag\0",
            Self::SkslGraphiteVert => b"sksl_graphite_vert\0",
            Self::Program | Self::Unknown => b"unknown\0",
        }
    }

    pub fn to_str(self) -> &'static str {
        let b = self.to_cstr();
        core::str::from_utf8(&b[..b.len() - 1]).unwrap()
    }

    /// Filename passed to `GetModuleData(type, filename)` in `SkSLModuleLoader.cpp`.
    pub const fn filename_cstr(self) -> &'static [u8] {
        match self {
            Self::SkslShared => b"sksl_shared.sksl\0",
            Self::SkslCompute => b"sksl_compute.sksl\0",
            Self::SkslFrag => b"sksl_frag.sksl\0",
            Self::SkslGpu => b"sksl_gpu.sksl\0",
            Self::SkslPublic => b"sksl_public.sksl\0",
            Self::SkslRtShader => b"sksl_rt_shader.sksl\0",
            Self::SkslVert => b"sksl_vert.sksl\0",
            Self::SkslGraphiteFrag => b"sksl_graphite_frag.sksl\0",
            Self::SkslGraphiteVert => b"sksl_graphite_vert.sksl\0",
            Self::Program | Self::Unknown => b"unknown.sksl\0",
        }
    }
}

/// Discriminants matching `SkSL::ProgramKind` (`int8_t`) in `src/sksl/SkSLProgramKind.h`.
#[repr(i8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProgramKind {
    Fragment = 0,
    Vertex = 1,
    Compute = 2,
    GraphiteFragment = 3,
    GraphiteVertex = 4,
    RuntimeColorFilter = 5,
    RuntimeShader = 6,
    RuntimeBlender = 7,
    PrivateRuntimeColorFilter = 8,
    PrivateRuntimeShader = 9,
    PrivateRuntimeBlender = 10,
    MeshVertex = 11,
    MeshFragment = 12,
}

/// Discriminants matching `SkSL::ProgramElementKind` in `src/sksl/ir/SkSLIRNode.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProgramElementKind {
    Extension = 0,
    Function = 1,
    FunctionPrototype = 2,
    GlobalVar = 3,
    InterfaceBlock = 4,
    Modifiers = 5,
    StructDefinition = 6,
}

/// Action returned by `classify_module_element_for_shrink` matching `compile_and_shrink`
/// in `src/sksl/SkSLModuleLoader.cpp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ModuleElementAction {
    Keep = 0,
    Remove = 1,
    Unsupported = 2,
}

/// Decides whether a compiled module `ProgramElement` should be kept, stripped, or flagged
/// unsupported during `compile_and_shrink`.
pub const fn classify_module_element_for_shrink(kind: i32) -> ModuleElementAction {
    match kind {
        1 | 3 | 4 | 6 => ModuleElementAction::Keep, // Function, GlobalVar, InterfaceBlock, StructDefinition
        2 => ModuleElementAction::Remove,           // FunctionPrototype
        _ => ModuleElementAction::Unsupported,
    }
}

/// Returns the `ProgramKind` used to compile a built-in SkSL module.
pub const fn module_program_kind(module_type: ModuleType) -> Option<ProgramKind> {
    match module_type {
        ModuleType::SkslShared
        | ModuleType::SkslGpu
        | ModuleType::SkslFrag
        | ModuleType::SkslPublic
        | ModuleType::SkslRtShader => Some(ProgramKind::Fragment),
        ModuleType::SkslVert => Some(ProgramKind::Vertex),
        ModuleType::SkslCompute => Some(ProgramKind::Compute),
        ModuleType::SkslGraphiteFrag => Some(ProgramKind::GraphiteFragment),
        ModuleType::SkslGraphiteVert => Some(ProgramKind::GraphiteVertex),
        ModuleType::Program | ModuleType::Unknown => None,
    }
}

/// Returns the parent module in the `ModuleLoader` inheritance chain (`None` = root module).
pub const fn module_parent(module_type: ModuleType) -> Option<ModuleType> {
    match module_type {
        ModuleType::SkslShared => None,
        ModuleType::SkslPublic | ModuleType::SkslGpu => Some(ModuleType::SkslShared),
        ModuleType::SkslRtShader => Some(ModuleType::SkslPublic),
        ModuleType::SkslFrag | ModuleType::SkslVert | ModuleType::SkslCompute => {
            Some(ModuleType::SkslGpu)
        }
        ModuleType::SkslGraphiteFrag => Some(ModuleType::SkslFrag),
        ModuleType::SkslGraphiteVert => Some(ModuleType::SkslVert),
        ModuleType::Program | ModuleType::Unknown => None,
    }
}

/// Returns the built-in module index `0..7` for the 7 statically embedded SkSL modules,
/// or `None` for Graphite / non-module types.
pub const fn static_module_data_index(module_type: ModuleType) -> Option<usize> {
    match module_type {
        ModuleType::SkslShared => Some(0),
        ModuleType::SkslCompute => Some(1),
        ModuleType::SkslFrag => Some(2),
        ModuleType::SkslGpu => Some(3),
        ModuleType::SkslPublic => Some(4),
        ModuleType::SkslRtShader => Some(5),
        ModuleType::SkslVert => Some(6),
        _ => None,
    }
}

struct GraphiteModuleStore {
    frag: String,
    vert: String,
}

fn graphite_store() -> &'static Mutex<GraphiteModuleStore> {
    static STORE: OnceLock<Mutex<GraphiteModuleStore>> = OnceLock::new();
    STORE.get_or_init(|| {
        Mutex::new(GraphiteModuleStore {
            frag: String::new(),
            vert: String::new(),
        })
    })
}

/// Registers the Graphite fragment and vertex module strings (`SkSL::Loader::SetGraphiteModuleData`).
///
/// Returns `Ok(())` on first non-empty initialization; returns `Err` if already initialized or empty
/// (matching the `SkASSERT`s in `SkSLModuleDataDefault.cpp`).
pub fn set_graphite_module_data(frag: &str, vert: &str) -> Result<(), &'static str> {
    let mut guard = graphite_store().lock().unwrap();
    if !guard.frag.is_empty() {
        return Err("We should only initialize this once");
    }
    guard.frag.clear();
    guard.frag.push_str(frag);
    guard.vert.clear();
    guard.vert.push_str(vert);
    if guard.frag.is_empty() || guard.vert.is_empty() {
        return Err("Graphite module data must be non-empty");
    }
    Ok(())
}

/// Retrieves registered Graphite module data for `SkslGraphiteFrag` or `SkslGraphiteVert`.
pub fn get_graphite_module_data(module_type: ModuleType) -> Option<String> {
    let guard = graphite_store().lock().unwrap();
    match module_type {
        ModuleType::SkslGraphiteFrag => Some(guard.frag.clone()),
        ModuleType::SkslGraphiteVert => Some(guard.vert.clone()),
        _ => None,
    }
}
