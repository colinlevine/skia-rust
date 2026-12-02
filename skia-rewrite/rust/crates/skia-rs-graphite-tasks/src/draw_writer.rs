//! Safe Rust port of `src/gpu/graphite/draw/DrawWriter.cpp`.

use crate::types::{align4_u32, render_state_flags, BarrierType, PrimitiveType};

/// Opaque buffer binding descriptor matching `BindBufferInfo` (buffer identified by pointer/id).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferBinding {
    pub buffer_id: usize,
    pub offset: u32,
    pub size: u32,
    /// Full byte size of the underlying `Buffer` (0 when `buffer_id == 0`).
    pub buffer_full_size: u32,
}

impl BufferBinding {
    #[inline]
    pub const fn is_valid(self) -> bool {
        self.buffer_id != 0
    }
}

/// Which draw command `DrawWriter::flushInternal` emits.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DrawCommandKind {
    None = 0,
    Draw = 1,
    DrawIndexed = 2,
    DrawInstanced = 3,
    DrawIndexedInstanced = 4,
}

/// Complete planned command sequence & state update for `DrawWriter::flushInternal`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawWriterFlushPlan {
    pub skipped: bool,

    /// Non-zero when `kAppendVertices` requires ARM speculative vertex execution 4-alignment padding.
    pub zero_pad_count: u32,
    pub zero_pad_bytes: u32,

    pub bind_append: bool,
    pub new_bound_append: BufferBinding,

    pub bind_static: bool,
    pub new_bound_static: BufferBinding,

    pub bind_indices: bool,
    pub new_bound_indices: BufferBinding,

    pub emit_barrier: BarrierType,

    pub draw_kind: DrawCommandKind,
    pub primitive_type: PrimitiveType,
    pub base_index: u32,
    pub index_or_vertex_count: u32,
    pub base_vertex: u32,
    pub base_instance: u32,
    pub instance_count: u32,

    pub clear_template_count: bool,
    pub append_offset_delta: u32,
}

/// Helper implementing the `bind` lambda inside `DrawWriter::flushInternal`.
#[inline]
fn resolve_buffer_bind(
    buffer: BufferBinding,
    stride: u32,
    mut bound: BufferBinding,
) -> (bool, BufferBinding, u32) {
    let mut should_bind = false;
    let mut pending_base = 0u32;
    if buffer.is_valid() {
        let mut new_binding = buffer;
        if stride > 0 && buffer.offset % stride == 0 {
            pending_base = buffer.offset / stride;
            new_binding = BufferBinding {
                buffer_id: buffer.buffer_id,
                offset: 0,
                size: buffer.buffer_full_size,
                buffer_full_size: buffer.buffer_full_size,
            };
        }
        should_bind = bound.buffer_id != new_binding.buffer_id
            || bound.offset != new_binding.offset
            || bound.size != new_binding.size;
        bound = new_binding;
    }
    (should_bind, bound, pending_base)
}

