//! Safe Rust implementation of SkSL `FieldAccess`, `IndexExpression`, and `Swizzle`
//! (`src/sksl/ir/SkSLFieldAccess.cpp`, `src/sksl/ir/SkSLIndexExpression.cpp`,
//!  `src/sksl/ir/SkSLSwizzle.cpp`).

use crate::{SwizzleComponent, UNSIZED_ARRAY};

// ============================================================================
// FieldAccess
// ============================================================================

/// Computes `FieldAccess::initialSlot()` given the slot counts of all struct fields
/// and the target `field_index`.
pub fn field_access_initial_slot(field_slot_counts: &[usize], field_index: usize) -> usize {
    field_slot_counts
        .iter()
        .take(field_index)
        .copied()
        .sum()
}

/// Formats `FieldAccess::description(OperatorPrecedence)`.
pub fn format_field_access_description(base_desc: &str, field_name: &str) -> String {
    if base_desc.is_empty() {
        String::from(field_name)
    } else {
        let mut out = String::with_capacity(base_desc.len() + 1 + field_name.len());
        out.push_str(base_desc);
        out.push('.');
        out.push_str(field_name);
        out
    }
}

/// Formats error message when an effect child has no method of the given name.
pub fn format_no_method_error(base_display: &str, field: &str) -> String {
    format!("type '{}' has no method named '{}'", base_display, field)
}

/// Formats error message when a type has no field of the given name.
pub fn format_no_field_error(base_display: &str, field: &str) -> String {
    format!(
        "type '{}' does not have a field named '{}'",
        base_display, field
    )
}

// ============================================================================
// IndexExpression
// ============================================================================

/// Exact port of `index_out_of_range` in `SkSLIndexExpression.cpp`.
pub fn check_index_in_range(index: i64, base_columns: i32, base_display: &str) -> Result<(), String> {
    if index >= 0 && (base_columns == UNSIZED_ARRAY || index < base_columns as i64) {
        return Ok(());
    }
    Err(format!(
        "index {} out of range for '{}'",
        index, base_display
    ))
}

/// Error message when indexing a non-array/matrix/vector type.
pub fn format_expected_array_error(base_display: &str) -> String {
    format!("expected array, but found '{}'", base_display)
}

/// Formats `IndexExpression::description(OperatorPrecedence)`.
pub fn format_index_description(base_desc: &str, index_desc: &str) -> String {
    let mut out = String::with_capacity(base_desc.len() + index_desc.len() + 2);
    out.push_str(base_desc);
    out.push('[');
    out.push_str(index_desc);
    out.push(']');
    out
}

// ============================================================================
// Swizzle
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum SwizzleDomain {
    Coordinate,
    Color,
    Uv,
    Rectangle,
}

/// Exact port of `mask_char(int8_t component)` in `SkSLSwizzle.cpp`.
pub fn swizzle_mask_char(component: i8) -> Option<char> {
    match SwizzleComponent::from_i8(component)? {
        SwizzleComponent::X => Some('x'),
        SwizzleComponent::Y => Some('y'),
        SwizzleComponent::Z => Some('z'),
        SwizzleComponent::W => Some('w'),
        SwizzleComponent::R => Some('r'),
        SwizzleComponent::G => Some('g'),
        SwizzleComponent::B => Some('b'),
        SwizzleComponent::A => Some('a'),
        SwizzleComponent::S => Some('s'),
        SwizzleComponent::T => Some('t'),
        SwizzleComponent::P => Some('p'),
        SwizzleComponent::Q => Some('q'),
        SwizzleComponent::UL => Some('L'),
        SwizzleComponent::UT => Some('T'),
        SwizzleComponent::UR => Some('R'),
        SwizzleComponent::UB => Some('B'),
        SwizzleComponent::Zero => Some('0'),
        SwizzleComponent::One => Some('1'),
    }
}

