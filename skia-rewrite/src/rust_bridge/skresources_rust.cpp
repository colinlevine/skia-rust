/*
 * Safe Rust bridge for:
 *   modules/skresources/src/SkResources.cpp
 *   modules/skresources/src/SkAnimCodecPlayer.cpp
 * (Phase 5.4 skia-rs-resources, modules/skresources:skresources).
 *
 * All resource path joining, base64 data: URI decoding, cache key normalization,
 * ImageDecodeStrategy pre-decode planning, video window clamping/rewind/advance
 * logic, and SkAnimCodecPlayer frame timing / binary-search seeking / EXIF
 * orientation matrix / prior-frame dependency planning are executed in safe Rust
 * (`skia-rs-resources`).
 */

#include "modules/skresources/include/SkResources.h"
#include "modules/skresources/src/SkAnimCodecPlayer.h"

#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkData.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkTypes.h"
#include "include/private/SkMutex.h"
#include "src/codec/SkCodecImageGenerator.h"
#include "src/core/SkOSFile.h"
#include "src/utils/SkOSPath.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <unordered_map>
#include <utility>
#include <vector>

#if defined(HAVE_VIDEO_DECODER)
    #include "experimental/ffmpeg/SkVideoDecoder.h"
    #include "include/core/SkStream.h"
#endif

namespace {

struct SkiaRsResourcesBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsAnimFrameInput {
    int32_t duration_ms;
    int32_t required_frame;
    int32_t alpha_type;
    int32_t disposal_method;
};

struct SkiaRsAnimDecodePlan {
    bool use_cached;
    int32_t frame_index;
    bool promote_to_premul;
    int32_t copy_prior_frame;
    bool apply_origin;
    int32_t oriented_width;
    int32_t oriented_height;
    float origin_matrix[9];
    float inverse_origin_matrix[9];
};

struct SkiaRsAnimPlayer;

constexpr uint8_t kRsPreDecodeKeepAsIs = 0;
constexpr uint8_t kRsPreDecodeMakeRaster = 1;
constexpr uint8_t kRsPreDecodeDownscale = 2;

extern "C" {

void skia_rs_res_free_bytes(SkiaRsResourcesBytes buf);

void skia_rs_res_join_path(const char* base_dir,
                           const char* resource_path,
                           const char* resource_name,
                           uint8_t separator,
                           SkiaRsResourcesBytes* out);

bool skia_rs_res_decode_data_uri(const char* prefix,
                                 const char* uri,
                                 SkiaRsResourcesBytes* out);

void skia_rs_res_normalize_cache_key(const char* resource_id, SkiaRsResourcesBytes* out);

bool skia_rs_res_is_multi_frame(uint32_t duration_ms);
bool skia_rs_res_should_generate_frame(bool has_cached_frame, uint32_t duration_ms);
uint32_t skia_rs_res_seconds_to_msec(float t_secs);

uint8_t skia_rs_res_plan_predecode(uint8_t strategy,
                                   bool is_lazy,
                                   int32_t width,
                                   int32_t height,
                                   int32_t* out_width,
                                   int32_t* out_height);

#if defined(HAVE_VIDEO_DECODER)
double skia_rs_res_video_pin_time(float t_float, double duration);
bool skia_rs_res_video_needs_rewind(double stamp0, double t);
bool skia_rs_res_video_should_advance(bool eof, double stamp1, double t);
#endif

SkiaRsAnimPlayer* skia_rs_anim_player_new(int32_t width,
                                          int32_t height,
                                          int32_t origin,
                                          bool is_opaque,
                                          const SkiaRsAnimFrameInput* frames_ptr,
                                          size_t frame_count);

void skia_rs_anim_player_destroy(SkiaRsAnimPlayer* player);
uint32_t skia_rs_anim_player_duration(const SkiaRsAnimPlayer* player);
bool skia_rs_anim_player_is_static(const SkiaRsAnimPlayer* player);
uint32_t skia_rs_anim_player_frame_end_time(const SkiaRsAnimPlayer* player, size_t index);
int32_t skia_rs_anim_player_current_index(const SkiaRsAnimPlayer* player);
void skia_rs_anim_player_dimensions(const SkiaRsAnimPlayer* player,
                                    int32_t* out_width,
                                    int32_t* out_height);
bool skia_rs_anim_player_seek(SkiaRsAnimPlayer* player, uint32_t msec);
bool skia_rs_anim_player_plan_frame(const SkiaRsAnimPlayer* player,
                                    int32_t index,
                                    SkiaRsAnimDecodePlan* out_plan);
void skia_rs_anim_player_mark_cached(SkiaRsAnimPlayer* player, int32_t index);

}  // extern "C"

struct AnimPlayerRegistry {
    SkMutex mutex;
    std::unordered_map<const SkAnimCodecPlayer*, SkiaRsAnimPlayer*> map;
};

AnimPlayerRegistry& anim_player_registry() {
    static auto* registry = new AnimPlayerRegistry();
    return *registry;
}

void register_anim_player(const SkAnimCodecPlayer* key, SkiaRsAnimPlayer* handle) {
    auto& reg = anim_player_registry();
    SkAutoMutexExclusive lock(reg.mutex);
    reg.map[key] = handle;
}

SkiaRsAnimPlayer* lookup_anim_player(const SkAnimCodecPlayer* key) {
    auto& reg = anim_player_registry();
    SkAutoMutexExclusive lock(reg.mutex);
    auto it = reg.map.find(key);
    return it != reg.map.end() ? it->second : nullptr;
}

SkiaRsAnimPlayer* unregister_anim_player(const SkAnimCodecPlayer* key) {
    auto& reg = anim_player_registry();
    SkAutoMutexExclusive lock(reg.mutex);
    auto it = reg.map.find(key);
    if (it == reg.map.end()) {
        return nullptr;
    }
    SkiaRsAnimPlayer* handle = it->second;
    reg.map.erase(it);
    return handle;
}

SkMatrix matrix_from_rs(const float m[9]) {
    return SkMatrix::MakeAll(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]);
}

