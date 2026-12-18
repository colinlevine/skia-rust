/*
 * Thin C++ bridge delegating Graphite Sparse Strips logic to safe Rust
 * (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/gpu/graphite/render/EndCapRenderStep.cpp
 * - src/gpu/graphite/render/WideTileRenderStep.cpp
 * - src/gpu/graphite/sparse_strips/AlphaAtlasManager.cpp
 * - src/gpu/graphite/sparse_strips/Flatten.cpp
 * - src/gpu/graphite/sparse_strips/StripGenerator.cpp
 */

#include "src/gpu/graphite/render/EndCapRenderStep.h"
#include "src/gpu/graphite/render/WideTileRenderStep.h"
#include "src/gpu/graphite/sparse_strips/AlphaAtlasManager.h"
#include "src/gpu/graphite/sparse_strips/Flatten.h"
#include "src/gpu/graphite/sparse_strips/StripGenerator.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkDebug.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/DrawTypes.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/draw/DrawOrder.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/draw/DrawWriter.h"
#include "src/gpu/graphite/geom/EndCaps.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"
#include "src/gpu/graphite/sparse_strips/MakeStrips.h"
#include "src/gpu/graphite/sparse_strips/Polyline.h"
#include "src/gpu/graphite/sparse_strips/SparseStripsConfig.h"
#include "src/gpu/graphite/sparse_strips/Tiler.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"
#include "src/sksl/SkSLString.h"

#include <algorithm>
#include <cstring>
#include <vector>

namespace skgpu::graphite {

// ============================================================================
// 1. EndCapRenderStep
// ============================================================================

EndCapRenderStep::EndCapRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kEndCap,
                     Flags::kAppendInstances | Flags::kEmitsCoverage
                                             | Flags::kPerformsShading
                                             | Flags::kHasTextures
                                             | Flags::kNoSelfIntersections,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*vertexAttrs=*/{},
                     /*instanceAttrs=*/
                     {{"tileBounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"mask", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"texPage", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"rectCoord", SkSLType::kFloat2},
                       {"maskIndex", SkSLType::kUInt},
                       {"texPageVarying", SkSLType::kInt}}}) {}

EndCapRenderStep::~EndCapRenderStep() {}

std::string EndCapRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return skia_rs_opt_ss_endcap_vertex_sksl();
}

std::string EndCapRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string result;
    for (int i = 0; i < SparseStripConfig::kMaxTexturePages; ++i) {
        result += EmitSamplerLayout(bindingReqs, nextBindingIndex);
        SkSL::String::appendf(&result, " sampler2D alpha_text_%d;", i);
    }
    return result;
}

const char* EndCapRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_opt_ss_endcap_fragment_sksl();
}

void EndCapRenderStep::writeVertices(DrawWriter* writer,
                                     StorageContext* /*storageContext*/,
                                     const DrawParams& params,
                                     uint32_t ssboIndex) const {
    SkASSERT(params.geometry().isEndCaps());
    const auto& endCaps = params.geometry().endCaps();

    int32_t start = endCaps.drawStartIndex();
    int32_t end = endCaps.drawEndIndex();
    if (start >= end) {
        return;
    }

    SkM44 invM;
    if (!params.transform().matrix().invert(&invM)) {
        return;
    }
    float invColMajor[16];
    invM.getColMajor(invColMajor);

    DrawWriter::Instances instances{*writer, {}, {}, 4};
    instances.reserve(end - start);

    float depth = params.order().depthAsFloat();
    const auto& caps = endCaps.caps();
    for (int32_t i = start; i < end; ++i) {
        const auto& cap = caps[i];
        OptBackendsEndCapInstance inst = skia_rs_opt_ss_pack_endcap_instance(
                cap.fX, cap.fY, cap.fWidth, depth, ssboIndex,
                static_cast<uint32_t>(cap.fAlphaIndex), cap.fTexPage, invColMajor);
        instances.append(1) << inst.l << inst.t << inst.r << inst.b << inst.depth
                            << inst.ssbo_index << inst.alpha_index << inst.tex_page
                            << inst.mat0[0] << inst.mat0[1] << inst.mat0[2]
                            << inst.mat1[0] << inst.mat1[1] << inst.mat1[2]
                            << inst.mat2[0] << inst.mat2[1] << inst.mat2[2];
    }
}

void EndCapRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    SkASSERT(params.geometry().isEndCaps());
    const auto& proxies = params.geometry().endCaps().proxies();

    for (int i = 0; i < SparseStripConfig::kMaxTexturePages; ++i) {
        SkASSERT(proxies[i] != nullptr);
        gatherer->add(proxies[i], {SkFilterMode::kNearest, SkTileMode::kClamp});
    }
}

// ============================================================================
// 2. WideTileRenderStep
// ============================================================================

WideTileRenderStep::WideTileRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kWideTile,
                     Flags::kAppendInstances | Flags::kPerformsShading
                                             | Flags::kNoSelfIntersections,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*vertexAttrs=*/{},
                     /*instanceAttrs=*/
                     {{"tileBounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}},
                     /*storageUniforms=*/{}) {}

WideTileRenderStep::~WideTileRenderStep() {}

std::string WideTileRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return skia_rs_opt_ss_widetile_vertex_sksl();
}

void WideTileRenderStep::writeVertices(DrawWriter* writer,
                                       StorageContext* /*storageContext*/,
                                       const DrawParams& params,
                                       uint32_t ssboIndex) const {
    const auto& tiles = params.geometry().wideTiles().tiles();
    if (tiles.empty()) {
        return;
    }

    SkM44 invM;
    if (!params.transform().matrix().invert(&invM)) {
        return;
    }
    float invColMajor[16];
    invM.getColMajor(invColMajor);

    DrawWriter::Instances instances{*writer, {}, {}, 4};
    instances.reserve(tiles.size());

    float depth = params.order().depthAsFloat();
    for (const auto& tile : tiles) {
        OptBackendsWideTileInstance inst = skia_rs_opt_ss_pack_widetile_instance(
                tile.fX, tile.fY, tile.fWidth, depth, ssboIndex, invColMajor);
        instances.append(1) << inst.l << inst.t << inst.r << inst.b << inst.depth
                            << inst.ssbo_index
                            << inst.mat0[0] << inst.mat0[1] << inst.mat0[2]
                            << inst.mat1[0] << inst.mat1[1] << inst.mat1[2]
                            << inst.mat2[0] << inst.mat2[1] << inst.mat2[2];
    }
}

void WideTileRenderStep::writeUniformsAndTextures(const DrawParams&,
                                                  PipelineDataGatherer*) const {}

// ============================================================================
// 3. AlphaAtlasManager
// ============================================================================

AlphaAtlasManager::AlphaAtlasManager(Recorder* recorder)
        : fRecorder(recorder)
        , fNullBufferUsedBytes(0)
        , fActiveSlot(0)
        , fLastGpuSlot(0)
        , fLastRetiredSlot(kInvalidSlot)
        , fNextPageRowCount(SparseStripConfig::kInitialAtlasRows) {}

bool AlphaAtlasManager::createPageInSlot(int32_t slot, int32_t minRequiredBytes) {
    SkASSERT(slot < SparseStripConfig::kMaxTexturePages);
    SkASSERT(!fPages[slot].isValid());

    int32_t rows = 0;
    int32_t nextRows = 0;
    if (!skia_rs_opt_ss_compute_new_page_rows(
                fNextPageRowCount, minRequiredBytes, &rows, &nextRows)) {
        return false;
    }

    const Caps* caps = fRecorder->priv().caps();
    TextureInfo info = caps->getDefaultSampledTextureInfo(SparseStripConfig::kColorType,
                                                          Mipmapped::kNo,
                                                          fRecorder->priv().isProtected(),
                                                          Renderable::kNo);

    sk_sp<TextureProxy> proxy = TextureProxy::Make(caps,
                                                   fRecorder->priv().resourceProvider(),
                                                   SkISize::Make(SparseStripConfig::kAtlasWidth, rows),
                                                   info,
                                                   Budgeted::kYes,
                                                   "AlphaAtlas");
    if (!proxy) {
        return false;
    }

    TexturePage& page = fPages[slot];
    page.fTexture = std::move(proxy);
    page.fRowCount = rows;
    page.fCapacityBytes = rows * SparseStripConfig::kAtlasWidthBytes;
    page.fUsedBytes = 0;
    page.fUploadedRows = 0;
    page.fAlphaBuffer.clear();
    page.fAlphaBuffer.reserve(page.fCapacityBytes);

    fNextPageRowCount = nextRows;
    return true;
}

