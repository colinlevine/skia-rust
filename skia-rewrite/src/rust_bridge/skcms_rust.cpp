/*
 * Safe Rust bridge for:
 *   modules/skcms/skcms.cc
 *   modules/skcms/src/skcms_TransformBaseline.cc
 *   modules/skcms/src/skcms_TransformHsw.cc
 *   modules/skcms/src/skcms_TransformSkx.cc
 * (Phase 5.1 skia-rs-skcms).
 */

#include "../../modules/skcms/src/skcms_public.h"
#include "../../modules/skcms/src/skcms_internals.h"

#include <cstddef>
#include <cstdint>

// Compile-time ABI layout verification matching `skia-rs-ffi/src/skcms.rs`.
static_assert(sizeof(skcms_Matrix3x3) == 36);
static_assert(sizeof(skcms_Matrix3x4) == 48);
static_assert(sizeof(skcms_TransferFunction) == 28);
static_assert(sizeof(skcms_CICP) == 4);
static_assert(offsetof(skcms_Curve, table_entries) == 0);
static_assert(offsetof(skcms_Curve, parametric) == 4);

static_assert(static_cast<int>(skcms_TFType_Invalid) == 0);
static_assert(static_cast<int>(skcms_TFType_sRGBish) == 1);
static_assert(static_cast<int>(skcms_TFType_PQish) == 2);
static_assert(static_cast<int>(skcms_TFType_HLGish) == 3);
static_assert(static_cast<int>(skcms_TFType_HLGinvish) == 4);
static_assert(static_cast<int>(skcms_TFType_PQ) == 5);
static_assert(static_cast<int>(skcms_TFType_HLG) == 6);

static_assert(static_cast<int>(skcms_PixelFormat_A_8) == 0);
static_assert(static_cast<int>(skcms_PixelFormat_RGB_hhh) == 30);
static_assert(static_cast<int>(skcms_PixelFormat_BGRA_10101010_XR) == 41);

static_assert(static_cast<int>(skcms_AlphaFormat_Opaque) == 0);
static_assert(static_cast<int>(skcms_AlphaFormat_Unpremul) == 1);
static_assert(static_cast<int>(skcms_AlphaFormat_PremulAsEncoded) == 2);

