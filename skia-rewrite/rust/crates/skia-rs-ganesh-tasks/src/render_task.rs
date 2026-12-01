//! Safe Rust port of `GrRenderTask.cpp` and concrete leaf render tasks:
//! `GrBufferTransferRenderTask`, `GrBufferUpdateRenderTask`, `GrCopyRenderTask`,
//! `GrTextureResolveRenderTask`, `GrTransferFromRenderTask`, `GrWaitRenderTask`,
//! and `GrWritePixelsRenderTask`.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, Ordering};

use skia_rs_geometry::IRect;

/// Sentinel invalid unique ID matching Skia's `SK_InvalidUniqueID` (0).
pub const SK_INVALID_UNIQUE_ID: u32 = 0;

/// Global atomic counter for `GrRenderTask::CreateUniqueID()`.
static NEXT_RENDER_TASK_ID: AtomicU32 = AtomicU32::new(1);

/// Generates the next non-zero unique ID for a `GrRenderTask`, wrapping past 0.
pub fn create_unique_id() -> u32 {
    loop {
        let id = NEXT_RENDER_TASK_ID.fetch_add(1, Ordering::Relaxed);
        if id != SK_INVALID_UNIQUE_ID {
            return id;
        }
    }
}

/// Bitflags matching `GrRenderTask::Flags` verbatim.
pub mod task_flags {
    /// Task can no longer accept dependencies.
    pub const CLOSED: u32 = 0x01;
    /// Task has been disowned by its `GrDrawingManager`.
    pub const DISOWNED: u32 = 0x02;
    /// Task is marked skippable.
    pub const SKIPPABLE: u32 = 0x04;
    /// Task is an atlas task.
    pub const ATLAS: u32 = 0x08;
    /// No task may be reordered relative to this task.
    pub const BLOCKS_REORDERING: u32 = 0x10;
    /// Topological sort output marker.
    pub const WAS_OUTPUT: u32 = 0x20;
    /// Topological sort temporary DFS mark.
    pub const TEMP_MARK: u32 = 0x40;
    /// Shift for the 25-bit topological sort index stored in `fFlags`.
    pub const INDEX_SHIFT: u32 = 7;
    /// Exclusive upper bound for the 25-bit topological sort index.
    pub const MAX_INDEX: u32 = 1 << 25;
}

/// Helper wrapping `GrRenderTask::fFlags` bit operations and index packing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaskFlags(pub u32);

impl TaskFlags {
    pub const fn new(bits: u32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn is_set(self, flag: u32) -> bool {
        (self.0 & flag) != 0
    }

    pub fn set(&mut self, flag: u32) {
        self.0 |= flag;
    }

    pub fn reset(&mut self, flag: u32) {
        self.0 &= !flag;
    }

    pub const fn is_closed(self) -> bool {
        self.is_set(task_flags::CLOSED)
    }

    pub const fn is_disowned(self) -> bool {
        self.is_set(task_flags::DISOWNED)
    }

    pub const fn is_skippable(self) -> bool {
        self.is_set(task_flags::SKIPPABLE)
    }

    pub const fn is_atlas(self) -> bool {
        self.is_set(task_flags::ATLAS)
    }

    pub const fn blocks_reordering(self) -> bool {
        self.is_set(task_flags::BLOCKS_REORDERING)
    }

    pub const fn was_output(self) -> bool {
        self.is_set(task_flags::WAS_OUTPUT)
    }

    pub const fn is_temp_marked(self) -> bool {
        self.is_set(task_flags::TEMP_MARK)
    }

    /// Sets the topological sort index into the upper 25 bits of `fFlags`
    /// and sets `WAS_OUTPUT` (matching `GrRenderTask::TopoSortTraits::Output`).
    pub fn set_topo_output(&mut self, index: u32) {
        debug_assert!(!self.was_output());
        debug_assert!(index < task_flags::MAX_INDEX);
        self.0 |= index << task_flags::INDEX_SHIFT;
        self.0 |= task_flags::WAS_OUTPUT;
    }

    /// Retrieves the topological sort index from `fFlags`.
    pub const fn topo_index(self) -> u32 {
        debug_assert!(self.was_output());
        self.0 >> task_flags::INDEX_SHIFT
    }
}

/// Mirror of `GrRenderTask::ExpectedOutcome`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ExpectedOutcome {
    TargetUnchanged = 0,
    TargetDirty = 1,
}

