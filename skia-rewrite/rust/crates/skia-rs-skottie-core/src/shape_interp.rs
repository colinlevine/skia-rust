//! Lottie Bezier shape encoding and decoding
//! (`modules/skottie/src/animator/ShapeKeyframeAnimator.cpp`).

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

/// Decodes a consolidated `ShapeValue` float buffer into Skia path commands,
/// power-reducing cubics with coincident control points to straight lines.
pub fn decode_shape(encoded: &[f32]) -> Vec<ShapeCommand> {
    let vertex_count = encoded.len() / FLOATS_PER_VERTEX;
    if vertex_count == 0 {
        return Vec::new();
    }

    let closed = encoded.last().copied().unwrap_or(0.0) != 0.0;
    let mut cmds = Vec::with_capacity(vertex_count + if closed { 2 } else { 0 });

    cmds.push(ShapeCommand {
        kind: SHAPE_CMD_MOVE_TO,
        c0: [0.0, 0.0],
        c1: [0.0, 0.0],
        p1: [encoded[X_INDEX], encoded[Y_INDEX]],
    });

    let push_segment = |cmds: &mut Vec<ShapeCommand>, from_v: usize, to_v: usize| {
        let fi = FLOATS_PER_VERTEX * from_v;
        let ti = FLOATS_PER_VERTEX * to_v;

        let p0 = [encoded[fi + X_INDEX], encoded[fi + Y_INDEX]];
        let p1 = [encoded[ti + X_INDEX], encoded[ti + Y_INDEX]];
        let c0 = [encoded[fi + OUT_X_INDEX] + p0[0], encoded[fi + OUT_Y_INDEX] + p0[1]];
        let c1 = [encoded[ti + IN_X_INDEX] + p1[0], encoded[ti + IN_Y_INDEX] + p1[1]];

        if c0 == p0 && c1 == p1 {
            cmds.push(ShapeCommand {
                kind: SHAPE_CMD_LINE_TO,
                c0: [0.0, 0.0],
                c1: [0.0, 0.0],
                p1,
            });
        } else {
            cmds.push(ShapeCommand {
                kind: SHAPE_CMD_CUBIC_TO,
                c0,
                c1,
                p1,
            });
        }
    };

    for i in 1..vertex_count {
        push_segment(&mut cmds, i - 1, i);
    }

    if closed {
        push_segment(&mut cmds, vertex_count - 1, 0);
        cmds.push(ShapeCommand {
            kind: SHAPE_CMD_CLOSE,
            c0: [0.0, 0.0],
            c1: [0.0, 0.0],
            p1: [0.0, 0.0],
        });
    }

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
}
