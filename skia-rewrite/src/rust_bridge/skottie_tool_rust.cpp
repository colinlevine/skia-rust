/*
 * Safe Rust bridge for standalone CLI tool `modules/skottie/src/SkottieTool.cpp`
 * (Phase 5.16 / 5.5 `skia-rs-skottie-core`, modules/skottie:tool / tool_cpu / tool_gpu).
 */

#include "include/codec/SkCodec.h"
#include "include/codec/SkJpegDecoder.h"
#include "include/codec/SkWebpDecoder.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkGraphics.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/encode/SkPngEncoder.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/utils/SkottieUtils.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/skshaper/utils/FactoryHelpers.h"
#include "src/core/SkExecutors.h"
#include "src/core/SkOSFile.h"
#include "src/core/SkTaskGroup.h"
#include "src/rust_bridge/gen/skia_rs_skottie_core.h"
#include "src/utils/SkOSPath.h"
#include "tools/flags/CommandLineFlags.h"

#if !defined(CPU_ONLY) && defined(SK_GANESH)
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "tools/ganesh/GrContextFactory.h"
#include "tools/gpu/ContextType.h"
#endif

#if !defined(CPU_ONLY) && !defined(GPU_ONLY)
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkSerialProcs.h"
#include "src/image/SkImage_Base.h"
#endif

#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
#include "include/codec/SkPngDecoder.h"
#endif

#include <algorithm>
#include <chrono>
#include <cstdio>
#include <cstring>
#include <memory>
#include <numeric>
#include <utility>
#include <vector>

#if defined(HAVE_VIDEO_ENCODER)
#include <future>
#include "experimental/ffmpeg/SkVideoEncoder.h"
const char* formats_help = "Output format (png, skp, mp4, or null)";
#else
const char* formats_help = "Output format (png, skp, or null)";
#endif

#if defined(SK_BUILD_FOR_MAC) && defined(SK_FONTMGR_CORETEXT_AVAILABLE)
#include "include/ports/SkFontMgr_mac_ct.h"
#elif defined(SK_BUILD_FOR_ANDROID) && defined(SK_FONTMGR_ANDROID_AVAILABLE)
#include "include/ports/SkFontMgr_android.h"
#include "include/ports/SkFontScanner_FreeType.h"
#elif defined(SK_BUILD_FOR_UNIX) && defined(SK_FONTMGR_FONTCONFIG_AVAILABLE) && defined(SK_TYPEFACE_FACTORY_FREETYPE)
#include "include/ports/SkFontMgr_fontconfig.h"
#include "include/ports/SkFontScanner_FreeType.h"
#else
#include "include/ports/SkFontMgr_empty.h"
#endif

static DEFINE_string2(input, i, nullptr, "Input .json file.");
static DEFINE_string2(writePath, w, nullptr, "Output directory.  Frames are names [0-9]{6}.png.");
static DEFINE_string2(format, f, "png", formats_help);
static DEFINE_double(t0, 0, "Timeline start [0..1].");
static DEFINE_double(t1, 1, "Timeline stop [0..1].");
static DEFINE_double(fps, 0, "Decode frames per second (default is animation native fps).");
static DEFINE_int(width, 800, "Render width.");
static DEFINE_int(height, 600, "Render height.");
static DEFINE_int(threads, 0, "Number of worker threads (0 -> cores count).");
static DEFINE_bool2(gpu, g, false, "Enable GPU rasterization.");

namespace {

enum class OutputFormat { kPNG, kSKP, kNull, kMP4 };

auto ms_since(std::chrono::steady_clock::time_point start) {
    return std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::steady_clock::now() - start).count();
}

std::unique_ptr<SkFILEWStream> make_file_stream(size_t idx, const char* ext) {
    const auto path = SkOSPath::Join(FLAGS_writePath[0], SkStringPrintf("0%06zu.%s", idx, ext).c_str());
    auto s = std::make_unique<SkFILEWStream>(path.c_str());
    return s->isValid() ? std::move(s) : nullptr;
}

