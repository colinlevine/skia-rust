//! SkSL `Type`, `CoercionCost`, `Field`, `TypeReference`, and `ProgramKind` rules
//! (`SkSLType.cpp`, `SkSLTypeReference.cpp`, `SkSLStructDefinition.cpp`).

use std::cmp::Ordering;
use crate::{FxBuildHasher, FxHashSet};

use crate::layout::{Layout, LayoutFlag};
use crate::modifier_flags::{ModifierFlag, ModifierFlags};

/// Represents unspecified array dimensions (`Type::kUnsizedArray`).
pub const UNSIZED_ARRAY: i32 = -1;

/// Maximum struct nesting depth (`kMaxStructDepth` in `SkSLType.cpp`).
pub const MAX_STRUCT_DEPTH: i32 = 8;

/// Hard upper limit on variable slots (`kVariableSlotLimit` in `SkSLDefines.h`).
pub const VARIABLE_SLOT_LIMIT: usize = 100_000;

/// Maximum positive value representable by IEEE 754 binary16 (`SkHalfToFloat(SK_HalfMax)`).
pub const HALF_MAX_F64: f64 = 65504.0;

/// Mirror of `SkSL::Type::TypeKind`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeKind {
    Array = 0,
    Atomic = 1,
    Generic = 2,
    Literal = 3,
    Matrix = 4,
    Other = 5,
    Sampler = 6,
    SeparateSampler = 7,
    Scalar = 8,
    Struct = 9,
    Texture = 10,
    Vector = 11,
    Void = 12,
    ColorFilter = 13,
    Shader = 14,
    Blender = 15,
}

impl TypeKind {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Array),
            1 => Some(Self::Atomic),
            2 => Some(Self::Generic),
            3 => Some(Self::Literal),
            4 => Some(Self::Matrix),
            5 => Some(Self::Other),
            6 => Some(Self::Sampler),
            7 => Some(Self::SeparateSampler),
            8 => Some(Self::Scalar),
            9 => Some(Self::Struct),
            10 => Some(Self::Texture),
            11 => Some(Self::Vector),
            12 => Some(Self::Void),
            13 => Some(Self::ColorFilter),
            14 => Some(Self::Shader),
            15 => Some(Self::Blender),
            _ => None,
        }
    }

    pub const fn is_opaque(self) -> bool {
        matches!(
            self,
            Self::Atomic
                | Self::Blender
                | Self::ColorFilter
                | Self::Sampler
                | Self::SeparateSampler
                | Self::Shader
                | Self::Texture
        )
    }

    pub const fn is_effect_child(self) -> bool {
        matches!(self, Self::ColorFilter | Self::Shader | Self::Blender)
    }
}

/// Mirror of `SkSL::Type::NumberKind`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    Float = 0,
    Signed = 1,
    Unsigned = 2,
    Boolean = 3,
    Nonnumeric = 4,
}

impl NumberKind {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Float),
            1 => Some(Self::Signed),
            2 => Some(Self::Unsigned),
            3 => Some(Self::Boolean),
            4 => Some(Self::Nonnumeric),
            _ => None,
        }
    }

    pub const fn is_number(self) -> bool {
        matches!(self, Self::Float | Self::Signed | Self::Unsigned)
    }

    pub const fn is_integer(self) -> bool {
        matches!(self, Self::Signed | Self::Unsigned)
    }
}

/// Mirror of `SkSL::Type::TextureAccess`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureAccess {
    Sample = 0,
    Read = 1,
    Write = 2,
    ReadWrite = 3,
}

impl TextureAccess {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Sample),
            1 => Some(Self::Read),
            2 => Some(Self::Write),
            3 => Some(Self::ReadWrite),
            _ => None,
        }
    }
}

/// Mirror of `SkSL::ProgramKind`.
#[repr(i8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

impl ProgramKind {
    pub fn from_i8(v: i8) -> Option<Self> {
        match v {
            0 => Some(Self::Fragment),
            1 => Some(Self::Vertex),
            2 => Some(Self::Compute),
            3 => Some(Self::GraphiteFragment),
            4 => Some(Self::GraphiteVertex),
            5 => Some(Self::RuntimeColorFilter),
            6 => Some(Self::RuntimeShader),
            7 => Some(Self::RuntimeBlender),
            8 => Some(Self::PrivateRuntimeColorFilter),
            9 => Some(Self::PrivateRuntimeShader),
            10 => Some(Self::PrivateRuntimeBlender),
            11 => Some(Self::MeshVertex),
            12 => Some(Self::MeshFragment),
            _ => None,
        }
    }

