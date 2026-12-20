//! Safe AArch64 NEON 4-wide SIMD execution backend for `skia-rs-skcms` transforms.
//!
//! Processes pixels in L1-resident blocks of up to `BLOCK_VECS * 4 = 64` pixels
//! using safe `core::arch::aarch64` NEON value intrinsics inside
//! `#[target_feature(enable = "neon")]` functions (`#![forbid(unsafe_code)]`).
//!
//! Every stage preserves exact IEEE-754 operation order (separate `vmulq_f32` +
//! `vaddq_f32`, never FMA), rounding, NaN handling, and bit-level parity with
//! scalar `crate::transform::transform` and `crate::transform_avx2::transform_avx2`.

use core::arch::aarch64::*;

use crate::math::{f32_from_half, half_from_f32};
use crate::transfer::{CurveRef, TransferFunction};
use crate::transform::{
    build_program, eval_clut, table_lookup, AlphaFormat, ClutData, LoadOp, PixelBuffers,
    PixelFormat, ProfileRef, StoreOp, WorkOp,
};

const LANES: usize = 4;
const BLOCK_VECS: usize = 16;
const BLOCK_PIXELS: usize = BLOCK_VECS * LANES;

// ============================================================================
// Safe AArch64 NEON vector marshaling and math primitives
// ============================================================================

#[inline]
#[target_feature(enable = "neon")]
fn load_u32x4_from_bytes(src: &[u8; 16]) -> uint32x4_t {
    let q0 = u64::from_ne_bytes([
        src[0], src[1], src[2], src[3], src[4], src[5], src[6], src[7],
    ]);
    let q1 = u64::from_ne_bytes([
        src[8], src[9], src[10], src[11], src[12], src[13], src[14], src[15],
    ]);
    vreinterpretq_u32_u64(vsetq_lane_u64::<1>(q1, vdupq_n_u64(q0)))
}

#[inline]
#[target_feature(enable = "neon")]
fn store_u32x4_to_bytes(v: uint32x4_t, dst: &mut [u8; 16]) {
    let q = vreinterpretq_u64_u32(v);
    let b0 = vgetq_lane_u64::<0>(q).to_ne_bytes();
    let b1 = vgetq_lane_u64::<1>(q).to_ne_bytes();
    dst[0..8].copy_from_slice(&b0);
    dst[8..16].copy_from_slice(&b1);
}

#[inline]
#[target_feature(enable = "neon")]
fn load_f32x4_from_bytes(src: &[u8; 16]) -> float32x4_t {
    vreinterpretq_f32_u32(load_u32x4_from_bytes(src))
}

#[inline]
#[target_feature(enable = "neon")]
fn store_f32x4_to_bytes(v: float32x4_t, dst: &mut [u8; 16]) {
    store_u32x4_to_bytes(vreinterpretq_u32_f32(v), dst);
}

#[inline]
#[target_feature(enable = "neon")]
fn load_u8x4_as_u32x4(src: &[u8; 4]) -> uint32x4_t {
    let w = u32::from_ne_bytes(*src);
    let u8x8 = vreinterpret_u8_u32(vdup_n_u32(w));
    let u16x4 = vget_low_u16(vmovl_u8(u8x8));
    vmovl_u16(u16x4)
}

#[inline]
#[target_feature(enable = "neon")]
fn load_u16x4_as_u32x4(src: &[u8; 8]) -> uint32x4_t {
    let q = u64::from_ne_bytes(*src);
    vmovl_u16(vreinterpret_u16_u64(vdup_n_u64(q)))
}

#[inline]
#[target_feature(enable = "neon")]
fn store_u32x4_as_u8x4(v: uint32x4_t, dst: &mut [u8; 4]) {
    let p16 = vmovn_u32(v);
    let p8 = vmovn_u16(vcombine_u16(p16, p16));
    let w = vget_lane_u32::<0>(vreinterpret_u32_u8(p8));
    dst.copy_from_slice(&w.to_ne_bytes());
}

#[inline]
#[target_feature(enable = "neon")]
fn store_u32x4_as_u16x4(v: uint32x4_t, dst: &mut [u8; 8]) {
    let p16 = vmovn_u32(v);
    let q = vget_lane_u64::<0>(vreinterpret_u64_u16(p16));
    dst.copy_from_slice(&q.to_ne_bytes());
}

#[inline]
#[target_feature(enable = "neon")]
fn pack_u32x4(a: [u32; 4]) -> uint32x4_t {
    let v = vdupq_n_u32(a[0]);
    let v = vsetq_lane_u32::<1>(a[1], v);
    let v = vsetq_lane_u32::<2>(a[2], v);
    vsetq_lane_u32::<3>(a[3], v)
}

#[inline]
#[target_feature(enable = "neon")]
fn unpack_u32x4(v: uint32x4_t) -> [u32; 4] {
    [
        vgetq_lane_u32::<0>(v),
        vgetq_lane_u32::<1>(v),
        vgetq_lane_u32::<2>(v),
        vgetq_lane_u32::<3>(v),
    ]
}

#[inline]
#[target_feature(enable = "neon")]
fn pack_f32x4(a: [f32; 4]) -> float32x4_t {
    let v = vdupq_n_f32(a[0]);
    let v = vsetq_lane_f32::<1>(a[1], v);
    let v = vsetq_lane_f32::<2>(a[2], v);
    vsetq_lane_f32::<3>(a[3], v)
}

#[inline]
#[target_feature(enable = "neon")]
fn unpack_f32x4(v: float32x4_t) -> [f32; 4] {
    [
        vgetq_lane_f32::<0>(v),
        vgetq_lane_f32::<1>(v),
        vgetq_lane_f32::<2>(v),
        vgetq_lane_f32::<3>(v),
    ]
}

