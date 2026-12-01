/*
 * Copyright 2024 Skia-RS Port
 *
 * Thin C++ bridge delegating OpsTask algorithmic logic (OpChain reordering,
 * compatibility, DoConcat backward/forward merge, recordOp lookback,
 * forwardCombine lookahead, stencil load/store & native cleared-area
 * state machine, closed bounds & stencil propagation) to safe Rust
 * (`skia-rs-ganesh-ops-draw`).
 */

#include "src/gpu/ganesh/ops/OpsTask.h"

#include "include/core/SkPoint.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/private/SkLog.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkScopeExit.h"
#include "src/core/SkStringUtils.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrNativeRect.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrOpsRenderPass.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceAllocator.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureResolveManager.h"
#include "src/gpu/ganesh/geometry/GrRect.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <utility>
#include <vector>

class GrDrawingManager;
enum GrSurfaceOrigin : int;

using namespace skia_private;

namespace {

struct FfiOpNode {
    size_t id;
    float bounds[4];
};

using FfiDoConcatCombineCb = bool (*)(void* ctx, size_t a_id, size_t b_id, float* out_new_a_bounds4);
using FfiDoConcatActionCb = void (*)(void* ctx, int32_t action, size_t a_id);
using FfiTryAppendCb = bool (*)(void* ctx, size_t chain_idx);
using FfiTryPrependCb = bool (*)(void* ctx, size_t i, size_t j);

struct FfiStencilPassInput {
    int32_t initial_stencil_content;
    bool has_stencil;
    bool perform_stencil_clears_as_draws;
    bool clears_are_faster_than_loads;
    bool discard_stencil_values_after_render_pass;
    bool must_preserve_stencil;
    bool bottom_left_origin;
    int32_t rt_width;
    int32_t rt_height;
    int32_t clipped_content_bounds[4];
    int32_t stencil_cleared_area[4];
    bool stencil_has_area_cleared;
};

struct FfiStencilPassDecision {
    int32_t stencil_load_op;
    int32_t stencil_store_op;
    int32_t bounds_required_by_stencil[4];
    int32_t native_bounds_required_by_stencil[4];
    bool update_cleared_stencil_area;
};

}  // namespace

extern "C" {

bool skia_rs_ganesh_ops_draw_ops_task_can_reorder(const float* a4, const float* b4);

bool skia_rs_ganesh_ops_draw_ops_task_pre_concat_compatible(
    uint32_t class_id_a, uint32_t class_id_b,
    bool has_clip_a, bool has_clip_b, bool clips_equal,
    bool req_non_overlapping_a, bool req_non_overlapping_b,
    const float* bounds_a4, const float* bounds_b4,
    bool req_dst_tex_a, bool req_dst_tex_b, bool dst_proxy_equal);

bool skia_rs_ganesh_ops_draw_ops_task_do_concat_live(
    const FfiOpNode* chain_a, size_t len_a,
    const FfiOpNode* chain_b, size_t len_b,
    FfiDoConcatCombineCb combine_cb,
    FfiDoConcatActionCb action_cb,
    void* ctx);

ptrdiff_t skia_rs_ganesh_ops_draw_ops_task_record_op_search(
    const float (*chain_bounds4)[4], size_t count,
    const float* op_bounds4,
    FfiTryAppendCb try_append_cb, void* ctx);

void skia_rs_ganesh_ops_draw_ops_task_forward_combine(
    float (*chain_bounds4)[4], size_t count,
    FfiTryPrependCb try_prepend_cb, void* ctx);

void skia_rs_ganesh_ops_draw_ops_task_plan_stencil_pass(
    const FfiStencilPassInput* inp, FfiStencilPassDecision* out);

bool skia_rs_ganesh_ops_draw_ops_task_compute_closed_bounds(
    bool is_color_noop, const float* backing_store_bounds4, const float* total_bounds4,
    bool bottom_left_origin, int32_t backing_store_height,
    int32_t* out_clipped_irect4, int32_t* out_target_update_irect4);

int32_t skia_rs_ganesh_ops_draw_ops_task_merge_stencil_content(
    int32_t current, int32_t incoming);

}  // extern "C"

namespace {

inline void rect_to_4(const SkRect& r, float out[4]) {
    out[0] = r.fLeft;
    out[1] = r.fTop;
    out[2] = r.fRight;
    out[3] = r.fBottom;
}

inline void irect_to_4(const SkIRect& r, int32_t out[4]) {
    out[0] = r.fLeft;
    out[1] = r.fTop;
    out[2] = r.fRight;
    out[3] = r.fBottom;
}

inline SkIRect irect_from_4(const int32_t in[4]) {
    return SkIRect::MakeLTRB(in[0], in[1], in[2], in[3]);
}

GrOpsRenderPass* create_render_pass(GrGpu* gpu,
                                    GrRenderTarget* rt,
                                    bool useMSAASurface,
                                    GrAttachment* stencil,
                                    GrSurfaceOrigin origin,
                                    const SkIRect& bounds,
                                    GrLoadOp colorLoadOp,
                                    const std::array<float, 4>& loadClearColor,
                                    GrLoadOp stencilLoadOp,
                                    GrStoreOp stencilStoreOp,
                                    const TArray<GrSurfaceProxy*, true>& sampledProxies,
                                    GrXferBarrierFlags renderPassXferBarriers) {
    const GrOpsRenderPass::LoadAndStoreInfo kColorLoadStoreInfo{
            colorLoadOp,
            GrStoreOp::kStore,
            loadClearColor};

    const GrOpsRenderPass::StencilLoadAndStoreInfo stencilLoadAndStoreInfo{
            stencilLoadOp,
            stencilStoreOp};

    return gpu->getOpsRenderPass(rt, useMSAASurface, stencil, origin, bounds, kColorLoadStoreInfo,
                                 stencilLoadAndStoreInfo, sampledProxies, renderPassXferBarriers);
}

}  // anonymous namespace