uint8_t* AlphaAtlasManager::requestAlphaSpace(int32_t numBytes) {
    OptBackendsAtlasPageSnap snaps[2] = {
            {fPages[0].isValid(), fPages[0].fRowCount, fPages[0].fCapacityBytes,
             fPages[0].fUsedBytes, fPages[0].fUploadedRows,
             static_cast<int32_t>(fPages[0].fAlphaBuffer.size())},
            {fPages[1].isValid(), fPages[1].fRowCount, fPages[1].fCapacityBytes,
             fPages[1].fUsedBytes, fPages[1].fUploadedRows,
             static_cast<int32_t>(fPages[1].fAlphaBuffer.size())},
    };
    OptBackendsRequestSpaceOut plan =
            skia_rs_opt_ss_plan_request_space(fActiveSlot, snaps, numBytes);
    switch (plan.action) {
        case 1:  // AppendNull
            return fNullBuffer.append(numBytes);
        case 2: {  // CreateAndAppend
            if (!this->createPageInSlot(plan.slot, plan.min_bytes)) {
                return nullptr;
            }
            fActiveSlot = plan.slot;
            fLastGpuSlot = fActiveSlot;
            return fPages[fActiveSlot].fAlphaBuffer.append(numBytes);
        }
        case 3:  // AppendSlot
            fLastGpuSlot = plan.slot;
            return fPages[plan.slot].fAlphaBuffer.append(numBytes);
        case 4:  // SwitchToNullAndAppend
            fActiveSlot = kNullSlot;
            return fNullBuffer.append(numBytes);
        default:
            return nullptr;
    }
}

std::optional<std::pair<int32_t, uint16_t>> AlphaAtlasManager::finalizeRun() {
    OptBackendsAtlasPageSnap snaps[2] = {
            {fPages[0].isValid(), fPages[0].fRowCount, fPages[0].fCapacityBytes,
             fPages[0].fUsedBytes, fPages[0].fUploadedRows,
             static_cast<int32_t>(fPages[0].fAlphaBuffer.size())},
            {fPages[1].isValid(), fPages[1].fRowCount, fPages[1].fCapacityBytes,
             fPages[1].fUsedBytes, fPages[1].fUploadedRows,
             static_cast<int32_t>(fPages[1].fAlphaBuffer.size())},
    };
    OptBackendsFinalizeRunOut plan = skia_rs_opt_ss_plan_finalize_run(
            fActiveSlot, snaps, static_cast<int32_t>(fNullBuffer.size()), fNullBufferUsedBytes);
    switch (plan.action) {
        case 1: {  // CommitNull
            fNullBufferUsedBytes = plan.run_bytes_or_used;
            return std::make_pair(plan.run_start_idx, kNullSlot);
        }
        case 2: {  // CommitInPlace
            fPages[plan.slot].fUsedBytes = plan.run_bytes_or_used;
            return std::make_pair(plan.run_start_idx, static_cast<uint16_t>(plan.slot));
        }
        case 3: {  // SpillToNull
            SkASSERT(fNullBuffer.empty());
            TexturePage& activePage = fPages[plan.slot];
            uint8_t* dst = fNullBuffer.append(plan.run_bytes_or_used);
            std::memcpy(dst,
                        activePage.fAlphaBuffer.data() + plan.run_start_idx,
                        plan.run_bytes_or_used);
            activePage.fAlphaBuffer.resize(activePage.fUsedBytes);
            fActiveSlot = kNullSlot;
            fNullBufferUsedBytes = fNullBuffer.size();
            return std::make_pair(0, kNullSlot);
        }
        case 4: {  // SpillToNextSlot
            if (!this->createPageInSlot(plan.next_slot, plan.run_bytes_or_used)) {
                return std::nullopt;
            }
            TexturePage& activePage = fPages[plan.slot];
            TexturePage& newPage = fPages[plan.next_slot];
            uint8_t* dst = newPage.fAlphaBuffer.append(plan.run_bytes_or_used);
            std::memcpy(dst,
                        activePage.fAlphaBuffer.data() + plan.run_start_idx,
                        plan.run_bytes_or_used);
            activePage.fAlphaBuffer.resize(activePage.fUsedBytes);
            fActiveSlot = plan.next_slot;
            newPage.fUsedBytes = plan.run_bytes_or_used;
            return std::make_pair(0, static_cast<uint16_t>(fActiveSlot));
        }
        default:
            return std::nullopt;
    }
}

