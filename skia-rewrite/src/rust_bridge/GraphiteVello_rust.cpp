/*
 * Thin C++ bridge delegating Graphite Vello compute step descriptors and dispatch
 * planning to safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/gpu/graphite/compute/VelloComputeSteps.cpp
 * - src/gpu/graphite/compute/VelloRenderer.cpp
 */

#include "src/gpu/graphite/compute/VelloComputeSteps.h"
#include "src/gpu/graphite/compute/VelloRenderer.h"

#include "include/core/SkPath.h"
#include "include/core/SkTypes.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkLog.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "src/core/SkGeometry.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include <algorithm>
#include <array>
#include <string>

namespace skgpu::graphite {

// ============================================================================
// VelloComputeSteps
// ============================================================================

std::string_view VelloStageName(vello_cpp::ShaderStage stage) {
    auto name = vello_cpp::shader(stage).name();
    return {name.data(), name.length()};
}

WorkgroupSize VelloStageLocalSize(vello_cpp::ShaderStage stage) {
    auto wgSize = vello_cpp::shader(stage).workgroup_size();
    return WorkgroupSize(wgSize.x, wgSize.y, wgSize.z);
}

skia_private::TArray<ComputeStep::WorkgroupBufferDesc> VelloWorkgroupBuffers(
        vello_cpp::ShaderStage stage) {
    auto wgBuffers = vello_cpp::shader(stage).workgroup_buffers();
    skia_private::TArray<ComputeStep::WorkgroupBufferDesc> result;
    if (!wgBuffers.empty()) {
        result.reserve(wgBuffers.size());
        for (const auto& desc : wgBuffers) {
            result.push_back({desc.size_in_bytes, desc.index});
        }
    }
    return result;
}

ComputeStep::NativeShaderSource VelloNativeShaderSource(vello_cpp::ShaderStage stage,
                                                        ComputeStep::NativeShaderFormat format) {
    using NativeFormat = ComputeStep::NativeShaderFormat;
    const auto& shader = vello_cpp::shader(stage);
    ::rust::Str source;
    int32_t fmtId = -1;
    switch (format) {
#if VELLO_WGSL_SHADERS
        case NativeFormat::kWGSL:
            source = shader.wgsl();
            fmtId = 0;
            break;
#endif
#if VELLO_MSL_SHADERS
        case NativeFormat::kMSL:
            source = shader.msl();
            fmtId = 1;
            break;
#endif
        default:
            return {std::string_view(), ""};
    }

    size_t epLen = 0;
    const char* ep = skia_rs_opt_vello_entry_point(fmtId, &epLen);
    return {{source.data(), source.length()}, std::string(ep, epLen)};
}

namespace {

ComputeStep::ResourceType to_resource_type(int32_t raw) {
    switch (raw) {
        case 0: return ComputeStep::ResourceType::kUniformBuffer;
        case 1: return ComputeStep::ResourceType::kStorageBuffer;
        case 2: return ComputeStep::ResourceType::kReadOnlyStorageBuffer;
        case 3: return ComputeStep::ResourceType::kIndirectBuffer;
        case 4: return ComputeStep::ResourceType::kWriteOnlyStorageTexture;
        case 5: return ComputeStep::ResourceType::kReadOnlyTexture;
        case 6: return ComputeStep::ResourceType::kSampledTexture;
        default: return ComputeStep::ResourceType::kStorageBuffer;
    }
}

ComputeStep::ResourcePolicy to_resource_policy(int32_t raw) {
    switch (raw) {
        case 1: return ComputeStep::ResourcePolicy::kClear;
        case 2: return ComputeStep::ResourcePolicy::kMapped;
        default: return ComputeStep::ResourcePolicy::kNone;
    }
}

skia_private::TArray<ComputeStep::ResourceDesc> rust_step_resources(int32_t stepKind) {
    OptBackendsVelloResourceDesc raw[12];
    size_t count = skia_rs_opt_vello_step_resources(stepKind, raw, std::size(raw));
    skia_private::TArray<ComputeStep::ResourceDesc> out;
    out.reserve(static_cast<int>(count));
    for (size_t i = 0; i < count && i < std::size(raw); ++i) {
        out.push_back({
                to_resource_type(raw[i].resource_type),
                ComputeStep::DataFlow::kShared,
                to_resource_policy(raw[i].policy),
                raw[i].slot,
        });
    }
    return out;
}

template <typename C>
SkSpan<const ComputeStep::ResourceDesc> as_res_span(C&& c) {
    return SkSpan(std::data(c), std::size(c));
}

}  // namespace

VelloPathtagReduceStep::VelloPathtagReduceStep() : VelloStep(as_res_span(rust_step_resources(0))) {}
VelloPathtagScanSmallStep::VelloPathtagScanSmallStep()
        : VelloStep(as_res_span(rust_step_resources(1))) {}
VelloPathtagReduce2Step::VelloPathtagReduce2Step()
        : VelloStep(as_res_span(rust_step_resources(2))) {}
VelloPathtagScan1Step::VelloPathtagScan1Step() : VelloStep(as_res_span(rust_step_resources(3))) {}
VelloPathtagScanLargeStep::VelloPathtagScanLargeStep()
        : VelloStep(as_res_span(rust_step_resources(4))) {}
VelloBboxClearStep::VelloBboxClearStep() : VelloStep(as_res_span(rust_step_resources(5))) {}
VelloFlattenStep::VelloFlattenStep() : VelloStep(as_res_span(rust_step_resources(6))) {}
VelloDrawReduceStep::VelloDrawReduceStep() : VelloStep(as_res_span(rust_step_resources(7))) {}
VelloDrawLeafStep::VelloDrawLeafStep() : VelloStep(as_res_span(rust_step_resources(8))) {}
VelloClipReduceStep::VelloClipReduceStep() : VelloStep(as_res_span(rust_step_resources(9))) {}
VelloClipLeafStep::VelloClipLeafStep() : VelloStep(as_res_span(rust_step_resources(10))) {}
VelloBinningStep::VelloBinningStep() : VelloStep(as_res_span(rust_step_resources(11))) {}
VelloTileAllocStep::VelloTileAllocStep() : VelloStep(as_res_span(rust_step_resources(12))) {}
VelloPathCountSetupStep::VelloPathCountSetupStep()
        : VelloStep(as_res_span(rust_step_resources(13))) {}
VelloPathCountStep::VelloPathCountStep() : VelloStep(as_res_span(rust_step_resources(14))) {}
VelloBackdropDynStep::VelloBackdropDynStep() : VelloStep(as_res_span(rust_step_resources(15))) {}
VelloCoarseStep::VelloCoarseStep() : VelloStep(as_res_span(rust_step_resources(16))) {}
VelloPathTilingSetupStep::VelloPathTilingSetupStep()
        : VelloStep(as_res_span(rust_step_resources(17))) {}
VelloPathTilingStep::VelloPathTilingStep() : VelloStep(as_res_span(rust_step_resources(18))) {}

VelloFineAreaStep::VelloFineAreaStep() : VelloFineStepBase(as_res_span(rust_step_resources(19))) {}
VelloFineMsaa16Step::VelloFineMsaa16Step()
        : VelloFineMsaaStepBase(as_res_span(rust_step_resources(20))) {}
VelloFineMsaa8Step::VelloFineMsaa8Step()
        : VelloFineMsaaStepBase(as_res_span(rust_step_resources(21))) {}
VelloFineAreaAlpha8Step::VelloFineAreaAlpha8Step()
        : VelloFineStepBase(as_res_span(rust_step_resources(19))) {}
VelloFineMsaa16Alpha8Step::VelloFineMsaa16Alpha8Step()
        : VelloFineMsaaStepBase(as_res_span(rust_step_resources(20))) {}
VelloFineMsaa8Alpha8Step::VelloFineMsaa8Alpha8Step()
        : VelloFineMsaaStepBase(as_res_span(rust_step_resources(21))) {}

// ============================================================================
// VelloRenderer & VelloScene
// ============================================================================

namespace {

BindBufferInfo new_scratch_slice(BufferSubAllocator& scratch) {
    size_t size = scratch.remainingBytes();
    return scratch.getSubrange(size, /*stride=*/1);
}

BindBufferInfo new_indirect_slice(DrawBufferManager* mgr, size_t size) {
    return mgr->getIndirectStorage(size, ClearBuffer::kYes);
}

::rust::Slice<uint8_t> to_slice(SkSpan<uint8_t> slice) {
    return {slice.data(), slice.size_bytes()};
}

vello_cpp::Affine to_vello_affine(const SkMatrix& m) {
    float m9[9];
    m.get9(m9);
    float out6[6];
    skia_rs_opt_vello_matrix_to_affine(m9, out6);
    return {{out6[0], out6[1], out6[2], out6[3], out6[4], out6[5]}};
}

vello_cpp::Point to_vello_point(const SkPoint& p) { return {p.x(), p.y()}; }

vello_cpp::Color to_vello_color(const SkColor4f& color) {
    uint8_t rgba[4];
    skia_rs_opt_vello_color4f_to_rgba8(color.fR, color.fG, color.fB, color.fA, rgba);
    return {rgba[0], rgba[1], rgba[2], rgba[3]};
}

vello_cpp::Fill to_fill_type(SkPathFillType fillType) {
    return skia_rs_opt_vello_map_fill_type(static_cast<int32_t>(fillType)) == 1
                   ? vello_cpp::Fill::EvenOdd
                   : vello_cpp::Fill::NonZero;
}

vello_cpp::CapStyle to_cap_style(SkPaint::Cap cap) {
    switch (cap) {
        case SkPaint::Cap::kButt_Cap:   return vello_cpp::CapStyle::Butt;
        case SkPaint::Cap::kRound_Cap:  return vello_cpp::CapStyle::Round;
        case SkPaint::Cap::kSquare_Cap: return vello_cpp::CapStyle::Square;
    }
    SkUNREACHABLE;
}

vello_cpp::JoinStyle to_join_style(SkPaint::Join join) {
    switch (join) {
        case SkPaint::Join::kMiter_Join: return vello_cpp::JoinStyle::Miter;
        case SkPaint::Join::kBevel_Join: return vello_cpp::JoinStyle::Bevel;
        case SkPaint::Join::kRound_Join: return vello_cpp::JoinStyle::Round;
    }
    SkUNREACHABLE;
}

vello_cpp::Stroke to_stroke(const SkStrokeRec& style) {
    return vello_cpp::Stroke{
            style.getWidth(),
            style.getMiter(),
            to_cap_style(style.getCap()),
            to_join_style(style.getJoin()),
    };
}

OptBackendsVelloWg to_ffi_wg(const vello_cpp::WorkgroupSize& s) { return {s.x, s.y, s.z}; }

class PathIter : public vello_cpp::PathIterator {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    PathIter(const SkPath& path, const Transform& t)
            : fIterate(path), fIter(fIterate.begin()), fTransform(t) {}