extern "C" {

float skia_rs_skcms_powf(float x, float y);
void skia_rs_skcms_disable_runtime_cpu_detection(void);

bool skia_rs_skcms_matrix3x3_invert(const skcms_Matrix3x3* src, skcms_Matrix3x3* dst);
skcms_Matrix3x3 skia_rs_skcms_matrix3x3_concat(const skcms_Matrix3x3* a, const skcms_Matrix3x3* b);
bool skia_rs_skcms_matrix3x3_isfinite(const skcms_Matrix3x3* m);
bool skia_rs_skcms_adapt_to_xyzd50(float wx, float wy, skcms_Matrix3x3* toXYZD50);
bool skia_rs_skcms_primaries_to_xyzd50(float rx, float ry,
                                       float gx, float gy,
                                       float bx, float by,
                                       float wx, float wy,
                                       skcms_Matrix3x3* toXYZD50);

float skia_rs_skcms_tf_eval(const skcms_TransferFunction* tf, float x);
bool skia_rs_skcms_tf_invert(const skcms_TransferFunction* src, skcms_TransferFunction* dst);
int32_t skia_rs_skcms_tf_get_type(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_is_srgbish(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_is_pqish(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_is_hlgish(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_is_pq(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_is_hlg(const skcms_TransferFunction* tf);
bool skia_rs_skcms_tf_make_pqish(skcms_TransferFunction* tf,
                                 float A, float B, float C,
                                 float D, float E, float F);
bool skia_rs_skcms_tf_make_scaled_hlgish(skcms_TransferFunction* tf,
                                         float K, float R, float G,
                                         float a, float b, float c);
void skia_rs_skcms_tf_make_pq(skcms_TransferFunction* tf,
                              float hdr_reference_white_luminance);
void skia_rs_skcms_tf_make_hlg(skcms_TransferFunction* tf,
                               float hdr_reference_white_luminance,
                               float peak_luminance,
                               float system_gamma);

const skcms_ICCProfile* skia_rs_skcms_srgb_profile(void);
const skcms_ICCProfile* skia_rs_skcms_xyzd50_profile(void);
const skcms_TransferFunction* skia_rs_skcms_srgb_transfer_function(void);
const skcms_TransferFunction* skia_rs_skcms_srgb_inverse_transfer_function(void);
const skcms_TransferFunction* skia_rs_skcms_identity_transfer_function(void);

float skia_rs_skcms_max_roundtrip_error(const skcms_Curve* curve,
                                        const skcms_TransferFunction* inv_tf);
bool skia_rs_skcms_are_approximate_inverses(const skcms_Curve* curve,
                                            const skcms_TransferFunction* inv_tf);
bool skia_rs_skcms_trcs_are_approximate_inverse(const skcms_ICCProfile* profile,
                                                const skcms_TransferFunction* inv_tf);
bool skia_rs_skcms_approximate_curve(const skcms_Curve* curve,
                                     skcms_TransferFunction* approx,
                                     float* max_error);

bool skia_rs_skcms_parse_with_a2b_priority(const void* buf, size_t len,
                                           const int priority[], int priorities,
                                           skcms_ICCProfile* profile);
void skia_rs_skcms_get_tag_by_index(const skcms_ICCProfile* profile,
                                    uint32_t idx, skcms_ICCTag* tag);
bool skia_rs_skcms_get_tag_by_signature(const skcms_ICCProfile* profile,
                                        uint32_t sig, skcms_ICCTag* tag);
bool skia_rs_skcms_get_chad(const skcms_ICCProfile* profile, skcms_Matrix3x3* m);
bool skia_rs_skcms_get_wtpt(const skcms_ICCProfile* profile, float xyz[3]);
int skia_rs_skcms_get_input_channel_count(const skcms_ICCProfile* profile);

bool skia_rs_skcms_approximately_equal_profiles(const skcms_ICCProfile* A,
                                                const skcms_ICCProfile* B);
bool skia_rs_skcms_transform(const void* src, uint32_t srcFmt, uint32_t srcAlpha,
                             const skcms_ICCProfile* srcProfile,
                             void* dst, uint32_t dstFmt, uint32_t dstAlpha,
                             const skcms_ICCProfile* dstProfile,
                             size_t npixels);
bool skia_rs_skcms_make_usable_as_destination(skcms_ICCProfile* profile);
bool skia_rs_skcms_make_usable_as_destination_with_single_curve(skcms_ICCProfile* profile);

// ============================================================================
// Public & Internal skcms C API implementations
// ============================================================================

const uint8_t skcms_252_random_bytes[252] = {
    8, 179, 128, 204, 253, 38, 134, 184, 68, 102, 32, 138, 99, 39, 169, 215,
    119, 26, 3, 223, 95, 239, 52, 132, 114, 74, 81, 234, 97, 116, 244, 205, 30,
    154, 173, 12, 51, 159, 122, 153, 61, 226, 236, 178, 229, 55, 181, 220, 191,
    194, 160, 126, 168, 82, 131, 18, 180, 245, 163, 22, 246, 69, 235, 252, 57,
    108, 14, 6, 152, 240, 255, 171, 242, 20, 227, 177, 238, 96, 85, 16, 211,
    70, 200, 149, 155, 146, 127, 145, 100, 151, 109, 19, 165, 208, 195, 164,
    137, 254, 182, 248, 64, 201, 45, 209, 5, 147, 207, 210, 113, 162, 83, 225,
    9, 31, 15, 231, 115, 37, 58, 53, 24, 49, 197, 56, 120, 172, 48, 21, 214,
    129, 111, 11, 50, 187, 196, 34, 60, 103, 71, 144, 47, 203, 77, 80, 232,
    140, 222, 250, 206, 166, 247, 139, 249, 221, 72, 106, 27, 199, 117, 54,
    219, 135, 118, 40, 79, 41, 251, 46, 93, 212, 92, 233, 148, 28, 121, 63,
    123, 158, 105, 59, 29, 42, 143, 23, 0, 107, 176, 87, 104, 183, 156, 193,
    189, 90, 188, 65, 190, 17, 198, 7, 186, 161, 1, 124, 78, 125, 170, 133,
    174, 218, 67, 157, 75, 101, 89, 217, 62, 33, 141, 228, 25, 35, 91, 230, 4,
    2, 13, 73, 86, 167, 237, 84, 243, 44, 185, 66, 130, 110, 150, 142, 216, 88,
    112, 36, 224, 136, 202, 76, 94, 98, 175, 213
};

float powf_(float x, float y) {
    return skia_rs_skcms_powf(x, y);
}

void skcms_DisableRuntimeCPUDetection(void) {
    skia_rs_skcms_disable_runtime_cpu_detection();
}

bool skcms_Matrix3x3_invert(const skcms_Matrix3x3* src, skcms_Matrix3x3* dst) {
    return skia_rs_skcms_matrix3x3_invert(src, dst);
}

skcms_Matrix3x3 skcms_Matrix3x3_concat(const skcms_Matrix3x3* A, const skcms_Matrix3x3* B) {
    return skia_rs_skcms_matrix3x3_concat(A, B);
}

bool skcms_Matrix3x3_isfinite(const skcms_Matrix3x3* m) {
    return skia_rs_skcms_matrix3x3_isfinite(m);
}

bool skcms_AdaptToXYZD50(float wx, float wy, skcms_Matrix3x3* toXYZD50) {
    return skia_rs_skcms_adapt_to_xyzd50(wx, wy, toXYZD50);
}

bool skcms_PrimariesToXYZD50(float rx, float ry,
                             float gx, float gy,
                             float bx, float by,
                             float wx, float wy,
                             skcms_Matrix3x3* toXYZD50) {
    return skia_rs_skcms_primaries_to_xyzd50(rx, ry, gx, gy, bx, by, wx, wy, toXYZD50);
}

float skcms_TransferFunction_eval(const skcms_TransferFunction* tf, float x) {
    return skia_rs_skcms_tf_eval(tf, x);
}

bool skcms_TransferFunction_invert(const skcms_TransferFunction* src, skcms_TransferFunction* dst) {
    return skia_rs_skcms_tf_invert(src, dst);
}

skcms_TFType skcms_TransferFunction_getType(const skcms_TransferFunction* tf) {
    return static_cast<skcms_TFType>(skia_rs_skcms_tf_get_type(tf));
}

bool skcms_TransferFunction_isSRGBish(const skcms_TransferFunction* tf) {
    return skia_rs_skcms_tf_is_srgbish(tf);
}

bool skcms_TransferFunction_isPQish(const skcms_TransferFunction* tf) {
    return skia_rs_skcms_tf_is_pqish(tf);
}

bool skcms_TransferFunction_isHLGish(const skcms_TransferFunction* tf) {
    return skia_rs_skcms_tf_is_hlgish(tf);
}

bool skcms_TransferFunction_isPQ(const skcms_TransferFunction* tf) {
    return skia_rs_skcms_tf_is_pq(tf);
}

bool skcms_TransferFunction_isHLG(const skcms_TransferFunction* tf) {
    return skia_rs_skcms_tf_is_hlg(tf);
}

bool skcms_TransferFunction_makePQish(skcms_TransferFunction* tf,
                                      float A, float B, float C,
                                      float D, float E, float F) {
    return skia_rs_skcms_tf_make_pqish(tf, A, B, C, D, E, F);
}

bool skcms_TransferFunction_makeScaledHLGish(skcms_TransferFunction* tf,
                                             float K, float R, float G,
                                             float a, float b, float c) {
    return skia_rs_skcms_tf_make_scaled_hlgish(tf, K, R, G, a, b, c);
}

void skcms_TransferFunction_makePQ(skcms_TransferFunction* tf,
                                   float hdr_reference_white_luminance) {
    skia_rs_skcms_tf_make_pq(tf, hdr_reference_white_luminance);
}

void skcms_TransferFunction_makeHLG(skcms_TransferFunction* tf,
                                    float hdr_reference_white_luminance,
                                    float peak_luminance,
                                    float system_gamma) {
    skia_rs_skcms_tf_make_hlg(tf, hdr_reference_white_luminance, peak_luminance, system_gamma);
}

const skcms_ICCProfile* skcms_sRGB_profile(void) {
    return skia_rs_skcms_srgb_profile();
}

const skcms_ICCProfile* skcms_XYZD50_profile(void) {
    return skia_rs_skcms_xyzd50_profile();
}

const skcms_TransferFunction* skcms_sRGB_TransferFunction(void) {
    return skia_rs_skcms_srgb_transfer_function();
}

const skcms_TransferFunction* skcms_sRGB_Inverse_TransferFunction(void) {
    return skia_rs_skcms_srgb_inverse_transfer_function();
}

const skcms_TransferFunction* skcms_Identity_TransferFunction(void) {
    return skia_rs_skcms_identity_transfer_function();
}

float skcms_MaxRoundtripError(const skcms_Curve* curve, const skcms_TransferFunction* inv_tf) {
    return skia_rs_skcms_max_roundtrip_error(curve, inv_tf);
}

bool skcms_AreApproximateInverses(const skcms_Curve* curve, const skcms_TransferFunction* inv_tf) {
    return skia_rs_skcms_are_approximate_inverses(curve, inv_tf);
}

bool skcms_TRCs_AreApproximateInverse(const skcms_ICCProfile* profile,
                                      const skcms_TransferFunction* inv_tf) {
    return skia_rs_skcms_trcs_are_approximate_inverse(profile, inv_tf);
}

bool skcms_ApproximateCurve(const skcms_Curve* curve,
                            skcms_TransferFunction* approx,
                            float* max_error) {
    return skia_rs_skcms_approximate_curve(curve, approx, max_error);
}

bool skcms_ParseWithA2BPriority(const void* buf, size_t len,
                                const int priority[], int priorities,
                                skcms_ICCProfile* profile) {
    return skia_rs_skcms_parse_with_a2b_priority(buf, len, priority, priorities, profile);
}

void skcms_GetTagByIndex(const skcms_ICCProfile* profile, uint32_t idx, skcms_ICCTag* tag) {
    skia_rs_skcms_get_tag_by_index(profile, idx, tag);
}

bool skcms_GetTagBySignature(const skcms_ICCProfile* profile, uint32_t sig, skcms_ICCTag* tag) {
    return skia_rs_skcms_get_tag_by_signature(profile, sig, tag);
}

bool skcms_GetCHAD(const skcms_ICCProfile* profile, skcms_Matrix3x3* m) {
    return skia_rs_skcms_get_chad(profile, m);
}

bool skcms_GetWTPT(const skcms_ICCProfile* profile, float xyz[3]) {
    return skia_rs_skcms_get_wtpt(profile, xyz);
}

int skcms_GetInputChannelCount(const skcms_ICCProfile* profile) {
    return skia_rs_skcms_get_input_channel_count(profile);
}

bool skcms_ApproximatelyEqualProfiles(const skcms_ICCProfile* A, const skcms_ICCProfile* B) {
    return skia_rs_skcms_approximately_equal_profiles(A, B);
}

bool skcms_Transform(const void*             src,
                     skcms_PixelFormat       srcFmt,
                     skcms_AlphaFormat       srcAlpha,
                     const skcms_ICCProfile* srcProfile,
                     void*                   dst,
                     skcms_PixelFormat       dstFmt,
                     skcms_AlphaFormat       dstAlpha,
                     const skcms_ICCProfile* dstProfile,
                     size_t                  npixels) {
    return skia_rs_skcms_transform(src,
                                   static_cast<uint32_t>(srcFmt),
                                   static_cast<uint32_t>(srcAlpha),
                                   srcProfile,
                                   dst,
                                   static_cast<uint32_t>(dstFmt),
                                   static_cast<uint32_t>(dstAlpha),
                                   dstProfile,
                                   npixels);
}

bool skcms_MakeUsableAsDestination(skcms_ICCProfile* profile) {
    return skia_rs_skcms_make_usable_as_destination(profile);
}

bool skcms_MakeUsableAsDestinationWithSingleCurve(skcms_ICCProfile* profile) {
    return skia_rs_skcms_make_usable_as_destination_with_single_curve(profile);
}

}  // extern "C"
