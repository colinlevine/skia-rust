/*
 * Safe Rust bridge for Phase 4A.13 (`skia-rs-ganesh-surface`):
 *   - src/gpu/ganesh/SurfaceContext.cpp
 *   - src/gpu/ganesh/SurfaceFillContext.cpp
 *   - src/gpu/ganesh/SurfaceDrawContext.cpp
 */

#include "src/gpu/ganesh/SurfaceContext.h"
#include "src/gpu/ganesh/SurfaceFillContext.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkArc.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkMesh.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTypes.h"
#include "include/core/SkVertices.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "include/utils/SkShadowUtils.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDrawProcs.h"
#include "src/core/SkDrawShadowInfo.h"
#include "src/core/SkLatticeIter.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkPointPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkYUVMath.h"
#include "src/gpu/AsyncReadTypes.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClientMappedBufferManager.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrColor.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrDstProxyView.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrSemaphore.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureResolveManager.h"
#include "src/gpu/ganesh/GrTracing.h"
#include "src/gpu/ganesh/GrTransferFromRenderTask.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/PathRenderer.h"
#include "src/gpu/ganesh/PathRendererChain.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/effects/GrBicubicEffect.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/effects/GrMatrixEffect.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrQuadUtils.h"
#include "src/gpu/ganesh/geometry/GrRect.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/ops/AtlasTextOp.h"
#include "src/gpu/ganesh/ops/ClearOp.h"
#include "src/gpu/ganesh/ops/DrawAtlasOp.h"
#include "src/gpu/ganesh/ops/DrawMeshOp.h"
#include "src/gpu/ganesh/ops/DrawableOp.h"
#include "src/gpu/ganesh/ops/FillRRectOp.h"
#include "src/gpu/ganesh/ops/FillRectOp.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrOvalOpFactory.h"
#include "src/gpu/ganesh/ops/LatticeOp.h"
#include "src/gpu/ganesh/ops/RegionOp.h"
#include "src/gpu/ganesh/ops/ShadowRRectOp.h"
#include "src/gpu/ganesh/ops/StrokeRectOp.h"
#include "src/gpu/ganesh/ops/TextureOp.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/TextBlobRedrawCoordinator.h"

#include <algorithm>
#include <cstdint>
#include <map>
#include <memory>
#include <string>
#include <tuple>

struct GrShaderCaps;

namespace {

struct FfiReadPixelsPlanInput {
    bool unpremul;
    bool premul;
    bool need_color_conversion;
    bool src_is_rgba_or_bgra8888;
    bool dst_is_rgba_or_bgra8888;
    bool has_texture_proxy;
    bool default_rgba_renderable_valid;
    bool src_is_compressed;
    bool src_ct_renderable_valid;
    uint8_t origin;
    bool read_pixels_row_bytes_support;
    bool dst_matches_supported_ct;
    size_t dst_row_bytes;
    size_t dst_min_row_bytes;
    size_t tmp_min_row_bytes;
    int32_t dst_height;
    int32_t src_height;
    int32_t pt_y;
};

struct FfiReadPixelsPlan {
    bool eligible_canvas2d_fast_path;
    bool use_rgba8888_for_temp;
    bool flip;
    bool make_tight;
    bool convert;
    bool tmp_size_ok;
    size_t tmp_alloc_size;
    int32_t read_pt_y;
};

struct FfiWritePixelsPlanInput {
    bool avoid_write_pixels_fast_path;
    bool premul;
    bool unpremul;
    bool need_color_conversion;
    bool src_is_rgba_or_bgra8888;
    bool dst_is_rgba_or_bgra8888;
    bool is_fill_context;
    bool rgba_default_valid;
    uint8_t origin;
    bool src_matches_allowed_ct;
    bool write_pixels_row_bytes_support;
    int32_t dst_height;
    int32_t src0_height;
    int32_t pt_y;
};

struct FfiWritePixelsPlan {
    bool eligible_canvas2d_fast_path;
    uint8_t temp_origin;
    bool flip;
    bool convert_all;
    bool must_be_tight;
    int32_t write_pt_y;
};

struct FfiRescaleStepPlan {
    int32_t next_w;
    int32_t next_h;
    bool is_final_step;
    uint8_t bicubic_dir;
};

struct FfiTransferPixelsPlan {
    bool valid;
    bool needs_converter;
    size_t row_bytes;
    size_t buffer_size;
    SkIRect src_rect;
};

struct FfiSurfaceClearInput {
    int32_t backing_w;
    int32_t backing_h;
    int32_t logical_w;
    int32_t logical_h;
    bool has_scissor;
    bool upgrade_partial_to_full;
    bool perform_color_clears_as_draws;
    bool perform_partial_clears_as_draws;
    bool prefer_fullscreen_clears;
    bool should_initialize_textures;
    SkIRect scissor;
};

struct FfiSurfaceClearPlan {
    bool scissor_enabled;
    bool is_fullscreen;
    uint8_t strategy_if_reset_ok;
    uint8_t strategy_if_not_load_op;
    SkIRect scissor_rect;
};

struct FfiStrokedLineGeom {
    bool valid;
    bool use_fill_rrect;
    float local_matrix[9];
    SkPoint corners[4];
};

struct FfiFastShadowAmbient {
    SkRect outset_rect;
    float outset_rad;
    float dev_space_ambient_blur;
    float dev_space_inset_width;
};

struct FfiFastShadowSpot {
    float inset_width;
    SkRect outset_rect;
    float outset_rad;
    float blur_radius_for_op;
};

struct FfiDstProxyCopyPlan {
    SkIRect copy_rect;
    bool set_valid_bounds;
    bool exact_fit;
    int32_t dst_offset_x;
    int32_t dst_offset_y;
};

extern "C" {
bool skia_rs_ganesh_surface_alpha_types_compatible(int32_t src_at, int32_t dst_at);
void skia_rs_ganesh_surface_plan_read_pixels(const FfiReadPixelsPlanInput* inp,
                                             FfiReadPixelsPlan* out);
bool skia_rs_ganesh_surface_validate_write_mip_levels(int32_t base_w,
                                                      int32_t base_h,
                                                      size_t num_levels,
                                                      const int32_t* widths,
                                                      const int32_t* heights,
                                                      const size_t* bpps,
                                                      const size_t* row_bytes);
void skia_rs_ganesh_surface_plan_write_pixels(const FfiWritePixelsPlanInput* inp,
                                              FfiWritePixelsPlan* out);
bool skia_rs_ganesh_surface_compute_write_tmp_size(bool convert_all,
                                                   bool must_be_tight,
                                                   size_t num_levels,
                                                   const size_t* row_bytes,
                                                   const size_t* min_row_bytes,
                                                   const size_t* allowed_min_row_bytes,
                                                   const int32_t* heights,
                                                   size_t* out_size);
bool skia_rs_ganesh_surface_read_channels_compatible(uint32_t src_ch,
                                                     uint32_t dst_ch,
                                                     uint32_t legal_read_ch);
bool skia_rs_ganesh_surface_async_read_needs_rescale(int32_t src_w,
                                                     int32_t src_h,
                                                     int32_t dst_w,
                                                     int32_t dst_h,
                                                     uint8_t origin,
                                                     int32_t src_at,
                                                     int32_t dst_at,
                                                     bool cs_equal);
void skia_rs_ganesh_surface_extract_yuv420_matrices(const float* base_m,
                                                    float* out_y,
                                                    float* out_u,
                                                    float* out_v);
bool skia_rs_ganesh_surface_can_copy_scaled_linear_approx(SkIRect src_rect,
                                                          SkIRect dst_rect,
                                                          int32_t src_w,
                                                          int32_t src_h,
                                                          int32_t backing_w,
                                                          int32_t backing_h,
                                                          bool use_safe_inset);
void skia_rs_ganesh_surface_compute_rescale_step(int32_t src_w,
                                                 int32_t src_h,
                                                 int32_t final_w,
                                                 int32_t final_h,
                                                 uint8_t rescale_mode,
                                                 FfiRescaleStepPlan* out);
void skia_rs_ganesh_surface_plan_transfer_pixels(SkIRect rect,
                                                 int32_t surface_height,
                                                 uint8_t origin,
                                                 size_t bytes_per_pixel,
                                                 size_t max_trans_alignment,
                                                 bool supported_ct_matches_dst,
                                                 FfiTransferPixelsPlan* out);
bool skia_rs_ganesh_surface_async_read_state_submitted(uint8_t* submitted_status,
                                                       bool finished,
                                                       bool all_transfers_succeeded);
bool skia_rs_ganesh_surface_async_read_state_finished(uint8_t submitted_status,
                                                      bool* finished);
void skia_rs_ganesh_surface_plan_clear(const FfiSurfaceClearInput* inp,
                                       FfiSurfaceClearPlan* out);
bool skia_rs_ganesh_surface_clear_use_src_over(float alpha, bool is_float_encoding);

SkRect skia_rs_ganesh_surface_compute_op_bounds(SkRect bounds,
                                                bool has_zero_area,
                                                bool has_aa_bloat);
bool skia_rs_ganesh_surface_quad_needs_conservative_crop(SkRect draw_bounds);
uint8_t skia_rs_ganesh_surface_eval_quad_clear_opt(bool simple_color,
                                                   bool is_axis_aligned,
                                                   SkRect draw_bounds,
                                                   SkRect rt_rect,
                                                   SkIRect* out_scissor);
bool skia_rs_ganesh_surface_clipped_quad_is_hairline(SkRect draw_bounds);
uint8_t skia_rs_ganesh_surface_choose_filled_quad_aa_type(bool has_stencil_settings,
                                                          bool can_use_dmsaa,
                                                          bool any_edge_aa,
                                                          uint8_t default_aa_type);
uint8_t skia_rs_ganesh_surface_choose_stroke_rect_aa_type(bool can_use_dmsaa,
                                                          bool is_miter_join,
                                                          float miter_limit,
                                                          uint8_t default_aa_type);
uint8_t skia_rs_ganesh_surface_choose_dmsaa_or_default_aa_type(bool can_use_dmsaa,
                                                               uint8_t default_aa_type);
bool skia_rs_ganesh_surface_can_drop_region_aa(const float* m9);
bool skia_rs_ganesh_surface_can_use_circular_rrect_op(uint8_t aa_type,
                                                      bool can_use_dmsaa,
                                                      bool reduced_shader_mode,
                                                      bool is_simple,
                                                      float rx,
                                                      float ry,
                                                      const float* m9);
bool skia_rs_ganesh_surface_can_use_circle_op(uint8_t aa_type,
                                              bool can_use_dmsaa,
                                              bool reduced_shader_mode,
                                              SkRect oval,
                                              const float* m9);
void skia_rs_ganesh_surface_compute_stroked_line_geom(SkPoint p0,
                                                      SkPoint p1,
                                                      float stroke_width,
                                                      bool is_square_cap,
                                                      bool draw_instanced_support,
                                                      bool always_antialias,
                                                      bool reduced_shader_mode,
                                                      bool aa,
                                                      FfiStrokedLineGeom* out);
float skia_rs_ganesh_surface_fast_shadow_dev_to_src_scale(const float* m9);
void skia_rs_ganesh_surface_fast_shadow_ambient(SkRect rrect_rect,
                                                float simple_radius,
                                                float dev_to_src_scale,
                                                float dev_space_inset_width_in,
                                                float umbra_recip_alpha,
                                                bool transparent,
                                                FfiFastShadowAmbient* out);
void skia_rs_ganesh_surface_fast_shadow_spot(SkRect orig_rect,
                                             float orig_simple_radius,
                                             bool is_rect,
                                             SkRect spot_shadow_rect,
                                             float spot_radius,
                                             float dev_space_spot_blur,
                                             float dev_to_src_scale,
                                             bool transparent,
                                             FfiFastShadowSpot* out);
bool skia_rs_ganesh_surface_must_render_clip(uint32_t last_gen_id,
                                             SkIRect last_dev_clip_bounds,
                                             int32_t last_num_analytic,
                                             uint32_t clip_gen_id,
                                             SkIRect dev_clip_bounds,
                                             int32_t num_analytic);
bool skia_rs_ganesh_surface_can_discard_ops_on_full_clear(bool needs_stencil,
                                                          bool preserve_ops_testing_only);
bool skia_rs_ganesh_surface_op_triggers_dmsaa_attachment(bool can_use_dmsaa,
                                                         bool msaa_resolves_automatically,
                                                         bool has_texture_proxy,
                                                         bool op_uses_msaa,
                                                         bool op_uses_stencil,
                                                         bool ops_task_uses_msaa,
                                                         bool* out_draw_needs_msaa);
uint8_t skia_rs_ganesh_surface_decide_dst_proxy_strategy(bool wraps_vk_secondary_cb,
                                                         bool has_barrier_current,
                                                         bool can_use_dmsaa,
                                                         bool ops_task_uses_msaa,
                                                         bool op_requires_msaa,
                                                         bool has_barrier_without_msaa,
                                                         bool has_texture_proxy,
                                                         bool msaa_resolves_automatically,
                                                         bool dmsaa_resolve_usable_in_same_rp);
void skia_rs_ganesh_surface_plan_dst_proxy_copy(int32_t backing_w,
                                                int32_t backing_h,
                                                SkRect op_bounds,
                                                bool must_copy_whole_src,
                                                bool rects_must_match,
                                                FfiDstProxyCopyPlan* out);
}

inline uint8_t origin_to_u8(GrSurfaceOrigin origin) {
    return origin == kBottomLeft_GrSurfaceOrigin ? 1 : 0;
}

inline GrSurfaceOrigin u8_to_origin(uint8_t v) {
    return v == 1 ? kBottomLeft_GrSurfaceOrigin : kTopLeft_GrSurfaceOrigin;
}

inline uint8_t aa_type_to_u8(GrAAType aa) {
    switch (aa) {
        case GrAAType::kNone:     return 0;
        case GrAAType::kCoverage: return 1;
        case GrAAType::kMSAA:     return 2;
    }
    return 0;
}

inline GrAAType u8_to_aa_type(uint8_t v) {
    switch (v) {
        case 1:  return GrAAType::kCoverage;
        case 2:  return GrAAType::kMSAA;
        default: return GrAAType::kNone;
    }
}

inline void matrix_to_f9(const SkMatrix& m, float out[9]) { m.get9(out); }

}  // anonymous namespace

using namespace skia_private;

#define ASSERT_SINGLE_OWNER         SKGPU_ASSERT_SINGLE_OWNER(this->singleOwner())
#define RETURN_IF_ABANDONED         if (this->fContext->abandoned()) { return; }
#define RETURN_FALSE_IF_ABANDONED   if (this->fContext->abandoned()) { return false; }
#define RETURN_NULLPTR_IF_ABANDONED if (this->fContext->abandoned()) { return nullptr; }

