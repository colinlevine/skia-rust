//! Safe Rust port of `src/gpu/ganesh/GrStencilSettings.cpp`.

/// Matches `GrStencilFlags` in `src/gpu/ganesh/GrUserStencilSettings.h`.
pub const DISABLED_STENCIL_FLAG: u32 = 1 << 0;
pub const TEST_ALWAYS_PASSES_STENCIL_FLAG: u32 = 1 << 1;
pub const NO_MODIFY_STENCIL_FLAG: u32 = 1 << 2;
pub const NO_WRAP_OPS_STENCIL_FLAG: u32 = 1 << 3;
pub const SINGLE_SIDED_STENCIL_FLAG: u32 = 1 << 4;
pub const ALL_STENCIL_FLAGS: u32 = SINGLE_SIDED_STENCIL_FLAG | (SINGLE_SIDED_STENCIL_FLAG - 1);
pub const INVALID_PRIVATE_FLAG: u32 = SINGLE_SIDED_STENCIL_FLAG << 1;

/// Matches `GrStencilTest` (`uint16_t`).
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrStencilTest {
    Always = 0,
    Never = 1,
    Greater = 2,
    GEqual = 3,
    Less = 4,
    LEqual = 5,
    Equal = 6,
    NotEqual = 7,
}

/// Matches `GrStencilOp` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrStencilOp {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncClamp = 6,
    DecClamp = 7,
}

/// Matches `GrUserStencilTest` (`uint16_t`).
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrUserStencilTest {
    AlwaysIfInClip = 0,
    EqualIfInClip = 1,
    LessIfInClip = 2,
    LEqualIfInClip = 3,
    Always = 4,
    Never = 5,
    Greater = 6,
    GEqual = 7,
    Less = 8,
    LEqual = 9,
    Equal = 10,
    NotEqual = 11,
}

pub const LAST_CLIPPED_STENCIL_TEST: u16 = GrUserStencilTest::LEqualIfInClip as u16;
pub const USER_STENCIL_TEST_COUNT: usize = 12;

/// Matches `GrUserStencilOp` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GrUserStencilOp {
    Keep = 0,
    Zero = 1,
    Replace = 2,
    Invert = 3,
    IncWrap = 4,
    DecWrap = 5,
    IncMaybeClamp = 6,
    DecMaybeClamp = 7,
    ZeroClipBit = 8,
    SetClipBit = 9,
    InvertClipBit = 10,
    SetClipAndReplaceUserBits = 11,
    ZeroClipAndUserBits = 12,
}

pub const LAST_USER_ONLY_STENCIL_OP: u8 = GrUserStencilOp::DecMaybeClamp as u8;
pub const LAST_CLIP_ONLY_STENCIL_OP: u8 = GrUserStencilOp::InvertClipBit as u8;
pub const USER_STENCIL_OP_COUNT: usize = 13;

/// Exact port of `gUserStencilTestToRaw`.
pub const USER_STENCIL_TEST_TO_RAW: [GrStencilTest; USER_STENCIL_TEST_COUNT] = [
    GrStencilTest::Always,   // AlwaysIfInClip
    GrStencilTest::Equal,    // EqualIfInClip
    GrStencilTest::Less,     // LessIfInClip
    GrStencilTest::LEqual,   // LEqualIfInClip
    GrStencilTest::Always,   // Always
    GrStencilTest::Never,    // Never
    GrStencilTest::Greater,  // Greater
    GrStencilTest::GEqual,   // GEqual
    GrStencilTest::Less,     // Less
    GrStencilTest::LEqual,   // LEqual
    GrStencilTest::Equal,    // Equal
    GrStencilTest::NotEqual, // NotEqual
];

