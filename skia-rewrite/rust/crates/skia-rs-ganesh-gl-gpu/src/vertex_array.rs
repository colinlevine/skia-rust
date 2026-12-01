//! Safe Rust port of `src/gpu/ganesh/gl/GrGLVertexArray.cpp`.
//!
//! Handles vertex attribute layout mapping, VAO attribute pointer/divisor state caching & diffing,
//! vertex attrib array enable/disable range calculation, primitive restart state tracking, and
//! VAO index-buffer binding diffing.

use crate::gl_constants::{
    GR_GL_BYTE, GR_GL_FLOAT, GR_GL_HALF_FLOAT, GR_GL_INT, GR_GL_SHORT, GR_GL_UNSIGNED_BYTE,
    GR_GL_UNSIGNED_INT, GR_GL_UNSIGNED_SHORT,
};

pub const INVALID_UNIQUE_ID: u32 = 0;
pub const INVALID_DIVISOR: i32 = -1;

/// Exact 4-byte equivalent of `AttribLayout` in `GrGLVertexArray.cpp`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AttribLayout {
    pub normalized: bool,
    pub count: u8,
    pub gl_type: u16,
}

const _: () = assert!(std::mem::size_of::<AttribLayout>() == 4);

/// Exact port of `attrib_layout(GrVertexAttribType)` in `GrGLVertexArray.cpp`.
/// Discriminants match `GrVertexAttribType` in `GrTypesPriv.h` (0..=25).
pub const fn attrib_layout(cpu_type: u32) -> Option<AttribLayout> {
    let layout = match cpu_type {
        0 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_FLOAT },          // kFloat
        1 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_FLOAT },          // kFloat2
        2 => AttribLayout { normalized: false, count: 3, gl_type: GR_GL_FLOAT },          // kFloat3
        3 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_FLOAT },          // kFloat4
        4 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_HALF_FLOAT },     // kHalf
        5 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_HALF_FLOAT },     // kHalf2
        6 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_HALF_FLOAT },     // kHalf4
        7 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_INT },            // kInt2
        8 => AttribLayout { normalized: false, count: 3, gl_type: GR_GL_INT },            // kInt3
        9 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_INT },            // kInt4
        10 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_BYTE },          // kByte
        11 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_BYTE },          // kByte2
        12 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_BYTE },          // kByte4
        13 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_UNSIGNED_BYTE }, // kUByte
        14 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_UNSIGNED_BYTE }, // kUByte2
        15 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_UNSIGNED_BYTE }, // kUByte4
        16 => AttribLayout { normalized: true, count: 1, gl_type: GR_GL_UNSIGNED_BYTE },  // kUByte_norm
        17 => AttribLayout { normalized: true, count: 4, gl_type: GR_GL_UNSIGNED_BYTE },  // kUByte4_norm
        18 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_SHORT },         // kShort2
        19 => AttribLayout { normalized: false, count: 4, gl_type: GR_GL_SHORT },         // kShort4
        20 => AttribLayout { normalized: false, count: 2, gl_type: GR_GL_UNSIGNED_SHORT },// kUShort2
        21 => AttribLayout { normalized: true, count: 2, gl_type: GR_GL_UNSIGNED_SHORT }, // kUShort2_norm
        22 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_INT },           // kInt
        23 => AttribLayout { normalized: false, count: 1, gl_type: GR_GL_UNSIGNED_INT },  // kUInt
        24 => AttribLayout { normalized: true, count: 1, gl_type: GR_GL_UNSIGNED_SHORT }, // kUShort_norm
        25 => AttribLayout { normalized: true, count: 4, gl_type: GR_GL_UNSIGNED_SHORT }, // kUShort4_norm
        _ => return None,
    };
    Some(layout)
}

/// C-ABI representation of a single cached attribute array slot.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CachedAttribSlot {
    pub vertex_buffer_unique_id: u32,
    pub using_cpu_buffer: bool,
    pub cpu_type: u32,
    pub gpu_type: i32,
    pub stride: i32,
    pub offset: usize,
    pub divisor: i32,
}

