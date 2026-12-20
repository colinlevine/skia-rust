//! Comprehensive pure-Rust unit tests for `skia-rs-raster-opts-lowp`.
//!
//! Verifies all 110 `SK_RASTER_PIPELINE_OPS_LOWP` operations, every blend mode,
//! every pixel format conversion, bilinear sampling, gradients, matrices, tiling,
//! debug visualizers, scratch registers, and tail-pixel handling against exact
//! reference math from `src/opts/SkRasterPipeline_opts.h` (`namespace lowp`).

use crate::blend::*;
use crate::math::*;
use crate::memory::{SafeGradient, SliceMemory};
use crate::ops::*;
use crate::pipeline::{run_chunk, run_pipeline, LowpRegs};

fn pack_8888(r: u8, g: u8, b: u8, a: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
}

fn unpack_8888(px: u32) -> (u8, u8, u8, u8) {
    (
        (px & 0xFF) as u8,
        ((px >> 8) & 0xFF) as u8,
        ((px >> 16) & 0xFF) as u8,
        (px >> 24) as u8,
    )
}

#[test]
fn test_op_ordinals_and_coverage() {
    assert_eq!(NUM_LOWP_OPS, 110);
    assert_eq!(JUST_RETURN_TAG, 111);
    assert_eq!(LowpOp::MoveSrcDst as u32, 0);
    assert_eq!(LowpOp::SeedShader as u32, 17);
    assert_eq!(LowpOp::BilerpClamp8888 as u32, 45);
    assert_eq!(LowpOp::BilerpClamp8888UniformY as u32, 46);
    assert_eq!(LowpOp::DstATop as u32, 60);
    assert_eq!(LowpOp::SrcOverRgba8888 as u32, 80);
    assert_eq!(LowpOp::Swizzle as u32, 99);
    assert_eq!(LowpOp::DebugA255 as u32, 109);

    for idx in 0..NUM_LOWP_OPS as u32 {
        assert!(has_lowp_op(idx), "missing op {idx}");
        let op = LowpOp::from_u32(idx).expect("valid LowpOp");
        assert_eq!(op as u32, idx);
    }
    assert!(!has_lowp_op(NUM_LOWP_OPS as u32));
    assert_eq!(LowpOp::from_u32(NUM_LOWP_OPS as u32), None);
}

#[test]
fn test_div255_and_accurate() {
    // div255_accurate must be exact for ALL v in 0..=255*255.
    for v in 0u32..=65025u32 {
        let exact = ((v + 127) / 255) as u16;
        assert_eq!(
            div255_accurate(v as u16),
            exact,
            "div255_accurate failed at {v}"
        );
        let approx = div255(v as u16);
        let diff = (approx as i32 - exact as i32).abs();
        assert!(diff <= 1, "div255 differed by {diff} at {v}");
    }
    // Check endpoints for div255
    assert_eq!(div255(0), 0);
    assert_eq!(div255(255 * 255), 255);
}

#[test]
fn test_scaled_mult_and_join_split() {
    // Exhaustive spot check on Q15 scaled_mult: (a*b + 16384) >> 15
    for a in [-32768i16, -32640, -16384, -1, 0, 1, 16384, 32640, 32767] {
        for b in [-32640i16, -16384, -1, 0, 1, 16384, 32640, 32767] {
            let expected = (((a as i32) * (b as i32) + (1 << 14)) >> 15) as i16;
            assert_eq!(scaled_mult(a, b), expected);
        }
    }

    // join_f32 / split_f32 round-trip must be bit-identical for all 16 lanes.
    let vals: [f32; LOWP_N] = [
        -123.456, -0.0, 0.0, 0.5, 1.0, 2.5, 42.25, 1024.75, 1e-6, 1e6, -999.125, 3.14159, 2.71828,
        65536.0, -0.0001, 255.5,
    ];
    let mut lo = [0u16; LOWP_N];
    let mut hi = [0u16; LOWP_N];
    split_f32(&vals, &mut lo, &mut hi);
    let back = join_f32(&lo, &hi);
    for i in 0..LOWP_N {
        assert_eq!(vals[i].to_bits(), back[i].to_bits());
    }
}

#[test]
fn test_pixel_format_conversions_565_4444_88_8888() {
    // 565: store_565 exact rounding matches (x * (31/255.0) + 0.5) and (x * (63/255.0) + 0.5)
    for v in 0u16..=255 {
        let mut out = [0u16; LOWP_N];
        to_565(&[v; LOWP_N], &[v; LOWP_N], &[v; LOWP_N], &mut out);
        let r5 = (out[0] >> 11) & 31;
        let g6 = (out[0] >> 5) & 63;
        let b5 = out[0] & 31;
        assert_eq!(r5, (v * 9 + 36) / 74);
        assert_eq!(g6, (v * 21 + 42) / 85);
        assert_eq!(b5, (v * 9 + 36) / 74);
        assert_eq!(r5, ((v as f32) * (31.0 / 255.0) + 0.5) as u16);
        assert_eq!(g6, ((v as f32) * (63.0 / 255.0) + 0.5) as u16);
    }

    // 565 unpack bit replication
    let mut raw565 = [0u16; LOWP_N];
    raw565[0] = (31 << 11) | (63 << 5) | 31;
    raw565[1] = 0;
    raw565[2] = (16 << 11) | (32 << 5) | 16;
    let (mut r, mut g, mut b) = ([0u16; LOWP_N], [0u16; LOWP_N], [0u16; LOWP_N]);
    from_565(&raw565, &mut r, &mut g, &mut b);
    assert_eq!((r[0], g[0], b[0]), (255, 255, 255));
    assert_eq!((r[1], g[1], b[1]), (0, 0, 0));
    assert_eq!((r[2], g[2], b[2]), (132, 130, 132));

    // 4444 round-trip for all 16 nibble values
    for n in 0u16..=15 {
        let packed = (n << 12) | (n << 8) | (n << 4) | n;
        let (mut r4, mut g4, mut b4, mut a4) = ([0; LOWP_N], [0; LOWP_N], [0; LOWP_N], [0; LOWP_N]);
        from_4444(&[packed; LOWP_N], &mut r4, &mut g4, &mut b4, &mut a4);
        assert_eq!(r4[0], (n << 4) | n);
        let mut repacked = [0u16; LOWP_N];
        to_4444(&r4, &g4, &b4, &a4, &mut repacked);
        assert_eq!(repacked[0], packed);
    }

    // RG88 round-trip
    let mut raw88 = [0u16; LOWP_N];
    raw88[0] = 0xAB12;
    let (mut rr, mut gg) = ([0u16; LOWP_N], [0u16; LOWP_N]);
    from_88(&raw88, &mut rr, &mut gg);
    assert_eq!((rr[0], gg[0]), (0x12, 0xAB));
    let mut back88 = [0u16; LOWP_N];
    to_88(&rr, &gg, &mut back88);
    assert_eq!(back88[0], 0xAB12);

    // 8888 clamping above 255
    let mut out32 = [0u32; LOWP_N];
    to_8888(
        &[300; LOWP_N],
        &[128; LOWP_N],
        &[0; LOWP_N],
        &[500; LOWP_N],
        &mut out32,
    );
    assert_eq!(out32[0], pack_8888(255, 128, 0, 255));
}

#[test]
fn test_register_manipulation_and_color_stages() {
    let mut mem = SliceMemory::new();
    let mut regs = LowpRegs::default();

    // UniformColor + UniformColorDst + SwapSrcDst + MoveSrcDst + MoveDstSrc
    run_chunk(
        0,
        0,
        16,
        &[
            LowpStage::UniformColor([10, 20, 30, 40]),
            LowpStage::UniformColorDst([100, 110, 120, 130]),
            LowpStage::SwapSrcDst,
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(
        (regs.r[0], regs.g[0], regs.b[0], regs.a[0]),
        (100, 110, 120, 130)
    );
    assert_eq!(
        (regs.dr[0], regs.dg[0], regs.db[0], regs.da[0]),
        (10, 20, 30, 40)
    );

    run_chunk(0, 0, 16, &[LowpStage::MoveSrcDst], &mut mem, &mut regs);
    assert_eq!(
        (regs.dr[0], regs.dg[0], regs.db[0], regs.da[0]),
        (100, 110, 120, 130)
    );

    run_chunk(
        0,
        0,
        16,
        &[LowpStage::BlackColor, LowpStage::SwapRb],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 0, 0, 255));

    run_chunk(
        0,
        0,
        16,
        &[LowpStage::WhiteColor, LowpStage::MoveDstSrc],
        &mut mem,
        &mut regs,
    );
    assert_eq!(
        (regs.r[0], regs.g[0], regs.b[0], regs.a[0]),
        (100, 110, 120, 130)
    );

    // SwapRb, SwapRbDst, ForceOpaque, ForceOpaqueDst, SetRgb
    run_chunk(
        0,
        0,
        16,
        &[
            LowpStage::SwapRb,
            LowpStage::SwapRbDst,
            LowpStage::ForceOpaque,
            LowpStage::ForceOpaqueDst,
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(
        (regs.r[0], regs.g[0], regs.b[0], regs.a[0]),
        (120, 110, 100, 255)
    );
    assert_eq!(
        (regs.dr[0], regs.dg[0], regs.db[0], regs.da[0]),
        (120, 110, 100, 255)
    );

    run_chunk(
        0,
        0,
        16,
        &[LowpStage::SetRgb([1.0, 0.5, 0.0])],
        &mut mem,
        &mut regs,
    );
    assert_eq!(
        (regs.r[0], regs.g[0], regs.b[0], regs.a[0]),
        (255, 128, 0, 255)
    );

    // Clamp01, ClampA01, ClampGamut
    regs.r = [300; LOWP_N];
    regs.g = [200; LOWP_N];
    regs.b = [50; LOWP_N];
    regs.a = [400; LOWP_N];
    run_chunk(0, 0, 16, &[LowpStage::ClampA01], &mut mem, &mut regs);
    assert_eq!((regs.r[0], regs.a[0]), (300, 255));
    run_chunk(0, 0, 16, &[LowpStage::Clamp01], &mut mem, &mut regs);
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (255, 200, 50, 255));

    regs.r = [220; LOWP_N];
    regs.g = [150; LOWP_N];
    regs.b = [50; LOWP_N];
    regs.a = [100; LOWP_N];
    run_chunk(0, 0, 16, &[LowpStage::ClampGamut], &mut mem, &mut regs);
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (100, 100, 50, 100));

    // Premul & PremulDst
    regs.r = [200; LOWP_N];
    regs.g = [100; LOWP_N];
    regs.b = [50; LOWP_N];
    regs.a = [128; LOWP_N];
    regs.dr = [255; LOWP_N];
    regs.dg = [128; LOWP_N];
    regs.db = [64; LOWP_N];
    regs.da = [128; LOWP_N];
    run_chunk(
        0,
        0,
        16,
        &[LowpStage::Premul, LowpStage::PremulDst],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], div255_accurate(200 * 128));
    assert_eq!(regs.g[0], div255_accurate(100 * 128));
    assert_eq!(regs.b[0], div255_accurate(50 * 128));
    assert_eq!(regs.a[0], 128);
    assert_eq!(regs.dr[0], div255_accurate(255 * 128));
    assert_eq!(regs.dg[0], div255_accurate(128 * 128));
    assert_eq!(regs.db[0], div255_accurate(64 * 128));
    assert_eq!(regs.da[0], 128);
}

