//! Safe Rust port of `src/pdf/SkPDFFormXObject.cpp`.

use crate::stack_state::matrix_is_identity;

/// Specification of a PDF Form XObject dictionary produced by `SkPDFMakeFormXObject`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormXObjectSpec<'a> {
    pub include_matrix: bool,
    pub struct_parents_key: Option<i32>,
    pub group_color_space: Option<&'a str>,
    pub group_isolated: bool,
}

/// Computes the exact dictionary fields for `SkPDFMakeFormXObject`.
pub fn build_form_xobject_spec<'a>(
    inverse_transform: &[f32; 9],
    has_struct_parents_key: bool,
    struct_parents_value: i32,
    color_space: Option<&'a str>,
) -> FormXObjectSpec<'a> {
    FormXObjectSpec {
        include_matrix: !matrix_is_identity(inverse_transform),
        struct_parents_key: if has_struct_parents_key {
            Some(struct_parents_value)
        } else {
            None
        },
        group_color_space: color_space,
        group_isolated: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_form_xobject_spec_identity() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let spec = build_form_xobject_spec(&id, false, -1, None);
        assert!(!spec.include_matrix);
        assert_eq!(spec.struct_parents_key, None);
        assert_eq!(spec.group_color_space, None);
        assert!(spec.group_isolated);
    }

    #[test]
    fn test_form_xobject_spec_non_identity() {
        let m = [2.0, 0.0, 5.0, 0.0, -2.0, 100.0, 0.0, 0.0, 1.0];
        let spec = build_form_xobject_spec(&m, true, 3, Some("DeviceGray"));
        assert!(spec.include_matrix);
        assert_eq!(spec.struct_parents_key, Some(3));
        assert_eq!(spec.group_color_space, Some("DeviceGray"));
        assert!(spec.group_isolated);
    }
}
