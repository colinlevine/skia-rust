/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/tessellate/GrTessellationShader.cpp
 *   - src/gpu/ganesh/tessellate/GrPathTessellationShader.cpp
 *   - src/gpu/ganesh/tessellate/GrStrokeTessellationShader.cpp
 *   - src/gpu/ganesh/tessellate/PathTessellator.cpp
 *   - src/gpu/ganesh/tessellate/StrokeTessellator.cpp
 *
 * Delegates all patch vertex generation (curves, wedges, strokes, Wang's
 * formula chop/segment planning, midpoint contour parsing, stroke iteration,
 * convex-180 chopping) and SkSL shader code/key/uniform generation to safe
 * Rust (`skia-rs-ganesh-geom`).
 */

#include "src/gpu/ganesh/tessellate/GrPathTessellationShader.h"
#include "src/gpu/ganesh/tessellate/GrStrokeTessellationShader.h"
#include "src/gpu/ganesh/tessellate/GrTessellationShader.h"
#include "src/gpu/ganesh/tessellate/PathTessellator.h"
#include "src/gpu/ganesh/tessellate/StrokeTessellator.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkString.h"
#include "include/private/SkAssert.h"
#include "include/private/SkMacros.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDstProxyView.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrVertexChunkArray.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/tessellate/FixedCountBufferUtils.h"
#include "src/gpu/tessellate/Tessellation.h"

#include <algorithm>
#include <cstdint>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct FfiPreparedPatches;
struct FfiMiddleOutSkSL;
struct FfiOwnedCString;

struct FfiColor4f {
    float r;
    float g;
    float b;
    float a;
};

struct FfiPathDrawItem {
    float path_matrix9[9];
    const uint8_t* verbs;
    size_t verb_cnt;
    const SkPoint* points;
    size_t point_cnt;
    const float* weights;
    size_t weight_cnt;
    FfiColor4f color;
};

struct FfiPathStrokeItem {
    const uint8_t* verbs;
    size_t verb_cnt;
    const SkPoint* points;
    size_t point_cnt;
    const float* weights;
    size_t weight_cnt;
    float stroke_width;
    float miter_limit;
    int32_t cap;
    int32_t join;
    bool is_hairline;
    FfiColor4f color;
};

struct FfiStrokeShaderUniformData {
    float max_scale;
    float num_radial_segments_per_radian;
    float join_type;
    float stroke_radius;
};

struct FfiTriangle {
    SkPoint pts[3];
};

} // namespace

extern "C" {

// Patch generation
FfiPreparedPatches* skia_rs_ganesh_prepare_curve_patches(
        uint32_t attribs,
        const float* shader_matrix9,
        const FfiTriangle* extra_triangles,
        size_t extra_tri_cnt,
        const FfiPathDrawItem* items,
        size_t item_cnt,
        int32_t total_combined_verb_cnt);

FfiPreparedPatches* skia_rs_ganesh_prepare_wedge_patches(
        uint32_t attribs,
        const float* shader_matrix9,
        const FfiPathDrawItem* items,
        size_t item_cnt,
        int32_t total_combined_verb_cnt);

FfiPreparedPatches* skia_rs_ganesh_prepare_stroke_patches(
        uint32_t attribs,
        const float* shader_matrix9,
        const FfiPathStrokeItem* items,
        size_t item_cnt,
        int32_t total_combined_verb_cnt,
        bool vertex_id_support);

const uint8_t* skia_rs_ganesh_patches_data(const FfiPreparedPatches* p, size_t* out_byte_len);
size_t skia_rs_ganesh_patches_count(const FfiPreparedPatches* p);
size_t skia_rs_ganesh_patches_stride(const FfiPreparedPatches* p);
int32_t skia_rs_ganesh_patches_max_vertex_count(const FfiPreparedPatches* p);
void skia_rs_ganesh_patches_free(FfiPreparedPatches* p);

// Shaders & SkSL
const char* skia_rs_ganesh_wangs_formula_sksl();
const char* skia_rs_ganesh_eval_rational_cubic_sksl();
const char* skia_rs_ganesh_simple_triangle_vertex_sksl();
uint32_t skia_rs_ganesh_middle_out_shader_key(uint32_t attribs);

FfiMiddleOutSkSL* skia_rs_ganesh_build_middle_out_vertex_sksl(uint32_t attribs,
                                                              bool bit_manipulation_support);
const char* skia_rs_ganesh_middle_out_sksl_curve_type_fns(const FfiMiddleOutSkSL* s);
const char* skia_rs_ganesh_middle_out_sksl_ldexp_fn(const FfiMiddleOutSkSL* s);
const char* skia_rs_ganesh_middle_out_sksl_body(const FfiMiddleOutSkSL* s);
void skia_rs_ganesh_middle_out_sksl_free(FfiMiddleOutSkSL* s);

uint32_t skia_rs_ganesh_stroke_shader_key(uint32_t patch_attribs, int32_t join, bool is_hairline);
FfiStrokeShaderUniformData skia_rs_ganesh_stroke_shader_uniforms(
        const float* view_matrix9, float stroke_width, int32_t join, float miter_limit,
        bool is_hairline, bool has_dynamic_stroke);
const char* skia_rs_ganesh_stroke_helper_fn_sksl(uint32_t id);
FfiOwnedCString* skia_rs_ganesh_build_stroke_vertex_body_sksl(
        int32_t join, bool is_hairline, bool has_dynamic_stroke, bool vertex_id_support);
const char* skia_rs_ganesh_owned_cstr_ptr(const FfiOwnedCString* s);
void skia_rs_ganesh_owned_cstr_free(FfiOwnedCString* s);

} // extern "C"

