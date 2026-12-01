//! Safe Rust port of `src/gpu/ganesh/effects/GrYUVtoRGBEffect.cpp`.

use std::fmt::Write;
use skia_rs_color::yuv_math::{color_matrix_rgb2yuv, color_matrix_yuv2rgb, YUV_CS_IDENTITY};

use crate::texture_effect::{FilterMode, WrapMode};

/// Matches `SkYUVAInfo::YUVALocation` (`fPlane`, `fChannel`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct YuvaLocation {
    pub plane: i32,
    pub channel: u8, // 0=R, 1=G, 2=B, 3=A
}

/// Exact port of `border_colors` in `GrYUVtoRGBEffect.cpp`.
pub fn compute_border_colors(
    yuv_color_space: i32,
    locations: [YuvaLocation; 4],
) -> [[f32; 4]; 4] {
    let mut m = [0.0f32; 20];
    color_matrix_rgb2yuv(yuv_color_space, &mut m, false);
    let mut plane_borders = [[0.0f32; 4]; 4];
    for (i, loc) in locations.iter().enumerate() {
        if loc.plane == -1 {
            return plane_borders;
        }
        let plane = loc.plane as usize;
        let ch = loc.channel as usize;
        if plane < 4 && ch < 4 {
            plane_borders[plane][ch] = m[i * 5 + 4];
        }
    }
    plane_borders
}

/// Per-plane sampling plan computed by `GrYUVtoRGBEffect::Make`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlaneSetup {
    pub use_subset: bool,
    pub make_linear_with_snap: bool,
    pub scale_x: f32,
    pub scale_y: f32,
    pub plane_subset: [f32; 4],
    pub plane_domain: [f32; 4],
    pub has_domain: bool,
    pub snap_x: bool,
    pub snap_y: bool,
}

/// Computes the per-plane subset/domain/scale/snap plan matching `GrYUVtoRGBEffect::Make`.
#[allow(clippy::too_many_arguments)]
pub fn compute_plane_setup(
    image_w: i32,
    image_h: i32,
    view_w: i32,
    view_h: i32,
    ssx: i32,
    ssy: i32,
    wrap_x: WrapMode,
    wrap_y: WrapMode,
    filter: FilterMode,
    packed_yuyv: bool,
    subset: Option<[f32; 4]>,
    domain: Option<[f32; 4]>,
) -> PlaneSetup {
    let mut use_subset = subset.is_some() && !packed_yuyv;
    let mut plane_subset = [0.0f32; 4];
    let mut plane_domain = [0.0f32; 4];
    let mut make_linear_with_snap = false;
    let mut snap_x = false;
    let mut snap_y = false;
    let mut scale_x = 1.0f32;
    let mut scale_y = 1.0f32;

    if (ssx > 1 || ssy > 1) && !packed_yuyv {
        scale_x = 1.0 / (ssx as f32);
        scale_y = 1.0 / (ssy as f32);
        if let Some(sub) = subset {
            plane_subset = [
                sub[0] * scale_x,
                sub[1] * scale_y,
                sub[2] * scale_x,
                sub[3] * scale_y,
            ];
        } else {
            plane_subset = [0.0, 0.0, view_w as f32, view_h as f32];
        }
        if let Some(dom) = domain {
            plane_domain = [
                dom[0] * scale_x,
                dom[1] * scale_y,
                dom[2] * scale_x,
                dom[3] * scale_y,
            ];
        }
        if wrap_x != WrapMode::Clamp {
            let dx = ssx * view_w - image_w;
            let max_right = (view_w as f32) - (dx as f32) * scale_x;
            if plane_subset[2] > max_right {
                plane_subset[2] = max_right;
                use_subset = true;
            }
        }
        if wrap_y != WrapMode::Clamp {
            let dy = ssy * view_h - image_h;
            let max_bottom = (view_h as f32) - (dy as f32) * scale_y;
            if plane_subset[3] > max_bottom {
                plane_subset[3] = max_bottom;
                use_subset = true;
            }
        }
        if filter == FilterMode::Nearest {
            snap_x = ssx != 1;
            snap_y = ssy != 1;
            make_linear_with_snap = snap_x || snap_y;
            if domain.is_some() {
                plane_domain = [
                    plane_domain[0].floor() + 0.5,
                    plane_domain[1].floor() + 0.5,
                    plane_domain[2].floor() + 0.5,
                    plane_domain[3].floor() + 0.5,
                ];
            }
        }
    } else {
        if let Some(sub) = subset {
            plane_subset = sub;
        }
        if let Some(dom) = domain {
            plane_domain = dom;
        }
    }

    PlaneSetup {
        use_subset,
        make_linear_with_snap,
        scale_x,
        scale_y,
        plane_subset,
        plane_domain,
        has_domain: domain.is_some(),
        snap_x,
        snap_y,
    }
}

