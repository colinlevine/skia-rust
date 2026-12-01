/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.7 C++/Rust FFI bridge (Part 3 of 3):
// Replaces 5 C++ files under `src/gpu/ganesh/`:
//   GrGeometryProcessor.cpp
//   GrDefaultGeoProcFactory.cpp
//   GrXferProcessor.cpp
//   GrFragmentProcessor.cpp
//   GrFragmentProcessors.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkSurfaceGanesh.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/private/SkSafe32.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModeBlender.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkRandom.h"
#include "src/core/SkRuntimeBlender.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTLazy.h"
#include "src/effects/SkShaderMaskFilterImpl.h"
#include "src/effects/colorfilters/SkBlendModeColorFilter.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/effects/colorfilters/SkColorSpaceXformColorFilter.h"
#include "src/effects/colorfilters/SkComposeColorFilter.h"
#include "src/effects/colorfilters/SkGaussianColorFilter.h"
#include "src/effects/colorfilters/SkMatrixColorFilter.h"
#include "src/effects/colorfilters/SkRuntimeColorFilter.h"
#include "src/effects/colorfilters/SkTableColorFilter.h"
#include "src/effects/colorfilters/SkWorkingFormatColorFilter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColor.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDefaultGeoProcFactory.h"
#include "src/gpu/ganesh/GrFPArgs.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrColorTableEffect.h"
#include "src/gpu/ganesh/effects/GrCustomXfermode.h"
#include "src/gpu/ganesh/effects/GrMatrixEffect.h"
#include "src/gpu/ganesh/effects/GrPerlinNoise2Effect.h"
#include "src/gpu/ganesh/effects/GrPorterDuffXferProcessor.h"
#include "src/gpu/ganesh/effects/GrSkSLFP.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/gradients/GrGradientShader.h"
#include "src/gpu/ganesh/image/GrImageUtils.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/shaders/SkBlendShader.h"
#include "src/shaders/SkColorFilterShader.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkCoordClampShader.h"
#include "src/shaders/SkEmptyShader.h"
#include "src/shaders/SkImageShader.h"
#include "src/shaders/SkLocalMatrixShader.h"
#include "src/shaders/SkPerlinNoiseShaderImpl.h"
#include "src/shaders/SkPictureShader.h"
#include "src/shaders/SkRuntimeShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/SkTransformShader.h"
#include "src/shaders/SkTriColorShader.h"
#include "src/shaders/SkWorkingColorSpaceShader.h"
#include "src/shaders/gradients/SkConicalGradient.h"
#include "src/shaders/gradients/SkGradientBaseShader.h"
#include "src/shaders/gradients/SkLinearGradient.h"
#include "src/shaders/gradients/SkRadialGradient.h"
#include "src/shaders/gradients/SkSweepGradient.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <queue>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

class GrRenderTargetProxy;
class SkBitmap;
enum class SkTileMode;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);

struct FfiAttributeLayoutInput {
    bool initialized;
    uint32_t cpu_type;
    uint8_t gpu_type;
    bool has_explicit_offset;
    uint32_t explicit_offset;
    size_t size;
};

struct FfiAttrKeyEntry {
    uint8_t cpu_type;
    uint8_t gpu_type;
    uint16_t offset;
};

struct FfiFpTreeNode {
    int32_t parent_index;
    int32_t sample_kind;
    bool has_perspective;
    bool uses_sample_coords_directly;
};

struct FfiFpCoordsDecision {
    int32_t source_kind;
    int32_t lifted_varying_index;
    bool has_coords_param;
};

struct FfiLiftedVaryingPlan {
    int32_t matrix_fp_index;
    int32_t traversal_index;
    uint8_t varying_type;
    int32_t input_base_coord;
};

using CollectTransformsCb = void (*)(bool needs_base_local_coord,
                                     const FfiFpCoordsDecision* decisions,
                                     size_t decision_count,
                                     const FfiLiftedVaryingPlan* lifted,
                                     size_t lifted_count,
                                     void* ctx);

extern "C" {
uint32_t skia_rs_ganesh_glsl_coord_transforms_key(int32_t sample_kind, bool has_perspective);
void skia_rs_ganesh_glsl_attr_implicit_layout(const FfiAttributeLayoutInput* attrs,
                                              size_t count,
                                              int32_t* out_count,
                                              size_t* out_stride);
void skia_rs_ganesh_glsl_attr_key_entries(const FfiAttributeLayoutInput* attrs,
                                          size_t count,
                                          FfiAttrKeyEntry* out_entries);
void skia_rs_ganesh_glsl_setup_uniform_color(const char* output_name,
                                             const char* var_name,
                                             bool must_obfuscate,
                                             BytesOutCb cb,
                                             void* ctx);
int32_t skia_rs_ganesh_glsl_plan_set_transform(bool uniform_valid,
                                               bool has_prev,
                                               const float* prev_m9,
                                               const float* matrix_m9,
                                               bool is_scale_translate,
                                               bool reduced_shader_mode,
                                               float* out_v4);
bool skia_rs_ganesh_glsl_plan_vertex_position_uniform(bool is_identity,
                                                      bool is_scale_translate,
                                                      bool reduced_shader_mode,
                                                      uint8_t* out_uniform_type);
void skia_rs_ganesh_glsl_emit_vertex_position(uint8_t in_pos_type,
                                              const char* in_pos_name,
                                              const char* out_name,
                                              const char* mangled_matrix_name,
                                              bool is_identity,
                                              bool is_scale_translate,
                                              bool has_perspective,
                                              bool reduced_shader_mode,
                                              bool nonsquare_matrix_support,
                                              uint8_t* out_pos_type,
                                              BytesOutCb cb,
                                              void* ctx);
void skia_rs_ganesh_glsl_solve_collect_transforms(const FfiFpTreeNode* nodes,
                                                  size_t node_count,
                                                  const size_t* roots,
                                                  size_t root_count,
                                                  const size_t* child_offsets,
                                                  const size_t* child_indices,
                                                  size_t child_total,
                                                  int32_t local_coords_shader,
                                                  uint8_t local_coords_type,
                                                  uint8_t position_type,
                                                  CollectTransformsCb cb,
                                                  void* ctx);
void skia_rs_ganesh_glsl_emit_single_transform_code(const char* varying_vs_out,
                                                    uint8_t varying_type,
                                                    const char* transform_expr,
                                                    const char* input_coords_name,
                                                    uint8_t input_coords_type,
                                                    bool nonsquare_matrix_support,
                                                    BytesOutCb cb,
                                                    void* ctx);

void skia_rs_ganesh_glsl_default_gp_flags(int32_t color_type,
                                          int32_t coverage_type,
                                          int32_t local_coords_type,
                                          uint32_t* out_flags,
                                          bool* out_local_coords_will_be_read);
uint32_t skia_rs_ganesh_glsl_default_gp_key_base(uint32_t flags,
                                                 uint8_t coverage,
                                                 bool local_coords_will_be_read,
                                                 bool has_explicit_local_coords,
                                                 bool* out_uses_local_matrix);
bool skia_rs_ganesh_glsl_default_gp_device_space_matrix(int32_t local_coords_type,
                                                        const float* view_matrix_9,
                                                        bool has_local_matrix,
                                                        const float* local_matrix_9,
                                                        float* out_inverse_9);

uint32_t skia_rs_ganesh_glsl_xp_postprocess_props(uint32_t props,
                                                  int32_t coverage,
                                                  bool dst_read_in_shader_support);
void skia_rs_ganesh_glsl_xp_adjust_lcd_coverage(const char* src_coverage,
                                                bool is_lcd,
                                                BytesOutCb cb,
                                                void* ctx);
void skia_rs_ganesh_glsl_xp_dst_read_discard(bool has_dst_tex_sampler,
                                             const char* input_coverage,
                                             bool does_write_stencil,
                                             BytesOutCb cb,
                                             void* ctx);
void skia_rs_ganesh_glsl_xp_write_swizzle(uint16_t swizzle_key,
                                          const char* out_color,
                                          const char* out_color_secondary,
                                          BytesOutCb cb,
                                          void* ctx);
void skia_rs_ganesh_glsl_xp_default_coverage_modulation(const char* src_coverage,
                                                        const char* dst_color,
                                                        const char* out_color,
                                                        bool is_lcd,
                                                        BytesOutCb cb,
                                                        void* ctx);

uint32_t skia_rs_ganesh_glsl_fp_propagate_child_flags(uint32_t parent_flags,
                                                      bool child_will_read_dst,
                                                      bool child_uses_coords,
                                                      int32_t sample_kind);
void skia_rs_ganesh_glsl_fp_invoke_child(const char* child_func_name,
                                         bool child_is_blend,
                                         bool child_has_coords,
                                         const char* input_color,
                                         const char* dest_color,
                                         bool parent_is_blend,
                                         const char* parent_dest_color,
                                         const uint8_t* sksl_coords,
                                         size_t sksl_coords_len,
                                         const char* args_sample_coord,
                                         BytesOutCb cb,
                                         void* ctx);
void skia_rs_ganesh_glsl_fp_invoke_child_with_matrix(const char* child_func_name,
                                                     bool child_is_blend,
                                                     bool child_has_coords,
                                                     bool child_has_perspective,
                                                     bool nonsquare_matrix_support,
                                                     const char* matrix_name,
                                                     const char* input_color,
                                                     const char* dest_color,
                                                     bool parent_is_blend,
                                                     const char* parent_dest_color,
                                                     const char* args_sample_coord,
                                                     BytesOutCb cb,
                                                     void* ctx);
int32_t skia_rs_ganesh_glsl_fp_compose_decision(int32_t leading_to_eliminate);
void skia_rs_ganesh_glsl_fp_split_color_matrix(const float* matrix20,
                                               float* out_m44,
                                               float* out_v4);
void skia_rs_ganesh_glsl_fp_rect_uniform(int32_t edge_type,
                                         const float* rect4,
                                         float* out_rect4);
bool skia_rs_ganesh_glsl_fp_circle_uniform(int32_t edge_type,
                                           float cx,
                                           float cy,
                                           float radius,
                                           float* out_circle4);
bool skia_rs_ganesh_glsl_fp_ellipse_uniforms(float cx,
                                             float cy,
                                             float rx,
                                             float ry,
                                             bool float_is_32bits,
                                             float* out_ellipse4,
                                             float* out_scale2);

float skia_rs_ganesh_glsl_conical_strip_r0_sq(float start_radius, float center_x1);
void skia_rs_ganesh_glsl_conical_radial_params(float start_radius,
                                               float diff_radius,
                                               float cx,
                                               float cy,
                                               float* out_r0,
                                               float* out_length_scale,
                                               float* out_m9);
void skia_rs_ganesh_glsl_conical_focal_derived(float focal_x,
                                               float r1,
                                               bool* out_is_radius_increasing,
                                               float* out_inv_r1);
bool skia_rs_ganesh_glsl_image_needs_subset(int32_t img_w, int32_t img_h, const float* subset4);
}  // extern "C"

void append_to_skstring(const uint8_t* ptr, size_t len, void* ctx) {
    static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
}

void append_to_shader_builder(const uint8_t* ptr, size_t len, void* ctx) {
    static_cast<GrGLSLShaderBuilder*>(ctx)->codeAppend(reinterpret_cast<const char*>(ptr), len);
}

}  // namespace

// ============================================================================
// 1. GrGeometryProcessor.cpp
// ============================================================================

GrGeometryProcessor::GrGeometryProcessor(ClassID classID) : GrProcessor(classID) {}

const GrGeometryProcessor::TextureSampler& GrGeometryProcessor::textureSampler(int i) const {
    SkASSERT(i >= 0 && i < this->numTextureSamplers());
    return this->onTextureSampler(i);
}

uint32_t GrGeometryProcessor::ComputeCoordTransformsKey(const GrFragmentProcessor& fp) {
    return skia_rs_ganesh_glsl_coord_transforms_key(
            static_cast<int32_t>(fp.sampleUsage().kind()), fp.sampleUsage().hasPerspective());
}

void GrGeometryProcessor::getAttributeKey(skgpu::KeyBuilder* b) const {
    b->appendComment("vertex attributes");
    fVertexAttributes.addToKey(b);
    b->appendComment("instance attributes");
    fInstanceAttributes.addToKey(b);
}

GrGeometryProcessor::TextureSampler::TextureSampler(GrSamplerState samplerState,
                                                    const GrBackendFormat& backendFormat,
                                                    const skgpu::Swizzle& swizzle) {
    this->reset(samplerState, backendFormat, swizzle);
}

void GrGeometryProcessor::TextureSampler::reset(GrSamplerState samplerState,
                                                const GrBackendFormat& backendFormat,
                                                const skgpu::Swizzle& swizzle) {
    if (GrTextureTypeHasRestrictedSampling(backendFormat.textureType())) {
        fSamplerState = GrSamplerState(GrSamplerState::WrapMode::kClamp,
                                       samplerState.filter(),
                                       GrSamplerState::MipmapMode::kNone);
    } else {
        fSamplerState = samplerState;
    }
    fBackendFormat = backendFormat;
    fSwizzle = swizzle;
    fIsInitialized = true;
}

using GPProgramImpl = GrGeometryProcessor::ProgramImpl;

std::tuple<GPProgramImpl::FPCoordsMap, GrShaderVar>
GPProgramImpl::emitCode(EmitArgs& args, const GrPipeline& pipeline) {
    GrGPArgs gpArgs;
    this->onEmitCode(args, &gpArgs);

    FPCoordsMap transformMap = this->collectTransforms(args.fVertBuilder,
                                                       args.fVaryingHandler,
                                                       args.fUniformHandler,
                                                       gpArgs.fLocalCoordShader,
                                                       gpArgs.fLocalCoordVar,
                                                       gpArgs.fPositionVar,
                                                       pipeline);

    GrGLSLVertexBuilder* vBuilder = args.fVertBuilder;
    SkASSERT(SkSLType::kFloat2 == gpArgs.fPositionVar.getType() ||
             SkSLType::kFloat3 == gpArgs.fPositionVar.getType());
    vBuilder->emitNormalizedSkPosition(gpArgs.fPositionVar.c_str(), gpArgs.fPositionVar.getType());
    if (SkSLType::kFloat2 == gpArgs.fPositionVar.getType()) {
        args.fVaryingHandler->setNoPerspective();
    }

    return {transformMap, gpArgs.fLocalCoordVar};
}