namespace skgpu::ganesh {

// ============================================================================
// SurfaceContext
// ============================================================================

SurfaceContext::SurfaceContext(GrRecordingContext* context,
                               GrSurfaceProxyView readView,
                               const GrColorInfo& info)
        : fContext(context), fReadView(std::move(readView)), fColorInfo(info) {
    SkASSERT(!context->abandoned());
}

const GrCaps* SurfaceContext::caps() const { return fContext->priv().caps(); }

GrDrawingManager* SurfaceContext::drawingManager() {
    return fContext->priv().drawingManager();
}

const GrDrawingManager* SurfaceContext::drawingManager() const {
    return fContext->priv().drawingManager();
}

#ifdef SK_DEBUG
skgpu::SingleOwner* SurfaceContext::singleOwner() const { return fContext->priv().singleOwner(); }
#endif

bool SurfaceContext::readPixels(GrDirectContext* dContext, GrPixmap dst, SkIPoint pt) {
    ASSERT_SINGLE_OWNER
    RETURN_FALSE_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceContext", "readPixels", fContext);

    if (!fContext->priv().matches(dContext)) {
        return false;
    }
    if (dst.colorType() == GrColorType::kUnknown) {
        return false;
    }
    if (dst.rowBytes() % dst.info().bpp()) {
        return false;
    }

    dst = dst.clip(this->dimensions(), &pt);
    if (!dst.hasPixels()) {
        return false;
    }
    if (!skia_rs_ganesh_surface_alpha_types_compatible(
                static_cast<int32_t>(this->colorInfo().alphaType()),
                static_cast<int32_t>(dst.alphaType()))) {
        return false;
    }

    sk_sp<GrSurfaceProxy> srcProxy = this->asSurfaceProxyRef();
    if (srcProxy->framebufferOnly()) {
        return false;
    }
    if (!srcProxy->instantiate(dContext->priv().resourceProvider())) {
        return false;
    }

    GrSurface* srcSurface = srcProxy->peekSurface();

    SkColorSpaceXformSteps::Flags flags =
            SkColorSpaceXformSteps{this->colorInfo(), dst.info()}.fFlags;
    bool unpremul            = flags.unpremul,
         needColorConversion = flags.linearize || flags.gamut_transform || flags.encode,
         premul              = flags.premul;

    const GrCaps* caps = dContext->priv().caps();
    bool srcIsCompressed = caps->isFormatCompressed(srcSurface->backendFormat());
    GrBackendFormat defaultRGBAFormat =
            caps->getDefaultBackendFormat(GrColorType::kRGBA_8888, GrRenderable::kYes);
    GrColorType srcColorType = this->colorInfo().colorType();

    auto supportedRead = caps->supportedReadPixelsColorType(
            srcColorType, srcProxy->backendFormat(), dst.colorType());
    GrImageInfo tmpInfo(supportedRead.fColorType,
                        this->colorInfo().alphaType(),
                        this->colorInfo().refColorSpace(),
                        dst.dimensions());
    size_t tmpRB = tmpInfo.minRowBytes();

    FfiReadPixelsPlanInput planIn{};
    planIn.unpremul = unpremul;
    planIn.premul = premul;
    planIn.need_color_conversion = needColorConversion;
    planIn.src_is_rgba_or_bgra8888 =
            (srcColorType == GrColorType::kRGBA_8888 || srcColorType == GrColorType::kBGRA_8888);
    planIn.dst_is_rgba_or_bgra8888 =
            (dst.colorType() == GrColorType::kRGBA_8888 || dst.colorType() == GrColorType::kBGRA_8888);
    planIn.has_texture_proxy = SkToBool(srcProxy->asTextureProxy());
    planIn.default_rgba_renderable_valid = defaultRGBAFormat.isValid();
    planIn.src_is_compressed = srcIsCompressed;
    planIn.src_ct_renderable_valid =
            caps->getDefaultBackendFormat(srcColorType, GrRenderable::kYes).isValid();
    planIn.origin = origin_to_u8(this->origin());
    planIn.read_pixels_row_bytes_support = caps->readPixelsRowBytesSupport();
    planIn.dst_matches_supported_ct = (dst.colorType() == supportedRead.fColorType);
    planIn.dst_row_bytes = dst.rowBytes();
    planIn.dst_min_row_bytes = dst.info().minRowBytes();
    planIn.tmp_min_row_bytes = tmpRB;
    planIn.dst_height = dst.height();
    planIn.src_height = srcSurface->height();
    planIn.pt_y = pt.fY;

    FfiReadPixelsPlan plan{};
    skia_rs_ganesh_surface_plan_read_pixels(&planIn, &plan);

    bool canvas2DFastPath = plan.eligible_canvas2d_fast_path;
    if (canvas2DFastPath) {
        if (!dContext->priv().hasCheckedPMUPMConversion()) {
            GrDirectContext::FlushResult result = dContext->priv().flushSurfaces({});
            if (!result.fSuccess) {
                return false;
            }
        }
        canvas2DFastPath = dContext->priv().validPMUPMConversionExists();
    }

    RETURN_FALSE_IF_ABANDONED

    auto readFlag = caps->surfaceSupportsReadPixels(srcSurface);
    if (readFlag == GrCaps::SurfaceReadPixelsSupport::kUnsupported) {
        return false;
    }

    if (readFlag == GrCaps::SurfaceReadPixelsSupport::kCopyToTexture2D || canvas2DFastPath) {
        std::unique_ptr<SurfaceContext> tempCtx;
        if (this->asTextureProxy()) {
            GrColorType colorType = srcColorType;
            if (canvas2DFastPath || srcIsCompressed || !planIn.src_ct_renderable_valid) {
                colorType = GrColorType::kRGBA_8888;
            }
            SkAlphaType alphaType =
                    canvas2DFastPath ? dst.alphaType() : this->colorInfo().alphaType();
            GrImageInfo tempInfo(
                    colorType, alphaType, this->colorInfo().refColorSpace(), dst.dimensions());
            auto sfc = dContext->priv().makeSFC(
                    tempInfo, "SurfaceContext_ReadPixels", SkBackingFit::kApprox);
            if (!sfc) {
                return false;
            }

            std::unique_ptr<GrFragmentProcessor> fp;
            if (canvas2DFastPath) {
                fp = dContext->priv().createPMToUPMEffect(GrTextureEffect::Make(
                        this->readSurfaceView(), this->colorInfo().alphaType()));
                if (dst.colorType() == GrColorType::kBGRA_8888) {
                    fp = GrFragmentProcessor::SwizzleOutput(std::move(fp), skgpu::Swizzle::BGRA());
                    dst = GrPixmap(dst.info().makeColorType(GrColorType::kRGBA_8888),
                                   dst.addr(),
                                   dst.rowBytes());
                }
            } else {
                fp = GrTextureEffect::Make(this->readSurfaceView(), this->colorInfo().alphaType());
            }
            if (!fp) {
                return false;
            }
            sfc->fillRectToRectWithFP(SkIRect::MakePtSize(pt, dst.dimensions()),
                                      SkIRect::MakeSize(dst.dimensions()),
                                      std::move(fp));
            pt = {0, 0};
            tempCtx = std::move(sfc);
        } else {
            auto restrictions = this->caps()->getDstCopyRestrictions(this->asRenderTargetProxy(),
                                                                     this->colorInfo().colorType());
            sk_sp<GrSurfaceProxy> copy;
            static constexpr auto kFit = SkBackingFit::kExact;
            static constexpr auto kBudgeted = skgpu::Budgeted::kYes;
            static constexpr auto kMipMapped = skgpu::Mipmapped::kNo;
            if (restrictions.fMustCopyWholeSrc) {
                copy = GrSurfaceProxy::Copy(fContext,
                                            std::move(srcProxy),
                                            this->origin(),
                                            kMipMapped,
                                            kFit,
                                            kBudgeted,
                                            "SurfaceContext_ReadPixelsWithCopyWholeSrc");
            } else {
                auto srcRect = SkIRect::MakePtSize(pt, dst.dimensions());
                copy = GrSurfaceProxy::Copy(fContext,
                                            std::move(srcProxy),
                                            this->origin(),
                                            kMipMapped,
                                            srcRect,
                                            kFit,
                                            kBudgeted,
                                            "SurfaceContext_ReadPixels",
                                            restrictions.fRectsMustMatch);
                pt = {0, 0};
            }
            if (!copy) {
                return false;
            }
            GrSurfaceProxyView view{std::move(copy), this->origin(), this->readSwizzle()};
            tempCtx = dContext->priv().makeSC(std::move(view), this->colorInfo());
            SkASSERT(tempCtx);
        }
        return tempCtx->readPixels(dContext, dst, pt);
    }

    std::unique_ptr<char[]> tmpPixels;
    GrPixmap tmp;
    void* readDst = dst.addr();
    size_t readRB = dst.rowBytes();
    if (plan.convert) {
        if (!plan.tmp_size_ok) {
            return false;
        }
        tmpPixels = std::make_unique<char[]>(plan.tmp_alloc_size);
        tmp = {tmpInfo, tmpPixels.get(), tmpRB};
        readDst = tmpPixels.get();
        readRB = tmpRB;
        pt.fY = plan.read_pt_y;
    }

    GrDirectContext::FlushResult result = dContext->priv().flushSurface(srcProxy.get());
    if (!result.fSuccess) {
        return false;
    }
    if (!dContext->submit()) {
        return false;
    }
    if (!dContext->priv().getGpu()->readPixels(srcSurface,
                                               SkIRect::MakePtSize(pt, dst.dimensions()),
                                               this->colorInfo().colorType(),
                                               supportedRead.fColorType,
                                               readDst,
                                               readRB)) {
        return false;
    }

    if (tmp.hasPixels()) {
        return GrConvertPixels(dst, tmp, plan.flip);
    }
    return true;
}

bool SurfaceContext::writePixels(GrDirectContext* dContext, GrCPixmap src, SkIPoint dstPt) {
    ASSERT_SINGLE_OWNER
    RETURN_FALSE_IF_ABANDONED
    SkDEBUGCODE(this->validate();)

    src = src.clip(this->dimensions(), &dstPt);
    if (!src.hasPixels()) {
        return false;
    }
    if (!src.info().bpp() || src.rowBytes() % src.info().bpp()) {
        return false;
    }
    return this->internalWritePixels(dContext, &src, 1, dstPt);
}

bool SurfaceContext::writePixels(GrDirectContext* dContext,
                                 const GrCPixmap src[],
                                 int numLevels) {
    ASSERT_SINGLE_OWNER
    RETURN_FALSE_IF_ABANDONED
    SkDEBUGCODE(this->validate();)

    SkASSERT(dContext);
    SkASSERT(numLevels >= 1);
    SkASSERT(src);

    if (numLevels == 1) {
        if (src->dimensions() != this->dimensions()) {
            return false;
        }
        return this->writePixels(dContext, src[0], {0, 0});
    }
    if (!this->asTextureProxy() ||
        this->asTextureProxy()->proxyMipmapped() == skgpu::Mipmapped::kNo) {
        return false;
    }

    AutoSTArray<16, int32_t> ws(numLevels), hs(numLevels);
    AutoSTArray<16, size_t> bpps(numLevels), rbs(numLevels);
    for (int i = 0; i < numLevels; ++i) {
        if (src[i].colorInfo() != src[0].colorInfo()) {
            return false;
        }
        ws[i] = src[i].width();
        hs[i] = src[i].height();
        bpps[i] = src[i].info().bpp();
        rbs[i] = src[i].rowBytes();
    }
    if (!skia_rs_ganesh_surface_validate_write_mip_levels(this->width(),
                                                          this->height(),
                                                          static_cast<size_t>(numLevels),
                                                          ws.get(),
                                                          hs.get(),
                                                          bpps.get(),
                                                          rbs.get())) {
        return false;
    }
    return this->internalWritePixels(dContext, src, numLevels, {0, 0});
}

bool SurfaceContext::internalWritePixels(GrDirectContext* dContext,
                                         const GrCPixmap src[],
                                         int numLevels,
                                         SkIPoint pt) {
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceContext", "internalWritePixels", fContext);

    SkASSERT(numLevels >= 1);
    SkASSERT(src);
    SkASSERT((src[0].dimensions() == this->dimensions() && pt.isZero()) || numLevels == 1);
    SkASSERT(numLevels == 1 || (this->asTextureProxy() &&
                                this->asTextureProxy()->mipmapped() == skgpu::Mipmapped::kYes));
    SkASSERT(SkIRect::MakeSize(this->dimensions()).contains(
            SkIRect::MakePtSize(pt, src[0].dimensions())));

    if (!dContext) {
        return false;
    }
    if (this->asSurfaceProxy()->readOnly()) {
        return false;
    }
    if (src[0].colorType() == GrColorType::kUnknown) {
        return false;
    }
    if (!skia_rs_ganesh_surface_alpha_types_compatible(
                static_cast<int32_t>(src[0].alphaType()),
                static_cast<int32_t>(this->colorInfo().alphaType()))) {
        return false;
    }

    GrSurfaceProxy* dstProxy = this->asSurfaceProxy();
    if (dstProxy->framebufferOnly()) {
        return false;
    }
    if (!dstProxy->instantiate(dContext->priv().resourceProvider())) {
        return false;
    }

    GrSurface* dstSurface = dstProxy->peekSurface();

    SkColorSpaceXformSteps::Flags flags =
            SkColorSpaceXformSteps{src[0].colorInfo(), this->colorInfo()}.fFlags;
    bool unpremul            = flags.unpremul,
         needColorConversion = flags.linearize || flags.gamut_transform || flags.encode,
         premul              = flags.premul;

    const GrCaps* caps = dContext->priv().caps();
    auto rgbaDefaultFormat =
            caps->getDefaultBackendFormat(GrColorType::kRGBA_8888, GrRenderable::kNo);
    GrColorType srcColorType = src[0].colorType();
    GrColorType dstColorType = this->colorInfo().colorType();
    auto [allowedColorType, _] = caps->supportedWritePixelsColorType(
            dstColorType, dstProxy->backendFormat(), srcColorType);

    FfiWritePixelsPlanInput planIn{};
    planIn.avoid_write_pixels_fast_path = caps->avoidWritePixelsFastPath();
    planIn.premul = premul;
    planIn.unpremul = unpremul;
    planIn.need_color_conversion = needColorConversion;
    planIn.src_is_rgba_or_bgra8888 =
            (srcColorType == GrColorType::kRGBA_8888 || srcColorType == GrColorType::kBGRA_8888);
    planIn.dst_is_rgba_or_bgra8888 =
            (dstColorType == GrColorType::kRGBA_8888 || dstColorType == GrColorType::kBGRA_8888);
    planIn.is_fill_context = SkToBool(this->asFillContext());
    planIn.rgba_default_valid = rgbaDefaultFormat.isValid();
    planIn.origin = origin_to_u8(this->origin());
    planIn.src_matches_allowed_ct = (srcColorType == allowedColorType);
    planIn.write_pixels_row_bytes_support = caps->writePixelsRowBytesSupport();
    planIn.dst_height = dstSurface->height();
    planIn.src0_height = src[0].height();
    planIn.pt_y = pt.fY;

    FfiWritePixelsPlan plan{};
    skia_rs_ganesh_surface_plan_write_pixels(&planIn, &plan);

    bool canvas2DFastPath = plan.eligible_canvas2d_fast_path;
    if (canvas2DFastPath) {
        if (!dContext->priv().hasCheckedPMUPMConversion()) {
            GrDirectContext::FlushResult result = dContext->priv().flushSurfaces({});
            if (!result.fSuccess) {
                return false;
            }
        }
        canvas2DFastPath = dContext->priv().validPMUPMConversionExists();
    }

    RETURN_FALSE_IF_ABANDONED

    if ((!caps->surfaceSupportsWritePixels(dstSurface) || canvas2DFastPath) && numLevels == 1) {
        GrColorInfo tempColorInfo;
        GrBackendFormat format;
        skgpu::Swizzle tempReadSwizzle;
        if (canvas2DFastPath) {
            tempColorInfo = {
                    GrColorType::kRGBA_8888, kUnpremul_SkAlphaType, this->colorInfo().refColorSpace()};
            format = rgbaDefaultFormat;
        } else {
            tempColorInfo = this->colorInfo();
            format = dstProxy->backendFormat().makeTexture2D();
            if (!format.isValid()) {
                return false;
            }
            tempReadSwizzle = this->readSwizzle();
        }

        GrSurfaceOrigin tempOrigin = u8_to_origin(plan.temp_origin);
        auto tempProxy = dContext->priv().proxyProvider()->createProxy(
                format,
                src[0].dimensions(),
                GrRenderable::kNo,
                1,
                skgpu::Mipmapped::kNo,
                SkBackingFit::kApprox,
                skgpu::Budgeted::kYes,
                GrProtected::kNo,
                "SurfaceContext_InternalWritePixels");
        if (!tempProxy) {
            return false;
        }
        GrSurfaceProxyView tempView(tempProxy, tempOrigin, tempReadSwizzle);
        SurfaceContext tempCtx(dContext, tempView, tempColorInfo);

        GrCPixmap origSrcBase = src[0];
        GrCPixmap srcBase = origSrcBase;
        if (canvas2DFastPath) {
            srcBase = GrCPixmap(origSrcBase.info().makeColorType(GrColorType::kRGBA_8888),
                                origSrcBase.addr(),
                                origSrcBase.rowBytes());
        }
        if (!tempCtx.writePixels(dContext, srcBase, {0, 0})) {
            return false;
        }

        if (this->asFillContext()) {
            std::unique_ptr<GrFragmentProcessor> fp;
            if (canvas2DFastPath) {
                fp = dContext->priv().createUPMToPMEffect(
                        GrTextureEffect::Make(std::move(tempView), tempColorInfo.alphaType()));
                if (origSrcBase.colorType() == GrColorType::kBGRA_8888) {
                    fp = GrFragmentProcessor::SwizzleOutput(std::move(fp), skgpu::Swizzle::BGRA());
                }
            } else {
                fp = GrTextureEffect::Make(std::move(tempView), tempColorInfo.alphaType());
            }
            if (!fp) {
                return false;
            }
            this->asFillContext()->fillRectToRectWithFP(
                    SkIRect::MakeSize(srcBase.dimensions()),
                    SkIRect::MakePtSize(pt, srcBase.dimensions()),
                    std::move(fp));
        } else {
            SkIRect srcRect = SkIRect::MakeSize(srcBase.dimensions());
            SkIPoint dstPoint = SkIPoint::Make(pt.fX, pt.fY);
            if (!this->copy(std::move(tempProxy), srcRect, dstPoint)) {
                return false;
            }
        }
        return true;
    }

    size_t tmpSize = 0;
    if (plan.must_be_tight || plan.convert_all) {
        AutoSTArray<16, size_t> rbs(numLevels), mrbs(numLevels), amrbs(numLevels);
        AutoSTArray<16, int32_t> hs(numLevels);
        for (int i = 0; i < numLevels; ++i) {
            rbs[i] = src[i].rowBytes();
            mrbs[i] = src[i].info().minRowBytes();
            amrbs[i] = src[i].info().makeColorType(allowedColorType).minRowBytes();
            hs[i] = src[i].height();
        }
        if (!skia_rs_ganesh_surface_compute_write_tmp_size(plan.convert_all,
                                                           plan.must_be_tight,
                                                           static_cast<size_t>(numLevels),
                                                           rbs.get(),
                                                           mrbs.get(),
                                                           amrbs.get(),
                                                           hs.get(),
                                                           &tmpSize)) {
            return false;
        }
    }

    auto tmpData = tmpSize ? SkData::MakeUninitialized(tmpSize) : nullptr;
    if (tmpSize && !tmpData) {
        return false;
    }
    void* tmp = tmpSize ? tmpData->writable_data() : nullptr;
    AutoSTArray<15, GrMipLevel> srcLevels(numLevels);
    bool ownAllStorage = true;
    for (int i = 0; i < numLevels; ++i) {
        if (plan.convert_all ||
            (plan.must_be_tight && src[i].rowBytes() != src[i].info().minRowBytes())) {
            GrImageInfo tmpInfo(allowedColorType,
                                this->colorInfo().alphaType(),
                                this->colorInfo().refColorSpace(),
                                src[i].dimensions());
            auto tmpRB = tmpInfo.minRowBytes();
            GrPixmap tmpPM(tmpInfo, tmp, tmpRB);
            SkAssertResult(GrConvertPixels(tmpPM, src[i], plan.flip));
            srcLevels[i] = {tmpPM.addr(), tmpPM.rowBytes(), tmpData};
            tmp = SkTAddOffset<void>(tmp, tmpRB * tmpPM.height());
        } else {
            srcLevels[i] = {src[i].addr(), src[i].rowBytes(), src[i].pixelStorage()};
            ownAllStorage &= src[i].ownsPixels();
        }
    }
    pt.fY = plan.write_pt_y;

    auto flushSurfaceAndCheckSuccess = [dContext](GrSurfaceProxy* proxy) {
        GrDirectContext::FlushResult result = dContext->priv().flushSurface(proxy);
        return result.fSuccess;
    };

    if (!caps->preferVRAMUseOverFlushes()) {
        if (!flushSurfaceAndCheckSuccess(dstProxy)) {
            return false;
        }
    }

    if (!dContext->priv().drawingManager()->newWritePixelsTask(
                sk_ref_sp(dstProxy),
                SkIRect::MakePtSize(pt, src[0].dimensions()),
                allowedColorType,
                this->colorInfo().colorType(),
                srcLevels.begin(),
                numLevels)) {
        return false;
    }
    if (numLevels > 1) {
        dstProxy->asTextureProxy()->markMipmapsClean();
    }
    if (!ownAllStorage) {
        if (!flushSurfaceAndCheckSuccess(dstProxy)) {
            return false;
        }
    }
    return true;
}

void SurfaceContext::asyncRescaleAndReadPixels(GrDirectContext* dContext,
                                               const SkImageInfo& info,
                                               const SkIRect& srcRect,
                                               RescaleGamma rescaleGamma,
                                               RescaleMode rescaleMode,
                                               ReadPixelsCallback callback,
                                               ReadPixelsContext callbackContext) {
    if (!dContext) {
        callback(callbackContext, nullptr);
        return;
    }
    auto rt = this->asRenderTargetProxy();
    if (rt && rt->wrapsVkSecondaryCB()) {
        callback(callbackContext, nullptr);
        return;
    }
    if (rt && rt->framebufferOnly()) {
        callback(callbackContext, nullptr);
        return;
    }
    auto dstCT = SkColorTypeToGrColorType(info.colorType());
    if (dstCT == GrColorType::kUnknown) {
        callback(callbackContext, nullptr);
        return;
    }
    bool needsRescale = skia_rs_ganesh_surface_async_read_needs_rescale(
            srcRect.width(),
            srcRect.height(),
            info.width(),
            info.height(),
            origin_to_u8(this->origin()),
            static_cast<int32_t>(this->colorInfo().alphaType()),
            static_cast<int32_t>(info.alphaType()),
            SkColorSpace::Equals(this->colorInfo().colorSpace(), info.colorSpace()));

    auto surfaceBackendFormat = this->asSurfaceProxy()->backendFormat();
    auto readInfo = this->caps()->supportedReadPixelsColorType(
            this->colorInfo().colorType(), surfaceBackendFormat, dstCT);
    if (readInfo.fColorType == GrColorType::kUnknown) {
        callback(callbackContext, nullptr);
        return;
    }
    if (!skia_rs_ganesh_surface_read_channels_compatible(
                GrColorTypeChannelFlags(this->colorInfo().colorType()),
                GrColorTypeChannelFlags(dstCT),
                GrColorTypeChannelFlags(readInfo.fColorType))) {
        callback(callbackContext, nullptr);
        return;
    }

    std::unique_ptr<SurfaceFillContext> tempFC;
    int x = srcRect.fLeft;
    int y = srcRect.fTop;
    if (needsRescale) {
        auto tempInfo = GrImageInfo(info).makeColorType(this->colorInfo().colorType());
        tempFC = this->rescale(
                tempInfo, kTopLeft_GrSurfaceOrigin, srcRect, rescaleGamma, rescaleMode);
        if (!tempFC) {
            callback(callbackContext, nullptr);
            return;
        }
        SkASSERT(SkColorSpace::Equals(tempFC->colorInfo().colorSpace(), info.colorSpace()));
        SkASSERT(tempFC->origin() == kTopLeft_GrSurfaceOrigin);
        x = y = 0;
    }
    auto srcCtx = tempFC ? tempFC.get() : this;
    srcCtx->asyncReadPixels(dContext,
                            SkIRect::MakePtSize({x, y}, info.dimensions()),
                            info.colorType(),
                            callback,
                            callbackContext);
}

struct SurfaceContext::AsyncReadPixelContext {
    ReadPixelsCallback* fClientCallback;
    ReadPixelsContext fClientContext;
    SkISize fSize;
    raw_ptr<GrClientMappedBufferManager> fMappedBufferManager;

