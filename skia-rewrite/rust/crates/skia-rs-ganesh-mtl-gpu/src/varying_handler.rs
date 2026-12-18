//! Safe Rust Metal varying location & component layout validation (`GrMtlVaryingHandler.mm`).

use crate::uniform_handler::SkSLType;

/// Conservative macOS/iOS varying limits enforced by `GrMtlVaryingHandler.mm`.
/// Max inputs: 60 (iOS) / 32 (macOS). Max components: 60 (iOS) / 128 (macOS).
pub const MAX_VARYING_LOCATIONS: i32 = 32;
pub const MAX_VARYING_COMPONENTS: i32 = 60;

/// Result of planning layout qualifiers for a Metal varying stage list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaryingFinalizeResult {
    pub valid: bool,
    pub location_count: i32,
    pub component_count: i32,
    pub invalid_index: i32,
    pub locations: Vec<i32>,
}

/// Validates and assigns sequential `location = <idx>` slots for a varying array.
/// Mirrors `finalize_helper` in `GrMtlVaryingHandler.mm`.
pub fn plan_varyings(types: &[SkSLType]) -> VaryingFinalizeResult {
    let mut locations = Vec::with_capacity(types.len());
    let mut component_count: i32 = 0;

    for (idx, &ty) in types.iter().enumerate() {
        let vec_len = ty.vec_length();
        if vec_len == -1 {
            return VaryingFinalizeResult {
                valid: false,
                location_count: idx as i32,
                component_count,
                invalid_index: idx as i32,
                locations,
            };
        }
        component_count += vec_len;
        locations.push(idx as i32);
    }

    let location_count = types.len() as i32;
    let valid =
        location_count <= MAX_VARYING_LOCATIONS && component_count <= MAX_VARYING_COMPONENTS;

    VaryingFinalizeResult {
        valid,
        location_count,
        component_count,
        invalid_index: -1,
        locations,
    }
}

/// Formats `"location = <idx>"` layout qualifier matching `GrMtlVaryingHandler.mm`.
pub fn format_varying_location_qualifier(location_index: i32) -> String {
    format!("location = {location_index}")
}
