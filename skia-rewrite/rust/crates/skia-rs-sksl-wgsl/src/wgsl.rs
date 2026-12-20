//! Safe Rust port of Google Skia's `SkSLWGSLCodeGenerator.cpp`.
//!
//! Converts a lowered SkSL `ProgramIr` into WebGPU Shading Language (`WGSL`) source
//! matching Skia's C++ `SkSL::ToWGSL` byte-for-byte.

use crate::{FxHashMap, FxHashSet};

use crate::types::{
    is_subgroup_builtin, layout_flag, modifier_flag, to_string_f32, BuiltinTypeTag, Diagnostic,
    ExprId, ExprIr, ExprNode, FieldAccessOwnerKind, FieldIr, FuncDeclId, IncludeSyntheticCode,
    IntrinsicKind, Layout, LiteralValue, MemoryLayout, MemoryLayoutStandard, NumberKind,
    OperatorKind, OperatorPrecedence, Position, PrettyPrint, ProgramElementIr, ProgramIr,
    ProgramKind, SpvDim, StmtId, StmtIr, SwitchCaseIr, SwizzleComponent, TextureAccess, TypeId,
    TypeIr, TypeKind, VarId, VarIr, VariableStorage, WgslOutput, WgslSettings, WgslShaderCaps,
    INVALID_ID, K_SHARPEN_TEXTURES_BIAS, SK_CLOCKWISE_BUILTIN, SK_FRAGCOORD_BUILTIN,
    SK_GLOBALINVOCATIONID_BUILTIN, SK_INSTANCEID_BUILTIN, SK_LASTFRAGCOLOR_BUILTIN,
    SK_LOCALINVOCATIONID_BUILTIN, SK_LOCALINVOCATIONINDEX_BUILTIN, SK_NUMWORKGROUPS_BUILTIN,
    SK_POINTSIZE_BUILTIN, SK_POSITION_BUILTIN, SK_SAMPLEMASKIN_BUILTIN, SK_SAMPLEMASK_BUILTIN,
    SK_SUBGROUPID_BUILTIN, SK_SUBGROUPINVOCATIONID_BUILTIN, SK_SUBGROUPSIZE_BUILTIN,
    SK_VERTEXID_BUILTIN, SK_WORKGROUPID_BUILTIN,
};

const K_SAMPLER_SUFFIX: &str = "_Sampler";
const K_TEXTURE_SUFFIX: &str = "_Texture";

// Function dependency bitmask (matches WGSLFunctionDependency in SkSLWGSLCodeGenerator.cpp)
const DEP_NONE: u8 = 0;
const DEP_PIPELINE_INPUTS: u8 = 1 << 0;
const DEP_PIPELINE_OUTPUTS: u8 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Builtin {
    VertexIndex,
    InstanceIndex,
    Position,
    LastFragColor,
    FrontFacing,
    #[allow(dead_code)]
    SampleIndex,
    #[allow(dead_code)]
    FragDepth,
    SampleMaskIn,
    SampleMask,
    LocalInvocationId,
    LocalInvocationIndex,
    GlobalInvocationId,
    WorkgroupId,
    NumWorkgroups,
    SubgroupSize,
    SubgroupId,
    SubgroupInvocationId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Delimiter {
    Comma,
    #[allow(dead_code)]
    Semicolon,
    #[allow(dead_code)]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PtrAddressSpace {
    Function,
    #[allow(dead_code)]
    Private,
    #[allow(dead_code)]
    Storage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AssembleMode {
    Auto,
    UsedMultipleTimes,
    ForceLet,
}

#[derive(Default)]
struct ProgramRequirements {
    dependencies: FxHashMap<FuncDeclId, u8>,
    pixel_local_extension: bool,
}

#[derive(Default)]
struct WrittenPolyfills {
    inverse: [bool; 3],
    outer_product: [[bool; 3]; 3],
}

#[derive(Debug, Clone)]
struct FieldPolyfillInfo {
    interface_block_var: VarId,
    instance_name: String,
    replacement_name: String,
    is_array: bool,
    is_matrix: bool,
    was_accessed: bool,
}

enum LValue {
    Pointer(String),
    VectorComponent(String),
    Swizzle {
        name: String,
        base_wgsl_type: String,
        components: Vec<SwizzleComponent>,
        untouched_components: Vec<SwizzleComponent>,
        reintegration_swizzle: Vec<SwizzleComponent>,
        reintegrate_new_value_first: bool,
    },
}

impl LValue {
    fn new_swizzle(
        name: String,
        base_wgsl_type: String,
        full_slot_count: usize,
        components: Vec<SwizzleComponent>,
    ) -> Self {
        let mut used = [false; 4];
        for &c in &components {
            let idx = (c as i8) as usize;
            if idx < 4 {
                used[idx] = true;
            }
        }

        let mut untouched = Vec::new();
        for index in 0..full_slot_count {
            if !used[index] {
                untouched.push(SwizzleComponent::from_i8(index as i8));
            }
        }

        let mut reintegration = vec![SwizzleComponent::X; full_slot_count];
        let mut reintegrate_index: i8 = 0;

        let reintegrate_new_value_first = used[0];
        if reintegrate_new_value_first {
            for &c in &components {
                reintegration[(c as i8) as usize] = SwizzleComponent::from_i8(reintegrate_index);
                reintegrate_index += 1;
            }
            for index in 0..full_slot_count {
                if !used[index] {
                    reintegration[index] = SwizzleComponent::from_i8(reintegrate_index);
                    reintegrate_index += 1;
                }
            }
        } else {
            for index in 0..full_slot_count {
                if !used[index] {
                    reintegration[index] = SwizzleComponent::from_i8(reintegrate_index);
                    reintegrate_index += 1;
                }
            }
            for &c in &components {
                reintegration[(c as i8) as usize] = SwizzleComponent::from_i8(reintegrate_index);
                reintegrate_index += 1;
            }
        }

        Self::Swizzle {
            name,
            base_wgsl_type,
            components,
            untouched_components: untouched,
            reintegration_swizzle: reintegration,
            reintegrate_new_value_first,
        }
    }

    fn load(&self) -> String {
        match self {
            Self::Pointer(n) | Self::VectorComponent(n) => n.clone(),
            Self::Swizzle {
                name, components, ..
            } => format!("{}.{}", name, SwizzleComponent::mask_string(components)),
        }
    }

    fn store(&self, value: &str) -> String {
        match self {
            Self::Pointer(n) | Self::VectorComponent(n) => format!("{} = {};", n, value),
            Self::Swizzle {
                name,
                base_wgsl_type,
                untouched_components,
                reintegration_swizzle,
                reintegrate_new_value_first,
                ..
            } => {
                let mut result = String::new();
                result.push_str(name);
                result.push_str(" = ");

                if untouched_components.is_empty() {
                    result.push('(');
                    result.push_str(value);
                    result.push(')');
                } else if *reintegrate_new_value_first {
                    result.push_str(base_wgsl_type);
                    result.push_str("((");
                    result.push_str(value);
                    result.push_str("), ");
                    result.push_str(name);
                    result.push('.');
                    result.push_str(&SwizzleComponent::mask_string(untouched_components));
                    result.push(')');
                } else {
                    result.push_str(base_wgsl_type);
                    result.push('(');
                    result.push_str(name);
                    result.push('.');
                    result.push_str(&SwizzleComponent::mask_string(untouched_components));
                    result.push_str(", (");
                    result.push_str(value);
                    result.push_str("))");
                }

                if !SwizzleComponent::is_identity(reintegration_swizzle) {
                    result.push('.');
                    result.push_str(&SwizzleComponent::mask_string(reintegration_swizzle));
                }

                result.push(';');
                result
            }
        }
    }
}

// ============================================================================
// Helper functions
// ============================================================================

fn operator_name(op: OperatorKind) -> &'static str {
    match op {
        OperatorKind::LogicalXor => " != ",
        _ => op.operator_name(),
    }
}

pub fn is_reserved_word(word: &str) -> bool {
    matches!(
        word,
        // Used by SkSL:
        "FSIn"
            | "FSOut"
            | "VSIn"
            | "VSOut"
            | "CSIn"
            | "_globalUniforms"
            | "_GlobalUniforms"
            | "_return"
            | "_stageIn"
            | "_stageOut"
            // Keywords: https://www.w3.org/TR/WGSL/#keyword-summary
            | "alias"
            | "break"
            | "case"
            | "const"
            | "const_assert"
            | "continue"
            | "continuing"
            | "default"
            | "diagnostic"
            | "discard"
            | "else"
            | "enable"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "let"
            | "loop"
            | "override"
            | "requires"
            | "return"
            | "struct"
            | "switch"
            | "true"
            | "var"
            | "while"
            // Pre-declared types: https://www.w3.org/TR/WGSL/#predeclared-types
            | "bool"
            | "f16"
            | "f32"
            | "i32"
            | "u32"
            // ... and pre-declared type generators:
            | "array"
            | "atomic"
            | "mat2x2"
            | "mat2x3"
            | "mat2x4"
            | "mat3x2"
            | "mat3x3"
            | "mat3x4"
            | "mat4x2"
            | "mat4x3"
            | "mat4x4"
            | "ptr"
            | "texture_1d"
            | "texture_2d"
            | "texture_2d_array"
            | "texture_3d"
            | "texture_cube"
            | "texture_cube_array"
            | "texture_multisampled_2d"
            | "texture_storage_1d"
            | "texture_storage_2d"
            | "texture_storage_2d_array"
            | "texture_storage_3d"
            | "vec2"
            | "vec3"
            | "vec4"
            // Pre-declared enumerants: https://www.w3.org/TR/WGSL/#predeclared-enumerants
            | "read"
            | "write"
            | "read_write"
            | "function"
            | "private"
            | "workgroup"
            | "uniform"
            | "storage"
            | "perspective"
            | "linear"
            | "flat"
            | "center"
            | "centroid"
            | "sample"
            | "vertex_index"
            | "instance_index"
            | "position"
            | "front_facing"
            | "frag_depth"
            | "local_invocation_id"
            | "local_invocation_index"
            | "global_invocation_id"
            | "workgroup_id"
            | "num_workgroups"
            | "sample_index"
            | "sample_mask"
            | "rgba8unorm"
            | "rgba8snorm"
            | "rgba8uint"
            | "rgba8sint"
            | "rgba16uint"
            | "rgba16sint"
            | "rgba16float"
            | "r32uint"
            | "r32sint"
            | "r32float"
            | "rg32uint"
            | "rg32sint"
            | "rg32float"
            | "rgba32uint"
            | "rgba32sint"
            | "rgba32float"
            | "bgra8unorm"
            // Reserved words: https://www.w3.org/TR/WGSL/#reserved-words
            | "_"
            | "NULL"
            | "Self"
            | "abstract"
            | "active"
            | "alignas"
            | "alignof"
            | "as"
            | "asm"
            | "asm_fragment"
            | "async"
            | "attribute"
            | "auto"
            | "await"
            | "become"
            | "binding_array"
            | "cast"
            | "catch"
            | "class"
            | "co_await"
            | "co_return"
            | "co_yield"
            | "coherent"
            | "column_major"
            | "common"
            | "compile"
            | "compile_fragment"
            | "concept"
            | "const_cast"
            | "consteval"
            | "constexpr"
            | "constinit"
            | "crate"
            | "debugger"
            | "decltype"
            | "delete"
            | "demote"
            | "demote_to_helper"
            | "do"
            | "dynamic_cast"
            | "enum"
            | "explicit"
            | "export"
            | "extends"
            | "extern"
            | "external"
            | "fallthrough"
            | "filter"
            | "final"
            | "finally"
            | "friend"
            | "from"
            | "fxgroup"
            | "get"
            | "goto"
            | "groupshared"
            | "highp"
            | "impl"
            | "implements"
            | "import"
            | "inline"
            | "instanceof"
            | "interface"
            | "layout"
            | "lowp"
            | "macro"
            | "macro_rules"
            | "match"
            | "mediump"
            | "meta"
            | "mod"
            | "module"
            | "move"
            | "mut"
            | "mutable"
            | "namespace"
            | "new"
            | "nil"
            | "noexcept"
            | "noinline"
            | "nointerpolation"
            | "noperspective"
            | "null"
            | "nullptr"
            | "of"
            | "operator"
            | "package"
            | "packoffset"
            | "partition"
            | "pass"
            | "patch"
            | "pixelfragment"
            | "precise"
            | "precision"
            | "premerge"
            | "priv"
            | "protected"
            | "pub"
            | "public"
            | "readonly"
            | "ref"
            | "regardless"
            | "register"
            | "reinterpret_cast"
            | "require"
            | "resource"
            | "restrict"
            | "self"
            | "set"
            | "shared"
            | "sizeof"
            | "smooth"
            | "snorm"
            | "static"
            | "static_assert"
            | "static_cast"
            | "std"
            | "subroutine"
            | "super"
            | "target"
            | "template"
            | "this"
            | "thread_local"
            | "throw"
            | "trait"
            | "try"
            | "type"
            | "typedef"
            | "typeid"
            | "typename"
            | "typeof"
            | "union"
            | "unless"
            | "unorm"
            | "unsafe"
            | "unsized"
            | "use"
            | "using"
            | "varying"
            | "virtual"
            | "volatile"
            | "wgsl"
            | "where"
            | "with"
            | "writeonly"
            | "yield"
    )
}

fn pipeline_struct_prefix(kind: ProgramKind) -> &'static str {
    if kind.is_vertex() {
        return "VS";
    }
    if kind.is_fragment() {
        return "FS";
    }
    if kind.is_compute() {
        return "CS";
    }
    ""
}

fn address_space_to_str(address_space: PtrAddressSpace) -> &'static str {
    match address_space {
        PtrAddressSpace::Function => "function",
        PtrAddressSpace::Private => "private",
        PtrAddressSpace::Storage => "storage",
    }
}

fn wgsl_builtin_name(builtin: Builtin) -> &'static str {
    match builtin {
        Builtin::VertexIndex => "@builtin(vertex_index)",
        Builtin::InstanceIndex => "@builtin(instance_index)",
        Builtin::Position => "@builtin(position)",
        Builtin::LastFragColor => "@color(0)",
        Builtin::FrontFacing => "@builtin(front_facing)",
        Builtin::SampleIndex => "@builtin(sample_index)",
        Builtin::FragDepth => "@builtin(frag_depth)",
        Builtin::SampleMask | Builtin::SampleMaskIn => "@builtin(sample_mask)",
        Builtin::LocalInvocationId => "@builtin(local_invocation_id)",
        Builtin::LocalInvocationIndex => "@builtin(local_invocation_index)",
        Builtin::GlobalInvocationId => "@builtin(global_invocation_id)",
        Builtin::WorkgroupId => "@builtin(workgroup_id)",
        Builtin::NumWorkgroups => "@builtin(num_workgroups)",
        Builtin::SubgroupSize => "@builtin(subgroup_size)",
        Builtin::SubgroupId => "@builtin(subgroup_id)",
        Builtin::SubgroupInvocationId => "@builtin(subgroup_invocation_id)",
    }
}

fn wgsl_builtin_type(builtin: Builtin, force_high_precision: bool) -> &'static str {
    match builtin {
        Builtin::VertexIndex => "u32",
        Builtin::InstanceIndex => "u32",
        Builtin::Position => "vec4<f32>",
        Builtin::LastFragColor => {
            if force_high_precision {
                "vec4<f32>"
            } else {
                "vec4<f16>"
            }
        }
        Builtin::FrontFacing => "bool",
        Builtin::SampleIndex => "u32",
        Builtin::FragDepth => "f32",
        Builtin::SampleMask => "u32",
        Builtin::SampleMaskIn => "u32",
        Builtin::LocalInvocationId => "vec3<u32>",
        Builtin::LocalInvocationIndex => "u32",
        Builtin::GlobalInvocationId => "vec3<u32>",
        Builtin::WorkgroupId => "vec3<u32>",
        Builtin::NumWorkgroups => "vec3<u32>",
        Builtin::SubgroupSize | Builtin::SubgroupId | Builtin::SubgroupInvocationId => "u32",
    }
}

fn needs_builtin_type_conversion(v: &VarIr) -> Option<&'static str> {
    match v.layout.builtin {
        SK_VERTEXID_BUILTIN | SK_INSTANCEID_BUILTIN => Some("i32"),
        _ => None,
    }
}

fn builtin_from_sksl_name(builtin: i32) -> Option<Builtin> {
    match builtin {
        SK_POSITION_BUILTIN | SK_FRAGCOORD_BUILTIN => Some(Builtin::Position),
        SK_VERTEXID_BUILTIN => Some(Builtin::VertexIndex),
        SK_INSTANCEID_BUILTIN => Some(Builtin::InstanceIndex),
        SK_LASTFRAGCOLOR_BUILTIN => Some(Builtin::LastFragColor),
        SK_CLOCKWISE_BUILTIN => Some(Builtin::FrontFacing),
        SK_SAMPLEMASKIN_BUILTIN => Some(Builtin::SampleMaskIn),
        SK_SAMPLEMASK_BUILTIN => Some(Builtin::SampleMask),
        SK_NUMWORKGROUPS_BUILTIN => Some(Builtin::NumWorkgroups),
        SK_WORKGROUPID_BUILTIN => Some(Builtin::WorkgroupId),
        SK_LOCALINVOCATIONID_BUILTIN => Some(Builtin::LocalInvocationId),
        SK_GLOBALINVOCATIONID_BUILTIN => Some(Builtin::GlobalInvocationId),
        SK_LOCALINVOCATIONINDEX_BUILTIN => Some(Builtin::LocalInvocationIndex),
        SK_SUBGROUPSIZE_BUILTIN => Some(Builtin::SubgroupSize),
        SK_SUBGROUPID_BUILTIN => Some(Builtin::SubgroupId),
        SK_SUBGROUPINVOCATIONID_BUILTIN => Some(Builtin::SubgroupInvocationId),
        _ => None,
    }
}

fn delimiter_to_str(delimiter: Delimiter) -> &'static str {
    match delimiter {
        Delimiter::Comma => ",",
        Delimiter::Semicolon => ";",
        Delimiter::None => "",
    }
}

fn binary_op_is_ambiguous_in_wgsl(op: OperatorKind) -> bool {
    matches!(
        op,
        OperatorKind::LogicalOr
            | OperatorKind::LogicalAnd
            | OperatorKind::BitwiseOr
            | OperatorKind::BitwiseAnd
            | OperatorKind::BitwiseXor
            | OperatorKind::Shl
            | OperatorKind::Shr
            | OperatorKind::Lt
            | OperatorKind::Gt
            | OperatorKind::LtEq
            | OperatorKind::GtEq
    )
}

fn generate_inverse2x2(scalar_name: &str, suffix: &str) -> String {
    format!(
        "fn inverse_2x2{suffix}(m: mat2x2<{scalar_name}>) -> mat2x2<{scalar_name}> {{\n\
         return mat2x2<{scalar_name}>(m[1].y, -m[0].y, -m[1].x, m[0].x) * (1/determinant(m));\n\
         }}\n"
    )
}

fn generate_inverse3x3(scalar_name: &str, suffix: &str) -> String {
    format!(
        "fn inverse_3x3{suffix}(m: mat3x3<{scalar_name}>) -> mat3x3<{scalar_name}> {{\n\
         let a00 = m[0].x; let a01 = m[0].y; let a02 = m[0].z;\n\
         let a10 = m[1].x; let a11 = m[1].y; let a12 = m[1].z;\n\
         let a20 = m[2].x; let a21 = m[2].y; let a22 = m[2].z;\n\
         let b01 =  a22*a11 - a12*a21;\n\
         let b11 = -a22*a10 + a12*a20;\n\
         let b21 =  a21*a10 - a11*a20;\n\
         let det = a00*b01 + a01*b11 + a02*b21;\n\
         return mat3x3<{scalar_name}>(b01, (-a22*a01 + a02*a21), ( a12*a01 - a02*a11),\n\
         b11, ( a22*a00 - a02*a20), (-a12*a00 + a02*a10),\n\
         b21, (-a21*a00 + a01*a20), ( a11*a00 - a01*a10)) * (1/det);\n\
         }}\n"
    )
}

