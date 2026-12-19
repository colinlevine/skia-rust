/*
 * Safe Rust bridge for src/core/SkRegion.cpp (Layer 2.3 skia-rs-region).
 */

#include "include/core/SkRegion.h"
#include "src/core/SkRegionPriv.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/rust_bridge/gen/skia_rs_region.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <utility>

static_assert(sizeof(SkIRect) == 16);

namespace {
#ifndef SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
#define SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
inline IRect* rs(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
#endif
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif

struct RunsBufGuard {
    RegionRunsBuf* ptr = nullptr;
    ~RunsBufGuard() {
        if (ptr) { skia_rs_region_runs_buf_free(ptr); }
    }
};

static const SkRegionPriv::RunType* get_runs_with_len(
        const SkRegion& rgn, SkRegionPriv::RunType tmp[7], size_t* out_len) {
    if (rgn.isEmpty()) {
        tmp[0] = SkRegion_kRunTypeSentinel;
        *out_len = 1;
        return tmp;
    }
    if (rgn.isRect()) {
        const SkIRect& b = rgn.getBounds();
        tmp[0] = b.fTop;
        tmp[1] = b.fBottom;
        tmp[2] = 1;
        tmp[3] = b.fLeft;
        tmp[4] = b.fRight;
        tmp[5] = SkRegion_kRunTypeSentinel;
        tmp[6] = SkRegion_kRunTypeSentinel;
        *out_len = 7;
        return tmp;
    }
    *out_len = 0;
    return nullptr;
}
}  // namespace

#define SkRegion_gRectRunHeadPtr    nullptr

// Helper macro to assign a complex RegionRunsBuf into a target SkRegion* (uses private SkRegion members).
#define ASSIGN_COMPLEX_RUNS(target, buf_ptr, bounds_val, y_spans, intervals_val) \
    do {                                                                         \
        size_t _len = 0;                                                         \
        const int32_t* _data = skia_rs_region_runs_buf_data((buf_ptr), &_len);   \
        SkRegion _tmp;                                                           \
        _tmp.allocateRuns(SkToInt(_len), (y_spans), (intervals_val));            \
        memcpy(_tmp.fRunHead->writable_runs(), _data, _len * sizeof(RunType));   \
        _tmp.fBounds = (bounds_val);                                             \
        (target)->swap(_tmp);                                                    \
    } while (0)

bool SkRegion::RunsAreARect(const SkRegion::RunType runs[], int count, SkIRect* bounds) {
    return skia_rs_region_runs_are_a_rect(runs, count, rs(bounds));
}

SkRegion::SkRegion() : fBounds(SkIRect::MakeEmpty()), fRunHead(emptyRunHeadPtr()) {}

SkRegion::SkRegion(const SkRegion& src)
        : fBounds(SkIRect::MakeEmpty()), fRunHead(emptyRunHeadPtr()) {
    this->setRegion(src);
}

SkRegion::SkRegion(const SkIRect& rect) : fRunHead(emptyRunHeadPtr()) {
    this->setRect(rect);
}

SkRegion::~SkRegion() { this->freeRuns(); }

void SkRegion::freeRuns() {
    if (this->isComplex()) {
        SkASSERT(fRunHead->fRefCnt >= 1);
        if (--fRunHead->fRefCnt == 0) { sk_free(fRunHead); }
    }
}

void SkRegion::allocateRuns(int count, int ySpanCount, int intervalCount) {
    fRunHead = RunHead::Alloc(count, ySpanCount, intervalCount);
}
void SkRegion::allocateRuns(int count) { fRunHead = RunHead::Alloc(count); }
void SkRegion::allocateRuns(const RunHead& head) {
    fRunHead = RunHead::Alloc(head.fRunCount, head.getYSpanCount(), head.getIntervalCount());
}

SkRegion& SkRegion::operator=(const SkRegion& src) {
    (void)this->setRegion(src);
    return *this;
}

void SkRegion::swap(SkRegion& other) {
    std::swap(fBounds, other.fBounds);
    std::swap(fRunHead, other.fRunHead);
}

int SkRegion::computeRegionComplexity() const {
    return this->isEmpty() ? 0 : (this->isRect() ? 1 : fRunHead->getIntervalCount());
}

bool SkRegion::setEmpty() {
    this->freeRuns();
    fBounds.setEmpty();
    fRunHead = emptyRunHeadPtr();
    return false;
}

bool SkRegion::setRect(const SkIRect& r) {
    if (r.isEmpty() || SkRegion_kRunTypeSentinel == r.fRight ||
        SkRegion_kRunTypeSentinel == r.fBottom) {
        return this->setEmpty();
    }
    this->freeRuns();
    fBounds = r;
    fRunHead = SkRegion_gRectRunHeadPtr;
    return true;
}

bool SkRegion::setRegion(const SkRegion& src) {
    if (this != &src) {
        this->freeRuns();
        fBounds = src.fBounds;
        fRunHead = src.fRunHead;
        if (this->isComplex()) { fRunHead->fRefCnt++; }
    }
    return fRunHead != emptyRunHeadPtr();
}

bool SkRegion::op(const SkIRect& rect, const SkRegion& rgn, Op op) {
    return this->op(SkRegion(rect), rgn, op);
}
bool SkRegion::op(const SkRegion& rgn, const SkIRect& rect, Op op) {
    return this->op(rgn, SkRegion(rect), op);
}

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
char* SkRegion::toString() {
    Iterator iter(*this);
    int count = 0;
    for (; !iter.done(); iter.next()) { count++; }
    const int max = (count * ((11 * 4) + 5)) + 11 + 1;
    char* result = (char*)sk_malloc_throw(max);
    count = snprintf(result, max, "SkRegion(");
    for (iter.reset(*this); !iter.done(); iter.next()) {
        const SkIRect& r = iter.rect();
        count += snprintf(result + count, max - count, "(%d,%d,%d,%d)",
                          r.fLeft, r.fTop, r.fRight, r.fBottom);
    }
    snprintf(result + count, max - count, ")");
    return result;
}
#endif

int SkRegion::count_runtype_values(int* itop, int* ibot) const {
    *itop = fBounds.fTop;
    *ibot = fBounds.fBottom;
    if (this->isRect()) { return 2; }
    SkASSERT(this->isComplex());
    return fRunHead->getIntervalCount() * 2;
}

bool SkRegion::setRuns(RunType runs[], int count) {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    SkASSERT(count > 0);
    if (count <= 2) { return this->setEmpty(); }
    SkIRect bounds;
    int32_t ySpans = 0, intervals = 0;
    RunsBufGuard guard;
    int32_t kind = skia_rs_region_normalize_runs(
            runs, static_cast<size_t>(count), rs(&bounds), &ySpans, &intervals, &guard.ptr);
    if (kind == 0) { return this->setEmpty(); }
    if (kind == 1) { return this->setRect(bounds); }
    ASSIGN_COMPLEX_RUNS(this, guard.ptr, bounds, ySpans, intervals);
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    return true;
}

void SkRegion::BuildRectRuns(const SkIRect& bounds, RunType runs[kRectRegionRuns]) {
    skia_rs_region_build_rect_runs(rs(&bounds), runs);
}

bool SkRegion::contains(int32_t x, int32_t y) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    if (!fBounds.contains(x, y)) { return false; }
    if (this->isRect()) { return true; }
    SkASSERT(this->isComplex());
    return skia_rs_region_complex_contains_xy(
            fRunHead->readonly_runs(), static_cast<size_t>(fRunHead->fRunCount), x, y);
}

