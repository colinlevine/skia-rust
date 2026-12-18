//! Safe Rust wyhash implementation matching Skia's `SkChecksum::Hash32` / `Hash64`.
//!
//! Used by `SkResourceCache::Key::init` so keys produce identical 32-bit hashes
//! without requiring a dependency on `skia-rs-math`.

const WYP: [u64; 4] = [
    0xa076_1d64_78bd_642f,
    0xe703_7ed1_a0b4_28db,
    0x8ebc_6af0_9c88_c6e3,
    0x5899_65cc_7537_4cc3,
];

#[inline]
fn wymum(a: u64, b: u64) -> (u64, u64) {
    let r = (a as u128) * (b as u128);
    (r as u64, (r >> 64) as u64)
}

#[inline]
fn wymix(a: u64, b: u64) -> u64 {
    let (lo, hi) = wymum(a, b);
    lo ^ hi
}

#[inline]
fn wyr8(p: &[u8]) -> u64 {
    u64::from_ne_bytes([p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]])
}

#[inline]
fn wyr4(p: &[u8]) -> u64 {
    u32::from_ne_bytes([p[0], p[1], p[2], p[3]]) as u64
}

#[inline]
fn wyr3(p: &[u8], k: usize) -> u64 {
    ((p[0] as u64) << 16) | ((p[k >> 1] as u64) << 8) | (p[k - 1] as u64)
}

/// 64-bit wyhash matching `SkChecksum::Hash64`.
pub fn hash64(data: &[u8], mut seed: u64) -> u64 {
    let len = data.len();
    seed ^= wymix(seed ^ WYP[0], WYP[1]);
    let (a, b): (u64, u64);

    if len <= 16 {
        if len >= 4 {
            let off = (len >> 3) << 2;
            a = (wyr4(&data[0..4]) << 32) | wyr4(&data[off..off + 4]);
            let end4 = len - 4;
            let end_off = end4 - off;
            b = (wyr4(&data[end4..end4 + 4]) << 32) | wyr4(&data[end_off..end_off + 4]);
        } else if len > 0 {
            a = wyr3(data, len);
            b = 0;
        } else {
            a = 0;
            b = 0;
        }
    } else {
        let mut p = data;
        let mut i = len;
        if i > 48 {
            let mut see1 = seed;
            let mut see2 = seed;
            while i > 48 {
                seed = wymix(wyr8(&p[0..8]) ^ WYP[1], wyr8(&p[8..16]) ^ seed);
                see1 = wymix(wyr8(&p[16..24]) ^ WYP[2], wyr8(&p[24..32]) ^ see1);
                see2 = wymix(wyr8(&p[32..40]) ^ WYP[3], wyr8(&p[40..48]) ^ see2);
                p = &p[48..];
                i -= 48;
            }
            seed ^= see1 ^ see2;
        }
        while i > 16 {
            seed = wymix(wyr8(&p[0..8]) ^ WYP[1], wyr8(&p[8..16]) ^ seed);
            i -= 16;
            p = &p[16..];
        }
        let tail_start = len - 16;
        a = wyr8(&data[tail_start..tail_start + 8]);
        b = wyr8(&data[tail_start + 8..tail_start + 16]);
    }

    let a = a ^ WYP[1];
    let b = b ^ seed;
    let (lo, hi) = wymum(a, b);
    wymix(lo ^ WYP[0] ^ (len as u64), hi ^ WYP[1])
}

/// 32-bit wyhash matching `SkChecksum::Hash32`.
#[inline]
pub fn hash32(data: &[u8], seed: u32) -> u32 {
    hash64(data, seed as u64) as u32
}

#[inline]
fn wyr8_words(w0: u32, w1: u32) -> u64 {
    #[cfg(target_endian = "little")]
    {
        (w0 as u64) | ((w1 as u64) << 32)
    }
    #[cfg(target_endian = "big")]
    {
        ((w0 as u64) << 32) | (w1 as u64)
    }
}

/// 64-bit wyhash directly over a slice of native-endian `u32` words, producing
/// bit-identical results to `hash64` over the native-endian byte representation
/// without copying into a temporary buffer.
pub fn hash64_words(words: &[u32], mut seed: u64) -> u64 {
    let n = words.len();
    let len = n * 4;
    seed ^= wymix(seed ^ WYP[0], WYP[1]);
    let (a, b): (u64, u64);

    if n <= 4 {
        if n > 0 {
            let off_w = n >> 1;
            let end_w = n - 1;
            a = ((words[0] as u64) << 32) | (words[off_w] as u64);
            b = ((words[end_w] as u64) << 32) | (words[end_w - off_w] as u64);
        } else {
            a = 0;
            b = 0;
        }
    } else {
        let mut p = words;
        let mut rem = n;
        if rem > 12 {
            let mut see1 = seed;
            let mut see2 = seed;
            while rem > 12 {
                seed = wymix(wyr8_words(p[0], p[1]) ^ WYP[1], wyr8_words(p[2], p[3]) ^ seed);
                see1 = wymix(wyr8_words(p[4], p[5]) ^ WYP[2], wyr8_words(p[6], p[7]) ^ see1);
                see2 = wymix(wyr8_words(p[8], p[9]) ^ WYP[3], wyr8_words(p[10], p[11]) ^ see2);
                p = &p[12..];
                rem -= 12;
            }
            seed ^= see1 ^ see2;
        }
        while rem > 4 {
            seed = wymix(wyr8_words(p[0], p[1]) ^ WYP[1], wyr8_words(p[2], p[3]) ^ seed);
            rem -= 4;
            p = &p[4..];
        }
        let tail = n - 4;
        a = wyr8_words(words[tail], words[tail + 1]);
        b = wyr8_words(words[tail + 2], words[tail + 3]);
    }

    let a = a ^ WYP[1];
    let b = b ^ seed;
    let (lo, hi) = wymum(a, b);
    wymix(lo ^ WYP[0] ^ (len as u64), hi ^ WYP[1])
}

/// 32-bit wyhash of a slice of native-endian `u32` words.
///
/// Hashes `&[u32]` directly without stack or heap byte-buffer copies.
#[inline]
pub fn hash32_words(words: &[u32], seed: u32) -> u32 {
    hash64_words(words, seed as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash32_matches_hash64_low_bits() {
        for len in [0usize, 1, 2, 3, 4, 7, 8, 15, 16, 17, 32, 48, 49, 100, 200] {
            let data: Vec<u8> = (0..len).map(|i| (i * 31 + 7) as u8).collect();
            assert_eq!(hash32(&data, 0), hash64(&data, 0) as u32);
            assert_eq!(hash32(&data, 12345), hash64(&data, 12345) as u32);
        }
    }

    #[test]
    fn hash32_words_matches_byte_hash_stack_and_heap() {
        for word_len in 0usize..=80 {
            let words: Vec<u32> = (0..word_len)
                .map(|i| (i as u32).wrapping_mul(0x9e37_79b9) ^ 0xa5a5_5a5a)
                .collect();
            let mut bytes = Vec::with_capacity(word_len * 4);
            for &w in &words {
                bytes.extend_from_slice(&w.to_ne_bytes());
            }
            assert_eq!(hash64_words(&words, 0), hash64(&bytes, 0), "len={word_len}");
            assert_eq!(hash32_words(&words, 0), hash32(&bytes, 0), "len={word_len}");
            assert_eq!(
                hash32_words(&words, 99),
                hash32(&bytes, 99),
                "len={word_len}"
            );
        }
    }
}
