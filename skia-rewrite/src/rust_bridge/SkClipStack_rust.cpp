/*
 * Safe Rust bridge for src/core/SkClipStack.cpp (Layer 2.3 skia-rs-region).
 */

#include "src/core/SkClipStack.h"

#include "include/core/SkBlendMode.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkScalar.h"
#include "include/private/SkDebug.h"
#include "src/core/SkRectPriv.h"
#include "src/rust_bridge/gen/skia_rs_region.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <new>
#include <utility>

static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == 16);

struct PriorBoundInfo {
    SkRect finite_bound;
    int32_t finite_bound_type;
    bool is_intersection_of_rects;
    SkRect device_space_rect;
    bool do_aa;
};
static_assert(sizeof(PriorBoundInfo) == 44);

struct BoundUpdateResult {
    SkRect finite_bound;
    int32_t finite_bound_type;
    bool is_intersection_of_rects;
    uint32_t gen_id;
    bool became_empty;
};
static_assert(sizeof(BoundUpdateResult) == 32);

namespace {
#ifndef SKIA_RS_U_Rect_anonymous_rs_SkRect_b91a11
#define SKIA_RS_U_Rect_anonymous_rs_SkRect_b91a11
inline Rect* rs(SkRect* r) { return reinterpret_cast<Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
#define SKIA_RS_U_const_Rect_anonymous_rs_const_SkRect_904862
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
#define SKIA_RS_U_const_IRect_anonymous_rs_const_SkIRect_e89832
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
#define SKIA_RS_U_SkRect_anonymous_from_rs_const_Rect_6fb8e0
inline SkRect from_rs(const Rect& r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
}  // namespace

// ===========================================================================
// SkClipStack::Element
// ===========================================================================

SkClipStack::Element::Element(const Element& that)
        : fSaveCount(that.fSaveCount)
        , fOp(that.fOp)
        , fDeviceSpaceType(that.fDeviceSpaceType)
        , fDoAA(that.fDoAA)
        , fIsReplace(that.fIsReplace)
        , fFiniteBoundType(that.fFiniteBoundType)
        , fFiniteBound(that.fFiniteBound)
        , fIsIntersectionOfRects(that.fIsIntersectionOfRects)
        , fGenID(that.fGenID) {
    switch (that.getDeviceSpaceType()) {
        case DeviceSpaceType::kEmpty:
            fDeviceSpaceRRect.setEmpty();
            break;
        case DeviceSpaceType::kRect:
        case DeviceSpaceType::kRRect:
            fDeviceSpaceRRect = that.fDeviceSpaceRRect;
            break;
        case DeviceSpaceType::kPath:
            fDeviceSpacePath = that.getDeviceSpacePath();
            break;
        case DeviceSpaceType::kShader:
            fShader = that.fShader;
            break;
    }
}

SkClipStack::Element::~Element() = default;

bool SkClipStack::Element::operator==(const Element& e) const {
    if (this == &e) { return true; }
    if (fOp != e.fOp || fDeviceSpaceType != e.fDeviceSpaceType ||
        fDoAA != e.fDoAA || fIsReplace != e.fIsReplace || fSaveCount != e.fSaveCount) {
        return false;
    }
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kShader: return this->getShader() == e.getShader();
        case DeviceSpaceType::kPath:   return this->getDeviceSpacePath() == e.getDeviceSpacePath();
        case DeviceSpaceType::kRRect:  return fDeviceSpaceRRect == e.fDeviceSpaceRRect;
        case DeviceSpaceType::kRect:   return this->getDeviceSpaceRect() == e.getDeviceSpaceRect();
        case DeviceSpaceType::kEmpty:  return true;
        default: SkDEBUGFAIL("Unexpected type."); return false;
    }
}

const SkRect& SkClipStack::Element::getBounds() const {
    static const SkRect kEmpty = {0, 0, 0, 0};
    static const SkRect kInfinite = SkRectPriv::MakeLargeS32();
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kRect:
        case DeviceSpaceType::kRRect:  return fDeviceSpaceRRect.getBounds();
        case DeviceSpaceType::kPath:   return fDeviceSpacePath->getBounds();
        case DeviceSpaceType::kShader: return kInfinite;
        case DeviceSpaceType::kEmpty:  return kEmpty;
        default: SkDEBUGFAIL("Unexpected type."); return kEmpty;
    }
}

