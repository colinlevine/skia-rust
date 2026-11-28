//! SkSL `Layout` and `LayoutFlag` formatting, validation, and comparison (`SkSLLayout.cpp`).

/// Bitflag discriminants matching `SkSL::LayoutFlag`.
pub struct LayoutFlag;

impl LayoutFlag {
    pub const NONE: i32 = 0;
    pub const ALL: i32 = !0;

    pub const ORIGIN_UPPER_LEFT: i32 = 1 << 0;
    pub const PUSH_CONSTANT: i32 = 1 << 1;
    pub const BLEND_SUPPORT_ALL_EQUATIONS: i32 = 1 << 2;
    pub const COLOR: i32 = 1 << 3;

    pub const LOCATION: i32 = 1 << 4;
    pub const OFFSET: i32 = 1 << 5;
    pub const BINDING: i32 = 1 << 6;
    pub const TEXTURE: i32 = 1 << 7;
    pub const SAMPLER: i32 = 1 << 8;
    pub const INDEX: i32 = 1 << 9;
    pub const SET: i32 = 1 << 10;
    pub const BUILTIN: i32 = 1 << 11;
    pub const INPUT_ATTACHMENT_INDEX: i32 = 1 << 12;

    pub const VULKAN: i32 = 1 << 13;
    pub const METAL: i32 = 1 << 14;
    pub const WEBGPU: i32 = 1 << 15;
    pub const DIRECT3D: i32 = 1 << 16;

    pub const ALL_BACKENDS: i32 = Self::VULKAN | Self::METAL | Self::WEBGPU | Self::DIRECT3D;

    pub const RGBA8: i32 = 1 << 17;
    pub const RGBA32F: i32 = 1 << 18;
    pub const R32F: i32 = 1 << 19;

    pub const ALL_PIXEL_FORMATS: i32 = Self::RGBA8 | Self::RGBA32F | Self::R32F;

    pub const LOCAL_SIZE_X: i32 = 1 << 20;
    pub const LOCAL_SIZE_Y: i32 = 1 << 21;
    pub const LOCAL_SIZE_Z: i32 = 1 << 22;
}

/// Exact table order used by `Layout::checkPermittedLayout`.
const LAYOUT_FLAG_NAMES: [(i32, &str); 23] = [
    (LayoutFlag::ORIGIN_UPPER_LEFT, "origin_upper_left"),
    (LayoutFlag::PUSH_CONSTANT, "push_constant"),
    (
        LayoutFlag::BLEND_SUPPORT_ALL_EQUATIONS,
        "blend_support_all_equations",
    ),
    (LayoutFlag::COLOR, "color"),
    (LayoutFlag::LOCATION, "location"),
    (LayoutFlag::OFFSET, "offset"),
    (LayoutFlag::BINDING, "binding"),
    (LayoutFlag::TEXTURE, "texture"),
    (LayoutFlag::SAMPLER, "sampler"),
    (LayoutFlag::INDEX, "index"),
    (LayoutFlag::SET, "set"),
    (LayoutFlag::BUILTIN, "builtin"),
    (LayoutFlag::INPUT_ATTACHMENT_INDEX, "input_attachment_index"),
    (LayoutFlag::VULKAN, "vulkan"),
    (LayoutFlag::METAL, "metal"),
    (LayoutFlag::WEBGPU, "webgpu"),
    (LayoutFlag::DIRECT3D, "direct3d"),
    (LayoutFlag::RGBA8, "rgba8"),
    (LayoutFlag::RGBA32F, "rgba32f"),
    (LayoutFlag::R32F, "r32f"),
    (LayoutFlag::LOCAL_SIZE_X, "local_size_x"),
    (LayoutFlag::LOCAL_SIZE_Y, "local_size_y"),
    (LayoutFlag::LOCAL_SIZE_Z, "local_size_z"),
];

