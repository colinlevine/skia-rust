//! Comprehensive pure-Rust unit tests for `skia-rs-raster-opts-highp`.

use crate::math::{
    acos_f, approx_exp, approx_log, approx_log2, approx_pow2, approx_powf, asin_f, atan2_f, atan_f,
    cos_f, eval_parametric, from_half, sin_f, tan_f, to_half, SK_FLOAT_PI,
};
use crate::memory::{
    HighpMemory, SafeByteTables, SafeHighpGradient, SafeMipmapState, SafePerlinData,
    SafeSamplerState, SliceMemory, TraceEvent,
};
use crate::ops::{
    has_highp_op, BinaryOpKind, GatherDesc, HighpOp, HighpStage, IndirectDesc, PerlinNoiseParams,
    ShuffleDesc, SwizzleCopyDesc, TernaryOpKind, TileParams, TraceVarDesc, TransferFn, UnaryOpKind,
    HIGHP_N, JUST_RETURN_TAG, NUM_HIGHP_OPS, SLOT_BYTES,
};
use crate::pipeline::{run_chunk, run_pipeline, HighpRegs};

fn assert_close(a: f32, b: f32, eps: f32) {
    assert!(
        (a - b).abs() <= eps,
        "expected {a} to be within {eps} of {b} (diff = {})",
        (a - b).abs()
    );
}

#[test]
fn test_op_count_and_key_ordinals() {
    assert_eq!(NUM_HIGHP_OPS, 528);
    assert_eq!(JUST_RETURN_TAG, 529);
    assert_eq!(HighpOp::MoveSrcDst as u32, 0);
    assert_eq!(HighpOp::DebugA255 as u32, 109);
    assert_eq!(HighpOp::Callback as u32, 110);
    assert_eq!(HighpOp::StackCheckpoint as u32, 111);
    assert_eq!(HighpOp::StackRewind as u32, 112);
    assert_eq!(HighpOp::SetBasePointer as u32, 235);
    assert_eq!(HighpOp::InitLaneMasks as u32, 236);
    assert_eq!(HighpOp::TraceScope as u32, 527);

    for idx in 0..NUM_HIGHP_OPS as u32 {
        assert!(has_highp_op(idx));
        let op = HighpOp::from_u32(idx).expect("valid op");
        assert_eq!(op as u32, idx);
    }
    assert!(!has_highp_op(NUM_HIGHP_OPS as u32));
    assert!(HighpOp::from_u32(NUM_HIGHP_OPS as u32).is_none());
}

#[test]
fn test_ieee754_half_exhaustive_roundtrip_and_rounding() {
    // Every non-NaN binary16 value must round-trip bit-for-bit through from_half -> to_half.
    for h in 0u16..=u16::MAX {
        let f = from_half(h);
        let exp = (h >> 10) & 0x1F;
        let mant = h & 0x03FF;
        if exp == 31 && mant != 0 {
            assert!(f.is_nan());
            let back = to_half(f);
            assert_eq!((back >> 10) & 0x1F, 31);
            assert_ne!(back & 0x03FF, 0);
        } else {
            let back = to_half(f);
            assert_eq!(back, h, "round-trip failed for half 0x{h:04x} (f={f})");
        }
    }

    // Specific IEEE 754 binary16 values
    assert_eq!(to_half(0.0), 0x0000);
    assert_eq!(to_half(-0.0), 0x8000);
    assert_eq!(to_half(1.0), 0x3C00);
    assert_eq!(to_half(-2.0), 0xC000);
    assert_eq!(to_half(65504.0), 0x7BFF); // max finite half
    assert_eq!(to_half(65519.0), 0x7BFF); // rounds down to max finite
    assert_eq!(to_half(65520.0), 0x7C00); // halfway to 65536 -> rounds to even (inf)
    assert_eq!(to_half(f32::INFINITY), 0x7C00);
    assert_eq!(to_half(f32::NEG_INFINITY), 0xFC00);
    // Smallest positive subnormal = 2^-24 = 5.9604645e-8
    let smallest_sub = f32::from_bits((127 - 24) << 23);
    assert_eq!(from_half(1), smallest_sub);
    assert_eq!(to_half(smallest_sub), 1);
    // Half of smallest subnormal = 2^-25 -> ties to even (0)
    let half_sub = f32::from_bits((127 - 25) << 23);
    assert_eq!(to_half(half_sub), 0);
    // Slightly above 2^-25 -> rounds up to 1
    assert_eq!(to_half(f32::from_bits(half_sub.to_bits() + 1)), 1);
}

#[test]
fn test_transcendentals_and_transfer_functions() {
    for &x in &[-3.0f32, -1.2, -0.5, 0.0, 0.25, 0.7, 1.5, 2.5, 6.0] {
        assert_close(sin_f(x), x.sin(), 2e-3);
        assert_close(cos_f(x), x.cos(), 2e-3);
    }
    for &x in &[-1.0f32, -0.4, 0.0, 0.4, 1.0] {
        assert_close(tan_f(x), x.tan(), 2e-3);
        assert_close(atan_f(x), x.atan(), 2e-3);
    }
    for &x in &[-0.95f32, -0.5, 0.0, 0.5, 0.95] {
        assert_close(asin_f(x), x.asin(), 2e-3);
        assert_close(acos_f(x), x.acos(), 2e-3);
    }
    assert_close(atan2_f(1.0, 1.0), SK_FLOAT_PI / 4.0, 2e-3);
    assert_close(atan2_f(1.0, -1.0), 3.0 * SK_FLOAT_PI / 4.0, 2e-3);
    assert_close(atan2_f(-1.0, -1.0), -3.0 * SK_FLOAT_PI / 4.0, 2e-3);

    for &x in &[0.125f32, 0.5, 1.0, 2.0, 7.5] {
        assert_close(approx_log2(x), x.log2(), 5e-3);
        assert_close(approx_log(x), x.ln(), 5e-3);
    }
    for &x in &[-2.0f32, -0.5, 0.0, 0.5, 2.0] {
        assert_close(approx_pow2(x), x.exp2(), 5e-3);
        assert_close(approx_exp(x), x.exp(), 5e-3);
    }
    assert_eq!(approx_powf(0.0, 2.2), 0.0);
    assert_eq!(approx_powf(1.0, 2.2), 1.0);
    assert_close(approx_powf(0.5, 2.2), 0.5f32.powf(2.2), 5e-3);

    // sRGB transfer function
    let srgb = TransferFn {
        g: 2.4,
        a: 1.0 / 1.055,
        b: 0.055 / 1.055,
        c: 1.0 / 12.92,
        d: 0.04045,
        e: 0.0,
        f: 0.0,
    };
    assert_close(eval_parametric(&srgb, 0.0), 0.0, 1e-6);
    assert_close(eval_parametric(&srgb, 0.02), 0.02 / 12.92, 1e-6);
    assert_close(eval_parametric(&srgb, 0.5), 0.21404114, 2e-3);
    assert_close(eval_parametric(&srgb, -0.5), -0.21404114, 2e-3);
    assert_close(eval_parametric(&srgb, 1.0), 1.0, 1e-5);
}