class FrameSink {
public:
    virtual ~FrameSink() = default;
    virtual void writeFrame(sk_sp<SkImage>, size_t) = 0;
    virtual void finalize(double) {}
    static std::unique_ptr<FrameSink> Make(OutputFormat fmt, size_t n);
};

class PNGSink final : public FrameSink {
    void writeFrame(sk_sp<SkImage> frame, size_t idx) override {
        auto stream = make_file_stream(idx, "png");
        if (!frame || !stream) return;
        SkPngEncoder::Options opt; opt.fZLibLevel = 1; opt.fFilterFlags = SkPngEncoder::FilterFlag::kNone;
        SkPixmap pm; SkAssertResult(frame->peekPixels(&pm));
        SkPngEncoder::Encode(stream.get(), pm, opt);
    }
};

class NullSink final : public FrameSink {
    void writeFrame(sk_sp<SkImage>, size_t) override {}
};

#if defined(HAVE_VIDEO_ENCODER)
class MP4Sink final : public FrameSink {
public:
    explicit MP4Sink(size_t n) : fFrames(n) {}
    void writeFrame(sk_sp<SkImage> f, size_t i) override { fFrames[i].set_value(std::move(f)); }
    void finalize(double fps) override {
        SkVideoEncoder enc;
        if (!enc.beginRecording({FLAGS_width, FLAGS_height}, sk_double_round2int(fps)))
            fprintf(stderr, "Invalid video stream configuration.\n");
        std::vector<double> starved; starved.reserve(fFrames.size());
        for (auto& fp : fFrames) {
            const auto s = std::chrono::steady_clock::now();
            auto f = fp.get_future().get();
            starved.push_back(ms_since(s));
            if (!f) continue;
            SkPixmap pm; SkAssertResult(f->peekPixels(&pm));
            enc.addFrame(pm);
        }
        auto mp4 = enc.endRecording();
        SkFILEWStream{FLAGS_writePath[0]}.write(mp4->data(), mp4->size());
        double first = starved[0]; std::sort(starved.begin(), starved.end());
        double sum = std::accumulate(starved.begin(), starved.end(), 0.0);
        printf("Encoder starved stats: min %gms, med %gms, avg %gms, max %gms, sum %gms, first %gms (%s)\n",
               starved[0], starved[fFrames.size()/2], sum/fFrames.size(), starved.back(), sum, first,
               first == starved.back() ? "ok" : "BAD");
    }
    std::vector<std::promise<sk_sp<SkImage>>> fFrames;
};
#endif

std::unique_ptr<FrameSink> FrameSink::Make(OutputFormat fmt, size_t n) {
    switch (fmt) {
        case OutputFormat::kPNG:  return std::make_unique<PNGSink>();
        case OutputFormat::kSKP:
        case OutputFormat::kNull: return std::make_unique<NullSink>();
        case OutputFormat::kMP4:
#if defined(HAVE_VIDEO_ENCODER)
            return std::make_unique<MP4Sink>(n);
#else
            return nullptr;
#endif
    }
    SkUNREACHABLE;
}

class FrameGenerator {
public:
    virtual ~FrameGenerator() = default;
    virtual void generateFrame(const skottie::Animation*, size_t) {}
    static std::unique_ptr<FrameGenerator> Make(FrameSink*, OutputFormat, const SkMatrix&);
protected:
    explicit FrameGenerator(FrameSink* s) : fSink(s) {}
    FrameSink* fSink;
};

class CPUGenerator final : public FrameGenerator {
public:
#if defined(GPU_ONLY)
    static std::unique_ptr<FrameGenerator> Make(FrameSink*, const SkMatrix&) { return nullptr; }
#else
    static std::unique_ptr<FrameGenerator> Make(FrameSink* s, const SkMatrix& m) {
        auto surf = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(FLAGS_width, FLAGS_height));
        if (!surf) { SkDebugf("Could not allocate a %d x %d surface.\n", FLAGS_width, FLAGS_height); return nullptr; }
        return std::unique_ptr<FrameGenerator>(new CPUGenerator(s, std::move(surf), m));
    }
    void generateFrame(const skottie::Animation* anim, size_t idx) override {
        fSurface->getCanvas()->clear(SK_ColorWHITE);
        anim->render(fSurface->getCanvas());
        fSink->writeFrame(fSurface->makeImageSnapshot(), idx);
    }
