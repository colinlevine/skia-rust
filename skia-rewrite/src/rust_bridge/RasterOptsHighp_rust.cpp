/*
 * Safe Rust bridge for Phase 6A module P6A.10b (skia-rs-raster-opts-highp):
 *   src/opts/SkRasterPipeline_opts.h (complete `highp` engine + SkRP bytecode VM)
 *
 * Replaces the C++ SIMD `highp` RasterPipeline dispatch table (`SkOpts::ops_highp`,
 * `SkOpts::just_return_highp`, `SkOpts::start_pipeline_highp`,
 * `SkOpts::raster_pipeline_highp_stride`) with a single FFI call into the
 * `#![forbid(unsafe_code)]` 8-wide chunked Rust `highp` + SkRP VM engine.
 */

#include "include/core/SkSpan.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkOpts.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/rust_bridge/gen/skia_rs_raster_opts_highp.h"
#include "src/shaders/SkPerlinNoiseShaderType.h"
#include "src/sksl/tracing/SkSLTraceHook.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

extern "C" {

static void raster_opts_highp_trace_line(void* hook, int32_t line_num) {
    static_cast<SkSL::TraceHook*>(hook)->line(line_num);
}

static void raster_opts_highp_trace_var(void* hook, int32_t slot, int32_t val) {
    static_cast<SkSL::TraceHook*>(hook)->var(slot, val);
}

static void raster_opts_highp_trace_enter(void* hook, int32_t fn_idx) {
    static_cast<SkSL::TraceHook*>(hook)->enter(fn_idx);
}

static void raster_opts_highp_trace_exit(void* hook, int32_t fn_idx) {
    static_cast<SkSL::TraceHook*>(hook)->exit(fn_idx);
}

static void raster_opts_highp_trace_scope(void* hook, int32_t delta) {
    static_cast<SkSL::TraceHook*>(hook)->scope(delta);
}

}  // extern "C"

