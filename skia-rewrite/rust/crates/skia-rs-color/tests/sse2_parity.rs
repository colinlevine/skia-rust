//! Bit-exactness parity test for `hsv_to_color_sse2` vs `hsv_to_color`.

#[cfg(target_arch = "x86_64")]
#[test]
fn hsv_to_color_sse2_bit_exact() {
    use skia_rs_color::color::{color_set_argb, hsv_to_color, hsv_to_color_sse2, rgb_to_hsv};
    use skia_rs_geometry::SK_SCALAR_NEARLY_ZERO;

    let mut vals: Vec<u32> = (0..=255).step_by(5).collect();
    vals.extend_from_slice(&[1, 2, 127, 128, 253, 254, 255]);
    vals.sort_unstable();
    vals.dedup();
    for &r in &vals {
        for &g in &vals {
            for &b in &vals {
                let hsv = rgb_to_hsv(r, g, b);
                let c_sse2 = unsafe { hsv_to_color_sse2(0xFF, hsv) };
                assert_eq!(c_sse2, hsv_to_color(0xFF, hsv));
                assert_eq!(c_sse2, color_set_argb(0xFF, r, g, b));
            }
        }
    }

    let edge_h = [
        -10.0_f32,
        -0.0_f32,
        0.0,
        59.999996,
        60.0,
        120.0,
        180.0,
        240.0,
        300.0,
        f32::from_bits(360.0_f32.to_bits() - 1),
        360.0,
        720.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
    ];
    let edge_sv = [-1.0_f32, 0.0, 1e-5, SK_SCALAR_NEARLY_ZERO, 0.5, 1.0, 2.0, f32::NAN];
    for &h in &edge_h {
        for &s in &edge_sv {
            for &v in &edge_sv {
                let got = unsafe { hsv_to_color_sse2(0x80, [h, s, v]) };
                let expected = hsv_to_color(0x80, [h, s, v]);
                assert_eq!(got, expected, "edge mismatch for hsv=({h}, {s}, {v})");
            }
        }
    }
}
