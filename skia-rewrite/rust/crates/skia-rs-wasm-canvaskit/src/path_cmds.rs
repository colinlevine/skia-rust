//! CanvasKit path command parsing/serialization, raw verb/point/weight validation,
//! contour pos/tan packing, stroke options, and vertices buffer calculations
//! (`canvaskit_bindings.cpp`).

/// CanvasKit path command verb IDs matching `canvaskit_bindings.cpp`.
pub const VERB_MOVE: i32 = 0;
pub const VERB_LINE: i32 = 1;
pub const VERB_QUAD: i32 = 2;
pub const VERB_CONIC: i32 = 3;
pub const VERB_CUBIC: i32 = 4;
pub const VERB_CLOSE: i32 = 5;

/// A single decoded CanvasKit path command.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCommand {
    Move { x: f32, y: f32 },
    Line { x: f32, y: f32 },
    Quad { x1: f32, y1: f32, x2: f32, y2: f32 },
    Conic {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        w: f32,
    },
    Cubic {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
    },
    Close,
}

/// Errors produced when parsing a CanvasKit float command array.
#[derive(Debug, Clone, PartialEq)]
pub enum PathCmdError {
    NotEnoughArgs {
        verb: i32,
        needed: usize,
        remaining: usize,
    },
    UnknownCommand {
        raw_value: f32,
    },
}

/// Parses a flat `Float32Array` command stream into typed `PathCommand`s,
/// matching `MakePathFromCmds` in `canvaskit_bindings.cpp`.
pub fn parse_path_cmds(cmds: &[f32]) -> Result<Vec<PathCommand>, PathCmdError> {
    let mut out = Vec::new();
    let num_cmds = cmds.len();
    let mut i = 0usize;

    while i < num_cmds {
        let raw_verb = cmds[i];
        i += 1;
        let verb = raw_verb.floor() as i32;
        let remaining = num_cmds - i;
        match verb {
            VERB_MOVE => {
                if remaining < 2 {
                    return Err(PathCmdError::NotEnoughArgs {
                        verb,
                        needed: 2,
                        remaining,
                    });
                }
                out.push(PathCommand::Move {
                    x: cmds[i],
                    y: cmds[i + 1],
                });
                i += 2;
            }
            VERB_LINE => {
                if remaining < 2 {
                    return Err(PathCmdError::NotEnoughArgs {
                        verb,
                        needed: 2,
                        remaining,
                    });
                }
                out.push(PathCommand::Line {
                    x: cmds[i],
                    y: cmds[i + 1],
                });
                i += 2;
            }
            VERB_QUAD => {
                if remaining < 4 {
                    return Err(PathCmdError::NotEnoughArgs {
                        verb,
                        needed: 4,
                        remaining,
                    });
                }
                out.push(PathCommand::Quad {
                    x1: cmds[i],
                    y1: cmds[i + 1],
                    x2: cmds[i + 2],
                    y2: cmds[i + 3],
                });
                i += 4;
            }
            VERB_CONIC => {
                if remaining < 5 {
                    return Err(PathCmdError::NotEnoughArgs {
                        verb,
                        needed: 5,
                        remaining,
                    });
                }
                out.push(PathCommand::Conic {
                    x1: cmds[i],
                    y1: cmds[i + 1],
                    x2: cmds[i + 2],
                    y2: cmds[i + 3],
                    w: cmds[i + 4],
                });
                i += 5;
            }
            VERB_CUBIC => {
                if remaining < 6 {
                    return Err(PathCmdError::NotEnoughArgs {
                        verb,
                        needed: 6,
                        remaining,
                    });
                }
                out.push(PathCommand::Cubic {
                    x1: cmds[i],
                    y1: cmds[i + 1],
                    x2: cmds[i + 2],
                    y2: cmds[i + 3],
                    x3: cmds[i + 4],
                    y3: cmds[i + 5],
                });
                i += 6;
            }
            VERB_CLOSE => {
                out.push(PathCommand::Close);
            }
            _ => {
                return Err(PathCmdError::UnknownCommand {
                    raw_value: raw_verb,
                });
            }
        }
    }
    Ok(out)
}

/// Appends a single `PathCommand` into a CanvasKit float command buffer,
/// matching `ToCmds` in `canvaskit_bindings.cpp`.
pub fn push_path_cmd(out: &mut Vec<f32>, cmd: PathCommand) {
    match cmd {
        PathCommand::Move { x, y } => out.extend_from_slice(&[VERB_MOVE as f32, x, y]),
        PathCommand::Line { x, y } => out.extend_from_slice(&[VERB_LINE as f32, x, y]),
        PathCommand::Quad { x1, y1, x2, y2 } => {
            out.extend_from_slice(&[VERB_QUAD as f32, x1, y1, x2, y2])
        }
        PathCommand::Conic { x1, y1, x2, y2, w } => {
            out.extend_from_slice(&[VERB_CONIC as f32, x1, y1, x2, y2, w])
        }
        PathCommand::Cubic {
            x1,
            y1,
            x2,
            y2,
            x3,
            y3,
        } => out.extend_from_slice(&[VERB_CUBIC as f32, x1, y1, x2, y2, x3, y3]),
        PathCommand::Close => out.push(VERB_CLOSE as f32),
    }
}