    pub const fn is_fragment(self) -> bool {
        matches!(self, Self::Fragment | Self::GraphiteFragment)
    }

    pub const fn is_vertex(self) -> bool {
        matches!(self, Self::Vertex | Self::GraphiteVertex)
    }

    pub const fn is_compute(self) -> bool {
        matches!(self, Self::Compute)
    }

    pub const fn is_runtime_effect(self) -> bool {
        matches!(
            self,
            Self::RuntimeColorFilter
                | Self::RuntimeShader
                | Self::RuntimeBlender
                | Self::PrivateRuntimeColorFilter
                | Self::PrivateRuntimeShader
                | Self::PrivateRuntimeBlender
                | Self::MeshVertex
                | Self::MeshFragment
        )
    }

    pub const fn allows_private_identifiers(self) -> bool {
        !matches!(
            self,
            Self::RuntimeColorFilter
                | Self::RuntimeShader
                | Self::RuntimeBlender
                | Self::MeshVertex
                | Self::MeshFragment
        )
    }
}

/// Mirror of `SkSL::CoercionCost`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CoercionCost {
    pub normal_cost: i32,
    pub narrowing_cost: i32,
    pub impossible: bool,
}

impl CoercionCost {
    pub const fn free() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    pub const fn normal(cost: i32) -> Self {
        Self {
            normal_cost: cost,
            narrowing_cost: 0,
            impossible: false,
        }
    }

    pub const fn narrowing(cost: i32) -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: cost,
            impossible: false,
        }
    }

    pub const fn impossible() -> Self {
        Self {
            normal_cost: 0,
            narrowing_cost: 0,
            impossible: true,
        }
    }

    pub const fn is_possible(self, allow_narrowing: bool) -> bool {
        !self.impossible && (self.narrowing_cost == 0 || allow_narrowing)
    }

    pub const fn saturating_add(self, rhs: Self) -> Self {
        if self.impossible || rhs.impossible {
            Self::impossible()
        } else {
            Self {
                normal_cost: self.normal_cost + rhs.normal_cost,
                narrowing_cost: self.narrowing_cost + rhs.narrowing_cost,
                impossible: false,
            }
        }
    }
}

impl Ord for CoercionCost {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.impossible, self.narrowing_cost, self.normal_cost).cmp(&(
            other.impossible,
            other.narrowing_cost,
            other.normal_cost,
        ))
    }
}