namespace skgpu::ganesh {

inline OpsTask::OpChain::List::List(GrOp::Owner op)
        : fHead(std::move(op)), fTail(fHead.get()) {
    this->validate();
}

inline OpsTask::OpChain::List::List(List&& that) { *this = std::move(that); }

inline OpsTask::OpChain::List& OpsTask::OpChain::List::operator=(List&& that) {
    fHead = std::move(that.fHead);
    fTail = that.fTail;
    that.fTail = nullptr;
    this->validate();
    return *this;
}

inline GrOp::Owner OpsTask::OpChain::List::popHead() {
    SkASSERT(fHead);
    auto temp = fHead->cutChain();
    std::swap(temp, fHead);
    if (!fHead) {
        SkASSERT(fTail == temp.get());
        fTail = nullptr;
    }
    return temp;
}

inline GrOp::Owner OpsTask::OpChain::List::removeOp(GrOp* op) {
#ifdef SK_DEBUG
    auto head = op;
    while (head->prevInChain()) {
        head = head->prevInChain();
    }
    SkASSERT(head == fHead.get());
#endif
    auto prev = op->prevInChain();
    if (!prev) {
        SkASSERT(op == fHead.get());
        return this->popHead();
    }
    auto temp = prev->cutChain();
    if (auto next = temp->cutChain()) {
        prev->chainConcat(std::move(next));
    } else {
        SkASSERT(fTail == op);
        fTail = prev;
    }
    this->validate();
    return temp;
}

inline void OpsTask::OpChain::List::pushHead(GrOp::Owner op) {
    SkASSERT(op);
    SkASSERT(op->isChainHead());
    SkASSERT(op->isChainTail());
    if (fHead) {
        op->chainConcat(std::move(fHead));
        fHead = std::move(op);
    } else {
        fHead = std::move(op);
        fTail = fHead.get();
    }
}

inline void OpsTask::OpChain::List::pushTail(GrOp::Owner op) {
    SkASSERT(op->isChainTail());
    fTail->chainConcat(std::move(op));
    fTail = fTail->nextInChain();
}

inline void OpsTask::OpChain::List::validate() const {
#ifdef SK_DEBUG
    if (fHead) {
        SkASSERT(fTail);
        fHead->validateChain(fTail);
    }
#endif
}

////////////////////////////////////////////////////////////////////////////////

OpsTask::OpChain::OpChain(GrOp::Owner op, GrProcessorSet::Analysis processorAnalysis,
                          GrAppliedClip* appliedClip, const GrDstProxyView* dstProxyView)
        : fList{std::move(op)}
        , fProcessorAnalysis(processorAnalysis)
        , fAppliedClip(appliedClip) {
    if (fProcessorAnalysis.requiresDstTexture()) {
        SkASSERT(dstProxyView && dstProxyView->proxy());
        fDstProxyView = *dstProxyView;
    }
    fBounds = fList.head()->bounds();
}

void OpsTask::OpChain::visitProxies(const GrVisitProxyFunc& func) const {
    if (fList.empty()) {
        return;
    }
    for (const auto& op : GrOp::ChainRange<>(fList.head())) {
        op.visitProxies(func);
    }
    if (fDstProxyView.proxy()) {
        func(fDstProxyView.proxy(), skgpu::Mipmapped::kNo);
    }
    if (fAppliedClip) {
        fAppliedClip->visitProxies(func);
    }
}

void OpsTask::OpChain::deleteOps() {
    while (!fList.empty()) {
        fList.popHead();
    }
}

OpsTask::OpChain::List OpsTask::OpChain::DoConcat(List chainA, List chainB, const GrCaps& caps,
                                                  SkArenaAlloc* opsTaskArena,
                                                  GrAuditTrail* auditTrail) {
    std::vector<FfiOpNode> nodesA;
    std::vector<FfiOpNode> nodesB;
    for (GrOp* op = chainA.head(); op; op = op->nextInChain()) {
        FfiOpNode node;
        node.id = reinterpret_cast<size_t>(op);
        rect_to_4(op->bounds(), node.bounds);
        nodesA.push_back(node);
    }
    for (GrOp* op = chainB.head(); op; op = op->nextInChain()) {
        FfiOpNode node;
        node.id = reinterpret_cast<size_t>(op);
        rect_to_4(op->bounds(), node.bounds);
        nodesB.push_back(node);
    }

    struct LiveConcatCtx {
        List* chainA;
        List* chainB;
        const GrCaps* caps;
        SkArenaAlloc* arena;
        GrAuditTrail* auditTrail;
    };
    LiveConcatCtx ctx{&chainA, &chainB, &caps, opsTaskArena, auditTrail};

    auto combineCb = [](void* rawCtx, size_t aId, size_t bId, float* outNewBounds4) -> bool {
        auto* c = static_cast<LiveConcatCtx*>(rawCtx);
        GrOp* a = reinterpret_cast<GrOp*>(aId);
        GrOp* b = reinterpret_cast<GrOp*>(bId);
        SkASSERT(b == c->chainB->head());
        auto result = a->combineIfPossible(b, c->arena, *c->caps);
        SkASSERT(result != GrOp::CombineResult::kCannotCombine);
        GrOP_INFO("\t\t: (%s opID: %u) -> Combining with (%s, opID: %u)\n",
                  b->name(), b->uniqueID(), a->name(), a->uniqueID());
        if (result == GrOp::CombineResult::kMerged) {
            GR_AUDIT_TRAIL_OPS_RESULT_COMBINED(c->auditTrail, a, b);
            rect_to_4(a->bounds(), outNewBounds4);
            return true;
        }
        return false;
    };

    auto actionCb = [](void* rawCtx, int32_t action, size_t aId) {
        auto* c = static_cast<LiveConcatCtx*>(rawCtx);
        switch (action) {
            case 0:  // PopBHead
                c->chainB->popHead();
                break;
            case 1: {  // MoveAToBHead
                GrOp* a = reinterpret_cast<GrOp*>(aId);
                GrOp::Owner detachedA = c->chainA->removeOp(a);
                c->chainB->popHead();
                c->chainB->pushHead(std::move(detachedA));
                break;
            }
            case 2:  // PushBHeadToATail
                c->chainA->pushTail(c->chainB->popHead());
                break;
            default:
                SkUNREACHABLE;
        }
    };

    bool returnedB = skia_rs_ganesh_ops_draw_ops_task_do_concat_live(
            nodesA.data(), nodesA.size(),
            nodesB.data(), nodesB.size(),
            combineCb, actionCb, &ctx);

    return returnedB ? std::move(chainB) : std::move(chainA);
}

bool OpsTask::OpChain::tryConcat(
        List* list, GrProcessorSet::Analysis processorAnalysis, const GrDstProxyView& dstProxyView,
        const GrAppliedClip* appliedClip, const SkRect& bounds, const GrCaps& caps,
        SkArenaAlloc* opsTaskArena, GrAuditTrail* auditTrail) {
    SkASSERT(!fList.empty());
    SkASSERT(!list->empty());
    SkASSERT(fProcessorAnalysis.requiresDstTexture() == SkToBool(fDstProxyView.proxy()));
    SkASSERT(processorAnalysis.requiresDstTexture() == SkToBool(dstProxyView.proxy()));

    float ba4[4], bb4[4];
    rect_to_4(fBounds, ba4);
    rect_to_4(bounds, bb4);
    bool clipsEqual = (fAppliedClip && appliedClip) ? (*fAppliedClip == *appliedClip) : false;
    bool dstEqual = (fProcessorAnalysis.requiresDstTexture() &&
                     processorAnalysis.requiresDstTexture())
                            ? (fDstProxyView == dstProxyView)
                            : false;

    if (!skia_rs_ganesh_ops_draw_ops_task_pre_concat_compatible(
                fList.head()->classID(),
                list->head()->classID(),
                SkToBool(fAppliedClip),
                SkToBool(appliedClip),
                clipsEqual,
                fProcessorAnalysis.requiresNonOverlappingDraws(),
                processorAnalysis.requiresNonOverlappingDraws(),
                ba4,
                bb4,
                fProcessorAnalysis.requiresDstTexture(),
                processorAnalysis.requiresDstTexture(),
                dstEqual)) {
        return false;
    }

    SkDEBUGCODE(bool first = true;)
    do {
        switch (fList.tail()->combineIfPossible(list->head(), opsTaskArena, caps)) {
            case GrOp::CombineResult::kCannotCombine:
                SkASSERT(first);
                return false;
            case GrOp::CombineResult::kMayChain:
                fList = DoConcat(std::move(fList), std::exchange(*list, List()), caps, opsTaskArena,
                                 auditTrail);
                SkASSERT(list->empty());
                break;
            case GrOp::CombineResult::kMerged: {
                GrOP_INFO("\t\t: (%s opID: %u) -> Combining with (%s, opID: %u)\n",
                          list->tail()->name(), list->tail()->uniqueID(), list->head()->name(),
                          list->head()->uniqueID());
                GR_AUDIT_TRAIL_OPS_RESULT_COMBINED(auditTrail, fList.tail(), list->head());
                list->popHead();
                break;
            }
        }
        SkDEBUGCODE(first = false);
    } while (!list->empty());

    fBounds.joinPossiblyEmptyRect(bounds);
    return true;
}

bool OpsTask::OpChain::prependChain(OpChain* that, const GrCaps& caps, SkArenaAlloc* opsTaskArena,
                                    GrAuditTrail* auditTrail) {
    if (!that->tryConcat(&fList, fProcessorAnalysis, fDstProxyView, fAppliedClip, fBounds, caps,
                         opsTaskArena, auditTrail)) {
        this->validate();
        return false;
    }

    SkASSERT(fList.empty());
    fList = std::move(that->fList);
    fBounds = that->fBounds;

    that->fDstProxyView.setProxyView({});
    if (that->fAppliedClip && that->fAppliedClip->hasCoverageFragmentProcessor()) {
        that->fAppliedClip->detachCoverageFragmentProcessor();
    }
    this->validate();
    return true;
}

GrOp::Owner OpsTask::OpChain::appendOp(
        GrOp::Owner op, GrProcessorSet::Analysis processorAnalysis,
        const GrDstProxyView* dstProxyView, const GrAppliedClip* appliedClip, const GrCaps& caps,
        SkArenaAlloc* opsTaskArena, GrAuditTrail* auditTrail) {
    const GrDstProxyView noDstProxyView;
    if (!dstProxyView) {
        dstProxyView = &noDstProxyView;
    }
    SkASSERT(op->isChainHead() && op->isChainTail());
    SkRect opBounds = op->bounds();
    List chain(std::move(op));
    if (!this->tryConcat(&chain, processorAnalysis, *dstProxyView, appliedClip, opBounds, caps,
                         opsTaskArena, auditTrail)) {
        this->validate();
        return chain.popHead();
    }

    SkASSERT(chain.empty());
    this->validate();
    return nullptr;
}

inline void OpsTask::OpChain::validate() const {
#ifdef SK_DEBUG
    fList.validate();
    for (const auto& op : GrOp::ChainRange<>(fList.head())) {
        SkASSERT(fBounds.fLeft <= op.bounds().fLeft && fBounds.fTop <= op.bounds().fTop &&
                 fBounds.fRight >= op.bounds().fRight && fBounds.fBottom >= op.bounds().fBottom);
    }
#endif
}

////////////////////////////////////////////////////////////////////////////////

OpsTask::OpsTask(GrDrawingManager* drawingMgr,
                 GrSurfaceProxyView view,
                 GrAuditTrail* auditTrail,
                 sk_sp<GrArenas> arenas)
        : GrRenderTask()
        , fAuditTrail(auditTrail)
        , fUsesMSAASurface(view.asRenderTargetProxy()->numSamples() > 1)
        , fTargetSwizzle(view.swizzle())
        , fTargetOrigin(view.origin())
        , fArenas{std::move(arenas)}
          SkDEBUGCODE(, fNumClips(0)) {
    this->addTarget(drawingMgr, view.detachProxy());
}

void OpsTask::deleteOps() {
    for (auto& chain : fOpChains) {
        chain.deleteOps();
    }
    fOpChains.clear();
}

OpsTask::~OpsTask() {
    this->deleteOps();
}

void OpsTask::addOp(GrDrawingManager* drawingMgr, GrOp::Owner op,
                    GrTextureResolveManager textureResolveManager, const GrCaps& caps) {
    auto addDependency = [&](GrSurfaceProxy* p, skgpu::Mipmapped mipmapped) {
        this->addDependency(drawingMgr, p, mipmapped, textureResolveManager, caps);
    };

    op->visitProxies(addDependency);
    this->recordOp(std::move(op), false, GrProcessorSet::EmptySetAnalysis(), nullptr, nullptr,
                   caps);
}

void OpsTask::addDrawOp(GrDrawingManager* drawingMgr, GrOp::Owner op, bool usesMSAA,
                        const GrProcessorSet::Analysis& processorAnalysis, GrAppliedClip&& clip,
                        const GrDstProxyView& dstProxyView,
                        GrTextureResolveManager textureResolveManager, const GrCaps& caps) {
    auto addDependency = [&](GrSurfaceProxy* p, skgpu::Mipmapped mipmapped) {
        this->addSampledTexture(p);
        this->addDependency(drawingMgr, p, mipmapped, textureResolveManager, caps);
    };

    op->visitProxies(addDependency);
    clip.visitProxies(addDependency);
    if (dstProxyView.proxy()) {
        if (!(dstProxyView.dstSampleFlags() & GrDstSampleFlags::kAsInputAttachment)) {
            this->addSampledTexture(dstProxyView.proxy());
        }
        if (dstProxyView.dstSampleFlags() & GrDstSampleFlags::kRequiresTextureBarrier) {
            fRenderPassXferBarriers |= GrXferBarrierFlags::kTexture;
        }
        addDependency(dstProxyView.proxy(), skgpu::Mipmapped::kNo);
        SkASSERT(!(dstProxyView.dstSampleFlags() & GrDstSampleFlags::kAsInputAttachment) ||
                 dstProxyView.offset().isZero());
    }

    if (processorAnalysis.usesNonCoherentHWBlending()) {
        fRenderPassXferBarriers |= GrXferBarrierFlags::kBlend;
    }

    this->recordOp(std::move(op), usesMSAA, processorAnalysis, clip.doesClip() ? &clip : nullptr,
                   &dstProxyView, caps);
}

void OpsTask::endFlush(GrDrawingManager* drawingMgr) {
    fLastClipStackGenID = SK_InvalidUniqueID;
    this->deleteOps();

    fDeferredProxies.clear();
    fSampledProxies.clear();
    fAuditTrail = nullptr;

    GrRenderTask::endFlush(drawingMgr);
}

void OpsTask::onPrePrepare(GrRecordingContext* context) {
    SkASSERT(this->isClosed());
    if (this->isColorNoOp() ||
        (fClippedContentBounds.isEmpty() && fColorLoadOp != GrLoadOp::kDiscard)) {
        return;
    }
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);

