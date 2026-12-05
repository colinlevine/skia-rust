//! Effect and layer-style matcher/dispatch tables (`Effects.cpp`).

/// All 29 supported Skottie layer effects (alphabetized match-name order).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
    Unsupported = -1,
    BlackAndWhite = 0,
    BrightnessContrast = 1,
    Bulge = 2,
    CornerPin = 3,
    DisplacementMap = 4,
    DropShadow = 5,
    EasyLevels = 6,
    Fill = 7,
    FractalNoise = 8,
    GaussianBlur = 9,
    Transform = 10,
    HueSaturation = 11,
    Invert = 12,
    LinearWipe = 13,
    DirectionalBlur = 14,
    ProLevels = 15,
    RadialWipe = 16,
    Gradient = 17,
    Sharpen = 18,
    ShiftChannels = 19,
    Threshold = 20,
    MotionTile = 21,
    Tint = 22,
    Tritone = 23,
    VenetianBlinds = 24,
    Sphere = 25,
    CCToner = 26,
    SkSLColorFilter = 27,
    SkSLShader = 28,
}

/// Sorted match-name table matching `gBuilderInfo[]` in `Effects.cpp`.
const EFFECT_MATCH_TABLE: &[(&str, EffectKind)] = &[
    ("ADBE Black&White", EffectKind::BlackAndWhite),
    ("ADBE Brightness & Contrast 2", EffectKind::BrightnessContrast),
    ("ADBE Bulge", EffectKind::Bulge),
    ("ADBE Corner Pin", EffectKind::CornerPin),
    ("ADBE Displacement Map", EffectKind::DisplacementMap),
    ("ADBE Drop Shadow", EffectKind::DropShadow),
    ("ADBE Easy Levels2", EffectKind::EasyLevels),
    ("ADBE Fill", EffectKind::Fill),
    ("ADBE Fractal Noise", EffectKind::FractalNoise),
    ("ADBE Gaussian Blur 2", EffectKind::GaussianBlur),
    ("ADBE Geometry2", EffectKind::Transform),
    ("ADBE HUE SATURATION", EffectKind::HueSaturation),
    ("ADBE Invert", EffectKind::Invert),
    ("ADBE Linear Wipe", EffectKind::LinearWipe),
    ("ADBE Motion Blur", EffectKind::DirectionalBlur),
    ("ADBE Pro Levels2", EffectKind::ProLevels),
    ("ADBE Radial Wipe", EffectKind::RadialWipe),
    ("ADBE Ramp", EffectKind::Gradient),
    ("ADBE Sharpen", EffectKind::Sharpen),
    ("ADBE Shift Channels", EffectKind::ShiftChannels),
    ("ADBE Threshold2", EffectKind::Threshold),
    ("ADBE Tile", EffectKind::MotionTile),
    ("ADBE Tint", EffectKind::Tint),
    ("ADBE Tritone", EffectKind::Tritone),
    ("ADBE Venetian Blinds", EffectKind::VenetianBlinds),
    ("CC Sphere", EffectKind::Sphere),
    ("CC Toner", EffectKind::CCToner),
    ("SkSL Color Filter", EffectKind::SkSLColorFilter),
    ("SkSL Shader", EffectKind::SkSLShader),
];

/// Legacy numeric `ty` fallback codes from `Effects.cpp`.
pub const LEGACY_TY_TINT: i32 = 20;
pub const LEGACY_TY_FILL: i32 = 21;
pub const LEGACY_TY_TRITONE: i32 = 23;
pub const LEGACY_TY_DROP_SHADOW: i32 = 25;
pub const LEGACY_TY_RADIAL_WIPE: i32 = 26;
pub const LEGACY_TY_GAUSSIAN_BLUR: i32 = 29;

/// Resolves an effect builder by match-name (`mn`) binary search, falling back to legacy `ty`.
pub fn find_effect_kind(mn: Option<&str>, legacy_ty: i32) -> EffectKind {
    if let Some(name) = mn {
        if let Ok(idx) = EFFECT_MATCH_TABLE.binary_search_by_key(&name, |&(k, _)| k) {
            return EFFECT_MATCH_TABLE[idx].1;
        }
    }

    match legacy_ty {
        LEGACY_TY_TINT => EffectKind::Tint,
        LEGACY_TY_FILL => EffectKind::Fill,
        LEGACY_TY_TRITONE => EffectKind::Tritone,
        LEGACY_TY_DROP_SHADOW => EffectKind::DropShadow,
        LEGACY_TY_RADIAL_WIPE => EffectKind::RadialWipe,
        LEGACY_TY_GAUSSIAN_BLUR => EffectKind::GaussianBlur,
        _ => EffectKind::Unsupported,
    }
}

/// Supported Skottie layer styles (`gStyleBuilders[]` in `Effects.cpp`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleKind {
    Unsupported = -1,
    DropShadow = 1,
    InnerShadow = 2,
    OuterGlow = 3,
    InnerGlow = 4,
    ColorOverlay = 7,
}

/// Resolves a layer style builder from JSON `ty`.
pub fn find_style_kind(style_ty: i32) -> StyleKind {
    match style_ty {
        1 => StyleKind::DropShadow,
        2 => StyleKind::InnerShadow,
        3 => StyleKind::OuterGlow,
        4 => StyleKind::InnerGlow,
        7 => StyleKind::ColorOverlay,
        _ => StyleKind::Unsupported,
    }
}
