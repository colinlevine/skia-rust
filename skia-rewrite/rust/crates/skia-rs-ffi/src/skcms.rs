//! C/C++ FFI exports for `skia-rs-skcms` (Phase 5.1).
//!
//! All `unsafe` pointer/union marshaling is strictly confined to this file;
//! all skcms logic lives in `#![forbid(unsafe_code)]` `skia-rs-skcms`.

use std::ptr;
use std::slice;

#[cfg(target_arch = "x86_64")]
use skia_rs_skcms::{runtime_cpu_detection_enabled, transform_avx2};
#[cfg(all(target_arch = "aarch64", target_endian = "little"))]
use skia_rs_skcms::{runtime_cpu_detection_enabled, transform_neon};
use skia_rs_skcms::{
    adapt_to_xyzd50, approximate_curve, approximately_equal_profiles, are_approximate_inverses,
    disable_runtime_cpu_detection, get_chad, get_input_channel_count, get_tag_by_index,
    get_tag_by_signature, get_wtpt, make_usable_as_destination,
    make_usable_as_destination_with_single_curve, max_roundtrip_error, parse_with_a2b_priority,
    powf_ as powf_impl, primaries_to_xyzd50, transform, trcs_are_approximate_inverse, A2BRef,
    AlphaFormat, B2ARef, CurveRef, DestinationUsability, Matrix3x3, Matrix3x4, ParsedA2B,
    ParsedB2A, ParsedCurve, ParsedProfile, PixelBuffers, PixelFormat, ProfileRef, TransferFunction,
    CICP, IDENTITY_3X3, IDENTITY_TRANSFER_FUNCTION, MAX_GRID_POINTS, MAX_TABLE_ENTRIES,
    SRGB_INVERSE_TRANSFER_FUNCTION, SRGB_TO_XYZD50, SRGB_TRANSFER_FUNCTION,
};

