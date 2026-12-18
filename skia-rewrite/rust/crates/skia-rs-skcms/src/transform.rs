//! Full pixel format and ICC color transform pipeline matching
//! `modules/skcms/skcms.cc` and `modules/skcms/src/Transform_inl.h`.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::math::{
    apply_sign, approx_exp, approx_pow, f32_from_half, half_from_f32, log2f_, logf_, max_f, min_f,
    minus_1_ulp, powf_, strip_sign,
};
use crate::matrix::{Matrix3x3, Matrix3x4, IDENTITY_3X3, IDENTITY_3X4, SRGB_TO_XYZD50};
use crate::profile::{
    ParsedA2B, ParsedB2A, ParsedCurve, ParsedProfile, CICP, MAX_GRID_POINTS, SIG_CMYK, SIG_LAB,
    SIG_RGB, SIG_XYZ, SKCMS_252_RANDOM_BYTES,
};
use crate::transfer::{
    CurveRef, TFType, TransferFunction, IDENTITY_TRANSFER_FUNCTION, MAX_TABLE_ENTRIES,
    SRGB_INVERSE_TRANSFER_FUNCTION, SRGB_TRANSFER_FUNCTION,
};

const MAX_PROGRAM_OPS: usize = 64;

const TRANSFER_CICP_ID_PQ: u8 = 16;
const TRANSFER_CICP_ID_HLG: u8 = 18;

static ALLOW_RUNTIME_CPU_DETECTION: AtomicBool = AtomicBool::new(true);

/// Matches `skcms_DisableRuntimeCPUDetection`.
pub fn disable_runtime_cpu_detection() {
    ALLOW_RUNTIME_CPU_DETECTION.store(false, Ordering::Relaxed);
}

/// Returns whether runtime CPU detection is currently enabled.
pub fn runtime_cpu_detection_enabled() -> bool {
    ALLOW_RUNTIME_CPU_DETECTION.load(Ordering::Relaxed)
}

/// Pixel format enum matching `skcms_PixelFormat` (exact discriminants `0..=41`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    A8 = 0,
    A8_ = 1,
    G8 = 2,
    G8_ = 3,
    GA88 = 4,
    GA88_ = 5,
    Rgb565 = 6,
    Bgr565 = 7,
    Abgr4444 = 8,
    Argb4444 = 9,
    Rgb888 = 10,
    Bgr888 = 11,
    Rgba8888 = 12,
    Bgra8888 = 13,
    Rgba8888Srgb = 14,
    Bgra8888Srgb = 15,
    Rgba1010102 = 16,
    Bgra1010102 = 17,
    Rgb161616Le = 18,
    Bgr161616Le = 19,
    Rgba16161616Le = 20,
    Bgra16161616Le = 21,
    Rgb161616Be = 22,
    Bgr161616Be = 23,
    Rgba16161616Be = 24,
    Bgra16161616Be = 25,
    RgbHhhNorm = 26,
    BgrHhhNorm = 27,
    RgbaHhhhNorm = 28,
    BgraHhhhNorm = 29,
    RgbHhh = 30,
    BgrHhh = 31,
    RgbaHhhh = 32,
    BgraHhhh = 33,
    RgbFff = 34,
    BgrFff = 35,
    RgbaFfff = 36,
    BgraFfff = 37,
    Rgb101010xXr = 38,
    Bgr101010xXr = 39,
    Rgba10101010Xr = 40,
    Bgra10101010Xr = 41,
}

impl PixelFormat {
    /// Converts a raw C `skcms_PixelFormat` discriminant to `PixelFormat`.
    pub fn from_u32(v: u32) -> Option<Self> {
        Some(match v {
            0 => Self::A8,
            1 => Self::A8_,
            2 => Self::G8,
            3 => Self::G8_,
            4 => Self::GA88,
            5 => Self::GA88_,
            6 => Self::Rgb565,
            7 => Self::Bgr565,
            8 => Self::Abgr4444,
            9 => Self::Argb4444,
            10 => Self::Rgb888,
            11 => Self::Bgr888,
            12 => Self::Rgba8888,
            13 => Self::Bgra8888,
            14 => Self::Rgba8888Srgb,
            15 => Self::Bgra8888Srgb,
            16 => Self::Rgba1010102,
            17 => Self::Bgra1010102,
            18 => Self::Rgb161616Le,
            19 => Self::Bgr161616Le,
            20 => Self::Rgba16161616Le,
            21 => Self::Bgra16161616Le,
            22 => Self::Rgb161616Be,
            23 => Self::Bgr161616Be,
            24 => Self::Rgba16161616Be,
            25 => Self::Bgra16161616Be,
            26 => Self::RgbHhhNorm,
            27 => Self::BgrHhhNorm,
            28 => Self::RgbaHhhhNorm,
            29 => Self::BgraHhhhNorm,
            30 => Self::RgbHhh,
            31 => Self::BgrHhh,
            32 => Self::RgbaHhhh,
            33 => Self::BgraHhhh,
            34 => Self::RgbFff,
            35 => Self::BgrFff,
            36 => Self::RgbaFfff,
            37 => Self::BgraFfff,
            38 => Self::Rgb101010xXr,
            39 => Self::Bgr101010xXr,
            40 => Self::Rgba10101010Xr,
            41 => Self::Bgra10101010Xr,
            _ => return None,
        })
    }

    #[inline]
    pub const fn family(self) -> u32 {
        (self as u32) >> 1
    }

    #[inline]
    pub const fn is_bgr(self) -> bool {
        ((self as u32) & 1) != 0
    }

    #[inline]
    pub const fn bytes_per_pixel(self) -> usize {
        match self.family() {
            0 => 1,  // A_8
            1 => 1,  // G_8
            2 => 2,  // GA_88
            3 => 2,  // RGB_565
            4 => 2,  // ABGR_4444
            5 => 3,  // RGB_888
            6 => 4,  // RGBA_8888
            7 => 4,  // RGBA_8888_sRGB
            8 => 4,  // RGBA_1010102
            9 => 6,  // RGB_161616LE
            10 => 8, // RGBA_16161616LE
            11 => 6, // RGB_161616BE
            12 => 8, // RGBA_16161616BE
            13 => 6, // RGB_hhh_Norm
            14 => 8, // RGBA_hhhh_Norm
            15 => 6, // RGB_hhh
            16 => 8, // RGBA_hhhh
            17 => 12, // RGB_fff
            18 => 16, // RGBA_ffff
            19 => 4,  // RGB_101010x_XR
            20 => 8,  // RGBA_10101010_XR
            _ => 0,
        }
    }
}

/// Alpha format enum matching `skcms_AlphaFormat`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaFormat {
    Opaque = 0,
    Unpremul = 1,
    PremulAsEncoded = 2,
}

impl AlphaFormat {
    pub fn from_u32(v: u32) -> Option<Self> {
        Some(match v {
            0 => Self::Opaque,
            1 => Self::Unpremul,
            2 => Self::PremulAsEncoded,
            _ => return None,
        })
    }
}

