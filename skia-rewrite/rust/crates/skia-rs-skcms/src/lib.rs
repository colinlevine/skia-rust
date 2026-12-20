//! Safe Rust implementation of Skia's `skcms` color management module.
//!
//! Covers 100% of `modules/skcms/` (`skcms.cc` and `Transform_inl.h`):
//! - Portable math approximations and IEEE-754 F16 <-> F32 conversions
//! - 3x3 / 3x4 color matrices, Bradford chromatic adaptation, primaries -> XYZD50
//! - Transfer functions (sRGBish, PQish, HLGish, HLGinvish, PQ, HLG), inversion,
//!   and Gauss-Newton parametric curve fitting
//! - ICC v2/v4 profile parsing (TRC/XYZ, Grayscale kTRC, mft1/mft2/mAB/mBA,
//!   CICP, HAGC, CHAD, WTPT)
//! - Full pixel format and color pipeline `transform` across all 42
//!   `skcms_PixelFormat` and 3 `skcms_AlphaFormat` combinations.

#![forbid(unsafe_code)]

pub mod math;
pub mod matrix;
pub mod profile;
pub mod transfer;
pub mod transform;
#[cfg(target_arch = "x86_64")]
pub mod transform_avx2;
#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
pub mod transform_neon;

pub use math::powf_;
pub use matrix::{
    adapt_to_xyzd50, primaries_to_xyzd50, Matrix3x3, Matrix3x4, IDENTITY_3X3, IDENTITY_3X4,
    SRGB_TO_XYZD50,
};
pub use profile::{
    get_chad, get_input_channel_count, get_tag_by_index, get_tag_by_signature, get_wtpt,
    make_usable_as_destination, make_usable_as_destination_with_single_curve, parse,
    parse_with_a2b_priority, trcs_are_approximate_inverse, DestinationUsability, ParsedA2B,
    ParsedB2A, ParsedCurve, ParsedHAGC, ParsedProfile, TagInfo, CICP, MAX_GRID_POINTS,
    SKCMS_252_RANDOM_BYTES,
};
pub use transfer::{
    approximate_curve, are_approximate_inverses, eval_curve, max_roundtrip_error, CurveRef,
    TFType, TransferFunction, IDENTITY_TRANSFER_FUNCTION, MAX_TABLE_ENTRIES,
    SRGB_INVERSE_TRANSFER_FUNCTION, SRGB_TRANSFER_FUNCTION,
};
pub use transform::{
    approximately_equal_profiles, disable_runtime_cpu_detection, runtime_cpu_detection_enabled,
    transform, A2BRef, AlphaFormat, B2ARef, PixelBuffers, PixelFormat, ProfileRef,
};
#[cfg(target_arch = "x86_64")]
pub use transform_avx2::transform_avx2;
#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
pub use transform_neon::transform_neon;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{f32_from_half, half_from_f32, max_f, min_f};
    use crate::profile::{
        SIG_A2B0, SIG_ACSP, SIG_B2A0, SIG_BTRC, SIG_BXYZ, SIG_CHAD, SIG_CICP, SIG_CMYK, SIG_CURV,
        SIG_GRAY, SIG_GTRC, SIG_GXYZ, SIG_HAGC, SIG_HAGC_TYPE, SIG_KTRC, SIG_LAB, SIG_MAB, SIG_MBA,
        SIG_MFT1, SIG_MFT2, SIG_PARA, SIG_RGB, SIG_RTRC, SIG_RXYZ, SIG_SF32, SIG_WTPT, SIG_XYZ,
    };

    fn push_u16_be(buf: &mut Vec<u8>, v: u16) {
        buf.extend_from_slice(&v.to_be_bytes());
    }

    fn push_u32_be(buf: &mut Vec<u8>, v: u32) {
        buf.extend_from_slice(&v.to_be_bytes());
    }

    fn push_fixed_be(buf: &mut Vec<u8>, v: f32) {
        let fixed = (v * 65536.0f32).round() as i32;
        buf.extend_from_slice(&fixed.to_be_bytes());
    }

    /// Helper to assemble a valid ICC profile from raw `(signature, payload)` tags.
    fn build_icc(dcs: u32, pcs: u32, tags: &[(u32, Vec<u8>)], slack: usize) -> Vec<u8> {
        let header_and_table = 132 + tags.len() * 12;
        let mut data_offset = header_and_table;
        let mut tag_offsets = Vec::with_capacity(tags.len());
        let mut payload = Vec::new();
        for (_, data) in tags {
            tag_offsets.push((data_offset as u32, data.len() as u32));
            payload.extend_from_slice(data);
            while payload.len() % 4 != 0 {
                payload.push(0);
            }
            data_offset = header_and_table + payload.len();
        }
        let total_size = header_and_table + payload.len();

        let mut buf = vec![0u8; 132];
        // size
        buf[0..4].copy_from_slice(&(total_size as u32).to_be_bytes());
        // version 4.3
        buf[8..12].copy_from_slice(&0x0430_0000u32.to_be_bytes());
        // data_color_space
        buf[16..20].copy_from_slice(&dcs.to_be_bytes());
        // pcs
        buf[20..24].copy_from_slice(&pcs.to_be_bytes());
        // 'acsp' signature
        buf[36..40].copy_from_slice(&SIG_ACSP.to_be_bytes());
        // D50 illuminant (0.9642, 1.0, 0.8249)
        let ix = (0.9642f32 * 65536.0f32).round() as i32;
        let iy = (1.0000f32 * 65536.0f32).round() as i32;
        let iz = (0.8249f32 * 65536.0f32).round() as i32;
        buf[68..72].copy_from_slice(&ix.to_be_bytes());
        buf[72..76].copy_from_slice(&iy.to_be_bytes());
        buf[76..80].copy_from_slice(&iz.to_be_bytes());
        // tag_count
        buf[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());

        for (i, (sig, _)) in tags.iter().enumerate() {
            push_u32_be(&mut buf, *sig);
            push_u32_be(&mut buf, tag_offsets[i].0);
            push_u32_be(&mut buf, tag_offsets[i].1);
        }
        buf.extend_from_slice(&payload);
        buf.resize(buf.len() + slack, 0);
        buf
    }

    fn make_xyz_tag(x: f32, y: f32, z: f32) -> Vec<u8> {
        let mut v = Vec::new();
        push_u32_be(&mut v, SIG_XYZ);
        push_u32_be(&mut v, 0);
        push_fixed_be(&mut v, x);
        push_fixed_be(&mut v, y);
        push_fixed_be(&mut v, z);
        v
    }

    fn make_para_srgb_tag() -> Vec<u8> {
        let mut v = Vec::new();
        push_u32_be(&mut v, SIG_PARA);
        push_u32_be(&mut v, 0);
        push_u16_be(&mut v, 3); // kGABCD
        push_u16_be(&mut v, 0);
        push_fixed_be(&mut v, 2.4f32);
        push_fixed_be(&mut v, (1.0 / 1.055) as f32);
        push_fixed_be(&mut v, (0.055 / 1.055) as f32);
        push_fixed_be(&mut v, (1.0 / 12.92) as f32);
        push_fixed_be(&mut v, 0.04045f32);
        v
    }

    fn make_curv_gamma_tag(gamma_8_8: u16) -> Vec<u8> {
        let mut v = Vec::new();
        push_u32_be(&mut v, SIG_CURV);
        push_u32_be(&mut v, 0);
        push_u32_be(&mut v, 1);
        push_u16_be(&mut v, gamma_8_8);
        v
    }

    fn make_curv_table_tag(entries: &[u16]) -> Vec<u8> {
        let mut v = Vec::new();
        push_u32_be(&mut v, SIG_CURV);
        push_u32_be(&mut v, 0);
        push_u32_be(&mut v, entries.len() as u32);
        for &e in entries {
            push_u16_be(&mut v, e);
        }
        v
    }

    // ------------------------------------------------------------------------
    // Math & Half-Float Tests
    // ------------------------------------------------------------------------

    #[test]
    fn half_float_exhaustive_roundtrip_all_65536() {
        for h in 0u16..=u16::MAX {
            let f = f32_from_half(h);
            let h2 = half_from_f32(f);
            if f.is_nan() {
                assert_eq!(h2 & 0x7c00, 0x7c00, "NaN exponent for h={h:#06x}");
                assert_ne!(h2 & 0x03ff, 0, "NaN mantissa for h={h:#06x}");
            } else {
                assert_eq!(h, h2, "roundtrip mismatch for h={h:#06x} -> f={f} -> h2={h2:#06x}");
            }
        }
    }

    #[test]
    fn half_float_rounding_and_edges() {
        // Exact zero & negative zero
        assert_eq!(half_from_f32(0.0), 0x0000);
        assert_eq!(half_from_f32(-0.0), 0x8000);
        assert_eq!(f32_from_half(0x0000).to_bits(), 0x0000_0000);
        assert_eq!(f32_from_half(0x8000).to_bits(), 0x8000_0000);

        // 1.0, -2.0, 0.5
        assert_eq!(half_from_f32(1.0), 0x3c00);
        assert_eq!(half_from_f32(-2.0), 0xc000);
        assert_eq!(half_from_f32(0.5), 0x3800);

        // Overflow -> Inf (65520 is exact tie between 65504 (odd) and 65536 (even) -> Inf)
        assert_eq!(half_from_f32(65504.0), 0x7bff);
        assert_eq!(half_from_f32(65519.0), 0x7bff);
        assert_eq!(half_from_f32(65520.0), 0x7c00);
        assert_eq!(half_from_f32(-100000.0), 0xfc00);

        // Subnormals: 2^-24 is smallest subnormal (0x0001); 2^-25 ties to even (0x0000)
        assert_eq!(half_from_f32(2.0f32.powi(-24)), 0x0001);
        assert_eq!(half_from_f32(2.0f32.powi(-25)), 0x0000);
        assert_eq!(half_from_f32(2.0f32.powi(-25) * 1.0001), 0x0001);
        assert_eq!(half_from_f32(3.0 * 2.0f32.powi(-25)), 0x0002); // tie to even -> 2

        // Round-to-nearest-even in normal range: 1.0 + 0.5 ULP(f16) = 1 + 2^-11 ties to even (1.0)
        assert_eq!(half_from_f32(1.0 + 2.0f32.powi(-11)), 0x3c00);
        // 1.0 + 1.5 ULP(f16) ties to even (1.0 + 2 ULP = 0x3c02)
        assert_eq!(half_from_f32(1.0 + 3.0 * 2.0f32.powi(-11)), 0x3c02);
    }

    #[test]
    fn clamp_nan_semantics_match_skcms() {
        let clamped = max_f(0.0, min_f(f32::NAN, 1.0));
        assert_eq!(clamped, 0.0);
        assert_eq!(max_f(0.0, min_f(-5.0, 1.0)), 0.0);
        assert_eq!(max_f(0.0, min_f(5.0, 1.0)), 1.0);
    }

    #[test]
    fn powf_accuracy() {
        assert_eq!(powf_(0.0, 2.2), 0.0);
        assert_eq!(powf_(-1.0, 2.2), 0.0);
        assert_eq!(powf_(1.0, 2.2), 1.0);
        assert!((powf_(0.5, 2.2) - 0.5f32.powf(2.2)).abs() < 1e-4);
        assert!((powf_(0.25, 0.45) - 0.25f32.powf(0.45)).abs() < 1e-4);
    }

    // ------------------------------------------------------------------------
    // Matrix & Primaries Tests
    // ------------------------------------------------------------------------

    #[test]
    fn matrix_invert_and_concat() {
        let inv = SRGB_TO_XYZD50.invert().expect("sRGB matrix must invert");
        let prod = SRGB_TO_XYZD50.concat(&inv);
        for r in 0..3 {
            for c in 0..3 {
                let expected = if r == c { 1.0 } else { 0.0 };
                assert!((prod.vals[r][c] - expected).abs() < 1e-6);
            }
        }
        // Singular matrix fails
        let singular = Matrix3x3::default();
        assert!(singular.invert().is_none());
        // Non-finite matrix check
        let mut nan_m = IDENTITY_3X3;
        nan_m.vals[1][2] = f32::NAN;
        assert!(!nan_m.is_finite());
        assert!(nan_m.invert().is_none());
    }

    #[test]
    fn primaries_srgb_display_p3_rec2020() {
        // sRGB primaries (D65)
        let srgb = primaries_to_xyzd50(0.64, 0.33, 0.30, 0.60, 0.15, 0.06, 0.3127, 0.3290)
            .expect("sRGB primaries");
        for r in 0..3 {
            for c in 0..3 {
                assert!(
                    (srgb.vals[r][c] - SRGB_TO_XYZD50.vals[r][c]).abs() < 1e-3,
                    "mismatch at [{r}][{c}]: {} vs {}",
                    srgb.vals[r][c],
                    SRGB_TO_XYZD50.vals[r][c]
                );
            }
        }
        // Display P3 primaries (D65)
        let p3 = primaries_to_xyzd50(0.680, 0.320, 0.265, 0.690, 0.150, 0.060, 0.3127, 0.3290)
            .expect("Display P3 primaries");
        assert!(p3.is_finite());
        assert!(p3.invert().is_some());
        // Rec.2020 primaries (D65)
        let rec2020 = primaries_to_xyzd50(0.708, 0.292, 0.170, 0.797, 0.131, 0.046, 0.3127, 0.3290)
            .expect("Rec2020 primaries");
        assert!(rec2020.is_finite());
        // Invalid whitepoint
        assert!(adapt_to_xyzd50(0.3, 0.0).is_none());
        assert!(adapt_to_xyzd50(-0.1, 0.3).is_none());
    }

    // ------------------------------------------------------------------------
    // Transfer Function & Curve Fitting Tests
    // ------------------------------------------------------------------------

    #[test]
    fn transfer_function_classification_eval_and_invert() {
        assert_eq!(SRGB_TRANSFER_FUNCTION.get_type(), TFType::SRGBish);
        assert!(SRGB_TRANSFER_FUNCTION.is_srgbish());
        assert!(!SRGB_TRANSFER_FUNCTION.is_pq());

        let inv = SRGB_TRANSFER_FUNCTION.invert().expect("sRGB invert");
        assert!(inv.is_srgbish());
        // Verify inv(srgb(1.0)) == 1.0 invariant
        assert!((inv.eval(SRGB_TRANSFER_FUNCTION.eval(1.0)) - 1.0).abs() < 1e-5);
        for i in 0..=100 {
            let x = i as f32 / 100.0;
            let y = SRGB_TRANSFER_FUNCTION.eval(x);
            let x2 = inv.eval(y);
            assert!((x - x2).abs() < 5e-4, "sRGB roundtrip failed at {x}: {x2}");
        }

        // PQish
        let pqish = TransferFunction::make_pqish(
            -107.0 / 128.0,
            1.0,
            32.0 / 2523.0,
            2413.0 / 128.0,
            -2392.0 / 128.0,
            8192.0 / 1305.0,
        );
        assert!(pqish.is_pqish());
        let pqish_inv = pqish.invert().expect("PQish invert");
        assert!(pqish_inv.is_pqish());
        assert!((pqish_inv.eval(pqish.eval(0.5)) - 0.5).abs() < 2e-3);

        // HLGish & HLGinvish
        let hlgish = TransferFunction::make_scaled_hlgish(
            1.0 / 12.0,
            2.0,
            2.0,
            1.0 / 0.17883277,
            0.28466892,
            0.55991073,
        );
        assert!(hlgish.is_hlgish());
        let hlginv = hlgish.invert().expect("HLGish invert");
        assert_eq!(hlginv.get_type(), TFType::HLGinvish);
        assert!((hlginv.eval(hlgish.eval(0.75)) - 0.75).abs() < 2e-3);
        let hlg_back = hlginv.invert().expect("HLGinvish invert");
        assert!(hlg_back.is_hlgish());

        // PQ and HLG (non-invertible)
        let pq = TransferFunction::make_pq(203.0);
        assert!(pq.is_pq());
        assert!(pq.invert().is_none());
        assert!((pq.eval(0.0) - 0.0).abs() < 1e-6);
        assert!((pq.eval(1.0) - 1.0).abs() < 1e-3);

        let hlg = TransferFunction::make_hlg(203.0, 1000.0, 1.2);
        assert!(hlg.is_hlg());
        assert!(hlg.invert().is_none());
        assert!((hlg.eval(0.5) - (0.25 / 3.0)).abs() < 1e-5);
        assert!((hlg.eval(1.0) - 1.0).abs() < 1e-3);

        // Invalid TFs
        let bad = TransferFunction {
            g: -999.0,
            ..Default::default()
        };
        assert_eq!(bad.get_type(), TFType::Invalid);
        let bad_pq = TransferFunction {
            g: -5.0,
            a: 203.0,
            b: 1.0,
            ..Default::default()
        };
        assert_eq!(bad_pq.get_type(), TFType::Invalid);
    }

    #[test]
    fn approximate_curve_srgb_and_linear_tables() {
        // 16-bit sRGB table (1024 entries)
        let mut srgb_tbl = Vec::with_capacity(1024 * 2);
        for i in 0..1024 {
            let x = i as f32 / 1023.0;
            let y = SRGB_TRANSFER_FUNCTION.eval(x);
            let u = (y * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16;
            srgb_tbl.extend_from_slice(&u.to_be_bytes());
        }
        let curve = CurveRef::Table16(&srgb_tbl);
        assert!(are_approximate_inverses(&curve, &SRGB_INVERSE_TRANSFER_FUNCTION));

        let (approx, err) = approximate_curve(&curve).expect("sRGB curve approximation");
        assert!(err < 1.0 / 512.0, "max_error too large: {err}");
        assert!(approx.is_srgbish());
        assert!(approx.invert().is_some());

        // Linear 8-bit table (256 entries)
        let lin_tbl: Vec<u8> = (0..=255u8).collect();
        let lin_curve = CurveRef::Table8(&lin_tbl);
        let (lin_approx, lin_err) = approximate_curve(&lin_curve).expect("linear curve approx");
        // powf_(x, 1.0) uses approx exp2(log2(x)) with ~1.5e-4 error, well below 1/512.
        assert!(lin_err < 1.0 / 512.0, "lin_err={lin_err}");
        assert!((lin_approx.g - 1.0).abs() < 1e-5);
        assert!((lin_approx.a - 1.0).abs() < 1e-5);

        // Invalid curves
        assert!(approximate_curve(&CurveRef::Parametric(SRGB_TRANSFER_FUNCTION)).is_none());
        assert!(approximate_curve(&CurveRef::InvalidTable(1)).is_none());
        assert_eq!(
            max_roundtrip_error(&CurveRef::InvalidTable(1), &IDENTITY_TRANSFER_FUNCTION),
            f32::INFINITY
        );
    }

    // ------------------------------------------------------------------------
    // ICC Profile Parsing Tests
    // ------------------------------------------------------------------------

    #[test]
    fn parse_rgb_icc_with_tags_chad_wtpt_cicp_hagc() {
        let mut chad = Vec::new();
        push_u32_be(&mut chad, SIG_SF32);
        push_u32_be(&mut chad, 0);
        for r in 0..3 {
            for c in 0..3 {
                push_fixed_be(&mut chad, if r == c { 1.0 } else { 0.0 });
            }
        }
        let mut cicp = Vec::new();
        push_u32_be(&mut cicp, SIG_CICP);
        push_u32_be(&mut cicp, 0);
        cicp.extend_from_slice(&[1, 13, 0, 1]); // sRGB CICP

        let mut hagc = Vec::new();
        push_u32_be(&mut hagc, SIG_HAGC_TYPE);
        push_u32_be(&mut hagc, 0);
        push_u32_be(&mut hagc, 4);
        hagc.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let tags = vec![
            (SIG_RXYZ, make_xyz_tag(0.436065674, 0.222488403, 0.013916016)),
            (SIG_GXYZ, make_xyz_tag(0.385147095, 0.716873169, 0.097076416)),
            (SIG_BXYZ, make_xyz_tag(0.143066406, 0.060607910, 0.714096069)),
            (SIG_RTRC, make_para_srgb_tag()),
            (SIG_GTRC, make_para_srgb_tag()),
            (SIG_BTRC, make_para_srgb_tag()),
            (SIG_WTPT, make_xyz_tag(0.95047, 1.0, 1.08883)),
            (SIG_CHAD, chad),
            (SIG_CICP, cicp),
            (SIG_HAGC, hagc),
        ];

        let icc = build_icc(SIG_RGB, SIG_XYZ, &tags, 0);
        let (parsed, ok) = parse(&icc);
        assert!(ok);
        assert!(parsed.has_trc);
        assert!(parsed.has_to_xyzd50);
        assert!(parsed.has_cicp);
        assert!(parsed.has_hagc);
        assert_eq!(parsed.cicp.color_primaries, 1);
        assert_eq!(parsed.cicp.transfer_characteristics, 13);
        assert_eq!(parsed.hagc.size, 4);
        let hagc_off = parsed.hagc.offset.unwrap();
        assert_eq!(&icc[hagc_off..hagc_off + 4], &[0xDE, 0xAD, 0xBE, 0xEF]);

        let wtpt = get_wtpt(&icc, parsed.tag_count).expect("wtpt");
        assert!((wtpt[0] - 0.95047).abs() < 1e-4);
        let chad_m = get_chad(&icc, parsed.tag_count).expect("chad");
        assert!((chad_m.vals[0][0] - 1.0).abs() < 1e-5);
        assert_eq!(
            get_input_channel_count(parsed.data_color_space, parsed.has_a2b, 0, parsed.has_trc, false),
            3
        );
        assert_eq!(get_tag_by_index(&icc, parsed.tag_count, 0).unwrap().signature, SIG_RXYZ);

        let prof = ProfileRef::from_parsed(&parsed, &icc);
        assert!(approximately_equal_profiles(&prof, &ProfileRef::srgb()));
        assert!(trcs_are_approximate_inverse(
            prof.has_trc,
            &prof.trc,
            &SRGB_INVERSE_TRANSFER_FUNCTION
        ));
    }

    #[test]
    fn parse_grayscale_icc() {
        let tags = vec![(SIG_KTRC, make_curv_gamma_tag(0x0233))]; // ~2.2
        let icc = build_icc(SIG_GRAY, SIG_XYZ, &tags, 0);
        let (parsed, ok) = parse(&icc);
        assert!(ok);
        assert!(parsed.has_trc);
        assert!(parsed.has_to_xyzd50);
        assert_eq!(
            get_input_channel_count(parsed.data_color_space, false, 0, parsed.has_trc, true),
            1
        );
    }

    #[test]
    fn parse_mft1_mft2_and_mab_mba_cluts() {
        // Identity 2x2x2 mft1 A2B0 tag (XYZ PCS)
        let mut mft1 = Vec::new();
        push_u32_be(&mut mft1, SIG_MFT1);
        push_u32_be(&mut mft1, 0);
        mft1.push(3); // in
        mft1.push(3); // out
        mft1.push(2); // grid points
        mft1.push(0);
        // 3x3 identity matrix (36 bytes)
        for r in 0..3 {
            for c in 0..3 {
                push_fixed_be(&mut mft1, if r == c { 1.0 } else { 0.0 });
            }
        }
        // 3 input tables of 256 bytes
        for _ in 0..3 {
            for i in 0..=255u8 {
                mft1.push(i);
            }
        }
        // 2x2x2x3 grid (identity mapping (r,g,b) -> (r,g,b))
        for r in 0..2u8 {
            for g in 0..2u8 {
                for b in 0..2u8 {
                    mft1.push(r * 255);
                    mft1.push(g * 255);
                    mft1.push(b * 255);
                }
            }
        }
        // 3 output tables of 256 bytes
        for _ in 0..3 {
            for i in 0..=255u8 {
                mft1.push(i);
            }
        }

        let icc = build_icc(
            SIG_RGB,
            SIG_XYZ,
            &[(SIG_A2B0, mft1.clone()), (SIG_B2A0, mft1)],
            0,
        );
        let (parsed, ok) = parse(&icc);
        assert!(ok);
        assert!(parsed.has_a2b);
        assert!(parsed.has_b2a);
        let prof = ProfileRef::from_parsed(&parsed, &icc);

        // Transform through mft1 A2B -> XYZD50 -> mft1 B2A
        let src = [64u8, 128, 192, 255];
        let mut mid = [0u8; 4];
        let mut dst = [0u8; 4];
        assert!(transform(
            PixelBuffers::Separate { src: &src, dst: &mut mid },
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &prof,
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            false,
            1,
        ));
        assert_eq!(mid, src);
        assert!(transform(
            PixelBuffers::Separate { src: &mid, dst: &mut dst },
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &prof,
            false,
            1,
        ));
        assert_eq!(dst, src);

        // Build mAB tag with Lab PCS and slack check
        let identity_curv = {
            let mut v = Vec::new();
            push_u32_be(&mut v, SIG_CURV);
            push_u32_be(&mut v, 0);
            push_u32_be(&mut v, 0);
            v
        };
        let mut mab = Vec::new();
        push_u32_be(&mut mab, SIG_MAB);
        push_u32_be(&mut mab, 0);
        mab.push(3); // in
        mab.push(3); // out
        mab.extend_from_slice(&[0, 0]);
        let b_off: u32 = 32;
        let a_off: u32 = b_off + 36;
        let clut_off: u32 = a_off + 36;
        push_u32_be(&mut mab, b_off);
        push_u32_be(&mut mab, 0); // no matrix
        push_u32_be(&mut mab, 0); // no m curves
        push_u32_be(&mut mab, clut_off);
        push_u32_be(&mut mab, a_off);
        for _ in 0..3 {
            mab.extend_from_slice(&identity_curv);
        }
        for _ in 0..3 {
            mab.extend_from_slice(&identity_curv);
        }
        // CLUT: 2x2x2, 8-bit
        let mut gp = [0u8; 16];
        gp[0] = 2;
        gp[1] = 2;
        gp[2] = 2;
        mab.extend_from_slice(&gp);
        mab.push(1); // byte_width = 1
        mab.extend_from_slice(&[0, 0, 0]);
        for _ in 0..8 {
            // Lab white = (L=100 -> 255, a=0 -> 128, b=0 -> 128)
            mab.extend_from_slice(&[255, 128, 128]);
        }

        // Without slack, mAB CLUT at end of buffer must fail slack check (matches skcms.cc!)
        let icc_no_slack = build_icc(SIG_RGB, SIG_LAB, &[(SIG_A2B0, mab.clone())], 0);
        let (_, ok_no_slack) = parse(&icc_no_slack);
        assert!(!ok_no_slack);

        // With 2 bytes slack, parses cleanly and maps to D50 white
        let icc_slack = build_icc(SIG_RGB, SIG_LAB, &[(SIG_A2B0, mab)], 2);
        let (parsed_lab, ok_lab) = parse(&icc_slack);
        assert!(ok_lab);
        let prof_lab = ProfileRef::from_parsed(&parsed_lab, &icc_slack);
        let mut out_f = [0u8; 12];
        assert!(transform(
            PixelBuffers::Separate {
                src: &[100, 100, 100],
                dst: &mut out_f
            },
            PixelFormat::Rgb888,
            AlphaFormat::Opaque,
            &prof_lab,
            PixelFormat::RgbFff,
            AlphaFormat::Opaque,
            &ProfileRef::xyzd50(),
            false,
            1,
        ));
        let x = f32::from_ne_bytes(out_f[0..4].try_into().unwrap());
        let y = f32::from_ne_bytes(out_f[4..8].try_into().unwrap());
        let z = f32::from_ne_bytes(out_f[8..12].try_into().unwrap());
        assert!((x - 0.9642).abs() < 1e-2);
        assert!((y - 1.0).abs() < 1e-2);
        assert!((z - 0.8249).abs() < 1e-2);

        // Also test mft2 + mBA + CMYK 4-channel parsing
        let mut mft2 = Vec::new();
        push_u32_be(&mut mft2, SIG_MFT2);
        push_u32_be(&mut mft2, 0);
        mft2.push(4); // CMYK in
        mft2.push(3); // XYZ out
        mft2.push(2); // 2x2x2x2 grid
        mft2.push(0);
        for _ in 0..9 {
            push_fixed_be(&mut mft2, 0.0);
        }
        push_u16_be(&mut mft2, 2); // input table entries
        push_u16_be(&mut mft2, 2); // output table entries
        for _ in 0..4 {
            push_u16_be(&mut mft2, 0);
            push_u16_be(&mut mft2, 65535);
        }
        for _ in 0..(16 * 3) {
            push_u16_be(&mut mft2, 32768);
        }
        for _ in 0..3 {
            push_u16_be(&mut mft2, 0);
            push_u16_be(&mut mft2, 65535);
        }
        let cmyk_icc = build_icc(SIG_CMYK, SIG_XYZ, &[(SIG_A2B0, mft2)], 4);
        let (parsed_cmyk, ok_cmyk) = parse(&cmyk_icc);
        assert!(ok_cmyk);
        assert_eq!(parsed_cmyk.a2b.input_channels, 4);
        assert_eq!(
            get_input_channel_count(SIG_CMYK, true, 4, false, false),
            4
        );

        // mBA test (3->3 identity, no CLUT, just B curves)
        let mut mba = Vec::new();
        push_u32_be(&mut mba, SIG_MBA);
        push_u32_be(&mut mba, 0);
        mba.push(3);
        mba.push(3);
        mba.extend_from_slice(&[0, 0]);
        push_u32_be(&mut mba, 32); // b_curve_offset
        push_u32_be(&mut mba, 0);
        push_u32_be(&mut mba, 0);
        push_u32_be(&mut mba, 0);
        push_u32_be(&mut mba, 0);
        for _ in 0..3 {
            mba.extend_from_slice(&identity_curv);
        }
        let mba_icc = build_icc(
            SIG_RGB,
            SIG_XYZ,
            &[
                (SIG_RXYZ, make_xyz_tag(1.0, 0.0, 0.0)),
                (SIG_GXYZ, make_xyz_tag(0.0, 1.0, 0.0)),
                (SIG_BXYZ, make_xyz_tag(0.0, 0.0, 1.0)),
                (SIG_RTRC, identity_curv.clone()),
                (SIG_GTRC, identity_curv.clone()),
                (SIG_BTRC, identity_curv),
                (SIG_B2A0, mba),
            ],
            0,
        );
        let (parsed_mba, ok_mba) = parse(&mba_icc);
        assert!(ok_mba && parsed_mba.has_b2a);
    }

    #[test]
    fn make_usable_as_destination_rewrites_table_trcs() {
        let mut tbl = Vec::new();
        for i in 0..256 {
            let x = i as f32 / 255.0;
            let y = SRGB_TRANSFER_FUNCTION.eval(x);
            tbl.push((y * 65535.0 + 0.5).clamp(0.0, 65535.0) as u16);
        }
        let tag = make_curv_table_tag(&tbl);
        let icc = build_icc(
            SIG_RGB,
            SIG_XYZ,
            &[
                (SIG_RXYZ, make_xyz_tag(0.436065674, 0.222488403, 0.013916016)),
                (SIG_GXYZ, make_xyz_tag(0.385147095, 0.716873169, 0.097076416)),
                (SIG_BXYZ, make_xyz_tag(0.143066406, 0.060607910, 0.714096069)),
                (SIG_RTRC, tag.clone()),
                (SIG_GTRC, tag.clone()),
                (SIG_BTRC, tag),
            ],
            0,
        );
        let (parsed, ok) = parse(&icc);
        assert!(ok);
        let prof = ProfileRef::from_parsed(&parsed, &icc);

        let res = make_usable_as_destination(
            prof.has_b2a,
            prof.has_trc,
            prof.has_to_xyzd50,
            &prof.to_xyzd50,
            &prof.trc,
        )
        .expect("should become usable");
        assert!(matches!(res, DestinationUsability::ParametricTfs(_)));

        let single = make_usable_as_destination_with_single_curve(
            prof.has_trc,
            prof.has_to_xyzd50,
            &prof.to_xyzd50,
            &prof.trc,
        )
        .expect("single curve");
        assert!(single.is_srgbish());
        assert!(single.invert().is_some());
    }

    // ------------------------------------------------------------------------
    // Pixel Format & Color Space Transform Tests
    // ------------------------------------------------------------------------

    #[test]
    fn transform_all_pixel_formats_and_alpha_modes() {
        let srgb = ProfileRef::srgb();
        let src_rgba = [200u8, 120, 40, 255, 10, 250, 128, 255];

        // Test every color-capable format round-tripping through RGBA_8888
        let formats = [
            PixelFormat::Rgb888,
            PixelFormat::Bgr888,
            PixelFormat::Rgba8888,
            PixelFormat::Bgra8888,
            PixelFormat::Rgba8888Srgb,
            PixelFormat::Bgra8888Srgb,
            PixelFormat::Rgba1010102,
            PixelFormat::Bgra1010102,
            PixelFormat::Rgb161616Le,
            PixelFormat::Bgr161616Le,
            PixelFormat::Rgba16161616Le,
            PixelFormat::Bgra16161616Le,
            PixelFormat::Rgb161616Be,
            PixelFormat::Bgr161616Be,
            PixelFormat::Rgba16161616Be,
            PixelFormat::Bgra16161616Be,
            PixelFormat::RgbHhhNorm,
            PixelFormat::BgrHhhNorm,
            PixelFormat::RgbaHhhhNorm,
            PixelFormat::BgraHhhhNorm,
            PixelFormat::RgbHhh,
            PixelFormat::BgrHhh,
            PixelFormat::RgbaHhhh,
            PixelFormat::BgraHhhh,
            PixelFormat::RgbFff,
            PixelFormat::BgrFff,
            PixelFormat::RgbaFfff,
            PixelFormat::BgraFfff,
            PixelFormat::Rgb101010xXr,
            PixelFormat::Bgr101010xXr,
            PixelFormat::Rgba10101010Xr,
            PixelFormat::Bgra10101010Xr,
        ];

        for fmt in formats {
            let mut mid = vec![0u8; 2 * fmt.bytes_per_pixel()];
            let mut back = [0u8; 8];
            assert!(transform(
                PixelBuffers::Separate { src: &src_rgba, dst: &mut mid },
                PixelFormat::Rgba8888,
                AlphaFormat::Opaque,
                &srgb,
                fmt,
                AlphaFormat::Opaque,
                &srgb,
                true,
                2,
            ));
            assert!(transform(
                PixelBuffers::Separate { src: &mid, dst: &mut back },
                fmt,
                AlphaFormat::Opaque,
                &srgb,
                PixelFormat::Rgba8888,
                AlphaFormat::Opaque,
                &srgb,
                true,
                2,
            ));
            for i in 0..8 {
                let diff = (src_rgba[i] as i32 - back[i] as i32).abs();
                assert!(
                    diff <= 1,
                    "format {fmt:?} byte {i}: {} vs {}",
                    src_rgba[i],
                    back[i]
                );
            }
        }

        // Premul / Unpremul / Opaque including a == 0
        let unpremul = [200u8, 100, 50, 128, 255, 255, 255, 0];
        let mut premul = [0u8; 8];
        assert!(transform(
            PixelBuffers::Separate { src: &unpremul, dst: &mut premul },
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &srgb,
            PixelFormat::Rgba8888,
            AlphaFormat::PremulAsEncoded,
            &srgb,
            true,
            2,
        ));
        assert_eq!(premul[0], 100);
        assert_eq!(premul[1], 50);
        assert_eq!(premul[2], 25);
        assert_eq!(premul[3], 128);
        assert_eq!(&premul[4..8], &[0, 0, 0, 0]);

        // Unpremul with a == 0 produces 0 (not NaN/Inf)
        let mut back_unpremul = [0u8; 8];
        assert!(transform(
            PixelBuffers::Separate { src: &premul, dst: &mut back_unpremul },
            PixelFormat::Rgba8888,
            AlphaFormat::PremulAsEncoded,
            &srgb,
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &srgb,
            true,
            2,
        ));
        assert!((back_unpremul[0] as i32 - 200).abs() <= 1);
        assert_eq!(&back_unpremul[4..8], &[0, 0, 0, 0]);

        // 565, 4444, A8, G8, GA88
        let mut g8 = [0u8; 2];
        assert!(transform(
            PixelBuffers::Separate { src: &src_rgba, dst: &mut g8 },
            PixelFormat::Rgba8888,
            AlphaFormat::Opaque,
            &srgb,
            PixelFormat::G8,
            AlphaFormat::Opaque,
            &srgb,
            true,
            2,
        ));
        assert!(g8[0] > 100 && g8[0] < 180);

        let mut px565 = [0u8; 4];
        assert!(transform(
            PixelBuffers::Separate { src: &src_rgba, dst: &mut px565 },
            PixelFormat::Rgba8888,
            AlphaFormat::Opaque,
            &srgb,
            PixelFormat::Rgb565,
            AlphaFormat::Opaque,
            &srgb,
            true,
            2,
        ));
        assert_ne!(px565, [0u8; 4]);

        let mut px4444 = [0u8; 4];
        assert!(transform(
            PixelBuffers::Separate { src: &src_rgba, dst: &mut px4444 },
            PixelFormat::Rgba8888,
            AlphaFormat::Opaque,
            &srgb,
            PixelFormat::Abgr4444,
            AlphaFormat::Opaque,
            &srgb,
            true,
            2,
        ));
        assert_ne!(px4444, [0u8; 4]);

        // In-place RGBA <-> BGRA swap
        let mut inplace = [10u8, 20, 30, 40];
        assert!(transform(
            PixelBuffers::InPlace(&mut inplace),
            PixelFormat::Rgba8888,
            AlphaFormat::Unpremul,
            &srgb,
            PixelFormat::Bgra8888,
            AlphaFormat::Unpremul,
            &srgb,
            true,
            1,
        ));
        assert_eq!(inplace, [30, 20, 10, 40]);
    }

    #[test]
    fn transform_display_p3_rec2020_cicp_pq_and_hlg() {
        let srgb = ProfileRef::srgb();

        // Display-P3 profile
        let p3_m = primaries_to_xyzd50(0.680, 0.320, 0.265, 0.690, 0.150, 0.060, 0.3127, 0.3290)
            .unwrap();
        let mut p3 = srgb;
        p3.to_xyzd50 = p3_m;

        // Pure sRGB red -> Display-P3 -> sRGB roundtrip in F32
        let red_f32: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
        let mut src_bytes = [0u8; 16];
        for i in 0..4 {
            src_bytes[i * 4..(i + 1) * 4].copy_from_slice(&red_f32[i].to_ne_bytes());
        }
        let mut p3_bytes = [0u8; 16];
        let mut back_bytes = [0u8; 16];
        assert!(transform(
            PixelBuffers::Separate { src: &src_bytes, dst: &mut p3_bytes },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &srgb,
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &p3,
            false,
            1,
        ));
        let p3_r = f32::from_ne_bytes(p3_bytes[0..4].try_into().unwrap());
        let p3_g = f32::from_ne_bytes(p3_bytes[4..8].try_into().unwrap());
        // sRGB red is less saturated in P3: R < 1, G > 0
        assert!(p3_r > 0.85 && p3_r < 0.96, "p3_r={p3_r}");
        assert!(p3_g > 0.15 && p3_g < 0.30, "p3_g={p3_g}");

        assert!(transform(
            PixelBuffers::Separate { src: &p3_bytes, dst: &mut back_bytes },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &p3,
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &srgb,
            false,
            1,
        ));
        let br = f32::from_ne_bytes(back_bytes[0..4].try_into().unwrap());
        let bg = f32::from_ne_bytes(back_bytes[4..8].try_into().unwrap());
        assert!((br - 1.0).abs() < 1e-3);
        assert!(bg.abs() < 1e-3);

        // CICP PQ <-> Linear XYZD50 roundtrip
        let rec2020_m =
            primaries_to_xyzd50(0.708, 0.292, 0.170, 0.797, 0.131, 0.046, 0.3127, 0.3290).unwrap();
        let mut pq_prof = ProfileRef::xyzd50();
        pq_prof.to_xyzd50 = rec2020_m;
        pq_prof.has_cicp = true;
        pq_prof.cicp = CICP {
            color_primaries: 9,
            transfer_characteristics: 16, // PQ
            matrix_coefficients: 0,
            video_full_range_flag: 1,
        };

        let pq_in: [f32; 4] = [0.58, 0.58, 0.58, 1.0]; // ~203 nits -> ~1.0 linear
        let mut pq_src = [0u8; 16];
        for i in 0..4 {
            pq_src[i * 4..(i + 1) * 4].copy_from_slice(&pq_in[i].to_ne_bytes());
        }
        let mut lin_out = [0u8; 16];
        let mut pq_back = [0u8; 16];
        assert!(transform(
            PixelBuffers::Separate { src: &pq_src, dst: &mut lin_out },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &pq_prof,
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            false,
            1,
        ));
        let lin_y = f32::from_ne_bytes(lin_out[4..8].try_into().unwrap());
        assert!((lin_y - 1.0).abs() < 0.05, "203-nit PQ Y should be ~1.0, got {lin_y}");
        assert!(transform(
            PixelBuffers::Separate { src: &lin_out, dst: &mut pq_back },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &pq_prof,
            false,
            1,
        ));
        let pq_r_back = f32::from_ne_bytes(pq_back[0..4].try_into().unwrap());
        assert!((pq_r_back - 0.58).abs() < 2e-3, "PQ roundtrip: {pq_r_back}");

        // CICP HLG <-> Linear XYZD50 roundtrip (exercises HLG OOTF & inverse OOTF!)
        let mut hlg_prof = pq_prof;
        hlg_prof.cicp.transfer_characteristics = 18; // HLG
        let hlg_in: [f32; 4] = [0.75, 0.5, 0.25, 1.0];
        let mut hlg_src = [0u8; 16];
        for i in 0..4 {
            hlg_src[i * 4..(i + 1) * 4].copy_from_slice(&hlg_in[i].to_ne_bytes());
        }
        let mut hlg_lin = [0u8; 16];
        let mut hlg_back = [0u8; 16];
        assert!(transform(
            PixelBuffers::Separate { src: &hlg_src, dst: &mut hlg_lin },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &hlg_prof,
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            false,
            1,
        ));
        assert!(transform(
            PixelBuffers::Separate { src: &hlg_lin, dst: &mut hlg_back },
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &ProfileRef::xyzd50(),
            PixelFormat::RgbaFfff,
            AlphaFormat::Unpremul,
            &hlg_prof,
            false,
            1,
        ));
        for i in 0..3 {
            let v = f32::from_ne_bytes(hlg_back[i * 4..(i + 1) * 4].try_into().unwrap());
            assert!((v - hlg_in[i]).abs() < 3e-3, "HLG roundtrip ch {i}: {v} vs {}", hlg_in[i]);
        }

        // DisableRuntimeCPUDetection
        disable_runtime_cpu_detection();
        assert!(!runtime_cpu_detection_enabled());
    }
}