namespace {

constexpr size_t kRasterOptsHighpNumOps = static_cast<size_t>(kNumRasterPipelineHighpOps);

// Compile-time ABI & ordinal parity checks between C++ SkRasterPipeline and skia-rs-raster-opts-highp.
static_assert(kRasterOptsHighpNumOps == 528,
              "SK_RASTER_PIPELINE_OPS_ALL count must match skia-rs-raster-opts-highp::NUM_HIGHP_OPS");
static_assert(static_cast<int>(SkRasterPipelineOp::move_src_dst) == 0);
static_assert(static_cast<int>(SkRasterPipelineOp::debug_a_255) == 109);
static_assert(static_cast<int>(SkRasterPipelineOp::callback) == 110);
static_assert(static_cast<int>(SkRasterPipelineOp::stack_checkpoint) == 111);
static_assert(static_cast<int>(SkRasterPipelineOp::stack_rewind) == 112);
static_assert(static_cast<int>(SkRasterPipelineOp::set_base_pointer) == 235);
static_assert(static_cast<int>(SkRasterPipelineOp::init_lane_masks) == 236);
static_assert(static_cast<int>(SkRasterPipelineOp::trace_scope) == 527);

static_assert(sizeof(SkRasterPipelineStage) == sizeof(RasterOptsHighpStage),
              "SkRasterPipelineStage size must match RasterOptsHighpStage");
static_assert(offsetof(SkRasterPipelineStage, fn) == offsetof(RasterOptsHighpStage, fn_tag),
              "SkRasterPipelineStage::fn offset must match RasterOptsHighpStage::fn_tag");
static_assert(offsetof(SkRasterPipelineStage, ctx) == offsetof(RasterOptsHighpStage, ctx),
              "SkRasterPipelineStage::ctx offset must match RasterOptsHighpStage::ctx");
static_assert(sizeof(SkOpts::StageFn) == sizeof(uintptr_t),
              "SkOpts::StageFn must be pointer-sized for tag encoding");

// Context struct layout checks against `skia-rs-ffi/src/raster_opts_highp.rs`.
static_assert(SkRasterPipelineContexts::kMaxStride == 16);
static_assert(SkRasterPipelineContexts::kMaxStride_highp == 16);
static_assert(sizeof(SkPerlinNoiseShaderType) == sizeof(int32_t));
static_assert(static_cast<int32_t>(SkPerlinNoiseShaderType::kFractalNoise) == 0);
static_assert(static_cast<int32_t>(SkPerlinNoiseShaderType::kTurbulence) == 1);

static_assert(sizeof(SkRasterPipelineContexts::MemoryCtx) == sizeof(RasterOptsHighpCMemoryCtx));
static_assert(sizeof(SkRasterPipelineContexts::GatherCtx) == sizeof(RasterOptsHighpCGatherCtx));
static_assert(sizeof(SkRasterPipelineContexts::SamplerCtx) == sizeof(RasterOptsHighpCSamplerCtx));
static_assert(sizeof(SkRasterPipelineContexts::TileCtx) == sizeof(RasterOptsHighpCTileCtx));
static_assert(sizeof(SkRasterPipelineContexts::DecalTileCtx) == sizeof(RasterOptsHighpCDecalTileCtx));
static_assert(sizeof(SkRasterPipelineContexts::PerlinNoiseCtx) == sizeof(RasterOptsHighpCPerlinNoiseCtx));
static_assert(sizeof(SkRasterPipelineContexts::MipmapCtx) == sizeof(RasterOptsHighpCMipmapCtx));
static_assert(sizeof(SkRasterPipelineContexts::CoordClampCtx) == sizeof(RasterOptsHighpCCoordClampCtx));
static_assert(sizeof(SkRasterPipelineContexts::CallbackCtx) == sizeof(RasterOptsHighpCCallbackCtx));
static_assert(sizeof(SkRasterPipelineContexts::GradientCtx) == sizeof(RasterOptsHighpCGradientCtx));
static_assert(sizeof(SkRasterPipelineContexts::EvenlySpaced2StopGradientCtx) ==
              sizeof(RasterOptsHighpCEvenlySpaced2StopGradientCtx));
static_assert(sizeof(SkRasterPipelineContexts::Conical2PtCtx) == sizeof(RasterOptsHighpCConical2PtCtx));
static_assert(sizeof(SkRasterPipelineContexts::UniformColorCtx) == sizeof(RasterOptsHighpCUniformColorCtx));
static_assert(sizeof(SkRasterPipelineContexts::EmbossCtx) == sizeof(RasterOptsHighpCEmbossCtx));
static_assert(sizeof(SkRasterPipelineContexts::TablesCtx) == sizeof(RasterOptsHighpCTablesCtx));
static_assert(sizeof(skcms_TransferFunction) == sizeof(RasterOptsHighpCTransferFunction));
static_assert(sizeof(SkRasterPipelineContexts::InitLaneMasksCtx) == sizeof(RasterOptsHighpCInitLaneMasksCtx));
static_assert(sizeof(SkRasterPipelineContexts::ConstantCtx) == sizeof(RasterOptsHighpCConstantCtx));
static_assert(sizeof(SkRasterPipelineContexts::UniformCtx) == sizeof(RasterOptsHighpCUniformCtx));
static_assert(sizeof(SkRasterPipelineContexts::BinaryOpCtx) == sizeof(RasterOptsHighpCBinaryOpCtx));
static_assert(sizeof(SkRasterPipelineContexts::TernaryOpCtx) == sizeof(RasterOptsHighpCTernaryOpCtx));
static_assert(sizeof(SkRasterPipelineContexts::MatrixMultiplyCtx) == sizeof(RasterOptsHighpCMatrixMultiplyCtx));
static_assert(sizeof(SkRasterPipelineContexts::SwizzleCtx) == sizeof(RasterOptsHighpCSwizzleCtx));
static_assert(sizeof(SkRasterPipelineContexts::ShuffleCtx) == sizeof(RasterOptsHighpCShuffleCtx));
static_assert(sizeof(SkRasterPipelineContexts::SwizzleCopyCtx) == sizeof(RasterOptsHighpCSwizzleCopyCtx));
static_assert(sizeof(SkRasterPipelineContexts::CopyIndirectCtx) == sizeof(RasterOptsHighpCCopyIndirectCtx));
static_assert(sizeof(SkRasterPipelineContexts::SwizzleCopyIndirectCtx) ==
              sizeof(RasterOptsHighpCSwizzleCopyIndirectCtx));
static_assert(sizeof(SkRasterPipelineContexts::BranchCtx) == sizeof(RasterOptsHighpCBranchCtx));
static_assert(sizeof(SkRasterPipelineContexts::BranchIfAllLanesActiveCtx) ==
              sizeof(RasterOptsHighpCBranchIfAllLanesActiveCtx));
static_assert(sizeof(SkRasterPipelineContexts::BranchIfEqualCtx) == sizeof(RasterOptsHighpCBranchIfEqualCtx));
static_assert(sizeof(SkRasterPipelineContexts::CaseOpCtx) == sizeof(RasterOptsHighpCCaseOpCtx));
static_assert(sizeof(SkRasterPipelineContexts::TraceFuncCtx) == sizeof(RasterOptsHighpCTraceFuncCtx));
static_assert(sizeof(SkRasterPipelineContexts::TraceScopeCtx) == sizeof(RasterOptsHighpCTraceScopeCtx));
static_assert(sizeof(SkRasterPipelineContexts::TraceLineCtx) == sizeof(RasterOptsHighpCTraceLineCtx));
static_assert(sizeof(SkRasterPipelineContexts::TraceVarCtx) == sizeof(RasterOptsHighpCTraceVarCtx));

static_assert(offsetof(SkRasterPipelineContexts::DecalTileCtx, mask) == 0);
static_assert(offsetof(SkRasterPipelineContexts::Conical2PtCtx, fMask) == 0);
static_assert(offsetof(SkRasterPipelineContexts::CallbackCtx, read_from) ==
              offsetof(RasterOptsHighpCCallbackCtx, read_from));
static_assert(offsetof(SkRasterPipelineContexts::PerlinNoiseCtx, latticeSelector) ==
              offsetof(RasterOptsHighpCPerlinNoiseCtx, lattice_selector));
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Winvalid-offsetof"
#endif
static_assert(offsetof(SkRasterPipelineContexts::SwizzleCopyIndirectCtx, offsets) ==
              offsetof(RasterOptsHighpCSwizzleCopyIndirectCtx, offsets));
static_assert(offsetof(SkRasterPipelineContexts::BranchIfAllLanesActiveCtx, tail) ==
              offsetof(RasterOptsHighpCBranchIfAllLanesActiveCtx, tail));
#if defined(__GNUC__) || defined(__clang__)
#pragma GCC diagnostic pop
#endif
static_assert(offsetof(SkRasterPipelineContexts::TraceVarCtx, indirectOffset) ==
              offsetof(RasterOptsHighpCTraceVarCtx, indirect_offset));

constexpr RasterOptsHighpTraceFns kRasterOptsHighpTraceFns = {
        raster_opts_highp_trace_line,
        raster_opts_highp_trace_var,
        raster_opts_highp_trace_enter,
        raster_opts_highp_trace_exit,
        raster_opts_highp_trace_scope,
};

inline SkOpts::StageFn raster_opts_highp_encode_tag(uintptr_t tag) {
    SkOpts::StageFn fn = nullptr;
    std::memcpy(&fn, &tag, sizeof(fn));
    return fn;
}

inline SkOpts::StageFn raster_opts_highp_fn_for_idx(size_t idx) {
    return skia_rs_raster_opts_highp_has_op(static_cast<uint32_t>(idx))
            ? raster_opts_highp_encode_tag(static_cast<uintptr_t>(idx + 1))
            : nullptr;
}

void raster_opts_highp_start_pipeline(
        size_t x0,
        size_t y0,
        size_t xlimit,
        size_t ylimit,
        SkRasterPipelineStage* program,
        SkSpan<SkRasterPipelineContexts::MemoryCtxPatch> /*memoryCtxPatches*/,
        uint8_t* tailPointer) {
    skia_rs_raster_opts_highp_run(
            x0,
            y0,
            xlimit,
            ylimit,
            reinterpret_cast<const RasterOptsHighpStage*>(program),
            tailPointer,
            &kRasterOptsHighpTraceFns);
}

void raster_opts_highp_install_dispatch() {
    SkOpts::raster_pipeline_highp_stride = skia_rs_raster_opts_highp_stride();
    for (size_t i = 0; i < kRasterOptsHighpNumOps; ++i) {
        SkOpts::ops_highp[i] = raster_opts_highp_fn_for_idx(i);
    }
    SkOpts::just_return_highp = raster_opts_highp_encode_tag(
            static_cast<uintptr_t>(skia_rs_raster_opts_highp_just_return_tag()));
    SkOpts::start_pipeline_highp = raster_opts_highp_start_pipeline;
}

}  // namespace