// ============================================================================
// 1. GrTessellationShader
// ============================================================================

const GrPipeline* GrTessellationShader::MakePipeline(const ProgramArgs& args,
                                                     GrAAType aaType,
                                                     GrAppliedClip&& appliedClip,
                                                     GrProcessorSet&& processors) {
    GrPipeline::InitArgs pipelineArgs;
    pipelineArgs.fCaps = args.fCaps;
    pipelineArgs.fDstProxyView = *args.fDstProxyView;
    pipelineArgs.fWriteSwizzle = args.fWriteView.swizzle();

    return args.fArena->make<GrPipeline>(pipelineArgs,
                                         std::move(processors),
                                         std::move(appliedClip));
}

const char* GrTessellationShader::WangsFormulaSkSL() {
    return skia_rs_ganesh_wangs_formula_sksl();
}

// ============================================================================
// 2. GrPathTessellationShader
// ============================================================================

namespace {

using namespace skgpu::tess;

class SimpleTriangleShader : public GrPathTessellationShader {
public:
    SimpleTriangleShader(const SkMatrix& viewMatrix, SkPMColor4f color)
            : GrPathTessellationShader(kTessellate_SimpleTriangleShader_ClassID,
                                       GrPrimitiveType::kTriangles,
                                       viewMatrix,
                                       color,
                                       PatchAttribs::kNone) {
        constexpr static Attribute kInputPointAttrib{"inputPoint", kFloat2_GrVertexAttribType,
                                                     SkSLType::kFloat2};
        this->setVertexAttributesWithImplicitOffsets(&kInputPointAttrib, 1);
    }

private:
    const char* name() const final { return "tessellate_SimpleTriangleShader"; }
    void addToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const final {}
    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const final;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> SimpleTriangleShader::makeProgramImpl(
        const GrShaderCaps&) const {
    class Impl : public GrPathTessellationShader::Impl {
        void emitVertexCode(const GrShaderCaps&,
                            const GrPathTessellationShader&,
                            GrGLSLVertexBuilder* v,
                            GrGLSLVaryingHandler*,
                            GrGPArgs* gpArgs) override {
            v->codeAppend(skia_rs_ganesh_simple_triangle_vertex_sksl());
            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localcoord");
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "vertexpos");
        }
    };
    return std::make_unique<Impl>();
}

class MiddleOutShader : public GrPathTessellationShader {
public:
    MiddleOutShader(const GrShaderCaps& shaderCaps, const SkMatrix& viewMatrix,
                    const SkPMColor4f& color, PatchAttribs attribs)
            : GrPathTessellationShader(kTessellate_MiddleOutShader_ClassID,
                                       GrPrimitiveType::kTriangles, viewMatrix, color, attribs) {
        fInstanceAttribs.emplace_back("p01", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
        fInstanceAttribs.emplace_back("p23", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
        if (fAttribs & PatchAttribs::kFanPoint) {
            fInstanceAttribs.emplace_back("fanPointAttrib",
                                          kFloat2_GrVertexAttribType,
                                          SkSLType::kFloat2);
        }
        if (fAttribs & PatchAttribs::kColor) {
            fInstanceAttribs.emplace_back("colorAttrib",
                                          (fAttribs & PatchAttribs::kWideColorIfEnabled)
                                                  ? kFloat4_GrVertexAttribType
                                                  : kUByte4_norm_GrVertexAttribType,
                                          SkSLType::kHalf4);
        }
        if (fAttribs & PatchAttribs::kExplicitCurveType) {
            fInstanceAttribs.emplace_back("curveType", kFloat_GrVertexAttribType, SkSLType::kFloat);
        }
        this->setInstanceAttributesWithImplicitOffsets(fInstanceAttribs.data(),
                                                       fInstanceAttribs.size());
        SkASSERT(fInstanceAttribs.size() <= kMaxInstanceAttribCount);
        SkASSERT(this->instanceStride() ==
                 sizeof(SkPoint) * 4 + PatchAttribsStride(fAttribs));

        constexpr static Attribute kVertexAttrib("resolveLevel_and_idx", kFloat2_GrVertexAttribType,
                                                 SkSLType::kFloat2);
        this->setVertexAttributesWithImplicitOffsets(&kVertexAttrib, 1);
    }

private:
    const char* name() const final { return "tessellate_MiddleOutShader"; }
    void addToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const final {
        b->add32(skia_rs_ganesh_middle_out_shader_key(static_cast<uint32_t>(fAttribs)));
    }
    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const final;

    constexpr static int kMaxInstanceAttribCount = 5;
    STArray<kMaxInstanceAttribCount, Attribute> fInstanceAttribs;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> MiddleOutShader::makeProgramImpl(
        const GrShaderCaps&) const {
    class Impl : public GrPathTessellationShader::Impl {
        void emitVertexCode(const GrShaderCaps& shaderCaps,
                            const GrPathTessellationShader& shader,
                            GrGLSLVertexBuilder* v,
                            GrGLSLVaryingHandler* varyingHandler,
                            GrGPArgs* gpArgs) override {
            const MiddleOutShader& middleOutShader = shader.cast<MiddleOutShader>();
            v->defineConstant("PRECISION", skgpu::tess::kPrecision);
            v->defineConstant("MAX_FIXED_RESOLVE_LEVEL",
                              (float)skgpu::tess::kMaxResolveLevel);
            v->defineConstant("MAX_FIXED_SEGMENTS",
                              (float)(skgpu::tess::kMaxParametricSegments));
            v->insertFunction(GrTessellationShader::WangsFormulaSkSL());

            FfiMiddleOutSkSL* sksl = skia_rs_ganesh_build_middle_out_vertex_sksl(
                    static_cast<uint32_t>(middleOutShader.fAttribs),
                    shaderCaps.fBitManipulationSupport);
            v->insertFunction(skia_rs_ganesh_middle_out_sksl_curve_type_fns(sksl));
            v->insertFunction(skia_rs_ganesh_middle_out_sksl_ldexp_fn(sksl));
            v->codeAppend(skia_rs_ganesh_middle_out_sksl_body(sksl));
            skia_rs_ganesh_middle_out_sksl_free(sksl);

            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localcoord");
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "vertexpos");
            if (middleOutShader.fAttribs & PatchAttribs::kColor) {
                GrGLSLVarying colorVarying(SkSLType::kHalf4);
                varyingHandler->addVarying("color",
                                           &colorVarying,
                                           GrGLSLVaryingHandler::Interpolation::kCanBeFlat);
                v->codeAppendf("%s = colorAttrib;", colorVarying.vsOut());
                fVaryingColorName = colorVarying.fsIn();
            }
        }
    };
    return std::make_unique<Impl>();
}

} // namespace

GrPathTessellationShader* GrPathTessellationShader::Make(const GrShaderCaps& shaderCaps,
                                                         SkArenaAlloc* arena,
                                                         const SkMatrix& viewMatrix,
                                                         const SkPMColor4f& color,
                                                         PatchAttribs attribs) {
    SkASSERT(shaderCaps.fInfinitySupport != (attribs & PatchAttribs::kExplicitCurveType));
    return arena->make<MiddleOutShader>(shaderCaps, viewMatrix, color, attribs);
}

GrPathTessellationShader* GrPathTessellationShader::MakeSimpleTriangleShader(
        SkArenaAlloc* arena, const SkMatrix& viewMatrix, const SkPMColor4f& color) {
    return arena->make<SimpleTriangleShader>(viewMatrix, color);
}

const GrPipeline* GrPathTessellationShader::MakeStencilOnlyPipeline(
        const ProgramArgs& args,
        GrAAType aaType,
        const GrAppliedHardClip& hardClip,
        GrPipeline::InputFlags pipelineFlags) {
    GrPipeline::InitArgs pipelineArgs;
    pipelineArgs.fInputFlags = pipelineFlags;
    pipelineArgs.fCaps = args.fCaps;
    return args.fArena->make<GrPipeline>(pipelineArgs,
                                         GrDisableColorXPFactory::MakeXferProcessor(),
                                         hardClip);
}

const char* GrPathTessellationShader::Impl::kEvalRationalCubicFn =
        skia_rs_ganesh_eval_rational_cubic_sksl();

void GrPathTessellationShader::Impl::onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) {
    const auto& shader = args.fGeomProc.cast<GrPathTessellationShader>();
    args.fVaryingHandler->emitAttributes(shader);

    const char* affineMatrix, *translate;
    fAffineMatrixUniform = args.fUniformHandler->addUniform(nullptr, kVertex_GrShaderFlag,
                                                            SkSLType::kFloat4, "affineMatrix",
                                                            &affineMatrix);
    fTranslateUniform = args.fUniformHandler->addUniform(nullptr, kVertex_GrShaderFlag,
                                                         SkSLType::kFloat2, "translate",
                                                         &translate);
    args.fVertBuilder->codeAppendf("float2x2 AFFINE_MATRIX = float2x2(%s.xy, %s.zw);",
                                   affineMatrix, affineMatrix);
    args.fVertBuilder->codeAppendf("float2 TRANSLATE = %s;", translate);
    this->emitVertexCode(*args.fShaderCaps,
                         shader,
                         args.fVertBuilder,
                         args.fVaryingHandler,
                         gpArgs);

    if (!(shader.fAttribs & PatchAttribs::kColor)) {
        const char* color;
        fColorUniform = args.fUniformHandler->addUniform(nullptr, kFragment_GrShaderFlag,
                                                         SkSLType::kHalf4, "color", &color);
        args.fFragBuilder->codeAppendf("half4 %s = %s;", args.fOutputColor, color);
    } else {
        args.fFragBuilder->codeAppendf("half4 %s = %s;",
                                       args.fOutputColor, fVaryingColorName.c_str());
    }
    args.fFragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);
}

