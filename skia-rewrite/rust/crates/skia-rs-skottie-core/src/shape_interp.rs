//! Lottie Bezier shape encoding, interpolation, and decoding
//! (`modules/skottie/src/animator/ShapeKeyframeAnimator.cpp`).

use crate::keyframe::{lerp_vector, lerp_vector_scalar};
#[cfg(target_arch = "x86_64")]
use crate::keyframe::lerp_vector_avx2;

pub const X_INDEX: usize = 0;
pub const Y_INDEX: usize = 1;
pub const IN_X_INDEX: usize = 2;
pub const IN_Y_INDEX: usize = 3;
pub const OUT_X_INDEX: usize = 4;
pub const OUT_Y_INDEX: usize = 5;
pub const FLOATS_PER_VERTEX: usize = 6;

/// Number of floats required to encode `vertex_count` vertices plus the trailing
/// `closed` flag.
#[inline]
pub const fn shape_encoding_len(vertex_count: usize) -> usize {
    vertex_count * FLOATS_PER_VERTEX + 1
}

/// Scalar reference bulk interpolation for encoded Lottie `ShapeValue` float buffers
/// (`6 * vertex_count + 1` floats).
#[inline]
pub fn lerp_shape_vertices_scalar(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    lerp_vector_scalar(v0, v1, weight, is_constant, dst)
}

/// Safe AVX2 8-wide bulk interpolation for encoded Lottie `ShapeValue` float buffers,
/// 100% bit-exact with [`lerp_shape_vertices_scalar`].
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
pub fn lerp_shape_vertices_avx2(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    lerp_vector_avx2(v0, v1, weight, is_constant, dst)
}

/// Bulk interpolation for encoded Lottie `ShapeValue` float buffers.
#[inline]
pub fn lerp_shape_vertices(
    v0: &[f32],
    v1: &[f32],
    weight: f32,
    is_constant: bool,
    dst: &mut [f32],
) -> bool {
    lerp_vector(v0, v1, weight, is_constant, dst)
}

/// Decoded path verb produced from a Lottie `ShapeValue` float buffer.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeCommand {
    /// `0` = moveTo (`p1`), `1` = lineTo (`p1`), `2` = cubicTo (`c0, c1, p1`), `3` = close.
    pub kind: u8,
    pub c0: [f32; 2],
    pub c1: [f32; 2],
    pub p1: [f32; 2],
}

pub const SHAPE_CMD_MOVE_TO: u8 = 0;
pub const SHAPE_CMD_LINE_TO: u8 = 1;
pub const SHAPE_CMD_CUBIC_TO: u8 = 2;
pub const SHAPE_CMD_CLOSE: u8 = 3;

#[inline(always)]
fn segment_cmd(from: &[f32; FLOATS_PER_VERTEX], to: &[f32; FLOATS_PER_VERTEX]) -> ShapeCommand {
    let p0 = [from[X_INDEX], from[Y_INDEX]];
    let p1 = [to[X_INDEX], to[Y_INDEX]];
    let c0 = [from[OUT_X_INDEX] + p0[0], from[OUT_Y_INDEX] + p0[1]];
    let c1 = [to[IN_X_INDEX] + p1[0], to[IN_Y_INDEX] + p1[1]];
    if c0 == p0 && c1 == p1 {
        ShapeCommand {
            kind: SHAPE_CMD_LINE_TO,
            c0: [0.0, 0.0],
            c1: [0.0, 0.0],
            p1,
        }
    } else {
        ShapeCommand {
            kind: SHAPE_CMD_CUBIC_TO,
            c0,
            c1,
            p1,
        }
    }
}

/// Zero-allocation streaming decoder for a consolidated `ShapeValue` float buffer,
/// power-reducing cubics with coincident control points to straight lines.
#[inline]
pub fn decode_shape_with(encoded: &[f32], mut emit: impl FnMut(ShapeCommand)) {
    let (verts, _) = encoded.as_chunks::<FLOATS_PER_VERTEX>();
    if verts.is_empty() {
        return;
    }

    let closed = encoded.last().copied().unwrap_or(0.0) != 0.0;

    emit(ShapeCommand {
        kind: SHAPE_CMD_MOVE_TO,
        c0: [0.0, 0.0],
        c1: [0.0, 0.0],
        p1: [verts[0][X_INDEX], verts[0][Y_INDEX]],
    });

    for w in verts.windows(2) {
        emit(segment_cmd(&w[0], &w[1]));
    }

    if closed {
        emit(segment_cmd(&verts[verts.len() - 1], &verts[0]));
        emit(ShapeCommand {
            kind: SHAPE_CMD_CLOSE,
            c0: [0.0, 0.0],
            c1: [0.0, 0.0],
            p1: [0.0, 0.0],
        });
    }
}