SkString string_from_rs_bytes(SkiaRsResourcesBytes bytes) {
    SkString result = bytes.len > 0
            ? SkString(reinterpret_cast<const char*>(bytes.ptr), bytes.len)
            : SkString();
    skia_rs_res_free_bytes(bytes);
    return result;
}

uint8_t strategy_to_u8(skresources::ImageDecodeStrategy strat) {
    return strat == skresources::ImageDecodeStrategy::kPreDecode ? 1 : 0;
}

}  // anonymous namespace

// ============================================================================
// SkAnimCodecPlayer (`modules/skresources/src/SkAnimCodecPlayer.cpp`)
// ============================================================================

SkAnimCodecPlayer::SkAnimCodecPlayer(std::unique_ptr<SkCodec> codec) : fCodec(std::move(codec)) {
    fImageInfo = fCodec->getInfo();
    fFrameInfos = fCodec->getFrameInfo();

    std::vector<SkiaRsAnimFrameInput> inputs;
    inputs.reserve(fFrameInfos.size());
    for (const auto& f : fFrameInfos) {
        inputs.push_back(SkiaRsAnimFrameInput{
            static_cast<int32_t>(f.fDuration),
            static_cast<int32_t>(f.fRequiredFrame),
            static_cast<int32_t>(f.fAlphaType),
            static_cast<int32_t>(f.fDisposalMethod),
        });
    }

    SkiaRsAnimPlayer* handle = skia_rs_anim_player_new(
            fImageInfo.width(),
            fImageInfo.height(),
            static_cast<int32_t>(fCodec->getOrigin()),
            fImageInfo.isOpaque(),
            inputs.empty() ? nullptr : inputs.data(),
            inputs.size());
    register_anim_player(this, handle);

    fTotalDuration = skia_rs_anim_player_duration(handle);

    if (skia_rs_anim_player_is_static(handle)) {
        // Static image -- may or may not have returned a single frame info.
        fFrameInfos.clear();
        fImages.clear();
        fImages.push_back(SkImages::DeferredFromGenerator(
                SkCodecImageGenerator::MakeFromCodec(std::move(fCodec))));
    } else {
        for (size_t i = 0; i < fFrameInfos.size(); ++i) {
            fFrameInfos[i].fDuration =
                    static_cast<int>(skia_rs_anim_player_frame_end_time(handle, i));
        }
        fImages.resize(fFrameInfos.size());
    }
}

