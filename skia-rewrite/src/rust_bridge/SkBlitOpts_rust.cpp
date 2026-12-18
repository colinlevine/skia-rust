/*
 * Safe Rust bridge for:
 *   src/core/SkMemset_opts.cpp
 *   src/core/SkBlitMask_opts.cpp
 *   src/core/SkBlitRow_opts.cpp
 *   src/core/SkBlitRow_D32.cpp
 *   src/core/SkOpts.cpp
 * (Layer 3.3 skia-rs-raster).
 */

#include "include/core/SkColor.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkOnce.h"
#include "src/core/SkBitmapProcState.h"
#include "src/core/SkBlitMask.h"
#include "src/core/SkBlitRow.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkCpu.h"
#include "src/core/SkMemset.h"
#include "src/core/SkOpts.h"
#include "src/core/SkOptsTargets.h"
#include "src/core/SkSwizzlePriv.h"

#include "src/rust_bridge/gen/skia_rs_raster.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <iterator>

// ============================================================================
// SkMemset_opts.cpp, SkBlitMask_opts.cpp, SkBlitRow_opts.cpp, SkOpts.cpp
// ============================================================================

namespace SkOpts {
    // Memset opts -> safe Rust implementations.
    void (*memset16)(uint16_t[], uint16_t, int)                 = skia_rs_memset16;
    void (*memset32)(uint32_t[], uint32_t, int)                 = skia_rs_memset32;
    void (*memset64)(uint64_t[], uint64_t, int)                 = skia_rs_memset64;
    void (*rect_memset16)(uint16_t[], uint16_t, int, size_t, int) = skia_rs_rect_memset16;
    void (*rect_memset32)(uint32_t[], uint32_t, int, size_t, int) = skia_rs_rect_memset32;
    void (*rect_memset64)(uint64_t[], uint64_t, int, size_t, int) = skia_rs_rect_memset64;

    // Keep safe Rust memset implementations active (do not overwrite with C++ SIMD opts).
    void Init_Memset() {}

    // BlitMask opts -> safe Rust implementation.
#ifdef SK_PMCOLOR_IS_BGRA
    void (*blit_mask_d32_a8)(SkPMColor*, size_t, const SkAlpha*, size_t, SkColor, int, int) =
            skia_rs_blit_mask_d32_a8_bgra;
#else
    void (*blit_mask_d32_a8)(SkPMColor*, size_t, const SkAlpha*, size_t, SkColor, int, int) =
            skia_rs_blit_mask_d32_a8_rgba;
#endif

    // Keep safe Rust blit_mask implementation active (do not overwrite with C++ SIMD opts).
    void Init_BlitMask() {}

    // BlitRow opts -> safe Rust implementations.
    void (*blit_row_color32)(SkPMColor*, int, SkPMColor) = skia_rs_blit_row_color32;
    void (*blit_row_s32a_opaque)(SkPMColor*, const SkPMColor*, int, U8CPU) =
            skia_rs_blit_row_s32a_opaque;

    // Keep safe Rust blit_row implementations active (do not overwrite with C++ SIMD opts).
    void Init_BlitRow() {}

    // RasterPipeline stage dispatch tables are unconditionally provided by
    // safe Rust (`RasterOptsLowp_rust.cpp` and `RasterOptsHighp_rust.cpp`).
    void Init_RasterPipelineLowp();
    void Init_RasterPipelineHighp();

    void Init() {
        SkOpts::Init_BitmapProcState();
        SkOpts::Init_BlitMask();
        SkOpts::Init_BlitRow();
        SkOpts::Init_Memset();
        SkOpts::Init_Swizzler();
        SkOpts::Init_RasterPipelineLowp();
        SkOpts::Init_RasterPipelineHighp();
    }
}  // namespace SkOpts

// ============================================================================
// SkBlitRow_D32.cpp
// ============================================================================

SkBlitRow::Proc32 SkBlitRow::Factory32(unsigned flags) {
    static constexpr auto kProcs = std::to_array<SkBlitRow::Proc32>({
        skia_rs_blit_row_s32_opaque,
        skia_rs_blit_row_s32_blend,
        nullptr,  // blit_row_s32a_opaque is in SkOpts
        skia_rs_blit_row_s32a_blend,
    });

    SkASSERT(flags < std::size(kProcs));
    flags &= std::size(kProcs) - 1;

    return flags == Flags32::kSrcPixelAlpha_Flag32 ? SkOpts::blit_row_s32a_opaque : kProcs[flags];
}

void SkBlitRow::Color32(SkPMColor dst[], int count, SkPMColor color) {
    switch (SkGetPackedA32(color)) {
        case   0: return;
        case 255: SkOpts::memset32(dst, color, count); return;
    }
    return SkOpts::blit_row_color32(dst, count, color);
}
