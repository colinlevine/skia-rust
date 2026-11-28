//! SkSL variable, var-declaration, interface-block, extension, modifiers-declaration, and
//! `sk_Caps` setting validation and formatting rules.

use crate::layout::{Layout, LayoutFlag};
use crate::modifier_flags::{ModifierFlag, ModifierFlags};
use crate::type_rules::{NumberKind, ProgramKind, TypeKind};

/// Mirror of `SkSL::VariableStorage`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableStorage {
    Global = 0,
    InterfaceBlock = 1,
    Local = 2,
    Parameter = 3,
}

impl VariableStorage {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Global),
            1 => Some(Self::InterfaceBlock),
            2 => Some(Self::Local),
            3 => Some(Self::Parameter),
            _ => None,
        }
    }
}

/// Mirror of `SkSL::VariableRefKind`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariableRefKind {
    Read = 0,
    Write = 1,
    ReadWrite = 2,
    Pointer = 3,
}

impl VariableRefKind {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Read),
            1 => Some(Self::Write),
            2 => Some(Self::ReadWrite),
            3 => Some(Self::Pointer),
            _ => None,
        }
    }
}

/// Which source position a variable-convert error should be reported at.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarErrorPos {
    VarPos = 0,
    ModifiersPos = 1,
    ValuePos = 2,
    UniformErrorPos = 3,
    FieldPos = 4,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarError {
    pub pos_kind: VarErrorPos,
    pub field_index: usize,
    pub message: String,
}

/// Mangling action for `Variable::Convert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VarMangleAction {
    None,
    /// Name starts with `$`; mangled to `"sk_Priv" + name[1..]`.
    Direct(String),
    /// Name matches an intrinsic; caller should invoke `Mangler::uniqueName`.
    MangleIntrinsic,
}

/// Result of `Variable::Convert` validation and normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariableConvertResult {
    pub normalized_flags: ModifierFlags,
    pub mangle_action: VarMangleAction,
    pub errors: Vec<VarError>,
}

/// Validates and normalizes a `Variable::Convert` call (`SkSLVariable.cpp`).
pub fn validate_variable_convert(
    program_kind: ProgramKind,
    layout: &Layout,
    mut flags: ModifierFlags,
    type_is_unsized_array: bool,
    name: &str,
    name_is_intrinsic: bool,
    storage: VariableStorage,
) -> VariableConvertResult {
    let mut errors = Vec::new();

    if layout.location == 0
        && layout.index == 0
        && flags.contains(ModifierFlag::OUT)
        && program_kind.is_fragment()
        && name != "sk_FragColor"
    {
        errors.push(VarError {
            pos_kind: VarErrorPos::ModifiersPos,
            field_index: 0,
            message: "out location=0, index=0 is reserved for sk_FragColor".to_string(),
        });
    }

    if type_is_unsized_array
        && storage != VariableStorage::InterfaceBlock
        && storage != VariableStorage::Parameter
    {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "unsized arrays are not permitted here".to_string(),
        });
    }

    if program_kind.is_compute() && layout.builtin == -1 && storage == VariableStorage::Global {
        if flags.contains(ModifierFlag::IN) {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "pipeline inputs not permitted in compute shaders".to_string(),
            });
        } else if flags.contains(ModifierFlag::OUT) {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "pipeline outputs not permitted in compute shaders".to_string(),
            });
        }
    }

    if storage == VariableStorage::Parameter
        && (flags.bits() & (ModifierFlag::OUT | ModifierFlag::IN)) == ModifierFlag::IN
    {
        flags = ModifierFlags::new(flags.bits() & !(ModifierFlag::OUT | ModifierFlag::IN));
    }

    let mangle_action = if let Some(rest) = name.strip_prefix('$') {
        VarMangleAction::Direct(format!("sk_Priv{rest}"))
    } else if name_is_intrinsic {
        VarMangleAction::MangleIntrinsic
    } else {
        VarMangleAction::None
    };

    VariableConvertResult {
        normalized_flags: flags,
        mangle_action,
        errors,
    }
}

/// Decides whether `Variable::Make` should allocate an `ExtendedVariable`.
pub fn variable_needs_extended(
    component_is_interface_block: bool,
    has_mangled_name: bool,
    layout: &Layout,
) -> bool {
    component_is_interface_block || has_mangled_name || *layout != Layout::default()
}

