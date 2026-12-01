//! Safe Rust port of `src/gpu/ganesh/effects/GrTextureEffect.cpp`.

use std::fmt::Write;

/// Matches `skgpu::kInsetEpsilon` (1.0 / 512.0) when `SK_LEGACY_LINEAR_INSET` is not set.
pub const INSET_EPSILON: f32 = 1.0 / 512.0;

/// Matches `GrSamplerState::WrapMode`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum WrapMode {
    Clamp = 0,
    Repeat = 1,
    MirrorRepeat = 2,
    ClampToBorder = 3,
}

impl WrapMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Repeat,
            2 => Self::MirrorRepeat,
            3 => Self::ClampToBorder,
            _ => Self::Clamp,
        }
    }
}

/// Matches `SkFilterMode` / `GrSamplerState::Filter`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FilterMode {
    Nearest = 0,
    Linear = 1,
}

impl FilterMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Linear,
            _ => Self::Nearest,
        }
    }
}

/// Matches `SkMipmapMode` / `GrSamplerState::MipmapMode`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum MipmapMode {
    None = 0,
    Nearest = 1,
    Linear = 2,
}

impl MipmapMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Nearest,
            2 => Self::Linear,
            _ => Self::None,
        }
    }
}

/// Matches `GrTextureType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureType {
    None = 0,
    Tex2D = 1,
    Rectangle = 2,
    External = 3,
}

impl TextureType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Tex2D,
            2 => Self::Rectangle,
            3 => Self::External,
            _ => Self::None,
        }
    }
}

/// Matches `GrTextureEffect::ShaderMode`.
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ShaderMode {
    None = 0,
    Clamp = 1,
    RepeatNearestNone = 2,
    RepeatLinearNone = 3,
    RepeatLinearMipmap = 4,
    RepeatNearestMipmap = 5,
    MirrorRepeat = 6,
    ClampToBorderNearest = 7,
    ClampToBorderFilter = 8,
}

impl ShaderMode {
    #[inline]
    pub const fn from_u16(v: u16) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Clamp,
            2 => Self::RepeatNearestNone,
            3 => Self::RepeatLinearNone,
            4 => Self::RepeatLinearMipmap,
            5 => Self::RepeatNearestMipmap,
            6 => Self::MirrorRepeat,
            7 => Self::ClampToBorderNearest,
            8 => Self::ClampToBorderFilter,
            _ => Self::None,
        }
    }
}

/// Exact port of `GrTextureEffect::GetShaderMode`.
#[inline]
pub const fn get_shader_mode(wrap: WrapMode, filter: FilterMode, mm: MipmapMode) -> ShaderMode {
    match wrap {
        WrapMode::MirrorRepeat => ShaderMode::MirrorRepeat,
        WrapMode::Clamp => ShaderMode::Clamp,
        WrapMode::Repeat => match mm {
            MipmapMode::None => match filter {
                FilterMode::Nearest => ShaderMode::RepeatNearestNone,
                FilterMode::Linear => ShaderMode::RepeatLinearNone,
            },
            MipmapMode::Nearest | MipmapMode::Linear => match filter {
                FilterMode::Nearest => ShaderMode::RepeatNearestMipmap,
                FilterMode::Linear => ShaderMode::RepeatLinearMipmap,
            },
        },
        WrapMode::ClampToBorder => match filter {
            FilterMode::Nearest => ShaderMode::ClampToBorderNearest,
            FilterMode::Linear => ShaderMode::ClampToBorderFilter,
        },
    }
}

/// Exact port of `GrTextureEffect::ShaderModeIsClampToBorder`.
#[inline]
pub const fn shader_mode_is_clamp_to_border(m: ShaderMode) -> bool {
    matches!(
        m,
        ShaderMode::ClampToBorderNearest | ShaderMode::ClampToBorderFilter
    )
}