fn generate_inverse4x4(scalar_name: &str, suffix: &str) -> String {
    format!(
        "fn inverse_4x4{suffix}(m: mat4x4<{scalar_name}>) -> mat4x4<{scalar_name}>{{\n\
         let a00 = m[0].x; let a01 = m[0].y; let a02 = m[0].z; let a03 = m[0].w;\n\
         let a10 = m[1].x; let a11 = m[1].y; let a12 = m[1].z; let a13 = m[1].w;\n\
         let a20 = m[2].x; let a21 = m[2].y; let a22 = m[2].z; let a23 = m[2].w;\n\
         let a30 = m[3].x; let a31 = m[3].y; let a32 = m[3].z; let a33 = m[3].w;\n\
         let b00 = a00*a11 - a01*a10;\n\
         let b01 = a00*a12 - a02*a10;\n\
         let b02 = a00*a13 - a03*a10;\n\
         let b03 = a01*a12 - a02*a11;\n\
         let b04 = a01*a13 - a03*a11;\n\
         let b05 = a02*a13 - a03*a12;\n\
         let b06 = a20*a31 - a21*a30;\n\
         let b07 = a20*a32 - a22*a30;\n\
         let b08 = a20*a33 - a23*a30;\n\
         let b09 = a21*a32 - a22*a31;\n\
         let b10 = a21*a33 - a23*a31;\n\
         let b11 = a22*a33 - a23*a32;\n\
         let det = b00*b11 - b01*b10 + b02*b09 + b03*b08 - b04*b07 + b05*b06;\n\
         return mat4x4<{scalar_name}>(a11*b11 - a12*b10 + a13*b09,\n\
         a02*b10 - a01*b11 - a03*b09,\n\
         a31*b05 - a32*b04 + a33*b03,\n\
         a22*b04 - a21*b05 - a23*b03,\n\
         a12*b08 - a10*b11 - a13*b07,\n\
         a00*b11 - a02*b08 + a03*b07,\n\
         a32*b02 - a30*b05 - a33*b01,\n\
         a20*b05 - a22*b02 + a23*b01,\n\
         a10*b10 - a11*b08 + a13*b06,\n\
         a01*b08 - a00*b10 - a03*b06,\n\
         a30*b04 - a31*b02 + a33*b00,\n\
         a21*b02 - a20*b04 - a23*b00,\n\
         a11*b07 - a10*b09 - a12*b06,\n\
         a00*b09 - a01*b07 + a02*b06,\n\
         a31*b01 - a30*b03 - a32*b00,\n\
         a20*b03 - a21*b01 + a22*b00) * (1/det);\n\
         }}\n"
    )
}

fn gen_outer_product_fn(scalar_name: &str, suffix: &str, c: i32, r: i32) -> String {
    format!(
        "fn outer_product_{c}x{r}{suffix}(a: vec{r}<{scalar_name}>, b: vec{c}<{scalar_name}>) -> mat{c}x{r}<{scalar_name}> {{\n\
         var m : mat{c}x{r}<{scalar_name}>;\n\
         for (var c = 0; c < {c}; c++) {{ m[c] = a * b[c]; }}\n\
         return m;\n\
         }}\n"
    )
}

// ============================================================================
// Public Entry Point
// ============================================================================

/// Generates WGSL code from a lowered `ProgramIr`.
pub fn generate_wgsl(
    prog: &ProgramIr,
    caps: &WgslShaderCaps,
    settings: &WgslSettings,
) -> WgslOutput {
    let mut owned_prog = prog.clone();
    owned_prog.ensure_write_counts();
    let mut generator = WgslGenerator::new(owned_prog, *caps, *settings);
    generator.generate_code();
    WgslOutput {
        code: generator.out,
        errors: generator.errors,
    }
}

// ============================================================================
// WGSL Code Generator
// ============================================================================

struct WgslGenerator {
    prog: ProgramIr,
    caps: WgslShaderCaps,
    settings: WgslSettings,
    program_kind: ProgramKind,
    pretty_print: PrettyPrint,
    gen_synthetic_code: IncludeSyntheticCode,

    header: String,
    out: String,
    errors: Vec<Diagnostic>,

    interface_block_name_map: FxHashMap<TypeId, String>,
    requirements: ProgramRequirements,
    pipeline_inputs: Vec<VarId>,
    pipeline_outputs: Vec<VarId>,

    f32_polyfills: WrittenPolyfills,
    f16_polyfills: WrittenPolyfills,

    field_polyfill_map: FxHashMap<(TypeId, usize), FieldPolyfillInfo>,
    synthetic_global_uniforms_struct: Option<TypeId>,

    indentation: i32,
    at_line_start: bool,
    has_unconditional_return: bool,
    at_function_scope: bool,
    needs_const_eval_workaround: bool,
    conditional_scope_depth: i32,
    local_size_x: i32,
    local_size_y: i32,
    local_size_z: i32,
    scratch_count: i32,
}

impl WgslGenerator {
    fn new(prog: ProgramIr, caps: WgslShaderCaps, settings: WgslSettings) -> Self {
        Self {
            prog,
            caps,
            settings,
            program_kind: ProgramKind::from_i8(settings.kind),
            pretty_print: PrettyPrint::from_u8(settings.pretty_print),
            gen_synthetic_code: IncludeSyntheticCode::from_u8(settings.include_synthetic_code),
            header: String::new(),
            out: String::new(),
            errors: Vec::new(),
            interface_block_name_map: FxHashMap::default(),
            requirements: ProgramRequirements::default(),
            pipeline_inputs: Vec::new(),
            pipeline_outputs: Vec::new(),
            f32_polyfills: WrittenPolyfills::default(),
            f16_polyfills: WrittenPolyfills::default(),
            field_polyfill_map: FxHashMap::default(),
            synthetic_global_uniforms_struct: None,
            indentation: 0,
            at_line_start: false,
            has_unconditional_return: false,
            at_function_scope: false,
            needs_const_eval_workaround: false,
            conditional_scope_depth: 0,
            local_size_x: 1,
            local_size_y: 1,
            local_size_z: 1,
            scratch_count: 0,
        }
    }

    fn error(&mut self, pos: Position, message: String) {
        self.errors.push(Diagnostic { pos, message });
    }

    #[inline]
    fn resolved_type_id(&self, id: TypeId) -> TypeId {
        let r = self.prog.ty(id).resolved_type;
        if r == INVALID_ID {
            id
        } else {
            r
        }
    }

    #[inline]
    fn component_type_id(&self, id: TypeId) -> TypeId {
        let c = self.prog.ty(id).component_type;
        if c == INVALID_ID {
            id
        } else {
            c
        }
    }

    fn type_is_low_precision_with(&self, type_id: TypeId, f16_available: bool) -> bool {
        let ty = self.prog.ty(type_id);
        let comp = self.prog.ty(self.component_type_id(type_id));
        f16_available && comp.is_float() && !ty.high_precision
    }

    fn type_is_low_precision(&self, type_id: TypeId) -> bool {
        self.type_is_low_precision_with(type_id, !self.settings.force_high_precision)
    }

    fn to_scalar_type(&self, type_id: TypeId, f16_available: bool) -> String {
        let ty = self.prog.ty(type_id);
        match ty.number_kind {
            NumberKind::Float => {
                if self.type_is_low_precision_with(type_id, f16_available) {
                    "f16".to_owned()
                } else {
                    "f32".to_owned()
                }
            }
            NumberKind::Signed => "i32".to_owned(),
            NumberKind::Unsigned => "u32".to_owned(),
            NumberKind::Boolean => "bool".to_owned(),
            NumberKind::Nonnumeric => ty.name.clone(),
        }
    }

    fn to_wgsl_type(
        &self,
        raw_type_id: TypeId,
        layout: Option<&Layout>,
        force_high_precision: bool,
    ) -> String {
        let type_id = self.resolved_type_id(raw_type_id);
        let ty = self.prog.ty(type_id);
        let f16_available = !self.settings.force_high_precision && !force_high_precision;

        match ty.type_kind {
            TypeKind::Scalar => self.to_scalar_type(type_id, f16_available),
            TypeKind::Atomic => "atomic<u32>".to_owned(),
            TypeKind::Vector => {
                let ct = self.to_scalar_type(self.component_type_id(type_id), f16_available);
                format!("vec{}<{}>", ty.columns, ct)
            }
            TypeKind::Matrix => {
                let ct = self.to_scalar_type(self.component_type_id(type_id), f16_available);
                format!("mat{}x{}<{}>", ty.columns, ty.rows, ct)
            }
            TypeKind::Array => {
                let mut result = format!(
                    "array<{}",
                    self.to_wgsl_type(self.component_type_id(type_id), layout, false)
                );
                if !ty.is_unsized_array() {
                    result.push_str(", ");
                    result.push_str(&ty.columns.to_string());
                }
                result.push('>');
                result
            }
            TypeKind::Texture => {
                if ty.builtin_tag == BuiltinTypeTag::WriteOnlyTexture2D {
                    let mut result = String::from("texture_storage_2d<");
                    let pixel_format = layout
                        .map(|l| l.flags & layout_flag::ALL_PIXEL_FORMATS)
                        .unwrap_or(0);
                    match pixel_format {
                        layout_flag::RGBA8 => {
                            result.push_str("rgba8unorm, write>");
                        }
                        layout_flag::RGBA32F => {
                            result.push_str("rgba32float, write>");
                        }
                        layout_flag::R32F => {
                            result.push_str("r32float, write>");
                        }
                        _ => {
                            result.push_str("write>");
                        }
                    }
                    return result;
                }
                if ty.builtin_tag == BuiltinTypeTag::ReadOnlyTexture2D {
                    return "texture_2d<f32>".to_owned();
                }
                ty.name.clone()
            }
            _ => ty.name.clone(),
        }
    }

    fn to_ptr_type(
        &self,
        type_id: TypeId,
        layout: Option<&Layout>,
        address_space: PtrAddressSpace,
    ) -> String {
        format!(
            "ptr<{}, {}>",
            address_space_to_str(address_space),
            self.to_wgsl_type(type_id, layout, false)
        )
    }

    fn is_in_global_uniforms(&self, var_id: VarId) -> bool {
        let var = self.prog.var(var_id);
        var.storage == VariableStorage::Global
            && (var.modifier_flags & modifier_flag::UNIFORM) != 0
            && !self.prog.ty(var.type_id).is_opaque()
            && var.interface_block_type == INVALID_ID
    }

    fn is_nontrivial_expression(&self, expr_id: ExprId) -> bool {
        let expr = self.prog.expr(expr_id);
        if matches!(
            expr.kind,
            ExprIr::VariableReference { .. } | ExprIr::Literal { .. }
        ) {
            return false;
        }
        if self.prog.ty(expr.expr_type).is_vector() && self.prog.is_constant_expression(expr_id) {
            return false;
        }
        true
    }

    fn all_arguments_constant(&self, args: &[ExprId]) -> bool {
        args.iter()
            .all(|&a| self.prog.get_constant_value_or_null(a).is_some())
    }

    // ========================================================================
    // Output stream helpers
    // ========================================================================

