/*
 * Safe Rust bridge for Phase 4A.13 (`skia-rs-ganesh-surface`):
 *   - src/gpu/ganesh/ClipStack.cpp
 *   - src/gpu/ganesh/GrFixedClip.cpp
 *   - src/gpu/ganesh/StencilMaskHelper.cpp
 *   - src/gpu/ganesh/GrBlurUtils.cpp
 */

#include "src/gpu/ganesh/ClipStack.h"
#include "src/gpu/ganesh/GrFixedClip.h"
#include "src/gpu/ganesh/StencilMaskHelper.h"
#include "src/gpu/ganesh/GrBlurUtils.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlurTypes.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFixed.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMath.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkBlurMaskFilterImpl.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDraw.h"
#include "src/core/SkFloatBits.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkTaskGroup.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkVx.h"
#include "src/gpu/BlurUtils.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDeferredProxyUploader.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrFPArgs.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrSWMaskHelper.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureProxyPriv.h"
#include "src/gpu/ganesh/GrThreadSafeCache.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/GrWindowRectangles.h"
#include "src/gpu/ganesh/GrWindowRectsState.h"
#include "src/gpu/ganesh/PathRenderer.h"
#include "src/gpu/ganesh/PathRendererChain.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceContext.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/SurfaceFillContext.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrConvexPolyEffect.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/effects/GrMatrixEffect.h"
#include "src/gpu/ganesh/effects/GrRRectEffect.h"
#include "src/gpu/ganesh/effects/GrSkSLFP.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrQuadUtils.h"
#include "src/gpu/ganesh/geometry/GrShape.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/gpu/ganesh/ops/AtlasPathRenderer.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <functional>
#include <initializer_list>
#include <memory>
#include <tuple>
#include <utility>

class GrOp;
struct GrShaderCaps;

using namespace skia_private;

namespace {

struct FfiFixedClipPreApply {
    uint8_t effect;
    bool is_rrect;
    SkRect rect;
};

struct FfiFixedClipApply {
    uint8_t effect;
    bool set_scissor;
    bool add_window_rects;
    SkIRect new_bounds;
};

struct FfiElementSimplifyBounds {
    bool is_empty;
    bool final_aa;
    SkRect outer_f;
    SkIRect outer_bounds;
    SkIRect inner_bounds;
};

struct FfiSwMaskElementPlan {
    uint8_t clear_byte;
    uint8_t alpha_byte;
    bool invert;
};

struct FfiSwMaskSampling {
    float translate_x;
    float translate_y;
    SkRect subset;
    SkRect domain;
};

struct FfiStencilPassPlan {
    bool draw_direct_to_clip;
    uint8_t pass_count;
    uint8_t pass0;
    uint8_t pass1;
};

struct FfiDrawRectData {
    int32_t offset_x;
    int32_t offset_y;
    int32_t width;
    int32_t height;
};

struct FfiCircleProfilePlan {
    bool valid;
    bool use_half_plane_approx;
    int32_t key_fixed;
    float solid_radius;
    float texture_radius;
    float effective_sigma;
    float circle_r;
    float circle_data[4];
};

struct FfiRectBlurPlan {
    bool valid;
    bool is_fast;
    float six_sigma;
    SkRect inset_rect;
};

struct FfiBlurredRRectParams {
    int32_t width;
    int32_t height;
    SkRect rrect_rect;
    float rrect_radii[8];
    float rect_xs[4];
    float rect_ys[4];
    float tex_xs[4];
    float tex_ys[4];
};

struct FfiMaskCacheKeyPlan {
    bool clipped_out;
    bool use_cache;
    SkIRect bounds_for_clip;
    uint32_t key_prefix[7];
};

struct FfiGaussian1DSplitPlan {
    bool single_draw;
    SkIRect top;
    SkIRect bottom;
    SkIRect left;
    SkIRect mid;
    SkIRect right;
};

struct FfiTwoPassXBoundsPlan {
    bool valid;
    SkIRect x_pass_dst_bounds;
    SkIRect y_pass_dst_bounds;
    SkIRect y_pass_src_bounds;
};

struct FfiGaussianBlurPlan {
    uint8_t strategy;
    SkIRect src_bounds;
    float sigma_x;
    float sigma_y;
    int32_t radius_x;
    int32_t radius_y;
    int32_t rescaled_w;
    int32_t rescaled_h;
    int32_t pad_x;
    int32_t pad_y;
    SkRect scaled_dst_bounds_f;
    SkIRect scaled_dst_bounds_i;
};

extern "C" {
uint32_t skia_rs_ganesh_surface_next_clip_gen_id();
uint8_t skia_rs_ganesh_surface_clip_edge_type(uint8_t op, bool aa);
SkIRect skia_rs_ganesh_surface_subtract_irect(SkIRect a, SkIRect b, bool exact);
uint8_t skia_rs_ganesh_surface_clip_geometry(uint8_t a_op,
                                             SkIRect a_outer,
                                             uint8_t b_op,
                                             SkIRect b_outer,
                                             bool a_contains_b,
                                             bool b_contains_a);
void skia_rs_ganesh_surface_fixed_clip_pre_apply(bool scissor_enabled,
                                                 SkIRect scissor_rect,
                                                 bool window_rects_enabled,
                                                 SkRect draw_bounds,
                                                 bool aa,
                                                 FfiFixedClipPreApply* out);
void skia_rs_ganesh_surface_fixed_clip_apply(bool scissor_enabled,
                                             SkIRect scissor_rect,
                                             bool window_rects_enabled,
                                             SkIRect bounds,
                                             FfiFixedClipApply* out);
void skia_rs_ganesh_surface_clip_draw_bounds(SkRect draw_bounds,
                                             bool aa,
                                             SkRect* out_orig,
                                             SkIRect* out_pixel);
void skia_rs_ganesh_surface_simplify_element_bounds(SkRect mapped_outer,
                                                    SkIRect device_bounds,
                                                    bool is_axis_aligned_rect,
                                                    bool has_rrect_inner,
                                                    SkRect rrect_inner,
                                                    bool aa,
                                                    bool force_aa,
                                                    FfiElementSimplifyBounds* out);
uint8_t skia_rs_ganesh_surface_combine_rect_elements(SkRect a_rect,
                                                     bool a_aa,
                                                     bool a_is_identity,
                                                     SkRect b_rect,
                                                     bool b_aa,
                                                     bool b_is_identity,
                                                     bool same_matrix,
                                                     SkRect* out_rect,
                                                     bool* out_aa);
void skia_rs_ganesh_surface_update_save_record_bounds(uint8_t stack_op,
                                                      SkIRect stack_outer,
                                                      SkIRect stack_inner,
                                                      uint8_t elem_op,
                                                      SkIRect elem_outer,
                                                      SkIRect elem_inner,
                                                      SkIRect* out_outer,
                                                      SkIRect* out_inner);
SkIRect skia_rs_ganesh_surface_conservative_bounds(uint8_t state,
                                                   uint8_t stack_op,
                                                   SkIRect device_bounds,
                                                   SkIRect outer_bounds,
                                                   SkIRect inner_bounds);
void skia_rs_ganesh_surface_mask_key_words(uint32_t gen_id,
                                           SkIRect draw_bounds,
                                           uint32_t* out_words5);
bool skia_rs_ganesh_surface_mask_applies_to_draw(uint32_t mask_gen_id,
                                                 SkIRect mask_bounds,
                                                 uint32_t current_gen_id,
                                                 SkIRect draw_bounds);
void skia_rs_ganesh_surface_plan_sw_mask_element(uint8_t op,
                                                 bool clear_mask,
                                                 FfiSwMaskElementPlan* out);
uint8_t skia_rs_ganesh_surface_plan_stencil_mask_element(uint8_t op, int32_t index);
bool skia_rs_ganesh_surface_should_use_sw_mask(int32_t num_samples,
                                               bool can_use_dmsaa,
                                               bool mask_requires_aa,
                                               bool stencil_unavailable);
void skia_rs_ganesh_surface_compute_sw_mask_sampling(SkIRect mask_bounds,
                                                     SkIRect clip_bounds,
                                                     FfiSwMaskSampling* out);
void skia_rs_ganesh_surface_get_stencil_passes(uint8_t region_op,
                                               bool no_restriction_support,
                                               bool fill_inverted,
                                               FfiStencilPassPlan* out);
bool skia_rs_ganesh_surface_supported_stencil_aa(int32_t num_samples, bool can_use_dmsaa);

bool skia_rs_ganesh_surface_blur_quick_reject(SkIRect clip_bounds, SkIRect rect);
FfiDrawRectData skia_rs_ganesh_surface_encode_draw_rect_data(SkIRect draw_rect,
                                                             SkIRect orig_dev_bounds);
SkIRect skia_rs_ganesh_surface_decode_draw_rect_data(FfiDrawRectData data, SkIRect orig_dev_bounds);
bool skia_rs_ganesh_surface_unclipped_shape_dev_bounds(bool inverse_filled,
                                                       SkRect styled_bounds,
                                                       const float* m9,
                                                       SkIRect* out_bounds);
bool skia_rs_ganesh_surface_can_filter_mask_blur(float xformed_sigma,
                                                 SkIRect dev_space_shape_bounds,
                                                 SkIRect clip_bounds,
                                                 SkIRect* out_mask_rect);
void skia_rs_ganesh_surface_plan_circle_profile(SkRect circle,
                                                float sigma,
                                                FfiCircleProfilePlan* out);
void skia_rs_ganesh_surface_plan_rect_blur(SkRect rect,
                                           bool float_is_32_bits,
                                           float transformed_sigma,
                                           FfiRectBlurPlan* out);
void skia_rs_ganesh_surface_blurred_rrect_key_words(float xformed_sigma,
                                                    const float* radii8,
                                                    uint32_t* out_words9);
bool skia_rs_ganesh_surface_compute_blurred_rrect_params(SkRect src_bounds,
                                                         const float* src_radii8,
                                                         SkRect dev_bounds,
                                                         const float* dev_radii8,
                                                         float sigma,
                                                         float xformed_sigma,
                                                         FfiBlurredRRectParams* out);
void skia_rs_ganesh_surface_rrect_blur_uniforms(SkRect dev_rrect_bounds,
                                                float xformed_sigma,
                                                float* out_blur_radius,
                                                SkRect* out_proxy_rect);
void skia_rs_ganesh_surface_plan_mask_cache_and_key(bool can_attempt_cache,
                                                    float xformed_sigma,
                                                    uint32_t blur_style,
                                                    float blur_sigma,
                                                    bool is_simple_hairline,
                                                    uint32_t stroke_cap,
                                                    const float* m9,
                                                    SkIRect unclipped_dev_shape_bounds,
                                                    SkIRect dev_clip_bounds,
                                                    int32_t max_texture_size,
                                                    FfiMaskCacheKeyPlan* out);
uint8_t skia_rs_ganesh_surface_blur_style_to_region_op(uint8_t blur_style);
SkRect skia_rs_ganesh_surface_blur_texture_domain(SkIRect src_relative_dst_rect,
                                                  int32_t radius_x,
                                                  int32_t radius_y);
void skia_rs_ganesh_surface_plan_gaussian_1d_split(bool dir_x,
                                                   SkIRect src_bounds,
                                                   SkIRect src_backing_bounds,
                                                   SkIRect dst_bounds,
                                                   int32_t radius,
                                                   uint8_t tile_mode,
                                                   bool reduced_shader_mode,
                                                   bool clamp_to_border_support,
                                                   FfiGaussian1DSplitPlan* out);
void skia_rs_ganesh_surface_plan_two_pass_x_bounds(SkIRect src_bounds,
                                                   SkIRect dst_bounds,
                                                   int32_t radius_x,
                                                   int32_t radius_y,
                                                   uint8_t tile_mode,
                                                   FfiTwoPassXBoundsPlan* out);
void skia_rs_ganesh_surface_plan_gaussian_blur(SkIRect dst_bounds,
                                               SkIRect src_bounds,
                                               float sigma_x,
                                               float sigma_y,
                                               uint8_t tile_mode,
                                               int32_t max_render_target_size,
                                               bool reduced_shader_mode,
                                               bool use_padded_blur_upscale,
                                               FfiGaussianBlurPlan* out);
void skia_rs_ganesh_surface_clamp_border_copies(SkIRect src_bounds,
                                                int32_t rescaled_w,
                                                int32_t rescaled_h,
                                                SkIRect* out_dst8,
                                                SkIRect* out_src8);
void skia_rs_ganesh_surface_direct_blur_src_outset(float xformed_sigma,
                                                   float scale_x,
                                                   float scale_y,
                                                   float* out_x,
                                                   float* out_y);
}

inline GrClip::Effect u8_to_clip_effect(uint8_t v) {
    switch (v) {
        case 0: return GrClip::Effect::kClipped;
        case 1: return GrClip::Effect::kUnclipped;
        default: return GrClip::Effect::kClippedOut;
    }
}

inline uint8_t clip_op_to_u8(SkClipOp op) {
    return op == SkClipOp::kDifference ? 0 : 1;
}

inline uint8_t clip_state_to_u8(skgpu::ganesh::ClipStack::ClipState s) {
    using CS = skgpu::ganesh::ClipStack::ClipState;
    switch (s) {
        case CS::kEmpty:       return 0;
        case CS::kWideOpen:    return 1;
        case CS::kDeviceRect:  return 2;
        case CS::kDeviceRRect: return 3;
        case CS::kComplex:     return 4;
    }
    return 4;
}

inline GrClipEdgeType u8_to_edge_type(uint8_t v) {
    switch (v) {
        case 0: return GrClipEdgeType::kFillBW;
        case 1: return GrClipEdgeType::kFillAA;
        case 2: return GrClipEdgeType::kInverseFillBW;
        default: return GrClipEdgeType::kInverseFillAA;
    }
}

inline SkRegion::Op u8_to_region_op(uint8_t v) {
    return static_cast<SkRegion::Op>(v);
}

enum class ClipGeometry : uint8_t {
    kEmpty = 0,
    kAOnly = 1,
    kBOnly = 2,
    kBoth  = 3,
};

template <typename A, typename B>
ClipGeometry get_clip_geometry(const A& a, const B& b) {
    // Evaluate contains lazily only when needed, matching original short-circuiting.
    bool aContainsB = false;
    bool bContainsA = false;
    bool intersects = SkIRect::Intersects(a.outerBounds(), b.outerBounds());
    if (a.op() == SkClipOp::kIntersect) {
        if (b.op() == SkClipOp::kIntersect) {
            if (intersects) {
                bContainsA = b.contains(a);
                if (!bContainsA) {
                    aContainsB = a.contains(b);
                }
            }
        } else {
            if (intersects) {
                bContainsA = b.contains(a);
            }
        }
    } else {
        if (b.op() == SkClipOp::kIntersect) {
            if (intersects) {
                aContainsB = a.contains(b);
            }
        } else {
            aContainsB = a.contains(b);
            if (!aContainsB) {
                bContainsA = b.contains(a);
            }
        }
    }
    return static_cast<ClipGeometry>(skia_rs_ganesh_surface_clip_geometry(
            clip_op_to_u8(a.op()), a.outerBounds(), clip_op_to_u8(b.op()), b.outerBounds(),
            aContainsB, bContainsA));
}

bool shape_contains_rect(const GrShape& a,
                         const SkMatrix& aToDevice,
                         const SkMatrix& deviceToA,
                         const SkRect& b,
                         const SkMatrix& bToDevice,
                         bool mixedAAMode) {
    if (!a.convex()) {
        return false;
    }
    if (!mixedAAMode && aToDevice == bToDevice) {
        return a.conservativeContains(b);
    } else if (bToDevice.isIdentity() && aToDevice.preservesAxisAlignment()) {
        SkRect bInA = b;
        if (mixedAAMode) {
            bInA.outset(0.5f, 0.5f);
        }
        SkAssertResult(deviceToA.mapRect(&bInA));
        return a.conservativeContains(bInA);
    }
    GrQuad deviceQuad = GrQuad::MakeFromRect(b, bToDevice);
    if (mixedAAMode) {
        GrQuadUtils::Outset({0.5f, 0.5f, 0.5f, 0.5f}, &deviceQuad);
    }
    if (any(deviceQuad.w4f() < SkPathPriv::kW0PlaneDistance)) {
        return false;
    }
    for (int i = 0; i < 4; ++i) {
        SkPoint cornerInA = deviceToA.mapPoint(deviceQuad.point(i));
        if (!a.conservativeContains(cornerInA)) {
            return false;
        }
    }
    return true;
}

static constexpr uint32_t kInvalidGenID  = 0;
static constexpr uint32_t kEmptyGenID    = 1;
static constexpr uint32_t kWideOpenGenID = 2;

static constexpr GrSurfaceOrigin kClipMaskOrigin = kTopLeft_GrSurfaceOrigin;

GrFPResult analytic_clip_fp(const skgpu::ganesh::ClipStack::Element& e,
                            const GrShaderCaps& caps,
                            std::unique_ptr<GrFragmentProcessor> fp) {
    GrClipEdgeType edgeType = u8_to_edge_type(
            skia_rs_ganesh_surface_clip_edge_type(clip_op_to_u8(e.fOp), e.fAA == GrAA::kYes));
    if (e.fLocalToDevice.isIdentity()) {
        if (e.fShape.isRect()) {
            return GrFPSuccess(GrFragmentProcessor::Rect(std::move(fp), edgeType, e.fShape.rect()));
        } else if (e.fShape.isRRect()) {
            return GrRRectEffect::Make(std::move(fp), edgeType, e.fShape.rrect(), caps);
        }
    }
    if (e.fShape.segmentMask() == SkPath::kLine_SegmentMask && e.fShape.convex()) {
        SkPath devicePath = e.fShape.asPath().makeTransform(e.fLocalToDevice);
        return GrConvexPolyEffect::Make(std::move(fp), edgeType, devicePath);
    }
    return GrFPFailure(std::move(fp));
}

GrFPResult clip_atlas_fp(const skgpu::ganesh::SurfaceDrawContext* sdc,
                         const GrOp* opBeingClipped,
                         skgpu::ganesh::AtlasPathRenderer* atlasPathRenderer,
                         const SkIRect& scissorBounds,
                         const skgpu::ganesh::ClipStack::Element& e,
                         std::unique_ptr<GrFragmentProcessor> inputFP) {
    if (e.fAA != GrAA::kYes) {
        return GrFPFailure(std::move(inputFP));
    }
    SkPath path = e.fShape.asPath();
    SkASSERT(!path.isInverseFillType());
    if (e.fOp == SkClipOp::kDifference) {
        path.toggleInverseFillType();
    }
    return atlasPathRenderer->makeAtlasClipEffect(
            sdc, opBeingClipped, std::move(inputFP), scissorBounds, e.fLocalToDevice, path);
}

void draw_to_sw_mask(GrSWMaskHelper* helper,
                     const skgpu::ganesh::ClipStack::Element& e,
                     bool clearMask) {
    FfiSwMaskElementPlan plan{};
    skia_rs_ganesh_surface_plan_sw_mask_element(clip_op_to_u8(e.fOp), clearMask, &plan);
    if (clearMask) {
        helper->clear(plan.clear_byte);
    }
    if (plan.invert) {
        SkASSERT(!e.fShape.inverted());
        GrShape inverted(e.fShape);
        inverted.setInverted(true);
        helper->drawShape(inverted, e.fLocalToDevice, e.fAA, plan.alpha_byte);
    } else {
        helper->drawShape(e.fShape, e.fLocalToDevice, e.fAA, plan.alpha_byte);
    }
}

GrSurfaceProxyView render_sw_mask(GrRecordingContext* context,
                                  const SkIRect& bounds,
                                  const skgpu::ganesh::ClipStack::Element** elements,
                                  int count) {
    SkASSERT(count > 0);
    SkTaskGroup* taskGroup = nullptr;
    if (auto direct = context->asDirectContext()) {
        taskGroup = direct->priv().getTaskGroup();
    }

    if (taskGroup) {
        const GrCaps* caps = context->priv().caps();
        GrProxyProvider* proxyProvider = context->priv().proxyProvider();
        GrBackendFormat format =
                caps->getDefaultBackendFormat(GrColorType::kAlpha_8, GrRenderable::kNo);
        skgpu::Swizzle swizzle = caps->getReadSwizzle(format, GrColorType::kAlpha_8);
        auto proxy = proxyProvider->createProxy(format, bounds.size(), GrRenderable::kNo, 1,
                                                skgpu::Mipmapped::kNo, SkBackingFit::kApprox,
                                                skgpu::Budgeted::kYes, GrProtected::kNo,
                                                "ClipStack_RenderSwMask");

        using Uploader = GrTDeferredProxyUploader<TArray<skgpu::ganesh::ClipStack::Element>>;
        std::unique_ptr<Uploader> uploader = std::make_unique<Uploader>(count);
        for (int i = 0; i < count; ++i) {
            uploader->data().push_back(*(elements[i]));
        }

        Uploader* uploaderRaw = uploader.get();
        auto drawAndUploadMask = [uploaderRaw, bounds] {
            TRACE_EVENT0("skia.gpu", "Threaded SW Clip Mask Render");
            GrSWMaskHelper helper(uploaderRaw->getPixels());
            if (helper.init(bounds)) {
                for (int i = 0; i < uploaderRaw->data().size(); ++i) {
                    draw_to_sw_mask(&helper, uploaderRaw->data()[i], i == 0);
                }
            } else {
                SkDEBUGFAIL("Unable to allocate SW clip mask.");
            }
            uploaderRaw->signalAndFreeData();
        };

        taskGroup->add(std::move(drawAndUploadMask));
        proxy->texPriv().setDeferredUploader(std::move(uploader));
        return {std::move(proxy), kClipMaskOrigin, swizzle};
    } else {
        GrSWMaskHelper helper;
        if (!helper.init(bounds)) {
            return {};
        }
        for (int i = 0; i < count; ++i) {
            draw_to_sw_mask(&helper, *(elements[i]), i == 0);
        }
        return helper.toTextureView(context, SkBackingFit::kApprox);
    }
}

void render_stencil_mask(GrRecordingContext* rContext,
                         skgpu::ganesh::SurfaceDrawContext* sdc,
                         uint32_t genID,
                         const SkIRect& bounds,
                         const skgpu::ganesh::ClipStack::Element** elements,
                         int count,
                         GrAppliedClip* out) {
    skgpu::ganesh::StencilMaskHelper helper(rContext, sdc);
    if (helper.init(bounds, genID, out->windowRectsState().windows(), 0)) {
        bool startInside = elements[0]->fOp == SkClipOp::kDifference;
        helper.clear(startInside);
        for (int i = 0; i < count; ++i) {
            const skgpu::ganesh::ClipStack::Element& e = *(elements[i]);
            SkRegion::Op op = u8_to_region_op(
                    skia_rs_ganesh_surface_plan_stencil_mask_element(clip_op_to_u8(e.fOp), i));
            helper.drawShape(e.fShape, e.fLocalToDevice, op, e.fAA);
        }
        helper.finish();
    }
    out->hardClip().addStencilClip(genID);
}

// StencilMaskHelper static stencil settings table
static constexpr GrUserStencilSettings gUserToClipReplace(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kNotEqual, 0xffff,
        GrUserStencilOp::kSetClipAndReplaceUserBits,
        GrUserStencilOp::kZeroClipAndUserBits, 0xffff>());

static constexpr GrUserStencilSettings gInvUserToClipReplace(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kEqual, 0xffff,
        GrUserStencilOp::kSetClipAndReplaceUserBits,
        GrUserStencilOp::kZeroClipAndUserBits, 0xffff>());

static constexpr GrUserStencilSettings gUserToClipIsect(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kLessIfInClip, 0xffff,
        GrUserStencilOp::kSetClipAndReplaceUserBits,
        GrUserStencilOp::kZeroClipAndUserBits, 0xffff>());

static constexpr GrUserStencilSettings gUserToClipDiff(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kEqualIfInClip, 0xffff,
        GrUserStencilOp::kSetClipAndReplaceUserBits,
        GrUserStencilOp::kZeroClipAndUserBits, 0xffff>());

static constexpr GrUserStencilSettings gUserToClipUnion(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kNotEqual, 0xffff,
        GrUserStencilOp::kSetClipAndReplaceUserBits,
        GrUserStencilOp::kKeep, 0xffff>());

static constexpr GrUserStencilSettings gInvUserToClipUnionPass0(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kEqual, 0xffff,
        GrUserStencilOp::kSetClipBit,
        GrUserStencilOp::kKeep, 0x0000>());

static constexpr GrUserStencilSettings gUserToClipXorPass0(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kNotEqual, 0xffff,
        GrUserStencilOp::kInvertClipBit,
        GrUserStencilOp::kKeep, 0x0000>());

static constexpr GrUserStencilSettings gInvUserToClipXorPass0(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kEqual, 0xffff,
        GrUserStencilOp::kInvertClipBit,
        GrUserStencilOp::kKeep, 0x0000>());

static constexpr GrUserStencilSettings gUserToClipRDiffPass0(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kNotEqual, 0xffff,
        GrUserStencilOp::kInvertClipBit,
        GrUserStencilOp::kZeroClipBit, 0x0000>());

static constexpr GrUserStencilSettings gInvUserToClipRDiffPass0(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kEqual, 0xffff,
        GrUserStencilOp::kInvertClipBit,
        GrUserStencilOp::kZeroClipBit, 0x0000>());

static constexpr GrUserStencilSettings gZeroUserBits(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kNotEqual, 0xffff,
        GrUserStencilOp::kZero,
        GrUserStencilOp::kKeep, 0xffff>());

static constexpr GrUserStencilSettings gReplaceClip(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kAlways, 0xffff,
        GrUserStencilOp::kSetClipBit,
        GrUserStencilOp::kSetClipBit, 0x0000>());

static constexpr GrUserStencilSettings gUnionClip(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kAlwaysIfInClip, 0xffff,
        GrUserStencilOp::kKeep,
        GrUserStencilOp::kSetClipBit, 0x0000>());

static constexpr GrUserStencilSettings gXorClip(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kAlways, 0xffff,
        GrUserStencilOp::kInvertClipBit,
        GrUserStencilOp::kInvertClipBit, 0x0000>());

static constexpr GrUserStencilSettings gDiffClip(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kAlwaysIfInClip, 0xffff,
        GrUserStencilOp::kZeroClipBit,
        GrUserStencilOp::kKeep, 0x0000>());

static constexpr GrUserStencilSettings gDrawToStencil(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kAlways, 0xffff,
        GrUserStencilOp::kIncMaybeClamp,
        GrUserStencilOp::kIncMaybeClamp, 0xffff>());

const GrUserStencilSettings* resolve_stencil_pass_id(uint8_t id) {
    switch (id) {
        case 1:  return &gUserToClipDiff;
        case 2:  return &gUserToClipIsect;
        case 3:  return &gUserToClipUnion;
        case 4:  return &gUserToClipXorPass0;
        case 5:  return &gUserToClipRDiffPass0;
        case 6:  return &gUserToClipReplace;
        case 7:  return &gInvUserToClipUnionPass0;
        case 8:  return &gInvUserToClipXorPass0;
        case 9:  return &gInvUserToClipRDiffPass0;
        case 10: return &gInvUserToClipReplace;
        case 11: return &gZeroUserBits;
        case 12: return &gDiffClip;
        case 13: return &gUnionClip;
        case 14: return &gXorClip;
        case 15: return &gReplaceClip;
        default: return nullptr;
    }
}

void draw_stencil_rect(skgpu::ganesh::SurfaceDrawContext* sdc,
                       const GrHardClip& clip,
                       const GrUserStencilSettings* ss,
                       const SkMatrix& matrix,
                       const SkRect& rect,
                       GrAA aa) {
    GrPaint paint;
    paint.setXPFactory(GrDisableColorXPFactory::Get());
    sdc->stencilRect(&clip, ss, std::move(paint), aa, matrix, rect);
}

void draw_stencil_path(GrRecordingContext* rContext,
                       skgpu::ganesh::SurfaceDrawContext* sdc,
                       skgpu::ganesh::PathRenderer* pr,
                       const GrHardClip& clip,
                       const SkIRect& bounds,
                       const GrUserStencilSettings* ss,
                       const SkMatrix& matrix,
                       const GrStyledShape& shape,
                       GrAA aa) {
    GrPaint paint;
    paint.setXPFactory(GrDisableColorXPFactory::Get());
    GrAAType pathAAType = aa == GrAA::kYes ? GrAAType::kMSAA : GrAAType::kNone;
    skgpu::ganesh::PathRenderer::DrawPathArgs args{rContext, std::move(paint), ss, sdc, &clip,
                                                   &bounds, &matrix, &shape, pathAAType, false};
    pr->drawPath(args);
}

void stencil_clip_path(GrRecordingContext* rContext,
                       skgpu::ganesh::SurfaceDrawContext* sdc,
                       skgpu::ganesh::PathRenderer* pr,
                       const GrFixedClip& clip,
                       const SkMatrix& matrix,
                       const GrStyledShape& shape,
                       GrAA aa) {
    skgpu::ganesh::PathRenderer::StencilPathArgs args;
    args.fContext = rContext;
    args.fSurfaceDrawContext = sdc;
    args.fClip = &clip;
    args.fClipConservativeBounds = &clip.scissorRect();
    args.fViewMatrix = &matrix;
    args.fShape = &shape;
    args.fDoStencilMSAA = aa;
    pr->stencilPath(args);
}

}  // anonymous namespace