#[inline]
#[target_feature(enable = "neon")]
fn strip_sign_neon(x: float32x4_t) -> (float32x4_t, uint32x4_t) {
    let bits = vreinterpretq_u32_f32(x);
    let sign = vandq_u32(bits, vdupq_n_u32(0x8000_0000));
    (vreinterpretq_f32_u32(veorq_u32(bits, sign)), sign)
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_sign_neon(x: float32x4_t, sign: uint32x4_t) -> float32x4_t {
    vreinterpretq_f32_u32(vorrq_u32(sign, vreinterpretq_u32_f32(x)))
}

/// Bit-exact 4-wide match for `crate::math::log2f_`.
#[inline]
#[target_feature(enable = "neon")]
fn approx_log2_neon(x: float32x4_t) -> float32x4_t {
    let bits_s = vreinterpretq_s32_f32(x);
    let bits_u = vreinterpretq_u32_f32(x);
    let e = vmulq_f32(
        vcvtq_f32_s32(bits_s),
        vdupq_n_f32(1.0f32 / (1u32 << 23) as f32),
    );
    let m_bits = vorrq_u32(
        vandq_u32(bits_u, vdupq_n_u32(0x007f_ffff)),
        vdupq_n_u32(0x3f00_0000),
    );
    let m = vreinterpretq_f32_u32(m_bits);

    let t0 = vsubq_f32(e, vdupq_n_f32(124.225514990f32));
    let t1 = vsubq_f32(t0, vmulq_f32(vdupq_n_f32(1.498030302f32), m));
    let denom = vaddq_f32(vdupq_n_f32(0.3520887068f32), m);
    vsubq_f32(t1, vdivq_f32(vdupq_n_f32(1.725879990f32), denom))
}

/// Bit-exact 4-wide match for `crate::math::logf_`.
#[inline]
#[target_feature(enable = "neon")]
fn approx_log_neon(x: float32x4_t) -> float32x4_t {
    vmulq_f32(vdupq_n_f32(0.69314718f32), approx_log2_neon(x))
}

/// Bit-exact 4-wide match for `crate::math::approx_exp2`.
#[inline]
#[target_feature(enable = "neon")]
fn approx_exp2_neon(x: float32x4_t) -> float32x4_t {
    let fract = vsubq_f32(x, vrndmq_f32(x));
    let t0 = vaddq_f32(x, vdupq_n_f32(121.274057500f32));
    let t1 = vsubq_f32(t0, vmulq_f32(vdupq_n_f32(1.490129070f32), fract));
    let denom = vsubq_f32(vdupq_n_f32(4.84252568f32), fract);
    let t2 = vaddq_f32(t1, vdivq_f32(vdupq_n_f32(27.728023300f32), denom));
    let fbits = vmulq_f32(vdupq_n_f32((1u32 << 23) as f32), t2);
    // `vmaxnmq_f32(fbits, 0.0)` returns `0.0` on NaN (matching Rust `NaN as i32 == 0`)
    // and clamps negatives to `0.0`; `vminnmq_f32(..., F_INF_BITS)` clamps overflow to `+Inf` bits.
    let clamped = vminnmq_f32(
        vmaxnmq_f32(fbits, vdupq_n_f32(0.0f32)),
        vdupq_n_f32(0x7f80_0000u32 as f32),
    );
    vreinterpretq_f32_s32(vcvtq_s32_f32(clamped))
}

/// Bit-exact 4-wide match for `crate::math::approx_pow`.
#[inline]
#[target_feature(enable = "neon")]
fn approx_pow_neon(x: float32x4_t, y: float32x4_t) -> float32x4_t {
    let zero = vdupq_n_f32(0.0f32);
    let one = vdupq_n_f32(1.0f32);
    let pow_val = approx_exp2_neon(vmulq_f32(approx_log2_neon(x), y));
    let is_0_or_1 = vorrq_u32(vceqq_f32(x, zero), vceqq_f32(x, one));
    vbslq_f32(is_0_or_1, x, pow_val)
}

/// Bit-exact 4-wide match for `crate::math::approx_exp`.
#[inline]
#[target_feature(enable = "neon")]
fn approx_exp_neon(x: float32x4_t) -> float32x4_t {
    const LOG2_E: f32 = 1.4426950408889634074f32;
    approx_exp2_neon(vmulq_f32(vdupq_n_f32(LOG2_E), x))
}

/// Bit-exact 4-wide match for `max_f(0.0, min_f(x, 1.0))`.
#[inline]
#[target_feature(enable = "neon")]
fn clamp_01_neon(x: float32x4_t, zero: float32x4_t, one: float32x4_t) -> float32x4_t {
    // `vminq_f32(x, one)` propagates NaN (matching `min_f(NaN, 1.0) == NaN`),
    // then `vmaxnmq_f32(t, zero)` maps NaN and negatives to `+0.0` (matching `max_f(0.0, NaN) == 0.0`).
    vmaxnmq_f32(vminq_f32(x, one), zero)
}

/// Bit-exact 4-wide match for `to_fixed(f)` = `((f + 0.5) as i32) as u32`.
#[inline]
#[target_feature(enable = "neon")]
fn to_fixed_neon(f: float32x4_t) -> uint32x4_t {
    vreinterpretq_u32_s32(vcvtq_s32_f32(vaddq_f32(f, vdupq_n_f32(0.5f32))))
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_gamma_neon(g: float32x4_t, x: float32x4_t) -> float32x4_t {
    let (x_abs, sign) = strip_sign_neon(x);
    apply_sign_neon(approx_pow_neon(x_abs, g), sign)
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_tf_neon(tf: &TransferFunction, x: float32x4_t) -> float32x4_t {
    let (x_abs, sign) = strip_sign_neon(x);
    let lin = vaddq_f32(vmulq_f32(vdupq_n_f32(tf.c), x_abs), vdupq_n_f32(tf.f));
    let base = vaddq_f32(vmulq_f32(vdupq_n_f32(tf.a), x_abs), vdupq_n_f32(tf.b));
    let nonlin = vaddq_f32(approx_pow_neon(base, vdupq_n_f32(tf.g)), vdupq_n_f32(tf.e));
    let is_lin = vcltq_f32(x_abs, vdupq_n_f32(tf.d));
    apply_sign_neon(vbslq_f32(is_lin, lin, nonlin), sign)
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_pq_neon(tf: &TransferFunction, x: float32x4_t) -> float32x4_t {
    let zero = vdupq_n_f32(0.0f32);
    let (x_abs, sign) = strip_sign_neon(x);
    let xc = approx_pow_neon(x_abs, vdupq_n_f32(tf.c));
    let num_raw = vaddq_f32(vdupq_n_f32(tf.a), vmulq_f32(vdupq_n_f32(tf.b), xc));
    // Exact `max_f(num_raw, 0.0)`: `if num_raw < 0.0 { 0.0 } else { num_raw }` (preserves NaN).
    let num = vbslq_f32(vcltq_f32(num_raw, zero), zero, num_raw);
    let den = vaddq_f32(vdupq_n_f32(tf.d), vmulq_f32(vdupq_n_f32(tf.e), xc));
    let v = approx_pow_neon(vdivq_f32(num, den), vdupq_n_f32(tf.f));
    apply_sign_neon(v, sign)
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_hlg_neon(tf: &TransferFunction, x: float32x4_t) -> float32x4_t {
    let r_param = vdupq_n_f32(tf.a);
    let g_param = vdupq_n_f32(tf.b);
    let a_param = vdupq_n_f32(tf.c);
    let b_param = vdupq_n_f32(tf.d);
    let c_param = vdupq_n_f32(tf.e);
    let k_param = vdupq_n_f32(tf.f + 1.0f32);
    let (x_abs, sign) = strip_sign_neon(x);
    let xr = vmulq_f32(x_abs, r_param);
    let low = approx_pow_neon(xr, g_param);
    let high = vaddq_f32(
        approx_exp_neon(vmulq_f32(vsubq_f32(x_abs, c_param), a_param)),
        b_param,
    );
    let is_low = vcleq_f32(xr, vdupq_n_f32(1.0f32));
    let v = vbslq_f32(is_low, low, high);
    vmulq_f32(k_param, apply_sign_neon(v, sign))
}

#[inline]
#[target_feature(enable = "neon")]
fn apply_hlginv_neon(tf: &TransferFunction, x: float32x4_t) -> float32x4_t {
    let r_param = vdupq_n_f32(tf.a);
    let g_param = vdupq_n_f32(tf.b);
    let a_param = vdupq_n_f32(tf.c);
    let b_param = vdupq_n_f32(tf.d);
    let c_param = vdupq_n_f32(tf.e);
    let k_param = vdupq_n_f32(tf.f + 1.0f32);
    let (x_abs, sign) = strip_sign_neon(x);
    let xs = vdivq_f32(x_abs, k_param);
    let low = vmulq_f32(r_param, approx_pow_neon(xs, g_param));
    let high = vaddq_f32(
        vmulq_f32(a_param, approx_log_neon(vsubq_f32(xs, b_param))),
        c_param,
    );
    let is_low = vcleq_f32(xs, vdupq_n_f32(1.0f32));
    apply_sign_neon(vbslq_f32(is_low, low, high), sign)
}

#[inline]
#[target_feature(enable = "neon")]
fn compute_y_in_xyzd50_neon(x: float32x4_t, y: float32x4_t, z: float32x4_t) -> float32x4_t {
    let t0 = vmulq_f32(vdupq_n_f32(-0.02831655f32), x);
    let t1 = vmulq_f32(vdupq_n_f32(1.00995452f32), y);
    let t2 = vmulq_f32(vdupq_n_f32(0.02102382f32), z);
    vaddq_f32(vaddq_f32(t0, t1), t2)
}

// ============================================================================
// Block Load / Work / Store execution
// ============================================================================

#[inline]
#[target_feature(enable = "neon")]
#[allow(clippy::too_many_arguments)]
fn exec_load_block(
    op: LoadOp,
    src: &[u8],
    nvecs: usize,
    r: &mut [float32x4_t; BLOCK_VECS],
    g: &mut [float32x4_t; BLOCK_VECS],
    b: &mut [float32x4_t; BLOCK_VECS],
    a: &mut [float32x4_t; BLOCK_VECS],
) {
    let zero = vdupq_n_f32(0.0f32);
    let one = vdupq_n_f32(1.0f32);
    let inv255 = vdupq_n_f32(1.0f32 / 255.0f32);
    let inv65535 = vdupq_n_f32(1.0f32 / 65535.0f32);

    match op {
        LoadOp::A8 => {
            let (chunks, _) = src.as_chunks::<4>();
            for v in 0..nvecs {
                let ai = load_u8x4_as_u32x4(&chunks[v]);
                r[v] = zero;
                g[v] = zero;
                b[v] = zero;
                a[v] = vmulq_f32(vcvtq_f32_u32(ai), inv255);
            }
        }
        LoadOp::G8 => {
            let (chunks, _) = src.as_chunks::<4>();
            for v in 0..nvecs {
                let gi = load_u8x4_as_u32x4(&chunks[v]);
                let val = vmulq_f32(vcvtq_f32_u32(gi), inv255);
                r[v] = val;
                g[v] = val;
                b[v] = val;
                a[v] = one;
            }
        }
        LoadOp::GA88 => {
            let mask_ff = vdupq_n_u32(0xff);
            let (chunks, _) = src.as_chunks::<8>();
            for v in 0..nvecs {
                let uv = load_u16x4_as_u32x4(&chunks[v]);
                let val = vmulq_f32(vcvtq_f32_u32(vandq_u32(uv, mask_ff)), inv255);
                let av = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<8>(uv), mask_ff)),
                    inv255,
                );
                r[v] = val;
                g[v] = val;
                b[v] = val;
                a[v] = av;
            }
        }
        LoadOp::Rgba4444 => {
            let mask_f = vdupq_n_u32(0xf);
            let inv15 = vdupq_n_f32(1.0f32 / 15.0f32);
            let (chunks, _) = src.as_chunks::<8>();
            for v in 0..nvecs {
                let abgr = load_u16x4_as_u32x4(&chunks[v]);
                r[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<12>(abgr), mask_f)),
                    inv15,
                );
                g[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<8>(abgr), mask_f)),
                    inv15,
                );
                b[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<4>(abgr), mask_f)),
                    inv15,
                );
                a[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(abgr, mask_f)), inv15);
            }
        }
        LoadOp::Rgb565 => {
            let m_r = vdupq_n_u32(31);
            let m_g = vdupq_n_u32(63 << 5);
            let m_b = vdupq_n_u32(31 << 11);
            let s_r = vdupq_n_f32(1.0f32 / 31.0f32);
            let s_g = vdupq_n_f32(1.0f32 / ((63u32 << 5) as f32));
            let s_b = vdupq_n_f32(1.0f32 / ((31u32 << 11) as f32));
            let (chunks, _) = src.as_chunks::<8>();
            for v in 0..nvecs {
                let rgb = load_u16x4_as_u32x4(&chunks[v]);
                r[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(rgb, m_r)), s_r);
                g[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(rgb, m_g)), s_g);
                b[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(rgb, m_b)), s_b);
                a[v] = one;
            }
        }
        LoadOp::Rgb888 => {
            let (chunks, _) = src.as_chunks::<12>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let ri = pack_u32x4([s[0] as u32, s[3] as u32, s[6] as u32, s[9] as u32]);
                let gi = pack_u32x4([s[1] as u32, s[4] as u32, s[7] as u32, s[10] as u32]);
                let bi = pack_u32x4([s[2] as u32, s[5] as u32, s[8] as u32, s[11] as u32]);
                r[v] = vmulq_f32(vcvtq_f32_u32(ri), inv255);
                g[v] = vmulq_f32(vcvtq_f32_u32(gi), inv255);
                b[v] = vmulq_f32(vcvtq_f32_u32(bi), inv255);
                a[v] = one;
            }
        }
        LoadOp::Rgba8888 => {
            let mask_ff = vdupq_n_u32(0xff);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let px = load_u32x4_from_bytes(&chunks[v]);
                r[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(px, mask_ff)), inv255);
                g[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<8>(px), mask_ff)),
                    inv255,
                );
                b[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<16>(px), mask_ff)),
                    inv255,
                );
                a[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<24>(px)), inv255);
            }
        }
        LoadOp::Rgba1010102 => {
            let mask_3ff = vdupq_n_u32(0x3ff);
            let inv1023 = vdupq_n_f32(1.0f32 / 1023.0f32);
            let inv3 = vdupq_n_f32(1.0f32 / 3.0f32);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let px = load_u32x4_from_bytes(&chunks[v]);
                r[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(px, mask_3ff)), inv1023);
                g[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<10>(px), mask_3ff)),
                    inv1023,
                );
                b[v] = vmulq_f32(
                    vcvtq_f32_u32(vandq_u32(vshrq_n_u32::<20>(px), mask_3ff)),
                    inv1023,
                );
                a[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<30>(px)), inv3);
            }
        }
        LoadOp::Rgb101010xXr => {
            let c510 = vdupq_n_f32(510.0f32);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut rf = [0.0f32; 4];
                let mut gf = [0.0f32; 4];
                let mut bf = [0.0f32; 4];
                for i in 0..4 {
                    let o = i * 4;
                    let rgba = u32::from_ne_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
                    rf[i] = ((rgba & 0x3ff).wrapping_sub(384)) as f32;
                    gf[i] = (((rgba >> 10) & 0x3ff).wrapping_sub(384)) as f32;
                    bf[i] = (((rgba >> 20) & 0x3ff).wrapping_sub(384)) as f32;
                }
                r[v] = vdivq_f32(pack_f32x4(rf), c510);
                g[v] = vdivq_f32(pack_f32x4(gf), c510);
                b[v] = vdivq_f32(pack_f32x4(bf), c510);
                a[v] = one;
            }
        }
        LoadOp::Rgba10101010Xr => {
            let c510 = vdupq_n_f32(510.0f32);
            #[inline]
            fn xr64(ch: u64) -> f32 {
                if ch < 384 {
                    18446744073709551616.0f32
                } else {
                    (ch - 384) as f32
                }
            }
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut rf = [0.0f32; 4];
                let mut gf = [0.0f32; 4];
                let mut bf = [0.0f32; 4];
                let mut af = [0.0f32; 4];
                for i in 0..4 {
                    let o = i * 8;
                    let rgba = u64::from_ne_bytes([
                        s[o],
                        s[o + 1],
                        s[o + 2],
                        s[o + 3],
                        s[o + 4],
                        s[o + 5],
                        s[o + 6],
                        s[o + 7],
                    ]);
                    rf[i] = xr64((rgba >> 6) & 0x3ff);
                    gf[i] = xr64((rgba >> 22) & 0x3ff);
                    bf[i] = xr64((rgba >> 38) & 0x3ff);
                    af[i] = xr64((rgba >> 54) & 0x3ff);
                }
                r[v] = vdivq_f32(pack_f32x4(rf), c510);
                g[v] = vdivq_f32(pack_f32x4(gf), c510);
                b[v] = vdivq_f32(pack_f32x4(bf), c510);
                a[v] = vdivq_f32(pack_f32x4(af), c510);
            }
        }
        LoadOp::Rgb161616Le => {
            let (chunks, _) = src.as_chunks::<24>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut ri = [0u32; 4];
                let mut gi = [0u32; 4];
                let mut bi = [0u32; 4];
                for i in 0..4 {
                    let o = i * 6;
                    ri[i] = u16::from_le_bytes([s[o], s[o + 1]]) as u32;
                    gi[i] = u16::from_le_bytes([s[o + 2], s[o + 3]]) as u32;
                    bi[i] = u16::from_le_bytes([s[o + 4], s[o + 5]]) as u32;
                }
                r[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(ri)), inv65535);
                g[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(gi)), inv65535);
                b[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(bi)), inv65535);
                a[v] = one;
            }
        }
        LoadOp::Rgba16161616Le => {
            let mask_ffff = vdupq_n_u32(0xffff);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let lo = load_u32x4_from_bytes(&chunks[2 * v]);
                let hi = load_u32x4_from_bytes(&chunks[2 * v + 1]);
                let rg = vuzp1q_u32(lo, hi);
                let ba = vuzp2q_u32(lo, hi);
                r[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(rg, mask_ffff)), inv65535);
                g[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<16>(rg)), inv65535);
                b[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(ba, mask_ffff)), inv65535);
                a[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<16>(ba)), inv65535);
            }
        }
        LoadOp::Rgb161616Be => {
            let (chunks, _) = src.as_chunks::<24>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut ri = [0u32; 4];
                let mut gi = [0u32; 4];
                let mut bi = [0u32; 4];
                for i in 0..4 {
                    let o = i * 6;
                    ri[i] = u16::from_be_bytes([s[o], s[o + 1]]) as u32;
                    gi[i] = u16::from_be_bytes([s[o + 2], s[o + 3]]) as u32;
                    bi[i] = u16::from_be_bytes([s[o + 4], s[o + 5]]) as u32;
                }
                r[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(ri)), inv65535);
                g[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(gi)), inv65535);
                b[v] = vmulq_f32(vcvtq_f32_u32(pack_u32x4(bi)), inv65535);
                a[v] = one;
            }
        }
        LoadOp::Rgba16161616Be => {
            let mask_ffff = vdupq_n_u32(0xffff);
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let lo = vreinterpretq_u32_u8(vrev16q_u8(vreinterpretq_u8_u32(
                    load_u32x4_from_bytes(&chunks[2 * v]),
                )));
                let hi = vreinterpretq_u32_u8(vrev16q_u8(vreinterpretq_u8_u32(
                    load_u32x4_from_bytes(&chunks[2 * v + 1]),
                )));
                let rg = vuzp1q_u32(lo, hi);
                let ba = vuzp2q_u32(lo, hi);
                r[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(rg, mask_ffff)), inv65535);
                g[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<16>(rg)), inv65535);
                b[v] = vmulq_f32(vcvtq_f32_u32(vandq_u32(ba, mask_ffff)), inv65535);
                a[v] = vmulq_f32(vcvtq_f32_u32(vshrq_n_u32::<16>(ba)), inv65535);
            }
        }
        LoadOp::RgbHhh => {
            let (chunks, _) = src.as_chunks::<24>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut rf = [0.0f32; 4];
                let mut gf = [0.0f32; 4];
                let mut bf = [0.0f32; 4];
                for i in 0..4 {
                    let o = i * 6;
                    rf[i] = f32_from_half(u16::from_ne_bytes([s[o], s[o + 1]]));
                    gf[i] = f32_from_half(u16::from_ne_bytes([s[o + 2], s[o + 3]]));
                    bf[i] = f32_from_half(u16::from_ne_bytes([s[o + 4], s[o + 5]]));
                }
                r[v] = pack_f32x4(rf);
                g[v] = pack_f32x4(gf);
                b[v] = pack_f32x4(bf);
                a[v] = one;
            }
        }
        LoadOp::RgbaHhhh => {
            let (chunks, _) = src.as_chunks::<32>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut rf = [0.0f32; 4];
                let mut gf = [0.0f32; 4];
                let mut bf = [0.0f32; 4];
                let mut af = [0.0f32; 4];
                for i in 0..4 {
                    let o = i * 8;
                    rf[i] = f32_from_half(u16::from_ne_bytes([s[o], s[o + 1]]));
                    gf[i] = f32_from_half(u16::from_ne_bytes([s[o + 2], s[o + 3]]));
                    bf[i] = f32_from_half(u16::from_ne_bytes([s[o + 4], s[o + 5]]));
                    af[i] = f32_from_half(u16::from_ne_bytes([s[o + 6], s[o + 7]]));
                }
                r[v] = pack_f32x4(rf);
                g[v] = pack_f32x4(gf);
                b[v] = pack_f32x4(bf);
                a[v] = pack_f32x4(af);
            }
        }
        LoadOp::RgbFff => {
            let (chunks, _) = src.as_chunks::<48>();
            for v in 0..nvecs {
                let s = &chunks[v];
                let mut rf = [0.0f32; 4];
                let mut gf = [0.0f32; 4];
                let mut bf = [0.0f32; 4];
                for i in 0..4 {
                    let o = i * 12;
                    rf[i] = f32::from_ne_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]);
                    gf[i] = f32::from_ne_bytes([s[o + 4], s[o + 5], s[o + 6], s[o + 7]]);
                    bf[i] = f32::from_ne_bytes([s[o + 8], s[o + 9], s[o + 10], s[o + 11]]);
                }
                r[v] = pack_f32x4(rf);
                g[v] = pack_f32x4(gf);
                b[v] = pack_f32x4(bf);
                a[v] = one;
            }
        }
        LoadOp::RgbaFfff => {
            let (chunks, _) = src.as_chunks::<16>();
            for v in 0..nvecs {
                let p0 = load_f32x4_from_bytes(&chunks[4 * v]);
                let p1 = load_f32x4_from_bytes(&chunks[4 * v + 1]);
                let p2 = load_f32x4_from_bytes(&chunks[4 * v + 2]);
                let p3 = load_f32x4_from_bytes(&chunks[4 * v + 3]);
                let rb01 = vuzp1q_f32(p0, p1);
                let ga01 = vuzp2q_f32(p0, p1);
                let rb23 = vuzp1q_f32(p2, p3);
                let ga23 = vuzp2q_f32(p2, p3);
                r[v] = vuzp1q_f32(rb01, rb23);
                b[v] = vuzp2q_f32(rb01, rb23);
                g[v] = vuzp1q_f32(ga01, ga23);
                a[v] = vuzp2q_f32(ga01, ga23);
            }
        }
    }
}