GPProgramImpl::FPCoordsMap GPProgramImpl::collectTransforms(GrGLSLVertexBuilder* vb,
                                                            GrGLSLVaryingHandler* varyingHandler,
                                                            GrGLSLUniformHandler* uniformHandler,
                                                            GrShaderType localCoordsShader,
                                                            const GrShaderVar& localCoordsVar,
                                                            const GrShaderVar& positionVar,
                                                            const GrPipeline& pipeline) {
    SkASSERT(localCoordsVar.getType() == SkSLType::kFloat2 ||
             localCoordsVar.getType() == SkSLType::kFloat3 ||
             localCoordsVar.getType() == SkSLType::kVoid);
    SkASSERT(positionVar.getType() == SkSLType::kFloat2 ||
             positionVar.getType() == SkSLType::kFloat3 ||
             positionVar.getType() == SkSLType::kVoid);

    // Flatten the pipeline FP trees into pre-order arrays for the Rust transform-lifting solver.
    std::vector<const GrFragmentProcessor*> fpPtrs;
    std::vector<FfiFpTreeNode> nodes;
    std::vector<std::vector<size_t>> childrenVec;
    std::vector<size_t> roots;

    auto flatten = [&](auto& self, const GrFragmentProcessor& fp, int32_t parentIdx) -> size_t {
        size_t myIdx = fpPtrs.size();
        fpPtrs.push_back(&fp);
        nodes.push_back({parentIdx,
                         static_cast<int32_t>(fp.sampleUsage().kind()),
                         fp.sampleUsage().hasPerspective(),
                         fp.usesSampleCoordsDirectly()});
        childrenVec.emplace_back();
        for (int c = 0; c < fp.numChildProcessors(); ++c) {
            if (const auto* child = fp.childProcessor(c)) {
                size_t childIdx = self(self, *child, static_cast<int32_t>(myIdx));
                childrenVec[myIdx].push_back(childIdx);
            }
        }
        return myIdx;
    };

    for (int i = 0; i < pipeline.numFragmentProcessors(); ++i) {
        roots.push_back(flatten(flatten, pipeline.getFragmentProcessor(i), -1));
    }

    std::vector<size_t> childOffsets(nodes.size() + 1, 0);
    std::vector<size_t> childIndices;
    for (size_t i = 0; i < nodes.size(); ++i) {
        childOffsets[i] = childIndices.size();
        for (size_t c : childrenVec[i]) {
            childIndices.push_back(c);
        }
    }
    childOffsets[nodes.size()] = childIndices.size();

    FPCoordsMap result;

    struct SolveCtx {
        GrGLSLVertexBuilder* vb;
        GrGLSLVaryingHandler* varyingHandler;
        GrShaderType localCoordsShader;
        const GrShaderVar* localCoordsVar;
        const GrShaderVar* positionVar;
        const std::vector<const GrFragmentProcessor*>* fpPtrs;
        std::unordered_map<const GrFragmentProcessor*, TransformInfo>* transformVaryingsMap;
        FPCoordsMap* result;
    } ctx{vb,
          varyingHandler,
          localCoordsShader,
          &localCoordsVar,
          &positionVar,
          &fpPtrs,
          &fTransformVaryingsMap,
          &result};

    auto cb = [](bool needsBaseLocalCoord,
                 const FfiFpCoordsDecision* decisions,
                 size_t decisionCount,
                 const FfiLiftedVaryingPlan* lifted,
                 size_t liftedCount,
                 void* userCtx) {
        auto* c = static_cast<SolveCtx*>(userCtx);

        GrGLSLVarying baseLocalCoordVarying;
        GrShaderVar baseLocalFSVar;
        if (c->localCoordsShader == kFragment_GrShaderType) {
            baseLocalFSVar = *c->localCoordsVar;
        } else if (needsBaseLocalCoord) {
            baseLocalCoordVarying = GrGLSLVarying(c->localCoordsVar->getType());
            c->varyingHandler->addVarying("LocalCoord", &baseLocalCoordVarying);
            c->vb->codeAppendf("%s = %s;\n",
                               baseLocalCoordVarying.vsOut(),
                               c->localCoordsVar->getName().c_str());
            baseLocalFSVar = baseLocalCoordVarying.fsInVar();
        }

        // Materialize lifted transform varyings in the exact order chosen by Rust.
        std::vector<GrShaderVar> liftedFSVars(liftedCount);
        for (size_t i = 0; i < liftedCount; ++i) {
            const auto& plan = lifted[i];
            const GrFragmentProcessor* mfp = (*c->fpPtrs)[plan.matrix_fp_index];
            auto& entry = (*c->transformVaryingsMap)[mfp];
            entry.varying = GrGLSLVarying(static_cast<SkSLType>(plan.varying_type));
            SkString strVaryingName = SkStringPrintf("TransformedCoords_%d", plan.traversal_index);
            c->varyingHandler->addVarying(strVaryingName.c_str(), &entry.varying);
            entry.inputCoords =
                    (plan.input_base_coord == 1) ? *c->localCoordsVar : *c->positionVar;
            entry.traversalOrder = plan.traversal_index;
            liftedFSVars[i] = entry.varying.fsInVar();
        }

        for (size_t i = 0; i < decisionCount; ++i) {
            const GrFragmentProcessor* fp = (*c->fpPtrs)[i];
            const auto& d = decisions[i];
            auto& [varyingFSVar, hasCoordsParam] = (*c->result)[fp];
            hasCoordsParam = d.has_coords_param;
            if (d.source_kind == 1) {
                varyingFSVar = baseLocalFSVar;
            } else if (d.source_kind == 2) {
                varyingFSVar = liftedFSVars[d.lifted_varying_index];
            }
        }
    };

    skia_rs_ganesh_glsl_solve_collect_transforms(nodes.empty() ? nullptr : nodes.data(),
                                                 nodes.size(),
                                                 roots.empty() ? nullptr : roots.data(),
                                                 roots.size(),
                                                 childOffsets.data(),
                                                 childIndices.empty() ? nullptr : childIndices.data(),
                                                 childIndices.size(),
                                                 static_cast<int32_t>(localCoordsShader),
                                                 static_cast<uint8_t>(localCoordsVar.getType()),
                                                 static_cast<uint8_t>(positionVar.getType()),
                                                 cb,
                                                 &ctx);

    return result;
}

void GPProgramImpl::emitTransformCode(GrGLSLVertexBuilder* vb,
                                      GrGLSLUniformHandler* uniformHandler) {
    using FPAndInfo = std::tuple<const GrFragmentProcessor*, TransformInfo>;
    auto compare = [](const FPAndInfo& a, const FPAndInfo& b) {
        return std::get<1>(a).traversalOrder > std::get<1>(b).traversalOrder;
    };
    std::priority_queue<FPAndInfo, std::vector<FPAndInfo>, decltype(compare)> pq(compare);
    std::for_each(fTransformVaryingsMap.begin(), fTransformVaryingsMap.end(), [&pq](auto entry) {
        pq.push(entry);
    });
    const bool nonsquare = vb->getProgramBuilder()->shaderCaps()->fNonsquareMatrixSupport;
    for (; !pq.empty(); pq.pop()) {
        const auto& [fp, info] = pq.top();
        SkASSERT(fp->sampleUsage().isUniformMatrix());
        GrShaderVar uniform = uniformHandler->liftUniformToVertexShader(
                *fp->parent(), SkString(SkSL::SampleUsage::MatrixUniformName()));
        SkString transformExpression = uniform.getName();
        GrShaderVar inputCoords = info.inputCoords;

        for (const auto* base = fp->parent(); base; base = base->parent()) {
            if (auto iter = fTransformVaryingsMap.find(base); iter != fTransformVaryingsMap.end()) {
                inputCoords = iter->second.varying.vsOutVar();
                break;
            } else if (base->sampleUsage().isUniformMatrix()) {
                GrShaderVar parentUniform = uniformHandler->liftUniformToVertexShader(
                        *base->parent(), SkString(SkSL::SampleUsage::MatrixUniformName()));
                transformExpression.appendf(" * %s", parentUniform.getName().c_str());
            } else if (base->sampleUsage().isFragCoord()) {
                break;
            } else {
                SkASSERT(base->sampleUsage().isPassThrough() || !base->sampleUsage().isSampled());
            }
        }

        skia_rs_ganesh_glsl_emit_single_transform_code(
                info.varying.vsOut(),
                static_cast<uint8_t>(info.varying.type()),
                transformExpression.c_str(),
                inputCoords.getName().c_str(),
                static_cast<uint8_t>(inputCoords.getType()),
                nonsquare,
                append_to_shader_builder,
                static_cast<GrGLSLShaderBuilder*>(vb));
    }
    fTransformVaryingsMap.clear();
}

void GPProgramImpl::setupUniformColor(GrGLSLFPFragmentBuilder* fragBuilder,
                                      GrGLSLUniformHandler* uniformHandler,
                                      const char* outputName,
                                      UniformHandle* colorUniform) {
    SkASSERT(colorUniform);
    const char* stagedLocalVarName;
    *colorUniform = uniformHandler->addUniform(
            nullptr, kFragment_GrShaderFlag, SkSLType::kHalf4, "Color", &stagedLocalVarName);
    skia_rs_ganesh_glsl_setup_uniform_color(
            outputName,
            stagedLocalVarName,
            fragBuilder->getProgramBuilder()->shaderCaps()->fMustObfuscateUniformColor,
            append_to_shader_builder,
            static_cast<GrGLSLShaderBuilder*>(fragBuilder));
}

void GPProgramImpl::SetTransform(const GrGLSLProgramDataManager& pdman,
                                 const GrShaderCaps& shaderCaps,
                                 const UniformHandle& uniform,
                                 const SkMatrix& matrix,
                                 std::optional<SkMatrix>* state) {
    float mat9[9];
    matrix.get9(mat9);
    float prev9[9];
    bool hasPrev = state && state->has_value();
    if (hasPrev) {
        (*state)->get9(prev9);
    }
    float v4[4] = {};
    int32_t action = skia_rs_ganesh_glsl_plan_set_transform(uniform.isValid(),
                                                            hasPrev,
                                                            hasPrev ? prev9 : nullptr,
                                                            mat9,
                                                            matrix.isScaleTranslate(),
                                                            shaderCaps.fReducedShaderMode,
                                                            v4);
    if (action == 0) {
        return;
    }
    if (state) {
        *state = matrix;
    }
    if (action == 1) {
        pdman.set4fv(uniform, 1, v4);
    } else {
        pdman.setSkMatrix(uniform, matrix);
    }
}

static void write_vertex_position_impl(GrGLSLVertexBuilder* vertBuilder,
                                       GrGLSLUniformHandler* uniformHandler,
                                       const GrShaderCaps& shaderCaps,
                                       const GrShaderVar& inPos,
                                       const SkMatrix& matrix,
                                       const char* matrixName,
                                       GrShaderVar* outPos,
                                       GPProgramImpl::UniformHandle* matrixUniform) {
    SkASSERT(inPos.getType() == SkSLType::kFloat3 || inPos.getType() == SkSLType::kFloat2);
    SkString outName = vertBuilder->newTmpVarName(inPos.getName().c_str());

    const char* mangledMatrixName = nullptr;
    uint8_t uniTypeRaw = 0;
    if (skia_rs_ganesh_glsl_plan_vertex_position_uniform(
                matrix.isIdentity(),
                matrix.isScaleTranslate(),
                shaderCaps.fReducedShaderMode,
                &uniTypeRaw)) {
        SkASSERT(matrixUniform);
        *matrixUniform = uniformHandler->addUniform(nullptr,
                                                    kVertex_GrShaderFlag,
                                                    static_cast<SkSLType>(uniTypeRaw),
                                                    matrixName,
                                                    &mangledMatrixName);
    }

    uint8_t outTypeRaw = 0;
    skia_rs_ganesh_glsl_emit_vertex_position(static_cast<uint8_t>(inPos.getType()),
                                             inPos.getName().c_str(),
                                             outName.c_str(),
                                             mangledMatrixName,
                                             matrix.isIdentity(),
                                             matrix.isScaleTranslate(),
                                             matrix.hasPerspective(),
                                             shaderCaps.fReducedShaderMode,
                                             shaderCaps.fNonsquareMatrixSupport,
                                             &outTypeRaw,
                                             append_to_shader_builder,
                                             static_cast<GrGLSLShaderBuilder*>(vertBuilder));
    outPos->set(static_cast<SkSLType>(outTypeRaw), outName.c_str());
}

void GPProgramImpl::WriteOutputPosition(GrGLSLVertexBuilder* vertBuilder,
                                        GrGPArgs* gpArgs,
                                        const char* posName) {
    GrShaderVar inPos(posName, SkSLType::kFloat2);
    SkString outName = vertBuilder->newTmpVarName(inPos.getName().c_str());
    uint8_t outTypeRaw = 0;
    skia_rs_ganesh_glsl_emit_vertex_position(static_cast<uint8_t>(inPos.getType()),
                                             inPos.getName().c_str(),
                                             outName.c_str(),
                                             nullptr,
                                             true,
                                             true,
                                             false,
                                             false,
                                             false,
                                             &outTypeRaw,
                                             append_to_shader_builder,
                                             static_cast<GrGLSLShaderBuilder*>(vertBuilder));
    gpArgs->fPositionVar.set(static_cast<SkSLType>(outTypeRaw), outName.c_str());
}

void GPProgramImpl::WriteOutputPosition(GrGLSLVertexBuilder* vertBuilder,
                                        GrGLSLUniformHandler* uniformHandler,
                                        const GrShaderCaps& shaderCaps,
                                        GrGPArgs* gpArgs,
                                        const char* posName,
                                        const SkMatrix& mat,
                                        UniformHandle* viewMatrixUniform) {
    GrShaderVar inPos(posName, SkSLType::kFloat2);
    write_vertex_position_impl(vertBuilder,
                               uniformHandler,
                               shaderCaps,
                               inPos,
                               mat,
                               "viewMatrix",
                               &gpArgs->fPositionVar,
                               viewMatrixUniform);
}

void GPProgramImpl::WriteLocalCoord(GrGLSLVertexBuilder* vertBuilder,
                                    GrGLSLUniformHandler* uniformHandler,
                                    const GrShaderCaps& shaderCaps,
                                    GrGPArgs* gpArgs,
                                    GrShaderVar localVar,
                                    const SkMatrix& localMatrix,
                                    UniformHandle* localMatrixUniform) {
    write_vertex_position_impl(vertBuilder,
                               uniformHandler,
                               shaderCaps,
                               localVar,
                               localMatrix,
                               "localMatrix",
                               &gpArgs->fLocalCoordVar,
                               localMatrixUniform);
}

