//! ICC profile parsing, tag access, and destination usability preparation
//! matching `modules/skcms/skcms.cc`.

use crate::math::{fabsf_, fmaxf_};
use crate::matrix::{Matrix3x3, Matrix3x4};
use crate::transfer::{
    approximate_curve, are_approximate_inverses, max_roundtrip_error, CurveRef, TransferFunction,
    MAX_TABLE_ENTRIES,
};

/// Maximum CLUT grid points allowed (`SKCMS_MAX_GRID_POINTS`).
pub const MAX_GRID_POINTS: u64 = 350_000_000;

/// Header size (`header_Layout`, 128-byte ICC header + 4-byte tag_count).
pub const HEADER_SIZE: usize = 132;

/// Tag table entry size (`tag_Layout`: sig + offset + size).
pub const TAG_ENTRY_SIZE: usize = 12;

// Public ICC signatures (`skcms_Signature_*`)
pub const SIG_CMYK: u32 = 0x434D_594B;
pub const SIG_GRAY: u32 = 0x4752_4159;
pub const SIG_RGB: u32 = 0x5247_4220;
pub const SIG_LAB: u32 = 0x4C61_6220;
pub const SIG_XYZ: u32 = 0x5859_5A20;
pub const SIG_CIELUV: u32 = 0x4C75_7620;
pub const SIG_YCBCR: u32 = 0x5943_6272;
pub const SIG_CIEYXY: u32 = 0x5978_7920;
pub const SIG_HSV: u32 = 0x4853_5620;
pub const SIG_HLS: u32 = 0x484C_5320;
pub const SIG_CMY: u32 = 0x434D_5920;
pub const SIG_2CLR: u32 = 0x3243_4C52;
pub const SIG_3CLR: u32 = 0x3343_4C52;
pub const SIG_4CLR: u32 = 0x3443_4C52;
pub const SIG_5CLR: u32 = 0x3543_4C52;
pub const SIG_6CLR: u32 = 0x3643_4C52;
pub const SIG_7CLR: u32 = 0x3743_4C52;
pub const SIG_8CLR: u32 = 0x3843_4C52;
pub const SIG_9CLR: u32 = 0x3943_4C52;
pub const SIG_10CLR: u32 = 0x4143_4C52;
pub const SIG_11CLR: u32 = 0x4243_4C52;
pub const SIG_12CLR: u32 = 0x4343_4C52;
pub const SIG_13CLR: u32 = 0x4443_4C52;
pub const SIG_14CLR: u32 = 0x4543_4C52;
pub const SIG_15CLR: u32 = 0x4643_4C52;

// Internal ICC signatures
pub const SIG_ACSP: u32 = 0x6163_7370;
pub const SIG_RTRC: u32 = 0x7254_5243;
pub const SIG_GTRC: u32 = 0x6754_5243;
pub const SIG_BTRC: u32 = 0x6254_5243;
pub const SIG_KTRC: u32 = 0x6B54_5243;
pub const SIG_RXYZ: u32 = 0x7258_595A;
pub const SIG_GXYZ: u32 = 0x6758_595A;
pub const SIG_BXYZ: u32 = 0x6258_595A;
pub const SIG_A2B0: u32 = 0x4132_4230;
pub const SIG_B2A0: u32 = 0x4232_4130;
pub const SIG_CHAD: u32 = 0x6368_6164;
pub const SIG_WTPT: u32 = 0x7774_7074;
pub const SIG_CICP: u32 = 0x6369_6370;
pub const SIG_HAGC: u32 = 0x4841_4743;
pub const SIG_CURV: u32 = 0x6375_7276;
pub const SIG_HAGC_TYPE: u32 = 0x6861_6763;
pub const SIG_MFT1: u32 = 0x6D66_7431;
pub const SIG_MFT2: u32 = 0x6D66_7432;
pub const SIG_MAB: u32 = 0x6D41_4220;
pub const SIG_MBA: u32 = 0x6D42_4120;
pub const SIG_PARA: u32 = 0x7061_7261;
pub const SIG_SF32: u32 = 0x7366_3332;

/// 252 random bytes used for ICC profile equivalence testing (`skcms_252_random_bytes`).
pub const SKCMS_252_RANDOM_BYTES: [u8; 252] = [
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

/// ABI-identical to `skcms_CICP`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CICP {
    pub color_primaries: u8,
    pub transfer_characteristics: u8,
    pub matrix_coefficients: u8,
    pub video_full_range_flag: u8,
}

/// Metadata for a parsed ICC tag pointing into the profile buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagInfo {
    pub signature: u32,
    pub tag_type: u32,
    pub size: u32,
    pub offset: usize,
}

/// Safe offset-based representation of a parsed curve inside a profile buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParsedCurve {
    Parametric(TransferFunction),
    Table8 { entries: u32, offset: usize },
    Table16 { entries: u32, offset: usize },
}

impl Default for ParsedCurve {
    fn default() -> Self {
        ParsedCurve::Parametric(TransferFunction::default())
    }
}

/// Safe offset-based representation of a parsed `skcms_A2B`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParsedA2B {
    pub input_curves: [ParsedCurve; 4],
    pub grid_8_offset: Option<usize>,
    pub grid_16_offset: Option<usize>,
    pub input_channels: u32,
    pub grid_points: [u8; 4],
    pub matrix_curves: [ParsedCurve; 3],
    pub matrix: Matrix3x4,
    pub matrix_channels: u32,
    pub output_channels: u32,
    pub output_curves: [ParsedCurve; 3],
}

/// Safe offset-based representation of a parsed `skcms_B2A`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParsedB2A {
    pub input_curves: [ParsedCurve; 3],
    pub input_channels: u32,
    pub matrix_channels: u32,
    pub matrix_curves: [ParsedCurve; 3],
    pub matrix: Matrix3x4,
    pub output_curves: [ParsedCurve; 4],
    pub grid_8_offset: Option<usize>,
    pub grid_16_offset: Option<usize>,
    pub grid_points: [u8; 4],
    pub output_channels: u32,
}