    GrSurfaceProxyView dstView(sk_ref_sp(this->target(0)), fTargetOrigin, fTargetSwizzle);
    for (const auto& chain : fOpChains) {
        if (chain.shouldExecute()) {
            chain.head()->prePrepare(context,
                                     dstView,
                                     chain.appliedClip(),
                                     chain.dstProxyView(),
                                     fRenderPassXferBarriers,
                                     fColorLoadOp);
        }
    }
}

bool OpsTask::onPrepare(GrOpFlushState* flushState) {
    SkASSERT(this->target(0)->peekRenderTarget());
    SkASSERT(this->isClosed());
    if (this->isColorNoOp() ||
        (fClippedContentBounds.isEmpty() && fColorLoadOp != GrLoadOp::kDiscard)) {
        return true;
    }
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_FUNC);

    bool allSucceeded = true;
    flushState->setSampledProxyArray(&fSampledProxies);
    GrSurfaceProxyView dstView(sk_ref_sp(this->target(0)), fTargetOrigin, fTargetSwizzle);
    for (const auto& chain : fOpChains) {
        if (chain.shouldExecute()) {
            GrOpFlushState::OpArgs opArgs(chain.head(),
                                          dstView,
                                          fUsesMSAASurface,
                                          chain.appliedClip(),
                                          chain.dstProxyView(),
                                          fRenderPassXferBarriers,
                                          fColorLoadOp);

            flushState->setOpArgs(&opArgs);
            allSucceeded &= chain.head()->prepare(flushState);
            flushState->setOpArgs(nullptr);
        }
    }
    flushState->setSampledProxyArray(nullptr);
    return allSucceeded;
}

