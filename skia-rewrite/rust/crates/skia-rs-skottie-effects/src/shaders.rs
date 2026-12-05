//! RuntimeEffect / SkSL shader source constants and uniform/matrix computations.
//!
//! Covers:
//! - `BulgeEffect.cpp`
//! - `DisplacementMapEffect.cpp`
//! - `FractalNoiseEffect.cpp`
//! - `SphereEffect.cpp`
//! - `SkSLEffect.cpp`

use crate::math::{
    mat3_identity, mat3_mul, mat3_rotate_deg, mat3_scale, mat3_translate, rot3_axis,
    sk_degrees_to_radians, sk_float_round, sk_scalar_nearly_zero, sk_scalar_round_to_int,
    sk_tpin, SkRandom, SK_LUM_COEFF_B, SK_LUM_COEFF_G, SK_LUM_COEFF_R, SK_SCALAR_MAX,
    SK_SCALAR_PI,
};

// ============================================================================
// 1. BulgeEffect.cpp
// ============================================================================

pub const BULGE_DISPLACEMENT_SKSL: &str = concat!(
    "uniform shader u_layer;",
    "uniform float2 u_center;",
    "uniform float2 u_radius;",
    "uniform float2 u_radius_inv;",
    "uniform float u_h;",
    "uniform float u_rcpR;",
    "uniform float u_rcpAsinInvR;",
    "uniform float u_selector;",
    "float2 displace_sph(float2 v) {",
    "float arc_ratio = asin(length(v)*u_rcpR)*u_rcpAsinInvR;",
    "return normalize(v)*arc_ratio - v;",
    "}",
    "float2 displace_exp(float2 v) {",
    "return v*pow(dot(v,v),u_h) - v;",
    "}",
    "half2 displace(float2 v) {",
    "float t = dot(v, v);",
    "if (t >= 1) {",
    "return v;",
    "}",
    "float2 d = displace_sph(v) + displace_exp(v);",
    "return v + (d * u_selector);",
    "}",
    "half4 main(float2 xy) {",
    "xy = (xy - u_center)*u_radius_inv;",
    "xy = displace(xy);",
    "xy = xy*u_radius + u_center;",
    "return u_layer.eval(xy);",
    "}",
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BulgeUniforms {
    pub active: bool,
    pub center: [f32; 2],
    pub radius: [f32; 2],
    pub radius_inv: [f32; 2],
    pub h: f32,
    pub rcp_r: f32,
    pub rcp_asin_inv_r: f32,
    pub selector: f32,
}

pub fn compute_bulge_uniforms(center: [f32; 2], radius: [f32; 2], height: f32) -> BulgeUniforms {
    if height == 0.0 {
        return BulgeUniforms {
            active: false,
            center,
            radius,
            radius_inv: [0.0; 2],
            h: 0.0,
            rcp_r: 0.0,
            rcp_asin_inv_r: 0.0,
            selector: 0.0,
        };
    }

    let adj_height = height.abs() / 4.0f32;
    // Match C++ BulgeEffect.cpp: unqualified `sqrt(adjHeight)` calls `::sqrt(double)` and
    // `std::pow(adjHeight, 3)` promotes `(float, int)` to `double`.
    let r = ((((1.0f32 + adj_height) / 2.0f32) as f64) / (adj_height as f64).sqrt()) as f32;
    let h = ((adj_height as f64).powi(3) * (1.3f32 as f64)) as f32;
    let rcp_r = 1.0f32 / r;

    BulgeUniforms {
        active: true,
        center,
        radius,
        radius_inv: [1.0f32 / radius[0], 1.0f32 / radius[1]],
        h,
        rcp_r,
        rcp_asin_inv_r: 1.0f32 / rcp_r.asin(),
        selector: if height > 0.0 { 1.0f32 } else { -1.0f32 },
    }
}

// ============================================================================
// 2. DisplacementMapEffect.cpp
// ============================================================================

pub const DISPLACEMENT_SKSL: &str = concat!(
    "uniform shader child;",
    "uniform shader displ;",
    "uniform half4x4 selector_matrix;",
    "uniform half4   selector_offset;",
    "half4 main(float2 xy) {",
    "half4 d = displ.eval(xy);",
    "d = selector_matrix*unpremul(d) + selector_offset;",
    "return child.eval(xy + d.xy*d.zw);",
    "}",
);

#[derive(Clone, Copy, Debug)]
struct SelectorCoeffs {
    dr: f32,
    dg: f32,
    db: f32,
    da: f32,
    d_offset: f32,
    c_scale: f32,
    c_offset: f32,
}

const DISPLACEMENT_SELECTOR_COEFFS: [SelectorCoeffs; 11] = [
    SelectorCoeffs { dr: 1.0, dg: 0.0, db: 0.0, da: 0.0, d_offset: 0.0, c_scale: 1.0, c_offset: 0.0 }, // kR
    SelectorCoeffs { dr: 0.0, dg: 1.0, db: 0.0, da: 0.0, d_offset: 0.0, c_scale: 1.0, c_offset: 0.0 }, // kG
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 1.0, da: 0.0, d_offset: 0.0, c_scale: 1.0, c_offset: 0.0 }, // kB
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 0.0, da: 1.0, d_offset: 0.0, c_scale: 0.0, c_offset: 1.0 }, // kA
    SelectorCoeffs {
        dr: SK_LUM_COEFF_R,
        dg: SK_LUM_COEFF_G,
        db: SK_LUM_COEFF_B,
        da: 0.0,
        d_offset: 0.0,
        c_scale: 1.0,
        c_offset: 0.0,
    }, // kLuminance
    SelectorCoeffs { dr: 1.0, dg: 0.0, db: 0.0, da: 0.0, d_offset: 0.0, c_scale: 0.0, c_offset: 1.0 }, // kHue
    SelectorCoeffs { dr: 0.0, dg: 1.0, db: 0.0, da: 0.0, d_offset: 0.0, c_scale: 0.0, c_offset: 1.0 }, // kLightness
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 1.0, da: 0.0, d_offset: 0.0, c_scale: 0.0, c_offset: 1.0 }, // kSaturation
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 0.0, da: 0.0, d_offset: 1.0, c_scale: 0.0, c_offset: 1.0 }, // kFull
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 0.0, da: 0.0, d_offset: 0.5, c_scale: 0.0, c_offset: 1.0 }, // kHalf
    SelectorCoeffs { dr: 0.0, dg: 0.0, db: 0.0, da: 0.0, d_offset: 0.0, c_scale: 0.0, c_offset: 1.0 }, // kOff
];

