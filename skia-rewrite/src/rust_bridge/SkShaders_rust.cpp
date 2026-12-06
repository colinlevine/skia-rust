/*
 * Safe Rust bridge for:
 *   src/shaders/SkShader.cpp, SkShaderBase.cpp, SkColorShader.cpp, SkEmptyShader.cpp,
 *   SkBlendShader.cpp, SkColorFilterShader.cpp, SkCoordClampShader.cpp,
 *   SkLocalMatrixShader.cpp, SkTransformShader.cpp, SkTriColorShader.cpp,
 *   SkWorkingColorSpaceShader.cpp, SkPictureShader.cpp, SkPerlinNoiseShaderImpl.cpp,
 *   SkGainmapShader.cpp
 * (Phase 1 Layer 4.1 skia-rs-shaders, GN target :core).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkFlattenable.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkPerlinNoiseShader.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkGainmapShader.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkResourceCache.h"
#include "src/core/SkWriteBuffer.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/rust_bridge/gen/skia_rs_shaders.h"
#include "src/shaders/SkBlendShader.h"
#include "src/shaders/SkColorFilterShader.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkCoordClampShader.h"
#include "src/shaders/SkEmptyShader.h"
#include "src/shaders/SkLocalMatrixShader.h"
#include "src/shaders/SkPerlinNoiseShaderImpl.h"
#include "src/shaders/SkPerlinNoiseShaderType.h"
#include "src/shaders/SkPictureShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/SkTransformShader.h"
#include "src/shaders/SkTriColorShader.h"
#include "src/shaders/SkWorkingColorSpaceShader.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <tuple>
#include <utility>

class SkDiscardableMemory;

// Complete pointer-only FFI structs declared in skia_rs_shaders.h.
struct MatrixRec {
    SkMatrix ctm, total_local_matrix, pending_local_matrix;
    bool total_matrix_is_valid, ctm_applied;
};
struct MatrixRecApplyResult {
    bool valid, seed_shader;
    SkMatrix total_matrix;
    MatrixRec new_rec;
};
struct MatrixRecFpResult { SkMatrix total_matrix; bool valid; };
struct TriColorUpdateResult { SkMatrix m33; float m43[12]; bool valid; };
struct PictureCachedImageParams {
    bool success;
    SkISize tile_size;
    SkSize tile_scale;
    SkMatrix matrix_for_draw;
    int32_t img_color_type;
};
struct PaintingDataTables {
    int32_t seed;
    uint8_t lattice_selector[256];
    uint16_t noise[4][256][2];
    SkISize tile_size;
    float base_frequency_x, base_frequency_y;
    struct { int32_t width, wrap_x, height, wrap_y; } stitch_data_init;
};
struct GainmapInfoInput {
    SkColor4f gainmap_ratio_min, gainmap_ratio_max, gainmap_gamma, epsilon_sdr, epsilon_hdr;
    float display_ratio_sdr, display_ratio_hdr;
    int32_t base_image_type, gainmap_type;
};
struct GainmapUniforms {
    SkMatrix base_rect_to_dst, gainmap_rect_to_dst;
    float weight;
    SkColor4f log_ratio_min, log_ratio_max, gainmap_gamma, epsilon_base, epsilon_other;
    int32_t no_gamma, single_channel, gainmap_is_alpha, gainmap_is_red, is_apple;
    float apple_g, apple_h;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkColor4f) == sizeof(Color4f));
static_assert(sizeof(SkPMColor4f) == sizeof(Color4f));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkSize) == sizeof(Size));
static_assert(sizeof(SkISize) == sizeof(ISize));
static_assert(sizeof(SkShaders::MatrixRec) == sizeof(::MatrixRec));
static_assert(sizeof(::MatrixRec) == 124);
static_assert(sizeof(SkRasterPipelineContexts::CoordClampCtx) == sizeof(CoordClampCtx));

namespace {
#ifndef SKIA_RS_U_kIsAndroidFramework
#define SKIA_RS_U_kIsAndroidFramework
constexpr bool kIsAndroidFramework =
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
        true;
#else
        false;
#endif
#endif

#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline Matrix* as_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
inline Color4f to_c4f(SkColor4f c) { return std::bit_cast<Color4f>(c); }
inline Color4f to_c4f(SkPMColor4f c) { return std::bit_cast<Color4f>(c); }
inline SkColor4f from_c4f(Color4f c) { return std::bit_cast<SkColor4f>(c); }
inline Color4f* as_c4f(SkColor4f* c) { return reinterpret_cast<Color4f*>(c); }
#ifndef SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
#define SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
inline Rect to_rect(SkRect r) { return std::bit_cast<Rect>(r); }
#endif
inline SkiaRsPoint to_pt(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#ifndef SKIA_RS_U_Size_anonymous_to_size_SkSize_c40dcd
#define SKIA_RS_U_Size_anonymous_to_size_SkSize_c40dcd
inline Size to_size(SkSize s) { return std::bit_cast<Size>(s); }
#endif
#ifndef SKIA_RS_U_ISize_anonymous_to_isize_SkISize_b1ecce
#define SKIA_RS_U_ISize_anonymous_to_isize_SkISize_b1ecce
inline ISize to_isize(SkISize s) { return std::bit_cast<ISize>(s); }
#endif
inline const ISize* as_isize(const SkISize* s) { return reinterpret_cast<const ISize*>(s); }
}  // namespace

// ============================================================================
// SkShader.cpp
// ============================================================================

SkImage* SkShader::isAImage(SkMatrix* localMatrix, SkTileMode xy[2]) const {
    return as_SB(this)->onIsAImage(localMatrix, xy);
}

sk_sp<SkShader> SkShader::makeWithLocalMatrix(const SkMatrix& localMatrix) const {
    const SkMatrix* lm = &localMatrix;
    sk_sp<SkShader> baseShader;
    SkMatrix otherLocalMatrix;
    if (sk_sp<SkShader> proxy = as_SB(this)->makeAsALocalMatrixShader(&otherLocalMatrix)) {
        skia_rs_shader_concat_local_matrices(
                as_mat(&localMatrix), as_mat(&otherLocalMatrix), kIsAndroidFramework, as_mat(&otherLocalMatrix));
        lm = &otherLocalMatrix;
        baseShader = proxy;
    } else {
        baseShader = sk_ref_sp(const_cast<SkShader*>(this));
    }
    return sk_make_sp<SkLocalMatrixShader>(std::move(baseShader), *lm);
}

sk_sp<SkShader> SkShader::makeWithColorFilter(sk_sp<SkColorFilter> filter) const {
    return SkColorFilterShader::Make(sk_ref_sp(this), 1.0f, std::move(filter));
}

sk_sp<SkShader> SkShader::makeWithWorkingColorSpace(sk_sp<SkColorSpace> inputCS,
                                                    sk_sp<SkColorSpace> outputCS) const {
    return SkWorkingColorSpaceShader::Make(
            sk_ref_sp(this), std::move(inputCS), std::move(outputCS), /*workInUnpremul=*/false);
}

