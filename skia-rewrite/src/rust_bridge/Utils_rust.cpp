/*
 * Safe Rust bridge for src/utils/{SkCamera,SkJSONWriter,SkParse,SkParseColor,
 * SkPatchUtils,SkPolyUtils,SkShaderUtils}.cpp (Phase 6A.6 skia-rs-utils).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkTypes.h"
#include "include/core/SkVertices.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTDArray.h"
#include "include/utils/SkCamera.h"
#include "include/utils/SkParse.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkConvertPixels.h"
#include "src/rust_bridge/gen/skia_rs_utils.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/utils/SkJSONWriter.h"
#include "src/utils/SkPatchUtils.h"
#include "src/utils/SkPolyUtils.h"
#include "src/utils/SkShaderUtils.h"

#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <string>

static_assert(sizeof(SkPoint) == sizeof(UtilsPoint));
static_assert(sizeof(SkPMColor4f) == sizeof(UtilsPMColor4f));

namespace {

inline UtilsV3 utils_bridge_to_v3(const SkV3& v) {
    return UtilsV3{v.x, v.y, v.z};
}

inline SkV3 utils_bridge_from_v3(const UtilsV3& v) {
    return SkV3{v.x, v.y, v.z};
}

inline UtilsPatch3D utils_bridge_to_patch3d(const SkPatch3D& p) {
    return UtilsPatch3D{
        utils_bridge_to_v3(p.fU),
        utils_bridge_to_v3(p.fV),
        utils_bridge_to_v3(p.fOrigin),
    };
}

inline void utils_bridge_from_patch3d(const UtilsPatch3D& src, SkPatch3D* dst) {
    dst->fU = utils_bridge_from_v3(src.u);
    dst->fV = utils_bridge_from_v3(src.v);
    dst->fOrigin = utils_bridge_from_v3(src.origin);
}

inline UtilsM44 utils_bridge_to_m44(const SkM44& m) {
    UtilsM44 out;
    m.getColMajor(out.mat);
    return out;
}

inline SkM44 utils_bridge_from_m44(const UtilsM44& m) {
    return SkM44::ColMajor(m.mat);
}

inline void utils_bridge_skcolor_to_float(SkPMColor4f* dst,
                                          const SkColor* src,
                                          int count,
                                          SkColorSpace* dstCS) {
    SkImageInfo srcInfo = SkImageInfo::Make(
            count, 1, kBGRA_8888_SkColorType, kUnpremul_SkAlphaType, SkColorSpace::MakeSRGB());
    SkImageInfo dstInfo = SkImageInfo::Make(
            count, 1, kRGBA_F32_SkColorType, kPremul_SkAlphaType, sk_ref_sp(dstCS));
    SkAssertResult(SkConvertPixels(dstInfo, dst, 0, srcInfo, src, 0));
}

inline void utils_bridge_float_to_skcolor(SkColor* dst,
                                          const SkPMColor4f* src,
                                          int count,
                                          SkColorSpace* srcCS) {
    SkImageInfo srcInfo = SkImageInfo::Make(
            count, 1, kRGBA_F32_SkColorType, kPremul_SkAlphaType, sk_ref_sp(srcCS));
    SkImageInfo dstInfo = SkImageInfo::Make(
            count, 1, kBGRA_8888_SkColorType, kUnpremul_SkAlphaType, SkColorSpace::MakeSRGB());
    SkAssertResult(SkConvertPixels(dstInfo, dst, 0, srcInfo, src, 0));
}

inline std::string utils_bridge_take_bytes(UtilsBytes* b) {
    if (!b) {
        return {};
    }
    const uint8_t* ptr = skia_rs_utils_bytes_data(b);
    size_t len = skia_rs_utils_bytes_len(b);
    std::string out(reinterpret_cast<const char*>(ptr), len);
    skia_rs_utils_bytes_free(b);
    return out;
}

void utils_bridge_visit_line_trampoline(int32_t lineNumber, const char* lineText, void* ctx) {
    auto* fn = static_cast<const std::function<void(int, const char*)>*>(ctx);
    (*fn)(lineNumber, lineText);
}

}  // namespace

// ===========================================================================
// 1. SkCamera.cpp
// ===========================================================================

SkPatch3D::SkPatch3D() {
    this->reset();
}

void SkPatch3D::reset() {
    UtilsPatch3D p;
    skia_rs_utils_patch3d_reset(&p);
    utils_bridge_from_patch3d(p, this);
}

void SkPatch3D::transform(const SkM44& m, SkPatch3D* dst) const {
    if (dst == nullptr) {
        dst = const_cast<SkPatch3D*>(this);
    }
    UtilsPatch3D src = utils_bridge_to_patch3d(*this);
    UtilsM44 fm = utils_bridge_to_m44(m);
    UtilsPatch3D out;
    skia_rs_utils_patch3d_transform(&src, &fm, &out);
    utils_bridge_from_patch3d(out, dst);
}

SkScalar SkPatch3D::dotWith(SkScalar dx, SkScalar dy, SkScalar dz) const {
    UtilsPatch3D p = utils_bridge_to_patch3d(*this);
    return skia_rs_utils_patch3d_dot_with(&p, dx, dy, dz);
}

SkCamera3D::SkCamera3D() {
    this->reset();
}

void SkCamera3D::reset() {
    UtilsCamera3D c;
    skia_rs_utils_camera3d_reset(&c);
    fLocation = utils_bridge_from_v3(c.location);
    fAxis = utils_bridge_from_v3(c.axis);
    fZenith = utils_bridge_from_v3(c.zenith);
    fObserver = utils_bridge_from_v3(c.observer);
    fNeedToUpdate = c.need_to_update;
}

void SkCamera3D::update() {
    fNeedToUpdate = true;
}

void SkCamera3D::doUpdate() const {
    UtilsCamera3D c;
    c.location = utils_bridge_to_v3(fLocation);
    c.axis = utils_bridge_to_v3(fAxis);
    c.zenith = utils_bridge_to_v3(fZenith);
    c.observer = utils_bridge_to_v3(fObserver);
    fOrientation.get9(c.orientation);
    c.need_to_update = fNeedToUpdate;

    skia_rs_utils_camera3d_do_update(&c);

    fOrientation.set9(c.orientation);
}

void SkCamera3D::patchToMatrix(const SkPatch3D& quilt, SkMatrix* matrix) const {
    UtilsCamera3D c;
    c.location = utils_bridge_to_v3(fLocation);
    c.axis = utils_bridge_to_v3(fAxis);
    c.zenith = utils_bridge_to_v3(fZenith);
    c.observer = utils_bridge_to_v3(fObserver);
    fOrientation.get9(c.orientation);
    c.need_to_update = fNeedToUpdate;

    UtilsPatch3D p = utils_bridge_to_patch3d(quilt);
    float out9[9];
    skia_rs_utils_camera3d_patch_to_matrix(&c, &p, out9);

    if (fNeedToUpdate) {
        fOrientation.set9(c.orientation);
        fNeedToUpdate = c.need_to_update;
    }
    matrix->set9(out9);
}

Sk3DView::Sk3DView() {
    fRec = &fInitialRec;
}

Sk3DView::~Sk3DView() {
    Rec* rec = fRec;
    while (rec != &fInitialRec) {
        Rec* next = rec->fNext;
        delete rec;
        rec = next;
    }
}

void Sk3DView::save() {
    Rec* rec = new Rec;
    rec->fNext = fRec;
    rec->fMatrix = fRec->fMatrix;
    fRec = rec;
}

void Sk3DView::restore() {
    SkASSERT(fRec != &fInitialRec);
    Rec* next = fRec->fNext;
    delete fRec;
    fRec = next;
}

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
void Sk3DView::setCameraLocation(SkScalar x, SkScalar y, SkScalar z) {
    SkScalar lz = z * 72.0f;
    fCamera.fLocation = {x * 72.0f, y * 72.0f, lz};
    fCamera.fObserver = {0, 0, lz};
    fCamera.update();
}

SkScalar Sk3DView::getCameraLocationX() const {
    return fCamera.fLocation.x / 72.0f;
}

SkScalar Sk3DView::getCameraLocationY() const {
    return fCamera.fLocation.y / 72.0f;
}

SkScalar Sk3DView::getCameraLocationZ() const {
    return fCamera.fLocation.z / 72.0f;
}
#endif

void Sk3DView::translate(SkScalar x, SkScalar y, SkScalar z) {
    UtilsM44 fm = utils_bridge_to_m44(fRec->fMatrix);
    skia_rs_utils_m44_pre_translate(&fm, x, y, z);
    fRec->fMatrix = utils_bridge_from_m44(fm);
}

void Sk3DView::rotateX(SkScalar deg) {
    UtilsM44 fm = utils_bridge_to_m44(fRec->fMatrix);
    skia_rs_utils_m44_pre_rotate_x(&fm, deg);
    fRec->fMatrix = utils_bridge_from_m44(fm);
}

void Sk3DView::rotateY(SkScalar deg) {
    UtilsM44 fm = utils_bridge_to_m44(fRec->fMatrix);
    skia_rs_utils_m44_pre_rotate_y(&fm, deg);
    fRec->fMatrix = utils_bridge_from_m44(fm);
}

void Sk3DView::rotateZ(SkScalar deg) {
    UtilsM44 fm = utils_bridge_to_m44(fRec->fMatrix);
    skia_rs_utils_m44_pre_rotate_z(&fm, deg);
    fRec->fMatrix = utils_bridge_from_m44(fm);
}

SkScalar Sk3DView::dotWithNormal(SkScalar x, SkScalar y, SkScalar z) const {
    SkPatch3D patch;
    patch.transform(fRec->fMatrix);
    return patch.dotWith(x, y, z);
}

void Sk3DView::getMatrix(SkMatrix* matrix) const {
    if (matrix != nullptr) {
        SkPatch3D patch;
        patch.transform(fRec->fMatrix);
        fCamera.patchToMatrix(patch, matrix);
    }
}

void Sk3DView::applyToCanvas(SkCanvas* canvas) const {
    SkMatrix matrix;
    this->getMatrix(&matrix);
    canvas->concat(matrix);
}

// ===========================================================================
// 2. SkJSONWriter.cpp
// ===========================================================================

void SkJSONWriter::appendS64(int64_t value) {
    this->beginValue();
    char buf[64];
    size_t len = skia_rs_utils_json_format_s64(value, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    this->write(buf, len);
}

void SkJSONWriter::appendU64(uint64_t value) {
    this->beginValue();
    char buf[64];
    size_t len = skia_rs_utils_json_format_u64(value, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    this->write(buf, len);
}

void SkJSONWriter::appendHexU64(uint64_t value) {
    this->beginValue();
    char buf[64];
    size_t len =
            skia_rs_utils_json_format_hex_u64(value, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    this->write(buf, len);
}

void SkJSONWriter::appendf(const char* fmt, ...) {
    const int kBufferSize = 1024;
    char buffer[kBufferSize];
    va_list argp;
    va_start(argp, fmt);
#ifdef SK_BUILD_FOR_WIN
    int length = _vsnprintf_s(buffer, kBufferSize, _TRUNCATE, fmt, argp);
#else
    int length = vsnprintf(buffer, kBufferSize, fmt, argp);
#endif
    SkASSERT(length >= 0 && length < kBufferSize);
    va_end(argp);
    this->write(buffer, length);
}

// ===========================================================================
// 3 & 4. SkParse.cpp & SkParseColor.cpp
// ===========================================================================

int SkParse::Count(const char str[]) {
    return skia_rs_utils_parse_count(str);
}

int SkParse::Count(const char str[], char separator) {
    return skia_rs_utils_parse_count_sep(str, separator);
}

const char* SkParse::FindHex(const char str[], uint32_t* value) {
    SkASSERT(str);
    return skia_rs_utils_parse_find_hex(str, value);
}

const char* SkParse::FindS32(const char str[], int32_t* value) {
    SkASSERT(str);
    return skia_rs_utils_parse_find_s32(str, value);
}

const char* SkParse::FindScalar(const char str[], SkScalar* value) {
    SkASSERT(str);
    return skia_rs_utils_parse_find_scalar(str, value);
}

const char* SkParse::FindScalars(const char str[], SkScalar value[], int count) {
    SkASSERT(count >= 0);
    return skia_rs_utils_parse_find_scalars(str, value, count);
}

bool SkParse::FindBool(const char str[], bool* value) {
    return skia_rs_utils_parse_find_bool(str, value);
}

int SkParse::FindList(const char target[], const char list[]) {
    return skia_rs_utils_parse_find_list(target, list);
}

const char* SkParse::FindNamedColor(const char* name, size_t len, SkColor* color) {
    return skia_rs_utils_parse_find_named_color(name, len, color);
}

const char* SkParse::FindColor(const char* value, SkColor* colorPtr) {
    return skia_rs_utils_parse_find_color(value, colorPtr);
}

// ===========================================================================
// 5. SkPatchUtils.cpp
// ===========================================================================

SkISize SkPatchUtils::GetLevelOfDetail(const SkPoint cubics[12], const SkMatrix* matrix) {
    UtilsMatrix fm;
    matrix->get9(fm.mat);
    UtilsISize sz = skia_rs_utils_patch_get_level_of_detail(
            reinterpret_cast<const UtilsPoint*>(cubics), &fm);
    return SkISize::Make(sz.width, sz.height);
}

void SkPatchUtils::GetTopCubic(const SkPoint cubics[12], SkPoint points[4]) {
    skia_rs_utils_patch_get_top_cubic(reinterpret_cast<const UtilsPoint*>(cubics),
                                      reinterpret_cast<UtilsPoint*>(points));
}

void SkPatchUtils::GetBottomCubic(const SkPoint cubics[12], SkPoint points[4]) {
    skia_rs_utils_patch_get_bottom_cubic(reinterpret_cast<const UtilsPoint*>(cubics),
                                         reinterpret_cast<UtilsPoint*>(points));
}

void SkPatchUtils::GetLeftCubic(const SkPoint cubics[12], SkPoint points[4]) {
    skia_rs_utils_patch_get_left_cubic(reinterpret_cast<const UtilsPoint*>(cubics),
                                       reinterpret_cast<UtilsPoint*>(points));
}

void SkPatchUtils::GetRightCubic(const SkPoint cubics[12], SkPoint points[4]) {
    skia_rs_utils_patch_get_right_cubic(reinterpret_cast<const UtilsPoint*>(cubics),
                                        reinterpret_cast<UtilsPoint*>(points));
}

sk_sp<SkVertices> SkPatchUtils::MakeVertices(const SkPoint cubics[12],
                                             const SkColor srcColors[4],
                                             const SkPoint srcTexCoords[4],
                                             int lodX,
                                             int lodY,
                                             SkColorSpace* colorSpace) {
    if (nullptr == cubics) {
        return nullptr;
    }
    UtilsPatchLodPlan plan;
    if (!skia_rs_utils_patch_compute_lod_plan(lodX, lodY, &plan)) {
        return nullptr;
    }

    if (!colorSpace) {
        colorSpace = sk_srgb_singleton();
    }

    uint32_t flags = 0;
    if (srcTexCoords) {
        flags |= SkVertices::kHasTexCoords_BuilderFlag;
    }
    if (srcColors) {
        flags |= SkVertices::kHasColors_BuilderFlag;
    }

    SkSTArenaAlloc<2048> alloc;
    SkPMColor4f* cornerColors = srcColors ? alloc.makeArray<SkPMColor4f>(4) : nullptr;
    SkPMColor4f* tmpColors = srcColors ? alloc.makeArray<SkPMColor4f>(plan.vertex_count) : nullptr;

    SkVertices::Builder builder(
            SkVertices::kTriangles_VertexMode, plan.vertex_count, plan.index_count, flags);

    if (cornerColors) {
        utils_bridge_skcolor_to_float(cornerColors, srcColors, kNumCorners, colorSpace);
    }

    skia_rs_utils_patch_fill_mesh(
            reinterpret_cast<const UtilsPoint*>(cubics),
            reinterpret_cast<const UtilsPMColor4f*>(cornerColors),
            reinterpret_cast<const UtilsPoint*>(srcTexCoords),
            plan.lod_x,
            plan.lod_y,
            reinterpret_cast<UtilsPoint*>(builder.positions()),
            reinterpret_cast<UtilsPMColor4f*>(tmpColors),
            reinterpret_cast<UtilsPoint*>(builder.texCoords()),
            builder.indices());

    if (tmpColors) {
        utils_bridge_float_to_skcolor(builder.colors(), tmpColors, plan.vertex_count, colorSpace);
    }
    return builder.detach();
}

// ===========================================================================
// 6. SkPolyUtils.cpp
// ===========================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

int SkGetPolygonWinding(const SkPoint* polygonVerts, int polygonSize) {
    return skia_rs_utils_poly_get_winding(reinterpret_cast<const UtilsPoint*>(polygonVerts),
                                          polygonSize);
}

bool SkIsConvexPolygon(const SkPoint* polygonVerts, int polygonSize) {
    return skia_rs_utils_poly_is_convex(reinterpret_cast<const UtilsPoint*>(polygonVerts),
                                        polygonSize);
}

bool SkIsSimplePolygon(const SkPoint* polygon, int polygonSize) {
    return skia_rs_utils_poly_is_simple(reinterpret_cast<const UtilsPoint*>(polygon), polygonSize);
}

bool SkComputeRadialSteps(const SkVector& v1,
                          const SkVector& v2,
                          SkScalar offset,
                          SkScalar* rotSin,
                          SkScalar* rotCos,
                          int* n) {
    return skia_rs_utils_poly_compute_radial_steps(
            UtilsPoint{v1.fX, v1.fY}, UtilsPoint{v2.fX, v2.fY}, offset, rotSin, rotCos, n);
}

bool SkInsetConvexPolygon(const SkPoint* inputPolygonVerts,
                          int inputPolygonSize,
                          SkScalar inset,
                          SkTDArray<SkPoint>* insetPolygon) {
    UtilsPolyOffsetOut* res = skia_rs_utils_poly_inset_convex(
            reinterpret_cast<const UtilsPoint*>(inputPolygonVerts), inputPolygonSize, inset);
    if (!res) {
        return false;
    }
    bool ok = skia_rs_utils_poly_offset_out_success(res);
    UtilsPolyOutputAction action = skia_rs_utils_poly_offset_out_action(res);
    if (action == UtilsPolyOutputAction_Replace) {
        insetPolygon->reset();
    }
    if (action == UtilsPolyOutputAction_Append || action == UtilsPolyOutputAction_Replace) {
        const UtilsPoint* pts = skia_rs_utils_poly_offset_out_points(res);
        size_t len = skia_rs_utils_poly_offset_out_points_len(res);
        if (len > 0) {
            SkPoint* dst = insetPolygon->append(static_cast<int>(len));
            memcpy(dst, pts, len * sizeof(SkPoint));
        }
    }
    skia_rs_utils_poly_offset_out_free(res);
    return ok;
}

bool SkOffsetSimplePolygon(const SkPoint* inputPolygonVerts,
                           int inputPolygonSize,
                           const SkRect& bounds,
                           SkScalar offset,
                           SkTDArray<SkPoint>* offsetPolygon,
                           SkTDArray<int>* polygonIndices) {
    UtilsRect fb{bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom};
    UtilsPolyOffsetOut* res = skia_rs_utils_poly_offset_simple(
            reinterpret_cast<const UtilsPoint*>(inputPolygonVerts),
            inputPolygonSize,
            fb,
            offset,
            polygonIndices != nullptr);
    if (!res) {
        return false;
    }
    bool ok = skia_rs_utils_poly_offset_out_success(res);
    UtilsPolyOutputAction action = skia_rs_utils_poly_offset_out_action(res);
    if (action == UtilsPolyOutputAction_Replace) {
        offsetPolygon->reset();
    }
    if (action == UtilsPolyOutputAction_Append || action == UtilsPolyOutputAction_Replace) {
        const UtilsPoint* pts = skia_rs_utils_poly_offset_out_points(res);
        size_t len = skia_rs_utils_poly_offset_out_points_len(res);
        if (len > 0) {
            SkPoint* dst = offsetPolygon->append(static_cast<int>(len));
            memcpy(dst, pts, len * sizeof(SkPoint));
        }
        if (polygonIndices) {
            const int32_t* idxs = skia_rs_utils_poly_offset_out_indices(res);
            size_t ilen = skia_rs_utils_poly_offset_out_indices_len(res);
            if (ilen > 0) {
                int* dst = polygonIndices->append(static_cast<int>(ilen));
                memcpy(dst, idxs, ilen * sizeof(int));
            }
        }
    }
    skia_rs_utils_poly_offset_out_free(res);
    return ok;
}

bool SkTriangulateSimplePolygon(const SkPoint* polygonVerts,
                                uint16_t* indexMap,
                                int polygonSize,
                                SkTDArray<uint16_t>* triangleIndices) {
    UtilsTriangulateOut* res = skia_rs_utils_poly_triangulate(
            reinterpret_cast<const UtilsPoint*>(polygonVerts), indexMap, polygonSize);
    if (!res) {
        return false;
    }
    bool ok = skia_rs_utils_poly_triangulate_out_success(res);
    const uint16_t* idxs = skia_rs_utils_poly_triangulate_out_indices(res);
    size_t len = skia_rs_utils_poly_triangulate_out_indices_len(res);
    if (len > 0) {
        uint16_t* dst = triangleIndices->append(static_cast<int>(len));
        memcpy(dst, idxs, len * sizeof(uint16_t));
    }
    skia_rs_utils_poly_triangulate_out_free(res);
    return ok;
}

#endif  // !defined(SK_ENABLE_OPTIMIZE_SIZE)

// ===========================================================================
// 7. SkShaderUtils.cpp
// ===========================================================================

namespace SkShaderUtils {

std::string PrettyPrint(const std::string& string) {
    UtilsBytes* b = skia_rs_utils_shader_pretty_print(
            reinterpret_cast<const uint8_t*>(string.data()), string.size());
    return utils_bridge_take_bytes(b);
}

void VisitLineByLine(const std::string& text,
                     const std::function<void(int lineNumber, const char* lineText)>& visitFn) {
    skia_rs_utils_shader_visit_lines(
            reinterpret_cast<const uint8_t*>(text.data()),
            text.size(),
            utils_bridge_visit_line_trampoline,
            const_cast<void*>(static_cast<const void*>(&visitFn)));
}

std::string SpirvAsHexStream(SkSpan<const uint32_t> spirv) {
    UtilsBytes* b = skia_rs_utils_shader_spirv_as_hex_stream(spirv.data(), spirv.size());
    return utils_bridge_take_bytes(b);
}

std::string BuildShaderErrorMessage(const char* shader, const char* errors) {
    UtilsBytes* b = skia_rs_utils_shader_build_error_message(shader, errors);
    return utils_bridge_take_bytes(b);
}

void PrintShaderBanner(SkSL::ProgramKind programKind) {
    const char* typeName =
            skia_rs_utils_shader_banner_type_name(static_cast<int8_t>(programKind));
    SkDebugf("---- %s shader ----------------------------------------------------\n", typeName);
}

}  // namespace SkShaderUtils