/// Exact port of `Swizzle::MaskString(const ComponentArray&)`.
pub fn swizzle_mask_string(components: &[i8]) -> String {
    let mut out = String::with_capacity(components.len());
    for &c in components {
        if let Some(ch) = swizzle_mask_char(c) {
            out.push(ch);
        }
    }
    out
}

/// Exact port of `validate_swizzle_domain(const ComponentArray&)`.
pub fn validate_swizzle_domain(components: &[i8]) -> bool {
    let mut domain: Option<SwizzleDomain> = None;
    for &field in components {
        let field_domain = match SwizzleComponent::from_i8(field) {
            Some(
                SwizzleComponent::X
                | SwizzleComponent::Y
                | SwizzleComponent::Z
                | SwizzleComponent::W,
            ) => SwizzleDomain::Coordinate,
            Some(
                SwizzleComponent::R
                | SwizzleComponent::G
                | SwizzleComponent::B
                | SwizzleComponent::A,
            ) => SwizzleDomain::Color,
            Some(
                SwizzleComponent::S
                | SwizzleComponent::T
                | SwizzleComponent::P
                | SwizzleComponent::Q,
            ) => SwizzleDomain::Uv,
            Some(
                SwizzleComponent::UL
                | SwizzleComponent::UT
                | SwizzleComponent::UR
                | SwizzleComponent::UB,
            ) => SwizzleDomain::Rectangle,
            Some(SwizzleComponent::Zero | SwizzleComponent::One) => continue,
            None => return false,
        };

        if let Some(existing) = domain {
            if existing != field_domain {
                return false;
            }
        } else {
            domain = Some(field_domain);
        }
    }
    true
}

/// Exact port of `Swizzle::IsIdentity(const ComponentArray&)`.
pub fn swizzle_is_identity(components: &[i8]) -> bool {
    for (index, &c) in components.iter().enumerate() {
        if c != index as i8 {
            return false;
        }
    }
    true
}

/// Composes `base_components` followed by `outer_components` (`foo.argb.rggg` -> `foo.arrr`).
pub fn compose_swizzle_components(base_components: &[i8], outer_components: &[i8]) -> Vec<i8> {
    outer_components
        .iter()
        .map(|&c| base_components[c as usize])
        .collect()
}

/// Error kind / position specification for `Swizzle::Convert`.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwizzleErrorPosKind {
    None = 0,
    ExprPos = 1,
    MaskPos = 2,
    MaskSubRange = 3,
}

/// Parsed and validated swizzle conversion plan produced by `plan_swizzle_convert`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwizzleConvertPlan {
    pub ok: bool,
    pub error_pos_kind: SwizzleErrorPosKind,
    /// Relative byte offsets from `maskPos.startOffset()` when `error_pos_kind == MaskSubRange`.
    pub error_sub_start: usize,
    pub error_sub_end: usize,
    pub error_message: String,
    /// Non-constant X/Y/Z/W components applied directly to `base`.
    pub mask_components: [i8; 4],
    pub mask_len: usize,
    /// If `needs_constant_shuffle` is true, we build `ConstructorCompound(expr, [0], [1])`
    /// with `const_ctor_columns` components and apply `shuffle_components[..shuffle_len]`.
    pub needs_constant_shuffle: bool,
    /// Order in which constant literals (0 or 1) are appended to the constructor args.
    pub const_literals: [i8; 2],
    pub const_literals_len: usize,
    pub const_ctor_columns: i32,
    pub shuffle_components: [i8; 4],
    pub shuffle_len: usize,
}

impl SwizzleConvertPlan {
    fn error(pos_kind: SwizzleErrorPosKind, sub_start: usize, sub_end: usize, msg: String) -> Self {
        Self {
            ok: false,
            error_pos_kind: pos_kind,
            error_sub_start: sub_start,
            error_sub_end: sub_end,
            error_message: msg,
            mask_components: [0; 4],
            mask_len: 0,
            needs_constant_shuffle: false,
            const_literals: [0; 2],
            const_literals_len: 0,
            const_ctor_columns: 0,
            shuffle_components: [0; 4],
            shuffle_len: 0,
        }
    }
}

