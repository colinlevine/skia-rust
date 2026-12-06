/*
 * Safe Rust bridge for:
 *   src/core/SkBitmapProcState.cpp, SkBitmapProcState_matrixProcs.cpp, SkBitmapProcState_opts.cpp
 * (Layer 3.4a skia-rs-bitmap).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkFixed.h"
#include "src/core/SkBitmapProcState.h"
#include "src/core/SkMipmapAccessor.h"
#include "src/rust_bridge/gen/skia_rs_bitmap.h"

#include <cstddef>
#include <cstdint>
#include <tuple>

class SkImage;
class SkImage_Base;

struct ProcStateParams {
    SkMatrix inv_matrix;
    int64_t inv_sx, inv_ky;
    int32_t filter_one_x, filter_one_y, width, height, tile_mode_x, tile_mode_y;
    uint16_t alpha_scale;
    bool bilerp;
};
struct ChooseProcsResult {
    int64_t inv_sx, inv_ky;
    int32_t filter_one_x, filter_one_y;
    uint16_t alpha_scale;
    int32_t matrix_proc, shader_proc;
    bool is_scale_translate;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(offsetof(ProcStateParams, inv_sx) == 40);
static_assert(sizeof(ProcStateParams) == 88);
static_assert(sizeof(ChooseProcsResult) == 40);

namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
#ifndef SKIA_RS_U_Matrix_anonymous_as_mat_SkMatrix_93f1d2
#define SKIA_RS_U_Matrix_anonymous_as_mat_SkMatrix_93f1d2
inline Matrix* as_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#endif

static ProcStateParams make_params(const SkBitmapProcState& s) {
    return ProcStateParams{s.fInvMatrix, s.fInvSx, s.fInvKy, s.fFilterOneX, s.fFilterOneY,
                           s.fPixmap.width(), s.fPixmap.height(),
                           static_cast<int32_t>(s.fTileModeX), static_cast<int32_t>(s.fTileModeY),
                           s.fAlphaScale, s.fBilerp};
}

template <void (*Fn)(const uint8_t*, int32_t, int32_t, size_t, uint32_t, const uint32_t*, int32_t, uint32_t*)>
void sample_proc_trampoline(const SkBitmapProcState& s, const uint32_t* xy, int count, SkPMColor* colors) {
    SkASSERT(count > 0 && colors != nullptr && 4 == s.fPixmap.info().bytesPerPixel() && s.fAlphaScale <= 256);
    Fn(static_cast<const uint8_t*>(s.fPixmap.addr()), s.fPixmap.width(), s.fPixmap.height(),
       s.fPixmap.rowBytes(), s.fAlphaScale, xy, count, colors);
}

template <int32_t Kind>
void matrix_proc_trampoline(const SkBitmapProcState& s, uint32_t xy[], int count, int x, int y) {
    ProcStateParams p = make_params(s);
    skia_rs_bps_run_matrix_proc(Kind, &p, xy, count, x, y);
}

SkBitmapProcState::MatrixProc kind_to_matrix_proc(int32_t kind) {
    static constexpr SkBitmapProcState::MatrixProc kTable[16] = {
        nullptr,
        matrix_proc_trampoline<1>,  matrix_proc_trampoline<2>,  matrix_proc_trampoline<3>,
        matrix_proc_trampoline<4>,  matrix_proc_trampoline<5>,  matrix_proc_trampoline<6>,
        matrix_proc_trampoline<7>,  matrix_proc_trampoline<8>,  matrix_proc_trampoline<9>,
        matrix_proc_trampoline<10>, matrix_proc_trampoline<11>, matrix_proc_trampoline<12>,
        matrix_proc_trampoline<13>, matrix_proc_trampoline<14>, matrix_proc_trampoline<15>,
    };
    return (kind >= 1 && kind <= 15) ? kTable[kind] : nullptr;
}

template <void (*Fn)(const ProcStateParams*, const uint8_t*, size_t, int32_t, int32_t, uint32_t*, int32_t)>
void shader_proc_trampoline(const void* sIn, int x, int y, SkPMColor* dst, int count) {
    const auto& s = *static_cast<const SkBitmapProcState*>(sIn);
    ProcStateParams p = make_params(s);
    Fn(&p, static_cast<const uint8_t*>(s.fPixmap.addr()), s.fPixmap.rowBytes(), x, y, dst, count);
}

void rust_S32_D32_constX_shaderproc(const void* sIn, int x, int y, SkPMColor* colors, int count) {
    const auto& s = *static_cast<const SkBitmapProcState*>(sIn);
    int32_t matrixKind = 0;
    if (s.fBilerp) {
        matrixKind = (s.fTileModeX == SkTileMode::kClamp) ? 5
                   : (s.fTileModeX == SkTileMode::kRepeat ? 9 : 13);
    }
    ProcStateParams p = make_params(s);
    skia_rs_bps_s32_d32_const_x_shaderproc(&p, matrixKind, static_cast<const uint8_t*>(s.fPixmap.addr()),
                                           s.fPixmap.rowBytes(), x, y, colors, count);
}

void rust_DoNothing_shaderproc(const void*, int, int, SkPMColor* colors, int count) {
    skia_rs_bps_do_nothing_shaderproc(colors, count);
}

SkBitmapProcState::ShaderProc32 kind_to_shader_proc(int32_t kind) {
    switch (kind) {
        case 1: return shader_proc_trampoline<skia_rs_bps_clamp_s32_opaque_d32_nofilter_dx_shaderproc>;
        case 2: return rust_S32_D32_constX_shaderproc;
        case 3: return shader_proc_trampoline<skia_rs_bps_clamp_s32_d32_nofilter_trans_shaderproc>;
        case 4: return shader_proc_trampoline<skia_rs_bps_repeat_s32_d32_nofilter_trans_shaderproc>;
        case 5: return rust_DoNothing_shaderproc;
        default: return nullptr;
    }
}
}  // namespace

namespace SkOpts {
    void (*S32_alpha_D32_filter_DX)(const SkBitmapProcState&, const uint32_t*, int, SkPMColor*)
        = sample_proc_trampoline<skia_rs_bps_s32_alpha_d32_filter_dx>;
#if defined(SK_ARM_HAS_NEON)
    void (*S32_alpha_D32_filter_DXDY)(const SkBitmapProcState&, const uint32_t*, int, SkPMColor*)
        = sample_proc_trampoline<skia_rs_bps_s32_alpha_d32_filter_dxdy>;
#else
    void (*S32_alpha_D32_filter_DXDY)(const SkBitmapProcState&, const uint32_t*, int, SkPMColor*)
        = nullptr;
#endif
    void Init_BitmapProcState() {}
}  // namespace SkOpts

SkBitmapProcState::SkBitmapProcState(const SkImage_Base* image, SkTileMode tmx, SkTileMode tmy)
    : fImage(image), fTileModeX(tmx), fTileModeY(tmy) {}

bool SkBitmapProcState::init(const SkMatrix& inv, SkAlpha paintAlpha, const SkSamplingOptions& sampling) {
    SkASSERT(!inv.hasPerspective() && (SkOpts::S32_alpha_D32_filter_DXDY || inv.isScaleTranslate()));
    SkASSERT(!sampling.isAniso() && !sampling.useCubic && sampling.mipmap != SkMipmapMode::kLinear);
    fPixmap.reset();
    fBilerp = false;
    auto* access = SkMipmapAccessor::Make(&fAlloc, (const SkImage*)fImage, inv, sampling.mipmap);
    if (!access) return false;
    std::tie(fPixmap, fInvMatrix) = access->level();
    fInvMatrix.preConcat(inv);
    fPaintAlpha = paintAlpha;
    fBilerp = sampling.filter == SkFilterMode::kLinear;
    SkASSERT(fPixmap.addr());
    skia_rs_bps_init_adjust_matrix_and_bilerp(
            as_mat(&fInvMatrix), fPixmap.width(), fPixmap.height(),
            static_cast<int32_t>(fTileModeX), static_cast<int32_t>(fTileModeY), &fBilerp);
    return true;
}

bool SkBitmapProcState::chooseProcs() {
    SkASSERT(!fInvMatrix.hasPerspective() && fPixmap.colorType() == kN32_SkColorType &&
             fTileModeX != SkTileMode::kDecal);
    ChooseProcsResult res{};
    skia_rs_bps_choose_procs(
            as_mat(&fInvMatrix), static_cast<int32_t>(fPixmap.colorType()),
            static_cast<int32_t>(kN32_SkColorType), fPixmap.width(), fPixmap.height(),
            static_cast<int32_t>(fTileModeX), static_cast<int32_t>(fTileModeY),
            fBilerp, fPaintAlpha, fFilterOneX, fFilterOneY, &res);
    fInvSx = res.inv_sx;
    fInvKy = res.inv_ky;
    fFilterOneX = res.filter_one_x;
    fFilterOneY = res.filter_one_y;
    fAlphaScale = res.alpha_scale;
    fMatrixProc = kind_to_matrix_proc(res.matrix_proc);
    SkASSERT(fMatrixProc);
    if (res.is_scale_translate) {
        fSampleProc32 = fBilerp ? SkOpts::S32_alpha_D32_filter_DX
                                : sample_proc_trampoline<skia_rs_bps_s32_alpha_d32_nofilter_dx>;
    } else {
        fSampleProc32 = fBilerp ? SkOpts::S32_alpha_D32_filter_DXDY
                                : sample_proc_trampoline<skia_rs_bps_s32_alpha_d32_nofilter_dxdy>;
    }
    SkASSERT(fSampleProc32);
    fShaderProc32 = kind_to_shader_proc(res.shader_proc);
    return true;
}

bool SkBitmapProcState::setupForTranslate() {
    int32_t fx = 0, fy = 0;
    if (!skia_rs_bps_setup_for_translate(as_mat(&fInvMatrix), fBilerp, fFilterOneX, fFilterOneY, &fx, &fy)) {
        return false;
    }
    fFilterOneX = fx;
    fFilterOneY = fy;
    return true;
}

SkBitmapProcState::ShaderProc32 SkBitmapProcState::chooseShaderProc32() {
    return kind_to_shader_proc(skia_rs_bps_choose_shader_proc32(
            as_mat(&fInvMatrix), static_cast<int32_t>(fPixmap.colorType()),
            static_cast<int32_t>(kN32_SkColorType), fPixmap.width(),
            static_cast<int32_t>(fTileModeX), static_cast<int32_t>(fTileModeY),
            fBilerp, fAlphaScale, &fFilterOneX, &fFilterOneY));
}

SkBitmapProcState::MatrixProc SkBitmapProcState::chooseMatrixProc(bool translate_only_matrix) {
    SkASSERT(!fInvMatrix.hasPerspective() && fTileModeX != SkTileMode::kDecal && fTileModeX == fTileModeY);
    return kind_to_matrix_proc(skia_rs_bps_choose_matrix_proc(
            as_mat(&fInvMatrix), fPixmap.width(), fPixmap.height(),
            static_cast<int32_t>(fTileModeX), static_cast<int32_t>(fTileModeY),
            fBilerp, translate_only_matrix, &fFilterOneX, &fFilterOneY));
}

#ifdef SK_DEBUG
void SkBitmapProcState::DebugMatrixProc(const SkBitmapProcState& state, uint32_t bitmapXY[],
                                        int count, int x, int y) {
    SkASSERT(bitmapXY && count > 0);
    state.fMatrixProc(state, bitmapXY, count, x, y);
    SkASSERT(skia_rs_bps_validate_matrix_proc_output(
            bitmapXY, static_cast<size_t>(count), static_cast<uint32_t>(state.fPixmap.width()),
            static_cast<uint32_t>(state.fPixmap.height()), state.fInvMatrix.isScaleTranslate(), state.fBilerp));
}
SkBitmapProcState::MatrixProc SkBitmapProcState::getMatrixProc() const { return DebugMatrixProc; }
#endif

int SkBitmapProcState::maxCountForBufferSize(size_t bufferSize) const {
    return skia_rs_bps_max_count_for_buffer_size(bufferSize, fInvMatrix.isScaleTranslate(), fBilerp);
}

uint32_t sktests::pack_clamp(SkFixed f, unsigned max) { return skia_rs_bps_pack_clamp(f, max); }
uint32_t sktests::pack_repeat(SkFixed f, unsigned max, size_t width) { return skia_rs_bps_pack_repeat(f, max, width); }
uint32_t sktests::pack_mirror(SkFixed f, unsigned max, size_t width) { return skia_rs_bps_pack_mirror(f, max, width); }