void AlphaAtlasManager::recordUploads(DrawContext* dc) {
    for (int32_t i = 0; i < SparseStripConfig::kMaxTexturePages; ++i) {
        TexturePage& page = fPages[i];
        OptBackendsAtlasPageSnap snap{
                page.isValid(), page.fRowCount, page.fCapacityBytes,
                page.fUsedBytes, page.fUploadedRows,
                static_cast<int32_t>(page.fAlphaBuffer.size()),
        };
        OptBackendsPageUploadPlan plan = skia_rs_opt_ss_plan_page_upload(&snap);
        if (!plan.needs_upload) {
            continue;
        }
        SkASSERT(page.fTexture);
        if (plan.zero_pad_bytes > 0) {
            uint8_t* ptr = page.fAlphaBuffer.append(plan.zero_pad_bytes);
            std::memset(ptr, 0, plan.zero_pad_bytes);
        }

        MipLevel level;
        level.fPixels =
                page.fAlphaBuffer.data() + (plan.start_row * SparseStripConfig::kAtlasWidthBytes);
        level.fRowBytes = SparseStripConfig::kAtlasWidthBytes;
        SkIRect dstRect = SkIRect::MakeXYWH(
                0, plan.start_row, SparseStripConfig::kAtlasWidth, plan.pending_rows);

        Swizzle readSwizzle = ReadSwizzleForColorType(
                SparseStripConfig::kColorType,
                TextureInfoPriv::ViewFormat(page.fTexture->textureInfo()));
        TextureProxyView proxyView(page.fTexture, readSwizzle);

        SkColorInfo srcColorInfo(SparseStripConfig::kColorType, kPremul_SkAlphaType, nullptr);
        SkColorInfo dstColorInfo(SparseStripConfig::kColorType, kPremul_SkAlphaType, nullptr);
        UploadSource source = UploadSource::Make(fRecorder->priv().caps(),
                                                 proxyView,
                                                 srcColorInfo,
                                                 dstColorInfo,
                                                 SkSpan<const MipLevel>(&level, 1),
                                                 dstRect);
        if (dc) {
            dc->recordUpload(fRecorder, source, nullptr);
        }

        page.fUploadedRows = plan.total_used_rows;
        page.fUsedBytes = plan.padded_size;
    }

    int32_t retireSlot = skia_rs_opt_ss_select_slot_to_retire(
            fPages[0].isValid(), fPages[1].isValid(), fActiveSlot, fLastGpuSlot);
    if (retireSlot != kInvalidSlot) {
        SkASSERT(fPages[retireSlot].isValid());
        fPages[retireSlot].reset();
        fLastRetiredSlot = retireSlot;
    }
}

