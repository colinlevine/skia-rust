//! Safe Rust implementation of `src/gpu/ganesh/vk/GrVkRenderPass.cpp` and
//! `src/gpu/ganesh/vk/GrVkFramebuffer.cpp`.
//!
//! Covers attachment description layout/load-store planning, subpass & self-dependency
//! / load-from-resolve planning, clear value counting, attachment index queries,
//! render pass compatibility & load/store equality checks, key generation, and
//! framebuffer attachment assembly.

use skia_rs_gpu_vk_shared::utils::sample_count_to_vk_sample_count;
use skia_rs_gpu_vk_shared::vk_types::VK_FORMAT_UNDEFINED;

use crate::vk_constants::{
    VK_ACCESS_COLOR_ATTACHMENT_READ_BIT, VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT,
    VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT, VK_ACCESS_INPUT_ATTACHMENT_READ_BIT,
    VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ATTACHMENT_LOAD_OP_DONT_CARE, VK_ATTACHMENT_LOAD_OP_LOAD,
    VK_ATTACHMENT_STORE_OP_DONT_CARE, VK_ATTACHMENT_STORE_OP_STORE, VK_ATTACHMENT_UNUSED,
    VK_DEPENDENCY_BY_REGION_BIT, VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
    VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL, VK_IMAGE_LAYOUT_GENERAL,
    VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL, VK_IMAGE_LAYOUT_UNDEFINED,
    VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT, VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT,
};

// ============================================================================
// Flags & Data Types mirroring GrVkRenderPass.h
// ============================================================================

pub const ATTACHMENT_FLAG_COLOR: u32 = 0x1;
pub const ATTACHMENT_FLAG_STENCIL: u32 = 0x2;
pub const ATTACHMENT_FLAG_RESOLVE: u32 = 0x4;
pub const ATTACHMENT_FLAG_EXTERNAL: u32 = 0x8;

pub const SELF_DEP_NONE: u32 = 0;
pub const SELF_DEP_FOR_INPUT_ATTACHMENT: u32 = 1 << 0;
pub const SELF_DEP_FOR_NON_COHERENT_ADV_BLEND: u32 = 1 << 1;

/// Mirrors `GrVkRenderPass::LoadFromResolve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum LoadFromResolve {
    No = 0,
    Load = 1,
}

impl LoadFromResolve {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::No),
            1 => Some(Self::Load),
            _ => None,
        }
    }
}

/// Mirrors `GrVkRenderPass::LoadStoreOps`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct LoadStoreOps {
    pub load_op: u32,
    pub store_op: u32,
}

impl LoadStoreOps {
    pub const BASIC: Self = Self {
        load_op: VK_ATTACHMENT_LOAD_OP_LOAD,
        store_op: VK_ATTACHMENT_STORE_OP_STORE,
    };

    pub const DISCARD: Self = Self {
        load_op: VK_ATTACHMENT_LOAD_OP_DONT_CARE,
        store_op: VK_ATTACHMENT_STORE_OP_DONT_CARE,
    };

    #[inline]
    pub const fn new(load_op: u32, store_op: u32) -> Self {
        Self { load_op, store_op }
    }
}

/// Mirrors `GrVkRenderPass::AttachmentsDescriptor::AttachmentDesc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct AttachmentDesc {
    pub format: u32,
    pub samples: i32,
    pub load_store_ops: LoadStoreOps,
}

impl AttachmentDesc {
    #[inline]
    pub const fn default_desc() -> Self {
        Self {
            format: VK_FORMAT_UNDEFINED,
            samples: 0,
            load_store_ops: LoadStoreOps::BASIC,
        }
    }

    #[inline]
    pub const fn new(format: u32, samples: i32) -> Self {
        Self {
            format,
            samples,
            load_store_ops: LoadStoreOps::BASIC,
        }
    }

    #[inline]
    pub const fn is_compatible(&self, other: &Self) -> bool {
        self.format == other.format && self.samples == other.samples
    }
}

/// Mirrors `GrVkRenderPass::AttachmentsDescriptor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct AttachmentsDescriptor {
    pub color: AttachmentDesc,
    pub resolve: AttachmentDesc,
    pub stencil: AttachmentDesc,
    pub attachment_count: u32,
}

