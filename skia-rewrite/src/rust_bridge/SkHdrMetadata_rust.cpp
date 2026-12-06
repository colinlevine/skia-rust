/*
 * Thin C++ bridge for `SkHdrMetadata`, `SkHdrAgtm`, and `SkHdrAgtmParse`.
 */

#include "include/core/SkBitmap.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkString.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkHdrMetadata.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkHdrAgtmPriv.h"
#include "src/rust_bridge/gen/skia_rs_codec_meta.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace {

#ifndef SKIA_RS_U_sk_sp_SkData_anonymous_take_meta_bytes_SkiaRsMet_a0b32c
#define SKIA_RS_U_sk_sp_SkData_anonymous_take_meta_bytes_SkiaRsMet_a0b32c
sk_sp<SkData> take_meta_bytes(SkiaRsMetaBytes buf) {
    if (!buf.ptr) {
        return SkData::MakeEmpty();
    }
    sk_sp<SkData> data = SkData::MakeWithCopy(buf.ptr, buf.len);
    skia_rs_codec_meta_free_bytes(buf);
    return data;
}
#endif

SkString take_meta_string(SkiaRsMetaBytes buf) {
    SkString s = (buf.ptr && buf.len > 0)
                         ? SkString(reinterpret_cast<const char*>(buf.ptr), buf.len)
                         : SkString();
    skia_rs_codec_meta_free_bytes(buf);
    return s;
}

SkiaRsAgtmHatm hatm_to_ffi(const skhdr::AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    SkiaRsAgtmHatm out{};
    out.baseline_hdr_headroom = hatm.fBaselineHdrHeadroom;
    std::memcpy(&out.primaries, &hatm.fGainApplicationSpacePrimaries, sizeof(out.primaries));
    out.raw_num_alternate_images = static_cast<uint32_t>(hatm.fAlternateImages.size());
    size_t altCount = std::min<size_t>(hatm.fAlternateImages.size(), 4);
    for (size_t a = 0; a < altCount; ++a) {
        const auto& src = hatm.fAlternateImages[a];
        auto& dst = out.alternate_images[a];
        dst.hdr_headroom = src.fHdrHeadroom;
        std::memcpy(&dst.mix, &src.fColorGainFunction.fComponentMixing, sizeof(dst.mix));
        const auto& cps = src.fColorGainFunction.fGainCurve.fControlPoints;
        dst.raw_num_control_points = static_cast<uint32_t>(cps.size());
        size_t cpCount = std::min<size_t>(cps.size(), 32);
        if (cpCount > 0) {
            std::memcpy(dst.control_points, cps.data(), cpCount * sizeof(ControlPoint));
        }
    }
    return out;
}

void hatm_from_ffi(const SkiaRsAgtmHatm& in,
                   skhdr::AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    hatm.fBaselineHdrHeadroom = in.baseline_hdr_headroom;
    std::memcpy(&hatm.fGainApplicationSpacePrimaries, &in.primaries, sizeof(in.primaries));
    size_t altCount = std::min<size_t>(in.raw_num_alternate_images, 4);
    hatm.fAlternateImages.resize(altCount);
    for (size_t a = 0; a < altCount; ++a) {
        const auto& src = in.alternate_images[a];
        auto& dst = hatm.fAlternateImages[a];
        dst.fHdrHeadroom = src.hdr_headroom;
        dst.fColorGainFunction.fComponentMixing = {
                src.mix.red, src.mix.green, src.mix.blue, src.mix.max, src.mix.min, src.mix.component};
        size_t cpCount = std::min<size_t>(src.raw_num_control_points, 32);
        auto& cps = dst.fColorGainFunction.fGainCurve.fControlPoints;
        cps.resize(cpCount);
        if (cpCount > 0) {
            std::memcpy(cps.data(), src.control_points, cpCount * sizeof(ControlPoint));
        }
    }
}

SkiaRsAgtm agtm_to_ffi(const skhdr::AdaptiveGlobalToneMap& agtm) {
    SkiaRsAgtm out{};
    out.hdr_reference_white = agtm.fHdrReferenceWhite;
    out.has_hatm = agtm.fHeadroomAdaptiveToneMap.has_value();
    if (out.has_hatm) {
        out.hatm = hatm_to_ffi(*agtm.fHeadroomAdaptiveToneMap);
    }
    return out;
}