    bool next_element(vello_cpp::PathElement* outElem) override {
        if (fConicQuadIdx < fConicConverter.countQuads()) {
            SkASSERT(fConicQuads != nullptr);
            outElem->verb = vello_cpp::PathVerb::QuadTo;
            int pointIdx = fConicQuadIdx * 2;
            outElem->points[0] = to_vello_point(fConicQuads[pointIdx]);
            outElem->points[1] = to_vello_point(fConicQuads[pointIdx + 1]);
            outElem->points[2] = to_vello_point(fConicQuads[pointIdx + 2]);
            fConicQuadIdx++;
            return true;
        }

        if (fIter == fIterate.end()) {
            return false;
        }

        SkASSERT(outElem);
        auto [verb, points, weights] = *fIter;
        fIter++;

        switch (verb) {
            case SkPathVerb::kMove:
                outElem->verb = vello_cpp::PathVerb::MoveTo;
                outElem->points[0] = to_vello_point(points[0]);
                break;
            case SkPathVerb::kLine:
                outElem->verb = vello_cpp::PathVerb::LineTo;
                outElem->points[0] = to_vello_point(points[0]);
                outElem->points[1] = to_vello_point(points[1]);
                break;
            case SkPathVerb::kConic:
                SkASSERT(fConicQuadIdx >= fConicConverter.countQuads());
                fConicQuads = fConicConverter.computeQuads(
                        points, *weights, skia_rs_opt_vello_conic_tolerance(fTransform.maxScaleFactor()));
                outElem->verb = vello_cpp::PathVerb::QuadTo;
                outElem->points[0] = to_vello_point(fConicQuads[0]);
                outElem->points[1] = to_vello_point(fConicQuads[1]);
                outElem->points[2] = to_vello_point(fConicQuads[2]);
                fConicQuadIdx = 1;
                break;
            case SkPathVerb::kQuad:
                outElem->verb = vello_cpp::PathVerb::QuadTo;
                outElem->points[0] = to_vello_point(points[0]);
                outElem->points[1] = to_vello_point(points[1]);
                outElem->points[2] = to_vello_point(points[2]);
                break;
            case SkPathVerb::kCubic:
                outElem->verb = vello_cpp::PathVerb::CurveTo;
                outElem->points[0] = to_vello_point(points[0]);
                outElem->points[1] = to_vello_point(points[1]);
                outElem->points[2] = to_vello_point(points[2]);
                outElem->points[3] = to_vello_point(points[3]);
                break;
            case SkPathVerb::kClose:
                outElem->verb = vello_cpp::PathVerb::Close;
                break;
        }
        return true;
    }

private:
    SkPathPriv::Iterate fIterate;
    SkPathPriv::RangeIter fIter;
    const Transform& fTransform;
    SkAutoConicToQuads fConicConverter;
    const SkPoint* fConicQuads = nullptr;
    int fConicQuadIdx = 0;
};

}  // namespace

VelloScene::VelloScene() : fEncoding(vello_cpp::new_encoding()) {}

void VelloScene::reset() { fEncoding->reset(); }

void VelloScene::solidFill(const SkPath& shape,
                           const SkColor4f& fillColor,
                           const SkPathFillType fillType,
                           const Transform& t) {
    PathIter iter(shape, t);
    fEncoding->fill(to_fill_type(fillType),
                    to_vello_affine(t),
                    {vello_cpp::BrushKind::Solid, {to_vello_color(fillColor)}},
                    iter);
}

void VelloScene::solidStroke(const SkPath& shape,
                             const SkColor4f& fillColor,
                             const SkStrokeRec& style,
                             const Transform& t) {
    PathIter iter(shape, t);
    vello_cpp::Brush brush{vello_cpp::BrushKind::Solid, {to_vello_color(fillColor)}};
    fEncoding->stroke(to_stroke(style), to_vello_affine(t), brush, iter);
}

void VelloScene::pushClipLayer(const SkPath& shape, const Transform& t) {
    PathIter iter(shape, t);
    fEncoding->begin_clip(to_vello_affine(t), iter);
    SkDEBUGCODE(fLayers++;)
}

void VelloScene::popClipLayer() {
    SkASSERT(fLayers > 0);
    fEncoding->end_clip();
    SkDEBUGCODE(fLayers--;)
}

void VelloScene::append(const VelloScene& other) { fEncoding->append(*other.fEncoding); }

VelloRenderer::VelloRenderer(const Caps* caps) {
    if (ComputeShaderCoverageMaskTargetFormat(caps) == kAlpha_8_SkColorType) {
        fFineArea = std::make_unique<VelloFineAreaAlpha8Step>();
        fFineMsaa16 = std::make_unique<VelloFineMsaa16Alpha8Step>();
        fFineMsaa8 = std::make_unique<VelloFineMsaa8Alpha8Step>();
    } else {
        fFineArea = std::make_unique<VelloFineAreaStep>();
        fFineMsaa16 = std::make_unique<VelloFineMsaa16Step>();
        fFineMsaa8 = std::make_unique<VelloFineMsaa8Step>();
    }
}

VelloRenderer::~VelloRenderer() = default;

std::unique_ptr<DispatchGroup> VelloRenderer::renderScene(const RenderParams& params,
                                                          const VelloScene& scene,
                                                          sk_sp<TextureProxy> target,
                                                          Recorder* recorder) const {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(target);

    const SkISize dims = target->dimensions();
    uint32_t clampedW = 0, clampedH = 0;
    if (!skia_rs_opt_vello_clamp_dimensions(
                scene.fEncoding->is_empty(), params.fWidth, params.fHeight,
                dims.fWidth, dims.fHeight, &clampedW, &clampedH)) {
        if (dims.isEmpty() || dims.fWidth < 0 || dims.fHeight < 0) {
            SKIA_LOG_W("VelloRenderer: cannot render to an empty target");
        }
        return nullptr;
    }

    SkASSERT(scene.fLayers == 0);
    auto config = scene.fEncoding->prepare_render(
            clampedW, clampedH, to_vello_color(params.fBaseColor));
    auto dispatchInfo = config->workgroup_counts();
    auto bufferSizes = config->buffer_sizes();

    DispatchGroup::Builder builder(recorder);
    DrawBufferManager* bufMgr = recorder->priv().drawBufferManager();

    {
        size_t uboSize = config->config_uniform_buffer_size();
        auto [uboWriter, configBuf, _] = bufMgr->getMappedUniformBuffer(uboSize, /*stride=*/1);
        if (!uboWriter ||
            !config->write_config_uniform_buffer(to_slice(uboWriter.slice(uboSize)))) {
            return nullptr;
        }
        builder.assignSharedBuffer(configBuf, kVelloSlot_ConfigUniform);
    }

    {
        size_t sceneSize = config->scene_buffer_size();
        auto [sceneWriter, sceneBuf, _] = bufMgr->getMappedStorageBuffer(sceneSize, /*stride=*/1);
        if (!sceneWriter || !config->write_scene_buffer(to_slice(sceneWriter.slice(sceneSize)))) {
            return nullptr;
        }
        builder.assignSharedBuffer(sceneBuf, kVelloSlot_Scene);
    }

    OptBackendsVelloDispatchInfo ffiDispatch{
            dispatchInfo.use_large_path_scan,
            to_ffi_wg(dispatchInfo.path_reduce),
            to_ffi_wg(dispatchInfo.path_reduce2),
            to_ffi_wg(dispatchInfo.path_scan1),
            to_ffi_wg(dispatchInfo.path_scan),
            to_ffi_wg(dispatchInfo.bbox_clear),
            to_ffi_wg(dispatchInfo.flatten),
            to_ffi_wg(dispatchInfo.draw_reduce),
            to_ffi_wg(dispatchInfo.draw_leaf),
            to_ffi_wg(dispatchInfo.clip_reduce),
            to_ffi_wg(dispatchInfo.clip_leaf),
            to_ffi_wg(dispatchInfo.binning),
            to_ffi_wg(dispatchInfo.tile_alloc),
            to_ffi_wg(dispatchInfo.path_count_setup),
            to_ffi_wg(dispatchInfo.backdrop),
            to_ffi_wg(dispatchInfo.coarse),
            to_ffi_wg(dispatchInfo.path_tiling_setup),
            to_ffi_wg(dispatchInfo.fine),
    };
    OptBackendsVelloBufferSizes ffiSizes{
            bufferSizes.bump_alloc,
            bufferSizes.path_monoids,
            bufferSizes.path_reduced,
            bufferSizes.path_reduced2,
            bufferSizes.path_reduced_scan,
            bufferSizes.path_bboxes,
            bufferSizes.lines,
            bufferSizes.draw_reduced,
            bufferSizes.draw_monoids,
            bufferSizes.bin_data,
            bufferSizes.clip_inps,
            bufferSizes.clip_bboxes,
            bufferSizes.clip_bics,
            bufferSizes.clip_els,
            bufferSizes.draw_bboxes,
            bufferSizes.bin_headers,
            bufferSizes.paths,
            bufferSizes.tiles,
            bufferSizes.indirect_count,
            bufferSizes.seg_counts,
            bufferSizes.segments,
            bufferSizes.ptcl,
    };

    OptBackendsVelloPlan* plan = skia_rs_opt_vello_build_plan(
            &ffiDispatch, &ffiSizes, static_cast<int32_t>(params.fAaConfig));
    if (!plan) {
        return nullptr;
    }

    auto resolveStep = [&](int32_t kind) -> const ComputeStep* {
        switch (kind) {
            case 0:  return &fPathtagReduce;
            case 1:  return &fPathtagScanSmall;
            case 2:  return &fPathtagReduce2;
            case 3:  return &fPathtagScan1;
            case 4:  return &fPathtagScanLarge;
            case 5:  return &fBboxClear;
            case 6:  return &fFlatten;
            case 7:  return &fDrawReduce;
            case 8:  return &fDrawLeaf;
            case 9:  return &fClipReduce;
            case 10: return &fClipLeaf;
            case 11: return &fBinning;
            case 12: return &fTileAlloc;
            case 13: return &fPathCountSetup;
            case 14: return &fPathCount;
            case 15: return &fBackdrop;
            case 16: return &fCoarse;
            case 17: return &fPathTilingSetup;
            case 18: return &fPathTiling;
            case 19: return fFineArea.get();
            case 20: return fFineMsaa16.get();
            case 21: return fFineMsaa8.get();
            default: return nullptr;
        }
    };

    std::array<BufferSubAllocator, 21> scratchBuffers;
    BindBufferInfo indirectCountBuffer;
    const size_t n = skia_rs_opt_vello_plan_len(plan);
    for (size_t i = 0; i < n; ++i) {
        OptBackendsVelloPlanOp op{};
        if (!skia_rs_opt_vello_plan_get(plan, i, &op)) {
            break;
        }
        switch (op.op_kind) {
            case 0: {  // AllocScratch
                scratchBuffers[op.handle_id] = bufMgr->getScratchStorage(op.size);
                builder.assignSharedBuffer(new_scratch_slice(scratchBuffers[op.handle_id]),
                                           op.slot,
                                           op.clear ? ClearBuffer::kYes : ClearBuffer::kNo);
                break;
            }
            case 1: {  // AllocIndirect
                indirectCountBuffer = new_indirect_slice(bufMgr, op.size);
                builder.assignSharedBuffer(indirectCountBuffer, op.slot);
                break;
            }
            case 2: {  // ReleaseScratch
                scratchBuffers[op.handle_id].reset();
                break;
            }
            case 3: {  // DispatchDirect
                const ComputeStep* step = resolveStep(op.step_kind);
                SkASSERT(step != nullptr);
                builder.appendStep(step, WorkgroupSize(op.wg_x, op.wg_y, op.wg_z));
                break;
            }
            case 4: {  // DispatchIndirect
                const ComputeStep* step = resolveStep(op.step_kind);
                SkASSERT(step != nullptr);
                builder.appendStepIndirect(step, indirectCountBuffer);
                break;
            }
            case 5: {  // AssignOutputTexture
                builder.assignSharedTexture(std::move(target), op.slot);
                break;
            }
            default:
                break;
        }
    }

    skia_rs_opt_vello_plan_destroy(plan);
    return builder.finalize();
}

}  // namespace skgpu::graphite
