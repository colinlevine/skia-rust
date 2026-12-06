/*
 * Thin C++ bridge for `SkTiffUtility`, `SkExif`, `SkParseEncodedOrigin`,
 * `SkCodecColorProfile`, and `SkGainmapInfo`.
 */

#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkRefCnt.h"
#include "include/private/SkAssert.h"
#include "include/private/SkExif.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/chromium/SkCodecsICCProfileChromium.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkParseEncodedOrigin.h"
#include "src/codec/SkTiffUtility.h"
#include "src/rust_bridge/gen/skia_rs_codec_meta.h"

#if defined(SK_CODEC_COLOR_PROFILE_PARSE_WITH_RUST)
#include "src/codec/SkCodecColorProfileRust.h"
#endif

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>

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

template <typename T>
void set_opt(std::optional<T>& dst, bool has, T val) {
    if (has) {
        dst = val;
    } else {
        dst.reset();
    }
}

SkiaRsExifMetadata exif_to_ffi(const SkExif::Metadata& m) {
    return {m.fOrigin.has_value(),
            m.fOrigin ? static_cast<uint32_t>(*m.fOrigin) : 0,
            m.fHdrHeadroom.has_value(),
            m.fHdrHeadroom.value_or(0.f),
            m.fResolutionUnit.has_value(),
            m.fResolutionUnit.value_or(0),
            m.fXResolution.has_value(),
            m.fXResolution.value_or(0.f),
            m.fYResolution.has_value(),
            m.fYResolution.value_or(0.f),
            m.fPixelXDimension.has_value(),
            m.fPixelXDimension.value_or(0),
            m.fPixelYDimension.has_value(),
            m.fPixelYDimension.value_or(0)};
}

void exif_from_ffi(const SkiaRsExifMetadata& in, SkExif::Metadata& m) {
    set_opt(m.fOrigin, in.has_origin, static_cast<SkEncodedOrigin>(in.origin));
    set_opt(m.fHdrHeadroom, in.has_hdr_headroom, in.hdr_headroom);
    set_opt(m.fResolutionUnit, in.has_resolution_unit, in.resolution_unit);
    set_opt(m.fXResolution, in.has_x_resolution, in.x_resolution);
    set_opt(m.fYResolution, in.has_y_resolution, in.y_resolution);
    set_opt(m.fPixelXDimension, in.has_pixel_x_dimension, in.pixel_x_dimension);
    set_opt(m.fPixelYDimension, in.has_pixel_y_dimension, in.pixel_y_dimension);
}

inline void copy4(float dst[4], const SkColor4f& src) {
    dst[0] = src.fR;
    dst[1] = src.fG;
    dst[2] = src.fB;
    dst[3] = src.fA;
}

inline SkColor4f to_c4f(const float src[4]) { return {src[0], src[1], src[2], src[3]}; }

}  // namespace

namespace SkTiff {

bool ImageFileDirectory::IsValidType(uint16_t type) { return skia_rs_tiff_is_valid_type(type); }
size_t ImageFileDirectory::BytesForType(uint16_t type) { return skia_rs_tiff_bytes_for_type(type); }

bool ImageFileDirectory::ParseHeader(const SkData* data,
                                     bool* outLittleEndian,
                                     uint32_t* outIfdOffset) {
    return data && skia_rs_tiff_parse_header(data->bytes(), data->size(), outLittleEndian, outIfdOffset);
}

std::unique_ptr<ImageFileDirectory> ImageFileDirectory::MakeFromOffset(sk_sp<SkData> data,
                                                                       bool littleEndian,
                                                                       uint32_t ifdOffset,
                                                                       bool allowTruncated) {
    uint16_t numEntries = 0;
    uint32_t nextOffset = 0;
    if (!data || !skia_rs_tiff_validate_ifd(data->bytes(), data->size(), littleEndian, ifdOffset,
                                            allowTruncated, &numEntries, &nextOffset)) {
        return nullptr;
    }
    return std::unique_ptr<ImageFileDirectory>(
            new ImageFileDirectory(std::move(data), littleEndian, ifdOffset, numEntries, nextOffset));
}

ImageFileDirectory::ImageFileDirectory(sk_sp<SkData> data,
                                       bool littleEndian,
                                       uint32_t offset,
                                       uint16_t numEntries,
                                       uint32_t nextIfdOffset)
        : fData(std::move(data))
        , fLittleEndian(littleEndian)
        , fOffset(offset)
        , fNumEntries(numEntries)
        , fNextIfdOffset(nextIfdOffset) {}

uint16_t ImageFileDirectory::getEntryTag(uint16_t entryIndex) const {
    return skia_rs_tiff_get_entry_tag(fData->bytes(), fData->size(), fLittleEndian, fOffset,
                                      fNumEntries, fNextIfdOffset, entryIndex);
}

bool ImageFileDirectory::getEntryRawData(uint16_t entryIndex,
                                         uint16_t* outTag,
                                         uint16_t* outType,
                                         uint32_t* outCount,
                                         const uint8_t** outData,
                                         size_t* outDataSize) const {
    size_t dataOffset = 0, dataSize = 0;
    if (!skia_rs_tiff_get_entry_raw_data(fData->bytes(), fData->size(), fLittleEndian, fOffset,
                                         fNumEntries, fNextIfdOffset, entryIndex, outTag, outType,
                                         outCount, &dataOffset, &dataSize)) {
        return false;
    }
    if (outData) {
        *outData = fData->bytes() + dataOffset;
    }
    if (outDataSize) {
        *outDataSize = dataSize;
    }
    return true;
}

sk_sp<SkData> ImageFileDirectory::getEntryUndefinedData(uint16_t entryIndex) const {
    uint16_t type = 0;
    uint32_t count = 0;
    const uint8_t* data = nullptr;
    size_t size = 0;
    if (!getEntryRawData(entryIndex, nullptr, &type, &count, &data, &size) ||
        type != kTypeUndefined) {
        return nullptr;
    }
    return SkData::MakeSubset(fData.get(), data - fData->bytes(), size);
}

bool ImageFileDirectory::getEntryValuesGeneric(uint16_t entryIndex,
                                               uint16_t type,
                                               uint32_t count,
                                               void* values) const {
    return skia_rs_tiff_get_entry_values(fData->bytes(), fData->size(), fLittleEndian, fOffset,
                                         fNumEntries, fNextIfdOffset, entryIndex, type, count,
                                         values);
}

}  // namespace SkTiff

