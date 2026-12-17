//! CPU runtime feature detection matching `src/core/SkCpu.h` and `src/core/SkCpu.cpp`.

use std::sync::OnceLock;

/// Exact x86/x86-64 feature bitflags matching `struct SkX64` in `src/core/SkCpu.h`.
pub mod x64 {
    pub const SSE1: u32 = 1 << 0;
    pub const SSE2: u32 = 1 << 1;
    pub const SSE3: u32 = 1 << 2;
    pub const SSSE3: u32 = 1 << 3;
    pub const SSE41: u32 = 1 << 4;
    pub const SSE42: u32 = 1 << 5;
    pub const AVX: u32 = 1 << 6;
    pub const F16C: u32 = 1 << 7;
    pub const FMA: u32 = 1 << 8;
    pub const AVX2: u32 = 1 << 9;
    pub const BMI1: u32 = 1 << 10;
    pub const BMI2: u32 = 1 << 11;
    pub const AVX512F: u32 = 1 << 12;
    pub const AVX512DQ: u32 = 1 << 13;
    pub const AVX512IFMA: u32 = 1 << 14;
    pub const AVX512PF: u32 = 1 << 15;
    pub const AVX512ER: u32 = 1 << 16;
    pub const AVX512CD: u32 = 1 << 17;
    pub const AVX512BW: u32 = 1 << 18;
    pub const AVX512VL: u32 = 1 << 19;
    pub const ERMS: u32 = 1 << 20;

    /// `-march=x86-64-v3`
    pub const ML3: u32 = AVX2 | BMI1 | BMI2 | F16C | FMA;
    /// `-march=x86-64-v4`
    pub const ML4: u32 = AVX512F | AVX512DQ | AVX512CD | AVX512BW | AVX512VL;
}

/// Exact LoongArch feature bitflags matching `struct SkLoongArch` in `src/core/SkCpu.h`.
pub mod loongarch {
    pub const SX: u32 = 1 << 0;
    pub const ASX: u32 = 1 << 1;

    /// Linux `HWCAP_LOONGARCH_LSX` / `HWCAP_LOONGARCH_LASX` bit positions.
    pub const HWCAP_LSX: u64 = 1 << 4;
    pub const HWCAP_LASX: u64 = 1 << 5;
}

// CPUID leaf 1 -> EDX
const CPUID_SSE: u32 = 1 << 25;
const CPUID_SSE2: u32 = 1 << 26;

// CPUID leaf 1 -> ECX
const CPUID_SSE3: u32 = 1 << 0;
const CPUID_SSSE3: u32 = 1 << 9;
const CPUID_FMA: u32 = 1 << 12;
const CPUID_SSE41: u32 = 1 << 19;
const CPUID_SSE42: u32 = 1 << 20;
pub const CPUID_XSAVE: u32 = 1 << 26;
pub const CPUID_OSXSAVE: u32 = 1 << 27;
const CPUID_AVX: u32 = 1 << 28;
const CPUID_F16C: u32 = 1 << 29;

// CPUID leaf 7, subleaf 0 -> EBX
const CPUID_BMI1: u32 = 1 << 3;
const CPUID_AVX2: u32 = 1 << 5;
const CPUID_BMI2: u32 = 1 << 8;
const CPUID_ERMS: u32 = 1 << 9;
const CPUID_AVX512F: u32 = 1 << 16;
const CPUID_AVX512DQ: u32 = 1 << 17;
const CPUID_AVX512IFMA: u32 = 1 << 21;
const CPUID_AVX512PF: u32 = 1 << 26;
const CPUID_AVX512ER: u32 = 1 << 27;
const CPUID_AVX512CD: u32 = 1 << 28;
const CPUID_AVX512BW: u32 = 1 << 30;
const CPUID_AVX512VL: u32 = 1 << 31;

// CPUID leaf 7, subleaf 0 -> ECX
const CPUID_AVX512VBMI2: u32 = 1 << 6;

// XCR0 bits
const XCR0_XMM_YMM_STATE: u64 = 0b0000_0110;
const XCR0_ZMM_STATE: u64 = 0b1110_0000;

#[inline]
const fn ascii_le(bytes: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*bytes)
}