impl AttachmentsDescriptor {
    #[inline]
    pub const fn new() -> Self {
        Self {
            color: AttachmentDesc::default_desc(),
            resolve: AttachmentDesc::default_desc(),
            stencil: AttachmentDesc::default_desc(),
            attachment_count: 0,
        }
    }
}

impl Default for AttachmentsDescriptor {
    fn default() -> Self {
        Self::new()
    }
}

// ============================================================================
// Vulkan RenderPass structure planning
// ============================================================================

/// Mirrors `VkAttachmentDescription`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PlannedVkAttachmentDescription {
    pub flags: u32,
    pub format: u32,
    pub samples: u32,
    pub load_op: u32,
    pub store_op: u32,
    pub stencil_load_op: u32,
    pub stencil_store_op: u32,
    pub initial_layout: u32,
    pub final_layout: u32,
}

/// Mirrors `VkAttachmentReference`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PlannedVkAttachmentRef {
    pub attachment: u32,
    pub layout: u32,
}

/// Mirrors `VkSubpassDependency`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PlannedVkSubpassDependency {
    pub src_subpass: u32,
    pub dst_subpass: u32,
    pub src_stage_mask: u32,
    pub dst_stage_mask: u32,
    pub src_access_mask: u32,
    pub dst_access_mask: u32,
    pub dependency_flags: u32,
}

/// Sets up a single `VkAttachmentDescription`, matching `setup_vk_attachment_description`.
pub fn setup_vk_attachment_description(
    desc: &AttachmentDesc,
    start_layout: u32,
    end_layout: u32,
) -> Option<PlannedVkAttachmentDescription> {
    let samples = sample_count_to_vk_sample_count(desc.samples as u32)?;
    let (load_op, store_op, stencil_load_op, stencil_store_op) = match start_layout {
        VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL
        | VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
        | VK_IMAGE_LAYOUT_GENERAL => (
            desc.load_store_ops.load_op,
            desc.load_store_ops.store_op,
            VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            VK_ATTACHMENT_STORE_OP_DONT_CARE,
        ),
        VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL => (
            VK_ATTACHMENT_LOAD_OP_DONT_CARE,
            VK_ATTACHMENT_STORE_OP_DONT_CARE,
            desc.load_store_ops.load_op,
            desc.load_store_ops.store_op,
        ),
        _ => return None,
    };

    let final_layout = if end_layout == VK_IMAGE_LAYOUT_UNDEFINED {
        start_layout
    } else {
        end_layout
    };

    Some(PlannedVkAttachmentDescription {
        flags: 0,
        format: desc.format,
        samples,
        load_op,
        store_op,
        stencil_load_op,
        stencil_store_op,
        initial_layout: start_layout,
        final_layout,
    })
}

/// Complete planned `VkRenderPassCreateInfo` components produced by `GrVkRenderPass::Create`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct RenderPassCreatePlan {
    pub attachments: [PlannedVkAttachmentDescription; 3],
    pub attachment_count: u32,
    pub color_ref: PlannedVkAttachmentRef,
    pub resolve_ref: PlannedVkAttachmentRef,
    pub resolve_load_input_ref: PlannedVkAttachmentRef,
    pub stencil_ref: PlannedVkAttachmentRef,
    pub main_subpass_index: u32,
    pub subpass_count: u32,
    pub main_color_attachment_count: u32,
    pub main_has_input_attachment: bool,
    pub main_has_resolve_attachment: bool,
    pub has_load_subpass: bool,
    pub dependencies: [PlannedVkSubpassDependency; 2],
    pub dependency_count: u32,
    pub clear_value_count: u32,
    pub updated_descriptor: AttachmentsDescriptor,
}

/// Resolves `LoadStoreOps` for `GrVkRenderPass::CreateSimple`.
#[inline]
pub const fn simple_render_pass_color_ops(load_from_resolve: LoadFromResolve) -> LoadStoreOps {
    match load_from_resolve {
        LoadFromResolve::No => LoadStoreOps::BASIC,
        LoadFromResolve::Load => LoadStoreOps::DISCARD,
    }
}

