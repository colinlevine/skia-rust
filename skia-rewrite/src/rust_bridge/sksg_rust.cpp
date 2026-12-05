/*
 * Safe Rust bridge for all 23 source files in `modules/sksg/src/`
 * (Phase 5.13 / 5.5 `skia-rs-sksg`, modules/sksg:sksg).
 */

#include "modules/sksg/include/SkSGClipEffect.h"
#include "modules/sksg/include/SkSGColorFilter.h"
#include "modules/sksg/include/SkSGDraw.h"
#include "modules/sksg/include/SkSGEffectNode.h"
#include "modules/sksg/include/SkSGGeometryEffect.h"
#include "modules/sksg/include/SkSGGeometryNode.h"
#include "modules/sksg/include/SkSGGradient.h"
#include "modules/sksg/include/SkSGGroup.h"
#include "modules/sksg/include/SkSGImage.h"
#include "modules/sksg/include/SkSGInvalidationController.h"
#include "modules/sksg/include/SkSGMaskEffect.h"
#include "modules/sksg/include/SkSGMerge.h"
#include "modules/sksg/include/SkSGNode.h"
#include "modules/sksg/include/SkSGOpacityEffect.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGPath.h"
#include "modules/sksg/include/SkSGPlane.h"
#include "modules/sksg/include/SkSGRect.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGScene.h"
#include "modules/sksg/include/SkSGText.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "modules/sksg/src/SkSGNodePriv.h"
#include "modules/sksg/src/SkSGTransformPriv.h"
#include "src/rust_bridge/gen/skia_rs_sksg.h"

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkFont.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkShader.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTextBlob.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypeface.h"
#include "include/effects/SkCornerPathEffect.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkLumaColorFilter.h"
#include "include/effects/SkTrimPathEffect.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace {

inline SkiaRsSksgRect to_rect(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_rect(SkiaRsSksgRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline SkiaRsSksgPoint to_pt(const SkPoint& p) { return {p.fX, p.fY}; }
inline SkPoint from_pt(SkiaRsSksgPoint p) { return SkPoint::Make(p.x, p.y); }
inline std::array<float, 9> m3_arr(const SkMatrix& m) { std::array<float, 9> a; m.get9(a.data()); return a; }
inline SkMatrix arr_m3(const float a[9]) { SkMatrix m; m.set9(a); return m; }
inline std::array<float, 16> m4_arr(const SkM44& m) { std::array<float, 16> a; m.getColMajor(a.data()); return a; }

}  // namespace

namespace sksg {

// InvalidationController
InvalidationController::InvalidationController() : fBounds(SkRect::MakeEmpty()) {}

void InvalidationController::inval(const SkRect& r, const SkMatrix& ctm) {
    auto c = m3_arr(ctm);
    SkiaRsSksgRect b = to_rect(fBounds), mapped{};
    if (skia_rs_sksg_inval_rect_update(to_rect(r), c.data(), &b, &mapped)) {
        fRects.push_back(from_rect(mapped));
        fBounds = from_rect(b);
    }
}

void InvalidationController::reset() {
    fRects.clear();
    fBounds.setEmpty();
}

// Node
class Node::ScopedFlag {
public:
    ScopedFlag(Node* n, uint32_t f) : fNode(n), fFlag(f), fWasSet(n->fFlags & f) { n->fFlags |= f; }
    ~ScopedFlag() { if (!fWasSet) fNode->fFlags &= ~fFlag; }
    bool wasSet() const { return fWasSet; }
private:
    Node*    fNode;
    uint32_t fFlag;
    bool     fWasSet;
};

Node::Node(uint32_t invalTraits)
    : fInvalObserver(nullptr)
    , fBounds(from_rect(skia_rs_sksg_node_initial_bounds()))
    , fInvalTraits(invalTraits)
    , fFlags(skia_rs_sksg_node_initial_flags())
    , fNodeFlags(0) {}

Node::~Node() {
    if (fFlags & kObserverArray_Flag) {
        SkASSERT(fInvalObserverArray->empty());
        delete fInvalObserverArray;
    } else {
        SkASSERT(!fInvalObserver);
    }
}

void Node::observeInval(const sk_sp<Node>& node) {
    SkASSERT(node);
    if (!(node->fFlags & kObserverArray_Flag)) {
        if (!node->fInvalObserver) { node->fInvalObserver = this; return; }
        auto* obs = new std::vector<Node*>();
        obs->reserve(2);
        obs->push_back(node->fInvalObserver);
        node->fInvalObserverArray = obs;
        node->fFlags |= kObserverArray_Flag;
    }
    SkASSERT(std::find(node->fInvalObserverArray->begin(),
                       node->fInvalObserverArray->end(), this) == node->fInvalObserverArray->end());
    node->fInvalObserverArray->push_back(this);
}

void Node::unobserveInval(const sk_sp<Node>& node) {
    SkASSERT(node);
    if (!(node->fFlags & kObserverArray_Flag)) {
        SkASSERT(node->fInvalObserver == this);
        node->fInvalObserver = nullptr;
        return;
    }
    auto* a = node->fInvalObserverArray;
    a->erase(std::remove(a->begin(), a->end(), this), a->end());
}

template <typename Func>
void Node::forEachInvalObserver(Func&& func) const {
    if (fFlags & kObserverArray_Flag) {
        for (Node* parent : *fInvalObserverArray) { func(parent); }
    } else if (fInvalObserver) {
        func(fInvalObserver);
    }
}

void Node::invalidate(bool damageBubbling) {
    const auto step = skia_rs_sksg_node_step_invalidate(fFlags, fInvalTraits, damageBubbling);
    if (!step.propagate) return;
    ScopedFlag guard(this, kInTraversal_Flag);
    if (guard.wasSet()) return;
    fFlags = step.new_flags | kInTraversal_Flag;
    forEachInvalObserver([&](Node* o) { o->invalidate(step.next_damage_bubbling); });
}

const SkRect& Node::revalidate(InvalidationController* ic, const SkMatrix& ctm) {
    const auto begin = skia_rs_sksg_node_begin_revalidate(fFlags, fInvalTraits, ic != nullptr);
    if (!begin.should_revalidate) return fBounds;
    ScopedFlag guard(this, kInTraversal_Flag);
    if (guard.wasSet()) return fBounds;

    const SkRect prev = fBounds;
    fBounds = this->onRevalidate((begin.generate_damage && begin.suppress_child_ic) ? nullptr : ic, ctm);

    const auto fin = skia_rs_sksg_node_finish_revalidate(
            fFlags, begin.generate_damage, to_rect(prev), to_rect(fBounds));
    if (ic) {
        if (fin.emit_prev_bounds) ic->inval(prev, ctm);
        if (fin.emit_new_bounds)  ic->inval(fBounds, ctm);
    }
    fFlags = fin.new_flags;
    return fBounds;
}

// RenderNode & RenderContext
RenderNode::RenderNode(uint32_t inval_traits) : INHERITED(inval_traits) {}
bool RenderNode::isVisible() const { return skia_rs_sksg_render_is_visible(static_cast<uint8_t>(fNodeFlags)); }

void RenderNode::setVisible(bool v) {
    uint8_t next = 0;
    if (skia_rs_sksg_render_set_visible(static_cast<uint8_t>(fNodeFlags), v, &next)) {
        this->invalidate();
        fNodeFlags = next;
    }
}

void RenderNode::render(SkCanvas* canvas, const RenderContext* ctx) const {
    SkASSERT(!this->hasInval());
    if (skia_rs_sksg_render_should_render(static_cast<uint8_t>(fNodeFlags), to_rect(this->bounds()))) {
        this->onRender(canvas, ctx);
    }
}

const RenderNode* RenderNode::nodeAt(const SkPoint& p) const {
    return skia_rs_sksg_render_should_hit_test(to_rect(this->bounds()), to_pt(p))
        ? this->onNodeAt(p) : nullptr;
}

bool RenderNode::RenderContext::requiresIsolation() const {
    return skia_rs_sksg_ctx_requires_isolation(fOpacity, !!fColorFilter, !!fMaskShader, !!fBlender);
}

void RenderNode::RenderContext::modulatePaint(const SkMatrix& ctm, SkPaint* paint,
                                              bool is_layer_paint) const {
    auto sctm = m3_arr(fShaderCTM), mctm = m3_arr(fMaskCTM), cctm = m3_arr(ctm);
    const auto plan = skia_rs_sksg_ctx_plan_paint_modulation(
            paint->getAlpha(), fOpacity, !!fShader, sctm.data(),
            !!fMaskShader, mctm.data(), cctm.data(), is_layer_paint);
    paint->setAlpha(plan.new_alpha);
    paint->setColorFilter(SkColorFilters::Compose(fColorFilter, paint->refColorFilter()));
    if (plan.apply_shader) {
        paint->setShader(fShader->makeWithLocalMatrix(arr_m3(plan.shader_local_matrix)));
    }
    if (fBlender) paint->setBlender(fBlender);
    if (plan.apply_mask_shader_blend) {
        paint->setShader(SkShaders::Blend(
                SkBlendMode::kSrcIn,
                fMaskShader->makeWithLocalMatrix(arr_m3(plan.mask_local_matrix)),
                paint->refShader()));
    }
}

RenderNode::ScopedRenderContext::ScopedRenderContext(SkCanvas* canvas, const RenderContext* ctx)
    : fCanvas(canvas), fCtx(ctx ? *ctx : RenderContext()), fRestoreCount(canvas->getSaveCount()) {}

RenderNode::ScopedRenderContext::~ScopedRenderContext() {
    if (fRestoreCount >= 0) {
        if (fMaskShader) {
            SkPaint p;
            p.setBlendMode(SkBlendMode::kDstIn);
            p.setShader(std::move(fMaskShader));
            fCanvas->drawPaint(p);
        }
        fCanvas->restoreToCount(fRestoreCount);
    }
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::modulateOpacity(float opacity) {
    fCtx.fOpacity = skia_rs_sksg_ctx_modulate_opacity(fCtx.fOpacity, opacity);
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::modulateColorFilter(sk_sp<SkColorFilter> cf) {
    fCtx.fColorFilter = SkColorFilters::Compose(std::move(fCtx.fColorFilter), std::move(cf));
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::modulateShader(sk_sp<SkShader> sh, const SkMatrix& ctm) {
    if (!fCtx.fShader) { fCtx.fShader = std::move(sh); fCtx.fShaderCTM = ctm; }
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::modulateMaskShader(sk_sp<SkShader> ms, const SkMatrix& ctm) {
    if (fCtx.fMaskShader) {
        if (ms) {
            auto mctm = m3_arr(fCtx.fMaskCTM), cctm = m3_arr(ctm);
            float rel[9];
            if (skia_rs_sksg_ctx_mask_relative_matrix(mctm.data(), cctm.data(), rel)) {
                fCtx.fMaskShader = SkShaders::Blend(
                        SkBlendMode::kSrcIn, std::move(fCtx.fMaskShader),
                        ms->makeWithLocalMatrix(arr_m3(rel)));
            }
        }
    } else {
        fCtx.fMaskShader = std::move(ms);
        fCtx.fMaskCTM = ctm;
    }
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::modulateBlender(sk_sp<SkBlender> b) {
    fCtx.fBlender = std::move(b);
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::setIsolation(
        const SkRect& bounds, const SkMatrix& ctm, bool isolation) {
    auto mctm = m3_arr(fCtx.fMaskCTM), cctm = m3_arr(ctm);
    const auto plan = skia_rs_sksg_ctx_plan_set_isolation(
            isolation, fCtx.fOpacity, !!fCtx.fColorFilter, !!fCtx.fMaskShader, !!fCtx.fBlender,
            mctm.data(), cctm.data());
    if (plan.do_save_layer) {
        SkPaint lp;
        fCtx.modulatePaint(ctm, &lp, /*is_layer_paint=*/true);
        fCanvas->saveLayer(bounds, &lp);
        if (plan.capture_mask_shader) {
            fMaskShader = fCtx.fMaskShader->makeWithLocalMatrix(arr_m3(plan.mask_local_matrix));
        }
        fCtx.fColorFilter = nullptr;
        fCtx.fMaskShader  = nullptr;
        fCtx.fBlender     = nullptr;
        fCtx.fOpacity     = 1;
    }
    return std::move(*this);
}

RenderNode::ScopedRenderContext&& RenderNode::ScopedRenderContext::setFilterIsolation(
        const SkRect& bounds, const SkMatrix& ctm, sk_sp<SkImageFilter> filter) {
    if (filter) {
        SkPaint lp;
        fCtx.modulatePaint(ctm, &lp);
        if (lp.getShader()) {
            filter = SkImageFilters::Blend(SkBlendMode::kSrcIn, std::move(filter),
                                           SkImageFilters::Shader(lp.refShader()));
        }
        lp.setImageFilter(std::move(filter));
        fCanvas->saveLayer(bounds, &lp);
        fCtx = RenderContext();
    }
    return std::move(*this);
}

CustomRenderNode::CustomRenderNode(std::vector<sk_sp<RenderNode>>&& children)
    : INHERITED(kOverrideDamage_Trait), fChildren(std::move(children)) {
    for (const auto& c : fChildren) this->observeInval(c);
}
CustomRenderNode::~CustomRenderNode() { for (const auto& c : fChildren) this->unobserveInval(c); }
bool CustomRenderNode::hasChildrenInval() const {
    return std::any_of(fChildren.begin(), fChildren.end(),
                       [](const auto& c) { return NodePriv::HasInval(c); });
}

// EffectNode & Scene
EffectNode::EffectNode(sk_sp<RenderNode> child, uint32_t traits)
    : INHERITED(traits), fChild(std::move(child)) { this->observeInval(fChild); }
EffectNode::~EffectNode() { this->unobserveInval(fChild); }
void EffectNode::onRender(SkCanvas* c, const RenderContext* ctx) const { fChild->render(c, ctx); }
const RenderNode* EffectNode::onNodeAt(const SkPoint& p) const { return fChild->nodeAt(p); }
SkRect EffectNode::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    return fChild->revalidate(ic, ctm);
}

std::unique_ptr<Scene> Scene::Make(sk_sp<RenderNode> root) {
    return root ? std::unique_ptr<Scene>(new Scene(std::move(root))) : nullptr;
}
Scene::Scene(sk_sp<RenderNode> root) : fRoot(std::move(root)) {}
Scene::~Scene() = default;
void Scene::render(SkCanvas* c) const { fRoot->render(c); }
void Scene::revalidate(InvalidationController* ic) { fRoot->revalidate(ic, SkMatrix::I()); }
const RenderNode* Scene::nodeAt(const SkPoint& p) const { return fRoot->nodeAt(p); }

// Group
Group::Group() = default;
Group::Group(std::vector<sk_sp<RenderNode>> children) : fChildren(std::move(children)) {
    for (const auto& c : fChildren) this->observeInval(c);
}
Group::~Group() { for (const auto& c : fChildren) this->unobserveInval(c); }
void Group::clear() {
    for (const auto& c : fChildren) this->unobserveInval(c);
    fChildren.clear();
}
void Group::addChild(sk_sp<RenderNode> node) {
    if (std::find(fChildren.begin(), fChildren.end(), node) != fChildren.end()) return;
    this->observeInval(node);
    fChildren.push_back(std::move(node));
    this->invalidate();
}
void Group::removeChild(const sk_sp<RenderNode>& node) {
    fChildren.erase(std::remove(fChildren.begin(), fChildren.end(), node), fChildren.end());
    this->unobserveInval(node);
    this->invalidate();
}
void Group::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx)
            .setIsolation(this->bounds(), canvas->getTotalMatrix(), fRequiresIsolation);
    for (const auto& c : fChildren) c->render(canvas, local_ctx);
}
const RenderNode* Group::onNodeAt(const SkPoint& p) const {
    for (auto it = fChildren.crbegin(); it != fChildren.crend(); ++it) {
        if (const auto* n = (*it)->nodeAt(p)) return n;
    }
    return nullptr;
}
SkRect Group::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    auto st = skia_rs_sksg_group_state_init();
    for (const auto& c : fChildren) {
        skia_rs_sksg_group_state_add_child(&st, to_rect(c->revalidate(ic, ctm)));
    }
    fRequiresIsolation = st.requires_isolation;
    return from_rect(st.bounds);
}

// Draw
Draw::Draw(sk_sp<GeometryNode> geo, sk_sp<PaintNode> paint)
    : fGeometry(std::move(geo)), fPaint(std::move(paint)) {
    this->observeInval(fGeometry);
    this->observeInval(fPaint);
}
Draw::~Draw() { this->unobserveInval(fGeometry); this->unobserveInval(fPaint); }

void Draw::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    auto paint = fPaint->makePaint();
    if (ctx) ctx->modulatePaint(canvas->getTotalMatrix(), &paint);
    if (!skia_rs_sksg_draw_should_skip(paint.nothingToDraw(),
                                       paint.getStyle() == SkPaint::kStroke_Style,
                                       paint.getStrokeWidth())) {
        fGeometry->draw(canvas, paint);
    }
}
const RenderNode* Draw::onNodeAt(const SkPoint& p) const {
    const auto paint = fPaint->makePaint();
    if (!paint.getAlpha()) return nullptr;
    if (paint.getStyle() == SkPaint::kFill_Style && fGeometry->contains(p)) return this;
    SkPathBuilder sp;
    return skpathutils::FillPathWithPaint(fGeometry->asPath(), paint, &sp) &&
           sp.detach().contains(p.x(), p.y()) ? this : nullptr;
}
SkRect Draw::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    auto bounds = fGeometry->revalidate(ic, ctm);
    fPaint->revalidate(ic, ctm);
    return fPaint->makePaint().computeFastBounds(bounds, &bounds);
}

// ClipEffect, MaskEffect, OpacityEffect
ClipEffect::ClipEffect(sk_sp<RenderNode> child, sk_sp<GeometryNode> clip, bool aa, bool force)
    : INHERITED(std::move(child)), fClipNode(std::move(clip)), fAntiAlias(aa), fForceClip(force) {
    this->observeInval(fClipNode);
}
ClipEffect::~ClipEffect() { this->unobserveInval(fClipNode); }
void ClipEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(c, !fNoop);
    if (!fNoop) fClipNode->clip(c, fAntiAlias);
    this->INHERITED::onRender(c, ctx);
}
const RenderNode* ClipEffect::onNodeAt(const SkPoint& p) const {
    return fClipNode->contains(p) ? this->INHERITED::onNodeAt(p) : nullptr;
}
SkRect ClipEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    const auto cb = fClipNode->revalidate(ic, ctm);
    const auto chb = this->INHERITED::onRevalidate(ic, ctm);
    const auto res = skia_rs_sksg_clip_revalidate(
            to_rect(cb), to_rect(chb), fForceClip,
            !fForceClip && fClipNode->asPath().conservativelyContainsRect(chb));
    fNoop = res.noop;
    return from_rect(res.bounds);
}