#[inline]
pub fn displacement_to_pos(v: f32) -> u32 {
    (v as u32).wrapping_sub(1).min(2)
}

#[inline]
pub fn displacement_to_selector(v: f32) -> u32 {
    (v as u32).wrapping_sub(1).min(10)
}

#[inline]
fn is_const_selector(sel: u32) -> bool {
    sel == 8 || sel == 9 || sel == 10
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplacementUniforms {
    pub active: bool,
    pub selector_matrix: [f32; 16],
    pub selector_offset: [f32; 4],
    pub displ_tile_repeat: bool,
    pub displ_matrix: [f32; 9],
}

pub fn compute_displacement_uniforms(
    x_selector: u32,
    y_selector: u32,
    scale: [f32; 2],
    pos: u32,
    child_size: [f32; 2],
    displ_size: [f32; 2],
) -> DisplacementUniforms {
    let xs = x_selector.min(10);
    let ys = y_selector.min(10);

    if (is_const_selector(xs) && is_const_selector(ys))
        || (sk_scalar_nearly_zero(scale[0]) && sk_scalar_nearly_zero(scale[1]))
    {
        return DisplacementUniforms {
            active: false,
            selector_matrix: [0.0; 16],
            selector_offset: [0.0; 4],
            displ_tile_repeat: pos == 2,
            displ_matrix: mat3_identity(),
        };
    }

    let xc = DISPLACEMENT_SELECTOR_COEFFS[xs as usize];
    let yc = DISPLACEMENT_SELECTOR_COEFFS[ys as usize];

    let sx = scale[0] * 2.0;
    let sy = scale[1] * 2.0;

    let selector_matrix = [
        xc.dr * sx, yc.dr * sy, 0.0, 0.0,
        xc.dg * sx, yc.dg * sy, 0.0, 0.0,
        xc.db * sx, yc.db * sy, 0.0, 0.0,
        xc.da * sx, yc.da * sy, xc.c_scale, yc.c_scale,
    ];

    let selector_offset = [
        (xc.d_offset - 0.5) * sx,
        (yc.d_offset - 0.5) * sy,
        xc.c_offset,
        yc.c_offset,
    ];

    let displ_matrix = match pos {
        0 => mat3_translate(
            (child_size[0] - displ_size[0]) / 2.0,
            (child_size[1] - displ_size[1]) / 2.0,
        ),
        1 => mat3_scale(child_size[0] / displ_size[0], child_size[1] / displ_size[1]),
        _ => mat3_identity(),
    };

    DisplacementUniforms {
        active: true,
        selector_matrix,
        selector_offset,
        displ_tile_repeat: pos == 2,
        displ_matrix,
    }
}

// ============================================================================
// 3. FractalNoiseEffect.cpp
// ============================================================================

const NOISE_EFFECT_PREFIX: &str = concat!(
    "uniform float3x3 u_submatrix;",
    "uniform float2 u_noise_planes;",
    "uniform float u_noise_weight,",
    "u_octaves,",
    "u_persistence;",
    "float hash(float3 v) {",
    "v = fract(v*0.1031);",
    "v += dot(v, v.zxy + 31.32);",
    "return fract((v.x + v.y)*v.z);",
    "}",
    "float sample_noise(float2 xy) {",
    "xy = floor(xy);",
    "float n0 = hash(float3(xy, u_noise_planes.x)),",
    "n1 = hash(float3(xy, u_noise_planes.y));",
    "return mix(n0, n1, u_noise_weight);",
    "}",
);

const NOISE_EFFECT_MID: &str = concat!(
    "float4 main(vec2 xy) {",
    "float oct = u_octaves,",
    "amp = 1,",
    "wacc = 0,",
    "n = 0;",
    "for (float i = 0; i < ",
);

const NOISE_EFFECT_SUFFIX: &str = concat!(
    "; ++i) {",
    "float w = amp*min(oct,1.0);",
    "n += w*fractal(filter(xy));",
    "wacc += w;",
    "if (oct <= 1.0) { break; }",
    "oct -= 1.0;",
    "amp *= u_persistence;",
    "xy = (u_submatrix*float3(xy,1)).xy;",
    "}",
    "n /= wacc;",
    "return float4(n,n,n,1);",
    "}",
);

pub const FILTER_NEAREST_SKSL: &str = "float filter(float2 xy) {return sample_noise(xy);}";

pub const FILTER_LINEAR_SKSL: &str = concat!(
    "float filter(float2 xy) {",
    "xy -= 0.5;",
    "float n00 = sample_noise(xy + float2(0,0)),",
    "n10 = sample_noise(xy + float2(1,0)),",
    "n01 = sample_noise(xy + float2(0,1)),",
    "n11 = sample_noise(xy + float2(1,1));",
    "float2 t = fract(xy);",
    "return mix(mix(n00, n10, t.x), mix(n01, n11, t.x), t.y);",
    "}",
);

pub const FILTER_SOFT_LINEAR_SKSL: &str = concat!(
    "float filter(float2 xy) {",
    "xy -= 0.5;",
    "float n00 = sample_noise(xy + float2(0,0)),",
    "n10 = sample_noise(xy + float2(1,0)),",
    "n01 = sample_noise(xy + float2(0,1)),",
    "n11 = sample_noise(xy + float2(1,1));",
    "float2 t = smoothstep(0, 1, fract(xy));",
    "return mix(mix(n00, n10, t.x), mix(n01, n11, t.x), t.y);",
    "}",
);

pub const FRACTAL_BASIC_SKSL: &str = "float fractal(float n) {return n;}";
pub const FRACTAL_TURBULENT_BASIC_SKSL: &str = "float fractal(float n) {return 2*abs(0.5 - n);}";
pub const FRACTAL_TURBULENT_SMOOTH_SKSL: &str =
    "float fractal(float n) {n = 2*abs(0.5 - n);return n*n;}";
pub const FRACTAL_TURBULENT_SHARP_SKSL: &str =
    "float fractal(float n) {return sqrt(2*abs(0.5 - n));}";

pub const FRACTAL_NOISE_LOOP_BINS: [(f32, u32); 6] = [
    (8.0, 20),
    (4.0, 8),
    (3.0, 4),
    (2.0, 3),
    (1.0, 2),
    (0.0, 1),
];

/// Returns `(bin_index, loops)` for a given octave count (`> 0`).
pub fn fractal_noise_bin(octaves: f32) -> (usize, u32) {
    for (i, &(threshold, loops)) in FRACTAL_NOISE_LOOP_BINS.iter().enumerate() {
        if octaves > threshold {
            return (i, loops);
        }
    }
    (FRACTAL_NOISE_LOOP_BINS.len() - 1, 1)
}

/// Assembles the exact SkSL shader source for FractalNoise given bin index, filter (0..3),
/// and fractal (0..4).
pub fn build_fractal_noise_sksl(bin_idx: usize, filter: u32, fractal: u32) -> String {
    let loops = FRACTAL_NOISE_LOOP_BINS
        .get(bin_idx)
        .map(|&(_, l)| l)
        .unwrap_or(1);

    let filter_src = match filter {
        0 => FILTER_NEAREST_SKSL,
        1 => FILTER_LINEAR_SKSL,
        _ => FILTER_SOFT_LINEAR_SKSL,
    };

    let fractal_src = match fractal {
        0 => FRACTAL_BASIC_SKSL,
        1 => FRACTAL_TURBULENT_BASIC_SKSL,
        2 => FRACTAL_TURBULENT_SMOOTH_SKSL,
        _ => FRACTAL_TURBULENT_SHARP_SKSL,
    };

    format!(
        "{}{}{}{}{}{}",
        NOISE_EFFECT_PREFIX, filter_src, fractal_src, NOISE_EFFECT_MID, loops, NOISE_EFFECT_SUFFIX
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FractalNoiseInput {
    pub offset: [f32; 2],
    pub sub_offset: [f32; 2],
    pub fractal_type: f32,
    pub noise_type: f32,
    pub rotation: f32,
    pub uniform_scaling: f32,
    pub scale: f32,
    pub scale_width: f32,
    pub scale_height: f32,
    pub complexity: f32,
    pub sub_influence: f32,
    pub sub_scale: f32,
    pub sub_rotation: f32,
    pub evolution: f32,
    pub cycle_evolution: f32,
    pub cycle_revolutions: f32,
    pub random_seed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FractalNoiseOutput {
    pub noise_planes: [f32; 2],
    pub noise_weight: f32,
    pub octaves: f32,
    pub persistence: f32,
    /// `0 = Nearest, 1 = Linear, 2 = SoftLinear`
    pub filter: u32,
    /// `0 = Basic, 1 = TurbulentBasic, 2 = TurbulentSmooth, 3 = TurbulentSharp`
    pub fractal: u32,
    /// Row-major 3x3 `SkMatrix` for `builder.makeShader(&fMatrix)`.
    pub shader_matrix: [f32; 9],
    /// Column-major 3x3 matrix for `u_submatrix` uniform.
    pub sub_matrix_uniform: [f32; 9],
}

pub fn compute_fractal_noise(inp: &FractalNoiseInput) -> FractalNoiseOutput {
    const K_EVOLUTION_SCALE: f32 = 0.25;
    const K_GRID_SIZE: f32 = 64.0;

    // Evolution noise planes
    let evo_rad = sk_degrees_to_radians(inp.evolution);
    let rev_rad = inp.cycle_revolutions.max(1.0) * SK_SCALAR_PI * 2.0;
    let cycle_on = inp.cycle_evolution != 0.0;
    let cycle = if cycle_on {
        sk_float_round(rev_rad * K_EVOLUTION_SCALE)
    } else {
        SK_SCALAR_MAX
    };
    let evo_scale = if cycle_on {
        cycle / rev_rad
    } else {
        K_EVOLUTION_SCALE
    };
    let offset = SkRandom::new(inp.random_seed as u32).next_range_u(0, 100) as f32;
    let evo = evo_rad * evo_scale;
    let evo_ = evo.floor();
    let noise_weight = evo - evo_;

    let glsl_mod = |x: f32, y: f32| x - y * (x / y).floor();
    let noise_planes = [
        glsl_mod(evo_ + 0.0, cycle) + offset,
        glsl_mod(evo_ + 1.0, cycle) + offset,
    ];

    // Shader matrix
    let sc = if sk_scalar_round_to_int(inp.uniform_scaling) == 1 {
        [inp.scale, inp.scale]
    } else {
        [inp.scale_width, inp.scale_height]
    };
    let shader_matrix = mat3_mul(
        &mat3_mul(
            &mat3_mul(
                &mat3_translate(inp.offset[0], inp.offset[1]),
                &mat3_scale(
                    sk_tpin(sc[0], 1.0, 10000.0) * 0.01,
                    sk_tpin(sc[1], 1.0, 10000.0) * 0.01,
                ),
            ),
            &mat3_rotate_deg(inp.rotation),
        ),
        &mat3_scale(K_GRID_SIZE, K_GRID_SIZE),
    );

    // Sub-matrix
    let sub_sc = 100.0 / sk_tpin(inp.sub_scale, 10.0, 10000.0);
    let sm = mat3_mul(
        &mat3_mul(
            &mat3_translate(-inp.sub_offset[0] * 0.01, -inp.sub_offset[1] * 0.01),
            &mat3_rotate_deg(-inp.sub_rotation),
        ),
        &mat3_scale(sub_sc, sub_sc),
    );
    // Column-major layout matching fSubMatrix.rc(0,0), rc(1,0), rc(2,0), ...
    let sub_matrix_uniform = [
        sm[0], sm[3], sm[6],
        sm[1], sm[4], sm[7],
        sm[2], sm[5], sm[8],
    ];

    let filter = match sk_scalar_round_to_int(inp.noise_type) {
        1 => 0, // Nearest
        2 => 1, // Linear
        _ => 2, // SoftLinear
    };

    let fractal = match sk_scalar_round_to_int(inp.fractal_type) {
        1 => 0, // Basic
        3 => 2, // TurbulentSmooth
        4 => 1, // TurbulentBasic
        _ => 3, // TurbulentSharp
    };

    FractalNoiseOutput {
        noise_planes,
        noise_weight,
        octaves: sk_tpin(inp.complexity, 1.0, 20.0),
        persistence: sk_tpin(inp.sub_influence * 0.01, 0.0, 100.0),
        filter,
        fractal,
        shader_matrix,
        sub_matrix_uniform,
    }
}

// ============================================================================
// 4. SphereEffect.cpp
// ============================================================================

const SPHERE_SKSL_PREFIX: &str = concat!(
    "uniform shader child;",
    "uniform half3x3 rot_matrix;",
    "uniform half2 child_scale;",
    "uniform half side_select;",
);

const SPHERE_SKSL_SUFFIX: &str = concat!(
    "half3 to_sphere(half3 EYE) {",
    "half eye_z2 = EYE.z*EYE.z;",
    "half a = dot(EYE, EYE),",
    "b = -2*eye_z2,",
    "c = eye_z2 - 1,",
    "t = (-b + side_select*sqrt(b*b - 4*a*c))/(2*a);",
    "return half3(0, 0, -EYE.z) + EYE*t;",
    "}",
    "half4 main(float2 xy) {",
    "half3 EYE = half3(xy, -5.5),",
    "N = to_sphere(EYE),",
    "RN = rot_matrix*N;",
    "half kRPI = 1/3.1415927;",
    "half2 UV = half2(",
    "0.5 + kRPI * 0.5 * atan(RN.x, RN.z),",
    "0.5 + kRPI * asin(RN.y)",
    ");",
    "return apply_light(EYE, N, child.eval(UV*child_scale));",
    "}",
);

pub const SPHERE_BASIC_LIGHT_SKSL: &str = concat!(
    "uniform half l_coeff_ambient;",
    "half4 apply_light(half3 EYE, half3 N, half4 c) {",
    "c.rgb *= l_coeff_ambient;",
    "return c;",
    "}",
);

pub const SPHERE_FANCY_LIGHT_SKSL: &str = concat!(
    "uniform half3 l_vec;",
    "uniform half3 l_color;",
    "uniform half l_coeff_ambient;",
    "uniform half l_coeff_diffuse;",
    "uniform half l_coeff_specular;",
    "uniform half l_specular_exp;",
    "half4 apply_light(half3 EYE, half3 N, half4 c) {",
    "half3 LR = reflect(-l_vec*side_select, N);",
    "half s_base = max(dot(normalize(EYE), LR), 0),",
    "a = l_coeff_ambient,",
    "d = l_coeff_diffuse * max(dot(l_vec, N), 0),",
    "s = l_coeff_specular * saturate(pow(s_base, l_specular_exp));",
    "c.rgb = (a + d*l_color)*c.rgb + s*l_color*c.a;",
    "return c;",
    "}",
);

pub fn build_sphere_sksl(fancy_light: bool) -> String {
    let light_src = if fancy_light {
        SPHERE_FANCY_LIGHT_SKSL
    } else {
        SPHERE_BASIC_LIGHT_SKSL
    };
    format!("{}{}{}", SPHERE_SKSL_PREFIX, light_src, SPHERE_SKSL_SUFFIX)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereInput {
    pub offset: [f32; 2],
    pub radius: f32,
    pub rot_x: f32,
    pub rot_y: f32,
    pub rot_z: f32,
    pub rot_order: f32,
    pub render: f32,
    pub light_color: [f32; 3],
    pub light_intensity: f32,
    pub light_height: f32,
    pub light_direction: f32,
    pub ambient: f32,
    pub diffuse: f32,
    pub specular: f32,
    pub roughness: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SphereOutput {
    pub center: [f32; 2],
    pub radius: f32,
    /// `0 = Full, 1 = Outside, 2 = Inside`
    pub side: u32,
    /// Row-major 3x3 rotation matrix matching `fRot.rc(0,0)..fRot.rc(2,2)`.
    pub rot_matrix: [f32; 9],
    pub light_vec: [f32; 3],
    pub light_color: [f32; 3],
    pub ambient_light: f32,
    pub diffuse_light: f32,
    pub specular_light: f32,
    pub specular_exp: f32,
    pub has_fancy_light: bool,
    pub bounds_ltrb: [f32; 4],
}

pub fn compute_sphere(inp: &SphereInput) -> SphereOutput {
    let side = match sk_scalar_round_to_int(inp.render) {
        1 => 0, // Full
        2 => 1, // Outside
        _ => 2, // Inside
    };

    let rx = rot3_axis([1.0, 0.0, 0.0], sk_degrees_to_radians(inp.rot_x));
    let ry = rot3_axis([0.0, 1.0, 0.0], sk_degrees_to_radians(inp.rot_y));
    let rz = rot3_axis([0.0, 0.0, 1.0], sk_degrees_to_radians(-inp.rot_z));

    let rot_matrix = match sk_scalar_round_to_int(inp.rot_order) {
        1 => mat3_mul(&mat3_mul(&rx, &ry), &rz),
        2 => mat3_mul(&mat3_mul(&rx, &rz), &ry),
        3 => mat3_mul(&mat3_mul(&ry, &rx), &rz),
        4 => mat3_mul(&mat3_mul(&ry, &rz), &rx),
        5 => mat3_mul(&mat3_mul(&rz, &rx), &ry),
        _ => mat3_mul(&mat3_mul(&rz, &ry), &rx),
    };

    let ambient_light = sk_tpin(inp.ambient * 0.01, 0.0, 2.0);
    let intensity = sk_tpin(inp.light_intensity * 0.01, 0.0, 10.0);
    let diffuse_light = sk_tpin(inp.diffuse * 0.01, 0.0, 1.0) * intensity;
    let specular_light = sk_tpin(inp.specular * 0.01, 0.0, 1.0) * intensity;

    let height = sk_tpin(inp.light_height * 0.01, -1.0, 1.0);
    let direction = sk_degrees_to_radians(inp.light_direction - 90.0);
    let z = (height * SK_SCALAR_PI / 2.0).sin();
    let r = (1.0 - z * z).sqrt();
    let light_vec = [direction.cos() * r, direction.sin() * r, z];

    let specular_exp = 1.0 / sk_tpin(inp.roughness, 0.001, 0.5);

    let lv_len = (light_vec[0] * light_vec[0]
        + light_vec[1] * light_vec[1]
        + light_vec[2] * light_vec[2])
        .sqrt();
    let has_fancy_light = lv_len > 0.0 && (diffuse_light > 0.0 || specular_light > 0.0);

    let bounds_ltrb = [
        inp.offset[0] - inp.radius,
        inp.offset[1] - inp.radius,
        inp.offset[0] + inp.radius,
        inp.offset[1] + inp.radius,
    ];

    SphereOutput {
        center: inp.offset,
        radius: inp.radius,
        side,
        rot_matrix,
        light_vec,
        light_color: inp.light_color,
        ambient_light,
        diffuse_light,
        specular_light,
        specular_exp,
        has_fancy_light,
        bounds_ltrb,
    }
}

// ============================================================================
// 5. SkSLEffect.cpp
// ============================================================================

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkSLPropKind {
    Unknown = -1,
    Uniform = 0,
    Image = 98,
    Layer = 99,
}

#[inline]
pub fn classify_sksl_prop(ty: i32) -> SkSLPropKind {
    match ty {
        0 => SkSLPropKind::Uniform,
        98 => SkSLPropKind::Image,
        99 => SkSLPropKind::Layer,
        _ => SkSLPropKind::Unknown,
    }
}

#[inline]
pub fn is_valid_sksl_uniform_copy(
    meta_count: i32,
    data_len: usize,
    meta_offset: usize,
    total_bytes: usize,
) -> bool {
    if meta_count < 0 || (meta_count as usize) != data_len {
        return false;
    }
    match data_len.checked_mul(4).and_then(|n| meta_offset.checked_add(n)) {
        Some(end) => end <= total_bytes,
        None => false,
    }
}
