//! Metal GPU family/tier detection and `GrMtlCaps` capability, format, copy,
//! and program-descriptor logic (`src/gpu/ganesh/mtl/GrMtlCaps.mm`).
//!
//! Designed so both Ganesh Metal (`GrMtlCaps`) and Wave 5 Graphite Metal (`MtlCaps`)
//! can reuse family detection and pixel format tables cleanly.

use crate::formats::{format_index, mtl_format_is_compressed, mtl_format_is_srgb};
use crate::types::{
    mtl_pixel_format as pf, GrColorType, MtlGpuFamily, SwizzleKey, TextureCompressionType,
    GR_COLOR_TYPE_COUNT,
};

/// Mirrors `GrMtlCaps::GPUFamily`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GaneshMtlGpuFamily {
    Apple = 0,
    Mac = 1,
    MacIntel = 2,
}

impl GaneshMtlGpuFamily {
    pub const fn is_mac(self) -> bool {
        matches!(self, Self::Mac | Self::MacIntel)
    }

    pub const fn is_apple(self) -> bool {
        matches!(self, Self::Apple)
    }

    pub const fn is_intel(self) -> bool {
        matches!(self, Self::MacIntel)
    }

    /// Mirrors `GrMtlCaps::onDumpJSON` family string mapping.
    pub const fn dump_json_cstr_bytes(self) -> &'static [u8] {
        match self {
            Self::Mac => b"Mac\0",
            Self::Apple => b"Apple\0",
            Self::MacIntel => b"unknown\0",
        }
    }
}

/// Bitmask flags for probing `[MTLDevice supportsFamily:]`.
pub mod family_probe_bits {
    pub const APPLE1: u32 = 1 << 0;
    pub const APPLE2: u32 = 1 << 1;
    pub const APPLE3: u32 = 1 << 2;
    pub const APPLE4: u32 = 1 << 3;
    pub const APPLE5: u32 = 1 << 4;
    pub const APPLE6: u32 = 1 << 5;
    pub const APPLE7: u32 = 1 << 6;
    pub const APPLE8: u32 = 1 << 7;
    pub const APPLE9: u32 = 1 << 8;
    pub const MAC1: u32 = 1 << 9;
    pub const MAC2: u32 = 1 << 10;
    pub const COMMON1: u32 = 1 << 11;
    pub const COMMON2: u32 = 1 << 12;
    pub const COMMON3: u32 = 1 << 13;
    pub const MAC_CATALYST1: u32 = 1 << 14;
    pub const MAC_CATALYST2: u32 = 1 << 15;
}

/// Bitmask flags for probing `[MTLDevice supportsTextureSampleCount:]`.
pub mod sample_count_bits {
    pub const SAMPLE_2: u32 = 1 << 0;
    pub const SAMPLE_4: u32 = 1 << 1;
    pub const SAMPLE_8: u32 = 1 << 2;
}

/// OS `@available(...)` runtime availability flags passed from Obj-C++.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlOsAvailability {
    pub is_mac_build: bool,
    pub avail_macos_10_11_ios_9: bool,
    pub avail_macos_10_12: bool,
    pub avail_macos_10_12_ios_11: bool,
    pub avail_macos_10_13_ios_11: bool,
    pub avail_macos_10_14_ios_12: bool,
    pub avail_macos_10_15_ios_13: bool,
    pub avail_macos_11: bool,
    pub avail_macos_11_ios_8_tvos_9: bool,
    pub avail_ios_9_tvos_9: bool,
}

impl MtlOsAvailability {
    /// Modern macOS 14+ (Apple Silicon or Intel) availability preset for testing.
    pub const fn modern_macos() -> Self {
        Self {
            is_mac_build: true,
            avail_macos_10_11_ios_9: true,
            avail_macos_10_12: true,
            avail_macos_10_12_ios_11: true,
            avail_macos_10_13_ios_11: true,
            avail_macos_10_14_ios_12: true,
            avail_macos_10_15_ios_13: true,
            avail_macos_11: true,
            avail_macos_11_ios_8_tvos_9: true,
            avail_ios_9_tvos_9: true,
        }
    }

    /// Modern iOS 16+ availability preset for testing.
    pub const fn modern_ios() -> Self {
        Self {
            is_mac_build: false,
            avail_macos_10_11_ios_9: true,
            avail_macos_10_12: false,
            avail_macos_10_12_ios_11: true,
            avail_macos_10_13_ios_11: true,
            avail_macos_10_14_ios_12: true,
            avail_macos_10_15_ios_13: true,
            avail_macos_11: true,
            avail_macos_11_ios_8_tvos_9: true,
            avail_ios_9_tvos_9: true,
        }
    }
}

/// Probe data gathered from `id<MTLDevice>` on the Obj-C++ side.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlDeviceProbe {
    pub family_mask: u32,
    pub sample_count_mask: u32,
    pub is_intel_name: bool,
    pub legacy_feature_set_matched: bool,
    pub legacy_is_apple: bool,
    pub legacy_group: i32,
    pub os: MtlOsAvailability,
}

