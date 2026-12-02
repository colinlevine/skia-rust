//! Pure safe Rust ports of Graphite's `VerticesRenderStep.cpp` and `MeshRenderStep.cpp`.

use skia_rs_geometry::vert_state::{
    step_triangle_fan, step_triangle_fan_indexed, step_triangle_strip,
    step_triangle_strip_indexed, step_triangles, step_triangles_indexed, VertStep,
};

use crate::types::{MeshAttrType, MeshMode, RenderStepId, VertexMode};

/// Exact port of `variant_id(bool hasColor, bool hasTexCoords)` in `VerticesRenderStep.cpp`.
#[inline]
pub const fn vertices_variant_id(has_color: bool, has_tex_coords: bool) -> RenderStepId {
    match (has_color, has_tex_coords) {
        (true, true) => RenderStepId::VerticesPosColorTexCoords,
        (true, false) => RenderStepId::VerticesPosColor,
        (false, true) => RenderStepId::VerticesPosTexCoords,
        (false, false) => RenderStepId::VerticesPos,
    }
}

/// Exact attribute table index `2 * hasTexCoords + hasColor` from `VerticesRenderStep.cpp`.
#[inline]
pub const fn vertices_attr_table_index(has_color: bool, has_tex_coords: bool) -> usize {
    2 * (has_tex_coords as usize) + (has_color as usize)
}

#[inline]
fn next_vert_step(
    mode: VertexMode,
    curr_index: i32,
    vertex_count: i32,
    indices: Option<&[u16]>,
) -> Option<VertStep> {
    match (mode, indices) {
        (VertexMode::Triangles, None) => step_triangles(curr_index, vertex_count),
        (VertexMode::Triangles, Some(idx)) => step_triangles_indexed(curr_index, idx),
        (VertexMode::TriangleStrip, None) => step_triangle_strip(curr_index, vertex_count),
        (VertexMode::TriangleStrip, Some(idx)) => step_triangle_strip_indexed(curr_index, idx),
        (VertexMode::TriangleFan, None) => step_triangle_fan(curr_index, vertex_count),
        (VertexMode::TriangleFan, Some(idx)) => step_triangle_fan_indexed(curr_index, idx),
    }
}

/// Packed output buffer + vertex count emitted by `VerticesRenderStep::writeVertices` or
/// `MeshRenderStep::writeVertices`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmittedVertices {
    pub bytes: Vec<u8>,
    pub vertex_count: usize,
}

/// Exact port of `VerticesRenderStep::writeVertices`.
/// Packs triangle triples with layout: `position (f32x2), [color (u32)], [texCoords (f32x2)], ssboIndex (u32)`.
#[allow(clippy::too_many_arguments)]
pub fn emit_vertices_render_step(
    mode: VertexMode,
    has_color: bool,
    has_tex_coords: bool,
    positions: &[[f32; 2]],
    indices: Option<&[u16]>,
    colors: Option<&[u32]>,
    tex_coords: Option<&[[f32; 2]]>,
    ssbo_index: u32,
) -> EmittedVertices {
    let stride = 8
        + if has_color { 4 } else { 0 }
        + if has_tex_coords { 8 } else { 0 }
        + 4;
    let reserve_verts = indices.map_or(positions.len(), |idx| idx.len());
    let mut bytes = Vec::with_capacity(reserve_verts * stride);
    let mut out_verts = 0usize;

    let v_count = positions.len() as i32;
    let mut curr_index = 0i32;

    while let Some(step) = next_vert_step(mode, curr_index, v_count, indices) {
        curr_index = step.next_index;
        for vi in [step.f0 as usize, step.f1 as usize, step.f2 as usize] {
            let p = positions[vi];
            bytes.extend_from_slice(&p[0].to_ne_bytes());
            bytes.extend_from_slice(&p[1].to_ne_bytes());
            if has_color {
                let c = colors.map_or(0u32, |cs| cs[vi]);
                bytes.extend_from_slice(&c.to_ne_bytes());
            }
            if has_tex_coords {
                let tc = tex_coords.map_or([0.0_f32, 0.0_f32], |tcs| tcs[vi]);
                bytes.extend_from_slice(&tc[0].to_ne_bytes());
                bytes.extend_from_slice(&tc[1].to_ne_bytes());
            }
            bytes.extend_from_slice(&ssbo_index.to_ne_bytes());
            out_verts += 1;
        }
    }

    EmittedVertices {
        bytes,
        vertex_count: out_verts,
    }
}