// ============================================================================
// GrFixedClip
// ============================================================================

SkIRect GrFixedClip::getConservativeBounds() const { return fScissorState.rect(); }

GrClip::PreClipResult GrFixedClip::preApply(const SkRect& drawBounds, GrAA aa) const {
    FfiFixedClipPreApply out{};
    skia_rs_ganesh_surface_fixed_clip_pre_apply(fScissorState.enabled(),
                                                fScissorState.rect(),
                                                fWindowRectsState.enabled(),
                                                drawBounds,
                                                aa == GrAA::kYes,
                                                &out);
    if (out.is_rrect) {
        return {out.rect, GrAA::kNo};
    }
    return u8_to_clip_effect(out.effect);
}

GrClip::Effect GrFixedClip::apply(GrAppliedHardClip* out, SkIRect* bounds) const {
    FfiFixedClipApply res{};
    skia_rs_ganesh_surface_fixed_clip_apply(
            fScissorState.enabled(), fScissorState.rect(), fWindowRectsState.enabled(), *bounds,
            &res);
    if (res.set_scissor) {
        *bounds = res.new_bounds;
        out->setScissor(*bounds);
    }
    if (res.add_window_rects) {
        out->addWindowRectangles(fWindowRectsState);
    }
    return u8_to_clip_effect(res.effect);
}

// ============================================================================
// ClipStack & StencilMaskHelper
// ============================================================================

namespace skgpu::ganesh {

class ClipStack::Draw {
public:
    Draw(const SkRect& drawBounds, GrAA aa) : fAA(aa) {
        skia_rs_ganesh_surface_clip_draw_bounds(
                drawBounds, aa == GrAA::kYes, &fOriginalBounds, &fBounds);
    }

