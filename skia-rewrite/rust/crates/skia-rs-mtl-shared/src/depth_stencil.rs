//! Metal depth-stencil state descriptor & cache key mapping (`src/gpu/ganesh/mtl/GrMtlDepthStencil.mm`).

use crate::types::{MtlCompareFunction, MtlStencilOperation};

/// `GrStencilTest` matching `src/gpu/ganesh/GrStencilSettings.h`.
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrStencilTest {
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

impl GrStencilTest {
    pub const fn from_u16(v: u16) -> Option<Self> {
        match v {
            0 => Some(Self::Always),
            1 => Some(Self::Never),
            2 => Some(Self::Greater),
            3 => Some(Self::GEqual),
            4 => Some(Self::Less),
            5 => Some(Self::LEqual),
            6 => Some(Self::Equal),
            7 => Some(Self::NotEqual),
            _ => None,
        }
    }
}

/// `GrStencilOp` matching `src/gpu/ganesh/GrStencilSettings.h`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrStencilOp {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncClamp = 6,
    DecClamp = 7,
}

impl GrStencilOp {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Keep),
            1 => Some(Self::Zero),
            2 => Some(Self::Replace),
            3 => Some(Self::Invert),
            4 => Some(Self::IncWrap),
            5 => Some(Self::DecWrap),
            6 => Some(Self::IncClamp),
            7 => Some(Self::DecClamp),
            _ => None,
        }
    }
}

/// Single-face input from `GrStencilSettings::Face`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StencilFaceInput {
    pub test: u16,
    pub pass_op: u8,
    pub fail_op: u8,
    pub test_mask: u16,
    pub write_mask: u16,
}

/// Mirrors `GrMtlDepthStencil::Key::Face`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MtlDepthStencilKeyFace {
    pub read_mask: u32,
    pub write_mask: u32,
    pub ops: u32,
}

/// Mirrors `GrMtlDepthStencil::Key`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct MtlDepthStencilKey {
    pub front: MtlDepthStencilKeyFace,
    pub back: MtlDepthStencilKeyFace,
}

/// Resolved `MTLStencilDescriptor` field values.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlStencilDescriptorPlan {
    pub compare_function: MtlCompareFunction,
    pub read_mask: u32,
    pub write_mask: u32,
    pub depth_stencil_pass_op: MtlStencilOperation,
    pub stencil_failure_op: MtlStencilOperation,
}

/// Complete resolved `MTLDepthStencilDescriptor` + cache `Key` plan.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlDepthStencilPlan {
    pub enabled: bool,
    pub two_sided: bool,
    pub front: MtlStencilDescriptorPlan,
    pub back: MtlStencilDescriptorPlan,
    pub key: MtlDepthStencilKey,
}

/// Mirrors `skia_stencil_op_to_mtl`.
pub const fn stencil_op_to_mtl(op: GrStencilOp) -> MtlStencilOperation {
    match op {
        GrStencilOp::Keep => MtlStencilOperation::Keep,
        GrStencilOp::Zero => MtlStencilOperation::Zero,
        GrStencilOp::Replace => MtlStencilOperation::Replace,
        GrStencilOp::Invert => MtlStencilOperation::Invert,
        GrStencilOp::IncWrap => MtlStencilOperation::IncrementWrap,
        GrStencilOp::DecWrap => MtlStencilOperation::DecrementWrap,
        GrStencilOp::IncClamp => MtlStencilOperation::IncrementClamp,
        GrStencilOp::DecClamp => MtlStencilOperation::DecrementClamp,
    }
}

/// Maps `GrStencilTest` to `MTLCompareFunction`.
pub const fn stencil_test_to_mtl(test: GrStencilTest) -> MtlCompareFunction {
    match test {
        GrStencilTest::Always => MtlCompareFunction::Always,
        GrStencilTest::Never => MtlCompareFunction::Never,
        GrStencilTest::Greater => MtlCompareFunction::Greater,
        GrStencilTest::GEqual => MtlCompareFunction::GreaterEqual,
        GrStencilTest::Less => MtlCompareFunction::Less,
        GrStencilTest::LEqual => MtlCompareFunction::LessEqual,
        GrStencilTest::Equal => MtlCompareFunction::Equal,
        GrStencilTest::NotEqual => MtlCompareFunction::NotEqual,
    }
}

