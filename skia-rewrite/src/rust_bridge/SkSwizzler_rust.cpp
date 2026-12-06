/*
 * Thin C++ bridge for `SkColorPalette`, `SkSampler`, `SkSwizzler`, `SkMaskSwizzler`.
 */

#include "include/codec/SkCodec.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTemplates.h"
#include "src/codec/SkColorPalette.h"
#include "src/codec/SkMaskSwizzler.h"
#include "src/codec/SkSampler.h"
#include "src/codec/SkSwizzler.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkMasks.h"
#include "src/rust_bridge/gen/skia_rs_codec_core.h"

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
#include "include/android/SkAndroidFrameworkUtils.h"
#endif

#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

namespace {

#ifndef SKIA_RS_U_kPmColorIsBgra
#define SKIA_RS_U_kPmColorIsBgra
#ifdef SK_PMCOLOR_IS_BGRA
constexpr bool kPmColorIsBgra = true;
#else
constexpr bool kPmColorIsBgra = false;
#endif
#endif

#ifndef SKIA_RS_U_const_IRect_anonymous_opt_rs_rect_const_SkIRect__0f7d3d
#define SKIA_RS_U_const_IRect_anonymous_opt_rs_rect_const_SkIRect__0f7d3d
inline const IRect* opt_rs_rect(const SkIRect* r, IRect* storage) {
    if (!r) {
        return nullptr;
    }
    *storage = {r->fLeft, r->fTop, r->fRight, r->fBottom};
    return storage;
}
#endif

template <size_t ProcId>
void rust_swizzle_row_proc(void* SK_RESTRICT dstRow,
                           const uint8_t* SK_RESTRICT src,
                           int dstWidth,
                           int bpp,
                           int deltaSrc,
                           int offset,
                           const SkPMColor ctable[]) {
    skia_rs_swizzler_run(static_cast<int32_t>(ProcId),
                         static_cast<uint8_t*>(dstRow),
                         src,
                         dstWidth,
                         bpp,
                         deltaSrc,
                         offset,
                         ctable,
                         kPmColorIsBgra);
}

using SwizzleRowProc = void (*)(
        void* SK_RESTRICT, const uint8_t* SK_RESTRICT, int, int, int, int, const SkPMColor[]);

template <size_t... Is>
constexpr std::array<SwizzleRowProc, sizeof...(Is)> make_swizzle_table(std::index_sequence<Is...>) {
    return {&rust_swizzle_row_proc<Is>...};
}

constexpr auto kSwizzleProcs = make_swizzle_table(std::make_index_sequence<59>{});

SwizzleRowProc proc_from_id(int32_t id) {
    return (id >= 0 && static_cast<size_t>(id) < kSwizzleProcs.size()) ? kSwizzleProcs[id] : nullptr;
}

template <size_t ProcId>
void rust_mask_swizzle_row_proc(
        void* dstRow, const uint8_t* srcRow, int width, SkMasks* masks, uint32_t startX, uint32_t sampleX) {
    skia_rs_mask_swizzler_run(static_cast<int32_t>(ProcId),
                              static_cast<uint8_t*>(dstRow),
                              srcRow,
                              width,
                              reinterpret_cast<const Masks*>(masks),
                              startX,
                              sampleX);
}

using MaskRowProc = void (*)(void*, const uint8_t*, int, SkMasks*, uint32_t, uint32_t);

template <size_t... Is>
constexpr std::array<MaskRowProc, sizeof...(Is)> make_mask_table(std::index_sequence<Is...>) {
    return {&rust_mask_swizzle_row_proc<Is>...};
}

constexpr auto kMaskSwizzleProcs = make_mask_table(std::make_index_sequence<21>{});

MaskRowProc mask_proc_from_id(int32_t id) {
    return (id >= 0 && static_cast<size_t>(id) < kMaskSwizzleProcs.size()) ? kMaskSwizzleProcs[id]
                                                                           : nullptr;
}

}  // namespace

SkColorPalette::SkColorPalette(const SkPMColor colors[], int count) {
    SkASSERT(0 == count || colors);
    SkASSERT(count >= 0 && count <= 256);
    fCount = count;
    fColors = reinterpret_cast<SkPMColor*>(sk_malloc_throw(count * sizeof(SkPMColor)));
    if (count > 0) {
        SkAssertResult(skia_rs_color_palette_copy(fColors, colors, count));
    }
}

