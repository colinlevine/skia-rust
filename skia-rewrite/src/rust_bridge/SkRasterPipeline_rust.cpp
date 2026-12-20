/*
 * Safe Rust bridge for:
 *   src/core/SkRasterPipeline.cpp
 *   src/core/SkRasterPipelineBlitter.cpp
 * (Layer 3.3 skia-rs-raster).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSurfaceProps.h"
#include "include/private/SkAssert.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkBlitter.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkCoreBlitters.h"
#include "src/core/SkEffectPriv.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMask.h"
#include "src/core/SkMemset.h"
#include "src/core/SkOpts.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRasterPipelineVizualizer.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/rust_bridge/gen/skia_rs_raster.h"
#include "src/rust_bridge/gen/skia_rs_raster_opts_highp.h"
#include "src/rust_bridge/gen/skia_rs_raster_opts_lowp.h"
#include "src/shaders/SkShaderBase.h"

extern "C" const RasterOptsHighpTraceFns* skia_rs_bridge_highp_trace_fns();

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <optional>
#include <utility>
#include <vector>

using namespace skia_private;
using Op = SkRasterPipelineOp;

// ============================================================================
// SkRasterPipeline.cpp
// ============================================================================

bool gForceHighPrecisionRasterPipeline;

SkRasterPipeline::SkRasterPipeline(SkArenaAlloc* alloc) : fAlloc(alloc) { this->reset(); }

void SkRasterPipeline::reset() {
    fRewindCtx = nullptr; fStages = nullptr; fTailPointer = nullptr; fNumStages = 0;
    fMemoryCtxInfos.clear();
}

void SkRasterPipeline::append(SkRasterPipelineOp op, void* ctx) {
    SkASSERT(op != Op::uniform_color && op != Op::unbounded_uniform_color &&
             op != Op::set_rgb && op != Op::unbounded_set_rgb &&
             op != Op::parametric && op != Op::gamma_ &&
             op != Op::PQish && op != Op::HLGish && op != Op::HLGinvish &&
             op != Op::stack_checkpoint && op != Op::stack_rewind);
    this->uncheckedAppend(op, ctx);
}

uint8_t* SkRasterPipeline::tailPointer() {
    if (!fTailPointer) { fTailPointer = fAlloc->make<uint8_t>(0xFF); }
    return fTailPointer;
}

void SkRasterPipeline::uncheckedAppend(SkRasterPipelineOp op, void* ctx) {
    bool isLoad = false, isStore = false;
    SkColorType ct = kUnknown_SkColorType;

#define COLOR_TYPE_CASE(stage_ct, sk_ct) \
    case Op::load_##stage_ct: case Op::load_##stage_ct##_dst: ct = sk_ct; isLoad = true; break; \
    case Op::store_##stage_ct: ct = sk_ct; isStore = true; break;

    switch (op) {
        COLOR_TYPE_CASE(a8, kAlpha_8_SkColorType)
        COLOR_TYPE_CASE(565, kRGB_565_SkColorType)
        COLOR_TYPE_CASE(4444, kARGB_4444_SkColorType)
        COLOR_TYPE_CASE(8888, kRGBA_8888_SkColorType)
        COLOR_TYPE_CASE(rg88, kR8G8_unorm_SkColorType)
        COLOR_TYPE_CASE(16161616, kR16G16B16A16_unorm_SkColorType)
        COLOR_TYPE_CASE(a16, kA16_unorm_SkColorType)
        COLOR_TYPE_CASE(r16, kR16_unorm_SkColorType)
        COLOR_TYPE_CASE(rg1616, kR16G16_unorm_SkColorType)
        COLOR_TYPE_CASE(f16, kRGBA_F16_SkColorType)
        COLOR_TYPE_CASE(af16, kA16_float_SkColorType)
        COLOR_TYPE_CASE(rf16, kR16_float_SkColorType)
        COLOR_TYPE_CASE(rgf16, kR16G16_float_SkColorType)
        COLOR_TYPE_CASE(f32, kRGBA_F32_SkColorType)
        COLOR_TYPE_CASE(1010102, kRGBA_1010102_SkColorType)
        COLOR_TYPE_CASE(1010102_xr, kBGR_101010x_XR_SkColorType)
        COLOR_TYPE_CASE(10101010_xr, kBGRA_10101010_XR_SkColorType)
        COLOR_TYPE_CASE(10x6, kRGBA_10x6_SkColorType)
#undef COLOR_TYPE_CASE
        case Op::debug_r: case Op::debug_g: case Op::debug_b: case Op::debug_a:
        case Op::debug_r_255: case Op::debug_g_255: case Op::debug_b_255: case Op::debug_a_255:
        case Op::debug_x: case Op::debug_y:
            ct = kRGBA_8888_SkColorType; isStore = true; break;
        case Op::store_r8:          ct = kR8_unorm_SkColorType; isStore = true; break;
        case Op::srcover_rgba_8888: ct = kRGBA_8888_SkColorType; isLoad = isStore = true; break;
        case Op::scale_u8:  case Op::lerp_u8:  ct = kAlpha_8_SkColorType; isLoad = true; break;
        case Op::scale_565: case Op::lerp_565: ct = kRGB_565_SkColorType; isLoad = true; break;
        case Op::emboss: {
            auto* e = static_cast<SkRasterPipelineContexts::EmbossCtx*>(ctx);
            int bpp = SkColorTypeBytesPerPixel(kAlpha_8_SkColorType);
            this->addMemoryContext(&e->add, bpp, true, false);
            this->addMemoryContext(&e->mul, bpp, true, false);
            break;
        }
        case Op::init_lane_masks:
            static_cast<SkRasterPipelineContexts::InitLaneMasksCtx*>(ctx)->tail = this->tailPointer();
            break;
        case Op::branch_if_all_lanes_active:
            static_cast<SkRasterPipelineContexts::BranchIfAllLanesActiveCtx*>(ctx)->tail = this->tailPointer();
            break;
        default: break;
    }

    fStages = fAlloc->make<StageList>(StageList{fStages, op, ctx});
    fNumStages += 1;
    if (isLoad || isStore) {
        SkASSERT(ct != kUnknown_SkColorType);
        this->addMemoryContext(static_cast<SkRasterPipelineContexts::MemoryCtx*>(ctx),
                               SkColorTypeBytesPerPixel(ct), isLoad, isStore);
    }
}

void SkRasterPipeline::append(SkRasterPipelineOp op, uintptr_t ctx) {
    void* ptrCtx;
    memcpy(&ptrCtx, &ctx, sizeof(ctx));
    this->append(op, ptrCtx);
}

void SkRasterPipeline::extend(const SkRasterPipeline& src) {
    if (src.empty()) { return; }
    if (src.fRewindCtx && !fRewindCtx) { fRewindCtx = fAlloc->make<SkRasterPipelineContexts::RewindCtx>(); }
    auto stages = fAlloc->makeArrayDefault<StageList>(src.fNumStages);
    int n = src.fNumStages;
    const StageList* st = src.fStages;
    while (n --> 1) {
        stages[n] = *st;
        stages[n].prev = &stages[n - 1];
        if (stages[n].stage == Op::stack_rewind) {
            stages[n].ctx = fRewindCtx;
        } else if (stages[n].stage == Op::init_lane_masks) {
            static_cast<SkRasterPipelineContexts::InitLaneMasksCtx*>(stages[n].ctx)->tail = this->tailPointer();
        } else if (stages[n].stage == Op::branch_if_all_lanes_active) {
            static_cast<SkRasterPipelineContexts::BranchIfAllLanesActiveCtx*>(stages[n].ctx)->tail = this->tailPointer();
        }
        st = st->prev;
    }
    stages[0] = *st;
    stages[0].prev = fStages;
    fStages = &stages[src.fNumStages - 1];
    fNumStages += src.fNumStages;
    for (const auto& info : src.fMemoryCtxInfos) {
        this->addMemoryContext(info.context, info.bytesPerPixel, info.load, info.store);
    }
}

const char* SkRasterPipeline::GetOpName(SkRasterPipelineOp op) {
    switch (op) {
    #define M(x) case Op::x: return #x;
        SK_RASTER_PIPELINE_OPS_ALL(M)
    #undef M
    }
    return "";
}

void SkRasterPipeline::dump() const {
    SkDebugf("SkRasterPipeline, %d stages\n", fNumStages);
    std::vector<const char*> stages;
    for (auto st = fStages; st; st = st->prev) { stages.push_back(GetOpName(st->stage)); }
    std::reverse(stages.begin(), stages.end());
    for (const char* name : stages) { SkDebugf("\t%s\n", name); }
    SkDebugf("\n");
}

void SkRasterPipeline::appendSetRGB(SkArenaAlloc* alloc, const float rgb[3]) {
    auto arg = alloc->makeArrayDefault<float>(3);
    memcpy(arg, rgb, 3 * sizeof(float));
    this->uncheckedAppend(skia_rs_rp_is_bounded_rgb(rgb) ? Op::set_rgb : Op::unbounded_set_rgb, arg);
}

void SkRasterPipeline::appendConstantColor(SkArenaAlloc* alloc, const float rgba[4]) {
    SkASSERT(0 <= rgba[3] && rgba[3] <= 1);
    ConstantColorClassification cls = skia_rs_rp_classify_constant_color(rgba);
    if (cls.kind == 0) { this->append(Op::black_color); return; }
    if (cls.kind == 1) { this->append(Op::white_color); return; }
    auto ctx = alloc->make<SkRasterPipelineContexts::UniformColorCtx>();
    ctx->r = rgba[0]; ctx->g = rgba[1]; ctx->b = rgba[2]; ctx->a = rgba[3];
    if (cls.kind == 2) {
        memcpy(ctx->rgba, cls.rgba16, sizeof(cls.rgba16));
        this->uncheckedAppend(Op::uniform_color, ctx);
    } else {
        this->uncheckedAppend(Op::unbounded_uniform_color, ctx);
    }
}

void SkRasterPipeline::appendMatrix(SkArenaAlloc* alloc, const SkMatrix& matrix) {
    switch (skia_rs_rp_classify_matrix(static_cast<uint32_t>(matrix.getType()), matrix.hasPerspective())) {
        case 0: return;
        case 1: {
            float* t = alloc->makeArrayDefault<float>(2);
            t[0] = matrix.getTranslateX(); t[1] = matrix.getTranslateY();
            this->append(Op::matrix_translate, t);
            break;
        }
        case 2: {
            float* st = alloc->makeArrayDefault<float>(4);
            st[0] = matrix.getScaleX(); st[1] = matrix.getScaleY();
            st[2] = matrix.getTranslateX(); st[3] = matrix.getTranslateY();
            this->append(Op::matrix_scale_translate, st);
            break;
        }
        case 3: case 4: default: {
            float* s = alloc->makeArrayDefault<float>(9);
            matrix.get9(s);
            this->append(matrix.hasPerspective() ? Op::matrix_perspective : Op::matrix_2x3, s);
            break;
        }
    }
}

#define SIMPLE_CT_CASES(prefix, suffix) \
    case kAlpha_8_SkColorType:            this->append(Op::prefix##a8##suffix,       ctx); break; \
    case kA16_unorm_SkColorType:          this->append(Op::prefix##a16##suffix,      ctx); break; \
    case kA16_float_SkColorType:          this->append(Op::prefix##af16##suffix,     ctx); break; \
    case kRGB_565_SkColorType:            this->append(Op::prefix##565##suffix,      ctx); break; \
    case kARGB_4444_SkColorType:          this->append(Op::prefix##4444##suffix,     ctx); break; \
    case kR8G8_unorm_SkColorType:         this->append(Op::prefix##rg88##suffix,     ctx); break; \
    case kR16_unorm_SkColorType:          this->append(Op::prefix##r16##suffix,      ctx); break; \
    case kR16_float_SkColorType:          this->append(Op::prefix##rf16##suffix,     ctx); break; \
    case kR16G16_unorm_SkColorType:       this->append(Op::prefix##rg1616##suffix,   ctx); break; \
    case kR16G16_float_SkColorType:       this->append(Op::prefix##rgf16##suffix,    ctx); break; \
    case kRGBA_8888_SkColorType:          this->append(Op::prefix##8888##suffix,     ctx); break; \
    case kRGBA_1010102_SkColorType:       this->append(Op::prefix##1010102##suffix,  ctx); break; \
    case kR16G16B16A16_unorm_SkColorType: this->append(Op::prefix##16161616##suffix, ctx); break; \
    case kRGBA_F16Norm_SkColorType:                                                               \
    case kRGBA_F16_SkColorType:           this->append(Op::prefix##f16##suffix,      ctx); break; \
    case kRGBA_F32_SkColorType:           this->append(Op::prefix##f32##suffix,      ctx); break; \
    case kRGBA_10x6_SkColorType:          this->append(Op::prefix##10x6##suffix,     ctx); break;

#define LOAD_CT_CASES(suffix) \
    case kUnknown_SkColorType: SkASSERT(false); break; \
    SIMPLE_CT_CASES(load_, suffix) \
    case kGray_8_SkColorType:           this->append(Op::load_a8##suffix, ctx); this->append(Op::alpha_to_gray##suffix); break; \
    case kR8_unorm_SkColorType:         this->append(Op::load_a8##suffix, ctx); this->append(Op::alpha_to_red##suffix); break; \
    case kRGB_888x_SkColorType:         this->append(Op::load_8888##suffix, ctx); this->append(Op::force_opaque##suffix); break; \
    case kBGRA_1010102_SkColorType:     this->append(Op::load_1010102##suffix, ctx); this->append(Op::swap_rb##suffix); break; \
    case kRGB_101010x_SkColorType:      this->append(Op::load_1010102##suffix, ctx); this->append(Op::force_opaque##suffix); break; \
    case kBGR_101010x_SkColorType:      this->append(Op::load_1010102##suffix, ctx); this->append(Op::force_opaque##suffix); this->append(Op::swap_rb##suffix); break; \
    case kBGRA_10101010_XR_SkColorType: this->append(Op::load_10101010_xr##suffix, ctx); this->append(Op::swap_rb##suffix); break; \
    case kBGR_101010x_XR_SkColorType:   this->append(Op::load_1010102_xr##suffix, ctx); this->append(Op::force_opaque##suffix); this->append(Op::swap_rb##suffix); break; \
    case kRGB_F16F16F16x_SkColorType:   this->append(Op::load_f16##suffix, ctx); this->append(Op::force_opaque##suffix); break; \
    case kBGRA_8888_SkColorType:        this->append(Op::load_8888##suffix, ctx); this->append(Op::swap_rb##suffix); break; \
    case kBGR_888x_SkColorType:         this->append(Op::load_8888##suffix, ctx); this->append(Op::force_opaque##suffix); this->append(Op::swap_rb##suffix); break;

void SkRasterPipeline::appendLoad(SkColorType ct, const SkRasterPipelineContexts::MemoryCtx* ctx) {
    switch (ct) {
        LOAD_CT_CASES()
        case kSRGBA_8888_SkColorType:
            this->append(Op::load_8888, ctx);
            this->appendTransferFunction(*skcms_sRGB_TransferFunction());
            break;
    }
}

void SkRasterPipeline::appendLoadDst(SkColorType ct, const SkRasterPipelineContexts::MemoryCtx* ctx) {
    switch (ct) {
        LOAD_CT_CASES(_dst)
        case kSRGBA_8888_SkColorType:
            this->append(Op::load_8888_dst, ctx);
            this->append(Op::swap_src_dst);
            this->appendTransferFunction(*skcms_sRGB_TransferFunction());
            this->append(Op::swap_src_dst);
            break;
    }
}

void SkRasterPipeline::appendStore(SkColorType ct, const SkRasterPipelineContexts::MemoryCtx* ctx) {
    switch (ct) {
        case kUnknown_SkColorType:          SkASSERT(false); break;
        SIMPLE_CT_CASES(store_, )
        case kR8_unorm_SkColorType:         this->append(Op::store_r8, ctx); break;
        case kRGB_888x_SkColorType:         this->append(Op::force_opaque); this->append(Op::store_8888, ctx); break;
        case kBGRA_1010102_SkColorType:     this->append(Op::swap_rb); this->append(Op::store_1010102, ctx); break;
        case kRGB_101010x_SkColorType:      this->append(Op::force_opaque); this->append(Op::store_1010102, ctx); break;
        case kBGR_101010x_SkColorType:      this->append(Op::force_opaque); this->append(Op::swap_rb); this->append(Op::store_1010102, ctx); break;
        case kBGR_101010x_XR_SkColorType:   this->append(Op::force_opaque); this->append(Op::swap_rb); this->append(Op::store_1010102_xr, ctx); break;
        case kRGB_F16F16F16x_SkColorType:   this->append(Op::force_opaque); this->append(Op::store_f16, ctx); break;
        case kBGRA_10101010_XR_SkColorType: this->append(Op::swap_rb); this->append(Op::store_10101010_xr, ctx); break;
        case kGray_8_SkColorType:           this->append(Op::bt709_luminance_or_luma_to_alpha); this->append(Op::store_a8, ctx); break;
        case kBGRA_8888_SkColorType:        this->append(Op::swap_rb); this->append(Op::store_8888, ctx); break;
        case kBGR_888x_SkColorType:         this->append(Op::force_opaque); this->append(Op::swap_rb); this->append(Op::store_8888, ctx); break;
        case kSRGBA_8888_SkColorType:
            this->appendTransferFunction(*skcms_sRGB_Inverse_TransferFunction());
            this->append(Op::store_8888, ctx);
            break;
    }
}
#undef LOAD_CT_CASES
#undef SIMPLE_CT_CASES

void SkRasterPipeline::appendTransferFunction(const skcms_TransferFunction& tf) {
    void* ctx = const_cast<void*>(static_cast<const void*>(&tf));
    switch (skia_rs_rp_classify_transfer_fn(
            static_cast<int32_t>(skcms_TransferFunction_getType(&tf)),
            tf.a, tf.b, tf.c, tf.d, tf.e, tf.f)) {
        case 1: this->uncheckedAppend(Op::gamma_,     ctx); break;
        case 2: this->uncheckedAppend(Op::parametric, ctx); break;
        case 3: this->uncheckedAppend(Op::PQish,      ctx); break;
        case 4: this->uncheckedAppend(Op::HLGish,     ctx); break;
        case 5: this->uncheckedAppend(Op::HLGinvish,  ctx); break;
        default: SkASSERT(false); break;
    }
}

void SkRasterPipeline::appendClampIfNormalized(const SkImageInfo& info) {
    if (skia_rs_rp_color_type_is_normalized(static_cast<int32_t>(info.colorType()))) {
        this->uncheckedAppend(Op::clamp_01, nullptr);
    }
}

void SkRasterPipeline::appendStackRewind() {
    if (!fRewindCtx) { fRewindCtx = fAlloc->make<SkRasterPipelineContexts::RewindCtx>(); }
    this->uncheckedAppend(Op::stack_rewind, fRewindCtx);
}

static void prepend_to_pipeline(SkRasterPipelineStage*& ip, SkOpts::StageFn fn, void* ctx) {
    --ip; ip->fn = fn; ip->ctx = ctx;
}

bool SkRasterPipeline::buildLowpPipeline(SkRasterPipelineStage* ip) const {
    if (gForceHighPrecisionRasterPipeline || fRewindCtx) { return false; }
    prepend_to_pipeline(ip, SkOpts::just_return_lowp, nullptr);
    for (const StageList* st = fStages; st; st = st->prev) {
        int idx = static_cast<int>(st->stage);
        if (idx >= kNumRasterPipelineLowpOps || !SkOpts::ops_lowp[idx]) { return false; }
        prepend_to_pipeline(ip, SkOpts::ops_lowp[idx], st->ctx);
    }
    return true;
}

void SkRasterPipeline::buildHighpPipeline(SkRasterPipelineStage* ip) const {
    prepend_to_pipeline(ip, SkOpts::just_return_highp, nullptr);
    for (const StageList* st = fStages; st; st = st->prev) {
        prepend_to_pipeline(ip, SkOpts::ops_highp[static_cast<int>(st->stage)], st->ctx);
    }
    if (fRewindCtx) {
        prepend_to_pipeline(ip, SkOpts::ops_highp[static_cast<int>(Op::stack_checkpoint)], fRewindCtx);
    }
}

SkRasterPipeline::StartPipelineFn SkRasterPipeline::buildPipeline(SkRasterPipelineStage* ip) const {
    if (this->buildLowpPipeline(ip)) { return SkOpts::start_pipeline_lowp; }
    this->buildHighpPipeline(ip);
    return SkOpts::start_pipeline_highp;
}

int SkRasterPipeline::stagesNeeded() const {
    return skia_rs_rp_stages_needed(fNumStages, fRewindCtx != nullptr);
}

static void init_memory_patches(SkRasterPipelineContexts::MemoryCtxPatch* patches,
                                const SkRasterPipelineContexts::MemoryCtxInfo* infos, size_t count) {
    for (size_t i = 0; i < count; ++i) {
        patches[i].info = infos[i];
        patches[i].backup = nullptr;
        memset(patches[i].scratch, 0, sizeof(patches[i].scratch));
    }
}

void SkRasterPipeline::run(size_t x, size_t y, size_t w, size_t h) const {
    if (this->empty()) { return; }
    int n = this->stagesNeeded();
    AutoSTMalloc<32, SkRasterPipelineStage> program(n);
    size_t numCtxs = fMemoryCtxInfos.size();
    AutoSTMalloc<2, SkRasterPipelineContexts::MemoryCtxPatch> patches(numCtxs);
    init_memory_patches(patches.data(), fMemoryCtxInfos.data(), numCtxs);
    auto start = this->buildPipeline(program.get() + n);
    start(x, y, x + w, y + h, program.get(), SkSpan{patches.data(), numCtxs}, fTailPointer);
}

namespace {

// Arena-owned RAII wrappers for pre-compiled Rust `lowp` / `highp` pipeline handles.
// Because these types are non-trivially destructible, `SkArenaAlloc::make<T>()`
// automatically registers a footer destructor that frees the boxed Rust handle when
// the owning arena is torn down (zero leaks, even if the returned `std::function` is
// copied or destroyed early).
struct SkRasterPipelineCompiledLowpOwner {
    RasterOptsLowpCompiled* handle;
    explicit SkRasterPipelineCompiledLowpOwner(RasterOptsLowpCompiled* h) : handle(h) {}
    ~SkRasterPipelineCompiledLowpOwner() {
        if (handle) { skia_rs_raster_opts_lowp_destroy(handle); }
    }
    SkRasterPipelineCompiledLowpOwner(const SkRasterPipelineCompiledLowpOwner&) = delete;
    SkRasterPipelineCompiledLowpOwner& operator=(const SkRasterPipelineCompiledLowpOwner&) = delete;
};

struct SkRasterPipelineCompiledHighpOwner {
    RasterOptsHighpCompiled* handle;
    explicit SkRasterPipelineCompiledHighpOwner(RasterOptsHighpCompiled* h) : handle(h) {}
    ~SkRasterPipelineCompiledHighpOwner() {
        if (handle) { skia_rs_raster_opts_highp_destroy(handle); }
    }
    SkRasterPipelineCompiledHighpOwner(const SkRasterPipelineCompiledHighpOwner&) = delete;
    SkRasterPipelineCompiledHighpOwner& operator=(const SkRasterPipelineCompiledHighpOwner&) = delete;
};

}  // namespace

std::function<void(size_t, size_t, size_t, size_t)> SkRasterPipeline::compile() const {
    if (this->empty()) { return [](size_t, size_t, size_t, size_t) {}; }
    int n = this->stagesNeeded();
    AutoSTMalloc<32, SkRasterPipelineStage> program(n);
    uint8_t* tail = fTailPointer;
    if (this->buildLowpPipeline(program.get() + n)) {
        RasterOptsLowpCompiled* compiled = skia_rs_raster_opts_lowp_compile(
                reinterpret_cast<const RasterOptsLowpStage*>(program.get()), tail);
        if (!compiled) { return [](size_t, size_t, size_t, size_t) {}; }
        fAlloc->make<SkRasterPipelineCompiledLowpOwner>(compiled);
        return [compiled](size_t x, size_t y, size_t w, size_t h) {
            skia_rs_raster_opts_lowp_run_compiled(compiled, x, y, x + w, y + h);
        };
    }
    this->buildHighpPipeline(program.get() + n);
    RasterOptsHighpCompiled* compiled = skia_rs_raster_opts_highp_compile(
            reinterpret_cast<const RasterOptsHighpStage*>(program.get()),
            tail,
            skia_rs_bridge_highp_trace_fns());
    if (!compiled) { return [](size_t, size_t, size_t, size_t) {}; }
    fAlloc->make<SkRasterPipelineCompiledHighpOwner>(compiled);
    return [compiled](size_t x, size_t y, size_t w, size_t h) {
        skia_rs_raster_opts_highp_run_compiled(compiled, x, y, x + w, y + h);
    };
}

void SkRasterPipeline::addMemoryContext(SkRasterPipelineContexts::MemoryCtx* ctx,
                                        int bytesPerPixel, bool load, bool store) {
    auto it = std::find_if(fMemoryCtxInfos.begin(), fMemoryCtxInfos.end(),
                           [=](const auto& i) { return i.context == ctx; });
    if (it != fMemoryCtxInfos.end()) {
        SkASSERT(bytesPerPixel == it->bytesPerPixel);
        it->load |= load; it->store |= store;
    } else {
        fMemoryCtxInfos.push_back({ctx, bytesPerPixel, load, store});
    }
}

// ============================================================================
// SkRasterPipelineBlitter.cpp
// ============================================================================

static bool can_direct_blit_rp(const SkPaint& paint) {
    auto mode = paint.asBlendMode();
    return skia_rs_rp_can_direct_blit(
            paint.getShader() != nullptr, paint.getColorFilter() != nullptr, paint.isDither(),
            mode.has_value(), mode ? static_cast<int32_t>(*mode) : 0, paint.getAlphaf());
}

class SkRasterPipelineBlitter final : public SkBlitter {
public:
    static SkBlitter* Create(const SkPixmap& dst, const SkPaint& paint, const SkColor4f& dstPaintColor,
                             SkArenaAlloc* alloc, const SkRasterPipeline& shaderPipeline,
                             bool is_opaque, bool is_constant, const SkShader* clipShader);

    SkRasterPipelineBlitter(SkPixmap dst, const SkPaint& paint, SkArenaAlloc* alloc)
            : fDst(std::move(dst)), fAlloc(alloc), fColorPipeline(alloc), fBlendPipeline(alloc)
            , fCanDirectBlit(can_direct_blit_rp(paint)), fDirectBlitPaintColor(paint.getColor4f()) {}

    void blitH(int x, int y, int w) override { this->blitRect(x, y, w, 1); }
    void blitAntiH(int x, int y, const SkAlpha[], const int16_t[]) override;
    void blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) override;
    void blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) override;
    void blitMask(const SkMask&, const SkIRect& clip) override;
    void blitRect(int x, int y, int width, int height) override;
    void blitV(int x, int y, int height, SkAlpha alpha) override;
    std::optional<DirectBlit> canDirectBlit() override;

private:
    void appendLoadDst(SkRasterPipeline* p) const {
        p->appendLoadDst(fDst.info().colorType(), &fDstPtr);
        if (fDst.info().alphaType() == kUnpremul_SkAlphaType) { p->append(Op::premul_dst); }
    }
    void appendStore(SkRasterPipeline* p) const {
        if (fDst.info().alphaType() == kUnpremul_SkAlphaType) { p->append(Op::unpremul); }
        p->appendStore(fDst.info().colorType(), &fDstPtr);
    }
    void appendClipScale(SkRasterPipeline* p) const { if (fClipShaderBuffer) { p->append(Op::scale_native, fClipShaderBuffer); } }
    void appendClipLerp(SkRasterPipeline* p) const  { if (fClipShaderBuffer) { p->append(Op::lerp_native, fClipShaderBuffer); } }

    SkPixmap fDst;
    SkArenaAlloc* fAlloc;
    SkRasterPipeline fColorPipeline, fBlendPipeline;
    std::optional<SkBlendMode> fBlendMode;
    void* fClipShaderBuffer = nullptr;
    bool fCanDirectBlit;
    const SkColor4f fDirectBlitPaintColor;
    std::optional<uint64_t> fDirectBlitValue;
    SkRasterPipelineContexts::MemoryCtx fDstPtr = {nullptr, 0}, fMaskPtr = {nullptr, 0};
    SkRasterPipelineContexts::EmbossCtx fEmbossCtx;
    void (*fMemset2D)(SkPixmap*, int x, int y, int w, int h, uint64_t color) = nullptr;
    uint64_t fMemsetColor = 0;
    std::function<void(size_t, size_t, size_t, size_t)> fBlitRect, fBlitAntiH, fBlitMaskA8, fBlitMaskLCD16, fBlitMask3D;
    float fCurrentCoverage = 0.0f, fDitherRate = 0.0f;
    using INHERITED = SkBlitter;
};

static SkColor4f paint_color_to_dst(const SkPaint& paint, const SkPixmap& dst) {
    SkColor4f c = paint.getColor4f();
    SkColorSpaceXformSteps(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                           dst.colorSpace(), kUnpremul_SkAlphaType).apply(c.vec());
    return c;
}

static bool create_pipeline_for_blitter(const SkPixmap& dst, const SkPaint& paint, const SkMatrix& ctm,
                                        SkArenaAlloc* alloc, const SkSurfaceProps& props,
                                        SkRasterPipeline* shaderPipeline, SkColor4f* dstPaintColor,
                                        bool* isOpaqueOut, bool* isConstantOut, const SkRect& devBounds) {
    *dstPaintColor = paint_color_to_dst(paint, dst);
    auto shader = as_SB(paint.getShader());
    if (!shader) {
        shaderPipeline->appendConstantColor(alloc, dstPaintColor->premul().vec());
        *isOpaqueOut = dstPaintColor->fA == 1.0f;
        *isConstantOut = true;
        return true;
    }
    *isOpaqueOut = shader->isOpaque() && dstPaintColor->fA == 1.0f;
    *isConstantOut = shader->isConstant();
    if (!shader->appendRootStages(
                SkStageRec{shaderPipeline, alloc, dst.colorType(), dst.colorSpace(), *dstPaintColor, props, devBounds},
                ctm)) {
        return false;
    }
    if (dstPaintColor->fA != 1.0f) {
        shaderPipeline->append(Op::scale_1_float, alloc->make<float>(dstPaintColor->fA));
    }
    return true;
}

SkBlitter* SkCreateRasterPipelineBlitter(const SkPixmap& dst, const SkPaint& paint, const SkMatrix& ctm,
                                         SkArenaAlloc* alloc, sk_sp<SkShader> clipShader,
                                         const SkSurfaceProps& props, const SkRect& devBounds) {
    SkRasterPipeline_<256> sp;
    SkColor4f dstColor;
    bool isOpaque, isConstant;
    if (!create_pipeline_for_blitter(dst, paint, ctm, alloc, props, &sp, &dstColor, &isOpaque, &isConstant, devBounds)) {
        return nullptr;
    }
    return SkRasterPipelineBlitter::Create(dst, paint, dstColor, alloc, sp, isOpaque, isConstant, clipShader.get());
}

namespace SkRasterPipelineVisualizer {
SkBlitter* CreateBlitter(const SkPixmap& dst, const std::vector<DebugStage>& debugStages,
                         const SkPaint& paint, const SkMatrix& ctm, SkArenaAlloc* alloc,
                         sk_sp<SkShader> clipShader, const SkSurfaceProps& props) {
    SkRasterPipeline_<256> sp;
    SkColor4f dstColor;
    bool isOpaque, isConstant;
    if (!create_pipeline_for_blitter(dst, paint, ctm, alloc, props, &sp, &dstColor,
                                     &isOpaque, &isConstant, SkRect::MakeEmpty())) {
        return nullptr;
    }
    static SkOnce once;
    once([&] { sp.dump(); });
    std::vector<SkRasterPipeline::StageList> stages;
    for (auto st = sp.getStageList(); st; st = st->prev) { stages.push_back(*st); }
    std::reverse(stages.begin(), stages.end());
    SkASSERT_RELEASE(stages.size() == debugStages.size());
    SkRasterPipeline_<256> sp2;
    for (size_t i = 0; i < stages.size(); i++) {
        sp2.append(stages[i].stage, stages[i].ctx);
        const auto& stage = debugStages[i];
        SkASSERT_RELEASE(stage.panels.size() == stage.ops.size());
        for (size_t j = 0; j < stage.panels.size() && j < stage.ops.size(); j++) {
            auto ctx = alloc->make<SkRasterPipelineContexts::MemoryCtx>();
            ctx->pixels = stage.panels[j].pixmap().writable_addr();
            ctx->stride = stage.panels[j].pixmap().rowBytesAsPixels();
            sp2.append(stage.ops[j], ctx);
        }
    }
    return SkRasterPipelineBlitter::Create(dst, paint, dstColor, alloc, sp2, isOpaque, isConstant, clipShader.get());
}
}  // namespace SkRasterPipelineVisualizer

SkBlitter* SkCreateRasterPipelineBlitter(const SkPixmap& dst, const SkPaint& paint,
                                         const SkRasterPipeline& shaderPipeline, bool is_opaque,
                                         SkArenaAlloc* alloc, sk_sp<SkShader> clipShader) {
    return SkRasterPipelineBlitter::Create(dst, paint, paint_color_to_dst(paint, dst), alloc,
                                           shaderPipeline, is_opaque, false, clipShader.get());
}

SkBlitter* SkRasterPipelineBlitter::Create(const SkPixmap& dst, const SkPaint& paint,
                                           const SkColor4f& dstPaintColor, SkArenaAlloc* alloc,
                                           const SkRasterPipeline& shaderPipeline, bool is_opaque,
                                           bool is_constant, const SkShader* clipShader) {
    auto blitter = alloc->make<SkRasterPipelineBlitter>(dst, paint, alloc);
    auto colorPipeline = &blitter->fColorPipeline;

    if (clipShader) {
        SkSurfaceProps props{};
        SkStageRec rec{colorPipeline, alloc, kRGBA_8888_SkColorType, nullptr, SkColors::kBlack, props, SkRect::MakeEmpty()};
        if (!as_SB(clipShader)->appendRootStages(rec, SkMatrix::I())) { return nullptr; }
        struct Storage { float fA[SkRasterPipelineContexts::kMaxStride]; };
        auto storage = alloc->make<Storage>();
        colorPipeline->append(Op::store_src_a, storage->fA);
        blitter->fClipShaderBuffer = storage->fA;
        is_constant = false;
    }

    colorPipeline->extend(shaderPipeline);

    if (auto cf = paint.getColorFilter()) {
        SkSurfaceProps props{};
        SkStageRec rec{colorPipeline, alloc, dst.colorType(), dst.colorSpace(), dstPaintColor, props, SkRect::MakeEmpty()};
        if (!as_CFB(cf)->appendStages(rec, is_opaque)) { return nullptr; }
        is_opaque = is_opaque && as_CFB(cf)->isAlphaUnchanged();
    }

    if (paint.isDither() && !is_constant) {
        blitter->fDitherRate = skia_rs_rp_dither_rate(static_cast<int32_t>(dst.info().colorType()));
        if (blitter->fDitherRate > 0.0f) { colorPipeline->append(Op::dither, &blitter->fDitherRate); }
    }

    if (is_constant) {
        SkColor4f constantColor;
        SkRasterPipelineContexts::MemoryCtx ptr = {&constantColor, 0};
        colorPipeline->appendClampIfNormalized(dst.info());
        colorPipeline->append(Op::store_f32, &ptr);
        colorPipeline->run(0, 0, 1, 1);
        colorPipeline->reset();
        colorPipeline->appendConstantColor(alloc, constantColor);
        is_opaque = constantColor.fA == 1.0f;
    }

    sk_sp<SkBlender> blender = paint.refBlender();
    if (!blender) { blender = SkBlender::Mode(SkBlendMode::kSrcOver); }
    if (is_opaque && as_BB(blender)->asBlendMode() == SkBlendMode::kSrcOver) {
        blender = SkBlender::Mode(SkBlendMode::kSrc);
    }

    auto bm = as_BB(blender)->asBlendMode();
    if (skia_rs_rp_can_use_memset2d(is_constant, bm.has_value(),
                                    bm ? static_cast<int32_t>(*bm) : 0, dst.info().bytesPerPixel())) {
        SkRasterPipeline_<256> p;
        p.extend(*colorPipeline);
        blitter->fDstPtr = {&blitter->fMemsetColor, 0};
        blitter->appendStore(&p);
        p.run(0, 0, 1, 1);
        switch (blitter->fDst.shiftPerPixel()) {
            case 0: blitter->fMemset2D = [](SkPixmap* d, int x, int y, int w, int h, uint64_t c) {
                for (void* p = d->writable_addr(x, y); h --> 0; p = SkTAddOffset<void>(p, d->rowBytes())) {
                    memset(p, c, w);
                }
            }; break;
            case 1: blitter->fMemset2D = [](SkPixmap* d, int x, int y, int w, int h, uint64_t c) {
                SkOpts::rect_memset16(d->writable_addr16(x, y), c, w, d->rowBytes(), h);
            }; break;
            case 2: blitter->fMemset2D = [](SkPixmap* d, int x, int y, int w, int h, uint64_t c) {
                SkOpts::rect_memset32(d->writable_addr32(x, y), c, w, d->rowBytes(), h);
            }; break;
            case 3: blitter->fMemset2D = [](SkPixmap* d, int x, int y, int w, int h, uint64_t c) {
                SkOpts::rect_memset64(d->writable_addr64(x, y), c, w, d->rowBytes(), h);
            }; break;
        }
    }

    SkSurfaceProps props{};
    SkStageRec rec{&blitter->fBlendPipeline, alloc, dst.colorType(), dst.colorSpace(), dstPaintColor, props, SkRect::MakeEmpty()};
    if (!as_BB(blender)->appendStages(rec)) { return nullptr; }
    blitter->fBlendMode = as_BB(blender)->asBlendMode();
    blitter->fDstPtr = {blitter->fDst.writable_addr(), blitter->fDst.rowBytesAsPixels()};
    return blitter;
}

void SkRasterPipelineBlitter::blitRect(int x, int y, int w, int h) {
    if (fMemset2D) { fMemset2D(&fDst, x, y, w, h, fMemsetColor); return; }
    if (!fBlitRect) {
        SkRasterPipeline p(fAlloc);
        p.extend(fColorPipeline);
        p.appendClampIfNormalized(fDst.info());
        if (skia_rs_rp_can_use_srcover_8888(
                    fBlendMode.has_value(), fBlendMode ? static_cast<int32_t>(*fBlendMode) : 0,
                    static_cast<int32_t>(fDst.info().colorType()), fDst.colorSpace() != nullptr,
                    static_cast<int32_t>(fDst.info().alphaType()), fDitherRate)) {
            if (fDst.info().colorType() == kBGRA_8888_SkColorType) { p.append(Op::swap_rb); }
            this->appendClipScale(&p);
            p.append(Op::srcover_rgba_8888, &fDstPtr);
        } else {
            if (fBlendMode != SkBlendMode::kSrc) {
                this->appendLoadDst(&p); p.extend(fBlendPipeline); this->appendClipLerp(&p);
            } else if (fClipShaderBuffer) {
                this->appendLoadDst(&p); this->appendClipLerp(&p);
            }
            this->appendStore(&p);
        }
        fBlitRect = p.compile();
    }
    fBlitRect(x, y, w, h);
}

void SkRasterPipelineBlitter::blitAntiH(int x, int y, const SkAlpha aa[], const int16_t runs[]) {
    if (!fBlitAntiH) {
        SkRasterPipeline p(fAlloc);
        p.extend(fColorPipeline);
        p.appendClampIfNormalized(fDst.info());
        if (skia_rs_rp_should_prescale_coverage(
                    fBlendMode.has_value(), fBlendMode ? static_cast<int32_t>(*fBlendMode) : 0, false)) {
            p.append(Op::scale_1_float, &fCurrentCoverage);
            this->appendClipScale(&p); this->appendLoadDst(&p); p.extend(fBlendPipeline);
        } else {
            this->appendLoadDst(&p); p.extend(fBlendPipeline);
            p.append(Op::lerp_1_float, &fCurrentCoverage); this->appendClipLerp(&p);
        }
        this->appendStore(&p);
        fBlitAntiH = p.compile();
    }
    for (int16_t run = *runs; run > 0; run = *runs) {
        if (*aa == 0xff) { this->blitRect(x, y, run, 1); }
        else if (*aa)    { fCurrentCoverage = *aa * (1 / 255.0f); fBlitAntiH(x, y, run, 1); }
        x += run; runs += run; aa += run;
    }
}

void SkRasterPipelineBlitter::blitAntiH2(int x, int y, U8CPU a0, U8CPU a1) {
    SkIRect clip = {x, y, x + 2, y + 1};
    uint8_t cov[] = {static_cast<uint8_t>(a0), static_cast<uint8_t>(a1)};
    this->blitMask(SkMask(cov, clip, 2, SkMask::kA8_Format), clip);
}
void SkRasterPipelineBlitter::blitAntiV2(int x, int y, U8CPU a0, U8CPU a1) {
    SkIRect clip = {x, y, x + 1, y + 2};
    uint8_t cov[] = {static_cast<uint8_t>(a0), static_cast<uint8_t>(a1)};
    this->blitMask(SkMask(cov, clip, 1, SkMask::kA8_Format), clip);
}
void SkRasterPipelineBlitter::blitV(int x, int y, int height, SkAlpha alpha) {
    SkIRect clip = {x, y, x + 1, y + height};
    this->blitMask(SkMask(&alpha, clip, 0, SkMask::kA8_Format), clip);
}

void SkRasterPipelineBlitter::blitMask(const SkMask& mask, const SkIRect& clip) {
    if (mask.fFormat == SkMask::kBW_Format) { return INHERITED::blitMask(mask, clip); }
    SkASSERT(mask.fFormat == SkMask::kA8_Format || mask.fFormat == SkMask::kLCD16_Format ||
             mask.fFormat == SkMask::k3D_Format);

    auto extract_plane = [&mask](int plane, SkRasterPipelineContexts::MemoryCtx* ctx) {
        MaskPlaneAddress addr = skia_rs_rp_mask_plane_address(
                mask.fBounds.left(), mask.fBounds.top(), mask.fRowBytes,
                plane, mask.computeImageSize(), mask.fFormat == SkMask::kLCD16_Format);
        ctx->stride = addr.stride;
        ctx->pixels = reinterpret_cast<void*>(
                reinterpret_cast<uintptr_t>(mask.fImage) + static_cast<uintptr_t>(addr.byte_offset));
    };
    extract_plane(0, &fMaskPtr);
    if (mask.fFormat == SkMask::k3D_Format) {
        extract_plane(1, &fEmbossCtx.mul);
        extract_plane(2, &fEmbossCtx.add);
    }

    const bool isLCD = mask.fFormat == SkMask::kLCD16_Format;
    const bool is3D = mask.fFormat == SkMask::k3D_Format;
    auto* blitter = isLCD ? &fBlitMaskLCD16 : (is3D ? &fBlitMask3D : &fBlitMaskA8);
    if (!*blitter) {
        SkRasterPipeline p(fAlloc);
        p.extend(fColorPipeline);
        if (is3D) { p.append(Op::emboss, &fEmbossCtx); }
        p.appendClampIfNormalized(fDst.info());
        const bool hasBM = fBlendMode.has_value();
        const int32_t bmVal = hasBM ? static_cast<int32_t>(*fBlendMode) : 0;
        if (skia_rs_rp_should_prescale_coverage(hasBM, bmVal, isLCD)) {
            if (isLCD)  { this->appendLoadDst(&p); }
            p.append(isLCD ? Op::scale_565 : Op::scale_u8, &fMaskPtr);
            this->appendClipScale(&p);
            if (!isLCD) { this->appendLoadDst(&p); }
            p.extend(fBlendPipeline);
        } else {
            this->appendLoadDst(&p);
            p.extend(fBlendPipeline);
            p.append(isLCD ? Op::lerp_565 : Op::lerp_u8, &fMaskPtr);
            this->appendClipLerp(&p);
        }
        this->appendStore(&p);
        *blitter = p.compile();
    }
    (*blitter)(clip.left(), clip.top(), clip.width(), clip.height());
}

std::optional<SkBlitter::DirectBlit> SkRasterPipelineBlitter::canDirectBlit() {
    if (fCanDirectBlit) {
        if (!fDirectBlitValue.has_value()) {
            union { uint64_t u8[1]; uint32_t u4[2]; uint16_t u2[4]; uint8_t u1[8]; } buf;
            auto dst = SkImageInfo::Make(1, 1, fDst.info().colorType(), fDst.info().alphaType());
            auto src = SkImageInfo::Make(1, 1, kRGBA_F32_SkColorType, kUnpremul_SkAlphaType);
            if (!SkConvertPixels(dst, &buf, sizeof(buf), src, &fDirectBlitPaintColor, sizeof(fDirectBlitPaintColor))) {
                fCanDirectBlit = false;
                return {};
            }
            switch (dst.bytesPerPixel()) {
                case 1: fDirectBlitValue = buf.u1[0]; break;
                case 2: fDirectBlitValue = buf.u2[0]; break;
                case 4: fDirectBlitValue = buf.u4[0]; break;
                case 8: fDirectBlitValue = buf.u8[0]; break;
                default: fCanDirectBlit = false; return {};
            }
        }
        return {{fDst, *fDirectBlitValue}};
    }
    return {};
}
