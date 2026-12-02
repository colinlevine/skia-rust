//! Safe Rust port of `src/gpu/graphite/layout/UniformManager.cpp` and `UniformOffsetCalculator`.

use skia_rs_math::half::float_to_half;
use skia_rs_sksl_core::type_shared::SkSLType;

use crate::{align_to_i32, is_pow2_i32, next_pow2_i32};

pub const UNIFORM_NON_ARRAY: i32 = 0;

/// Matches `skgpu::graphite::Layout`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Invalid = 0,
    Std140 = 1,
    Std140F16 = 2,
    Std430 = 3,
    Std430F16 = 4,
    Metal = 5,
}

impl Layout {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Std140,
            2 => Self::Std140F16,
            3 => Self::Std430,
            4 => Self::Std430F16,
            5 => Self::Metal,
            _ => Self::Invalid,
        }
    }

    #[inline]
    pub const fn pad_vec3_size(self) -> bool {
        matches!(self, Self::Metal)
    }

    #[inline]
    pub const fn align_arrays_to_16(self) -> bool {
        matches!(self, Self::Std140 | Self::Std140F16)
    }

    #[inline]
    pub const fn use_full_precision(self) -> bool {
        matches!(self, Self::Std140 | Self::Std430)
    }
}

#[inline]
pub const fn is_half_vector(ty: SkSLType) -> bool {
    matches!(
        ty,
        SkSLType::Half | SkSLType::Half2 | SkSLType::Half3 | SkSLType::Half4
    )
}

/// Matches `adjust_for_matrix_type` in `UniformManager.cpp`.
#[inline]
pub fn adjust_for_matrix_type(ty: SkSLType, count: i32) -> (SkSLType, i32) {
    let c = count.max(1);
    match ty {
        SkSLType::Float2x2 => (SkSLType::Float2, 2 * c),
        SkSLType::Float3x3 => (SkSLType::Float3, 3 * c),
        SkSLType::Float4x4 => (SkSLType::Float4, 4 * c),
        SkSLType::Half2x2 => (SkSLType::Half2, 2 * c),
        SkSLType::Half3x3 => (SkSLType::Half3, 3 * c),
        SkSLType::Half4x4 => (SkSLType::Half4, 4 * c),
        _ => (ty, count),
    }
}

/// Safe Rust port of `skgpu::graphite::UniformOffsetCalculator`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformOffsetCalculator {
    pub layout: Layout,
    pub offset: i32,
    pub req_alignment: i32,
}

impl Default for UniformOffsetCalculator {
    fn default() -> Self {
        Self {
            layout: Layout::Invalid,
            offset: 0,
            req_alignment: 1,
        }
    }
}

impl UniformOffsetCalculator {
    #[inline]
    pub const fn for_top_level(layout: Layout, offset: i32) -> Self {
        Self {
            layout,
            offset,
            req_alignment: 1,
        }
    }

    #[inline]
    pub const fn for_struct(layout: Layout) -> Self {
        let req_alignment = if layout.align_arrays_to_16() { 16 } else { 1 };
        Self {
            layout,
            offset: 0,
            req_alignment,
        }
    }

    #[inline]
    pub const fn layout(&self) -> Layout {
        self.layout
    }

    #[inline]
    pub const fn size(&self) -> i32 {
        self.offset
    }

    #[inline]
    pub const fn required_alignment(&self) -> i32 {
        self.req_alignment
    }

    /// Exact port of `UniformOffsetCalculator::advanceOffset`.
    pub fn advance_offset(&mut self, ty: SkSLType, mut count: i32) -> i32 {
        debug_assert!(ty.can_be_uniform_value());

        let mut dimension = ty.matrix_size();
        if dimension > 0 {
            count = count.max(1) * dimension;
        } else {
            dimension = ty.vec_length();
        }
        debug_assert!((1..=4).contains(&dimension));

        let is_array = count > UNIFORM_NON_ARRAY;
        let force_align_16 = is_array && self.layout.align_arrays_to_16();
        if force_align_16 || (dimension == 3 && (is_array || self.layout.pad_vec3_size())) {
            dimension = 4;
        }

        let primitive_size = if self.layout.use_full_precision()
            || ty.is_full_precision_numeric_type()
            || force_align_16
        {
            4
        } else {
            2
        };
        let align = next_pow2_i32(dimension) * primitive_size;
        let aligned_offset = align_to_i32(self.offset, align);
        self.offset = aligned_offset + dimension * primitive_size * count.max(1);
        self.req_alignment = self.req_alignment.max(align);

        aligned_offset
    }