#[inline(never)]
#[target_feature(enable = "neon")]
fn exec_table_block(curve: &CurveRef<'_>, ch: &mut [float32x4_t; BLOCK_VECS], nvecs: usize) {
    for slot in ch.iter_mut().take(nvecs) {
        let mut arr = unpack_f32x4(*slot);
        for val in &mut arr {
            *val = table_lookup(curve, *val);
        }
        *slot = pack_f32x4(arr);
    }
}

#[inline(never)]
#[target_feature(enable = "neon")]
fn exec_clut_block(
    clut: ClutData<'_>,
    is_a2b: bool,
    nvecs: usize,
    r: &mut [float32x4_t; BLOCK_VECS],
    g: &mut [float32x4_t; BLOCK_VECS],
    b: &mut [float32x4_t; BLOCK_VECS],
    a: &mut [float32x4_t; BLOCK_VECS],
) {
    let one = vdupq_n_f32(1.0f32);
    for v in 0..nvecs {
        let mut rv = unpack_f32x4(r[v]);
        let mut gv = unpack_f32x4(g[v]);
        let mut bv = unpack_f32x4(b[v]);
        let mut av = unpack_f32x4(a[v]);
        for i in 0..4 {
            if is_a2b {
                let mut a_copy = av[i];
                eval_clut(
                    clut.input_channels,
                    clut.output_channels,
                    clut.grid_points,
                    clut.grid_8,
                    clut.grid_16,
                    &mut rv[i],
                    &mut gv[i],
                    &mut bv[i],
                    &mut a_copy,
                );
            } else {
                eval_clut(
                    clut.input_channels,
                    clut.output_channels,
                    clut.grid_points,
                    clut.grid_8,
                    clut.grid_16,
                    &mut rv[i],
                    &mut gv[i],
                    &mut bv[i],
                    &mut av[i],
                );
            }
        }
        r[v] = pack_f32x4(rv);
        g[v] = pack_f32x4(gv);
        b[v] = pack_f32x4(bv);
        if is_a2b {
            if clut.input_channels == 4 {
                a[v] = one;
            }
        } else {
            a[v] = pack_f32x4(av);
        }
    }
}

