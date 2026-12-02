//! Safe Rust port of `src/gpu/graphite/PaintParamsKey.cpp`.
//!
//! Provides:
//! - `PaintParamsKey` embedded data length encoding (`encode_data_size`, `EMBEDDED_DATA_SIZE_LIMIT`).
//! - Recursive `ShaderNode` tree parsing (`create_node`, `get_root_nodes`) with exact
//!   `SnippetRequirementFlags` propagation.
//! - Expression lifting (`lift_coord_expressions`, `lift_color_expressions`).
//! - Human-readable formatting (`key_to_string`, single-line pretty `A+B` Compose shortening,
//!   multiline indented printing, immutable SamplerDesc formatting & base64 fallback).
//! - Untrusted serialization safety checking (`is_serializable`).
//! - `PaintParamsKeyBuilder` replacement validation (`validate_replacement`).

use crate::shader_code_dict::{CodegenNode, ShaderCodeDictionaryState, ShaderSnippetDesc};
use crate::types::{
    is_skia_known_runtime_effect, snippet_flags, BuiltInCodeSnippetID, LiftableExpressionType,
    RootBlockType, SamplerDesc, BUILTIN_CODE_SNIPPET_ID_COUNT,
};

pub const EMBEDDED_DATA_SIZE_LIMIT: i32 = 16;

/// Exact port of `PaintParamsKey::EncodeDataSize`.
#[inline]
pub const fn encode_data_size(size: i32) -> i32 {
    -size - 1
}

/// Computes `ShaderNode::fRequiredFlags` from the snippet's own flags and its children,
/// matching `ShaderNode::ShaderNode` in `ShaderCodeDictionary.h`.
pub fn compute_propagated_node_flags(
    code_id: i32,
    snippet_flags_val: u32,
    child_flags: &[u32],
) -> u32 {
    let mut required = snippet_flags_val;
    let is_runtime_effect = code_id >= BUILTIN_CODE_SNIPPET_ID_COUNT as i32;
    let is_compose = code_id == BuiltInCodeSnippetID::Compose as i32
        || code_id == BuiltInCodeSnippetID::BlendCompose as i32;
    let last_idx = child_flags.len().saturating_sub(1);
    for (idx, &cf) in child_flags.iter().enumerate() {
        let mut mask = snippet_flags::PASSTHROUGH_LOCAL_COORDS
            | snippet_flags::LIFT_EXPRESSION
            | snippet_flags::OMIT_EXPRESSION;
        if is_runtime_effect || (is_compose && idx == last_idx) {
            mask |= snippet_flags::LOCAL_COORDS
                | snippet_flags::PRIOR_STAGE_OUTPUT
                | snippet_flags::BLENDER_DST_COLOR;
        }
        required |= cf & !mask;
    }
    required
}

/// Parsed root nodes of a `PaintParamsKey`.
#[derive(Clone, Debug, Default)]
pub struct ParsedRootNodes {
    pub roots: Vec<CodegenNode>,
    pub src_color_idx: Option<usize>,
    pub final_blend_idx: Option<usize>,
    pub clip_idx: Option<usize>,
    pub mesh_shader_idx: Option<usize>,
}

/// Recursively parses a `CodegenNode` from `key_data` at `*current_index`.
pub fn create_node(
    dict: &ShaderCodeDictionaryState,
    key_data: &[i32],
    current_index: &mut usize,
) -> Option<CodegenNode> {
    if *current_index >= key_data.len() {
        return None;
    }
    let index = *current_index as i32;
    let id = key_data[*current_index];
    *current_index += 1;
    if id < 0 {
        return None;
    }

    let entry = dict.get_entry(id)?.clone();

    let mut data_vec = Vec::new();
    if entry.stores_sampler_desc_data() {
        if *current_index >= key_data.len() {
            return None;
        }
        let encoded = key_data[*current_index];
        *current_index += 1;
        let data_len = encode_data_size(encoded);
        if !(0..=EMBEDDED_DATA_SIZE_LIMIT).contains(&data_len) {
            return None;
        }
        let data_len = data_len as usize;
        if *current_index + data_len > key_data.len() {
            return None;
        }
        data_vec.reserve(data_len);
        for &w in &key_data[*current_index..*current_index + data_len] {
            data_vec.push(w as u32);
        }
        *current_index += data_len;
    }

    let num_children = entry.num_children.max(0) as usize;
    let mut children = Vec::with_capacity(num_children);
    let mut child_flags = Vec::with_capacity(num_children);
    for _ in 0..num_children {
        let child = create_node(dict, key_data, current_index)?;
        child_flags.push(child.required_flags);
        children.push(child);
    }

    let required_flags = compute_propagated_node_flags(id, entry.requirement_flags, &child_flags);
    Some(CodegenNode {
        code_id: id,
        key_index: index,
        required_flags,
        snippet: entry,
        data: data_vec,
        children,
    })
}

