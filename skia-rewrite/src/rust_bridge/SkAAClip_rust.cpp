/*
 * Safe Rust bridge for src/core/SkAAClip.cpp (Layer 2.3 skia-rs-region).
 */

#include "src/core/SkAAClip.h"

#include "include/core/SkClipOp.h"
#include "include/core/SkPath.h"
#include "include/core/SkRegion.h"
#include "include/core/SkTypes.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMacros.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkColorData.h"
#include "src/core/SkMask.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkScan.h"
#include "src/rust_bridge/gen/skia_rs_region.h"

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>

static_assert(sizeof(SkIRect) == 16);

struct YOffset { int32_t fY; uint32_t fOffset; };
static_assert(sizeof(YOffset) == 8);

namespace {
#ifndef SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
#define SKIA_RS_U_IRect_anonymous_rs_SkIRect_b7e3a0
inline IRect* rs(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
#endif
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif

#ifdef SK_DEBUG
struct AutoAAClipValidate {
    SK_ONLY_STACK_ALLOCATABLE;
    const SkAAClip& fClip;
    AutoAAClipValidate(const SkAAClip& clip) : fClip(clip) { fClip.validate(); }
    ~AutoAAClipValidate() { fClip.validate(); }
};
#define AUTO_AACLIP_VALIDATE(clip) AutoAAClipValidate acv(clip)
#else
#define AUTO_AACLIP_VALIDATE(clip)
#endif
}  // namespace

struct SkAAClip::RunHead {
    std::atomic<int32_t> fRefCnt;
    int32_t fRowCount;
    size_t  fDataSize;

    YOffset* yoffsets() { return reinterpret_cast<YOffset*>(reinterpret_cast<char*>(this) + sizeof(RunHead)); }
    const YOffset* yoffsets() const { return reinterpret_cast<const YOffset*>(reinterpret_cast<const char*>(this) + sizeof(RunHead)); }
    uint8_t* data() { return reinterpret_cast<uint8_t*>(this->yoffsets() + fRowCount); }
    const uint8_t* data() const { return reinterpret_cast<const uint8_t*>(this->yoffsets() + fRowCount); }

    static RunHead* Alloc(int rowCount, size_t dataSize) {
        RunHead* head = static_cast<RunHead*>(sk_malloc_throw(
                sizeof(RunHead) + static_cast<size_t>(rowCount) * sizeof(YOffset) + dataSize));
        head->fRefCnt.store(1);
        head->fRowCount = rowCount;
        head->fDataSize = dataSize;
        return head;
    }

    static RunHead* AllocRect(const SkIRect& bounds) {
        SkASSERT(!bounds.isEmpty());
        int width = bounds.width();
        RunHead* head = RunHead::Alloc(1, skia_rs_aaclip_compute_row_size_for_width(width));
        head->yoffsets()->fY = bounds.height() - 1;
        head->yoffsets()->fOffset = 0;
        uint8_t* row = head->data();
        while (width > 0) {
            int n = std::min(width, 255);
            row[0] = static_cast<uint8_t>(n);
            row[1] = 0xFF;
            width -= n;
            row += 2;
        }
        return head;
    }
};

class SkAAClip::Builder {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    class Blitter final : public SkBlitter {
    public:
        SK_ONLY_STACK_ALLOCATABLE;
        explicit Blitter(AAClipBuilder* b) : fBuilder(b) {}
        void blitV(int x, int y, int h, SkAlpha a) override { skia_rs_aaclip_builder_blit_v(fBuilder, x, y, h, a); }
        void blitRect(int x, int y, int w, int h) override { skia_rs_aaclip_builder_blit_rect(fBuilder, x, y, w, h); }
        void blitAntiRect(int x, int y, int w, int h, SkAlpha la, SkAlpha ra) override {
            skia_rs_aaclip_builder_blit_anti_rect(fBuilder, x, y, w, h, la, ra);
        }
        void blitMask(const SkMask&, const SkIRect&) override { SK_ABORT("unexpected"); }
        void blitH(int x, int y, int w) override { skia_rs_aaclip_builder_blit_h(fBuilder, x, y, w); }
        void blitAntiH(int x, int y, const SkAlpha a[], const int16_t r[]) override {
            skia_rs_aaclip_builder_blit_anti_h(fBuilder, x, y, a, r);
        }
    private:
        AAClipBuilder* fBuilder;
    };

