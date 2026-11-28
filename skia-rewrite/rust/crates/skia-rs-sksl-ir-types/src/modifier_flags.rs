//! SkSL `ModifierFlag` and `ModifierFlags` formatting and validation (`SkSLModifierFlags.cpp`).

/// Bitflag discriminants matching `SkSL::ModifierFlag`.
pub struct ModifierFlag;

impl ModifierFlag {
    pub const NONE: i32 = 0;

    // Real GLSL modifiers
    pub const FLAT: i32 = 1 << 0;
    pub const NO_PERSPECTIVE: i32 = 1 << 1;
    pub const CONST: i32 = 1 << 2;
    pub const UNIFORM: i32 = 1 << 3;
    pub const IN: i32 = 1 << 4;
    pub const OUT: i32 = 1 << 5;
    pub const HIGHP: i32 = 1 << 6;
    pub const MEDIUMP: i32 = 1 << 7;
    pub const LOWP: i32 = 1 << 8;
    pub const READ_ONLY: i32 = 1 << 9;
    pub const WRITE_ONLY: i32 = 1 << 10;
    pub const BUFFER: i32 = 1 << 11;
    pub const PIXEL_LOCAL: i32 = 1 << 12;
    pub const WORKGROUP: i32 = 1 << 13;

    // SkSL extensions, not present in GLSL
    pub const EXPORT: i32 = 1 << 14;
    pub const ES3: i32 = 1 << 15;
    pub const PURE: i32 = 1 << 16;
    pub const INLINE: i32 = 1 << 17;
    pub const NO_INLINE: i32 = 1 << 18;
}

/// Exact table order used by `ModifierFlags::checkPermittedFlags`.
const MODIFIER_FLAG_NAMES: [(i32, &str); 19] = [
    (ModifierFlag::CONST, "const"),
    (ModifierFlag::IN, "in"),
    (ModifierFlag::OUT, "out"),
    (ModifierFlag::UNIFORM, "uniform"),
    (ModifierFlag::FLAT, "flat"),
    (ModifierFlag::NO_PERSPECTIVE, "noperspective"),
    (ModifierFlag::PURE, "$pure"),
    (ModifierFlag::INLINE, "inline"),
    (ModifierFlag::NO_INLINE, "noinline"),
    (ModifierFlag::HIGHP, "highp"),
    (ModifierFlag::MEDIUMP, "mediump"),
    (ModifierFlag::LOWP, "lowp"),
    (ModifierFlag::EXPORT, "$export"),
    (ModifierFlag::ES3, "$es3"),
    (ModifierFlag::WORKGROUP, "workgroup"),
    (ModifierFlag::READ_ONLY, "readonly"),
    (ModifierFlag::WRITE_ONLY, "writeonly"),
    (ModifierFlag::BUFFER, "buffer"),
    (ModifierFlag::PIXEL_LOCAL, "pixel_local"),
];

/// Bitmask wrapper mirroring `SkSL::ModifierFlags`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModifierFlags(pub i32);

impl ModifierFlags {
    pub const fn new(bits: i32) -> Self {
        Self(bits)
    }

    pub const fn bits(self) -> i32 {
        self.0
    }

    pub const fn contains(self, flag: i32) -> bool {
        (self.0 & flag) != 0
    }

    pub const fn is_const(self) -> bool {
        self.contains(ModifierFlag::CONST)
    }
    pub const fn is_uniform(self) -> bool {
        self.contains(ModifierFlag::UNIFORM)
    }
    pub const fn is_read_only(self) -> bool {
        self.contains(ModifierFlag::READ_ONLY)
    }
    pub const fn is_write_only(self) -> bool {
        self.contains(ModifierFlag::WRITE_ONLY)
    }
    pub const fn is_buffer(self) -> bool {
        self.contains(ModifierFlag::BUFFER)
    }
    pub const fn is_pixel_local(self) -> bool {
        self.contains(ModifierFlag::PIXEL_LOCAL)
    }
    pub const fn is_workgroup(self) -> bool {
        self.contains(ModifierFlag::WORKGROUP)
    }
    pub const fn is_export(self) -> bool {
        self.contains(ModifierFlag::EXPORT)
    }
    pub const fn is_es3(self) -> bool {
        self.contains(ModifierFlag::ES3)
    }
    pub const fn is_pure(self) -> bool {
        self.contains(ModifierFlag::PURE)
    }
    pub const fn is_inline(self) -> bool {
        self.contains(ModifierFlag::INLINE)
    }
    pub const fn is_no_inline(self) -> bool {
        self.contains(ModifierFlag::NO_INLINE)
    }
    pub const fn is_flat(self) -> bool {
        self.contains(ModifierFlag::FLAT)
    }
    pub const fn is_no_perspective(self) -> bool {
        self.contains(ModifierFlag::NO_PERSPECTIVE)
    }