using Attribute = GrGeometryProcessor::Attribute;
using AttributeSet = GrGeometryProcessor::AttributeSet;

GrGeometryProcessor::Attribute AttributeSet::Iter::operator*() const {
    if (fCurr->offset().has_value()) {
        return *fCurr;
    }
    return Attribute(fCurr->name(), fCurr->cpuType(), fCurr->gpuType(), fImplicitOffset);
}

void AttributeSet::Iter::operator++() {
    if (fRemaining) {
        fRemaining--;
        fImplicitOffset += Attribute::AlignOffset(fCurr->size());
        fCurr++;
        this->skipUninitialized();
    }
}

void AttributeSet::Iter::skipUninitialized() {
    if (!fRemaining) {
        fCurr = nullptr;
    } else {
        while (!fCurr->isInitialized()) {
            ++fCurr;
        }
    }
}

void AttributeSet::initImplicit(const Attribute* attrs, int count) {
    fAttributes = attrs;
    fRawCount = count;
    std::vector<FfiAttributeLayoutInput> inputs(count);
    for (int i = 0; i < count; ++i) {
        inputs[i] = {attrs[i].isInitialized(),
                     static_cast<uint32_t>(attrs[i].cpuType()),
                     static_cast<uint8_t>(attrs[i].gpuType()),
                     attrs[i].offset().has_value(),
                     attrs[i].offset().has_value() ? static_cast<uint32_t>(*attrs[i].offset()) : 0,
                     attrs[i].isInitialized() ? attrs[i].size() : 0};
    }
    int32_t outCount = 0;
    size_t outStride = 0;
    skia_rs_ganesh_glsl_attr_implicit_layout(
            inputs.empty() ? nullptr : inputs.data(), inputs.size(), &outCount, &outStride);
    fCount = outCount;
    fStride = outStride;
}

void AttributeSet::initExplicit(const Attribute* attrs, int count, size_t stride) {
    fAttributes = attrs;
    fRawCount = count;
    fCount = count;
    fStride = stride;
    SkASSERT(Attribute::AlignOffset(fStride) == fStride);
    for (int i = 0; i < count; ++i) {
        SkASSERT(attrs[i].isInitialized());
        SkASSERT(attrs[i].offset().has_value());
        SkASSERT(Attribute::AlignOffset(*attrs[i].offset()) == *attrs[i].offset());
        SkASSERT(*attrs[i].offset() + attrs[i].size() <= fStride);
    }
}

void AttributeSet::addToKey(skgpu::KeyBuilder* b) const {
    int rawCount = SkAbs32(fRawCount);
    b->addBits(16, SkToU16(this->stride()), "stride");
    b->addBits(16, rawCount, "attribute count");
    if (rawCount == 0) {
        return;
    }
    std::vector<FfiAttributeLayoutInput> inputs(rawCount);
    for (int i = 0; i < rawCount; ++i) {
        const Attribute& attr = fAttributes[i];
        inputs[i] = {attr.isInitialized(),
                     static_cast<uint32_t>(attr.cpuType()),
                     static_cast<uint8_t>(attr.gpuType()),
                     attr.offset().has_value(),
                     attr.offset().has_value() ? static_cast<uint32_t>(*attr.offset()) : 0,
                     attr.isInitialized() ? attr.size() : 0};
    }
    std::vector<FfiAttrKeyEntry> entries(rawCount);
    skia_rs_ganesh_glsl_attr_key_entries(inputs.data(), inputs.size(), entries.data());
    for (int i = 0; i < rawCount; ++i) {
        const Attribute& attr = fAttributes[i];
        b->appendComment(attr.isInitialized() ? attr.name() : "unusedAttr");
        static_assert(kGrVertexAttribTypeCount < (1 << 8), "");
        static_assert(kSkSLTypeCount < (1 << 8), "");
        b->addBits(8, entries[i].cpu_type, "attrType");
        b->addBits(8, entries[i].gpu_type, "attrGpuType");
        b->addBits(16, entries[i].offset, "attrOffset");
    }
}

AttributeSet::Iter AttributeSet::begin() const { return Iter(fAttributes, fCount); }
AttributeSet::Iter AttributeSet::end() const { return Iter(); }

// ============================================================================
// 2. GrDefaultGeoProcFactory.cpp
// ============================================================================

enum GPFlag {
    kColorAttribute_GPFlag = 0x1,
    kColorAttributeIsWide_GPFlag = 0x2,
    kLocalCoordAttribute_GPFlag = 0x4,
    kCoverageAttribute_GPFlag = 0x8,
    kCoverageAttributeTweak_GPFlag = 0x10,
    kCoverageAttributeUnclamped_GPFlag = 0x20,
};

class DefaultGeoProc : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     uint32_t gpTypeFlags,
                                     const SkPMColor4f& color,
                                     const SkMatrix& viewMatrix,
                                     const SkMatrix& localMatrix,
                                     bool localCoordsWillBeRead,
                                     uint8_t coverage) {
        return arena->make([&](void* ptr) {
            return new (ptr) DefaultGeoProc(
                    gpTypeFlags, color, viewMatrix, localMatrix, coverage, localCoordsWillBeRead);
        });
    }

    const char* name() const override { return "DefaultGeometryProcessor"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        bool usesLocalMatrix = false;
        uint32_t key = skia_rs_ganesh_glsl_default_gp_key_base(
                fFlags, fCoverage, fLocalCoordsWillBeRead, fInLocalCoords.isInitialized(),
                &usesLocalMatrix);
        key = ProgramImpl::AddMatrixKeys(
                caps, key, fViewMatrix, usesLocalMatrix ? fLocalMatrix : SkMatrix::I());
        b->add32(key);
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const DefaultGeoProc& dgp = geomProc.cast<DefaultGeoProc>();

            SetTransform(pdman, shaderCaps, fViewMatrixUniform, dgp.fViewMatrix, &fViewMatrixPrev);
            SetTransform(
                    pdman, shaderCaps, fLocalMatrixUniform, dgp.fLocalMatrix, &fLocalMatrixPrev);

            if (!dgp.hasVertexColor() && dgp.fColor != fColor) {
                pdman.set4fv(fColorUniform, 1, dgp.fColor.vec());
                fColor = dgp.fColor;
            }

            if (dgp.fCoverage != fCoverage && !dgp.hasVertexCoverage()) {
                pdman.set1f(fCoverageUniform, GrNormalizeByteToFloat(dgp.fCoverage));
                fCoverage = dgp.fCoverage;
            }
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const DefaultGeoProc& gp = args.fGeomProc.cast<DefaultGeoProc>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

            varyingHandler->emitAttributes(gp);

            bool tweakAlpha = SkToBool(gp.fFlags & kCoverageAttributeTweak_GPFlag);
            bool coverageNeedsSaturate = SkToBool(gp.fFlags & kCoverageAttributeUnclamped_GPFlag);
            SkASSERT(!tweakAlpha || gp.hasVertexCoverage());
            SkASSERT(!tweakAlpha || !coverageNeedsSaturate);

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            if (gp.hasVertexColor() || tweakAlpha) {
                GrGLSLVarying varying(SkSLType::kHalf4);
                varyingHandler->addVarying("color", &varying);

                if (gp.hasVertexColor()) {
                    vertBuilder->codeAppendf("half4 color = %s;", gp.fInColor.name());
                } else {
                    const char* colorUniformName;
                    fColorUniform = uniformHandler->addUniform(nullptr,
                                                               kVertex_GrShaderFlag,
                                                               SkSLType::kHalf4,
                                                               "Color",
                                                               &colorUniformName);
                    vertBuilder->codeAppendf("half4 color = %s;", colorUniformName);
                }

                if (tweakAlpha) {
                    vertBuilder->codeAppendf("color = color * %s;", gp.fInCoverage.name());
                }
                vertBuilder->codeAppendf("%s = color;\n", varying.vsOut());
                fragBuilder->codeAppendf("%s = %s;", args.fOutputColor, varying.fsIn());
            } else {
                this->setupUniformColor(
                        fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);
            }

            WriteOutputPosition(vertBuilder,
                                uniformHandler,
                                *args.fShaderCaps,
                                gpArgs,
                                gp.fInPosition.name(),
                                gp.fViewMatrix,
                                &fViewMatrixUniform);

            if (gp.fInLocalCoords.isInitialized()) {
                SkASSERT(gp.fLocalMatrix.isIdentity());
                gpArgs->fLocalCoordVar = gp.fInLocalCoords.asShaderVar();
            } else if (gp.fLocalCoordsWillBeRead) {
                WriteLocalCoord(vertBuilder,
                                uniformHandler,
                                *args.fShaderCaps,
                                gpArgs,
                                gp.fInPosition.asShaderVar(),
                                gp.fLocalMatrix,
                                &fLocalMatrixUniform);
            }

            if (gp.hasVertexCoverage() && !tweakAlpha) {
                fragBuilder->codeAppendf("half alpha = 1.0;");
                varyingHandler->addPassThroughAttribute(gp.fInCoverage.asShaderVar(), "alpha");
                if (coverageNeedsSaturate) {
                    fragBuilder->codeAppendf("half4 %s = half4(saturate(alpha));",
                                             args.fOutputCoverage);
                } else {
                    fragBuilder->codeAppendf("half4 %s = half4(alpha);", args.fOutputCoverage);
                }
            } else if (gp.fCoverage == 0xff) {
                fragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);
            } else {
                const char* fragCoverage;
                fCoverageUniform = uniformHandler->addUniform(nullptr,
                                                              kFragment_GrShaderFlag,
                                                              SkSLType::kHalf,
                                                              "Coverage",
                                                              &fragCoverage);
                fragBuilder->codeAppendf("half4 %s = half4(%s);",
                                         args.fOutputCoverage,
                                         fragCoverage);
            }
        }

        std::optional<SkMatrix> fViewMatrixPrev;
        std::optional<SkMatrix> fLocalMatrixPrev;
        SkPMColor4f fColor = SK_PMColor4fILLEGAL;
        uint8_t fCoverage = 0xFF;

        UniformHandle fViewMatrixUniform;
        UniformHandle fLocalMatrixUniform;
        UniformHandle fColorUniform;
        UniformHandle fCoverageUniform;
    };

    bool hasVertexColor() const { return fInColor.isInitialized(); }
    bool hasVertexCoverage() const { return fInCoverage.isInitialized(); }

    DefaultGeoProc(uint32_t gpTypeFlags,
                   const SkPMColor4f& color,
                   const SkMatrix& viewMatrix,
                   const SkMatrix& localMatrix,
                   uint8_t coverage,
                   bool localCoordsWillBeRead)
            : INHERITED(kDefaultGeoProc_ClassID)
            , fColor(color)
            , fViewMatrix(viewMatrix)
            , fLocalMatrix(localMatrix)
            , fCoverage(coverage)
            , fFlags(gpTypeFlags)
            , fLocalCoordsWillBeRead(localCoordsWillBeRead) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        if (fFlags & kColorAttribute_GPFlag) {
            fInColor = MakeColorAttribute("inColor",
                                          SkToBool(fFlags & kColorAttributeIsWide_GPFlag));
        }
        if (fFlags & kLocalCoordAttribute_GPFlag) {
            fInLocalCoords = {"inLocalCoord", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        }
        if (fFlags & kCoverageAttribute_GPFlag) {
            fInCoverage = {"inCoverage", kFloat_GrVertexAttribType, SkSLType::kHalf};
        }
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 4);
    }

    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInLocalCoords;
    Attribute fInCoverage;
    SkPMColor4f fColor;
    SkMatrix fViewMatrix;
    SkMatrix fLocalMatrix;
    uint8_t fCoverage;
    uint32_t fFlags;
    bool fLocalCoordsWillBeRead;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(DefaultGeoProc)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* DefaultGeoProc::TestCreate(GrProcessorTestData* d) {
    uint32_t flags = 0;
    if (d->fRandom->nextBool()) {
        flags |= kColorAttribute_GPFlag;
    }
    if (d->fRandom->nextBool()) {
        flags |= kColorAttributeIsWide_GPFlag;
    }
    if (d->fRandom->nextBool()) {
        flags |= kCoverageAttribute_GPFlag;
        if (d->fRandom->nextBool()) {
            flags |= (d->fRandom->nextBool()) ? kCoverageAttributeTweak_GPFlag
                                              : kCoverageAttributeUnclamped_GPFlag;
        }
    }
    if (d->fRandom->nextBool()) {
        flags |= kLocalCoordAttribute_GPFlag;
    }

    GrColor color = GrTest::RandomColor(d->fRandom);
    SkMatrix viewMtx = GrTest::TestMatrix(d->fRandom);
    SkMatrix localMtx = GrTest::TestMatrix(d->fRandom);
    bool readsLocalCoords = d->fRandom->nextBool();
    uint8_t coverage = GrTest::RandomCoverage(d->fRandom);
    return DefaultGeoProc::Make(d->allocator(),
                                flags,
                                SkPMColor4f::FromBytes_RGBA(color),
                                viewMtx,
                                localMtx,
                                readsLocalCoords,
                                coverage);
}
#endif

GrGeometryProcessor* GrDefaultGeoProcFactory::Make(SkArenaAlloc* arena,
                                                   const Color& color,
                                                   const Coverage& coverage,
                                                   const LocalCoords& localCoords,
                                                   const SkMatrix& viewMatrix) {
    uint32_t flags = 0;
    bool localCoordsWillBeRead = false;
    skia_rs_ganesh_glsl_default_gp_flags(static_cast<int32_t>(color.fType),
                                         static_cast<int32_t>(coverage.fType),
                                         static_cast<int32_t>(localCoords.fType),
                                         &flags,
                                         &localCoordsWillBeRead);
    return DefaultGeoProc::Make(arena,
                                flags,
                                color.fColor,
                                viewMatrix,
                                localCoords.fMatrix ? *localCoords.fMatrix : SkMatrix::I(),
                                localCoordsWillBeRead,
                                coverage.fCoverage);
}