/// Exact port of `gUserStencilOpToRaw`.
pub const USER_STENCIL_OP_TO_RAW: [GrStencilOp; USER_STENCIL_OP_COUNT] = [
    GrStencilOp::Keep,
    GrStencilOp::Zero,
    GrStencilOp::Replace,
    GrStencilOp::Invert,
    GrStencilOp::IncWrap,
    GrStencilOp::DecWrap,
    GrStencilOp::IncClamp, // IncMaybeClamp
    GrStencilOp::DecClamp, // DecMaybeClamp
    GrStencilOp::Zero,     // ZeroClipBit
    GrStencilOp::Replace,  // SetClipBit
    GrStencilOp::Invert,   // InvertClipBit
    GrStencilOp::Replace,  // SetClipAndReplaceUserBits
    GrStencilOp::Zero,     // ZeroClipAndUserBits
];

/// Tightly packed 10-byte representation matching `GrStencilSettings::Face`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct StencilFace {
    pub ref_val: u16,
    pub test: u16,
    pub test_mask: u16,
    pub pass_op: u8,
    pub fail_op: u8,
    pub write_mask: u16,
}

/// Tightly packed 10-byte representation matching `GrUserStencilSettings::Face`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct UserStencilFace {
    pub ref_val: u16,
    pub test: u16,
    pub test_mask: u16,
    pub pass_op: u8,
    pub fail_op: u8,
    pub write_mask: u16,
}

impl StencilFace {
    pub const fn disabled() -> Self {
        Self {
            ref_val: 0,
            test: GrStencilTest::Always as u16,
            test_mask: 0,
            pass_op: GrStencilOp::Keep as u8,
            fail_op: GrStencilOp::Keep as u8,
            write_mask: 0,
        }
    }

    pub fn set_disabled(&mut self) {
        *self = Self::disabled();
    }

    /// Exact port of `GrStencilSettings::Face::reset`.
    pub fn reset(&mut self, user: &UserStencilFace, has_stencil_clip: bool, num_stencil_bits: i32) {
        debug_assert!((user.test as usize) < USER_STENCIL_TEST_COUNT);
        debug_assert!((user.pass_op as usize) < USER_STENCIL_OP_COUNT);
        debug_assert!((user.fail_op as usize) < USER_STENCIL_OP_COUNT);
        debug_assert!(num_stencil_bits > 0 && num_stencil_bits <= 16);

        let clip_bit: u16 = 1u16 << (num_stencil_bits - 1);
        let user_mask: u16 = clip_bit - 1;

        let max_op = user.pass_op.max(user.fail_op);
        if max_op <= LAST_USER_ONLY_STENCIL_OP {
            self.write_mask = user.write_mask & user_mask;
        } else if max_op <= LAST_CLIP_ONLY_STENCIL_OP {
            self.write_mask = clip_bit;
        } else {
            self.write_mask = clip_bit | (user.write_mask & user_mask);
        }

        self.fail_op = USER_STENCIL_OP_TO_RAW[user.fail_op as usize] as u8;
        self.pass_op = USER_STENCIL_OP_TO_RAW[user.pass_op as usize] as u8;

        if !has_stencil_clip || user.test > LAST_CLIPPED_STENCIL_TEST {
            self.test_mask = user.test_mask & user_mask;
            self.test = USER_STENCIL_TEST_TO_RAW[user.test as usize] as u16;
        } else if user.test != GrUserStencilTest::AlwaysIfInClip as u16 {
            self.test_mask = clip_bit | (user.test_mask & user_mask);
            self.test = USER_STENCIL_TEST_TO_RAW[user.test as usize] as u16;
        } else {
            self.test_mask = clip_bit;
            self.test = GrStencilTest::Equal as u16;
        }

        self.ref_val = (clip_bit | user.ref_val) & (self.test_mask | self.write_mask);
    }

