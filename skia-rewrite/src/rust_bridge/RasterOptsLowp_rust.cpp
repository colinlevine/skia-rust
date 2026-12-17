/*
 * Safe Rust bridge for Phase 6A module P6A.10a (skia-rs-raster-opts-lowp):
 *   src/opts/SkRasterPipeline_opts.h (`namespace lowp`)
 *
 * Replaces the C++ SIMD `lowp` RasterPipeline dispatch table (`SkOpts::ops_lowp`,
 * `SkOpts::just_return_lowp`, `SkOpts::start_pipeline_lowp`,
 * `SkOpts::raster_pipeline_lowp_stride`) with a single FFI call into the
 * `#![forbid(unsafe_code)]` 16-wide chunked Rust `lowp` engine.
 */

#include "include/core/SkSpan.h"
#include "src/core/SkOpts.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/rust_bridge/gen/skia_rs_raster_opts_lowp.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

namespace {

constexpr size_t kRasterOptsLowpNumOps = static_cast<size_t>(kNumRasterPipelineLowpOps);

// Compile-time ABI & ordinal parity checks between C++ SkRasterPipeline and skia-rs-raster-opts-lowp.
static_assert(kRasterOptsLowpNumOps == 110,
              "SK_RASTER_PIPELINE_OPS_LOWP count must match skia-rs-raster-opts-lowp::NUM_LOWP_OPS");
static_assert(static_cast<int>(SkRasterPipelineOp::move_src_dst) == 0);
static_assert(static_cast<int>(SkRasterPipelineOp::seed_shader) == 17);
static_assert(static_cast<int>(SkRasterPipelineOp::bilerp_clamp_8888) == 45);
static_assert(static_cast<int>(SkRasterPipelineOp::bilerp_clamp_8888_uniform_y) == 46);
static_assert(static_cast<int>(SkRasterPipelineOp::dstatop) == 60);
static_assert(static_cast<int>(SkRasterPipelineOp::srcover_rgba_8888) == 80);
static_assert(static_cast<int>(SkRasterPipelineOp::swizzle) == 99);
static_assert(static_cast<int>(SkRasterPipelineOp::debug_a_255) == 109);

static_assert(sizeof(SkRasterPipelineStage) == sizeof(RasterOptsLowpStage),
              "SkRasterPipelineStage size must match RasterOptsLowpStage");
static_assert(offsetof(SkRasterPipelineStage, fn) == offsetof(RasterOptsLowpStage, fn_tag),
              "SkRasterPipelineStage::fn offset must match RasterOptsLowpStage::fn_tag");
static_assert(offsetof(SkRasterPipelineStage, ctx) == offsetof(RasterOptsLowpStage, ctx),
              "SkRasterPipelineStage::ctx offset must match RasterOptsLowpStage::ctx");
static_assert(sizeof(SkOpts::StageFn) == sizeof(uintptr_t),
              "SkOpts::StageFn must be pointer-sized for tag encoding");

// Context struct layout checks against `skia-rs-ffi/src/raster_opts_lowp.rs`.
static_assert(SkRasterPipelineContexts::kMaxStride == 16);
static_assert(offsetof(SkRasterPipelineContexts::DecalTileCtx, mask) == 0);
static_assert(offsetof(SkRasterPipelineContexts::DecalTileCtx, limit_x) == 64);
static_assert(offsetof(SkRasterPipelineContexts::DecalTileCtx, limit_y) == 68);
static_assert(offsetof(SkRasterPipelineContexts::UniformColorCtx, rgba) == 16);
static_assert(offsetof(SkRasterPipelineContexts::GatherCtx, roundDownAtInteger) ==
              sizeof(const void*) + 3 * sizeof(int32_t) + 16 * sizeof(float));

inline SkOpts::StageFn raster_opts_lowp_encode_tag(uintptr_t tag) {
    SkOpts::StageFn fn = nullptr;
    std::memcpy(&fn, &tag, sizeof(fn));
    return fn;
}

inline SkOpts::StageFn raster_opts_lowp_fn_for_idx(size_t idx) {
    return skia_rs_raster_opts_lowp_has_op(static_cast<uint32_t>(idx))
            ? raster_opts_lowp_encode_tag(static_cast<uintptr_t>(idx + 1))
            : nullptr;
}

void raster_opts_lowp_start_pipeline(
        size_t x0,
        size_t y0,
        size_t xlimit,
        size_t ylimit,
        SkRasterPipelineStage* program,
        SkSpan<SkRasterPipelineContexts::MemoryCtxPatch> /*memoryCtxPatches*/,
        uint8_t* tailPointer) {
    skia_rs_raster_opts_lowp_run(
            x0,
            y0,
            xlimit,
            ylimit,
            reinterpret_cast<const RasterOptsLowpStage*>(program),
            tailPointer);
}

void raster_opts_lowp_install_dispatch() {
    SkOpts::raster_pipeline_lowp_stride = skia_rs_raster_opts_lowp_stride();
    for (size_t i = 0; i < kRasterOptsLowpNumOps; ++i) {
        SkOpts::ops_lowp[i] = raster_opts_lowp_fn_for_idx(i);
    }
    SkOpts::just_return_lowp = raster_opts_lowp_encode_tag(
            static_cast<uintptr_t>(skia_rs_raster_opts_lowp_just_return_tag()));
    SkOpts::start_pipeline_lowp = raster_opts_lowp_start_pipeline;
}

}  // namespace

#if !defined(SKIA_RUST_RASTER_OPTS_LOWP_EXTERN_STORAGE)
namespace SkOpts {

size_t raster_pipeline_lowp_stride = skia_rs_raster_opts_lowp_stride();

#define M(st) raster_opts_lowp_fn_for_idx(static_cast<size_t>(SkRasterPipelineOp::st)),
StageFn ops_lowp[kNumRasterPipelineLowpOps] = { SK_RASTER_PIPELINE_OPS_LOWP(M) };
#undef M

StageFn just_return_lowp = raster_opts_lowp_encode_tag(
        static_cast<uintptr_t>(skia_rs_raster_opts_lowp_just_return_tag()));

void (*start_pipeline_lowp)(size_t,
                            size_t,
                            size_t,
                            size_t,
                            SkRasterPipelineStage*,
                            SkSpan<SkRasterPipelineContexts::MemoryCtxPatch>,
                            uint8_t*) = raster_opts_lowp_start_pipeline;

}  // namespace SkOpts
#endif  // !defined(SKIA_RUST_RASTER_OPTS_LOWP_EXTERN_STORAGE)

namespace SkOpts {

void Init_RasterPipelineLowp() {
    raster_opts_lowp_install_dispatch();
}

}  // namespace SkOpts

extern "C" void skia_rs_bridge_init_lowp_opts() {
    raster_opts_lowp_install_dispatch();
}