private:
    CPUGenerator(FrameSink* s, sk_sp<SkSurface> surf, const SkMatrix& m)
        : FrameGenerator(s), fSurface(std::move(surf)) { fSurface->getCanvas()->concat(m); }
    sk_sp<SkSurface> fSurface;
#endif
};

class SKPGenerator final : public FrameGenerator {
public:
#if defined(CPU_ONLY) || defined(GPU_ONLY)
    static std::unique_ptr<FrameGenerator> Make(FrameSink*, const SkMatrix&) { return nullptr; }
#else
    static std::unique_ptr<FrameGenerator> Make(FrameSink* s, const SkMatrix& m) {
        return std::unique_ptr<FrameGenerator>(new SKPGenerator(s, m));
    }
    void generateFrame(const skottie::Animation* anim, size_t idx) override {
        auto* c = fRec.beginRecording(FLAGS_width, FLAGS_height);
        c->concat(fMat); anim->render(c);
        auto frame = fRec.finishRecordingAsPicture();
        auto stream = make_file_stream(idx, "skp");
        if (frame && stream) {
            SkSerialProcs sp;
            sp.fImageProc = [](SkImage* img, void*) -> sk_sp<const SkData> {
                return SkPngEncoder::Encode(as_IB(img)->directContext(), img, SkPngEncoder::Options{});
            };
            frame->serialize(stream.get(), &sp);
        }
    }
private:
    SKPGenerator(FrameSink* s, const SkMatrix& m) : FrameGenerator(s), fMat(m) {}
    SkMatrix fMat; SkPictureRecorder fRec;
#endif
};

class GPUGenerator final : public FrameGenerator {
public:
#if defined(CPU_ONLY) || !defined(SK_GANESH)
    static std::unique_ptr<FrameGenerator> Make(FrameSink*, const SkMatrix&) { return nullptr; }
#else
    static std::unique_ptr<FrameGenerator> Make(FrameSink* s, const SkMatrix& m) {
        auto g = std::unique_ptr<GPUGenerator>(new GPUGenerator(s, m));
        return g->fSurface ? std::unique_ptr<FrameGenerator>(g.release()) : nullptr;
    }
    ~GPUGenerator() override { fCtx->flushAndSubmit(GrSyncCpu::kYes); }
    void generateFrame(const skottie::Animation* anim, size_t idx) override {
        fSurface->getCanvas()->clear(SK_ColorWHITE);
        anim->render(fSurface->getCanvas());
        auto rec = std::make_unique<AsyncRec>(fSink, idx);
        fSurface->asyncRescaleAndReadPixels(SkImageInfo::MakeN32Premul(FLAGS_width, FLAGS_height),
                {0, 0, FLAGS_width, FLAGS_height}, SkSurface::RescaleGamma::kSrc,
                SkImage::RescaleMode::kNearest, AsyncCb, rec.release());
        fCtx->submit();
    }
private:
    GPUGenerator(FrameSink* s, const SkMatrix& m) : FrameGenerator(s) {
        fCtx = fFactory.getContextInfo(skgpu::ContextType::kGL).directContext();
        fSurface = SkSurfaces::RenderTarget(fCtx, skgpu::Budgeted::kNo,
                SkImageInfo::MakeN32Premul(FLAGS_width, FLAGS_height), 0,
                GrSurfaceOrigin::kTopLeft_GrSurfaceOrigin, nullptr);
        if (fSurface) fSurface->getCanvas()->concat(m);
        else fprintf(stderr, "Could not initialize GL context.\n");
    }
    struct AsyncRec { FrameSink* sink; size_t idx; };
    static void AsyncCb(SkSurface::ReadPixelsContext ctx,
                        std::unique_ptr<const SkSurface::AsyncReadResult> res) {
        std::unique_ptr<const AsyncRec> rec(reinterpret_cast<const AsyncRec*>(ctx));
        if (res && res->count() == 1) {
            SkPixmap pm(SkImageInfo::MakeN32Premul(FLAGS_width, FLAGS_height), res->data(0), res->rowBytes(0));
            auto rel = [](const void*, SkImages::ReleaseContext c) {
                delete reinterpret_cast<const SkSurface::AsyncReadResult*>(c);
            };
            rec->sink->writeFrame(SkImages::RasterFromPixmap(pm, rel, (void*)res.release()), rec->idx);
        }
    }
    sk_gpu_test::GrContextFactory fFactory;
    GrDirectContext* fCtx;
    sk_sp<SkSurface> fSurface;
#endif
};