    SkClipOp op() const { return SkClipOp::kIntersect; }
    const SkIRect& outerBounds() const { return fBounds; }
    bool contains(const RawElement&) const { return false; }
    bool contains(const SaveRecord&) const { return false; }
    bool applyDeviceBounds(const SkIRect& deviceBounds) { return fBounds.intersect(deviceBounds); }
    const SkRect& bounds() const { return fOriginalBounds; }
    GrAA aa() const { return fAA; }

private:
    SkRect fOriginalBounds;
    SkIRect fBounds;
    GrAA fAA;
};

ClipStack::RawElement::RawElement(const SkMatrix& localToDevice,
                                  const GrShape& shape,
                                  GrAA aa,
                                  SkClipOp op)
        : Element{shape, localToDevice, op, aa}
        , fInnerBounds(SkIRect::MakeEmpty())
        , fOuterBounds(SkIRect::MakeEmpty())
        , fInvalidatedByIndex(-1) {
    if (auto inv = localToDevice.invert()) {
        fDeviceToLocal = *inv;
    } else {
        fShape.reset();
    }
}

void ClipStack::RawElement::markInvalid(const SaveRecord& current) {
    SkASSERT(!this->isInvalid());
    fInvalidatedByIndex = current.firstActiveElementIndex();
}

void ClipStack::RawElement::restoreValid(const SaveRecord& current) {
    if (current.firstActiveElementIndex() < fInvalidatedByIndex) {
        fInvalidatedByIndex = -1;
    }
}

bool ClipStack::RawElement::contains(const Draw& d) const {
    if (fInnerBounds.contains(d.outerBounds())) {
        return true;
    }
#if defined(SK_GANESH_LEGACY_MIXED_AA_CLIP_HANDLING)
    const bool mixedAA = false;
#else
    const bool mixedAA = d.aa() == GrAA::kYes && fAA == GrAA::kNo;
#endif
    SkRect queryBounds = d.aa() == GrAA::kYes ? d.bounds() : SkRect::Make(d.outerBounds());
    return shape_contains_rect(
            fShape, fLocalToDevice, fDeviceToLocal, queryBounds, SkMatrix::I(), mixedAA);
}

bool ClipStack::RawElement::contains(const SaveRecord& s) const {
    if (fInnerBounds.contains(s.outerBounds())) {
        return true;
    }
    SkRect queryBounds = SkRect::Make(s.outerBounds());
    return shape_contains_rect(
            fShape, fLocalToDevice, fDeviceToLocal, queryBounds, SkMatrix::I(), false);
}

bool ClipStack::RawElement::contains(const RawElement& e) const {
    if (fInnerBounds.contains(e.fOuterBounds)) {
        return true;
    }
    bool mixedAA = fAA != e.fAA;
    if (!mixedAA && fLocalToDevice == e.fLocalToDevice) {
        static constexpr int kMaxPathComparePoints = 16;
        if (fShape.isRRect() && e.fShape.isRRect()) {
            return SkRRectPriv::ConservativeIntersect(fShape.rrect(), e.fShape.rrect()) ==
                   e.fShape.rrect();
        } else if (fShape.isPath() && e.fShape.isPath()) {
            return fShape.path().getGenerationID() == e.fShape.path().getGenerationID() ||
                   (fShape.path().countPoints() <= kMaxPathComparePoints &&
                    fShape.path() == e.fShape.path());
        }
    }
    return shape_contains_rect(
            fShape, fLocalToDevice, fDeviceToLocal, e.fShape.bounds(), e.fLocalToDevice, mixedAA);
}

void ClipStack::RawElement::simplify(const SkIRect& deviceBounds, bool forceAA) {
    if (fShape.inverted()) {
        fOp = fOp == SkClipOp::kIntersect ? SkClipOp::kDifference : SkClipOp::kIntersect;
        fShape.setInverted(false);
    }

    fShape.simplify();
    SkASSERT(!fShape.inverted());
    if (fShape.isEmpty()) {
        return;
    }
    SkASSERT(!fShape.isPoint() && !fShape.isLine());
    SkASSERT(!fShape.isArc());

    SkRect mappedOuter = fLocalToDevice.mapRect(fShape.bounds());
    bool preservesAA = fLocalToDevice.preservesAxisAlignment();
    bool isAxisAlignedRect = preservesAA && fShape.isRect();
    bool hasRRectInner = false;
    SkRect rrectInner = SkRect::MakeEmpty();

    if (preservesAA && fShape.isRRect()) {
        if (auto rr = fShape.rrect().transform(fLocalToDevice)) {
            fShape.rrect() = *rr;
            fLocalToDevice.setIdentity();
            fDeviceToLocal.setIdentity();
            rrectInner = SkRRectPriv::InnerBounds(fShape.rrect());
            hasRRectInner = true;
        }
    }

    FfiElementSimplifyBounds res{};
    skia_rs_ganesh_surface_simplify_element_bounds(mappedOuter,
                                                   deviceBounds,
                                                   isAxisAlignedRect,
                                                   hasRRectInner,
                                                   rrectInner,
                                                   fAA == GrAA::kYes,
                                                   forceAA,
                                                   &res);
    if (res.is_empty) {
        fShape.reset();
        return;
    }

    fAA = res.final_aa ? GrAA::kYes : GrAA::kNo;
    fOuterBounds = res.outer_bounds;
    fInnerBounds = res.inner_bounds;
    if (isAxisAlignedRect) {
        fShape.rect() = res.outer_f;
        fLocalToDevice.setIdentity();
        fDeviceToLocal.setIdentity();
    }

    SkASSERT(fShape.isEmpty() || (!fOuterBounds.isEmpty() && deviceBounds.contains(fOuterBounds)));
    SkASSERT(fShape.isEmpty() || fInnerBounds.isEmpty() || fOuterBounds.contains(fInnerBounds));
}

bool ClipStack::RawElement::combine(const RawElement& other, const SaveRecord& current) {
    if (other.fOp != SkClipOp::kIntersect || fOp != SkClipOp::kIntersect) {
        return false;
    }

    bool shapeUpdated = false;
    if (fShape.isRect() && other.fShape.isRect()) {
        SkRect combinedRect;
        bool combinedAA = (fAA == GrAA::kYes);
        uint8_t rc = skia_rs_ganesh_surface_combine_rect_elements(
                fShape.rect(),
                fAA == GrAA::kYes,
                fLocalToDevice.isIdentity(),
                other.fShape.rect(),
                other.fAA == GrAA::kYes,
                other.fLocalToDevice.isIdentity(),
                fLocalToDevice == other.fLocalToDevice,
                &combinedRect,
                &combinedAA);
        if (rc == 1) {
            fAA = combinedAA ? GrAA::kYes : GrAA::kNo;
            this->fShape.reset();
            this->markInvalid(current);
            return true;
        } else if (rc == 2) {
            fAA = combinedAA ? GrAA::kYes : GrAA::kNo;
            fShape.rect() = combinedRect;
            shapeUpdated = true;
        }
    } else if ((fShape.isRect() || fShape.isRRect()) &&
               (other.fShape.isRect() || other.fShape.isRRect())) {
        if (fAA == other.fAA && fLocalToDevice == other.fLocalToDevice) {
            SkRRect a = fShape.isRect() ? SkRRect::MakeRect(fShape.rect()) : fShape.rrect();
            SkRRect b = other.fShape.isRect() ? SkRRect::MakeRect(other.fShape.rect())
                                              : other.fShape.rrect();
            SkRRect joined = SkRRectPriv::ConservativeIntersect(a, b);
            if (!joined.isEmpty()) {
                if (joined.isRect()) {
                    fShape.setRect(joined.rect());
                } else {
                    fShape.setRRect(joined);
                }
                shapeUpdated = true;
            } else if (!a.getBounds().intersects(b.getBounds())) {
                fShape.reset();
                this->markInvalid(current);
                return true;
            }
        }
    }

    if (shapeUpdated) {
        SkASSERT(fOp == SkClipOp::kIntersect && other.fOp == SkClipOp::kIntersect);
        SkAssertResult(fOuterBounds.intersect(other.fOuterBounds));
        if (!fInnerBounds.intersect(other.fInnerBounds)) {
            fInnerBounds = SkIRect::MakeEmpty();
        }
        return true;
    }
    return false;
}

void ClipStack::RawElement::updateForElement(RawElement* added, const SaveRecord& current) {
    if (this->isInvalid()) {
        return;
    }
    switch (get_clip_geometry(*this, *added)) {
        case ClipGeometry::kEmpty:
            this->markInvalid(current);
            added->markInvalid(current);
            break;
        case ClipGeometry::kAOnly:
            added->markInvalid(current);
            break;
        case ClipGeometry::kBOnly:
            this->markInvalid(current);
            break;
        case ClipGeometry::kBoth:
            if (added->combine(*this, current)) {
                this->markInvalid(current);
            }
            break;
    }
}

ClipStack::ClipState ClipStack::RawElement::clipType() const {
    switch (fShape.type()) {
        case GrShape::Type::kEmpty:
            return ClipState::kEmpty;
        case GrShape::Type::kRect:
            return fOp == SkClipOp::kIntersect && fLocalToDevice.isIdentity()
                           ? ClipState::kDeviceRect
                           : ClipState::kComplex;
        case GrShape::Type::kRRect:
            return fOp == SkClipOp::kIntersect && fLocalToDevice.isIdentity()
                           ? ClipState::kDeviceRRect
                           : ClipState::kComplex;
        case GrShape::Type::kArc:
        case GrShape::Type::kLine:
        case GrShape::Type::kPoint:
            SkASSERT(false);
            [[fallthrough]];
        case GrShape::Type::kPath:
            return ClipState::kComplex;
    }
    SkUNREACHABLE;
}

ClipStack::Mask::Mask(const SaveRecord& current, const SkIRect& drawBounds)
        : fBounds(drawBounds), fGenID(current.genID()) {
    static const UniqueKey::Domain kDomain = UniqueKey::GenerateDomain();
    SkASSERT(fGenID != kInvalidGenID && fGenID != kEmptyGenID && fGenID != kWideOpenGenID);

    uint32_t words[5];
    skia_rs_ganesh_surface_mask_key_words(fGenID, drawBounds, words);
    UniqueKey::Builder builder(&fKey, kDomain, 5, "clip_mask");
    for (int i = 0; i < 5; ++i) {
        builder[i] = words[i];
    }
    SkASSERT(fKey.isValid());
    SkDEBUGCODE(fOwner = &current;)
}

bool ClipStack::Mask::appliesToDraw(const SaveRecord& current, const SkIRect& drawBounds) const {
    SkASSERT(fGenID != current.genID() || &current == fOwner);
    return skia_rs_ganesh_surface_mask_applies_to_draw(fGenID, fBounds, current.genID(), drawBounds);
}

void ClipStack::Mask::invalidate(GrProxyProvider* proxyProvider) {
    SkASSERT(proxyProvider);
    SkASSERT(fKey.isValid());
    proxyProvider->processInvalidUniqueKey(
            fKey, nullptr, GrProxyProvider::InvalidateGPUResource::kYes);
    fKey.reset();
}

ClipStack::SaveRecord::SaveRecord(const SkIRect& deviceBounds)
        : fInnerBounds(deviceBounds)
        , fOuterBounds(deviceBounds)
        , fShader(nullptr)
        , fStartingMaskIndex(0)
        , fStartingElementIndex(0)
        , fOldestValidIndex(0)
        , fDeferredSaveCount(0)
        , fStackOp(SkClipOp::kIntersect)
        , fState(ClipState::kWideOpen)
        , fGenID(kInvalidGenID) {}

ClipStack::SaveRecord::SaveRecord(const SaveRecord& prior,
                                  int startingMaskIndex,
                                  int startingElementIndex)
        : fInnerBounds(prior.fInnerBounds)
        , fOuterBounds(prior.fOuterBounds)
        , fShader(prior.fShader)
        , fStartingMaskIndex(startingMaskIndex)
        , fStartingElementIndex(startingElementIndex)
        , fOldestValidIndex(prior.fOldestValidIndex)
        , fDeferredSaveCount(0)
        , fStackOp(prior.fStackOp)
        , fState(prior.fState)
        , fGenID(kInvalidGenID) {
    SkASSERT(startingMaskIndex >= prior.fStartingMaskIndex);
    SkASSERT(startingElementIndex >= prior.fStartingElementIndex);
}

uint32_t ClipStack::SaveRecord::genID() const {
    if (fState == ClipState::kEmpty) {
        return kEmptyGenID;
    } else if (fState == ClipState::kWideOpen) {
        return kWideOpenGenID;
    } else {
        SkASSERT(fGenID != kEmptyGenID && fGenID != kWideOpenGenID);
        return fGenID;
    }
}

ClipStack::ClipState ClipStack::SaveRecord::state() const {
    if (fShader && fState != ClipState::kEmpty) {
        return ClipState::kComplex;
    }
    return fState;
}

bool ClipStack::SaveRecord::contains(const ClipStack::Draw& draw) const {
    return fInnerBounds.contains(draw.outerBounds());
}

bool ClipStack::SaveRecord::contains(const ClipStack::RawElement& element) const {
    return fInnerBounds.contains(element.outerBounds());
}

void ClipStack::SaveRecord::removeElements(RawElement::Stack* elements) {
    while (elements->count() > fStartingElementIndex) {
        elements->pop_back();
    }
}

void ClipStack::SaveRecord::restoreElements(RawElement::Stack* elements) {
    int i = elements->count() - 1;
    for (RawElement& e : elements->ritems()) {
        if (i < fOldestValidIndex) {
            break;
        }
        e.restoreValid(*this);
        --i;
    }
}

void ClipStack::SaveRecord::invalidateMasks(GrProxyProvider* proxyProvider, Mask::Stack* masks) {
    while (masks->count() > fStartingMaskIndex) {
        SkASSERT(masks->back().owner() == this && proxyProvider);
        masks->back().invalidate(proxyProvider);
        masks->pop_back();
    }
    SkASSERT(masks->empty() || masks->back().genID() != fGenID);
}

void ClipStack::SaveRecord::reset(const SkIRect& bounds) {
    SkASSERT(this->canBeUpdated());
    fOldestValidIndex = fStartingElementIndex;
    fOuterBounds = bounds;
    fInnerBounds = bounds;
    fStackOp = SkClipOp::kIntersect;
    fState = ClipState::kWideOpen;
    fShader = nullptr;
}

void ClipStack::SaveRecord::addShader(sk_sp<SkShader> shader) {
    SkASSERT(shader);
    SkASSERT(this->canBeUpdated());
    if (!fShader) {
        fShader = std::move(shader);
    } else {
        fShader = SkShaders::Blend(SkBlendMode::kSrcIn, std::move(shader), fShader);
    }
}

bool ClipStack::SaveRecord::addElement(RawElement&& toAdd, RawElement::Stack* elements) {
    SkASSERT((toAdd.shape().isEmpty() || !toAdd.outerBounds().isEmpty()) &&
             (toAdd.innerBounds().isEmpty() || toAdd.outerBounds().contains(toAdd.innerBounds())));
    SkASSERT(this->canBeUpdated());

    if (fState == ClipState::kEmpty) {
        return false;
    } else if (toAdd.shape().isEmpty()) {
        SkASSERT(toAdd.op() == SkClipOp::kIntersect);
        fState = ClipState::kEmpty;
        return true;
    }

    switch (get_clip_geometry(*this, toAdd)) {
        case ClipGeometry::kEmpty:
            fState = ClipState::kEmpty;
            return true;
        case ClipGeometry::kAOnly:
            return false;
        case ClipGeometry::kBOnly:
            this->replaceWithElement(std::move(toAdd), elements);
            return true;
        case ClipGeometry::kBoth:
            break;
    }

    if (fState == ClipState::kWideOpen) {
        this->replaceWithElement(std::move(toAdd), elements);
        return true;
    }

    SkIRect newOuter, newInner;
    skia_rs_ganesh_surface_update_save_record_bounds(clip_op_to_u8(fStackOp),
                                                     fOuterBounds,
                                                     fInnerBounds,
                                                     clip_op_to_u8(toAdd.op()),
                                                     toAdd.outerBounds(),
                                                     toAdd.innerBounds(),
                                                     &newOuter,
                                                     &newInner);
    fOuterBounds = newOuter;
    fInnerBounds = newInner;

    SkASSERT(!fOuterBounds.isEmpty() &&
             (fInnerBounds.isEmpty() || fOuterBounds.contains(fInnerBounds)));
    return this->appendElement(std::move(toAdd), elements);
}

bool ClipStack::SaveRecord::appendElement(RawElement&& toAdd, RawElement::Stack* elements) {
    int i = elements->count() - 1;
    int youngestValid = fStartingElementIndex - 1;
    int oldestValid = elements->count();
    RawElement* oldestActiveInvalid = nullptr;
    int oldestActiveInvalidIndex = elements->count();

    for (RawElement& existing : elements->ritems()) {
        if (i < fOldestValidIndex) {
            break;
        }
        existing.updateForElement(&toAdd, *this);

        if (toAdd.isInvalid()) {
            if (existing.isInvalid()) {
                fState = ClipState::kEmpty;
                return true;
            } else {
                return false;
            }
        } else if (existing.isInvalid()) {
            if (i >= fStartingElementIndex) {
                oldestActiveInvalid = &existing;
                oldestActiveInvalidIndex = i;
            }
        } else {
            oldestValid = i;
            if (i > youngestValid) {
                youngestValid = i;
            }
        }
        --i;
    }

    SkASSERT(oldestValid == elements->count() ||
             (oldestValid >= fOldestValidIndex && oldestValid < elements->count()));
    SkASSERT(youngestValid == fStartingElementIndex - 1 ||
             (youngestValid >= fStartingElementIndex && youngestValid < elements->count()));
    SkASSERT((oldestActiveInvalid && oldestActiveInvalidIndex >= fStartingElementIndex &&
              oldestActiveInvalidIndex < elements->count()) ||
             !oldestActiveInvalid);

    SkASSERT(oldestValid >= fOldestValidIndex);
    fOldestValidIndex = std::min(oldestValid, oldestActiveInvalidIndex);
    fState = oldestValid == elements->count() ? toAdd.clipType() : ClipState::kComplex;
    if (fStackOp == SkClipOp::kDifference && toAdd.op() == SkClipOp::kIntersect) {
        fStackOp = SkClipOp::kIntersect;
    }

    int targetCount = youngestValid + 1;
    if (!oldestActiveInvalid || oldestActiveInvalidIndex >= targetCount) {
        targetCount++;
        oldestActiveInvalid = nullptr;
    }
    while (elements->count() > targetCount) {
        SkASSERT(oldestActiveInvalid != &elements->back());
        elements->pop_back();
    }
    if (oldestActiveInvalid) {
        *oldestActiveInvalid = std::move(toAdd);
    } else if (elements->count() < targetCount) {
        elements->push_back(std::move(toAdd));
    } else {
        elements->back() = std::move(toAdd);
    }

    fGenID = skia_rs_ganesh_surface_next_clip_gen_id();
    return true;
}

void ClipStack::SaveRecord::replaceWithElement(RawElement&& toAdd, RawElement::Stack* elements) {
    fInnerBounds = toAdd.innerBounds();
    fOuterBounds = toAdd.outerBounds();
    fStackOp = toAdd.op();
    fState = toAdd.clipType();

    int targetCount = fStartingElementIndex + 1;
    while (elements->count() > targetCount) {
        elements->pop_back();
    }
    if (elements->count() < targetCount) {
        elements->push_back(std::move(toAdd));
    } else {
        elements->back() = std::move(toAdd);
    }

    SkASSERT(elements->count() == fStartingElementIndex + 1);
    fOldestValidIndex = fStartingElementIndex;
    fGenID = skia_rs_ganesh_surface_next_clip_gen_id();
}

static constexpr int kElementStackIncrement = 8;
static constexpr int kSaveStackIncrement = 8;
static constexpr int kMaskStackIncrement = 4;
static constexpr int kMaxAnalyticFPs = 4;
static constexpr int kNumStackMasks = 4;

ClipStack::ClipStack(const SkIRect& deviceBounds, const SkMatrix* ctm, bool forceAA)
        : fElements(kElementStackIncrement)
        , fSaves(kSaveStackIncrement)
        , fMasks(kMaskStackIncrement)
        , fDeviceBounds(deviceBounds)
        , fCTM(ctm)
        , fForceAA(forceAA) {
    fSaves.emplace_back(deviceBounds);
}

ClipStack::~ClipStack() {
    SkASSERT(fProxyProvider || fMasks.empty());
    if (fProxyProvider) {
        for (Mask& m : fMasks.ritems()) {
            m.invalidate(fProxyProvider);
        }
    }
}

void ClipStack::save() {
    SkASSERT(!fSaves.empty());
    fSaves.back().pushSave();
}

void ClipStack::restore() {
    SkASSERT(!fSaves.empty());
    SaveRecord& current = fSaves.back();
    if (current.popSave()) {
        return;
    }
    current.removeElements(&fElements);
    SkASSERT(fProxyProvider || fMasks.empty());
    if (fProxyProvider) {
        current.invalidateMasks(fProxyProvider, &fMasks);
    }
    fSaves.pop_back();
    fSaves.back().restoreElements(&fElements);
}

SkIRect ClipStack::getConservativeBounds() const {
    const SaveRecord& current = this->currentSaveRecord();
    return skia_rs_ganesh_surface_conservative_bounds(clip_state_to_u8(current.state()),
                                                      clip_op_to_u8(current.op()),
                                                      fDeviceBounds,
                                                      current.outerBounds(),
                                                      current.innerBounds());
}

GrClip::PreClipResult ClipStack::preApply(const SkRect& bounds, GrAA aa) const {
    Draw draw(bounds, fForceAA ? GrAA::kYes : aa);
    if (!draw.applyDeviceBounds(fDeviceBounds)) {
        return GrClip::Effect::kClippedOut;
    }

    const SaveRecord& cs = this->currentSaveRecord();
    if (cs.state() == ClipState::kEmpty) {
        return GrClip::Effect::kClippedOut;
    } else if (cs.state() == ClipState::kWideOpen) {
        SkASSERT(!cs.shader());
        return GrClip::Effect::kUnclipped;
    }

    switch (get_clip_geometry(cs, draw)) {
        case ClipGeometry::kEmpty:
            return GrClip::Effect::kClippedOut;
        case ClipGeometry::kBOnly:
            return cs.shader() ? GrClip::Effect::kClipped : GrClip::Effect::kUnclipped;
        case ClipGeometry::kAOnly:
            SkASSERT(false);
            [[fallthrough]];
        case ClipGeometry::kBoth: {
            SkASSERT(fElements.count() > 0);
            const RawElement& back = fElements.back();
            if (cs.state() == ClipState::kDeviceRect) {
                SkASSERT(back.clipType() == ClipState::kDeviceRect);
                return {back.shape().rect(), back.aa()};
            } else if (cs.state() == ClipState::kDeviceRRect) {
                SkASSERT(back.clipType() == ClipState::kDeviceRRect);
                return {back.shape().rrect(), back.aa()};
            } else {
                SkASSERT(cs.state() == ClipState::kComplex);
                return GrClip::Effect::kClipped;
            }
        }
    }
    SkUNREACHABLE;
}

GrClip::Effect ClipStack::apply(GrRecordingContext* rContext,
                                SurfaceDrawContext* sdc,
                                GrDrawOp* op,
                                GrAAType aa,
                                GrAppliedClip* out,
                                SkRect* bounds) const {
    if (!fProxyProvider) {
        fProxyProvider = rContext->priv().proxyProvider();
    }
    SkASSERT(fProxyProvider == rContext->priv().proxyProvider());
    const GrCaps* caps = rContext->priv().caps();

    Draw draw(*bounds, GrAA(fForceAA || aa != GrAAType::kNone));
    if (!draw.applyDeviceBounds(fDeviceBounds)) {
        return Effect::kClippedOut;
    }
    SkAssertResult(bounds->intersect(SkRect::Make(fDeviceBounds)));

    const SaveRecord& cs = this->currentSaveRecord();
    if (cs.state() == ClipState::kEmpty) {
        return Effect::kClippedOut;
    } else if (cs.state() == ClipState::kWideOpen) {
        SkASSERT(!cs.shader());
        return Effect::kUnclipped;
    }

    std::unique_ptr<GrFragmentProcessor> clipFP = nullptr;
    if (cs.shader()) {
        static const GrColorInfo kCoverageColorInfo{
                GrColorType::kUnknown, kPremul_SkAlphaType, nullptr};
        GrFPArgs args(sdc, &kCoverageColorInfo, sdc->surfaceProps(), GrFPArgs::Scope::kDefault);
        clipFP = GrFragmentProcessors::Make(cs.shader(), args, *fCTM);
        if (clipFP) {
            clipFP = GrFragmentProcessor::MulInputByChildAlpha(std::move(clipFP));
        }
    }

    switch (get_clip_geometry(cs, draw)) {
        case ClipGeometry::kEmpty:
            return Effect::kClippedOut;
        case ClipGeometry::kBOnly:
            if (clipFP) {
                out->addCoverageFP(std::move(clipFP));
                return Effect::kClipped;
            } else {
                return Effect::kUnclipped;
            }
        case ClipGeometry::kAOnly:
            SkASSERT(false);
            [[fallthrough]];
        case ClipGeometry::kBoth:
            SkASSERT(cs.state() == ClipState::kDeviceRect ||
                     cs.state() == ClipState::kDeviceRRect ||
                     cs.state() == ClipState::kComplex);
            break;
    }

    SkIRect scissorBounds;
    if (cs.op() == SkClipOp::kIntersect) {
        scissorBounds = cs.outerBounds();
    } else {
        scissorBounds =
                skia_rs_ganesh_surface_subtract_irect(draw.outerBounds(), cs.innerBounds(), true);
    }

    bool scissorIsNeeded = SkToBool(cs.shader());
    SkDEBUGCODE(bool opClippedInternally = false;)
    int remainingAnalyticFPs = kMaxAnalyticFPs;
    int maxWindowRectangles = sdc->maxWindowRectangles();
    GrWindowRectangles windowRects;
    STArray<kNumStackMasks, const Element*> elementsForMask;
    bool maskRequiresAA = false;
    auto atlasPathRenderer = rContext->priv().drawingManager()->getAtlasPathRenderer();

    int i = fElements.count();
    for (const RawElement& e : fElements.ritems()) {
        --i;
        if (i < cs.oldestElementIndex()) {
            break;
        } else if (e.isInvalid()) {
            continue;
        }

        switch (get_clip_geometry(e, draw)) {
            case ClipGeometry::kEmpty:
                return Effect::kClippedOut;
            case ClipGeometry::kBOnly:
                break;
            case ClipGeometry::kAOnly:
                SkASSERT(false);
                [[fallthrough]];
            case ClipGeometry::kBoth: {
                scissorIsNeeded = true;
                bool fullyApplied = false;
                SkASSERT(!e.shape().inverted());
                auto result = op->clipToShape(
                        sdc, e.op(), e.localToDevice(), e.shape(), GrAA(e.aa() == GrAA::kYes || fForceAA));
                if (result != GrDrawOp::ClipResult::kFail) {
                    if (result == GrDrawOp::ClipResult::kClippedOut) {
                        return Effect::kClippedOut;
                    }
                    if (result == GrDrawOp::ClipResult::kClippedGeometrically) {
                        bounds->intersect(SkRect::Make(e.outerBounds()));
                    }
                    fullyApplied = true;
                    SkDEBUGCODE(opClippedInternally = true;)
                }

                if (!fullyApplied) {
                    if (e.op() == SkClipOp::kIntersect) {
                        fullyApplied = e.innerBounds() == e.outerBounds() ||
                                       e.innerBounds().contains(scissorBounds);
                    } else {
                        if (!e.innerBounds().isEmpty() && windowRects.count() < maxWindowRectangles) {
                            windowRects.addWindow(e.innerBounds());
                            fullyApplied = e.innerBounds() == e.outerBounds();
                        }
                    }
                }

                if (!fullyApplied && remainingAnalyticFPs > 0) {
                    std::tie(fullyApplied, clipFP) =
                            analytic_clip_fp(e.asElement(), *caps->shaderCaps(), std::move(clipFP));
                    if (!fullyApplied && atlasPathRenderer) {
                        std::tie(fullyApplied, clipFP) = clip_atlas_fp(
                                sdc, op, atlasPathRenderer, scissorBounds, e.asElement(),
                                std::move(clipFP));
                    }
                    if (fullyApplied) {
                        remainingAnalyticFPs--;
                    }
                }

                if (!fullyApplied) {
                    elementsForMask.push_back(&e.asElement());
                    maskRequiresAA |= (e.aa() == GrAA::kYes);
                }
                break;
            }
        }
    }

    if (!scissorIsNeeded) {
        SkASSERT(elementsForMask.empty() && !clipFP);
        return Effect::kUnclipped;
    }

    if (cs.op() == SkClipOp::kIntersect && !elementsForMask.empty()) {
        SkAssertResult(scissorBounds.intersect(draw.outerBounds()));
    }
    if (!GrClip::IsInsideClip(scissorBounds, *bounds, draw.aa())) {
        out->hardClip().addScissor(scissorBounds, bounds);
    }
    if (!windowRects.empty()) {
        out->hardClip().addWindowRectangles(windowRects, GrWindowRectsState::Mode::kExclusive);
    }

    if (!elementsForMask.empty()) {
        bool stencilUnavailable =
                !sdc->asRenderTargetProxy()->canUseStencil(*rContext->priv().caps());
        bool hasSWMask = false;
        if (skia_rs_ganesh_surface_should_use_sw_mask(
                    sdc->numSamples(), sdc->canUseDynamicMSAA(), maskRequiresAA,
                    stencilUnavailable)) {
            std::tie(hasSWMask, clipFP) = GetSWMaskFP(
                    rContext, &fMasks, cs, scissorBounds, elementsForMask.begin(),
                    elementsForMask.size(), std::move(clipFP));
        }

        if (!hasSWMask) {
            if (stencilUnavailable) {
                SkDebugf("WARNING: Clip mask requires stencil, but stencil unavailable. "
                         "Draw will be ignored.\n");
                return Effect::kClippedOut;
            } else {
                render_stencil_mask(rContext, sdc, cs.genID(), scissorBounds,
                                    elementsForMask.begin(), elementsForMask.size(), out);
            }
        }
    }

    if (clipFP) {
        out->addCoverageFP(std::move(clipFP));
    }

    SkASSERT(out->doesClip() || opClippedInternally);
    return Effect::kClipped;
}

ClipStack::SaveRecord& ClipStack::writableSaveRecord(bool* wasDeferred) {
    SaveRecord& current = fSaves.back();
    if (current.canBeUpdated()) {
        *wasDeferred = false;
        return current;
    } else {
        SkAssertResult(current.popSave());
        *wasDeferred = true;
        return fSaves.emplace_back(current, fMasks.count(), fElements.count());
    }
}

void ClipStack::clipShader(sk_sp<SkShader> shader) {
    if (this->currentSaveRecord().state() == ClipState::kEmpty) {
        return;
    }
    bool wasDeferred;
    this->writableSaveRecord(&wasDeferred).addShader(std::move(shader));
}

void ClipStack::replaceClip(const SkIRect& rect) {
    bool wasDeferred;
    SaveRecord& save = this->writableSaveRecord(&wasDeferred);
    if (!wasDeferred) {
        save.removeElements(&fElements);
        save.invalidateMasks(fProxyProvider, &fMasks);
    }
    save.reset(fDeviceBounds);
    if (rect != fDeviceBounds) {
        this->clipRect(SkMatrix::I(), SkRect::Make(rect), GrAA::kNo, SkClipOp::kIntersect);
    }
}

void ClipStack::clip(RawElement&& element) {
    if (this->currentSaveRecord().state() == ClipState::kEmpty) {
        return;
    }
    element.simplify(fDeviceBounds, fForceAA);
    SkASSERT(!element.shape().inverted());
    if (element.shape().isEmpty()) {
        if (element.op() == SkClipOp::kDifference) {
            return;
        }
    }

    bool wasDeferred;
    SaveRecord& save = this->writableSaveRecord(&wasDeferred);
    SkDEBUGCODE(uint32_t oldGenID = save.genID();)
    SkDEBUGCODE(int elementCount = fElements.count();)
    if (!save.addElement(std::move(element), &fElements)) {
        if (wasDeferred) {
            SkASSERT(elementCount == fElements.count());
            fSaves.pop_back();
            fSaves.back().pushSave();
        } else {
            SkASSERT(oldGenID == save.genID());
        }
    } else {
        SkASSERT(oldGenID != save.genID() && save.genID() != kInvalidGenID);
        if (fProxyProvider && !wasDeferred) {
            save.invalidateMasks(fProxyProvider, &fMasks);
        }
    }
}

GrFPResult ClipStack::GetSWMaskFP(GrRecordingContext* context,
                                  Mask::Stack* masks,
                                  const SaveRecord& current,
                                  const SkIRect& bounds,
                                  const Element** elements,
                                  int count,
                                  std::unique_ptr<GrFragmentProcessor> clipFP) {
    GrProxyProvider* proxyProvider = context->priv().proxyProvider();
    GrSurfaceProxyView maskProxy;
    SkIRect maskBounds;

    for (const Mask& m : masks->ritems()) {
        if (m.genID() != current.genID()) {
            break;
        }
        if (m.appliesToDraw(current, bounds)) {
            maskProxy = proxyProvider->findCachedProxyWithColorTypeFallback(
                    m.key(), kClipMaskOrigin, GrColorType::kAlpha_8, 1);
            if (maskProxy) {
                maskBounds = m.bounds();
                break;
            }
        }
    }

    if (!maskProxy) {
        maskProxy = render_sw_mask(context, bounds, elements, count);
        if (!maskProxy) {
            return GrFPFailure(std::move(clipFP));
        }
        Mask& mask = masks->emplace_back(current, bounds);
        proxyProvider->assignUniqueKeyToProxy(mask.key(), maskProxy.asTextureProxy());
        maskBounds = bounds;
    }

    SkASSERT(maskProxy && maskProxy.origin() == kClipMaskOrigin);
    GrSamplerState samplerState(GrSamplerState::WrapMode::kClampToBorder,
                                GrSamplerState::Filter::kNearest);
    FfiSwMaskSampling samp{};
    skia_rs_ganesh_surface_compute_sw_mask_sampling(maskBounds, bounds, &samp);
    auto m = SkMatrix::Translate(samp.translate_x, samp.translate_y);
    auto fp = GrTextureEffect::MakeSubset(std::move(maskProxy), kPremul_SkAlphaType, m,
                                          samplerState, samp.subset, samp.domain,
                                          *context->priv().caps());
    fp = GrFragmentProcessor::DeviceSpace(std::move(fp));
    fp = GrBlendFragmentProcessor::Make<SkBlendMode::kDstIn>(std::move(fp), std::move(clipFP));
    return GrFPSuccess(std::move(fp));
}

// ============================================================================
// StencilMaskHelper
// ============================================================================

StencilMaskHelper::StencilMaskHelper(GrRecordingContext* rContext, SurfaceDrawContext* sdc)
        : fContext(rContext), fSDC(sdc), fClip(sdc->dimensions()) {}

bool StencilMaskHelper::init(const SkIRect& bounds,
                             uint32_t genID,
                             const GrWindowRectangles& windowRects,
                             int numFPs) {
    if (!fSDC->mustRenderClip(genID, bounds, numFPs)) {
        return false;
    }
    fClip.setStencilClip(genID);
    SkAssertResult(fClip.fixedClip().setScissor(bounds));
    if (!windowRects.empty()) {
        fClip.fixedClip().setWindowRectangles(windowRects, GrWindowRectsState::Mode::kExclusive);
    }
    fNumFPs = numFPs;
    return true;
}

void StencilMaskHelper::drawRect(const SkRect& rect,
                                 const SkMatrix& matrix,
                                 SkRegion::Op op,
                                 GrAA aa) {
    if (rect.isEmpty()) {
        return;
    }
    FfiStencilPassPlan plan{};
    skia_rs_ganesh_surface_get_stencil_passes(static_cast<uint8_t>(op), true, false, &plan);
    aa = GrAA(skia_rs_ganesh_surface_supported_stencil_aa(
            fSDC->numSamples(), fSDC->canUseDynamicMSAA()));

    if (!plan.draw_direct_to_clip) {
        draw_stencil_rect(fSDC, fClip.fixedClip(), &gDrawToStencil, matrix, rect, aa);
    }

    uint8_t passIds[2] = {plan.pass0, plan.pass1};
    for (uint8_t i = 0; i < plan.pass_count; ++i) {
        const GrUserStencilSettings* ss = resolve_stencil_pass_id(passIds[i]);
        if (plan.draw_direct_to_clip) {
            draw_stencil_rect(fSDC, fClip, ss, matrix, rect, aa);
        } else {
            draw_stencil_rect(fSDC, fClip, ss, SkMatrix::I(),
                              SkRect::Make(fClip.fixedClip().scissorRect()), aa);
        }
    }
}

bool StencilMaskHelper::drawPath(const SkPath& path,
                                 const SkMatrix& matrix,
                                 SkRegion::Op op,
                                 GrAA aa) {
    if (path.isEmpty()) {
        return true;
    }
    aa = GrAA(skia_rs_ganesh_surface_supported_stencil_aa(
            fSDC->numSamples(), fSDC->canUseDynamicMSAA()));
    GrAAType pathAAType = aa == GrAA::kYes ? GrAAType::kMSAA : GrAAType::kNone;
    PathRenderer::StencilSupport stencilSupport;

    bool fillInverted = path.isInverseFillType();
    SkTCopyOnFirstWrite<SkPath> clipPath(path);
    if (fillInverted) {
        clipPath.writable()->toggleInverseFillType();
    }

    GrStyledShape shape(*clipPath, GrStyle::SimpleFill());
    SkASSERT(!shape.inverseFilled());

    PathRenderer::CanDrawPathArgs canDrawArgs;
    canDrawArgs.fCaps = fContext->priv().caps();
    canDrawArgs.fProxy = fSDC->asRenderTargetProxy();
    canDrawArgs.fClipConservativeBounds = &fClip.fixedClip().scissorRect();
    canDrawArgs.fViewMatrix = &matrix;
    canDrawArgs.fShape = &shape;
    canDrawArgs.fPaint = nullptr;
    canDrawArgs.fSurfaceProps = &fSDC->surfaceProps();
    canDrawArgs.fAAType = pathAAType;
    canDrawArgs.fHasUserStencilSettings = false;

    auto pr = fContext->priv().drawingManager()->getPathRenderer(
            canDrawArgs, false, PathRendererChain::DrawType::kStencil, &stencilSupport);
    if (!pr) {
        return false;
    }

    FfiStencilPassPlan plan{};
    skia_rs_ganesh_surface_get_stencil_passes(
            static_cast<uint8_t>(op),
            stencilSupport == PathRenderer::kNoRestriction_StencilSupport,
            fillInverted,
            &plan);

    if (!plan.draw_direct_to_clip) {
        if (stencilSupport == PathRenderer::kNoRestriction_StencilSupport) {
            draw_stencil_path(fContext, fSDC, pr, fClip.fixedClip(),
                              fClip.fixedClip().scissorRect(), &gDrawToStencil, matrix, shape, aa);
        } else {
            stencil_clip_path(fContext, fSDC, pr, fClip.fixedClip(), matrix, shape, aa);
        }
    }

    uint8_t passIds[2] = {plan.pass0, plan.pass1};
    for (uint8_t i = 0; i < plan.pass_count; ++i) {
        const GrUserStencilSettings* ss = resolve_stencil_pass_id(passIds[i]);
        if (plan.draw_direct_to_clip) {
            draw_stencil_path(fContext, fSDC, pr, fClip, fClip.fixedClip().scissorRect(), ss,
                              matrix, shape, aa);
        } else {
            draw_stencil_rect(fSDC, fClip, ss, SkMatrix::I(),
                              SkRect::Make(fClip.fixedClip().scissorRect()), aa);
        }
    }
    return true;
}

bool StencilMaskHelper::drawShape(const GrShape& shape,
                                  const SkMatrix& matrix,
                                  SkRegion::Op op,
                                  GrAA aa) {
    if (shape.isRect() && !shape.inverted()) {
        this->drawRect(shape.rect(), matrix, op, aa);
        return true;
    }
    return this->drawPath(shape.asPath(), matrix, op, aa);
}

void StencilMaskHelper::clear(bool insideStencil) {
    if (fClip.fixedClip().hasWindowRectangles()) {
        draw_stencil_rect(fSDC, fClip.fixedClip(),
                          GrStencilSettings::SetClipBitSettings(insideStencil), SkMatrix::I(),
                          SkRect::Make(fClip.fixedClip().scissorRect()), GrAA::kNo);
    } else {
        fSDC->clearStencilClip(fClip.fixedClip().scissorRect(), insideStencil);
    }
}

void StencilMaskHelper::finish() {
    fSDC->setLastClip(fClip.stencilStackID(), fClip.fixedClip().scissorRect(), fNumFPs);
}

}  // namespace skgpu::ganesh