/// Exact port of `GrYUVtoRGBEffect::onAddToKey`.
pub fn pack_key(
    locations: [YuvaLocation; 4],
    yuv_color_space: i32,
    snap: [bool; 2],
    packed_yuyv: bool,
    packed_wrap_modes: [WrapMode; 2],
) -> u32 {
    let mut packed = 0u32;
    let mut i = 0u32;
    for loc in locations {
        if loc.plane < 0 {
            continue;
        }
        let plane = (loc.plane as u32) & 0x3;
        let chann = (loc.channel as u32) & 0x3;
        packed |= (plane | (chann << 2)) << (i * 4);
        i += 1;
    }
    if yuv_color_space == YUV_CS_IDENTITY {
        packed |= 1 << 16;
    }
    if snap[0] {
        packed |= 1 << 17;
    }
    if snap[1] {
        packed |= 1 << 18;
    }
    if packed_yuyv {
        packed |= 1 << 19;
        packed |= (packed_wrap_modes[0] as u32) << 20;
        packed |= (packed_wrap_modes[1] as u32) << 22;
    }
    packed
}

/// Exact port of `GrYUVtoRGBEffect::Impl::onSetData` color space matrix + translate calculation.
pub fn compute_color_space_uniforms(yuv_color_space: i32) -> ([f32; 9], [f32; 3]) {
    let mut yuv_m = [0.0f32; 20];
    color_matrix_yuv2rgb(yuv_color_space, &mut yuv_m, false);
    let mtx = [
        yuv_m[0], yuv_m[1], yuv_m[2],
        yuv_m[5], yuv_m[6], yuv_m[7],
        yuv_m[10], yuv_m[11], yuv_m[12],
    ];
    let translate = [yuv_m[4], yuv_m[9], yuv_m[14]];
    (mtx, translate)
}

/// Exact port of `GrYUVtoRGBEffect::Impl::onSetData` packed plane 3x3 matrix extraction from SkMatrix.
#[inline]
pub fn extract_packed_plane_matrix(sk_matrix_9: &[f32; 9]) -> [f32; 9] {
    [
        sk_matrix_9[0], sk_matrix_9[1], sk_matrix_9[2],
        sk_matrix_9[3], sk_matrix_9[4], sk_matrix_9[5],
        0.0, 0.0, 1.0,
    ]
}

/// Exact port of `GrYUVtoRGBEffect::onDumpInfo`.
pub fn format_dump_info(
    locations: [YuvaLocation; 4],
    yuv_color_space: i32,
    snap: [bool; 2],
) -> String {
    let mut s = String::from("(");
    for (i, loc) in locations.iter().enumerate() {
        let _ = write!(s, "Locations[{i}]={} {}, ", loc.plane, loc.channel);
    }
    let _ = write!(
        s,
        "YUVColorSpace={yuv_color_space}, snap=({}, {}))",
        snap[0] as i32, snap[1] as i32
    );
    s
}