    PixelTransferResult fPrimaryTransfer;
    PixelTransferResult fUTransfer = {};
    PixelTransferResult fVTransfer = {};
    PixelTransferResult fATransfer = {};

    AsyncReadPixelContext(ReadPixelsCallback* clientCallback,
                          ReadPixelsContext clientContext,
                          SkISize size,
                          GrClientMappedBufferManager* manager,
                          PixelTransferResult&& rgbaTransfer)
            : fClientCallback(clientCallback)
            , fClientContext(clientContext)
            , fSize(size)
            , fMappedBufferManager(manager)
            , fPrimaryTransfer(std::move(rgbaTransfer))
            , fUTransfer{}
            , fVTransfer{}
            , fATransfer{} {}

    AsyncReadPixelContext(ReadPixelsCallback* clientCallback,
                          ReadPixelsContext clientContext,
                          SkISize size,
                          GrClientMappedBufferManager* manager,
                          PixelTransferResult&& yTransfer,
                          PixelTransferResult&& uTransfer,
                          PixelTransferResult&& vTransfer,
                          PixelTransferResult&& aTransfer)
            : fClientCallback(clientCallback)
            , fClientContext(clientContext)
            , fSize(size)
            , fMappedBufferManager(manager)
            , fPrimaryTransfer(std::move(yTransfer))
            , fUTransfer(std::move(uTransfer))
            , fVTransfer(std::move(vTransfer))
            , fATransfer(std::move(aTransfer)) {}

    void setSubmitted(bool success) {
        SkASSERT(fSubmitted == 0);
        if (success) {
            for (auto transfer : {&fPrimaryTransfer, &fUTransfer, &fVTransfer, &fATransfer}) {
                if (!transfer->fTransferBuffer) {
                    break;
                }
                if (!transfer->fTransferTask || !transfer->fTransferTask->executionSuccessful()) {
                    success = false;
                    break;
                }
            }
        }
        if (skia_rs_ganesh_surface_async_read_state_submitted(&fSubmitted, fFinished, success)) {
            this->runClientCallback();
        }
    }

    void setFinished() {
        if (skia_rs_ganesh_surface_async_read_state_finished(fSubmitted, &fFinished)) {
            this->runClientCallback();
        }
    }

