//! Exact 96-bit signed integer arithmetic (`Int96`).
//!
//! Ported from `modules/bentleyottmann/src/Int96.cpp`.

use core::cmp::Ordering;
use core::ops::Add;

/// Signed 96-bit integer represented as `hi * 2^32 + lo`, where `hi` is signed 64-bit
/// and `lo` is unsigned 32-bit.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Int96 {
    pub hi: i64,
    pub lo: u32,
}

impl Int96 {
    #[inline]
    pub const fn from_i32(a: i32) -> Self {
        Self {
            hi: if a >= 0 { 0 } else { -1 },
            lo: a as u32,
        }
    }

    #[inline]
    pub const fn from_i64(a: i64) -> Self {
        Self {
            hi: a >> 32,
            lo: (a & 0xFFFF_FFFF) as u32,
        }
    }

    /// Convert to `i128` representing the exact mathematical value `hi * 2^32 + lo`.
    #[inline]
    pub const fn to_i128(self) -> i128 {
        (self.hi as i128) * 0x1_0000_0000i128 + (self.lo as i128)
    }
}

impl Ord for Int96 {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        (self.hi, self.lo).cmp(&(other.hi, other.lo))
    }
}

impl PartialOrd for Int96 {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Add for Int96 {
    type Output = Self;

    #[inline]
    fn add(self, rhs: Self) -> Self {
        let (lo, carry) = self.lo.overflowing_add(rhs.lo);
        let hi = self
            .hi
            .wrapping_add(rhs.hi)
            .wrapping_add(if carry { 1 } else { 0 });
        Self { hi, lo }
    }
}

/// Multiply a signed 64-bit integer and a signed 32-bit integer producing an exact 96-bit integer.
///
/// Mirrors `bentleyottmann::multiply(int64_t a, int32_t b)`:
/// 1. Unsigned multiply of the low 32 bits of `a` and the 32 bits of `b`, compensating in `hi`
///    if `b < 0` by subtracting `lo_a`.
/// 2. Signed multiply of the upper 32 bits of `a` and `b`.
#[inline]
pub const fn multiply_i64_i32(a: i64, b: i32) -> Int96 {
    let lo_a: u64 = (a as u64) & 0xFFFF_FFFF;
    let lo_b: u64 = (b as u32) as u64;
    let new_lo: u64 = lo_a.wrapping_mul(lo_b);

    let mut new_hi: i64 = (a >> 32).wrapping_mul(b as i64);
    let low_overflow: i64 = (new_lo >> 32) as i64;
    new_hi = new_hi.wrapping_add(low_overflow);

    if b < 0 {
        new_hi = new_hi.wrapping_sub(lo_a as i64);
    }

    Int96 {
        hi: new_hi,
        lo: new_lo as u32,
    }
}

/// Commutative overload mirroring `bentleyottmann::multiply(int32_t a, int64_t b)`.
#[inline]
pub const fn multiply_i32_i64(a: i32, b: i64) -> Int96 {
    multiply_i64_i32(b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERESTING_64: [i64; 15] = [
        -i64::MAX,
        -i64::MAX + 1,
        -(i32::MAX as i64) - 1,
        -(i32::MAX as i64),
        -(i32::MAX as i64) + 1,
        -2,
        -1,
        0,
        1,
        2,
        (i32::MAX as i64) - 1,
        i32::MAX as i64,
        (i32::MAX as i64) + 1,
        i64::MAX - 1,
        i64::MAX,
    ];

    const INTERESTING_32: [i32; 10] = [
        i32::MIN,
        -i32::MAX,
        -i32::MAX + 1,
        -2,
        -1,
        0,
        1,
        2,
        i32::MAX - 1,
        i32::MAX,
    ];

    #[test]
    fn basic_constructors() {
        assert_eq!(Int96::from_i32(0), Int96 { hi: 0, lo: 0 });
        assert_eq!(Int96::from_i64(0), Int96 { hi: 0, lo: 0 });
        assert_eq!(
            Int96::from_i32(-1),
            Int96 {
                hi: -1,
                lo: 0xFFFF_FFFF
            }
        );
        assert_eq!(
            Int96::from_i64(-1),
            Int96 {
                hi: -1,
                lo: 0xFFFF_FFFF
            }
        );
        assert_eq!(Int96::from_i32(3), Int96 { hi: 0, lo: 3 });
        assert_eq!(Int96::from_i64(3), Int96 { hi: 0, lo: 3 });
        assert_eq!(
            Int96::from_i32(-3),
            Int96 {
                hi: -1,
                lo: (-3i32) as u32
            }
        );
        assert_eq!(
            Int96::from_i64(-3),
            Int96 {
                hi: -1,
                lo: (-3i32) as u32
            }
        );
        assert_eq!(Int96::from_i64(1i64 << 32), Int96 { hi: 1, lo: 0 });
        assert_eq!(Int96::from_i64(-(2i64 << 32)), Int96 { hi: -2, lo: 0 });
    }

    #[test]
    fn comparison_matches_i128() {
        for &a in &INTERESTING_64 {
            for &b in &INTERESTING_64 {
                let a96 = Int96::from_i64(a);
                let b96 = Int96::from_i64(b);
                assert_eq!(a96 < b96, (a as i128) < (b as i128));
                assert_eq!(b96 < a96, (b as i128) < (a as i128));
                assert_eq!(a96 == b96, a == b);
            }
        }
    }

    #[test]
    fn addition_matches_i128() {
        for &a in &INTERESTING_64 {
            for &b in &INTERESTING_64 {
                let r128 = (a as i128) + (b as i128);
                let r96 = Int96::from_i64(a) + Int96::from_i64(b);
                assert_eq!(r96.lo, (r128 & 0xFFFF_FFFF) as u32);
                assert_eq!(r96.to_i128(), r128);
            }
        }
    }

    #[test]
    fn multiply_matches_i128() {
        let mut vals64 = INTERESTING_64.to_vec();
        vals64.push(i64::MIN);
        for &a in &vals64 {
            for &b in &INTERESTING_32 {
                let r128 = (a as i128) * (b as i128);
                let r96 = multiply_i64_i32(a, b);
                assert_eq!(r96.lo, (r128 & 0xFFFF_FFFF) as u32);
                assert_eq!(r96.to_i128(), r128);
                assert_eq!(multiply_i32_i64(b, a), r96);
            }
        }
    }
}