/// Plans all attachment descriptions, references, subpasses, dependencies, and clear value count
/// for `GrVkRenderPass::Create`.
pub fn plan_render_pass_create(
    attachment_flags: u32,
    mut desc: AttachmentsDescriptor,
    color_op: LoadStoreOps,
    resolve_op: LoadStoreOps,
    stencil_op: LoadStoreOps,
    self_dep_flags: u32,
    load_from_resolve: LoadFromResolve,
) -> Option<RenderPassCreatePlan> {
    let mut attachments = [PlannedVkAttachmentDescription::default(); 3];
    let mut current_attachment = 0u32;

    let main_subpass = match load_from_resolve {
        LoadFromResolve::Load => 1u32,
        LoadFromResolve::No => 0u32,
    };

    let mut color_ref = PlannedVkAttachmentRef {
        attachment: VK_ATTACHMENT_UNUSED,
        layout: VK_IMAGE_LAYOUT_UNDEFINED,
    };
    let mut resolve_ref = PlannedVkAttachmentRef::default();
    let mut resolve_load_input_ref = PlannedVkAttachmentRef::default();
    let mut stencil_ref = PlannedVkAttachmentRef {
        attachment: VK_ATTACHMENT_UNUSED,
        layout: VK_IMAGE_LAYOUT_UNDEFINED,
    };

    let mut main_color_attachment_count = 0u32;
    let mut main_has_input_attachment = false;
    let mut main_has_resolve_attachment = false;
    let mut has_load_subpass = false;
    let mut clear_value_count = 0u32;

    let mut dependencies = [PlannedVkSubpassDependency::default(); 2];
    let mut dependency_count = 0u32;

    if (attachment_flags & ATTACHMENT_FLAG_COLOR) != 0 {
        let needs_general = (self_dep_flags & SELF_DEP_FOR_INPUT_ATTACHMENT) != 0;
        let layout = if needs_general {
            VK_IMAGE_LAYOUT_GENERAL
        } else {
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL
        };
        desc.color.load_store_ops = color_op;
        attachments[current_attachment as usize] =
            setup_vk_attachment_description(&desc.color, layout, layout)?;
        color_ref = PlannedVkAttachmentRef {
            attachment: current_attachment,
            layout,
        };
        current_attachment += 1;
        main_color_attachment_count = 1;

        if self_dep_flags != SELF_DEP_NONE {
            let mut dep = PlannedVkSubpassDependency {
                src_subpass: main_subpass,
                dst_subpass: main_subpass,
                src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dst_stage_mask: 0,
                src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dst_access_mask: 0,
                dependency_flags: VK_DEPENDENCY_BY_REGION_BIT,
            };
            if (self_dep_flags & SELF_DEP_FOR_NON_COHERENT_ADV_BLEND) != 0 {
                dep.dst_stage_mask |= VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT;
                dep.dst_access_mask |= VK_ACCESS_COLOR_ATTACHMENT_READ_NONCOHERENT_BIT_EXT;
            }
            if (self_dep_flags & SELF_DEP_FOR_INPUT_ATTACHMENT) != 0 {
                main_has_input_attachment = true;
                dep.dst_stage_mask |= VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT;
                dep.dst_access_mask |= VK_ACCESS_INPUT_ATTACHMENT_READ_BIT;
            }
            dependencies[dependency_count as usize] = dep;
            dependency_count += 1;
        }

        if color_op.load_op == VK_ATTACHMENT_LOAD_OP_CLEAR {
            clear_value_count = color_ref.attachment + 1;
        }
    }

    if (attachment_flags & ATTACHMENT_FLAG_RESOLVE) != 0 {
        desc.resolve.load_store_ops = resolve_op;
        let start_layout = match load_from_resolve {
            LoadFromResolve::Load => VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            LoadFromResolve::No => VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        };
        attachments[current_attachment as usize] = setup_vk_attachment_description(
            &desc.resolve,
            start_layout,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        )?;
        resolve_ref = PlannedVkAttachmentRef {
            attachment: current_attachment,
            layout: VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL,
        };
        current_attachment += 1;
        main_has_resolve_attachment = true;

        if matches!(load_from_resolve, LoadFromResolve::Load) {
            has_load_subpass = true;
            resolve_load_input_ref = PlannedVkAttachmentRef {
                attachment: resolve_ref.attachment,
                layout: VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
            };
            dependencies[dependency_count as usize] = PlannedVkSubpassDependency {
                src_subpass: 0,
                dst_subpass: main_subpass,
                src_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                dst_stage_mask: VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT,
                src_access_mask: VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dst_access_mask: VK_ACCESS_COLOR_ATTACHMENT_READ_BIT
                    | VK_ACCESS_COLOR_ATTACHMENT_WRITE_BIT,
                dependency_flags: VK_DEPENDENCY_BY_REGION_BIT,
            };
            dependency_count += 1;
        }
    }

    if (attachment_flags & ATTACHMENT_FLAG_STENCIL) != 0 {
        desc.stencil.load_store_ops = stencil_op;
        attachments[current_attachment as usize] = setup_vk_attachment_description(
            &desc.stencil,
            VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
            VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        )?;
        stencil_ref = PlannedVkAttachmentRef {
            attachment: current_attachment,
            layout: VK_IMAGE_LAYOUT_DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
        };
        current_attachment += 1;
        if stencil_op.load_op == VK_ATTACHMENT_LOAD_OP_CLEAR {
            clear_value_count = clear_value_count.max(stencil_ref.attachment + 1);
        }
    }

    let subpass_count = if matches!(load_from_resolve, LoadFromResolve::Load) {
        2
    } else {
        1
    };

    Some(RenderPassCreatePlan {
        attachments,
        attachment_count: current_attachment,
        color_ref,
        resolve_ref,
        resolve_load_input_ref,
        stencil_ref,
        main_subpass_index: main_subpass,
        subpass_count,
        main_color_attachment_count,
        main_has_input_attachment,
        main_has_resolve_attachment,
        has_load_subpass,
        dependencies,
        dependency_count,
        clear_value_count,
        updated_descriptor: desc,
    })
}