void agtm_from_ffi(const SkiaRsAgtm& in, skhdr::AdaptiveGlobalToneMap& agtm) {
    agtm.fHdrReferenceWhite = in.hdr_reference_white;
    if (in.has_hatm) {
        hatm_from_ffi(in.hatm, agtm.fHeadroomAdaptiveToneMap.emplace());
    } else {
        agtm.fHeadroomAdaptiveToneMap.reset();
    }
}

sk_sp<SkRuntimeEffect> agtm_runtime_effect() {
    static SkRuntimeEffect* effect = []() {
        auto result = SkRuntimeEffect::MakeForColorFilter(SkString(skia_rs_agtm_sksl_source()), {});
        SkASSERTF(result.effect, "Agtm shader log:\n%s\n", result.errorText.c_str());
        return result.effect.release();
    }();
    return sk_ref_sp(effect);
}

inline auto* as_clli(skhdr::ContentLightLevelInformation* p) {
    return reinterpret_cast<ContentLightLevelInformation*>(p);
}
inline const auto* as_clli(const skhdr::ContentLightLevelInformation* p) {
    return reinterpret_cast<const ContentLightLevelInformation*>(p);
}
inline auto* as_mdcv(skhdr::MasteringDisplayColorVolume* p) {
    return reinterpret_cast<MasteringDisplayColorVolume*>(p);
}
inline const auto* as_mdcv(const skhdr::MasteringDisplayColorVolume* p) {
    return reinterpret_cast<const MasteringDisplayColorVolume*>(p);
}

}  // namespace