/// Exact port of `Swizzle::Convert` parsing, domain validation, bounds checking,
/// and constant-component (`0`/`1`) decomposition!
pub fn plan_swizzle_convert(
    component_string: &[u8],
    base_is_vector_or_scalar: bool,
    base_columns: i32,
    base_display: &str,
) -> SwizzleConvertPlan {
    if component_string.len() > 4 {
        return SwizzleConvertPlan::error(
            SwizzleErrorPosKind::MaskSubRange,
            4,
            component_string.len(),
            String::from("too many components in swizzle mask"),
        );
    }

    let mut components = [0i8; 4];
    let len = component_string.len();
    for (i, &field) in component_string.iter().enumerate() {
        components[i] = match field {
            b'0' => SwizzleComponent::Zero as i8,
            b'1' => SwizzleComponent::One as i8,
            b'x' => SwizzleComponent::X as i8,
            b'r' => SwizzleComponent::R as i8,
            b's' => SwizzleComponent::S as i8,
            b'L' => SwizzleComponent::UL as i8,
            b'y' => SwizzleComponent::Y as i8,
            b'g' => SwizzleComponent::G as i8,
            b't' => SwizzleComponent::T as i8,
            b'T' => SwizzleComponent::UT as i8,
            b'z' => SwizzleComponent::Z as i8,
            b'b' => SwizzleComponent::B as i8,
            b'p' => SwizzleComponent::P as i8,
            b'R' => SwizzleComponent::UR as i8,
            b'w' => SwizzleComponent::W as i8,
            b'a' => SwizzleComponent::A as i8,
            b'q' => SwizzleComponent::Q as i8,
            b'B' => SwizzleComponent::UB as i8,
            _ => {
                // Match C++ `String::printf("invalid swizzle component '%c'", field)`.
                let mut msg = Vec::from(&b"invalid swizzle component '"[..]);
                msg.push(field);
                msg.push(b'\'');
                let msg_str = String::from_utf8_lossy(&msg).into_owned();
                return SwizzleConvertPlan::error(
                    SwizzleErrorPosKind::MaskSubRange,
                    i,
                    i + 1,
                    msg_str,
                );
            }
        };
    }

    if !validate_swizzle_domain(&components[..len]) {
        return SwizzleConvertPlan::error(
            SwizzleErrorPosKind::MaskPos,
            0,
            0,
            format!(
                "invalid swizzle mask '{}'",
                swizzle_mask_string(&components[..len])
            ),
        );
    }

    if !base_is_vector_or_scalar {
        return SwizzleConvertPlan::error(
            SwizzleErrorPosKind::ExprPos,
            0,
            0,
            format!("cannot swizzle value of type '{}'", base_display),
        );
    }

    let mut mask_components = [0i8; 4];
    let mut mask_len = 0usize;
    let mut found_xyzw = false;

    for (i, &c) in components[..len].iter().enumerate() {
        let Some(sc) = SwizzleComponent::from_i8(c) else {
            return SwizzleConvertPlan::error(
                SwizzleErrorPosKind::MaskSubRange,
                i,
                i + 1,
                String::from("invalid swizzle component"),
            );
        };
        match sc {
            SwizzleComponent::Zero | SwizzleComponent::One => {}
            SwizzleComponent::X
            | SwizzleComponent::R
            | SwizzleComponent::S
            | SwizzleComponent::UL => {
                found_xyzw = true;
                mask_components[mask_len] = SwizzleComponent::X as i8;
                mask_len += 1;
            }
            SwizzleComponent::Y
            | SwizzleComponent::G
            | SwizzleComponent::T
            | SwizzleComponent::UT => {
                found_xyzw = true;
                if base_columns >= 2 {
                    mask_components[mask_len] = SwizzleComponent::Y as i8;
                    mask_len += 1;
                } else {
                    return SwizzleConvertPlan::error(
                        SwizzleErrorPosKind::MaskSubRange,
                        i,
                        i + 1,
                        format!(
                            "invalid swizzle component '{}'",
                            swizzle_mask_char(c).unwrap_or('?')
                        ),
                    );
                }
            }
            SwizzleComponent::Z
            | SwizzleComponent::B
            | SwizzleComponent::P
            | SwizzleComponent::UR => {
                found_xyzw = true;
                if base_columns >= 3 {
                    mask_components[mask_len] = SwizzleComponent::Z as i8;
                    mask_len += 1;
                } else {
                    return SwizzleConvertPlan::error(
                        SwizzleErrorPosKind::MaskSubRange,
                        i,
                        i + 1,
                        format!(
                            "invalid swizzle component '{}'",
                            swizzle_mask_char(c).unwrap_or('?')
                        ),
                    );
                }
            }
            SwizzleComponent::W
            | SwizzleComponent::A
            | SwizzleComponent::Q
            | SwizzleComponent::UB => {
                found_xyzw = true;
                if base_columns >= 4 {
                    mask_components[mask_len] = SwizzleComponent::W as i8;
                    mask_len += 1;
                } else {
                    return SwizzleConvertPlan::error(
                        SwizzleErrorPosKind::MaskSubRange,
                        i,
                        i + 1,
                        format!(
                            "invalid swizzle component '{}'",
                            swizzle_mask_char(c).unwrap_or('?')
                        ),
                    );
                }
            }
        }
    }

    if !found_xyzw {
        return SwizzleConvertPlan::error(
            SwizzleErrorPosKind::MaskPos,
            0,
            0,
            String::from("swizzle must refer to base expression"),
        );
    }

    if mask_len == len {
        return SwizzleConvertPlan {
            ok: true,
            error_pos_kind: SwizzleErrorPosKind::None,
            error_sub_start: 0,
            error_sub_end: 0,
            error_message: String::new(),
            mask_components,
            mask_len,
            needs_constant_shuffle: false,
            const_literals: [0; 2],
            const_literals_len: 0,
            const_ctor_columns: 0,
            shuffle_components: [0; 4],
            shuffle_len: 0,
        };
    }

    // Build constant-shuffled plan identically to SkSLSwizzle.cpp lines 404-439.
    let mut const_literals = [0i8; 2];
    let mut const_literals_len = 0usize;
    let mut shuffle_components = [0i8; 4];
    let mut mask_field_idx: i8 = 0;
    let mut constant_field_idx: i8 = mask_len as i8;
    let mut constant_zero_idx: i8 = -1;
    let mut constant_one_idx: i8 = -1;

    for (i, &c) in components[..len].iter().enumerate() {
        if c == SwizzleComponent::Zero as i8 {
            if constant_zero_idx == -1 {
                const_literals[const_literals_len] = 0;
                const_literals_len += 1;
                constant_zero_idx = constant_field_idx;
                constant_field_idx += 1;
            }
            shuffle_components[i] = constant_zero_idx;
        } else if c == SwizzleComponent::One as i8 {
            if constant_one_idx == -1 {
                const_literals[const_literals_len] = 1;
                const_literals_len += 1;
                constant_one_idx = constant_field_idx;
                constant_field_idx += 1;
            }
            shuffle_components[i] = constant_one_idx;
        } else {
            shuffle_components[i] = mask_field_idx;
            mask_field_idx += 1;
        }
    }

    SwizzleConvertPlan {
        ok: true,
        error_pos_kind: SwizzleErrorPosKind::None,
        error_sub_start: 0,
        error_sub_end: 0,
        error_message: String::new(),
        mask_components,
        mask_len,
        needs_constant_shuffle: true,
        const_literals,
        const_literals_len,
        const_ctor_columns: constant_field_idx as i32,
        shuffle_components,
        shuffle_len: len,
    }
}

