//! Safe Rust implementation of `SkRuntimeEffect` & `SkRuntimeEffectPriv`
//! uniform reflection/layout, child validation, effect flag analysis, hashing,
//! program settings, and builder uniform buffer helpers.

use crate::types::{
    effect_flags, uniform_flags, ChildType, FlattenableType, ProgramKind,
    RuntimeEffectAnalysisInput, RuntimeEffectErrorCode, RuntimeEffectFlagsResult,
    RuntimeEffectOptionsFfi, RuntimeEffectTarget, RuntimeProgramSettingsFfi, RuntimeUniformMeta,
    RuntimeVarUniformInput, SkSLType, SkSLTypeKind, SkSLVersion, UniformType,
    DEFAULT_INLINE_THRESHOLD,
};

// ---------------------------------------------------------------------------
// Exact wyhash implementation matching Skia's `SkChecksum::Hash64` / `Hash32`
// ---------------------------------------------------------------------------

const WYP: [u64; 4] = [
    0xa0761d6478bd642f,
    0xe7037ed1a0b428db,
    0x8ebc6af09c88c6e3,
    0x589965cc75374cc3,
];

#[inline]
fn wymum(a: u64, b: u64) -> (u64, u64) {
    let r = (a as u128) * (b as u128);
    (r as u64, (r >> 64) as u64)
}

#[inline]
fn wymix(a: u64, b: u64) -> u64 {
    let (lo, hi) = wymum(a, b);
    lo ^ hi
}

#[inline]
fn wyr8(p: &[u8]) -> u64 {
    u64::from_ne_bytes([p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]])
}

#[inline]
fn wyr4(p: &[u8]) -> u64 {
    u32::from_ne_bytes([p[0], p[1], p[2], p[3]]) as u64
}

#[inline]
fn wyr3(p: &[u8], k: usize) -> u64 {
    ((p[0] as u64) << 16) | ((p[k >> 1] as u64) << 8) | (p[k - 1] as u64)
}

/// Exact match for `SkChecksum::Hash64`.
pub fn hash64(data: &[u8], mut seed: u64) -> u64 {
    let len = data.len();
    seed ^= wymix(seed ^ WYP[0], WYP[1]);
    let (mut a, mut b): (u64, u64);

    if len <= 16 {
        if len >= 4 {
            let off = (len >> 3) << 2;
            a = (wyr4(&data[0..4]) << 32) | wyr4(&data[off..off + 4]);
            let end4 = len - 4;
            let end_off = end4 - off;
            b = (wyr4(&data[end4..end4 + 4]) << 32) | wyr4(&data[end_off..end_off + 4]);
        } else if len > 0 {
            a = wyr3(data, len);
            b = 0;
        } else {
            a = 0;
            b = 0;
        }
    } else {
        let mut p = data;
        let mut i = len;
        if i > 48 {
            let mut see1 = seed;
            let mut see2 = seed;
            while i > 48 {
                seed = wymix(wyr8(&p[0..8]) ^ WYP[1], wyr8(&p[8..16]) ^ seed);
                see1 = wymix(wyr8(&p[16..24]) ^ WYP[2], wyr8(&p[24..32]) ^ see1);
                see2 = wymix(wyr8(&p[32..40]) ^ WYP[3], wyr8(&p[40..48]) ^ see2);
                p = &p[48..];
                i -= 48;
            }
            seed ^= see1 ^ see2;
        }
        while i > 16 {
            seed = wymix(wyr8(&p[0..8]) ^ WYP[1], wyr8(&p[8..16]) ^ seed);
            i -= 16;
            p = &p[16..];
        }
        let tail_start = len - 16;
        a = wyr8(&data[tail_start..tail_start + 8]);
        b = wyr8(&data[tail_start + 8..tail_start + 16]);
    }

    a ^= WYP[1];
    b ^= seed;
    let (lo, hi) = wymum(a, b);
    wymix(lo ^ WYP[0] ^ (len as u64), hi ^ WYP[1])
}

/// Exact match for `SkChecksum::Hash32`.
#[inline]
pub fn hash32(data: &[u8], seed: u32) -> u32 {
    hash64(data, seed as u64) as u32
}