GrGeometryProcessor* GrDefaultGeoProcFactory::MakeForDeviceSpace(SkArenaAlloc* arena,
                                                                 const Color& color,
                                                                 const Coverage& coverage,
                                                                 const LocalCoords& localCoords,
                                                                 const SkMatrix& viewMatrix) {
    SkASSERT(LocalCoords::kUnused_Type == localCoords.fType ||
             LocalCoords::kUsePosition_Type == localCoords.fType);
    float vm9[9];
    viewMatrix.get9(vm9);
    float lm9[9];
    bool hasLocal = localCoords.hasLocalMatrix();
    if (hasLocal) {
        localCoords.fMatrix->get9(lm9);
    }
    float inv9[9];
    if (!skia_rs_ganesh_glsl_default_gp_device_space_matrix(
                static_cast<int32_t>(localCoords.fType),
                vm9,
                hasLocal,
                hasLocal ? lm9 : nullptr,
                inv9)) {
        return nullptr;
    }
    SkMatrix inverse;
    inverse.set9(inv9);
    LocalCoords inverted(LocalCoords::kUsePosition_Type, &inverse);
    return Make(arena, color, coverage, inverted, SkMatrix::I());
}

// ============================================================================
// 3. GrXferProcessor.cpp
// ============================================================================

GrXferProcessor::GrXferProcessor(ClassID classID)
        : INHERITED(classID), fWillReadDstColor(false), fIsLCD(false) {}

GrXferProcessor::GrXferProcessor(ClassID classID,
                                 bool willReadDstColor,
                                 GrProcessorAnalysisCoverage coverage)
        : INHERITED(classID)
        , fWillReadDstColor(willReadDstColor)
        , fIsLCD(GrProcessorAnalysisCoverage::kLCD == coverage) {}

bool GrXferProcessor::hasSecondaryOutput() const {
    if (!this->willReadDstColor()) {
        return this->onHasSecondaryOutput();
    }
    return false;
}

void GrXferProcessor::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    b->addBool(this->willReadDstColor(), "willReadDstColor");
    b->addBool(fIsLCD, "isLCD");
    this->onAddToKey(caps, b);
}

GrXPFactory::AnalysisProperties GrXPFactory::GetAnalysisProperties(
        const GrXPFactory* factory,
        const GrProcessorAnalysisColor& color,
        const GrProcessorAnalysisCoverage& coverage,
        const GrCaps& caps,
        GrClampType clampType) {
    AnalysisProperties result;
    if (factory) {
        result = factory->analysisProperties(color, coverage, caps, clampType);
    } else {
        result = GrPorterDuffXPFactory::SrcOverAnalysisProperties(color, coverage, caps, clampType);
    }
    uint32_t finalProps = skia_rs_ganesh_glsl_xp_postprocess_props(
            static_cast<uint32_t>(result),
            static_cast<int32_t>(coverage),
            caps.shaderCaps()->fDstReadInShaderSupport);
    return static_cast<AnalysisProperties>(finalProps);
}

sk_sp<const GrXferProcessor> GrXPFactory::MakeXferProcessor(const GrXPFactory* factory,
                                                            const GrProcessorAnalysisColor& color,
                                                            GrProcessorAnalysisCoverage coverage,
                                                            const GrCaps& caps,
                                                            GrClampType clampType) {
    if (factory) {
        return factory->makeXferProcessor(color, coverage, caps, clampType);
    } else {
        return GrPorterDuffXPFactory::MakeSrcOverXferProcessor(color, coverage, caps);
    }
}

const GrXPFactory* GrXPFactory::FromBlendMode(SkBlendMode mode) {
    if (SkBlendMode_AsCoeff(mode, nullptr, nullptr)) {
        const GrXPFactory* result = GrPorterDuffXPFactory::Get(mode);
        SkASSERT(result);
        return result;
    }

    SkASSERT(GrCustomXfermode::IsSupportedMode(mode));
    return GrCustomXfermode::Get(mode);
}

using XPProgramImpl = GrXferProcessor::ProgramImpl;

void XPProgramImpl::emitCode(const EmitArgs& args) {
    if (!args.fXP.willReadDstColor()) {
        skia_rs_ganesh_glsl_xp_adjust_lcd_coverage(args.fInputCoverage,
                                                   args.fXP.isLCD(),
                                                   append_to_shader_builder,
                                                   static_cast<GrGLSLShaderBuilder*>(args.fXPFragBuilder));
        this->emitOutputsForBlendState(args);
    } else {
        GrGLSLXPFragmentBuilder* fragBuilder = args.fXPFragBuilder;
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
        const char* dstColor = fragBuilder->dstColor();

        bool needsLocalOutColor = false;

        if (args.fDstTextureSamplerHandle.isValid()) {
            skia_rs_ganesh_glsl_xp_dst_read_discard(true,
                                                    args.fInputCoverage,
                                                    args.fDoesWriteStencil,
                                                    append_to_shader_builder,
                                                    static_cast<GrGLSLShaderBuilder*>(fragBuilder));
        } else {
            needsLocalOutColor = args.fShaderCaps->fRequiresLocalOutputColorForFBFetch;
        }

        const char* outColor = "_localColorOut";
        if (!needsLocalOutColor) {
            outColor = args.fOutputPrimary;
        } else {
            fragBuilder->codeAppendf("half4 %s;", outColor);
        }

        this->emitBlendCodeForDstRead(fragBuilder,
                                      uniformHandler,
                                      args.fInputColor,
                                      args.fInputCoverage,
                                      dstColor,
                                      outColor,
                                      args.fOutputSecondary,
                                      args.fXP);
        if (needsLocalOutColor) {
            fragBuilder->codeAppendf("%s = %s;", args.fOutputPrimary, outColor);
        }
    }

    this->emitWriteSwizzle(
            args.fXPFragBuilder, args.fWriteSwizzle, args.fOutputPrimary, args.fOutputSecondary);
}

void XPProgramImpl::emitWriteSwizzle(GrGLSLXPFragmentBuilder* x,
                                     const skgpu::Swizzle& swizzle,
                                     const char* outColor,
                                     const char* outColorSecondary) const {
    skia_rs_ganesh_glsl_xp_write_swizzle(
            swizzle.asKey(), outColor, outColorSecondary, append_to_shader_builder,
            static_cast<GrGLSLShaderBuilder*>(x));
}

void XPProgramImpl::setData(const GrGLSLProgramDataManager& pdm, const GrXferProcessor& xp) {
    this->onSetData(pdm, xp);
}

void XPProgramImpl::DefaultCoverageModulation(GrGLSLXPFragmentBuilder* fragBuilder,
                                              const char* srcCoverage,
                                              const char* dstColor,
                                              const char* outColor,
                                              const char* outColorSecondary,
                                              const GrXferProcessor& proc) {
    skia_rs_ganesh_glsl_xp_default_coverage_modulation(
            srcCoverage, dstColor, outColor, proc.isLCD(), append_to_shader_builder,
            static_cast<GrGLSLShaderBuilder*>(fragBuilder));
}

// ============================================================================
// 4. GrFragmentProcessor.cpp
// ============================================================================

bool GrFragmentProcessor::isEqual(const GrFragmentProcessor& that) const {
    if (this->classID() != that.classID()) {
        return false;
    }
    if (this->sampleUsage() != that.sampleUsage()) {
        return false;
    }
    if (!this->onIsEqual(that)) {
        return false;
    }
    if (this->numChildProcessors() != that.numChildProcessors()) {
        return false;
    }
    for (int i = 0; i < this->numChildProcessors(); ++i) {
        auto thisChild = this->childProcessor(i), thatChild = that.childProcessor(i);
        if (SkToBool(thisChild) != SkToBool(thatChild)) {
            return false;
        }
        if (thisChild && !thisChild->isEqual(*thatChild)) {
            return false;
        }
    }
    return true;
}

void GrFragmentProcessor::visitProxies(const GrVisitProxyFunc& func) const {
    this->visitTextureEffects([&func](const GrTextureEffect& te) {
        func(te.view().proxy(), te.samplerState().mipmapped());
    });
}

void GrFragmentProcessor::visitTextureEffects(
        const std::function<void(const GrTextureEffect&)>& func) const {
    if (auto* te = this->asTextureEffect()) {
        func(*te);
    }
    for (auto& child : fChildProcessors) {
        if (child) {
            child->visitTextureEffects(func);
        }
    }
}

void GrFragmentProcessor::visitWithImpls(
        const std::function<void(const GrFragmentProcessor&, ProgramImpl&)>& f,
        ProgramImpl& impl) const {
    f(*this, impl);
    SkASSERT(impl.numChildProcessors() == this->numChildProcessors());
    for (int i = 0; i < this->numChildProcessors(); ++i) {
        if (const auto* child = this->childProcessor(i)) {
            child->visitWithImpls(f, *impl.childProcessor(i));
        }
    }
}

GrTextureEffect* GrFragmentProcessor::asTextureEffect() {
    if (this->classID() == kGrTextureEffect_ClassID) {
        return static_cast<GrTextureEffect*>(this);
    }
    return nullptr;
}

const GrTextureEffect* GrFragmentProcessor::asTextureEffect() const {
    if (this->classID() == kGrTextureEffect_ClassID) {
        return static_cast<const GrTextureEffect*>(this);
    }
    return nullptr;
}

#if defined(GPU_TEST_UTILS)
static void recursive_dump_tree_info(const GrFragmentProcessor& fp,
                                     SkString indent,
                                     SkString* text) {
    for (int index = 0; index < fp.numChildProcessors(); ++index) {
        text->appendf("\n%s(#%d) -> ", indent.c_str(), index);
        if (const GrFragmentProcessor* childFP = fp.childProcessor(index)) {
            text->append(childFP->dumpInfo());
            indent.append("\t");
            recursive_dump_tree_info(*childFP, indent, text);
        } else {
            text->append("null");
        }
    }
}

SkString GrFragmentProcessor::dumpTreeInfo() const {
    SkString text = this->dumpInfo();
    recursive_dump_tree_info(*this, SkString("\t"), &text);
    text.append("\n");
    return text;
}
#endif

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrFragmentProcessor::makeProgramImpl() const {
    std::unique_ptr<ProgramImpl> impl = this->onMakeProgramImpl();
    impl->fChildProcessors.push_back_n(fChildProcessors.size());
    for (int i = 0; i < fChildProcessors.size(); ++i) {
        impl->fChildProcessors[i] =
                fChildProcessors[i] ? fChildProcessors[i]->makeProgramImpl() : nullptr;
    }
    return impl;
}

int GrFragmentProcessor::numNonNullChildProcessors() const {
    return std::count_if(fChildProcessors.begin(),
                         fChildProcessors.end(),
                         [](const auto& c) { return c != nullptr; });
}

#ifdef SK_DEBUG
bool GrFragmentProcessor::isInstantiated() const {
    bool result = true;
    this->visitTextureEffects([&result](const GrTextureEffect& te) {
        if (!te.texture()) {
            result = false;
        }
    });
    return result;
}
#endif

void GrFragmentProcessor::registerChild(std::unique_ptr<GrFragmentProcessor> child,
                                        SkSL::SampleUsage sampleUsage) {
    SkASSERT(sampleUsage.isSampled());

    if (!child) {
        fChildProcessors.push_back(nullptr);
        return;
    }

    SkASSERT(!child->fParent && !child->sampleUsage().isSampled());

    child->fUsage = sampleUsage;

    fFlags = skia_rs_ganesh_glsl_fp_propagate_child_flags(
            fFlags,
            child->willReadDstColor(),
            child->usesSampleCoords(),
            static_cast<int32_t>(sampleUsage.kind()));

    child->fParent = this;
    fChildProcessors.push_back(std::move(child));

    SkASSERT(!fUsage.isSampled() && !fParent);
}