GrRenderTask::ExecutionResult OpsTask::onExecute(GrOpFlushState* flushState) {
    SkASSERT(this->numTargets() == 1);
    GrRenderTargetProxy* proxy = this->target(0)->asRenderTargetProxy();
    SkASSERT(proxy);
    SK_AT_SCOPE_EXIT(proxy->clearArenas());

    if (this->isColorNoOp() || fClippedContentBounds.isEmpty()) {
        return ExecutionResult::RanAndSucceeded();
    }
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_FUNC);

    SkASSERT(fColorLoadOp != GrLoadOp::kClear ||
             !flushState->gpu()->caps()->performColorClearsAsDraws());

    const GrCaps& caps = *flushState->gpu()->caps();
    GrRenderTarget* renderTarget = proxy->peekRenderTarget();
    SkASSERT(renderTarget);

    GrAttachment* stencil = nullptr;
    if (proxy->needsStencil()) {
        SkASSERT(proxy->canUseStencil(caps));
        if (!flushState->resourceProvider()->attachStencilAttachment(renderTarget,
                                                                     fUsesMSAASurface)) {
            SKIA_LOG_E("Failed to attach a stencil buffer");
            return ExecutionResult::RanButFailed();
        }
        stencil = renderTarget->getStencilAttachment(fUsesMSAASurface);
    }

    const int rtHeight = renderTarget->dimensions().height();
    SkIRect nativeInitial = GrNativeRect::MakeIRectRelativeTo(fTargetOrigin, rtHeight,
                                                              fClippedContentBounds);

    FfiStencilPassInput inp{};
    inp.initial_stencil_content = static_cast<int32_t>(fInitialStencilContent);
    inp.has_stencil = (stencil != nullptr);
    inp.perform_stencil_clears_as_draws = caps.performStencilClearsAsDraws();
    inp.clears_are_faster_than_loads = caps.clearsAreFasterThanLoads();
    inp.discard_stencil_values_after_render_pass = caps.discardStencilValuesAfterRenderPass();
    inp.must_preserve_stencil = fMustPreserveStencil;
    inp.bottom_left_origin = (fTargetOrigin == kBottomLeft_GrSurfaceOrigin);
    inp.rt_width = renderTarget->dimensions().width();
    inp.rt_height = rtHeight;
    irect_to_4(fClippedContentBounds, inp.clipped_content_bounds);
    if (stencil) {
        irect_to_4(stencil->clearedArea(), inp.stencil_cleared_area);
        inp.stencil_has_area_cleared = stencil->hasAreaBeenCleared(nativeInitial);
    } else {
        inp.stencil_cleared_area[0] = 0;
        inp.stencil_cleared_area[1] = 0;
        inp.stencil_cleared_area[2] = 0;
        inp.stencil_cleared_area[3] = 0;
        inp.stencil_has_area_cleared = false;
    }

    FfiStencilPassDecision dec{};
    skia_rs_ganesh_ops_draw_ops_task_plan_stencil_pass(&inp, &dec);

    GrLoadOp stencilLoadOp = static_cast<GrLoadOp>(dec.stencil_load_op);
    GrStoreOp stencilStoreOp = static_cast<GrStoreOp>(dec.stencil_store_op);
    SkIRect boundsRequiredByStencil = irect_from_4(dec.bounds_required_by_stencil);
    SkIRect nativeBoundsRequiredByStencil = irect_from_4(dec.native_bounds_required_by_stencil);
    bool updateClearedStencilArea = dec.update_cleared_stencil_area;

    GrOpsRenderPass* renderPass = create_render_pass(flushState->gpu(),
                                                     proxy->peekRenderTarget(),
                                                     fUsesMSAASurface,
                                                     stencil,
                                                     fTargetOrigin,
                                                     boundsRequiredByStencil,
                                                     fColorLoadOp,
                                                     fLoadClearColor,
                                                     stencilLoadOp,
                                                     stencilStoreOp,
                                                     fSampledProxies,
                                                     fRenderPassXferBarriers);

    if (!renderPass) {
        return ExecutionResult::RanButFailed();
    }
    if (updateClearedStencilArea) {
        stencil->markAreaCleared(nativeBoundsRequiredByStencil);
    }

