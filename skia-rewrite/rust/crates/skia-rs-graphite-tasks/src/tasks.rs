//! Safe Rust port of all 8 `src/gpu/graphite/task/*.cpp` files:
//! - `ClearBuffersTask.cpp`
//! - `ComputeTask.cpp`
//! - `CopyTask.cpp`
//! - `DrawTask.cpp`
//! - `RenderPassTask.cpp`
//! - `SynchronizeToCpuTask.cpp`
//! - `TaskList.cpp`
//! - `UploadTask.cpp`

use skia_rs_bitmap::mipmap::compute_level_count;
use skia_rs_geometry::{IPoint, IRect, ISize};
use skia_rs_gpu_shared::backing_fit::get_approx_size;
use skia_rs_gpu_shared::data_utils::{
    compressed_dimensions, compressed_dimensions_in_blocks, compressed_row_bytes,
    TextureCompressionType,
};

use crate::types::{
    align_to_i32, irect_contains, irect_height, irect_intersect, irect_is_empty, irect_make_empty,
    irect_make_size, irect_make_xywh, irect_offset, irect_size, irect_width, AttachmentSizePolicy,
    LoadOp, TaskStatus,
};

// ---------------------------------------------------------------------------
// ClearBuffersTask & SynchronizeToCpuTask
// ---------------------------------------------------------------------------

/// Aggregates clear-buffer results into a `TaskStatus`.
#[inline]
pub const fn clear_buffers_status(all_succeeded: bool) -> TaskStatus {
    if all_succeeded {
        TaskStatus::Success
    } else {
        TaskStatus::Fail
    }
}

/// Converts `CommandBuffer::synchronizeBufferToCpu` return value to `TaskStatus`.
#[inline]
pub const fn synchronize_to_cpu_status(ok: bool) -> TaskStatus {
    if ok {
        TaskStatus::Success
    } else {
        TaskStatus::Fail
    }
}

// ---------------------------------------------------------------------------
// ComputeTask
// ---------------------------------------------------------------------------

/// A single step planned by `ComputeTask::addCommands`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComputeTaskStep {
    /// Submit `fDispatchGroups[start..start + count]` via `CommandBuffer::addComputePass`.
    ComputePass { start: usize, count: usize },
    /// Execute `fChildTasks[index]->addCommands(...)`.
    ChildTask { index: usize },
}

/// Exact port of `ComputeTask::addCommands` batching algorithm.
/// `has_child_task[i]` indicates whether `fChildTasks[i]` is non-null.
pub fn plan_compute_task_steps(has_child_task: &[bool]) -> Vec<ComputeTaskStep> {
    if has_child_task.is_empty() {
        return Vec::new();
    }
    let mut steps = Vec::new();
    let mut current_span_start: usize = 0;
    let mut current_span_size: usize = 0;

    for (i, &has_child) in has_child_task.iter().enumerate() {
        if has_child {
            if current_span_size > 0 {
                steps.push(ComputeTaskStep::ComputePass {
                    start: current_span_start,
                    count: current_span_size,
                });
                current_span_start = i;
                current_span_size = 0;
            }
            steps.push(ComputeTaskStep::ChildTask { index: i });
        }
        current_span_size += 1;
    }

    if current_span_size > 0 {
        steps.push(ComputeTaskStep::ComputePass {
            start: current_span_start,
            count: current_span_size,
        });
    }
    steps
}

// ---------------------------------------------------------------------------
// CopyTask
// ---------------------------------------------------------------------------

/// Exact port of `CopyTextureToTextureTask::Make` format/proxy validation.
#[inline]
pub const fn validate_copy_texture_to_texture_task(
    has_src: bool,
    has_dst: bool,
    src_format: u8,
    dst_format: u8,
) -> bool {
    has_src && has_dst && src_format == dst_format
}