/// Exact match for `SkRuntimeEffect::SkRuntimeEffect` `fHash` computation.
pub fn compute_effect_hash(source: &[u8], options: &RuntimeEffectOptionsFfi) -> u32 {
    let mut h = hash32(source, 0);
    let force_unopt_byte = [options.force_unoptimized as u8];
    h = hash32(&force_unopt_byte, h);
    let allow_priv_byte = [options.allow_private_access as u8];
    h = hash32(&allow_priv_byte, h);
    h = hash32(&options.stable_key.to_ne_bytes(), h);
    h = hash32(&options.max_version_allowed.to_ne_bytes(), h);
    h
}

/// Exact match for `SkMakeCachedRuntimeEffect` cache key computation.
#[inline]
pub fn compute_cache_key(sksl: &[u8]) -> u64 {
    hash64(sksl, 0)
}

// ---------------------------------------------------------------------------
// Uniform reflection, type mapping, size & alignment
// ---------------------------------------------------------------------------

/// Mirrors `uniform_element_size(SkRuntimeEffect::Uniform::Type)`.
pub const fn uniform_element_size(ty: UniformType) -> usize {
    match ty {
        UniformType::Float => 4,
        UniformType::Float2 => 8,
        UniformType::Float3 => 12,
        UniformType::Float4 => 16,
        UniformType::Float2x2 => 16,
        UniformType::Float3x3 => 36,
        UniformType::Float4x4 => 64,
        UniformType::Int => 4,
        UniformType::Int2 => 8,
        UniformType::Int3 => 12,
        UniformType::Int4 => 16,
    }
}

/// Mirrors `SkRuntimeEffect::Uniform::sizeInBytes()`.
pub const fn uniform_size_in_bytes(ty: UniformType, count: i32) -> usize {
    if count <= 0 {
        return 0;
    }
    uniform_element_size(ty) * (count as usize)
}

/// Mirrors `init_uniform_type` mapping an SkSL builtin type to `Uniform::Type`.
pub const fn uniform_type_from_sksl_type(ty: SkSLType) -> Option<UniformType> {
    match ty {
        SkSLType::Float | SkSLType::Half => Some(UniformType::Float),
        SkSLType::Float2 | SkSLType::Half2 => Some(UniformType::Float2),
        SkSLType::Float3 | SkSLType::Half3 => Some(UniformType::Float3),
        SkSLType::Float4 | SkSLType::Half4 => Some(UniformType::Float4),
        SkSLType::Float2x2 | SkSLType::Half2x2 => Some(UniformType::Float2x2),
        SkSLType::Float3x3 | SkSLType::Half3x3 => Some(UniformType::Float3x3),
        SkSLType::Float4x4 | SkSLType::Half4x4 => Some(UniformType::Float4x4),
        SkSLType::Int => Some(UniformType::Int),
        SkSLType::Int2 => Some(UniformType::Int2),
        SkSLType::Int3 => Some(UniformType::Int3),
        SkSLType::Int4 => Some(UniformType::Int4),
        _ => None,
    }
}

/// Mirrors `SkRuntimeEffectPriv::VarAsUniform` layout & flag calculation.
pub fn layout_var_as_uniform(
    input: &RuntimeVarUniformInput,
    offset: &mut usize,
) -> RuntimeUniformMeta {
    let mut flags: u32 = 0;
    let mut count: i32 = 1;

    if input.is_array {
        flags |= uniform_flags::ARRAY;
        count = input.array_columns;
    }

    if input.has_precision && !input.high_precision {
        flags |= uniform_flags::HALF_PRECISION;
    }

    let Some(sksl_type) = SkSLType::from_raw(input.component_sksl_type) else {
        return RuntimeUniformMeta {
            offset: 0,
            uniform_type: 0,
            count: 0,
            flags: 0,
            ok: false,
        };
    };

    let Some(uni_type) = uniform_type_from_sksl_type(sksl_type) else {
        return RuntimeUniformMeta {
            offset: 0,
            uniform_type: 0,
            count: 0,
            flags: 0,
            ok: false,
        };
    };

    if input.is_color {
        flags |= uniform_flags::COLOR;
    }

    let uni_offset = *offset;
    let size = uniform_size_in_bytes(uni_type, count);
    *offset = uni_offset + size;
    debug_assert!((*offset & 3) == 0);

    RuntimeUniformMeta {
        offset: uni_offset,
        uniform_type: uni_type as i32,
        count,
        flags,
        ok: true,
    }
}

/// Mirrors `SkAlign4(x)`.
#[inline]
pub const fn align4(x: usize) -> usize {
    (x + 3) & !3
}