bool SkRegion::contains(const SkIRect& r) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    if (this->isEmpty() || r.isEmpty() || !fBounds.containsNoEmptyCheck(r)) { return false; }
    if (this->isRect()) { return true; }
    SkASSERT(this->isComplex());
    return skia_rs_region_complex_contains_rect(
            fRunHead->readonly_runs(), static_cast<size_t>(fRunHead->fRunCount), rs(&r));
}

bool SkRegion::contains(const SkRegion& rgn) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    SkDEBUGCODE(SkRegionPriv::Validate(rgn));
    if (this->isEmpty() || rgn.isEmpty()) { return false; }
    if (this->isRect()) { return fBounds.containsNoEmptyCheck(rgn.fBounds); }
    if (this->fRunHead == rgn.fRunHead) { return true; }
    if (!fBounds.containsNoEmptyCheck(rgn.fBounds)) { return false; }
    if (rgn.isRect()) { return this->contains(rgn.getBounds()); }
    return !Oper(rgn, *this, kDifference_Op, nullptr);
}

const SkRegion::RunType* SkRegion::getRuns(RunType tmpStorage[], int* intervals) const {
    SkASSERT(tmpStorage && intervals);
    if (this->isEmpty()) {
        tmpStorage[0] = SkRegion_kRunTypeSentinel;
        *intervals = 0;
        return tmpStorage;
    }
    if (this->isRect()) {
        BuildRectRuns(fBounds, tmpStorage);
        *intervals = 1;
        return tmpStorage;
    }
    *intervals = fRunHead->getIntervalCount();
    return fRunHead->readonly_runs();
}

