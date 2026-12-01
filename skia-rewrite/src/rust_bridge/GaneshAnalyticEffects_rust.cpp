/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/effects/GrOvalEffect.cpp
 *   - src/gpu/ganesh/effects/GrConvexPolyEffect.cpp
 *   - src/gpu/ganesh/effects/GrRRectEffect.cpp
 *   - src/gpu/ganesh/effects/GrPerlinNoise2Effect.cpp
 *
 * Delegates all analytic geometry classification, edge normalization, uniform
 * calculation, key packing, and shader codegen to safe Rust
 * (`skia-rs-ganesh-effects`).
 */

#include "src/gpu/ganesh/effects/GrConvexPolyEffect.h"
#include "src/gpu/ganesh/effects/GrOvalEffect.h"
#include "src/gpu/ganesh/effects/GrPerlinNoise2Effect.h"
#include "src/gpu/ganesh/effects/GrRRectEffect.h"

#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/effects/SkPerlinNoiseShader.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkPathEnums.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRandom.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTLazy.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/shaders/SkPerlinNoiseShaderType.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <iterator>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiOvalResult {
    bool is_circle;
    float center_x;
    float center_y;
    float rx;
    float ry;
};

struct FfiRRectDecision {
    int32_t kind;  // 0=Fail, 1=Rect, 2=Oval, 3=Circular, 4=Elliptical
    uint32_t corner_flags;
    bool squashed_radii;
    float radii[8];
};

struct FfiEllipticalRRectUniforms {
    float inner_rect[4];
    float inv_radii_sqd[4];
    size_t inv_radii_count;
    bool has_scale;
    float scale[2];
};

static void append_to_frag_builder(void* ctx, const char* data, size_t len) {
    auto* fb = static_cast<GrGLSLFPFragmentBuilder*>(ctx);
    fb->codeAppend(std::string(data, len).c_str());
}

static void append_to_sk_string(void* ctx, const char* data, size_t len) {
    auto* s = static_cast<SkString*>(ctx);
    s->append(data, len);
}

extern "C" {
void skia_rs_ganesh_effects_oval_classify(const float* rect4, FfiOvalResult* out);

int32_t skia_rs_ganesh_effects_convex_poly_build_edges(const float* seg_pts,
                                                       size_t seg_count,
                                                       bool is_ccw,
                                                       float* out_edges24);
void skia_rs_ganesh_effects_convex_poly_outset(float* edges, size_t edge_count);
uint32_t skia_rs_ganesh_effects_convex_poly_key(uint32_t edge_count, uint32_t edge_type);
void skia_rs_ganesh_effects_convex_poly_emit_code(size_t edge_count,
                                                  uint32_t edge_type,
                                                  const char* edge_array_name,
                                                  const char* input_sample,
                                                  FfiStrCallback out_cb,
                                                  void* out_ctx);

void skia_rs_ganesh_effects_rrect_classify(int32_t rrect_type,
                                           bool is_simple_circular,
                                           const float* radii8,
                                           FfiRRectDecision* out);
uint32_t skia_rs_ganesh_effects_circular_rrect_key(uint32_t corner_flags, uint32_t edge_type);
void skia_rs_ganesh_effects_circular_rrect_uniforms(const float* bounds4,
                                                    const float* radii8,
                                                    uint32_t corner_flags,
                                                    float* out_rect4,
                                                    float* out_rph2);
void skia_rs_ganesh_effects_circular_rrect_emit_code(uint32_t corner_flags,
                                                     uint32_t edge_type,
                                                     bool float_is_32_bits,
                                                     const char* rect_name,
                                                     const char* radius_plus_half_name,
                                                     const char* input_sample,
                                                     FfiStrCallback out_cb,
                                                     void* out_ctx);
bool skia_rs_ganesh_effects_elliptical_rrect_uses_scale(bool reduced_shader_mode,
                                                        bool float_is_32_bits,
                                                        float ul_x,
                                                        float ul_y,
                                                        float lr_x,
                                                        float lr_y);
void skia_rs_ganesh_effects_elliptical_rrect_uniforms(int32_t rrect_type,
                                                      const float* bounds4,
                                                      float ul_x,
                                                      float ul_y,
                                                      float lr_x,
                                                      float lr_y,
                                                      bool use_scale,
                                                      FfiEllipticalRRectUniforms* out);
void skia_rs_ganesh_effects_elliptical_rrect_emit_code(int32_t rrect_type,
                                                       uint32_t edge_type,
                                                       const char* rect_name,
                                                       const char* inv_radii_name,
                                                       const char* scale_name,
                                                       const char* input_sample,
                                                       FfiStrCallback out_cb,
                                                       void* out_ctx);

uint32_t skia_rs_ganesh_effects_perlin_noise_key(int32_t num_octaves,
                                                 int32_t noise_type,
                                                 bool stitch_tiles);
void skia_rs_ganesh_effects_perlin_noise_emit_helper(bool stitch_tiles,
                                                     bool perlin_rounding_fix,
                                                     const char* sample_x,
                                                     const char* sample_y,
                                                     const char* sample_a,
                                                     const char* sample_b,
                                                     const char* sample_c,
                                                     const char* sample_d,
                                                     FfiStrCallback out_cb,
                                                     void* out_ctx);
void skia_rs_ganesh_effects_perlin_noise_emit_main(int32_t noise_type,
                                                   int32_t num_octaves,
                                                   bool stitch_tiles,
                                                   const char* noise_func_name,
                                                   const char* sample_coord,
                                                   const char* base_freq_uni,
                                                   const char* stitch_data_uni,
                                                   FfiStrCallback out_cb,
                                                   void* out_ctx);
}  // extern "C"

}  // namespace

