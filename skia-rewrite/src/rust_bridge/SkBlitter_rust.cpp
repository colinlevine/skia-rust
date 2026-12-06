/*
 * Safe Rust bridge for:
 *   src/core/SkBlitter.cpp
 *   src/core/SkBlitter_A8.cpp
 *   src/core/SkBlitter_ARGB32.cpp
 *   src/core/SkBlitter_Sprite.cpp
 *   src/core/SkSpriteBlitter_ARGB32.cpp
 * (Layer 3.3 skia-rs-raster).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAlphaRuns.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkBlitMask.h"
#include "src/core/SkBlitRow.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkCoreBlitters.h"
#include "src/core/SkDrawTypes.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkMemset.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRegionPriv.h"
#include "src/core/SkSpriteBlitter.h"
#include "src/core/SkTLazy.h"
#include "src/rust_bridge/gen/skia_rs_raster.h"
#include "src/shaders/SkShaderBase.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

using namespace skia_private;

#ifdef SK_PMCOLOR_IS_BGRA
static constexpr bool kPMColorIsBGRA = true;
#else
static constexpr bool kPMColorIsBGRA = false;
#endif

static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));

namespace {
#ifndef SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
#define SKIA_RS_U_IRect_anonymous_to_rs_const_SkIRect_fe1d8f
inline IRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
#define SKIA_RS_U_Rect_anonymous_to_rs_const_SkRect_766e68
inline Rect to_rs(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_IRect_66fede
inline SkIRect from_rs(const IRect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
struct BwBlitHContext { SkBlitter* blitter; int y; };
void bw_emit_run(void* ctx, int32_t x, int32_t width) {
    auto* c = static_cast<BwBlitHContext*>(ctx);
    c->blitter->blitH(x, c->y, width);
}
void dispatch_anti_rect(SkBlitter* blitter, const AntiRectDispatch& d) {
    switch (d.kind) {
        case 1: blitter->blitRect(d.x, d.y, d.width, d.height); break;
        case 2: blitter->blitV(d.x, d.y, d.height, d.left_alpha); break;
        case 3: blitter->blitAntiRect(d.x, d.y, d.width, d.height, d.left_alpha, d.right_alpha); break;
        default: break;
    }
}
}  // namespace

// ============================================================================
// SkBlitter.cpp
// ============================================================================

bool gSkForceRasterPipelineBlitter{false};
SkBlitter::~SkBlitter() {}

void SkBlitter::blitFatAntiRect(const SkRect& rect) {
    FatAntiRectResult res = skia_rs_blitter_compute_fat_anti_rect(to_rs(rect));
    if (!res.valid) { return; }
    const FatAntiRectParams& p = res.params;
    const SkIRect bounds = from_rs(p.bounds);
    SkASSERT(bounds.width() >= 3);

    int runSize = bounds.width() + 1;
    void* storage = this->allocBlitMemory(runSize * (sizeof(int16_t) + sizeof(SkAlpha)));
    auto* runs = reinterpret_cast<int16_t*>(storage);
    auto* alphas = reinterpret_cast<SkAlpha*>(runs + runSize);
    runs[0] = 1; runs[1] = bounds.width() - 2; runs[bounds.width() - 1] = 1; runs[bounds.width()] = 0;

    alphas[0] = p.top_l; alphas[1] = p.top_m; alphas[bounds.width() - 1] = p.top_r;
    this->blitAntiH(bounds.fLeft, bounds.fTop, alphas, runs);
    if (bounds.height() > 2) {
        this->blitAntiRect(bounds.fLeft, bounds.fTop + 1, bounds.width() - 2, bounds.height() - 2,
                           p.mid_l, p.mid_r);
    }
    if (bounds.height() > 1) {
        alphas[0] = p.bot_l; alphas[1] = p.bot_m; alphas[bounds.width() - 1] = p.bot_r;
        this->blitAntiH(bounds.fLeft, bounds.fBottom - 1, alphas, runs);
    }
}

void SkBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    if (alpha == 255) { this->blitRect(x, y, 1, height); return; }
    int16_t runs[2] = {1, 0};
    while (--height >= 0) { this->blitAntiH(x, y++, &alpha, runs); }
}

void SkBlitter::blitRect(int x, int y, int width, int height) {
    SkASSERT(width > 0);
    while (--height >= 0) { this->blitH(x, y++, width); }
}

void SkBlitter::blitAntiRect(int x, int y, int width, int height, SkAlpha leftAlpha, SkAlpha rightAlpha) {
    if (leftAlpha > 0) { this->blitV(x, y, height, leftAlpha); }
    x++;
    if (width > 0) { this->blitRect(x, y, width, height); x += width; }
    if (rightAlpha > 0) { this->blitV(x, y, height, rightAlpha); }
}

void SkBlitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip));
    if (mask.fFormat == SkMask::kLCD16_Format) { return; }
    if (mask.fFormat == SkMask::kBW_Format) {
        int cy = clip.fTop, height = clip.height();
        const uint8_t* bits = mask.getAddr1(clip.fLeft, cy);
        BwMaskRowParams rp = skia_rs_blitter_bw_mask_row_params(
                clip.fLeft, clip.fRight, mask.fBounds.fLeft, mask.fBounds.fRight);
        while (--height >= 0) {
            BwBlitHContext ctx{this, cy++};
            skia_rs_blitter_bw_bits_to_runs(rp.bits_left, bits, rp.row_bytes,
                                            rp.left_mask, rp.right_mask, bw_emit_run, &ctx);
            bits += mask.fRowBytes;
        }
        return;
    }
    int width = clip.width(), height = clip.height(), y = clip.fTop;
    AutoSTMalloc<64, int16_t> runStorage(width + 1);
    int16_t* runs = runStorage.get();
    SkOpts::memset16(reinterpret_cast<uint16_t*>(runs), 1, width);
    runs[width] = 0;
    const uint8_t* aa = mask.getAddr8(clip.fLeft, y);
    while (--height >= 0) {
        this->blitAntiH(clip.fLeft, y++, aa, runs);
        aa += mask.fRowBytes;
    }
}

void SkBlitter::blitMaskRegion(const SkMask& mask, const SkRegion& clip) {
    if (clip.quickReject(mask.fBounds)) { return; }
    for (SkRegion::Cliperator c(clip, mask.fBounds); !c.done(); c.next()) { this->blitMask(mask, c.rect()); }
}

void SkBlitter::blitRectRegion(const SkIRect& rect, const SkRegion& clip) {
    for (SkRegion::Cliperator c(clip, rect); !c.done(); c.next()) {
        const SkIRect& cr = c.rect();
        this->blitRect(cr.fLeft, cr.fTop, cr.width(), cr.height());
    }
}

void SkBlitter::blitRegion(const SkRegion& clip) {
    SkRegionPriv::VisitSpans(clip, [this](const SkIRect& r) {
        this->blitRect(r.left(), r.top(), r.width(), r.height());
    });
}

// ============================================================================
// SkRectClipBlitter & SkRgnClipBlitter & SkBlitterClipper
// ============================================================================

void SkRectClipBlitter::blitH(int left, int y, int width) {
    SkASSERT(width > 0);
    int32_t outLeft = 0, outWidth = 0;
    if (skia_rs_blitter_clip_h(left, y, width, to_rs(fClipRect), &outLeft, &outWidth)) {
        fBlitter->blitH(outLeft, y, outWidth);
    }
}

void SkRectClipBlitter::blitAntiH(int left, int y, const SkAlpha const_aa[], const int16_t const_runs[]) {
    SkAlpha* aa = const_cast<SkAlpha*>(const_aa);
    int16_t* runs = const_cast<int16_t*>(const_runs);
    if (int width = skia_rs_blitter_clip_anti_span(&left, y, &aa, &runs, to_rs(fClipRect), true); width > 0) {
        SkASSERT(runs[width] == 0);
        fBlitter->blitAntiH(left, y, aa, runs);
    }
}

void SkRectClipBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    SkASSERT(height > 0);
    int32_t outY = 0, outHeight = 0;
    if (skia_rs_blitter_clip_v(x, y, height, to_rs(fClipRect), &outY, &outHeight)) {
        fBlitter->blitV(x, outY, outHeight, alpha);
    }
}

void SkRectClipBlitter::blitRect(int left, int y, int width, int height) {
    SkIRect r = SkIRect::MakeXYWH(left, y, width, height);
    if (r.intersect(fClipRect)) { fBlitter->blitRect(r.fLeft, r.fTop, r.width(), r.height()); }
}

void SkRectClipBlitter::blitAntiRect(int left, int y, int width, int height,
                                     SkAlpha leftAlpha, SkAlpha rightAlpha) {
    dispatch_anti_rect(fBlitter, skia_rs_blitter_clip_rect_anti_rect(
            left, y, width, height, leftAlpha, rightAlpha, to_rs(fClipRect)));
}

void SkRectClipBlitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip));
    SkIRect r = clip;
    if (r.intersect(fClipRect)) { fBlitter->blitMask(mask, r); }
}

void SkRgnClipBlitter::blitH(int x, int y, int width) {
    SkRegion::Spanerator span(*fRgn, y, x, x + width);
    int left, right;
    while (span.next(&left, &right)) { SkASSERT(left < right); fBlitter->blitH(left, y, right - left); }
}

void SkRgnClipBlitter::blitAntiH(int x, int y, const SkAlpha const_aa[], const int16_t const_runs[]) {
    SkAlpha* aa = const_cast<SkAlpha*>(const_aa);
    int16_t* runs = const_cast<int16_t*>(const_runs);
    int width = skia_rs_blitter_clip_anti_span(&x, y, &aa, &runs, to_rs(fRgn->getBounds()), false);
    if (width <= 0) { return; }

    SkRegion::Spanerator span(*fRgn, y, x, x + width);
    int left, right, prevRite = x;
    SkDEBUGCODE(const SkIRect& bounds = fRgn->getBounds();)
    while (span.next(&left, &right)) {
        SkASSERT(x <= left && left < right && left >= bounds.fLeft && right <= bounds.fRight);
        if (prevRite == x && left > x) {
            int dx = left - x;
            skia_rs_blitter_alpha_runs_break_at(runs, aa, dx);
            runs += dx; aa += dx; x = prevRite = left;
        }
        int offset = prevRite - x;
        skia_rs_blitter_alpha_runs_break(runs + offset, aa + offset, left - prevRite, right - left);
        if (left > prevRite) { skia_rs_blitter_write_rgn_gap(runs, aa, offset, left - prevRite); }
        prevRite = right;
    }
    if (prevRite > x) { runs[prevRite - x] = 0; fBlitter->blitAntiH(x, y, aa, runs); }
}

void SkRgnClipBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    SkIRect bounds = SkIRect::MakeXYWH(x, y, 1, height);
    for (SkRegion::Cliperator it(*fRgn, bounds); !it.done(); it.next()) {
        SkASSERT(bounds.contains(it.rect()));
        fBlitter->blitV(x, it.rect().fTop, it.rect().height(), alpha);
    }
}

void SkRgnClipBlitter::blitRect(int x, int y, int width, int height) {
    SkIRect bounds = SkIRect::MakeXYWH(x, y, width, height);
    for (SkRegion::Cliperator it(*fRgn, bounds); !it.done(); it.next()) {
        const SkIRect& r = it.rect();
        SkASSERT(bounds.contains(r));
        fBlitter->blitRect(r.fLeft, r.fTop, r.width(), r.height());
    }
}

void SkRgnClipBlitter::blitAntiRect(int x, int y, int width, int height,
                                    SkAlpha leftAlpha, SkAlpha rightAlpha) {
    SkIRect bounds = SkIRect::MakeXYWH(x, y, width + 2, height);
    for (SkRegion::Cliperator it(*fRgn, bounds); !it.done(); it.next()) {
        SkASSERT(bounds.contains(it.rect()));
        dispatch_anti_rect(fBlitter, skia_rs_blitter_dispatch_anti_rect_piece(
                x, width, to_rs(it.rect()), leftAlpha, rightAlpha));
    }
}

void SkRgnClipBlitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip));
    for (SkRegion::Cliperator it(*fRgn, clip); !it.done(); it.next()) { fBlitter->blitMask(mask, it.rect()); }
}

SkBlitter* SkBlitterClipper::apply(SkBlitter* blitter, const SkRegion* clip, const SkIRect* ir) {
    if (clip) {
        const SkIRect& clipR = clip->getBounds();
        switch (skia_rs_blitter_choose_clip_kind(clip->isEmpty(), clip->isRect(), to_rs(clipR), rs(ir))) {
            case 1: return &fNullBlitter;
            case 2: fRectBlitter.init(blitter, clipR); return &fRectBlitter;
            case 3: fRgnBlitter.init(blitter, clip);   return &fRgnBlitter;
            default: break;
        }
    }
    return blitter;
}

bool SkBlitter::UseLegacyBlitter(const SkPixmap& device, const SkPaint& paint, const SkMatrix&) {
#if defined(SK_FORCE_RASTER_PIPELINE_BLITTER)
    constexpr bool kCompileTimeForceRP = true;
#else
    constexpr bool kCompileTimeForceRP = false;
#endif
    const SkMaskFilterBase* mf = as_MFB(paint.getMaskFilter());
    auto cs = device.colorSpace();
    return skia_rs_blitter_use_legacy(
            gSkForceRasterPipelineBlitter || kCompileTimeForceRP, paint.isDither(),
            static_cast<int32_t>(device.alphaType()), paint.isSrcOver(),
            mf && mf->getFormat() == SkMask::k3D_Format, cs != nullptr, cs && cs->isSRGB(),
            paint.getShader() != nullptr, paint.getColor4f().fitsInBytes(),
            device.colorType() == kN32_SkColorType);
}

SkBlitter* SkBlitter::Choose(const SkPixmap& device, const SkMatrix& ctm, const SkPaint& origPaint,
                             SkArenaAlloc* alloc, SkDrawCoverage drawCoverage,
                             sk_sp<SkShader> clipShader, const SkSurfaceProps& props,
                             const SkRect& devBounds) {
    SkASSERT(alloc);
    if (kUnknown_SkColorType == device.colorType()) { return alloc->make<SkNullBlitter>(); }

    SkTCopyOnFirstWrite<SkPaint> paint(origPaint);
    if (auto mode = paint->asBlendMode()) {
        if (*mode != SkBlendMode::kSrcOver) {
            switch (CheckFastPath(*paint, SkColorTypeIsAlwaysOpaque(device.colorType()))) {
                case SkBlendFastPath::kSrcOver:     paint.writable()->setBlendMode(SkBlendMode::kSrcOver); break;
                case SkBlendFastPath::kSkipDrawing: return alloc->make<SkNullBlitter>();
                default: break;
            }
        }
        if (*mode == SkBlendMode::kClear) {
            SkPaint* p = paint.writable();
            p->setShader(nullptr); p->setColorFilter(nullptr);
            p->setBlendMode(SkBlendMode::kSrc); p->setColor(0x00000000);
        }
    }

    if (paint->getColorFilter()) { SkPaintPriv::RemoveColorFilter(paint.writable(), device.colorSpace()); }
    SkASSERT(!paint->getColorFilter());

    if (drawCoverage == SkDrawCoverage::kYes) {
        if (device.colorType() == kAlpha_8_SkColorType) {
            SkASSERT(!paint->getShader() && paint->isSrcOver());
            return alloc->make<SkA8_Coverage_Blitter>(device, *paint);
        }
        return alloc->make<SkNullBlitter>();
    }
    if (paint->isDither() && !SkPaintPriv::ShouldDither(*paint, device.colorType())) {
        paint.writable()->setDither(false);
    }

    auto CreateSkRPBlitter = [&]() -> SkBlitter* {
        auto b = SkCreateRasterPipelineBlitter(device, *paint, ctm, alloc, clipShader, props, devBounds);
        return b ? b : alloc->make<SkNullBlitter>();
    };
    if (clipShader || !UseLegacyBlitter(device, *paint, ctm)) { return CreateSkRPBlitter(); }

    SkASSERT(device.colorType() == kN32_SkColorType && paint->asBlendMode() == SkBlendMode::kSrcOver);
    if (paint->getShader()) {
        auto* sc = as_SB(paint->getShader())->makeContext(
                {paint->getAlpha(), SkShaders::MatrixRec(ctm), device.colorType(), device.colorSpace(), props},
                alloc);
        return sc ? alloc->make<SkARGB32_Shader_Blitter>(device, *paint, sc) : CreateSkRPBlitter();
    }
    if (paint->getColor() == SK_ColorBLACK) { return alloc->make<SkARGB32_Black_Blitter>(device, *paint); }
    if (paint->getAlpha() == 0xFF)          { return alloc->make<SkARGB32_Opaque_Blitter>(device, *paint); }
    return alloc->make<SkARGB32_Blitter>(device, *paint);
}

SkShaderBlitter::SkShaderBlitter(const SkPixmap& device, const SkPaint& paint,
                                 SkShaderBase::Context* shaderContext)
        : SkRasterBlitter(device), fShader(paint.refShader()), fShaderContext(shaderContext) {
    SkASSERT(fShader && fShaderContext);
}
SkShaderBlitter::~SkShaderBlitter() = default;

#ifdef SK_DEBUG
void SkRectClipCheckBlitter::blitH(int x, int y, int width) {
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, width, 1))); fBlitter->blitH(x, y, width);
}
void SkRectClipCheckBlitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    const int16_t* iter = runs; for (; *iter; iter += *iter) {}
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, iter - runs, 1))); fBlitter->blitAntiH(x, y, aa, runs);
}
void SkRectClipCheckBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, 1, height))); fBlitter->blitV(x, y, height, alpha);
}
void SkRectClipCheckBlitter::blitRect(int x, int y, int width, int height) {
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, width, height))); fBlitter->blitRect(x, y, width, height);
}
void SkRectClipCheckBlitter::blitAntiRect(int x, int y, int width, int height, SkAlpha la, SkAlpha ra) {
    SkIRect r = SkIRect::MakeXYWH(x + !la, y, width + 2 - !ra - !la, height);
    SkASSERT(r.isEmpty() || fClipRect.contains(r)); fBlitter->blitAntiRect(x, y, width, height, la, ra);
}
void SkRectClipCheckBlitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip) && fClipRect.contains(clip)); fBlitter->blitMask(mask, clip);
}
void SkRectClipCheckBlitter::blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) {
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, 2, 1))); fBlitter->blitAntiH2(x, y, a0, a1);
}
void SkRectClipCheckBlitter::blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) {
    SkASSERT(fClipRect.contains(SkIRect::MakeXYWH(x, y, 1, 2))); fBlitter->blitAntiV2(x, y, a0, a1);
}
#endif

// ============================================================================
// SkBlitter_A8.cpp
// ============================================================================

SkA8_Coverage_Blitter::SkA8_Coverage_Blitter(const SkPixmap& device, const SkPaint& paint) : fDevice(device) {
    SkASSERT(!paint.getShader() && !paint.getColorFilter());
}
void SkA8_Coverage_Blitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    skia_rs_a8_coverage_blit_anti_h(fDevice.writable_addr8(x, y), aa, runs);
}
void SkA8_Coverage_Blitter::blitH(int x, int y, int width) {
    skia_rs_a8_coverage_blit_h(fDevice.writable_addr8(x, y), width);
}
void SkA8_Coverage_Blitter::blitV(int x, int y, int height, SkAlpha alpha) {
    skia_rs_a8_coverage_blit_v(fDevice.writable_addr8(x, y), fDevice.rowBytes(), height, alpha);
}
void SkA8_Coverage_Blitter::blitRect(int x, int y, int width, int height) {
    skia_rs_a8_coverage_blit_rect(fDevice.writable_addr8(x, y), fDevice.rowBytes(), width, height);
}
void SkA8_Coverage_Blitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    if (SkMask::kA8_Format != mask.fFormat) { this->SkBlitter::blitMask(mask, clip); return; }
    skia_rs_a8_coverage_blit_mask_a8(fDevice.writable_addr8(clip.fLeft, clip.fTop), fDevice.rowBytes(),
                                     mask.getAddr8(clip.fLeft, clip.fTop), mask.fRowBytes,
                                     clip.width(), clip.height());
}

class SkA8_Blitter final : public SkBlitter {
public:
    SkA8_Blitter(const SkPixmap& device, const SkPaint& paint, int32_t opKind)
            : fDevice(device), fOpKind(opKind), fSrc(paint.getAlpha()) {
        SkASSERT(!paint.getShader() && !paint.getColorFilter());
    }
    void blitH(int x, int y, int w) override { skia_rs_a8_blit_h(fDevice.writable_addr8(x, y), w, fSrc, fOpKind); }
    void blitAntiH(int x, int y, const SkAlpha aa[], const int16_t r[]) override {
        skia_rs_a8_blit_anti_h(fDevice.writable_addr8(x, y), aa, r, fSrc, fOpKind);
    }
    void blitV(int x, int y, int h, SkAlpha aa) override {
        skia_rs_a8_blit_v(fDevice.writable_addr8(x, y), fDevice.rowBytes(), h, fSrc, aa, fOpKind);
    }
    void blitRect(int x, int y, int w, int h) override {
        skia_rs_a8_blit_rect(fDevice.writable_addr8(x, y), fDevice.rowBytes(), w, h, fSrc, fOpKind);
    }
    void blitMask(const SkMask& mask, const SkIRect& clip) override {
        if (SkMask::kA8_Format != mask.fFormat) { this->SkBlitter::blitMask(mask, clip); return; }
        skia_rs_a8_blit_mask_a8(fDevice.writable_addr8(clip.fLeft, clip.fTop), fDevice.rowBytes(),
                                mask.getAddr8(clip.fLeft, clip.fTop), mask.fRowBytes,
                                clip.width(), clip.height(), fSrc, fOpKind);
    }
private:
    const SkPixmap fDevice;
    int32_t fOpKind;
    SkAlpha fSrc;
};

SkBlitter* SkChooseA8Blitter(const SkPixmap& dst, const SkMatrix&, const SkPaint& paint,
                             SkArenaAlloc* alloc, SkDrawCoverage drawCoverage, sk_sp<SkShader> clipShader) {
    auto mode = paint.asBlendMode();
    switch (skia_rs_a8_choose_blitter(
            static_cast<int32_t>(dst.colorType()), paint.getShader() != nullptr,
            paint.getColorFilter() != nullptr, clipShader != nullptr,
            drawCoverage == SkDrawCoverage::kYes, mode.has_value(),
            mode ? static_cast<int32_t>(*mode) : 0)) {
        case 1: return alloc->make<SkA8_Coverage_Blitter>(dst, paint);
        case 2: return alloc->make<SkA8_Blitter>(dst, paint, 0);
        case 3: return alloc->make<SkA8_Blitter>(dst, paint, 1);
        default: return nullptr;
    }
}

SkBlitter* SkA8Blitter_Choose(const SkPixmap& dst, const SkMatrix& ctm, const SkPaint& paint,
                              SkArenaAlloc* alloc, SkDrawCoverage coverage, sk_sp<SkShader> clipShader,
                              const SkSurfaceProps&, const SkRect&) {
    return SkChooseA8Blitter(dst, ctm, paint, alloc, coverage, clipShader);
}

// ============================================================================
// SkBlitter_ARGB32.cpp
// ============================================================================

static void blit_argb32_mask(const SkPixmap& device, const SkMask& mask, const SkIRect& clip,
                             SkColor color, SkPMColor pmColor, bool opaque) {
    const int x = clip.fLeft, y = clip.fTop;
    if (device.colorType() == kN32_SkColorType && mask.fFormat == SkMask::kA8_Format) {
        SkOpts::blit_mask_d32_a8(device.writable_addr32(x, y), device.rowBytes(),
                                 reinterpret_cast<const SkAlpha*>(mask.getAddr(x, y)),
                                 mask.fRowBytes, color, clip.width(), clip.height());
        return;
    }
    if (device.colorType() == kN32_SkColorType && mask.fFormat == SkMask::kLCD16_Format) {
        skia_rs_argb32_blit_mask_lcd16(
                device.writable_addr32(x, y), device.rowBytes(),
                reinterpret_cast<const uint16_t*>(mask.getAddr(x, y)), mask.fRowBytes,
                color, clip.width(), clip.height(), kPMColorIsBGRA);
        return;
    }
    switch (mask.fFormat) {
        case SkMask::kBW_Format:
            skia_rs_argb32_blit_mask_bw(
                    device.writable_addr32(x, y), device.rowBytes(), mask.getAddr1(x, y),
                    mask.fRowBytes, (x - mask.fBounds.fLeft) & 7, clip.width(), clip.height(),
                    pmColor, opaque);
            break;
        case SkMask::kARGB32_Format:
            skia_rs_argb32_blit_mask_argb32(
                    device.writable_addr32(x, y), device.rowBytes(), mask.getAddr32(x, y),
                    mask.fRowBytes, clip.width(), clip.height(), pmColor);
            break;
        default: SK_ABORT("Mask format not handled.");
    }
}

SkARGB32_Blitter::SkARGB32_Blitter(const SkPixmap& device, const SkPaint& paint) : SkRasterBlitter(device) {
    fColor = paint.getColor();
    fSrcA = SkColorGetA(fColor);
    fPMColor = SkPreMultiplyColor(fColor);
}
void SkARGB32_Blitter::blitH(int x, int y, int width) {
    SkASSERT(x >= 0 && y >= 0 && x + width <= fDevice.width());
    SkBlitRow::Color32(fDevice.writable_addr32(x, y), width, fPMColor);
}
void SkARGB32_Blitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    SkASSERT(fSrcA != 0xFF);
    if (fSrcA != 0) { skia_rs_argb32_blit_anti_h(fDevice.writable_addr32(x, y), aa, runs, fPMColor, 0); }
}
void SkARGB32_Blitter::blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) {
    SkDEBUGCODE((void)fDevice.writable_addr32(x + 1, y);)
    skia_rs_argb32_blit_anti_h2(fDevice.writable_addr32(x, y), fPMColor, a0, a1, 0);
}
void SkARGB32_Blitter::blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) {
    SkDEBUGCODE((void)fDevice.writable_addr32(x, y + 1);)
    skia_rs_argb32_blit_anti_v2(fDevice.writable_addr32(x, y), fDevice.rowBytes(), fPMColor, a0, a1, 0);
}
void SkARGB32_Blitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip) && fSrcA != 0xFF);
    if (fSrcA != 0) { blit_argb32_mask(fDevice, mask, clip, fColor, fPMColor, false); }
}
void SkARGB32_Blitter::blitV(int x, int y, int height, SkAlpha alpha) {
    if (alpha != 0 && fSrcA != 0) {
        skia_rs_argb32_blit_v(fDevice.writable_addr32(x, y), fDevice.rowBytes(), height, fPMColor, alpha);
    }
}
void SkARGB32_Blitter::blitRect(int x, int y, int width, int height) {
    SkASSERT(x >= 0 && y >= 0 && x + width <= fDevice.width() && y + height <= fDevice.height());
    if (fSrcA == 0) { return; }
    if (SkGetPackedA32(fPMColor) == 0xFF) {
        SkOpts::rect_memset32(fDevice.writable_addr32(x, y), fPMColor, width, fDevice.rowBytes(), height);
    } else {
        skia_rs_argb32_blit_rect(fDevice.writable_addr32(x, y), fDevice.rowBytes(), width, height, fPMColor);
    }
}

void SkARGB32_Opaque_Blitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(fSrcA == 0xFF && mask.fBounds.contains(clip));
    blit_argb32_mask(fDevice, mask, clip, fColor, fPMColor, true);
}
void SkARGB32_Opaque_Blitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    SkASSERT(fSrcA == 0xFF);
    skia_rs_argb32_blit_anti_h(fDevice.writable_addr32(x, y), aa, runs, fPMColor, 1);
}
void SkARGB32_Opaque_Blitter::blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) {
    skia_rs_argb32_blit_anti_h2(fDevice.writable_addr32(x, y), fPMColor, a0, a1, 1);
}
void SkARGB32_Opaque_Blitter::blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) {
    skia_rs_argb32_blit_anti_v2(fDevice.writable_addr32(x, y), fDevice.rowBytes(), fPMColor, a0, a1, 1);
}
std::optional<SkBlitter::DirectBlit> SkARGB32_Opaque_Blitter::canDirectBlit() { return {{fDevice, fPMColor}}; }

void SkARGB32_Black_Blitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    skia_rs_argb32_blit_anti_h(fDevice.writable_addr32(x, y), aa, runs, 0xFF000000u, 2);
}
void SkARGB32_Black_Blitter::blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) {
    skia_rs_argb32_blit_anti_h2(fDevice.writable_addr32(x, y), 0xFF000000u, a0, a1, 2);
}
void SkARGB32_Black_Blitter::blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) {
    skia_rs_argb32_blit_anti_v2(fDevice.writable_addr32(x, y), fDevice.rowBytes(), 0xFF000000u, a0, a1, 2);
}

SkARGB32_Shader_Blitter::SkARGB32_Shader_Blitter(const SkPixmap& device, const SkPaint& paint,
                                                 SkShaderBase::Context* shaderContext)
        : SkShaderBlitter(device, paint, shaderContext) {
    fBuffer.reset(device.width());
    SkASSERT(paint.isSrcOver());
    const bool opaque = SkToBool(shaderContext->getFlags() & SkShaderBase::kOpaqueAlpha_Flag);
    const int flags = opaque ? 0 : SkBlitRow::kSrcPixelAlpha_Flag32;
    fProc32 = SkBlitRow::Factory32(flags);
    fProc32Blend = SkBlitRow::Factory32(flags | SkBlitRow::kGlobalAlpha_Flag32);
    fShadeDirectlyIntoDevice = opaque;
}
SkARGB32_Shader_Blitter::~SkARGB32_Shader_Blitter() = default;

void SkARGB32_Shader_Blitter::blitH(int x, int y, int width) {
    SkASSERT(x >= 0 && y >= 0 && x + width <= fDevice.width());
    uint32_t* device = fDevice.writable_addr32(x, y);
    if (fShadeDirectlyIntoDevice) {
        fShaderContext->shadeSpan(x, y, device, width);
    } else {
        fShaderContext->shadeSpan(x, y, fBuffer, width);
        fProc32(device, fBuffer, width, 255);
    }
}

void SkARGB32_Shader_Blitter::blitRect(int x, int y, int width, int height) {
    SkASSERT(x >= 0 && y >= 0 && x + width <= fDevice.width() && y + height <= fDevice.height());
    uint32_t* device = fDevice.writable_addr32(x, y);
    const size_t deviceRB = fDevice.rowBytes();
    do {
        if (fShadeDirectlyIntoDevice) {
            fShaderContext->shadeSpan(x, y, device, width);
        } else {
            fShaderContext->shadeSpan(x, y, fBuffer, width);
            fProc32(device, fBuffer, width, 255);
        }
        y += 1;
        device = reinterpret_cast<uint32_t*>(reinterpret_cast<char*>(device) + deviceRB);
    } while (--height > 0);
}

void SkARGB32_Shader_Blitter::blitAntiH(int x, int y, const SkAlpha antialias[], const int16_t runs[]) {
    uint32_t* device = fDevice.writable_addr32(x, y);
    const bool direct = fShadeDirectlyIntoDevice ||
                        (fShaderContext->getFlags() & SkShaderBase::kOpaqueAlpha_Flag);
    for (int count = *runs; count > 0; count = *runs) {
        if (int aa = *antialias) {
            if (direct && aa == 255) {
                fShaderContext->shadeSpan(x, y, device, count);
            } else {
                fShaderContext->shadeSpan(x, y, fBuffer, count);
                (aa == 255 ? fProc32 : fProc32Blend)(device, fBuffer, count, aa);
            }
        }
        device += count; runs += count; antialias += count; x += count;
    }
}

void SkARGB32_Shader_Blitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    SkASSERT(mask.fBounds.contains(clip));
    if (mask.fFormat != SkMask::kA8_Format && mask.fFormat != SkMask::kLCD16_Format) {
        this->SkShaderBlitter::blitMask(mask, clip);
        return;
    }
    const bool opaque = SkToBool(fShaderContext->getFlags() & SkShaderBase::kOpaqueAlpha_Flag);
    const int x = clip.fLeft, width = clip.width();
    int y = clip.fTop, height = clip.height();
    char* dstRow = reinterpret_cast<char*>(fDevice.writable_addr32(x, y));
    const uint8_t* maskRow = reinterpret_cast<const uint8_t*>(mask.getAddr(x, y));
    do {
        fShaderContext->shadeSpan(x, y, fBuffer, width);
        if (mask.fFormat == SkMask::kA8_Format) {
            skia_rs_argb32_shader_blend_row_a8(reinterpret_cast<SkPMColor*>(dstRow), maskRow, fBuffer, width, opaque);
        } else {
            skia_rs_argb32_shader_blend_row_lcd16(
                    reinterpret_cast<SkPMColor*>(dstRow), reinterpret_cast<const uint16_t*>(maskRow),
                    fBuffer, width, opaque, kPMColorIsBGRA);
        }
        dstRow += fDevice.rowBytes(); maskRow += mask.fRowBytes; y += 1;
    } while (--height > 0);
}

void SkARGB32_Shader_Blitter::blitV(int x, int y, int height, SkAlpha alpha) {
    SkASSERT(x >= 0 && y >= 0 && y + height <= fDevice.height());
    uint32_t* device = fDevice.writable_addr32(x, y);
    const size_t deviceRB = fDevice.rowBytes();
    SkBlitRow::Proc32 proc = (255 == alpha) ? fProc32 : fProc32Blend;
    do {
        if (fShadeDirectlyIntoDevice && 255 == alpha) {
            fShaderContext->shadeSpan(x, y, device, 1);
        } else if (fShadeDirectlyIntoDevice) {
            SkPMColor c;
            fShaderContext->shadeSpan(x, y, &c, 1);
            *device = skia_rs_argb32_shader_blit_v_interp(c, *device, alpha);
        } else {
            fShaderContext->shadeSpan(x, y, fBuffer, 1);
            proc(device, fBuffer, 1, alpha);
        }
        y += 1;
        device = reinterpret_cast<uint32_t*>(reinterpret_cast<char*>(device) + deviceRB);
    } while (--height > 0);
}

// ============================================================================
// SkBlitter_Sprite.cpp & SkSpriteBlitter_ARGB32.cpp
// ============================================================================

SkSpriteBlitter::SkSpriteBlitter(const SkPixmap& source) : fSource(source) {}
bool SkSpriteBlitter::setup(const SkPixmap& dst, int left, int top, const SkPaint& paint) {
    fDst = dst; fLeft = left; fTop = top; fPaint = &paint; return true;
}
void SkSpriteBlitter::blitH(int x, int y, int w) { SkDEBUGFAIL("unexpected"); this->blitRect(x, y, w, 1); }
void SkSpriteBlitter::blitAntiH(int, int, const SkAlpha[], const int16_t[]) { SkDEBUGFAIL("unexpected"); }
void SkSpriteBlitter::blitV(int x, int y, int h, SkAlpha a) { SkDEBUGFAIL("unexpected"); INHERITED::blitV(x, y, h, a); }
void SkSpriteBlitter::blitMask(const SkMask& m, const SkIRect& c) { SkDEBUGFAIL("unexpected"); INHERITED::blitMask(m, c); }

class SkSpriteBlitter_Memcpy final : public SkSpriteBlitter {
public:
    static bool Supports(const SkPixmap& dst, const SkPixmap& src, const SkPaint& paint) {
        SkASSERT(0 == SkColorSpaceXformSteps(src, dst).fFlags.mask());
        auto mode = paint.asBlendMode();
        return skia_rs_sprite_memcpy_supports(
                static_cast<int32_t>(dst.colorType()), static_cast<int32_t>(src.colorType()),
                paint.getMaskFilter() != nullptr, paint.getColorFilter() != nullptr,
                paint.getImageFilter() != nullptr, paint.getAlpha(), mode.has_value(),
                mode ? static_cast<int32_t>(*mode) : 0, src.isOpaque());
    }
    explicit SkSpriteBlitter_Memcpy(const SkPixmap& src) : SkSpriteBlitter(src) {}
    void blitRect(int x, int y, int width, int height) override {
        SkASSERT(fDst.colorType() == fSource.colorType() && width > 0 && height > 0);
        skia_rs_sprite_memcpy_blit_rect(
                static_cast<uint8_t*>(fDst.writable_addr(x, y)), fDst.rowBytes(),
                static_cast<const uint8_t*>(fSource.addr(x - fLeft, y - fTop)), fSource.rowBytes(),
                static_cast<size_t>(width) << fSource.shiftPerPixel(), height);
    }
};

class SkRasterPipelineSpriteBlitter final : public SkSpriteBlitter {
public:
    SkRasterPipelineSpriteBlitter(const SkPixmap& src, SkArenaAlloc* alloc, sk_sp<SkShader> clipShader)
            : SkSpriteBlitter(src), fAlloc(alloc), fBlitter(nullptr), fSrcPtr{nullptr, 0}
            , fClipShader(std::move(clipShader)) {}
    bool setup(const SkPixmap& dst, int left, int top, const SkPaint& paint) override {
        fDst = dst; fLeft = left; fTop = top; fPaintColor = paint.getColor4f();
        SkRasterPipeline p(fAlloc);
        p.appendLoad(fSource.colorType(), &fSrcPtr);
        if (SkColorTypeIsAlphaOnly(fSource.colorType())) {
            p.appendSetRGB(fAlloc, fPaintColor);
            p.append(SkRasterPipelineOp::premul);
        }
        if (auto dstCS = fDst.colorSpace()) {
            auto srcCS = fSource.colorSpace();
            if (!srcCS || SkColorTypeIsAlphaOnly(fSource.colorType())) { srcCS = sk_srgb_singleton(); }
            fAlloc->make<SkColorSpaceXformSteps>(
                    srcCS, fSource.isOpaque() ? kOpaque_SkAlphaType : kPremul_SkAlphaType,
                    dstCS, kPremul_SkAlphaType)->apply(&p);
        }
        if (fPaintColor.fA != 1.0f) { p.append(SkRasterPipelineOp::scale_1_float, &fPaintColor.fA); }
        fBlitter = SkCreateRasterPipelineBlitter(
                fDst, paint, p, fSource.isOpaque() && fPaintColor.fA == 1.0f, fAlloc, fClipShader);
        return fBlitter != nullptr;
    }
    void blitRect(int x, int y, int width, int height) override {
        fSrcPtr.stride = fSource.rowBytesAsPixels();
        size_t bpp = fSource.info().bytesPerPixel();
        fSrcPtr.pixels = static_cast<char*>(fSource.writable_addr(-fLeft + x, -fTop + y))
                         - bpp * x - bpp * y * fSrcPtr.stride;
        fBlitter->blitRect(x, y, width, height);
    }
private:
    SkArenaAlloc* fAlloc;
    SkBlitter* fBlitter;
    SkRasterPipelineContexts::MemoryCtx fSrcPtr;
    SkColor4f fPaintColor;
    sk_sp<SkShader> fClipShader;
};

class Sprite_D32_S32 final : public SkSpriteBlitter {
public:
    Sprite_D32_S32(const SkPixmap& src, U8CPU alpha) : SkSpriteBlitter(src), fAlpha(alpha) {
        SkASSERT(src.colorType() == kN32_SkColorType);
        fProc32 = SkBlitRow::Factory32(skia_rs_sprite_d32_s32_flags(SkToU8(alpha), src.isOpaque()));
    }
    void blitRect(int x, int y, int width, int height) override {
        SkASSERT(width > 0 && height > 0);
        uint32_t* SK_RESTRICT dst = fDst.writable_addr32(x, y);
        const uint32_t* SK_RESTRICT src = fSource.addr32(x - fLeft, y - fTop);
        do {
            fProc32(dst, src, width, fAlpha);
            dst = reinterpret_cast<uint32_t* SK_RESTRICT>(reinterpret_cast<char*>(dst) + fDst.rowBytes());
            src = reinterpret_cast<const uint32_t* SK_RESTRICT>(reinterpret_cast<const char*>(src) + fSource.rowBytes());
        } while (--height != 0);
    }
private:
    SkBlitRow::Proc32 fProc32;
    U8CPU fAlpha;
};

SkSpriteBlitter* SkSpriteBlitter::ChooseL32(const SkPixmap& source, const SkPaint& paint,
                                            SkArenaAlloc* allocator) {
    SkASSERT(allocator != nullptr);
    return skia_rs_sprite_choose_l32_supports(
                   paint.getColorFilter() != nullptr, paint.getMaskFilter() != nullptr,
                   source.colorType() == kN32_SkColorType, paint.isSrcOver())
                   ? allocator->make<Sprite_D32_S32>(source, paint.getAlpha())
                   : nullptr;
}

SkBlitter* SkBlitter::ChooseSprite(const SkPixmap& dst, const SkPaint& paint, const SkPixmap& source,
                                   int left, int top, SkArenaAlloc* alloc, sk_sp<SkShader> clipShader) {
    SkASSERT(alloc != nullptr);
    if (source.alphaType() == kUnpremul_SkAlphaType) { return nullptr; }
    SkSpriteBlitter* blitter = nullptr;
    if (!gSkForceRasterPipelineBlitter && 0 == SkColorSpaceXformSteps(source, dst).fFlags.mask() && !clipShader) {
        if (SkSpriteBlitter_Memcpy::Supports(dst, source, paint)) {
            blitter = alloc->make<SkSpriteBlitter_Memcpy>(source);
        } else if (dst.colorType() == kN32_SkColorType) {
            blitter = SkSpriteBlitter::ChooseL32(source, paint, alloc);
        }
    }
    if (!blitter && !paint.getMaskFilter()) {
        blitter = alloc->make<SkRasterPipelineSpriteBlitter>(source, alloc, clipShader);
    }
    return (blitter && blitter->setup(dst, left, top, paint)) ? blitter : nullptr;
}
