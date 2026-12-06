/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */
// Thin C++ bridge for shared GPU (`skia-rs-gpu-shared`).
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
#include "src/rust_bridge/gen/skia_rs_gpu_shared.h"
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
static_assert(sizeof(SkISize) == sizeof(ISize) && sizeof(SkIRect) == sizeof(IRect) &&
              sizeof(SkRect) == sizeof(Rect) && sizeof(SkPoint) == sizeof(SkiaRsPoint) &&
              sizeof(SkMatrix) == 40 && sizeof(SkPMColor4f) == 16);
namespace {
inline ISize rs_isize(SkISize s) { return {s.fWidth, s.fHeight}; }
inline SkISize sk_isize(ISize s) { return {s.width, s.height}; }
inline IRect rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect sk_irect(IRect r) { return {r.left, r.top, r.right, r.bottom}; }
#ifndef SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
#define SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
inline Rect rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_sk_rect_Rect_136254
#define SKIA_RS_U_SkRect_anonymous_sk_rect_Rect_136254
inline SkRect sk_rect(Rect r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_pt_SkPoint_fd0782
inline SkiaRsPoint rs_pt(SkPoint p) { return {p.fX, p.fY}; }
#endif
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
#define SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
inline const Matrix* rs_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
template <typename Fn>
std::string rs_fetch_std_string(Fn&& fn) {
    size_t n = fn(nullptr, 0);
    std::string out(n, '\0');
    if (n > 0) { fn(reinterpret_cast<uint8_t*>(out.data()), n); }
    return out;
}
}  // namespace

namespace skgpu {
// 1. Blend
const char* BlendFuncName(SkBlendMode mode) {
    if (const char* name = skia_rs_gpu_blend_func_name(static_cast<int32_t>(mode))) { return name; }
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
    SkASSERT(fEquation != BlendEquation::kIllegal && fSrcBlend != BlendCoeff::kIllegal &&
             fDstBlend != BlendCoeff::kIllegal);
    const uint32_t rgba = fBlendConstant.toBytes_RGBA();
    std::string s = rs_fetch_std_string([&](uint8_t* p, size_t cap) {
        return skia_rs_gpu_blend_info_dump(fWritesColor, static_cast<uint8_t>(fEquation),
                                           static_cast<uint8_t>(fSrcBlend),
                                           static_cast<uint8_t>(fDstBlend), rgba, p, cap);
    });
    return SkString(s.data(), s.size());
}
#endif

// 2. BlendFormula
static BlendFormula to_blend_formula(const FfiBlendFormula& f) {
    return BlendFormula(static_cast<BlendFormula::OutputType>(f.primary_output),
                        static_cast<BlendFormula::OutputType>(f.secondary_output),
                        static_cast<BlendEquation>(f.equation), static_cast<BlendCoeff>(f.src_coeff),
                        static_cast<BlendCoeff>(f.dst_coeff));
}

BlendFormula GetBlendFormula(bool isOpaque, bool hasCoverage, SkBlendMode xfermode) {
    SkASSERT((unsigned)xfermode <= (unsigned)SkBlendMode::kLastCoeffMode);
    FfiBlendFormula f{};
    SkAssertResult(skia_rs_gpu_get_blend_formula(isOpaque, hasCoverage, static_cast<int32_t>(xfermode), &f));
    return to_blend_formula(f);
}

BlendFormula GetLCDBlendFormula(SkBlendMode xfermode) {
    SkASSERT((unsigned)xfermode <= (unsigned)SkBlendMode::kLastCoeffMode);
    FfiBlendFormula f{};
    SkAssertResult(skia_rs_gpu_get_lcd_blend_formula(static_cast<int32_t>(xfermode), &f));
    return to_blend_formula(f);
}

// 3. BlurUtils
SkBitmap CreateIntegralTable(int width) {
    SkBitmap table;
    if (width <= 0 || !table.tryAllocPixels(SkImageInfo::MakeA8(width, 1))) { return table; }
    skia_rs_gpu_fill_integral_table(table.getAddr8(0, 0), static_cast<size_t>(width));
    table.setImmutable();
    return table;
}

int ComputeIntegralTableWidth(float sixSigma) { return skia_rs_gpu_compute_integral_table_width(sixSigma); }
SkBitmap CreateCircleProfile(float sigma, float radius, int profileWidth) {
    SkBitmap bitmap;
    if (!skia_rs_gpu_can_alloc_circle_profile(sigma, profileWidth) ||
        !bitmap.tryAllocPixels(SkImageInfo::MakeA8(profileWidth, 1))) { return bitmap; }
    if (!skia_rs_gpu_fill_circle_profile(sigma, radius, bitmap.getAddr8(0, 0), static_cast<size_t>(profileWidth))) {
        return {};
    }
    bitmap.setImmutable();
    return bitmap;
}

SkBitmap CreateHalfPlaneProfile(int profileWidth) {
    SkASSERT(!(profileWidth & 0x1));
    SkBitmap bitmap;
    if (!bitmap.tryAllocPixels(SkImageInfo::MakeA8(profileWidth, 1))) { return bitmap; }
    skia_rs_gpu_fill_half_plane_profile(bitmap.getAddr8(0, 0), static_cast<size_t>(profileWidth));
    bitmap.setImmutable();
    return bitmap;
}

SkBitmap CreateRRectBlurMask(const SkRRect& rrectToDraw, const SkISize& dimensions, float sigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(sigma) && (dimensions.width() % 2) && (dimensions.height() % 2));
    SkVector radii = rrectToDraw.getSimpleRadii();
    SkASSERT(SkScalarNearlyEqual(radii.fX, radii.fY));
    SkBitmap result;
    if (!result.tryAllocPixels(SkImageInfo::MakeA8(dimensions.width(), dimensions.height())) ||
        !skia_rs_gpu_fill_rrect_blur_mask(rs_rect(rrectToDraw.rect()), rs_pt(radii),
                                          rs_isize(dimensions), sigma, result.getAddr8(0, 0), result.rowBytes())) {
        return {};
    }
    result.setImmutable();
    return result;
}

// 4. DataUtils
size_t NumCompressedBlocks(SkTextureCompressionType type, SkISize baseDimensions) {
    return skia_rs_gpu_num_compressed_blocks(static_cast<int32_t>(type), rs_isize(baseDimensions));
}

size_t CompressedRowBytes(SkTextureCompressionType type, int width) {
    return skia_rs_gpu_compressed_row_bytes(static_cast<int32_t>(type), width);
}

SkISize CompressedDimensions(SkTextureCompressionType type, SkISize baseDimensions) {
    return sk_isize(skia_rs_gpu_compressed_dimensions(static_cast<int32_t>(type), rs_isize(baseDimensions)));
}

SkISize CompressedDimensionsInBlocks(SkTextureCompressionType type, SkISize baseDimensions) {
    return sk_isize(skia_rs_gpu_compressed_dimensions_in_blocks(static_cast<int32_t>(type), rs_isize(baseDimensions)));
}

void FillInCompressedData(SkTextureCompressionType type, SkISize dimensions,
                          skgpu::Mipmapped mipmapped, char* dstPixels, const SkColor4f& colorf) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    skia_rs_gpu_fill_in_compressed_data(static_cast<int32_t>(type), rs_isize(dimensions),
                                        mipmapped == skgpu::Mipmapped::kYes, reinterpret_cast<uint8_t*>(dstPixels),
                                        colorf.fR, colorf.fG, colorf.fB, colorf.fA);
}