MaskEffect::MaskEffect(sk_sp<RenderNode> child, sk_sp<RenderNode> mask, Mode mode)
    : INHERITED(std::move(child)), fMaskNode(std::move(mask)), fMaskMode(mode) {
    this->observeInval(fMaskNode);
}
MaskEffect::~MaskEffect() { this->unobserveInval(fMaskNode); }
void MaskEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(canvas, false);
    const uint8_t flags = skia_rs_sksg_mask_mode_flags(static_cast<uint32_t>(fMaskMode));
    SkPaint mask_lp;
    if (ctx) ctx->modulatePaint(canvas->getTotalMatrix(), &mask_lp);
    RenderContext mctx;
    if (flags & 1) mctx.fColorFilter = SkLumaColorFilter::Make();
    canvas->saveLayer(this->bounds(), &mask_lp);
    fMaskNode->render(canvas, &mctx);
    SkPaint content_lp;
    content_lp.setBlendMode((flags & 2) ? SkBlendMode::kSrcOut : SkBlendMode::kSrcIn);
    canvas->saveLayer(this->bounds(), &content_lp);
    this->INHERITED::onRender(canvas, nullptr);
}
const RenderNode* MaskEffect::onNodeAt(const SkPoint& p) const {
    return skia_rs_sksg_mask_hit_test_passes(static_cast<uint32_t>(fMaskMode),
                                             SkToBool(fMaskNode->nodeAt(p)))
        ? this->INHERITED::onNodeAt(p) : nullptr;
}
SkRect MaskEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    return from_rect(skia_rs_sksg_mask_revalidate_bounds(
            static_cast<uint32_t>(fMaskMode),
            to_rect(fMaskNode->revalidate(ic, ctm)),
            to_rect(this->INHERITED::onRevalidate(ic, ctm))));
}