/// Exact port of `CopyBufferToBufferTask::Make` bounds assertions.
#[inline]
pub const fn validate_copy_buffer_to_buffer_bounds(
    src_size: usize,
    src_offset: usize,
    dst_size: usize,
    dst_offset: usize,
    copy_size: usize,
) -> bool {
    src_offset <= src_size
        && copy_size <= src_size - src_offset
        && dst_offset <= dst_size
        && copy_size <= dst_size - dst_offset
}

// ---------------------------------------------------------------------------
// DrawTask
// ---------------------------------------------------------------------------

/// Action decided by `DrawTask::prepareResources`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawTaskPrepareDecision {
    pub mark_resource_in_use: bool,
    pub discard_already_prepared: bool,
}

/// Exact port of `DrawTask::prepareResources` state machine.
#[inline]
pub const fn decide_draw_task_prepare(
    pending_read_count: i32,
    already_prepared: bool,
) -> DrawTaskPrepareDecision {
    if pending_read_count != 0 {
        DrawTaskPrepareDecision {
            mark_resource_in_use: true,
            discard_already_prepared: already_prepared,
        }
    } else {
        DrawTaskPrepareDecision {
            mark_resource_in_use: false,
            discard_already_prepared: false,
        }
    }
}

// ---------------------------------------------------------------------------
// RenderPassTask
// ---------------------------------------------------------------------------

/// Exact port of `get_msaa_size_and_resolve_offset` in `RenderPassTask.cpp`.
pub fn get_msaa_size_and_resolve_offset(
    target_size: ISize,
    draw_bounds: IRect,
    policy: AttachmentSizePolicy,
    load_op: LoadOp,
) -> (ISize, IPoint) {
    if policy != AttachmentSizePolicy::Exact {
        if policy == AttachmentSizePolicy::MsaaRenderArea && load_op != LoadOp::Clear {
            if let Some(small_enough_bounds) =
                irect_intersect(draw_bounds, irect_make_size(target_size))
            {
                let resolve_offset = IPoint {
                    x: small_enough_bounds.left,
                    y: small_enough_bounds.top,
                };
                return (get_approx_size(irect_size(small_enough_bounds)), resolve_offset);
            }
        }
        return (get_approx_size(target_size), IPoint { x: 0, y: 0 });
    }
    (target_size, IPoint { x: 0, y: 0 })
}

/// Exact port of depth-stencil attachment dimension sizing in `RenderPassTask::addCommands`.
#[inline]
pub fn compute_depth_stencil_dimensions(
    base_dims: ISize,
    policy: AttachmentSizePolicy,
) -> ISize {
    if policy == AttachmentSizePolicy::Approx {
        get_approx_size(base_dims)
    } else {
        base_dims
    }
}

/// Planned attachment geometry and replay transform for `RenderPassTask::addCommands`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RenderPassTaskAddCommandsPlan {
    pub replay_translation: IPoint,
    pub replay_clip: IRect,
    pub msaa_size: ISize,
    pub resolve_offset: IPoint,
    pub render_target_bounds: IRect,
    pub adjusted_replay_translation: IPoint,
}

/// Exact port of replay translation/clip and MSAA geometry planning in
/// `RenderPassTask::addCommands`.
pub fn plan_render_pass_task_add_commands(
    target_is_replay_target: bool,
    replay_translation_in: IPoint,
    replay_clip_in: IRect,
    target_size: ISize,
    draw_bounds: IRect,
    has_resolve_attachment: bool,
    color_load_op: LoadOp,
    policy: AttachmentSizePolicy,
) -> RenderPassTaskAddCommandsPlan {
    let (replay_translation, replay_clip) = if target_is_replay_target {
        (replay_translation_in, replay_clip_in)
    } else {
        (IPoint { x: 0, y: 0 }, irect_make_empty())
    };

    let mut render_target_bounds = irect_make_size(target_size);
    let mut resolve_offset = IPoint { x: 0, y: 0 };
    let mut msaa_size = target_size;

    if has_resolve_attachment {
        let offset_draw_bounds =
            irect_offset(draw_bounds, replay_translation.x, replay_translation.y);
        let (size, offset) =
            get_msaa_size_and_resolve_offset(target_size, offset_draw_bounds, policy, color_load_op);
        msaa_size = size;
        resolve_offset = offset;
        if policy == AttachmentSizePolicy::MsaaRenderArea {
            render_target_bounds = irect_make_size(msaa_size);
        }
    }

    let adjusted_replay_translation = IPoint {
        x: replay_translation.x.wrapping_sub(resolve_offset.x),
        y: replay_translation.y.wrapping_sub(resolve_offset.y),
    };

    RenderPassTaskAddCommandsPlan {
        replay_translation,
        replay_clip,
        msaa_size,
        resolve_offset,
        render_target_bounds,
        adjusted_replay_translation,
    }
}