impl ExpectedOutcome {
    pub const fn from_bool(target_dirty: bool) -> Self {
        if target_dirty {
            Self::TargetDirty
        } else {
            Self::TargetUnchanged
        }
    }
}

/// Mirror of `GrRenderTask::ExecutionResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExecutionResult {
    pub any_task_executed: bool,
    pub all_tasks_successful: bool,
}

impl Default for ExecutionResult {
    fn default() -> Self {
        Self {
            any_task_executed: false,
            all_tasks_successful: true,
        }
    }
}

impl ExecutionResult {
    pub const fn ran_but_failed() -> Self {
        Self {
            any_task_executed: true,
            all_tasks_successful: false,
        }
    }

    pub const fn ran_and_succeeded() -> Self {
        Self {
            any_task_executed: true,
            all_tasks_successful: true,
        }
    }

    pub const fn ran(success: bool) -> Self {
        Self {
            any_task_executed: true,
            all_tasks_successful: success,
        }
    }

    pub fn accum(&mut self, other: Self) {
        self.any_task_executed |= other.any_task_executed;
        self.all_tasks_successful &= other.all_tasks_successful;
    }
}

/// Bitflags matching `GrSurfaceProxy::ResolveFlags`.
pub mod resolve_flags {
    pub const NONE: u32 = 0;
    pub const MSAA: u32 = 1 << 0;
    pub const MIPMAPS: u32 = 1 << 1;
}

/// Decision produced by `GrRenderTask::makeClosed()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MakeClosedPlan {
    pub mark_msaa_dirty: bool,
    pub mark_mipmaps_dirty: bool,
    pub close_and_attach_resolve_task: bool,
    pub new_flags: u32,
}

/// Plans the state transitions of `GrRenderTask::makeClosed()` after `onMakeClosed()` returns.
pub fn plan_make_closed(
    current_flags: u32,
    outcome: ExpectedOutcome,
    target_requires_manual_msaa_resolve: bool,
    target_is_mipmapped_texture: bool,
    has_texture_resolve_task: bool,
) -> MakeClosedPlan {
    let mut flags = TaskFlags::new(current_flags);
    let dirty = outcome == ExpectedOutcome::TargetDirty;
    let mark_msaa_dirty = dirty && target_requires_manual_msaa_resolve;
    let mark_mipmaps_dirty = dirty && target_is_mipmapped_texture;
    flags.set(task_flags::CLOSED);
    MakeClosedPlan {
        mark_msaa_dirty,
        mark_mipmaps_dirty,
        close_and_attach_resolve_task: has_texture_resolve_task,
        new_flags: flags.bits(),
    }
}

/// Inputs describing a surface-based dependency passed to `GrRenderTask::addDependency()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceDependencyInput {
    pub is_self_read: bool,
    pub has_depended_on_task: bool,
    pub already_depends_on_task: bool,
    pub depended_on_is_resolve_task: bool,
    pub depended_on_is_atlas: bool,
    pub requires_manual_msaa_resolve: bool,
    pub is_msaa_dirty: bool,
    pub requested_mipmapped: bool,
    pub is_texture_proxy: bool,
    pub texture_is_mipmapped: bool,
    pub texture_mipmaps_dirty: bool,
    pub texture_is_deferred: bool,
    pub has_existing_resolve_task: bool,
}

/// Actions to execute for `GrRenderTask::addDependency(GrDrawingManager*, GrSurfaceProxy*, ...)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceDependencyPlan {
    pub is_noop: bool,
    pub close_depended_on_task: bool,
    pub resolve_flags: u32,
    pub allocate_resolve_task: bool,
    pub route_to_resolve_task: bool,
    pub add_deferred_proxy: bool,
    pub assert_deferred_proxy_present: bool,
    pub add_task_dependency: bool,
}

