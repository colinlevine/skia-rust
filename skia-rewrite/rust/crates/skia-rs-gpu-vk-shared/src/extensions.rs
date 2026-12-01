//! Safe Rust implementation of `src/gpu/vk/VulkanExtensions.cpp`.
//!
//! Maintains a sorted table of enabled Vulkan instance/device extension names
//! paired with their queried Vulkan spec versions, supporting binary search
//! lookup (`strcmp` byte order) and minimum-version checks.

use std::fmt::Write as _;

/// A single Vulkan extension entry with its name and queried spec version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VulkanExtensionInfo {
    pub name: String,
    pub spec_version: u32,
}

impl VulkanExtensionInfo {
    #[inline]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            spec_version: 0,
        }
    }

    #[inline]
    pub fn with_version(name: impl Into<String>, spec_version: u32) -> Self {
        Self {
            name: name.into(),
            spec_version,
        }
    }
}

/// Sorted table of Vulkan extensions, matching `skgpu::VulkanExtensions`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VulkanExtensions {
    entries: Vec<VulkanExtensionInfo>,
}

impl VulkanExtensions {
    #[inline]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Construct from an existing list of `(name, spec_version)` pairs,
    /// sorting and deduplicating while keeping the first seen spec version
    /// for duplicates (matching `VulkanExtensions::init` behavior).
    pub fn from_entries(entries: impl IntoIterator<Item = VulkanExtensionInfo>) -> Self {
        let mut table = Self::new();
        for entry in entries {
            table.insert_if_missing(entry.name, entry.spec_version);
        }
        table
    }

    /// Returns the sorted slice of extension entries.
    #[inline]
    pub fn entries(&self) -> &[VulkanExtensionInfo] {
        &self.entries
    }

    /// Returns the number of tracked extensions.
    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns true if no extensions are tracked.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Binary search by exact byte order (matching C `std::strcmp`).
    #[inline]
    pub fn find(&self, ext: &str) -> Option<usize> {
        self.entries
            .binary_search_by(|info| info.name.as_bytes().cmp(ext.as_bytes()))
            .ok()
    }

    /// Insert an extension name if not already present, preserving sorted order.
    pub fn insert_if_missing(&mut self, name: impl Into<String>, spec_version: u32) -> bool {
        let name = name.into();
        match self
            .entries
            .binary_search_by(|info| info.name.as_bytes().cmp(name.as_bytes()))
        {
            Ok(_) => false,
            Err(pos) => {
                self.entries.insert(
                    pos,
                    VulkanExtensionInfo {
                        name,
                        spec_version,
                    },
                );
                true
            }
        }
    }

    /// Merge instance and device extension names into the table (matching
    /// `VulkanExtensions::init`'s insertion & sorting phase).
    pub fn merge_extension_names<'a>(
        &mut self,
        instance_extensions: impl IntoIterator<Item = &'a str>,
        device_extensions: impl IntoIterator<Item = &'a str>,
    ) {
        for ext in instance_extensions {
            self.insert_if_missing(ext, 0);
        }
        for ext in device_extensions {
            self.insert_if_missing(ext, 0);
        }
    }

    /// Apply queried `(extension_name, spec_version)` pairs from
    /// `vkEnumerateInstanceExtensionProperties` or `vkEnumerateDeviceExtensionProperties`.
    pub fn apply_spec_versions<'a>(&mut self, available: impl IntoIterator<Item = (&'a str, u32)>) {
        for (name, spec_version) in available {
            if let Some(idx) = self.find(name) {
                self.entries[idx].spec_version = spec_version;
            }
        }
    }

    /// Returns true if `ext` is present and its `spec_version >= min_version`.
    #[inline]
    pub fn has_extension(&self, ext: &str, min_version: u32) -> bool {
        match self.find(ext) {
            Some(idx) => self.entries[idx].spec_version >= min_version,
            None => false,
        }
    }

    /// Format the extension table identically to `VulkanExtensions::dump()`.
    pub fn dump(&self) -> String {
        let mut out = String::from("**Vulkan Extensions**\n");
        for info in &self.entries {
            let _ = writeln!(out, "{}. Version: {}", info.name, info.spec_version);
        }
        out.push_str("**End Vulkan Extensions**\n");
        out
    }
}