// ---------------------------------------------------------------------------
// TaskList
// ---------------------------------------------------------------------------

/// Stateful aggregator matching `TaskList::visitTasks`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskListAggregator {
    pub total_count: usize,
    pub discard_count: usize,
    pub failed: bool,
}

impl TaskListAggregator {
    #[inline]
    pub const fn new(total_count: usize) -> Self {
        Self {
            total_count,
            discard_count: 0,
            failed: false,
        }
    }

    /// Records a null (already discarded) task slot.
    #[inline]
    pub fn record_null(&mut self) {
        self.discard_count += 1;
    }

    /// Records a task's status; returns `true` to continue iterating, `false` if failed.
    #[inline]
    pub fn record_status(&mut self, status: TaskStatus) -> bool {
        match status {
            TaskStatus::Fail => {
                self.failed = true;
                false
            }
            TaskStatus::Discard => {
                self.discard_count += 1;
                true
            }
            TaskStatus::Success => true,
        }
    }

    #[inline]
    pub const fn finish(self) -> TaskStatus {
        if self.failed {
            TaskStatus::Fail
        } else if self.discard_count == self.total_count {
            TaskStatus::Discard
        } else {
            TaskStatus::Success
        }
    }
}

/// Finds the last non-null index in a slice of booleans (matching `TaskList::visit`).
#[inline]
pub fn find_last_non_null_index(present: &[bool]) -> Option<usize> {
    present.iter().rposition(|&p| p)
}

// ---------------------------------------------------------------------------
// UploadTask
// ---------------------------------------------------------------------------

/// Safe arithmetic helper matching `SkSafeMath`.
#[derive(Copy, Clone, Debug)]
struct SafeMath {
    ok: bool,
}

impl SafeMath {
    #[inline]
    const fn new() -> Self {
        Self { ok: true }
    }

    #[inline]
    fn mul(&mut self, x: usize, y: usize) -> usize {
        match x.checked_mul(y) {
            Some(v) => v,
            None => {
                self.ok = false;
                x.wrapping_mul(y)
            }
        }
    }

    #[inline]
    fn add(&mut self, x: usize, y: usize) -> usize {
        match x.checked_add(y) {
            Some(v) => v,
            None => {
                self.ok = false;
                x.wrapping_add(y)
            }
        }
    }

    #[inline]
    fn align_up_non_pow2(&mut self, x: usize, alignment: usize) -> usize {
        if alignment == 0 {
            self.ok = false;
            return 0;
        }
        let aligned = self.add(x, alignment - 1);
        (aligned / alignment) * alignment
    }

    #[inline]
    fn lcm(&mut self, a: usize, b: usize) -> usize {
        if a == 0 || b == 0 {
            self.ok = false;
            return 0;
        }
        let g = gcd_usize(a, b);
        self.mul(a / g, b)
    }
}

#[inline]
const fn gcd_usize(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// Exact port of `Caps::getAlignedTextureDataRowBytes`.
#[inline]
pub fn get_aligned_texture_data_row_bytes(
    row_bytes: usize,
    bytes_per_block: usize,
    texture_data_row_bytes_alignment: usize,
) -> usize {
    let mut safe = SafeMath::new();
    let alignment = safe.lcm(bytes_per_block, texture_data_row_bytes_alignment);
    let aligned = safe.align_up_non_pow2(row_bytes, alignment);
    if safe.ok {
        aligned
    } else {
        0
    }
}

/// Result of `compute_combined_buffer_size` in `UploadTask.cpp`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombinedUploadBufferPlan {
    pub combined_buffer_size: usize,
    pub min_transfer_buffer_alignment: usize,
    pub level_offsets_and_row_bytes: Vec<(usize, usize)>,
}