    void runClientCallback() {
        using AsyncReadResult = skgpu::TAsyncReadResult<GrGpuBuffer,
                                                        GrDirectContext::DirectContextID,
                                                        PixelTransferResult>;

        std::unique_ptr<AsyncReadResult> result;
        if (fSubmitted == 1) {
            result = std::make_unique<AsyncReadResult>(fMappedBufferManager->ownerID());
        }

        using Plane = std::pair<const PixelTransferResult*, SkISize>;
        SkISize uvSize = {fSize.width() / 2, fSize.height() / 2};
        for (auto [transfer, size] : {Plane{&fPrimaryTransfer, fSize},
                                      Plane{&fUTransfer, uvSize},
                                      Plane{&fVTransfer, uvSize},
                                      Plane{&fATransfer, fSize}}) {
            if (!transfer->fTransferBuffer) {
                break;
            }
            if (result && !result->addTransferResult(
                                  *transfer, size, transfer->fRowBytes, fMappedBufferManager.get())) {
                result.reset();
            }
            if (!result && transfer->fTransferBuffer->isMapped()) {
                transfer->fTransferBuffer->unmap();
            }
        }
        (*fClientCallback)(fClientContext, std::move(result));
        delete this;
    }

private:
    uint8_t fSubmitted = 0;  // 0=Unsubmitted, 1=Success, 2=Failure
    bool fFinished = false;
};

void SurfaceContext::asyncReadPixels(GrDirectContext* dContext,
                                     const SkIRect& rect,
                                     SkColorType colorType,
                                     ReadPixelsCallback callback,
                                     ReadPixelsContext callbackContext) {
    using AsyncReadResult = skgpu::TAsyncReadResult<GrGpuBuffer,
                                                    GrDirectContext::DirectContextID,
                                                    PixelTransferResult>;

    SkASSERT(rect.fLeft >= 0 && rect.fRight <= this->width());
    SkASSERT(rect.fTop >= 0 && rect.fBottom <= this->height());

    if (!dContext || this->asSurfaceProxy()->isProtected() == GrProtected::kYes) {
        callback(callbackContext, nullptr);
        return;
    }

    auto mappedBufferManager = dContext->priv().clientMappedBufferManager();
    auto transferResult = this->transferPixels(SkColorTypeToGrColorType(colorType), rect);

    if (!transferResult.fTransferBuffer) {
        auto ii = SkImageInfo::Make(rect.size(),
                                    colorType,
                                    this->colorInfo().alphaType(),
                                    this->colorInfo().refColorSpace());
        static const GrDirectContext::DirectContextID kInvalid;
        auto result = std::make_unique<AsyncReadResult>(kInvalid);
        GrPixmap pm = GrPixmap::Allocate(ii);
        result->addCpuPlane(pm.pixelStorage(), pm.rowBytes());

        SkIPoint pt{rect.fLeft, rect.fTop};
        if (!this->readPixels(dContext, pm, pt)) {
            callback(callbackContext, nullptr);
            return;
        }
        callback(callbackContext, std::move(result));
        return;
    }

    auto* asyncContext = new AsyncReadPixelContext{callback,
                                                   callbackContext,
                                                   rect.size(),
                                                   mappedBufferManager,
                                                   std::move(transferResult)};

    GrFlushInfo flushInfo;
    flushInfo.fSubmittedContext = flushInfo.fFinishedContext = asyncContext;
    flushInfo.fSubmittedProc = [](GrGpuSubmittedContext c, bool success) {
        reinterpret_cast<AsyncReadPixelContext*>(c)->setSubmitted(success);
    };
    flushInfo.fFinishedProc = [](GrGpuSubmittedContext c) {
        reinterpret_cast<AsyncReadPixelContext*>(c)->setFinished();
    };

    (void)dContext->priv().flushSurface(
            this->asSurfaceProxy(), SkSurfaces::BackendSurfaceAccess::kNoAccess, flushInfo);
}

void SurfaceContext::asyncRescaleAndReadPixelsYUV420(GrDirectContext* dContext,
                                                     SkYUVColorSpace yuvColorSpace,
                                                     bool readAlpha,
                                                     sk_sp<SkColorSpace> dstColorSpace,
                                                     const SkIRect& srcRect,
                                                     SkISize dstSize,
                                                     RescaleGamma rescaleGamma,
                                                     RescaleMode rescaleMode,
                                                     ReadPixelsCallback callback,
                                                     ReadPixelsContext callbackContext) {
    using AsyncReadResult = skgpu::TAsyncReadResult<GrGpuBuffer,
                                                    GrDirectContext::DirectContextID,
                                                    PixelTransferResult>;

    SkASSERT(srcRect.fLeft >= 0 && srcRect.fRight <= this->width());
    SkASSERT(srcRect.fTop >= 0 && srcRect.fBottom <= this->height());
    SkASSERT(!dstSize.isZero());
    SkASSERT((dstSize.width() % 2 == 0) && (dstSize.height() % 2 == 0));

    if (!dContext) {
        callback(callbackContext, nullptr);
        return;
    }
    auto rt = this->asRenderTargetProxy();
    if (rt && rt->wrapsVkSecondaryCB()) {
        callback(callbackContext, nullptr);
        return;
    }
    if (rt && rt->framebufferOnly()) {
        callback(callbackContext, nullptr);
        return;
    }
    if (this->asSurfaceProxy()->isProtected() == GrProtected::kYes) {
        callback(callbackContext, nullptr);
        return;
    }
    int x = srcRect.fLeft;
    int y = srcRect.fTop;
    bool needsRescale = srcRect.size() != dstSize ||
                        !SkColorSpace::Equals(this->colorInfo().colorSpace(), dstColorSpace.get());
    GrSurfaceProxyView srcView = this->readSurfaceView();
    if (needsRescale) {
        auto info = SkImageInfo::Make(
                dstSize, kRGBA_8888_SkColorType, this->colorInfo().alphaType(), dstColorSpace);
        auto tempFC = this->rescale(
                info, kTopLeft_GrSurfaceOrigin, srcRect, rescaleGamma, rescaleMode);
        if (!tempFC) {
            callback(callbackContext, nullptr);
            return;
        }
        SkASSERT(SkColorSpace::Equals(tempFC->colorInfo().colorSpace(), info.colorSpace()));
        SkASSERT(tempFC->origin() == kTopLeft_GrSurfaceOrigin);
        x = y = 0;
        srcView = tempFC->readSurfaceView();
    } else if (!srcView.asTextureProxy()) {
        srcView = GrSurfaceProxyView::Copy(
                fContext,
                std::move(srcView),
                skgpu::Mipmapped::kNo,
                srcRect,
                SkBackingFit::kApprox,
                skgpu::Budgeted::kYes,
                "SurfaceContext_AsyncRescaleAndReadPixelsYUV420");
        if (!srcView) {
            callback(callbackContext, nullptr);
            return;
        }
        SkASSERT(srcView.asTextureProxy());
        x = y = 0;
    }

    auto yaInfo = SkImageInfo::MakeA8(dstSize);
    auto yFC = dContext->priv().makeSFCWithFallback(
            yaInfo, SkBackingFit::kApprox, 1, skgpu::Mipmapped::kNo, skgpu::Protected::kNo);
    std::unique_ptr<SurfaceFillContext> aFC;
    if (readAlpha) {
        aFC = dContext->priv().makeSFCWithFallback(
                yaInfo, SkBackingFit::kApprox, 1, skgpu::Mipmapped::kNo, skgpu::Protected::kNo);
    }
    auto uvInfo = yaInfo.makeWH(yaInfo.width() / 2, yaInfo.height() / 2);
    auto uFC = dContext->priv().makeSFCWithFallback(
            uvInfo, SkBackingFit::kApprox, 1, skgpu::Mipmapped::kNo, skgpu::Protected::kNo);
    auto vFC = dContext->priv().makeSFCWithFallback(
            uvInfo, SkBackingFit::kApprox, 1, skgpu::Mipmapped::kNo, skgpu::Protected::kNo);

    if (!yFC || !uFC || !vFC || (readAlpha && !aFC)) {
        callback(callbackContext, nullptr);
        return;
    }

    float baseM[20];
    SkColorMatrix_RGB2YUV(yuvColorSpace, baseM);
    float yM[20], uM[20], vM[20];
    skia_rs_ganesh_surface_extract_yuv420_matrices(baseM, yM, uM, vM);

    auto texMatrix = SkMatrix::Translate(x, y);

    auto [readCT, offsetAlignment] = this->caps()->supportedReadPixelsColorType(
            yFC->colorInfo().colorType(),
            yFC->asSurfaceProxy()->backendFormat(),
            GrColorType::kAlpha_8);
    if (readCT == GrColorType::kUnknown) {
        callback(callbackContext, nullptr);
        return;
    }
    bool doSynchronousRead =
            !this->caps()->transferFromSurfaceToBufferSupport() || !offsetAlignment;
    PixelTransferResult yTransfer, aTransfer, uTransfer, vTransfer;

    auto yFP = GrTextureEffect::Make(srcView, this->colorInfo().alphaType(), texMatrix);
    yFP = GrFragmentProcessor::ColorMatrix(std::move(yFP), yM, false, true, false);
    yFC->fillWithFP(std::move(yFP));
    if (!doSynchronousRead) {
        yTransfer = yFC->transferPixels(GrColorType::kAlpha_8, SkIRect::MakeSize(yFC->dimensions()));
        if (!yTransfer.fTransferBuffer) {
            callback(callbackContext, nullptr);
            return;
        }
    }

    if (readAlpha) {
        auto aFP = GrTextureEffect::Make(srcView, this->colorInfo().alphaType(), texMatrix);
        SkASSERT(baseM[15] == 0 && baseM[16] == 0 && baseM[17] == 0 && baseM[18] == 1 &&
                 baseM[19] == 0);
        aFC->fillWithFP(std::move(aFP));
        if (!doSynchronousRead) {
            aTransfer =
                    aFC->transferPixels(GrColorType::kAlpha_8, SkIRect::MakeSize(aFC->dimensions()));
            if (!aTransfer.fTransferBuffer) {
                callback(callbackContext, nullptr);
                return;
            }
        }
    }

    texMatrix.preScale(2.f, 2.f);
    auto uFP = GrTextureEffect::Make(
            srcView, this->colorInfo().alphaType(), texMatrix, GrSamplerState::Filter::kLinear);
    uFP = GrFragmentProcessor::ColorMatrix(std::move(uFP), uM, false, true, false);
    uFC->fillWithFP(std::move(uFP));
    if (!doSynchronousRead) {
        uTransfer = uFC->transferPixels(GrColorType::kAlpha_8, SkIRect::MakeSize(uFC->dimensions()));
        if (!uTransfer.fTransferBuffer) {
            callback(callbackContext, nullptr);
            return;
        }
    }

    auto vFP = GrTextureEffect::Make(std::move(srcView),
                                     this->colorInfo().alphaType(),
                                     texMatrix,
                                     GrSamplerState::Filter::kLinear);
    vFP = GrFragmentProcessor::ColorMatrix(std::move(vFP), vM, false, true, false);
    vFC->fillWithFP(std::move(vFP));
    if (!doSynchronousRead) {
        vTransfer = vFC->transferPixels(GrColorType::kAlpha_8, SkIRect::MakeSize(vFC->dimensions()));
        if (!vTransfer.fTransferBuffer) {
            callback(callbackContext, nullptr);
            return;
        }
    }

    if (doSynchronousRead) {
        GrPixmap yPmp = GrPixmap::Allocate(yaInfo);
        GrPixmap uPmp = GrPixmap::Allocate(uvInfo);
        GrPixmap vPmp = GrPixmap::Allocate(uvInfo);
        GrPixmap aPmp;
        if (readAlpha) {
            aPmp = GrPixmap::Allocate(yaInfo);
        }
        if (!yFC->readPixels(dContext, yPmp, {0, 0}) ||
            !uFC->readPixels(dContext, uPmp, {0, 0}) ||
            !vFC->readPixels(dContext, vPmp, {0, 0}) ||
            (readAlpha && !aFC->readPixels(dContext, aPmp, {0, 0}))) {
            callback(callbackContext, nullptr);
            return;
        }
        auto result = std::make_unique<AsyncReadResult>(dContext->directContextID());
        result->addCpuPlane(yPmp.pixelStorage(), yPmp.rowBytes());
        result->addCpuPlane(uPmp.pixelStorage(), uPmp.rowBytes());
        result->addCpuPlane(vPmp.pixelStorage(), vPmp.rowBytes());
        if (readAlpha) {
            result->addCpuPlane(aPmp.pixelStorage(), aPmp.rowBytes());
        }
        callback(callbackContext, std::move(result));
        return;
    }

    auto* asyncContext = new AsyncReadPixelContext{callback,
                                                   callbackContext,
                                                   dstSize,
                                                   dContext->priv().clientMappedBufferManager(),
                                                   std::move(yTransfer),
                                                   std::move(uTransfer),
                                                   std::move(vTransfer),
                                                   std::move(aTransfer)};

    GrFlushInfo flushInfo;
    flushInfo.fSubmittedContext = flushInfo.fFinishedContext = asyncContext;
    flushInfo.fSubmittedProc = [](GrGpuSubmittedContext c, bool success) {
        reinterpret_cast<AsyncReadPixelContext*>(c)->setSubmitted(success);
    };
    flushInfo.fFinishedProc = [](GrGpuSubmittedContext c) {
        reinterpret_cast<AsyncReadPixelContext*>(c)->setFinished();
    };

    (void)dContext->priv().flushSurface(
            this->asSurfaceProxy(), SkSurfaces::BackendSurfaceAccess::kNoAccess, flushInfo);
}

sk_sp<GrRenderTask> SurfaceContext::copy(sk_sp<GrSurfaceProxy> src,
                                         SkIRect srcRect,
                                         SkIPoint dstPoint) {
    if (!GrClipSrcRectAndDstPoint(this->dimensions(), &dstPoint, src->dimensions(), &srcRect)) {
        return nullptr;
    }

    SkIRect dstRect = SkIRect::MakePtSize(dstPoint, srcRect.size());
    return this->copyScaled(src, srcRect, dstRect, GrSamplerState::Filter::kNearest);
}

sk_sp<GrRenderTask> SurfaceContext::copyScaled(sk_sp<GrSurfaceProxy> src,
                                               SkIRect srcRect,
                                               SkIRect dstRect,
                                               GrSamplerState::Filter filter) {
    ASSERT_SINGLE_OWNER
    RETURN_NULLPTR_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceContext", "copyScaled", fContext);

    const GrCaps* caps = fContext->priv().caps();
    if (this->asSurfaceProxy()->framebufferOnly()) {
        return nullptr;
    }
    if (!caps->canCopySurface(this->asSurfaceProxy(), dstRect, src.get(), srcRect)) {
        return nullptr;
    }

    if (filter == GrSamplerState::Filter::kLinear && !src->isFunctionallyExact()) {
#if defined(SK_USE_SAFE_INSET_FOR_TEXTURE_SAMPLING)
        constexpr bool kUseSafeInset = true;
#else
        constexpr bool kUseSafeInset = false;
#endif
        if (!skia_rs_ganesh_surface_can_copy_scaled_linear_approx(
                    srcRect,
                    dstRect,
                    src->width(),
                    src->height(),
                    src->backingStoreDimensions().width(),
                    src->backingStoreDimensions().height(),
                    kUseSafeInset)) {
            return nullptr;
        }
    }

    SkASSERT(src->backendFormat().textureType() != GrTextureType::kExternal);
    SkASSERT(src->backendFormat() == this->asSurfaceProxy()->backendFormat());
    return this->drawingManager()->newCopyRenderTask(
            this->asSurfaceProxyRef(), dstRect, std::move(src), srcRect, filter, this->origin());
}

std::unique_ptr<SurfaceFillContext> SurfaceContext::rescale(const GrImageInfo& info,
                                                            GrSurfaceOrigin origin,
                                                            SkIRect srcRect,
                                                            RescaleGamma rescaleGamma,
                                                            RescaleMode rescaleMode) {
    auto sfc = fContext->priv().makeSFCWithFallback(info,
                                                    SkBackingFit::kExact,
                                                    1,
                                                    skgpu::Mipmapped::kNo,
                                                    this->asSurfaceProxy()->isProtected(),
                                                    origin);
    if (!sfc || !this->rescaleInto(sfc.get(),
                                   SkIRect::MakeSize(sfc->dimensions()),
                                   srcRect,
                                   rescaleGamma,
                                   rescaleMode)) {
        return nullptr;
    }
    return sfc;
}

bool SurfaceContext::rescaleInto(SurfaceFillContext* dst,
                                 SkIRect dstRect,
                                 SkIRect srcRect,
                                 RescaleGamma rescaleGamma,
                                 RescaleMode rescaleMode) {
    SkASSERT(dst);
    if (!SkIRect::MakeSize(dst->dimensions()).contains(dstRect)) {
        return false;
    }
    auto rtProxy = this->asRenderTargetProxy();
    if (rtProxy && rtProxy->wrapsVkSecondaryCB()) {
        return false;
    }
    if (this->asSurfaceProxy()->framebufferOnly()) {
        return false;
    }

    GrSurfaceProxyView texView = this->readSurfaceView();
    auto ensureTexturable = [this](GrSurfaceProxyView view, SkIRect sr) {
        if (!view.asTextureProxy()) {
            view = GrSurfaceProxyView::Copy(fContext,
                                            std::move(view),
                                            skgpu::Mipmapped::kNo,
                                            sr,
                                            SkBackingFit::kApprox,
                                            skgpu::Budgeted::kNo,
                                            "SurfaceContext_RescaleInto");
            if (view) {
                SkASSERT(view.asTextureProxy());
                sr = SkIRect::MakeSize(sr.size());
            }
        }
        return std::make_pair(std::move(view), sr);
    };

    SkISize finalSize = dstRect.size();
    if (finalSize == srcRect.size()) {
        rescaleGamma = RescaleGamma::kSrc;
        rescaleMode = RescaleMode::kNearest;
    }

    std::unique_ptr<SurfaceFillContext> tempA;
    std::unique_ptr<SurfaceFillContext> tempB;

    if (rescaleGamma == RescaleGamma::kLinear && this->colorInfo().colorSpace() &&
        !this->colorInfo().colorSpace()->gammaIsLinear()) {
        std::tie(texView, srcRect) = ensureTexturable(texView, srcRect);
        if (!texView) {
            return false;
        }
        auto cs = this->colorInfo().colorSpace()->makeLinearGamma();
        GrImageInfo ii(GrColorType::kRGBA_F16,
                       dst->colorInfo().alphaType(),
                       std::move(cs),
                       srcRect.size());
        auto linearRTC = fContext->priv().makeSFCWithFallback(std::move(ii),
                                                              SkBackingFit::kApprox,
                                                              1,
                                                              skgpu::Mipmapped::kNo,
                                                              texView.proxy()->isProtected(),
                                                              dst->origin());
        if (!linearRTC) {
            return false;
        }
        auto fp = GrTextureEffect::Make(std::move(texView),
                                        this->colorInfo().alphaType(),
                                        SkMatrix::Translate(srcRect.topLeft()),
                                        GrSamplerState::Filter::kNearest,
                                        GrSamplerState::MipmapMode::kNone);
        fp = GrColorSpaceXformEffect::Make(
                std::move(fp), this->colorInfo(), linearRTC->colorInfo());
        linearRTC->fillWithFP(std::move(fp));
        texView = linearRTC->readSurfaceView();
        SkASSERT(texView.asTextureProxy());
        tempA = std::move(linearRTC);
        srcRect = SkIRect::MakeSize(srcRect.size());
    }

    do {
        FfiRescaleStepPlan step{};
        skia_rs_ganesh_surface_compute_rescale_step(srcRect.width(),
                                                    srcRect.height(),
                                                    finalSize.width(),
                                                    finalSize.height(),
                                                    static_cast<uint8_t>(rescaleMode),
                                                    &step);
        SkISize nextDims{step.next_w, step.next_h};

        auto input = tempA ? tempA.get() : this;
        sk_sp<GrColorSpaceXform> xform;
        SurfaceFillContext* stepDst;
        SkIRect stepDstRect;
        if (step.is_final_step) {
            stepDst = dst;
            stepDstRect = dstRect;
            xform = GrColorSpaceXform::Make(input->colorInfo(), dst->colorInfo());
        } else {
            GrImageInfo nextInfo(input->colorInfo(), nextDims);
            tempB = fContext->priv().makeSFCWithFallback(nextInfo,
                                                         SkBackingFit::kApprox,
                                                         1,
                                                         skgpu::Mipmapped::kNo,
                                                         texView.proxy()->isProtected());
            if (!tempB) {
                return false;
            }
            stepDst = tempB.get();
            stepDstRect = SkIRect::MakeSize(tempB->dimensions());
        }
        std::unique_ptr<GrFragmentProcessor> fp;
        if (rescaleMode == RescaleMode::kRepeatedCubic) {
            std::tie(texView, srcRect) = ensureTexturable(texView, srcRect);
            if (!texView) {
                return false;
            }
            auto dir = step.bicubic_dir == 1
                               ? GrBicubicEffect::Direction::kX
                               : (step.bicubic_dir == 2 ? GrBicubicEffect::Direction::kY
                                                        : GrBicubicEffect::Direction::kXY);
            static constexpr auto kWM = GrSamplerState::WrapMode::kClamp;
            static constexpr auto kKernel = GrBicubicEffect::gCatmullRom;
            fp = GrBicubicEffect::MakeSubset(std::move(texView),
                                             input->colorInfo().alphaType(),
                                             SkMatrix::I(),
                                             kWM,
                                             kWM,
                                             SkRect::Make(srcRect),
                                             kKernel,
                                             dir,
                                             *this->caps());
        } else {
            auto filter = rescaleMode == RescaleMode::kNearest ? GrSamplerState::Filter::kNearest
                                                               : GrSamplerState::Filter::kLinear;
            if (xform || texView.origin() != stepDst->origin() ||
                !stepDst->copyScaled(texView.refProxy(), srcRect, stepDstRect, filter)) {
                std::tie(texView, srcRect) = ensureTexturable(texView, srcRect);
                if (!texView) {
                    return false;
                }
                auto srcRectF = SkRect::Make(srcRect);
                fp = GrTextureEffect::MakeSubset(std::move(texView),
                                                 this->colorInfo().alphaType(),
                                                 SkMatrix::I(),
                                                 {filter, GrSamplerState::MipmapMode::kNone},
                                                 srcRectF,
                                                 srcRectF,
                                                 *this->caps());
            }
        }
        if (xform) {
            SkASSERT(SkToBool(fp));
            fp = GrColorSpaceXformEffect::Make(std::move(fp), std::move(xform));
        }
        if (fp) {
            stepDst->fillRectToRectWithFP(srcRect, stepDstRect, std::move(fp));
        }
        texView = stepDst->readSurfaceView();
        tempA = std::move(tempB);
        srcRect = SkIRect::MakeSize(nextDims);
    } while (srcRect.size() != finalSize);
    return true;
}

SurfaceContext::PixelTransferResult SurfaceContext::transferPixels(GrColorType dstCT,
                                                                   const SkIRect& rect) {
    SkASSERT(rect.fLeft >= 0 && rect.fRight <= this->width());
    SkASSERT(rect.fTop >= 0 && rect.fBottom <= this->height());
    auto direct = fContext->asDirectContext();
    if (!direct) {
        return {};
    }
    auto rtProxy = this->asRenderTargetProxy();
    if (rtProxy && rtProxy->wrapsVkSecondaryCB()) {
        return {};
    }

    auto proxy = this->asSurfaceProxy();
    auto supportedRead = this->caps()->supportedReadPixelsColorType(
            this->colorInfo().colorType(), proxy->backendFormat(), dstCT);
    if (!skia_rs_ganesh_surface_read_channels_compatible(
                GrColorTypeChannelFlags(this->colorInfo().colorType()),
                GrColorTypeChannelFlags(dstCT),
                GrColorTypeChannelFlags(supportedRead.fColorType))) {
        return {};
    }

    if (!this->caps()->transferFromSurfaceToBufferSupport() ||
        !supportedRead.fOffsetAlignmentForTransferBuffer) {
        return {};
    }

    size_t bytesPerPixel = GrColorTypeBytesPerPixel(supportedRead.fColorType);
    SkASSERT(bytesPerPixel > 0);
    FfiTransferPixelsPlan plan{};
    skia_rs_ganesh_surface_plan_transfer_pixels(rect,
                                                this->height(),
                                                origin_to_u8(this->origin()),
                                                bytesPerPixel,
                                                this->caps()->transferBufferRowBytesAlignment(),
                                                supportedRead.fColorType == dstCT,
                                                &plan);
    if (!plan.valid) {
        return {};
    }

    auto buffer = direct->priv().resourceProvider()->createBuffer(
            plan.buffer_size,
            GrGpuBufferType::kXferGpuToCpu,
            GrAccessPattern::kStream_GrAccessPattern,
            GrResourceProvider::ZeroInit::kNo);
    if (!buffer) {
        return {};
    }

    PixelTransferResult result;
    result.fTransferTask = this->drawingManager()->newTransferFromRenderTask(
            this->asSurfaceProxyRef(),
            plan.src_rect,
            this->colorInfo().colorType(),
            supportedRead.fColorType,
            buffer,
            0);
    result.fTransferBuffer = std::move(buffer);
    auto at = this->colorInfo().alphaType();
    if (plan.needs_converter) {
        int w = rect.width(), h = rect.height();
        GrImageInfo srcInfo(supportedRead.fColorType, at, nullptr, w, h);
        GrImageInfo dstInfo(dstCT, at, nullptr, w, h);
        result.fRowBytes = dstInfo.minRowBytes();
        size_t rowBytes = plan.row_bytes;
        result.fPixelConverter = [dstInfo, srcInfo, rowBytes](void* dst, const void* src) {
            GrConvertPixels(GrPixmap(dstInfo, dst, dstInfo.minRowBytes()),
                            GrCPixmap(srcInfo, src, rowBytes));
        };
    } else {
        result.fRowBytes = plan.row_bytes;
    }
    return result;
}

#ifdef SK_DEBUG
void SurfaceContext::validate() const {
    SkASSERT(fReadView.proxy());
    fReadView.proxy()->validate(fContext);
    if (this->colorInfo().colorType() != GrColorType::kUnknown) {
        SkASSERT(fContext->priv().caps()->areColorTypeAndFormatCompatible(
                this->colorInfo().colorType(), fReadView.proxy()->backendFormat()));
    }
    this->onValidate();
}
#endif

// ============================================================================
// SurfaceFillContext
// ============================================================================

SurfaceFillContext::SurfaceFillContext(GrRecordingContext* rContext,
                                       GrSurfaceProxyView readView,
                                       GrSurfaceProxyView writeView,
                                       const GrColorInfo& colorInfo)
        : SurfaceContext(rContext, std::move(readView), colorInfo)
        , fWriteView(std::move(writeView)) {
    SkASSERT(this->asSurfaceProxy() == fWriteView.proxy());
    SkASSERT(this->origin() == fWriteView.origin());

    fOpsTask = sk_ref_sp(rContext->priv().drawingManager()->getLastOpsTask(this->asSurfaceProxy()));

    SkDEBUGCODE(this->validate();)
}

OpsTask* SurfaceFillContext::getOpsTask() {
    ASSERT_SINGLE_OWNER
    SkDEBUGCODE(this->validate();)

    if (!fOpsTask || fOpsTask->isClosed()) {
        this->replaceOpsTask();
    }
    SkASSERT(!fOpsTask->isClosed());
    return fOpsTask.get();
}

void SurfaceFillContext::discard() {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceFillContext", "discard", fContext);

    this->getOpsTask()->discard();
}

void SurfaceFillContext::resolveMSAA() {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceFillContext", "resolveMSAA", fContext);

    this->drawingManager()->newTextureResolveRenderTask(
            this->asSurfaceProxyRef(), GrSurfaceProxy::ResolveFlags::kMSAA, *this->caps());
}

void SurfaceFillContext::fillRectWithFP(const SkIRect& dstRect,
                                        std::unique_ptr<GrFragmentProcessor> fp) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceFillContext", "fillRectWithFP", fContext);

    GrPaint paint;
    paint.setColorFragmentProcessor(std::move(fp));
    paint.setPorterDuffXPFactory(SkBlendMode::kSrc);
    auto op = FillRectOp::MakeNonAARect(
            fContext, std::move(paint), SkMatrix::I(), SkRect::Make(dstRect));
    this->addDrawOp(std::move(op));
}

void SurfaceFillContext::fillRectWithFP(const SkIRect& dstRect,
                                        const SkMatrix& localMatrix,
                                        std::unique_ptr<GrFragmentProcessor> fp) {
    fp = GrMatrixEffect::Make(localMatrix, std::move(fp));
    this->fillRectWithFP(dstRect, std::move(fp));
}

bool SurfaceFillContext::blitTexture(GrSurfaceProxyView view,
                                     const SkIRect& srcRect,
                                     const SkIPoint& dstPoint) {
    SkASSERT(view.asTextureProxy());

    SkIPoint clippedDstPoint = dstPoint;
    SkIRect clippedSrcRect = srcRect;
    if (!GrClipSrcRectAndDstPoint(
                this->dimensions(), &clippedDstPoint, view.dimensions(), &clippedSrcRect)) {
        return false;
    }

    SkIRect clippedDstRect = SkIRect::MakePtSize(clippedDstPoint, clippedSrcRect.size());

    auto fp = GrTextureEffect::Make(std::move(view), kUnknown_SkAlphaType);
    this->fillRectToRectWithFP(SkRect::Make(clippedSrcRect), clippedDstRect, std::move(fp));
    return true;
}

sk_sp<GrRenderTask> SurfaceFillContext::refRenderTask() { return sk_ref_sp(this->getOpsTask()); }

OpsTask* SurfaceFillContext::replaceOpsTask() {
    sk_sp<OpsTask> newOpsTask =
            this->drawingManager()->newOpsTask(this->writeSurfaceView(), this->arenas());
    this->willReplaceOpsTask(fOpsTask.get(), newOpsTask.get());
    fOpsTask = std::move(newOpsTask);
    return fOpsTask.get();
}