// 5. DitherUtils
#ifndef SK_IGNORE_GPU_DITHER
float DitherRangeForConfig(SkColorType dstColorType) {
    SkASSERT(dstColorType != kUnknown_SkColorType);
    return skia_rs_gpu_dither_range_for_config(static_cast<int32_t>(dstColorType));
}

SkBitmap MakeDitherLUT() {
    SkBitmap bmp;
    bmp.installPixels(SkImageInfo::MakeA8(8, 8), const_cast<uint8_t*>(skia_rs_gpu_dither_lut_ptr()), 8);
    bmp.setImmutable();
    return bmp;
}
#endif

// 6. GlobalResourceStats
#if !defined(SK_DISABLE_TRACING)
GlobalResourceStats& GlobalResourceStats::Singleton(Protected isProtected) {
    static GlobalResourceStats kUnprotected{Protected::kNo}, kProtected{Protected::kYes};
    return isProtected == Protected::kYes ? kProtected : kUnprotected;
}

void GlobalResourceStats::recordNewResource(size_t size, Budgeted budgeted) {
    skia_rs_gpu_stats_record_new_resource(fProtected == Protected::kYes, size, budgeted == Budgeted::kYes);
}
void GlobalResourceStats::recordPurgeResource(size_t size) {
    skia_rs_gpu_stats_record_purge_resource(fProtected == Protected::kYes, size);
}
void GlobalResourceStats::recordResourceBudgetChange(size_t size, Budgeted newBudget) {
    skia_rs_gpu_stats_record_budget_change(fProtected == Protected::kYes, size, newBudget == Budgeted::kYes);
}
void GlobalResourceStats::recordResourceUpdatedSize(size_t newSize, size_t oldSize, Budgeted budgeted) {
    skia_rs_gpu_stats_record_updated_size(fProtected == Protected::kYes, newSize, oldSize, budgeted == Budgeted::kYes);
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
    FfiResourceStatsSnapshot snap = skia_rs_gpu_stats_snapshot(fProtected == Protected::kYes);
    if (!snap.has_been_used) { return; }
#define TRACE_STATS(label)                                                                           \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Total GPU Bytes", snap.total);                   \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Purgeable GPU Bytes", snap.purgeable);           \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Budgeted GPU Bytes", snap.budgeted);             \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Unbudgeted GPU Bytes", snap.unbudgeted);         \
    TRACE_COUNTER1_ALWAYS("skia.gpu.cache", label " Backend Texture GPU Bytes", snap.backend_tex);
    if (fProtected == Protected::kYes) { TRACE_STATS("Skia Protected") }
    else { TRACE_STATS("Skia Unprotected") }
#undef TRACE_STATS
}
#endif

