/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.19 C++/Rust FFI bridge (Caps, TextureFormat, TextureFormatXferFn):
// Replaces 3 C++ files under `src/gpu/graphite/`:
//   Caps.cpp
//   TextureFormat.cpp
//   TextureFormatXferFn.cpp

#include "include/core/SkCapabilities.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkSwizzlePriv.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextOptionsPriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureFormatXferFn.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/sksl/SkSLUtil.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kRGBA8) == 19);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kD32F_S8) == 51);
static_assert(skgpu::graphite::kTextureFormatCount == 52);

static_assert(static_cast<uint8_t>(skgpu::graphite::FormatXferOp::kIdentity) == 0x0);
static_assert(static_cast<uint8_t>(skgpu::graphite::FormatXferOp::kSwapRB) == 0x1);
static_assert(static_cast<uint8_t>(skgpu::graphite::FormatXferOp::kDropAlpha) == 0x2);
static_assert(static_cast<uint8_t>(skgpu::graphite::FormatXferOp::kDisabled) == 0x4);

static_assert(static_cast<uint8_t>(skgpu::graphite::Tiling::kOptimal) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Tiling::kLinear) == 1);

static_assert(static_cast<uint8_t>(skgpu::graphite::SampleCount::k1) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::SampleCount::k2) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::SampleCount::k4) == 4);
static_assert(static_cast<uint8_t>(skgpu::graphite::SampleCount::k8) == 8);
static_assert(static_cast<uint8_t>(skgpu::graphite::SampleCount::k16) == 16);

static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kTextureCopy) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kFramebufferFetch) == 4);

static_assert(sizeof(skgpu::graphite::TextureFormat) == 1);

namespace {

struct RsFormatSupport {
    uint8_t usage;
    uint8_t sample_counts;
};

struct RsColorSpaceXformFlags {
    bool unpremul;
    bool linearize;
    bool src_ootf;
    bool gamut_transform;
    bool dst_ootf;
    bool encode;
    bool premul;
};

struct RsXferPlan {
    uint8_t format;
    uint8_t pre_ops;
    uint8_t post_ops;
    bool is_cpu_to_gpu;
    uint8_t rp_mode;
    int32_t rp_src_ct;
    int32_t rp_dst_ct;
    int32_t rp_src_bpp;
    int32_t rp_dst_bpp;
    uint16_t rp_swizzle_key;
    bool rp_luminance;
    RsColorSpaceXformFlags cs_flags;
};

struct RsRowInvokePlan {
    int32_t row_invoke_count;
    int32_t adjusted_width;
    int32_t adjusted_height;
    int32_t src_stride_px;
    int32_t dst_stride_px;
};

static inline skgpu::Swizzle swizzle_from_key(uint16_t key) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    return skgpu::Swizzle(kChars[(key >> 0) & 0xf],
                          kChars[(key >> 4) & 0xf],
                          kChars[(key >> 8) & 0xf],
                          kChars[(key >> 12) & 0xf]);
}

static inline RsColorSpaceXformFlags to_rs_cs_flags(const SkColorSpaceXformSteps::Flags& f) {
    return {
        f.unpremul,
        f.linearize,
        f.src_ootf,
        f.gamut_transform,
        f.dst_ootf,
        f.encode,
        f.premul,
    };
}

static inline SkColorSpaceXformSteps::Flags from_rs_cs_flags(const RsColorSpaceXformFlags& f) {
    SkColorSpaceXformSteps::Flags out{};
    out.unpremul = f.unpremul;
    out.linearize = f.linearize;
    out.src_ootf = f.src_ootf;
    out.gamut_transform = f.gamut_transform;
    out.dst_ootf = f.dst_ootf;
    out.encode = f.encode;
    out.premul = f.premul;
    return out;
}

}  // anonymous namespace

