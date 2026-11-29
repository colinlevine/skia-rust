/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.1 C++/Rust FFI bridge for shared GPU (`skia_shared_gpu_sources` subset):
// Replaces 16 C++ files under `src/gpu/`:
//   Blend.cpp, BlendFormula.cpp, BlurUtils.cpp, DataUtils.cpp, DitherUtils.cpp,
//   GlobalResourceStats.cpp, GradientBitmap.cpp, MutableTextureState.cpp,
//   RectanizerPow2.cpp, RectanizerSkyline.cpp, ResourceKey.cpp,
//   ShaderErrorHandler.cpp, SkBackingFit.cpp, SkSLToBackend.cpp, Swizzle.cpp,
//   TiledTextureUtils.cpp
//
// Companion bridge file:
//   GpuTessellate_rust.cpp -> replaces src/gpu/tessellate/{FixedCountBufferUtils,Tessellation}.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkIPoint16.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkSamplingPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/Blend.h"
#include "src/gpu/BlendFormula.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/DitherUtils.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/GradientBitmap.h"
#include "src/gpu/MutableTextureStatePriv.h"
#include "src/gpu/Rectanizer.h"
#include "src/gpu/RectanizerPow2.h"
#include "src/gpu/RectanizerSkyline.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/SkSLToBackend.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/TiledTextureUtils.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkImage_Raster.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/utils/SkShaderUtils.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <string>
#include <tuple>
#include <vector>

// ============================================================================
// Compile-time ABI & enum discriminant static_asserts (C++ <-> Rust FFI)
// ============================================================================

static_assert(sizeof(SkISize) == 8);
static_assert(sizeof(SkIRect) == 16);
static_assert(sizeof(SkRect) == 16);
static_assert(sizeof(SkPoint) == 8);
static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPMColor4f) == 16);

static_assert(static_cast<int>(SkBlendMode::kClear) == 0);
static_assert(static_cast<int>(SkBlendMode::kLastCoeffMode) == 14);
static_assert(static_cast<int>(SkBlendMode::kLastMode) == 28);

static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kAdd) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kIllegal) == 18);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kZero) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kIllegal) == 16);

static_assert(static_cast<int>(skgpu::BlendFormula::kNone_OutputType) == 0);
static_assert(static_cast<int>(skgpu::BlendFormula::kISCModulate_OutputType) == 5);

static_assert(static_cast<int>(SkTextureCompressionType::kNone) == 0);
static_assert(static_cast<int>(SkTextureCompressionType::kETC2_RGB8_UNORM) == 1);
static_assert(static_cast<int>(SkTextureCompressionType::kBC1_RGB8_UNORM) == 2);
static_assert(static_cast<int>(SkTextureCompressionType::kBC1_RGBA8_UNORM) == 3);

static_assert(static_cast<uint32_t>(skgpu::BackendApi::kDawn) == 0);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kMetal) == 1);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kVulkan) == 2);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kMock) == 3);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kUnsupported) == 4);

static_assert(static_cast<int>(skgpu::TiledTextureUtils::ImageDrawMode::kOptimized) == 0);
static_assert(static_cast<int>(skgpu::TiledTextureUtils::ImageDrawMode::kDecal) == 1);
static_assert(static_cast<int>(skgpu::TiledTextureUtils::ImageDrawMode::kSkip) == 2);

static_assert(kUnknown_SkColorType == 0);
static_assert(kRGBA_8888_SkColorType == 4);
static_assert(kBGR_888x_SkColorType == 29);

