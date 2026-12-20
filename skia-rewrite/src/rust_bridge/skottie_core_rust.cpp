/*
 * Safe Rust bridge for all 17 library core & animator source files in `modules/skottie/`
 * (Phase 5.16 / 5.5 `skia-rs-skottie-core`, modules/skottie:skottie).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkContourMeasure.h"
#include "include/core/SkData.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkImage.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/include/SlotManager.h"
#include "modules/skottie/src/Adapter.h"
#include "modules/skottie/src/Camera.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/Layer.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/Transform.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/animator/KeyframeAnimator.h"
#include "modules/skottie/src/animator/VectorKeyframeAnimator.h"
#include "modules/skottie/src/effects/Effects.h"
#include "modules/skottie/src/text/TextAdapter.h"
#include "modules/skottie/src/text/TextValue.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGClipEffect.h"
#include "modules/sksg/include/SkSGDraw.h"
#include "modules/sksg/include/SkSGGeometryNode.h"
#include "modules/sksg/include/SkSGGroup.h"
#include "modules/sksg/include/SkSGMaskEffect.h"
#include "modules/sksg/include/SkSGMerge.h"
#include "modules/sksg/include/SkSGOpacityEffect.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGPath.h"
#include "modules/sksg/include/SkSGRect.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "src/core/SkTraceEvent.h"
#include "src/rust_bridge/gen/skia_rs_skottie_core.h"

#include <algorithm>
#include <chrono>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <limits>
#include <memory>
#include <utility>
#include <vector>

// ============================================================================
// 1. SkottieJson
// ============================================================================

namespace skottie {

using namespace skjson;

template <> bool Parse<SkScalar>(const Value& v, SkScalar* s) {
    if (const ArrayValue* a = v) return a->size() > 0 && Parse((*a)[0], s);
    if (const NumberValue* n = v) { *s = static_cast<SkScalar>(**n); return true; }
    return false;
}

template <> bool Parse<bool>(const Value& v, bool* b) {
    if (v.getType() == Value::Type::kNumber) { *b = SkToBool(*v.as<NumberValue>()); return true; }
    if (v.getType() == Value::Type::kBool)   { *b = *v.as<BoolValue>(); return true; }
    return false;
}

template <> bool Parse<int>(const Value& v, int* i) {
    if (const NumberValue* n = v) {
        const double dbl = **n;
        if (dbl >= static_cast<double>(std::numeric_limits<int32_t>::min()) &&
            dbl <= static_cast<double>(std::numeric_limits<int32_t>::max())) {
            *i = static_cast<int>(static_cast<int32_t>(dbl));
            return true;
        }
    }
    return false;
}

template <> bool Parse<size_t>(const Value& v, size_t* sz) {
    if (const NumberValue* n = v) {
        const double dbl = **n;
        // 2^64 is exact in IEEE-754 double and equals (double)SIZE_MAX on 64-bit;
        // strictly less avoids UB while matching all valid JSON indices inline.
        constexpr double kMaxExact = static_cast<double>(std::numeric_limits<size_t>::max());
        if (dbl >= 0.0 && dbl < kMaxExact) {
            *sz = static_cast<size_t>(dbl);
            return true;
        }
        return skia_rs_skottie_core_parse_usize_from_f64(dbl, sz);
    }
    return false;
}

template <> bool Parse<SkString>(const Value& v, SkString* s) {
    if (const StringValue* sv = v) { s->set(sv->begin(), sv->size()); return true; }
    return false;
}

template <> bool Parse<SkV2>(const Value& v, SkV2* v2) {
    const ArrayValue* a = v;
    return a && a->size() >= 2 && Parse((*a)[0], &v2->x) && Parse((*a)[1], &v2->y);
}

template <> bool Parse<SkPoint>(const Value& v, SkPoint* pt) {
    const ObjectValue* o = v;
    return o && Parse((*o)["x"], &pt->fX) && Parse((*o)["y"], &pt->fY);
}

template <> bool Parse<VectorValue>(const Value& v, VectorValue* vec) {
    const ArrayValue* a = v;
    if (!a) return false;
    vec->resize(a->size());
    for (size_t i = 0; i < a->size(); ++i) {
        if (!Parse((*a)[i], vec->data() + i)) return false;
    }
    return true;
}

const StringValue* ParseSlotID(const ObjectValue* jobj) {
    return jobj ? static_cast<const StringValue*>((*jobj)["sid"]) : nullptr;
}

}  // namespace skottie

// ============================================================================
// 2. BlendModes & Path
// ============================================================================

namespace skottie::internal {

namespace {

sk_sp<SkBlender> get_blender(const skjson::ObjectValue& obj, const AnimationBuilder* ab) {
    const size_t mode = ParseDefault<size_t>(obj["bm"], 0);
    uint32_t sk_bm = 0;
    switch (skia_rs_skottie_core_resolve_blend_mode(mode, &sk_bm)) {
        case 0: return nullptr;
        case 1: return SkBlender::Mode(static_cast<SkBlendMode>(sk_bm));
        case 2: {
            static SkRuntimeEffect* hm = [] {
                size_t len = 0;
                const uint8_t* p = skia_rs_skottie_core_hard_mix_sksl(&len);
                return SkRuntimeEffect::MakeForBlender(SkString(reinterpret_cast<const char*>(p), len)).effect.release();
            }();
            return hm->makeBlender(nullptr);
        }
        default:
            ab->log(Logger::Level::kWarning, &obj, "Unsupported blend mode %zu\n", mode);
            return nullptr;
    }
}

class PathAdapter final : public DiscardableAdapterBase<PathAdapter, sksg::Path> {
public:
    PathAdapter(const skjson::Value& jp, const AnimationBuilder& ab) : INHERITED(sksg::Path::Make()) {
        this->bind(ab, jp, fShape);
    }
private:
    void onSync() override {
        SkPath path = fShape;
        path.setFillType(this->node()->getFillType());
        path.setIsVolatile(!this->isStatic());
        this->node()->setPath(path);
    }
    ShapeValue fShape;
    using INHERITED = DiscardableAdapterBase<PathAdapter, sksg::Path>;
};

}  // namespace

sk_sp<sksg::RenderNode> AnimationBuilder::attachBlendMode(const skjson::ObjectValue& obj,
                                                          sk_sp<sksg::RenderNode> child) const {
    if (auto b = get_blender(obj, this)) {
        fHasNontrivialBlending = true;
        child = sksg::BlenderEffect::Make(std::move(child), std::move(b));
    }
    return child;
}

sk_sp<sksg::Path> AnimationBuilder::attachPath(const skjson::Value& jp) const {
    return this->attachDiscardableAdapter<PathAdapter>(jp, *this);
}

// ============================================================================
// 3. Transform & Camera
// ============================================================================

TransformAdapter2D::TransformAdapter2D(const AnimationBuilder& ab,
                                       const skjson::ObjectValue* ja, const skjson::ObjectValue* jp,
                                       const skjson::ObjectValue* js, const skjson::ObjectValue* jr,
                                       const skjson::ObjectValue* jsk, const skjson::ObjectValue* jsa,
                                       bool auto_orient)
    : INHERITED(sksg::Matrix<SkMatrix>::Make(SkMatrix::I())) {
    this->bind(ab, ja, fAnchorPoint);
    this->bind(ab, js, fScale);
    this->bind(ab, jr, fRotation);
    this->bind(ab, jsk, fSkew);
    this->bind(ab, jsa, fSkewAxis);
    this->bindAutoOrientable(ab, jp, &fPosition, auto_orient ? &fOrientation : nullptr);
}
TransformAdapter2D::~TransformAdapter2D() = default;
void TransformAdapter2D::onSync() { this->node()->setMatrix(this->totalMatrix()); }

SkMatrix TransformAdapter2D::totalMatrix() const {
    const SkiaRsTransform2DParams p = {
        {fAnchorPoint.x, fAnchorPoint.y}, {fPosition.x, fPosition.y}, {fScale.x, fScale.y},
        fRotation, fSkew, fSkewAxis, fOrientation,
    };
    float mat9[9];
    skia_rs_skottie_core_compute_transform_2d(&p, mat9);
    SkMatrix m; m.set9(mat9);
    return m;
}
SkPoint  TransformAdapter2D::getAnchorPoint() const { return {fAnchorPoint.x, fAnchorPoint.y}; }
void     TransformAdapter2D::setAnchorPoint(const SkPoint& ap) { fAnchorPoint = {ap.x(), ap.y()}; onSync(); }
SkPoint  TransformAdapter2D::getPosition() const { return {fPosition.x, fPosition.y}; }
void     TransformAdapter2D::setPosition(const SkPoint& p) { fPosition = {p.x(), p.y()}; onSync(); }
SkVector TransformAdapter2D::getScale() const { return {fScale.x, fScale.y}; }
void     TransformAdapter2D::setScale(const SkVector& s) { fScale = {s.x(), s.y()}; onSync(); }
void     TransformAdapter2D::setRotation(float r) { fRotation = r; onSync(); }
void     TransformAdapter2D::setSkew(float sk) { fSkew = sk; onSync(); }
void     TransformAdapter2D::setSkewAxis(float sa) { fSkewAxis = sa; onSync(); }

sk_sp<sksg::Transform> AnimationBuilder::attachMatrix2D(const skjson::ObjectValue& jt,
                                                        sk_sp<sksg::Transform> parent,
                                                        bool auto_orient) const {
    const auto* jr = &jt["r"];
    if (jr->is<skjson::NullValue>()) jr = &jt["rz"];
    auto adapter = TransformAdapter2D::Make(*this, jt["a"], jt["p"], jt["s"], *jr, jt["sk"], jt["sa"], auto_orient);
    const bool dispatched = this->dispatchTransformProperty(adapter);
    if (adapter->isStatic()) {
        if (!dispatched && adapter->totalMatrix().isIdentity()) return parent;
        adapter->seek(0);
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }
    return sksg::Transform::MakeConcat(std::move(parent), adapter->node());
}

TransformAdapter3D::TransformAdapter3D(const skjson::ObjectValue& jt, const AnimationBuilder& ab)
    : INHERITED(sksg::Matrix<SkM44>::Make(SkM44())) {
    this->bind(ab, jt["a"], fAnchorPoint);
    this->bind(ab, jt["p"], fPosition);
    this->bind(ab, jt["s"], fScale);
    this->bind(ab, jt["rx"], fRx);
    this->bind(ab, jt["ry"], fRy);
    this->bind(ab, jt["rz"], fRz);
    this->bind(ab, jt["or"], fOrientation);
}
TransformAdapter3D::~TransformAdapter3D() = default;
void TransformAdapter3D::onSync() { this->node()->setMatrix(this->totalMatrix()); }
SkV3 TransformAdapter3D::anchor_point() const { return fAnchorPoint; }
SkV3 TransformAdapter3D::position() const { return fPosition; }
SkV3 TransformAdapter3D::rotation() const {
    const SkV3 ov = static_cast<SkV3>(fOrientation);
    const float o[3] = {ov.x, ov.y, ov.z}; float out[3];
    skia_rs_skottie_core_compute_3d_rotation(o, fRx, fRy, fRz, out);
    return {out[0], out[1], out[2]};
}
SkM44 TransformAdapter3D::totalMatrix() const {
    const SkV3 ap = anchor_point(), pos = position(), scl = static_cast<SkV3>(fScale), ori = static_cast<SkV3>(fOrientation);
    const SkiaRsTransform3DParams p = {{ap.x, ap.y, ap.z}, {pos.x, pos.y, pos.z},
                                       {scl.x, scl.y, scl.z}, {ori.x, ori.y, ori.z}, fRx, fRy, fRz};
    float m[16];
    skia_rs_skottie_core_compute_transform_3d(&p, m);
    return SkM44::ColMajor(m);
}

sk_sp<sksg::Transform> AnimationBuilder::attachMatrix3D(const skjson::ObjectValue& jt,
                                                        sk_sp<sksg::Transform> parent, bool) const {
    auto adapter = TransformAdapter3D::Make(jt, *this);
    if (adapter->isStatic()) {
        float m[16]; adapter->totalMatrix().getColMajor(m);
        if (skia_rs_skottie_core_m44_is_identity(m)) return parent;
        adapter->seek(0);
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }
    return sksg::Transform::MakeConcat(std::move(parent), adapter->node());
}

CameraAdaper::CameraAdaper(const skjson::ObjectValue& jl, const skjson::ObjectValue& jt,
                           const AnimationBuilder& ab, const SkSize& vsz)
    : INHERITED(jt, ab), fViewportSize(vsz)
    , fType(jt["a"].is<skjson::NullValue>() ? CameraType::kOneNode : CameraType::kTwoNode) {
    this->bind(ab, jl["pe"], fZoom);
}
CameraAdaper::~CameraAdaper() = default;
SkM44 CameraAdaper::totalMatrix() const {
    const SkV3 pv = position(), iv = poi(pv), rv = rotation();
    const float p[3] = {pv.x, pv.y, pv.z}, i[3] = {iv.x, iv.y, iv.z}, r[3] = {rv.x, rv.y, rv.z};
    float m[16];
    skia_rs_skottie_core_compute_camera_matrix(p, i, r, fViewportSize.width(), fViewportSize.height(), fZoom, m);
    return SkM44::ColMajor(m);
}
SkV3 CameraAdaper::poi(const SkV3& pos) const {
    const SkV3 ap = fType == CameraType::kOneNode ? SkV3{0, 0, 0} : anchor_point();
    const float p[3] = {pos.x, pos.y, pos.z}, a[3] = {ap.x, ap.y, ap.z}; float out[3];
    skia_rs_skottie_core_compute_camera_poi(fType == CameraType::kOneNode ? 0 : 1, p, a, out);
    return {out[0], out[1], out[2]};
}
sk_sp<sksg::Transform> CameraAdaper::DefaultCameraTransform(const SkSize& vsz) {
    float m[16];
    skia_rs_skottie_core_default_camera_matrix(vsz.width(), vsz.height(), m);
    return sksg::Matrix<SkM44>::Make(SkM44::ColMajor(m));
}
sk_sp<sksg::Transform> AnimationBuilder::attachCamera(const skjson::ObjectValue& jl,
                                                      const skjson::ObjectValue& jt,
                                                      sk_sp<sksg::Transform> parent,
                                                      const SkSize& vsz) const {
    auto a = sk_make_sp<CameraAdaper>(jl, jt, *this, vsz);
    if (a->isStatic()) a->seek(0);
    else fCurrentAnimatorScope->push_back(a);
    return sksg::Transform::MakeConcat(a->node(), std::move(parent));
}

// ============================================================================
// 4. Composition & Layer
// ============================================================================

AnimationBuilder::ScopedAssetRef::ScopedAssetRef(const AnimationBuilder* ab,
                                                 const skjson::ObjectValue& jl) {
    const auto id = ParseDefault<SkString>(jl["refId"], SkString());
    if (id.isEmpty()) { ab->log(Logger::Level::kError, nullptr, "Layer missing refId."); return; }
    const auto* info = ab->fAssets.find(id);
    if (!info) { ab->log(Logger::Level::kError, nullptr, "Asset not found: '%s'.", id.c_str()); return; }
    if (info->fIsAttaching) { ab->log(Logger::Level::kError, nullptr, "Asset cycle detected for: '%s'", id.c_str()); return; }
    info->fIsAttaching = true;
    fInfo = info;
}

CompositionBuilder::CompositionBuilder(const AnimationBuilder& ab, const SkSize& sz,
                                       const skjson::ObjectValue& jcomp) : fSize(sz) {
    int cam_idx = -1;
    if (const skjson::ArrayValue* jlayers = jcomp["layers"]) {
        fLayerBuilders.reserve(SkToInt(jlayers->size()));
        for (const skjson::ObjectValue* jl : *jlayers) {
            if (!jl) continue;
            const auto idx = fLayerBuilders.size();
            fLayerBuilders.emplace_back(*jl, fSize);
            const auto& lb = fLayerBuilders.back();
            fLayerIndexMap.set(lb.index(), idx);
            if (lb.isCamera()) {
                if (cam_idx < 0) cam_idx = SkToInt(idx);
                else ab.log(Logger::Level::kWarning, jl, "Ignoring duplicate camera layer.");
            }
        }
    }
    if (cam_idx >= 0) fCameraTransform = fLayerBuilders[cam_idx].buildTransform(ab, this);
    else if (ParseDefault<int>(jcomp["ddd"], 0) && !fSize.isEmpty())
        fCameraTransform = CameraAdaper::DefaultCameraTransform(fSize);
}
CompositionBuilder::~CompositionBuilder() = default;

LayerBuilder* CompositionBuilder::layerBuilder(int idx) {
    if (idx < 0) return nullptr;
    const auto* i = fLayerIndexMap.find(idx);
    return i ? &fLayerBuilders[SkToInt(*i)] : nullptr;
}
sk_sp<sksg::RenderNode> CompositionBuilder::layerContent(const AnimationBuilder& ab, int idx) {
    auto* lb = layerBuilder(idx);
    return lb ? lb->getContentTree(ab, this) : nullptr;
}
sk_sp<sksg::RenderNode> CompositionBuilder::build(const AnimationBuilder& ab) {
    for (auto& lb : fLayerBuilders) lb.buildTransform(ab, this);
    std::vector<sk_sp<sksg::RenderNode>> layers;
    layers.reserve(fLayerBuilders.size());
    int prev = -1;
    for (auto& lb : fLayerBuilders) {
        if (auto l = lb.buildRenderTree(ab, this, prev)) layers.push_back(std::move(l));
        prev = lb.index();
    }
    if (layers.empty()) return nullptr;
    if (layers.size() == 1) return std::move(layers[0]);
    std::reverse(layers.begin(), layers.end());
    layers.shrink_to_fit();
    return sksg::Group::Make(std::move(layers));
}

namespace {

class MaskAdapter final : public AnimatablePropertyContainer {
public:
    MaskAdapter(const skjson::ObjectValue& jm, const AnimationBuilder& ab, SkBlendMode bm)
        : fPaint(sksg::Color::Make(SK_ColorBLACK)), fBM(bm) {
        fPaint->setAntiAlias(true);
        if (!skia_rs_skottie_core_mask_requires_isolation(static_cast<uint32_t>(bm))) fPaint->setBlendMode(bm);
        this->bind(ab, jm["o"], fOpacity);
        if (this->bind(ab, jm["f"], fFeather)) {
            fFilter = sksg::BlurImageFilter::Make();
            fFilter->setTileMode(SkTileMode::kDecal);
        }
    }
    bool hasEffect() const { return !this->isStatic() || fOpacity < 100 || fFeather != SkV2{0, 0}; }
    sk_sp<sksg::RenderNode> makeMask(sk_sp<sksg::Path> path) const {
        sk_sp<sksg::RenderNode> m = sksg::ImageFilterEffect::Make(sksg::Draw::Make(std::move(path), fPaint), fFilter);
        return skia_rs_skottie_core_mask_requires_isolation(static_cast<uint32_t>(fBM))
            ? sksg::LayerEffect::Make(std::move(m), fBM) : m;
    }
private:
    void onSync() override {
        fPaint->setOpacity(fOpacity * 0.01f);
        if (fFilter) {
            float sx = 0, sy = 0;
            skia_rs_skottie_core_mask_feather_to_sigma(fFeather.x, fFeather.y, &sx, &sy);
            fFilter->setSigma({sx, sy});
        }
    }
    sk_sp<sksg::PaintNode> fPaint;
    SkBlendMode fBM;
    sk_sp<sksg::BlurImageFilter> fFilter;
    Vec2Value fFeather = {0, 0};
    ScalarValue fOpacity = 100;
};

sk_sp<sksg::RenderNode> attach_masks(const skjson::ArrayValue* jm, const AnimationBuilder* ab,
                                     sk_sp<sksg::RenderNode> child) {
    if (!jm) return child;
    struct Rec { sk_sp<sksg::Path> p; sk_sp<MaskAdapter> a; sksg::Merge::Mode mm; };
    skia_private::STArray<4, Rec, true> stack;
    bool has_eff = false;
    for (const skjson::ObjectValue* m : *jm) {
        if (!m) continue;
        const skjson::StringValue* jmode = (*m)["mode"];
        if (!jmode || jmode->size() != 1) { ab->log(Logger::Level::kError, &(*m)["mode"], "Invalid mask mode."); continue; }
        const char mode = *jmode->begin();
        const auto res = skia_rs_skottie_core_resolve_mask_mode(
                static_cast<uint8_t>(mode), ParseDefault<bool>((*m)["inv"], false), stack.empty());
        if (res.status == 1) continue;
        if (res.status != 0) { ab->log(Logger::Level::kWarning, nullptr, "Unsupported mask mode: '%c'.", mode); continue; }
        auto path = ab->attachPath((*m)["pt"]);
        if (!path) { ab->log(Logger::Level::kError, m, "Could not parse mask path."); continue; }
        path->setFillType(res.inverted ? SkPathFillType::kInverseWinding : SkPathFillType::kWinding);
        auto a = sk_make_sp<MaskAdapter>(*m, *ab, static_cast<SkBlendMode>(res.blend_mode));
        ab->attachDiscardableAdapter(a);
        has_eff |= a->hasEffect();
        stack.push_back({std::move(path), std::move(a), static_cast<sksg::Merge::Mode>(res.merge_mode)});
    }
    if (stack.empty()) return child;
    if (!has_eff) {
        sk_sp<sksg::GeometryNode> clip;
        if (stack.size() == 1) clip = std::move(stack.front().p);
        else {
            std::vector<sksg::Merge::Rec> recs;
            recs.reserve(stack.size());
            for (auto& r : stack) recs.push_back({std::move(r.p), r.mm});
            clip = sksg::Merge::Make(std::move(recs));
        }
        return sksg::ClipEffect::Make(std::move(child), std::move(clip), true);
    }
    sk_sp<sksg::RenderNode> mn;
    if (stack.size() == 1) mn = stack.front().a->makeMask(std::move(stack.front().p));
    else {
        std::vector<sk_sp<sksg::RenderNode>> ms;
        ms.reserve(stack.size());
        for (auto& r : stack) ms.push_back(r.a->makeMask(std::move(r.p)));
        mn = sksg::Group::Make(std::move(ms));
    }
    return sksg::MaskEffect::Make(std::move(child), std::move(mn));
}

class LayerController final : public Animator {
public:
    LayerController(AnimatorScope&& anims, sk_sp<sksg::RenderNode> layer,
                    size_t tanims, float in, float out)
        : fAnims(std::move(anims)), fLayer(std::move(layer)), fTCount(tanims), fIn(in), fOut(out) {
        fAnims.shrink_to_fit();
    }
protected:
    StateChanged onSeek(float t) override {
        const bool active = (t >= fIn && t < fOut) || (t > fOut && t <= fIn);
        bool changed = false;
        if (fLayer) { changed |= (fLayer->isVisible() != active); fLayer->setVisible(active); }
        const size_t n = active ? fAnims.size() : fTCount;
        for (size_t i = 0; i < n; ++i) changed |= fAnims[i]->seek(t);
        return changed;
    }
private:
    AnimatorScope fAnims;
    sk_sp<sksg::RenderNode> fLayer;
    size_t fTCount;
    float fIn, fOut;
};

}  // namespace

LayerBuilder::LayerBuilder(const skjson::ObjectValue& jl, const SkSize& csz)
    : fJlayer(jl), fIndex(ParseDefault<int>(jl["ind"], -1))
    , fParentIndex(ParseDefault<int>(jl["parent"], -1))
    , fType(ParseDefault<int>(jl["ty"], -1)), fAutoOrient(ParseDefault<int>(jl["ao"], 0))
    , fInfo{ParseDefault<SkString>(jl["nm"], SkString()), csz,
            ParseDefault<float>(jl["ip"], 0.0f), ParseDefault<float>(jl["op"], 0.0f)} {
    uint32_t flags = 0;
    static constexpr LayerBuilderFunc kFuncs[] = {
        nullptr, &AnimationBuilder::attachPrecompLayer, &AnimationBuilder::attachSolidLayer,
        &AnimationBuilder::attachFootageLayer, &AnimationBuilder::attachNullLayer,
        &AnimationBuilder::attachShapeLayer, &AnimationBuilder::attachTextLayer,
        &AnimationBuilder::attachAudioLayer,
    };
    const uint8_t kind = skia_rs_skottie_core_layer_build_info(fType, &flags);
    fBuilderInfo = {kind < std::size(kFuncs) ? kFuncs[kind] : nullptr, flags};
    if (isCamera() || ParseDefault<int>(jl["ddd"], 0)) fFlags |= Flags::kIs3D;
}
LayerBuilder::~LayerBuilder() = default;
bool LayerBuilder::isCamera() const { return skia_rs_skottie_core_is_camera_layer(fType); }

sk_sp<sksg::Transform> LayerBuilder::buildTransform(const AnimationBuilder& ab, CompositionBuilder* cb) {
    fLayerTransform = getTransform(ab, cb, is3D() ? TransformType::k3D : TransformType::k2D);
    return fLayerTransform;
}
sk_sp<sksg::Transform> LayerBuilder::getTransform(const AnimationBuilder& ab, CompositionBuilder* cb, TransformType tt) {
    const auto mask = (1ul << tt);
    if (!(fFlags & mask)) {
        fFlags |= mask;
        const AnimationBuilder::AutoPropertyTracker apt(&ab, fJlayer, PropertyObserver::NodeType::LAYER);
        AnimationBuilder::AutoScope asc(&ab, std::move(fLayerScope));
        fTransformCache[tt] = doAttachTransform(ab, cb, tt);
        fLayerScope = asc.release();
        fTransformAnimatorCount = fLayerScope.size();
    }
    return fTransformCache[tt];
}
sk_sp<sksg::Transform> LayerBuilder::getParentTransform(const AnimationBuilder& ab, CompositionBuilder* cb, TransformType tt) {
    if (auto* p = cb->layerBuilder(fParentIndex)) return p->getTransform(ab, cb, tt);
    return (tt == TransformType::k3D && !isCamera()) ? cb->getCameraTransform() : nullptr;
}
sk_sp<sksg::Transform> LayerBuilder::doAttachTransform(const AnimationBuilder& ab, CompositionBuilder* cb, TransformType tt) {
    const skjson::ObjectValue* jt = fJlayer["ks"];
    if (!jt) return nullptr;
    auto pt = getParentTransform(ab, cb, tt);
    if (isCamera()) return ab.attachCamera(fJlayer, *jt, sksg::Transform::MakeInverse(std::move(pt)), cb->fSize);
    return is3D() ? ab.attachMatrix3D(*jt, std::move(pt), fAutoOrient)
                  : ab.attachMatrix2D(*jt, std::move(pt), fAutoOrient);
}
const sk_sp<sksg::RenderNode>& LayerBuilder::getContentTree(const AnimationBuilder& ab, CompositionBuilder* cb) {
    if (!(fFlags & kBuiltContent)) {
        fFlags |= Flags::kBuiltContent;
        fContentTree = buildContentTree(ab, cb);
    }
    return fContentTree;
}
sk_sp<sksg::RenderNode> LayerBuilder::buildContentTree(const AnimationBuilder& ab, CompositionBuilder* cb) {
    const AnimationBuilder::AutoPropertyTracker apt(&ab, fJlayer, PropertyObserver::NodeType::LAYER);
    AnimationBuilder::AutoScope asc(&ab, std::move(fLayerScope));
    sk_sp<sksg::RenderNode> layer = fBuilderInfo.fBuilder ? (ab.*(fBuilderInfo.fBuilder))(fJlayer, &fInfo) : nullptr;
    float w = 0, h = 0;
    if (::skottie::Parse<float>(fJlayer["w"], &w) && ::skottie::Parse<float>(fJlayer["h"], &h)) {
#ifdef SK_LEGACY_SKOTTIE_CLIPPING
        constexpr bool force_clip = false;
#else
        constexpr bool force_clip = true;
#endif
        layer = sksg::ClipEffect::Make(std::move(layer), sksg::Rect::Make(SkRect::MakeWH(w, h)), true, force_clip);
    }
    layer = attach_masks(fJlayer["masksProperties"], &ab, std::move(layer));
    const bool tr_eff = (fBuilderInfo.fFlags & 0x01) != 0;
    if (fLayerTransform && !tr_eff) layer = sksg::TransformEffect::Make(std::move(layer), fLayerTransform);
    if (const skjson::ArrayValue* je = fJlayer["ef"]) layer = EffectBuilder(&ab, fInfo.fSize, cb).attachEffects(*je, std::move(layer));
    if (fLayerTransform && tr_eff)  layer = sksg::TransformEffect::Make(std::move(layer), std::move(fLayerTransform));
    if (const skjson::ArrayValue* js = fJlayer["sy"]) layer = EffectBuilder(&ab, fInfo.fSize, cb).attachStyles(*js, std::move(layer));
    if (const skjson::ObjectValue* jt = fJlayer["ks"]) layer = ab.attachOpacity(*jt, std::move(layer));
    fLayerScope = asc.release();
    ab.trackLayerInfo(fInfo);
    return layer;
}
sk_sp<sksg::RenderNode> LayerBuilder::buildRenderTree(const AnimationBuilder& ab, CompositionBuilder* cb, int prev_idx) {
    auto layer = getContentTree(ab, cb);
    const size_t fsc = (fBuilderInfo.fFlags & 0x02) ? fLayerScope.size() : fTransformAnimatorCount;
    ab.fCurrentAnimatorScope->push_back(sk_make_sp<LayerController>(
            std::move(fLayerScope), layer, fsc, fInfo.fInPoint, fInfo.fOutPoint));
    const skjson::BoolValue* jhd = fJlayer["hd"];
    if (jhd ? **jhd : ParseDefault<bool>(fJlayer["td"], false)) return nullptr;
    if (const auto mm = ParseDefault<size_t>(fJlayer["tt"], 0)) {
        uint32_t sgm = 0;
        if (skia_rs_skottie_core_resolve_track_matte_mode(mm, &sgm)) {
            int mi = ParseDefault<int>(fJlayer["tp"], -1);
            if (mi < 0) mi = prev_idx;
            if (mi >= 0) {
                layer = sksg::MaskEffect::Make(std::move(layer), cb->layerContent(ab, mi),
                                               static_cast<sksg::MaskEffect::Mode>(sgm));
            }
        } else {
            ab.log(Logger::Level::kError, nullptr, "Unknown track matte mode: %zu\n", mm);
        }
    }
    return ab.attachBlendMode(fJlayer, std::move(layer));
}

// ============================================================================
// 5. Skottie (AnimationBuilder + Animation)
// ============================================================================

void SceneGraphRevalidator::setRoot(sk_sp<sksg::RenderNode> r) { fRoot = std::move(r); }
void SceneGraphRevalidator::revalidate() { if (fRoot) fRoot->revalidate(nullptr, SkMatrix::I()); }

void AnimationBuilder::log(Logger::Level lvl, const skjson::Value* json, const char fmt[], ...) const {
    if (!fLogger) return;
    char buff[1024];
    va_list va; va_start(va, fmt);
    const int len = vsnprintf(buff, sizeof(buff), fmt, va);
    va_end(va);
    if (len < 0) return;
    if (len >= SkToInt(sizeof(buff))) std::strcpy(buff + sizeof(buff) - 4, "...");
    fLogger->log(lvl, buff, json ? json->toString().c_str() : "");
}

class OpacityAdapter final : public DiscardableAdapterBase<OpacityAdapter, sksg::OpacityEffect> {
public:
    OpacityAdapter(const skjson::ObjectValue& obj, sk_sp<sksg::RenderNode> ch, const AnimationBuilder& ab)
        : INHERITED(sksg::OpacityEffect::Make(std::move(ch))) { this->bind(ab, obj["o"], fOpacity); }
private:
    void onSync() override { this->node()->setOpacity(fOpacity * 0.01f); }
    ScalarValue fOpacity = 100;
    using INHERITED = DiscardableAdapterBase<OpacityAdapter, sksg::OpacityEffect>;
};

sk_sp<sksg::RenderNode> AnimationBuilder::attachOpacity(const skjson::ObjectValue& obj,
                                                        sk_sp<sksg::RenderNode> child) const {
    if (!child) return nullptr;
    auto a = OpacityAdapter::Make(obj, child, *this);
    if (a->isStatic()) a->seek(0);
    const bool disp = this->dispatchOpacityProperty(a->node());
    if (a->isStatic()) {
        if (!disp && a->node()->getOpacity() >= 1) return child;
    } else {
        fCurrentAnimatorScope->push_back(a);
    }
    return a->node();
}

AnimationBuilder::AnimationBuilder(sk_sp<ResourceProvider> rp, sk_sp<SkFontMgr> fm,
                                   sk_sp<PropertyObserver> po, sk_sp<Logger> lg,
                                   sk_sp<MarkerObserver> mo, sk_sp<PrecompInterceptor> pi,
                                   sk_sp<ExpressionManager> em, sk_sp<SkShapers::Factory> sf,
                                   Animation::Builder::Stats* st, const SkSize& sz,
                                   float dur, float fr, uint32_t flags)
    : fResourceProvider(std::move(rp)), fFontMgr(std::move(fm)), fPropertyObserver(std::move(po))
    , fLogger(std::move(lg)), fMarkerObserver(std::move(mo)), fPrecompInterceptor(std::move(pi))
    , fExpressionManager(std::move(em)), fShapingFactory(std::move(sf))
    , fRevalidator(sk_make_sp<SceneGraphRevalidator>()), fSlotManager(sk_make_sp<SlotManager>(fRevalidator))
    , fStats(st), fCompSize(sz), fDuration(dur), fFrameRate(fr), fFlags(flags), fHasNontrivialBlending(false) {}

AnimationBuilder::AnimationInfo AnimationBuilder::parse(const skjson::ObjectValue& jroot) {
    dispatchMarkers(jroot["markers"]);
    AutoScope asc(this);
    AutoPropertyTracker apt(this, jroot, PropertyObserver::NodeType::COMPOSITION);
    parseAssets(jroot["assets"]);
    parseFonts(jroot["fonts"], jroot["chars"]);
    fSlotsRoot = jroot["slots"];
    auto root = CompositionBuilder(*this, fCompSize, jroot).build(*this);
    auto anims = asc.release();
    anims.shrink_to_fit();
    fStats->fAnimatorCount = anims.size();
    fRevalidator->setRoot(root);
    fRevalidator->revalidate();
    return {std::move(root), std::move(anims), std::move(fSlotManager), std::move(fLayerInfo)};
}

void AnimationBuilder::parseAssets(const skjson::ArrayValue* ja) {
    if (!ja) return;
    for (const skjson::ObjectValue* a : *ja) {
        if (a) fAssets.set(ParseDefault<SkString>((*a)["id"], SkString()), {a, false});
    }
}

void AnimationBuilder::dispatchMarkers(const skjson::ArrayValue* jm) const {
    if (!fMarkerObserver || !jm) return;
    for (const skjson::ObjectValue* m : *jm) {
        if (!m) continue;
        const skjson::StringValue* nm = (*m)["cm"];
        float t0 = 0, t1 = 0;
        if (nm && skia_rs_skottie_core_compute_marker_range(
                ParseDefault((*m)["tm"], -1.0f), ParseDefault((*m)["dr"], -1.0f),
                fFrameRate, fDuration, &t0, &t1)) {
            fMarkerObserver->onMarker(nm->begin(), t0, t1);
        } else {
            this->log(Logger::Level::kWarning, m, "Ignoring unexpected marker.");
        }
    }
}

bool AnimationBuilder::dispatchColorProperty(const sk_sp<sksg::Color>& c) const {
    bool d = false;
    if (fPropertyObserver) fPropertyObserver->onColorProperty(fPropertyObserverContext,
            [&] { d = true; return std::make_unique<ColorPropertyHandle>(c, fRevalidator); });
    return d;
}
bool AnimationBuilder::dispatchOpacityProperty(const sk_sp<sksg::OpacityEffect>& o) const {
    bool d = false;
    if (fPropertyObserver) fPropertyObserver->onOpacityProperty(fPropertyObserverContext,
            [&] { d = true; return std::make_unique<OpacityPropertyHandle>(o, fRevalidator); });
    return d;
}
bool AnimationBuilder::dispatchTextProperty(const sk_sp<TextAdapter>& t, const skjson::ObjectValue* jt) const {
    bool d = false;
    if (jt) if (const skjson::StringValue* sid = (*jt)["sid"]) {
        fSlotManager->trackTextValue(SkString(sid->begin()), t); d = true;
    }
    if (fPropertyObserver) fPropertyObserver->onTextProperty(fPropertyObserverContext,
            [&] { d = true; return std::make_unique<TextPropertyHandle>(t, fRevalidator); });
    return d;
}
bool AnimationBuilder::dispatchTransformProperty(const sk_sp<TransformAdapter2D>& t) const {
    bool d = false;
    if (fPropertyObserver) fPropertyObserver->onTransformProperty(fPropertyObserverContext,
            [&] { d = true; return std::make_unique<TransformPropertyHandle>(t, fRevalidator); });
    return d;
}
sk_sp<ExpressionManager> AnimationBuilder::expression_manager() const { return fExpressionManager; }
void AnimationBuilder::AutoPropertyTracker::updateContext(PropertyObserver*, const skjson::ObjectValue& obj) {
    const skjson::StringValue* nm = obj["nm"];
    fBuilder->fPropertyObserverContext = nm ? nm->begin() : fPrevContext;
}

}  // namespace skottie::internal

namespace skottie {

Animation::Builder::Builder(uint32_t flags) : fFlags(flags) {}
Animation::Builder::Builder(const Builder&) = default;
Animation::Builder::Builder(Builder&&) = default;
Animation::Builder::~Builder() = default;
Animation::Builder& Animation::Builder::setResourceProvider(sk_sp<ResourceProvider> v) { fResourceProvider = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setFontManager(sk_sp<SkFontMgr> v) { fFontMgr = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setPropertyObserver(sk_sp<PropertyObserver> v) { fPropertyObserver = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setLogger(sk_sp<Logger> v) { fLogger = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setMarkerObserver(sk_sp<MarkerObserver> v) { fMarkerObserver = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setPrecompInterceptor(sk_sp<PrecompInterceptor> v) { fPrecompInterceptor = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setExpressionManager(sk_sp<ExpressionManager> v) { fExpressionManager = std::move(v); return *this; }
Animation::Builder& Animation::Builder::setTextShapingFactory(sk_sp<SkShapers::Factory> v) { fShapingFactory = std::move(v); return *this; }

sk_sp<Animation> Animation::Builder::make(SkStream* s) {
    if (!s->hasLength()) {
        if (fLogger) fLogger->log(Logger::Level::kError, "Cannot parse streaming content.\n");
        return nullptr;
    }
    auto d = SkData::MakeFromStream(s, s->getLength());
    if (!d) {
        if (fLogger) fLogger->log(Logger::Level::kError, "Failed to read the input stream.\n");
        return nullptr;
    }
    return this->make(static_cast<const char*>(d->data()), d->size());
}

sk_sp<Animation> Animation::Builder::make(const char* data, size_t len) {
    TRACE_EVENT0("skottie", TRACE_FUNC);
    class NullRP final : public ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };
    auto rp = fResourceProvider ? fResourceProvider : sk_make_sp<NullRP>();
    fStats = Stats{};
    fStats.fJsonSize = len;
    const auto t0 = std::chrono::steady_clock::now();
    const skjson::DOM dom(data, len);
    if (!dom.root().is<skjson::ObjectValue>()) {
        if (fLogger) fLogger->log(Logger::Level::kError, "Failed to parse JSON input.\n");
        return nullptr;
    }
    const auto& json = dom.root().as<skjson::ObjectValue>();
    const auto t1 = std::chrono::steady_clock::now();
    fStats.fJsonParseTimeMS = std::chrono::duration<float, std::milli>{t1 - t0}.count();

    const auto version = ParseDefault<SkString>(json["v"], SkString());
    const auto size    = SkSize::Make(ParseDefault<float>(json["w"], 0), ParseDefault<float>(json["h"], 0));
    const auto fps_raw = ParseDefault<float>(json["fr"], -1.0f);
    const auto in_raw  = ParseDefault<float>(json["ip"], 0.0f);
    const auto out_raw = ParseDefault<float>(json["op"], SK_ScalarMax);

    SkiaRsAnimationTiming timing{};
    if (!skia_rs_skottie_core_validate_animation_params(size.width(), size.height(), fps_raw, in_raw, out_raw, &timing)) {
        if (fLogger) {
            const auto msg = SkStringPrintf("Invalid animation params (size: [%f %f], frame rate: %f, "
                                            "in-point: %f, out-point: %f)\n",
                                            size.width(), size.height(), fps_raw, in_raw, std::max(out_raw, in_raw));
            fLogger->log(Logger::Level::kError, msg.c_str());
        }
        return nullptr;
    }

    auto sf = fShapingFactory ? fShapingFactory : ::SkShapers::Primitive::Factory();
    internal::AnimationBuilder b(std::move(rp), fFontMgr, std::move(fPropertyObserver), std::move(fLogger),
                                 std::move(fMarkerObserver), std::move(fPrecompInterceptor),
                                 std::move(fExpressionManager), std::move(sf), &fStats, size,
                                 timing.duration, timing.fps, fFlags);
    auto ainfo = b.parse(json);
    fSlotManager = ainfo.fSlotManager;
    fLayerInfo = std::move(ainfo.fLayerInfo);
    const auto t2 = std::chrono::steady_clock::now();
    fStats.fSceneParseTimeMS = std::chrono::duration<float, std::milli>{t2 - t1}.count();
    fStats.fTotalLoadTimeMS  = std::chrono::duration<float, std::milli>{t2 - t0}.count();
    if (!ainfo.fSceneRoot && fLogger) fLogger->log(Logger::Level::kError, "Could not parse animation.\n");
    const uint32_t flags = b.hasNontrivialBlending()
            ? static_cast<uint32_t>(Animation::Flags::kRequiresTopLevelIsolation) : 0u;
    return sk_sp<Animation>(new Animation(std::move(ainfo.fSceneRoot), std::move(ainfo.fAnimators),
            std::move(version), size, timing.in_point, timing.out_point, timing.duration, timing.fps, flags));
}

sk_sp<Animation> Animation::Builder::makeFromFile(const char path[]) {
    const auto d = SkData::MakeFromFileName(path);
    return d ? make(static_cast<const char*>(d->data()), d->size()) : nullptr;
}

Animation::Animation(sk_sp<sksg::RenderNode> root, std::vector<sk_sp<internal::Animator>>&& anims,
                     SkString ver, const SkSize& sz, double in, double out, double dur, double fps, uint32_t fl)
    : fSceneRoot(std::move(root)), fAnimators(std::move(anims)), fVersion(std::move(ver))
    , fSize(sz), fInPoint(in), fOutPoint(out), fDuration(dur), fFPS(fps), fFlags(fl) {}
Animation::~Animation() = default;

void Animation::render(SkCanvas* c, const SkRect* dst) const { render(c, dst, 0); }
void Animation::render(SkCanvas* c, const SkRect* dst, RenderFlags flags) const {
    TRACE_EVENT0("skottie", TRACE_FUNC);
    if (!fSceneRoot) return;
    SkAutoCanvasRestore acr(c, true);
    const SkRect src = SkRect::MakeSize(size());
    if (dst) c->concat(SkMatrix::RectToRectOrIdentity(src, *dst, SkMatrix::kCenter_ScaleToFit));
    if (!(flags & RenderFlag::kDisableTopLevelClipping)) c->clipRect(src);
    if ((fFlags & Flags::kRequiresTopLevelIsolation) && !(flags & RenderFlag::kSkipTopLevelIsolation)) {
        c->saveLayer(src, nullptr);
    }
    fSceneRoot->render(c);
}

void Animation::seekFrame(double t, sksg::InvalidationController* ic) {
    TRACE_EVENT0("skottie", TRACE_FUNC);
    if (!fSceneRoot) return;
    const float ct = skia_rs_skottie_core_compute_seek_frame_time(t, fInPoint, fOutPoint);
    for (const auto& a : fAnimators) a->seek(ct);
    fSceneRoot->revalidate(ic, SkMatrix::I());
}
void Animation::seekFrameTime(double t, sksg::InvalidationController* ic) { seekFrame(t * fFPS, ic); }
sk_sp<Animation> Animation::Make(const char* d, size_t n) { return Builder().make(d, n); }
sk_sp<Animation> Animation::Make(SkStream* s) { return Builder().make(s); }
sk_sp<Animation> Animation::MakeFromFile(const char p[]) { return Builder().makeFromFile(p); }

// ============================================================================
// 6. SkottieProperty & SlotManager
// ============================================================================

bool TextPropertyValue::operator==(const TextPropertyValue& o) const {
    return fTypeface == o.fTypeface && fText == o.fText && fTextSize == o.fTextSize &&
           fStrokeWidth == o.fStrokeWidth && fLineHeight == o.fLineHeight &&
           fLineShift == o.fLineShift && fAscent == o.fAscent && fMaxLines == o.fMaxLines &&
           fHAlign == o.fHAlign && fVAlign == o.fVAlign && fResize == o.fResize &&
           fLineBreak == o.fLineBreak && fDirection == o.fDirection &&
           fCapitalization == o.fCapitalization && fBox == o.fBox && fFillColor == o.fFillColor &&
           fStrokeColor == o.fStrokeColor && fPaintOrder == o.fPaintOrder &&
           fStrokeJoin == o.fStrokeJoin && fHasFill == o.fHasFill && fHasStroke == o.fHasStroke &&
           fDecorator == o.fDecorator && fLocale == o.fLocale && fFontFamily == o.fFontFamily &&
           fTextTracking == o.fTextTracking;
}
bool TextPropertyValue::operator!=(const TextPropertyValue& o) const { return !(*this == o); }

bool TransformPropertyValue::operator==(const TransformPropertyValue& o) const {
    return fAnchorPoint == o.fAnchorPoint && fPosition == o.fPosition && fScale == o.fScale &&
           fSkew == o.fSkew && fSkewAxis == o.fSkewAxis;
}
bool TransformPropertyValue::operator!=(const TransformPropertyValue& o) const { return !(*this == o); }

#define SKOTTIE_DEFINE_PROP_HANDLE_CTORS(HandleT, NodeT)                                  \
    template <> SK_API HandleT::PropertyHandle(sk_sp<NodeT> n) : fNode(std::move(n)), fRevalidator(nullptr) {} \
    template <> SK_API HandleT::PropertyHandle(const HandleT& o) : fNode(o.fNode), fRevalidator(o.fRevalidator) {} \
    template <> SK_API HandleT::~PropertyHandle() {}

SKOTTIE_DEFINE_PROP_HANDLE_CTORS(ColorPropertyHandle, sksg::Color)
template <> SK_API ColorPropertyValue ColorPropertyHandle::get() const { return fNode->getColor(); }
template <> SK_API void ColorPropertyHandle::set(const ColorPropertyValue& c) {
    fNode->setColor(c); if (fRevalidator) fRevalidator->revalidate();
}

SKOTTIE_DEFINE_PROP_HANDLE_CTORS(OpacityPropertyHandle, sksg::OpacityEffect)
template <> SK_API OpacityPropertyValue OpacityPropertyHandle::get() const {
    return skia_rs_skottie_core_opacity_to_percent(fNode->getOpacity());
}
template <> SK_API void OpacityPropertyHandle::set(const OpacityPropertyValue& o) {
    fNode->setOpacity(skia_rs_skottie_core_percent_to_opacity(o));
    if (fRevalidator) fRevalidator->revalidate();
}

SKOTTIE_DEFINE_PROP_HANDLE_CTORS(TextPropertyHandle, internal::TextAdapter)
template <> SK_API TextPropertyValue TextPropertyHandle::get() const { return fNode->getText(); }
template <> SK_API void TextPropertyHandle::set(const TextPropertyValue& t) {
    fNode->setText(t); if (fRevalidator) fRevalidator->revalidate();
}

SKOTTIE_DEFINE_PROP_HANDLE_CTORS(TransformPropertyHandle, internal::TransformAdapter2D)
template <> SK_API TransformPropertyValue TransformPropertyHandle::get() const {
    return {fNode->getAnchorPoint(), fNode->getPosition(), fNode->getScale(),
            fNode->getRotation(), fNode->getSkew(), fNode->getSkewAxis()};
}
template <> SK_API void TransformPropertyHandle::set(const TransformPropertyValue& t) {
    fNode->setAnchorPoint(t.fAnchorPoint); fNode->setPosition(t.fPosition);
    fNode->setScale(t.fScale); fNode->setRotation(t.fRotation);
    fNode->setSkew(t.fSkew); fNode->setSkewAxis(t.fSkewAxis);
    if (fRevalidator) fRevalidator->revalidate();
}
#undef SKOTTIE_DEFINE_PROP_HANDLE_CTORS

void PropertyObserver::onColorProperty(const char[], const LazyHandle<ColorPropertyHandle>&) {}
void PropertyObserver::onOpacityProperty(const char[], const LazyHandle<OpacityPropertyHandle>&) {}
void PropertyObserver::onTextProperty(const char[], const LazyHandle<TextPropertyHandle>&) {}
void PropertyObserver::onTransformProperty(const char[], const LazyHandle<TransformPropertyHandle>&) {}
void PropertyObserver::onEnterNode(const char[], NodeType) {}
void PropertyObserver::onLeavingNode(const char[], NodeType) {}

class SlotManager::ImageAssetProxy final : public skresources::ImageAsset {
public:
    explicit ImageAssetProxy(sk_sp<skresources::ImageAsset> a) : fAsset(std::move(a)) {}
    bool isMultiFrame() override { return true; }
    FrameData getFrameData(float t) override {
        return fAsset ? fAsset->getFrameData(t)
                      : FrameData{nullptr, SkSamplingOptions(SkFilterMode::kLinear, SkMipmapMode::kNearest),
                                  SkMatrix::I(), SizeFit::kCenter};
    }
    void setImageAsset(sk_sp<skresources::ImageAsset> a) { fAsset = std::move(a); }
    sk_sp<const skresources::ImageAsset> getImageAsset() const { return fAsset; }
private:
    sk_sp<skresources::ImageAsset> fAsset;
};

SlotManager::SlotManager(sk_sp<internal::SceneGraphRevalidator> r) : fRevalidator(std::move(r)) {}
SlotManager::~SlotManager() = default;

bool SlotManager::setColorSlot(const SlotID& id, SkColor c) {
    auto c4 = SkColor4f::FromColor(c);
    ColorValue v{c4.fR, c4.fG, c4.fB, c4.fA};
    if (auto* g = fColorMap.find(id)) {
        for (auto& p : *g) { *(p.value) = v; p.adapter->onSync(); }
        fRevalidator->revalidate(); return true;
    }
    return false;
}
bool SlotManager::setImageSlot(const SlotID& id, const sk_sp<skresources::ImageAsset>& i) {
    if (auto* g = fImageMap.find(id)) {
        for (auto& a : *g) a->setImageAsset(i);
        fRevalidator->revalidate(); return true;
    }
    return false;
}
bool SlotManager::setScalarSlot(const SlotID& id, float s) {
    if (auto* g = fScalarMap.find(id)) {
        for (auto& p : *g) { *(p.value) = s; p.adapter->onSync(); }
        fRevalidator->revalidate(); return true;
    }
    return false;
}
bool SlotManager::setVec2Slot(const SlotID& id, SkV2 v) {
    if (auto* g = fVec2Map.find(id)) {
        for (auto& p : *g) { *(p.value) = v; p.adapter->onSync(); }
        fRevalidator->revalidate(); return true;
    }
    return false;
}
bool SlotManager::setTextSlot(const SlotID& id, const TextPropertyValue& t) {
    if (auto* g = fTextMap.find(id)) {
        for (auto& a : *g) a->setText(t);
        fRevalidator->revalidate(); return true;
    }
    return false;
}

std::optional<SkColor> SlotManager::getColorSlot(const SlotID& id) const {
    const auto* g = fColorMap.find(id);
    return g && !g->empty() ? std::optional<SkColor>(*(g->at(0).value)) : std::nullopt;
}
sk_sp<const skresources::ImageAsset> SlotManager::getImageSlot(const SlotID& id) const {
    const auto* g = fImageMap.find(id);
    return g && !g->empty() ? g->at(0)->getImageAsset() : nullptr;
}
std::optional<float> SlotManager::getScalarSlot(const SlotID& id) const {
    const auto* g = fScalarMap.find(id);
    return g && !g->empty() ? std::optional<float>(*(g->at(0).value)) : std::nullopt;
}
std::optional<SkV2> SlotManager::getVec2Slot(const SlotID& id) const {
    const auto* g = fVec2Map.find(id);
    return g && !g->empty() ? std::optional<SkV2>(*(g->at(0).value)) : std::nullopt;
}
std::optional<TextPropertyValue> SlotManager::getTextSlot(const SlotID& id) const {
    const auto* g = fTextMap.find(id);
    return g && !g->empty() ? std::optional<TextPropertyValue>(g->at(0)->getText()) : std::nullopt;
}

void SlotManager::trackColorValue(const SlotID& id, ColorValue* v, sk_sp<internal::AnimatablePropertyContainer> a) {
    fColorMap[id].push_back({v, std::move(a)});
}
sk_sp<skresources::ImageAsset> SlotManager::trackImageValue(const SlotID& id, sk_sp<skresources::ImageAsset> a) {
    auto p = sk_make_sp<ImageAssetProxy>(std::move(a)); fImageMap[id].push_back(p); return p;
}
void SlotManager::trackScalarValue(const SlotID& id, ScalarValue* v, sk_sp<internal::AnimatablePropertyContainer> a) {
    fScalarMap[id].push_back({v, std::move(a)});
}
void SlotManager::trackVec2Value(const SlotID& id, Vec2Value* v, sk_sp<internal::AnimatablePropertyContainer> a) {
    fVec2Map[id].push_back({v, std::move(a)});
}
void SlotManager::trackTextValue(const SlotID& id, sk_sp<internal::TextAdapter> a) {
    fTextMap[id].push_back(std::move(a));
}
SlotManager::SlotInfo SlotManager::getSlotInfo() const {
    SlotInfo si;
    for (const auto& c : fColorMap)  si.fColorSlotIDs.push_back(c.first);
    for (const auto& s : fScalarMap) si.fScalarSlotIDs.push_back(s.first);
    for (const auto& v : fVec2Map)   si.fVec2SlotIDs.push_back(v.first);
    for (const auto& i : fImageMap)  si.fImageSlotIDs.push_back(i.first);
    for (const auto& t : fTextMap)   si.fTextSlotIDs.push_back(t.first);
    return si;
}

// ============================================================================
// 7. Animators (Rust-owned SkiaRsKeyframeTrack + unified templates)
// ============================================================================

VectorValue::operator SkV3() const {
    return {size() > 0 ? (*this)[0] : 0.0f,
            size() > 1 ? (*this)[1] : 0.0f,
            size() > 2 ? (*this)[2] : 0.0f};
}
ColorValue::operator SkColor() const { return static_cast<SkColor4f>(*this).toSkColor(); }
ColorValue::operator SkColor4f() const {
    auto pin01 = [](float x) -> float {
        const float m = (1.0f < x) ? 1.0f : x;
        return (0.0f < m) ? m : 0.0f;
    };
    return {size() > 0 ? pin01((*this)[0]) : 0.0f,
            size() > 1 ? pin01((*this)[1]) : 0.0f,
            size() > 2 ? pin01((*this)[2]) : 0.0f,
            size() > 3 ? pin01((*this)[3]) : 1.0f};
}

ShapeValue::operator SkPath() const {
    const size_t vc = size() / 6;
    if (vc == 0) return SkPath();
    SkPathBuilder path;
    path.incReserve(1 + SkToInt(vc * 3));
    const size_t max_cmds = vc + 2;
    skia_private::AutoSTMalloc<64, SkiaRsShapeCommand> cmds(max_cmds);
    const size_t n = skia_rs_skottie_core_decode_shape_into(data(), size(), cmds.get(), max_cmds);
    for (size_t i = 0; i < n; ++i) {
        const auto& cmd = cmds[i];
        switch (cmd.kind) {
            case 0: path.moveTo(cmd.p1[0], cmd.p1[1]); break;
            case 1: path.lineTo(cmd.p1[0], cmd.p1[1]); break;
            case 2: path.cubicTo({cmd.c0[0], cmd.c0[1]}, {cmd.c1[0], cmd.c1[1]}, {cmd.p1[0], cmd.p1[1]}); break;
            case 3: path.close(); break;
        }
    }
    return path.detach();
}

namespace internal {

Animator::StateChanged AnimatablePropertyContainer::onSeek(float t) {
    bool changed = !fHasSynced;
    for (const auto& a : fAnimators) changed |= a->seek(t);
    if (changed) { this->onSync(); fHasSynced = true; }
    return changed;
}
void AnimatablePropertyContainer::attachDiscardableAdapter(sk_sp<AnimatablePropertyContainer> ch) {
    if (!ch) return;
    if (ch->isStatic()) { ch->seek(0); return; }
    fAnimators.push_back(std::move(ch));
}
void AnimatablePropertyContainer::shrink_to_fit() { fAnimators.shrink_to_fit(); }

bool AnimatablePropertyContainer::bindImpl(const AnimationBuilder& ab,
                                           const skjson::ObjectValue* jprop,
                                           AnimatorBuilder& builder) {
    if (!jprop) return false;
    if (const skjson::StringValue* sid = (*jprop)["sid"]) {
        if (!ab.getSlotsRoot()) {
            ab.log(Logger::Level::kWarning, jprop,
                   "Slotid found but no slots were found in the json. Using default values.");
        } else if (const skjson::ObjectValue* slot = (*ab.getSlotsRoot())[sid->begin()]) {
            jprop = (*slot)["p"];
        } else {
            ab.log(Logger::Level::kWarning, jprop,
                   "Specified slotID not found in 'slots'. Using default values.");
        }
    }
    const auto& ja = (*jprop)["a"];
    const auto& jk = (*jprop)["k"];
    if (const skjson::StringValue* expr = (*jprop)["x"]) {
        if (!ab.expression_manager()) {
            ab.log(Logger::Level::kWarning, jprop,
                   "Expression encountered but ExpressionManager not provided.");
        } else {
            builder.parseValue(ab, jk);
            if (auto ea = builder.makeFromExpression(*ab.expression_manager(), expr->begin())) {
                fAnimators.push_back(std::move(ea));
                return true;
            }
        }
    }
    if (!ParseDefault<bool>(ja, false)) {
        if (builder.parseValue(ab, jk)) return true;
        if (!ja.is<skjson::NullValue>()) {
            ab.log(Logger::Level::kError, jprop, "Could not parse (explicit) static property.");
            return false;
        }
    }
    sk_sp<KeyframeAnimator> anim;
    const skjson::ArrayValue* jkfs = jk;
    if (jkfs && jkfs->size() > 0) anim = builder.makeFromKeyframes(ab, *jkfs);
    if (!anim) {
        ab.log(Logger::Level::kError, jprop, "Could not parse keyframed property.");
        return false;
    }
    if (anim->isConstant()) anim->seek(0);
    else fAnimators.push_back(std::move(anim));
    return true;
}

KeyframeAnimator::~KeyframeAnimator() { skia_rs_skottie_core_kf_track_destroy(fTrack); }
bool KeyframeAnimator::isConstant() const { return skia_rs_skottie_core_kf_track_is_constant(fTrack); }
KeyframeAnimator::LERPInfo KeyframeAnimator::getLERPInfo(float t) const {
    const auto info = skia_rs_skottie_core_kf_track_seek_lerp(fTrack, t);
    Keyframe::Value v0, v1; v0.idx = info.v0_bits; v1.idx = info.v1_bits;
    return {info.weight, v0, v1};
}

AnimatorBuilder::~AnimatorBuilder() = default;

static void read_kf_easing(const skjson::ObjectValue& jkf, bool& hold, bool& has_h, SkPoint& c0, SkPoint& c1) {
    hold = ParseDefault(jkf["h"], false);
    c0 = {0, 0}; c1 = {0, 0};
    has_h = !hold && ::skottie::Parse(jkf["o"], &c0) && ::skottie::Parse(jkf["i"], &c1);
}

SkiaRsKeyframeTrack* AnimatorBuilder::parseKeyframes(const AnimationBuilder& ab,
                                                     const skjson::ArrayValue& jkfs) {
    auto* tr = skia_rs_skottie_core_kf_track_new(fType == Keyframe::Value::Type::kScalar, 0, jkfs.size());
    for (size_t i = 0; i < jkfs.size(); ++i) {
        const skjson::ObjectValue* jkf = jkfs[i];
        float t = 0;
        Keyframe::Value v{};
        bool ok = jkf && ::skottie::Parse<float>((*jkf)["t"], &t);
        if (ok) {
            ok = parseKFValue(ab, *jkf, (*jkf)["s"], &v);
            if (!ok && i > 0 && i == jkfs.size() - 1) {
                const skjson::ObjectValue* prev = jkfs[i - 1];
                ok = prev && parseKFValue(ab, *jkf, (*prev)["e"], &v);
            }
        }
        bool hold = false, has_h = false; SkPoint c0, c1;
        if (ok) {
            read_kf_easing(*jkf, hold, has_h, c0, c1);
            ok = skia_rs_skottie_core_kf_track_push(tr, t, v.idx, hold, has_h, c0.fX, c0.fY, c1.fX, c1.fY);
        }
        if (!ok) { skia_rs_skottie_core_kf_track_destroy(tr); return nullptr; }
    }
    if (!skia_rs_skottie_core_kf_track_finish(tr)) { skia_rs_skottie_core_kf_track_destroy(tr); return nullptr; }
    return tr;
}

namespace {

template <typename Fn>
class FnAnimator final : public Animator {
public:
    explicit FnAnimator(Fn fn) : fFn(std::move(fn)) {}
private:
    StateChanged onSeek(float t) override { return fFn(t); }
    Fn fFn;
};

template <typename Fn>
class FnKeyframeAnimator final : public KeyframeAnimator {
public:
    FnKeyframeAnimator(SkiaRsKeyframeTrack* tr, Fn fn) : KeyframeAnimator(tr), fFn(std::move(fn)) {}
private:
    StateChanged onSeek(float t) override { return fFn(this->track(), t); }
    Fn fFn;
};

template <typename Fn>
sk_sp<KeyframeAnimator> make_kf_anim(SkiaRsKeyframeTrack* tr, Fn&& fn) {
    return tr ? sk_make_sp<FnKeyframeAnimator<std::decay_t<Fn>>>(tr, std::forward<Fn>(fn)) : nullptr;
}

class ScalarAnimatorBuilder final : public AnimatorBuilder {
public:
    explicit ScalarAnimatorBuilder(ScalarValue* target) : AnimatorBuilder(Keyframe::Value::Type::kScalar), fTarget(target) {}
    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& ab, const skjson::ArrayValue& jkfs) override {
        ScalarValue* dst = fTarget;
        return make_kf_anim(parseKeyframes(ab, jkfs),
                [dst](SkiaRsKeyframeTrack* tr, float t) { return skia_rs_skottie_core_kf_track_seek_scalar(tr, t, dst); });
    }
    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        auto ev = em.createNumberExpressionEvaluator(expr); ScalarValue* dst = fTarget;
        auto fn = [ev = std::move(ev), dst](float t) {
            auto old = *dst; *dst = ev->evaluate(t); return *dst != old;
        };
        return sk_make_sp<FnAnimator<decltype(fn)>>(std::move(fn));
    }
    bool parseValue(const AnimationBuilder&, const skjson::Value& jv) const override { return ::skottie::Parse(jv, fTarget); }
private:
    bool parseKFValue(const AnimationBuilder&, const skjson::ObjectValue&, const skjson::Value& jv, Keyframe::Value* v) override {
        return ::skottie::Parse(jv, &v->flt);
    }
    ScalarValue* fTarget;
};

class TextAnimatorBuilder final : public AnimatorBuilder {
public:
    explicit TextAnimatorBuilder(TextValue* target) : AnimatorBuilder(Keyframe::Value::Type::kIndex), fTarget(target) {}
    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& ab, const skjson::ArrayValue& jkfs) override {
        fValues.reserve(jkfs.size());
        auto* tr = parseKeyframes(ab, jkfs);
        if (!tr) return nullptr;
        fValues.shrink_to_fit();
        TextValue* dst = fTarget;
        return make_kf_anim(tr, [vals = std::move(fValues), dst](SkiaRsKeyframeTrack* t, float tm) {
            const auto li = skia_rs_skottie_core_kf_track_seek_lerp(t, tm);
            if (*dst != vals[li.v0_bits]) { *dst = vals[li.v0_bits]; return true; }
            return false;
        });
    }
    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        auto ev = em.createStringExpressionEvaluator(expr); TextValue* dst = fTarget;
        auto fn = [ev = std::move(ev), dst](float t) {
            auto old = dst->fText; dst->fText = ev->evaluate(t); return dst->fText != old;
        };
        return sk_make_sp<FnAnimator<decltype(fn)>>(std::move(fn));
    }
    bool parseValue(const AnimationBuilder& ab, const skjson::Value& jv) const override { return Parse(jv, ab, fTarget); }
private:
    bool parseKFValue(const AnimationBuilder& ab, const skjson::ObjectValue&, const skjson::Value& jv, Keyframe::Value* v) override {
        TextValue val;
        if (!Parse(jv, ab, &val)) return false;
        if (fValues.empty() || val != fValues.back()) fValues.push_back(std::move(val));
        v->idx = SkToU32(fValues.size() - 1);
        return true;
    }
    std::vector<TextValue> fValues;
    TextValue* fTarget;
};

class Vec2AnimatorBuilder final : public AnimatorBuilder {
public:
    struct SpatialVal { Vec2Value v2; sk_sp<SkContourMeasure> cm; };
    Vec2AnimatorBuilder(Vec2Value* vt, float* rt) : AnimatorBuilder(Keyframe::Value::Type::kIndex), fVT(vt), fRT(rt) {}
    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& ab, const skjson::ArrayValue& jkfs) override {
        fVals.reserve(jkfs.size());
        auto* tr = parseKeyframes(ab, jkfs);
        if (!tr) return nullptr;
        fVals.shrink_to_fit();
        Vec2Value* vt = fVT; float* rt = fRT;
        return make_kf_anim(tr, [vals = std::move(fVals), vt, rt](SkiaRsKeyframeTrack* track, float t) {
            auto adj = skia_rs_skottie_core_kf_track_seek_lerp(track, t);
            if (rt) {
                adj = skia_rs_skottie_core_vec2_adjust_for_rotation(adj, vals.size(), true);
            }
            auto apply = [&](const Vec2Value& nv, const Vec2Value& tan) {
                bool ch = (nv != *vt); *vt = nv;
                if (rt) {
                    const float nr = skia_rs_skottie_core_vec2_tangent_to_degrees(tan.x, tan.y);
                    ch |= (nr != *rt); *rt = nr;
                }
                return ch;
            };
            const auto& v0 = vals[adj.v0_bits];
            if (v0.cm) {
                SkPoint pos; SkVector tan;
                const float len = v0.cm->length();
                if (v0.cm->getPosTan(len * adj.weight, &pos, &tan)) {
                    float p[2] = {pos.fX, pos.fY}, tv[2] = {tan.fX, tan.fY};
                    skia_rs_skottie_core_vec2_extrapolate_spatial(p, tv, len, adj.weight);
                    return apply({p[0], p[1]}, {tan.fX, tan.fY});
                }
            }
            const auto& v1 = vals[adj.v1_bits];
            return apply(Lerp(v0.v2, v1.v2, adj.weight), v1.v2 - v0.v2);
        });
    }
    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        auto ev = em.createArrayExpressionEvaluator(expr); Vec2Value* vt = fVT;
        auto fn = [ev = std::move(ev), vt](float t) {
            auto old = *vt; auto r = ev->evaluate(t);
            vt->x = r.size() > 0 ? r[0] : 0; vt->y = r.size() > 1 ? r[1] : 0;
            return *vt != old;
        };
        return sk_make_sp<FnAnimator<decltype(fn)>>(std::move(fn));
    }
    bool parseValue(const AnimationBuilder&, const skjson::Value& jv) const override { return ::skottie::Parse(jv, fVT); }
private:
    bool parseKFValue(const AnimationBuilder&, const skjson::ObjectValue& jkf, const skjson::Value& jv, Keyframe::Value* v) override {
        SpatialVal val;
        if (!::skottie::Parse(jv, &val.v2)) return false;
        if (fPending) {
            auto& prev = fVals.back();
            if (skia_rs_skottie_core_vec2_needs_spatial_curve(prev.v2.x, prev.v2.y, val.v2.x, val.v2.y,
                                                              fTo.x, fTo.y, fTi.x, fTi.y)) {
                SkPathBuilder p;
                p.moveTo(prev.v2.x, prev.v2.y);
                p.cubicTo(prev.v2.x + fTo.x, prev.v2.y + fTo.y, val.v2.x + fTi.x, val.v2.y + fTi.y, val.v2.x, val.v2.y);
                prev.cm = SkContourMeasureIter(p.detach(), false).next();
            }
        }
        fTi = ParseDefault<SkV2>(jkf["ti"], {0, 0});
        fTo = ParseDefault<SkV2>(jkf["to"], {0, 0});
        fPending = (fTi != SkV2{0, 0} || fTo != SkV2{0, 0});
        if (fVals.empty() || val.v2 != fVals.back().v2 || fPending) fVals.push_back(std::move(val));
        v->idx = SkToU32(fVals.size() - 1);
        return true;
    }
    std::vector<SpatialVal> fVals;
    Vec2Value* fVT; float* fRT;
    SkV2 fTi{0, 0}, fTo{0, 0};
    bool fPending = false;
};

}  // namespace

template <> bool AnimatablePropertyContainer::bind<ScalarValue>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, ScalarValue* v) {
    if (const auto* sid = ParseSlotID(jp)) {
        fHasSlotID = true;
        ab.fSlotManager->trackScalarValue(SkString(sid->begin()), v, sk_ref_sp(this));
    }
    ScalarAnimatorBuilder b(v);
    return bindImpl(ab, jp, b);
}

template <> bool AnimatablePropertyContainer::bind<TextValue>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, TextValue* v) {
    TextAnimatorBuilder b(v);
    return bindImpl(ab, jp, b);
}

bool AnimatablePropertyContainer::bindAutoOrientable(const AnimationBuilder& ab, const skjson::ObjectValue* jp,
                                                     Vec2Value* v, float* ori) {
    if (!jp) return false;
    if (const auto* sid = ParseSlotID(jp)) {
        fHasSlotID = true;
        ab.fSlotManager->trackVec2Value(SkString(sid->begin()), v, sk_ref_sp(this));
    }
    if (!ParseDefault<bool>((*jp)["s"], false)) {
        Vec2AnimatorBuilder b(v, ori);
        return bindImpl(ab, jp, b);
    }
    bool bx = bind(ab, (*jp)["x"], &v->x), by = bind(ab, (*jp)["y"], &v->y);
    return bx || by;
}

template <> bool AnimatablePropertyContainer::bind<Vec2Value>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, Vec2Value* v) {
    return bindAutoOrientable(ab, jp, v, nullptr);
}

VectorAnimatorBuilder::VectorAnimatorBuilder(std::vector<float>* t, VectorLenParser pl, VectorDataParser pd)
    : AnimatorBuilder(Keyframe::Value::Type::kIndex), fParseLen(pl), fParseData(pd), fTarget(t) {}

sk_sp<KeyframeAnimator> VectorAnimatorBuilder::makeFromKeyframes(const AnimationBuilder&,
                                                                 const skjson::ArrayValue& jkfs) {
    size_t vlen = 0, total = 0;
    const skjson::ObjectValue* jkf0 = jkfs[0];
    if (!jkf0 || !fParseLen((*jkf0)["s"], &vlen) ||
        !skia_rs_skottie_core_validate_vector_storage(vlen, jkfs.size(), &total)) {
        return nullptr;
    }
    auto* tr = skia_rs_skottie_core_kf_track_new(false, vlen, jkfs.size());
    skia_private::AutoSTMalloc<64, float> tmp(vlen);
    for (size_t i = 0; i < jkfs.size(); ++i) {
        const skjson::ObjectValue* jkf = jkfs[i];
        float t = 0;
        bool ok = jkf && ::skottie::Parse<float>((*jkf)["t"], &t);
        if (ok) {
            ok = fParseData((*jkf)["s"], vlen, tmp.get());
            if (!ok && i > 0 && i == jkfs.size() - 1) {
                const skjson::ObjectValue* prev = jkfs[i - 1];
                ok = prev && fParseData((*prev)["e"], vlen, tmp.get());
            }
        }
        bool hold = false, has_h = false; SkPoint c0, c1;
        if (ok) {
            read_kf_easing(*jkf, hold, has_h, c0, c1);
            ok = skia_rs_skottie_core_kf_track_push_vec(tr, t, tmp.get(), vlen, hold, has_h, c0.fX, c0.fY, c1.fX, c1.fY);
        }
        if (!ok) { skia_rs_skottie_core_kf_track_destroy(tr); return nullptr; }
    }
    if (!skia_rs_skottie_core_kf_track_finish(tr)) { skia_rs_skottie_core_kf_track_destroy(tr); return nullptr; }
    fTarget->resize(vlen);
    std::vector<float>* dst = fTarget;
    return make_kf_anim(tr, [dst, vlen](SkiaRsKeyframeTrack* track, float t) {
        return skia_rs_skottie_core_kf_track_seek_vec(track, t, dst->data(), vlen);
    });
}

sk_sp<Animator> VectorAnimatorBuilder::makeFromExpression(ExpressionManager& em, const char* expr) {
    auto ev = em.createArrayExpressionEvaluator(expr); std::vector<float>* dst = fTarget;
    auto fn = [ev = std::move(ev), dst](float t) {
        auto r = ev->evaluate(t);
        return skia_rs_skottie_core_apply_vector_expression(r.data(), r.size(), dst->data(), dst->size());
    };
    return sk_make_sp<FnAnimator<decltype(fn)>>(std::move(fn));
}

bool VectorAnimatorBuilder::parseValue(const AnimationBuilder&, const skjson::Value& jv) const {
    size_t len = 0;
    if (!fParseLen(jv, &len)) return false;
    fTarget->resize(len);
    return fParseData(jv, len, fTarget->data());
}

template <> bool AnimatablePropertyContainer::bind<VectorValue>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, VectorValue* v) {
    if (!jp) return false;
    if (!ParseDefault<bool>((*jp)["s"], false)) {
        VectorAnimatorBuilder b(v,
            [](const skjson::Value& jv, size_t* n) {
                if (const skjson::ArrayValue* a = jv) { *n = a->size(); return true; }
                return false;
            },
            [](const skjson::Value& jv, size_t n, float* d) {
                const skjson::ArrayValue* a = jv;
                if (!a || a->size() != n) return false;
                for (size_t i = 0; i < n; ++i) if (!::skottie::Parse((*a)[i], d + i)) return false;
                return true;
            });
        return bindImpl(ab, jp, b);
    }
    *v = {0, 0, 0};
    bool bx = bind(ab, (*jp)["x"], v->data() + 0),
         by = bind(ab, (*jp)["y"], v->data() + 1),
         bz = bind(ab, (*jp)["z"], v->data() + 2);
    return bx || by || bz;
}

template <> bool AnimatablePropertyContainer::bind<ColorValue>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, ColorValue* v) {
    if (const auto* sid = ParseSlotID(jp)) {
        fHasSlotID = true;
        ab.fSlotManager->trackColorValue(SkString(sid->begin()), v, sk_ref_sp(this));
    }
    return bind(ab, jp, static_cast<VectorValue*>(v));
}

static const skjson::ObjectValue* shape_root_obj(const skjson::Value& jv) {
    if (const skjson::ArrayValue* a = jv; a && a->size() == 1) return (*a)[0];
    return jv;
}

template <> bool AnimatablePropertyContainer::bind<ShapeValue>(const AnimationBuilder& ab, const skjson::ObjectValue* jp, ShapeValue* v) {
    VectorAnimatorBuilder b(v,
        [](const skjson::Value& jv, size_t* len) {
            if (const auto* js = shape_root_obj(jv))
                if (const skjson::ArrayValue* jvs = (*js)["v"]) {
                    *len = jvs->size() * 6 + 1; return true;
                }
            return false;
        },
        [](const skjson::Value& jv, size_t dlen, float* data) {
            const auto* js = shape_root_obj(jv);
            const skjson::ArrayValue* jvs = js ? static_cast<const skjson::ArrayValue*>((*js)["v"]) : nullptr;
            if (!jvs || dlen != jvs->size() * 6 + 1) return false;
            const skjson::ArrayValue* jis = (*js)["i"], *jos = (*js)["o"];
            auto pt = [](const skjson::ArrayValue* ja, size_t i, float* x, float* y, bool opt) {
                if (!ja || i >= ja->size()) { if (!opt) return false; *x = *y = 0; return true; }
                const skjson::ArrayValue* jp = (*ja)[i];
                return jp && jp->size() == 2 && ::skottie::Parse((*jp)[0], x) && ::skottie::Parse((*jp)[1], y);
            };
            for (size_t i = 0; i < jvs->size(); ++i) {
                float* d = data + i * 6;
                if (!pt(jvs, i, d, d+1, false) || !pt(jis, i, d+2, d+3, true) || !pt(jos, i, d+4, d+5, true)) return false;
            }
            data[dlen - 1] = ParseDefault<bool>((*js)["c"], false);
            return true;
        });
    return bindImpl(ab, jp, b);
}

}  // namespace internal
}  // namespace skottie