void GrPathTessellationShader::Impl::setData(const GrGLSLProgramDataManager& pdman,
                                             const GrShaderCaps&,
                                             const GrGeometryProcessor& geomProc) {
    const auto& shader = geomProc.cast<GrPathTessellationShader>();
    const SkMatrix& m = shader.viewMatrix();
    pdman.set4f(fAffineMatrixUniform, m.getScaleX(), m.getSkewY(), m.getSkewX(), m.getScaleY());
    pdman.set2f(fTranslateUniform, m.getTranslateX(), m.getTranslateY());

    if (!(shader.fAttribs & PatchAttribs::kColor)) {
        const SkPMColor4f& color = shader.color();
        pdman.set4f(fColorUniform, color.fR, color.fG, color.fB, color.fA);
    }
}

// ============================================================================
// 3. GrStrokeTessellationShader
// ============================================================================

GrStrokeTessellationShader::GrStrokeTessellationShader(const GrShaderCaps& shaderCaps,
                                                       PatchAttribs attribs,
                                                       const SkMatrix& viewMatrix,
                                                       const SkStrokeRec& stroke,
                                                       SkPMColor4f color)
        : GrTessellationShader(kTessellate_GrStrokeTessellationShader_ClassID,
                               GrPrimitiveType::kTriangleStrip, viewMatrix, color)
        , fPatchAttribs(attribs | PatchAttribs::kJoinControlPoint)
        , fStroke(stroke) {
    SkASSERT(shaderCaps.fInfinitySupport != (attribs & PatchAttribs::kExplicitCurveType));
    fAttribs.emplace_back("pts01Attr", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
    fAttribs.emplace_back("pts23Attr", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
    fAttribs.emplace_back("argsAttr", kFloat2_GrVertexAttribType, SkSLType::kFloat2);

    if (fPatchAttribs & PatchAttribs::kStrokeParams) {
        fAttribs.emplace_back("dynamicStrokeAttr", kFloat2_GrVertexAttribType, SkSLType::kFloat2);
    }
    if (fPatchAttribs & PatchAttribs::kColor) {
        fAttribs.emplace_back("dynamicColorAttr",
                              (fPatchAttribs & PatchAttribs::kWideColorIfEnabled)
                                      ? kFloat4_GrVertexAttribType
                                      : kUByte4_norm_GrVertexAttribType,
                              SkSLType::kHalf4);
    }
    if (fPatchAttribs & PatchAttribs::kExplicitCurveType) {
        fAttribs.emplace_back("curveTypeAttr", kFloat_GrVertexAttribType, SkSLType::kFloat);
    }

    this->setInstanceAttributesWithImplicitOffsets(fAttribs.data(), fAttribs.size());
    SkASSERT(this->instanceStride() == sizeof(SkPoint) * 4 + PatchAttribsStride(fPatchAttribs));
    if (!shaderCaps.fVertexIDSupport) {
        constexpr static Attribute kVertexAttrib("edgeID", kFloat_GrVertexAttribType,
                                                 SkSLType::kFloat);
        this->setVertexAttributesWithImplicitOffsets(&kVertexAttrib, 1);
    }
    SkASSERT(fAttribs.size() <= kMaxAttribCount);
}

class GrStrokeTessellationShader::Impl : public ProgramImpl {
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const auto& shader = args.fGeomProc.cast<GrStrokeTessellationShader>();
        SkPaint::Join joinType = shader.stroke().getJoin();
        args.fVaryingHandler->emitAttributes(shader);

        args.fVertBuilder->defineConstant("float", "PI", "3.141592653589793238");
        args.fVertBuilder->defineConstant("PRECISION", skgpu::tess::kPrecision);
        float maxEdges = args.fShaderCaps->fVertexIDSupport
                                 ? FixedCountStrokes::kMaxEdges
                                 : FixedCountStrokes::kMaxEdgesNoVertexIDs;
        args.fVertBuilder->defineConstant("NUM_TOTAL_EDGES", maxEdges);

        if (shader.hasDynamicStroke()) {
            args.fVertBuilder->insertFunction(skia_rs_ganesh_stroke_helper_fn_sksl(3));
        }
        args.fVertBuilder->insertFunction(skia_rs_ganesh_stroke_helper_fn_sksl(0));
        args.fVertBuilder->insertFunction(skia_rs_ganesh_stroke_helper_fn_sksl(1));
        args.fVertBuilder->insertFunction(skia_rs_ganesh_stroke_helper_fn_sksl(2));
        args.fVertBuilder->insertFunction(skia_rs_ganesh_stroke_helper_fn_sksl(4));
        args.fVertBuilder->insertFunction(GrTessellationShader::WangsFormulaSkSL());

        if (!shader.hasDynamicStroke()) {
            const char* tessArgsName;
            fTessControlArgsUniform = args.fUniformHandler->addUniform(
                    nullptr, kVertex_GrShaderFlag, SkSLType::kFloat3, "tessControlArgs",
                    &tessArgsName);
            args.fVertBuilder->codeAppendf(
                    "float NUM_RADIAL_SEGMENTS_PER_RADIAN = %s.x;"
                    "float JOIN_TYPE = %s.y;"
                    "float STROKE_RADIUS = %s.z;",
                    tessArgsName, tessArgsName, tessArgsName);
        } else {
            SkASSERT(!shader.stroke().isHairlineStyle());
            const char* maxScaleName;
            fTessControlArgsUniform = args.fUniformHandler->addUniform(
                    nullptr, kVertex_GrShaderFlag, SkSLType::kFloat, "maxScale",
                    &maxScaleName);
            args.fVertBuilder->codeAppendf(
                    "float STROKE_RADIUS = dynamicStrokeAttr.x;"
                    "float JOIN_TYPE = dynamicStrokeAttr.y;"
                    "float NUM_RADIAL_SEGMENTS_PER_RADIAN = num_radial_segments_per_radian("
                    "%s * STROKE_RADIUS);",
                    maxScaleName);
        }

        if (shader.hasDynamicColor()) {
            GrGLSLVarying dynamicColor{SkSLType::kHalf4};
            args.fVaryingHandler->addVarying("dynamicColor", &dynamicColor);
            args.fVertBuilder->codeAppendf("%s = dynamicColorAttr;", dynamicColor.vsOut());
            fDynamicColorName = dynamicColor.fsIn();
        }

        const char* translateName, *affineMatrixName;
        fAffineMatrixUniform = args.fUniformHandler->addUniform(nullptr, kVertex_GrShaderFlag,
                                                                SkSLType::kFloat4, "affineMatrix",
                                                                &affineMatrixName);
        fTranslateUniform = args.fUniformHandler->addUniform(nullptr, kVertex_GrShaderFlag,
                                                             SkSLType::kFloat2, "translate",
                                                             &translateName);
        args.fVertBuilder->codeAppendf("float2x2 AFFINE_MATRIX = float2x2(%s.xy, %s.zw);\n",
                                       affineMatrixName, affineMatrixName);
        args.fVertBuilder->codeAppendf("float2 TRANSLATE = %s;\n", translateName);

        if (shader.hasExplicitCurveType()) {
            args.fVertBuilder->insertFunction(SkStringPrintf(
                    "bool is_conic_curve() { return curveTypeAttr != %g; }",
                    skgpu::tess::kCubicCurveType).c_str());
        } else {
            args.fVertBuilder->insertFunction(
                    "bool is_conic_curve() { return isinf(pts23Attr.w); }");
        }

        FfiOwnedCString* body = skia_rs_ganesh_build_stroke_vertex_body_sksl(
                static_cast<int32_t>(joinType),
                shader.stroke().isHairlineStyle(),
                shader.hasDynamicStroke(),
                args.fShaderCaps->fVertexIDSupport);
        args.fVertBuilder->codeAppend(skia_rs_ganesh_owned_cstr_ptr(body));
        skia_rs_ganesh_owned_cstr_free(body);

        if (!shader.stroke().isHairlineStyle()) {
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "devCoord");
            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "strokeCoord");
        } else {
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "devCoord");
            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localCoord");
        }

        if (!shader.hasDynamicColor()) {
            const char* colorUniformName;
            fColorUniform = args.fUniformHandler->addUniform(nullptr, kFragment_GrShaderFlag,
                                                             SkSLType::kHalf4, "color",
                                                             &colorUniformName);
            args.fFragBuilder->codeAppendf("half4 %s = %s;", args.fOutputColor, colorUniformName);
        } else {
            args.fFragBuilder->codeAppendf("half4 %s = %s;", args.fOutputColor,
                                           fDynamicColorName.c_str());
        }
        args.fFragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);
    }

    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps&,
                 const GrGeometryProcessor& geomProc) final {
        const auto& shader = geomProc.cast<GrStrokeTessellationShader>();
        const auto& stroke = shader.stroke();
        const SkMatrix& m = shader.viewMatrix();
        float vm9[9];
        m.get9(vm9);

        FfiStrokeShaderUniformData u = skia_rs_ganesh_stroke_shader_uniforms(
                vm9,
                stroke.getWidth(),
                static_cast<int32_t>(stroke.getJoin()),
                stroke.getMiter(),
                stroke.isHairlineStyle(),
                shader.hasDynamicStroke());

        if (!shader.hasDynamicStroke()) {
            pdman.set3f(fTessControlArgsUniform,
                        u.num_radial_segments_per_radian,
                        u.join_type,
                        u.stroke_radius);
        } else {
            SkASSERT(!stroke.isHairlineStyle());
            pdman.set1f(fTessControlArgsUniform, u.max_scale);
        }

        pdman.set2f(fTranslateUniform, m.getTranslateX(), m.getTranslateY());
        pdman.set4f(fAffineMatrixUniform, m.getScaleX(), m.getSkewY(), m.getSkewX(),
                    m.getScaleY());

        if (!shader.hasDynamicColor()) {
            pdman.set4fv(fColorUniform, 1, shader.color().vec());
        }
    }

    GrGLSLUniformHandler::UniformHandle fTessControlArgsUniform;
    GrGLSLUniformHandler::UniformHandle fTranslateUniform;
    GrGLSLUniformHandler::UniformHandle fAffineMatrixUniform;
    GrGLSLUniformHandler::UniformHandle fColorUniform;
    SkString fDynamicColorName;
};