SkColorPalette::~SkColorPalette() { sk_free(fColors); }

void SkSampler::Fill(const SkImageInfo& info,
                     void* dst,
                     size_t rowBytes,
                     SkCodec::ZeroInitialized zeroInit) {
    SkASSERT(dst != nullptr);
    skia_rs_sampler_fill(static_cast<int32_t>(info.colorType()),
                         info.width(),
                         info.height(),
                         static_cast<uint8_t*>(dst),
                         rowBytes,
                         static_cast<int32_t>(zeroInit));
}

std::unique_ptr<SkSwizzler> SkSwizzler::MakeSimple(int srcBPP,
                                                   const SkImageInfo& dstInfo,
                                                   const SkCodec::Options& options,
                                                   const SkIRect* frame) {
    IRect subBuf{}, frmBuf{};
    SkiaRsSwizzlerInit init{};
    if (!skia_rs_swizzler_select_simple(srcBPP,
                                        static_cast<int32_t>(dstInfo.colorType()),
                                        dstInfo.width(),
                                        opt_rs_rect(options.fSubset, &subBuf),
                                        opt_rs_rect(frame, &frmBuf),
                                        &init)) {
        return nullptr;
    }
    return std::unique_ptr<SkSwizzler>(new SkSwizzler(proc_from_id(init.fast_proc_id),
                                                      proc_from_id(init.slow_proc_id),
                                                      nullptr,
                                                      init.src_offset,
                                                      init.src_width,
                                                      init.dst_offset,
                                                      init.dst_width,
                                                      init.src_bpp,
                                                      init.dst_bpp));
}

std::unique_ptr<SkSwizzler> SkSwizzler::Make(const SkEncodedInfo& encodedInfo,
                                             const SkPMColor* ctable,
                                             const SkImageInfo& dstInfo,
                                             const SkCodec::Options& options,
                                             const SkIRect* frame) {
    IRect subBuf{}, frmBuf{};
    SkiaRsSwizzlerInit init{};
    if (!skia_rs_swizzler_select(static_cast<int32_t>(encodedInfo.color()),
                                 static_cast<int32_t>(encodedInfo.alpha()),
                                 encodedInfo.bitsPerComponent(),
                                 ctable != nullptr,
                                 static_cast<int32_t>(dstInfo.colorType()),
                                 static_cast<int32_t>(dstInfo.alphaType()),
                                 dstInfo.width(),
                                 static_cast<int32_t>(options.fZeroInitialized),
                                 opt_rs_rect(options.fSubset, &subBuf),
                                 opt_rs_rect(frame, &frmBuf),
                                 &init)) {
        return nullptr;
    }
    return std::unique_ptr<SkSwizzler>(new SkSwizzler(proc_from_id(init.fast_proc_id),
                                                      proc_from_id(init.slow_proc_id),
                                                      ctable,
                                                      init.src_offset,
                                                      init.src_width,
                                                      init.dst_offset,
                                                      init.dst_width,
                                                      init.src_bpp,
                                                      init.dst_bpp));
}

std::unique_ptr<SkSwizzler> SkSwizzler::Make(const SkImageInfo& dstInfo,
                                             RowProc fastProc,
                                             RowProc proc,
                                             const SkPMColor* ctable,
                                             int srcBPP,
                                             int dstBPP,
                                             const SkCodec::Options& options,
                                             const SkIRect* frame) {
    int srcOffset = 0, srcWidth = dstInfo.width(), dstOffset = 0, dstWidth = srcWidth;
    if (options.fSubset) {
        SkASSERT(!frame);
        srcOffset = options.fSubset->left();
        srcWidth = dstWidth = options.fSubset->width();
    } else if (frame) {
        dstOffset = frame->left();
        srcWidth = frame->width();
    }
    return std::unique_ptr<SkSwizzler>(new SkSwizzler(
            fastProc, proc, ctable, srcOffset, srcWidth, dstOffset, dstWidth, srcBPP, dstBPP));
}