OpacityEffect::OpacityEffect(sk_sp<RenderNode> child, float opacity)
    : INHERITED(std::move(child)), fOpacity(opacity) {}
void OpacityEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    switch (skia_rs_sksg_opacity_action(fOpacity)) {
        case 0: return;
        case 1: this->INHERITED::onRender(c, ctx); return;
        default: {
            const auto lctx = ScopedRenderContext(c, ctx).modulateOpacity(fOpacity);
            this->INHERITED::onRender(c, lctx);
        }
    }
}
const RenderNode* OpacityEffect::onNodeAt(const SkPoint& p) const {
    return skia_rs_sksg_opacity_is_active(fOpacity) ? this->INHERITED::onNodeAt(p) : nullptr;
}
SkRect OpacityEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    return skia_rs_sksg_opacity_is_active(fOpacity)
        ? this->INHERITED::onRevalidate(ic, ctm) : SkRect::MakeEmpty();
}

// ColorFilter nodes
ColorFilter::ColorFilter(sk_sp<RenderNode> child) : INHERITED(std::move(child)) {}
void ColorFilter::onRender(SkCanvas* c, const RenderContext* ctx) const {
    const auto lctx = ScopedRenderContext(c, ctx).modulateColorFilter(fColorFilter);
    this->INHERITED::onRender(c, lctx);
}
const RenderNode* ColorFilter::onNodeAt(const SkPoint& p) const { return this->INHERITED::onNodeAt(p); }
SkRect ColorFilter::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    fColorFilter = this->onRevalidateFilter();
    return this->INHERITED::onRevalidate(ic, ctm);
}

sk_sp<ExternalColorFilter> ExternalColorFilter::Make(sk_sp<RenderNode> child) {
    return child ? sk_sp<ExternalColorFilter>(new ExternalColorFilter(std::move(child))) : nullptr;
}
ExternalColorFilter::ExternalColorFilter(sk_sp<RenderNode> child) : INHERITED(std::move(child)) {}
ExternalColorFilter::~ExternalColorFilter() = default;
void ExternalColorFilter::onRender(SkCanvas* c, const RenderContext* ctx) const {
    auto lctx = ScopedRenderContext(c, ctx).modulateColorFilter(fColorFilter);
    if (fCoverage == Coverage::kBoundingBox) {
        c->save();
        c->clipRect(this->bounds(), /*doAntiAlias=*/true);
        lctx.setIsolation(this->bounds(), c->getTotalMatrix(), true);
    }
    this->INHERITED::onRender(c, lctx);
}

sk_sp<ModeColorFilter> ModeColorFilter::Make(sk_sp<RenderNode> ch, sk_sp<Color> col, SkBlendMode m) {
    return (ch && col) ? sk_sp<ModeColorFilter>(new ModeColorFilter(std::move(ch), std::move(col), m)) : nullptr;
}
ModeColorFilter::ModeColorFilter(sk_sp<RenderNode> ch, sk_sp<Color> col, SkBlendMode m)
    : INHERITED(std::move(ch)), fColor(std::move(col)), fMode(m) { this->observeInval(fColor); }
ModeColorFilter::~ModeColorFilter() { this->unobserveInval(fColor); }
sk_sp<SkColorFilter> ModeColorFilter::onRevalidateFilter() {
    fColor->revalidate(nullptr, SkMatrix::I());
    return SkColorFilters::Blend(fColor->getColor(), fMode);
}

sk_sp<GradientColorFilter> GradientColorFilter::Make(sk_sp<RenderNode> ch, sk_sp<Color> c0, sk_sp<Color> c1) {
    return Make(std::move(ch), {std::move(c0), std::move(c1)});
}
sk_sp<GradientColorFilter> GradientColorFilter::Make(sk_sp<RenderNode> ch, std::vector<sk_sp<Color>> cols) {
    return (ch && cols.size() > 1)
        ? sk_sp<GradientColorFilter>(new GradientColorFilter(std::move(ch), std::move(cols))) : nullptr;
}
GradientColorFilter::GradientColorFilter(sk_sp<RenderNode> ch, std::vector<sk_sp<Color>> cols)
    : INHERITED(std::move(ch)), fColors(std::move(cols)) {
    for (const auto& c : fColors) this->observeInval(c);
}
GradientColorFilter::~GradientColorFilter() { for (const auto& c : fColors) this->unobserveInval(c); }
sk_sp<SkColorFilter> GradientColorFilter::onRevalidateFilter() {
    skia_private::STArray<8, uint32_t, true> raw;
    raw.reserve_exact(fColors.size());
    for (const auto& c : fColors) {
        c->revalidate(nullptr, SkMatrix::I());
        raw.push_back(c->getColor());
    }
    float mat[20];
    uint8_t rT[256], gT[256], bT[256];
    const uint32_t kind = skia_rs_sksg_gradient_cf_eval(
            raw.data(), raw.size(), fWeight, mat, rT, gT, bT);
    if (kind == 0) return nullptr;
    sk_sp<SkColorFilter> cf = (kind == 1)
        ? SkColorFilters::Matrix(mat)
        : SkColorFilters::TableARGB(nullptr, rT, gT, bT)->makeComposed(SkColorFilters::Matrix(mat));
    return SkColorFilters::Lerp(fWeight, nullptr, std::move(cf));
}

// RenderEffect nodes
sk_sp<MaskShaderEffect> MaskShaderEffect::Make(sk_sp<RenderNode> ch, sk_sp<SkShader> sh) {
    return ch ? sk_sp<MaskShaderEffect>(new MaskShaderEffect(std::move(ch), std::move(sh))) : nullptr;
}
MaskShaderEffect::MaskShaderEffect(sk_sp<RenderNode> ch, sk_sp<SkShader> sh)
    : INHERITED(std::move(ch)), fShader(std::move(sh)) {}
void MaskShaderEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    const auto lctx = ScopedRenderContext(c, ctx).modulateMaskShader(fShader, c->getTotalMatrix());
    this->INHERITED::onRender(c, lctx);
}

sk_sp<ShaderEffect> ShaderEffect::Make(sk_sp<RenderNode> ch, sk_sp<Shader> sh) {
    return ch ? sk_sp<ShaderEffect>(new ShaderEffect(std::move(ch), std::move(sh))) : nullptr;
}
ShaderEffect::ShaderEffect(sk_sp<RenderNode> ch, sk_sp<Shader> sh)
    : INHERITED(std::move(ch)), fShader(std::move(sh)) { if (fShader) this->observeInval(fShader); }
ShaderEffect::~ShaderEffect() { if (fShader) this->unobserveInval(fShader); }
void ShaderEffect::setShader(sk_sp<Shader> sh) {
    if (fShader) this->unobserveInval(fShader);
    fShader = std::move(sh);
    if (fShader) this->observeInval(fShader);
}
SkRect ShaderEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    if (fShader) fShader->revalidate(ic, ctm);
    return this->INHERITED::onRevalidate(ic, ctm);
}
void ShaderEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    const auto lctx = ScopedRenderContext(c, ctx)
            .modulateShader(fShader ? fShader->getShader() : nullptr, c->getTotalMatrix());
    this->INHERITED::onRender(c, lctx);
}

Shader::Shader() : INHERITED(kBubbleDamage_Trait) {}
Shader::~Shader() = default;
SkRect Shader::onRevalidate(InvalidationController*, const SkMatrix&) {
    fShader = this->onRevalidateShader();
    return SkRect::MakeEmpty();
}

sk_sp<RenderNode> ImageFilterEffect::Make(sk_sp<RenderNode> ch, sk_sp<ImageFilter> f) {
    return f ? sk_sp<RenderNode>(new ImageFilterEffect(std::move(ch), std::move(f))) : ch;
}
ImageFilterEffect::ImageFilterEffect(sk_sp<RenderNode> ch, sk_sp<ImageFilter> f)
    : INHERITED(std::move(ch), kOverrideDamage_Trait), fImageFilter(std::move(f)) {
    this->observeInval(fImageFilter);
}
ImageFilterEffect::~ImageFilterEffect() { this->unobserveInval(fImageFilter); }
SkRect ImageFilterEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    const auto cb = this->INHERITED::onRevalidate(ic, ctm);
    fImageFilter->setCropRect(fCropping == Cropping::kContent ? std::optional(cb) : std::nullopt);
    fImageFilter->revalidate(ic, ctm);
    const auto& flt = fImageFilter->getFilter();
    return flt ? flt->computeFastBounds(cb) : cb;
}
const RenderNode* ImageFilterEffect::onNodeAt(const SkPoint&) const { return this; }
void ImageFilterEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    const auto fctx = ScopedRenderContext(c, ctx)
            .setFilterIsolation(this->getChild()->bounds(), c->getTotalMatrix(), fImageFilter->getFilter());
    this->INHERITED::onRender(c, fctx);
}

ImageFilter::ImageFilter() : INHERITED(kBubbleDamage_Trait) {}
ImageFilter::~ImageFilter() = default;
SkRect ImageFilter::onRevalidate(InvalidationController*, const SkMatrix&) {
    fFilter = this->onRevalidateFilter();
    return SkRect::MakeEmpty();
}

ExternalImageFilter::ExternalImageFilter() = default;
ExternalImageFilter::~ExternalImageFilter() = default;

sk_sp<DropShadowImageFilter> DropShadowImageFilter::Make() { return sk_sp<DropShadowImageFilter>(new DropShadowImageFilter()); }
DropShadowImageFilter::DropShadowImageFilter() : INHERITED() {}
DropShadowImageFilter::~DropShadowImageFilter() = default;
sk_sp<SkImageFilter> DropShadowImageFilter::onRevalidateFilter() {
    return fMode == Mode::kShadowOnly
        ? SkImageFilters::DropShadowOnly(fOffset.x(), fOffset.y(), fSigma.x(), fSigma.y(), fColor, nullptr, this->getCropRect())
        : SkImageFilters::DropShadow(fOffset.x(), fOffset.y(), fSigma.x(), fSigma.y(), fColor, nullptr, this->getCropRect());
}

sk_sp<BlurImageFilter> BlurImageFilter::Make() { return sk_sp<BlurImageFilter>(new BlurImageFilter()); }
BlurImageFilter::BlurImageFilter() : INHERITED() {}
BlurImageFilter::~BlurImageFilter() = default;
sk_sp<SkImageFilter> BlurImageFilter::onRevalidateFilter() {
    return SkImageFilters::Blur(fSigma.x(), fSigma.y(), fTileMode, nullptr, this->getCropRect());
}

sk_sp<BlenderEffect> BlenderEffect::Make(sk_sp<RenderNode> ch, sk_sp<SkBlender> b) {
    return ch ? sk_sp<BlenderEffect>(new BlenderEffect(std::move(ch), std::move(b))) : nullptr;
}
BlenderEffect::BlenderEffect(sk_sp<RenderNode> ch, sk_sp<SkBlender> b)
    : INHERITED(std::move(ch)), fBlender(std::move(b)) {}
BlenderEffect::~BlenderEffect() = default;
void BlenderEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    const auto lctx = ScopedRenderContext(c, ctx).modulateBlender(fBlender);
    this->INHERITED::onRender(c, lctx);
}
const RenderNode* BlenderEffect::onNodeAt(const SkPoint& p) const { return this->INHERITED::onNodeAt(p); }

sk_sp<LayerEffect> LayerEffect::Make(sk_sp<RenderNode> ch, SkBlendMode m) {
    return ch ? sk_sp<LayerEffect>(new LayerEffect(std::move(ch), m)) : nullptr;
}
LayerEffect::LayerEffect(sk_sp<RenderNode> ch, SkBlendMode m) : INHERITED(std::move(ch)), fMode(m) {}
LayerEffect::~LayerEffect() = default;
void LayerEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(c, false);
    const auto lctx = ScopedRenderContext(c, ctx).setIsolation(this->bounds(), c->getTotalMatrix(), true);
    SkPaint lp;
    if (ctx) ctx->modulatePaint(c->getTotalMatrix(), &lp);
    lp.setBlendMode(fMode);
    c->saveLayer(nullptr, &lp);
    this->INHERITED::onRender(c, nullptr);
}