/// Safe offset-based representation of a parsed `skcms_HAGC`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ParsedHAGC {
    pub size: u32,
    pub offset: Option<usize>,
}

/// Safe offset-based representation of a parsed `skcms_ICCProfile`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParsedProfile {
    pub size: u32,
    pub data_color_space: u32,
    pub pcs: u32,
    pub tag_count: u32,
    pub trc: [ParsedCurve; 3],
    pub to_xyzd50: Matrix3x3,
    pub a2b: ParsedA2B,
    pub b2a: ParsedB2A,
    pub cicp: CICP,
    pub hagc: ParsedHAGC,
    pub has_trc: bool,
    pub has_to_xyzd50: bool,
    pub has_a2b: bool,
    pub has_b2a: bool,
    pub has_cicp: bool,
    pub has_hagc: bool,
}

#[inline]
fn read_big_u16(buf: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([buf[off], buf[off + 1]])
}

#[inline]
fn read_big_u32(buf: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

#[inline]
fn read_big_i32(buf: &[u8], off: usize) -> i32 {
    read_big_u32(buf, off) as i32
}

#[inline]
fn read_big_fixed(buf: &[u8], off: usize) -> f32 {
    (read_big_i32(buf, off) as f32) * (1.0f32 / 65536.0f32)
}

/// Reads the `idx`-th tag from a validated profile buffer. Matches `skcms_GetTagByIndex`.
pub fn get_tag_by_index(buffer: &[u8], tag_count: u32, idx: u32) -> Option<TagInfo> {
    if idx >= tag_count {
        return None;
    }
    let entry_off = HEADER_SIZE.checked_add((idx as usize).checked_mul(TAG_ENTRY_SIZE)?)?;
    if entry_off.checked_add(TAG_ENTRY_SIZE)? > buffer.len() {
        return None;
    }
    let signature = read_big_u32(buffer, entry_off);
    let offset = read_big_u32(buffer, entry_off + 4) as usize;
    let size = read_big_u32(buffer, entry_off + 8);
    if offset.checked_add(4)? > buffer.len() {
        return None;
    }
    let tag_type = read_big_u32(buffer, offset);
    Some(TagInfo {
        signature,
        tag_type,
        size,
        offset,
    })
}

/// Finds a tag by signature in a validated profile buffer. Matches `skcms_GetTagBySignature`.
pub fn get_tag_by_signature(buffer: &[u8], tag_count: u32, sig: u32) -> Option<TagInfo> {
    for i in 0..tag_count {
        let entry_off = HEADER_SIZE.checked_add((i as usize).checked_mul(TAG_ENTRY_SIZE)?)?;
        if entry_off.checked_add(TAG_ENTRY_SIZE)? > buffer.len() {
            return None;
        }
        if read_big_u32(buffer, entry_off) == sig {
            let offset = read_big_u32(buffer, entry_off + 4) as usize;
            let size = read_big_u32(buffer, entry_off + 8);
            if offset.checked_add(4)? > buffer.len() {
                return None;
            }
            let tag_type = read_big_u32(buffer, offset);
            return Some(TagInfo {
                signature: sig,
                tag_type,
                size,
                offset,
            });
        }
    }
    None
}

/// Parses the CHAD (`sf32`) tag. Matches `skcms_GetCHAD`.
pub fn get_chad(buffer: &[u8], tag_count: u32) -> Option<Matrix3x3> {
    let tag = get_tag_by_signature(buffer, tag_count, SIG_CHAD)?;
    // sf32_Layout: type[4] + reserved[4] + values[36] = 44 bytes
    if tag.tag_type != SIG_SF32 || tag.size < 44 {
        return None;
    }
    if tag.offset.checked_add(44)? > buffer.len() {
        return None;
    }
    let mut m = Matrix3x3::default();
    let mut off = tag.offset + 8;
    for r in 0..3 {
        for c in 0..3 {
            m.vals[r][c] = read_big_fixed(buffer, off);
            off += 4;
        }
    }
    Some(m)
}

fn read_tag_xyz(buffer: &[u8], tag: &TagInfo) -> Option<[f32; 3]> {
    // XYZ_Layout: type[4] + reserved[4] + X[4] + Y[4] + Z[4] = 20 bytes
    if tag.tag_type != SIG_XYZ || tag.size < 20 {
        return None;
    }
    if tag.offset.checked_add(20)? > buffer.len() {
        return None;
    }
    Some([
        read_big_fixed(buffer, tag.offset + 8),
        read_big_fixed(buffer, tag.offset + 12),
        read_big_fixed(buffer, tag.offset + 16),
    ])
}

/// Parses the WTPT (`XYZ `) tag. Matches `skcms_GetWTPT`.
pub fn get_wtpt(buffer: &[u8], tag_count: u32) -> Option<[f32; 3]> {
    let tag = get_tag_by_signature(buffer, tag_count, SIG_WTPT)?;
    read_tag_xyz(buffer, &tag)
}

fn data_color_space_channel_count(data_color_space: u32) -> i32 {
    match data_color_space {
        SIG_CMYK => 4,
        SIG_GRAY => 1,
        SIG_RGB | SIG_LAB | SIG_XYZ | SIG_CIELUV | SIG_YCBCR | SIG_CIEYXY | SIG_HSV | SIG_HLS
        | SIG_CMY | SIG_3CLR => 3,
        SIG_2CLR => 2,
        SIG_4CLR => 4,
        SIG_5CLR => 5,
        SIG_6CLR => 6,
        SIG_7CLR => 7,
        SIG_8CLR => 8,
        SIG_9CLR => 9,
        SIG_10CLR => 10,
        SIG_11CLR => 11,
        SIG_12CLR => 12,
        SIG_13CLR => 13,
        SIG_14CLR => 14,
        SIG_15CLR => 15,
        _ => -1,
    }
}

/// Matches `skcms_GetInputChannelCount`.
pub fn get_input_channel_count(
    data_color_space: u32,
    has_a2b: bool,
    a2b_input_channels: u32,
    has_trc: bool,
    has_ktrc_tag: bool,
) -> i32 {
    let a2b_count = if has_a2b {
        if a2b_input_channels != 0 {
            a2b_input_channels as i32
        } else {
            3
        }
    } else {
        0
    };

    let trc_count = if has_ktrc_tag {
        1
    } else if has_trc {
        3
    } else {
        0
    };

    let dcs_count = data_color_space_channel_count(data_color_space);
    if dcs_count < 0 {
        return -1;
    }
    if a2b_count > 0 && a2b_count != dcs_count {
        return -1;
    }
    if trc_count > 0 && trc_count != dcs_count {
        return -1;
    }
    dcs_count
}

fn read_to_xyzd50(
    buffer: &[u8],
    r_xyz: &TagInfo,
    g_xyz: &TagInfo,
    b_xyz: &TagInfo,
) -> Option<Matrix3x3> {
    let r = read_tag_xyz(buffer, r_xyz)?;
    let g = read_tag_xyz(buffer, g_xyz)?;
    let b = read_tag_xyz(buffer, b_xyz)?;
    Some(Matrix3x3 {
        vals: [
            [r[0], g[0], b[0]],
            [r[1], g[1], b[1]],
            [r[2], g[2], b[2]],
        ],
    })
}

fn read_curve_para(buffer: &[u8], abs_off: usize, size: u32) -> Option<(ParsedCurve, u32)> {
    // para_Layout fixed size = 12
    const FIXED: u32 = 12;
    if size < FIXED {
        return None;
    }
    let function_type = read_big_u16(buffer, abs_off + 8);
    if function_type > 4 {
        return None;
    }
    const CURVE_BYTES: [u32; 5] = [4, 12, 16, 20, 28];
    let total = FIXED + CURVE_BYTES[function_type as usize];
    if size < total {
        return None;
    }

    let var = abs_off + FIXED as usize;
    let mut tf = TransferFunction {
        g: read_big_fixed(buffer, var),
        a: 1.0f32,
        b: 0.0f32,
        c: 0.0f32,
        d: 0.0f32,
        e: 0.0f32,
        f: 0.0f32,
    };

    match function_type {
        0 => {}
        1 => {
            tf.a = read_big_fixed(buffer, var + 4);
            tf.b = read_big_fixed(buffer, var + 8);
            if tf.a == 0.0f32 {
                return None;
            }
            tf.d = -tf.b / tf.a;
        }
        2 => {
            tf.a = read_big_fixed(buffer, var + 4);
            tf.b = read_big_fixed(buffer, var + 8);
            tf.e = read_big_fixed(buffer, var + 12);
            if tf.a == 0.0f32 {
                return None;
            }
            tf.d = -tf.b / tf.a;
            tf.f = tf.e;
        }
        3 => {
            tf.a = read_big_fixed(buffer, var + 4);
            tf.b = read_big_fixed(buffer, var + 8);
            tf.c = read_big_fixed(buffer, var + 12);
            tf.d = read_big_fixed(buffer, var + 16);
        }
        4 => {
            tf.a = read_big_fixed(buffer, var + 4);
            tf.b = read_big_fixed(buffer, var + 8);
            tf.c = read_big_fixed(buffer, var + 12);
            tf.d = read_big_fixed(buffer, var + 16);
            tf.e = read_big_fixed(buffer, var + 20);
            tf.f = read_big_fixed(buffer, var + 24);
        }
        _ => return None,
    }

    if !tf.is_srgbish() {
        return None;
    }
    Some((ParsedCurve::Parametric(tf), total))
}

fn read_curve_curv(buffer: &[u8], abs_off: usize, size: u32) -> Option<(ParsedCurve, u32)> {
    // curv_Layout fixed size = 12
    const FIXED: u64 = 12;
    if (size as u64) < FIXED {
        return None;
    }
    let value_count = read_big_u32(buffer, abs_off + 8);
    let total = FIXED + (value_count as u64) * 2;
    if (size as u64) < total {
        return None;
    }
    let total_u32 = total as u32;

    if value_count < 2 {
        let g = if value_count == 0 {
            1.0f32
        } else {
            (read_big_u16(buffer, abs_off + 12) as f32) * (1.0f32 / 256.0f32)
        };
        let tf = TransferFunction {
            g,
            a: 1.0f32,
            b: 0.0f32,
            c: 0.0f32,
            d: 0.0f32,
            e: 0.0f32,
            f: 0.0f32,
        };
        return Some((ParsedCurve::Parametric(tf), total_u32));
    }
    if value_count > MAX_TABLE_ENTRIES {
        return None;
    }
    Some((
        ParsedCurve::Table16 {
            entries: value_count,
            offset: abs_off + 12,
        },
        total_u32,
    ))
}

fn read_curve(buffer: &[u8], abs_off: usize, size: u32) -> Option<(ParsedCurve, u32)> {
    if size < 4 || abs_off.checked_add(size as usize)? > buffer.len() {
        return None;
    }
    let tag_type = read_big_u32(buffer, abs_off);
    if tag_type == SIG_PARA {
        read_curve_para(buffer, abs_off, size)
    } else if tag_type == SIG_CURV {
        read_curve_curv(buffer, abs_off, size)
    } else {
        None
    }
}

fn read_curves(
    buffer: &[u8],
    tag_abs_off: usize,
    tag_size: u32,
    mut curve_offset: u32,
    curves: &mut [ParsedCurve],
) -> bool {
    for curve in curves.iter_mut() {
        if curve_offset > tag_size {
            return false;
        }
        let Some((parsed, mut curve_bytes)) =
            read_curve(buffer, tag_abs_off + curve_offset as usize, tag_size - curve_offset)
        else {
            return false;
        };
        *curve = parsed;

        if curve_bytes > u32::MAX - 3 {
            return false;
        }
        curve_bytes = (curve_bytes + 3) & !3u32;

        let new_offset_64 = (curve_offset as u64) + (curve_bytes as u64);
        let new_offset = new_offset_64 as u32;
        if new_offset_64 != new_offset as u64 {
            return false;
        }
        curve_offset = new_offset;
    }
    true
}

fn init_mft_tables_a2b(
    table_base_abs: usize,
    max_tables_len: u64,
    byte_width: u32,
    input_table_entries: u32,
    output_table_entries: u32,
    out: &mut ParsedA2B,
) -> bool {
    let byte_len_per_input_table = input_table_entries * byte_width;
    let byte_len_per_output_table = output_table_entries * byte_width;

    let byte_len_all_input_tables = out.input_channels * byte_len_per_input_table;
    let byte_len_all_output_tables = out.output_channels * byte_len_per_output_table;

    let mut grid_size: u64 = (out.output_channels as u64) * (byte_width as u64);
    for axis in 0..out.input_channels as usize {
        grid_size *= out.grid_points[axis] as u64;
    }

    if max_tables_len
        < (byte_len_all_input_tables as u64) + grid_size + (byte_len_all_output_tables as u64)
    {
        return false;
    }

    for i in 0..out.input_channels as usize {
        let off = table_base_abs + i * (byte_len_per_input_table as usize);
        out.input_curves[i] = if byte_width == 1 {
            ParsedCurve::Table8 {
                entries: input_table_entries,
                offset: off,
            }
        } else {
            ParsedCurve::Table16 {
                entries: input_table_entries,
                offset: off,
            }
        };
    }

    let grid_off = table_base_abs + (byte_len_all_input_tables as usize);
    if byte_width == 1 {
        out.grid_8_offset = Some(grid_off);
        out.grid_16_offset = None;
    } else {
        out.grid_8_offset = None;
        out.grid_16_offset = Some(grid_off);
    }

    let output_table_base = grid_off + (grid_size as usize);
    for i in 0..out.output_channels as usize {
        let off = output_table_base + i * (byte_len_per_output_table as usize);
        out.output_curves[i] = if byte_width == 1 {
            ParsedCurve::Table8 {
                entries: output_table_entries,
                offset: off,
            }
        } else {
            ParsedCurve::Table16 {
                entries: output_table_entries,
                offset: off,
            }
        };
    }

    true
}

fn init_mft_tables_b2a(
    table_base_abs: usize,
    max_tables_len: u64,
    byte_width: u32,
    input_table_entries: u32,
    output_table_entries: u32,
    out: &mut ParsedB2A,
) -> bool {
    let byte_len_per_input_table = input_table_entries * byte_width;
    let byte_len_per_output_table = output_table_entries * byte_width;

    let byte_len_all_input_tables = out.input_channels * byte_len_per_input_table;
    let byte_len_all_output_tables = out.output_channels * byte_len_per_output_table;

    let mut grid_size: u64 = (out.output_channels as u64) * (byte_width as u64);
    for axis in 0..out.input_channels as usize {
        grid_size *= out.grid_points[axis] as u64;
    }

    if max_tables_len
        < (byte_len_all_input_tables as u64) + grid_size + (byte_len_all_output_tables as u64)
    {
        return false;
    }

    for i in 0..out.input_channels as usize {
        let off = table_base_abs + i * (byte_len_per_input_table as usize);
        out.input_curves[i] = if byte_width == 1 {
            ParsedCurve::Table8 {
                entries: input_table_entries,
                offset: off,
            }
        } else {
            ParsedCurve::Table16 {
                entries: input_table_entries,
                offset: off,
            }
        };
    }

    let grid_off = table_base_abs + (byte_len_all_input_tables as usize);
    if byte_width == 1 {
        out.grid_8_offset = Some(grid_off);
        out.grid_16_offset = None;
    } else {
        out.grid_8_offset = None;
        out.grid_16_offset = Some(grid_off);
    }

    let output_table_base = grid_off + (grid_size as usize);
    for i in 0..out.output_channels as usize {
        let off = output_table_base + i * (byte_len_per_output_table as usize);
        out.output_curves[i] = if byte_width == 1 {
            ParsedCurve::Table8 {
                entries: output_table_entries,
                offset: off,
            }
        } else {
            ParsedCurve::Table16 {
                entries: output_table_entries,
                offset: off,
            }
        };
    }

    true
}

fn read_mft_common_a2b(buffer: &[u8], tag_abs: usize, out: &mut ParsedA2B) -> bool {
    out.matrix_channels = 0;
    out.input_channels = buffer[tag_abs + 8] as u32;
    out.output_channels = buffer[tag_abs + 9] as u32;
    let gp = buffer[tag_abs + 10];

    if out.output_channels != 3 {
        return false;
    }
    if out.input_channels < 1 || out.input_channels > 4 {
        return false;
    }

    let mut total_grid_points: u64 = 1;
    for i in 0..out.input_channels as usize {
        out.grid_points[i] = gp;
        total_grid_points *= gp as u64;
    }
    if out.grid_points[0] < 2 || total_grid_points > MAX_GRID_POINTS {
        return false;
    }
    true
}

fn read_mft_common_b2a(buffer: &[u8], tag_abs: usize, out: &mut ParsedB2A) -> bool {
    out.matrix_channels = 0;
    out.input_channels = buffer[tag_abs + 8] as u32;
    out.output_channels = buffer[tag_abs + 9] as u32;
    let gp = buffer[tag_abs + 10];

    if out.input_channels != 3 {
        return false;
    }
    if out.output_channels < 3 || out.output_channels > 4 {
        return false;
    }

    let mut total_grid_points: u64 = 1;
    for i in 0..out.input_channels as usize {
        out.grid_points[i] = gp;
        total_grid_points *= gp as u64;
    }
    if out.grid_points[0] < 2 || total_grid_points > MAX_GRID_POINTS {
        return false;
    }
    true
}

fn read_tag_mft1_a2b(buffer: &[u8], tag: &TagInfo, out: &mut ParsedA2B) -> bool {
    // mft1_Layout fixed size = 48
    if tag.size < 48 {
        return false;
    }
    if !read_mft_common_a2b(buffer, tag.offset, out) {
        return false;
    }
    init_mft_tables_a2b(tag.offset + 48, (tag.size - 48) as u64, 1, 256, 256, out)
}

fn read_tag_mft2_a2b(buffer: &[u8], tag: &TagInfo, out: &mut ParsedA2B) -> bool {
    // mft2_Layout fixed size = 52
    if tag.size < 52 {
        return false;
    }
    if !read_mft_common_a2b(buffer, tag.offset, out) {
        return false;
    }
    let input_table_entries = read_big_u16(buffer, tag.offset + 48) as u32;
    let output_table_entries = read_big_u16(buffer, tag.offset + 50) as u32;
    if !(2..=4096).contains(&input_table_entries) || !(2..=4096).contains(&output_table_entries) {
        return false;
    }
    init_mft_tables_a2b(
        tag.offset + 52,
        (tag.size - 52) as u64,
        2,
        input_table_entries,
        output_table_entries,
        out,
    )
}

fn read_tag_mft1_b2a(buffer: &[u8], tag: &TagInfo, out: &mut ParsedB2A) -> bool {
    if tag.size < 48 {
        return false;
    }
    if !read_mft_common_b2a(buffer, tag.offset, out) {
        return false;
    }
    init_mft_tables_b2a(tag.offset + 48, (tag.size - 48) as u64, 1, 256, 256, out)
}

fn read_tag_mft2_b2a(buffer: &[u8], tag: &TagInfo, out: &mut ParsedB2A) -> bool {
    if tag.size < 52 {
        return false;
    }
    if !read_mft_common_b2a(buffer, tag.offset, out) {
        return false;
    }
    let input_table_entries = read_big_u16(buffer, tag.offset + 48) as u32;
    let output_table_entries = read_big_u16(buffer, tag.offset + 50) as u32;
    if !(2..=4096).contains(&input_table_entries) || !(2..=4096).contains(&output_table_entries) {
        return false;
    }
    init_mft_tables_b2a(
        tag.offset + 52,
        (tag.size - 52) as u64,
        2,
        input_table_entries,
        output_table_entries,
        out,
    )
}

fn read_matrix_3x4(buffer: &[u8], mtx_off: usize, encoding_factor: f32) -> Matrix3x4 {
    Matrix3x4 {
        vals: [
            [
                encoding_factor * read_big_fixed(buffer, mtx_off),
                encoding_factor * read_big_fixed(buffer, mtx_off + 4),
                encoding_factor * read_big_fixed(buffer, mtx_off + 8),
                encoding_factor * read_big_fixed(buffer, mtx_off + 36),
            ],
            [
                encoding_factor * read_big_fixed(buffer, mtx_off + 12),
                encoding_factor * read_big_fixed(buffer, mtx_off + 16),
                encoding_factor * read_big_fixed(buffer, mtx_off + 20),
                encoding_factor * read_big_fixed(buffer, mtx_off + 40),
            ],
            [
                encoding_factor * read_big_fixed(buffer, mtx_off + 24),
                encoding_factor * read_big_fixed(buffer, mtx_off + 28),
                encoding_factor * read_big_fixed(buffer, mtx_off + 32),
                encoding_factor * read_big_fixed(buffer, mtx_off + 44),
            ],
        ],
    }
}

fn read_tag_mab(buffer: &[u8], tag: &TagInfo, a2b: &mut ParsedA2B, pcs_is_xyz: bool) -> bool {
    // mAB_or_mBA_Layout size = 32
    if tag.size < 32 {
        return false;
    }
    let off = tag.offset;
    a2b.input_channels = buffer[off + 8] as u32;
    a2b.output_channels = buffer[off + 9] as u32;

    if a2b.output_channels != 3 {
        return false;
    }
    if a2b.input_channels > 4 {
        return false;
    }

    let b_curve_offset = read_big_u32(buffer, off + 12);
    let matrix_offset = read_big_u32(buffer, off + 16);
    let m_curve_offset = read_big_u32(buffer, off + 20);
    let clut_offset = read_big_u32(buffer, off + 24);
    let a_curve_offset = read_big_u32(buffer, off + 28);

    if b_curve_offset == 0 {
        return false;
    }
    if !read_curves(
        buffer,
        off,
        tag.size,
        b_curve_offset,
        &mut a2b.output_curves[..a2b.output_channels as usize],
    ) {
        return false;
    }

    if m_curve_offset != 0 {
        if matrix_offset == 0 {
            return false;
        }
        a2b.matrix_channels = a2b.output_channels;
        if !read_curves(
            buffer,
            off,
            tag.size,
            m_curve_offset,
            &mut a2b.matrix_curves[..a2b.matrix_channels as usize],
        ) {
            return false;
        }
        if (tag.size as u64) < (matrix_offset as u64) + 12 * 4 {
            return false;
        }
        let encoding_factor = if pcs_is_xyz {
            65535.0f32 / 32768.0f32
        } else {
            1.0f32
        };
        a2b.matrix = read_matrix_3x4(buffer, off + matrix_offset as usize, encoding_factor);
    } else {
        if matrix_offset != 0 {
            return false;
        }
        a2b.matrix_channels = 0;
    }

    if a_curve_offset != 0 {
        if clut_offset == 0 {
            return false;
        }
        if !read_curves(
            buffer,
            off,
            tag.size,
            a_curve_offset,
            &mut a2b.input_curves[..a2b.input_channels as usize],
        ) {
            return false;
        }

        // CLUT_Layout fixed size = 20
        const CLUT_FIXED: u64 = 20;
        if (tag.size as u64) < (clut_offset as u64) + CLUT_FIXED {
            return false;
        }
        let clut_abs = off + clut_offset as usize;
        let byte_width = buffer[clut_abs + 16];
        if byte_width == 1 {
            a2b.grid_8_offset = Some(clut_abs + 20);
            a2b.grid_16_offset = None;
        } else if byte_width == 2 {
            a2b.grid_8_offset = None;
            a2b.grid_16_offset = Some(clut_abs + 20);
        } else {
            return false;
        }

        let mut grid_size: u64 = (a2b.output_channels as u64) * (byte_width as u64);
        let mut total_grid_points: u64 = 1;
        for i in 0..a2b.input_channels as usize {
            a2b.grid_points[i] = buffer[clut_abs + i];
            if a2b.grid_points[i] < 2 {
                return false;
            }
            grid_size *= a2b.grid_points[i] as u64;
            total_grid_points *= a2b.grid_points[i] as u64;
        }
        if total_grid_points > MAX_GRID_POINTS {
            return false;
        }

        let table_size = (clut_offset as u64) + CLUT_FIXED + grid_size;
        if table_size > tag.size as u64 {
            return false;
        }

        // Match skcms.cc slack check (gather_24 / gather_48 read 1 or 2 extra bytes).
        let slack: u64 = if a2b.output_channels == 3 {
            if byte_width == 1 {
                1
            } else {
                2
            }
        } else {
            0
        };
        if (off as u64) + table_size + slack > buffer.len() as u64 {
            return false;
        }
    } else {
        if clut_offset != 0 {
            return false;
        }
        if a2b.input_channels != a2b.output_channels {
            return false;
        }
        a2b.input_channels = 0;
    }

    true
}

fn read_tag_mba(buffer: &[u8], tag: &TagInfo, b2a: &mut ParsedB2A, pcs_is_xyz: bool) -> bool {
    if tag.size < 32 {
        return false;
    }
    let off = tag.offset;
    b2a.input_channels = buffer[off + 8] as u32;
    b2a.output_channels = buffer[off + 9] as u32;

    if b2a.input_channels != 3 {
        return false;
    }
    if b2a.output_channels < 3 || b2a.output_channels > 4 {
        return false;
    }

    let b_curve_offset = read_big_u32(buffer, off + 12);
    let matrix_offset = read_big_u32(buffer, off + 16);
    let m_curve_offset = read_big_u32(buffer, off + 20);
    let clut_offset = read_big_u32(buffer, off + 24);
    let a_curve_offset = read_big_u32(buffer, off + 28);

    if b_curve_offset == 0 {
        return false;
    }
    if !read_curves(
        buffer,
        off,
        tag.size,
        b_curve_offset,
        &mut b2a.input_curves[..b2a.input_channels as usize],
    ) {
        return false;
    }

    if m_curve_offset != 0 {
        if matrix_offset == 0 {
            return false;
        }
        b2a.matrix_channels = b2a.input_channels;
        if !read_curves(
            buffer,
            off,
            tag.size,
            m_curve_offset,
            &mut b2a.matrix_curves[..b2a.matrix_channels as usize],
        ) {
            return false;
        }
        if (tag.size as u64) < (matrix_offset as u64) + 12 * 4 {
            return false;
        }
        let encoding_factor = if pcs_is_xyz {
            32768.0f32 / 65535.0f32
        } else {
            1.0f32
        };
        b2a.matrix = read_matrix_3x4(buffer, off + matrix_offset as usize, encoding_factor);
    } else {
        if matrix_offset != 0 {
            return false;
        }
        b2a.matrix_channels = 0;
    }

    if a_curve_offset != 0 {
        if clut_offset == 0 {
            return false;
        }
        if !read_curves(
            buffer,
            off,
            tag.size,
            a_curve_offset,
            &mut b2a.output_curves[..b2a.output_channels as usize],
        ) {
            return false;
        }

        const CLUT_FIXED: u64 = 20;
        if (tag.size as u64) < (clut_offset as u64) + CLUT_FIXED {
            return false;
        }
        let clut_abs = off + clut_offset as usize;
        let byte_width = buffer[clut_abs + 16];
        if byte_width == 1 {
            b2a.grid_8_offset = Some(clut_abs + 20);
            b2a.grid_16_offset = None;
        } else if byte_width == 2 {
            b2a.grid_8_offset = None;
            b2a.grid_16_offset = Some(clut_abs + 20);
        } else {
            return false;
        }

        let mut grid_size: u64 = (b2a.output_channels as u64) * (byte_width as u64);
        let mut total_grid_points: u64 = 1;
        for i in 0..b2a.input_channels as usize {
            b2a.grid_points[i] = buffer[clut_abs + i];
            if b2a.grid_points[i] < 2 {
                return false;
            }
            grid_size *= b2a.grid_points[i] as u64;
            total_grid_points *= b2a.grid_points[i] as u64;
        }
        if total_grid_points > MAX_GRID_POINTS {
            return false;
        }

        let table_size = (clut_offset as u64) + CLUT_FIXED + grid_size;
        if (tag.size as u64) < table_size {
            return false;
        }

        let slack: u64 = if b2a.output_channels == 3 {
            if byte_width == 1 {
                1
            } else {
                2
            }
        } else {
            0
        };
        if (off as u64) + table_size + slack > buffer.len() as u64 {
            return false;
        }
    } else {
        if clut_offset != 0 {
            return false;
        }
        if b2a.input_channels != b2a.output_channels {
            return false;
        }
        b2a.output_channels = 0;
    }

    true
}

fn read_a2b(buffer: &[u8], tag: &TagInfo, a2b: &mut ParsedA2B, pcs_is_xyz: bool) -> bool {
    match tag.tag_type {
        SIG_MFT1 => read_tag_mft1_a2b(buffer, tag, a2b),
        SIG_MFT2 => read_tag_mft2_a2b(buffer, tag, a2b),
        SIG_MAB => read_tag_mab(buffer, tag, a2b, pcs_is_xyz),
        _ => false,
    }
}

fn read_b2a(buffer: &[u8], tag: &TagInfo, b2a: &mut ParsedB2A, pcs_is_xyz: bool) -> bool {
    match tag.tag_type {
        SIG_MFT1 => read_tag_mft1_b2a(buffer, tag, b2a),
        SIG_MFT2 => read_tag_mft2_b2a(buffer, tag, b2a),
        SIG_MBA => read_tag_mba(buffer, tag, b2a, pcs_is_xyz),
        _ => false,
    }
}

fn read_cicp(buffer: &[u8], tag: &TagInfo) -> Option<CICP> {
    // CICP_Layout size = 12
    if tag.tag_type != SIG_CICP || tag.size < 12 {
        return None;
    }
    Some(CICP {
        color_primaries: buffer[tag.offset + 8],
        transfer_characteristics: buffer[tag.offset + 9],
        matrix_coefficients: buffer[tag.offset + 10],
        video_full_range_flag: buffer[tag.offset + 11],
    })
}

fn read_hagc(buffer: &[u8], tag: &TagInfo) -> Option<ParsedHAGC> {
    // HAGC_Layout size = 12
    if tag.tag_type != SIG_HAGC_TYPE || tag.size < 12 {
        return None;
    }
    let size = read_big_u32(buffer, tag.offset + 8);
    if size > tag.size - 12 {
        return None;
    }
    Some(ParsedHAGC {
        size,
        offset: Some(tag.offset + 12),
    })
}

/// Parses an ICC profile with explicit A2B/B2A rendering intent priority.
/// Returns `(parsed_profile, ok)`. Even when `ok` is `false`, `parsed_profile`
/// reflects the fields populated up to the point of failure (matching C++ `skcms_ParseWithA2BPriority`).
pub fn parse_with_a2b_priority(buf: &[u8], priority: &[i32]) -> (ParsedProfile, bool) {
    let mut profile = ParsedProfile::default();

    if buf.len() < HEADER_SIZE {
        return (profile, false);
    }

    profile.size = read_big_u32(buf, 0);
    let version = read_big_u32(buf, 8);
    profile.data_color_space = read_big_u32(buf, 16);
    profile.pcs = read_big_u32(buf, 20);
    let signature = read_big_u32(buf, 36);
    let illuminant_x = read_big_fixed(buf, 68);
    let illuminant_y = read_big_fixed(buf, 72);
    let illuminant_z = read_big_fixed(buf, 76);
    profile.tag_count = read_big_u32(buf, 128);

    let tag_table_size = (profile.tag_count as u64) * (TAG_ENTRY_SIZE as u64);
    if signature != SIG_ACSP
        || (profile.size as usize) > buf.len()
        || (profile.size as u64) < (HEADER_SIZE as u64) + tag_table_size
        || (version >> 24) > 4
    {
        return (profile, false);
    }

    if fabsf_(illuminant_x - 0.9642f32) > 0.0100f32
        || fabsf_(illuminant_y - 1.0000f32) > 0.0100f32
        || fabsf_(illuminant_z - 0.8249f32) > 0.0100f32
    {
        return (profile, false);
    }

    for i in 0..profile.tag_count {
        let entry_off = HEADER_SIZE + (i as usize) * TAG_ENTRY_SIZE;
        let tag_offset = read_big_u32(buf, entry_off + 4);
        let tag_size = read_big_u32(buf, entry_off + 8);
        let tag_end = (tag_offset as u64) + (tag_size as u64);
        if tag_size < 4 || tag_end > (profile.size as u64) {
            return (profile, false);
        }
    }

    if profile.pcs != SIG_XYZ && profile.pcs != SIG_LAB {
        return (profile, false);
    }

    let pcs_is_xyz = profile.pcs == SIG_XYZ;

    if profile.data_color_space == SIG_GRAY {
        if let Some(ktrc) = get_tag_by_signature(buf, profile.tag_count, SIG_KTRC) {
            let Some((curve, _)) = read_curve(buf, ktrc.offset, ktrc.size) else {
                return (profile, false);
            };
            profile.trc[0] = curve;
            profile.trc[1] = curve;
            profile.trc[2] = curve;
            profile.has_trc = true;

            if pcs_is_xyz {
                profile.to_xyzd50.vals[0][0] = illuminant_x;
                profile.to_xyzd50.vals[1][1] = illuminant_y;
                profile.to_xyzd50.vals[2][2] = illuminant_z;
                profile.has_to_xyzd50 = true;
            }
        } else {
            if !parse_rgb_trc_and_xyz(buf, &mut profile) {
                return (profile, false);
            }
        }
    } else if !parse_rgb_trc_and_xyz(buf, &mut profile) {
        return (profile, false);
    }

    for &p in priority {
        if !(0..=2).contains(&p) {
            return (profile, false);
        }
        let sig = SIG_A2B0 + (p as u32);
        if let Some(tag) = get_tag_by_signature(buf, profile.tag_count, sig) {
            if !read_a2b(buf, &tag, &mut profile.a2b, pcs_is_xyz) {
                return (profile, false);
            }
            profile.has_a2b = true;
            break;
        }
    }

    for &p in priority {
        if !(0..=2).contains(&p) {
            return (profile, false);
        }
        let sig = SIG_B2A0 + (p as u32);
        if let Some(tag) = get_tag_by_signature(buf, profile.tag_count, sig) {
            if !read_b2a(buf, &tag, &mut profile.b2a, pcs_is_xyz) {
                return (profile, false);
            }
            profile.has_b2a = true;
            break;
        }
    }

    if let Some(cicp_tag) = get_tag_by_signature(buf, profile.tag_count, SIG_CICP) {
        let Some(cicp) = read_cicp(buf, &cicp_tag) else {
            return (profile, false);
        };
        profile.cicp = cicp;
        profile.has_cicp = true;
    }

    if let Some(hagc_tag) = get_tag_by_signature(buf, profile.tag_count, SIG_HAGC) {
        let Some(hagc) = read_hagc(buf, &hagc_tag) else {
            return (profile, false);
        };
        profile.hagc = hagc;
        profile.has_hagc = true;
    }

    let usable = profile.has_a2b || (profile.has_trc && profile.has_to_xyzd50);
    (profile, usable)
}

fn parse_rgb_trc_and_xyz(buf: &[u8], profile: &mut ParsedProfile) -> bool {
    if let (Some(r_trc), Some(g_trc), Some(b_trc)) = (
        get_tag_by_signature(buf, profile.tag_count, SIG_RTRC),
        get_tag_by_signature(buf, profile.tag_count, SIG_GTRC),
        get_tag_by_signature(buf, profile.tag_count, SIG_BTRC),
    ) {
        let (Some((r, _)), Some((g, _)), Some((b, _))) = (
            read_curve(buf, r_trc.offset, r_trc.size),
            read_curve(buf, g_trc.offset, g_trc.size),
            read_curve(buf, b_trc.offset, b_trc.size),
        ) else {
            return false;
        };
        profile.trc[0] = r;
        profile.trc[1] = g;
        profile.trc[2] = b;
        profile.has_trc = true;
    }

    if let (Some(r_xyz), Some(g_xyz), Some(b_xyz)) = (
        get_tag_by_signature(buf, profile.tag_count, SIG_RXYZ),
        get_tag_by_signature(buf, profile.tag_count, SIG_GXYZ),
        get_tag_by_signature(buf, profile.tag_count, SIG_BXYZ),
    ) {
        let Some(m) = read_to_xyzd50(buf, &r_xyz, &g_xyz, &b_xyz) else {
            return false;
        };
        profile.to_xyzd50 = m;
        profile.has_to_xyzd50 = true;
    }
    true
}

/// Convenience wrapper matching `skcms_Parse` (`priority = [0, 1]`).
pub fn parse(buf: &[u8]) -> (ParsedProfile, bool) {
    parse_with_a2b_priority(buf, &[0, 1])
}

/// Matches `skcms_TRCs_AreApproximateInverse`.
pub fn trcs_are_approximate_inverse(
    has_trc: bool,
    trcs: &[CurveRef<'_>; 3],
    inv_tf: &TransferFunction,
) -> bool {
    if !has_trc {
        return false;
    }
    are_approximate_inverses(&trcs[0], inv_tf)
        && are_approximate_inverses(&trcs[1], inv_tf)
        && are_approximate_inverses(&trcs[2], inv_tf)
}

/// Result of `make_usable_as_destination`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DestinationUsability {
    /// Profile already has B2A and requires no TRC rewrite.
    AlreadyUsableB2A,
    /// Profile's TRCs should be replaced with these three parametric transfer functions.
    ParametricTfs([TransferFunction; 3]),
}

/// Matches `skcms_MakeUsableAsDestination`.
pub fn make_usable_as_destination(
    has_b2a: bool,
    has_trc: bool,
    has_to_xyzd50: bool,
    to_xyzd50: &Matrix3x3,
    trcs: &[CurveRef<'_>; 3],
) -> Option<DestinationUsability> {
    if has_b2a {
        return Some(DestinationUsability::AlreadyUsableB2A);
    }
    if !has_trc || !has_to_xyzd50 || to_xyzd50.invert().is_none() {
        return None;
    }

    let mut tfs = [TransferFunction::default(); 3];
    for i in 0..3 {
        if let CurveRef::Parametric(tf) = trcs[i] {
            if tf.invert().is_some() {
                tfs[i] = tf;
                continue;
            }
        }
        let (approx, _max_err) = approximate_curve(&trcs[i])?;
        tfs[i] = approx;
    }

    Some(DestinationUsability::ParametricTfs(tfs))
}

/// Matches `skcms_MakeUsableAsDestinationWithSingleCurve`.
/// On success, the caller must clear `has_b2a = false` and set all 3 `trc` curves
/// to the returned parametric `TransferFunction`.
pub fn make_usable_as_destination_with_single_curve(
    has_trc: bool,
    has_to_xyzd50: bool,
    to_xyzd50: &Matrix3x3,
    trcs: &[CurveRef<'_>; 3],
) -> Option<TransferFunction> {
    let DestinationUsability::ParametricTfs(tfs) =
        make_usable_as_destination(false, has_trc, has_to_xyzd50, to_xyzd50, trcs)?
    else {
        return None;
    };

    let mut best_tf = 0usize;
    let mut min_max_error = f32::INFINITY;
    for i in 0..3 {
        let inv = tfs[i].invert()?;
        let mut err = 0.0f32;
        for trc in trcs.iter() {
            err = fmaxf_(err, max_roundtrip_error(trc, &inv));
        }
        if min_max_error > err {
            min_max_error = err;
            best_tf = i;
        }
    }

    Some(tfs[best_tf])
}