/// Exact port of `DrawWriter::flushInternal`.
#[allow(clippy::too_many_arguments)]
pub fn plan_draw_writer_flush(
    render_state: u8,
    primitive_type: PrimitiveType,
    barrier_to_issue: BarrierType,
    static_stride: u32,
    append_stride: u32,
    template_count: u32,
    pending_count: u32,
    append_data: BufferBinding,
    static_data: BufferBinding,
    indices: BufferBinding,
    bound_append: BufferBinding,
    bound_static: BufferBinding,
    bound_indices: BufferBinding,
) -> DrawWriterFlushPlan {
    let is_dynamic_instances = (render_state & render_state_flags::APPEND_DYNAMIC_INSTANCES) != 0;
    if pending_count == 0 || (is_dynamic_instances && template_count == 0) {
        return DrawWriterFlushPlan {
            skipped: true,
            zero_pad_count: 0,
            zero_pad_bytes: 0,
            bind_append: false,
            new_bound_append: bound_append,
            bind_static: false,
            new_bound_static: bound_static,
            bind_indices: false,
            new_bound_indices: bound_indices,
            emit_barrier: BarrierType::None,
            draw_kind: DrawCommandKind::None,
            primitive_type,
            base_index: 0,
            index_or_vertex_count: 0,
            base_vertex: 0,
            base_instance: 0,
            instance_count: 0,
            clear_template_count: false,
            append_offset_delta: 0,
        };
    }

    let mut advance_offset = pending_count;
    let mut zero_pad_count = 0u32;
    let mut zero_pad_bytes = 0u32;

    if (render_state & render_state_flags::APPEND_VERTICES) != 0 {
        let count_diff = align4_u32(pending_count) - pending_count;
        if count_diff != 0 {
            zero_pad_count = count_diff;
            zero_pad_bytes = count_diff * append_stride;
            advance_offset += count_diff;
        }
    }

    let (bind_append, new_bound_append, pending_base_append) =
        resolve_buffer_bind(append_data, append_stride, bound_append);
    let (bind_static, new_bound_static, pending_base_static) =
        resolve_buffer_bind(static_data, static_stride, bound_static);
    let (bind_indices, new_bound_indices, pending_base_indices) =
        resolve_buffer_bind(indices, 2 /* sizeof(uint16_t) */, bound_indices);

    let (draw_kind, base_index, index_or_vertex_count, base_vertex, base_instance, instance_count, clear_template_count) =
        if template_count != 0 {
            if indices.is_valid() {
                (
                    DrawCommandKind::DrawIndexedInstanced,
                    pending_base_indices,
                    template_count,
                    pending_base_static,
                    pending_base_append,
                    pending_count,
                    is_dynamic_instances,
                )
            } else {
                (
                    DrawCommandKind::DrawInstanced,
                    0,
                    template_count,
                    pending_base_static,
                    pending_base_append,
                    pending_count,
                    is_dynamic_instances,
                )
            }
        } else if indices.is_valid() {
            (
                DrawCommandKind::DrawIndexed,
                pending_base_indices,
                pending_count,
                pending_base_append,
                0,
                0,
                false,
            )
        } else {
            (
                DrawCommandKind::Draw,
                0,
                pending_count,
                pending_base_append,
                0,
                0,
                false,
            )
        };

    DrawWriterFlushPlan {
        skipped: false,
        zero_pad_count,
        zero_pad_bytes,
        bind_append,
        new_bound_append,
        bind_static,
        new_bound_static,
        bind_indices,
        new_bound_indices,
        emit_barrier: barrier_to_issue,
        draw_kind,
        primitive_type,
        base_index,
        index_or_vertex_count,
        base_vertex,
        base_instance,
        instance_count,
        clear_template_count,
        append_offset_delta: advance_offset * append_stride,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skip_when_empty_or_dynamic_zero_template() {
        let p1 = plan_draw_writer_flush(
            render_state_flags::APPEND_VERTICES,
            PrimitiveType::Triangles,
            BarrierType::None,
            0,
            16,
            0,
            0,
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
        );
        assert!(p1.skipped);

        let p2 = plan_draw_writer_flush(
            render_state_flags::APPEND_DYNAMIC_INSTANCES,
            PrimitiveType::Triangles,
            BarrierType::None,
            8,
            32,
            0,
            5,
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
        );
        assert!(p2.skipped);
    }

    #[test]
    fn append_vertices_align4_padding_and_bind_dedup() {
        let buf = BufferBinding {
            buffer_id: 0x1000,
            offset: 64,
            size: 48,
            buffer_full_size: 4096,
        };
        let p = plan_draw_writer_flush(
            render_state_flags::APPEND_VERTICES,
            PrimitiveType::Triangles,
            BarrierType::None,
            0,
            16,
            0,
            3,
            buf,
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
        );
        assert!(!p.skipped);
        assert_eq!(p.zero_pad_count, 1);
        assert_eq!(p.zero_pad_bytes, 16);
        assert!(p.bind_append);
        assert_eq!(p.new_bound_append.offset, 0);
        assert_eq!(p.new_bound_append.size, 4096);
        assert_eq!(p.draw_kind, DrawCommandKind::Draw);
        assert_eq!(p.base_vertex, 4); // 64 / 16
        assert_eq!(p.index_or_vertex_count, 3);
        assert_eq!(p.append_offset_delta, 4 * 16);

        // Second flush from same buffer doesn't rebind
        let buf2 = BufferBinding {
            buffer_id: 0x1000,
            offset: 128,
            size: 64,
            buffer_full_size: 4096,
        };
        let p2 = plan_draw_writer_flush(
            render_state_flags::APPEND_VERTICES,
            PrimitiveType::Triangles,
            BarrierType::None,
            0,
            16,
            0,
            4,
            buf2,
            BufferBinding::default(),
            BufferBinding::default(),
            p.new_bound_append,
            BufferBinding::default(),
            BufferBinding::default(),
        );
        assert!(!p2.bind_append);
        assert_eq!(p2.zero_pad_count, 0);
        assert_eq!(p2.base_vertex, 8);
    }

    #[test]
    fn indexed_dynamic_instances_clears_template_and_emits_barrier() {
        let inst = BufferBinding {
            buffer_id: 0x2000,
            offset: 96,
            size: 64,
            buffer_full_size: 1024,
        };
        let verts = BufferBinding {
            buffer_id: 0x3000,
            offset: 16,
            size: 64,
            buffer_full_size: 512,
        };
        let idxs = BufferBinding {
            buffer_id: 0x4000,
            offset: 12,
            size: 24,
            buffer_full_size: 256,
        };
        let p = plan_draw_writer_flush(
            render_state_flags::APPEND_DYNAMIC_INSTANCES,
            PrimitiveType::TriangleStrip,
            BarrierType::ReadDstFromInput,
            8,
            32,
            12,
            2,
            inst,
            verts,
            idxs,
            BufferBinding::default(),
            BufferBinding::default(),
            BufferBinding::default(),
        );
        assert_eq!(p.draw_kind, DrawCommandKind::DrawIndexedInstanced);
        assert_eq!(p.emit_barrier, BarrierType::ReadDstFromInput);
        assert_eq!(p.base_index, 6);
        assert_eq!(p.index_or_vertex_count, 12);
        assert_eq!(p.base_vertex, 2);
        assert_eq!(p.base_instance, 3);
        assert_eq!(p.instance_count, 2);
        assert!(p.clear_template_count);
    }
}
