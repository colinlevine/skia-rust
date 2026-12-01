/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/gradients/GrGradientBitmapCache.cpp
 *   - src/gpu/ganesh/gradients/GrGradientShader.cpp
 *
 * Delegates all gradient bitmap cache LRU & key serialization, gradient stop
 * preprocessing, interval reduction, colorizer selection, interpolated-to-dst
 * planning, and SkSL shader generation to safe Rust (`skia-rs-ganesh-effects`).
 */

#include "src/gpu/ganesh/gradients/GrGradientBitmapCache.h"
#include "src/gpu/ganesh/gradients/GrGradientShader.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMacros.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkVx.h"
#include "src/gpu/GradientBitmap.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrFPArgs.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrMatrixEffect.h"
#include "src/gpu/ganesh/effects/GrSkSLFP.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/gradients/SkGradientBaseShader.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <tuple>
#include <unordered_map>
#include <utility>
#include <vector>

struct SkV4;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiGradientBitmapCache;

struct FfiColorizerPlan {
    int32_t kind;
    float single_start[4];
    float single_end[4];
    float dual_scale[2][4];
    float dual_bias[2][4];
    float dual_threshold;
    size_t interval_count;
    float thresholds1_7[4];
    float thresholds9_13[4];
    size_t buffered_start_idx;
    size_t buffered_count;
    int32_t buffered_loop_count;
};

struct FfiInterpToDstPlan {
    bool need_exotic_cs_fp;
    bool do_unpremul;
    int32_t intermediate_alpha_type;
    int32_t dst_alpha_type;
};

static void append_to_sk_string(void* ctx, const char* data, size_t len) {
    auto* s = static_cast<SkString*>(ctx);
    s->append(data, len);
}

static void append_to_byte_vec(void* ctx, const char* data, size_t len) {
    auto* v = static_cast<std::vector<uint8_t>*>(ctx);
    const auto* bytes = reinterpret_cast<const uint8_t*>(data);
    v->insert(v->end(), bytes, bytes + len);
}

extern "C" {
FfiGradientBitmapCache* skia_rs_ganesh_effects_grad_cache_new(int32_t max_entries,
                                                              int32_t resolution);
void skia_rs_ganesh_effects_grad_cache_free(FfiGradientBitmapCache* cache);
size_t skia_rs_ganesh_effects_grad_cache_len(const FfiGradientBitmapCache* cache);
bool skia_rs_ganesh_effects_grad_cache_find(FfiGradientBitmapCache* cache,
                                            const uint8_t* key,
                                            size_t key_len,
                                            uint64_t* out_token);
bool skia_rs_ganesh_effects_grad_cache_add(FfiGradientBitmapCache* cache,
                                           const uint8_t* key,
                                           size_t key_len,
                                           uint64_t token,
                                           uint64_t* out_evicted_token);
void skia_rs_ganesh_effects_grad_cache_build_key(const float* colors_flat,
                                                 const float* positions,
                                                 size_t count,
                                                 int32_t alpha_type,
                                                 int32_t color_type,
                                                 int32_t in_premul,
                                                 int32_t interp_cs,
                                                 int32_t hue_method,
                                                 bool has_dst_cs,
                                                 uint32_t dst_xyz_hash,
                                                 uint32_t dst_tf_hash,
                                                 FfiStrCallback out_cb,
                                                 void* out_ctx);
void skia_rs_ganesh_effects_grad_select_colorizer(const float* colors_flat,
                                                  const float* positions,
                                                  size_t count,
                                                  bool float_is_32_bits,
                                                  bool nonconstant_array_index_support,
                                                  int32_t max_texture_size,
                                                  float* out_scales_flat,
                                                  float* out_biases_flat,
                                                  float* out_thresholds,
                                                  FfiColorizerPlan* out_plan);
bool skia_rs_ganesh_effects_grad_all_opaque(const float* colors_flat, size_t count);
void skia_rs_ganesh_effects_grad_interp_to_dst_plan(int32_t interp_color_space,
                                                    bool in_premul,
                                                    bool all_opaque,
                                                    FfiInterpToDstPlan* out);
void skia_rs_ganesh_effects_grad_emit_unrolled_sksl(size_t interval_count,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);
void skia_rs_ganesh_effects_grad_emit_looping_sksl(size_t interval_count,
                                                   FfiStrCallback out_cb,
                                                   void* out_ctx);
void skia_rs_ganesh_effects_grad_emit_buffered_sksl(int32_t loop_count,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);
void skia_rs_ganesh_effects_grad_static_sksl(int32_t which,
                                             FfiStrCallback out_cb,
                                             void* out_ctx);
}  // extern "C"