// ============================================================================
// Attachment indices, compatibility, load/store equality, and key generation
// ============================================================================

/// Computes `GrVkRenderPass::colorAttachmentIndex`.
#[inline]
pub const fn render_pass_color_attachment_index(
    attachment_flags: u32,
    stored_color_attachment_index: u32,
) -> (bool, u32) {
    let has = (attachment_flags & ATTACHMENT_FLAG_COLOR) != 0
        || (attachment_flags & ATTACHMENT_FLAG_EXTERNAL) != 0;
    (has, stored_color_attachment_index)
}

/// Computes `GrVkRenderPass::stencilAttachmentIndex` (exact Skia semantics).
#[inline]
pub const fn render_pass_stencil_attachment_index(attachment_flags: u32) -> (bool, u32) {
    let idx = if (attachment_flags & ATTACHMENT_FLAG_COLOR) != 0 {
        1
    } else {
        0
    };
    let has = (attachment_flags & ATTACHMENT_FLAG_STENCIL) != 0;
    (has, idx)
}

/// Computes `GrVkRenderPass::isCompatible`.
#[inline]
pub const fn render_pass_is_compatible(
    lhs_desc: &AttachmentsDescriptor,
    lhs_flags: u32,
    lhs_self_dep: u32,
    lhs_load_from_resolve: LoadFromResolve,
    rhs_desc: &AttachmentsDescriptor,
    rhs_flags: u32,
    rhs_self_dep: u32,
    rhs_load_from_resolve: LoadFromResolve,
) -> bool {
    if lhs_flags != rhs_flags {
        return false;
    }
    if (lhs_flags & ATTACHMENT_FLAG_COLOR) != 0 && !lhs_desc.color.is_compatible(&rhs_desc.color) {
        return false;
    }
    if (lhs_flags & ATTACHMENT_FLAG_RESOLVE) != 0
        && !lhs_desc.resolve.is_compatible(&rhs_desc.resolve)
    {
        return false;
    }
    if (lhs_flags & ATTACHMENT_FLAG_STENCIL) != 0
        && !lhs_desc.stencil.is_compatible(&rhs_desc.stencil)
    {
        return false;
    }
    if lhs_self_dep != rhs_self_dep {
        return false;
    }
    (lhs_load_from_resolve as u32) == (rhs_load_from_resolve as u32)
}