/// Resolved Metal GPU family and tier group.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ResolvedGpuFamily {
    pub ganesh_family: GaneshMtlGpuFamily,
    pub group: i32,
    pub highest_mtl_family: Option<MtlGpuFamily>,
}

/// Detects the highest supported `MTLGPUFamily` (Apple9..Apple1, Mac2..Mac1, Common3..Common1)
/// for reusable consumption by both Ganesh and Graphite Metal.
pub const fn detect_highest_mtl_family(family_mask: u32) -> Option<MtlGpuFamily> {
    use family_probe_bits as b;
    if family_mask & b::APPLE9 != 0 {
        return Some(MtlGpuFamily::Apple9);
    }
    if family_mask & b::APPLE8 != 0 {
        return Some(MtlGpuFamily::Apple8);
    }
    if family_mask & b::APPLE7 != 0 {
        return Some(MtlGpuFamily::Apple7);
    }
    if family_mask & b::APPLE6 != 0 {
        return Some(MtlGpuFamily::Apple6);
    }
    if family_mask & b::APPLE5 != 0 {
        return Some(MtlGpuFamily::Apple5);
    }
    if family_mask & b::APPLE4 != 0 {
        return Some(MtlGpuFamily::Apple4);
    }
    if family_mask & b::APPLE3 != 0 {
        return Some(MtlGpuFamily::Apple3);
    }
    if family_mask & b::APPLE2 != 0 {
        return Some(MtlGpuFamily::Apple2);
    }
    if family_mask & b::APPLE1 != 0 {
        return Some(MtlGpuFamily::Apple1);
    }
    if family_mask & b::MAC2 != 0 {
        return Some(MtlGpuFamily::Mac2);
    }
    if family_mask & b::MAC_CATALYST2 != 0 {
        return Some(MtlGpuFamily::MacCatalyst2);
    }
    if family_mask & b::MAC1 != 0 {
        return Some(MtlGpuFamily::Mac1);
    }
    if family_mask & b::MAC_CATALYST1 != 0 {
        return Some(MtlGpuFamily::MacCatalyst1);
    }
    if family_mask & b::COMMON3 != 0 {
        return Some(MtlGpuFamily::Common3);
    }
    if family_mask & b::COMMON2 != 0 {
        return Some(MtlGpuFamily::Common2);
    }
    if family_mask & b::COMMON1 != 0 {
        return Some(MtlGpuFamily::Common1);
    }
    None
}

/// Mirrors `GrMtlCaps::initGPUFamily` / `getGPUFamily` / `getGPUFamilyFromFeatureSet`.
pub const fn detect_ganesh_gpu_family(probe: &MtlDeviceProbe) -> ResolvedGpuFamily {
    use family_probe_bits as b;
    let highest_mtl_family = detect_highest_mtl_family(probe.family_mask);

    if probe.os.avail_macos_10_15_ios_13 {
        // Apple Silicon (SDK >= 230 checks Apple7; Apple8/9 imply Apple7)
        if probe.family_mask & (b::APPLE7 | b::APPLE8 | b::APPLE9) != 0 {
            return ResolvedGpuFamily {
                ganesh_family: GaneshMtlGpuFamily::Apple,
                group: 7,
                highest_mtl_family,
            };
        }
        if !probe.os.is_mac_build {
            if probe.family_mask & b::APPLE6 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 6,
                    highest_mtl_family,
                };
            }
            if probe.family_mask & b::APPLE5 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 5,
                    highest_mtl_family,
                };
            }
            if probe.family_mask & b::APPLE4 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 4,
                    highest_mtl_family,
                };
            }
            if probe.family_mask & b::APPLE3 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 3,
                    highest_mtl_family,
                };
            }
            if probe.family_mask & b::APPLE2 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 2,
                    highest_mtl_family,
                };
            }
            if probe.family_mask & b::APPLE1 != 0 {
                return ResolvedGpuFamily {
                    ganesh_family: GaneshMtlGpuFamily::Apple,
                    group: 1,
                    highest_mtl_family,
                };
            }
        }
        let mac_family = if probe.is_intel_name {
            GaneshMtlGpuFamily::MacIntel
        } else {
            GaneshMtlGpuFamily::Mac
        };
        if probe.family_mask & (b::MAC2 | b::MAC_CATALYST2) != 0 {
            return ResolvedGpuFamily {
                ganesh_family: mac_family,
                group: 2,
                highest_mtl_family,
            };
        }
        if probe.family_mask & (b::MAC1 | b::MAC_CATALYST1) != 0 {
            return ResolvedGpuFamily {
                ganesh_family: mac_family,
                group: 1,
                highest_mtl_family,
            };
        }
    } else if probe.legacy_feature_set_matched {
        return ResolvedGpuFamily {
            ganesh_family: if probe.legacy_is_apple {
                GaneshMtlGpuFamily::Apple
            } else {
                GaneshMtlGpuFamily::Mac
            },
            group: probe.legacy_group,
            highest_mtl_family,
        };
    }

    // Fallback to minimum defaults
    ResolvedGpuFamily {
        ganesh_family: if probe.os.is_mac_build {
            GaneshMtlGpuFamily::Mac
        } else {
            GaneshMtlGpuFamily::Apple
        },
        group: 1,
        highest_mtl_family,
    }
}