// ============================================================================
// SkShaderBase.cpp
// ============================================================================

namespace SkShaders {

MatrixRec::MatrixRec(const SkMatrix& ctm) : fCTM(ctm) {}

std::optional<MatrixRec> MatrixRec::apply(const SkStageRec& rec, const SkMatrix& postInv) const {
    ::MatrixRec in{fCTM, fTotalLocalMatrix, fPendingLocalMatrix, fTotalMatrixIsValid, fCTMApplied};
    MatrixRecApplyResult out;
    skia_rs_matrix_rec_apply(&in, as_mat(&postInv), &out);
    if (!out.valid) return {};
    if (out.seed_shader) rec.fPipeline->append(SkRasterPipelineOp::seed_shader);
    rec.fPipeline->appendMatrix(rec.fAlloc, out.total_matrix);
    return MatrixRec{out.new_rec.ctm, out.new_rec.total_local_matrix,
                     out.new_rec.pending_local_matrix, out.new_rec.total_matrix_is_valid,
                     out.new_rec.ctm_applied};
}

std::tuple<SkMatrix, bool> MatrixRec::applyForFragmentProcessor(const SkMatrix& postInv) const {
    SkASSERT(!fCTMApplied);
    ::MatrixRec in{fCTM, fTotalLocalMatrix, fPendingLocalMatrix, fTotalMatrixIsValid, fCTMApplied};
    MatrixRecFpResult out;
    skia_rs_matrix_rec_apply_for_fp(&in, as_mat(&postInv), &out);
    return {out.total_matrix, out.valid};
}

MatrixRec MatrixRec::applied() const {
    ::MatrixRec in{fCTM, fTotalLocalMatrix, fPendingLocalMatrix, fTotalMatrixIsValid, fCTMApplied};
    ::MatrixRec out;
    skia_rs_matrix_rec_applied(&in, &out);
    return MatrixRec{out.ctm, out.total_local_matrix, out.pending_local_matrix,
                     out.total_matrix_is_valid, out.ctm_applied};
}

MatrixRec MatrixRec::concat(const SkMatrix& m) const {
    ::MatrixRec in{fCTM, fTotalLocalMatrix, fPendingLocalMatrix, fTotalMatrixIsValid, fCTMApplied};
    ::MatrixRec out;
    skia_rs_matrix_rec_concat(&in, as_mat(&m), kIsAndroidFramework, &out);
    return MatrixRec{out.ctm, out.total_local_matrix, out.pending_local_matrix,
                     out.total_matrix_is_valid, out.ctm_applied};
}

}  // namespace SkShaders

SkShaderBase::SkShaderBase() {}
SkShaderBase::~SkShaderBase() = default;
void SkShaderBase::flatten(SkWriteBuffer& buffer) const { this->INHERITED::flatten(buffer); }

bool SkShaderBase::asLuminanceColor(SkColor4f* colorPtr) const {
    SkColor4f storage;
    if (!colorPtr) colorPtr = &storage;
    if (this->onAsLuminanceColor(colorPtr)) {
        *colorPtr = from_c4f(skia_rs_shader_finalize_luminance_color(to_c4f(*colorPtr)));
        return true;
    }
    return false;
}

SkShaderBase::Context* SkShaderBase::makeContext(const ContextRec& rec, SkArenaAlloc* alloc) const {
#ifdef SK_ENABLE_LEGACY_SHADERCONTEXT
    auto totalMatrix = rec.fMatrixRec.totalMatrix();
    if (!skia_rs_shader_context_matrix_is_eligible(as_mat(&totalMatrix))) return nullptr;
    return this->onMakeContext(rec, alloc);
#else
    return nullptr;
#endif
}

SkShaderBase::Context::Context(const SkShaderBase& shader, const ContextRec& rec)
        : fShader(shader), fPaintAlpha(rec.fPaintAlpha) {
    SkASSERT(!rec.fMatrixRec.totalMatrix().hasPerspective());
}
SkShaderBase::Context::~Context() {}

bool SkShaderBase::ContextRec::isLegacyCompatible(SkColorSpace* shaderColorSpace) const {
    return 0 == SkColorSpaceXformSteps{shaderColorSpace, kPremul_SkAlphaType,
                                       fDstColorSpace, kPremul_SkAlphaType}.fFlags.mask();
}

sk_sp<SkShader> SkShaderBase::makeAsALocalMatrixShader(SkMatrix*) const { return nullptr; }
bool SkShaderBase::appendRootStages(const SkStageRec& rec, const SkMatrix& ctm) const {
    return this->appendStages(rec, SkShaders::MatrixRec(ctm));
}
sk_sp<SkShader> SkShaderBase::makeWithCTM(const SkMatrix& postM) const {
    return sk_sp<SkShader>(new SkCTMShader(sk_ref_sp(this), postM));
}
sk_sp<SkShader> SkShaderBase::makeInvertAlpha() const {
    return this->makeWithColorFilter(SkColorFilters::Blend(0xFFFFFFFF, SkBlendMode::kSrcOut));
}

// ============================================================================
// SkColorShader & SkEmptyShader
// ============================================================================

namespace {
sk_sp<SkFlattenable> legacy_color4_create_proc(SkReadBuffer& buffer) {
    if (!buffer.validate(buffer.isVersionLT(SkPicturePriv::Version::kCombineColorShaders))) {
        return nullptr;
    }
    SkColor4f color;
    sk_sp<SkColorSpace> colorSpace;
    buffer.readColor4f(&color);
    if (buffer.readBool()) {
        sk_sp<SkData> data = buffer.readByteArrayAsData();
        colorSpace = data ? SkColorSpace::Deserialize(data->data(), data->size()) : nullptr;
    }
    return SkShaders::Color(color, std::move(colorSpace));
}
}  // namespace

sk_sp<SkFlattenable> SkColorShader::CreateProc(SkReadBuffer& buffer) {
    if (buffer.isVersionLT(SkPicturePriv::Version::kCombineColorShaders)) {
        return SkShaders::Color(buffer.readColor());
    }
    SkColor4f color;
    buffer.readColor4f(&color);
    return SkShaders::Color(color, SkColorSpace::MakeSRGB());
}