SkAnimCodecPlayer::~SkAnimCodecPlayer() {
    skia_rs_anim_player_destroy(unregister_anim_player(this));
}

SkISize SkAnimCodecPlayer::dimensions() const {
    if (!fCodec) {
        auto image = fImages.front();
        return image ? image->dimensions() : SkISize::MakeEmpty();
    }
    int32_t w = 0;
    int32_t h = 0;
    skia_rs_anim_player_dimensions(lookup_anim_player(this), &w, &h);
    return {w, h};
}

sk_sp<SkImage> SkAnimCodecPlayer::getFrameAt(int index) {
    SkASSERT((unsigned)index < fFrameInfos.size());

    SkiaRsAnimPlayer* handle = lookup_anim_player(this);
    SkiaRsAnimDecodePlan plan{};
    if (!skia_rs_anim_player_plan_frame(handle, index, &plan)) {
        return nullptr;
    }

    if (plan.use_cached && fImages[index]) {
        return fImages[index];
    }

    size_t rb = fImageInfo.minRowBytes();
    size_t size = fImageInfo.computeByteSize(rb);
    auto data = SkData::MakeUninitialized(size);

    SkCodec::Options opts;
    opts.fFrameIndex = plan.frame_index;

    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);

    auto imageInfo = fImageInfo;
    if (plan.promote_to_premul) {
        imageInfo = imageInfo.makeAlphaType(kPremul_SkAlphaType);
    }

    if (plan.copy_prior_frame != SkCodec::kNoFrame && fImages[plan.copy_prior_frame]) {
        auto requiredImage = fImages[plan.copy_prior_frame];
        auto canvas = SkCanvas::MakeRasterDirect(imageInfo, data->writable_data(), rb);
        if (plan.apply_origin) {
            canvas->concat(matrix_from_rs(plan.inverse_origin_matrix));
        }
        canvas->drawImage(requiredImage, 0, 0, SkSamplingOptions(), &paint);
        opts.fPriorFrame = plan.copy_prior_frame;
    }

    if (SkCodec::kSuccess != fCodec->getPixels(imageInfo, data->writable_data(), rb, &opts)) {
        return nullptr;
    }

    auto image = SkImages::RasterFromData(imageInfo, std::move(data), rb);
    if (plan.apply_origin) {
        imageInfo = imageInfo.makeDimensions({plan.oriented_width, plan.oriented_height});
        rb = imageInfo.minRowBytes();
        size = imageInfo.computeByteSize(rb);
        data = SkData::MakeUninitialized(size);
        auto canvas = SkCanvas::MakeRasterDirect(imageInfo, data->writable_data(), rb);
        canvas->concat(matrix_from_rs(plan.origin_matrix));
        canvas->drawImage(image, 0, 0, SkSamplingOptions(), &paint);
        image = SkImages::RasterFromData(imageInfo, std::move(data), rb);
    }

    fImages[index] = image;
    if (image) {
        skia_rs_anim_player_mark_cached(handle, index);
    }
    return image;
}

sk_sp<SkImage> SkAnimCodecPlayer::getFrame() {
    SkASSERT(fTotalDuration > 0 || fImages.size() == 1);

    return fTotalDuration > 0 ? this->getFrameAt(fCurrIndex) : fImages.front();
}