// 7. GradientBitmap
bool EncodeGradientStopToHalf(float offset, float* mantissa, float* exponent) {
    return skia_rs_gpu_encode_gradient_stop_to_half(offset, mantissa, exponent);
}

SkBitmap CreateGradientColorAndOffsetBitmap(int numStops, const SkPMColor4f* colors, const float* offsets) {
    SkBitmap bmp;
    if (numStops <= 0 || !bmp.tryAllocPixels(SkImageInfo::Make(numStops, 2, kRGBA_F16_SkColorType,
                                              kPremul_SkAlphaType)) ||
        !skia_rs_gpu_fill_gradient_color_and_offset_rows(static_cast<size_t>(numStops),
                reinterpret_cast<float (*)[4]>(const_cast<SkPMColor4f*>(colors)), offsets,
                static_cast<uint16_t*>(bmp.getAddr(0, 0)), static_cast<uint16_t*>(bmp.getAddr(0, 1)))) {
        return {};
    }
    return bmp;
}

// 8. MutableTextureState
MutableTextureState::MutableTextureState() : fBackend(BackendApi::kUnsupported), fIsValid(false) {}
MutableTextureState::~MutableTextureState() = default;
MutableTextureState::MutableTextureState(const MutableTextureState& that) : fIsValid(false) { this->set(that); }
MutableTextureState& MutableTextureState::operator=(const MutableTextureState& that) {
    if (this != &that) { this->set(that); }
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
    if (action == 0) { return; }
    fStateData.reset();
    if (action == 1) {
        that.fStateData->copyTo(fStateData);
    } else { SK_ABORT("Unknown BackendApi"); }
}
MutableTextureStateData::~MutableTextureStateData() = default;
// 9. RectanizerPow2 (zero-copy direct pass of fRows)
bool RectanizerPow2::addRect(int width, int height, SkIPoint16* loc) {
    static_assert(sizeof(Row) == 8);
    return skia_rs_gpu_rectanizer_pow2_add_rect_inplace(
            this->width(), this->height(), reinterpret_cast<Pow2Row*>(fRows),
            &fNextStripY, &fAreaSoFar, width, height, &loc->fX, &loc->fY);
}

// 10. RectanizerSkyline (zero-alloc direct pass of fSkyline)
bool RectanizerSkyline::addRect(int width, int height, SkIPoint16* loc) {
    static_assert(sizeof(SkylineSegment) == 12);
    const size_t inCount = static_cast<size_t>(fSkyline.size());
    fSkyline.resize(static_cast<int>(inCount + 1));
    size_t outCount = 0;
    uint8_t status = skia_rs_gpu_rectanizer_skyline_add_rect_inplace(
            reinterpret_cast<const ::SkylineSegment*>(fSkyline.data()), inCount,
            this->width(), this->height(), &fAreaSoFar, width, height,
            reinterpret_cast<::SkylineSegment*>(fSkyline.data()), inCount + 1, &outCount, &loc->fX, &loc->fY);
    fSkyline.resize(static_cast<int>(status == 2 ? outCount : inCount));
    return status == 2;
}