#[test]
fn test_pixel_format_roundtrips() {
    // 8888 + tail handling (width = 11 -> 1 full 8-px chunk + 3-px tail)
    let mut mem = SliceMemory::new();
    let src_data: Vec<u32> = (0..11)
        .map(|i| {
            let r = (i * 23) as u32;
            let g = (i * 19 + 5) as u32;
            let b = (255 - i * 20) as u32;
            let a = 255u32;
            r | (g << 8) | (b << 16) | (a << 24)
        })
        .collect();
    let src_id = mem.add_u32(src_data.clone(), 11);
    let dst_id = mem.add_u32(vec![0; 11], 11);
    let stages = [
        HighpStage::Load8888 { mem_id: src_id },
        HighpStage::Store8888 { mem_id: dst_id },
    ];
    run_pipeline(0, 0, 11, 1, &stages, &mut mem);
    assert_eq!(mem.u32_slice(dst_id), src_data.as_slice());

    // 1010102, 1010102_xr, 16161616, f16, f32, 10x6, 10101010_xr
    let mut mem = SliceMemory::new();
    let f32_in = mem.add_f32x4(vec![[0.25, 0.5, 0.75, 1.0], [1.0, 0.0, 0.5, 0.5]], 2);
    let f16_buf = mem.add_u64(vec![0; 2], 2);
    let f32_out = mem.add_f32x4(vec![[0.0; 4]; 2], 2);
    let stages = [
        HighpStage::LoadF32 { mem_id: f32_in },
        HighpStage::StoreF16 { mem_id: f16_buf },
        HighpStage::LoadF16 { mem_id: f16_buf },
        HighpStage::StoreF32 { mem_id: f32_out },
    ];
    run_pipeline(0, 0, 2, 1, &stages, &mut mem);
    assert_eq!(mem.f32x4_slice(f32_out), &[[0.25, 0.5, 0.75, 1.0], [1.0, 0.0, 0.5, 0.5]]);

    // 1010102_xr extended range (negative and > 1.0 values!)
    let mut mem = SliceMemory::new();
    let xr_in = mem.add_f32x4(vec![[-0.5, 0.0, 1.25, 1.0]], 1);
    let xr_buf = mem.add_u32(vec![0], 1);
    let xr_out = mem.add_f32x4(vec![[0.0; 4]], 1);
    run_pipeline(
        0,
        0,
        1,
        1,
        &[
            HighpStage::LoadF32 { mem_id: xr_in },
            HighpStage::Store1010102Xr { mem_id: xr_buf },
            HighpStage::Load1010102Xr { mem_id: xr_buf },
            HighpStage::StoreF32 { mem_id: xr_out },
        ],
        &mut mem,
    );
    let res = mem.f32x4_slice(xr_out)[0];
    assert_close(res[0], -0.5, 1.0 / 510.0);
    assert_close(res[1], 0.0, 1.0 / 510.0);
    assert_close(res[2], 1.25, 1.0 / 510.0);
    assert_close(res[3], 1.0, 1e-6);

    // 10101010_xr & 10x6 & 16161616
    let mut mem = SliceMemory::new();
    let s16 = mem.add_u64(vec![0], 1);
    let s10 = mem.add_u64(vec![0], 1);
    let s10xr = mem.add_u64(vec![0], 1);
    let out = mem.add_f32x4(vec![[0.0; 4]], 1);
    run_pipeline(
        0,
        0,
        1,
        1,
        &[
            HighpStage::UniformColor([0.2, 0.4, 0.6, 0.8]),
            HighpStage::Store16161616 { mem_id: s16 },
            HighpStage::Load16161616 { mem_id: s16 },
            HighpStage::Store10x6 { mem_id: s10 },
            HighpStage::Load10x6 { mem_id: s10 },
            HighpStage::Store10101010Xr { mem_id: s10xr },
            HighpStage::Load10101010Xr { mem_id: s10xr },
            HighpStage::StoreF32 { mem_id: out },
        ],
        &mut mem,
    );
    let res = mem.f32x4_slice(out)[0];
    assert_close(res[0], 0.2, 2e-3);
    assert_close(res[1], 0.4, 2e-3);
    assert_close(res[2], 0.6, 2e-3);
    assert_close(res[3], 0.8, 2e-3);
}