// Paint & Gradient
PaintNode::PaintNode() : INHERITED(kBubbleDamage_Trait) {}
SkPaint PaintNode::makePaint() const {
    SkPaint p;
    p.setAntiAlias(fAntiAlias);
    p.setBlendMode(fBlendMode);
    p.setStyle(fStyle);
    p.setStrokeWidth(fStrokeWidth);
    p.setStrokeMiter(fStrokeMiter);
    p.setStrokeJoin(fStrokeJoin);
    p.setStrokeCap(fStrokeCap);
    this->onApplyToPaint(&p);
    p.setAlpha(skia_rs_sksg_paint_compute_alpha(p.getAlpha(), fOpacity));
    return p;
}

sk_sp<Color> Color::Make(SkColor c) { return sk_sp<Color>(new Color(c)); }
Color::Color(SkColor c) : fColor(c) {}
SkRect Color::onRevalidate(InvalidationController*, const SkMatrix&) { return SkRect::MakeEmpty(); }
void Color::onApplyToPaint(SkPaint* p) const { p->setColor(fColor); }

sk_sp<ShaderPaint> ShaderPaint::Make(sk_sp<Shader> sh) {
    return sh ? sk_sp<ShaderPaint>(new ShaderPaint(std::move(sh))) : nullptr;
}
ShaderPaint::ShaderPaint(sk_sp<Shader> sh) : fShader(std::move(sh)) { this->observeInval(fShader); }
ShaderPaint::~ShaderPaint() { this->unobserveInval(fShader); }
SkRect ShaderPaint::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    return fShader->revalidate(ic, ctm);
}
void ShaderPaint::onApplyToPaint(SkPaint* p) const { p->setShader(fShader->getShader()); }

sk_sp<SkShader> Gradient::onRevalidateShader() {
    static_assert(sizeof(ColorStop) == sizeof(SkiaRsSksgColorStop) &&
                  sizeof(SkColor4f) == 4 * sizeof(float), "ColorStop ABI layout");
    if (fColorStops.empty()) return nullptr;
    std::vector<SkColor4f> colors(fColorStops.size());
    std::vector<SkScalar> positions(fColorStops.size());
    const size_t n = skia_rs_sksg_gradient_normalize_stops(
            reinterpret_cast<const SkiaRsSksgColorStop*>(fColorStops.data()), fColorStops.size(),
            reinterpret_cast<float*>(colors.data()), positions.data());
    if (n == 0) return nullptr;
    colors.resize(n);
    positions.resize(n);
    return this->onMakeShader(colors, positions);
}

sk_sp<SkShader> LinearGradient::onMakeShader(const std::vector<SkColor4f>& c,
                                             const std::vector<SkScalar>& p) const {
    const SkPoint pts[] = {fStartPoint, fEndPoint};
    return SkShaders::LinearGradient(pts, {{c, p, this->getTileMode()}, {}});
}

sk_sp<SkShader> RadialGradient::onMakeShader(const std::vector<SkColor4f>& c,
                                             const std::vector<SkScalar>& p) const {
    SkGradient grad = {{c, p, this->getTileMode()}, {}};
    return skia_rs_sksg_radial_use_simple(to_pt(fStartCenter), to_pt(fEndCenter), fStartRadius)
        ? SkShaders::RadialGradient(fEndCenter, fEndRadius, grad)
        : SkShaders::TwoPointConicalGradient(fStartCenter, fStartRadius, fEndCenter, fEndRadius, grad);
}

// Geometry nodes
GeometryNode::GeometryNode() : INHERITED(kBubbleDamage_Trait) {}
void GeometryNode::clip(SkCanvas* c, bool aa) const { this->onClip(c, aa); }
void GeometryNode::draw(SkCanvas* c, const SkPaint& p) const { this->onDraw(c, p); }
bool GeometryNode::contains(const SkPoint& p) const {
    return skia_rs_sksg_geometry_bounds_contains(to_rect(this->bounds()), to_pt(p)) && this->onContains(p);
}
SkPath GeometryNode::asPath() const { return this->onAsPath(); }

Path::Path(const SkPath& path) : fPath(path) {}
void Path::onClip(SkCanvas* c, bool aa) const { c->clipPath(fPath, SkClipOp::kIntersect, aa); }
void Path::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawPath(fPath, p); }
bool Path::onContains(const SkPoint& p) const { return fPath.contains(p.x(), p.y()); }
SkPath Path::onAsPath() const { return fPath; }
SkRect Path::onRevalidate(InvalidationController*, const SkMatrix&) {
    const auto ft = fPath.getFillType();
    const bool finite = ft == SkPathFillType::kWinding || ft == SkPathFillType::kEvenOdd;
    return from_rect(skia_rs_sksg_path_revalidate_bounds(
            static_cast<uint32_t>(ft), to_rect(finite ? fPath.computeTightBounds() : SkRect::MakeEmpty())));
}

Plane::Plane() = default;
void Plane::onClip(SkCanvas*, bool) const {}
void Plane::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawPaint(p); }
bool Plane::onContains(const SkPoint&) const { return true; }
SkRect Plane::onRevalidate(InvalidationController*, const SkMatrix&) { return from_rect(skia_rs_sksg_plane_bounds()); }
SkPath Plane::onAsPath() const { SkPath p; p.setFillType(SkPathFillType::kInverseWinding); return p; }

Rect::Rect(const SkRect& r) : fRect(r) {}
void Rect::onClip(SkCanvas* c, bool aa) const { c->clipRect(fRect, SkClipOp::kIntersect, aa); }
void Rect::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawRect(fRect, p); }
bool Rect::onContains(const SkPoint& p) const { return fRect.contains(p.x(), p.y()); }
SkRect Rect::onRevalidate(InvalidationController*, const SkMatrix&) { return fRect; }
SkPath Rect::onAsPath() const { return SkPath::Rect(fRect, this->getDirection(), this->getInitialPointIndex()); }

RRect::RRect(const SkRRect& rr) : fRRect(rr) {}
void RRect::onClip(SkCanvas* c, bool aa) const { c->clipRRect(fRRect, SkClipOp::kIntersect, aa); }
void RRect::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawRRect(fRRect, p); }
bool RRect::onContains(const SkPoint& p) const { return fRRect.contains(p); }
SkRect RRect::onRevalidate(InvalidationController*, const SkMatrix&) { return fRRect.getBounds(); }
SkPath RRect::onAsPath() const { return SkPath::RRect(fRRect, this->getDirection(), this->getInitialPointIndex()); }