// ============================================================================
// 1. GrOvalEffect
// ============================================================================

GrFPResult GrOvalEffect::Make(std::unique_ptr<GrFragmentProcessor> inputFP,
                              GrClipEdgeType edgeType,
                              const SkRect& oval,
                              const GrShaderCaps& caps) {
    float rect4[4] = {oval.fLeft, oval.fTop, oval.fRight, oval.fBottom};
    FfiOvalResult res{};
    skia_rs_ganesh_effects_oval_classify(rect4, &res);
    if (res.is_circle) {
        return GrFragmentProcessor::Circle(
                std::move(inputFP), edgeType, SkPoint::Make(res.center_x, res.center_y), res.rx);
    }
    return GrFragmentProcessor::Ellipse(std::move(inputFP),
                                        edgeType,
                                        SkPoint::Make(res.center_x, res.center_y),
                                        SkPoint::Make(res.rx, res.ry),
                                        caps);
}

// ============================================================================
// 2. GrConvexPolyEffect
// ============================================================================

GrFPResult GrConvexPolyEffect::Make(std::unique_ptr<GrFragmentProcessor> inputFP,
                                    GrClipEdgeType type,
                                    const SkPath& path) {
    if (path.getSegmentMasks() != SkPath::kLine_SegmentMask || !path.isConvex()) {
        return GrFPFailure(std::move(inputFP));
    }

    SkPathFirstDirection dir = SkPathPriv::ComputeFirstDirection(path);
    if (dir == SkPathFirstDirection::kUnknown) {
        if (GrClipEdgeTypeIsInverseFill(type)) {
            return GrFPSuccess(
                    GrFragmentProcessor::ModulateRGBA(std::move(inputFP), SK_PMColor4fWHITE));
        }
        return GrFPSuccess(
                GrFragmentProcessor::ModulateRGBA(std::move(inputFP), SK_PMColor4fTRANSPARENT));
    }

    std::vector<float> segPts;
    segPts.reserve(kMaxEdges * 4);
    SkPath::Iter iter(path, true);
    while (auto rec = iter.next()) {
        switch (rec->fVerb) {
            case SkPathVerb::kMove:
            case SkPathVerb::kClose:
                break;
            case SkPathVerb::kLine: {
                SkSpan<const SkPoint> pts = rec->fPoints;
                segPts.push_back(pts[0].fX);
                segPts.push_back(pts[0].fY);
                segPts.push_back(pts[1].fX);
                segPts.push_back(pts[1].fY);
                break;
            }
            default:
                return GrFPFailure(std::move(inputFP));
        }
    }

    std::array<SkScalar, 3 * kMaxEdges> edges{};
    int32_t n = skia_rs_ganesh_effects_convex_poly_build_edges(
            segPts.data(),
            segPts.size() / 4,
            dir == SkPathFirstDirection::kCCW,
            edges.data());
    if (n < 0) {
        return GrFPFailure(std::move(inputFP));
    }

    if (path.isInverseFillType()) {
        type = GrInvertClipEdgeType(type);
    }
    return GrConvexPolyEffect::Make(std::move(inputFP), type, n, edges.data());
}

GrConvexPolyEffect::~GrConvexPolyEffect() {}

void GrConvexPolyEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    static_assert(kGrClipEdgeTypeCnt <= 8);
    b->add32(skia_rs_ganesh_effects_convex_poly_key(
            static_cast<uint32_t>(fEdgeCount), static_cast<uint32_t>(fEdgeType)));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrConvexPolyEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            const GrConvexPolyEffect& cpe = args.fFp.cast<GrConvexPolyEffect>();
            const char* edgeArrayName;
            fEdgeUniform = args.fUniformHandler->addUniformArray(&cpe,
                                                                 kFragment_GrShaderFlag,
                                                                 SkSLType::kHalf3,
                                                                 "edgeArray",
                                                                 cpe.fEdgeCount,
                                                                 &edgeArrayName);
            SkString inputSample = this->invokeChild(/*childIndex=*/0, args);
            skia_rs_ganesh_effects_convex_poly_emit_code(
                    static_cast<size_t>(cpe.fEdgeCount),
                    static_cast<uint32_t>(cpe.fEdgeType),
                    edgeArrayName,
                    inputSample.c_str(),
                    append_to_frag_builder,
                    args.fFragBuilder);
        }

    private:
        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& fp) override {
            const GrConvexPolyEffect& cpe = fp.cast<GrConvexPolyEffect>();
            size_t n = 3 * cpe.fEdgeCount;
            if (!std::equal(fPrevEdges.begin(), fPrevEdges.begin() + n, cpe.fEdges.begin())) {
                pdman.set3fv(fEdgeUniform, cpe.fEdgeCount, cpe.fEdges.data());
                std::copy_n(cpe.fEdges.begin(), n, fPrevEdges.begin());
            }
        }

        GrGLSLProgramDataManager::UniformHandle fEdgeUniform;
        std::array<float, 3 * GrConvexPolyEffect::kMaxEdges> fPrevEdges = {SK_FloatNaN};
    };

    return std::make_unique<Impl>();
}

GrConvexPolyEffect::GrConvexPolyEffect(std::unique_ptr<GrFragmentProcessor> inputFP,
                                       GrClipEdgeType edgeType,
                                       int n,
                                       const float edges[])
        : INHERITED(kGrConvexPolyEffect_ClassID,
                    ProcessorOptimizationFlags(inputFP.get()) &
                            kCompatibleWithCoverageAsAlpha_OptimizationFlag)
        , fEdgeType(edgeType)
        , fEdgeCount(n) {
    SkASSERT(n <= kMaxEdges);
    std::copy_n(edges, 3 * n, fEdges.begin());
    skia_rs_ganesh_effects_convex_poly_outset(fEdges.data(), static_cast<size_t>(n));
    this->registerChild(std::move(inputFP));
}

GrConvexPolyEffect::GrConvexPolyEffect(const GrConvexPolyEffect& that)
        : INHERITED(that), fEdgeType(that.fEdgeType), fEdgeCount(that.fEdgeCount) {
    std::copy_n(that.fEdges.begin(), 3 * that.fEdgeCount, fEdges.begin());
}

std::unique_ptr<GrFragmentProcessor> GrConvexPolyEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new GrConvexPolyEffect(*this));
}

bool GrConvexPolyEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const GrConvexPolyEffect& cpe = other.cast<GrConvexPolyEffect>();
    int n = 3 * cpe.fEdgeCount;
    return cpe.fEdgeType == fEdgeType && cpe.fEdgeCount == fEdgeCount &&
           std::equal(cpe.fEdges.begin(), cpe.fEdges.begin() + n, fEdges.begin());
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(GrConvexPolyEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> GrConvexPolyEffect::TestCreate(GrProcessorTestData* d) {
    int count = d->fRandom->nextULessThan(kMaxEdges) + 1;
    std::array<SkScalar, kMaxEdges * 3> edges;
    for (int i = 0; i < 3 * count; ++i) {
        edges[i] = d->fRandom->nextSScalar1();
    }
    bool success;
    std::unique_ptr<GrFragmentProcessor> fp = d->inputFP();
    do {
        GrClipEdgeType edgeType =
                static_cast<GrClipEdgeType>(d->fRandom->nextULessThan(kGrClipEdgeTypeCnt));
        std::tie(success, fp) =
                GrConvexPolyEffect::Make(std::move(fp), edgeType, count, edges.data());
    } while (!success);
    return fp;
}
#endif

// ============================================================================
// 3. GrRRectEffect
// ============================================================================

static constexpr SkScalar kRadiusMin = SK_ScalarHalf;

namespace {

class CircularRRectEffect : public GrFragmentProcessor {
public:
    static GrFPResult Make(std::unique_ptr<GrFragmentProcessor>,
                           GrClipEdgeType,
                           uint32_t circularCornerFlags,
                           const SkRRect&);

    ~CircularRRectEffect() override {}
    const char* name() const override { return "CircularRRect"; }
    std::unique_ptr<GrFragmentProcessor> clone() const override;

private:
    class Impl;

    CircularRRectEffect(std::unique_ptr<GrFragmentProcessor> inputFP,
                        GrClipEdgeType,
                        uint32_t circularCornerFlags,
                        const SkRRect&);
    CircularRRectEffect(const CircularRRectEffect& that);

    std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override;
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    bool onIsEqual(const GrFragmentProcessor& other) const override;

    SkRRect fRRect;
    GrClipEdgeType fEdgeType;
    uint32_t fCircularCornerFlags;

    GR_DECLARE_FRAGMENT_PROCESSOR_TEST
    using INHERITED = GrFragmentProcessor;
};

}  // anonymous namespace

GrFPResult CircularRRectEffect::Make(std::unique_ptr<GrFragmentProcessor> inputFP,
                                     GrClipEdgeType edgeType,
                                     uint32_t circularCornerFlags,
                                     const SkRRect& rrect) {
    if (GrClipEdgeType::kFillAA != edgeType && GrClipEdgeType::kInverseFillAA != edgeType) {
        return GrFPFailure(std::move(inputFP));
    }
    return GrFPSuccess(std::unique_ptr<GrFragmentProcessor>(
            new CircularRRectEffect(std::move(inputFP), edgeType, circularCornerFlags, rrect)));
}

CircularRRectEffect::CircularRRectEffect(std::unique_ptr<GrFragmentProcessor> inputFP,
                                         GrClipEdgeType edgeType,
                                         uint32_t circularCornerFlags,
                                         const SkRRect& rrect)
        : INHERITED(kCircularRRectEffect_ClassID,
                    ProcessorOptimizationFlags(inputFP.get()) &
                            kCompatibleWithCoverageAsAlpha_OptimizationFlag)
        , fRRect(rrect)
        , fEdgeType(edgeType)
        , fCircularCornerFlags(circularCornerFlags) {
    this->registerChild(std::move(inputFP));
}

CircularRRectEffect::CircularRRectEffect(const CircularRRectEffect& that)
        : INHERITED(that)
        , fRRect(that.fRRect)
        , fEdgeType(that.fEdgeType)
        , fCircularCornerFlags(that.fCircularCornerFlags) {}

std::unique_ptr<GrFragmentProcessor> CircularRRectEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new CircularRRectEffect(*this));
}