/// Mirrors `skia_stencil_to_mtl`.
pub const fn face_to_descriptor(face: StencilFaceInput) -> MtlStencilDescriptorPlan {
    let test = match GrStencilTest::from_u16(face.test) {
        Some(t) => t,
        None => GrStencilTest::Always,
    };
    let pass_op = match GrStencilOp::from_u8(face.pass_op) {
        Some(o) => o,
        None => GrStencilOp::Keep,
    };
    let fail_op = match GrStencilOp::from_u8(face.fail_op) {
        Some(o) => o,
        None => GrStencilOp::Keep,
    };
    MtlStencilDescriptorPlan {
        compare_function: stencil_test_to_mtl(test),
        read_mask: face.test_mask as u32,
        write_mask: face.write_mask as u32,
        depth_stencil_pass_op: stencil_op_to_mtl(pass_op),
        stencil_failure_op: stencil_op_to_mtl(fail_op),
    }
}

/// Mirrors `skia_stencil_to_key`.
pub const fn face_to_key(face: StencilFaceInput) -> MtlDepthStencilKeyFace {
    const PASS_OP_SHIFT: u32 = 3;
    const FAIL_OP_SHIFT: u32 = 6;
    let ops = (face.test as u32 & 0x7)
        | (((face.pass_op as u32) & 0x7) << PASS_OP_SHIFT)
        | (((face.fail_op as u32) & 0x7) << FAIL_OP_SHIFT);
    MtlDepthStencilKeyFace {
        read_mask: face.test_mask as u32,
        write_mask: face.write_mask as u32,
        ops,
    }
}

/// Mirrors `GrMtlDepthStencil::GenerateKey`.
///
/// For two-sided stencils, `front` is `postOriginCCWFace(origin)` and `back` is
/// `postOriginCWFace(origin)`. For single-sided stencils, `front` is `singleSidedFace()`.
pub const fn generate_depth_stencil_key(
    is_disabled: bool,
    is_two_sided: bool,
    front_face: StencilFaceInput,
    back_face: StencilFaceInput,
) -> MtlDepthStencilKey {
    if is_disabled {
        return MtlDepthStencilKey {
            front: MtlDepthStencilKeyFace {
                read_mask: 0,
                write_mask: 0,
                ops: 0,
            },
            back: MtlDepthStencilKeyFace {
                read_mask: 0,
                write_mask: 0,
                ops: 0,
            },
        };
    }
    if is_two_sided {
        MtlDepthStencilKey {
            front: face_to_key(front_face),
            back: face_to_key(back_face),
        }
    } else {
        let f = face_to_key(front_face);
        MtlDepthStencilKey { front: f, back: f }
    }
}

/// Mirrors `GrMtlDepthStencil::Create` planning + key generation.
pub const fn plan_depth_stencil(
    is_disabled: bool,
    is_two_sided: bool,
    front_face: StencilFaceInput,
    back_face: StencilFaceInput,
) -> MtlDepthStencilPlan {
    let key = generate_depth_stencil_key(is_disabled, is_two_sided, front_face, back_face);
    if is_disabled {
        let default_desc = MtlStencilDescriptorPlan {
            compare_function: MtlCompareFunction::Always,
            read_mask: 0,
            write_mask: 0,
            depth_stencil_pass_op: MtlStencilOperation::Keep,
            stencil_failure_op: MtlStencilOperation::Keep,
        };
        return MtlDepthStencilPlan {
            enabled: false,
            two_sided: false,
            front: default_desc,
            back: default_desc,
            key,
        };
    }
    let front = face_to_descriptor(front_face);
    let back = if is_two_sided {
        face_to_descriptor(back_face)
    } else {
        front
    };
    MtlDepthStencilPlan {
        enabled: true,
        two_sided: is_two_sided,
        front,
        back,
        key,
    }
}