/// Exact port of `skgpu::graphite::compute_combined_buffer_size`.
pub fn compute_combined_buffer_size(
    required_transfer_buffer_alignment: usize,
    texture_data_row_bytes_alignment: usize,
    bytes_per_block: usize,
    compression_type: TextureCompressionType,
    mip_level_count: usize,
    base_dimensions: ISize,
) -> CombinedUploadBufferPlan {
    debug_assert!(mip_level_count >= 1);

    let min_transfer_buffer_alignment = bytes_per_block.max(required_transfer_buffer_alignment);
    if base_dimensions.width < 0 || base_dimensions.height < 0 || mip_level_count == 0 {
        return CombinedUploadBufferPlan {
            combined_buffer_size: 0,
            min_transfer_buffer_alignment,
            level_offsets_and_row_bytes: Vec::new(),
        };
    }

    let mut level_offsets_and_row_bytes = Vec::with_capacity(mip_level_count);
    let mut safe = SafeMath::new();

    let mut compressed_block_dims =
        compressed_dimensions_in_blocks(compression_type, base_dimensions);
    let mut row_bytes = safe.mul(compressed_block_dims.width as usize, bytes_per_block);
    let mut aligned_bytes_per_row = get_aligned_texture_data_row_bytes(
        row_bytes,
        bytes_per_block,
        texture_data_row_bytes_alignment,
    );

    level_offsets_and_row_bytes.push((0, aligned_bytes_per_row));
    // Matches upstream line 78: uses `baseDimensions.height()` for level 0.
    let base_size = safe.mul(aligned_bytes_per_row, base_dimensions.height as usize);
    let mut combined_buffer_size =
        safe.align_up_non_pow2(base_size, min_transfer_buffer_alignment);
    let mut level_dimensions = base_dimensions;

    for _ in 1..mip_level_count {
        level_dimensions = ISize {
            width: (level_dimensions.width / 2).max(1),
            height: (level_dimensions.height / 2).max(1),
        };
        compressed_block_dims =
            compressed_dimensions_in_blocks(compression_type, level_dimensions);
        row_bytes = safe.mul(compressed_block_dims.width as usize, bytes_per_block);
        aligned_bytes_per_row = get_aligned_texture_data_row_bytes(
            row_bytes,
            bytes_per_block,
            texture_data_row_bytes_alignment,
        );
        let size = safe.mul(aligned_bytes_per_row, compressed_block_dims.height as usize);
        let aligned_size = safe.align_up_non_pow2(size, min_transfer_buffer_alignment);

        level_offsets_and_row_bytes.push((combined_buffer_size, aligned_bytes_per_row));
        combined_buffer_size = safe.add(combined_buffer_size, aligned_size);
    }

    if !safe.ok {
        level_offsets_and_row_bytes.clear();
        return CombinedUploadBufferPlan {
            combined_buffer_size: 0,
            min_transfer_buffer_alignment,
            level_offsets_and_row_bytes,
        };
    }

    CombinedUploadBufferPlan {
        combined_buffer_size,
        min_transfer_buffer_alignment,
        level_offsets_and_row_bytes,
    }
}

/// Exact port of `UploadSource::Make` geometry & mip-level validation.
pub fn validate_upload_source_params(
    dst_rect: IRect,
    dst_is_fully_lazy: bool,
    dst_dimensions: ISize,
    dst_mipmapped: bool,
    mip_level_count: usize,
) -> bool {
    if irect_is_empty(dst_rect) {
        return false;
    }
    let full_rect = irect_make_size(dst_dimensions);
    if !dst_is_fully_lazy && !irect_contains(full_rect, dst_rect) {
        return false;
    }
    if mip_level_count != 1 && dst_rect != full_rect {
        return false;
    }
    let num_expected_levels = if dst_mipmapped {
        (compute_level_count(dst_dimensions.width, dst_dimensions.height) + 1) as usize
    } else {
        1
    };
    num_expected_levels == mip_level_count
}