static SkString get_static_grad_sksl(int32_t which) {
    SkString s;
    skia_rs_ganesh_effects_grad_static_sksl(which, append_to_sk_string, &s);
    return s;
}

}  // namespace

// ============================================================================
// 1. GrGradientBitmapCache
// ============================================================================

struct GrGradientBitmapCache::Entry {
    FfiGradientBitmapCache* fRustCache = nullptr;
    uint64_t fNextToken = 1;
    std::unordered_map<uint64_t, SkBitmap> fBitmaps;

    Entry(int maxEntries, int res)
            : fRustCache(skia_rs_ganesh_effects_grad_cache_new(maxEntries, res)) {}
    ~Entry() {
        skia_rs_ganesh_effects_grad_cache_free(fRustCache);
        fRustCache = nullptr;
    }
};

GrGradientBitmapCache::GrGradientBitmapCache(int max, int res)
        : fMaxEntries(max), fResolution(res) {
    fEntryCount = 0;
    fHead = new Entry(max, res);
    fTail = nullptr;
    this->validate();
}

GrGradientBitmapCache::~GrGradientBitmapCache() {
    this->validate();
    delete fHead;
    fHead = nullptr;
    fTail = nullptr;
}

bool GrGradientBitmapCache::find(const void* buffer, size_t size, SkBitmap* bm) const {
    AutoValidate av(this);
    if (!fHead) {
        return false;
    }
    uint64_t token = 0;
    if (skia_rs_ganesh_effects_grad_cache_find(
                fHead->fRustCache, static_cast<const uint8_t*>(buffer), size, &token)) {
        auto it = fHead->fBitmaps.find(token);
        if (it != fHead->fBitmaps.end()) {
            if (bm) {
                *bm = it->second;
            }
            return true;
        }
    }
    return false;
}

void GrGradientBitmapCache::add(const void* buffer, size_t len, const SkBitmap& bm) {
    AutoValidate av(this);
    if (!fHead) {
        return;
    }
    uint64_t token = fHead->fNextToken++;
    uint64_t evicted = 0;
    if (skia_rs_ganesh_effects_grad_cache_add(
                fHead->fRustCache, static_cast<const uint8_t*>(buffer), len, token, &evicted)) {
        fHead->fBitmaps.erase(evicted);
        fEntryCount -= 1;
    }
    if (fMaxEntries > 0) {
        fHead->fBitmaps.emplace(token, bm);
        fEntryCount += 1;
    }
}

void GrGradientBitmapCache::fillGradient(const SkPMColor4f* colors,
                                         const SkScalar* positions,
                                         int count,
                                         bool colorsAreOpaque,
                                         const SkGradient::Interpolation& interpolation,
                                         const SkColorSpace* intermediateColorSpace,
                                         const SkColorSpace* dstColorSpace,
                                         SkBitmap* bitmap) {
    SkArenaAlloc alloc(/*firstHeapAllocation=*/0);
    SkRasterPipeline p(&alloc);
    SkRasterPipelineContexts::MemoryCtx ctx = {bitmap->getPixels(), 0};

    p.append(SkRasterPipelineOp::seed_shader);
    p.appendMatrix(&alloc, SkMatrix::Scale(1.0f / bitmap->width(), 1.0f));
    SkGradientBaseShader::AppendGradientFillStages(&p, &alloc, colors, positions, count);
    SkGradientBaseShader::AppendInterpolatedToDstStages(
            &p, &alloc, colorsAreOpaque, interpolation, intermediateColorSpace, dstColorSpace);
    p.appendStore(bitmap->colorType(), &ctx);
    p.run(0, 0, bitmap->width(), 1);
}