std::unique_ptr<FrameGenerator> FrameGenerator::Make(FrameSink* s, OutputFormat fmt, const SkMatrix& m) {
    if (fmt == OutputFormat::kSKP) return SKPGenerator::Make(s, m);
    return FLAGS_gpu ? GPUGenerator::Make(s, m) : CPUGenerator::Make(s, m);
}

class Logger final : public skottie::Logger {
public:
    void log(Level lvl, const char msg[], const char json[]) override {
        (lvl == Level::kError ? fErrs : fWarns).push_back({SkString(msg), json ? SkString(json) : SkString()});
    }
    void report() const {
        SkDebugf("Animation loaded with %zu error%s, %zu warning%s.\n",
                 fErrs.size(), fErrs.size() == 1 ? "" : "s", fWarns.size(), fWarns.size() == 1 ? "" : "s");
        auto show = [](const auto& v, const char* pfx) {
            for (const auto& [m, j] : v) {
                SkDebugf("%s%s", pfx, m.c_str());
                if (!j.isEmpty()) SkDebugf(" : %s", j.c_str());
                SkDebugf("\n");
            }
        };
        show(fErrs, "  !! "); show(fWarns, "  ?? ");
    }
private:
    std::vector<std::pair<SkString, SkString>> fErrs, fWarns;
};

}  // namespace