    /// Exact 10-byte little-endian serialization matching `sizeof(Face) == 10` on x86_64/arm64.
    pub const fn to_le_bytes(&self, include_ref: bool) -> [u8; 10] {
        let r = if include_ref { self.ref_val } else { 0 }.to_le_bytes();
        let t = self.test.to_le_bytes();
        let tm = self.test_mask.to_le_bytes();
        let wm = self.write_mask.to_le_bytes();
        [r[0], r[1], t[0], t[1], tm[0], tm[1], self.pass_op, self.fail_op, wm[0], wm[1]]
    }
}

/// Exact `#[repr(C)]` match for `GrStencilSettings`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct StencilSettings {
    pub flags: u32,
    pub cw_face: StencilFace,
    pub ccw_face: StencilFace,
}

impl Default for StencilSettings {
    fn default() -> Self {
        Self {
            flags: ALL_STENCIL_FLAGS,
            cw_face: StencilFace::disabled(),
            ccw_face: StencilFace::disabled(),
        }
    }
}

impl StencilSettings {
    #[inline]
    pub const fn is_valid(&self) -> bool {
        (self.flags & INVALID_PRIVATE_FLAG) == 0
    }

    #[inline]
    pub const fn is_disabled(&self) -> bool {
        (self.flags & DISABLED_STENCIL_FLAG) != 0
    }

    #[inline]
    pub const fn is_two_sided(&self) -> bool {
        (self.flags & SINGLE_SIDED_STENCIL_FLAG) == 0
    }

    /// Exact port of `GrStencilSettings::reset(const GrUserStencilSettings&, bool, int)`.
    pub fn reset_from_user(
        &mut self,
        cw_flags: [u16; 2],
        cw_user: &UserStencilFace,
        ccw_flags: [u16; 2],
        ccw_user: &UserStencilFace,
        has_stencil_clip: bool,
        num_stencil_bits: i32,
    ) {
        let idx = usize::from(has_stencil_clip);
        let cwf = cw_flags[idx] as u32;
        if (cwf & SINGLE_SIDED_STENCIL_FLAG) != 0 {
            debug_assert_eq!(cwf, ccw_flags[idx] as u32);
            self.flags = cwf;
            if !self.is_disabled() {
                self.cw_face.reset(cw_user, has_stencil_clip, num_stencil_bits);
            }
            return;
        }

        let ccwf = ccw_flags[idx] as u32;
        self.flags = cwf & ccwf;
        if self.is_disabled() {
            return;
        }
        if (cwf & DISABLED_STENCIL_FLAG) == 0 {
            self.cw_face.reset(cw_user, has_stencil_clip, num_stencil_bits);
        } else {
            self.cw_face.set_disabled();
        }
        if (ccwf & DISABLED_STENCIL_FLAG) == 0 {
            self.ccw_face.reset(ccw_user, has_stencil_clip, num_stencil_bits);
        } else {
            self.ccw_face.set_disabled();
        }
    }

    /// Exact port of `GrStencilSettings::reset(const GrStencilSettings&)`.
    pub fn reset_from_other(&mut self, that: &Self) {
        self.flags = that.flags;
        if ((INVALID_PRIVATE_FLAG | DISABLED_STENCIL_FLAG) & self.flags) != 0 {
            return;
        }
        self.cw_face = that.cw_face;
        if self.is_two_sided() {
            self.ccw_face = that.ccw_face;
        }
    }

    /// Exact port of `GrStencilSettings::operator==`.
    pub fn equals(&self, that: &Self) -> bool {
        if ((INVALID_PRIVATE_FLAG | DISABLED_STENCIL_FLAG) & (self.flags | that.flags)) != 0 {
            if (INVALID_PRIVATE_FLAG & (self.flags | that.flags)) != 0 {
                return false;
            }
            return (DISABLED_STENCIL_FLAG & (self.flags & that.flags)) != 0;
        }
        if (SINGLE_SIDED_STENCIL_FLAG & (self.flags & that.flags)) != 0 {
            self.cw_face == that.cw_face
        } else if (SINGLE_SIDED_STENCIL_FLAG & (self.flags | that.flags)) != 0 {
            false
        } else {
            self.cw_face == that.cw_face && self.ccw_face == that.ccw_face
        }
    }