void GrGradientBitmapCache::getGradient(const SkPMColor4f* colors,
                                        const SkScalar* positions,
                                        int count,
                                        bool colorsAreOpaque,
                                        const SkGradient::Interpolation& interpolation,
                                        const SkColorSpace* intermediateColorSpace,
                                        const SkColorSpace* dstColorSpace,
                                        SkColorType colorType,
                                        SkAlphaType alphaType,
                                        SkBitmap* bitmap) {
    SkASSERT(count > 2);
    std::vector<uint8_t> keyBytes;
    skia_rs_ganesh_effects_grad_cache_build_key(
            reinterpret_cast<const float*>(colors),
            positions,
            static_cast<size_t>(count),
            static_cast<int32_t>(alphaType),
            static_cast<int32_t>(colorType),
            static_cast<int32_t>(interpolation.fInPremul),
            static_cast<int32_t>(interpolation.fColorSpace),
            static_cast<int32_t>(interpolation.fHueMethod),
            dstColorSpace != nullptr,
            dstColorSpace ? dstColorSpace->toXYZD50Hash() : 0,
            dstColorSpace ? dstColorSpace->transferFnHash() : 0,
            append_to_byte_vec,
            &keyBytes);

    SkAutoMutexExclusive ama(fMutex);
    if (!this->find(keyBytes.data(), keyBytes.size(), bitmap)) {
        SkImageInfo info = SkImageInfo::Make(fResolution, 1, colorType, alphaType);
        bitmap->allocPixels(info);
        this->fillGradient(colors,
                           positions,
                           count,
                           colorsAreOpaque,
                           interpolation,
                           intermediateColorSpace,
                           dstColorSpace,
                           bitmap);
        bitmap->setImmutable();
        this->add(keyBytes.data(), keyBytes.size(), *bitmap);
    }
}

#ifdef SK_DEBUG
void GrGradientBitmapCache::validate() const {
    SkASSERT(fEntryCount >= 0 && fEntryCount <= fMaxEntries);
    if (fHead) {
        SkASSERT(skia_rs_ganesh_effects_grad_cache_len(fHead->fRustCache) ==
                 static_cast<size_t>(fEntryCount));
    }
}
#endif

// ============================================================================
// 2. GrGradientShader
// ============================================================================

static constexpr int kMaxNumCachedGradientBitmaps = 32;
static constexpr int kGradientTextureSize = 256;
static constexpr int kMaxUnrolledIntervalCount = 8;
static constexpr int kMaxLoopingIntervalCount = 64;
static constexpr int kMaxBufferedLoopCount = 24;

static std::unique_ptr<GrFragmentProcessor> make_textured_colorizer(
        const SkPMColor4f* colors,
        const SkScalar* positions,
        int count,
        bool colorsAreOpaque,
        const SkGradient::Interpolation& interpolation,
        const SkColorSpace* intermediateColorSpace,
        const SkColorSpace* dstColorSpace,
        const GrFPArgs& args) {
    static GrGradientBitmapCache gCache(kMaxNumCachedGradientBitmaps, kGradientTextureSize);

    SkColorType colorType = kRGBA_8888_SkColorType;
    if (GrColorTypeIsWiderThan(args.fDstColorInfo->colorType(), 8)) {
        auto f16Format = args.fSurfaceDrawContext->caps()->getDefaultBackendFormat(
                GrColorType::kRGBA_F16, GrRenderable::kNo);
        if (f16Format.isValid()) {
            colorType = kRGBA_F16_SkColorType;
        }
    }
    SkAlphaType alphaType = static_cast<bool>(interpolation.fInPremul) ? kPremul_SkAlphaType
                                                                       : kUnpremul_SkAlphaType;

    SkBitmap bitmap;
    gCache.getGradient(colors,
                       positions,
                       count,
                       colorsAreOpaque,
                       interpolation,
                       intermediateColorSpace,
                       dstColorSpace,
                       colorType,
                       alphaType,
                       &bitmap);
    SkASSERT(1 == bitmap.height() && SkIsPow2(bitmap.width()));
    SkASSERT(bitmap.isImmutable());

    auto view =
            std::get<0>(GrMakeCachedBitmapProxyView(args.fSurfaceDrawContext->recordingContext(),
                                                    GrMippedBitmap(bitmap),
                                                    /*label=*/"MakeTexturedColorizer",
                                                    skgpu::Mipmapped::kNo));
    if (!view) {
        SkDebugf("Gradient won't draw. Could not create texture.");
        return nullptr;
    }

    auto m = SkMatrix::Scale(view.width(), 1.f);
    return GrTextureEffect::Make(std::move(view), alphaType, m, GrSamplerState::Filter::kLinear);
}