// ============================================================================
// GrBlurUtils
// ============================================================================

namespace GrBlurUtils {

static constexpr auto kMaskOrigin = kTopLeft_GrSurfaceOrigin;

static bool draw_mask(skgpu::ganesh::SurfaceDrawContext* sdc,
                      const GrClip* clip,
                      const SkMatrix& viewMatrix,
                      const SkIRect& maskBounds,
                      GrPaint&& paint,
                      GrSurfaceProxyView mask) {
    auto inverse = viewMatrix.invert();
    if (!inverse) {
        return false;
    }
    mask.concatSwizzle(skgpu::Swizzle("aaaa"));
    SkMatrix matrix = SkMatrix::Translate(-SkIntToScalar(maskBounds.fLeft),
                                          -SkIntToScalar(maskBounds.fTop));
    matrix.preConcat(viewMatrix);
    paint.setCoverageFragmentProcessor(
            GrTextureEffect::Make(std::move(mask), kUnknown_SkAlphaType, matrix));
    sdc->fillPixelsWithLocalMatrix(clip, std::move(paint), maskBounds, *inverse);
    return true;
}

static void mask_release_proc(void* addr, void*) { SkMaskBuilder::FreeImage(addr); }

static sk_sp<SkData> create_data(const SkIRect& drawRect, const SkIRect& origDevBounds) {
    FfiDrawRectData d = skia_rs_ganesh_surface_encode_draw_rect_data(drawRect, origDevBounds);
    return SkData::MakeWithCopy(&d, sizeof(d));
}

static SkIRect extract_draw_rect_from_data(SkData* data, const SkIRect& origDevBounds) {
    auto d = static_cast<const FfiDrawRectData*>(data->data());
    return skia_rs_ganesh_surface_decode_draw_rect_data(*d, origDevBounds);
}

static GrSurfaceProxyView sw_create_filtered_mask(GrRecordingContext* rContext,
                                                  const SkMatrix& viewMatrix,
                                                  const GrStyledShape& shape,
                                                  const SkMaskFilter* filter,
                                                  const SkIRect& unclippedDevShapeBounds,
                                                  const SkIRect& clipBounds,
                                                  SkIRect* drawRect,
                                                  skgpu::UniqueKey* key) {
    SkASSERT(filter);
    SkASSERT(!shape.style().applies());
    auto threadSafeCache = rContext->priv().threadSafeCache();
    GrSurfaceProxyView filteredMaskView;
    sk_sp<SkData> data;

    if (key->isValid()) {
        std::tie(filteredMaskView, data) = threadSafeCache->findWithData(*key);
    }

    if (filteredMaskView) {
        SkASSERT(data);
        SkASSERT(kMaskOrigin == filteredMaskView.origin());
        *drawRect = extract_draw_rect_from_data(data.get(), unclippedDevShapeBounds);
    } else {
        SkStrokeRec::InitStyle fillOrHairline = shape.style().isSimpleHairline()
                                                        ? SkStrokeRec::kHairline_InitStyle
                                                        : SkStrokeRec::kFill_InitStyle;
        SkPath devPath = shape.asPath().makeTransform(viewMatrix);
        const auto raw = SkPathPriv::Raw(devPath, SkResolveConvexity::kYes);
        if (!raw) {
            return {};
        }

        SkMaskBuilder srcM, dstM;
        if (!skcpu::DrawToMask(*raw, clipBounds, filter, &viewMatrix, &srcM,
                               SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode,
                               fillOrHairline)) {
            return {};
        }
        SkAutoMaskFreeImage autoSrc(srcM.image());
        SkASSERT(SkMask::kA8_Format == srcM.fFormat);
        if (!as_MFB(filter)->filterMask(&dstM, srcM, viewMatrix, nullptr)) {
            return {};
        }
        SkAutoMaskFreeImage autoDst(dstM.image());
        if (skia_rs_ganesh_surface_blur_quick_reject(clipBounds, dstM.fBounds)) {
            return {};
        }

        std::optional<GrMippedBitmap> bm = GrMippedBitmap::Make(
                SkImageInfo::MakeA8(dstM.fBounds.width(), dstM.fBounds.height()),
                autoDst.release(), dstM.fRowBytes, mask_release_proc, nullptr);
        if (!bm) {
            return {};
        }
        std::tie(filteredMaskView, std::ignore) = GrMakeUncachedBitmapProxyView(
                rContext, bm.value(), skgpu::Mipmapped::kNo, SkBackingFit::kApprox);
        if (!filteredMaskView) {
            return {};
        }
        SkASSERT(kMaskOrigin == filteredMaskView.origin());
        *drawRect = dstM.fBounds;

        if (key->isValid()) {
            key->setCustomData(create_data(*drawRect, unclippedDevShapeBounds));
            std::tie(filteredMaskView, data) = threadSafeCache->addWithData(*key, filteredMaskView);
            *drawRect = extract_draw_rect_from_data(data.get(), unclippedDevShapeBounds);
        }
    }
    return filteredMaskView;
}

static std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> create_mask_GPU(
        GrRecordingContext* rContext,
        const SkIRect& maskRect,
        const SkMatrix& origViewMatrix,
        const GrStyledShape& shape,
        int sampleCnt) {
    SkSurfaceProps defaultSurfaceProps;
    auto approxSize = skgpu::GetApproxSize(maskRect.size());
    auto sdc = skgpu::ganesh::SurfaceDrawContext::MakeWithFallback(
            rContext, GrColorType::kAlpha_8, nullptr, SkBackingFit::kExact, approxSize,
            defaultSurfaceProps, sampleCnt, skgpu::Mipmapped::kNo, GrProtected::kNo, kMaskOrigin);
    if (!sdc) {
        return nullptr;
    }
    sdc->clear(SK_PMColor4fTRANSPARENT);
    GrPaint maskPaint;
    maskPaint.setCoverageSetOpXPFactory(SkRegion::kReplace_Op);
    GrFixedClip clip(sdc->dimensions(), SkIRect::MakeWH(maskRect.width(), maskRect.height()));
    SkMatrix viewMatrix = origViewMatrix;
    viewMatrix.postTranslate(-SkIntToScalar(maskRect.fLeft), -SkIntToScalar(maskRect.fTop));
    sdc->drawShape(&clip, std::move(maskPaint), GrAA::kYes, viewMatrix, GrStyledShape(shape));
    return sdc;
}

static bool get_shape_and_clip_bounds(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const GrClip* clip,
                                      const GrStyledShape& shape,
                                      const SkMatrix& matrix,
                                      SkIRect* unclippedDevShapeBounds,
                                      SkIRect* devClipBounds) {
    *devClipBounds =
            clip ? clip->getConservativeBounds() : SkIRect::MakeWH(sdc->width(), sdc->height());
    float m9[9];
    matrix.get9(m9);
    SkRect styledBounds = shape.inverseFilled() ? SkRect::MakeEmpty() : shape.styledBounds();
    if (!skia_rs_ganesh_surface_unclipped_shape_dev_bounds(
                shape.inverseFilled(), styledBounds, m9, unclippedDevShapeBounds)) {
        *unclippedDevShapeBounds = SkIRect::MakeEmpty();
        return false;
    }
    return true;
}

static bool can_filter_mask(const SkMaskFilterBase* maskFilter,
                            const GrStyledShape&,
                            const SkIRect& devSpaceShapeBounds,
                            const SkIRect& clipBounds,
                            const SkMatrix& ctm,
                            SkIRect* maskRect) {
    if (maskFilter->type() != SkMaskFilterBase::Type::kBlur) {
        return false;
    }
    auto bmf = static_cast<const SkBlurMaskFilterImpl*>(maskFilter);
    SkScalar xformedSigma = bmf->computeXformedDeviceSigma(ctm);
    SkIRect outMask;
    bool ok = skia_rs_ganesh_surface_can_filter_mask_blur(
            xformedSigma, devSpaceShapeBounds, clipBounds, &outMask);
    if (maskRect) {
        *maskRect = outMask;
    }
    return ok;
}

static std::unique_ptr<GrFragmentProcessor> create_profile_effect(GrRecordingContext* rContext,
                                                                  const FfiCircleProfilePlan& plan) {
    auto threadSafeCache = rContext->priv().threadSafeCache();
    static constexpr int kProfileTextureWidth = 512;
    SkMatrix texM = SkMatrix::Scale(kProfileTextureWidth, 1.f);

    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey key;
    skgpu::UniqueKey::Builder builder(&key, kDomain, 1, "1-D Circular Blur");
    builder[0] = plan.key_fixed;
    builder.finish();

    GrSurfaceProxyView profileView = threadSafeCache->find(key);
    if (profileView) {
        SkASSERT(profileView.asTextureProxy());
        SkASSERT(profileView.origin() == kTopLeft_GrSurfaceOrigin);
        return GrTextureEffect::Make(std::move(profileView), kPremul_SkAlphaType, texM);
    }

    SkBitmap bm;
    if (plan.use_half_plane_approx) {
        bm = skgpu::CreateHalfPlaneProfile(kProfileTextureWidth);
    } else {
        SkScalar scale = kProfileTextureWidth / plan.texture_radius;
        bm = skgpu::CreateCircleProfile(
                plan.effective_sigma * scale, plan.circle_r * scale, kProfileTextureWidth);
    }

    profileView = std::get<0>(GrMakeUncachedBitmapProxyView(rContext, GrMippedBitmap(bm)));
    if (!profileView) {
        return nullptr;
    }
    profileView = threadSafeCache->add(key, profileView);
    return GrTextureEffect::Make(std::move(profileView), kPremul_SkAlphaType, texM);
}

std::unique_ptr<GrFragmentProcessor> MakeCircleBlur(GrRecordingContext* context,
                                                    const SkRect& circle,
                                                    float sigma) {
    FfiCircleProfilePlan plan{};
    skia_rs_ganesh_surface_plan_circle_profile(circle, sigma, &plan);
    if (!plan.valid) {
        return nullptr;
    }

    std::unique_ptr<GrFragmentProcessor> profile = create_profile_effect(context, plan);
    if (!profile) {
        return nullptr;
    }

    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            "uniform shader blurProfile;"
            "uniform half4 circleData;"
            "half4 main(float2 xy) {"
                "half2 vec = half2((sk_FragCoord.xy - circleData.xy) * circleData.w);"
                "half dist = length(vec) + (0.5 - circleData.z) * circleData.w;"
                "return blurProfile.eval(half2(dist, 0.5)).aaaa;"
            "}");

