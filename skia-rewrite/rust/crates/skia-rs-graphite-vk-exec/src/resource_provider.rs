//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanResourceProvider.cpp`.

use crate::vk_constants::*;

/// Size in bytes of Graphite Vulkan intrinsic push constants (`float4 + 2xfloat2 = 32 bytes`).
pub const INTRINSIC_CONSTANT_SIZE: u32 = 32;

/// Shader stage flags for intrinsic constants (`VERTEX | FRAGMENT`).
pub const INTRINSIC_CONSTANT_STAGE_FLAGS: u32 =
    VK_SHADER_STAGE_VERTEX_BIT | VK_SHADER_STAGE_FRAGMENT_BIT;

/// Initial descriptor pool set capacity (`kStartNumSets = 16`).
pub const START_NUM_DESC_SETS: u32 = 16;

/// Maximum descriptor pool set capacity (`kMaxNumSets = 512`).
pub const MAX_NUM_DESC_SETS: u32 = 512;

/// Descriptor binding metadata used to build a `GraphiteResourceKey` for descriptor sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptorKeyInput<'a> {
    pub desc_type: u8,
    pub stage_flags: u8,
    pub binding_index: i32,
    pub count: u32,
    pub immutable_sampler_words: &'a [u32],
}

/// Packs a single `DescriptorData` entry into its 32-bit key word, matching `build_desc_set_key`:
/// - `desc_type`: bits 28..31 (4 bits, < 16)
/// - `stage_flags`: bits 24..27 (4 bits, 1..15)
/// - `binding_index`: bits 16..23 (8 bits, 0..=255)
/// - `count`: bits 0..15 (16 bits, 1..=65535)
#[inline]
pub const fn pack_descriptor_key_word(
    desc_type: u8,
    stage_flags: u8,
    binding_index: i32,
    count: u32,
) -> Option<u32> {
    if desc_type >= 16
        || stage_flags == 0
        || stage_flags >= 16
        || binding_index < 0
        || binding_index > 255
        || count == 0
        || count > 0xFFFF
    {
        return None;
    }
    Some(
        ((desc_type as u32) << 28)
            | ((stage_flags as u32) << 24)
            | ((binding_index as u32) << 16)
            | (count & 0xFFFF),
    )
}

/// Builds the exact `uint32_t` key payload for `build_desc_set_key`.
pub fn build_descriptor_set_key_words(descriptors: &[DescriptorKeyInput<'_>]) -> Option<Vec<u32>> {
    let mut words = Vec::with_capacity(descriptors.len() + 1);
    words.push(descriptors.len() as u32);
    for d in descriptors {
        let packed = pack_descriptor_key_word(d.desc_type, d.stage_flags, d.binding_index, d.count)?;
        words.push(packed);
        if !d.immutable_sampler_words.is_empty() {
            words.extend_from_slice(d.immutable_sampler_words);
        }
    }
    Some(words)
}

/// Exact exponential growth rule for descriptor pool sizing in
/// `VulkanResourceProvider::findOrCreateDescriptorSet`:
/// - First allocation for a key: `START_NUM_DESC_SETS` (16)
/// - Subsequent allocations: `min(prev + ((prev + 1) >> 1), MAX_NUM_DESC_SETS)` (16 -> 24 -> 36 -> ... -> 512)
#[inline]
pub const fn next_descriptor_pool_size(current_size: Option<u32>) -> u32 {
    match current_size {
        None => START_NUM_DESC_SETS,
        Some(prev) => {
            let grown = prev.saturating_add((prev.saturating_add(1)) >> 1);
            if grown > MAX_NUM_DESC_SETS {
                MAX_NUM_DESC_SETS
            } else {
                grown
            }
        }
    }
}

/// Packs `ImmutableSamplerInfo` fields into the 3-word `GraphiteResourceKey` used by
/// `VulkanResourceProvider::findOrCreateCompatibleYcbcrConversion`.
#[inline]
pub const fn pack_ycbcr_conversion_key(non_format_info: u32, format: u64) -> [u32; 3] {
    [non_format_info, format as u32, (format >> 32) as u32]
}

/// Identifies which attachment texture owns the cached `VulkanFramebuffer`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FramebufferMainRole {
    None = 0,
    Color = 1,
    Resolve = 2,
    DepthStencil = 3,
}

/// Attachment slot identifier in the exact order expected by `gather_attachment_views`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FramebufferAttachmentSlot {
    Color = 0,
    Resolve = 1,
    DepthStencil = 2,
}