void SurfaceFillContext::clearToGrPaint(std::array<float, 4> color, GrPaint* paint) {
    paint->setColor4f({color[0], color[1], color[2], color[3]});
    GrColorFormatDesc formatDesc = GrGetColorTypeDesc(this->colorInfo().colorType());
    if (skia_rs_ganesh_surface_clear_use_src_over(
                color[3], formatDesc.encoding() == GrColorTypeEncoding::kFloat)) {
        paint->setPorterDuffXPFactory(SkBlendMode::kSrcOver);
    } else {
        paint->setPorterDuffXPFactory(SkBlendMode::kSrc);
    }
}

void SurfaceFillContext::addOp(GrOp::Owner op) {
    GrDrawingManager* drawingMgr = this->drawingManager();
    this->getOpsTask()->addOp(
            drawingMgr, std::move(op), GrTextureResolveManager(drawingMgr), *this->caps());
}

void SurfaceFillContext::addDrawOp(GrOp::Owner owner) {
    GrDrawOp* op = static_cast<GrDrawOp*>(owner.get());
    GrClampType clampType = GrColorTypeClampType(this->colorInfo().colorType());
    auto clip = GrAppliedClip::Disabled();
    const GrCaps& caps = *this->caps();
    GrProcessorSet::Analysis analysis = op->finalize(caps, &clip, clampType);
    SkASSERT(!op->usesStencil());
    SkASSERT(!analysis.requiresDstTexture());
    SkRect bounds = owner->bounds();
    SkASSERT(!op->hasAABloat() && !op->hasZeroArea());
    if (!bounds.intersect(this->asSurfaceProxy()->getBoundsRect())) {
        return;
    }
    op->setClippedBounds(op->bounds());
    SkDEBUGCODE(op->fAddDrawOpCalled = true;)

    GrDstProxyView dstProxyView;
    this->getOpsTask()->addDrawOp(fContext->priv().drawingManager(),
                                  std::move(owner),
                                  op->usesMSAA(),
                                  analysis,
                                  std::move(clip),
                                  dstProxyView,
                                  GrTextureResolveManager(this->drawingManager()),
                                  caps);
}

void SurfaceFillContext::internalClear(const SkIRect* scissor,
                                       std::array<float, 4> color,
                                       bool upgradePartialToFull) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceFillContext", "clear", fContext);

    SkISize backing = this->asSurfaceProxy()->backingStoreDimensions();
    FfiSurfaceClearInput inp{};
    inp.backing_w = backing.width();
    inp.backing_h = backing.height();
    inp.logical_w = this->width();
    inp.logical_h = this->height();
    inp.has_scissor = (scissor != nullptr);
    inp.upgrade_partial_to_full = upgradePartialToFull;
    inp.perform_color_clears_as_draws = this->caps()->performColorClearsAsDraws();
    inp.perform_partial_clears_as_draws = this->caps()->performPartialClearsAsDraws();
    inp.prefer_fullscreen_clears = this->caps()->preferFullscreenClears();
    inp.should_initialize_textures = this->caps()->shouldInitializeTextures();
    inp.scissor = scissor ? *scissor : SkIRect::MakeEmpty();

    FfiSurfaceClearPlan plan{};
    skia_rs_ganesh_surface_plan_clear(&inp, &plan);
    if (plan.strategy_if_reset_ok == 0) {
        return;
    }

    if (plan.is_fullscreen) {
        auto opsTask = this->getOpsTask();
        if (opsTask->resetForFullscreenClear(this->canDiscardPreviousOpsOnFullClear()) &&
            plan.strategy_if_reset_ok == 1) {
            color = this->writeSurfaceView().swizzle().applyTo(color);
            opsTask->setColorLoadOp(GrLoadOp::kClear, color);
            return;
        } else {
            opsTask->setColorLoadOp(GrLoadOp::kDiscard);
        }
    }

    if (plan.strategy_if_not_load_op == 2) {
        GrPaint paint;
        this->clearToGrPaint(color, &paint);
        auto op = FillRectOp::MakeNonAARect(
                fContext, std::move(paint), SkMatrix::I(), SkRect::Make(plan.scissor_rect));
        this->addDrawOp(std::move(op));
    } else {
        GrScissorState scissorState(backing);
        if (plan.scissor_enabled) {
            SkAssertResult(scissorState.set(plan.scissor_rect));
        }
        color = this->writeSurfaceView().swizzle().applyTo(color);
        this->addOp(ClearOp::MakeColor(fContext, scissorState, color));
    }
}

#ifdef SK_DEBUG
void SurfaceFillContext::onValidate() const {
    if (fOpsTask && !fOpsTask->isClosed()) {
        SkASSERT(this->drawingManager()->getLastRenderTask(fWriteView.proxy()) == fOpsTask.get());
    }
}
#endif

// ============================================================================
// SurfaceDrawContext
// ============================================================================

using DoSimplify = GrStyledShape::DoSimplify;

std::unique_ptr<SurfaceDrawContext> SurfaceDrawContext::Make(GrRecordingContext* rContext,
                                                             GrColorType colorType,
                                                             sk_sp<GrSurfaceProxy> proxy,
                                                             sk_sp<SkColorSpace> colorSpace,
                                                             GrSurfaceOrigin origin,
                                                             const SkSurfaceProps& surfaceProps) {
    if (!rContext || !proxy || colorType == GrColorType::kUnknown) {
        return nullptr;
    }

    const GrBackendFormat& format = proxy->backendFormat();
    skgpu::Swizzle readSwizzle = rContext->priv().caps()->getReadSwizzle(format, colorType);
    skgpu::Swizzle writeSwizzle = rContext->priv().caps()->getWriteSwizzle(format, colorType);

    GrSurfaceProxyView readView(proxy, origin, readSwizzle);
    GrSurfaceProxyView writeView(std::move(proxy), origin, writeSwizzle);

    return std::make_unique<SurfaceDrawContext>(rContext,
                                                std::move(readView),
                                                std::move(writeView),
                                                colorType,
                                                std::move(colorSpace),
                                                surfaceProps);
}

std::unique_ptr<SurfaceDrawContext> SurfaceDrawContext::Make(GrRecordingContext* rContext,
                                                             sk_sp<SkColorSpace> colorSpace,
                                                             SkBackingFit fit,
                                                             SkISize dimensions,
                                                             const GrBackendFormat& format,
                                                             int sampleCnt,
                                                             skgpu::Mipmapped mipmapped,
                                                             GrProtected isProtected,
                                                             skgpu::Swizzle readSwizzle,
                                                             skgpu::Swizzle writeSwizzle,
                                                             GrSurfaceOrigin origin,
                                                             skgpu::Budgeted budgeted,
                                                             const SkSurfaceProps& surfaceProps,
                                                             std::string_view label) {
    if (rContext->abandoned()) {
        return nullptr;
    }

    sk_sp<GrTextureProxy> proxy = rContext->priv().proxyProvider()->createProxy(
            format, dimensions, GrRenderable::kYes, sampleCnt, mipmapped, fit, budgeted,
            isProtected, label);
    if (!proxy) {
        return nullptr;
    }

    GrSurfaceProxyView readView(proxy, origin, readSwizzle);
    GrSurfaceProxyView writeView(std::move(proxy), origin, writeSwizzle);

    auto sdc = std::make_unique<SurfaceDrawContext>(rContext,
                                                    std::move(readView),
                                                    std::move(writeView),
                                                    GrColorType::kUnknown,
                                                    std::move(colorSpace),
                                                    surfaceProps);
    sdc->discard();
    return sdc;
}

std::unique_ptr<SurfaceDrawContext> SurfaceDrawContext::Make(GrRecordingContext* rContext,
                                                             GrColorType colorType,
                                                             sk_sp<SkColorSpace> colorSpace,
                                                             SkBackingFit fit,
                                                             SkISize dimensions,
                                                             const SkSurfaceProps& surfaceProps,
                                                             std::string_view label,
                                                             int sampleCnt,
                                                             skgpu::Mipmapped mipmapped,
                                                             GrProtected isProtected,
                                                             GrSurfaceOrigin origin,
                                                             skgpu::Budgeted budgeted) {
    if (!rContext) {
        return nullptr;
    }

    auto format = rContext->priv().caps()->getDefaultBackendFormat(colorType, GrRenderable::kYes);
    if (!format.isValid()) {
        return nullptr;
    }
    sk_sp<GrTextureProxy> proxy = rContext->priv().proxyProvider()->createProxy(
            format, dimensions, GrRenderable::kYes, sampleCnt, mipmapped, fit, budgeted,
            isProtected, label);
    if (!proxy) {
        return nullptr;
    }

    return SurfaceDrawContext::Make(
            rContext, colorType, std::move(proxy), std::move(colorSpace), origin, surfaceProps);
}

std::unique_ptr<SurfaceDrawContext> SurfaceDrawContext::MakeWithFallback(
        GrRecordingContext* rContext,
        GrColorType colorType,
        sk_sp<SkColorSpace> colorSpace,
        SkBackingFit fit,
        SkISize dimensions,
        const SkSurfaceProps& surfaceProps,
        int sampleCnt,
        skgpu::Mipmapped mipmapped,
        GrProtected isProtected,
        GrSurfaceOrigin origin,
        skgpu::Budgeted budgeted) {
    const GrCaps* caps = rContext->priv().caps();
    auto [ct, _] = caps->getFallbackColorTypeAndFormat(colorType, sampleCnt);
    if (ct == GrColorType::kUnknown) {
        return nullptr;
    }
    return SurfaceDrawContext::Make(rContext, ct, colorSpace, fit, dimensions, surfaceProps,
                                    "MakeSurfaceDrawContextWithFallback", sampleCnt, mipmapped,
                                    isProtected, origin, budgeted);
}

std::unique_ptr<SurfaceDrawContext> SurfaceDrawContext::MakeFromBackendTexture(
        GrRecordingContext* rContext,
        GrColorType colorType,
        sk_sp<SkColorSpace> colorSpace,
        const GrBackendTexture& tex,
        int sampleCnt,
        GrSurfaceOrigin origin,
        const SkSurfaceProps& surfaceProps,
        sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    SkASSERT(sampleCnt > 0);
    sk_sp<GrTextureProxy> proxy(rContext->priv().proxyProvider()->wrapRenderableBackendTexture(
            tex, sampleCnt, kBorrow_GrWrapOwnership, GrWrapCacheable::kNo,
            std::move(releaseHelper)));
    if (!proxy) {
        return nullptr;
    }

    return SurfaceDrawContext::Make(
            rContext, colorType, std::move(proxy), std::move(colorSpace), origin, surfaceProps);
}

SurfaceDrawContext::SurfaceDrawContext(GrRecordingContext* rContext,
                                       GrSurfaceProxyView readView,
                                       GrSurfaceProxyView writeView,
                                       GrColorType colorType,
                                       sk_sp<SkColorSpace> colorSpace,
                                       const SkSurfaceProps& surfaceProps)
        : SurfaceFillContext(rContext,
                             std::move(readView),
                             std::move(writeView),
                             {colorType, kPremul_SkAlphaType, std::move(colorSpace)})
        , fSurfaceProps(surfaceProps)
        , fCanUseDynamicMSAA(
                  (fSurfaceProps.flags() & SkSurfaceProps::kDynamicMSAA_Flag) &&
                  rContext->priv().caps()->supportsDynamicMSAA(this->asRenderTargetProxy())) {
    SkDEBUGCODE(this->validate();)
}

SurfaceDrawContext::~SurfaceDrawContext() { ASSERT_SINGLE_OWNER }

void SurfaceDrawContext::willReplaceOpsTask(OpsTask* prevTask, OpsTask* nextTask) {
    if (prevTask && fNeedsStencil) {
        prevTask->setMustPreserveStencil();
        nextTask->setInitialStencilContent(OpsTask::StencilContent::kPreserved);
    }
#if GR_GPU_STATS && defined(GPU_TEST_UTILS)
    if (fCanUseDynamicMSAA) {
        fContext->priv().dmsaaStats().fNumRenderPasses++;
    }
#endif
}

void SurfaceDrawContext::drawGlyphRunList(SkCanvas* canvas,
                                          const GrClip* clip,
                                          const SkMatrix& viewMatrix,
                                          const sktext::GlyphRunList& glyphRunList,
                                          SkStrikeDeviceInfo strikeDeviceInfo,
                                          const SkPaint& paint) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawGlyphRunList", fContext);

    if (this->wrapsVkSecondaryCB()) {
        return;
    }

    sktext::gpu::TextBlobRedrawCoordinator* textBlobCache = fContext->priv().getTextBlobCache();
    auto atlasDelegate = [&](const sktext::gpu::AtlasSubRun* subRun,
                             SkPoint drawOrigin,
                             const SkPaint& runPaint,
                             sk_sp<SkRefCnt> subRunStorage,
                             sktext::gpu::RendererData) {
        auto [drawingClip, op] = AtlasTextOp::Make(
                this, subRun, clip, viewMatrix, drawOrigin, runPaint, std::move(subRunStorage));
        if (op != nullptr) {
            this->addDrawOp(drawingClip, std::move(op));
        }
    };

    textBlobCache->drawGlyphRunList(
            canvas, viewMatrix, glyphRunList, paint, strikeDeviceInfo, atlasDelegate);
}

void SurfaceDrawContext::drawPaint(const GrClip* clip,
                                   GrPaint&& paint,
                                   const SkMatrix& viewMatrix) {
    if (!paint.numTotalFragmentProcessors()) {
        SkRect r = this->asSurfaceProxy()->getBoundsRect();
        this->fillRectToRect(clip, std::move(paint), GrAA::kNo, SkMatrix::I(), r, r);
    } else {
        if (auto localMatrix = viewMatrix.invert()) {
            SkIRect bounds = SkIRect::MakeSize(this->asSurfaceProxy()->dimensions());
            this->fillPixelsWithLocalMatrix(clip, std::move(paint), bounds, *localMatrix);
        }
    }
}

enum class SurfaceDrawContext::QuadOptimization {
    kDiscarded,
    kSubmitted,
    kClipApplied,
    kCropped
};

SurfaceDrawContext::QuadOptimization SurfaceDrawContext::attemptQuadOptimization(
        const GrClip* clip,
        const GrUserStencilSettings* stencilSettings,
        DrawQuad* quad,
        GrPaint* paint) {
    const SkPMColor4f* constColor = nullptr;
    SkPMColor4f paintColor;
    if (!stencilSettings && paint && !paint->hasCoverageFragmentProcessor() &&
        paint->isConstantBlendedColor(&paintColor)) {
        constColor = &paintColor;
    }

    GrQuadAAFlags oldFlags = quad->fEdgeFlags;
    SkRect rtRect = this->asSurfaceProxy()->getBoundsRect();

    SkRect drawBounds = quad->fDevice.bounds();
    if (!quad->fDevice.isFinite() || drawBounds.isEmpty() ||
        GrClip::IsOutsideClip(SkIRect::MakeSize(this->dimensions()), drawBounds, GrAA::kYes)) {
        return QuadOptimization::kDiscarded;
    } else if (GrQuadUtils::WillUseHairline(quad->fDevice, GrAAType::kCoverage, quad->fEdgeFlags)) {
        return QuadOptimization::kCropped;
    }

    GrAA drawUsesAA{quad->fEdgeFlags != GrQuadAAFlags::kNone};
    auto conservativeCrop = [&]() {
        if (skia_rs_ganesh_surface_quad_needs_conservative_crop(drawBounds)) {
            GrQuadUtils::CropToRect(rtRect, drawUsesAA, quad, !constColor);
        }
    };

    bool simpleColor = !stencilSettings && constColor;
    GrClip::PreClipResult result = clip ? clip->preApply(drawBounds, drawUsesAA)
                                        : GrClip::PreClipResult(GrClip::Effect::kUnclipped);
    switch (result.fEffect) {
        case GrClip::Effect::kClippedOut:
            return QuadOptimization::kDiscarded;
        case GrClip::Effect::kUnclipped:
            if (!simpleColor) {
                conservativeCrop();
                return QuadOptimization::kClipApplied;
            } else {
                result = GrClip::PreClipResult(SkRRect::MakeRect(rtRect), drawUsesAA);
            }
            break;
        case GrClip::Effect::kClipped:
            if (!result.fIsRRect || (stencilSettings && result.fAA != drawUsesAA) ||
                (!result.fRRect.isRect() && !simpleColor)) {
                conservativeCrop();
                return QuadOptimization::kCropped;
            }
            break;
        default:
            SkUNREACHABLE;
    }

    SkASSERT(result.fEffect == GrClip::Effect::kClipped && result.fIsRRect);
    SkRect clippedBounds = result.fRRect.getBounds();
    clippedBounds.intersect(rtRect);
    if (!drawBounds.intersect(clippedBounds)) {
        return QuadOptimization::kDiscarded;
    }
    if (skia_rs_ganesh_surface_clipped_quad_is_hairline(drawBounds)) {
        return QuadOptimization::kCropped;
    }

    if (result.fRRect.isRect()) {
        if (GrQuadUtils::CropToRect(clippedBounds, result.fAA, quad, !constColor)) {
            SkIRect scissorRect;
            uint8_t clearDec = skia_rs_ganesh_surface_eval_quad_clear_opt(
                    simpleColor,
                    quad->fDevice.quadType() == GrQuad::Type::kAxisAligned,
                    quad->fDevice.bounds(),
                    rtRect,
                    &scissorRect);
            if (clearDec == 1) {
                this->clear(*constColor);
                return QuadOptimization::kSubmitted;
            } else if (clearDec == 2) {
                this->clear(scissorRect, *constColor);
                return QuadOptimization::kSubmitted;
            }
            return QuadOptimization::kClipApplied;
        }
    } else {
        SkASSERT(simpleColor);
        if (GrQuadUtils::CropToRect(clippedBounds, result.fAA, quad, false) &&
            quad->fDevice.quadType() == GrQuad::Type::kAxisAligned &&
            quad->fDevice.bounds().contains(clippedBounds)) {
            this->drawRRect(nullptr, std::move(*paint), result.fAA, SkMatrix::I(), result.fRRect,
                            GrStyle::SimpleFill());
            return QuadOptimization::kSubmitted;
        }
    }

    quad->fEdgeFlags = oldFlags;
    return QuadOptimization::kCropped;
}