bool SkClipStack::Element::contains(const SkRect& rect) const {
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kRect:  return this->getDeviceSpaceRect().contains(rect);
        case DeviceSpaceType::kRRect: return fDeviceSpaceRRect.contains(rect);
        case DeviceSpaceType::kPath:  return fDeviceSpacePath->conservativelyContainsRect(rect);
        case DeviceSpaceType::kEmpty:
        case DeviceSpaceType::kShader: return false;
        default: SkDEBUGFAIL("Unexpected type."); return false;
    }
}

bool SkClipStack::Element::contains(const SkRRect& rrect) const {
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kRect:  return this->getDeviceSpaceRect().contains(rrect.getBounds());
        case DeviceSpaceType::kRRect: return fDeviceSpaceRRect.contains(rrect.getBounds()) || rrect == fDeviceSpaceRRect;
        case DeviceSpaceType::kPath:  return fDeviceSpacePath->conservativelyContainsRect(rrect.getBounds());
        case DeviceSpaceType::kEmpty:
        case DeviceSpaceType::kShader: return false;
        default: SkDEBUGFAIL("Unexpected type."); return false;
    }
}

void SkClipStack::Element::initCommon(int saveCount, SkClipOp op, bool doAA) {
    fSaveCount = saveCount;
    fOp = op;
    fDoAA = doAA;
    fIsReplace = false;
    fFiniteBoundType = kInsideOut_BoundsType;
    fFiniteBound.setEmpty();
    fIsIntersectionOfRects = false;
    fGenID = kInvalidGenID;
}

void SkClipStack::Element::initRect(int saveCount, const SkRect& rect, const SkMatrix& m,
                                    SkClipOp op, bool doAA) {
    if (m.rectStaysRect()) {
        SkRect devRect;
        m.mapRect(&devRect, rect);
        fDeviceSpaceRRect.setRect(devRect);
        fDeviceSpaceType = DeviceSpaceType::kRect;
        this->initCommon(saveCount, op, doAA);
        return;
    }
    this->initAsPath(saveCount, SkPath::Rect(rect), m, op, doAA);
}

void SkClipStack::Element::initRRect(int saveCount, const SkRRect& rrect, const SkMatrix& m,
                                     SkClipOp op, bool doAA) {
    if (auto rr = rrect.transform(m)) {
        fDeviceSpaceRRect = *rr;
        SkRRect::Type type = fDeviceSpaceRRect.getType();
        fDeviceSpaceType = (SkRRect::kRect_Type == type || SkRRect::kEmpty_Type == type)
                                   ? DeviceSpaceType::kRect
                                   : DeviceSpaceType::kRRect;
        this->initCommon(saveCount, op, doAA);
        return;
    }
    this->initAsPath(saveCount, SkPath::RRect(rrect), m, op, doAA);
}

void SkClipStack::Element::initPath(int saveCount, const SkPath& path, const SkMatrix& m,
                                    SkClipOp op, bool doAA) {
    if (!path.isInverseFillType()) {
        SkRect r;
        if (path.isRect(&r)) { this->initRect(saveCount, r, m, op, doAA); return; }
        if (path.isOval(&r)) {
            this->initRRect(saveCount, SkRRect::MakeOval(r), m, op, doAA);
            return;
        }
    }
    this->initAsPath(saveCount, path, m, op, doAA);
}

void SkClipStack::Element::initAsPath(int saveCount, const SkPath& path, const SkMatrix& m,
                                      SkClipOp op, bool doAA) {
    SkPathBuilder builder(path);
    builder.transform(m);
    builder.setIsVolatile(true);
    fDeviceSpacePath = builder.detach();
    fDeviceSpaceType = DeviceSpaceType::kPath;
    this->initCommon(saveCount, op, doAA);
}

void SkClipStack::Element::initShader(int saveCount, sk_sp<SkShader> shader) {
    SkASSERT(shader);
    fDeviceSpaceType = DeviceSpaceType::kShader;
    fShader = std::move(shader);
    this->initCommon(saveCount, SkClipOp::kIntersect, false);
}

void SkClipStack::Element::initReplaceRect(int saveCount, const SkRect& rect, bool doAA) {
    fDeviceSpaceRRect.setRect(rect);
    fDeviceSpaceType = DeviceSpaceType::kRect;
    this->initCommon(saveCount, SkClipOp::kIntersect, doAA);
    fIsReplace = true;
}