    SkV4 circleData = {
            plan.circle_data[0], plan.circle_data[1], plan.circle_data[2], plan.circle_data[3]};
    auto circleBlurFP = GrSkSLFP::Make(effect, "CircleBlur", nullptr,
                                       GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                                       "blurProfile", GrSkSLFP::IgnoreOptFlags(std::move(profile)),
                                       "circleData", circleData);
    return GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(circleBlurFP), nullptr);
}

static std::unique_ptr<GrFragmentProcessor> make_rect_integral_fp(GrRecordingContext* rContext,
                                                                  float sixSigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(sixSigma / 6.f));
    auto threadSafeCache = rContext->priv().threadSafeCache();
    int width = skgpu::ComputeIntegralTableWidth(sixSigma);

    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey key;
    skgpu::UniqueKey::Builder builder(&key, kDomain, 1, "Rect Blur Mask");
    builder[0] = width;
    builder.finish();

    SkMatrix m = SkMatrix::Scale(width / sixSigma, 1.f);
    GrSurfaceProxyView view = threadSafeCache->find(key);
    if (view) {
        SkASSERT(view.origin() == kTopLeft_GrSurfaceOrigin);
        return GrTextureEffect::Make(
                std::move(view), kPremul_SkAlphaType, m, GrSamplerState::Filter::kLinear);
    }

    SkBitmap bm = skgpu::CreateIntegralTable(width);
    if (bm.empty()) {
        return {};
    }
    view = std::get<0>(GrMakeUncachedBitmapProxyView(rContext, GrMippedBitmap(bm)));
    if (!view) {
        return {};
    }
    view = threadSafeCache->add(key, view);
    SkASSERT(view.origin() == kTopLeft_GrSurfaceOrigin);
    return GrTextureEffect::Make(
            std::move(view), kPremul_SkAlphaType, m, GrSamplerState::Filter::kLinear);
}