void GrStrokeTessellationShader::addToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_stroke_shader_key(
            static_cast<uint32_t>(fPatchAttribs),
            static_cast<int32_t>(fStroke.getJoin()),
            fStroke.isHairlineStyle()));
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrStrokeTessellationShader::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

// ============================================================================
// 4. PathCurveTessellator, PathWedgeTessellator, StrokeTessellator
// ============================================================================

namespace skgpu::ganesh {

namespace {

void upload_prepared_patches(GrMeshDrawTarget* target,
                             GrVertexChunkArray* chunks,
                             const FfiPreparedPatches* patches) {
    size_t byteLen = 0;
    const uint8_t* data = skia_rs_ganesh_patches_data(patches, &byteLen);
    size_t count = skia_rs_ganesh_patches_count(patches);
    size_t stride = skia_rs_ganesh_patches_stride(patches);
    if (!data || count == 0 || stride == 0 || byteLen < count * stride) {
        return;
    }
    GrVertexChunkBuilder builder(target, chunks, stride,
                                 std::max<int>(1, static_cast<int>(count)));
    for (size_t i = 0; i < count; ++i) {
        if (skgpu::VertexWriter vw = builder.appendVertices(1)) {
            vw << skgpu::VertexWriter::Array(data + i * stride, static_cast<int>(stride));
        }
    }
}

void collect_path_draw_items(const PathTessellator::PathDrawList& list,
                             std::vector<FfiPathDrawItem>* out) {
    for (auto [pathMatrix, path, color] : list) {
        FfiPathDrawItem item{};
        pathMatrix.get9(item.path_matrix9);
        SkSpan<const SkPathVerb> verbs = path.verbs();
        SkSpan<const SkPoint> pts = path.points();
        SkSpan<const float> weights = path.conicWeights();
        item.verbs = reinterpret_cast<const uint8_t*>(verbs.data());
        item.verb_cnt = verbs.size();
        item.points = pts.data();
        item.point_cnt = pts.size();
        item.weights = weights.data();
        item.weight_cnt = weights.size();
        item.color = {color.fR, color.fG, color.fB, color.fA};
        out->push_back(item);
    }
}

} // namespace

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFixedCountCurveVertexBufferKey);
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFixedCountCurveIndexBufferKey);

bool PathCurveTessellator::prepareWithTriangles(
        GrMeshDrawTarget* target,
        const SkMatrix& shaderMatrix,
        GrInnerFanTriangulator::BreadcrumbTriangleList* extraTriangles,
        const PathDrawList& pathDrawList,
        int totalCombinedPathVerbCnt) {
    std::vector<FfiTriangle> tris;
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
    if (extraTriangles && extraTriangles->count() > 0) {
        tris.reserve(extraTriangles->count());
        for (const auto* tri = extraTriangles->head(); tri; tri = tri->fNext) {
            tris.push_back({{tri->fPts[0], tri->fPts[1], tri->fPts[2]}});
        }
    }
#endif

    std::vector<FfiPathDrawItem> items;
    collect_path_draw_items(pathDrawList, &items);

    float sm9[9];
    shaderMatrix.get9(sm9);
    FfiPreparedPatches* patches = skia_rs_ganesh_prepare_curve_patches(
            static_cast<uint32_t>(fAttribs),
            sm9,
            tris.empty() ? nullptr : tris.data(),
            tris.size(),
            items.empty() ? nullptr : items.data(),
            items.size(),
            totalCombinedPathVerbCnt);

    upload_prepared_patches(target, &fVertexChunkArray, patches);
    fMaxVertexCount = skia_rs_ganesh_patches_max_vertex_count(patches);
    skia_rs_ganesh_patches_free(patches);

    GrResourceProvider* rp = target->resourceProvider();
    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFixedCountCurveVertexBufferKey);
    fFixedVertexBuffer = rp->findOrMakeStaticBuffer(GrGpuBufferType::kVertex,
                                                    tess::FixedCountCurves::VertexBufferSize(),
                                                    gFixedCountCurveVertexBufferKey,
                                                    tess::FixedCountCurves::WriteVertexBuffer);

    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFixedCountCurveIndexBufferKey);
    fFixedIndexBuffer = rp->findOrMakeStaticBuffer(GrGpuBufferType::kIndex,
                                                   tess::FixedCountCurves::IndexBufferSize(),
                                                   gFixedCountCurveIndexBufferKey,
                                                   tess::FixedCountCurves::WriteIndexBuffer);
    return fFixedVertexBuffer && fFixedIndexBuffer;
}