bool SkAnimCodecPlayer::seek(uint32_t msec) {
    SkiaRsAnimPlayer* handle = lookup_anim_player(this);
    const bool changed = skia_rs_anim_player_seek(handle, msec);
    fCurrIndex = skia_rs_anim_player_current_index(handle);
    return changed;
}

// ============================================================================
// skresources (`modules/skresources/src/SkResources.cpp`)
// ============================================================================

namespace skresources {
namespace {

#if defined(HAVE_VIDEO_DECODER)

class VideoAsset final : public ImageAsset {
public:
    static sk_sp<VideoAsset> Make(sk_sp<SkData> data) {
        auto decoder = std::make_unique<SkVideoDecoder>();

        if (!decoder->loadStream(SkMemoryStream::Make(std::move(data))) ||
            decoder->duration() <= 0) {
            return nullptr;
        }

        return sk_sp<VideoAsset>(new VideoAsset(std::move(decoder)));
    }

private:
    explicit VideoAsset(std::unique_ptr<SkVideoDecoder> decoder)
            : fDecoder(std::move(decoder)) {}

    bool isMultiFrame() override { return true; }

    void advance() {
        fWindow[0] = std::move(fWindow[1]);
        fWindow[1].frame = fDecoder->nextImage(&fWindow[1].stamp);
        fEof = !fWindow[1].frame;
    }

    sk_sp<SkImage> getFrame(float t_float) override {
        const double t = skia_rs_res_video_pin_time(t_float, fDecoder->duration());

        if (skia_rs_res_video_needs_rewind(fWindow[0].stamp, t)) {
            fDecoder->rewind();
            fWindow[0].stamp = fWindow[1].stamp = 0;
            fEof = false;
        }

        while (skia_rs_res_video_should_advance(fEof, fWindow[1].stamp, t)) {
            this->advance();
        }

        SkASSERT(fWindow[0].stamp <= t && (fEof || t < fWindow[1].stamp));

        return fWindow[0].frame;
    }

    const std::unique_ptr<SkVideoDecoder> fDecoder;

    struct FrameRec {
        sk_sp<SkImage> frame;
        double stamp = 0;
    };

