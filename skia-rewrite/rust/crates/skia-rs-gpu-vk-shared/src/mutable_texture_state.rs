//! Safe Rust implementation of `src/gpu/vk/VulkanMutableTextureState.cpp`.
//!
//! Tracks Vulkan mutable texture state (`VkImageLayout` and queue family index).

/// Vulkan-specific mutable texture state payload, matching
/// `skgpu::MutableTextureStates::VulkanMutableTextureState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct VulkanMutableTextureState {
    pub image_layout: i32,
    pub queue_family_index: u32,
}

impl VulkanMutableTextureState {
    #[inline]
    pub const fn new(image_layout: i32, queue_family_index: u32) -> Self {
        Self {
            image_layout,
            queue_family_index,
        }
    }

    #[inline]
    pub const fn image_layout(&self) -> i32 {
        self.image_layout
    }

    #[inline]
    pub fn set_image_layout(&mut self, layout: i32) {
        self.image_layout = layout;
    }

    #[inline]
    pub const fn queue_family_index(&self) -> u32 {
        self.queue_family_index
    }

    #[inline]
    pub fn set_queue_family_index(&mut self, queue_family_index: u32) {
        self.queue_family_index = queue_family_index;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_get_set_copy() {
        let mut state = VulkanMutableTextureState::new(5, 2);
        assert_eq!(state.image_layout(), 5);
        assert_eq!(state.queue_family_index(), 2);

        state.set_image_layout(1);
        state.set_queue_family_index(0xFFFF_FFFF);
        assert_eq!(state.image_layout(), 1);
        assert_eq!(state.queue_family_index(), 0xFFFF_FFFF);

        let copied = state;
        assert_eq!(copied, state);
    }
}