void SurfaceDrawContext::drawFilledQuad(const GrClip* clip,
                                        GrPaint&& paint,
                                        DrawQuad* quad,
                                        const GrUserStencilSettings* ss) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawFilledQuad", fContext);

    QuadOptimization opt = this->attemptQuadOptimization(clip, ss, quad, &paint);
    if (opt >= QuadOptimization::kClipApplied) {
        const GrClip* finalClip = opt == QuadOptimization::kClipApplied ? nullptr : clip;
        GrAA aa{quad->fEdgeFlags != GrQuadAAFlags::kNone};
        GrAAType aaType = u8_to_aa_type(skia_rs_ganesh_surface_choose_filled_quad_aa_type(
                ss != nullptr,
                fCanUseDynamicMSAA,
                aa == GrAA::kYes,
                aa_type_to_u8(this->chooseAAType(aa))));
        this->addDrawOp(finalClip, FillRectOp::Make(fContext, std::move(paint), aaType, quad, ss));
    }
}

void SurfaceDrawContext::drawTexture(const GrClip* clip,
                                     GrSurfaceProxyView view,
                                     SkAlphaType srcAlphaType,
                                     GrSamplerState::Filter filter,
                                     GrSamplerState::MipmapMode mm,
                                     SkBlendMode blendMode,
                                     const SkPMColor4f& color,
                                     const SkRect& srcRect,
                                     const SkRect& dstRect,
                                     GrQuadAAFlags edgeAA,
                                     SkCanvas::SrcRectConstraint constraint,
                                     const SkMatrix& viewMatrix,
                                     sk_sp<GrColorSpaceXform> colorSpaceXform) {
    if ((this->alwaysAntialias() || this->caps()->reducedShaderMode()) &&
        edgeAA != GrQuadAAFlags::kNone) {
        auto [mustFilter, mustMM] = FilterAndMipmapHaveNoEffect(
                GrQuad::MakeFromRect(dstRect, viewMatrix), GrQuad(srcRect));
        if (!mustFilter) {
            filter = GrSamplerState::Filter::kNearest;
        }

        GrPaint paint;
        paint.setColor4f(color);
        std::unique_ptr<GrFragmentProcessor> fp;
        if (constraint == SkCanvas::kStrict_SrcRectConstraint) {
            fp = GrTextureEffect::MakeSubset(view, srcAlphaType, SkMatrix::I(),
                                             GrSamplerState(filter, mm), srcRect, *this->caps());
        } else {
            fp = GrTextureEffect::Make(
                    view, srcAlphaType, SkMatrix::I(),
                    GrSamplerState(GrSamplerState::WrapMode::kClamp, filter, mm), *this->caps());
        }
        if (colorSpaceXform) {
            fp = GrColorSpaceXformEffect::Make(std::move(fp), std::move(colorSpaceXform));
        }
        fp = GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(fp), nullptr);
        paint.setColorFragmentProcessor(std::move(fp));
        if (blendMode != SkBlendMode::kSrcOver) {
            paint.setXPFactory(GrXPFactory::FromBlendMode(blendMode));
        }
        this->fillRectToRect(clip, std::move(paint), GrAA::kYes, viewMatrix, dstRect, srcRect);
        return;
    }

    const SkRect* subset =
            constraint == SkCanvas::kStrict_SrcRectConstraint ? &srcRect : nullptr;
    DrawQuad quad{GrQuad::MakeFromRect(dstRect, viewMatrix), GrQuad(srcRect), edgeAA};

    this->drawTexturedQuad(clip, std::move(view), srcAlphaType, std::move(colorSpaceXform), filter,
                           mm, color, blendMode, &quad, subset);
}

void SurfaceDrawContext::drawTexturedQuad(const GrClip* clip,
                                          GrSurfaceProxyView proxyView,
                                          SkAlphaType srcAlphaType,
                                          sk_sp<GrColorSpaceXform> textureXform,
                                          GrSamplerState::Filter filter,
                                          GrSamplerState::MipmapMode mm,
                                          const SkPMColor4f& color,
                                          SkBlendMode blendMode,
                                          DrawQuad* quad,
                                          const SkRect* subset) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    SkASSERT(proxyView.asTextureProxy());
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawTexturedQuad", fContext);

    QuadOptimization opt = this->attemptQuadOptimization(clip, nullptr, quad, nullptr);

    SkASSERT(opt != QuadOptimization::kSubmitted);
    if (opt != QuadOptimization::kDiscarded) {
        const GrClip* finalClip = opt == QuadOptimization::kClipApplied ? nullptr : clip;
        GrAAType aaType = this->chooseAAType(GrAA{quad->fEdgeFlags != GrQuadAAFlags::kNone});
        auto clampType = GrColorTypeClampType(this->colorInfo().colorType());
        auto saturate = clampType == GrClampType::kManual ? ganesh::TextureOp::Saturate::kYes
                                                          : ganesh::TextureOp::Saturate::kNo;
        this->addDrawOp(finalClip,
                        ganesh::TextureOp::Make(fContext, std::move(proxyView), srcAlphaType,
                                                std::move(textureXform), filter, mm, color,
                                                saturate, blendMode, aaType, quad, subset));
    }
}

void SurfaceDrawContext::drawRect(const GrClip* clip,
                                  GrPaint&& paint,
                                  GrAA aa,
                                  const SkMatrix& viewMatrix,
                                  const SkRect& rect,
                                  const GrStyle* style) {
    if (!style) {
        style = &GrStyle::SimpleFill();
    }
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawRect", fContext);
    SkASSERT(!style->pathEffect());

    const SkStrokeRec& stroke = style->strokeRec();
    if (stroke.getStyle() == SkStrokeRec::kFill_Style) {
        this->fillRectToRect(clip, std::move(paint), aa, viewMatrix, rect, rect);
        return;
    } else if ((stroke.getStyle() == SkStrokeRec::kStroke_Style ||
                stroke.getStyle() == SkStrokeRec::kHairline_Style) &&
               rect.width() && rect.height() && !this->caps()->reducedShaderMode()) {
        GrAAType aaType = u8_to_aa_type(skia_rs_ganesh_surface_choose_stroke_rect_aa_type(
                fCanUseDynamicMSAA,
                stroke.getJoin() == SkPaint::kMiter_Join,
                stroke.getMiter(),
                aa_type_to_u8(this->chooseAAType(aa))));
        GrOp::Owner op = ganesh::StrokeRectOp::Make(
                fContext, std::move(paint), aaType, viewMatrix, rect, stroke);
        if (op) {
            this->addDrawOp(clip, std::move(op));
            return;
        }
    }
    assert_alive(paint);
    this->drawShapeUsingPathRenderer(
            clip, std::move(paint), aa, viewMatrix, GrStyledShape(rect, *style, DoSimplify::kNo));
}

void SurfaceDrawContext::fillRectToRect(const GrClip* clip,
                                        GrPaint&& paint,
                                        GrAA aa,
                                        const SkMatrix& viewMatrix,
                                        const SkRect& rectToDraw,
                                        const SkRect& localRect) {
    DrawQuad quad{GrQuad::MakeFromRect(rectToDraw, viewMatrix),
                  GrQuad(localRect),
                  aa == GrAA::kYes ? GrQuadAAFlags::kAll : GrQuadAAFlags::kNone};

    if ((fContext->priv().caps()->reducedShaderMode() || this->alwaysAntialias()) &&
        this->caps()->drawInstancedSupport() && aa == GrAA::kYes) {
        QuadOptimization opt = this->attemptQuadOptimization(clip, nullptr, &quad, &paint);
        if (opt < QuadOptimization::kClipApplied) {
            return;
        }

        SkRect croppedRect, croppedLocal{};
        const GrClip* optimizedClip = clip;
        if (clip && viewMatrix.isScaleTranslate() && quad.fDevice.asRect(&croppedRect) &&
            (!paint.usesLocalCoords() || quad.fLocal.asRect(&croppedLocal))) {
            auto inverse = viewMatrix.invert();
            if (!inverse) {
                return;
            }
            SkASSERT(inverse->rectStaysRect());
            inverse->mapRect(&croppedRect);
            if (opt == QuadOptimization::kClipApplied) {
                optimizedClip = nullptr;
            }
        } else {
            croppedRect = rectToDraw;
            croppedLocal = localRect;
        }

        if (auto op = FillRRectOp::Make(fContext, this->arenaAlloc(), std::move(paint), viewMatrix,
                                        SkRRect::MakeRect(croppedRect), croppedLocal, GrAA::kYes)) {
            this->addDrawOp(optimizedClip, std::move(op));
            return;
        }
    }

    assert_alive(paint);
    this->drawFilledQuad(clip, std::move(paint), &quad);
}

void SurfaceDrawContext::drawQuadSet(const GrClip* clip,
                                     GrPaint&& paint,
                                     const SkMatrix& viewMatrix,
                                     const GrQuadSetEntry quads[],
                                     int cnt) {
    GrAAType aaType = this->chooseAAType(GrAA::kYes);
    FillRectOp::AddFillRectOps(
            this, clip, fContext, std::move(paint), aaType, viewMatrix, quads, cnt);
}

int SurfaceDrawContext::maxWindowRectangles() const {
    return this->asRenderTargetProxy()->maxWindowRectangles(*this->caps());
}

OpsTask::CanDiscardPreviousOps SurfaceDrawContext::canDiscardPreviousOpsOnFullClear() const {
    bool preserve = false;
#if defined(GPU_TEST_UTILS)
    preserve = fPreserveOpsOnFullClear_TestingOnly;
#endif
    return OpsTask::CanDiscardPreviousOps(
            skia_rs_ganesh_surface_can_discard_ops_on_full_clear(fNeedsStencil, preserve));
}

void SurfaceDrawContext::setNeedsStencil() {
    bool hasInitializedStencil = fNeedsStencil;
    fNeedsStencil = true;
    if (!hasInitializedStencil) {
        this->asRenderTargetProxy()->setNeedsStencil();
        if (this->caps()->performStencilClearsAsDraws()) {
            constexpr static GrUserStencilSettings kZeroAllStencilBits(
                    GrUserStencilSettings::StaticInit<
                            0x0000,
                            GrUserStencilTest::kAlways,
                            0xffff,
                            GrUserStencilOp::kZeroClipAndUserBits,
                            GrUserStencilOp::kZeroClipAndUserBits,
                            0xffff>());
            GrPaint paint;
            paint.setXPFactory(GrDisableColorXPFactory::Get());
            SkRect rtRect = SkRect::Make(this->asSurfaceProxy()->backingStoreDimensions());
            this->addDrawOp(nullptr,
                            FillRectOp::MakeNonAARect(fContext, std::move(paint), SkMatrix::I(),
                                                      rtRect, &kZeroAllStencilBits));
        } else {
            this->getOpsTask()->setInitialStencilContent(
                    OpsTask::StencilContent::kUserBitsCleared);
        }
    }
}

void SurfaceDrawContext::internalStencilClear(const SkIRect* scissor, bool insideStencilMask) {
    this->setNeedsStencil();

    GrScissorState scissorState(this->asSurfaceProxy()->backingStoreDimensions());
    if (scissor && !scissorState.set(*scissor)) {
        return;
    }

    bool clearWithDraw = this->caps()->performStencilClearsAsDraws() ||
                         (scissorState.enabled() && this->caps()->performPartialClearsAsDraws());
    if (clearWithDraw) {
        const GrUserStencilSettings* ss = GrStencilSettings::SetClipBitSettings(insideStencilMask);
        GrPaint paint;
        paint.setXPFactory(GrDisableColorXPFactory::Get());
        this->addDrawOp(nullptr,
                        FillRectOp::MakeNonAARect(fContext, std::move(paint), SkMatrix::I(),
                                                  SkRect::Make(scissorState.rect()), ss));
    } else {
        this->addOp(ClearOp::MakeStencilClip(fContext, scissorState, insideStencilMask));
    }
}

bool SurfaceDrawContext::stencilPath(const GrHardClip* clip,
                                     GrAA doStencilMSAA,
                                     const SkMatrix& viewMatrix,
                                     const SkPath& path) {
    SkIRect clipBounds =
            clip ? clip->getConservativeBounds() : SkIRect::MakeSize(this->dimensions());
    GrStyledShape shape(path, GrStyledShape::DoSimplify::kNo);

    PathRenderer::CanDrawPathArgs canDrawArgs;
    canDrawArgs.fCaps = fContext->priv().caps();
    canDrawArgs.fProxy = this->asRenderTargetProxy();
    canDrawArgs.fClipConservativeBounds = &clipBounds;
    canDrawArgs.fViewMatrix = &viewMatrix;
    canDrawArgs.fShape = &shape;
    canDrawArgs.fPaint = nullptr;
    canDrawArgs.fSurfaceProps = &fSurfaceProps;
    canDrawArgs.fAAType = (doStencilMSAA == GrAA::kYes) ? GrAAType::kMSAA : GrAAType::kNone;
    canDrawArgs.fHasUserStencilSettings = false;
    auto pr = this->drawingManager()->getPathRenderer(
            canDrawArgs, false, PathRendererChain::DrawType::kStencil);
    if (!pr) {
        SkDebugf("WARNING: No path renderer to stencil path.\n");
        return false;
    }

    PathRenderer::StencilPathArgs args;
    args.fContext = fContext;
    args.fSurfaceDrawContext = this;
    args.fClip = clip;
    args.fClipConservativeBounds = &clipBounds;
    args.fViewMatrix = &viewMatrix;
    args.fShape = &shape;
    args.fDoStencilMSAA = doStencilMSAA;
    pr->stencilPath(args);
    return true;
}

void SurfaceDrawContext::drawTextureSet(const GrClip* clip,
                                        GrTextureSetEntry set[],
                                        int cnt,
                                        int proxyRunCnt,
                                        GrSamplerState::Filter filter,
                                        GrSamplerState::MipmapMode mm,
                                        SkBlendMode mode,
                                        SkCanvas::SrcRectConstraint constraint,
                                        const SkMatrix& viewMatrix,
                                        sk_sp<GrColorSpaceXform> texXform,
                                        bool setMayHavePersp) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawTextureSet", fContext);

    GrAAType aaType = this->chooseAAType(GrAA::kYes);
    auto clampType = GrColorTypeClampType(this->colorInfo().colorType());
    auto saturate = clampType == GrClampType::kManual ? ganesh::TextureOp::Saturate::kYes
                                                      : ganesh::TextureOp::Saturate::kNo;
    ganesh::TextureOp::AddTextureSetOps(this, clip, fContext, set, cnt, proxyRunCnt, filter, mm,
                                        saturate, mode, aaType, constraint, viewMatrix,
                                        std::move(texXform), setMayHavePersp);
}

void SurfaceDrawContext::drawVertices(const GrClip* clip,
                                      GrPaint&& paint,
                                      const SkMatrix& viewMatrix,
                                      sk_sp<SkVertices> vertices,
                                      GrPrimitiveType* overridePrimType,
                                      bool skipColorXform) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawVertices", fContext);

    SkASSERT(vertices);
    auto xform = skipColorXform ? nullptr : this->colorInfo().refColorSpaceXformFromSRGB();
    GrAAType aaType = u8_to_aa_type(skia_rs_ganesh_surface_choose_dmsaa_or_default_aa_type(
            fCanUseDynamicMSAA, aa_type_to_u8(this->chooseAAType(GrAA::kNo))));
    GrOp::Owner op = DrawMeshOp::Make(fContext, std::move(paint), std::move(vertices),
                                      overridePrimType, viewMatrix, aaType, std::move(xform));
    this->addDrawOp(clip, std::move(op));
}

void SurfaceDrawContext::drawMesh(const GrClip* clip,
                                  GrPaint&& paint,
                                  const SkMatrix& viewMatrix,
                                  const SkMesh& mesh,
                                  TArray<std::unique_ptr<GrFragmentProcessor>> children) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawMesh", fContext);

    SkASSERT(mesh.isValid());
    auto xform = GrColorSpaceXform::Make(SkMeshSpecificationPriv::ColorSpace(*mesh.spec()),
                                         SkMeshSpecificationPriv::AlphaType(*mesh.spec()),
                                         this->colorInfo().colorSpace(),
                                         this->colorInfo().alphaType());
    GrAAType aaType = u8_to_aa_type(skia_rs_ganesh_surface_choose_dmsaa_or_default_aa_type(
            fCanUseDynamicMSAA, aa_type_to_u8(this->chooseAAType(GrAA::kNo))));
    GrOp::Owner op = DrawMeshOp::Make(fContext, std::move(paint), mesh, std::move(children),
                                      viewMatrix, aaType, std::move(xform));
    this->addDrawOp(clip, std::move(op));
}

void SurfaceDrawContext::drawAtlas(const GrClip* clip,
                                   GrPaint&& paint,
                                   const SkMatrix& viewMatrix,
                                   SkSpan<const SkRSXform> xform,
                                   SkSpan<const SkRect> texRect,
                                   SkSpan<const SkColor> colors) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawAtlas", fContext);

    GrAAType aaType = this->chooseAAType(GrAA::kNo);
    GrOp::Owner op = DrawAtlasOp::Make(fContext, std::move(paint), viewMatrix, aaType,
                                       xform.size(), xform.data(), texRect.data(), colors.data());
    this->addDrawOp(clip, std::move(op));
}

void SurfaceDrawContext::drawRRect(const GrClip* origClip,
                                   GrPaint&& paint,
                                   GrAA aa,
                                   const SkMatrix& viewMatrix,
                                   const SkRRect& rrect,
                                   const GrStyle& style) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawRRect", fContext);
    SkASSERT(!style.pathEffect());

    const SkStrokeRec& stroke = style.strokeRec();
    if (stroke.getStyle() == SkStrokeRec::kFill_Style && rrect.isEmpty()) {
        return;
    }

    const GrClip* clip = origClip;
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    SkRRect devRRect;
    if (clip && stroke.getStyle() == SkStrokeRec::kFill_Style &&
        rrect.transform(viewMatrix, &devRRect)) {
        GrClip::PreClipResult result = clip->preApply(devRRect.getBounds(), aa);
        switch (result.fEffect) {
            case GrClip::Effect::kClippedOut:
                return;
            case GrClip::Effect::kUnclipped:
                clip = nullptr;
                break;
            case GrClip::Effect::kClipped:
                if (result.fIsRRect && result.fRRect == devRRect) {
                    if (result.fAA == aa || (result.fAA == GrAA::kNo && aa == GrAA::kYes)) {
                        clip = nullptr;
                    }
                }
                break;
            default:
                SkUNREACHABLE;
        }
    }