#[test]
fn test_all_20_blend_modes_exhaustive_grid() {
    let sample_vals: [u16; 6] = [0, 1, 64, 128, 200, 255];
    let mut mem = SliceMemory::new();

    for &sa in &sample_vals {
        for &da in &sample_vals {
            for &s in &sample_vals {
                if s > sa {
                    continue;
                }
                for &d in &sample_vals {
                    if d > da {
                        continue;
                    }
                    let cases: &[(LowpStage, u16, u16)] = &[
                        (LowpStage::Clear, clear_channel(s, d, sa, da), clear_channel(sa, da, sa, da)),
                        (LowpStage::SrcATop, srcatop_channel(s, d, sa, da), srcatop_channel(sa, da, sa, da)),
                        (LowpStage::DstATop, dstatop_channel(s, d, sa, da), dstatop_channel(sa, da, sa, da)),
                        (LowpStage::SrcIn, srcin_channel(s, d, sa, da), srcin_channel(sa, da, sa, da)),
                        (LowpStage::DstIn, dstin_channel(s, d, sa, da), dstin_channel(sa, da, sa, da)),
                        (LowpStage::SrcOut, srcout_channel(s, d, sa, da), srcout_channel(sa, da, sa, da)),
                        (LowpStage::DstOut, dstout_channel(s, d, sa, da), dstout_channel(sa, da, sa, da)),
                        (LowpStage::SrcOver, srcover_channel(s, d, sa, da), srcover_channel(sa, da, sa, da)),
                        (LowpStage::DstOver, dstover_channel(s, d, sa, da), dstover_channel(sa, da, sa, da)),
                        (LowpStage::Modulate, modulate_channel(s, d, sa, da), modulate_channel(sa, da, sa, da)),
                        (LowpStage::Multiply, multiply_channel(s, d, sa, da), multiply_channel(sa, da, sa, da)),
                        (LowpStage::Plus, plus_channel(s, d, sa, da), plus_channel(sa, da, sa, da)),
                        (LowpStage::Screen, screen_channel(s, d, sa, da), screen_channel(sa, da, sa, da)),
                        (LowpStage::Xor, xor_channel(s, d, sa, da), xor_channel(sa, da, sa, da)),
                        (
                            LowpStage::Darken,
                            darken_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                        (
                            LowpStage::Lighten,
                            lighten_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                        (
                            LowpStage::Difference,
                            difference_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                        (
                            LowpStage::Exclusion,
                            exclusion_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                        (
                            LowpStage::HardLight,
                            hardlight_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                        (
                            LowpStage::Overlay,
                            overlay_channel(s, d, sa, da),
                            sa + div255(da * inv(sa)),
                        ),
                    ];
                    for &(stage, exp_c, exp_a) in cases {
                        let mut regs = LowpRegs {
                            r: [s; LOWP_N],
                            g: [s; LOWP_N],
                            b: [s; LOWP_N],
                            a: [sa; LOWP_N],
                            dr: [d; LOWP_N],
                            dg: [d; LOWP_N],
                            db: [d; LOWP_N],
                            da: [da; LOWP_N],
                        };
                        run_chunk(0, 0, LOWP_N, &[stage], &mut mem, &mut regs);
                        assert_eq!(regs.r[0], exp_c, "{stage:?} c mismatch for s={s},sa={sa},d={d},da={da}");
                        assert_eq!(regs.a[0], exp_a, "{stage:?} a mismatch for s={s},sa={sa},d={d},da={da}");
                        assert!(regs.r[0] <= 255 && regs.a[0] <= 255);
                    }
                }
            }
        }
    }
}

#[test]
fn test_all_memory_load_store_and_tail_widths() {
    // Test every width from 0 to 35 (covering empty, tails 1..15, exact 16, 17..31, 32, 33..35)
    for width in 0usize..=35 {
        let height = 3usize;
        let stride = width + 5; // test non-tight stride!
        let mut src_data = vec![0u32; stride * height];
        let mut dst_data = vec![0xDEAD_BEEFu32; stride * height];

        for y in 0..height {
            for x in 0..width {
                src_data[y * stride + x] =
                    pack_8888((x * 7) as u8, (y * 50) as u8, ((x + y) * 3) as u8, 180);
                dst_data[y * stride + x] = pack_8888(40, 80, 120, 200);
            }
        }

        let mut mem = SliceMemory::new();
        let src_id = mem.add_u32(src_data.clone(), stride);
        let dst_id = mem.add_u32(dst_data.clone(), stride);

        run_pipeline(
            0,
            0,
            width,
            height,
            &[
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: dst_id },
            ],
            &mut mem,
        );

        let out = mem.buf_u32(dst_id);
        for y in 0..height {
            for x in 0..stride {
                let idx = y * stride + x;
                if x < width {
                    let (sr, sg, sb, sa) = unpack_8888(src_data[idx]);
                    let (dr, dg, db, da) = unpack_8888(dst_data[idx]);
                    let er = srcover_channel(sr as u16, dr as u16, sa as u16, da as u16) as u8;
                    let eg = srcover_channel(sg as u16, dg as u16, sa as u16, da as u16) as u8;
                    let eb = srcover_channel(sb as u16, db as u16, sa as u16, da as u16) as u8;
                    let ea = srcover_channel(sa as u16, da as u16, sa as u16, da as u16) as u8;
                    assert_eq!(out[idx], pack_8888(er, eg, eb, ea), "w={width} ({x},{y})");
                } else {
                    // Guard pixels outside [0, width) must NEVER be touched!
                    assert_eq!(out[idx], 0xDEAD_BEEF, "clobbered guard pixel w={width} ({x},{y})");
                }
            }
        }

        if width % LOWP_N != 0 && width > 0 {
            assert_eq!(mem.last_tail, Some(0xFF));
        }
    }
}

#[test]
fn test_srcover_rgba_8888_compound_stage() {
    let mut mem = SliceMemory::new();
    let dst_id = mem.add_u32(vec![pack_8888(100, 50, 200, 255); 19], 19);
    run_pipeline(
        0,
        0,
        19,
        1,
        &[
            LowpStage::UniformColor([50, 100, 20, 128]),
            LowpStage::SrcOverRgba8888 { mem_id: dst_id },
        ],
        &mut mem,
    );
    let ia = inv(128);
    let expected = pack_8888(
        (50 + div255(100 * ia)) as u8,
        (100 + div255(50 * ia)) as u8,
        (20 + div255(200 * ia)) as u8,
        (128 + div255(255 * ia)) as u8,
    );
    for &px in mem.buf_u32(dst_id) {
        assert_eq!(px, expected);
    }
}

#[test]
fn test_a8_r8_565_4444_rg88_and_luma_stages() {
    let mut mem = SliceMemory::new();
    let a8_src = mem.add_u8(vec![10, 50, 128, 255, 0], 5);
    let a8_dst = mem.add_u8(vec![20, 60, 100, 200, 50], 5);
    let r8_out = mem.add_u8(vec![0; 5], 5);
    let a8_out = mem.add_u8(vec![0; 5], 5);

    run_pipeline(
        0,
        0,
        5,
        1,
        &[
            LowpStage::LoadA8 { mem_id: a8_src },
            LowpStage::LoadA8Dst { mem_id: a8_dst },
            LowpStage::AlphaToGray,
            LowpStage::AlphaToGrayDst,
            LowpStage::StoreR8 { mem_id: r8_out },
            LowpStage::Bt709LuminanceOrLumaToAlpha,
            LowpStage::StoreA8 { mem_id: a8_out },
        ],
        &mut mem,
    );
    assert_eq!(mem.buf_u8(r8_out), &[10, 50, 128, 255, 0]);
    // For gray (v, v, v): (v*54 + v*183 + v*19) >> 8 = (v * 256) >> 8 = v!
    assert_eq!(mem.buf_u8(a8_out), &[10, 50, 128, 255, 0]);

    // AlphaToRed / AlphaToRedDst / Bt709LuminanceOrLumaToRgb
    let mut regs = LowpRegs {
        a: [77; LOWP_N],
        da: [88; LOWP_N],
        ..Default::default()
    };
    run_chunk(
        0,
        0,
        16,
        &[LowpStage::AlphaToRed, LowpStage::AlphaToRedDst],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.a[0], regs.dr[0], regs.da[0]), (77, 255, 88, 255));

    regs.r = [100; LOWP_N];
    regs.g = [200; LOWP_N];
    regs.b = [50; LOWP_N];
    run_chunk(
        0,
        0,
        16,
        &[LowpStage::Bt709LuminanceOrLumaToRgb],
        &mut mem,
        &mut regs,
    );
    let expected_luma = (100 * 54 + 200 * 183 + 50 * 19) >> 8;
    assert_eq!((regs.r[0], regs.g[0], regs.b[0]), (expected_luma, expected_luma, expected_luma));

    // 565, 4444, RG88 load/load_dst/store round-trips
    let buf565 = mem.add_u16(vec![0xF800, 0x07E0, 0x001F, 0xFFFF], 4);
    let out565 = mem.add_u16(vec![0; 4], 4);
    run_pipeline(
        0,
        0,
        4,
        1,
        &[
            LowpStage::Load565 { mem_id: buf565 },
            LowpStage::Load565Dst { mem_id: buf565 },
            LowpStage::Store565 { mem_id: out565 },
        ],
        &mut mem,
    );
    assert_eq!(mem.buf_u16(out565), &[0xF800, 0x07E0, 0x001F, 0xFFFF]);

    let buf4444 = mem.add_u16(vec![0xF00F, 0x0F0F, 0x00FF, 0xABCD], 4);
    let out4444 = mem.add_u16(vec![0; 4], 4);
    run_pipeline(
        0,
        0,
        4,
        1,
        &[
            LowpStage::Load4444 { mem_id: buf4444 },
            LowpStage::Load4444Dst { mem_id: buf4444 },
            LowpStage::Store4444 { mem_id: out4444 },
        ],
        &mut mem,
    );
    assert_eq!(mem.buf_u16(out4444), &[0xF00F, 0x0F0F, 0x00FF, 0xABCD]);

    let bufrg88 = mem.add_u16(vec![0x1234, 0x5678, 0xFF00, 0x00FF], 4);
    let outrg88 = mem.add_u16(vec![0; 4], 4);
    run_pipeline(
        0,
        0,
        4,
        1,
        &[
            LowpStage::LoadRg88 { mem_id: bufrg88 },
            LowpStage::LoadRg88Dst { mem_id: bufrg88 },
            LowpStage::StoreRg88 { mem_id: outrg88 },
        ],
        &mut mem,
    );
    assert_eq!(mem.buf_u16(outrg88), &[0x1234, 0x5678, 0xFF00, 0x00FF]);
}

#[test]
fn test_gather_all_formats_and_round_down_at_integer() {
    let mut mem = SliceMemory::new();
    let desc = GatherDesc {
        stride: 2,
        width: 2.0,
        height: 2.0,
        round_down_at_integer: false,
    };
    let g8888 = mem.add_gather_u32(
        desc,
        vec![
            pack_8888(10, 20, 30, 40),
            pack_8888(50, 60, 70, 80),
            pack_8888(90, 100, 110, 120),
            pack_8888(130, 140, 150, 160),
        ],
    );
    let ga8 = mem.add_gather_u8(desc, vec![11, 22, 33, 44]);
    let g565 = mem.add_gather_u16(desc, vec![0xF800, 0x07E0, 0x001F, 0xFFFF]);
    let g4444 = mem.add_gather_u16(desc, vec![0xF00F, 0x0F0F, 0x00FF, 0x1234]);
    let grg88 = mem.add_gather_u16(desc, vec![0x0102, 0x0304, 0x0506, 0x0708]);

    let out = mem.add_u32(vec![0; 4], 2);
    run_pipeline(
        0,
        0,
        2,
        2,
        &[
            LowpStage::SeedShader,
            LowpStage::Gather8888 { gather_id: g8888 },
            LowpStage::Store8888 { mem_id: out },
        ],
        &mut mem,
    );
    assert_eq!(
        mem.buf_u32(out),
        &[
            pack_8888(10, 20, 30, 40),
            pack_8888(50, 60, 70, 80),
            pack_8888(90, 100, 110, 120),
            pack_8888(130, 140, 150, 160),
        ]
    );

    // Test GatherA8, Gather565, Gather4444, GatherRg88 at (1.5, 0.5) -> texel (1, 0)
    let mut regs = LowpRegs::default();
    run_chunk(
        1,
        0,
        1,
        &[LowpStage::SeedShader, LowpStage::GatherA8 { gather_id: ga8 }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 0, 0, 22));

    run_chunk(
        1,
        0,
        1,
        &[LowpStage::SeedShader, LowpStage::Gather565 { gather_id: g565 }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 255, 0, 255));

    run_chunk(
        0,
        1,
        1,
        &[LowpStage::SeedShader, LowpStage::Gather4444 { gather_id: g4444 }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 0, 255, 255));

    run_chunk(
        1,
        1,
        1,
        &[LowpStage::SeedShader, LowpStage::GatherRg88 { gather_id: grg88 }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (8, 7, 0, 255));

    // roundDownAtInteger = true: exact x=1.0 selects pixel 0 instead of 1!
    let desc_rd = GatherDesc {
        stride: 2,
        width: 2.0,
        height: 1.0,
        round_down_at_integer: true,
    };
    let grd = mem.add_gather_u8(desc_rd, vec![100, 200]);
    let mut regs2 = LowpRegs::default();
    split_f32(&[1.0f32; LOWP_N], &mut regs2.r, &mut regs2.g);
    split_f32(&[0.5f32; LOWP_N], &mut regs2.b, &mut regs2.a);
    run_chunk(0, 0, 1, &[LowpStage::GatherA8 { gather_id: grd }], &mut mem, &mut regs2);
    assert_eq!(regs2.a[0], 100);
}

#[test]
fn test_bilerp_clamp_8888_both_paths() {
    let mut mem = SliceMemory::new();
    let desc = GatherDesc {
        stride: 2,
        width: 2.0,
        height: 2.0,
        round_down_at_integer: false,
    };
    let tex = mem.add_gather_u32(
        desc,
        vec![
            pack_8888(0, 0, 0, 255),
            pack_8888(255, 0, 0, 255),
            pack_8888(0, 255, 0, 255),
            pack_8888(255, 255, 0, 255),
        ],
    );

    // Sample at exact center (1.0, 1.0) -> exact 50/50 blend of all 4 corners = (128, 128, 0, 255)
    for stage in [
        LowpStage::BilerpClamp8888 { gather_id: tex },
        LowpStage::BilerpClamp8888UniformY { gather_id: tex },
    ] {
        let mut regs = LowpRegs::default();
        let mut xs = [1.0f32; LOWP_N];
        xs[0] = 0.5; // exact TL corner
        xs[1] = 1.5; // exact TR corner
        xs[2] = 1.0; // exact horizontal midpoint
        xs[3] = -5.0; // clamped left
        xs[4] = 99.0; // clamped right
        split_f32(&xs, &mut regs.r, &mut regs.g);
        split_f32(&[1.0f32; LOWP_N], &mut regs.b, &mut regs.a);
        run_chunk(0, 0, 5, &[stage], &mut mem, &mut regs);

        assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 128, 0, 255));
        assert_eq!((regs.r[1], regs.g[1], regs.b[1], regs.a[1]), (255, 128, 0, 255));
        assert_eq!((regs.r[2], regs.g[2], regs.b[2], regs.a[2]), (128, 128, 0, 255));
        assert_eq!((regs.r[3], regs.g[3], regs.b[3], regs.a[3]), (0, 128, 0, 255));
        assert_eq!((regs.r[4], regs.g[4], regs.b[4], regs.a[4]), (255, 128, 0, 255));
    }

    // General path with varying Y per lane
    let mut regs = LowpRegs::default();
    let mut ys = [0.5f32; LOWP_N];
    ys[0] = 0.5;
    ys[1] = 1.5;
    split_f32(&[0.5f32; LOWP_N], &mut regs.r, &mut regs.g);
    split_f32(&ys, &mut regs.b, &mut regs.a);
    run_chunk(
        0,
        0,
        2,
        &[LowpStage::BilerpClamp8888 { gather_id: tex }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0]), (0, 0));
    assert_eq!((regs.r[1], regs.g[1]), (0, 255));
}

#[test]
fn test_matrices_tiling_decal_and_clamp_xy() {
    let mut mem = SliceMemory::new();
    let decal_slot = mem.add_scratch();

    // MatrixTranslate + MatrixScaleTranslate + Matrix2x3 + MatrixPerspective
    let mut regs = LowpRegs::default();
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::SeedShader,
            LowpStage::MatrixTranslate([1.5, 2.5]),
            LowpStage::MatrixScaleTranslate([2.0, 3.0, -1.0, 1.0]),
        ],
        &mut mem,
        &mut regs,
    );
    let x = join_f32(&regs.r, &regs.g);
    let y = join_f32(&regs.b, &regs.a);
    // lane 0: (0.5 + 1.5)*2 - 1 = 3.0; (0.5 + 2.5)*3 + 1 = 10.0
    assert_eq!(x[0], 3.0);
    assert_eq!(y[0], 10.0);
    assert_eq!(x[1], 5.0);

    // Matrix2x3: 90 deg rotation (x' = -y, y' = x)
    run_chunk(
        0,
        0,
        2,
        &[
            LowpStage::SeedShader,
            LowpStage::Matrix2x3([0.0, -1.0, 10.0, 1.0, 0.0, 20.0]),
        ],
        &mut mem,
        &mut regs,
    );
    let x = join_f32(&regs.r, &regs.g);
    let y = join_f32(&regs.b, &regs.a);
    assert_eq!(x[0], 9.5);
    assert_eq!(y[0], 20.5);
    assert_eq!(y[1], 21.5);

    // MatrixPerspective: scale by 1/w where w = 2.0
    run_chunk(
        0,
        0,
        2,
        &[
            LowpStage::SeedShader,
            LowpStage::MatrixPerspective([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0]),
        ],
        &mut mem,
        &mut regs,
    );
    let x = join_f32(&regs.r, &regs.g);
    let y = join_f32(&regs.b, &regs.a);
    assert_eq!(x[0], 0.25);
    assert_eq!(x[1], 0.75);
    assert_eq!(y[0], 0.25);

    // DecalX / DecalY / DecalXAndY + CheckDecalMask
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::SeedShader, // x = 0.5, 1.5, 2.5, 3.5; y = 0.5
            LowpStage::DecalX {
                scratch_id: decal_slot,
                limit_x: 2.0,
            },
            LowpStage::WhiteColor,
            LowpStage::CheckDecalMask {
                scratch_id: decal_slot,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!([regs.r[0], regs.r[1], regs.r[2], regs.r[3]], [255, 255, 0, 0]);

    run_chunk(
        0,
        2,
        2,
        &[
            LowpStage::SeedShader, // y = 2.5
            LowpStage::DecalY {
                scratch_id: decal_slot,
                limit_y: 2.0,
            },
            LowpStage::WhiteColor,
            LowpStage::CheckDecalMask {
                scratch_id: decal_slot,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], 0);

    run_chunk(
        0,
        1,
        4,
        &[
            LowpStage::SeedShader, // x = 0.5, 1.5, 2.5, 3.5; y = 1.5
            LowpStage::DecalXAndY {
                scratch_id: decal_slot,
                limit_x: 2.0,
                limit_y: 2.0,
            },
            LowpStage::WhiteColor,
            LowpStage::CheckDecalMask {
                scratch_id: decal_slot,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!([regs.r[0], regs.r[1], regs.r[2], regs.r[3]], [255, 255, 0, 0]);

    // ClampX1, RepeatX1, MirrorX1, ClampXAndY
    let mut xs = [0.0f32; LOWP_N];
    xs[0] = -0.25;
    xs[1] = 0.25;
    xs[2] = 1.25;
    xs[3] = 2.75;
    xs[4] = f32::NAN;
    split_f32(&xs, &mut regs.r, &mut regs.g);
    run_chunk(0, 0, 5, &[LowpStage::ClampX1], &mut mem, &mut regs);
    let out_c = join_f32(&regs.r, &regs.g);
    assert_eq!(out_c[0], 0.0);
    assert_eq!(out_c[1], 0.25);
    assert_eq!(out_c[2], 1.0);
    assert_eq!(out_c[4], 0.0);

    split_f32(&xs, &mut regs.r, &mut regs.g);
    run_chunk(0, 0, 5, &[LowpStage::RepeatX1], &mut mem, &mut regs);
    let out_r = join_f32(&regs.r, &regs.g);
    assert!((out_r[0] - 0.75).abs() < 1e-6);
    assert!((out_r[1] - 0.25).abs() < 1e-6);
    assert!((out_r[2] - 0.25).abs() < 1e-6);
    assert!((out_r[3] - 0.75).abs() < 1e-6);
    assert_eq!(out_r[4], 0.0);

    split_f32(&xs, &mut regs.r, &mut regs.g);
    run_chunk(0, 0, 5, &[LowpStage::MirrorX1], &mut mem, &mut regs);
    let out_m = join_f32(&regs.r, &regs.g);
    assert!((out_m[0] - 0.25).abs() < 1e-6);
    assert!((out_m[1] - 0.25).abs() < 1e-6);
    assert!((out_m[2] - 0.75).abs() < 1e-6);
    assert!((out_m[3] - 0.75).abs() < 1e-6);
    assert_eq!(out_m[4], 0.0);

    split_f32(&[-1.0; LOWP_N], &mut regs.r, &mut regs.g);
    split_f32(&[99.0; LOWP_N], &mut regs.b, &mut regs.a);
    run_chunk(
        0,
        0,
        1,
        &[LowpStage::ClampXAndY {
            min_x: 2.0,
            min_y: 3.0,
            max_x: 10.0,
            max_y: 20.0,
        }],
        &mut mem,
        &mut regs,
    );
    assert_eq!(join_f32(&regs.r, &regs.g)[0], 2.0);
    assert_eq!(join_f32(&regs.b, &regs.a)[0], 20.0);
}

#[test]
fn test_gradients_sweep_and_radial() {
    let mut mem = SliceMemory::new();

    // EvenlySpaced2StopGradient: black -> white
    let mut regs = LowpRegs::default();
    split_f32(&[0.0, 0.5, 1.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], &mut regs.r, &mut regs.g);
    run_chunk(
        0,
        0,
        4,
        &[LowpStage::EvenlySpaced2StopGradient {
            factor: [1.0, 0.0, -1.0, 0.0],
            bias: [0.0, 0.5, 1.0, 1.0],
        }],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (0, 128, 255, 255));
    assert_eq!((regs.r[1], regs.g[1], regs.b[1], regs.a[1]), (128, 128, 128, 255));
    assert_eq!((regs.r[2], regs.g[2], regs.b[2], regs.a[2]), (255, 128, 0, 255));
    assert_eq!((regs.r[3], regs.g[3], regs.b[3], regs.a[3]), (64, 128, 191, 255));

    // 3-stop evenly spaced gradient: [0.0..0.5) red->green, [0.5..1.0] green->blue
    let grad_even = mem.add_gradient(SafeGradient {
        stop_count: 3,
        factors: [
            vec![-2.0, 0.0, 0.0],
            vec![2.0, -2.0, 0.0],
            vec![0.0, 2.0, 0.0],
            vec![0.0, 0.0, 0.0],
        ],
        biases: [
            vec![1.0, 0.0, 0.0],
            vec![0.0, 2.0, 0.0],
            vec![0.0, -1.0, 1.0],
            vec![1.0, 1.0, 1.0],
        ],
        ts: vec![0.0, 0.5, 1.0],
    });
    let mut ts_in = [0.0f32; LOWP_N];
    ts_in[0] = 0.0;
    ts_in[1] = 0.25;
    ts_in[2] = 0.5;
    ts_in[3] = 0.75;
    ts_in[4] = 1.0;

    for stage in [
        LowpStage::EvenlySpacedGradient { grad_id: grad_even },
        LowpStage::Gradient { grad_id: grad_even },
    ] {
        split_f32(&ts_in, &mut regs.r, &mut regs.g);
        run_chunk(0, 0, 5, &[stage], &mut mem, &mut regs);
        assert_eq!((regs.r[0], regs.g[0], regs.b[0]), (255, 0, 0));
        assert_eq!((regs.r[1], regs.g[1], regs.b[1]), (128, 128, 0));
        assert_eq!((regs.r[2], regs.g[2], regs.b[2]), (0, 255, 0));
        assert_eq!((regs.r[3], regs.g[3], regs.b[3]), (0, 128, 128));
        assert_eq!((regs.r[4], regs.g[4], regs.b[4]), (0, 0, 255));
    }

    // XyToRadius: (3, 4) -> 5
    split_f32(&[3.0; LOWP_N], &mut regs.r, &mut regs.g);
    split_f32(&[4.0; LOWP_N], &mut regs.b, &mut regs.a);
    run_chunk(0, 0, 1, &[LowpStage::XyToRadius], &mut mem, &mut regs);
    assert_eq!(join_f32(&regs.r, &regs.g)[0], 5.0);

    // XyToUnitAngle: check all 4 axes + origin (0, 0) NaN guard
    let mut ax = [0.0f32; LOWP_N];
    let mut ay = [0.0f32; LOWP_N];
    ax[0] = 1.0;  ay[0] = 0.0;  // 0.0
    ax[1] = 0.0;  ay[1] = 1.0;  // 0.25
    ax[2] = -1.0; ay[2] = 0.0;  // 0.5
    ax[3] = 0.0;  ay[3] = -1.0; // 0.75
    ax[4] = 0.0;  ay[4] = 0.0;  // 0.0 (NaN -> 0)
    split_f32(&ax, &mut regs.r, &mut regs.g);
    split_f32(&ay, &mut regs.b, &mut regs.a);
    run_chunk(0, 0, 5, &[LowpStage::XyToUnitAngle], &mut mem, &mut regs);
    let ang = join_f32(&regs.r, &regs.g);
    assert!((ang[0] - 0.0).abs() < 1e-4);
    assert!((ang[1] - 0.25).abs() < 1e-4);
    assert!((ang[2] - 0.5).abs() < 1e-4);
    assert!((ang[3] - 0.75).abs() < 1e-4);
    assert_eq!(ang[4], 0.0);
}

#[test]
fn test_coverage_scale_lerp_scratch_emboss_swizzle_and_debug() {
    let mut mem = SliceMemory::new();
    let cov_u8 = mem.add_u8(vec![0, 128, 255, 64], 4);
    let cov_565 = mem.add_u16(vec![(31 << 11) | (32 << 5) | 0; 4], 4);
    let emb_mul = mem.add_u8(vec![128; 4], 4);
    let emb_add = mem.add_u8(vec![20; 4], 4);
    let s1 = mem.add_scratch();
    let s2 = mem.add_scratch();

    // StoreSrc / LoadSrc / StoreDst / LoadDst / StoreSrcA / ScaleNative / LerpNative
    let mut regs = LowpRegs::default();
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColor([200, 100, 50, 128]),
            LowpStage::StoreSrc { scratch_id: s1 },
            LowpStage::StoreSrcA { scratch_id: s2 },
            LowpStage::UniformColorDst([40, 80, 120, 200]),
            LowpStage::StoreDst { scratch_id: s1 }, // overwrite s1 with dst
            LowpStage::BlackColor,
            LowpStage::LoadDst { scratch_id: s1 },
            LowpStage::UniformColor([200, 100, 50, 128]),
            LowpStage::ScaleNative { scratch_id: s2 },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], div255(200 * 128));
    assert_eq!(regs.dr[0], 40);

    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::LoadSrc { scratch_id: s1 },
            LowpStage::LerpNative { scratch_id: s2 },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], lerp(40, 40, 128));

    // Scale1Float & Lerp1Float
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColor([200, 100, 50, 255]),
            LowpStage::Scale1Float(0.5),
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], div255(200 * 128));
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColorDst([0, 0, 0, 0]),
            LowpStage::UniformColor([200, 100, 50, 255]),
            LowpStage::Lerp1Float(0.5),
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], lerp(0, 200, 128));

    // ScaleU8, LerpU8, Scale565, Lerp565
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColor([200, 100, 50, 255]),
            LowpStage::ScaleU8 { mem_id: cov_u8 },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], 0);
    assert_eq!(regs.r[1], div255(200 * 128));
    assert_eq!(regs.r[2], 200);

    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColorDst([10, 20, 30, 40]),
            LowpStage::UniformColor([200, 100, 50, 255]),
            LowpStage::LerpU8 { mem_id: cov_u8 },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], 10);
    assert_eq!(regs.r[2], 200);

    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColorDst([0, 0, 0, 100]),
            LowpStage::UniformColor([200, 200, 200, 200]),
            LowpStage::Scale565 { mem_id: cov_565 },
        ],
        &mut mem,
        &mut regs,
    );
    // cr = 255, cg = 130, cb = 0; a(200) >= da(100) => ca = max(255,130,0) = 255
    assert_eq!(regs.r[0], 200);
    assert_eq!(regs.g[0], div255(200 * 130));
    assert_eq!(regs.b[0], 0);
    assert_eq!(regs.a[0], 200);

    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColorDst([0, 0, 0, 250]),
            LowpStage::UniformColor([200, 200, 200, 100]),
            LowpStage::Lerp565 { mem_id: cov_565 },
        ],
        &mut mem,
        &mut regs,
    );
    // a(100) < da(250) => ca = min(255,130,0) = 0 => a stays da(250)
    assert_eq!(regs.r[0], 200);
    assert_eq!(regs.b[0], 0);
    assert_eq!(regs.a[0], 250);

    // Emboss
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColor([200, 100, 50, 100]),
            LowpStage::Emboss {
                mul_mem_id: emb_mul,
                add_mem_id: emb_add,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], (div255(200 * 128) + 20).min(100));
    assert_eq!(regs.g[0], (div255(100 * 128) + 20).min(100));
    assert_eq!(regs.b[0], (div255(50 * 128) + 20).min(100));

    // Swizzle
    run_chunk(
        0,
        0,
        4,
        &[
            LowpStage::UniformColor([10, 20, 30, 40]),
            LowpStage::Swizzle(*b"bg01"),
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!((regs.r[0], regs.g[0], regs.b[0], regs.a[0]), (30, 20, 0, 255));

    // Debug stages (all 10)
    let dbg_x = mem.add_u32(vec![0; 2], 2);
    let dbg_y = mem.add_u32(vec![0; 2], 2);
    let dbg_r = mem.add_u32(vec![0; 2], 2);
    let dbg_g = mem.add_u32(vec![0; 2], 2);
    let dbg_b = mem.add_u32(vec![0; 2], 2);
    let dbg_a = mem.add_u32(vec![0; 2], 2);
    let dbg_r255 = mem.add_u32(vec![0; 2], 2);
    let dbg_g255 = mem.add_u32(vec![0; 2], 2);
    let dbg_b255 = mem.add_u32(vec![0; 2], 2);
    let dbg_a255 = mem.add_u32(vec![0; 2], 2);

    run_pipeline(
        0,
        0,
        2,
        1,
        &[
            LowpStage::SeedShader,
            LowpStage::DebugX { mem_id: dbg_x },
            LowpStage::DebugY { mem_id: dbg_y },
            LowpStage::UniformColor([12, 34, 56, 78]),
            LowpStage::DebugR { mem_id: dbg_r },
            LowpStage::DebugG { mem_id: dbg_g },
            LowpStage::DebugB { mem_id: dbg_b },
            LowpStage::DebugA { mem_id: dbg_a },
            LowpStage::DebugR255 { mem_id: dbg_r255 },
            LowpStage::DebugG255 { mem_id: dbg_g255 },
            LowpStage::DebugB255 { mem_id: dbg_b255 },
            LowpStage::DebugA255 { mem_id: dbg_a255 },
        ],
        &mut mem,
    );
    // x[0] = 0.5 -> r2=0, g2=0, b2=128, a2=0 -> 0x00800000
    assert_eq!(mem.buf_u32(dbg_x)[0], 0x0080_0000);
    // x[1] = 1.5 -> r2=0, g2=1, b2=128, a2=0 -> 0x00800100
    assert_eq!(mem.buf_u32(dbg_x)[1], 0x0080_0100);
    assert_eq!(mem.buf_u32(dbg_y)[0], 0x0080_0000);
    assert_eq!(mem.buf_u32(dbg_r)[0], 12 << 8);
    assert_eq!(mem.buf_u32(dbg_g)[0], 34 << 8);
    assert_eq!(mem.buf_u32(dbg_b)[0], 56 << 8);
    assert_eq!(mem.buf_u32(dbg_a)[0], 78 << 8);
    assert_eq!(mem.buf_u32(dbg_r255)[0], 0xFF00_0000 | 12);
    assert_eq!(mem.buf_u32(dbg_g255)[0], 0xFF00_0000 | (34 << 8));
    assert_eq!(mem.buf_u32(dbg_b255)[0], 0xFF00_0000 | (56 << 16));
    assert_eq!(
        mem.buf_u32(dbg_a255)[0],
        78 | (78 << 8) | (78 << 16) | (78 << 24)
    );
}

#[test]
fn test_nonzero_origin_and_guard_margins() {
    let mut mem = SliceMemory::new();
    let stride = 30usize;
    let height = 6usize;
    let sentinel = 0x1122_3344u32;
    let dst_id = mem.add_u32(vec![sentinel; stride * height], stride);

    run_pipeline(
        3,
        2,
        24, // width = 21 = 16 + 5 tail
        5,  // height = 3 rows: y = 2, 3, 4
        &[
            LowpStage::UniformColor([10, 20, 30, 255]),
            LowpStage::Store8888 { mem_id: dst_id },
        ],
        &mut mem,
    );

    let expected = pack_8888(10, 20, 30, 255);
    let out = mem.buf_u32(dst_id);
    for y in 0..height {
        for x in 0..stride {
            let inside = (3..24).contains(&x) && (2..5).contains(&y);
            assert_eq!(
                out[y * stride + x],
                if inside { expected } else { sentinel },
                "mismatch at ({x},{y})"
            );
        }
    }
}

#[test]
fn test_geometry_roundtrip_through_store_src_and_load_src() {
    let mut mem = SliceMemory::new();
    let scratch = mem.add_scratch();
    let desc = GatherDesc {
        stride: 4,
        width: 4.0,
        height: 1.0,
        round_down_at_integer: false,
    };
    let tex = mem.add_gather_u32(
        desc,
        vec![
            pack_8888(1, 2, 3, 255),
            pack_8888(4, 5, 6, 255),
            pack_8888(7, 8, 9, 255),
            pack_8888(10, 11, 12, 255),
        ],
    );
    let out = mem.add_u32(vec![0; 4], 4);

    run_pipeline(
        0,
        0,
        4,
        1,
        &[
            LowpStage::SeedShader,
            LowpStage::StoreSrc { scratch_id: scratch },
            LowpStage::WhiteColor, // clobber r,g,b,a
            LowpStage::LoadSrc { scratch_id: scratch },
            LowpStage::Gather8888 { gather_id: tex },
            LowpStage::Store8888 { mem_id: out },
        ],
        &mut mem,
    );
    assert_eq!(
        mem.buf_u32(out),
        &[
            pack_8888(1, 2, 3, 255),
            pack_8888(4, 5, 6, 255),
            pack_8888(7, 8, 9, 255),
            pack_8888(10, 11, 12, 255),
        ]
    );
}

#[test]
fn test_bilerp_uniform_y_matches_general_path_bit_for_bit() {
    let mut mem = SliceMemory::new();
    let desc = GatherDesc {
        stride: 4,
        width: 4.0,
        height: 4.0,
        round_down_at_integer: false,
    };
    let mut pixels = Vec::with_capacity(16);
    for y in 0..4u8 {
        for x in 0..4u8 {
            pixels.push(pack_8888(x * 73, y * 61, (x + y) * 37, 200 + x * 10));
        }
    }
    let tex = mem.add_gather_u32(desc, pixels);

    for iy in 0..15 {
        let fy = -0.35 + (iy as f32) * 0.37;
        let mut xs = [0.0f32; LOWP_N];
        for i in 0..LOWP_N {
            xs[i] = -0.5 + (i as f32) * 0.31;
        }
        let ys = [fy; LOWP_N];

        let mut regs_gen = LowpRegs::default();
        split_f32(&xs, &mut regs_gen.r, &mut regs_gen.g);
        split_f32(&ys, &mut regs_gen.b, &mut regs_gen.a);
        run_chunk(
            0,
            0,
            LOWP_N,
            &[LowpStage::BilerpClamp8888 { gather_id: tex }],
            &mut mem,
            &mut regs_gen,
        );

        let mut regs_uni = LowpRegs::default();
        split_f32(&xs, &mut regs_uni.r, &mut regs_uni.g);
        split_f32(&ys, &mut regs_uni.b, &mut regs_uni.a);
        run_chunk(
            0,
            0,
            LOWP_N,
            &[LowpStage::BilerpClamp8888UniformY { gather_id: tex }],
            &mut mem,
            &mut regs_uni,
        );

        assert_eq!(regs_gen, regs_uni, "mismatch at fy={fy}");
    }
}

#[test]
fn test_debug_x_negative_coordinate() {
    let mut mem = SliceMemory::new();
    let dbg_x = mem.add_u32(vec![0; 2], 2);
    run_pipeline(
        0,
        0,
        2,
        1,
        &[
            LowpStage::SeedShader,
            LowpStage::MatrixTranslate([-10.0, 0.0]), // x = -9.5, -8.5
            LowpStage::DebugX { mem_id: dbg_x },
        ],
        &mut mem,
    );
    // -9.5: abs=9.5 -> r2=0, g2=9, b2=128, a2=clamp(-9.5 * -65536, 0, 255) = 255
    assert_eq!(mem.buf_u32(dbg_x)[0], (9 << 8) | (128 << 16) | (255 << 24));
    assert_eq!(mem.buf_u32(dbg_x)[1], (8 << 8) | (128 << 16) | (255 << 24));
}

#[test]
fn test_end_to_end_gradient_mask_overlay_bgra_pipeline() {
    let mut mem = SliceMemory::new();
    let w = 21usize;
    let h = 2usize;
    let mask_id = mem.add_u8((0..(w * h) as u8).map(|v| v.wrapping_mul(11)).collect(), w);
    let dst_id = mem.add_u32(vec![pack_8888(60, 120, 180, 220); w * h], w);

    run_pipeline(
        0,
        0,
        w,
        h,
        &[
            LowpStage::SeedShader,
            LowpStage::MatrixScaleTranslate([1.0 / (w as f32), 1.0, 0.0, 0.0]),
            LowpStage::ClampX1,
            LowpStage::EvenlySpaced2StopGradient {
                factor: [1.0, -0.5, 0.25, 0.0],
                bias: [0.0, 1.0, 0.25, 0.75],
            },
            LowpStage::Premul,
            LowpStage::ScaleU8 { mem_id: mask_id },
            LowpStage::Load8888Dst { mem_id: dst_id },
            LowpStage::SwapRbDst,
            LowpStage::Overlay,
            LowpStage::Clamp01,
            LowpStage::SwapRb,
            LowpStage::Store8888 { mem_id: dst_id },
        ],
        &mut mem,
    );

    // Spot-check pixel 0 (mask=0 -> src=0 -> overlay with dst preserves dst!)
    assert_eq!(mem.buf_u32(dst_id)[0], pack_8888(60, 120, 180, 220));
    // Verify all pixels are valid premul-bounded or clamped <= 255
    for &px in mem.buf_u32(dst_id) {
        let (r, g, b, a) = unpack_8888(px);
        assert!(a >= 220, "overlay alpha should be >= da(220), got ({r},{g},{b},{a})");
    }
}

#[test]
fn test_fma_parity_bitmaprect_round_down_boundary() {
    // Reproduces the exact `bitmaprect_i` y=244 boundary where non-FMA produces
    // exact 2.0 (snapping down to row 1 under roundDownAtInteger=true) while
    // AVX2/FMA (`ml3::lowp`) produces 2.0000033 (selecting row 2).
    let scale_y = 80.0f32 / 180.0f32;
    let trans_y = -240.0f32 * scale_y;
    let mut mem = SliceMemory::new();
    let desc = GatherDesc {
        stride: 1,
        width: 1.0,
        height: 4.0,
        round_down_at_integer: true,
    };
    let tex = mem.add_gather_u8(desc, vec![10, 20, 30, 40]);
    let mut regs = LowpRegs::default();
    run_chunk(
        0,
        244,
        1,
        &[
            LowpStage::SeedShader,
            LowpStage::MatrixScaleTranslate([1.0, scale_y, 0.0, trans_y]),
            LowpStage::GatherA8 { gather_id: tex },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.a[0], 30, "FMA mad must select row 2 (value 30)");
}

/// Reference executor that bypasses `try_run_fast_lowp` by driving `run_chunk` directly.
fn run_pipeline_reference(
    x0: usize,
    y0: usize,
    xlimit: usize,
    ylimit: usize,
    stages: &[LowpStage],
    mem: &mut SliceMemory,
) {
    for dy in y0..ylimit {
        let mut dx = x0;
        while dx < xlimit {
            let count = (xlimit - dx).min(LOWP_N);
            let mut regs = LowpRegs::default();
            run_chunk(dx, dy, count, stages, mem, &mut regs);
            dx += count;
        }
    }
}

fn assert_fast_path_matches_reference(
    name: &str,
    stages: &[LowpStage],
    base_mem: &SliceMemory,
    out_id: usize,
) {
    for &(x0, y0, xlimit, ylimit) in &[
        (0, 0, 1, 1),
        (0, 0, 7, 2),
        (0, 0, 15, 2),
        (0, 0, 16, 2),
        (0, 0, 17, 2),
        (3, 1, 36, 3),
    ] {
        let mut mem_ref = base_mem.clone();
        run_pipeline_reference(x0, y0, xlimit, ylimit, stages, &mut mem_ref);

        let mut mem_fast = base_mem.clone();
        run_pipeline(x0, y0, xlimit, ylimit, stages, &mut mem_fast);
        assert_eq!(
            mem_fast.buf_u32(out_id),
            mem_ref.buf_u32(out_id),
            "run_pipeline mismatch for {name} rect=({x0},{y0})..({xlimit},{ylimit})"
        );
    }
}

#[test]
fn test_fast_lowp_paths_bit_exact_with_and_without_clamp01() {
    let stride = 40usize;
    let height = 4usize;
    let total = stride * height;

    let mut base = SliceMemory::new();
    let src8888: Vec<u32> = (0..total)
        .map(|i| {
            pack_8888(
                ((i * 17 + 3) & 0xFF) as u8,
                ((i * 31 + 11) & 0xFF) as u8,
                ((i * 53 + 29) & 0xFF) as u8,
                ((i * 19 + 64) & 0xFF) as u8,
            )
        })
        .collect();
    let dst8888: Vec<u32> = (0..total)
        .map(|i| {
            pack_8888(
                ((i * 23 + 7) & 0xFF) as u8,
                ((i * 41 + 13) & 0xFF) as u8,
                ((i * 67 + 5) & 0xFF) as u8,
                ((i * 13 + 100) & 0xFF) as u8,
            )
        })
        .collect();
    let mask_u8: Vec<u8> = (0..total).map(|i| ((i * 29 + 1) & 0xFF) as u8).collect();
    let src_rg88: Vec<u16> = (0..total)
        .map(|i| (((i * 37 + 9) & 0xFF) as u16) | ((((i * 61 + 5) & 0xFF) as u16) << 8))
        .collect();

    let src_id = base.add_u32(src8888, stride);
    let dst_id = base.add_u32(dst8888, stride);
    let out_id = base.add_u32(vec![0xDEAD_BEEFu32; total], stride);
    let mask_id = base.add_u8(mask_u8, stride);
    let rg_id = base.add_u16(src_rg88, stride);

    let colors = [
        LowpStage::UniformColor([100, 150, 200, 180]),
        LowpStage::UniformColor([100, 150, 200, 255]),
        LowpStage::UniformColor([0, 0, 0, 0]),
        LowpStage::UniformColor([300, 260, 128, 300]),
        LowpStage::BlackColor,
        LowpStage::WhiteColor,
    ];

    for &color in &colors {
        // 1. const -> [Clamp01] -> Load8888Dst -> SrcOver -> [Clamp01] -> Store8888
        assert_fast_path_matches_reference(
            "const->SrcOver",
            &[
                color,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->SrcOver",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->SrcOver->Clamp01",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Clamp01,
                LowpStage::Store8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->Scale1Float->SrcOver",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Scale1Float(0.6),
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->ScaleU8->SrcOver",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::ScaleU8 { mem_id: mask_id },
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );

        // 2. const -> [Clamp01] -> Load8888Dst -> LerpU8 -> Store8888
        assert_fast_path_matches_reference(
            "const->LerpU8",
            &[
                color,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::LerpU8 { mem_id: mask_id },
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->LerpU8",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::LerpU8 { mem_id: mask_id },
                LowpStage::Store8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );

        // 3. const -> [Clamp01] -> Load8888Dst -> Lerp1Float -> Store8888
        assert_fast_path_matches_reference(
            "const->Lerp1Float",
            &[
                color,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::Lerp1Float(0.37),
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->Lerp1Float",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::Lerp1Float(0.37),
                LowpStage::Store8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );

        // 4. const -> [Clamp01] -> [Scale1Float | ScaleU8] -> SrcOverRgba8888
        assert_fast_path_matches_reference(
            "const->Clamp01->SrcOverRgba8888",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::SrcOverRgba8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->Scale1Float->SrcOverRgba8888",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Scale1Float(0.42),
                LowpStage::SrcOverRgba8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->ScaleU8->SrcOverRgba8888",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::ScaleU8 { mem_id: mask_id },
                LowpStage::SrcOverRgba8888 { mem_id: dst_id },
            ],
            &base,
            dst_id,
        );

        // 5. const -> [Clamp01] -> Store8888
        assert_fast_path_matches_reference(
            "const->Store8888",
            &[color, LowpStage::Store8888 { mem_id: out_id }],
            &base,
            out_id,
        );
        assert_fast_path_matches_reference(
            "const->Clamp01->Store8888",
            &[
                color,
                LowpStage::Clamp01,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            &base,
            out_id,
        );
    }

    // 6. Load8888 -> [Clamp01] -> Load8888Dst -> SrcOver -> Store8888 & SrcOverRgba8888
    assert_fast_path_matches_reference(
        "Load8888->SrcOver",
        &[
            LowpStage::Load8888 { mem_id: src_id },
            LowpStage::Load8888Dst { mem_id: dst_id },
            LowpStage::SrcOver,
            LowpStage::Store8888 { mem_id: out_id },
        ],
        &base,
        out_id,
    );
    assert_fast_path_matches_reference(
        "Load8888->Clamp01->SrcOver",
        &[
            LowpStage::Load8888 { mem_id: src_id },
            LowpStage::Clamp01,
            LowpStage::Load8888Dst { mem_id: dst_id },
            LowpStage::SrcOver,
            LowpStage::Store8888 { mem_id: dst_id },
        ],
        &base,
        dst_id,
    );
    assert_fast_path_matches_reference(
        "Load8888->Clamp01->SrcOverRgba8888",
        &[
            LowpStage::Load8888 { mem_id: src_id },
            LowpStage::Clamp01,
            LowpStage::SrcOverRgba8888 { mem_id: dst_id },
        ],
        &base,
        dst_id,
    );

    // 7 & 8. Load8888 -> [Clamp01] -> [SwapRb] -> [ForceOpaque] -> Store8888
    for (name, stages) in [
        (
            "Load8888->Store8888",
            vec![
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "Load8888->SwapRb->Store8888",
            vec![
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::SwapRb,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "Load8888->ForceOpaque->Store8888",
            vec![
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::ForceOpaque,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "Load8888->SwapRb->ForceOpaque->Store8888",
            vec![
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::SwapRb,
                LowpStage::ForceOpaque,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "Load8888->Clamp01->ForceOpaque->SwapRb->Store8888",
            vec![
                LowpStage::Load8888 { mem_id: src_id },
                LowpStage::Clamp01,
                LowpStage::ForceOpaque,
                LowpStage::SwapRb,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
    ] {
        assert_fast_path_matches_reference(name, &stages, &base, out_id);
    }

    // 9. LoadA8 -> AlphaToGray -> Store8888, LoadA8 -> Store8888, LoadRg88 -> Store8888
    for (name, stages) in [
        (
            "LoadA8->AlphaToGray->Store8888",
            vec![
                LowpStage::LoadA8 { mem_id: mask_id },
                LowpStage::AlphaToGray,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "LoadA8->AlphaToGray->SwapRb->Store8888",
            vec![
                LowpStage::LoadA8 { mem_id: mask_id },
                LowpStage::AlphaToGray,
                LowpStage::SwapRb,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "LoadA8->Store8888",
            vec![
                LowpStage::LoadA8 { mem_id: mask_id },
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "LoadRg88->Store8888",
            vec![
                LowpStage::LoadRg88 { mem_id: rg_id },
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "LoadRg88->SwapRb->ForceOpaque->Store8888",
            vec![
                LowpStage::LoadRg88 { mem_id: rg_id },
                LowpStage::SwapRb,
                LowpStage::ForceOpaque,
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
    ] {
        assert_fast_path_matches_reference(name, &stages, &base, out_id);
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
fn verify_scaled_mult_and_bilerp_avx2_inner() {
    use crate::pipeline::run_pipeline_avx2;

    // 1. Exhaustive edge-case + grid check of `scaled_mult_16_avx2` vs scalar `scaled_mult`.
    let edge_vals: [i16; 16] = [
        -32768, -32767, -32640, -16385, -16384, -16383, -255, -1, 0, 1, 255, 16383, 16384, 16385,
        32640, 32767,
    ];
    for &a_scalar in &edge_vals {
        let a = [a_scalar; LOWP_N];
        let got = scaled_mult_16_avx2(&a, &edge_vals);
        for i in 0..LOWP_N {
            let expected = scaled_mult(a[i], edge_vals[i]);
            assert_eq!(
                got[i], expected,
                "scaled_mult_16_avx2 mismatch for ({}, {})",
                a[i], edge_vals[i]
            );
        }
    }

    // Check every possible `bilerp_lerp_x` width (`(-255..=255) << 7`) against a sweep of `tx`.
    let mut tx_chunk = [0i16; LOWP_N];
    let mut width_chunk = [0i16; LOWP_N];
    for d in -255i16..=255i16 {
        let w = d.wrapping_shl(7);
        for base in (-32768i32..=32767i32).step_by(257) {
            for lane in 0..LOWP_N {
                tx_chunk[lane] = (base + (lane as i32) * 17) as i16;
                width_chunk[lane] = w;
            }
            let got = scaled_mult_16_avx2(&tx_chunk, &width_chunk);
            for lane in 0..LOWP_N {
                assert_eq!(got[lane], scaled_mult(tx_chunk[lane], width_chunk[lane]));
            }
        }
    }

    // 2. Compare `run_pipeline_avx2` vs scalar `run_pipeline` on `BilerpClamp8888`
    // and `BilerpClamp8888UniformY` across full + tail widths.
    let mut base = SliceMemory::new();
    let desc = GatherDesc {
        stride: 6,
        width: 6.0,
        height: 5.0,
        round_down_at_integer: false,
    };
    let mut tex_px = Vec::with_capacity(30);
    for y in 0..5usize {
        for x in 0..6usize {
            tex_px.push(pack_8888(
                ((x * 43 + y * 19) & 0xFF) as u8,
                ((x * 17 + y * 53) & 0xFF) as u8,
                ((x * 71 + y * 29) & 0xFF) as u8,
                ((x * 31 + y * 37 + 90) & 0xFF) as u8,
            ));
        }
    }
    let tex = base.add_gather_u32(desc, tex_px);
    let out_id = base.add_u32(vec![0u32; 37 * 3], 37);

    for (name, stages) in [
        (
            "BilerpClamp8888",
            vec![
                LowpStage::SeedShader,
                LowpStage::Matrix2x3([0.19, 0.07, -0.4, -0.05, 0.23, -0.3]),
                LowpStage::BilerpClamp8888 { gather_id: tex },
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
        (
            "BilerpClamp8888UniformY",
            vec![
                LowpStage::SeedShader,
                LowpStage::MatrixScaleTranslate([0.21, 0.37, -0.5, -0.2]),
                LowpStage::BilerpClamp8888UniformY { gather_id: tex },
                LowpStage::Store8888 { mem_id: out_id },
            ],
        ),
    ] {
        for width in [1usize, 7, 15, 16, 17, 35] {
            let mut mem_scalar = base.clone();
            let mut mem_avx2 = base.clone();
            run_pipeline(0, 0, width, 3, &stages, &mut mem_scalar);
            run_pipeline_avx2(0, 0, width, 3, &stages, &mut mem_avx2);
            assert_eq!(
                mem_avx2.buf_u32(out_id),
                mem_scalar.buf_u32(out_id),
                "AVX2 vs scalar mismatch for {name} width={width}"
            );
        }
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx512f,avx512bw,avx512vl,avx2,fma")]
fn verify_avx512_lowp_kernels_inner() {
    use crate::math::{scaled_mult, scaled_mult_32_avx512};
    use crate::pipeline::{analyze_lowp_plan, run_pipeline_avx512, run_plan_avx512};
    let a0 = [0, 1, -1, 127, -128, 16384, -16384, 32767, -32767, 12345, -23456, 777, -888, 32000, -32000, 100];
    let a1 = [5, -5, 255, -255, 8192, -8192, 32767, -32768, 9999, -9999, 444, -555, 20000, -20000, 1, 0];
    let b0 = [32640, -32640, 128, -128, 32640, 16384, -16384, 32640, -32640, 12800, -12800, 6400, -6400, 256, -256, 512];
    let b1 = [128, -128, 32640, -32640, 6400, -6400, 256, -256, 12800, -12800, 512, -512, 32640, -32640, 128, 0];
    let (r0, r1) = scaled_mult_32_avx512(&a0, &a1, &b0, &b1);
    for i in 0..LOWP_N {
        assert_eq!(r0[i], scaled_mult(a0[i], b0[i]));
        assert_eq!(r1[i], scaled_mult(a1[i], b1[i]));
    }

    let mut base = SliceMemory::new();
    let tex_data: Vec<u32> = (0..16 * 16)
        .map(|i| {
            let x = (i % 16) as u32;
            let y = (i / 16) as u32;
            ((x * 17) & 0xFF)
                | (((y * 19) & 0xFF) << 8)
                | ((((x + y) * 11) & 0xFF) << 16)
                | (0xC0 << 24)
        })
        .collect();
    let tex = base.add_gather_u32(
        GatherDesc {
            stride: 16,
            width: 16.0,
            height: 16.0,
            round_down_at_integer: false,
        },
        tex_data,
    );
    let dst_id = base.add_u32(vec![0x8040_2010u32; 96 * 3], 96);
    let stages = [
        LowpStage::SeedShader,
        LowpStage::MatrixScaleTranslate([0.21, 0.37, -0.5, -0.2]),
        LowpStage::BilerpClamp8888UniformY { gather_id: tex },
        LowpStage::SrcOverRgba8888 { mem_id: dst_id },
    ];
    let plan = analyze_lowp_plan(&stages);
    let mut m_scalar = base.clone();
    let mut m_512 = base.clone();
    let mut m_512_plan = base.clone();
    run_pipeline(0, 0, 73, 3, &stages, &mut m_scalar);
    run_pipeline_avx512(0, 0, 73, 3, &stages, &mut m_512);
    run_plan_avx512(plan, 0, 0, 73, 3, &stages, &mut m_512_plan);
    assert_eq!(m_512.buf_u32(dst_id), m_scalar.buf_u32(dst_id));
    assert_eq!(m_512_plan.buf_u32(dst_id), m_scalar.buf_u32(dst_id));
}

#[cfg(target_arch = "x86_64")]
#[test]
fn test_scaled_mult_and_bilerp_avx2_typechecks() {
    // `skia-rs-raster-opts-lowp` is `#![forbid(unsafe_code)]`, so calling a
    // `#[target_feature]` function from a `#[test]` is forbidden; verify both
    // AVX2 and AVX-512 test helpers compile cleanly (live runtime execution is
    // exercised in `skia-rs-ffi` tests).
    let _ = verify_scaled_mult_and_bilerp_avx2_inner as unsafe fn();
    let _ = verify_avx512_lowp_kernels_inner as unsafe fn();
    for d in -255i16..=255i16 {
        let w = d.wrapping_shl(7);
        assert_ne!(w, i16::MIN, "bilerp_lerp_x width is never -32768");
    }
}

#[test]
fn test_fused_bilerp_gradient_and_strip_mining_bit_exact() {
    use crate::pipeline::{analyze_lowp_plan, run_plan};

    let w = 137usize;
    let h = 3usize;
    let mut base = SliceMemory::new();
    let tex_data: Vec<u32> = (0..16 * 16)
        .map(|i| {
            let r = ((i * 37 + 13) & 0xFF) as u32;
            let g = ((i * 53 + 29) & 0xFF) as u32;
            let b = ((i * 71 + 41) & 0xFF) as u32;
            let a = (128 + ((i * 19) & 0x7F)) as u32;
            (r.min(a)) | (g.min(a) << 8) | (b.min(a) << 16) | (a << 24)
        })
        .collect();
    let tex = base.add_gather_u32(
        GatherDesc {
            stride: 16,
            width: 16.0,
            height: 16.0,
            round_down_at_integer: false,
        },
        tex_data,
    );
    let dst_init: Vec<u32> = (0..w * h)
        .map(|i| {
            let r = ((i * 17) & 0x7F) as u32;
            let g = ((i * 31) & 0x7F) as u32;
            let b = ((i * 47) & 0x7F) as u32;
            let a = 0xC0u32;
            r | (g << 8) | (b << 16) | (a << 24)
        })
        .collect();
    let dst_id = base.add_u32(dst_init.clone(), w);
    let out_id = base.add_u32(vec![0xDEAD_BEEFu32; w * h], w);
    let mask_data: Vec<u8> = (0..w * h).map(|i| ((i * 29 + 7) & 0xFF) as u8).collect();
    let mask_id = base.add_u8(mask_data, w);
    let scratch_id = base.add_scratch();

    let grad_id = base.add_gradient(SafeGradient {
        stop_count: 3,
        factors: [
            vec![0.5, -0.25, 0.1],
            vec![0.25, 0.5, -0.1],
            vec![-0.1, 0.25, 0.5],
            vec![0.0, 0.2, -0.2],
        ],
        biases: [
            vec![0.1, 0.4, 0.2],
            vec![0.2, 0.1, 0.3],
            vec![0.3, 0.2, 0.1],
            vec![0.8, 0.7, 0.9],
        ],
        ts: vec![0.0, 0.35, 1.0],
    });

    let cases: Vec<(&str, Vec<LowpStage>, usize)> = vec![
        (
            "fused_bilerp_scale_translate_uniform_y_srcover_rgba",
            vec![
                LowpStage::SeedShader,
                LowpStage::MatrixScaleTranslate([0.13, 0.27, -0.4, 0.1]),
                LowpStage::BilerpClamp8888UniformY { gather_id: tex },
                LowpStage::Clamp01,
                LowpStage::Scale1Float(0.63),
                LowpStage::SrcOverRgba8888 { mem_id: dst_id },
            ],
            dst_id,
        ),
        (
            "fused_bilerp_affine_scaleu8_loaddst_srcover_store",
            vec![
                LowpStage::SeedShader,
                LowpStage::Matrix2x3([0.11, -0.05, 1.2, 0.04, 0.19, -0.3]),
                LowpStage::BilerpClamp8888 { gather_id: tex },
                LowpStage::SwapRb,
                LowpStage::ScaleU8 { mem_id: mask_id },
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            out_id,
        ),
        (
            "fused_radial_evenly_spaced_gradient_srcover",
            vec![
                LowpStage::SeedShader,
                LowpStage::MatrixScaleTranslate([0.02, 0.03, -1.1, -0.5]),
                LowpStage::XyToRadius,
                LowpStage::ClampX1,
                LowpStage::EvenlySpacedGradient { grad_id },
                LowpStage::Clamp01,
                LowpStage::SrcOverRgba8888 { mem_id: dst_id },
            ],
            dst_id,
        ),
        (
            "fused_sweep_2stop_gradient_mirror_scale_store",
            vec![
                LowpStage::SeedShader,
                LowpStage::Matrix2x3([0.03, -0.01, -2.0, 0.02, 0.04, -1.0]),
                LowpStage::XyToUnitAngle,
                LowpStage::MirrorX1,
                LowpStage::EvenlySpaced2StopGradient {
                    factor: [0.4, -0.2, 0.3, 0.1],
                    bias: [0.2, 0.5, 0.1, 0.7],
                },
                LowpStage::Scale1Float(0.75),
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::SrcOver,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            out_id,
        ),
        (
            "strip_mined_general_multistage",
            vec![
                LowpStage::SeedShader,
                LowpStage::Matrix2x3([0.12, 0.03, 0.5, -0.02, 0.15, 0.2]),
                LowpStage::BilerpClamp8888 { gather_id: tex },
                LowpStage::Clamp01,
                LowpStage::Load8888Dst { mem_id: dst_id },
                LowpStage::Multiply,
                LowpStage::Store8888 { mem_id: out_id },
            ],
            out_id,
        ),
        (
            "scratch_pipeline_must_not_corrupt_across_chunks",
            vec![
                LowpStage::SeedShader,
                LowpStage::MatrixScaleTranslate([0.1, 0.2, 0.0, 0.0]),
                LowpStage::BilerpClamp8888 { gather_id: tex },
                LowpStage::StoreSrcA { scratch_id },
                LowpStage::UniformColor([200, 120, 80, 220]),
                LowpStage::ScaleNative { scratch_id },
                LowpStage::Store8888 { mem_id: out_id },
            ],
            out_id,
        ),
    ];

    for (name, stages, check_id) in &cases {
        let plan = analyze_lowp_plan(stages);
        for width in [1usize, 7, 16, 17, 32, 64, 65, 137] {
            // Reference: pure chunk-by-chunk `run_chunk`.
            let mut m_ref = base.clone();
            for dy in 0..h {
                let mut dx = 0;
                while dx < width {
                    let count = (width - dx).min(LOWP_N);
                    let mut regs = LowpRegs::default();
                    run_chunk(dx, dy, count, stages, &mut m_ref, &mut regs);
                    dx += count;
                }
            }
            let mut m_plan = base.clone();
            run_plan(plan, 0, 0, width, h, stages, &mut m_plan);
            assert_eq!(
                m_plan.buf_u32(*check_id),
                m_ref.buf_u32(*check_id),
                "run_plan mismatch for {name} width={width}"
            );
        }
    }
}