/// Mirrors `SkRuntimeEffect::uniformSize()`.
#[inline]
pub const fn total_uniform_size(has_uniforms: bool, last_offset: usize, last_size: usize) -> usize {
    if !has_uniforms {
        0
    } else {
        align4(last_offset + last_size)
    }
}

// ---------------------------------------------------------------------------
// Child reflection, string conversion, and validation
// ---------------------------------------------------------------------------

/// Mirrors `child_type(const SkSL::Type&)`.
pub const fn child_type_from_type_kind(kind: SkSLTypeKind) -> Option<ChildType> {
    match kind {
        SkSLTypeKind::Blender => Some(ChildType::Blender),
        SkSLTypeKind::ColorFilter => Some(ChildType::ColorFilter),
        SkSLTypeKind::Shader => Some(ChildType::Shader),
        _ => None,
    }
}

/// Mirrors `SkRuntimeEffectPriv::ChildTypeToStr` (NUL-terminated C string bytes).
pub const fn child_type_to_cstr(ct: ChildType) -> &'static [u8] {
    match ct {
        ChildType::Blender => b"blender\0",
        ChildType::ColorFilter => b"color filter\0",
        ChildType::Shader => b"shader\0",
    }
}

/// Mirrors `flattenable_is_valid_as_child`.
pub const fn flattenable_is_valid_as_child(is_null: bool, flattenable_type: i32) -> bool {
    if is_null {
        return true;
    }
    matches!(
        FlattenableType::from_raw(flattenable_type),
        Some(FlattenableType::Shader | FlattenableType::ColorFilter | FlattenableType::Blender)
    )
}

/// Mirrors `SkRuntimeEffect::ChildPtr::type()`.
pub const fn child_type_from_flattenable(is_null: bool, flattenable_type: i32) -> Option<ChildType> {
    if is_null {
        return None;
    }
    match FlattenableType::from_raw(flattenable_type) {
        Some(FlattenableType::Shader) => Some(ChildType::Shader),
        Some(FlattenableType::ColorFilter) => Some(ChildType::ColorFilter),
        Some(FlattenableType::Blender) => Some(ChildType::Blender),
        _ => None,
    }
}

/// Mirrors `verify_child_effects`.
///
/// `expected_types`: slice of `ChildType as i32`.
/// `actual_types`: slice of `ChildType as i32`, or `-1` for a null `ChildPtr`.
pub fn verify_child_effects(expected_types: &[i32], actual_types: &[i32]) -> bool {
    if expected_types.len() != actual_types.len() {
        return false;
    }
    for (&expected, &actual) in expected_types.iter().zip(actual_types.iter()) {
        if actual >= 0 && actual != expected {
            return false;
        }
    }
    true
}

/// Mirrors `SkRuntimeEffect::findUniform` / `findChild` linear name lookup.
pub fn find_name_index(names: &[&[u8]], target: &[u8]) -> Option<usize> {
    names.iter().position(|&n| n == target)
}

// ---------------------------------------------------------------------------
// ProgramKind, ProgramSettings, Capabilities, and MakeInternal flag analysis
// ---------------------------------------------------------------------------

/// Mirrors `MakeForColorFilter` / `MakeForShader` / `MakeForBlender` kind selection.
pub const fn program_kind_for_target(
    target: RuntimeEffectTarget,
    allow_private_access: bool,
) -> ProgramKind {
    match (target, allow_private_access) {
        (RuntimeEffectTarget::ColorFilter, true) => ProgramKind::PrivateRuntimeColorFilter,
        (RuntimeEffectTarget::ColorFilter, false) => ProgramKind::RuntimeColorFilter,
        (RuntimeEffectTarget::Shader, true) => ProgramKind::PrivateRuntimeShader,
        (RuntimeEffectTarget::Shader, false) => ProgramKind::RuntimeShader,
        (RuntimeEffectTarget::Blender, true) => ProgramKind::PrivateRuntimeBlender,
        (RuntimeEffectTarget::Blender, false) => ProgramKind::RuntimeBlender,
    }
}