#if defined(SK_DEBUG)
    if (stencilLoadOp == GrLoadOp::kDiscard) {
        SkASSERT(!stencil || caps.performStencilClearsAsDraws());
    }
    if (stencilLoadOp == GrLoadOp::kLoad) {
        SkASSERT(stencil);
        SkASSERT(caps.performStencilClearsAsDraws() ||
                 stencil->hasAreaBeenCleared(nativeBoundsRequiredByStencil));
    }
#endif

    flushState->setOpsRenderPass(renderPass);
    renderPass->begin();

    GrSurfaceProxyView dstView(sk_ref_sp(this->target(0)), fTargetOrigin, fTargetSwizzle);

    bool allSucceeded = true;
    for (const auto& chain : fOpChains) {
        if (!chain.shouldExecute()) {
            continue;
        }

        GrOpFlushState::OpArgs opArgs(chain.head(),
                                      dstView,
                                      fUsesMSAASurface,
                                      chain.appliedClip(),
                                      chain.dstProxyView(),
                                      fRenderPassXferBarriers,
                                      fColorLoadOp);

        flushState->setOpArgs(&opArgs);
        allSucceeded &= chain.head()->execute(flushState, chain.bounds());
        flushState->setOpArgs(nullptr);
    }

    renderPass->end();
    flushState->gpu()->submit(renderPass);
    flushState->setOpsRenderPass(nullptr);

    return ExecutionResult::Ran(allSucceeded);
}

