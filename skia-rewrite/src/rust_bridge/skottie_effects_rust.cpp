/*
 * Safe Rust bridge for all 31 effect and layer-style source files in
 * `modules/skottie/src/effects/` (Phase 5.18 / 5.5 `skia-rs-skottie-effects`).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkColorMatrix.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkLog.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTo.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/Layer.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/Transform.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/effects/Effects.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGColorFilter.h"
#include "modules/sksg/include/SkSGGradient.h"
#include "modules/sksg/include/SkSGOpacityEffect.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "src/rust_bridge/gen/skia_rs_skottie_effects.h"

#include <array>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace skottie::internal {

namespace {

SkString rust_sksl(uint32_t id) {
    size_t len = 0;
    const uint8_t* p = skia_rs_skottie_effects_sksl_source(id, &len);
    return SkString(reinterpret_cast<const char*>(p), len);
}

SkMutex& runtime_effect_cache_mutex() {
    static SkMutex& mutex = *(new SkMutex);
    return mutex;
}

template <typename MakeFn>
sk_sp<SkRuntimeEffect> get_or_compile_effect(std::atomic<SkRuntimeEffect*>& slot, MakeFn&& make) {
    if (SkRuntimeEffect* e = slot.load(std::memory_order_acquire)) {
        return sk_ref_sp(e);
    }
    SkAutoMutexExclusive lock(runtime_effect_cache_mutex());
    SkRuntimeEffect* e = slot.load(std::memory_order_relaxed);
    if (!e) {
        e = make().release();
        slot.store(e, std::memory_order_release);
    }
    return sk_ref_sp(e);
}

sk_sp<SkRuntimeEffect> cached_cf_effect(uint32_t id) {
    if (id >= 5) return nullptr;
    static std::atomic<SkRuntimeEffect*> cache[5]{};
    return get_or_compile_effect(cache[id], [id]() {
        return SkRuntimeEffect::MakeForColorFilter(rust_sksl(id), {}).effect;
    });
}

sk_sp<SkRuntimeEffect> cached_shader_effect(uint32_t id) {
    if (id >= 7) return nullptr;
    static std::atomic<SkRuntimeEffect*> cache[7]{};
    return get_or_compile_effect(cache[id], [id]() {
        return SkRuntimeEffect::MakeForShader(rust_sksl(id), {}).effect;
    });
}

SkColorMatrix to_cm(const float m[20]) {
    SkColorMatrix cm;
    cm.setRowMajor(m);
    return cm;
}

sk_sp<SkShader> record_child_shader(const sk_sp<sksg::RenderNode>& child, const SkSize& sz,
                                    SkTileMode tm = SkTileMode::kRepeat,
                                    const SkMatrix* lm = nullptr,
                                    const SkRect* tile = nullptr,
                                    sksg::InvalidationController* ic = nullptr,
                                    const SkMatrix& ctm = SkMatrix::I(),
                                    bool use_bounds_rect = false) {
    const auto b = child->revalidate(ic, ctm);
    SkPictureRecorder rec;
    child->render(rec.beginRecording(use_bounds_rect ? b : SkRect::MakeSize(sz)));
    return rec.finishRecordingAsPicture()->makeShader(tm, tm, SkFilterMode::kLinear, lm, tile);
}

template <typename NodeT, typename StateT, typename SyncFn>
class FnAdapter final : public AnimatablePropertyContainer {
public:
    FnAdapter(sk_sp<NodeT> n, StateT st, SyncFn fn)
        : fNode(std::move(n)), fState(std::move(st)), fSync(std::move(fn)) {}
    const sk_sp<NodeT>& node() const { return fNode; }
    StateT& state() { return fState; }
    void attachSub(sk_sp<AnimatablePropertyContainer> sub) {
        this->attachDiscardableAdapter(std::move(sub));
    }
private:
    void onSync() override { fSync(fNode, fState); }
    sk_sp<NodeT> fNode;
    StateT       fState;
    SyncFn       fSync;
};

template <typename NodeT, typename StateT, typename BindFn, typename SyncFn>
sk_sp<NodeT> make_adapter(const AnimationBuilder& ab, sk_sp<NodeT> node,
                          StateT init, BindFn&& binder, SyncFn&& sync) {
    auto a = sk_make_sp<FnAdapter<NodeT, StateT, std::decay_t<SyncFn>>>(
            std::move(node), std::move(init), std::forward<SyncFn>(sync));
    binder(*a, a->state());
    auto out = a->node();
    ab.attachDiscardableAdapter(std::move(a));
    return out;
}

struct PropBinder {
    const skjson::ArrayValue& jp;
    const AnimationBuilder&   ab;
    AnimatablePropertyContainer* c;
    template <typename T>
    const PropBinder& bind(size_t idx, T& val) const {
        c->bind(ab, EffectBuilder::GetPropValue(jp, idx), val);
        return *this;
    }
};

// ============================================================================
// CustomRenderNode subclasses for shader/geometry effects
// ============================================================================

class BulgeNode final : public sksg::CustomRenderNode {
public:
    BulgeNode(sk_sp<RenderNode> ch, const SkSize& sz) : INHERITED({std::move(ch)}), fChildSize(sz) {}
    void update(SkPoint c, SkVector r, float h) {
        fCenter = c; fRadius = r; fHeight = h; this->invalidate();
    }
private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        FfiBulgeUniforms u;
        skia_rs_skottie_effects_bulge(fCenter.fX, fCenter.fY, fRadius.fX, fRadius.fY, fHeight, &u);
        if (u.active) {
            if (!fContentShader || this->hasChildrenInval()) {
                fContentShader = record_child_shader(this->children()[0], fChildSize);
            }
            SkRuntimeShaderBuilder b(cached_shader_effect(5));
            b.uniform("u_center") = SkPoint{u.center[0], u.center[1]};
            b.uniform("u_radius") = SkVector{u.radius[0], u.radius[1]};
            b.uniform("u_radius_inv") = SkVector{u.radius_inv[0], u.radius_inv[1]};
            b.uniform("u_h") = u.h;
            b.uniform("u_rcpR") = u.rcp_r;
            b.uniform("u_rcpAsinInvR") = u.rcp_asin_inv_r;
            b.uniform("u_selector") = u.selector;
            b.child("u_layer") = fContentShader;
            fEffectShader = b.makeShader();
        } else {
            fEffectShader.reset();
        }
        return this->children()[0]->revalidate(ic, ctm);
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        if (fHeight == 0) { this->children()[0]->render(c, ctx); return; }
        const auto& b = this->bounds();
        const auto lctx = ScopedRenderContext(c, ctx).setIsolation(b, c->getTotalMatrix(), true);
        c->saveLayer(&b, nullptr);
        SkPaint p; p.setShader(fEffectShader); p.setBlendMode(SkBlendMode::kSrcOver);
        c->drawPaint(p);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    sk_sp<SkShader> fEffectShader, fContentShader;
    SkSize   fChildSize;
    SkPoint  fCenter = {0, 0};
    SkVector fRadius = {0, 0};
    float    fHeight = 0;
    using INHERITED = sksg::CustomRenderNode;
};

class DisplacementNode final : public sksg::CustomRenderNode {
public:
    DisplacementNode(sk_sp<RenderNode> ch, const SkSize& csz, sk_sp<RenderNode> dp, const SkSize& dsz)
        : INHERITED({std::move(ch)}), fDispl(std::move(dp)), fDisplSize(dsz), fChildSize(csz) {
        this->observeInval(fDispl);
    }
    ~DisplacementNode() override { this->unobserveInval(fDispl); }
    void update(SkV2 sc, SkTileMode tm, uint32_t pos, uint32_t xs, uint32_t ys, bool exp) {
        fScale = sc; fTileMode = tm; fPos = pos; fXSel = xs; fYSel = ys; fExpand = exp;
        this->invalidate();
    }
private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        FfiDisplacementUniforms u;
        skia_rs_skottie_effects_displacement(fXSel, fYSel, fScale.x, fScale.y, fPos,
                fChildSize.fWidth, fChildSize.fHeight, fDisplSize.fWidth, fDisplSize.fHeight, &u);
        fEffectShader.reset();
        if (u.active && fDispl) {
            const auto ctile = SkRect::MakeSize(fChildSize), dtile = SkRect::MakeSize(fDisplSize);
            SkMatrix dm; dm.set9(u.displ_matrix);
            auto cs = record_child_shader(this->children()[0], fChildSize, fTileMode, nullptr, &ctile, ic, ctm, true);
            auto ds = record_child_shader(fDispl, fDisplSize,
                    u.displ_tile_repeat ? SkTileMode::kRepeat : SkTileMode::kClamp, &dm, &dtile, ic, ctm, true);
            SkRuntimeShaderBuilder b(cached_shader_effect(6));
            b.child("child") = std::move(cs);
            b.child("displ") = std::move(ds);
            b.uniform("selector_matrix") = u.selector_matrix;
            b.uniform("selector_offset") = u.selector_offset;
            fEffectShader = b.makeShader();
        }
        auto bounds = this->children()[0]->revalidate(ic, ctm);
        if (fExpand) bounds.outset(std::abs(fScale.x), std::abs(fScale.y));
        return bounds;
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        if (!fEffectShader) { this->children()[0]->render(c, ctx); return; }
        auto lctx = ScopedRenderContext(c, ctx).setIsolation(this->bounds(), c->getTotalMatrix(), true);
        SkPaint p; p.setShader(fEffectShader);
        c->drawRect(this->bounds(), p);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    sk_sp<RenderNode> fDispl;
    SkSize fDisplSize, fChildSize;
    sk_sp<SkShader> fEffectShader;
    SkV2 fScale = {0, 0};
    SkTileMode fTileMode = SkTileMode::kDecal;
    uint32_t fPos = 0, fXSel = 0, fYSel = 0;
    bool fExpand = false;
    using INHERITED = sksg::CustomRenderNode;
};

class FractalNoiseNode final : public sksg::CustomRenderNode {
public:
    explicit FractalNoiseNode(sk_sp<RenderNode> ch) : INHERITED({std::move(ch)}) {}
    void update(const FfiFractalNoiseOutput& o) { fOut = o; this->invalidate(); }
private:
    static sk_sp<SkRuntimeEffect> noise_eff(float oct, uint32_t flt, uint32_t frc) {
        static std::atomic<SkRuntimeEffect*> cache[6][3][4]{};
        const size_t bin = skia_rs_skottie_effects_fractal_noise_bin(oct, nullptr);
        if (bin >= 6 || flt >= 3 || frc >= 4) return nullptr;
        return get_or_compile_effect(cache[bin][flt][frc], [bin, flt, frc]() {
            const size_t n = skia_rs_skottie_effects_build_fractal_noise_sksl(bin, flt, frc, nullptr, 0);
            std::string src(n, '\0');
            skia_rs_skottie_effects_build_fractal_noise_sksl(
                    bin, flt, frc, reinterpret_cast<uint8_t*>(src.data()), n);
            return SkRuntimeEffect::MakeForShader(SkString(src.data(), src.size()), {}).effect;
        });
    }
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto bounds = this->children()[0]->revalidate(ic, ctm);
        SkRuntimeShaderBuilder b(noise_eff(fOut.octaves, fOut.filter, fOut.fractal));
        b.uniform("u_noise_planes") = SkV2{fOut.noise_planes[0], fOut.noise_planes[1]};
        b.uniform("u_noise_weight") = fOut.noise_weight;
        b.uniform("u_octaves") = fOut.octaves;
        b.uniform("u_persistence") = fOut.persistence;
        std::array<float, 9> sm; std::memcpy(sm.data(), fOut.sub_matrix_uniform, sizeof(sm));
        b.uniform("u_submatrix") = sm;
        SkMatrix m; m.set9(fOut.shader_matrix);
        fShader = b.makeShader(&m);
        return bounds;
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        const auto& b = this->bounds();
        const auto lctx = ScopedRenderContext(c, ctx).setIsolation(b, c->getTotalMatrix(), true);
        c->saveLayer(&b, nullptr);
        this->children()[0]->render(c, lctx);
        SkPaint p; p.setShader(fShader); p.setBlendMode(SkBlendMode::kSrcIn);
        c->drawPaint(p);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    sk_sp<SkShader> fShader;
    FfiFractalNoiseOutput fOut{};
    using INHERITED = sksg::CustomRenderNode;
};

class TileRenderNode final : public sksg::CustomRenderNode {
public:
    TileRenderNode(const SkSize& sz, sk_sp<RenderNode> ch) : INHERITED({std::move(ch)}), fSz(sz) {}
    void update(SkPoint c, float tw, float th, float ow, float oh, float ph, bool me, bool hp) {
        fCenter = c; fTW = tw; fTH = th; fOW = ow; fOH = oh; fPhase = ph; fMirror = me; fHPhase = hp;
        this->invalidate();
    }
private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        if (!fPic || this->hasChildrenInval()) {
            this->children()[0]->revalidate(ic, ctm);
            SkPictureRecorder rec;
            this->children()[0]->render(rec.beginRecording(fSz.width(), fSz.height()));
            fPic = rec.finishRecordingAsPicture();
        }
        FfiMotionTileParams p;
        skia_rs_skottie_effects_motion_tile(fSz.width(), fSz.height(), fCenter.fX, fCenter.fY,
                fTW, fTH, fOW, fOH, fPhase, fHPhase, &p);
        const auto tile = SkRect::MakeXYWH(p.tile_rect[0], p.tile_rect[1], p.tile_rect[2], p.tile_rect[3]);
        const auto lm = SkMatrix::RectToRectOrIdentity(SkRect::MakeWH(fSz.width(), fSz.height()), tile);
        const auto tm = fMirror ? SkTileMode::kMirror : SkTileMode::kRepeat;
        auto ls = fPic->makeShader(tm, tm, SkFilterMode::kLinear, &lm, nullptr);
        if (p.has_phase && ls) {
            static constexpr SkColor4f cols[] = {{1, 1, 1, 1}, {0, 0, 0, 0}};
            static constexpr float pos[] = {0.5f, 0.5f};
            const SkPoint pts[] = {{p.mask_pts[0], p.mask_pts[1]}, {p.mask_pts[2], p.mask_pts[3]}};
            auto ms = SkShaders::LinearGradient(pts, {{cols, pos, SkTileMode::kRepeat}, {}});
            fMain = SkShaders::Blend(SkBlendMode::kSrcIn, ms, ls);
            fPhaseSh = SkShaders::Blend(SkBlendMode::kSrcOut, ms, ls)
                    ->makeWithLocalMatrix(SkMatrix::Translate(p.phase_shift[0], p.phase_shift[1]));
        } else {
            fMain = std::move(ls); fPhaseSh.reset();
        }
        return SkRect::MakeXYWH(p.output_rect[0], p.output_rect[1], p.output_rect[2], p.output_rect[3]);
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        if (this->bounds().isEmpty() || (fTW <= 0 && fTH <= 0)) return;
        SkPaint p; p.setAntiAlias(true);
        if (ctx) ctx->modulatePaint(c->getLocalToDeviceAs3x3(), &p);
        p.setShader(fMain); c->drawRect(this->bounds(), p);
        if (fPhaseSh) { p.setShader(fPhaseSh); c->drawRect(this->bounds(), p); }
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    SkSize fSz;
    SkPoint fCenter = {0, 0};
    float fTW = 1, fTH = 1, fOW = 1, fOH = 1, fPhase = 0;
    bool fMirror = false, fHPhase = false;
    sk_sp<SkPicture> fPic;
    sk_sp<SkShader> fMain, fPhaseSh;
    using INHERITED = sksg::CustomRenderNode;
};

class RWipeRenderNode final : public sksg::CustomRenderNode {
public:
    explicit RWipeRenderNode(sk_sp<RenderNode> ch) : INHERITED({std::move(ch)}) {}
    void update(float comp, float sa, SkPoint ctr, float wipe, float fth) {
        fComp = comp; fSA = sa; fCtr = ctr; fWipe = wipe; fFth = fth; this->invalidate();
    }
private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto cb = this->children()[0]->revalidate(ic, ctm);
        FfiRadialWipeParams p;
        skia_rs_skottie_effects_radial_wipe(fComp, fSA, fWipe, fFth, &p);
        if (p.kind == 0) return SkRect::MakeEmpty();
        if (p.kind == 1) { fMask.reset(); }
        else {
            SkColor4f c0 = {0, 0, 0, 0}, c1 = {1, 1, 1, 1};
            if (p.swap_colors) std::swap(c0, c1);
            const SkColor4f gc[] = {c1, c0, c0, c1};
            const SkScalar gp[] = {0, 0, 1, 1};
            fMask = SkShaders::SweepGradient(fCtr, p.start_angle, p.end_angle,
                                             {{gc, gp, SkTileMode::kClamp}, {}});
        }
        return cb;
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        if (fComp >= 100) return;
        const auto lctx = ScopedRenderContext(c, ctx).modulateMaskShader(fMask, c->getTotalMatrix());
        this->children()[0]->render(c, lctx);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    SkPoint fCtr = {0, 0};
    float fComp = 0, fSA = 0, fWipe = 0, fFth = 0;
    sk_sp<SkShader> fMask;
    using INHERITED = sksg::CustomRenderNode;
};

class SphereNode final : public sksg::CustomRenderNode {
public:
    SphereNode(sk_sp<RenderNode> ch, const SkSize& sz) : INHERITED({std::move(ch)}), fSz(sz) {}
    void update(const FfiSphereOutput& o) { fOut = o; this->invalidate(); }
private:
    static sk_sp<SkRuntimeEffect> sphere_eff(bool fancy) {
        static std::atomic<SkRuntimeEffect*> cache[2]{};
        return get_or_compile_effect(cache[fancy ? 1 : 0], [fancy]() {
            const size_t n = skia_rs_skottie_effects_build_sphere_sksl(fancy, nullptr, 0);
            std::string src(n, '\0');
            skia_rs_skottie_effects_build_sphere_sksl(
                    fancy, reinterpret_cast<uint8_t*>(src.data()), n);
            return SkRuntimeEffect::MakeForShader(SkString(src.data(), src.size()), {}).effect;
        });
    }
    sk_sp<SkShader> buildSide(float sel) {
        if (!fContent || this->hasChildrenInval()) {
            fContent = record_child_shader(this->children()[0], fSz);
        }
        SkRuntimeShaderBuilder b(sphere_eff(fOut.has_fancy_light));
        b.child("child") = fContent;
        b.uniform("child_scale") = fSz;
        b.uniform("side_select") = sel;
        std::array<float, 9> rm; std::memcpy(rm.data(), fOut.rot_matrix, sizeof(rm));
        b.uniform("rot_matrix") = rm;
        b.uniform("l_coeff_ambient") = fOut.ambient_light;
        if (fOut.has_fancy_light) {
            b.uniform("l_vec") = SkV3{fOut.light_vec[0], fOut.light_vec[1], fOut.light_vec[2]} * -sel;
            b.uniform("l_color") = SkV3{fOut.light_color[0], fOut.light_color[1], fOut.light_color[2]};
            b.uniform("l_coeff_diffuse") = fOut.diffuse_light;
            b.uniform("l_coeff_specular") = fOut.specular_light;
            b.uniform("l_specular_exp") = fOut.specular_exp;
        }
        const auto lm = SkMatrix::Translate(fOut.center[0], fOut.center[1]) *
                        SkMatrix::Scale(fOut.radius, fOut.radius);
        return b.makeShader(&lm);
    }
    SkRect onRevalidate(sksg::InvalidationController*, const SkMatrix&) override {
        fSphere.reset();
        if (fOut.side != 1) fSphere = buildSide(1);
        if (fOut.side != 2) {
            auto out = buildSide(-1);
            fSphere = fSphere ? SkShaders::Blend(SkBlendMode::kSrcOver, std::move(fSphere), std::move(out))
                              : std::move(out);
        }
        return SkRect::MakeLTRB(fOut.bounds_ltrb[0], fOut.bounds_ltrb[1],
                                fOut.bounds_ltrb[2], fOut.bounds_ltrb[3]);
    }
    void onRender(SkCanvas* c, const RenderContext*) const override {
        if (fOut.radius <= 0) return;
        SkPaint p; p.setAntiAlias(true); p.setShader(fSphere);
        c->drawCircle({fOut.center[0], fOut.center[1]}, fOut.radius, p);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    SkSize fSz;
    sk_sp<SkShader> fSphere, fContent;
    FfiSphereOutput fOut{};
    using INHERITED = sksg::CustomRenderNode;
};

}  // namespace

#if defined(SK_ENABLE_SKOTTIE_SKSLEFFECT)
class SkSLShaderNode final : public sksg::CustomRenderNode {
public:
    SkSLShaderNode(sk_sp<RenderNode> ch, const SkSize& sz) : INHERITED({std::move(ch)}), fSz(sz) {}
    sk_sp<SkShader> contentShader() {
        if (!fContent || this->hasChildrenInval()) {
            fContent = record_child_shader(this->children()[0], fSz);
        }
        return fContent;
    }
    SG_ATTRIBUTE(Shader, sk_sp<SkShader>, fEffect)
private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        return this->children()[0]->revalidate(ic, ctm);
    }
    void onRender(SkCanvas* c, const RenderContext* ctx) const override {
        const auto& b = this->bounds();
        const auto lctx = ScopedRenderContext(c, ctx).setIsolation(b, c->getTotalMatrix(), true);
        c->saveLayer(&b, nullptr);
        this->children()[0]->render(c, lctx);
        SkPaint p; p.setShader(fEffect); p.setBlendMode(SkBlendMode::kSrcIn);
        c->drawPaint(p);
    }
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }
    sk_sp<SkShader> fEffect, fContent;
    SkSize fSz;
    using INHERITED = sksg::CustomRenderNode;
};

class SkSLEffectBase {
public:
    SkSLEffectBase(const skjson::ArrayValue& jp, const AnimationBuilder& ab) {
        if (jp.size() < 1) return;
        const skjson::ObjectValue* jsk = jp[0];
        const skjson::StringValue* jsh = jsk ? static_cast<const skjson::StringValue*>((*jsk)["sh"]) : nullptr;
        if (!jsh) return;
        auto res = SkRuntimeEffect::MakeForShader(SkString(jsh->begin(), jsh->size()), {});
        if (!res.effect) {
            ab.log(Logger::Level::kError, nullptr, "Failed to parse SkSL shader: %s", res.errorText.c_str());
            return;
        }
        fEffect = std::move(res.effect);
    }
    void bindUniforms(const skjson::ArrayValue& jp, const AnimationBuilder& ab,
                      AnimatablePropertyContainer* c) {
        for (size_t i = 1; i < jp.size(); ++i) {
            const skjson::ObjectValue* p = jp[i];
            const skjson::StringValue* nm = p ? static_cast<const skjson::StringValue*>((*p)["nm"]) : nullptr;
            if (!nm) continue;
            const int32_t kind = skia_rs_skottie_effects_sksl_prop_kind(ParseDefault<int>((*p)["ty"], 0));
            if ((kind == 98 || kind == 99) && (!fEffect || !fEffect->findChild({nm->begin(), nm->size()}))) {
                SKIA_LOG_W("ignoring undeclared SkSL child: %.*s", SkToInt(nm->size()), nm->begin());
                continue;
            }
            if (kind == 0) {
                fUniforms.emplace_back(SkString(nm->begin(), nm->size()), std::make_unique<VectorValue>());
                c->bind(ab, (*p)["v"], fUniforms.back().second.get());
            } else if (kind == 98) {
                if (const skjson::ObjectValue* jref = (*p)["v"]) {
                    const AnimationBuilder::ScopedAssetRef ref(&ab, *jref);
                    const auto* info = ab.loadFootageAsset(*ref);
                    if (info && info->fAsset) {
                        fChildren.push_back({kind, SkString(nm->begin(), nm->size()),
                                             info->fAsset->getFrameData(0).image->makeShader(
                                                     SkSamplingOptions(SkFilterMode::kLinear))});
                    } else {
                        SKIA_LOG_W("cannot find asset for custom shader effect");
                    }
                }
            } else if (kind == 99) {
                fChildren.push_back({kind, SkString(nm->begin(), nm->size()), {}});
            }
        }
    }
    sk_sp<SkData> buildUniformData() const {
        auto data = SkData::MakeZeroInitialized(fEffect->uniformSize());
        for (const auto& [name, vec] : fUniforms) {
            auto meta = fEffect->findUniform(name.c_str());
            if (meta && skia_rs_skottie_effects_sksl_uniform_copy_valid(
                                meta->count, vec->size(), meta->offset, data->size())) {
                std::memcpy(static_cast<uint8_t*>(data->writable_data()) + meta->offset,
                            vec->data(), vec->size() * sizeof(float));
            } else {
                SKIA_LOG_W("cannot set malformed uniform: %s", name.c_str());
            }
        }
        return data;
    }
    std::vector<SkRuntimeEffect::ChildPtr> buildChildren(const sk_sp<SkSLShaderNode>& n) const {
        std::vector<SkRuntimeEffect::ChildPtr> out(fEffect->children().size());
        for (const auto& ch : fChildren) {
            if (auto m = fEffect->findChild(ch.name.c_str())) {
                out[m->index] = (ch.type == 99) ? SkRuntimeEffect::ChildPtr(n->contentShader()) : ch.child;
            }
        }
        return out;
    }
    sk_sp<SkRuntimeEffect> fEffect;
private:
    struct Child { int type; SkString name; SkRuntimeEffect::ChildPtr child; };
    std::vector<std::pair<SkString, std::unique_ptr<VectorValue>>> fUniforms;
    std::vector<Child> fChildren;
};
#endif

// ============================================================================
// EffectBuilder
// ============================================================================

EffectBuilder::EffectBuilder(const AnimationBuilder* ab, const SkSize& sz, CompositionBuilder* cb)
    : fBuilder(ab), fCompBuilder(cb), fLayerSize(sz) {}

const skjson::Value& EffectBuilder::GetPropValue(const skjson::ArrayValue& jp, size_t idx) {
    static const skjson::NullValue kNull;
    if (idx >= jp.size()) return kNull;
    const skjson::ObjectValue* p = jp[idx];
    return p ? (*p)["v"] : kNull;
}

EffectBuilder::LayerContent EffectBuilder::getLayerContent(int idx) const {
    if (LayerBuilder* lb = fCompBuilder->layerBuilder(idx)) {
        return {lb->getContentTree(*fBuilder, fCompBuilder), lb->size()};
    }
    return {nullptr, {0, 0}};
}

static sk_sp<sksg::RenderNode> attach_effect_by_kind(int32_t kind,
                                                     const skjson::ArrayValue& jp,
                                                     sk_sp<sksg::RenderNode> layer,
                                                     const AnimationBuilder& ab,
                                                     const SkSize& lsz,
                                                     const EffectBuilder* eb) {
    auto bind_eff = [&](AnimatablePropertyContainer& c) { return PropBinder{jp, ab, &c}; };

    switch (kind) {
    case 0: {  // Black & White
        struct S { ScalarValue c[6] = {}; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) {
                auto b = bind_eff(a);
                for (size_t i = 0; i < 6; ++i) b.bind(i, s.c[i]);
            },
            [](auto& n, const S& s) {
                float norm[6];
                skia_rs_skottie_effects_black_and_white(s.c, norm);
                n->setColorFilter(cached_cf_effect(0)->makeColorFilter(SkData::MakeWithCopy(norm, sizeof(norm))));
            });
    }
    case 1: {  // Brightness & Contrast
        struct S { ScalarValue br = 0, co = 0, leg = 0; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.br).bind(1, s.co).bind(2, s.leg); },
            [](auto& n, const S& s) {
                FfiBrightnessContrastParams p;
                skia_rs_skottie_effects_brightness_contrast(s.br, s.co, s.leg, &p);
                if (p.is_legacy) { n->setColorFilter(SkColorFilters::Matrix(p.legacy_matrix)); return; }
                auto bf = p.has_brightness ? cached_cf_effect(2)->makeColorFilter(SkData::MakeWithCopy(&p.brightness_coeff, sizeof(p.brightness_coeff))) : nullptr;
                auto cf = p.has_contrast ? cached_cf_effect(1)->makeColorFilter(SkData::MakeWithCopy(p.contrast_coeffs, sizeof(p.contrast_coeffs))) : nullptr;
                n->setColorFilter(SkColorFilters::Compose(std::move(cf), std::move(bf)));
            });
    }
    case 2: {  // Bulge
        struct S { Vec2Value c = {0, 0}; ScalarValue hr = 0, vr = 0, h = 0; };
        return make_adapter(ab, sk_make_sp<BulgeNode>(std::move(layer), lsz), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.hr).bind(1, s.vr).bind(2, s.c).bind(3, s.h); },
            [](auto& n, const S& s) { n->update({s.c.x, s.c.y}, {s.hr, s.vr}, s.h); });
    }
    case 3: {  // CornerPin
        struct S { Vec2Value ul = {0, 0}, ur = {0, 0}, ll = {0, 0}, lr = {0, 0}; SkSize sz; };
        auto mat = make_adapter(ab, sksg::Matrix<SkMatrix>::Make(SkMatrix::I()), S{{0,0},{0,0},{0,0},{0,0}, lsz},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.ul).bind(1, s.ur).bind(2, s.ll).bind(3, s.lr); },
            [](auto& n, const S& s) {
                float sf[8], df[8];
                skia_rs_skottie_effects_corner_pin(s.sz.width(), s.sz.height(),
                        s.ul.x, s.ul.y, s.ur.x, s.ur.y, s.ll.x, s.ll.y, s.lr.x, s.lr.y, sf, df);
                const SkPoint sp[4] = {{sf[0],sf[1]},{sf[2],sf[3]},{sf[4],sf[5]},{sf[6],sf[7]}};
                const SkPoint dp[4] = {{df[0],df[1]},{df[2],df[3]},{df[4],df[5]},{df[6],df[7]}};
                if (auto m = SkMatrix::PolyToPoly(sp, dp)) n->setMatrix(*m);
            });
        return sksg::TransformEffect::Make(std::move(layer), std::move(mat));
    }
    case 4: {  // DisplacementMap
        EffectBuilder::LayerContent displ{nullptr, {0, 0}};
        if (const skjson::ObjectValue* jv = EffectBuilder::GetPropValue(jp, 0)) {
            displ = eb->getLayerContent(ParseDefault((*jv)["k"], -1));
        }
        if (!displ.fContent) return layer;
        struct S { ScalarValue hs = 0, mh = 0, vs = 0, mv = 0, mb = 0, eb = 0, eo = 0; };
        return make_adapter(ab, sk_make_sp<DisplacementNode>(layer, lsz, std::move(displ.fContent), displ.fSize), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(1, s.hs).bind(2, s.mh).bind(3, s.vs).bind(4, s.mv)
                           .bind(5, s.mb).bind(6, s.eb).bind(7, s.eo);
            },
            [](auto& n, const S& s) {
                n->update({s.mh, s.mv}, s.eb != 0 ? SkTileMode::kRepeat : SkTileMode::kDecal,
                          skia_rs_skottie_effects_displacement_to_pos(s.mb),
                          skia_rs_skottie_effects_displacement_to_selector(s.hs),
                          skia_rs_skottie_effects_displacement_to_selector(s.vs), s.eo != 0);
            });
    }
    case 5: {  // DropShadow
        struct S {
            sk_sp<sksg::DropShadowImageFilter> ds;
            ColorValue col = {0, 0, 0, 1};
            ScalarValue op = 255, dir = 0, dist = 0, soft = 0, only = 0;
        };
        auto ds = sksg::DropShadowImageFilter::Make();
        auto node = sksg::ImageFilterEffect::Make(std::move(layer), ds);
        return make_adapter(ab, std::move(node), S{std::move(ds)},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.col).bind(1, s.op).bind(2, s.dir)
                           .bind(3, s.dist).bind(4, s.soft).bind(5, s.only);
            },
            [](auto&, const S& s) {
                FfiDropShadowParams p;
                skia_rs_skottie_effects_drop_shadow(static_cast<SkColor>(s.col), s.op, s.dir, s.dist, s.soft, s.only, &p);
                s.ds->setColor(p.color_argb);
                s.ds->setOffset({p.offset_x, p.offset_y});
                s.ds->setSigma({p.sigma, p.sigma});
                s.ds->setMode(p.shadow_only ? sksg::DropShadowImageFilter::Mode::kShadowOnly
                                            : sksg::DropShadowImageFilter::Mode::kShadowAndForeground);
            });
    }
    case 6: {  // EasyLevels
        struct S { ScalarValue ch = 1, ib = 0, iw = 1, g = 1, ob = 0, ow = 1, cb = 1, cw = 1; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.ch).bind(2, s.ib).bind(3, s.iw).bind(4, s.g)
                           .bind(5, s.ob).bind(6, s.ow).bind(7, s.cb).bind(8, s.cw);
            },
            [](auto& n, const S& s) {
                const uint8_t mask = skia_rs_skottie_effects_easy_levels_mask(s.ch);
                uint8_t lut[256];
                if (!mask || !skia_rs_skottie_effects_levels_build_lut(s.ib, s.iw, s.ob, s.ow, s.g, s.cb, s.cw, lut)) {
                    n->setColorFilter(nullptr); return;
                }
                n->setColorFilter(SkColorFilters::TableARGB(
                        (mask & 1) ? lut : nullptr, (mask & 2) ? lut : nullptr,
                        (mask & 4) ? lut : nullptr, (mask & 8) ? lut : nullptr));
            });
    }
    case 7: {  // Fill
        struct S { sk_sp<sksg::Color> cn; ColorValue c{}; ScalarValue op = 1; };
        auto cn = sksg::Color::Make(SK_ColorBLACK);
        auto fn = sksg::ModeColorFilter::Make(std::move(layer), cn, SkBlendMode::kSrcIn);
        return make_adapter(ab, std::move(fn), S{cn},
            [&](auto& a, S& s) {
                bind_eff(a).bind(2, s.c).bind(6, s.op);
                ab.dispatchColorProperty(s.cn);
            },
            [](auto&, const S& s) {
                const auto c = static_cast<SkColor4f>(s.c);
                s.cn->setColor(skia_rs_skottie_effects_fill_color(c.fR, c.fG, c.fB, c.fA, s.op));
            });
    }
    case 8: {  // FractalNoise
        struct S {
            Vec2Value off = {0, 0}, soff = {0, 0};
            ScalarValue ft = 0, nt = 0, inv = 0, co = 100, br = 0, rot = 0, us = 0, sc = 100,
                        sw = 100, sh = 100, cx = 1, si = 100, ss = 50, sr = 0, ev = 0, ce = 0,
                        cr = 0, rs = 0, op = 100;
        };
        return make_adapter(ab, sk_make_sp<FractalNoiseNode>(std::move(layer)), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.ft).bind(1, s.nt).bind(2, s.inv).bind(3, s.co).bind(4, s.br)
                           .bind(7, s.rot).bind(8, s.us).bind(9, s.sc).bind(10, s.sw).bind(11, s.sh)
                           .bind(12, s.off).bind(15, s.cx).bind(17, s.si).bind(18, s.ss).bind(19, s.sr)
                           .bind(20, s.soff).bind(23, s.ev).bind(25, s.ce).bind(26, s.cr).bind(27, s.rs)
                           .bind(29, s.op);
            },
            [](auto& n, const S& s) {
                FfiFractalNoiseInput inp = {{s.off.x, s.off.y}, {s.soff.x, s.soff.y},
                    s.ft, s.nt, s.rot, s.us, s.sc, s.sw, s.sh, s.cx, s.si, s.ss, s.sr, s.ev, s.ce, s.cr, s.rs};
                FfiFractalNoiseOutput out;
                skia_rs_skottie_effects_fractal_noise(&inp, &out);
                n->update(out);
            });
    }
    case 9: {  // GaussianBlur
        struct S { sk_sp<sksg::BlurImageFilter> bl; ScalarValue br = 0, dim = 1, rep = 0; };
        auto bl = sksg::BlurImageFilter::Make();
        auto node = sksg::ImageFilterEffect::Make(std::move(layer), bl);
        return make_adapter(ab, std::move(node), S{std::move(bl)},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.br).bind(1, s.dim).bind(2, s.rep); },
            [](auto& n, const S& s) {
                float sx = 0, sy = 0; bool rep = false;
                skia_rs_skottie_effects_gaussian_blur(s.br, s.dim, s.rep, &sx, &sy, &rep);
                s.bl->setSigma({sx, sy});
                s.bl->setTileMode(rep ? SkTileMode::kClamp : SkTileMode::kDecal);
                static_cast<sksg::ImageFilterEffect*>(n.get())->setCropping(
                        rep ? sksg::ImageFilterEffect::Cropping::kContent
                            : sksg::ImageFilterEffect::Cropping::kNone);
            });
    }
    case 10: {  // TransformEffect
        auto ta = TransformAdapter2D::Make(ab,
                EffectBuilder::GetPropValue(jp, 0), EffectBuilder::GetPropValue(jp, 1), nullptr,
                EffectBuilder::GetPropValue(jp, 7), EffectBuilder::GetPropValue(jp, 5),
                EffectBuilder::GetPropValue(jp, 6));
        if (!ta) return nullptr;
        auto te = sksg::TransformEffect::Make(std::move(layer), ta->node());
        struct S { sk_sp<TransformAdapter2D> ta; ScalarValue op = 100, us = 0, sw = 100, sh = 100; };
        return make_adapter(ab, sksg::OpacityEffect::Make(std::move(te)), S{ta},
            [&](auto& a, S& s) {
                bind_eff(a).bind(8, s.op).bind(2, s.us).bind(4, s.sw).bind(3, s.sh);
                a.attachSub(s.ta);
            },
            [](auto& n, const S& s) {
                float op = 1, sx = 100, sy = 100;
                skia_rs_skottie_effects_transform(s.op, s.us, s.sw, s.sh, &op, &sx, &sy);
                n->setOpacity(op);
                s.ta->setScale({sx, sy});
            });
    }
    case 11: {  // HueSaturation
        struct S { ScalarValue cc = 0, h = 0, sat = 0, l = 0; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.cc).bind(2, s.h).bind(3, s.sat).bind(4, s.l); },
            [](auto& n, const S& s) {
                FfiHueSaturationParams p;
                skia_rs_skottie_effects_hue_saturation(s.cc, s.h, s.sat, s.l, &p);
                if (!p.active) { n->setColorFilter(nullptr); return; }
                sk_sp<SkColorFilter> cf;
                if (p.has_hue) cf = SkColorFilters::HSLAMatrix(p.hue_matrix);
                if (p.has_sat) cf = SkColorFilters::Compose(std::move(cf),
                        cached_cf_effect(3)->makeColorFilter(SkData::MakeWithCopy(&p.chroma_scale, sizeof(p.chroma_scale))));
                if (p.has_light) cf = SkColorFilters::Compose(std::move(cf), SkColorFilters::Matrix(p.light_matrix));
                n->setColorFilter(std::move(cf));
            });
    }
    case 12: {  // Invert
        struct S { ScalarValue ch = 0; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.ch); },
            [](auto& n, const S& s) {
                float cm[20]; bool hsl = false;
                skia_rs_skottie_effects_invert(s.ch, cm, &hsl);
                n->setColorFilter(hsl ? SkColorFilters::HSLAMatrix(to_cm(cm)) : SkColorFilters::Matrix(to_cm(cm)));
            });
    }
    case 13: {  // LinearWipe
        struct S { ScalarValue comp = 0, ang = 0, fth = 0; SkSize sz; };
        return make_adapter(ab, sksg::MaskShaderEffect::Make(std::move(layer)), S{0, 0, 0, lsz},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.comp).bind(1, s.ang).bind(2, s.fth); },
            [](auto& n, const S& s) {
                FfiLinearWipeParams p;
                skia_rs_skottie_effects_linear_wipe(s.comp, s.ang, s.fth, s.sz.width(), s.sz.height(), &p);
                if (p.kind == 0) { n->setVisible(false); n->setShader(SkShaders::Color(SK_ColorTRANSPARENT)); return; }
                n->setVisible(true);
                if (p.kind == 1) { n->setShader(nullptr); return; }
                const SkPoint pts[] = {{p.pts[0], p.pts[1]}, {p.pts[2], p.pts[3]}};
                static constexpr SkColor4f cols[] = {SkColors::kTransparent, SkColors::kWhite};
                n->setShader(SkShaders::LinearGradient(pts, {{cols, p.pos, SkTileMode::kClamp}, {}}));
            });
    }
    case 14: {  // DirectionalBlur
        struct S { ScalarValue dir = 0, len = 0; };
        auto f = make_adapter(ab, sksg::ExternalImageFilter::Make(), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.dir).bind(1, s.len); },
            [](auto& n, const S& s) {
                float rot = 0, nrot = 0, sx = 0;
                skia_rs_skottie_effects_directional_blur(s.dir, s.len, &rot, &nrot, &sx);
                n->setImageFilter(SkImageFilters::MatrixTransform(SkMatrix::RotateDeg(rot),
                        SkSamplingOptions(SkFilterMode::kLinear),
                        SkImageFilters::Blur(sx, 0, SkImageFilters::MatrixTransform(
                                SkMatrix::RotateDeg(nrot), SkSamplingOptions(SkFilterMode::kLinear), nullptr))));
            });
        return sksg::ImageFilterEffect::Make(std::move(layer), std::move(f));
    }
    case 15: {  // ProLevels
        struct Ch { ScalarValue ib = 0, iw = 1, ob = 0, ow = 1, g = 1; };
        struct S { Ch m[5]; };  // 0=RGB, 1=R, 2=G, 3=B, 4=A
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) {
                auto b = bind_eff(a);
                static constexpr size_t kBase[5] = {3, 10, 17, 24, 31};
                for (int i = 0; i < 5; ++i) {
                    b.bind(kBase[i], s.m[i].ib).bind(kBase[i]+1, s.m[i].iw).bind(kBase[i]+2, s.m[i].g)
                     .bind(kBase[i]+3, s.m[i].ob).bind(kBase[i]+4, s.m[i].ow);
                }
            },
            [](auto& n, const S& s) {
                auto lut_of = [](const Ch& c, uint8_t dst[256]) -> const uint8_t* {
                    return skia_rs_skottie_effects_levels_build_lut(c.ib, c.iw, c.ob, c.ow, c.g, 1, 1, dst) ? dst : nullptr;
                };
                uint8_t la[256], lr[256], lg[256], lb[256];
                auto cf = SkColorFilters::TableARGB(lut_of(s.m[4], la), lut_of(s.m[1], lr),
                                                    lut_of(s.m[2], lg), lut_of(s.m[3], lb));
                if (const auto* rgb = lut_of(s.m[0], la)) {
                    cf = SkColorFilters::Compose(SkColorFilters::TableARGB(nullptr, rgb, rgb, rgb), std::move(cf));
                }
                n->setColorFilter(std::move(cf));
            });
    }
    case 16: {  // RadialWipe
        struct S { Vec2Value ctr = {0, 0}; ScalarValue comp = 0, sa = 0, wipe = 0, fth = 0; };
        return make_adapter(ab, sk_make_sp<RWipeRenderNode>(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.comp).bind(1, s.sa).bind(2, s.ctr).bind(3, s.wipe).bind(4, s.fth); },
            [](auto& n, const S& s) { n->update(s.comp, s.sa, {s.ctr.x, s.ctr.y}, s.wipe, s.fth); });
    }
    case 17: {  // GradientRamp
        struct S {
            sk_sp<sksg::Gradient> g; int type = 0;
            ColorValue sc, ec; Vec2Value sp = {0, 0}, ep = {0, 0};
            ScalarValue shape = 0, scat = 0, blend = 0;
        };
        return make_adapter(ab, sksg::ShaderEffect::Make(std::move(layer)), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.sp).bind(1, s.sc).bind(2, s.ep).bind(3, s.ec)
                           .bind(4, s.shape).bind(5, s.scat).bind(6, s.blend);
            },
            [](auto& n, S& s) {
                bool lin = false; float rad = 0;
                skia_rs_skottie_effects_gradient_ramp(s.shape, s.sp.x, s.sp.y, s.ep.x, s.ep.y, &lin, &rad);
                const int want = lin ? 1 : 2;
                if (want != s.type) {
                    s.g = lin ? sk_sp<sksg::Gradient>(sksg::LinearGradient::Make())
                              : sk_sp<sksg::Gradient>(sksg::RadialGradient::Make());
                    n->setShader(s.g);
                    s.type = want;
                }
                s.g->setColorStops({{0, s.sc}, {1, s.ec}});
                const SkPoint sp = {s.sp.x, s.sp.y}, ep = {s.ep.x, s.ep.y};
                if (lin) {
                    auto* lg = static_cast<sksg::LinearGradient*>(s.g.get());
                    lg->setStartPoint(sp); lg->setEndPoint(ep);
                } else {
                    auto* rg = static_cast<sksg::RadialGradient*>(s.g.get());
                    rg->setStartCenter(sp); rg->setEndCenter(sp); rg->setEndRadius(rad);
                }
            });
    }
    case 18: {  // Sharpen
        struct S { ScalarValue amt = 0; };
        auto f = make_adapter(ab, sksg::ExternalImageFilter::Make(), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.amt); },
            [](auto& n, const S& s) {
                SkScalar k[9];
                skia_rs_skottie_effects_sharpen_kernel(s.amt, k);
                n->setImageFilter(SkImageFilters::MatrixConvolution({3, 3}, k, 1, 0, {1, 1}, SkTileMode::kRepeat, true, nullptr));
            });
        return sksg::ImageFilterEffect::Make(std::move(layer), std::move(f));
    }
    case 19: {  // ShiftChannels
        struct S { ScalarValue r = 2, g = 3, b = 4, a = 1; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(1, s.r).bind(2, s.g).bind(3, s.b).bind(0, s.a); },
            [](auto& n, const S& s) {
                float cm[20]; bool exp = false;
                skia_rs_skottie_effects_shift_channels(s.r, s.g, s.b, s.a, cm, &exp);
                n->setColorFilter(SkColorFilters::Matrix(cm));
                n->setCoverage(exp ? sksg::ExternalColorFilter::Coverage::kBoundingBox
                                   : sksg::ExternalColorFilter::Coverage::kNormal);
            });
    }
    case 20: {  // Threshold
        struct S { ScalarValue lvl = 0; };
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), S{},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.lvl); },
            [](auto& n, const S& s) {
                n->setColorFilter(cached_cf_effect(4)->makeColorFilter(SkData::MakeWithCopy(&s.lvl, sizeof(s.lvl))));
            });
    }
    case 21: {  // MotionTile
        struct S { Vec2Value c = {0, 0}; ScalarValue tw = 1, th = 1, ow = 1, oh = 1, me = 0, ph = 0, hp = 0; };
        return make_adapter(ab, sk_make_sp<TileRenderNode>(lsz, std::move(layer)), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.c).bind(1, s.tw).bind(2, s.th).bind(3, s.ow)
                           .bind(4, s.oh).bind(5, s.me).bind(6, s.ph).bind(7, s.hp);
            },
            [](auto& n, const S& s) {
                n->update({s.c.x, s.c.y}, s.tw, s.th, s.ow, s.oh, s.ph, SkToBool(s.me), SkToBool(s.hp));
            });
    }
    case 22: {  // Tint
        struct S { sk_sp<sksg::Color> c0, c1; ColorValue b{}, w{}; ScalarValue amt = 0; };
        auto c0 = sksg::Color::Make(SK_ColorBLACK), c1 = sksg::Color::Make(SK_ColorBLACK);
        auto node = sksg::GradientColorFilter::Make(std::move(layer), c0, c1);
        return make_adapter(ab, std::move(node), S{std::move(c0), std::move(c1)},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.b).bind(1, s.w).bind(2, s.amt); },
            [](auto& n, const S& s) {
                s.c0->setColor(s.b); s.c1->setColor(s.w);
                n->setWeight(skia_rs_skottie_effects_tint_weight(s.amt));
            });
    }
    case 23: {  // Tritone
        struct S { sk_sp<sksg::Color> lo, mi, hi; ColorValue cLo{}, cMi{}, cHi{}; ScalarValue w = 0; };
        auto lo = sksg::Color::Make(SK_ColorBLACK), mi = sksg::Color::Make(SK_ColorBLACK), hi = sksg::Color::Make(SK_ColorBLACK);
        auto node = sksg::GradientColorFilter::Make(std::move(layer), {lo, mi, hi});
        return make_adapter(ab, std::move(node), S{std::move(lo), std::move(mi), std::move(hi)},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.cHi).bind(1, s.cMi).bind(2, s.cLo).bind(3, s.w); },
            [](auto& n, const S& s) {
                s.lo->setColor(s.cLo); s.mi->setColor(s.cMi); s.hi->setColor(s.cHi);
                n->setWeight(skia_rs_skottie_effects_tritone_weight(s.w));
            });
    }
    case 24: {  // VenetianBlinds
        struct S { ScalarValue comp = 0, dir = 0, w = 0, fth = 0; SkSize sz; };
        return make_adapter(ab, sksg::MaskShaderEffect::Make(std::move(layer)), S{0, 0, 0, 0, lsz},
            [&](auto& a, S& s) { bind_eff(a).bind(0, s.comp).bind(1, s.dir).bind(2, s.w).bind(3, s.fth); },
            [](auto& n, const S& s) {
                FfiVenetianBlindsParams p;
                skia_rs_skottie_effects_venetian_blinds(s.comp, s.dir, s.w, s.fth, s.sz.width(), s.sz.height(), &p);
                if (p.kind == 0) { n->setVisible(false); n->setShader(SkShaders::Color(SK_ColorTRANSPARENT)); return; }
                n->setVisible(true);
                if (p.kind == 1) { n->setShader(nullptr); return; }
                const SkColor4f c01 = {1, 1, 1, p.g01}, c23 = {1, 1, 1, p.g23}, cols[] = {c01, c23, c23, c01};
                const SkPoint pts[] = {{p.pts[0], p.pts[1]}, {p.pts[2], p.pts[3]}};
                n->setShader(SkShaders::LinearGradient(pts, {{cols, p.pos, SkTileMode::kRepeat}, {}}));
            });
    }
    case 25: {  // Sphere
        struct S {
            Vec2Value off = {0, 0}; ColorValue lc;
            ScalarValue rad = 0, rx = 0, ry = 0, rz = 0, ro = 1, rnd = 1,
                        li = 0, lh = 0, ld = 0, amb = 100, dif = 0, spc = 0, rgh = 0.5f;
        };
        return make_adapter(ab, sk_make_sp<SphereNode>(std::move(layer), lsz), S{},
            [&](auto& a, S& s) {
                bind_eff(a).bind(7, s.off).bind(6, s.rad).bind(1, s.rx).bind(2, s.ry).bind(3, s.rz)
                           .bind(4, s.ro).bind(8, s.rnd).bind(10, s.li).bind(11, s.lc).bind(12, s.lh)
                           .bind(13, s.ld).bind(16, s.amb).bind(17, s.dif).bind(18, s.spc).bind(19, s.rgh);
            },
            [](auto& n, const S& s) {
                const auto c = static_cast<SkColor4f>(s.lc);
                FfiSphereInput inp = {{s.off.x, s.off.y}, s.rad, s.rx, s.ry, s.rz, s.ro, s.rnd,
                    {c.fR, c.fG, c.fB}, s.li, s.lh, s.ld, s.amb, s.dif, s.spc, s.rgh};
                FfiSphereOutput out;
                skia_rs_skottie_effects_sphere(&inp, &out);
                n->update(out);
            });
    }
    case 26: {  // CCToner
        struct S {
            std::vector<sk_sp<sksg::Color>> cn;
            ScalarValue tone = 0, blend = 0;
            ColorValue hi{}, br{}, mid{}, dk{}, sh{};
        };
        std::vector<sk_sp<sksg::Color>> cn(5);
        for (auto& c : cn) c = sksg::Color::Make(SK_ColorRED);
        auto node = sksg::GradientColorFilter::Make(std::move(layer), cn);
        return make_adapter(ab, std::move(node), S{std::move(cn)},
            [&](auto& a, S& s) {
                bind_eff(a).bind(0, s.tone).bind(1, s.hi).bind(2, s.br)
                           .bind(3, s.mid).bind(4, s.dk).bind(5, s.sh);
            },
            [](auto& n, const S& s) {
                uint32_t cols[5]; float w = 1.0f;
                skia_rs_skottie_effects_cc_toner(s.tone, static_cast<SkColor>(s.sh),
                        static_cast<SkColor>(s.dk), static_cast<SkColor>(s.mid),
                        static_cast<SkColor>(s.br), static_cast<SkColor>(s.hi), s.blend, cols, &w);
                for (size_t i = 0; i < 5; ++i) s.cn[i]->setColor(cols[i]);
                n->setWeight(w);
            });
    }
#if defined(SK_ENABLE_SKOTTIE_SKSLEFFECT)
    case 27: {  // SkSLColorFilter
        return make_adapter(ab, sksg::ExternalColorFilter::Make(std::move(layer)), SkSLEffectBase(jp, ab),
            [&](auto& a, SkSLEffectBase& s) { s.bindUniforms(jp, ab, &a); },
            [](auto& n, const SkSLEffectBase& s) {
                if (s.fEffect) n->setColorFilter(s.fEffect->makeColorFilter(s.buildUniformData()));
            });
    }
    case 28: {  // SkSLShader
        return make_adapter(ab, sk_make_sp<SkSLShaderNode>(std::move(layer), lsz), SkSLEffectBase(jp, ab),
            [&](auto& a, SkSLEffectBase& s) { s.bindUniforms(jp, ab, &a); },
            [](auto& n, const SkSLEffectBase& s) {
                if (s.fEffect) n->setShader(s.fEffect->makeShader(s.buildUniformData(), s.buildChildren(n)));
            });
    }
#else
    case 27:
    case 28:
        return layer;
#endif
    default:
        return nullptr;
    }
}

sk_sp<sksg::RenderNode> EffectBuilder::attachEffects(const skjson::ArrayValue& jeffects,
                                                     sk_sp<sksg::RenderNode> layer) const {
    if (!layer) return nullptr;
    for (const skjson::ObjectValue* jeff : jeffects) {
        if (!jeff) continue;
        const skjson::StringValue* mn = (*jeff)["mn"];
        const int32_t kind = skia_rs_skottie_effects_find_effect(
                mn ? reinterpret_cast<const uint8_t*>(mn->begin()) : nullptr,
                mn ? mn->size() : 0, ParseDefault<int>((*jeff)["ty"], -1));
        if (kind < 0) {
            fBuilder->log(Logger::Level::kWarning, jeff, "Unsupported layer effect: %s",
                          mn ? mn->begin() : "(unknown)");
            continue;
        }
        const skjson::ArrayValue* jp = (*jeff)["ef"];
        if (!jp) continue;
        const AnimationBuilder::AutoPropertyTracker apt(fBuilder, *jeff, PropertyObserver::NodeType::EFFECT);
        layer = attach_effect_by_kind(kind, *jp, std::move(layer), *fBuilder, fLayerSize, this);
        if (!layer) {
            fBuilder->log(Logger::Level::kError, jeff, "Invalid layer effect.");
            return nullptr;
        }
    }
    return layer;
}

sk_sp<sksg::RenderNode> EffectBuilder::attachStyles(const skjson::ArrayValue& jstyles,
                                                    sk_sp<sksg::RenderNode> layer) const {
#if !defined(SKOTTIE_DISABLE_STYLES)
    if (!layer) return nullptr;
    for (const skjson::ObjectValue* jstyle : jstyles) {
        if (!jstyle) continue;
        const auto raw_ty = ParseDefault<size_t>((*jstyle)["ty"], std::numeric_limits<size_t>::max());
        const int32_t sk = skia_rs_skottie_effects_find_style(raw_ty <= 7 ? static_cast<int32_t>(raw_ty) : -1);
        sk_sp<sksg::ExternalImageFilter> fn;
        switch (sk) {
        case 1: case 2: {  // DropShadow / InnerShadow
            struct S { bool inner; ColorValue c{}; ScalarValue op = 100, ang = 0, sz = 0, dist = 0; };
            fn = make_adapter(*fBuilder, sksg::ExternalImageFilter::Make(), S{sk == 2},
                [&](auto& a, S& s) {
                    a.bind(*fBuilder, (*jstyle)["c"], s.c); a.bind(*fBuilder, (*jstyle)["o"], s.op);
                    a.bind(*fBuilder, (*jstyle)["a"], s.ang); a.bind(*fBuilder, (*jstyle)["s"], s.sz);
                    a.bind(*fBuilder, (*jstyle)["d"], s.dist);
                },
                [](auto& n, const S& s) {
                    const auto c = static_cast<SkColor4f>(s.c);
                    FfiShadowStyleParams p;
                    skia_rs_skottie_effects_shadow_style(s.inner, c.fR, c.fG, c.fB, c.fA, s.op, s.ang, s.sz, s.dist, &p);
                    auto f = SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_cm(p.cm)), nullptr);
                    if (p.sigma > 0) f = SkImageFilters::Blur(p.sigma, p.sigma, std::move(f));
                    if (p.has_offset) f = SkImageFilters::Offset(p.offset_x, p.offset_y, std::move(f));
                    sk_sp<SkImageFilter> src;
                    if (p.is_inner) { f = SkImageFilters::Blend(SkBlendMode::kDstIn, std::move(f)); std::swap(src, f); }
                    n->setImageFilter(SkImageFilters::Merge(std::move(f), std::move(src)));
                });
            break;
        }
        case 3: case 4: {  // OuterGlow / InnerGlow
            struct S { bool inner; ColorValue c{}; ScalarValue op = 100, sz = 0, ch = 0, sr = 1; };
            fn = make_adapter(*fBuilder, sksg::ExternalImageFilter::Make(), S{sk == 4},
                [&](auto& a, S& s) {
                    a.bind(*fBuilder, (*jstyle)["c"], s.c); a.bind(*fBuilder, (*jstyle)["o"], s.op);
                    a.bind(*fBuilder, (*jstyle)["s"], s.sz); a.bind(*fBuilder, (*jstyle)["sr"], s.sr);
                    a.bind(*fBuilder, (*jstyle)["ch"], s.ch);
                },
                [](auto& n, const S& s) {
                    const auto c = static_cast<SkColor4f>(s.c);
                    FfiGlowStyleParams p;
                    skia_rs_skottie_effects_glow_style(s.inner, c.fR, c.fG, c.fB, c.fA, s.op, s.sz, s.sr, s.ch, &p);
                    auto f = SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_cm(p.mask_cm)), nullptr);
                    if (p.sigma > 0) f = SkImageFilters::Blur(p.sigma, p.sigma, std::move(f));
                    if (p.requires_alpha_choke) {
                        f = SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_cm(p.choke_cm)), std::move(f));
                        f = SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_cm(p.color_cm)), std::move(f));
                    }
                    sk_sp<SkImageFilter> src;
                    if (p.is_inner) { f = SkImageFilters::Blend(SkBlendMode::kDstIn, std::move(f)); std::swap(src, f); }
                    n->setImageFilter(SkImageFilters::Merge(std::move(f), std::move(src)));
                });
            break;
        }
        case 7: {  // ColorOverlay
            struct S { ColorValue c; ScalarValue op = 100; };
            fn = make_adapter(*fBuilder, sksg::ExternalImageFilter::Make(), S{},
                [&](auto& a, S& s) { a.bind(*fBuilder, (*jstyle)["c"], s.c); a.bind(*fBuilder, (*jstyle)["so"], s.op); },
                [](auto& n, const S& s) {
                    const auto c = static_cast<SkColor4f>(s.c); float cm[20];
                    skia_rs_skottie_effects_color_overlay(c.fR, c.fG, c.fB, c.fA, s.op, cm);
                    n->setImageFilter(SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_cm(cm)), nullptr));
                });
            break;
        }
        default:
            fBuilder->log(Logger::Level::kWarning, jstyle, "Unsupported layer style.");
            continue;
        }
        layer = sksg::ImageFilterEffect::Make(std::move(layer), std::move(fn));
    }
#endif
    return layer;
}

}  // namespace skottie::internal