static std::unique_ptr<GrFragmentProcessor> make_single_interval_colorizer(
        const SkPMColor4f& start, const SkPMColor4f& end) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, get_static_grad_sksl(0).c_str());
    return GrSkSLFP::Make(effect, "SingleIntervalColorizer", /*inputFP=*/nullptr,
                          GrSkSLFP::OptFlags::kNone,
                          "start", start,
                          "end", end);
}

static std::unique_ptr<GrFragmentProcessor> make_dual_interval_colorizer(
        const float scaleArr[2][4], const float biasArr[2][4], float threshold) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, get_static_grad_sksl(1).c_str());
    using Vec4 = skvx::Vec<4, float>;
    const Vec4 scale[2] = {Vec4::Load(scaleArr[0]), Vec4::Load(scaleArr[1])};
    const Vec4 bias[2] = {Vec4::Load(biasArr[0]), Vec4::Load(biasArr[1])};
    return GrSkSLFP::Make(effect, "DualIntervalColorizer", /*inputFP=*/nullptr,
                          GrSkSLFP::OptFlags::kNone,
                          "scale", SkSpan(scale),
                          "bias", SkSpan(bias),
                          "threshold", threshold);
}

static std::unique_ptr<GrFragmentProcessor> make_unrolled_colorizer(int intervalCount,
                                                                    const SkPMColor4f* scale,
                                                                    const SkPMColor4f* bias,
                                                                    SkRect thresholds1_7,
                                                                    SkRect thresholds9_13) {
    SkASSERT(intervalCount >= 1 && intervalCount <= kMaxUnrolledIntervalCount);
    static std::array<SkOnce, kMaxUnrolledIntervalCount> once;
    static std::array<const SkRuntimeEffect*, kMaxUnrolledIntervalCount> effects;

    once[intervalCount - 1]([intervalCount] {
        SkString sksl;
        skia_rs_ganesh_effects_grad_emit_unrolled_sksl(
                static_cast<size_t>(intervalCount), append_to_sk_string, &sksl);
        auto result = SkRuntimeEffect::MakeForShader(std::move(sksl));
        SkASSERTF(result.effect, "%s", result.errorText.c_str());
        effects[intervalCount - 1] = result.effect.release();
    });

    return GrSkSLFP::Make(effects[intervalCount - 1], "UnrolledBinaryColorizer",
                          /*inputFP=*/nullptr, GrSkSLFP::OptFlags::kNone,
                          "thresholds1_7", thresholds1_7,
                          "thresholds9_13", thresholds9_13,
                          "scale", SkSpan(scale, intervalCount),
                          "bias", SkSpan(bias, intervalCount));
}