void SkColorShader::flatten(SkWriteBuffer& buffer) const { buffer.writeColor4f(fColor); }

bool SkColorShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec&) const {
    SkColor4f color = fColor;
    SkColorSpaceXformSteps(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                           rec.fDstCS, kPremul_SkAlphaType).apply(color.vec());
    rec.fPipeline->appendConstantColor(rec.fAlloc, color.vec());
    return true;
}

void SkRegisterColorShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkColorShader);
    SkFlattenable::Register("SkColorShader4", legacy_color4_create_proc);
}

namespace SkShaders {
sk_sp<SkShader> Color(SkColor color) {
    return Color(from_c4f(skia_rs_color_shader_from_sk_color(color)), SkColorSpace::MakeSRGB());
}
sk_sp<SkShader> Color(const SkColor4f& color, sk_sp<SkColorSpace> space) {
    SkColor4f srgb;
    if (!skia_rs_color_shader_validate_and_pin(to_c4f(color), as_c4f(&srgb))) return nullptr;
    SkColorSpaceXformSteps(space.get(), kUnpremul_SkAlphaType,
                           sk_srgb_singleton(), kUnpremul_SkAlphaType).apply(srgb.vec());
    return sk_make_sp<SkColorShader>(srgb);
}
sk_sp<SkShader> Empty() { return sk_make_sp<SkEmptyShader>(); }
}  // namespace SkShaders

sk_sp<SkFlattenable> SkEmptyShader::CreateProc(SkReadBuffer&) { return SkShaders::Empty(); }
void SkRegisterEmptyShaderFlattenable() { SK_REGISTER_FLATTENABLE(SkEmptyShader); }

// ============================================================================
// SkBlendShader
// ============================================================================

sk_sp<SkFlattenable> SkBlendShader::CreateProc(SkReadBuffer& buffer) {
    sk_sp<SkShader> dst(buffer.readShader()), src(buffer.readShader());
    if (!buffer.validate(dst && src)) return nullptr;
    unsigned mode = buffer.read32();
    if (mode == kCustom_SkBlendMode) {
        sk_sp<SkBlender> blender = buffer.readBlender();
        if (buffer.validate(blender != nullptr)) {
            return SkShaders::Blend(std::move(blender), std::move(dst), std::move(src));
        }
    } else if (buffer.validate(skia_rs_blend_shader_is_valid_mode(mode))) {
        return SkShaders::Blend(static_cast<SkBlendMode>(mode), std::move(dst), std::move(src));
    }
    return nullptr;
}

bool SkBlendShader::isOpaque() const {
    return skia_rs_blend_shader_is_opaque(
            static_cast<int32_t>(fMode), fSrc->isOpaque(), fDst->isOpaque());
}

void SkBlendShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeFlattenable(fDst.get());
    buffer.writeFlattenable(fSrc.get());
    buffer.write32((int)fMode);
}

static float* append_two_shaders(const SkStageRec& rec, const SkShaders::MatrixRec& mRec,
                                 SkShader* s0, SkShader* s1) {
    struct Storage {
        float fCoords[2 * SkRasterPipelineContexts::kMaxStride];
        float fRes0[4 * SkRasterPipelineContexts::kMaxStride];
    };
    auto storage = rec.fAlloc->make<Storage>();
    if (mRec.rasterPipelineCoordsAreSeeded()) {
        rec.fPipeline->append(SkRasterPipelineOp::store_src_rg, storage->fCoords);
    }
    if (!as_SB(s0)->appendStages(rec, mRec)) return nullptr;
    rec.fPipeline->append(SkRasterPipelineOp::store_src, storage->fRes0);
    if (mRec.rasterPipelineCoordsAreSeeded()) {
        rec.fPipeline->append(SkRasterPipelineOp::load_src_rg, storage->fCoords);
    }
    return as_SB(s1)->appendStages(rec, mRec) ? storage->fRes0 : nullptr;
}

bool SkBlendShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    float* res0 = append_two_shaders(rec, mRec, fDst.get(), fSrc.get());
    if (!res0) return false;
    rec.fPipeline->append(SkRasterPipelineOp::load_dst, res0);
    SkBlendMode_AppendStages(fMode, rec.fPipeline);
    return true;
}

sk_sp<SkShader> SkShaders::Blend(SkBlendMode mode, sk_sp<SkShader> dst, sk_sp<SkShader> src) {
    switch (skia_rs_blend_shader_classify(static_cast<int32_t>(mode), dst != nullptr, src != nullptr)) {
        case BlendShaderAction_ReturnNull:  return nullptr;
        case BlendShaderAction_ReturnClear: return Color(0);
        case BlendShaderAction_ReturnDst:   return dst;
        case BlendShaderAction_ReturnSrc:   return src;
        default: return sk_sp<SkShader>(new SkBlendShader(mode, std::move(dst), std::move(src)));
    }
}

sk_sp<SkShader> SkShaders::Blend(sk_sp<SkBlender> blender, sk_sp<SkShader> dst, sk_sp<SkShader> src) {
    using namespace SkKnownRuntimeEffects;
    if (!src || !dst) return nullptr;
    if (!blender) return SkShaders::Blend(SkBlendMode::kSrcOver, std::move(dst), std::move(src));
    if (auto mode = as_BB(blender)->asBlendMode()) {
        return SkShaders::Blend(*mode, std::move(dst), std::move(src));
    }
    const SkRuntimeEffect* blendEffect = GetKnownRuntimeEffect(StableKey::kBlend);
    SkRuntimeEffect::ChildPtr children[] = {std::move(src), std::move(dst), std::move(blender)};
    return blendEffect->makeShader({}, children);
}

void SkRegisterBlendShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkBlendShader);
    SkFlattenable::Register("SkShader_Blend", SkBlendShader::CreateProc);
}

// ============================================================================
// SkColorFilterShader & SkCoordClampShader
// ============================================================================

SkColorFilterShader::SkColorFilterShader(sk_sp<SkShader> shader, float alpha,
                                         sk_sp<SkColorFilter> filter)
        : fShader(std::move(shader)), fFilter(as_CFB_sp(std::move(filter))), fAlpha(alpha) {
    SkASSERT(fShader && fFilter);
}

sk_sp<SkShader> SkColorFilterShader::Make(sk_sp<SkShader> shader, float alpha,
                                          sk_sp<SkColorFilter> filter) {
    switch (skia_rs_color_filter_shader_classify(shader != nullptr, filter != nullptr)) {
        case ColorFilterShaderAction_ReturnNull:   return nullptr;
        case ColorFilterShaderAction_ReturnShader: return shader;
        default: return sk_sp(new SkColorFilterShader(std::move(shader), alpha, std::move(filter)));
    }
}