extern "C" {

// TextureFormat FFI
const char* skia_rs_graphite_core_texture_format_name(uint8_t format);
int32_t skia_rs_graphite_core_texture_format_compression_type(uint8_t format);
uint8_t skia_rs_graphite_core_compression_type_to_texture_format(int32_t compression);
int32_t skia_rs_graphite_core_texture_format_bytes_per_block(uint8_t format);
uint32_t skia_rs_graphite_core_texture_format_channel_mask(uint8_t format);
bool skia_rs_graphite_core_texture_format_is_depth_or_stencil(uint8_t format);
bool skia_rs_graphite_core_texture_format_has_depth(uint8_t format);
bool skia_rs_graphite_core_texture_format_has_stencil(uint8_t format);
bool skia_rs_graphite_core_texture_format_is_multiplanar(uint8_t format);
bool skia_rs_graphite_core_texture_format_auto_clamps(uint8_t format);
bool skia_rs_graphite_core_texture_format_is_floating_point(uint8_t format);
uint16_t skia_rs_graphite_core_read_swizzle_for_color_type(int32_t ct, uint8_t format);
bool skia_rs_graphite_core_write_swizzle_for_color_type(int32_t ct,
                                                        uint8_t format,
                                                        uint16_t* out_key);
const uint8_t* skia_rs_graphite_core_preferred_texture_formats(int32_t ct, size_t* out_len);
void skia_rs_graphite_core_texture_format_color_type_info(uint8_t format,
                                                          int32_t* out_ct,
                                                          uint8_t* out_ops);
bool skia_rs_graphite_core_are_color_type_and_format_compatible(int32_t ct, uint8_t format);

// TextureFormatXferFn FFI
bool skia_rs_graphite_core_xfer_plan_cpu_to_gpu(int32_t src_ct,
                                                RsColorSpaceXformFlags cs_flags,
                                                uint8_t dst_format,
                                                uint16_t dst_read_swizzle,
                                                RsXferPlan* out_plan);
bool skia_rs_graphite_core_xfer_plan_gpu_to_cpu(uint8_t src_format,
                                                uint16_t src_read_swizzle,
                                                RsColorSpaceXformFlags cs_flags,
                                                int32_t dst_ct,
                                                RsXferPlan* out_plan);
bool skia_rs_graphite_core_xfer_plan_identity(uint8_t format, RsXferPlan* out_plan);
RsRowInvokePlan skia_rs_graphite_core_xfer_compute_row_invoke_plan(uint8_t format,
                                                                   uint8_t pre_ops,
                                                                   uint8_t post_ops,
                                                                   bool has_rp,
                                                                   bool has_swizzler,
                                                                   bool rp_is_empty,
                                                                   int32_t rp_src_bpp,
                                                                   int32_t rp_dst_bpp,
                                                                   int32_t width,
                                                                   int32_t height,
                                                                   size_t src_row_bytes,
                                                                   size_t dst_row_bytes);
void skia_rs_graphite_core_xfer_run_row(uint8_t format,
                                        uint8_t ops,
                                        const uint8_t* src,
                                        uint8_t* dst,
                                        int32_t width);
bool skia_rs_graphite_core_xfer_is_ignore_src_force_opaque(uint8_t pre_ops, uint8_t post_ops);
bool skia_rs_graphite_core_xfer_is_drop_or_pad_alpha(uint8_t pre_ops, uint8_t post_ops);

// Caps FFI
void skia_rs_graphite_core_caps_fallback_texture_limits(int32_t max_tex_size,
                                                        int32_t* out_size,
                                                        int32_t* out_bytes);
bool skia_rs_graphite_core_caps_is_sample_count_supported(const RsFormatSupport* optimal_table,
                                                          uint8_t format,
                                                          uint8_t sample_count);
uint8_t skia_rs_graphite_core_caps_get_depth_stencil_format(const RsFormatSupport* optimal_table,
                                                            bool avoid_msaa,
                                                            int32_t dss_flags);
bool skia_rs_graphite_core_caps_is_supported(const RsFormatSupport* table_ptr,
                                             uint8_t format,
                                             uint8_t tex_usage,
                                             uint8_t tiling,
                                             uint8_t sample_count,
                                             bool is_protected,
                                             uint8_t test_usage,
                                             bool allow_msaa,
                                             bool allow_external,
                                             bool allow_compressed,
                                             bool allow_protected);
bool skia_rs_graphite_core_caps_select_default_texture(const RsFormatSupport* optimal_table,
                                                       bool protected_support,
                                                       uint8_t usage,
                                                       const uint8_t* formats,
                                                       size_t format_count,
                                                       uint8_t sample_count,
                                                       bool is_protected,
                                                       bool discardable,
                                                       uint8_t* out_format,
                                                       uint8_t* out_usage);
bool skia_rs_graphite_core_caps_select_default_sampled_texture(const RsFormatSupport* optimal_table,
                                                               bool protected_support,
                                                               int32_t color_type,
                                                               bool is_protected,
                                                               bool renderable,
                                                               uint8_t* out_format,
                                                               uint8_t* out_usage);
bool skia_rs_graphite_core_caps_select_default_compressed_texture(
        const RsFormatSupport* optimal_table,
        bool protected_support,
        int32_t compression,
        bool is_protected,
        uint8_t* out_format,
        uint8_t* out_usage);
bool skia_rs_graphite_core_caps_select_default_storage_texture(const RsFormatSupport* optimal_table,
                                                               bool protected_support,
                                                               int32_t color_type,
                                                               uint8_t* out_format,
                                                               uint8_t* out_usage);
uint8_t skia_rs_graphite_core_caps_get_compatible_msaa_sample_count(
        const RsFormatSupport* optimal_table,
        bool avoid_msaa,
        uint8_t max_internal_sc,
        uint8_t format,
        uint8_t info_sc);
uint8_t skia_rs_graphite_core_caps_get_dst_read_strategy(bool fb_fetch_support);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// 1. TextureFormat (`src/gpu/graphite/TextureFormat.cpp`)
// ============================================================================

const char* TextureFormatName(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_name(static_cast<uint8_t>(format));
}

SkTextureCompressionType TextureFormatCompressionType(TextureFormat format) {
    return static_cast<SkTextureCompressionType>(
            skia_rs_graphite_core_texture_format_compression_type(static_cast<uint8_t>(format)));
}

TextureFormat CompressionTypeToTextureFormat(SkTextureCompressionType type) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_core_compression_type_to_texture_format(static_cast<int32_t>(type)));
}