bool RectanizerSkyline::rectangleFits(int skylineIndex, int width, int height, int* ypos) const {
    return skia_rs_gpu_rectanizer_skyline_fits(reinterpret_cast<const ::SkylineSegment*>(fSkyline.data()),
            static_cast<size_t>(fSkyline.size()), this->width(), this->height(),
            static_cast<size_t>(skylineIndex), width, height, ypos);
}

void RectanizerSkyline::addSkylineLevel(int skylineIndex, int x, int y, int width, int height) {
    const size_t inCount = static_cast<size_t>(fSkyline.size());
    fSkyline.resize(static_cast<int>(inCount + 1));
    size_t outCount = skia_rs_gpu_rectanizer_skyline_add_level(
            reinterpret_cast<const ::SkylineSegment*>(fSkyline.data()), inCount,
            this->width(), this->height(), static_cast<size_t>(skylineIndex), x, y, width, height,
            reinterpret_cast<::SkylineSegment*>(fSkyline.data()), inCount + 1);
    fSkyline.resize(static_cast<int>(outCount));
}

Rectanizer* Rectanizer::Factory(int width, int height) { return new RectanizerSkyline(width, height); }
// 11. ResourceKey
ScratchKey::ResourceType ScratchKey::GenerateResourceType() {
    uint16_t type = skia_rs_gpu_generate_resource_type();
    if (type == 0) { SK_ABORT("Too many Resource Types"); }
    return type;
}

UniqueKey::Domain UniqueKey::GenerateDomain() {
    uint16_t domain = skia_rs_gpu_generate_unique_key_domain();
    if (domain == 0) { SK_ABORT("Too many skgpu::UniqueKey Domains"); }
    return domain;
}

uint32_t ResourceKeyHash(const uint32_t* data, size_t size) {
    return skia_rs_gpu_resource_key_hash(reinterpret_cast<const uint8_t*>(data), size);
}

// 12. ShaderErrorHandler
ShaderErrorHandler* DefaultShaderErrorHandler() {
    class Impl : public ShaderErrorHandler {
    public: void compileError(const char* shader, const char* errors) override {
            const size_t sLen = shader ? std::strlen(shader) : 0;
            const size_t eLen = errors ? std::strlen(errors) : 0;
            std::string message = rs_fetch_std_string([&](uint8_t* p, size_t cap) {
                return skia_rs_gpu_build_shader_error_message(reinterpret_cast<const uint8_t*>(shader), sLen,
                        reinterpret_cast<const uint8_t*>(errors), eLen, p, cap);
            });
            SkShaderUtils::VisitLineByLine(message, [](int, const char* line) {
                SkDebugf("%s\n", line);
            });
            SkDEBUGFAILF("Shader compilation failed!\n\n%s", message.c_str());
        }
    };
    static Impl gHandler;
    return &gHandler;
}

// 13. SkBackingFit
SkISize GetApproxSize(SkISize size) { return sk_isize(skia_rs_gpu_get_approx_size(rs_isize(size))); }
// 14. SkSLToBackend
bool SkSLToBackend(const SkSL::ShaderCaps* caps,
                   bool (*toBackend)(SkSL::Program&, const SkSL::ShaderCaps*, SkSL::NativeShader*),
                   const char* backendLabel, const std::string& sksl, SkSL::ProgramKind programKind,
                   const SkSL::ProgramSettings& settings, SkSL::NativeShader* output,
                   SkSL::ProgramInterface* outInterface, ShaderErrorHandler* errorHandler) {
#ifdef SK_DEBUG
    std::string src = SkShaderUtils::PrettyPrint(sksl);
#else
    const std::string& src = sksl;
#endif
    SkSL::Compiler compiler;
    std::unique_ptr<SkSL::Program> program = compiler.convertProgram(programKind, src, settings);
    if (!program || !(*toBackend)(*program, caps, output)) {
        errorHandler->compileError(src.c_str(), compiler.errorText().c_str(), false);
        return false;
    }
#if defined(SK_PRINT_SKSL_SHADERS)
    constexpr bool kPrintSkSL = true;
#else
    constexpr bool kPrintSkSL = false;
#endif
#if defined(SK_PRINT_NATIVE_SHADERS)
    constexpr bool kPrintNative = true;
#else
    constexpr bool kPrintNative = false;
#endif
    FfiBackendDebugPrintPlan plan =
            skia_rs_gpu_sksl_to_backend_print_plan(kPrintSkSL, kPrintNative, backendLabel != nullptr);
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
                std::string asHex = rs_fetch_std_string([&](uint8_t* p, size_t cap) {
                    return skia_rs_gpu_spirv_as_hex_stream(output->fBinary.data(), output->fBinary.size(), p, cap);
                });
                SkShaderUtils::PrintLineByLine(asHex);
            } else { SkShaderUtils::PrintLineByLine(output->fText); }
        }
    }
    if (outInterface) { *outInterface = program->fInterface; }
    return true;
}