sk_sp<SkFlattenable> SkColorFilterShader::CreateProc(SkReadBuffer& buffer) {
    auto shader = buffer.readShader();
    auto filter = buffer.readColorFilter();
    return Make(std::move(shader), 1.0f, std::move(filter));
}

bool SkColorFilterShader::isOpaque() const {
    return skia_rs_color_filter_shader_is_opaque(
            fShader->isOpaque(), fAlpha, as_CFB(fFilter)->isAlphaUnchanged());
}

void SkColorFilterShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeFlattenable(fShader.get());
    SkASSERT(fAlpha == 1.0f);
    buffer.writeFlattenable(fFilter.get());
}

bool SkColorFilterShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    if (!as_SB(fShader)->appendStages(rec, mRec)) return false;
    auto plan = skia_rs_color_filter_shader_plan_stages(fAlpha, fShader->isOpaque());
    if (plan.append_scale_alpha) {
        rec.fPipeline->append(SkRasterPipelineOp::scale_1_float, rec.fAlloc->make<float>(fAlpha));
    }
    return fFilter->appendStages(rec, plan.filter_shader_is_opaque);
}

sk_sp<SkFlattenable> SkCoordClampShader::CreateProc(SkReadBuffer& buffer) {
    sk_sp<SkShader> shader(buffer.readShader());
    SkRect subset = buffer.readRect();
    return buffer.validate(SkToBool(shader)) ? SkShaders::CoordClamp(std::move(shader), subset) : nullptr;
}

void SkCoordClampShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeFlattenable(fShader.get());
    buffer.writeRect(fSubset);
}

bool SkCoordClampShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    auto childMRec = mRec.apply(rec);
    if (!childMRec.has_value()) return false;
    CoordClampCtx ctx = skia_rs_coord_clamp_make_ctx(to_rect(fSubset));
    auto* clampCtx = rec.fAlloc->make<SkRasterPipelineContexts::CoordClampCtx>();
    *clampCtx = {ctx.min_x, ctx.min_y, ctx.max_x, ctx.max_y};
    rec.fPipeline->append(SkRasterPipelineOp::clamp_x_and_y, clampCtx);
    return as_SB(fShader)->appendStages(rec, *childMRec);
}

void SkRegisterCoordClampShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkCoordClampShader);
    SkFlattenable::Register("SkShader_CoordClamp", SkCoordClampShader::CreateProc);
}

sk_sp<SkShader> SkShaders::CoordClamp(sk_sp<SkShader> shader, const SkRect& subset) {
    return skia_rs_coord_clamp_is_valid(shader != nullptr, to_rect(subset))
                   ? sk_make_sp<SkCoordClampShader>(std::move(shader), subset)
                   : nullptr;
}

// ============================================================================
// SkLocalMatrixShader, SkCTMShader, SkTransformShader, SkTriColorShader
// ============================================================================

bool SkLocalMatrixShader::isConstant(SkColor4f* color) const { return as_SB(fWrappedShader)->isConstant(color); }

SkShaderBase::GradientType SkLocalMatrixShader::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    GradientType type = as_SB(fWrappedShader)->asGradient(info, localMatrix);
    if (type != SkShaderBase::GradientType::kNone && localMatrix) {
        skia_rs_shader_concat_local_matrices(
                as_mat(&fLocalMatrix), as_mat(localMatrix), kIsAndroidFramework, as_mat(localMatrix));
    }
    return type;
}

sk_sp<SkFlattenable> SkLocalMatrixShader::CreateProc(SkReadBuffer& buffer) {
    SkMatrix lm;
    buffer.readMatrix(&lm);
    auto baseShader = buffer.readShader();
    return baseShader ? baseShader->makeWithLocalMatrix(lm) : nullptr;
}

void SkLocalMatrixShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeMatrix(fLocalMatrix);
    buffer.writeFlattenable(fWrappedShader.get());
}

#ifdef SK_ENABLE_LEGACY_SHADERCONTEXT
SkShaderBase::Context* SkLocalMatrixShader::onMakeContext(const ContextRec& rec, SkArenaAlloc* alloc) const {
    return as_SB(fWrappedShader)->makeContext(ContextRec::Concat(rec, fLocalMatrix), alloc);
}
#endif

SkImage* SkLocalMatrixShader::onIsAImage(SkMatrix* outMatrix, SkTileMode* mode) const {
    SkMatrix imageMatrix;
    SkImage* image = fWrappedShader->isAImage(&imageMatrix, mode);
    if (image && outMatrix) {
        skia_rs_shader_concat_local_matrices(
                as_mat(&fLocalMatrix), as_mat(&imageMatrix), kIsAndroidFramework, as_mat(outMatrix));
    }
    return image;
}

bool SkLocalMatrixShader::onAsLuminanceColor(SkColor4f* color) const {
    return as_SB(fWrappedShader)->asLuminanceColor(color);
}
bool SkLocalMatrixShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    return as_SB(fWrappedShader)->appendStages(rec, mRec.concat(fLocalMatrix));
}

SkCTMShader::SkCTMShader(sk_sp<SkShader> proxy, const SkMatrix& ctm)
        : fProxyShader(std::move(proxy)), fCTM(ctm) {}
bool SkCTMShader::isConstant(SkColor4f* color) const { return as_SB(fProxyShader)->isConstant(color); }
SkShaderBase::GradientType SkCTMShader::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    return as_SB(fProxyShader)->asGradient(info, localMatrix);
}
bool SkCTMShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec&) const {
    return as_SB(fProxyShader)->appendRootStages(rec, fCTM);
}
sk_sp<SkFlattenable> SkCTMShader::CreateProc(SkReadBuffer&) { SkASSERT(false); return nullptr; }

SkTransformShader::SkTransformShader(const SkShaderBase& shader, bool allowPerspective)
        : fShader{shader}, fAllowPerspective{allowPerspective} {
    SkMatrix::I().get9(fMatrixStorage);
}
bool SkTransformShader::update(const SkMatrix& matrix) {
    return skia_rs_transform_shader_update(fAllowPerspective, as_mat(&matrix), fMatrixStorage);
}
bool SkTransformShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    SkASSERT(!mRec.hasPendingMatrix());
    auto childMRec = mRec.apply(rec);
    if (!childMRec.has_value()) return false;
    childMRec->markTotalMatrixInvalid();
    rec.fPipeline->append(fAllowPerspective ? SkRasterPipelineOp::matrix_perspective
                                            : SkRasterPipelineOp::matrix_2x3, fMatrixStorage);
    return fShader->appendStages(rec, *childMRec);
}

