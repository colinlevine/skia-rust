/*
 * Safe Rust bridge for all 23 source files in modules/sksg/src/
 * (Phase 5.13 `skia-rs-sksg`, modules/sksg:sksg):
 *
 *   SkSGClipEffect.cpp
 *   SkSGColorFilter.cpp
 *   SkSGDraw.cpp
 *   SkSGEffectNode.cpp
 *   SkSGGeometryEffect.cpp
 *   SkSGGeometryNode.cpp
 *   SkSGGradient.cpp
 *   SkSGGroup.cpp
 *   SkSGImage.cpp
 *   SkSGInvalidationController.cpp
 *   SkSGMaskEffect.cpp
 *   SkSGMerge.cpp
 *   SkSGNode.cpp
 *   SkSGOpacityEffect.cpp
 *   SkSGPaint.cpp
 *   SkSGPath.cpp
 *   SkSGPlane.cpp
 *   SkSGRect.cpp
 *   SkSGRenderEffect.cpp
 *   SkSGRenderNode.cpp
 *   SkSGScene.cpp
 *   SkSGText.cpp
 *   SkSGTransform.cpp
 *
 * All SkSG invalidation/revalidation flag state transitions, dirty-rect tracking,
 * RenderContext isolation/opacity/shader/mask matrix planning, Group overlap
 * detection, Clip/Mask/Opacity/ColorFilter logic, Gradient stop clamping,
 * Merge mode->PathOp mapping, Dash/Offset/Text/Image/Transform calculations
 * execute in safe `#![forbid(unsafe_code)]` Rust (`skia-rs-sksg`).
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

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkFont.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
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
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

namespace {

struct SkiaRsSksgRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsSksgPoint {
    float x;
    float y;
};

struct SkiaRsSksgMatrix3 {
    float m[9];
};

struct SkiaRsSksgMatrix44 {
    float m[16];
};

struct SkiaRsSksgColor4f {
    float r;
    float g;
    float b;
    float a;
};

struct SkiaRsSksgColorStop {
    float position;
    SkiaRsSksgColor4f color;
};

struct SkiaRsSksgInvalidateStep {
    bool propagate;
    bool next_damage_bubbling;
    uint32_t new_flags;
};

struct SkiaRsSksgRevalidateBegin {
    bool should_revalidate;
    bool generate_damage;
    bool suppress_child_ic;
};

struct SkiaRsSksgRevalidateFinish {
    uint32_t new_flags;
    bool emit_prev_bounds;
    bool emit_new_bounds;
};

struct SkiaRsSksgPaintModulationPlan {
    uint8_t new_alpha;
    bool apply_shader;
    SkiaRsSksgMatrix3 shader_local_matrix;
    bool apply_mask_shader_blend;
    SkiaRsSksgMatrix3 mask_local_matrix;
};

struct SkiaRsSksgIsolationPlan {
    bool do_save_layer;
    bool capture_mask_shader;
    SkiaRsSksgMatrix3 mask_local_matrix;
};

struct SkiaRsSksgGroupRevalidateState {
    SkiaRsSksgRect bounds;
    bool requires_isolation;
    size_t count;
};

struct SkiaRsSksgClipRevalidateResult {
    SkiaRsSksgRect bounds;
    bool noop;
};

struct SkiaRsSksgOffsetPlan {
    bool apply;
    float stroke_width;
    uint32_t path_op;
};

extern "C" {

bool skia_rs_sksg_inval_rect_update(SkiaRsSksgRect r,
                                    const SkiaRsSksgMatrix3* ctm,
                                    SkiaRsSksgRect* bounds,
                                    SkiaRsSksgRect* out_mapped);

uint32_t skia_rs_sksg_node_initial_flags();
SkiaRsSksgRect skia_rs_sksg_node_initial_bounds();
SkiaRsSksgInvalidateStep skia_rs_sksg_node_step_invalidate(uint32_t cur_flags,
                                                           uint32_t inval_traits,
                                                           bool damage_bubbling);
SkiaRsSksgRevalidateBegin skia_rs_sksg_node_begin_revalidate(uint32_t cur_flags,
                                                             uint32_t inval_traits,
                                                             bool has_ic);
SkiaRsSksgRevalidateFinish skia_rs_sksg_node_finish_revalidate(uint32_t cur_flags,
                                                               bool generate_damage,
                                                               SkiaRsSksgRect prev_bounds,
                                                               SkiaRsSksgRect new_bounds);

bool skia_rs_sksg_render_is_visible(uint8_t node_flags);
bool skia_rs_sksg_render_set_visible(uint8_t node_flags, bool visible, uint8_t* out_flags);
bool skia_rs_sksg_render_should_render(uint8_t node_flags, SkiaRsSksgRect bounds);
bool skia_rs_sksg_render_should_hit_test(SkiaRsSksgRect bounds, SkiaRsSksgPoint p);

bool skia_rs_sksg_ctx_requires_isolation(float opacity,
                                         bool has_color_filter,
                                         bool has_mask_shader,
                                         bool has_blender);
float skia_rs_sksg_ctx_modulate_opacity(float cur_opacity, float opacity);
bool skia_rs_sksg_ctx_mask_relative_matrix(const SkiaRsSksgMatrix3* mask_ctm,
                                           const SkiaRsSksgMatrix3* ctm,
                                           SkiaRsSksgMatrix3* out_rel);
SkiaRsSksgPaintModulationPlan skia_rs_sksg_ctx_plan_paint_modulation(
        uint8_t paint_alpha,
        float opacity,
        bool has_shader,
        const SkiaRsSksgMatrix3* shader_ctm,
        bool has_mask_shader,
        const SkiaRsSksgMatrix3* mask_ctm,
        const SkiaRsSksgMatrix3* ctm,
        bool is_layer_paint);
SkiaRsSksgIsolationPlan skia_rs_sksg_ctx_plan_set_isolation(bool isolation,
                                                            float opacity,
                                                            bool has_color_filter,
                                                            bool has_mask_shader,
                                                            bool has_blender,
                                                            const SkiaRsSksgMatrix3* mask_ctm,
                                                            const SkiaRsSksgMatrix3* ctm);

bool skia_rs_sksg_draw_should_skip(bool nothing_to_draw, bool is_stroke_style, float stroke_width);

SkiaRsSksgGroupRevalidateState skia_rs_sksg_group_state_init();
void skia_rs_sksg_group_state_add_child(SkiaRsSksgGroupRevalidateState* state,
                                        SkiaRsSksgRect child_bounds);

SkiaRsSksgClipRevalidateResult skia_rs_sksg_clip_revalidate(SkiaRsSksgRect clip_bounds,
                                                            SkiaRsSksgRect child_bounds,
                                                            bool force_clip,
                                                            bool clip_contains_child);

bool skia_rs_sksg_mask_is_inverted(uint32_t mode);
bool skia_rs_sksg_mask_is_luma(uint32_t mode);
bool skia_rs_sksg_mask_hit_test_passes(uint32_t mode, bool mask_node_hit);
SkiaRsSksgRect skia_rs_sksg_mask_revalidate_bounds(uint32_t mode,
                                                   SkiaRsSksgRect mask_bounds,
                                                   SkiaRsSksgRect child_bounds);

uint32_t skia_rs_sksg_opacity_render_action(float opacity);
bool skia_rs_sksg_opacity_is_active(float opacity);

uint32_t skia_rs_sksg_gradient_cf_kind(size_t color_count, float weight);
void skia_rs_sksg_gradient_cf_2color_matrix(uint32_t c0, uint32_t c1, float* out_matrix20);
void skia_rs_sksg_gradient_cf_ncolor_tables(const uint32_t* colors,
                                            size_t count,
                                            uint8_t* out_r,
                                            uint8_t* out_g,
                                            uint8_t* out_b,
                                            float* out_lum_matrix20);

uint8_t skia_rs_sksg_paint_compute_alpha(uint8_t base_alpha, float opacity);
size_t skia_rs_sksg_gradient_normalize_stops(const SkiaRsSksgColorStop* stops,
                                             size_t count,
                                             SkiaRsSksgColor4f* out_colors,
                                             float* out_positions);
bool skia_rs_sksg_radial_use_simple(SkiaRsSksgPoint start_center,
                                    SkiaRsSksgPoint end_center,
                                    float start_radius);

bool skia_rs_sksg_geometry_bounds_contains(SkiaRsSksgRect bounds, SkiaRsSksgPoint p);
SkiaRsSksgRect skia_rs_sksg_path_revalidate_bounds(uint32_t fill_type,
                                                   SkiaRsSksgRect tight_bounds);
SkiaRsSksgRect skia_rs_sksg_plane_bounds();
uint32_t skia_rs_sksg_merge_mode_to_path_op(uint32_t mode);
size_t skia_rs_sksg_dash_normalized_len(size_t len);
size_t skia_rs_sksg_dash_normalize_intervals(const float* intervals, size_t len, float* out);
SkiaRsSksgOffsetPlan skia_rs_sksg_offset_plan(float offset, float min_scale);
SkiaRsSksgPoint skia_rs_sksg_text_aligned_position(SkiaRsSksgPoint pos,
                                                   float advance,
                                                   uint32_t align);
SkiaRsSksgRect skia_rs_sksg_text_revalidate_bounds(SkiaRsSksgPoint pos,
                                                   SkiaRsSksgRect blob_bounds,
                                                   uint32_t align);
SkiaRsSksgRect skia_rs_sksg_image_bounds(bool has_image,
                                         int32_t left,
                                         int32_t top,
                                         int32_t right,
                                         int32_t bottom);

bool skia_rs_sksg_transform_concat_is_44(bool a_is_44, bool b_is_44);
void skia_rs_sksg_transform_concat_m33(const SkiaRsSksgMatrix3* a,
                                       const SkiaRsSksgMatrix3* b,
                                       SkiaRsSksgMatrix3* out);
void skia_rs_sksg_transform_concat_m44(const SkiaRsSksgMatrix44* a,
                                       const SkiaRsSksgMatrix44* b,
                                       SkiaRsSksgMatrix44* out);
void skia_rs_sksg_transform_invert_m33(const SkiaRsSksgMatrix3* m, SkiaRsSksgMatrix3* out);
void skia_rs_sksg_transform_invert_m44(const SkiaRsSksgMatrix44* m, SkiaRsSksgMatrix44* out);
void skia_rs_sksg_transform_m33_to_m44(const SkiaRsSksgMatrix3* m, SkiaRsSksgMatrix44* out);
void skia_rs_sksg_transform_m44_to_m33(const SkiaRsSksgMatrix44* m, SkiaRsSksgMatrix3* out);
SkiaRsSksgRect skia_rs_sksg_transform_effect_map_bounds(const SkiaRsSksgMatrix3* local,
                                                        SkiaRsSksgRect child_bounds);
SkiaRsSksgPoint skia_rs_sksg_transform_effect_map_hit_point(const SkiaRsSksgMatrix44* m44,
                                                            SkiaRsSksgPoint p);

}  // extern "C"

inline SkiaRsSksgRect to_rs_rect(const SkRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkRect from_rs_rect(SkiaRsSksgRect r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkiaRsSksgPoint to_rs_point(const SkPoint& p) {
    return {p.fX, p.fY};
}

inline SkPoint from_rs_point(SkiaRsSksgPoint p) {
    return SkPoint::Make(p.x, p.y);
}

inline SkiaRsSksgMatrix3 to_rs_m3(const SkMatrix& m) {
    SkiaRsSksgMatrix3 out{};
    m.get9(out.m);
    return out;
}

inline SkMatrix from_rs_m3(const SkiaRsSksgMatrix3& m) {
    SkMatrix out;
    out.set9(m.m);
    return out;
}

inline SkiaRsSksgMatrix44 to_rs_m44(const SkM44& m) {
    SkiaRsSksgMatrix44 out{};
    m.getColMajor(out.m);
    return out;
}

inline SkM44 from_rs_m44(const SkiaRsSksgMatrix44& m) {
    return SkM44::ColMajor(m.m);
}

}  // namespace

namespace sksg {

// ============================================================================
// SkSGInvalidationController.cpp
// ============================================================================

InvalidationController::InvalidationController() : fBounds(SkRect::MakeEmpty()) {}

void InvalidationController::inval(const SkRect& r, const SkMatrix& ctm) {
    const SkiaRsSksgMatrix3 rs_ctm = to_rs_m3(ctm);
    SkiaRsSksgRect rs_bounds = to_rs_rect(fBounds);
    SkiaRsSksgRect rs_mapped{};
    if (skia_rs_sksg_inval_rect_update(to_rs_rect(r), &rs_ctm, &rs_bounds, &rs_mapped)) {
        fRects.push_back(from_rs_rect(rs_mapped));
        fBounds = from_rs_rect(rs_bounds);
    }
}

void InvalidationController::reset() {
    fRects.clear();
    fBounds.setEmpty();
}

// ============================================================================
// SkSGNode.cpp
// ============================================================================

class Node::ScopedFlag {
public:
    ScopedFlag(Node* node, uint32_t flag)
        : fNode(node)
        , fFlag(flag)
        , fWasSet(node->fFlags & flag) {
        node->fFlags |= flag;
    }
    ~ScopedFlag() {
        if (!fWasSet) {
            fNode->fFlags &= ~fFlag;
        }
    }

    bool wasSet() const { return fWasSet; }

private:
    Node*    fNode;
    uint32_t fFlag;
    bool     fWasSet;
};

Node::Node(uint32_t invalTraits)
    : fInvalObserver(nullptr)
    , fBounds(from_rs_rect(skia_rs_sksg_node_initial_bounds()))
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
        if (!node->fInvalObserver) {
            node->fInvalObserver = this;
            return;
        }

        auto observers = new std::vector<Node*>();
        observers->reserve(2);
        observers->push_back(node->fInvalObserver);

        node->fInvalObserverArray = observers;
        node->fFlags |= kObserverArray_Flag;
    }

    // No duplicate observers.
    SkASSERT(std::find(node->fInvalObserverArray->begin(),
                       node->fInvalObserverArray->end(), this) ==
             node->fInvalObserverArray->end());

    node->fInvalObserverArray->push_back(this);
}

void Node::unobserveInval(const sk_sp<Node>& node) {
    SkASSERT(node);
    if (!(node->fFlags & kObserverArray_Flag)) {
        SkASSERT(node->fInvalObserver == this);
        node->fInvalObserver = nullptr;
        return;
    }

    SkDEBUGCODE(const auto origSize = node->fInvalObserverArray->size());
    node->fInvalObserverArray->erase(std::remove(node->fInvalObserverArray->begin(),
                                                 node->fInvalObserverArray->end(), this),
                                     node->fInvalObserverArray->end());
    SkASSERT(node->fInvalObserverArray->size() == origSize - 1);
}

template <typename Func>
void Node::forEachInvalObserver(Func&& func) const {
    if (fFlags & kObserverArray_Flag) {
        for (const auto& parent : *fInvalObserverArray) {
            func(parent);
        }
        return;
    }

    if (fInvalObserver) {
        func(fInvalObserver);
    }
}

void Node::invalidate(bool damageBubbling) {
    const auto step = skia_rs_sksg_node_step_invalidate(fFlags, fInvalTraits, damageBubbling);
    if (!step.propagate) {
        return;
    }

    ScopedFlag traversal_guard(this, kInTraversal_Flag);
    if (traversal_guard.wasSet()) {
        return;
    }

    fFlags = step.new_flags | kInTraversal_Flag;

    forEachInvalObserver([&](Node* observer) {
        observer->invalidate(step.next_damage_bubbling);
    });
}

const SkRect& Node::revalidate(InvalidationController* ic, const SkMatrix& ctm) {
    const auto begin = skia_rs_sksg_node_begin_revalidate(fFlags, fInvalTraits, ic != nullptr);
    if (!begin.should_revalidate) {
        return fBounds;
    }

    ScopedFlag traversal_guard(this, kInTraversal_Flag);
    if (traversal_guard.wasSet()) {
        return fBounds;
    }

    const SkRect prev_bounds = fBounds;
    if (!begin.generate_damage) {
        fBounds = this->onRevalidate(ic, ctm);
    } else {
        auto* ic_override = begin.suppress_child_ic ? nullptr : ic;
        fBounds = this->onRevalidate(ic_override, ctm);
    }

    const auto finish = skia_rs_sksg_node_finish_revalidate(
            fFlags, begin.generate_damage, to_rs_rect(prev_bounds), to_rs_rect(fBounds));
    if (ic) {
        if (finish.emit_prev_bounds) {
            ic->inval(prev_bounds, ctm);
        }
        if (finish.emit_new_bounds) {
            ic->inval(fBounds, ctm);
        }
    }

    fFlags = finish.new_flags;

    return fBounds;
}

// ============================================================================
// SkSGRenderNode.cpp
// ============================================================================

RenderNode::RenderNode(uint32_t inval_traits) : INHERITED(inval_traits) {}

bool RenderNode::isVisible() const {
    return skia_rs_sksg_render_is_visible(static_cast<uint8_t>(fNodeFlags));
}

void RenderNode::setVisible(bool v) {
    uint8_t next_flags = 0;
    if (!skia_rs_sksg_render_set_visible(static_cast<uint8_t>(fNodeFlags), v, &next_flags)) {
        return;
    }

    this->invalidate();
    fNodeFlags = next_flags;
}

void RenderNode::render(SkCanvas* canvas, const RenderContext* ctx) const {
    SkASSERT(!this->hasInval());
    if (skia_rs_sksg_render_should_render(static_cast<uint8_t>(fNodeFlags),
                                          to_rs_rect(this->bounds()))) {
        this->onRender(canvas, ctx);
    }
    SkASSERT(!this->hasInval());
}

const RenderNode* RenderNode::nodeAt(const SkPoint& p) const {
    return skia_rs_sksg_render_should_hit_test(to_rs_rect(this->bounds()), to_rs_point(p))
        ? this->onNodeAt(p)
        : nullptr;
}

bool RenderNode::RenderContext::requiresIsolation() const {
    return skia_rs_sksg_ctx_requires_isolation(
            fOpacity,
            fColorFilter != nullptr,
            fMaskShader != nullptr,
            fBlender != nullptr);
}

void RenderNode::RenderContext::modulatePaint(const SkMatrix& ctm, SkPaint* paint,
                                              bool is_layer_paint) const {
    const SkiaRsSksgMatrix3 rs_shader_ctm = to_rs_m3(fShaderCTM);
    const SkiaRsSksgMatrix3 rs_mask_ctm = to_rs_m3(fMaskCTM);
    const SkiaRsSksgMatrix3 rs_ctm = to_rs_m3(ctm);

    const auto plan = skia_rs_sksg_ctx_plan_paint_modulation(
            paint->getAlpha(),
            fOpacity,
            fShader != nullptr,
            &rs_shader_ctm,
            fMaskShader != nullptr,
            &rs_mask_ctm,
            &rs_ctm,
            is_layer_paint);

    paint->setAlpha(plan.new_alpha);
    paint->setColorFilter(SkColorFilters::Compose(fColorFilter, paint->refColorFilter()));
    if (plan.apply_shader) {
        paint->setShader(fShader->makeWithLocalMatrix(from_rs_m3(plan.shader_local_matrix)));
    }
    if (fBlender) {
        paint->setBlender(fBlender);
    }

    if (plan.apply_mask_shader_blend) {
        paint->setShader(SkShaders::Blend(
                SkBlendMode::kSrcIn,
                fMaskShader->makeWithLocalMatrix(from_rs_m3(plan.mask_local_matrix)),
                paint->refShader()));
    }
}

RenderNode::ScopedRenderContext::ScopedRenderContext(SkCanvas* canvas, const RenderContext* ctx)
    : fCanvas(canvas)
    , fCtx(ctx ? *ctx : RenderContext())
    , fRestoreCount(canvas->getSaveCount()) {}

RenderNode::ScopedRenderContext::~ScopedRenderContext() {
    if (fRestoreCount >= 0) {
        if (fMaskShader) {
            SkPaint mask_paint;
            mask_paint.setBlendMode(SkBlendMode::kDstIn);
            mask_paint.setShader(std::move(fMaskShader));
            fCanvas->drawPaint(mask_paint);
        }
        fCanvas->restoreToCount(fRestoreCount);
    }
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::modulateOpacity(float opacity) {
    SkASSERT(opacity >= 0 && opacity <= 1);
    fCtx.fOpacity = skia_rs_sksg_ctx_modulate_opacity(fCtx.fOpacity, opacity);
    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::modulateColorFilter(sk_sp<SkColorFilter> cf) {
    fCtx.fColorFilter = SkColorFilters::Compose(std::move(fCtx.fColorFilter), std::move(cf));
    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::modulateShader(sk_sp<SkShader> sh, const SkMatrix& shader_ctm) {
    // Topmost shader takes precedence.
    if (!fCtx.fShader) {
        fCtx.fShader = std::move(sh);
        fCtx.fShaderCTM = shader_ctm;
    }

    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::modulateMaskShader(sk_sp<SkShader> ms, const SkMatrix& ctm) {
    if (fCtx.fMaskShader) {
        if (ms) {
            const SkiaRsSksgMatrix3 rs_mask_ctm = to_rs_m3(fCtx.fMaskCTM);
            const SkiaRsSksgMatrix3 rs_ctm = to_rs_m3(ctm);
            SkiaRsSksgMatrix3 rs_rel{};
            if (skia_rs_sksg_ctx_mask_relative_matrix(&rs_mask_ctm, &rs_ctm, &rs_rel)) {
                fCtx.fMaskShader = SkShaders::Blend(
                        SkBlendMode::kSrcIn,
                        std::move(fCtx.fMaskShader),
                        ms->makeWithLocalMatrix(from_rs_m3(rs_rel)));
            }
        }
    } else {
        fCtx.fMaskShader = std::move(ms);
        fCtx.fMaskCTM = ctm;
    }

    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::modulateBlender(sk_sp<SkBlender> blender) {
    fCtx.fBlender = std::move(blender);
    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::setIsolation(const SkRect& bounds, const SkMatrix& ctm,
                                              bool isolation) {
    const SkiaRsSksgMatrix3 rs_mask_ctm = to_rs_m3(fCtx.fMaskCTM);
    const SkiaRsSksgMatrix3 rs_ctm = to_rs_m3(ctm);
    const auto plan = skia_rs_sksg_ctx_plan_set_isolation(
            isolation,
            fCtx.fOpacity,
            fCtx.fColorFilter != nullptr,
            fCtx.fMaskShader != nullptr,
            fCtx.fBlender != nullptr,
            &rs_mask_ctm,
            &rs_ctm);

    if (plan.do_save_layer) {
        SkPaint layer_paint;
        fCtx.modulatePaint(ctm, &layer_paint, /*is_layer_paint=*/true);
        fCanvas->saveLayer(bounds, &layer_paint);

        if (plan.capture_mask_shader) {
            fMaskShader = fCtx.fMaskShader->makeWithLocalMatrix(from_rs_m3(plan.mask_local_matrix));
        }

        // Reset only the props applied via isolation layers.
        fCtx.fColorFilter = nullptr;
        fCtx.fMaskShader  = nullptr;
        fCtx.fBlender     = nullptr;
        fCtx.fOpacity     = 1;
    }

    return std::move(*this);
}