/// Mirror of `SkSL::Layout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub flags: i32,
    pub location: i32,
    pub offset: i32,
    pub binding: i32,
    pub texture: i32,
    pub sampler: i32,
    pub index: i32,
    pub set: i32,
    pub builtin: i32,
    pub input_attachment_index: i32,
    pub local_size_x: i32,
    pub local_size_y: i32,
    pub local_size_z: i32,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            flags: LayoutFlag::NONE,
            location: -1,
            offset: -1,
            binding: -1,
            texture: -1,
            sampler: -1,
            index: -1,
            set: -1,
            builtin: -1,
            input_attachment_index: -1,
            local_size_x: -1,
            local_size_y: -1,
            local_size_z: -1,
        }
    }
}

impl Layout {
    /// Formats `layout (...) ` with trailing space, or empty string if no qualifiers are set.
    /// Matches `SkSL::Layout::paddedDescription()` byte-for-byte.
    pub fn padded_description(&self) -> String {
        let mut inner = String::new();
        let mut first = true;
        let mut push_sep = |s: &mut String| {
            if first {
                first = false;
            } else {
                s.push_str(", ");
            }
        };

        if (self.flags & LayoutFlag::VULKAN) != 0 {
            push_sep(&mut inner);
            inner.push_str("vulkan");
        }
        if (self.flags & LayoutFlag::METAL) != 0 {
            push_sep(&mut inner);
            inner.push_str("metal");
        }
        if (self.flags & LayoutFlag::WEBGPU) != 0 {
            push_sep(&mut inner);
            inner.push_str("webgpu");
        }
        if (self.flags & LayoutFlag::DIRECT3D) != 0 {
            push_sep(&mut inner);
            inner.push_str("direct3d");
        }
        if (self.flags & LayoutFlag::RGBA8) != 0 {
            push_sep(&mut inner);
            inner.push_str("rgba8");
        }
        if (self.flags & LayoutFlag::RGBA32F) != 0 {
            push_sep(&mut inner);
            inner.push_str("rgba32f");
        }
        if (self.flags & LayoutFlag::R32F) != 0 {
            push_sep(&mut inner);
            inner.push_str("r32f");
        }
        if self.location >= 0 {
            push_sep(&mut inner);
            inner.push_str("location = ");
            inner.push_str(&self.location.to_string());
        }
        if self.offset >= 0 {
            push_sep(&mut inner);
            inner.push_str("offset = ");
            inner.push_str(&self.offset.to_string());
        }
        if self.binding >= 0 {
            push_sep(&mut inner);
            inner.push_str("binding = ");
            inner.push_str(&self.binding.to_string());
        }
        if self.texture >= 0 {
            push_sep(&mut inner);
            inner.push_str("texture = ");
            inner.push_str(&self.texture.to_string());
        }
        if self.sampler >= 0 {
            push_sep(&mut inner);
            inner.push_str("sampler = ");
            inner.push_str(&self.sampler.to_string());
        }
        if self.index >= 0 {
            push_sep(&mut inner);
            inner.push_str("index = ");
            inner.push_str(&self.index.to_string());
        }
        if self.set >= 0 {
            push_sep(&mut inner);
            inner.push_str("set = ");
            inner.push_str(&self.set.to_string());
        }
        if self.builtin >= 0 {
            push_sep(&mut inner);
            inner.push_str("builtin = ");
            inner.push_str(&self.builtin.to_string());
        }
        if self.input_attachment_index >= 0 {
            push_sep(&mut inner);
            inner.push_str("input_attachment_index = ");
            inner.push_str(&self.input_attachment_index.to_string());
        }
        if (self.flags & LayoutFlag::ORIGIN_UPPER_LEFT) != 0 {
            push_sep(&mut inner);
            inner.push_str("origin_upper_left");
        }
        if (self.flags & LayoutFlag::BLEND_SUPPORT_ALL_EQUATIONS) != 0 {
            push_sep(&mut inner);
            inner.push_str("blend_support_all_equations");
        }
        if (self.flags & LayoutFlag::PUSH_CONSTANT) != 0 {
            push_sep(&mut inner);
            inner.push_str("push_constant");
        }
        if (self.flags & LayoutFlag::COLOR) != 0 {
            push_sep(&mut inner);
            inner.push_str("color");
        }
        if self.local_size_x >= 0 {
            push_sep(&mut inner);
            inner.push_str("local_size_x = ");
            inner.push_str(&self.local_size_x.to_string());
        }
        if self.local_size_y >= 0 {
            push_sep(&mut inner);
            inner.push_str("local_size_y = ");
            inner.push_str(&self.local_size_y.to_string());
        }
        if self.local_size_z >= 0 {
            push_sep(&mut inner);
            inner.push_str("local_size_z = ");
            inner.push_str(&self.local_size_z.to_string());
        }

        if !inner.is_empty() {
            let mut out = String::with_capacity(inner.len() + 10);
            out.push_str("layout (");
            out.push_str(&inner);
            out.push_str(") ");
            out
        } else {
            inner
        }
    }

