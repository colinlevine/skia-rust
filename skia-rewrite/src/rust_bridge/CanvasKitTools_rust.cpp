/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-wasm-canvaskit` (`P6B.8`):
//   - modules/canvaskit/debugger_bindings.cpp   (guarded by CK_ENABLE_DEBUGGER)
//   - modules/canvaskit/gm_bindings.cpp         (guarded by CK_ENABLE_GM_TESTS)
//   - modules/canvaskit/viewer_bindings.cpp     (guarded by CK_ENABLE_VIEWER)
//   - modules/canvaskit/wasm_tools/SIMD/simd_float_capabilities.cpp (CK_ENABLE_SIMD_CAPABILITIES_TEST)
//   - modules/canvaskit/wasm_tools/SIMD/simd_int_capabilities.cpp   (CK_ENABLE_SIMD_CAPABILITIES_TEST)

#include "src/rust_bridge/gen/skia_rs_wasm_canvaskit.h"

// ============================================================================
// 1. Debugger bindings (`modules/canvaskit/debugger_bindings.cpp`)
// ============================================================================
#if defined(CK_ENABLE_DEBUGGER)

#include "include/codec/SkCodec.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkImage.h"
#include "include/core/SkPicture.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/docs/SkMultiPictureDocument.h"
#include "include/encode/SkPngEncoder.h"
#include "include/ports/SkFontMgr_empty.h"
#include "modules/canvaskit/WasmCommon.h"
#include "src/core/SkPicturePriv.h"
#include "src/ports/SkTypeface_FreeType.h"
#include "src/utils/SkJSONWriter.h"
#include "tools/SkSharingProc.h"
#include "tools/UrlDataManager.h"
#include "tools/debugger/DebugCanvas.h"
#include "tools/debugger/DebugLayerManager.h"
#include "tools/debugger/DrawCommand.h"

#ifdef CK_ENABLE_WEBGL
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include <GL/gl.h>
#include <emscripten/html5.h>
#endif

#include <emscripten.h>
#include <emscripten/bind.h>
#include <map>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

namespace {

uint32_t MinVersion() { return SkPicturePriv::kMin_Version; }

struct ImageInfoNoColorspace {
    int width;
    int height;
    SkColorType colorType;
    SkAlphaType alphaType;
};

ImageInfoNoColorspace toImageInfoNoColorspace(const SkImageInfo& ii) {
    return ImageInfoNoColorspace{ii.width(), ii.height(), ii.colorType(), ii.alphaType()};
}

sk_sp<SkImage> deserializeImage(sk_sp<SkData> data, std::optional<SkAlphaType> at, void*) {
    std::unique_ptr<SkCodec> codec = DecodeImageData(std::move(data));
    if (!codec) {
        SkDebugf("Could not decode an image\n");
        return nullptr;
    }
    return SkCodecs::DeferredImage(std::move(codec), at)->makeRasterImage(nullptr);
}

sk_sp<SkTypeface> deserializeTypeface(SkStream& stream, void* ctx) {
    return SkTypeface::MakeDeserialize(&stream, *static_cast<sk_sp<SkFontMgr>*>(ctx));
}

void register_typeface() {
    static SkOnce once;
    once([] {
        SkTypeface::Register(SkTypeface_FreeType::FactoryId, SkTypeface_FreeType::MakeFromStream);
    });
}

class SkpDebugPlayer {
public:
    SkpDebugPlayer()
            : udm(UrlDataManager(SkString("/data")))
            , fState(skia_rs_wasm_canvaskit_debugger_state_create()) {}

    ~SkpDebugPlayer() { skia_rs_wasm_canvaskit_debugger_state_destroy(fState); }

    std::string loadSkp(uintptr_t cptr, int length) {
        const uint8_t* data = reinterpret_cast<const uint8_t*>(cptr);
        SkMemoryStream stream(data, length);
        SkDebugf("make stream at %p, with %d bytes\n", data, length);
        const bool isMulti =
                length >= 0 &&
                skia_rs_wasm_canvaskit_is_multi_frame_skp(data, static_cast<size_t>(length));
        if (isMulti) {
            SkDebugf("Try reading as a multi-frame skp\n");
            const auto error = loadMultiFrame(&stream);
            if (!error.empty()) {
                return error;
            }
        } else {
            SkDebugf("Try reading as single-frame skp\n");
            std::unique_ptr<DebugCanvas> canvas = loadSingleFrame(&stream);
            if (!canvas) {
                return "Error loading single frame";
            }
            frames.push_back(std::move(canvas));
        }
        return "";
    }

    void drawTo(SkSurface* surface, int32_t index) {
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        const int inspectedLayer = skia_rs_wasm_canvaskit_debugger_inspected_layer(fState);
        if (inspectedLayer >= 0) {
            fLayerManager->setCommand(inspectedLayer, fp, index);
        } else {
            index = skia_rs_wasm_canvaskit_debugger_constrain_command(
                    fState, index, frames[fp]->getSize());
        }

        auto* canvas = surface->getCanvas();
        canvas->clear(SK_ColorTRANSPARENT);
        if (inspectedLayer >= 0) {
            fLayerManager->drawLayerEventTo(surface, inspectedLayer, fp);
        } else {
            frames[fp]->drawTo(surface->getCanvas(), index);
        }
#ifdef CK_ENABLE_WEBGL
        skgpu::ganesh::Flush(surface);
#endif
    }

    void draw(SkSurface* surface) {
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        auto* canvas = surface->getCanvas();
        canvas->clear(SK_ColorTRANSPARENT);
        frames[fp]->draw(surface->getCanvas());
#ifdef CK_ENABLE_WEBGL
        skgpu::ganesh::Flush(surface);
#endif
    }

    SkIRect getBoundsForFrame(int32_t frame) {
        const int inspectedLayer = skia_rs_wasm_canvaskit_debugger_inspected_layer(fState);
        if (inspectedLayer < 0) {
            WasmCanvasKitIRect b{};
            skia_rs_wasm_canvaskit_debugger_bounds_for_frame(fState, frame, &b);
            return SkIRect::MakeLTRB(b.left, b.top, b.right, b.bottom);
        }
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        auto summary = fLayerManager->event(inspectedLayer, fp);
        return SkIRect::MakeWH(summary.layerWidth, summary.layerHeight);
    }

    const SkIRect getBounds() {
        return getBoundsForFrame(skia_rs_wasm_canvaskit_debugger_current_frame(fState));
    }

    DebugCanvas* visibleCanvas() {
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        const int inspectedLayer = skia_rs_wasm_canvaskit_debugger_inspected_layer(fState);
        if (inspectedLayer >= 0) {
            return fLayerManager->getEventDebugCanvas(inspectedLayer, fp);
        }
        return frames[fp].get();
    }

    void setOverdrawVis(bool on) {
        for (size_t i = 0; i < frames.size(); i++) {
            frames[i]->setOverdrawViz(on);
        }
        fLayerManager->setOverdrawViz(on);
    }

    void setGpuOpBounds(bool on) {
        for (size_t i = 0; i < frames.size(); i++) {
            frames[i]->setDrawGpuOpBounds(on);
        }
        fLayerManager->setDrawGpuOpBounds(on);
    }

    void setClipVizColor(JSColor color) {
        for (size_t i = 0; i < frames.size(); i++) {
            frames[i]->setClipVizColor(SkColor(color));
        }
        fLayerManager->setClipVizColor(SkColor(color));
    }

    void setAndroidClipViz(bool on) {
        for (size_t i = 0; i < frames.size(); i++) {
            frames[i]->setAndroidClipViz(on);
        }
    }

    void setOriginVisible(bool on) {
        for (size_t i = 0; i < frames.size(); i++) {
            frames[i]->setOriginVisible(on);
        }
    }

    void deleteCommand(int index) { visibleCanvas()->deleteDrawCommandAt(index); }
    void setCommandVisibility(int index, bool visible) {
        visibleCanvas()->toggleCommand(index, visible);
    }

    int getSize() const {
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        const int inspectedLayer = skia_rs_wasm_canvaskit_debugger_inspected_layer(fState);
        if (inspectedLayer >= 0) {
            return fLayerManager->event(inspectedLayer, fp).commandCount;
        }
        return frames[fp]->getSize();
    }

    int getFrameCount() const { return static_cast<int>(frames.size()); }

    std::string jsonCommandList(sk_sp<SkSurface> surface) {
        SkDynamicMemoryWStream stream;
        SkSerialProcs procs;
        procs.fImageProc = [](SkImage* img, void*) -> sk_sp<const SkData> {
            return SkPngEncoder::Encode(nullptr, img, {});
        };
        SkJSONWriter writer(&stream, procs, SkJSONWriter::Mode::kFast);
        writer.beginObject();
        visibleCanvas()->toJSON(writer, udm, surface->getCanvas());
        writer.endObject();
        writer.flush();
        auto skdata = stream.detachAsData();
        return std::string(reinterpret_cast<const char*>(skdata->data()), skdata->size());
    }

    std::string lastCommandInfo() {
        SkM44 vm = visibleCanvas()->getCurrentMatrix();
        SkIRect clip = visibleCanvas()->getCurrentClip();

        SkDynamicMemoryWStream stream;
        SkJSONWriter writer(&stream, SkSerialProcs{}, SkJSONWriter::Mode::kFast);
        writer.beginObject();
        writer.appendName("ViewMatrix");
        DrawCommand::MakeJsonMatrix44(writer, vm);
        writer.appendName("ClipRect");
        DrawCommand::MakeJsonIRect(writer, clip);
        writer.endObject();
        writer.flush();
        auto skdata = stream.detachAsData();
        return std::string(reinterpret_cast<const char*>(skdata->data()), skdata->size());
    }

    void changeFrame(int index) { skia_rs_wasm_canvaskit_debugger_change_frame(fState, index); }

    std::string getImageResource(int index) {
        sk_sp<SkData> pngData = SkPngEncoder::Encode(nullptr, fImages[index].get(), {});
        WasmCanvasKitBytes uriBytes{};
        if (!skia_rs_wasm_canvaskit_encode_png_data_uri(
                    pngData->bytes(), pngData->size(), &uriBytes)) {
            return "";
        }
        std::string result(reinterpret_cast<const char*>(uriBytes.ptr), uriBytes.len);
        skia_rs_wasm_canvaskit_free_bytes(uriBytes);
        return result;
    }

    int getImageCount() { return static_cast<int>(fImages.size()); }

    ImageInfoNoColorspace getImageInfo(int index) {
        return toImageInfoNoColorspace(fImages[index]->imageInfo());
    }

    JSObject imageUseInfo(int framenumber, int nodeid) {
        JSObject result = emscripten::val::object();
        DebugCanvas* debugCanvas = frames[framenumber].get();
        if (nodeid >= 0) {
            debugCanvas = fLayerManager->getEventDebugCanvas(nodeid, framenumber);
        }
        const auto& map = debugCanvas->getImageIdToCommandMap(udm);
        for (auto it = map.begin(); it != map.end(); ++it) {
            JSArray list = emscripten::val::array();
            for (const int commandId : it->second) {
                list.call<void>("push", commandId);
            }
            result.set(std::to_string(it->first), list);
        }
        return result;
    }

    JSArray getLayerSummariesJs() {
        const int fp = skia_rs_wasm_canvaskit_debugger_current_frame(fState);
        JSArray result = emscripten::val::array();
        for (auto summary : fLayerManager->summarizeLayers(fp)) {
            result.call<void>("push", summary);
        }
        return result;
    }

    JSArray getLayerKeys() {
        JSArray result = emscripten::val::array();
        for (auto key : fLayerManager->getKeys()) {
            JSObject item = emscripten::val::object();
            item.set("frame", key.frame);
            item.set("nodeId", key.nodeId);
            result.call<void>("push", item);
        }
        return result;
    }

    void setInspectedLayer(int nodeId) {
        skia_rs_wasm_canvaskit_debugger_set_inspected_layer(fState, nodeId);
    }

    int findCommandByPixel(SkSurface* surface, int x, int y, int commandIndex) {
        SkColor finalColor = evaluateCommandColor(surface, commandIndex, x, y);
        WasmCanvasKitPixelSearch search{};
        skia_rs_wasm_canvaskit_pixel_search_init(commandIndex, finalColor, &search);
        int32_t mid = 0;
        while (skia_rs_wasm_canvaskit_pixel_search_next_probe(&search, &mid)) {
            const SkColor c = evaluateCommandColor(surface, mid, x, y);
            skia_rs_wasm_canvaskit_pixel_search_step(&search, mid, c);
        }
        drawTo(surface, commandIndex);
        return search.upper_bound;
    }

private:
    SkColor evaluateCommandColor(SkSurface* surface, int command, int x, int y) {
        drawTo(surface, command);
        SkColor c;
        SkImageInfo info = SkImageInfo::Make(1, 1, kRGBA_8888_SkColorType, kOpaque_SkAlphaType);
        SkPixmap pixmap(info, &c, 4);
        surface->readPixels(pixmap, x, y);
        return c;
    }

    std::unique_ptr<DebugCanvas> loadSingleFrame(SkMemoryStream* stream) {
        register_typeface();
        SkDeserialProcs procs;
        procs.fImageDataProc = deserializeImage;
        sk_sp<SkFontMgr> fallback = SkFontMgr_New_Custom_Empty();
        procs.fTypefaceCtx = &fallback;
        procs.fTypefaceStreamProc = deserializeTypeface;
        sk_sp<SkPicture> picture = SkPicture::MakeFromStream(stream, &procs);
        if (!picture) {
            SkDebugf("Unable to deserialze frame.\n");
            return nullptr;
        }
        SkDebugf("Parsed SKP file.\n");
        const SkIRect bounds = picture->cullRect().roundOut();
        auto debugCanvas = std::make_unique<DebugCanvas>(bounds);
        debugCanvas->drawPicture(picture);
        WasmCanvasKitIRect b{bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom};
        skia_rs_wasm_canvaskit_debugger_push_frame(fState, &b, debugCanvas->getSize());
        return debugCanvas;
    }

    std::string loadMultiFrame(SkMemoryStream* stream) {
        register_typeface();
        auto deserialContext = std::make_unique<SkSharingDeserialContext>();
        SkDeserialProcs procs;
        procs.fImageDataProc = SkSharingContext::deserializeImage;
        procs.fImageCtx = deserialContext.get();
        sk_sp<SkFontMgr> fallback = SkFontMgr_New_Custom_Empty();
        procs.fTypefaceCtx = &fallback;
        procs.fTypefaceStreamProc = deserializeTypeface;

        int page_count = SkMultiPictureDocument::ReadPageCount(stream);
        if (!page_count) {
            return "Not a MultiPictureDocument, MultiPictureDocument file version too old, or "
                   "MultiPictureDocument contained 0 frames.";
        }
        SkDebugf("Expecting %d frames\n", page_count);

        std::vector<SkDocumentPage> pages(page_count);
        if (!SkMultiPictureDocument::Read(stream, pages.data(), page_count, &procs)) {
            return "Reading frames from MultiPictureDocument failed";
        }

        fLayerManager = std::make_unique<DebugLayerManager>();
        int i = 0;
        for (const auto& page : pages) {
            const SkIRect bounds = page.fPicture->cullRect().roundOut();
            auto debugCanvas = std::make_unique<DebugCanvas>(bounds);
            debugCanvas->setLayerManagerAndFrame(fLayerManager.get(), i);
            debugCanvas->drawPicture(page.fPicture);

            WasmCanvasKitIRect b{bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom};
            skia_rs_wasm_canvaskit_debugger_push_frame(fState, &b, debugCanvas->getSize());

            if (debugCanvas->getSize() <= 0) {
                SkDebugf("Skipped corrupted frame, had %d commands \n", debugCanvas->getSize());
                continue;
            }
            debugCanvas->setOverdrawViz(false);
            debugCanvas->setDrawGpuOpBounds(false);
            debugCanvas->setClipVizColor(SK_ColorTRANSPARENT);
            debugCanvas->setAndroidClipViz(false);
            frames.push_back(std::move(debugCanvas));
            i++;
        }
        fImages = deserialContext->fImages;
        udm.indexImages(fImages);
        return "";
    }

    std::vector<std::unique_ptr<DebugCanvas>> frames;
    std::vector<sk_sp<SkImage>> fImages;
    UrlDataManager udm;
    std::unique_ptr<DebugLayerManager> fLayerManager;
    WasmCanvasKitDebuggerState* fState;
};

}  // namespace

using namespace emscripten;

EMSCRIPTEN_BINDINGS(my_module) {
    function("MinVersion", &MinVersion);

    class_<SkpDebugPlayer>("SkpDebugPlayer")
            .constructor<>()
            .function("changeFrame", &SkpDebugPlayer::changeFrame)
            .function("deleteCommand", &SkpDebugPlayer::deleteCommand)
            .function("draw", &SkpDebugPlayer::draw, allow_raw_pointers())
            .function("drawTo", &SkpDebugPlayer::drawTo, allow_raw_pointers())
            .function("findCommandByPixel",
                      &SkpDebugPlayer::findCommandByPixel,
                      allow_raw_pointers())
            .function("getBounds", &SkpDebugPlayer::getBounds)
            .function("getBoundsForFrame", &SkpDebugPlayer::getBoundsForFrame)
            .function("getFrameCount", &SkpDebugPlayer::getFrameCount)
            .function("getImageResource", &SkpDebugPlayer::getImageResource)
            .function("getImageCount", &SkpDebugPlayer::getImageCount)
            .function("getImageInfo", &SkpDebugPlayer::getImageInfo)
            .function("getLayerKeys", &SkpDebugPlayer::getLayerKeys)
            .function("getLayerSummariesJs", &SkpDebugPlayer::getLayerSummariesJs)
            .function("getSize", &SkpDebugPlayer::getSize)
            .function("imageUseInfo", &SkpDebugPlayer::imageUseInfo)
            .function("imageUseInfoForFrameJs",
                      optional_override([](SkpDebugPlayer& self, const int frame) -> JSObject {
                          return self.imageUseInfo(frame, -1);
                      }))
            .function("jsonCommandList", &SkpDebugPlayer::jsonCommandList, allow_raw_pointers())
            .function("lastCommandInfo", &SkpDebugPlayer::lastCommandInfo)
            .function("loadSkp", &SkpDebugPlayer::loadSkp, allow_raw_pointers())
            .function("setClipVizColor", &SkpDebugPlayer::setClipVizColor)
            .function("setCommandVisibility", &SkpDebugPlayer::setCommandVisibility)
            .function("setGpuOpBounds", &SkpDebugPlayer::setGpuOpBounds)
            .function("setInspectedLayer", &SkpDebugPlayer::setInspectedLayer)
            .function("setOriginVisible", &SkpDebugPlayer::setOriginVisible)
            .function("setOverdrawVis", &SkpDebugPlayer::setOverdrawVis)
            .function("setAndroidClipViz", &SkpDebugPlayer::setAndroidClipViz);

    value_object<SkIRect>("SkIRect")
            .field("fLeft", &SkIRect::fLeft)
            .field("fTop", &SkIRect::fTop)
            .field("fRight", &SkIRect::fRight)
            .field("fBottom", &SkIRect::fBottom);

    register_vector<DebugLayerManager::LayerSummary>("VectorLayerSummary");
    value_object<DebugLayerManager::LayerSummary>("LayerSummary")
            .field("nodeId", &DebugLayerManager::LayerSummary::nodeId)
            .field("frameOfLastUpdate", &DebugLayerManager::LayerSummary::frameOfLastUpdate)
            .field("fullRedraw", &DebugLayerManager::LayerSummary::fullRedraw)
            .field("layerWidth", &DebugLayerManager::LayerSummary::layerWidth)
            .field("layerHeight", &DebugLayerManager::LayerSummary::layerHeight);

    value_object<ImageInfoNoColorspace>("ImageInfoNoColorspace")
            .field("width", &ImageInfoNoColorspace::width)
            .field("height", &ImageInfoNoColorspace::height)
            .field("colorType", &ImageInfoNoColorspace::colorType)
            .field("alphaType", &ImageInfoNoColorspace::alphaType);
}

#endif  // defined(CK_ENABLE_DEBUGGER)

// ============================================================================
// 2. Viewer bindings (`modules/canvaskit/viewer_bindings.cpp`)
// ============================================================================
#if defined(CK_ENABLE_VIEWER)

#include "include/core/SkCanvas.h"
#include "include/core/SkStream.h"
#include "include/core/SkSurface.h"
#include "tools/skui/InputState.h"
#include "tools/skui/ModifierKey.h"
#include "tools/viewer/SKPSlide.h"
#include "tools/viewer/SampleSlide.h"
#include "tools/viewer/SvgSlide.h"

#include <GLES3/gl3.h>
#include <emscripten.h>
#include <emscripten/bind.h>
#include <string>

namespace {

sk_sp<Slide> MakeSlide(std::string name) {
    const int32_t kind = skia_rs_wasm_canvaskit_resolve_viewer_slide(name.c_str(), name.size());
    if (kind == 1) {
        extern Sample* MakePathTextSample();
        return sk_make_sp<SampleSlide>(MakePathTextSample);
    }
    if (kind == 2) {
        extern Sample* MakeTessellatedWedgeSample();
        return sk_make_sp<SampleSlide>(MakeTessellatedWedgeSample);
    }
    return nullptr;
}

sk_sp<Slide> MakeSkpSlide(std::string name, std::string skpData) {
    auto stream = std::make_unique<SkMemoryStream>(skpData.data(), skpData.size(), true);
    return sk_make_sp<SKPSlide>(SkString(name.c_str()), std::move(stream));
}

sk_sp<Slide> MakeSvgSlide(std::string name, std::string svgText) {
    auto stream = std::make_unique<SkMemoryStream>(svgText.data(), svgText.size(), true);
    return sk_make_sp<SvgSlide>(SkString(name.c_str()), std::move(stream));
}

}  // namespace

EMSCRIPTEN_BINDINGS(Viewer) {
    using namespace emscripten;
    function("MakeSlide", &MakeSlide);
    function("MakeSkpSlide", &MakeSkpSlide);
    function("MakeSvgSlide", &MakeSvgSlide);
    class_<Slide>("Slide")
            .smart_ptr<sk_sp<Slide>>("sk_sp<Slide>")
            .function("load", &Slide::load)
            .function("animate", &Slide::animate)
            .function("draw",
                      optional_override([](Slide& self, SkCanvas& canvas) { self.draw(&canvas); }))
            .function("onChar", &Slide::onChar)
            .function("onMouse", &Slide::onMouse);
    enum_<skui::InputState>("InputState")
            .value("Down", skui::InputState::kDown)
            .value("Up", skui::InputState::kUp)
            .value("Move", skui::InputState::kMove)
            .value("Right", skui::InputState::kRight)
            .value("Left", skui::InputState::kLeft);
    enum_<skui::ModifierKey>("ModifierKey")
            .value("None", skui::ModifierKey::kNone)
            .value("Shift", skui::ModifierKey::kShift)
            .value("Control", skui::ModifierKey::kControl)
            .value("Option", skui::ModifierKey::kOption)
            .value("Command", skui::ModifierKey::kCommand)
            .value("FirstPress", skui::ModifierKey::kFirstPress);
}

#endif  // defined(CK_ENABLE_VIEWER)

// ============================================================================
// 3. GM & Test runner bindings (`modules/canvaskit/gm_bindings.cpp`)
// ============================================================================
#if defined(CK_ENABLE_GM_TESTS)

#include "gm/gm.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkStream.h"
#include "include/core/SkSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/gpu/ganesh/gl/GrGLDirectContext.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
#include "include/gpu/ganesh/gl/GrGLTypes.h"
#include "modules/canvaskit/WasmCommon.h"
#include "src/core/SkMD5.h"
#include "tests/Test.h"
#include "tests/TestHarness.h"
#include "tools/HashAndEncode.h"
#include "tools/ResourceFactory.h"
#include "tools/flags/CommandLineFlags.h"
#include "tools/fonts/FontToolUtils.h"
#include "tools/gpu/ContextType.h"

#include <emscripten.h>
#include <emscripten/bind.h>
#include <emscripten/html5.h>
#include <map>
#include <string>

namespace {

WasmCanvasKitGmState* get_gm_state() {
    static WasmCanvasKitGmState* state = skia_rs_wasm_canvaskit_gm_state_create();
    return state;
}

JSArray ListGMs() {
    SkDebugf("Listing GMs\n");
    JSArray gms = emscripten::val::array();
    for (const skiagm::GMFactory& fact : skiagm::GMRegistry::Range()) {
        std::unique_ptr<skiagm::GM> gm(fact());
        SkDebugf("gm %s\n", gm->getName().c_str());
        gms.call<void>("push", std::string(gm->getName().c_str()));
    }
    return gms;
}

std::unique_ptr<skiagm::GM> getGMWithName(const std::string& name) {
    for (const skiagm::GMFactory& fact : skiagm::GMRegistry::Range()) {
        std::unique_ptr<skiagm::GM> gm(fact());
        if (gm->getName().c_str() == name) {
            return gm;
        }
    }
    return nullptr;
}

sk_sp<GrDirectContext> MakeGrContext(EMSCRIPTEN_WEBGL_CONTEXT_HANDLE context) {
    EMSCRIPTEN_RESULT r = emscripten_webgl_make_context_current(context);
    if (r < 0) {
        printf("failed to make webgl context current %d\n", r);
        return nullptr;
    }
    auto interface = GrGLMakeNativeInterface();
    return GrDirectContexts::MakeGL(interface);
}

void LoadKnownDigest(std::string md5) {
    skia_rs_wasm_canvaskit_gm_load_known_digest(get_gm_state(), md5.c_str(), md5.size());
}

std::map<std::string, sk_sp<SkData>> gResources;

sk_sp<SkData> getResource(const char* name) {
    auto it = gResources.find(name);
    if (it == gResources.end()) {
        SkDebugf("Resource %s not found\n", name);
        return nullptr;
    }
    return it->second;
}

void LoadResource(std::string name, WASMPointerU8 bPtr, size_t len) {
    const uint8_t* bytes = reinterpret_cast<const uint8_t*>(bPtr);
    gResources[name] = SkData::MakeFromMalloc(bytes, len);
    if (!gResourceFactory) {
        gResourceFactory = getResource;
    }
}

JSObject RunGM(sk_sp<GrDirectContext> ctx, std::string name) {
    JSObject result = emscripten::val::object();
    auto gm = getGMWithName(name);
    if (!gm) {
        SkDebugf("Could not find gm with name %s\n", name.c_str());
        return result;
    }
    SkISize size = gm->getISize();
    SkImageInfo info =
            SkImageInfo::Make(size, SkColorType::kN32_SkColorType, SkAlphaType::kPremul_SkAlphaType);
    sk_sp<SkSurface> surface(SkSurfaces::RenderTarget(
            ctx.get(), skgpu::Budgeted::kYes, info, 0, kBottomLeft_GrSurfaceOrigin, nullptr, true));
    if (!surface) {
        SkDebugf("Could not make surface\n");
        return result;
    }
    auto canvas = surface->getCanvas();
    gm->onceBeforeDraw();
    SkString msg;
    auto gpuSetupResult = gm->gpuSetup(canvas, &msg);
    if (gpuSetupResult != skiagm::DrawResult::kOk) {
        if (gpuSetupResult == skiagm::DrawResult::kFail) {
            SkDebugf("Error with gpu setup for gm %s: %s\n", name.c_str(), msg.c_str());
        }
        return result;
    }
    auto drawResult = gm->draw(canvas, &msg);
    if (drawResult != skiagm::DrawResult::kOk) {
        if (drawResult == skiagm::DrawResult::kFail) {
            SkDebugf("Error with gm %s: %s\n", name.c_str(), msg.c_str());
        }
        return result;
    }
    ctx->flushAndSubmit(surface.get(), GrSyncCpu::kYes);

    SkBitmap bitmap;
    bitmap.allocPixels(info);
    if (!canvas->readPixels(bitmap, 0, 0)) {
        SkDebugf("Could not read pixels back\n");
        return result;
    }

    auto hashAndEncode = std::make_unique<HashAndEncode>(bitmap);
    SkMD5 hash;
    hashAndEncode->feedHash(&hash);
    SkMD5::Digest digest = hash.finish();
    char md5Hex[33] = {};
    skia_rs_wasm_canvaskit_format_md5_hex(digest.data, md5Hex);

    if (skia_rs_wasm_canvaskit_gm_record_digest_is_novel(get_gm_state(), md5Hex, 32)) {
        SkDynamicMemoryWStream stream;
        CommandLineFlags::StringArray empty;
        hashAndEncode->encodePNG(&stream, md5Hex, empty, empty);
        auto data = stream.detachAsData();
        Uint8Array pngData =
                emscripten::val(typed_memory_view(data->size(), data->bytes()))
                        .call<Uint8Array>("slice");
        result.set("png", pngData);
    }
    result.set("hash", md5Hex);
    return result;
}

JSArray ListTests() {
    SkDebugf("Listing Tests\n");
    JSArray tests = emscripten::val::array();
    for (auto test : skiatest::TestRegistry::Range()) {
        SkDebugf("test %s\n", test.fName);
        tests.call<void>("push", std::string(test.fName));
    }
    return tests;
}

skiatest::Test getTestWithName(const std::string& name, bool* ok) {
    for (auto test : skiatest::TestRegistry::Range()) {
        if (name == test.fName) {
            *ok = true;
            return test;
        }
    }
    *ok = false;
    return skiatest::Test::MakeCPU(nullptr, nullptr);
}

struct WasmReporter : public skiatest::Reporter {
    WasmReporter(std::string name, JSObject result) : fName(std::move(name)), fResult(result) {}
    void reportFailed(const skiatest::Failure& failure) override {
        SkDebugf("Test %s failed: %s\n", fName.c_str(), failure.toString().c_str());
        fResult.set("result", "failed");
        fResult.set("msg", failure.toString().c_str());
    }
    std::string fName;
    JSObject fResult;
};

JSObject RunTest(std::string name) {
    JSObject result = emscripten::val::object();
    bool ok = false;
    auto test = getTestWithName(name, &ok);
    if (!ok) {
        SkDebugf("Could not find test with name %s\n", name.c_str());
        return result;
    }
    GrContextOptions grOpts;
    if (test.fTestType == skiatest::TestType::kGanesh) {
        result.set("result", "passed");
        WasmReporter reporter(name, result);
        test.modifyGrContextOptions(&grOpts);
        test.ganesh(&reporter, grOpts);
        return result;
    } else if (test.fTestType == skiatest::TestType::kGraphite) {
        SkDebugf("Graphite test %s not yet supported\n", name.c_str());
        return result;
    }
    result.set("result", "passed");
    WasmReporter reporter(name, result);
    test.cpu(&reporter);
    return result;
}

class WasmWebGlTestContext : public sk_gpu_test::GLTestContext {
public:
    WasmWebGlTestContext() {}
    ~WasmWebGlTestContext() override { this->teardown(); }
    std::unique_ptr<GLTestContext> makeNew() const override { return nullptr; }
    void onPlatformMakeNotCurrent() const override {}
    void onPlatformMakeCurrent() const override {}
    std::function<void()> onPlatformGetAutoContextRestore() const override { return nullptr; }
    GrGLFuncPtr onPlatformGetProcAddress(const char*) const override { return nullptr; }
};

int32_t to_rust_backend(skgpu::ContextType ct) {
    if (ct == skgpu::ContextType::kMock) {
        return 1;
    }
    if (skgpu::ganesh::ContextTypeBackend(ct) == GrBackendApi::kOpenGL) {
        return 0;
    }
    return 6;
}

}  // namespace

namespace skiatest {
using ContextType = skgpu::ContextType;
bool IsGLContextType(skgpu::ContextType ct) {
    return skia_rs_wasm_canvaskit_gm_context_is_gl(to_rust_backend(ct));
}
bool IsMockContextType(skgpu::ContextType ct) {
    return skia_rs_wasm_canvaskit_gm_context_is_mock(to_rust_backend(ct));
}
bool IsVulkanContextType(ContextType) { return false; }
bool IsMetalContextType(ContextType) { return false; }
bool IsDirect3DContextType(ContextType) { return false; }
bool IsDawnContextType(ContextType) { return false; }

void RunWithGaneshTestContexts(GrContextTestFn* testFn,
                               ContextTypeFilterFn* filter,
                               Reporter* reporter,
                               const GrContextOptions& options) {
    for (auto contextType : {skgpu::ContextType::kGLES, skgpu::ContextType::kMock}) {
        if (filter && !(*filter)(contextType)) {
            continue;
        }
        sk_gpu_test::GrContextFactory factory(options);
        sk_gpu_test::ContextInfo ctxInfo = factory.getContextInfo(contextType);
        REPORTER_ASSERT(reporter, ctxInfo.directContext() != nullptr);
        if (!ctxInfo.directContext()) {
            return;
        }
        ctxInfo.testContext()->makeCurrent();
        (*testFn)(reporter, ctxInfo);
        ctxInfo.directContext()->flushAndSubmit(GrSyncCpu::kYes);
    }
}
}  // namespace skiatest

namespace sk_gpu_test {
GLTestContext* CreatePlatformGLTestContext(GrGLStandard, GLTestContext*) {
    return new WasmWebGlTestContext();
}
}  // namespace sk_gpu_test

void Init() { ToolUtils::UsePortableFontMgr(); }

TestHarness CurrentTestHarness() { return TestHarness::kWasmGMTests; }

EMSCRIPTEN_BINDINGS(GMs) {
    using namespace emscripten;
    function("Init", &Init);
    function("ListGMs", &ListGMs);
    function("ListTests", &ListTests);
    function("LoadKnownDigest", &LoadKnownDigest);
    function("_LoadResource", &LoadResource);
    function("MakeGrContext", &MakeGrContext);
    function("RunGM", &RunGM);
    function("RunTest", &RunTest);

    class_<GrDirectContext>("GrDirectContext")
            .smart_ptr<sk_sp<GrDirectContext>>("sk_sp<GrDirectContext>");
}

#endif  // defined(CK_ENABLE_GM_TESTS)

// ============================================================================
// 4. WASM SIMD Capabilities Harness (`simd_float_capabilities.cpp` &
//    `simd_int_capabilities.cpp`)
// ============================================================================
#if defined(CK_ENABLE_SIMD_CAPABILITIES_TEST)

#include <cstdio>

int main() {
    const float f1[4] = {11.0f, -22.0f, 33.0f, -44.0f};
    const float f2[4] = {-0.5f, 100.5f, 100.5f, -0.5f};
    float fout[4] = {};
    const int32_t i1[4] = {3, 7, 11, 23};
    const int32_t i2[4] = {1, 9, 27, 41};
    int32_t iout[4] = {};

    // Query and verify f32x4 Add (op=1) and i32x4 Max (op=21) via Rust SIMD capability engine.
    const int32_t fAddCap = skia_rs_wasm_canvaskit_query_simd_capability(0, 1);
    const int32_t iMaxCap = skia_rs_wasm_canvaskit_query_simd_capability(1, 21);
    skia_rs_wasm_canvaskit_eval_simd_f32x4(1, f1, f2, fout);
    skia_rs_wasm_canvaskit_eval_simd_i32x4(21, i1, i2, iout);
    std::printf("f32x4 add cap=%d result={%f, %f, %f, %f}\n",
                fAddCap, fout[0], fout[1], fout[2], fout[3]);
    std::printf("i32x4 max cap=%d result={%d, %d, %d, %d}\n",
                iMaxCap, iout[0], iout[1], iout[2], iout[3]);
    return 0;
}

#endif  // defined(CK_ENABLE_SIMD_CAPABILITIES_TEST)
