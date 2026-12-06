/*
 * Thin C++ bridge for `src/encode/SkICC.cpp`.
 */

#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/encode/SkICC.h"
#include "include/private/SkHdrMetadata.h"
#include "modules/skcms/skcms.h"
#include "src/rust_bridge/gen/skia_rs_codec_meta.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

namespace {

#ifndef SKIA_RS_U_sk_sp_SkData_anonymous_take_meta_bytes_SkiaRsMet_a0b32c
#define SKIA_RS_U_sk_sp_SkData_anonymous_take_meta_bytes_SkiaRsMet_a0b32c
sk_sp<SkData> take_meta_bytes(SkiaRsMetaBytes buf) {
    if (!buf.ptr) {
        return SkData::MakeEmpty();
    }
    sk_sp<SkData> data = SkData::MakeWithCopy(buf.ptr, buf.len);
    skia_rs_codec_meta_free_bytes(buf);
    return data;
}
#endif

SkiaRsIccCurve curve_to_ffi(const skcms_Curve& c) {
    SkiaRsIccCurve out{};
    out.table_entries = c.table_entries;
    if (c.table_entries > 0) {
        out.table_16 = c.table_16;
    } else {
        std::memcpy(&out.parametric, &c.parametric, sizeof(out.parametric));
    }
    return out;
}

void fill_lut_stage(SkiaRsIccLutStage& dst,
                    const skcms_Curve bCurves[3],
                    bool hasA,
                    const skcms_Curve aCurves[3],
                    const uint8_t gridPoints[3],
                    const uint8_t* grid16,
                    bool hasMatrix,
                    const skcms_Curve mCurves[3],
                    const skcms_Matrix3x4& matrix) {
    for (int i = 0; i < 3; ++i) {
        dst.b_curves[i] = curve_to_ffi(bCurves[i]);
    }
    if (hasA) {
        dst.has_a_curves = dst.has_grid = true;
        for (int i = 0; i < 3; ++i) {
            dst.a_curves[i] = curve_to_ffi(aCurves[i]);
            dst.grid_points[i] = gridPoints[i];
        }
        dst.grid_16 = grid16;
    }
    if (hasMatrix) {
        dst.has_matrix = true;
        for (int i = 0; i < 3; ++i) {
            dst.m_curves[i] = curve_to_ffi(mCurves[i]);
            std::memcpy(dst.matrix[i], matrix.vals[i], sizeof(dst.matrix[i]));
        }
    }
}

}  // namespace

sk_sp<SkData> SkWriteICCProfile(const skcms_ICCProfile* profile, const char* desc) {
    SkiaRsIccProfileDesc raw{};
    raw.data_color_space = profile->data_color_space;
    raw.pcs = profile->pcs;

    raw.has_to_xyzd50 = profile->has_toXYZD50;
    if (profile->has_toXYZD50) {
        std::memcpy(&raw.to_xyzd50, &profile->toXYZD50, sizeof(raw.to_xyzd50));
    }

    raw.has_trc = profile->has_trc;
    if (profile->has_trc) {
        for (int i = 0; i < 3; ++i) {
            raw.trc[i] = curve_to_ffi(profile->trc[i]);
        }
        raw.trc1_same_as_0 =
                std::memcmp(&profile->trc[1], &profile->trc[0], sizeof(profile->trc[0])) == 0;
        raw.trc2_same_as_1 =
                std::memcmp(&profile->trc[2], &profile->trc[1], sizeof(profile->trc[1])) == 0;
    }

    raw.has_cicp = profile->has_CICP;
    if (profile->has_CICP) {
        raw.cicp[0] = profile->CICP.color_primaries;
        raw.cicp[1] = profile->CICP.transfer_characteristics;
        raw.cicp[2] = profile->CICP.matrix_coefficients;
        raw.cicp[3] = profile->CICP.video_full_range_flag;
    }

    raw.has_hagc = profile->has_HAGC;
    if (profile->has_HAGC) {
        raw.hagc_ptr = profile->HAGC.buffer;
        raw.hagc_len = profile->HAGC.size;
    }

    raw.has_a2b = profile->has_A2B;
    if (profile->has_A2B) {
        const auto& a2b = profile->A2B;
        fill_lut_stage(raw.a2b, a2b.output_curves, a2b.input_channels != 0, a2b.input_curves,
                       a2b.grid_points, a2b.grid_16, a2b.matrix_channels != 0, a2b.matrix_curves,
                       a2b.matrix);
    }

    raw.has_b2a = profile->has_B2A;
    if (profile->has_B2A) {
        const auto& b2a = profile->B2A;
        fill_lut_stage(raw.b2a, b2a.input_curves, b2a.output_channels != 0, b2a.output_curves,
                       b2a.grid_points, b2a.grid_16, b2a.matrix_channels != 0, b2a.matrix_curves,
                       b2a.matrix);
    }

    SkiaRsMetaBytes out{};
    skia_rs_icc_write_profile(&raw, desc, &out);
    return take_meta_bytes(out);
}

sk_sp<SkData> SkWriteICCProfile(const SkColorSpace* colorSpace,
                                const skhdr::Metadata* hdrMetadata) {
    if (!colorSpace) {
        return nullptr;
    }
    skcms_TransferFunction fn;
    skcms_Matrix3x3 toXYZD50;
    colorSpace->transferFn(&fn);
    colorSpace->toXYZD50(&toXYZD50);

    sk_sp<const SkData> agtm = hdrMetadata ? hdrMetadata->getSerializedAgtm() : nullptr;
    SkiaRsMetaBytes out{};
    skia_rs_icc_write_from_color_space(reinterpret_cast<const TransferFunction*>(&fn),
                                       reinterpret_cast<const Matrix3x3*>(&toXYZD50),
                                       (agtm && !agtm->empty()) ? agtm->bytes() : nullptr,
                                       (agtm && !agtm->empty()) ? agtm->size() : 0,
                                       &out);
    return take_meta_bytes(out);
}

sk_sp<SkData> SkWriteICCProfile(const skcms_TransferFunction& fn,
                                const skcms_Matrix3x3& toXYZD50) {
    return SkWriteICCProfile(SkColorSpace::MakeRGB(fn, toXYZD50).get(), nullptr);
}