/// Checks if a type is allowed as a uniform in a Runtime Effect (`check_valid_uniform_type`).
pub fn is_valid_runtime_effect_uniform_type(
    is_effect_child: bool,
    component_number_kind: NumberKind,
    component_bit_width: i32,
    is_scalar: bool,
    is_vector: bool,
    is_matrix: bool,
    rows: i32,
    columns: i32,
) -> bool {
    if is_effect_child {
        return true;
    }
    if component_number_kind == NumberKind::Signed
        && component_bit_width == 32
        && (is_scalar || is_vector)
    {
        return true;
    }
    if component_number_kind == NumberKind::Float
        && (is_scalar || is_vector || (is_matrix && rows == columns))
    {
        return true;
    }
    false
}

/// Input descriptor for `VarDeclaration::ErrorCheck`.
#[derive(Debug, Clone)]
pub struct VarDeclErrorCheckInput<'a> {
    pub program_kind: ProgramKind,
    pub is_builtin_code: bool,
    pub layout: Layout,
    pub modifier_flags: ModifierFlags,
    pub storage: VariableStorage,
    pub type_is_unsized_array: bool,
    pub base_type_kind: TypeKind,
    pub base_display_name: &'a str,
    pub base_is_scalar: bool,
    pub base_is_vector: bool,
    pub base_is_matrix: bool,
    pub base_is_struct: bool,
    pub base_is_interface_block: bool,
    pub base_is_opaque: bool,
    pub base_is_atomic: bool,
    pub base_is_or_contains_atomic: bool,
    pub base_is_effect_child: bool,
    pub base_is_storage_texture: bool,
    pub base_is_read_only_texture: bool,
    pub base_columns: i32,
    pub base_rows: i32,
    pub base_component_is_opaque: bool,
    pub base_component_is_atomic: bool,
    pub base_component_number_kind: NumberKind,
    pub base_component_bit_width: i32,
    pub base_allowed_in_uniform: bool,
    pub base_uniform_error_pos_valid: bool,
    pub ib_field_is_unsized_array: &'a [bool],
}