void OpsTask::setColorLoadOp(GrLoadOp op, std::array<float, 4> color) {
    fColorLoadOp = op;
    fLoadClearColor = color;
    if (GrLoadOp::kClear == fColorLoadOp) {
        GrSurfaceProxy* proxy = this->target(0);
        SkASSERT(proxy);
        fTotalBounds = proxy->backingStoreBoundsRect();
    }
}

void OpsTask::reset() {
    fDeferredProxies.clear();
    fSampledProxies.clear();
    fClippedContentBounds = SkIRect::MakeEmpty();
    fTotalBounds = SkRect::MakeEmpty();
    this->deleteOps();
    fRenderPassXferBarriers = GrXferBarrierFlags::kNone;
}

bool OpsTask::canMerge(const OpsTask* opsTask) const {
    return this->target(0) == opsTask->target(0) &&
           fArenas == opsTask->fArenas &&
           !opsTask->fCannotMergeBackward;
}

int OpsTask::mergeFrom(SkSpan<const sk_sp<GrRenderTask>> tasks) {
    int mergedCount = 0;
    for (const sk_sp<GrRenderTask>& task : tasks) {
        auto opsTask = task->asOpsTask();
        if (!opsTask || !this->canMerge(opsTask)) {
            break;
        }
        SkASSERT(fTargetSwizzle == opsTask->fTargetSwizzle);
        SkASSERT(fTargetOrigin == opsTask->fTargetOrigin);
        if (GrLoadOp::kClear == opsTask->fColorLoadOp) {
            return 0;
        }
        mergedCount += 1;
    }
    if (0 == mergedCount) {
        return 0;
    }

    SkSpan<const sk_sp<OpsTask>> mergingNodes(
            reinterpret_cast<const sk_sp<OpsTask>*>(tasks.data()), SkToSizeT(mergedCount));
    int addlDeferredProxyCount = 0;
    int addlProxyCount = 0;
    int addlOpChainCount = 0;
    for (const auto& toMerge : mergingNodes) {
        addlDeferredProxyCount += toMerge->fDeferredProxies.size();
        addlProxyCount += toMerge->fSampledProxies.size();
        addlOpChainCount += toMerge->fOpChains.size();
        fClippedContentBounds.join(toMerge->fClippedContentBounds);
        fTotalBounds.join(toMerge->fTotalBounds);
        fRenderPassXferBarriers |= toMerge->fRenderPassXferBarriers;
        fInitialStencilContent = static_cast<StencilContent>(
                skia_rs_ganesh_ops_draw_ops_task_merge_stencil_content(
                        static_cast<int32_t>(fInitialStencilContent),
                        static_cast<int32_t>(toMerge->fInitialStencilContent)));
        fUsesMSAASurface |= toMerge->fUsesMSAASurface;
        SkDEBUGCODE(fNumClips += toMerge->fNumClips);
    }

    fLastClipStackGenID = SK_InvalidUniqueID;
    fDeferredProxies.reserve_exact(fDeferredProxies.size() + addlDeferredProxyCount);
    fSampledProxies.reserve_exact(fSampledProxies.size() + addlProxyCount);
    fOpChains.reserve_exact(fOpChains.size() + addlOpChainCount);
    for (const auto& toMerge : mergingNodes) {
        for (GrRenderTask* renderTask : toMerge->dependents()) {
            renderTask->replaceDependency(toMerge.get(), this);
        }
        for (GrRenderTask* renderTask : toMerge->dependencies()) {
            renderTask->replaceDependent(toMerge.get(), this);
        }
        fDeferredProxies.move_back_n(toMerge->fDeferredProxies.size(),
                                     toMerge->fDeferredProxies.data());
        fSampledProxies.move_back_n(toMerge->fSampledProxies.size(),
                                    toMerge->fSampledProxies.data());
        fOpChains.move_back_n(toMerge->fOpChains.size(),
                              toMerge->fOpChains.data());
        toMerge->fDeferredProxies.clear();
        toMerge->fSampledProxies.clear();
        toMerge->fOpChains.clear();
    }
    fMustPreserveStencil = mergingNodes.back()->fMustPreserveStencil;
    return mergedCount;
}

bool OpsTask::resetForFullscreenClear(CanDiscardPreviousOps canDiscardPreviousOps) {
    if (CanDiscardPreviousOps::kYes == canDiscardPreviousOps || this->isEmpty()) {
        this->deleteOps();
        fDeferredProxies.clear();
        fSampledProxies.clear();
        return !this->target(0)->asRenderTargetProxy()->wrapsVkSecondaryCB();
    }
    return false;
}

void OpsTask::discard() {
    if (this->isEmpty()) {
        fColorLoadOp = GrLoadOp::kDiscard;
        fInitialStencilContent = StencilContent::kDontCare;
        fTotalBounds.setEmpty();
    }
}

////////////////////////////////////////////////////////////////////////////////