bool AlphaAtlasManager::resolveNullCaps(EndCaps* ends) {
    SkASSERT(ends && ends->hasNullCaps() && fNullBuffer.size() > 0);
    int32_t firstNull = ends->firstNullCapIndex();
    auto& caps = ends->caps();
    SkASSERT(firstNull >= 0 && firstNull < caps.size());

    if (fLastRetiredSlot == kInvalidSlot) {
        return false;
    }
    SkASSERT(!fPages[fLastRetiredSlot].isValid());
    int32_t currentSlot = fLastRetiredSlot;

    int32_t nullBytes = fNullBuffer.size() - caps[firstNull].fAlphaIndex;
    if (!this->createPageInSlot(currentSlot,
                                std::min(nullBytes, SparseStripConfig::kMaxAtlasBytes))) {
        return false;
    }
    fLastRetiredSlot = kInvalidSlot;

    int32_t nextNull = firstNull;
    int32_t roundStartCap = firstNull;
    for (; nextNull < caps.size(); ++nextNull) {
        int32_t alphaIndex = caps[nextNull].fAlphaIndex;
        int32_t capBytes = caps[nextNull].fWidth * SparseStripConfig::kTileHeight;
        SkASSERT(capBytes > 0);

        if (fPages[currentSlot].fUsedBytes + capBytes > fPages[currentSlot].fCapacityBytes) {
            int32_t otherSlot = currentSlot ^ 1;
            if (!fPages[otherSlot].isValid() || fPages[otherSlot].fUsedBytes == 0) {
                if (fPages[otherSlot].isValid()) {
                    fPages[otherSlot].reset();
                }
                int32_t remainingBytes = fNullBuffer.size() - alphaIndex;
                if (!this->createPageInSlot(
                            otherSlot,
                            std::min(remainingBytes, SparseStripConfig::kMaxAtlasBytes))) {
                    break;
                }
                if (fPages[otherSlot].fUsedBytes + capBytes >
                    fPages[otherSlot].fCapacityBytes) {
                    fPages[otherSlot].reset();
                    break;
                }
                currentSlot = otherSlot;
            } else {
                break;
            }
        }

        TexturePage& page = fPages[currentSlot];
        uint8_t* dst = page.fAlphaBuffer.append(capBytes);
        std::memcpy(dst, fNullBuffer.data() + alphaIndex, capBytes);

        caps[nextNull].fTexPage = static_cast<uint16_t>(currentSlot);
        caps[nextNull].fAlphaIndex = page.fUsedBytes;
        page.fUsedBytes += capBytes;
    }

    if (nextNull == roundStartCap) {
        return false;
    }

    ends->setDrawStartIndex(roundStartCap);
    if (nextNull == caps.size()) {
        ends->clearNullCaps();
        fNullBuffer.clear();
        fNullBufferUsedBytes = 0;
    } else {
        ends->setFirstNullCapIndex(nextNull);
    }

    this->populateProxies(ends);
    fActiveSlot = currentSlot;
    fLastGpuSlot = currentSlot;
    return true;
}

void AlphaAtlasManager::populateProxies(EndCaps* ends) const {
    if (ends->empty()) {
        return;
    }
    int32_t src0 = 0, src1 = 0;
    bool ok = skia_rs_opt_ss_proxy_slot_sources(
            fPages[0].isValid(), fPages[1].isValid(), &src0, &src1);
    SkASSERT(ok);
    if (!ok) {
        return;
    }
    ends->setProxy(0, fPages[src0].fTexture);
    ends->setProxy(1, fPages[src1].fTexture);
}

void AlphaAtlasManager::freeGpuResources() {
    for (int32_t i = 0; i < SparseStripConfig::kMaxTexturePages; ++i) {
        fPages[i].reset();
    }
    fNullBuffer.clear();
    fNullBufferUsedBytes = 0;
    fActiveSlot = 0;
    fLastGpuSlot = 0;
    fLastRetiredSlot = kInvalidSlot;
    fNextPageRowCount = SparseStripConfig::kInitialAtlasRows;
}

// ============================================================================
// 4. Flatten
// ============================================================================