namespace SkExif {

void Parse(Metadata& metadata, const SkData* data) {
    if (!data) {
        return;
    }
    SkiaRsExifMetadata raw = exif_to_ffi(metadata);
    skia_rs_exif_parse(data->bytes(), data->size(), &raw);
    exif_from_ffi(raw, metadata);
}

sk_sp<SkData> WriteExif(Metadata& metadata) {
    SkiaRsExifMetadata raw = exif_to_ffi(metadata);
    SkiaRsMetaBytes bytes{};
    return skia_rs_exif_write(&raw, &bytes) ? take_meta_bytes(bytes) : nullptr;
}

}  // namespace SkExif

bool SkParseEncodedOrigin(const void* data, size_t data_length, SkEncodedOrigin* orientation) {
    SkASSERT(orientation);
    uint32_t origin = 0;
    if (skia_rs_parse_encoded_origin(static_cast<const uint8_t*>(data), data_length, &origin)) {
        *orientation = static_cast<SkEncodedOrigin>(origin);
        return true;
    }
    return false;
}

namespace SkCodecs {

std::unique_ptr<ColorProfile> ColorProfile::MakeICCProfileWithSkCMS(sk_sp<const SkData> data) {
    skcms_ICCProfile profile;
    if (data && skcms_Parse(data->data(), data->size(), &profile)) {
        return std::unique_ptr<ColorProfile>(new ColorProfile(profile, std::move(data)));
    }
    return nullptr;
}

std::unique_ptr<ColorProfile> ColorProfile::MakeICCProfile(sk_sp<const SkData> data) {
#if defined(SK_CODEC_COLOR_PROFILE_PARSE_WITH_RUST)
    return MakeICCProfileWithRust(data);
#else
    return MakeICCProfileWithSkCMS(data);
#endif
}

std::unique_ptr<ColorProfile> ColorProfile::Make(sk_sp<SkColorSpace> cs) {
    if (!cs) {
        return nullptr;
    }
    skcms_ICCProfile profile;
    cs->toProfile(&profile);
    return std::unique_ptr<ColorProfile>(new ColorProfile(profile));
}

std::unique_ptr<ColorProfile> ColorProfile::Make(const skcms_TransferFunction& trfn,
                                                 const skcms_Matrix3x3& toXYZD50) {
    skcms_ICCProfile profile;
    skcms_Init(&profile);
    skcms_SetTransferFunction(&profile, &trfn);
    skcms_SetXYZD50(&profile, &toXYZD50);
    return std::unique_ptr<ColorProfile>(new ColorProfile(profile));
}

std::unique_ptr<ColorProfile> ColorProfile::MakeCICP(uint8_t color_primaries,
                                                     uint8_t transfer_characteristics,
                                                     uint8_t matrix_coefficients,
                                                     uint8_t full_range_flag) {
    skcms_ICCProfile profile;
    skcms_Init(&profile);
    profile.has_CICP = true;
    profile.CICP = {color_primaries, transfer_characteristics, matrix_coefficients, full_range_flag};
    return std::unique_ptr<ColorProfile>(new ColorProfile(profile));
}

std::unique_ptr<ColorProfile> ColorProfile::clone() const {
    auto cloned = std::unique_ptr<ColorProfile>(new ColorProfile(fProfile, fData));
    cloned->fRetainedData = fRetainedData;
    return cloned;
}

ColorProfile::DataSpace ColorProfile::dataSpace() const {
    return static_cast<DataSpace>(skia_rs_color_profile_data_space(fProfile.data_color_space));
}

sk_sp<SkColorSpace> ColorProfile::getExactColorSpace() const { return SkColorSpace::Make(fProfile); }

sk_sp<SkColorSpace> ColorProfile::getAndroidOutputColorSpace() const {
    if (fProfile.has_CICP) {
        TransferFunction trfn{};
        Matrix3x3 primaries{};
        if (skia_rs_color_profile_cicp_android(fProfile.CICP.color_primaries,
                                               fProfile.CICP.transfer_characteristics,
                                               fProfile.CICP.matrix_coefficients,
                                               fProfile.CICP.video_full_range_flag,
                                               &trfn,
                                               &primaries)) {
            skcms_TransferFunction skTf;
            skcms_Matrix3x3 skMat;
            std::memcpy(&skTf, &trfn, sizeof(skTf));
            std::memcpy(&skMat, &primaries, sizeof(skMat));
            if (auto cs = SkColorSpace::MakeRGB(skTf, skMat)) {
                return cs;
            }
        }
    }
    if (auto encodedSpace = SkColorSpace::Make(fProfile)) {
        return encodedSpace;
    }
    if (fProfile.has_toXYZD50) {
        return SkColorSpace::MakeRGB(SkNamedTransferFn::kSRGB, fProfile.toXYZD50);
    }
    return SkColorSpace::MakeSRGB();
}

ColorProfile::ColorProfile(const skcms_ICCProfile& profile, sk_sp<const SkData> data)
        : fProfile(profile), fData(std::move(data)) {}

class ICCProfileChromiumImpl final : public ICCProfileChromium {
public:
    explicit ICCProfileChromiumImpl(std::unique_ptr<ColorProfile> cp) : fICCProfile(std::move(cp)) {}
    const skcms_ICCProfile& GetProfile() const override { return *fICCProfile->profile(); }
private:
    std::unique_ptr<ColorProfile> fICCProfile;
};

std::unique_ptr<ICCProfileChromium> ICCProfileChromium::Make(sk_sp<SkData> data) {
    auto profile = ColorProfile::MakeICCProfile(data);
    return profile ? std::make_unique<ICCProfileChromiumImpl>(std::move(profile)) : nullptr;
}

}  // namespace SkCodecs

