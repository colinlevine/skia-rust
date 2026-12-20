//! C++/Rust FFI boundary for skia-rs.
//!
//! `unsafe` is strictly restricted to this boundary crate; all logic crates
//! use `#![forbid(unsafe_code)]`.

pub mod bitmap;
pub mod canvas;
pub mod codec_bmp;
pub mod codec_core;
#[cfg(feature = "codec_gif")]
pub mod codec_gif;
#[cfg(feature = "codec_jpeg")]
pub mod codec_jpeg;
pub mod codec_meta;
#[cfg(feature = "codec_png")]
pub mod codec_png;
#[cfg(feature = "codec_raw")]
pub mod codec_raw;
#[cfg(feature = "codec_webp")]
pub mod codec_webp;
pub mod color;
pub mod colorfilters;
pub mod core_types;
pub mod effects;
#[cfg(feature = "ganesh")]
pub mod ganesh_atlas_text;
#[cfg(feature = "ganesh")]
pub mod ganesh_core;
#[cfg(feature = "ganesh")]
pub mod ganesh_effects;
#[cfg(feature = "ganesh")]
pub mod ganesh_geom;
#[cfg(feature = "ganesh_gl")]
pub mod ganesh_gl_core;
#[cfg(feature = "ganesh_gl")]
pub mod ganesh_gl_gpu;
#[cfg(feature = "ganesh")]
pub mod ganesh_glsl;
#[cfg(feature = "ganesh")]
pub mod ganesh_ops_draw;
#[cfg(feature = "ganesh")]
pub mod ganesh_ops_path;
#[cfg(feature = "ganesh")]
pub mod ganesh_resources;
#[cfg(feature = "ganesh")]
pub mod ganesh_surface;
#[cfg(feature = "ganesh")]
pub mod ganesh_tasks;
#[cfg(feature = "ganesh_vk")]
pub mod ganesh_vk_core;
#[cfg(feature = "ganesh_vk")]
pub mod ganesh_vk_gpu;
pub mod geometry;
pub mod geometry_curves;
#[cfg(feature = "gpu_shared")]
pub mod gpu_shared;
#[cfg(feature = "gpu_shared")]
pub mod gpu_text;
#[cfg(feature = "gpu_vk_shared")]
pub mod gpu_vk_shared;
#[cfg(feature = "graphite")]
pub mod graphite_geom;
#[cfg(feature = "graphite")]
pub mod graphite_core;
#[cfg(feature = "graphite")]
pub mod graphite_shaders;
#[cfg(feature = "graphite")]
pub mod graphite_render;
#[cfg(feature = "graphite")]
pub mod graphite_precompile;
#[cfg(feature = "graphite")]
pub mod graphite_tasks;
#[cfg(feature = "graphite_dawn")]
pub mod graphite_dawn;
#[cfg(feature = "graphite")]
pub mod graphite_device;
#[cfg(feature = "graphite_vk")]
pub mod graphite_vk_core;
#[cfg(feature = "graphite_vk")]
pub mod graphite_vk_exec;
pub mod image;
pub mod imagefilters;
pub mod math;
pub mod matrix_rrect;
pub mod md5;
pub mod path;
pub mod pathops;
pub mod picture;
pub mod raster;
pub mod region;
pub mod runtime_effect;
pub mod scan;
pub mod shaders;
pub mod sksl_analysis;
pub mod sksl_core;
#[cfg(feature = "sksl_codegen")]
pub mod sksl_glsl;
pub mod sksl_ir_expr;
pub mod sksl_ir_types;
#[cfg(feature = "sksl_codegen")]
pub mod sksl_metal;
pub mod sksl_parser;
pub mod sksl_rp;
#[cfg(feature = "sksl_codegen")]
pub mod sksl_spirv;
pub mod sksl_transform;
#[cfg(feature = "sksl_codegen")]
pub mod sksl_wgsl;
pub mod text;
pub mod bentleyottmann;
pub mod skcms;
pub mod xml_json;
pub mod resources;
#[cfg(feature = "unicode")]
pub mod unicode;
#[cfg(feature = "svg_writer")]
pub mod svg_writer;
pub mod sksg;
pub mod shaper;
#[cfg(feature = "pdf")]
pub mod pdf_core;
#[cfg(feature = "skottie")]
pub mod skottie_core;
#[cfg(feature = "skparagraph")]
pub mod paragraph_core;
#[cfg(feature = "pdf")]
pub mod pdf_device;
#[cfg(feature = "svg_dom")]
pub mod svg_dom;
#[cfg(feature = "skottie")]
pub mod skottie_layers;
#[cfg(feature = "skparagraph")]
pub mod paragraph_layout;
#[cfg(feature = "svg_dom")]
pub mod svg_filters;
#[cfg(feature = "skottie")]
pub mod skottie_effects;
#[cfg(feature = "editor")]
pub mod editor;
pub mod runtime_os;
pub mod runtime_alloc;
pub mod runtime_sync;
pub mod sfnt;
pub mod utils;
pub mod runtime_cache;
pub mod capture_android;
pub mod raster_opts_lowp;
#[cfg(feature = "mod_freetype")]
pub mod freetype;
#[cfg(feature = "fontmgr_linux")]
pub mod fontmgr_linux;
pub mod raster_opts_highp;
#[cfg(feature = "fontconfig")]
pub mod fontconfig_opt;
#[cfg(feature = "opt_backends")]
pub mod opt_backends;
#[cfg(feature = "win_ports")]
pub mod win_ports;
#[cfg(feature = "win_ports")]
pub mod win_xps;
#[cfg(feature = "ganesh_d3d")]
pub mod ganesh_d3d_core;
#[cfg(feature = "ganesh_d3d")]
pub mod ganesh_d3d_gpu;
#[cfg(feature = "android_ndk")]
pub mod android_ndk;
#[cfg(feature = "canvaskit")]
pub mod wasm_canvaskit;
#[cfg(feature = "apple_ports")]
pub mod apple_ports;
#[cfg(feature = "mtl_shared")]
pub mod mtl_shared;
#[cfg(feature = "ganesh_mtl")]
pub mod ganesh_mtl_gpu;
#[cfg(feature = "graphite_mtl")]
pub mod graphite_mtl;