/// Runs all checks of `VarDeclaration::ErrorCheck` (`SkSLVarDeclarations.cpp`).
pub fn var_declaration_error_check(input: &VarDeclErrorCheckInput<'_>) -> Vec<VarError> {
    let mut errors = Vec::new();
    let flags = input.modifier_flags;
    let layout = input.layout;

    if input.base_component_is_opaque
        && !input.base_component_is_atomic
        && input.storage != VariableStorage::Global
    {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: format!(
                "variables of type '{}' must be global",
                input.base_display_name
            ),
        });
    }
    if flags.contains(ModifierFlag::IN) && input.base_is_matrix {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'in' variables may not have matrix type".to_string(),
        });
    }
    if flags.contains(ModifierFlag::IN) && input.type_is_unsized_array {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'in' variables may not have unsized array type".to_string(),
        });
    }
    if flags.contains(ModifierFlag::OUT) && input.type_is_unsized_array {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'out' variables may not have unsized array type".to_string(),
        });
    }
    if flags.contains(ModifierFlag::IN) && flags.is_uniform() {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'in uniform' variables not permitted".to_string(),
        });
    }
    if flags.is_read_only() && flags.is_write_only() {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'readonly' and 'writeonly' qualifiers cannot be combined".to_string(),
        });
    }
    if flags.is_uniform() && flags.is_buffer() {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "'uniform buffer' variables not permitted".to_string(),
        });
    }
    if flags.is_workgroup() && flags.contains(ModifierFlag::IN | ModifierFlag::OUT) {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "in / out variables may not be declared workgroup".to_string(),
        });
    }
    if flags.is_uniform() {
        if input.program_kind.is_runtime_effect() {
            let ok = is_valid_runtime_effect_uniform_type(
                input.base_is_effect_child,
                input.base_component_number_kind,
                input.base_component_bit_width,
                input.base_is_scalar,
                input.base_is_vector,
                input.base_is_matrix,
                input.base_rows,
                input.base_columns,
            );
            if !ok {
                errors.push(VarError {
                    pos_kind: VarErrorPos::VarPos,
                    field_index: 0,
                    message: format!(
                        "variables of type '{}' may not be uniform",
                        input.base_display_name
                    ),
                });
            }
        } else if !input.base_allowed_in_uniform {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: format!(
                    "variables of type '{}' may not be uniform",
                    input.base_display_name
                ),
            });
            if input.base_uniform_error_pos_valid {
                errors.push(VarError {
                    pos_kind: VarErrorPos::UniformErrorPos,
                    field_index: 0,
                    message: "caused by:".to_string(),
                });
            }
        }
    }
    if input.base_is_effect_child && !flags.is_uniform() {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: format!(
                "variables of type '{}' must be uniform",
                input.base_display_name
            ),
        });
    }
    if input.base_is_effect_child && input.program_kind == ProgramKind::MeshVertex {
        errors.push(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: "effects are not permitted in mesh vertex shaders".to_string(),
        });
    }
    if input.base_is_or_contains_atomic {
        let is_block_member = input.storage == VariableStorage::InterfaceBlock;
        let is_writable_storage_buffer = flags.is_buffer() && !flags.is_read_only();
        let allowed_non_workgroup = if input.base_is_interface_block {
            is_writable_storage_buffer
        } else {
            is_block_member
        };
        if !flags.is_workgroup() && !allowed_non_workgroup {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "atomics are only permitted in workgroup variables and writable storage blocks".to_string(),
            });
        }
    }
    if (layout.flags & LayoutFlag::COLOR) != 0 {
        if !input.program_kind.is_runtime_effect() {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "'layout(color)' is only permitted in runtime effects".to_string(),
            });
        }
        if !flags.is_uniform() {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "'layout(color)' is only permitted on 'uniform' variables".to_string(),
            });
        }
        let valid_color_xform = input.base_is_vector
            && input.base_component_number_kind == NumberKind::Float
            && (input.base_columns == 3 || input.base_columns == 4);
        if !valid_color_xform {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: format!(
                    "'layout(color)' is not permitted on variables of type '{}'",
                    input.base_display_name
                ),
            });
        }
    }

    let mut permitted =
        ModifierFlag::CONST | ModifierFlag::HIGHP | ModifierFlag::MEDIUMP | ModifierFlag::LOWP;
    if input.storage == VariableStorage::Global {
        permitted |= ModifierFlag::UNIFORM;
        if !input.program_kind.is_runtime_effect() {
            if input.base_is_interface_block {
                permitted |= ModifierFlag::BUFFER;
                if flags.is_buffer() {
                    permitted |= ModifierFlag::READ_ONLY | ModifierFlag::WRITE_ONLY;
                }

                let field_count = input.ib_field_is_unsized_array.len();
                let illegal_range_end = if flags.is_buffer() {
                    field_count.saturating_sub(1)
                } else {
                    field_count
                };
                for i in 0..illegal_range_end {
                    if input.ib_field_is_unsized_array[i] {
                        errors.push(VarError {
                            pos_kind: VarErrorPos::FieldPos,
                            field_index: i,
                            message: "unsized array must be the last member of a storage block"
                                .to_string(),
                        });
                    }
                }
            }

            if !input.base_is_opaque {
                permitted |= ModifierFlag::IN | ModifierFlag::OUT;
            }
            if input.program_kind.is_fragment()
                && input.base_is_struct
                && !input.base_is_interface_block
            {
                permitted |= ModifierFlag::PIXEL_LOCAL;
            }
            if input.program_kind.is_compute() {
                if !input.base_is_opaque || input.base_is_atomic {
                    permitted |= ModifierFlag::WORKGROUP;
                }
            } else {
                permitted |= ModifierFlag::FLAT | ModifierFlag::NO_PERSPECTIVE;
            }
        }
    }

    let mut permitted_layout_flags = LayoutFlag::ALL;
    if input.base_is_storage_texture {
        if (layout.flags & LayoutFlag::ALL_PIXEL_FORMATS) == 0 {
            errors.push(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "storage textures must declare a pixel format".to_string(),
            });
        }
    } else if input.base_is_read_only_texture {
        // Readonly textures may optionally specify a pixel format.
    } else {
        permitted_layout_flags &= !LayoutFlag::ALL_PIXEL_FORMATS;
    }

    match input.base_type_kind {
        TypeKind::Sampler => {}
        TypeKind::Texture => {
            permitted_layout_flags &= !LayoutFlag::SAMPLER;
        }
        TypeKind::SeparateSampler => {
            permitted_layout_flags &= !LayoutFlag::TEXTURE;
        }
        _ => {
            permitted_layout_flags &= !(LayoutFlag::TEXTURE | LayoutFlag::SAMPLER);
        }
    }

    let permit_binding_and_set = matches!(
        input.base_type_kind,
        TypeKind::Sampler | TypeKind::SeparateSampler | TypeKind::Texture
    ) || input.base_is_interface_block;
    if input.storage != VariableStorage::Global || (flags.is_uniform() && !permit_binding_and_set) {
        permitted_layout_flags &= !LayoutFlag::BINDING;
        permitted_layout_flags &= !LayoutFlag::SET;
        permitted_layout_flags &= !LayoutFlag::ALL_BACKENDS;
    }
    if input.program_kind.is_runtime_effect() {
        permitted_layout_flags &= LayoutFlag::COLOR;
    }

    if (layout.flags & (LayoutFlag::SET | LayoutFlag::BINDING)) != 0
        || flags.contains(ModifierFlag::IN | ModifierFlag::OUT)
    {
        permitted_layout_flags &= !LayoutFlag::PUSH_CONSTANT;
    }
    if !input.is_builtin_code {
        permitted_layout_flags &= !LayoutFlag::BUILTIN;
    }

    let (_, mod_errs) = flags.check_permitted_flags(ModifierFlags::new(permitted));
    for msg in mod_errs {
        errors.push(VarError {
            pos_kind: VarErrorPos::ModifiersPos,
            field_index: 0,
            message: msg,
        });
    }

    let (_, layout_errs) = layout.check_permitted_layout(permitted_layout_flags);
    for msg in layout_errs {
        errors.push(VarError {
            pos_kind: VarErrorPos::ModifiersPos,
            field_index: 0,
            message: msg,
        });
    }

    errors
}