    static bool InstallBuf(SkAAClip* target, AAClipBuf* buf) {
        SkIRect bounds;
        const YOffset* yoffs = nullptr;
        const uint8_t* data = nullptr;
        size_t rowCount = 0, dataLen = 0;
        bool nonEmpty = skia_rs_aaclip_buf_info(buf, rs(&bounds), &yoffs, &rowCount, &data, &dataLen);
        if (!nonEmpty || rowCount == 0) {
            skia_rs_aaclip_buf_free(buf);
            return target->setEmpty();
        }
        RunHead* head = RunHead::Alloc(SkToInt(rowCount), dataLen);
        memcpy(head->yoffsets(), yoffs, rowCount * sizeof(YOffset));
        memcpy(head->data(), data, dataLen);
        skia_rs_aaclip_buf_free(buf);
        target->setEmpty();
        target->fBounds = bounds;
        target->fRunHead = head;
        target->validate();
        return true;
    }

    static bool BlitPath(SkAAClip* target, const SkIRect& bounds, const SkPath& path, bool doAA) {
        AAClipBuilder* b = skia_rs_aaclip_builder_new(rs(&bounds));
        Blitter blitter(b);
        SkRegion clip(bounds);
        SkPathRaw raw = SkPathPriv::Raw(path, SkResolveConvexity::kYes)
                                .value_or(SkPathRaw::Empty(path.getFillType()));
        if (doAA) { SkScan::AntiFillPath(raw, clip, &blitter, true); }
        else      { SkScan::FillPath(raw, clip, &blitter); }
        return InstallBuf(target, skia_rs_aaclip_builder_finish(b));
    }
};

// ===========================================================================
// SkAAClip
// ===========================================================================

SkAAClip::SkAAClip() : fBounds(SkIRect::MakeEmpty()), fRunHead(nullptr) {}
SkAAClip::SkAAClip(const SkAAClip& src) : fRunHead(nullptr) {
    SkDEBUGCODE(fBounds.setEmpty();)
    *this = src;
}
SkAAClip::~SkAAClip() { this->freeRuns(); }

SkAAClip& SkAAClip::operator=(const SkAAClip& src) {
    AUTO_AACLIP_VALIDATE(*this);
    src.validate();
    if (this != &src) {
        this->freeRuns();
        fBounds = src.fBounds;
        fRunHead = src.fRunHead;
        if (fRunHead) { fRunHead->fRefCnt++; }
    }
    return *this;
}

bool SkAAClip::setEmpty() {
    this->freeRuns();
    fBounds.setEmpty();
    fRunHead = nullptr;
    return false;
}

bool SkAAClip::setRect(const SkIRect& bounds) {
    if (bounds.isEmpty()) { return this->setEmpty(); }
    AUTO_AACLIP_VALIDATE(*this);
    this->freeRuns();
    fBounds = bounds;
    fRunHead = RunHead::AllocRect(bounds);
    return true;
}

bool SkAAClip::isRect() const {
    return !this->isEmpty() && skia_rs_aaclip_is_rect(
            rs(&fBounds), fRunHead->yoffsets(), static_cast<size_t>(fRunHead->fRowCount),
            fRunHead->data(), fRunHead->fDataSize);
}

bool SkAAClip::setRegion(const SkRegion& rgn) {
    if (rgn.isEmpty()) { return this->setEmpty(); }
    if (rgn.isRect())  { return this->setRect(rgn.getBounds()); }
    SkTDArray<SkIRect> rects;
    for (SkRegion::Iterator iter(rgn); !iter.done(); iter.next()) { rects.push_back(iter.rect()); }
    const SkIRect& bounds = rgn.getBounds();
    return Builder::InstallBuf(this, skia_rs_aaclip_from_region_rects(
            rs(&bounds), rs(rects.begin()), static_cast<size_t>(rects.size())));
}

bool SkAAClip::setPath(const SkPath& path, const SkIRect& clip, bool doAA) {
    AUTO_AACLIP_VALIDATE(*this);
    if (clip.isEmpty()) { return this->setEmpty(); }
    SkIRect ibounds;
    if (path.isInverseFillType()) {
        ibounds = clip;
    } else {
        path.getBounds().roundOut(&ibounds);
        if (ibounds.isEmpty64() || !ibounds.intersect(clip)) { return this->setEmpty(); }
    }
    return Builder::BlitPath(this, ibounds, path, doAA);
}

bool SkAAClip::op(const SkAAClip& other, SkClipOp op) {
    AUTO_AACLIP_VALIDATE(*this);
    if (this->isEmpty()) { return false; }
    SkIRect bounds = fBounds;
    if (op == SkClipOp::kDifference) {
        if (other.isEmpty() || !SkIRect::Intersects(fBounds, other.fBounds)) { return true; }
    } else {
        if (other.isEmpty() || !bounds.intersect(other.fBounds)) { return this->setEmpty(); }
    }
    return Builder::InstallBuf(this, skia_rs_aaclip_operate(
            rs(&bounds), rs(&fBounds), fRunHead->yoffsets(), static_cast<size_t>(fRunHead->fRowCount),
            fRunHead->data(), fRunHead->fDataSize,
            rs(&other.fBounds), other.fRunHead->yoffsets(), static_cast<size_t>(other.fRunHead->fRowCount),
            other.fRunHead->data(), other.fRunHead->fDataSize, static_cast<int32_t>(op)));
}

bool SkAAClip::op(const SkIRect& rect, SkClipOp op) {
    SkIRect pixelBounds = fBounds;
    if (!pixelBounds.intersect(rect)) {
        return op == SkClipOp::kDifference ? !this->isEmpty() : this->setEmpty();
    }
    if (pixelBounds == fBounds) {
        return op == SkClipOp::kDifference ? this->setEmpty() : !this->isEmpty();
    }
    if (op == SkClipOp::kIntersect && this->quickContains(pixelBounds)) {
        return this->setRect(pixelBounds);
    }
    SkAAClip clip;
    clip.setRect(rect);
    return this->op(clip, op);
}

bool SkAAClip::op(const SkRect& rect, SkClipOp op, bool doAA) {
    if (!doAA) { return this->op(rect.round(), op); }
    SkIRect pixelBounds = fBounds;
    if (!pixelBounds.intersect(rect.roundOut())) {
        return op == SkClipOp::kDifference ? !this->isEmpty() : this->setEmpty();
    }
    if (rect.contains(SkRect::Make(fBounds))) {
        return op == SkClipOp::kDifference ? this->setEmpty() : !this->isEmpty();
    }
    if (op == SkClipOp::kIntersect && this->quickContains(pixelBounds)) {
        return this->setPath(SkPath::Rect(rect), pixelBounds, /*doAA=*/true);
    }
    SkAAClip rectClip;
    rectClip.setPath(SkPath::Rect(rect),
                     op == SkClipOp::kDifference ? fBounds : pixelBounds, /*doAA=*/true);
    return this->op(rectClip, op);
}

bool SkAAClip::translate(int dx, int dy, SkAAClip* dst) const {
    if (!dst) { return !this->isEmpty(); }
    if (this->isEmpty()) { return dst->setEmpty(); }
    if (this != dst) {
        fRunHead->fRefCnt++;
        dst->freeRuns();
        dst->fRunHead = fRunHead;
        dst->fBounds = fBounds;
    }
    dst->fBounds.offset(dx, dy);
    return true;
}

void SkAAClip::freeRuns() {
    if (fRunHead) {
        SkASSERT(fRunHead->fRefCnt.load() >= 1);
        if (1 == fRunHead->fRefCnt--) { sk_free(fRunHead); }
    }
}

void SkAAClip::copyToMask(SkMaskBuilder* mask) const {
    mask->format() = SkMask::kA8_Format;
    if (this->isEmpty()) {
        mask->bounds().setEmpty();
        mask->image() = nullptr;
        mask->rowBytes() = 0;
        return;
    }
    mask->bounds() = fBounds;
    mask->rowBytes() = fBounds.width();
    mask->image() = SkMaskBuilder::AllocImage(mask->computeImageSize());
    skia_rs_aaclip_expand_to_mask(
            rs(&fBounds), fRunHead->yoffsets(), static_cast<size_t>(fRunHead->fRowCount),
            fRunHead->data(), fRunHead->fDataSize, mask->image(), mask->fRowBytes);
}

const uint8_t* SkAAClip::findRow(int y, int* lastYForRow) const {
    SkASSERT(fRunHead);
    size_t offset = 0;
    int32_t lastY = 0;
    if (!skia_rs_aaclip_find_row(rs(&fBounds), fRunHead->yoffsets(),
                                 static_cast<size_t>(fRunHead->fRowCount), y, &offset, &lastY)) {
        return nullptr;
    }
    if (lastYForRow) { *lastYForRow = lastY; }
    return fRunHead->data() + offset;
}

const uint8_t* SkAAClip::findX(const uint8_t data[], int x, int* initialCount) const {
    SkASSERT(x >= fBounds.fLeft && x < fBounds.fRight);
    size_t offset = 0;
    int32_t initCount = 0;
    skia_rs_aaclip_find_x(rs(&fBounds), data,
                          static_cast<size_t>((fRunHead->data() + fRunHead->fDataSize) - data),
                          x, &offset, &initCount);
    if (initialCount) { *initialCount = initCount; }
    return data + offset;
}

bool SkAAClip::quickContains(int left, int top, int right, int bottom) const {
    return !this->isEmpty() && skia_rs_aaclip_quick_contains(
            rs(&fBounds), fRunHead->yoffsets(), static_cast<size_t>(fRunHead->fRowCount),
            fRunHead->data(), fRunHead->fDataSize, left, top, right, bottom);
}

bool SkAAClip::trimTopBottom() {
    if (this->isEmpty()) { return false; }
    this->validate();
    RunHead* head = fRunHead;
    const int32_t oldRowCount = head->fRowCount;
    const uint8_t* oldData = head->data();
    int32_t rowCount = oldRowCount;
    if (!skia_rs_aaclip_trim_top_bottom(rs(&fBounds), head->yoffsets(), &rowCount, oldData, head->fDataSize)) {
        return this->setEmpty();
    }
    if (rowCount < oldRowCount) {
        memmove(head->yoffsets() + rowCount, oldData, head->fDataSize);
        head->fRowCount = rowCount;
    }
    this->validate();
    return true;
}

bool SkAAClip::trimLeftRight() {
    if (this->isEmpty()) { return false; }
    AUTO_AACLIP_VALIDATE(*this);
    if (!skia_rs_aaclip_trim_left_right(rs(&fBounds), fRunHead->yoffsets(),
                                        static_cast<size_t>(fRunHead->fRowCount),
                                        fRunHead->data(), fRunHead->fDataSize)) {
        return this->setEmpty();
    }
    return true;
}

bool SkAAClip::trimBounds() {
    if (this->isEmpty()) { return false; }
    SkASSERT(fRunHead->fRowCount > 0);
    const YOffset& lastY = fRunHead->yoffsets()[fRunHead->fRowCount - 1];
    SkASSERT(lastY.fY + 1 <= fBounds.height());
    fBounds.fBottom = fBounds.fTop + lastY.fY + 1;
    SkASSERT(!fBounds.isEmpty());
    return this->trimTopBottom() && this->trimLeftRight();
}

#ifdef SK_DEBUG
void SkAAClip::validate() const {
    if (!fRunHead) { SkASSERT(fBounds.isEmpty()); return; }
    SkASSERT(skia_rs_aaclip_validate(rs(&fBounds), fRunHead->yoffsets(),
                                     static_cast<size_t>(fRunHead->fRowCount),
                                     fRunHead->data(), fRunHead->fDataSize));
}

void SkAAClip::debug(bool compress_y) const {
    if (this->isEmpty()) { return; }
    const int width = fBounds.width();
    const YOffset* yoffs = fRunHead->yoffsets();
    int top = fBounds.fTop;
    for (int r = 0; r < fRunHead->fRowCount; ++r) {
        int bot = fBounds.fTop + yoffs[r].fY + 1;
        const uint8_t* row = fRunHead->data() + yoffs[r].fOffset;
        auto dumpRow = [&](int repeat) {
            if (repeat) { SkDebugf("*%d ", repeat); }
            for (int w = width; w > 0; row += 2) {
                for (int i = 0; i < row[0]; ++i) { SkDebugf("%02X ", row[1]); }
                w -= row[0];
            }
            SkDebugf("\n");
        };
        if (compress_y) { dumpRow(bot - top + 1); }
        else { for (int y = top; y < bot; ++y) { const uint8_t* saved = row; dumpRow(0); row = saved; } }
        top = bot;
    }
}
#endif

// ===========================================================================
// SkAAClipBlitter
// ===========================================================================

SkAAClipBlitter::~SkAAClipBlitter() = default;

void SkAAClipBlitter::ensureRunsAndAA() {
    if (!fScanlineScratch) {
        int count = fAAClipBounds.width() + 1;
        fScanlineScratch.reset(sk_malloc_throw(static_cast<size_t>(count) * sizeof(SkPMColor)));
        fRuns = static_cast<int16_t*>(fScanlineScratch.get());
        fAA = reinterpret_cast<SkAlpha*>(fRuns + count);
    }
}

void SkAAClipBlitter::blitH(int x, int y, int width) {
    SkASSERT(width > 0 && fAAClipBounds.contains(x, y) && fAAClipBounds.contains(x + width - 1, y));
    int initialCount;
    const uint8_t* row = fAAClip->findX(fAAClip->findRow(y), x, &initialCount);
    if (initialCount >= width) {
        if (row[1] == 0)    { return; }
        if (row[1] == 0xFF) { fBlitter->blitH(x, y, width); return; }
    }
    this->ensureRunsAndAA();
    const uint8_t* end = fAAClip->fRunHead->data() + fAAClip->fRunHead->fDataSize;
    skia_rs_aaclip_expand_to_runs(row, static_cast<size_t>(end - row), initialCount, width, fRuns, fAA);
    fBlitter->blitAntiH(x, y, fAA, fRuns);
}

void SkAAClipBlitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    int initialCount;
    const uint8_t* row = fAAClip->findX(fAAClip->findRow(y), x, &initialCount);
    this->ensureRunsAndAA();
    const uint8_t* end = fAAClip->fRunHead->data() + fAAClip->fRunHead->fDataSize;
    skia_rs_aaclip_merge_anti_h(row, static_cast<size_t>(end - row), initialCount,
                                aa, runs, fAA, fRuns, fAAClipBounds.width());
    fBlitter->blitAntiH(x, y, fAA, fRuns);
}

void SkAAClipBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    if (fAAClip->quickContains(x, y, x + 1, y + height)) {
        fBlitter->blitV(x, y, height, alpha);
        return;
    }
    for (;;) {
        int lastY SK_INIT_TO_AVOID_WARNING;
        const uint8_t* row = fAAClip->findRow(y, &lastY);
        int dy = std::min(lastY - y + 1, height);
        height -= dy;
        SkAlpha newAlpha = SkMulDiv255Round(alpha, fAAClip->findX(row, x)[1]);
        if (newAlpha) { fBlitter->blitV(x, y, dy, newAlpha); }
        SkASSERT(height >= 0);
        if (height <= 0) { break; }
        y = lastY + 1;
    }
}

void SkAAClipBlitter::blitRect(int x, int y, int width, int height) {
    if (fAAClip->quickContains(x, y, x + width, y + height)) {
        fBlitter->blitRect(x, y, width, height);
        return;
    }
    while (--height >= 0) { this->blitH(x, y++, width); }
}

void SkAAClipBlitter::blitMask(const SkMask& origMask, const SkIRect& clip) {
    SkASSERT(fAAClip->getBounds().contains(clip));
    if (fAAClip->quickContains(clip)) { fBlitter->blitMask(origMask, clip); return; }

    const SkMask* mask = &origMask;
    SkMaskBuilder grayMask;
    if (SkMask::kBW_Format == origMask.fFormat) {
        grayMask.format() = SkMask::kA8_Format;
        grayMask.bounds() = origMask.fBounds;
        grayMask.rowBytes() = origMask.fBounds.width();
        grayMask.image() = reinterpret_cast<uint8_t*>(
                fGrayMaskScratch.reset(grayMask.computeImageSize(), SkAutoMalloc::kReuse_OnShrink));
        skia_rs_aaclip_upscale_bw_to_a8(origMask.fImage, origMask.fRowBytes, grayMask.image(),
                                        grayMask.fRowBytes, origMask.fBounds.width(), origMask.fBounds.height());
        mask = &grayMask;
    }

    this->ensureRunsAndAA();
    const void* src = mask->getAddr(clip.fLeft, clip.fTop);
    const size_t srcRB = mask->fRowBytes;
    const int width = clip.width();
    const bool isLCD16 = (mask->fFormat == SkMask::kLCD16_Format);
    const uint8_t* dataEnd = fAAClip->fRunHead->data() + fAAClip->fRunHead->fDataSize;

    SkMaskBuilder rowMask;
    rowMask.format() = SkMask::k3D_Format == mask->fFormat ? SkMask::kA8_Format : mask->fFormat;
    rowMask.bounds().fLeft = clip.fLeft;
    rowMask.bounds().fRight = clip.fRight;
    rowMask.rowBytes() = mask->fRowBytes;
    rowMask.image() = static_cast<uint8_t*>(fScanlineScratch.get());

    int y = clip.fTop;
    const int stopY = y + clip.height();
    do {
        int localStopY SK_INIT_TO_AVOID_WARNING;
        const uint8_t* row = fAAClip->findRow(y, &localStopY);
        localStopY = std::min(localStopY + 1, stopY);
        int initialCount;
        row = fAAClip->findX(row, clip.fLeft, &initialCount);
        const size_t rowLen = static_cast<size_t>(dataEnd - row);
        do {
            if (isLCD16) {
                skia_rs_aaclip_merge_mask_row_u16(static_cast<const uint16_t*>(src), width, row,
                                                  rowLen, initialCount,
                                                  reinterpret_cast<uint16_t*>(rowMask.image()));
            } else {
                skia_rs_aaclip_merge_mask_row_u8(static_cast<const uint8_t*>(src), width, row,
                                                 rowLen, initialCount, rowMask.image());
            }
            rowMask.bounds().fTop = y;
            rowMask.bounds().fBottom = y + 1;
            fBlitter->blitMask(rowMask, rowMask.fBounds);
            src = static_cast<const char*>(src) + srcRB;
        } while (++y < localStopY);
    } while (y < stopY);
}