/// Exact port of `lift_coord_expressions` in `PaintParamsKey.cpp`.
pub fn lift_coord_expressions(
    nodes: &mut [CodegenNode],
    available_varyings: &mut i32,
    legacy_uniform_lifting: bool,
) -> bool {
    let mut any_need_local_coords = false;

    for node in nodes.iter_mut() {
        let mut cur_needs_local_coords =
            (node.required_flags & snippet_flags::LOCAL_COORDS) != 0;

        if *available_varyings > 0
            && cur_needs_local_coords
            && node.snippet.liftable_expr_type == LiftableExpressionType::LocalCoords
        {
            *available_varyings -= 1;

            if !legacy_uniform_lifting {
                let child_needs_our_coords = lift_coord_expressions(
                    &mut node.children,
                    available_varyings,
                    legacy_uniform_lifting,
                );
                if !child_needs_our_coords {
                    node.required_flags |= snippet_flags::OMIT_EXPRESSION;
                } else {
                    node.required_flags |= snippet_flags::LIFT_EXPRESSION;
                }
            } else {
                node.required_flags |= snippet_flags::LIFT_EXPRESSION;
            }

            cur_needs_local_coords = false;
            node.required_flags &= !snippet_flags::LOCAL_COORDS;
        } else if !legacy_uniform_lifting
            && *available_varyings > 0
            && (node.required_flags & snippet_flags::PASSTHROUGH_LOCAL_COORDS) != 0
        {
            let entry_needs_local_coords = node.snippet.needs_local_coords();
            let child_needs_local_coords = lift_coord_expressions(
                &mut node.children,
                available_varyings,
                legacy_uniform_lifting,
            );
            cur_needs_local_coords = entry_needs_local_coords || child_needs_local_coords;
            if !cur_needs_local_coords {
                node.required_flags &= !snippet_flags::LOCAL_COORDS;
            }
        }

        any_need_local_coords |= cur_needs_local_coords;
    }

    any_need_local_coords
}

/// Exact port of `lift_color_expressions` in `PaintParamsKey.cpp`.
pub fn lift_color_expressions(
    nodes: &mut [CodegenNode],
    available_varyings: &mut i32,
    legacy_uniform_lifting: bool,
) {
    if legacy_uniform_lifting {
        return;
    }
    for node in nodes.iter_mut() {
        if *available_varyings > 0
            && node.snippet.liftable_expr_type == LiftableExpressionType::PriorStageOutput
        {
            *available_varyings -= 1;
            node.required_flags |= snippet_flags::LIFT_EXPRESSION;
        }
    }
}

/// Parses a `PaintParamsKey` into its root `CodegenNode` trees and performs vertex-shader
/// expression lifting (`PaintParamsKey::getRootNodes`).
pub fn get_root_nodes(
    dict: &ShaderCodeDictionaryState,
    key_data: &[i32],
    storage_buffer_support: bool,
    mut available_varyings: i32,
    can_lift_coords: bool,
    legacy_uniform_lifting: bool,
) -> Option<ParsedRootNodes> {
    let mut result = ParsedRootNodes::default();
    let mut liftable_indices = Vec::with_capacity(2);
    let mut current_index = 0usize;

    while current_index < key_data.len() {
        let block_marker = key_data[current_index];
        current_index += 1;
        if block_marker >= 0 {
            return None;
        }
        let block_type = RootBlockType::from_i32(block_marker)?;
        let root = create_node(dict, key_data, &mut current_index)?;
        let root_idx = result.roots.len();
        result.roots.push(root);
        match block_type {
            RootBlockType::SrcColor => {
                result.src_color_idx = Some(root_idx);
                liftable_indices.push(root_idx);
            }
            RootBlockType::FinalBlend => {
                result.final_blend_idx = Some(root_idx);
                liftable_indices.push(root_idx);
            }
            RootBlockType::Clip => {
                result.clip_idx = Some(root_idx);
            }
            RootBlockType::MeshShader => {
                result.mesh_shader_idx = Some(root_idx);
            }
        }
    }

    if can_lift_coords {
        for &idx in &liftable_indices {
            lift_coord_expressions(
                &mut result.roots[idx..=idx],
                &mut available_varyings,
                legacy_uniform_lifting,
            );
        }
    }
    if storage_buffer_support {
        for &idx in &liftable_indices {
            lift_color_expressions(
                &mut result.roots[idx..=idx],
                &mut available_varyings,
                legacy_uniform_lifting,
            );
        }
    }

    Some(result)
}