/// Per-level offset and rowBytes computed for `UploadSource::MakeCompressed`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CompressedMipLevelLayout {
    pub src_offset: usize,
    pub row_bytes: usize,
}

/// Exact port of `UploadSource::MakeCompressed` mip layout computation & size check.
pub fn plan_compressed_upload_levels(
    compression: TextureCompressionType,
    dimensions: ISize,
    mipmapped: bool,
    data_size: usize,
) -> Option<Vec<CompressedMipLevelLayout>> {
    if matches!(compression, TextureCompressionType::None) {
        return None;
    }
    let num_levels = if mipmapped {
        (compute_level_count(dimensions.width, dimensions.height) + 1) as usize
    } else {
        1
    };
    let mut layouts = Vec::with_capacity(num_levels);
    let mut offset = 0usize;
    let mut cur_dims = dimensions;
    for _ in 0..num_levels {
        let row_bytes = compressed_row_bytes(compression, cur_dims.width);
        let blocks = compressed_dimensions_in_blocks(compression, cur_dims);
        // ETC2/BC1 are 8 bytes per 4x4 block; `compressed_row_bytes` gives `blocks.width * 8`.
        let level_bytes = row_bytes.checked_mul(blocks.height as usize)?;
        layouts.push(CompressedMipLevelLayout {
            src_offset: offset,
            row_bytes,
        });
        offset = offset.checked_add(level_bytes)?;
        cur_dims = ISize {
            width: (cur_dims.width / 2).max(1),
            height: (cur_dims.height / 2).max(1),
        };
    }
    if offset != data_size {
        return None;
    }
    Some(layouts)
}

/// Exact port of `UploadSource::attemptUploadOnhost` precondition checks.
#[inline]
pub const fn can_attempt_upload_on_host(
    xfer_is_identity: bool,
    is_instantiated: bool,
    texture_can_upload_on_host: bool,
    proxy_is_unique: bool,
) -> bool {
    xfer_is_identity && is_instantiated && texture_can_upload_on_host && proxy_is_unique
}

/// Planned copy data entry for one mip level in `UploadInstance::Make`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PlannedMipCopy {
    pub block_dims: ISize,
    pub buffer_offset: usize,
    pub buffer_row_bytes: usize,
    pub dst_rect: IRect,
    pub mip_level: u32,
}

/// Exact port of the per-mip loop in `UploadInstance::Make`.
pub fn plan_upload_instance_mip_copies(
    dst_rect: IRect,
    compression: TextureCompressionType,
    full_compressed_upload_size_must_align_to_block_dims: bool,
    base_buffer_offset: usize,
    level_offsets_and_row_bytes: &[(usize, usize)],
) -> Vec<PlannedMipCopy> {
    let mut result = Vec::with_capacity(level_offsets_and_row_bytes.len());
    let mut current_width = irect_width(dst_rect);
    let mut current_height = irect_height(dst_rect);

    for (mip_idx, &(dst_mip_offset, dst_row_bytes)) in level_offsets_and_row_bytes.iter().enumerate() {
        let block_dims = compressed_dimensions_in_blocks(
            compression,
            ISize {
                width: current_width,
                height: current_height,
            },
        );

        let mut copy_width = current_width;
        let mut copy_height = current_height;
        if !matches!(compression, TextureCompressionType::None)
            && full_compressed_upload_size_must_align_to_block_dims
        {
            let one_block = compressed_dimensions(compression, ISize { width: 1, height: 1 });
            copy_width = align_to_i32(copy_width, one_block.width);
            copy_height = align_to_i32(copy_height, one_block.height);
        }

        result.push(PlannedMipCopy {
            block_dims,
            buffer_offset: base_buffer_offset + dst_mip_offset,
            buffer_row_bytes: dst_row_bytes,
            dst_rect: irect_make_xywh(dst_rect.left, dst_rect.top, copy_width, copy_height),
            mip_level: mip_idx as u32,
        });

        current_width = (current_width / 2).max(1);
        current_height = (current_height / 2).max(1);
    }

    result
}