namespace {

struct FfiBlendFormula {
    uint8_t primary_output;
    uint8_t secondary_output;
    uint8_t equation;
    uint8_t src_coeff;
    uint8_t dst_coeff;
    uint8_t props;
};

struct FfiResourceStatsSnapshot {
    bool has_been_used;
    size_t total;
    size_t purgeable;
    size_t budgeted;
    size_t unbudgeted;
    size_t backend_tex;
};

struct FfiPow2Row {
    int16_t loc_x;
    int16_t loc_y;
    int32_t row_height;
};

struct FfiSkylineSegment {
    int32_t x;
    int32_t y;
    int32_t width;
};

struct FfiBackendDebugPrintPlan {
    bool print_banner;
    bool print_sksl;
    bool print_post_compile_sksl;
    bool print_backend_sl;
};

struct FfiPlannedTile {
    SkIRect tile_subset;
    SkRect local_src_rect;
    SkRect dst_rect;
    uint32_t aa_flags;
};

extern "C" {
// 1. Blend
const char* skia_rs_gpu_blend_func_name(int32_t mode);
const float* skia_rs_gpu_porter_duff_blend_constants(int32_t mode, size_t* out_len);
void skia_rs_gpu_reduced_blend_mode_info(int32_t mode,
                                         const char** out_func,
                                         const float** out_data,
                                         size_t* out_len);
size_t skia_rs_gpu_blend_info_dump(bool writes_color,
                                   uint8_t equation,
                                   uint8_t src_blend,
                                   uint8_t dst_blend,
                                   uint32_t const_rgba,
                                   uint8_t* out_buf,
                                   size_t out_cap);

// 2. BlendFormula
bool skia_rs_gpu_get_blend_formula(bool is_opaque,
                                   bool has_coverage,
                                   int32_t xfermode,
                                   FfiBlendFormula* out);
bool skia_rs_gpu_get_lcd_blend_formula(int32_t xfermode, FfiBlendFormula* out);

// 3. BlurUtils
int32_t skia_rs_gpu_compute_integral_table_width(float six_sigma);
void skia_rs_gpu_fill_integral_table(uint8_t* dst, size_t width);
bool skia_rs_gpu_can_alloc_circle_profile(float sigma, int32_t profile_width);
bool skia_rs_gpu_fill_circle_profile(float sigma,
                                     float radius,
                                     uint8_t* dst,
                                     size_t profile_width);
void skia_rs_gpu_fill_half_plane_profile(uint8_t* dst, size_t profile_width);
bool skia_rs_gpu_fill_rrect_blur_mask(SkRect rrect_rect,
                                      SkVector radii,
                                      SkISize dimensions,
                                      float sigma,
                                      uint8_t* dst,
                                      size_t row_bytes);

// 4. DataUtils
size_t skia_rs_gpu_num_compressed_blocks(int32_t compression, SkISize base_dimensions);
size_t skia_rs_gpu_compressed_row_bytes(int32_t compression, int32_t width);
SkISize skia_rs_gpu_compressed_dimensions(int32_t compression, SkISize base_dimensions);
SkISize skia_rs_gpu_compressed_dimensions_in_blocks(int32_t compression, SkISize base_dimensions);
void skia_rs_gpu_fill_in_compressed_data(int32_t compression,
                                         SkISize dimensions,
                                         bool mipmapped,
                                         uint8_t* dst,
                                         float r,
                                         float g,
                                         float b,
                                         float a);

// 5. DitherUtils
float skia_rs_gpu_dither_range_for_config(int32_t dst_color_type);
const uint8_t* skia_rs_gpu_dither_lut_ptr();

// 6. GlobalResourceStats
void skia_rs_gpu_stats_record_new_resource(bool is_protected, size_t size, bool budgeted);
void skia_rs_gpu_stats_record_purge_resource(bool is_protected, size_t size);
void skia_rs_gpu_stats_record_budget_change(bool is_protected, size_t size, bool new_budget);
void skia_rs_gpu_stats_record_updated_size(bool is_protected,
                                           size_t new_size,
                                           size_t old_size,
                                           bool budgeted);
void skia_rs_gpu_stats_record_purgeable(bool is_protected, size_t size);
void skia_rs_gpu_stats_record_nonpurgeable(bool is_protected, size_t size);
void skia_rs_gpu_stats_record_create_backend_texture(bool is_protected, size_t size);
void skia_rs_gpu_stats_record_delete_backend_texture(bool is_protected, size_t size);
void skia_rs_gpu_stats_snapshot(bool is_protected, FfiResourceStatsSnapshot* out);

// 7. GradientBitmap
bool skia_rs_gpu_encode_gradient_stop_to_half(float offset,
                                              float* out_mantissa,
                                              float* out_exponent);
bool skia_rs_gpu_fill_gradient_color_and_offset_rows(size_t num_stops,
                                                     const float (*colors_rgba)[4],
                                                     const float* offsets,
                                                     uint16_t* row0_f16,
                                                     uint16_t* row1_f16);

// 8. MutableTextureState
uint8_t skia_rs_gpu_mutable_texture_state_plan_set(uint32_t* dst_backend,
                                                   bool* dst_is_valid,
                                                   uint32_t src_backend,
                                                   bool src_is_valid);

// 9. RectanizerPow2
bool skia_rs_gpu_rectanizer_pow2_add_rect_inplace(int32_t container_width,
                                                  int32_t container_height,
                                                  FfiPow2Row* rows,
                                                  int32_t* next_strip_y,
                                                  int32_t* area_so_far,
                                                  int32_t width,
                                                  int32_t height,
                                                  int16_t* out_x,
                                                  int16_t* out_y);

// 10. RectanizerSkyline
bool skia_rs_gpu_rectanizer_skyline_fits(const FfiSkylineSegment* segments,
                                         size_t count,
                                         int32_t container_width,
                                         int32_t container_height,
                                         size_t skyline_index,
                                         int32_t width,
                                         int32_t height,
                                         int32_t* out_y);
size_t skia_rs_gpu_rectanizer_skyline_add_level(const FfiSkylineSegment* in_segments,
                                                size_t in_count,
                                                int32_t container_width,
                                                int32_t container_height,
                                                size_t skyline_index,
                                                int32_t x,
                                                int32_t y,
                                                int32_t width,
                                                int32_t height,
                                                FfiSkylineSegment* out_segments,
                                                size_t out_cap);
uint8_t skia_rs_gpu_rectanizer_skyline_add_rect_inplace(const FfiSkylineSegment* in_segments,
                                                        size_t in_count,
                                                        int32_t container_width,
                                                        int32_t container_height,
                                                        int32_t* area_so_far,
                                                        int32_t width,
                                                        int32_t height,
                                                        FfiSkylineSegment* out_segments,
                                                        size_t out_cap,
                                                        size_t* out_count,
                                                        int16_t* out_x,
                                                        int16_t* out_y);

// 11. ResourceKey
uint16_t skia_rs_gpu_generate_resource_type();
uint16_t skia_rs_gpu_generate_unique_key_domain();
uint32_t skia_rs_gpu_resource_key_hash(const uint8_t* data, size_t byte_len);

// 12. ShaderErrorHandler
size_t skia_rs_gpu_build_shader_error_message(const uint8_t* shader,
                                              size_t shader_len,
                                              const uint8_t* errors,
                                              size_t errors_len,
                                              uint8_t* out_buf,
                                              size_t out_cap);

// 13. SkBackingFit
SkISize skia_rs_gpu_get_approx_size(SkISize size);

// 14. SkSLToBackend
FfiBackendDebugPrintPlan skia_rs_gpu_sksl_to_backend_print_plan(bool compile_print_sksl,
                                                                bool compile_print_native,
                                                                bool has_backend_label);
size_t skia_rs_gpu_spirv_as_hex_stream(const uint32_t* words,
                                       size_t word_count,
                                       uint8_t* out_buf,
                                       size_t out_cap);

// 15. Swizzle
uint8_t skia_rs_gpu_swizzle_pipeline_action(uint16_t key, uint32_t* out_char_bits);
void skia_rs_gpu_swizzle_as_string(uint16_t key, uint8_t* out5);

// 16. TiledTextureUtils
bool skia_rs_gpu_should_tile_image(SkIRect conservative_clip_bounds,
                                   SkISize image_size,
                                   const SkMatrix* ctm,
                                   const SkMatrix* src_to_dst,
                                   const SkRect* src_opt,
                                   int32_t max_tile_size,
                                   size_t cache_size,
                                   int32_t* out_tile_size,
                                   SkIRect* out_clipped_subset);
int32_t skia_rs_gpu_optimize_sample_area(SkISize image_size,
                                         SkRect orig_src_rect,
                                         SkRect orig_dst_rect,
                                         const SkPoint* dst_clip_4,
                                         SkRect* out_src_rect,
                                         SkRect* out_dst_rect,
                                         SkMatrix* out_src_to_dst);
bool skia_rs_gpu_can_disable_mipmap(const SkMatrix* view_m,
                                    const SkMatrix* local_m,
                                    bool sharpen_mipmapped_textures);
void skia_rs_gpu_clamped_outset_with_offset(SkIRect* i_rect,
                                            int32_t outset,
                                            SkPoint* offset,
                                            SkIRect clamp);
int32_t skia_rs_gpu_compute_tile_filter_pad(bool use_cubic,
                                            bool filter_is_linear,
                                            bool is_aniso);
void* skia_rs_gpu_plan_tiled_image_draw(SkISize original_size,
                                        int32_t tile_size,
                                        const SkMatrix* src_to_dst,
                                        SkRect src_rect,
                                        SkIRect clipped_src_irect,
                                        uint32_t orig_aa_flags,
                                        bool is_fast_constraint,
                                        bool needs_filter_outset,
                                        bool use_cubic,
                                        size_t* out_count);
const FfiPlannedTile* skia_rs_gpu_planned_tiles_data(const void* ptr);
void skia_rs_gpu_planned_tiles_free(void* ptr);
}  // extern "C"

}  // anonymous namespace

