/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering: ClipStack, ClipAtlasManager.

#include "src/gpu/graphite/ClipAtlasManager.h"
#include "src/gpu/graphite/ClipStack.h"

#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStrokeRec.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "src/core/SkAutoPixmapStorage.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkVx.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/Device.h"
#include "src/gpu/graphite/ProxyCache.h"
#include "src/gpu/graphite/RasterPathUtils.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/geom/BoundsManager.h"
#include "src/gpu/graphite/geom/EdgeAAQuad.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/NonMSAAClip.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/rust_bridge/gen/skia_rs_graphite_device.h"

#include <algorithm>
#include <atomic>
#include <cstdint>
#include <cstring>
#include <utility>

namespace {

#ifndef SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
#define SKIA_RS_U_FfiGraphiteRect_anonymous_to_rs_grect_const_skgp_e5f580
inline FfiGraphiteRect to_rs_grect(const skgpu::graphite::Rect& r) {
    FfiGraphiteRect out;
    r.vals().store(out.vals);
    return out;
}
#endif
#ifndef SKIA_RS_U_skgpu_graphite_Rect_anonymous_from_rs_grect_FfiG_de80cf
#define SKIA_RS_U_skgpu_graphite_Rect_anonymous_from_rs_grect_FfiG_de80cf
inline skgpu::graphite::Rect from_rs_grect(FfiGraphiteRect r) {
    return skgpu::graphite::Rect::FromVals(skvx::float4::Load(r.vals));
}
#endif
#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
inline FfiIRect to_rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_FfiRect_anonymous_to_rs_rect_SkRect_39c7dd
#define SKIA_RS_U_FfiRect_anonymous_to_rs_rect_SkRect_39c7dd
inline FfiRect to_rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rs_rect_FfiRect_7f61ec
#define SKIA_RS_U_SkRect_anonymous_from_rs_rect_FfiRect_7f61ec
inline SkRect from_rs_rect(FfiRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif

#ifndef SKIA_RS_U_FfiTransform_anonymous_to_rs_transform_const_skg_9bde7a
#define SKIA_RS_U_FfiTransform_anonymous_to_rs_transform_const_skg_9bde7a
inline FfiTransform to_rs_transform(const skgpu::graphite::Transform& t) {
    FfiTransform out;
    t.matrix().getColMajor(out.m);
    t.inverse().getColMajor(out.inv_m);
    out.typ = static_cast<uint32_t>(t.type());
    auto sf = (t.type() < skgpu::graphite::Transform::Type::kPerspective)
            ? t.scaleFactors({0.f, 0.f}) : std::pair<float, float>{1.f, 1.f};
    out.min_scale_factor = sf.first;
    out.max_scale_factor = sf.second;
    return out;
}
#endif

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// ClipStack.cpp
// ============================================================================

namespace {

constexpr uint32_t kInvalidGenID = 0, kEmptyGenID = 1, kWideOpenGenID = 2;

inline Rect subtract(const Rect& a, const Rect& b, bool exact) {
    return from_rs_grect(skia_rs_graphite_device_subtract_rect(to_rs_grect(a), to_rs_grect(b), exact));
}
inline Rect snap_scissor(const Rect& a, const Rect& devBounds) {
    return from_rs_grect(skia_rs_graphite_device_snap_scissor(to_rs_grect(a), to_rs_grect(devBounds)));
}
inline uint32_t next_gen_id() { return skia_rs_graphite_device_next_clip_gen_id(); }

bool oriented_bbox_intersection(const Rect& a, const Transform& ax,
                                const Rect& b, const Transform& bx) {
    FfiTransform ta = to_rs_transform(ax), tb = to_rs_transform(bx);
    return skia_rs_graphite_device_oriented_bbox_intersection(to_rs_grect(a), &ta, to_rs_grect(b), &tb);
}

bool intersect_shape(const Transform& otherToDev, const Shape& otherShape,
                     const Transform& localToDev, Shape* shape,
                     SkEnumBitMask<EdgeAAQuad::Flags>* edgeFlags) {
    if (!(shape->isRect() || shape->isRRect() || shape->isFloodFill()) ||
        !(otherShape.isRect() || otherShape.isRRect())) {
        return false;
    }
    Transform storage{SkM44::kUninitialized_Constructor};
    const Transform* localToOther = nullptr;
    if (otherToDev == localToDev) {
        localToOther = nullptr;
    } else if (otherToDev.type() == Transform::Type::kIdentity &&
               localToDev.type() <= Transform::Type::kRectStaysRect) {
        localToOther = &localToDev;
    } else if (otherToDev.type() <= Transform::Type::kRectStaysRect &&
               localToDev.type() == Transform::Type::kIdentity) {
        storage = Transform::Inverse(otherToDev);
        localToOther = &storage;
    } else {
        storage = Transform(otherToDev.inverse() * localToDev);
        if (storage.type() <= Transform::Type::kRectStaysRect) localToOther = &storage;
        else return false;
    }

    Rect localOtherRect = otherShape.bounds();
    if (localToOther) {
        Rect mapped = localToOther->inverseMapRect(localOtherRect);
        float tol = Shape::kDefaultPixelTolerance * otherToDev.localAARadius(localOtherRect);
        if (localOtherRect.isEmptyNegativeOrNaN() ||
            !localToOther->mapRect(mapped).nearlyEquals(localOtherRect, tol)) {
            return false;
        }
        localOtherRect = mapped;
    }
    SkEnumBitMask<EdgeAAQuad::Flags> clipped = static_cast<EdgeAAQuad::Flags>(
            skia_rs_graphite_device_clipped_edges(to_rs_grect(shape->bounds()), to_rs_grect(localOtherRect)));
    if (!shape->isFloodFill()) localOtherRect.intersect(shape->bounds());
    float aaR = localToDev.localAARadius(localOtherRect);
    if (!std::isfinite(aaR) || any(localOtherRect.size() <= aaR)) return false;

    SkRRect localOtherRR;
    if (otherShape.isRect()) {
        if (shape->isRect() || shape->isFloodFill()) {
            *edgeFlags |= clipped;
            shape->setRect(localOtherRect);
            return true;
        }
        localOtherRR = SkRRect::MakeRect(localOtherRect.asSkRect());
    } else {
        if (localToOther) {
            auto rr = otherShape.rrect().transform(localToOther->inverse().asM33());
            if (!rr) return false;
            localOtherRR = *rr;
        } else {
            localOtherRR = otherShape.rrect();
        }
        if (shape->isRect() && *edgeFlags != EdgeAAQuad::Flags::kAll &&
            (clipped | *edgeFlags) != EdgeAAQuad::Flags::kAll) {
            return false;
        }
        if (shape->isFloodFill()) { shape->setRRect(localOtherRR); return true; }
    }

    SkRRect rr = SkRRectPriv::ConservativeIntersect(
            localOtherRR, shape->isRect() ? SkRRect::MakeRect(shape->rect().asSkRect()) : shape->rrect());
    if (rr.isRect())       { shape->setRect(rr.rect()); *edgeFlags = EdgeAAQuad::Flags::kAll; return true; }
    if (!rr.isEmpty())     { shape->setRRect(rr);       *edgeFlags = EdgeAAQuad::Flags::kAll; return true; }
    return false;
}

AnalyticClip can_apply_analytic_clip(const Shape& s, const Transform& l2d) {
    if (!s.isRect() && !s.isRRect()) return {};
    static_assert(sizeof(SkVector) == 2 * sizeof(float));
    float radiiXY[4][2] = {};
    SkRect rect = s.isRect() ? s.rect().asSkRect() : s.rrect().rect();
    if (s.isRRect()) std::memcpy(radiiXY, s.rrect().radii().data(), sizeof(radiiXY));
    FfiTransform t = to_rs_transform(l2d);
    auto res = skia_rs_graphite_device_can_apply_analytic_clip(
            s.isRect(), s.isRRect(), s.inverted(), to_rs_rect(rect), radiiXY, &t);
    if (!res.valid) return {};
    return {from_rs_rect(res.rect),
            {res.radii[0], res.radii[1], res.radii[2], res.radii[3]},
            {res.xform[0], res.xform[1], res.xform[2], res.xform[3]}, res.inverted};
}

}  // namespace

struct ClipStack::TransformedShape {
    SK_ONLY_STACK_ALLOCATABLE;
    const Transform& fLocalToDevice;
    const Shape&     fShape;
    const Rect&      fOuterBounds;
    const Rect&      fInnerBounds;
    SkClipOp         fOp;
    bool fContainsChecksOnlyBounds = false;
    bool intersects(const TransformedShape&) const;
    bool contains(const TransformedShape&) const;
};

bool ClipStack::TransformedShape::intersects(const TransformedShape& o) const {
    if (!fOuterBounds.intersects(o.fOuterBounds)) return false;
    if (fLocalToDevice.type() <= Transform::Type::kRectStaysRect &&
        o.fLocalToDevice.type() <= Transform::Type::kRectStaysRect) return true;
    if (fLocalToDevice == o.fLocalToDevice) return fShape.bounds().intersects(o.fShape.bounds());
    if (fLocalToDevice.type() != Transform::Type::kPerspective &&
        o.fLocalToDevice.type() != Transform::Type::kPerspective) {
        return oriented_bbox_intersection(fShape.bounds(), fLocalToDevice,
                                          o.fShape.bounds(), o.fLocalToDevice);
    }
    return true;
}

bool ClipStack::TransformedShape::contains(const TransformedShape& o) const {
    if (fInnerBounds.contains(o.fOuterBounds)) return true;
    if (fContainsChecksOnlyBounds || !fOuterBounds.contains(o.fOuterBounds)) return false;
    if (fLocalToDevice == o.fLocalToDevice) {
        if (fShape.isRRect() && o.fShape.isRRect()) {
            return SkRRectPriv::ConservativeIntersect(fShape.rrect(), o.fShape.rrect()) == o.fShape.rrect();
        }
        if (fShape.isPath() && o.fShape.isPath()) {
            return (fShape.path().getGenerationID() == o.fShape.path().getGenerationID()) ||
                   (fShape.path().countPoints() <= 16 && fShape.path() == o.fShape.path());
        }
        return fShape.conservativeContains(o.fShape.bounds());
    }
    if (fLocalToDevice.type() <= Transform::Type::kRectStaysRect &&
        o.fLocalToDevice.type() <= Transform::Type::kRectStaysRect) {
        return fShape.conservativeContains(
                fLocalToDevice.inverseMapRect(o.fLocalToDevice.mapRect(o.fShape.bounds())));
    }
    if (fShape.convex()) {
        SkV4 devQ[4], locQ[4];
        o.fLocalToDevice.mapPoints(o.fShape.bounds(), devQ);
        fLocalToDevice.inverseMapPoints(devQ, locQ, 4);
        for (int i = 0; i < 4; ++i) {
            if (SK_UNSAFE_TODO(devQ[i].w < SkPathPriv::kW0PlaneDistance) ||
                SK_UNSAFE_TODO(locQ[i].w < SkPathPriv::kW0PlaneDistance) ||
                SK_UNSAFE_TODO(!fShape.conservativeContains(skvx::float2::Load(locQ + i) / locQ[i].w))) {
                return false;
            }
        }
        return true;
    }
    return false;
}

ClipStack::SimplifyResult ClipStack::Simplify(const TransformedShape& a, const TransformedShape& b) {
    bool inter = false, aInB = false, bInA = false;
    if (a.fOp == SkClipOp::kIntersect && b.fOp == SkClipOp::kIntersect) {
        inter = a.intersects(b);
        if (inter) { bInA = b.contains(a); if (!bInA) aInB = a.contains(b); }
    } else if (a.fOp == SkClipOp::kIntersect && b.fOp == SkClipOp::kDifference) {
        inter = a.intersects(b);
        if (inter) bInA = b.contains(a);
    } else if (a.fOp == SkClipOp::kDifference && b.fOp == SkClipOp::kIntersect) {
        inter = b.intersects(a);
        if (inter) aInB = a.contains(b);
    } else {
        aInB = a.contains(b);
        if (!aInB) bInA = b.contains(a);
    }
    return static_cast<SimplifyResult>(skia_rs_graphite_device_simplify_clip_pair(
            static_cast<int32_t>(a.fOp), static_cast<int32_t>(b.fOp), inter, aInB, bInA));
}

ClipStack::DrawInfluence ClipStack::SimplifyForDraw(const TransformedShape& clip,
                                                    const TransformedShape& draw) {
    return static_cast<DrawInfluence>(skia_rs_graphite_device_simplify_result_to_draw_influence(
            static_cast<uint8_t>(Simplify(clip, draw))));
}

ClipStack::RawElement::RawElement(const Rect& devBounds, const Transform& l2d,
                                  const Shape& shape, SkClipOp op, PixelSnapping snap)
        : Element{shape, l2d, op}, fUsageBounds{Rect::InfiniteInverted()}
        , fOrder(DrawOrder::kNoIntersection), fMaxZ(DrawOrder::kClearDepth)
        , fInvalidatedByIndex(-1), fCaptureParams(nullptr), fInsertion(nullptr) {
    if (fShape.isLine() || !l2d.valid()) fShape.reset();
    if (fShape.inverted()) fOp = (fOp == SkClipOp::kIntersect) ? SkClipOp::kDifference : SkClipOp::kIntersect;
    fOuterBounds = fLocalToDevice.mapRect(fShape.bounds()).makeIntersect(devBounds);
    fInnerBounds = Rect::InfiniteInverted();

    if (!fOuterBounds.isEmptyNegativeOrNaN() && fLocalToDevice.type() <= Transform::Type::kRectStaysRect) {
        if (fShape.isRect()) {
            if (snap == PixelSnapping::kYes) fOuterBounds.round();
            fShape.setRect(fOuterBounds);
            fLocalToDevice = Transform::Identity();
            fInnerBounds = fOuterBounds;
        } else if (fShape.isRRect()) {
            if (auto xf = fShape.rrect().transform(fLocalToDevice)) {
                if (snap == PixelSnapping::kYes) {
                    xf->setRectRadii(SkRect::Make(xf->rect().round()), xf->radii().data());
                }
                fShape.setRRect(*xf);
                fLocalToDevice = Transform::Identity();
                fOuterBounds = fShape.bounds().makeIntersect(devBounds);
                fInnerBounds = Rect{SkRRectPriv::InnerBounds(*xf)}.makeIntersect(fOuterBounds);
            }
        }
    }
    if (fOuterBounds.isEmptyNegativeOrNaN()) { fShape.reset(); fInnerBounds = Rect::InfiniteInverted(); }
    fShape.setInverted(fOp == SkClipOp::kIntersect);
    this->validate();
}

ClipStack::RawElement::operator ClipStack::TransformedShape() const {
    return {fLocalToDevice, fShape, fOuterBounds, fInnerBounds, fOp};
}

void ClipStack::RawElement::drawClip(Device* device) {
    if (!this->hasPendingDraw()) return;
    Rect devBounds = Rect::WH(device->width(), device->height());
    auto b = skia_rs_graphite_device_compute_clip_element_draw_bounds(
            static_cast<int32_t>(fOp), to_rs_grect(fUsageBounds),
            to_rs_grect(fOuterBounds), to_rs_grect(devBounds));
    if (b.valid) {
        Rect scissor = from_rs_grect(b.scissor), drawBounds = from_rs_grect(b.draw_bounds);
        DrawOrder order{fMaxZ.next(), fOrder};
        if (device->fRecorder->priv().caps()->useDrawListLayer()) {
            fCaptureParams->fOrder = order;
            fCaptureParams->fDrawBounds = drawBounds;
            fCaptureParams->fScissor = scissor.asSkIRect();
            device->updateNextDepthForClipping(order.depth());
        } else {
            device->drawClipShape(fLocalToDevice, fShape,
                                  Clip{drawBounds, fOuterBounds, scissor.asSkIRect(), {}, nullptr}, order);
        }
    }
    fUsageBounds = Rect::InfiniteInverted();
    fOrder = DrawOrder::kNoIntersection;
    fMaxZ = DrawOrder::kClearDepth;
    fCaptureParams = nullptr;
    fInsertion = nullptr;
}

void ClipStack::RawElement::drawClipImmediate(Device* device, const Rect& snappedOuter) {
    std::tie(fCaptureParams, fInsertion) = device->drawClipShapeImmediate(
            fLocalToDevice, fShape,
            Clip{snappedOuter, snappedOuter, snappedOuter.asSkIRect(), {}, nullptr}, {fMaxZ, fOrder});
}

void ClipStack::RawElement::validate() const {
    SkASSERT((fShape.isEmpty() || !fOuterBounds.isEmptyNegativeOrNaN()) &&
             (fInnerBounds.isEmptyNegativeOrNaN() || fOuterBounds.contains(fInnerBounds)));
    SkASSERT((fOp == SkClipOp::kDifference && !fShape.inverted()) ||
             (fOp == SkClipOp::kIntersect && fShape.inverted()));
    SkASSERT(!this->hasPendingDraw() || !fUsageBounds.isEmptyNegativeOrNaN());
}

void ClipStack::RawElement::markInvalid(const SaveRecord& cur) { fInvalidatedByIndex = cur.firstActiveElementIndex(); }
void ClipStack::RawElement::restoreValid(const SaveRecord& cur) {
    if (cur.firstActiveElementIndex() < fInvalidatedByIndex) fInvalidatedByIndex = -1;
}

bool ClipStack::RawElement::combine(const RawElement& other, const SaveRecord&) {
    if (this->hasPendingDraw() || other.hasPendingDraw() ||
        other.fOp != SkClipOp::kIntersect || fOp != SkClipOp::kIntersect) return false;
    SkEnumBitMask<EdgeAAQuad::Flags> ef = EdgeAAQuad::Flags::kAll;
    if (!intersect_shape(other.fLocalToDevice, other.fShape, fLocalToDevice, &fShape, &ef)) return false;
    fOuterBounds.intersect(other.fOuterBounds);
    fInnerBounds.intersect(other.fInnerBounds);
    fShape.setInverted(true);
    this->validate();
    return true;
}

void ClipStack::RawElement::updateForElement(RawElement* added, const SaveRecord& cur) {
    if (this->isInvalid()) return;
    switch (Simplify(*this, *added)) {
        case SimplifyResult::kEmpty: this->markInvalid(cur); added->markInvalid(cur); break;
        case SimplifyResult::kAOnly: added->markInvalid(cur); break;
        case SimplifyResult::kBOnly: this->markInvalid(cur); break;
        case SimplifyResult::kBoth:  if (added->combine(*this, cur)) this->markInvalid(cur); break;
    }
}

ClipStack::DrawInfluence ClipStack::RawElement::testForDraw(const TransformedShape& draw) const {
    return this->isInvalid() ? DrawInfluence::kNone : SimplifyForDraw(*this, draw);
}

std::pair<CompressedPaintersOrder, Layer*> ClipStack::RawElement::updateForDraw(
        Device* device, const BoundsManager* bm, const Rect& devBounds,
        const Rect& snappedDrawBounds, PaintersDepth drawZ) {
    if (!this->hasPendingDraw()) {
        Rect snappedOuter = snap_scissor(fOuterBounds, devBounds);
        fUsageBounds = snappedDrawBounds;
        fMaxZ = drawZ;
        if (device->fRecorder->priv().caps()->useDrawListLayer()) {
            this->drawClipImmediate(device, snappedOuter);
            fOrder = DrawOrder::kNoIntersection.next();
        } else {
            fOrder = bm->getMostRecentDraw(snappedOuter).next();
        }
    } else {
        fUsageBounds.join(snappedDrawBounds);
        if (drawZ > fMaxZ) fMaxZ = drawZ;
    }
    return {fOrder, fInsertion};
}

ClipStack::ClipState ClipStack::RawElement::clipType() const {
    const bool devIntersect = fOp == SkClipOp::kIntersect &&
                              fLocalToDevice.type() == Transform::Type::kIdentity;
    switch (fShape.type()) {
        case Shape::Type::kEmpty: return ClipState::kEmpty;
        case Shape::Type::kRect:  return devIntersect ? ClipState::kDeviceRect  : ClipState::kComplex;
        case Shape::Type::kRRect: return devIntersect ? ClipState::kDeviceRRect : ClipState::kComplex;
        default:                  return ClipState::kComplex;
    }
}

ClipStack::SaveRecord::SaveRecord(const Rect& devBounds)
        : fInnerBounds(devBounds), fOuterBounds(devBounds), fShader(nullptr)
        , fStartingElementIndex(0), fOldestValidIndex(0), fDeferredSaveCount(0)
        , fStackOp(SkClipOp::kIntersect), fState(ClipState::kWideOpen), fGenID(kInvalidGenID) {}

ClipStack::SaveRecord::SaveRecord(const SaveRecord& p, int startIdx)
        : fInnerBounds(p.fInnerBounds), fOuterBounds(p.fOuterBounds), fShader(p.fShader)
        , fStartingElementIndex(startIdx), fOldestValidIndex(p.fOldestValidIndex)
        , fDeferredSaveCount(0), fStackOp(p.fStackOp), fState(p.fState), fGenID(kInvalidGenID) {}

uint32_t ClipStack::SaveRecord::genID() const {
    return fState == ClipState::kEmpty ? kEmptyGenID
         : fState == ClipState::kWideOpen ? kWideOpenGenID : fGenID;
}

ClipStack::ClipState ClipStack::SaveRecord::state() const {
    return (fShader && fState != ClipState::kEmpty) ? ClipState::kComplex : fState;
}

ClipStack::DrawInfluence ClipStack::SaveRecord::testForDraw(const TransformedShape& draw) const {
    Transform id = Transform::Identity();
    Shape outer{fOuterBounds};
    return SimplifyForDraw({id, outer, fOuterBounds, fInnerBounds, fStackOp, true}, draw);
}

void ClipStack::SaveRecord::removeElements(RawElement::Stack* els, Device* dev) {
    while (els->count() > fStartingElementIndex) { els->back().drawClip(dev); els->pop_back(); }
}

void ClipStack::SaveRecord::restoreElements(RawElement::Stack* els) {
    int i = els->count() - 1;
    for (RawElement& e : els->ritems()) {
        if (i < fOldestValidIndex) break;
        e.restoreValid(*this);
        --i;
    }
}

void ClipStack::SaveRecord::addShader(sk_sp<SkShader> s) {
    fShader = fShader ? SkShaders::Blend(SkBlendMode::kSrcIn, std::move(s), fShader) : std::move(s);
}

bool ClipStack::SaveRecord::addElement(RawElement&& toAdd, RawElement::Stack* els, Device* dev) {
    if (fState == ClipState::kEmpty) return false;
    if (toAdd.shape().isEmpty()) {
        fState = ClipState::kEmpty;
        this->removeElements(els, dev);
        return true;
    }
    Shape outer{fOuterBounds};
    Transform id = Transform::Identity();
    switch (Simplify({id, outer, fOuterBounds, fInnerBounds, fStackOp, true}, toAdd)) {
        case SimplifyResult::kEmpty: fState = ClipState::kEmpty; this->removeElements(els, dev); return true;
        case SimplifyResult::kAOnly: return false;
        case SimplifyResult::kBOnly: this->replaceWithElement(std::move(toAdd), els, dev); return true;
        case SimplifyResult::kBoth:  break;
    }
    if (fState == ClipState::kWideOpen) {
        this->replaceWithElement(std::move(toAdd), els, dev);
        return true;
    }
    if (fStackOp == SkClipOp::kIntersect) {
        if (toAdd.op() == SkClipOp::kIntersect) {
            fOuterBounds.intersect(toAdd.outerBounds());
            fInnerBounds.intersect(toAdd.innerBounds());
        } else {
            fOuterBounds = subtract(fOuterBounds, toAdd.innerBounds(), true);
            fInnerBounds = subtract(fInnerBounds, toAdd.outerBounds(), false);
        }
    } else if (toAdd.op() == SkClipOp::kIntersect) {
        Rect oldOuter = fOuterBounds;
        fOuterBounds = subtract(toAdd.outerBounds(), fInnerBounds, true);
        fInnerBounds = subtract(toAdd.innerBounds(), oldOuter, false);
    } else {
        fOuterBounds.join(toAdd.outerBounds());
        if (toAdd.innerBounds().area() > fInnerBounds.area()) fInnerBounds = toAdd.innerBounds();
    }
    return this->appendElement(std::move(toAdd), els, dev);
}

bool ClipStack::SaveRecord::appendElement(RawElement&& toAdd, RawElement::Stack* els, Device* dev) {
    int i = els->count() - 1, youngestValid = fStartingElementIndex - 1;
    int oldestValid = els->count(), oldestActInvIdx = els->count();
    RawElement* oldestActInv = nullptr;
    for (RawElement& ex : els->ritems()) {
        if (i < fOldestValidIndex) break;
        ex.updateForElement(&toAdd, *this);
        if (toAdd.isInvalid()) {
            if (ex.isInvalid()) { fState = ClipState::kEmpty; return true; }
            return false;
        }
        if (ex.isInvalid()) {
            if (i >= fStartingElementIndex) { oldestActInv = &ex; oldestActInvIdx = i; }
        } else {
            oldestValid = i;
            if (i > youngestValid) youngestValid = i;
        }
        --i;
    }
    fOldestValidIndex = std::min(oldestValid, oldestActInvIdx);
    fState = (oldestValid == els->count()) ? toAdd.clipType() : ClipState::kComplex;
    if (fStackOp == SkClipOp::kDifference && toAdd.op() == SkClipOp::kIntersect) {
        fStackOp = SkClipOp::kIntersect;
    }
    int targetCount = youngestValid + 1;
    if (!oldestActInv || oldestActInvIdx >= targetCount) { targetCount++; oldestActInv = nullptr; }
    while (els->count() > targetCount) { els->back().drawClip(dev); els->pop_back(); }
    if (oldestActInv) { oldestActInv->drawClip(dev); *oldestActInv = std::move(toAdd); }
    else if (els->count() < targetCount) els->push_back(std::move(toAdd));
    else { els->back().drawClip(dev); els->back() = std::move(toAdd); }
    fGenID = next_gen_id();
    return true;
}

void ClipStack::SaveRecord::replaceWithElement(RawElement&& toAdd, RawElement::Stack* els, Device* dev) {
    fInnerBounds = toAdd.innerBounds();
    fOuterBounds = toAdd.outerBounds();
    fStackOp = toAdd.op();
    fState = toAdd.clipType();
    int targetCount = fStartingElementIndex + 1;
    while (els->count() > targetCount) { els->back().drawClip(dev); els->pop_back(); }
    if (els->count() < targetCount) els->push_back(std::move(toAdd));
    else { els->back().drawClip(dev); els->back() = std::move(toAdd); }
    fOldestValidIndex = fStartingElementIndex;
    fGenID = next_gen_id();
}

class ClipStack::DrawShape {
public:
    DrawShape(const Transform& l2d, const Geometry& g)
            : fLocalToDevice(g.maskToDevice() ? *g.maskToDevice() : l2d)
            , fEdgeFlags(EdgeAAQuad::Flags::kAll), fScissor(Rect::Infinite())
            , fShapeWasModified(false) {
        if (g.isShape()) {
            fShape = g.shape();
            fShapeMatchesGeometry = true;
        } else {
            fShape.setRect(g.bounds());
            if (g.isEdgeAAQuad()) {
                fEdgeFlags = g.edgeAAQuad().edgeFlags();
                fShapeMatchesGeometry = g.edgeAAQuad().isRect();
            } else {
                fShapeMatchesGeometry = false;
            }
        }
        fShapeCompatibleWithIntersectShape =
                fShape.isFloodFill() || (!fShape.inverted() && (fShape.isRect() || fShape.isRRect()));
    }
    operator TransformedShape() const {
        return {fLocalToDevice, fShape, fOuterBounds, fInnerBounds,
                fShape.inverted() ? SkClipOp::kDifference : SkClipOp::kIntersect,
                !this->shapeCanBeModified()};
    }
    bool shapeCanBeModified() const { return fShapeCompatibleWithIntersectShape && fShapeMatchesGeometry; }
    bool applyStyle(const SkStrokeRec& style, const Rect& devBounds) {
        fTransformedShapeBounds = fShape.bounds();
        auto sz = fTransformedShapeBounds.size();
        if (!SkIsFinite(sz.x(), sz.y())) return false;
        if (!fShape.inverted() && (fShape.isLine() || any(sz == 0.f)) &&
            (style.isFillStyle() || (style.getCap() == SkPaint::kButt_Cap && all(sz == 0.f)))) {
            return false;
        }
        float aa = fLocalToDevice.localAARadius(fTransformedShapeBounds);
        if (!SkIsFinite(aa)) SK_UNLIKELY {
            fTransformedShapeBounds = devBounds;
            fShape.setRect(devBounds);
            fLocalToDevice = Transform::Identity();
            fShapeMatchesGeometry = false;
        } else {
            float outset = style.isFillStyle()
                    ? ((!fShape.inverted() && any(sz < aa)) ? 0.5f * aa : 0.f)
                    : fShape.getInflationRadius(style.getJoin(), style.getMiter(), style.getCap(),
                                                std::max(aa, style.getWidth()));
            if (outset > 0.f) {
                fTransformedShapeBounds.outset(outset);
                bool inv = fShape.inverted();
                if (fShape.isRRect()) fShape.rrect().outset(outset, outset, &fShape.rrect());
                else                  fShape.setRect(fTransformedShapeBounds);
                fShape.setInverted(inv);
                fShapeMatchesGeometry = false;
            }
            fTransformedShapeBounds = fLocalToDevice.mapRect(fTransformedShapeBounds);
        }
        fOuterBounds = fTransformedShapeBounds;
        fInnerBounds = Rect::InfiniteInverted();
        if (this->shapeCanBeModified() && fLocalToDevice.type() <= Transform::Type::kRectStaysRect) {
            if (fShape.isRect()) fInnerBounds = fOuterBounds;
            else if (fShape.isRRect()) {
                if (SkRect ib = SkRRectPriv::InnerBounds(fShape.rrect()); !ib.isEmpty()) {
                    fInnerBounds = fLocalToDevice.mapRect(ib);
                }
            }
        }
        return true;
    }
    void applyScissor(const Rect& s) {
        fScissor.intersect(s); fOuterBounds.intersect(s); fInnerBounds.intersect(s);
        if (fShape.inverted() && fOuterBounds.isEmptyNegativeOrNaN()) this->resetToFloodFill();
    }
    void resetToFloodFill() {
        if ((this->shapeCanBeModified() || fShape.inverted()) && !fShape.isFloodFill()) {
            fShape.reset(); fShape.setInverted(true);
            fEdgeFlags = EdgeAAQuad::Flags::kAll;
            fOuterBounds = fInnerBounds = Rect::InfiniteInverted();
            fShapeMatchesGeometry = fShapeCompatibleWithIntersectShape = fShapeWasModified = true;
        }
    }
    bool intersectClipElement(const RawElement& clip) {
        if (!this->shapeCanBeModified() ||
            !intersect_shape(clip.localToDevice(), clip.shape(), fLocalToDevice, &fShape, &fEdgeFlags)) {
            return false;
        }
        if (fOuterBounds.isEmptyNegativeOrNaN()) {
            fOuterBounds = clip.outerBounds(); fInnerBounds = clip.innerBounds();
        } else {
            fOuterBounds.intersect(clip.outerBounds()); fInnerBounds.intersect(clip.innerBounds());
        }
        fShapeWasModified = true;
        return true;
    }
    Clip toClip(Geometry* g, SkStrokeRec* style, const NonMSAAClip& nmc, const SkShader* cs) {
        if (fShapeWasModified) {
            if (g->isEdgeAAQuad() && fShape.isRect()) g->setEdgeAAQuad(EdgeAAQuad(fShape.rect(), fEdgeFlags));
            else                                      g->setShape(fShape);
            style->setFillStyle();
            fTransformedShapeBounds = fLocalToDevice.mapRect(fShape.bounds());
            fOuterBounds = fTransformedShapeBounds.makeIntersect(fScissor);
        }
        return Clip(fShape.inverted() ? fScissor : fOuterBounds, fTransformedShapeBounds,
                    fScissor.asSkIRect(), nmc, cs);
    }
private:
    Transform fLocalToDevice;
    Shape fShape;
    SkEnumBitMask<EdgeAAQuad::Flags> fEdgeFlags;
    Rect fTransformedShapeBounds, fOuterBounds, fInnerBounds, fScissor;
    bool fShapeMatchesGeometry, fShapeCompatibleWithIntersectShape, fShapeWasModified;
};

ClipStack::ClipStack(Device* dev) : fElements(8), fSaves(8), fDevice(dev) {
    fSaves.emplace_back(this->deviceBounds());
}
ClipStack::~ClipStack() = default;

void ClipStack::save() { fSaves.back().pushSave(); }
void ClipStack::restore() {
    SaveRecord& cur = fSaves.back();
    if (cur.popSave()) return;
    cur.removeElements(&fElements, fDevice);
    fSaves.pop_back();
    fSaves.back().restoreElements(&fElements);
}
Rect ClipStack::deviceBounds() const { return Rect::WH(fDevice->width(), fDevice->height()); }
Rect ClipStack::conservativeBounds() const {
    const SaveRecord& cur = this->currentSaveRecord();
    return from_rs_grect(skia_rs_graphite_device_compute_conservative_clip_bounds(
            static_cast<uint8_t>(cur.state()), static_cast<int32_t>(cur.op()),
            to_rs_grect(cur.outerBounds()), to_rs_grect(cur.innerBounds()),
            to_rs_grect(this->deviceBounds())));
}

ClipStack::SaveRecord& ClipStack::writableSaveRecord(bool* wasDeferred) {
    SaveRecord& cur = fSaves.back();
    if (cur.canBeUpdated()) { *wasDeferred = false; return cur; }
    SkAssertResult(cur.popSave());
    *wasDeferred = true;
    return fSaves.emplace_back(cur, fElements.count());
}

void ClipStack::clipShader(sk_sp<SkShader> s) {
    if (this->currentSaveRecord().state() == ClipState::kEmpty) return;
    bool def;
    this->writableSaveRecord(&def).addShader(std::move(s));
}

void ClipStack::clipShape(const Transform& l2d, const Shape& shape, SkClipOp op, PixelSnapping snap) {
    if (this->currentSaveRecord().state() == ClipState::kEmpty) return;
    RawElement el{this->deviceBounds(), l2d, shape, op, snap};
    if (el.shape().isEmpty() && el.op() == SkClipOp::kDifference) return;
    bool def;
    if (!this->writableSaveRecord(&def).addElement(std::move(el), &fElements, fDevice) && def) {
        fSaves.pop_back();
        fSaves.back().pushSave();
    }
}

Clip ClipStack::visitClipStackForDraw(const Transform& l2d, Geometry* geometry,
                                      SkStrokeRec* style, ElementList* outEff) const {
    static const Clip kOut = {Rect::InfiniteInverted(), Rect::InfiniteInverted(), SkIRect::MakeEmpty(), {}, nullptr};
    const SaveRecord& cs = this->currentSaveRecord();
    if (cs.state() == ClipState::kEmpty) return kOut;
    const Rect devBounds = this->deviceBounds();
    DrawShape draw{l2d, *geometry};
    if (!draw.applyStyle(*style, devBounds)) return kOut;
    draw.applyScissor(cs.op() == SkClipOp::kIntersect ? snap_scissor(cs.outerBounds(), devBounds) : devBounds);

    switch (cs.testForDraw(draw)) {
        case DrawInfluence::kClipsOutDraw: return kOut;
        case DrawInfluence::kNone:         return draw.toClip(geometry, style, {}, cs.shader());
        case DrawInfluence::kReplacesDraw: draw.resetToFloodFill(); [[fallthrough]];
        case DrawInfluence::kComplexInteraction: break;
    }

    int i = fElements.count();
    NonMSAAClip nmc;
    for (const RawElement& e : fElements.ritems()) {
        if (--i < cs.oldestElementIndex()) break;
        switch (e.testForDraw(draw)) {
            case DrawInfluence::kClipsOutDraw: outEff->clear(); return kOut;
            case DrawInfluence::kNone:         continue;
            case DrawInfluence::kReplacesDraw: draw.resetToFloodFill(); [[fallthrough]];
            case DrawInfluence::kComplexInteraction:
                if (e.op() == SkClipOp::kIntersect && draw.intersectClipElement(e)) continue;
                if (e.clipType() == ClipState::kDeviceRect) {
                    Rect sc = e.shape().rect().makeRound();
                    if (e.shape().rect().nearlyEquals(sc, Shape::kDefaultPixelTolerance)) {
                        draw.applyScissor(sc);
                        continue;
                    }
                }
                if (nmc.fAnalyticClip.isEmpty()) {
                    nmc.fAnalyticClip = can_apply_analytic_clip(e.shape(), e.localToDevice());
                    if (!nmc.fAnalyticClip.isEmpty()) continue;
                }
                outEff->push_back(&e);
                break;
        }
    }

    if (!outEff->empty()) {
        if (auto* ca = fDevice->recorder()->priv().getOrCreateAtlasProvider()->getClipAtlasManager()) {
            SkIRect mb = cs.outerBounds().makeRoundOut().asSkIRect();
            if (auto proxy = ca->findOrCreateEntry(cs.genID(), outEff, mb, &nmc.fAtlasClip.fOutPos)) {
                nmc.fAtlasClip.fMaskBounds = mb;
                nmc.fAtlasClip.fAtlasTexture = std::move(proxy);
                outEff->clear();
            }
        }
    }
    return draw.toClip(geometry, style, nmc, cs.shader());
}

int ClipStack::CountPendingElementDraws(SkSpan<const Element* const> els) {
    int n = 0;
    for (const Element* e : els) if (!static_cast<const RawElement*>(e)->hasPendingDraw()) ++n;
    return n;
}

std::pair<CompressedPaintersOrder, Layer*> ClipStack::updateClipStateForDraw(
        const Clip& clip, const ElementList& eff, const BoundsManager* bm, PaintersDepth z) {
    if (clip.isClippedOut()) return {DrawOrder::kNoIntersection, nullptr};
    Layer* latest = nullptr;
    Rect devBounds = this->deviceBounds();
    Rect snapped = snap_scissor(clip.drawBounds(), devBounds);
    CompressedPaintersOrder maxOrder = DrawOrder::kNoIntersection;
    for (const Element* e : eff) {
        auto [ord, ins] = const_cast<RawElement*>(static_cast<const RawElement*>(e))
                ->updateForDraw(fDevice, bm, devBounds, snapped, z);
        maxOrder = std::max(ord, maxOrder);
        if (!latest || ins->fOrder > latest->fOrder) latest = ins;
    }
    return {maxOrder, latest};
}

void ClipStack::recordDeferredClipDraws() {
    for (auto& e : fElements.items()) e.drawClip(fDevice);
}

// ============================================================================
// ClipAtlasManager.cpp
// ============================================================================

namespace {
constexpr int kEntryPadding = 1;
inline SkAlpha initial_alpha_for_elements(const ClipStack::ElementList& els) {
    return skia_rs_graphite_device_clip_atlas_initial_alpha(static_cast<int32_t>(els[0]->fOp));
}
void render_elements(RasterMaskHelper* h, const ClipStack::ElementList& els) {
    bool first = true;
    for (const auto* ep : els) {
        auto dp = skia_rs_graphite_device_clip_atlas_element_draw_params(static_cast<int32_t>(ep->fOp), first);
        if (dp.invert != ep->fShape.inverted()) {
            Shape inv(ep->fShape); inv.setInverted(dp.invert);
            h->drawClip(inv, ep->fLocalToDevice, dp.alpha);
        } else {
            h->drawClip(ep->fShape, ep->fLocalToDevice, dp.alpha);
        }
        first = false;
    }
}
}  // namespace

ClipAtlasManager::ClipAtlasManager(Recorder* r)
        : fRecorder(r)
        , fPathKeyAtlasMgr(2048, 2048, 1024, 1024, DrawAtlas::UseStorageTextures::kNo,
                           "PathKeyClipAtlas", r->priv().caps())
        , fSaveRecordKeyAtlasMgr(1024, 1024, 1024, 1024, DrawAtlas::UseStorageTextures::kNo,
                                 "SaveRecordKeyClipAtlas", r->priv().caps()) {}

sk_sp<TextureProxy> ClipAtlasManager::findOrCreateEntry(uint32_t stackRecordID,
                                                        const ClipStack::ElementList* els,
                                                        SkIRect maskDevBounds, SkIPoint* outPos) {
    bool usesPathKey; SkIRect keyBounds;
    auto key = GenerateClipMaskKey(stackRecordID, els, maskDevBounds, false, &keyBounds, &usesPathKey);
    auto& mgr = usesPathKey ? fPathKeyAtlasMgr : fSaveRecordKeyAtlasMgr;
    if (auto proxy = mgr.findOrCreateEntry(fRecorder, key, els, maskDevBounds, keyBounds, outPos)) {
        return proxy;
    }
    key = GenerateClipMaskKey(stackRecordID, els, maskDevBounds, true, &keyBounds, &usesPathKey);
    struct Ctx { const ClipStack::ElementList* els; SkIRect bounds; } ctx{els, maskDevBounds};
    *outPos = {kEntryPadding, kEntryPadding};
    return fRecorder->priv().proxyCache()->findOrCreateCachedProxy(
            fRecorder, key, &ctx, [](const void* raw) {
                const auto* c = static_cast<const Ctx*>(raw);
                auto [bm, helper] = RasterMaskHelper::Allocate(
                        c->bounds.size(), -c->bounds.topLeft(), kEntryPadding,
                        initial_alpha_for_elements(*c->els));
                render_elements(&helper, *c->els);
                bm.setImmutable();
                return bm;
            });
}

bool ClipAtlasManager::recordUploads(DrawContext* dc) {
    return fPathKeyAtlasMgr.recordUploads(dc, fRecorder) ||
           fSaveRecordKeyAtlasMgr.recordUploads(dc, fRecorder);
}
void ClipAtlasManager::compact() {
    fPathKeyAtlasMgr.compact(fRecorder); fSaveRecordKeyAtlasMgr.compact(fRecorder);
}
void ClipAtlasManager::freeGpuResources() {
    fPathKeyAtlasMgr.freeGpuResources(fRecorder); fSaveRecordKeyAtlasMgr.freeGpuResources(fRecorder);
}
void ClipAtlasManager::evictAtlases() {
    fPathKeyAtlasMgr.evictAll(); fSaveRecordKeyAtlasMgr.evictAll();
}

ClipAtlasManager::DrawAtlasMgr::DrawAtlasMgr(size_t w, size_t h, size_t pw, size_t ph,
                                             DrawAtlas::UseStorageTextures storage,
                                             std::string_view label, const Caps* caps) {
    fDrawAtlas = DrawAtlas::Make(MaskFormat::kA8, w, h, pw, ph, this,
                                 caps->allowMultipleAtlasTextures()
                                         ? DrawAtlas::AllowMultitexturing::kYes
                                         : DrawAtlas::AllowMultitexturing::kNo,
                                 storage, this, label);
    fKeyLists.resize(fDrawAtlas->numPlots() * fDrawAtlas->maxPages());
    for (auto& kl : fKeyLists) kl.reset();
}

sk_sp<TextureProxy> ClipAtlasManager::DrawAtlasMgr::findOrCreateEntry(
        Recorder* r, const skgpu::UniqueKey& key, const ClipStack::ElementList* els,
        SkIRect maskDevBounds, SkIRect keyBounds, SkIPoint* outPos) {
    for (MaskHashEntry* e = fMaskCache.find(key); e; e = e->fNext) {
        if (e->fBounds.contains(keyBounds)) {
            SkIPoint tl = e->fLocator.topLeft();
            auto pos = skia_rs_graphite_device_clip_atlas_subset_pos(
                    {tl.x(), tl.y()}, to_rs_irect(e->fBounds), to_rs_irect(keyBounds));
            *outPos = {pos.x, pos.y};
            fDrawAtlas->setLastUseToken(e->fLocator, r->priv().tokenTracker()->nextFlushToken());
            return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[e->fLocator.pageIndex()]);
        }
    }
    DrawAtlas::AtlasLocator loc;
    auto proxy = this->addToAtlas(r, els, maskDevBounds, outPos, &loc);
    if (!proxy) return nullptr;

    if (MaskHashEntry* cur = fMaskCache.find(key)) {
        while (cur->fNext) cur = cur->fNext;
        cur->fNext = new MaskHashEntry{keyBounds, loc, nullptr};
    } else {
        fMaskCache.set(key, MaskHashEntry{keyBounds, loc, nullptr});
    }
    ++fHashEntryCount;
    fKeyLists[fDrawAtlas->getListIndex(loc.plotLocator())].addToTail(new MaskKeyEntry{key, keyBounds});
    ++fListEntryCount;
    return proxy;
}

sk_sp<TextureProxy> ClipAtlasManager::DrawAtlasMgr::addToAtlas(
        Recorder* r, const ClipStack::ElementList* els, SkIRect maskDevBounds,
        SkIPoint* outPos, DrawAtlas::AtlasLocator* loc) {
    SkISize sz = maskDevBounds.size();
    if (sz.isEmpty() ||
        fDrawAtlas->addRect(r, sz.width() + 2 * kEntryPadding, sz.height() + 2 * kEntryPadding, loc) !=
                DrawAtlas::ErrorCode::kSucceeded) {
        return nullptr;
    }
    SkAlpha a = initial_alpha_for_elements(*els);
    std::optional<SkColor> clearCol = a ? std::optional<SkColor>(a << 24) : std::nullopt;
    RasterMaskHelper helper(fDrawAtlas->prepForRender(*loc, 0, clearCol),
                            -maskDevBounds.topLeft() + SkIVector{kEntryPadding, kEntryPadding});
    render_elements(&helper, *els);
    *outPos = loc->topLeft() + SkIVector{kEntryPadding, kEntryPadding};
    fDrawAtlas->setLastUseToken(*loc, r->priv().tokenTracker()->nextFlushToken());
    return SK_UNSAFE_TODO(fDrawAtlas->getProxies()[loc->pageIndex()]);
}

bool ClipAtlasManager::DrawAtlasMgr::recordUploads(DrawContext* dc, Recorder* r) {
    return (fDrawAtlas && !fDrawAtlas->recordUploads(dc, r));
}

void ClipAtlasManager::DrawAtlasMgr::evict(DrawAtlas::PlotLocator loc) {
    auto& list = fKeyLists[fDrawAtlas->getListIndex(loc)];
    MaskKeyList::Iter iter;
    iter.init(list, MaskKeyList::Iter::kHead_IterStart);
    while (MaskKeyEntry* ke = iter.get()) {
        iter.next();
        MaskHashEntry* prev = nullptr;
        for (MaskHashEntry* cur = fMaskCache.find(ke->fKey); cur; prev = cur, cur = cur->fNext) {
            if (cur->fBounds != ke->fBounds) continue;
            if (prev) {
                prev->fNext = cur->fNext;
                delete cur;
            } else if (cur->fNext) {
                MaskHashEntry* nxt = cur->fNext;
                *cur = *nxt;
                delete nxt;
            } else {
                fMaskCache.remove(ke->fKey);
            }
            --fHashEntryCount;
            break;
        }
        list.remove(ke);
        delete ke;
        --fListEntryCount;
    }
}

void ClipAtlasManager::DrawAtlasMgr::evictAll() { fDrawAtlas->evictAllPlots(); }
void ClipAtlasManager::DrawAtlasMgr::compact(Recorder* r) {
    if (fDrawAtlas) fDrawAtlas->compact(r->priv().tokenTracker()->nextFlushToken());
}
void ClipAtlasManager::DrawAtlasMgr::freeGpuResources(Recorder* r) {
    if (fDrawAtlas) fDrawAtlas->freeGpuResources(r->priv().tokenTracker()->nextFlushToken());
}

}  // namespace skgpu::graphite