RenderNode::ScopedRenderContext&&
RenderNode::ScopedRenderContext::setFilterIsolation(const SkRect& bounds, const SkMatrix& ctm,
                                                    sk_sp<SkImageFilter> filter) {
    if (filter) {
        SkPaint layer_paint;
        fCtx.modulatePaint(ctm, &layer_paint);
        if (layer_paint.getShader()) {
            filter = SkImageFilters::Blend(SkBlendMode::kSrcIn, std::move(filter),
                                           SkImageFilters::Shader(layer_paint.refShader()));
        }
        SkASSERT(!layer_paint.getImageFilter());
        layer_paint.setImageFilter(std::move(filter));
        fCanvas->saveLayer(bounds, &layer_paint);
        fCtx = RenderContext();
    }

    return std::move(*this);
}

CustomRenderNode::CustomRenderNode(std::vector<sk_sp<RenderNode>>&& children)
    : INHERITED(kOverrideDamage_Trait)
    , fChildren(std::move(children)) {
    for (const auto& child : fChildren) {
        this->observeInval(child);
    }
}

CustomRenderNode::~CustomRenderNode() {
    for (const auto& child : fChildren) {
        this->unobserveInval(child);
    }
}

bool CustomRenderNode::hasChildrenInval() const {
    for (const auto& child : fChildren) {
        if (NodePriv::HasInval(child)) {
            return true;
        }
    }

    return false;
}