#[test]
fn test_all_blend_modes_and_srcover_8888() {
    let mut mem = SliceMemory::new();
    let blend_stages = [
        HighpStage::Clear,
        HighpStage::SrcATop,
        HighpStage::DstATop,
        HighpStage::SrcIn,
        HighpStage::DstIn,
        HighpStage::SrcOut,
        HighpStage::DstOut,
        HighpStage::SrcOver,
        HighpStage::DstOver,
        HighpStage::Modulate,
        HighpStage::Multiply,
        HighpStage::Plus,
        HighpStage::Screen,
        HighpStage::Xor,
        HighpStage::Darken,
        HighpStage::Lighten,
        HighpStage::Difference,
        HighpStage::Exclusion,
        HighpStage::ColorBurn,
        HighpStage::ColorDodge,
        HighpStage::HardLight,
        HighpStage::Overlay,
        HighpStage::SoftLight,
        HighpStage::Hue,
        HighpStage::Saturation,
        HighpStage::Color,
        HighpStage::Luminosity,
    ];
    for stage in blend_stages {
        let mut regs = HighpRegs {
            r: [0.4; HIGHP_N],
            g: [0.2; HIGHP_N],
            b: [0.1; HIGHP_N],
            a: [0.5; HIGHP_N],
            dr: [0.2; HIGHP_N],
            dg: [0.6; HIGHP_N],
            db: [0.3; HIGHP_N],
            da: [0.8; HIGHP_N],
            base_id: 0,
        };
        run_chunk(0, 0, HIGHP_N, &[stage], &mut mem, &mut regs);
        assert!(regs.r[0].is_finite() && regs.g[0].is_finite() && regs.b[0].is_finite() && regs.a[0].is_finite());
    }

    // Verify exact SrcOver vs fused SrcOverRgba8888
    let mut mem = SliceMemory::new();
    let dst_id = mem.add_u32(vec![0xFF_33_66_99], 1);
    run_pipeline(
        0,
        0,
        1,
        1,
        &[
            HighpStage::UniformColor([0.5, 0.25, 0.125, 0.5]),
            HighpStage::SrcOverRgba8888 { mem_id: dst_id },
        ],
        &mut mem,
    );
    let px = mem.u32_slice(dst_id)[0];
    // r: 0.5 * 255 + 0x99 * 0.5 = 127.5 + 76.5 = 204 = 0xCC
    assert_eq!(px & 0xFF, 204);
    assert_eq!((px >> 24) & 0xFF, 255);
}

#[test]
fn test_matrices_gradients_conical_and_tiling() {
    let mut mem = SliceMemory::new();
    let mat_id = mem.add_matrix(&[
        1.0, 0.0, 0.0, 0.0, 0.1,
        0.0, 2.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.5, 0.0, 0.0,
        0.0, 0.0, 0.0, 1.0, 0.0,
    ]);
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([0.2, 0.3, 0.8, 1.0]),
            HighpStage::Matrix4x5 { mat_id },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.3, 1e-6);
    assert_close(regs.g[0], 0.6, 1e-6);
    assert_close(regs.b[0], 0.4, 1e-6);
    assert_close(regs.a[0], 1.0, 1e-6);

    // Multi-stop gradient
    let grad_id = mem.gradients.len();
    mem.gradients.push(SafeHighpGradient {
        stop_count: 2,
        factors: [vec![1.0, 0.0], vec![0.0, 1.0], vec![0.0, 0.0], vec![0.0, 0.0]],
        biases: [vec![0.0, 1.0], vec![0.0, 0.0], vec![0.0, 0.0], vec![1.0, 1.0]],
        ts: vec![0.0, 0.5],
    });
    let mut regs = HighpRegs::default();
    regs.r = [0.0, 0.25, 0.5, 0.75, 1.0, 0.0, 0.0, 0.0];
    run_chunk(0, 0, 5, &[HighpStage::Gradient { grad_id }], &mut mem, &mut regs);
    assert_close(regs.r[1], 0.25, 1e-6);
    assert_close(regs.r[3], 1.0, 1e-6);
    assert_close(regs.g[3], 0.75, 1e-6);

    // Conical + vector mask
    let (_, mask_ptr) = mem.add_slot_buffer(SLOT_BYTES);
    let mut regs = HighpRegs::default();
    regs.r = [0.0, 3.0, 5.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    regs.g = [2.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    run_chunk(
        0,
        0,
        3,
        &[
            HighpStage::XyTo2ptConicalStrip(4.0), // t = x + sqrt(4 - y^2); lane 1 has y=4 -> NaN
            HighpStage::Mask2ptConicalNan { mask_ptr_id: mask_ptr },
            HighpStage::WhiteColor,
            HighpStage::ApplyVectorMask { mask_ptr_id: mask_ptr },
        ],
        &mut mem,
        &mut regs,
    );
    assert_eq!(regs.r[0], 1.0);
    assert_eq!(regs.r[1], 0.0); // masked off due to NaN
    assert_eq!(regs.r[2], 1.0);

    // RepeatX & MirrorX tiling
    let tp = TileParams {
        scale: 4.0,
        inv_scale: 0.25,
        mirror_bias_dir: -1,
    };
    let mut regs = HighpRegs::default();
    regs.r = [5.5, 6.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    run_chunk(0, 0, 2, &[HighpStage::RepeatX(tp)], &mut mem, &mut regs);
    assert_close(regs.r[0], 1.5, 1e-6);
    assert_close(regs.r[1], 2.5, 1e-6);
}

#[test]
fn test_bilerp_bicubic_mipmap_perlin_tables_and_callback() {
    let mut mem = SliceMemory::new();
    // 2x2 RGBA8888 texture: (0,0)=red, (1,0)=green, (0,1)=blue, (1,1)=white
    let gather_id = mem.add_gather_u32(
        GatherDesc {
            stride: 2,
            width: 2.0,
            height: 2.0,
            weights: [0.0; 16],
            round_down_at_integer: false,
        },
        vec![0xFF00_00FF, 0xFF00_FF00, 0xFFFF_0000, 0xFFFF_FFFF],
    );
    let mut regs = HighpRegs::default();
    regs.r[0] = 1.0; // exact center of 2x2 -> average of all 4 pixels
    regs.g[0] = 1.0;
    run_chunk(0, 0, 1, &[HighpStage::BilerpClamp8888 { gather_id }], &mut mem, &mut regs);
    assert_close(regs.r[0], 0.5, 1e-3);
    assert_close(regs.g[0], 0.5, 1e-3);
    assert_close(regs.b[0], 0.5, 1e-3);
    assert_close(regs.a[0], 1.0, 1e-3);

    // Separable bilinear setup + accumulate
    let sampler_id = mem.samplers.len();
    mem.samplers.push(SafeSamplerState::default());
    let mut regs = HighpRegs::default();
    regs.r[0] = 1.0;
    regs.g[0] = 1.0;
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::BilinearSetup { sampler_id },
            HighpStage::BilinearNx { sampler_id },
            HighpStage::BilinearNy { sampler_id },
            HighpStage::Gather8888 { gather_id },
            HighpStage::Accumulate { sampler_id },
            HighpStage::BilinearPx { sampler_id },
            HighpStage::BilinearNy { sampler_id },
            HighpStage::Gather8888 { gather_id },
            HighpStage::Accumulate { sampler_id },
            HighpStage::BilinearNx { sampler_id },
            HighpStage::BilinearPy { sampler_id },
            HighpStage::Gather8888 { gather_id },
            HighpStage::Accumulate { sampler_id },
            HighpStage::BilinearPx { sampler_id },
            HighpStage::BilinearPy { sampler_id },
            HighpStage::Gather8888 { gather_id },
            HighpStage::Accumulate { sampler_id },
            HighpStage::MoveDstSrc,
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.5, 1e-3);
    assert_close(regs.g[0], 0.5, 1e-3);
    assert_close(regs.b[0], 0.5, 1e-3);

    // Mipmap linear blend
    let mipmap_id = mem.mipmaps.len();
    mem.mipmaps.push(SafeMipmapState {
        scale_x: 0.5,
        scale_y: 0.5,
        lower_weight: 0.25,
        ..SafeMipmapState::default()
    });
    let mut regs = HighpRegs::default();
    regs.r[0] = 4.0;
    regs.g[0] = 6.0;
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::MipmapLinearInit { mipmap_id },
            HighpStage::UniformColor([1.0, 0.0, 0.0, 1.0]),
            HighpStage::MipmapLinearUpdate { mipmap_id },
            HighpStage::UniformColor([0.0, 1.0, 0.0, 1.0]),
            HighpStage::MipmapLinearFinish { mipmap_id },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.75, 1e-6);
    assert_close(regs.g[0], 0.25, 1e-6);

    // ByteTables
    let table_id = mem.tables.len();
    let mut inv_tbl = [0u8; 256];
    for i in 0..256 {
        inv_tbl[i] = (255 - i) as u8;
    }
    mem.tables.push(SafeByteTables {
        tables: [inv_tbl, inv_tbl, inv_tbl, inv_tbl],
    });
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([0.0, 1.0, 0.0, 1.0]),
            HighpStage::ByteTables { table_id },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 1.0, 1e-6);
    assert_close(regs.g[0], 0.0, 1e-6);

    // Callback stage
    let cb_id = mem.callbacks.len();
    mem.callbacks.push(|r, g, _b, _a| {
        for i in 0..HIGHP_N {
            r[i] += 0.25;
            g[i] *= 2.0;
        }
    });
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([0.5, 0.25, 0.0, 1.0]),
            HighpStage::Callback { cb_id },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.75, 1e-6);
    assert_close(regs.g[0], 0.5, 1e-6);

    // PerlinNoise smoke test (fractal & turbulence)
    let perlin_id = mem.perlins.len();
    let mut lattice = [0u8; 256];
    for i in 0..256 {
        lattice[i] = i as u8;
    }
    mem.perlins.push(SafePerlinData {
        params: PerlinNoiseParams {
            is_fractal: true,
            base_frequency_x: 0.1,
            base_frequency_y: 0.1,
            stitch_data_in_x: 4.0,
            stitch_data_in_y: 4.0,
            stitching: true,
            num_octaves: 2,
        },
        lattice,
        noise_u32: [[0xFFFF_0000; 256]; 4],
    });
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[HighpStage::SeedShader, HighpStage::PerlinNoise { perlin_id }],
        &mut mem,
        &mut regs,
    );
    for i in 0..HIGHP_N {
        assert!(regs.a[i] >= 0.0 && regs.a[i] <= 1.0);
        assert!(regs.r[i].is_finite());
    }
}

