/*
 * Safe Rust bridge for all 3 library utility source files in modules/skottie/utils/
 * (Phase 5.16 `skia-rs-skottie-core`, modules/skottie:utils):
 *
 *   utils/SkottieUtils.cpp
 *   utils/TextEditor.cpp
 *   utils/TextPreshape.cpp
 *
 * CustomPropertyManager key/path resolution, TextEditor UTF-8 navigation,
 * selection normalization, closest-glyph hit testing, cursor blink & layout,
 * and TextPreshape font sizing/naming/quad-to-cubic Lottie tangent conversion
 * execute in safe `#![forbid(unsafe_code)]` Rust (`skia-rs-skottie-core`).
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/include/TextShaper.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/text/TextValue.h"
#include "modules/skottie/utils/SkottieUtils.h"
#include "modules/skottie/utils/TextEditor.h"
#include "modules/skottie/utils/TextPreshape.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkUTF.h"
#include "tools/skui/InputState.h"

#include <algorithm>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iostream>
#include <string>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <utility>
#include <vector>

namespace {

struct SkiaRsCursorLayout {
    float cscale;
    float cxpos;
    float cypos;
    float inner_width;
    float outer_width;
};

using SkiaRsStrCb = void (*)(void*, const uint8_t*, size_t);

void assign_std_string(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(ptr), len);
}

void assign_sk_string(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<SkString*>(ctx)->set(reinterpret_cast<const char*>(ptr), len);
}

} // namespace

extern "C" {

bool skia_rs_skottie_core_accept_property_key(bool collapse_mode,
                                              const uint8_t* prefix, size_t prefix_len,
                                              const uint8_t* name, size_t name_len,
                                              const uint8_t* current_node, size_t current_node_len,
                                              const uint8_t* suffix, size_t suffix_len,
                                              SkiaRsStrCb cb, void* ctx);
void skia_rs_skottie_core_push_node_path(const uint8_t* current_node, size_t current_node_len,
                                         const uint8_t* node_name, size_t node_name_len,
                                         SkiaRsStrCb cb, void* ctx);
void skia_rs_skottie_core_pop_node_path(const uint8_t* current_node, size_t current_node_len,
                                        const uint8_t* node_name, size_t node_name_len,
                                        SkiaRsStrCb cb, void* ctx);

size_t skia_rs_skottie_core_next_utf8_index(const uint8_t* bytes, size_t len, size_t index);
size_t skia_rs_skottie_core_prev_utf8_index(const uint8_t* bytes, size_t len, size_t index);
void skia_rs_skottie_core_normalize_selection(size_t a, size_t b, size_t* out_lo, size_t* out_hi);
size_t skia_rs_skottie_core_closest_glyph_index(const float (*centers)[2], size_t count,
                                                float px, float py);
bool skia_rs_skottie_core_cursor_blink_visible(int64_t elapsed_ms);
size_t skia_rs_skottie_core_cursor_glyph_index(size_t cursor_idx, size_t prev_utf8_idx,
                                               const size_t* clusters, size_t count);
SkiaRsCursorLayout skia_rs_skottie_core_compute_cursor_layout(float text_size, float scale,
                                                              size_t cursor_idx,
                                                              float glyph_advance,
                                                              float cursor_bounds_w,
                                                              float cursor_bounds_h,
                                                              float cursor_weight);

void skia_rs_skottie_core_preshaped_font_name(const uint8_t* font_name, size_t font_name_len,
                                              SkiaRsStrCb cb, void* ctx);
float skia_rs_skottie_core_preshape_clamp_font_size(float size);
float skia_rs_skottie_core_preshape_glyph_scale(float font_size);
void skia_rs_skottie_core_quad_to_lottie_tangents(float p0x, float p0y,
                                                  float p1x, float p1y,
                                                  float p2x, float p2y,
                                                  float* out_ox, float* out_oy,
                                                  float* out_ix, float* out_iy);

} // extern "C"

// ============================================================================
// 1. SkottieUtils.cpp
// ============================================================================

namespace skottie_utils {

class CustomPropertyManager::PropertyInterceptor final : public skottie::PropertyObserver {
public:
    explicit PropertyInterceptor(CustomPropertyManager* mgr) : fMgr(mgr) {}

    void onColorProperty(const char node_name[],
                         const LazyHandle<skottie::ColorPropertyHandle>& c) override {
        const auto key = fMgr->acceptKey(node_name, ".Color");
        if (!key.empty()) {
            fMgr->fColorMap[key].push_back(c());
        }
    }

    void onOpacityProperty(const char node_name[],
                           const LazyHandle<skottie::OpacityPropertyHandle>& o) override {
        const auto key = fMgr->acceptKey(node_name, ".Opacity");
        if (!key.empty()) {
            fMgr->fOpacityMap[key].push_back(o());
        }
    }

    void onTransformProperty(const char node_name[],
                             const LazyHandle<skottie::TransformPropertyHandle>& t) override {
        const auto key = fMgr->acceptKey(node_name, ".Transform");
        if (!key.empty()) {
            fMgr->fTransformMap[key].push_back(t());
        }
    }

    void onTextProperty(const char node_name[],
                        const LazyHandle<skottie::TextPropertyHandle>& t) override {
        const auto key = fMgr->acceptKey(node_name, ".Text");
        if (!key.empty()) {
            fMgr->fTextMap[key].push_back(t());
        }
    }

    void onEnterNode(const char node_name[], PropertyObserver::NodeType node_type) override {
        if (node_name == nullptr) {
            return;
        }
        std::string next;
        skia_rs_skottie_core_push_node_path(
            reinterpret_cast<const uint8_t*>(fMgr->fCurrentNode.data()), fMgr->fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(node_name), std::strlen(node_name),
            assign_std_string, &next);
        fMgr->fCurrentNode = std::move(next);
    }

    void onLeavingNode(const char node_name[], PropertyObserver::NodeType node_type) override {
        if (node_name == nullptr) {
            return;
        }
        std::string next;
        skia_rs_skottie_core_pop_node_path(
            reinterpret_cast<const uint8_t*>(fMgr->fCurrentNode.data()), fMgr->fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(node_name), std::strlen(node_name),
            assign_std_string, &next);
        fMgr->fCurrentNode = std::move(next);
    }

private:
    CustomPropertyManager* fMgr;
};

class CustomPropertyManager::MarkerInterceptor final : public skottie::MarkerObserver {
public:
    explicit MarkerInterceptor(CustomPropertyManager* mgr) : fMgr(mgr) {}

    void onMarker(const char name[], float t0, float t1) override {
        fMgr->fMarkers.push_back({ std::string(name), t0, t1 });
    }

private:
    CustomPropertyManager* fMgr;
};

CustomPropertyManager::CustomPropertyManager(Mode mode, const char* prefix)
    : fMode(mode)
    , fPrefix(prefix ? prefix : "$")
    , fPropertyInterceptor(sk_make_sp<PropertyInterceptor>(this))
    , fMarkerInterceptor(sk_make_sp<MarkerInterceptor>(this)) {}

CustomPropertyManager::~CustomPropertyManager() = default;

std::string CustomPropertyManager::acceptKey(const char* name, const char* suffix) const {
    if (!name) {
        return std::string();
    }
    std::string out;
    if (!skia_rs_skottie_core_accept_property_key(
            fMode == Mode::kCollapseProperties,
            reinterpret_cast<const uint8_t*>(fPrefix.c_str()), fPrefix.size(),
            reinterpret_cast<const uint8_t*>(name), std::strlen(name),
            reinterpret_cast<const uint8_t*>(fCurrentNode.data()), fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(suffix ? suffix : ""),
            suffix ? std::strlen(suffix) : 0,
            assign_std_string, &out)) {
        return std::string();
    }
    return out;
}

sk_sp<skottie::PropertyObserver> CustomPropertyManager::getPropertyObserver() const {
    return fPropertyInterceptor;
}

sk_sp<skottie::MarkerObserver> CustomPropertyManager::getMarkerObserver() const {
    return fMarkerInterceptor;
}

template <typename T>
std::vector<CustomPropertyManager::PropKey>
CustomPropertyManager::getProps(const PropMap<T>& container) const {
    std::vector<PropKey> props;
    for (const auto& prop_list : container) {
        SkASSERT(!prop_list.second.empty());
        props.push_back(prop_list.first);
    }
    return props;
}

template <typename V, typename T>
V CustomPropertyManager::get(const PropKey& key, const PropMap<T>& container) const {
    auto prop_group = container.find(key);
    return prop_group == container.end()
        ? V()
        : prop_group->second.front()->get();
}

template <typename T>
std::unique_ptr<T> CustomPropertyManager::getHandle(const PropKey& key,
                                                    size_t index,
                                                    const PropMap<T>& container) const {
    auto prop_group = container.find(key);
    if (prop_group == container.end() || index >= prop_group->second.size()) {
        return nullptr;
    }
    return std::make_unique<T>(*prop_group->second[index]);
}

template <typename V, typename T>
bool CustomPropertyManager::set(const PropKey& key, const V& val, const PropMap<T>& container) {
    auto prop_group = container.find(key);
    if (prop_group == container.end()) {
        return false;
    }
    for (auto& handle : prop_group->second) {
        handle->set(val);
    }
    return true;
}

std::vector<CustomPropertyManager::PropKey>
CustomPropertyManager::getColorProps() const {
    return this->getProps(fColorMap);
}

skottie::ColorPropertyValue CustomPropertyManager::getColor(const PropKey& key) const {
    return this->get<skottie::ColorPropertyValue>(key, fColorMap);
}

std::unique_ptr<skottie::ColorPropertyHandle>
CustomPropertyManager::getColorHandle(const PropKey& key, size_t index) const {
    return this->getHandle(key, index, fColorMap);
}

bool CustomPropertyManager::setColor(const PropKey& key, const skottie::ColorPropertyValue& c) {
    return this->set(key, c, fColorMap);
}

std::vector<CustomPropertyManager::PropKey>
CustomPropertyManager::getOpacityProps() const {
    return this->getProps(fOpacityMap);
}

skottie::OpacityPropertyValue CustomPropertyManager::getOpacity(const PropKey& key) const {
    return this->get<skottie::OpacityPropertyValue>(key, fOpacityMap);
}

std::unique_ptr<skottie::OpacityPropertyHandle>
CustomPropertyManager::getOpacityHandle(const PropKey& key, size_t index) const {
    return this->getHandle(key, index, fOpacityMap);
}

bool CustomPropertyManager::setOpacity(const PropKey& key, const skottie::OpacityPropertyValue& o) {
    return this->set(key, o, fOpacityMap);
}

std::vector<CustomPropertyManager::PropKey>
CustomPropertyManager::getTransformProps() const {
    return this->getProps(fTransformMap);
}

skottie::TransformPropertyValue CustomPropertyManager::getTransform(const PropKey& key) const {
    return this->get<skottie::TransformPropertyValue>(key, fTransformMap);
}

std::unique_ptr<skottie::TransformPropertyHandle>
CustomPropertyManager::getTransformHandle(const PropKey& key, size_t index) const {
    return this->getHandle(key, index, fTransformMap);
}

bool CustomPropertyManager::setTransform(const PropKey& key,
                                         const skottie::TransformPropertyValue& t) {
    return this->set(key, t, fTransformMap);
}

std::vector<CustomPropertyManager::PropKey>
CustomPropertyManager::getTextProps() const {
    return this->getProps(fTextMap);
}

skottie::TextPropertyValue CustomPropertyManager::getText(const PropKey& key) const {
    return this->get<skottie::TextPropertyValue>(key, fTextMap);
}

std::unique_ptr<skottie::TextPropertyHandle>
CustomPropertyManager::getTextHandle(const PropKey& key, size_t index) const {
    return this->getHandle(key, index, fTextMap);
}

bool CustomPropertyManager::setText(const PropKey& key, const skottie::TextPropertyValue& o) {
    return this->set(key, o, fTextMap);
}

namespace {

class ExternalAnimationLayer final : public skottie::ExternalLayer {
public:
    ExternalAnimationLayer(sk_sp<skottie::Animation> anim, const SkSize& size)
        : fAnimation(std::move(anim))
        , fSize(size) {}

private:
    void render(SkCanvas* canvas, double t) override {
        fAnimation->seekFrameTime(t);
        const auto flags = skottie::Animation::RenderFlag::kSkipTopLevelIsolation;
        const auto dst_rect = SkRect::MakeSize(fSize);
        fAnimation->render(canvas, &dst_rect, flags);
    }

    const sk_sp<skottie::Animation> fAnimation;
    const SkSize                    fSize;
};

} // namespace

ExternalAnimationPrecompInterceptor::ExternalAnimationPrecompInterceptor(
        sk_sp<skresources::ResourceProvider> rprovider,
        const char prefixp[])
    : fResourceProvider(std::move(rprovider))
    , fPrefix(prefixp) {}

ExternalAnimationPrecompInterceptor::~ExternalAnimationPrecompInterceptor() = default;

sk_sp<skottie::ExternalLayer> ExternalAnimationPrecompInterceptor::onLoadPrecomp(
        const char[], const char name[], const SkSize& size) {
    if (0 != std::strncmp(name, fPrefix.c_str(), fPrefix.size())) {
        return nullptr;
    }

    auto data = fResourceProvider->load("", name + fPrefix.size());
    if (!data) {
        return nullptr;
    }

    auto anim = skottie::Animation::Builder()
                    .setPrecompInterceptor(sk_ref_sp(this))
                    .setResourceProvider(fResourceProvider)
                    .make(static_cast<const char*>(data->data()), data->size());

    return anim ? sk_make_sp<ExternalAnimationLayer>(std::move(anim), size)
                : nullptr;
}

// ============================================================================
// 2. TextEditor.cpp
// ============================================================================

namespace {

SkPath make_cursor_path() {
    constexpr float kWidth  = 0.2f,
                    kHeight = 0.75f;

    SkPathBuilder p;
    p.moveTo(0, 0);
    p.lineTo(kWidth, 0);
    p.moveTo(kWidth / 2, 0);
    p.lineTo(kWidth / 2, kHeight);
    p.moveTo(0, kHeight);
    p.lineTo(kWidth, kHeight);

    return p.detach();
}

size_t next_utf8(const SkString& str, size_t index) {
    SkASSERT(index < str.size());
    return skia_rs_skottie_core_next_utf8_index(
        reinterpret_cast<const uint8_t*>(str.c_str()), str.size(), index);
}

size_t prev_utf8(const SkString& str, size_t index) {
    SkASSERT(index > 0);
    return skia_rs_skottie_core_prev_utf8_index(
        reinterpret_cast<const uint8_t*>(str.c_str()), str.size(), index);
}

} // namespace

TextEditor::TextEditor(
        std::unique_ptr<skottie::TextPropertyHandle>&& prop,
        std::vector<std::unique_ptr<skottie::TextPropertyHandle>>&& deps)
    : fTextProp(std::move(prop))
    , fDependentProps(std::move(deps))
    , fCursorPath(make_cursor_path())
    , fCursorBounds(fCursorPath.computeTightBounds())
{}

TextEditor::~TextEditor() = default;

void TextEditor::toggleEnabled() {
    fEnabled = !fEnabled;

    auto txt = fTextProp->get();
    txt.fDecorator = fEnabled ? sk_ref_sp(this) : nullptr;
    fTextProp->set(txt);

    if (fEnabled) {
        fCursorIndex = txt.fText.size();
    }

    fTimeBase = std::chrono::steady_clock::now();
}

void TextEditor::setEnabled(bool enabled) {
    if (enabled != fEnabled) {
        this->toggleEnabled();
    }
}

std::tuple<size_t, size_t> TextEditor::currentSelection() const {
    size_t lo = 0, hi = 0;
    skia_rs_skottie_core_normalize_selection(std::get<0>(fSelection), std::get<1>(fSelection),
                                             &lo, &hi);
    return std::make_tuple(lo, hi);
}

size_t TextEditor::closestGlyph(const SkPoint& pt) const {
    std::vector<float[2]> centers(fGlyphData.size());
    for (size_t i = 0; i < fGlyphData.size(); ++i) {
        const SkPoint c = fGlyphData[i].fDevBounds.center();
        centers[i][0] = c.fX;
        centers[i][1] = c.fY;
    }
    return skia_rs_skottie_core_closest_glyph_index(
        centers.data(), centers.size(), pt.fX, pt.fY);
}

void TextEditor::drawCursor(SkCanvas* canvas, const TextInfo& tinfo) const {
    const auto now_ms = std::chrono::duration_cast<std::chrono::milliseconds>(
                            std::chrono::steady_clock::now() - fTimeBase).count();
    if (!skia_rs_skottie_core_cursor_blink_visible(static_cast<int64_t>(now_ms))) {
        return;
    }

    auto txt_prop = fTextProp->get();

    std::vector<size_t> clusters(tinfo.fGlyphs.size());
    for (size_t i = 0; i < tinfo.fGlyphs.size(); ++i) {
        clusters[i] = tinfo.fGlyphs[i].fCluster;
    }
    const size_t prev_idx = fCursorIndex ? prev_utf8(txt_prop.fText, fCursorIndex) : 0;
    const size_t glyph_index = skia_rs_skottie_core_cursor_glyph_index(
        fCursorIndex, prev_idx, clusters.data(), clusters.size());

    const auto layout = skia_rs_skottie_core_compute_cursor_layout(
        txt_prop.fTextSize, tinfo.fScale, fCursorIndex,
        tinfo.fGlyphs[glyph_index].fAdvance,
        fCursorBounds.width(), fCursorBounds.height(), fCursorWeight);

    const auto cpath = fCursorPath.makeTransform(
        SkMatrix::Translate(layout.cxpos, layout.cypos) *
        SkMatrix::Scale(layout.cscale, layout.cscale));

    SkPaint p;
    p.setAntiAlias(true);
    p.setStyle(SkPaint::kStroke_Style);
    p.setStrokeCap(SkPaint::kRound_Cap);

    SkAutoCanvasRestore acr(canvas, true);
    canvas->concat(tinfo.fGlyphs[glyph_index].fMatrix);

    p.setColor(SK_ColorWHITE);
    p.setStrokeWidth(layout.outer_width);
    canvas->drawPath(cpath, p);
    p.setColor(SK_ColorBLACK);
    p.setStrokeWidth(layout.inner_width);
    canvas->drawPath(cpath, p);
}

void TextEditor::updateDeps(const SkString& txt) {
    for (const auto& dep : fDependentProps) {
        auto txt_prop = dep->get();
        txt_prop.fText = txt;
        dep->set(txt_prop);
    }
}

void TextEditor::insertChar(SkUnichar c) {
    auto txt = fTextProp->get();
    const auto initial_size = txt.fText.size();

    txt.fText.insertUnichar(fCursorIndex, c);
    fCursorIndex += txt.fText.size() - initial_size;

    fTextProp->set(txt);
    this->updateDeps(txt.fText);
}

void TextEditor::deleteChars(size_t offset, size_t count) {
    auto txt = fTextProp->get();

    txt.fText.remove(offset, count);
    fTextProp->set(txt);
    this->updateDeps(txt.fText);

    fCursorIndex = offset;
}

bool TextEditor::deleteSelection() {
    const auto [glyph_sel_start, glyph_sel_end] = this->currentSelection();
    if (glyph_sel_start == glyph_sel_end) {
        return false;
    }

    const auto utf8_sel_start = fGlyphData[glyph_sel_start].fCluster,
               utf8_sel_end   = fGlyphData[glyph_sel_end  ].fCluster;
    SkASSERT(utf8_sel_start < utf8_sel_end);

    this->deleteChars(utf8_sel_start, utf8_sel_end - utf8_sel_start);

    fSelection = { 0, 0 };
    return true;
}

void TextEditor::onDecorate(SkCanvas* canvas, const TextInfo& tinfo) {
    const auto [sel_start, sel_end] = this->currentSelection();

    fGlyphData.clear();

    for (size_t i = 0; i < tinfo.fGlyphs.size(); ++i) {
        const auto& ginfo = tinfo.fGlyphs[i];

        SkAutoCanvasRestore acr(canvas, true);
        canvas->concat(ginfo.fMatrix);

        fGlyphData.push_back({
            canvas->getLocalToDevice().asM33().mapRect(ginfo.fBounds),
            ginfo.fCluster
        });

        if (i < sel_start || i >= sel_end) {
            continue;
        }

        static constexpr SkColor4f kSelectionColor{ 0, 0, 1, 0.4f };
        canvas->drawRect(ginfo.fBounds, SkPaint(kSelectionColor));
    }

    if (sel_start == sel_end) {
        this->drawCursor(canvas, tinfo);
    }
}

bool TextEditor::onMouseInput(SkScalar x, SkScalar y, skui::InputState state,
                              skui::ModifierKey) {
    if (!fEnabled || fGlyphData.empty()) {
        return false;
    }

    switch (state) {
    case skui::InputState::kDown: {
        fMouseDown = true;
        const auto closest = this->closestGlyph({ x, y });
        fSelection = { closest, closest };
    }   break;
    case skui::InputState::kUp:
        fMouseDown = false;
        break;
    case skui::InputState::kMove:
        if (fMouseDown) {
            const auto closest = this->closestGlyph({ x, y });
            std::get<1>(fSelection) = closest < std::get<0>(fSelection)
                                            ? closest
                                            : closest + 1;
        }
        break;
    default:
        break;
    }

    return true;
}

bool TextEditor::onCharInput(SkUnichar c) {
    if (!fEnabled || fGlyphData.empty()) {
        return false;
    }

    const auto& txt_str = fTextProp->get().fText;

    switch (c) {
    case '|':
        this->toggleEnabled();
        break;
    case ']': {
        if (fCursorIndex < txt_str.size()) {
            fCursorIndex = next_utf8(txt_str, fCursorIndex);
        }
    } break;
    case '[':
        if (fCursorIndex > 0) {
            fCursorIndex = prev_utf8(txt_str, fCursorIndex);
        }
        break;
    case '\\': {
        if (!this->deleteSelection() && fCursorIndex > 0) {
            const auto del_index = prev_utf8(txt_str, fCursorIndex),
                       del_count = fCursorIndex - del_index;
            this->deleteChars(del_index, del_count);
        }
    }   break;
    default:
        this->deleteSelection();
        this->insertChar(c);
        break;
    }

    fTimeBase = std::chrono::steady_clock::now();
    return true;
}

// ============================================================================
// 3. TextPreshape.cpp
// ============================================================================

namespace {

using ResourceProvider = skresources::ResourceProvider;
using skjson::ArrayValue;
using skjson::BoolValue;
using skjson::NumberValue;
using skjson::ObjectValue;
using skjson::StringValue;
using skjson::Value;

SkString preshapedFontName(const std::string_view& fontName) {
    SkString out;
    skia_rs_skottie_core_preshaped_font_name(
        reinterpret_cast<const uint8_t*>(fontName.data()), fontName.size(),
        assign_sk_string, &out);
    return out;
}

Value pathToLottie(const SkPath& path, SkArenaAlloc& alloc) {
    struct Contour {
        std::vector<SkPoint> verts, in_tan, out_tan;
        bool closed = false;

        void add(const SkPoint& v, const SkPoint& i, const SkPoint& o) {
            verts.push_back(v);
            in_tan.push_back(i);
            out_tan.push_back(o);
        }

        size_t size() const {
            SkASSERT(verts.size() == in_tan.size());
            SkASSERT(verts.size() == out_tan.size());
            return verts.size();
        }
    };

    std::vector<Contour> contours(1);

    for (const auto [verb, pts, weights] : SkPathPriv::Iterate(path)) {
        switch (verb) {
            case SkPathVerb::kMove:
                if (!contours.back().verts.empty()) {
                    contours.emplace_back();
                }
                contours.back().add(pts[0], { 0, 0 }, { 0, 0 });
                break;
            case SkPathVerb::kClose:
                SkASSERT(contours.back().size() > 0);
                contours.back().closed = true;
                break;
            case SkPathVerb::kLine:
                SkASSERT(contours.back().size() > 0);
                SkASSERT(pts[0] == contours.back().verts.back());
                contours.back().add(pts[1], { 0, 0 }, { 0, 0 });
                break;
            case SkPathVerb::kQuad: {
                SkASSERT(contours.back().size() > 0);
                SkASSERT(pts[0] == contours.back().verts.back());
                float ox = 0, oy = 0, ix = 0, iy = 0;
                skia_rs_skottie_core_quad_to_lottie_tangents(
                    pts[0].fX, pts[0].fY, pts[1].fX, pts[1].fY, pts[2].fX, pts[2].fY,
                    &ox, &oy, &ix, &iy);
                contours.back().out_tan.back() = { ox, oy };
                contours.back().add(pts[2], { ix, iy }, { 0, 0 });
                break;
            }
            case SkPathVerb::kCubic:
                SkASSERT(contours.back().size() > 0);
                SkASSERT(pts[0] == contours.back().verts.back());
                contours.back().out_tan.back() = pts[1] - pts[0];
                contours.back().add(pts[3], pts[2] - pts[3], { 0, 0 });
                break;
            case SkPathVerb::kConic:
                SkDebugf("Unexpected conic verb!\n");
                break;
        }
    }

    auto ptsToLottie = [](const std::vector<SkPoint>& v, SkArenaAlloc& alloc) {
        std::vector<Value> vec(v.size());
        for (size_t i = 0; i < v.size(); ++i) {
            Value fields[] = { NumberValue(v[i].fX), NumberValue(v[i].fY) };
            vec[i] = ArrayValue(fields, std::size(fields), alloc);
        }
        return ArrayValue(vec.data(), vec.size(), alloc);
    };

    std::vector<Value> jcontours(contours.size());
    for (size_t i = 0; i < contours.size(); ++i) {
        const skjson::Member fields_k[] = {
            { StringValue("v", alloc), ptsToLottie(contours[i].verts,   alloc) },
            { StringValue("i", alloc), ptsToLottie(contours[i].in_tan,  alloc) },
            { StringValue("o", alloc), ptsToLottie(contours[i].out_tan, alloc) },
            { StringValue("c", alloc), BoolValue(contours[i].closed)           },
        };

        const skjson::Member fields_ks[] = {
            { StringValue("a", alloc), NumberValue(0)                                    },
            { StringValue("k", alloc), ObjectValue(fields_k, std::size(fields_k), alloc) },
        };

        const skjson::Member fields[] = {
            { StringValue("ty" , alloc), StringValue("sh", alloc)                            },
            { StringValue("hd" , alloc), BoolValue(false)                                    },
            { StringValue("ind", alloc), NumberValue(SkToInt(i))                             },
            { StringValue("ks" , alloc), ObjectValue(fields_ks, std::size(fields_ks), alloc) },
            { StringValue("mn" , alloc), StringValue("ADBE Vector Shape - Group", alloc)     },
            { StringValue("nm" , alloc), StringValue("_", alloc)                             },
        };

        jcontours[i] = ObjectValue(fields, std::size(fields), alloc);
    }

    const skjson::Member fields_sh[] = {
        { StringValue("ty", alloc), StringValue("gr", alloc)                              },
        { StringValue("hd", alloc), BoolValue(false)                                      },
        { StringValue("bm", alloc), NumberValue(0)                                        },
        { StringValue("it", alloc), ArrayValue(jcontours.data(), jcontours.size(), alloc) },
        { StringValue("mn", alloc), StringValue("ADBE Vector Group", alloc)               },
        { StringValue("nm", alloc), StringValue("_", alloc)                               },
    };

    const Value shape = ObjectValue(fields_sh, std::size(fields_sh), alloc);
    const skjson::Member fields_data[] = {
        { StringValue("shapes", alloc), ArrayValue(&shape, 1, alloc) },
    };

    return ObjectValue(fields_data, std::size(fields_data), alloc);
}

class GlyphCache {
public:
    struct GlyphRec {
        SkUnichar fID;
        float     fWidth;
        SkPath    fPath;
    };

    void addGlyph(const std::string_view& font_name, SkUnichar id, const SkFont& font,
                  SkGlyphID glyph) {
        std::vector<GlyphRec>& font_glyphs =
            fFontGlyphs.emplace(font_name, std::vector<GlyphRec>()).first->second;

        for (const auto& rec : font_glyphs) {
            if (rec.fID == id) {
                return;
            }
        }

        SkPath path;
        if (auto result = font.getPath(glyph)) {
            path = *result;
        } else {
            std::cerr << "Glyph ID %d could not be converted to a path, discarding.";
        }

        const float width = font.getWidth(glyph);
        const float scale = skia_rs_skottie_core_preshape_glyph_scale(font.getSize());

        font_glyphs.push_back({
            id,
            width * scale,
            path.makeTransform(SkMatrix::Scale(scale, scale))
        });
    }

    std::tuple<Value, Value> toLottie(SkArenaAlloc& alloc, const Value& orig_fonts) const {
        auto find_font_info = [&](const std::string& font_name) -> const ObjectValue* {
            if (const ArrayValue* jlist = orig_fonts["list"]) {
                for (const auto& jfont : *jlist) {
                    if (const StringValue* jname = jfont["fName"]) {
                        if (font_name == jname->begin()) {
                            return jfont;
                        }
                    }
                }
            }
            return nullptr;
        };

        std::vector<Value> fonts, chars;

        for (const auto& font : fFontGlyphs) {
            const ObjectValue* orig_font = find_font_info(font.first);
            SkASSERT(orig_font);

            const SkString font_name = preshapedFontName(font.first);
            orig_font->writable("fName", alloc) =
                StringValue(font_name.c_str(), font_name.size(), alloc);
            fonts.push_back(*orig_font);

            for (const auto& glyph : font.second) {
                char glyphid_as_utf8[SkUTF::kMaxBytesInUTF8Sequence];
                size_t utf8_len = SkUTF::ToUTF8(glyph.fID, glyphid_as_utf8);

                skjson::Member fields[] = {
                    { StringValue("ch"     , alloc), StringValue(glyphid_as_utf8, utf8_len, alloc) },
                    { StringValue("fFamily", alloc), (*orig_font)["fFamily"]                       },
                    { StringValue("style"  , alloc), (*orig_font)["fStyle"]                        },
                    { StringValue("size"   , alloc), NumberValue(100)                              },
                    { StringValue("w"      , alloc), NumberValue(glyph.fWidth)                     },
                    { StringValue("data"   , alloc), pathToLottie(glyph.fPath, alloc)              },
                };

                chars.push_back(ObjectValue(fields, std::size(fields), alloc));
            }
        }

        skjson::Member fonts_fields[] = {
            { StringValue("list", alloc), ArrayValue(fonts.data(), fonts.size(), alloc) },
        };
        return std::make_tuple(ObjectValue(fonts_fields, std::size(fonts_fields), alloc),
                               ArrayValue(chars.data(), chars.size(), alloc));
    }

private:
    std::unordered_map<std::string, std::vector<GlyphRec>> fFontGlyphs;
};

class Preshaper {
public:
    Preshaper(sk_sp<ResourceProvider> rp, sk_sp<SkFontMgr> fontmgr, sk_sp<SkShapers::Factory> sfact)
        : fFontMgr(fontmgr)
        , fShapersFact(sfact)
        , fBuilder(rp ? std::move(rp) : sk_make_sp<NullResourceProvider>(),
                   std::move(fontmgr),
                   nullptr, nullptr, nullptr, nullptr, nullptr,
                   std::move(sfact),
                   &fStats, { 0, 0 }, 1, 1, 0)
        , fAlloc(4096)
    {}

    void preshape(const Value& jlottie) {
        fBuilder.parseFonts(jlottie["fonts"], jlottie["chars"]);

        this->preshapeComp(jlottie);
        if (const ArrayValue* jassets = jlottie["assets"]) {
            for (const auto& jasset : *jassets) {
                this->preshapeComp(jasset);
            }
        }

        const auto& [fonts, chars] = fGlyphCache.toLottie(fAlloc, jlottie["fonts"]);

        jlottie.as<ObjectValue>().writable("fonts", fAlloc) = fonts;
        jlottie.as<ObjectValue>().writable("chars", fAlloc) = chars;
    }

private:
    class NullResourceProvider final : public ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };

    void preshapeComp(const Value& jcomp) {
        if (const ArrayValue* jlayers = jcomp["layers"]) {
            for (const auto& jlayer : *jlayers) {
                this->preshapeLayer(jlayer);
            }
        }
    }

    void preshapeLayer(const Value& jlayer) {
        static constexpr int kTextLayerType = 5;
        if (skottie::ParseDefault<int>(jlayer["ty"], -1) != kTextLayerType) {
            return;
        }

        const ArrayValue* jtxts = jlayer["t"]["d"]["k"];
        if (!jtxts) {
            return;
        }

        for (const auto& jtxt : *jtxts) {
            const Value& jtxt_val = jtxt["s"];

            const StringValue* jfont_name = jtxt_val["f"];
            skottie::TextValue txt_val;
            if (!skottie::internal::Parse(jtxt_val, fBuilder, &txt_val) || !jfont_name) {
                continue;
            }

            const std::string_view font_name(jfont_name->begin(), jfont_name->size());

            const skottie::Shaper::TextDesc text_desc = {
                txt_val.fTypeface,
                skia_rs_skottie_core_preshape_clamp_font_size(txt_val.fTextSize),
                skia_rs_skottie_core_preshape_clamp_font_size(txt_val.fMinTextSize),
                skia_rs_skottie_core_preshape_clamp_font_size(txt_val.fMaxTextSize),
                txt_val.fLineHeight,
                txt_val.fLineShift,
                txt_val.fAscent,
                txt_val.fHAlign,
                txt_val.fVAlign,
                txt_val.fResize,
                txt_val.fLineBreak,
                txt_val.fDirection,
                txt_val.fCapitalization,
                txt_val.fMaxLines,
                skottie::Shaper::Flags::kFragmentGlyphs |
                    skottie::Shaper::Flags::kTrackFragmentAdvanceAscent |
                    skottie::Shaper::Flags::kClusters,
                txt_val.fLocale.isEmpty()     ? nullptr : txt_val.fLocale.c_str(),
                txt_val.fFontFamily.isEmpty() ? nullptr : txt_val.fFontFamily.c_str(),
                txt_val.fTextTracking,
            };

            auto shape_result = skottie::Shaper::Shape(txt_val.fText, text_desc, txt_val.fBox,
                                                       fFontMgr, fShapersFact);

            auto shaped_glyph_info = [this](SkUnichar ch, const SkPoint& pos, float advance,
                                            size_t line, size_t cluster) -> Value {
                const NumberValue jpos[] = { NumberValue(pos.fX), NumberValue(pos.fY) };
                char utf8[SkUTF::kMaxBytesInUTF8Sequence];
                const size_t utf8_len = SkUTF::ToUTF8(ch, utf8);

                const skjson::Member fields[] = {
                    { StringValue("ch" , fAlloc), StringValue(utf8, utf8_len, fAlloc)       },
                    { StringValue("ps" , fAlloc), ArrayValue(jpos, std::size(jpos), fAlloc) },
                    { StringValue("w"  , fAlloc), NumberValue(advance)                      },
                    { StringValue("l"  , fAlloc), NumberValue(SkToInt(line))                },
                    { StringValue("cix", fAlloc), NumberValue(SkToInt(cluster))             },
                };

                return ObjectValue(fields, std::size(fields), fAlloc);
            };

            std::vector<Value> shaped_info;
            for (const auto& frag : shape_result.fFragments) {
                SkASSERT(frag.fGlyphs.fGlyphIDs.size() == 1);
                SkASSERT(frag.fGlyphs.fClusters.size() == frag.fGlyphs.fGlyphIDs.size());
                size_t offset = 0;
                for (const auto& runrec : frag.fGlyphs.fRuns) {
                    const SkGlyphID*  glyphs = frag.fGlyphs.fGlyphIDs.data() + offset;
                    const SkPoint* glyph_pos = frag.fGlyphs.fGlyphPos.data() + offset;
                    const size_t*   clusters = frag.fGlyphs.fClusters.data() + offset;
                    const char*     end_utf8 = txt_val.fText.c_str() + txt_val.fText.size();
                    for (size_t i = 0; i < runrec.fSize; ++i) {
                        const char* ch_utf8 = txt_val.fText.c_str() + clusters[i];
                        const SkUnichar ch = SkUTF::NextUTF8(&ch_utf8, end_utf8);

                        fGlyphCache.addGlyph(font_name, ch, runrec.fFont, glyphs[i]);
                        shaped_info.push_back(shaped_glyph_info(ch,
                                                                frag.fOrigin + glyph_pos[i],
                                                                frag.fAdvance,
                                                                frag.fLineIndex,
                                                                clusters[i]));
                    }
                    offset += runrec.fSize;
                }
            }

            jtxt_val.as<ObjectValue>().writable("gl", fAlloc) =
                ArrayValue(shaped_info.data(), shaped_info.size(), fAlloc);
            jtxt_val.as<ObjectValue>().writable("gs", fAlloc) =
                NumberValue(text_desc.fTextSize * shape_result.fScale);
            jtxt_val.as<ObjectValue>().writable("f", fAlloc) =
                StringValue(preshapedFontName(font_name).c_str(), fAlloc);
        }
    }

    const sk_sp<SkFontMgr>              fFontMgr;
    const sk_sp<SkShapers::Factory>     fShapersFact;
    skottie::Animation::Builder::Stats  fStats;
    skottie::internal::AnimationBuilder fBuilder;
    SkArenaAlloc                        fAlloc;
    GlyphCache                          fGlyphCache;
};

} // namespace

bool Preshape(const char* json, size_t size, SkWStream* stream,
              const sk_sp<SkFontMgr>& fmgr,
              const sk_sp<SkShapers::Factory>& sfact,
              const sk_sp<skresources::ResourceProvider>& rp) {
    skjson::DOM dom(json, size);
    if (!dom.root().is<skjson::ObjectValue>()) {
        return false;
    }

    Preshaper preshaper(rp, fmgr, sfact);
    preshaper.preshape(dom.root());
    stream->writeText(dom.root().toString().c_str());

    return true;
}

bool Preshape(const sk_sp<SkData>& json, SkWStream* stream,
              const sk_sp<SkFontMgr>& fmgr,
              const sk_sp<SkShapers::Factory>& sfact,
              const sk_sp<skresources::ResourceProvider>& rp) {
    return Preshape(static_cast<const char*>(json->data()), json->size(), stream, fmgr, sfact, rp);
}

} // namespace skottie_utils