/// Exact port of `GrTextureEffect::ShaderModeRequiresUnormCoord`.
#[inline]
pub const fn shader_mode_requires_unorm_coord(m: ShaderMode) -> bool {
    match m {
        ShaderMode::None
        | ShaderMode::Clamp
        | ShaderMode::RepeatNearestNone
        | ShaderMode::MirrorRepeat => false,
        ShaderMode::RepeatLinearNone
        | ShaderMode::RepeatNearestMipmap
        | ShaderMode::RepeatLinearMipmap
        | ShaderMode::ClampToBorderNearest
        | ShaderMode::ClampToBorderFilter => true,
    }
}

#[inline]
pub const fn shader_mode_uses_subset(m: ShaderMode) -> bool {
    !matches!(m, ShaderMode::None | ShaderMode::Clamp)
}

#[inline]
pub const fn shader_mode_uses_clamp(m: ShaderMode) -> bool {
    !matches!(m, ShaderMode::None)
}

#[inline]
const fn is_pow2(n: i32) -> bool {
    n > 0 && (n & (n - 1)) == 0
}

#[derive(Copy, Clone, Debug, PartialEq)]
struct Span1D {
    a: f32,
    b: f32,
}

impl Span1D {
    #[inline]
    fn make_inset(self, o: f32) -> Self {
        let mut r = Self {
            a: self.a + o,
            b: self.b - o,
        };
        if r.a > r.b {
            let mid = (r.a + r.b) / 2.0;
            r.a = mid;
            r.b = mid;
        }
        r
    }

    #[inline]
    fn contains(self, other: Self) -> bool {
        self.a <= other.a && self.b >= other.b
    }
}

#[derive(Copy, Clone, Debug)]
pub struct SamplingInput {
    pub texture_type: TextureType,
    pub is_fully_lazy: bool,
    pub backing_store_width: i32,
    pub backing_store_height: i32,
    pub mipmapped: bool,
    pub wrap_x: WrapMode,
    pub wrap_y: WrapMode,
    pub filter: FilterMode,
    pub mipmap_mode: MipmapMode,
    pub is_aniso: bool,
    pub max_aniso: i32,
    pub subset: [f32; 4], // l, t, r, b
    pub has_domain: bool,
    pub domain: [f32; 4], // l, t, r, b
    pub border: [f32; 4],
    pub always_use_shader_tile_mode: bool,
    pub clamp_to_border_support: bool,
    pub npot_texture_tile_support: bool,
    pub linear_filter_inset: [f32; 2],
    pub inset_epsilon: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SamplingOutput {
    pub hw_wrap_x: WrapMode,
    pub hw_wrap_y: WrapMode,
    pub hw_filter: FilterMode,
    pub hw_mipmap_mode: MipmapMode,
    pub hw_is_aniso: bool,
    pub hw_max_aniso: i32,
    pub shader_modes: [ShaderMode; 2],
    pub shader_subset: [f32; 4],
    pub shader_clamp: [f32; 4],
    pub border: [f32; 4],
    pub has_border_alpha: bool,
}

#[inline]
fn rect_contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    // Matches SkRect::contains(const SkRect& r)
    let outer_empty = !(outer[0] < outer[2] && outer[1] < outer[3]);
    let inner_empty = !(inner[0] < inner[2] && inner[1] < inner[3]);
    !inner_empty
        && !outer_empty
        && outer[0] <= inner[0]
        && outer[1] <= inner[1]
        && outer[2] >= inner[2]
        && outer[3] >= inner[3]
}