/// Result of framebuffer main-texture / MSAA-texture / attachment-view selection.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FramebufferSelection {
    pub main_role: FramebufferMainRole,
    pub msaa_is_color: bool,
    pub attachment_count: u8,
    pub attachments: [FramebufferAttachmentSlot; 3],
}

/// Exact port of `VulkanResourceProvider::findOrCreateFramebuffer` and `gather_attachment_views`.
pub const fn select_framebuffer_attachments(
    has_color: bool,
    has_resolve: bool,
    has_depth_stencil: bool,
) -> FramebufferSelection {
    let main_role = if has_resolve {
        FramebufferMainRole::Resolve
    } else if has_color {
        FramebufferMainRole::Color
    } else if has_depth_stencil {
        FramebufferMainRole::DepthStencil
    } else {
        FramebufferMainRole::None
    };

    let msaa_is_color = has_resolve && has_color;

    let mut attachments = [FramebufferAttachmentSlot::Color; 3];
    let mut count = 0usize;
    if has_color {
        attachments[count] = FramebufferAttachmentSlot::Color;
        count += 1;
        if has_resolve {
            attachments[count] = FramebufferAttachmentSlot::Resolve;
            count += 1;
        }
    }
    if has_depth_stencil {
        attachments[count] = FramebufferAttachmentSlot::DepthStencil;
        count += 1;
    }

    FramebufferSelection {
        main_role,
        msaa_is_color,
        attachment_count: count as u8,
        attachments,
    }
}

/// Validates whether a render pass description can have a LoadMSAA pipeline created.
#[inline]
pub const fn can_create_load_msaa_pipeline(
    has_valid_color_format: bool,
    has_valid_resolve_format: bool,
) -> bool {
    has_valid_color_format && has_valid_resolve_format
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_descriptor_set_key_packing() {
        let inputs = [
            DescriptorKeyInput {
                desc_type: 6, // StorageBufferDynamic
                stage_flags: 0b011,
                binding_index: 0,
                count: 1,
                immutable_sampler_words: &[],
            },
            DescriptorKeyInput {
                desc_type: 4, // CombinedTextureSampler
                stage_flags: 0b010,
                binding_index: 2,
                count: 1,
                immutable_sampler_words: &[0x1234_5678, 0xABCD_EF01],
            },
        ];
        let words = build_descriptor_set_key_words(&inputs).unwrap();
        assert_eq!(words.len(), 5);
        assert_eq!(words[0], 2);
        assert_eq!(words[1], (6 << 28) | (3 << 24) | (0 << 16) | 1);
        assert_eq!(words[2], (4 << 28) | (2 << 24) | (2 << 16) | 1);
        assert_eq!(words[3], 0x1234_5678);
        assert_eq!(words[4], 0xABCD_EF01);
    }

    #[test]
    fn test_descriptor_pool_size_growth() {
        let mut sz = next_descriptor_pool_size(None);
        assert_eq!(sz, 16);
        sz = next_descriptor_pool_size(Some(sz));
        assert_eq!(sz, 24);
        sz = next_descriptor_pool_size(Some(sz));
        assert_eq!(sz, 36);
        sz = next_descriptor_pool_size(Some(sz));
        assert_eq!(sz, 54);
        assert_eq!(next_descriptor_pool_size(Some(400)), 512);
        assert_eq!(next_descriptor_pool_size(Some(512)), 512);
    }

    #[test]
    fn test_pack_ycbcr_key() {
        let key = pack_ycbcr_conversion_key(0xDEAD_BEEF, 0x1122_3344_5566_7788);
        assert_eq!(key, [0xDEAD_BEEF, 0x5566_7788, 0x1122_3344]);
    }

    #[test]
    fn test_framebuffer_selection() {
        let sel = select_framebuffer_attachments(true, true, true);
        assert_eq!(sel.main_role, FramebufferMainRole::Resolve);
        assert!(sel.msaa_is_color);
        assert_eq!(sel.attachment_count, 3);
        assert_eq!(
            sel.attachments,
            [
                FramebufferAttachmentSlot::Color,
                FramebufferAttachmentSlot::Resolve,
                FramebufferAttachmentSlot::DepthStencil,
            ]
        );

        let depth_only = select_framebuffer_attachments(false, false, true);
        assert_eq!(depth_only.main_role, FramebufferMainRole::DepthStencil);
        assert!(!depth_only.msaa_is_color);
        assert_eq!(depth_only.attachment_count, 1);
        assert_eq!(depth_only.attachments[0], FramebufferAttachmentSlot::DepthStencil);
    }
}