#endif

    GrAAType aaType = this->chooseAAType(aa);
    GrOp::Owner op;
#ifndef SK_ENABLE_OPTIMIZE_SIZE
    float vm9[9];
    matrix_to_f9(viewMatrix, vm9);
    SkVector simpleRadii = rrect.isSimple() ? rrect.getSimpleRadii() : SkVector{0, 0};
    if (skia_rs_ganesh_surface_can_use_circular_rrect_op(
                aa_type_to_u8(aaType),
                fCanUseDynamicMSAA,
                this->caps()->reducedShaderMode(),
                rrect.isSimple(),
                simpleRadii.fX,
                simpleRadii.fY,
                vm9)) {
        assert_alive(paint);
        op = GrOvalOpFactory::MakeCircularRRectOp(
                fContext, std::move(paint), viewMatrix, rrect, stroke, this->caps()->shaderCaps());
    }
#endif
    if (!op && style.isSimpleFill()) {
        assert_alive(paint);
        op = FillRRectOp::Make(fContext, this->arenaAlloc(), std::move(paint), viewMatrix, rrect,
                               rrect.rect(), GrAA(aaType != GrAAType::kNone));
    }
#ifndef SK_ENABLE_OPTIMIZE_SIZE
    if (!op && (aaType == GrAAType::kCoverage || fCanUseDynamicMSAA)) {
        assert_alive(paint);
        op = GrOvalOpFactory::MakeRRectOp(
                fContext, std::move(paint), viewMatrix, rrect, stroke, this->caps()->shaderCaps());
    }
#endif
    if (op) {
        this->addDrawOp(clip, std::move(op));
        return;
    }

    assert_alive(paint);
    this->drawShapeUsingPathRenderer(
            clip, std::move(paint), aa, viewMatrix, GrStyledShape(rrect, style, DoSimplify::kNo));
}

bool SurfaceDrawContext::drawFastShadow(const GrClip* clip,
                                        const SkMatrix& viewMatrix,
                                        const SkPath& path,
                                        const SkDrawShadowRec& rec) {
    ASSERT_SINGLE_OWNER
    if (fContext->abandoned()) {
        return true;
    }
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawFastShadow", fContext);

    bool tiltZPlane = SkToBool(!SkScalarNearlyZero(rec.fZPlaneParams.fX) ||
                               !SkScalarNearlyZero(rec.fZPlaneParams.fY));
    bool skipAnalytic = SkToBool(rec.fFlags & SkShadowFlags::kGeometricOnly_ShadowFlag);
    if (tiltZPlane || skipAnalytic || !viewMatrix.rectStaysRect() || !viewMatrix.isSimilarity()) {
        return false;
    }

    SkRRect rrect;
    SkRect rect;
    bool isRRect = path.isRRect(&rrect) && SkRRectPriv::IsNearlySimpleCircular(rrect) &&
                   rrect.getSimpleRadii().fX > SK_ScalarNearlyZero;
    if (!isRRect && path.isOval(&rect) && SkScalarNearlyEqual(rect.width(), rect.height()) &&
        rect.width() > SK_ScalarNearlyZero) {
        rrect.setOval(rect);
        isRRect = true;
    }
    if (!isRRect && path.isRect(&rect)) {
        rrect.setRect(rect);
        isRRect = true;
    }
    if (!isRRect) {
        return false;
    }
    if (rrect.isEmpty()) {
        return true;
    }

    SkPoint3 devLightPos = rec.fLightPos;
    bool directional = SkToBool(rec.fFlags & kDirectionalLight_ShadowFlag);
    if (!directional) {
        viewMatrix.mapPoints({(SkPoint*)&devLightPos.fX, 1});
    }

    float vm9[9];
    matrix_to_f9(viewMatrix, vm9);
    SkScalar devToSrcScale = skia_rs_ganesh_surface_fast_shadow_dev_to_src_scale(vm9);

    SkScalar occluderHeight = rec.fZPlaneParams.fZ;
    bool transparent = SkToBool(rec.fFlags & SkShadowFlags::kTransparentOccluder_ShadowFlag);

    if (SkColorGetA(rec.fAmbientColor) > 0) {
        SkScalar devSpaceInsetWidth = SkDrawShadowMetrics::AmbientBlurRadius(occluderHeight);
        const SkScalar umbraRecipAlpha = SkDrawShadowMetrics::AmbientRecipAlpha(occluderHeight);
        FfiFastShadowAmbient amb{};
        skia_rs_ganesh_surface_fast_shadow_ambient(rrect.rect(),
                                                   SkRRectPriv::GetSimpleRadii(rrect).fX,
                                                   devToSrcScale,
                                                   devSpaceInsetWidth,
                                                   umbraRecipAlpha,
                                                   transparent,
                                                   &amb);
        SkRRect ambientRRect = rrect.isOval()
                                       ? SkRRect::MakeOval(amb.outset_rect)
                                       : SkRRect::MakeRectXY(
                                                 amb.outset_rect, amb.outset_rad, amb.outset_rad);
        GrColor ambientColor = SkColorToPMColor4f(rec.fAmbientColor, colorInfo()).toBytes_RGBA();
        GrOp::Owner op = ShadowRRectOp::Make(fContext, ambientColor, viewMatrix, ambientRRect,
                                             amb.dev_space_ambient_blur, amb.dev_space_inset_width);
        if (op) {
            this->addDrawOp(clip, std::move(op));
        }
    }

    if (SkColorGetA(rec.fSpotColor) > 0) {
        SkScalar devSpaceSpotBlur;
        SkScalar spotScale;
        SkVector spotOffset;
        if (directional) {
            SkDrawShadowMetrics::GetDirectionalParams(occluderHeight, devLightPos.fX,
                                                      devLightPos.fY, devLightPos.fZ,
                                                      rec.fLightRadius, &devSpaceSpotBlur,
                                                      &spotScale, &spotOffset);
        } else {
            SkDrawShadowMetrics::GetSpotParams(occluderHeight, devLightPos.fX, devLightPos.fY,
                                               devLightPos.fZ, rec.fLightRadius,
                                               &devSpaceSpotBlur, &spotScale, &spotOffset);
        }

        spotOffset.fX += spotScale * viewMatrix[SkMatrix::kMTransX];
        spotOffset.fY += spotScale * viewMatrix[SkMatrix::kMTransY];
        if (auto ctmInverse = viewMatrix.invert()) {
            spotOffset = ctmInverse->mapPoint(spotOffset);
        } else {
            SkDebugf("Matrix is degenerate. Will not render spot shadow correctly!\n");
            SkASSERT(false);
        }

        SkMatrix shadowTransform;
        shadowTransform.setScaleTranslate(spotScale, spotScale, spotOffset.fX, spotOffset.fY);
        SkRRect spotShadowRRect = rrect.transform(shadowTransform).value_or(SkRRect());
        SkScalar spotRadius = spotShadowRRect.getSimpleRadii().fX;

        FfiFastShadowSpot spot{};
        skia_rs_ganesh_surface_fast_shadow_spot(rrect.rect(),
                                                SkRRectPriv::GetSimpleRadii(rrect).fX,
                                                rrect.isRect(),
                                                spotShadowRRect.rect(),
                                                spotRadius,
                                                devSpaceSpotBlur,
                                                devToSrcScale,
                                                transparent,
                                                &spot);
        if (spotShadowRRect.isOval()) {
            spotShadowRRect = SkRRect::MakeOval(spot.outset_rect);
        } else {
            spotShadowRRect = SkRRect::MakeRectXY(spot.outset_rect, spot.outset_rad, spot.outset_rad);
        }

        GrColor spotColor = SkColorToPMColor4f(rec.fSpotColor, colorInfo()).toBytes_RGBA();
        GrOp::Owner op = ShadowRRectOp::Make(fContext, spotColor, viewMatrix, spotShadowRRect,
                                             spot.blur_radius_for_op, spot.inset_width);
        if (op) {
            this->addDrawOp(clip, std::move(op));
        }
    }

    return true;
}

void SurfaceDrawContext::drawRegion(const GrClip* clip,
                                    GrPaint&& paint,
                                    GrAA aa,
                                    const SkMatrix& viewMatrix,
                                    const SkRegion& region,
                                    const GrStyle& style,
                                    const GrUserStencilSettings* ss) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawRegion", fContext);

    if (GrAA::kYes == aa) {
        float vm9[9];
        matrix_to_f9(viewMatrix, vm9);
        if (skia_rs_ganesh_surface_can_drop_region_aa(vm9)) {
            aa = GrAA::kNo;
        }
    }
    bool complexStyle = !style.isSimpleFill();
    if (complexStyle || GrAA::kYes == aa) {
        SkPath path = region.getBoundaryPath();
        path.setIsVolatile(true);
        return this->drawPath(clip, std::move(paint), aa, viewMatrix, path, style);
    }

    GrAAType aaType = (this->numSamples() > 1) ? GrAAType::kMSAA : GrAAType::kNone;
    GrOp::Owner op = RegionOp::Make(fContext, std::move(paint), viewMatrix, region, aaType, ss);
    this->addDrawOp(clip, std::move(op));
}

void SurfaceDrawContext::drawOval(const GrClip* clip,
                                  GrPaint&& paint,
                                  GrAA aa,
                                  const SkMatrix& viewMatrix,
                                  const SkRect& oval,
                                  const GrStyle& style) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawOval", fContext);

    const SkStrokeRec& stroke = style.strokeRec();
    if (oval.isEmpty() && !style.pathEffect()) {
        if (stroke.getStyle() == SkStrokeRec::kFill_Style) {
            return;
        }
        this->drawRect(clip, std::move(paint), aa, viewMatrix, oval, &style);
        return;
    }

    GrAAType aaType = this->chooseAAType(aa);
    GrOp::Owner op;
#ifndef SK_ENABLE_OPTIMIZE_SIZE
    float vm9[9];
    matrix_to_f9(viewMatrix, vm9);
    if (skia_rs_ganesh_surface_can_use_circle_op(
                aa_type_to_u8(aaType),
                fCanUseDynamicMSAA,
                this->caps()->reducedShaderMode(),
                oval,
                vm9)) {
        assert_alive(paint);
        op = GrOvalOpFactory::MakeCircleOp(
                fContext, std::move(paint), viewMatrix, oval, style, this->caps()->shaderCaps());
    }
#endif
    if (!op && style.isSimpleFill()) {
        assert_alive(paint);
        op = FillRRectOp::Make(fContext, this->arenaAlloc(), std::move(paint), viewMatrix,
                               SkRRect::MakeOval(oval), oval, GrAA(aaType != GrAAType::kNone));
    }
#ifndef SK_ENABLE_OPTIMIZE_SIZE
    if (!op && (aaType == GrAAType::kCoverage || fCanUseDynamicMSAA)) {
        assert_alive(paint);
        op = GrOvalOpFactory::MakeOvalOp(
                fContext, std::move(paint), viewMatrix, oval, style, this->caps()->shaderCaps());
    }
#endif
    if (op) {
        this->addDrawOp(clip, std::move(op));
        return;
    }

    assert_alive(paint);
    this->drawShapeUsingPathRenderer(
            clip, std::move(paint), aa, viewMatrix,
            GrStyledShape(SkRRect::MakeOval(oval), SkPathDirection::kCW, 2, false, style,
                          DoSimplify::kNo));
}

void SurfaceDrawContext::drawArc(const GrClip* clip,
                                 GrPaint&& paint,
                                 GrAA aa,
                                 const SkMatrix& viewMatrix,
                                 const SkArc& arc,
                                 const GrStyle& style) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawArc", fContext);

#ifndef SK_ENABLE_OPTIMIZE_SIZE
    GrAAType aaType = this->chooseAAType(aa);
    if (aaType == GrAAType::kCoverage) {
        const GrShaderCaps* shaderCaps = this->caps()->shaderCaps();
        GrOp::Owner op = GrOvalOpFactory::MakeArcOp(fContext,
                                                    std::move(paint),
                                                    viewMatrix,
                                                    arc.fOval,
                                                    arc.fStartAngle,
                                                    arc.fSweepAngle,
                                                    arc.isWedge(),
                                                    style,
                                                    shaderCaps);
        if (op) {
            this->addDrawOp(clip, std::move(op));
            return;
        }
        assert_alive(paint);
    }
#endif
    this->drawShapeUsingPathRenderer(clip, std::move(paint), aa, viewMatrix,
                                     GrStyledShape::MakeArc(arc, style, DoSimplify::kNo));
}

void SurfaceDrawContext::drawImageLattice(const GrClip* clip,
                                          GrPaint&& paint,
                                          const SkMatrix& viewMatrix,
                                          GrSurfaceProxyView view,
                                          SkAlphaType alphaType,
                                          sk_sp<GrColorSpaceXform> csxf,
                                          GrSamplerState::Filter filter,
                                          std::unique_ptr<SkLatticeIter> iter,
                                          const SkRect& dst) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawImageLattice", fContext);

    GrOp::Owner op = LatticeOp::MakeNonAA(fContext, std::move(paint), viewMatrix, std::move(view),
                                          alphaType, std::move(csxf), filter, std::move(iter), dst);
    this->addDrawOp(clip, std::move(op));
}

void SurfaceDrawContext::drawDrawable(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable,
                                      const SkRect& bounds) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawDrawable", fContext);
    GrOp::Owner op(DrawableOp::Make(fContext, std::move(drawable), bounds));
    SkASSERT(op);
    this->addOp(std::move(op));
}

void SurfaceDrawContext::setLastClip(uint32_t clipStackGenID,
                                     const SkIRect& devClipBounds,
                                     int numClipAnalyticElements) {
    auto opsTask = this->getOpsTask();
    opsTask->fLastClipStackGenID = clipStackGenID;
    opsTask->fLastDevClipBounds = devClipBounds;
    opsTask->fLastClipNumAnalyticElements = numClipAnalyticElements;
}

bool SurfaceDrawContext::mustRenderClip(uint32_t clipStackGenID,
                                        const SkIRect& devClipBounds,
                                        int numClipAnalyticElements) {
    auto opsTask = this->getOpsTask();
    return skia_rs_ganesh_surface_must_render_clip(opsTask->fLastClipStackGenID,
                                                   opsTask->fLastDevClipBounds,
                                                   opsTask->fLastClipNumAnalyticElements,
                                                   clipStackGenID,
                                                   devClipBounds,
                                                   numClipAnalyticElements);
}

bool SurfaceDrawContext::waitOnSemaphores(int numSemaphores,
                                          const GrBackendSemaphore waitSemaphores[],
                                          bool deleteSemaphoresAfterWait) {
    ASSERT_SINGLE_OWNER
    RETURN_FALSE_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "waitOnSemaphores", fContext);

    if (numSemaphores && !this->caps()->backendSemaphoreSupport()) {
        return false;
    }

    auto direct = fContext->asDirectContext();
    if (!direct) {
        return false;
    }

    auto resourceProvider = direct->priv().resourceProvider();
    GrWrapOwnership ownership =
            deleteSemaphoresAfterWait ? kAdopt_GrWrapOwnership : kBorrow_GrWrapOwnership;

    std::unique_ptr<std::unique_ptr<GrSemaphore>[]> grSemaphores(
            new std::unique_ptr<GrSemaphore>[numSemaphores]);
    for (int i = 0; i < numSemaphores; ++i) {
        grSemaphores[i] = resourceProvider->wrapBackendSemaphore(
                waitSemaphores[i], GrSemaphoreWrapType::kWillWait, ownership);
    }
    this->drawingManager()->newWaitRenderTask(
            this->asSurfaceProxyRef(), std::move(grSemaphores), numSemaphores);
    return true;
}

void SurfaceDrawContext::drawPath(const GrClip* clip,
                                  GrPaint&& paint,
                                  GrAA aa,
                                  const SkMatrix& viewMatrix,
                                  const SkPath& path,
                                  const GrStyle& style) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawPath", fContext);

    GrStyledShape shape(path, style, DoSimplify::kNo);
    this->drawShape(clip, std::move(paint), aa, viewMatrix, std::move(shape));
}

void SurfaceDrawContext::drawShape(const GrClip* clip,
                                   GrPaint&& paint,
                                   GrAA aa,
                                   const SkMatrix& viewMatrix,
                                   GrStyledShape&& shape) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawShape", fContext);

    if (shape.isEmpty()) {
        if (shape.inverseFilled()) {
            this->drawPaint(clip, std::move(paint), viewMatrix);
        }
        return;
    }

    this->drawShapeUsingPathRenderer(clip, std::move(paint), aa, viewMatrix, std::move(shape), true);
}

static SkIRect get_clip_bounds(const SurfaceDrawContext* sdc, const GrClip* clip) {
    return clip ? clip->getConservativeBounds() : SkIRect::MakeWH(sdc->width(), sdc->height());
}