bool PathCurveTessellator::draw(GrOpFlushState* flushState) const {
    if (!fFixedVertexBuffer || !fFixedIndexBuffer) {
        return false;
    }
    for (const GrVertexChunk& chunk : fVertexChunkArray) {
        flushState->bindBuffers(fFixedIndexBuffer, chunk.fBuffer, fFixedVertexBuffer);
        if (!flushState->drawIndexedInstanced(fMaxVertexCount, 0, chunk.fCount, chunk.fBase, 0)) {
            return false;
        }
    }
    return true;
}

bool PathCurveTessellator::drawHullInstances(GrOpFlushState* flushState,
                                             sk_sp<const GrGpuBuffer> vertexBufferIfNeeded) const {
    for (const GrVertexChunk& chunk : fVertexChunkArray) {
        flushState->bindBuffers(nullptr, chunk.fBuffer, vertexBufferIfNeeded);
        if (!flushState->drawInstanced(chunk.fCount, chunk.fBase, 4, 0)) {
            return false;
        }
    }
    return true;
}

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFixedCountWedgesVertexBufferKey);
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFixedCountWedgesIndexBufferKey);

bool PathWedgeTessellator::prepare(GrMeshDrawTarget* target,
                                   const SkMatrix& shaderMatrix,
                                   const PathDrawList& pathDrawList,
                                   int totalCombinedPathVerbCnt) {
    std::vector<FfiPathDrawItem> items;
    collect_path_draw_items(pathDrawList, &items);

    float sm9[9];
    shaderMatrix.get9(sm9);
    FfiPreparedPatches* patches = skia_rs_ganesh_prepare_wedge_patches(
            static_cast<uint32_t>(fAttribs),
            sm9,
            items.empty() ? nullptr : items.data(),
            items.size(),
            totalCombinedPathVerbCnt);

    upload_prepared_patches(target, &fVertexChunkArray, patches);
    fMaxVertexCount = skia_rs_ganesh_patches_max_vertex_count(patches);
    skia_rs_ganesh_patches_free(patches);

    GrResourceProvider* rp = target->resourceProvider();
    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFixedCountWedgesVertexBufferKey);
    fFixedVertexBuffer = rp->findOrMakeStaticBuffer(GrGpuBufferType::kVertex,
                                                    tess::FixedCountWedges::VertexBufferSize(),
                                                    gFixedCountWedgesVertexBufferKey,
                                                    tess::FixedCountWedges::WriteVertexBuffer);

    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFixedCountWedgesIndexBufferKey);
    fFixedIndexBuffer = rp->findOrMakeStaticBuffer(GrGpuBufferType::kIndex,
                                                   tess::FixedCountWedges::IndexBufferSize(),
                                                   gFixedCountWedgesIndexBufferKey,
                                                   tess::FixedCountWedges::WriteIndexBuffer);
    return fFixedVertexBuffer && fFixedIndexBuffer;
}