#if defined(GPU_TEST_UTILS)
void OpsTask::dump(const SkString& label,
                   SkString indent,
                   bool printDependencies,
                   bool close) const {
    GrRenderTask::dump(label, indent, printDependencies, false);

    SkDebugf("%sfColorLoadOp: ", indent.c_str());
    switch (fColorLoadOp) {
        case GrLoadOp::kLoad:
            SkDebugf("kLoad\n");
            break;
        case GrLoadOp::kClear:
            SkDebugf("kClear {%g, %g, %g, %g}\n",
                     fLoadClearColor[0],
                     fLoadClearColor[1],
                     fLoadClearColor[2],
                     fLoadClearColor[3]);
            break;
        case GrLoadOp::kDiscard:
            SkDebugf("kDiscard\n");
            break;
    }

    SkDebugf("%sfInitialStencilContent: ", indent.c_str());
    switch (fInitialStencilContent) {
        case StencilContent::kDontCare:
            SkDebugf("kDontCare\n");
            break;
        case StencilContent::kUserBitsCleared:
            SkDebugf("kUserBitsCleared\n");
            break;
        case StencilContent::kPreserved:
            SkDebugf("kPreserved\n");
            break;
    }

    SkDebugf("%s%d ops:\n", indent.c_str(), fOpChains.size());
    for (int i = 0; i < fOpChains.size(); ++i) {
        SkDebugf("%s*******************************\n", indent.c_str());
        if (!fOpChains[i].head()) {
            SkDebugf("%s%d: <combined forward or failed instantiation>\n", indent.c_str(), i);
        } else {
            SkDebugf("%s%d: %s\n", indent.c_str(), i, fOpChains[i].head()->name());
            SkRect bounds = fOpChains[i].bounds();
            SkDebugf("%sClippedBounds: [L: %.2f, T: %.2f, R: %.2f, B: %.2f]\n",
                     indent.c_str(),
                     bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom);
            for (const auto& op : GrOp::ChainRange<>(fOpChains[i].head())) {
                SkString info = SkTabString(op.dumpInfo(), 1);
                SkDebugf("%s%s\n", indent.c_str(), info.c_str());
                bounds = op.bounds();
                SkDebugf("%s\tClippedBounds: [L: %.2f, T: %.2f, R: %.2f, B: %.2f]\n",
                         indent.c_str(),
                         bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom);
            }
        }
    }

    if (close) {
        SkDebugf("%s--------------------------------------------------------------\n\n",
                 indent.c_str());
    }
}
#endif

#ifdef SK_DEBUG
void OpsTask::visitProxies_debugOnly(const GrVisitProxyFunc& func) const {
    auto textureFunc = [func](GrSurfaceProxy* tex, skgpu::Mipmapped mipmapped) {
        func(tex, mipmapped);
    };
    for (const OpChain& chain : fOpChains) {
        chain.visitProxies(textureFunc);
    }
}
#endif

////////////////////////////////////////////////////////////////////////////////

void OpsTask::onMakeSkippable() {
    this->deleteOps();
    fDeferredProxies.clear();
    fColorLoadOp = GrLoadOp::kLoad;
    SkASSERT(this->isColorNoOp());
}

bool OpsTask::onIsUsed(GrSurfaceProxy* proxyToCheck) const {
    bool used = false;
    for (GrSurfaceProxy* proxy : fSampledProxies) {
        if (proxy == proxyToCheck) {
            used = true;
            break;
        }
    }
#ifdef SK_DEBUG
    bool usedSlow = false;
    auto visit = [proxyToCheck, &usedSlow](GrSurfaceProxy* p, skgpu::Mipmapped) {
        if (p == proxyToCheck) {
            usedSlow = true;
        }
    };
    this->visitProxies_debugOnly(visit);
    SkASSERT(used == usedSlow);
#endif
    return used;
}

void OpsTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    SkASSERT(this->isClosed());
    if (this->isColorNoOp()) {
        return;
    }

    for (int i = 0; i < fDeferredProxies.size(); ++i) {
        SkASSERT(!fDeferredProxies[i]->isInstantiated());
        alloc->addInterval(fDeferredProxies[i], 0, 0, GrResourceAllocator::ActualUse::kNo,
                           GrResourceAllocator::AllowRecycling::kYes);
    }

    GrSurfaceProxy* targetSurface = this->target(0);
    SkASSERT(targetSurface);
    GrRenderTargetProxy* targetProxy = targetSurface->asRenderTargetProxy();

    if (!fOpChains.empty()) {
        unsigned int cur = alloc->curOp();
        alloc->addInterval(targetProxy, cur, cur + fOpChains.size() - 1,
                           GrResourceAllocator::ActualUse::kYes,
                           GrResourceAllocator::AllowRecycling::kYes);
    } else {
        alloc->addInterval(targetProxy, alloc->curOp(), alloc->curOp(),
                           GrResourceAllocator::ActualUse::kYes,
                           GrResourceAllocator::AllowRecycling::kYes);
        alloc->incOps();
    }

    GrResourceAllocator::AllowRecycling allowRecycling =
            targetProxy->wrapsVkSecondaryCB() ? GrResourceAllocator::AllowRecycling::kNo
                                              : GrResourceAllocator::AllowRecycling::kYes;

    auto gather = [alloc, allowRecycling SkDEBUGCODE(, this)](GrSurfaceProxy* p, skgpu::Mipmapped) {
        alloc->addInterval(p,
                           alloc->curOp(),
                           alloc->curOp(),
                           GrResourceAllocator::ActualUse::kYes,
                           allowRecycling
                           SkDEBUGCODE(, this->target(0) == p));
    };
    for (const OpChain& recordedOp : fOpChains) {
        recordedOp.visitProxies(gather);
        alloc->incOps();
    }
}