int main(int argc, char** argv) {
    CommandLineFlags::Parse(argc, argv);
    SkGraphics::Init();
    if (FLAGS_input.isEmpty() || FLAGS_writePath.isEmpty()) {
        SkDebugf("Missing required 'input' and 'writePath' args.\n"); return 1;
    }
    OutputFormat fmt;
    if (!std::strcmp(FLAGS_format[0], "png"))       fmt = OutputFormat::kPNG;
    else if (!std::strcmp(FLAGS_format[0], "skp"))  fmt = OutputFormat::kSKP;
    else if (!std::strcmp(FLAGS_format[0], "null")) fmt = OutputFormat::kNull;
#if defined(HAVE_VIDEO_ENCODER)
    else if (!std::strcmp(FLAGS_format[0], "mp4"))  fmt = OutputFormat::kMP4;
#endif
    else { fprintf(stderr, "Unknown format: %s\n", FLAGS_format[0]); return 1; }

    if (fmt != OutputFormat::kMP4 && !sk_mkdir(FLAGS_writePath[0])) return 1;
#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
    SkCodecs::Register(SkPngDecoder::Decoder());
#endif
    SkCodecs::Register(SkJpegDecoder::Decoder());
    SkCodecs::Register(SkWebpDecoder::Decoder());

#if defined(SK_BUILD_FOR_MAC) && defined(SK_FONTMGR_CORETEXT_AVAILABLE)
    sk_sp<SkFontMgr> fm = SkFontMgr_New_CoreText(nullptr);
#elif defined(SK_BUILD_FOR_ANDROID) && defined(SK_FONTMGR_ANDROID_AVAILABLE) && defined(SK_TYPEFACE_FACTORY_FREETYPE)
    sk_sp<SkFontMgr> fm = SkFontMgr_New_Android(nullptr, SkFontScanner_Make_FreeType());
#elif defined(SK_BUILD_FOR_UNIX) && defined(SK_FONTMGR_FONTCONFIG_AVAILABLE) && defined(SK_TYPEFACE_FACTORY_FREETYPE)
    sk_sp<SkFontMgr> fm = SkFontMgr_New_FontConfig(nullptr, SkFontScanner_Make_FreeType());
#else
    sk_sp<SkFontMgr> fm = SkFontMgr_New_Custom_Empty();
#endif

    auto pre = skresources::ImageDecodeStrategy::kPreDecode;
    auto logger = sk_make_sp<Logger>();
    auto rp = skresources::CachingResourceProvider::Make(skresources::DataURIResourceProviderProxy::Make(
            skresources::FileResourceProvider::Make(SkOSPath::Dirname(FLAGS_input[0]), pre), pre, fm));
    auto data = SkData::MakeFromFileName(FLAGS_input[0]);
    if (!data) { SkDebugf("Could not load %s.\n", FLAGS_input[0]); return 1; }
    auto pi = sk_make_sp<skottie_utils::ExternalAnimationPrecompInterceptor>(rp, "__");
    auto build = [&](const sk_sp<Logger>& lg, const sk_sp<skottie::PrecompInterceptor>& pint) {
        return skottie::Animation::Builder().setFontManager(fm).setLogger(lg).setPrecompInterceptor(pint)
                .setResourceProvider(rp).setTextShapingFactory(SkShapers::BestAvailable())
                .make(static_cast<const char*>(data->data()), data->size());
    };
    const auto anim = build(logger, nullptr);
    if (!anim) { SkDebugf("Could not parse animation: '%s'.\n", FLAGS_input[0]); return 1; }
    const SkMatrix sm = SkMatrix::Rect2Rect(SkRect::MakeSize(anim->size()),
            SkRect::MakeIWH(FLAGS_width, FLAGS_height), SkMatrix::kCenter_ScaleToFit).value();
    logger->report();

    SkiaRsToolRenderPlan plan{};
    if (!skia_rs_skottie_core_compute_tool_render_plan(
            FLAGS_t0, FLAGS_t1, anim->duration(), anim->fps(), FLAGS_fps, &plan)) {
        SkDebugf("Invalid fps: %f.\n", FLAGS_fps > 0 ? FLAGS_fps : anim->fps()); return 1;
    }
    printf("Rendering %f seconds (%d frames @%f fps).\n", plan.duration, plan.frame_count, plan.fps);

    const auto sink = FrameSink::Make(fmt, plan.frame_count);
    std::vector<double> frames_ms(plan.frame_count);
    SkFunctionalExecutors::Enabler enabler(FLAGS_gpu ? 0 : FLAGS_threads - 1);
    SkTaskGroup tg;
    {
        std::unique_ptr<FrameGenerator> singleton;
        if (FLAGS_gpu) singleton = FrameGenerator::Make(sink.get(), fmt, sm);
        for (int f = 0; f < plan.frame_count; ++f) {
            tg.add([&, f]() {
                int i = plan.frame_count - 1 - f;
                const auto s = std::chrono::steady_clock::now();
                thread_local static auto* atl = build(nullptr, pi).release();
                thread_local static auto* gen = singleton ? singleton.get() : FrameGenerator::Make(sink.get(), fmt, sm).release();
                if (gen && atl) { atl->seekFrame(plan.frame0 + i * plan.fps_scale); gen->generateFrame(atl, SkToSizeT(i)); }
                else sink->writeFrame(nullptr, SkToSizeT(i));
                frames_ms[i] = ms_since(s);
            });
        }
    }
    sink->finalize(plan.fps);
    tg.wait();
    std::sort(frames_ms.begin(), frames_ms.end());
    double sum = std::accumulate(frames_ms.begin(), frames_ms.end(), 0.0);
    printf("Frame time stats: min %gms, med %gms, avg %gms, max %gms, sum %gms\n",
           frames_ms[0], frames_ms[plan.frame_count/2], sum/plan.frame_count, frames_ms.back(), sum);
    return 0;
}