    /// Exact port of `UniformOffsetCalculator::advanceStruct`.
    pub fn advance_struct(&mut self, substruct: &Self, count: i32) -> i32 {
        debug_assert_eq!(substruct.layout, self.layout);

        let base_alignment = substruct.required_alignment();
        debug_assert!(!self.layout.align_arrays_to_16() || (base_alignment & 15) == 0);

        let aligned_size = align_to_i32(substruct.size(), base_alignment);
        let aligned_offset = align_to_i32(self.offset, base_alignment);
        self.offset = aligned_offset + aligned_size * count.max(1);
        self.req_alignment = self.req_alignment.max(base_alignment);

        aligned_offset
    }
}

/// Encoding plan for writing a single uniform (scalar, vector, matrix, or array) into
/// `UniformManager` storage.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UniformWritePlan {
    /// Required starting alignment (power of 2).
    pub alignment: i32,
    /// Padding bytes to zero-fill before writing the uniform.
    pub pre_padding: i32,
    /// Total bytes occupied by the uniform payload (including per-element / vec3 trailing padding).
    pub payload_bytes: i32,
    /// Total bytes to append to storage (`pre_padding + payload_bytes`).
    pub total_append_bytes: i32,
    /// Flattened column/vector length `N` in `1..=4`.
    pub vec_len: i32,
    /// Flattened element count (1 for non-array, >= 1 for arrays/matrices).
    pub elem_count: i32,
    /// Byte stride between elements in destination buffer.
    pub dst_stride: i32,
    /// Byte size of one element in destination buffer (`vec_len * (half ? 2 : 4)`).
    pub dst_elem_bytes: i32,
    /// Byte stride between elements in source buffer (`vec_len * 4`).
    pub src_stride: i32,
    /// True if source floats must be converted to IEEE 754 binary16.
    pub convert_to_half: bool,
    /// Flattened `SkSLType` (as `i8`) for debug expectation checking.
    pub flat_type: i8,
    /// Flattened count (`0` for non-array, `> 0` for array/matrix) for debug checking.
    pub flat_count: i32,
}

/// Computes the exact byte layout plan for `UniformManager::write(const Uniform&, const void*)`.
pub fn plan_uniform_write(
    layout: Layout,
    cur_storage_size: i32,
    ty: SkSLType,
    count: i32,
) -> UniformWritePlan {
    debug_assert!(ty.can_be_uniform_value());
    let (flat_ty, flat_count) = adjust_for_matrix_type(ty, count);
    debug_assert!(flat_ty.matrix_size() < 0);

    let vec_len = flat_ty.vec_length();
    debug_assert!((1..=4).contains(&vec_len));

    let full_precision = layout.use_full_precision() || !is_half_vector(flat_ty);
    let convert_to_half = !full_precision;
    let elem_size = if convert_to_half { 2 } else { 4 };
    let dst_elem_bytes = vec_len * elem_size;
    let elem_align = next_pow2_i32(vec_len) * elem_size;
    let src_stride = vec_len * 4;

    let (alignment, payload_bytes, elem_count, dst_stride) = if flat_count == UNIFORM_NON_ARRAY {
        let size = if vec_len == 3 && layout.pad_vec3_size() {
            dst_elem_bytes + elem_size
        } else {
            dst_elem_bytes
        };
        (elem_align, size, 1, size)
    } else {
        let align16 = layout.align_arrays_to_16();
        let stride = if align16 { 16 } else { elem_align };
        (stride, stride * flat_count, flat_count, stride)
    };

    let aligned_offset = align_to_i32(cur_storage_size, alignment);
    let pre_padding = aligned_offset - cur_storage_size;
    let total_append_bytes = pre_padding + payload_bytes;

    UniformWritePlan {
        alignment,
        pre_padding,
        payload_bytes,
        total_append_bytes,
        vec_len,
        elem_count,
        dst_stride,
        dst_elem_bytes,
        src_stride,
        convert_to_half,
        flat_type: flat_ty as i8,
        flat_count,
    }
}