namespace skhdr {

SkString ContentLightLevelInformation::toString() const {
    SkiaRsMetaBytes out{};
    skia_rs_hdr_clli_to_string(as_clli(this), &out);
    return take_meta_string(out);
}

bool ContentLightLevelInformation::parse(const SkData* data) {
    return data && skia_rs_hdr_clli_parse(data->bytes(), data->size(), as_clli(this));
}

sk_sp<SkData> ContentLightLevelInformation::serialize() const {
    uint8_t buf[4];
    skia_rs_hdr_clli_serialize(as_clli(this), buf);
    return SkData::MakeWithCopy(buf, sizeof(buf));
}

bool ContentLightLevelInformation::parsePngChunk(const SkData* data) {
    return data && skia_rs_hdr_clli_parse_png(data->bytes(), data->size(), as_clli(this));
}

sk_sp<SkData> ContentLightLevelInformation::serializePngChunk() const {
    uint8_t buf[8];
    skia_rs_hdr_clli_serialize_png(as_clli(this), buf);
    return SkData::MakeWithCopy(buf, sizeof(buf));
}

bool ContentLightLevelInformation::operator==(const ContentLightLevelInformation& other) const {
    return fMaxCLL == other.fMaxCLL && fMaxFALL == other.fMaxFALL;
}

SkString MasteringDisplayColorVolume::toString() const {
    SkiaRsMetaBytes out{};
    skia_rs_hdr_mdcv_to_string(as_mdcv(this), &out);
    return take_meta_string(out);
}

bool MasteringDisplayColorVolume::parse(const SkData* data) {
    return data && skia_rs_hdr_mdcv_parse(data->bytes(), data->size(), as_mdcv(this));
}

sk_sp<SkData> MasteringDisplayColorVolume::serialize() const {
    uint8_t buf[24];
    skia_rs_hdr_mdcv_serialize(as_mdcv(this), buf);
    return SkData::MakeWithCopy(buf, sizeof(buf));
}

bool MasteringDisplayColorVolume::operator==(const MasteringDisplayColorVolume& other) const {
    return fDisplayPrimaries == other.fDisplayPrimaries &&
           fMaximumDisplayMasteringLuminance == other.fMaximumDisplayMasteringLuminance &&
           fMinimumDisplayMasteringLuminance == other.fMinimumDisplayMasteringLuminance;
}

Metadata Metadata::MakeEmpty() { return Metadata(); }

bool Metadata::getContentLightLevelInformation(ContentLightLevelInformation* clli) const {
    if (!fContentLightLevelInformation) {
        return false;
    }
    if (clli) {
        *clli = *fContentLightLevelInformation;
    }
    return true;
}

bool Metadata::getMasteringDisplayColorVolume(MasteringDisplayColorVolume* mdcv) const {
    if (!fMasteringDisplayColorVolume) {
        return false;
    }
    if (mdcv) {
        *mdcv = *fMasteringDisplayColorVolume;
    }
    return true;
}

bool Metadata::getAdaptiveGlobalToneMap(AdaptiveGlobalToneMap* agtm) const {
    if (!fAdaptiveGlobalToneMap) {
        return false;
    }
    if (agtm) {
        *agtm = *fAdaptiveGlobalToneMap;
    }
    return true;
}

sk_sp<const SkData> Metadata::getSerializedAgtm() const {
    return fAdaptiveGlobalToneMap ? fAdaptiveGlobalToneMap->serialize() : nullptr;
}

void Metadata::setMasteringDisplayColorVolume(const MasteringDisplayColorVolume& mdcv) {
    fMasteringDisplayColorVolume = mdcv;
}
void Metadata::setContentLightLevelInformation(const ContentLightLevelInformation& clli) {
    fContentLightLevelInformation = clli;
}
void Metadata::setAdaptiveGlobalToneMap(const AdaptiveGlobalToneMap& agtm) {
    fAdaptiveGlobalToneMap = agtm;
}

void Metadata::setSerializedAgtm(sk_sp<const SkData> agtm_encoded) {
    AdaptiveGlobalToneMap agtm;
    if (agtm.parse(agtm_encoded.get())) {
        fAdaptiveGlobalToneMap = agtm;
    } else {
        fAdaptiveGlobalToneMap.reset();
    }
}

SkString Metadata::toString() const {
    SkiaRsAgtm rawAgtm{};
    if (fAdaptiveGlobalToneMap) {
        rawAgtm = agtm_to_ffi(*fAdaptiveGlobalToneMap);
    }
    SkiaRsMetaBytes out{};
    skia_rs_hdr_metadata_to_string(
            fContentLightLevelInformation.has_value(),
            fContentLightLevelInformation ? as_clli(&*fContentLightLevelInformation) : nullptr,
            fMasteringDisplayColorVolume.has_value(),
            fMasteringDisplayColorVolume ? as_mdcv(&*fMasteringDisplayColorVolume) : nullptr,
            fAdaptiveGlobalToneMap.has_value(),
            fAdaptiveGlobalToneMap ? &rawAgtm : nullptr,
            &out);
    return take_meta_string(out);
}

bool Metadata::operator==(const Metadata& other) const {
    return fContentLightLevelInformation == other.fContentLightLevelInformation &&
           fMasteringDisplayColorVolume == other.fMasteringDisplayColorVolume &&
           fAdaptiveGlobalToneMap == other.fAdaptiveGlobalToneMap;
}

sk_sp<SkColorFilter> Metadata::makeToneMapColorFilter(float targetedHdrHeadroom,
                                                      const SkColorSpace* inputColorSpace) const {
    AdaptiveGlobalToneMap agtm;
    float scaleFactor = 1.f;
    if (!AgtmHelpers::PopulateToneMapAgtmParams(*this, inputColorSpace, &agtm, &scaleFactor) ||
        !agtm.fHeadroomAdaptiveToneMap) {
        return nullptr;
    }
    return AgtmHelpers::MakeColorFilter(
            *agtm.fHeadroomAdaptiveToneMap, targetedHdrHeadroom, scaleFactor);
}

namespace AgtmHelpers {

SkColor4f EvaluateComponentMixingFunction(
        const AdaptiveGlobalToneMap::ComponentMixingFunction& mix, const SkColor4f& c) {
    SkColor4f out{0.f, 0.f, 0.f, 0.f};
    skia_rs_agtm_eval_component_mixing(
            reinterpret_cast<const ComponentMixingFunction*>(&mix), c.vec(), out.vec());
    return out;
}

float EvaluateGainCurve(const AdaptiveGlobalToneMap::GainCurve& gainCurve, float x) {
    return skia_rs_agtm_eval_gain_curve(
            reinterpret_cast<const ControlPoint*>(gainCurve.fControlPoints.data()),
            gainCurve.fControlPoints.size(),
            x);
}

SkColor4f EvaluateColorGainFunction(const AdaptiveGlobalToneMap::ColorGainFunction& gain,
                                    const SkColor4f& c) {
    SkColor4f out{0.f, 0.f, 0.f, 0.f};
    skia_rs_agtm_eval_color_gain(
            reinterpret_cast<const ComponentMixingFunction*>(&gain.fComponentMixing),
            reinterpret_cast<const ControlPoint*>(gain.fGainCurve.fControlPoints.data()),
            gain.fGainCurve.fControlPoints.size(),
            c.vec(),
            out.vec());
    return out;
}

void PopulateSlopeFromPCHIP(AdaptiveGlobalToneMap::GainCurve& gainCurve) {
    skia_rs_agtm_populate_slope_pchip(
            reinterpret_cast<ControlPoint*>(gainCurve.fControlPoints.data()),
            gainCurve.fControlPoints.size());
}

sk_sp<SkImage> MakeGainCurveXYMImage(const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    size_t width = 0, height = 0;
    SkiaRsMetaBytes pixels{};
    if (!skia_rs_agtm_build_xym_pixels(&raw, &width, &height, &pixels)) {
        return nullptr;
    }
    SkBitmap bm32;
    bm32.allocPixels(SkImageInfo::Make(static_cast<int>(width), static_cast<int>(height),
                                       kRGBA_F32_SkColorType, kPremul_SkAlphaType));
    if (pixels.ptr && pixels.len > 0) {
        for (size_t y = 0; y < height; ++y) {
            std::memcpy(bm32.getAddr(0, static_cast<int>(y)), pixels.ptr + y * width * 16, width * 16);
        }
    }
    skia_rs_codec_meta_free_bytes(pixels);

    SkBitmap bm16;
    bm16.allocPixels(bm32.info().makeColorType(kRGBA_F16_SkColorType));
    if (!bm32.readPixels(bm16.pixmap())) {
        return nullptr;
    }
    bm16.setImmutable();
    return SkImages::RasterFromBitmap(bm16);
}

void PopulateUsingRwtmo(AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    skia_rs_agtm_populate_rwtmo(&raw);
    hatm_from_ffi(raw, hatm);
}

Weighting ComputeWeighting(const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm,
                           float targetedHdrHeadroom) {
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    Weighting result;
    skia_rs_agtm_compute_weighting(
            &raw, targetedHdrHeadroom, reinterpret_cast<::Weighting*>(&result));
    return result;
}

void ApplyGain(const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm,
               SkSpan<SkColor4f> colors,
               float targetedHdrHeadroom) {
    SkASSERT(Validate(hatm));
    if (colors.empty()) {
        return;
    }
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    skia_rs_agtm_apply_gain(
            &raw, reinterpret_cast<float*>(colors.data()), colors.size(), targetedHdrHeadroom);
}

sk_sp<SkColorSpace> GetGainApplicationSpace(
        const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    skcms_Matrix3x3 toXYZD50;
    return hatm.fGainApplicationSpacePrimaries.toXYZD50(&toXYZD50)
                   ? SkColorSpace::MakeRGB(SkNamedTransferFn::kLinear, toXYZD50)
                   : nullptr;
}

sk_sp<SkColorFilter> MakeColorFilter(const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm,
                                     float targetedHdrHeadroom,
                                     float scaleFactor) {
    auto effect = agtm_runtime_effect();
    if (!effect) {
        return nullptr;
    }
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    SkiaRsColorFilterUniforms u{};
    skia_rs_agtm_compute_color_filter_uniforms(&raw, targetedHdrHeadroom, scaleFactor, &u);

    SkRuntimeShaderBuilder builder(effect);
    builder.uniform("scale_factor") = u.scale_factor;
    static constexpr std::array<const char*, 2> kW = {"weight_i", "weight_j"};
    static constexpr std::array<const char*, 2> kRgb = {"mix_rgbx_i", "mix_rgbx_j"};
    static constexpr std::array<const char*, 2> kMmc = {"mix_Mmcx_i", "mix_Mmcx_j"};
    static constexpr std::array<const char*, 2> kY = {"curve_texcoord_y_i", "curve_texcoord_y_j"};
    static constexpr std::array<const char*, 2> kN = {"curve_N_cp_i", "curve_N_cp_j"};
    for (size_t a = 0; a < 2; ++a) {
        builder.uniform(kW[a]) = u.weight[a];
        if (u.weight[a] != 0.f) {
            builder.uniform(kRgb[a]) =
                    SkColor4f{u.mix_rgbx[a][0], u.mix_rgbx[a][1], u.mix_rgbx[a][2], u.mix_rgbx[a][3]};
            builder.uniform(kMmc[a]) =
                    SkColor4f{u.mix_mmcx[a][0], u.mix_mmcx[a][1], u.mix_mmcx[a][2], u.mix_mmcx[a][3]};
            builder.uniform(kY[a]) = u.curve_texcoord_y[a];
            builder.uniform(kN[a]) = u.curve_n_cp[a];
        }
    }
    if (auto gainCurvesXYM = MakeGainCurveXYMImage(hatm)) {
        builder.child("curve_xym") =
                gainCurvesXYM->makeRawShader(SkSamplingOptions(SkFilterMode::kNearest));
    }
    if (!u.has_gain_application_space) {
        return nullptr;
    }
    skcms_Matrix3x3 mat;
    std::memcpy(&mat, &u.gain_application_to_xyzd50, sizeof(mat));
    auto cs = SkColorSpace::MakeRGB(SkNamedTransferFn::kLinear, mat);
    return cs ? builder.makeColorFilter()->makeWithWorkingColorSpace(std::move(cs)) : nullptr;
}

bool PopulateToneMapAgtmParams(const Metadata& metadata,
                               const SkColorSpace* inputColorSpace,
                               AdaptiveGlobalToneMap* outAgtm,
                               float* outScaleFactor) {
    bool inputIsPqOrHlg = false;
    float inputPqOrHlgWhite = AdaptiveGlobalToneMap::kDefaultHdrReferenceWhite;
    if (inputColorSpace) {
        skcms_TransferFunction trfn;
        inputColorSpace->transferFn(&trfn);
        auto tfType = skcms_TransferFunction_getType(&trfn);
        if (tfType == skcms_TFType_PQ || tfType == skcms_TFType_HLG) {
            inputIsPqOrHlg = true;
            inputPqOrHlgWhite = trfn.a;
        }
    }
    ContentLightLevelInformation clli;
    bool hasClli = metadata.getContentLightLevelInformation(&clli);
    MasteringDisplayColorVolume mdcv;
    bool hasMdcv = metadata.getMasteringDisplayColorVolume(&mdcv);
    AdaptiveGlobalToneMap agtm;
    bool hasAgtm = metadata.getAdaptiveGlobalToneMap(&agtm);
    SkiaRsAgtm rawIn = hasAgtm ? agtm_to_ffi(agtm) : SkiaRsAgtm{};
    SkiaRsAgtm rawOut{};
    float scale = 1.f;
    if (!skia_rs_agtm_populate_tone_map_params(
                hasClli, hasClli ? as_clli(&clli) : nullptr,
                hasMdcv, hasMdcv ? as_mdcv(&mdcv) : nullptr,
                hasAgtm, hasAgtm ? &rawIn : nullptr,
                inputIsPqOrHlg, inputPqOrHlgWhite, &rawOut, &scale)) {
        return false;
    }
    if (outAgtm) {
        agtm_from_ffi(rawOut, *outAgtm);
    }
    if (outScaleFactor) {
        *outScaleFactor = scale;
    }
    return true;
}

bool Validate(const AdaptiveGlobalToneMap& agtm) {
    SkiaRsAgtm raw = agtm_to_ffi(agtm);
    return skia_rs_agtm_validate_agtm(&raw);
}

bool Validate(const AdaptiveGlobalToneMap::HeadroomAdaptiveToneMap& hatm) {
    SkiaRsAgtmHatm raw = hatm_to_ffi(hatm);
    return skia_rs_agtm_validate_hatm(&raw);
}

}  // namespace AgtmHelpers

SkString AdaptiveGlobalToneMap::toString() const {
    SkiaRsAgtm raw = agtm_to_ffi(*this);
    SkiaRsMetaBytes out{};
    skia_rs_agtm_to_string(&raw, &out);
    return take_meta_string(out);
}

bool AdaptiveGlobalToneMap::isValid() const { return AgtmHelpers::Validate(*this); }

bool AdaptiveGlobalToneMap::parse(const SkData* data) {
    SkiaRsAgtm raw{};
    if (!data || !skia_rs_agtm_parse(data->bytes(), data->size(), &raw)) {
        return false;
    }
    fHdrReferenceWhite = raw.hdr_reference_white;
    if (raw.has_hatm) {
        hatm_from_ffi(raw.hatm, fHeadroomAdaptiveToneMap.emplace());
    }
    return true;
}

sk_sp<SkData> AdaptiveGlobalToneMap::serialize() const {
    SkiaRsAgtm raw = agtm_to_ffi(*this);
    SkiaRsMetaBytes out{};
    return skia_rs_agtm_serialize(&raw, &out) ? take_meta_bytes(out) : nullptr;
}

}  // namespace skhdr