// ============================================================================
// SkSGEffectNode.cpp
// ============================================================================

EffectNode::EffectNode(sk_sp<RenderNode> child, uint32_t inval_traits)
    : INHERITED(inval_traits)
    , fChild(std::move(child)) {
    this->observeInval(fChild);
}

EffectNode::~EffectNode() {
    this->unobserveInval(fChild);
}

void EffectNode::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    fChild->render(canvas, ctx);
}

const RenderNode* EffectNode::onNodeAt(const SkPoint& p) const {
    return fChild->nodeAt(p);
}

SkRect EffectNode::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    return fChild->revalidate(ic, ctm);
}

// ============================================================================
// SkSGScene.cpp
// ============================================================================

std::unique_ptr<Scene> Scene::Make(sk_sp<RenderNode> root) {
    return root ? std::unique_ptr<Scene>(new Scene(std::move(root))) : nullptr;
}

Scene::Scene(sk_sp<RenderNode> root) : fRoot(std::move(root)) {}

Scene::~Scene() = default;

void Scene::render(SkCanvas* canvas) const {
    fRoot->render(canvas);
}

void Scene::revalidate(InvalidationController* ic) {
    fRoot->revalidate(ic, SkMatrix::I());
}

const RenderNode* Scene::nodeAt(const SkPoint& p) const {
    return fRoot->nodeAt(p);
}

// ============================================================================
// SkSGGroup.cpp
// ============================================================================

Group::Group() = default;

Group::Group(std::vector<sk_sp<RenderNode>> children)
    : fChildren(std::move(children)) {
    for (const auto& child : fChildren) {
        this->observeInval(child);
    }
}

Group::~Group() {
    for (const auto& child : fChildren) {
        this->unobserveInval(child);
    }
}

void Group::clear() {
    for (const auto& child : fChildren) {
        this->unobserveInval(child);
    }
    fChildren.clear();
}

void Group::addChild(sk_sp<RenderNode> node) {
    for (const auto& child : fChildren) {
        if (child == node) {
            return;
        }
    }

    this->observeInval(node);
    fChildren.push_back(std::move(node));

    this->invalidate();
}