int TextureFormatBytesPerBlock(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_bytes_per_block(static_cast<uint8_t>(format));
}

uint32_t TextureFormatChannelMask(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_channel_mask(static_cast<uint8_t>(format));
}

bool TextureFormatAutoClamps(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_auto_clamps(static_cast<uint8_t>(format));
}

bool TextureFormatIsFloatingPoint(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_floating_point(static_cast<uint8_t>(format));
}

bool TextureFormatIsDepthOrStencil(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_depth_or_stencil(static_cast<uint8_t>(format));
}

bool TextureFormatHasDepth(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_has_depth(static_cast<uint8_t>(format));
}

bool TextureFormatHasStencil(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_has_stencil(static_cast<uint8_t>(format));
}

bool TextureFormatIsMultiplanar(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_multiplanar(static_cast<uint8_t>(format));
}

Swizzle ReadSwizzleForColorType(SkColorType ct, TextureFormat format) {
    uint16_t key = skia_rs_graphite_core_read_swizzle_for_color_type(
            static_cast<int32_t>(ct), static_cast<uint8_t>(format));
    return swizzle_from_key(key);
}

std::optional<skgpu::Swizzle> WriteSwizzleForColorType(SkColorType ct, TextureFormat format) {
    uint16_t key = 0;
    if (!skia_rs_graphite_core_write_swizzle_for_color_type(
                static_cast<int32_t>(ct), static_cast<uint8_t>(format), &key)) {
        return std::nullopt;
    }
    return swizzle_from_key(key);
}

SkSpan<const TextureFormat> PreferredTextureFormats(SkColorType ct) {
    size_t len = 0;
    const uint8_t* ptr =
            skia_rs_graphite_core_preferred_texture_formats(static_cast<int32_t>(ct), &len);
    if (!ptr || len == 0) {
        return {};
    }
    return SkSpan<const TextureFormat>(reinterpret_cast<const TextureFormat*>(ptr), len);
}

std::pair<SkColorType, SkEnumBitMask<FormatXferOp>> TextureFormatColorTypeInfo(
        TextureFormat format) {
    int32_t ct = 0;
    uint8_t ops = 0;
    skia_rs_graphite_core_texture_format_color_type_info(
            static_cast<uint8_t>(format), &ct, &ops);
    return {static_cast<SkColorType>(ct), static_cast<FormatXferOp>(ops)};
}

bool AreColorTypeAndFormatCompatible(SkColorType targetColorType, TextureFormat format) {
    return skia_rs_graphite_core_are_color_type_and_format_compatible(
            static_cast<int32_t>(targetColorType), static_cast<uint8_t>(format));
}

// ============================================================================
// 2. TextureFormatXferFn (`src/gpu/graphite/TextureFormatXferFn.cpp`)
// ============================================================================