/// Exact port of `vertex_mode(SkMesh::Mode)` in `MeshRenderStep.cpp`.
#[inline]
pub const fn mesh_vertex_mode(mode: MeshMode) -> VertexMode {
    match mode {
        MeshMode::Triangles => VertexMode::Triangles,
        MeshMode::TriangleStrip => VertexMode::TriangleStrip,
    }
}

/// Exact port of `MeshRenderStep::appendDataStride`.
pub fn mesh_append_data_stride(base_append_stride: usize, attr_types: &[MeshAttrType]) -> usize {
    let mut stride = base_append_stride;
    for &ty in attr_types {
        stride += ty.size_align4();
    }
    stride
}

/// Attribute slice layout for `MeshRenderStep::writeVertices`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MeshAttrSlice {
    pub offset: usize,
    pub byte_size: usize,
}

/// Exact port of `MeshRenderStep::writeVertices`.
/// Packs triangle triples with layout: `ssboIndex (u32), attr[0], attr[1], ...`.
#[allow(clippy::too_many_arguments)]
pub fn emit_mesh_render_step(
    mode: MeshMode,
    vertex_data: &[u8],
    vertex_stride: usize,
    vertex_count: usize,
    indices: Option<&[u16]>,
    attrs: &[MeshAttrSlice],
    ssbo_index: u32,
) -> EmittedVertices {
    let out_stride: usize = 4 + attrs.iter().map(|a| a.byte_size).sum::<usize>();
    let reserve_verts = indices.map_or(vertex_count, |idx| idx.len());
    let mut bytes = Vec::with_capacity(reserve_verts * out_stride);
    let mut out_verts = 0usize;

    let v_mode = mesh_vertex_mode(mode);
    let v_count = vertex_count as i32;
    let mut curr_index = 0i32;

    while let Some(step) = next_vert_step(v_mode, curr_index, v_count, indices) {
        curr_index = step.next_index;
        for vi in [step.f0 as usize, step.f1 as usize, step.f2 as usize] {
            let base = vi * vertex_stride;
            bytes.extend_from_slice(&ssbo_index.to_ne_bytes());
            for a in attrs {
                let start = base + a.offset;
                let end = start + a.byte_size;
                bytes.extend_from_slice(&vertex_data[start..end]);
            }
            out_verts += 1;
        }
    }

    EmittedVertices {
        bytes,
        vertex_count: out_verts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertices_strip_emission() {
        let positions = [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0], [10.0, 10.0]];
        let colors = [0xff0000ffu32, 0xff00ff00, 0xffff0000, 0xffffffff];
        let out = emit_vertices_render_step(
            VertexMode::TriangleStrip,
            true,
            false,
            &positions,
            None,
            Some(&colors),
            None,
            7,
        );
        // 4 strip verts -> 2 triangles -> 6 output verts, 16 bytes each (pos:8 + color:4 + ssbo:4)
        assert_eq!(out.vertex_count, 6);
        assert_eq!(out.bytes.len(), 6 * 16);
    }

    #[test]
    fn mesh_indexed_emission_and_stride() {
        let stride = mesh_append_data_stride(4, &[MeshAttrType::Float2, MeshAttrType::UByte4Unorm]);
        assert_eq!(stride, 16);

        // 3 vertices, each 12 bytes (f32x2 + u32)
        let mut vb = Vec::new();
        for i in 0..3u32 {
            vb.extend_from_slice(&(i as f32).to_ne_bytes());
            vb.extend_from_slice(&((i * 2) as f32).to_ne_bytes());
            vb.extend_from_slice(&(0x11223344u32 + i).to_ne_bytes());
        }
        let attrs = [
            MeshAttrSlice { offset: 0, byte_size: 8 },
            MeshAttrSlice { offset: 8, byte_size: 4 },
        ];
        let idx = [0u16, 2, 1];
        let out = emit_mesh_render_step(MeshMode::Triangles, &vb, 12, 3, Some(&idx), &attrs, 99);
        assert_eq!(out.vertex_count, 3);
        assert_eq!(out.bytes.len(), 3 * 16);
        // Verify ssboIndex at start of first vertex
        assert_eq!(u32::from_ne_bytes(out.bytes[0..4].try_into().unwrap()), 99);
    }
}