/// Standard RFC 4648 base64 encoding matching `SkBase64::Encode`.
pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((input.len() + 2) / 3 * 4);
    let mut i = 0;
    while i + 3 <= input.len() {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8) | (input[i + 2] as u32);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push(TABLE[(n & 0x3F) as usize] as char);
        i += 3;
    }
    let rem = input.len() - i;
    if rem == 1 {
        let n = (input[i] as u32) << 16;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((input[i] as u32) << 16) | ((input[i + 1] as u32) << 8);
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        out.push('=');
    }
    out
}

/// Formats embedded `i32` data words as `(N: <base64>)` matching `append_as_base64`.
pub fn format_as_base64(data: &[i32]) -> String {
    let mut bytes = Vec::with_capacity(data.len() * 4);
    for &w in data {
        bytes.extend_from_slice(&w.to_ne_bytes());
    }
    format!("({}: {})", data.len(), encode_base64(&bytes))
}

/// Trait abstracting snippet metadata lookup for formatting and validation.
pub trait SnippetLookup {
    fn snippet_info(&self, id: i32) -> Option<(&str, i32, bool)>;
    fn is_user_defined_known_rte(&self, id: i32) -> bool;
}

impl SnippetLookup for ShaderCodeDictionaryState {
    fn snippet_info(&self, id: i32) -> Option<(&str, i32, bool)> {
        let s = self.get_entry(id)?;
        Some((s.name.as_str(), s.num_children, s.stores_sampler_desc_data()))
    }

    fn is_user_defined_known_rte(&self, id: i32) -> bool {
        self.is_user_defined_known_runtime_effect(id)
    }
}