template <typename... RPModifiers>
sk_sp<TextureFormatXferFn::RPOps> TextureFormatXferFn::RPOps::Make(
        SkColorType srcColorType,
        SkColorType dstColorType,
        uint8_t* /*xferOps*/,
        RPModifiers... args) {
    // Helper instantiated with (RsXferPlan, SkColorSpaceXformSteps) from our Make* methods below.
    auto build = [&](const RsXferPlan& plan, const SkColorSpaceXformSteps& origCsSteps)
            -> sk_sp<RPOps> {
        if (plan.rp_mode == 0) {
            return nullptr;
        }
        sk_sp<RPOps> ops{new RPOps(plan.rp_src_bpp, plan.rp_dst_bpp)};
        if (plan.rp_mode == 1) {
            ops->fSwizzler = SkOpts::RGBA_to_rgbA;
            return ops;
        }
        if (plan.rp_mode == 2) {
            ops->fSwizzler = SkOpts::RGBA_to_bgrA;
            return ops;
        }

        ops->fRP.appendLoad(srcColorType, &ops->fSrcCtx);

        SkColorSpaceXformSteps csSteps = origCsSteps;
        csSteps.fFlags = from_rs_cs_flags(plan.cs_flags);
        const Swizzle swz = swizzle_from_key(plan.rp_swizzle_key);

        auto applyCs = [&]() {
            if (SkToBool(csSteps)) {
                const SkColorSpaceXformSteps* stable =
                        ops->fArena.make<SkColorSpaceXformSteps>(csSteps);
                stable->apply(&ops->fRP);
            }
        };
        auto applyLum = [&]() {
            if (plan.rp_luminance) {
                ops->fRP.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_alpha);
            }
        };
        auto applySwz = [&]() { swz.apply(&ops->fRP); };

        if (plan.is_cpu_to_gpu) {
            applyCs();
            applyLum();
            applySwz();
        } else {
            applySwz();
            applyCs();
            applyLum();
        }

        ops->fRP.appendStore(dstColorType, &ops->fDstCtx);
        return ops;
    };
    return build(args...);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeCpuToGpu(
        SkColorType srcCT,
        const SkColorSpaceXformSteps& csSteps,
        TextureFormat dstFormat,
        Swizzle dstReadSwizzle) {
    RsXferPlan plan{};
    if (!skia_rs_graphite_core_xfer_plan_cpu_to_gpu(static_cast<int32_t>(srcCT),
                                                    to_rs_cs_flags(csSteps.fFlags),
                                                    static_cast<uint8_t>(dstFormat),
                                                    dstReadSwizzle.asKey(),
                                                    &plan)) {
        return std::nullopt;
    }

    auto rp = RPOps::Make(static_cast<SkColorType>(plan.rp_src_ct),
                          static_cast<SkColorType>(plan.rp_dst_ct),
                          nullptr,
                          plan,
                          csSteps);
    return TextureFormatXferFn(static_cast<TextureFormat>(plan.format),
                               plan.pre_ops,
                               std::move(rp),
                               plan.post_ops);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeGpuToCpu(
        TextureFormat srcFormat,
        Swizzle srcReadSwizzle,
        const SkColorSpaceXformSteps& csSteps,
        SkColorType dstCT) {
    RsXferPlan plan{};
    if (!skia_rs_graphite_core_xfer_plan_gpu_to_cpu(static_cast<uint8_t>(srcFormat),
                                                    srcReadSwizzle.asKey(),
                                                    to_rs_cs_flags(csSteps.fFlags),
                                                    static_cast<int32_t>(dstCT),
                                                    &plan)) {
        return std::nullopt;
    }

    auto rp = RPOps::Make(static_cast<SkColorType>(plan.rp_src_ct),
                          static_cast<SkColorType>(plan.rp_dst_ct),
                          nullptr,
                          plan,
                          csSteps);
    return TextureFormatXferFn(static_cast<TextureFormat>(plan.format),
                               plan.pre_ops,
                               std::move(rp),
                               plan.post_ops);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeIdentity(TextureFormat format) {
    RsXferPlan plan{};
    if (!skia_rs_graphite_core_xfer_plan_identity(static_cast<uint8_t>(format), &plan)) {
        return std::nullopt;
    }
    return TextureFormatXferFn(
            static_cast<TextureFormat>(plan.format), /*preOps=*/0, /*rp=*/nullptr, /*postOps=*/0);
}

int TextureFormatXferFn::getRowInvokeCount(int* width,
                                           int* height,
                                           size_t srcRowBytes,
                                           size_t dstRowBytes) const {
    RsRowInvokePlan plan = skia_rs_graphite_core_xfer_compute_row_invoke_plan(
            static_cast<uint8_t>(fFormat),
            fPreOps,
            fPostOps,
            SkToBool(fRP),
            fRP ? SkToBool(fRP->fSwizzler) : false,
            fRP ? fRP->fRP.empty() : true,
            fRP ? fRP->fSrcBpp : 0,
            fRP ? fRP->fDstBpp : 0,
            *width,
            *height,
            srcRowBytes,
            dstRowBytes);
    if (fRP) {
        fRP->fSrcCtx.stride = plan.src_stride_px;
        fRP->fDstCtx.stride = plan.dst_stride_px;
    }
    *width = plan.adjusted_width;
    *height = plan.adjusted_height;
    return plan.row_invoke_count;
}

void TextureFormatXferFn::run(int width,
                              int height,
                              const void* src,
                              size_t srcRowBytes,
                              void* dst,
                              size_t dstRowBytes) const {
    SkASSERT(width >= 1 && height >= 1);
    if (this->isIdentity()) {
        const size_t trimRowBytes =
                static_cast<size_t>(TextureFormatBytesPerBlock(fFormat)) * width;
        SkRectMemcpy(dst, dstRowBytes, src, srcRowBytes, trimRowBytes, height);
        return;
    }

    const int rowInvokeCount = this->getRowInvokeCount(&width, &height, srcRowBytes, dstRowBytes);

    SkAutoMalloc tempRowStorage;
    using XferRowFn = std::function<void(const char*, char*, int)>;
    skia_private::STArray<2, XferRowFn> rowFns;

    if (fPreOps) {
        if (fRP) {
            tempRowStorage.reset(static_cast<size_t>(fRP->fSrcBpp) * width);
        }
        const uint8_t fmt = static_cast<uint8_t>(fFormat);
        const uint8_t ops = fPreOps;
        rowFns.push_back([fmt, ops](const char* s, char* d, int w) {
            skia_rs_graphite_core_xfer_run_row(
                    fmt, ops, reinterpret_cast<const uint8_t*>(s), reinterpret_cast<uint8_t*>(d), w);
        });
    }

    if (fRP) {
        if (fRP->fSwizzler) {
            SkASSERT(fRP->fRP.empty());
            rowFns.push_back([&](const char* s, char* d, int w) {
                fRP->fSwizzler(reinterpret_cast<uint32_t*>(d),
                               reinterpret_cast<const uint32_t*>(s),
                               w);
            });
        } else {
            SkASSERT(!fRP->fRP.empty());
            rowFns.push_back([&](const char* s, char* d, int w) {
                fRP->fSrcCtx.pixels = const_cast<char*>(s);
                fRP->fDstCtx.pixels = d;
                fRP->fRP.run(0, 0, w, height);
            });
        }
    }

    if (fPostOps) {
        if (fRP) {
            tempRowStorage.reset(static_cast<size_t>(fRP->fDstBpp) * width);
        }
        const uint8_t fmt = static_cast<uint8_t>(fFormat);
        const uint8_t ops = fPostOps;
        rowFns.push_back([fmt, ops](const char* s, char* d, int w) {
            skia_rs_graphite_core_xfer_run_row(
                    fmt, ops, reinterpret_cast<const uint8_t*>(s), reinterpret_cast<uint8_t*>(d), w);
        });
    }

    SkASSERT(!rowFns.empty());

    for (int y = 0; y < rowInvokeCount; ++y) {
        const char* input = SK_UNSAFE_TODO(static_cast<const char*>(src) + y * srcRowBytes);
        for (int i = 0; i < rowFns.size(); ++i) {
            char* target = i == rowFns.size() - 1
                                   ? SK_UNSAFE_TODO(static_cast<char*>(dst) + y * dstRowBytes)
                                   : static_cast<char*>(tempRowStorage.get());
            rowFns[i](input, target, width);
            input = target;
        }
    }
}

#if defined(GPU_TEST_UTILS)
bool TextureFormatXferFn::isIgnoreSrcForceOpaque() const {
    return skia_rs_graphite_core_xfer_is_ignore_src_force_opaque(fPreOps, fPostOps);
}

bool TextureFormatXferFn::isDropOrPadAlpha() const {
    return skia_rs_graphite_core_xfer_is_drop_or_pad_alpha(fPreOps, fPostOps);
}
#endif

// ============================================================================
// 3. Caps (`src/gpu/graphite/Caps.cpp`)
// ============================================================================

namespace {

static void copy_optimal_table(
        const std::array<std::pair<SkEnumBitMask<TextureUsage>, SkEnumBitMask<SampleCount>>,
                         kTextureFormatCount>& src,
        RsFormatSupport out[kTextureFormatCount]) {
    for (int i = 0; i < kTextureFormatCount; ++i) {
        out[i].usage = static_cast<uint8_t>(src[i].first.value());
        out[i].sample_counts = static_cast<uint8_t>(src[i].second.value());
    }
}

static void copy_full_table(
        const std::array<
                std::array<std::pair<SkEnumBitMask<TextureUsage>, SkEnumBitMask<SampleCount>>,
                           kTextureFormatCount>,
                2>& src,
        RsFormatSupport out[2][kTextureFormatCount]) {
    copy_optimal_table(src[0], out[0]);
    copy_optimal_table(src[1], out[1]);
}

}  // anonymous namespace

Caps::Caps()
        : fShaderCaps(std::make_unique<SkSL::ShaderCaps>())
        , fCapabilities(new SkCapabilities()) {
    this->setDefaultShaderCaps();
}

Caps::~Caps() {}

void Caps::setDefaultShaderCaps() {
    fShaderCaps->fFlatInterpolationSupport = true;
    fShaderCaps->fShaderDerivativeSupport = true;
    fShaderCaps->fExplicitTextureLodSupport = true;
    fShaderCaps->fSampleMaskSupport = true;
    fShaderCaps->fInfinitySupport = true;
    fShaderCaps->fIntegerSupport = true;
    fShaderCaps->fNonsquareMatrixSupport = true;
    fShaderCaps->fInverseHyperbolicSupport = true;
    fShaderCaps->fFloatIs32Bits = true;
}

void Caps::finishInitialization(const ContextOptions& options) {
    fCapabilities->initSkCaps(fShaderCaps.get());

    fMaxInternalSampleCount = options.fInternalMultisampleCount;

    if (options.fShaderErrorHandler) {
        fShaderErrorHandler = options.fShaderErrorHandler;
    } else {
        fShaderErrorHandler = DefaultShaderErrorHandler();
    }

#if defined(GPU_TEST_UTILS)
    if (options.fOptionsPriv) {
        fMaxTextureSize = std::min(fMaxTextureSize, options.fOptionsPriv->fMaxTextureSizeOverride);
        fRequestedPathRendererStrategy = options.fOptionsPriv->fPathRendererStrategy;
        fDrawListLayer = options.fOptionsPriv->fDrawListLayer;
    }
#endif
    fGlyphCacheTextureMaximumBytes = options.fGlyphCacheTextureMaximumBytes;
    fMinMSAAPathSize = options.fMinimumPathSizeForMSAA;
    fMinDistanceFieldFontSize = options.fMinDistanceFieldFontSize;
    fGlyphsAsPathsFontSize = options.fGlyphsAsPathsFontSize;
    fMaxPathAtlasTextureSize = options.fMaxPathAtlasTextureSize;
    fAllowMultipleAtlasTextures = options.fAllowMultipleAtlasTextures;
    fSupportBilerpFromGlyphAtlas = options.fSupportBilerpFromGlyphAtlas;
    fRequireOrderedRecordings = options.fRequireOrderedRecordings;
    fSetBackendLabels = options.fSetBackendLabels;
    fAvoidDepthMode = options.fAvoidDepthMode;

    fDrawListLayer |= options.fUseDrawListLayer;

    int32_t maxFallbackSize = 0;
    int32_t maxFallbackBytes = 0;
    skia_rs_graphite_core_caps_fallback_texture_limits(
            fMaxTextureSize, &maxFallbackSize, &maxFallbackBytes);
    fResourceBindingReqs.fMaxFallbackTextureSize = maxFallbackSize;
    fResourceBindingReqs.fMaxFallbackTextureBytes = maxFallbackBytes;
}

sk_sp<SkCapabilities> Caps::capabilities() const { return fCapabilities; }

bool Caps::isSampleCountSupported(TextureFormat format, SampleCount sampleCount) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);
    return skia_rs_graphite_core_caps_is_sample_count_supported(
            opt, static_cast<uint8_t>(format), static_cast<uint8_t>(sampleCount));
}