/// Safe borrowed representation of `skcms_A2B`.
#[derive(Clone, Copy, Debug)]
pub struct A2BRef<'a> {
    pub input_curves: [CurveRef<'a>; 4],
    pub grid_8: Option<&'a [u8]>,
    pub grid_16: Option<&'a [u8]>,
    pub input_channels: u32,
    pub grid_points: [u8; 4],
    pub matrix_curves: [CurveRef<'a>; 3],
    pub matrix: Matrix3x4,
    pub matrix_channels: u32,
    pub output_channels: u32,
    pub output_curves: [CurveRef<'a>; 3],
}

impl Default for A2BRef<'_> {
    fn default() -> Self {
        let zero = CurveRef::Parametric(TransferFunction::default());
        Self {
            input_curves: [zero; 4],
            grid_8: None,
            grid_16: None,
            input_channels: 0,
            grid_points: [0; 4],
            matrix_curves: [zero; 3],
            matrix: Matrix3x4::default(),
            matrix_channels: 0,
            output_channels: 0,
            output_curves: [zero; 3],
        }
    }
}

/// Safe borrowed representation of `skcms_B2A`.
#[derive(Clone, Copy, Debug)]
pub struct B2ARef<'a> {
    pub input_curves: [CurveRef<'a>; 3],
    pub input_channels: u32,
    pub matrix_channels: u32,
    pub matrix_curves: [CurveRef<'a>; 3],
    pub matrix: Matrix3x4,
    pub output_curves: [CurveRef<'a>; 4],
    pub grid_8: Option<&'a [u8]>,
    pub grid_16: Option<&'a [u8]>,
    pub grid_points: [u8; 4],
    pub output_channels: u32,
}

impl Default for B2ARef<'_> {
    fn default() -> Self {
        let zero = CurveRef::Parametric(TransferFunction::default());
        Self {
            input_curves: [zero; 3],
            input_channels: 0,
            matrix_channels: 0,
            matrix_curves: [zero; 3],
            matrix: Matrix3x4::default(),
            output_curves: [zero; 4],
            grid_8: None,
            grid_16: None,
            grid_points: [0; 4],
            output_channels: 0,
        }
    }
}

/// Safe borrowed representation of `skcms_ICCProfile` for transforms and queries.
#[derive(Clone, Copy, Debug)]
pub struct ProfileRef<'a> {
    pub data_color_space: u32,
    pub pcs: u32,
    pub trc: [CurveRef<'a>; 3],
    pub to_xyzd50: Matrix3x3,
    pub a2b: A2BRef<'a>,
    pub b2a: B2ARef<'a>,
    pub cicp: CICP,
    pub has_trc: bool,
    pub has_to_xyzd50: bool,
    pub has_a2b: bool,
    pub has_b2a: bool,
    pub has_cicp: bool,
}

impl<'a> ProfileRef<'a> {
    /// Canonical sRGB profile (`skcms_sRGB_profile`).
    pub fn srgb() -> ProfileRef<'static> {
        let tf = CurveRef::Parametric(SRGB_TRANSFER_FUNCTION);
        ProfileRef {
            data_color_space: SIG_RGB,
            pcs: SIG_XYZ,
            trc: [tf; 3],
            to_xyzd50: SRGB_TO_XYZD50,
            a2b: A2BRef::default(),
            b2a: B2ARef::default(),
            cicp: CICP::default(),
            has_trc: true,
            has_to_xyzd50: true,
            has_a2b: false,
            has_b2a: false,
            has_cicp: false,
        }
    }

    /// Canonical XYZD50 profile (`skcms_XYZD50_profile`).
    pub fn xyzd50() -> ProfileRef<'static> {
        let tf = CurveRef::Parametric(IDENTITY_TRANSFER_FUNCTION);
        ProfileRef {
            data_color_space: SIG_RGB,
            pcs: SIG_XYZ,
            trc: [tf; 3],
            to_xyzd50: IDENTITY_3X3,
            a2b: A2BRef::default(),
            b2a: B2ARef::default(),
            cicp: CICP::default(),
            has_trc: true,
            has_to_xyzd50: true,
            has_a2b: false,
            has_b2a: false,
            has_cicp: false,
        }
    }

    /// Creates a `ProfileRef` from a `ParsedProfile` and its backing ICC byte slice.
    pub fn from_parsed(parsed: &ParsedProfile, buf: &'a [u8]) -> ProfileRef<'a> {
        let make_curve = |c: ParsedCurve| -> CurveRef<'a> {
            match c {
                ParsedCurve::Parametric(tf) => CurveRef::Parametric(tf),
                ParsedCurve::Table8 { entries, offset } => {
                    let len = entries as usize;
                    if offset.checked_add(len).is_some_and(|e| e <= buf.len()) {
                        CurveRef::Table8(&buf[offset..offset + len])
                    } else {
                        CurveRef::InvalidTable(entries)
                    }
                }
                ParsedCurve::Table16 { entries, offset } => {
                    let len = (entries as usize).saturating_mul(2);
                    if offset.checked_add(len).is_some_and(|e| e <= buf.len()) {
                        CurveRef::Table16(&buf[offset..offset + len])
                    } else {
                        CurveRef::InvalidTable(entries)
                    }
                }
            }
        };

        let make_grid =
            |off: Option<usize>, in_ch: u32, out_ch: u32, gp: [u8; 4], bw: usize| -> Option<&'a [u8]> {
                let offset = off?;
                if in_ch == 0 || in_ch > 4 {
                    return None;
                }
                let mut pts: u64 = 1;
                for i in 0..in_ch as usize {
                    pts = pts.checked_mul(gp[i] as u64)?;
                }
                if pts > MAX_GRID_POINTS {
                    return None;
                }
                let bytes = pts
                    .checked_mul(out_ch as u64)?
                    .checked_mul(bw as u64)? as usize;
                let end = offset.checked_add(bytes)?;
                if end <= buf.len() {
                    Some(&buf[offset..end])
                } else {
                    None
                }
            };

        let make_a2b = |a: &ParsedA2B| -> A2BRef<'a> {
            A2BRef {
                input_curves: [
                    make_curve(a.input_curves[0]),
                    make_curve(a.input_curves[1]),
                    make_curve(a.input_curves[2]),
                    make_curve(a.input_curves[3]),
                ],
                grid_8: make_grid(a.grid_8_offset, a.input_channels, a.output_channels, a.grid_points, 1),
                grid_16: make_grid(a.grid_16_offset, a.input_channels, a.output_channels, a.grid_points, 2),
                input_channels: a.input_channels,
                grid_points: a.grid_points,
                matrix_curves: [
                    make_curve(a.matrix_curves[0]),
                    make_curve(a.matrix_curves[1]),
                    make_curve(a.matrix_curves[2]),
                ],
                matrix: a.matrix,
                matrix_channels: a.matrix_channels,
                output_channels: a.output_channels,
                output_curves: [
                    make_curve(a.output_curves[0]),
                    make_curve(a.output_curves[1]),
                    make_curve(a.output_curves[2]),
                ],
            }
        };

        let make_b2a = |b: &ParsedB2A| -> B2ARef<'a> {
            B2ARef {
                input_curves: [
                    make_curve(b.input_curves[0]),
                    make_curve(b.input_curves[1]),
                    make_curve(b.input_curves[2]),
                ],
                input_channels: b.input_channels,
                matrix_channels: b.matrix_channels,
                matrix_curves: [
                    make_curve(b.matrix_curves[0]),
                    make_curve(b.matrix_curves[1]),
                    make_curve(b.matrix_curves[2]),
                ],
                matrix: b.matrix,
                output_curves: [
                    make_curve(b.output_curves[0]),
                    make_curve(b.output_curves[1]),
                    make_curve(b.output_curves[2]),
                    make_curve(b.output_curves[3]),
                ],
                grid_8: make_grid(b.grid_8_offset, b.input_channels, b.output_channels, b.grid_points, 1),
                grid_16: make_grid(b.grid_16_offset, b.input_channels, b.output_channels, b.grid_points, 2),
                grid_points: b.grid_points,
                output_channels: b.output_channels,
            }
        };

        ProfileRef {
            data_color_space: parsed.data_color_space,
            pcs: parsed.pcs,
            trc: [
                make_curve(parsed.trc[0]),
                make_curve(parsed.trc[1]),
                make_curve(parsed.trc[2]),
            ],
            to_xyzd50: parsed.to_xyzd50,
            a2b: make_a2b(&parsed.a2b),
            b2a: make_b2a(&parsed.b2a),
            cicp: parsed.cicp,
            has_trc: parsed.has_trc,
            has_to_xyzd50: parsed.has_to_xyzd50,
            has_a2b: parsed.has_a2b,
            has_b2a: parsed.has_b2a,
            has_cicp: parsed.has_cicp,
        }
    }
}

