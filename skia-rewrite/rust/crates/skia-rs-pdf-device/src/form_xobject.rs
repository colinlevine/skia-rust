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

/// Serializes a Form XObject stream dictionary (without `/Filter` or `/Length`),
/// matching `SkPDFMakeFormXObject` byte-for-byte.
pub fn serialize_form_xobject_dict(
    inverse_transform: &[f32; 9],
    media_box_raw: Vec<u8>,
    resource_dict_raw: Vec<u8>,
    struct_parents_key: i32,
    color_space: Option<&str>,
) -> Vec<u8> {
    use skia_rs_pdf_core::pdf_obj::{matrix_array, PdfDict};
    let mut dict = PdfDict::new();
    dict.insert_name("Type", "XObject");
    dict.insert_name("Subtype", "Form");
    if !matrix_is_identity(inverse_transform) {
        dict.insert_array("Matrix", matrix_array(inverse_transform));
    }
    dict.insert_raw("Resources", resource_dict_raw);
    dict.insert_raw("BBox", media_box_raw);
    if struct_parents_key >= 0 {
        dict.insert_int("StructParents", struct_parents_key);
    }
    let mut group = PdfDict::with_type("Group");
    group.insert_name("S", "Transparency");
    if let Some(cs) = color_space {
        group.insert_name_escaped("CS", cs.as_bytes());
    }
    group.insert_bool("I", true);
    dict.insert_dict("Group", group);
    dict.to_bytes()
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
