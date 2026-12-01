//! Safe Rust port of:
//! - `src/gpu/ganesh/glsl/GrGLSLProgramDataManager.cpp`
//! - `src/gpu/ganesh/GrUniformDataManager.cpp`

use skia_rs_math::half::float_to_half;

use crate::types::{RuntimeUniformType, SkSLType};

/// Exact port of `GrGLSLProgramDataManager::setSkMatrix` transpose from SkMatrix's row-major
/// 9-float layout `[ScaleX, SkewX, TransX, SkewY, ScaleY, TransY, Persp0, Persp1, Persp2]`
/// to column-major 3x3 uniform layout.
#[inline]
pub const fn sk_matrix_to_col_major_3x3(m: &[f32; 9]) -> [f32; 9] {
    [
        m[0], m[3], m[6], // col 0: ScaleX, SkewY, Persp0
        m[1], m[4], m[7], // col 1: SkewX, ScaleY, Persp1
        m[2], m[5], m[8], // col 2: TransX, TransY, Persp2
    ]
}

/// Exact port of `GrUniformDataManager::copyUniforms(void* dest, const void* src, int numUniforms, SkSLType uniformType)`.
///
/// Copies `num_uniforms` scalar elements (each 4 bytes in `src`) into `dest`, optionally narrowing
/// `Half*` floats to IEEE-754 half floats and `Short*`/`UShort*` ints to 16-bit integers when
/// `write_16bit_uniforms` is true.
///
/// Returns the written element size in bytes (`2` or `4`).
pub fn copy_uniforms(
    dest: &mut [u8],
    src: &[u8],
    num_uniforms: usize,
    uniform_type: SkSLType,
    write_16bit_uniforms: bool,
) -> usize {
    if write_16bit_uniforms {
        if uniform_type.is_half_float_type() {
            for i in 0..num_uniforms {
                let s = i * 4;
                let f = f32::from_ne_bytes([src[s], src[s + 1], src[s + 2], src[s + 3]]);
                let h = float_to_half(f);
                let d = i * 2;
                let hb = h.to_ne_bytes();
                dest[d] = hb[0];
                dest[d + 1] = hb[1];
            }
            return 2;
        }
        if uniform_type.is_short_int_type() {
            for i in 0..num_uniforms {
                let s = i * 4;
                let v = i32::from_ne_bytes([src[s], src[s + 1], src[s + 2], src[s + 3]]);
                let sh = (v as i16).to_ne_bytes();
                let d = i * 2;
                dest[d] = sh[0];
                dest[d + 1] = sh[1];
            }
            return 2;
        }
    }

    let bytes = num_uniforms * 4;
    dest[..bytes].copy_from_slice(&src[..bytes]);
    4
}

/// Exact port of `GrUniformDataManager::set<N>` (single non-array scalar/vector uniform).
pub fn write_uniform_single(
    dest: &mut [u8],
    src: &[u8],
    n: usize,
    uniform_type: SkSLType,
    write_16bit_uniforms: bool,
) {
    copy_uniforms(dest, src, n, uniform_type, write_16bit_uniforms);
}

/// Exact port of `GrUniformDataManager::setv<N>` (array of scalar/vector uniforms with 4-element std140 stride).
pub fn write_uniform_array(
    dest: &mut [u8],
    src: &[u8],
    n: usize,
    array_count: usize,
    uniform_type: SkSLType,
    write_16bit_uniforms: bool,
) {
    debug_assert!(array_count > 0);
    if n == 4 {
        copy_uniforms(dest, src, array_count * 4, uniform_type, write_16bit_uniforms);
    } else {
        let mut dst_off = 0usize;
        let mut src_off = 0usize;
        for _ in 0..array_count {
            let elem_size = copy_uniforms(
                &mut dest[dst_off..],
                &src[src_off..],
                n,
                uniform_type,
                write_16bit_uniforms,
            );
            dst_off += 4 * elem_size;
            src_off += n * 4;
        }
    }
}

/// Exact port of `GrUniformDataManager::setMatrices<N>` (NxN column-major matrices, N in {2, 3, 4}).
pub fn write_uniform_matrices(
    dest: &mut [u8],
    src: &[u8],
    n: usize,
    array_count: usize,
    uniform_type: SkSLType,
    write_16bit_uniforms: bool,
) {
    debug_assert!(array_count > 0);
    debug_assert!(matches!(n, 2 | 3 | 4));
    if n == 4 {
        copy_uniforms(
            dest,
            src,
            array_count * 16,
            uniform_type,
            write_16bit_uniforms,
        );
    } else {
        let mut dst_off = 0usize;
        for i in 0..array_count {
            let mat_base = i * n * n * 4;
            for j in 0..n {
                let col_off = mat_base + j * n * 4;
                let elem_size = copy_uniforms(
                    &mut dest[dst_off..],
                    &src[col_off..],
                    n,
                    uniform_type,
                    write_16bit_uniforms,
                );
                dst_off += 4 * elem_size;
            }
        }
    }
}

/// Describes one uniform entry in `GrGLSLProgramDataManager::setRuntimeEffectUniforms`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeUniformEntry {
    pub ty: i32,
    pub count: i32,
    pub offset: usize,
}

/// Dispatch step emitted by `plan_runtime_effect_uniforms`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RuntimeUniformDispatch {
    pub handle_index: usize,
    pub ty: i32,
    pub count: i32,
    pub offset: usize,
}

