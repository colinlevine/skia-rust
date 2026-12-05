/*
 * Safe Rust bridge for all 3 library utility source files in `modules/skottie/utils/`
 * (Phase 5.16 / 5.5 `skia-rs-skottie-core`, modules/skottie:utils):
 *   SkottieUtils.cpp, TextEditor.cpp, TextPreshape.cpp.
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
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
#include "src/rust_bridge/gen/skia_rs_skottie_core.h"
#include "tools/skui/InputState.h"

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

namespace skottie_utils {

namespace {
void assign_std_str(void* ctx, const uint8_t* p, size_t n) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(p), n);
}
void assign_sk_str(void* ctx, const uint8_t* p, size_t n) {
    static_cast<SkString*>(ctx)->set(reinterpret_cast<const char*>(p), n);
}
}  // namespace

// ============================================================================
// 1. SkottieUtils
// ============================================================================

class CustomPropertyManager::PropertyInterceptor final : public skottie::PropertyObserver {
public:
    explicit PropertyInterceptor(CustomPropertyManager* m) : fMgr(m) {}
    void onColorProperty(const char n[], const LazyHandle<skottie::ColorPropertyHandle>& c) override {
        if (auto k = fMgr->acceptKey(n, ".Color"); !k.empty()) fMgr->fColorMap[k].push_back(c());
    }
    void onOpacityProperty(const char n[], const LazyHandle<skottie::OpacityPropertyHandle>& o) override {
        if (auto k = fMgr->acceptKey(n, ".Opacity"); !k.empty()) fMgr->fOpacityMap[k].push_back(o());
    }
    void onTransformProperty(const char n[], const LazyHandle<skottie::TransformPropertyHandle>& t) override {
        if (auto k = fMgr->acceptKey(n, ".Transform"); !k.empty()) fMgr->fTransformMap[k].push_back(t());
    }
    void onTextProperty(const char n[], const LazyHandle<skottie::TextPropertyHandle>& t) override {
        if (auto k = fMgr->acceptKey(n, ".Text"); !k.empty()) fMgr->fTextMap[k].push_back(t());
    }
    void onEnterNode(const char n[], NodeType) override {
        if (!n) return;
        std::string next;
        skia_rs_skottie_core_push_node_path(
            reinterpret_cast<const uint8_t*>(fMgr->fCurrentNode.data()), fMgr->fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(n), std::strlen(n), assign_std_str, &next);
        fMgr->fCurrentNode = std::move(next);
    }
    void onLeavingNode(const char n[], NodeType) override {
        if (!n) return;
        std::string next;
        skia_rs_skottie_core_pop_node_path(
            reinterpret_cast<const uint8_t*>(fMgr->fCurrentNode.data()), fMgr->fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(n), std::strlen(n), assign_std_str, &next);
        fMgr->fCurrentNode = std::move(next);
    }
private:
    CustomPropertyManager* fMgr;
};

class CustomPropertyManager::MarkerInterceptor final : public skottie::MarkerObserver {
public:
    explicit MarkerInterceptor(CustomPropertyManager* m) : fMgr(m) {}
    void onMarker(const char n[], float t0, float t1) override { fMgr->fMarkers.push_back({n, t0, t1}); }
private:
    CustomPropertyManager* fMgr;
};

CustomPropertyManager::CustomPropertyManager(Mode mode, const char* prefix)
    : fMode(mode), fPrefix(prefix ? prefix : "$")
    , fPropertyInterceptor(sk_make_sp<PropertyInterceptor>(this))
    , fMarkerInterceptor(sk_make_sp<MarkerInterceptor>(this)) {}
CustomPropertyManager::~CustomPropertyManager() = default;

std::string CustomPropertyManager::acceptKey(const char* name, const char* suffix) const {
    if (!name) return {};
    std::string out;
    if (!skia_rs_skottie_core_accept_property_key(
            fMode == Mode::kCollapseProperties,
            reinterpret_cast<const uint8_t*>(fPrefix.c_str()), fPrefix.size(),
            reinterpret_cast<const uint8_t*>(name), std::strlen(name),
            reinterpret_cast<const uint8_t*>(fCurrentNode.data()), fCurrentNode.size(),
            reinterpret_cast<const uint8_t*>(suffix ? suffix : ""), suffix ? std::strlen(suffix) : 0,
            assign_std_str, &out)) return {};
    return out;
}

sk_sp<skottie::PropertyObserver> CustomPropertyManager::getPropertyObserver() const { return fPropertyInterceptor; }
sk_sp<skottie::MarkerObserver>   CustomPropertyManager::getMarkerObserver()   const { return fMarkerInterceptor; }

template <typename T>
std::vector<CustomPropertyManager::PropKey> CustomPropertyManager::getProps(const PropMap<T>& c) const {
    std::vector<PropKey> props;
    props.reserve(c.size());
    for (const auto& kv : c) props.push_back(kv.first);
    return props;
}
template <typename V, typename T>
V CustomPropertyManager::get(const PropKey& k, const PropMap<T>& c) const {
    auto it = c.find(k);
    return it == c.end() ? V() : it->second.front()->get();
}
template <typename T>
std::unique_ptr<T> CustomPropertyManager::getHandle(const PropKey& k, size_t idx, const PropMap<T>& c) const {
    auto it = c.find(k);
    return (it == c.end() || idx >= it->second.size()) ? nullptr : std::make_unique<T>(*it->second[idx]);
}
template <typename V, typename T>
bool CustomPropertyManager::set(const PropKey& k, const V& v, const PropMap<T>& c) {
    auto it = c.find(k);
    if (it == c.end()) return false;
    for (auto& h : it->second) h->set(v);
    return true;
}

#define DEFINE_PROP_ACCESSORS(Name, ValT, HandleT, Map)                                           \
    std::vector<CustomPropertyManager::PropKey> CustomPropertyManager::get##Name##Props() const { \
        return getProps(Map);                                                                     \
    }                                                                                             \
    skottie::ValT CustomPropertyManager::get##Name(const PropKey& k) const {                      \
        return get<skottie::ValT>(k, Map);                                                        \
    }                                                                                             \
    std::unique_ptr<skottie::HandleT> CustomPropertyManager::get##Name##Handle(                   \
            const PropKey& k, size_t i) const { return getHandle(k, i, Map); }                    \
    bool CustomPropertyManager::set##Name(const PropKey& k, const skottie::ValT& v) {             \
        return set(k, v, Map);                                                                    \
    }

DEFINE_PROP_ACCESSORS(Color,     ColorPropertyValue,     ColorPropertyHandle,     fColorMap)
DEFINE_PROP_ACCESSORS(Opacity,   OpacityPropertyValue,   OpacityPropertyHandle,   fOpacityMap)
DEFINE_PROP_ACCESSORS(Transform, TransformPropertyValue, TransformPropertyHandle, fTransformMap)
DEFINE_PROP_ACCESSORS(Text,      TextPropertyValue,      TextPropertyHandle,      fTextMap)
#undef DEFINE_PROP_ACCESSORS

namespace {
class ExternalAnimationLayer final : public skottie::ExternalLayer {
public:
    ExternalAnimationLayer(sk_sp<skottie::Animation> a, const SkSize& sz) : fAnim(std::move(a)), fSize(sz) {}
private:
    void render(SkCanvas* c, double t) override {
        fAnim->seekFrameTime(t);
        const auto dst = SkRect::MakeSize(fSize);
        fAnim->render(c, &dst, skottie::Animation::RenderFlag::kSkipTopLevelIsolation);
    }
    sk_sp<skottie::Animation> fAnim;
    SkSize fSize;
};
}  // namespace

ExternalAnimationPrecompInterceptor::ExternalAnimationPrecompInterceptor(
        sk_sp<skresources::ResourceProvider> rp, const char pfx[])
    : fResourceProvider(std::move(rp)), fPrefix(pfx) {}
ExternalAnimationPrecompInterceptor::~ExternalAnimationPrecompInterceptor() = default;

sk_sp<skottie::ExternalLayer> ExternalAnimationPrecompInterceptor::onLoadPrecomp(
        const char[], const char name[], const SkSize& size) {
    if (std::strncmp(name, fPrefix.c_str(), fPrefix.size()) != 0) return nullptr;
    auto d = fResourceProvider->load("", name + fPrefix.size());
    if (!d) return nullptr;
    auto anim = skottie::Animation::Builder()
            .setPrecompInterceptor(sk_ref_sp(this)).setResourceProvider(fResourceProvider)
            .make(static_cast<const char*>(d->data()), d->size());
    return anim ? sk_make_sp<ExternalAnimationLayer>(std::move(anim), size) : nullptr;
}

// ============================================================================
// 2. TextEditor
// ============================================================================

namespace {
SkPath make_cursor_path() {
    constexpr float kW = 0.2f, kH = 0.75f;
    SkPathBuilder p;
    p.moveTo(0, 0); p.lineTo(kW, 0);
    p.moveTo(kW / 2, 0); p.lineTo(kW / 2, kH);
    p.moveTo(0, kH); p.lineTo(kW, kH);
    return p.detach();
}
size_t next_utf8(const SkString& s, size_t i) {
    return skia_rs_skottie_core_next_utf8_index(reinterpret_cast<const uint8_t*>(s.c_str()), s.size(), i);
}
size_t prev_utf8(const SkString& s, size_t i) {
    return skia_rs_skottie_core_prev_utf8_index(reinterpret_cast<const uint8_t*>(s.c_str()), s.size(), i);
}
}  // namespace

TextEditor::TextEditor(std::unique_ptr<skottie::TextPropertyHandle>&& prop,
                       std::vector<std::unique_ptr<skottie::TextPropertyHandle>>&& deps)
    : fTextProp(std::move(prop)), fDependentProps(std::move(deps))
    , fCursorPath(make_cursor_path()), fCursorBounds(fCursorPath.computeTightBounds()) {}
TextEditor::~TextEditor() = default;

void TextEditor::toggleEnabled() {
    fEnabled = !fEnabled;
    auto txt = fTextProp->get();
    txt.fDecorator = fEnabled ? sk_ref_sp(this) : nullptr;
    fTextProp->set(txt);
    if (fEnabled) fCursorIndex = txt.fText.size();
    fTimeBase = std::chrono::steady_clock::now();
}
void TextEditor::setEnabled(bool e) { if (e != fEnabled) toggleEnabled(); }

std::tuple<size_t, size_t> TextEditor::currentSelection() const {
    size_t lo = 0, hi = 0;
    skia_rs_skottie_core_normalize_selection(std::get<0>(fSelection), std::get<1>(fSelection), &lo, &hi);
    return {lo, hi};
}

size_t TextEditor::closestGlyph(const SkPoint& pt) const {
    std::vector<float> centers;
    centers.reserve(fGlyphData.size() * 2);
    for (const auto& g : fGlyphData) {
        const SkPoint c = g.fDevBounds.center();
        centers.push_back(c.fX); centers.push_back(c.fY);
    }
    return skia_rs_skottie_core_closest_glyph_index(centers.data(), fGlyphData.size(), pt.fX, pt.fY);
}

void TextEditor::drawCursor(SkCanvas* c, const TextInfo& ti) const {
    const auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::steady_clock::now() - fTimeBase).count();
    if (!skia_rs_skottie_core_cursor_blink_visible(static_cast<int64_t>(ms))) return;
    auto tp = fTextProp->get();
    std::vector<size_t> cl; cl.reserve(ti.fGlyphs.size());
    for (const auto& g : ti.fGlyphs) cl.push_back(g.fCluster);
    const size_t pi = fCursorIndex ? prev_utf8(tp.fText, fCursorIndex) : 0;
    const size_t gi = skia_rs_skottie_core_cursor_glyph_index(fCursorIndex, pi, cl.data(), cl.size());
    const auto lay = skia_rs_skottie_core_compute_cursor_layout(
            tp.fTextSize, ti.fScale, fCursorIndex, ti.fGlyphs[gi].fAdvance,
            fCursorBounds.width(), fCursorBounds.height(), fCursorWeight);
    const auto cpath = fCursorPath.makeTransform(
            SkMatrix::Translate(lay.cxpos, lay.cypos) * SkMatrix::Scale(lay.cscale, lay.cscale));
    SkPaint p; p.setAntiAlias(true); p.setStyle(SkPaint::kStroke_Style); p.setStrokeCap(SkPaint::kRound_Cap);
    SkAutoCanvasRestore acr(c, true);
    c->concat(ti.fGlyphs[gi].fMatrix);
    p.setColor(SK_ColorWHITE); p.setStrokeWidth(lay.outer_width); c->drawPath(cpath, p);
    p.setColor(SK_ColorBLACK); p.setStrokeWidth(lay.inner_width); c->drawPath(cpath, p);
}

void TextEditor::updateDeps(const SkString& txt) {
    for (const auto& d : fDependentProps) { auto tp = d->get(); tp.fText = txt; d->set(tp); }
}
void TextEditor::insertChar(SkUnichar c) {
    auto txt = fTextProp->get();
    const auto n0 = txt.fText.size();
    txt.fText.insertUnichar(fCursorIndex, c);
    fCursorIndex += txt.fText.size() - n0;
    fTextProp->set(txt); updateDeps(txt.fText);
}
void TextEditor::deleteChars(size_t off, size_t cnt) {
    auto txt = fTextProp->get();
    txt.fText.remove(off, cnt);
    fTextProp->set(txt); updateDeps(txt.fText);
    fCursorIndex = off;
}
bool TextEditor::deleteSelection() {
    const auto [s0, s1] = currentSelection();
    if (s0 == s1) return false;
    const auto u0 = fGlyphData[s0].fCluster, u1 = fGlyphData[s1].fCluster;
    deleteChars(u0, u1 - u0);
    fSelection = {0, 0};
    return true;
}

void TextEditor::onDecorate(SkCanvas* c, const TextInfo& ti) {
    const auto [s0, s1] = currentSelection();
    fGlyphData.clear();
    for (size_t i = 0; i < ti.fGlyphs.size(); ++i) {
        const auto& g = ti.fGlyphs[i];
        SkAutoCanvasRestore acr(c, true);
        c->concat(g.fMatrix);
        fGlyphData.push_back({c->getLocalToDevice().asM33().mapRect(g.fBounds), g.fCluster});
        if (i >= s0 && i < s1) c->drawRect(g.fBounds, SkPaint(SkColor4f{0, 0, 1, 0.4f}));
    }
    if (s0 == s1) drawCursor(c, ti);
}

bool TextEditor::onMouseInput(SkScalar x, SkScalar y, skui::InputState st, skui::ModifierKey) {
    if (!fEnabled || fGlyphData.empty()) return false;
    if (st == skui::InputState::kDown) {
        fMouseDown = true; const auto cl = closestGlyph({x, y}); fSelection = {cl, cl};
    } else if (st == skui::InputState::kUp) {
        fMouseDown = false;
    } else if (st == skui::InputState::kMove && fMouseDown) {
        const auto cl = closestGlyph({x, y});
        std::get<1>(fSelection) = cl < std::get<0>(fSelection) ? cl : cl + 1;
    }
    return true;
}

bool TextEditor::onCharInput(SkUnichar c) {
    if (!fEnabled || fGlyphData.empty()) return false;
    const auto& s = fTextProp->get().fText;
    switch (c) {
        case '|': toggleEnabled(); break;
        case ']': if (fCursorIndex < s.size()) fCursorIndex = next_utf8(s, fCursorIndex); break;
        case '[': if (fCursorIndex > 0) fCursorIndex = prev_utf8(s, fCursorIndex); break;
        case '\\':
            if (!deleteSelection() && fCursorIndex > 0) {
                const auto d = prev_utf8(s, fCursorIndex);
                deleteChars(d, fCursorIndex - d);
            }
            break;
        default: deleteSelection(); insertChar(c); break;
    }
    fTimeBase = std::chrono::steady_clock::now();
    return true;
}

// ============================================================================
// 3. TextPreshape
// ============================================================================

namespace {

using skjson::ArrayValue;
using skjson::BoolValue;
using skjson::NumberValue;
using skjson::ObjectValue;
using skjson::StringValue;
using skjson::Value;

SkString preshaped_font_name(std::string_view fn) {
    SkString out;
    skia_rs_skottie_core_preshaped_font_name(reinterpret_cast<const uint8_t*>(fn.data()), fn.size(), assign_sk_str, &out);
    return out;
}

Value path_to_lottie(const SkPath& path, SkArenaAlloc& alloc) {
    struct Contour {
        std::vector<SkPoint> v, i, o; bool closed = false;
        void add(SkPoint vp, SkPoint ip, SkPoint op) { v.push_back(vp); i.push_back(ip); o.push_back(op); }
    };
    std::vector<Contour> cs(1);
    for (const auto [verb, pts, w] : SkPathPriv::Iterate(path)) {
        switch (verb) {
            case SkPathVerb::kMove:
                if (!cs.back().v.empty()) cs.emplace_back();
                cs.back().add(pts[0], {0, 0}, {0, 0}); break;
            case SkPathVerb::kClose: cs.back().closed = true; break;
            case SkPathVerb::kLine:  cs.back().add(pts[1], {0, 0}, {0, 0}); break;
            case SkPathVerb::kQuad: {
                float ox = 0, oy = 0, ix = 0, iy = 0;
                skia_rs_skottie_core_quad_to_lottie_tangents(pts[0].fX, pts[0].fY, pts[1].fX, pts[1].fY,
                                                             pts[2].fX, pts[2].fY, &ox, &oy, &ix, &iy);
                cs.back().o.back() = {ox, oy};
                cs.back().add(pts[2], {ix, iy}, {0, 0}); break;
            }
            case SkPathVerb::kCubic:
                cs.back().o.back() = pts[1] - pts[0];
                cs.back().add(pts[3], pts[2] - pts[3], {0, 0}); break;
            case SkPathVerb::kConic: SkDebugf("Unexpected conic verb!\n"); break;
        }
    }
    auto pts_arr = [&](const std::vector<SkPoint>& v) {
        std::vector<Value> vec(v.size());
        for (size_t k = 0; k < v.size(); ++k) {
            Value xy[] = {NumberValue(v[k].fX), NumberValue(v[k].fY)};
            vec[k] = ArrayValue(xy, 2, alloc);
        }
        return ArrayValue(vec.data(), vec.size(), alloc);
    };
    std::vector<Value> jcs(cs.size());
    for (size_t k = 0; k < cs.size(); ++k) {
        const skjson::Member fk[] = {
            {StringValue("v", alloc), pts_arr(cs[k].v)}, {StringValue("i", alloc), pts_arr(cs[k].i)},
            {StringValue("o", alloc), pts_arr(cs[k].o)}, {StringValue("c", alloc), BoolValue(cs[k].closed)},
        };
        const skjson::Member fks[] = {
            {StringValue("a", alloc), NumberValue(0)}, {StringValue("k", alloc), ObjectValue(fk, 4, alloc)},
        };
        const skjson::Member ff[] = {
            {StringValue("ty", alloc), StringValue("sh", alloc)}, {StringValue("hd", alloc), BoolValue(false)},
            {StringValue("ind", alloc), NumberValue(SkToInt(k))}, {StringValue("ks", alloc), ObjectValue(fks, 2, alloc)},
            {StringValue("mn", alloc), StringValue("ADBE Vector Shape - Group", alloc)},
            {StringValue("nm", alloc), StringValue("_", alloc)},
        };
        jcs[k] = ObjectValue(ff, 6, alloc);
    }
    const skjson::Member fsh[] = {
        {StringValue("ty", alloc), StringValue("gr", alloc)}, {StringValue("hd", alloc), BoolValue(false)},
        {StringValue("bm", alloc), NumberValue(0)}, {StringValue("it", alloc), ArrayValue(jcs.data(), jcs.size(), alloc)},
        {StringValue("mn", alloc), StringValue("ADBE Vector Group", alloc)}, {StringValue("nm", alloc), StringValue("_", alloc)},
    };
    const Value shape = ObjectValue(fsh, 6, alloc);
    const skjson::Member fd[] = {{StringValue("shapes", alloc), ArrayValue(&shape, 1, alloc)}};
    return ObjectValue(fd, 1, alloc);
}

class Preshaper {
public:
    Preshaper(sk_sp<skresources::ResourceProvider> rp, sk_sp<SkFontMgr> fm, sk_sp<SkShapers::Factory> sf)
        : fFM(fm), fSF(sf)
        , fBuilder(rp ? std::move(rp) : sk_make_sp<NullRP>(), std::move(fm),
                   nullptr, nullptr, nullptr, nullptr, nullptr, std::move(sf), &fStats, {0, 0}, 1, 1, 0)
        , fAlloc(4096) {}

    void run(const Value& jlottie) {
        fBuilder.parseFonts(jlottie["fonts"], jlottie["chars"]);
        preshapeComp(jlottie);
        if (const ArrayValue* ja = jlottie["assets"]) for (const auto& a : *ja) preshapeComp(a);
        std::vector<Value> fonts, chars;
        const Value& orig_fonts = jlottie["fonts"];
        for (const auto& [fn, glyphs] : fCache) {
            const ObjectValue* of = nullptr;
            if (const ArrayValue* jl = orig_fonts["list"]) {
                for (const auto& jf : *jl) {
                    if (const StringValue* jn = jf["fName"]; jn && fn == jn->begin()) { of = jf; break; }
                }
            }
            const SkString pfn = preshaped_font_name(fn);
            of->writable("fName", fAlloc) = StringValue(pfn.c_str(), pfn.size(), fAlloc);
            fonts.push_back(*of);
            for (const auto& g : glyphs) {
                char u8[SkUTF::kMaxBytesInUTF8Sequence];
                const size_t u8n = SkUTF::ToUTF8(g.id, u8);
                skjson::Member ff[] = {
                    {StringValue("ch", fAlloc), StringValue(u8, u8n, fAlloc)},
                    {StringValue("fFamily", fAlloc), (*of)["fFamily"]},
                    {StringValue("style", fAlloc), (*of)["fStyle"]},
                    {StringValue("size", fAlloc), NumberValue(100)},
                    {StringValue("w", fAlloc), NumberValue(g.w)},
                    {StringValue("data", fAlloc), path_to_lottie(g.p, fAlloc)},
                };
                chars.push_back(ObjectValue(ff, 6, fAlloc));
            }
        }
        skjson::Member ff[] = {{StringValue("list", fAlloc), ArrayValue(fonts.data(), fonts.size(), fAlloc)}};
        jlottie.as<ObjectValue>().writable("fonts", fAlloc) = ObjectValue(ff, 1, fAlloc);
        jlottie.as<ObjectValue>().writable("chars", fAlloc) = ArrayValue(chars.data(), chars.size(), fAlloc);
    }

private:
    class NullRP final : public skresources::ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };
    struct GlyphRec { SkUnichar id; float w; SkPath p; };

    void addGlyph(std::string_view fn, SkUnichar id, const SkFont& font, SkGlyphID gid) {
        auto& v = fCache[std::string(fn)];
        for (const auto& r : v) if (r.id == id) return;
        SkPath p;
        if (auto r = font.getPath(gid)) p = *r;
        else std::cerr << "Glyph ID %d could not be converted to a path, discarding.";
        const float sc = skia_rs_skottie_core_preshape_glyph_scale(font.getSize());
        v.push_back({id, font.getWidth(gid) * sc, p.makeTransform(SkMatrix::Scale(sc, sc))});
    }

    void preshapeComp(const Value& jc) {
        if (const ArrayValue* jl = jc["layers"]) for (const auto& l : *jl) preshapeLayer(l);
    }
    void preshapeLayer(const Value& jl) {
        if (skottie::ParseDefault<int>(jl["ty"], -1) != 5) return;
        const ArrayValue* jts = jl["t"]["d"]["k"];
        if (!jts) return;
        for (const auto& jt : *jts) {
            const Value& jv = jt["s"];
            const StringValue* jfn = jv["f"];
            skottie::TextValue tv;
            if (!skottie::internal::Parse(jv, fBuilder, &tv) || !jfn) continue;
            const std::string_view fn(jfn->begin(), jfn->size());
            const skottie::Shaper::TextDesc td = {
                tv.fTypeface, skia_rs_skottie_core_preshape_clamp_font_size(tv.fTextSize),
                skia_rs_skottie_core_preshape_clamp_font_size(tv.fMinTextSize),
                skia_rs_skottie_core_preshape_clamp_font_size(tv.fMaxTextSize),
                tv.fLineHeight, tv.fLineShift, tv.fAscent, tv.fHAlign, tv.fVAlign, tv.fResize,
                tv.fLineBreak, tv.fDirection, tv.fCapitalization, tv.fMaxLines,
                skottie::Shaper::Flags::kFragmentGlyphs |
                    skottie::Shaper::Flags::kTrackFragmentAdvanceAscent | skottie::Shaper::Flags::kClusters,
                tv.fLocale.isEmpty() ? nullptr : tv.fLocale.c_str(),
                tv.fFontFamily.isEmpty() ? nullptr : tv.fFontFamily.c_str(), tv.fTextTracking,
            };
            auto sr = skottie::Shaper::Shape(tv.fText, td, tv.fBox, fFM, fSF);
            std::vector<Value> si;
            for (const auto& frag : sr.fFragments) {
                size_t off = 0;
                for (const auto& rr : frag.fGlyphs.fRuns) {
                    const char* end = tv.fText.c_str() + tv.fText.size();
                    for (size_t i = 0; i < rr.fSize; ++i) {
                        const size_t cl = frag.fGlyphs.fClusters[off + i];
                        const char* cp = tv.fText.c_str() + cl;
                        const SkUnichar ch = SkUTF::NextUTF8(&cp, end);
                        addGlyph(fn, ch, rr.fFont, frag.fGlyphs.fGlyphIDs[off + i]);
                        const SkPoint pos = frag.fOrigin + frag.fGlyphs.fGlyphPos[off + i];
                        const NumberValue jp[] = {NumberValue(pos.fX), NumberValue(pos.fY)};
                        char u8[SkUTF::kMaxBytesInUTF8Sequence];
                        const size_t u8n = SkUTF::ToUTF8(ch, u8);
                        const skjson::Member mf[] = {
                            {StringValue("ch", fAlloc), StringValue(u8, u8n, fAlloc)},
                            {StringValue("ps", fAlloc), ArrayValue(jp, 2, fAlloc)},
                            {StringValue("w", fAlloc), NumberValue(frag.fAdvance)},
                            {StringValue("l", fAlloc), NumberValue(SkToInt(frag.fLineIndex))},
                            {StringValue("cix", fAlloc), NumberValue(SkToInt(cl))},
                        };
                        si.push_back(ObjectValue(mf, 5, fAlloc));
                    }
                    off += rr.fSize;
                }
            }
            jv.as<ObjectValue>().writable("gl", fAlloc) = ArrayValue(si.data(), si.size(), fAlloc);
            jv.as<ObjectValue>().writable("gs", fAlloc) = NumberValue(td.fTextSize * sr.fScale);
            jv.as<ObjectValue>().writable("f", fAlloc)  = StringValue(preshaped_font_name(fn).c_str(), fAlloc);
        }
    }

    sk_sp<SkFontMgr> fFM;
    sk_sp<SkShapers::Factory> fSF;
    skottie::Animation::Builder::Stats fStats;
    skottie::internal::AnimationBuilder fBuilder;
    SkArenaAlloc fAlloc;
    std::unordered_map<std::string, std::vector<GlyphRec>> fCache;
};

}  // namespace

bool Preshape(const char* json, size_t size, SkWStream* stream,
              const sk_sp<SkFontMgr>& fmgr, const sk_sp<SkShapers::Factory>& sfact,
              const sk_sp<skresources::ResourceProvider>& rp) {
    skjson::DOM dom(json, size);
    if (!dom.root().is<skjson::ObjectValue>()) return false;
    Preshaper(rp, fmgr, sfact).run(dom.root());
    stream->writeText(dom.root().toString().c_str());
    return true;
}

bool Preshape(const sk_sp<SkData>& json, SkWStream* stream,
              const sk_sp<SkFontMgr>& fmgr, const sk_sp<SkShapers::Factory>& sfact,
              const sk_sp<skresources::ResourceProvider>& rp) {
    return Preshape(static_cast<const char*>(json->data()), json->size(), stream, fmgr, sfact, rp);
}

}  // namespace skottie_utils