bool CircularRRectEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const CircularRRectEffect& crre = other.cast<CircularRRectEffect>();
    return fEdgeType == crre.fEdgeType && fRRect == crre.fRRect;
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(CircularRRectEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> CircularRRectEffect::TestCreate(GrProcessorTestData* d) {
    SkScalar w = d->fRandom->nextRangeScalar(20.f, 1000.f);
    SkScalar h = d->fRandom->nextRangeScalar(20.f, 1000.f);
    SkScalar r = d->fRandom->nextRangeF(kRadiusMin, 9.f);
    SkRRect rrect;
    rrect.setRectXY(SkRect::MakeWH(w, h), r, r);
    std::unique_ptr<GrFragmentProcessor> fp = d->inputFP();
    bool success;
    do {
        GrClipEdgeType et = (GrClipEdgeType)d->fRandom->nextULessThan(kGrClipEdgeTypeCnt);
        std::tie(success, fp) =
                GrRRectEffect::Make(std::move(fp), et, rrect, *d->caps()->shaderCaps());
    } while (!success);
    return fp;
}
#endif

class CircularRRectEffect::Impl : public ProgramImpl {
public:
    void emitCode(EmitArgs& args) override {
        const CircularRRectEffect& crre = args.fFp.cast<CircularRRectEffect>();
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
        const char* rectName;
        const char* radiusPlusHalfName;
        fInnerRectUniform = uniformHandler->addUniform(
                &crre, kFragment_GrShaderFlag, SkSLType::kFloat4, "innerRect", &rectName);
        fRadiusPlusHalfUniform = uniformHandler->addUniform(
                &crre, kFragment_GrShaderFlag, SkSLType::kHalf2, "radiusPlusHalf",
                &radiusPlusHalfName);
        SkString inputSample = this->invokeChild(/*childIndex=*/0, args);
        skia_rs_ganesh_effects_circular_rrect_emit_code(
                crre.fCircularCornerFlags,
                static_cast<uint32_t>(crre.fEdgeType),
                args.fShaderCaps->fFloatIs32Bits,
                rectName,
                radiusPlusHalfName,
                inputSample.c_str(),
                append_to_frag_builder,
                args.fFragBuilder);
    }

private:
    void onSetData(const GrGLSLProgramDataManager& pdman,
                   const GrFragmentProcessor& processor) override {
        const CircularRRectEffect& crre = processor.cast<CircularRRectEffect>();
        const SkRRect& rrect = crre.fRRect;
        if (rrect != fPrevRRect) {
            SkRect b = rrect.getBounds();
            float bounds4[4] = {b.fLeft, b.fTop, b.fRight, b.fBottom};
            float radii8[8];
            for (int c = 0; c < 4; ++c) {
                SkVector rv = rrect.radii(static_cast<SkRRect::Corner>(c));
                radii8[c * 2] = rv.fX;
                radii8[c * 2 + 1] = rv.fY;
            }
            float outRect[4], outRph[2];
            skia_rs_ganesh_effects_circular_rrect_uniforms(
                    bounds4, radii8, crre.fCircularCornerFlags, outRect, outRph);
            pdman.set4f(fInnerRectUniform, outRect[0], outRect[1], outRect[2], outRect[3]);
            pdman.set2f(fRadiusPlusHalfUniform, outRph[0], outRph[1]);
            fPrevRRect = rrect;
        }
    }

    GrGLSLProgramDataManager::UniformHandle fInnerRectUniform;
    GrGLSLProgramDataManager::UniformHandle fRadiusPlusHalfUniform;
    SkRRect fPrevRRect;
};

void CircularRRectEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    static_assert(kGrClipEdgeTypeCnt <= 8);
    b->add32(skia_rs_ganesh_effects_circular_rrect_key(
            fCircularCornerFlags, static_cast<uint32_t>(fEdgeType)));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> CircularRRectEffect::onMakeProgramImpl() const {
    return std::make_unique<Impl>();
}

namespace {

class EllipticalRRectEffect : public GrFragmentProcessor {
public:
    static GrFPResult Make(std::unique_ptr<GrFragmentProcessor>, GrClipEdgeType, const SkRRect&);

    ~EllipticalRRectEffect() override {}
    const char* name() const override { return "EllipticalRRect"; }
    std::unique_ptr<GrFragmentProcessor> clone() const override;

private:
    class Impl;

    EllipticalRRectEffect(std::unique_ptr<GrFragmentProcessor>, GrClipEdgeType, const SkRRect&);
    EllipticalRRectEffect(const EllipticalRRectEffect& that);

    std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override;
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    bool onIsEqual(const GrFragmentProcessor& other) const override;

    SkRRect fRRect;
    GrClipEdgeType fEdgeType;

    GR_DECLARE_FRAGMENT_PROCESSOR_TEST
    using INHERITED = GrFragmentProcessor;
};

GrFPResult EllipticalRRectEffect::Make(std::unique_ptr<GrFragmentProcessor> inputFP,
                                       GrClipEdgeType edgeType,
                                       const SkRRect& rrect) {
    if (GrClipEdgeType::kFillAA != edgeType && GrClipEdgeType::kInverseFillAA != edgeType) {
        return GrFPFailure(std::move(inputFP));
    }
    return GrFPSuccess(std::unique_ptr<GrFragmentProcessor>(
            new EllipticalRRectEffect(std::move(inputFP), edgeType, rrect)));
}

EllipticalRRectEffect::EllipticalRRectEffect(std::unique_ptr<GrFragmentProcessor> inputFP,
                                             GrClipEdgeType edgeType,
                                             const SkRRect& rrect)
        : INHERITED(kEllipticalRRectEffect_ClassID,
                    ProcessorOptimizationFlags(inputFP.get()) &
                            kCompatibleWithCoverageAsAlpha_OptimizationFlag)
        , fRRect(rrect)
        , fEdgeType(edgeType) {
    this->registerChild(std::move(inputFP));
}

EllipticalRRectEffect::EllipticalRRectEffect(const EllipticalRRectEffect& that)
        : INHERITED(that), fRRect(that.fRRect), fEdgeType(that.fEdgeType) {}

std::unique_ptr<GrFragmentProcessor> EllipticalRRectEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new EllipticalRRectEffect(*this));
}

