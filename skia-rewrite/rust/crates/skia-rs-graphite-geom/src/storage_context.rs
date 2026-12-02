//! Safe Rust port of `src/gpu/graphite/layout/StorageContext.cpp`.

use crate::buffer::{lcm_alignment, validate_count_and_stride};
use crate::{align4_i32, align_non_pow2_u32, align_non_pow2_usize, align_to_usize};

pub const TEXEL_BYTES: usize = 16;
pub const MAX_GRADIENT_STOPS: i32 = 1024 * 1024;

/// Computes `fMaxStorageBytes` for `StorageContext::StorageContext`.
#[inline]
pub const fn compute_max_storage_bytes(
    max_fallback_texture_size: i32,
    storage_buffer_support: bool,
    max_storage_buffer_bytes: i32,
) -> i32 {
    if storage_buffer_support {
        max_storage_buffer_bytes
    } else {
        max_fallback_texture_size * max_fallback_texture_size * (TEXEL_BYTES as i32)
    }
}

/// Plan for `StorageContext::allocateGradientData` when shader is not already cached.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GradientAllocPlan {
    pub float_offset: i32,
    pub float_count: i32,
}

/// Validates and computes `(float_offset, float_count)` for a new gradient cache entry.
/// Returns `None` if `num_stops` is out of bounds or exceeds `max_storage_bytes`.
pub fn plan_gradient_allocation(
    num_stops: i32,
    current_float_len: i32,
    storage_buffer_support: bool,
    max_storage_bytes: i32,
) -> Option<GradientAllocPlan> {
    if !(1..=MAX_GRADIENT_STOPS).contains(&num_stops) {
        return None;
    }

    let float_count = if storage_buffer_support {
        num_stops * 5
    } else {
        align4_i32(num_stops) + num_stops * 4
    };
    debug_assert!(storage_buffer_support || (float_count & 3) == 0);

    let max_storage_floats = max_storage_bytes / (core::mem::size_of::<f32>() as i32);
    if float_count > max_storage_floats || max_storage_floats - float_count < current_float_len {
        return None;
    }

    Some(GradientAllocPlan {
        float_offset: current_float_len,
        float_count,
    })
}

/// Computes updated `fRunningLCM` for `StorageContext::recordAlignment`.
pub fn record_alignment(
    running_lcm: u32,
    mut stride: usize,
    mut align: usize,
    storage_buffer_support: bool,
) -> u32 {
    debug_assert!(stride > 0 && align > 0);
    if !storage_buffer_support {
        align = align.max(TEXEL_BYTES);
        stride = align_to_usize(stride, TEXEL_BYTES);
    }
    let align32 = lcm_alignment(align as u32, stride as u32);
    lcm_alignment(running_lcm, align32)
}

/// Plan for `StorageContext::appendVertices`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AppendVerticesPlan {
    pub valid: bool,
    pub pad_bytes: u32,
    pub required_bytes: u32,
    pub padded_stride: usize,
    pub return_offset: u32,
}

/// Validates and plans vertex append matching `StorageContext::appendVertices`.
#[allow(clippy::too_many_arguments)]
pub fn plan_append_vertices(
    cur_vertex_bytes: usize,
    grad_data_size: usize,
    max_storage_bytes: usize,
    storage_buffer_support: bool,
    running_lcm: u32,
    count: usize,
    stride: usize,
    align: usize,
) -> AppendVerticesPlan {
    let invalid = AppendVerticesPlan {
        valid: false,
        pad_bytes: 0,
        required_bytes: 0,
        padded_stride: 0,
        return_offset: 0,
    };

    let mut padded_stride = stride;
    let mut padded_align = align;
    if !storage_buffer_support {
        padded_stride = align_to_usize(stride, TEXEL_BYTES);
        padded_align = align.max(TEXEL_BYTES);
    }

    let align32 = lcm_alignment(padded_align as u32, padded_stride as u32);
    debug_assert_eq!(running_lcm % align32, 0);

    let required_bytes = validate_count_and_stride(count, padded_stride, 0, align32);
    if required_bytes == 0 {
        return invalid;
    }

    let aligned_vert_offset = align_non_pow2_u32(cur_vertex_bytes as u32, align32);
    let new_vert_bytes = (aligned_vert_offset as usize) + (required_bytes as usize);
    if grad_data_size > max_storage_bytes || new_vert_bytes > max_storage_bytes - grad_data_size {
        return invalid;
    }

    let pad_bytes = aligned_vert_offset - (cur_vertex_bytes as u32);
    let return_offset = (grad_data_size as u32) + aligned_vert_offset;

    AppendVerticesPlan {
        valid: true,
        pad_bytes,
        required_bytes,
        padded_stride,
        return_offset,
    }
}

/// Copies `count` instances of `stride` bytes into `dst` with `padded_stride`, zero-filling
/// per-instance padding when `padded_stride > stride`.
pub fn copy_padded_vertices(
    src: &[u8],
    dst: &mut [u8],
    count: usize,
    stride: usize,
    padded_stride: usize,
) {
    if stride == padded_stride {
        let total = count * stride;
        dst[..total].copy_from_slice(&src[..total]);
    } else {
        for i in 0..count {
            let s_off = i * stride;
            let d_off = i * padded_stride;
            dst[d_off..d_off + stride].copy_from_slice(&src[s_off..s_off + stride]);
            for b in &mut dst[d_off + stride..d_off + padded_stride] {
                *b = 0;
            }
        }
    }
}