// 15. Swizzle
void Swizzle::apply(SkRasterPipeline* pipeline) const {
    SkASSERT(pipeline);
    uint32_t charBits = 0;
    switch (skia_rs_gpu_swizzle_pipeline_action(fKey, &charBits)) {
        case 0: return;
        case 1: pipeline->append(SkRasterPipelineOp::swap_rb); return;
        case 2: pipeline->append(SkRasterPipelineOp::alpha_to_gray); return;
        case 3: pipeline->append(SkRasterPipelineOp::force_opaque); return;
        case 4: pipeline->append(SkRasterPipelineOp::swap_rb);
            pipeline->append(SkRasterPipelineOp::force_opaque);
            return;
        case 5: pipeline->append(SkRasterPipelineOp::alpha_to_red); return;
        default: pipeline->append(SkRasterPipelineOp::swizzle, static_cast<uintptr_t>(charBits));
            return;
    }
}

SkString Swizzle::asString() const {
    char swiz[5];
    skia_rs_gpu_swizzle_as_string(fKey, reinterpret_cast<uint8_t*>(swiz));
    return SkString(swiz);
}

// 16. TiledTextureUtils
namespace {
int draw_tiled_image_from_rust_plan(SkCanvas* canvas, const std::function<sk_sp<SkImage>(SkIRect)>& imageProc,
                                    SkISize originalSize, int tileSize, const SkMatrix& srcToDst,
                                    const SkRect& srcRect, const SkIRect& clippedSrcIRect,
                                    const SkPaint* paint, SkCanvas::QuadAAFlags origAAFlags,
                                    SkCanvas::SrcRectConstraint constraint, SkSamplingOptions sampling) {
    if (sampling.isAniso()) { sampling = SkSamplingPriv::AnisoFallback(false); }
    size_t tileCount = 0;
    void* planHandle = skia_rs_gpu_plan_tiled_image_draw(
            rs_isize(originalSize), tileSize, rs_mat(&srcToDst), rs_rect(srcRect),
            rs_irect(clippedSrcIRect), static_cast<uint32_t>(origAAFlags),
            constraint == SkCanvas::kFast_SrcRectConstraint,
            sampling.filter != SkFilterMode::kNearest || sampling.useCubic, sampling.useCubic, &tileCount);
    skia_private::TArray<SkCanvas::ImageSetEntry> imgSet(static_cast<int>(tileCount));
    int numTilesDrawn = 0;
    if (planHandle && tileCount > 0) {
        const FfiPlannedTile* planned = skia_rs_gpu_planned_tiles_data(planHandle);
        for (size_t i = 0; i < tileCount; ++i) {
            if (sk_sp<SkImage> image = imageProc(sk_irect(planned[i].tile_subset))) {
                imgSet.push_back(SkCanvas::ImageSetEntry(std::move(image), sk_rect(planned[i].local_src_rect),
                        sk_rect(planned[i].dst_rect), -1, 1.0f, planned[i].aa_flags, false));
                ++numTilesDrawn;
            }
        }
    }
    skia_rs_gpu_planned_tiles_free(planHandle);
    canvas->experimental_DrawEdgeAAImageSet(
            imgSet.data(), imgSet.size(), nullptr, nullptr, sampling, paint, constraint);
    return numTilesDrawn;
}
}  // namespace

bool TiledTextureUtils::ShouldTileImage(SkIRect conservativeClipBounds, const SkISize& imageSize,
                                        const SkMatrix& ctm, const SkMatrix& srcToDst,
                                        const SkRect* src, int maxTileSize, size_t cacheSize,
                                        int* tileSize, SkIRect* clippedSubset) {
    return skia_rs_gpu_should_tile_image(
            rs_irect(conservativeClipBounds), rs_isize(imageSize), rs_mat(&ctm), rs_mat(&srcToDst),
            reinterpret_cast<const Rect*>(src), maxTileSize, cacheSize, tileSize,
            reinterpret_cast<IRect*>(clippedSubset));
}