impl PartialOrd for CoercionCost {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Computes coercion cost between two numeric scalar/literal types.
pub fn scalar_coercion_cost(
    src_is_literal: bool,
    src_number_kind: NumberKind,
    src_priority: i32,
    dst_number_kind: NumberKind,
    dst_priority: i32,
) -> CoercionCost {
    if !src_number_kind.is_number() || !dst_number_kind.is_number() {
        return CoercionCost::impossible();
    }
    if src_is_literal && (src_number_kind.is_integer() || src_number_kind == dst_number_kind) {
        CoercionCost::free()
    } else if src_number_kind != dst_number_kind {
        CoercionCost::impossible()
    } else if dst_priority >= src_priority {
        CoercionCost::normal(dst_priority - src_priority)
    } else {
        CoercionCost::narrowing(src_priority - dst_priority)
    }
}

/// Computes `Type::coercionCost` for two type descriptors (when `!this->matches(other)`).
#[derive(Debug, Clone, Copy)]
pub struct CoercionTypeDesc {
    pub type_kind: TypeKind,
    pub is_vector: bool,
    pub is_matrix: bool,
    pub is_array: bool,
    pub is_literal: bool,
    pub number_kind: NumberKind,
    pub priority: i32,
    pub columns: i32,
    pub rows: i32,
}

/// Checks if two compound types (vector/matrix/array) are structurally eligible for component-wise
/// coercion.
pub fn can_coerce_compound_shapes(src: CoercionTypeDesc, dst: CoercionTypeDesc) -> bool {
    if src.type_kind != dst.type_kind {
        return false;
    }
    if !(src.is_vector || src.is_matrix || src.is_array) {
        return false;
    }
    if src.is_matrix && src.rows != dst.rows {
        return false;
    }
    src.columns == dst.columns
}

/// Computes coercion cost for a generic type given the index of the first matching coercible type.
pub fn generic_coercion_cost(matched_index: Option<usize>) -> CoercionCost {
    match matched_index {
        Some(i) => CoercionCost::normal(i as i32 + 1),
        None => CoercionCost::impossible(),
    }
}

/// Returns the minimum value representable by a scalar type (`ScalarType::minimumValue`).
pub fn scalar_min_value(number_kind: NumberKind, bit_width: i32) -> f64 {
    let high_precision = bit_width >= 32;
    match number_kind {
        NumberKind::Signed => {
            if high_precision {
                i32::MIN as f64
            } else {
                i16::MIN as f64
            }
        }
        NumberKind::Unsigned => 0.0,
        NumberKind::Float | NumberKind::Boolean | NumberKind::Nonnumeric => {
            if high_precision {
                -(f32::MAX as f64)
            } else {
                -HALF_MAX_F64
            }
        }
    }
}

/// Returns the maximum value representable by a scalar type (`ScalarType::maximumValue`).
pub fn scalar_max_value(number_kind: NumberKind, bit_width: i32) -> f64 {
    let high_precision = bit_width >= 32;
    match number_kind {
        NumberKind::Signed => {
            if high_precision {
                i32::MAX as f64
            } else {
                i16::MAX as f64
            }
        }
        NumberKind::Unsigned => {
            if high_precision {
                u32::MAX as f64
            } else {
                u16::MAX as f64
            }
        }
        NumberKind::Float | NumberKind::Boolean | NumberKind::Nonnumeric => {
            if high_precision {
                f32::MAX as f64
            } else {
                HALF_MAX_F64
            }
        }
    }
}

/// Formats `Type::getArrayName(arraySize)`.
pub fn format_array_name(name: &str, array_size: i32) -> String {
    if array_size == UNSIZED_ARRAY {
        format!("{name}[]")
    } else {
        format!("{name}[{array_size}]")
    }
}

/// Checks if `value` is out of range for a scalar numeric type (`Type::checkForOutOfRangeLiteral`).
/// Returns `Some(error_message)` if out of range, `None` otherwise.
pub fn check_out_of_range_literal(
    number_kind: NumberKind,
    bit_width: i32,
    value: f64,
    display_name: &str,
) -> Option<String> {
    if !number_kind.is_number() {
        return None;
    }
    let min_v = scalar_min_value(number_kind, bit_width);
    let max_v = scalar_max_value(number_kind, bit_width);
    if value >= min_v && value <= max_v {
        return None;
    }
    Some(format!(
        "value is out of range for type '{display_name}': {value:.0}"
    ))
}

/// Checks `Type::checkIfUsableInArray`.
pub fn check_usable_in_array(
    is_array: bool,
    is_void: bool,
    is_opaque: bool,
    is_atomic: bool,
    name: &str,
) -> Option<String> {
    if is_array {
        return Some("multi-dimensional arrays are not supported".to_string());
    }
    if is_void {
        return Some("type 'void' may not be used in an array".to_string());
    }
    if is_opaque && !is_atomic {
        return Some(format!("opaque type '{name}' may not be used in an array"));
    }
    None
}

/// Error target for `Type::convertArraySize`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArraySizeError {
    AtArrayPos(String),
    AtSizePos(String),
}

/// Validates `Type::convertArraySize(context, arrayPos, sizePos, size)`.
pub fn validate_array_size(
    is_array: bool,
    is_void: bool,
    is_opaque: bool,
    is_atomic: bool,
    name: &str,
    size: i64,
    is_or_contains_unsized_array: bool,
    slot_count: usize,
) -> Result<i64, ArraySizeError> {
    if let Some(err) = check_usable_in_array(is_array, is_void, is_opaque, is_atomic, name) {
        return Err(ArraySizeError::AtArrayPos(err));
    }
    if size <= 0 {
        return Err(ArraySizeError::AtSizePos(
            "array size must be positive".to_string(),
        ));
    }
    if !is_or_contains_unsized_array {
        let total = slot_count.saturating_mul(size as usize);
        if total > VARIABLE_SLOT_LIMIT {
            return Err(ArraySizeError::AtSizePos(
                "array size is too large".to_string(),
            ));
        }
    }
    Ok(size)
}

/// Outcome of `Type::applyPrecisionQualifiers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrecisionQualifierOutcome {
    KeepSelf,
    ToHalf,
    ToShort,
    ToUShort,
    ToPoisonCompound,
    ErrorPoison(String),
}