/// Checks pre-coercion initializer rules in `VarDeclaration::ErrorCheckAndCoerce`.
pub fn check_var_decl_pre_coerce_initializer(
    has_value: bool,
    type_is_opaque: bool,
    type_is_or_contains_atomic: bool,
    type_is_or_contains_array: bool,
    type_display_name: &str,
    modifier_flags: ModifierFlags,
    storage: VariableStorage,
    strict_es2: bool,
) -> Option<VarError> {
    if !has_value {
        return None;
    }
    if type_is_opaque || type_is_or_contains_atomic {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: format!(
                "opaque type '{type_display_name}' cannot use initializer expressions"
            ),
        });
    }
    if modifier_flags.contains(ModifierFlag::IN) {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: "'in' variables cannot use initializer expressions".to_string(),
        });
    }
    if modifier_flags.is_uniform() {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: "'uniform' variables cannot use initializer expressions".to_string(),
        });
    }
    if storage == VariableStorage::InterfaceBlock {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: "initializers are not permitted on interface block fields".to_string(),
        });
    }
    if strict_es2 && type_is_or_contains_array {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: "initializers are not permitted on arrays (or structs containing arrays)"
                .to_string(),
        });
    }
    None
}

/// Checks post-coercion rules in `VarDeclaration::ErrorCheckAndCoerce`.
pub fn check_var_decl_post_coerce(
    has_value: bool,
    value_is_constant: bool,
    type_is_opaque: bool,
    type_display_name: &str,
    modifier_flags: ModifierFlags,
    storage: VariableStorage,
) -> Option<VarError> {
    if modifier_flags.is_const() {
        if !has_value {
            return Some(VarError {
                pos_kind: VarErrorPos::VarPos,
                field_index: 0,
                message: "'const' variables must be initialized".to_string(),
            });
        }
        if !value_is_constant {
            return Some(VarError {
                pos_kind: VarErrorPos::ValuePos,
                field_index: 0,
                message: "'const' variable initializer must be a constant expression".to_string(),
            });
        }
    }
    if storage == VariableStorage::InterfaceBlock && type_is_opaque {
        return Some(VarError {
            pos_kind: VarErrorPos::VarPos,
            field_index: 0,
            message: format!(
                "opaque type '{type_display_name}' is not permitted in an interface block"
            ),
        });
    }
    if storage == VariableStorage::Global && has_value && !value_is_constant {
        return Some(VarError {
            pos_kind: VarErrorPos::ValuePos,
            field_index: 0,
            message: "global variable initializer must be a constant expression".to_string(),
        });
    }
    None
}