/// Result of `transform_replay_upload_copy` matching the replay-target path in
/// `UploadInstance::addCommand`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TransformedReplayCopy {
    pub has_intersection: bool,
    pub buffer_offset: usize,
    pub rect: IRect,
}

/// Exact port of the replay-target rect cropping and buffer-offset adjustment in
/// `UploadInstance::addCommand`.
pub fn transform_replay_upload_copy(
    orig_rect: IRect,
    orig_buffer_offset: usize,
    buffer_row_bytes: usize,
    bytes_per_block: usize,
    replay_translation: IPoint,
    replay_clip: IRect,
    texture_dimensions: ISize,
) -> TransformedReplayCopy {
    let dst_rect = irect_offset(orig_rect, replay_translation.x, replay_translation.y);
    let mut cropped = dst_rect;

    if !irect_is_empty(replay_clip) {
        let dst_clip = irect_offset(replay_clip, replay_translation.x, replay_translation.y);
        match irect_intersect(cropped, dst_clip) {
            Some(inter) => cropped = inter,
            None => {
                return TransformedReplayCopy {
                    has_intersection: false,
                    buffer_offset: orig_buffer_offset,
                    rect: irect_make_empty(),
                };
            }
        }
    }

    match irect_intersect(cropped, irect_make_size(texture_dimensions)) {
        Some(inter) => cropped = inter,
        None => {
            return TransformedReplayCopy {
                has_intersection: false,
                buffer_offset: orig_buffer_offset,
                rect: irect_make_empty(),
            };
        }
    }

    let dy = (cropped.top - dst_rect.top) as usize;
    let dx = (cropped.left - dst_rect.left) as usize;
    let new_offset = orig_buffer_offset + dy * buffer_row_bytes + dx * bytes_per_block;

    TransformedReplayCopy {
        has_intersection: true,
        buffer_offset: new_offset,
        rect: cropped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_task_batching_around_children() {
        let steps = plan_compute_task_steps(&[false, false, true, false, true]);
        assert_eq!(
            steps,
            vec![
                ComputeTaskStep::ComputePass { start: 0, count: 2 },
                ComputeTaskStep::ChildTask { index: 2 },
                ComputeTaskStep::ComputePass { start: 2, count: 2 },
                ComputeTaskStep::ChildTask { index: 4 },
                ComputeTaskStep::ComputePass { start: 4, count: 1 },
            ]
        );
        assert!(plan_compute_task_steps(&[]).is_empty());
    }

    #[test]
    fn render_pass_task_msaa_policies() {
        let target = ISize {
            width: 800,
            height: 600,
        };
        let draw_bounds = irect_make_xywh(100, 50, 120, 80);

        assert_eq!(
            get_msaa_size_and_resolve_offset(
                target,
                draw_bounds,
                AttachmentSizePolicy::Exact,
                LoadOp::Load
            ),
            (target, IPoint { x: 0, y: 0 })
        );
        assert_eq!(
            get_msaa_size_and_resolve_offset(
                target,
                draw_bounds,
                AttachmentSizePolicy::Approx,
                LoadOp::Load
            ),
            (get_approx_size(target), IPoint { x: 0, y: 0 })
        );
        assert_eq!(
            get_msaa_size_and_resolve_offset(
                target,
                draw_bounds,
                AttachmentSizePolicy::MsaaRenderArea,
                LoadOp::Load
            ),
            (ISize { width: 128, height: 128 }, IPoint { x: 100, y: 50 })
        );
        // Clear disables small MSAA render area
        assert_eq!(
            get_msaa_size_and_resolve_offset(
                target,
                draw_bounds,
                AttachmentSizePolicy::MsaaRenderArea,
                LoadOp::Clear
            ),
            (get_approx_size(target), IPoint { x: 0, y: 0 })
        );
    }

    #[test]
    fn task_list_aggregator() {
        let mut agg = TaskListAggregator::new(3);
        agg.record_null();
        assert!(agg.record_status(TaskStatus::Discard));
        assert!(agg.record_status(TaskStatus::Discard));
        assert_eq!(agg.finish(), TaskStatus::Discard);

        let mut agg2 = TaskListAggregator::new(2);
        assert!(agg2.record_status(TaskStatus::Success));
        assert!(!agg2.record_status(TaskStatus::Fail));
        assert_eq!(agg2.finish(), TaskStatus::Fail);

        assert_eq!(find_last_non_null_index(&[true, false, true, false]), Some(2));
        assert_eq!(find_last_non_null_index(&[false, false]), None);
    }

    #[test]
    fn upload_combined_buffer_and_replay_crop() {
        let plan = compute_combined_buffer_size(
            256,
            256,
            4,
            TextureCompressionType::None,
            3,
            ISize {
                width: 16,
                height: 16,
            },
        );
        // Level 0: rowBytes=64 -> aligned 256, height=16 => 4096 (aligned 256)
        // Level 1: 8x8 -> aligned 256 * 8 = 2048 -> offset 4096
        // Level 2: 4x4 -> aligned 256 * 4 = 1024 -> offset 6144
        assert_eq!(plan.min_transfer_buffer_alignment, 256);
        assert_eq!(plan.combined_buffer_size, 7168);
        assert_eq!(
            plan.level_offsets_and_row_bytes,
            vec![(0, 256), (4096, 256), (6144, 256)]
        );

        // Compressed mip levels check (8x8 ETC2 mipmapped = 56 bytes across 4 levels)
        let comp = plan_compressed_upload_levels(
            TextureCompressionType::ETC2RGB8Unorm,
            ISize {
                width: 8,
                height: 8,
            },
            true,
            56,
        )
        .unwrap();
        assert_eq!(comp.len(), 4);
        assert_eq!(comp[0], CompressedMipLevelLayout { src_offset: 0, row_bytes: 16 });
        assert_eq!(comp[1], CompressedMipLevelLayout { src_offset: 32, row_bytes: 8 });
        assert_eq!(comp[2], CompressedMipLevelLayout { src_offset: 40, row_bytes: 8 });
        assert_eq!(comp[3], CompressedMipLevelLayout { src_offset: 48, row_bytes: 8 });

        // Replay crop adjusts buffer offset by cropped (dx, dy)
        let crop = transform_replay_upload_copy(
            irect_make_xywh(10, 20, 40, 40),
            1000,
            256,
            4,
            IPoint { x: -15, y: -25 }, // dstRect becomes (-5, -5, 35, 35)
            irect_make_empty(),
            ISize {
                width: 100,
                height: 100,
            },
        );
        assert!(crop.has_intersection);
        assert_eq!(crop.rect, irect_make_xywh(0, 0, 35, 35));
        // dy = 5, dx = 5 => + 5*256 + 5*4 = +1300
        assert_eq!(crop.buffer_offset, 2300);
    }

    #[test]
    fn upload_source_validation() {
        let dims = ISize {
            width: 32,
            height: 32,
        };
        assert!(validate_upload_source_params(
            irect_make_xywh(0, 0, 32, 32),
            false,
            dims,
            false,
            1
        ));
        assert!(validate_upload_source_params(
            irect_make_xywh(0, 0, 32, 32),
            false,
            dims,
            true,
            6 // 32,16,8,4,2,1
        ));
        assert!(!validate_upload_source_params(
            irect_make_xywh(0, 0, 16, 16),
            false,
            dims,
            true,
            6 // partial rect not allowed with mips
        ));
        assert!(!validate_upload_source_params(
            irect_make_empty(),
            false,
            dims,
            false,
            1
        ));
    }
}