/// Mirrors `SkRuntimeEffect::MakeSettings`.
pub const fn make_program_settings(
    options: &RuntimeEffectOptionsFfi,
) -> RuntimeProgramSettingsFfi {
    const DISABLE_SKSL_INLINING: i32 = 0;
    RuntimeProgramSettingsFfi {
        inline_threshold: DISABLE_SKSL_INLINING,
        max_version_allowed: options.max_version_allowed,
        force_no_inline: options.force_unoptimized,
        optimize: !options.force_unoptimized,
        use_memory_pool: false,
    }
}

/// Mirrors `SkRuntimeEffect::getRPProgram` optimization check.
pub const fn needs_rp_optimization(
    effect_flags_val: u32,
    settings_optimize: bool,
    settings_inline_threshold: i32,
) -> bool {
    let should_optimize = (effect_flags_val & effect_flags::DISABLE_OPTIMIZATION) == 0;
    let needs_optimization =
        !settings_optimize || settings_inline_threshold < DEFAULT_INLINE_THRESHOLD;
    should_optimize && needs_optimization
}

/// Mirrors `SkRuntimeEffectPriv::CanDraw`.
pub const fn can_draw(required_version: i32, caps_version: i32) -> bool {
    required_version <= caps_version
}

/// Exact SkSL error text for `RuntimeEffectErrorCode` (NUL-terminated).
pub const fn error_message_cstr(code: i32) -> &'static [u8] {
    match code {
        x if x == RuntimeEffectErrorCode::ColorFilterMustTargetV100 as i32 => {
            b"SkSL color filters must target #version 100\0"
        }
        x if x == RuntimeEffectErrorCode::MissingMainFunction as i32 => {
            b"missing 'main' function\0"
        }
        _ => b"\0",
    }
}

/// Mirrors `SkRuntimeEffect::MakeInternal` flag computation and validation.
pub fn compute_effect_flags(input: &RuntimeEffectAnalysisInput) -> RuntimeEffectFlagsResult {
    let Some(kind) = ProgramKind::from_raw(input.kind) else {
        return RuntimeEffectFlagsResult {
            flags: 0,
            error_code: RuntimeEffectErrorCode::InvalidProgramKind as i32,
            ok: false,
        };
    };

    let mut flags: u32 = 0;
    match kind {
        ProgramKind::PrivateRuntimeColorFilter | ProgramKind::RuntimeColorFilter => {
            if !input.can_draw_on_raster {
                return RuntimeEffectFlagsResult {
                    flags: 0,
                    error_code: RuntimeEffectErrorCode::ColorFilterMustTargetV100 as i32,
                    ok: false,
                };
            }
            flags |= effect_flags::ALLOW_COLOR_FILTER;
        }
        ProgramKind::PrivateRuntimeShader | ProgramKind::RuntimeShader => {
            flags |= effect_flags::ALLOW_SHADER;
        }
        ProgramKind::PrivateRuntimeBlender | ProgramKind::RuntimeBlender => {
            flags |= effect_flags::ALLOW_BLENDER;
        }
        _ => {
            return RuntimeEffectFlagsResult {
                flags: 0,
                error_code: RuntimeEffectErrorCode::InvalidProgramKind as i32,
                ok: false,
            };
        }
    }

    if input.force_unoptimized {
        flags |= effect_flags::DISABLE_OPTIMIZATION;
    }

    if !input.has_main {
        return RuntimeEffectFlagsResult {
            flags: 0,
            error_code: RuntimeEffectErrorCode::MissingMainFunction as i32,
            ok: false,
        };
    }

    if input.sample_coords_read != 0 || input.sample_coords_write != 0 {
        flags |= effect_flags::USES_SAMPLE_COORDS;
    }

    if input.calls_sample_outside_main {
        flags |= effect_flags::SAMPLES_OUTSIDE_MAIN;
    }

    if (flags & effect_flags::ALLOW_COLOR_FILTER) != 0 && input.returns_input_alpha {
        flags |= effect_flags::ALPHA_UNCHANGED;
    }

    if input.calls_color_transform {
        flags |= effect_flags::USES_COLOR_TRANSFORM;
    }

    if input.returns_opaque_color {
        flags |= effect_flags::ALWAYS_OPAQUE;
    }

    RuntimeEffectFlagsResult {
        flags,
        error_code: RuntimeEffectErrorCode::None as i32,
        ok: true,
    }
}