bool PathWedgeTessellator::draw(GrOpFlushState* flushState) const {
    if (!fFixedVertexBuffer || !fFixedIndexBuffer) {
        return false;
    }
    for (const GrVertexChunk& chunk : fVertexChunkArray) {
        flushState->bindBuffers(fFixedIndexBuffer, chunk.fBuffer, fFixedVertexBuffer);
        if (!flushState->drawIndexedInstanced(fMaxVertexCount, 0, chunk.fCount, chunk.fBase, 0)) {
            return false;
        }
    }
    return true;
}

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gVertexIDFallbackBufferKey);

bool StrokeTessellator::prepare(GrMeshDrawTarget* target,
                                const SkMatrix& shaderMatrix,
                                PathStrokeList* pathStrokeList,
                                int totalCombinedStrokeVerbCnt) {
    std::vector<FfiPathStrokeItem> items;
    for (auto* ps = pathStrokeList; ps; ps = ps->fNext) {
        FfiPathStrokeItem item{};
        SkSpan<const SkPathVerb> verbs = ps->fPath.verbs();
        SkSpan<const SkPoint> pts = ps->fPath.points();
        SkSpan<const float> weights = ps->fPath.conicWeights();
        item.verbs = reinterpret_cast<const uint8_t*>(verbs.data());
        item.verb_cnt = verbs.size();
        item.points = pts.data();
        item.point_cnt = pts.size();
        item.weights = weights.data();
        item.weight_cnt = weights.size();
        item.stroke_width = ps->fStroke.getWidth();
        item.miter_limit = ps->fStroke.getMiter();
        item.cap = static_cast<int32_t>(ps->fStroke.getCap());
        item.join = static_cast<int32_t>(ps->fStroke.getJoin());
        item.is_hairline = ps->fStroke.isHairlineStyle();
        item.color = {ps->fColor.fR, ps->fColor.fG, ps->fColor.fB, ps->fColor.fA};
        items.push_back(item);
    }

    bool vertexIDSupport = target->caps().shaderCaps()->fVertexIDSupport;
    float sm9[9];
    shaderMatrix.get9(sm9);
    FfiPreparedPatches* patches = skia_rs_ganesh_prepare_stroke_patches(
            static_cast<uint32_t>(fAttribs),
            sm9,
            items.empty() ? nullptr : items.data(),
            items.size(),
            totalCombinedStrokeVerbCnt,
            vertexIDSupport);

    upload_prepared_patches(target, &fVertexChunkArray, patches);
    fVertexCount = skia_rs_ganesh_patches_max_vertex_count(patches);
    skia_rs_ganesh_patches_free(patches);

    if (!vertexIDSupport) {
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gVertexIDFallbackBufferKey);
        fVertexBufferIfNoIDSupport = target->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kVertex,
                tess::FixedCountStrokes::VertexBufferSize(),
                gVertexIDFallbackBufferKey,
                tess::FixedCountStrokes::WriteVertexBuffer);
        if (!fVertexBufferIfNoIDSupport) {
            return false;
        }
    }
    return true;
}

bool StrokeTessellator::draw(GrOpFlushState* flushState) const {
    if (fVertexChunkArray.empty() || fVertexCount <= 0) {
        return true;
    }
    if (!flushState->caps().shaderCaps()->fVertexIDSupport &&
        !fVertexBufferIfNoIDSupport) {
        return false;
    }
    for (const auto& instanceChunk : fVertexChunkArray) {
        flushState->bindBuffers(nullptr, instanceChunk.fBuffer, fVertexBufferIfNoIDSupport);
        if (!flushState->drawInstanced(
                    instanceChunk.fCount, instanceChunk.fBase, fVertexCount, 0)) {
            return false;
        }
    }
    return true;
}

} // namespace skgpu::ganesh