TextureFormat Caps::getDepthStencilFormat(SkEnumBitMask<DepthStencilFlags> dssFlags) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);
    return static_cast<TextureFormat>(skia_rs_graphite_core_caps_get_depth_stencil_format(
            opt, this->avoidMSAA(), static_cast<int32_t>(dssFlags.value())));
}

bool Caps::isSupported(const TextureInfo& info,
                       SkEnumBitMask<TextureUsage> test,
                       bool allowMSAA,
                       bool allowExternal,
                       bool allowCompressed,
                       bool allowProtected) const {
    const TextureFormat format = TextureInfoPriv::ViewFormat(info);
    if (format == TextureFormat::kUnsupported) {
        return false;
    }
    SkASSERT(info.isValid());

    auto [textureUsage, tiling] = this->getTextureUsage(info);
    RsFormatSupport table[2][kTextureFormatCount];
    copy_full_table(fFormatSupport, table);
    return skia_rs_graphite_core_caps_is_supported(
            &table[0][0],
            static_cast<uint8_t>(format),
            static_cast<uint8_t>(textureUsage.value()),
            static_cast<uint8_t>(tiling),
            static_cast<uint8_t>(info.sampleCount()),
            info.isProtected() == Protected::kYes,
            static_cast<uint8_t>(test.value()),
            allowMSAA,
            allowExternal,
            allowCompressed,
            allowProtected);
}