/// Plans `GrRenderTask::addDependency(GrDrawingManager*, GrSurfaceProxy*, ...)`.
pub fn plan_surface_dependency(inp: SurfaceDependencyInput) -> SurfaceDependencyPlan {
    if inp.is_self_read {
        return SurfaceDependencyPlan {
            is_noop: true,
            close_depended_on_task: false,
            resolve_flags: resolve_flags::NONE,
            allocate_resolve_task: false,
            route_to_resolve_task: false,
            add_deferred_proxy: false,
            assert_deferred_proxy_present: false,
            add_task_dependency: false,
        };
    }

    let mut already_dependent = false;
    let mut keep_depended_on_task = inp.has_depended_on_task;
    let mut close_depended_on_task = false;

    if keep_depended_on_task {
        if inp.already_depends_on_task || inp.depended_on_is_resolve_task {
            already_dependent = true;
            keep_depended_on_task = false;
        } else if !inp.depended_on_is_atlas {
            close_depended_on_task = true;
        }
    }

    let mut rflags = resolve_flags::NONE;
    if inp.requires_manual_msaa_resolve && inp.is_msaa_dirty {
        rflags |= resolve_flags::MSAA;
    }
    if inp.requested_mipmapped
        && inp.is_texture_proxy
        && inp.texture_is_mipmapped
        && inp.texture_mipmaps_dirty
    {
        rflags |= resolve_flags::MIPMAPS;
    }

    if rflags != resolve_flags::NONE {
        return SurfaceDependencyPlan {
            is_noop: false,
            close_depended_on_task,
            resolve_flags: rflags,
            allocate_resolve_task: !inp.has_existing_resolve_task,
            route_to_resolve_task: true,
            add_deferred_proxy: false,
            assert_deferred_proxy_present: false,
            add_task_dependency: false,
        };
    }

    let is_deferred = inp.is_texture_proxy && inp.texture_is_deferred;
    SurfaceDependencyPlan {
        is_noop: false,
        close_depended_on_task,
        resolve_flags: resolve_flags::NONE,
        allocate_resolve_task: false,
        route_to_resolve_task: false,
        add_deferred_proxy: is_deferred && !already_dependent,
        assert_deferred_proxy_present: is_deferred && already_dependent,
        add_task_dependency: keep_depended_on_task,
    }
}

/// Checks whether `target_id` appears in `slice`.
pub fn slice_contains_id(ids: &[u64], needle: u64) -> bool {
    ids.iter().any(|&x| x == needle)
}

/// Finds the first occurrence of `to_replace` in `ids` and replaces it with `replace_with`.
/// Returns `true` if a replacement occurred (matching `GrRenderTask::replaceDependency` /
/// `replaceDependent`).
pub fn replace_first_id(ids: &mut [u64], to_replace: u64, replace_with: u64) -> bool {
    for slot in ids.iter_mut() {
        if *slot == to_replace {
            *slot = replace_with;
            return true;
        }
    }
    false
}

/// Computes `GrNativeRect::MakeIRectRelativeTo(origin, rtHeight, devRect)`.
pub fn make_native_irect(bottom_left_origin: bool, surface_height: i32, dev_rect: IRect) -> IRect {
    let x = dev_rect.left;
    let width = dev_rect.width();
    let height = dev_rect.height();
    let y = if bottom_left_origin {
        surface_height - dev_rect.top - height
    } else {
        dev_rect.top
    };
    IRect::make_ltrb(x, y, x.wrapping_add(width), y.wrapping_add(height))
}