#if !defined(SKIA_RUST_RASTER_OPTS_HIGHP_EXTERN_STORAGE)
namespace SkOpts {

size_t raster_pipeline_highp_stride = skia_rs_raster_opts_highp_stride();

#define M(st) raster_opts_highp_fn_for_idx(static_cast<size_t>(SkRasterPipelineOp::st)),
StageFn ops_highp[kNumRasterPipelineHighpOps] = { SK_RASTER_PIPELINE_OPS_ALL(M) };
#undef M

StageFn just_return_highp = raster_opts_highp_encode_tag(
        static_cast<uintptr_t>(skia_rs_raster_opts_highp_just_return_tag()));

void (*start_pipeline_highp)(size_t,
                             size_t,
                             size_t,
                             size_t,
                             SkRasterPipelineStage*,
                             SkSpan<SkRasterPipelineContexts::MemoryCtxPatch>,
                             uint8_t*) = raster_opts_highp_start_pipeline;

}  // namespace SkOpts
#endif  // !defined(SKIA_RUST_RASTER_OPTS_HIGHP_EXTERN_STORAGE)

namespace SkOpts {

void Init_RasterPipelineHighp() {
    raster_opts_highp_install_dispatch();
}

}  // namespace SkOpts

extern "C" void skia_rs_bridge_init_highp_opts() {
    raster_opts_highp_install_dispatch();
}

extern "C" const RasterOptsHighpTraceFns* skia_rs_bridge_highp_trace_fns() {
    return &kRasterOptsHighpTraceFns;
}
