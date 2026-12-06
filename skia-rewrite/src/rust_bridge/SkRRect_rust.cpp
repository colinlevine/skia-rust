/*
 * Safe Rust bridge for src/core/SkRRect.cpp (Layer 1.2 skia-rs-geometry).
 */

#include "include/core/SkRRect.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkString.h"
#include "include/private/SkDebug.h"
#include "src/core/SkBuffer.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkPathRawShapes.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkStringUtils.h"
#include "src/rust_bridge/gen/skia_rs_matrix_rrect.h"

#include <bit>
#include <cstddef>
#include <cstdint>

static_assert(sizeof(SkRRect) == 52);
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));

namespace {
inline RRect* rs(SkRRect* r) { return reinterpret_cast<RRect*>(r); }
inline const RRect* rs(const SkRRect* r) { return reinterpret_cast<const RRect*>(r); }
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
#define SKIA_RS_U_SkiaRsPoint_anonymous_rs_SkPoint_d7fee8
inline SkiaRsPoint rs(SkPoint p) { return std::bit_cast<SkiaRsPoint>(p); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_const_SkPoint_e0c9a0
inline const SkiaRsPoint* rs(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
}  // namespace

void SkRRect::setOval(const SkRect& oval) { skia_rs_rrect_set_oval(rs(this), rs(&oval)); }
void SkRRect::setRectXY(const SkRect& rect, SkScalar rx, SkScalar ry) { skia_rs_rrect_set_rect_xy(rs(this), rs(&rect), rx, ry); }
void SkRRect::setNinePatch(const SkRect& rect, SkScalar l, SkScalar t, SkScalar r, SkScalar b) {
    skia_rs_rrect_set_nine_patch(rs(this), rs(&rect), l, t, r, b);
}
void SkRRect::setRectRadii(const SkRect& rect, const SkVector radii[4]) { skia_rs_rrect_set_rect_radii(rs(this), rs(&rect), rs(radii)); }
bool SkRRect::initializeRect(const SkRect& rect) { return skia_rs_rrect_initialize_rect(rs(this), rs(&rect)); }
bool SkRRect::scaleRadii() { return skia_rs_rrect_scale_radii(rs(this)); }
bool SkRRect::checkCornerContainment(SkScalar x, SkScalar y) const { return skia_rs_rrect_check_corner_containment(rs(this), x, y); }
bool SkRRectPriv::IsNearlySimpleCircular(const SkRRect& rr, float tol) { return skia_rs_rrect_is_nearly_simple_circular(rs(&rr), tol); }
bool SkRRectPriv::AllCornersCircular(const SkRRect& rr, float tol) { return skia_rs_rrect_all_corners_circular(rs(&rr), tol); }
bool SkRRectPriv::IsRelativelyCircular(float rx, float ry, float tol) { return skia_rs_rrect_is_relatively_circular(rx, ry, tol); }
bool SkRRectPriv::AllCornersRelativelyCircular(const SkRRect& rr, float tol) { return skia_rs_rrect_all_corners_relatively_circular(rs(&rr), tol); }
bool SkRRect::contains(const SkPoint& pt) const { return skia_rs_rrect_contains_point(rs(this), rs(pt)); }
bool SkRRect::contains(const SkRect& rect) const { return skia_rs_rrect_contains_rect(rs(this), rs(&rect)); }
void SkRRect::computeType() { skia_rs_rrect_compute_type(rs(this)); }

std::optional<SkRRect> SkRRect::transform(const SkMatrix& matrix) const {
    if (matrix.isIdentity()) { return *this; }
    if (!matrix.preservesAxisAlignment()) { return {}; }
    if (this->isEmpty()) { return MakeEmpty(); }
    const SkRect newRect = matrix.mapRect(fRect);
    if (!newRect.isFinite() || newRect.isEmpty()) { return {}; }
    if (this->getType() == kRect_Type) { return MakeRect(newRect); }
    if (this->getType() == kOval_Type) { return MakeOval(newRect); }
    SkPathRawShapes::RRect raw(*this);
    matrix.mapPoints(raw.fStorage);
    return SkPathPriv::DeduceRRectFromContour(newRect, raw.fPoints, raw.fVerbs);
}

bool SkRRect::transform(const SkMatrix& matrix, SkRRect* dst) const {
    if (auto rr = this->transform(matrix)) {
        if (dst) { *dst = *rr; }
        return true;
    }
    return false;
}

void SkRRect::inset(SkScalar dx, SkScalar dy, SkRRect* dst) const { skia_rs_rrect_inset(rs(this), dx, dy, rs(dst)); }
void SkRRect::offset(SkScalar dx, SkScalar dy) { skia_rs_rrect_offset(rs(this), dx, dy); }
size_t SkRRect::writeToMemory(void* buf) const { return skia_rs_rrect_write_to_memory(rs(this), static_cast<uint8_t*>(buf)); }
void SkRRectPriv::WriteToBuffer(const SkRRect& rr, SkWBuffer* buffer) {
    uint8_t storage[SkRRect::kSizeInMemory];
    rr.writeToMemory(storage);
    buffer->write(storage, SkRRect::kSizeInMemory);
}
size_t SkRRect::readFromMemory(const void* buf, size_t len) { return skia_rs_rrect_read_from_memory(rs(this), static_cast<const uint8_t*>(buf), len); }
bool SkRRectPriv::ReadFromBuffer(SkRBuffer* buffer, SkRRect* rr) {
    uint8_t storage[SkRRect::kSizeInMemory];
    return buffer->available() >= SkRRect::kSizeInMemory &&
           buffer->read(storage, SkRRect::kSizeInMemory) &&
           rr->readFromMemory(storage, SkRRect::kSizeInMemory) == SkRRect::kSizeInMemory;
}

SkString SkRRect::dumpToString(bool asHex) const {
    SkScalarAsStringType asType = asHex ? kHex_SkScalarAsStringType : kDec_SkScalarAsStringType;
    SkString line = fRect.dumpToString(asHex);
    line.appendf("\nconst SkPoint corners[] = {\n");
    for (int i = 0; i < 4; ++i) {
        SkString strX, strY;
        SkAppendScalar(&strX, fRadii[i].x(), asType);
        SkAppendScalar(&strY, fRadii[i].y(), asType);
        line.appendf("    { %s, %s },", strX.c_str(), strY.c_str());
        if (asHex) { line.appendf(" /* %f %f */", fRadii[i].x(), fRadii[i].y()); }
        line.append("\n");
    }
    line.append("};");
    return line;
}

void SkRRect::dump(bool asHex) const { SkDebugf("%s\n", this->dumpToString(asHex).c_str()); }
bool SkRRect::isValid() const { return skia_rs_rrect_is_valid(rs(this)); }
bool SkRRectPriv::AreRectAndRadiiValid(const SkRect& rect, const SkVector radii[4]) {
    return skia_rs_rrect_are_rect_and_radii_valid(rs(&rect), rs(radii));
}
SkRect SkRRectPriv::InnerBounds(const SkRRect& rr) { return std::bit_cast<SkRect>(skia_rs_rrect_inner_bounds(rs(&rr))); }
SkRRect SkRRectPriv::ConservativeIntersect(const SkRRect& a, const SkRRect& b) {
    SkRRect out; skia_rs_rrect_conservative_intersect(rs(&a), rs(&b), rs(&out)); return out;
}