std::unique_ptr<GrFragmentProcessor> MakeRectBlur(GrRecordingContext* context,
                                                  const GrShaderCaps& caps,
                                                  const SkRect& srcRect,
                                                  const std::optional<SkRect>& devRect,
                                                  const SkMatrix& viewMatrix,
                                                  float transformedSigma) {
    SkASSERT(srcRect.isSorted());
    if (skgpu::BlurIsEffectivelyIdentity(transformedSigma)) {
        return nullptr;
    }

    SkMatrix invM;
    SkRect rect;
    if (devRect.has_value()) {
        invM = SkMatrix::I();
        rect = *devRect;
    } else if (viewMatrix.rectStaysRect()) {
        SkASSERT(viewMatrix.preservesRightAngles());
        invM = SkMatrix::I();
        SkAssertResult(viewMatrix.mapRect(&rect, srcRect));
    } else {
        SkMatrix m;
        SkSize scale;
        if (!viewMatrix.decomposeScale(&scale, &m)) {
            return nullptr;
        }
        if (auto inv = m.invert()) {
            invM = *inv;
        } else {
            return nullptr;
        }
        rect = {srcRect.left() * scale.width(),
                srcRect.top() * scale.height(),
                srcRect.right() * scale.width(),
                srcRect.bottom() * scale.height()};
    }

    FfiRectBlurPlan plan{};
    skia_rs_ganesh_surface_plan_rect_blur(rect, caps.fFloatIs32Bits, transformedSigma, &plan);
    if (!plan.valid) {
        return nullptr;
    }

    std::unique_ptr<GrFragmentProcessor> integral = make_rect_integral_fp(context, plan.six_sigma);
    if (!integral) {
        return nullptr;
    }

    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            "uniform shader integral;"
            "uniform float4 rect;"
            "uniform int isFast;"
            "half4 main(float2 pos) {"
                "half xCoverage, yCoverage;"
                "if (bool(isFast)) {"
                    "half2 xy = max(half2(rect.LT - pos), half2(pos - rect.RB));"
                    "xCoverage = integral.eval(half2(xy.x, 0.5)).a;"
                    "yCoverage = integral.eval(half2(xy.y, 0.5)).a;"
                "} else {"
                    "half4 rect = half4(half2(rect.LT - pos), half2(pos - rect.RB));"
                    "xCoverage = 1 - integral.eval(half2(rect.L, 0.5)).a"
                                  "- integral.eval(half2(rect.R, 0.5)).a;"
                    "yCoverage = 1 - integral.eval(half2(rect.T, 0.5)).a"
                                  "- integral.eval(half2(rect.B, 0.5)).a;"
                "}"
                "return half4(xCoverage * yCoverage);"
            "}");

    std::unique_ptr<GrFragmentProcessor> fp = GrSkSLFP::Make(
            effect, "RectBlur", nullptr, GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
            "integral", GrSkSLFP::IgnoreOptFlags(std::move(integral)),
            "rect", plan.inset_rect,
            "isFast", GrSkSLFP::Specialize<int>(plan.is_fast));
    fp = GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(fp), nullptr);
    if (!invM.isIdentity()) {
        fp = GrMatrixEffect::Make(invM, std::move(fp));
    }
    return GrFragmentProcessor::DeviceSpace(std::move(fp));
}

static constexpr auto kBlurredRRectMaskOrigin = kTopLeft_GrSurfaceOrigin;

static void extract_rrect_radii8(const SkRRect& rr, float out[8]) {
    const SkVector ul = rr.radii(SkRRect::kUpperLeft_Corner);
    const SkVector ur = rr.radii(SkRRect::kUpperRight_Corner);
    const SkVector lr = rr.radii(SkRRect::kLowerRight_Corner);
    const SkVector ll = rr.radii(SkRRect::kLowerLeft_Corner);
    out[0] = ul.fX; out[1] = ul.fY;
    out[2] = ur.fX; out[3] = ur.fY;
    out[4] = lr.fX; out[5] = lr.fY;
    out[6] = ll.fX; out[7] = ll.fY;
}

static void make_blurred_rrect_key(skgpu::UniqueKey* key,
                                   const SkRRect& rrectToDraw,
                                   float xformedSigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(xformedSigma));
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    float radii8[8];
    extract_rrect_radii8(rrectToDraw, radii8);
    uint32_t words[9];
    skia_rs_ganesh_surface_blurred_rrect_key_words(xformedSigma, radii8, words);
    skgpu::UniqueKey::Builder builder(key, kDomain, 9, "RoundRect Blur Mask");
    for (int i = 0; i < 9; ++i) {
        builder[i] = words[i];
    }
    builder.finish();
}

static bool fillin_view_on_gpu(GrDirectContext* dContext,
                               const GrSurfaceProxyView& lazyView,
                               GrThreadSafeCache::Trampoline* trampoline,
                               const SkRRect& rrectToDraw,
                               const SkISize& dimensions,
                               float xformedSigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(xformedSigma));
    SkSurfaceProps defaultSurfaceProps;
    std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> sdc =
            skgpu::ganesh::SurfaceDrawContext::MakeWithFallback(
                    dContext, GrColorType::kAlpha_8, nullptr, SkBackingFit::kExact, dimensions,
                    defaultSurfaceProps, 1, skgpu::Mipmapped::kNo, GrProtected::kNo,
                    kBlurredRRectMaskOrigin);
    if (!sdc) {
        return false;
    }
    GrPaint paint;
    sdc->clear(SK_PMColor4fTRANSPARENT);
    sdc->drawRRect(
            nullptr, std::move(paint), GrAA::kYes, SkMatrix::I(), rrectToDraw, GrStyle::SimpleFill());

    GrSurfaceProxyView srcView = sdc->readSurfaceView();
    SkASSERT(srcView.asTextureProxy());
    auto rtc2 = GaussianBlur(dContext, std::move(srcView), sdc->colorInfo().colorType(),
                             sdc->colorInfo().alphaType(), nullptr, SkIRect::MakeSize(dimensions),
                             SkIRect::MakeSize(dimensions), xformedSigma, xformedSigma,
                             SkTileMode::kClamp, SkBackingFit::kExact);
    if (!rtc2 || !rtc2->readSurfaceView()) {
        return false;
    }
    auto view = rtc2->readSurfaceView();
    SkASSERT(view.swizzle() == lazyView.swizzle());
    SkASSERT(view.origin() == lazyView.origin());
    trampoline->fProxy = view.asTextureProxyRef();
    return true;
}

static GrSurfaceProxyView create_mask_on_cpu(GrRecordingContext* rContext,
                                             const SkRRect& rrectToDraw,
                                             const SkISize& dimensions,
                                             float xformedSigma) {
    SkBitmap result = skgpu::CreateRRectBlurMask(rrectToDraw, dimensions, xformedSigma);
    if (result.empty()) {
        return {};
    }
    auto view = std::get<0>(GrMakeUncachedBitmapProxyView(rContext, GrMippedBitmap(result)));
    if (!view) {
        return {};
    }
    SkASSERT(view.origin() == kBlurredRRectMaskOrigin);
    return view;
}

static std::unique_ptr<GrFragmentProcessor> find_or_create_rrect_blur_mask_fp(
        GrRecordingContext* rContext,
        const SkRRect& rrectToDraw,
        const SkISize& dimensions,
        float xformedSigma) {
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(xformedSigma));
    skgpu::UniqueKey key;
    make_blurred_rrect_key(&key, rrectToDraw, xformedSigma);
    auto threadSafeCache = rContext->priv().threadSafeCache();
    auto m = SkMatrix::Scale(dimensions.width(), dimensions.height());

    GrSurfaceProxyView view;
    if (GrDirectContext* dContext = rContext->asDirectContext()) {
        auto [lazyView, trampoline] = GrThreadSafeCache::CreateLazyView(
                dContext, GrColorType::kAlpha_8, dimensions, kBlurredRRectMaskOrigin,
                SkBackingFit::kExact);
        if (!lazyView) {
            return nullptr;
        }
        view = threadSafeCache->findOrAdd(key, lazyView);
        if (view != lazyView) {
            SkASSERT(view.asTextureProxy());
            SkASSERT(view.origin() == kBlurredRRectMaskOrigin);
            return GrTextureEffect::Make(std::move(view), kPremul_SkAlphaType, m);
        }
        if (!fillin_view_on_gpu(
                    dContext, lazyView, trampoline.get(), rrectToDraw, dimensions, xformedSigma)) {
            threadSafeCache->remove(key);
            return nullptr;
        }
    } else {
        view = threadSafeCache->find(key);
        if (view) {
            SkASSERT(view.asTextureProxy());
            SkASSERT(view.origin() == kBlurredRRectMaskOrigin);
            return GrTextureEffect::Make(std::move(view), kPremul_SkAlphaType, m);
        }
        view = create_mask_on_cpu(rContext, rrectToDraw, dimensions, xformedSigma);
        if (!view) {
            return nullptr;
        }
        view = threadSafeCache->add(key, view);
    }

    SkASSERT(view.asTextureProxy());
    SkASSERT(view.origin() == kBlurredRRectMaskOrigin);
    return GrTextureEffect::Make(std::move(view), kPremul_SkAlphaType, m);
}

std::unique_ptr<GrFragmentProcessor> MakeRRectBlur(GrRecordingContext* context,
                                                   float sigma,
                                                   float xformedSigma,
                                                   const SkRRect& srcRRect,
                                                   const SkRRect& devRRect) {
    SkASSERTF(!SkRRectPriv::IsCircle(devRRect),
              "Unexpected circle. %d\n\t%s\n\t%s",
              SkRRectPriv::IsCircle(srcRRect),
              srcRRect.dumpToString(true).c_str(),
              devRRect.dumpToString(true).c_str());
    SkASSERTF(!devRRect.isRect(),
              "Unexpected rect. %d\n\t%s\n\t%s",
              srcRRect.isRect(),
              srcRRect.dumpToString(true).c_str(),
              devRRect.dumpToString(true).c_str());

    if (!SkRRectPriv::IsSimpleCircular(devRRect)) {
        return nullptr;
    }
    if (skgpu::BlurIsEffectivelyIdentity(xformedSigma)) {
        return nullptr;
    }

    SkRRect rrectToDraw;
    SkISize dimensions;
    SkScalar ignored[kBlurRRectMaxDivisions];
    if (!ComputeBlurredRRectParams(srcRRect, devRRect, sigma, xformedSigma, &rrectToDraw,
                                   &dimensions, ignored, ignored, ignored, ignored)) {
        return nullptr;
    }

    std::unique_ptr<GrFragmentProcessor> maskFP =
            find_or_create_rrect_blur_mask_fp(context, rrectToDraw, dimensions, xformedSigma);
    if (!maskFP) {
        return nullptr;
    }

    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            "uniform shader ninePatchFP;"
            "uniform half cornerRadius;"
            "uniform float4 proxyRect;"
            "uniform half blurRadius;"
            "half4 main(float2 xy) {"
                "float2 translatedFragPosFloat = sk_FragCoord.xy - proxyRect.LT;"
                "float2 proxyCenter = (proxyRect.RB - proxyRect.LT) * 0.5;"
                "half edgeSize = 2.0 * blurRadius + cornerRadius + 0.5;"
                "translatedFragPosFloat -= proxyCenter;"
                "half2 fragDirection = half2(sign(translatedFragPosFloat));"
                "translatedFragPosFloat = abs(translatedFragPosFloat);"
                "half2 translatedFragPosHalf = half2(translatedFragPosFloat - (proxyCenter - edgeSize));"
                "translatedFragPosHalf = max(translatedFragPosHalf, 0);"
                "translatedFragPosHalf *= fragDirection;"
                "translatedFragPosHalf += half2(edgeSize);"
                "half2 proxyDims = half2(2.0 * edgeSize);"
                "half2 texCoord = translatedFragPosHalf / proxyDims;"
                "return ninePatchFP.eval(texCoord).aaaa;"
            "}");

    float cornerRadius = SkRRectPriv::GetSimpleRadii(devRRect).fX;
    float blurRadius = 0.0f;
    SkRect proxyRect;
    skia_rs_ganesh_surface_rrect_blur_uniforms(
            devRRect.getBounds(), xformedSigma, &blurRadius, &proxyRect);

    auto rrectBlurFP = GrSkSLFP::Make(effect, "RRectBlur", nullptr,
                                      GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                                      "ninePatchFP", GrSkSLFP::IgnoreOptFlags(std::move(maskFP)),
                                      "cornerRadius", cornerRadius,
                                      "proxyRect", proxyRect,
                                      "blurRadius", blurRadius);
    return GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(rrectBlurFP), nullptr);
}

static bool direct_filter_mask(GrRecordingContext* context,
                               const SkMaskFilterBase* maskFilter,
                               skgpu::ganesh::SurfaceDrawContext* sdc,
                               GrPaint&& paint,
                               const GrClip* clip,
                               const SkMatrix& viewMatrix,
                               const GrStyledShape& shape) {
    SkASSERT(sdc);
    if (maskFilter->type() != SkMaskFilterBase::Type::kBlur) {
        return false;
    }
    auto bmf = static_cast<const SkBlurMaskFilterImpl*>(maskFilter);
    if (bmf->blurStyle() != kNormal_SkBlurStyle) {
        return false;
    }
    if (!shape.style().isSimpleFill()) {
        return false;
    }

    SkScalar xformedSigma = bmf->computeXformedDeviceSigma(viewMatrix);
    if (skgpu::BlurIsEffectivelyIdentity(xformedSigma)) {
        sdc->drawShape(clip, std::move(paint), GrAA::kYes, viewMatrix, GrStyledShape(shape));
        return true;
    }

    SkRRect srcRRect;
    bool inverted;
    if (!shape.asRRect(&srcRRect, &inverted) || inverted) {
        return false;
    }

    std::unique_ptr<GrFragmentProcessor> fp;
    auto devRRect = srcRRect.transform(viewMatrix);
    bool devRRectIsRect = devRRect.has_value() && (*devRRect).isRect();
    bool devRRectIsCircle = devRRect.has_value() && SkRRectPriv::IsCircle(*devRRect);
    bool canBeRect = (srcRRect.isRect() && viewMatrix.preservesRightAngles()) || devRRectIsRect;
    bool canBeCircle =
            (SkRRectPriv::IsCircle(srcRRect) && viewMatrix.isSimilarity()) || devRRectIsCircle;

    if (canBeRect || canBeCircle) {
        if (canBeRect) {
            fp = MakeRectBlur(context, *context->priv().caps()->shaderCaps(), srcRRect.rect(),
                              devRRectIsRect ? std::optional((*devRRect).rect()) : std::nullopt,
                              viewMatrix, xformedSigma);
        } else {
            SkRect devBounds;
            if (devRRectIsCircle) {
                devBounds = devRRect->getBounds();
            } else {
                SkPoint center = viewMatrix.mapPoint(srcRRect.getBounds().center());
                SkScalar radius = viewMatrix.mapVector(0, srcRRect.width() / 2.f).length();
                devBounds = {center.x() - radius, center.y() - radius,
                             center.x() + radius, center.y() + radius};
            }
            fp = MakeCircleBlur(context, devBounds, xformedSigma);
        }
        if (!fp) {
            return false;
        }

        SkScalar scaleX, scaleY;
        if (viewMatrix.isScaleTranslate()) {
            scaleX = viewMatrix.getScaleX();
            scaleY = viewMatrix.getScaleY();
        } else {
            SkSize scale;
            if (!viewMatrix.decomposeScale(&scale, nullptr)) {
                return false;
            }
            scaleX = scale.width();
            scaleY = scale.height();
        }
        SkScalar outsetX = 0.0f, outsetY = 0.0f;
        skia_rs_ganesh_surface_direct_blur_src_outset(xformedSigma, scaleX, scaleY, &outsetX, &outsetY);
        SkRect srcProxyRect = srcRRect.rect().makeOutset(outsetX, outsetY);
        paint.setCoverageFragmentProcessor(std::move(fp));
        sdc->drawRect(clip, std::move(paint), GrAA::kNo, viewMatrix, srcProxyRect);
        return true;
    }

    if (!viewMatrix.rectStaysRect()) {
        return false;
    }
    if (!devRRect.has_value() || !SkRRectPriv::AllCornersCircular(*devRRect)) {
        return false;
    }

    fp = MakeRRectBlur(context, bmf->sigma(), xformedSigma, srcRRect, *devRRect);
    if (!fp) {
        return false;
    }

    if (!bmf->ignoreXform()) {
        SkRect srcProxyRect = srcRRect.rect();
        srcProxyRect.outset(3.0f * bmf->sigma(), 3.0f * bmf->sigma());
        paint.setCoverageFragmentProcessor(std::move(fp));
        sdc->drawRect(clip, std::move(paint), GrAA::kNo, viewMatrix, srcProxyRect);
    } else {
        auto inverse = viewMatrix.invert();
        if (!inverse) {
            return false;
        }
        float extra = 0.0f;
        SkRect proxyRectF;
        skia_rs_ganesh_surface_rrect_blur_uniforms(devRRect->rect(), xformedSigma, &extra, &proxyRectF);
        SkIRect proxyBounds = proxyRectF.roundOut();
        paint.setCoverageFragmentProcessor(std::move(fp));
        sdc->fillPixelsWithLocalMatrix(clip, std::move(paint), proxyBounds, *inverse);
    }
    return true;
}