SkPath SkClipStack::Element::asDeviceSpacePath() const {
    SkPathBuilder builder;
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kEmpty:  break;
        case DeviceSpaceType::kRect:   builder.addRect(this->getDeviceSpaceRect()); break;
        case DeviceSpaceType::kRRect:  builder.addRRect(fDeviceSpaceRRect); break;
        case DeviceSpaceType::kPath:   return *fDeviceSpacePath;
        case DeviceSpaceType::kShader: builder.addRect(SkRectPriv::MakeLargeS32()); break;
    }
    return builder.detach();
}

void SkClipStack::Element::setEmpty() {
    fDeviceSpaceType = DeviceSpaceType::kEmpty;
    fFiniteBound.setEmpty();
    fFiniteBoundType = kNormal_BoundsType;
    fIsIntersectionOfRects = false;
    fDeviceSpaceRRect.setEmpty();
    fDeviceSpacePath.reset();
    fShader.reset();
    fGenID = kEmptyGenID;
    SkDEBUGCODE(this->checkEmpty();)
}

void SkClipStack::Element::checkEmpty() const {
    SkASSERT(fFiniteBound.isEmpty() && kNormal_BoundsType == fFiniteBoundType &&
             !fIsIntersectionOfRects && kEmptyGenID == fGenID &&
             fDeviceSpaceRRect.isEmpty() && !fDeviceSpacePath.has_value() && !fShader);
}

bool SkClipStack::Element::canBeIntersectedInPlace(int saveCount, SkClipOp op) const {
    return skia_rs_clip_stack_can_be_intersected_in_place(
            static_cast<int32_t>(fDeviceSpaceType), fSaveCount,
            static_cast<int32_t>(fOp), fIsReplace, saveCount, static_cast<int32_t>(op));
}

bool SkClipStack::Element::rectRectIntersectAllowed(const SkRect& newR, bool newAA) const {
    SkASSERT(DeviceSpaceType::kRect == fDeviceSpaceType);
    const SkRect& r = this->getDeviceSpaceRect();
    return skia_rs_clip_stack_rect_rect_intersect_allowed(rs(&r), fDoAA, rs(&newR), newAA);
}

void SkClipStack::Element::combineBoundsDiff(FillCombo combination, const SkRect& prevFinite) {
    int32_t bt = static_cast<int32_t>(fFiniteBoundType);
    skia_rs_clip_stack_combine_bounds_diff(
            static_cast<int32_t>(combination), rs(&prevFinite), rs(&fFiniteBound), &bt, &fGenID);
    fFiniteBoundType = static_cast<BoundsType>(bt);
}

void SkClipStack::Element::combineBoundsIntersection(int combination, const SkRect& prevFinite) {
    int32_t bt = static_cast<int32_t>(fFiniteBoundType);
    bool becameEmpty = skia_rs_clip_stack_combine_bounds_intersection(
            combination, rs(&prevFinite), rs(&fFiniteBound), &bt);
    fFiniteBoundType = static_cast<BoundsType>(bt);
    if (becameEmpty) { this->setEmpty(); }
}

void SkClipStack::Element::updateBoundAndGenID(const Element* prior) {
    PriorBoundInfo priorInfo;
    const PriorBoundInfo* priorPtr = nullptr;
    if (prior) {
        priorInfo = {
            prior->fFiniteBound, static_cast<int32_t>(prior->fFiniteBoundType),
            prior->fIsIntersectionOfRects,
            prior->fDeviceSpaceType == DeviceSpaceType::kRect ? prior->getDeviceSpaceRect()
                                                              : SkRect::MakeEmpty(),
            prior->fDoAA,
        };
        priorPtr = &priorInfo;
    }
    const SkRect& bounds = this->getBounds();
    BoundUpdateResult res;
    skia_rs_clip_stack_compute_bound_and_gen_id(
            static_cast<int32_t>(fDeviceSpaceType), rs(&bounds), static_cast<int32_t>(fOp),
            fDoAA, fIsReplace, this->isInverseFilled(), priorPtr, &res);
    if (res.became_empty) {
        this->setEmpty();
    } else {
        fFiniteBound = res.finite_bound;
        fFiniteBoundType = static_cast<BoundsType>(res.finite_bound_type);
        fIsIntersectionOfRects = res.is_intersection_of_rects;
        fGenID = res.gen_id;
    }
}

// ===========================================================================
// SkClipStack
// ===========================================================================

static const int kDefaultElementAllocCnt = 8;