void Group::removeChild(const sk_sp<RenderNode>& node) {
    SkDEBUGCODE(const auto origSize = fChildren.size());
    fChildren.erase(std::remove(fChildren.begin(), fChildren.end(), node), fChildren.end());
    SkASSERT(fChildren.size() == origSize - 1);

    this->unobserveInval(node);
    this->invalidate();
}

void Group::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx).setIsolation(
            this->bounds(), canvas->getTotalMatrix(), fRequiresIsolation);

    for (const auto& child : fChildren) {
        child->render(canvas, local_ctx);
    }
}

const RenderNode* Group::onNodeAt(const SkPoint& p) const {
    for (auto it = fChildren.crbegin(); it != fChildren.crend(); ++it) {
        if (const auto* node = (*it)->nodeAt(p)) {
            return node;
        }
    }

    return nullptr;
}

SkRect Group::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    auto state = skia_rs_sksg_group_state_init();
    for (const auto& child : fChildren) {
        const auto child_bounds = child->revalidate(ic, ctm);
        skia_rs_sksg_group_state_add_child(&state, to_rs_rect(child_bounds));
    }

    fRequiresIsolation = state.requires_isolation;
    return from_rs_rect(state.bounds);
}

// ============================================================================
// SkSGDraw.cpp
// ============================================================================

Draw::Draw(sk_sp<GeometryNode> geometry, sk_sp<PaintNode> paint)
    : fGeometry(std::move(geometry))
    , fPaint(std::move(paint)) {
    this->observeInval(fGeometry);
    this->observeInval(fPaint);
}

Draw::~Draw() {
    this->unobserveInval(fGeometry);
    this->unobserveInval(fPaint);
}

void Draw::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    auto paint = fPaint->makePaint();
    if (ctx) {
        ctx->modulatePaint(canvas->getTotalMatrix(), &paint);
    }

    const bool skipDraw = skia_rs_sksg_draw_should_skip(
            paint.nothingToDraw(),
            paint.getStyle() == SkPaint::kStroke_Style,
            paint.getStrokeWidth());

    if (!skipDraw) {
        fGeometry->draw(canvas, paint);
    }
}

const RenderNode* Draw::onNodeAt(const SkPoint& p) const {
    const auto paint = fPaint->makePaint();

    if (!paint.getAlpha()) {
        return nullptr;
    }

    if (paint.getStyle() == SkPaint::Style::kFill_Style && fGeometry->contains(p)) {
        return this;
    }

    SkPathBuilder stroke_path;
    if (!skpathutils::FillPathWithPaint(fGeometry->asPath(), paint, &stroke_path)) {
        return nullptr;
    }

    return stroke_path.detach().contains(p.x(), p.y()) ? this : nullptr;
}

SkRect Draw::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    auto bounds = fGeometry->revalidate(ic, ctm);
    fPaint->revalidate(ic, ctm);

    const auto paint = fPaint->makePaint();
    SkASSERT(paint.canComputeFastBounds());

    return paint.computeFastBounds(bounds, &bounds);
}

// ============================================================================
// SkSGClipEffect.cpp
// ============================================================================

ClipEffect::ClipEffect(sk_sp<RenderNode> child, sk_sp<GeometryNode> clip, bool aa, bool force_clip)
    : INHERITED(std::move(child))
    , fClipNode(std::move(clip))
    , fAntiAlias(aa)
    , fForceClip(force_clip) {
    this->observeInval(fClipNode);
}

ClipEffect::~ClipEffect() {
    this->unobserveInval(fClipNode);
}

void ClipEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(canvas, !fNoop);
    if (!fNoop) {
        fClipNode->clip(canvas, fAntiAlias);
    }

    this->INHERITED::onRender(canvas, ctx);
}

const RenderNode* ClipEffect::onNodeAt(const SkPoint& p) const {
    return fClipNode->contains(p) ? this->INHERITED::onNodeAt(p) : nullptr;
}

SkRect ClipEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    const auto clipBounds = fClipNode->revalidate(ic, ctm);
    const auto childBounds = this->INHERITED::onRevalidate(ic, ctm);

    const bool containsChild =
            !fForceClip && fClipNode->asPath().conservativelyContainsRect(childBounds);
    const auto result = skia_rs_sksg_clip_revalidate(
            to_rs_rect(clipBounds), to_rs_rect(childBounds), fForceClip, containsChild);

    fNoop = result.noop;
    return from_rs_rect(result.bounds);
}

// ============================================================================
// SkSGMaskEffect.cpp
// ============================================================================

MaskEffect::MaskEffect(sk_sp<RenderNode> child, sk_sp<RenderNode> mask, Mode mode)
    : INHERITED(std::move(child))
    , fMaskNode(std::move(mask))
    , fMaskMode(mode) {
    this->observeInval(fMaskNode);
}

MaskEffect::~MaskEffect() {
    this->unobserveInval(fMaskNode);
}

void MaskEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(canvas, false);
    const uint32_t mode = static_cast<uint32_t>(fMaskMode);

    {
        SkPaint mask_layer_paint;
        if (ctx) {
            ctx->modulatePaint(canvas->getTotalMatrix(), &mask_layer_paint);
        }

        RenderContext mask_render_context;
        if (skia_rs_sksg_mask_is_luma(mode)) {
            mask_render_context.fColorFilter = SkLumaColorFilter::Make();
        }

        canvas->saveLayer(this->bounds(), &mask_layer_paint);
        fMaskNode->render(canvas, &mask_render_context);

        {
            SkPaint content_layer_paint;
            content_layer_paint.setBlendMode(skia_rs_sksg_mask_is_inverted(mode)
                                                     ? SkBlendMode::kSrcOut
                                                     : SkBlendMode::kSrcIn);
            canvas->saveLayer(this->bounds(), &content_layer_paint);

            this->INHERITED::onRender(canvas, nullptr);
        }
    }
}

const RenderNode* MaskEffect::onNodeAt(const SkPoint& p) const {
    const bool mask_hit = skia_rs_sksg_mask_hit_test_passes(
            static_cast<uint32_t>(fMaskMode), SkToBool(fMaskNode->nodeAt(p)));

    if (!mask_hit) {
        return nullptr;
    }

    return this->INHERITED::onNodeAt(p);
}

SkRect MaskEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    const auto maskBounds = fMaskNode->revalidate(ic, ctm);
    const auto childBounds = this->INHERITED::onRevalidate(ic, ctm);

    return from_rs_rect(skia_rs_sksg_mask_revalidate_bounds(
            static_cast<uint32_t>(fMaskMode), to_rs_rect(maskBounds), to_rs_rect(childBounds)));
}

// ============================================================================
// SkSGOpacityEffect.cpp
// ============================================================================

OpacityEffect::OpacityEffect(sk_sp<RenderNode> child, float opacity)
    : INHERITED(std::move(child))
    , fOpacity(opacity) {}

void OpacityEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    switch (skia_rs_sksg_opacity_render_action(fOpacity)) {
        case 0:  // Skip
            return;
        case 1:  // Passthrough
            this->INHERITED::onRender(canvas, ctx);
            return;
        default: {  // Modulate
            const auto local_context = ScopedRenderContext(canvas, ctx).modulateOpacity(fOpacity);
            this->INHERITED::onRender(canvas, local_context);
            return;
        }
    }
}

const RenderNode* OpacityEffect::onNodeAt(const SkPoint& p) const {
    return skia_rs_sksg_opacity_is_active(fOpacity) ? this->INHERITED::onNodeAt(p) : nullptr;
}

SkRect OpacityEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    return skia_rs_sksg_opacity_is_active(fOpacity)
        ? this->INHERITED::onRevalidate(ic, ctm)
        : SkRect::MakeEmpty();
}

// ============================================================================
// SkSGColorFilter.cpp
// ============================================================================

ColorFilter::ColorFilter(sk_sp<RenderNode> child)
    : INHERITED(std::move(child)) {}

void ColorFilter::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx).modulateColorFilter(fColorFilter);

    this->INHERITED::onRender(canvas, local_ctx);
}

const RenderNode* ColorFilter::onNodeAt(const SkPoint& p) const {
    return this->INHERITED::onNodeAt(p);
}

SkRect ColorFilter::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    fColorFilter = this->onRevalidateFilter();

    return this->INHERITED::onRevalidate(ic, ctm);
}

sk_sp<ExternalColorFilter> ExternalColorFilter::Make(sk_sp<RenderNode> child) {
    return child ? sk_sp<ExternalColorFilter>(new ExternalColorFilter(std::move(child)))
                 : nullptr;
}

ExternalColorFilter::ExternalColorFilter(sk_sp<RenderNode> child) : INHERITED(std::move(child)) {}

ExternalColorFilter::~ExternalColorFilter() = default;

void ExternalColorFilter::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    auto local_ctx = ScopedRenderContext(canvas, ctx).modulateColorFilter(fColorFilter);

    if (fCoverage == Coverage::kBoundingBox) {
        canvas->save();
        canvas->clipRect(this->bounds(), /*doAntiAlias=*/true);
        local_ctx.setIsolation(this->bounds(), canvas->getTotalMatrix(), /*do_isolate=*/true);
    }

    this->INHERITED::onRender(canvas, local_ctx);
}

