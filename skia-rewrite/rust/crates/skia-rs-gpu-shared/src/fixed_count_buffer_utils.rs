//! Safe Rust port of `src/gpu/tessellate/FixedCountBufferUtils.cpp` and
//! `src/gpu/tessellate/FixedCountBufferUtils.h`.

use crate::tessellation::{
    num_curve_triangles_at_resolve_level, MAX_PARAMETRIC_SEGMENTS, MAX_RESOLVE_LEVEL,
};

#[inline]
const fn prev_log2(value: u32) -> i32 {
    debug_assert!(value != 0);
    32 - (value >> 1).leading_zeros() as i32
}

// ============================================================================
// Curves
// ============================================================================

pub const fn curves_prealloc_count(total_combined_path_verb_cnt: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 2;
    let c = if total_combined_path_verb_cnt < MAX_VERB_COUNT {
        total_combined_path_verb_cnt
    } else {
        MAX_VERB_COUNT
    };
    c + (c + 3) / 2
}

pub const fn curves_vertex_buffer_vertex_count() -> usize {
    (MAX_PARAMETRIC_SEGMENTS as usize) + 1
}

pub const fn curves_vertex_buffer_stride() -> usize {
    2 * core::mem::size_of::<f32>()
}

pub const fn curves_vertex_buffer_size() -> usize {
    curves_vertex_buffer_vertex_count() * curves_vertex_buffer_stride()
}

pub const fn curves_index_buffer_size() -> usize {
    (num_curve_triangles_at_resolve_level(MAX_RESOLVE_LEVEL) as usize)
        * 3
        * core::mem::size_of::<u16>()
}

/// Writes middle-out curve vertices (`[resolve_level, idx]` float pairs) into `out`.
/// `buffer_size` is in bytes (matching `FixedCountCurves::WriteVertexBuffer`).
/// Returns the number of `f32` values written (`vertex_count * 2`).
pub fn write_curves_vertex_buffer(out: &mut [f32], buffer_size: usize) -> usize {
    let point_size = 2 * core::mem::size_of::<f32>();
    debug_assert!(buffer_size >= point_size * 2);
    let vertex_count = (buffer_size / point_size) as i32;
    debug_assert!(vertex_count > 3);
    debug_assert!(out.len() >= (vertex_count as usize) * 2);

    let mut pos = 0usize;
    // Resolve level 0: endpoints 0 and 1.
    out[pos] = 0.0;
    out[pos + 1] = 0.0;
    pos += 2;
    out[pos] = 0.0;
    out[pos + 1] = 1.0;
    pos += 2;

    // Resolve levels 1..=max_resolve_level
    let max_resolve_level = prev_log2((vertex_count - 1) as u32);
    debug_assert!((1 << max_resolve_level) + 1 == vertex_count);
    for resolve_level in 1..=max_resolve_level {
        let num_segments = 1 << resolve_level;
        let mut i = 1;
        while i < num_segments {
            out[pos] = resolve_level as f32;
            out[pos + 1] = i as f32;
            pos += 2;
            i += 2;
        }
    }

    debug_assert_eq!(pos, (vertex_count as usize) * 2);
    pos
}

/// Core middle-out curve triangulation index buffer generator matching
/// `write_curve_index_buffer_base_index`. Returns the number of `u16` indices written.
pub fn write_curve_index_buffer_base_index(
    out: &mut [u16],
    buffer_size: usize,
    base_index: u16,
) -> usize {
    let triangle_count = buffer_size / (core::mem::size_of::<u16>() * 3);
    debug_assert!(triangle_count >= 1);
    debug_assert!(out.len() >= triangle_count * 3);

    let mut index_data: Vec<[u16; 3]> = Vec::with_capacity(triangle_count);

    // Resolve level 1: single triangle at T=[0, 1/2, 1].
    index_data.push([base_index, base_index + 2, base_index + 1]);
    let mut neighbor_idx = 0usize;

    // Resolve levels 2..=max_resolve_level
    let max_resolve_level = prev_log2((triangle_count + 1) as u32);
    let mut next_index = base_index + 3;
    debug_assert_eq!(
        num_curve_triangles_at_resolve_level(max_resolve_level) as usize,
        triangle_count
    );

    for resolve_level in 2..=max_resolve_level {
        let first_triangle_in_current = index_data.len();
        let num_outer_triangles = 1usize << (resolve_level - 1);
        debug_assert!(num_outer_triangles % 2 == 0);
        let num_pairs = num_outer_triangles >> 1;
        for _ in 0..num_pairs {
            let nb = index_data[neighbor_idx];
            // First triangle shares the left edge of neighbor.
            index_data.push([nb[0], next_index, nb[1]]);
            next_index += 1;
            // Second triangle shares the right edge of neighbor.
            index_data.push([nb[1], next_index, nb[2]]);
            next_index += 1;
            neighbor_idx += 1;
        }
        debug_assert_eq!(neighbor_idx, first_triangle_in_current);
    }

    debug_assert_eq!(index_data.len(), triangle_count);
    debug_assert_eq!(next_index as usize, (base_index as usize) + triangle_count + 2);

    let mut pos = 0usize;
    for tri in &index_data {
        out[pos] = tri[0];
        out[pos + 1] = tri[1];
        out[pos + 2] = tri[2];
        pos += 3;
    }
    pos
}

/// Exact port of `FixedCountCurves::WriteIndexBuffer`.
pub fn write_curves_index_buffer(out: &mut [u16], buffer_size: usize) -> usize {
    write_curve_index_buffer_base_index(out, buffer_size, 0)
}