namespace skgpu {

// ============================================================================
// 1. Blend
// ============================================================================

const char* BlendFuncName(SkBlendMode mode) {
    const char* name = skia_rs_gpu_blend_func_name(static_cast<int32_t>(mode));
    if (name) {
        return name;
    }
    SkUNREACHABLE;
}

SkSpan<const float> GetPorterDuffBlendConstants(SkBlendMode mode) {
    size_t len = 0;
    const float* ptr = skia_rs_gpu_porter_duff_blend_constants(static_cast<int32_t>(mode), &len);
    return ptr ? SkSpan<const float>(ptr, len) : SkSpan<const float>{};
}

ReducedBlendModeInfo GetReducedBlendModeInfo(SkBlendMode mode) {
    const char* func = nullptr;
    const float* data = nullptr;
    size_t len = 0;
    skia_rs_gpu_reduced_blend_mode_info(static_cast<int32_t>(mode), &func, &data, &len);
    return {func, data ? SkSpan<const float>(data, len) : SkSpan<const float>{}};
}

#ifdef SK_DEBUG
SkString BlendInfo::dump() const {
    SkASSERT(fEquation != BlendEquation::kIllegal);
    SkASSERT(fSrcBlend != BlendCoeff::kIllegal);
    SkASSERT(fDstBlend != BlendCoeff::kIllegal);
    const uint32_t constRgba = fBlendConstant.toBytes_RGBA();
    size_t needed = skia_rs_gpu_blend_info_dump(fWritesColor,
                                                static_cast<uint8_t>(fEquation),
                                                static_cast<uint8_t>(fSrcBlend),
                                                static_cast<uint8_t>(fDstBlend),
                                                constRgba,
                                                nullptr,
                                                0);
    SkString out(needed);
    skia_rs_gpu_blend_info_dump(fWritesColor,
                                static_cast<uint8_t>(fEquation),
                                static_cast<uint8_t>(fSrcBlend),
                                static_cast<uint8_t>(fDstBlend),
                                constRgba,
                                reinterpret_cast<uint8_t*>(out.data()),
                                needed);
    return out;
}
#endif

// ============================================================================
// 2. BlendFormula
// ============================================================================

BlendFormula GetBlendFormula(bool isOpaque, bool hasCoverage, SkBlendMode xfermode) {
    SkASSERT((unsigned)xfermode <= (unsigned)SkBlendMode::kLastCoeffMode);
    FfiBlendFormula f{};
    SkAssertResult(skia_rs_gpu_get_blend_formula(
            isOpaque, hasCoverage, static_cast<int32_t>(xfermode), &f));
    return BlendFormula(static_cast<BlendFormula::OutputType>(f.primary_output),
                        static_cast<BlendFormula::OutputType>(f.secondary_output),
                        static_cast<BlendEquation>(f.equation),
                        static_cast<BlendCoeff>(f.src_coeff),
                        static_cast<BlendCoeff>(f.dst_coeff));
}

BlendFormula GetLCDBlendFormula(SkBlendMode xfermode) {
    SkASSERT((unsigned)xfermode <= (unsigned)SkBlendMode::kLastCoeffMode);
    FfiBlendFormula f{};
    SkAssertResult(skia_rs_gpu_get_lcd_blend_formula(static_cast<int32_t>(xfermode), &f));
    return BlendFormula(static_cast<BlendFormula::OutputType>(f.primary_output),
                        static_cast<BlendFormula::OutputType>(f.secondary_output),
                        static_cast<BlendEquation>(f.equation),
                        static_cast<BlendCoeff>(f.src_coeff),
                        static_cast<BlendCoeff>(f.dst_coeff));
}

// ============================================================================
// 3. BlurUtils
// ============================================================================

SkBitmap CreateIntegralTable(int width) {
    SkBitmap table;
    if (width <= 0) {
        return table;
    }
    if (!table.tryAllocPixels(SkImageInfo::MakeA8(width, 1))) {
        return table;
    }
    skia_rs_gpu_fill_integral_table(table.getAddr8(0, 0), static_cast<size_t>(width));
    table.setImmutable();
    return table;
}

int ComputeIntegralTableWidth(float sixSigma) {
    return skia_rs_gpu_compute_integral_table_width(sixSigma);
}

SkBitmap CreateCircleProfile(float sigma, float radius, int profileWidth) {
    SkBitmap bitmap;
    if (!skia_rs_gpu_can_alloc_circle_profile(sigma, profileWidth) ||
        !bitmap.tryAllocPixels(SkImageInfo::MakeA8(profileWidth, 1))) {
        return bitmap;
    }
    if (!skia_rs_gpu_fill_circle_profile(
                sigma, radius, bitmap.getAddr8(0, 0), static_cast<size_t>(profileWidth))) {
        return {};
    }
    bitmap.setImmutable();
    return bitmap;
}

SkBitmap CreateHalfPlaneProfile(int profileWidth) {
    SkASSERT(!(profileWidth & 0x1));
    SkBitmap bitmap;
    if (!bitmap.tryAllocPixels(SkImageInfo::MakeA8(profileWidth, 1))) {
        return bitmap;
    }
    skia_rs_gpu_fill_half_plane_profile(bitmap.getAddr8(0, 0), static_cast<size_t>(profileWidth));
    bitmap.setImmutable();
    return bitmap;
}

SkBitmap CreateRRectBlurMask(const SkRRect& rrectToDraw, const SkISize& dimensions, float sigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(sigma));
    SkASSERT(dimensions.width() % 2);
    SkASSERT(dimensions.height() % 2);
    SkVector radii = rrectToDraw.getSimpleRadii();
    SkASSERT(SkScalarNearlyEqual(radii.fX, radii.fY));