/// Exact port of `key_to_string` in `PaintParamsKey.cpp`.
/// `format_immutable_sampler` optionally converts `(non_format_ycbcr_info, format_u64)` to a
/// human-readable string (matching `caps->toString(s.immutableSamplerInfo())`).
pub fn key_to_string_node<L, F>(
    lookup: &L,
    format_immutable_sampler: &F,
    out: &mut String,
    key_data: &[i32],
    mut current_index: usize,
    mut indent: i32,
) -> usize
where
    L: SnippetLookup,
    F: Fn(u32, u64) -> Option<String>,
{
    if current_index >= key_data.len() {
        return current_index;
    }

    let multiline = indent >= 0;
    if multiline {
        for _ in 0..(2 * indent) {
            out.push(' ');
        }
    }

    let mut id = key_data[current_index];
    current_index += 1;

    // Skip the root block headers.
    if id < 0 {
        if multiline {
            if let Some(root_type) = RootBlockType::from_i32(id) {
                out.push_str(root_type.multiline_prefix());
            }
        }
        if current_index >= key_data.len() {
            return current_index;
        }
        id = key_data[current_index];
        current_index += 1;
    }

    let Some((name, num_children, stores_sampler_data)) = lookup.snippet_info(id) else {
        out.push_str("Unknown(");
        out.push_str(&id.to_string());
        out.push(')');
        return current_index;
    };

    const COMPOSE_ID: i32 = BuiltInCodeSnippetID::Compose as i32;
    let pretty_compose = id == COMPOSE_ID
        && !multiline
        && current_index < key_data.len()
        && key_data[current_index] != COMPOSE_ID;

    if pretty_compose {
        current_index = key_to_string_node(
            lookup,
            format_immutable_sampler,
            out,
            key_data,
            current_index,
            indent,
        );
        out.push('+');
        return key_to_string_node(
            lookup,
            format_immutable_sampler,
            out,
            key_data,
            current_index,
            indent,
        );
    }

    out.push_str(name);

    if stores_sampler_data {
        if current_index < key_data.len() {
            let data_index_count = encode_data_size(key_data[current_index]);
            current_index += 1;
            let count = data_index_count.max(0) as usize;
            let end = (current_index + count).min(key_data.len());
            let data_slice = &key_data[current_index..end];

            let mut descriptive_appended = false;
            if data_index_count == 0 {
                out.push_str("(0)");
                descriptive_appended = true;
            } else if data_slice.len() == 2 || data_slice.len() == 3 {
                let s = SamplerDesc::new(
                    data_slice[0] as u32,
                    data_slice[1] as u32,
                    if data_slice.len() == 3 {
                        data_slice[2] as u32
                    } else {
                        0
                    },
                );
                if s.is_immutable() {
                    let info_bits = s.desc >> SamplerDesc::IMMUTABLE_SAMPLER_INFO_SHIFT;
                    let fmt64 = ((s.external_format_msbs as u64) << 32) | (s.format as u64);
                    if let Some(tmp) = format_immutable_sampler(info_bits, fmt64) {
                        if !tmp.is_empty() {
                            out.push('(');
                            out.push_str(&tmp);
                            out.push(')');
                            descriptive_appended = true;
                        }
                    }
                }
            }

            if !descriptive_appended {
                out.push_str(&format_as_base64(data_slice));
            }
            current_index = end;
        }
    }

    if num_children > 0 {
        if multiline {
            out.push_str(":\n");
            indent += 1;
        } else {
            out.push('[');
        }

        for i in 0..num_children {
            if i > 0 {
                out.push_str(", ");
            }
            current_index = key_to_string_node(
                lookup,
                format_immutable_sampler,
                out,
                key_data,
                current_index,
                indent,
            );
        }

        if !multiline {
            out.push(']');
        }
    }

    if multiline && num_children == 0 {
        out.push('\n');
    }

    current_index
}

/// Exact port of `PaintParamsKey::toString`.
pub fn paint_params_key_to_string<L, F>(
    lookup: &L,
    format_immutable_sampler: &F,
    key_data: &[i32],
) -> String
where
    L: SnippetLookup,
    F: Fn(u32, u64) -> Option<String>,
{
    let mut out = String::new();
    let mut current_index = 0usize;
    while current_index < key_data.len() {
        current_index = key_to_string_node(
            lookup,
            format_immutable_sampler,
            &mut out,
            key_data,
            current_index,
            -1,
        );
        out.push(' ');
    }
    if out.is_empty() {
        "(empty)".to_string()
    } else {
        out
    }
}

/// Exact port of `is_block_valid` in `PaintParamsKey.cpp`.
pub fn is_block_valid<L: SnippetLookup>(
    lookup: &L,
    key_data: &[i32],
    current_index: &mut usize,
) -> bool {
    if *current_index >= key_data.len() {
        return false;
    }

    let id = key_data[*current_index];
    *current_index += 1;

    if id >= BUILTIN_CODE_SNIPPET_ID_COUNT as i32
        && !is_skia_known_runtime_effect(id)
        && !lookup.is_user_defined_known_rte(id)
    {
        return false;
    }

    let Some((_, num_children, stores_sampler_data)) = lookup.snippet_info(id) else {
        return false;
    };

    if stores_sampler_data {
        if *current_index >= key_data.len() {
            return false;
        }
        let encoded = key_data[*current_index];
        *current_index += 1;

        if encoded >= 0 || encoded < encode_data_size(EMBEDDED_DATA_SIZE_LIMIT) {
            return false;
        }
        let data_length = encode_data_size(encoded);
        debug_assert!((0..=EMBEDDED_DATA_SIZE_LIMIT).contains(&data_length));
        if *current_index + (data_length as usize) > key_data.len() {
            return false;
        }
        *current_index += data_length as usize;
    }

    for _ in 0..num_children {
        if !is_block_valid(lookup, key_data, current_index) {
            return false;
        }
    }

    true
}