sk_sp<ModeColorFilter> ModeColorFilter::Make(sk_sp<RenderNode> child, sk_sp<Color> color,
                                             SkBlendMode mode) {
    return (child && color) ? sk_sp<ModeColorFilter>(new ModeColorFilter(std::move(child),
                                                                         std::move(color), mode))
                            : nullptr;
}

ModeColorFilter::ModeColorFilter(sk_sp<RenderNode> child, sk_sp<Color> color, SkBlendMode mode)
    : INHERITED(std::move(child))
    , fColor(std::move(color))
    , fMode(mode) {
    this->observeInval(fColor);
}

ModeColorFilter::~ModeColorFilter() {
    this->unobserveInval(fColor);
}

sk_sp<SkColorFilter> ModeColorFilter::onRevalidateFilter() {
    fColor->revalidate(nullptr, SkMatrix::I());
    return SkColorFilters::Blend(fColor->getColor(), fMode);
}

sk_sp<GradientColorFilter> GradientColorFilter::Make(sk_sp<RenderNode> child,
                                                     sk_sp<Color> c0, sk_sp<Color> c1) {
    return Make(std::move(child), {std::move(c0), std::move(c1)});
}

sk_sp<GradientColorFilter> GradientColorFilter::Make(sk_sp<RenderNode> child,
                                                     std::vector<sk_sp<Color>> colors) {
    return (child && colors.size() > 1)
        ? sk_sp<GradientColorFilter>(new GradientColorFilter(std::move(child), std::move(colors)))
        : nullptr;
}

GradientColorFilter::GradientColorFilter(sk_sp<RenderNode> child, std::vector<sk_sp<Color>> colors)
    : INHERITED(std::move(child))
    , fColors(std::move(colors)) {
    for (const auto& color : fColors) {
        this->observeInval(color);
    }
}

GradientColorFilter::~GradientColorFilter() {
    for (const auto& color : fColors) {
        this->unobserveInval(color);
    }
}

sk_sp<SkColorFilter> GradientColorFilter::onRevalidateFilter() {
    for (const auto& color : fColors) {
        color->revalidate(nullptr, SkMatrix::I());
    }

    const uint32_t kind = skia_rs_sksg_gradient_cf_kind(fColors.size(), fWeight);
    if (kind == 0) {
        return nullptr;
    }

    sk_sp<SkColorFilter> gradientCF;
    if (kind == 1) {
        float tint_matrix[20];
        skia_rs_sksg_gradient_cf_2color_matrix(
                fColors[0]->getColor(), fColors[1]->getColor(), tint_matrix);
        gradientCF = SkColorFilters::Matrix(tint_matrix);
    } else {
        std::vector<uint32_t> raw_colors;
        raw_colors.reserve(fColors.size());
        for (const auto& c : fColors) {
            raw_colors.push_back(c->getColor());
        }
        uint8_t rTable[256], gTable[256], bTable[256];
        float lum_matrix[20];
        skia_rs_sksg_gradient_cf_ncolor_tables(
                raw_colors.data(), raw_colors.size(), rTable, gTable, bTable, lum_matrix);
        gradientCF = SkColorFilters::TableARGB(nullptr, rTable, gTable, bTable)
                             ->makeComposed(SkColorFilters::Matrix(lum_matrix));
    }

    return SkColorFilters::Lerp(fWeight, nullptr, std::move(gradientCF));
}

// ============================================================================
// SkSGRenderEffect.cpp
// ============================================================================

sk_sp<MaskShaderEffect> MaskShaderEffect::Make(sk_sp<RenderNode> child, sk_sp<SkShader> sh) {
    return child ? sk_sp<MaskShaderEffect>(new MaskShaderEffect(std::move(child), std::move(sh)))
                 : nullptr;
}

MaskShaderEffect::MaskShaderEffect(sk_sp<RenderNode> child, sk_sp<SkShader> sh)
    : INHERITED(std::move(child))
    , fShader(std::move(sh)) {}

void MaskShaderEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx)
            .modulateMaskShader(fShader, canvas->getTotalMatrix());

    this->INHERITED::onRender(canvas, local_ctx);
}

sk_sp<ShaderEffect> ShaderEffect::Make(sk_sp<RenderNode> child, sk_sp<Shader> shader) {
    return child ? sk_sp<ShaderEffect>(new ShaderEffect(std::move(child), std::move(shader)))
                 : nullptr;
}

ShaderEffect::ShaderEffect(sk_sp<RenderNode> child, sk_sp<Shader> shader)
    : INHERITED(std::move(child))
    , fShader(std::move(shader)) {
    if (fShader) {
        this->observeInval(fShader);
    }
}

ShaderEffect::~ShaderEffect() {
    if (fShader) {
        this->unobserveInval(fShader);
    }
}

void ShaderEffect::setShader(sk_sp<Shader> sh) {
    if (fShader) {
        this->unobserveInval(fShader);
    }

    fShader = std::move(sh);

    if (fShader) {
        this->observeInval(fShader);
    }
}

SkRect ShaderEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    if (fShader) {
        fShader->revalidate(ic, ctm);
    }

    return this->INHERITED::onRevalidate(ic, ctm);
}

void ShaderEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx)
            .modulateShader(fShader ? fShader->getShader() : nullptr, canvas->getTotalMatrix());

    this->INHERITED::onRender(canvas, local_ctx);
}

Shader::Shader() : INHERITED(kBubbleDamage_Trait) {}

Shader::~Shader() = default;

SkRect Shader::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    fShader = this->onRevalidateShader();
    return SkRect::MakeEmpty();
}

sk_sp<RenderNode> ImageFilterEffect::Make(sk_sp<RenderNode> child, sk_sp<ImageFilter> filter) {
    return filter ? sk_sp<RenderNode>(new ImageFilterEffect(std::move(child), std::move(filter)))
                  : child;
}

ImageFilterEffect::ImageFilterEffect(sk_sp<RenderNode> child, sk_sp<ImageFilter> filter)
    : INHERITED(std::move(child), kOverrideDamage_Trait)
    , fImageFilter(std::move(filter)) {
    this->observeInval(fImageFilter);
}

ImageFilterEffect::~ImageFilterEffect() {
    this->unobserveInval(fImageFilter);
}

SkRect ImageFilterEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    const auto content_bounds = this->INHERITED::onRevalidate(ic, ctm);

    if (fCropping == Cropping::kContent) {
        fImageFilter->setCropRect(content_bounds);
    } else {
        fImageFilter->setCropRect(std::nullopt);
    }

    fImageFilter->revalidate(ic, ctm);

    const auto& filter = fImageFilter->getFilter();
    return filter ? filter->computeFastBounds(content_bounds)
                  : content_bounds;
}

const RenderNode* ImageFilterEffect::onNodeAt(const SkPoint& p) const {
    SkASSERT(this->bounds().contains(p.x(), p.y()));
    return this;
}

void ImageFilterEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto filter_ctx =
        ScopedRenderContext(canvas, ctx).setFilterIsolation(this->getChild()->bounds(),
                                                            canvas->getTotalMatrix(),
                                                            fImageFilter->getFilter());
    this->INHERITED::onRender(canvas, filter_ctx);
}

ImageFilter::ImageFilter() : INHERITED(kBubbleDamage_Trait) {}

ImageFilter::~ImageFilter() = default;

SkRect ImageFilter::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    fFilter = this->onRevalidateFilter();
    return SkRect::MakeEmpty();
}

ExternalImageFilter::ExternalImageFilter() = default;
ExternalImageFilter::~ExternalImageFilter() = default;

sk_sp<DropShadowImageFilter> DropShadowImageFilter::Make() {
    return sk_sp<DropShadowImageFilter>(new DropShadowImageFilter());
}

DropShadowImageFilter::DropShadowImageFilter() : INHERITED() {}

DropShadowImageFilter::~DropShadowImageFilter() = default;

sk_sp<SkImageFilter> DropShadowImageFilter::onRevalidateFilter() {
    if (fMode == Mode::kShadowOnly) {
        return SkImageFilters::DropShadowOnly(fOffset.x(), fOffset.y(), fSigma.x(), fSigma.y(),
                                              fColor, nullptr, this->getCropRect());
    } else {
        return SkImageFilters::DropShadow(fOffset.x(), fOffset.y(), fSigma.x(), fSigma.y(),
                                          fColor, nullptr, this->getCropRect());
    }
}

sk_sp<BlurImageFilter> BlurImageFilter::Make() {
    return sk_sp<BlurImageFilter>(new BlurImageFilter());
}

BlurImageFilter::BlurImageFilter() : INHERITED() {}

BlurImageFilter::~BlurImageFilter() = default;

sk_sp<SkImageFilter> BlurImageFilter::onRevalidateFilter() {
    SkASSERT(fTileMode == SkTileMode::kDecal || this->getCropRect().has_value());
    return SkImageFilters::Blur(fSigma.x(), fSigma.y(), fTileMode, nullptr, this->getCropRect());
}