/// Metadata for each argument of a `ConstructorCompound` being swizzled.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SwizzleCtorArgInfo {
    pub is_scalar: bool,
    pub is_vector: bool,
    pub slot_count: i32,
    pub is_trivial: bool,
    pub has_side_effects: bool,
}

/// Output entry describing one reordered constructor argument after optimizing
/// `ConstructorCompound(...).swizzle`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwizzleReorderedArg {
    pub arg_index: i8,
    pub components: [i8; 4],
    pub components_len: u8,
}

/// Exact port of `optimize_constructor_swizzle` planning in `SkSLSwizzle.cpp`.
/// Returns `Some((reordered_args, count))` if optimization is valid, or `None` otherwise.
pub fn plan_optimize_constructor_swizzle(
    num_constructor_cols: i32,
    args: &[SwizzleCtorArgInfo],
    components: &[i8],
) -> Option<([SwizzleReorderedArg; 4], usize)> {
    if num_constructor_cols <= 0 || num_constructor_cols > 4 || components.is_empty() || components.len() > 4 {
        return None;
    }

    let mut arg_map_idx = [0i8; 4];
    let mut arg_map_comp = [0i8; 4];
    let mut write_idx = 0usize;

    for (arg_idx, arg) in args.iter().enumerate() {
        if !arg.is_scalar && !arg.is_vector {
            return None;
        }
        let arg_slots = arg.slot_count;
        if arg_slots <= 0 || write_idx + (arg_slots as usize) > 4 {
            return None;
        }
        for comp_idx in 0..arg_slots {
            arg_map_idx[write_idx] = arg_idx as i8;
            arg_map_comp[write_idx] = comp_idx as i8;
            write_idx += 1;
        }
    }
    if write_idx != num_constructor_cols as usize {
        return None;
    }

    let mut expr_used = [0i8; 4];
    for &c in components {
        let cu = c as usize;
        if cu >= write_idx {
            return None;
        }
        let ctor_arg_idx = arg_map_idx[cu] as usize;
        expr_used[ctor_arg_idx] += 1;
    }

    for index in 0..write_idx {
        let ctor_arg_idx = arg_map_idx[index] as usize;
        let base_arg = &args[ctor_arg_idx];
        if expr_used[ctor_arg_idx] > 1 && !base_arg.is_trivial {
            return None;
        }
        if expr_used[ctor_arg_idx] != 1 && base_arg.has_side_effects {
            return None;
        }
    }

    let mut out = [SwizzleReorderedArg {
        arg_index: 0,
        components: [0; 4],
        components_len: 0,
    }; 4];
    let mut out_len = 0usize;

    for &c in components {
        let cu = c as usize;
        let arg_index = arg_map_idx[cu];
        let comp = arg_map_comp[cu];
        let base_arg = &args[arg_index as usize];

        if base_arg.is_scalar {
            out[out_len] = SwizzleReorderedArg {
                arg_index,
                components: [0; 4],
                components_len: 0,
            };
            out_len += 1;
        } else if out_len == 0 || out[out_len - 1].arg_index != arg_index {
            let mut comps = [0i8; 4];
            comps[0] = comp;
            out[out_len] = SwizzleReorderedArg {
                arg_index,
                components: comps,
                components_len: 1,
            };
            out_len += 1;
        } else {
            let last = &mut out[out_len - 1];
            last.components[last.components_len as usize] = comp;
            last.components_len += 1;
        }
    }

    Some((out, out_len))
}