/// Decodes raw x86 CPUID leaves `(leaf0, leaf1, leaf7_sub0)` and optional `XCR0`
/// into the exact `SkX64::*` bitmask produced by upstream `SkCpu.cpp::read_cpu_features()`.
pub fn decode_x86_cpuid_features(
    vendor_abcd: [u32; 4],
    leaf1_abcd: [u32; 4],
    leaf7_abcd: [u32; 4],
    xcr0: Option<u64>,
) -> u32 {
    let mut features = 0u32;

    let is_amd = vendor_abcd[1] == ascii_le(b"Auth")
        && vendor_abcd[3] == ascii_le(b"enti")
        && vendor_abcd[2] == ascii_le(b"cAMD");

    let ecx1 = leaf1_abcd[2];
    let edx1 = leaf1_abcd[3];

    if (edx1 & CPUID_SSE) != 0 {
        features |= x64::SSE1;
    }
    if (edx1 & CPUID_SSE2) != 0 {
        features |= x64::SSE2;
    }
    if (ecx1 & CPUID_SSE3) != 0 {
        features |= x64::SSE3;
    }
    if (ecx1 & CPUID_SSSE3) != 0 {
        features |= x64::SSSE3;
    }
    if (ecx1 & CPUID_SSE41) != 0 {
        features |= x64::SSE41;
    }
    if (ecx1 & CPUID_SSE42) != 0 {
        features |= x64::SSE42;
    }

    if (ecx1 & (CPUID_XSAVE | CPUID_OSXSAVE)) == (CPUID_XSAVE | CPUID_OSXSAVE) {
        if let Some(xcr) = xcr0 {
            if (xcr & XCR0_XMM_YMM_STATE) == XCR0_XMM_YMM_STATE {
                if (ecx1 & CPUID_AVX) != 0 {
                    features |= x64::AVX;
                }
                if (ecx1 & CPUID_F16C) != 0 {
                    features |= x64::F16C;
                }
                if (ecx1 & CPUID_FMA) != 0 {
                    features |= x64::FMA;
                }

                let ebx7 = leaf7_abcd[1];
                let ecx7 = leaf7_abcd[2];

                if (ebx7 & CPUID_AVX2) != 0 {
                    features |= x64::AVX2;
                }
                if (ebx7 & CPUID_BMI1) != 0 {
                    features |= x64::BMI1;
                }
                if (ebx7 & CPUID_BMI2) != 0 {
                    features |= x64::BMI2;
                }
                if (ebx7 & CPUID_ERMS) != 0 {
                    features |= x64::ERMS;
                }

                if (xcr & XCR0_ZMM_STATE) == XCR0_ZMM_STATE {
                    let is_newer_intel = (ecx7 & CPUID_AVX512VBMI2) != 0;
                    if is_amd || is_newer_intel {
                        if (ebx7 & CPUID_AVX512F) != 0 {
                            features |= x64::AVX512F;
                        }
                        if (ebx7 & CPUID_AVX512DQ) != 0 {
                            features |= x64::AVX512DQ;
                        }
                        if (ebx7 & CPUID_AVX512IFMA) != 0 {
                            features |= x64::AVX512IFMA;
                        }
                        if (ebx7 & CPUID_AVX512PF) != 0 {
                            features |= x64::AVX512PF;
                        }
                        if (ebx7 & CPUID_AVX512ER) != 0 {
                            features |= x64::AVX512ER;
                        }
                        if (ebx7 & CPUID_AVX512CD) != 0 {
                            features |= x64::AVX512CD;
                        }
                        if (ebx7 & CPUID_AVX512BW) != 0 {
                            features |= x64::AVX512BW;
                        }
                        if (ebx7 & CPUID_AVX512VL) != 0 {
                            features |= x64::AVX512VL;
                        }
                    }
                }
            }
        }
    }

    features
}

/// Decodes Linux LoongArch `AT_HWCAP` into `SkLoongArch::*` bitflags.
pub fn decode_loongarch_hwcap(hwcap: u64) -> u32 {
    let mut features = 0u32;
    if (hwcap & loongarch::HWCAP_LSX) != 0 {
        features |= loongarch::SX;
    }
    if (hwcap & loongarch::HWCAP_LASX) != 0 {
        features |= loongarch::ASX;
    }
    features
}