/// Exact port of `PaintParamsKey::isSerializable`.
pub fn is_serializable<L: SnippetLookup>(lookup: &L, key_data: &[i32]) -> bool {
    let mut current_index = 0usize;
    while current_index < key_data.len() {
        if key_data[current_index] >= 0 {
            return false;
        }
        current_index += 1;
        if !is_block_valid(lookup, key_data, &mut current_index) {
            return false;
        }
    }
    true
}

/// Exact port of `PaintParamsKeyBuilder::validateReplacement` checks.
pub fn validate_replacement(
    old_id: i32,
    new_id: i32,
    old_snippet: &ShaderSnippetDesc,
    new_snippet: &ShaderSnippetDesc,
) -> bool {
    if old_id < 0 || old_id >= BUILTIN_CODE_SNIPPET_ID_COUNT as i32 {
        return false;
    }
    if new_id < 0 || new_id >= BUILTIN_CODE_SNIPPET_ID_COUNT as i32 {
        return false;
    }
    if old_snippet.num_children != new_snippet.num_children {
        return false;
    }
    if old_snippet.uniforms.len() != new_snippet.uniforms.len() {
        return false;
    }
    for (ou, nu) in old_snippet.uniforms.iter().zip(new_snippet.uniforms.iter()) {
        if ou.ty != nu.ty || ou.count != nu.count || ou.is_paint_color != nu.is_paint_color {
            return false;
        }
    }
    if old_snippet.textures_and_samplers.len() != new_snippet.textures_and_samplers.len() {
        return false;
    }
    if old_snippet.stores_sampler_desc_data() || new_snippet.stores_sampler_desc_data() {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Layout;

    #[test]
    fn encode_data_size_involution() {
        for s in 0..=EMBEDDED_DATA_SIZE_LIMIT {
            let enc = encode_data_size(s);
            assert!(enc < 0);
            assert_eq!(encode_data_size(enc), s);
        }
    }

    #[test]
    fn key_to_string_and_serializable() {
        let dict = ShaderCodeDictionaryState::new(Layout::Std140, false);
        // [RootSrcColor] Compose [ SolidColor, GaussianColorFilter ] [RootFinalBlend] SrcOver
        let key = vec![
            RootBlockType::SrcColor as i32,
            BuiltInCodeSnippetID::Compose as i32,
            BuiltInCodeSnippetID::SolidColorShader as i32,
            BuiltInCodeSnippetID::GaussianColorFilter as i32,
            RootBlockType::FinalBlend as i32,
            BuiltInCodeSnippetID::FixedBlendSrcOver as i32,
        ];
        assert!(is_serializable(&dict, &key));
        let s = paint_params_key_to_string(&dict, &|_, _| None, &key);
        assert_eq!(s, "SolidColor+GaussianColorFilter SrcOver ");

        // Reject missing root header
        assert!(!is_serializable(&dict, &[BuiltInCodeSnippetID::SolidColorShader as i32]));
        // Empty key formats as "(empty)"
        assert_eq!(paint_params_key_to_string(&dict, &|_, _| None, &[]), "(empty)");
    }

    #[test]
    fn root_node_lifting() {
        let dict = ShaderCodeDictionaryState::new(Layout::Std140, false);
        // LocalMatrix -> CoordNormalize -> HWImageShader (with 0 embedded data)
        let key = vec![
            RootBlockType::SrcColor as i32,
            BuiltInCodeSnippetID::LocalMatrixShader as i32,
            BuiltInCodeSnippetID::CoordNormalizeShader as i32,
            BuiltInCodeSnippetID::HWImageShader as i32,
            encode_data_size(0),
            RootBlockType::FinalBlend as i32,
            BuiltInCodeSnippetID::FixedBlendSrcOver as i32,
        ];
        assert!(is_serializable(&dict, &key));
        let parsed = get_root_nodes(&dict, &key, true, 4, true, false).unwrap();
        let lm = &parsed.roots[parsed.src_color_idx.unwrap()];
        let cn = &lm.children[0];
        // LocalMatrix should be omitted (only used to feed CoordNormalize in VS),
        // and CoordNormalize should be lifted as varying.
        assert_ne!(lm.required_flags & snippet_flags::OMIT_EXPRESSION, 0);
        assert_eq!(lm.required_flags & snippet_flags::LOCAL_COORDS, 0);
        assert_ne!(cn.required_flags & snippet_flags::LIFT_EXPRESSION, 0);
    }

    #[test]
    fn base64_encoding_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