/// Zero-allocation batch decoder writing commands into `out` and returning the
/// number of commands written (clamped to `out.len()`).
pub fn decode_shape_into(encoded: &[f32], out: &mut [ShapeCommand]) -> usize {
    let mut n = 0usize;
    decode_shape_with(encoded, |cmd| {
        if n < out.len() {
            out[n] = cmd;
            n += 1;
        }
    });
    n
}

/// Decodes a consolidated `ShapeValue` float buffer into Skia path commands,
/// power-reducing cubics with coincident control points to straight lines.
pub fn decode_shape(encoded: &[f32]) -> Vec<ShapeCommand> {
    let vertex_count = encoded.len() / FLOATS_PER_VERTEX;
    if vertex_count == 0 {
        return Vec::new();
    }
    let closed = encoded.last().copied().unwrap_or(0.0) != 0.0;
    let mut cmds = Vec::with_capacity(vertex_count + if closed { 2 } else { 0 });
    decode_shape_with(encoded, |cmd| cmds.push(cmd));
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_shape_decode_line_reduction_and_close() {
        // Two vertices with zero tangents, closed
        let encoded = [
            0.0, 0.0, 0.0, 0.0, 0.0, 0.0, // v0
            10.0, 20.0, 0.0, 0.0, 0.0, 0.0, // v1
            1.0, // closed
        ];
        assert_eq!(encoded.len(), shape_encoding_len(2));
        let cmds = decode_shape(&encoded);
        assert_eq!(cmds.len(), 4);
        assert_eq!(cmds[0].kind, SHAPE_CMD_MOVE_TO);
        assert_eq!(cmds[0].p1, [0.0, 0.0]);
        assert_eq!(cmds[1].kind, SHAPE_CMD_LINE_TO);
        assert_eq!(cmds[1].p1, [10.0, 20.0]);
        assert_eq!(cmds[2].kind, SHAPE_CMD_LINE_TO);
        assert_eq!(cmds[2].p1, [0.0, 0.0]);
        assert_eq!(cmds[3].kind, SHAPE_CMD_CLOSE);
    }

    #[test]
    fn test_shape_decode_cubic() {
        let encoded = [
            0.0, 0.0, 0.0, 0.0, 5.0, 0.0, // v0 out=(5,0)
            10.0, 10.0, 0.0, -5.0, 0.0, 0.0, // v1 in=(0,-5)
            0.0, // open
        ];
        let cmds = decode_shape(&encoded);
        assert_eq!(cmds.len(), 2);
        assert_eq!(cmds[1].kind, SHAPE_CMD_CUBIC_TO);
        assert_eq!(cmds[1].c0, [5.0, 0.0]);
        assert_eq!(cmds[1].c1, [10.0, 5.0]);
        assert_eq!(cmds[1].p1, [10.0, 10.0]);
    }

    #[test]
    fn test_decode_shape_into_matches_decode_shape() {
        for vc in 0..=11 {
            for &closed in &[0.0_f32, 1.0_f32] {
                let mut enc = Vec::with_capacity(shape_encoding_len(vc));
                for v in 0..vc {
                    let f = v as f32;
                    let tangent = if v % 2 == 0 { 0.0 } else { f * 1.5 };
                    enc.extend_from_slice(&[f * 10.0, f * -5.0, -tangent, tangent, tangent, -tangent]);
                }
                enc.push(closed);

                let expected = decode_shape(&enc);
                let mut buf = vec![
                    ShapeCommand {
                        kind: 255,
                        c0: [0.0; 2],
                        c1: [0.0; 2],
                        p1: [0.0; 2],
                    };
                    vc + 2
                ];
                let written = decode_shape_into(&enc, &mut buf);
                assert_eq!(written, expected.len());
                assert_eq!(&buf[..written], expected.as_slice());
            }
        }
    }

    #[test]
    fn test_lerp_shape_vertices_bit_exact() {
        for vc in 0..=11 {
            let len = shape_encoding_len(vc);
            let v0: Vec<f32> = (0..len).map(|i| (i as f32) * 0.75 - 12.5).collect();
            let v1: Vec<f32> = (0..len).map(|i| (i as f32) * -1.25 + 33.125).collect();
            for &w in &[-0.25_f32, 0.0, 0.33333334, 0.5, 1.0, 1.25] {
                let mut ds = vec![0.0_f32; len];
                let mut dv = vec![0.0_f32; len];
                let cs = lerp_shape_vertices_scalar(&v0, &v1, w, false, &mut ds);
                let cv = lerp_shape_vertices(&v0, &v1, w, false, &mut dv);
                assert_eq!(cs, cv);
                for i in 0..len {
                    assert_eq!(ds[i].to_bits(), dv[i].to_bits());
                }
            }
        }
    }
}
