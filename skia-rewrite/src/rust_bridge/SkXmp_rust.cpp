/*
 * Safe Rust bridge for:
 *   src/codec/SkXmp.cpp
 * (Phase 2.2 skia-rs-codec-meta, optional("xml")).
 */

#include "include/core/SkData.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkXmp.h"
#include "src/rust_bridge/gen/skia_rs_codec_meta.h"

#include <cstring>
#include <memory>

namespace {

static void copy_gainmap_info(const SkiaRsGainmapInfo& raw, SkGainmapInfo* info) {
    std::memcpy(&info->fGainmapRatioMin, raw.gainmap_ratio_min, sizeof(raw.gainmap_ratio_min));
    std::memcpy(&info->fGainmapRatioMax, raw.gainmap_ratio_max, sizeof(raw.gainmap_ratio_max));
    std::memcpy(&info->fGainmapGamma, raw.gainmap_gamma, sizeof(raw.gainmap_gamma));
    std::memcpy(&info->fEpsilonSdr, raw.epsilon_sdr, sizeof(raw.epsilon_sdr));
    std::memcpy(&info->fEpsilonHdr, raw.epsilon_hdr, sizeof(raw.epsilon_hdr));
    info->fDisplayRatioSdr = raw.display_ratio_sdr;
    info->fDisplayRatioHdr = raw.display_ratio_hdr;
}

class SkXmpRustImpl final : public SkXmp {
public:
    explicit SkXmpRustImpl(SkiaRsXmp* handle) : fHandle(handle) {}
    ~SkXmpRustImpl() override { skia_rs_xmp_destroy(fHandle); }

    bool getGainmapInfoAdobe(SkGainmapInfo* info) const override {
        SkiaRsGainmapInfo raw{};
        if (!skia_rs_xmp_get_gainmap_info_adobe(fHandle, info ? &raw : nullptr)) {
            return false;
        }
        if (info) {
            copy_gainmap_info(raw, info);
            info->fBaseImageType = raw.base_image_type == 1 ? SkGainmapInfo::BaseImageType::kHDR
                                                            : SkGainmapInfo::BaseImageType::kSDR;
        }
        return true;
    }

    bool getGainmapInfoApple(float exifHdrHeadroom, SkGainmapInfo* info) const override {
        SkiaRsGainmapInfo raw{};
        if (!info || !skia_rs_xmp_get_gainmap_info_apple(fHandle, exifHdrHeadroom, &raw)) {
            return false;
        }
        copy_gainmap_info(raw, info);
        info->fBaseImageType = SkGainmapInfo::BaseImageType::kSDR;
        info->fType = SkGainmapInfo::Type::kApple;
        return true;
    }

    bool getContainerGainmapLocation(size_t* offset, size_t* size) const override {
        return skia_rs_xmp_get_container_gainmap_location(fHandle, offset, size);
    }

    const char* getExtendedXmpGuid() const override {
        return skia_rs_xmp_get_extended_guid(fHandle);
    }

private:
    SkiaRsXmp* fHandle;
};

}  // namespace

std::unique_ptr<SkXmp> SkXmp::Make(sk_sp<SkData> xmpData) {
    return SkXmp::Make(std::move(xmpData), nullptr);
}

std::unique_ptr<SkXmp> SkXmp::Make(sk_sp<SkData> xmpStandard, sk_sp<SkData> xmpExtended) {
    if (!xmpStandard) {
        return nullptr;
    }
    SkiaRsXmp* handle = skia_rs_xmp_make(xmpStandard->bytes(),
                                         xmpStandard->size(),
                                         xmpExtended ? xmpExtended->bytes() : nullptr,
                                         xmpExtended ? xmpExtended->size() : 0);
    return handle ? std::make_unique<SkXmpRustImpl>(handle) : nullptr;
}