bool Caps::isTexturable(const TextureInfo& info, bool allowMSAA) const {
    return this->isSupported(info, TextureUsage::kSample, allowMSAA, true, true, true);
}

bool Caps::isReadable(const TextureInfo& info, bool allowMSAA) const {
    return this->isSupported(info, TextureUsage::kRead, allowMSAA, true, true, true);
}

bool Caps::isRenderable(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kRender, true, true, false, true);
}

bool Caps::isCopyableSrc(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kCopySrc, false, false, false, false);
}

bool Caps::isCopyableDst(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kCopyDst, false, false, true, true);
}

bool Caps::isStorage(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kStorage, false, false, false, false);
}

bool Caps::isRenderableWithMSRTSS(const TextureInfo& info) const {
    return this->isSupported(
            info, TextureUsage::kMSRTSS | TextureUsage::kRender, true, true, false, true);
}

TextureInfo Caps::getDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                        SkSpan<const TextureFormat> formats,
                                        SampleCount sampleCount,
                                        Mipmapped mipmapped,
                                        Protected isProtected,
                                        Discardable discardable) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);

    uint8_t selectedFmt = 0;
    uint8_t selectedUsage = 0;
    if (!skia_rs_graphite_core_caps_select_default_texture(
                opt,
                this->protectedSupport(),
                static_cast<uint8_t>(usage.value()),
                reinterpret_cast<const uint8_t*>(formats.data()),
                formats.size(),
                static_cast<uint8_t>(sampleCount),
                isProtected == Protected::kYes,
                discardable == Discardable::kYes,
                &selectedFmt,
                &selectedUsage)) {
        return {};
    }

    return this->onGetDefaultTextureInfo(static_cast<TextureUsage>(selectedUsage),
                                         static_cast<TextureFormat>(selectedFmt),
                                         sampleCount,
                                         mipmapped,
                                         isProtected,
                                         discardable);
}