SkClipStack::SkClipStack() : fDeque(sizeof(Element), kDefaultElementAllocCnt), fSaveCount(0) {}
SkClipStack::SkClipStack(void* storage, size_t size)
    : fDeque(sizeof(Element), storage, size, kDefaultElementAllocCnt), fSaveCount(0) {}
SkClipStack::SkClipStack(const SkClipStack& b) : fDeque(sizeof(Element), kDefaultElementAllocCnt) {
    *this = b;
}
SkClipStack::~SkClipStack() { reset(); }

SkClipStack& SkClipStack::operator=(const SkClipStack& b) {
    if (this == &b) { return *this; }
    reset();
    fSaveCount = b.fSaveCount;
    SkDeque::F2BIter recIter(b.fDeque);
    while (const auto* element = static_cast<const Element*>(recIter.next())) {
        new (fDeque.push_back()) Element(*element);
    }
    return *this;
}

bool SkClipStack::operator==(const SkClipStack& b) const {
    if (this->getTopmostGenID() == b.getTopmostGenID()) { return true; }
    if (fSaveCount != b.fSaveCount || fDeque.count() != b.fDeque.count()) { return false; }
    SkDeque::F2BIter myIter(fDeque), bIter(b.fDeque);
    const Element *myElem = static_cast<const Element*>(myIter.next()),
                  *bElem = static_cast<const Element*>(bIter.next());
    while (myElem && bElem) {
        if (*myElem != *bElem) { return false; }
        myElem = static_cast<const Element*>(myIter.next());
        bElem = static_cast<const Element*>(bIter.next());
    }
    return myElem == nullptr && bElem == nullptr;
}

void SkClipStack::reset() {
    while (!fDeque.empty()) {
        static_cast<Element*>(fDeque.back())->~Element();
        fDeque.pop_back();
    }
    fSaveCount = 0;
}

void SkClipStack::save() { fSaveCount += 1; }
void SkClipStack::restore() { fSaveCount -= 1; restoreTo(fSaveCount); }

void SkClipStack::restoreTo(int saveCount) {
    while (!fDeque.empty()) {
        Element* element = static_cast<Element*>(fDeque.back());
        if (element->fSaveCount <= saveCount) { break; }
        element->~Element();
        fDeque.pop_back();
    }
}

SkRect SkClipStack::bounds(const SkIRect& deviceBounds) const {
    SkRect r;
    BoundsType bt;
    this->getBounds(&r, &bt);
    return from_rs(skia_rs_clip_stack_compute_clipped_bounds(
            rs(&r), static_cast<int32_t>(bt), rs(&deviceBounds)));
}

bool SkClipStack::isEmpty(const SkIRect& r) const { return this->bounds(r).isEmpty(); }

void SkClipStack::getBounds(SkRect* canvFiniteBound, BoundsType* boundType,
                            bool* isIntersectionOfRects) const {
    SkASSERT(canvFiniteBound && boundType);
    const Element* element = static_cast<const Element*>(fDeque.back());
    if (!element) {
        canvFiniteBound->setEmpty();
        *boundType = kInsideOut_BoundsType;
        if (isIntersectionOfRects) { *isIntersectionOfRects = false; }
        return;
    }
    *canvFiniteBound = element->fFiniteBound;
    *boundType = element->fFiniteBoundType;
    if (isIntersectionOfRects) { *isIntersectionOfRects = element->fIsIntersectionOfRects; }
}

namespace {
template <typename Shape>
bool clip_stack_quick_contains(const SkClipStack& stack, const Shape& shape,
                               const SkRect& shapeBounds) {
    SkClipStack::Iter iter(stack, SkClipStack::Iter::kTop_IterStart);
    while (const SkClipStack::Element* e = iter.prev()) {
        if (SkClipOp::kIntersect != e->getOp() && !e->isReplaceOp()) { return false; }
        if (e->isInverseFilled() ? SkRect::Intersects(e->getBounds(), shapeBounds)
                                 : !e->contains(shape)) {
            return false;
        }
        if (e->isReplaceOp()) { break; }
    }
    return true;
}
}  // namespace

bool SkClipStack::internalQuickContains(const SkRect& rect) const {
    return clip_stack_quick_contains(*this, rect, rect);
}
bool SkClipStack::internalQuickContains(const SkRRect& rrect) const {
    return clip_stack_quick_contains(*this, rrect, rrect.getBounds());
}

