/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-pdf-core` (`P5.5.4`):
//   Clusterator, Deflate (direct zlib in Rust), KeyedImage, PDFTypes, PDFUtils,
//   PDFMetadata, PDFResourceDict, PDFTag (Rust-owned StructTree), ToUnicode,
//   SubsetFont (direct hb-subset in Rust), Type1Font, PDFFont.

#include "include/codec/SkCodec.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkExecutor.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkImage.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypeface.h"
#include "include/docs/SkPDFDocument.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTime.h"
#include "src/core/SkTraceEvent.h"
#include "src/image/SkImage_Base.h"
#include "src/pdf/SkClusterator.h"
#include "src/pdf/SkDeflate.h"
#include "src/pdf/SkKeyedImage.h"
#include "src/pdf/SkPDFBitmap.h"
#include "src/pdf/SkPDFDevice.h"
#include "src/pdf/SkPDFDocumentPriv.h"
#include "src/pdf/SkPDFFont.h"
#include "src/pdf/SkPDFFormXObject.h"
#include "src/pdf/SkPDFGlyphUse.h"
#include "src/pdf/SkPDFGraphicState.h"
#include "src/pdf/SkPDFMakeToUnicodeCmap.h"
#include "src/pdf/SkPDFMetadata.h"
#include "src/pdf/SkPDFResourceDict.h"
#include "src/pdf/SkPDFSubsetFont.h"
#include "src/pdf/SkPDFTag.h"
#include "src/pdf/SkPDFType1Font.h"
#include "src/pdf/SkPDFTypes.h"
#include "src/pdf/SkPDFUnion.h"
#include "src/pdf/SkPDFUtils.h"
#include "src/rust_bridge/gen/skia_rs_pdf_core.h"
#include "src/text/GlyphRun.h"

#if defined(SK_BUILD_FOR_WIN)
#include "src/core/SkLeanWindows.h"
#endif

#include <algorithm>
#include <climits>
#include <cstring>
#include <ctime>
#include <vector>

using namespace skia_private;

namespace {

class SkPDFRawObject final : public SkPDFObject {
public:
    explicit SkPDFRawObject(SkiaRsPdfBytes bytes) : fBytes(bytes) {}
    ~SkPDFRawObject() override { skia_rs_pdf_bytes_free(fBytes); }
    void emitObject(SkWStream* s) const override {
        if (fBytes.ptr && fBytes.len > 0) s->write(fBytes.ptr, fBytes.len);
    }
private:
    SkiaRsPdfBytes fBytes;
};

inline void write_and_free(SkWStream* s, SkiaRsPdfBytes b) {
    if (b.ptr && b.len > 0) s->write(b.ptr, b.len);
    skia_rs_pdf_bytes_free(b);
}
inline SkString skstring_and_free(SkiaRsPdfBytes b) {
    SkString out;
    if (b.ptr && b.len > 0) out.set(reinterpret_cast<const char*>(b.ptr), b.len);
    skia_rs_pdf_bytes_free(b);
    return out;
}
inline SkPDFIndirectReference emit_and_free(SkPDFDocument* doc, SkiaRsPdfBytes b, SkPDFIndirectReference r) {
    SkPDFIndirectReference out = doc->emitRaw(b.ptr, b.len, r);
    skia_rs_pdf_bytes_free(b);
    return out;
}
inline SkPDFIndirectReference emit_and_free(SkPDFDocument* doc, SkiaRsPdfBytes b) {
    return emit_and_free(doc, b, doc->reserveRef());
}
inline const uint8_t* u8_ptr(const char* p) { return reinterpret_cast<const uint8_t*>(p); }
inline SkiaRsPdfDateTime to_ffi_date(const SkPDF::DateTime& dt) {
    return {dt.fTimeZoneMinutes, dt.fYear, dt.fMonth, dt.fDayOfWeek, dt.fDay, dt.fHour, dt.fMinute, dt.fSecond};
}
inline SkiaRsPdfMetadataFields to_ffi_metadata(const SkPDF::Metadata& m) {
    return {u8_ptr(m.fTitle.c_str()), m.fTitle.size(), u8_ptr(m.fAuthor.c_str()), m.fAuthor.size(),
            u8_ptr(m.fSubject.c_str()), m.fSubject.size(), u8_ptr(m.fKeywords.c_str()), m.fKeywords.size(),
            u8_ptr(m.fCreator.c_str()), m.fCreator.size(), u8_ptr(m.fProducer.c_str()), m.fProducer.size(),
            to_ffi_date(m.fCreation), to_ffi_date(m.fModified)};
}
inline SkiaRsPdfIRect to_ffi_irect(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkIRect from_ffi_irect(const SkiaRsPdfIRect& r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline SkiaRsPdfBitmapKey to_ffi_key(const SkBitmapKey& k) { return {to_ffi_irect(k.fSubset), k.fID}; }
inline SkBitmapKey from_ffi_key(const SkiaRsPdfBitmapKey& k) { return {from_ffi_irect(k.subset), k.id}; }

}  // namespace

// ============================================================================
// 1. SkClusterator & 2. SkDeflate (direct third_party/zlib inside Rust)
// ============================================================================

SkClusterator::SkClusterator(const sktext::GlyphRun& run)
        : fClusters(run.clusters().data()), fUtf8Text(run.text().data())
        , fGlyphCount(SkToU32(run.glyphsIDs().size())), fTextByteLength(SkToU32(run.text().size()))
        , fReversedChars(fClusters ? skia_rs_pdf_clusterator_is_reversed(fClusters, fGlyphCount) : false) {
    SkASSERT(fClusters ? (fUtf8Text && fTextByteLength > 0 && fGlyphCount > 0)
                       : (!fUtf8Text && fTextByteLength == 0));
}

SkClusterator::Cluster SkClusterator::next() {
    SkiaRsPdfClusterInfo info = skia_rs_pdf_clusterator_next(
            fClusters, fUtf8Text != nullptr, fGlyphCount, fTextByteLength, &fCurrentGlyphIndex);
    if (!info.valid) return {nullptr, 0, 0, 0};
    return {info.has_text ? fUtf8Text + info.text_offset : nullptr,
            info.has_text ? info.text_byte_len : 0, info.glyph_index, info.glyph_count};
}

struct SkDeflateWStream::Impl {
    SkiaRsPdfDeflateStream* fStream = nullptr;
    ~Impl() { skia_rs_pdf_deflate_stream_free(fStream); }
    static void WriteCb(void* ctx, const uint8_t* data, size_t len) { static_cast<SkWStream*>(ctx)->write(data, len); }
};

SkDeflateWStream::SkDeflateWStream(SkWStream* out, int compressionLevel, bool gzip)
        : fImpl(std::make_unique<Impl>()) {
    SkASSERT(compressionLevel != 0);
    fImpl->fStream = skia_rs_pdf_deflate_stream_new(compressionLevel, gzip, out ? &Impl::WriteCb : nullptr, out);
}
SkDeflateWStream::~SkDeflateWStream() { this->finalize(); }
void SkDeflateWStream::finalize() { TRACE_EVENT0("skia", TRACE_FUNC); skia_rs_pdf_deflate_stream_finalize(fImpl->fStream); }
bool SkDeflateWStream::write(const void* data, size_t len) {
    TRACE_EVENT0("skia", TRACE_FUNC);
    return skia_rs_pdf_deflate_stream_write(fImpl->fStream, static_cast<const uint8_t*>(data), len);
}
size_t SkDeflateWStream::bytesWritten() const { return skia_rs_pdf_deflate_stream_bytes_written(fImpl->fStream); }

// ============================================================================
// 3. SkKeyedImage
// ============================================================================

SkBitmapKey SkBitmapKeyFromImage(const SkImage* image) {
    if (!image) return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(false, false, {0, 0, 0, 0}, 0, 0, 0, 0));
    if (const SkBitmap* bm = as_IB(image)->onPeekBitmap()) {
        SkIPoint o = bm->pixelRefOrigin();
        return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(true, true, to_ffi_irect(image->bounds()), o.x(), o.y(), bm->getGenerationID(), 0));
    }
    return from_ffi_key(skia_rs_pdf_bitmap_key_from_image(true, false, to_ffi_irect(image->bounds()), 0, 0, 0, image->uniqueID()));
}

SkKeyedImage::SkKeyedImage(sk_sp<SkImage> i) : fImage(std::move(i)) { fKey = SkBitmapKeyFromImage(fImage.get()); }
SkKeyedImage::SkKeyedImage(const SkBitmap& bm) : fImage(bm.asImage()) {
    if (fImage) fKey = {bm.getSubset(), bm.getGenerationID()};
}
SkKeyedImage SkKeyedImage::subset(SkIRect subset) const {
    SkKeyedImage img;
    SkiaRsPdfIRect inter{};
    SkiaRsPdfBitmapKey newKey{};
    if (fImage && skia_rs_pdf_subset_bitmap_key(to_ffi_key(fKey), to_ffi_irect(fImage->bounds()), to_ffi_irect(subset), &inter, &newKey)) {
        img.fImage = fImage->makeSubset(nullptr, from_ffi_irect(inter), {});
        if (img.fImage) img.fKey = from_ffi_key(newKey);
    }
    return img;
}
sk_sp<SkImage> SkKeyedImage::release() {
    sk_sp<SkImage> img = std::move(fImage);
    fKey = {{0, 0, 0, 0}, 0};
    return img;
}

// ============================================================================
// 4. SkPDFTypes (test-compatible SkPDFUnion/Array/Dict + SkPDFStreamOut)
// ============================================================================

SkPDFUnion::SkPDFUnion(Type t, int32_t v) : fIntValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, bool v) : fBoolValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, SkScalar v) : fScalarValue(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, const char* v) : fStaticString(v), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, SkString v) : fSkString(std::move(v)), fType(t) {}
SkPDFUnion::SkPDFUnion(Type t, PDFObject v) : fObject(std::move(v)), fType(t) {}

SkPDFUnion::~SkPDFUnion() {
    switch (fType) {
        case Type::kNameSkS: case Type::kByteStringSkS: case Type::kTextStringSkS: fSkString.~SkString(); return;
        case Type::kObject: fObject.~PDFObject(); return;
        default: return;
    }
}

SkPDFUnion::SkPDFUnion(SkPDFUnion&& that) : fType(that.fType) {
    SkASSERT(this != &that);
    switch (fType) {
        case Type::kDestroyed: break;
        case Type::kInt: case Type::kColorComponent: case Type::kRef: fIntValue = that.fIntValue; break;
        case Type::kBool: fBoolValue = that.fBoolValue; break;
        case Type::kColorComponentF: case Type::kScalar: fScalarValue = that.fScalarValue; break;
        case Type::kName: case Type::kByteString: case Type::kTextString: fStaticString = that.fStaticString; break;
        case Type::kNameSkS: case Type::kByteStringSkS: case Type::kTextStringSkS: new (&fSkString) SkString(std::move(that.fSkString)); break;
        case Type::kObject: new (&fObject) PDFObject(std::move(that.fObject)); break;
        default: SkDEBUGFAIL("SkPDFUnion::SkPDFUnion with bad type");
    }
    that.fType = Type::kDestroyed;
}

SkPDFUnion& SkPDFUnion::operator=(SkPDFUnion&& that) {
    if (this != &that) { this->~SkPDFUnion(); new (this) SkPDFUnion(std::move(that)); }
    return *this;
}
bool SkPDFUnion::isName() const { return Type::kName == fType || Type::kNameSkS == fType; }

void SkPDFWriteTextString(SkWStream* w, const char* c, size_t len) {
    SkASSERT(len <= 65535);
    bool ok = true;
    SkiaRsPdfBytes b = skia_rs_pdf_write_text_string(u8_ptr(c), len, &ok);
    if (!ok) SkDebugf("Invalid UTF8: %.*s\n", (int)len, c);
    write_and_free(w, b);
}
void SkPDFWriteByteString(SkWStream* w, const char* c, size_t len) {
    SkASSERT(len <= 65535);
    write_and_free(w, skia_rs_pdf_write_byte_string(u8_ptr(c), len));
}

void SkPDFUnion::emitObject(SkWStream* s) const {
    switch (fType) {
        case Type::kInt:             s->writeDecAsText(fIntValue); return;
        case Type::kColorComponent:  SkPDFUtils::AppendColorComponent(SkToU8(fIntValue), s); return;
        case Type::kColorComponentF: SkPDFUtils::AppendColorComponentF(fScalarValue, s); return;
        case Type::kBool:            s->writeText(fBoolValue ? "true" : "false"); return;
        case Type::kScalar:          SkPDFUtils::AppendScalar(fScalarValue, s); return;
        case Type::kName:
            s->writeText("/");
            SkASSERT(skia_rs_pdf_is_valid_name(u8_ptr(fStaticString), strlen(fStaticString)));
            s->writeText(fStaticString); return;
        case Type::kByteString:    SkPDFWriteByteString(s, fStaticString, strlen(fStaticString)); return;
        case Type::kTextString:    SkPDFWriteTextString(s, fStaticString, strlen(fStaticString)); return;
        case Type::kNameSkS:       write_and_free(s, skia_rs_pdf_write_name_escaped(u8_ptr(fSkString.c_str()), strlen(fSkString.c_str()))); return;
        case Type::kByteStringSkS: SkPDFWriteByteString(s, fSkString.c_str(), fSkString.size()); return;
        case Type::kTextStringSkS: SkPDFWriteTextString(s, fSkString.c_str(), fSkString.size()); return;
        case Type::kObject:        fObject->emitObject(s); return;
        case Type::kRef: {
            uint8_t buf[24];
            size_t n = skia_rs_pdf_write_indirect_ref_buf(fIntValue, buf, sizeof(buf));
            if (n > 0) s->write(buf, n);
            return;
        }
        default:                   SkDEBUGFAIL("SkPDFUnion::emitObject with bad type");
    }
}

SkPDFUnion SkPDFUnion::Int(int32_t v) { return {Type::kInt, v}; }
SkPDFUnion SkPDFUnion::ColorComponent(uint8_t v) { return {Type::kColorComponent, SkTo<int32_t>(v)}; }
SkPDFUnion SkPDFUnion::ColorComponentF(float v) { return {Type::kColorComponentF, v}; }
SkPDFUnion SkPDFUnion::Bool(bool v) { return {Type::kBool, v}; }
SkPDFUnion SkPDFUnion::Scalar(SkScalar v) { return {Type::kScalar, v}; }
SkPDFUnion SkPDFUnion::Name(const char* v) { SkASSERT(v && skia_rs_pdf_is_valid_name(u8_ptr(v), strlen(v))); return {Type::kName, v}; }
SkPDFUnion SkPDFUnion::ByteString(const char* v) { SkASSERT(v); return {Type::kByteString, v}; }
SkPDFUnion SkPDFUnion::TextString(const char* v) { SkASSERT(v); return {Type::kTextString, v}; }
SkPDFUnion SkPDFUnion::Name(SkString s) { return {Type::kNameSkS, std::move(s)}; }
SkPDFUnion SkPDFUnion::ByteString(SkString s) { return {Type::kByteStringSkS, std::move(s)}; }
SkPDFUnion SkPDFUnion::TextString(SkString s) { return {Type::kTextStringSkS, std::move(s)}; }
SkPDFUnion SkPDFUnion::Object(std::unique_ptr<SkPDFObject> o) { SkASSERT(o.get()); return {Type::kObject, std::move(o)}; }
SkPDFUnion SkPDFUnion::Ref(SkPDFIndirectReference r) { SkASSERT(r.fValue > 0); return {Type::kRef, SkTo<int32_t>(r.fValue)}; }

SkPDFArray::SkPDFArray() {}
SkPDFArray::~SkPDFArray() {}
size_t SkPDFArray::size() const { return fValues.size(); }
void SkPDFArray::reserve(int n) { fValues.reserve(n); }
void SkPDFArray::emitObject(SkWStream* s) const {
    s->writeText("[");
    for (size_t i = 0; i < fValues.size(); ++i) {
        fValues[i].emitObject(s);
        if (i + 1 < fValues.size()) s->writeText(" ");
    }
    s->writeText("]");
}
void SkPDFOptionalArray::emitObject(SkWStream* s) const {
    if (this->size() == 1) this->values()[0].emitObject(s); else this->SkPDFArray::emitObject(s);
}
void SkPDFArray::append(SkPDFUnion&& v) { fValues.emplace_back(std::move(v)); }
void SkPDFArray::appendInt(int32_t v) { this->append(SkPDFUnion::Int(v)); }
void SkPDFArray::appendColorComponent(uint8_t v) { this->append(SkPDFUnion::ColorComponent(v)); }
void SkPDFArray::appendColorComponentF(float v) { this->append(SkPDFUnion::ColorComponentF(v)); }
void SkPDFArray::appendBool(bool v) { this->append(SkPDFUnion::Bool(v)); }
void SkPDFArray::appendScalar(SkScalar v) { this->append(SkPDFUnion::Scalar(v)); }
void SkPDFArray::appendName(const char n[]) { this->append(SkPDFUnion::Name(SkString(n))); }
void SkPDFArray::appendName(SkString n) { this->append(SkPDFUnion::Name(std::move(n))); }
void SkPDFArray::appendByteString(SkString v) { this->append(SkPDFUnion::ByteString(std::move(v))); }
void SkPDFArray::appendTextString(SkString v) { this->append(SkPDFUnion::TextString(std::move(v))); }
void SkPDFArray::appendByteString(const char v[]) { this->append(SkPDFUnion::ByteString(v)); }
void SkPDFArray::appendTextString(const char v[]) { this->append(SkPDFUnion::TextString(v)); }
void SkPDFArray::appendObject(std::unique_ptr<SkPDFObject>&& o) { this->append(SkPDFUnion::Object(std::move(o))); }
void SkPDFArray::appendRef(SkPDFIndirectReference r) { this->append(SkPDFUnion::Ref(r)); }

SkPDFDict::~SkPDFDict() {}
SkPDFDict::SkPDFDict(const char type[]) { if (type) this->insertName("Type", type); }
void SkPDFDict::emitObject(SkWStream* s) const {
    s->writeText("<<");
    for (size_t i = 0; i < fRecords.size(); ++i) {
        fRecords[i].first.emitObject(s); s->writeText(" "); fRecords[i].second.emitObject(s);
        if (i + 1 < fRecords.size()) s->writeText("\n");
    }
    s->writeText(">>");
}
size_t SkPDFDict::size() const { return fRecords.size(); }
void SkPDFDict::reserve(int n) { fRecords.reserve(n); }
void SkPDFDict::insertRef(const char k[], SkPDFIndirectReference r) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Ref(r)); }
void SkPDFDict::insertRef(SkString k, SkPDFIndirectReference r) { fRecords.emplace_back(SkPDFUnion::Name(std::move(k)), SkPDFUnion::Ref(r)); }
void SkPDFDict::insertObject(const char k[], std::unique_ptr<SkPDFObject>&& o) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Object(std::move(o))); }
void SkPDFDict::insertObject(SkString k, std::unique_ptr<SkPDFObject>&& o) { fRecords.emplace_back(SkPDFUnion::Name(std::move(k)), SkPDFUnion::Object(std::move(o))); }
void SkPDFDict::insertBool(const char k[], bool v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Bool(v)); }
void SkPDFDict::insertInt(const char k[], int32_t v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Int(v)); }
void SkPDFDict::insertInt(const char k[], size_t v) { this->insertInt(k, SkToS32(v)); }
void SkPDFDict::insertColorComponentF(const char k[], SkScalar v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::ColorComponentF(v)); }
void SkPDFDict::insertScalar(const char k[], SkScalar v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Scalar(v)); }
void SkPDFDict::insertName(const char k[], const char v[]) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Name(v)); }
void SkPDFDict::insertName(const char k[], SkString v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::Name(std::move(v))); }
void SkPDFDict::insertByteString(const char k[], const char v[]) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::ByteString(v)); }
void SkPDFDict::insertTextString(const char k[], const char v[]) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::TextString(v)); }
void SkPDFDict::insertByteString(const char k[], SkString v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::ByteString(std::move(v))); }
void SkPDFDict::insertTextString(const char k[], SkString v) { fRecords.emplace_back(SkPDFUnion::Name(k), SkPDFUnion::TextString(std::move(v))); }
void SkPDFDict::insertUnion(const char k[], SkPDFUnion&& v) { fRecords.emplace_back(SkPDFUnion::Name(k), std::move(v)); }

namespace {

class SkPDFStreamObject final : public SkPDFObject {
public:
    SkPDFStreamObject(const uint8_t* dictPtr, size_t dictLen,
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

size_t stream_read_cb(void* ctx, uint8_t* buf, size_t len) {
    return static_cast<SkStreamAsset*>(ctx)->read(buf, len);
}

void wstream_write_cb(void* ctx, const uint8_t* data, size_t len) {
    static_cast<SkWStream*>(ctx)->write(data, len);
}

}  // namespace

static void serialize_raw_stream_owned(const uint8_t* dictPtr, size_t dictLen,
                                       const uint8_t* dataPtr, size_t dataLen,
                                       std::vector<uint8_t>* ownedDict,
                                       std::vector<uint8_t>* ownedData,
                                       bool compress, SkPDFDocument* doc, SkPDFIndirectReference ref) {
    SkDynamicMemoryWStream compressedData;
    SkiaRsPdfBytes finalDict{};
    bool usedComp = skia_rs_pdf_prepare_stream_slice(
            SkToInt(doc->metadata().fCompressionLevel), compress,
            dictPtr, dictLen, dataPtr, dataLen,
            &wstream_write_cb, &compressedData, &finalDict);
    if (ownedDict) {
        ownedDict->clear();
        ownedDict->shrink_to_fit();
    }
    if (usedComp) {
        if (ownedData) {
            ownedData->clear();
            ownedData->shrink_to_fit();
        }
        SkPDFStreamObject obj(finalDict.ptr, finalDict.len, &compressedData, nullptr, 0, nullptr);
        doc->emit(obj, ref);
    } else {
        compressedData.reset();
        SkPDFStreamObject obj(finalDict.ptr, finalDict.len, nullptr, nullptr, dataLen, dataPtr);
        doc->emit(obj, ref);
    }
    skia_rs_pdf_bytes_free(finalDict);
}

SkPDFIndirectReference SkPDFDocument::emitRawStream(const uint8_t* dictData, size_t dictLen,
                                                    const uint8_t* data, size_t len, bool compress) {
    SkPDFIndirectReference ref = this->reserveRef();
    if (SkFunctionalExecutor* ex = this->executor()) {
        auto* dc = new std::vector<uint8_t>(dictLen ? std::vector<uint8_t>(dictData, dictData + dictLen) : std::vector<uint8_t>());
        auto* pc = new std::vector<uint8_t>(len ? std::vector<uint8_t>(data, data + len) : std::vector<uint8_t>());
        this->incrementJobCount();
        ex->add([dc, pc, compress, this, ref]() {
            serialize_raw_stream_owned(dc->data(), dc->size(), pc->data(), pc->size(), dc, pc, compress, this, ref);
            delete dc;
            delete pc;
            this->signalJobComplete();
        });
        return ref;
    }
    serialize_raw_stream_owned(dictData, dictLen, data, len, nullptr, nullptr, compress, this, ref);
    return ref;
}

static void serialize_stream_asset(std::unique_ptr<SkPDFDict> origDict,
                                   std::unique_ptr<SkStreamAsset> stream,
                                   SkPDFSteamCompressionEnabled compress,
                                   SkPDFDocument* doc,
                                   SkPDFIndirectReference ref) {
    SkASSERT(stream && stream->hasLength());
    sk_sp<SkData> dd;
    if (origDict) {
        SkDynamicMemoryWStream dm;
        origDict->emitObject(&dm);
        origDict.reset();
        dd = dm.detachAsData();
    }
    const uint8_t* dictPtr = dd ? dd->bytes() : nullptr;
    const size_t dictLen = dd ? dd->size() : 0;
    const size_t rawLen = stream->getLength();
    const bool comp = compress == SkPDFSteamCompressionEnabled::Yes;
    const int compLevel = SkToInt(doc->metadata().fCompressionLevel);

    SkDynamicMemoryWStream compressedData;
    SkiaRsPdfBytes finalDict{};
    bool usedComp = false;
    const void* base = stream->getMemoryBase();
    if (base) {
        usedComp = skia_rs_pdf_prepare_stream_slice(
                compLevel, comp, dictPtr, dictLen,
                static_cast<const uint8_t*>(base), rawLen,
                &wstream_write_cb, &compressedData, &finalDict);
    } else {
        usedComp = skia_rs_pdf_prepare_stream_chunked(
                compLevel, comp, dictPtr, dictLen, rawLen,
                &stream_read_cb, stream.get(),
                &wstream_write_cb, &compressedData, &finalDict);
    }
    dd.reset();

    if (usedComp) {
        // Release uncompressed SkStreamAsset immediately before acquiring fMutex & emitting.
        stream.reset();
        SkPDFStreamObject obj(finalDict.ptr, finalDict.len, &compressedData, nullptr, 0, nullptr);
        doc->emit(obj, ref);
    } else {
        compressedData.reset();
        if (!base && rawLen > 0) {
            SkAssertResult(stream->rewind());
        }
        SkPDFStreamObject obj(finalDict.ptr, finalDict.len, nullptr,
                              base ? nullptr : stream.get(), rawLen,
                              static_cast<const uint8_t*>(base));
        doc->emit(obj, ref);
        stream.reset();
    }
    skia_rs_pdf_bytes_free(finalDict);
}

SkPDFIndirectReference SkPDFStreamOut(std::unique_ptr<SkPDFDict> dict, std::unique_ptr<SkStreamAsset> content,
                                      SkPDFDocument* doc, SkPDFSteamCompressionEnabled compress) {
    SkPDFIndirectReference ref = doc->reserveRef();
    if (SkFunctionalExecutor* ex = doc->executor()) {
        SkPDFDict* dp = dict.release(); SkStreamAsset* cp = content.release();
        doc->incrementJobCount();
        ex->add([dp, cp, compress, doc, ref]() {
            serialize_stream_asset(std::unique_ptr<SkPDFDict>(dp), std::unique_ptr<SkStreamAsset>(cp),
                                   compress, doc, ref);
            doc->signalJobComplete();
        });
        return ref;
    }
    serialize_stream_asset(std::move(dict), std::move(content), compress, doc, ref);
    return ref;
}

// ============================================================================
// 5. SkPDFUtils
// ============================================================================

void SkPDFUtils::AppendRectangle(const SkRect& r, SkWStream* c) {
    uint8_t buf[256];
    size_t n = skia_rs_pdf_append_rectangle_buf(r.fLeft, r.fTop, r.fRight, r.fBottom, buf, sizeof(buf));
    if (c && n > 0) c->write(buf, n);
}
void SkPDFUtils::PaintPath(SkPaint::Style style, SkPathFillType fill, SkWStream* c) {
    if (style != SkPaint::kStroke_Style) {
        NOT_IMPLEMENTED(fill == SkPathFillType::kInverseEvenOdd, false);
        NOT_IMPLEMENTED(fill == SkPathFillType::kInverseWinding, false);
    }
    uint8_t buf[8];
    size_t n = skia_rs_pdf_paint_path_buf(static_cast<uint32_t>(style), static_cast<uint32_t>(fill), buf, sizeof(buf));
    if (c && n > 0) c->write(buf, n);
}
void SkPDFUtils::ApplyGraphicState(int idx, SkWStream* c) {
    uint8_t buf[32];
    size_t n = skia_rs_pdf_apply_graphic_state_buf(idx, buf, sizeof(buf));
    if (c && n > 0) c->write(buf, n);
}
size_t SkPDFUtils::ColorToDecimalF(float v, char (&r)[kFloatColorDecimalCount + 2]) {
    return skia_rs_pdf_color_to_decimal_f(v, reinterpret_cast<uint8_t*>(r));
}
size_t SkPDFUtils::ColorToDecimal(uint8_t v, char r[5]) {
    return skia_rs_pdf_color_to_decimal(v, reinterpret_cast<uint8_t*>(r));
}
bool SkPDFUtils::InverseTransformBBox(const SkMatrix& m, SkRect* bbox) {
    if (auto inv = m.invert()) { inv->mapRect(bbox); return true; }
    return false;
}
void SkPDFUtils::AppendTransform(const SkMatrix& m, SkWStream* c) {
    SkScalar v[6];
    if (!m.asAffine(v)) SkMatrix::SetAffineIdentity(v);
    uint8_t buf[320];
    size_t n = skia_rs_pdf_append_transform_buf(v, buf, sizeof(buf));
    if (c && n > 0) c->write(buf, n);
}

bool SkPDFUtils::EmitPath(const SkPath& path, EmptyPath emptyPath, EmptyVerb emptyVerb,
                          EmptyArea emptyArea, SkWStream* content, SkScalar tolerance) {
    if (path.isEmpty()) {
        if (emptyPath == EmptyPath::Preserve) { AppendRectangle({0, 0, 0, 0}, content); return true; }
        return false;
    }
    SkRect rect; bool isClosed; SkPathDirection dir;
    if (path.isRect(&rect, &isClosed, &dir) && isClosed &&
        (SkPathDirection::kCW == dir || SkPathFillType::kEvenOdd == path.getFillType())) {
        AppendRectangle(rect, content);
        return true;
    }
    const bool keepEmpty = emptyVerb == EmptyVerb::Preserve;
    constexpr size_t kStackVerbs = 64;
    constexpr size_t kStackPts = 256;
    uint8_t stackVerbs[kStackVerbs];
    float stackPts[kStackPts];
    size_t vLen = 0, pLen = 0;
    std::vector<uint8_t> heapVerbs;
    std::vector<float> heapPts;
    bool useHeapV = false, useHeapP = false;
    auto pushVerb = [&](uint8_t v) {
        if (!useHeapV) {
            if (vLen < kStackVerbs) { stackVerbs[vLen++] = v; return; }
            heapVerbs.reserve(std::max<size_t>(static_cast<size_t>(path.countVerbs()) + 16, vLen * 2));
            heapVerbs.assign(stackVerbs, stackVerbs + vLen);
            useHeapV = true;
        }
        heapVerbs.push_back(v);
    };
    auto pushPts = [&](const SkPoint* p, int n) {
        const size_t need = static_cast<size_t>(n) * 2;
        if (!useHeapP) {
            if (pLen + need <= kStackPts) {
                for (int i = 0; i < n; ++i) { stackPts[pLen++] = p[i].fX; stackPts[pLen++] = p[i].fY; }
                return;
            }
            heapPts.reserve(std::max<size_t>(static_cast<size_t>(path.countPoints()) * 2 + 32, pLen + need));
            heapPts.assign(stackPts, stackPts + pLen);
            useHeapP = true;
        }
        for (int i = 0; i < n; ++i) { heapPts.push_back(p[i].fX); heapPts.push_back(p[i].fY); }
    };
    SkPath::Iter iter(path, false);
    while (auto rec = iter.next()) {
        SkSpan<const SkPoint> a = rec->fPoints;
        switch (rec->fVerb) {
            case SkPathVerb::kMove:  pushVerb(0); pushPts(a.data(), 1); break;
            case SkPathVerb::kLine:  pushVerb(1); pushPts(a.data(), 2); break;
            case SkPathVerb::kQuad:  pushVerb(2); pushPts(a.data(), 3); break;
            case SkPathVerb::kConic:
                if (keepEmpty || !SkPathPriv::AllPointsEq(a)) {
                    SkAutoConicToQuads conv;
                    const SkPoint* qs = conv.computeQuads(a, rec->conicWeight(), tolerance);
                    for (int i = 0; i < conv.countQuads(); ++i) { pushVerb(3); pushPts(&qs[i * 2], 3); }
                }
                break;
            case SkPathVerb::kCubic: pushVerb(4); pushPts(a.data(), 4); break;
            case SkPathVerb::kClose: pushVerb(5); break;
        }
    }
    const uint8_t* vPtr = useHeapV ? heapVerbs.data() : stackVerbs;
    const size_t vCount = useHeapV ? heapVerbs.size() : vLen;
    const float* pPtr = useHeapP ? heapPts.data() : stackPts;
    const size_t pCount = useHeapP ? heapPts.size() : pLen;
    return skia_rs_pdf_emit_path_verbs(
            vPtr, vCount, pPtr, pCount, keepEmpty, emptyArea == EmptyArea::Discard,
            &wstream_write_cb, content);
}

bool SkPDFUtils::ToBitmap(const SkImage* img, SkBitmap* dst) {
    SkASSERT(img && dst);
    SkBitmap bm;
    if (as_IB(img)->getROPixels(nullptr, &bm)) { *dst = std::move(bm); return true; }
    return false;
}

void SkPDFUtils::GetDateTime(SkPDF::DateTime* dt) {
    if (!dt) return;
#if defined(SK_BUILD_FOR_WIN)
    SYSTEMTIME st; GetSystemTime(&st);
    *dt = {0, st.wYear, SkToU8(st.wMonth), SkToU8(st.wDayOfWeek), SkToU8(st.wDay),
           SkToU8(st.wHour), SkToU8(st.wMinute), SkToU8(st.wSecond)};
#else
    time_t mt; time(&mt); struct tm t; gmtime_r(&mt, &t);
    *dt = {0, SkToU16(t.tm_year + 1900), SkToU8(t.tm_mon + 1), SkToU8(t.tm_wday),
           SkToU8(t.tm_mday), SkToU8(t.tm_hour), SkToU8(t.tm_min), SkToU8(t.tm_sec)};
#endif
}

// ============================================================================
// 6. SkPDFMetadata & 7. SkPDFResourceDict
// ============================================================================

std::unique_ptr<SkPDFObject> SkPDFMetadata::MakeDocumentInformationDict(const SkPDF::Metadata& m) {
    SkiaRsPdfMetadataFields f = to_ffi_metadata(m);
    return std::make_unique<SkPDFRawObject>(skia_rs_pdf_make_doc_info_dict(&f));
}
SkUUID SkPDFMetadata::CreateUUID(const SkPDF::Metadata& m) {
    SkPDF::DateTime now; SkPDFUtils::GetDateTime(&now);
    SkiaRsPdfDateTime nowF = to_ffi_date(now);
    SkiaRsPdfMetadataFields f = to_ffi_metadata(m);
    SkUUID uuid;
    skia_rs_pdf_create_uuid(&f, SkTime::GetMSecs(), &nowF, uuid.fData);
    return uuid;
}
SkPDFIndirectReference SkPDFMetadata::MakeXMPObject(const SkPDF::Metadata& m, const SkUUID& doc,
                                                    const SkUUID& inst, SkPDFDocument* docPtr) {
    SkiaRsPdfMetadataFields f = to_ffi_metadata(m);
    SkiaRsPdfBytes xml = skia_rs_pdf_make_xmp_xml(&f, doc.fData, inst.fData);
    static constexpr char kDict[] = "<</Type /Metadata\n/Subtype /XML>>";
    SkPDFIndirectReference ref = docPtr->emitRawStream(u8_ptr(kDict), sizeof(kDict) - 1, xml.ptr, xml.len, false);
    skia_rs_pdf_bytes_free(xml);
    return ref;
}

std::unique_ptr<SkPDFObject> SkPDFMakeResourceDict(
        const std::vector<SkPDFIndirectReference>& gs, const std::vector<SkPDFIndirectReference>& sh,
        const std::vector<SkPDFIndirectReference>& xo, const std::vector<SkPDFIndirectReference>& fn) {
    static_assert(sizeof(SkPDFIndirectReference) == sizeof(int32_t));
    auto raw = [](const std::vector<SkPDFIndirectReference>& v) -> const int32_t* {
        return v.empty() ? nullptr : reinterpret_cast<const int32_t*>(v.data());
    };
    return std::make_unique<SkPDFRawObject>(skia_rs_pdf_make_resource_dict(
            raw(gs), gs.size(), raw(sh), sh.size(), raw(xo), xo.size(), raw(fn), fn.size()));
}

// ============================================================================
// 8. SkPDFTag (Rust-owned StructTree)
// ============================================================================

SkPDF::AttributeList::AttributeList() = default;
SkPDF::AttributeList::~AttributeList() = default;

static SkPDFDict* begin_attr(std::unique_ptr<SkPDFArray>& attrs, const char* owner) {
    if (!attrs) attrs = SkPDFMakeArray();
    auto d = SkPDFMakeDict(); d->insertName("O", owner);
    SkPDFDict* raw = d.get(); attrs->appendObject(std::move(d));
    return raw;
}
void SkPDF::AttributeList::appendInt(const char* o, const char* n, int v) { begin_attr(fAttrs, o)->insertInt(n, v); }
void SkPDF::AttributeList::appendFloat(const char* o, const char* n, float v) { begin_attr(fAttrs, o)->insertScalar(n, v); }
void SkPDF::AttributeList::appendName(const char* o, const char* n, const char* v) { begin_attr(fAttrs, o)->insertName(n, v); }
void SkPDF::AttributeList::appendTextString(const char* o, const char* n, const char* v) { begin_attr(fAttrs, o)->insertTextString(n, v); }
void SkPDF::AttributeList::appendTextString(const char* o, const char* n, SkString v) { begin_attr(fAttrs, o)->insertTextString(n, std::move(v)); }
void SkPDF::AttributeList::appendFloatArray(const char* o, const char* n, SkSpan<const float> v) {
    auto a = SkPDFMakeArray(); for (float e : v) a->appendScalar(e);
    begin_attr(fAttrs, o)->insertObject(n, std::move(a));
}
void SkPDF::AttributeList::appendNodeIdArray(const char* o, const char* n, SkSpan<const int> ids) {
    fElemIds.insert(fElemIds.end(), ids.begin(), ids.end());
    auto a = SkPDFMakeArray();
    for (int id : ids) a->appendByteString(skstring_and_free(skia_rs_pdf_tag_string_from_elem_id(id)));
    begin_attr(fAttrs, o)->insertObject(n, std::move(a));
}

SkPDFStructTree::SkPDFStructTree(SkPDF::StructureElementNode* node, SkPDF::Metadata::Outline outline) {
    if (node) { fRustTree = skia_rs_pdf_tag_tree_new(static_cast<int32_t>(outline)); this->move(*node, false, 0, false); }
}
SkPDFStructTree::~SkPDFStructTree() { skia_rs_pdf_tag_tree_free(fRustTree); }

void SkPDFStructTree::move(SkPDF::StructureElementNode& node, bool hasParent, size_t parentIdx, bool wantTitle) {
    sk_sp<SkData> ad;
    if (node.fAttributes.fAttrs) {
        SkDynamicMemoryWStream mem; node.fAttributes.fAttrs->emitObject(&mem);
        ad = mem.detachAsData(); node.fAttributes.fAttrs.reset();
    }
    bool childWT = false;
    size_t idx = skia_rs_pdf_tag_tree_add_elem(
            fRustTree, hasParent, parentIdx, node.fNodeId,
            u8_ptr(node.fTypeString.c_str()), node.fTypeString.size(),
            u8_ptr(node.fAlt.c_str()), node.fAlt.size(), u8_ptr(node.fLang.c_str()), node.fLang.size(),
            node.fAttributes.fElemIds.empty() ? nullptr : node.fAttributes.fElemIds.data(),
            node.fAttributes.fElemIds.size(), ad ? ad->bytes() : nullptr, ad ? ad->size() : 0, wantTitle, &childWT);
    node.fAttributes.fElemIds.clear(); node.fTypeString.reset(); node.fAlt.reset(); node.fLang.reset();
    for (auto& child : node.fChildVector) this->move(*child, true, idx, childWT);
}

int SkPDFStructTree::Mark::elemId() const { return fTree ? skia_rs_pdf_tag_tree_mark_elem_id(fTree, fElemIdx) : 0; }
SkString SkPDFStructTree::Mark::structType() const {
    SkASSERT(bool(*this)); return skstring_and_free(skia_rs_pdf_tag_tree_mark_struct_type(fTree, fElemIdx));
}
int SkPDFStructTree::Mark::mcid() const { return fTree ? skia_rs_pdf_tag_tree_mark_mcid(fTree, fElemIdx, fMarkIndex) : -1; }
void SkPDFStructTree::Mark::accumulate(SkPoint p) {
    SkASSERT(bool(*this)); skia_rs_pdf_tag_tree_mark_accumulate(fTree, fElemIdx, fMarkIndex, p.x(), p.y());
}
auto SkPDFStructTree::createMarkForElemId(int elemId, unsigned pageIndex, SkPDFParentTreeKey& key) -> Mark {
    if (!fRustTree) return Mark();
    size_t ei = 0, mi = 0; int32_t k = key.fValue;
    if (!skia_rs_pdf_tag_tree_create_mark(fRustTree, elemId, pageIndex, &k, &ei, &mi)) return Mark();
    key.fValue = k; return Mark(fRustTree, ei, mi);
}
void SkPDFStructTree::setContentStreamRefForStructParentsKey(SkPDFParentTreeKey k, SkPDFIndirectReference r) {
    if (fRustTree) skia_rs_pdf_tag_tree_set_content_stream_ref(fRustTree, k.fValue, r.fValue);
}
SkPDFParentTreeKey SkPDFStructTree::createStructParentKeyForElemId(int id, unsigned page, SkPDFIndirectReference r) {
    return fRustTree ? SkPDFParentTreeKey{skia_rs_pdf_tag_tree_create_struct_parent_key(fRustTree, id, page, r.fValue)}
                     : SkPDFParentTreeKey();
}
void SkPDFStructTree::addStructElemTitle(int id, SkSpan<const char> t) {
    if (fRustTree) skia_rs_pdf_tag_tree_add_title(fRustTree, id, u8_ptr(t.data()), t.size());
}

// ============================================================================
// 9. SkPDFMakeToUnicodeCmap & 10. SkPDFSubsetFont (direct hb-subset in Rust)
// ============================================================================

namespace {
bool subset_has_cb(void* ctx, uint16_t gid) { return static_cast<const SkPDFGlyphUse*>(ctx)->has(gid); }

SkiaRsPdfBytes build_cmap_bytes(const SkUnichar* g2u, const THashMap<SkGlyphID, SkString>& ex,
                                const SkPDFGlyphUse* subset, bool multiByte, SkGlyphID first,
                                SkGlyphID last, bool sectionsOnly) {
    std::vector<SkiaRsPdfUnicodeExEntry> exE; exE.reserve(ex.count());
    ex.foreach([&](const SkGlyphID& gid, const SkString& s) { exE.push_back({gid, u8_ptr(s.c_str()), s.size()}); });
    return skia_rs_pdf_make_tounicode_cmap(
            g2u, g2u ? static_cast<size_t>(last) + 1 : 0, exE.empty() ? nullptr : exE.data(), exE.size(),
            subset ? &subset_has_cb : nullptr, const_cast<SkPDFGlyphUse*>(subset), multiByte, first, last, sectionsOnly);
}

const char* typeface_get_table_cb(void* ud, uint32_t tag, uint32_t* outLen,
                                  void** outCtx, SkiaRsPdfDestroyCb* outCb) {
    sk_sp<SkData> data = static_cast<const SkTypeface*>(ud)->copyTableData(tag);
    if (!data) return nullptr;
    SkData* raw = data.release();
    *outLen = SkToU32(raw->size()); *outCtx = raw;
    *outCb = [](void* p) { SkSafeUnref(static_cast<SkData*>(p)); };
    return reinterpret_cast<const char*>(raw->bytes());
}

uint32_t typeface_get_table_tags_cb(void* ud, uint32_t start, uint32_t* count, uint32_t* tags) {
    const auto& tf = *static_cast<const SkTypeface*>(ud);
    int n = tf.countTables();
    if (n <= 0 || static_cast<uint32_t>(n) <= start) { if (count) *count = 0; return 0; }
    if (!count || *count == 0) return static_cast<uint32_t>(n);
    std::vector<SkFontTableTag> all(n);
    if (tf.readTableTags(all) != n) { *count = 0; return 0; }
    *count = std::min(*count, static_cast<uint32_t>(n) - start);
    memcpy(tags, all.data() + start, *count * sizeof(uint32_t));
    return static_cast<uint32_t>(n);
}

sk_sp<SkData> bytes_to_skdata(SkiaRsPdfBytes res) {
    sk_sp<SkData> out = (res.ptr && res.len > 0) ? SkData::MakeWithCopy(res.ptr, res.len) : nullptr;
    skia_rs_pdf_bytes_free(res);
    return out;
}

sk_sp<SkData> subset_from_stream(std::unique_ptr<SkStreamAsset> asset, int idx,
                                 const std::vector<uint16_t>& gids, bool retainZero) {
    if (!asset) return nullptr;
    size_t sz = asset->getLength();
    if (const void* base = asset->getMemoryBase()) {
        return bytes_to_skdata(skia_rs_pdf_subset_font_bytes(
                static_cast<const uint8_t*>(base), sz, static_cast<uint32_t>(idx), gids.data(), gids.size(), retainZero));
    }
    std::vector<uint8_t> buf(sz);
    if (sz > 0) (void)asset->read(buf.data(), sz);
    asset.reset();
    return bytes_to_skdata(skia_rs_pdf_subset_font_bytes(
            buf.data(), buf.size(), static_cast<uint32_t>(idx), gids.data(), gids.size(), retainZero));
}
}  // namespace

void SkPDFAppendCmapSections(const SkUnichar* g2u, const THashMap<SkGlyphID, SkString>& ex,
                             const SkPDFGlyphUse* subset, SkDynamicMemoryWStream* cmap,
                             bool multiByte, SkGlyphID first, SkGlyphID last) {
    write_and_free(cmap, build_cmap_bytes(g2u, ex, subset, multiByte, first, last, true));
}
std::unique_ptr<SkStreamAsset> SkPDFMakeToUnicodeCmap(const SkUnichar* g2u, const THashMap<SkGlyphID, SkString>& ex,
                                                      const SkPDFGlyphUse* subset, bool multiByte,
                                                      SkGlyphID first, SkGlyphID last) {
    SkDynamicMemoryWStream cmap;
    write_and_free(&cmap, build_cmap_bytes(g2u, ex, subset, multiByte, first, last, false));
    return cmap.detachAsStream();
}

bool SkPDFCanSubsetTableBasedFonts() { return skia_rs_pdf_can_subset_table_based(); }

sk_sp<SkData> SkPDFSubsetFont(const SkTypeface& tf, const SkPDFGlyphUse& usage) {
    std::vector<uint16_t> gids;
    usage.getSetValues([&](unsigned g) { gids.push_back(SkToU16(g)); });
    bool rz = usage.has(0);
    int idx = 0;
    if (!SkPDFCanSubsetTableBasedFonts()) return subset_from_stream(tf.openStream(&idx), idx, gids, rz);
    if (auto a = tf.openExistingStream(&idx); a && a->getMemoryBase()) {
        if (auto res = subset_from_stream(std::move(a), idx, gids, rz)) return res;
    }
    return bytes_to_skdata(skia_rs_pdf_subset_font_tables(
            const_cast<SkTypeface*>(&tf), &typeface_get_table_cb, &typeface_get_table_tags_cb,
            static_cast<uint32_t>(idx), gids.data(), gids.size(), rz));
}

// ============================================================================
// 11. SkPDFType1Font & 12. SkPDFFont
// ============================================================================

namespace {

SkiaRsPdfBytes serialize_descriptor_bytes(const SkAdvancedTypefaceMetrics* info, uint16_t em,
                                          int16_t defW, uint8_t kind, int32_t ref) {
    if (!info) return skia_rs_pdf_font_serialize_descriptor(false, nullptr, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, em, defW, 0, -1);
    return skia_rs_pdf_font_serialize_descriptor(
            true, u8_ptr(info->fPostScriptName.c_str()), info->fPostScriptName.size(),
            static_cast<uint32_t>(info->fStyle), info->fAscent, info->fDescent, info->fStemV,
            info->fCapHeight, info->fItalicAngle, info->fBBox.left(), info->fBBox.top(),
            info->fBBox.right(), info->fBBox.bottom(), em, defW, kind, ref);
}

SkPDFIndirectReference type1_font_descriptor(SkPDFDocument* doc, const SkPDFStrikeSpec& spec) {
    const SkTypeface& tf = spec.fStrikeSpec.typeface();
    if (auto* ptr = doc->fFontDescriptors.find(tf.uniqueID())) return *ptr;
    const SkAdvancedTypefaceMetrics* info = SkPDFFont::GetMetrics(tf, doc);
    int32_t fileRef = -1;
    if (info && skia_rs_pdf_font_can_embed(static_cast<uint8_t>(info->fFlags))) {
        int ttc; std::unique_ptr<SkStreamAsset> raw = tf.openStream(&ttc);
        if (size_t sz = raw ? raw->getLength() : 0; sz > 0) {
            SkiaRsPdfType1Converted c{};
            if (const void* base = raw->getMemoryBase()) {
                c = skia_rs_pdf_convert_type1_font_stream(static_cast<const uint8_t*>(base), sz);
                raw.reset();
            } else {
                std::vector<uint8_t> src(sz); (void)raw->read(src.data(), sz);
                raw.reset();
                c = skia_rs_pdf_convert_type1_font_stream(src.data(), sz);
            }
            if (c.ok) {
                SkString ds = SkStringPrintf("<</Length1 %zu\n/Length2 %zu\n/Length3 %zu>>", c.header_len, c.data_len, c.trailer_len);
                fileRef = doc->emitRawStream(u8_ptr(ds.c_str()), ds.size(), c.data.ptr, c.data.len, true).fValue;
            }
            skia_rs_pdf_bytes_free(c.data);
        }
    }
    SkPDFIndirectReference ref = emit_and_free(
            doc, serialize_descriptor_bytes(info, SkToU16(SkScalarRoundToInt(spec.fUnitsPerEM)), 0, fileRef >= 0 ? 1 : 0, fileRef));
    doc->fFontDescriptors.set(tf.uniqueID(), ref);
    return ref;
}

bool scale_paint(SkPaint& p, SkScalar s) {
    if (auto* mfb = as_MFB(p.getMaskFilter())) {
        SkMaskFilterBase::BlurRec r;
        if (!mfb->asABlur(&r)) return false;
        p.setMaskFilter(SkMaskFilter::MakeBlur(r.fStyle, r.fSigma * s, true));
    }
    if (auto* peb = as_PEB(p.getPathEffect())) {
        auto d = peb->asADash(); if (!d) return false;
        AutoSTArray<4, SkScalar> dst(d->fIntervals.size());
        for (size_t i = 0; i < d->fIntervals.size(); ++i) dst[i] = d->fIntervals[i] * s;
        p.setPathEffect(SkDashPathEffect::Make(dst, d->fPhase * s));
    }
    if (p.getStyle() != SkPaint::kFill_Style && p.getStrokeWidth() > 0) p.setStrokeWidth(p.getStrokeWidth() * s);
    return true;
}

struct ImageAndOffset { sk_sp<SkImage> fImage; SkIPoint fOffset; };

ImageAndOffset to_image(SkGlyphID gid, SkBulkGlyphMetricsAndImages* smallGlyphs) {
    SkMask mask = smallGlyphs->glyph(SkPackedGlyphID{gid})->mask();
    if (!mask.fImage) return {nullptr, {0, 0}};
    SkIRect b = mask.fBounds;
    switch (mask.fFormat) {
        case SkMask::kBW_Format: {
            SkBitmap bm;
            bm.allocPixels(SkImageInfo::Make(b.size(), kGray_8_SkColorType, kUnknown_SkAlphaType));
            if (bm.width() > 0 && bm.height() > 0) {
                if (bm.rowBytes() == static_cast<size_t>(bm.width())) {
                    skia_rs_pdf_expand_bw_mask_to_gray8(mask.fImage, bm.width(), bm.height(), mask.fRowBytes, static_cast<uint8_t*>(bm.getPixels()));
                } else {
                    std::vector<uint8_t> tmp(static_cast<size_t>(bm.width()) * bm.height());
                    skia_rs_pdf_expand_bw_mask_to_gray8(mask.fImage, bm.width(), bm.height(), mask.fRowBytes, tmp.data());
                    for (int y = 0; y < bm.height(); ++y) memcpy(bm.getAddr8(0, y), tmp.data() + static_cast<size_t>(y) * bm.width(), bm.width());
                }
            }
            bm.setImmutable();
            return {bm.asImage(), {b.x(), b.y()}};
        }
        case SkMask::kA8_Format: case SkMask::k3D_Format:
            return {SkImages::RasterFromData(SkImageInfo::Make(b.size(), kGray_8_SkColorType, kUnknown_SkAlphaType),
                                             SkData::MakeWithCopy(mask.fImage, mask.computeImageSize()), mask.fRowBytes), {b.x(), b.y()}};
        case SkMask::kARGB32_Format:
            return {SkImages::RasterFromData(SkImageInfo::MakeN32Premul(b.size()),
                                             SkData::MakeWithCopy(mask.fImage, mask.computeTotalImageSize()), mask.fRowBytes), {b.x(), b.y()}};
        default: SkASSERT(false); return {nullptr, {0, 0}};
    }
}

void emit_subset_type0(const SkPDFFont& font, SkPDFDocument* doc) {
    const SkTypeface& tf = font.strike().fPath.fStrikeSpec.typeface();
    const SkAdvancedTypefaceMetrics* mp = SkPDFFont::GetMetrics(tf, doc);
    if (!mp) return;
    const SkAdvancedTypefaceMetrics& m = *mp;
    auto type = font.getType();
    uint16_t em = SkToU16(SkScalarRoundToInt(font.strike().fPath.fUnitsPerEM));

    int ttc; std::unique_ptr<SkStreamAsset> fa = tf.openStream(&ttc);
    size_t fsz = fa ? fa->getLength() : 0;
    uint8_t fKind = 0; int32_t fRef = -1;
    if (fsz > 0 && type == SkAdvancedTypefaceMetrics::kTrueType_Font) {
        sk_sp<SkData> sub = skia_rs_pdf_font_can_subset(static_cast<uint8_t>(m.fFlags)) ? SkPDFSubsetFont(tf, font.glyphUsage()) : nullptr;
        auto asset = sub ? SkMemoryStream::Make(std::move(sub)) : std::move(fa);
        fa.reset();
        auto d = SkPDFMakeDict(); d->insertInt("Length1", asset->getLength());
        fRef = SkPDFStreamOut(std::move(d), std::move(asset), doc, SkPDFSteamCompressionEnabled::Yes).fValue;
        fKind = 2;
    } else if (fsz > 0 && type == SkAdvancedTypefaceMetrics::kType1CID_Font) {
        auto d = SkPDFMakeDict(); d->insertName("Subtype", "CIDFontType0C");
        fRef = SkPDFStreamOut(std::move(d), std::move(fa), doc, SkPDFSteamCompressionEnabled::Yes).fValue;
        fKind = 3;
    }
    SkPDFIndirectReference descRef = emit_and_free(doc, serialize_descriptor_bytes(&m, em, 0, fKind, fRef));

    std::vector<SkGlyphID> glyphIDs;
    font.glyphUsage().getSetValues([&](unsigned idx) { glyphIDs.push_back(SkTo<SkGlyphID>(idx)); });
    SkBulkGlyphMetricsAndPaths paths{font.strike().fPath.fStrikeSpec};
    auto glyphs = paths.glyphs(SkSpan(glyphIDs));
    std::vector<uint16_t> gids; std::vector<float> advs;
    gids.reserve(glyphs.size()); advs.reserve(glyphs.size());
    for (const SkGlyph* g : glyphs) { gids.push_back(g->getGlyphID()); advs.push_back(g->advanceX()); }
    const uint8_t* ps = u8_ptr(m.fPostScriptName.c_str()); size_t psLen = m.fPostScriptName.size();
    SkPDFIndirectReference cidRef = emit_and_free(doc, skia_rs_pdf_font_serialize_type0_cid(
            static_cast<uint8_t>(type), descRef.fValue, ps, psLen,
            gids.empty() ? nullptr : gids.data(), advs.empty() ? nullptr : advs.data(), gids.size(), em));

    const auto& g2u = SkPDFFont::GetUnicodeMap(tf, doc);
    SkPDFIndirectReference toUni = SkPDFStreamOut(nullptr, SkPDFMakeToUnicodeCmap(
            g2u.data(), SkPDFFont::GetUnicodeMapEx(tf, doc), &font.glyphUsage(), font.multiByteGlyphs(),
            font.firstGlyphID(), font.lastGlyphID()), doc);
    emit_and_free(doc, skia_rs_pdf_font_serialize_type0(ps, psLen, cidRef.fValue, toUni.fValue), font.indirectReference());
}

SkPDFIndirectReference type3_descriptor(SkPDFDocument* doc, const SkTypeface& tf, SkScalar xH) {
    if (auto* ptr = doc->fType3FontDescriptors.find(tf.uniqueID())) return *ptr;
    SkString fam; tf.getFamilyName(&fam);
    const SkAdvancedTypefaceMetrics* m = SkPDFFont::GetMetrics(tf, doc);
    SkPDFIndirectReference ref = emit_and_free(doc, skia_rs_pdf_font_serialize_type3_descriptor(
            u8_ptr(fam.c_str()), fam.size(), tf.fontStyle().width(), tf.fontStyle().weight(), m != nullptr,
            m ? u8_ptr(m->fPostScriptName.c_str()) : nullptr, m ? m->fPostScriptName.size() : 0,
            m ? m->fItalicAngle : 0, m ? static_cast<uint32_t>(m->fStyle) : 0,
            m ? m->fCapHeight : 0, m ? m->fStemV : 0, xH));
    doc->fType3FontDescriptors.set(tf.uniqueID(), ref);
    return ref;
}

void emit_subset_type3(const SkPDFFont& pdfFont, SkPDFDocument* doc) {
    const SkPDFStrike& ps = pdfFont.strike();
    SkGlyphID firstGid = pdfFont.firstGlyphID(), lastGid = pdfFont.lastGlyphID();
    const SkPDFGlyphUse& subset = pdfFont.glyphUsage();
    while (lastGid > firstGid && !subset.has(lastGid)) --lastGid;

    SkScalar em = ps.fPath.fUnitsPerEM;
    sk_sp<SkStrike> strike = ps.fPath.fStrikeSpec.findOrCreateStrike();
    SkScalar xH = strike->getFontMetrics().fXHeight;
    SkBulkGlyphMetricsAndPaths mPaths((sk_sp<SkStrike>(strike)));
    SkBulkGlyphMetricsAndDrawables mDraws(std::move(strike));
    SkBulkGlyphMetricsAndImages smallGlyphs(ps.fImage.fStrikeSpec);
    float bScale = em / ps.fImage.fUnitsPerEM;

    int count = lastGid - firstGid + 2;
    std::vector<int32_t> encDiffs, gStates; std::vector<float> widths;
    std::vector<SkiaRsPdfGidRef> xobjs, charProcs;
    encDiffs.reserve(count); widths.reserve(count);
    SkIRect bbox = SkIRect::MakeEmpty();

    for (int cur = 0; cur <= static_cast<int>(lastGid); cur = (cur == 0) ? firstGid : cur + 1) {
        SkGlyphID gID = static_cast<SkGlyphID>(cur);
        if (gID != 0 && !subset.has(gID)) { encDiffs.push_back(-1); widths.push_back(0.0f); continue; }
        const SkGlyph* pg = mPaths.glyph(gID), *dg = mDraws.glyph(gID);
        encDiffs.push_back(gID); widths.push_back(pg->advanceX());
        SkIRect gb = pg->iRect(); bbox.join(gb);
        const SkPath* path = pg->path(); SkDrawable* drawable = dg->drawable();
        SkDynamicMemoryWStream content;
        if (drawable && !drawable->getBounds().isEmpty()) {
            sk_sp<SkPDFDevice> dev = sk_make_sp<SkPDFDevice>(gb.size(), doc);
            SkCanvas c(dev); c.translate(-gb.fLeft, -gb.fTop); c.drawDrawable(drawable);
            SkPDFIndirectReference xo = SkPDFMakeFormXObject(
                    doc, dev->content(), SkPDFParentTreeKey(), SkPDFMakeArray(0, 0, gb.width(), gb.height()),
                    dev->makeResourceDict(), SkMatrix::Translate(gb.fLeft, gb.fTop), nullptr);
            xobjs.push_back({gID, xo.fValue});
            write_and_free(&content, skia_rs_pdf_format_type3_drawable_charproc(dg->advanceX(), gID));
        } else if (path && !path->isEmpty() && !ps.fHasMaskFilter) {
            write_and_free(&content, skia_rs_pdf_format_glyph_width_and_bbox(pg->advanceX(), gb.fLeft, gb.fTop, gb.fRight, gb.fBottom));
            SkPaint::Style st = pg->pathIsHairline() ? SkPaint::kStroke_Style : SkPaint::kFill_Style;
            using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
            if (SkPDFUtils::EmitPath(*path, EmptyPath::Discard, EmptyVerb::Discard,
                                     st == SkPaint::kFill_Style ? EmptyArea::Discard : EmptyArea::Preserve, &content)) {
                SkPDFUtils::PaintPath(st, path->getFillType(), &content);
            }
        } else if (auto pi = to_image(gID, &smallGlyphs); pi.fImage) {
            if (pi.fImage->colorType() != kGray_8_SkColorType) {
                write_and_free(&content, skia_rs_pdf_format_type3_color_bitmap_charproc(
                        pg->advanceX(), pi.fImage->width(), pi.fImage->height(), pi.fOffset.x(), pi.fOffset.y(), bScale, gID));
                xobjs.push_back({gID, SkPDFSerializeImage(pi.fImage.get(), doc, 101).fValue});
            } else {
                SkIRect sb;
                SkMatrix::Scale(bScale, bScale).mapRect(smallGlyphs.glyph(SkPackedGlyphID{gID})->rect()).roundOut(&sb);
                bbox.join(sb);
                if (ps.fHasMaskFilter && doc->metadata().jpegEncoder && doc->metadata().jpegDecoder) {
                    SkPixmap pm; SkAssertResult(pi.fImage->peekPixels(&pm));
                    SkDynamicMemoryWStream buf;
                    if (doc->metadata().jpegEncoder(&buf, pm, SK_PDF_MASK_QUALITY)) {
                        if (auto img = SkCodecs::DeferredImage(doc->metadata().jpegDecoder(buf.detachAsData()))) pi.fImage = std::move(img);
                    }
                }
                sk_sp<SkPDFDevice> dev = sk_sp(new SkPDFDevice(pi.fImage->dimensions(), doc));
                SkCanvas(dev).drawImage(pi.fImage, 0, 0);
                SkPDFIndirectReference sm = SkPDFMakeFormXObject(
                        doc, dev->content(), SkPDFParentTreeKey(), SkPDFMakeArray(0, 0, pi.fImage->width(), pi.fImage->height()),
                        dev->makeResourceDict(), SkMatrix(), "DeviceGray");
                SkPDFIndirectReference gs = SkPDFGraphicState::GetSMaskGraphicState(sm, false, SkPDFGraphicState::kLuminosity_SMaskMode, doc);
                write_and_free(&content, skia_rs_pdf_format_type3_gray_bitmap_charproc(
                        pg->advanceX(), sb.fLeft, sb.fTop, sb.fRight, sb.fBottom, bScale,
                        pi.fOffset.x(), pi.fOffset.y(), gs.fValue, pi.fImage->width(), pi.fImage->height()));
                xobjs.push_back({gID, sm.fValue}); gStates.push_back(gs.fValue);
            }
        } else {
            write_and_free(&content, skia_rs_pdf_format_glyph_width_and_bbox(pg->advanceX(), gb.fLeft, gb.fTop, gb.fRight, gb.fBottom));
        }
        charProcs.push_back({gID, SkPDFStreamOut(nullptr, content.detachAsStream(), doc).fValue});
    }

    const SkTypeface& tf = ps.fPath.fStrikeSpec.typeface();
    const auto& g2u = SkPDFFont::GetUnicodeMap(tf, doc);
    SkPDFIndirectReference toUni = SkPDFStreamOut(nullptr, SkPDFMakeToUnicodeCmap(
            g2u.data(), SkPDFFont::GetUnicodeMapEx(tf, doc), &subset, false, firstGid, lastGid), doc);
    SkPDFIndirectReference descRef = type3_descriptor(doc, tf, xH);
    emit_and_free(doc, skia_rs_pdf_font_serialize_type3(
            em, xobjs.empty() ? nullptr : xobjs.data(), xobjs.size(),
            gStates.empty() ? nullptr : gStates.data(), gStates.size(),
            encDiffs.data(), encDiffs.size(), widths.data(), widths.size(),
            bbox.fLeft, bbox.fTop, bbox.fRight, bbox.fBottom, lastGid - firstGid + 1,
            toUni.fValue, descRef.fValue, charProcs.data(), charProcs.size()), pdfFont.indirectReference());
}

}  // namespace

void SkPDFEmitType1Font(const SkPDFFont& pdfFont, SkPDFDocument* doc) {
    const SkTypeface& tf = pdfFont.strike().fPath.fStrikeSpec.typeface();
    const std::vector<SkString>* gNames = doc->fType1GlyphNames.find(tf.uniqueID());
    if (!gNames) {
        std::vector<SkString> n(tf.countGlyphs()); SkPDFFont::GetType1GlyphNames(tf, n.data());
        gNames = doc->fType1GlyphNames.set(tf.uniqueID(), std::move(n));
    }
    SkGlyphID first = pdfFont.firstGlyphID(), last = pdfFont.lastGlyphID();
    SkPDFIndirectReference descRef = type1_font_descriptor(doc, pdfFont.strike().fPath);
    const SkAdvancedTypefaceMetrics* info = SkPDFFont::GetMetrics(tf, doc);
    int n = last - first + 2;
    AutoTArray<SkGlyphID> gids(n); gids[0] = 0;
    for (unsigned g = first; g <= last; ++g) gids[g - first + 1] = g;
    SkBulkGlyphMetrics metrics{pdfFont.strike().fPath.fStrikeSpec};
    auto glyphs = metrics.glyphs(SkSpan(gids.get(), n));
    std::vector<float> advs(n); std::vector<SkiaRsPdfByteSlice> slices(n);
    for (int i = 0; i < n; ++i) {
        advs[i] = glyphs[i]->advanceX();
        const SkString& s = (*gNames)[gids[i]]; slices[i] = {u8_ptr(s.c_str()), s.size()};
    }
    emit_and_free(doc, skia_rs_pdf_font_serialize_type1(
            descRef.fValue, info != nullptr, info ? u8_ptr(info->fPostScriptName.c_str()) : nullptr,
            info ? info->fPostScriptName.size() : 0, static_cast<uint16_t>(pdfFont.strike().fPath.fUnitsPerEM),
            advs.data(), advs.size(), slices.data(), slices.size()), pdfFont.indirectReference());
}

void SkPDFFont::GetType1GlyphNames(const SkTypeface& face, SkString* dst) { face.getPostScriptGlyphNames(dst); }
SkPDFStrikeSpec::SkPDFStrikeSpec(SkStrikeSpec s, SkScalar em) : fStrikeSpec(std::move(s)), fUnitsPerEM(em) {}

sk_sp<SkPDFStrike> SkPDFStrike::Make(SkPDFDocument* doc, const SkFont& font, const SkPaint& paint) {
#ifdef SK_PDF_BITMAP_GLYPH_RASTER_SIZE
    static constexpr float kBmpSize = SK_PDF_BITMAP_GLYPH_RASTER_SIZE;
#else
    static constexpr float kBmpSize = 64;
#endif
    SkScalar upem = static_cast<SkScalar>(font.getTypeface()->getUnitsPerEm());
    if (upem <= 0 || font.getTypeface()->countGlyphs() <= 0) return nullptr;
    SkFont cf(font);
    cf.setBaselineSnap(false); cf.setEdging(SkFont::Edging::kAntiAlias); cf.setEmbeddedBitmaps(false);
    cf.setForceAutoHinting(false); cf.setHinting(SkFontHinting::kNone); cf.setLinearMetrics(true);
    cf.setScaleX(1.0f); cf.setSkewX(0.0f); cf.setSubpixel(false);

    SkPaint pp(paint);
    cf.setSize(scale_paint(pp, upem / font.getSize()) ? upem : font.getSize());
    SkScalar pathEM = cf.getSize();
    SkStrikeSpec pSpec = SkStrikeSpec::MakeWithNoDevice(cf, &pp, SkScalerContextFlags::kNone);
    if (auto* s = doc->fStrikes.find(pSpec.descriptor())) return *s;
    SkPDFStrikeSpec pathPdf(pSpec, pathEM);
    if (kBmpSize <= 0) {
        sk_sp<SkPDFStrike> s(new SkPDFStrike(pathPdf, pathPdf, pp.getMaskFilter(), doc));
        doc->fStrikes.set(s); return s;
    }
    SkPaint ip(paint);
    cf.setSize(scale_paint(ip, kBmpSize / font.getSize()) ? kBmpSize : font.getSize());
    sk_sp<SkPDFStrike> s(new SkPDFStrike(pathPdf, {SkStrikeSpec::MakeWithNoDevice(cf, &ip, SkScalerContextFlags::kNone), cf.getSize()},
                                         pp.getMaskFilter(), doc));
    doc->fStrikes.set(s); return s;
}

SkPDFStrike::SkPDFStrike(SkPDFStrikeSpec p, SkPDFStrikeSpec i, bool mask, SkPDFDocument* doc)
        : fPath(std::move(p)), fImage(std::move(i)), fHasMaskFilter(mask), fDoc(doc) {}
const SkDescriptor& SkPDFStrike::Traits::GetKey(const sk_sp<SkPDFStrike>& s) { return s->fPath.fStrikeSpec.descriptor(); }
uint32_t SkPDFStrike::Traits::Hash(const SkDescriptor& d) { return d.getChecksum(); }
SkPDFFont::~SkPDFFont() = default;
SkPDFFont::SkPDFFont(SkPDFFont&&) = default;

const SkAdvancedTypefaceMetrics* SkPDFFont::GetMetrics(const SkTypeface& tf, SkPDFDocument* canon) {
    SkTypefaceID id = tf.uniqueID();
    if (auto* ptr = canon->fTypefaceMetrics.find(id)) return ptr->get();
    int count = tf.countGlyphs();
    if (count <= 0 || count > 1 + SkTo<int>(UINT16_MAX)) { canon->fTypefaceMetrics.set(id, nullptr); return nullptr; }
    auto m = tf.getAdvancedMetrics();
    if (!m) m = std::make_unique<SkAdvancedTypefaceMetrics>();
    if (0 == m->fStemV || 0 == m->fCapHeight) {
        SkFont f; f.setHinting(SkFontHinting::kNone); f.setTypeface(sk_ref_sp(&tf)); f.setSize(1000);
        if (0 == m->fStemV) {
            int16_t sv = SHRT_MAX;
            for (char c : {'i', 'I', '!', '1'}) {
                SkGlyphID g = f.unicharToGlyph(c); SkRect b; f.getBounds({&g, 1}, {&b, 1}, nullptr);
                sv = std::min(sv, SkToS16(SkScalarRoundToInt(b.width())));
            }
            m->fStemV = sv;
        }
        if (0 == m->fCapHeight) {
            SkScalar ch = 0;
            for (char c : {'M', 'X'}) {
                SkGlyphID g = f.unicharToGlyph(c); SkRect b; f.getBounds({&g, 1}, {&b, 1}, nullptr);
                ch += b.height();
            }
            m->fCapHeight = SkToS16(SkScalarRoundToInt(ch / 2));
        }
    }
    m->fPostScriptName.prepend(canon->nextFontSubsetTag());
    return canon->fTypefaceMetrics.set(id, std::move(m))->get();
}

const std::vector<SkUnichar>& SkPDFFont::GetUnicodeMap(const SkTypeface& tf, SkPDFDocument* canon) {
    if (auto* ptr = canon->fToUnicodeMap.find(tf.uniqueID())) return *ptr;
    std::vector<SkUnichar> buf(tf.countGlyphs()); tf.getGlyphToUnicodeMap(buf);
    return *canon->fToUnicodeMap.set(tf.uniqueID(), std::move(buf));
}
THashMap<SkGlyphID, SkString>& SkPDFFont::GetUnicodeMapEx(const SkTypeface& tf, SkPDFDocument* canon) {
    if (auto* ptr = canon->fToUnicodeMapEx.find(tf.uniqueID())) return *ptr;
    return *canon->fToUnicodeMapEx.set(tf.uniqueID(), THashMap<SkGlyphID, SkString>());
}
SkAdvancedTypefaceMetrics::FontType SkPDFFont::FontType(const SkPDFStrike& s, const SkAdvancedTypefaceMetrics& m) {
    return static_cast<SkAdvancedTypefaceMetrics::FontType>(skia_rs_pdf_font_resolve_type(
            static_cast<uint8_t>(m.fFlags), static_cast<uint8_t>(m.fType), s.fHasMaskFilter, SkPDFCanSubsetTableBasedFonts()));
}

SkPDFFont* SkPDFStrike::getFontResource(const SkGlyph* glyph) {
    const SkTypeface& tf = fPath.fStrikeSpec.typeface();
    const SkAdvancedTypefaceMetrics* m = SkPDFFont::GetMetrics(tf, fDoc);
    uint8_t eff = 0; uint16_t code = 0, first = 0, last = 0;
    skia_rs_pdf_font_compute_resource_range(
            static_cast<uint8_t>(SkPDFFont::FontType(*this, *m)), glyph->isEmpty(),
            glyph->path() && !glyph->pathIsModified(), glyph->getGlyphID(), tf.countGlyphs(), &eff, &code, &first, &last);
    if (auto* font = fFontMap.find(code)) return font;
    return fFontMap.set(code, SkPDFFont(this, first, last, static_cast<SkAdvancedTypefaceMetrics::FontType>(eff), fDoc->reserveRef()));
}

SkPDFFont::SkPDFFont(const SkPDFStrike* s, SkGlyphID first, SkGlyphID last,
                     SkAdvancedTypefaceMetrics::FontType type, SkPDFIndirectReference ref)
        : fStrike(s), fGlyphUsage(first, last), fIndirectReference(ref), fFontType(type) {
    this->noteGlyphUsage(0);
}
void SkPDFFont::emitSubset(SkPDFDocument* doc) const {
    switch (fFontType) {
        case SkAdvancedTypefaceMetrics::kType1CID_Font:
        case SkAdvancedTypefaceMetrics::kTrueType_Font: return emit_subset_type0(*this, doc);
#ifndef SK_PDF_DO_NOT_SUPPORT_TYPE_1_FONTS
        case SkAdvancedTypefaceMetrics::kType1_Font:    return SkPDFEmitType1Font(*this, doc);
#endif
        default:                                        return emit_subset_type3(*this, doc);
    }
}
bool SkPDFFont::CanEmbedTypeface(const SkTypeface& tf, SkPDFDocument* doc) {
    const SkAdvancedTypefaceMetrics* m = SkPDFFont::GetMetrics(tf, doc);
    return m && skia_rs_pdf_font_can_embed(static_cast<uint8_t>(m->fFlags));
}