TextureInfo Caps::getDefaultAttachmentTextureInfo(AttachmentDesc desc,
                                                  Protected isProtected,
                                                  Discardable discardable) const {
    return this->getDefaultTextureInfo(TextureUsage::kRender,
                                       SkSpan(&desc.fFormat, 1),
                                       desc.fSampleCount,
                                       Mipmapped::kNo,
                                       isProtected,
                                       discardable);
}

static constexpr SkEnumBitMask<TextureUsage> kDefaultSampledUsage =
        TextureUsage::kSample | TextureUsage::kCopySrc | TextureUsage::kCopyDst;

TextureInfo Caps::getDefaultSampledTextureInfo(SkColorType colorType,
                                               Mipmapped mipmapped,
                                               Protected isProtected,
                                               Renderable renderable) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);

    uint8_t selectedFmt = 0;
    uint8_t selectedUsage = 0;
    if (!skia_rs_graphite_core_caps_select_default_sampled_texture(
                opt,
                this->protectedSupport(),
                static_cast<int32_t>(colorType),
                isProtected == Protected::kYes,
                renderable == Renderable::kYes,
                &selectedFmt,
                &selectedUsage)) {
        return {};
    }

    return this->onGetDefaultTextureInfo(static_cast<TextureUsage>(selectedUsage),
                                         static_cast<TextureFormat>(selectedFmt),
                                         SampleCount::k1,
                                         mipmapped,
                                         isProtected,
                                         Discardable::kNo);
}

TextureInfo Caps::getDefaultReadableTextureInfo(TextureFormat format, Protected isProtected) const {
    return this->getDefaultTextureInfo(TextureUsage::kRead | TextureUsage::kCopySrc |
                                               TextureUsage::kCopyDst,
                                       SkSpan(&format, 1),
                                       SampleCount::k1,
                                       Mipmapped::kNo,
                                       isProtected,
                                       Discardable::kNo);
}

TextureInfo Caps::getTextureInfoForSampledCopy(const TextureInfo& info, Mipmapped mipmapped) const {
    const TextureFormat format = TextureInfoPriv::ViewFormat(info);
    return this->getDefaultTextureInfo(kDefaultSampledUsage,
                                       SkSpan(&format, 1),
                                       SampleCount::k1,
                                       mipmapped,
                                       info.isProtected(),
                                       Discardable::kNo);
}