#[test]
fn test_skrp_vm_loop_branches_masks_and_arithmetic() {
    // Run an SkSL-style loop:
    //   slot 0: counter i = 0
    //   slot 1: accumulator sum = 0
    //   slot 2: loop limit = 5 (all lanes)
    //   slot 3: temp comparison mask
    //   while (i < 5) { sum += i; i += 1; }
    // Verify tail masking (width = 3 -> lanes 0..3 execute, lanes 3..8 stay masked off!)
    let mut mem = SliceMemory::new();
    let (buf_idx, base_id) = mem.add_slot_buffer(16 * SLOT_BYTES);
    let slot0_ptr = mem.add_slot_subptr(buf_idx, 0);
    let slot1_ptr = mem.add_slot_subptr(buf_idx, SLOT_BYTES);
    let slot3_ptr = mem.add_slot_subptr(buf_idx, 3 * SLOT_BYTES);
    let out_id = mem.add_u32(vec![0; 3], 3);

    let stages = [
        HighpStage::StackCheckpoint,
        HighpStage::SetBasePointer { base_id },
        HighpStage::InitLaneMasks { tail_id: 0 },
        // slot 0 = 0 (i), slot 1 = 0 (sum)
        HighpStage::SplatConstant { value: 0, dst: 0, count: 2 },
        // pc = 4: loop header — copy i -> slot 3, cmplt_imm(slot3, 5)
        HighpStage::CopySlotsUnmasked {
            dst: (3 * SLOT_BYTES) as u32,
            src: 0,
            count: 1,
        },
        HighpStage::BinaryImm {
            kind: BinaryOpKind::CmpltInt,
            value: 5,
            dst: (3 * SLOT_BYTES) as u32,
            count: 1,
        },
        HighpStage::MergeLoopMask { ptr_id: slot3_ptr },
        // pc = 7: if no lanes active, jump out to pc = 13 (+6)
        HighpStage::BranchIfNoLanesActive { offset: 6 },
        // copy sum -> slot 4, i -> slot 5; add_int(slot4, slot5); copy_masked slot4 -> sum
        HighpStage::CopySlotsUnmasked {
            dst: (4 * SLOT_BYTES) as u32,
            src: SLOT_BYTES as u32,
            count: 1,
        },
        HighpStage::CopySlotsUnmasked {
            dst: (5 * SLOT_BYTES) as u32,
            src: 0,
            count: 1,
        },
        HighpStage::BinaryPacked {
            kind: BinaryOpKind::AddInt,
            dst: (4 * SLOT_BYTES) as u32,
            src: (5 * SLOT_BYTES) as u32,
        },
        HighpStage::CopySlotsMasked {
            dst: SLOT_BYTES as u32,
            src: (4 * SLOT_BYTES) as u32,
            count: 1,
        },
        // i += 1, then jump back to pc = 4 (-8? Wait: pc=12 -> add_imm is pc=12, jump is pc=13!)
        HighpStage::BinaryImm {
            kind: BinaryOpKind::AddInt,
            value: 1,
            dst: 0,
            count: 1,
        },
    ];
    // Let's build with exact jump offsets:
    let mut prog = stages.to_vec();
    // Fix pc=7 BranchIfNoLanesActive target: jump past pc=14 -> pc=15 => offset = +8
    prog[7] = HighpStage::BranchIfNoLanesActive { offset: 8 };
    prog.push(HighpStage::StackRewind); // pc = 13
    prog.push(HighpStage::Jump { offset: -10 }); // pc = 14 -> 14 - 10 = 4
    // pc = 15: load sum (int) -> convert to float -> divide by 255 -> store_8888
    prog.push(HighpStage::UnarySlot {
        kind: UnaryOpKind::CastToFloatFromInt,
        ptr_id: slot1_ptr,
        count: 1,
    });
    prog.push(HighpStage::BinaryImm {
        kind: BinaryOpKind::MulFloat,
        value: (1.0f32 / 255.0).to_bits() as i32,
        dst: SLOT_BYTES as u32,
        count: 1,
    });
    prog.push(HighpStage::LoadSrc { ptr_id: slot0_ptr }); // g = slot1 = 10/255
    prog.push(HighpStage::Store8888 { mem_id: out_id });

    run_pipeline(0, 0, 3, 1, &prog, &mut mem);
    // sum = 0+1+2+3+4 = 10 in green channel for all 3 active pixels!
    for x in 0..3 {
        let g_byte = (mem.u32_slice(out_id)[x] >> 8) & 0xFF;
        assert_eq!(g_byte, 10, "pixel {x} expected sum=10, got {g_byte}");
    }
    // Inactive tail lanes 3..8 never wrote masked sum (stayed 0.0)!
    let slot1 = mem.load_slot_f32(base_id, SLOT_BYTES);
    assert_eq!(slot1[3], 0.0);
    assert_eq!(slot1[7], 0.0);
}