/// Checks global/interface-block name conflicts and `sk_RTAdjust` type rule in
/// `VarDeclaration::Convert`.
pub fn check_var_decl_global_name(
    storage: VariableStorage,
    already_defined: bool,
    name: &str,
    type_is_float4: bool,
) -> Option<String> {
    if storage == VariableStorage::Global || storage == VariableStorage::InterfaceBlock {
        if already_defined {
            return Some(format!("symbol '{name}' was already defined"));
        }
        if name == "sk_RTAdjust" && !type_is_float4 {
            return Some("sk_RTAdjust must have type 'float4'".to_string());
        }
    }
    None
}

/// Formats `VarDeclaration::description()` byte-for-byte.
pub fn format_var_declaration_description(
    layout: &Layout,
    modifier_flags: ModifierFlags,
    base_type_desc: &str,
    var_name: &str,
    array_size: i32,
    value_desc: Option<&str>,
) -> String {
    let mut result = format!(
        "{}{}{} {}",
        layout.padded_description(),
        modifier_flags.padded_description(),
        base_type_desc,
        var_name
    );
    if array_size > 0 {
        result.push('[');
        result.push_str(&array_size.to_string());
        result.push(']');
    }
    if let Some(val) = value_desc {
        result.push_str(" = ");
        result.push_str(val);
    }
    result.push(';');
    result
}

/// Validates `InterfaceBlock::Convert` program-kind & `sk_RTAdjust` rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterfaceBlockError {
    NotAllowedInProgram(&'static str),
    BadRTAdjustType(&'static str),
}

pub fn validate_interface_block_convert(
    program_kind: ProgramKind,
    has_rt_adjust: bool,
    rt_adjust_is_float4: bool,
) -> Result<(), InterfaceBlockError> {
    if !program_kind.is_fragment() && !program_kind.is_vertex() && !program_kind.is_compute() {
        return Err(InterfaceBlockError::NotAllowedInProgram(
            "interface blocks are not allowed in this kind of program",
        ));
    }
    if has_rt_adjust && !rt_adjust_is_float4 {
        return Err(InterfaceBlockError::BadRTAdjustType(
            "sk_RTAdjust must have type 'float4'",
        ));
    }
    Ok(())
}

/// Formats `InterfaceBlock::description()` byte-for-byte.
pub fn format_interface_block_description(
    layout: &Layout,
    modifier_flags: ModifierFlags,
    type_name: &str,
    field_descs: &[&str],
    instance_name: &str,
    array_size: i32,
) -> String {
    let mut result = format!(
        "{}{} {} {{\n",
        layout.description(),
        modifier_flags.description(),
        type_name
    );
    for fd in field_descs {
        result.push_str(fd);
        result.push('\n');
    }
    result.push('}');
    if !instance_name.is_empty() {
        result.push(' ');
        result.push_str(instance_name);
        if array_size > 0 {
            result.push('[');
            result.push_str(&array_size.to_string());
            result.push(']');
        }
    }
    result.push(';');
    result
}

/// Action for `Extension::Convert`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtensionAction {
    Make,
    NoOp,
    Error(&'static str),
}

/// Validates `Extension::Convert` (`SkSLExtension.cpp`).
pub fn validate_extension(program_kind: ProgramKind, behavior_text: &str) -> ExtensionAction {
    if program_kind.is_runtime_effect() {
        return ExtensionAction::Error("unsupported directive '#extension'");
    }
    if behavior_text == "disable" {
        return ExtensionAction::NoOp;
    }
    if behavior_text != "require" && behavior_text != "enable" && behavior_text != "warn" {
        return ExtensionAction::Error("expected 'require', 'enable', 'warn', or 'disable'");
    }
    ExtensionAction::Make
}

/// Validates `ModifiersDeclaration::Convert` (`SkSLModifiersDeclaration.cpp`).
pub fn validate_modifiers_declaration(
    program_kind: ProgramKind,
    layout: &Layout,
    flags: ModifierFlags,
) -> Result<(), &'static str> {
    if !program_kind.is_fragment() && !program_kind.is_vertex() && !program_kind.is_compute() {
        return Err("layout qualifiers are not allowed in this kind of program");
    }
    if layout.local_size_x >= 0 || layout.local_size_y >= 0 || layout.local_size_z >= 0 {
        if layout.local_size_x == 0 || layout.local_size_y == 0 || layout.local_size_z == 0 {
            return Err("local size qualifiers cannot be zero");
        }
        if !program_kind.is_compute() {
            return Err("local size layout qualifiers are only allowed in a compute program");
        }
        if flags.bits() != ModifierFlag::IN {
            return Err("local size layout qualifiers must be defined using an 'in' declaration");
        }
    }
    Ok(())
}