/// Encodes `src` bytes into `dst` (which must have length `>= plan.total_append_bytes as usize`),
/// zero-filling all pre-padding and trailing/stride padding bytes.
pub fn encode_uniform_write(plan: &UniformWritePlan, src: &[u8], dst: &mut [u8]) {
    let pre_pad = plan.pre_padding as usize;
    let payload = plan.payload_bytes as usize;
    debug_assert!(dst.len() >= pre_pad + payload);

    // Zero pre-padding
    for b in &mut dst[..pre_pad] {
        *b = 0;
    }

    let out = &mut dst[pre_pad..pre_pad + payload];
    let elem_count = plan.elem_count as usize;
    let vec_len = plan.vec_len as usize;
    let dst_stride = plan.dst_stride as usize;
    let dst_elem_bytes = plan.dst_elem_bytes as usize;
    let src_stride = plan.src_stride as usize;

    if !plan.convert_to_half && dst_stride == dst_elem_bytes && src_stride == dst_elem_bytes {
        // Dense copy
        let total = dst_elem_bytes * elem_count;
        out[..total].copy_from_slice(&src[..total]);
        return;
    }

    for i in 0..elem_count {
        let s_off = i * src_stride;
        let d_off = i * dst_stride;
        if plan.convert_to_half {
            for lane in 0..vec_len {
                let f_off = s_off + lane * 4;
                let f = f32::from_ne_bytes([
                    src[f_off],
                    src[f_off + 1],
                    src[f_off + 2],
                    src[f_off + 3],
                ]);
                let h = float_to_half(f).to_ne_bytes();
                let h_off = d_off + lane * 2;
                out[h_off] = h[0];
                out[h_off + 1] = h[1];
            }
        } else {
            out[d_off..d_off + dst_elem_bytes]
                .copy_from_slice(&src[s_off..s_off + dst_elem_bytes]);
        }
        // Zero trailing padding for this element
        for b in &mut out[d_off + dst_elem_bytes..d_off + dst_stride] {
            *b = 0;
        }
    }
}

/// Complete safe Rust `UniformManager` buffer & state machine (used for unit testing
/// and verifying every UniformManager operation in pure safe Rust).
#[derive(Clone, Debug)]
pub struct UniformManagerState {
    pub storage: Vec<u8>,
    pub high_water_mark: usize,
    pub layout: Layout,
    pub req_alignment: i32,
    pub end_paint_alignment: i32,
    pub struct_base_alignment: i32,
    pub end_paint_offset: i32,
    pub non_shading_offset: i32,
    pub wrote_paint_color: bool,
}

impl UniformManagerState {
    pub fn new(layout: Layout) -> Self {
        Self {
            storage: Vec::new(),
            high_water_mark: 0,
            layout,
            req_alignment: 1,
            end_paint_alignment: 1,
            struct_base_alignment: 0,
            end_paint_offset: 0,
            non_shading_offset: 0,
            wrote_paint_color: false,
        }
    }

    pub fn reset_with_new_layout(&mut self, layout: Layout) {
        self.storage.clear();
        self.layout = layout;
        self.req_alignment = 1;
        self.end_paint_alignment = 1;
        self.end_paint_offset = 0;
        self.non_shading_offset = 0;
        self.struct_base_alignment = 0;
        self.wrote_paint_color = false;
    }

    pub fn mark_offset(&mut self) {
        self.end_paint_offset = self.storage.len() as i32;
        self.end_paint_alignment = self.req_alignment;
    }

    pub fn rewind_to_mark(&mut self) {
        self.storage.truncate(self.end_paint_offset as usize);
        self.req_alignment = self.end_paint_alignment;
        self.non_shading_offset = 0;
        debug_assert_eq!(self.struct_base_alignment, 0);
    }

    pub fn align_to(&mut self, alignment: i32) {
        debug_assert!(alignment >= 1 && is_pow2_i32(alignment));
        let cur = self.storage.len() as i32;
        let aligned = align_to_i32(cur, alignment);
        if aligned > cur {
            self.storage.resize(aligned as usize, 0);
        }
        self.req_alignment = self.req_alignment.max(alignment);
    }

    pub fn begin_struct(&mut self, base_alignment: i32) {
        self.align_to(base_alignment);
        self.struct_base_alignment = base_alignment;
        self.req_alignment = self.req_alignment.max(base_alignment);
    }

    pub fn end_struct(&mut self) {
        debug_assert!(self.struct_base_alignment >= 1);
        let align = self.struct_base_alignment;
        self.align_to(align);
        self.struct_base_alignment = 0;
    }

    pub fn write_uniform(&mut self, ty: SkSLType, count: i32, src: &[u8]) {
        let cur_size = self.storage.len() as i32;
        let plan = plan_uniform_write(self.layout, cur_size, ty, count);
        let start = self.storage.len();
        self.storage
            .resize(start + plan.total_append_bytes as usize, 0);
        encode_uniform_write(&plan, src, &mut self.storage[start..]);
        self.req_alignment = self.req_alignment.max(plan.alignment);
    }