/// Formats `GrRenderTask::dump()` output matching Skia's `GPU_TEST_UTILS` dump format.
pub fn format_render_task_dump(
    label: &str,
    indent: &str,
    task_name: &str,
    unique_id: u32,
    target_dumps: &[&str],
    print_dependencies: bool,
    dependency_ids: &[u32],
    dependent_ids: &[u32],
    close: bool,
) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{}{} --------------------------------------------------------------",
        indent, label
    );
    let _ = writeln!(out, "{}{} task - renderTaskID: {}", indent, task_name, unique_id);
    if !target_dumps.is_empty() {
        let _ = writeln!(out, "{}Targets: ", indent);
        for td in target_dumps {
            let _ = writeln!(out, "{}{}", indent, td);
        }
    }
    if print_dependencies {
        let _ = write!(out, "{}I rely On ({}): ", indent, dependency_ids.len());
        for &id in dependency_ids {
            let _ = write!(out, "{}, ", id);
        }
        out.push('\n');

        let _ = write!(out, "{}({}) Rely On Me: ", indent, dependent_ids.len());
        for &id in dependent_ids {
            let _ = write!(out, "{}, ", id);
        }
        out.push('\n');
    }
    if close {
        let _ = writeln!(
            out,
            "{}--------------------------------------------------------------\n",
            indent
        );
    }
    out
}

/// Plan returned by `plan_resolve_add_proxy` for `GrTextureResolveRenderTask::addProxy()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveAddProxyPlan {
    /// Index of existing entry if already in `fTargets`, or `None` if a new entry must be pushed.
    pub existing_index: Option<usize>,
    /// Newly added flags (`~old & flags` for existing, or `flags` for new).
    pub delta_flags: u32,
    /// Merged flags to store in `fResolves[idx].fFlags`.
    pub merged_flags: u32,
    /// Whether MSAA dirty rect must be captured and proxy marked MSAA-resolved.
    pub capture_msaa_dirty_rect: bool,
    /// Whether texture mipmaps must be marked clean.
    pub mark_mipmaps_clean: bool,
    /// Whether `addDependency` + `addTarget` must be invoked (true for new proxies).
    pub attach_new_proxy: bool,
}

/// Plans `GrTextureResolveRenderTask::addProxy()`.
pub fn plan_resolve_add_proxy(
    existing_index_and_flags: Option<(usize, u32)>,
    requested_flags: u32,
) -> ResolveAddProxyPlan {
    match existing_index_and_flags {
        Some((idx, old_flags)) => {
            let delta = (!old_flags) & requested_flags;
            let merged = old_flags | requested_flags;
            ResolveAddProxyPlan {
                existing_index: Some(idx),
                delta_flags: delta,
                merged_flags: merged,
                capture_msaa_dirty_rect: (delta & resolve_flags::MSAA) != 0,
                mark_mipmaps_clean: (delta & resolve_flags::MIPMAPS) != 0,
                attach_new_proxy: false,
            }
        }
        None => ResolveAddProxyPlan {
            existing_index: None,
            delta_flags: requested_flags,
            merged_flags: requested_flags,
            capture_msaa_dirty_rect: (requested_flags & resolve_flags::MSAA) != 0,
            mark_mipmaps_clean: (requested_flags & resolve_flags::MIPMAPS) != 0,
            attach_new_proxy: true,
        },
    }
}

/// Computes remaining resolve flags after an MSAA resolve succeeds.
pub const fn clear_msaa_resolve_flag(flags: u32) -> u32 {
    flags & !resolve_flags::MSAA
}

/// Computes remaining resolve flags after mipmap regeneration succeeds (or wasn't dirty).
pub const fn clear_mipmap_resolve_flag(flags: u32) -> u32 {
    flags & !resolve_flags::MIPMAPS
}