bool SkRegion::intersects(const SkIRect& r) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    SkIRect sect;
    if (this->isEmpty() || r.isEmpty() || !sect.intersect(fBounds, r)) { return false; }
    if (this->isRect()) { return true; }
    SkASSERT(this->isComplex());
    return skia_rs_region_complex_intersects_rect(
            fRunHead->readonly_runs(), static_cast<size_t>(fRunHead->fRunCount), rs(&sect));
}

bool SkRegion::intersects(const SkRegion& rgn) const {
    if (this->isEmpty() || rgn.isEmpty() || !SkIRect::Intersects(fBounds, rgn.fBounds)) {
        return false;
    }
    if (this->isRect() && rgn.isRect()) { return true; }
    if (this->isRect()) { return rgn.intersects(this->getBounds()); }
    if (rgn.isRect()) { return this->intersects(rgn.getBounds()); }
    return Oper(*this, rgn, kIntersect_Op, nullptr);
}

bool SkRegion::operator==(const SkRegion& b) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    SkDEBUGCODE(SkRegionPriv::Validate(b));
    if (this == &b) { return true; }
    if (fBounds != b.fBounds) { return false; }
    if (fRunHead == b.fRunHead) { return true; }
    if (!this->isComplex() || !b.isComplex()) { return false; }
    return fRunHead->fRunCount == b.fRunHead->fRunCount &&
           !memcmp(fRunHead->readonly_runs(), b.fRunHead->readonly_runs(),
                   fRunHead->fRunCount * sizeof(RunType));
}

void SkRegion::translate(int dx, int dy, SkRegion* dst) const {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    if (!dst) { return; }
    if (this->isEmpty()) { dst->setEmpty(); return; }
    dx = skia_rs_region_pin_offset_s32(fBounds.fLeft, fBounds.fRight, dx);
    dy = skia_rs_region_pin_offset_s32(fBounds.fTop, fBounds.fBottom, dy);
    if (this->isRect()) {
        dst->setRect(fBounds.makeOffset(dx, dy));
    } else {
        if (this == dst) {
            dst->fRunHead = dst->fRunHead->ensureWritable();
        } else {
            SkRegion tmp;
            tmp.allocateRuns(*fRunHead);
            tmp.fBounds = fBounds;
            dst->swap(tmp);
        }
        dst->fBounds.offset(dx, dy);
        skia_rs_region_translate_runs(fRunHead->readonly_runs(), dst->fRunHead->writable_runs(),
                                      static_cast<size_t>(fRunHead->fRunCount), dx, dy);
    }
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
}