/// Computes `GrVkRenderPass::equalLoadStoreOps`.
#[inline]
pub const fn render_pass_equal_load_store_ops(
    attachment_flags: u32,
    desc: &AttachmentsDescriptor,
    color_ops: LoadStoreOps,
    resolve_ops: LoadStoreOps,
    stencil_ops: LoadStoreOps,
) -> bool {
    if (attachment_flags & ATTACHMENT_FLAG_COLOR) != 0
        && (desc.color.load_store_ops.load_op != color_ops.load_op
            || desc.color.load_store_ops.store_op != color_ops.store_op)
    {
        return false;
    }
    if (attachment_flags & ATTACHMENT_FLAG_RESOLVE) != 0
        && (desc.resolve.load_store_ops.load_op != resolve_ops.load_op
            || desc.resolve.load_store_ops.store_op != resolve_ops.store_op)
    {
        return false;
    }
    if (attachment_flags & ATTACHMENT_FLAG_STENCIL) != 0
        && (desc.stencil.load_store_ops.load_op != stencil_ops.load_op
            || desc.stencil.load_store_ops.store_op != stencil_ops.store_op)
    {
        return false;
    }
    true
}

/// Encoded `u32` words for `GrVkRenderPass::GenKey` (at most 10 words).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct RenderPassKeyWords {
    pub words: [u32; 10],
    pub len: u32,
}

/// Generates the exact sequence of 32-bit key words for `GrVkRenderPass::GenKey`.
pub const fn render_pass_gen_key(
    attachment_flags: u32,
    desc: &AttachmentsDescriptor,
    self_dep_flags: u32,
    load_from_resolve: LoadFromResolve,
    external_render_pass: u64,
) -> RenderPassKeyWords {
    let mut words = [0u32; 10];
    let mut len = 0usize;

    words[len] = attachment_flags;
    len += 1;

    if (attachment_flags & ATTACHMENT_FLAG_COLOR) != 0 {
        words[len] = desc.color.format;
        len += 1;
        words[len] = desc.color.samples as u32;
        len += 1;
    }
    if (attachment_flags & ATTACHMENT_FLAG_RESOLVE) != 0 {
        words[len] = desc.resolve.format;
        len += 1;
        words[len] = desc.resolve.samples as u32;
        len += 1;
    }
    if (attachment_flags & ATTACHMENT_FLAG_STENCIL) != 0 {
        words[len] = desc.stencil.format;
        len += 1;
        words[len] = desc.stencil.samples as u32;
        len += 1;
    }

    let extra_flags = self_dep_flags | ((load_from_resolve as u32) << 30);
    words[len] = extra_flags;
    len += 1;

    if (attachment_flags & ATTACHMENT_FLAG_EXTERNAL) != 0 {
        words[len] = (external_render_pass & 0xFFFF_FFFF) as u32;
        len += 1;
        words[len] = (external_render_pass >> 32) as u32;
        len += 1;
    }

    RenderPassKeyWords {
        words,
        len: len as u32,
    }
}

/// Computes the framebuffer attachment view count and slot assignment (`GrVkFramebuffer::Make`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct FramebufferAttachmentsPlan {
    pub num_attachments: u32,
    pub resolve_slot: i32,
    pub stencil_slot: i32,
}