/// Mirrors the post-loop elided sample coords check in `SkRuntimeEffect::MakeInternal`.
pub const fn finalize_sample_coords_flag(
    flags: u32,
    elided_sample_coords: i32,
    sample_coords_read: i32,
    sample_coords_write: i32,
) -> u32 {
    if elided_sample_coords == sample_coords_read && sample_coords_write == 0 {
        flags & !effect_flags::USES_SAMPLE_COORDS
    } else {
        flags
    }
}

/// Options used by `SkRuntimeEffect::makeUnoptimizedClone`.
pub const fn unoptimized_clone_options() -> RuntimeEffectOptionsFfi {
    RuntimeEffectOptionsFfi {
        force_unoptimized: true,
        allow_private_access: true,
        stable_key: 0,
        max_version_allowed: SkSLVersion::V300 as i32,
    }
}

// ---------------------------------------------------------------------------
// Instance creation validation & uniform buffer helpers
// ---------------------------------------------------------------------------

/// Mirrors `makeShader`, `makeColorFilter`, and `makeBlender` validation checks.
pub fn validate_make_instance(
    flags: u32,
    target: RuntimeEffectTarget,
    expected_child_types: &[i32],
    actual_child_types: &[i32],
    uniform_data_size: usize,
    expected_uniform_size: usize,
) -> bool {
    let required_flag = match target {
        RuntimeEffectTarget::Shader => effect_flags::ALLOW_SHADER,
        RuntimeEffectTarget::ColorFilter => effect_flags::ALLOW_COLOR_FILTER,
        RuntimeEffectTarget::Blender => effect_flags::ALLOW_BLENDER,
    };
    if (flags & required_flag) == 0 {
        return false;
    }
    if !verify_child_effects(expected_child_types, actual_child_types) {
        return false;
    }
    uniform_data_size == expected_uniform_size
}

/// Mirrors `SkRuntimeEffectPriv::MakeDeferredShader` validation checks.
pub fn validate_make_deferred_shader(
    flags: u32,
    expected_child_types: &[i32],
    actual_child_types: &[i32],
    has_callback: bool,
) -> bool {
    if (flags & effect_flags::ALLOW_SHADER) == 0 {
        return false;
    }
    if !verify_child_effects(expected_child_types, actual_child_types) {
        return false;
    }
    has_callback
}

/// Mirrors `SkRuntimeEffectPriv::UniformsAsSpan` copy decision.
#[inline]
pub const fn should_copy_uniforms_into_alloc(
    always_copy_into_alloc: bool,
    data_was_transformed: bool,
) -> bool {
    always_copy_into_alloc || data_was_transformed
}

/// Returns true if any uniform has `kColor_Flag`.
pub fn has_color_uniform(uniform_flag_list: &[u32]) -> bool {
    uniform_flag_list
        .iter()
        .any(|&f| (f & uniform_flags::COLOR) != 0)
}

/// Safe helper mirroring `SkRuntimeEffectBuilder::BuilderUniform` raw byte write.
pub fn builder_write_uniform_bytes(
    buf: &mut [u8],
    offset: usize,
    expected_size: usize,
    value: &[u8],
) -> bool {
    if value.len() != expected_size {
        return false;
    }
    let Some(end) = offset.checked_add(expected_size) else {
        return false;
    };
    if end > buf.len() {
        return false;
    }
    buf[offset..end].copy_from_slice(value);
    true
}