/// Validates and strips precision qualifiers (`Type::applyPrecisionQualifiers`).
/// Returns `(updated_modifier_flags, outcome)`.
pub fn apply_precision_qualifiers(
    program_kind: ProgramKind,
    modifier_flags: ModifierFlags,
    component_high_precision: bool,
    component_number_kind: NumberKind,
    display_name: &str,
) -> (ModifierFlags, PrecisionQualifierOutcome) {
    let mask = ModifierFlag::HIGHP | ModifierFlag::MEDIUMP | ModifierFlag::LOWP;
    let precision_qualifiers = modifier_flags.bits() & mask;
    if precision_qualifiers == ModifierFlag::NONE {
        return (modifier_flags, PrecisionQualifierOutcome::KeepSelf);
    }

    if !program_kind.is_runtime_effect() {
        return (
            modifier_flags,
            PrecisionQualifierOutcome::ErrorPoison(
                "precision qualifiers are not allowed".to_string(),
            ),
        );
    }

    if (precision_qualifiers as u32).count_ones() > 1 {
        return (
            modifier_flags,
            PrecisionQualifierOutcome::ErrorPoison(
                "only one precision qualifier can be used".to_string(),
            ),
        );
    }

    let cleared = ModifierFlags::new(modifier_flags.bits() & !mask);

    if component_high_precision {
        if (precision_qualifiers & ModifierFlag::HIGHP) != 0 {
            return (cleared, PrecisionQualifierOutcome::KeepSelf);
        }
        let outcome = match component_number_kind {
            NumberKind::Float => PrecisionQualifierOutcome::ToHalf,
            NumberKind::Signed => PrecisionQualifierOutcome::ToShort,
            NumberKind::Unsigned => PrecisionQualifierOutcome::ToUShort,
            _ => PrecisionQualifierOutcome::ToPoisonCompound,
        };
        return (cleared, outcome);
    }

    (
        cleared,
        PrecisionQualifierOutcome::ErrorPoison(format!(
            "type '{display_name}' does not support precision qualifiers"
        )),
    )
}

/// Outcome of `Type::applyAccessQualifiers`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccessQualifierOutcome {
    KeepSelf,
    ReadOnlyTexture2D,
    WriteOnlyTexture2D,
    KeepSelfWithError(String),
}

/// Validates and strips access qualifiers (`Type::applyAccessQualifiers`).
/// Returns `(updated_modifier_flags, outcome)`.
pub fn apply_access_qualifiers(
    is_texture2d: bool,
    modifier_flags: ModifierFlags,
    display_name: &str,
) -> (ModifierFlags, AccessQualifierOutcome) {
    let mask = ModifierFlag::READ_ONLY | ModifierFlag::WRITE_ONLY;
    let access_qualifiers = ModifierFlags::new(modifier_flags.bits() & mask);
    let cleared = ModifierFlags::new(modifier_flags.bits() & !mask);

    if is_texture2d {
        if access_qualifiers.bits() == ModifierFlag::READ_ONLY {
            return (cleared, AccessQualifierOutcome::ReadOnlyTexture2D);
        }
        if access_qualifiers.bits() == ModifierFlag::WRITE_ONLY {
            return (cleared, AccessQualifierOutcome::WriteOnlyTexture2D);
        }
        let msg = if access_qualifiers.bits() != 0 {
            "'readonly' and 'writeonly' qualifiers cannot be combined".to_string()
        } else {
            "'texture2D' requires a 'readonly' or 'writeonly' access qualifier".to_string()
        };
        return (cleared, AccessQualifierOutcome::KeepSelfWithError(msg));
    }

    if access_qualifiers.bits() != 0 {
        let msg = format!(
            "type '{display_name}' does not support qualifier '{}'",
            access_qualifiers.description()
        );
        return (cleared, AccessQualifierOutcome::KeepSelfWithError(msg));
    }

    (cleared, AccessQualifierOutcome::KeepSelf)
}

/// Input descriptor for validating a single struct / interface block field.
#[derive(Debug, Clone)]
pub struct StructFieldCheckInput<'a> {
    pub name: &'a str,
    pub modifier_flags: ModifierFlags,
    pub layout_flags: i32,
    pub is_void: bool,
    pub is_opaque: bool,
    pub is_atomic: bool,
    pub is_or_contains_bool: bool,
    pub is_or_contains_unsized_array: bool,
    pub slot_count: usize,
    pub nesting_depth: i32,
    pub type_display_name: &'a str,
}

/// Diagnostic produced during `Type::MakeStructType` validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructFieldError {
    /// `None` means report at the struct's own position; `Some(i)` means report at field `i`'s position.
    pub field_index: Option<usize>,
    pub message: String,
}