bool SkTriColorShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec&) const {
    rec.fPipeline->append(SkRasterPipelineOp::seed_shader);
    if (fUsePersp) rec.fPipeline->append(SkRasterPipelineOp::matrix_perspective, &fM33);
    rec.fPipeline->append(SkRasterPipelineOp::matrix_4x3, &fM43);
    return true;
}

bool SkTriColorShader::update(const SkMatrix& ctmInv, const SkPoint pts[],
                              const SkPMColor4f colors[], int i0, int i1, int i2) {
    TriColorUpdateResult res;
    skia_rs_tri_color_shader_update(
            fUsePersp, as_mat(&ctmInv), to_pt(pts[i0]), to_pt(pts[i1]), to_pt(pts[i2]),
            to_c4f(colors[i0]), to_c4f(colors[i1]), to_c4f(colors[i2]), &res);
    if (!res.valid) return false;
    fM33 = res.m33;
    std::memcpy(fM43.fMat.data(), res.m43, sizeof(res.m43));
    return true;
}

// ============================================================================
// SkWorkingColorSpaceShader
// ============================================================================

sk_sp<SkShader> SkWorkingColorSpaceShader::Make(sk_sp<SkShader> shader, sk_sp<SkColorSpace> inputCS,
                                                sk_sp<SkColorSpace> outputCS, bool workInUnpremul) {
    switch (skia_rs_working_cs_shader_classify(
            shader != nullptr, inputCS != nullptr, outputCS != nullptr, workInUnpremul)) {
        case WorkingColorSpaceAction_ReturnNull:   return nullptr;
        case WorkingColorSpaceAction_ReturnShader: return shader;
        default: return sk_sp(new SkWorkingColorSpaceShader(
                         std::move(shader), std::move(inputCS), std::move(outputCS), workInUnpremul));
    }
}

bool SkWorkingColorSpaceShader::appendStages(const SkStageRec& rec,
                                             const SkShaders::MatrixRec& mRec) const {
    sk_sp<SkColorSpace> dstCS = rec.fDstCS ? sk_ref_sp(rec.fDstCS) : SkColorSpace::MakeSRGB();
    const SkAlphaType dstAT = kPremul_SkAlphaType;
    auto [inputCS, outputCS, workingAT] = this->workingSpace(dstCS, dstAT);
    SkColorInfo dst = {rec.fDstColorType, dstAT, dstCS},
                input = {rec.fDstColorType, workingAT, inputCS},
                output = {rec.fDstColorType, workingAT, outputCS};
    const auto* dstToInput = rec.fAlloc->make<SkColorSpaceXformSteps>(dst, input);
    const auto* outputToDst = rec.fAlloc->make<SkColorSpaceXformSteps>(output, dst);
    SkColor4f paintColor = from_c4f(skia_rs_working_cs_make_opaque(to_c4f(rec.fPaintColor)));
    dstToInput->apply(paintColor.vec());
    SkStageRec workingRec = {rec.fPipeline, rec.fAlloc, rec.fDstColorType, fInputSpace.get(),
                             paintColor, rec.fSurfaceProps, rec.fDstBounds};
    if (!as_SB(fShader)->appendStages(workingRec, mRec)) return false;
    outputToDst->apply(rec.fPipeline);
    return true;
}

void SkWorkingColorSpaceShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeFlattenable(fShader.get());
    buffer.writeBool(fWorkInUnpremul);
    for (const auto& cs : {fInputSpace, fOutputSpace}) {
        buffer.writeBool(SkToBool(cs));
        if (cs) buffer.writeDataAsByteArray(cs->serialize().get());
    }
}

sk_sp<SkFlattenable> SkWorkingColorSpaceShader::CreateProc(SkReadBuffer& buffer) {
    sk_sp<SkShader> shader(buffer.readShader());
    const bool legacy = buffer.isVersionLT(SkPicturePriv::kWorkingColorSpaceOutput);
    bool workInUnpremul = !legacy && buffer.readBool();
    auto readCS = [&](bool present, sk_sp<SkColorSpace>& out) -> bool {
        if (!present) return true;
        auto data = buffer.readByteArrayAsData();
        if (!buffer.validate(data != nullptr)) return false;
        out = SkColorSpace::Deserialize(data->data(), data->size());
        return buffer.validate(out != nullptr);
    };
    sk_sp<SkColorSpace> inputSpace, outputSpace;
    if (!readCS(legacy || buffer.readBool(), inputSpace) ||
        !readCS(!legacy && buffer.readBool(), outputSpace)) {
        return nullptr;
    }
    return Make(std::move(shader), std::move(inputSpace), std::move(outputSpace), workInUnpremul);
}

void SkRegisterWorkingColorSpaceShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkWorkingColorSpaceShader);
}

// ============================================================================
// SkPictureShader
// ============================================================================

sk_sp<SkShader> SkPicture::makeShader(SkTileMode tmx, SkTileMode tmy, SkFilterMode filter,
                                      const SkMatrix* localMatrix, const SkRect* tile) const {
    if (localMatrix && !localMatrix->invert()) return nullptr;
    return SkPictureShader::Make(sk_ref_sp(this), tmx, tmy, filter, localMatrix, tile);
}

namespace {
static unsigned gImageFromPictureKeyNamespaceLabel;

struct ImageFromPictureKey : public SkResourceCache::Key {
    ImageFromPictureKey(SkColorSpace* colorSpace, SkColorType colorType, uint32_t pictureID,
                        const SkRect& subset, SkSize scale, const SkSurfaceProps& surfaceProps)
        : fColorSpaceXYZHash(colorSpace->toXYZD50Hash())
        , fColorSpaceTransferFnHash(colorSpace->transferFnHash())
        , fColorType(static_cast<uint32_t>(colorType))
        , fSubset(subset), fScale(scale), fSurfaceProps(surfaceProps) {
        static const size_t keySize = sizeof(fColorSpaceXYZHash) + sizeof(fColorSpaceTransferFnHash)
                                    + sizeof(fColorType) + sizeof(fSubset)
                                    + sizeof(fScale) + sizeof(fSurfaceProps);
        SkASSERT(sizeof(uint32_t) * (&fEndOfStruct - &fColorSpaceXYZHash) == keySize);
        this->init(&gImageFromPictureKeyNamespaceLabel, SkPicturePriv::MakeSharedID(pictureID), keySize);
    }
private:
    uint32_t fColorSpaceXYZHash, fColorSpaceTransferFnHash, fColorType;
    SkRect fSubset;
    SkSize fScale;
    SkSurfaceProps fSurfaceProps;
    SkDEBUGCODE(uint32_t fEndOfStruct;)
};

struct ImageFromPictureRec : public SkResourceCache::Rec {
    ImageFromPictureRec(const ImageFromPictureKey& key, sk_sp<SkImage> image)
        : fKey(key), fImage(std::move(image)) {}
    ImageFromPictureKey fKey;
    sk_sp<SkImage> fImage;
    const Key& getKey() const override { return fKey; }
    size_t bytesUsed() const override { return sizeof(fKey) + (size_t)fImage->width() * fImage->height() * 4; }
    const char* getCategory() const override { return "bitmap-shader"; }
    SkDiscardableMemory* diagnostic_only_getDiscardable() const override { return nullptr; }
    static bool Visitor(const SkResourceCache::Rec& baseRec, void* ctx) {
        *reinterpret_cast<sk_sp<SkImage>*>(ctx) = static_cast<const ImageFromPictureRec&>(baseRec).fImage;
        return true;
    }
};
}  // namespace