namespace {

void flatten_via_rust(const SkPath& path,
                      const SkMatrix& ctm,
                      const SkIRect& clip,
                      Polyline* polyline,
                      bool shouldCull,
                      bool shouldSimplify) {
    std::vector<uint8_t> verbs;
    std::vector<OptBackendsPoint> points;
    std::vector<float> weights;

    SkPath::Iter iter(path, false);
    SkPoint pts[4];
    SkPath::Verb verb;
    while ((verb = iter.next(pts)) != SkPath::kDone_Verb) {
        switch (verb) {
            case SkPath::kMove_Verb:
                verbs.push_back(0);
                points.push_back({pts[0].fX, pts[0].fY});
                break;
            case SkPath::kLine_Verb:
                verbs.push_back(1);
                points.push_back({pts[1].fX, pts[1].fY});
                break;
            case SkPath::kQuad_Verb:
                verbs.push_back(2);
                points.push_back({pts[1].fX, pts[1].fY});
                points.push_back({pts[2].fX, pts[2].fY});
                break;
            case SkPath::kConic_Verb:
                verbs.push_back(3);
                points.push_back({pts[1].fX, pts[1].fY});
                points.push_back({pts[2].fX, pts[2].fY});
                weights.push_back(iter.conicWeight());
                break;
            case SkPath::kCubic_Verb:
                verbs.push_back(4);
                points.push_back({pts[1].fX, pts[1].fY});
                points.push_back({pts[2].fX, pts[2].fY});
                points.push_back({pts[3].fX, pts[3].fY});
                break;
            case SkPath::kClose_Verb:
                verbs.push_back(5);
                break;
            default:
                break;
        }
    }

    float m9[9];
    ctm.get9(m9);
    OptBackendsPoints res = skia_rs_opt_ss_flatten_path(
            verbs.data(), verbs.size(),
            points.data(), points.size(),
            weights.data(), weights.size(),
            m9, ctm.isIdentity(),
            clip.fLeft, clip.fTop, clip.fRight, clip.fBottom,
            shouldCull, shouldSimplify);

    polyline->reserve(static_cast<int>(res.len));
    for (size_t i = 0; i < res.len; ++i) {
        if (std::isnan(res.ptr[i].x)) {
            polyline->appendSentinel();
        } else {
            polyline->appendPoint({res.ptr[i].x, res.ptr[i].y});
        }
    }
    skia_rs_opt_free_points(res);
}

}  // namespace

void Flatten::processPathsSimd(
        const SkPath& path, const SkMatrix& ctm, const SkIRect& clip, Polyline* polyline) {
    flatten_via_rust(path, ctm, clip, polyline, /*shouldCull=*/true, /*shouldSimplify=*/true);
}

void Flatten::processPathsScalar(
        const SkPath& path, const SkMatrix& ctm, const SkIRect& clip, Polyline* polyline) {
    flatten_via_rust(path, ctm, clip, polyline, /*shouldCull=*/true, /*shouldSimplify=*/true);
}

#if defined(GPU_TEST_UTILS)
void Flatten::processPathsSimdTest(
        const SkPath& path, const SkMatrix& ctm, const SkIRect& clip, Polyline* polyline) {
    flatten_via_rust(path, ctm, clip, polyline, /*shouldCull=*/false, /*shouldSimplify=*/false);
}

void Flatten::processPathsScalarTest(
        const SkPath& path, const SkMatrix& ctm, const SkIRect& clip, Polyline* polyline) {
    flatten_via_rust(path, ctm, clip, polyline, /*shouldCull=*/false, /*shouldSimplify=*/false);
}

void Flatten::processPathsSimdTest(
        const SkPath& path, const SkMatrix& ctm, float width, float height, Polyline* polyline) {
    this->processPathsSimdTest(path, ctm, SkIRect::MakeWH(width, height), polyline);
}

void Flatten::processPathsScalarTest(
        const SkPath& path, const SkMatrix& ctm, float width, float height, Polyline* polyline) {
    this->processPathsScalarTest(path, ctm, SkIRect::MakeWH(width, height), polyline);
}
#endif