/// Computes padded gradient data size for `StorageContext::finalizePrecachedStorageData`.
#[inline]
pub const fn finalize_precached_size(grad_bytes_len: usize, running_lcm: u32) -> usize {
    align_non_pow2_usize(grad_bytes_len, running_lcm as usize)
}

/// Layout of the fallback RGBA32F texture for `StorageContext::finalizeTexture`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FallbackTextureLayout {
    pub valid: bool,
    pub width: i32,
    pub height: i32,
    pub row_bytes: i32,
    pub padded_bytes: usize,
}

/// Computes fallback texture dimensions and buffer size matching `StorageContext::finalizeTexture`.
pub fn compute_fallback_texture_layout(
    grad_size: usize,
    vert_size: usize,
    max_storage_bytes: usize,
    max_fallback_texture_size: i32,
) -> FallbackTextureLayout {
    let invalid = FallbackTextureLayout {
        valid: false,
        width: 0,
        height: 0,
        row_bytes: 0,
        padded_bytes: 0,
    };

    let total_bytes = grad_size + vert_size;
    if total_bytes == 0 || total_bytes > max_storage_bytes {
        return invalid;
    }

    let total_texels = total_bytes.div_ceil(TEXEL_BYTES) as i32;
    let width = total_texels.min(max_fallback_texture_size);
    let height = (total_texels + max_fallback_texture_size - 1) / max_fallback_texture_size;
    if height > max_fallback_texture_size {
        return invalid;
    }

    let row_bytes = width * (TEXEL_BYTES as i32);
    let padded_bytes = (height as usize) * (row_bytes as usize);
    FallbackTextureLayout {
        valid: true,
        width,
        height,
        row_bytes,
        padded_bytes,
    }
}

/// Packs gradient bytes and vertex bytes into a zeroed fallback upload buffer.
pub fn pack_fallback_texture(
    grad_raw_bytes: &[u8],
    grad_padded_size: usize,
    vert_bytes: &[u8],
    dst_padded: &mut [u8],
) {
    dst_padded.fill(0);
    if grad_padded_size > 0 && !grad_raw_bytes.is_empty() {
        dst_padded[..grad_raw_bytes.len()].copy_from_slice(grad_raw_bytes);
    }
    if !vert_bytes.is_empty() {
        dst_padded[grad_padded_size..grad_padded_size + vert_bytes.len()]
            .copy_from_slice(vert_bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_allocation_and_alignment() {
        // Storage buffer mode: 2 stops -> 10 floats
        let p = plan_gradient_allocation(2, 0, true, 1024).unwrap();
        assert_eq!(p.float_offset, 0);
        assert_eq!(p.float_count, 10);

        // Fallback texture mode: 2 stops -> align4(2) + 8 = 12 floats
        let p2 = plan_gradient_allocation(2, 0, false, 1024).unwrap();
        assert_eq!(p2.float_offset, 0);
        assert_eq!(p2.float_count, 12);

        // Invalid stop counts
        assert!(plan_gradient_allocation(0, 0, true, 1024).is_none());
        assert!(plan_gradient_allocation(MAX_GRADIENT_STOPS + 1, 0, true, i32::MAX).is_none());

        // Alignment tracking
        let lcm = record_alignment(1, 12, 4, true);
        assert_eq!(lcm, 12);
        let lcm2 = record_alignment(lcm, 16, 16, true);
        assert_eq!(lcm2, 48);

        // Fallback texture forces min align/stride to 16
        let lcm_fb = record_alignment(1, 12, 4, false);
        assert_eq!(lcm_fb, 16);
    }

    #[test]
    fn vertex_append_and_fallback_texture() {
        let lcm = record_alignment(1, 12, 4, false);
        assert_eq!(lcm, 16);
        let grad_size = finalize_precached_size(48, lcm);
        assert_eq!(grad_size, 48);

        let plan = plan_append_vertices(0, grad_size, 4096, false, lcm, 2, 12, 4);
        assert!(plan.valid);
        assert_eq!(plan.padded_stride, 16);
        assert_eq!(plan.required_bytes, 32);
        assert_eq!(plan.return_offset, 48);

        let src: [u8; 24] = core::array::from_fn(|i| (i + 1) as u8);
        let mut dst = [0xFFu8; 32];
        copy_padded_vertices(&src, &mut dst, 2, 12, 16);
        assert_eq!(&dst[0..12], &src[0..12]);
        assert_eq!(&dst[12..16], &[0, 0, 0, 0]);
        assert_eq!(&dst[16..28], &src[12..24]);
        assert_eq!(&dst[28..32], &[0, 0, 0, 0]);

        let tex = compute_fallback_texture_layout(grad_size, 32, 4096, 2048);
        assert!(tex.valid);
        assert_eq!(tex.width, 5); // 80 / 16 = 5 texels
        assert_eq!(tex.height, 1);
        assert_eq!(tex.row_bytes, 80);
        assert_eq!(tex.padded_bytes, 80);
    }
}