void GrFragmentProcessor::cloneAndRegisterAllChildProcessors(const GrFragmentProcessor& src) {
    for (int i = 0; i < src.numChildProcessors(); ++i) {
        if (auto fp = src.childProcessor(i)) {
            this->registerChild(fp->clone(), fp->sampleUsage());
        } else {
            this->registerChild(nullptr);
        }
    }
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::MakeColor(SkPMColor4f color) {
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter,
            "uniform half4 color;"
            "half4 main(half4 inColor) { return color; }");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrSkSLFP::Make(effect,
                          "color_fp",
                          /*inputFP=*/nullptr,
                          color.isOpaque() ? GrSkSLFP::OptFlags::kPreservesOpaqueInput
                                           : GrSkSLFP::OptFlags::kNone,
                          "color",
                          color);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::MulInputByChildAlpha(
        std::unique_ptr<GrFragmentProcessor> fp) {
    if (!fp) {
        return nullptr;
    }
    return GrBlendFragmentProcessor::Make<SkBlendMode::kSrcIn>(/*src=*/nullptr, std::move(fp));
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::ApplyPaintAlpha(
        std::unique_ptr<GrFragmentProcessor> child) {
    SkASSERT(child);
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter,
            "uniform colorFilter fp;"
            "half4 main(half4 inColor) {"
            "return fp.eval(inColor.rgb1) * inColor.a;"
            "}");
    return GrSkSLFP::Make(effect,
                          "ApplyPaintAlpha",
                          /*inputFP=*/nullptr,
                          GrSkSLFP::OptFlags::kPreservesOpaqueInput |
                                  GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                          "fp",
                          std::move(child));
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::ModulateRGBA(
        std::unique_ptr<GrFragmentProcessor> inputFP, const SkPMColor4f& color) {
    auto colorFP = MakeColor(color);
    return GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(colorFP),
                                                                  std::move(inputFP));
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::ClampOutput(
        std::unique_ptr<GrFragmentProcessor> fp) {
    SkASSERT(fp);
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter,
            "half4 main(half4 inColor) {"
            "return saturate(inColor);"
            "}");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrSkSLFP::Make(effect, "Clamp", std::move(fp), GrSkSLFP::OptFlags::kPreservesOpaqueInput);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::SwizzleOutput(
        std::unique_ptr<GrFragmentProcessor> fp, const skgpu::Swizzle& swizzle) {
    class SwizzleFragmentProcessor : public GrFragmentProcessor {
    public:
        static std::unique_ptr<GrFragmentProcessor> Make(std::unique_ptr<GrFragmentProcessor> fp,
                                                         const skgpu::Swizzle& swizzle) {
            return std::unique_ptr<GrFragmentProcessor>(
                    new SwizzleFragmentProcessor(std::move(fp), swizzle));
        }

        const char* name() const override { return "Swizzle"; }

        std::unique_ptr<GrFragmentProcessor> clone() const override {
            return Make(this->childProcessor(0)->clone(), fSwizzle);
        }

    private:
        SwizzleFragmentProcessor(std::unique_ptr<GrFragmentProcessor> fp,
                                 const skgpu::Swizzle& swizzle)
                : INHERITED(kSwizzleFragmentProcessor_ClassID, ProcessorOptimizationFlags(fp.get()))
                , fSwizzle(swizzle) {
            this->registerChild(std::move(fp));
        }

        std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override {
            class Impl : public ProgramImpl {
            public:
                void emitCode(EmitArgs& args) override {
                    SkString childColor = this->invokeChild(0, args);
                    const SwizzleFragmentProcessor& sfp = args.fFp.cast<SwizzleFragmentProcessor>();
                    const skgpu::Swizzle& swizzle = sfp.fSwizzle;
                    args.fFragBuilder->codeAppendf(
                            "return %s.%s;", childColor.c_str(), swizzle.asString().c_str());
                }
            };
            return std::make_unique<Impl>();
        }

        void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const override {
            b->add32(fSwizzle.asKey());
        }

        bool onIsEqual(const GrFragmentProcessor& other) const override {
            const SwizzleFragmentProcessor& sfp = other.cast<SwizzleFragmentProcessor>();
            return fSwizzle == sfp.fSwizzle;
        }

        SkPMColor4f constantOutputForConstantInput(const SkPMColor4f& input) const override {
            return fSwizzle.applyTo(ConstantOutputForConstantInput(this->childProcessor(0), input));
        }

        skgpu::Swizzle fSwizzle;
        using INHERITED = GrFragmentProcessor;
    };

    if (!fp) {
        return nullptr;
    }
    if (skgpu::Swizzle::RGBA() == swizzle) {
        return fp;
    }
    return SwizzleFragmentProcessor::Make(std::move(fp), swizzle);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::OverrideInput(
        std::unique_ptr<GrFragmentProcessor> fp, const SkPMColor4f& color) {
    if (!fp) {
        return nullptr;
    }
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter,
            "uniform colorFilter fp;"
            "uniform half4 color;"
            "half4 main(half4 inColor) {"
            "return fp.eval(color);"
            "}");
    return GrSkSLFP::Make(effect,
                          "OverrideInput",
                          /*inputFP=*/nullptr,
                          color.isOpaque() ? GrSkSLFP::OptFlags::kPreservesOpaqueInput
                                           : GrSkSLFP::OptFlags::kNone,
                          "fp",
                          std::move(fp),
                          "color",
                          color);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::DisableCoverageAsAlpha(
        std::unique_ptr<GrFragmentProcessor> fp) {
    if (!fp || !fp->compatibleWithCoverageAsAlpha()) {
        return fp;
    }
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter, "half4 main(half4 inColor) { return inColor; }");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrSkSLFP::Make(effect,
                          "DisableCoverageAsAlpha",
                          std::move(fp),
                          GrSkSLFP::OptFlags::kPreservesOpaqueInput);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::DestColor() {
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForBlender, "half4 main(half4 src, half4 dst) {return dst;}");
    return GrSkSLFP::Make(effect, "DestColor", /*inputFP=*/nullptr, GrSkSLFP::OptFlags::kNone);
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::Compose(
        std::unique_ptr<GrFragmentProcessor> f, std::unique_ptr<GrFragmentProcessor> g) {
    class ComposeProcessor : public GrFragmentProcessor {
    public:
        static std::unique_ptr<GrFragmentProcessor> Make(std::unique_ptr<GrFragmentProcessor> f,
                                                         std::unique_ptr<GrFragmentProcessor> g) {
            return std::unique_ptr<GrFragmentProcessor>(
                    new ComposeProcessor(std::move(f), std::move(g)));
        }

        const char* name() const override { return "Compose"; }

        std::unique_ptr<GrFragmentProcessor> clone() const override {
            return std::unique_ptr<GrFragmentProcessor>(new ComposeProcessor(*this));
        }

    private:
        std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override {
            class Impl : public ProgramImpl {
            public:
                void emitCode(EmitArgs& args) override {
                    SkString result = this->invokeChild(1, args);
                    result = this->invokeChild(0, result.c_str(), args);
                    args.fFragBuilder->codeAppendf("return %s;", result.c_str());
                }
            };
            return std::make_unique<Impl>();
        }

        ComposeProcessor(std::unique_ptr<GrFragmentProcessor> f,
                         std::unique_ptr<GrFragmentProcessor> g)
                : INHERITED(kSeriesFragmentProcessor_ClassID,
                            f->optimizationFlags() & g->optimizationFlags()) {
            this->registerChild(std::move(f));
            this->registerChild(std::move(g));
        }

        ComposeProcessor(const ComposeProcessor& that) : INHERITED(that) {}

        void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
        bool onIsEqual(const GrFragmentProcessor&) const override { return true; }

        SkPMColor4f constantOutputForConstantInput(const SkPMColor4f& inColor) const override {
            SkPMColor4f color = inColor;
            color = ConstantOutputForConstantInput(this->childProcessor(1), color);
            color = ConstantOutputForConstantInput(this->childProcessor(0), color);
            return color;
        }

        using INHERITED = GrFragmentProcessor;
    };

    if (f == nullptr) {
        return g;
    }
    if (g == nullptr) {
        return f;
    }

    GrProcessorAnalysisColor inputColor;
    inputColor.setToUnknown();

    std::unique_ptr<GrFragmentProcessor> series[2] = {std::move(g), std::move(f)};
    GrColorFragmentProcessorAnalysis info(inputColor, series, std::size(series));

    SkPMColor4f knownColor;
    int leadingFPsToEliminate = info.initialProcessorsToEliminate(&knownColor);
    switch (skia_rs_ganesh_glsl_fp_compose_decision(leadingFPsToEliminate)) {
        default:
        case 0:
            return ComposeProcessor::Make(std::move(series[1]), std::move(series[0]));
        case 1:
            return ComposeProcessor::Make(std::move(series[1]), MakeColor(knownColor));
        case 2:
            return MakeColor(knownColor);
    }
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::ColorMatrix(
        std::unique_ptr<GrFragmentProcessor> child,
        const float matrix[20],
        bool unpremulInput,
        bool clampRGBOutput,
        bool premulOutput) {
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForColorFilter,
            "uniform half4x4 m;"
            "uniform half4 v;"
            "uniform int unpremulInput;"
            "uniform int clampRGBOutput;"
            "uniform int premulOutput;"
            "half4 main(half4 color) {"
            "if (bool(unpremulInput)) {"
            "color = unpremul(color);"
            "}"
            "color = m * color + v;"
            "if (bool(clampRGBOutput)) {"
            "color = saturate(color);"
            "} else {"
            "color.a = saturate(color.a);"
            "}"
            "if (bool(premulOutput)) {"
            "color.rgb *= color.a;"
            "}"
            "return color;"
            "}");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));

    float m16[16];
    float v4Arr[4];
    skia_rs_ganesh_glsl_fp_split_color_matrix(matrix, m16, v4Arr);
    SkM44 m44 = SkM44::RowMajor(m16);
    SkV4 v4 = {v4Arr[0], v4Arr[1], v4Arr[2], v4Arr[3]};
    return GrSkSLFP::Make(effect,
                          "ColorMatrix",
                          std::move(child),
                          GrSkSLFP::OptFlags::kNone,
                          "m",
                          m44,
                          "v",
                          v4,
                          "unpremulInput",
                          GrSkSLFP::Specialize(unpremulInput ? 1 : 0),
                          "clampRGBOutput",
                          GrSkSLFP::Specialize(clampRGBOutput ? 1 : 0),
                          "premulOutput",
                          GrSkSLFP::Specialize(premulOutput ? 1 : 0));
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::SurfaceColor() {
    class SurfaceColorProcessor : public GrFragmentProcessor {
    public:
        static std::unique_ptr<GrFragmentProcessor> Make() {
            return std::unique_ptr<GrFragmentProcessor>(new SurfaceColorProcessor());
        }

        std::unique_ptr<GrFragmentProcessor> clone() const override { return Make(); }
        const char* name() const override { return "SurfaceColor"; }

    private:
        std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override {
            class Impl : public ProgramImpl {
            public:
                void emitCode(EmitArgs& args) override {
                    const char* dstColor = args.fFragBuilder->dstColor();
                    args.fFragBuilder->codeAppendf("return %s;", dstColor);
                }
            };
            return std::make_unique<Impl>();
        }

        SurfaceColorProcessor()
                : INHERITED(kSurfaceColorProcessor_ClassID, kNone_OptimizationFlags) {
            this->setWillReadDstColor();
        }

        void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
        bool onIsEqual(const GrFragmentProcessor&) const override { return true; }

        using INHERITED = GrFragmentProcessor;
    };

    return SurfaceColorProcessor::Make();
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::DeviceSpace(
        std::unique_ptr<GrFragmentProcessor> fp) {
    if (!fp) {
        return nullptr;
    }

    class DeviceSpace : GrFragmentProcessor {
    public:
        static std::unique_ptr<GrFragmentProcessor> Make(std::unique_ptr<GrFragmentProcessor> fp) {
            return std::unique_ptr<GrFragmentProcessor>(new DeviceSpace(std::move(fp)));
        }

    private:
        DeviceSpace(std::unique_ptr<GrFragmentProcessor> fp)
                : GrFragmentProcessor(kDeviceSpace_ClassID, fp->optimizationFlags()) {
            this->registerChild(std::move(fp), SkSL::SampleUsage::FragCoord());
        }

        std::unique_ptr<GrFragmentProcessor> clone() const override {
            auto child = this->childProcessor(0)->clone();
            return std::unique_ptr<GrFragmentProcessor>(new DeviceSpace(std::move(child)));
        }

        SkPMColor4f constantOutputForConstantInput(const SkPMColor4f& f) const override {
            return this->childProcessor(0)->constantOutputForConstantInput(f);
        }

        std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override {
            class Impl : public ProgramImpl {
            public:
                Impl() = default;
                void emitCode(ProgramImpl::EmitArgs& args) override {
                    auto child = this->invokeChild(0, args.fInputColor, args, "sk_FragCoord.xy");
                    args.fFragBuilder->codeAppendf("return %s;", child.c_str());
                }
            };
            return std::make_unique<Impl>();
        }

        void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
        bool onIsEqual(const GrFragmentProcessor& processor) const override { return true; }
        const char* name() const override { return "DeviceSpace"; }
    };

    return DeviceSpace::Make(std::move(fp));
}

#define CLIP_EDGE_SKSL              \
    "const int kFillBW = 0;"        \
    "const int kFillAA = 1;"        \
    "const int kInverseFillBW = 2;" \
    "const int kInverseFillAA = 3;"

static_assert(static_cast<int>(GrClipEdgeType::kFillBW) == 0);
static_assert(static_cast<int>(GrClipEdgeType::kFillAA) == 1);
static_assert(static_cast<int>(GrClipEdgeType::kInverseFillBW) == 2);
static_assert(static_cast<int>(GrClipEdgeType::kInverseFillAA) == 3);

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::Rect(
        std::unique_ptr<GrFragmentProcessor> inputFP, GrClipEdgeType edgeType, SkRect rect) {
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            CLIP_EDGE_SKSL
            "uniform int edgeType;"
            "uniform float4 rectUniform;"
            "half4 main(float2 xy) {"
            "half coverage;"
            "if (edgeType == kFillBW || edgeType == kInverseFillBW) {"
            "coverage = half(all(greaterThan(float4(sk_FragCoord.xy, rectUniform.zw),"
            "float4(rectUniform.xy, sk_FragCoord.xy))));"
            "} else {"
            "half4 dists4 = saturate(half4(1, 1, -1, -1) *"
            "half4(sk_FragCoord.xyxy - rectUniform));"
            "half2 dists2 = dists4.xy + dists4.zw - 1;"
            "coverage = dists2.x * dists2.y;"
            "}"
            "if (edgeType == kInverseFillBW || edgeType == kInverseFillAA) {"
            "coverage = 1.0 - coverage;"
            "}"
            "return half4(coverage);"
            "}");

    SkASSERT(rect.isSorted());
    float inR[4] = {rect.fLeft, rect.fTop, rect.fRight, rect.fBottom};
    float outR[4];
    skia_rs_ganesh_glsl_fp_rect_uniform(static_cast<int32_t>(edgeType), inR, outR);
    SkRect rectUniform = SkRect::MakeLTRB(outR[0], outR[1], outR[2], outR[3]);

    auto rectFP = GrSkSLFP::Make(effect,
                                 "Rect",
                                 /*inputFP=*/nullptr,
                                 GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                                 "edgeType",
                                 GrSkSLFP::Specialize(static_cast<int>(edgeType)),
                                 "rectUniform",
                                 rectUniform);
    return GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(rectFP),
                                                                  std::move(inputFP));
}

GrFPResult GrFragmentProcessor::Circle(std::unique_ptr<GrFragmentProcessor> inputFP,
                                       GrClipEdgeType edgeType,
                                       SkPoint center,
                                       float radius) {
    float c4[4];
    if (!skia_rs_ganesh_glsl_fp_circle_uniform(
                static_cast<int32_t>(edgeType), center.fX, center.fY, radius, c4)) {
        return GrFPFailure(std::move(inputFP));
    }

    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            CLIP_EDGE_SKSL
            "uniform int edgeType;"
            "uniform float4 circle;"
            "half4 main(float2 xy) {"
            "half d;"
            "if (edgeType == kInverseFillBW || edgeType == kInverseFillAA) {"
            "d = half((length((circle.xy - sk_FragCoord.xy) * circle.w) - 1.0) * circle.z);"
            "} else {"
            "d = half((1.0 - length((circle.xy - sk_FragCoord.xy) * circle.w)) * circle.z);"
            "}"
            "return half4((edgeType == kFillAA || edgeType == kInverseFillAA)"
            "? saturate(d)"
            ": (d > 0.5 ? 1 : 0));"
            "}");

    SkV4 circle = {c4[0], c4[1], c4[2], c4[3]};
    auto circleFP = GrSkSLFP::Make(effect,
                                   "Circle",
                                   /*inputFP=*/nullptr,
                                   GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                                   "edgeType",
                                   GrSkSLFP::Specialize(static_cast<int>(edgeType)),
                                   "circle",
                                   circle);
    return GrFPSuccess(GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(
            std::move(inputFP), std::move(circleFP)));
}