Merge::Merge(std::vector<Rec>&& recs) : fRecs(std::move(recs)) {
    for (const auto& r : fRecs) this->observeInval(r.fGeo);
}
Merge::~Merge() { for (const auto& r : fRecs) this->unobserveInval(r.fGeo); }
void Merge::onClip(SkCanvas* c, bool aa) const { c->clipPath(fMerged, SkClipOp::kIntersect, aa); }
void Merge::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawPath(fMerged, p); }
bool Merge::onContains(const SkPoint& p) const { return fMerged.contains(p.x(), p.y()); }
SkPath Merge::onAsPath() const { return fMerged; }
SkRect Merge::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkOpBuilder builder;
    SkPathBuilder merger;
    bool in_builder = false;
    for (const auto& rec : fRecs) {
        rec.fGeo->revalidate(ic, ctm);
        if (rec.fMode == Mode::kMerge) {
            if (in_builder) {
                if (auto r = builder.resolve()) merger = *r;
                in_builder = false;
            }
            if (merger.isEmpty()) merger = rec.fGeo->asPath();
            else                  merger.addPath(rec.fGeo->asPath());
            continue;
        }
        if (!in_builder) { builder.add(merger.detach(), kUnion_SkPathOp); in_builder = true; }
        builder.add(rec.fGeo->asPath(),
                    static_cast<SkPathOp>(skia_rs_sksg_merge_mode_to_path_op(static_cast<uint32_t>(rec.fMode))));
    }
    fMerged = in_builder ? builder.resolve().value_or(SkPath()) : merger.detach();
    return fMerged.computeTightBounds();
}

// GeometryEffect nodes
GeometryEffect::GeometryEffect(sk_sp<GeometryNode> child) : fChild(std::move(child)) { this->observeInval(fChild); }
GeometryEffect::~GeometryEffect() { this->unobserveInval(fChild); }
void GeometryEffect::onClip(SkCanvas* c, bool aa) const { c->clipPath(fPath, SkClipOp::kIntersect, aa); }
void GeometryEffect::onDraw(SkCanvas* c, const SkPaint& p) const { c->drawPath(fPath, p); }
bool GeometryEffect::onContains(const SkPoint& p) const { return fPath.contains(p.x(), p.y()); }
SkPath GeometryEffect::onAsPath() const { return fPath; }
SkRect GeometryEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    fChild->revalidate(ic, ctm);
    fPath = this->onRevalidateEffect(fChild, ctm);
    return fPath.computeTightBounds();
}

static SkPath apply_path_effect(const SkPath& path, sk_sp<SkPathEffect> pe) {
    if (!pe) return path;
    SkStrokeRec rec(SkStrokeRec::kHairline_InitStyle);
    SkPathBuilder b;
    return pe->filterPath(&b, path, &rec, nullptr, SkMatrix::I()) ? b.detach() : path;
}

SkPath TrimEffect::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix&) {
    return apply_path_effect(ch->asPath(), SkTrimPathEffect::Make(fStart, fStop, fMode));
}

GeometryTransform::GeometryTransform(sk_sp<GeometryNode> ch, sk_sp<Transform> tr)
    : INHERITED(std::move(ch)), fTransform(std::move(tr)) { this->observeInval(fTransform); }
GeometryTransform::~GeometryTransform() { this->unobserveInval(fTransform); }
SkPath GeometryTransform::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix&) {
    fTransform->revalidate(nullptr, SkMatrix::I());
    return ch->asPath().makeTransform(TransformPriv::As<SkMatrix>(fTransform));
}

SkPath FillTypeOverride::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix&) {
    SkPath p = ch->asPath();
    p.setFillType(fFillType);
    return p;
}

SkPath DashEffect::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix&) {
    const SkPath path = ch->asPath();
    if (fIntervals.empty()) return path;
    skia_private::STArray<32, float, true> storage;
    storage.resize((fIntervals.size() & 1) ? fIntervals.size() * 2 : fIntervals.size());
    const size_t n = skia_rs_sksg_dash_normalize_intervals(fIntervals.data(), fIntervals.size(), storage.data());
    return n > 0 ? apply_path_effect(path, SkDashPathEffect::Make({storage.data(), n}, fPhase)) : path;
}

SkPath RoundEffect::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix&) {
    return apply_path_effect(ch->asPath(), SkCornerPathEffect::Make(fRadius));
}

SkPath OffsetEffect::onRevalidateEffect(const sk_sp<GeometryNode>& ch, const SkMatrix& ctm) {
    SkPath path = ch->asPath();
    const auto plan = skia_rs_sksg_offset_plan(fOffset, ctm.getMinScale());
    if (plan.apply) {
        SkPaint p;
        p.setStyle(SkPaint::kStroke_Style);
        p.setStrokeWidth(plan.stroke_width);
        p.setStrokeMiter(fMiterLimit);
        p.setStrokeJoin(fJoin);
        if (auto res = Op(path, skpathutils::FillPathWithPaint(path, p), static_cast<SkPathOp>(plan.path_op))) {
            path = *res;
        }
    }
    return path;
}

// Image & Text
Image::Image(sk_sp<SkImage> img) : fImage(std::move(img)) {}
void Image::onRender(SkCanvas* c, const RenderContext* ctx) const {
    if (!fImage) return;
    SkPaint p;
    p.setAntiAlias(fAntiAlias);
    ScopedRenderContext lctx(c, ctx);
    if (ctx) {
        if (ctx->fMaskShader) lctx.setIsolation(this->bounds(), c->getTotalMatrix(), true);
        lctx->modulatePaint(c->getTotalMatrix(), &p);
    }
    c->drawImage(fImage, 0, 0, fSamplingOptions, &p);
}
const RenderNode* Image::onNodeAt(const SkPoint&) const { return this; }
SkRect Image::onRevalidate(InvalidationController*, const SkMatrix&) {
    const auto b = fImage ? fImage->bounds() : SkIRect::MakeEmpty();
    return from_rect(skia_rs_sksg_image_bounds(!!fImage, b.fLeft, b.fTop, b.fRight, b.fBottom));
}