impl CachedAttribSlot {
    pub const fn invalidated() -> Self {
        Self {
            vertex_buffer_unique_id: INVALID_UNIQUE_ID,
            using_cpu_buffer: false,
            cpu_type: 0,
            gpu_type: 0,
            stride: 0,
            offset: 0,
            divisor: INVALID_DIVISOR,
        }
    }
}

/// Result of diffing a single attribute array slot in `GrGLAttribArrayState::set`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AttribSetPlan {
    pub need_pointer_update: bool,
    pub use_float_pointer: bool,
    pub layout: AttribLayout,
    pub effective_offset: usize,
    pub need_divisor_update: bool,
    pub updated_slot: CachedAttribSlot,
}

/// Diffs and updates a cached vertex attribute slot, returning the exact GL calls needed.
#[allow(clippy::too_many_arguments)]
pub fn plan_attrib_set(
    current: &CachedAttribSlot,
    is_cpu_buffer: bool,
    cpu_data_addr: usize,
    gpu_buffer_unique_id: u32,
    cpu_type: u32,
    gpu_type: i32,
    gpu_type_is_float: bool,
    stride: i32,
    offset_in_bytes: usize,
    divisor: i32,
    draw_instanced_support: bool,
) -> Option<AttribSetPlan> {
    let layout = attrib_layout(cpu_type)?;
    let mut updated = *current;
    let mut buffer_changed = false;
    let effective_offset;

    if is_cpu_buffer {
        if !updated.using_cpu_buffer {
            buffer_changed = true;
            updated.using_cpu_buffer = true;
        }
        effective_offset = cpu_data_addr.wrapping_add(offset_in_bytes);
    } else {
        if updated.using_cpu_buffer || updated.vertex_buffer_unique_id != gpu_buffer_unique_id {
            buffer_changed = true;
            updated.using_cpu_buffer = false;
            updated.vertex_buffer_unique_id = gpu_buffer_unique_id;
        }
        effective_offset = offset_in_bytes;
    }

    let need_pointer_update = buffer_changed
        || updated.cpu_type != cpu_type
        || updated.gpu_type != gpu_type
        || updated.stride != stride
        || updated.offset != effective_offset;

    if need_pointer_update {
        updated.cpu_type = cpu_type;
        updated.gpu_type = gpu_type;
        updated.stride = stride;
        updated.offset = effective_offset;
    }

    let need_divisor_update = draw_instanced_support && updated.divisor != divisor;
    if need_divisor_update {
        updated.divisor = divisor;
    }

    Some(AttribSetPlan {
        need_pointer_update,
        use_float_pointer: gpu_type_is_float,
        layout,
        effective_offset,
        need_divisor_update,
        updated_slot: updated,
    })
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrimitiveRestartAction {
    NoChange = 0,
    Enable = 1,
    Disable = 2,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct EnableVertexArraysPlan {
    pub enable_start: i32,
    pub enable_end: i32,
    pub disable_start: i32,
    pub disable_end: i32,
    pub primitive_restart_action: PrimitiveRestartAction,
    pub new_num_enabled: i32,
    pub new_primitive_restart_enabled: bool,
}

/// Exact port of `GrGLAttribArrayState::enableVertexArrays`.
pub const fn plan_enable_vertex_arrays(
    enable_state_is_valid: bool,
    cur_num_enabled: i32,
    total_attrib_count: i32,
    desired_enabled_count: i32,
    use_primitive_restart_cap: bool,
    cur_primitive_restart_enabled: bool,
    desired_primitive_restart: bool,
) -> EnableVertexArraysPlan {
    let (enable_start, enable_end, disable_start, disable_end, new_num_enabled) =
        if !enable_state_is_valid || desired_enabled_count != cur_num_enabled {
            let first_enable = if enable_state_is_valid {
                cur_num_enabled
            } else {
                0
            };
            let end_disable = if enable_state_is_valid {
                cur_num_enabled
            } else {
                total_attrib_count
            };
            (
                first_enable,
                desired_enabled_count,
                desired_enabled_count,
                end_disable,
                desired_enabled_count,
            )
        } else {
            (0, 0, 0, 0, cur_num_enabled)
        };

    let (primitive_restart_action, new_prim_restart) = if use_primitive_restart_cap
        && (!enable_state_is_valid || desired_primitive_restart != cur_primitive_restart_enabled)
    {
        if desired_primitive_restart {
            (PrimitiveRestartAction::Enable, true)
        } else {
            (PrimitiveRestartAction::Disable, false)
        }
    } else {
        (PrimitiveRestartAction::NoChange, cur_primitive_restart_enabled)
    };

    EnableVertexArraysPlan {
        enable_start,
        enable_end,
        disable_start,
        disable_end,
        primitive_restart_action,
        new_num_enabled,
        new_primitive_restart_enabled: new_prim_restart,
    }
}

#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IndexBufferBindAction {
    NoChange = 0,
    BindZero = 1,
    BindGpuBuffer = 2,
}

/// Exact port of `GrGLVertexArray::bindWithIndexBuffer` index-buffer diffing.
pub const fn plan_vao_bind_index_buffer(
    is_cpu_buffer: bool,
    current_index_buffer_uid: u32,
    new_gpu_buffer_uid: u32,
) -> (IndexBufferBindAction, u32) {
    if is_cpu_buffer {
        // Note: GrGLVertexArray::bindWithIndexBuffer binds 0 without updating fIndexBufferUniqueID
        // (matching exact C++ semantics in GrGLVertexArray.cpp lines 216-225).
        (IndexBufferBindAction::BindZero, current_index_buffer_uid)
    } else if current_index_buffer_uid != new_gpu_buffer_uid {
        (IndexBufferBindAction::BindGpuBuffer, new_gpu_buffer_uid)
    } else {
        (IndexBufferBindAction::NoChange, current_index_buffer_uid)
    }
}

/// Complete safe Rust model of `GrGLAttribArrayState` for unit-testing full state transitions.
#[derive(Clone, Debug)]
pub struct GlAttribArrayState {
    slots: Vec<CachedAttribSlot>,
    num_enabled: i32,
    primitive_restart_enabled: bool,
    enable_state_is_valid: bool,
}

impl GlAttribArrayState {
    pub fn new(count: usize) -> Self {
        Self {
            slots: vec![CachedAttribSlot::invalidated(); count],
            num_enabled: 0,
            primitive_restart_enabled: false,
            enable_state_is_valid: false,
        }
    }

    pub fn invalidate(&mut self) {
        for slot in &mut self.slots {
            *slot = CachedAttribSlot::invalidated();
        }
        self.enable_state_is_valid = false;
    }

    pub fn count(&self) -> usize {
        self.slots.len()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set(
        &mut self,
        index: usize,
        is_cpu_buffer: bool,
        cpu_data_addr: usize,
        gpu_buffer_unique_id: u32,
        cpu_type: u32,
        gpu_type: i32,
        gpu_type_is_float: bool,
        stride: i32,
        offset_in_bytes: usize,
        divisor: i32,
        draw_instanced_support: bool,
    ) -> Option<AttribSetPlan> {
        let plan = plan_attrib_set(
            self.slots.get(index)?,
            is_cpu_buffer,
            cpu_data_addr,
            gpu_buffer_unique_id,
            cpu_type,
            gpu_type,
            gpu_type_is_float,
            stride,
            offset_in_bytes,
            divisor,
            draw_instanced_support,
        )?;
        self.slots[index] = plan.updated_slot;
        Some(plan)
    }

    pub fn enable_vertex_arrays(
        &mut self,
        enabled_count: i32,
        use_primitive_restart_cap: bool,
        desired_primitive_restart: bool,
    ) -> EnableVertexArraysPlan {
        let plan = plan_enable_vertex_arrays(
            self.enable_state_is_valid,
            self.num_enabled,
            self.slots.len() as i32,
            enabled_count,
            use_primitive_restart_cap,
            self.primitive_restart_enabled,
            desired_primitive_restart,
        );
        self.num_enabled = plan.new_num_enabled;
        self.primitive_restart_enabled = plan.new_primitive_restart_enabled;
        self.enable_state_is_valid = true;
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_26_attrib_layouts() {
        for ty in 0..26 {
            let layout = attrib_layout(ty).expect("valid attrib type");
            assert!(layout.count >= 1 && layout.count <= 4);
        }
        assert!(attrib_layout(26).is_none());
        let ubyte4_norm = attrib_layout(17).unwrap();
        assert!(ubyte4_norm.normalized);
        assert_eq!(ubyte4_norm.count, 4);
        assert_eq!(ubyte4_norm.gl_type, GR_GL_UNSIGNED_BYTE);
        let ushort4_norm = attrib_layout(25).unwrap();
        assert!(ushort4_norm.normalized);
        assert_eq!(ushort4_norm.count, 4);
        assert_eq!(ushort4_norm.gl_type, GR_GL_UNSIGNED_SHORT);
    }

    #[test]
    fn test_attrib_array_state_caching_and_diffing() {
        let mut state = GlAttribArrayState::new(8);

        // First call from invalidated enables [0..3), disables [3..8), disables primitive restart
        let p1 = state.enable_vertex_arrays(3, true, false);
        assert_eq!((p1.enable_start, p1.enable_end), (0, 3));
        assert_eq!((p1.disable_start, p1.disable_end), (3, 8));
        assert_eq!(p1.primitive_restart_action, PrimitiveRestartAction::Disable);

        // Redundant call does nothing
        let p2 = state.enable_vertex_arrays(3, true, false);
        assert_eq!((p2.enable_start, p2.enable_end), (0, 0));
        assert_eq!((p2.disable_start, p2.disable_end), (0, 0));
        assert_eq!(p2.primitive_restart_action, PrimitiveRestartAction::NoChange);

        // Growing from 3 to 5 enables only [3..5)
        let p3 = state.enable_vertex_arrays(5, true, true);
        assert_eq!((p3.enable_start, p3.enable_end), (3, 5));
        assert_eq!((p3.disable_start, p3.disable_end), (5, 3)); // empty loop range
        assert_eq!(p3.primitive_restart_action, PrimitiveRestartAction::Enable);

        // Shrinking from 5 to 2 disables only [2..5)
        let p4 = state.enable_vertex_arrays(2, true, true);
        assert_eq!((p4.enable_start, p4.enable_end), (5, 2)); // empty loop range
        assert_eq!((p4.disable_start, p4.disable_end), (2, 5));
        assert_eq!(p4.primitive_restart_action, PrimitiveRestartAction::NoChange);
    }

    #[test]
    fn test_attrib_set_cpu_vs_gpu_and_divisor() {
        let mut state = GlAttribArrayState::new(4);
        let p1 = state
            .set(0, false, 0, 42, 1, 2, true, 16, 4, 0, true)
            .unwrap();
        assert!(p1.need_pointer_update);
        assert!(p1.need_divisor_update);
        assert_eq!(p1.effective_offset, 4);

        // Identical GPU buffer & params -> cached no-op
        let p2 = state
            .set(0, false, 0, 42, 1, 2, true, 16, 4, 0, true)
            .unwrap();
        assert!(!p2.need_pointer_update);
        assert!(!p2.need_divisor_update);

        // Switch to CPU buffer -> updates pointer, divisor unchanged
        let p3 = state
            .set(0, true, 0x1000, 0, 1, 2, true, 16, 4, 0, true)
            .unwrap();
        assert!(p3.need_pointer_update);
        assert!(!p3.need_divisor_update);
        assert_eq!(p3.effective_offset, 0x1004);
    }

    #[test]
    fn test_vao_index_buffer_binding() {
        assert_eq!(
            plan_vao_bind_index_buffer(true, 10, 0),
            (IndexBufferBindAction::BindZero, 10)
        );
        assert_eq!(
            plan_vao_bind_index_buffer(false, 10, 10),
            (IndexBufferBindAction::NoChange, 10)
        );
        assert_eq!(
            plan_vao_bind_index_buffer(false, 10, 11),
            (IndexBufferBindAction::BindGpuBuffer, 11)
        );
    }
}