/// Validates struct / interface block fields (`Type::MakeStructType`).
/// Returns `(nesting_depth_plus_one, errors)` in exact C++ order.
pub fn validate_struct_type(
    struct_name: &str,
    interface_block: bool,
    fields: &[StructFieldCheckInput<'_>],
) -> (i32, Vec<StructFieldError>) {
    let struct_or_ib = if interface_block {
        "interface block"
    } else {
        "struct"
    };
    let a_struct_or_ib = if interface_block {
        "an interface block"
    } else {
        "a struct"
    };

    let mut errors = Vec::new();
    if fields.is_empty() {
        errors.push(StructFieldError {
            field_index: None,
            message: format!("{struct_or_ib} '{struct_name}' must contain at least one field"),
        });
    }

    let mut slots: usize = 0;
    let mut field_names: FxHashSet<&str> =
        FxHashSet::with_capacity_and_hasher(fields.len(), FxBuildHasher::default());

    for (idx, field) in fields.iter().enumerate() {
        if !field_names.insert(field.name) {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!(
                    "field '{}' was already defined in the same {struct_or_ib} ('{struct_name}')",
                    field.name
                ),
            });
        }
        if field.modifier_flags.bits() != ModifierFlag::NONE {
            let desc = field.modifier_flags.description();
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!("modifier '{desc}' is not permitted on {a_struct_or_ib} field"),
            });
        }
        if (field.layout_flags & LayoutFlag::BINDING) != 0 {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!(
                    "layout qualifier 'binding' is not permitted on {a_struct_or_ib} field"
                ),
            });
        }
        if (field.layout_flags & LayoutFlag::SET) != 0 {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!(
                    "layout qualifier 'set' is not permitted on {a_struct_or_ib} field"
                ),
            });
        }
        if field.is_void {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!("type 'void' is not permitted in {a_struct_or_ib}"),
            });
        }
        if field.is_opaque && !field.is_atomic {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: format!(
                    "opaque type '{}' is not permitted in {a_struct_or_ib}",
                    field.type_display_name
                ),
            });
        }
        if interface_block && field.is_or_contains_bool {
            errors.push(StructFieldError {
                field_index: Some(idx),
                message: "type 'bool' is not permitted in an interface block".to_string(),
            });
        }
        if field.is_or_contains_unsized_array {
            if !interface_block {
                errors.push(StructFieldError {
                    field_index: Some(idx),
                    message: "unsized arrays are not permitted here".to_string(),
                });
            }
        } else if slots < VARIABLE_SLOT_LIMIT {
            slots = slots.saturating_add(field.slot_count);
            if slots >= VARIABLE_SLOT_LIMIT {
                errors.push(StructFieldError {
                    field_index: None,
                    message: format!("{struct_or_ib} is too large"),
                });
            }
        }
    }

    let mut nesting_depth = 0;
    for field in fields {
        if field.nesting_depth > nesting_depth {
            nesting_depth = field.nesting_depth;
        }
    }
    if nesting_depth >= MAX_STRUCT_DEPTH {
        errors.push(StructFieldError {
            field_index: None,
            message: format!("{struct_or_ib} '{struct_name}' is too deeply nested"),
        });
    }

    (nesting_depth + 1, errors)
}

/// Validates `TypeReference::VerifyType`.
pub fn verify_type_reference(
    is_builtin_code: bool,
    has_type: bool,
    is_generic_or_literal: bool,
    is_allowed_in_es2: bool,
    type_name: &str,
) -> Option<String> {
    if !is_builtin_code && has_type {
        if is_generic_or_literal {
            return Some(format!("type '{type_name}' is generic"));
        }
        if !is_allowed_in_es2 {
            return Some(format!("type '{type_name}' is not supported"));
        }
    }
    None
}

/// Formats `Field::description()` byte-for-byte.
pub fn format_field_description(
    layout: &Layout,
    modifier_flags: ModifierFlags,
    type_display_name: &str,
    name: &str,
) -> String {
    format!(
        "{}{}{} {};",
        layout.padded_description(),
        modifier_flags.padded_description(),
        type_display_name,
        name
    )
}

/// Formats `StructDefinition::description()` byte-for-byte.
pub fn format_struct_definition_description(
    struct_name: &str,
    fields: &[(Layout, ModifierFlags, &str, &str)],
) -> String {
    let mut s = String::from("struct ");
    s.push_str(struct_name);
    s.push_str(" { ");
    for (layout, flags, type_desc, field_name) in fields {
        s.push_str(&layout.description());
        s.push_str(&flags.description());
        s.push(' ');
        s.push_str(type_desc);
        s.push(' ');
        s.push_str(field_name);
        s.push_str("; ");
    }
    s.push_str("};");
    s
}

/// Formats `Type::coerceExpression` mismatch error.
pub fn format_coercion_error(expected_display: &str, found_display: &str) -> String {
    format!("expected '{expected_display}', but found '{found_display}'")
}

/// Formats `Type::coerceExpression` unconstructible error.
pub fn format_cannot_construct_error(display_name: &str) -> String {
    format!("cannot construct '{display_name}'")
}