/// Minimal `GrMemoryPool` FFI symbols needed by `GrMemoryPool_rust.cpp` (in
/// `unity_skia_sksl.cpp`) when building pure-CPU Skia (`skia_enable_ganesh=false`)
/// without `skia-rs-ganesh-core`.
#[cfg(not(feature = "ganesh"))]
mod ganesh_core_mempool {
    use core::ffi::c_void;
    use core::slice;

    type BytesOutCb = extern "C" fn(*const u8, usize, *mut c_void);

    #[no_mangle]
    pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_pin_sizes(
        prealloc_size: usize,
        min_alloc_size: usize,
        min_allocation_size: usize,
        max_allocation_size: usize,
        out_prealloc: *mut usize,
        out_min_alloc: *mut usize,
    ) {
        if !out_prealloc.is_null() {
            *out_prealloc = prealloc_size.clamp(min_allocation_size, max_allocation_size);
        }
        if !out_min_alloc.is_null() {
            *out_min_alloc = min_alloc_size.clamp(min_allocation_size, max_allocation_size);
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_head_inline_bytes(
        prealloc_size: usize,
        allocator_offset: usize,
        allocator_size: usize,
    ) -> usize {
        prealloc_size - allocator_offset - allocator_size
    }

    #[no_mangle]
    pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_plan_release(
        alive: i32,
        out_new_alive: *mut i32,
    ) -> u32 {
        if alive == 1 {
            if !out_new_alive.is_null() {
                *out_new_alive = 0;
            }
            0
        } else {
            if !out_new_alive.is_null() {
                *out_new_alive = alive - 1;
            }
            1
        }
    }

    #[no_mangle]
    pub unsafe extern "C" fn skia_rs_ganesh_core_memory_pool_format_leaks(
        ids: *const i32,
        count: usize,
        out_cb: BytesOutCb,
        ctx: *mut c_void,
    ) -> bool {
        if ids.is_null() || count == 0 {
            return false;
        }
        let ids = slice::from_raw_parts(ids, count);
        let n = ids.len();
        let mut out = String::new();
        for (idx, &id) in ids.iter().enumerate() {
            let i = idx + 1;
            if i == 1 {
                out.push_str(&format!(
                    "Leaked {} IDs (in no particular order): {}{}",
                    n,
                    id,
                    if n == i { "\n" } else { "" }
                ));
            } else if i < 11 {
                out.push_str(&format!(", {}{}", id, if n == i { "\n" } else { "" }));
            } else if i == 11 {
                out.push_str(", ...\n");
                break;
            }
        }
        out_cb(out.as_ptr(), out.len(), ctx);
        true
    }
}