    SkBitmap result;
    if (!result.tryAllocPixels(SkImageInfo::MakeA8(dimensions.width(), dimensions.height()))) {
        return {};
    }
    if (!skia_rs_gpu_fill_rrect_blur_mask(rrectToDraw.rect(),
                                          radii,
                                          dimensions,
                                          sigma,
                                          result.getAddr8(0, 0),
                                          result.rowBytes())) {
        return {};
    }
    result.setImmutable();
    return result;
}

// ============================================================================
// 4. DataUtils
// ============================================================================

size_t NumCompressedBlocks(SkTextureCompressionType type, SkISize baseDimensions) {
    return skia_rs_gpu_num_compressed_blocks(static_cast<int32_t>(type), baseDimensions);
}

size_t CompressedRowBytes(SkTextureCompressionType type, int width) {
    return skia_rs_gpu_compressed_row_bytes(static_cast<int32_t>(type), width);
}

SkISize CompressedDimensions(SkTextureCompressionType type, SkISize baseDimensions) {
    return skia_rs_gpu_compressed_dimensions(static_cast<int32_t>(type), baseDimensions);
}

SkISize CompressedDimensionsInBlocks(SkTextureCompressionType type, SkISize baseDimensions) {
    return skia_rs_gpu_compressed_dimensions_in_blocks(static_cast<int32_t>(type), baseDimensions);
}

void FillInCompressedData(SkTextureCompressionType type,
                          SkISize dimensions,
                          skgpu::Mipmapped mipmapped,
                          char* dstPixels,
                          const SkColor4f& colorf) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    skia_rs_gpu_fill_in_compressed_data(static_cast<int32_t>(type),
                                        dimensions,
                                        mipmapped == skgpu::Mipmapped::kYes,
                                        reinterpret_cast<uint8_t*>(dstPixels),
                                        colorf.fR,
                                        colorf.fG,
                                        colorf.fB,
                                        colorf.fA);
}

// ============================================================================
// 5. DitherUtils
// ============================================================================

#ifndef SK_IGNORE_GPU_DITHER

float DitherRangeForConfig(SkColorType dstColorType) {
    SkASSERT(dstColorType != kUnknown_SkColorType);
    return skia_rs_gpu_dither_range_for_config(static_cast<int32_t>(dstColorType));
}

SkBitmap MakeDitherLUT() {
    SkBitmap bmp;
    const uint8_t* ptr = skia_rs_gpu_dither_lut_ptr();
    bmp.installPixels(SkImageInfo::MakeA8(8, 8), const_cast<uint8_t*>(ptr), 8);
    bmp.setImmutable();
    return bmp;
}

#endif  // SK_IGNORE_GPU_DITHER

// ============================================================================
// 6. GlobalResourceStats
// ============================================================================

#if !defined(SK_DISABLE_TRACING)

GlobalResourceStats& GlobalResourceStats::Singleton(Protected isProtected) {
    static GlobalResourceStats kUnprotected{Protected::kNo};
    static GlobalResourceStats kProtected{Protected::kYes};
    return isProtected == Protected::kYes ? kProtected : kUnprotected;
}

void GlobalResourceStats::recordNewResource(size_t size, Budgeted budgeted) {
    skia_rs_gpu_stats_record_new_resource(
            fProtected == Protected::kYes, size, budgeted == Budgeted::kYes);
}

void GlobalResourceStats::recordPurgeResource(size_t size) {
    skia_rs_gpu_stats_record_purge_resource(fProtected == Protected::kYes, size);
}

void GlobalResourceStats::recordResourceBudgetChange(size_t size, Budgeted newBudget) {
    skia_rs_gpu_stats_record_budget_change(
            fProtected == Protected::kYes, size, newBudget == Budgeted::kYes);
}

void GlobalResourceStats::recordResourceUpdatedSize(size_t newSize,
                                                    size_t oldSize,
                                                    Budgeted budgeted) {
    skia_rs_gpu_stats_record_updated_size(
            fProtected == Protected::kYes, newSize, oldSize, budgeted == Budgeted::kYes);
}

void GlobalResourceStats::recordResourcePurgeable(size_t size) {
    skia_rs_gpu_stats_record_purgeable(fProtected == Protected::kYes, size);
}

void GlobalResourceStats::recordResourceNonpurgeable(size_t size) {
    skia_rs_gpu_stats_record_nonpurgeable(fProtected == Protected::kYes, size);
}