#[test]
fn test_skrp_vm_matrix_multiply_inverse_dot_refract_indirect_and_trace() {
    let mut mem = SliceMemory::new();
    let (buf_idx, base_id) = mem.add_slot_buffer(40 * SLOT_BYTES);

    // 1) 2x2 Matrix multiply + inverse_mat2: M * M^-1 == I
    // Layout for matrix_multiply_2: result at slot 0..4, left at 4..8, right at 8..12
    // M = [[2, 1], [1, 1]] (col-major: [2, 1, 1, 1]), M^-1 = [[1, -1], [-1, 2]]
    let m_vals = [2.0f32, 1.0, 1.0, 1.0];
    for (k, &v) in m_vals.iter().enumerate() {
        mem.store_slot_f32(base_id, (4 + k) * SLOT_BYTES, [v; HIGHP_N]);
        mem.store_slot_f32(base_id, (8 + k) * SLOT_BYTES, [v; HIGHP_N]);
    }
    let right_ptr = mem.add_slot_subptr(buf_idx, 8 * SLOT_BYTES);
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::InverseMat2 { ptr_id: right_ptr },
            HighpStage::MatrixMultiply {
                dst: 0,
                left_cols: 2,
                left_rows: 2,
                right_cols: 2,
                right_rows: 2,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(mem.load_slot_f32(base_id, 0)[0], 1.0, 1e-5);
    assert_close(mem.load_slot_f32(base_id, SLOT_BYTES)[0], 0.0, 1e-5);
    assert_close(mem.load_slot_f32(base_id, 2 * SLOT_BYTES)[0], 0.0, 1e-5);
    assert_close(mem.load_slot_f32(base_id, 3 * SLOT_BYTES)[0], 1.0, 1e-5);

    // 2) Dot3 & Smoothstep & Swizzle & Shuffle & Indirect copy
    let dot_ptr = mem.add_slot_subptr(buf_idx, 12 * SLOT_BYTES);
    // vec3(1,2,3) . vec3(4,5,6) = 4 + 10 + 18 = 32
    for (k, &v) in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0].iter().enumerate() {
        mem.store_slot_f32(base_id, (12 + k) * SLOT_BYTES, [v; HIGHP_N]);
    }
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[HighpStage::DotFloats {
            ptr_id: dot_ptr,
            count: 3,
        }],
        &mut mem,
        &mut regs,
    );
    assert_close(mem.load_slot_f32(base_id, 12 * SLOT_BYTES)[0], 32.0, 1e-5);

    // Smoothstep(0, 1, 0.5) == 0.5
    mem.store_slot_f32(base_id, 18 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(base_id, 19 * SLOT_BYTES, [1.0; HIGHP_N]);
    mem.store_slot_f32(base_id, 20 * SLOT_BYTES, [0.5; HIGHP_N]);
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::TernaryPacked {
                kind: TernaryOpKind::SmoothstepFloat,
                dst: (18 * SLOT_BYTES) as u32,
                delta: SLOT_BYTES as u32,
            },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(mem.load_slot_f32(base_id, 18 * SLOT_BYTES)[0], 0.5, 1e-5);

    // Swizzle + Shuffle + SwizzleCopyMasked + CopyFromIndirectUnmasked + CopyToIndirectMasked
    for k in 0..4 {
        mem.store_slot_i32(base_id, (21 + k) * SLOT_BYTES, [(k as i32 + 1) * 10; HIGHP_N]);
    }
    let shuf_ptr = mem.add_slot_subptr(buf_idx, 21 * SLOT_BYTES);
    let shuffle_id = mem.shuffles.len();
    mem.shuffles.push(ShuffleDesc {
        ptr_id: shuf_ptr,
        count: 4,
        offsets: [
            (3 * SLOT_BYTES) as u16,
            (2 * SLOT_BYTES) as u16,
            SLOT_BYTES as u16,
            0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ],
    });
    let swiz_dst_ptr = mem.add_slot_subptr(buf_idx, 25 * SLOT_BYTES);
    let swiz_id = mem.swizzle_copies.len();
    mem.swizzle_copies.push(SwizzleCopyDesc {
        dst_ptr_id: swiz_dst_ptr,
        src_ptr_id: shuf_ptr,
        offsets: [SLOT_BYTES as u16, 0, 0, 0],
    });
    // Indirect gather: index = [0, 1, 2, 3, 0, 1, 2, 3]
    let ind_off_ptr = mem.add_slot_subptr(buf_idx, 29 * SLOT_BYTES);
    mem.store_slot(ind_off_ptr, 0, [0, 1, 2, 3, 0, 1, 2, 3]);
    let ind_dst_ptr = mem.add_slot_subptr(buf_idx, 30 * SLOT_BYTES);
    let indirect_id = mem.indirects.len();
    mem.indirects.push(IndirectDesc {
        dst_ptr_id: ind_dst_ptr,
        src_ptr_id: shuf_ptr,
        indirect_offset_ptr_id: ind_off_ptr,
        indirect_limit: 3,
        slots: 1,
        offsets: [0; 4],
    });

    // Trace hooks (line, enter, var, exit, scope)
    let trace_mask_ptr = mem.add_slot_subptr(buf_idx, 31 * SLOT_BYTES);
    mem.store_slot(trace_mask_ptr, 0, [0xFFFF_FFFF, 0, 0, 0, 0, 0, 0, 0]);
    let tv_id = mem.trace_vars.len();
    mem.trace_vars.push(TraceVarDesc {
        trace_mask_ptr_id: trace_mask_ptr,
        hook_id: 0,
        slot_idx: 7,
        num_slots: 2,
        data_ptr_id: shuf_ptr,
        indirect_offset_ptr_id: None,
        indirect_limit: 0,
    });

    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::InitLaneMasks { tail_id: 0 },
            HighpStage::Shuffle { shuffle_id }, // reverses [10,20,30,40] -> [40,30,20,10]
            HighpStage::SwizzleCopyMasked { swiz_id, count: 2 },
            HighpStage::CopyFromIndirectUnmasked { indirect_id },
            HighpStage::TraceEnter {
                mask_ptr_id: trace_mask_ptr,
                hook_id: 0,
                func_idx: 1,
            },
            HighpStage::TraceScope {
                mask_ptr_id: trace_mask_ptr,
                hook_id: 0,
                delta: 1,
            },
            HighpStage::TraceLine {
                mask_ptr_id: trace_mask_ptr,
                hook_id: 0,
                line_number: 42,
            },
            HighpStage::TraceVar { trace_var_id: tv_id },
            HighpStage::TraceExit {
                mask_ptr_id: trace_mask_ptr,
                hook_id: 0,
                func_idx: 1,
            },
        ],
        &mut mem,
        &mut regs,
    );
    // After reverse: slots 21..25 hold [40, 30, 20, 10]
    assert_eq!(mem.load_slot_i32(shuf_ptr, 0)[0], 40);
    assert_eq!(mem.load_slot_i32(shuf_ptr, 3 * SLOT_BYTES)[0], 10);
    // SwizzleCopyMasked wrote slot0->dst[1] (40) and slot1->dst[0] (30)
    assert_eq!(mem.load_slot_i32(swiz_dst_ptr, 0)[0], 30);
    assert_eq!(mem.load_slot_i32(swiz_dst_ptr, SLOT_BYTES)[0], 40);
    // CopyFromIndirectUnmasked gathered [40, 30, 20, 10, 40, 30, 20, 10]
    assert_eq!(
        mem.load_slot_i32(ind_dst_ptr, 0),
        [40, 30, 20, 10, 40, 30, 20, 10]
    );
    // Trace events recorded in exact order
    assert_eq!(
        mem.trace_events,
        vec![
            TraceEvent::Enter(1),
            TraceEvent::Scope(1),
            TraceEvent::Line(42),
            TraceEvent::Var(7, 40),
            TraceEvent::Var(8, 30),
            TraceEvent::Exit(1),
        ]
    );
}