GrFPResult GrFragmentProcessor::Ellipse(std::unique_ptr<GrFragmentProcessor> inputFP,
                                        GrClipEdgeType edgeType,
                                        SkPoint center,
                                        SkPoint radii,
                                        const GrShaderCaps& caps) {
    float e4[4];
    float s2[2];
    if (!skia_rs_ganesh_glsl_fp_ellipse_uniforms(
                center.fX, center.fY, radii.fX, radii.fY, caps.fFloatIs32Bits, e4, s2)) {
        return GrFPFailure(std::move(inputFP));
    }

    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            CLIP_EDGE_SKSL
            "uniform int edgeType;"
            "uniform int medPrecision;"
            "uniform float4 ellipse;"
            "uniform float2 scale;"
            "half4 main(float2 xy) {"
            "float2 d = sk_FragCoord.xy - ellipse.xy;"
            "if (bool(medPrecision)) {"
            "d *= scale.y;"
            "}"
            "float2 Z = d * ellipse.zw;"
            "float implicit = dot(Z, d) - 1;"
            "float grad_dot = 4 * dot(Z, Z);"
            "if (bool(medPrecision)) {"
            "grad_dot = max(grad_dot, 6.1036e-5);"
            "} else {"
            "grad_dot = max(grad_dot, 1.1755e-38);"
            "}"
            "float approx_dist = implicit * inversesqrt(grad_dot);"
            "if (bool(medPrecision)) {"
            "approx_dist *= scale.x;"
            "}"
            "half alpha;"
            "if (edgeType == kFillBW) {"
            "alpha = approx_dist > 0.0 ? 0.0 : 1.0;"
            "} else if (edgeType == kFillAA) {"
            "alpha = saturate(0.5 - half(approx_dist));"
            "} else if (edgeType == kInverseFillBW) {"
            "alpha = approx_dist > 0.0 ? 1.0 : 0.0;"
            "} else {"
            "alpha = saturate(0.5 + half(approx_dist));"
            "}"
            "return half4(alpha);"
            "}");

    const bool medPrecision = !caps.fFloatIs32Bits;
    SkV4 ellipse = {e4[0], e4[1], e4[2], e4[3]};
    SkV2 scale = {s2[0], s2[1]};

    auto ellipseFP = GrSkSLFP::Make(effect,
                                    "Ellipse",
                                    /*inputFP=*/nullptr,
                                    GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha,
                                    "edgeType",
                                    GrSkSLFP::Specialize(static_cast<int>(edgeType)),
                                    "medPrecision",
                                    GrSkSLFP::Specialize<int>(medPrecision),
                                    "ellipse",
                                    ellipse,
                                    "scale",
                                    scale);
    return GrFPSuccess(GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(
            std::move(ellipseFP), std::move(inputFP)));
}

std::unique_ptr<GrFragmentProcessor> GrFragmentProcessor::HighPrecision(
        std::unique_ptr<GrFragmentProcessor> fp) {
    class HighPrecisionFragmentProcessor : public GrFragmentProcessor {
    public:
        static std::unique_ptr<GrFragmentProcessor> Make(std::unique_ptr<GrFragmentProcessor> fp) {
            return std::unique_ptr<GrFragmentProcessor>(
                    new HighPrecisionFragmentProcessor(std::move(fp)));
        }

        const char* name() const override { return "HighPrecision"; }

        std::unique_ptr<GrFragmentProcessor> clone() const override {
            return Make(this->childProcessor(0)->clone());
        }

    private:
        HighPrecisionFragmentProcessor(std::unique_ptr<GrFragmentProcessor> fp)
                : INHERITED(kHighPrecisionFragmentProcessor_ClassID,
                            ProcessorOptimizationFlags(fp.get())) {
            this->registerChild(std::move(fp));
        }

        std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override {
            class Impl : public ProgramImpl {
            public:
                void emitCode(EmitArgs& args) override {
                    SkString childColor = this->invokeChild(0, args);
                    args.fFragBuilder->forceHighPrecision();
                    args.fFragBuilder->codeAppendf("return %s;", childColor.c_str());
                }
            };
            return std::make_unique<Impl>();
        }

        void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
        bool onIsEqual(const GrFragmentProcessor& other) const override { return true; }

        SkPMColor4f constantOutputForConstantInput(const SkPMColor4f& input) const override {
            return ConstantOutputForConstantInput(this->childProcessor(0), input);
        }

        using INHERITED = GrFragmentProcessor;
    };

    return HighPrecisionFragmentProcessor::Make(std::move(fp));
}

using FPProgramImpl = GrFragmentProcessor::ProgramImpl;

void FPProgramImpl::setData(const GrGLSLProgramDataManager& pdman,
                            const GrFragmentProcessor& processor) {
    this->onSetData(pdman, processor);
}

SkString FPProgramImpl::invokeChild(int childIndex,
                                    const char* inputColor,
                                    const char* destColor,
                                    EmitArgs& args,
                                    std::string_view skslCoords) {
    SkASSERT(childIndex >= 0);

    if (!inputColor) {
        inputColor = args.fInputColor;
    }

    const GrFragmentProcessor* childProc = args.fFp.childProcessor(childIndex);
    if (!childProc) {
        return SkString(inputColor);
    }

    SkASSERT(!childProc->sampleUsage().isUniformMatrix());
    bool hasCoords =
            args.fFragBuilder->getProgramBuilder()->fragmentProcessorHasCoordsParam(childProc);
    SkASSERT(!hasCoords || !childProc->sampleUsage().isFragCoord() ||
             skslCoords == "sk_FragCoord.xy");

    SkString invocation;
    skia_rs_ganesh_glsl_fp_invoke_child(
            this->childProcessor(childIndex)->functionName(),
            childProc->isBlendFunction(),
            hasCoords,
            inputColor,
            destColor,
            args.fFp.isBlendFunction(),
            args.fDestColor,
            reinterpret_cast<const uint8_t*>(skslCoords.data()),
            skslCoords.size(),
            args.fSampleCoord,
            append_to_skstring,
            &invocation);
    return invocation;
}

SkString FPProgramImpl::invokeChildWithMatrix(int childIndex,
                                              const char* inputColor,
                                              const char* destColor,
                                              EmitArgs& args) {
    SkASSERT(childIndex >= 0);

    if (!inputColor) {
        inputColor = args.fInputColor;
    }

    const GrFragmentProcessor* childProc = args.fFp.childProcessor(childIndex);
    if (!childProc) {
        return SkString(inputColor);
    }

    SkASSERT(childProc->sampleUsage().isUniformMatrix());

    GrShaderVar uniform = args.fUniformHandler->getUniformMapping(
            args.fFp, SkString(SkSL::SampleUsage::MatrixUniformName()));
    SkASSERT(uniform.getType() == SkSLType::kFloat3x3);
    const SkString& matrixName(uniform.getName());

    bool hasCoords =
            args.fFragBuilder->getProgramBuilder()->fragmentProcessorHasCoordsParam(childProc);

    SkString invocation;
    skia_rs_ganesh_glsl_fp_invoke_child_with_matrix(
            this->childProcessor(childIndex)->functionName(),
            childProc->isBlendFunction(),
            hasCoords,
            childProc->sampleUsage().hasPerspective(),
            args.fShaderCaps->fNonsquareMatrixSupport,
            matrixName.c_str(),
            inputColor,
            destColor,
            args.fFp.isBlendFunction(),
            args.fDestColor,
            args.fSampleCoord,
            append_to_skstring,
            &invocation);
    return invocation;
}

// ============================================================================
// 5. GrFragmentProcessors.cpp
// ============================================================================

namespace GrFragmentProcessors {

static std::unique_ptr<GrFragmentProcessor> make_fp_from_shader_mask_filter(
        const SkMaskFilterBase* maskfilter, const GrFPArgs& args, const SkMatrix& ctm) {
    SkASSERT(maskfilter);
    auto shaderMF = static_cast<const SkShaderMaskFilterImpl*>(maskfilter);
    auto fp = Make(shaderMF->shader().get(), args, ctm);
    return GrFragmentProcessor::MulInputByChildAlpha(std::move(fp));
}

std::unique_ptr<GrFragmentProcessor> Make(const SkMaskFilter* maskfilter,
                                          const GrFPArgs& args,
                                          const SkMatrix& ctm) {
    if (!maskfilter) {
        return nullptr;
    }
    auto mfb = as_MFB(maskfilter);
    switch (mfb->type()) {
        case SkMaskFilterBase::Type::kShader:
            return make_fp_from_shader_mask_filter(mfb, args, ctm);
        case SkMaskFilterBase::Type::kBlur:
        case SkMaskFilterBase::Type::kEmboss:
        case SkMaskFilterBase::Type::kSDF:
        case SkMaskFilterBase::Type::kTable:
            return nullptr;
    }
    SkUNREACHABLE;
}

bool IsSupported(const SkMaskFilter* maskfilter) {
    if (!maskfilter) {
        return false;
    }
    auto mfb = as_MFB(maskfilter);
    switch (mfb->type()) {
        case SkMaskFilterBase::Type::kShader:
            return true;
        case SkMaskFilterBase::Type::kBlur:
        case SkMaskFilterBase::Type::kEmboss:
        case SkMaskFilterBase::Type::kSDF:
        case SkMaskFilterBase::Type::kTable:
            return false;
    }
    SkUNREACHABLE;
}

using ChildType = SkRuntimeEffect::ChildType;

GrFPResult MakeChildFP(const SkRuntimeEffect::ChildPtr& child, const GrFPArgs& childArgs) {
    std::optional<ChildType> type = child.type();
    if (!type.has_value()) {
        return GrFPNullableSuccess(nullptr);
    }

    switch (*type) {
        case ChildType::kShader: {
            SkShaders::MatrixRec mRec(SkMatrix::I());
            mRec.markTotalMatrixInvalid();
            auto childFP = GrFragmentProcessors::Make(child.shader(), childArgs, mRec);
            return childFP ? GrFPSuccess(std::move(childFP)) : GrFPFailure(nullptr);
        }
        case ChildType::kColorFilter: {
            auto [success, childFP] = GrFragmentProcessors::Make(childArgs.fSurfaceDrawContext,
                                                                 child.colorFilter(),
                                                                 /*inputFP=*/nullptr,
                                                                 *childArgs.fDstColorInfo,
                                                                 childArgs.fSurfaceProps);
            return success ? GrFPSuccess(std::move(childFP)) : GrFPFailure(nullptr);
        }
        case ChildType::kBlender: {
            auto childFP = GrFragmentProcessors::Make(as_BB(child.blender()),
                                                      /*srcFP=*/nullptr,
                                                      GrFragmentProcessor::DestColor(),
                                                      childArgs);
            return childFP ? GrFPSuccess(std::move(childFP)) : GrFPFailure(nullptr);
        }
    }

    SkUNREACHABLE;
}

static GrFPResult make_effect_fp(sk_sp<SkRuntimeEffect> effect,
                                 const char* name,
                                 sk_sp<const SkData> uniforms,
                                 std::unique_ptr<GrFragmentProcessor> inputFP,
                                 std::unique_ptr<GrFragmentProcessor> destColorFP,
                                 SkSpan<const SkRuntimeEffect::ChildPtr> children,
                                 const GrFPArgs& childArgs) {
    skia_private::STArray<8, std::unique_ptr<GrFragmentProcessor>> childFPs;
    for (const auto& child : children) {
        auto [success, childFP] = MakeChildFP(child, childArgs);
        if (!success) {
            return GrFPFailure(std::move(inputFP));
        }
        childFPs.push_back(std::move(childFP));
    }
    auto fp = GrSkSLFP::MakeWithData(std::move(effect),
                                     name,
                                     childArgs.fDstColorInfo->refColorSpace(),
                                     std::move(inputFP),
                                     std::move(destColorFP),
                                     std::move(uniforms),
                                     SkSpan(childFPs));
    SkASSERT(fp);
    return GrFPSuccess(std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_blender_fp(
        const SkRuntimeBlender* rtb,
        std::unique_ptr<GrFragmentProcessor> srcFP,
        std::unique_ptr<GrFragmentProcessor> dstFP,
        const GrFPArgs& fpArgs) {
    SkASSERT(rtb);
    if (!SkRuntimeEffectPriv::CanDraw(fpArgs.fSurfaceDrawContext->caps(), rtb->effect().get())) {
        return nullptr;
    }

    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            rtb->effect()->uniforms(), rtb->uniforms(), fpArgs.fDstColorInfo->colorSpace());
    SkASSERT(uniforms);
    GrFPArgs childArgs(fpArgs.fSurfaceDrawContext,
                       fpArgs.fDstColorInfo,
                       fpArgs.fSurfaceProps,
                       GrFPArgs::Scope::kRuntimeEffect);
    auto [success, fp] = make_effect_fp(rtb->effect(),
                                        "runtime_blender",
                                        std::move(uniforms),
                                        std::move(srcFP),
                                        std::move(dstFP),
                                        rtb->children(),
                                        childArgs);

    return success ? std::move(fp) : nullptr;
}

static std::unique_ptr<GrFragmentProcessor> make_blender_fp(
        const SkBlendModeBlender* blender,
        std::unique_ptr<GrFragmentProcessor> srcFP,
        std::unique_ptr<GrFragmentProcessor> dstFP,
        const GrFPArgs& fpArgs) {
    SkASSERT(blender);
    return GrBlendFragmentProcessor::Make(std::move(srcFP), std::move(dstFP), blender->mode());
}

std::unique_ptr<GrFragmentProcessor> Make(const SkBlenderBase* blender,
                                          std::unique_ptr<GrFragmentProcessor> srcFP,
                                          std::unique_ptr<GrFragmentProcessor> dstFP,
                                          const GrFPArgs& fpArgs) {
    if (!blender) {
        return nullptr;
    }
    switch (blender->type()) {
#define M(type)                                                                \
    case SkBlenderBase::BlenderType::k##type:                                  \
        return make_blender_fp(static_cast<const Sk##type##Blender*>(blender), \
                               std::move(srcFP),                               \
                               std::move(dstFP),                               \
                               fpArgs);
        SK_ALL_BLENDERS(M)
#undef M
    }
    SkUNREACHABLE;
}

static SkPMColor4f map_color(const SkColor4f& c, SkColorSpace* src, SkColorSpace* dst) {
    SkPMColor4f color = {c.fR, c.fG, c.fB, c.fA};
    SkColorSpaceXformSteps(src, kUnpremul_SkAlphaType, dst, kPremul_SkAlphaType).apply(color.vec());
    return color;
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext*,
                                      const SkBlendModeColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo& dstColorInfo,
                                      const SkSurfaceProps& props) {
    if (filter->mode() == SkBlendMode::kDst) {
        return GrFPSuccess(std::move(inputFP));
    }

    SkDEBUGCODE(const bool fpHasConstIO = !inputFP || inputFP->hasConstantOutputForConstantInput();)

    SkPMColor4f color = map_color(filter->color(), sk_srgb_singleton(), dstColorInfo.colorSpace());

    auto colorFP = GrFragmentProcessor::MakeColor(color);
    auto xferFP =
            GrBlendFragmentProcessor::Make(std::move(colorFP), std::move(inputFP), filter->mode());

    if (xferFP == nullptr) {
        SkDEBUGFAIL("GrBlendFragmentProcessor::Make returned null unexpectedly");
        return GrFPFailure(nullptr);
    }

    SkASSERT(filter->mode() > SkBlendMode::kLastCoeffMode ||
             xferFP->hasConstantOutputForConstantInput() >= fpHasConstIO);

    return GrFPSuccess(std::move(xferFP));
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkComposeColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo& dstColorInfo,
                                      const SkSurfaceProps& props) {
    auto inputClone = inputFP ? inputFP->clone() : nullptr;

    auto [innerSuccess, innerFP] =
            Make(sdc, filter->inner().get(), std::move(inputFP), dstColorInfo, props);
    if (!innerSuccess) {
        return GrFPFailure(std::move(inputClone));
    }

    auto [outerSuccess, outerFP] =
            Make(sdc, filter->outer().get(), std::move(innerFP), dstColorInfo, props);
    if (!outerSuccess) {
        return GrFPFailure(std::move(inputClone));
    }

    return GrFPSuccess(std::move(outerFP));
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkColorSpaceXformColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo&,
                                      const SkSurfaceProps&) {
    constexpr SkAlphaType alphaType = kPremul_SkAlphaType;
    return GrFPSuccess(GrColorSpaceXformEffect::Make(
            std::move(inputFP), filter->src().get(), alphaType, filter->dst().get(), alphaType));
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext*,
                                      const SkGaussianColorFilter*,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo&,
                                      const SkSurfaceProps&) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForColorFilter,
                                "half4 main(half4 inColor) {"
                                "half factor = 1 - inColor.a;"
                                "factor = exp(-factor * factor * 4) - 0.018;"
                                "return half4(factor);"
                                "}");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrFPSuccess(
            GrSkSLFP::Make(effect, "gaussian_fp", std::move(inputFP), GrSkSLFP::OptFlags::kNone));
}