static bool compute_key_and_clip_bounds(skgpu::UniqueKey* maskKey,
                                        SkIRect* boundsForClip,
                                        const GrCaps* caps,
                                        const SkMatrix& viewMatrix,
                                        bool inverseFilled,
                                        const SkMaskFilterBase* maskFilter,
                                        const GrStyledShape& shape,
                                        const SkIRect& unclippedDevShapeBounds,
                                        const SkIRect& devClipBounds) {
    SkASSERT(maskFilter);
    *boundsForClip = devClipBounds;

#ifndef SK_DISABLE_MASKFILTERED_MASK_CACHING
    SkMaskFilterBase::BlurRec rec;
    bool isBlur = as_MFB(maskFilter)->asABlur(&rec);
    bool canAttempt = !inverseFilled && viewMatrix.preservesAxisAlignment() &&
                      shape.hasUnstyledKey() && isBlur &&
                      maskFilter->type() == SkMaskFilterBase::Type::kBlur;
    float xformedSigma = canAttempt
                                 ? static_cast<const SkBlurMaskFilterImpl*>(maskFilter)
                                           ->computeXformedDeviceSigma(viewMatrix)
                                 : 0.0f;
    float vm9[9];
    viewMatrix.get9(vm9);
    FfiMaskCacheKeyPlan plan{};
    skia_rs_ganesh_surface_plan_mask_cache_and_key(canAttempt,
                                                   xformedSigma,
                                                   isBlur ? static_cast<uint32_t>(rec.fStyle) : 0,
                                                   isBlur ? rec.fSigma : 0.0f,
                                                   shape.style().isSimpleHairline(),
                                                   static_cast<uint32_t>(shape.style().strokeRec().getCap()),
                                                   vm9,
                                                   unclippedDevShapeBounds,
                                                   devClipBounds,
                                                   caps->maxTextureSize(),
                                                   &plan);
    if (plan.clipped_out) {
        return false;
    }
    *boundsForClip = plan.bounds_for_clip;
    if (plan.use_cache) {
        static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
        skgpu::UniqueKey::Builder builder(
                maskKey, kDomain, 5 + 2 + shape.unstyledKeySize(), "Mask Filtered Masks");
        for (int i = 0; i < 7; ++i) {
            builder[i] = plan.key_prefix[i];
        }
        shape.writeUnstyledKey(&builder[7]);
    }
#endif
    return true;
}

static GrSurfaceProxyView filter_mask(GrRecordingContext* context,
                                      const SkMaskFilterBase* maskFilter,
                                      GrSurfaceProxyView srcView,
                                      GrColorType srcColorType,
                                      SkAlphaType srcAlphaType,
                                      const SkMatrix& ctm,
                                      const SkIRect& maskRect) {
    if (maskFilter->type() != SkMaskFilterBase::Type::kBlur) {
        return {};
    }
    auto bmf = static_cast<const SkBlurMaskFilterImpl*>(maskFilter);
    const SkIRect clipRect = SkIRect::MakeWH(maskRect.width(), maskRect.height());
    SkScalar xformedSigma = bmf->computeXformedDeviceSigma(ctm);
    bool isNormalBlur = (kNormal_SkBlurStyle == bmf->blurStyle());
    auto srcBounds = SkIRect::MakeSize(srcView.proxy()->dimensions());

    auto surfaceDrawContext = GaussianBlur(context, srcView, srcColorType, srcAlphaType, nullptr,
                                           clipRect, srcBounds, xformedSigma, xformedSigma,
                                           SkTileMode::kClamp);
    if (!surfaceDrawContext || !surfaceDrawContext->asTextureProxy()) {
        return {};
    }

    if (!isNormalBlur) {
        GrPaint paint;
        paint.setCoverageFragmentProcessor(GrTextureEffect::Make(std::move(srcView), srcAlphaType));
        SkRegion::Op regionOp = u8_to_region_op(
                skia_rs_ganesh_surface_blur_style_to_region_op(
                        static_cast<uint8_t>(bmf->blurStyle())));
        paint.setCoverageSetOpXPFactory(regionOp);
        surfaceDrawContext->fillPixelsWithLocalMatrix(
                nullptr, std::move(paint), clipRect, SkMatrix::I());
    }
    return surfaceDrawContext->readSurfaceView();
}

static GrSurfaceProxyView hw_create_filtered_mask(GrDirectContext* dContext,
                                                  skgpu::ganesh::SurfaceDrawContext* sdc,
                                                  const SkMatrix& viewMatrix,
                                                  const GrStyledShape& shape,
                                                  const SkMaskFilterBase* filter,
                                                  const SkIRect& unclippedDevShapeBounds,
                                                  const SkIRect& clipBounds,
                                                  SkIRect* maskRect,
                                                  skgpu::UniqueKey* key) {
    if (!can_filter_mask(filter, shape, unclippedDevShapeBounds, clipBounds, viewMatrix, maskRect)) {
        return {};
    }
    if (skia_rs_ganesh_surface_blur_quick_reject(clipBounds, *maskRect)) {
        return {};
    }

    auto threadSafeCache = dContext->priv().threadSafeCache();
    GrSurfaceProxyView lazyView;
    sk_sp<GrThreadSafeCache::Trampoline> trampoline;

    if (key->isValid()) {
        std::tie(lazyView, trampoline) = GrThreadSafeCache::CreateLazyView(
                dContext, GrColorType::kAlpha_8, maskRect->size(), kMaskOrigin,
                SkBackingFit::kApprox);
        if (!lazyView) {
            return {};
        }
        key->setCustomData(create_data(*maskRect, unclippedDevShapeBounds));
        auto [cachedView, data] = threadSafeCache->findOrAddWithData(*key, lazyView);
        if (cachedView != lazyView) {
            SkASSERT(data);
            SkASSERT(cachedView.asTextureProxy());
            SkASSERT(cachedView.origin() == kMaskOrigin);
            *maskRect = extract_draw_rect_from_data(data.get(), unclippedDevShapeBounds);
            return cachedView;
        }
    }

    std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> maskSDC(
            create_mask_GPU(dContext, *maskRect, viewMatrix, shape, sdc->numSamples()));
    if (!maskSDC) {
        if (key->isValid()) {
            threadSafeCache->remove(*key);
        }
        return {};
    }

    auto filteredMaskView = filter_mask(dContext, filter, maskSDC->readSurfaceView(),
                                        maskSDC->colorInfo().colorType(),
                                        maskSDC->colorInfo().alphaType(), viewMatrix, *maskRect);
    if (!filteredMaskView) {
        if (key->isValid()) {
            threadSafeCache->remove(*key);
        }
        return {};
    }

    if (key->isValid()) {
        SkASSERT(filteredMaskView.dimensions() == lazyView.dimensions());
        SkASSERT(filteredMaskView.swizzle() == lazyView.swizzle());
        SkASSERT(filteredMaskView.origin() == lazyView.origin());
        trampoline->fProxy = filteredMaskView.asTextureProxyRef();
        return lazyView;
    }
    return filteredMaskView;
}

static void draw_shape_with_mask_filter(GrRecordingContext* rContext,
                                        skgpu::ganesh::SurfaceDrawContext* sdc,
                                        const GrClip* clip,
                                        GrPaint&& paint,
                                        const SkMatrix& viewMatrix,
                                        const SkMaskFilterBase* maskFilter,
                                        const GrStyledShape& origShape) {
    SkASSERT(maskFilter);
    const GrStyledShape* shape = &origShape;
    std::optional<GrStyledShape> tmpShape;

    if (origShape.style().applies()) {
        SkScalar styleScale = GrStyle::MatrixToScaleFactor(viewMatrix);
        if (styleScale == 0) {
            return;
        }
        tmpShape.emplace(origShape.applyStyle(GrStyle::Apply::kPathEffectAndStrokeRec, styleScale));
        if (tmpShape->isEmpty()) {
            return;
        }
        shape = &tmpShape.value();
    }

    if (direct_filter_mask(rContext, maskFilter, sdc, std::move(paint), clip, viewMatrix, *shape)) {
        return;
    }
    assert_alive(paint);

    bool inverseFilled = shape->inverseFilled() &&
                         !GrIsStrokeHairlineOrEquivalent(shape->style(), viewMatrix, nullptr);

    SkIRect unclippedDevShapeBounds, devClipBounds;
    if (!get_shape_and_clip_bounds(
                sdc, clip, *shape, viewMatrix, &unclippedDevShapeBounds, &devClipBounds)) {
        if (!inverseFilled) {
            return;
        }
    }

    skgpu::UniqueKey maskKey;
    SkIRect boundsForClip;
    if (!compute_key_and_clip_bounds(&maskKey, &boundsForClip, sdc->caps(), viewMatrix,
                                     inverseFilled, maskFilter, *shape, unclippedDevShapeBounds,
                                     devClipBounds)) {
        return;
    }

    GrSurfaceProxyView filteredMaskView;
    SkIRect maskRect;

    if (auto dContext = rContext->asDirectContext()) {
        filteredMaskView = hw_create_filtered_mask(dContext, sdc, viewMatrix, *shape, maskFilter,
                                                   unclippedDevShapeBounds, boundsForClip,
                                                   &maskRect, &maskKey);
        if (filteredMaskView) {
            if (draw_mask(sdc, clip, viewMatrix, maskRect, std::move(paint),
                          std::move(filteredMaskView))) {
                return;
            }
            assert_alive(paint);
        }
    }

    filteredMaskView = sw_create_filtered_mask(rContext, viewMatrix, *shape, maskFilter,
                                               unclippedDevShapeBounds, boundsForClip, &maskRect,
                                               &maskKey);
    if (filteredMaskView) {
        if (draw_mask(sdc, clip, viewMatrix, maskRect, std::move(paint),
                      std::move(filteredMaskView))) {
            return;
        }
        assert_alive(paint);
    }
}

bool ComputeBlurredRRectParams(const SkRRect& srcRRect,
                               const SkRRect& devRRect,
                               SkScalar sigma,
                               SkScalar xformedSigma,
                               SkRRect* rrectToDraw,
                               SkISize* widthHeight,
                               SkSpan<SkScalar, kBlurRRectMaxDivisions> rectXs,
                               SkSpan<SkScalar, kBlurRRectMaxDivisions> rectYs,
                               SkSpan<SkScalar, kBlurRRectMaxDivisions> texXs,
                               SkSpan<SkScalar, kBlurRRectMaxDivisions> texYs) {
    float srcRadii[8], devRadii[8];
    extract_rrect_radii8(srcRRect, srcRadii);
    extract_rrect_radii8(devRRect, devRadii);
    FfiBlurredRRectParams out{};
    if (!skia_rs_ganesh_surface_compute_blurred_rrect_params(
                srcRRect.getBounds(), srcRadii, devRRect.getBounds(), devRadii, sigma,
                xformedSigma, &out)) {
        return false;
    }
    widthHeight->fWidth = out.width;
    widthHeight->fHeight = out.height;
    for (int i = 0; i < 4; ++i) {
        rectXs[i] = out.rect_xs[i];
        rectYs[i] = out.rect_ys[i];
        texXs[i] = out.tex_xs[i];
        texYs[i] = out.tex_ys[i];
    }
    SkVector newRadii[4] = {
            {out.rrect_radii[0], out.rrect_radii[1]},
            {out.rrect_radii[2], out.rrect_radii[3]},
            {out.rrect_radii[4], out.rrect_radii[5]},
            {out.rrect_radii[6], out.rrect_radii[7]},
    };
    rrectToDraw->setRectRadii(out.rrect_rect, newRadii);
    return true;
}

void DrawShapeWithMaskFilter(GrRecordingContext* rContext,
                             skgpu::ganesh::SurfaceDrawContext* sdc,
                             const GrClip* clip,
                             const GrStyledShape& shape,
                             GrPaint&& paint,
                             const SkMatrix& viewMatrix,
                             const SkMaskFilter* mf) {
    draw_shape_with_mask_filter(rContext, sdc, clip, std::move(paint), viewMatrix, as_MFB(mf), shape);
}

void DrawShapeWithMaskFilter(GrRecordingContext* rContext,
                             skgpu::ganesh::SurfaceDrawContext* sdc,
                             const GrClip* clip,
                             const SkPaint& paint,
                             const SkMatrix& ctm,
                             const GrStyledShape& shape) {
    if (rContext->abandoned()) {
        return;
    }
    GrPaint grPaint;
    if (!SkPaintToGrPaint(sdc, paint, ctm, &grPaint)) {
        return;
    }
    SkMaskFilterBase* mf = as_MFB(paint.getMaskFilter());
    if (mf && !GrFragmentProcessors::IsSupported(mf)) {
        draw_shape_with_mask_filter(rContext, sdc, clip, std::move(grPaint), ctm, mf, shape);
    } else {
        sdc->drawShape(clip, std::move(grPaint), sdc->chooseAA(paint), ctm, GrStyledShape(shape));
    }
}

namespace {

enum class Direction { kX, kY };

std::unique_ptr<GrFragmentProcessor> make_texture_effect(const GrCaps* caps,
                                                         GrSurfaceProxyView srcView,
                                                         SkAlphaType srcAlphaType,
                                                         const GrSamplerState& sampler,
                                                         const SkIRect& srcSubset,
                                                         const SkIRect& srcRelativeDstRect,
                                                         const SkISize& radii) {
    if (caps->reducedShaderMode()) {
        return GrTextureEffect::MakeSubset(std::move(srcView), srcAlphaType, SkMatrix::I(),
                                           sampler, SkRect::Make(srcSubset), *caps,
                                           GrTextureEffect::kDefaultBorder, true);
    }
    SkRect domain = skia_rs_ganesh_surface_blur_texture_domain(
            srcRelativeDstRect, radii.width(), radii.height());
    return GrTextureEffect::MakeSubset(std::move(srcView), srcAlphaType, SkMatrix::I(), sampler,
                                       SkRect::Make(srcSubset), domain, *caps);
}

}  // anonymous namespace