/// Safe helper mirroring `SkRuntimeEffectBuilder::BuilderUniform::operator=(const SkMatrix&)`.
/// Writes the 3x3 matrix in column-major order matching SkSL `float3x3` layout.
pub fn builder_write_matrix3x3(
    buf: &mut [u8],
    offset: usize,
    expected_size: usize,
    row_major: &[f32; 9],
) -> bool {
    if expected_size != 9 * 4 {
        return false;
    }
    let col_major: [f32; 9] = [
        row_major[0],
        row_major[3],
        row_major[6],
        row_major[1],
        row_major[4],
        row_major[7],
        row_major[2],
        row_major[5],
        row_major[8],
    ];
    let mut bytes = [0u8; 36];
    for (i, &v) in col_major.iter().enumerate() {
        bytes[i * 4..(i + 1) * 4].copy_from_slice(&v.to_ne_bytes());
    }
    builder_write_uniform_bytes(buf, offset, expected_size, &bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_uniform_sizes_and_type_mapping() {
        assert_eq!(uniform_element_size(UniformType::Float), 4);
        assert_eq!(uniform_element_size(UniformType::Float2), 8);
        assert_eq!(uniform_element_size(UniformType::Float3), 12);
        assert_eq!(uniform_element_size(UniformType::Float4), 16);
        assert_eq!(uniform_element_size(UniformType::Float2x2), 16);
        assert_eq!(uniform_element_size(UniformType::Float3x3), 36);
        assert_eq!(uniform_element_size(UniformType::Float4x4), 64);
        assert_eq!(uniform_element_size(UniformType::Int), 4);
        assert_eq!(uniform_element_size(UniformType::Int2), 8);
        assert_eq!(uniform_element_size(UniformType::Int3), 12);
        assert_eq!(uniform_element_size(UniformType::Int4), 16);

        assert_eq!(uniform_size_in_bytes(UniformType::Float4, 3), 48);
        assert_eq!(uniform_size_in_bytes(UniformType::Float3x3, 1), 36);
        assert_eq!(uniform_size_in_bytes(UniformType::Int2, 0), 0);

        assert_eq!(
            uniform_type_from_sksl_type(SkSLType::Half4),
            Some(UniformType::Float4)
        );
        assert_eq!(
            uniform_type_from_sksl_type(SkSLType::Half3x3),
            Some(UniformType::Float3x3)
        );
        assert_eq!(
            uniform_type_from_sksl_type(SkSLType::Int4),
            Some(UniformType::Int4)
        );
        assert_eq!(uniform_type_from_sksl_type(SkSLType::Bool), None);
        assert_eq!(uniform_type_from_sksl_type(SkSLType::UInt), None);
    }

    #[test]
    fn test_layout_var_as_uniform() {
        let mut offset = 0usize;
        let u1 = layout_var_as_uniform(
            &RuntimeVarUniformInput {
                array_columns: 1,
                component_sksl_type: SkSLType::Half4 as i8,
                is_array: false,
                has_precision: true,
                high_precision: false,
                is_color: true,
            },
            &mut offset,
        );
        assert!(u1.ok);
        assert_eq!(u1.offset, 0);
        assert_eq!(u1.uniform_type, UniformType::Float4 as i32);
        assert_eq!(u1.count, 1);
        assert_eq!(
            u1.flags,
            uniform_flags::HALF_PRECISION | uniform_flags::COLOR
        );
        assert_eq!(offset, 16);

        let u2 = layout_var_as_uniform(
            &RuntimeVarUniformInput {
                array_columns: 4,
                component_sksl_type: SkSLType::Float2 as i8,
                is_array: true,
                has_precision: true,
                high_precision: true,
                is_color: false,
            },
            &mut offset,
        );
        assert!(u2.ok);
        assert_eq!(u2.offset, 16);
        assert_eq!(u2.uniform_type, UniformType::Float2 as i32);
        assert_eq!(u2.count, 4);
        assert_eq!(u2.flags, uniform_flags::ARRAY);
        assert_eq!(offset, 48);

        assert_eq!(total_uniform_size(false, 0, 0), 0);
        assert_eq!(total_uniform_size(true, 16, 32), 48);
    }

    #[test]
    fn test_child_validation_and_strings() {
        assert_eq!(
            child_type_from_type_kind(SkSLTypeKind::Shader),
            Some(ChildType::Shader)
        );
        assert_eq!(
            child_type_from_type_kind(SkSLTypeKind::ColorFilter),
            Some(ChildType::ColorFilter)
        );
        assert_eq!(
            child_type_from_type_kind(SkSLTypeKind::Blender),
            Some(ChildType::Blender)
        );
        assert_eq!(child_type_from_type_kind(SkSLTypeKind::Scalar), None);

        assert_eq!(child_type_to_cstr(ChildType::Shader), b"shader\0");
        assert_eq!(
            child_type_to_cstr(ChildType::ColorFilter),
            b"color filter\0"
        );
        assert_eq!(child_type_to_cstr(ChildType::Blender), b"blender\0");

        assert!(flattenable_is_valid_as_child(true, -1));
        assert!(flattenable_is_valid_as_child(
            false,
            FlattenableType::Shader as i32
        ));
        assert!(flattenable_is_valid_as_child(
            false,
            FlattenableType::ColorFilter as i32
        ));
        assert!(flattenable_is_valid_as_child(
            false,
            FlattenableType::Blender as i32
        ));
        assert!(!flattenable_is_valid_as_child(
            false,
            FlattenableType::ImageFilter as i32
        ));

        let expected = [ChildType::Shader as i32, ChildType::ColorFilter as i32];
        assert!(verify_child_effects(&expected, &[0, 1]));
        assert!(verify_child_effects(&expected, &[-1, 1]));
        assert!(verify_child_effects(&expected, &[-1, -1]));
        assert!(!verify_child_effects(&expected, &[1, 1]));
        assert!(!verify_child_effects(&expected, &[0]));
    }

    #[test]
    fn test_compute_effect_flags_and_errors() {
        // ES3 color filter rejected on raster backend
        let cf_es3 = compute_effect_flags(&RuntimeEffectAnalysisInput {
            sample_coords_read: 0,
            sample_coords_write: 0,
            kind: ProgramKind::RuntimeColorFilter as i8,
            force_unoptimized: false,
            can_draw_on_raster: false,
            has_main: true,
            calls_sample_outside_main: false,
            returns_input_alpha: true,
            calls_color_transform: false,
            returns_opaque_color: false,
        });
        assert!(!cf_es3.ok);
        assert_eq!(
            error_message_cstr(cf_es3.error_code),
            b"SkSL color filters must target #version 100\0"
        );

        // Missing main rejected
        let no_main = compute_effect_flags(&RuntimeEffectAnalysisInput {
            sample_coords_read: 0,
            sample_coords_write: 0,
            kind: ProgramKind::RuntimeShader as i8,
            force_unoptimized: false,
            can_draw_on_raster: true,
            has_main: false,
            calls_sample_outside_main: false,
            returns_input_alpha: false,
            calls_color_transform: false,
            returns_opaque_color: false,
        });
        assert!(!no_main.ok);
        assert_eq!(
            error_message_cstr(no_main.error_code),
            b"missing 'main' function\0"
        );

        // Valid shader with elided sample coords
        let sh = compute_effect_flags(&RuntimeEffectAnalysisInput {
            sample_coords_read: 2,
            sample_coords_write: 0,
            kind: ProgramKind::RuntimeShader as i8,
            force_unoptimized: true,
            can_draw_on_raster: true,
            has_main: true,
            calls_sample_outside_main: true,
            returns_input_alpha: true, // ignored for shader
            calls_color_transform: true,
            returns_opaque_color: true,
        });
        assert!(sh.ok);
        assert_eq!(
            sh.flags,
            effect_flags::ALLOW_SHADER
                | effect_flags::DISABLE_OPTIMIZATION
                | effect_flags::USES_SAMPLE_COORDS
                | effect_flags::SAMPLES_OUTSIDE_MAIN
                | effect_flags::USES_COLOR_TRANSFORM
                | effect_flags::ALWAYS_OPAQUE
        );
        let finalized = finalize_sample_coords_flag(sh.flags, 2, 2, 0);
        assert_eq!(finalized & effect_flags::USES_SAMPLE_COORDS, 0);
        let not_elided = finalize_sample_coords_flag(sh.flags, 1, 2, 0);
        assert_ne!(not_elided & effect_flags::USES_SAMPLE_COORDS, 0);
    }

    #[test]
    fn test_effect_hash_sensitivity() {
        let src = b"half4 main(float2 p) { return half4(1); }";
        let o1 = RuntimeEffectOptionsFfi {
            force_unoptimized: false,
            allow_private_access: false,
            stable_key: 0,
            max_version_allowed: SkSLVersion::V100 as i32,
        };
        let mut o2 = o1;
        o2.force_unoptimized = true;
        let mut o3 = o1;
        o3.stable_key = 513;
        let h1 = compute_effect_hash(src, &o1);
        let h2 = compute_effect_hash(src, &o2);
        let h3 = compute_effect_hash(src, &o3);
        assert_ne!(h1, h2);
        assert_ne!(h1, h3);
        assert_ne!(h2, h3);
        assert_eq!(h1, compute_effect_hash(src, &o1));
    }

    #[test]
    fn test_builder_matrix_write() {
        let mut buf = [0u8; 40];
        let m = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        assert!(builder_write_matrix3x3(&mut buf, 4, 36, &m));
        let mut out = [0.0f32; 9];
        for i in 0..9 {
            out[i] = f32::from_ne_bytes([
                buf[4 + i * 4],
                buf[5 + i * 4],
                buf[6 + i * 4],
                buf[7 + i * 4],
            ]);
        }
        assert_eq!(out, [1.0, 4.0, 7.0, 2.0, 5.0, 8.0, 3.0, 6.0, 9.0]);
        assert!(!builder_write_matrix3x3(&mut buf, 4, 16, &m));
    }

    #[test]
    fn test_hash_lengths_and_cache_key() {
        for len in [0usize, 1, 2, 3, 4, 7, 8, 15, 16, 17, 32, 48, 49, 64, 100] {
            let data: Vec<u8> = (0..len).map(|i| (i * 31 + 7) as u8).collect();
            let h64 = hash64(&data, 0);
            let h32 = hash32(&data, 0);
            assert_eq!(h32, h64 as u32);
            assert_eq!(compute_cache_key(&data), h64);
        }
    }

    #[test]
    fn test_settings_rp_opt_and_instance_validation() {
        let opts = RuntimeEffectOptionsFfi {
            force_unoptimized: false,
            allow_private_access: false,
            stable_key: 0,
            max_version_allowed: SkSLVersion::V100 as i32,
        };
        let s = make_program_settings(&opts);
        assert_eq!(s.inline_threshold, 0);
        assert!(!s.force_no_inline);
        assert!(s.optimize);
        assert!(!s.use_memory_pool);

        // Needs RP opt when optimization enabled and inline threshold < 50
        assert!(needs_rp_optimization(effect_flags::ALLOW_SHADER, true, 0));
        assert!(needs_rp_optimization(effect_flags::ALLOW_SHADER, false, 50));
        assert!(!needs_rp_optimization(effect_flags::ALLOW_SHADER, true, 50));
        assert!(!needs_rp_optimization(
            effect_flags::ALLOW_SHADER | effect_flags::DISABLE_OPTIMIZATION,
            false,
            0
        ));

        assert!(can_draw(SkSLVersion::V100 as i32, SkSLVersion::V100 as i32));
        assert!(can_draw(SkSLVersion::V100 as i32, SkSLVersion::V300 as i32));
        assert!(!can_draw(SkSLVersion::V300 as i32, SkSLVersion::V100 as i32));

        assert_eq!(
            program_kind_for_target(RuntimeEffectTarget::Shader, false),
            ProgramKind::RuntimeShader
        );
        assert_eq!(
            program_kind_for_target(RuntimeEffectTarget::Shader, true),
            ProgramKind::PrivateRuntimeShader
        );
        assert_eq!(
            program_kind_for_target(RuntimeEffectTarget::ColorFilter, true),
            ProgramKind::PrivateRuntimeColorFilter
        );
        assert_eq!(
            program_kind_for_target(RuntimeEffectTarget::Blender, false),
            ProgramKind::RuntimeBlender
        );

        let clone = unoptimized_clone_options();
        assert!(clone.force_unoptimized);
        assert!(clone.allow_private_access);
        assert_eq!(clone.max_version_allowed, SkSLVersion::V300 as i32);

        let exp = [ChildType::Shader as i32];
        assert!(validate_make_instance(
            effect_flags::ALLOW_SHADER,
            RuntimeEffectTarget::Shader,
            &exp,
            &[0],
            16,
            16
        ));
        assert!(!validate_make_instance(
            effect_flags::ALLOW_BLENDER,
            RuntimeEffectTarget::Shader,
            &exp,
            &[0],
            16,
            16
        ));
        assert!(!validate_make_instance(
            effect_flags::ALLOW_SHADER,
            RuntimeEffectTarget::Shader,
            &exp,
            &[0],
            12,
            16
        ));
        assert!(validate_make_deferred_shader(
            effect_flags::ALLOW_SHADER,
            &exp,
            &[-1],
            true
        ));
        assert!(!validate_make_deferred_shader(
            effect_flags::ALLOW_SHADER,
            &exp,
            &[-1],
            false
        ));

        assert_eq!(find_name_index(&[b"a", b"b", b"c"], b"b"), Some(1));
        assert_eq!(find_name_index(&[b"a", b"b", b"c"], b"z"), None);
        assert!(has_color_uniform(&[0, uniform_flags::COLOR]));
        assert!(!has_color_uniform(&[0, uniform_flags::ARRAY]));
        assert!(should_copy_uniforms_into_alloc(true, false));
        assert!(should_copy_uniforms_into_alloc(false, true));
        assert!(!should_copy_uniforms_into_alloc(false, false));
    }
}