static std::unique_ptr<GrFragmentProcessor> make_looping_colorizer(int intervalCount,
                                                                   const SkPMColor4f* scale,
                                                                   const SkPMColor4f* bias,
                                                                   const SkScalar* thresholds) {
    SkASSERT(intervalCount >= 1 && intervalCount <= kMaxLoopingIntervalCount);
    SkASSERT((intervalCount & 3) == 0);
    int intervalChunks = intervalCount / 4;
    int cacheIndex = intervalChunks - 1;

    struct EffectCacheEntry {
        SkOnce once;
        raw_ptr<const SkRuntimeEffect> effect;
    };
    static std::array<EffectCacheEntry, kMaxLoopingIntervalCount / 4> effectCache;
    EffectCacheEntry* cacheEntry = &effectCache[cacheIndex];

    cacheEntry->once([intervalCount, cacheEntry] {
        SkString sksl;
        skia_rs_ganesh_effects_grad_emit_looping_sksl(
                static_cast<size_t>(intervalCount), append_to_sk_string, &sksl);
        auto result = SkRuntimeEffect::MakeForShader(std::move(sksl));
        SkASSERTF(result.effect, "%s", result.errorText.c_str());
        cacheEntry->effect = result.effect.release();
        SK_INTENTIONALLY_LEAKED(cacheEntry->effect);
    });

    return GrSkSLFP::Make(cacheEntry->effect, "LoopingBinaryColorizer",
                          /*inputFP=*/nullptr, GrSkSLFP::OptFlags::kNone,
                          "thresholds", SkSpan((const SkV4*)thresholds, intervalChunks),
                          "scale", SkSpan(scale, intervalCount),
                          "bias", SkSpan(bias, intervalCount));
}

static std::unique_ptr<GrFragmentProcessor> make_buffered_colorizer(const SkPMColor4f* colors,
                                                                    const SkScalar* positions,
                                                                    int count,
                                                                    int loopCount,
                                                                    const GrFPArgs& args) {
    SkBitmap bitmap = skgpu::CreateGradientColorAndOffsetBitmap(count, colors, positions);
    if (bitmap.empty()) {
        return nullptr;
    }
    bitmap.setImmutable();

    auto view =
            std::get<0>(GrMakeCachedBitmapProxyView(args.fSurfaceDrawContext->recordingContext(),
                                                    GrMippedBitmap(bitmap),
                                                    /*label=*/"BufferedGradientColorizer",
                                                    skgpu::Mipmapped::kNo));
    if (!view) {
        return nullptr;
    }
    auto coefData = GrTextureEffect::Make(
            std::move(view), kPremul_SkAlphaType, SkMatrix::I(), GrSamplerState::Filter::kNearest);

    struct EffectCacheEntry {
        SkOnce once;
        const SkRuntimeEffect* effect;
    };
    static std::array<EffectCacheEntry, kMaxBufferedLoopCount + 1> effectCache;
    EffectCacheEntry* cacheEntry = &effectCache[loopCount];

    cacheEntry->once([loopCount, cacheEntry] {
        SkString sksl;
        skia_rs_ganesh_effects_grad_emit_buffered_sksl(loopCount, append_to_sk_string, &sksl);
        auto result = SkRuntimeEffect::MakeForShader(std::move(sksl));
        SkASSERTF(result.effect, "%s", result.errorText.c_str());
        cacheEntry->effect = result.effect.release();
    });

    return GrSkSLFP::Make(cacheEntry->effect,
                          "BufferedGradientColorizer",
                          /*inputFP=*/nullptr,
                          GrSkSLFP::OptFlags::kNone,
                          "coefData",
                          std::move(coefData),
                          "numStops",
                          static_cast<float>(count));
}