bool EllipticalRRectEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const EllipticalRRectEffect& erre = other.cast<EllipticalRRectEffect>();
    return fEdgeType == erre.fEdgeType && fRRect == erre.fRRect;
}

}  // anonymous namespace

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(EllipticalRRectEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> EllipticalRRectEffect::TestCreate(GrProcessorTestData* d) {
    SkScalar w = d->fRandom->nextRangeScalar(20.f, 1000.f);
    SkScalar h = d->fRandom->nextRangeScalar(20.f, 1000.f);
    SkVector r[4];
    r[SkRRect::kUpperLeft_Corner].fX = d->fRandom->nextRangeF(kRadiusMin, 9.f);
    do {
        r[SkRRect::kUpperLeft_Corner].fY = d->fRandom->nextRangeF(kRadiusMin, 9.f);
    } while (r[SkRRect::kUpperLeft_Corner].fY == r[SkRRect::kUpperLeft_Corner].fX);

    SkRRect rrect;
    if (d->fRandom->nextBool()) {
        r[SkRRect::kLowerRight_Corner].fX = d->fRandom->nextRangeF(kRadiusMin, 9.f);
        r[SkRRect::kLowerRight_Corner].fY = d->fRandom->nextRangeF(kRadiusMin, 9.f);
        r[SkRRect::kUpperRight_Corner].fX = r[SkRRect::kLowerRight_Corner].fX;
        r[SkRRect::kUpperRight_Corner].fY = r[SkRRect::kUpperLeft_Corner].fY;
        r[SkRRect::kLowerLeft_Corner].fX = r[SkRRect::kUpperLeft_Corner].fX;
        r[SkRRect::kLowerLeft_Corner].fY = r[SkRRect::kLowerRight_Corner].fY;
        rrect.setRectRadii(SkRect::MakeWH(w, h), r);
    } else {
        rrect.setRectXY(SkRect::MakeWH(w, h),
                        r[SkRRect::kUpperLeft_Corner].fX,
                        r[SkRRect::kUpperLeft_Corner].fY);
    }
    std::unique_ptr<GrFragmentProcessor> fp = d->inputFP();
    bool success;
    do {
        GrClipEdgeType et = (GrClipEdgeType)d->fRandom->nextULessThan(kGrClipEdgeTypeCnt);
        std::tie(success, fp) =
                GrRRectEffect::Make(std::move(fp), et, rrect, *d->caps()->shaderCaps());
    } while (!success);
    return fp;
}
#endif

static bool elliptical_effect_uses_scale(const GrShaderCaps& caps, const SkRRect& rrect) {
    const SkVector& r0 = rrect.radii(SkRRect::kUpperLeft_Corner);
    const SkVector& r1 = rrect.radii(SkRRect::kLowerRight_Corner);
    return skia_rs_ganesh_effects_elliptical_rrect_uses_scale(
            caps.fReducedShaderMode, caps.fFloatIs32Bits, r0.fX, r0.fY, r1.fX, r1.fY);
}

class EllipticalRRectEffect::Impl : public ProgramImpl {
public:
    void emitCode(EmitArgs& args) override {
        const EllipticalRRectEffect& erre = args.fFp.cast<EllipticalRRectEffect>();
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
        const char* rectName;
        fInnerRectUniform = uniformHandler->addUniform(
                &erre, kFragment_GrShaderFlag, SkSLType::kFloat4, "innerRect", &rectName);

        const char* scaleName = nullptr;
        if (elliptical_effect_uses_scale(*args.fShaderCaps, erre.fRRect)) {
            fScaleUniform = uniformHandler->addUniform(
                    &erre, kFragment_GrShaderFlag, SkSLType::kHalf2, "scale", &scaleName);
        }

        const char* invRadiiName = nullptr;
        switch (erre.fRRect.getType()) {
            case SkRRect::kSimple_Type:
                fInvRadiiSqdUniform = uniformHandler->addUniform(
                        &erre, kFragment_GrShaderFlag, SkSLType::kFloat2, "invRadiiXY",
                        &invRadiiName);
                break;
            case SkRRect::kNinePatch_Type:
                fInvRadiiSqdUniform = uniformHandler->addUniform(
                        &erre, kFragment_GrShaderFlag, SkSLType::kFloat4, "invRadiiLTRB",
                        &invRadiiName);
                break;
            default:
                SK_ABORT("RRect should always be simple or nine-patch.");
        }

        SkString inputSample = this->invokeChild(/*childIndex=*/0, args);
        skia_rs_ganesh_effects_elliptical_rrect_emit_code(
                static_cast<int32_t>(erre.fRRect.getType()),
                static_cast<uint32_t>(erre.fEdgeType),
                rectName,
                invRadiiName,
                scaleName,
                inputSample.c_str(),
                append_to_frag_builder,
                args.fFragBuilder);
    }

private:
    void onSetData(const GrGLSLProgramDataManager& pdman,
                   const GrFragmentProcessor& effect) override {
        const EllipticalRRectEffect& erre = effect.cast<EllipticalRRectEffect>();
        const SkRRect& rrect = erre.fRRect;
        if (rrect != fPrevRRect) {
            SkRect b = rrect.getBounds();
            float bounds4[4] = {b.fLeft, b.fTop, b.fRight, b.fBottom};
            const SkVector& r0 = rrect.radii(SkRRect::kUpperLeft_Corner);
            const SkVector& r1 = rrect.radii(SkRRect::kLowerRight_Corner);
            FfiEllipticalRRectUniforms u{};
            skia_rs_ganesh_effects_elliptical_rrect_uniforms(
                    static_cast<int32_t>(rrect.getType()),
                    bounds4,
                    r0.fX,
                    r0.fY,
                    r1.fX,
                    r1.fY,
                    fScaleUniform.isValid(),
                    &u);
            if (u.inv_radii_count == 2) {
                pdman.set2f(fInvRadiiSqdUniform, u.inv_radii_sqd[0], u.inv_radii_sqd[1]);
            } else {
                pdman.set4f(fInvRadiiSqdUniform,
                            u.inv_radii_sqd[0],
                            u.inv_radii_sqd[1],
                            u.inv_radii_sqd[2],
                            u.inv_radii_sqd[3]);
            }
            if (u.has_scale) {
                pdman.set2f(fScaleUniform, u.scale[0], u.scale[1]);
            }
            pdman.set4f(fInnerRectUniform,
                        u.inner_rect[0],
                        u.inner_rect[1],
                        u.inner_rect[2],
                        u.inner_rect[3]);
            fPrevRRect = rrect;
        }
    }

    GrGLSLProgramDataManager::UniformHandle fInnerRectUniform;
    GrGLSLProgramDataManager::UniformHandle fInvRadiiSqdUniform;
    GrGLSLProgramDataManager::UniformHandle fScaleUniform;
    SkRRect fPrevRRect;
};

void EllipticalRRectEffect::onAddToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    static_assert(kGrClipEdgeTypeCnt <= 4);
    static_assert((int)SkRRect::kLastType + 1 <= 8);
    b->addBits(2, static_cast<int>(fEdgeType), "edge_type");
    b->addBits(3, static_cast<int>(fRRect.getType()), "rrect_type");
    b->addBool(elliptical_effect_uses_scale(caps, fRRect), "scale_radii");
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> EllipticalRRectEffect::onMakeProgramImpl() const {
    return std::make_unique<Impl>();
}

GrFPResult GrRRectEffect::Make(std::unique_ptr<GrFragmentProcessor> inputFP,
                               GrClipEdgeType edgeType,
                               const SkRRect& rrect,
                               const GrShaderCaps& caps) {
    float radii8[8];
    for (int c = 0; c < 4; ++c) {
        SkVector rv = rrect.radii(static_cast<SkRRect::Corner>(c));
        radii8[c * 2] = rv.fX;
        radii8[c * 2 + 1] = rv.fY;
    }
    FfiRRectDecision dec{};
    skia_rs_ganesh_effects_rrect_classify(static_cast<int32_t>(rrect.getType()),
                                          rrect.isSimple() && SkRRectPriv::IsSimpleCircular(rrect),
                                          radii8,
                                          &dec);
    switch (dec.kind) {
        case 1: {  // Rect
            auto fp = GrFragmentProcessor::Rect(std::move(inputFP), edgeType, rrect.getBounds());
            return GrFPSuccess(std::move(fp));
        }
        case 2: {  // Oval
            return GrOvalEffect::Make(std::move(inputFP), edgeType, rrect.getBounds(), caps);
        }
        case 3: {  // Circular
            SkTCopyOnFirstWrite<SkRRect> rr(rrect);
            if (dec.squashed_radii) {
                SkVector newRadii[4] = {
                        {dec.radii[0], dec.radii[1]},
                        {dec.radii[2], dec.radii[3]},
                        {dec.radii[4], dec.radii[5]},
                        {dec.radii[6], dec.radii[7]},
                };
                rr.writable()->setRectRadii(rrect.getBounds(), newRadii);
            }
            return CircularRRectEffect::Make(std::move(inputFP), edgeType, dec.corner_flags, *rr);
        }
        case 4: {  // Elliptical
            return EllipticalRRectEffect::Make(std::move(inputFP), edgeType, rrect);
        }
        default:
            return GrFPFailure(std::move(inputFP));
    }
}

// ============================================================================
// 4. GrPerlinNoise2Effect
// ============================================================================

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(GrPerlinNoise2Effect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> GrPerlinNoise2Effect::TestCreate(GrProcessorTestData* d) {
    int numOctaves = d->fRandom->nextRangeU(2, 10);
    bool stitchTiles = d->fRandom->nextBool();
    SkScalar seed = SkIntToScalar(d->fRandom->nextU());
    SkISize tileSize;
    tileSize.fWidth = d->fRandom->nextRangeU(4, 4096);
    tileSize.fHeight = d->fRandom->nextRangeU(4, 4096);
    SkScalar baseFrequencyX = d->fRandom->nextRangeScalar(0.01f, 0.99f);
    SkScalar baseFrequencyY = d->fRandom->nextRangeScalar(0.01f, 0.99f);

    sk_sp<SkShader> shader(d->fRandom->nextBool()
                                   ? SkShaders::MakeFractalNoise(baseFrequencyX,
                                                                 baseFrequencyY,
                                                                 numOctaves,
                                                                 seed,
                                                                 stitchTiles ? &tileSize : nullptr)
                                   : SkShaders::MakeTurbulence(baseFrequencyX,
                                                               baseFrequencyY,
                                                               numOctaves,
                                                               seed,
                                                               stitchTiles ? &tileSize : nullptr));

    GrTest::TestAsFPArgs asFPArgs(d);
    return GrFragmentProcessors::Make(
            shader.get(), asFPArgs.args(), GrTest::TestMatrix(d->fRandom));
}
#endif

SkString GrPerlinNoise2Effect::Impl::emitHelper(EmitArgs& args) {
    const GrPerlinNoise2Effect& pne = args.fFp.cast<GrPerlinNoise2Effect>();
    GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

    const GrShaderVar gPerlinNoiseArgs[] = {{"chanCoord", SkSLType::kHalf},
                                            {"noiseVec ", SkSLType::kHalf2}};
    const GrShaderVar gPerlinNoiseStitchArgs[] = {{"chanCoord", SkSLType::kHalf},
                                                  {"noiseVec", SkSLType::kHalf2},
                                                  {"stitchData", SkSLType::kHalf2}};

    SkString sampleX = this->invokeChild(0, "half4(1)", args, "half2(floorVal.x + 0.5, 0.5)");
    SkString sampleY = this->invokeChild(0, "half4(1)", args, "half2(floorVal.z + 0.5, 0.5)");
    SkString sampleA = this->invokeChild(1, "half4(1)", args, "half2(bcoords.x, chanCoord)");
    SkString sampleB = this->invokeChild(1, "half4(1)", args, "half2(bcoords.y, chanCoord)");
    SkString sampleC = this->invokeChild(1, "half4(1)", args, "half2(bcoords.w, chanCoord)");
    SkString sampleD = this->invokeChild(1, "half4(1)", args, "half2(bcoords.z, chanCoord)");

    SkString noiseCode;
    skia_rs_ganesh_effects_perlin_noise_emit_helper(
            pne.stitchTiles(),
            args.fShaderCaps->fPerlinNoiseRoundingFix,
            sampleX.c_str(),
            sampleY.c_str(),
            sampleA.c_str(),
            sampleB.c_str(),
            sampleC.c_str(),
            sampleD.c_str(),
            append_to_sk_string,
            &noiseCode);

    SkString noiseFuncName = fragBuilder->getMangledFunctionName("noiseFuncName");
    if (pne.stitchTiles()) {
        fragBuilder->emitFunction(SkSLType::kHalf,
                                  noiseFuncName.c_str(),
                                  {gPerlinNoiseStitchArgs, std::size(gPerlinNoiseStitchArgs)},
                                  noiseCode.c_str());
    } else {
        fragBuilder->emitFunction(SkSLType::kHalf,
                                  noiseFuncName.c_str(),
                                  {gPerlinNoiseArgs, std::size(gPerlinNoiseArgs)},
                                  noiseCode.c_str());
    }
    return noiseFuncName;
}

void GrPerlinNoise2Effect::Impl::emitCode(EmitArgs& args) {
    SkString noiseFuncName = this->emitHelper(args);
    const GrPerlinNoise2Effect& pne = args.fFp.cast<GrPerlinNoise2Effect>();
    GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

    fBaseFrequencyUni = uniformHandler->addUniform(
            &pne, kFragment_GrShaderFlag, SkSLType::kHalf2, "baseFrequency");
    const char* baseFrequencyUni = uniformHandler->getUniformCStr(fBaseFrequencyUni);

    const char* stitchDataUni = nullptr;
    if (pne.stitchTiles()) {
        fStitchDataUni = uniformHandler->addUniform(
                &pne, kFragment_GrShaderFlag, SkSLType::kHalf2, "stitchData");
        stitchDataUni = uniformHandler->getUniformCStr(fStitchDataUni);
    }

    skia_rs_ganesh_effects_perlin_noise_emit_main(
            static_cast<int32_t>(pne.type()),
            pne.numOctaves(),
            pne.stitchTiles(),
            noiseFuncName.c_str(),
            args.fSampleCoord,
            baseFrequencyUni,
            stitchDataUni,
            append_to_frag_builder,
            args.fFragBuilder);
}

void GrPerlinNoise2Effect::Impl::onSetData(const GrGLSLProgramDataManager& pdman,
                                           const GrFragmentProcessor& processor) {
    const GrPerlinNoise2Effect& turbulence = processor.cast<GrPerlinNoise2Effect>();
    const SkVector& baseFrequency = turbulence.baseFrequency();
    pdman.set2f(fBaseFrequencyUni, baseFrequency.fX, baseFrequency.fY);

    if (turbulence.stitchTiles()) {
        const SkPerlinNoiseShader::StitchData& stitchData = turbulence.stitchData();
        pdman.set2f(fStitchDataUni,
                    SkIntToScalar(stitchData.fWidth),
                    SkIntToScalar(stitchData.fHeight));
    }
}

void GrPerlinNoise2Effect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_perlin_noise_key(
            fNumOctaves, static_cast<int32_t>(fType), fStitchTiles));
}