void SkClipStack::pushElement(const Element& element) {
    SkDeque::Iter iter(fDeque, SkDeque::Iter::kBack_IterStart);
    Element* prior = static_cast<Element*>(iter.prev());
    const SkRect& newBounds = element.getBounds();
    const SkRect priorBounds = prior ? prior->getBounds() : SkRect::MakeEmpty();

    PushDecision decision = skia_rs_clip_stack_decide_push(
            prior != nullptr,
            prior ? static_cast<int32_t>(prior->fDeviceSpaceType) : 0,
            prior ? prior->fSaveCount : 0,
            prior ? static_cast<int32_t>(prior->fOp) : 0,
            prior ? prior->fIsReplace : false,
            prior ? prior->fDoAA : false,
            rs(&priorBounds),
            fSaveCount,
            static_cast<int32_t>(element.fDeviceSpaceType),
            static_cast<int32_t>(element.fOp),
            element.fIsReplace, element.fDoAA, rs(&newBounds));

    switch (decision.action) {
        case PushAction_NoOp:
            SkDEBUGCODE(prior->checkEmpty();)
            return;
        case PushAction_MergeShaders:
            prior->fShader = SkShaders::Blend(SkBlendMode::kSrcIn, element.fShader, prior->fShader);
            prior->updateBoundAndGenID(static_cast<Element*>(iter.prev()));
            return;
        case PushAction_MergeRects:
            prior->fDeviceSpaceRRect.setRect(from_rs(decision.merged_rect));
            prior->fDoAA = element.isAA();
            prior->updateBoundAndGenID(static_cast<Element*>(iter.prev()));
            return;
        case PushAction_SetPriorEmpty:
            prior->setEmpty();
            return;
        case PushAction_ReplaceAndPush:
            this->restoreTo(fSaveCount - 1);
            prior = static_cast<Element*>(fDeque.back());
            break;
        case PushAction_Push:
        default:
            break;
    }

    Element* newElement = new (fDeque.push_back()) Element(element);
    newElement->updateBoundAndGenID(prior);
}

void SkClipStack::clipRRect(const SkRRect& rrect, const SkMatrix& m, SkClipOp op, bool doAA) {
    this->pushElement(Element(fSaveCount, rrect, m, op, doAA));
}
void SkClipStack::clipRect(const SkRect& rect, const SkMatrix& m, SkClipOp op, bool doAA) {
    this->pushElement(Element(fSaveCount, rect, m, op, doAA));
}
void SkClipStack::clipPath(const SkPath& path, const SkMatrix& m, SkClipOp op, bool doAA) {
    this->pushElement(Element(fSaveCount, path, m, op, doAA));
}
void SkClipStack::clipShader(sk_sp<SkShader> shader) {
    this->pushElement(Element(fSaveCount, std::move(shader)));
}
void SkClipStack::replaceClip(const SkRect& rect, bool doAA) {
    this->pushElement(Element(fSaveCount, rect, doAA));
}

void SkClipStack::clipEmpty() {
    Element* element = static_cast<Element*>(fDeque.back());
    if (element && element->canBeIntersectedInPlace(fSaveCount, SkClipOp::kIntersect)) {
        element->setEmpty();
    }
    new (fDeque.push_back()) Element(fSaveCount);
    static_cast<Element*>(fDeque.back())->fGenID = kEmptyGenID;
}

// ===========================================================================
// SkClipStack::Iter & Queries
// ===========================================================================

SkClipStack::Iter::Iter() : fStack(nullptr) {}
SkClipStack::Iter::Iter(const SkClipStack& stack, IterStart startLoc) : fStack(&stack) {
    this->reset(stack, startLoc);
}
const SkClipStack::Element* SkClipStack::Iter::next() {
    return static_cast<const Element*>(fIter.next());
}
const SkClipStack::Element* SkClipStack::Iter::prev() {
    return static_cast<const Element*>(fIter.prev());
}

const SkClipStack::Element* SkClipStack::Iter::skipToTopmost(SkClipOp op) {
    if (!fStack) { return nullptr; }
    fIter.reset(fStack->fDeque, SkDeque::Iter::kBack_IterStart);
    const Element* element = nullptr;
    for (element = static_cast<const Element*>(fIter.prev()); element;
         element = static_cast<const Element*>(fIter.prev())) {
        if (op == element->fOp) {
            if (!fIter.next()) { fIter.reset(fStack->fDeque, SkDeque::Iter::kFront_IterStart); }
            break;
        }
    }
    if (!element) { fIter.reset(fStack->fDeque, SkDeque::Iter::kFront_IterStart); }
    return this->next();
}