#[inline]
#[target_feature(enable = "neon")]
fn exec_work_block(
    op: &WorkOp<'_>,
    nvecs: usize,
    r: &mut [float32x4_t; BLOCK_VECS],
    g: &mut [float32x4_t; BLOCK_VECS],
    b: &mut [float32x4_t; BLOCK_VECS],
    a: &mut [float32x4_t; BLOCK_VECS],
) {
    match *op {
        WorkOp::SwapRb => {
            for v in 0..nvecs {
                core::mem::swap(&mut r[v], &mut b[v]);
            }
        }
        WorkOp::Clamp => {
            let zero = vdupq_n_f32(0.0f32);
            let one = vdupq_n_f32(1.0f32);
            for v in 0..nvecs {
                r[v] = clamp_01_neon(r[v], zero, one);
                g[v] = clamp_01_neon(g[v], zero, one);
                b[v] = clamp_01_neon(b[v], zero, one);
                a[v] = clamp_01_neon(a[v], zero, one);
            }
        }
        WorkOp::Invert => {
            let one = vdupq_n_f32(1.0f32);
            for v in 0..nvecs {
                r[v] = vsubq_f32(one, r[v]);
                g[v] = vsubq_f32(one, g[v]);
                b[v] = vsubq_f32(one, b[v]);
                a[v] = vsubq_f32(one, a[v]);
            }
        }
        WorkOp::ForceOpaque => {
            let one = vdupq_n_f32(1.0f32);
            for slot in a.iter_mut().take(nvecs) {
                *slot = one;
            }
        }
        WorkOp::Premul => {
            for v in 0..nvecs {
                let av = a[v];
                r[v] = vmulq_f32(r[v], av);
                g[v] = vmulq_f32(g[v], av);
                b[v] = vmulq_f32(b[v], av);
            }
        }
        WorkOp::Unpremul => {
            let one = vdupq_n_f32(1.0f32);
            let inf = vdupq_n_f32(f32::INFINITY);
            for v in 0..nvecs {
                let inv_a = vdivq_f32(one, a[v]);
                let finite = vcltq_f32(inv_a, inf);
                let scale = vreinterpretq_f32_u32(vandq_u32(vreinterpretq_u32_f32(inv_a), finite));
                r[v] = vmulq_f32(r[v], scale);
                g[v] = vmulq_f32(g[v], scale);
                b[v] = vmulq_f32(b[v], scale);
            }
        }
        WorkOp::Matrix3x3(ref m) => {
            let m00 = vdupq_n_f32(m.vals[0][0]);
            let m01 = vdupq_n_f32(m.vals[0][1]);
            let m02 = vdupq_n_f32(m.vals[0][2]);
            let m10 = vdupq_n_f32(m.vals[1][0]);
            let m11 = vdupq_n_f32(m.vals[1][1]);
            let m12 = vdupq_n_f32(m.vals[1][2]);
            let m20 = vdupq_n_f32(m.vals[2][0]);
            let m21 = vdupq_n_f32(m.vals[2][1]);
            let m22 = vdupq_n_f32(m.vals[2][2]);
            for v in 0..nvecs {
                let rv = r[v];
                let gv = g[v];
                let bv = b[v];
                let nr = vaddq_f32(
                    vaddq_f32(vmulq_f32(m00, rv), vmulq_f32(m01, gv)),
                    vmulq_f32(m02, bv),
                );
                let ng = vaddq_f32(
                    vaddq_f32(vmulq_f32(m10, rv), vmulq_f32(m11, gv)),
                    vmulq_f32(m12, bv),
                );
                let nb = vaddq_f32(
                    vaddq_f32(vmulq_f32(m20, rv), vmulq_f32(m21, gv)),
                    vmulq_f32(m22, bv),
                );
                r[v] = nr;
                g[v] = ng;
                b[v] = nb;
            }
        }
        WorkOp::Matrix3x4(ref m) => {
            let m00 = vdupq_n_f32(m.vals[0][0]);
            let m01 = vdupq_n_f32(m.vals[0][1]);
            let m02 = vdupq_n_f32(m.vals[0][2]);
            let m03 = vdupq_n_f32(m.vals[0][3]);
            let m10 = vdupq_n_f32(m.vals[1][0]);
            let m11 = vdupq_n_f32(m.vals[1][1]);
            let m12 = vdupq_n_f32(m.vals[1][2]);
            let m13 = vdupq_n_f32(m.vals[1][3]);
            let m20 = vdupq_n_f32(m.vals[2][0]);
            let m21 = vdupq_n_f32(m.vals[2][1]);
            let m22 = vdupq_n_f32(m.vals[2][2]);
            let m23 = vdupq_n_f32(m.vals[2][3]);
            for v in 0..nvecs {
                let rv = r[v];
                let gv = g[v];
                let bv = b[v];
                let nr = vaddq_f32(
                    vaddq_f32(
                        vaddq_f32(vmulq_f32(m00, rv), vmulq_f32(m01, gv)),
                        vmulq_f32(m02, bv),
                    ),
                    m03,
                );
                let ng = vaddq_f32(
                    vaddq_f32(
                        vaddq_f32(vmulq_f32(m10, rv), vmulq_f32(m11, gv)),
                        vmulq_f32(m12, bv),
                    ),
                    m13,
                );
                let nb = vaddq_f32(
                    vaddq_f32(
                        vaddq_f32(vmulq_f32(m20, rv), vmulq_f32(m21, gv)),
                        vmulq_f32(m22, bv),
                    ),
                    m23,
                );
                r[v] = nr;
                g[v] = ng;
                b[v] = nb;
            }
        }
        WorkOp::LabToXyz => {
            let c100 = vdupq_n_f32(100.0f32);
            let c255 = vdupq_n_f32(255.0f32);
            let c128 = vdupq_n_f32(128.0f32);
            let c16 = vdupq_n_f32(16.0f32);
            let inv116 = vdupq_n_f32(1.0f32 / 116.0f32);
            let inv500 = vdupq_n_f32(1.0f32 / 500.0f32);
            let inv200 = vdupq_n_f32(1.0f32 / 200.0f32);
            let thresh = vdupq_n_f32(0.008856f32);
            let c16_116 = vdupq_n_f32(16.0f32 / 116.0f32);
            let inv7787 = vdupq_n_f32(1.0f32 / 7.787f32);
            let c_x = vdupq_n_f32(0.9642f32);
            let c_z = vdupq_n_f32(0.8249f32);
            for v in 0..nvecs {
                let l = vmulq_f32(r[v], c100);
                let la = vsubq_f32(vmulq_f32(g[v], c255), c128);
                let lb = vsubq_f32(vmulq_f32(b[v], c255), c128);
                let y = vmulq_f32(vaddq_f32(l, c16), inv116);
                let x = vaddq_f32(y, vmulq_f32(la, inv500));
                let z = vsubq_f32(y, vmulq_f32(lb, inv200));

                let x3 = vmulq_f32(vmulq_f32(x, x), x);
                let x = vbslq_f32(
                    vcgtq_f32(x3, thresh),
                    x3,
                    vmulq_f32(vsubq_f32(x, c16_116), inv7787),
                );
                let y3 = vmulq_f32(vmulq_f32(y, y), y);
                let y = vbslq_f32(
                    vcgtq_f32(y3, thresh),
                    y3,
                    vmulq_f32(vsubq_f32(y, c16_116), inv7787),
                );
                let z3 = vmulq_f32(vmulq_f32(z, z), z);
                let z = vbslq_f32(
                    vcgtq_f32(z3, thresh),
                    z3,
                    vmulq_f32(vsubq_f32(z, c16_116), inv7787),
                );
                r[v] = vmulq_f32(x, c_x);
                g[v] = y;
                b[v] = vmulq_f32(z, c_z);
            }
        }
        WorkOp::XyzToLab => {
            let inv_x = vdupq_n_f32(1.0f32 / 0.9642f32);
            let inv_z = vdupq_n_f32(1.0f32 / 0.8249f32);
            let thresh = vdupq_n_f32(0.008856f32);
            let third = vdupq_n_f32(1.0f32 / 3.0f32);
            let c7787 = vdupq_n_f32(7.787f32);
            let c16_116 = vdupq_n_f32(16.0f32 / 116.0f32);
            let c116 = vdupq_n_f32(116.0f32);
            let c16 = vdupq_n_f32(16.0f32);
            let c500 = vdupq_n_f32(500.0f32);
            let c200 = vdupq_n_f32(200.0f32);
            let c128 = vdupq_n_f32(128.0f32);
            let inv100 = vdupq_n_f32(1.0f32 / 100.0f32);
            let inv255 = vdupq_n_f32(1.0f32 / 255.0f32);
            for v in 0..nvecs {
                let x = vmulq_f32(r[v], inv_x);
                let y = g[v];
                let z = vmulq_f32(b[v], inv_z);

                let x = vbslq_f32(
                    vcgtq_f32(x, thresh),
                    approx_pow_neon(x, third),
                    vaddq_f32(vmulq_f32(x, c7787), c16_116),
                );
                let y = vbslq_f32(
                    vcgtq_f32(y, thresh),
                    approx_pow_neon(y, third),
                    vaddq_f32(vmulq_f32(y, c7787), c16_116),
                );
                let z = vbslq_f32(
                    vcgtq_f32(z, thresh),
                    approx_pow_neon(z, third),
                    vaddq_f32(vmulq_f32(z, c7787), c16_116),
                );

                let l = vsubq_f32(vmulq_f32(y, c116), c16);
                let la = vmulq_f32(vsubq_f32(x, y), c500);
                let lb = vmulq_f32(vsubq_f32(y, z), c200);
                r[v] = vmulq_f32(l, inv100);
                g[v] = vmulq_f32(vaddq_f32(la, c128), inv255);
                b[v] = vmulq_f32(vaddq_f32(lb, c128), inv255);
            }
        }
        WorkOp::GammaR(gv) => {
            let vg = vdupq_n_f32(gv);
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_gamma_neon(vg, *slot);
            }
        }
        WorkOp::GammaG(gv) => {
            let vg = vdupq_n_f32(gv);
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_gamma_neon(vg, *slot);
            }
        }
        WorkOp::GammaB(gv) => {
            let vg = vdupq_n_f32(gv);
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_gamma_neon(vg, *slot);
            }
        }
        WorkOp::GammaA(gv) => {
            let vg = vdupq_n_f32(gv);
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_gamma_neon(vg, *slot);
            }
        }
        WorkOp::GammaRgb(gv) => {
            let vg = vdupq_n_f32(gv);
            for v in 0..nvecs {
                r[v] = apply_gamma_neon(vg, r[v]);
                g[v] = apply_gamma_neon(vg, g[v]);
                b[v] = apply_gamma_neon(vg, b[v]);
            }
        }
        WorkOp::TfR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_tf_neon(tf, *slot);
            }
        }
        WorkOp::TfG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_tf_neon(tf, *slot);
            }
        }
        WorkOp::TfB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_tf_neon(tf, *slot);
            }
        }
        WorkOp::TfA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_tf_neon(tf, *slot);
            }
        }
        WorkOp::TfRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_tf_neon(tf, r[v]);
                g[v] = apply_tf_neon(tf, g[v]);
                b[v] = apply_tf_neon(tf, b[v]);
            }
        }
        WorkOp::PqR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_pq_neon(tf, *slot);
            }
        }
        WorkOp::PqG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_pq_neon(tf, *slot);
            }
        }
        WorkOp::PqB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_pq_neon(tf, *slot);
            }
        }
        WorkOp::PqA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_pq_neon(tf, *slot);
            }
        }
        WorkOp::PqRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_pq_neon(tf, r[v]);
                g[v] = apply_pq_neon(tf, g[v]);
                b[v] = apply_pq_neon(tf, b[v]);
            }
        }
        WorkOp::HlgR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_hlg_neon(tf, *slot);
            }
        }
        WorkOp::HlgG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_hlg_neon(tf, *slot);
            }
        }
        WorkOp::HlgB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_hlg_neon(tf, *slot);
            }
        }
        WorkOp::HlgA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_hlg_neon(tf, *slot);
            }
        }
        WorkOp::HlgRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_hlg_neon(tf, r[v]);
                g[v] = apply_hlg_neon(tf, g[v]);
                b[v] = apply_hlg_neon(tf, b[v]);
            }
        }
        WorkOp::HlgOotfScale => {
            let p02 = vdupq_n_f32(0.2f32);
            let k = vdupq_n_f32(1000.0f32 / 203.0f32);
            for v in 0..nvecs {
                let y = compute_y_in_xyzd50_neon(r[v], g[v], b[v]);
                let (y_abs, sign) = strip_sign_neon(y);
                let scale = apply_sign_neon(approx_pow_neon(y_abs, p02), sign);
                r[v] = vmulq_f32(vmulq_f32(r[v], scale), k);
                g[v] = vmulq_f32(vmulq_f32(g[v], scale), k);
                b[v] = vmulq_f32(vmulq_f32(b[v], scale), k);
            }
        }
        WorkOp::HlgInvR(ref tf) => {
            for slot in r.iter_mut().take(nvecs) {
                *slot = apply_hlginv_neon(tf, *slot);
            }
        }
        WorkOp::HlgInvG(ref tf) => {
            for slot in g.iter_mut().take(nvecs) {
                *slot = apply_hlginv_neon(tf, *slot);
            }
        }
        WorkOp::HlgInvB(ref tf) => {
            for slot in b.iter_mut().take(nvecs) {
                *slot = apply_hlginv_neon(tf, *slot);
            }
        }
        WorkOp::HlgInvA(ref tf) => {
            for slot in a.iter_mut().take(nvecs) {
                *slot = apply_hlginv_neon(tf, *slot);
            }
        }
        WorkOp::HlgInvRgb(ref tf) => {
            for v in 0..nvecs {
                r[v] = apply_hlginv_neon(tf, r[v]);
                g[v] = apply_hlginv_neon(tf, g[v]);
                b[v] = apply_hlginv_neon(tf, b[v]);
            }
        }
        WorkOp::HlgInvOotfScale => {
            let k = vdupq_n_f32(203.0f32 / 1000.0f32);
            let exp = vdupq_n_f32(1.0f32 / 1.2f32 - 1.0f32);
            for v in 0..nvecs {
                let rv = vmulq_f32(r[v], k);
                let gv = vmulq_f32(g[v], k);
                let bv = vmulq_f32(b[v], k);
                let y = compute_y_in_xyzd50_neon(rv, gv, bv);
                let (y_abs, sign) = strip_sign_neon(y);
                let scale = apply_sign_neon(approx_pow_neon(y_abs, exp), sign);
                r[v] = vmulq_f32(rv, scale);
                g[v] = vmulq_f32(gv, scale);
                b[v] = vmulq_f32(bv, scale);
            }
        }
        WorkOp::TableR(ref c) => exec_table_block(c, r, nvecs),
        WorkOp::TableG(ref c) => exec_table_block(c, g, nvecs),
        WorkOp::TableB(ref c) => exec_table_block(c, b, nvecs),
        WorkOp::TableA(ref c) => exec_table_block(c, a, nvecs),
        WorkOp::ClutA2B(a2b) => exec_clut_block(a2b, true, nvecs, r, g, b, a),
        WorkOp::ClutB2A(b2a) => exec_clut_block(b2a, false, nvecs, r, g, b, a),
    }
}