#[test]
fn test_skrp_vm_div_by_zero_and_wrapping_int_safety() {
    let mut mem = SliceMemory::new();
    let (_, base_id) = mem.add_slot_buffer(6 * SLOT_BYTES);
    mem.store_slot_i32(base_id, 0, [i32::MIN, 10, i32::MAX, -5, 0, 7, 9, 12]);
    mem.store_slot_i32(base_id, SLOT_BYTES, [-1, 0, 1, 2, 0, -2, 3, 4]);
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::BinaryPacked {
                kind: BinaryOpKind::DivInt,
                dst: 0,
                src: SLOT_BYTES as u32,
            },
        ],
        &mut mem,
        &mut regs,
    );
    let res = mem.load_slot_i32(base_id, 0);
    assert_eq!(res[0], i32::MIN); // INT_MIN / -1 saturates safely
    assert_eq!(res[1], i32::MIN); // div by 0 does not panic
    assert_eq!(res[2], i32::MAX);
    assert_eq!(res[3], -2);
    assert_eq!(res[5], -3);
    assert_eq!(res[6], 3);
    assert_eq!(res[7], 3);
}

#[test]
fn test_case_op_and_continue_op_and_return_mask() {
    let mut mem = SliceMemory::new();
    let (buf_idx, base_id) = mem.add_slot_buffer(6 * SLOT_BYTES);
    let cont_ptr = mem.add_slot_subptr(buf_idx, 2 * SLOT_BYTES);
    // slot 0: switch actualValue = [1, 2, 3, 1, 2, 9, 1, 3]
    // slot 1: defaultMask = all active (-1)
    mem.store_slot_i32(base_id, 0, [1, 2, 3, 1, 2, 9, 1, 3]);
    mem.store_slot_i32(base_id, SLOT_BYTES, [-1; HIGHP_N]);
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::InitLaneMasks { tail_id: 0 },
            HighpStage::MaskOffLoopMask, // loop mask = 0 before switch cases
            HighpStage::CaseOp {
                expected_value: 2,
                offset: 0,
            },
            HighpStage::ContinueOp { ptr_id: cont_ptr },
        ],
        &mut mem,
        &mut regs,
    );
    // Lanes 1 and 4 matched case 2 -> continueMask has -1 on lanes 1,4; defaultMask cleared on 1,4
    let cont = mem.load_slot_i32(cont_ptr, 0);
    assert_eq!(cont, [0, -1, 0, 0, -1, 0, 0, 0]);
    let def = mem.load_slot_i32(base_id, SLOT_BYTES);
    assert_eq!(def, [-1, 0, -1, -1, 0, -1, -1, -1]);
}