    FrameRec fWindow[2];
    bool fEof = false;
};

#endif  // defined(HAVE_VIDEO_DECODER)

sk_sp<SkData> decode_datauri(const char prefix[], const char uri[]) {
    SkiaRsResourcesBytes bytes{};
    if (!skia_rs_res_decode_data_uri(prefix, uri, &bytes)) {
        return nullptr;
    }
    sk_sp<SkData> data =
            bytes.len > 0 ? SkData::MakeWithCopy(bytes.ptr, bytes.len) : SkData::MakeEmpty();
    skia_rs_res_free_bytes(bytes);
    return data;
}

}  // namespace

sk_sp<SkImage> ImageAsset::getFrame(float /* t */) {
    return nullptr;
}

ImageAsset::FrameData ImageAsset::getFrameData(float t) {
    // legacy behavior
    return {
        this->getFrame(t),
        SkSamplingOptions(SkFilterMode::kLinear, SkMipmapMode::kNearest),
        SkMatrix::I(),
        SizeFit::kCenter,
    };
}

sk_sp<MultiFrameImageAsset> MultiFrameImageAsset::Make(sk_sp<SkData> data,
                                                       ImageDecodeStrategy strat) {
    if (auto codec = SkCodec::MakeFromData(std::move(data))) {
        return sk_sp<MultiFrameImageAsset>(new MultiFrameImageAsset(
                std::make_unique<SkAnimCodecPlayer>(std::move(codec)), strat));
    }

    return nullptr;
}

sk_sp<MultiFrameImageAsset> MultiFrameImageAsset::Make(std::unique_ptr<SkCodec> codec,
                                                       ImageDecodeStrategy strat) {
    SkASSERT(codec);
    return sk_sp<MultiFrameImageAsset>(new MultiFrameImageAsset(
            std::make_unique<SkAnimCodecPlayer>(std::move(codec)), strat));
}

MultiFrameImageAsset::MultiFrameImageAsset(std::unique_ptr<SkAnimCodecPlayer> player,
                                           ImageDecodeStrategy strat)
        : fPlayer(std::move(player)), fStrategy(strat) {
    SkASSERT(fPlayer);
}

bool MultiFrameImageAsset::isMultiFrame() {
    return skia_rs_res_is_multi_frame(fPlayer->duration());
}

float MultiFrameImageAsset::duration() const {
    return static_cast<float>(fPlayer->duration());
}

sk_sp<SkImage> MultiFrameImageAsset::generateFrame(float t) {
    fPlayer->seek(skia_rs_res_seconds_to_msec(t));
    auto frame = fPlayer->getFrame();

    if (frame) {
        int32_t dst_w = 0;
        int32_t dst_h = 0;
        const uint8_t action = skia_rs_res_plan_predecode(strategy_to_u8(fStrategy),
                                                          frame->isLazyGenerated(),
                                                          frame->width(),
                                                          frame->height(),
                                                          &dst_w,
                                                          &dst_h);
        if (action == kRsPreDecodeDownscale) {
            // The multi-frame decoder should never return lazy images.
            SkASSERT(!this->isMultiFrame());
            const auto info = SkImageInfo::MakeN32Premul(dst_w, dst_h);
            SkBitmap bm;
            if (bm.tryAllocPixels(info, info.minRowBytes()) &&
                frame->scalePixels(bm.pixmap(),
                                   SkSamplingOptions(SkFilterMode::kLinear,
                                                     SkMipmapMode::kNearest),
                                   SkImage::kDisallow_CachingHint)) {
                frame = bm.asImage();
            }
        } else if (action == kRsPreDecodeMakeRaster) {
            // The multi-frame decoder should never return lazy images.
            SkASSERT(!this->isMultiFrame());
            frame = frame->makeRasterImage(nullptr);
        } else {
            SkASSERT(action == kRsPreDecodeKeepAsIs);
        }
    }

    return frame;
}

sk_sp<SkImage> MultiFrameImageAsset::getFrame(float t) {
    // For static images we can reuse the cached frame
    // (which includes the optional pre-decode step).
    if (skia_rs_res_should_generate_frame(fCachedFrame != nullptr, fPlayer->duration())) {
        fCachedFrame = this->generateFrame(t);
    }

    return fCachedFrame;
}

sk_sp<FileResourceProvider> FileResourceProvider::Make(SkString base_dir,
                                                       ImageDecodeStrategy strat) {
    return sk_isdir(base_dir.c_str())
            ? sk_sp<FileResourceProvider>(new FileResourceProvider(std::move(base_dir), strat))
            : nullptr;
}

FileResourceProvider::FileResourceProvider(SkString base_dir, ImageDecodeStrategy strat)
        : fDir(std::move(base_dir)), fStrategy(strat) {}

sk_sp<SkData> FileResourceProvider::load(const char resource_path[],
                                         const char resource_name[]) const {
    SkiaRsResourcesBytes bytes{};
    skia_rs_res_join_path(fDir.c_str(),
                          resource_path,
                          resource_name,
                          static_cast<uint8_t>(SkOSPath::SEPARATOR),
                          &bytes);
    const SkString full_path = string_from_rs_bytes(bytes);
    return SkData::MakeFromFileName(full_path.c_str());
}

sk_sp<ImageAsset> FileResourceProvider::loadImageAsset(const char resource_path[],
                                                       const char resource_name[],
                                                       const char[]) const {
    auto data = this->load(resource_path, resource_name);

    if (auto image = MultiFrameImageAsset::Make(data, fStrategy)) {
        return image;
    }

#if defined(HAVE_VIDEO_DECODER)
    if (auto video = VideoAsset::Make(data)) {
        return video;
    }
#endif

    return nullptr;
}

ResourceProviderProxyBase::ResourceProviderProxyBase(sk_sp<ResourceProvider> rp)
        : fProxy(std::move(rp)) {}

sk_sp<SkData> ResourceProviderProxyBase::load(const char resource_path[],
                                              const char resource_name[]) const {
    return fProxy ? fProxy->load(resource_path, resource_name) : nullptr;
}

sk_sp<ImageAsset> ResourceProviderProxyBase::loadImageAsset(const char rpath[],
                                                            const char rname[],
                                                            const char rid[]) const {
    return fProxy ? fProxy->loadImageAsset(rpath, rname, rid) : nullptr;
}

sk_sp<SkTypeface> ResourceProviderProxyBase::loadTypeface(const char name[],
                                                          const char url[]) const {
    return fProxy ? fProxy->loadTypeface(name, url) : nullptr;
}

sk_sp<SkData> ResourceProviderProxyBase::loadFont(const char name[], const char url[]) const {
    return fProxy ? fProxy->loadFont(name, url) : nullptr;
}

sk_sp<ExternalTrackAsset> ResourceProviderProxyBase::loadAudioAsset(const char path[],
                                                                    const char name[],
                                                                    const char id[]) {
    return fProxy ? fProxy->loadAudioAsset(path, name, id) : nullptr;
}

CachingResourceProvider::CachingResourceProvider(sk_sp<ResourceProvider> rp)
        : INHERITED(std::move(rp)) {}

sk_sp<ImageAsset> CachingResourceProvider::loadImageAsset(const char resource_path[],
                                                          const char resource_name[],
                                                          const char resource_id[]) const {
    SkAutoMutexExclusive amx(fMutex);

    SkiaRsResourcesBytes key_bytes{};
    skia_rs_res_normalize_cache_key(resource_id, &key_bytes);
    const SkString key = string_from_rs_bytes(key_bytes);

    if (const auto* asset = fImageCache.find(key)) {
        return *asset;
    }

    auto asset = this->INHERITED::loadImageAsset(resource_path, resource_name, resource_id);
    fImageCache.set(key, asset);

    return asset;
}

sk_sp<DataURIResourceProviderProxy> DataURIResourceProviderProxy::Make(
        sk_sp<ResourceProvider> rp,
        ImageDecodeStrategy strat,
        sk_sp<const SkFontMgr> mgr) {
    return sk_sp<DataURIResourceProviderProxy>(
            new DataURIResourceProviderProxy(std::move(rp), strat, std::move(mgr)));
}

DataURIResourceProviderProxy::DataURIResourceProviderProxy(sk_sp<ResourceProvider> rp,
                                                           ImageDecodeStrategy strat,
                                                           sk_sp<const SkFontMgr> mgr)
        : INHERITED(std::move(rp)), fStrategy(strat), fFontMgr(std::move(mgr)) {}

sk_sp<ImageAsset> DataURIResourceProviderProxy::loadImageAsset(const char rpath[],
                                                               const char rname[],
                                                               const char rid[]) const {
    // First try to decode the data as base64 using codecs registered with SkCodecs::Register().
    if (auto data = decode_datauri("data:image/", rname)) {
        return MultiFrameImageAsset::Make(std::move(data), fStrategy);
    }
    // Fallback to asking the ProviderProxy to load this image for us.
    return this->INHERITED::loadImageAsset(rpath, rname, rid);
}

sk_sp<SkTypeface> DataURIResourceProviderProxy::loadTypeface(const char name[],
                                                             const char url[]) const {
    if (fFontMgr) {
        if (auto data = decode_datauri("data:font/", url)) {
            return fFontMgr->makeFromData(std::move(data));
        }
    }

    return this->INHERITED::loadTypeface(name, url);
}

}  // namespace skresources