/// Format flags mirroring `GrMtlCaps::FormatInfo` flags.
pub mod format_flags {
    pub const TEXTURABLE: u16 = 0x1;
    pub const RENDERABLE: u16 = 0x2;
    pub const MSAA: u16 = 0x4;
    pub const RESOLVE: u16 = 0x8;
    pub const ALL: u16 = TEXTURABLE | RENDERABLE | MSAA | RESOLVE;
}

/// Color-type flags mirroring `GrMtlCaps::ColorTypeInfo` flags.
pub mod color_type_flags {
    pub const UPLOAD_DATA: u32 = 0x1;
    pub const RENDERABLE: u32 = 0x2;
}

/// Mirrors `GrMtlCaps::ColorTypeInfo`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlColorTypeInfo {
    pub color_type: GrColorType,
    pub flags: u32,
    pub read_swizzle: SwizzleKey,
    pub write_swizzle: SwizzleKey,
}

impl Default for MtlColorTypeInfo {
    fn default() -> Self {
        Self {
            color_type: GrColorType::Unknown,
            flags: 0,
            read_swizzle: SwizzleKey::RGBA,
            write_swizzle: SwizzleKey::RGBA,
        }
    }
}

/// Mirrors `GrMtlCaps::FormatInfo` (up to 3 color types per format).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct MtlFormatInfo {
    pub mtl_format: u32,
    pub flags: u16,
    pub color_type_infos: [MtlColorTypeInfo; 3],
    pub color_type_count: usize,
}

impl MtlFormatInfo {
    pub fn color_type_flags(&self, ct: GrColorType) -> u32 {
        for i in 0..self.color_type_count {
            if self.color_type_infos[i].color_type == ct {
                return self.color_type_infos[i].flags;
            }
        }
        0
    }

    pub fn find_color_type(&self, ct: GrColorType) -> Option<&MtlColorTypeInfo> {
        for i in 0..self.color_type_count {
            if self.color_type_infos[i].color_type == ct {
                return Some(&self.color_type_infos[i]);
            }
        }
        None
    }
}

/// Complete resolved `GrMtlCaps` capability, shader caps, sample counts, and format table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MtlCapsResolved {
    pub gpu_family: GaneshMtlGpuFamily,
    pub family_group: i32,
    pub highest_mtl_family: Option<MtlGpuFamily>,
    pub is_mac_build: bool,
    pub avail_macos_11: bool,

    // GrCaps fields
    pub max_vertex_attributes: i32,
    pub perform_partial_clears_as_draws: bool,
    pub read_pixels_row_bytes_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_texture_size: i32,
    pub max_push_constants_size: usize,
    pub transfer_buffer_row_bytes_alignment: usize,
    pub transfer_from_buffer_to_buffer_alignment: usize,
    pub buffer_update_data_preserve_alignment: usize,
    pub buffers_are_initially_zero: bool,
    pub sample_counts: [i32; 4],
    pub sample_count_len: usize,
    pub clamp_to_border_support: bool,
    pub buffer_map_threshold: usize,
    pub oversized_stencil_support: bool,
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub reuse_scratch_textures: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub texture_barrier_support: bool,
    pub sample_locations_support: bool,
    pub draw_instanced_support: bool,
    pub native_draw_indirect_support: bool,
    pub gpu_tracing_support: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub dynamic_state_array_geometry_processor_texture_support: bool,
    pub store_and_multisample_resolve_support: bool,
    pub prefer_discardable_msaa_attachment: bool,
    pub preferred_stencil_format: u32,

    // GrShaderCaps fields
    pub shader_flat_interpolation_support: bool,
    pub shader_prefer_flat_interpolation: bool,
    pub shader_derivative_support: bool,
    pub shader_explicit_texture_lod_support: bool,
    pub shader_dual_source_blending_support: bool,
    pub shader_vector_clamp_min_max_support: bool,
    pub shader_dst_read_in_shader_support: bool,
    pub shader_integer_support: bool,
    pub shader_nonsquare_matrix_support: bool,
    pub shader_inverse_hyperbolic_support: bool,
    pub shader_vertex_id_support: bool,
    pub shader_infinity_support: bool,
    pub shader_nonconstant_array_index_support: bool,
    pub shader_float_is_32_bits: bool,
    pub shader_half_is_32_bits: bool,
    pub shader_max_fragment_samplers: i32,

    // Format table (19 slots max; 18 active on iOS, 19 on macOS)
    pub format_table: [MtlFormatInfo; 19],
    pub format_table_len: usize,
    pub color_type_to_format: [u32; GR_COLOR_TYPE_COUNT],
}