/// Generates the exact SkSL/GLSL code for `GrYUVtoRGBEffect::Impl::emitCode`.
#[allow(clippy::too_many_arguments)]
pub fn emit_yuv_to_rgb_code<F>(
    num_planes: usize,
    locations: [YuvaLocation; 4],
    yuv_color_space: i32,
    snap: [bool; 2],
    packed_yuyv: bool,
    packed_wrap_modes: [WrapMode; 2],
    sample_coord: &str,
    packed_subset_name: Option<&str>,
    packed_plane_matrix_name: Option<&str>,
    color_space_matrix_name: Option<&str>,
    color_space_translate_name: Option<&str>,
    mut invoke_child: F,
) -> String
where
    F: FnMut(usize, &str) -> String,
{
    let mut code = String::with_capacity(1024);

    let sample_coords: &str = if snap[0] || snap[1] {
        let _ = write!(code, "float2 snappedCoords = {sample_coord};");
        if snap[0] {
            code.push_str("snappedCoords.x = floor(snappedCoords.x) + 0.5;");
        }
        if snap[1] {
            code.push_str("snappedCoords.y = floor(snappedCoords.y) + 0.5;");
        }
        "snappedCoords"
    } else {
        ""
    };

    code.push_str("half4 color;");
    let has_alpha = locations[3].plane >= 0;

    if packed_yuyv {
        let subset_name = packed_subset_name.unwrap_or("");
        let _ = write!(code, "float2 tiledCoord = {sample_coord};");
        let emit_tile = |out: &mut String, mode: WrapMode, coord: &str, start: &str, stop: &str| {
            match mode {
                WrapMode::Clamp | WrapMode::ClampToBorder => {}
                WrapMode::Repeat => {
                    let _ = write!(
                        out,
                        "tiledCoord.{coord} = mod(tiledCoord.{coord} - {subset_name}.{start}, {subset_name}.{stop} - {subset_name}.{start}) + {subset_name}.{start};"
                    );
                }
                WrapMode::MirrorRepeat => {
                    let _ = write!(
                        out,
                        "{{float w = {subset_name}.{stop} - {subset_name}.{start};float w2 = 2 * w;float m = mod(tiledCoord.{coord} - {subset_name}.{start}, w2);tiledCoord.{coord} = mix(m, w2 - m, step(w, m)) + {subset_name}.{start};}}"
                    );
                }
            }
        };
        emit_tile(&mut code, packed_wrap_modes[0], "x", "x", "z");
        emit_tile(&mut code, packed_wrap_modes[1], "y", "y", "w");
        let _ = write!(
            code,
            "tiledCoord = clamp(tiledCoord, floor({subset_name}.xy) + 0.5, ceil({subset_name}.zw) - 0.5);"
        );
        let mat_name = packed_plane_matrix_name.unwrap_or("");
        let _ = write!(
            code,
            "float2 planeCoord = (float3(tiledCoord, 1.0) * {mat_name}).xy;"
        );
        code.push_str("float pixelIdx = floor(planeCoord.x);");
        code.push_str("bool odd = mod(pixelIdx, 2.0) > 0.5;");
        code.push_str(
            "float2 texelCenter = float2(floor(pixelIdx * 0.5) + 0.5, floor(planeCoord.y) + 0.5);",
        );
        let child0 = invoke_child(0, "texelCenter");
        let _ = write!(code, "half4 s0 = {child0};");
        code.push_str("color.r = odd ? s0.b : s0.r;");
        code.push_str("color.g = s0.g;");
        code.push_str("color.b = s0.a;");
        code.push_str("color.a = 1.0;");
    } else {
        const RGBA: [char; 4] = ['r', 'g', 'b', 'a'];
        let loc_count = if has_alpha { 4 } else { 3 };
        for plane_idx in 0..num_planes {
            let mut color_channel = String::new();
            let mut plane_channel = String::new();
            for (loc_idx, loc) in locations.iter().enumerate().take(loc_count) {
                if loc.plane == (plane_idx as i32) {
                    color_channel.push(RGBA[loc_idx]);
                    let ch = (loc.channel as usize).min(3);
                    plane_channel.push(RGBA[ch]);
                }
            }
            if !color_channel.is_empty() {
                let child = invoke_child(plane_idx, sample_coords);
                let _ = write!(code, "color.{color_channel} = ({child}).{plane_channel};");
            }
        }
        if !has_alpha {
            code.push_str("color.a = 1;");
        }
    }

    if yuv_color_space != YUV_CS_IDENTITY {
        let m_name = color_space_matrix_name.unwrap_or("");
        let t_name = color_space_translate_name.unwrap_or("");
        let _ = write!(code, "color.rgb = saturate(color.rgb * {m_name} + {t_name});");
    }
    if has_alpha {
        code.push_str("color.rgb *= color.a;");
    }
    code.push_str("return color;");
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_color::yuv_math::YUV_CS_REC601_8BIT_LIMITED;

    #[test]
    fn yuv_key_and_uniforms() {
        let locs = [
            YuvaLocation { plane: 0, channel: 0 },
            YuvaLocation { plane: 1, channel: 0 },
            YuvaLocation { plane: 2, channel: 0 },
            YuvaLocation { plane: -1, channel: 0 },
        ];
        let k = pack_key(locs, YUV_CS_REC601_8BIT_LIMITED, [true, false], false, [WrapMode::Clamp; 2]);
        assert_eq!(k & 0xF, 0);
        assert_eq!((k >> 4) & 0xF, 1);
        assert_eq!((k >> 8) & 0xF, 2);
        assert_ne!(k & (1 << 17), 0);
        assert_eq!(k & (1 << 18), 0);

        let (mtx, tr) = compute_color_space_uniforms(YUV_CS_REC601_8BIT_LIMITED);
        assert!(mtx[0] > 1.0); // Limited-range Y scale ~ 1.164
        assert!(tr[0].is_finite());
    }

    #[test]
    fn yuv_packed_yuyv_codegen() {
        let locs = [
            YuvaLocation { plane: 0, channel: 0 },
            YuvaLocation { plane: 0, channel: 1 },
            YuvaLocation { plane: 0, channel: 3 },
            YuvaLocation { plane: -1, channel: 0 },
        ];
        let code = emit_yuv_to_rgb_code(
            1,
            locs,
            YUV_CS_REC601_8BIT_LIMITED,
            [false, false],
            true,
            [WrapMode::Repeat, WrapMode::MirrorRepeat],
            "p",
            Some("uSub"),
            Some("uMat"),
            Some("uCM"),
            Some("uCT"),
            |i, c| format!("child{i}({c})"),
        );
        assert!(code.contains("pixelIdx"));
        assert!(code.contains("odd ? s0.b : s0.r"));
        assert!(code.contains("saturate(color.rgb * uCM + uCT)"));
    }

    #[test]
    fn yuv_plane_setup_subsampling_snap() {
        let ps = compute_plane_setup(
            101,
            101,
            51,
            51,
            2,
            2,
            WrapMode::Repeat,
            WrapMode::Repeat,
            FilterMode::Nearest,
            false,
            None,
            Some([1.0, 2.0, 10.0, 20.0]),
        );
        assert!(ps.use_subset);
        assert!(ps.make_linear_with_snap);
        assert!(ps.snap_x && ps.snap_y);
        assert!((ps.plane_subset[2] - 50.5).abs() < 1e-5);
    }
}