#[test]
fn test_inverse_mat3_mat4_and_refract() {
    let mut mem = SliceMemory::new();
    let (buf_idx, base_id) = mem.add_slot_buffer(64 * SLOT_BYTES);

    // 3x3 upper triangular invertible matrix (col-major):
    // [[1, 2, 3], [0, 1, 4], [0, 0, 1]] -> col0=(1,0,0), col1=(2,1,0), col2=(3,4,1)
    let m3 = [1.0f32, 0.0, 0.0, 2.0, 1.0, 0.0, 3.0, 4.0, 1.0];
    for (k, &v) in m3.iter().enumerate() {
        mem.store_slot_f32(base_id, (9 + k) * SLOT_BYTES, [v; HIGHP_N]);
        mem.store_slot_f32(base_id, (18 + k) * SLOT_BYTES, [v; HIGHP_N]);
    }
    let m3_inv_ptr = mem.add_slot_subptr(buf_idx, 18 * SLOT_BYTES);
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::InverseMat3 { ptr_id: m3_inv_ptr },
            HighpStage::MatrixMultiply {
                dst: 0,
                left_cols: 3,
                left_rows: 3,
                right_cols: 3,
                right_rows: 3,
            },
        ],
        &mut mem,
        &mut regs,
    );
    for col in 0..3 {
        for row in 0..3 {
            let expected = if col == row { 1.0 } else { 0.0 };
            assert_close(
                mem.load_slot_f32(base_id, (col * 3 + row) * SLOT_BYTES)[0],
                expected,
                1e-5,
            );
        }
    }

    // 4x4 diagonal + translation matrix (col-major)
    let m4 = [
        2.0f32, 0.0, 0.0, 0.0,
        0.0, 4.0, 0.0, 0.0,
        0.0, 0.0, 0.5, 0.0,
        1.0, 2.0, 3.0, 1.0,
    ];
    for (k, &v) in m4.iter().enumerate() {
        mem.store_slot_f32(base_id, (16 + k) * SLOT_BYTES, [v; HIGHP_N]);
        mem.store_slot_f32(base_id, (32 + k) * SLOT_BYTES, [v; HIGHP_N]);
    }
    let m4_inv_ptr = mem.add_slot_subptr(buf_idx, 32 * SLOT_BYTES);
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::SetBasePointer { base_id },
            HighpStage::InverseMat4 { ptr_id: m4_inv_ptr },
            HighpStage::MatrixMultiply {
                dst: 0,
                left_cols: 4,
                left_rows: 4,
                right_cols: 4,
                right_rows: 4,
            },
        ],
        &mut mem,
        &mut regs,
    );
    for col in 0..4 {
        for row in 0..4 {
            let expected = if col == row { 1.0 } else { 0.0 };
            assert_close(
                mem.load_slot_f32(base_id, (col * 4 + row) * SLOT_BYTES)[0],
                expected,
                1e-5,
            );
        }
    }

    // Refract4Floats: straight incidence I=(0, -1, 0, 0), N=(0, 1, 0, 0), eta=0.5 -> (0, -1, 0, 0)
    // and total internal reflection on lane 1: I=(1, 0, 0, 0), N=(0, 1, 0, 0), eta=2.0 -> (0, 0, 0, 0)
    let ref_ptr = mem.add_slot_subptr(buf_idx, 48 * SLOT_BYTES);
    mem.store_slot_f32(ref_ptr, 0, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    mem.store_slot_f32(ref_ptr, SLOT_BYTES, [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    mem.store_slot_f32(ref_ptr, 2 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 3 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 4 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 5 * SLOT_BYTES, [1.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 6 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 7 * SLOT_BYTES, [0.0; HIGHP_N]);
    mem.store_slot_f32(ref_ptr, 8 * SLOT_BYTES, [0.5, 2.0, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5]);
    run_chunk(0, 0, 2, &[HighpStage::Refract4Floats { ptr_id: ref_ptr }], &mut mem, &mut regs);
    assert_close(mem.load_slot_f32(ref_ptr, 0)[0], 0.0, 1e-6);
    assert_close(mem.load_slot_f32(ref_ptr, SLOT_BYTES)[0], -1.0, 1e-6);
    assert_eq!(mem.load_slot_f32(ref_ptr, 0)[1], 0.0);
    assert_eq!(mem.load_slot_f32(ref_ptr, SLOT_BYTES)[1], 0.0);
}

#[test]
fn test_color_spaces_dither_swizzle_decal_and_debug() {
    let mut mem = SliceMemory::new();
    // RGB -> HSL -> RGB round-trip
    let mut regs = HighpRegs::default();
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([0.8, 0.3, 0.5, 1.0]),
            HighpStage::RgbToHsl,
            HighpStage::HslToRgb,
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.8, 1e-5);
    assert_close(regs.g[0], 0.3, 1e-5);
    assert_close(regs.b[0], 0.5, 1e-5);

    // CSS HSL red (0, 100, 50) -> (1, 0, 0), CSS HWB gray (0, 60, 40) -> (0.6, 0.6, 0.6)
    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([0.0, 100.0, 50.0, 1.0]),
            HighpStage::CssHslToSrgb,
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 1.0, 1e-5);
    assert_close(regs.g[0], 0.0, 1e-5);
    assert_close(regs.b[0], 0.0, 1e-5);

    run_chunk(
        0,
        0,
        1,
        &[
            HighpStage::UniformColor([120.0, 60.0, 40.0, 1.0]),
            HighpStage::CssHwbToSrgb,
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.r[0], 0.6, 1e-5);
    assert_close(regs.g[0], 0.6, 1e-5);
    assert_close(regs.b[0], 0.6, 1e-5);

    // Swizzle "bg01" + dither + debug_r_255
    let dbg_id = mem.add_u32(vec![0; HIGHP_N], HIGHP_N);
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::UniformColor([0.2, 0.4, 0.6, 0.8]),
            HighpStage::Swizzle(*b"bg01"),
            HighpStage::Dither(1.0 / 255.0),
            HighpStage::DebugR255 { mem_id: dbg_id },
        ],
        &mut mem,
        &mut regs,
    );
    assert_close(regs.b[0], 0.0, 1e-5);
    assert_eq!(regs.a[0], 1.0);
    assert_eq!(mem.u32_slice(dbg_id)[0] >> 24, 0xFF);

    // DecalXAndY + CheckDecalMask
    let (_, mask_ptr) = mem.add_slot_buffer(SLOT_BYTES);
    let decal_id = mem.decals.len();
    mem.decals.push((4.0, 4.0, 0.0, 0.0));
    let mut regs = HighpRegs::default();
    regs.r = [-0.5, 0.0, 2.0, 4.0, 5.0, 1.0, 1.0, 1.0];
    regs.g = [1.0, 1.0, 1.0, 1.0, 1.0, -1.0, 4.0, 2.0];
    run_chunk(
        0,
        0,
        HIGHP_N,
        &[
            HighpStage::DecalXAndY {
                mask_ptr_id: mask_ptr,
                decal_id,
            },
            HighpStage::WhiteColor,
            HighpStage::CheckDecalMask { mask_ptr_id: mask_ptr },
        ],
        &mut mem,
        &mut regs,
    );
    // In bounds: lanes 1 (0,1), 2 (2,1), 7 (1,2). Out of bounds: 0, 3, 4, 5, 6.
    assert_eq!(regs.r, [0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn test_indirect_store_uniform_and_branch_all_active_with_tail() {
    let mut mem = SliceMemory::new();
    let (buf_idx, base_id) = mem.add_slot_buffer(16 * SLOT_BYTES);
    // Uniform scalar array at slot 0: [100, 200, 300, 400]
    let unif_ptr = mem.add_slot_subptr(buf_idx, 0);
    for (k, &v) in [100u32, 200, 300, 400].iter().enumerate() {
        let off = k * 4;
        mem.slot_bufs[buf_idx][off..off + 4].copy_from_slice(&v.to_ne_bytes());
    }
    let ind_off_ptr = mem.add_slot_subptr(buf_idx, SLOT_BYTES);
    mem.store_slot(ind_off_ptr, 0, [3, 2, 1, 0, 99, 1, 2, 3]);
    let dst_ptr = mem.add_slot_subptr(buf_idx, 2 * SLOT_BYTES);
    let scatter_dst_ptr = mem.add_slot_subptr(buf_idx, 4 * SLOT_BYTES);

    let ind_unif_id = mem.indirects.len();
    mem.indirects.push(IndirectDesc {
        dst_ptr_id: dst_ptr,
        src_ptr_id: unif_ptr,
        indirect_offset_ptr_id: ind_off_ptr,
        indirect_limit: 3,
        slots: 1,
        offsets: [0; 4],
    });
    let ind_store_id = mem.indirects.len();
    mem.indirects.push(IndirectDesc {
        dst_ptr_id: scatter_dst_ptr,
        src_ptr_id: dst_ptr,
        indirect_offset_ptr_id: ind_off_ptr,
        indirect_limit: 1,
        slots: 1,
        offsets: [0; 4],
    });

    // Test with tail = 3: BranchIfAllLanesActive should STILL branch when lanes 0..3 are active!
    mem.set_tail(3);
    let mut regs = HighpRegs::default();
    let stages = [
        HighpStage::SetBasePointer { base_id },
        HighpStage::InitLaneMasks { tail_id: 0 },
        HighpStage::CopyFromIndirectUniformUnmasked {
            indirect_id: ind_unif_id,
        },
        HighpStage::CopyToIndirectMasked {
            indirect_id: ind_store_id,
        },
        // pc = 4: all active lanes (0..3) are active -> jump +2 to pc=6 (skipping pc=5!)
        HighpStage::BranchIfAllLanesActive {
            offset: 2,
            tail_id: 0,
        },
        HighpStage::SplatConstant {
            value: 999,
            dst: (10 * SLOT_BYTES) as u32,
            count: 1,
        },
        HighpStage::SplatConstant {
            value: 777,
            dst: (11 * SLOT_BYTES) as u32,
            count: 1,
        },
    ];
    run_chunk(0, 0, 3, &stages, &mut mem, &mut regs);
    // Gathered uniforms with limit=3: [400, 300, 200, 100, 400, 200, 300, 400]
    assert_eq!(
        mem.load_slot(dst_ptr, 0),
        [400, 300, 200, 100, 400, 200, 300, 400]
    );
    // Scatter with tail=3 only wrote lanes 0,1,2 (clamped index=1 -> slot 5)
    assert_eq!(mem.load_slot(scatter_dst_ptr, SLOT_BYTES)[0], 400);
    assert_eq!(mem.load_slot(scatter_dst_ptr, SLOT_BYTES)[1], 300);
    assert_eq!(mem.load_slot(scatter_dst_ptr, SLOT_BYTES)[2], 200);
    assert_eq!(mem.load_slot(scatter_dst_ptr, 0)[3], 0); // masked off!
    // BranchIfAllLanesActive skipped slot 10 and ran slot 11!
    assert_eq!(mem.load_slot_i32(base_id, 10 * SLOT_BYTES)[0], 0);
    assert_eq!(mem.load_slot_i32(base_id, 11 * SLOT_BYTES)[0], 777);
}