bool SkRegion::setRects(SkSpan<const SkIRect> rects) {
    if (rects.empty()) { return this->setEmpty(); }
    SkIRect bounds;
    int32_t ySpans = 0, intervals = 0;
    RunsBufGuard guard;
    int32_t kind = skia_rs_region_set_rects(
            rs(rects.data()), rects.size(), rs(&bounds), &ySpans, &intervals, &guard.ptr);
    if (kind == 0) { return this->setEmpty(); }
    if (kind == 1) { return this->setRect(bounds); }
    ASSIGN_COMPLEX_RUNS(this, guard.ptr, bounds, ySpans, intervals);
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    return true;
}

bool SkRegion::Oper(const SkRegion& rgnaOrig, const SkRegion& rgnbOrig, Op op, SkRegion* result) {
    SkASSERT((unsigned)op < kOpCount);
    auto set_copy = [&](const SkRegion& r) { if (result) { *result = r; } return !r.isEmpty(); };
    auto set_empty = [&]() { if (result) { result->setEmpty(); } return false; };

    if (kReplace_Op == op) { return set_copy(rgnbOrig); }
    const SkRegion* rgna = &rgnaOrig;
    const SkRegion* rgnb = &rgnbOrig;
    if (kReverseDifference_Op == op) { std::swap(rgna, rgnb); op = kDifference_Op; }

    if (rgna->isEmpty()) { return (op == kUnion_Op || op == kXOR_Op) ? set_copy(*rgnb) : set_empty(); }
    if (rgnb->isEmpty()) { return (op == kDifference_Op || op == kUnion_Op || op == kXOR_Op) ? set_copy(*rgna) : set_empty(); }

    if (op == kIntersect_Op) {
        SkIRect sect;
        if (!sect.intersect(rgna->fBounds, rgnb->fBounds)) { return set_empty(); }
        if (rgna->isRect() && rgnb->isRect()) { if (result) { result->setRect(sect); } return true; }
        if (rgna->isRect() && rgna->fBounds.containsNoEmptyCheck(rgnb->fBounds)) { return set_copy(*rgnb); }
        if (rgnb->isRect() && rgnb->fBounds.containsNoEmptyCheck(rgna->fBounds)) { return set_copy(*rgna); }
    } else if (op == kDifference_Op) {
        if (!SkIRect::Intersects(rgna->fBounds, rgnb->fBounds)) { return set_copy(*rgna); }
        if (rgnb->isRect() && rgnb->fBounds.containsNoEmptyCheck(rgna->fBounds)) { return set_empty(); }
    } else if (op == kUnion_Op) {
        if (rgna->isRect() && rgna->fBounds.containsNoEmptyCheck(rgnb->fBounds)) { return set_copy(*rgna); }
        if (rgnb->isRect() && rgnb->fBounds.containsNoEmptyCheck(rgna->fBounds)) { return set_copy(*rgnb); }
    }

    RunType aStorage[kRectRegionRuns], bStorage[kRectRegionRuns];
    size_t aLen = 0, bLen = 0;
    const RunType* aRuns = rgna->isComplex()
            ? (aLen = static_cast<size_t>(rgna->fRunHead->fRunCount), rgna->fRunHead->readonly_runs())
            : get_runs_with_len(*rgna, aStorage, &aLen);
    const RunType* bRuns = rgnb->isComplex()
            ? (bLen = static_cast<size_t>(rgnb->fRunHead->fRunCount), rgnb->fRunHead->readonly_runs())
            : get_runs_with_len(*rgnb, bStorage, &bLen);

    SkIRect bounds;
    int32_t ySpans = 0, intervals = 0;
    RunsBufGuard guard;
    int32_t kind = skia_rs_region_operate_runs(
            aRuns, aLen, bRuns, bLen, static_cast<int32_t>(op), result != nullptr,
            rs(&bounds), &ySpans, &intervals, &guard.ptr);
    if (kind == 0) { return set_empty(); }
    if (!result) { return true; }
    if (kind == 1) { return result->setRect(bounds); }
    ASSIGN_COMPLEX_RUNS(result, guard.ptr, bounds, ySpans, intervals);
    SkDEBUGCODE(SkRegionPriv::Validate(*result));
    return true;
}