    /// Computes exact `(flags_6bits, face_count, cw_bytes, ccw_bytes)` for `GrStencilSettings::genKey`.
    /// `face_count` is 0 (disabled), 1 (single-sided), or 2 (two-sided).
    pub const fn gen_key_parts(&self, include_refs: bool) -> (u32, usize, [u8; 10], [u8; 10]) {
        if self.is_disabled() {
            return (self.flags, 0, [0; 10], [0; 10]);
        }
        let cw = self.cw_face.to_le_bytes(include_refs);
        if !self.is_two_sided() {
            (self.flags, 1, cw, [0; 10])
        } else {
            let ccw = self.ccw_face.to_le_bytes(include_refs);
            (self.flags, 2, cw, ccw)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stencil_face_layout_and_reset() {
        assert_eq!(core::mem::size_of::<StencilFace>(), 10);
        assert_eq!(core::mem::size_of::<UserStencilFace>(), 10);

        let user = UserStencilFace {
            ref_val: 0x0001,
            test: GrUserStencilTest::EqualIfInClip as u16,
            test_mask: 0xFFFF,
            pass_op: GrUserStencilOp::IncWrap as u8,
            fail_op: GrUserStencilOp::Keep as u8,
            write_mask: 0xFFFF,
        };
        let mut face = StencilFace::disabled();
        face.reset(&user, true, 8);
        assert_eq!(face.test, GrStencilTest::Equal as u16);
        assert_eq!(face.test_mask, 0x00FF);
        assert_eq!(face.write_mask, 0x007F);
        assert_eq!(face.pass_op, GrStencilOp::IncWrap as u8);
        assert_eq!(face.fail_op, GrStencilOp::Keep as u8);
        assert_eq!(face.ref_val, 0x0081);

        // Clip-only test: AlwaysIfInClip with clip enabled
        let clip_only = UserStencilFace {
            ref_val: 0,
            test: GrUserStencilTest::AlwaysIfInClip as u16,
            test_mask: 0,
            pass_op: GrUserStencilOp::Keep as u8,
            fail_op: GrUserStencilOp::Keep as u8,
            write_mask: 0,
        };
        face.reset(&clip_only, true, 8);
        assert_eq!(face.test, GrStencilTest::Equal as u16);
        assert_eq!(face.test_mask, 0x80);
        assert_eq!(face.ref_val, 0x80);
    }

    #[test]
    fn stencil_settings_equality_and_key() {
        let a = StencilSettings::default();
        let b = StencilSettings::default();
        assert!(a.equals(&b));
        let mut inv = StencilSettings::default();
        inv.flags |= INVALID_PRIVATE_FLAG;
        assert!(!inv.equals(&inv));
        assert!(!inv.equals(&a));

        let mut single = StencilSettings::default();
        let user = UserStencilFace {
            ref_val: 3,
            test: GrUserStencilTest::Equal as u16,
            test_mask: 0xFF,
            pass_op: GrUserStencilOp::Replace as u8,
            fail_op: GrUserStencilOp::Keep as u8,
            write_mask: 0xFF,
        };
        let cw_flags = [SINGLE_SIDED_STENCIL_FLAG as u16; 2];
        single.reset_from_user(cw_flags, &user, cw_flags, &user, false, 8);
        assert!(!single.is_disabled());
        assert!(!single.is_two_sided());
        let (flags, cnt, cw_with, _) = single.gen_key_parts(true);
        let (_, _, cw_without, _) = single.gen_key_parts(false);
        assert_eq!(flags, SINGLE_SIDED_STENCIL_FLAG);
        assert_eq!(cnt, 1);
        assert_eq!(u16::from_le_bytes([cw_with[0], cw_with[1]]), 3);
        assert_eq!(u16::from_le_bytes([cw_without[0], cw_without[1]]), 0);
    }
}