/// Safe Rust runtime CPU feature detection using `std::arch::is_x86_feature_detected!`
/// (no `unsafe` required).
pub fn detect_runtime_features() -> u32 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        let mut features = 0u32;
        if std::arch::is_x86_feature_detected!("sse") {
            features |= x64::SSE1;
        }
        if std::arch::is_x86_feature_detected!("sse2") {
            features |= x64::SSE2;
        }
        if std::arch::is_x86_feature_detected!("sse3") {
            features |= x64::SSE3;
        }
        if std::arch::is_x86_feature_detected!("ssse3") {
            features |= x64::SSSE3;
        }
        if std::arch::is_x86_feature_detected!("sse4.1") {
            features |= x64::SSE41;
        }
        if std::arch::is_x86_feature_detected!("sse4.2") {
            features |= x64::SSE42;
        }
        if std::arch::is_x86_feature_detected!("avx") {
            features |= x64::AVX;
        }
        if std::arch::is_x86_feature_detected!("f16c") {
            features |= x64::F16C;
        }
        if std::arch::is_x86_feature_detected!("fma") {
            features |= x64::FMA;
        }
        if std::arch::is_x86_feature_detected!("avx2") {
            features |= x64::AVX2;
        }
        if std::arch::is_x86_feature_detected!("bmi1") {
            features |= x64::BMI1;
        }
        if std::arch::is_x86_feature_detected!("bmi2") {
            features |= x64::BMI2;
        }
        // Guard AVX-512 on VBMI2 (Ice Lake+ and AMD Zen 4+) to avoid Skylake/Cascade Lake
        // AVX-512 thermal throttling, matching SkCpu.cpp.
        if std::arch::is_x86_feature_detected!("avx512vbmi2") {
            if std::arch::is_x86_feature_detected!("avx512f") {
                features |= x64::AVX512F;
            }
            if std::arch::is_x86_feature_detected!("avx512dq") {
                features |= x64::AVX512DQ;
            }
            if std::arch::is_x86_feature_detected!("avx512ifma") {
                features |= x64::AVX512IFMA;
            }
            if std::arch::is_x86_feature_detected!("avx512cd") {
                features |= x64::AVX512CD;
            }
            if std::arch::is_x86_feature_detected!("avx512bw") {
                features |= x64::AVX512BW;
            }
            if std::arch::is_x86_feature_detected!("avx512vl") {
                features |= x64::AVX512VL;
            }
        }
        features
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    {
        0
    }
}

static CACHED_FEATURES: OnceLock<u32> = OnceLock::new();

/// Caches and returns runtime CPU feature flags (matching `SkCpu::CacheRuntimeFeatures()`).
#[inline]
pub fn cached_features() -> u32 {
    *CACHED_FEATURES.get_or_init(detect_runtime_features)
}