impl MtlCapsResolved {
    /// Builds the complete `GrMtlCaps` configuration from a `MtlDeviceProbe`.
    pub fn from_probe(probe: &MtlDeviceProbe) -> Self {
        let resolved = detect_ganesh_gpu_family(probe);
        let family = resolved.ganesh_family;
        let group = resolved.group;
        let is_mac = family.is_mac();
        let is_apple = family.is_apple();
        let is_intel = family.is_intel();
        let is_mac_build = probe.os.is_mac_build;

        let max_rt_size = if is_mac || group >= 3 { 16384 } else { 8192 };

        let mut sample_counts = [0i32; 4];
        sample_counts[0] = 1;
        let mut sample_count_len = 1usize;
        if probe.os.avail_ios_9_tvos_9 {
            if probe.sample_count_mask & sample_count_bits::SAMPLE_2 != 0 {
                sample_counts[sample_count_len] = 2;
                sample_count_len += 1;
            }
            if probe.sample_count_mask & sample_count_bits::SAMPLE_4 != 0 {
                sample_counts[sample_count_len] = 4;
                sample_count_len += 1;
            }
            if probe.sample_count_mask & sample_count_bits::SAMPLE_8 != 0 {
                sample_counts[sample_count_len] = 8;
                sample_count_len += 1;
            }
        }

        let draw_instanced = probe.os.avail_macos_10_11_ios_9 && (is_mac || group >= 3);
        let semaphore_support = probe.os.avail_macos_10_14_ios_12;

        let mut caps = Self {
            gpu_family: family,
            family_group: group,
            highest_mtl_family: resolved.highest_mtl_family,
            is_mac_build,
            avail_macos_11: probe.os.avail_macos_11,

            max_vertex_attributes: 31,
            perform_partial_clears_as_draws: true,
            read_pixels_row_bytes_support: true,
            write_pixels_row_bytes_support: true,
            transfer_pixels_to_row_bytes_support: true,
            max_render_target_size: max_rt_size,
            max_preferred_render_target_size: max_rt_size,
            max_texture_size: max_rt_size,
            max_push_constants_size: 4 * 1024,
            transfer_buffer_row_bytes_alignment: 1,
            transfer_from_buffer_to_buffer_alignment: if is_mac { 4 } else { 1 },
            buffer_update_data_preserve_alignment: if is_mac { 4 } else { 1 },
            buffers_are_initially_zero: true,
            sample_counts,
            sample_count_len,
            clamp_to_border_support: is_mac_build && probe.os.avail_macos_10_12,
            buffer_map_threshold: 0,
            oversized_stencil_support: true,
            npot_texture_tile_support: true,
            mipmap_support: true,
            aniso_support: true,
            reuse_scratch_textures: true,
            transfer_from_buffer_to_texture_support: true,
            transfer_from_surface_to_buffer_support: true,
            transfer_from_buffer_to_buffer_support: true,
            texture_barrier_support: false,
            sample_locations_support: false,
            draw_instanced_support: draw_instanced,
            native_draw_indirect_support: draw_instanced,
            gpu_tracing_support: false,
            semaphore_support,
            backend_semaphore_support: semaphore_support,
            finished_proc_async_callback_support: true,
            cross_context_texture_support: true,
            half_float_vertex_attribute_support: true,
            dynamic_state_array_geometry_processor_texture_support: true,
            store_and_multisample_resolve_support: is_apple && group >= 3,
            prefer_discardable_msaa_attachment: is_apple,
            preferred_stencil_format: pf::STENCIL8,

            shader_flat_interpolation_support: true,
            shader_prefer_flat_interpolation: true,
            shader_derivative_support: true,
            shader_explicit_texture_lod_support: true,
            shader_dual_source_blending_support: probe.os.avail_macos_10_12_ios_11,
            shader_vector_clamp_min_max_support: !is_intel,
            shader_dst_read_in_shader_support: false,
            shader_integer_support: true,
            shader_nonsquare_matrix_support: true,
            shader_inverse_hyperbolic_support: true,
            shader_vertex_id_support: true,
            shader_infinity_support: true,
            shader_nonconstant_array_index_support: true,
            shader_float_is_32_bits: true,
            shader_half_is_32_bits: false,
            shader_max_fragment_samplers: 16,

            format_table: [MtlFormatInfo::default(); 19],
            format_table_len: if is_mac_build { 19 } else { 18 },
            color_type_to_format: [pf::INVALID; GR_COLOR_TYPE_COUNT],
        };

        caps.init_format_table(&probe.os);
        caps
    }

    fn set_format_entry(&mut self, mtl_format: u32, flags: u16, ct_infos: &[MtlColorTypeInfo]) {
        if let Some(idx) = format_index(mtl_format, self.is_mac_build) {
            let entry = &mut self.format_table[idx];
            entry.mtl_format = mtl_format;
            entry.flags = flags;
            entry.color_type_count = ct_infos.len();
            for (i, ct) in ct_infos.iter().enumerate() {
                entry.color_type_infos[i] = *ct;
            }
        }
    }

    fn set_color_type(&mut self, ct: GrColorType, formats: &[u32]) {
        for &fmt in formats {
            if let Some(idx) = format_index(fmt, self.is_mac_build) {
                let entry = &self.format_table[idx];
                if entry.find_color_type(ct).is_some() {
                    self.color_type_to_format[ct as usize] = fmt;
                    return;
                }
            }
        }
    }