sk_sp<BlenderEffect> BlenderEffect::Make(sk_sp<RenderNode> child, sk_sp<SkBlender> blender) {
    return child ? sk_sp<BlenderEffect>(new BlenderEffect(std::move(child), std::move(blender)))
                 : nullptr;
}

BlenderEffect::BlenderEffect(sk_sp<RenderNode> child, sk_sp<SkBlender> blender)
    : INHERITED(std::move(child))
    , fBlender(std::move(blender)) {}

BlenderEffect::~BlenderEffect() = default;

void BlenderEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    const auto local_ctx = ScopedRenderContext(canvas, ctx).modulateBlender(fBlender);

    this->INHERITED::onRender(canvas, local_ctx);
}

const RenderNode* BlenderEffect::onNodeAt(const SkPoint& p) const {
    return this->INHERITED::onNodeAt(p);
}

sk_sp<LayerEffect> LayerEffect::Make(sk_sp<RenderNode> child, SkBlendMode mode) {
    return child ? sk_sp<LayerEffect>(new LayerEffect(std::move(child), mode))
                 : nullptr;
}

LayerEffect::LayerEffect(sk_sp<RenderNode> child, SkBlendMode mode)
    : INHERITED(std::move(child))
    , fMode(mode) {}

LayerEffect::~LayerEffect() = default;

void LayerEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(canvas, false);

    const auto local_ctx = ScopedRenderContext(canvas, ctx).setIsolation(
            this->bounds(), canvas->getTotalMatrix(), true);

    SkPaint layer_paint;
    if (ctx) {
        ctx->modulatePaint(canvas->getTotalMatrix(), &layer_paint);
    }
    layer_paint.setBlendMode(fMode);

    canvas->saveLayer(nullptr, &layer_paint);

    this->INHERITED::onRender(canvas, nullptr);
}

// ============================================================================
// SkSGPaint.cpp
// ============================================================================

PaintNode::PaintNode() : INHERITED(kBubbleDamage_Trait) {}

SkPaint PaintNode::makePaint() const {
    SkASSERT(!this->hasInval());

    SkPaint paint;

    paint.setAntiAlias(fAntiAlias);
    paint.setBlendMode(fBlendMode);
    paint.setStyle(fStyle);
    paint.setStrokeWidth(fStrokeWidth);
    paint.setStrokeMiter(fStrokeMiter);
    paint.setStrokeJoin(fStrokeJoin);
    paint.setStrokeCap(fStrokeCap);

    this->onApplyToPaint(&paint);

    paint.setAlpha(skia_rs_sksg_paint_compute_alpha(paint.getAlpha(), fOpacity));

    return paint;
}

sk_sp<Color> Color::Make(SkColor c) {
    return sk_sp<Color>(new Color(c));
}

Color::Color(SkColor c) : fColor(c) {}

SkRect Color::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    return SkRect::MakeEmpty();
}

void Color::onApplyToPaint(SkPaint* paint) const {
    paint->setColor(fColor);
}

sk_sp<ShaderPaint> ShaderPaint::Make(sk_sp<Shader> sh) {
    return sh ? sk_sp<ShaderPaint>(new ShaderPaint(std::move(sh)))
              : nullptr;
}

ShaderPaint::ShaderPaint(sk_sp<Shader> sh)
    : fShader(std::move(sh)) {
    this->observeInval(fShader);
}

ShaderPaint::~ShaderPaint() {
    this->unobserveInval(fShader);
}

SkRect ShaderPaint::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    return fShader->revalidate(ic, ctm);
}

void ShaderPaint::onApplyToPaint(SkPaint* paint) const {
    paint->setShader(fShader->getShader());
}

// ============================================================================
// SkSGGradient.cpp
// ============================================================================

sk_sp<SkShader> Gradient::onRevalidateShader() {
    if (fColorStops.empty()) {
        return nullptr;
    }

    std::vector<SkiaRsSksgColorStop> rs_stops;
    rs_stops.reserve(fColorStops.size());
    for (const auto& s : fColorStops) {
        rs_stops.push_back({s.fPosition, {s.fColor.fR, s.fColor.fG, s.fColor.fB, s.fColor.fA}});
    }

    std::vector<SkiaRsSksgColor4f> rs_colors(rs_stops.size());
    std::vector<SkScalar> positions(rs_stops.size());
    const size_t n = skia_rs_sksg_gradient_normalize_stops(
            rs_stops.data(), rs_stops.size(), rs_colors.data(), positions.data());
    if (n == 0) {
        return nullptr;
    }

    std::vector<SkColor4f> colors;
    colors.reserve(n);
    for (size_t i = 0; i < n; ++i) {
        colors.push_back({rs_colors[i].r, rs_colors[i].g, rs_colors[i].b, rs_colors[i].a});
    }
    positions.resize(n);

    return this->onMakeShader(colors, positions);
}

sk_sp<SkShader> LinearGradient::onMakeShader(const std::vector<SkColor4f>& colors,
                                             const std::vector<SkScalar>& positions) const {
    SkASSERT(colors.size() == positions.size());

    const SkPoint pts[] = {fStartPoint, fEndPoint};
    return SkShaders::LinearGradient(pts, {{colors, positions, this->getTileMode()}, {}});
}

sk_sp<SkShader> RadialGradient::onMakeShader(const std::vector<SkColor4f>& colors,
                                             const std::vector<SkScalar>& positions) const {
    SkASSERT(colors.size() == positions.size());
    SkGradient grad = {{colors, positions, this->getTileMode()}, {}};

    return skia_rs_sksg_radial_use_simple(
                   to_rs_point(fStartCenter), to_rs_point(fEndCenter), fStartRadius)
        ? SkShaders::RadialGradient(fEndCenter, fEndRadius, grad)
        : SkShaders::TwoPointConicalGradient(fStartCenter, fStartRadius, fEndCenter, fEndRadius,
                                             grad);
}

// ============================================================================
// SkSGGeometryNode.cpp
// ============================================================================

GeometryNode::GeometryNode() : INHERITED(kBubbleDamage_Trait) {}

void GeometryNode::clip(SkCanvas* canvas, bool aa) const {
    SkASSERT(!this->hasInval());
    this->onClip(canvas, aa);
}

void GeometryNode::draw(SkCanvas* canvas, const SkPaint& paint) const {
    SkASSERT(!this->hasInval());
    this->onDraw(canvas, paint);
}

bool GeometryNode::contains(const SkPoint& p) const {
    SkASSERT(!this->hasInval());
    return skia_rs_sksg_geometry_bounds_contains(to_rs_rect(this->bounds()), to_rs_point(p))
        ? this->onContains(p)
        : false;
}

SkPath GeometryNode::asPath() const {
    SkASSERT(!this->hasInval());
    return this->onAsPath();
}

// ============================================================================
// SkSGPath.cpp
// ============================================================================

Path::Path(const SkPath& path) : fPath(path) {}

void Path::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipPath(fPath, SkClipOp::kIntersect, antiAlias);
}

void Path::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawPath(fPath, paint);
}

bool Path::onContains(const SkPoint& p) const {
    return fPath.contains(p.x(), p.y());
}

SkRect Path::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    const auto ft = fPath.getFillType();
    const bool finite = (ft == SkPathFillType::kWinding || ft == SkPathFillType::kEvenOdd);
    const SkRect tight = finite ? fPath.computeTightBounds() : SkRect::MakeEmpty();
    return from_rs_rect(skia_rs_sksg_path_revalidate_bounds(
            static_cast<uint32_t>(ft), to_rs_rect(tight)));
}

SkPath Path::onAsPath() const {
    return fPath;
}

// ============================================================================
// SkSGPlane.cpp
// ============================================================================

Plane::Plane() = default;

void Plane::onClip(SkCanvas*, bool) const {}

void Plane::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawPaint(paint);
}

bool Plane::onContains(const SkPoint&) const { return true; }

SkRect Plane::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    return from_rs_rect(skia_rs_sksg_plane_bounds());
}

SkPath Plane::onAsPath() const {
    SkPath path;
    path.setFillType(SkPathFillType::kInverseWinding);
    return path;
}

// ============================================================================
// SkSGRect.cpp
// ============================================================================

Rect::Rect(const SkRect& rect) : fRect(rect) {}

void Rect::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipRect(fRect, SkClipOp::kIntersect, antiAlias);
}

void Rect::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawRect(fRect, paint);
}

bool Rect::onContains(const SkPoint& p) const {
    return fRect.contains(p.x(), p.y());
}

SkRect Rect::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    return fRect;
}

SkPath Rect::onAsPath() const {
    return SkPath::Rect(fRect, this->getDirection(), this->getInitialPointIndex());
}

RRect::RRect(const SkRRect& rr) : fRRect(rr) {}

void RRect::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipRRect(fRRect, SkClipOp::kIntersect, antiAlias);
}

void RRect::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawRRect(fRRect, paint);
}

bool RRect::onContains(const SkPoint& p) const {
    return fRRect.contains(p);
}