bool SurfaceDrawContext::drawAndStencilPath(const GrHardClip* clip,
                                            const GrUserStencilSettings* ss,
                                            SkRegion::Op op,
                                            bool invert,
                                            GrAA aa,
                                            const SkMatrix& viewMatrix,
                                            const SkPath& path) {
    ASSERT_SINGLE_OWNER
    RETURN_FALSE_IF_ABANDONED
    SkDEBUGCODE(this->validate();)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "drawAndStencilPath", fContext);

    if (path.isEmpty() && path.isInverseFillType()) {
        GrPaint paint;
        paint.setCoverageSetOpXPFactory(op, invert);
        this->stencilRect(
                clip, ss, std::move(paint), GrAA::kNo, SkMatrix::I(), SkRect::Make(this->dimensions()));
        return true;
    }

    GrAAType aaType = this->chooseAAType(aa);
    bool hasUserStencilSettings = !ss->isUnused();
    SkIRect clipConservativeBounds = get_clip_bounds(this, clip);

    GrPaint paint;
    paint.setCoverageSetOpXPFactory(op, invert);

    GrStyledShape shape(path, GrStyle::SimpleFill());
    PathRenderer::CanDrawPathArgs canDrawArgs;
    canDrawArgs.fCaps = this->caps();
    canDrawArgs.fProxy = this->asRenderTargetProxy();
    canDrawArgs.fViewMatrix = &viewMatrix;
    canDrawArgs.fShape = &shape;
    canDrawArgs.fPaint = &paint;
    canDrawArgs.fSurfaceProps = &fSurfaceProps;
    canDrawArgs.fClipConservativeBounds = &clipConservativeBounds;
    canDrawArgs.fAAType = aaType;
    canDrawArgs.fHasUserStencilSettings = hasUserStencilSettings;

    using DrawType = PathRendererChain::DrawType;
    auto pr = this->drawingManager()->getPathRenderer(canDrawArgs, false, DrawType::kStencilAndColor);
    if (!pr) {
        return false;
    }

    PathRenderer::DrawPathArgs args{this->drawingManager()->getContext(),
                                    std::move(paint),
                                    ss,
                                    this,
                                    clip,
                                    &clipConservativeBounds,
                                    &viewMatrix,
                                    &shape,
                                    aaType,
                                    this->colorInfo().isLinearlyBlended()};
    pr->drawPath(args);
    return true;
}

skgpu::Budgeted SurfaceDrawContext::isBudgeted() const {
    ASSERT_SINGLE_OWNER
    if (fContext->abandoned()) {
        return skgpu::Budgeted::kNo;
    }
    SkDEBUGCODE(this->validate();)
    return this->asSurfaceProxy()->isBudgeted();
}

void SurfaceDrawContext::drawStrokedLine(const GrClip* clip,
                                         GrPaint&& paint,
                                         GrAA aa,
                                         const SkMatrix& viewMatrix,
                                         const SkPoint points[2],
                                         const SkStrokeRec& stroke) {
    ASSERT_SINGLE_OWNER
    SkASSERT(stroke.getStyle() == SkStrokeRec::kStroke_Style);
    SkASSERT(stroke.getWidth() > 0);
    SkASSERT(SkPaint::kRound_Cap != stroke.getCap());

    FfiStrokedLineGeom geom{};
    skia_rs_ganesh_surface_compute_stroked_line_geom(points[0],
                                                     points[1],
                                                     stroke.getWidth(),
                                                     stroke.getCap() == SkPaint::kSquare_Cap,
                                                     this->caps()->drawInstancedSupport(),
                                                     this->alwaysAntialias(),
                                                     fContext->priv().caps()->reducedShaderMode(),
                                                     aa == GrAA::kYes,
                                                     &geom);
    if (!geom.valid) {
        return;
    }

    if (geom.use_fill_rrect) {
        SkMatrix localMatrix;
        localMatrix.set9(geom.local_matrix);
        if (auto op = FillRRectOp::Make(fContext,
                                        this->arenaAlloc(),
                                        std::move(paint),
                                        SkMatrix::Concat(viewMatrix, localMatrix),
                                        SkRRect::MakeRect({0, -1, 1, 1}),
                                        localMatrix,
                                        GrAA::kYes)) {
            this->addDrawOp(clip, std::move(op));
            return;
        }
    }

    GrQuadAAFlags edgeAA = (aa == GrAA::kYes) ? GrQuadAAFlags::kAll : GrQuadAAFlags::kNone;
    assert_alive(paint);
    this->fillQuadWithEdgeAA(clip, std::move(paint), edgeAA, viewMatrix, geom.corners, nullptr);
}

bool SurfaceDrawContext::drawSimpleShape(const GrClip* clip,
                                         GrPaint* paint,
                                         GrAA aa,
                                         const SkMatrix& viewMatrix,
                                         const GrStyledShape& shape) {
    if (!shape.style().hasPathEffect()) {
        GrAAType aaType = this->chooseAAType(aa);
        SkPoint linePts[2];
        SkRRect rrect;
        bool inverted;
        if (shape.asLine(linePts, &inverted) && !inverted &&
            shape.style().strokeRec().getStyle() == SkStrokeRec::kStroke_Style &&
            shape.style().strokeRec().getCap() != SkPaint::kRound_Cap) {
            SkScalar coverage;
            if (aaType == GrAAType::kCoverage ||
                !skcpu::DrawTreatAAStrokeAsHairline(
                        shape.style().strokeRec().getWidth(), viewMatrix, &coverage)) {
                this->drawStrokedLine(
                        clip, std::move(*paint), aa, viewMatrix, linePts, shape.style().strokeRec());
                return true;
            }
        } else if (shape.asRRect(&rrect, &inverted) && !inverted) {
            if (rrect.isRect()) {
                this->drawRect(clip, std::move(*paint), aa, viewMatrix, rrect.rect(), &shape.style());
                return true;
            } else if (rrect.isOval()) {
                this->drawOval(clip, std::move(*paint), aa, viewMatrix, rrect.rect(), shape.style());
                return true;
            }
            this->drawRRect(clip, std::move(*paint), aa, viewMatrix, rrect, shape.style());
            return true;
        } else if (GrAAType::kCoverage == aaType && shape.style().isSimpleFill() &&
                   viewMatrix.rectStaysRect() && !this->caps()->reducedShaderMode()) {
            SkRect rects[2];
            if (shape.asNestedRects(rects)) {
                GrOp::Owner op =
                        ganesh::StrokeRectOp::MakeNested(fContext, std::move(*paint), viewMatrix, rects);
                if (op) {
                    this->addDrawOp(clip, std::move(op));
                    return true;
                }
            }
        }
    }
    return false;
}

void SurfaceDrawContext::drawShapeUsingPathRenderer(const GrClip* clip,
                                                    GrPaint&& paint,
                                                    GrAA aa,
                                                    const SkMatrix& viewMatrix,
                                                    GrStyledShape&& shape,
                                                    bool attemptDrawSimple) {
    ASSERT_SINGLE_OWNER
    RETURN_IF_ABANDONED
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "internalDrawPath", fContext);

    if (!viewMatrix.isFinite() || !shape.bounds().isFinite()) {
        return;
    }

    SkIRect clipConservativeBounds = get_clip_bounds(this, clip);
    GrAAType aaType = u8_to_aa_type(skia_rs_ganesh_surface_choose_dmsaa_or_default_aa_type(
            fCanUseDynamicMSAA, aa_type_to_u8(this->chooseAAType(aa))));

    PathRenderer::CanDrawPathArgs canDrawArgs;
    canDrawArgs.fCaps = this->caps();
    canDrawArgs.fProxy = this->asRenderTargetProxy();
    canDrawArgs.fViewMatrix = &viewMatrix;
    canDrawArgs.fShape = &shape;
    canDrawArgs.fPaint = &paint;
    canDrawArgs.fSurfaceProps = &fSurfaceProps;
    canDrawArgs.fClipConservativeBounds = &clipConservativeBounds;
    canDrawArgs.fHasUserStencilSettings = false;
    canDrawArgs.fAAType = aaType;

    constexpr static bool kDisallowSWPathRenderer = false;
    using DrawType = PathRendererChain::DrawType;

    PathRenderer* pr = nullptr;

    if (!shape.style().strokeRec().isFillStyle() && !shape.isEmpty()) {
        PathRenderer* tess = this->drawingManager()->getTessellationPathRenderer();
        if (tess && tess->canDrawPath(canDrawArgs) == PathRenderer::CanDrawPath::kYes) {
            pr = tess;
        }
    }

    if (!pr) {
        shape.simplify();
        if (shape.isEmpty() && !shape.inverseFilled()) {
            return;
        }
        if (attemptDrawSimple || shape.simplified()) {
            if (this->drawSimpleShape(clip, &paint, aa, viewMatrix, shape)) {
                return;
            }
        }
        pr = this->drawingManager()->getPathRenderer(
                canDrawArgs, kDisallowSWPathRenderer, DrawType::kColor);
    }

    SkScalar styleScale = GrStyle::MatrixToScaleFactor(viewMatrix);
    if (styleScale == 0.0f) {
        return;
    }

    if (!pr && shape.style().pathEffect()) {
        shape = shape.applyStyle(GrStyle::Apply::kPathEffectOnly, styleScale);
        if (shape.isEmpty()) {
            return;
        }
        pr = this->drawingManager()->getPathRenderer(
                canDrawArgs, kDisallowSWPathRenderer, DrawType::kColor);
    }
    if (!pr && shape.style().applies()) {
        shape = shape.applyStyle(GrStyle::Apply::kPathEffectAndStrokeRec, styleScale);
        if (shape.isEmpty()) {
            return;
        }
        pr = this->drawingManager()->getPathRenderer(
                canDrawArgs, kDisallowSWPathRenderer, DrawType::kColor);
    }

    if (!pr) {
        if (GrAATypeIsHW(aaType)) {
            aaType = GrAAType::kCoverage;
            canDrawArgs.fAAType = aaType;
        }
        pr = this->drawingManager()->getSoftwarePathRenderer();
        SkASSERT(pr->canDrawPath(canDrawArgs) != PathRenderer::CanDrawPath::kNo);
#if GR_PATH_RENDERER_SPEW
        SkDebugf("falling back to: %s\n", pr->name());
#endif
    }

    PathRenderer::DrawPathArgs args{this->drawingManager()->getContext(),
                                    std::move(paint),
                                    &GrUserStencilSettings::kUnused,
                                    this,
                                    clip,
                                    &clipConservativeBounds,
                                    &viewMatrix,
                                    canDrawArgs.fShape,
                                    aaType,
                                    this->colorInfo().isLinearlyBlended()};
    pr->drawPath(args);
}

void SurfaceDrawContext::addDrawOp(const GrClip* clip,
                                   GrOp::Owner op,
                                   const std::function<WillAddOpFn>& willAddFn) {
    ASSERT_SINGLE_OWNER
    if (fContext->abandoned()) {
        return;
    }
    GrDrawOp* drawOp = (GrDrawOp*)op.get();
    SkDEBUGCODE(this->validate();)
    SkDEBUGCODE(drawOp->fAddDrawOpCalled = true;)
    GR_CREATE_TRACE_MARKER_CONTEXT("SurfaceDrawContext", "addDrawOp", fContext);

    SkRect bounds = skia_rs_ganesh_surface_compute_op_bounds(
            op->bounds(), op->hasZeroArea(), op->hasAABloat());
    GrAppliedClip appliedClip(this->dimensions(), this->asSurfaceProxy()->backingStoreDimensions());
    const bool opUsesMSAA = drawOp->usesMSAA();
    bool skipDraw = false;
    if (clip) {
        GrAAType aaType =
                opUsesMSAA ? GrAAType::kMSAA
                           : (op->hasAABloat() ? GrAAType::kCoverage : GrAAType::kNone);
        skipDraw = clip->apply(fContext, this, drawOp, aaType, &appliedClip, &bounds) ==
                   GrClip::Effect::kClippedOut;
    } else {
        skipDraw = !bounds.intersect(this->asSurfaceProxy()->getBoundsRect());
    }
    if (skipDraw) {
        return;
    }

    GrClampType clampType = GrColorTypeClampType(this->colorInfo().colorType());
    GrProcessorSet::Analysis analysis = drawOp->finalize(*this->caps(), &appliedClip, clampType);

    const bool opUsesStencil = drawOp->usesStencil();
    bool drawNeedsMSAA = false;
    bool opTriggersDMSAAAttachment = skia_rs_ganesh_surface_op_triggers_dmsaa_attachment(
            fCanUseDynamicMSAA,
            this->caps()->msaaResolvesAutomatically(),
            SkToBool(this->asTextureProxy()),
            opUsesMSAA,
            opUsesStencil,
            this->getOpsTask()->usesMSAASurface(),
            &drawNeedsMSAA);

    op->setClippedBounds(bounds);

    if (opTriggersDMSAAAttachment) {
        if (this->getOpsTask()->renderPassXferBarriers() & GrXferBarrierFlags::kTexture) {
            SkASSERT(!this->getOpsTask()->isColorNoOp());
            this->replaceOpsTask()->setCannotMergeBackward();
        }
    }

    GrDstProxyView dstProxyView;
    if (analysis.requiresDstTexture()) {
        if (!this->setupDstProxyView(drawOp->bounds(), drawNeedsMSAA, &dstProxyView)) {
            return;
        }
#ifdef SK_DEBUG
        if (fCanUseDynamicMSAA && drawNeedsMSAA && !this->caps()->msaaResolvesAutomatically()) {
            SkASSERT(this->getOpsTask()->isEmpty());
        }
#endif
    }

    auto opsTask = this->getOpsTask();
    if (willAddFn) {
        willAddFn(op.get(), opsTask->uniqueID());
    }

    if (opUsesStencil) {
        this->setNeedsStencil();
    }

#if GR_GPU_STATS && defined(GPU_TEST_UTILS)
    if (fCanUseDynamicMSAA && drawNeedsMSAA) {
        if (!opsTask->usesMSAASurface()) {
            fContext->priv().dmsaaStats().fNumMultisampleRenderPasses++;
        }
        fContext->priv().dmsaaStats().fTriggerCounts[op->name()]++;
    }
#endif

    opsTask->addDrawOp(this->drawingManager(), std::move(op), drawNeedsMSAA, analysis,
                       std::move(appliedClip), dstProxyView,
                       GrTextureResolveManager(this->drawingManager()), *this->caps());

#ifdef SK_DEBUG
    if (fCanUseDynamicMSAA && drawNeedsMSAA) {
        SkASSERT(opsTask->usesMSAASurface());
    }
#endif
}

bool SurfaceDrawContext::setupDstProxyView(const SkRect& opBounds,
                                           bool opRequiresMSAA,
                                           GrDstProxyView* dstProxyView) {
    bool wrapsVkSecCB = this->asRenderTargetProxy()->wrapsVkSecondaryCB();
    if (wrapsVkSecCB) {
        return false;
    }

    bool opsTaskUsesMSAA = this->getOpsTask()->usesMSAASurface();
    auto dstSampleFlags = this->caps()->getDstSampleFlagsForProxy(
            this->asRenderTargetProxy(), opsTaskUsesMSAA || opRequiresMSAA);

    GrDstSampleFlags newFlags = GrDstSampleFlags::kNone;
    bool hasBarrierCur = SkToBool(dstSampleFlags & GrDstSampleFlags::kRequiresTextureBarrier);
    bool hasBarrierWithoutMSAA = false;
    if (!hasBarrierCur && fCanUseDynamicMSAA && opsTaskUsesMSAA && !opRequiresMSAA) {
        newFlags = this->caps()->getDstSampleFlagsForProxy(this->asRenderTargetProxy(), false);
        hasBarrierWithoutMSAA = SkToBool(newFlags & GrDstSampleFlags::kRequiresTextureBarrier);
    }

    uint8_t strat = skia_rs_ganesh_surface_decide_dst_proxy_strategy(
            wrapsVkSecCB,
            hasBarrierCur,
            fCanUseDynamicMSAA,
            opsTaskUsesMSAA,
            opRequiresMSAA,
            hasBarrierWithoutMSAA,
            SkToBool(this->asTextureProxy()),
            this->caps()->msaaResolvesAutomatically(),
            this->caps()->dmsaaResolveCanBeUsedAsTextureInSameRenderPass());

    if (strat == 0) {
        return false;
    }
    if (strat == 2) {
        SkASSERT(!this->getOpsTask()->isColorNoOp());
        this->replaceOpsTask()->setCannotMergeBackward();
        dstSampleFlags = newFlags;
        strat = 1;
    }
    if (strat == 1) {
        dstProxyView->setProxyView(this->readSurfaceView());
        dstProxyView->setOffset(0, 0);
        dstProxyView->setDstSampleFlags(dstSampleFlags);
        return true;
    }
    SkASSERT(dstSampleFlags == GrDstSampleFlags::kNone);
    if (strat == 3) {
        this->replaceOpsTaskIfModifiesColor()->setCannotMergeBackward();
        dstProxyView->setProxyView(this->readSurfaceView());
        dstProxyView->setOffset(0, 0);
        dstProxyView->setDstSampleFlags(dstSampleFlags);
        return true;
    }

    GrColorType colorType = this->colorInfo().colorType();
    GrCaps::DstCopyRestrictions restrictions =
            this->caps()->getDstCopyRestrictions(this->asRenderTargetProxy(), colorType);
    SkISize backing = this->asSurfaceProxy()->backingStoreDimensions();
    FfiDstProxyCopyPlan copyPlan{};
    skia_rs_ganesh_surface_plan_dst_proxy_copy(
            backing.width(),
            backing.height(),
            opBounds,
            restrictions.fMustCopyWholeSrc,
            restrictions.fRectsMustMatch == GrSurfaceProxy::RectsMustMatch::kYes,
            &copyPlan);
    if (copyPlan.set_valid_bounds) {
        dstProxyView->setValidBounds(copyPlan.copy_rect);
    }
    SkBackingFit fit = copyPlan.exact_fit ? SkBackingFit::kExact : SkBackingFit::kApprox;
    auto copy = GrSurfaceProxy::Copy(fContext,
                                     this->asSurfaceProxyRef(),
                                     this->origin(),
                                     skgpu::Mipmapped::kNo,
                                     copyPlan.copy_rect,
                                     fit,
                                     skgpu::Budgeted::kYes,
                                     {},
                                     restrictions.fRectsMustMatch);
    SkASSERT(copy);
    dstProxyView->setProxyView({std::move(copy), this->origin(), this->readSwizzle()});
    dstProxyView->setOffset({copyPlan.dst_offset_x, copyPlan.dst_offset_y});
    dstProxyView->setDstSampleFlags(dstSampleFlags);
    return true;
}

OpsTask* SurfaceDrawContext::replaceOpsTaskIfModifiesColor() {
    if (!this->getOpsTask()->isColorNoOp()) {
        this->replaceOpsTask();
    }
    return this->getOpsTask();
}

}  // namespace skgpu::ganesh