/// Safe buffer abstraction supporting both disjoint and in-place (`src == dst`) transforms.
pub enum PixelBuffers<'a> {
    Separate { src: &'a [u8], dst: &'a mut [u8] },
    InPlace(&'a mut [u8]),
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum LoadOp {
    A8,
    G8,
    GA88,
    Rgba4444,
    Rgb565,
    Rgb888,
    Rgba8888,
    Rgba1010102,
    Rgb101010xXr,
    Rgba10101010Xr,
    Rgb161616Le,
    Rgba16161616Le,
    Rgb161616Be,
    Rgba16161616Be,
    RgbHhh,
    RgbaHhhh,
    RgbFff,
    RgbaFfff,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum StoreOp {
    A8,
    G8,
    GA88,
    Rgba4444,
    Rgb565,
    Rgb888,
    Rgba8888,
    Rgba1010102,
    Rgb161616Le,
    Rgba16161616Le,
    Rgb161616Be,
    Rgba16161616Be,
    Rgb101010xXr,
    Rgba10101010Xr,
    RgbHhh,
    RgbaHhhh,
    RgbFff,
    RgbaFfff,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ClutData<'a> {
    pub(crate) input_channels: u32,
    pub(crate) output_channels: u32,
    pub(crate) grid_points: [u8; 4],
    pub(crate) grid_8: Option<&'a [u8]>,
    pub(crate) grid_16: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum WorkOp<'a> {
    SwapRb,
    Clamp,
    Invert,
    ForceOpaque,
    Premul,
    Unpremul,
    Matrix3x3(Matrix3x3),
    Matrix3x4(Matrix3x4),
    LabToXyz,
    XyzToLab,
    GammaR(f32),
    GammaG(f32),
    GammaB(f32),
    GammaA(f32),
    GammaRgb(f32),
    TfR(TransferFunction),
    TfG(TransferFunction),
    TfB(TransferFunction),
    TfA(TransferFunction),
    TfRgb(TransferFunction),
    PqR(TransferFunction),
    PqG(TransferFunction),
    PqB(TransferFunction),
    PqA(TransferFunction),
    PqRgb(TransferFunction),
    HlgR(TransferFunction),
    HlgG(TransferFunction),
    HlgB(TransferFunction),
    HlgA(TransferFunction),
    HlgRgb(TransferFunction),
    HlgOotfScale,
    HlgInvR(TransferFunction),
    HlgInvG(TransferFunction),
    HlgInvB(TransferFunction),
    HlgInvA(TransferFunction),
    HlgInvRgb(TransferFunction),
    HlgInvOotfScale,
    TableR(CurveRef<'a>),
    TableG(CurveRef<'a>),
    TableB(CurveRef<'a>),
    TableA(CurveRef<'a>),
    ClutA2B(ClutData<'a>),
    ClutB2A(ClutData<'a>),
}

pub(crate) struct Program<'a> {
    pub(crate) ops: [WorkOp<'a>; MAX_PROGRAM_OPS],
    pub(crate) len: usize,
}

impl<'a> Program<'a> {
    #[inline]
    fn new() -> Self {
        Self {
            ops: [WorkOp::Clamp; MAX_PROGRAM_OPS],
            len: 0,
        }
    }

    #[inline]
    fn push(&mut self, op: WorkOp<'a>) {
        if self.len < MAX_PROGRAM_OPS {
            self.ops[self.len] = op;
        }
        self.len += 1;
    }

    fn push_curves(&mut self, curves: &[CurveRef<'a>]) -> bool {
        push_curve_ops(curves, &mut self.ops, &mut self.len)
    }
}

#[inline]
fn has_cicp_pq_trc(profile: &ProfileRef<'_>) -> bool {
    profile.has_cicp && profile.cicp.transfer_characteristics == TRANSFER_CICP_ID_PQ
}

#[inline]
fn has_cicp_hlg_trc(profile: &ProfileRef<'_>) -> bool {
    profile.has_cicp && profile.cicp.transfer_characteristics == TRANSFER_CICP_ID_HLG
}

fn reference_pq_ish_trc() -> TransferFunction {
    let mut tf = TransferFunction::make_pqish(
        -107.0f32 / 128.0f32,
        1.0f32,
        32.0f32 / 2523.0f32,
        2413.0f32 / 128.0f32,
        -2392.0f32 / 128.0f32,
        8192.0f32 / 1305.0f32,
    );
    let w = 10000.0f32 / 203.0f32;
    let ws = powf_(w, 1.0f32 / tf.f);
    tf.a = ws * tf.a;
    tf.b = ws * tf.b;
    tf
}

fn sdr_hlg_ish_trc() -> TransferFunction {
    let mut tf = TransferFunction::make_hlgish(
        2.0f32,
        2.0f32,
        1.0f32 / 0.17883277f32,
        0.28466892f32,
        0.55991073f32,
    );
    tf.f = 1.0f32 / 12.0f32 - 1.0f32;
    tf
}

struct DstPrep {
    from_xyzd50: Matrix3x3,
    inv_curves: [TransferFunction; 3],
    using_b2a: bool,
    using_hlg_ootf: bool,
}

fn prep_for_destination(profile: &ProfileRef<'_>) -> Option<DstPrep> {
    let from_xyzd50 = if profile.has_to_xyzd50 {
        profile.to_xyzd50.invert()
    } else {
        None
    };

    if has_cicp_pq_trc(profile) {
        if let Some(m) = from_xyzd50 {
            let trc_pq = reference_pq_ish_trc();
            let inv = trc_pq.invert()?;
            return Some(DstPrep {
                from_xyzd50: m,
                inv_curves: [inv, inv, inv],
                using_b2a: false,
                using_hlg_ootf: false,
            });
        }
    }
    if has_cicp_hlg_trc(profile) {
        if let Some(m) = from_xyzd50 {
            let trc_hlg = sdr_hlg_ish_trc();
            let inv = trc_hlg.invert()?;
            return Some(DstPrep {
                from_xyzd50: m,
                inv_curves: [inv, inv, inv],
                using_b2a: false,
                using_hlg_ootf: true,
            });
        }
    }

    if profile.has_b2a {
        return Some(DstPrep {
            from_xyzd50: from_xyzd50.unwrap_or_default(),
            inv_curves: [TransferFunction::default(); 3],
            using_b2a: true,
            using_hlg_ootf: false,
        });
    }

    let m = from_xyzd50?;
    if !profile.has_trc {
        return None;
    }
    let (
        CurveRef::Parametric(tf0),
        CurveRef::Parametric(tf1),
        CurveRef::Parametric(tf2),
    ) = (profile.trc[0], profile.trc[1], profile.trc[2])
    else {
        return None;
    };
    let inv0 = tf0.invert()?;
    let inv1 = tf1.invert()?;
    let inv2 = tf2.invert()?;
    Some(DstPrep {
        from_xyzd50: m,
        inv_curves: [inv0, inv1, inv2],
        using_b2a: false,
        using_hlg_ootf: false,
    })
}

fn select_curve_op<'a>(curve: CurveRef<'a>, channel: usize) -> Option<WorkOp<'a>> {
    match curve {
        CurveRef::Parametric(tf) => {
            if tf.is_gamma() {
                if tf.g != 1.0f32 {
                    return Some(match channel {
                        0 => WorkOp::GammaR(tf.g),
                        1 => WorkOp::GammaG(tf.g),
                        2 => WorkOp::GammaB(tf.g),
                        _ => WorkOp::GammaA(tf.g),
                    });
                } else {
                    return None;
                }
            }
            match tf.get_type() {
                TFType::Invalid | TFType::PQ | TFType::HLG => None,
                TFType::SRGBish => Some(match channel {
                    0 => WorkOp::TfR(tf),
                    1 => WorkOp::TfG(tf),
                    2 => WorkOp::TfB(tf),
                    _ => WorkOp::TfA(tf),
                }),
                TFType::PQish => Some(match channel {
                    0 => WorkOp::PqR(tf),
                    1 => WorkOp::PqG(tf),
                    2 => WorkOp::PqB(tf),
                    _ => WorkOp::PqA(tf),
                }),
                TFType::HLGish => Some(match channel {
                    0 => WorkOp::HlgR(tf),
                    1 => WorkOp::HlgG(tf),
                    2 => WorkOp::HlgB(tf),
                    _ => WorkOp::HlgA(tf),
                }),
                TFType::HLGinvish => Some(match channel {
                    0 => WorkOp::HlgInvR(tf),
                    1 => WorkOp::HlgInvG(tf),
                    2 => WorkOp::HlgInvB(tf),
                    _ => WorkOp::HlgInvA(tf),
                }),
            }
        }
        CurveRef::Table8(_) | CurveRef::Table16(_) | CurveRef::InvalidTable(_) => {
            Some(match channel {
                0 => WorkOp::TableR(curve),
                1 => WorkOp::TableG(curve),
                2 => WorkOp::TableB(curve),
                _ => WorkOp::TableA(curve),
            })
        }
    }
}

fn push_curve_ops<'a>(
    curves: &[CurveRef<'a>],
    out: &mut [WorkOp<'a>; MAX_PROGRAM_OPS],
    len: &mut usize,
) -> bool {
    let mut local = [WorkOp::Clamp; 4];
    let mut cursor = 0usize;

    for index in (0..curves.len()).rev() {
        if curves[index].table_entries() > MAX_TABLE_ENTRIES {
            return false;
        }
        if let Some(op) = select_curve_op(curves[index], index) {
            local[cursor] = op;
            cursor += 1;
        }
    }

    // Fuse trailing B + G + R ops when their TransferFunction bits match.
    if cursor >= 3 {
        let pos_r = cursor - 1;
        let pos_g = cursor - 2;
        let pos_b = cursor - 3;
        let fused = match (local[pos_r], local[pos_g], local[pos_b]) {
            (WorkOp::GammaR(r), WorkOp::GammaG(g), WorkOp::GammaB(b))
                if r.to_bits() == g.to_bits() && r.to_bits() == b.to_bits() =>
            {
                Some(WorkOp::GammaRgb(r))
            }
            (WorkOp::TfR(r), WorkOp::TfG(g), WorkOp::TfB(b))
                if r.bits_eq(&g) && r.bits_eq(&b) =>
            {
                Some(WorkOp::TfRgb(r))
            }
            (WorkOp::PqR(r), WorkOp::PqG(g), WorkOp::PqB(b))
                if r.bits_eq(&g) && r.bits_eq(&b) =>
            {
                Some(WorkOp::PqRgb(r))
            }
            (WorkOp::HlgR(r), WorkOp::HlgG(g), WorkOp::HlgB(b))
                if r.bits_eq(&g) && r.bits_eq(&b) =>
            {
                Some(WorkOp::HlgRgb(r))
            }
            (WorkOp::HlgInvR(r), WorkOp::HlgInvG(g), WorkOp::HlgInvB(b))
                if r.bits_eq(&g) && r.bits_eq(&b) =>
            {
                Some(WorkOp::HlgInvRgb(r))
            }
            _ => None,
        };
        if let Some(fop) = fused {
            local[pos_b] = fop;
            cursor -= 2;
        }
    }

    for op in local.iter().take(cursor) {
        if *len < MAX_PROGRAM_OPS {
            out[*len] = *op;
        }
        *len += 1;
    }
    true
}

#[inline(always)]
fn to_fixed(f: f32) -> u32 {
    ((f + 0.5f32) as i32) as u32
}

#[inline(always)]
fn u16_from_f(v: f32) -> u16 {
    ((v * 65535.0f32 + 0.5f32) as i32) as u16
}

#[inline(always)]
fn apply_tf(tf: &TransferFunction, x: f32) -> f32 {
    let (x, sign) = strip_sign(x);
    let v = if x < tf.d {
        tf.c * x + tf.f
    } else {
        approx_pow(tf.a * x + tf.b, tf.g) + tf.e
    };
    apply_sign(v, sign)
}

#[inline(always)]
fn apply_gamma(g: f32, x: f32) -> f32 {
    let (x, sign) = strip_sign(x);
    apply_sign(approx_pow(x, g), sign)
}

#[inline(always)]
fn apply_pq(tf: &TransferFunction, x: f32) -> f32 {
    let (x, sign) = strip_sign(x);
    let xc = approx_pow(x, tf.c);
    let v = approx_pow(max_f(tf.a + tf.b * xc, 0.0f32) / (tf.d + tf.e * xc), tf.f);
    apply_sign(v, sign)
}

#[inline(always)]
fn apply_hlg(tf: &TransferFunction, x: f32) -> f32 {
    let r_param = tf.a;
    let g_param = tf.b;
    let a_param = tf.c;
    let b_param = tf.d;
    let c_param = tf.e;
    let k_param = tf.f + 1.0f32;
    let (x, sign) = strip_sign(x);
    let v = if x * r_param <= 1.0f32 {
        approx_pow(x * r_param, g_param)
    } else {
        approx_exp((x - c_param) * a_param) + b_param
    };
    k_param * apply_sign(v, sign)
}

#[inline(always)]
fn apply_hlginv(tf: &TransferFunction, x: f32) -> f32 {
    let r_param = tf.a;
    let g_param = tf.b;
    let a_param = tf.c;
    let b_param = tf.d;
    let c_param = tf.e;
    let k_param = tf.f + 1.0f32;
    let (x, sign) = strip_sign(x);
    let x = x / k_param;
    let v = if x <= 1.0f32 {
        r_param * approx_pow(x, g_param)
    } else {
        a_param * logf_(x - b_param) + c_param
    };
    apply_sign(v, sign)
}

#[inline(always)]
fn compute_y_in_xyzd50(x: f32, y: f32, z: f32) -> f32 {
    -0.02831655f32 * x + 1.00995452f32 * y + 0.02102382f32 * z
}

#[inline(always)]
pub(crate) fn table_lookup(curve: &CurveRef<'_>, v: f32) -> f32 {
    match *curve {
        CurveRef::Table8(tbl) => {
            if tbl.is_empty() {
                return 0.0f32;
            }
            let ix = max_f(0.0f32, min_f(v, 1.0f32)) * ((tbl.len() - 1) as f32);
            let lo = (ix as i32) as usize;
            let hi = (minus_1_ulp(ix + 1.0f32) as i32) as usize;
            let t = ix - (lo as f32);
            let l = (tbl[lo] as f32) * (1.0f32 / 255.0f32);
            let h = (tbl[hi] as f32) * (1.0f32 / 255.0f32);
            l + (h - l) * t
        }
        CurveRef::Table16(tbl) => {
            let n = tbl.len() / 2;
            if n == 0 {
                return 0.0f32;
            }
            let ix = max_f(0.0f32, min_f(v, 1.0f32)) * ((n - 1) as f32);
            let lo = (ix as i32) as usize;
            let hi = (minus_1_ulp(ix + 1.0f32) as i32) as usize;
            let t = ix - (lo as f32);
            let l = (u16::from_be_bytes([tbl[2 * lo], tbl[2 * lo + 1]]) as f32) * (1.0f32 / 65535.0f32);
            let h = (u16::from_be_bytes([tbl[2 * hi], tbl[2 * hi + 1]]) as f32) * (1.0f32 / 65535.0f32);
            l + (h - l) * t
        }
        CurveRef::Parametric(_) | CurveRef::InvalidTable(_) => 0.0f32,
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn eval_clut(
    input_channels: u32,
    output_channels: u32,
    grid_points: [u8; 4],
    grid_8: Option<&[u8]>,
    grid_16: Option<&[u8]>,
    r: &mut f32,
    g: &mut f32,
    b: &mut f32,
    a: &mut f32,
) {
    let dim = input_channels as usize;
    if dim == 0 || dim > 4 {
        return;
    }

    let mut index = [0usize; 8];
    let mut weight = [0.0f32; 8];

    let inputs = [*r, *g, *b, *a];
    let mut stride = 1usize;
    for i in (0..dim).rev() {
        let gp = grid_points[i] as usize;
        if gp == 0 {
            return;
        }
        let x = max_f(0.0f32, min_f(inputs[i], 1.0f32)) * ((gp - 1) as f32);
        let lo = (x as i32) as usize;
        let hi = (minus_1_ulp(x + 1.0f32) as i32) as usize;
        index[i] = lo * stride;
        index[i + 4] = hi * stride;
        stride *= gp;

        let t = x - (lo as f32);
        weight[i] = 1.0f32 - t;
        weight[i + 4] = t;
    }

    *r = 0.0f32;
    *g = 0.0f32;
    *b = 0.0f32;
    if output_channels == 4 {
        *a = 0.0f32;
    }

    let combos = 1usize << dim;
    for combo in 0..combos {
        let mut ix = index[(combo & 1) * 4];
        let mut w = weight[(combo & 1) * 4];

        if dim >= 4 {
            ix += index[3 + ((combo & 8) >> 1)];
            w *= weight[3 + ((combo & 8) >> 1)];
        }
        if dim >= 3 {
            ix += index[2 + (combo & 4)];
            w *= weight[2 + (combo & 4)];
        }
        if dim >= 2 {
            ix += index[1 + ((combo & 2) << 1)];
            w *= weight[1 + ((combo & 2) << 1)];
        }

        let (sr, sg, sb, sa) = if output_channels == 3 {
            if let Some(g8) = grid_8 {
                let off = 3 * ix;
                if off + 3 <= g8.len() {
                    (
                        (g8[off] as f32) * (1.0f32 / 255.0f32),
                        (g8[off + 1] as f32) * (1.0f32 / 255.0f32),
                        (g8[off + 2] as f32) * (1.0f32 / 255.0f32),
                        0.0f32,
                    )
                } else {
                    (0.0f32, 0.0f32, 0.0f32, 0.0f32)
                }
            } else if let Some(g16) = grid_16 {
                let off = 6 * ix;
                if off + 6 <= g16.len() {
                    (
                        (u16::from_be_bytes([g16[off], g16[off + 1]]) as f32) * (1.0f32 / 65535.0f32),
                        (u16::from_be_bytes([g16[off + 2], g16[off + 3]]) as f32) * (1.0f32 / 65535.0f32),
                        (u16::from_be_bytes([g16[off + 4], g16[off + 5]]) as f32) * (1.0f32 / 65535.0f32),
                        0.0f32,
                    )
                } else {
                    (0.0f32, 0.0f32, 0.0f32, 0.0f32)
                }
            } else {
                (0.0f32, 0.0f32, 0.0f32, 0.0f32)
            }
        } else if let Some(g8) = grid_8 {
            let off = 4 * ix;
            if off + 4 <= g8.len() {
                (
                    (g8[off] as f32) * (1.0f32 / 255.0f32),
                    (g8[off + 1] as f32) * (1.0f32 / 255.0f32),
                    (g8[off + 2] as f32) * (1.0f32 / 255.0f32),
                    (g8[off + 3] as f32) * (1.0f32 / 255.0f32),
                )
            } else {
                (0.0f32, 0.0f32, 0.0f32, 0.0f32)
            }
        } else if let Some(g16) = grid_16 {
            let off = 8 * ix;
            if off + 8 <= g16.len() {
                (
                    (u16::from_be_bytes([g16[off], g16[off + 1]]) as f32) * (1.0f32 / 65535.0f32),
                    (u16::from_be_bytes([g16[off + 2], g16[off + 3]]) as f32) * (1.0f32 / 65535.0f32),
                    (u16::from_be_bytes([g16[off + 4], g16[off + 5]]) as f32) * (1.0f32 / 65535.0f32),
                    (u16::from_be_bytes([g16[off + 6], g16[off + 7]]) as f32) * (1.0f32 / 65535.0f32),
                )
            } else {
                (0.0f32, 0.0f32, 0.0f32, 0.0f32)
            }
        } else {
            (0.0f32, 0.0f32, 0.0f32, 0.0f32)
        };

        *r += w * sr;
        *g += w * sg;
        *b += w * sb;
        *a += w * sa;
    }
}

#[inline(always)]
fn exec_load(op: LoadOp, px: &[u8]) -> (f32, f32, f32, f32) {
    let mut r = 0.0f32;
    let mut g = 0.0f32;
    let mut b = 0.0f32;
    let mut a = 1.0f32;

    match op {
        LoadOp::A8 => {
            a = (px[0] as f32) * (1.0f32 / 255.0f32);
        }
        LoadOp::G8 => {
            let v = (px[0] as f32) * (1.0f32 / 255.0f32);
            r = v;
            g = v;
            b = v;
        }
        LoadOp::GA88 => {
            let u = u16::from_ne_bytes([px[0], px[1]]);
            let v = ((u & 0xff) as f32) * (1.0f32 / 255.0f32);
            r = v;
            g = v;
            b = v;
            a = (((u >> 8) & 0xff) as f32) * (1.0f32 / 255.0f32);
        }
        LoadOp::Rgba4444 => {
            let abgr = u16::from_ne_bytes([px[0], px[1]]);
            r = (((abgr >> 12) & 0xf) as f32) * (1.0f32 / 15.0f32);
            g = (((abgr >> 8) & 0xf) as f32) * (1.0f32 / 15.0f32);
            b = (((abgr >> 4) & 0xf) as f32) * (1.0f32 / 15.0f32);
            a = ((abgr & 0xf) as f32) * (1.0f32 / 15.0f32);
        }
        LoadOp::Rgb565 => {
            let rgb = u16::from_ne_bytes([px[0], px[1]]);
            r = ((rgb & (31u16 << 0)) as f32) * (1.0f32 / ((31u32 << 0) as f32));
            g = ((rgb & (63u16 << 5)) as f32) * (1.0f32 / ((63u32 << 5) as f32));
            b = ((rgb & (31u16 << 11)) as f32) * (1.0f32 / ((31u32 << 11) as f32));
        }
        LoadOp::Rgb888 => {
            r = (px[0] as f32) * (1.0f32 / 255.0f32);
            g = (px[1] as f32) * (1.0f32 / 255.0f32);
            b = (px[2] as f32) * (1.0f32 / 255.0f32);
        }
        LoadOp::Rgba8888 => {
            let rgba = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            r = ((rgba & 0xff) as f32) * (1.0f32 / 255.0f32);
            g = (((rgba >> 8) & 0xff) as f32) * (1.0f32 / 255.0f32);
            b = (((rgba >> 16) & 0xff) as f32) * (1.0f32 / 255.0f32);
            a = (((rgba >> 24) & 0xff) as f32) * (1.0f32 / 255.0f32);
        }
        LoadOp::Rgba1010102 => {
            let rgba = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            r = ((rgba & 0x3ff) as f32) * (1.0f32 / 1023.0f32);
            g = (((rgba >> 10) & 0x3ff) as f32) * (1.0f32 / 1023.0f32);
            b = (((rgba >> 20) & 0x3ff) as f32) * (1.0f32 / 1023.0f32);
            a = (((rgba >> 30) & 0x3) as f32) * (1.0f32 / 3.0f32);
        }
        LoadOp::Rgb101010xXr => {
            let rgba = u32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            r = (((rgba & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
            g = ((((rgba >> 10) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
            b = ((((rgba >> 20) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
        }
        LoadOp::Rgba10101010Xr => {
            let rgba = u64::from_ne_bytes([
                px[0], px[1], px[2], px[3], px[4], px[5], px[6], px[7],
            ]);
            r = ((((rgba >> 6) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
            g = ((((rgba >> 22) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
            b = ((((rgba >> 38) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
            a = ((((rgba >> 54) & 0x3ff).wrapping_sub(384)) as f32) / 510.0f32;
        }
        LoadOp::Rgb161616Le => {
            r = (u16::from_le_bytes([px[0], px[1]]) as f32) * (1.0f32 / 65535.0f32);
            g = (u16::from_le_bytes([px[2], px[3]]) as f32) * (1.0f32 / 65535.0f32);
            b = (u16::from_le_bytes([px[4], px[5]]) as f32) * (1.0f32 / 65535.0f32);
        }
        LoadOp::Rgba16161616Le => {
            r = (u16::from_le_bytes([px[0], px[1]]) as f32) * (1.0f32 / 65535.0f32);
            g = (u16::from_le_bytes([px[2], px[3]]) as f32) * (1.0f32 / 65535.0f32);
            b = (u16::from_le_bytes([px[4], px[5]]) as f32) * (1.0f32 / 65535.0f32);
            a = (u16::from_le_bytes([px[6], px[7]]) as f32) * (1.0f32 / 65535.0f32);
        }
        LoadOp::Rgb161616Be => {
            r = (u16::from_be_bytes([px[0], px[1]]) as f32) * (1.0f32 / 65535.0f32);
            g = (u16::from_be_bytes([px[2], px[3]]) as f32) * (1.0f32 / 65535.0f32);
            b = (u16::from_be_bytes([px[4], px[5]]) as f32) * (1.0f32 / 65535.0f32);
        }
        LoadOp::Rgba16161616Be => {
            r = (u16::from_be_bytes([px[0], px[1]]) as f32) * (1.0f32 / 65535.0f32);
            g = (u16::from_be_bytes([px[2], px[3]]) as f32) * (1.0f32 / 65535.0f32);
            b = (u16::from_be_bytes([px[4], px[5]]) as f32) * (1.0f32 / 65535.0f32);
            a = (u16::from_be_bytes([px[6], px[7]]) as f32) * (1.0f32 / 65535.0f32);
        }
        LoadOp::RgbHhh => {
            r = f32_from_half(u16::from_ne_bytes([px[0], px[1]]));
            g = f32_from_half(u16::from_ne_bytes([px[2], px[3]]));
            b = f32_from_half(u16::from_ne_bytes([px[4], px[5]]));
        }
        LoadOp::RgbaHhhh => {
            r = f32_from_half(u16::from_ne_bytes([px[0], px[1]]));
            g = f32_from_half(u16::from_ne_bytes([px[2], px[3]]));
            b = f32_from_half(u16::from_ne_bytes([px[4], px[5]]));
            a = f32_from_half(u16::from_ne_bytes([px[6], px[7]]));
        }
        LoadOp::RgbFff => {
            r = f32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            g = f32::from_ne_bytes([px[4], px[5], px[6], px[7]]);
            b = f32::from_ne_bytes([px[8], px[9], px[10], px[11]]);
        }
        LoadOp::RgbaFfff => {
            r = f32::from_ne_bytes([px[0], px[1], px[2], px[3]]);
            g = f32::from_ne_bytes([px[4], px[5], px[6], px[7]]);
            b = f32::from_ne_bytes([px[8], px[9], px[10], px[11]]);
            a = f32::from_ne_bytes([px[12], px[13], px[14], px[15]]);
        }
    }

    (r, g, b, a)
}

#[inline(always)]
fn exec_work(ops: &[WorkOp<'_>], r: &mut f32, g: &mut f32, b: &mut f32, a: &mut f32) {
    for op in ops {
        match *op {
            WorkOp::SwapRb => {
                let t = *r;
                *r = *b;
                *b = t;
            }
            WorkOp::Clamp => {
                *r = max_f(0.0f32, min_f(*r, 1.0f32));
                *g = max_f(0.0f32, min_f(*g, 1.0f32));
                *b = max_f(0.0f32, min_f(*b, 1.0f32));
                *a = max_f(0.0f32, min_f(*a, 1.0f32));
            }
            WorkOp::Invert => {
                *r = 1.0f32 - *r;
                *g = 1.0f32 - *g;
                *b = 1.0f32 - *b;
                *a = 1.0f32 - *a;
            }
            WorkOp::ForceOpaque => {
                *a = 1.0f32;
            }
            WorkOp::Premul => {
                *r *= *a;
                *g *= *a;
                *b *= *a;
            }
            WorkOp::Unpremul => {
                let inv_a = 1.0f32 / *a;
                let scale = if inv_a < f32::INFINITY { inv_a } else { 0.0f32 };
                *r *= scale;
                *g *= scale;
                *b *= scale;
            }
            WorkOp::Matrix3x3(ref m) => {
                let nr = m.vals[0][0] * *r + m.vals[0][1] * *g + m.vals[0][2] * *b;
                let ng = m.vals[1][0] * *r + m.vals[1][1] * *g + m.vals[1][2] * *b;
                let nb = m.vals[2][0] * *r + m.vals[2][1] * *g + m.vals[2][2] * *b;
                *r = nr;
                *g = ng;
                *b = nb;
            }
            WorkOp::Matrix3x4(ref m) => {
                let nr = m.vals[0][0] * *r + m.vals[0][1] * *g + m.vals[0][2] * *b + m.vals[0][3];
                let ng = m.vals[1][0] * *r + m.vals[1][1] * *g + m.vals[1][2] * *b + m.vals[1][3];
                let nb = m.vals[2][0] * *r + m.vals[2][1] * *g + m.vals[2][2] * *b + m.vals[2][3];
                *r = nr;
                *g = ng;
                *b = nb;
            }
            WorkOp::LabToXyz => {
                let l = *r * 100.0f32;
                let la = *g * 255.0f32 - 128.0f32;
                let lb = *b * 255.0f32 - 128.0f32;
                let y = (l + 16.0f32) * (1.0f32 / 116.0f32);
                let x = y + la * (1.0f32 / 500.0f32);
                let z = y - lb * (1.0f32 / 200.0f32);
                let x = if x * x * x > 0.008856f32 {
                    x * x * x
                } else {
                    (x - (16.0f32 / 116.0f32)) * (1.0f32 / 7.787f32)
                };
                let y = if y * y * y > 0.008856f32 {
                    y * y * y
                } else {
                    (y - (16.0f32 / 116.0f32)) * (1.0f32 / 7.787f32)
                };
                let z = if z * z * z > 0.008856f32 {
                    z * z * z
                } else {
                    (z - (16.0f32 / 116.0f32)) * (1.0f32 / 7.787f32)
                };
                *r = x * 0.9642f32;
                *g = y;
                *b = z * 0.8249f32;
            }
            WorkOp::XyzToLab => {
                let x = *r * (1.0f32 / 0.9642f32);
                let y = *g;
                let z = *b * (1.0f32 / 0.8249f32);
                let x = if x > 0.008856f32 {
                    approx_pow(x, 1.0f32 / 3.0f32)
                } else {
                    x * 7.787f32 + (16.0f32 / 116.0f32)
                };
                let y = if y > 0.008856f32 {
                    approx_pow(y, 1.0f32 / 3.0f32)
                } else {
                    y * 7.787f32 + (16.0f32 / 116.0f32)
                };
                let z = if z > 0.008856f32 {
                    approx_pow(z, 1.0f32 / 3.0f32)
                } else {
                    z * 7.787f32 + (16.0f32 / 116.0f32)
                };
                let l = y * 116.0f32 - 16.0f32;
                let la = (x - y) * 500.0f32;
                let lb = (y - z) * 200.0f32;
                *r = l * (1.0f32 / 100.0f32);
                *g = (la + 128.0f32) * (1.0f32 / 255.0f32);
                *b = (lb + 128.0f32) * (1.0f32 / 255.0f32);
            }
            WorkOp::GammaR(gv) => *r = apply_gamma(gv, *r),
            WorkOp::GammaG(gv) => *g = apply_gamma(gv, *g),
            WorkOp::GammaB(gv) => *b = apply_gamma(gv, *b),
            WorkOp::GammaA(gv) => *a = apply_gamma(gv, *a),
            WorkOp::GammaRgb(gv) => {
                *r = apply_gamma(gv, *r);
                *g = apply_gamma(gv, *g);
                *b = apply_gamma(gv, *b);
            }
            WorkOp::TfR(ref tf) => *r = apply_tf(tf, *r),
            WorkOp::TfG(ref tf) => *g = apply_tf(tf, *g),
            WorkOp::TfB(ref tf) => *b = apply_tf(tf, *b),
            WorkOp::TfA(ref tf) => *a = apply_tf(tf, *a),
            WorkOp::TfRgb(ref tf) => {
                *r = apply_tf(tf, *r);
                *g = apply_tf(tf, *g);
                *b = apply_tf(tf, *b);
            }
            WorkOp::PqR(ref tf) => *r = apply_pq(tf, *r),
            WorkOp::PqG(ref tf) => *g = apply_pq(tf, *g),
            WorkOp::PqB(ref tf) => *b = apply_pq(tf, *b),
            WorkOp::PqA(ref tf) => *a = apply_pq(tf, *a),
            WorkOp::PqRgb(ref tf) => {
                *r = apply_pq(tf, *r);
                *g = apply_pq(tf, *g);
                *b = apply_pq(tf, *b);
            }
            WorkOp::HlgR(ref tf) => *r = apply_hlg(tf, *r),
            WorkOp::HlgG(ref tf) => *g = apply_hlg(tf, *g),
            WorkOp::HlgB(ref tf) => *b = apply_hlg(tf, *b),
            WorkOp::HlgA(ref tf) => *a = apply_hlg(tf, *a),
            WorkOp::HlgRgb(ref tf) => {
                *r = apply_hlg(tf, *r);
                *g = apply_hlg(tf, *g);
                *b = apply_hlg(tf, *b);
            }
            WorkOp::HlgOotfScale => {
                let y = compute_y_in_xyzd50(*r, *g, *b);
                let (y_abs, sign) = strip_sign(y);
                let scale = apply_sign(approx_pow(y_abs, 0.2f32), sign);
                *r = *r * scale;
                *g = *g * scale;
                *b = *b * scale;
                *r *= 1000.0f32 / 203.0f32;
                *g *= 1000.0f32 / 203.0f32;
                *b *= 1000.0f32 / 203.0f32;
            }
            WorkOp::HlgInvR(ref tf) => *r = apply_hlginv(tf, *r),
            WorkOp::HlgInvG(ref tf) => *g = apply_hlginv(tf, *g),
            WorkOp::HlgInvB(ref tf) => *b = apply_hlginv(tf, *b),
            WorkOp::HlgInvA(ref tf) => *a = apply_hlginv(tf, *a),
            WorkOp::HlgInvRgb(ref tf) => {
                *r = apply_hlginv(tf, *r);
                *g = apply_hlginv(tf, *g);
                *b = apply_hlginv(tf, *b);
            }
            WorkOp::HlgInvOotfScale => {
                *r *= 203.0f32 / 1000.0f32;
                *g *= 203.0f32 / 1000.0f32;
                *b *= 203.0f32 / 1000.0f32;
                let gamma_inv_minus_1 = 1.0f32 / 1.2f32 - 1.0f32;
                let y = compute_y_in_xyzd50(*r, *g, *b);
                let (y_abs, sign) = strip_sign(y);
                let scale = apply_sign(approx_pow(y_abs, gamma_inv_minus_1), sign);
                *r = *r * scale;
                *g = *g * scale;
                *b = *b * scale;
            }
            WorkOp::TableR(ref c) => *r = table_lookup(c, *r),
            WorkOp::TableG(ref c) => *g = table_lookup(c, *g),
            WorkOp::TableB(ref c) => *b = table_lookup(c, *b),
            WorkOp::TableA(ref c) => *a = table_lookup(c, *a),
            WorkOp::ClutA2B(a2b) => {
                let mut a_copy = *a;
                eval_clut(
                    a2b.input_channels,
                    a2b.output_channels,
                    a2b.grid_points,
                    a2b.grid_8,
                    a2b.grid_16,
                    r,
                    g,
                    b,
                    &mut a_copy,
                );
                if a2b.input_channels == 4 {
                    *a = 1.0f32;
                }
            }
            WorkOp::ClutB2A(b2a) => {
                eval_clut(
                    b2a.input_channels,
                    b2a.output_channels,
                    b2a.grid_points,
                    b2a.grid_8,
                    b2a.grid_16,
                    r,
                    g,
                    b,
                    a,
                );
            }
        }
    }
}

#[inline(always)]
fn exec_store(op: StoreOp, px: &mut [u8], r: f32, g: f32, b: f32, a: f32) {
    match op {
        StoreOp::A8 => {
            px[0] = to_fixed(a * 255.0f32) as u8;
        }
        StoreOp::G8 => {
            px[0] = to_fixed(g * 255.0f32) as u8;
        }
        StoreOp::GA88 => {
            let v = (to_fixed(g * 255.0f32) as u16) | ((to_fixed(a * 255.0f32) as u16) << 8);
            px[0..2].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgba4444 => {
            let v = ((to_fixed(r * 15.0f32) as u16) << 12)
                | ((to_fixed(g * 15.0f32) as u16) << 8)
                | ((to_fixed(b * 15.0f32) as u16) << 4)
                | (to_fixed(a * 15.0f32) as u16);
            px[0..2].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgb565 => {
            let v = (to_fixed(r * 31.0f32) as u16)
                | ((to_fixed(g * 63.0f32) as u16) << 5)
                | ((to_fixed(b * 31.0f32) as u16) << 11);
            px[0..2].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgb888 => {
            px[0] = to_fixed(r * 255.0f32) as u8;
            px[1] = to_fixed(g * 255.0f32) as u8;
            px[2] = to_fixed(b * 255.0f32) as u8;
        }
        StoreOp::Rgba8888 => {
            let v = to_fixed(r * 255.0f32)
                | (to_fixed(g * 255.0f32) << 8)
                | (to_fixed(b * 255.0f32) << 16)
                | (to_fixed(a * 255.0f32) << 24);
            px[0..4].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgba1010102 => {
            let v = to_fixed(r * 1023.0f32)
                | (to_fixed(g * 1023.0f32) << 10)
                | (to_fixed(b * 1023.0f32) << 20)
                | (to_fixed(a * 3.0f32) << 30);
            px[0..4].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgb101010xXr => {
            let v = to_fixed(max_f(0.0f32, min_f(r * 510.0f32 + 384.0f32, 1023.0f32)))
                | (to_fixed(max_f(0.0f32, min_f(g * 510.0f32 + 384.0f32, 1023.0f32))) << 10)
                | (to_fixed(max_f(0.0f32, min_f(b * 510.0f32 + 384.0f32, 1023.0f32))) << 20);
            px[0..4].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgba10101010Xr => {
            let v = ((to_fixed(max_f(0.0f32, min_f(r * 510.0f32 + 384.0f32, 1023.0f32))) as u64)
                << 6)
                | ((to_fixed(max_f(0.0f32, min_f(g * 510.0f32 + 384.0f32, 1023.0f32))) as u64)
                    << 22)
                | ((to_fixed(max_f(0.0f32, min_f(b * 510.0f32 + 384.0f32, 1023.0f32))) as u64)
                    << 38)
                | ((to_fixed(max_f(0.0f32, min_f(a * 510.0f32 + 384.0f32, 1023.0f32))) as u64)
                    << 54);
            px[0..8].copy_from_slice(&v.to_ne_bytes());
        }
        StoreOp::Rgb161616Le => {
            px[0..2].copy_from_slice(&u16_from_f(r).to_le_bytes());
            px[2..4].copy_from_slice(&u16_from_f(g).to_le_bytes());
            px[4..6].copy_from_slice(&u16_from_f(b).to_le_bytes());
        }
        StoreOp::Rgba16161616Le => {
            px[0..2].copy_from_slice(&(to_fixed(r * 65535.0f32) as u16).to_le_bytes());
            px[2..4].copy_from_slice(&(to_fixed(g * 65535.0f32) as u16).to_le_bytes());
            px[4..6].copy_from_slice(&(to_fixed(b * 65535.0f32) as u16).to_le_bytes());
            px[6..8].copy_from_slice(&(to_fixed(a * 65535.0f32) as u16).to_le_bytes());
        }
        StoreOp::Rgb161616Be => {
            px[0..2].copy_from_slice(&(to_fixed(r * 65535.0f32) as u16).to_be_bytes());
            px[2..4].copy_from_slice(&(to_fixed(g * 65535.0f32) as u16).to_be_bytes());
            px[4..6].copy_from_slice(&(to_fixed(b * 65535.0f32) as u16).to_be_bytes());
        }
        StoreOp::Rgba16161616Be => {
            px[0..2].copy_from_slice(&(to_fixed(r * 65535.0f32) as u16).to_be_bytes());
            px[2..4].copy_from_slice(&(to_fixed(g * 65535.0f32) as u16).to_be_bytes());
            px[4..6].copy_from_slice(&(to_fixed(b * 65535.0f32) as u16).to_be_bytes());
            px[6..8].copy_from_slice(&(to_fixed(a * 65535.0f32) as u16).to_be_bytes());
        }
        StoreOp::RgbHhh => {
            px[0..2].copy_from_slice(&half_from_f32(r).to_ne_bytes());
            px[2..4].copy_from_slice(&half_from_f32(g).to_ne_bytes());
            px[4..6].copy_from_slice(&half_from_f32(b).to_ne_bytes());
        }
        StoreOp::RgbaHhhh => {
            px[0..2].copy_from_slice(&half_from_f32(r).to_ne_bytes());
            px[2..4].copy_from_slice(&half_from_f32(g).to_ne_bytes());
            px[4..6].copy_from_slice(&half_from_f32(b).to_ne_bytes());
            px[6..8].copy_from_slice(&half_from_f32(a).to_ne_bytes());
        }
        StoreOp::RgbFff => {
            px[0..4].copy_from_slice(&r.to_ne_bytes());
            px[4..8].copy_from_slice(&g.to_ne_bytes());
            px[8..12].copy_from_slice(&b.to_ne_bytes());
        }
        StoreOp::RgbaFfff => {
            px[0..4].copy_from_slice(&r.to_ne_bytes());
            px[4..8].copy_from_slice(&g.to_ne_bytes());
            px[8..12].copy_from_slice(&b.to_ne_bytes());
            px[12..16].copy_from_slice(&a.to_ne_bytes());
        }
    }
}

pub(crate) struct CompiledProgram<'a> {
    pub(crate) load_op: LoadOp,
    pub(crate) prog: Program<'a>,
    pub(crate) store_op: StoreOp,
    pub(crate) src_bpp: usize,
    pub(crate) dst_bpp: usize,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_program<'a>(
    buffers: &PixelBuffers<'_>,
    src_fmt: PixelFormat,
    mut src_alpha: AlphaFormat,
    src_profile: &'a ProfileRef<'a>,
    dst_fmt: PixelFormat,
    mut dst_alpha: AlphaFormat,
    dst_profile: &'a ProfileRef<'a>,
    mut same_profile: bool,
    npixels: usize,
) -> Option<CompiledProgram<'a>> {
    let src_bpp = src_fmt.bytes_per_pixel();
    let dst_bpp = dst_fmt.bytes_per_pixel();

    let src_bytes = npixels.checked_mul(src_bpp)?;
    let dst_bytes = npixels.checked_mul(dst_bpp)?;
    if dst_bytes > i32::MAX as usize || src_bytes > i32::MAX as usize {
        return None;
    }

    match buffers {
        PixelBuffers::InPlace(buf) => {
            if dst_bpp != src_bpp || buf.len() < src_bytes {
                return None;
            }
        }
        PixelBuffers::Separate { src, dst } => {
            if src.len() < src_bytes || dst.len() < dst_bytes {
                return None;
            }
        }
    }

    let mut prog = Program::new();

    let load_op = match src_fmt.family() {
        0 => LoadOp::A8,
        1 => LoadOp::G8,
        2 => LoadOp::GA88,
        3 => LoadOp::Rgb565,
        4 => LoadOp::Rgba4444,
        5 => LoadOp::Rgb888,
        6 => LoadOp::Rgba8888,
        7 => {
            prog.push(WorkOp::TfRgb(SRGB_TRANSFER_FUNCTION));
            LoadOp::Rgba8888
        }
        8 => LoadOp::Rgba1010102,
        9 => LoadOp::Rgb161616Le,
        10 => LoadOp::Rgba16161616Le,
        11 => LoadOp::Rgb161616Be,
        12 => LoadOp::Rgba16161616Be,
        13 => LoadOp::RgbHhh,
        14 => LoadOp::RgbaHhhh,
        15 => LoadOp::RgbHhh,
        16 => LoadOp::RgbaHhhh,
        17 => LoadOp::RgbFff,
        18 => LoadOp::RgbaFfff,
        19 => LoadOp::Rgb101010xXr,
        20 => LoadOp::Rgba10101010Xr,
        _ => return None,
    };

    if src_fmt.family() == PixelFormat::RgbHhhNorm.family()
        || src_fmt.family() == PixelFormat::RgbaHhhhNorm.family()
    {
        prog.push(WorkOp::Clamp);
    }
    if src_fmt.is_bgr() {
        prog.push(WorkOp::SwapRb);
    }

    let gray_dst_storage: ProfileRef<'a>;
    let effective_dst_profile: &ProfileRef<'a> = if dst_fmt.family() == PixelFormat::G8.family()
        || dst_fmt.family() == PixelFormat::GA88.family()
    {
        let mut p = *dst_profile;
        p.has_to_xyzd50 = true;
        p.to_xyzd50 = IDENTITY_3X3;
        gray_dst_storage = p;
        same_profile = false;
        &gray_dst_storage
    } else {
        dst_profile
    };

    if src_profile.data_color_space == SIG_CMYK {
        prog.push(WorkOp::Invert);
        src_alpha = AlphaFormat::Unpremul;
    }

    match src_alpha {
        AlphaFormat::Opaque => prog.push(WorkOp::ForceOpaque),
        AlphaFormat::PremulAsEncoded => prog.push(WorkOp::Unpremul),
        AlphaFormat::Unpremul => {}
    }

    if !same_profile {
        let mut src_using_a2b = false;
        let mut src_using_hlg_ootf = false;

        let dst_prep = prep_for_destination(effective_dst_profile)?;

        if has_cicp_pq_trc(src_profile) && src_profile.has_to_xyzd50 {
            prog.push(WorkOp::PqRgb(reference_pq_ish_trc()));
        } else if has_cicp_hlg_trc(src_profile) && src_profile.has_to_xyzd50 {
            src_using_hlg_ootf = true;
            prog.push(WorkOp::HlgRgb(sdr_hlg_ish_trc()));
        } else if src_profile.has_a2b {
            src_using_a2b = true;
            let a2b = &src_profile.a2b;
            if a2b.input_channels != 0 {
                let nch = (a2b.input_channels as usize).min(4);
                if !prog.push_curves(&a2b.input_curves[..nch]) {
                    return None;
                }
                prog.push(WorkOp::Clamp);
                prog.push(WorkOp::ClutA2B(ClutData {
                    input_channels: a2b.input_channels,
                    output_channels: a2b.output_channels,
                    grid_points: a2b.grid_points,
                    grid_8: a2b.grid_8,
                    grid_16: a2b.grid_16,
                }));
            }
            if a2b.matrix_channels == 3 {
                if !prog.push_curves(&a2b.matrix_curves[..3]) {
                    return None;
                }
                if !a2b.matrix.bits_eq(&IDENTITY_3X4) {
                    prog.push(WorkOp::Matrix3x4(a2b.matrix));
                }
            }
            if a2b.output_channels == 3 && !prog.push_curves(&a2b.output_curves[..3]) {
                return None;
            }
            if src_profile.pcs == SIG_LAB {
                prog.push(WorkOp::LabToXyz);
            }
        } else if src_profile.has_trc && src_profile.has_to_xyzd50 {
            if !prog.push_curves(&src_profile.trc[..3]) {
                return None;
            }
        } else {
            return None;
        }

        if dst_prep.using_b2a {
            if !src_using_a2b {
                prog.push(WorkOp::Matrix3x3(src_profile.to_xyzd50));
                if src_using_hlg_ootf {
                    prog.push(WorkOp::HlgOotfScale);
                }
            }
            if effective_dst_profile.pcs == SIG_LAB {
                prog.push(WorkOp::XyzToLab);
            }
            let b2a = &effective_dst_profile.b2a;
            if b2a.input_channels == 3 && !prog.push_curves(&b2a.input_curves[..3]) {
                return None;
            }
            if b2a.matrix_channels == 3 {
                if !b2a.matrix.bits_eq(&IDENTITY_3X4) {
                    prog.push(WorkOp::Matrix3x4(b2a.matrix));
                }
                if !prog.push_curves(&b2a.matrix_curves[..3]) {
                    return None;
                }
            }
            if b2a.output_channels != 0 {
                prog.push(WorkOp::Clamp);
                prog.push(WorkOp::ClutB2A(ClutData {
                    input_channels: b2a.input_channels,
                    output_channels: b2a.output_channels,
                    grid_points: b2a.grid_points,
                    grid_8: b2a.grid_8,
                    grid_16: b2a.grid_16,
                }));
                let nch = (b2a.output_channels as usize).min(4);
                if !prog.push_curves(&b2a.output_curves[..nch]) {
                    return None;
                }
            }
        } else {
            if src_using_hlg_ootf != dst_prep.using_hlg_ootf {
                if !src_using_a2b {
                    prog.push(WorkOp::Matrix3x3(src_profile.to_xyzd50));
                }
                if src_using_hlg_ootf {
                    prog.push(WorkOp::HlgOotfScale);
                }
                if dst_prep.using_hlg_ootf {
                    prog.push(WorkOp::HlgInvOotfScale);
                }
                prog.push(WorkOp::Matrix3x3(dst_prep.from_xyzd50));
            } else if src_using_a2b {
                prog.push(WorkOp::Matrix3x3(dst_prep.from_xyzd50));
            } else if !effective_dst_profile.to_xyzd50.bits_eq(&src_profile.to_xyzd50) {
                let dst_from_src = dst_prep.from_xyzd50.concat(&src_profile.to_xyzd50);
                prog.push(WorkOp::Matrix3x3(dst_from_src));
            }

            let dst_curves = [
                CurveRef::Parametric(dst_prep.inv_curves[0]),
                CurveRef::Parametric(dst_prep.inv_curves[1]),
                CurveRef::Parametric(dst_prep.inv_curves[2]),
            ];
            if !prog.push_curves(&dst_curves) {
                return None;
            }
        }
    }

    if (dst_fmt as u32) < (PixelFormat::RgbHhh as u32) {
        prog.push(WorkOp::Clamp);
    }

    if effective_dst_profile.data_color_space == SIG_CMYK {
        prog.push(WorkOp::Invert);
        dst_alpha = AlphaFormat::Unpremul;
    }

    match dst_alpha {
        AlphaFormat::Opaque => prog.push(WorkOp::ForceOpaque),
        AlphaFormat::PremulAsEncoded => prog.push(WorkOp::Premul),
        AlphaFormat::Unpremul => {}
    }

    if dst_fmt.is_bgr() {
        prog.push(WorkOp::SwapRb);
    }

    let store_op = match dst_fmt.family() {
        0 => StoreOp::A8,
        1 => StoreOp::G8,
        2 => StoreOp::GA88,
        3 => StoreOp::Rgb565,
        4 => StoreOp::Rgba4444,
        5 => StoreOp::Rgb888,
        6 => StoreOp::Rgba8888,
        7 => {
            prog.push(WorkOp::TfRgb(SRGB_INVERSE_TRANSFER_FUNCTION));
            StoreOp::Rgba8888
        }
        8 => StoreOp::Rgba1010102,
        9 => StoreOp::Rgb161616Le,
        10 => StoreOp::Rgba16161616Le,
        11 => StoreOp::Rgb161616Be,
        12 => StoreOp::Rgba16161616Be,
        13 => StoreOp::RgbHhh,
        14 => StoreOp::RgbaHhhh,
        15 => StoreOp::RgbHhh,
        16 => StoreOp::RgbaHhhh,
        17 => StoreOp::RgbFff,
        18 => StoreOp::RgbaFfff,
        19 => StoreOp::Rgb101010xXr,
        20 => StoreOp::Rgba10101010Xr,
        _ => return None,
    };

    // Total program length = 1 (load) + prog.len + 1 (store) <= SKCMS_MAX_PROGRAM_OPS (64)
    if prog.len + 2 > MAX_PROGRAM_OPS {
        return None;
    }

    Some(CompiledProgram {
        load_op,
        prog,
        store_op,
        src_bpp,
        dst_bpp,
    })
}

/// Converts `npixels` pixels between formats, alpha modes, and ICC profiles.
/// Matches `skcms_Transform` bit-for-bit.
///
/// `same_profile` should be `true` when the caller passed identical profile
/// pointers (including both null, which both default to sRGB).
#[allow(clippy::too_many_arguments)]
pub fn transform<'a>(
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

    let active_ops = &compiled.prog.ops[..compiled.prog.len];
    let load_op = compiled.load_op;
    let store_op = compiled.store_op;
    let src_bpp = compiled.src_bpp;
    let dst_bpp = compiled.dst_bpp;

    match buffers {
        PixelBuffers::Separate { src, dst } => {
            for i in 0..npixels {
                let s = &src[i * src_bpp..(i + 1) * src_bpp];
                let (mut r, mut g, mut b, mut a) = exec_load(load_op, s);
                exec_work(active_ops, &mut r, &mut g, &mut b, &mut a);
                let d = &mut dst[i * dst_bpp..(i + 1) * dst_bpp];
                exec_store(store_op, d, r, g, b, a);
            }
        }
        PixelBuffers::InPlace(buf) => {
            for i in 0..npixels {
                let px = &mut buf[i * src_bpp..(i + 1) * src_bpp];
                let (mut r, mut g, mut b, mut a) = exec_load(load_op, px);
                exec_work(active_ops, &mut r, &mut g, &mut b, &mut a);
                exec_store(store_op, px, r, g, b, a);
            }
        }
    }

    // Keep unused import suppression clean (log2f_ is used via approx_pow in math).
    let _ = log2f_;
    true
}

/// Practical equality test for two ICC profiles. Matches `skcms_ApproximatelyEqualProfiles`.
pub fn approximately_equal_profiles(a: &ProfileRef<'_>, b: &ProfileRef<'_>) -> bool {
    if (a.data_color_space == SIG_CMYK) != (b.data_color_space == SIG_CMYK) {
        return false;
    }

    let (fmt, npixels) = if a.data_color_space == SIG_CMYK {
        (PixelFormat::Rgba8888, 63usize)
    } else {
        (PixelFormat::Rgb888, 84usize)
    };

    let xyzd50 = ProfileRef::xyzd50();
    let mut dst_a = [0u8; 252];
    let mut dst_b = [0u8; 252];

    if !transform(
        PixelBuffers::Separate {
            src: &SKCMS_252_RANDOM_BYTES,
            dst: &mut dst_a,
        },
        fmt,
        AlphaFormat::Unpremul,
        a,
        PixelFormat::Rgb888,
        AlphaFormat::Unpremul,
        &xyzd50,
        false,
        npixels,
    ) {
        return false;
    }

    if !transform(
        PixelBuffers::Separate {
            src: &SKCMS_252_RANDOM_BYTES,
            dst: &mut dst_b,
        },
        fmt,
        AlphaFormat::Unpremul,
        b,
        PixelFormat::Rgb888,
        AlphaFormat::Unpremul,
        &xyzd50,
        false,
        npixels,
    ) {
        return false;
    }

    for i in 0..252 {
        if (dst_a[i] as i32 - dst_b[i] as i32).abs() > 1 {
            return false;
        }
    }
    true
}