bool SkRegion::op(const SkRegion& rgna, const SkRegion& rgnb, Op op) {
    SkDEBUGCODE(SkRegionPriv::Validate(*this));
    return SkRegion::Oper(rgna, rgnb, op, this);
}

size_t SkRegion::writeToMemory(void* storage) const {
    const bool isEmpty = this->isEmpty();
    const bool isRect = this->isRect();
    const size_t runCount = this->isComplex() ? static_cast<size_t>(fRunHead->fRunCount) : 0;
    const size_t needed = skia_rs_region_serialized_size(isEmpty, isRect, runCount);
    if (!storage) { return needed; }
    return skia_rs_region_write_to_memory(
            isEmpty, isRect, rs(&fBounds),
            this->isComplex() ? fRunHead->getYSpanCount() : 0,
            this->isComplex() ? fRunHead->getIntervalCount() : 0,
            this->isComplex() ? fRunHead->readonly_runs() : nullptr,
            runCount, static_cast<uint8_t*>(storage), needed);
}

size_t SkRegion::readFromMemory(const void* storage, size_t length) {
    int32_t kind = 0, ySpans = 0, intervals = 0;
    SkIRect bounds;
    RunsBufGuard guard;
    size_t bytesRead = skia_rs_region_read_from_memory(
            static_cast<const uint8_t*>(storage), length,
            &kind, rs(&bounds), &ySpans, &intervals, &guard.ptr);
    if (bytesRead == 0) { return 0; }
    SkRegion tmp;
    if (kind == 1) {
        tmp.fBounds = bounds;
        tmp.fRunHead = SkRegion_gRectRunHeadPtr;
    } else if (kind > 1) {
        ASSIGN_COMPLEX_RUNS(&tmp, guard.ptr, bounds, ySpans, intervals);
    }
    SkASSERT(tmp.isValid());
    this->swap(tmp);
    return bytesRead;
}

bool SkRegion::isValid() const {
    if (this->isEmpty()) { return fBounds == SkIRect{0, 0, 0, 0}; }
    if (fBounds.isEmpty()) { return false; }
    if (this->isRect()) { return true; }
    return fRunHead && fRunHead->fRefCnt > 0 &&
           skia_rs_region_validate_runs(
                   fRunHead->readonly_runs(), static_cast<size_t>(fRunHead->fRunCount),
                   rs(&fBounds), fRunHead->getYSpanCount(), fRunHead->getIntervalCount());
}

#ifdef SK_DEBUG
void SkRegionPriv::Validate(const SkRegion& rgn) { SkASSERT(rgn.isValid()); }
void SkRegion::dump() const {
    if (this->isEmpty()) {
        SkDebugf("  rgn: empty\n");
    } else {
        SkDebugf("  rgn: [%d %d %d %d]", fBounds.fLeft, fBounds.fTop, fBounds.fRight, fBounds.fBottom);
        if (this->isComplex()) {
            const RunType* runs = fRunHead->readonly_runs();
            for (int i = 0; i < fRunHead->fRunCount; i++) { SkDebugf(" %d", runs[i]); }
        }
        SkDebugf("\n");
    }
}
#endif

// ===========================================================================
// SkRegion::Iterator / Cliperator / Spanerator / VisitSpans
// ===========================================================================

SkRegion::Iterator::Iterator(const SkRegion& rgn) { this->reset(rgn); }
bool SkRegion::Iterator::rewind() {
    if (!fRgn) { return false; }
    this->reset(*fRgn);
    return true;
}
void SkRegion::Iterator::reset(const SkRegion& rgn) {
    fRgn = &rgn;
    if (rgn.isEmpty()) {
        fDone = true;
    } else {
        fDone = false;
        if (rgn.isRect()) {
            fRect = rgn.fBounds;
            fRuns = nullptr;
        } else {
            fRuns = rgn.fRunHead->readonly_runs();
            fRect.setLTRB(fRuns[3], fRuns[0], fRuns[4], fRuns[1]);
            fRuns += 5;
        }
    }
}
void SkRegion::Iterator::next() {
    if (fDone) { return; }
    if (!fRuns) { fDone = true; return; }
    const RunType* base = fRgn->fRunHead->readonly_runs();
    size_t nextOff = 0;
    if (skia_rs_region_iter_next(base, static_cast<size_t>(fRgn->fRunHead->fRunCount),
                                 static_cast<size_t>(fRuns - base), rs(&fRect), &nextOff)) {
        fRuns = base + nextOff;
    } else {
        fDone = true;
    }
}