#[inline]
pub const fn plan_framebuffer_attachments(
    has_resolve: bool,
    has_stencil: bool,
) -> FramebufferAttachmentsPlan {
    let mut num = 1u32;
    let resolve_slot = if has_resolve {
        let s = num as i32;
        num += 1;
        s
    } else {
        -1
    };
    let stencil_slot = if has_stencil {
        let s = num as i32;
        num += 1;
        s
    } else {
        -1
    };
    FramebufferAttachmentsPlan {
        num_attachments: num,
        resolve_slot,
        stencil_slot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::build_attachments_descriptor;
    use skia_rs_gpu_vk_shared::vk_types::{VK_FORMAT_R8G8B8A8_UNORM, VK_FORMAT_S8_UINT};

    #[test]
    fn render_pass_plan_single_subpass_with_self_dep_and_stencil() {
        let built = build_attachments_descriptor(
            VK_FORMAT_R8G8B8A8_UNORM,
            1,
            false,
            true,
            VK_FORMAT_S8_UINT,
            1,
        );
        let plan = plan_render_pass_create(
            built.flags,
            built.desc,
            LoadStoreOps::new(VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ATTACHMENT_STORE_OP_STORE),
            LoadStoreOps::BASIC,
            LoadStoreOps::new(VK_ATTACHMENT_LOAD_OP_CLEAR, VK_ATTACHMENT_STORE_OP_DONT_CARE),
            SELF_DEP_FOR_INPUT_ATTACHMENT | SELF_DEP_FOR_NON_COHERENT_ADV_BLEND,
            LoadFromResolve::No,
        )
        .unwrap();

        assert_eq!(plan.attachment_count, 2);
        assert_eq!(plan.subpass_count, 1);
        assert_eq!(plan.main_subpass_index, 0);
        assert!(plan.main_has_input_attachment);
        assert!(!plan.main_has_resolve_attachment);
        assert_eq!(plan.attachments[0].initial_layout, VK_IMAGE_LAYOUT_GENERAL);
        assert_eq!(plan.attachments[1].stencil_load_op, VK_ATTACHMENT_LOAD_OP_CLEAR);
        assert_eq!(plan.dependency_count, 1);
        assert_eq!(
            plan.dependencies[0].dst_stage_mask,
            VK_PIPELINE_STAGE_COLOR_ATTACHMENT_OUTPUT_BIT | VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT
        );
        assert_eq!(plan.clear_value_count, 2);
    }

    #[test]
    fn render_pass_plan_load_from_resolve_two_subpasses() {
        let built = build_attachments_descriptor(
            VK_FORMAT_R8G8B8A8_UNORM,
            4,
            true,
            false,
            VK_FORMAT_UNDEFINED,
            0,
        );
        let plan = plan_render_pass_create(
            built.flags,
            built.desc,
            LoadStoreOps::DISCARD,
            LoadStoreOps::BASIC,
            LoadStoreOps::BASIC,
            SELF_DEP_NONE,
            LoadFromResolve::Load,
        )
        .unwrap();

        assert_eq!(plan.attachment_count, 2);
        assert_eq!(plan.subpass_count, 2);
        assert_eq!(plan.main_subpass_index, 1);
        assert!(plan.has_load_subpass);
        assert!(plan.main_has_resolve_attachment);
        assert_eq!(
            plan.attachments[1].initial_layout,
            VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL
        );
        assert_eq!(
            plan.attachments[1].final_layout,
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL
        );
        assert_eq!(plan.dependency_count, 1);
        assert_eq!(plan.dependencies[0].src_subpass, 0);
        assert_eq!(plan.dependencies[0].dst_subpass, 1);
        assert_eq!(plan.clear_value_count, 0);
    }

    #[test]
    fn gen_key_and_compatibility() {
        let built = build_attachments_descriptor(
            VK_FORMAT_R8G8B8A8_UNORM,
            4,
            true,
            true,
            VK_FORMAT_S8_UINT,
            4,
        );
        let key = render_pass_gen_key(
            built.flags,
            &built.desc,
            SELF_DEP_FOR_INPUT_ATTACHMENT,
            LoadFromResolve::Load,
            0,
        );
        assert_eq!(key.len, 8);
        assert_eq!(key.words[0], built.flags);
        assert_eq!(key.words[1], VK_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(key.words[2], 4);
        assert_eq!(key.words[3], VK_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(key.words[4], 1);
        assert_eq!(key.words[5], VK_FORMAT_S8_UINT);
        assert_eq!(key.words[6], 4);
        assert_eq!(key.words[7], SELF_DEP_FOR_INPUT_ATTACHMENT | (1u32 << 30));

        // External render pass key
        let ext_key = render_pass_gen_key(
            ATTACHMENT_FLAG_EXTERNAL,
            &AttachmentsDescriptor::new(),
            SELF_DEP_NONE,
            LoadFromResolve::No,
            0x1234_5678_9ABC_DEF0,
        );
        assert_eq!(ext_key.len, 4);
        assert_eq!(ext_key.words[2], 0x9ABC_DEF0);
        assert_eq!(ext_key.words[3], 0x1234_5678);

        assert!(render_pass_is_compatible(
            &built.desc,
            built.flags,
            SELF_DEP_NONE,
            LoadFromResolve::No,
            &built.desc,
            built.flags,
            SELF_DEP_NONE,
            LoadFromResolve::No,
        ));
    }

    #[test]
    fn framebuffer_attachment_slots() {
        let fb = plan_framebuffer_attachments(true, true);
        assert_eq!(fb.num_attachments, 3);
        assert_eq!(fb.resolve_slot, 1);
        assert_eq!(fb.stencil_slot, 2);

        let fb_stencil = plan_framebuffer_attachments(false, true);
        assert_eq!(fb_stencil.num_attachments, 2);
        assert_eq!(fb_stencil.resolve_slot, -1);
        assert_eq!(fb_stencil.stencil_slot, 1);
    }
}