void GlobalResourceStats::recordCreateBackendTexture(size_t size) {
    skia_rs_gpu_stats_record_create_backend_texture(fProtected == Protected::kYes, size);
    this->traceStatsSummary();
}

void GlobalResourceStats::recordDeleteBackendTexture(size_t size) {
    skia_rs_gpu_stats_record_delete_backend_texture(fProtected == Protected::kYes, size);
    this->traceStatsSummary();
}

void GlobalResourceStats::traceStatsSummary() const {
    FfiResourceStatsSnapshot snap{};
    skia_rs_gpu_stats_snapshot(fProtected == Protected::kYes, &snap);
    if (!snap.has_been_used) {
        return;
    }

    const size_t total = snap.total;
    const size_t purgeable = snap.purgeable;
    const size_t budgeted = snap.budgeted;
    const size_t unbudgeted = snap.unbudgeted;
    const size_t backendTex = snap.backend_tex;

#define TRACE_STATS(label)                                                                      \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Total GPU Bytes", total);                   \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Purgeable GPU Bytes", purgeable);           \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Budgeted GPU Bytes", budgeted);             \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Unbudgeted GPU Bytes", unbudgeted);         \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Backend Texture GPU Bytes", backendTex);

    if (fProtected == Protected::kYes) {
        TRACE_STATS("Skia Protected")
    } else {
        TRACE_STATS("Skia Unprotected")
    }

#undef TRACE_STATS
}

#endif  // !defined(SK_DISABLE_TRACING)

// ============================================================================
// 7. GradientBitmap
// ============================================================================

bool EncodeGradientStopToHalf(float offset, float* mantissa, float* exponent) {
    return skia_rs_gpu_encode_gradient_stop_to_half(offset, mantissa, exponent);
}

SkBitmap CreateGradientColorAndOffsetBitmap(int numStops,
                                            const SkPMColor4f* colors,
                                            const float* offsets) {
    SkBitmap colorsAndOffsetsBitmap;
    if (numStops <= 0 ||
        !colorsAndOffsetsBitmap.tryAllocPixels(
                SkImageInfo::Make(numStops, 2, kRGBA_F16_SkColorType, kPremul_SkAlphaType))) {
        return {};
    }

    uint16_t* row0 = static_cast<uint16_t*>(colorsAndOffsetsBitmap.getAddr(0, 0));
    uint16_t* row1 = static_cast<uint16_t*>(colorsAndOffsetsBitmap.getAddr(0, 1));
    if (!skia_rs_gpu_fill_gradient_color_and_offset_rows(
                static_cast<size_t>(numStops),
                reinterpret_cast<const float (*)[4]>(colors),
                offsets,
                row0,
                row1)) {
        return {};
    }

    return colorsAndOffsetsBitmap;
}

// ============================================================================
// 8. MutableTextureState
// ============================================================================

MutableTextureState::MutableTextureState()
        : fBackend(BackendApi::kUnsupported), fIsValid(false) {}

MutableTextureState::~MutableTextureState() = default;

MutableTextureState::MutableTextureState(const MutableTextureState& that) : fIsValid(false) {
    this->set(that);
}

MutableTextureState& MutableTextureState::operator=(const MutableTextureState& that) {
    if (this != &that) {
        this->set(that);
    }
    return *this;
}

void MutableTextureState::set(const MutableTextureState& that) {
    SkASSERT(!fIsValid || this->fBackend == that.fBackend);
    uint32_t dstBackend = static_cast<uint32_t>(fBackend);
    bool dstIsValid = fIsValid;
    uint8_t action = skia_rs_gpu_mutable_texture_state_plan_set(
            &dstBackend, &dstIsValid, static_cast<uint32_t>(that.fBackend), that.fIsValid);
    fBackend = static_cast<BackendApi>(dstBackend);
    fIsValid = dstIsValid;
    if (action == 0) {
        return;
    }
    fStateData.reset();
    if (action == 1) {
        that.fStateData->copyTo(fStateData);
    } else {
        SK_ABORT("Unknown BackendApi");
    }
}

MutableTextureStateData::~MutableTextureStateData() = default;

// ============================================================================
// 9. RectanizerPow2
// ============================================================================

bool RectanizerPow2::addRect(int width, int height, SkIPoint16* loc) {
    FfiPow2Row rows[kMaxExponent];
    for (int i = 0; i < kMaxExponent; ++i) {
        rows[i] = {fRows[i].fLoc.fX, fRows[i].fLoc.fY, fRows[i].fRowHeight};
    }
    int16_t outX = 0;
    int16_t outY = 0;
    bool ok = skia_rs_gpu_rectanizer_pow2_add_rect_inplace(this->width(),
                                                           this->height(),
                                                           rows,
                                                           &fNextStripY,
                                                           &fAreaSoFar,
                                                           width,
                                                           height,
                                                           &outX,
                                                           &outY);
    if (!ok) {
        return false;
    }
    for (int i = 0; i < kMaxExponent; ++i) {
        fRows[i].fLoc.fX = rows[i].loc_x;
        fRows[i].fLoc.fY = rows[i].loc_y;
        fRows[i].fRowHeight = rows[i].row_height;
    }
    loc->fX = outX;
    loc->fY = outY;
    return true;
}

// ============================================================================
// 10. RectanizerSkyline
// ============================================================================