static void advance_cliperator(SkRegion::Iterator& iter, const SkIRect& clip,
                               SkIRect& rect, bool& done) {
    const SkIRect& r = iter.rect();
    while (!iter.done()) {
        if (r.fTop >= clip.fBottom) { break; }
        if (rect.intersect(clip, r)) { done = false; break; }
        iter.next();
    }
}

SkRegion::Cliperator::Cliperator(const SkRegion& rgn, const SkIRect& clip)
        : fIter(rgn), fClip(clip), fDone(true) {
    advance_cliperator(fIter, fClip, fRect, fDone);
}

void SkRegion::Cliperator::next() {
    if (fDone) { return; }
    fDone = true;
    fIter.next();
    advance_cliperator(fIter, fClip, fRect, fDone);
}

SkRegion::Spanerator::Spanerator(const SkRegion& rgn, int y, int left, int right) : fDone(true) {
    SkDEBUGCODE(SkRegionPriv::Validate(rgn));
    const SkIRect& r = rgn.getBounds();
    if (!rgn.isEmpty() && y >= r.fTop && y < r.fBottom && right > r.fLeft && left < r.fRight) {
        if (rgn.isRect()) {
            fLeft = std::max(left, r.fLeft);
            fRight = std::min(right, r.fRight);
            fRuns = nullptr;
            fDone = false;
        } else {
            const RunType* base = rgn.fRunHead->readonly_runs();
            size_t off = 0;
            if (skia_rs_region_spanerator_init(base, static_cast<size_t>(rgn.fRunHead->fRunCount),
                                               y, left, right, &off)) {
                fRuns = base + off;
                fLeft = left;
                fRight = right;
                fDone = false;
            }
        }
    }
}

bool SkRegion::Spanerator::next(int* left, int* right) {
    if (fDone) { return false; }
    if (!fRuns) {
        fDone = true;
        if (left) { *left = fLeft; }
        if (right) { *right = fRight; }
        return true;
    }
    if (fRuns[0] >= fRight) { fDone = true; return false; }
    SkASSERT(fRuns[1] > fLeft);
    if (left) { *left = std::max(fLeft, fRuns[0]); }
    if (right) { *right = std::min(fRight, fRuns[1]); }
    fRuns += 2;
    return true;
}

void SkRegionPriv::VisitSpans(const SkRegion& rgn,
                              const std::function<void(const SkIRect&)>& visitor) {
    if (rgn.isEmpty()) { return; }
    if (rgn.isRect()) { visitor(rgn.getBounds()); return; }
    auto cb = [](const IRect* r, void* ctx) {
        (*static_cast<const std::function<void(const SkIRect&)>*>(ctx))(
                *reinterpret_cast<const SkIRect*>(r));
    };
    skia_rs_region_visit_spans(rgn.fRunHead->readonly_runs(),
                               static_cast<size_t>(rgn.fRunHead->fRunCount), cb,
                               const_cast<void*>(static_cast<const void*>(&visitor)));
}

class SkFlatRegion {
public:
    static const SkRegion::RunType* GetComplexRuns(const SkRegion& rgn, size_t* out_len) {
        if (!rgn.isComplex()) {
            *out_len = 0;
            return nullptr;
        }
        *out_len = static_cast<size_t>(rgn.fRunHead->fRunCount);
        return rgn.fRunHead->readonly_runs();
    }
};

namespace skia_rs_region_bridge {
const int32_t* get_complex_runs(const SkRegion& rgn, size_t* out_len) {
    return SkFlatRegion::GetComplexRuns(rgn, out_len);
}
}  // namespace skia_rs_region_bridge