    fn write(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if self.at_line_start && self.pretty_print == PrettyPrint::Yes {
            for _ in 0..self.indentation {
                self.out.push_str("  ");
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

    fn assemble_name(&mut self, name: &str) -> String {
        if name.is_empty() {
            let n = self.scratch_count;
            self.scratch_count += 1;
            return format!("_skAnonymous{}", n);
        }
        if name.starts_with("_sk") || name.starts_with("R_") || is_reserved_word(name) {
            format!("R_{}", name)
        } else {
            name.to_owned()
        }
    }

    // ========================================================================
    // Preprocessing: FunctionDependencyResolver & pipeline IO collection
    // ========================================================================

    fn preprocess_program(&mut self) {
        let mut reqs = ProgramRequirements::default();
        let all_elems: Vec<_> = self.prog.all_elements().collect();

        for &eid in &all_elems {
            match self.prog.element(eid) {
                ProgramElementIr::Function { decl, .. } => {
                    let decl_id = *decl;
                    let deps = self.resolve_func_deps(decl_id, &mut reqs.dependencies);
                    reqs.dependencies.insert(decl_id, deps);
                }
                ProgramElementIr::GlobalVar { decl, .. } => {
                    if let StmtIr::VarDeclaration { var, .. } = self.prog.stmt(*decl).kind {
                        if (self.prog.var(var).modifier_flags & modifier_flag::PIXEL_LOCAL) != 0 {
                            reqs.pixel_local_extension = true;
                        }
                    }
                }
                _ => {}
            }
        }
        self.requirements = reqs;

        self.collect_pipeline_io_vars(modifier_flag::IN, true);
        self.collect_pipeline_io_vars(modifier_flag::OUT, false);
    }

    fn resolve_func_deps(&self, func_id: FuncDeclId, dep_map: &mut FxHashMap<FuncDeclId, u8>) -> u8 {
        let mut deps = DEP_NONE;
        for eid in self.prog.all_elements() {
            if let ProgramElementIr::Function { decl, body, .. } = self.prog.element(eid) {
                if *decl == func_id {
                    self.visit_stmt_for_deps(func_id, *body, dep_map, &mut deps);
                }
            }
        }
        deps
    }

    fn visit_stmt_for_deps(
        &self,
        func_id: FuncDeclId,
        stmt_id: StmtId,
        dep_map: &mut FxHashMap<FuncDeclId, u8>,
        deps: &mut u8,
    ) {
        match &self.prog.stmt(stmt_id).kind {
            StmtIr::Block { children, .. } => {
                for &c in children {
                    self.visit_stmt_for_deps(func_id, c, dep_map, deps);
                }
            }
            StmtIr::Do { stmt, test } => {
                self.visit_stmt_for_deps(func_id, *stmt, dep_map, deps);
                self.visit_expr_for_deps(func_id, *test, dep_map, deps);
            }
            StmtIr::Expression { expr } => {
                self.visit_expr_for_deps(func_id, *expr, dep_map, deps);
            }
            StmtIr::For {
                init,
                test,
                next,
                body,
                ..
            } => {
                if let Some(s) = init {
                    self.visit_stmt_for_deps(func_id, *s, dep_map, deps);
                }
                if let Some(e) = test {
                    self.visit_expr_for_deps(func_id, *e, dep_map, deps);
                }
                if let Some(e) = next {
                    self.visit_expr_for_deps(func_id, *e, dep_map, deps);
                }
                self.visit_stmt_for_deps(func_id, *body, dep_map, deps);
            }
            StmtIr::If {
                test,
                if_true,
                if_false,
            } => {
                self.visit_expr_for_deps(func_id, *test, dep_map, deps);
                self.visit_stmt_for_deps(func_id, *if_true, dep_map, deps);
                if let Some(s) = if_false {
                    self.visit_stmt_for_deps(func_id, *s, dep_map, deps);
                }
            }
            StmtIr::Return { expr } => {
                if let Some(e) = expr {
                    self.visit_expr_for_deps(func_id, *e, dep_map, deps);
                }
            }
            StmtIr::Switch { value, cases } => {
                self.visit_expr_for_deps(func_id, *value, dep_map, deps);
                for c in cases {
                    self.visit_stmt_for_deps(func_id, c.stmt, dep_map, deps);
                }
            }
            StmtIr::VarDeclaration { value, .. } => {
                if let Some(e) = value {
                    self.visit_expr_for_deps(func_id, *e, dep_map, deps);
                }
            }
            StmtIr::Break | StmtIr::Continue | StmtIr::Discard | StmtIr::Nop => {}
        }
    }

    fn visit_expr_for_deps(
        &self,
        func_id: FuncDeclId,
        expr_id: ExprId,
        dep_map: &mut FxHashMap<FuncDeclId, u8>,
        deps: &mut u8,
    ) {
        match &self.prog.expr(expr_id).kind {
            ExprIr::VariableReference { var, .. } => {
                let v = self.prog.var(*var);
                if v.storage == VariableStorage::Global {
                    if (v.modifier_flags & modifier_flag::IN) != 0 {
                        *deps |= DEP_PIPELINE_INPUTS;
                    }
                    if (v.modifier_flags & modifier_flag::OUT) != 0 {
                        *deps |= DEP_PIPELINE_OUTPUTS;
                    }
                }
            }
            ExprIr::FunctionCall { func, args, .. } => {
                let callee = *func;
                if let Some(&found) = dep_map.get(&callee) {
                    *deps |= found;
                } else {
                    dep_map.insert(func_id, *deps);
                    let callee_deps = self.resolve_func_deps(callee, dep_map);
                    dep_map.insert(callee, callee_deps);
                    *deps |= callee_deps;
                }
                for &a in args {
                    self.visit_expr_for_deps(func_id, a, dep_map, deps);
                }
            }
            ExprIr::Binary { left, right, .. } => {
                self.visit_expr_for_deps(func_id, *left, dep_map, deps);
                self.visit_expr_for_deps(func_id, *right, dep_map, deps);
            }
            ExprIr::ConstructorArray { args, .. }
            | ExprIr::ConstructorCompound { args, .. }
            | ExprIr::ConstructorStruct { args, .. } => {
                for &a in args {
                    self.visit_expr_for_deps(func_id, a, dep_map, deps);
                }
            }
            ExprIr::ConstructorArrayCast { arg, .. }
            | ExprIr::ConstructorCompoundCast { arg, .. }
            | ExprIr::ConstructorDiagonalMatrix { arg, .. }
            | ExprIr::ConstructorMatrixResize { arg, .. }
            | ExprIr::ConstructorScalarCast { arg, .. }
            | ExprIr::ConstructorSplat { arg, .. } => {
                self.visit_expr_for_deps(func_id, *arg, dep_map, deps);
            }
            ExprIr::FieldAccess { base, .. } | ExprIr::Swizzle { base, .. } => {
                self.visit_expr_for_deps(func_id, *base, dep_map, deps);
            }
            ExprIr::Index { base, index } => {
                self.visit_expr_for_deps(func_id, *base, dep_map, deps);
                self.visit_expr_for_deps(func_id, *index, dep_map, deps);
            }
            ExprIr::Prefix { operand, .. } | ExprIr::Postfix { operand, .. } => {
                self.visit_expr_for_deps(func_id, *operand, dep_map, deps);
            }
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => {
                self.visit_expr_for_deps(func_id, *test, dep_map, deps);
                self.visit_expr_for_deps(func_id, *if_true, dep_map, deps);
                self.visit_expr_for_deps(func_id, *if_false, dep_map, deps);
            }
            ExprIr::Empty | ExprIr::Literal { .. } | ExprIr::Setting { .. } => {}
        }
    }

    fn collect_pipeline_io_vars(&mut self, io_flag: i32, is_input: bool) {
        let mut vars = Vec::new();
        for eid in self.prog.all_elements() {
            match self.prog.element(eid) {
                ProgramElementIr::GlobalVar { decl, .. } => {
                    if let StmtIr::VarDeclaration { var, .. } = self.prog.stmt(*decl).kind {
                        if (self.prog.var(var).modifier_flags & io_flag) != 0 {
                            vars.push(var);
                        }
                    }
                }
                ProgramElementIr::InterfaceBlock { var, .. } => {
                    if (self.prog.var(*var).modifier_flags & io_flag) != 0 {
                        vars.push(*var);
                    }
                }
                _ => {}
            }
        }
        if is_input {
            self.pipeline_inputs = vars;
        } else {
            self.pipeline_outputs = vars;
        }
    }

    // ========================================================================
    // Main code generation driver
    // ========================================================================

    fn generate_code(&mut self) {
        self.preprocess_program();

        // Emit header into `self.header`.
        {
            let old_indent = self.indentation;
            self.indentation = 0;
            self.write_enables();
            self.write_stage_input_struct();
            self.write_stage_output_struct();
            self.write_uniforms_and_buffers();
            self.write_non_block_uniforms_for_tests();
            self.indentation = old_indent;
            self.header = std::mem::take(&mut self.out);
        }

        // Emit body into `self.out`.
        let body = {
            let old_indent = self.indentation;
            self.indentation = 0;
            let mut main_func: Option<(Position, FuncDeclId, StmtId)> = None;
            let all_elems: Vec<_> = self.prog.all_elements().collect();
            for eid in all_elems {
                self.write_program_element(eid);
                if let ProgramElementIr::Function { pos, decl, body } = *self.prog.element(eid) {
                    if self.prog.func(decl).is_main {
                        main_func = Some((pos, decl, body));
                    }
                }
            }

            if let Some((pos, decl, _)) = main_func {
                self.write_entry_point(pos, decl);
            }
            self.indentation = old_indent;
            std::mem::take(&mut self.out)
        };

        // Concatenate header + body, then append uniform polyfills.
        self.out.push_str(&self.header);
        self.out.push_str(&body);
        self.write_uniform_polyfills();
    }

    // ========================================================================
    // Header sections: enables, stage IO structs, uniforms & buffers
    // ========================================================================

    fn write_enables(&mut self) {
        self.write_line("diagnostic(off, derivative_uniformity);");
        self.write_line("diagnostic(off, chromium.unreachable_code);");

        if !self.settings.force_high_precision {
            self.write_line("enable f16;");
        }
        if self.requirements.pixel_local_extension {
            self.write_line("enable chromium_experimental_pixel_local;");
        }
        if self.settings.use_last_frag_color {
            self.write_line("enable chromium_experimental_framebuffer_fetch;");
        }
        if self.settings.output_secondary_color {
            self.write_line("enable dual_source_blending;");
        }
        if self.settings.use_subgroups {
            self.write_line("enable subgroups;");
            if self.caps.subgroup_maximal_reconvergence {
                self.write_line("diagnostic(off, subgroup_uniformity);");
            }
        }
    }

    fn needs_stage_input_struct(&self) -> bool {
        !self.pipeline_inputs.is_empty()
    }

    fn write_stage_input_struct(&mut self) {
        if !self.needs_stage_input_struct() {
            return;
        }
        let prefix = pipeline_struct_prefix(self.program_kind);
        self.write("struct ");
        self.write(prefix);
        self.write_line("In {");
        self.indentation += 1;

        let inputs = self.pipeline_inputs.clone();
        for vid in inputs {
            let v_type_id = self.prog.var(vid).type_id;
            if self.prog.ty(v_type_id).is_interface_block {
                let fields = self.prog.ty(v_type_id).fields.clone();
                for f in fields {
                    self.write_pipeline_io_declaration(
                        &f.layout,
                        f.type_id,
                        f.modifier_flags,
                        &f.name,
                        Delimiter::Comma,
                    );
                }
            } else {
                let layout = self.prog.var(vid).layout;
                let flags = self.prog.var(vid).modifier_flags;
                let mangled = self.prog.var(vid).mangled_name.clone();
                self.write_pipeline_io_declaration(
                    &layout,
                    v_type_id,
                    flags,
                    &mangled,
                    Delimiter::Comma,
                );
            }
        }

        self.indentation -= 1;
        self.write_line("};");
    }

    fn needs_stage_output_struct(&self) -> bool {
        !self.pipeline_outputs.is_empty() || self.program_kind.is_vertex()
    }

    fn write_stage_output_struct(&mut self) {
        if !self.needs_stage_output_struct() {
            return;
        }
        let prefix = pipeline_struct_prefix(self.program_kind);
        self.write("struct ");
        self.write(prefix);
        self.write_line("Out {");
        self.indentation += 1;

        let mut declared_position_builtin = false;
        let mut requires_point_size_builtin = false;
        let outputs = self.pipeline_outputs.clone();
        for vid in outputs {
            let v_type_id = self.prog.var(vid).type_id;
            if self.prog.ty(v_type_id).is_interface_block {
                let fields = self.prog.ty(v_type_id).fields.clone();
                for f in fields {
                    self.write_pipeline_io_declaration(
                        &f.layout,
                        f.type_id,
                        f.modifier_flags,
                        &f.name,
                        Delimiter::Comma,
                    );
                    if f.layout.builtin == SK_POSITION_BUILTIN {
                        declared_position_builtin = true;
                    } else if f.layout.builtin == SK_POINTSIZE_BUILTIN {
                        requires_point_size_builtin = true;
                    }
                }
            } else {
                let layout = self.prog.var(vid).layout;
                let flags = self.prog.var(vid).modifier_flags;
                let mangled = self.prog.var(vid).mangled_name.clone();
                self.write_pipeline_io_declaration(
                    &layout,
                    v_type_id,
                    flags,
                    &mangled,
                    Delimiter::Comma,
                );
            }
        }

        if self.program_kind.is_vertex() && !declared_position_builtin {
            self.write_line("@builtin(position) sk_Position: vec4<f32>,");
        }

        self.indentation -= 1;
        self.write_line("};");

        if self.program_kind.is_vertex() && requires_point_size_builtin {
            self.write_line("/* unsupported */ var<private> sk_PointSize: f32;");
        }
    }

    fn write_pipeline_io_declaration(
        &mut self,
        layout: &Layout,
        type_id: TypeId,
        modifiers: i32,
        name: &str,
        delimiter: Delimiter,
    ) {
        if layout.location >= 0 {
            self.write_user_defined_io_decl(layout, type_id, modifiers, name, delimiter);
            return;
        }
        if layout.builtin >= 0 {
            if layout.builtin == SK_POINTSIZE_BUILTIN {
                return;
            }
            if let Some(builtin) = builtin_from_sksl_name(layout.builtin) {
                self.write_builtin_io_decl(name, builtin, delimiter);
                return;
            }
        }
        self.error(
            Position::INVALID,
            format!("declaration '{}' is not supported", name),
        );
    }

    fn write_user_defined_io_decl(
        &mut self,
        layout: &Layout,
        type_id: TypeId,
        flags: i32,
        name: &str,
        delimiter: Delimiter,
    ) {
        self.write(&format!("@location({}) ", layout.location));

        if layout.location == 0 && layout.index >= 0 && self.settings.output_secondary_color {
            self.write(&format!("@blend_src({}) ", layout.index));
        }

        let ty = self.prog.ty(type_id);
        let comp = self.prog.ty(self.component_type_id(type_id));
        if (flags & modifier_flag::FLAT) != 0
            || ty.is_integer()
            || (ty.is_vector() && comp.is_integer())
        {
            self.write("@interpolate(flat, either) ");
        } else if (flags & modifier_flag::NO_PERSPECTIVE) != 0 {
            self.write("@interpolate(linear) ");
        }

        self.write_variable_decl(layout, type_id, name, delimiter);
    }

    fn write_builtin_io_decl(&mut self, name: &str, builtin: Builtin, delimiter: Delimiter) {
        self.write(wgsl_builtin_name(builtin));
        self.write(" ");
        let assembled = self.assemble_name(name);
        self.write(&assembled);
        self.write(": ");
        self.write(wgsl_builtin_type(
            builtin,
            self.settings.force_high_precision,
        ));
        self.write_line(delimiter_to_str(delimiter));
    }

    fn write_variable_decl(
        &mut self,
        layout: &Layout,
        type_id: TypeId,
        name: &str,
        delimiter: Delimiter,
    ) {
        let assembled = self.assemble_name(name);
        self.write(&assembled);
        let wt = self.to_wgsl_type(type_id, Some(layout), false);
        self.write(&format!(": {}", wt));
        self.write_line(delimiter_to_str(delimiter));
    }

    fn prepare_uniform_polyfills_for_interface_block(
        &mut self,
        ib_var_id: VarId,
        ib_instance_name: &str,
        effective_instance_name: &str,
        native_layout: MemoryLayoutStandard,
    ) {
        let std140 = MemoryLayout::new(MemoryLayoutStandard::Std140);
        let native = MemoryLayout::new(native_layout);

        let ib_var_type = self.prog.var(ib_var_id).type_id;
        let struct_type_id = self.component_type_id(ib_var_type);
        let fields = self.prog.ty(struct_type_id).fields.clone();

        for (field_idx, field) in fields.iter().enumerate() {
            let ftype_id = field.type_id;
            let ftype = self.prog.ty(ftype_id);
            let mut needs_array_polyfill = false;
            let mut needs_matrix_polyfill = false;

            let is_polyfillable_matrix = |tid: TypeId| -> bool {
                self.prog.ty(tid).is_matrix()
                    && std140.stride(&self.prog, tid) != native.stride(&self.prog, tid)
            };

            if is_polyfillable_matrix(ftype_id) {
                needs_matrix_polyfill = true;
            } else if ftype.is_array()
                && !ftype.is_unsized_array()
                && !self.prog.ty(self.component_type_id(ftype_id)).is_opaque()
            {
                let inner_id = self.component_type_id(ftype_id);
                if is_polyfillable_matrix(inner_id) {
                    needs_array_polyfill = true;
                    needs_matrix_polyfill = true;
                } else if native.size(&self.prog, inner_id) < 16 {
                    needs_array_polyfill = true;
                }
            }

            if needs_array_polyfill || needs_matrix_polyfill {
                let assembled_field = self.assemble_name(&field.name);
                let info = FieldPolyfillInfo {
                    interface_block_var: ib_var_id,
                    instance_name: ib_instance_name.to_owned(),
                    replacement_name: format!(
                        "_skUnpacked_{}_{}",
                        effective_instance_name, assembled_field
                    ),
                    is_array: needs_array_polyfill,
                    is_matrix: needs_matrix_polyfill,
                    was_accessed: false,
                };
                self.field_polyfill_map
                    .insert((struct_type_id, field_idx), info);
            }
        }
    }

    fn write_uniforms_and_buffers(&mut self) {
        let all_elems: Vec<_> = self.prog.all_elements().collect();
        for eid in all_elems {
            if let ProgramElementIr::InterfaceBlock {
                var,
                ref type_name,
                ref instance_name,
                ..
            } = self.prog.element(eid).clone()
            {
                self.write_interface_block(var, type_name, instance_name);
            }
        }
    }

    fn write_interface_block(&mut self, ib_var_id: VarId, type_name: &str, ib_instance_name: &str) {
        let var = self.prog.var(ib_var_id).clone();
        let is_push_constant = (var.layout.flags & layout_flag::PUSH_CONSTANT) != 0;

        let (address_space, access_mode, native_layout) =
            if (var.modifier_flags & modifier_flag::UNIFORM) != 0 {
                let addr = if is_push_constant {
                    "immediate"
                } else {
                    "uniform"
                };
                let nl = if self.settings.force_high_precision {
                    MemoryLayoutStandard::WgslUniformBase
                } else {
                    MemoryLayoutStandard::WgslUniformEnableF16
                };
                (addr, "", nl)
            } else if (var.modifier_flags & modifier_flag::BUFFER) != 0 {
                let nl = if self.settings.force_high_precision {
                    MemoryLayoutStandard::WgslStorageBase
                } else {
                    MemoryLayoutStandard::WgslStorageEnableF16
                };
                let acc = if (var.modifier_flags & modifier_flag::READ_ONLY) != 0 {
                    ", read"
                } else {
                    ", read_write"
                };
                ("storage", acc, nl)
            } else {
                return;
            };

        let ib_struct_type_id = self.component_type_id(var.type_id);
        let instance_name = if ib_instance_name.is_empty() {
            let n = self.scratch_count;
            self.scratch_count += 1;
            let synth = format!("_{}{}", address_space, n);
            self.interface_block_name_map
                .insert(ib_struct_type_id, synth.clone());
            synth
        } else {
            ib_instance_name.to_owned()
        };

        self.prepare_uniform_polyfills_for_interface_block(
            ib_var_id,
            ib_instance_name,
            &instance_name,
            native_layout,
        );

        self.write("struct ");
        self.write(type_name);
        self.write_line(" {");

        let std140 = MemoryLayout::new(MemoryLayoutStandard::Std140);
        self.write_fields(ib_struct_type_id, Some(std140));
        self.write_line("};");

        if !is_push_constant {
            self.write("@group(");
            self.write(&var.layout.set.max(0).to_string());
            self.write(") @binding(");
            self.write(&var.layout.binding.max(0).to_string());
            self.write(") ");
        }
        self.write("var<");
        self.write(address_space);
        self.write(access_mode);
        self.write("> ");
        self.write(&instance_name);
        self.write(" : ");
        let wt = self.to_wgsl_type(var.type_id, Some(&var.layout), false);
        self.write(&wt);
        self.write_line(";");
    }

    fn write_non_block_uniforms_for_tests(&mut self) {
        let mut fields = Vec::new();
        let mut global_var_pos = Position::INVALID;
        let all_elems: Vec<_> = self.prog.all_elements().collect();
        for eid in all_elems {
            if let ProgramElementIr::GlobalVar { decl, .. } = *self.prog.element(eid) {
                if let StmtIr::VarDeclaration { var, .. } = self.prog.stmt(decl).kind {
                    if self.is_in_global_uniforms(var) {
                        let v = self.prog.var(var);
                        if fields.is_empty() {
                            global_var_pos = v.pos;
                        }
                        fields.push(FieldIr {
                            pos: v.pos,
                            layout: v.layout,
                            modifier_flags: modifier_flag::NONE,
                            name: v.name.clone(),
                            type_id: v.type_id,
                        });
                    }
                }
            }
        }

        if !fields.is_empty() {
            let synth_struct_id = self.prog.add_type(TypeIr {
                name: "_GlobalUniforms".to_owned(),
                display_name: "_GlobalUniforms".to_owned(),
                abbreviated_name: "_GlobalUniforms".to_owned(),
                pos: global_var_pos,
                type_kind: TypeKind::Struct,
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
                is_interface_block: true,
                fields,
            });
            let layout = Layout {
                flags: layout_flag::NONE,
                location: 0,
                offset: 0,
                binding: self.settings.default_uniform_binding,
                texture: -1,
                sampler: -1,
                index: 0,
                set: self.settings.default_uniform_set,
                builtin: 0,
                input_attachment_index: 0,
                local_size_x: -1,
                local_size_y: -1,
                local_size_z: -1,
            };
            let synth_var_id = self.prog.add_var(VarIr {
                name: "_globalUniforms".to_owned(),
                mangled_name: "_globalUniforms".to_owned(),
                pos: global_var_pos,
                var_decl_pos: global_var_pos,
                type_id: synth_struct_id,
                layout,
                modifier_flags: modifier_flag::UNIFORM,
                storage: VariableStorage::Global,
                is_builtin: false,
                interface_block_type: synth_struct_id,
                initial_value: None,
                write_count: 0,
            });
            self.synthetic_global_uniforms_struct = Some(synth_struct_id);
            self.write_interface_block(synth_var_id, "_GlobalUniforms", "_globalUniforms");
        }
    }

    fn write_fields(&mut self, struct_type_id: TypeId, memory_layout: Option<MemoryLayout>) {
        self.indentation += 1;

        let fields = self.prog.ty(struct_type_id).fields.clone();
        for (index, field) in fields.iter().enumerate() {
            if let Some(ml) = memory_layout {
                if !ml.is_supported(&self.prog, field.type_id) {
                    let fname = self.prog.ty(field.type_id).name.clone();
                    self.error(
                        field.pos,
                        format!("type '{}' is not permitted here", fname),
                    );
                    return;
                }
            }

            if index + 1 < fields.len() {
                let this_offset = field.layout.offset;
                let next_offset = fields[index + 1].layout.offset;
                if index == 0 && this_offset > 0 {
                    self.error(field.pos, "field must have an offset of zero".to_owned());
                    return;
                }
                if this_offset >= 0 && next_offset > this_offset {
                    self.write("@size(");
                    self.write(&(next_offset - this_offset).to_string());
                    self.write(") ");
                }
            }

            let assembled = self.assemble_name(&field.name);
            self.write(&assembled);
            self.write(": ");

            if let Some(info) = self
                .field_polyfill_map
                .get(&(struct_type_id, index))
                .cloned()
            {
                let fty = self.prog.ty(field.type_id);
                if info.is_array {
                    let abbrev = fty.abbreviated_name.clone();
                    let cols = fty.columns;
                    self.write("array<_skArrayElement_");
                    self.write(&abbrev);
                    self.write(", ");
                    self.write(&cols.to_string());
                    self.write(">");
                } else if info.is_matrix {
                    let cols = fty.columns;
                    let rows = fty.rows;
                    let low_p = self.type_is_low_precision(field.type_id);
                    self.write("_skMatrix");
                    self.write(&cols.to_string());
                    self.write(&rows.to_string());
                    self.write(if low_p { "h" } else { "f" });
                }
            } else {
                let wt = self.to_wgsl_type(field.type_id, Some(&field.layout), false);
                self.write(&wt);
            }
            self.write_line(",");
        }

        self.indentation -= 1;
    }

    // ========================================================================
    // Uniform Polyfills (emitted at end of output)
    // ========================================================================

    fn write_uniform_polyfills(&mut self) {
        if self.field_polyfill_map.is_empty() {
            return;
        }

        let mut ordered: Vec<((TypeId, usize), FieldPolyfillInfo)> = self
            .field_polyfill_map
            .iter()
            .map(|(&k, v)| (k, v.clone()))
            .collect();
        ordered.sort_by(|a, b| a.1.replacement_name.cmp(&b.1.replacement_name));

        let mut written_array_elem: FxHashSet<TypeId> = FxHashSet::default();
        let mut written_matrix = [[[false; 5]; 5]; 2];
        let mut written_row = [[false; 5]; 2];
        let mut any_field_accessed = false;

        for &((struct_id, field_idx), ref info) in &ordered {
            let field = self.prog.ty(struct_id).fields[field_idx].clone();
            let mut field_type_id = field.type_id;
            let field_layout = field.layout;

            if info.is_array {
                field_type_id = self.component_type_id(field_type_id);
                if written_array_elem.insert(field_type_id) {
                    let abbrev = self.prog.ty(field_type_id).abbreviated_name.clone();
                    self.write("struct _skArrayElement_");
                    self.write(&abbrev);
                    self.write_line(" {");

                    if info.is_matrix {
                        let cols = self.prog.ty(field_type_id).columns;
                        let rows = self.prog.ty(field_type_id).rows;
                        let low_p = self.type_is_low_precision(field_type_id);
                        self.write("  e : _skMatrix");
                        self.write(&cols.to_string());
                        self.write(&rows.to_string());
                        self.write_line(if low_p { "h" } else { "f" });
                    } else {
                        self.write("  @align(16) e : ");
                        let wt = self.to_wgsl_type(field_type_id, Some(&field_layout), false);
                        self.write_line(&wt);
                    }
                    self.write_line("};");
                }
            }

            if info.is_matrix {
                let use_f16 = self.type_is_low_precision(field_type_id);
                let t = if use_f16 { 0 } else { 1 };
                let c = self.prog.ty(field_type_id).columns as usize;
                let r = self.prog.ty(field_type_id).rows as usize;
                if !written_row[t][r] {
                    written_row[t][r] = true;
                    self.write("struct _skRow");
                    self.write(&r.to_string());
                    self.write(if use_f16 { "h" } else { "f" });
                    self.write_line(" {");
                    self.write("  @align(16) r : vec");
                    self.write(&r.to_string());
                    self.write("<");
                    let comp_id = self.component_type_id(field_type_id);
                    let comp_wgsl = self.to_wgsl_type(comp_id, Some(&field_layout), false);
                    self.write(&comp_wgsl);
                    self.write_line(">");
                    self.write_line("};");
                }

                if !written_matrix[t][c][r] {
                    written_matrix[t][c][r] = true;
                    self.write("struct _skMatrix");
                    self.write(&c.to_string());
                    self.write(&r.to_string());
                    self.write(if use_f16 { "h" } else { "f" });
                    self.write_line(" {");
                    self.write("  c : array<_skRow");
                    self.write(&r.to_string());
                    self.write(if use_f16 { "h" } else { "f" });
                    self.write(", ");
                    self.write(&c.to_string());
                    self.write_line(">");
                    self.write_line("};");
                }
            }

            if !info.was_accessed {
                continue;
            }
            any_field_accessed = true;
            self.write("var<private> ");
            self.write(&info.replacement_name);
            self.write(": ");

            let ib_var_type_id = self.prog.var(info.interface_block_var).type_id;
            let ib_is_array = self.prog.ty(ib_var_type_id).is_array();
            let ib_cols = self.prog.ty(ib_var_type_id).columns;
            let field_wgsl = self.to_wgsl_type(field.type_id, Some(&field_layout), false);
            if ib_is_array {
                self.write("array<");
                self.write(&field_wgsl);
                self.write(", ");
                self.write(&ib_cols.to_string());
                self.write(">");
            } else {
                self.write(&field_wgsl);
            }
            self.write_line(";");
        }

        if !any_field_accessed {
            return;
        }

        self.write_line("fn _skInitializePolyfilledUniforms() {");
        self.indentation += 1;

        for &((struct_id, field_idx), ref info) in &ordered {
            if !info.was_accessed {
                continue;
            }
            let field = self.prog.ty(struct_id).fields[field_idx].clone();
            let ib_var_type_id = self.prog.var(info.interface_block_var).type_id;
            let ib_is_array = self.prog.ty(ib_var_type_id).is_array();
            let ib_cols = self.prog.ty(ib_var_type_id).columns;
            let ib_comp_type_id = self.component_type_id(ib_var_type_id);

            let instance_name = if info.instance_name.is_empty() {
                self.interface_block_name_map
                    .get(&ib_comp_type_id)
                    .cloned()
                    .unwrap_or_default()
            } else {
                info.instance_name.clone()
            };

            let num_ib_elems = if ib_is_array { ib_cols } else { 1 };
            for ib_idx in 0..num_ib_elems {
                self.write(&info.replacement_name);
                if ib_is_array {
                    self.write("[");
                    self.write(&ib_idx.to_string());
                    self.write("]");
                }
                self.write(" = ");

                let mut field_type_id = field.type_id;
                let field_layout = field.layout;

                let num_array_elems = if info.is_array {
                    let wt = self.to_wgsl_type(field_type_id, Some(&field_layout), false);
                    self.write(&wt);
                    self.write("(");
                    let cols = self.prog.ty(field_type_id).columns;
                    field_type_id = self.component_type_id(field_type_id);
                    cols
                } else {
                    1
                };

                for array_idx in 0..num_array_elems {
                    if array_idx > 0 {
                        self.write(", ");
                    }
                    let mut field_name = instance_name.clone();
                    if ib_is_array {
                        field_name.push('[');
                        field_name.push_str(&ib_idx.to_string());
                        field_name.push(']');
                    }
                    field_name.push('.');
                    field_name.push_str(&self.assemble_name(&field.name));

                    if info.is_array {
                        field_name.push('[');
                        field_name.push_str(&array_idx.to_string());
                        field_name.push_str("].e");
                    }

                    if info.is_matrix {
                        let wt = self.to_wgsl_type(field_type_id, Some(&field_layout), false);
                        self.write(&wt);
                        self.write("(");
                        let num_cols = self.prog.ty(field_type_id).columns;
                        for col in 0..num_cols {
                            if col > 0 {
                                self.write(", ");
                            }
                            self.write(&field_name);
                            self.write(".c[");
                            self.write(&col.to_string());
                            self.write("].r");
                        }
                        self.write(")");
                    } else {
                        self.write(&field_name);
                    }
                }

                if info.is_array {
                    self.write(")");
                }
                self.write_line(";");
            }
        }

        self.indentation -= 1;
        self.write_line("}");
    }

    // ========================================================================
    // Program elements
    // ========================================================================

    fn write_program_element(&mut self, eid: crate::types::ElementId) {
        match self.prog.element(eid).clone() {
            ProgramElementIr::Extension { .. }
            | ProgramElementIr::InterfaceBlock { .. }
            | ProgramElementIr::FunctionPrototype { .. } => {}
            ProgramElementIr::GlobalVar { decl, .. } => {
                self.write_global_var_declaration(decl);
            }
            ProgramElementIr::StructDefinition { type_id } => {
                self.write_struct_definition(type_id);
            }
            ProgramElementIr::Function { decl, body, .. } => {
                self.write_function(decl, body);
            }
            ProgramElementIr::Modifiers { pos, layout } => {
                self.write_modifiers_declaration(pos, &layout);
            }
        }
    }

    fn write_texture_or_sampler(
        &mut self,
        var_id: VarId,
        binding_location: i32,
        suffix: &str,
        wgsl_type: &str,
    ) {
        let var = self.prog.var(var_id).clone();
        if self.prog.ty(var.type_id).dimensions != SpvDim::Dim2D {
            self.error(var.var_decl_pos, "unsupported texture dimensions".to_owned());
            return;
        }

        self.write("@group(");
        self.write(&var.layout.set.max(0).to_string());
        self.write(") @binding(");
        self.write(&binding_location.to_string());
        self.write(") var ");
        let name = self.assemble_name(&var.mangled_name);
        self.write(&name);
        self.write(suffix);
        self.write(": ");
        self.write(wgsl_type);
        self.write_line(";");
    }

    fn write_global_var_declaration(&mut self, decl_stmt_id: StmtId) {
        let (var_id, value) = match self.prog.stmt(decl_stmt_id).kind {
            StmtIr::VarDeclaration { var, value, .. } => (var, value),
            _ => return,
        };
        let var = self.prog.var(var_id).clone();
        if (var.modifier_flags & (modifier_flag::IN | modifier_flag::OUT)) != 0
            || self.is_in_global_uniforms(var_id)
        {
            return;
        }

        let var_kind = self.prog.ty(var.type_id).type_kind;
        if var_kind == TypeKind::Sampler {
            let sampler_loc = if var.layout.sampler >= 0 {
                var.layout.sampler
            } else {
                let n = self.scratch_count;
                self.scratch_count += 1;
                10000 + n
            };
            self.write_texture_or_sampler(var_id, sampler_loc, K_SAMPLER_SUFFIX, "sampler");

            let texture_loc = if var.layout.texture >= 0 {
                var.layout.texture
            } else {
                let n = self.scratch_count;
                self.scratch_count += 1;
                10000 + n
            };
            self.write_texture_or_sampler(
                var_id,
                texture_loc,
                K_TEXTURE_SUFFIX,
                "texture_2d<f32>",
            );
            return;
        }

        if var_kind == TypeKind::Texture {
            let texture_loc = if var.layout.binding >= 0 {
                var.layout.binding
            } else {
                let n = self.scratch_count;
                self.scratch_count += 1;
                10000 + n
            };
            let wt = self.to_wgsl_type(var.type_id, Some(&var.layout), false);
            self.write_texture_or_sampler(var_id, texture_loc, "", &wt);
            return;
        }

        let mut initializer = String::new();
        if let Some(val_id) = value {
            initializer.push_str(" = ");
            initializer.push_str(&self.assemble_expression(
                val_id,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            ));
        }

        if (var.modifier_flags & modifier_flag::CONST) != 0 {
            self.write("const ");
        } else if (var.modifier_flags & modifier_flag::WORKGROUP) != 0 {
            self.write("var<workgroup> ");
        } else if (var.modifier_flags & modifier_flag::PIXEL_LOCAL) != 0 {
            self.write("var<pixel_local> ");
        } else {
            self.write("var<private> ");
        }
        let name = self.assemble_name(&var.mangled_name);
        self.write(&name);
        let wt = self.to_wgsl_type(var.type_id, Some(&var.layout), false);
        self.write(&format!(": {}", wt));
        self.write(&initializer);
        self.write_line(";");
    }

    fn write_struct_definition(&mut self, type_id: TypeId) {
        let display_name = self.prog.ty(type_id).display_name.clone();
        self.write_line(&format!("struct {} {{", display_name));
        self.write_fields(type_id, None);
        self.write_line("};");
    }

    fn write_modifiers_declaration(&mut self, pos: Position, layout: &Layout) {
        let flags = layout.flags
            & !(layout_flag::LOCAL_SIZE_X
                | layout_flag::LOCAL_SIZE_Y
                | layout_flag::LOCAL_SIZE_Z);
        if flags != layout_flag::NONE {
            self.error(pos, "unsupported declaration".to_owned());
            return;
        }
        if layout.local_size_x >= 0 {
            self.local_size_x = layout.local_size_x;
        }
        if layout.local_size_y >= 0 {
            self.local_size_y = layout.local_size_y;
        }
        if layout.local_size_z >= 0 {
            self.local_size_z = layout.local_size_z;
        }
    }

    // ========================================================================
    // Functions & Entrypoint
    // ========================================================================

    fn function_dependency_args(&self, func_id: FuncDeclId) -> String {
        let deps = self
            .requirements
            .dependencies
            .get(&func_id)
            .copied()
            .unwrap_or(DEP_NONE);
        let mut args = String::new();
        if deps != DEP_NONE {
            let mut sep = "";
            if (deps & DEP_PIPELINE_INPUTS) != 0 {
                args.push_str("_stageIn");
                sep = ", ";
            }
            if (deps & DEP_PIPELINE_OUTPUTS) != 0 {
                args.push_str(sep);
                args.push_str("_stageOut");
            }
        }
        args
    }

    fn write_function_dependency_params(&mut self, func_id: FuncDeclId) -> bool {
        let deps = self
            .requirements
            .dependencies
            .get(&func_id)
            .copied()
            .unwrap_or(DEP_NONE);
        if deps == DEP_NONE {
            return false;
        }
        let prefix = pipeline_struct_prefix(self.program_kind);
        if prefix.is_empty() {
            return false;
        }
        let mut sep = "";
        if (deps & DEP_PIPELINE_INPUTS) != 0 {
            self.write("_stageIn: ");
            sep = ", ";
            self.write(prefix);
            self.write("In");
        }
        if (deps & DEP_PIPELINE_OUTPUTS) != 0 {
            self.write(sep);
            self.write("_stageOut: ptr<function, ");
            self.write(prefix);
            self.write("Out>");
        }
        true
    }

    fn write_function(&mut self, decl_id: FuncDeclId, body_id: StmtId) {
        self.has_unconditional_return = false;
        self.conditional_scope_depth = 0;
        self.at_function_scope = true;

        let params = self.prog.func(decl_id).params.clone();
        let mut param_needs_storage = vec![true; params.len()];

        for (index, &pid) in params.iter().enumerate() {
            let p = self.prog.var(pid);
            if self.prog.ty(p.type_id).is_opaque() || p.name.is_empty() {
                param_needs_storage[index] = false;
                continue;
            }
            if (p.modifier_flags & modifier_flag::OUT) != 0 || p.write_count == 0 {
                param_needs_storage[index] = false;
            }
        }

        self.write_function_declaration(decl_id, &param_needs_storage);
        self.write_line(" {");
        self.indentation += 1;

        for (index, &pid) in params.iter().enumerate() {
            if param_needs_storage[index] {
                let mangled = self.prog.var(pid).mangled_name.clone();
                let name = self.assemble_name(&mangled);
                self.write("var ");
                self.write(&name);
                self.write(" = _skParam");
                self.write(&index.to_string());
                self.write_line(";");
            }
        }

        self.write_block(body_id);

        let ret_type_id = self.prog.func(decl_id).return_type;
        if !self.has_unconditional_return && !self.prog.ty(ret_type_id).is_void() {
            let wt = self.to_wgsl_type(ret_type_id, None, false);
            self.write("return ");
            self.write(&wt);
            self.write_line("();");
        }

        self.indentation -= 1;
        self.write_line("}");
        self.at_function_scope = false;
    }

    fn write_function_declaration(&mut self, decl_id: FuncDeclId, param_needs_storage: &[bool]) {
        let decl = self.prog.func(decl_id).clone();
        self.write("fn ");
        if decl.is_main {
            self.write("_skslMain(");
        } else {
            let name = self.assemble_name(&decl.mangled_name);
            self.write(&name);
            self.write("(");
        }

        let mut wrote_any = self.write_function_dependency_params(decl_id);

        for (index, &pid) in decl.params.iter().enumerate() {
            if wrote_any {
                self.write(", ");
            }
            wrote_any = true;

            let param = self.prog.var(pid).clone();
            let ptype = self.prog.ty(param.type_id);
            if ptype.is_opaque() {
                if ptype.is_sampler() {
                    self.write(&param.name);
                    self.write(K_TEXTURE_SUFFIX);
                    self.write(": texture_2d<f32>, ");
                    self.write(&param.name);
                    self.write(K_SAMPLER_SUFFIX);
                    self.write(": sampler");
                } else {
                    self.write(&param.name);
                    self.write(": ");
                    let wt = self.to_wgsl_type(param.type_id, Some(&param.layout), false);
                    self.write(&wt);
                }
            } else {
                if param_needs_storage[index] || param.name.is_empty() {
                    self.write("_skParam");
                    self.write(&index.to_string());
                } else {
                    let name = self.assemble_name(&param.name);
                    self.write(&name);
                }
                self.write(": ");
                if self.prog.ty(param.type_id).is_unsized_array() {
                    self.write("ptr<storage, ");
                    let wt = self.to_wgsl_type(param.type_id, Some(&param.layout), false);
                    self.write(&wt);
                    self.write(", read>");
                } else if (param.modifier_flags & modifier_flag::OUT) != 0 {
                    let pt = self.to_ptr_type(
                        param.type_id,
                        Some(&param.layout),
                        PtrAddressSpace::Function,
                    );
                    self.write(&pt);
                } else {
                    let wt = self.to_wgsl_type(param.type_id, Some(&param.layout), false);
                    self.write(&wt);
                }
            }
        }

        self.write(")");
        if !self.prog.ty(decl.return_type).is_void() {
            self.write(" -> ");
            let wt = self.to_wgsl_type(decl.return_type, None, false);
            self.write(&wt);
        }
    }

    fn write_entry_point(&mut self, main_pos: Position, main_decl_id: FuncDeclId) {
        let init_polyfill = self
            .field_polyfill_map
            .values()
            .any(|info| info.was_accessed);

        if self.gen_synthetic_code == IncludeSyntheticCode::Yes
            && self.program_kind.is_runtime_shader()
        {
            let ret_type_id = self.prog.func(main_decl_id).return_type;
            let wt = self.to_wgsl_type(ret_type_id, None, false);
            self.write("@fragment fn main(@location(0) _coords: vec2<f32>) -> @location(0) ");
            self.write(&wt);
            self.write_line(" {");
            self.indentation += 1;
            if init_polyfill {
                self.write_line("_skInitializePolyfilledUniforms();");
            }
            self.write_line("return _skslMain(_coords);");
            self.indentation -= 1;
            self.write_line("}");
            return;
        }

        if self.program_kind.is_vertex() {
            self.write("@vertex");
        } else if self.program_kind.is_fragment() {
            self.write("@fragment");
        } else if self.program_kind.is_compute() {
            let lx = self.local_size_x;
            let ly = self.local_size_y;
            let lz = self.local_size_z;
            self.write(&format!("@compute @workgroup_size({}, {}, {})", lx, ly, lz));
        } else {
            self.error(Position::INVALID, "program kind not supported".to_owned());
            return;
        }

        let prefix = pipeline_struct_prefix(self.program_kind);
        self.write(" fn main(");
        if self.needs_stage_input_struct() {
            self.write("_stageIn: ");
            self.write(prefix);
            self.write("In");
        }
        if self.needs_stage_output_struct() {
            self.write(") -> ");
            self.write(prefix);
            self.write_line("Out {");
        } else {
            self.write_line(") {");
        }

        self.indentation += 1;
        if init_polyfill {
            self.write_line("_skInitializePolyfilledUniforms();");
        }

        if self.needs_stage_output_struct() {
            self.write("var _stageOut: ");
            self.write(prefix);
            self.write_line("Out;");
        }

        if self.gen_synthetic_code == IncludeSyntheticCode::Yes && self.program_kind.is_fragment() {
            let ret_type_id = self.prog.func(main_decl_id).return_type;
            if self.prog.ty(ret_type_id).builtin_tag == BuiltinTypeTag::Half4 {
                self.write("_stageOut.sk_FragColor = ");
            }
        }

        self.write("_skslMain(");
        let mut wrote_any = false;
        let deps = self
            .requirements
            .dependencies
            .get(&main_decl_id)
            .copied()
            .unwrap_or(DEP_NONE);
        if (deps & DEP_PIPELINE_INPUTS) != 0 {
            self.write("_stageIn");
            wrote_any = true;
        }
        if (deps & DEP_PIPELINE_OUTPUTS) != 0 {
            if wrote_any {
                self.write(", ");
            }
            self.write("&_stageOut");
            wrote_any = true;
        }

        if self.gen_synthetic_code == IncludeSyntheticCode::Yes {
            if let Some(coords_vid) = self.prog.func(main_decl_id).main_coords_param {
                let coords_ty_id = self.prog.var(coords_vid).type_id;
                let coords_ty = self.prog.ty(coords_ty_id);
                if coords_ty.builtin_tag != BuiltinTypeTag::Float2 {
                    let desc = coords_ty.display_name.clone();
                    self.error(
                        main_pos,
                        format!("main function has unsupported parameter: {}", desc),
                    );
                    return;
                }
                if wrote_any {
                    self.write(", ");
                }
                self.write("/*fragcoord*/ vec2<f32>()");
            }
        }

        self.write_line(");");

        if self.needs_stage_output_struct() {
            self.write_line("return _stageOut;");
        }

        self.indentation -= 1;
        self.write_line("}");
    }

    // ========================================================================
    // Statements
    // ========================================================================

    fn write_statement(&mut self, stmt_id: StmtId) {
        match self.prog.stmt(stmt_id).kind.clone() {
            StmtIr::Block { .. } => self.write_block(stmt_id),
            StmtIr::Break => self.write_line("break;"),
            StmtIr::Continue => self.write_line("continue;"),
            StmtIr::Discard => self.write_line("discard;"),
            StmtIr::Do { stmt, test } => self.write_do_statement(stmt, test),
            StmtIr::Expression { expr } => self.write_expression_statement(expr),
            StmtIr::For {
                init,
                test,
                next,
                body,
                unroll_count,
            } => self.write_for_statement(init, test, next, body, unroll_count),
            StmtIr::If {
                test,
                if_true,
                if_false,
            } => self.write_if_statement(test, if_true, if_false),
            StmtIr::Nop => self.write_line(";"),
            StmtIr::Return { expr } => self.write_return_statement(expr),
            StmtIr::Switch { value, cases } => self.write_switch_statement(value, &cases),
            StmtIr::VarDeclaration { var, value, .. } => self.write_var_declaration(var, value),
        }
    }

    fn write_statements(&mut self, statements: &[StmtId]) {
        for &sid in statements {
            if !self.prog.stmt(sid).is_empty {
                self.write_statement(sid);
                self.finish_line();
            }
        }
    }

    fn write_block(&mut self, block_id: StmtId) {
        let is_empty = self.prog.stmt(block_id).is_empty;
        let (is_scope_flag, children) = match &self.prog.stmt(block_id).kind {
            StmtIr::Block { is_scope, children } => (*is_scope, children.clone()),
            _ => return,
        };
        let is_scope = is_scope_flag || is_empty;
        if is_scope {
            self.write_line("{");
            self.indentation += 1;
        }
        self.write_statements(&children);
        if is_scope {
            self.indentation -= 1;
            self.write_line("}");
        }
    }

    fn write_expression_statement(&mut self, expr_id: ExprId) {
        let _ = self.assemble_expression(expr_id, OperatorPrecedence::Statement, AssembleMode::Auto);
    }

    /// Mirrors `PrefixExpression::Make(context, pos, LOGICALNOT, test->clone())`.
    fn invert_logical_expr(&mut self, test_id: ExprId) -> ExprId {
        let test_node = self.prog.expr(test_id).clone();
        let val_id = self.prog.get_constant_value_or_null(test_id).unwrap_or(test_id);
        let val_kind = self.prog.expr(val_id).kind.clone();

        match val_kind {
            ExprIr::Literal {
                value: LiteralValue::Bool(b),
            } => {
                return self.prog.add_expr(ExprNode {
                    expr_type: test_node.expr_type,
                    pos: test_node.pos,
                    kind: ExprIr::Literal {
                        value: LiteralValue::Bool(!b),
                    },
                });
            }
            ExprIr::Prefix { .. } => {
                if let ExprIr::Prefix {
                    op: OperatorKind::LogicalNot,
                    operand,
                } = test_node.kind
                {
                    return operand;
                }
            }
            ExprIr::Binary { .. } => {
                if let ExprIr::Binary { op, left, right } = test_node.kind {
                    let replacement = match op {
                        OperatorKind::EqEq => Some(OperatorKind::Neq),
                        OperatorKind::Neq => Some(OperatorKind::EqEq),
                        OperatorKind::Lt => Some(OperatorKind::GtEq),
                        OperatorKind::LtEq => Some(OperatorKind::Gt),
                        OperatorKind::Gt => Some(OperatorKind::LtEq),
                        OperatorKind::GtEq => Some(OperatorKind::Lt),
                        _ => None,
                    };
                    if let Some(new_op) = replacement {
                        return self.simplify_inverted_binary(
                            test_node.pos,
                            test_node.expr_type,
                            left,
                            new_op,
                            right,
                        );
                    }
                }
            }
            _ => {}
        }

        self.prog.add_expr(ExprNode {
            expr_type: test_node.expr_type,
            pos: test_node.pos,
            kind: ExprIr::Prefix {
                op: OperatorKind::LogicalNot,
                operand: test_id,
            },
        })
    }

    fn simplify_inverted_binary(
        &mut self,
        pos: Position,
        result_type: TypeId,
        left_id: ExprId,
        op: OperatorKind,
        right_id: ExprId,
    ) -> ExprId {
        let l_id = self.prog.get_constant_value_or_null(left_id).unwrap_or(left_id);
        let r_id = self.prog.get_constant_value_or_null(right_id).unwrap_or(right_id);
        let l_kind = self.prog.expr(l_id).kind.clone();
        let r_kind = self.prog.expr(r_id).kind.clone();

        // Both bool literals
        if let (
            ExprIr::Literal {
                value: LiteralValue::Bool(lv),
            },
            ExprIr::Literal {
                value: LiteralValue::Bool(rv),
            },
        ) = (&l_kind, &r_kind)
        {
            let res = match op {
                OperatorKind::EqEq => lv == rv,
                OperatorKind::Neq => lv != rv,
                _ => false,
            };
            return self.prog.add_expr(ExprNode {
                expr_type: result_type,
                pos,
                kind: ExprIr::Literal {
                    value: LiteralValue::Bool(res),
                },
            });
        }

        // Left is bool literal
        if let ExprIr::Literal {
            value: LiteralValue::Bool(lv),
        } = l_kind
        {
            if (op == OperatorKind::EqEq && lv) || (op == OperatorKind::Neq && !lv) {
                return r_id;
            }
        }

        // Right is bool literal
        if let ExprIr::Literal {
            value: LiteralValue::Bool(rv),
        } = r_kind
        {
            if (op == OperatorKind::EqEq && rv) || (op == OperatorKind::Neq && !rv) {
                return l_id;
            }
        }

        // Both int literals
        if let (
            ExprIr::Literal {
                value: LiteralValue::Int(lv),
            },
            ExprIr::Literal {
                value: LiteralValue::Int(rv),
            },
        ) = (&l_kind, &r_kind)
        {
            let res = match op {
                OperatorKind::EqEq => Some(lv == rv),
                OperatorKind::Neq => Some(lv != rv),
                OperatorKind::Lt => Some(lv < rv),
                OperatorKind::LtEq => Some(lv <= rv),
                OperatorKind::Gt => Some(lv > rv),
                OperatorKind::GtEq => Some(lv >= rv),
                _ => None,
            };
            if let Some(b) = res {
                return self.prog.add_expr(ExprNode {
                    expr_type: result_type,
                    pos,
                    kind: ExprIr::Literal {
                        value: LiteralValue::Bool(b),
                    },
                });
            }
        }

        // Both float literals
        if let (
            ExprIr::Literal {
                value: LiteralValue::Float(lv),
            },
            ExprIr::Literal {
                value: LiteralValue::Float(rv),
            },
        ) = (&l_kind, &r_kind)
        {
            let res = match op {
                OperatorKind::EqEq => Some(lv == rv),
                OperatorKind::Neq => Some(lv != rv),
                OperatorKind::Lt => Some(lv < rv),
                OperatorKind::LtEq => Some(lv <= rv),
                OperatorKind::Gt => Some(lv > rv),
                OperatorKind::GtEq => Some(lv >= rv),
                _ => None,
            };
            if let Some(b) = res {
                return self.prog.add_expr(ExprNode {
                    expr_type: result_type,
                    pos,
                    kind: ExprIr::Literal {
                        value: LiteralValue::Bool(b),
                    },
                });
            }
        }

        self.prog.add_expr(ExprNode {
            expr_type: result_type,
            pos,
            kind: ExprIr::Binary {
                op,
                left: left_id,
                right: right_id,
            },
        })
    }

    fn write_do_statement(&mut self, body_id: StmtId, test_id: ExprId) {
        self.conditional_scope_depth += 1;

        let inverted_test_id = self.invert_logical_expr(test_id);

        self.write_line("loop {");
        self.indentation += 1;
        self.write_statement(body_id);
        self.finish_line();

        self.write_line("continuing {");
        self.indentation += 1;
        let break_if_expr = self.assemble_expression(
            inverted_test_id,
            OperatorPrecedence::EXPRESSION,
            AssembleMode::Auto,
        );
        self.write("break if ");
        self.write(&break_if_expr);
        self.write_line(";");
        self.indentation -= 1;
        self.write_line("}");
        self.indentation -= 1;
        self.write_line("}");

        self.conditional_scope_depth -= 1;
    }

    fn write_for_statement(
        &mut self,
        init: Option<StmtId>,
        test: Option<ExprId>,
        next: Option<ExprId>,
        body: StmtId,
        unroll_count: Option<i32>,
    ) {
        self.conditional_scope_depth += 1;

        if let Some(init_id) = init {
            self.write_line("{");
            self.indentation += 1;
            self.write_statement(init_id);
            self.finish_line();
        }

        if let Some(count) = unroll_count {
            if count <= 0 {
                if init.is_some() {
                    self.indentation -= 1;
                    self.write_line("}");
                }
                self.conditional_scope_depth -= 1;
                return;
            }
        }

        let has_comma_next = next.is_some_and(|n| {
            matches!(
                self.prog.expr(n).kind,
                ExprIr::Binary {
                    op: OperatorKind::Comma,
                    ..
                }
            )
        });

        let scratch_before = self.scratch_count;

        let mut cond_buf = String::new();
        let mut cond_str = String::new();
        if let Some(test_id) = test {
            let saved_out = std::mem::take(&mut self.out);
            let saved_indent = self.indentation;
            self.indentation = 0;
            cond_str = self.assemble_expression(
                test_id,
                OperatorPrecedence::EXPRESSION,
                AssembleMode::Auto,
            );
            cond_buf = std::mem::replace(&mut self.out, saved_out);
            self.indentation = saved_indent;
        }

        let mut next_buf = String::new();
        if let Some(next_id) = next {
            let saved_out = std::mem::take(&mut self.out);
            let saved_indent = self.indentation;
            self.indentation = 0;
            self.write_expression_statement(next_id);
            next_buf = std::mem::replace(&mut self.out, saved_out);
            self.indentation = saved_indent;
        }

        let needs_loop_form = has_comma_next || (self.scratch_count != scratch_before);

        if !needs_loop_form {
            let mut update_str = next_buf;
            while update_str.ends_with('\n') || update_str.ends_with('\r') {
                update_str.pop();
            }
            if update_str.ends_with(';') {
                update_str.pop();
            }

            self.write("for (;");
            if !cond_str.is_empty() {
                self.write(" ");
                self.write(&cond_str);
            }
            self.write("; ");
            self.write(&update_str);
            self.write_line(") {");

            self.indentation += 1;
            self.write_statement(body);
            self.finish_line();
            self.indentation -= 1;
            self.write_line("}");
        } else {
            self.write_line("loop {");
            self.indentation += 1;

            let cond_prep = cond_buf.replace('\n', " ");
            self.write(&cond_prep);

            if !cond_str.is_empty() {
                self.write("if ");
                self.write(&cond_str);
                self.write_line(" {");
                self.indentation += 1;
                self.write_statement(body);
                self.finish_line();
                self.indentation -= 1;
                self.write_line("} else {");
                self.indentation += 1;
                self.write_line("break;");
                self.indentation -= 1;
                self.write_line("}");
            } else {
                self.write_statement(body);
                self.finish_line();
            }

            if next.is_some() {
                self.write_line("continuing {");
                self.indentation += 1;
                let next_str = next_buf.replace('\n', " ");
                self.write(&next_str);
                self.finish_line();
                self.indentation -= 1;
                self.write_line("}");
            }

            self.indentation -= 1;
            self.write_line("}");
        }

        if init.is_some() {
            self.indentation -= 1;
            self.write_line("}");
        }

        self.conditional_scope_depth -= 1;
    }

    fn write_if_statement(&mut self, test: ExprId, if_true: StmtId, if_false: Option<StmtId>) {
        self.conditional_scope_depth += 1;

        let test_expr =
            self.assemble_expression(test, OperatorPrecedence::EXPRESSION, AssembleMode::Auto);
        self.write("if ");
        self.write(&test_expr);
        self.write_line(" {");
        self.indentation += 1;
        self.write_statement(if_true);
        self.finish_line();
        self.indentation -= 1;
        if let Some(false_id) = if_false {
            self.write_line("} else {");
            self.indentation += 1;
            self.write_statement(false_id);
            self.finish_line();
            self.indentation -= 1;
        }
        self.write_line("}");

        self.conditional_scope_depth -= 1;
    }

    fn write_return_statement(&mut self, expr: Option<ExprId>) {
        self.has_unconditional_return |= self.conditional_scope_depth == 0;

        let expr_str = match expr {
            Some(eid) => {
                self.assemble_expression(eid, OperatorPrecedence::EXPRESSION, AssembleMode::Auto)
            }
            None => String::new(),
        };
        self.write("return ");
        self.write(&expr_str);
        self.write(";");
    }

    fn write_switch_case_list(&mut self, cases: &[SwitchCaseIr]) {
        for (i, sc) in cases.iter().enumerate() {
            if i > 0 {
                self.write(", ");
            }
            if sc.is_default {
                self.write("default");
            } else {
                self.write(&sc.value.to_string());
            }
        }
    }

    fn write_switch_cases(&mut self, cases: &[SwitchCaseIr]) {
        if !cases.is_empty() {
            self.write("case ");
            self.write_switch_case_list(cases);
            self.write_line(" {");
            self.indentation += 1;

            self.write_statement(cases.last().unwrap().stmt);
            self.finish_line();

            self.indentation -= 1;
            self.write_line("}");
        }
    }

    fn write_emulated_switch_fallthrough_cases(
        &mut self,
        cases: &[SwitchCaseIr],
        switch_value: &str,
    ) {
        if cases.len() < 2 {
            self.write_switch_cases(cases);
            return;
        }

        self.write("case ");
        self.write_switch_case_list(cases);
        self.write_line(" {");
        self.indentation += 1;

        let fallthrough_var = self.write_scratch_var_typed("bool", "false");
        let second_to_last = cases.len() - 2;
        let last_idx = cases.len() - 1;

        for (index, sc) in cases.iter().enumerate() {
            if index < last_idx {
                self.write("if ");
                if index > 0 {
                    self.write(&fallthrough_var);
                    self.write(" || ");
                }
                self.write(switch_value);
                self.write(" == ");
                self.write(&sc.value.to_string());
                self.write_line(" {");
                self.indentation += 1;

                self.write_statement(sc.stmt);
                self.finish_line();

                if index < second_to_last {
                    self.write(&fallthrough_var);
                    self.write(" = true;  ");
                }
                if self.settings.emit_debug_comments {
                    self.write_line("// fallthrough");
                }

                self.indentation -= 1;
                self.write_line("}");
            } else {
                self.write_statement(sc.stmt);
                self.finish_line();
            }
        }

        self.indentation -= 1;
        self.write_line("}");
    }

    fn write_switch_statement(&mut self, value: ExprId, cases: &[SwitchCaseIr]) {
        let value_expr = self.assemble_expression(
            value,
            OperatorPrecedence::EXPRESSION,
            AssembleMode::UsedMultipleTimes,
        );
        self.write("switch ");
        self.write(&value_expr);
        self.write_line(" {");
        self.indentation += 1;

        let mut native_cases: Vec<SwitchCaseIr> = Vec::new();
        let mut fallthrough_cases: Vec<SwitchCaseIr> = Vec::new();
        let mut previous_case_fell_through = false;
        let mut found_native_default = false;
        let mut found_fallthrough_default = false;

        let last_idx = cases.len().saturating_sub(1);
        for (index, sc) in cases.iter().enumerate() {
            if self.prog.stmt(sc.stmt).is_empty {
                if previous_case_fell_through {
                    fallthrough_cases.push(sc.clone());
                    found_fallthrough_default |= sc.is_default;
                } else {
                    native_cases.push(sc.clone());
                    found_native_default |= sc.is_default;
                }
                continue;
            }

            if index == last_idx || self.prog.switch_case_contains_unconditional_exit(sc.stmt) {
                if previous_case_fell_through {
                    fallthrough_cases.push(sc.clone());
                    found_fallthrough_default |= sc.is_default;

                    self.write_emulated_switch_fallthrough_cases(&fallthrough_cases, &value_expr);
                    fallthrough_cases.clear();
                    previous_case_fell_through = false;
                } else {
                    native_cases.push(sc.clone());
                    found_native_default |= sc.is_default;

                    self.write_switch_cases(&native_cases);
                    native_cases.clear();
                }
                continue;
            }

            fallthrough_cases.extend(native_cases.drain(..));
            fallthrough_cases.push(sc.clone());
            found_fallthrough_default |= sc.is_default;
            previous_case_fell_through = true;
        }

        self.write_switch_cases(&native_cases);
        native_cases.clear();

        self.write_emulated_switch_fallthrough_cases(&fallthrough_cases, &value_expr);
        fallthrough_cases.clear();

        if !found_native_default && !found_fallthrough_default {
            self.write_line("case default {}");
        }

        self.indentation -= 1;
        self.write_line("}");
    }

    fn write_var_declaration(&mut self, var_id: VarId, value: Option<ExprId>) {
        let initial_value = match value {
            Some(vid) => {
                self.assemble_expression(vid, OperatorPrecedence::Assignment, AssembleMode::Auto)
            }
            None => String::new(),
        };

        let var = self.prog.var(var_id).clone();
        if (var.modifier_flags & modifier_flag::CONST) != 0
            || (var.write_count == 1 && value.is_some())
        {
            let use_const = !self.at_function_scope
                || value.is_some_and(|v| self.prog.is_compile_time_constant(v));
            self.write(if use_const { "const " } else { "let " });
        } else {
            self.write("var ");
        }
        let name = self.assemble_name(&var.mangled_name);
        self.write(&name);
        self.write(": ");
        let wt = self.to_wgsl_type(var.type_id, Some(&var.layout), false);
        self.write(&wt);

        if value.is_some() {
            self.write(" = ");
            self.write(&initial_value);
        }

        self.write(";");
    }

    // ========================================================================
    // LValues & Indexed Swizzle Rewrite
    // ========================================================================

    fn rewrite_indexed_swizzle(
        &mut self,
        idx_pos: Position,
        idx_type: TypeId,
        base_id: ExprId,
        index_id: ExprId,
    ) -> Option<ExprId> {
        let (sw_base_id, components) = match &self.prog.expr(base_id).kind {
            ExprIr::Swizzle { base, components } => (*base, components.clone()),
            _ => return None,
        };

        // If index is a compile-time constant integer, fold like `IndexExpression::Make`.
        if let Some(ci) = self.prog.get_constant_int(index_id) {
            if ci >= 0 && (ci as usize) < components.len() {
                let comp = components[ci as usize];
                return Some(self.prog.add_expr(ExprNode {
                    expr_type: idx_type,
                    pos: idx_pos,
                    kind: ExprIr::Swizzle {
                        base: sw_base_id,
                        components: vec![comp],
                    },
                }));
            }
        }

        // Synthesize `int` scalar type and `intN` vector type.
        let int_ty_id = self.prog.add_type(TypeIr {
            name: "int".to_owned(),
            display_name: "int".to_owned(),
            abbreviated_name: "i".to_owned(),
            pos: Position::INVALID,
            type_kind: TypeKind::Scalar,
            number_kind: NumberKind::Signed,
            texture_access: TextureAccess::Sample,
            resolved_type: INVALID_ID,
            component_type: INVALID_ID,
            column_type: INVALID_ID,
            columns: 1,
            rows: 1,
            slot_count: 1,
            dimensions: SpvDim::DimMax,
            builtin_tag: BuiltinTypeTag::Int,
            high_precision: true,
            is_interface_block: false,
            fields: Vec::new(),
        });
        let count = components.len() as i32;
        let vec_ty_id = self.prog.add_type(TypeIr {
            name: format!("int{}", count),
            display_name: format!("int{}", count),
            abbreviated_name: format!("i{}", count),
            pos: Position::INVALID,
            type_kind: TypeKind::Vector,
            number_kind: NumberKind::Nonnumeric,
            texture_access: TextureAccess::Sample,
            resolved_type: INVALID_ID,
            component_type: int_ty_id,
            column_type: INVALID_ID,
            columns: count,
            rows: 1,
            slot_count: count as usize,
            dimensions: SpvDim::DimMax,
            builtin_tag: BuiltinTypeTag::None,
            high_precision: true,
            is_interface_block: false,
            fields: Vec::new(),
        });

        let mut args = Vec::with_capacity(components.len());
        for &c in &components {
            args.push(self.prog.add_expr(ExprNode {
                expr_type: int_ty_id,
                pos: idx_pos,
                kind: ExprIr::Literal {
                    value: LiteralValue::Int(c as i8 as i64),
                },
            }));
        }

        let vec_expr_id = self.prog.add_expr(ExprNode {
            expr_type: vec_ty_id,
            pos: idx_pos,
            kind: ExprIr::ConstructorCompound {
                type_id: vec_ty_id,
                args,
            },
        });
        let inner_idx_id = self.prog.add_expr(ExprNode {
            expr_type: int_ty_id,
            pos: idx_pos,
            kind: ExprIr::Index {
                base: vec_expr_id,
                index: index_id,
            },
        });
        let outer_idx_id = self.prog.add_expr(ExprNode {
            expr_type: idx_type,
            pos: idx_pos,
            kind: ExprIr::Index {
                base: sw_base_id,
                index: inner_idx_id,
            },
        });
        Some(outer_idx_id)
    }

    fn make_lvalue(&mut self, expr_id: ExprId) -> Option<LValue> {
        let node = self.prog.expr(expr_id).clone();
        match node.kind {
            ExprIr::VariableReference { var, .. } => {
                Some(LValue::Pointer(self.variable_reference_name_for_lvalue(var)))
            }
            ExprIr::FieldAccess {
                base,
                field_index,
                owner_kind,
            } => Some(LValue::Pointer(self.assemble_field_access(
                base,
                field_index,
                owner_kind,
            ))),
            ExprIr::Index { base, index } => {
                let base_ty_id = self.prog.expr(base).expr_type;
                if self.prog.ty(base_ty_id).is_vector() {
                    if let Some(rewrite_id) =
                        self.rewrite_indexed_swizzle(node.pos, node.expr_type, base, index)
                    {
                        let s = self.assemble_expression(
                            rewrite_id,
                            OperatorPrecedence::Assignment,
                            AssembleMode::Auto,
                        );
                        Some(LValue::VectorComponent(s))
                    } else {
                        Some(LValue::VectorComponent(
                            self.assemble_index_expression(base, index),
                        ))
                    }
                } else {
                    Some(LValue::Pointer(self.assemble_index_expression(base, index)))
                }
            }
            ExprIr::Swizzle { base, components } => {
                if components.len() == 1 {
                    Some(LValue::VectorComponent(
                        self.assemble_swizzle(base, &components),
                    ))
                } else {
                    let base_str = self.assemble_expression(
                        base,
                        OperatorPrecedence::Assignment,
                        AssembleMode::Auto,
                    );
                    let base_ty_id = self.prog.expr(base).expr_type;
                    let base_wgsl = self.to_wgsl_type(base_ty_id, None, false);
                    let slot_count = self.prog.ty(base_ty_id).slot_count;
                    Some(LValue::new_swizzle(
                        base_str,
                        base_wgsl,
                        slot_count,
                        components,
                    ))
                }
            }
            _ => {
                self.error(node.pos, "unsupported lvalue type".to_owned());
                None
            }
        }
    }

    // ========================================================================
    // Scratch variables & Expressions
    // ========================================================================

    fn write_scratch_var_typed(&mut self, wgsl_type: &str, value: &str) -> String {
        let n = self.scratch_count;
        self.scratch_count += 1;
        let name = format!("_skTemp{}", n);
        self.write("var ");
        self.write(&name);
        self.write(": ");
        self.write(wgsl_type);
        if !value.is_empty() {
            self.write(" = ");
            self.write(value);
        }
        self.write_line(";");
        name
    }

    fn write_scratch_var(&mut self, type_id: TypeId, value: &str) -> String {
        let wt = self.to_wgsl_type(type_id, None, false);
        self.write_scratch_var_typed(&wt, value)
    }

    fn write_scratch_let(&mut self, expr: &str, is_compile_time_constant: bool) -> String {
        let n = self.scratch_count;
        self.scratch_count += 1;
        let name = format!("_skTemp{}", n);
        self.write(if self.at_function_scope && !is_compile_time_constant {
            "let "
        } else {
            "const "
        });
        self.write(&name);
        self.write(" = ");
        self.write(expr);
        self.write_line(";");
        name
    }

    fn compute_needs_const_eval_workaround(&self, expr_id: ExprId) -> bool {
        match &self.prog.expr(expr_id).kind {
            ExprIr::FunctionCall { func, args, .. } => {
                self.prog.func(*func).is_intrinsic() && self.all_arguments_constant(args)
            }
            ExprIr::Binary { op, left, right } => match op {
                OperatorKind::Minus
                | OperatorKind::Plus
                | OperatorKind::Star
                | OperatorKind::Slash => {
                    self.prog.get_constant_value_or_null(*left).is_some()
                        && self.prog.get_constant_value_or_null(*right).is_some()
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn assemble_expression(
        &mut self,
        expr_id: ExprId,
        parent_precedence: OperatorPrecedence,
        mode: AssembleMode,
    ) -> String {
        if mode == AssembleMode::ForceLet
            || (mode == AssembleMode::UsedMultipleTimes && self.is_nontrivial_expression(expr_id))
            || self.needs_const_eval_workaround
        {
            let can_be_const = !self.needs_const_eval_workaround
                && mode != AssembleMode::ForceLet
                && self.prog.is_compile_time_constant(expr_id);
            self.needs_const_eval_workaround = false;
            let expr = self.assemble_expression(
                expr_id,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            );
            return self.write_scratch_let(&expr, can_be_const);
        }

        // AutoConstEvalWorkaround RAII equivalent
        let orig_workaround = self.needs_const_eval_workaround;
        self.needs_const_eval_workaround = self.compute_needs_const_eval_workaround(expr_id);

        let node = self.prog.expr(expr_id).clone();
        let result = match node.kind {
            ExprIr::Binary { op, left, right } => self.assemble_binary_expression(
                left,
                op,
                right,
                node.expr_type,
                parent_precedence,
            ),
            ExprIr::ConstructorCompound { type_id, args } => {
                self.assemble_constructor_compound(node.pos, type_id, &args)
            }
            ExprIr::ConstructorArrayCast { type_id, arg } => {
                self.assemble_constructor_array_cast(type_id, arg, parent_precedence)
            }
            ExprIr::ConstructorArray { type_id, args }
            | ExprIr::ConstructorStruct { type_id, args } => {
                self.assemble_any_constructor(type_id, &args)
            }
            ExprIr::ConstructorCompoundCast { type_id, arg }
            | ExprIr::ConstructorScalarCast { type_id, arg }
            | ExprIr::ConstructorSplat { type_id, arg } => {
                self.assemble_any_constructor(type_id, &[arg])
            }
            ExprIr::ConstructorDiagonalMatrix { type_id, arg } => {
                self.assemble_constructor_diagonal_matrix(type_id, arg)
            }
            ExprIr::ConstructorMatrixResize { type_id, arg } => {
                self.assemble_constructor_matrix_resize(type_id, arg)
            }
            ExprIr::Empty => "false".to_owned(),
            ExprIr::FieldAccess {
                base,
                field_index,
                owner_kind,
            } => self.assemble_field_access(base, field_index, owner_kind),
            ExprIr::FunctionCall {
                func,
                args,
                const_int_arg,
            } => self.assemble_function_call(
                node.pos,
                node.expr_type,
                func,
                &args,
                const_int_arg,
                parent_precedence,
            ),
            ExprIr::Index { base, index } => self.assemble_index_expression(base, index),
            ExprIr::Literal { value } => self.assemble_literal(node.expr_type, value),
            ExprIr::Prefix { op, operand } => {
                self.assemble_prefix_expression(op, operand, parent_precedence)
            }
            ExprIr::Postfix { op, operand } => {
                self.assemble_postfix_expression(op, operand, parent_precedence)
            }
            ExprIr::Setting { name } => {
                if self.caps.setting_value(&name) {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            ExprIr::Swizzle { base, components } => self.assemble_swizzle(base, &components),
            ExprIr::Ternary {
                test,
                if_true,
                if_false,
            } => self.assemble_ternary_expression(
                node.expr_type,
                test,
                if_true,
                if_false,
                parent_precedence,
            ),
            ExprIr::VariableReference { var, .. } => {
                self.assemble_variable_reference(node.pos, var)
            }
        };

        self.needs_const_eval_workaround = orig_workaround;
        result
    }

    fn binary_op_needs_componentwise_matrix_polyfill(
        &self,
        left_type: TypeId,
        right_type: TypeId,
        op: OperatorKind,
    ) -> bool {
        let lt = self.prog.ty(left_type);
        let rt = self.prog.ty(right_type);
        match op {
            OperatorKind::Slash | OperatorKind::SlashEq => {
                if lt.is_matrix() && rt.is_matrix() {
                    return true;
                }
                (lt.is_matrix() && rt.is_scalar()) || (lt.is_scalar() && rt.is_matrix())
            }
            OperatorKind::Plus
            | OperatorKind::PlusEq
            | OperatorKind::Minus
            | OperatorKind::MinusEq => {
                (lt.is_matrix() && rt.is_scalar()) || (lt.is_scalar() && rt.is_matrix())
            }
            _ => false,
        }
    }

    fn assemble_componentwise_matrix_binary(
        &self,
        left_type: TypeId,
        right_type: TypeId,
        left: &str,
        right: &str,
        op: OperatorKind,
    ) -> String {
        let left_is_mat = self.prog.ty(left_type).is_matrix();
        let right_is_mat = self.prog.ty(right_type).is_matrix();
        let mat_type = if left_is_mat { left_type } else { right_type };

        let mut expr = format!("{}(", self.to_wgsl_type(mat_type, None, false));
        let cols = self.prog.ty(mat_type).columns;
        for c in 0..cols {
            if c > 0 {
                expr.push_str(", ");
            }
            expr.push_str(left);
            if left_is_mat {
                expr.push('[');
                expr.push_str(&c.to_string());
                expr.push(']');
            }
            expr.push_str(op.operator_name());
            expr.push_str(right);
            if right_is_mat {
                expr.push('[');
                expr.push_str(&c.to_string());
                expr.push(']');
            }
        }
        expr.push(')');
        expr
    }

    fn assemble_binary_expression(
        &mut self,
        left: ExprId,
        mut op: OperatorKind,
        right: ExprId,
        result_type: TypeId,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        if op == OperatorKind::LogicalAnd && self.prog.has_side_effects(right) {
            let expr = self.write_scratch_var(result_type, "");
            let left_expr = self.assemble_expression(
                left,
                OperatorPrecedence::EXPRESSION,
                AssembleMode::Auto,
            );
            self.write("if ");
            self.write(&left_expr);
            self.write_line(" {");

            self.indentation += 1;
            let right_expr = self.assemble_expression(
                right,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            );
            self.write(&expr);
            self.write(" = ");
            self.write(&right_expr);
            self.write_line(";");
            self.indentation -= 1;

            self.write_line("} else {");

            self.indentation += 1;
            self.write(&expr);
            self.write_line(" = false;");
            self.indentation -= 1;

            self.write_line("}");
            return expr;
        }

        if op == OperatorKind::LogicalOr && self.prog.has_side_effects(right) {
            let expr = self.write_scratch_var(result_type, "");
            let left_expr = self.assemble_expression(
                left,
                OperatorPrecedence::EXPRESSION,
                AssembleMode::Auto,
            );
            self.write("if ");
            self.write(&left_expr);
            self.write_line(" {");

            self.indentation += 1;
            self.write(&expr);
            self.write_line(" = true;");
            self.indentation -= 1;

            self.write_line("} else {");

            self.indentation += 1;
            let right_expr = self.assemble_expression(
                right,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            );
            self.write(&expr);
            self.write(" = ");
            self.write(&right_expr);
            self.write_line(";");
            self.indentation -= 1;

            self.write_line("}");
            return expr;
        }

        if op == OperatorKind::Comma {
            let _ = self.assemble_expression(left, OperatorPrecedence::Statement, AssembleMode::Auto);
            return self.assemble_expression(right, parent_precedence, AssembleMode::Auto);
        }

        let left_type = self.prog.expr(left).expr_type;
        let right_type = self.prog.expr(right).expr_type;
        let comp_matrix_op =
            self.binary_op_needs_componentwise_matrix_polyfill(left_type, right_type, op);

        if op.is_assignment() {
            let Some(lvalue) = self.make_lvalue(left) else {
                return String::new();
            };

            let expr = if op == OperatorKind::Eq {
                self.assemble_expression(right, OperatorPrecedence::Assignment, AssembleMode::Auto)
            } else {
                op = op.remove_assignment();
                let lhs = lvalue.load();
                let rhs = self.assemble_expression(
                    right,
                    op.binary_precedence(),
                    if comp_matrix_op {
                        AssembleMode::UsedMultipleTimes
                    } else {
                        AssembleMode::Auto
                    },
                );
                if comp_matrix_op {
                    self.assemble_componentwise_matrix_binary(left_type, right_type, &lhs, &rhs, op)
                } else {
                    format!("{}{}{}", lhs, operator_name(op), rhs)
                }
            };

            self.write_line(&lvalue.store(&expr));
            return lvalue.load();
        }

        if op.is_equality() {
            return self.assemble_equality_expr_nodes(left, right, op, parent_precedence);
        }

        let mut precedence = op.binary_precedence();
        let need_parens = precedence >= parent_precedence;
        if binary_op_is_ambiguous_in_wgsl(op) {
            precedence = OperatorPrecedence::Parentheses;
        }

        let mut expr = String::new();
        if need_parens {
            expr.push('(');
        }

        let mode = if comp_matrix_op {
            AssembleMode::UsedMultipleTimes
        } else {
            AssembleMode::Auto
        };
        let lhs = self.assemble_expression(left, precedence, mode);
        let rhs = self.assemble_expression(right, precedence, mode);
        if comp_matrix_op {
            expr.push_str(&self.assemble_componentwise_matrix_binary(
                left_type, right_type, &lhs, &rhs, op,
            ));
        } else {
            expr.push_str(&lhs);
            expr.push_str(operator_name(op));
            expr.push_str(&rhs);
        }

        if need_parens {
            expr.push(')');
        }
        expr
    }

    fn assemble_field_access(
        &mut self,
        base: ExprId,
        field_index: usize,
        owner_kind: FieldAccessOwnerKind,
    ) -> String {
        let base_type_id = self.prog.expr(base).expr_type;
        let field = self.prog.ty(base_type_id).fields[field_index].clone();

        if let Some(info) = self.field_polyfill_map.get_mut(&(base_type_id, field_index)) {
            info.was_accessed = true;
            let mut expr = info.replacement_name.clone();
            if let ExprIr::Index { index, .. } = self.prog.expr(base).kind {
                let idx_str = self.assemble_expression(
                    index,
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                );
                expr.push('[');
                expr.push_str(&idx_str);
                expr.push(']');
            }
            return expr;
        }

        let mut expr = match owner_kind {
            FieldAccessOwnerKind::Default => {
                let b = self.assemble_expression(
                    base,
                    OperatorPrecedence::Postfix,
                    AssembleMode::Auto,
                );
                format!("{}.", b)
            }
            FieldAccessOwnerKind::AnonymousInterfaceBlock => {
                if let ExprIr::VariableReference { var, .. } = self.prog.expr(base).kind {
                    if field.layout.builtin != SK_POINTSIZE_BUILTIN {
                        self.variable_prefix(var)
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                }
            }
        };

        expr.push_str(&self.assemble_name(&field.name));
        expr
    }

    // ========================================================================
    // Intrinsics & Function Calls
    // ========================================================================

    fn assemble_simple_intrinsic(
        &mut self,
        intrinsic_name: &str,
        call_type: TypeId,
        args: &[ExprId],
        wgsl_only_supports_high_precision: bool,
    ) -> String {
        let mut expr = String::from(intrinsic_name);
        expr.push('(');
        for (i, &arg_id) in args.iter().enumerate() {
            if i > 0 {
                expr.push_str(", ");
            }
            let arg_type = self.prog.expr(arg_id).expr_type;
            let argument = self.assemble_expression(
                arg_id,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            );
            if wgsl_only_supports_high_precision && self.type_is_low_precision(arg_type) {
                let high_p_type = self.to_wgsl_type(arg_type, None, true);
                expr.push_str(&high_p_type);
                expr.push('(');
                expr.push_str(&argument);
                expr.push(')');
            } else if self.prog.ty(arg_type).is_atomic() {
                expr.push('&');
                expr.push_str(&argument);
            } else {
                expr.push_str(&argument);
            }
        }
        expr.push(')');

        if wgsl_only_supports_high_precision && self.type_is_low_precision(call_type) {
            let low_p_type = self.to_wgsl_type(call_type, None, false);
            return format!("{}({})", low_p_type, expr);
        }
        expr
    }

    fn assemble_vectorized_intrinsic(
        &mut self,
        intrinsic_name: &str,
        call_type: TypeId,
        args: &[ExprId],
    ) -> String {
        let mut expr = String::from(intrinsic_name);
        expr.push('(');
        let returns_vector = self.prog.ty(call_type).is_vector();
        let call_wgsl = if returns_vector {
            self.to_wgsl_type(call_type, None, false)
        } else {
            String::new()
        };

        for (i, &arg_id) in args.iter().enumerate() {
            if i > 0 {
                expr.push_str(", ");
            }
            let vectorize = returns_vector && self.prog.ty(self.prog.expr(arg_id).expr_type).is_scalar();
            if vectorize {
                expr.push_str(&call_wgsl);
                expr.push('(');
            }
            expr.push_str(&self.assemble_expression(
                arg_id,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            ));
            if vectorize {
                expr.push(')');
            }
        }
        expr.push(')');
        expr
    }

    fn assemble_unary_op_intrinsic(
        &mut self,
        op: OperatorKind,
        args: &[ExprId],
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let need_parens = OperatorPrecedence::Prefix >= parent_precedence;
        let mut expr = String::new();
        if need_parens {
            expr.push('(');
        }
        expr.push_str(operator_name(op));
        expr.push_str(&self.assemble_expression(
            args[0],
            OperatorPrecedence::Prefix,
            AssembleMode::Auto,
        ));
        if need_parens {
            expr.push(')');
        }
        expr
    }

    fn assemble_binary_op_intrinsic(
        &mut self,
        op: OperatorKind,
        args: &[ExprId],
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let precedence = op.binary_precedence();
        let need_parens = precedence >= parent_precedence || binary_op_is_ambiguous_in_wgsl(op);
        let mut expr = String::new();
        if need_parens {
            expr.push('(');
        }
        expr.push_str(&self.assemble_expression(args[0], precedence, AssembleMode::Auto));
        expr.push_str(operator_name(op));
        expr.push_str(&self.assemble_expression(args[1], precedence, AssembleMode::Auto));
        if need_parens {
            expr.push(')');
        }
        expr
    }

    fn assemble_out_assigned_intrinsic(
        &mut self,
        intrinsic_name: &str,
        return_field: &str,
        out_field: &str,
        args: &[ExprId],
    ) -> String {
        let arg0 = self.assemble_expression(
            args[0],
            OperatorPrecedence::Sequence,
            AssembleMode::Auto,
        );
        let call_expr = format!("{}({})", intrinsic_name, arg0);
        let mut expr = self.write_scratch_let(&call_expr, false);
        expr.push('.');

        let Some(lvalue) = self.make_lvalue(args[1]) else {
            return String::new();
        };
        let out_value = format!("{}{}", expr, out_field);
        self.write_line(&lvalue.store(&out_value));

        expr.push_str(return_field);
        expr
    }

    fn assemble_partial_sample_call(
        &mut self,
        function_name: &str,
        call_type: TypeId,
        sampler: ExprId,
        coords: ExprId,
    ) -> (String, &'static str) {
        let mut expr = format!("{}(", function_name);
        let sampler_ty = self.prog.ty(self.prog.expr(sampler).expr_type).type_kind;
        if sampler_ty == TypeKind::Sampler {
            let s1 = self.assemble_expression(
                sampler,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            );
            expr.push_str(&s1);
            expr.push_str(K_TEXTURE_SUFFIX);
            expr.push_str(", ");
            let s2 = self.assemble_expression(
                sampler,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            );
            expr.push_str(&s2);
            expr.push_str(K_SAMPLER_SUFFIX);
            expr.push_str(", ");
        } else {
            let s = self.assemble_expression(
                sampler,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            );
            expr.push_str(&s);
            expr.push_str(", ");
        }

        let coords_cols = self.prog.ty(self.prog.expr(coords).expr_type).columns;
        if coords_cols == 3 {
            let coords_const = self.prog.get_constant_value_or_null(coords).is_some();
            let vec3_coords = self.assemble_expression(
                coords,
                OperatorPrecedence::Multiplicative,
                if coords_const {
                    AssembleMode::ForceLet
                } else {
                    AssembleMode::UsedMultipleTimes
                },
            );
            expr.push_str(&vec3_coords);
            expr.push_str(".xy / ");
            expr.push_str(&vec3_coords);
            expr.push_str(".z");
        } else {
            let c = self.assemble_expression(
                coords,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            );
            expr.push_str(&c);
        }

        if self.type_is_low_precision(call_type) {
            let low_p = self.to_wgsl_type(call_type, None, false);
            (format!("{}({}", low_p, expr), "))")
        } else {
            (expr, ")")
        }
    }

    fn assemble_texture_from_image_or_sampler(&mut self, arg: ExprId) -> String {
        let mut expr =
            self.assemble_expression(arg, OperatorPrecedence::Sequence, AssembleMode::Auto);
        if self.prog.ty(self.prog.expr(arg).expr_type).type_kind == TypeKind::Sampler {
            expr.push_str(K_TEXTURE_SUFFIX);
        }
        expr
    }

    fn assemble_inverse_polyfill(&mut self, call_type: TypeId, args: &[ExprId]) -> String {
        let arg_ty_id = self.prog.expr(args[0]).expr_type;
        let rows = self.prog.ty(arg_ty_id).rows;
        let cols = self.prog.ty(arg_ty_id).columns;
        let use_f16 = self.type_is_low_precision(arg_ty_id);
        let type_name = if use_f16 { "f16" } else { "f32" };
        let suffix = if use_f16 { "h" } else { "f" };
        let idx = (rows - 2) as usize;

        let already_written = if use_f16 {
            let prev = self.f16_polyfills.inverse[idx];
            self.f16_polyfills.inverse[idx] = true;
            prev
        } else {
            let prev = self.f32_polyfills.inverse[idx];
            self.f32_polyfills.inverse[idx] = true;
            prev
        };

        if !already_written {
            let code = match idx {
                0 => generate_inverse2x2(type_name, suffix),
                1 => generate_inverse3x3(type_name, suffix),
                _ => generate_inverse4x4(type_name, suffix),
            };
            self.header.push_str(&code);
        }

        let fn_name = format!("inverse_{}x{}{}", rows, cols, suffix);
        self.assemble_simple_intrinsic(&fn_name, call_type, args, false)
    }

    fn assemble_outer_product_polyfill(&mut self, call_type: TypeId, args: &[ExprId]) -> String {
        let r = self.prog.ty(self.prog.expr(args[0]).expr_type).columns;
        let c = self.prog.ty(self.prog.expr(args[1]).expr_type).columns;
        let use_f16 = self.type_is_low_precision(call_type);
        let type_name = if use_f16 { "f16" } else { "f32" };
        let suffix = if use_f16 { "h" } else { "f" };
        let c_idx = (c - 2) as usize;
        let r_idx = (r - 2) as usize;

        let already_written = if use_f16 {
            let prev = self.f16_polyfills.outer_product[c_idx][r_idx];
            self.f16_polyfills.outer_product[c_idx][r_idx] = true;
            prev
        } else {
            let prev = self.f32_polyfills.outer_product[c_idx][r_idx];
            self.f32_polyfills.outer_product[c_idx][r_idx] = true;
            prev
        };

        if !already_written {
            let code = gen_outer_product_fn(type_name, suffix, c, r);
            self.header.push_str(&code);
        }

        let fn_name = format!("outer_product_{}x{}{}", c, r, suffix);
        self.assemble_simple_intrinsic(&fn_name, call_type, args, false)
    }

    fn assemble_intrinsic_call(
        &mut self,
        call_pos: Position,
        call_type: TypeId,
        func_id: FuncDeclId,
        kind: IntrinsicKind,
        args: &[ExprId],
        const_int_arg: Option<i64>,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        if kind.is_subgroup() && !self.caps.subgroup_support {
            let fn_name = self.prog.func(func_id).name.clone();
            self.error(call_pos, format!("'{}' not supported", fn_name));
            return String::new();
        }

        match kind {
            IntrinsicKind::SubgroupBroadcast => {
                let id = const_int_arg
                    .or_else(|| self.prog.get_constant_int(args[1]))
                    .unwrap_or(0);
                let arg0 = self.assemble_expression(
                    args[0],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                );
                format!("subgroupBroadcast({}, {}u)", arg0, id)
            }
            IntrinsicKind::WorkgroupUniformLoad => {
                let arg0 = self.assemble_expression(
                    args[0],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                );
                format!("workgroupUniformLoad(&{})", arg0)
            }
            IntrinsicKind::Atan => {
                let name = if args.len() == 1 { "atan" } else { "atan2" };
                self.assemble_simple_intrinsic(name, call_type, args, false)
            }
            IntrinsicKind::DFdx => self.assemble_simple_intrinsic("dpdx", call_type, args, true),
            IntrinsicKind::DFdy => self.assemble_simple_intrinsic("dpdy", call_type, args, true),
            IntrinsicKind::Dot => {
                if self.prog.ty(self.prog.expr(args[0]).expr_type).is_scalar() {
                    self.assemble_binary_op_intrinsic(OperatorKind::Star, args, parent_precedence)
                } else {
                    self.assemble_simple_intrinsic("dot", call_type, args, false)
                }
            }
            IntrinsicKind::Equal => {
                self.assemble_binary_op_intrinsic(OperatorKind::EqEq, args, parent_precedence)
            }
            IntrinsicKind::Faceforward => {
                if self.prog.ty(self.prog.expr(args[0]).expr_type).is_scalar() {
                    self.needs_const_eval_workaround = false;
                    let n = self.assemble_expression(
                        args[0],
                        OperatorPrecedence::Prefix,
                        AssembleMode::UsedMultipleTimes,
                    );
                    let inref_const = self.prog.get_constant_value_or_null(args[1]).is_some()
                        && self.prog.get_constant_value_or_null(args[2]).is_some();
                    let i = self.assemble_expression(
                        args[1],
                        OperatorPrecedence::Multiplicative,
                        if inref_const {
                            AssembleMode::ForceLet
                        } else {
                            AssembleMode::Auto
                        },
                    );
                    let nref = self.assemble_expression(
                        args[2],
                        OperatorPrecedence::Multiplicative,
                        AssembleMode::Auto,
                    );
                    format!("select(-{}, {}, {} * {} < 0)", n, n, i, nref)
                } else {
                    self.assemble_simple_intrinsic("faceForward", call_type, args, false)
                }
            }
            IntrinsicKind::Frexp => {
                self.assemble_out_assigned_intrinsic("frexp", "fract", "exp", args)
            }
            IntrinsicKind::GreaterThan => {
                self.assemble_binary_op_intrinsic(OperatorKind::Gt, args, parent_precedence)
            }
            IntrinsicKind::GreaterThanEqual => {
                self.assemble_binary_op_intrinsic(OperatorKind::GtEq, args, parent_precedence)
            }
            IntrinsicKind::Inverse => self.assemble_inverse_polyfill(call_type, args),
            IntrinsicKind::OuterProduct => self.assemble_outer_product_polyfill(call_type, args),
            IntrinsicKind::Inversesqrt => {
                self.assemble_simple_intrinsic("inverseSqrt", call_type, args, false)
            }
            IntrinsicKind::LessThan => {
                self.assemble_binary_op_intrinsic(OperatorKind::Lt, args, parent_precedence)
            }
            IntrinsicKind::LessThanEqual => {
                self.assemble_binary_op_intrinsic(OperatorKind::LtEq, args, parent_precedence)
            }
            IntrinsicKind::MatrixCompMult => {
                let arg0 = self.assemble_expression(
                    args[0],
                    OperatorPrecedence::Postfix,
                    AssembleMode::UsedMultipleTimes,
                );
                let arg1 = self.assemble_expression(
                    args[1],
                    OperatorPrecedence::Postfix,
                    AssembleMode::UsedMultipleTimes,
                );
                self.assemble_componentwise_matrix_binary(
                    self.prog.expr(args[0]).expr_type,
                    self.prog.expr(args[1]).expr_type,
                    &arg0,
                    &arg1,
                    OperatorKind::Star,
                )
            }
            IntrinsicKind::Mix => {
                let arg2_comp = self.component_type_id(self.prog.expr(args[2]).expr_type);
                let name = if self.prog.ty(arg2_comp).is_boolean() {
                    "select"
                } else {
                    "mix"
                };
                self.assemble_vectorized_intrinsic(name, call_type, args)
            }
            IntrinsicKind::Mod => {
                let arg0 = self.assemble_expression(
                    args[0],
                    OperatorPrecedence::Additive,
                    AssembleMode::UsedMultipleTimes,
                );
                let arg1 = self.assemble_expression(
                    args[1],
                    OperatorPrecedence::Additive,
                    AssembleMode::UsedMultipleTimes,
                );
                format!("({} - {} * floor({} / {}))", arg0, arg1, arg0, arg1)
            }
            IntrinsicKind::Modf => {
                self.assemble_out_assigned_intrinsic("modf", "fract", "whole", args)
            }
            IntrinsicKind::Normalize => {
                let name = if self.prog.ty(self.prog.expr(args[0]).expr_type).is_scalar() {
                    "sign"
                } else {
                    "normalize"
                };
                self.assemble_simple_intrinsic(name, call_type, args, false)
            }
            IntrinsicKind::Not => self.assemble_unary_op_intrinsic(
                OperatorKind::LogicalNot,
                args,
                parent_precedence,
            ),
            IntrinsicKind::NotEqual => {
                self.assemble_binary_op_intrinsic(OperatorKind::Neq, args, parent_precedence)
            }
            IntrinsicKind::PackHalf2x16 => {
                self.assemble_simple_intrinsic("pack2x16float", call_type, args, false)
            }
            IntrinsicKind::PackSnorm2x16 => {
                self.assemble_simple_intrinsic("pack2x16snorm", call_type, args, false)
            }
            IntrinsicKind::PackSnorm4x8 => {
                self.assemble_simple_intrinsic("pack4x8snorm", call_type, args, false)
            }
            IntrinsicKind::PackUnorm2x16 => {
                self.assemble_simple_intrinsic("pack2x16unorm", call_type, args, false)
            }
            IntrinsicKind::PackUnorm4x8 => {
                self.assemble_simple_intrinsic("pack4x8unorm", call_type, args, false)
            }
            IntrinsicKind::FindLSB => {
                let lsb =
                    self.assemble_simple_intrinsic("firstTrailingBit", call_type, args, false);
                let arg0_comp = self.component_type_id(self.prog.expr(args[0]).expr_type);
                if self.prog.ty(arg0_comp).is_signed() {
                    lsb
                } else {
                    format!("{}({})", self.to_wgsl_type(call_type, None, false), lsb)
                }
            }
            IntrinsicKind::FindMSB => {
                let msb =
                    self.assemble_simple_intrinsic("firstLeadingBit", call_type, args, false);
                let arg0_comp = self.component_type_id(self.prog.expr(args[0]).expr_type);
                if self.prog.ty(arg0_comp).is_signed() {
                    msb
                } else {
                    format!("{}({})", self.to_wgsl_type(call_type, None, false), msb)
                }
            }
            IntrinsicKind::BitCount => {
                let bc = self.assemble_simple_intrinsic("countOneBits", call_type, args, false);
                let arg0_comp = self.component_type_id(self.prog.expr(args[0]).expr_type);
                if self.prog.ty(arg0_comp).is_signed() {
                    bc
                } else {
                    format!("{}({})", self.to_wgsl_type(call_type, None, false), bc)
                }
            }
            IntrinsicKind::FloatBitsToInt
            | IntrinsicKind::FloatBitsToUint
            | IntrinsicKind::IntBitsToFloat
            | IntrinsicKind::UintBitsToFloat => {
                let out_ty = self.to_wgsl_type(call_type, None, false);
                let name = format!("bitcast<{}>", out_ty);
                self.assemble_simple_intrinsic(&name, call_type, args, false)
            }
            IntrinsicKind::RoundEven | IntrinsicKind::Round => {
                self.assemble_simple_intrinsic("round", call_type, args, false)
            }
            IntrinsicKind::Reflect => {
                if self.prog.ty(self.prog.expr(args[0]).expr_type).is_scalar() {
                    self.needs_const_eval_workaround = false;
                    let i = self.assemble_expression(
                        args[0],
                        OperatorPrecedence::Multiplicative,
                        AssembleMode::UsedMultipleTimes,
                    );
                    let mode = if self.prog.get_constant_value_or_null(args[1]).is_some() {
                        AssembleMode::ForceLet
                    } else {
                        AssembleMode::UsedMultipleTimes
                    };
                    let n = self.assemble_expression(
                        args[1],
                        OperatorPrecedence::Multiplicative,
                        mode,
                    );
                    format!("({} - 2 * {} * {} * {})", i, n, i, n)
                } else {
                    self.assemble_simple_intrinsic("reflect", call_type, args, false)
                }
            }
            IntrinsicKind::Refract => {
                if self.prog.ty(self.prog.expr(args[0]).expr_type).is_scalar() {
                    let i = self.assemble_expression(
                        args[0],
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    let n = self.assemble_expression(
                        args[1],
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    let eta = self.assemble_expression(
                        args[2],
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    let t0 = self.to_wgsl_type(self.prog.expr(args[0]).expr_type, None, false);
                    let t1 = self.to_wgsl_type(self.prog.expr(args[1]).expr_type, None, false);
                    format!("refract(vec2<{}>({}, 0), vec2<{}>({}, 0), {}).x", t0, i, t1, n, eta)
                } else {
                    self.assemble_simple_intrinsic("refract", call_type, args, false)
                }
            }
            IntrinsicKind::Sample => {
                let call_includes_bias = args.len() == 3;
                let (mut expr, close) = if self.settings.sharpen_textures || call_includes_bias {
                    let (mut e, c) = self.assemble_partial_sample_call(
                        "textureSampleBias",
                        call_type,
                        args[0],
                        args[1],
                    );
                    e.push_str(", ");
                    if call_includes_bias {
                        e.push_str(&self.assemble_expression(
                            args[2],
                            OperatorPrecedence::Additive,
                            AssembleMode::Auto,
                        ));
                        e.push_str(" + ");
                    }
                    e.push_str(&to_string_f32(if self.settings.sharpen_textures {
                        K_SHARPEN_TEXTURES_BIAS
                    } else {
                        0.0f32
                    }));
                    (e, c)
                } else {
                    self.assemble_partial_sample_call(
                        "textureSample",
                        call_type,
                        args[0],
                        args[1],
                    )
                };
                expr.push_str(close);
                expr
            }
            IntrinsicKind::SampleLod => {
                let (mut expr, close) = self.assemble_partial_sample_call(
                    "textureSampleLevel",
                    call_type,
                    args[0],
                    args[1],
                );
                expr.push_str(", ");
                expr.push_str(&self.assemble_expression(
                    args[2],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                ));
                expr.push_str(close);
                expr
            }
            IntrinsicKind::SampleGrad => {
                let (mut expr, close) = self.assemble_partial_sample_call(
                    "textureSampleGrad",
                    call_type,
                    args[0],
                    args[1],
                );
                expr.push_str(", ");
                expr.push_str(&self.assemble_expression(
                    args[2],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                ));
                expr.push_str(", ");
                expr.push_str(&self.assemble_expression(
                    args[3],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                ));
                expr.push_str(close);
                expr
            }
            IntrinsicKind::TextureRead => {
                let mut expr = String::from("textureLoad(");
                expr.push_str(&self.assemble_texture_from_image_or_sampler(args[0]));
                expr.push_str(", ");
                expr.push_str(&self.assemble_expression(
                    args[1],
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                ));
                expr.push_str(", 0)");
                if self.type_is_low_precision(call_type) {
                    let low_p = self.to_wgsl_type(call_type, None, false);
                    return format!("{}({})", low_p, expr);
                }
                expr
            }
            IntrinsicKind::TextureSize
            | IntrinsicKind::TextureWidth
            | IntrinsicKind::TextureHeight => {
                let mut expr = String::from("textureDimensions(");
                expr.push_str(&self.assemble_texture_from_image_or_sampler(args[0]));
                expr.push(')');
                if kind == IntrinsicKind::TextureWidth {
                    expr.push_str(".x");
                } else if kind == IntrinsicKind::TextureHeight {
                    expr.push_str(".y");
                }
                expr
            }
            IntrinsicKind::TextureWrite => {
                self.assemble_simple_intrinsic("textureStore", call_type, args, true)
            }
            IntrinsicKind::UnpackHalf2x16 => {
                self.assemble_simple_intrinsic("unpack2x16float", call_type, args, false)
            }
            IntrinsicKind::UnpackSnorm2x16 => {
                self.assemble_simple_intrinsic("unpack2x16snorm", call_type, args, false)
            }
            IntrinsicKind::UnpackSnorm4x8 => {
                self.assemble_simple_intrinsic("unpack4x8snorm", call_type, args, false)
            }
            IntrinsicKind::UnpackUnorm2x16 => {
                self.assemble_simple_intrinsic("unpack2x16unorm", call_type, args, false)
            }
            IntrinsicKind::UnpackUnorm4x8 => {
                self.assemble_simple_intrinsic("unpack4x8unorm", call_type, args, false)
            }
            IntrinsicKind::Clamp
            | IntrinsicKind::Max
            | IntrinsicKind::Min
            | IntrinsicKind::Smoothstep
            | IntrinsicKind::Step => {
                let name = self.prog.func(func_id).name.clone();
                self.assemble_vectorized_intrinsic(&name, call_type, args)
            }
            _ => {
                let name = self.prog.func(func_id).name.clone();
                self.assemble_simple_intrinsic(&name, call_type, args, false)
            }
        }
    }

    fn emit_call(
        &mut self,
        call_type: TypeId,
        parent_precedence: OperatorPrecedence,
        expr: &str,
        force_let: bool,
    ) -> String {
        if self.prog.ty(call_type).is_void() || parent_precedence >= OperatorPrecedence::Statement {
            self.write(expr);
            self.write_line(";");
            String::new()
        } else if force_let {
            self.write_scratch_let(expr, false)
        } else {
            expr.to_owned()
        }
    }

    fn assemble_function_call(
        &mut self,
        call_pos: Position,
        call_type: TypeId,
        func_id: FuncDeclId,
        args: &[ExprId],
        const_int_arg: Option<i64>,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let func = self.prog.func(func_id).clone();
        if func.is_intrinsic() {
            let expr = self.assemble_intrinsic_call(
                call_pos,
                call_type,
                func_id,
                func.intrinsic_kind,
                args,
                const_int_arg,
                parent_precedence,
            );
            return self.emit_call(call_type, parent_precedence, &expr, false);
        }

        let mut writeback: Vec<Option<LValue>> = Vec::with_capacity(args.len());
        let mut substitute_arg: Vec<String> = Vec::with_capacity(args.len());
        let mut needs_writeback = false;

        for (index, &arg_id) in args.iter().enumerate() {
            let pflags = self.prog.var(func.params[index]).modifier_flags;
            if (pflags & modifier_flag::OUT) != 0 {
                if let Some(lvalue) = self.make_lvalue(arg_id) {
                    let arg_type = self.prog.expr(arg_id).expr_type;
                    let sub = if (pflags & modifier_flag::IN) != 0 {
                        let loaded = lvalue.load();
                        self.write_scratch_var(arg_type, &loaded)
                    } else {
                        self.write_scratch_var(arg_type, "")
                    };
                    substitute_arg.push(sub);
                    writeback.push(Some(lvalue));
                    needs_writeback = true;
                } else {
                    substitute_arg.push(String::new());
                    writeback.push(None);
                }
            } else {
                substitute_arg.push(String::new());
                writeback.push(None);
            }
        }

        let mut expr = self.assemble_name(&func.mangled_name);
        expr.push('(');
        let mut wrote_any = false;

        let dep_args = self.function_dependency_args(func_id);
        if !dep_args.is_empty() {
            expr.push_str(&dep_args);
            wrote_any = true;
        }

        for (index, &arg_id) in args.iter().enumerate() {
            if wrote_any {
                expr.push_str(", ");
            }
            wrote_any = true;

            if !substitute_arg[index].is_empty() {
                expr.push('&');
                expr.push_str(&substitute_arg[index]);
            } else {
                let arg_type = self.prog.expr(arg_id).expr_type;
                if self.prog.ty(arg_type).is_sampler() {
                    let a1 = self.assemble_expression(
                        arg_id,
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    expr.push_str(&a1);
                    expr.push_str(K_TEXTURE_SUFFIX);
                    expr.push_str(", ");
                    let a2 = self.assemble_expression(
                        arg_id,
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    expr.push_str(&a2);
                    expr.push_str(K_SAMPLER_SUFFIX);
                } else if self.prog.ty(arg_type).is_unsized_array() {
                    if let ExprIr::VariableReference { var, .. } = self.prog.expr(arg_id).kind {
                        let mangled = self.prog.var(var).mangled_name.clone();
                        expr.push_str(&self.assemble_name(&mangled));
                    } else {
                        let a = self.assemble_expression(
                            arg_id,
                            OperatorPrecedence::Sequence,
                            AssembleMode::Auto,
                        );
                        expr.push_str("&(");
                        expr.push_str(&a);
                        expr.push(')');
                    }
                } else {
                    let a = self.assemble_expression(
                        arg_id,
                        OperatorPrecedence::Sequence,
                        AssembleMode::Auto,
                    );
                    expr.push_str(&a);
                }
            }
        }
        expr.push(')');

        let result = self.emit_call(call_type, parent_precedence, &expr, needs_writeback);

        if needs_writeback {
            for index in 0..args.len() {
                if !substitute_arg[index].is_empty() {
                    if let Some(ref lv) = writeback[index] {
                        self.write_line(&lv.store(&substitute_arg[index]));
                    }
                }
            }
        }

        result
    }

    // ========================================================================
    // Indexing, Literals, Prefix/Postfix, Swizzles, Ternary, Variables
    // ========================================================================

    fn assemble_index_expression(&mut self, base: ExprId, index: ExprId) -> String {
        let idx = self.assemble_expression(
            index,
            OperatorPrecedence::EXPRESSION,
            AssembleMode::UsedMultipleTimes,
        );
        let b = self.assemble_expression(base, OperatorPrecedence::Postfix, AssembleMode::Auto);
        format!("{}[{}]", b, idx)
    }

    fn assemble_literal(&self, type_id: TypeId, value: LiteralValue) -> String {
        let ty = self.prog.ty(type_id);
        match value {
            LiteralValue::Bool(b) => {
                if b {
                    "true".to_owned()
                } else {
                    "false".to_owned()
                }
            }
            LiteralValue::Float(f) => {
                let mut s = to_string_f32(f);
                if self.type_is_low_precision(type_id) {
                    s.push('h');
                }
                s
            }
            LiteralValue::Int(i) => match ty.builtin_tag {
                BuiltinTypeTag::UInt => format!("{}u", i & 0xffff_ffff),
                BuiltinTypeTag::UShort => format!("{}u", i & 0xffff),
                _ => i.to_string(),
            },
        }
    }

    fn assemble_increment_expr(&self, type_id: TypeId) -> String {
        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        let slots = self.prog.ty(type_id).slot_count;
        for i in 0..slots {
            if i > 0 {
                expr.push_str(", ");
            }
            expr.push('1');
        }
        expr.push(')');
        expr
    }

    fn assemble_prefix_expression(
        &mut self,
        op: OperatorKind,
        operand: ExprId,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        if op == OperatorKind::Plus {
            return self.assemble_expression(
                operand,
                OperatorPrecedence::Prefix,
                AssembleMode::Auto,
            );
        }

        if matches!(op, OperatorKind::PlusPlus | OperatorKind::MinusMinus) {
            let Some(lvalue) = self.make_lvalue(operand) else {
                return String::new();
            };
            let op_type = self.prog.expr(operand).expr_type;
            let new_val = format!(
                "{}{}{}",
                lvalue.load(),
                if op == OperatorKind::PlusPlus {
                    " + "
                } else {
                    " - "
                },
                self.assemble_increment_expr(op_type)
            );
            self.write_line(&lvalue.store(&new_val));
            return lvalue.load();
        }

        let op_ty = self.prog.ty(self.prog.expr(operand).expr_type);
        let needs_negation = op == OperatorKind::Minus && !op_ty.is_scalar() && !op_ty.is_vector();
        let need_parens = needs_negation || OperatorPrecedence::Prefix >= parent_precedence;

        let mut expr = String::new();
        if need_parens {
            expr.push('(');
        }
        if needs_negation {
            expr.push_str("-1.0 * ");
            expr.push_str(&self.assemble_expression(
                operand,
                OperatorPrecedence::Multiplicative,
                AssembleMode::Auto,
            ));
        } else {
            expr.push_str(op.tight_operator_name());
            expr.push_str(&self.assemble_expression(
                operand,
                OperatorPrecedence::Prefix,
                AssembleMode::Auto,
            ));
        }
        if need_parens {
            expr.push(')');
        }
        expr
    }

    fn assemble_postfix_expression(
        &mut self,
        op: OperatorKind,
        operand: ExprId,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let Some(lvalue) = self.make_lvalue(operand) else {
            return String::new();
        };

        let original_value = if parent_precedence != OperatorPrecedence::Statement {
            let loaded = lvalue.load();
            self.write_scratch_let(&loaded, false)
        } else {
            String::new()
        };

        let op_type = self.prog.expr(operand).expr_type;
        let new_value = format!(
            "{}{}{}",
            lvalue.load(),
            if op == OperatorKind::PlusPlus {
                " + "
            } else {
                " - "
            },
            self.assemble_increment_expr(op_type)
        );
        self.write_line(&lvalue.store(&new_value));
        original_value
    }

    fn assemble_swizzle(&mut self, base: ExprId, components: &[SwizzleComponent]) -> String {
        let b = self.assemble_expression(base, OperatorPrecedence::Postfix, AssembleMode::Auto);
        format!("{}.{}", b, SwizzleComponent::mask_string(components))
    }

    fn assemble_ternary_expression(
        &mut self,
        expr_type: TypeId,
        test: ExprId,
        if_true: ExprId,
        if_false: ExprId,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let ty = self.prog.ty(expr_type);
        if (ty.is_scalar() || ty.is_vector())
            && !self.prog.has_side_effects(test)
            && self.prog.is_trivial_expression(if_true)
            && self.prog.is_trivial_expression(if_false)
        {
            let is_vector = ty.is_vector();
            let cols = ty.columns;
            let need_parens = OperatorPrecedence::Ternary >= parent_precedence;
            let mut expr = String::new();
            if need_parens {
                expr.push('(');
            }
            expr.push_str("select(");
            expr.push_str(&self.assemble_expression(
                if_false,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            ));
            expr.push_str(", ");
            expr.push_str(&self.assemble_expression(
                if_true,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            ));
            expr.push_str(", ");
            if is_vector {
                expr.push_str(&format!("vec{}<bool>(", cols));
            }
            expr.push_str(&self.assemble_expression(
                test,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            ));
            if is_vector {
                expr.push(')');
            }
            expr.push(')');
            if need_parens {
                expr.push(')');
            }
            expr
        } else {
            let true_ty = self.prog.expr(if_true).expr_type;
            let expr = self.write_scratch_var(true_ty, "");

            let test_expr = self.assemble_expression(
                test,
                OperatorPrecedence::EXPRESSION,
                AssembleMode::Auto,
            );
            self.write("if ");
            self.write(&test_expr);
            self.write_line(" {");

            self.indentation += 1;
            let true_expr = self.assemble_expression(
                if_true,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            );
            self.write(&expr);
            self.write(" = ");
            self.write(&true_expr);
            self.write_line(";");
            self.indentation -= 1;

            self.write_line("} else {");

            self.indentation += 1;
            let false_expr = self.assemble_expression(
                if_false,
                OperatorPrecedence::Assignment,
                AssembleMode::Auto,
            );
            self.write(&expr);
            self.write(" = ");
            self.write(&false_expr);
            self.write_line(";");
            self.indentation -= 1;

            self.write_line("}");
            expr
        }
    }

    fn variable_prefix(&self, var_id: VarId) -> String {
        let v = self.prog.var(var_id);
        if v.storage == VariableStorage::Global {
            if (v.modifier_flags & modifier_flag::IN) != 0 {
                return "_stageIn.".to_owned();
            }
            if (v.modifier_flags & modifier_flag::OUT) != 0 {
                return "(*_stageOut).".to_owned();
            }
            if v.interface_block_type != INVALID_ID {
                if let Some(ib_name) = self.interface_block_name_map.get(&v.interface_block_type) {
                    return format!("{}.", ib_name);
                }
            }
            if self.is_in_global_uniforms(var_id) {
                return "_globalUniforms.".to_owned();
            }
        }
        String::new()
    }

    fn variable_reference_name_for_lvalue(&mut self, var_id: VarId) -> String {
        let v = self.prog.var(var_id).clone();
        if v.storage == VariableStorage::Parameter
            && ((v.modifier_flags & modifier_flag::OUT) != 0
                || self.prog.ty(v.type_id).is_unsized_array())
        {
            let name = self.assemble_name(&v.mangled_name);
            return format!("(*{})", name);
        }

        if self.is_in_global_uniforms(var_id) {
            if let Some(synth_struct_id) = self.synthetic_global_uniforms_struct {
                let field_idx = self
                    .prog
                    .ty(synth_struct_id)
                    .fields
                    .iter()
                    .position(|f| f.name == v.name);
                if let Some(idx) = field_idx {
                    if let Some(info) = self.field_polyfill_map.get_mut(&(synth_struct_id, idx)) {
                        info.was_accessed = true;
                        return info.replacement_name.clone();
                    }
                }
            }
        }

        let prefix = self.variable_prefix(var_id);
        let name = self.assemble_name(&v.mangled_name);
        format!("{}{}", prefix, name)
    }

    fn assemble_variable_reference(&mut self, pos: Position, var_id: VarId) -> String {
        let v = self.prog.var(var_id).clone();
        if is_subgroup_builtin(v.layout.builtin) && !self.caps.subgroup_support {
            self.error(pos, format!("'{}' not supported", v.name));
            return String::new();
        }

        let conversion = needs_builtin_type_conversion(&v);
        let mut expr = String::new();
        if let Some(conv) = conversion {
            expr.push_str(conv);
            expr.push('(');
        }
        expr.push_str(&self.variable_reference_name_for_lvalue(var_id));
        if conversion.is_some() {
            expr.push(')');
        }
        expr
    }

    // ========================================================================
    // Constructors & Equality Expressions
    // ========================================================================

    fn assemble_any_constructor(&mut self, type_id: TypeId, args: &[ExprId]) -> String {
        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        for (i, &arg_id) in args.iter().enumerate() {
            if i > 0 {
                expr.push_str(", ");
            }
            expr.push_str(&self.assemble_expression(
                arg_id,
                OperatorPrecedence::Sequence,
                AssembleMode::Auto,
            ));
        }
        expr.push(')');
        expr
    }

    fn assemble_constructor_compound(
        &mut self,
        pos: Position,
        type_id: TypeId,
        args: &[ExprId],
    ) -> String {
        let ty = self.prog.ty(type_id);
        if ty.is_vector() {
            self.assemble_constructor_compound_vector(type_id, args)
        } else if ty.is_matrix() {
            self.assemble_constructor_compound_matrix(type_id, args)
        } else {
            self.error(pos, "unsupported compound constructor".to_owned());
            String::new()
        }
    }

    fn assemble_constructor_compound_vector(&mut self, type_id: TypeId, args: &[ExprId]) -> String {
        if self.prog.ty(type_id).columns == 4 && args.len() == 1 {
            let arg_ty = self.prog.expr(args[0]).expr_type;
            if self.prog.ty(arg_ty).is_matrix() {
                let matrix = self.assemble_expression(
                    args[0],
                    OperatorPrecedence::Postfix,
                    AssembleMode::UsedMultipleTimes,
                );
                let wt = self.to_wgsl_type(type_id, None, false);
                return format!("{}({}[0], {}[1])", wt, matrix, matrix);
            }
        }
        self.assemble_any_constructor(type_id, args)
    }

    fn assemble_constructor_compound_matrix(&mut self, type_id: TypeId, args: &[ExprId]) -> String {
        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        let mut wrote_any = false;
        for &arg_id in args {
            let arg_ty = self.prog.ty(self.prog.expr(arg_id).expr_type);
            if arg_ty.is_scalar() {
                if wrote_any {
                    expr.push_str(", ");
                }
                wrote_any = true;
                expr.push_str(&self.assemble_expression(
                    arg_id,
                    OperatorPrecedence::Sequence,
                    AssembleMode::Auto,
                ));
            } else {
                let num_slots = arg_ty.slot_count;
                let inner = self.assemble_expression(
                    arg_id,
                    OperatorPrecedence::Sequence,
                    AssembleMode::UsedMultipleTimes,
                );
                for slot in 0..num_slots {
                    if wrote_any {
                        expr.push_str(", ");
                    }
                    wrote_any = true;
                    expr.push_str(&format!("{}[{}]", inner, slot));
                }
            }
        }
        expr.push(')');
        expr
    }

    fn assemble_constructor_diagonal_matrix(&mut self, type_id: TypeId, arg: ExprId) -> String {
        let inner = self.assemble_expression(
            arg,
            OperatorPrecedence::Assignment,
            AssembleMode::UsedMultipleTimes,
        );
        let cols = self.prog.ty(type_id).columns;
        let rows = self.prog.ty(type_id).rows;
        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        let mut wrote_any = false;
        for col in 0..cols {
            for row in 0..rows {
                if wrote_any {
                    expr.push_str(", ");
                }
                wrote_any = true;
                if col == row {
                    expr.push_str(&inner);
                } else {
                    expr.push_str("0.0");
                }
            }
        }
        expr.push(')');
        expr
    }

    fn assemble_constructor_matrix_resize(&mut self, type_id: TypeId, arg: ExprId) -> String {
        let source = self.assemble_expression(
            arg,
            OperatorPrecedence::Sequence,
            AssembleMode::UsedMultipleTimes,
        );
        let ty = self.prog.ty(type_id);
        let cols = ty.columns;
        let rows = ty.rows;
        let src_ty = self.prog.ty(self.prog.expr(arg).expr_type);
        let src_cols = src_ty.columns;
        let src_rows = src_ty.rows;

        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        let mut wrote_any = false;
        for c in 0..cols {
            for r in 0..rows {
                if wrote_any {
                    expr.push_str(", ");
                }
                wrote_any = true;
                if c < src_cols && r < src_rows {
                    expr.push_str(&format!("{}[{}][{}]", source, c, r));
                } else if r == c {
                    expr.push_str("1.0");
                } else {
                    expr.push_str("0.0");
                }
            }
        }
        expr.push(')');
        expr
    }

    fn assemble_constructor_array_cast(
        &mut self,
        type_id: TypeId,
        arg: ExprId,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let ctor_comp = self.component_type_id(type_id);
        let arg_comp = self.component_type_id(self.prog.expr(arg).expr_type);
        let elem_type = self.to_wgsl_type(ctor_comp, None, false);
        let arg_elem_type = self.to_wgsl_type(arg_comp, None, false);

        if elem_type == arg_elem_type {
            return self.assemble_expression(arg, parent_precedence, AssembleMode::Auto);
        }

        let mut expr = format!("{}(", self.to_wgsl_type(type_id, None, false));
        let array_arg = self.assemble_expression(
            arg,
            OperatorPrecedence::Postfix,
            AssembleMode::UsedMultipleTimes,
        );
        let array_len = self.prog.ty(type_id).columns;
        for i in 0..array_len {
            if i > 0 {
                expr.push_str(", ");
            }
            expr.push_str(&format!("{}({}[{}])", elem_type, array_arg, i));
        }
        expr.push(')');
        expr
    }

    fn assemble_equality_expression(
        &mut self,
        left_type: TypeId,
        left_name: &str,
        right_type: TypeId,
        right_name: &str,
        op: OperatorKind,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let is_equal = op == OperatorKind::EqEq;
        let combiner = if is_equal { " && " } else { " || " };
        let lt = self.prog.ty(left_type).clone();

        if lt.is_matrix() {
            let vec_type = lt.column_type;
            let mut expr = String::new();
            let mut sep = "(";
            for index in 0..lt.columns {
                expr.push_str(sep);
                let l = format!("{}[{}]", left_name, index);
                let r = format!("{}[{}]", right_name, index);
                expr.push_str(&self.assemble_equality_expression(
                    vec_type,
                    &l,
                    vec_type,
                    &r,
                    op,
                    OperatorPrecedence::Parentheses,
                ));
                sep = combiner;
            }
            expr.push(')');
            return expr;
        }

        if lt.is_array() {
            let indexed_type = self.component_type_id(left_type);
            let mut expr = String::new();
            let mut sep = "(";
            for index in 0..lt.columns {
                expr.push_str(sep);
                let l = format!("{}[{}]", left_name, index);
                let r = format!("{}[{}]", right_name, index);
                expr.push_str(&self.assemble_equality_expression(
                    indexed_type,
                    &l,
                    indexed_type,
                    &r,
                    op,
                    OperatorPrecedence::Parentheses,
                ));
                sep = combiner;
            }
            expr.push(')');
            return expr;
        }

        if lt.is_struct() {
            let mut expr = String::new();
            let mut sep = "(";
            for field in &lt.fields {
                expr.push_str(sep);
                let fname = self.assemble_name(&field.name);
                let l = format!("{}.{}", left_name, fname);
                let r = format!("{}.{}", right_name, fname);
                expr.push_str(&self.assemble_equality_expression(
                    field.type_id,
                    &l,
                    field.type_id,
                    &r,
                    op,
                    OperatorPrecedence::Parentheses,
                ));
                sep = combiner;
            }
            expr.push(')');
            return expr;
        }

        if lt.is_vector() {
            let _ = right_type;
            return format!(
                "{}{}{}{})",
                if is_equal { "all(" } else { "any(" },
                left_name,
                operator_name(op),
                right_name
            );
        }

        let mut expr = String::new();
        if parent_precedence < OperatorPrecedence::Sequence {
            expr.push('(');
        }
        expr.push_str(left_name);
        expr.push_str(operator_name(op));
        expr.push_str(right_name);
        if parent_precedence < OperatorPrecedence::Sequence {
            expr.push(')');
        }
        expr
    }

    fn assemble_equality_expr_nodes(
        &mut self,
        left: ExprId,
        right: ExprId,
        op: OperatorKind,
        parent_precedence: OperatorPrecedence,
    ) -> String {
        let left_type = self.prog.expr(left).expr_type;
        let right_type = self.prog.expr(right).expr_type;
        let lt = self.prog.ty(left_type);
        let mode = if !lt.is_scalar() && !lt.is_vector() {
            AssembleMode::UsedMultipleTimes
        } else {
            AssembleMode::Auto
        };
        let left_name = self.assemble_expression(left, OperatorPrecedence::Parentheses, mode);
        let right_name = self.assemble_expression(right, OperatorPrecedence::Parentheses, mode);
        self.assemble_equality_expression(
            left_type,
            &left_name,
            right_type,
            &right_name,
            op,
            parent_precedence,
        )
    }
}
