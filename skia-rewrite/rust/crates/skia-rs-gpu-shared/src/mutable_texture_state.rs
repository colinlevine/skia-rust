//! Safe Rust port of `src/gpu/MutableTextureState.cpp` and `include/gpu/MutableTextureState.h`.

/// Mirror of `skgpu::BackendApi` (`unsigned int`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BackendApi {
    Dawn = 0,
    Metal = 1,
    Vulkan = 2,
    Mock = 3,
    Unsupported = 4,
}

impl BackendApi {
    #[inline]
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Dawn),
            1 => Some(Self::Metal),
            2 => Some(Self::Vulkan),
            3 => Some(Self::Mock),
            4 => Some(Self::Unsupported),
            _ => None,
        }
    }
}

/// Action required by the C++ `MutableTextureState::set` glue after updating metadata.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MutableTextureStateSetAction {
    /// Source was invalid; metadata updated, no backend state data to copy.
    None = 0,
    /// Reset destination `fStateData` and invoke `that.fStateData->copyTo(fStateData)` (Vulkan).
    CopyVulkan = 1,
    /// Unknown/unsupported backend API -> abort.
    AbortUnknownBackend = 2,
}

/// Safe Rust metadata state machine for `skgpu::MutableTextureState`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MutableTextureStateMeta {
    pub backend: BackendApi,
    pub is_valid: bool,
}

impl Default for MutableTextureStateMeta {
    fn default() -> Self {
        Self::new()
    }
}

impl MutableTextureStateMeta {
    #[inline]
    pub const fn new() -> Self {
        Self {
            backend: BackendApi::Unsupported,
            is_valid: false,
        }
    }

    #[inline]
    pub const fn with_backend(backend: BackendApi) -> Self {
        Self {
            backend,
            is_valid: true,
        }
    }

    /// Plans the state transition for `MutableTextureState::set(that)` and updates `self`.
    pub fn apply_set(&mut self, that: Self) -> MutableTextureStateSetAction {
        debug_assert!(!self.is_valid || self.backend == that.backend);
        self.is_valid = that.is_valid;
        self.backend = that.backend;
        if !self.is_valid {
            return MutableTextureStateSetAction::None;
        }
        match self.backend {
            BackendApi::Vulkan => MutableTextureStateSetAction::CopyVulkan,
            _ => MutableTextureStateSetAction::AbortUnknownBackend,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_set_transitions() {
        let mut dst = MutableTextureStateMeta::new();
        assert!(!dst.is_valid);
        assert_eq!(dst.backend, BackendApi::Unsupported);

        let src_invalid = MutableTextureStateMeta::new();
        assert_eq!(dst.apply_set(src_invalid), MutableTextureStateSetAction::None);
        assert!(!dst.is_valid);

        let src_vk = MutableTextureStateMeta::with_backend(BackendApi::Vulkan);
        assert_eq!(dst.apply_set(src_vk), MutableTextureStateSetAction::CopyVulkan);
        assert!(dst.is_valid);
        assert_eq!(dst.backend, BackendApi::Vulkan);

        let mut dst2 = MutableTextureStateMeta::new();
        let src_mock = MutableTextureStateMeta::with_backend(BackendApi::Mock);
        assert_eq!(
            dst2.apply_set(src_mock),
            MutableTextureStateSetAction::AbortUnknownBackend
        );
    }
}