static std::unique_ptr<GrFragmentProcessor> make_uniform_colorizer(const SkPMColor4f* colors,
                                                                   const SkScalar* positions,
                                                                   int count,
                                                                   const GrFPArgs& args) {
    const GrCaps* caps = args.fSurfaceDrawContext->caps();
    const GrShaderCaps* shaderCaps = caps->shaderCaps();

    std::array<SkPMColor4f, kMaxLoopingIntervalCount> scales;
    std::array<SkPMColor4f, kMaxLoopingIntervalCount> biases;
    std::array<SkScalar, kMaxLoopingIntervalCount> thresholds = {};
    FfiColorizerPlan plan{};
    skia_rs_ganesh_effects_grad_select_colorizer(
            reinterpret_cast<const float*>(colors),
            positions,
            static_cast<size_t>(count),
            shaderCaps->fFloatIs32Bits,
            shaderCaps->fNonconstantArrayIndexSupport,
            caps->maxTextureSize(),
            reinterpret_cast<float*>(scales.data()),
            reinterpret_cast<float*>(biases.data()),
            thresholds.data(),
            &plan);

    switch (plan.kind) {
        case 1: {
            SkPMColor4f start{plan.single_start[0], plan.single_start[1],
                              plan.single_start[2], plan.single_start[3]};
            SkPMColor4f end{plan.single_end[0], plan.single_end[1],
                            plan.single_end[2], plan.single_end[3]};
            return make_single_interval_colorizer(start, end);
        }
        case 2:
            return make_dual_interval_colorizer(
                    plan.dual_scale, plan.dual_bias, plan.dual_threshold);
        case 3: {
            SkRect t1_7{plan.thresholds1_7[0], plan.thresholds1_7[1],
                        plan.thresholds1_7[2], plan.thresholds1_7[3]};
            SkRect t9_13{plan.thresholds9_13[0], plan.thresholds9_13[1],
                         plan.thresholds9_13[2], plan.thresholds9_13[3]};
            return make_unrolled_colorizer(static_cast<int>(plan.interval_count),
                                           scales.data(),
                                           biases.data(),
                                           t1_7,
                                           t9_13);
        }
        case 4:
            return make_looping_colorizer(static_cast<int>(plan.interval_count),
                                          scales.data(),
                                          biases.data(),
                                          thresholds.data());
        case 5:
            return make_buffered_colorizer(colors + plan.buffered_start_idx,
                                           positions + plan.buffered_start_idx,
                                           static_cast<int>(plan.buffered_count),
                                           plan.buffered_loop_count,
                                           args);
        default:
            return nullptr;
    }
}

static std::unique_ptr<GrFragmentProcessor> make_clamped_gradient(
        std::unique_ptr<GrFragmentProcessor> colorizer,
        std::unique_ptr<GrFragmentProcessor> gradLayout,
        SkPMColor4f leftBorderColor,
        SkPMColor4f rightBorderColor,
        bool colorsAreOpaque) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, get_static_grad_sksl(2).c_str());

    bool layoutPreservesOpacity = gradLayout->preservesOpaqueInput();
    GrSkSLFP::OptFlags optFlags = GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha;
    if (colorsAreOpaque && layoutPreservesOpacity) {
        optFlags |= GrSkSLFP::OptFlags::kPreservesOpaqueInput;
    }

    return GrSkSLFP::Make(effect, "ClampedGradient", /*inputFP=*/nullptr, optFlags,
                          "colorizer", GrSkSLFP::IgnoreOptFlags(std::move(colorizer)),
                          "gradLayout", GrSkSLFP::IgnoreOptFlags(std::move(gradLayout)),
                          "leftBorderColor", leftBorderColor,
                          "rightBorderColor", rightBorderColor,
                          "layoutPreservesOpacity",
                          GrSkSLFP::Specialize<int>(layoutPreservesOpacity));
}

static std::unique_ptr<GrFragmentProcessor> make_tiled_gradient(
        const GrFPArgs& args,
        std::unique_ptr<GrFragmentProcessor> colorizer,
        std::unique_ptr<GrFragmentProcessor> gradLayout,
        bool mirror,
        bool colorsAreOpaque) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, get_static_grad_sksl(3).c_str());

    bool layoutPreservesOpacity = gradLayout->preservesOpaqueInput();
    GrSkSLFP::OptFlags optFlags = GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha;
    if (colorsAreOpaque && layoutPreservesOpacity) {
        optFlags |= GrSkSLFP::OptFlags::kPreservesOpaqueInput;
    }
    const bool useFloorAbsWorkaround =
            args.fSurfaceDrawContext->caps()->shaderCaps()->fMustDoOpBetweenFloorAndAbs;

    return GrSkSLFP::Make(effect, "TiledGradient", /*inputFP=*/nullptr, optFlags,
                          "colorizer", GrSkSLFP::IgnoreOptFlags(std::move(colorizer)),
                          "gradLayout", GrSkSLFP::IgnoreOptFlags(std::move(gradLayout)),
                          "mirror", GrSkSLFP::Specialize<int>(mirror),
                          "layoutPreservesOpacity",
                          GrSkSLFP::Specialize<int>(layoutPreservesOpacity),
                          "useFloorAbsWorkaround",
                          GrSkSLFP::Specialize<int>(useFloorAbsWorkaround));
}