TiledTextureUtils::ImageDrawMode TiledTextureUtils::OptimizeSampleArea(
        const SkISize& imageSize, const SkRect& origSrcRect, const SkRect& origDstRect,
        const SkPoint dstClip[4], SkRect* outSrcRect, SkRect* outDstRect, SkMatrix* outSrcToDst) {
    return static_cast<ImageDrawMode>(skia_rs_gpu_optimize_sample_area(
            rs_isize(imageSize), rs_rect(origSrcRect), rs_rect(origDstRect),
            reinterpret_cast<const SkiaRsPoint*>(dstClip), reinterpret_cast<Rect*>(outSrcRect),
            reinterpret_cast<Rect*>(outDstRect), reinterpret_cast<Matrix*>(outSrcToDst)));
}

bool TiledTextureUtils::CanDisableMipmap(const SkMatrix& viewM, const SkMatrix& localM, bool sharpenMipmappedTextures) {
    return skia_rs_gpu_can_disable_mipmap(rs_mat(&viewM), rs_mat(&localM), sharpenMipmappedTextures);
}

void TiledTextureUtils::ClampedOutsetWithOffset(SkIRect* iRect, int outset, SkPoint* offset, const SkIRect& clamp) {
    skia_rs_gpu_clamped_outset_with_offset(reinterpret_cast<IRect*>(iRect), outset,
                                           reinterpret_cast<SkiaRsPoint*>(offset), rs_irect(clamp));
}

std::tuple<bool, size_t> TiledTextureUtils::DrawAsTiledImageRect(
        SkCanvas* canvas, const SkImage* image, const SkRect& srcRect, const SkRect& dstRect,
        SkCanvas::QuadAAFlags aaFlags, const SkSamplingOptions& origSampling, const SkPaint* paint,
        SkCanvas::SrcRectConstraint constraint, bool sharpenMM, size_t cacheSize,
        size_t maxTextureSize, bool renderLazyPictureTilesOnGPU) {
    if (canvas->isClipEmpty()) {
        return {true, 0};
    }
    if (!image->isTextureBacked()) {
        SkRect src, dst;
        SkMatrix srcToDst;
        ImageDrawMode mode = OptimizeSampleArea(image->dimensions(), srcRect, dstRect, nullptr, &src, &dst, &srcToDst);
        if (mode == ImageDrawMode::kSkip) {
            return {true, 0};
        }
        SkASSERT(mode != ImageDrawMode::kDecal);
        if (src.contains(image->bounds())) { constraint = SkCanvas::kFast_SrcRectConstraint; }
        SkDevice* device = SkCanvasPriv::TopDevice(canvas);
        const SkMatrix& localToDevice = device->localToDevice();
        SkSamplingOptions sampling = origSampling;
        if (sampling.mipmap != SkMipmapMode::kNone && CanDisableMipmap(localToDevice, srcToDst, sharpenMM)) {
            sampling = SkSamplingOptions(sampling.filter);
        }
        int tileFilterPad = skia_rs_gpu_compute_tile_filter_pad(
                sampling.useCubic, sampling.filter == SkFilterMode::kLinear, sampling.isAniso());
        int tileSize = 0;
        SkIRect clippedSubset;
        if (ShouldTileImage(device->devClipBounds(), image->dimensions(), localToDevice, srcToDst,
                            &src, static_cast<int>(maxTextureSize) - 2 * tileFilterPad, cacheSize,
                            &tileSize, &clippedSubset)) {
            if (renderLazyPictureTilesOnGPU && as_IB(image)->type() == SkImage_Base::Type::kLazyPicture) {
                auto proc = [&](SkIRect r) { return image->makeSubset(nullptr, r, {}); };
                return {true, static_cast<size_t>(draw_tiled_image_from_rust_plan(
                                      canvas, proc, image->dimensions(), tileSize, srcToDst, src,
                                      clippedSubset, paint, aaFlags, constraint, sampling))};
            }
            if (SkBitmap bm; as_IB(image)->getROPixels(nullptr, &bm)) {
                auto proc = [&](SkIRect r) -> sk_sp<SkImage> {
                    if (SkBitmap sub; bm.extractSubset(&sub, r)) {
                        return SkImage_Raster::MakeFromBitmap(sub, SkCopyPixelsMode::kNever);
                    }
                    return nullptr;
                };
                return {true, static_cast<size_t>(draw_tiled_image_from_rust_plan(
                                      canvas, proc, bm.dimensions(), tileSize, srcToDst, src,
                                      clippedSubset, paint, aaFlags, constraint, sampling))};
            }
        }
    }
    return {false, 0};
}
}  // namespace skgpu