void OpsTask::recordOp(
        GrOp::Owner op, bool usesMSAA, GrProcessorSet::Analysis processorAnalysis,
        GrAppliedClip* clip, const GrDstProxyView* dstProxyView, const GrCaps& caps) {
    GrSurfaceProxy* proxy = this->target(0);
#ifdef SK_DEBUG
    op->validate();
    SkASSERT(processorAnalysis.requiresDstTexture() == (dstProxyView && dstProxyView->proxy()));
    SkASSERT(proxy);
    SkASSERT(!this->isClosed());
    if (proxy->asRenderTargetProxy()->numSamples() == 1 && usesMSAA) {
        SkASSERT(caps.supportsDynamicMSAA(proxy->asRenderTargetProxy()));
    }
#endif

    if (!op->bounds().isFinite()) {
        return;
    }

    fUsesMSAASurface |= usesMSAA;
    fTotalBounds.join(op->bounds());

    GR_AUDIT_TRAIL_ADD_OP(fAuditTrail, op.get(), proxy->uniqueID());
    GrOP_INFO("opsTask: %d Recording (%s, opID: %u)\n"
              "\tBounds [L: %.2f, T: %.2f R: %.2f B: %.2f]\n",
               this->uniqueID(),
               op->name(),
               op->uniqueID(),
               op->bounds().fLeft, op->bounds().fTop,
               op->bounds().fRight, op->bounds().fBottom);
    GrOP_INFO(SkTabString(op->dumpInfo(), 1).c_str());
    GrOP_INFO("\tOutcome:\n");

    if (!fOpChains.empty()) {
        size_t n = static_cast<size_t>(fOpChains.size());
        std::vector<std::array<float, 4>> chainBounds(n);
        for (size_t idx = 0; idx < n; ++idx) {
            rect_to_4(fOpChains[SkToInt(idx)].bounds(), chainBounds[idx].data());
        }
        float opBounds4[4];
        rect_to_4(op->bounds(), opBounds4);

        struct RecordCtx {
            OpsTask* self;
            GrOp::Owner* op;
            GrProcessorSet::Analysis analysis;
            const GrDstProxyView* dstProxyView;
            GrAppliedClip* clip;
            const GrCaps* caps;
        };
        RecordCtx rctx{this, &op, processorAnalysis, dstProxyView, clip, &caps};

        auto tryAppendCb = [](void* rawCtx, size_t chainIdx) -> bool {
            auto* rc = static_cast<RecordCtx*>(rawCtx);
            OpChain& candidate = rc->self->fOpChains[SkToInt(chainIdx)];
            *rc->op = candidate.appendOp(std::move(*rc->op), rc->analysis, rc->dstProxyView,
                                         rc->clip, *rc->caps, rc->self->fArenas->arenaAlloc(),
                                         rc->self->fAuditTrail);
            return !(*rc->op);
        };

        ptrdiff_t mergedIdx = skia_rs_ganesh_ops_draw_ops_task_record_op_search(
                reinterpret_cast<const float (*)[4]>(chainBounds.data()),
                n,
                opBounds4,
                tryAppendCb,
                &rctx);
        if (mergedIdx >= 0) {
            return;
        }
    } else {
        GrOP_INFO("\t\tBackward: FirstOp\n");
    }

    if (clip) {
        clip = fArenas->arenaAlloc()->make<GrAppliedClip>(std::move(*clip));
        SkDEBUGCODE(fNumClips++;)
    }
    fOpChains.emplace_back(std::move(op), processorAnalysis, clip, dstProxyView);
}

void OpsTask::forwardCombine(const GrCaps& caps) {
    SkASSERT(!this->isClosed());
    GrOP_INFO("opsTask: %d ForwardCombine %d ops:\n", this->uniqueID(), fOpChains.size());

    if (fOpChains.size() < 2) {
        return;
    }

    size_t n = static_cast<size_t>(fOpChains.size());
    std::vector<std::array<float, 4>> chainBounds(n);
    for (size_t idx = 0; idx < n; ++idx) {
        rect_to_4(fOpChains[SkToInt(idx)].bounds(), chainBounds[idx].data());
    }

    struct ForwardCtx {
        OpsTask* self;
        const GrCaps* caps;
    };
    ForwardCtx fctx{this, &caps};

    auto tryPrependCb = [](void* rawCtx, size_t i, size_t j) -> bool {
        auto* fc = static_cast<ForwardCtx*>(rawCtx);
        OpChain& chain = fc->self->fOpChains[SkToInt(i)];
        OpChain& candidate = fc->self->fOpChains[SkToInt(j)];
        return candidate.prependChain(&chain, *fc->caps, fc->self->fArenas->arenaAlloc(),
                                      fc->self->fAuditTrail);
    };

    skia_rs_ganesh_ops_draw_ops_task_forward_combine(
            reinterpret_cast<float (*)[4]>(chainBounds.data()),
            n,
            tryPrependCb,
            &fctx);
}

GrRenderTask::ExpectedOutcome OpsTask::onMakeClosed(GrRecordingContext* rContext,
                                                    SkIRect* targetUpdateBounds) {
    this->forwardCombine(*rContext->priv().caps());
    GrSurfaceProxy* proxy = this->target(0);
    float bsBounds4[4], totalBounds4[4];
    rect_to_4(proxy->backingStoreBoundsRect(), bsBounds4);
    rect_to_4(fTotalBounds, totalBounds4);
    int32_t clipped4[4], update4[4];
    if (skia_rs_ganesh_ops_draw_ops_task_compute_closed_bounds(
                this->isColorNoOp(),
                bsBounds4,
                totalBounds4,
                fTargetOrigin == kBottomLeft_GrSurfaceOrigin,
                proxy->backingStoreDimensions().height(),
                clipped4,
                update4)) {
        fClippedContentBounds = irect_from_4(clipped4);
        *targetUpdateBounds = irect_from_4(update4);
        return ExpectedOutcome::kTargetDirty;
    }
    return ExpectedOutcome::kTargetUnchanged;
}

}  // namespace skgpu::ganesh