SkPictureShader::SkPictureShader(sk_sp<SkPicture> picture, SkTileMode tmx, SkTileMode tmy,
                                 SkFilterMode filter, const SkRect* tile)
        : fPicture(std::move(picture)), fTile(tile ? *tile : fPicture->cullRect())
        , fTmx(tmx), fTmy(tmy), fFilter(filter) {}

sk_sp<SkShader> SkPictureShader::Make(sk_sp<SkPicture> picture, SkTileMode tmx, SkTileMode tmy,
                                      SkFilterMode filter, const SkMatrix* lm, const SkRect* tile) {
    SkRect cull = picture ? picture->cullRect() : SkRect::MakeEmpty();
    SkRect tileRect = tile ? *tile : SkRect::MakeEmpty();
    if (skia_rs_picture_shader_should_be_empty(picture != nullptr, to_rect(cull),
                                               tile != nullptr, to_rect(tileRect))) {
        return SkShaders::Empty();
    }
    return SkLocalMatrixShader::MakeWrapped<SkPictureShader>(lm, std::move(picture), tmx, tmy, filter, tile);
}

sk_sp<SkFlattenable> SkPictureShader::CreateProc(SkReadBuffer& buffer) {
    SkMatrix lm;
    if (buffer.isVersionLT(SkPicturePriv::Version::kNoShaderLocalMatrix)) buffer.readMatrix(&lm);
    auto tmx = buffer.read32LE(SkTileMode::kLastTileMode);
    auto tmy = buffer.read32LE(SkTileMode::kLastTileMode);
    SkRect tile = buffer.readRect();
    sk_sp<SkPicture> picture;
    SkFilterMode filter = SkFilterMode::kNearest;
    if (buffer.isVersionLT(SkPicturePriv::kNoFilterQualityShaders_Version)) {
        if (buffer.isVersionLT(SkPicturePriv::kPictureShaderFilterParam_Version)) {
            if (buffer.readBool()) picture = SkPicturePriv::MakeFromBuffer(buffer);
        } else {
            unsigned legacyFilter = buffer.read32();
            if (legacyFilter <= (unsigned)SkFilterMode::kLast) filter = (SkFilterMode)legacyFilter;
            picture = SkPicturePriv::MakeFromBuffer(buffer);
        }
    } else {
        filter = buffer.read32LE(SkFilterMode::kLast);
        picture = SkPicturePriv::MakeFromBuffer(buffer);
    }
    return SkPictureShader::Make(picture, tmx, tmy, filter, &lm, &tile);
}

void SkPictureShader::flatten(SkWriteBuffer& buffer) const {
    buffer.write32((unsigned)fTmx);
    buffer.write32((unsigned)fTmy);
    buffer.writeRect(fTile);
    buffer.write32((unsigned)fFilter);
    SkPicturePriv::Flatten(fPicture, buffer);
}

SkPictureShader::CachedImageInfo SkPictureShader::CachedImageInfo::Make(
        const SkRect& bounds, const SkMatrix& totalM, SkColorType dstColorType,
        SkColorSpace* dstColorSpace, const int maxTextureSize, const SkSurfaceProps& propsIn) {
    SkSurfaceProps props = propsIn.cloneWithPixelGeometry(kUnknown_SkPixelGeometry);
    PictureCachedImageParams params;
    skia_rs_picture_shader_cached_image_info(
            to_rect(bounds), as_mat(&totalM), static_cast<int32_t>(dstColorType), maxTextureSize, &params);
    if (!params.success) return {false, {}, {}, {}, {}};
    auto imgCS = dstColorSpace ? sk_ref_sp(dstColorSpace) : SkColorSpace::MakeSRGB();
    return {true, params.tile_scale, params.matrix_for_draw,
            SkImageInfo::Make(params.tile_size, static_cast<SkColorType>(params.img_color_type),
                              kPremul_SkAlphaType, imgCS), props};
}

sk_sp<SkImage> SkPictureShader::CachedImageInfo::makeImage(sk_sp<SkSurface> surf,
                                                           const SkPicture* pict) const {
    if (!surf) return nullptr;
    auto canvas = surf->getCanvas();
    canvas->concat(matrixForDraw);
    canvas->drawPicture(pict);
    return surf->makeTemporaryImage();
}

sk_sp<SkShader> SkPictureShader::rasterShader(const SkMatrix& totalM, SkColorType dstColorType,
                                              SkColorSpace* dstColorSpace,
                                              const SkSurfaceProps& propsIn) const {
    CachedImageInfo info = CachedImageInfo::Make(fTile, totalM, dstColorType, dstColorSpace, 0, propsIn);
    if (!info.success) return nullptr;
    ImageFromPictureKey key(info.imageInfo.colorSpace(), info.imageInfo.colorType(),
                            fPicture->uniqueID(), fTile, info.tileScale, info.props);
    sk_sp<SkImage> image;
    if (!SkResourceCache::Find(key, ImageFromPictureRec::Visitor, &image)) {
        image = info.makeImage(SkSurfaces::Raster(info.imageInfo, &info.props), fPicture.get());
        if (!image) return nullptr;
        SkResourceCache::Add(new ImageFromPictureRec(key, image));
        SkPicturePriv::AddedToCache(fPicture.get());
    }
    SkMatrix lm;
    skia_rs_picture_shader_tile_local_matrix(to_size(info.tileScale), as_mat(&lm));
    return image->makeShader(fTmx, fTmy, SkSamplingOptions(fFilter), &lm);
}