/// Formats `Swizzle::description(OperatorPrecedence)`.
pub fn format_swizzle_description(base_desc: &str, components: &[i8]) -> String {
    let mask = swizzle_mask_string(components);
    let mut out = String::with_capacity(base_desc.len() + 1 + mask.len());
    out.push_str(base_desc);
    out.push('.');
    out.push_str(&mask);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_access_and_index_helpers() {
        assert_eq!(field_access_initial_slot(&[1, 4, 9], 0), 0);
        assert_eq!(field_access_initial_slot(&[1, 4, 9], 2), 5);
        assert_eq!(format_field_access_description("s", "x"), "s.x");
        assert_eq!(format_field_access_description("", "sk_Position"), "sk_Position");

        assert!(check_index_in_range(0, 4, "float4").is_ok());
        assert!(check_index_in_range(10, UNSIZED_ARRAY, "int[]").is_ok());
        assert_eq!(
            check_index_in_range(-1, 4, "float4").unwrap_err(),
            "index -1 out of range for 'float4'"
        );
        assert_eq!(
            check_index_in_range(4, 4, "float4").unwrap_err(),
            "index 4 out of range for 'float4'"
        );
        assert_eq!(format_index_description("arr", "i"), "arr[i]");
    }

    #[test]
    fn swizzle_convert_plan_and_errors() {
        // Too many components
        let p = plan_swizzle_convert(b"xyzwx", true, 4, "float4");
        assert!(!p.ok);
        assert_eq!(p.error_pos_kind, SwizzleErrorPosKind::MaskSubRange);
        assert_eq!((p.error_sub_start, p.error_sub_end), (4, 5));
        assert_eq!(p.error_message, "too many components in swizzle mask");

        // Mixed domains
        let p2 = plan_swizzle_convert(b"xr", true, 4, "float4");
        assert!(!p2.ok);
        assert_eq!(p2.error_pos_kind, SwizzleErrorPosKind::MaskPos);
        assert_eq!(p2.error_message, "invalid swizzle mask 'xr'");

        // Constants only
        let p3 = plan_swizzle_convert(b"0101", true, 4, "float4");
        assert!(!p3.ok);
        assert_eq!(p3.error_message, "swizzle must refer to base expression");

        // Constant shuffle: vector.z10x -> float4(vector.zx, 1, 0).xzwy
        let p4 = plan_swizzle_convert(b"z10x", true, 4, "float4");
        assert!(p4.ok);
        assert_eq!(&p4.mask_components[..p4.mask_len], &[2, 0]);
        assert!(p4.needs_constant_shuffle);
        assert_eq!(&p4.const_literals[..p4.const_literals_len], &[1, 0]);
        assert_eq!(p4.const_ctor_columns, 4);
        assert_eq!(&p4.shuffle_components[..p4.shuffle_len], &[0, 2, 3, 1]);

        // Out-of-bounds component on float2
        let p5 = plan_swizzle_convert(b"xb", true, 2, "float2");
        assert!(!p5.ok);
        let p6 = plan_swizzle_convert(b"xz", true, 2, "float2");
        assert!(!p6.ok);
        assert_eq!(p6.error_message, "invalid swizzle component 'z'");
        assert_eq!((p6.error_sub_start, p6.error_sub_end), (1, 2));
    }

    #[test]
    fn swizzle_constructor_reordering() {
        // half4(bar.yz, half2(foo)).xwxy
        let args = [
            SwizzleCtorArgInfo {
                is_scalar: false,
                is_vector: true,
                slot_count: 2,
                is_trivial: true,
                has_side_effects: false,
            },
            SwizzleCtorArgInfo {
                is_scalar: false,
                is_vector: true,
                slot_count: 2,
                is_trivial: false,
                has_side_effects: true,
            },
        ];
        // x(0) -> arg0.0, w(3) -> arg1.1, x(0) -> arg0.0, y(1) -> arg0.1
        let (reordered, len) = plan_optimize_constructor_swizzle(4, &args, &[0, 3, 0, 1]).unwrap();
        assert_eq!(len, 3);
        assert_eq!(reordered[0].arg_index, 0);
        assert_eq!(&reordered[0].components[..reordered[0].components_len as usize], &[0]);
        assert_eq!(reordered[1].arg_index, 1);
        assert_eq!(&reordered[1].components[..reordered[1].components_len as usize], &[1]);
        assert_eq!(reordered[2].arg_index, 0);
        assert_eq!(&reordered[2].components[..reordered[2].components_len as usize], &[0, 1]);
    }
}