TextureInfo Caps::getTextureInfoForReadableCopy(const TextureInfo& info) const {
    return this->getDefaultReadableTextureInfo(TextureInfoPriv::ViewFormat(info),
                                               info.isProtected());
}

TextureInfo Caps::getDefaultCompressedTextureInfo(SkTextureCompressionType compressionType,
                                                  Mipmapped mipmapped,
                                                  Protected isProtected) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);

    uint8_t selectedFmt = 0;
    uint8_t selectedUsage = 0;
    if (!skia_rs_graphite_core_caps_select_default_compressed_texture(
                opt,
                this->protectedSupport(),
                static_cast<int32_t>(compressionType),
                isProtected == Protected::kYes,
                &selectedFmt,
                &selectedUsage)) {
        return {};
    }

    return this->onGetDefaultTextureInfo(static_cast<TextureUsage>(selectedUsage),
                                         static_cast<TextureFormat>(selectedFmt),
                                         SampleCount::k1,
                                         mipmapped,
                                         isProtected,
                                         Discardable::kNo);
}

TextureInfo Caps::getDefaultStorageTextureInfo(SkColorType colorType) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);

    uint8_t selectedFmt = 0;
    uint8_t selectedUsage = 0;
    if (!skia_rs_graphite_core_caps_select_default_storage_texture(
                opt,
                this->protectedSupport(),
                static_cast<int32_t>(colorType),
                &selectedFmt,
                &selectedUsage)) {
        return {};
    }

    return this->onGetDefaultTextureInfo(static_cast<TextureUsage>(selectedUsage),
                                         static_cast<TextureFormat>(selectedFmt),
                                         SampleCount::k1,
                                         Mipmapped::kNo,
                                         Protected::kNo,
                                         Discardable::kNo);
}

TextureInfo Caps::getDefaultReadableStorageTextureInfo(TextureFormat format,
                                                       Protected isProtected) const {
    return this->getDefaultTextureInfo(TextureUsage::kStorage | TextureUsage::kRead |
                                               TextureUsage::kCopySrc | TextureUsage::kCopyDst,
                                       SkSpan(&format, 1),
                                       SampleCount::k1,
                                       Mipmapped::kNo,
                                       isProtected,
                                       Discardable::kNo);
}

SampleCount Caps::getCompatibleMSAASampleCount(const TextureInfo& info) const {
    RsFormatSupport opt[kTextureFormatCount];
    copy_optimal_table(fFormatSupport[static_cast<int>(Tiling::kOptimal)], opt);
    return static_cast<SampleCount>(
            skia_rs_graphite_core_caps_get_compatible_msaa_sample_count(
                    opt,
                    this->avoidMSAA(),
                    static_cast<uint8_t>(fMaxInternalSampleCount),
                    static_cast<uint8_t>(TextureInfoPriv::ViewFormat(info)),
                    static_cast<uint8_t>(info.sampleCount())));
}

DstReadStrategy Caps::getDstReadStrategy() const {
    return static_cast<DstReadStrategy>(
            skia_rs_graphite_core_caps_get_dst_read_strategy(this->shaderCaps()->fFBFetchSupport));
}

sktext::gpu::SubRunControl Caps::getSubRunControl(bool useSDFTForSmallText) const {
#if !defined(SK_DISABLE_SDF_TEXT)
    return sktext::gpu::SubRunControl{this->shaderCaps()->supportsDistanceFieldText(),
                                      useSDFTForSmallText,
                                      true, /*ableToUsePerspectiveSDFT*/
                                      this->minDistanceFieldFontSize(),
                                      this->glyphsAsPathsFontSize(),
                                      true, /*forcePathAA*/
                                      this->supportBilerpFromGlyphAtlas()};
#else
    return sktext::gpu::SubRunControl{/*forcePathAA=*/true, this->supportBilerpFromGlyphAtlas()};
#endif
}

}  // namespace skgpu::graphite

namespace skgpu {

void TextureUploadWriter::convert(size_t offset,
                                  int width,
                                  int height,
                                  const void* src,
                                  size_t srcRowBytes,
                                  const graphite::TextureFormatXferFn& dst,
                                  size_t dstRowBytes) {
    this->validate(offset + dstRowBytes * height);
    void* dstPtr = SkTAddOffset<void>(fPtr, offset);
    dst.run(width, height, src, srcRowBytes, dstPtr, dstRowBytes);
}

}  // namespace skgpu
