//! Command signature descriptor layout planning (`GrD3DCommandSignature.cpp`).

use crate::d3d_constants::{
    D3D12_DRAW_ARGUMENTS_BYTE_STRIDE, D3D12_DRAW_INDEXED_ARGUMENTS_BYTE_STRIDE,
    D3D12_INDIRECT_ARGUMENT_TYPE_DRAW, D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
};

/// Planned `D3D12_INDIRECT_ARGUMENT_DESC` + `D3D12_COMMAND_SIGNATURE_DESC` fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSignaturePlan {
    pub argument_type: u32,
    pub vertex_buffer_slot: u32,
    pub byte_stride: u32,
    pub num_argument_descs: u32,
    pub node_mask: u32,
}

/// Plans `GrD3DCommandSignature::Make`.
pub const fn plan_command_signature(for_indexed: bool, slot: u32) -> CommandSignaturePlan {
    let (argument_type, byte_stride) = if for_indexed {
        (
            D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED,
            D3D12_DRAW_INDEXED_ARGUMENTS_BYTE_STRIDE,
        )
    } else {
        (
            D3D12_INDIRECT_ARGUMENT_TYPE_DRAW,
            D3D12_DRAW_ARGUMENTS_BYTE_STRIDE,
        )
    };
    CommandSignaturePlan {
        argument_type,
        vertex_buffer_slot: slot,
        byte_stride,
        num_argument_descs: 1,
        node_mask: 0,
    }
}

/// Matches `GrD3DCommandSignature::isCompatible`.
pub const fn command_signature_is_compatible(
    stored_indexed: bool,
    stored_slot: u32,
    req_indexed: bool,
    req_slot: u32,
) -> bool {
    stored_indexed == req_indexed && stored_slot == req_slot
}
