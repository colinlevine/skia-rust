/*
 * Safe Rust bridge for:
 *   src/shaders/gradients/SkGradientBaseShader.cpp, SkLinearGradient.cpp,
 *   SkRadialGradient.cpp, SkSweepGradient.cpp, SkConicalGradient.cpp
 * (Phase 1 Layer 4.1 skia-rs-shaders, GN target :skia).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkFlattenable.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkGradient.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkWriteBuffer.h"
#include "src/rust_bridge/gen/skia_rs_shaders.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/gradients/SkConicalGradient.h"
#include "src/shaders/gradients/SkGradientBaseShader.h"
#include "src/shaders/gradients/SkLinearGradient.h"
#include "src/shaders/gradients/SkRadialGradient.h"
#include "src/shaders/gradients/SkSweepGradient.h"

#include <algorithm>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <utility>

using namespace skia_private;

struct ConicalCreateResult {
    bool valid;
    SkConicalGradient::Type conical_type;
    SkMatrix gradient_matrix;
    SkConicalGradient::FocalData focal_data;
};
struct ConicalFocalStagePlan {
    float p0, p1;
    int32_t focal_op;
    bool mask_degenerates, negate_x, compensate_focal, unswap, apply_post_mask;
};

static_assert(sizeof(SkGradient::Interpolation) == sizeof(GradientInterpolation));
static_assert(sizeof(SkConicalGradient::FocalData) == 12);
static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkColor4f) == sizeof(Color4f));
static_assert(sizeof(SkPMColor4f) == sizeof(Color4f));

namespace {
inline Matrix* as_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
#define SKIA_RS_U_SkiaRsPoint_anonymous_to_pt_SkPoint_2be6dd
inline SkiaRsPoint to_pt(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
inline Color4f to_c4f(SkPMColor4f c) { return std::bit_cast<Color4f>(c); }
inline SkColor4f from_c4f(Color4f c) { return std::bit_cast<SkColor4f>(c); }
inline const Color4f* as_c4f(const SkColor4f* c) { return reinterpret_cast<const Color4f*>(c); }
inline const Color4f* as_c4f(const SkPMColor4f* c) { return reinterpret_cast<const Color4f*>(c); }
inline Color4f* as_c4f(SkColor4f* c) { return reinterpret_cast<Color4f*>(c); }
inline Color4f* as_c4f(SkPMColor4f* c) { return reinterpret_cast<Color4f*>(c); }
inline GradientInterpolation to_interp(const SkGradient::Interpolation& i) {
    return std::bit_cast<GradientInterpolation>(i);
}
inline SkGradient::Interpolation from_interp(GradientInterpolation i) {
    return std::bit_cast<SkGradient::Interpolation>(i);
}
inline FocalData* as_focal(SkConicalGradient::FocalData* f) { return reinterpret_cast<FocalData*>(f); }
inline const FocalData* as_focal(const SkConicalGradient::FocalData* f) { return reinterpret_cast<const FocalData*>(f); }

static std::optional<SkGradient> unflatten_grad(SkReadBuffer& buffer, SkGradientScope& scope,
                                                SkMatrix& legacyLM, SkMatrix** lmPtr) {
    auto grad = scope.unflatten(buffer, &legacyLM);
    if (grad && !legacyLM.isIdentity()) *lmPtr = &legacyLM;
    return grad;
}
}  // namespace

// ============================================================================
// SkGradientBaseShader
// ============================================================================

void SkGradientBaseShader::flatten(SkWriteBuffer& buffer) const {
    sk_sp<SkData> csData = fColorSpace ? fColorSpace->serialize() : nullptr;
    buffer.writeUInt(skia_rs_gradient_pack_flags(
            fPositions != nullptr, csData != nullptr,
            static_cast<uint32_t>(fTileMode), to_interp(fInterpolation)));
    size_t start = 0, colorCount = 0;
    skia_rs_gradient_serialization_slice(
            fColorCount, fFirstStopIsImplicit, fLastStopIsImplicit, &start, &colorCount);
    buffer.writeColor4fArray({fColors + start, colorCount});
    if (csData) buffer.writeDataAsByteArray(csData.get());
    if (fPositions) buffer.writeScalarArray({fPositions + start, colorCount});
}

template <int N, typename T, bool MEM_MOVE>
static bool validate_array(SkReadBuffer& buffer, size_t count, STArray<N, T, MEM_MOVE>* array) {
    if (!buffer.validateCanReadN<T>(count)) return false;
    array->resize_back(count);
    return true;
}

std::optional<SkGradient> SkGradientScope::unflatten(SkReadBuffer& buffer, SkMatrix* legacyLocalMatrix) {
    UnpackedGradientFlags u = skia_rs_gradient_unpack_flags(buffer.readUInt());
    const size_t count = buffer.getArrayCount();
    if (!(validate_array(buffer, count, &fColorStorage) &&
          buffer.readColor4fArray({fColorStorage.data(), count}))) {
        return {};
    }
    sk_sp<SkColorSpace> colorSpace;
    if (u.has_color_space) {
        if (auto data = buffer.readByteArrayAsData()) {
            colorSpace = SkColorSpace::Deserialize(data->data(), data->size());
        }
    }
    SkSpan<const float> pos;
    if (u.has_positions) {
        if (!(validate_array(buffer, count, &fPositionStorage) &&
              buffer.readScalarArray({fPositionStorage.data(), count}))) {
            return {};
        }
        pos = {fPositionStorage.begin(), count};
    }
    if (u.has_legacy_local_matrix) {
        SkASSERT(buffer.isVersionLT(SkPicturePriv::Version::kNoShaderLocalMatrix));
        buffer.readMatrix(legacyLocalMatrix);
    } else {
        *legacyLocalMatrix = SkMatrix::I();
    }
    if (!buffer.isValid()) return {};
    return SkGradient({{fColorStorage.begin(), count}, pos,
                       static_cast<SkTileMode>(u.tile_mode), std::move(colorSpace)},
                      from_interp(u.interpolation));
}

// Non-static to preserve exact symbol parity with SkGradientBaseShader.cpp
sk_sp<SkColorSpace> srgb_if_null(sk_sp<SkColorSpace> cs) {
    return cs ? cs : SkColorSpace::MakeSRGB();
}

SkGradientBaseShader::SkGradientBaseShader(const SkGradient& desc, const SkMatrix& ptsToUnit)
        : fPtsToUnit(ptsToUnit), fColorSpace(srgb_if_null(desc.colors().colorSpace()))
        , fFirstStopIsImplicit(false), fLastStopIsImplicit(false), fColorsAreOpaque(true) {
    auto colors = desc.colors().colors();
    auto pos = desc.colors().positions();
    fPtsToUnit.getType();
    SkASSERT(colors.size() > 1);
    fInterpolation = desc.interpolation();
    SkASSERT((unsigned)desc.colors().tileMode() < kSkTileModeCount);
    fTileMode = desc.colors().tileMode();

    size_t maxStops = skia_rs_gradient_max_stop_count(colors.size(), pos.data(), pos.size());
    size_t storageSize = maxStops * (sizeof(SkColor4f) + (pos.size() > 0 ? sizeof(SkScalar) : 0));
    fColors = reinterpret_cast<SkColor4f*>(fStorage.reset(storageSize));
    fPositions = pos.size() > 0 ? reinterpret_cast<float*>(fColors + maxStops) : nullptr;

    PreparedStopsMeta meta;
    skia_rs_gradient_prepare_stops(as_c4f(colors.data()), colors.size(), pos.data(), pos.size(),
                                   static_cast<int32_t>(fTileMode), as_c4f(fColors), fPositions, &meta);
    fColorCount = meta.color_count;
    fFirstStopIsImplicit = meta.first_stop_is_implicit;
    fLastStopIsImplicit = meta.last_stop_is_implicit;
    fColorsAreOpaque = meta.colors_are_opaque;
    if (!meta.has_positions) fPositions = nullptr;
}

SkGradientBaseShader::~SkGradientBaseShader() {}

void SkGradientBaseShader::AppendGradientFillStages(SkRasterPipeline* p, SkArenaAlloc* alloc,
                                                    const SkPMColor4f* pmColors,
                                                    const SkScalar* positions, int count) {
    if (count == 2 && !positions) {
        auto ctx = alloc->make<SkRasterPipelineContexts::EvenlySpaced2StopGradientCtx>();
        skia_rs_gradient_compute_2_stop(to_c4f(pmColors[0]), to_c4f(pmColors[1]), ctx->factor, ctx->bias);
        p->append(SkRasterPipelineOp::evenly_spaced_2_stop_gradient, ctx);
        return;
    }
    auto* ctx = alloc->make<SkRasterPipelineContexts::GradientCtx>();
    const size_t fbFloats = std::max(count + 1, 8);
    const size_t tsCap = count + 1;
    using SkRasterPipelineContexts::kRGBAChannels;
    float* buf = alloc->makeArray<float>(2 * kRGBAChannels * fbFloats + tsCap);
    for (size_t i = 0; i < kRGBAChannels; i++) {
        ctx->factors[i] = buf; buf += fbFloats;
        ctx->biases[i]  = buf; buf += fbFloats;
    }
    if (!positions) {
        ctx->stopCount = skia_rs_gradient_fill_evenly_spaced(
                as_c4f(pmColors), static_cast<size_t>(count),
                ctx->factors[0], ctx->factors[1], ctx->factors[2], ctx->factors[3],
                ctx->biases[0], ctx->biases[1], ctx->biases[2], ctx->biases[3], fbFloats);
        p->append(SkRasterPipelineOp::evenly_spaced_gradient, ctx);
        return;
    }
    ctx->ts = buf;
    ctx->stopCount = skia_rs_gradient_fill_arbitrary(
            as_c4f(pmColors), positions, static_cast<size_t>(count),
            ctx->factors[0], ctx->factors[1], ctx->factors[2], ctx->factors[3],
            ctx->biases[0], ctx->biases[1], ctx->biases[2], ctx->biases[3],
            ctx->ts, fbFloats, tsCap);
    p->append(SkRasterPipelineOp::gradient, ctx);
}

void SkGradientBaseShader::AppendInterpolatedToDstStages(SkRasterPipeline* p, SkArenaAlloc* alloc,
                                                         bool colorsAreOpaque,
                                                         const Interpolation& interpolation,
                                                         const SkColorSpace* intermediateColorSpace,
                                                         const SkColorSpace* dstColorSpace) {
    auto plan = skia_rs_gradient_plan_interpolated_to_dst(colorsAreOpaque, to_interp(interpolation));
    if (plan.unpremul == PostInterpUnpremul_Unpremul) p->append(SkRasterPipelineOp::unpremul);
    else if (plan.unpremul == PostInterpUnpremul_UnpremulPolar) p->append(SkRasterPipelineOp::unpremul_polar);

    switch (plan.color_op) {
        case PostInterpColorOp_LabToXyz:
            p->append(SkRasterPipelineOp::css_lab_to_xyz); break;
        case PostInterpColorOp_OKLabToLinearSrgb:
            p->append(SkRasterPipelineOp::css_oklab_to_linear_srgb); break;
        case PostInterpColorOp_OKLabGamutMapToLinearSrgb:
            p->append(SkRasterPipelineOp::css_oklab_gamut_map_to_linear_srgb); break;
        case PostInterpColorOp_LchToLabToXyz:
            p->append(SkRasterPipelineOp::css_hcl_to_lab);
            p->append(SkRasterPipelineOp::css_lab_to_xyz); break;
        case PostInterpColorOp_OKLchToLabToLinearSrgb:
            p->append(SkRasterPipelineOp::css_hcl_to_lab);
            p->append(SkRasterPipelineOp::css_oklab_to_linear_srgb); break;
        case PostInterpColorOp_OKLchGamutMapToLabToLinearSrgb:
            p->append(SkRasterPipelineOp::css_hcl_to_lab);
            p->append(SkRasterPipelineOp::css_oklab_gamut_map_to_linear_srgb); break;
        case PostInterpColorOp_HslToSrgb:
            p->append(SkRasterPipelineOp::css_hsl_to_srgb); break;
        case PostInterpColorOp_HwbToSrgb:
            p->append(SkRasterPipelineOp::css_hwb_to_srgb); break;
        default: break;
    }
    if (!dstColorSpace) dstColorSpace = sk_srgb_singleton();
    alloc->make<SkColorSpaceXformSteps>(
                 intermediateColorSpace, static_cast<SkAlphaType>(plan.intermediate_alpha_type),
                 dstColorSpace, static_cast<SkAlphaType>(plan.dst_alpha_type))
            ->apply(p);
}

bool SkGradientBaseShader::appendStages(const SkStageRec& rec, const SkShaders::MatrixRec& mRec) const {
    SkRasterPipeline* p = rec.fPipeline;
    SkArenaAlloc* alloc = rec.fAlloc;
    SkRasterPipelineContexts::DecalTileCtx* decal_ctx = nullptr;
    if (!mRec.apply(rec, fPtsToUnit).has_value()) return false;

    SkRasterPipeline_<256> postPipeline;
    this->appendGradientStages(alloc, p, &postPipeline);
    switch (fTileMode) {
        case SkTileMode::kMirror: p->append(SkRasterPipelineOp::mirror_x_1); break;
        case SkTileMode::kRepeat: p->append(SkRasterPipelineOp::repeat_x_1); break;
        case SkTileMode::kDecal:
            decal_ctx = alloc->make<SkRasterPipelineContexts::DecalTileCtx>();
            decal_ctx->limit_x = skia_rs_gradient_decal_limit_x();
            p->append(SkRasterPipelineOp::decal_x, decal_ctx);
            [[fallthrough]];
        case SkTileMode::kClamp:
            if (!fPositions) p->append(SkRasterPipelineOp::clamp_x_1);
            break;
    }
    SkColor4fXformer xformed(this, rec.fDstCS);
    AppendGradientFillStages(p, alloc, xformed.fColors.begin(), xformed.fPositions, xformed.fColors.size());
    AppendInterpolatedToDstStages(p, alloc, fColorsAreOpaque, fInterpolation,
                                  xformed.fIntermediateColorSpace.get(), rec.fDstCS);
    if (decal_ctx) p->append(SkRasterPipelineOp::check_decal_mask, decal_ctx);
    p->extend(postPipeline);
    return true;
}

bool SkGradientBaseShader::isOpaque() const {
    return skia_rs_gradient_is_opaque(fColorsAreOpaque, static_cast<int32_t>(this->getTileMode()));
}

bool SkGradientBaseShader::onAsLuminanceColor(SkColor4f* lum) const {
    *lum = from_c4f(skia_rs_gradient_luminance_color(as_c4f(fColors), fColorCount));
    return true;
}

static sk_sp<SkColorSpace> intermediate_color_space(SkGradient::Interpolation::ColorSpace cs,
                                                    SkColorSpace* dst) {
    switch (skia_rs_gradient_intermediate_cs_kind(static_cast<uint8_t>(cs))) {
        case IntermediateColorSpaceKind_Destination: return sk_ref_sp(dst);
        case IntermediateColorSpaceKind_SRGBLinear:  return SkColorSpace::MakeSRGBLinear();
        case IntermediateColorSpaceKind_SRGB:        return SkColorSpace::MakeSRGB();
        case IntermediateColorSpaceKind_LinearXYZ:   return SkColorSpace::MakeRGB(SkNamedTransferFn::kLinear, SkNamedGamut::kXYZ);
        case IntermediateColorSpaceKind_DisplayP3:   return SkColorSpace::MakeRGB(SkNamedTransferFn::kSRGB, SkNamedGamut::kDisplayP3);
        case IntermediateColorSpaceKind_Rec2020:     return SkColorSpace::MakeRGB(SkNamedTransferFn::kRec2020, SkNamedGamut::kRec2020);
        case IntermediateColorSpaceKind_ProphotoRGB: {
            static SkOnce once;
            static skcms_Matrix3x3 m;
            once([] { SkNamedPrimaries::kProPhotoRGB.toXYZD50(&m); });
            return SkColorSpace::MakeRGB(SkNamedTransferFn::kProPhotoRGB, m);
        }
        case IntermediateColorSpaceKind_A98RGB:      return SkColorSpace::MakeRGB(SkNamedTransferFn::kA98RGB, SkNamedGamut::kAdobeRGB);
        default: SkUNREACHABLE;
    }
}

SkColor4fXformer::SkColor4fXformer(const SkGradientBaseShader* shader, SkColorSpace* dst,
                                   bool forceExplicitPositions) {
    size_t colorCount = shader->colors().size();
    const auto& interp = shader->interpolation();
    fPositions = shader->positions().data();
    fIntermediateColorSpace = intermediate_color_space(interp.fColorSpace, dst);

    auto info = SkImageInfo::Make(colorCount, 1, kRGBA_F32_SkColorType, kUnpremul_SkAlphaType);
    ColorStorage convertedColors;
    convertedColors.reset(colorCount);
    SkAssertResult(SkConvertPixels(info.makeColorSpace(fIntermediateColorSpace),
                                   convertedColors.begin(), info.minRowBytes(),
                                   info.makeColorSpace(shader->colorSpace()),
                                   shader->colors().data(), info.minRowBytes()));

    size_t maxOut = colorCount * 2;
    fColors.reset(maxOut);
    fPositionStorage.reset(maxOut);
    auto res = skia_rs_gradient_xform_colors(
            as_c4f(convertedColors.data()), colorCount, shader->positions().data(),
            to_interp(interp), shader->firstStopIsImplicit(), shader->lastStopIsImplicit(),
            forceExplicitPositions, as_c4f(fColors.data()), fPositionStorage.data(), maxOut);
    fColors.resize(res.out_count);
    if (res.has_out_positions) {
        fPositionStorage.resize(res.out_count);
        fPositions = fPositionStorage.data();
    } else {
        fPositionStorage.clear();
    }
}

void SkGradientBaseShader::commonAsAGradient(GradientInfo* info) const {
    if (!info) return;
    const int colorCount = SkToInt(fColorCount);
    if (info->fColorCount >= colorCount) {
        if (info->fColors) {
            for (int i = 0; i < colorCount; ++i) info->fColors[i] = fColors[i];
        }
        if (info->fColorOffsets) {
            for (int i = 0; i < colorCount; ++i) info->fColorOffsets[i] = this->getPos(i);
        }
    }
    info->fColorCount = colorCount;
    info->fTileMode = fTileMode;
    info->fPremulInterp = this->interpolateInPremul();
}

bool SkGradientBaseShader::ValidGradient(SkSpan<const SkColor4f> colors, SkTileMode tileMode,
                                         const Interpolation& interpolation) {
    return skia_rs_gradient_valid(colors.data() != nullptr, colors.size(),
                                  static_cast<uint32_t>(tileMode), to_interp(interpolation));
}

sk_sp<SkShader> SkGradientBaseShader::MakeDegenerateGradient(const SkGradient::Colors& c) {
    auto res = skia_rs_gradient_classify_degenerate(
            as_c4f(c.colors().data()), c.colors().size(),
            c.positions().data(), c.positions().size(), static_cast<int32_t>(c.tileMode()));
    switch (res.kind) {
        case 1: return SkShaders::Empty();
        case 2: return SkShaders::Color(from_c4f(res.color), c.colorSpace());
        default: SkDEBUGFAIL("Should not be reached"); return nullptr;
    }
}

// ============================================================================
// SkLinearGradient
// ============================================================================

static SkMatrix pts_to_unit_matrix(const SkPoint pts[2]) {
    SkMatrix m;
    skia_rs_linear_gradient_unit_matrix(to_pt(pts[0]), to_pt(pts[1]), as_mat(&m));
    return m;
}

SkLinearGradient::SkLinearGradient(const SkPoint pts[2], const SkGradient& desc)
        : SkGradientBaseShader(desc, pts_to_unit_matrix(pts)), fStart(pts[0]), fEnd(pts[1]) {}

sk_sp<SkFlattenable> SkLinearGradient::CreateProc(SkReadBuffer& buffer) {
    SkGradientScope scope;
    SkMatrix legacyLM, *lmPtr = nullptr;
    auto grad = unflatten_grad(buffer, scope, legacyLM, &lmPtr);
    if (!grad) return nullptr;
    SkPoint pts[2] = {buffer.readPoint(), buffer.readPoint()};
    return SkShaders::LinearGradient(pts, *grad, lmPtr);
}

void SkLinearGradient::flatten(SkWriteBuffer& buffer) const {
    this->INHERITED::flatten(buffer);
    buffer.writePoint(fStart);
    buffer.writePoint(fEnd);
}

void SkLinearGradient::appendGradientStages(SkArenaAlloc*, SkRasterPipeline*, SkRasterPipeline*) const {}

SkShaderBase::GradientType SkLinearGradient::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    if (info) { commonAsAGradient(info); info->fPoint[0] = fStart; info->fPoint[1] = fEnd; }
    if (localMatrix) *localMatrix = SkMatrix::I();
    return GradientType::kLinear;
}

sk_sp<SkShader> SkShaders::LinearGradient(const SkPoint pts[2], const SkGradient& grad, const SkMatrix* lm) {
    const auto& colors = grad.colors();
    SkPoint p0 = pts ? pts[0] : SkPoint{0, 0}, p1 = pts ? pts[1] : SkPoint{0, 0};
    switch (skia_rs_linear_gradient_classify(
            pts != nullptr, to_pt(p0), to_pt(p1), colors.colors().data() != nullptr,
            colors.colors().size(), static_cast<uint32_t>(colors.tileMode()),
            to_interp(grad.interpolation()), lm != nullptr, !lm || lm->invert(nullptr))) {
        case LinearGradientAction_ReturnNull:        return nullptr;
        case LinearGradientAction_ReturnSingleColor: return SkShaders::Color(colors.colors().front(), colors.colorSpace());
        case LinearGradientAction_ReturnDegenerate:  return SkGradientBaseShader::MakeDegenerateGradient(colors);
        default: return sk_make_sp<SkLinearGradient>(pts, grad)->makeWithLocalMatrix(lm ? *lm : SkMatrix::I());
    }
}

void SkRegisterLinearGradientShaderFlattenable() { SK_REGISTER_FLATTENABLE(SkLinearGradient); }

// ============================================================================
// SkRadialGradient
// ============================================================================

static SkMatrix rad_to_unit_matrix(const SkPoint& center, SkScalar radius) {
    SkMatrix m;
    skia_rs_radial_gradient_unit_matrix(to_pt(center), radius, as_mat(&m));
    return m;
}

SkRadialGradient::SkRadialGradient(const SkPoint& center, SkScalar radius, const SkGradient& desc)
        : SkGradientBaseShader(desc, rad_to_unit_matrix(center, radius)), fCenter(center), fRadius(radius) {}

SkShaderBase::GradientType SkRadialGradient::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    if (info) { commonAsAGradient(info); info->fPoint[0] = fCenter; info->fRadius[0] = fRadius; }
    if (localMatrix) *localMatrix = SkMatrix::I();
    return GradientType::kRadial;
}

sk_sp<SkFlattenable> SkRadialGradient::CreateProc(SkReadBuffer& buffer) {
    SkGradientScope scope;
    SkMatrix legacyLM, *lmPtr = nullptr;
    auto grad = unflatten_grad(buffer, scope, legacyLM, &lmPtr);
    if (!grad) return nullptr;
    const SkPoint center = buffer.readPoint();
    return SkShaders::RadialGradient(center, buffer.readScalar(), *grad, lmPtr);
}

void SkRadialGradient::flatten(SkWriteBuffer& buffer) const {
    this->SkGradientBaseShader::flatten(buffer);
    buffer.writePoint(fCenter);
    buffer.writeScalar(fRadius);
}

void SkRadialGradient::appendGradientStages(SkArenaAlloc*, SkRasterPipeline* p, SkRasterPipeline*) const {
    p->append(SkRasterPipelineOp::xy_to_radius);
}

sk_sp<SkShader> SkShaders::RadialGradient(SkPoint center, float radius, const SkGradient& grad, const SkMatrix* lm) {
    const auto& colors = grad.colors();
    switch (skia_rs_radial_gradient_classify(
            radius, colors.colors().data() != nullptr, colors.colors().size(),
            static_cast<uint32_t>(colors.tileMode()), to_interp(grad.interpolation()),
            lm != nullptr, !lm || lm->invert(nullptr))) {
        case RadialGradientAction_ReturnNull:        return nullptr;
        case RadialGradientAction_ReturnSingleColor: return SkShaders::Color(colors.colors().front(), colors.colorSpace());
        case RadialGradientAction_ReturnDegenerate:  return SkGradientBaseShader::MakeDegenerateGradient(colors);
        default: return sk_make_sp<SkRadialGradient>(center, radius, grad)->makeWithLocalMatrix(lm ? *lm : SkMatrix::I());
    }
}

void SkRegisterRadialGradientShaderFlattenable() { SK_REGISTER_FLATTENABLE(SkRadialGradient); }

// ============================================================================
// SkSweepGradient
// ============================================================================

static SkMatrix sweep_unit_matrix(const SkPoint& center) {
    SkMatrix m;
    skia_rs_sweep_gradient_unit_matrix(to_pt(center), as_mat(&m));
    return m;
}

SkSweepGradient::SkSweepGradient(const SkPoint& center, SkScalar t0, SkScalar t1, const SkGradient& desc)
        : SkGradientBaseShader(desc, sweep_unit_matrix(center)), fCenter(center)
        , fTBias(skia_rs_sweep_gradient_t_coeff(t0, t1).t_bias)
        , fTScale(skia_rs_sweep_gradient_t_coeff(t0, t1).t_scale) {
    SkASSERT(t0 < t1);
}

SkShaderBase::GradientType SkSweepGradient::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    if (info) {
        commonAsAGradient(info);
        info->fPoint[0] = fCenter;
        info->fPoint[1] = {fTScale, fTBias};
    }
    if (localMatrix) *localMatrix = SkMatrix::I();
    return GradientType::kSweep;
}

sk_sp<SkFlattenable> SkSweepGradient::CreateProc(SkReadBuffer& buffer) {
    SkGradientScope scope;
    SkMatrix legacyLM, *lmPtr = nullptr;
    auto grad = unflatten_grad(buffer, scope, legacyLM, &lmPtr);
    if (!grad) return nullptr;
    const SkPoint center = buffer.readPoint();
    const auto tBias = buffer.readScalar(), tScale = buffer.readScalar();
    auto angles = skia_rs_sweep_gradient_angles_from_t(tBias, tScale);
    return SkShaders::SweepGradient(center, angles.start_angle, angles.end_angle, *grad, lmPtr);
}

void SkSweepGradient::flatten(SkWriteBuffer& buffer) const {
    this->SkGradientBaseShader::flatten(buffer);
    buffer.writePoint(fCenter);
    buffer.writeScalar(fTBias);
    buffer.writeScalar(fTScale);
}

void SkSweepGradient::appendGradientStages(SkArenaAlloc* alloc, SkRasterPipeline* p, SkRasterPipeline*) const {
    p->append(SkRasterPipelineOp::xy_to_unit_angle);
    SkMatrix m;
    skia_rs_sweep_gradient_stage_matrix(fTBias, fTScale, as_mat(&m));
    p->appendMatrix(alloc, m);
}

sk_sp<SkShader> SkShaders::SweepGradient(SkPoint center, float startAngle, float endAngle,
                                         const SkGradient& grad, const SkMatrix* lm) {
    const auto& colors = grad.colors();
    const auto& interp = grad.interpolation();
    auto plan = skia_rs_sweep_gradient_classify(
            startAngle, endAngle, colors.colors().data() != nullptr, colors.colors().size(),
            static_cast<uint32_t>(colors.tileMode()), to_interp(interp),
            lm != nullptr, !lm || lm->invert(nullptr));
    switch (plan.action) {
        case 0: return nullptr;
        case 1: return SkShaders::Color(colors.colors().front(), colors.colorSpace());
        case 2: return SkGradientBaseShader::MakeDegenerateGradient(colors);
        case 3: {
            static constexpr float clampPos[3] = {0, 1, 1};
            const SkColor4f reColors[3] = {colors.colors().front(), colors.colors().front(), colors.colors().back()};
            return SkShaders::SweepGradient(center, 0, endAngle,
                                            {{reColors, clampPos, colors.tileMode(), colors.colorSpace()}, interp}, lm);
        }
        default: {
            const SkGradient newGrad{{colors.colors(), colors.positions(),
                                      static_cast<SkTileMode>(plan.effective_tile_mode), colors.colorSpace()}, interp};
            return sk_make_sp<SkSweepGradient>(center, plan.t0, plan.t1, newGrad)
                    ->makeWithLocalMatrix(lm ? *lm : SkMatrix::I());
        }
    }
}

void SkRegisterSweepGradientShaderFlattenable() { SK_REGISTER_FLATTENABLE(SkSweepGradient); }

// ============================================================================
// SkConicalGradient
// ============================================================================

bool SkConicalGradient::FocalData::set(SkScalar r0, SkScalar r1, SkMatrix* matrix) {
    return skia_rs_conical_focal_data_set(as_focal(this), r0, r1, as_mat(matrix));
}

std::optional<SkMatrix> SkConicalGradient::MapToUnitX(const SkPoint& startCenter, const SkPoint& endCenter) {
    SkMatrix out;
    return skia_rs_conical_map_to_unit_x(to_pt(startCenter), to_pt(endCenter), as_mat(&out))
                   ? std::optional<SkMatrix>(out)
                   : std::nullopt;
}

sk_sp<SkShader> SkConicalGradient::Create(const SkPoint& c0, SkScalar r0, const SkPoint& c1,
                                          SkScalar r1, const SkGradient& desc, const SkMatrix* localMatrix) {
    ConicalCreateResult res;
    skia_rs_conical_create_params(to_pt(c0), r0, to_pt(c1), r1, &res);
    if (!res.valid) return nullptr;
    return sk_make_sp<SkConicalGradient>(c0, r0, c1, r1, desc, res.conical_type,
                                         res.gradient_matrix, res.focal_data)
            ->makeWithLocalMatrix(localMatrix ? *localMatrix : SkMatrix::I());
}

SkConicalGradient::SkConicalGradient(const SkPoint& start, SkScalar startRadius, const SkPoint& end,
                                     SkScalar endRadius, const SkGradient& desc, Type type,
                                     const SkMatrix& gradientMatrix, const FocalData& data)
        : SkGradientBaseShader(desc, gradientMatrix)
        , fCenter1(start), fCenter2(end), fRadius1(startRadius), fRadius2(endRadius), fType(type) {
    SkASSERT(fCenter1 != fCenter2 || fRadius1 != fRadius2);
    if (type == Type::kFocal) fFocalData = data;
}

bool SkConicalGradient::isOpaque() const { return false; }

SkShaderBase::GradientType SkConicalGradient::asGradient(GradientInfo* info, SkMatrix* localMatrix) const {
    if (info) {
        commonAsAGradient(info);
        info->fPoint[0] = fCenter1;  info->fPoint[1] = fCenter2;
        info->fRadius[0] = fRadius1; info->fRadius[1] = fRadius2;
    }
    if (localMatrix) *localMatrix = SkMatrix::I();
    return GradientType::kConical;
}

sk_sp<SkFlattenable> SkConicalGradient::CreateProc(SkReadBuffer& buffer) {
    SkGradientScope scope;
    SkMatrix legacyLM, *lmPtr = nullptr;
    auto grad = unflatten_grad(buffer, scope, legacyLM, &lmPtr);
    if (!grad) return nullptr;
    SkPoint c1 = buffer.readPoint(), c2 = buffer.readPoint();
    SkScalar r1 = buffer.readScalar(), r2 = buffer.readScalar();
    return buffer.isValid() ? SkShaders::TwoPointConicalGradient(c1, r1, c2, r2, *grad, lmPtr) : nullptr;
}

void SkConicalGradient::flatten(SkWriteBuffer& buffer) const {
    this->SkGradientBaseShader::flatten(buffer);
    buffer.writePoint(fCenter1);
    buffer.writePoint(fCenter2);
    buffer.writeScalar(fRadius1);
    buffer.writeScalar(fRadius2);
}

void SkConicalGradient::appendGradientStages(SkArenaAlloc* alloc, SkRasterPipeline* p,
                                             SkRasterPipeline* postPipeline) const {
    if (fType == Type::kRadial) {
        p->append(SkRasterPipelineOp::xy_to_radius);
        SkMatrix m;
        skia_rs_conical_radial_stage_matrix(fRadius1, fRadius2, as_mat(&m));
        p->appendMatrix(alloc, m);
        return;
    }
    if (fType == Type::kStrip) {
        auto* ctx = alloc->make<SkRasterPipelineContexts::Conical2PtCtx>();
        ctx->fP0 = skia_rs_conical_strip_p0(fRadius1, to_pt(fCenter1), to_pt(fCenter2));
        p->append(SkRasterPipelineOp::xy_to_2pt_conical_strip, ctx);
        p->append(SkRasterPipelineOp::mask_2pt_conical_nan, ctx);
        postPipeline->append(SkRasterPipelineOp::apply_vector_mask, &ctx->fMask);
        return;
    }
    ConicalFocalStagePlan plan;
    skia_rs_conical_plan_focal_stages(as_focal(&fFocalData), &plan);
    auto* ctx = alloc->make<SkRasterPipelineContexts::Conical2PtCtx>();
    ctx->fP0 = plan.p0;
    ctx->fP1 = plan.p1;
    switch (plan.focal_op) {
        case 0:  p->append(SkRasterPipelineOp::xy_to_2pt_conical_focal_on_circle); break;
        case 1:  p->append(SkRasterPipelineOp::xy_to_2pt_conical_well_behaved, ctx); break;
        case 2:  p->append(SkRasterPipelineOp::xy_to_2pt_conical_smaller, ctx); break;
        default: p->append(SkRasterPipelineOp::xy_to_2pt_conical_greater, ctx); break;
    }
    if (plan.mask_degenerates) p->append(SkRasterPipelineOp::mask_2pt_conical_degenerates, ctx);
    if (plan.negate_x)         p->append(SkRasterPipelineOp::negate_x);
    if (plan.compensate_focal) p->append(SkRasterPipelineOp::alter_2pt_conical_compensate_focal, ctx);
    if (plan.unswap)           p->append(SkRasterPipelineOp::alter_2pt_conical_unswap);
    if (plan.apply_post_mask)  postPipeline->append(SkRasterPipelineOp::apply_vector_mask, &ctx->fMask);
}

sk_sp<SkShader> SkShaders::TwoPointConicalGradient(SkPoint start, float startRadius, SkPoint end,
                                                   float endRadius, const SkGradient& grad,
                                                   const SkMatrix* lm) {
    const auto& colors = grad.colors();
    const auto& interp = grad.interpolation();
    switch (skia_rs_conical_classify_two_point(
            to_pt(start), startRadius, to_pt(end), endRadius,
            colors.colors().data() != nullptr, colors.colors().size(),
            static_cast<uint32_t>(colors.tileMode()), to_interp(interp),
            lm != nullptr, !lm || lm->invert(nullptr))) {
        case TwoPointConicalAction_ReturnNull: return nullptr;
        case TwoPointConicalAction_DegenerateClampedRing: {
            static constexpr SkScalar circlePos[3] = {0, 1, 1};
            SkColor4f front = colors.colors().front();
            SkColor4f reColors[3] = {front, front, colors.colors().back()};
            return SkShaders::RadialGradient(start, endRadius,
                                             {{reColors, circlePos, colors.tileMode(), colors.colorSpace()}, interp}, lm);
        }
        case TwoPointConicalAction_ReturnDegenerate: return SkGradientBaseShader::MakeDegenerateGradient(colors);
        case TwoPointConicalAction_DelegateToRadial: return SkShaders::RadialGradient(start, endRadius, grad, lm);
        default: break;
    }
    SkColor4f tmp2[2];
    SkSpan<const SkColor4f> c4 = colors.colors();
    SkSpan<const float> pos = colors.positions();
    if (c4.size() == 1) { tmp2[0] = tmp2[1] = c4[0]; c4 = {tmp2}; pos = {}; }
    return SkConicalGradient::Create(start, startRadius, end, endRadius,
                                     {{c4, pos, colors.tileMode(), colors.colorSpace()}, interp}, lm);
}

void SkRegisterConicalGradientShaderFlattenable() {
    SK_REGISTER_FLATTENABLE(SkConicalGradient);
    SkFlattenable::Register("SkTwoPointConicalGradient", SkConicalGradient::CreateProc);
}