/// Serializes a slice of `PathCommand`s into CanvasKit's flat `Float32Array` command format.
pub fn serialize_path_cmds(cmds: &[PathCommand]) -> Vec<f32> {
    let mut out = Vec::with_capacity(cmds.len() * 3);
    for &cmd in cmds {
        push_path_cmd(&mut out, cmd);
    }
    out
}

/// Converts raw Skia verb/point/weight streams (`SkPathVerb` values 0..=5, xy pairs, weights)
/// directly into CanvasKit's flat `Float32Array` command representation (`ToCmds`).
pub fn verbs_points_weights_to_cmds(
    verbs: &[u8],
    points_xy: &[f32],
    weights: &[f32],
) -> Option<Vec<f32>> {
    let num_pts = points_xy.len() / 2;
    let mut pt_idx = 0usize;
    let mut wt_idx = 0usize;
    let mut out = Vec::with_capacity(verbs.len() * 3);

    for &v in verbs {
        match v as i32 {
            VERB_MOVE => {
                if pt_idx >= num_pts {
                    return None;
                }
                let p = pt_idx * 2;
                out.extend_from_slice(&[VERB_MOVE as f32, points_xy[p], points_xy[p + 1]]);
                pt_idx += 1;
            }
            VERB_LINE => {
                if pt_idx >= num_pts {
                    return None;
                }
                let p = pt_idx * 2;
                out.extend_from_slice(&[VERB_LINE as f32, points_xy[p], points_xy[p + 1]]);
                pt_idx += 1;
            }
            VERB_QUAD => {
                if pt_idx + 1 >= num_pts {
                    return None;
                }
                let p = pt_idx * 2;
                out.extend_from_slice(&[
                    VERB_QUAD as f32,
                    points_xy[p],
                    points_xy[p + 1],
                    points_xy[p + 2],
                    points_xy[p + 3],
                ]);
                pt_idx += 2;
            }
            VERB_CONIC => {
                if pt_idx + 1 >= num_pts || wt_idx >= weights.len() {
                    return None;
                }
                let p = pt_idx * 2;
                out.extend_from_slice(&[
                    VERB_CONIC as f32,
                    points_xy[p],
                    points_xy[p + 1],
                    points_xy[p + 2],
                    points_xy[p + 3],
                    weights[wt_idx],
                ]);
                pt_idx += 2;
                wt_idx += 1;
            }
            VERB_CUBIC => {
                if pt_idx + 2 >= num_pts {
                    return None;
                }
                let p = pt_idx * 2;
                out.extend_from_slice(&[
                    VERB_CUBIC as f32,
                    points_xy[p],
                    points_xy[p + 1],
                    points_xy[p + 2],
                    points_xy[p + 3],
                    points_xy[p + 4],
                    points_xy[p + 5],
                ]);
                pt_idx += 3;
            }
            VERB_CLOSE => {
                out.push(VERB_CLOSE as f32);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// Validates verb, point, and weight counts for `MakePathFromVerbsPointsWeights` /
/// `PathAddVerbsPointsWeights`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawPathCounts {
    pub required_points: usize,
    pub required_weights: usize,
    pub valid: bool,
}

pub fn validate_verbs_points_weights(
    verbs: &[u8],
    num_pts: usize,
    num_wts: usize,
) -> RawPathCounts {
    let mut req_pts = 0usize;
    let mut req_wts = 0usize;
    for &v in verbs {
        match v as i32 {
            VERB_MOVE | VERB_LINE => req_pts += 1,
            VERB_QUAD => req_pts += 2,
            VERB_CONIC => {
                req_pts += 2;
                req_wts += 1;
            }
            VERB_CUBIC => req_pts += 3,
            VERB_CLOSE => {}
            _ => {
                return RawPathCounts {
                    required_points: req_pts,
                    required_weights: req_wts,
                    valid: false,
                };
            }
        }
    }
    RawPathCounts {
        required_points: req_pts,
        required_weights: req_wts,
        valid: req_pts == num_pts && req_wts == num_wts,
    }
}

/// Packs contour measure `(pos.x, pos.y, tan.x, tan.y)` into the 4-float output buffer.
pub const fn pack_pos_tan(pos_x: f32, pos_y: f32, tan_x: f32, tan_y: f32) -> [f32; 4] {
    [pos_x, pos_y, tan_x, tan_y]
}

/// Validates `SkVertices::Builder` parameters (vertex count, index count, flags).
pub const VERTICES_HAS_COLORS_FLAG: u32 = 1 << 0;
pub const VERTICES_HAS_TEX_COORDS_FLAG: u32 = 1 << 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerticesBufferPlan {
    pub positions_floats: usize,
    pub tex_coords_floats: usize,
    pub colors_u32: usize,
    pub indices_u16: usize,
}

pub fn plan_vertices_buffers(
    vertex_count: i32,
    index_count: i32,
    flags: u32,
) -> Option<VerticesBufferPlan> {
    if vertex_count <= 0 || index_count < 0 {
        return None;
    }
    let vc = vertex_count as usize;
    let ic = index_count as usize;
    Some(VerticesBufferPlan {
        positions_floats: vc.checked_mul(2)?,
        tex_coords_floats: if (flags & VERTICES_HAS_TEX_COORDS_FLAG) != 0 {
            vc.checked_mul(2)?
        } else {
            0
        },
        colors_u32: if (flags & VERTICES_HAS_COLORS_FLAG) != 0 {
            vc
        } else {
            0
        },
        indices_u16: ic,
    })
}

/// Validates `MakeTrimmed` parameters (`startT` and `stopT` in `[0, 1]`).
pub fn validate_trim_range(start_t: f32, stop_t: f32) -> bool {
    start_t.is_finite()
        && stop_t.is_finite()
        && (0.0..=1.0).contains(&start_t)
        && (0.0..=1.0).contains(&stop_t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_serialize_all_verbs_roundtrip() {
        let cmds = [
            VERB_MOVE as f32,
            1.0,
            2.0,
            VERB_LINE as f32,
            3.0,
            4.0,
            VERB_QUAD as f32,
            5.0,
            6.0,
            7.0,
            8.0,
            VERB_CONIC as f32,
            9.0,
            10.0,
            11.0,
            12.0,
            0.707,
            VERB_CUBIC as f32,
            13.0,
            14.0,
            15.0,
            16.0,
            17.0,
            18.0,
            VERB_CLOSE as f32,
        ];
        let parsed = parse_path_cmds(&cmds).unwrap();
        assert_eq!(parsed.len(), 6);
        let reserialized = serialize_path_cmds(&parsed);
        assert_eq!(reserialized, cmds);
    }

    #[test]
    fn parse_cmds_errors_on_truncation_and_unknown() {
        assert!(matches!(
            parse_path_cmds(&[VERB_MOVE as f32, 1.0]),
            Err(PathCmdError::NotEnoughArgs {
                verb: 0,
                needed: 2,
                remaining: 1
            })
        ));
        assert!(matches!(
            parse_path_cmds(&[99.0]),
            Err(PathCmdError::UnknownCommand { raw_value: 99.0 })
        ));
    }

    #[test]
    fn verbs_points_weights_conversion_and_validation() {
        let verbs = [
            VERB_MOVE as u8,
            VERB_CONIC as u8,
            VERB_CLOSE as u8,
        ];
        let pts = [0.0, 0.0, 10.0, 0.0, 10.0, 10.0];
        let wts = [0.5];
        let counts = validate_verbs_points_weights(&verbs, 3, 1);
        assert!(counts.valid);
        assert_eq!(counts.required_points, 3);
        assert_eq!(counts.required_weights, 1);

        let cmds = verbs_points_weights_to_cmds(&verbs, &pts, &wts).unwrap();
        let parsed = parse_path_cmds(&cmds).unwrap();
        assert_eq!(
            parsed,
            vec![
                PathCommand::Move { x: 0.0, y: 0.0 },
                PathCommand::Conic {
                    x1: 10.0,
                    y1: 0.0,
                    x2: 10.0,
                    y2: 10.0,
                    w: 0.5
                },
                PathCommand::Close,
            ]
        );
    }

    #[test]
    fn vertices_plan_and_trim_range() {
        let plan = plan_vertices_buffers(
            4,
            6,
            VERTICES_HAS_COLORS_FLAG | VERTICES_HAS_TEX_COORDS_FLAG,
        )
        .unwrap();
        assert_eq!(plan.positions_floats, 8);
        assert_eq!(plan.tex_coords_floats, 8);
        assert_eq!(plan.colors_u32, 4);
        assert_eq!(plan.indices_u16, 6);
        assert!(plan_vertices_buffers(0, 0, 0).is_none());
        assert!(validate_trim_range(0.0, 1.0));
        assert!(!validate_trim_range(-0.1, 0.5));
    }
}