static std::unique_ptr<GrFragmentProcessor> rgb_to_hsl(std::unique_ptr<GrFragmentProcessor> child) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForColorFilter,
                                "half4 main(half4 color) {"
                                "return $rgb_to_hsl(color.rgb, color.a);"
                                "}");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrSkSLFP::Make(
            effect, "RgbToHsl", std::move(child), GrSkSLFP::OptFlags::kPreservesOpaqueInput);
}

static std::unique_ptr<GrFragmentProcessor> hsl_to_rgb(std::unique_ptr<GrFragmentProcessor> child) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForColorFilter,
                                "half4 main(half4 color) {"
                                "return $hsl_to_rgb(color.rgb, color.a);"
                                "}");
    SkASSERT(SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect));
    return GrSkSLFP::Make(
            effect, "HslToRgb", std::move(child), GrSkSLFP::OptFlags::kPreservesOpaqueInput);
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkMatrixColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo&,
                                      const SkSurfaceProps&) {
    switch (filter->domain()) {
        case SkMatrixColorFilter::Domain::kRGBA:
            return GrFPSuccess(GrFragmentProcessor::ColorMatrix(
                    std::move(inputFP),
                    filter->matrix(),
                    true,
                    filter->clamp() == SkMatrixColorFilter::Clamp::kYes,
                    true));

        case SkMatrixColorFilter::Domain::kHSLA: {
            auto fp = rgb_to_hsl(std::move(inputFP));
            fp = GrFragmentProcessor::ColorMatrix(
                    std::move(fp), filter->matrix(), false, false, false);
            return GrFPSuccess(hsl_to_rgb(std::move(fp)));
        }
    }
    SkUNREACHABLE;
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkRuntimeColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo& colorInfo,
                                      const SkSurfaceProps& props) {
    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            filter->effect()->uniforms(), filter->uniforms(), colorInfo.colorSpace());
    SkASSERT(uniforms);

    GrFPArgs childArgs(sdc, &colorInfo, props, GrFPArgs::Scope::kRuntimeEffect);
    return make_effect_fp(filter->effect(),
                          "runtime_color_filter",
                          std::move(uniforms),
                          std::move(inputFP),
                          /*destColorFP=*/nullptr,
                          filter->children(),
                          childArgs);
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkTableColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo&,
                                      const SkSurfaceProps&) {
    SkASSERT(filter->bitmap().isImmutable());
    auto cte = ColorTableEffect::Make(
            std::move(inputFP), sdc->recordingContext(), GrMippedBitmap(filter->bitmap()));
    return cte ? GrFPSuccess(std::move(cte)) : GrFPFailure(nullptr);
}

static GrFPResult make_colorfilter_fp(skgpu::ganesh::SurfaceDrawContext* sdc,
                                      const SkWorkingFormatColorFilter* filter,
                                      std::unique_ptr<GrFragmentProcessor> inputFP,
                                      const GrColorInfo& dstColorInfo,
                                      const SkSurfaceProps& props) {
    sk_sp<SkColorSpace> dstCS = dstColorInfo.refColorSpace();
    if (!dstCS) {
        dstCS = SkColorSpace::MakeSRGB();
    }

    SkAlphaType workingAT;
    sk_sp<SkColorSpace> workingCS = filter->workingFormat(dstCS, &workingAT);

    GrColorInfo dst = {dstColorInfo.colorType(), dstColorInfo.alphaType(), dstCS},
                working = {dstColorInfo.colorType(), workingAT, workingCS};

    auto [ok, fp] = Make(sdc,
                         filter->child().get(),
                         GrColorSpaceXformEffect::Make(std::move(inputFP), dst, working),
                         working,
                         props);

    return ok ? GrFPSuccess(GrColorSpaceXformEffect::Make(std::move(fp), working, dst))
              : GrFPFailure(std::move(fp));
}