static std::unique_ptr<GrFragmentProcessor> make_interpolated_to_dst(
        std::unique_ptr<GrFragmentProcessor> gradient,
        const SkGradient::Interpolation& interpolation,
        SkColorSpace* intermediateColorSpace,
        const GrColorInfo& dstInfo,
        bool allOpaque) {
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter, get_static_grad_sksl(4).c_str());

    FfiInterpToDstPlan plan{};
    skia_rs_ganesh_effects_grad_interp_to_dst_plan(
            static_cast<int32_t>(interpolation.fColorSpace),
            static_cast<bool>(interpolation.fInPremul),
            allOpaque,
            &plan);

    if (plan.need_exotic_cs_fp) {
        gradient = GrSkSLFP::Make(effect, "GradientCS", std::move(gradient),
                                  GrSkSLFP::OptFlags::kAll,
                                  "colorSpace",
                                  GrSkSLFP::Specialize<int>(
                                          static_cast<int>(interpolation.fColorSpace)),
                                  "do_unpremul",
                                  GrSkSLFP::Specialize<int>(plan.do_unpremul));
    }

    SkColorSpace* dstColorSpace =
            dstInfo.colorSpace() ? dstInfo.colorSpace() : sk_srgb_singleton();

    return GrColorSpaceXformEffect::Make(
            std::move(gradient),
            intermediateColorSpace,
            static_cast<SkAlphaType>(plan.intermediate_alpha_type),
            dstColorSpace,
            static_cast<SkAlphaType>(plan.dst_alpha_type));
}