/// Returns true if all feature bits in `mask` are supported on this CPU.
#[inline]
pub fn supports(mask: u32) -> bool {
    (cached_features() & mask) == mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn intel_vendor() -> [u32; 4] {
        [
            7,
            ascii_le(b"Genu"),
            ascii_le(b"ntel"),
            ascii_le(b"ineI"),
        ]
    }

    fn amd_vendor() -> [u32; 4] {
        [
            7,
            ascii_le(b"Auth"),
            ascii_le(b"cAMD"),
            ascii_le(b"enti"),
        ]
    }

    #[test]
    fn decode_sse_only_without_osxsave() {
        let leaf1 = [
            0,
            0,
            CPUID_SSE3 | CPUID_SSSE3 | CPUID_SSE41 | CPUID_SSE42 | CPUID_AVX | CPUID_XSAVE,
            CPUID_SSE | CPUID_SSE2,
        ];
        // OSXSAVE missing -> AVX and leaf7 bits must NOT be enabled.
        let leaf7 = [0, CPUID_AVX2 | CPUID_BMI1 | CPUID_BMI2 | CPUID_ERMS, 0, 0];
        let mask = decode_x86_cpuid_features(intel_vendor(), leaf1, leaf7, Some(0xE6));
        assert_eq!(
            mask,
            x64::SSE1 | x64::SSE2 | x64::SSE3 | x64::SSSE3 | x64::SSE41 | x64::SSE42
        );
    }

    #[test]
    fn decode_skylake_avx512_suppressed_without_vbmi2() {
        let leaf1 = [
            0,
            0,
            CPUID_SSE3
                | CPUID_SSSE3
                | CPUID_SSE41
                | CPUID_SSE42
                | CPUID_FMA
                | CPUID_AVX
                | CPUID_F16C
                | CPUID_XSAVE
                | CPUID_OSXSAVE,
            CPUID_SSE | CPUID_SSE2,
        ];
        let leaf7 = [
            0,
            CPUID_AVX2
                | CPUID_BMI1
                | CPUID_BMI2
                | CPUID_ERMS
                | CPUID_AVX512F
                | CPUID_AVX512DQ
                | CPUID_AVX512CD
                | CPUID_AVX512BW
                | CPUID_AVX512VL,
            0, // No VBMI2 -> Skylake/Cascade Lake
            0,
        ];
        let mask = decode_x86_cpuid_features(
            intel_vendor(),
            leaf1,
            leaf7,
            Some(XCR0_XMM_YMM_STATE | XCR0_ZMM_STATE),
        );
        assert_eq!(mask & x64::ML3, x64::ML3);
        assert_ne!(mask & x64::ERMS, 0);
        assert_eq!(mask & x64::ML4, 0, "Skylake AVX-512 must be suppressed");
    }

    #[test]
    fn decode_icelake_and_amd_avx512_enabled() {
        let leaf1 = [
            0,
            0,
            CPUID_AVX | CPUID_F16C | CPUID_FMA | CPUID_XSAVE | CPUID_OSXSAVE,
            CPUID_SSE | CPUID_SSE2,
        ];
        let avx512_ebx = CPUID_AVX2
            | CPUID_BMI1
            | CPUID_BMI2
            | CPUID_AVX512F
            | CPUID_AVX512DQ
            | CPUID_AVX512IFMA
            | CPUID_AVX512PF
            | CPUID_AVX512ER
            | CPUID_AVX512CD
            | CPUID_AVX512BW
            | CPUID_AVX512VL;

        // Intel with VBMI2 (Ice Lake+)
        let icelake_mask = decode_x86_cpuid_features(
            intel_vendor(),
            leaf1,
            [0, avx512_ebx, CPUID_AVX512VBMI2, 0],
            Some(XCR0_XMM_YMM_STATE | XCR0_ZMM_STATE),
        );
        assert_eq!(icelake_mask & x64::ML4, x64::ML4);
        assert_ne!(icelake_mask & x64::AVX512IFMA, 0);
        assert_ne!(icelake_mask & x64::AVX512PF, 0);
        assert_ne!(icelake_mask & x64::AVX512ER, 0);

        // AMD even without VBMI2 gets AVX-512 when XCR0 ZMM bits are enabled
        let amd_mask = decode_x86_cpuid_features(
            amd_vendor(),
            leaf1,
            [0, avx512_ebx, 0, 0],
            Some(XCR0_XMM_YMM_STATE | XCR0_ZMM_STATE),
        );
        assert_eq!(amd_mask & x64::ML4, x64::ML4);

        // Missing ZMM XCR0 state suppresses AVX-512 even on AMD
        let no_zmm = decode_x86_cpuid_features(
            amd_vendor(),
            leaf1,
            [0, avx512_ebx, 0, 0],
            Some(XCR0_XMM_YMM_STATE),
        );
        assert_eq!(no_zmm & x64::ML4, 0);
    }

    #[test]
    fn decode_loongarch_flags() {
        assert_eq!(decode_loongarch_hwcap(0), 0);
        assert_eq!(decode_loongarch_hwcap(loongarch::HWCAP_LSX), loongarch::SX);
        assert_eq!(
            decode_loongarch_hwcap(loongarch::HWCAP_LSX | loongarch::HWCAP_LASX),
            loongarch::SX | loongarch::ASX
        );
    }

    #[test]
    fn host_runtime_detection_works() {
        let f = cached_features();
        assert_eq!(f, detect_runtime_features());
        #[cfg(target_arch = "x86_64")]
        {
            assert!(supports(x64::SSE1 | x64::SSE2));
        }
    }
}