/// Exact port of `GrTextureEffect::Sampling::Sampling(...)` and `hasBorderAlpha()`.
pub fn resolve_sampling(inp: &SamplingInput) -> SamplingOutput {
    let can_do_wrap_in_hw = |size: i32, wrap: WrapMode| -> bool {
        if inp.always_use_shader_tile_mode {
            return false;
        }
        if wrap == WrapMode::ClampToBorder
            && (!inp.clamp_to_border_support
                || inp.border[0] != 0.0
                || inp.border[1] != 0.0
                || inp.border[2] != 0.0
                || inp.border[3] != 0.0)
        {
            return false;
        }
        if wrap != WrapMode::Clamp && !inp.npot_texture_tile_support && !is_pow2(size) {
            return false;
        }
        if inp.texture_type != TextureType::Tex2D
            && !(wrap == WrapMode::Clamp || wrap == WrapMode::ClampToBorder)
        {
            return false;
        }
        true
    };

    let (dim_w, dim_h) = if inp.is_fully_lazy {
        (-1, -1)
    } else {
        (inp.backing_store_width, inp.backing_store_height)
    };

    let mut filter = inp.filter;
    let mut mm = inp.mipmap_mode;
    let mut aniso = inp.is_aniso;
    if aniso {
        let backing_bounds = [
            0.0,
            0.0,
            inp.backing_store_width as f32,
            inp.backing_store_height as f32,
        ];
        let aniso_subset = !rect_contains(inp.subset, backing_bounds)
            && (!inp.has_domain || !rect_contains(inp.subset, inp.domain));
        let needs_shader_wrap =
            !can_do_wrap_in_hw(dim_w, inp.wrap_x) || !can_do_wrap_in_hw(dim_h, inp.wrap_y);
        if needs_shader_wrap || aniso_subset {
            mm = if inp.mipmapped {
                MipmapMode::Linear
            } else {
                MipmapMode::None
            };
            filter = FilterMode::Linear;
            aniso = false;
        }
    }

    struct Result1D {
        shader_mode: ShaderMode,
        shader_subset: Span1D,
        shader_clamp: Span1D,
        hw_wrap: WrapMode,
    }

    let resolve_1d = |size: i32,
                      wrap: WrapMode,
                      subset: Span1D,
                      domain: Span1D,
                      linear_filter_inset: f32|
     -> Result1D {
        let can_do_mode_in_hw = can_do_wrap_in_hw(size, wrap);
        if can_do_mode_in_hw && size > 0 && subset.a <= 0.0 && subset.b >= (size as f32) {
            return Result1D {
                shader_mode: ShaderMode::None,
                shader_subset: Span1D { a: 0.0, b: 0.0 },
                shader_clamp: Span1D { a: 0.0, b: 0.0 },
                hw_wrap: wrap,
            };
        }

        let shader_clamp = if filter == FilterMode::Nearest {
            let isubset = Span1D {
                a: subset.a.floor(),
                b: subset.b.ceil(),
            };
            isubset.make_inset(0.5 + inp.inset_epsilon)
        } else {
            subset.make_inset(linear_filter_inset + inp.inset_epsilon)
        };

        let domain_is_safe = shader_clamp.contains(domain);
        if !inp.always_use_shader_tile_mode && domain_is_safe {
            return Result1D {
                shader_mode: ShaderMode::None,
                shader_subset: Span1D { a: 0.0, b: 0.0 },
                shader_clamp: Span1D { a: 0.0, b: 0.0 },
                hw_wrap: WrapMode::Clamp,
            };
        }

        Result1D {
            shader_mode: get_shader_mode(wrap, filter, mm),
            shader_subset: subset,
            shader_clamp,
            hw_wrap: WrapMode::Clamp,
        }
    };

    let (x, y) = if !aniso {
        let subset_x = Span1D {
            a: inp.subset[0],
            b: inp.subset[2],
        };
        let domain_x = if inp.has_domain {
            Span1D {
                a: inp.domain[0],
                b: inp.domain[2],
            }
        } else {
            Span1D {
                a: f32::NEG_INFINITY,
                b: f32::INFINITY,
            }
        };
        let rx = resolve_1d(dim_w, inp.wrap_x, subset_x, domain_x, inp.linear_filter_inset[0]);

        let subset_y = Span1D {
            a: inp.subset[1],
            b: inp.subset[3],
        };
        let domain_y = if inp.has_domain {
            Span1D {
                a: inp.domain[1],
                b: inp.domain[3],
            }
        } else {
            Span1D {
                a: f32::NEG_INFINITY,
                b: f32::INFINITY,
            }
        };
        let ry = resolve_1d(dim_h, inp.wrap_y, subset_y, domain_y, inp.linear_filter_inset[1]);
        (rx, ry)
    } else {
        (
            Result1D {
                shader_mode: ShaderMode::None,
                shader_subset: Span1D { a: 0.0, b: 0.0 },
                shader_clamp: Span1D { a: 0.0, b: 0.0 },
                hw_wrap: inp.wrap_x,
            },
            Result1D {
                shader_mode: ShaderMode::None,
                shader_subset: Span1D { a: 0.0, b: 0.0 },
                shader_clamp: Span1D { a: 0.0, b: 0.0 },
                hw_wrap: inp.wrap_y,
            },
        )
    };

    let has_border_alpha = if x.hw_wrap == WrapMode::ClampToBorder
        || y.hw_wrap == WrapMode::ClampToBorder
    {
        true
    } else if shader_mode_is_clamp_to_border(x.shader_mode)
        || shader_mode_is_clamp_to_border(y.shader_mode)
    {
        inp.border[3] < 1.0
    } else {
        false
    };

    SamplingOutput {
        hw_wrap_x: x.hw_wrap,
        hw_wrap_y: y.hw_wrap,
        hw_filter: filter,
        hw_mipmap_mode: mm,
        hw_is_aniso: aniso,
        hw_max_aniso: inp.max_aniso,
        shader_modes: [x.shader_mode, y.shader_mode],
        shader_subset: [
            x.shader_subset.a,
            y.shader_subset.a,
            x.shader_subset.b,
            y.shader_subset.b,
        ],
        shader_clamp: [
            x.shader_clamp.a,
            y.shader_clamp.a,
            x.shader_clamp.b,
            y.shader_clamp.b,
        ],
        border: inp.border,
        has_border_alpha,
    }
}

