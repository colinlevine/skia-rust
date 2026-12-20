/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-pdf-device` (`P5.5.4`):
//   GraphicState, GraphicStackState (Rust-owned), FormXObject, Bitmap (direct zlib),
//   GradientShader (100% Rust), Shader, PDFDevice, PDFDocument (Rust-owned DocState).

#include "include/codec/SkCodec.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkExecutor.h"
#include "include/core/SkFont.h"
#include "include/core/SkImage.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkStream.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTypeface.h"
#include "include/docs/SkPDFDocument.h"
#include "include/encode/SkICC.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkAnnotationKeys.h"
#include "src/core/SkBitmapDevice.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkDraw.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScopeExit.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkUTF.h"
#include "src/pdf/SkClusterator.h"
#include "src/pdf/SkKeyedImage.h"
#include "src/pdf/SkPDFBitmap.h"
#include "src/pdf/SkPDFDevice.h"
#include "src/pdf/SkPDFDocumentPriv.h"
#include "src/pdf/SkPDFFont.h"
#include "src/pdf/SkPDFFormXObject.h"
#include "src/pdf/SkPDFGradientShader.h"
#include "src/pdf/SkPDFGraphicStackState.h"
#include "src/pdf/SkPDFGraphicState.h"
#include "src/pdf/SkPDFMetadata.h"
#include "src/pdf/SkPDFResourceDict.h"
#include "src/pdf/SkPDFShader.h"
#include "src/pdf/SkPDFTag.h"
#include "src/pdf/SkPDFTypes.h"
#include "src/pdf/SkPDFUtils.h"
#include "src/rust_bridge/gen/skia_rs_pdf_core.h"
#include "src/rust_bridge/gen/skia_rs_pdf_device.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/utils/SkClipStackUtils.h"

#include <algorithm>
#include <cstring>
#include <vector>

#if defined(SK_CODEC_ENCODES_JPEG) && defined(SK_CODEC_DECODES_JPEG) && !defined(SK_DISABLE_LEGACY_PDF_JPEG)
#include "include/docs/SkPDFJpegHelpers.h"
#endif

class SkBlender;
class SkMesh;
class SkVertices;

using namespace skia_private;

namespace {

inline void write_and_free(SkWStream* dst, SkiaRsPdfDevBytes b) {
    if (dst && b.ptr && b.len > 0) dst->write(b.ptr, b.len);
    skia_rs_pdf_dev_bytes_free(b);
}
inline Rect to_dev_rect(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_dev_rect(const Rect& r) { return {r.left, r.top, r.right, r.bottom}; }
inline const uint8_t* u8_ptr(const char* p) { return reinterpret_cast<const uint8_t*>(p); }

int32_t doc_reserve_cb(void* ctx) { return static_cast<SkPDFDocument*>(ctx)->reserveRef().fValue; }
void doc_emit_raw_cb(void* ctx, int32_t ref, const uint8_t* d, size_t l) {
    static_cast<SkPDFDocument*>(ctx)->emitRaw(d, l, SkPDFIndirectReference{ref});
}
int32_t doc_emit_raw_new_cb(void* ctx, const uint8_t* d, size_t l) {
    return static_cast<SkPDFDocument*>(ctx)->emitRaw(d, l).fValue;
}
int32_t doc_emit_stream_cb(void* ctx, const uint8_t* d, size_t dl, const uint8_t* p, size_t pl, bool c) {
    return static_cast<SkPDFDocument*>(ctx)->emitRawStream(d, dl, p, pl, c).fValue;
}

struct EndPageCtx {
    SkPDFDocument* doc;
    std::unique_ptr<SkStreamAsset> pageContent;
};
int32_t end_page_spk_cb(void* ctx, int32_t id, int32_t r) {
    return static_cast<EndPageCtx*>(ctx)->doc->createStructParentKeyForElemId(id, SkPDFIndirectReference{r}).fValue;
}
int32_t end_page_reserve_cb(void* ctx) {
    return static_cast<EndPageCtx*>(ctx)->doc->reserveRef().fValue;
}
void end_page_emit_raw_cb(void* ctx, int32_t r, const uint8_t* d, size_t l) {
    static_cast<EndPageCtx*>(ctx)->doc->emitRaw(d, l, SkPDFIndirectReference{r});
}
int32_t end_page_emit_stream_cb(void* ctx, const uint8_t*, size_t, const uint8_t*, size_t, bool compress) {
    auto* ec = static_cast<EndPageCtx*>(ctx);
    return SkPDFStreamOut(nullptr, std::move(ec->pageContent), ec->doc,
                          compress ? SkPDFSteamCompressionEnabled::Yes : SkPDFSteamCompressionEnabled::No).fValue;
}

class SkPDFDevStreamObject final : public SkPDFObject {
public:
    SkPDFDevStreamObject(const uint8_t* dictPtr, size_t dictLen,
                         SkDynamicMemoryWStream* compressed,
                         SkStreamAsset* rawStream, size_t rawLen,
                         const uint8_t* rawPtr)
            : fDictPtr(dictPtr), fDictLen(dictLen)
            , fCompressed(compressed), fRawStream(rawStream), fRawLen(rawLen), fRawPtr(rawPtr) {}

    void emitObject(SkWStream* s) const override {
        if (fDictPtr && fDictLen > 0) s->write(fDictPtr, fDictLen);
        s->writeText(" stream\n");
        if (fCompressed) {
            fCompressed->writeToAndReset(s);
        } else if (fRawPtr) {
            if (fRawLen > 0) s->write(fRawPtr, fRawLen);
        } else if (fRawStream && fRawLen > 0) {
            s->writeStream(fRawStream, fRawLen);
        }
        s->writeText("\nendstream");
    }

private:
    const uint8_t* fDictPtr;
    size_t fDictLen;
    SkDynamicMemoryWStream* fCompressed;
    SkStreamAsset* fRawStream;
    size_t fRawLen;
    const uint8_t* fRawPtr;
};

void emit_dynamic_stream(SkPDFDocument* doc, const uint8_t* dictPtr, size_t dictLen,
                         SkDynamicMemoryWStream* payload, SkPDFIndirectReference ref) {
    SkPDFDevStreamObject obj(dictPtr, dictLen, payload, nullptr, 0, nullptr);
    doc->emit(obj, ref);
}

size_t dev_stream_read_cb(void* ctx, uint8_t* buf, size_t len) {
    return static_cast<SkStreamAsset*>(ctx)->read(buf, len);
}

void dev_wstream_write_cb(void* ctx, const uint8_t* data, size_t len) {
    static_cast<SkWStream*>(ctx)->write(data, len);
}

sk_sp<SkData> object_to_data(const SkPDFObject* obj) {
    SkDynamicMemoryWStream mem;
    if (obj) obj->emitObject(&mem);
    return mem.detachAsData();
}

void serialize_raw_dict_stream_asset(SkiaRsPdfDevBytes dict, std::unique_ptr<SkStreamAsset> content,
                                     bool compress, SkPDFDocument* doc, SkPDFIndirectReference ref) {
    SkASSERT(content && content->hasLength());
    const size_t rawLen = content->getLength();
    const int compLevel = SkToInt(doc->metadata().fCompressionLevel);

    SkDynamicMemoryWStream compressedData;
    SkiaRsPdfBytes finalDict{};
    bool usedComp = false;
    const void* base = content->getMemoryBase();
    if (base) {
        usedComp = skia_rs_pdf_prepare_stream_slice(
                compLevel, compress, dict.ptr, dict.len,
                static_cast<const uint8_t*>(base), rawLen,
                &dev_wstream_write_cb, &compressedData, &finalDict);
    } else {
        usedComp = skia_rs_pdf_prepare_stream_chunked(
                compLevel, compress, dict.ptr, dict.len, rawLen,
                &dev_stream_read_cb, content.get(),
                &dev_wstream_write_cb, &compressedData, &finalDict);
    }
    skia_rs_pdf_dev_bytes_free(dict);

    if (usedComp) {
        content.reset();
        SkPDFDevStreamObject obj(finalDict.ptr, finalDict.len, &compressedData, nullptr, 0, nullptr);
        doc->emit(obj, ref);
    } else {
        compressedData.reset();
        if (!base && rawLen > 0) {
            SkAssertResult(content->rewind());
        }
        SkPDFDevStreamObject obj(finalDict.ptr, finalDict.len, nullptr,
                                 base ? nullptr : content.get(), rawLen,
                                 static_cast<const uint8_t*>(base));
        doc->emit(obj, ref);
        content.reset();
    }
    skia_rs_pdf_bytes_free(finalDict);
}

SkPDFIndirectReference emit_stream_with_raw_dict(SkPDFDocument* doc, SkiaRsPdfDevBytes dict,
                                                 std::unique_ptr<SkStreamAsset> content, bool compress = true) {
    SkPDFIndirectReference ref = doc->reserveRef();
    if (SkFunctionalExecutor* ex = doc->executor()) {
        SkStreamAsset* cp = content.release();
        doc->incrementJobCount();
        ex->add([dict, cp, compress, doc, ref]() {
            serialize_raw_dict_stream_asset(dict, std::unique_ptr<SkStreamAsset>(cp), compress, doc, ref);
            doc->signalJobComplete();
        });
        return ref;
    }
    serialize_raw_dict_stream_asset(dict, std::move(content), compress, doc, ref);
    return ref;
}

}  // namespace

// ============================================================================
// 1. SkPDFGraphicState & 2. SkPDFGraphicStackState (Rust-owned)
// ============================================================================

SkPDFIndirectReference SkPDFGraphicState::GetGraphicStateForPaint(SkPDFDocument* doc, const SkPaint& p) {
    SkASSERT(doc);
    return SkPDFIndirectReference{skia_rs_pdf_doc_get_graphic_state(
            doc->rustDoc(), static_cast<int32_t>(p.getStyle()), p.getColor4f().fA,
            p.getStrokeWidth(), p.getStrokeMiter(), SkToU8(p.getStrokeCap()),
            SkToU8(p.getStrokeJoin()), static_cast<int32_t>(p.getBlendMode_or(SkBlendMode::kSrcOver)),
            &doc_emit_raw_new_cb, doc)};
}

SkPDFIndirectReference SkPDFGraphicState::GetSMaskGraphicState(
        SkPDFIndirectReference sMask, bool invert, SkPDFSMaskMode mode, SkPDFDocument* doc) {
    return SkPDFIndirectReference{skia_rs_pdf_doc_get_smask_gs(
            doc->rustDoc(), sMask.fValue, invert, static_cast<int32_t>(mode),
            &doc_emit_raw_new_cb, &doc_emit_stream_cb, doc)};
}

namespace {

void append_clip_path(const SkPath& clipPath, SkWStream* w) {
    using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
    if (!SkPDFUtils::EmitPath(clipPath, EmptyPath::Preserve, EmptyVerb::Discard, EmptyArea::Preserve, w)) return;
    SkPathFillType fill = clipPath.getFillType();
    NOT_IMPLEMENTED(fill == SkPathFillType::kInverseEvenOdd, false);
    NOT_IMPLEMENTED(fill == SkPathFillType::kInverseWinding, false);
    uint8_t buf[8];
    size_t n = skia_rs_pdf_dev_append_clip_op_for_fill_type_buf(static_cast<uint32_t>(fill), buf, sizeof(buf));
    if (w && n > 0) w->write(buf, n);
}

void append_clip(const SkClipStack& cs, const SkIRect& bounds, SkWStream* w) {
    SkRect outset = SkRect::Make(bounds.makeOutset(1, 1));
    constexpr size_t kStackElems = 16;
    SkiaRsPdfDevClipRectElement stackElems[kStackElems];
    size_t elemCount = 0;
    std::vector<SkiaRsPdfDevClipRectElement> heapElems;
    bool useHeap = false;
    bool hasReplace = false;
    SkClipStack::Iter iter(cs, SkClipStack::Iter::kBottom_IterStart);
    while (const SkClipStack::Element* el = iter.next()) {
        SkiaRsPdfDevClipRectElement out{};
        auto ty = el->getDeviceSpaceType();
        if (ty == SkClipStack::Element::DeviceSpaceType::kEmpty) out.elem_type = 0;
        else if (ty == SkClipStack::Element::DeviceSpaceType::kRect) {
            out.elem_type = 1; SkRect r = el->getDeviceSpaceRect();
            out.left = r.fLeft; out.top = r.fTop; out.right = r.fRight; out.bottom = r.fBottom;
        } else out.elem_type = 2;
        out.is_replace_op = el->isReplaceOp();
        out.is_intersect_op = (el->getOp() == SkClipOp::kIntersect);
        hasReplace |= out.is_replace_op;
        if (!useHeap) {
            if (elemCount < kStackElems) {
                stackElems[elemCount++] = out;
            } else {
                heapElems.assign(stackElems, stackElems + elemCount);
                heapElems.push_back(out);
                useHeap = true;
            }
        } else {
            heapElems.push_back(out);
        }
    }
    const SkiaRsPdfDevClipRectElement* elemPtr = useHeap ? heapElems.data() : stackElems;
    const size_t totalElems = useHeap ? heapElems.size() : elemCount;
    Rect clipRect{};
    if (skia_rs_pdf_dev_is_simple_rect_clip(elemPtr, totalElems, to_dev_rect(outset), &clipRect)) {
        uint8_t buf[256];
        size_t n = skia_rs_pdf_dev_append_rect_clip_buf(clipRect, buf, sizeof(buf));
        if (w && n > 0) w->write(buf, n);
        return;
    }
    if (hasReplace) {
        if (auto p = Op(SkClipStack_AsPath(cs), SkPath::Rect(outset), kIntersect_SkPathOp)) append_clip_path(*p, w);
        return;
    }
    constexpr SkRect kHuge{-30000, -30000, 30000, 30000};
    SkClipStack::Iter it2(cs, SkClipStack::Iter::kBottom_IterStart);
    SkRect cur = outset;
    while (const SkClipStack::Element* el = it2.next()) {
        SkPath opPath = el->asDeviceSpacePath();
        SkPathOp op = (el->getOp() == SkClipOp::kDifference) ? kDifference_SkPathOp : kIntersect_SkPathOp;
        if (op == kDifference_SkPathOp || opPath.isInverseFillType() || !kHuge.contains(opPath.getBounds())) {
            if (auto res = Op(SkPath::Rect(cur), opPath, op)) opPath = *res;
        }
        append_clip_path(opPath, w);
        if (!cur.intersect(opPath.getBounds())) return;
    }
}

}  // namespace

SkPDFGraphicStackState::SkPDFGraphicStackState() : fRust(skia_rs_pdf_dev_stack_new()) {}
SkPDFGraphicStackState::~SkPDFGraphicStackState() { skia_rs_pdf_dev_stack_free(fRust); }
void SkPDFGraphicStackState::reset(SkDynamicMemoryWStream* s) {
    fContentStream = s;
    skia_rs_pdf_dev_stack_reset(fRust);
}
void SkPDFGraphicStackState::update(const SkClipStack* cs, const SkIRect& bounds, const Entry& e) {
    uint32_t genID = cs ? cs->getTopmostGenID() : SkClipStack::kWideOpenGenID;
    float m9[9]; e.fMatrix.get9(m9);
    uint8_t buf[512];
    bool needsEmit = false;
    size_t n = skia_rs_pdf_dev_stack_update(
            fRust, genID, m9, e.fColor.fR, e.fColor.fG, e.fColor.fB, e.fColor.fA,
            e.fTextScaleX, e.fShaderIndex, e.fGraphicStateIndex, buf, sizeof(buf), &needsEmit);
    if (fContentStream && n > 0) fContentStream->write(buf, n);
    if (needsEmit) {
        SkASSERT(cs);
        append_clip(*cs, bounds, fContentStream);
        size_t n2 = skia_rs_pdf_dev_stack_update_matrix_and_state_buf(
                fRust, m9, e.fClipStackGenID, e.fColor.fR, e.fColor.fG, e.fColor.fB, e.fColor.fA,
                e.fTextScaleX, e.fShaderIndex, e.fGraphicStateIndex, buf, sizeof(buf));
        if (fContentStream && n2 > 0) fContentStream->write(buf, n2);
    }
}
void SkPDFGraphicStackState::drainStack() {
    if (fContentStream) {
        uint8_t buf[8];
        size_t n = skia_rs_pdf_dev_stack_drain_buf(fRust, buf, sizeof(buf));
        if (n > 0) fContentStream->write(buf, n);
    }
}

// ============================================================================
// 3. SkPDFFormXObject & 4. SkPDFBitmap (direct zlib compression in Rust)
// ============================================================================

SkPDFIndirectReference SkPDFMakeFormXObject(SkPDFDocument* doc, std::unique_ptr<SkStreamAsset> content,
                                            SkPDFParentTreeKey spk, std::unique_ptr<SkPDFArray> mediaBox,
                                            std::unique_ptr<SkPDFObject> resourceDict,
                                            const SkMatrix& invXform, const char* cs) {
    float m9[9]; invXform.get9(m9);
    sk_sp<SkData> boxD = object_to_data(mediaBox.get()), resD = object_to_data(resourceDict.get());
    SkiaRsPdfDevBytes dict = skia_rs_pdf_dev_form_xobject_dict(
            m9, boxD->bytes(), boxD->size(), resD->bytes(), resD->size(), spk ? spk.fValue : -1, cs);
    SkPDFIndirectReference xo = emit_stream_with_raw_dict(doc, dict, std::move(content));
    if (spk) doc->setContentStreamRefForStructParentsKey(spk, xo);
    return xo;
}

namespace {

int32_t write_icc_profile_ref(SkPDFDocument* doc, sk_sp<const SkData>&& icc, int ch) {
    static SkMutex mtx;
    SkAutoMutexExclusive lock(mtx);
    if (auto* ref = doc->fICCProfileMap.find({icc, ch})) return ref->fValue;
    auto d = SkPDFMakeDict();
    d->insertInt("N", ch);
    SkPDFIndirectReference ref = SkPDFStreamOut(std::move(d), SkMemoryStream::Make(icc), doc);
    doc->fICCProfileMap.set({icc, ch}, ref);
    return ref.fValue;
}
bool icc_mismatch(const skcms_ICCProfile* p, int expected) {
    return skia_rs_pdf_dev_bitmap_icc_mismatch(p ? skcms_GetInputChannelCount(p) : -1, expected);
}

size_t do_jpeg(sk_sp<const SkData> data, SkColorSpace* imgCS, SkPDFDocument* doc,
               SkISize size, SkPDFIndirectReference ref) {
    if (!ref) return data->size();
    auto decodeJPEG = doc->metadata().jpegDecoder;
    if (!decodeJPEG) return 0;
    auto codec = decodeJPEG(data);
    if (!codec) return 0;
    SkISize jsz = codec->dimensions();
    const SkEncodedInfo& info = SkCodecPriv::GetEncodedInfo(codec.get());
    int32_t ec = (info.color() == SkEncodedInfo::kYUV_Color) ? 0 : (info.color() == SkEncodedInfo::kGray_Color ? 1 : 2);
    int32_t ch = 0;
    if (!skia_rs_pdf_dev_bitmap_classify_jpeg(jsz.width(), jsz.height(), size.width(), size.height(),
                                              ec, kTopLeft_SkEncodedOrigin == codec->getOrigin(), &ch)) return 0;
    int32_t iccRef = -1;
    if (auto encIcc = info.profileData(); encIcc && !icc_mismatch(info.profile(), ch)) {
        iccRef = write_icc_profile_ref(doc, std::move(encIcc), ch);
    } else if (auto* cIcc = codec->getICCProfile(); cIcc && !icc_mismatch(cIcc, ch)) {
        iccRef = write_icc_profile_ref(doc, SkWriteICCProfile(cIcc, ""), ch);
    } else if (imgCS) {
        skcms_ICCProfile p; imgCS->toProfile(&p);
        if (!icc_mismatch(&p, ch)) iccRef = write_icc_profile_ref(doc, SkWriteICCProfile(&p, ""), ch);
    }
    SkiaRsPdfDevBytes dict = skia_rs_pdf_dev_bitmap_jpeg_dict(jsz.width(), jsz.height(), ch == 3, iccRef, data->size());
    doc->emitPrebuiltStream(dict.ptr, dict.len, data->bytes(), data->size(), ref);
    skia_rs_pdf_dev_bytes_free(dict);
    return data->size();
}

size_t serialize_image(const SkImage* img, int q, SkPDFDocument* doc, SkPDFIndirectReference ref) {
    SkISize dims = img->dimensions();
    if (auto data = img->refEncodedData()) { if (size_t sz = do_jpeg(std::move(data), img->colorSpace(), doc, dims, ref)) return sz; }
    SkBitmap bm;
    SkPixmap pm;
    bool opaque = false;
    bool opaqueKnown = false;
    {
        const int w = img->width(), h = img->height();
        const size_t nPx = static_cast<size_t>(std::max(0, w)) * static_cast<size_t>(std::max(0, h));
        SkImageInfo targetInfo;
        switch (img->colorType()) {
            case kAlpha_8_SkColorType: targetInfo = SkImageInfo::MakeA8(w, h); break;
            case kGray_8_SkColorType:  targetInfo = SkImageInfo::Make(w, h, kGray_8_SkColorType, kOpaque_SkAlphaType); break;
            default: targetInfo = SkImageInfo::Make(w, h, kBGRA_8888_SkColorType, kUnpremul_SkAlphaType, img->refColorSpace()); break;
        }
        SkPixmap peeked;
        bool usedPeek = false;
        if (img->peekPixels(&peeked) && peeked.addr() != nullptr &&
            peeked.width() == w && peeked.height() == h &&
            peeked.rowBytes() == peeked.info().minRowBytes()) {
            const SkColorType pct = peeked.colorType();
            const SkAlphaType pat = peeked.alphaType();
            if (peeked.info() == targetInfo) {
                pm = peeked;
                usedPeek = true;
            } else if (pct == kBGRA_8888_SkColorType || pct == kRGBA_8888_SkColorType ||
                       pct == kRGB_888x_SkColorType || pct == kBGR_888x_SkColorType) {
                if (pat == kOpaque_SkAlphaType) {
                    pm = peeked;
                    opaque = true;
                    opaqueKnown = true;
                    usedPeek = true;
                } else if (pat == kUnpremul_SkAlphaType) {
                    pm = peeked;
                    opaque = skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
                            static_cast<const uint8_t*>(peeked.addr()), nPx);
                    opaqueKnown = true;
                    usedPeek = true;
                } else if (pat == kPremul_SkAlphaType) {
                    if (skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
                                static_cast<const uint8_t*>(peeked.addr()), nPx)) {
                        pm = peeked;
                        opaque = true;
                        opaqueKnown = true;
                        usedPeek = true;
                    } else {
                        bm.allocPixels(targetInfo);
                        bool readOk = img->readPixels(nullptr, bm.pixmap(), 0, 0);
                        if (!readOk) bm.eraseColor(SkColorSetARGB(0xFF, 0, 0, 0));
                        pm = bm.pixmap();
                        opaque = !readOk;
                        opaqueKnown = true;
                        usedPeek = true;
                    }
                }
            }
        }
        if (!usedPeek) {
            bm.allocPixels(targetInfo);
            if (!img->readPixels(nullptr, bm.pixmap(), 0, 0)) bm.eraseColor(SkColorSetARGB(0xFF, 0, 0, 0));
            pm = bm.pixmap();
        }
    }
    const int w = pm.width(), h = pm.height();
    const int32_t ck = (pm.colorType() == kAlpha_8_SkColorType) ? 0
                     : (pm.colorType() == kGray_8_SkColorType)  ? 1
                     : (pm.colorType() == kRGBA_8888_SkColorType || pm.colorType() == kRGB_888x_SkColorType) ? 3
                     : 2;
    if (!opaqueKnown) {
        if (pm.isOpaque()) {
            opaque = true;
        } else if (ck == 2 || ck == 3) {
            opaque = skia_rs_pdf_dev_bitmap_is_all_opaque_u32(
                    static_cast<const uint8_t*>(pm.addr()),
                    static_cast<size_t>(std::max(0, w)) * static_cast<size_t>(std::max(0, h)));
        } else {
            opaque = pm.computeIsOpaque();
        }
    }
    if (doc->metadata().jpegEncoder && q <= 100 && opaque) {
        SkDynamicMemoryWStream s;
        if (doc->metadata().jpegEncoder(&s, pm, q)) {
            if (size_t sz = do_jpeg(s.detachAsData(), pm.colorSpace(), doc, dims, ref)) return sz;
        }
    }
    const int ch = (ck == 2 || ck == 3) ? 3 : 1;
    int iccRef = -1;
    if (pm.colorSpace()) {
        skcms_ICCProfile icc; pm.colorSpace()->toProfile(&icc);
        if (!icc_mismatch(&icc, ch)) iccRef = write_icc_profile_ref(doc, SkWriteICCProfile(&icc, ""), ch);
    }
    const int compLevel = SkToInt(doc->metadata().fCompressionLevel);
    const uint8_t* px = static_cast<const uint8_t*>(pm.addr());
    const SkPDFIndirectReference smaskRef = (!opaque && ref) ? doc->reserveRef() : SkPDFIndirectReference();

    SkDynamicMemoryWStream mainBuf;
    SkiaRsPdfDevBytes mainDict{};
    const size_t mainLen = skia_rs_pdf_dev_bitmap_encode_main_stream(
            ck, px, w, h, opaque, compLevel, iccRef, smaskRef ? smaskRef.fValue : -1,
            ref ? &dev_wstream_write_cb : nullptr, ref ? &mainBuf : nullptr,
            ref ? &mainDict : nullptr);
    if (opaque) {
        bm.reset();
        px = nullptr;
    }
    if (ref) {
        emit_dynamic_stream(doc, mainDict.ptr, mainDict.len, &mainBuf, ref);
        skia_rs_pdf_dev_bytes_free(mainDict);
    }
    size_t total = mainLen;
    if (!opaque) {
        SkDynamicMemoryWStream alphaBuf;
        SkiaRsPdfDevBytes alphaDict{};
        const size_t alphaLen = skia_rs_pdf_dev_bitmap_encode_alpha_stream(
                ck, px, w, h, compLevel,
                smaskRef ? &dev_wstream_write_cb : nullptr, smaskRef ? &alphaBuf : nullptr,
                smaskRef ? &alphaDict : nullptr);
        bm.reset();
        px = nullptr;
        if (smaskRef) {
            emit_dynamic_stream(doc, alphaDict.ptr, alphaDict.len, &alphaBuf, smaskRef);
            skia_rs_pdf_dev_bytes_free(alphaDict);
        }
        total += alphaLen;
    }
    return total;
}

}  // namespace

size_t SkPDFSerializeImageSize(const SkImage* img, SkPDFDocument* doc, int q) {
    return serialize_image(img, q, doc, SkPDFIndirectReference());
}
SkPDFIndirectReference SkPDFSerializeImage(const SkImage* img, SkPDFDocument* doc, int q) {
    SkPDFIndirectReference ref = doc->reserveRef();
    if (SkFunctionalExecutor* ex = doc->executor()) {
        SkRef(img); doc->incrementJobCount();
        ex->add([img, q, doc, ref]() { serialize_image(img, q, doc, ref); SkSafeUnref(img); doc->signalJobComplete(); });
        return ref;
    }
    serialize_image(img, q, doc, ref);
    return ref;
}

// ============================================================================
// 5. SkPDFGradientShader (100% Rust) & 6. SkPDFShader
// ============================================================================

SkPDFIndirectReference SkPDFGradientShader::Make(SkPDFDocument* doc, SkShader* shader,
                                                 const SkMatrix& canvasTransform, const SkIRect& bbox) {
    static_assert(sizeof(SkColor4f) == 4 * sizeof(float));
    SkShaderBase::GradientInfo info{};
    auto type = as_SB(shader)->asGradient(&info);
    if (type == SkShaderBase::GradientType::kNone || info.fColorCount <= 0) return {};
    std::vector<SkColor4f> colors(info.fColorCount);
    std::vector<SkScalar> stops(info.fColorCount);
    info.fColors = colors.data(); info.fColorOffsets = stops.data();
    as_SB(shader)->asGradient(&info);
    float pts4[4] = {info.fPoint[0].fX, info.fPoint[0].fY, info.fPoint[1].fX, info.fPoint[1].fY};
    float cm9[9], sm9[9]; canvasTransform.get9(cm9); SkPDFUtils::GetShaderLocalMatrix(shader).get9(sm9);
    int32_t bb4[4] = {bbox.fLeft, bbox.fTop, bbox.fRight, bbox.fBottom};
    return SkPDFIndirectReference{skia_rs_pdf_doc_make_gradient_shader(
            doc->rustDoc(), static_cast<int32_t>(type), reinterpret_cast<const float*>(colors.data()),
            stops.data(), colors.size(), pts4, info.fRadius, static_cast<int32_t>(info.fTileMode),
            info.fPremulInterp, cm9, sm9, bb4, shader->isOpaque(),
            doc->metadata().fRasterizeAlphaGradientsForPrinting, &doc_emit_raw_new_cb, &doc_emit_stream_cb, doc)};
}

namespace {

SkMatrix scale_translate(SkScalar sx, SkScalar sy, SkScalar tx, SkScalar ty) {
    SkMatrix m; m.setScaleTranslate(sx, sy, tx, ty); return m;
}
void draw_with_matrix(SkCanvas* c, const SkImage* img, const SkMatrix& m, SkColor4f color) {
    SkAutoCanvasRestore acr(c, true); c->concat(m); SkPaint p(color);
    c->drawImage(img, 0, 0, SkSamplingOptions(), &p);
}
void fill_corner(SkCanvas* c, float l, float t, float r, float b, const SkBitmap& bm, int x, int y, float a) {
    SkRect rect{l, t, r, b};
    if (!rect.isEmpty()) {
        SkColor4f col = SkColor4f::FromColor(bm.getColor(x, y));
        c->drawRect(rect, SkPaint(SkColor4f{col.fR, col.fG, col.fB, a * col.fA}));
    }
}

SkPDFIndirectReference make_image_shader(SkPDFDocument* doc, SkMatrix finalMatrix, SkTileMode tmX,
                                         SkTileMode tmY, SkRect bBox, const SkImage* image, SkColor4f paintColor) {
    SkRect db = bBox;
    if (!SkPDFUtils::InverseTransformBBox(finalMatrix, &db)) return {};
    const ImageShaderLayout lo = skia_rs_pdf_dev_shader_image_layout(
            to_dev_rect(db), image->width(), image->height(), static_cast<int32_t>(tmX), static_cast<int32_t>(tmY));
    db = from_dev_rect(lo.device_bounds);
    auto dev = sk_make_sp<SkPDFDevice>(SkISize{lo.pattern_device_w, lo.pattern_device_h}, doc);
    SkCanvas canvas(dev);
    SkScalar w = SkIntToScalar(image->width()), h = SkIntToScalar(image->height());
    canvas.translate(lo.canvas_translate_x, lo.canvas_translate_y);
    finalMatrix.preTranslate(lo.pre_translate_x, lo.pre_translate_y);

    { SkPaint p(paintColor); canvas.drawImage(image, 0, 0, SkSamplingOptions(), &p); }
    if (tmX == SkTileMode::kMirror) draw_with_matrix(&canvas, image, scale_translate(-1, 1, 2 * w, 0), paintColor);
    if (tmY == SkTileMode::kMirror) draw_with_matrix(&canvas, image, scale_translate(1, -1, 0, 2 * h), paintColor);
    if (tmX == SkTileMode::kMirror && tmY == SkTileMode::kMirror) draw_with_matrix(&canvas, image, scale_translate(-1, -1, 2 * w, 2 * h), paintColor);

    SkBitmap bm;
    if ((tmX == SkTileMode::kClamp || tmY == SkTileMode::kClamp) && !SkPDFUtils::ToBitmap(image, &bm)) {
        bm.allocN32Pixels(image->width(), image->height()); bm.eraseColor(0);
    }
    if (tmX == SkTileMode::kClamp && tmY == SkTileMode::kClamp) {
        fill_corner(&canvas, db.left(), db.top(), 0, 0, bm, 0, 0, paintColor.fA);
        fill_corner(&canvas, w, db.top(), db.right(), 0, bm, bm.width() - 1, 0, paintColor.fA);
        fill_corner(&canvas, w, h, db.right(), db.bottom(), bm, bm.width() - 1, bm.height() - 1, paintColor.fA);
        fill_corner(&canvas, db.left(), h, 0, db.bottom(), bm, 0, bm.height() - 1, paintColor.fA);
    }
    auto draw_edge = [&](const SkIRect& sub, SkMatrix m, bool mx, bool my) {
        SkBitmap edge; SkAssertResult(bm.extractSubset(&edge, sub));
        sk_sp<SkImage> img = edge.asImage();
        draw_with_matrix(&canvas, img.get(), m, paintColor);
        if (my) { m.postScale(1, -1); m.postTranslate(0, 2 * h); draw_with_matrix(&canvas, img.get(), m, paintColor); }
        if (mx) { m.postScale(-1, 1); m.postTranslate(2 * w, 0); draw_with_matrix(&canvas, img.get(), m, paintColor); }
    };
    if (tmX == SkTileMode::kClamp) {
        if (db.left() < 0) draw_edge(SkIRect::MakeXYWH(0, 0, 1, bm.height()), scale_translate(-db.left(), 1, db.left(), 0), false, tmY == SkTileMode::kMirror);
        if (db.right() > w) draw_edge(SkIRect::MakeXYWH(bm.width() - 1, 0, 1, bm.height()), scale_translate(db.right() - w, 1, w, 0), false, tmY == SkTileMode::kMirror);
    }
    if (tmY == SkTileMode::kClamp) {
        if (db.top() < 0) draw_edge(SkIRect::MakeXYWH(0, 0, bm.width(), 1), scale_translate(1, -db.top(), 0, db.top()), tmX == SkTileMode::kMirror, false);
        if (db.bottom() > h) draw_edge(SkIRect::MakeXYWH(0, bm.height() - 1, bm.width(), 1), scale_translate(1, db.bottom() - h, 0, h), tmX == SkTileMode::kMirror, false);
    }
    float fm9[9]; finalMatrix.get9(fm9);
    sk_sp<SkData> resD = object_to_data(dev->makeResourceDict().get());
    SkiaRsPdfDevBytes dict = skia_rs_pdf_dev_tiling_pattern_dict(
            lo.pattern_bbox, lo.tile_x, lo.tile_y, resD->bytes(), resD->size(), fm9);
    return emit_stream_with_raw_dict(doc, dict, dev->content());
}

SkPDFIndirectReference make_fallback_shader(SkPDFDocument* doc, SkShader* shader, const SkMatrix& ct,
                                            const SkIRect& bbox, SkColor4f color) {
    SkRect sr = SkRect::Make(bbox);
    if (!SkPDFUtils::InverseTransformBBox(ct, &sr)) return {};
    const FallbackShaderParams p = skia_rs_pdf_dev_shader_fallback_params(bbox.width(), bbox.height(), to_dev_rect(sr));
    auto surf = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(p.width, p.height));
    SkCanvas* c = surf->getCanvas(); c->clear(SK_ColorTRANSPARENT);
    SkPaint paint(color); paint.setShader(sk_ref_sp(shader));
    c->scale(p.scale_x, p.scale_y); c->translate(-p.translate_x, -p.translate_y); c->drawPaint(paint);
    auto xf = SkMatrix::Translate(p.translate_x, p.translate_y); xf.preScale(p.inv_scale_x, p.inv_scale_y);
    sk_sp<SkImage> img = surf->makeImageSnapshot();
    return make_image_shader(doc, SkMatrix::Concat(ct, xf), SkTileMode::kClamp, SkTileMode::kClamp,
                             SkRect::Make(bbox), img.get(), color);
}

}  // namespace

SkPDFIndirectReference SkPDFMakeShader(SkPDFDocument* doc, SkShader* shader, const SkMatrix& ct,
                                       const SkIRect& bbox, SkColor4f paintColor) {
    if (as_SB(shader)->asGradient() != SkShaderBase::GradientType::kNone) {
        if (auto g = SkPDFGradientShader::Make(doc, shader, ct, bbox)) return g;
    }
    if (bbox.isEmpty()) return {};
    bool alphaOnly = false;
    if (SkImage* img = shader->isAImage(nullptr, (SkTileMode*)nullptr)) alphaOnly = img->isAlphaOnly();
    float in[4] = {paintColor.fR, paintColor.fG, paintColor.fB, paintColor.fA}, out[4];
    skia_rs_pdf_dev_shader_adjust_color(alphaOnly, in, out);
    paintColor = {out[0], out[1], out[2], out[3]};
    SkMatrix sm; SkTileMode tms[2];
    if (SkImage* skimg = shader->isAImage(&sm, tms)) {
        SkMatrix fm = SkMatrix::Concat(ct, sm);
        SkPDFImageShaderKey key = {fm, bbox, SkBitmapKeyFromImage(skimg), {tms[0], tms[1]}, paintColor};
        if (auto* ptr = doc->fImageShaderMap.find(key)) return *ptr;
        SkPDFIndirectReference ref = make_image_shader(doc, fm, tms[0], tms[1], SkRect::Make(bbox), skimg, paintColor);
        doc->fImageShaderMap.set(std::move(key), ref);
        return ref;
    }
    return make_fallback_shader(doc, shader, ct, bbox, paintColor);
}

// ============================================================================
// 7. SkPDFDevice
// ============================================================================

SkPDFDevice::MarkedContentManager::MarkedContentManager(SkPDFDocument* doc, SkDynamicMemoryWStream* out)
        : fDoc(doc), fOut(out), fCurrentMarksElemId(0), fNextMarksElemId(0) {}
SkPDFDevice::MarkedContentManager::~MarkedContentManager() { SkASSERT(!this->hasActiveMark()); }
void SkPDFDevice::MarkedContentManager::setNextMarksElemId(int id) { fNextMarksElemId = id; }
int SkPDFDevice::MarkedContentManager::elemId() const { return fNextMarksElemId; }
bool SkPDFDevice::MarkedContentManager::hasActiveMark() const { return bool(fCurrentlyActiveMark); }
void SkPDFDevice::MarkedContentManager::accumulate(const SkPoint& p) { fCurrentlyActiveMark.accumulate(p); }

void SkPDFDevice::MarkedContentManager::beginMark() {
    if (fNextMarksElemId == fCurrentMarksElemId) return;
    if (fCurrentMarksElemId) {
        write_and_free(fOut, skia_rs_pdf_dev_emit_mark_end());
        fCurrentlyActiveMark = {}; fCurrentMarksElemId = 0;
    }
    if (!fNextMarksElemId) return;
    fCurrentlyActiveMark = fDoc->createMarkForElemId(fNextMarksElemId, fStructParentsKey);
    if (fCurrentlyActiveMark) {
        SkString st = fCurrentlyActiveMark.structType();
        write_and_free(fOut, skia_rs_pdf_dev_emit_struct_mark_begin(u8_ptr(st.c_str()), st.size(), fCurrentlyActiveMark.mcid()));
        fCurrentMarksElemId = fCurrentlyActiveMark.elemId();
    } else if (fDoc->hasCurrentPage()) {
        bool emitted = false;
        SkiaRsPdfDevBytes b = skia_rs_pdf_dev_emit_artifact_mark_begin(fNextMarksElemId, &emitted);
        if (emitted) { write_and_free(fOut, b); fCurrentMarksElemId = fNextMarksElemId; }
        else skia_rs_pdf_dev_bytes_free(b);
    }
}

namespace {

sk_sp<SkImage> mask_to_greyscale_image(SkMaskBuilder* mask, SkPDFDocument* doc) {
    sk_sp<SkImage> img;
    SkPixmap pm(SkImageInfo::Make(mask->fBounds.width(), mask->fBounds.height(), kGray_8_SkColorType, kOpaque_SkAlphaType),
                mask->fImage, mask->fRowBytes);
    constexpr int q = SK_PDF_MASK_QUALITY;
    if constexpr (q <= 100 && q >= 0) {
        if (doc->metadata().jpegEncoder && doc->metadata().jpegDecoder) {
            SkDynamicMemoryWStream buf;
            if (doc->metadata().jpegEncoder(&buf, pm, q)) {
                img = SkCodecs::DeferredImage(doc->metadata().jpegDecoder(buf.detachAsData()));
                if (img) SkMaskBuilder::FreeImage(mask->image());
            }
        }
    }
    if (!img) img = SkImages::RasterFromPixmap(pm, [](const void* p, void*) { SkMaskBuilder::FreeImage(const_cast<void*>(p)); }, nullptr);
    *mask = SkMaskBuilder();
    return img;
}

sk_sp<SkImage> alpha_image_to_greyscale_image(const SkImage* mask) {
    SkBitmap bm; int w = mask->width(), h = mask->height();
    bm.allocPixels(SkImageInfo::Make(w, h, kGray_8_SkColorType, kOpaque_SkAlphaType));
    if (!mask->readPixels(nullptr, SkImageInfo::MakeA8(w, h), bm.getPixels(), bm.rowBytes(), 0, 0)) return nullptr;
    bm.setImmutable(); return bm.asImage();
}

int add_resource(THashSet<SkPDFIndirectReference>& res, SkPDFIndirectReference ref) { res.add(ref); return ref.fValue; }

void transform_shader(SkPaint* paint, const SkMatrix& ctm) {
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
    SkMatrix lm = SkPDFUtils::GetShaderLocalMatrix(paint->getShader()), inv;
    if (lm.invert(&inv)) paint->setShader(paint->getShader()->makeWithLocalMatrix(SkMatrix::Concat(SkMatrix::Concat(inv, ctm), lm)));
    return;
#endif
    paint->setShader(paint->getShader()->makeWithLocalMatrix(ctm));
}

SkTCopyOnFirstWrite<SkPaint> clean_paint(const SkPaint& src) {
    SkTCopyOnFirstWrite<SkPaint> p(src);
    if (!p->isSrcOver() && SkBlendFastPath::kSrcOver == CheckFastPath(*p, false)) p.writable()->setBlendMode(SkBlendMode::kSrcOver);
    if (p->getColorFilter()) SkPaintPriv::RemoveColorFilter(p.writable(), sk_srgb_singleton());
    return p;
}
void set_style(SkTCopyOnFirstWrite<SkPaint>* p, SkPaint::Style s) { if (p->get()->getStyle() != s) p->writable()->setStyle(s); }

class RustGlyphPositioner {
    SK_ONLY_STACK_ALLOCATABLE;
public:
    RustGlyphPositioner(SkDynamicMemoryWStream* out, SkScalar skewX, SkPoint origin)
            : fH(skia_rs_pdf_dev_glyph_positioner_new(skewX, origin.x(), origin.y(), &dev_wstream_write_cb, out)) {}
    ~RustGlyphPositioner() { flush(); skia_rs_pdf_dev_glyph_positioner_free(fH); }
    void flush() { skia_rs_pdf_dev_glyph_positioner_flush(fH); }
    void setFont(SkPDFFont* f) {
        skia_rs_pdf_dev_glyph_positioner_set_font(
                fH, f->multiByteGlyphs(), f->getType() == SkAdvancedTypefaceMetrics::kOther_Font, f->strike().fPath.fUnitsPerEM);
    }
    void writeGlyph(SkGlyphID g, SkScalar adv, SkPoint xy) {
        skia_rs_pdf_dev_glyph_positioner_write_glyph(fH, g, adv, xy.x(), xy.y());
    }
private:
    SkiaRsPdfDevGlyphPositioner* fH;
};

}  // namespace

class ScopedContentEntry {
    SK_ONLY_STACK_ALLOCATABLE;
public:
    ScopedContentEntry(SkPDFDevice* dev, const SkClipStack* cs, const SkMatrix& m, const SkPaint& p, SkScalar ts = 0)
            : fDevice(dev), fBlendMode(SkBlendMode::kSrcOver), fClipStack(cs) {
        if (m.hasPerspective()) return;
        fBlendMode = p.getBlendMode_or(SkBlendMode::kSrcOver);
        fStream = fDevice->setUpContentEntry(cs, m, p, ts, &fDstXObj);
    }
    ScopedContentEntry(SkPDFDevice* dev, const SkPaint& p, SkScalar ts = 0)
            : ScopedContentEntry(dev, &dev->cs(), dev->localToDevice(), p, ts) {}
    ~ScopedContentEntry() {
        if (fStream) fDevice->finishContentEntry(fClipStack, fBlendMode, fDstXObj, fShape.isEmpty() ? nullptr : &fShape);
    }
    explicit operator bool() const { return fStream != nullptr; }
    SkDynamicMemoryWStream* stream() { return fStream; }
    bool needShape() { return skia_rs_pdf_dev_scoped_need_shape(static_cast<int32_t>(fBlendMode)); }
    bool needSource() { return skia_rs_pdf_dev_scoped_need_source(static_cast<int32_t>(fBlendMode)); }
    void setShape(const SkPath& s) { fShape = s; }
private:
    SkPDFDevice* fDevice = nullptr;
    SkDynamicMemoryWStream* fStream = nullptr;
    SkBlendMode fBlendMode;
    SkPDFIndirectReference fDstXObj;
    SkPath fShape;
    const SkClipStack* fClipStack;
};

sk_sp<SkDevice> SkPDFDevice::createDevice(const CreateInfo& ci, const SkPaint* lp) {
    if ((lp && (lp->getImageFilter() || lp->getColorFilter())) || (ci.fInfo.colorSpace() && !ci.fInfo.colorSpace()->isSRGB())) {
        return SkBitmapDevice::Create(ci.fInfo, SkSurfaceProps());
    }
    return sk_make_sp<SkPDFDevice>(ci.fInfo.dimensions(), fDocument);
}
SkPDFDevice::SkPDFDevice(SkISize pageSize, SkPDFDocument* doc, const SkMatrix& transform)
        : SkClipStackDevice(SkImageInfo::MakeUnknown(pageSize.width(), pageSize.height()),
                            SkSurfaceProps(SkSurfaceProps::kPreservesTransparentDraws_Flag, kUnknown_SkPixelGeometry))
        , fInitialTransform(transform), fMarkManager(doc, &fContent), fDocument(doc) {}
SkPDFDevice::~SkPDFDevice() = default;
sk_sp<SkPDFDevice> SkPDFDevice::makeCongruentDevice() { return sk_make_sp<SkPDFDevice>(this->size(), fDocument); }
sk_sp<SkSurface> SkPDFDevice::makeSurface(const SkImageInfo& info, const SkSurfaceProps& props) { return SkSurfaces::Raster(info, &props); }
void SkPDFDevice::reset() {
    fGraphicStateResources.reset(); fXObjectResources.reset(); fShaderResources.reset(); fFontResources.reset();
    fMarkManager.reset(); fContent.reset(); fActiveStackState.reset();
}

void SkPDFDevice::drawAnnotation(const SkRect& rect, const char key[], SkData* value) {
    if (!value || !fDocument->hasCurrentPage()) return;
    SkMatrix px = this->deviceToGlobal().asM33(); px.postConcat(fDocument->currentPageTransform());
    if (rect.isEmpty()) {
        if (!strcmp(key, SkPDFGetElemIdKey())) {
            int id; if (value->size() == sizeof(id)) { memcpy(&id, value->data(), sizeof(id)); fMarkManager.setNextMarksElemId(id); }
        } else if (!strcmp(SkAnnotationKeys::Define_Named_Dest_Key(), key)) {
            SkPoint p = px.mapPoint(this->localToDevice().mapPoint({rect.x(), rect.y()}));
            skia_rs_pdf_doc_add_named_dest(fDocument->rustDoc(), value->bytes(), value->size(), p.x(), p.y(), fDocument->currentPage().fValue);
        }
        return;
    }
    SkPath path = SkPath::Rect(rect).makeTransform(this->localToDevice());
    if (auto res = Op(SkClipStack_AsPath(this->cs()), path, kIntersect_SkPathOp)) path = *res;
    SkRect tr = px.mapRect(path.getBounds());
    if (tr.isEmpty()) return;
    int32_t kind = !strcmp(SkAnnotationKeys::URL_Key(), key) ? 1 : (!strcmp(SkAnnotationKeys::Link_Named_Dest_Key(), key) ? 2 : 0);
    if (kind != 0) skia_rs_pdf_doc_add_page_link(fDocument->rustDoc(), kind, value->bytes(), value->size(),
                                                 tr.fLeft, tr.fTop, tr.fRight, tr.fBottom, fMarkManager.elemId());
}

void SkPDFDevice::drawPaint(const SkPaint& srcPaint) {
    if (this->hasEmptyClip()) return;
    SkRect bbox = this->cs().bounds(this->bounds()); bbox.roundOut(&bbox);
    SkPaint p = srcPaint; p.setStyle(SkPaint::kFill_Style);
    if (p.getShader()) p.setShader(p.getShader()->makeWithLocalMatrix(this->localToDevice()));
    this->internalDrawPath(this->cs(), SkMatrix::I(), SkPath::Rect(bbox), p);
}

void SkPDFDevice::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> pts, const SkPaint& srcPaint) {
    if (this->hasEmptyClip() || pts.empty()) return;
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(srcPaint));
    if (SkCanvas::kPoints_PointMode != mode) set_style(&paint, SkPaint::kStroke_Style);
    if (paint->getPathEffect() || this->localToDevice().hasPerspective()) {
        SkIRect b = this->devClipBounds(); SkRasterClip rc(b); skcpu::Draw draw;
        draw.fDst = SkPixmap(SkImageInfo::MakeUnknown(b.right(), b.bottom()), nullptr, 0);
        draw.fCTM = &this->localToDevice(); draw.fRC = &rc;
        draw.drawPoints(mode, pts, *paint, this); return;
    }
    if (mode == SkCanvas::kPoints_PointMode && paint->getStrokeCap() != SkPaint::kRound_Cap) {
        if (paint->getStrokeWidth()) {
            set_style(&paint, SkPaint::kFill_Style);
            float h = paint->getStrokeWidth() / 2.f;
            for (auto&& pt : pts) { SkRect r = SkRect::MakeXYWH(pt.fX, pt.fY, 0, 0); r.inset(-h, -h); this->drawRect(r, *paint); }
            return;
        }
        paint.writable()->setStrokeCap(SkPaint::kRound_Cap);
    }
    ScopedContentEntry content(this, *paint);
    if (!content) return;
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark()) {
        SkMatrix px = this->deviceToGlobal().asM33(); px.postConcat(fDocument->currentPageTransform()); px.preConcat(this->localToDevice());
        for (auto&& pt : pts) fMarkManager.accumulate(px.mapPoint(pt));
    }
    static_assert(sizeof(SkPoint) == 2 * sizeof(float));
    skia_rs_pdf_dev_emit_points(
            static_cast<int32_t>(mode), reinterpret_cast<const float*>(pts.data()), pts.size(),
            &dev_wstream_write_cb, content.stream());
}

void SkPDFDevice::drawRect(const SkRect& rect, const SkPaint& p) { SkRect r = rect; r.sort(); this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::Rect(r), p); }
void SkPDFDevice::drawRRect(const SkRRect& rr, const SkPaint& p) { this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::RRect(rr), p); }
void SkPDFDevice::drawOval(const SkRect& oval, const SkPaint& p) { this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::Oval(oval), p); }
void SkPDFDevice::drawPath(const SkPath& path, const SkPaint& p) { this->internalDrawPath(this->cs(), this->localToDevice(), path, p); }
void SkPDFDevice::setGraphicState(SkPDFIndirectReference gs, SkDynamicMemoryWStream* c) { SkPDFUtils::ApplyGraphicState(add_resource(fGraphicStateResources, gs), c); }
void SkPDFDevice::clearMaskOnGraphicState(SkDynamicMemoryWStream* c) {
    this->setGraphicState(SkPDFIndirectReference{skia_rs_pdf_doc_get_no_smask_gs(fDocument->rustDoc(), &doc_emit_raw_new_cb, fDocument)}, c);
}

void SkPDFDevice::internalDrawPathWithFilter(const SkClipStack& cs, const SkMatrix& ctm,
                                             const SkPath& origPath, const SkPaint& origPaint) {
    SkPathBuilder builder; SkTCopyOnFirstWrite<SkPaint> paint(origPaint);
    auto initStyle = skpathutils::FillPathWithPaint(origPath, *paint, &builder) ? SkStrokeRec::kFill_InitStyle : SkStrokeRec::kHairline_InitStyle;
    builder.transform(ctm);
    const auto pathRaw = SkPathPriv::Raw(builder, SkResolveConvexity::kYes);
    if (!pathRaw) return;
    SkMaskBuilder srcMask, dstMask;
    if (!skcpu::DrawToMask(*pathRaw, cs.bounds(this->bounds()).roundOut(), paint->getMaskFilter(),
                           &SkMatrix::I(), &srcMask, SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode, initStyle)) return;
    SkAutoMaskFreeImage autoFree(srcMask.image());
    SkIPoint margin;
    if (!as_MFB(paint->getMaskFilter())->filterMask(&dstMask, srcMask, ctm, &margin)) return;
    SkIRect dstBounds = dstMask.fBounds;
    sk_sp<SkImage> mask = mask_to_greyscale_image(&dstMask, fDocument);
    sk_sp<SkPDFDevice> maskDev = this->makeCongruentDevice();
    SkCanvas(maskDev).drawImage(mask, dstBounds.x(), dstBounds.y());
    if (!ctm.isIdentity() && paint->getShader()) transform_shader(paint.writable(), ctm);
    ScopedContentEntry content(this, &cs, SkMatrix::I(), *paint);
    if (!content) return;
    this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(
            maskDev->makeFormXObjectFromDevice(dstBounds, true), false, SkPDFGraphicState::kLuminosity_SMaskMode, fDocument), content.stream());
    SkPDFUtils::AppendRectangle(SkRect::Make(dstBounds), content.stream());
    SkPDFUtils::PaintPath(SkPaint::kFill_Style, pathRaw->fillType(), content.stream());
    this->clearMaskOnGraphicState(content.stream());
}

void SkPDFDevice::internalDrawPath(const SkClipStack& cs, const SkMatrix& ctm,
                                   const SkPath& origPath, const SkPaint& srcPaint) {
    if (cs.isEmpty(this->bounds())) return;
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(srcPaint));
    if (paint->getMaskFilter()) { this->internalDrawPathWithFilter(cs, ctm, origPath, *paint); return; }
    SkPath path = origPath; SkMatrix matrix = ctm;
    if (paint->getPathEffect()) {
        SkPathBuilder b;
        if (skpathutils::FillPathWithPaint(path, *paint, &b)) set_style(&paint, SkPaint::kFill_Style);
        else { set_style(&paint, SkPaint::kStroke_Style); if (paint->getStrokeWidth() != 0) paint.writable()->setStrokeWidth(0); }
        path = b.detach(); paint.writable()->setPathEffect(nullptr);
    }
    if (this->handleInversePath(path, *paint)) return;
    if (matrix.getType() & SkMatrix::kPerspective_Mask) {
        path = path.makeTransform(matrix);
        if (paint->getShader()) transform_shader(paint.writable(), matrix);
        matrix = SkMatrix::I();
    }
    ScopedContentEntry content(this, &cs, matrix, *paint);
    if (!content) return;
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark()) {
        SkMatrix px = this->deviceToGlobal().asM33(); px.postConcat(fDocument->currentPageTransform()); px.preConcat(matrix);
        SkRect pb = path.computeTightBounds(); px.mapRect(&pb);
        fMarkManager.accumulate({pb.fLeft, pb.fBottom});
    }
    SkScalar tol = skia_rs_pdf_dev_path_tolerance(matrix.mapRadius(1.0f));
    bool discVerbs = paint->getStyle() == SkPaint::kFill_Style ||
                     (paint->getStrokeCap() != SkPaint::kRound_Cap && paint->getStrokeCap() != SkPaint::kSquare_Cap);
    using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
    if (SkPDFUtils::EmitPath(path, EmptyPath::Discard, discVerbs ? EmptyVerb::Discard : EmptyVerb::Preserve,
                             paint->getStyle() == SkPaint::kFill_Style ? EmptyArea::Discard : EmptyArea::Preserve, content.stream(), tol)) {
        SkPDFUtils::PaintPath(paint->getStyle(), path.getFillType(), content.stream());
    }
}

void SkPDFDevice::drawImageRect(const SkImage* img, const SkRect* src, const SkRect& dst,
                                const SkSamplingOptions& s, const SkPaint& p, SkCanvas::SrcRectConstraint) {
    this->internalDrawImageRect(SkKeyedImage(sk_ref_sp(const_cast<SkImage*>(img))), src, dst, s, p, this->localToDevice());
}
void SkPDFDevice::drawSprite(const SkBitmap& bm, int x, int y, const SkPaint& p) {
    this->internalDrawImageRect(SkKeyedImage(bm), nullptr, SkRect::MakeXYWH(x, y, bm.width(), bm.height()), SkSamplingOptions(), p, SkMatrix::I());
}

void SkPDFDevice::drawGlyphRunAsPath(const sktext::GlyphRun& run, SkPoint offset, const SkPaint& runPaint) {
    struct Rec { SkPathBuilder b; SkPoint off; const SkPoint* pos; } rec{{}, offset, run.positions().data()};
    run.font().getPaths(run.glyphsIDs(), [](const SkPath* path, const SkMatrix& mx, void* ctx) {
        auto* r = static_cast<Rec*>(ctx);
        if (path) { SkMatrix m = mx; m.postTranslate(r->pos->fX + r->off.fX, r->pos->fY + r->off.fY); r->b.addPath(*path, m); }
        r->pos += 1;
    }, &rec);
    this->internalDrawPath(this->cs(), this->localToDevice(), rec.b.detach(), runPaint);
    SkFont tf = run.font(); tf.setEmbolden(false);
    sktext::GlyphRun tmp(run, tf);
    SkPaint tr; tr.setColor(SK_ColorTRANSPARENT);
    if (this->localToDevice().hasPerspective()) { SkAutoDeviceTransformRestore adr(this, SkM44()); this->internalDrawGlyphRun(tmp, offset, tr); }
    else this->internalDrawGlyphRun(tmp, offset, tr);
}

void SkPDFDevice::internalDrawGlyphRun(const sktext::GlyphRun& run, SkPoint offset, const SkPaint& runPaint) {
    const SkGlyphID* gids = run.glyphsIDs().data();
    uint32_t gCount = SkToU32(run.glyphsIDs().size());
    const SkFont& rf = run.font();
    if (!gCount || !gids || rf.getSize() <= 0 || this->hasEmptyClip()) return;
    if (this->localToDevice().hasPerspective() || runPaint.getMaskFilter()) { this->drawGlyphRunAsPath(run, offset, runPaint); return; }
    sk_sp<SkPDFStrike> ps = SkPDFStrike::Make(fDocument, rf, runPaint);
    if (!ps) return;
    const SkTypeface& tf = ps->fPath.fStrikeSpec.typeface();
    const SkAdvancedTypefaceMetrics* m = SkPDFFont::GetMetrics(tf, fDocument);
    if (!m) return;
    const auto& g2u = SkPDFFont::GetUnicodeMap(tf, fDocument);
    auto& g2uEx = SkPDFFont::GetUnicodeMapEx(tf, fDocument);
    auto initType = SkPDFFont::FontType(*ps, *m);
    SkClusterator clusterator(run);

    SkScalar tSz = rf.getSize(), advScale = tSz * rf.getScaleX() / ps->fPath.fUnitsPerEM;
    SkScalar sy = tSz / ps->fPath.fUnitsPerEM, sx = advScale + rf.getSkewX() * sy;
    SkRect cb = this->cs().bounds(this->bounds());

    SkPaint fp(runPaint);
    if (fp.getStrokeWidth() > 0) fp.setStroke(false);
    fp.setPathEffect(nullptr); fp.setMaskFilter(nullptr);
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(fp));
    ScopedContentEntry content(this, *paint, rf.getScaleX());
    if (!content) return;
    SkDynamicMemoryWStream* out = content.stream();
    SkMatrix px = this->deviceToGlobal().asM33(); px.postConcat(fDocument->currentPageTransform());

    fMarkManager.beginMark();
    if (!run.text().empty()) fDocument->addStructElemTitle(fMarkManager.elemId(), run.text());
    out->writeText("BT\n"); SK_AT_SCOPE_EXIT(out->writeText("ET\n"));
    if (clusterator.reversedChars()) out->writeText("/ReversedChars BMC\n");
    SK_AT_SCOPE_EXIT(if (clusterator.reversedChars()) out->writeText("EMC\n"));

    RustGlyphPositioner gp(out, rf.getSkewX(), offset);
    SkPDFFont* font = nullptr;
    SkBulkGlyphMetricsAndPaths paths{ps->fPath.fStrikeSpec};
    auto glyphs = paths.glyphs(run.glyphsIDs());
    const int numGlyphs = tf.countGlyphs();

    while (SkClusterator::Cluster c = clusterator.next()) {
        int idx = c.fGlyphIndex, limit = idx + c.fGlyphCount;
        bool actualText = false;
        SK_AT_SCOPE_EXIT(if (actualText) { gp.flush(); out->writeText("EMC\n"); });
        if (c.fUtf8Text) {
            bool toUni = false;
            const char* p = c.fUtf8Text, *end = p + c.fTextByteLength;
            SkUnichar u = SkUTF::NextUTF8(&p, end);
            if (u >= 0 && c.fGlyphCount == 1) {
                SkGlyphID gid = gids[idx]; SkUnichar fu = gid < g2u.size() ? g2u[gid] : 0;
                toUni = (p == end && u == fu);
                if (!toUni && fu <= 0 && c.fTextByteLength < 256) {
                    if (SkString* ex = g2uEx.find(gid)) toUni = ex->equals(c.fUtf8Text, c.fTextByteLength);
                    else { g2uEx.set(gid, SkString(c.fUtf8Text, c.fTextByteLength)); toUni = true; }
                }
            }
            if (!toUni) {
                gp.flush();
                write_and_free(out, skia_rs_pdf_dev_emit_actual_text_begin(u8_ptr(c.fUtf8Text), c.fTextByteLength));
                actualText = true;
            }
        }
        for (; idx < limit; ++idx) {
            SkGlyphID gid = gids[idx];
            if (numGlyphs <= gid) continue;
            SkPoint xy = run.positions()[idx];
            SkRect gb = SkMatrix::Scale(sx, sy).mapRect(glyphs[idx]->rect());
            gb.offset(xy + offset); this->localToDevice().mapRect(&gb);
            if (gb.isEmpty()) {
                if (!skia_rs_pdf_dev_rect_contains_point(cb.fLeft, cb.fTop, cb.fRight, cb.fBottom, gb.x(), gb.y())) continue;
            } else if (!cb.intersects(gb)) continue;
            const SkGlyph* glyph = glyphs[idx];
            if (skia_rs_pdf_dev_needs_new_font(font != nullptr, font ? font->hasGlyph(gid) : false,
                                               initType == SkAdvancedTypefaceMetrics::kOther_Font, glyph->isEmpty(),
                                               glyph->path() && !glyph->pathIsModified(),
                                               font ? (font->getType() == SkAdvancedTypefaceMetrics::kOther_Font) : false)) {
                font = ps->getFontResource(glyph);
                gp.setFont(font);
                uint8_t fsBuf[96];
                size_t fsLen = skia_rs_pdf_dev_emit_font_select_buf(
                        add_resource(fFontResources, font->indirectReference()), tSz, fsBuf, sizeof(fsBuf));
                if (fsLen > 0) out->write(fsBuf, fsLen);
            }
            font->noteGlyphUsage(gid);
            if (fMarkManager.hasActiveMark()) { SkRect pgb = px.mapRect(gb); fMarkManager.accumulate({pgb.fLeft, pgb.fBottom}); }
            gp.writeGlyph(font->glyphToPDFFontEncoding(gid), advScale * glyph->advanceX(), xy);
        }
    }
}

void SkPDFDevice::onDrawGlyphRunList(SkCanvas*, const sktext::GlyphRunList& l, const SkPaint& p) {
    for (const sktext::GlyphRun& r : l) this->internalDrawGlyphRun(r, l.origin(), p);
}
void SkPDFDevice::drawVertices(const SkVertices*, sk_sp<SkBlender>, const SkPaint&, bool) {}
void SkPDFDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {}

void SkPDFDevice::drawFormXObject(SkPDFIndirectReference xo, SkDynamicMemoryWStream* c, SkPath* shape) {
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark() && shape) {
        SkMatrix px = this->deviceToGlobal().asM33(); px.postConcat(fDocument->currentPageTransform());
        SkRect sb = shape->computeTightBounds(); px.mapRect(&sb);
        fMarkManager.accumulate({sb.fLeft, sb.fBottom});
    }
    uint8_t xoBuf[32];
    size_t xoLen = skia_rs_pdf_dev_emit_draw_xobject_buf(add_resource(fXObjectResources, xo), xoBuf, sizeof(xoBuf));
    if (c && xoLen > 0) c->write(xoBuf, xoLen);
}

static std::vector<SkPDFIndirectReference> sort_refs(const THashSet<SkPDFIndirectReference>& src) {
    std::vector<SkPDFIndirectReference> dst; dst.reserve(src.count());
    for (SkPDFIndirectReference r : src) dst.push_back(r);
    std::sort(dst.begin(), dst.end(), [](auto a, auto b) { return a.fValue < b.fValue; });
    return dst;
}
std::unique_ptr<SkPDFObject> SkPDFDevice::makeResourceDict() {
    return SkPDFMakeResourceDict(sort_refs(fGraphicStateResources), sort_refs(fShaderResources),
                                 sort_refs(fXObjectResources), sort_refs(fFontResources));
}

std::unique_ptr<SkStreamAsset> SkPDFDevice::content() {
    if (fActiveStackState.fContentStream) { fActiveStackState.drainStack(); fActiveStackState.reset(); }
    if (fContent.bytesWritten() == 0) return std::make_unique<SkMemoryStream>();
    int elemId = fMarkManager.elemId();
    fMarkManager.setNextMarksElemId(0); fMarkManager.beginMark();
    SkDynamicMemoryWStream buf;
    if (fInitialTransform.getType() != SkMatrix::kIdentity_Mask) SkPDFUtils::AppendTransform(fInitialTransform, &buf);
    if (fNeedsExtraSave) buf.writeText("q\n");
    fContent.writeToAndReset(&buf);
    if (fNeedsExtraSave) buf.writeText("Q\n");
    fNeedsExtraSave = false; fMarkManager.setNextMarksElemId(elemId);
    return buf.detachAsStream();
}

bool SkPDFDevice::handleInversePath(const SkPath& origPath, const SkPaint& srcPaint) {
    if (!origPath.isInverseFillType() || this->hasEmptyClip()) return false;
    SkTCopyOnFirstWrite<SkPaint> paint(srcPaint); SkPath path = origPath;
    if (paint->getStyle() == SkPaint::kStroke_Style || paint->getStyle() == SkPaint::kStrokeAndFill_Style) {
        SkPathBuilder b; bool fill = skpathutils::FillPathWithPaint(origPath, *paint, &b); path = b.detach();
        if (fill) { paint.writable()->setStyle(SkPaint::kFill_Style); paint.writable()->setStrokeWidth(0); }
        else { path.toggleInverseFillType(); this->internalDrawPath(this->cs(), this->localToDevice(), path, *paint); return true; }
    }
    path = path.makeTransform(this->localToDevice());
    auto res = Op(SkPath::Rect(this->cs().bounds(this->bounds())), path, kIntersect_SkPathOp);
    if (!res) return false;
    if (paint->getShader()) paint.writable()->setShader(paint->getShader()->makeWithLocalMatrix(this->localToDevice()));
    this->internalDrawPath(this->cs(), SkMatrix::I(), *res, *paint);
    return true;
}

SkPDFIndirectReference SkPDFDevice::makeFormXObjectFromDevice(SkIRect b, bool alpha) {
    SkPDFIndirectReference xo = SkPDFMakeFormXObject(
            fDocument, this->content(), fMarkManager.structParentsKey(),
            SkPDFMakeArray(b.left(), b.top(), b.right(), b.bottom()),
            this->makeResourceDict(), fInitialTransform.invert().value_or(SkMatrix::I()), alpha ? "DeviceGray" : nullptr);
    this->reset(); return xo;
}
SkPDFIndirectReference SkPDFDevice::makeFormXObjectFromDevice(bool alpha) {
    return this->makeFormXObjectFromDevice({0, 0, this->width(), this->height()}, alpha);
}
void SkPDFDevice::drawFormXObjectWithMask(SkPDFIndirectReference xo, SkPDFIndirectReference sMask,
                                          SkBlendMode mode, bool invertClip) {
    SkPaint p; p.setBlendMode(mode);
    ScopedContentEntry c(this, nullptr, SkMatrix::I(), p);
    if (!c) return;
    this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(sMask, invertClip, SkPDFGraphicState::kAlpha_SMaskMode, fDocument), c.stream());
    this->drawFormXObject(xo, c.stream(), nullptr);
    this->clearMaskOnGraphicState(c.stream());
}

SkDynamicMemoryWStream* SkPDFDevice::setUpContentEntry(const SkClipStack* cs, const SkMatrix& matrix,
                                                       const SkPaint& paint, SkScalar textScale, SkPDFIndirectReference* dst) {
    SkBlendMode mode = paint.getBlendMode_or(SkBlendMode::kSrcOver);
    if (mode == SkBlendMode::kDst) return nullptr;
    bool regular = skia_rs_pdf_dev_treat_as_regular_blend_mode(static_cast<int32_t>(mode));
    if (!regular && mode != SkBlendMode::kDstOver) {
        if (!isContentEmpty()) *dst = this->makeFormXObjectFromDevice();
        else if (mode != SkBlendMode::kSrc && mode != SkBlendMode::kSrcOut) return nullptr;
    }
    if (regular) {
        if (!fActiveStackState.fContentStream) {
            if (fContent.bytesWritten() != 0) { fContent.writeText("Q\nq\n"); fNeedsExtraSave = true; }
            fActiveStackState.reset(&fContent);
        }
    } else {
        fActiveStackState.drainStack(); fActiveStackState.reset(&fContentBuffer);
    }
    SkPDFGraphicStackState::Entry e;
    e.fMatrix = matrix; e.fClipStackGenID = cs ? cs->getTopmostGenID() : SkClipStack::kWideOpenGenID;
    SkColor4f color = paint.getColor4f(); e.fColor = {color.fR, color.fG, color.fB, 1}; e.fShaderIndex = -1;
    if (SkShader* shader = paint.getShader()) {
        if (as_SB(shader)->type() == SkShaderBase::ShaderType::kColor) {
            color = static_cast<SkColorShader*>(shader)->color();
            e.fColor = color.makeOpaque(); color.fA *= paint.getAlphaf();
        } else {
            SkMatrix xf = matrix; xf.postConcat(fInitialTransform);
            SkRect cb = cs ? cs->bounds(this->bounds()) : SkRect::Make(this->bounds()); fInitialTransform.mapRect(&cb);
            auto c = paint.getColor4f();
            if (auto s = SkPDFMakeShader(fDocument, shader, xf, cb.roundOut(), {c.fR, c.fG, c.fB, 1.0f})) {
                e.fShaderIndex = add_resource(fShaderResources, s);
            }
        }
    }
    SkPDFIndirectReference gs = (color == paint.getColor4f()) ? SkPDFGraphicState::GetGraphicStateForPaint(fDocument, paint) : [&] {
        SkPaint np = paint; np.setColor4f(color, nullptr); return SkPDFGraphicState::GetGraphicStateForPaint(fDocument, np);
    }();
    e.fGraphicStateIndex = add_resource(fGraphicStateResources, gs);
    e.fTextScaleX = textScale;
    fActiveStackState.update(cs, this->bounds(), e);
    return fActiveStackState.fContentStream;
}

void SkPDFDevice::finishContentEntry(const SkClipStack* cs, SkBlendMode mode, SkPDFIndirectReference dst, SkPath* shape) {
    if (skia_rs_pdf_dev_treat_as_regular_blend_mode(static_cast<int32_t>(mode))) return;
    fActiveStackState.drainStack(); fActiveStackState.reset();
    if (mode == SkBlendMode::kDstOver) {
        if (fContentBuffer.bytesWritten() != 0) {
            if (fContent.bytesWritten() != 0) { fContentBuffer.writeText("Q\nq\n"); fNeedsExtraSave = true; }
            fContentBuffer.prependToAndReset(&fContent);
        }
        return;
    }
    if (fContentBuffer.bytesWritten() != 0) {
        if (fContent.bytesWritten() != 0) { fContent.writeText("Q\nq\n"); fNeedsExtraSave = true; }
        fContentBuffer.writeToAndReset(&fContent);
    }
    if (!dst) return;
    SkPaint stock;
    CompositePlan plan = skia_rs_pdf_dev_plan_finish_entry(static_cast<int32_t>(mode), this->isContentEmpty(), shape != nullptr);
    SkPDFIndirectReference srcXO = plan.make_src_xobject ? this->makeFormXObjectFromDevice() : SkPDFIndirectReference();
    for (size_t i = 0; i < plan.count; ++i) {
        const auto& st = plan.steps[i];
        SkBlendMode sm = static_cast<SkBlendMode>(st.blend_mode);
        switch (st.kind) {
            case 0: { ScopedContentEntry c(this, nullptr, SkMatrix::I(), stock); if (c) drawFormXObject(dst, c.stream(), nullptr); break; }
            case 1: { ScopedContentEntry c(this, nullptr, SkMatrix::I(), stock); if (c) drawFormXObject(srcXO, c.stream(), nullptr); break; }
            case 2: {
                SkPaint fp; fp.setColor(SK_ColorBLACK); fp.setStyle(SkPaint::kFill_Style);
                SkClipStack empty; SkPDFDevice sd(this->size(), fDocument, fInitialTransform);
                sd.internalDrawPath(cs ? *cs : empty, SkMatrix::I(), *shape, fp);
                drawFormXObjectWithMask(dst, sd.makeFormXObjectFromDevice(), sm, st.invert_clip); break;
            }
            case 3: drawFormXObjectWithMask(dst, srcXO, sm, st.invert_clip); break;
            case 4: drawFormXObjectWithMask(srcXO, dst, sm, st.invert_clip); break;
        }
    }
}

bool SkPDFDevice::isContentEmpty() { return fContent.bytesWritten() == 0 && fContentBuffer.bytesWritten() == 0; }

void SkPDFDevice::internalDrawImageRect(SkKeyedImage imageSubset, const SkRect* src, const SkRect& dst,
                                        const SkSamplingOptions& sampling, const SkPaint& srcPaint, const SkMatrix& ctm) {
    if (this->hasEmptyClip() || !imageSubset) return;
    SkKeyedImage origImg = imageSubset; bool canUseOrig = true, didSubset = false;
    SkIRect bounds = imageSubset.image()->bounds();
    SkRect srcRect = src ? *src : SkRect::Make(bounds);
    SkMatrix xform = SkMatrix::RectToRectOrIdentity(srcRect, dst), origXform = xform;
    if (src && *src != SkRect::Make(bounds)) {
        if (!srcRect.intersect(SkRect::Make(bounds))) return;
        srcRect.roundOut(&bounds); xform.preTranslate(SkIntToScalar(bounds.x()), SkIntToScalar(bounds.y()));
        if (bounds != imageSubset.image()->bounds()) { imageSubset = imageSubset.subset(bounds); didSubset = true; }
        if (!imageSubset) return;
    }
    SkTCopyOnFirstWrite<SkPaint> paint(srcPaint);
    if (!paint->isSrcOver() && imageSubset.image()->isOpaque() && SkBlendFastPath::kSrcOver == CheckFastPath(*paint, false)) {
        paint.writable()->setBlendMode(SkBlendMode::kSrcOver);
    }
    if (imageSubset.image()->isAlphaOnly() && paint->getColorFilter()) {
        auto surf = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(imageSubset.image()->dimensions()));
        SkPaint tp; tp.setShader(sk_ref_sp(paint->getShader())); tp.setColor4f(paint->getColor4f(), nullptr);
        surf->getCanvas()->clear(0); surf->getCanvas()->drawImage(imageSubset.image().get(), 0, 0, sampling, &tp);
        if (paint->getShader()) paint.writable()->setShader(nullptr);
        imageSubset = SkKeyedImage(surf->makeImageSnapshot()); canUseOrig = false;
    }
    if (imageSubset.image()->isAlphaOnly()) {
        sk_sp<SkImage> mask = alpha_image_to_greyscale_image(imageSubset.image().get());
        if (!mask) return;
        sk_sp<SkPDFDevice> maskDev = this->makeCongruentDevice();
        {
            SkCanvas c(maskDev); c.clipRect(this->cs().bounds(this->bounds())); c.concat(ctm);
            if (paint->getMaskFilter()) {
                SkPaint tp; tp.setShader(mask->makeShader(SkSamplingOptions(), xform));
                tp.setMaskFilter(sk_ref_sp(paint->getMaskFilter())); c.drawRect(dst, tp);
            } else {
                if (src && !skia_rs_pdf_dev_is_integral_rect(src->fLeft, src->fTop, src->fRight, src->fBottom)) c.clipRect(dst);
                c.concat(xform); c.drawImage(mask, 0, 0);
            }
        }
        SkIRect mb = maskDev->cs().bounds(maskDev->bounds()).roundOut();
        if (!ctm.isIdentity() && paint->getShader()) transform_shader(paint.writable(), ctm);
        ScopedContentEntry content(this, &this->cs(), SkMatrix::I(), *paint);
        if (!content) return;
        this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(
                maskDev->makeFormXObjectFromDevice(mb, true), false, SkPDFGraphicState::kLuminosity_SMaskMode, fDocument), content.stream());
        SkPDFUtils::AppendRectangle(SkRect::Make(this->size()), content.stream());
        SkPDFUtils::PaintPath(SkPaint::kFill_Style, SkPathFillType::kWinding, content.stream());
        this->clearMaskOnGraphicState(content.stream());
        return;
    }
    if (paint->getMaskFilter()) {
        paint.writable()->setShader(imageSubset.image()->makeShader(SkSamplingOptions(), xform));
        this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::Rect(dst), *paint); return;
    }
    xform.postConcat(ctm); origXform.postConcat(ctm);
    SkMatrix matrix = xform;
    if (xform.hasPerspective()) {
        SkRect ob = SkPath::Rect(SkRect::Make(imageSubset.image()->bounds())).makeTransform(xform).getBounds();
        if (!ob.intersect(SkRect::Make(this->devClipBounds()))) return;
        SkRect pb = fInitialTransform.mapRect(ob);
        SkScalar sx = pb.width() / ob.width(), sy = pb.height() / ob.height();
        auto surf = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(SkSize{pb.width(), pb.height()}.toCeil()));
        if (!surf) return;
        surf->getCanvas()->clear(SK_ColorTRANSPARENT);
        SkMatrix om = xform; om.postTranslate(-ob.fLeft, -ob.fTop); om.postScale(sx, sy);
        surf->getCanvas()->setMatrix(om); surf->getCanvas()->drawImage(imageSubset.image(), 0, 0);
        matrix.setScale(1 / sx, 1 / sy); matrix.postTranslate(ob.fLeft, ob.fTop);
        imageSubset = SkKeyedImage(surf->makeImageSnapshot()); canUseOrig = false;
        if (!imageSubset) return;
    }
    if (SkColorFilter* cf = paint->getColorFilter()) {
        auto surf = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(imageSubset.image()->dimensions()));
        surf->getCanvas()->clear(SK_ColorTRANSPARENT);
        SkPaint p; p.setColorFilter(sk_ref_sp(cf));
        surf->getCanvas()->drawImage(imageSubset.image().get(), 0, 0, SkSamplingOptions(), &p);
        imageSubset = SkKeyedImage(surf->makeImageSnapshot()); canUseOrig = false;
        if (!imageSubset) return;
    }
    bool useCroppedOrig = false;
    if (didSubset && canUseOrig) {
        int q = fDocument->metadata().fEncodingQuality;
        if (SkPDFSerializeImageSize(origImg.image().get(), fDocument, q) <= SkPDFSerializeImageSize(imageSubset.image().get(), fDocument, q)) {
            matrix = origXform; imageSubset = origImg; useCroppedOrig = true;
        }
    }
    SkClipStack::AutoRestore ar(&this->cs(), false);
    if ((src && !skia_rs_pdf_dev_is_integral_rect(src->fLeft, src->fTop, src->fRight, src->fBottom)) || useCroppedOrig) {
        this->cs().save(); this->cs().clipRect(dst, ctm, SkClipOp::kIntersect, true);
    }
    SkIRect sub = imageSubset.image()->bounds();
    SkMatrix scaled; scaled.setScale(1, -1); scaled.postTranslate(0, 1);
    scaled.postScale(SkIntToScalar(sub.width()), SkIntToScalar(sub.height())); scaled.postConcat(matrix);
    ScopedContentEntry content(this, &this->cs(), scaled, *paint);
    if (!content) return;
    SkPath shape = SkPath::Rect(SkRect::Make(sub)).makeTransform(matrix);
    if (content.needShape()) content.setShape(shape);
    if (!content.needSource()) return;
    SkBitmapKey key = imageSubset.key();
    SkPDFIndirectReference* ptr = fDocument->fPDFBitmapMap.find(key);
    SkPDFIndirectReference pdfImg = ptr ? *ptr : SkPDFSerializeImage(imageSubset.image().get(), fDocument, fDocument->metadata().fEncodingQuality);
    if (!ptr) fDocument->fPDFBitmapMap.set(key, pdfImg);
    this->drawFormXObject(pdfImg, content.stream(), &shape);
}

void SkPDFDevice::drawDevice(SkDevice* device, const SkSamplingOptions& s, const SkPaint& p) {
    SkPixmap pm;
    if (device->peekPixels(&pm)) { this->SkClipStackDevice::drawDevice(device, s, p); return; }
    auto* pdfDev = static_cast<SkPDFDevice*>(device);
    if (pdfDev->isContentEmpty()) return;
    SkMatrix m = device->getRelativeTransform(*this).asM33();
    ScopedContentEntry content(this, &this->cs(), m, p);
    if (!content) return;
    SkPath shape = SkPath::Rect(SkRect::Make(device->imageInfo().dimensions())).makeTransform(m);
    if (content.needShape()) content.setShape(shape);
    if (!content.needSource()) return;
    int saved = fMarkManager.elemId();
    if (pdfDev->fMarkManager.structParentsKey()) { fMarkManager.setNextMarksElemId(0); fMarkManager.beginMark(); }
    this->drawFormXObject(pdfDev->makeFormXObjectFromDevice(), content.stream(), &shape);
    fMarkManager.setNextMarksElemId(saved);
}

void SkPDFDevice::drawSpecial(SkSpecialImage* srcImg, const SkMatrix& ctm, const SkSamplingOptions& s,
                              const SkPaint& p, SkCanvas::SrcRectConstraint) {
    if (this->hasEmptyClip()) return;
    SkBitmap bm;
    if (SkSpecialImages::AsBitmap(srcImg, &bm)) {
        this->internalDrawImageRect(SkKeyedImage(bm), nullptr, SkRect::MakeWH(bm.width(), bm.height()), s, p, ctm);
    }
}

// ============================================================================
// 8. SkPDFDocument (Rust-owned PdfDocumentState)
// ============================================================================

const char* SkPDFGetElemIdKey() { return skia_rs_pdf_dev_elem_id_key(); }
template <typename T, typename... Args> static void reset_object(T* dst, Args&&... args) {
    dst->~T(); new (dst) T(std::forward<Args>(args)...);
}

SkPDFDocument::SkPDFDocument(SkWStream* stream, SkPDF::Metadata metadata)
        : SkDocument(stream), fRustDoc(skia_rs_pdf_doc_state_new()), fMetadata(std::move(metadata))
        , fRasterScale(fMetadata.fRasterDPI / SK_ScalarDefaultRasterDPI)
        , fInverseRasterScale(SK_ScalarDefaultRasterDPI / fMetadata.fRasterDPI)
        , fExecutor(fMetadata.fExecutor), fStructTree(fMetadata.fStructureElementTreeRoot, fMetadata.fOutline) {}

SkPDFDocument::~SkPDFDocument() { this->close(); skia_rs_pdf_doc_state_free(fRustDoc); fRustDoc = nullptr; }

SkWStream* SkPDFDocument::beginObject(SkPDFIndirectReference ref) SK_REQUIRES(fMutex) {
    SkWStream* s = this->getStream();
    skia_rs_pdf_doc_mark_start_of_object(fRustDoc, ref.fValue, s->bytesWritten());
    uint8_t buf[24];
    size_t n = skia_rs_pdf_dev_format_begin_obj_buf(ref.fValue, buf, sizeof(buf));
    if (s && n > 0) s->write(buf, n);
    return s;
}
void SkPDFDocument::endObject() SK_REQUIRES(fMutex) {
    size_t len = 0; const uint8_t* ptr = skia_rs_pdf_dev_end_indirect_object(&len);
    this->getStream()->write(ptr, len);
}
SkPDFIndirectReference SkPDFDocument::emit(const SkPDFObject& object, SkPDFIndirectReference ref) {
    SkAutoMutexExclusive lock(fMutex); object.emitObject(this->beginObject(ref)); this->endObject(); return ref;
}
SkPDFIndirectReference SkPDFDocument::emitRaw(const uint8_t* data, size_t len, SkPDFIndirectReference ref) {
    SkAutoMutexExclusive lock(fMutex); SkWStream* s = this->beginObject(ref);
    if (data && len > 0) s->write(data, len);
    this->endObject(); return ref;
}
void SkPDFDocument::emitPrebuiltStream(const uint8_t* d, size_t dl, const uint8_t* p, size_t pl, SkPDFIndirectReference ref) {
    SkAutoMutexExclusive lock(fMutex); SkWStream* s = this->beginObject(ref);
    if (d && dl > 0) s->write(d, dl);
    s->writeText(" stream\n");
    if (p && pl > 0) s->write(p, pl);
    s->writeText("\nendstream");
    this->endObject();
}

SkCanvas* SkPDFDocument::onBeginPage(SkScalar w, SkScalar h) {
    if (!skia_rs_pdf_doc_has_pages(fRustDoc)) {
        {
            SkAutoMutexExclusive lock(fMutex); SkWStream* s = this->getStream();
            skia_rs_pdf_doc_mark_start_of_document(fRustDoc, s->bytesWritten());
            size_t len = 0; const uint8_t* ptr = skia_rs_pdf_dev_header(&len); s->write(ptr, len);
        }
        fInfoDict = this->emit(*SkPDFMetadata::MakeDocumentInformationDict(fMetadata));
        if (fMetadata.fPDFA) { fUUID = SkPDFMetadata::CreateUUID(fMetadata); fXMP = SkPDFMetadata::MakeXMPObject(fMetadata, fUUID, fUUID, this); }
    }
    const PageGeometry g = skia_rs_pdf_dev_page_geometry(w, h, fRasterScale, fInverseRasterScale);
    SkMatrix init; init.setScaleTranslate(g.scale_x, g.scale_y, g.trans_x, g.trans_y);
    fPageDevice = sk_make_sp<SkPDFDevice>(SkISize{g.page_width, g.page_height}, this, init);
    reset_object(&fCanvas, fPageDevice);
    fCanvas.scale(fRasterScale, fRasterScale);
    skia_rs_pdf_doc_push_page_ref(fRustDoc, this->reserveRef().fValue);
    return &fCanvas;
}

void SkPDFDocument::onEndPage() {
    reset_object(&fCanvas);
    SkISize dims = fPageDevice->imageInfo().dimensions();
    auto pageContent = fPageDevice->content();
    sk_sp<SkData> resData = object_to_data(fPageDevice->makeResourceDict().get());
    SkPDFParentTreeKey spk = fPageDevice->structParentsKey();
    if (spk) this->setContentStreamRefForStructParentsKey(spk, SkPDFStructTree::kPageContentStreamRef);
    EndPageCtx epCtx{this, std::move(pageContent)};
    skia_rs_pdf_doc_end_page(
            fRustDoc, dims.width() * fInverseRasterScale, dims.height() * fInverseRasterScale,
            resData->bytes(), resData->size(), nullptr, 0, spk ? spk.fValue : -1,
            &end_page_spk_cb, &end_page_reserve_cb, &end_page_emit_raw_cb, &end_page_emit_stream_cb, &epCtx);
    fPageDevice = nullptr;
}

void SkPDFDocument::onClose(SkWStream*) {
    if (!skia_rs_pdf_doc_has_pages(fRustDoc)) { this->waitForJobs(); return; }
    int32_t catalogRef = skia_rs_pdf_doc_close_emit_catalog(
            fRustDoc, fStructTree.rustTree(), fMetadata.fPDFA, fXMP.fValue, !fMetadata.fTitle.isEmpty(),
            u8_ptr(fMetadata.fLang.c_str()), fMetadata.fLang.size(), &doc_reserve_cb, &doc_emit_raw_cb, &doc_emit_stream_cb, this);
    std::vector<const SkPDFFont*> fonts; fonts.reserve(fStrikes.count());
    fStrikes.foreach([&fonts](sk_sp<SkPDFStrike>* s) { for (const auto& [_, f] : (*s)->fFontMap) fonts.push_back(&f); });
    std::sort(fonts.begin(), fonts.end(), [](const SkPDFFont* u, const SkPDFFont* v) { return u->indirectReference().fValue < v->indirectReference().fValue; });
    for (const SkPDFFont* f : fonts) f->emitSubset(this);
    this->waitForJobs();
    {
        SkAutoMutexExclusive lock(fMutex); SkWStream* s = this->getStream();
        write_and_free(s, skia_rs_pdf_doc_format_footer(fRustDoc, s->bytesWritten(), fInfoDict.fValue, catalogRef, SkUUID() != fUUID, fUUID.fData));
    }
}

void SkPDFDocument::onAbort() { this->waitForJobs(); }
SkPDFIndirectReference SkPDFDocument::getPage(size_t i) const { return SkPDFIndirectReference{skia_rs_pdf_doc_get_page_ref(fRustDoc, i)}; }
SkPDFIndirectReference SkPDFDocument::currentPage() const { return SkPDFIndirectReference{skia_rs_pdf_doc_get_page_ref(fRustDoc, skia_rs_pdf_doc_page_count(fRustDoc) - 1)}; }
size_t SkPDFDocument::currentPageIndex() const { return skia_rs_pdf_doc_current_page_index(fRustDoc); }
size_t SkPDFDocument::pageCount() const { return skia_rs_pdf_doc_page_count(fRustDoc); }
const SkMatrix& SkPDFDocument::currentPageTransform() const { static constexpr const SkMatrix gId; return this->hasCurrentPage() ? fPageDevice->initialTransform() : gId; }
SkPDFStructTree::Mark SkPDFDocument::createMarkForElemId(int id, SkPDFParentTreeKey& k) { return this->hasCurrentPage() ? fStructTree.createMarkForElemId(id, SkToUInt(this->currentPageIndex()), k) : SkPDFStructTree::Mark(); }
void SkPDFDocument::setContentStreamRefForStructParentsKey(SkPDFParentTreeKey k, SkPDFIndirectReference r) { fStructTree.setContentStreamRefForStructParentsKey(k, r); }
void SkPDFDocument::addStructElemTitle(int id, SkSpan<const char> t) { fStructTree.addStructElemTitle(id, t); }
SkPDFParentTreeKey SkPDFDocument::createStructParentKeyForElemId(int id, SkPDFIndirectReference r) { return this->hasCurrentPage() ? fStructTree.createStructParentKeyForElemId(id, SkToUInt(this->currentPageIndex()), r) : SkPDFParentTreeKey(); }
SkString SkPDFDocument::nextFontSubsetTag() { SkString tag(7); skia_rs_pdf_doc_next_font_subset_tag(fRustDoc, reinterpret_cast<uint8_t*>(tag.data())); return tag; }
void SkPDFDocument::incrementJobCount() { fJobCount++; }
void SkPDFDocument::signalJobComplete() { fSemaphore.signal(); }
void SkPDFDocument::waitForJobs() { while (fJobCount > 0) { fSemaphore.wait(); --fJobCount; } }

void SkPDF::SetNodeId(SkCanvas* c, int id) {
    sk_sp<SkData> p = SkData::MakeWithCopy(&id, sizeof(id));
    c->drawAnnotation({0, 0, 0, 0}, SkPDFGetElemIdKey(), p.get());
}

sk_sp<SkDocument> SkPDF::MakeDocument(SkWStream* stream, const SkPDF::Metadata& metadata) {
    SkPDF::Metadata meta = metadata;
    skia_rs_pdf_dev_normalize_metadata(&meta.fRasterDPI, &meta.fEncodingQuality);
#if defined(SK_CODEC_ENCODES_JPEG) && defined(SK_CODEC_DECODES_JPEG) && !defined(SK_DISABLE_LEGACY_PDF_JPEG)
    if (!meta.jpegDecoder) meta.jpegDecoder = SkPDF::JPEG::Decode;
    if (!meta.jpegEncoder) meta.jpegEncoder = SkPDF::JPEG::Encode;
#else
    if ((!meta.jpegDecoder || !meta.jpegEncoder) && !meta.allowNoJpegs) SK_ABORT("Must set both a jpegDecoder and jpegEncoder to create PDFs");
#endif
    return stream ? sk_make_sp<SkPDFDocument>(stream, std::move(meta)) : nullptr;
}

void SkPDF::DateTime::toISO8601(SkString* dst) const {
    if (!dst) return;
    SkiaRsPdfDevBytes b = skia_rs_pdf_dev_format_iso8601(fTimeZoneMinutes, fYear, fMonth, fDayOfWeek, fDay, fHour, fMinute, fSecond);
    if (b.ptr && b.len > 0) dst->set(reinterpret_cast<const char*>(b.ptr), b.len); else dst->reset();
    skia_rs_pdf_dev_bytes_free(b);
}