void SkClipStack::Iter::reset(const SkClipStack& stack, IterStart startLoc) {
    fStack = &stack;
    fIter.reset(stack.fDeque, static_cast<SkDeque::Iter::IterStart>(startLoc));
}

void SkClipStack::getConservativeBounds(int offsetX, int offsetY, int maxWidth, int maxHeight,
                                        SkRect* devBounds, bool* isIntersectionOfRects) const {
    SkASSERT(devBounds);
    SkRect temp;
    BoundsType boundType;
    this->getBounds(&temp, &boundType, isIntersectionOfRects);
    *devBounds = from_rs(skia_rs_clip_stack_compute_conservative_bounds(
            rs(&temp), static_cast<int32_t>(boundType), offsetX, offsetY, maxWidth, maxHeight));
}

bool SkClipStack::isRRect(const SkRect& bounds, SkRRect* rrect, bool* aa) const {
    const Element* back = static_cast<const Element*>(fDeque.back());
    if (!back) { return false; }
    if (back->fIsIntersectionOfRects && back->fFiniteBoundType == BoundsType::kNormal_BoundsType) {
        rrect->setRect(back->fFiniteBound);
        *aa = back->isAA();
        return true;
    }
    if (back->getDeviceSpaceType() != Element::DeviceSpaceType::kRect &&
        back->getDeviceSpaceType() != Element::DeviceSpaceType::kRRect) {
        return false;
    }
    if (back->isReplaceOp()) {
        *rrect = back->asDeviceSpaceRRect();
        *aa = back->isAA();
        return true;
    }
    if (back->getOp() == SkClipOp::kIntersect) {
        SkRect backBounds;
        if (!backBounds.intersect(bounds, back->asDeviceSpaceRRect().rect())) { return false; }
        int cnt = fDeque.count();
        if (cnt > 17) { return false; }
        if (cnt > 1) {
            SkDeque::Iter iter(fDeque, SkDeque::Iter::kBack_IterStart);
            SkAssertResult(static_cast<const Element*>(iter.prev()) == back);
            while (const Element* prior = static_cast<const Element*>(iter.prev())) {
                if ((prior->getOp() != SkClipOp::kIntersect && !prior->isReplaceOp()) ||
                    !prior->contains(backBounds)) {
                    return false;
                }
                if (prior->isReplaceOp()) { break; }
            }
        }
        *rrect = back->asDeviceSpaceRRect();
        *aa = back->isAA();
        return true;
    }
    return false;
}

uint32_t SkClipStack::GetNextGenID() { return skia_rs_clip_stack_next_gen_id(); }

uint32_t SkClipStack::getTopmostGenID() const {
    if (fDeque.empty()) {
        return skia_rs_clip_stack_compute_topmost_gen_id(true, 0, 0, nullptr, 0);
    }
    const Element* back = static_cast<const Element*>(fDeque.back());
    return skia_rs_clip_stack_compute_topmost_gen_id(
            false, static_cast<int32_t>(back->fDeviceSpaceType),
            static_cast<int32_t>(back->fFiniteBoundType), rs(&back->fFiniteBound), back->getGenID());
}

#ifdef SK_DEBUG
void SkClipStack::Element::dump() const {
    static constexpr auto kTypeStrings = std::to_array<const char*>({"empty", "rect", "rrect", "path", "shader"});
    static_assert(std::size(kTypeStrings) == kTypeCnt, "enum mismatch");
    const char* opName = this->isReplaceOp() ? "replace" :
            (fOp == SkClipOp::kDifference ? "difference" : "intersect");
    SkDebugf("Type: %s, Op: %s, AA: %s, Save Count: %d\n", kTypeStrings[(int)fDeviceSpaceType],
             opName, (fDoAA ? "yes" : "no"), fSaveCount);
    switch (fDeviceSpaceType) {
        case DeviceSpaceType::kEmpty:  SkDebugf("\n"); break;
        case DeviceSpaceType::kRect:   this->getDeviceSpaceRect().dump(); SkDebugf("\n"); break;
        case DeviceSpaceType::kRRect:  this->getDeviceSpaceRRect().dump(); SkDebugf("\n"); break;
        case DeviceSpaceType::kPath:   this->getDeviceSpacePath().dump(nullptr, false); break;
        case DeviceSpaceType::kShader: break;
    }
}

void SkClipStack::dump() const {
    B2TIter iter(*this);
    while (const Element* e = iter.next()) { e->dump(); SkDebugf("\n"); }
}
#endif