/// Exact port of `GrTextureEffect::matrixEffectShouldNormalize()`.
#[inline]
pub const fn matrix_effect_should_normalize(
    texture_type: TextureType,
    modes: [ShaderMode; 2],
) -> bool {
    !matches!(texture_type, TextureType::Rectangle)
        && !shader_mode_requires_unorm_coord(modes[0])
        && !shader_mode_requires_unorm_coord(modes[1])
}

/// Exact port of `GrTextureEffect::coordAdjustmentMatrix()` returning 9 floats in SkMatrix order.
pub fn coord_adjustment_matrix(
    width: i32,
    height: i32,
    bottom_left_origin: bool,
    should_normalize: bool,
) -> [f32; 9] {
    let w = width as f32;
    let h = height as f32;
    if should_normalize {
        if bottom_left_origin {
            // setScaleTranslate(1/w, -1/h, 0, 1)
            [1.0 / w, 0.0, 0.0, 0.0, -1.0 / h, 1.0, 0.0, 0.0, 1.0]
        } else {
            // setScale(1/w, 1/h)
            [1.0 / w, 0.0, 0.0, 0.0, 1.0 / h, 0.0, 0.0, 0.0, 1.0]
        }
    } else if bottom_left_origin {
        // setScaleTranslate(1, -1, 0, h)
        [1.0, 0.0, 0.0, 0.0, -1.0, h, 0.0, 0.0, 1.0]
    } else {
        // Identity
        [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]
    }
}

/// Exact port of `GrTextureEffect::Impl::onSetData` rect push transform.
pub fn transform_uniform_rect(
    rect: [f32; 4],
    width: f32,
    height: f32,
    bottom_left_origin: bool,
    normalize: bool,
) -> [f32; 4] {
    let mut r = rect;
    if bottom_left_origin {
        r[1] = height - r[1];
        r[3] = height - r[3];
        r.swap(1, 3);
    }
    if normalize {
        let iw = 1.0 / width;
        let ih = 1.0 / height;
        r[0] *= iw;
        r[2] *= iw;
        r[1] *= ih;
        r[3] *= ih;
    }
    r
}

/// Uniform declaration flags computed for `GrTextureEffect::Impl::emitCode`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TextureUniformPlan {
    pub need_border: bool,
    pub need_subset: bool,
    pub need_clamp: bool,
    pub need_idims: bool,
}

pub const fn compute_texture_uniform_plan(
    modes: [ShaderMode; 2],
    texture_type: TextureType,
) -> TextureUniformPlan {
    let need_border =
        shader_mode_is_clamp_to_border(modes[0]) || shader_mode_is_clamp_to_border(modes[1]);
    let need_subset = shader_mode_uses_subset(modes[0]) || shader_mode_uses_subset(modes[1]);
    let need_clamp = shader_mode_uses_clamp(modes[0]) || shader_mode_uses_clamp(modes[1]);
    let unorm = shader_mode_requires_unorm_coord(modes[0])
        || shader_mode_requires_unorm_coord(modes[1]);
    let must_normalize = !matches!(texture_type, TextureType::Rectangle);
    TextureUniformPlan {
        need_border,
        need_subset,
        need_clamp,
        need_idims: unorm && must_normalize,
    }
}