static void convolve_gaussian_1d(skgpu::ganesh::SurfaceFillContext* sfc,
                                 GrSurfaceProxyView srcView,
                                 const SkIRect& srcSubset,
                                 SkIVector dstToSrcOffset,
                                 const SkIRect& dstRect,
                                 SkAlphaType srcAlphaType,
                                 Direction direction,
                                 int radius,
                                 float sigma,
                                 SkTileMode mode) {
    SkASSERT(radius && !skgpu::BlurIsEffectivelyIdentity(sigma));
    auto srcRect = dstRect.makeOffset(dstToSrcOffset);
    std::array<SkV4, skgpu::kMaxBlurSamples / 2> offsetsAndKernel;
    skgpu::Compute1DBlurLinearKernel(sigma, radius, offsetsAndKernel);

    GrSamplerState sampler{SkTileModeToWrapMode(mode), GrSamplerState::Filter::kLinear};
    SkISize radii = {direction == Direction::kX ? radius : 0,
                     direction == Direction::kY ? radius : 0};
    std::unique_ptr<GrFragmentProcessor> child = make_texture_effect(
            sfc->caps(), std::move(srcView), srcAlphaType, sampler, srcSubset, srcRect, radii);

    auto conv = GrSkSLFP::Make(skgpu::GetLinearBlur1DEffect(radius),
                               "GaussianBlur1D", nullptr,
                               GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                               "offsetsAndKernel", SkSpan<SkV4>{offsetsAndKernel},
                               "dir", direction == Direction::kX ? SkV2{1.f, 0.f} : SkV2{0.f, 1.f},
                               "child", std::move(child));
    sfc->fillRectToRectWithFP(srcRect, dstRect, std::move(conv));
}

static std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> convolve_gaussian_2d(
        GrRecordingContext* rContext,
        GrSurfaceProxyView srcView,
        GrColorType srcColorType,
        const SkIRect& srcBounds,
        const SkIRect& dstBounds,
        int radiusX,
        int radiusY,
        SkScalar sigmaX,
        SkScalar sigmaY,
        SkTileMode mode,
        sk_sp<SkColorSpace> finalCS,
        SkBackingFit dstFit) {
    SkASSERT(radiusX && radiusY);
    SkASSERT(!skgpu::BlurIsEffectivelyIdentity(sigmaX) &&
             !skgpu::BlurIsEffectivelyIdentity(sigmaY));
    auto sdc = skgpu::ganesh::SurfaceDrawContext::Make(
            rContext, srcColorType, std::move(finalCS), dstFit, dstBounds.size(), SkSurfaceProps(),
            "SurfaceDrawContext_ConvolveGaussian2d", 1, skgpu::Mipmapped::kNo,
            srcView.proxy()->isProtected(), srcView.origin());
    if (!sdc) {
        return nullptr;
    }

    const SkISize radii{radiusX, radiusY};
    std::array<SkV4, skgpu::kMaxBlurSamples / 4> kernel;
    std::array<SkV4, skgpu::kMaxBlurSamples / 2> offsets;
    skgpu::Compute2DBlurKernel({sigmaX, sigmaY}, radii, kernel);
    skgpu::Compute2DBlurOffsets(radii, offsets);

    GrSamplerState sampler{SkTileModeToWrapMode(mode), GrSamplerState::Filter::kNearest};
    auto child = make_texture_effect(
            sdc->caps(), std::move(srcView), kPremul_SkAlphaType, sampler, srcBounds, dstBounds,
            radii);
    auto conv = GrSkSLFP::Make(skgpu::GetBlur2DEffect(radii), "GaussianBlur2D", nullptr,
                               GrSkSLFP::OptFlags::kNone,
                               "kernel", SkSpan<SkV4>{kernel},
                               "offsets", SkSpan<SkV4>{offsets},
                               "child", std::move(child));

    GrPaint paint;
    paint.setColorFragmentProcessor(std::move(conv));
    paint.setPorterDuffXPFactory(SkBlendMode::kSrc);
    sdc->fillRectToRect(nullptr, std::move(paint), GrAA::kNo, SkMatrix::I(),
                        SkRect::Make(dstBounds.size()), SkRect::Make(dstBounds));
    return sdc;
}

static std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> convolve_gaussian(
        GrRecordingContext* rContext,
        GrSurfaceProxyView srcView,
        GrColorType srcColorType,
        SkAlphaType srcAlphaType,
        SkIRect srcBounds,
        SkIRect dstBounds,
        Direction direction,
        int radius,
        float sigma,
        SkTileMode mode,
        sk_sp<SkColorSpace> finalCS,
        SkBackingFit fit) {
    SkASSERT(radius > 0 && !skgpu::BlurIsEffectivelyIdentity(sigma));
    auto dstSDC = skgpu::ganesh::SurfaceDrawContext::Make(
            rContext, srcColorType, std::move(finalCS), fit, dstBounds.size(), SkSurfaceProps(),
            "SurfaceDrawContext_ConvolveGaussian", 1, skgpu::Mipmapped::kNo,
            srcView.proxy()->isProtected(), srcView.origin());
    if (!dstSDC) {
        return nullptr;
    }

    auto rtcToSrcOffset = dstBounds.topLeft();
    auto srcBackingBounds = SkIRect::MakeSize(srcView.proxy()->backingStoreDimensions());
    FfiGaussian1DSplitPlan split{};
    skia_rs_ganesh_surface_plan_gaussian_1d_split(
            direction == Direction::kX, srcBounds, srcBackingBounds, dstBounds, radius,
            static_cast<uint8_t>(mode), rContext->priv().caps()->reducedShaderMode(),
            rContext->priv().caps()->clampToBorderSupport(), &split);

    if (split.single_draw) {
        auto dstRect = SkIRect::MakeSize(dstBounds.size());
        convolve_gaussian_1d(dstSDC.get(), std::move(srcView), srcBounds, rtcToSrcOffset, dstRect,
                             srcAlphaType, direction, radius, sigma, mode);
        return dstSDC;
    }

    auto convolve = [&](SkIRect rect) {
        rect.offset(-rtcToSrcOffset);
        convolve_gaussian_1d(dstSDC.get(), srcView, srcBounds, rtcToSrcOffset, rect, srcAlphaType,
                             direction, radius, sigma, mode);
    };
    auto clear = [&](SkIRect rect) {
        rect.offset(-rtcToSrcOffset);
        dstSDC->clearAtLeast(rect, SK_PMColor4fTRANSPARENT);
    };

    if (!split.top.isEmpty()) {
        if (mode == SkTileMode::kDecal) {
            clear(split.top);
        } else {
            convolve(split.top);
        }
    }
    if (!split.bottom.isEmpty()) {
        if (mode == SkTileMode::kDecal) {
            clear(split.bottom);
        } else {
            convolve(split.bottom);
        }
    }
    if (split.mid.isEmpty()) {
        convolve(split.left);
    } else {
        convolve(split.left);
        convolve(split.right);
        convolve(split.mid);
    }
    return dstSDC;
}

static std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> reexpand(
        GrRecordingContext* rContext,
        std::unique_ptr<skgpu::ganesh::SurfaceContext> src,
        const SkRect& srcBounds,
        SkISize dstSize,
        sk_sp<SkColorSpace> colorSpace,
        SkBackingFit fit) {
    GrSurfaceProxyView srcView = src->readSurfaceView();
    if (!srcView.asTextureProxy()) {
        return nullptr;
    }
    GrColorType srcColorType = src->colorInfo().colorType();
    SkAlphaType srcAlphaType = src->colorInfo().alphaType();
#if defined(SK_USE_PADDED_BLUR_UPSCALE)
    SkRect srcContent = SkRect::MakeIWH(src->width(), src->height());
#endif
    src.reset();

    auto dstSDC = skgpu::ganesh::SurfaceDrawContext::Make(
            rContext, srcColorType, std::move(colorSpace), fit, dstSize, SkSurfaceProps(),
            "SurfaceDrawContext_Reexpand", 1, skgpu::Mipmapped::kNo,
            srcView.proxy()->isProtected(), srcView.origin());
    if (!dstSDC) {
        return nullptr;
    }

    GrPaint paint;
    auto fp = GrTextureEffect::MakeSubset(std::move(srcView), srcAlphaType, SkMatrix::I(),
                                          GrSamplerState::Filter::kLinear,
#if defined(SK_USE_PADDED_BLUR_UPSCALE)
                                          srcContent,
#else
                                          srcBounds,
                                          srcBounds,
#endif
                                          *rContext->priv().caps());
    paint.setColorFragmentProcessor(std::move(fp));
    paint.setPorterDuffXPFactory(SkBlendMode::kSrc);
    dstSDC->fillRectToRect(
            nullptr, std::move(paint), GrAA::kNo, SkMatrix::I(), SkRect::Make(dstSize), srcBounds);
    return dstSDC;
}

static std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> two_pass_gaussian(
        GrRecordingContext* rContext,
        GrSurfaceProxyView srcView,
        GrColorType srcColorType,
        SkAlphaType srcAlphaType,
        sk_sp<SkColorSpace> colorSpace,
        SkIRect srcBounds,
        SkIRect dstBounds,
        float sigmaX,
        float sigmaY,
        int radiusX,
        int radiusY,
        SkTileMode mode,
        SkBackingFit fit) {
    SkASSERT(radiusX || radiusY);
    std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> dstSDC;
    if (radiusX > 0) {
        SkBackingFit xFit = radiusY > 0 ? SkBackingFit::kApprox : fit;
        FfiTwoPassXBoundsPlan xPlan{};
        skia_rs_ganesh_surface_plan_two_pass_x_bounds(
                srcBounds, dstBounds, radiusX, radiusY, static_cast<uint8_t>(mode), &xPlan);
        if (!xPlan.valid) {
            return nullptr;
        }
        dstSDC = convolve_gaussian(rContext, std::move(srcView), srcColorType, srcAlphaType,
                                   srcBounds, xPlan.x_pass_dst_bounds, Direction::kX, radiusX,
                                   sigmaX, mode, colorSpace, xFit);
        if (!dstSDC) {
            return nullptr;
        }
        srcView = dstSDC->readSurfaceView();
        dstBounds = xPlan.y_pass_dst_bounds;
        srcBounds = xPlan.y_pass_src_bounds;
    }

    if (!radiusY) {
        return dstSDC;
    }
    return convolve_gaussian(rContext, std::move(srcView), srcColorType, srcAlphaType, srcBounds,
                             dstBounds, Direction::kY, radiusY, sigmaY, mode,
                             std::move(colorSpace), fit);
}

std::unique_ptr<skgpu::ganesh::SurfaceDrawContext> GaussianBlur(GrRecordingContext* rContext,
                                                                GrSurfaceProxyView srcView,
                                                                GrColorType srcColorType,
                                                                SkAlphaType srcAlphaType,
                                                                sk_sp<SkColorSpace> colorSpace,
                                                                SkIRect dstBounds,
                                                                SkIRect srcBounds,
                                                                float sigmaX,
                                                                float sigmaY,
                                                                SkTileMode mode,
                                                                SkBackingFit fit) {
    SkASSERT(rContext);
    TRACE_EVENT2("skia.gpu", "GaussianBlur", "sigmaX", sigmaX, "sigmaY", sigmaY);

    if (!srcView.asTextureProxy()) {
        return nullptr;
    }

#if defined(SK_USE_PADDED_BLUR_UPSCALE)
    constexpr bool kUsePaddedUpscale = true;
#else
    constexpr bool kUsePaddedUpscale = false;
#endif
    FfiGaussianBlurPlan plan{};
    skia_rs_ganesh_surface_plan_gaussian_blur(dstBounds,
                                              srcBounds,
                                              sigmaX,
                                              sigmaY,
                                              static_cast<uint8_t>(mode),
                                              rContext->priv().caps()->maxRenderTargetSize(),
                                              rContext->priv().caps()->reducedShaderMode(),
                                              kUsePaddedUpscale,
                                              &plan);
    if (plan.strategy == 0) {
        return nullptr;
    }
    if (plan.strategy == 1) {
        auto result = skgpu::ganesh::SurfaceDrawContext::Make(
                rContext, srcColorType, std::move(colorSpace), fit, dstBounds.size(),
                SkSurfaceProps(), "SurfaceDrawContext_GaussianBlur", 1, skgpu::Mipmapped::kNo,
                srcView.proxy()->isProtected(), srcView.origin());
        if (!result) {
            return nullptr;
        }
        GrSamplerState sampler(SkTileModeToWrapMode(mode), GrSamplerState::Filter::kNearest);
        auto fp = GrTextureEffect::MakeSubset(std::move(srcView), srcAlphaType, SkMatrix::I(),
                                              sampler, SkRect::Make(plan.src_bounds),
                                              SkRect::Make(dstBounds), *rContext->priv().caps());
        result->fillRectToRectWithFP(dstBounds, SkIRect::MakeSize(dstBounds.size()), std::move(fp));
        return result;
    }
    if (plan.strategy == 2) {
        return convolve_gaussian_2d(rContext, std::move(srcView), srcColorType, plan.src_bounds,
                                    dstBounds, plan.radius_x, plan.radius_y, plan.sigma_x,
                                    plan.sigma_y, mode, std::move(colorSpace), fit);
    }
    if (plan.strategy == 3) {
        SkASSERT(skgpu::BlurLinearKernelWidth(plan.radius_x) <= skgpu::kMaxBlurSamples &&
                 skgpu::BlurLinearKernelWidth(plan.radius_y) <= skgpu::kMaxBlurSamples);
        return two_pass_gaussian(rContext, std::move(srcView), srcColorType, srcAlphaType,
                                 std::move(colorSpace), plan.src_bounds, dstBounds, plan.sigma_x,
                                 plan.sigma_y, plan.radius_x, plan.radius_y, mode, fit);
    }

    // Strategy 4: DownscaleAndRecurse
    GrColorInfo colorInfo(srcColorType, srcAlphaType, colorSpace);
    auto srcCtx = rContext->priv().makeSC(srcView, colorInfo);
    SkASSERT(srcCtx);

    SkISize rescaledSize{plan.rescaled_w, plan.rescaled_h};
    auto rescaledSDC = skgpu::ganesh::SurfaceDrawContext::Make(
            srcCtx->recordingContext(), colorInfo.colorType(), colorInfo.refColorSpace(),
            SkBackingFit::kApprox,
            {rescaledSize.width() + 2 * plan.pad_x, rescaledSize.height() + 2 * plan.pad_y},
            SkSurfaceProps(), "RescaledSurfaceDrawContext", 1, skgpu::Mipmapped::kNo,
            srcCtx->asSurfaceProxy()->isProtected(), srcCtx->origin());
    if (!rescaledSDC) {
        return nullptr;
    }
    if ((plan.pad_x || plan.pad_y) && mode == SkTileMode::kDecal) {
        rescaledSDC->clear(SkPMColor4f{0, 0, 0, 0});
    }
    if (!srcCtx->rescaleInto(rescaledSDC.get(),
                             SkIRect::MakeSize(rescaledSize).makeOffset(plan.pad_x, plan.pad_y),
                             plan.src_bounds,
                             SkSurface::RescaleGamma::kSrc,
                             SkSurface::RescaleMode::kRepeatedLinear)) {
        return nullptr;
    }
    if (mode == SkTileMode::kClamp) {
        SkASSERT(plan.pad_x == 1 && plan.pad_y == 1);
        SkIRect dstCopies[8], srcCopies[8];
        skia_rs_ganesh_surface_clamp_border_copies(
                plan.src_bounds, plan.rescaled_w, plan.rescaled_h, dstCopies, srcCopies);
        for (int i = 0; i < 8; ++i) {
            rescaledSDC->drawTexture(nullptr,
                                     srcCtx->readSurfaceView(),
                                     srcAlphaType,
                                     GrSamplerState::Filter::kLinear,
                                     GrSamplerState::MipmapMode::kNone,
                                     SkBlendMode::kSrc,
                                     SK_PMColor4fWHITE,
                                     SkRect::Make(srcCopies[i]),
                                     SkRect::Make(dstCopies[i]),
                                     GrQuadAAFlags::kNone,
                                     SkCanvas::SrcRectConstraint::kFast_SrcRectConstraint,
                                     SkMatrix::I(),
                                     nullptr);
        }
    }
    srcView = rescaledSDC->readSurfaceView();
    rescaledSDC.reset();
    srcCtx.reset();

    SkIRect scaledSrcBounds = SkIRect::MakeSize(srcView.dimensions());
    auto sdc = GaussianBlur(rContext, std::move(srcView), srcColorType, srcAlphaType, colorSpace,
                            plan.scaled_dst_bounds_i, scaledSrcBounds, plan.sigma_x, plan.sigma_y,
                            mode, fit);
    if (!sdc) {
        return nullptr;
    }
    SkASSERT(sdc->width() == plan.scaled_dst_bounds_i.width() &&
             sdc->height() == plan.scaled_dst_bounds_i.height());
    SkRect scaledDstBounds = plan.scaled_dst_bounds_f;
    scaledDstBounds.offset(-plan.scaled_dst_bounds_i.left(), -plan.scaled_dst_bounds_i.top());
    return reexpand(rContext, std::move(sdc), scaledDstBounds, dstBounds.size(),
                    std::move(colorSpace), fit);
}

}  // namespace GrBlurUtils