    /// Formats `layout (...)` without trailing space, or empty string if no qualifiers are set.
    /// Matches `SkSL::Layout::description()` byte-for-byte.
    pub fn description(&self) -> String {
        let mut s = self.padded_description();
        if !s.is_empty() {
            s.pop();
        }
        s
    }

    /// Validates layout flags against `permitted_layout_flags`.
    /// Returns `(success, errors)` with exact C++ error messages and ordering.
    pub fn check_permitted_layout(&self, mut permitted_layout_flags: i32) -> (bool, Vec<String>) {
        let mut success = true;
        let mut errors = Vec::new();
        let mut layout_flags = self.flags;

        let backend_flags = (layout_flags & LayoutFlag::ALL_BACKENDS) as u32;
        if backend_flags.count_ones() > 1 {
            errors.push("only one backend qualifier can be used".to_string());
            success = false;
        }

        let pixel_format_flags = (layout_flags & LayoutFlag::ALL_PIXEL_FORMATS) as u32;
        if pixel_format_flags.count_ones() > 1 {
            errors.push("only one pixel format qualifier can be used".to_string());
            success = false;
        }

        if (layout_flags & (LayoutFlag::TEXTURE | LayoutFlag::SAMPLER)) != 0
            && (layout_flags & LayoutFlag::BINDING) != 0
        {
            errors.push("'binding' modifier cannot coexist with 'texture'/'sampler'".to_string());
            success = false;
        }

        // The `texture` and `sampler` flags are only allowed when targeting Metal, WebGPU or Direct3D.
        if (layout_flags & (LayoutFlag::METAL | LayoutFlag::WEBGPU | LayoutFlag::DIRECT3D)) == 0 {
            permitted_layout_flags &= !LayoutFlag::TEXTURE;
            permitted_layout_flags &= !LayoutFlag::SAMPLER;
        }
        // The `push_constant` flag is only allowed when targeting Vulkan or WebGPU.
        if (layout_flags & (LayoutFlag::VULKAN | LayoutFlag::WEBGPU)) == 0 {
            permitted_layout_flags &= !LayoutFlag::PUSH_CONSTANT;
        }
        // The `set` flag is not allowed when explicitly targeting Metal.
        if (layout_flags & LayoutFlag::METAL) != 0 {
            permitted_layout_flags &= !LayoutFlag::SET;
        }

        for &(flag, name) in &LAYOUT_FLAG_NAMES {
            if (layout_flags & flag) != 0 {
                if (permitted_layout_flags & flag) == 0 {
                    errors.push(format!("layout qualifier '{name}' is not permitted here"));
                    success = false;
                }
                layout_flags &= !flag;
            }
        }
        debug_assert_eq!(layout_flags, LayoutFlag::NONE);

        (success, errors)
    }
}