    /// Formats modifier flags with trailing space.
    /// Matches `SkSL::ModifierFlags::paddedDescription()` byte-for-byte.
    pub fn padded_description(self) -> String {
        let mut result = String::new();
        // SkSL extensions
        if self.contains(ModifierFlag::EXPORT) {
            result.push_str("$export ");
        }
        if self.contains(ModifierFlag::ES3) {
            result.push_str("$es3 ");
        }
        if self.contains(ModifierFlag::PURE) {
            result.push_str("$pure ");
        }
        if self.contains(ModifierFlag::INLINE) {
            result.push_str("inline ");
        }
        if self.contains(ModifierFlag::NO_INLINE) {
            result.push_str("noinline ");
        }

        // Real GLSL qualifiers (must be specified in order in GLSL 4.1 and below)
        if self.contains(ModifierFlag::FLAT) {
            result.push_str("flat ");
        }
        if self.contains(ModifierFlag::NO_PERSPECTIVE) {
            result.push_str("noperspective ");
        }
        if self.contains(ModifierFlag::CONST) {
            result.push_str("const ");
        }
        if self.contains(ModifierFlag::UNIFORM) {
            result.push_str("uniform ");
        }
        if self.contains(ModifierFlag::IN) && self.contains(ModifierFlag::OUT) {
            result.push_str("inout ");
        } else if self.contains(ModifierFlag::IN) {
            result.push_str("in ");
        } else if self.contains(ModifierFlag::OUT) {
            result.push_str("out ");
        }
        if self.contains(ModifierFlag::HIGHP) {
            result.push_str("highp ");
        }
        if self.contains(ModifierFlag::MEDIUMP) {
            result.push_str("mediump ");
        }
        if self.contains(ModifierFlag::LOWP) {
            result.push_str("lowp ");
        }
        if self.contains(ModifierFlag::READ_ONLY) {
            result.push_str("readonly ");
        }
        if self.contains(ModifierFlag::WRITE_ONLY) {
            result.push_str("writeonly ");
        }
        if self.contains(ModifierFlag::BUFFER) {
            result.push_str("buffer ");
        }

        // Non-GLSL names
        if self.contains(ModifierFlag::PIXEL_LOCAL) {
            result.push_str("pixel_local ");
        }
        if self.contains(ModifierFlag::WORKGROUP) {
            result.push_str("workgroup ");
        }

        result
    }

    /// Formats modifier flags without trailing space.
    /// Matches `SkSL::ModifierFlags::description()` byte-for-byte.
    pub fn description(self) -> String {
        let mut s = self.padded_description();
        if !s.is_empty() {
            s.pop();
        }
        s
    }

    /// Validates modifier flags against `permitted`.
    /// Returns `(success, errors)` in exact C++ error order.
    pub fn check_permitted_flags(self, permitted: ModifierFlags) -> (bool, Vec<String>) {
        let mut success = true;
        let mut errors = Vec::new();
        let mut modifier_flags = self.0;

        for &(flag, name) in &MODIFIER_FLAG_NAMES {
            if (modifier_flags & flag) != 0 {
                if (permitted.0 & flag) == 0 {
                    errors.push(format!("'{name}' is not permitted here"));
                    success = false;
                }
                modifier_flags &= !flag;
            }
        }
        debug_assert_eq!(modifier_flags, ModifierFlag::NONE);

        (success, errors)
    }
}