/// Generates the exact SkSL/GLSL fragment code for `GrTextureEffect::Impl::emitCode` when at least
/// one axis uses a shader mode (`modes != [None, None]`).
///
/// The `read_lookup` closure produces the texture lookup expression for a given coordinate string
/// (matching `fb->appendTextureLookup(&result, fSamplerHandle, normCoord.c_str())`).
pub fn emit_texture_shader_code<F>(
    modes: [ShaderMode; 2],
    sample_coord: &str,
    border_name: Option<&str>,
    subset_name: Option<&str>,
    clamp_name: Option<&str>,
    idims_name: Option<&str>,
    mut read_lookup: F,
) -> String
where
    F: FnMut(&str) -> String,
{
    let mut code = String::with_capacity(1024);

    let _ = write!(code, "float2 inCoord = {sample_coord};");

    let use_clamp = [
        shader_mode_uses_clamp(modes[0]),
        shader_mode_uses_clamp(modes[1]),
    ];

    let mut read = |coord: &str| -> String {
        if let Some(idims) = idims_name {
            let norm = format!("({coord}) * {idims}");
            read_lookup(&norm)
        } else {
            read_lookup(coord)
        }
    };

    let subset_coord = |out: &mut String,
                        mode: ShaderMode,
                        coord_swizzle: &str,
                        start_swizzle: &str,
                        stop_swizzle: &str,
                        extra_coord: Option<&str>,
                        coord_weight: Option<&str>| {
        match mode {
            ShaderMode::None
            | ShaderMode::ClampToBorderNearest
            | ShaderMode::ClampToBorderFilter
            | ShaderMode::Clamp => {
                let _ = write!(out, "subsetCoord.{coord_swizzle} = inCoord.{coord_swizzle};");
            }
            ShaderMode::RepeatNearestNone | ShaderMode::RepeatLinearNone => {
                let sn = subset_name.unwrap_or("");
                let _ = write!(
                    out,
                    "subsetCoord.{coord_swizzle} = mod(inCoord.{coord_swizzle} - {sn}.{start_swizzle}, {sn}.{stop_swizzle} - {sn}.{start_swizzle}) + {sn}.{start_swizzle};"
                );
            }
            ShaderMode::RepeatNearestMipmap | ShaderMode::RepeatLinearMipmap => {
                let sn = subset_name.unwrap_or("");
                let ec = extra_coord.unwrap_or("");
                let cw = coord_weight.unwrap_or("");
                out.push('{');
                let _ = write!(out, "float w = {sn}.{stop_swizzle} - {sn}.{start_swizzle};");
                out.push_str("float w2 = 2 * w;");
                let _ = write!(out, "float d = inCoord.{coord_swizzle} - {sn}.{start_swizzle};");
                out.push_str("float m = mod(d, w2);");
                out.push_str("float o = mix(m, w2 - m, step(w, m));");
                let _ = write!(out, "subsetCoord.{coord_swizzle} = o + {sn}.{start_swizzle};");
                let _ = write!(out, "{ec} = w - o + {sn}.{start_swizzle};");
                out.push_str("float hw = w/2;");
                out.push_str("float n = mod(d - hw, w2);");
                let _ = write!(
                    out,
                    "{cw} = saturate(half(mix(n, w2 - n, step(w, n)) - hw + 0.5));"
                );
                out.push('}');
            }
            ShaderMode::MirrorRepeat => {
                let sn = subset_name.unwrap_or("");
                out.push('{');
                let _ = write!(out, "float w = {sn}.{stop_swizzle} - {sn}.{start_swizzle};");
                out.push_str("float w2 = 2 * w;");
                let _ = write!(
                    out,
                    "float m = mod(inCoord.{coord_swizzle} - {sn}.{start_swizzle}, w2);"
                );
                let _ = write!(
                    out,
                    "subsetCoord.{coord_swizzle} = mix(m, w2 - m, step(w, m)) + {sn}.{start_swizzle};"
                );
                out.push('}');
            }
        }
    };

    let clamp_coord = |out: &mut String,
                       do_clamp: bool,
                       coord_swizzle: &str,
                       start_swizzle: &str,
                       stop_swizzle: &str| {
        if do_clamp {
            let cn = clamp_name.unwrap_or("");
            let _ = write!(
                out,
                "clampedCoord{coord_swizzle} = clamp(subsetCoord{coord_swizzle}, {cn}{start_swizzle}, {cn}{stop_swizzle});"
            );
        } else {
            let _ = write!(
                out,
                "clampedCoord{coord_swizzle} = subsetCoord{coord_swizzle};"
            );
        }
    };

    let mipmap_repeat_x = matches!(
        modes[0],
        ShaderMode::RepeatNearestMipmap | ShaderMode::RepeatLinearMipmap
    );
    let mipmap_repeat_y = matches!(
        modes[1],
        ShaderMode::RepeatNearestMipmap | ShaderMode::RepeatLinearMipmap
    );

    if mipmap_repeat_x || mipmap_repeat_y {
        code.push_str("float2 extraRepeatCoord;");
    }
    let (extra_x, weight_x) = if mipmap_repeat_x {
        code.push_str("half repeatCoordWeightX;");
        (Some("extraRepeatCoord.x"), Some("repeatCoordWeightX"))
    } else {
        (None, None)
    };
    let (extra_y, weight_y) = if mipmap_repeat_y {
        code.push_str("half repeatCoordWeightY;");
        (Some("extraRepeatCoord.y"), Some("repeatCoordWeightY"))
    } else {
        (None, None)
    };

    code.push_str("float2 subsetCoord;");
    subset_coord(&mut code, modes[0], "x", "x", "z", extra_x, weight_x);
    subset_coord(&mut code, modes[1], "y", "y", "w", extra_y, weight_y);

    code.push_str("float2 clampedCoord;");
    if use_clamp[0] == use_clamp[1] {
        clamp_coord(&mut code, use_clamp[0], "", ".xy", ".zw");
    } else {
        clamp_coord(&mut code, use_clamp[0], ".x", ".x", ".z");
        clamp_coord(&mut code, use_clamp[1], ".y", ".y", ".w");
    }

    if mipmap_repeat_x && mipmap_repeat_y {
        let cn = clamp_name.unwrap_or("");
        let _ = write!(
            code,
            "extraRepeatCoord = clamp(extraRepeatCoord, {cn}.xy, {cn}.zw);"
        );
    } else if mipmap_repeat_x {
        let cn = clamp_name.unwrap_or("");
        let _ = write!(
            code,
            "extraRepeatCoord.x = clamp(extraRepeatCoord.x, {cn}.x, {cn}.z);"
        );
    } else if mipmap_repeat_y {
        let cn = clamp_name.unwrap_or("");
        let _ = write!(
            code,
            "extraRepeatCoord.y = clamp(extraRepeatCoord.y, {cn}.y, {cn}.w);"
        );
    }

    if mipmap_repeat_x && mipmap_repeat_y {
        let r0 = read("clampedCoord");
        let r1 = read("float2(extraRepeatCoord.x, clampedCoord.y)");
        let r2 = read("float2(clampedCoord.x, extraRepeatCoord.y)");
        let r3 = read("float2(extraRepeatCoord.x, extraRepeatCoord.y)");
        let _ = write!(
            code,
            "half4 textureColor =   mix(mix({r0}, {r1}, repeatCoordWeightX),       mix({r2}, {r3}, repeatCoordWeightX),       repeatCoordWeightY);"
        );
    } else if mipmap_repeat_x {
        let r0 = read("clampedCoord");
        let r1 = read("float2(extraRepeatCoord.x, clampedCoord.y)");
        let _ = write!(
            code,
            "half4 textureColor = mix({r0}, {r1}, repeatCoordWeightX);"
        );
    } else if mipmap_repeat_y {
        let r0 = read("clampedCoord");
        let r1 = read("float2(clampedCoord.x, extraRepeatCoord.y)");
        let _ = write!(
            code,
            "half4 textureColor = mix({r0}, {r1}, repeatCoordWeightY);"
        );
    } else {
        let r0 = read("clampedCoord");
        let _ = write!(code, "half4 textureColor = {r0};");
    }

    let repeat_linear_x = matches!(
        modes[0],
        ShaderMode::RepeatLinearNone | ShaderMode::RepeatLinearMipmap
    );
    let repeat_linear_y = matches!(
        modes[1],
        ShaderMode::RepeatLinearNone | ShaderMode::RepeatLinearMipmap
    );

    let mut repeat_linear_read_x = String::new();
    let mut repeat_linear_read_y = String::new();

    if repeat_linear_x || modes[0] == ShaderMode::ClampToBorderFilter {
        code.push_str("half errX = half(subsetCoord.x - clampedCoord.x);");
        if repeat_linear_x {
            let cn = clamp_name.unwrap_or("");
            let _ = write!(code, "float repeatCoordX = errX > 0 ? {cn}.x : {cn}.z;");
            repeat_linear_read_x = read("float2(repeatCoordX, clampedCoord.y)");
        }
    }
    if repeat_linear_y || modes[1] == ShaderMode::ClampToBorderFilter {
        code.push_str("half errY = half(subsetCoord.y - clampedCoord.y);");
        if repeat_linear_y {
            let cn = clamp_name.unwrap_or("");
            let _ = write!(code, "float repeatCoordY = errY > 0 ? {cn}.y : {cn}.w;");
            repeat_linear_read_y = read("float2(clampedCoord.x, repeatCoordY)");
        }
    }

    let mut if_str = "if";
    if repeat_linear_x && repeat_linear_y {
        let repeat_linear_read_xy = read("float2(repeatCoordX, repeatCoordY)");
        let _ = write!(
            code,
            "if (errX != 0 && errY != 0) {{    errX = abs(errX);    textureColor = mix(mix(textureColor, {repeat_linear_read_x}, errX),                       mix({repeat_linear_read_y}, {repeat_linear_read_xy}, errX),                       abs(errY));}}"
        );
        if_str = "else if";
    }
    if repeat_linear_x {
        let _ = write!(
            code,
            "{if_str} (errX != 0) {{    textureColor = mix(textureColor, {repeat_linear_read_x}, abs(errX));}}"
        );
    }
    if repeat_linear_y {
        let _ = write!(
            code,
            "{if_str} (errY != 0) {{    textureColor = mix(textureColor, {repeat_linear_read_y}, abs(errY));}}"
        );
    }

    if modes[0] == ShaderMode::ClampToBorderFilter {
        let bn = border_name.unwrap_or("");
        let _ = write!(
            code,
            "textureColor = mix(textureColor, {bn}, min(abs(errX), 1));"
        );
    }
    if modes[1] == ShaderMode::ClampToBorderFilter {
        let bn = border_name.unwrap_or("");
        let _ = write!(
            code,
            "textureColor = mix(textureColor, {bn}, min(abs(errY), 1));"
        );
    }

    if modes[0] == ShaderMode::ClampToBorderNearest {
        let sn = subset_name.unwrap_or("");
        let bn = border_name.unwrap_or("");
        let _ = write!(
            code,
            "float snappedX = floor(inCoord.x + 0.001) + 0.5;if (snappedX < {sn}.x || snappedX > {sn}.z) {{    textureColor = {bn};}}"
        );
    }
    if modes[1] == ShaderMode::ClampToBorderNearest {
        let sn = subset_name.unwrap_or("");
        let bn = border_name.unwrap_or("");
        let _ = write!(
            code,
            "float snappedY = floor(inCoord.y + 0.001) + 0.5;if (snappedY < {sn}.y || snappedY > {sn}.w) {{    textureColor = {bn};}}"
        );
    }

    code.push_str("return textureColor;");
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_mode_properties() {
        assert_eq!(
            get_shader_mode(WrapMode::Repeat, FilterMode::Linear, MipmapMode::None),
            ShaderMode::RepeatLinearNone
        );
        assert_eq!(
            get_shader_mode(WrapMode::Repeat, FilterMode::Nearest, MipmapMode::Linear),
            ShaderMode::RepeatNearestMipmap
        );
        assert_eq!(
            get_shader_mode(WrapMode::ClampToBorder, FilterMode::Nearest, MipmapMode::None),
            ShaderMode::ClampToBorderNearest
        );
        assert!(shader_mode_is_clamp_to_border(ShaderMode::ClampToBorderFilter));
        assert!(!shader_mode_is_clamp_to_border(ShaderMode::Clamp));
        assert!(!shader_mode_requires_unorm_coord(ShaderMode::MirrorRepeat));
        assert!(shader_mode_requires_unorm_coord(ShaderMode::RepeatLinearNone));
    }

    #[test]
    fn sampling_hw_and_subset_resolution() {
        let mut inp = SamplingInput {
            texture_type: TextureType::Tex2D,
            is_fully_lazy: false,
            backing_store_width: 64,
            backing_store_height: 64,
            mipmapped: false,
            wrap_x: WrapMode::Repeat,
            wrap_y: WrapMode::Clamp,
            filter: FilterMode::Linear,
            mipmap_mode: MipmapMode::None,
            is_aniso: false,
            max_aniso: 1,
            subset: [0.0, 0.0, 64.0, 64.0],
            has_domain: false,
            domain: [0.0; 4],
            border: [0.0; 4],
            always_use_shader_tile_mode: false,
            clamp_to_border_support: true,
            npot_texture_tile_support: true,
            linear_filter_inset: [0.5, 0.5],
            inset_epsilon: INSET_EPSILON,
        };
        let out = resolve_sampling(&inp);
        assert_eq!(out.shader_modes, [ShaderMode::None, ShaderMode::None]);
        assert_eq!(out.hw_wrap_x, WrapMode::Repeat);
        assert_eq!(out.hw_wrap_y, WrapMode::Clamp);
        assert!(!out.has_border_alpha);

        // Subset smaller than texture triggers shader tiling
        inp.subset = [4.0, 4.0, 32.0, 32.0];
        let out2 = resolve_sampling(&inp);
        assert_eq!(
            out2.shader_modes,
            [ShaderMode::RepeatLinearNone, ShaderMode::Clamp]
        );
        assert_eq!(out2.hw_wrap_x, WrapMode::Clamp);
        assert!((out2.shader_clamp[0] - (4.5 + INSET_EPSILON)).abs() < 1e-6);

        // Safe domain optimizes back to ShaderMode::None
        inp.has_domain = true;
        inp.domain = [6.0, 6.0, 30.0, 30.0];
        let out3 = resolve_sampling(&inp);
        assert_eq!(out3.shader_modes, [ShaderMode::None, ShaderMode::None]);
    }

    #[test]
    fn coord_adjustment_and_uniform_rect() {
        let m = coord_adjustment_matrix(100, 50, true, true);
        assert!((m[0] - 0.01).abs() < 1e-6);
        assert!((m[4] - -0.02).abs() < 1e-6);
        assert!((m[5] - 1.0).abs() < 1e-6);

        let r = transform_uniform_rect([10.0, 5.0, 90.0, 45.0], 100.0, 50.0, true, true);
        assert!((r[0] - 0.1).abs() < 1e-6);
        assert!((r[1] - 0.1).abs() < 1e-6);
        assert!((r[2] - 0.9).abs() < 1e-6);
        assert!((r[3] - 0.9).abs() < 1e-6);
    }

    #[test]
    fn texture_codegen_contains_expected_modes() {
        let code = emit_texture_shader_code(
            [ShaderMode::RepeatLinearMipmap, ShaderMode::ClampToBorderNearest],
            "coords",
            Some("uBorder"),
            Some("uSubset"),
            Some("uClamp"),
            Some("uIDims"),
            |c| format!("sample(tex, {c})"),
        );
        assert!(code.contains("repeatCoordWeightX"));
        assert!(code.contains("snappedY"));
        assert!(code.contains("uBorder"));
        assert!(code.contains("return textureColor;"));
    }
}