bool SkGainmapInfo::isUltraHDRv1Compatible() const {
    return skia_rs_gainmap_is_ultra_hdr_v1_compatible(
            static_cast<int32_t>(fBaseImageType), fGainmapMathColorSpace != nullptr);
}

bool SkGainmapInfo::ParseVersion(const SkData* data) {
    return data && skia_rs_gainmap_parse_version(data->bytes(), data->size());
}

bool SkGainmapInfo::Parse(const SkData* data, SkGainmapInfo& info) {
    SkiaRsGainmapInfo raw{};
    if (!data || !skia_rs_gainmap_parse(data->bytes(), data->size(), &raw)) {
        return false;
    }
    info = SkGainmapInfo();
    info.fGainmapRatioMin = to_c4f(raw.gainmap_ratio_min);
    info.fGainmapRatioMax = to_c4f(raw.gainmap_ratio_max);
    info.fGainmapGamma = to_c4f(raw.gainmap_gamma);
    info.fEpsilonSdr = to_c4f(raw.epsilon_sdr);
    info.fEpsilonHdr = to_c4f(raw.epsilon_hdr);
    info.fDisplayRatioSdr = raw.display_ratio_sdr;
    info.fDisplayRatioHdr = raw.display_ratio_hdr;
    info.fBaseImageType = raw.base_image_type == 1 ? BaseImageType::kHDR : BaseImageType::kSDR;
    info.fType = raw.gainmap_type == 1 ? Type::kApple : Type::kDefault;
    if (raw.has_gainmap_math_color_space) {
        info.fGainmapMathColorSpace = SkColorSpace::MakeSRGB();
    }
    return true;
}

sk_sp<SkData> SkGainmapInfo::SerializeVersion() {
    uint8_t buf[4];
    skia_rs_gainmap_serialize_version(buf);
    return SkData::MakeWithCopy(buf, sizeof(buf));
}

sk_sp<SkData> SkGainmapInfo::serialize() const {
    SkiaRsGainmapInfo raw{};
    copy4(raw.gainmap_ratio_min, fGainmapRatioMin);
    copy4(raw.gainmap_ratio_max, fGainmapRatioMax);
    copy4(raw.gainmap_gamma, fGainmapGamma);
    copy4(raw.epsilon_sdr, fEpsilonSdr);
    copy4(raw.epsilon_hdr, fEpsilonHdr);
    raw.display_ratio_sdr = fDisplayRatioSdr;
    raw.display_ratio_hdr = fDisplayRatioHdr;
    raw.base_image_type = static_cast<int32_t>(fBaseImageType);
    raw.gainmap_type = static_cast<int32_t>(fType);
    raw.has_gainmap_math_color_space = fGainmapMathColorSpace != nullptr;
    SkiaRsMetaBytes out{};
    skia_rs_gainmap_serialize(&raw, &out);
    return take_meta_bytes(out);
}