    pub fn finish(&mut self, subspan_start: usize) -> &[u8] {
        let align = self.req_alignment;
        self.align_to(align);
        self.high_water_mark = self.high_water_mark.max(self.storage.len());
        if self.storage.is_empty() {
            &[]
        } else {
            &self.storage[subspan_start..]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calc_align_and_size(layout: Layout, ty: SkSLType, count: i32) -> (i32, i32) {
        let mut calc = UniformOffsetCalculator::for_top_level(layout, 1);
        let align = calc.advance_offset(ty, count);
        (align, calc.size() - align)
    }

    #[test]
    fn metal_basic_and_array_types() {
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Int, 0), (4, 4));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Float, 0), (4, 4));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Half, 0), (2, 2));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Float3, 0), (16, 16));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Half3, 0), (8, 8));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Half3x3, 0), (8, 24));
        assert_eq!(calc_align_and_size(Layout::Metal, SkSLType::Float3x3, 0), (16, 48));
    }

    #[test]
    fn std140_and_std430_layouts() {
        // std140: half uses 32-bit, vec3 size is 12 (align 16), arrays align to 16
        assert_eq!(calc_align_and_size(Layout::Std140, SkSLType::Half, 0), (4, 4));
        assert_eq!(calc_align_and_size(Layout::Std140, SkSLType::Float3, 0), (16, 12));
        assert_eq!(calc_align_and_size(Layout::Std140, SkSLType::Float, 3), (16, 48));
        assert_eq!(calc_align_and_size(Layout::Std140, SkSLType::Float2x2, 0), (16, 32));

        // std140_f16: scalar half is 2, array of half aligns to 16
        assert_eq!(calc_align_and_size(Layout::Std140F16, SkSLType::Half, 0), (2, 2));
        assert_eq!(calc_align_and_size(Layout::Std140F16, SkSLType::Half3, 0), (8, 6));
        assert_eq!(calc_align_and_size(Layout::Std140F16, SkSLType::Half, 3), (16, 48));

        // std430: vec3 size is 12, arrays use natural alignment
        assert_eq!(calc_align_and_size(Layout::Std430, SkSLType::Float3, 0), (16, 12));
        assert_eq!(calc_align_and_size(Layout::Std430, SkSLType::Float, 3), (4, 12));
        assert_eq!(calc_align_and_size(Layout::Std430F16, SkSLType::Half, 3), (2, 6));
    }

    #[test]
    fn struct_offset_calculation() {
        let mut s = UniformOffsetCalculator::for_struct(Layout::Std140);
        assert_eq!(s.advance_offset(SkSLType::Float, 0), 0);
        assert_eq!(s.required_alignment(), 16);
        let mut outer = UniformOffsetCalculator::for_top_level(Layout::Std140, 1);
        let start = outer.advance_struct(&s, 2);
        assert_eq!(start, 16);
        assert_eq!(outer.size(), 16 + 32);
    }

    #[test]
    fn uniform_manager_half_and_matrix_encoding() {
        let floats: [f32; 4] = [1.0, 2.0, 3.0, 4.0];
        let mut bytes = [0u8; 16];
        for (i, &f) in floats.iter().enumerate() {
            bytes[i * 4..(i + 1) * 4].copy_from_slice(&f.to_ne_bytes());
        }

        let mut mgr = UniformManagerState::new(Layout::Metal);
        mgr.write_uniform(SkSLType::Half3, 0, &bytes[..12]);
        let out = mgr.finish(0);
        // Metal pads half3 to 8 bytes: 0x3C00, 0x4000, 0x4200, 0x0000
        assert_eq!(out.len(), 8);
        assert_eq!(u16::from_ne_bytes([out[0], out[1]]), 0x3C00);
        assert_eq!(u16::from_ne_bytes([out[2], out[3]]), 0x4000);
        assert_eq!(u16::from_ne_bytes([out[4], out[5]]), 0x4200);
        assert_eq!(u16::from_ne_bytes([out[6], out[7]]), 0x0000);

        // Test mark & rewind
        mgr.reset_with_new_layout(Layout::Std430);
        mgr.write_uniform(SkSLType::Float, 0, &bytes[..4]);
        mgr.mark_offset();
        mgr.write_uniform(SkSLType::Float4, 0, &bytes);
        assert_eq!(mgr.storage.len(), 32);
        mgr.rewind_to_mark();
        assert_eq!(mgr.storage.len(), 4);
        assert_eq!(mgr.req_alignment, 4);
    }
}