SkRect RRect::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkASSERT(this->hasInval());

    return fRRect.getBounds();
}

SkPath RRect::onAsPath() const {
    return SkPath::RRect(fRRect, this->getDirection(), this->getInitialPointIndex());
}

// ============================================================================
// SkSGMerge.cpp
// ============================================================================

Merge::Merge(std::vector<Rec>&& recs)
    : fRecs(std::move(recs)) {
    for (const auto& rec : fRecs) {
        this->observeInval(rec.fGeo);
    }
}

Merge::~Merge() {
    for (const auto& rec : fRecs) {
        this->unobserveInval(rec.fGeo);
    }
}

void Merge::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipPath(fMerged, SkClipOp::kIntersect, antiAlias);
}

void Merge::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawPath(fMerged, paint);
}

bool Merge::onContains(const SkPoint& p) const {
    return fMerged.contains(p.x(), p.y());
}

SkPath Merge::onAsPath() const {
    return fMerged;
}

SkRect Merge::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    SkOpBuilder builder;
    SkPathBuilder merger;

    bool in_builder = false;

    auto append = [&](const SkPath& path) {
        if (in_builder) {
            if (auto result = builder.resolve()) {
                merger = *result;
            }
            in_builder = false;
        }

        if (merger.isEmpty()) {
            merger = path;
        } else {
            merger.addPath(path);
        }
    };

    for (const auto& rec : fRecs) {
        rec.fGeo->revalidate(ic, ctm);

        if (rec.fMode == Mode::kMerge) {
            append(rec.fGeo->asPath());
            continue;
        }

        if (!in_builder) {
            builder.add(merger.detach(), kUnion_SkPathOp);
            in_builder = true;
        }

        const auto op = static_cast<SkPathOp>(
                skia_rs_sksg_merge_mode_to_path_op(static_cast<uint32_t>(rec.fMode)));
        builder.add(rec.fGeo->asPath(), op);
    }

    fMerged = in_builder
        ? builder.resolve().value_or(SkPath())
        : merger.detach();

    return fMerged.computeTightBounds();
}

// ============================================================================
// SkSGGeometryEffect.cpp
// ============================================================================

GeometryEffect::GeometryEffect(sk_sp<GeometryNode> child)
    : fChild(std::move(child)) {
    SkASSERT(fChild);

    this->observeInval(fChild);
}

GeometryEffect::~GeometryEffect() {
    this->unobserveInval(fChild);
}

void GeometryEffect::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipPath(fPath, SkClipOp::kIntersect, antiAlias);
}

void GeometryEffect::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    canvas->drawPath(fPath, paint);
}

bool GeometryEffect::onContains(const SkPoint& p) const {
    return fPath.contains(p.x(), p.y());
}

SkPath GeometryEffect::onAsPath() const {
    return fPath;
}

SkRect GeometryEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    fChild->revalidate(ic, ctm);
    fPath = this->onRevalidateEffect(fChild, ctm);

    return fPath.computeTightBounds();
}

SkPath TrimEffect::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix&) {
    SkPath path = child->asPath();

    if (const auto trim = SkTrimPathEffect::Make(fStart, fStop, fMode)) {
        SkStrokeRec rec(SkStrokeRec::kHairline_InitStyle);
        SkASSERT(!trim->needsCTM());
        SkPathBuilder builder;
        SkAssertResult(trim->filterPath(&builder, path, &rec, nullptr, SkMatrix::I()));
        return builder.detach();
    }

    return path;
}

GeometryTransform::GeometryTransform(sk_sp<GeometryNode> child, sk_sp<Transform> transform)
    : INHERITED(std::move(child))
    , fTransform(std::move(transform)) {
    SkASSERT(fTransform);
    this->observeInval(fTransform);
}

GeometryTransform::~GeometryTransform() {
    this->unobserveInval(fTransform);
}

SkPath GeometryTransform::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix&) {
    fTransform->revalidate(nullptr, SkMatrix::I());
    const auto m = TransformPriv::As<SkMatrix>(fTransform);

    return child->asPath().makeTransform(m);
}

SkPath FillTypeOverride::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix&) {
    SkPath path = child->asPath();
    path.setFillType(fFillType);

    return path;
}

SkPath DashEffect::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix&) {
    SkPath path = child->asPath();

    const size_t norm_len = skia_rs_sksg_dash_normalized_len(fIntervals.size());
    if (norm_len > 0) {
        skia_private::STArray<32, float, true> storage;
        storage.resize(norm_len);
        const size_t written = skia_rs_sksg_dash_normalize_intervals(
                fIntervals.data(), fIntervals.size(), storage.data());
        if (const auto dash_patheffect = SkDashPathEffect::Make({storage.data(), written}, fPhase)) {
            SkStrokeRec rec(SkStrokeRec::kHairline_InitStyle);
            SkASSERT(!dash_patheffect->needsCTM());
            SkPathBuilder builder;
            dash_patheffect->filterPath(&builder, path, &rec);
            return builder.detach();
        }
    }

    return path;
}

SkPath RoundEffect::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix&) {
    SkPath path = child->asPath();

    if (const auto round = SkCornerPathEffect::Make(fRadius)) {
        SkStrokeRec rec(SkStrokeRec::kHairline_InitStyle);
        SkASSERT(!round->needsCTM());
        SkPathBuilder builder;
        SkAssertResult(round->filterPath(&builder, path, &rec));
        return builder.detach();
    }

    return path;
}

SkPath OffsetEffect::onRevalidateEffect(const sk_sp<GeometryNode>& child, const SkMatrix& ctm) {
    SkPath path = child->asPath();

    const auto plan = skia_rs_sksg_offset_plan(fOffset, ctm.getMinScale());
    if (plan.apply) {
        SkPaint paint;
        paint.setStyle(SkPaint::kStroke_Style);
        paint.setStrokeWidth(plan.stroke_width);
        paint.setStrokeMiter(fMiterLimit);
        paint.setStrokeJoin(fJoin);

        SkPath fill_path = skpathutils::FillPathWithPaint(path, paint);
        if (auto result = Op(path, fill_path, static_cast<SkPathOp>(plan.path_op))) {
            path = *result;
        }
    }

    return path;
}

// ============================================================================
// SkSGImage.cpp
// ============================================================================

Image::Image(sk_sp<SkImage> image) : fImage(std::move(image)) {}

void Image::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    if (!fImage) {
        return;
    }

    SkPaint paint;
    paint.setAntiAlias(fAntiAlias);

    sksg::RenderNode::ScopedRenderContext local_ctx(canvas, ctx);
    if (ctx) {
        if (ctx->fMaskShader) {
            local_ctx.setIsolation(this->bounds(), canvas->getTotalMatrix(), true);
        }
        local_ctx->modulatePaint(canvas->getTotalMatrix(), &paint);
    }

    canvas->drawImage(fImage, 0, 0, fSamplingOptions, &paint);
}

const RenderNode* Image::onNodeAt(const SkPoint& p) const {
    SkASSERT(this->bounds().contains(p.x(), p.y()));
    return this;
}

SkRect Image::onRevalidate(InvalidationController*, const SkMatrix&) {
    if (fImage) {
        const auto b = fImage->bounds();
        return from_rs_rect(
                skia_rs_sksg_image_bounds(true, b.fLeft, b.fTop, b.fRight, b.fBottom));
    }
    return from_rs_rect(skia_rs_sksg_image_bounds(false, 0, 0, 0, 0));
}

// ============================================================================
// SkSGText.cpp
// ============================================================================

sk_sp<Text> Text::Make(sk_sp<SkTypeface> tf, const SkString& text) {
    return sk_sp<Text>(new Text(std::move(tf), text));
}

Text::Text(sk_sp<SkTypeface> tf, const SkString& text)
    : fTypeface(std::move(tf))
    , fText(text) {}

Text::~Text() = default;

SkPoint Text::alignedPosition(SkScalar advance) const {
    return from_rs_point(skia_rs_sksg_text_aligned_position(
            to_rs_point(fPosition), advance, static_cast<uint32_t>(fAlign)));
}

SkRect Text::onRevalidate(InvalidationController*, const SkMatrix&) {
    SkFont font;
    font.setTypeface(fTypeface);
    font.setSize(fSize);
    font.setScaleX(fScaleX);
    font.setSkewX(fSkewX);
    font.setEdging(fEdging);
    font.setHinting(fHinting);

    fBlob = SkTextBlob::MakeFromText(fText.c_str(), fText.size(), font, SkTextEncoding::kUTF8);
    if (!fBlob) {
        return SkRect::MakeEmpty();
    }

    return from_rs_rect(skia_rs_sksg_text_revalidate_bounds(
            to_rs_point(fPosition), to_rs_rect(fBlob->bounds()), static_cast<uint32_t>(fAlign)));
}

void Text::onDraw(SkCanvas* canvas, const SkPaint& paint) const {
    const auto aligned_pos = this->alignedPosition(this->bounds().width());
    canvas->drawTextBlob(fBlob, aligned_pos.x(), aligned_pos.y(), paint);
}