bool RectanizerSkyline::addRect(int width, int height, SkIPoint16* loc) {
    const size_t inCount = static_cast<size_t>(fSkyline.size());
    std::vector<FfiSkylineSegment> inSegs(inCount);
    for (size_t i = 0; i < inCount; ++i) {
        inSegs[i] = {fSkyline[i].fX, fSkyline[i].fY, fSkyline[i].fWidth};
    }
    std::vector<FfiSkylineSegment> outSegs(inCount + 1);
    size_t outCount = 0;
    int16_t outX = 0;
    int16_t outY = 0;
    uint8_t status = skia_rs_gpu_rectanizer_skyline_add_rect_inplace(inSegs.data(),
                                                                     inCount,
                                                                     this->width(),
                                                                     this->height(),
                                                                     &fAreaSoFar,
                                                                     width,
                                                                     height,
                                                                     outSegs.data(),
                                                                     outSegs.size(),
                                                                     &outCount,
                                                                     &outX,
                                                                     &outY);
    if (status == 2) {
        fSkyline.resize(static_cast<int>(outCount));
        for (size_t i = 0; i < outCount; ++i) {
            fSkyline[i] = {outSegs[i].x, outSegs[i].y, outSegs[i].width};
        }
        loc->fX = outX;
        loc->fY = outY;
        return true;
    }
    if (status == 1) {
        loc->fX = 0;
        loc->fY = 0;
    }
    return false;
}

bool RectanizerSkyline::rectangleFits(int skylineIndex, int width, int height, int* ypos) const {
    const size_t count = static_cast<size_t>(fSkyline.size());
    std::vector<FfiSkylineSegment> segs(count);
    for (size_t i = 0; i < count; ++i) {
        segs[i] = {fSkyline[i].fX, fSkyline[i].fY, fSkyline[i].fWidth};
    }
    return skia_rs_gpu_rectanizer_skyline_fits(segs.data(),
                                               count,
                                               this->width(),
                                               this->height(),
                                               static_cast<size_t>(skylineIndex),
                                               width,
                                               height,
                                               ypos);
}

void RectanizerSkyline::addSkylineLevel(int skylineIndex, int x, int y, int width, int height) {
    const size_t inCount = static_cast<size_t>(fSkyline.size());
    std::vector<FfiSkylineSegment> inSegs(inCount);
    for (size_t i = 0; i < inCount; ++i) {
        inSegs[i] = {fSkyline[i].fX, fSkyline[i].fY, fSkyline[i].fWidth};
    }
    std::vector<FfiSkylineSegment> outSegs(inCount + 1);
    size_t outCount = skia_rs_gpu_rectanizer_skyline_add_level(inSegs.data(),
                                                               inCount,
                                                               this->width(),
                                                               this->height(),
                                                               static_cast<size_t>(skylineIndex),
                                                               x,
                                                               y,
                                                               width,
                                                               height,
                                                               outSegs.data(),
                                                               outSegs.size());
    fSkyline.resize(static_cast<int>(outCount));
    for (size_t i = 0; i < outCount; ++i) {
        fSkyline[i] = {outSegs[i].x, outSegs[i].y, outSegs[i].width};
    }
}

Rectanizer* Rectanizer::Factory(int width, int height) {
    return new RectanizerSkyline(width, height);
}

// ============================================================================
// 11. ResourceKey
// ============================================================================

ScratchKey::ResourceType ScratchKey::GenerateResourceType() {
    uint16_t type = skia_rs_gpu_generate_resource_type();
    if (type == 0) {
        SK_ABORT("Too many Resource Types");
    }
    return type;
}

UniqueKey::Domain UniqueKey::GenerateDomain() {
    uint16_t domain = skia_rs_gpu_generate_unique_key_domain();
    if (domain == 0) {
        SK_ABORT("Too many skgpu::UniqueKey Domains");
    }
    return domain;
}

uint32_t ResourceKeyHash(const uint32_t* data, size_t size) {
    return skia_rs_gpu_resource_key_hash(reinterpret_cast<const uint8_t*>(data), size);
}

// ============================================================================
// 12. ShaderErrorHandler
// ============================================================================

ShaderErrorHandler* DefaultShaderErrorHandler() {
    class DefaultShaderErrorHandlerImpl : public ShaderErrorHandler {
    public:
        void compileError(const char* shader, const char* errors) override {
            const size_t sLen = shader ? std::strlen(shader) : 0;
            const size_t eLen = errors ? std::strlen(errors) : 0;
            size_t needed = skia_rs_gpu_build_shader_error_message(
                    reinterpret_cast<const uint8_t*>(shader),
                    sLen,
                    reinterpret_cast<const uint8_t*>(errors),
                    eLen,
                    nullptr,
                    0);
            std::string message(needed, '\0');
            skia_rs_gpu_build_shader_error_message(
                    reinterpret_cast<const uint8_t*>(shader),
                    sLen,
                    reinterpret_cast<const uint8_t*>(errors),
                    eLen,
                    reinterpret_cast<uint8_t*>(message.data()),
                    needed);
            SkShaderUtils::VisitLineByLine(message, [](int, const char* lineText) {
                SkDebugf("%s\n", lineText);
            });
            SkDEBUGFAILF("Shader compilation failed!\n\n%s", message.c_str());
        }
    };

    static DefaultShaderErrorHandlerImpl gHandler;
    return &gHandler;
}

// ============================================================================
// 13. SkBackingFit
// ============================================================================

SkISize GetApproxSize(SkISize size) {
    return skia_rs_gpu_get_approx_size(size);
}

// ============================================================================
// 14. SkSLToBackend
// ============================================================================