    fn init_format_table(&mut self, os: &MtlOsAvailability) {
        use color_type_flags as ctf;
        use format_flags as ff;

        let list = crate::formats::format_list(self.is_mac_build);
        for (i, &fmt) in list.iter().enumerate() {
            self.format_table[i].mtl_format = fmt;
        }

        let is_mac = self.gpu_family.is_mac();
        let is_apple = self.gpu_family.is_apple();
        let group = self.family_group;

        let upload_render = ctf::UPLOAD_DATA | ctf::RENDERABLE;
        let ct = |color_type, flags, read_swizzle, write_swizzle| MtlColorTypeInfo {
            color_type,
            flags,
            read_swizzle,
            write_swizzle,
        };

        // R8Unorm
        self.set_format_entry(
            pf::R8_UNORM,
            ff::ALL,
            &[
                ct(GrColorType::R8, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(
                    GrColorType::Alpha8,
                    upload_render,
                    SwizzleKey::ZERO_ZERO_ZERO_R,
                    SwizzleKey::A_ZERO_ZERO_ZERO,
                ),
                ct(GrColorType::Gray8, ctf::UPLOAD_DATA, SwizzleKey::RRR1, SwizzleKey::RGBA),
            ],
        );

        // A8Unorm
        self.set_format_entry(
            pf::A8_UNORM,
            ff::TEXTURABLE,
            &[ct(GrColorType::Alpha8, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // B5G6R5Unorm & ABGR4Unorm (Apple GPUs on macOS 11+ / iOS 8+ / tvOS 9+)
        if os.avail_macos_11_ios_8_tvos_9 && is_apple {
            self.set_format_entry(
                pf::B5G6R5_UNORM,
                ff::ALL,
                &[ct(GrColorType::Bgr565, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
            );
            self.set_format_entry(
                pf::ABGR4_UNORM,
                ff::ALL,
                &[ct(GrColorType::Abgr4444, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
            );
        }

        // RGBA8Unorm
        self.set_format_entry(
            pf::RGBA8_UNORM,
            ff::ALL,
            &[
                ct(GrColorType::Rgba8888, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(GrColorType::Rgb888x, ctf::UPLOAD_DATA, SwizzleKey::RGB1, SwizzleKey::RGBA),
            ],
        );

        // RG8Unorm
        self.set_format_entry(
            pf::RG8_UNORM,
            ff::ALL,
            &[ct(GrColorType::Rg88, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // BGRA8Unorm
        self.set_format_entry(
            pf::BGRA8_UNORM,
            ff::ALL,
            &[
                ct(GrColorType::Bgra8888, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(GrColorType::Bgr888x, ctf::UPLOAD_DATA, SwizzleKey::RGB1, SwizzleKey::RGBA),
            ],
        );

        // RGBA8Unorm_sRGB
        self.set_format_entry(
            pf::RGBA8_UNORM_SRGB,
            ff::ALL,
            &[ct(GrColorType::Rgba8888Srgb, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // RGB10A2Unorm
        let rgb10a2_flags = if is_mac || group >= 3 {
            ff::ALL
        } else {
            ff::TEXTURABLE
        };
        self.set_format_entry(
            pf::RGB10A2_UNORM,
            rgb10a2_flags,
            &[
                ct(GrColorType::Rgba1010102, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(GrColorType::Rgb101010x, ctf::UPLOAD_DATA, SwizzleKey::RGB1, SwizzleKey::RGBA),
            ],
        );

        // BGR10A2Unorm
        if os.avail_macos_10_13_ios_11 {
            let bgr10a2_flags = if is_mac && group == 1 {
                ff::TEXTURABLE
            } else {
                ff::ALL
            };
            self.set_format_entry(
                pf::BGR10A2_UNORM,
                bgr10a2_flags,
                &[ct(GrColorType::Bgra1010102, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
            );
        }

        // R16Float
        self.set_format_entry(
            pf::R16_FLOAT,
            ff::ALL,
            &[
                ct(
                    GrColorType::AlphaF16,
                    upload_render,
                    SwizzleKey::ZERO_ZERO_ZERO_R,
                    SwizzleKey::A_ZERO_ZERO_ZERO,
                ),
                ct(GrColorType::RF16, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
            ],
        );

        // RGBA16Float
        self.set_format_entry(
            pf::RGBA16_FLOAT,
            ff::ALL,
            &[
                ct(GrColorType::RgbaF16, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(GrColorType::RgbaF16Clamped, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
                ct(GrColorType::RgbF16F16F16x, ctf::UPLOAD_DATA, SwizzleKey::RGB1, SwizzleKey::RGBA),
            ],
        );

        // R16Unorm
        let unorm16_flags = if is_mac {
            ff::ALL
        } else {
            ff::TEXTURABLE | ff::RENDERABLE
        };
        self.set_format_entry(
            pf::R16_UNORM,
            unorm16_flags,
            &[
                ct(
                    GrColorType::Alpha16,
                    upload_render,
                    SwizzleKey::ZERO_ZERO_ZERO_R,
                    SwizzleKey::A_ZERO_ZERO_ZERO,
                ),
                ct(GrColorType::R16, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA),
            ],
        );

        // RG16Unorm
        self.set_format_entry(
            pf::RG16_UNORM,
            unorm16_flags,
            &[ct(GrColorType::Rg1616, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // ETC2_RGB8
        if os.avail_macos_11_ios_8_tvos_9 && is_apple {
            self.set_format_entry(pf::ETC2_RGB8, ff::TEXTURABLE, &[]);
        }

        // BC1_RGBA (macOS builds on Mac GPUs only)
        if self.is_mac_build && is_mac {
            self.set_format_entry(pf::BC1_RGBA, ff::TEXTURABLE, &[]);
        }

        // RGBA16Unorm
        self.set_format_entry(
            pf::RGBA16_UNORM,
            unorm16_flags,
            &[ct(GrColorType::Rgba16161616, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // RG16Float
        self.set_format_entry(
            pf::RG16_FLOAT,
            ff::ALL,
            &[ct(GrColorType::RgF16, upload_render, SwizzleKey::RGBA, SwizzleKey::RGBA)],
        );

        // ColorType -> Format table
        self.set_color_type(GrColorType::Alpha8, &[pf::R8_UNORM, pf::A8_UNORM]);
        if os.avail_macos_11_ios_8_tvos_9 && is_apple {
            self.set_color_type(GrColorType::Bgr565, &[pf::B5G6R5_UNORM]);
            self.set_color_type(GrColorType::Abgr4444, &[pf::ABGR4_UNORM]);
        }
        self.set_color_type(GrColorType::Rgba8888, &[pf::RGBA8_UNORM]);
        self.set_color_type(GrColorType::Rgba8888Srgb, &[pf::RGBA8_UNORM_SRGB]);
        self.set_color_type(GrColorType::Rgb888x, &[pf::RGBA8_UNORM]);
        self.set_color_type(GrColorType::R8, &[pf::R8_UNORM]);
        self.set_color_type(GrColorType::Rg88, &[pf::RG8_UNORM]);
        self.set_color_type(GrColorType::Bgra8888, &[pf::BGRA8_UNORM]);
        self.set_color_type(GrColorType::Bgr888x, &[pf::BGRA8_UNORM]);
        self.set_color_type(GrColorType::Rgba1010102, &[pf::RGB10A2_UNORM]);
        if os.avail_macos_10_13_ios_11 {
            self.set_color_type(GrColorType::Bgra1010102, &[pf::BGR10A2_UNORM]);
        }
        self.set_color_type(GrColorType::Rgb101010x, &[pf::RGB10A2_UNORM]);
        self.set_color_type(GrColorType::Gray8, &[pf::R8_UNORM]);
        self.set_color_type(GrColorType::AlphaF16, &[pf::R16_FLOAT]);
        self.set_color_type(GrColorType::RF16, &[pf::R16_FLOAT]);
        self.set_color_type(GrColorType::RgbaF16, &[pf::RGBA16_FLOAT]);
        self.set_color_type(GrColorType::RgbaF16Clamped, &[pf::RGBA16_FLOAT]);
        self.set_color_type(GrColorType::RgbF16F16F16x, &[pf::RGBA16_FLOAT]);
        self.set_color_type(GrColorType::Alpha16, &[pf::R16_UNORM]);
        self.set_color_type(GrColorType::R16, &[pf::R16_UNORM]);
        self.set_color_type(GrColorType::Rg1616, &[pf::RG16_UNORM]);
        self.set_color_type(GrColorType::Rgba16161616, &[pf::RGBA16_UNORM]);
        self.set_color_type(GrColorType::RgF16, &[pf::RG16_FLOAT]);
    }

    pub fn format_info(&self, mtl_format: u32) -> Option<&MtlFormatInfo> {
        let idx = format_index(mtl_format, self.is_mac_build)?;
        Some(&self.format_table[idx])
    }

    pub fn is_format_srgb(&self, mtl_format: u32) -> bool {
        mtl_format_is_srgb(mtl_format)
    }

    pub fn is_format_texturable(&self, mtl_format: u32) -> bool {
        self.format_info(mtl_format)
            .map(|info| (info.flags & format_flags::TEXTURABLE) != 0)
            .unwrap_or(false)
    }

    pub fn max_render_target_sample_count(&self, mtl_format: u32) -> i32 {
        let Some(info) = self.format_info(mtl_format) else {
            return 0;
        };
        if (info.flags & format_flags::MSAA) != 0 {
            self.sample_counts[self.sample_count_len - 1]
        } else if (info.flags & format_flags::RENDERABLE) != 0 {
            1
        } else {
            0
        }
    }

    pub fn is_format_renderable(&self, mtl_format: u32, sample_count: i32) -> bool {
        sample_count <= self.max_render_target_sample_count(mtl_format)
    }

    pub fn is_format_as_color_type_renderable(
        &self,
        ct: GrColorType,
        mtl_format: u32,
        sample_count: i32,
    ) -> bool {
        if !self.is_format_renderable(mtl_format, sample_count) {
            return false;
        }
        let Some(info) = self.format_info(mtl_format) else {
            return false;
        };
        (info.color_type_flags(ct) & color_type_flags::RENDERABLE) != 0
    }

    pub fn get_render_target_sample_count(&self, requested_count: i32, mtl_format: u32) -> i32 {
        let requested = requested_count.max(1);
        let Some(info) = self.format_info(mtl_format) else {
            return 0;
        };
        if (info.flags & format_flags::RENDERABLE) == 0 {
            return 0;
        }
        if (info.flags & format_flags::MSAA) != 0 {
            for i in 0..self.sample_count_len {
                if self.sample_counts[i] >= requested {
                    return self.sample_counts[i];
                }
            }
        }
        if requested == 1 {
            1
        } else {
            0
        }
    }

    pub fn format_from_compression_type(&self, compression: TextureCompressionType) -> u32 {
        match compression {
            TextureCompressionType::None => pf::INVALID,
            TextureCompressionType::Etc2Rgb8Unorm => {
                if self.avail_macos_11 && self.gpu_family.is_apple() {
                    pf::ETC2_RGB8
                } else {
                    pf::INVALID
                }
            }
            TextureCompressionType::Bc1Rgb8Unorm => pf::INVALID,
            TextureCompressionType::Bc1Rgba8Unorm => {
                if self.is_mac_build && self.gpu_family.is_mac() {
                    pf::BC1_RGBA
                } else {
                    pf::INVALID
                }
            }
        }
    }

    pub fn are_color_type_and_format_compatible(&self, ct: GrColorType, mtl_format: u32) -> bool {
        self.format_info(mtl_format)
            .and_then(|info| info.find_color_type(ct))
            .is_some()
    }

    pub fn read_swizzle(&self, mtl_format: u32, ct: GrColorType) -> Option<SwizzleKey> {
        self.format_info(mtl_format)?
            .find_color_type(ct)
            .map(|c| c.read_swizzle)
    }

    pub fn write_swizzle(&self, mtl_format: u32, ct: GrColorType) -> Option<SwizzleKey> {
        self.format_info(mtl_format)?
            .find_color_type(ct)
            .map(|c| c.write_swizzle)
    }

    pub fn supported_write_pixels_color_type(
        &self,
        surface_color_type: GrColorType,
        surface_mtl_format: u32,
    ) -> (GrColorType, usize) {
        let offset_alignment = surface_color_type.bytes_per_pixel();
        if let Some(info) = self.format_info(surface_mtl_format) {
            if info.find_color_type(surface_color_type).is_some() {
                return (surface_color_type, offset_alignment);
            }
        }
        (GrColorType::Unknown, 0)
    }

    pub fn supported_read_pixels_color_type(
        &self,
        src_color_type: GrColorType,
        src_mtl_format: u32,
    ) -> (GrColorType, usize) {
        let compression =
            crate::formats::mtl_format_to_compression_type(src_mtl_format, self.is_mac_build);
        if compression != TextureCompressionType::None {
            if !self.is_mac_build {
                return (GrColorType::Unknown, 0);
            }
            let ct = if compression.is_opaque() {
                GrColorType::Rgb888x
            } else {
                GrColorType::Rgba8888
            };
            return (ct, 0);
        }

        let offset_alignment = src_color_type.bytes_per_pixel();
        if let Some(info) = self.format_info(src_mtl_format) {
            if info.find_color_type(src_color_type).is_some() {
                return (src_color_type, offset_alignment);
            }
        }
        (GrColorType::Unknown, 0)
    }

    pub const fn min_buffer_alignment(&self) -> usize {
        if self.gpu_family.is_mac() {
            4
        } else {
            1
        }
    }
}

/// Integer rectangle `(left, top, right, bottom)` matching `SkIRect`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn make_xywh(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            left: x,
            top: y,
            right: x.saturating_add(w),
            bottom: y.saturating_add(h),
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub const fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    /// Mirrors `SkIRect::intersect(const SkIRect&)` boolean return.
    pub const fn intersects(&self, other: &Self) -> bool {
        let l = if self.left > other.left {
            self.left
        } else {
            other.left
        };
        let t = if self.top > other.top {
            self.top
        } else {
            other.top
        };
        let r = if self.right < other.right {
            self.right
        } else {
            other.right
        };
        let b = if self.bottom < other.bottom {
            self.bottom
        } else {
            other.bottom
        };
        l < r && t < b
    }
}

/// Mirrors `GrMtlCaps::canCopyAsBlit`.
pub const fn can_copy_as_blit(
    dst_format: u32,
    dst_sample_count: i32,
    src_format: u32,
    src_sample_count: i32,
    src_rect: IRect,
    dst_x: i32,
    dst_y: i32,
    are_dst_src_same_obj: bool,
) -> bool {
    if dst_format == pf::INVALID || dst_format != src_format {
        return false;
    }
    if (dst_sample_count > 1 || src_sample_count > 1) && (dst_sample_count != src_sample_count) {
        return false;
    }
    if are_dst_src_same_obj {
        let dst_rect = IRect::make_xywh(dst_x, dst_y, src_rect.width(), src_rect.height());
        if dst_rect.intersects(&src_rect) {
            return false;
        }
    }
    true
}

/// Mirrors `GrMtlCaps::canCopyAsResolve`.
#[allow(clippy::too_many_arguments)]
pub const fn can_copy_as_resolve(
    dst_format: u32,
    dst_sample_count: i32,
    src_format: u32,
    src_sample_count: i32,
    src_is_render_target: bool,
    src_width: i32,
    src_height: i32,
    src_rect: IRect,
    dst_x: i32,
    dst_y: i32,
    are_dst_src_same_obj: bool,
) -> bool {
    if are_dst_src_same_obj {
        return false;
    }
    if dst_format != src_format {
        return false;
    }
    if dst_sample_count > 1 || src_sample_count == 1 || !src_is_render_target {
        return false;
    }
    if dst_x != 0 || dst_y != 0 {
        return false;
    }
    if src_rect.left != 0
        || src_rect.top != 0
        || src_rect.right != src_width
        || src_rect.bottom != src_height
    {
        return false;
    }
    true
}

/// Mirrors `GrMtlCaps::onCanCopySurface`.
#[allow(clippy::too_many_arguments)]
pub const fn can_copy_surface(
    dst_format: u32,
    dst_sample_count: i32,
    dst_rect: IRect,
    src_format: u32,
    src_sample_count: i32,
    src_is_render_target: bool,
    src_width: i32,
    src_height: i32,
    src_rect: IRect,
    are_dst_src_same_obj: bool,
) -> bool {
    if src_rect.width() != dst_rect.width() || src_rect.height() != dst_rect.height() {
        return false;
    }
    if can_copy_as_blit(
        dst_format,
        dst_sample_count,
        src_format,
        src_sample_count,
        src_rect,
        dst_rect.left,
        dst_rect.top,
        are_dst_src_same_obj,
    ) {
        return true;
    }
    can_copy_as_resolve(
        dst_format,
        dst_sample_count,
        src_format,
        src_sample_count,
        src_is_render_target,
        src_width,
        src_height,
        src_rect,
        dst_rect.left,
        dst_rect.top,
        are_dst_src_same_obj,
    )
}

/// Mirrors `GrCaps::SurfaceReadPixelsSupport`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceReadPixelsSupport {
    Supported = 0,
    CopyToTexture2D = 1,
    Unsupported = 2,
}

/// Mirrors `GrMtlCaps::onSurfaceSupportsWritePixels`.
pub const fn surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
) -> bool {
    if is_render_target {
        rt_num_samples <= 1 && is_texture
    } else {
        true
    }
}

/// Mirrors `GrMtlCaps::surfaceSupportsReadPixels`.
pub const fn surface_supports_read_pixels(
    has_texture: bool,
    tex_mtl_format: u32,
    is_mac_build: bool,
    has_render_target: bool,
    rt_num_samples: i32,
    rt_has_resolve_attachment: bool,
) -> SurfaceReadPixelsSupport {
    if has_texture && mtl_format_is_compressed(tex_mtl_format, is_mac_build) {
        return SurfaceReadPixelsSupport::CopyToTexture2D;
    }
    if has_render_target && rt_num_samples > 1 && !rt_has_resolve_attachment {
        return SurfaceReadPixelsSupport::CopyToTexture2D;
    }
    SurfaceReadPixelsSupport::Supported
}

/// Mirrors `GrMtlCaps::getDstCopyRestrictions`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DstCopyRestrictionsPlan {
    pub must_copy_whole_src: bool,
    pub rects_must_match: bool,
}

pub const fn dst_copy_restrictions(
    is_render_target_proxy: bool,
    num_samples: i32,
) -> DstCopyRestrictionsPlan {
    if is_render_target_proxy && num_samples > 1 {
        DstCopyRestrictionsPlan {
            must_copy_whole_src: true,
            rects_must_match: true,
        }
    } else {
        DstCopyRestrictionsPlan {
            must_copy_whole_src: false,
            rects_must_match: false,
        }
    }
}

/// Mirrors `GrMtlCaps::renderTargetSupportsDiscardableMSAA`.
pub const fn render_target_supports_discardable_msaa(
    has_resolve_attachment: bool,
    resolve_framebuffer_only: bool,
    num_samples: i32,
    prefer_discardable_msaa_attachment: bool,
) -> bool {
    has_resolve_attachment
        && !resolve_framebuffer_only
        && num_samples > 1
        && prefer_discardable_msaa_attachment
}

/// Computes the 4 Metal-specific header words written to `GrProgramDesc` before `pipeline().genKey`.
pub const fn program_desc_mtl_header_words(
    mtl_format: u32,
    num_samples: u32,
    needs_stencil: bool,
    preferred_stencil_format: u32,
    is_stencil_enabled: bool,
) -> [u32; 4] {
    [
        mtl_format,
        num_samples,
        if needs_stencil {
            preferred_stencil_format
        } else {
            pf::INVALID
        },
        if is_stencil_enabled { 1 } else { 0 },
    ]
}

/// Mirrors `GrMtlCaps::getStencilPixelFormat(const GrProgramDesc&)`.
///
/// `mtl_key_tail` is the slice of `uint32_t` words starting at `initialKeyLength / 4`.
pub fn extract_stencil_pixel_format_from_desc(mtl_key_tail: &[u32]) -> u32 {
    if mtl_key_tail.len() < 3 {
        return pf::INVALID;
    }
    mtl_key_tail[2]
}