#[inline]
#[target_feature(enable = "neon")]
#[allow(clippy::too_many_arguments)]
fn exec_store_block(
    op: StoreOp,
    dst: &mut [u8],
    nvecs: usize,
    r: &[float32x4_t; BLOCK_VECS],
    g: &[float32x4_t; BLOCK_VECS],
    b: &[float32x4_t; BLOCK_VECS],
    a: &[float32x4_t; BLOCK_VECS],
) {
    let c255 = vdupq_n_f32(255.0f32);
    let c65535 = vdupq_n_f32(65535.0f32);

    match op {
        StoreOp::A8 => {
            let (chunks, _) = dst.as_chunks_mut::<4>();
            for v in 0..nvecs {
                store_u32x4_as_u8x4(to_fixed_neon(vmulq_f32(a[v], c255)), &mut chunks[v]);
            }
        }
        StoreOp::G8 => {
            let (chunks, _) = dst.as_chunks_mut::<4>();
            for v in 0..nvecs {
                store_u32x4_as_u8x4(to_fixed_neon(vmulq_f32(g[v], c255)), &mut chunks[v]);
            }
        }
        StoreOp::GA88 => {
            let (chunks, _) = dst.as_chunks_mut::<8>();
            for v in 0..nvecs {
                let gv = to_fixed_neon(vmulq_f32(g[v], c255));
                let av = to_fixed_neon(vmulq_f32(a[v], c255));
                let ga = vorrq_u32(gv, vshlq_n_u32::<8>(av));
                store_u32x4_as_u16x4(ga, &mut chunks[v]);
            }
        }
        StoreOp::Rgba4444 => {
            let c15 = vdupq_n_f32(15.0f32);
            let (chunks, _) = dst.as_chunks_mut::<8>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c15));
                let gv = to_fixed_neon(vmulq_f32(g[v], c15));
                let bv = to_fixed_neon(vmulq_f32(b[v], c15));
                let av = to_fixed_neon(vmulq_f32(a[v], c15));
                let packed = vorrq_u32(
                    vorrq_u32(vshlq_n_u32::<12>(rv), vshlq_n_u32::<8>(gv)),
                    vorrq_u32(vshlq_n_u32::<4>(bv), av),
                );
                store_u32x4_as_u16x4(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgb565 => {
            let c31 = vdupq_n_f32(31.0f32);
            let c63 = vdupq_n_f32(63.0f32);
            let (chunks, _) = dst.as_chunks_mut::<8>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c31));
                let gv = to_fixed_neon(vmulq_f32(g[v], c63));
                let bv = to_fixed_neon(vmulq_f32(b[v], c31));
                let packed = vorrq_u32(
                    vorrq_u32(rv, vshlq_n_u32::<5>(gv)),
                    vshlq_n_u32::<11>(bv),
                );
                store_u32x4_as_u16x4(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgb888 => {
            let (chunks, _) = dst.as_chunks_mut::<12>();
            for v in 0..nvecs {
                let rv = unpack_u32x4(to_fixed_neon(vmulq_f32(r[v], c255)));
                let gv = unpack_u32x4(to_fixed_neon(vmulq_f32(g[v], c255)));
                let bv = unpack_u32x4(to_fixed_neon(vmulq_f32(b[v], c255)));
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 3;
                    d[o] = rv[i] as u8;
                    d[o + 1] = gv[i] as u8;
                    d[o + 2] = bv[i] as u8;
                }
            }
        }
        StoreOp::Rgba8888 => {
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c255));
                let gv = to_fixed_neon(vmulq_f32(g[v], c255));
                let bv = to_fixed_neon(vmulq_f32(b[v], c255));
                let av = to_fixed_neon(vmulq_f32(a[v], c255));
                let packed = vorrq_u32(
                    vorrq_u32(rv, vshlq_n_u32::<8>(gv)),
                    vorrq_u32(vshlq_n_u32::<16>(bv), vshlq_n_u32::<24>(av)),
                );
                store_u32x4_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgba1010102 => {
            let c1023 = vdupq_n_f32(1023.0f32);
            let c3 = vdupq_n_f32(3.0f32);
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c1023));
                let gv = to_fixed_neon(vmulq_f32(g[v], c1023));
                let bv = to_fixed_neon(vmulq_f32(b[v], c1023));
                let av = to_fixed_neon(vmulq_f32(a[v], c3));
                let packed = vorrq_u32(
                    vorrq_u32(rv, vshlq_n_u32::<10>(gv)),
                    vorrq_u32(vshlq_n_u32::<20>(bv), vshlq_n_u32::<30>(av)),
                );
                store_u32x4_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgb101010xXr => {
            let zero = vdupq_n_f32(0.0f32);
            let c510 = vdupq_n_f32(510.0f32);
            let c384 = vdupq_n_f32(384.0f32);
            let c1023 = vdupq_n_f32(1023.0f32);
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(r[v], c510), c384), c1023),
                    zero,
                ));
                let gv = to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(g[v], c510), c384), c1023),
                    zero,
                ));
                let bv = to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(b[v], c510), c384), c1023),
                    zero,
                ));
                let packed = vorrq_u32(
                    vorrq_u32(rv, vshlq_n_u32::<10>(gv)),
                    vshlq_n_u32::<20>(bv),
                );
                store_u32x4_to_bytes(packed, &mut chunks[v]);
            }
        }
        StoreOp::Rgba10101010Xr => {
            let zero = vdupq_n_f32(0.0f32);
            let c510 = vdupq_n_f32(510.0f32);
            let c384 = vdupq_n_f32(384.0f32);
            let c1023 = vdupq_n_f32(1023.0f32);
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = unpack_u32x4(to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(r[v], c510), c384), c1023),
                    zero,
                )));
                let gv = unpack_u32x4(to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(g[v], c510), c384), c1023),
                    zero,
                )));
                let bv = unpack_u32x4(to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(b[v], c510), c384), c1023),
                    zero,
                )));
                let av = unpack_u32x4(to_fixed_neon(vmaxnmq_f32(
                    vminq_f32(vaddq_f32(vmulq_f32(a[v], c510), c384), c1023),
                    zero,
                )));
                let d = &mut chunks[v];
                for i in 0..4 {
                    let word = ((rv[i] as u64) << 6)
                        | ((gv[i] as u64) << 22)
                        | ((bv[i] as u64) << 38)
                        | ((av[i] as u64) << 54);
                    let o = i * 8;
                    d[o..o + 8].copy_from_slice(&word.to_ne_bytes());
                }
            }
        }
        StoreOp::Rgb161616Le => {
            let (chunks, _) = dst.as_chunks_mut::<24>();
            for v in 0..nvecs {
                let rv = unpack_u32x4(to_fixed_neon(vmulq_f32(r[v], c65535)));
                let gv = unpack_u32x4(to_fixed_neon(vmulq_f32(g[v], c65535)));
                let bv = unpack_u32x4(to_fixed_neon(vmulq_f32(b[v], c65535)));
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&(rv[i] as u16).to_le_bytes());
                    d[o + 2..o + 4].copy_from_slice(&(gv[i] as u16).to_le_bytes());
                    d[o + 4..o + 6].copy_from_slice(&(bv[i] as u16).to_le_bytes());
                }
            }
        }
        StoreOp::Rgba16161616Le => {
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c65535));
                let gv = to_fixed_neon(vmulq_f32(g[v], c65535));
                let bv = to_fixed_neon(vmulq_f32(b[v], c65535));
                let av = to_fixed_neon(vmulq_f32(a[v], c65535));
                let rg = vorrq_u32(rv, vshlq_n_u32::<16>(gv));
                let ba = vorrq_u32(bv, vshlq_n_u32::<16>(av));
                store_u32x4_to_bytes(vzip1q_u32(rg, ba), &mut chunks[2 * v]);
                store_u32x4_to_bytes(vzip2q_u32(rg, ba), &mut chunks[2 * v + 1]);
            }
        }
        StoreOp::Rgb161616Be => {
            let (chunks, _) = dst.as_chunks_mut::<24>();
            for v in 0..nvecs {
                let rv = unpack_u32x4(to_fixed_neon(vmulq_f32(r[v], c65535)));
                let gv = unpack_u32x4(to_fixed_neon(vmulq_f32(g[v], c65535)));
                let bv = unpack_u32x4(to_fixed_neon(vmulq_f32(b[v], c65535)));
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&(rv[i] as u16).to_be_bytes());
                    d[o + 2..o + 4].copy_from_slice(&(gv[i] as u16).to_be_bytes());
                    d[o + 4..o + 6].copy_from_slice(&(bv[i] as u16).to_be_bytes());
                }
            }
        }
        StoreOp::Rgba16161616Be => {
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rv = to_fixed_neon(vmulq_f32(r[v], c65535));
                let gv = to_fixed_neon(vmulq_f32(g[v], c65535));
                let bv = to_fixed_neon(vmulq_f32(b[v], c65535));
                let av = to_fixed_neon(vmulq_f32(a[v], c65535));
                let rg = vorrq_u32(rv, vshlq_n_u32::<16>(gv));
                let ba = vorrq_u32(bv, vshlq_n_u32::<16>(av));
                let out0 = vreinterpretq_u32_u8(vrev16q_u8(vreinterpretq_u8_u32(
                    vzip1q_u32(rg, ba),
                )));
                let out1 = vreinterpretq_u32_u8(vrev16q_u8(vreinterpretq_u8_u32(
                    vzip2q_u32(rg, ba),
                )));
                store_u32x4_to_bytes(out0, &mut chunks[2 * v]);
                store_u32x4_to_bytes(out1, &mut chunks[2 * v + 1]);
            }
        }
        StoreOp::RgbHhh => {
            let (chunks, _) = dst.as_chunks_mut::<24>();
            for v in 0..nvecs {
                let rv = unpack_f32x4(r[v]);
                let gv = unpack_f32x4(g[v]);
                let bv = unpack_f32x4(b[v]);
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 6;
                    d[o..o + 2].copy_from_slice(&half_from_f32(rv[i]).to_ne_bytes());
                    d[o + 2..o + 4].copy_from_slice(&half_from_f32(gv[i]).to_ne_bytes());
                    d[o + 4..o + 6].copy_from_slice(&half_from_f32(bv[i]).to_ne_bytes());
                }
            }
        }
        StoreOp::RgbaHhhh => {
            let (chunks, _) = dst.as_chunks_mut::<32>();
            for v in 0..nvecs {
                let rv = unpack_f32x4(r[v]);
                let gv = unpack_f32x4(g[v]);
                let bv = unpack_f32x4(b[v]);
                let av = unpack_f32x4(a[v]);
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 8;
                    d[o..o + 2].copy_from_slice(&half_from_f32(rv[i]).to_ne_bytes());
                    d[o + 2..o + 4].copy_from_slice(&half_from_f32(gv[i]).to_ne_bytes());
                    d[o + 4..o + 6].copy_from_slice(&half_from_f32(bv[i]).to_ne_bytes());
                    d[o + 6..o + 8].copy_from_slice(&half_from_f32(av[i]).to_ne_bytes());
                }
            }
        }
        StoreOp::RgbFff => {
            let (chunks, _) = dst.as_chunks_mut::<48>();
            for v in 0..nvecs {
                let rv = unpack_f32x4(r[v]);
                let gv = unpack_f32x4(g[v]);
                let bv = unpack_f32x4(b[v]);
                let d = &mut chunks[v];
                for i in 0..4 {
                    let o = i * 12;
                    d[o..o + 4].copy_from_slice(&rv[i].to_ne_bytes());
                    d[o + 4..o + 8].copy_from_slice(&gv[i].to_ne_bytes());
                    d[o + 8..o + 12].copy_from_slice(&bv[i].to_ne_bytes());
                }
            }
        }
        StoreOp::RgbaFfff => {
            let (chunks, _) = dst.as_chunks_mut::<16>();
            for v in 0..nvecs {
                let rg01 = vreinterpretq_u64_f32(vzip1q_f32(r[v], g[v]));
                let rg23 = vreinterpretq_u64_f32(vzip2q_f32(r[v], g[v]));
                let ba01 = vreinterpretq_u64_f32(vzip1q_f32(b[v], a[v]));
                let ba23 = vreinterpretq_u64_f32(vzip2q_f32(b[v], a[v]));
                store_f32x4_to_bytes(
                    vreinterpretq_f32_u64(vzip1q_u64(rg01, ba01)),
                    &mut chunks[4 * v],
                );
                store_f32x4_to_bytes(
                    vreinterpretq_f32_u64(vzip2q_u64(rg01, ba01)),
                    &mut chunks[4 * v + 1],
                );
                store_f32x4_to_bytes(
                    vreinterpretq_f32_u64(vzip1q_u64(rg23, ba23)),
                    &mut chunks[4 * v + 2],
                );
                store_f32x4_to_bytes(
                    vreinterpretq_f32_u64(vzip2q_u64(rg23, ba23)),
                    &mut chunks[4 * v + 3],
                );
            }
        }
    }
}