/// Stateless binary search on a pre-sorted slice of extension byte slices
/// (matching `find_info` in `VulkanExtensions.cpp`).
#[inline]
pub fn find_sorted_extension(sorted_names: &[&[u8]], target: &[u8]) -> Option<usize> {
    if sorted_names.is_empty() {
        return None;
    }
    sorted_names.binary_search_by(|name| name.cmp(&target)).ok()
}

/// Stateless version check on a pre-sorted slice of `(name_bytes, spec_version)` pairs.
#[inline]
pub fn has_sorted_extension(sorted_entries: &[(&[u8], u32)], target: &[u8], min_version: u32) -> bool {
    if sorted_entries.is_empty() {
        return false;
    }
    match sorted_entries.binary_search_by(|(name, _)| name.cmp(&target)) {
        Ok(idx) => sorted_entries[idx].1 >= min_version,
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_dedup_sort_and_query() {
        let mut exts = VulkanExtensions::new();
        exts.merge_extension_names(
            ["VK_KHR_surface", "VK_EXT_debug_utils", "VK_KHR_surface"],
            ["VK_KHR_swapchain", "VK_EXT_debug_utils", "VK_KHR_create_renderpass2"],
        );
        assert_eq!(exts.len(), 4);
        let names: Vec<&str> = exts.entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "VK_EXT_debug_utils",
                "VK_KHR_create_renderpass2",
                "VK_KHR_surface",
                "VK_KHR_swapchain",
            ]
        );
        // Spec version defaults to 0 before querying
        assert!(exts.has_extension("VK_KHR_swapchain", 0));
        assert!(!exts.has_extension("VK_KHR_swapchain", 1));
        assert!(!exts.has_extension("VK_KHR_nonexistent", 0));

        // Apply instance + device spec versions
        exts.apply_spec_versions([
            ("VK_KHR_surface", 25),
            ("VK_EXT_debug_utils", 2),
            ("VK_KHR_unrequested", 99),
        ]);
        exts.apply_spec_versions([("VK_KHR_swapchain", 70), ("VK_KHR_create_renderpass2", 1)]);

        assert!(exts.has_extension("VK_KHR_surface", 25));
        assert!(!exts.has_extension("VK_KHR_surface", 26));
        assert!(exts.has_extension("VK_EXT_debug_utils", 1));
        assert!(exts.has_extension("VK_EXT_debug_utils", 2));
        assert!(!exts.has_extension("VK_EXT_debug_utils", 3));
        assert!(exts.has_extension("VK_KHR_create_renderpass2", 1));
        assert!(!exts.has_extension("VK_KHR_unrequested", 0));
    }

    #[test]
    fn dump_matches_skia_format() {
        let mut exts = VulkanExtensions::new();
        exts.merge_extension_names(["VK_B", "VK_A"], []);
        exts.apply_spec_versions([("VK_A", 3), ("VK_B", 1)]);
        assert_eq!(
            exts.dump(),
            "**Vulkan Extensions**\nVK_A. Version: 3\nVK_B. Version: 1\n**End Vulkan Extensions**\n"
        );
    }

    #[test]
    fn stateless_sorted_lookup_works() {
        let entries: Vec<(&[u8], u32)> = vec![
            (b"VK_A", 1),
            (b"VK_B", 5),
            (b"VK_C", 0),
        ];
        assert!(has_sorted_extension(&entries, b"VK_A", 1));
        assert!(!has_sorted_extension(&entries, b"VK_A", 2));
        assert!(has_sorted_extension(&entries, b"VK_B", 5));
        assert!(has_sorted_extension(&entries, b"VK_C", 0));
        assert!(!has_sorted_extension(&entries, b"VK_C", 1));
        assert!(!has_sorted_extension(&entries, b"VK_Z", 0));
        assert!(!has_sorted_extension(&[], b"VK_A", 0));
    }
}