bool SkSLToBackend(const SkSL::ShaderCaps* caps,
                   bool (*toBackend)(SkSL::Program&, const SkSL::ShaderCaps*, SkSL::NativeShader*),
                   const char* backendLabel,
                   const std::string& sksl,
                   SkSL::ProgramKind programKind,
                   const SkSL::ProgramSettings& settings,
                   SkSL::NativeShader* output,
                   SkSL::ProgramInterface* outInterface,
                   ShaderErrorHandler* errorHandler) {
#ifdef SK_DEBUG
    std::string src = SkShaderUtils::PrettyPrint(sksl);
#else
    const std::string& src = sksl;
#endif
    SkSL::Compiler compiler;
    std::unique_ptr<SkSL::Program> program = compiler.convertProgram(programKind, src, settings);
    if (!program || !(*toBackend)(*program, caps, output)) {
        errorHandler->compileError(src.c_str(),
                                   compiler.errorText().c_str(),
                                   /*shaderWasCached=*/false);
        return false;
    }

#if defined(SK_PRINT_SKSL_SHADERS)
    constexpr bool kCompilePrintSkSL = true;
#else
    constexpr bool kCompilePrintSkSL = false;
#endif
#if defined(SK_PRINT_NATIVE_SHADERS)
    constexpr bool kCompilePrintNative = true;
#else
    constexpr bool kCompilePrintNative = false;
#endif

    FfiBackendDebugPrintPlan plan = skia_rs_gpu_sksl_to_backend_print_plan(
            kCompilePrintSkSL, kCompilePrintNative, backendLabel != nullptr);

    if (plan.print_banner) {
        SkShaderUtils::PrintShaderBanner(programKind);
        if (plan.print_sksl) {
            SkDebugf("SkSL:\n");
            SkShaderUtils::PrintLineByLine(SkShaderUtils::PrettyPrint(sksl));
        }
        if (plan.print_post_compile_sksl) {
            SkDebugf("SkSL (post-compilation):\n");
            SkShaderUtils::PrintLineByLine(SkShaderUtils::PrettyPrint(program->description()));
        }
        if (plan.print_backend_sl) {
            SkDebugf("%s:\n", backendLabel);
            if (output->isBinary()) {
                size_t needed = skia_rs_gpu_spirv_as_hex_stream(
                        output->fBinary.data(), output->fBinary.size(), nullptr, 0);
                std::string asHex(needed, '\0');
                skia_rs_gpu_spirv_as_hex_stream(output->fBinary.data(),
                                                output->fBinary.size(),
                                                reinterpret_cast<uint8_t*>(asHex.data()),
                                                needed);
                SkShaderUtils::PrintLineByLine(asHex);
            } else {
                SkShaderUtils::PrintLineByLine(output->fText);
            }
        }
    }

    if (outInterface) {
        *outInterface = program->fInterface;
    }
    return true;
}

// ============================================================================
// 15. Swizzle
// ============================================================================

void Swizzle::apply(SkRasterPipeline* pipeline) const {
    SkASSERT(pipeline);
    uint32_t charBits = 0;
    uint8_t action = skia_rs_gpu_swizzle_pipeline_action(fKey, &charBits);
    switch (action) {
        case 0:
            return;
        case 1:
            pipeline->append(SkRasterPipelineOp::swap_rb);
            return;
        case 2:
            pipeline->append(SkRasterPipelineOp::alpha_to_gray);
            return;
        case 3:
            pipeline->append(SkRasterPipelineOp::force_opaque);
            return;
        case 4:
            pipeline->append(SkRasterPipelineOp::swap_rb);
            pipeline->append(SkRasterPipelineOp::force_opaque);
            return;
        case 5:
            pipeline->append(SkRasterPipelineOp::alpha_to_red);
            return;
        default: {
            static_assert(sizeof(uintptr_t) >= 4 * sizeof(char));
            uintptr_t ctx = static_cast<uintptr_t>(charBits);
            pipeline->append(SkRasterPipelineOp::swizzle, ctx);
            return;
        }
    }
}

SkString Swizzle::asString() const {
    char swiz[5];
    skia_rs_gpu_swizzle_as_string(fKey, reinterpret_cast<uint8_t*>(swiz));
    return SkString(swiz);
}

// ============================================================================
// 16. TiledTextureUtils
// ============================================================================

namespace {

int draw_tiled_image_from_rust_plan(SkCanvas* canvas,
                                    const std::function<sk_sp<SkImage>(SkIRect)>& imageProc,
                                    SkISize originalSize,
                                    int tileSize,
                                    const SkMatrix& srcToDst,
                                    const SkRect& srcRect,
                                    const SkIRect& clippedSrcIRect,
                                    const SkPaint* paint,
                                    SkCanvas::QuadAAFlags origAAFlags,
                                    SkCanvas::SrcRectConstraint constraint,
                                    SkSamplingOptions sampling) {
    if (sampling.isAniso()) {
        sampling = SkSamplingPriv::AnisoFallback(/*imageIsMipped=*/false);
    }

    static_assert(SkCanvas::kLeft_QuadAAFlag == 0b0001);
    static_assert(SkCanvas::kTop_QuadAAFlag == 0b0010);
    static_assert(SkCanvas::kRight_QuadAAFlag == 0b0100);
    static_assert(SkCanvas::kBottom_QuadAAFlag == 0b1000);

    size_t tileCount = 0;
    void* planHandle = skia_rs_gpu_plan_tiled_image_draw(
            originalSize,
            tileSize,
            &srcToDst,
            srcRect,
            clippedSrcIRect,
            static_cast<uint32_t>(origAAFlags),
            constraint == SkCanvas::kFast_SrcRectConstraint,
            sampling.filter != SkFilterMode::kNearest || sampling.useCubic,
            sampling.useCubic,
            &tileCount);

    skia_private::TArray<SkCanvas::ImageSetEntry> imgSet(static_cast<int>(tileCount));
    int numTilesDrawn = 0;

    if (planHandle && tileCount > 0) {
        const FfiPlannedTile* planned = skia_rs_gpu_planned_tiles_data(planHandle);
        for (size_t i = 0; i < tileCount; ++i) {
            sk_sp<SkImage> image = imageProc(planned[i].tile_subset);
            if (!image) {
                continue;
            }
            imgSet.push_back(SkCanvas::ImageSetEntry(std::move(image),
                                                     planned[i].local_src_rect,
                                                     planned[i].dst_rect,
                                                     /*matrixIndex=*/-1,
                                                     /*alpha=*/1.0f,
                                                     planned[i].aa_flags,
                                                     /*hasClip=*/false));
            numTilesDrawn += 1;
        }
    }
    skia_rs_gpu_planned_tiles_free(planHandle);

    canvas->experimental_DrawEdgeAAImageSet(imgSet.data(),
                                            imgSet.size(),
                                            /*dstClips=*/nullptr,
                                            /*preViewMatrices=*/nullptr,
                                            sampling,
                                            paint,
                                            constraint);
    return numTilesDrawn;
}

}  // anonymous namespace