/// Mirrors `SkIRect::contains(const SkIRect& r)` verbatim.
fn irect_contains(outer: IRect, inner: IRect) -> bool {
    !inner.is_empty()
        && !outer.is_empty()
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Validates `GrCopyRenderTask::Make()` containment invariants.
pub fn validate_copy_rects(
    dst_width: i32,
    dst_height: i32,
    dst_rect: IRect,
    src_width: i32,
    src_height: i32,
    src_rect: IRect,
) -> bool {
    let dst_bounds = IRect::from_wh(dst_width, dst_height);
    let src_bounds = IRect::from_wh(src_width, src_height);
    irect_contains(dst_bounds, dst_rect) && irect_contains(src_bounds, src_rect)
}

/// Plans the native src/dst rects for `GrCopyRenderTask::onExecute()`.
pub fn compute_copy_native_rects(
    bottom_left_origin: bool,
    src_height: i32,
    src_rect: IRect,
    dst_height: i32,
    dst_rect: IRect,
) -> (IRect, IRect) {
    (
        make_native_irect(bottom_left_origin, src_height, src_rect),
        make_native_irect(bottom_left_origin, dst_height, dst_rect),
    )
}

/// Flags set by `GrBufferTransferRenderTask` and `GrBufferUpdateRenderTask` constructors.
pub const fn buffer_task_initial_flags() -> u32 {
    task_flags::BLOCKS_REORDERING
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_ids_are_nonzero_and_monotonic() {
        let a = create_unique_id();
        let b = create_unique_id();
        assert_ne!(a, SK_INVALID_UNIQUE_ID);
        assert_ne!(b, SK_INVALID_UNIQUE_ID);
        assert!(b > a || b == 1);
    }

    #[test]
    fn task_flags_and_topo_index_packing() {
        let mut f = TaskFlags::default();
        assert!(!f.is_closed());
        f.set(task_flags::CLOSED | task_flags::ATLAS);
        assert!(f.is_closed());
        assert!(f.is_atlas());
        assert!(!f.is_disowned());

        f.set_topo_output(42);
        assert!(f.was_output());
        assert_eq!(f.topo_index(), 42);
        assert!(f.is_closed());
        assert!(f.is_atlas());

        f.set(task_flags::TEMP_MARK);
        assert!(f.is_temp_marked());
        f.reset(task_flags::TEMP_MARK);
        assert!(!f.is_temp_marked());
        assert_eq!(f.topo_index(), 42);
    }

    #[test]
    fn execution_result_accumulation() {
        let mut acc = ExecutionResult::default();
        assert!(!acc.any_task_executed);
        assert!(acc.all_tasks_successful);

        acc.accum(ExecutionResult::ran_and_succeeded());
        assert!(acc.any_task_executed);
        assert!(acc.all_tasks_successful);

        acc.accum(ExecutionResult::ran_but_failed());
        assert!(acc.any_task_executed);
        assert!(!acc.all_tasks_successful);
    }

    #[test]
    fn plan_make_closed_marks_dirty_and_closes_resolve() {
        let plan = plan_make_closed(0, ExpectedOutcome::TargetDirty, true, true, true);
        assert!(plan.mark_msaa_dirty);
        assert!(plan.mark_mipmaps_dirty);
        assert!(plan.close_and_attach_resolve_task);
        assert!(TaskFlags::new(plan.new_flags).is_closed());

        let unchanged = plan_make_closed(0, ExpectedOutcome::TargetUnchanged, true, true, false);
        assert!(!unchanged.mark_msaa_dirty);
        assert!(!unchanged.mark_mipmaps_dirty);
        assert!(!unchanged.close_and_attach_resolve_task);
    }

    #[test]
    fn plan_surface_dependency_self_read_and_resolves() {
        let self_plan = plan_surface_dependency(SurfaceDependencyInput {
            is_self_read: true,
            has_depended_on_task: true,
            already_depends_on_task: false,
            depended_on_is_resolve_task: false,
            depended_on_is_atlas: false,
            requires_manual_msaa_resolve: false,
            is_msaa_dirty: false,
            requested_mipmapped: false,
            is_texture_proxy: false,
            texture_is_mipmapped: false,
            texture_mipmaps_dirty: false,
            texture_is_deferred: false,
            has_existing_resolve_task: false,
        });
        assert!(self_plan.is_noop);

        let resolve_plan = plan_surface_dependency(SurfaceDependencyInput {
            is_self_read: false,
            has_depended_on_task: true,
            already_depends_on_task: false,
            depended_on_is_resolve_task: false,
            depended_on_is_atlas: false,
            requires_manual_msaa_resolve: true,
            is_msaa_dirty: true,
            requested_mipmapped: true,
            is_texture_proxy: true,
            texture_is_mipmapped: true,
            texture_mipmaps_dirty: true,
            texture_is_deferred: false,
            has_existing_resolve_task: false,
        });
        assert!(!resolve_plan.is_noop);
        assert!(resolve_plan.close_depended_on_task);
        assert_eq!(
            resolve_plan.resolve_flags,
            resolve_flags::MSAA | resolve_flags::MIPMAPS
        );
        assert!(resolve_plan.allocate_resolve_task);
        assert!(resolve_plan.route_to_resolve_task);
        assert!(!resolve_plan.add_task_dependency);

        // Non-mipmapped texture with mipmap filter requested: downgrade to kNo, no resolve.
        let downgrade = plan_surface_dependency(SurfaceDependencyInput {
            is_self_read: false,
            has_depended_on_task: true,
            already_depends_on_task: false,
            depended_on_is_resolve_task: false,
            depended_on_is_atlas: true,
            requires_manual_msaa_resolve: false,
            is_msaa_dirty: false,
            requested_mipmapped: true,
            is_texture_proxy: true,
            texture_is_mipmapped: false,
            texture_mipmaps_dirty: true,
            texture_is_deferred: true,
            has_existing_resolve_task: false,
        });
        assert!(!downgrade.close_depended_on_task); // atlas task not closed
        assert!(!downgrade.route_to_resolve_task);
        assert!(downgrade.add_deferred_proxy);
        assert!(downgrade.add_task_dependency);
    }

    #[test]
    fn resolve_add_proxy_merges_and_deltas_flags() {
        let p_new = plan_resolve_add_proxy(None, resolve_flags::MSAA);
        assert_eq!(p_new.existing_index, None);
        assert_eq!(p_new.delta_flags, resolve_flags::MSAA);
        assert!(p_new.capture_msaa_dirty_rect);
        assert!(!p_new.mark_mipmaps_clean);
        assert!(p_new.attach_new_proxy);

        let p_upd = plan_resolve_add_proxy(
            Some((2, resolve_flags::MSAA)),
            resolve_flags::MSAA | resolve_flags::MIPMAPS,
        );
        assert_eq!(p_upd.existing_index, Some(2));
        assert_eq!(p_upd.delta_flags, resolve_flags::MIPMAPS);
        assert_eq!(
            p_upd.merged_flags,
            resolve_flags::MSAA | resolve_flags::MIPMAPS
        );
        assert!(!p_upd.capture_msaa_dirty_rect);
        assert!(p_upd.mark_mipmaps_clean);
        assert!(!p_upd.attach_new_proxy);
    }

    #[test]
    fn native_irect_top_left_vs_bottom_left() {
        let dev = IRect::make_ltrb(10, 20, 40, 60);
        assert_eq!(make_native_irect(false, 100, dev), IRect::make_ltrb(10, 20, 40, 60));
        assert_eq!(make_native_irect(true, 100, dev), IRect::make_ltrb(10, 40, 40, 80));
    }

    #[test]
    fn copy_rect_validation() {
        assert!(validate_copy_rects(
            100,
            100,
            IRect::make_ltrb(10, 10, 30, 30),
            64,
            64,
            IRect::make_ltrb(0, 0, 64, 64)
        ));
        assert!(!validate_copy_rects(
            100,
            100,
            IRect::make_ltrb(90, 10, 110, 30),
            64,
            64,
            IRect::make_ltrb(0, 0, 64, 64)
        ));
    }

    #[test]
    fn dump_format_matches_skia() {
        let s = format_render_task_dump(
            "task 0/1",
            "  ",
            "Copy",
            7,
            &["proxyA"],
            true,
            &[3, 5],
            &[9],
            true,
        );
        assert!(s.contains("  task 0/1 --------------------------------------------------------------\n"));
        assert!(s.contains("  Copy task - renderTaskID: 7\n"));
        assert!(s.contains("  Targets: \n  proxyA\n"));
        assert!(s.contains("  I rely On (2): 3, 5, \n"));
        assert!(s.contains("  (1) Rely On Me: 9, \n"));
    }
}