/// AArch64 NEON-accelerated equivalent of `crate::transform::transform`, bit-exact
/// across all 42 `PixelFormat` values, all 3 `AlphaFormat` modes, and all ICC profiles.
#[target_feature(enable = "neon")]
#[allow(clippy::too_many_arguments)]
pub fn transform_neon<'a>(
    buffers: PixelBuffers<'_>,
    src_fmt: PixelFormat,
    src_alpha: AlphaFormat,
    src_profile: &'a ProfileRef<'a>,
    dst_fmt: PixelFormat,
    dst_alpha: AlphaFormat,
    dst_profile: &'a ProfileRef<'a>,
    same_profile: bool,
    npixels: usize,
) -> bool {
    let Some(compiled) = build_program(
        &buffers,
        src_fmt,
        src_alpha,
        src_profile,
        dst_fmt,
        dst_alpha,
        dst_profile,
        same_profile,
        npixels,
    ) else {
        return false;
    };

    if npixels == 0 {
        return true;
    }

    let active_ops = &compiled.prog.ops[..compiled.prog.len];
    let load_op = compiled.load_op;
    let store_op = compiled.store_op;
    let src_bpp = compiled.src_bpp;
    let dst_bpp = compiled.dst_bpp;

    let zero = vdupq_n_f32(0.0f32);
    let mut r = [zero; BLOCK_VECS];
    let mut g = [zero; BLOCK_VECS];
    let mut b = [zero; BLOCK_VECS];
    let mut a = [zero; BLOCK_VECS];

    match buffers {
        PixelBuffers::Separate { src, dst } => {
            let mut done = 0usize;
            while npixels - done >= BLOCK_PIXELS {
                let s = &src[done * src_bpp..(done + BLOCK_PIXELS) * src_bpp];
                let d = &mut dst[done * dst_bpp..(done + BLOCK_PIXELS) * dst_bpp];
                exec_load_block(load_op, s, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, d, BLOCK_VECS, &r, &g, &b, &a);
                done += BLOCK_PIXELS;
            }
            let rem = npixels - done;
            let full_vecs = rem / LANES;
            if full_vecs > 0 {
                let count = full_vecs * LANES;
                let s = &src[done * src_bpp..(done + count) * src_bpp];
                let d = &mut dst[done * dst_bpp..(done + count) * dst_bpp];
                exec_load_block(load_op, s, full_vecs, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, full_vecs, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, d, full_vecs, &r, &g, &b, &a);
                done += count;
            }
            let tail = npixels - done;
            if tail > 0 {
                let mut tmp = [0u8; 16 * LANES];
                let src_tail = tail * src_bpp;
                let dst_tail = tail * dst_bpp;
                tmp[..src_tail].copy_from_slice(&src[done * src_bpp..done * src_bpp + src_tail]);
                exec_load_block(load_op, &tmp, 1, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, 1, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, &mut tmp, 1, &r, &g, &b, &a);
                dst[done * dst_bpp..done * dst_bpp + dst_tail].copy_from_slice(&tmp[..dst_tail]);
            }
        }
        PixelBuffers::InPlace(buf) => {
            let mut done = 0usize;
            while npixels - done >= BLOCK_PIXELS {
                let chunk = &mut buf[done * src_bpp..(done + BLOCK_PIXELS) * src_bpp];
                exec_load_block(load_op, chunk, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, BLOCK_VECS, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, chunk, BLOCK_VECS, &r, &g, &b, &a);
                done += BLOCK_PIXELS;
            }
            let rem = npixels - done;
            let full_vecs = rem / LANES;
            if full_vecs > 0 {
                let count = full_vecs * LANES;
                let chunk = &mut buf[done * src_bpp..(done + count) * src_bpp];
                exec_load_block(load_op, chunk, full_vecs, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, full_vecs, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, chunk, full_vecs, &r, &g, &b, &a);
                done += count;
            }
            let tail = npixels - done;
            if tail > 0 {
                let mut tmp = [0u8; 16 * LANES];
                let tail_bytes = tail * src_bpp;
                let off = done * src_bpp;
                tmp[..tail_bytes].copy_from_slice(&buf[off..off + tail_bytes]);
                exec_load_block(load_op, &tmp, 1, &mut r, &mut g, &mut b, &mut a);
                for op in active_ops {
                    exec_work_block(op, 1, &mut r, &mut g, &mut b, &mut a);
                }
                exec_store_block(store_op, &mut tmp, 1, &r, &g, &b, &a);
                buf[off..off + tail_bytes].copy_from_slice(&tmp[..tail_bytes]);
            }
        }
    }

    true
}