// ============================================================================
// Wedges
// ============================================================================

pub const fn wedges_prealloc_count(total_combined_path_verb_cnt: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 3;
    let c = if total_combined_path_verb_cnt < MAX_VERB_COUNT {
        total_combined_path_verb_cnt
    } else {
        MAX_VERB_COUNT
    };
    (c * 5 + 3) / 4
}

pub const fn wedges_vertex_buffer_vertex_count() -> usize {
    (MAX_PARAMETRIC_SEGMENTS as usize) + 2
}

pub const fn wedges_vertex_buffer_size() -> usize {
    wedges_vertex_buffer_vertex_count() * 2 * core::mem::size_of::<f32>()
}

pub const fn wedges_index_buffer_size() -> usize {
    ((num_curve_triangles_at_resolve_level(MAX_RESOLVE_LEVEL) as usize) + 1)
        * 3
        * core::mem::size_of::<u16>()
}

/// Exact port of `FixedCountWedges::WriteVertexBuffer`.
/// Returns number of `f32` values written.
pub fn write_wedges_vertex_buffer(out: &mut [f32], buffer_size: usize) -> usize {
    let point_size = 2 * core::mem::size_of::<f32>();
    debug_assert!(buffer_size >= point_size);
    // Fan point: (-1.0, -1.0)
    out[0] = -1.0;
    out[1] = -1.0;
    2 + write_curves_vertex_buffer(&mut out[2..], buffer_size - point_size)
}

/// Exact port of `FixedCountWedges::WriteIndexBuffer`.
/// Returns number of `u16` indices written.
pub fn write_wedges_index_buffer(out: &mut [u16], buffer_size: usize) -> usize {
    let tri_bytes = 3 * core::mem::size_of::<u16>();
    debug_assert!(buffer_size >= tri_bytes);
    // Fan triangle: (0, 1, 2)
    out[0] = 0;
    out[1] = 1;
    out[2] = 2;
    3 + write_curve_index_buffer_base_index(&mut out[3..], buffer_size - tri_bytes, 1)
}

// ============================================================================
// Strokes
// ============================================================================

pub const STROKES_MAX_EDGES: i32 = (1 << 14) - 1;
pub const STROKES_MAX_EDGES_NO_VERTEX_IDS: i32 = 1024;

pub const fn strokes_prealloc_count(total_combined_path_verb_cnt: i32) -> i32 {
    const MAX_VERB_COUNT: i32 = i32::MAX >> 2;
    let c = if total_combined_path_verb_cnt < MAX_VERB_COUNT {
        total_combined_path_verb_cnt
    } else {
        MAX_VERB_COUNT
    };
    (c * 2) + 8
}

pub const fn strokes_vertex_buffer_size() -> usize {
    2 * (STROKES_MAX_EDGES_NO_VERTEX_IDS as usize) * core::mem::size_of::<f32>()
}

/// Exact port of `FixedCountStrokes::WriteVertexBuffer`.
/// Returns number of `f32` values written (`edge_count * 2`).
pub fn write_strokes_vertex_buffer(out: &mut [f32], buffer_size: usize) -> usize {
    let edge_count = buffer_size / (core::mem::size_of::<f32>() * 2);
    debug_assert!(out.len() >= edge_count * 2);
    for i in 0..edge_count {
        out[2 * i] = i as f32;
        out[2 * i + 1] = -(i as f32);
    }
    edge_count * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_vertex_and_index_buffers() {
        let v_bytes = curves_vertex_buffer_size();
        assert_eq!(v_bytes, 33 * 8);
        let mut verts = vec![0.0f32; v_bytes / 4];
        let written = write_curves_vertex_buffer(&mut verts, v_bytes);
        assert_eq!(written, 66);
        // Resolve level 0: (0,0), (0,1); level 1: (1,1); level 2: (2,1), (2,3)
        assert_eq!(&verts[0..10], &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 2.0, 1.0, 2.0, 3.0]);

        let i_bytes = curves_index_buffer_size();
        assert_eq!(i_bytes, 31 * 3 * 2);
        let mut indices = vec![0u16; i_bytes / 2];
        let i_written = write_curves_index_buffer(&mut indices, i_bytes);
        assert_eq!(i_written, 93);
        // Level 1: [0, 2, 1]; Level 2: [0, 3, 2], [2, 4, 1]
        assert_eq!(&indices[0..9], &[0, 2, 1, 0, 3, 2, 2, 4, 1]);
    }

    #[test]
    fn wedges_and_strokes_buffers() {
        let wv_bytes = wedges_vertex_buffer_size();
        let mut wv = vec![0.0f32; wv_bytes / 4];
        assert_eq!(write_wedges_vertex_buffer(&mut wv, wv_bytes), 68);
        assert_eq!(&wv[0..6], &[-1.0, -1.0, 0.0, 0.0, 0.0, 1.0]);

        let wi_bytes = wedges_index_buffer_size();
        let mut wi = vec![0u16; wi_bytes / 2];
        assert_eq!(write_wedges_index_buffer(&mut wi, wi_bytes), 96);
        assert_eq!(&wi[0..6], &[0, 1, 2, 1, 3, 2]);

        let sv_bytes = strokes_vertex_buffer_size();
        let mut sv = vec![0.0f32; sv_bytes / 4];
        assert_eq!(write_strokes_vertex_buffer(&mut sv, sv_bytes), 2048);
        assert_eq!(&sv[0..6], &[0.0, -0.0, 1.0, -1.0, 2.0, -2.0]);
    }
}