// ============================================================================
// Exact #[repr(C)] mirrors of `skcms_public.h` and `skcms_internals.h`
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsCurveParametric {
    pub alias_of_table_entries: u32,
    pub parametric: TransferFunction,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsCurveTable {
    pub table_entries: u32,
    pub table_8: *const u8,
    pub table_16: *const u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union SkcmsCurve {
    pub param: SkcmsCurveParametric,
    pub table: SkcmsCurveTable,
}

impl SkcmsCurve {
    const fn from_tf(tf: TransferFunction) -> Self {
        Self {
            param: SkcmsCurveParametric {
                alias_of_table_entries: 0,
                parametric: tf,
            },
        }
    }

    const fn zeroed() -> Self {
        Self::from_tf(TransferFunction {
            g: 0.0,
            a: 0.0,
            b: 0.0,
            c: 0.0,
            d: 0.0,
            e: 0.0,
            f: 0.0,
        })
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsA2B {
    pub input_curves: [SkcmsCurve; 4],
    pub grid_8: *const u8,
    pub grid_16: *const u8,
    pub input_channels: u32,
    pub grid_points: [u8; 4],
    pub matrix_curves: [SkcmsCurve; 3],
    pub matrix: Matrix3x4,
    pub matrix_channels: u32,
    pub output_channels: u32,
    pub output_curves: [SkcmsCurve; 3],
}

impl SkcmsA2B {
    const fn zeroed() -> Self {
        Self {
            input_curves: [SkcmsCurve::zeroed(); 4],
            grid_8: ptr::null(),
            grid_16: ptr::null(),
            input_channels: 0,
            grid_points: [0; 4],
            matrix_curves: [SkcmsCurve::zeroed(); 3],
            matrix: Matrix3x4 {
                vals: [[0.0; 4]; 3],
            },
            matrix_channels: 0,
            output_channels: 0,
            output_curves: [SkcmsCurve::zeroed(); 3],
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsB2A {
    pub input_curves: [SkcmsCurve; 3],
    pub input_channels: u32,
    pub matrix_channels: u32,
    pub matrix_curves: [SkcmsCurve; 3],
    pub matrix: Matrix3x4,
    pub output_curves: [SkcmsCurve; 4],
    pub grid_8: *const u8,
    pub grid_16: *const u8,
    pub grid_points: [u8; 4],
    pub output_channels: u32,
}

impl SkcmsB2A {
    const fn zeroed() -> Self {
        Self {
            input_curves: [SkcmsCurve::zeroed(); 3],
            input_channels: 0,
            matrix_channels: 0,
            matrix_curves: [SkcmsCurve::zeroed(); 3],
            matrix: Matrix3x4 {
                vals: [[0.0; 4]; 3],
            },
            output_curves: [SkcmsCurve::zeroed(); 4],
            grid_8: ptr::null(),
            grid_16: ptr::null(),
            grid_points: [0; 4],
            output_channels: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsHAGC {
    pub size: u32,
    pub buffer: *const u8,
}

impl SkcmsHAGC {
    const fn zeroed() -> Self {
        Self {
            size: 0,
            buffer: ptr::null(),
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsICCProfile {
    pub buffer: *const u8,
    pub size: u32,
    pub data_color_space: u32,
    pub pcs: u32,
    pub tag_count: u32,
    pub trc: [SkcmsCurve; 3],
    pub to_xyzd50: Matrix3x3,
    pub a2b: SkcmsA2B,
    pub b2a: SkcmsB2A,
    pub cicp: CICP,
    pub hagc: SkcmsHAGC,
    pub has_trc: bool,
    pub has_to_xyzd50: bool,
    pub has_a2b: bool,
    pub has_b2a: bool,
    pub has_cicp: bool,
    pub has_hagc: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SkcmsICCTag {
    pub signature: u32,
    pub tag_type: u32,
    pub size: u32,
    pub buf: *const u8,
}

// ============================================================================
// Canonical static profiles and transfer functions
// ============================================================================

#[repr(transparent)]
struct SyncProfile(SkcmsICCProfile);

// SAFETY: Canonical static profiles are immutable and contain only null pointers.
unsafe impl Sync for SyncProfile {}

static SRGB_PROFILE: SyncProfile = SyncProfile(SkcmsICCProfile {
    buffer: ptr::null(),
    size: 0,
    data_color_space: skia_rs_skcms::profile::SIG_RGB,
    pcs: skia_rs_skcms::profile::SIG_XYZ,
    tag_count: 0,
    trc: [SkcmsCurve::from_tf(SRGB_TRANSFER_FUNCTION); 3],
    to_xyzd50: SRGB_TO_XYZD50,
    a2b: SkcmsA2B::zeroed(),
    b2a: SkcmsB2A::zeroed(),
    cicp: CICP {
        color_primaries: 0,
        transfer_characteristics: 0,
        matrix_coefficients: 0,
        video_full_range_flag: 0,
    },
    hagc: SkcmsHAGC::zeroed(),
    has_trc: true,
    has_to_xyzd50: true,
    has_a2b: false,
    has_b2a: false,
    has_cicp: false,
    has_hagc: false,
});

static XYZD50_PROFILE: SyncProfile = SyncProfile(SkcmsICCProfile {
    buffer: ptr::null(),
    size: 0,
    data_color_space: skia_rs_skcms::profile::SIG_RGB,
    pcs: skia_rs_skcms::profile::SIG_XYZ,
    tag_count: 0,
    trc: [SkcmsCurve::from_tf(IDENTITY_TRANSFER_FUNCTION); 3],
    to_xyzd50: IDENTITY_3X3,
    a2b: SkcmsA2B::zeroed(),
    b2a: SkcmsB2A::zeroed(),
    cicp: CICP {
        color_primaries: 0,
        transfer_characteristics: 0,
        matrix_coefficients: 0,
        video_full_range_flag: 0,
    },
    hagc: SkcmsHAGC::zeroed(),
    has_trc: true,
    has_to_xyzd50: true,
    has_a2b: false,
    has_b2a: false,
    has_cicp: false,
    has_hagc: false,
});

static SRGB_INV_TF: TransferFunction = SRGB_INVERSE_TRANSFER_FUNCTION;
static IDENTITY_TF: TransferFunction = IDENTITY_TRANSFER_FUNCTION;

// ============================================================================
// Marshaling helpers (C struct <-> Safe Rust views)
// ============================================================================

unsafe fn curve_to_ref<'a>(c: &SkcmsCurve) -> CurveRef<'a> {
    let entries = c.table.table_entries;
    if entries == 0 {
        CurveRef::Parametric(c.param.parametric)
    } else if entries > MAX_TABLE_ENTRIES {
        CurveRef::InvalidTable(entries)
    } else if !c.table.table_8.is_null() {
        CurveRef::Table8(slice::from_raw_parts(c.table.table_8, entries as usize))
    } else if !c.table.table_16.is_null() {
        CurveRef::Table16(slice::from_raw_parts(
            c.table.table_16,
            (entries as usize) * 2,
        ))
    } else {
        CurveRef::InvalidTable(entries)
    }
}

unsafe fn grid_slice<'a>(
    ptr: *const u8,
    in_ch: u32,
    out_ch: u32,
    gp: [u8; 4],
    byte_width: usize,
) -> Option<&'a [u8]> {
    if ptr.is_null() || in_ch == 0 || in_ch > 4 || out_ch == 0 || out_ch > 4 {
        return None;
    }
    let mut pts: u64 = 1;
    for i in 0..in_ch as usize {
        pts = pts.checked_mul(gp[i] as u64)?;
    }
    if pts > MAX_GRID_POINTS {
        return None;
    }
    let len = pts
        .checked_mul(out_ch as u64)?
        .checked_mul(byte_width as u64)? as usize;
    if len == 0 {
        return None;
    }
    Some(slice::from_raw_parts(ptr, len))
}

unsafe fn profile_to_ref<'a>(p: &'a SkcmsICCProfile) -> ProfileRef<'a> {
    let a2b = if p.has_a2b {
        A2BRef {
            input_curves: [
                if p.a2b.input_channels >= 1 {
                    curve_to_ref(&p.a2b.input_curves[0])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.a2b.input_channels >= 2 {
                    curve_to_ref(&p.a2b.input_curves[1])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.a2b.input_channels >= 3 {
                    curve_to_ref(&p.a2b.input_curves[2])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.a2b.input_channels >= 4 {
                    curve_to_ref(&p.a2b.input_curves[3])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
            ],
            grid_8: grid_slice(
                p.a2b.grid_8,
                p.a2b.input_channels,
                p.a2b.output_channels,
                p.a2b.grid_points,
                1,
            ),
            grid_16: grid_slice(
                p.a2b.grid_16,
                p.a2b.input_channels,
                p.a2b.output_channels,
                p.a2b.grid_points,
                2,
            ),
            input_channels: p.a2b.input_channels,
            grid_points: p.a2b.grid_points,
            matrix_curves: if p.a2b.matrix_channels == 3 {
                [
                    curve_to_ref(&p.a2b.matrix_curves[0]),
                    curve_to_ref(&p.a2b.matrix_curves[1]),
                    curve_to_ref(&p.a2b.matrix_curves[2]),
                ]
            } else {
                [CurveRef::Parametric(TransferFunction::default()); 3]
            },
            matrix: p.a2b.matrix,
            matrix_channels: p.a2b.matrix_channels,
            output_channels: p.a2b.output_channels,
            output_curves: if p.a2b.output_channels == 3 {
                [
                    curve_to_ref(&p.a2b.output_curves[0]),
                    curve_to_ref(&p.a2b.output_curves[1]),
                    curve_to_ref(&p.a2b.output_curves[2]),
                ]
            } else {
                [CurveRef::Parametric(TransferFunction::default()); 3]
            },
        }
    } else {
        A2BRef::default()
    };

    let b2a = if p.has_b2a {
        B2ARef {
            input_curves: if p.b2a.input_channels == 3 {
                [
                    curve_to_ref(&p.b2a.input_curves[0]),
                    curve_to_ref(&p.b2a.input_curves[1]),
                    curve_to_ref(&p.b2a.input_curves[2]),
                ]
            } else {
                [CurveRef::Parametric(TransferFunction::default()); 3]
            },
            input_channels: p.b2a.input_channels,
            matrix_channels: p.b2a.matrix_channels,
            matrix_curves: if p.b2a.matrix_channels == 3 {
                [
                    curve_to_ref(&p.b2a.matrix_curves[0]),
                    curve_to_ref(&p.b2a.matrix_curves[1]),
                    curve_to_ref(&p.b2a.matrix_curves[2]),
                ]
            } else {
                [CurveRef::Parametric(TransferFunction::default()); 3]
            },
            matrix: p.b2a.matrix,
            output_curves: [
                if p.b2a.output_channels >= 1 {
                    curve_to_ref(&p.b2a.output_curves[0])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.b2a.output_channels >= 2 {
                    curve_to_ref(&p.b2a.output_curves[1])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.b2a.output_channels >= 3 {
                    curve_to_ref(&p.b2a.output_curves[2])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
                if p.b2a.output_channels >= 4 {
                    curve_to_ref(&p.b2a.output_curves[3])
                } else {
                    CurveRef::Parametric(TransferFunction::default())
                },
            ],
            grid_8: grid_slice(
                p.b2a.grid_8,
                p.b2a.input_channels,
                p.b2a.output_channels,
                p.b2a.grid_points,
                1,
            ),
            grid_16: grid_slice(
                p.b2a.grid_16,
                p.b2a.input_channels,
                p.b2a.output_channels,
                p.b2a.grid_points,
                2,
            ),
            grid_points: p.b2a.grid_points,
            output_channels: p.b2a.output_channels,
        }
    } else {
        B2ARef::default()
    };

    let trc = if p.has_trc {
        [
            curve_to_ref(&p.trc[0]),
            curve_to_ref(&p.trc[1]),
            curve_to_ref(&p.trc[2]),
        ]
    } else {
        [CurveRef::Parametric(TransferFunction::default()); 3]
    };

    ProfileRef {
        data_color_space: p.data_color_space,
        pcs: p.pcs,
        trc,
        to_xyzd50: p.to_xyzd50,
        a2b,
        b2a,
        cicp: p.cicp,
        has_trc: p.has_trc,
        has_to_xyzd50: p.has_to_xyzd50,
        has_a2b: p.has_a2b,
        has_b2a: p.has_b2a,
        has_cicp: p.has_cicp,
    }
}

unsafe fn parsed_curve_to_c(c: ParsedCurve, base: *const u8) -> SkcmsCurve {
    let mut out = SkcmsCurve::zeroed();
    match c {
        ParsedCurve::Parametric(tf) => {
            out.param.alias_of_table_entries = 0;
            out.param.parametric = tf;
        }
        ParsedCurve::Table8 { entries, offset } => {
            out.table.table_entries = entries;
            out.table.table_8 = base.add(offset);
            out.table.table_16 = ptr::null();
        }
        ParsedCurve::Table16 { entries, offset } => {
            out.table.table_entries = entries;
            out.table.table_8 = ptr::null();
            out.table.table_16 = base.add(offset);
        }
    }
    out
}

unsafe fn parsed_a2b_to_c(a: &ParsedA2B, base: *const u8) -> SkcmsA2B {
    SkcmsA2B {
        input_curves: [
            parsed_curve_to_c(a.input_curves[0], base),
            parsed_curve_to_c(a.input_curves[1], base),
            parsed_curve_to_c(a.input_curves[2], base),
            parsed_curve_to_c(a.input_curves[3], base),
        ],
        grid_8: a.grid_8_offset.map_or(ptr::null(), |o| base.add(o)),
        grid_16: a.grid_16_offset.map_or(ptr::null(), |o| base.add(o)),
        input_channels: a.input_channels,
        grid_points: a.grid_points,
        matrix_curves: [
            parsed_curve_to_c(a.matrix_curves[0], base),
            parsed_curve_to_c(a.matrix_curves[1], base),
            parsed_curve_to_c(a.matrix_curves[2], base),
        ],
        matrix: a.matrix,
        matrix_channels: a.matrix_channels,
        output_channels: a.output_channels,
        output_curves: [
            parsed_curve_to_c(a.output_curves[0], base),
            parsed_curve_to_c(a.output_curves[1], base),
            parsed_curve_to_c(a.output_curves[2], base),
        ],
    }
}

unsafe fn parsed_b2a_to_c(b: &ParsedB2A, base: *const u8) -> SkcmsB2A {
    SkcmsB2A {
        input_curves: [
            parsed_curve_to_c(b.input_curves[0], base),
            parsed_curve_to_c(b.input_curves[1], base),
            parsed_curve_to_c(b.input_curves[2], base),
        ],
        input_channels: b.input_channels,
        matrix_channels: b.matrix_channels,
        matrix_curves: [
            parsed_curve_to_c(b.matrix_curves[0], base),
            parsed_curve_to_c(b.matrix_curves[1], base),
            parsed_curve_to_c(b.matrix_curves[2], base),
        ],
        matrix: b.matrix,
        output_curves: [
            parsed_curve_to_c(b.output_curves[0], base),
            parsed_curve_to_c(b.output_curves[1], base),
            parsed_curve_to_c(b.output_curves[2], base),
            parsed_curve_to_c(b.output_curves[3], base),
        ],
        grid_8: b.grid_8_offset.map_or(ptr::null(), |o| base.add(o)),
        grid_16: b.grid_16_offset.map_or(ptr::null(), |o| base.add(o)),
        grid_points: b.grid_points,
        output_channels: b.output_channels,
    }
}

unsafe fn write_parsed_profile(parsed: &ParsedProfile, base: *const u8, out: &mut SkcmsICCProfile) {
    out.buffer = base;
    out.size = parsed.size;
    out.data_color_space = parsed.data_color_space;
    out.pcs = parsed.pcs;
    out.tag_count = parsed.tag_count;
    out.trc = [
        parsed_curve_to_c(parsed.trc[0], base),
        parsed_curve_to_c(parsed.trc[1], base),
        parsed_curve_to_c(parsed.trc[2], base),
    ];
    out.to_xyzd50 = parsed.to_xyzd50;
    out.a2b = parsed_a2b_to_c(&parsed.a2b, base);
    out.b2a = parsed_b2a_to_c(&parsed.b2a, base);
    out.cicp = parsed.cicp;
    out.hagc = SkcmsHAGC {
        size: parsed.hagc.size,
        buffer: parsed.hagc.offset.map_or(ptr::null(), |o| base.add(o)),
    };
    out.has_trc = parsed.has_trc;
    out.has_to_xyzd50 = parsed.has_to_xyzd50;
    out.has_a2b = parsed.has_a2b;
    out.has_b2a = parsed.has_b2a;
    out.has_cicp = parsed.has_cicp;
    out.has_hagc = parsed.has_hagc;
}

// ============================================================================
// Compile-time ABI layout verification matching `skcms_public.h`
// ============================================================================

const _: () = {
    assert!(std::mem::size_of::<Matrix3x3>() == 36);
    assert!(std::mem::size_of::<Matrix3x4>() == 48);
    assert!(std::mem::size_of::<TransferFunction>() == 28);
    assert!(std::mem::size_of::<CICP>() == 4);
    assert!(std::mem::offset_of!(SkcmsCurveTable, table_entries) == 0);
    assert!(std::mem::offset_of!(SkcmsCurveParametric, parametric) == 4);
};

// ============================================================================
// Direct C ABI exports (`modules/skcms/src/skcms_public.h` & `skcms_internals.h`)
// ============================================================================

#[no_mangle]
#[allow(non_upper_case_globals)]
pub static skcms_252_random_bytes: [u8; 252] = [
    8, 179, 128, 204, 253, 38, 134, 184, 68, 102, 32, 138, 99, 39, 169, 215, 119, 26, 3, 223, 95,
    239, 52, 132, 114, 74, 81, 234, 97, 116, 244, 205, 30, 154, 173, 12, 51, 159, 122, 153, 61,
    226, 236, 178, 229, 55, 181, 220, 191, 194, 160, 126, 168, 82, 131, 18, 180, 245, 163, 22, 246,
    69, 235, 252, 57, 108, 14, 6, 152, 240, 255, 171, 242, 20, 227, 177, 238, 96, 85, 16, 211, 70,
    200, 149, 155, 146, 127, 145, 100, 151, 109, 19, 165, 208, 195, 164, 137, 254, 182, 248, 64,
    201, 45, 209, 5, 147, 207, 210, 113, 162, 83, 225, 9, 31, 15, 231, 115, 37, 58, 53, 24, 49,
    197, 56, 120, 172, 48, 21, 214, 129, 111, 11, 50, 187, 196, 34, 60, 103, 71, 144, 47, 203, 77,
    80, 232, 140, 222, 250, 206, 166, 247, 139, 249, 221, 72, 106, 27, 199, 117, 54, 219, 135, 118,
    40, 79, 41, 251, 46, 93, 212, 92, 233, 148, 28, 121, 63, 123, 158, 105, 59, 29, 42, 143, 23, 0,
    107, 176, 87, 104, 183, 156, 193, 189, 90, 188, 65, 190, 17, 198, 7, 186, 161, 1, 124, 78, 125,
    170, 133, 174, 218, 67, 157, 75, 101, 89, 217, 62, 33, 141, 228, 25, 35, 91, 230, 4, 2, 13, 73,
    86, 167, 237, 84, 243, 44, 185, 66, 130, 110, 150, 142, 216, 88, 112, 36, 224, 136, 202, 76,
    94, 98, 175, 213,
];

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn powf_(x: f32, y: f32) -> f32 {
    powf_impl(x, y)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_DisableRuntimeCPUDetection() {
    disable_runtime_cpu_detection();
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_Matrix3x3_invert(
    src: *const Matrix3x3,
    dst: *mut Matrix3x3,
) -> bool {
    if src.is_null() || dst.is_null() {
        return false;
    }
    match (*src).invert() {
        Some(inv) => {
            *dst = inv;
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_Matrix3x3_concat(
    a: *const Matrix3x3,
    b: *const Matrix3x3,
) -> Matrix3x3 {
    (*a).concat(&*b)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_Matrix3x3_isfinite(m: *const Matrix3x3) -> bool {
    (*m).is_finite()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_AdaptToXYZD50(
    wx: f32,
    wy: f32,
    to_xyzd50: *mut Matrix3x3,
) -> bool {
    if to_xyzd50.is_null() {
        return false;
    }
    match adapt_to_xyzd50(wx, wy) {
        Some(m) => {
            *to_xyzd50 = m;
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_PrimariesToXYZD50(
    rx: f32,
    ry: f32,
    gx: f32,
    gy: f32,
    bx: f32,
    by: f32,
    wx: f32,
    wy: f32,
    to_xyzd50: *mut Matrix3x3,
) -> bool {
    if to_xyzd50.is_null() {
        return false;
    }
    match primaries_to_xyzd50(rx, ry, gx, gy, bx, by, wx, wy) {
        Some(m) => {
            *to_xyzd50 = m;
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_eval(tf: *const TransferFunction, x: f32) -> f32 {
    (*tf).eval(x)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_invert(
    src: *const TransferFunction,
    dst: *mut TransferFunction,
) -> bool {
    match (*src).invert() {
        Some(inv) => {
            *dst = inv;
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_getType(tf: *const TransferFunction) -> i32 {
    (*tf).get_type() as i32
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_isSRGBish(tf: *const TransferFunction) -> bool {
    (*tf).is_srgbish()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_isPQish(tf: *const TransferFunction) -> bool {
    (*tf).is_pqish()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_isHLGish(tf: *const TransferFunction) -> bool {
    (*tf).is_hlgish()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_isPQ(tf: *const TransferFunction) -> bool {
    (*tf).is_pq()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_isHLG(tf: *const TransferFunction) -> bool {
    (*tf).is_hlg()
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_makePQish(
    tf: *mut TransferFunction,
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
) -> bool {
    *tf = TransferFunction::make_pqish(a, b, c, d, e, f);
    true
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_makeScaledHLGish(
    tf: *mut TransferFunction,
    k: f32,
    r: f32,
    g: f32,
    a: f32,
    b: f32,
    c: f32,
) -> bool {
    *tf = TransferFunction::make_scaled_hlgish(k, r, g, a, b, c);
    true
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_makePQ(
    tf: *mut TransferFunction,
    hdr_reference_white_luminance: f32,
) {
    *tf = TransferFunction::make_pq(hdr_reference_white_luminance);
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TransferFunction_makeHLG(
    tf: *mut TransferFunction,
    hdr_reference_white_luminance: f32,
    peak_luminance: f32,
    system_gamma: f32,
) {
    *tf = TransferFunction::make_hlg(hdr_reference_white_luminance, peak_luminance, system_gamma);
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_sRGB_profile() -> *const SkcmsICCProfile {
    &SRGB_PROFILE.0
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_XYZD50_profile() -> *const SkcmsICCProfile {
    &XYZD50_PROFILE.0
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_sRGB_TransferFunction() -> *const TransferFunction {
    &SRGB_PROFILE.0.trc[0].param.parametric
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_sRGB_Inverse_TransferFunction() -> *const TransferFunction {
    &SRGB_INV_TF
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_Identity_TransferFunction() -> *const TransferFunction {
    &IDENTITY_TF
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_MaxRoundtripError(
    curve: *const SkcmsCurve,
    inv_tf: *const TransferFunction,
) -> f32 {
    let c = curve_to_ref(&*curve);
    max_roundtrip_error(&c, &*inv_tf)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_AreApproximateInverses(
    curve: *const SkcmsCurve,
    inv_tf: *const TransferFunction,
) -> bool {
    let c = curve_to_ref(&*curve);
    are_approximate_inverses(&c, &*inv_tf)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_TRCs_AreApproximateInverse(
    profile: *const SkcmsICCProfile,
    inv_tf: *const TransferFunction,
) -> bool {
    if profile.is_null() {
        return false;
    }
    let p = &*profile;
    if !p.has_trc {
        return false;
    }
    let trcs = [
        curve_to_ref(&p.trc[0]),
        curve_to_ref(&p.trc[1]),
        curve_to_ref(&p.trc[2]),
    ];
    trcs_are_approximate_inverse(p.has_trc, &trcs, &*inv_tf)
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_ApproximateCurve(
    curve: *const SkcmsCurve,
    approx: *mut TransferFunction,
    max_error: *mut f32,
) -> bool {
    if curve.is_null() || approx.is_null() || max_error.is_null() {
        return false;
    }
    let c = curve_to_ref(&*curve);
    match approximate_curve(&c) {
        Some((tf, err)) => {
            *approx = tf;
            *max_error = err;
            true
        }
        None => {
            if c.table_entries() >= 2 && c.table_entries() <= MAX_TABLE_ENTRIES {
                *max_error = f32::INFINITY;
            }
            false
        }
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_ParseWithA2BPriority(
    buf: *const u8,
    len: usize,
    priority: *const i32,
    priorities: i32,
    profile: *mut SkcmsICCProfile,
) -> bool {
    if profile.is_null() {
        return false;
    }
    ptr::write_bytes(profile, 0, 1);

    if buf.is_null() || len < skia_rs_skcms::profile::HEADER_SIZE {
        return false;
    }
    let bytes = slice::from_raw_parts(buf, len);
    let prio_slice: &[i32] = if priorities > 0 && !priority.is_null() {
        slice::from_raw_parts(priority, priorities as usize)
    } else {
        &[]
    };

    let (parsed, ok) = parse_with_a2b_priority(bytes, prio_slice);
    write_parsed_profile(&parsed, buf, &mut *profile);
    ok
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_GetTagByIndex(
    profile: *const SkcmsICCProfile,
    idx: u32,
    tag: *mut SkcmsICCTag,
) {
    if profile.is_null() || tag.is_null() {
        return;
    }
    let p = &*profile;
    if p.buffer.is_null() || idx >= p.tag_count {
        return;
    }
    let bytes = slice::from_raw_parts(p.buffer, p.size as usize);
    if let Some(info) = get_tag_by_index(bytes, p.tag_count, idx) {
        (*tag).signature = info.signature;
        (*tag).tag_type = info.tag_type;
        (*tag).size = info.size;
        (*tag).buf = p.buffer.add(info.offset);
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_GetTagBySignature(
    profile: *const SkcmsICCProfile,
    sig: u32,
    tag: *mut SkcmsICCTag,
) -> bool {
    if profile.is_null() || tag.is_null() {
        return false;
    }
    let p = &*profile;
    if p.buffer.is_null() {
        return false;
    }
    let bytes = slice::from_raw_parts(p.buffer, p.size as usize);
    match get_tag_by_signature(bytes, p.tag_count, sig) {
        Some(info) => {
            (*tag).signature = info.signature;
            (*tag).tag_type = info.tag_type;
            (*tag).size = info.size;
            (*tag).buf = p.buffer.add(info.offset);
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_GetCHAD(
    profile: *const SkcmsICCProfile,
    m: *mut Matrix3x3,
) -> bool {
    if profile.is_null() || m.is_null() {
        return false;
    }
    let p = &*profile;
    if p.buffer.is_null() {
        return false;
    }
    let bytes = slice::from_raw_parts(p.buffer, p.size as usize);
    match get_chad(bytes, p.tag_count) {
        Some(mat) => {
            *m = mat;
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_GetWTPT(profile: *const SkcmsICCProfile, xyz: *mut f32) -> bool {
    if profile.is_null() || xyz.is_null() {
        return false;
    }
    let p = &*profile;
    if p.buffer.is_null() {
        return false;
    }
    let bytes = slice::from_raw_parts(p.buffer, p.size as usize);
    match get_wtpt(bytes, p.tag_count) {
        Some(v) => {
            *xyz.add(0) = v[0];
            *xyz.add(1) = v[1];
            *xyz.add(2) = v[2];
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_GetInputChannelCount(profile: *const SkcmsICCProfile) -> i32 {
    let p = &*profile;
    let has_ktrc = if !p.buffer.is_null() {
        let bytes = slice::from_raw_parts(p.buffer, p.size as usize);
        get_tag_by_signature(bytes, p.tag_count, skia_rs_skcms::profile::SIG_KTRC).is_some()
    } else {
        false
    };
    get_input_channel_count(
        p.data_color_space,
        p.has_a2b,
        p.a2b.input_channels,
        p.has_trc,
        has_ktrc,
    )
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_ApproximatelyEqualProfiles(
    a: *const SkcmsICCProfile,
    b: *const SkcmsICCProfile,
) -> bool {
    if a == b {
        return true;
    }
    if a.is_null() || b.is_null() {
        return false;
    }
    let sz = std::mem::size_of::<SkcmsICCProfile>();
    let a_bytes = slice::from_raw_parts(a as *const u8, sz);
    let b_bytes = slice::from_raw_parts(b as *const u8, sz);
    if a_bytes == b_bytes {
        return true;
    }
    let a_ref = profile_to_ref(&*a);
    let b_ref = profile_to_ref(&*b);
    approximately_equal_profiles(&a_ref, &b_ref)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn dispatch_transform<'a>(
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
    #[cfg(target_arch = "x86_64")]
    {
        if runtime_cpu_detection_enabled() && std::is_x86_feature_detected!("avx2") {
            // SAFETY: AVX2 support was verified at runtime above.
            return unsafe {
                transform_avx2(
                    buffers,
                    src_fmt,
                    src_alpha,
                    src_profile,
                    dst_fmt,
                    dst_alpha,
                    dst_profile,
                    same_profile,
                    npixels,
                )
            };
        }
    }
    #[cfg(all(target_arch = "aarch64", target_endian = "little"))]
    {
        if runtime_cpu_detection_enabled() && std::arch::is_aarch64_feature_detected!("neon") {
            // SAFETY: NEON support was verified at runtime above (and is mandatory on AArch64).
            return unsafe {
                transform_neon(
                    buffers,
                    src_fmt,
                    src_alpha,
                    src_profile,
                    dst_fmt,
                    dst_alpha,
                    dst_profile,
                    same_profile,
                    npixels,
                )
            };
        }
    }
    transform(
        buffers,
        src_fmt,
        src_alpha,
        src_profile,
        dst_fmt,
        dst_alpha,
        dst_profile,
        same_profile,
        npixels,
    )
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_Transform(
    src: *const u8,
    src_fmt: u32,
    src_alpha: u32,
    src_profile: *const SkcmsICCProfile,
    dst: *mut u8,
    dst_fmt: u32,
    dst_alpha: u32,
    dst_profile: *const SkcmsICCProfile,
    npixels: usize,
) -> bool {
    let Some(s_fmt) = PixelFormat::from_u32(src_fmt) else {
        return false;
    };
    let Some(d_fmt) = PixelFormat::from_u32(dst_fmt) else {
        return false;
    };
    let Some(s_alpha) = AlphaFormat::from_u32(src_alpha) else {
        return false;
    };
    let Some(d_alpha) = AlphaFormat::from_u32(dst_alpha) else {
        return false;
    };

    let src_bpp = s_fmt.bytes_per_pixel();
    let dst_bpp = d_fmt.bytes_per_pixel();

    let Some(src_bytes) = npixels.checked_mul(src_bpp) else {
        return false;
    };
    let Some(dst_bytes) = npixels.checked_mul(dst_bpp) else {
        return false;
    };
    if dst_bytes > i32::MAX as usize || src_bytes > i32::MAX as usize {
        return false;
    }

    if (dst as *const u8) == src && dst_bpp != src_bpp {
        return false;
    }

    let s_prof_ptr = if src_profile.is_null() {
        &SRGB_PROFILE.0 as *const SkcmsICCProfile
    } else {
        src_profile
    };
    let d_prof_ptr = if dst_profile.is_null() {
        &SRGB_PROFILE.0 as *const SkcmsICCProfile
    } else {
        dst_profile
    };
    let same_profile = s_prof_ptr == d_prof_ptr;

    let s_prof = profile_to_ref(&*s_prof_ptr);
    let d_prof = profile_to_ref(&*d_prof_ptr);

    if npixels == 0 {
        let mut empty = [];
        return dispatch_transform(
            PixelBuffers::Separate {
                src: &[],
                dst: &mut empty,
            },
            s_fmt,
            s_alpha,
            &s_prof,
            d_fmt,
            d_alpha,
            &d_prof,
            same_profile,
            0,
        );
    }

    if (dst as *const u8) == src {
        let buf = slice::from_raw_parts_mut(dst, src_bytes);
        dispatch_transform(
            PixelBuffers::InPlace(buf),
            s_fmt,
            s_alpha,
            &s_prof,
            d_fmt,
            d_alpha,
            &d_prof,
            same_profile,
            npixels,
        )
    } else {
        // Guard against partial buffer overlap so Rust aliasing rules are never violated.
        let src_start = src as usize;
        let src_end = src_start.saturating_add(src_bytes);
        let dst_start = dst as usize;
        let dst_end = dst_start.saturating_add(dst_bytes);
        if src_start < dst_end && dst_start < src_end {
            let src_copy = slice::from_raw_parts(src, src_bytes).to_vec();
            let dst_slice = slice::from_raw_parts_mut(dst, dst_bytes);
            dispatch_transform(
                PixelBuffers::Separate {
                    src: &src_copy,
                    dst: dst_slice,
                },
                s_fmt,
                s_alpha,
                &s_prof,
                d_fmt,
                d_alpha,
                &d_prof,
                same_profile,
                npixels,
            )
        } else {
            let src_slice = slice::from_raw_parts(src, src_bytes);
            let dst_slice = slice::from_raw_parts_mut(dst, dst_bytes);
            dispatch_transform(
                PixelBuffers::Separate {
                    src: src_slice,
                    dst: dst_slice,
                },
                s_fmt,
                s_alpha,
                &s_prof,
                d_fmt,
                d_alpha,
                &d_prof,
                same_profile,
                npixels,
            )
        }
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_MakeUsableAsDestination(profile: *mut SkcmsICCProfile) -> bool {
    if profile.is_null() {
        return false;
    }
    let p = &mut *profile;
    let trcs = if p.has_trc {
        [
            curve_to_ref(&p.trc[0]),
            curve_to_ref(&p.trc[1]),
            curve_to_ref(&p.trc[2]),
        ]
    } else {
        [CurveRef::Parametric(TransferFunction::default()); 3]
    };
    match make_usable_as_destination(p.has_b2a, p.has_trc, p.has_to_xyzd50, &p.to_xyzd50, &trcs) {
        Some(DestinationUsability::AlreadyUsableB2A) => true,
        Some(DestinationUsability::ParametricTfs(tfs)) => {
            for i in 0..3 {
                p.trc[i] = SkcmsCurve::from_tf(tfs[i]);
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "C" fn skcms_MakeUsableAsDestinationWithSingleCurve(
    profile: *mut SkcmsICCProfile,
) -> bool {
    if profile.is_null() {
        return false;
    }
    let p = &mut *profile;
    let trcs = if p.has_trc {
        [
            curve_to_ref(&p.trc[0]),
            curve_to_ref(&p.trc[1]),
            curve_to_ref(&p.trc[2]),
        ]
    } else {
        [CurveRef::Parametric(TransferFunction::default()); 3]
    };
    match make_usable_as_destination_with_single_curve(
        p.has_trc,
        p.has_to_xyzd50,
        &p.to_xyzd50,
        &trcs,
    ) {
        Some(best_tf) => {
            p.has_b2a = false;
            for i in 0..3 {
                p.trc[i] = SkcmsCurve::from_tf(best_tf);
            }
            true
        }
        None => false,
    }
}