SkSwizzler::SkSwizzler(RowProc fastProc,
                       RowProc proc,
                       const SkPMColor* ctable,
                       int srcOffset,
                       int srcWidth,
                       int dstOffset,
                       int dstWidth,
                       int srcBPP,
                       int dstBPP)
        : fFastProc(fastProc)
        , fSlowProc(proc)
        , fActualProc(fFastProc ? fFastProc : fSlowProc)
        , fColorTable(ctable)
        , fSrcOffset(srcOffset)
        , fDstOffset(dstOffset)
        , fSrcOffsetUnits(srcOffset * srcBPP)
        , fDstOffsetBytes(dstOffset * dstBPP)
        , fSrcWidth(srcWidth)
        , fDstWidth(dstWidth)
        , fSwizzleWidth(srcWidth)
        , fAllocatedWidth(dstWidth)
        , fSampleX(1)
        , fSrcBPP(srcBPP)
        , fDstBPP(dstBPP) {}

int SkSwizzler::onSetSampleX(int sampleX) {
    SkASSERT(sampleX > 0);
    fSampleX = sampleX;
    SwizzlerSampleXResult res = skia_rs_swizzler_compute_sample_x(
            sampleX, fSrcOffset, fDstOffset, fSrcWidth, fDstWidth, fSrcBPP, fDstBPP,
            fFastProc != nullptr);
    fDstOffsetBytes = res.dst_offset_bytes;
    fSwizzleWidth = res.swizzle_width;
    fAllocatedWidth = res.allocated_width;
    fSrcOffsetUnits = res.src_offset_units;
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    if (res.safety_net_triggered) {
        SkAndroidFrameworkUtils::SafetyNetLog("118143775");
    }
#endif
    fActualProc = res.use_fast_proc ? fFastProc : fSlowProc;
    return fAllocatedWidth;
}

void SkSwizzler::swizzle(void* dst, const uint8_t* SK_RESTRICT src) {
    SkASSERT(nullptr != dst && nullptr != src);
    fActualProc(SkTAddOffset<void>(dst, fDstOffsetBytes),
                src,
                fSwizzleWidth,
                fSrcBPP,
                fSampleX * fSrcBPP,
                fSrcOffsetUnits,
                fColorTable);
}

SkMaskSwizzler* SkMaskSwizzler::CreateMaskSwizzler(const SkImageInfo& dstInfo,
                                                   bool srcIsOpaque,
                                                   SkMasks* masks,
                                                   uint32_t bitsPerPixel,
                                                   const SkCodec::Options& options) {
    IRect subBuf{};
    SkiaRsMaskSwizzlerInit init{};
    if (!skia_rs_mask_swizzler_select(static_cast<int32_t>(dstInfo.colorType()),
                                      static_cast<int32_t>(dstInfo.alphaType()),
                                      dstInfo.width(),
                                      srcIsOpaque,
                                      bitsPerPixel,
                                      opt_rs_rect(options.fSubset, &subBuf),
                                      &init)) {
        SkASSERT(false);
        return nullptr;
    }
    return new SkMaskSwizzler(
            masks, mask_proc_from_id(init.proc_id), init.src_offset, init.subset_width);
}

SkMaskSwizzler::SkMaskSwizzler(SkMasks* masks, RowProc proc, int srcOffset, int subsetWidth)
        : fMasks(masks)
        , fRowProc(proc)
        , fSubsetWidth(subsetWidth)
        , fDstWidth(subsetWidth)
        , fSampleX(1)
        , fSrcOffset(srcOffset)
        , fX0(srcOffset) {}

int SkMaskSwizzler::onSetSampleX(int sampleX) {
    SkASSERT(sampleX > 0);
    fSampleX = sampleX;
    skia_rs_mask_swizzler_compute_sample_x(fSrcOffset, fSubsetWidth, sampleX, &fX0, &fDstWidth);
    SkASSERT(fX0 >= 0);
    return fDstWidth;
}

void SkMaskSwizzler::swizzle(void* dst, const uint8_t* SK_RESTRICT src) {
    SkASSERT(nullptr != dst && nullptr != src);
    fRowProc(dst, src, fDstWidth, fMasks, fX0, fSampleX);
}