bool TiledTextureUtils::ShouldTileImage(SkIRect conservativeClipBounds,
                                        const SkISize& imageSize,
                                        const SkMatrix& ctm,
                                        const SkMatrix& srcToDst,
                                        const SkRect* src,
                                        int maxTileSize,
                                        size_t cacheSize,
                                        int* tileSize,
                                        SkIRect* clippedSubset) {
    return skia_rs_gpu_should_tile_image(conservativeClipBounds,
                                         imageSize,
                                         &ctm,
                                         &srcToDst,
                                         src,
                                         maxTileSize,
                                         cacheSize,
                                         tileSize,
                                         clippedSubset);
}

TiledTextureUtils::ImageDrawMode TiledTextureUtils::OptimizeSampleArea(const SkISize& imageSize,
                                                                       const SkRect& origSrcRect,
                                                                       const SkRect& origDstRect,
                                                                       const SkPoint dstClip[4],
                                                                       SkRect* outSrcRect,
                                                                       SkRect* outDstRect,
                                                                       SkMatrix* outSrcToDst) {
    return static_cast<ImageDrawMode>(skia_rs_gpu_optimize_sample_area(
            imageSize, origSrcRect, origDstRect, dstClip, outSrcRect, outDstRect, outSrcToDst));
}

bool TiledTextureUtils::CanDisableMipmap(const SkMatrix& viewM,
                                         const SkMatrix& localM,
                                         bool sharpenMipmappedTextures) {
    return skia_rs_gpu_can_disable_mipmap(&viewM, &localM, sharpenMipmappedTextures);
}

void TiledTextureUtils::ClampedOutsetWithOffset(SkIRect* iRect,
                                                int outset,
                                                SkPoint* offset,
                                                const SkIRect& clamp) {
    skia_rs_gpu_clamped_outset_with_offset(iRect, outset, offset, clamp);
}

std::tuple<bool, size_t> TiledTextureUtils::DrawAsTiledImageRect(
        SkCanvas* canvas,
        const SkImage* image,
        const SkRect& srcRect,
        const SkRect& dstRect,
        SkCanvas::QuadAAFlags aaFlags,
        const SkSamplingOptions& origSampling,
        const SkPaint* paint,
        SkCanvas::SrcRectConstraint constraint,
        bool sharpenMM,
        size_t cacheSize,
        size_t maxTextureSize,
        bool renderLazyPictureTilesOnGPU) {
    if (canvas->isClipEmpty()) {
        return {true, 0};
    }

    if (!image->isTextureBacked()) {
        SkRect src;
        SkRect dst;
        SkMatrix srcToDst;
        ImageDrawMode mode = OptimizeSampleArea(SkISize::Make(image->width(), image->height()),
                                                srcRect,
                                                dstRect,
                                                /*dstClip=*/nullptr,
                                                &src,
                                                &dst,
                                                &srcToDst);
        if (mode == ImageDrawMode::kSkip) {
            return {true, 0};
        }

        SkASSERT(mode != ImageDrawMode::kDecal);

        if (src.contains(image->bounds())) {
            constraint = SkCanvas::kFast_SrcRectConstraint;
        }

        SkDevice* device = SkCanvasPriv::TopDevice(canvas);
        const SkMatrix& localToDevice = device->localToDevice();

        SkSamplingOptions sampling = origSampling;
        if (sampling.mipmap != SkMipmapMode::kNone &&
            CanDisableMipmap(localToDevice, srcToDst, sharpenMM)) {
            sampling = SkSamplingOptions(sampling.filter);
        }

        SkIRect clipRect = device->devClipBounds();

        int tileFilterPad = skia_rs_gpu_compute_tile_filter_pad(
                sampling.useCubic,
                sampling.filter == SkFilterMode::kLinear,
                sampling.isAniso());

        int maxTileSize = static_cast<int>(maxTextureSize) - 2 * tileFilterPad;
        int tileSize = 0;
        SkIRect clippedSubset;
        if (ShouldTileImage(clipRect,
                            image->dimensions(),
                            localToDevice,
                            srcToDst,
                            &src,
                            maxTileSize,
                            cacheSize,
                            &tileSize,
                            &clippedSubset)) {
            if (renderLazyPictureTilesOnGPU &&
                as_IB(image)->type() == SkImage_Base::Type::kLazyPicture) {
                auto imageProc = [&](SkIRect iTileR) {
                    return image->makeSubset(nullptr, iTileR, {});
                };
                size_t tiles = static_cast<size_t>(draw_tiled_image_from_rust_plan(
                        canvas,
                        imageProc,
                        image->dimensions(),
                        tileSize,
                        srcToDst,
                        src,
                        clippedSubset,
                        paint,
                        aaFlags,
                        constraint,
                        sampling));
                return {true, tiles};
            }

            if (SkBitmap bm; as_IB(image)->getROPixels(nullptr, &bm)) {
                auto imageProc = [&](SkIRect iTileR) -> sk_sp<SkImage> {
                    if (SkBitmap subsetBmp; bm.extractSubset(&subsetBmp, iTileR)) {
                        return SkImage_Raster::MakeFromBitmap(subsetBmp, SkCopyPixelsMode::kNever);
                    }
                    return nullptr;
                };
                size_t tiles = static_cast<size_t>(draw_tiled_image_from_rust_plan(
                        canvas,
                        imageProc,
                        bm.dimensions(),
                        tileSize,
                        srcToDst,
                        src,
                        clippedSubset,
                        paint,
                        aaFlags,
                        constraint,
                        sampling));
                return {true, tiles};
            }
        }
    }

    return {false, 0};
}

}  // namespace skgpu