// ============================================================================
// 5. StripGenerator
// ============================================================================

StripGenerator::StripGenerator(int width,
                               int height,
                               const SparseStripConfig::LUTArray& maskLUT,
                               Recorder* recorder)
        : fWidth(width)
        , fHeight(height)
        , fMaskLUT(maskLUT)
        , fRecorder(recorder)
        , fWindingHistogram(skia_rs_opt_ss_winding_histogram_size(height))
        , fCulled(true) {}

StripGenerator::~StripGenerator() = default;

#if defined(GPU_TEST_UTILS)
StripGenerator::DebugCaptureFn& StripGenerator::DebugCaptureCallbackStorage() {
    static DebugCaptureFn* gFn = new DebugCaptureFn();
    return *gFn;
}

void StripGenerator::SetDebugCaptureCallback(DebugCaptureFn fn) {
    DebugCaptureCallbackStorage() = std::move(fn);
}

const StripGenerator::DebugCaptureFn& StripGenerator::GetDebugCaptureCallback() {
    return DebugCaptureCallbackStorage();
}
#endif

bool StripGenerator::processGeometry(const SkPath& path, const SkMatrix& ctm) {
    return this->processGeometry(path, ctm, SkIRect::MakeWH(fWidth, fHeight));
}

bool StripGenerator::processGeometry(const SkPath& path, const SkMatrix& ctm, const SkIRect& clip) {
#if defined(GPU_TEST_UTILS)
    if (const DebugCaptureFn& captureFn = GetDebugCaptureCallback()) {
        captureFn(path, ctm, clip, SkISize::Make(fWidth, fHeight));
    }
#endif
    fEnds.clear();
    fWides.clear();

    int32_t snapped[4] = {};
    if (!skia_rs_opt_ss_compute_tile_clip(
                fWidth, fHeight, clip.fLeft, clip.fTop, clip.fRight, clip.fBottom, snapped)) {
        return true;
    }
    SkIRect tileClip = SkIRect::MakeLTRB(snapped[0], snapped[1], snapped[2], snapped[3]);

    AlphaAtlasManager* atlasManager =
            fRecorder->priv().getOrCreateAtlasProvider()->alphaAtlasManager();
    if (!atlasManager) {
        return false;
    }

    Flatten flattener;
    Polyline polyline;
    flattener.processPaths<FlattenMode::kSimd>(path, ctm, tileClip, &polyline);

    if (polyline.count() == 0 && !path.isInverseFillType()) {
        return true;
    }

    fWindingHistogram.resize(skia_rs_opt_ss_winding_histogram_size(fHeight));
    if (fCulled) {
        fWindingHistogram.clear();
    }
#if defined(SK_DEBUG)
    for (int16_t winding : fWindingHistogram.data()) {
        SkASSERT(winding == 0);
    }
#endif

    Tiles<SparseStripConfig::kTileWidth, SparseStripConfig::kTileHeight> tiler;
    fCulled = tiler.makeTilesMSAA(polyline, tileClip, &fWindingHistogram);
    tiler.sortTiles();

    bool success =
            MakeStrips::MsaaSimd<SparseStripConfig::kTileWidth, SparseStripConfig::kTileHeight>(
                    tiler,
                    &fWides,
                    &fEnds,
                    atlasManager,
                    path.getFillType(),
                    polyline,
                    fMaskLUT,
                    fCulled,
                    fWindingHistogram,
                    tileClip);
    if (!success) {
        return false;
    }

    if (!fEnds.empty()) {
        atlasManager->populateProxies(&fEnds);
    }
    return true;
}

bool StripGenerator::cleanupNullCaps() {
    AlphaAtlasManager* atlasManager =
            fRecorder->priv().getOrCreateAtlasProvider()->alphaAtlasManager();
    SkASSERT(atlasManager);
    return atlasManager->resolveNullCaps(&fEnds);
}

}  // namespace skgpu::graphite