bool SkPictureShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    auto& bitmapShader = *rec.fAlloc->make<sk_sp<SkShader>>();
    bitmapShader = this->rasterShader(mRec.totalMatrix(), rec.fDstColorType, rec.fDstCS, rec.fSurfaceProps);
    return bitmapShader ? as_SB(bitmapShader)->appendStages(rec, mRec) : false;
}

#ifdef SK_ENABLE_LEGACY_SHADERCONTEXT
SkShaderBase::Context* SkPictureShader::onMakeContext(const ContextRec& rec, SkArenaAlloc* alloc) const {
    auto bitmapShader = this->rasterShader(rec.fMatrixRec.totalMatrix(), rec.fDstColorType,
                                           rec.fDstColorSpace, rec.fProps);
    return bitmapShader ? as_SB(bitmapShader)->makeContext(rec, alloc) : nullptr;
}
#endif

// ============================================================================
// SkPerlinNoiseShaderImpl
// ============================================================================

SkPerlinNoiseShader::SkPerlinNoiseShader(SkPerlinNoiseShaderType type, SkScalar baseFrequencyX,
                                         SkScalar baseFrequencyY, int numOctaves, SkScalar seed,
                                         const SkISize* tileSize)
        : fType(type), fBaseFrequencyX(baseFrequencyX), fBaseFrequencyY(baseFrequencyY)
        , fNumOctaves(numOctaves > kMaxOctaves ? kMaxOctaves : numOctaves), fSeed(seed)
        , fTileSize(tileSize ? *tileSize : SkISize::Make(0, 0)), fStitchTiles(!fTileSize.isEmpty()) {
    SkASSERT(numOctaves >= 0 && numOctaves <= kMaxOctaves && fBaseFrequencyX >= 0 && fBaseFrequencyY >= 0);
    static_assert(SkPerlinNoiseShader::kBlockSize == 256);
}

sk_sp<SkFlattenable> SkPerlinNoiseShader::CreateProc(SkReadBuffer& buffer) {
    SkPerlinNoiseShaderType type = buffer.read32LE(SkPerlinNoiseShaderType::kLast);
    SkScalar freqX = buffer.readScalar(), freqY = buffer.readScalar();
    int octaves = buffer.read32LE<int>(kMaxOctaves);
    SkScalar seed = buffer.readScalar();
    SkISize tileSize = {buffer.readInt(), buffer.readInt()};
    switch (type) {
        case SkPerlinNoiseShaderType::kFractalNoise:
            return SkShaders::MakeFractalNoise(freqX, freqY, octaves, seed, &tileSize);
        case SkPerlinNoiseShaderType::kTurbulence:
            return SkShaders::MakeTurbulence(freqX, freqY, octaves, seed, &tileSize);
        default:
            buffer.validate(false);
            return nullptr;
    }
}

void SkPerlinNoiseShader::flatten(SkWriteBuffer& buffer) const {
    buffer.writeInt((int)fType);
    buffer.writeScalar(fBaseFrequencyX);
    buffer.writeScalar(fBaseFrequencyY);
    buffer.writeInt(fNumOctaves);
    buffer.writeScalar(fSeed);
    buffer.writeInt(fTileSize.fWidth);
    buffer.writeInt(fTileSize.fHeight);
}

bool SkPerlinNoiseShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    if (!mRec.apply(rec).has_value()) return false;
    fInitPaintingDataOnce([&] {
        auto pd = std::make_unique<PaintingData>(SkISize::Make(0, 0), 0.0f, 0.0f, 0.0f);
        PaintingDataTables t;
        skia_rs_perlin_compute_painting_data(to_isize(fTileSize), fSeed, fBaseFrequencyX, fBaseFrequencyY, &t);
        pd->fSeed = t.seed;
        std::memcpy(pd->fLatticeSelector, t.lattice_selector, sizeof(pd->fLatticeSelector));
        std::memcpy(pd->fNoise, t.noise, sizeof(pd->fNoise));
        pd->fTileSize = t.tile_size;
        pd->fBaseFrequency = {t.base_frequency_x, t.base_frequency_y};
        pd->fStitchDataInit.fWidth = t.stitch_data_init.width;
        pd->fStitchDataInit.fWrapX = t.stitch_data_init.wrap_x;
        pd->fStitchDataInit.fHeight = t.stitch_data_init.height;
        pd->fStitchDataInit.fWrapY = t.stitch_data_init.wrap_y;
        const_cast<SkPerlinNoiseShader*>(this)->fPaintingData = std::move(pd);
    });
    auto* ctx = rec.fAlloc->make<SkRasterPipelineContexts::PerlinNoiseCtx>();
    ctx->noiseType = fType;
    ctx->baseFrequencyX = fPaintingData->fBaseFrequency.fX;
    ctx->baseFrequencyY = fPaintingData->fBaseFrequency.fY;
    ctx->stitchDataInX = fPaintingData->fStitchDataInit.fWidth;
    ctx->stitchDataInY = fPaintingData->fStitchDataInit.fHeight;
    ctx->stitching = fStitchTiles;
    ctx->numOctaves = fNumOctaves;
    ctx->latticeSelector = fPaintingData->fLatticeSelector;
    ctx->noiseData = &fPaintingData->fNoise[0][0][0];
    rec.fPipeline->append(SkRasterPipelineOp::perlin_noise, ctx);
    return true;
}

void SkRegisterPerlinNoiseShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkPerlinNoiseShader);
    SkFlattenable::Register("SkPerlinNoiseShaderImpl", SkPerlinNoiseShader::CreateProc);
}

namespace SkShaders {
static sk_sp<SkShader> make_perlin(SkPerlinNoiseShaderType type, SkScalar fx, SkScalar fy,
                                   int octaves, SkScalar seed, const SkISize* tileSize) {
    switch (skia_rs_perlin_classify(static_cast<int32_t>(type), fx, fy, octaves, seed, as_isize(tileSize))) {
        case PerlinNoiseAction_ReturnNull: return nullptr;
        case PerlinNoiseAction_ReturnFractalZeroOctaves:
            return Color(SkColor4f{0.5f, 0.5f, 0.5f, 0.5f}, nullptr);
        case PerlinNoiseAction_ReturnTurbulenceZeroOctaves:
            return Color(SkColors::kTransparent, nullptr);
        default:
            return sk_sp<SkShader>(new SkPerlinNoiseShader(type, fx, fy, octaves, seed, tileSize));
    }
}
sk_sp<SkShader> MakeFractalNoise(SkScalar fx, SkScalar fy, int octaves, SkScalar seed, const SkISize* ts) {
    return make_perlin(SkPerlinNoiseShaderType::kFractalNoise, fx, fy, octaves, seed, ts);
}
sk_sp<SkShader> MakeTurbulence(SkScalar fx, SkScalar fy, int octaves, SkScalar seed, const SkISize* ts) {
    return make_perlin(SkPerlinNoiseShaderType::kTurbulence, fx, fy, octaves, seed, ts);
}
}  // namespace SkShaders