/// Known `sk_Caps.*` setting identifiers (`SkSLSetting.cpp`).
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    MustDoOpBetweenFloorAndAbs = 0,
    MustGuardDivisionEvenAfterExplicitZeroCheck = 1,
    Atan2ImplementedAsAtanYOverX = 2,
    FloatIs32Bits = 3,
    IntegerSupport = 4,
    BuiltinDeterminantSupport = 5,
    RewriteMatrixVectorMultiply = 6,
    PerlinNoiseRoundingFix = 7,
}

impl SettingKind {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::MustDoOpBetweenFloorAndAbs),
            1 => Some(Self::MustGuardDivisionEvenAfterExplicitZeroCheck),
            2 => Some(Self::Atan2ImplementedAsAtanYOverX),
            3 => Some(Self::FloatIs32Bits),
            4 => Some(Self::IntegerSupport),
            5 => Some(Self::BuiltinDeterminantSupport),
            6 => Some(Self::RewriteMatrixVectorMultiply),
            7 => Some(Self::PerlinNoiseRoundingFix),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::MustDoOpBetweenFloorAndAbs => "mustDoOpBetweenFloorAndAbs",
            Self::MustGuardDivisionEvenAfterExplicitZeroCheck => {
                "mustGuardDivisionEvenAfterExplicitZeroCheck"
            }
            Self::Atan2ImplementedAsAtanYOverX => "atan2ImplementedAsAtanYOverX",
            Self::FloatIs32Bits => "floatIs32Bits",
            Self::IntegerSupport => "integerSupport",
            Self::BuiltinDeterminantSupport => "builtinDeterminantSupport",
            Self::RewriteMatrixVectorMultiply => "rewriteMatrixVectorMultiply",
            Self::PerlinNoiseRoundingFix => "PerlinNoiseRoundingFix",
        }
    }
}

/// Validates and looks up a `sk_Caps.<name>` capability (`Setting::Convert`).
pub fn lookup_setting(program_kind: ProgramKind, name: &str) -> Result<SettingKind, String> {
    if !program_kind.allows_private_identifiers() {
        return Err("name 'sk_Caps' is reserved".to_string());
    }
    match name {
        "mustDoOpBetweenFloorAndAbs" => Ok(SettingKind::MustDoOpBetweenFloorAndAbs),
        "mustGuardDivisionEvenAfterExplicitZeroCheck" => {
            Ok(SettingKind::MustGuardDivisionEvenAfterExplicitZeroCheck)
        }
        "atan2ImplementedAsAtanYOverX" => Ok(SettingKind::Atan2ImplementedAsAtanYOverX),
        "floatIs32Bits" => Ok(SettingKind::FloatIs32Bits),
        "integerSupport" => Ok(SettingKind::IntegerSupport),
        "builtinDeterminantSupport" => Ok(SettingKind::BuiltinDeterminantSupport),
        "rewriteMatrixVectorMultiply" => Ok(SettingKind::RewriteMatrixVectorMultiply),
        "PerlinNoiseRoundingFix" => Ok(SettingKind::PerlinNoiseRoundingFix),
        _ => Err(format!("unknown capability flag '{name}'")),
    }
}