sk_sp<Text> Text::Make(sk_sp<SkTypeface> tf, const SkString& t) { return sk_sp<Text>(new Text(std::move(tf), t)); }
Text::Text(sk_sp<SkTypeface> tf, const SkString& t) : fTypeface(std::move(tf)), fText(t) {}
Text::~Text() = default;
SkPoint Text::alignedPosition(SkScalar adv) const {
    return from_pt(skia_rs_sksg_text_aligned_position(to_pt(fPosition), adv, static_cast<uint32_t>(fAlign)));
}
SkRect Text::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkFont f;
    f.setTypeface(fTypeface); f.setSize(fSize); f.setScaleX(fScaleX);
    f.setSkewX(fSkewX); f.setEdging(fEdging); f.setHinting(fHinting);
    fBlob = SkTextBlob::MakeFromText(fText.c_str(), fText.size(), f, SkTextEncoding::kUTF8);
    return fBlob ? from_rect(skia_rs_sksg_text_revalidate_bounds(
            to_pt(fPosition), to_rect(fBlob->bounds()), static_cast<uint32_t>(fAlign)))
                 : SkRect::MakeEmpty();
}
void Text::onDraw(SkCanvas* c, const SkPaint& p) const {
    const auto pos = this->alignedPosition(this->bounds().width());
    c->drawTextBlob(fBlob, pos.x(), pos.y(), p);
}
bool Text::onContains(const SkPoint& p) const { return this->asPath().contains(p.x(), p.y()); }
SkPath Text::onAsPath() const { return SkPath(); }
void Text::onClip(SkCanvas* c, bool aa) const { c->clipPath(this->asPath(), aa); }

// Transform
namespace {

inline SkMatrix to_m3(const SkMatrix& m) { return m; }
inline SkMatrix to_m3(const SkM44& m) {
    auto a = m4_arr(m); float out[9];
    skia_rs_sksg_transform_op(5, a.data(), nullptr, out);
    return arr_m3(out);
}
inline SkM44 to_m4(const SkM44& m) { return m; }
inline SkM44 to_m4(const SkMatrix& m) {
    auto a = m3_arr(m); float out[16];
    skia_rs_sksg_transform_op(4, a.data(), nullptr, out);
    return SkM44::ColMajor(out);
}

template <typename T>
T eval_transform_op(uint32_t op33, uint32_t op44, const T& a, const T* b = nullptr) {
    if constexpr (std::is_same_v<T, SkM44>) {
        auto fa = m4_arr(a);
        std::array<float, 16> fb{};
        if (b) fb = m4_arr(*b);
        float out[16];
        skia_rs_sksg_transform_op(op44, fa.data(), b ? fb.data() : nullptr, out);
        return SkM44::ColMajor(out);
    } else {
        auto fa = m3_arr(a);
        std::array<float, 9> fb{};
        if (b) fb = m3_arr(*b);
        float out[9];
        skia_rs_sksg_transform_op(op33, fa.data(), b ? fb.data() : nullptr, out);
        return arr_m3(out);
    }
}

template <typename T>
class Concat final : public Transform {
public:
    Concat(sk_sp<Transform> a, sk_sp<Transform> b) : fA(std::move(a)), fB(std::move(b)) {
        this->observeInval(fA); this->observeInval(fB);
    }
    ~Concat() override { this->unobserveInval(fA); this->unobserveInval(fB); }
protected:
    SkRect onRevalidate(InvalidationController* ic, const SkMatrix& ctm) override {
        fA->revalidate(ic, ctm); fB->revalidate(ic, ctm);
        const T b = TransformPriv::As<T>(fB);
        fComposed = eval_transform_op<T>(0, 1, TransformPriv::As<T>(fA), &b);
        return SkRect::MakeEmpty();
    }
    bool is44() const override { return std::is_same_v<T, SkM44>; }
    SkMatrix asMatrix() const override { return to_m3(fComposed); }
    SkM44 asM44() const override { return to_m4(fComposed); }
private:
    const sk_sp<Transform> fA, fB;
    T fComposed;
};

template <typename T>
class Inverse final : public Transform {
public:
    explicit Inverse(sk_sp<Transform> t) : fT(std::move(t)) { this->observeInval(fT); }
    ~Inverse() override { this->unobserveInval(fT); }
protected:
    SkRect onRevalidate(InvalidationController* ic, const SkMatrix& ctm) override {
        fT->revalidate(ic, ctm);
        fInverted = eval_transform_op<T>(2, 3, TransformPriv::As<T>(fT));
        return SkRect::MakeEmpty();
    }
    bool is44() const override { return std::is_same_v<T, SkM44>; }
    SkMatrix asMatrix() const override { return to_m3(fInverted); }
    SkM44 asM44() const override { return to_m4(fInverted); }
private:
    const sk_sp<Transform> fT;
    T fInverted;
};

}  // namespace

template <> SkMatrix Matrix<SkMatrix>::asMatrix() const { return fMatrix; }
template <> SkM44 Matrix<SkMatrix>::asM44() const { return to_m4(fMatrix); }
template <> SkMatrix Matrix<SkM44>::asMatrix() const { return to_m3(fMatrix); }
template <> SkM44 Matrix<SkM44>::asM44() const { return fMatrix; }

Transform::Transform() : INHERITED(kBubbleDamage_Trait) {}

sk_sp<Transform> Transform::MakeConcat(sk_sp<Transform> a, sk_sp<Transform> b) {
    if (!a) return b;
    if (!b) return a;
    return (TransformPriv::Is44(a) || TransformPriv::Is44(b))
        ? sk_sp<Transform>(new Concat<SkM44>(std::move(a), std::move(b)))
        : sk_sp<Transform>(new Concat<SkMatrix>(std::move(a), std::move(b)));
}

sk_sp<Transform> Transform::MakeInverse(sk_sp<Transform> t) {
    if (!t) return nullptr;
    return TransformPriv::Is44(t)
        ? sk_sp<Transform>(new Inverse<SkM44>(std::move(t)))
        : sk_sp<Transform>(new Inverse<SkMatrix>(std::move(t)));
}

TransformEffect::TransformEffect(sk_sp<RenderNode> ch, sk_sp<Transform> tr)
    : INHERITED(std::move(ch)), fTransform(std::move(tr)) { this->observeInval(fTransform); }
TransformEffect::~TransformEffect() { this->unobserveInval(fTransform); }
void TransformEffect::onRender(SkCanvas* c, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(c, true);
    c->concat(TransformPriv::As<SkM44>(fTransform));
    this->INHERITED::onRender(c, ctx);
}
const RenderNode* TransformEffect::onNodeAt(const SkPoint& p) const {
    auto m = m4_arr(TransformPriv::As<SkM44>(fTransform));
    return this->INHERITED::onNodeAt(
            from_pt(skia_rs_sksg_transform_effect_map_hit_point(m.data(), to_pt(p))));
}
SkRect TransformEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    fTransform->revalidate(ic, ctm);
    auto rc = m3_arr(ctm), rm = m3_arr(TransformPriv::As<SkMatrix>(fTransform));
    float child_ctm[9];
    skia_rs_sksg_transform_op(0, rc.data(), rm.data(), child_ctm);
    const auto cb = this->INHERITED::onRevalidate(ic, arr_m3(child_ctm));
    return from_rect(skia_rs_sksg_transform_effect_map_bounds(rm.data(), to_rect(cb)));
}

}  // namespace sksg