// ============================================================================
// SkGainmapShader
// ============================================================================

static constexpr char gGainmapSKSL[] =
        "uniform shader base;"
        "uniform shader gainmap;"
        "uniform half4 logRatioMin;"
        "uniform half4 logRatioMax;"
        "uniform half4 gainmapGamma;"
        "uniform half4 epsilonBase;"
        "uniform half4 epsilonOther;"
        "uniform half W;"
        "uniform int gainmapIsAlpha;"
        "uniform int gainmapIsRed;"
        "uniform int singleChannel;"
        "uniform int noGamma;"
        "uniform int isApple;"
        "uniform half appleG;"
        "uniform half appleH;"
        "half4 main(float2 coord) {"
            "half4 S = base.eval(coord);"
            "half4 G = gainmap.eval(coord);"
            "if (gainmapIsAlpha == 1) { G = half4(G.a, G.a, G.a, 1.0); }"
            "if (gainmapIsRed == 1) { G = half4(G.r, G.r, G.r, 1.0); }"
            "if (singleChannel == 1) {"
                "half L;"
                "if (isApple == 1) { L = pow(G.r, appleG); L = log(1.0 + (appleH - 1.0) * pow(G.r, appleG)); }"
                "else if (noGamma == 1) { L = mix(logRatioMin.r, logRatioMax.r, G.r); }"
                "else { L = mix(logRatioMin.r, logRatioMax.r, pow(G.r, gainmapGamma.r)); }"
                "half3 H = (S.rgb + epsilonBase.rgb) * exp(L * W) - epsilonOther.rgb;"
                "return half4(H.r, H.g, H.b, S.a);"
            "} else {"
                "half3 L;"
                "if (isApple == 1) { L = pow(G.rgb, half3(appleG)); L = log(half3(1.0) + (appleH - 1.0) * L); }"
                "else if (noGamma == 1) { L = mix(logRatioMin.rgb, logRatioMax.rgb, G.rgb); }"
                "else { L = mix(logRatioMin.rgb, logRatioMax.rgb, pow(G.rgb, gainmapGamma.rgb)); }"
                "half3 H = (S.rgb + epsilonBase.rgb) * exp(L * W) - epsilonOther.rgb;"
                "return half4(H.r, H.g, H.b, S.a);"
            "}"
        "}";

static sk_sp<SkRuntimeEffect> gainmap_apply_effect() {
    static const SkRuntimeEffect* effect =
            SkRuntimeEffect::MakeForShader(SkString(gGainmapSKSL), {}).effect.release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

sk_sp<SkShader> SkGainmapShader::Make(const sk_sp<const SkImage>& baseImage, const SkRect& baseRect,
                                      const SkSamplingOptions& baseSamplingOptions,
                                      const sk_sp<const SkImage>& gainmapImage, const SkRect& gainmapRect,
                                      const SkSamplingOptions& gainmapSamplingOptions,
                                      const SkGainmapInfo& gainmapInfo, const SkRect& dstRect,
                                      float dstHdrRatio, sk_sp<SkColorSpace>) {
    return Make(baseImage, baseRect, baseSamplingOptions, gainmapImage, gainmapRect,
                gainmapSamplingOptions, gainmapInfo, dstRect, dstHdrRatio);
}

sk_sp<SkShader> SkGainmapShader::Make(const sk_sp<const SkImage>& baseImage, const SkRect& baseRect,
                                      const SkSamplingOptions& baseSamplingOptions,
                                      const sk_sp<const SkImage>& gainmapImage, const SkRect& gainmapRect,
                                      const SkSamplingOptions& gainmapSamplingOptions,
                                      const SkGainmapInfo& gainmapInfo, const SkRect& dstRect,
                                      float dstHdrRatio) {
    auto baseCS = baseImage->colorSpace() ? baseImage->refColorSpace() : SkColorSpace::MakeSRGB();
    auto mathCS = gainmapInfo.fGainmapMathColorSpace
                          ? gainmapInfo.fGainmapMathColorSpace->makeLinearGamma()
                          : baseCS->makeLinearGamma();
    GainmapInfoInput infoIn{
            gainmapInfo.fGainmapRatioMin, gainmapInfo.fGainmapRatioMax, gainmapInfo.fGainmapGamma,
            gainmapInfo.fEpsilonSdr, gainmapInfo.fEpsilonHdr,
            gainmapInfo.fDisplayRatioSdr, gainmapInfo.fDisplayRatioHdr,
            static_cast<int32_t>(gainmapInfo.fBaseImageType),
            static_cast<int32_t>(gainmapInfo.fType)};
    GainmapUniforms u;
    skia_rs_gainmap_compute_uniforms(
            to_rect(baseRect), to_rect(gainmapRect), to_rect(dstRect),
            static_cast<int32_t>(gainmapImage->colorType()), &infoIn, dstHdrRatio, &u);
    if (u.weight == 0.f) {
        return baseImage->makeShader(baseSamplingOptions, &u.base_rect_to_dst);
    }
    SkRuntimeShaderBuilder builder(gainmap_apply_effect());
    builder.child("base") = baseImage->makeShader(baseSamplingOptions, &u.base_rect_to_dst);
    builder.child("gainmap") = gainmapImage->makeRawShader(gainmapSamplingOptions, &u.gainmap_rect_to_dst);
    builder.uniform("logRatioMin") = u.log_ratio_min;
    builder.uniform("logRatioMax") = u.log_ratio_max;
    builder.uniform("gainmapGamma") = u.gainmap_gamma;
    builder.uniform("epsilonBase") = u.epsilon_base;
    builder.uniform("epsilonOther") = u.epsilon_other;
    builder.uniform("noGamma") = u.no_gamma;
    builder.uniform("singleChannel") = u.single_channel;
    builder.uniform("gainmapIsAlpha") = u.gainmap_is_alpha;
    builder.uniform("gainmapIsRed") = u.gainmap_is_red;
    builder.uniform("W") = u.weight;
    builder.uniform("isApple") = u.is_apple;
    builder.uniform("appleG") = u.apple_g;
    builder.uniform("appleH") = u.apple_h;
    sk_sp<SkShader> s = builder.makeShader();
    SkASSERT(s);
    return s->makeWithWorkingColorSpace(mathCS);
}