GrFPResult Make(skgpu::ganesh::SurfaceDrawContext* sdc,
                const SkColorFilter* cf,
                std::unique_ptr<GrFragmentProcessor> inputFP,
                const GrColorInfo& dstColorInfo,
                const SkSurfaceProps& props) {
    if (!cf) {
        return GrFPFailure(nullptr);
    }
    auto cfb = as_CFB(cf);
    switch (cfb->type()) {
        case SkColorFilterBase::Type::kNoop:
            return GrFPFailure(nullptr);
#define M(type)                                                                   \
    case SkColorFilterBase::Type::k##type:                                        \
        return make_colorfilter_fp(sdc,                                           \
                                   static_cast<const Sk##type##ColorFilter*>(cf), \
                                   std::move(inputFP),                            \
                                   dstColorInfo,                                  \
                                   props);
            SK_ALL_COLOR_FILTERS(M)
#undef M
    }
    SkUNREACHABLE;
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkBlendShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    auto fpA = Make(shader->dst().get(), args, mRec);
    auto fpB = Make(shader->src().get(), args, mRec);
    if (!fpA || !fpB) {
        return nullptr;
    }
    return GrBlendFragmentProcessor::Make(std::move(fpB), std::move(fpA), shader->mode());
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkColorFilterShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    auto shaderFP = Make(shader->shader().get(), args, mRec);
    if (!shaderFP) {
        return nullptr;
    }

    SkASSERT(shader->alpha() == 1.0f);

    auto [success, fp] = Make(args.fSurfaceDrawContext,
                              shader->filter().get(),
                              std::move(shaderFP),
                              *args.fDstColorInfo,
                              args.fSurfaceProps);
    return std::move(fp);
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkColorShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    SkColorSpaceXformSteps steps{sk_srgb_singleton(),
                                 kUnpremul_SkAlphaType,
                                 args.fDstColorInfo->colorSpace(),
                                 kUnpremul_SkAlphaType};
    SkColor4f color = shader->color();
    steps.apply(color.vec());
    return GrFragmentProcessor::MakeColor(color.premul());
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkCoordClampShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader,
                                "uniform shader c;"
                                "uniform float4 s;"
                                "half4 main(float2 p) {"
                                "return c.eval(clamp(p, s.LT, s.RB));"
                                "}");

    auto fp = Make(shader->shader().get(), args, mRec.applied());
    if (!fp) {
        return nullptr;
    }

    GrSkSLFP::OptFlags flags = GrSkSLFP::OptFlags::kNone;
    if (fp->compatibleWithCoverageAsAlpha()) {
        flags |= GrSkSLFP::OptFlags::kCompatibleWithCoverageAsAlpha;
    }
    if (fp->preservesOpaqueInput()) {
        flags |= GrSkSLFP::OptFlags::kPreservesOpaqueInput;
    }
    fp = GrSkSLFP::Make(
            effect, "clamp_fp", /*inputFP=*/nullptr, flags, "c", std::move(fp), "s", shader->subset());

    auto [total, ok] = mRec.applyForFragmentProcessor({});
    if (!ok) {
        return nullptr;
    }
    return GrMatrixEffect::Make(total, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkCTMShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    auto ctmInv = shader->ctm().invert();
    if (!ctmInv) {
        return nullptr;
    }

    auto base = Make(shader->proxyShader().get(), args, shader->ctm());
    if (!base) {
        return nullptr;
    }

    return GrFragmentProcessor::DeviceSpace(GrMatrixEffect::Make(*ctmInv, std::move(base)));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkEmptyShader* shader,
                                                           const GrFPArgs&,
                                                           const SkShaders::MatrixRec&) {
    return nullptr;
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkImageShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    std::pair tileModes{shader->tileModeX(), shader->tileModeY()};
    const SkRect shaderSubset = shader->subset();
    float sub4[4] = {
            shaderSubset.fLeft, shaderSubset.fTop, shaderSubset.fRight, shaderSubset.fBottom};
    const SkRect* subset = skia_rs_ganesh_glsl_image_needs_subset(
                                   shader->image()->width(), shader->image()->height(), sub4)
                                   ? &shaderSubset
                                   : nullptr;
    auto fp = skgpu::ganesh::AsFragmentProcessor(args.fSurfaceDrawContext,
                                                 shader->image(),
                                                 shader->sampling(),
                                                 tileModes,
                                                 SkMatrix::I(),
                                                 subset);
    if (!fp) {
        return nullptr;
    }

    auto [total, ok] = mRec.applyForFragmentProcessor({});
    if (!ok) {
        return nullptr;
    }
    fp = GrMatrixEffect::Make(total, std::move(fp));

    if (!shader->isRaw()) {
        fp = GrColorSpaceXformEffect::Make(std::move(fp),
                                           shader->image()->colorSpace(),
                                           shader->image()->alphaType(),
                                           args.fDstColorInfo->colorSpace(),
                                           kPremul_SkAlphaType);

        if (shader->image()->isAlphaOnly() && args.fScope != GrFPArgs::Scope::kRuntimeEffect) {
            fp = GrBlendFragmentProcessor::Make<SkBlendMode::kDstIn>(std::move(fp), nullptr);
        }
    }

    return fp;
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkLocalMatrixShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    return Make(shader->wrappedShader().get(), args, mRec.concat(shader->localMatrix()));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkPerlinNoiseShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    SkASSERT(args.fSurfaceDrawContext);
    SkASSERT(shader->numOctaves());
    SkASSERT(!shader->stitchTiles() || !shader->tileSize().isEmpty());

    auto paintingData = shader->getPaintingData();
    paintingData->generateBitmaps();

    GrRecordingContext* context = args.fSurfaceDrawContext->recordingContext();

    const SkBitmap& permutationsBitmap = paintingData->getPermutationsBitmap();
    const SkBitmap& noiseBitmap = paintingData->getNoiseBitmap();

    auto permutationsView = std::get<0>(GrMakeCachedBitmapProxyView(
            context,
            GrMippedBitmap(permutationsBitmap),
            "PerlinNoiseShader_FragmentProcessor_PermutationsView"));

    auto noiseView = std::get<0>(GrMakeCachedBitmapProxyView(
            context,
            GrMippedBitmap(noiseBitmap),
            "PerlinNoiseShader_FragmentProcessor_NoiseView"));

    if (!permutationsView || !noiseView) {
        return nullptr;
    }

    std::unique_ptr<GrFragmentProcessor> fp =
            GrPerlinNoise2Effect::Make(shader->noiseType(),
                                       shader->numOctaves(),
                                       shader->stitchTiles(),
                                       std::move(paintingData),
                                       std::move(permutationsView),
                                       std::move(noiseView),
                                       *context->priv().caps());
    if (!fp) {
        return nullptr;
    }
    auto [total, ok] = mRec.applyForFragmentProcessor({});
    if (!ok) {
        return nullptr;
    }
    return GrMatrixEffect::Make(total, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkPictureShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    auto ctx = args.fSurfaceDrawContext->recordingContext();
    SkColorType dstColorType = GrColorTypeToSkColorType(args.fDstColorInfo->colorType());
    if (dstColorType == kUnknown_SkColorType) {
        dstColorType = kRGBA_8888_SkColorType;
    }
    sk_sp<SkColorSpace> dstCS = SkColorSpace::MakeSRGB();
    if (args.fDstColorInfo->colorSpace()) {
        dstCS = sk_ref_sp(args.fDstColorInfo->colorSpace());
    }

    auto info = SkPictureShader::CachedImageInfo::Make(shader->tile(),
                                                       mRec.totalMatrix(),
                                                       dstColorType,
                                                       dstCS.get(),
                                                       ctx->priv().caps()->maxTextureSize(),
                                                       args.fSurfaceProps);
    if (!info.success) {
        return nullptr;
    }

    if (!ctx->colorTypeSupportedAsSurface(info.imageInfo.colorType())) {
        info.imageInfo = info.imageInfo.makeColorType(kRGBA_8888_SkColorType);
    }

    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey key;
    std::tuple keyData = {dstCS->toXYZD50Hash(),
                          dstCS->transferFnHash(),
                          static_cast<uint32_t>(dstColorType),
                          shader->picture()->uniqueID(),
                          shader->tile(),
                          info.tileScale,
                          info.props};
    skgpu::UniqueKey::Builder builder(
            &key, kDomain, sizeof(keyData) / sizeof(uint32_t), "Picture Shader Image");
    memcpy(&builder[0], &keyData, sizeof(keyData));
    builder.finish();

    GrProxyProvider* provider = ctx->priv().proxyProvider();
    GrSurfaceProxyView view;
    if (auto proxy = provider->findOrCreateProxyByUniqueKey(key)) {
        view = GrSurfaceProxyView(proxy, kTopLeft_GrSurfaceOrigin, skgpu::Swizzle());
    } else {
        const int msaaSampleCount = 0;
        const bool createWithMips = false;
        const bool isProtected =
                args.fSurfaceDrawContext->asSurfaceProxy()->isProtected() == GrProtected::kYes;
        auto image = info.makeImage(SkSurfaces::RenderTarget(ctx,
                                                             skgpu::Budgeted::kYes,
                                                             info.imageInfo,
                                                             msaaSampleCount,
                                                             kTopLeft_GrSurfaceOrigin,
                                                             &info.props,
                                                             createWithMips,
                                                             isProtected),
                                    shader->picture().get());
        if (!image) {
            return nullptr;
        }
        constexpr GrRenderTargetProxy* targetSurface = nullptr;
        auto [v, ct] = skgpu::ganesh::AsView(ctx, image, skgpu::Mipmapped::kNo, targetSurface);
        view = std::move(v);
        provider->assignUniqueKeyToProxy(key, view.asTextureProxy());
    }

    const GrSamplerState sampler(static_cast<GrSamplerState::WrapMode>(shader->tileModeX()),
                                 static_cast<GrSamplerState::WrapMode>(shader->tileModeY()),
                                 shader->filter());
    auto fp = GrTextureEffect::Make(
            std::move(view), kPremul_SkAlphaType, SkMatrix::I(), sampler, *ctx->priv().caps());
    SkMatrix scale = SkMatrix::Scale(info.tileScale.width(), info.tileScale.height());
    auto [total, ok] = mRec.applyForFragmentProcessor(scale);
    if (!ok) {
        return nullptr;
    }
    return GrMatrixEffect::Make(total, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkRuntimeShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    if (!SkRuntimeEffectPriv::CanDraw(args.fSurfaceDrawContext->caps(),
                                      shader->asRuntimeEffect())) {
        return nullptr;
    }

    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            shader->asRuntimeEffect()->uniforms(),
            shader->uniformData(args.fDstColorInfo->colorSpace()),
            args.fDstColorInfo->colorSpace());
    SkASSERT(uniforms);

    bool success;
    std::unique_ptr<GrFragmentProcessor> fp;
    GrFPArgs childArgs(args.fSurfaceDrawContext,
                       args.fDstColorInfo,
                       args.fSurfaceProps,
                       GrFPArgs::Scope::kRuntimeEffect);
    std::tie(success, fp) = make_effect_fp(shader->effect(),
                                           "runtime_shader",
                                           std::move(uniforms),
                                           /*inputFP=*/nullptr,
                                           /*destColorFP=*/nullptr,
                                           shader->children(),
                                           childArgs);
    if (!success) {
        return nullptr;
    }

    auto [total, ok] = mRec.applyForFragmentProcessor({});
    if (!ok) {
        return nullptr;
    }
    return GrMatrixEffect::Make(total, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkTransformShader* shader,
                                                           const GrFPArgs&,
                                                           const SkShaders::MatrixRec&) {
    return nullptr;
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkTriColorShader* shader,
                                                           const GrFPArgs&,
                                                           const SkShaders::MatrixRec&) {
    return nullptr;
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkWorkingColorSpaceShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    const GrColorInfo* dstInfo = args.fDstColorInfo;
    SkAlphaType dstAT = dstInfo->alphaType();
    sk_sp<SkColorSpace> dstCS = dstInfo->refColorSpace();
    if (!dstCS) {
        dstCS = SkColorSpace::MakeSRGB();
    }

    auto [inputCS, outputCS, workingAT] = shader->workingSpace(dstCS, dstAT);

    GrColorInfo dst = {dstInfo->colorType(), dstAT, dstCS},
                input = {dstInfo->colorType(), workingAT, inputCS},
                output = {dstInfo->colorType(), workingAT, outputCS};

    GrFPArgs workingArgs(args.fSurfaceDrawContext, &input, args.fSurfaceProps, args.fScope);

    auto childFP = Make(shader->shader().get(), workingArgs, mRec);
    if (!childFP) {
        return nullptr;
    }

    auto childWithWorkingInput = GrFragmentProcessor::Compose(
            std::move(childFP), GrColorSpaceXformEffect::Make(nullptr, dst, input));
    return GrColorSpaceXformEffect::Make(std::move(childWithWorkingInput), output, dst);
}

static std::unique_ptr<GrFragmentProcessor> make_gradient_fp(const SkConicalGradient* shader,
                                                             const GrFPArgs& args,
                                                             const SkShaders::MatrixRec& mRec) {
    std::unique_ptr<GrFragmentProcessor> fp;
    std::optional<SkMatrix> matrix;
    switch (shader->getType()) {
        case SkConicalGradient::Type::kStrip: {
            static const SkRuntimeEffect* kEffect = SkMakeRuntimeEffect(
                    SkRuntimeEffect::MakeForShader,
                    "uniform half r0_2;"
                    "half4 main(float2 p) {"
                    "half v = 1;"
                    "float t = r0_2 - p.y * p.y;"
                    "if (t >= 0) {"
                    "t = p.x + sqrt(t);"
                    "} else {"
                    "v = -1;"
                    "}"
                    "return half4(half(t), v, 0, 0);"
                    "}");
            float r0Sq = skia_rs_ganesh_glsl_conical_strip_r0_sq(
                    shader->getStartRadius(), shader->getCenterX1());
            fp = GrSkSLFP::Make(kEffect,
                                "TwoPointConicalStripLayout",
                                /*inputFP=*/nullptr,
                                GrSkSLFP::OptFlags::kNone,
                                "r0_2",
                                r0Sq);
        } break;

        case SkConicalGradient::Type::kRadial: {
            static const SkRuntimeEffect* kEffect = SkMakeRuntimeEffect(
                    SkRuntimeEffect::MakeForShader,
                    "uniform half r0;"
                    "uniform half lengthScale;"
                    "half4 main(float2 p) {"
                    "half v = 1;"
                    "float t = length(p) * lengthScale - r0;"
                    "return half4(half(t), v, 0, 0);"
                    "}");
            float r0 = 0.0f;
            float lengthScale = 1.0f;
            float m9[9];
            skia_rs_ganesh_glsl_conical_radial_params(shader->getStartRadius(),
                                                      shader->getDiffRadius(),
                                                      shader->getStartCenter().fX,
                                                      shader->getStartCenter().fY,
                                                      &r0,
                                                      &lengthScale,
                                                      m9);
            fp = GrSkSLFP::Make(kEffect,
                                "TwoPointConicalRadialLayout",
                                /*inputFP=*/nullptr,
                                GrSkSLFP::OptFlags::kNone,
                                "r0",
                                r0,
                                "lengthScale",
                                lengthScale);
            SkMatrix m;
            m.set9(m9);
            matrix = m;
        } break;

        case SkConicalGradient::Type::kFocal: {
            static const SkRuntimeEffect* kEffect = SkMakeRuntimeEffect(
                    SkRuntimeEffect::MakeForShader,
                    "uniform int isRadiusIncreasing;"
                    "uniform int isFocalOnCircle;"
                    "uniform int isWellBehaved;"
                    "uniform int isSwapped;"
                    "uniform int isNativelyFocal;"
                    "uniform half invR1;"
                    "uniform half fx;"
                    "half4 main(float2 p) {"
                    "float t = -1;"
                    "half v = 1;"
                    "float x_t = -1;"
                    "if (bool(isFocalOnCircle)) {"
                    "x_t = dot(p, p) / p.x;"
                    "} else if (bool(isWellBehaved)) {"
                    "x_t = length(p) - p.x * invR1;"
                    "} else {"
                    "float temp = p.x * p.x - p.y * p.y;"
                    "if (temp >= 0) {"
                    "if (bool(isSwapped) || !bool(isRadiusIncreasing)) {"
                    "x_t = -sqrt(temp) - p.x * invR1;"
                    "} else {"
                    "x_t = sqrt(temp) - p.x * invR1;"
                    "}"
                    "}"
                    "}"
                    "if (!bool(isWellBehaved)) {"
                    "if (x_t <= 0.0) {"
                    "v = -1;"
                    "}"
                    "}"
                    "if (bool(isRadiusIncreasing)) {"
                    "if (bool(isNativelyFocal)) {"
                    "t = x_t;"
                    "} else {"
                    "t = x_t + fx;"
                    "}"
                    "} else {"
                    "if (bool(isNativelyFocal)) {"
                    "t = -x_t;"
                    "} else {"
                    "t = -x_t + fx;"
                    "}"
                    "}"
                    "if (bool(isSwapped)) {"
                    "t = 1 - t;"
                    "}"
                    "return half4(half(t), v, 0, 0);"
                    "}");

            const SkConicalGradient::FocalData& focalData = shader->getFocalData();
            bool isRadiusIncreasing = false;
            float invR1 = 1.0f;
            skia_rs_ganesh_glsl_conical_focal_derived(
                    focalData.fFocalX, focalData.fR1, &isRadiusIncreasing, &invR1);
            bool isFocalOnCircle = focalData.isFocalOnCircle(),
                 isWellBehaved = focalData.isWellBehaved(),
                 isSwapped = focalData.isSwapped(),
                 isNativelyFocal = focalData.isNativelyFocal();

            fp = GrSkSLFP::Make(kEffect,
                                "TwoPointConicalFocalLayout",
                                /*inputFP=*/nullptr,
                                GrSkSLFP::OptFlags::kNone,
                                "isRadiusIncreasing",
                                GrSkSLFP::Specialize<int>(isRadiusIncreasing),
                                "isFocalOnCircle",
                                GrSkSLFP::Specialize<int>(isFocalOnCircle),
                                "isWellBehaved",
                                GrSkSLFP::Specialize<int>(isWellBehaved),
                                "isSwapped",
                                GrSkSLFP::Specialize<int>(isSwapped),
                                "isNativelyFocal",
                                GrSkSLFP::Specialize<int>(isNativelyFocal),
                                "invR1",
                                invR1,
                                "fx",
                                focalData.fFocalX);
        } break;
    }
    return GrGradientShader::MakeGradientFP(
            *shader, args, mRec, std::move(fp), SkOptAddressOrNull(matrix));
}

static std::unique_ptr<GrFragmentProcessor> make_gradient_fp(const SkLinearGradient* shader,
                                                             const GrFPArgs& args,
                                                             const SkShaders::MatrixRec& mRec) {
    return GrGradientShader::MakeLinear(*shader, args, mRec);
}

static std::unique_ptr<GrFragmentProcessor> make_gradient_fp(const SkRadialGradient* shader,
                                                             const GrFPArgs& args,
                                                             const SkShaders::MatrixRec& mRec) {
    static const SkRuntimeEffect* effect =
            SkMakeRuntimeEffect(SkRuntimeEffect::MakeForShader,
                                "float4 main(float2 coord) {"
                                "return float4(length(coord), 1, 0, 0);"
                                "}");
    auto fp = GrSkSLFP::Make(
            effect, "RadialLayout", /*inputFP=*/nullptr, GrSkSLFP::OptFlags::kPreservesOpaqueInput);
    return GrGradientShader::MakeGradientFP(*shader, args, mRec, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_gradient_fp(const SkSweepGradient* shader,
                                                             const GrFPArgs& args,
                                                             const SkShaders::MatrixRec& mRec) {
    int useAtanWorkaround =
            args.fSurfaceDrawContext->caps()->shaderCaps()->fAtan2ImplementedAsAtanYOverX;
    static const SkRuntimeEffect* effect = SkMakeRuntimeEffect(
            SkRuntimeEffect::MakeForShader,
            "uniform half bias;"
            "uniform half scale;"
            "uniform int useAtanWorkaround;"
            "half4 main(float2 coord) {"
            "half angle;"
            "if (bool(useAtanWorkaround)) {"
            "angle = half(2 * atan(-coord.y, length(coord) - coord.x));"
            "} else {"
            "angle = (coord.x != 0) ? half(atan(-coord.y, -coord.x)) :"
            " sign(coord.y) * -1.5707963267949;"
            "}"
            "half t = (angle * 0.1591549430918 + 0.5 + bias) * scale;"
            "return half4(t, 1, 0, 0);"
            "}");

    auto fp = GrSkSLFP::Make(effect,
                             "SweepLayout",
                             /*inputFP=*/nullptr,
                             GrSkSLFP::OptFlags::kPreservesOpaqueInput,
                             "bias",
                             shader->tBias(),
                             "scale",
                             shader->tScale(),
                             "useAtanWorkaround",
                             GrSkSLFP::Specialize(useAtanWorkaround));
    return GrGradientShader::MakeGradientFP(*shader, args, mRec, std::move(fp));
}

static std::unique_ptr<GrFragmentProcessor> make_shader_fp(const SkGradientBaseShader* shader,
                                                           const GrFPArgs& args,
                                                           const SkShaders::MatrixRec& mRec) {
    SkASSERT(shader);

    switch (shader->asGradient()) {
#define M(type)                               \
    case SkShaderBase::GradientType::k##type: \
        return make_gradient_fp(static_cast<const Sk##type##Gradient*>(shader), args, mRec);
        SK_ALL_GRADIENTS(M)
#undef M
        case SkShaderBase::GradientType::kNone:
            SkDEBUGFAIL("Gradient shader says its type is none");
            return nullptr;
    }
    SkUNREACHABLE;
}

std::unique_ptr<GrFragmentProcessor> Make(const SkShader* shader,
                                          const GrFPArgs& args,
                                          const SkMatrix& ctm) {
    return Make(shader, args, SkShaders::MatrixRec(ctm));
}

std::unique_ptr<GrFragmentProcessor> Make(const SkShader* shader,
                                          const GrFPArgs& args,
                                          const SkShaders::MatrixRec& mRec) {
    if (!shader) {
        return nullptr;
    }
    auto base = as_SB(shader);
    switch (base->type()) {
#define M(type)                             \
    case SkShaderBase::ShaderType::k##type: \
        return make_shader_fp(static_cast<const Sk##type##Shader*>(base), args, mRec);
        SK_ALL_SHADERS(M)
#undef M
    }
    SkUNREACHABLE;
}

}  // namespace GrFragmentProcessors