bool Text::onContains(const SkPoint& p) const {
    return this->asPath().contains(p.x(), p.y());
}

SkPath Text::onAsPath() const {
    return SkPath();
}

void Text::onClip(SkCanvas* canvas, bool antiAlias) const {
    canvas->clipPath(this->asPath(), antiAlias);
}

// ============================================================================
// SkSGTransform.cpp
// ============================================================================

namespace {

template <typename T>
SkMatrix AsSkMatrix(const T&);

template <>
SkMatrix AsSkMatrix<SkMatrix>(const SkMatrix& m) { return m; }

template <>
SkMatrix AsSkMatrix<SkM44>(const SkM44& m) {
    const SkiaRsSksgMatrix44 rs_m44 = to_rs_m44(m);
    SkiaRsSksgMatrix3 rs_m3{};
    skia_rs_sksg_transform_m44_to_m33(&rs_m44, &rs_m3);
    return from_rs_m3(rs_m3);
}

template <typename T>
SkM44 AsSkM44(const T&);

template <>
SkM44 AsSkM44<SkMatrix>(const SkMatrix& m) {
    const SkiaRsSksgMatrix3 rs_m3 = to_rs_m3(m);
    SkiaRsSksgMatrix44 rs_m44{};
    skia_rs_sksg_transform_m33_to_m44(&rs_m3, &rs_m44);
    return from_rs_m44(rs_m44);
}

template <>
SkM44 AsSkM44<SkM44>(const SkM44& m) { return m; }

template <typename T>
T ConcatMatrices(const T&, const T&);

template <>
SkMatrix ConcatMatrices<SkMatrix>(const SkMatrix& a, const SkMatrix& b) {
    const SkiaRsSksgMatrix3 rs_a = to_rs_m3(a);
    const SkiaRsSksgMatrix3 rs_b = to_rs_m3(b);
    SkiaRsSksgMatrix3 rs_out{};
    skia_rs_sksg_transform_concat_m33(&rs_a, &rs_b, &rs_out);
    return from_rs_m3(rs_out);
}

template <>
SkM44 ConcatMatrices<SkM44>(const SkM44& a, const SkM44& b) {
    const SkiaRsSksgMatrix44 rs_a = to_rs_m44(a);
    const SkiaRsSksgMatrix44 rs_b = to_rs_m44(b);
    SkiaRsSksgMatrix44 rs_out{};
    skia_rs_sksg_transform_concat_m44(&rs_a, &rs_b, &rs_out);
    return from_rs_m44(rs_out);
}

template <typename T>
T InvertMatrixOrIdentity(const T&);

template <>
SkMatrix InvertMatrixOrIdentity<SkMatrix>(const SkMatrix& m) {
    const SkiaRsSksgMatrix3 rs_m = to_rs_m3(m);
    SkiaRsSksgMatrix3 rs_out{};
    skia_rs_sksg_transform_invert_m33(&rs_m, &rs_out);
    return from_rs_m3(rs_out);
}

template <>
SkM44 InvertMatrixOrIdentity<SkM44>(const SkM44& m) {
    const SkiaRsSksgMatrix44 rs_m = to_rs_m44(m);
    SkiaRsSksgMatrix44 rs_out{};
    skia_rs_sksg_transform_invert_m44(&rs_m, &rs_out);
    return from_rs_m44(rs_out);
}

template <typename T>
class Concat final : public Transform {
public:
    template <typename = std::enable_if<std::is_same<T, SkMatrix>::value ||
                                        std::is_same<T, SkM44   >::value>>
    Concat(sk_sp<Transform> a, sk_sp<Transform> b)
        : fA(std::move(a)), fB(std::move(b)) {
        SkASSERT(fA);
        SkASSERT(fB);

        this->observeInval(fA);
        this->observeInval(fB);
    }

    ~Concat() override {
        this->unobserveInval(fA);
        this->unobserveInval(fB);
    }

protected:
    SkRect onRevalidate(InvalidationController* ic, const SkMatrix& ctm) override {
        fA->revalidate(ic, ctm);
        fB->revalidate(ic, ctm);

        fComposed = ConcatMatrices<T>(TransformPriv::As<T>(fA), TransformPriv::As<T>(fB));
        return SkRect::MakeEmpty();
    }

    bool is44() const override { return std::is_same<T, SkM44>::value; }

    SkMatrix asMatrix() const override {
        SkASSERT(!this->hasInval());
        return AsSkMatrix(fComposed);
    }

    SkM44 asM44() const override {
        SkASSERT(!this->hasInval());
        return AsSkM44(fComposed);
    }

private:
    const sk_sp<Transform> fA, fB;
    T                      fComposed;

    using INHERITED = Transform;
};

template <typename T>
class Inverse final : public Transform {
public:
    template <typename = std::enable_if<std::is_same<T, SkMatrix>::value ||
                                        std::is_same<T, SkM44   >::value>>
    explicit Inverse(sk_sp<Transform> t)
        : fT(std::move(t)) {
        SkASSERT(fT);

        this->observeInval(fT);
    }

    ~Inverse() override {
        this->unobserveInval(fT);
    }

protected:
    SkRect onRevalidate(InvalidationController* ic, const SkMatrix& ctm) override {
        fT->revalidate(ic, ctm);

        fInverted = InvertMatrixOrIdentity<T>(TransformPriv::As<T>(fT));

        return SkRect::MakeEmpty();
    }

    bool is44() const override { return std::is_same<T, SkM44>::value; }

    SkMatrix asMatrix() const override {
        SkASSERT(!this->hasInval());
        return AsSkMatrix(fInverted);
    }

    SkM44 asM44() const override {
        SkASSERT(!this->hasInval());
        return AsSkM44(fInverted);
    }

private:
    const sk_sp<Transform> fT;
    T                      fInverted;

    using INHERITED = Transform;
};

}  // namespace

template <>
SkMatrix Matrix<SkMatrix>::asMatrix() const { return fMatrix; }

template <>
SkM44 Matrix<SkMatrix>::asM44() const { return AsSkM44(fMatrix); }

template <>
SkMatrix Matrix<SkM44>::asMatrix() const { return AsSkMatrix(fMatrix); }

template <>
SkM44 Matrix<SkM44>::asM44() const { return fMatrix; }

Transform::Transform() : INHERITED(kBubbleDamage_Trait) {}

sk_sp<Transform> Transform::MakeConcat(sk_sp<Transform> a, sk_sp<Transform> b) {
    if (!a) {
        return b;
    }

    if (!b) {
        return a;
    }

    return skia_rs_sksg_transform_concat_is_44(TransformPriv::Is44(a), TransformPriv::Is44(b))
        ? sk_sp<Transform>(new Concat<SkM44   >(std::move(a), std::move(b)))
        : sk_sp<Transform>(new Concat<SkMatrix>(std::move(a), std::move(b)));
}

sk_sp<Transform> Transform::MakeInverse(sk_sp<Transform> t) {
    if (!t) {
        return nullptr;
    }

    return TransformPriv::Is44(t)
        ? sk_sp<Transform>(new Inverse<SkM44   >(std::move(t)))
        : sk_sp<Transform>(new Inverse<SkMatrix>(std::move(t)));
}

TransformEffect::TransformEffect(sk_sp<RenderNode> child, sk_sp<Transform> transform)
    : INHERITED(std::move(child))
    , fTransform(std::move(transform)) {
    this->observeInval(fTransform);
}

TransformEffect::~TransformEffect() {
    this->unobserveInval(fTransform);
}

void TransformEffect::onRender(SkCanvas* canvas, const RenderContext* ctx) const {
    SkAutoCanvasRestore acr(canvas, true);
    canvas->concat(TransformPriv::As<SkM44>(fTransform));

    this->INHERITED::onRender(canvas, ctx);
}

const RenderNode* TransformEffect::onNodeAt(const SkPoint& p) const {
    const SkiaRsSksgMatrix44 rs_m44 = to_rs_m44(TransformPriv::As<SkM44>(fTransform));
    const SkPoint mapped = from_rs_point(
            skia_rs_sksg_transform_effect_map_hit_point(&rs_m44, to_rs_point(p)));

    return this->INHERITED::onNodeAt(mapped);
}

SkRect TransformEffect::onRevalidate(InvalidationController* ic, const SkMatrix& ctm) {
    SkASSERT(this->hasInval());

    fTransform->revalidate(ic, ctm);

    const SkiaRsSksgMatrix3 rs_ctm = to_rs_m3(ctm);
    const SkiaRsSksgMatrix3 rs_m = to_rs_m3(TransformPriv::As<SkMatrix>(fTransform));
    SkiaRsSksgMatrix3 rs_child_ctm{};
    skia_rs_sksg_transform_concat_m33(&rs_ctm, &rs_m, &rs_child_ctm);

    const auto child_bounds = this->INHERITED::onRevalidate(ic, from_rs_m3(rs_child_ctm));
    return from_rs_rect(
            skia_rs_sksg_transform_effect_map_bounds(&rs_m, to_rs_rect(child_bounds)));
}

}  // namespace sksg