namespace GrGradientShader {

static GrFPResult apply_matrix(std::unique_ptr<GrFragmentProcessor> fp,
                               const SkShaders::MatrixRec& rec,
                               const SkMatrix& postInv) {
    auto [total, ok] = rec.applyForFragmentProcessor(postInv);
    if (!ok) {
        return {false, std::move(fp)};
    }
    return {true, GrMatrixEffect::Make(total, std::move(fp))};
}

std::unique_ptr<GrFragmentProcessor> MakeGradientFP(const SkGradientBaseShader& shader,
                                                    const GrFPArgs& args,
                                                    const SkShaders::MatrixRec& mRec,
                                                    std::unique_ptr<GrFragmentProcessor> layout,
                                                    const SkMatrix* overrideMatrix) {
    if (layout == nullptr) {
        return nullptr;
    }
    if (!overrideMatrix) {
        overrideMatrix = &shader.getGradientMatrix();
    }
    bool success;
    std::tie(success, layout) = apply_matrix(std::move(layout), mRec, *overrideMatrix);
    if (!success) {
        return nullptr;
    }

    SkColor4fXformer xformedColors(
            &shader, args.fDstColorInfo->colorSpace(), /*forceExplicitPositions=*/true);
    const SkPMColor4f* colors = xformedColors.fColors.begin();
    const SkScalar* positions = xformedColors.fPositions;
    const int colorCount = xformedColors.fColors.size();

    bool allOpaque = skia_rs_ganesh_effects_grad_all_opaque(
            reinterpret_cast<const float*>(colors), static_cast<size_t>(colorCount));

    std::unique_ptr<GrFragmentProcessor> colorizer =
            make_uniform_colorizer(colors, positions, colorCount, args);

    if (colorizer) {
        colorizer = make_interpolated_to_dst(std::move(colorizer),
                                             shader.interpolation(),
                                             xformedColors.fIntermediateColorSpace.get(),
                                             *args.fDstColorInfo,
                                             allOpaque);
    } else {
        colorizer = make_textured_colorizer(colors,
                                            positions,
                                            colorCount,
                                            allOpaque,
                                            shader.interpolation(),
                                            xformedColors.fIntermediateColorSpace.get(),
                                            args.fDstColorInfo->colorSpace(),
                                            args);
    }

    if (colorizer == nullptr) {
        return nullptr;
    }

    std::unique_ptr<GrFragmentProcessor> gradient;
    switch (shader.getTileMode()) {
        case SkTileMode::kRepeat:
            gradient = make_tiled_gradient(
                    args, std::move(colorizer), std::move(layout), /*mirror=*/false, allOpaque);
            break;
        case SkTileMode::kMirror:
            gradient = make_tiled_gradient(
                    args, std::move(colorizer), std::move(layout), /*mirror=*/true, allOpaque);
            break;
        case SkTileMode::kClamp: {
            SkPMColor4f borderColors[2] = {colors[0], colors[colorCount - 1]};
            SkArenaAlloc alloc(/*firstHeapAllocation=*/0);
            SkRasterPipeline p(&alloc);
            SkRasterPipelineContexts::MemoryCtx ctx = {borderColors, 0};

            p.append(SkRasterPipelineOp::load_f32, &ctx);
            SkGradientBaseShader::AppendInterpolatedToDstStages(
                    &p,
                    &alloc,
                    allOpaque,
                    shader.interpolation(),
                    xformedColors.fIntermediateColorSpace.get(),
                    args.fDstColorInfo->colorSpace());
            p.append(SkRasterPipelineOp::store_f32, &ctx);
            p.run(0, 0, 2, 1);

            gradient = make_clamped_gradient(std::move(colorizer),
                                             std::move(layout),
                                             borderColors[0],
                                             borderColors[1],
                                             allOpaque);
            break;
        }
        case SkTileMode::kDecal:
            gradient = make_clamped_gradient(std::move(colorizer),
                                             std::move(layout),
                                             SK_PMColor4fTRANSPARENT,
                                             SK_PMColor4fTRANSPARENT,
                                             /*colorsAreOpaque=*/false);
            break;
    }

    return gradient;
}

std::unique_ptr<GrFragmentProcessor> MakeLinear(const SkLinearGradient& shader,
                                                const GrFPArgs& args,
                                                const SkShaders::MatrixRec& mRec) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader, get_static_grad_sksl(5).c_str());
    auto fp = GrSkSLFP::Make(effect, "LinearLayout", /*inputFP=*/nullptr,
                             GrSkSLFP::OptFlags::kPreservesOpaqueInput);
    return MakeGradientFP(shader, args, mRec, std::move(fp));
}

#if defined(GPU_TEST_UTILS)
RandomParams::RandomParams(SkRandom* random) {
    fColorCount = random->nextRangeU(2, kMaxRandomGradientColors);
    fUseColors4f = random->nextBool();
    if (fColorCount == 1 || (fColorCount >= 2 && random->nextBool())) {
        fStops = nullptr;
    } else {
        fStops = fStopStorage;
    }
    if (fUseColors4f) {
        fColorSpace = GrTest::TestColorSpace(random);
    }
    SkScalar stop = 0.f;
    for (int i = 0; i < fColorCount; ++i) {
        if (fUseColors4f) {
            fColors4f[i].fR = random->nextUScalar1();
            fColors4f[i].fG = random->nextUScalar1();
            fColors4f[i].fB = random->nextUScalar1();
            fColors4f[i].fA = random->nextUScalar1();
        } else {
            fColors[i] = random->nextU();
        }
        if (fStops) {
            fStops[i] = stop;
            stop = i < fColorCount - 1 ? stop + random->nextUScalar1() * (1.f - stop) : 1.f;
        }
    }
    fTileMode = static_cast<SkTileMode>(random->nextULessThan(kSkTileModeCount));
}
#endif

}  // namespace GrGradientShader