/// Exact port of the specialization filtering and handle-index mapping loop in
/// `GrGLSLProgramDataManager::setRuntimeEffectUniforms`.
pub fn plan_runtime_effect_uniforms(
    uniforms: &[RuntimeUniformEntry],
    specialized: &[bool],
) -> Vec<RuntimeUniformDispatch> {
    let mut out = Vec::with_capacity(uniforms.len());
    let mut handle_idx = 0usize;
    for (i, u) in uniforms.iter().enumerate() {
        if !specialized.is_empty() && specialized[i] {
            continue;
        }
        debug_assert!(RuntimeUniformType::from_i32(u.ty).is_some());
        out.push(RuntimeUniformDispatch {
            handle_index: handle_idx,
            ty: u.ty,
            count: u.count,
            offset: u.offset,
        });
        handle_idx += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sk_matrix_transpose() {
        let row_major = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let col_major = sk_matrix_to_col_major_3x3(&row_major);
        assert_eq!(col_major, [1.0, 4.0, 7.0, 2.0, 5.0, 8.0, 3.0, 6.0, 9.0]);
    }

    #[test]
    fn copy_uniforms_16bit_and_32bit() {
        let src_f: [f32; 2] = [1.0, -2.5];
        let mut src_bytes = [0u8; 8];
        src_bytes[0..4].copy_from_slice(&src_f[0].to_ne_bytes());
        src_bytes[4..8].copy_from_slice(&src_f[1].to_ne_bytes());

        // 32-bit float write
        let mut dst32 = [0u8; 8];
        assert_eq!(copy_uniforms(&mut dst32, &src_bytes, 2, SkSLType::Half2, false), 4);
        assert_eq!(dst32, src_bytes);

        // 16-bit half write
        let mut dst16 = [0u8; 4];
        assert_eq!(copy_uniforms(&mut dst16, &src_bytes, 2, SkSLType::Half2, true), 2);
        let h0 = u16::from_ne_bytes([dst16[0], dst16[1]]);
        let h1 = u16::from_ne_bytes([dst16[2], dst16[3]]);
        assert_eq!(h0, float_to_half(1.0));
        assert_eq!(h1, float_to_half(-2.5));

        // 16-bit short write
        let src_i: [i32; 2] = [123, -456];
        let mut src_ib = [0u8; 8];
        src_ib[0..4].copy_from_slice(&src_i[0].to_ne_bytes());
        src_ib[4..8].copy_from_slice(&src_i[1].to_ne_bytes());
        let mut dst_s = [0u8; 4];
        assert_eq!(copy_uniforms(&mut dst_s, &src_ib, 2, SkSLType::Short2, true), 2);
        assert_eq!(i16::from_ne_bytes([dst_s[0], dst_s[1]]), 123);
        assert_eq!(i16::from_ne_bytes([dst_s[2], dst_s[3]]), -456);
    }

    #[test]
    fn uniform_array_and_matrix_striding() {
        // Array of 2 float2s -> stride 16 bytes each
        let src_f: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
        let mut src_b = [0u8; 16];
        for (i, &f) in src_f.iter().enumerate() {
            src_b[i * 4..(i + 1) * 4].copy_from_slice(&f.to_ne_bytes());
        }
        let mut dst = [0u8; 32];
        write_uniform_array(&mut dst, &src_b, 2, 2, SkSLType::Float2, false);
        assert_eq!(f32::from_ne_bytes(dst[0..4].try_into().unwrap()), 1.0);
        assert_eq!(f32::from_ne_bytes(dst[4..8].try_into().unwrap()), 2.0);
        assert_eq!(f32::from_ne_bytes(dst[16..20].try_into().unwrap()), 3.0);
        assert_eq!(f32::from_ne_bytes(dst[20..24].try_into().unwrap()), 4.0);

        // 3x3 matrix -> 3 columns, each padded to 16 bytes (48 bytes total)
        let mut mat3_b = [0u8; 36];
        for i in 0..9 {
            mat3_b[i * 4..(i + 1) * 4].copy_from_slice(&((i + 1) as f32).to_ne_bytes());
        }
        let mut dst_m3 = [0u8; 48];
        write_uniform_matrices(&mut dst_m3, &mat3_b, 3, 1, SkSLType::Float3x3, false);
        assert_eq!(f32::from_ne_bytes(dst_m3[0..4].try_into().unwrap()), 1.0);
        assert_eq!(f32::from_ne_bytes(dst_m3[16..20].try_into().unwrap()), 4.0);
        assert_eq!(f32::from_ne_bytes(dst_m3[32..36].try_into().unwrap()), 7.0);
    }

    #[test]
    fn runtime_uniform_plan_skips_specialized() {
        let entries = [
            RuntimeUniformEntry { ty: 0, count: 1, offset: 0 },
            RuntimeUniformEntry { ty: 7, count: 1, offset: 4 },
            RuntimeUniformEntry { ty: 3, count: 2, offset: 8 },
        ];
        let plan = plan_runtime_effect_uniforms(&entries, &[false, true, false]);
        assert_eq!(plan.len(), 2);
        assert_eq!(plan[0].handle_index, 0);
        assert_eq!(plan[0].offset, 0);
        assert_eq!(plan[1].handle_index, 1);
        assert_eq!(plan[1].offset, 8);
    }
}
