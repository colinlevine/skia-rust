/*
 * Safe Rust bridge for all 17 library core & animator source files in modules/skottie/
 * (Phase 5.16 `skia-rs-skottie-core`, modules/skottie:skottie):
 *
 *   src/BlendModes.cpp
 *   src/Camera.cpp
 *   src/Composition.cpp
 *   src/Layer.cpp
 *   src/Path.cpp
 *   src/Skottie.cpp
 *   src/SkottieJson.cpp
 *   src/SkottieProperty.cpp
 *   src/SlotManager.cpp
 *   src/Transform.cpp
 *   src/animator/Animator.cpp
 *   src/animator/KeyframeAnimator.cpp
 *   src/animator/ScalarKeyframeAnimator.cpp
 *   src/animator/ShapeKeyframeAnimator.cpp
 *   src/animator/TextKeyframeAnimator.cpp
 *   src/animator/Vec2KeyframeAnimator.cpp
 *   src/animator/VectorKeyframeAnimator.cpp
 *
 * All blend-mode resolution, keyframe binary search & cubic-bezier easing,
 * scalar/vec2/vector/shape/color interpolation, spatial curve power-reduction &
 * extrapolation, 2D/3D layer transforms, 3D camera projection/look-at matrices,
 * layer in/out & mask/matte/timing logic, and integral JSON bounds checking
 * execute in safe `#![forbid(unsafe_code)]` Rust (`skia-rs-skottie-core`).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkContourMeasure.h"
#include "include/core/SkCubicMap.h"
#include "include/core/SkData.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkImage.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/include/SlotManager.h"
#include "modules/skottie/src/Adapter.h"
#include "modules/skottie/src/Camera.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/Layer.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/Transform.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/animator/KeyframeAnimator.h"
#include "modules/skottie/src/animator/VectorKeyframeAnimator.h"
#include "modules/skottie/src/effects/Effects.h"
#include "modules/skottie/src/text/TextAdapter.h"
#include "modules/skottie/src/text/TextValue.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGClipEffect.h"
#include "modules/sksg/include/SkSGDraw.h"
#include "modules/sksg/include/SkSGGeometryNode.h"
#include "modules/sksg/include/SkSGGroup.h"
#include "modules/sksg/include/SkSGMaskEffect.h"
#include "modules/sksg/include/SkSGMerge.h"
#include "modules/sksg/include/SkSGOpacityEffect.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGPath.h"
#include "modules/sksg/include/SkSGRect.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTraceEvent.h"

#include <algorithm>
#include <array>
#include <chrono>
#include <cmath>
#include <cstdarg>
#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <functional>
#include <limits>
#include <memory>
#include <ratio>
#include <string>
#include <utility>
#include <vector>

namespace {

struct SkiaRsCubicMapRaw {
    float coeff[3][2];
    int32_t map_type;
};

struct SkiaRsKeyframeRec {
    float t;
    uint32_t val_bits;
    uint32_t mapping;
};

struct SkiaRsLerpInfo {
    float weight;
    uint32_t v0_bits;
    uint32_t v1_bits;
};

struct SkiaRsTransform2DParams {
    float anchor_point[2];
    float position[2];
    float scale[2];
    float rotation;
    float skew;
    float skew_axis;
    float orientation;
};

struct SkiaRsTransform3DParams {
    float anchor_point[3];
    float position[3];
    float scale[3];
    float orientation[3];
    float rx;
    float ry;
    float rz;
};

struct SkiaRsMaskModeResolution {
    uint8_t status;
    uint32_t blend_mode;
    uint32_t merge_mode;
    bool inverted;
};

struct SkiaRsAnimationTiming {
    float in_point;
    float out_point;
    float duration;
    float fps;
};

static_assert(sizeof(SkiaRsCubicMapRaw) == sizeof(SkCubicMap),
              "SkCubicMap layout mismatch with Rust CubicMapRaw");
static_assert(sizeof(SkiaRsKeyframeRec) == sizeof(skottie::internal::Keyframe),
              "Keyframe layout mismatch with Rust KeyframeRec");

using SkiaRsShapeCmdCb = void (*)(void*, uint8_t, float, float, float, float, float, float);

} // namespace

extern "C" {

uint8_t skia_rs_skottie_core_resolve_blend_mode(size_t mode, uint32_t* out_sk_blend_mode);
const uint8_t* skia_rs_skottie_core_hard_mix_sksl(size_t* out_len);

uint32_t skia_rs_skottie_core_classify_mapping(bool is_hold, bool has_handles,
                                               float c0_x, float c0_y, float c1_x, float c1_y,
                                               float prev_c0_x, float prev_c0_y,
                                               float prev_c1_x, float prev_c1_y,
                                               size_t cm_count, bool* out_append,
                                               SkiaRsCubicMapRaw* out_cm);
size_t skia_rs_skottie_core_find_segment(const SkiaRsKeyframeRec* kfs, size_t count, float t);
float skia_rs_skottie_core_compute_weight(const SkiaRsKeyframeRec* kf0,
                                          const SkiaRsKeyframeRec* kf1,
                                          float t,
                                          const SkiaRsCubicMapRaw* cms,
                                          size_t cm_count);
SkiaRsLerpInfo skia_rs_skottie_core_get_lerp_info(const SkiaRsKeyframeRec* kfs,
                                                  size_t kf_count,
                                                  const SkiaRsCubicMapRaw* cms,
                                                  size_t cm_count,
                                                  size_t* cached_seg_idx,
                                                  float t);
bool skia_rs_skottie_core_kf_value_equals(uint32_t a_bits, uint32_t b_bits, bool is_scalar);
bool skia_rs_skottie_core_lerp_scalar(float v0, float v1, float weight, float* target);
bool skia_rs_skottie_core_lerp_vector(const float* v0, const float* v1, size_t len,
                                      float weight, bool is_constant, float* dst);
bool skia_rs_skottie_core_apply_vector_expression(const float* result, size_t result_len,
                                                  float* dst, size_t dst_len);
bool skia_rs_skottie_core_validate_vector_storage(size_t vec_len, size_t kf_count,
                                                  size_t* out_total);
SkiaRsLerpInfo skia_rs_skottie_core_vec2_adjust_for_rotation(SkiaRsLerpInfo lerp,
                                                             size_t values_len,
                                                             bool track_rotation);
void skia_rs_skottie_core_vec2_extrapolate_spatial(float pos[2], const float tan[2],
                                                   float path_len, float weight);
float skia_rs_skottie_core_vec2_tangent_to_degrees(float tx, float ty);
bool skia_rs_skottie_core_vec2_needs_spatial_curve(float prev_x, float prev_y,
                                                   float curr_x, float curr_y,
                                                   float to_x, float to_y,
                                                   float ti_x, float ti_y);
void skia_rs_skottie_core_vector_to_v3(const float* data, size_t len, float out_v3[3]);
void skia_rs_skottie_core_color_to_rgba4f(const float* data, size_t len, float out_rgba[4]);

size_t skia_rs_skottie_core_shape_encoding_len(size_t vertex_count);
void skia_rs_skottie_core_decode_shape(const float* encoded, size_t encoded_len,
                                       SkiaRsShapeCmdCb cb, void* ctx);

void skia_rs_skottie_core_compute_transform_2d(const SkiaRsTransform2DParams* params,
                                               float out_mat9[9]);
void skia_rs_skottie_core_compute_3d_rotation(const float orient[3],
                                              float rx, float ry, float rz,
                                              float out_rot[3]);
void skia_rs_skottie_core_compute_transform_3d(const SkiaRsTransform3DParams* params,
                                               float out_mat16[16]);
bool skia_rs_skottie_core_m44_is_identity(const float mat16[16]);

void skia_rs_skottie_core_compute_camera_poi(uint8_t camera_type,
                                             const float pos[3],
                                             const float anchor[3],
                                             float out_poi[3]);
void skia_rs_skottie_core_compute_camera_matrix(const float pos[3],
                                                const float poi[3],
                                                const float rot[3],
                                                float viewport_w,
                                                float viewport_h,
                                                float zoom,
                                                float out_mat16[16]);
void skia_rs_skottie_core_default_camera_matrix(float viewport_w, float viewport_h,
                                                float out_mat16[16]);

uint8_t skia_rs_skottie_core_layer_build_info(int32_t layer_type, uint32_t* out_flags);
bool skia_rs_skottie_core_is_camera_layer(int32_t layer_type);
bool skia_rs_skottie_core_is_layer_active(float t, float in_point, float out_point);
SkiaRsMaskModeResolution skia_rs_skottie_core_resolve_mask_mode(uint8_t mode,
                                                                bool raw_inverted,
                                                                bool is_first_mask);
bool skia_rs_skottie_core_mask_requires_isolation(uint32_t blend_mode);
void skia_rs_skottie_core_mask_feather_to_sigma(float fx, float fy, float* out_sx, float* out_sy);
bool skia_rs_skottie_core_resolve_track_matte_mode(size_t matte_mode, uint32_t* out_mode);
bool skia_rs_skottie_core_validate_animation_params(float width, float height, float fps,
                                                    float in_point, float out_point_raw,
                                                    SkiaRsAnimationTiming* out_timing);
float skia_rs_skottie_core_compute_seek_frame_time(double t, double in_point, double out_point);
bool skia_rs_skottie_core_compute_marker_range(float time, float duration,
                                               float frame_rate, float anim_duration,
                                               float* out_t0, float* out_t1);

bool skia_rs_skottie_core_parse_i32_from_f64(double dbl, int32_t* out_val);
bool skia_rs_skottie_core_parse_usize_from_f64(double dbl, size_t* out_val);
float skia_rs_skottie_core_opacity_to_percent(float alpha);
float skia_rs_skottie_core_percent_to_opacity(float pct);

} // extern "C"

// ============================================================================
// 1. SkottieJson.cpp
// ============================================================================

namespace skottie {

using namespace skjson;

template <>
bool Parse<SkScalar>(const Value& v, SkScalar* s) {
    if (const skjson::ArrayValue* array = v) {
        if (array->size() > 0) {
            return Parse((*array)[0], s);
        }
    }

    if (const skjson::NumberValue* num = v) {
        *s = static_cast<SkScalar>(**num);
        return true;
    }

    return false;
}

template <>
bool Parse<bool>(const Value& v, bool* b) {
    switch (v.getType()) {
    case Value::Type::kNumber:
        *b = SkToBool(*v.as<NumberValue>());
        return true;
    case Value::Type::kBool:
        *b = *v.as<BoolValue>();
        return true;
    default:
        break;
    }

    return false;
}

template <>
bool Parse<int>(const Value& v, int* i) {
    if (const skjson::NumberValue* num = v) {
        int32_t val = 0;
        if (skia_rs_skottie_core_parse_i32_from_f64(**num, &val)) {
            *i = static_cast<int>(val);
            return true;
        }
    }
    return false;
}

template <>
bool Parse<size_t>(const Value& v, size_t* sz) {
    if (const skjson::NumberValue* num = v) {
        return skia_rs_skottie_core_parse_usize_from_f64(**num, sz);
    }
    return false;
}

template <>
bool Parse<SkString>(const Value& v, SkString* s) {
    if (const skjson::StringValue* sv = v) {
        s->set(sv->begin(), sv->size());
        return true;
    }

    return false;
}

template <>
bool Parse<SkV2>(const Value& v, SkV2* v2) {
    if (!v.is<ArrayValue>()) {
        return false;
    }
    const auto& av = v.as<ArrayValue>();

    return av.size() >= 2
        && Parse<SkScalar>(av[0], &v2->x)
        && Parse<SkScalar>(av[1], &v2->y);
}

template <>
bool Parse<SkPoint>(const Value& v, SkPoint* pt) {
    if (!v.is<ObjectValue>()) {
        return false;
    }
    const auto& ov = v.as<ObjectValue>();

    return Parse<SkScalar>(ov["x"], &pt->fX)
        && Parse<SkScalar>(ov["y"], &pt->fY);
}

template <>
bool Parse<VectorValue>(const Value& v, VectorValue* vec) {
    if (!v.is<ArrayValue>()) {
        return false;
    }
    const auto& av = v.as<ArrayValue>();

    vec->resize(av.size());
    for (size_t i = 0; i < av.size(); ++i) {
        if (!Parse(av[i], vec->data() + i)) {
            return false;
        }
    }

    return true;
}

const skjson::StringValue* ParseSlotID(const skjson::ObjectValue* jobj) {
    if (jobj) {
        if (const skjson::StringValue* sid = (*jobj)["sid"]) {
            return sid;
        }
    }
    return nullptr;
}

} // namespace skottie

// ============================================================================
// 2. BlendModes.cpp
// ============================================================================

namespace skottie::internal {

namespace {

static sk_sp<SkBlender> hardMix() {
    static SkRuntimeEffect* hardMixEffect = [] {
        size_t len = 0;
        const uint8_t* ptr = skia_rs_skottie_core_hard_mix_sksl(&len);
        auto result = SkRuntimeEffect::MakeForBlender(
            SkString(reinterpret_cast<const char*>(ptr), len));
        return result.effect.release();
    }();
    return hardMixEffect->makeBlender(nullptr);
}

static sk_sp<SkBlender> get_blender(const skjson::ObjectValue& jobject,
                                    const AnimationBuilder* abuilder) {
    const size_t mode = ParseDefault<size_t>(jobject["bm"], 0);
    uint32_t sk_bm = 0;
    const uint8_t kind = skia_rs_skottie_core_resolve_blend_mode(mode, &sk_bm);
    switch (kind) {
    case 0: // Normal
        return nullptr;
    case 1: // Standard SkBlendMode
        return SkBlender::Mode(static_cast<SkBlendMode>(sk_bm));
    case 2: // HardMix
        return hardMix();
    default:
        abuilder->log(Logger::Level::kWarning, &jobject, "Unsupported blend mode %zu\n", mode);
        return nullptr;
    }
}

} // namespace

sk_sp<sksg::RenderNode> AnimationBuilder::attachBlendMode(const skjson::ObjectValue& jobject,
                                                          sk_sp<sksg::RenderNode> child) const {
    if (auto blender = get_blender(jobject, this)) {
        fHasNontrivialBlending = true;
        child = sksg::BlenderEffect::Make(std::move(child), std::move(blender));
    }

    return child;
}

} // namespace skottie::internal

// ============================================================================
// 3. Path.cpp
// ============================================================================

namespace skottie::internal {

namespace {

class PathAdapter final : public DiscardableAdapterBase<PathAdapter, sksg::Path> {
public:
    PathAdapter(const skjson::Value& jpath, const AnimationBuilder& abuilder)
        : INHERITED(sksg::Path::Make()) {
        this->bind(abuilder, jpath, fShape);
    }

private:
    void onSync() override {
        const auto& path_node = this->node();

        SkPath path = fShape;

        path.setFillType(path_node->getFillType());
        path.setIsVolatile(!this->isStatic());

        path_node->setPath(path);
    }

    ShapeValue fShape;

    using INHERITED = DiscardableAdapterBase<PathAdapter, sksg::Path>;
};

} // namespace

sk_sp<sksg::Path> AnimationBuilder::attachPath(const skjson::Value& jpath) const {
    return this->attachDiscardableAdapter<PathAdapter>(jpath, *this);
}

} // namespace skottie::internal

// ============================================================================
// 4. Transform.cpp
// ============================================================================

namespace skottie::internal {

TransformAdapter2D::TransformAdapter2D(const AnimationBuilder& abuilder,
                                       const skjson::ObjectValue* janchor_point,
                                       const skjson::ObjectValue* jposition,
                                       const skjson::ObjectValue* jscale,
                                       const skjson::ObjectValue* jrotation,
                                       const skjson::ObjectValue* jskew,
                                       const skjson::ObjectValue* jskew_axis,
                                       bool auto_orient)
    : INHERITED(sksg::Matrix<SkMatrix>::Make(SkMatrix::I())) {

    this->bind(abuilder, janchor_point, fAnchorPoint);
    this->bind(abuilder, jscale       , fScale);
    this->bind(abuilder, jrotation    , fRotation);
    this->bind(abuilder, jskew        , fSkew);
    this->bind(abuilder, jskew_axis   , fSkewAxis);

    this->bindAutoOrientable(abuilder, jposition, &fPosition,
                             auto_orient ? &fOrientation : nullptr);
}

TransformAdapter2D::~TransformAdapter2D() {}

void TransformAdapter2D::onSync() {
    this->node()->setMatrix(this->totalMatrix());
}

SkMatrix TransformAdapter2D::totalMatrix() const {
    const SkiaRsTransform2DParams params = {
        { fAnchorPoint.x, fAnchorPoint.y },
        { fPosition.x,    fPosition.y    },
        { fScale.x,       fScale.y       },
        fRotation,
        fSkew,
        fSkewAxis,
        fOrientation,
    };
    float mat9[9];
    skia_rs_skottie_core_compute_transform_2d(&params, mat9);
    SkMatrix m;
    m.set9(mat9);
    return m;
}

SkPoint TransformAdapter2D::getAnchorPoint() const {
    return { fAnchorPoint.x, fAnchorPoint.y };
}

void TransformAdapter2D::setAnchorPoint(const SkPoint& ap) {
    fAnchorPoint = { ap.x(), ap.y() };
    this->onSync();
}

SkPoint TransformAdapter2D::getPosition() const {
    return { fPosition.x, fPosition.y };
}

void TransformAdapter2D::setPosition(const SkPoint& p) {
    fPosition = { p.x(), p.y() };
    this->onSync();
}

SkVector TransformAdapter2D::getScale() const {
    return { fScale.x, fScale.y };
}

void TransformAdapter2D::setScale(const SkVector& s) {
    fScale = { s.x(), s.y() };
    this->onSync();
}

void TransformAdapter2D::setRotation(float r) {
    fRotation = r;
    this->onSync();
}

void TransformAdapter2D::setSkew(float sk) {
    fSkew = sk;
    this->onSync();
}

void TransformAdapter2D::setSkewAxis(float sa) {
    fSkewAxis = sa;
    this->onSync();
}

sk_sp<sksg::Transform> AnimationBuilder::attachMatrix2D(const skjson::ObjectValue& jtransform,
                                                        sk_sp<sksg::Transform> parent,
                                                        bool auto_orient) const {
    const auto* jrotation = &jtransform["r"];
    if (jrotation->is<skjson::NullValue>()) {
        jrotation = &jtransform["rz"];
    }

    auto adapter = TransformAdapter2D::Make(*this,
                                            jtransform["a"],
                                            jtransform["p"],
                                            jtransform["s"],
                                            *jrotation,
                                            jtransform["sk"],
                                            jtransform["sa"],
                                            auto_orient);
    SkASSERT(adapter);

    const auto dispatched = this->dispatchTransformProperty(adapter);

    if (adapter->isStatic()) {
        if (!dispatched && adapter->totalMatrix().isIdentity()) {
            return parent;
        }
        adapter->seek(0);
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }

    return sksg::Transform::MakeConcat(std::move(parent), adapter->node());
}

TransformAdapter3D::TransformAdapter3D(const skjson::ObjectValue& jtransform,
                                       const AnimationBuilder& abuilder)
    : INHERITED(sksg::Matrix<SkM44>::Make(SkM44())) {

    this->bind(abuilder, jtransform["a"],  fAnchorPoint);
    this->bind(abuilder, jtransform["p"],  fPosition);
    this->bind(abuilder, jtransform["s"],  fScale);

    this->bind(abuilder, jtransform["rx"], fRx);
    this->bind(abuilder, jtransform["ry"], fRy);
    this->bind(abuilder, jtransform["rz"], fRz);
    this->bind(abuilder, jtransform["or"], fOrientation);
}

TransformAdapter3D::~TransformAdapter3D() = default;

void TransformAdapter3D::onSync() {
    this->node()->setMatrix(this->totalMatrix());
}

SkV3 TransformAdapter3D::anchor_point() const {
    return fAnchorPoint;
}

SkV3 TransformAdapter3D::position() const {
    return fPosition;
}

SkV3 TransformAdapter3D::rotation() const {
    const SkV3 orient = static_cast<SkV3>(fOrientation);
    const float o[3] = { orient.x, orient.y, orient.z };
    float out[3];
    skia_rs_skottie_core_compute_3d_rotation(o, fRx, fRy, fRz, out);
    return { out[0], out[1], out[2] };
}

SkM44 TransformAdapter3D::totalMatrix() const {
    const SkV3 ap = this->anchor_point();
    const SkV3 pos = this->position();
    const SkV3 scl = static_cast<SkV3>(fScale);
    const SkV3 orient = static_cast<SkV3>(fOrientation);

    const SkiaRsTransform3DParams params = {
        { ap.x,     ap.y,     ap.z     },
        { pos.x,    pos.y,    pos.z    },
        { scl.x,    scl.y,    scl.z    },
        { orient.x, orient.y, orient.z },
        fRx,
        fRy,
        fRz,
    };
    float mat16[16];
    skia_rs_skottie_core_compute_transform_3d(&params, mat16);
    return SkM44::ColMajor(mat16);
}

sk_sp<sksg::Transform> AnimationBuilder::attachMatrix3D(const skjson::ObjectValue& jtransform,
                                                        sk_sp<sksg::Transform> parent,
                                                        bool /*TODO: auto_orient*/) const {
    auto adapter = TransformAdapter3D::Make(jtransform, *this);
    SkASSERT(adapter);

    if (adapter->isStatic()) {
        float mat16[16];
        adapter->totalMatrix().getColMajor(mat16);
        if (skia_rs_skottie_core_m44_is_identity(mat16)) {
            return parent;
        }
        adapter->seek(0);
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }

    return sksg::Transform::MakeConcat(std::move(parent), adapter->node());
}

} // namespace skottie::internal

// ============================================================================
// 5. Camera.cpp
// ============================================================================

namespace skottie::internal {

CameraAdaper::CameraAdaper(const skjson::ObjectValue& jlayer,
                           const skjson::ObjectValue& jtransform,
                           const AnimationBuilder& abuilder,
                           const SkSize& viewport_size)
    : INHERITED(jtransform, abuilder)
    , fViewportSize(viewport_size)
    , fType(jtransform["a"].is<skjson::NullValue>() ? CameraType::kOneNode
                                                    : CameraType::kTwoNode) {
    this->bind(abuilder, jlayer["pe"], fZoom);
}

CameraAdaper::~CameraAdaper() = default;

SkM44 CameraAdaper::totalMatrix() const {
    const SkV3 pos_v = this->position();
    const SkV3 poi_v = this->poi(pos_v);
    const SkV3 rot_v = this->rotation();

    const float pos[3] = { pos_v.x, pos_v.y, pos_v.z };
    const float poi[3] = { poi_v.x, poi_v.y, poi_v.z };
    const float rot[3] = { rot_v.x, rot_v.y, rot_v.z };
    float mat16[16];
    skia_rs_skottie_core_compute_camera_matrix(
        pos, poi, rot, fViewportSize.width(), fViewportSize.height(), fZoom, mat16);
    return SkM44::ColMajor(mat16);
}

SkV3 CameraAdaper::poi(const SkV3& pos) const {
    const SkV3 ap = (fType == CameraType::kOneNode) ? SkV3{0, 0, 0} : this->anchor_point();
    const float p[3] = { pos.x, pos.y, pos.z };
    const float a[3] = { ap.x,  ap.y,  ap.z  };
    float out[3];
    skia_rs_skottie_core_compute_camera_poi(
        fType == CameraType::kOneNode ? 0 : 1, p, a, out);
    return { out[0], out[1], out[2] };
}

sk_sp<sksg::Transform> CameraAdaper::DefaultCameraTransform(const SkSize& viewport_size) {
    float mat16[16];
    skia_rs_skottie_core_default_camera_matrix(
        viewport_size.width(), viewport_size.height(), mat16);
    return sksg::Matrix<SkM44>::Make(SkM44::ColMajor(mat16));
}

sk_sp<sksg::Transform> AnimationBuilder::attachCamera(const skjson::ObjectValue& jlayer,
                                                      const skjson::ObjectValue& jtransform,
                                                      sk_sp<sksg::Transform> parent,
                                                      const SkSize& viewport_size) const {
    auto adapter = sk_make_sp<CameraAdaper>(jlayer, jtransform, *this, viewport_size);

    if (adapter->isStatic()) {
        adapter->seek(0);
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }

    return sksg::Transform::MakeConcat(adapter->node(), std::move(parent));
}

} // namespace skottie::internal

// ============================================================================
// 6. Composition.cpp
// ============================================================================

namespace skottie::internal {

AnimationBuilder::ScopedAssetRef::ScopedAssetRef(const AnimationBuilder* abuilder,
                                                 const skjson::ObjectValue& jlayer) {
    const auto refId = ParseDefault<SkString>(jlayer["refId"], SkString());
    if (refId.isEmpty()) {
        abuilder->log(Logger::Level::kError, nullptr, "Layer missing refId.");
        return;
    }

    const auto* asset_info = abuilder->fAssets.find(refId);
    if (!asset_info) {
        abuilder->log(Logger::Level::kError, nullptr, "Asset not found: '%s'.", refId.c_str());
        return;
    }

    if (asset_info->fIsAttaching) {
        abuilder->log(Logger::Level::kError, nullptr,
                      "Asset cycle detected for: '%s'", refId.c_str());
        return;
    }

    asset_info->fIsAttaching = true;
    fInfo = asset_info;
}

CompositionBuilder::CompositionBuilder(const AnimationBuilder& abuilder,
                                       const SkSize& size,
                                       const skjson::ObjectValue& jcomp)
    : fSize(size)
{
    int camera_builder_index = -1;

    if (const skjson::ArrayValue* jlayers = jcomp["layers"]) {
        fLayerBuilders.reserve(SkToInt(jlayers->size()));
        for (const skjson::ObjectValue* jlayer : *jlayers) {
            if (!jlayer) continue;

            const auto lbuilder_index = fLayerBuilders.size();
            fLayerBuilders.emplace_back(*jlayer, fSize);
            const auto& lbuilder = fLayerBuilders.back();

            fLayerIndexMap.set(lbuilder.index(), lbuilder_index);

            if (lbuilder.isCamera()) {
                if (camera_builder_index < 0) {
                    camera_builder_index = SkToInt(lbuilder_index);
                } else {
                    abuilder.log(Logger::Level::kWarning, jlayer,
                                 "Ignoring duplicate camera layer.");
                }
            }
        }
    }

    if (camera_builder_index >= 0) {
        fCameraTransform = fLayerBuilders[camera_builder_index].buildTransform(abuilder, this);
    } else if (ParseDefault<int>(jcomp["ddd"], 0) && !fSize.isEmpty()) {
        fCameraTransform = CameraAdaper::DefaultCameraTransform(fSize);
    }
}

CompositionBuilder::~CompositionBuilder() = default;

LayerBuilder* CompositionBuilder::layerBuilder(int layer_index) {
    if (layer_index < 0) {
        return nullptr;
    }

    if (const auto* idx = fLayerIndexMap.find(layer_index)) {
        return &fLayerBuilders[SkToInt(*idx)];
    }

    return nullptr;
}

sk_sp<sksg::RenderNode> CompositionBuilder::layerContent(const AnimationBuilder& abuilder,
                                                         int layer_index) {
    if (auto* lbuilder = this->layerBuilder(layer_index)) {
        return lbuilder->getContentTree(abuilder, this);
    }

    return nullptr;
}

sk_sp<sksg::RenderNode> CompositionBuilder::build(const AnimationBuilder& abuilder) {
    for (auto& lbuilder : fLayerBuilders) {
        lbuilder.buildTransform(abuilder, this);
    }

    std::vector<sk_sp<sksg::RenderNode>> layers;
    layers.reserve(fLayerBuilders.size());

    int prev_layer_index = -1;
    for (auto& lbuilder : fLayerBuilders) {
        if (auto layer = lbuilder.buildRenderTree(abuilder, this, prev_layer_index)) {
            layers.push_back(std::move(layer));
        }
        prev_layer_index = lbuilder.index();
    }

    if (layers.empty()) {
        return nullptr;
    }

    if (layers.size() == 1) {
        return std::move(layers[0]);
    }

    std::reverse(layers.begin(), layers.end());
    layers.shrink_to_fit();

    return sksg::Group::Make(std::move(layers));
}

} // namespace skottie::internal

// ============================================================================
// 7. Layer.cpp
// ============================================================================

namespace skottie::internal {

namespace {

class MaskAdapter final : public AnimatablePropertyContainer {
public:
    MaskAdapter(const skjson::ObjectValue& jmask, const AnimationBuilder& abuilder, SkBlendMode bm)
        : fMaskPaint(sksg::Color::Make(SK_ColorBLACK))
        , fBlendMode(bm)
    {
        fMaskPaint->setAntiAlias(true);
        if (!this->requires_isolation()) {
            fMaskPaint->setBlendMode(bm);
        }

        this->bind(abuilder, jmask["o"], fOpacity);

        if (this->bind(abuilder, jmask["f"], fFeather)) {
            fMaskFilter = sksg::BlurImageFilter::Make();
            fMaskFilter->setTileMode(SkTileMode::kDecal);
        }
    }

    bool hasEffect() const {
        return !this->isStatic()
            || fOpacity < 100
            || fFeather != SkV2{0, 0};
    }

    sk_sp<sksg::RenderNode> makeMask(sk_sp<sksg::Path> mask_path) const {
        sk_sp<sksg::RenderNode> mask = sksg::Draw::Make(std::move(mask_path), fMaskPaint);
        mask = sksg::ImageFilterEffect::Make(std::move(mask), fMaskFilter);
        if (this->requires_isolation()) {
            mask = sksg::LayerEffect::Make(std::move(mask), fBlendMode);
        }
        return mask;
    }

private:
    void onSync() override {
        fMaskPaint->setOpacity(fOpacity * 0.01f);
        if (fMaskFilter) {
            float sx = 0, sy = 0;
            skia_rs_skottie_core_mask_feather_to_sigma(fFeather.x, fFeather.y, &sx, &sy);
            fMaskFilter->setSigma({ sx, sy });
        }
    }

    bool requires_isolation() const {
        return skia_rs_skottie_core_mask_requires_isolation(static_cast<uint32_t>(fBlendMode));
    }

    const sk_sp<sksg::PaintNode> fMaskPaint;
    const SkBlendMode            fBlendMode;
    sk_sp<sksg::BlurImageFilter> fMaskFilter;

    Vec2Value   fFeather = { 0, 0 };
    ScalarValue fOpacity = 100;
};

sk_sp<sksg::RenderNode> AttachMask(const skjson::ArrayValue* jmask,
                                   const AnimationBuilder* abuilder,
                                   sk_sp<sksg::RenderNode> childNode) {
    if (!jmask) return childNode;

    struct MaskRecord {
        sk_sp<sksg::Path>  mask_path;
        sk_sp<MaskAdapter> mask_adapter;
        sksg::Merge::Mode  merge_mode;
    };

    skia_private::STArray<4, MaskRecord, true> mask_stack;
    bool has_effect = false;

    for (const skjson::ObjectValue* m : *jmask) {
        if (!m) continue;

        const skjson::StringValue* jmode = (*m)["mode"];
        if (!jmode || jmode->size() != 1) {
            abuilder->log(Logger::Level::kError, &(*m)["mode"], "Invalid mask mode.");
            continue;
        }

        const char mode = *jmode->begin();
        const bool raw_inv = ParseDefault<bool>((*m)["inv"], false);
        const auto res = skia_rs_skottie_core_resolve_mask_mode(
            static_cast<uint8_t>(mode), raw_inv, mask_stack.empty());

        if (res.status == 1) {
            // 'n' -> no effect
            continue;
        }
        if (res.status != 0) {
            abuilder->log(Logger::Level::kWarning, nullptr, "Unsupported mask mode: '%c'.", mode);
            continue;
        }

        auto mask_path = abuilder->attachPath((*m)["pt"]);
        if (!mask_path) {
            abuilder->log(Logger::Level::kError, m, "Could not parse mask path.");
            continue;
        }

        const auto mask_blend_mode = static_cast<SkBlendMode>(res.blend_mode);
        const auto mask_merge_mode = static_cast<sksg::Merge::Mode>(res.merge_mode);
        mask_path->setFillType(res.inverted ? SkPathFillType::kInverseWinding
                                            : SkPathFillType::kWinding);

        auto mask_adapter = sk_make_sp<MaskAdapter>(*m, *abuilder, mask_blend_mode);
        abuilder->attachDiscardableAdapter(mask_adapter);

        has_effect |= mask_adapter->hasEffect();

        mask_stack.push_back({ std::move(mask_path),
                               std::move(mask_adapter),
                               mask_merge_mode });
    }

    if (mask_stack.empty()) {
        return childNode;
    }

    if (!has_effect) {
        sk_sp<sksg::GeometryNode> clip_node;
        if (mask_stack.size() == 1) {
            clip_node = std::move(mask_stack.front().mask_path);
        } else {
            std::vector<sksg::Merge::Rec> merge_recs;
            merge_recs.reserve(SkToSizeT(mask_stack.size()));
            for (auto& mask : mask_stack) {
                merge_recs.push_back({ std::move(mask.mask_path), mask.merge_mode });
            }
            clip_node = sksg::Merge::Make(std::move(merge_recs));
        }

        return sksg::ClipEffect::Make(std::move(childNode), std::move(clip_node), true);
    }

    sk_sp<sksg::RenderNode> maskNode;
    if (mask_stack.size() == 1) {
        const auto& rec = mask_stack.front();
        maskNode = rec.mask_adapter->makeMask(std::move(rec.mask_path));
    } else {
        std::vector<sk_sp<sksg::RenderNode>> masks;
        masks.reserve(SkToSizeT(mask_stack.size()));
        for (auto& rec : mask_stack) {
            masks.push_back(rec.mask_adapter->makeMask(std::move(rec.mask_path)));
        }
        maskNode = sksg::Group::Make(std::move(masks));
    }

    return sksg::MaskEffect::Make(std::move(childNode), std::move(maskNode));
}

class LayerController final : public Animator {
public:
    LayerController(AnimatorScope&& layer_animators,
                    sk_sp<sksg::RenderNode> layer,
                    size_t tanim_count, float in, float out)
        : fLayerAnimators(std::move(layer_animators))
        , fLayerNode(std::move(layer))
        , fTransformAnimatorsCount(tanim_count)
        , fIn(in)
        , fOut(out) {}

protected:
    StateChanged onSeek(float t) override {
        const bool active = skia_rs_skottie_core_is_layer_active(t, fIn, fOut);

        bool changed = false;
        if (fLayerNode) {
            changed |= (fLayerNode->isVisible() != active);
            fLayerNode->setVisible(active);
        }

        const auto dispatch_count = active ? fLayerAnimators.size()
                                           : fTransformAnimatorsCount;
        for (size_t i = 0; i < dispatch_count; ++i) {
            changed |= fLayerAnimators[i]->seek(t);
        }

        return changed;
    }

private:
    const AnimatorScope           fLayerAnimators;
    const sk_sp<sksg::RenderNode> fLayerNode;
    const size_t                  fTransformAnimatorsCount;
    const float                   fIn,
                                  fOut;
};

enum : uint32_t {
    kTransformEffects = 0x01,
    kForceSeek        = 0x02,
};

} // namespace

LayerBuilder::LayerBuilder(const skjson::ObjectValue& jlayer, const SkSize& comp_size)
    : fJlayer(jlayer)
    , fIndex      (ParseDefault<int>(jlayer["ind"   ], -1))
    , fParentIndex(ParseDefault<int>(jlayer["parent"], -1))
    , fType       (ParseDefault<int>(jlayer["ty"    ], -1))
    , fAutoOrient (ParseDefault<int>(jlayer["ao"    ],  0))
    , fInfo{ParseDefault<SkString>(jlayer["nm"], SkString()),
            comp_size,
            ParseDefault<float>(jlayer["ip"], 0.0f),
            ParseDefault<float>(jlayer["op"], 0.0f)}
{
    uint32_t flags = 0;
    const uint8_t kind = skia_rs_skottie_core_layer_build_info(fType, &flags);
    LayerBuilderFunc fn = nullptr;
    switch (kind) {
    case 1: fn = &AnimationBuilder::attachPrecompLayer; break;
    case 2: fn = &AnimationBuilder::attachSolidLayer;   break;
    case 3: fn = &AnimationBuilder::attachFootageLayer; break;
    case 4: fn = &AnimationBuilder::attachNullLayer;    break;
    case 5: fn = &AnimationBuilder::attachShapeLayer;   break;
    case 6: fn = &AnimationBuilder::attachTextLayer;    break;
    case 7: fn = &AnimationBuilder::attachAudioLayer;   break;
    default: break;
    }
    fBuilderInfo = { fn, flags };

    if (this->isCamera() || ParseDefault<int>(jlayer["ddd"], 0)) {
        fFlags |= Flags::kIs3D;
    }
}

LayerBuilder::~LayerBuilder() = default;

bool LayerBuilder::isCamera() const {
    return skia_rs_skottie_core_is_camera_layer(fType);
}

sk_sp<sksg::Transform> LayerBuilder::buildTransform(const AnimationBuilder& abuilder,
                                                    CompositionBuilder* cbuilder) {
    const auto transform_chain_type = this->is3D() ? TransformType::k3D
                                                   : TransformType::k2D;
    fLayerTransform = this->getTransform(abuilder, cbuilder, transform_chain_type);
    return fLayerTransform;
}

sk_sp<sksg::Transform> LayerBuilder::getTransform(const AnimationBuilder& abuilder,
                                                  CompositionBuilder* cbuilder,
                                                  TransformType ttype) {
    const auto cache_valid_mask = (1ul << ttype);
    if (!(fFlags & cache_valid_mask)) {
        fFlags |= cache_valid_mask;

        const AnimationBuilder::AutoPropertyTracker apt(
            &abuilder, fJlayer, PropertyObserver::NodeType::LAYER);
        AnimationBuilder::AutoScope ascope(&abuilder, std::move(fLayerScope));
        fTransformCache[ttype] = this->doAttachTransform(abuilder, cbuilder, ttype);
        fLayerScope = ascope.release();
        fTransformAnimatorCount = fLayerScope.size();
    }

    return fTransformCache[ttype];
}

sk_sp<sksg::Transform> LayerBuilder::getParentTransform(const AnimationBuilder& abuilder,
                                                        CompositionBuilder* cbuilder,
                                                        TransformType ttype) {
    if (auto* parent_builder = cbuilder->layerBuilder(fParentIndex)) {
        return parent_builder->getTransform(abuilder, cbuilder, ttype);
    }

    if (ttype == TransformType::k3D && !this->isCamera()) {
        return cbuilder->getCameraTransform();
    }

    return nullptr;
}

sk_sp<sksg::Transform> LayerBuilder::doAttachTransform(const AnimationBuilder& abuilder,
                                                       CompositionBuilder* cbuilder,
                                                       TransformType ttype) {
    const skjson::ObjectValue* jtransform = fJlayer["ks"];
    if (!jtransform) {
        return nullptr;
    }

    auto parent_transform = this->getParentTransform(abuilder, cbuilder, ttype);

    if (this->isCamera()) {
        return abuilder.attachCamera(fJlayer,
                                     *jtransform,
                                     sksg::Transform::MakeInverse(std::move(parent_transform)),
                                     cbuilder->fSize);
    }

    return this->is3D()
            ? abuilder.attachMatrix3D(*jtransform, std::move(parent_transform), fAutoOrient)
            : abuilder.attachMatrix2D(*jtransform, std::move(parent_transform), fAutoOrient);
}

const sk_sp<sksg::RenderNode>& LayerBuilder::getContentTree(const AnimationBuilder& abuilder,
                                                            CompositionBuilder* cbuilder) {
    if (!(fFlags & kBuiltContent)) {
        fFlags |= Flags::kBuiltContent;
        fContentTree = this->buildContentTree(abuilder, cbuilder);
    }

    return fContentTree;
}

sk_sp<sksg::RenderNode> LayerBuilder::buildContentTree(const AnimationBuilder& abuilder,
                                                       CompositionBuilder* cbuilder) {
    const AnimationBuilder::AutoPropertyTracker apt(
        &abuilder, fJlayer, PropertyObserver::NodeType::LAYER);

    AnimationBuilder::AutoScope ascope(&abuilder, std::move(fLayerScope));

    sk_sp<sksg::RenderNode> layer;

    if (fBuilderInfo.fBuilder) {
        layer = (abuilder.*(fBuilderInfo.fBuilder))(fJlayer, &fInfo);
    }

    float w = 0, h = 0;
    if (::skottie::Parse<float>(fJlayer["w"], &w) && ::skottie::Parse<float>(fJlayer["h"], &h)) {
        layer = sksg::ClipEffect::Make(std::move(layer),
                                       sksg::Rect::Make(SkRect::MakeWH(w, h)),
#ifdef SK_LEGACY_SKOTTIE_CLIPPING
                                       /*aa=*/true, /*force_clip=*/false);
#else
                                       /*aa=*/true, /*force_clip=*/true);
#endif
    }

    layer = AttachMask(fJlayer["masksProperties"], &abuilder, std::move(layer));

    const auto transform_effects = (fBuilderInfo.fFlags & kTransformEffects);

    if (fLayerTransform && !transform_effects) {
        layer = sksg::TransformEffect::Make(std::move(layer), fLayerTransform);
    }

    if (const skjson::ArrayValue* jeffects = fJlayer["ef"]) {
        layer = EffectBuilder(&abuilder, fInfo.fSize, cbuilder)
                .attachEffects(*jeffects, std::move(layer));
    }

    if (fLayerTransform && transform_effects) {
        layer = sksg::TransformEffect::Make(std::move(layer), std::move(fLayerTransform));
    }

    if (const skjson::ArrayValue* jstyles = fJlayer["sy"]) {
        layer = EffectBuilder(&abuilder, fInfo.fSize, cbuilder)
                .attachStyles(*jstyles, std::move(layer));
    }

    if (const skjson::ObjectValue* jtransform = fJlayer["ks"]) {
        layer = abuilder.attachOpacity(*jtransform, std::move(layer));
    }

    fLayerScope = ascope.release();

    abuilder.trackLayerInfo(fInfo);
    return layer;
}

sk_sp<sksg::RenderNode> LayerBuilder::buildRenderTree(const AnimationBuilder& abuilder,
                                                      CompositionBuilder* cbuilder,
                                                      int prev_layer_index) {
    sk_sp<sksg::RenderNode> layer = this->getContentTree(abuilder, cbuilder);

    const auto force_seek_count = fBuilderInfo.fFlags & kForceSeek
            ? fLayerScope.size()
            : fTransformAnimatorCount;

    abuilder.fCurrentAnimatorScope->push_back(sk_make_sp<LayerController>(std::move(fLayerScope),
                                                                          layer,
                                                                          force_seek_count,
                                                                          fInfo.fInPoint,
                                                                          fInfo.fOutPoint));
    const auto is_hidden = [this]() {
        if (const skjson::BoolValue* jhidden = fJlayer["hd"]) {
            return **jhidden;
        }
        return ParseDefault<bool>(fJlayer["td"], false);
    };

    if (is_hidden()) {
        return nullptr;
    }

    if (const auto matte_mode = ParseDefault<size_t>(fJlayer["tt"], 0)) {
        uint32_t sg_mode = 0;
        if (skia_rs_skottie_core_resolve_track_matte_mode(matte_mode, &sg_mode)) {
            int matte_index = ParseDefault<int>(fJlayer["tp"], -1);
            if (matte_index < 0) {
                matte_index = prev_layer_index;
            }

            if (matte_index >= 0) {
                layer = sksg::MaskEffect::Make(std::move(layer),
                                               cbuilder->layerContent(abuilder, matte_index),
                                               static_cast<sksg::MaskEffect::Mode>(sg_mode));
            }
        } else {
            abuilder.log(Logger::Level::kError, nullptr,
                         "Unknown track matte mode: %zu\n", matte_mode);
        }
    }

    return abuilder.attachBlendMode(fJlayer, std::move(layer));
}

} // namespace skottie::internal

// ============================================================================
// 8. Skottie.cpp
// ============================================================================

namespace skottie {

namespace internal {

void SceneGraphRevalidator::setRoot(sk_sp<sksg::RenderNode> root) {
    fRoot = std::move(root);
}

void SceneGraphRevalidator::revalidate() {
    if (fRoot) {
        fRoot->revalidate(nullptr, SkMatrix::I());
    }
}

void AnimationBuilder::log(Logger::Level lvl, const skjson::Value* json,
                           const char fmt[], ...) const {
    if (!fLogger) {
        return;
    }

    char buff[1024];
    va_list va;
    va_start(va, fmt);
    const auto len = vsnprintf(buff, sizeof(buff), fmt, va);
    va_end(va);

    if (len < 0) {
        SkDebugf("!! Could not format log message !!\n");
        return;
    }

    if (len >= SkToInt(sizeof(buff))) {
        static constexpr char kEllipsesStr[] = "...";
        strcpy(buff + sizeof(buff) - sizeof(kEllipsesStr), kEllipsesStr);
    }

    SkString jsonstr = json ? json->toString() : SkString();
    fLogger->log(lvl, buff, jsonstr.c_str());
}

class OpacityAdapter final : public DiscardableAdapterBase<OpacityAdapter, sksg::OpacityEffect> {
public:
    OpacityAdapter(const skjson::ObjectValue& jobject,
                   sk_sp<sksg::RenderNode> child,
                   const AnimationBuilder& abuilder)
        : INHERITED(sksg::OpacityEffect::Make(std::move(child))) {
        this->bind(abuilder, jobject["o"], fOpacity);
    }

private:
    void onSync() override {
        this->node()->setOpacity(fOpacity * 0.01f);
    }

    ScalarValue fOpacity = 100;

    using INHERITED = DiscardableAdapterBase<OpacityAdapter, sksg::OpacityEffect>;
};

sk_sp<sksg::RenderNode> AnimationBuilder::attachOpacity(const skjson::ObjectValue& jobject,
                                                        sk_sp<sksg::RenderNode> child_node) const {
    if (!child_node) {
        return nullptr;
    }

    auto adapter = OpacityAdapter::Make(jobject, child_node, *this);
    if (adapter->isStatic()) {
        adapter->seek(0);
    }
    auto dispatched = this->dispatchOpacityProperty(adapter->node());
    if (adapter->isStatic()) {
        if (!dispatched && adapter->node()->getOpacity() >= 1) {
            return child_node;
        }
    } else {
        fCurrentAnimatorScope->push_back(adapter);
    }

    return adapter->node();
}

AnimationBuilder::AnimationBuilder(sk_sp<ResourceProvider> rp, sk_sp<SkFontMgr> fontmgr,
                                   sk_sp<PropertyObserver> pobserver, sk_sp<Logger> logger,
                                   sk_sp<MarkerObserver> mobserver, sk_sp<PrecompInterceptor> pi,
                                   sk_sp<ExpressionManager> expressionmgr,
                                   sk_sp<SkShapers::Factory> shapingFactory,
                                   Animation::Builder::Stats* stats,
                                   const SkSize& comp_size, float duration, float framerate,
                                   uint32_t flags)
    : fResourceProvider(std::move(rp))
    , fFontMgr(std::move(fontmgr))
    , fPropertyObserver(std::move(pobserver))
    , fLogger(std::move(logger))
    , fMarkerObserver(std::move(mobserver))
    , fPrecompInterceptor(std::move(pi))
    , fExpressionManager(std::move(expressionmgr))
    , fShapingFactory(std::move(shapingFactory))
    , fRevalidator(sk_make_sp<SceneGraphRevalidator>())
    , fSlotManager(sk_make_sp<SlotManager>(fRevalidator))
    , fStats(stats)
    , fCompSize(comp_size)
    , fDuration(duration)
    , fFrameRate(framerate)
    , fFlags(flags)
    , fHasNontrivialBlending(false) {}

AnimationBuilder::AnimationInfo AnimationBuilder::parse(const skjson::ObjectValue& jroot) {
    this->dispatchMarkers(jroot["markers"]);

    AutoScope ascope(this);
    AutoPropertyTracker apt(this, jroot, PropertyObserver::NodeType::COMPOSITION);

    this->parseAssets(jroot["assets"]);
    this->parseFonts(jroot["fonts"], jroot["chars"]);
    fSlotsRoot = jroot["slots"];

    auto root = CompositionBuilder(*this, fCompSize, jroot).build(*this);

    auto animators = ascope.release();
    fStats->fAnimatorCount = animators.size();

    fRevalidator->setRoot(root);
    fRevalidator->revalidate();

    return { std::move(root), std::move(animators), std::move(fSlotManager), std::move(fLayerInfo) };
}

void AnimationBuilder::parseAssets(const skjson::ArrayValue* jassets) {
    if (!jassets) {
        return;
    }

    for (const skjson::ObjectValue* asset : *jassets) {
        if (asset) {
            fAssets.set(ParseDefault<SkString>((*asset)["id"], SkString()), { asset, false });
        }
    }
}

void AnimationBuilder::dispatchMarkers(const skjson::ArrayValue* jmarkers) const {
    if (!fMarkerObserver || !jmarkers) {
        return;
    }

    for (const skjson::ObjectValue* m : *jmarkers) {
        if (!m) continue;

        const skjson::StringValue* name = (*m)["cm"];
        const auto time = ParseDefault((*m)["tm"], -1.0f),
               duration = ParseDefault((*m)["dr"], -1.0f);

        float t0 = 0, t1 = 0;
        if (name && skia_rs_skottie_core_compute_marker_range(
                        time, duration, fFrameRate, fDuration, &t0, &t1)) {
            fMarkerObserver->onMarker(name->begin(), t0, t1);
        } else {
            this->log(Logger::Level::kWarning, m, "Ignoring unexpected marker.");
        }
    }
}

bool AnimationBuilder::dispatchColorProperty(const sk_sp<sksg::Color>& c) const {
    bool dispatched = false;
    if (fPropertyObserver) {
        const char* node_name = fPropertyObserverContext;
        fPropertyObserver->onColorProperty(node_name,
            [&]() {
                dispatched = true;
                return std::make_unique<ColorPropertyHandle>(c, fRevalidator);
            });
    }

    return dispatched;
}

bool AnimationBuilder::dispatchOpacityProperty(const sk_sp<sksg::OpacityEffect>& o) const {
    bool dispatched = false;
    if (fPropertyObserver) {
        fPropertyObserver->onOpacityProperty(fPropertyObserverContext,
            [&]() {
                dispatched = true;
                return std::make_unique<OpacityPropertyHandle>(o, fRevalidator);
            });
    }

    return dispatched;
}

bool AnimationBuilder::dispatchTextProperty(const sk_sp<TextAdapter>& t,
                                            const skjson::ObjectValue* jtext) const {
    bool dispatched = false;

    if (jtext) {
        if (const skjson::StringValue* slotID = (*jtext)["sid"]) {
            fSlotManager->trackTextValue(SkString(slotID->begin()), t);
            dispatched = true;
        }
    }

    if (fPropertyObserver) {
        fPropertyObserver->onTextProperty(fPropertyObserverContext,
            [&]() {
                dispatched = true;
                return std::make_unique<TextPropertyHandle>(t, fRevalidator);
            });
    }

    return dispatched;
}

bool AnimationBuilder::dispatchTransformProperty(const sk_sp<TransformAdapter2D>& t) const {
    bool dispatched = false;
    if (fPropertyObserver) {
        fPropertyObserver->onTransformProperty(fPropertyObserverContext,
            [&]() {
                dispatched = true;
                return std::make_unique<TransformPropertyHandle>(t, fRevalidator);
            });
    }

    return dispatched;
}

sk_sp<ExpressionManager> AnimationBuilder::expression_manager() const {
    return fExpressionManager;
}

void AnimationBuilder::AutoPropertyTracker::updateContext(PropertyObserver* observer,
                                                          const skjson::ObjectValue& obj) {
    const skjson::StringValue* name = obj["nm"];
    fBuilder->fPropertyObserverContext = name ? name->begin() : fPrevContext;
}

} // namespace internal

Animation::Builder::Builder(uint32_t flags) : fFlags(flags) {}
Animation::Builder::Builder(const Builder&) = default;
Animation::Builder::Builder(Builder&&) = default;
Animation::Builder::~Builder() = default;

Animation::Builder& Animation::Builder::setResourceProvider(sk_sp<ResourceProvider> rp) {
    fResourceProvider = std::move(rp);
    return *this;
}

Animation::Builder& Animation::Builder::setFontManager(sk_sp<SkFontMgr> fmgr) {
    fFontMgr = std::move(fmgr);
    return *this;
}

Animation::Builder& Animation::Builder::setPropertyObserver(sk_sp<PropertyObserver> pobserver) {
    fPropertyObserver = std::move(pobserver);
    return *this;
}

Animation::Builder& Animation::Builder::setLogger(sk_sp<Logger> logger) {
    fLogger = std::move(logger);
    return *this;
}

Animation::Builder& Animation::Builder::setMarkerObserver(sk_sp<MarkerObserver> mobserver) {
    fMarkerObserver = std::move(mobserver);
    return *this;
}

Animation::Builder& Animation::Builder::setPrecompInterceptor(sk_sp<PrecompInterceptor> pi) {
    fPrecompInterceptor = std::move(pi);
    return *this;
}

Animation::Builder& Animation::Builder::setExpressionManager(sk_sp<ExpressionManager> em) {
    fExpressionManager = std::move(em);
    return *this;
}

Animation::Builder& Animation::Builder::setTextShapingFactory(sk_sp<SkShapers::Factory> factory) {
    fShapingFactory = std::move(factory);
    return *this;
}

sk_sp<Animation> Animation::Builder::make(SkStream* stream) {
    if (!stream->hasLength()) {
        if (fLogger) {
            fLogger->log(Logger::Level::kError, "Cannot parse streaming content.\n");
        }
        return nullptr;
    }

    auto data = SkData::MakeFromStream(stream, stream->getLength());
    if (!data) {
        if (fLogger) {
            fLogger->log(Logger::Level::kError, "Failed to read the input stream.\n");
        }
        return nullptr;
    }

    return this->make(static_cast<const char*>(data->data()), data->size());
}

sk_sp<Animation> Animation::Builder::make(const char* data, size_t data_len) {
    TRACE_EVENT0("skottie", TRACE_FUNC);

    class NullResourceProvider final : public ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };
    auto resolvedProvider = fResourceProvider
            ? fResourceProvider : sk_make_sp<NullResourceProvider>();

    fStats = Stats{};
    fStats.fJsonSize = data_len;
    const auto t0 = std::chrono::steady_clock::now();

    const skjson::DOM dom(data, data_len);
    if (!dom.root().is<skjson::ObjectValue>()) {
        if (fLogger) {
            fLogger->log(Logger::Level::kError, "Failed to parse JSON input.\n");
        }
        return nullptr;
    }
    const auto& json = dom.root().as<skjson::ObjectValue>();

    const auto t1 = std::chrono::steady_clock::now();
    fStats.fJsonParseTimeMS = std::chrono::duration<float, std::milli>{t1 - t0}.count();

    const auto version     = ParseDefault<SkString>(json["v"], SkString());
    const auto size        = SkSize::Make(ParseDefault<float>(json["w"], 0.0f),
                                          ParseDefault<float>(json["h"], 0.0f));
    const auto fps_raw     = ParseDefault<float>(json["fr"], -1.0f);
    const auto in_raw      = ParseDefault<float>(json["ip"], 0.0f);
    const auto out_raw     = ParseDefault<float>(json["op"], SK_ScalarMax);

    SkiaRsAnimationTiming timing = {};
    if (!skia_rs_skottie_core_validate_animation_params(
            size.width(), size.height(), fps_raw, in_raw, out_raw, &timing)) {
        if (fLogger) {
            const auto outPoint = std::max(out_raw, in_raw);
            const auto msg = SkStringPrintf(
                "Invalid animation params (size: [%f %f], frame rate: %f, "
                "in-point: %f, out-point: %f)\n",
                size.width(), size.height(), fps_raw, in_raw, outPoint);
            fLogger->log(Logger::Level::kError, msg.c_str());
        }
        return nullptr;
    }

    auto factory = fShapingFactory ? fShapingFactory : ::SkShapers::Primitive::Factory();
    SkASSERT(resolvedProvider);
    internal::AnimationBuilder builder(std::move(resolvedProvider), fFontMgr,
                                       std::move(fPropertyObserver),
                                       std::move(fLogger),
                                       std::move(fMarkerObserver),
                                       std::move(fPrecompInterceptor),
                                       std::move(fExpressionManager),
                                       std::move(factory),
                                       &fStats, size, timing.duration, timing.fps, fFlags);
    auto ainfo = builder.parse(json);

    fSlotManager = ainfo.fSlotManager;
    fLayerInfo = std::move(ainfo.fLayerInfo);

    const auto t2 = std::chrono::steady_clock::now();
    fStats.fSceneParseTimeMS = std::chrono::duration<float, std::milli>{t2 - t1}.count();
    fStats.fTotalLoadTimeMS  = std::chrono::duration<float, std::milli>{t2 - t0}.count();

    if (!ainfo.fSceneRoot && fLogger) {
        fLogger->log(Logger::Level::kError, "Could not parse animation.\n");
    }

    uint32_t flags = 0;
    if (builder.hasNontrivialBlending()) {
        flags |= Animation::Flags::kRequiresTopLevelIsolation;
    }

    return sk_sp<Animation>(new Animation(std::move(ainfo.fSceneRoot),
                                          std::move(ainfo.fAnimators),
                                          std::move(version),
                                          size,
                                          timing.in_point,
                                          timing.out_point,
                                          timing.duration,
                                          timing.fps,
                                          flags));
}

sk_sp<Animation> Animation::Builder::makeFromFile(const char path[]) {
    const auto data = SkData::MakeFromFileName(path);

    return data ? this->make(static_cast<const char*>(data->data()), data->size())
                : nullptr;
}

Animation::Animation(sk_sp<sksg::RenderNode> scene_root,
                     std::vector<sk_sp<internal::Animator>>&& animators,
                     SkString version, const SkSize& size,
                     double inPoint, double outPoint, double duration, double fps, uint32_t flags)
    : fSceneRoot(std::move(scene_root))
    , fAnimators(std::move(animators))
    , fVersion(std::move(version))
    , fSize(size)
    , fInPoint(inPoint)
    , fOutPoint(outPoint)
    , fDuration(duration)
    , fFPS(fps)
    , fFlags(flags) {}

Animation::~Animation() = default;

void Animation::render(SkCanvas* canvas, const SkRect* dstR) const {
    this->render(canvas, dstR, 0);
}

void Animation::render(SkCanvas* canvas, const SkRect* dstR, RenderFlags renderFlags) const {
    TRACE_EVENT0("skottie", TRACE_FUNC);

    if (!fSceneRoot) {
        return;
    }

    SkAutoCanvasRestore restore(canvas, true);

    const SkRect srcR = SkRect::MakeSize(this->size());
    if (dstR) {
        canvas->concat(SkMatrix::RectToRectOrIdentity(srcR, *dstR, SkMatrix::kCenter_ScaleToFit));
    }

    if (!(renderFlags & RenderFlag::kDisableTopLevelClipping)) {
        canvas->clipRect(srcR);
    }

    if ((fFlags & Flags::kRequiresTopLevelIsolation) &&
        !(renderFlags & RenderFlag::kSkipTopLevelIsolation)) {
        canvas->saveLayer(srcR, nullptr);
    }

    fSceneRoot->render(canvas);
}

void Animation::seekFrame(double t, sksg::InvalidationController* ic) {
    TRACE_EVENT0("skottie", TRACE_FUNC);

    if (!fSceneRoot) {
        return;
    }

    const float comp_time = skia_rs_skottie_core_compute_seek_frame_time(t, fInPoint, fOutPoint);

    for (const auto& anim : fAnimators) {
        anim->seek(comp_time);
    }

    fSceneRoot->revalidate(ic, SkMatrix::I());
}

void Animation::seekFrameTime(double t, sksg::InvalidationController* ic) {
    this->seekFrame(t * fFPS, ic);
}

sk_sp<Animation> Animation::Make(const char* data, size_t length) {
    return Builder().make(data, length);
}

sk_sp<Animation> Animation::Make(SkStream* stream) {
    return Builder().make(stream);
}

sk_sp<Animation> Animation::MakeFromFile(const char path[]) {
    return Builder().makeFromFile(path);
}

} // namespace skottie

// ============================================================================
// 9. SkottieProperty.cpp
// ============================================================================

namespace skottie {

bool TextPropertyValue::operator==(const TextPropertyValue& other) const {
    return fTypeface == other.fTypeface
        && fText == other.fText
        && fTextSize == other.fTextSize
        && fStrokeWidth == other.fStrokeWidth
        && fLineHeight == other.fLineHeight
        && fLineShift == other.fLineShift
        && fAscent == other.fAscent
        && fMaxLines == other.fMaxLines
        && fHAlign == other.fHAlign
        && fVAlign == other.fVAlign
        && fResize == other.fResize
        && fLineBreak == other.fLineBreak
        && fDirection == other.fDirection
        && fCapitalization == other.fCapitalization
        && fBox == other.fBox
        && fFillColor == other.fFillColor
        && fStrokeColor == other.fStrokeColor
        && fPaintOrder == other.fPaintOrder
        && fStrokeJoin == other.fStrokeJoin
        && fHasFill == other.fHasFill
        && fHasStroke == other.fHasStroke
        && fDecorator == other.fDecorator
        && fLocale == other.fLocale
        && fFontFamily == other.fFontFamily
        && fTextTracking == other.fTextTracking;
}

bool TextPropertyValue::operator!=(const TextPropertyValue& other) const {
    return !(*this == other);
}

bool TransformPropertyValue::operator==(const TransformPropertyValue& other) const {
    return this->fAnchorPoint == other.fAnchorPoint
        && this->fPosition    == other.fPosition
        && this->fScale       == other.fScale
        && this->fSkew        == other.fSkew
        && this->fSkewAxis    == other.fSkewAxis;
}

bool TransformPropertyValue::operator!=(const TransformPropertyValue& other) const {
    return !(*this == other);
}

template <> SK_API
ColorPropertyHandle::PropertyHandle(sk_sp<sksg::Color> node)
    : fNode(std::move(node)), fRevalidator(nullptr) {}

template <> SK_API
ColorPropertyHandle::PropertyHandle(const ColorPropertyHandle& other)
    : fNode(other.fNode), fRevalidator(other.fRevalidator) {}

template <> SK_API
ColorPropertyHandle::~PropertyHandle() {}

template <> SK_API
ColorPropertyValue ColorPropertyHandle::get() const {
    return fNode->getColor();
}

template <> SK_API
void ColorPropertyHandle::set(const ColorPropertyValue& c) {
    fNode->setColor(c);
    if (fRevalidator) {
        fRevalidator->revalidate();
    }
}

template <> SK_API
OpacityPropertyHandle::PropertyHandle(sk_sp<sksg::OpacityEffect> node)
    : fNode(std::move(node)), fRevalidator(nullptr) {}

template <> SK_API
OpacityPropertyHandle::PropertyHandle(const OpacityPropertyHandle& other)
    : fNode(other.fNode), fRevalidator(other.fRevalidator) {}

template <> SK_API
OpacityPropertyHandle::~PropertyHandle() {}

template <> SK_API
OpacityPropertyValue OpacityPropertyHandle::get() const {
    return skia_rs_skottie_core_opacity_to_percent(fNode->getOpacity());
}

template <> SK_API
void OpacityPropertyHandle::set(const OpacityPropertyValue& o) {
    fNode->setOpacity(skia_rs_skottie_core_percent_to_opacity(o));
    if (fRevalidator) {
        fRevalidator->revalidate();
    }
}

template <> SK_API
TextPropertyHandle::PropertyHandle(sk_sp<internal::TextAdapter> node)
    : fNode(std::move(node)), fRevalidator(nullptr) {}

template <> SK_API
TextPropertyHandle::PropertyHandle(const TextPropertyHandle& other)
    : fNode(other.fNode), fRevalidator(other.fRevalidator) {}

template <> SK_API
TextPropertyHandle::~PropertyHandle() {}

template <> SK_API
TextPropertyValue TextPropertyHandle::get() const {
    return fNode->getText();
}

template <> SK_API
void TextPropertyHandle::set(const TextPropertyValue& t) {
    fNode->setText(t);
    if (fRevalidator) {
        fRevalidator->revalidate();
    }
}

template <> SK_API
TransformPropertyHandle::PropertyHandle(sk_sp<internal::TransformAdapter2D> node)
    : fNode(std::move(node)), fRevalidator(nullptr) {}

template <> SK_API
TransformPropertyHandle::PropertyHandle(const TransformPropertyHandle& other)
    : fNode(other.fNode), fRevalidator(other.fRevalidator) {}

template <> SK_API
TransformPropertyHandle::~PropertyHandle() {}

template <> SK_API
TransformPropertyValue TransformPropertyHandle::get() const {
    return {
        fNode->getAnchorPoint(),
        fNode->getPosition(),
        fNode->getScale(),
        fNode->getRotation(),
        fNode->getSkew(),
        fNode->getSkewAxis()
    };
}

template <> SK_API
void TransformPropertyHandle::set(const TransformPropertyValue& t) {
    fNode->setAnchorPoint(t.fAnchorPoint);
    fNode->setPosition(t.fPosition);
    fNode->setScale(t.fScale);
    fNode->setRotation(t.fRotation);
    fNode->setSkew(t.fSkew);
    fNode->setSkewAxis(t.fSkewAxis);

    if (fRevalidator) {
        fRevalidator->revalidate();
    }
}

void PropertyObserver::onColorProperty(const char[],
                                       const LazyHandle<ColorPropertyHandle>&) {}

void PropertyObserver::onOpacityProperty(const char[],
                                         const LazyHandle<OpacityPropertyHandle>&) {}

void PropertyObserver::onTextProperty(const char[],
                                      const LazyHandle<TextPropertyHandle>&) {}

void PropertyObserver::onTransformProperty(const char[],
                                           const LazyHandle<TransformPropertyHandle>&) {}

void PropertyObserver::onEnterNode(const char node_name[], NodeType) {}

void PropertyObserver::onLeavingNode(const char node_name[], NodeType) {}

} // namespace skottie

// ============================================================================
// 10. SlotManager.cpp
// ============================================================================

class skottie::SlotManager::ImageAssetProxy final : public skresources::ImageAsset {
public:
    explicit ImageAssetProxy(sk_sp<skresources::ImageAsset> asset)
        : fImageAsset(std::move(asset)) {}

    bool isMultiFrame() override { return true; }

    FrameData getFrameData(float t) override {
        if (fImageAsset) {
            return fImageAsset->getFrameData(t);
        }
        return { nullptr, SkSamplingOptions(SkFilterMode::kLinear, SkMipmapMode::kNearest),
                 SkMatrix::I(), SizeFit::kCenter };
    }

    void setImageAsset(sk_sp<skresources::ImageAsset> asset) {
        fImageAsset = std::move(asset);
    }

    sk_sp<const skresources::ImageAsset> getImageAsset() const {
        return fImageAsset;
    }

private:
    sk_sp<skresources::ImageAsset> fImageAsset;
};

skottie::SlotManager::SlotManager(sk_sp<skottie::internal::SceneGraphRevalidator> revalidator)
    : fRevalidator(std::move(revalidator)) {}

skottie::SlotManager::~SlotManager() = default;

bool skottie::SlotManager::setColorSlot(const SlotID& slotID, SkColor c) {
    auto c4f = SkColor4f::FromColor(c);
    ColorValue v{ c4f.fR, c4f.fG, c4f.fB, c4f.fA };
    const auto valueGroup = fColorMap.find(slotID);
    if (valueGroup) {
        for (auto& cPair : *valueGroup) {
            *(cPair.value) = v;
            cPair.adapter->onSync();
        }
        fRevalidator->revalidate();
        return true;
    }
    return false;
}

bool skottie::SlotManager::setImageSlot(const SlotID& slotID,
                                        const sk_sp<skresources::ImageAsset>& i) {
    const auto imageGroup = fImageMap.find(slotID);
    if (imageGroup) {
        for (auto& imageAsset : *imageGroup) {
            imageAsset->setImageAsset(i);
        }
        fRevalidator->revalidate();
        return true;
    }
    return false;
}

bool skottie::SlotManager::setScalarSlot(const SlotID& slotID, float s) {
    const auto valueGroup = fScalarMap.find(slotID);
    if (valueGroup) {
        for (auto& sPair : *valueGroup) {
            *(sPair.value) = s;
            sPair.adapter->onSync();
        }
        fRevalidator->revalidate();
        return true;
    }
    return false;
}

bool skottie::SlotManager::setVec2Slot(const SlotID& slotID, SkV2 v) {
    const auto valueGroup = fVec2Map.find(slotID);
    if (valueGroup) {
        for (auto& vPair : *valueGroup) {
            *(vPair.value) = v;
            vPair.adapter->onSync();
        }
        fRevalidator->revalidate();
        return true;
    }
    return false;
}

bool skottie::SlotManager::setTextSlot(const SlotID& slotID, const TextPropertyValue& t) {
    const auto adapterGroup = fTextMap.find(slotID);
    if (adapterGroup) {
        for (auto& textAdapter : *adapterGroup) {
            textAdapter->setText(t);
        }
        fRevalidator->revalidate();
        return true;
    }
    return false;
}

std::optional<SkColor> skottie::SlotManager::getColorSlot(const SlotID& slotID) const {
    const auto valueGroup = fColorMap.find(slotID);
    return valueGroup && !valueGroup->empty() ? std::optional<SkColor>(*(valueGroup->at(0).value))
                                              : std::nullopt;
}

sk_sp<const skresources::ImageAsset> skottie::SlotManager::getImageSlot(
        const SlotID& slotID) const {
    const auto imageGroup = fImageMap.find(slotID);
    return imageGroup && !imageGroup->empty() ? imageGroup->at(0)->getImageAsset() : nullptr;
}

std::optional<float> skottie::SlotManager::getScalarSlot(const SlotID& slotID) const {
    const auto valueGroup = fScalarMap.find(slotID);
    return valueGroup && !valueGroup->empty() ? std::optional<float>(*(valueGroup->at(0).value))
                                              : std::nullopt;
}

std::optional<SkV2> skottie::SlotManager::getVec2Slot(const SlotID& slotID) const {
    const auto valueGroup = fVec2Map.find(slotID);
    return valueGroup && !valueGroup->empty() ? std::optional<SkV2>(*(valueGroup->at(0).value))
                                              : std::nullopt;
}

std::optional<skottie::TextPropertyValue> skottie::SlotManager::getTextSlot(
        const SlotID& slotID) const {
    const auto adapterGroup = fTextMap.find(slotID);
    return adapterGroup && !adapterGroup->empty()
        ? std::optional<TextPropertyValue>(adapterGroup->at(0)->getText())
        : std::nullopt;
}

void skottie::SlotManager::trackColorValue(const SlotID& slotID, ColorValue* colorValue,
                                           sk_sp<internal::AnimatablePropertyContainer> adapter) {
    fColorMap[slotID].push_back({ colorValue, std::move(adapter) });
}

sk_sp<skresources::ImageAsset> skottie::SlotManager::trackImageValue(
        const SlotID& slotID, sk_sp<skresources::ImageAsset> imageAsset) {
    auto proxy = sk_make_sp<ImageAssetProxy>(std::move(imageAsset));
    fImageMap[slotID].push_back(proxy);
    return proxy;
}

void skottie::SlotManager::trackScalarValue(const SlotID& slotID, ScalarValue* scalarValue,
                                            sk_sp<internal::AnimatablePropertyContainer> adapter) {
    fScalarMap[slotID].push_back({ scalarValue, std::move(adapter) });
}

void skottie::SlotManager::trackVec2Value(const SlotID& slotID, Vec2Value* vec2Value,
                                          sk_sp<internal::AnimatablePropertyContainer> adapter) {
    fVec2Map[slotID].push_back({ vec2Value, std::move(adapter) });
}

void skottie::SlotManager::trackTextValue(const SlotID& slotID,
                                          sk_sp<internal::TextAdapter> adapter) {
    fTextMap[slotID].push_back(std::move(adapter));
}

skottie::SlotManager::SlotInfo skottie::SlotManager::getSlotInfo() const {
    SlotInfo sInfo;
    for (const auto& c : fColorMap) {
        sInfo.fColorSlotIDs.push_back(c.first);
    }
    for (const auto& s : fScalarMap) {
        sInfo.fScalarSlotIDs.push_back(s.first);
    }
    for (const auto& v : fVec2Map) {
        sInfo.fVec2SlotIDs.push_back(v.first);
    }
    for (const auto& i : fImageMap) {
        sInfo.fImageSlotIDs.push_back(i.first);
    }
    for (const auto& t : fTextMap) {
        sInfo.fTextSlotIDs.push_back(t.first);
    }
    return sInfo;
}

// ============================================================================
// 11. animator/Animator.cpp
// ============================================================================

namespace skottie::internal {

Animator::StateChanged AnimatablePropertyContainer::onSeek(float t) {
    bool changed = !fHasSynced;

    for (const auto& animator : fAnimators) {
        changed |= animator->seek(t);
    }

    if (changed) {
        this->onSync();
        fHasSynced = true;
    }

    return changed;
}

void AnimatablePropertyContainer::attachDiscardableAdapter(
        sk_sp<AnimatablePropertyContainer> child) {
    if (!child) {
        return;
    }

    if (child->isStatic()) {
        child->seek(0);
        return;
    }

    fAnimators.push_back(std::move(child));
}

void AnimatablePropertyContainer::shrink_to_fit() {
    fAnimators.shrink_to_fit();
}

bool AnimatablePropertyContainer::bindImpl(const AnimationBuilder& abuilder,
                                           const skjson::ObjectValue* jprop,
                                           AnimatorBuilder& builder) {
    if (!jprop) {
        return false;
    }

    if (const skjson::StringValue* jpropSlotID = (*jprop)["sid"]) {
        if (!abuilder.getSlotsRoot()) {
            abuilder.log(Logger::Level::kWarning, jprop,
                         "Slotid found but no slots were found in the json. Using default values.");
        } else {
            const skjson::ObjectValue* slot = (*(abuilder.getSlotsRoot()))[jpropSlotID->begin()];
            if (!slot) {
                abuilder.log(Logger::Level::kWarning, jprop,
                             "Specified slotID not found in 'slots'. Using default values.");
            } else {
                jprop = (*slot)["p"];
            }
        }
    }

    const auto& jpropA = (*jprop)["a"];
    const auto& jpropK = (*jprop)["k"];

    if (const skjson::StringValue* expr = (*jprop)["x"]) {
        if (!abuilder.expression_manager()) {
            abuilder.log(Logger::Level::kWarning, jprop,
                         "Expression encountered but ExpressionManager not provided.");
        } else {
            builder.parseValue(abuilder, jpropK);
            sk_sp<Animator> expression_animator = builder.makeFromExpression(
                *abuilder.expression_manager(), expr->begin());
            if (expression_animator) {
                fAnimators.push_back(std::move(expression_animator));
                return true;
            }
        }
    }

    if (!ParseDefault<bool>(jpropA, false)) {
        if (builder.parseValue(abuilder, jpropK)) {
            return true;
        }

        if (!jpropA.is<skjson::NullValue>()) {
            abuilder.log(Logger::Level::kError, jprop,
                         "Could not parse (explicit) static property.");
            return false;
        }
    }

    sk_sp<KeyframeAnimator> animator;
    const skjson::ArrayValue* jkfs = jpropK;
    if (jkfs && jkfs->size() > 0) {
        animator = builder.makeFromKeyframes(abuilder, *jkfs);
    }

    if (!animator) {
        abuilder.log(Logger::Level::kError, jprop, "Could not parse keyframed property.");
        return false;
    }

    if (animator->isConstant()) {
        animator->seek(0);
    } else {
        fAnimators.push_back(std::move(animator));
    }

    return true;
}

// ============================================================================
// 12. animator/KeyframeAnimator.cpp
// ============================================================================

KeyframeAnimator::~KeyframeAnimator() = default;

KeyframeAnimator::LERPInfo KeyframeAnimator::getLERPInfo(float t) const {
    SkASSERT(!fKFs.empty());

    size_t cached_idx = fCurrentSegment.kf0
        ? static_cast<size_t>(fCurrentSegment.kf0 - fKFs.data())
        : std::numeric_limits<size_t>::max();

    const auto info = skia_rs_skottie_core_get_lerp_info(
        reinterpret_cast<const SkiaRsKeyframeRec*>(fKFs.data()),
        fKFs.size(),
        reinterpret_cast<const SkiaRsCubicMapRaw*>(fCMs.data()),
        fCMs.size(),
        &cached_idx,
        t);

    if (cached_idx != std::numeric_limits<size_t>::max() && cached_idx + 1 < fKFs.size()) {
        fCurrentSegment = { &fKFs[cached_idx], &fKFs[cached_idx + 1] };
    }

    Keyframe::Value v0, v1;
    v0.idx = info.v0_bits;
    v1.idx = info.v1_bits;
    return { info.weight, v0, v1 };
}

KeyframeAnimator::KFSegment KeyframeAnimator::find_segment(float t) const {
    SkASSERT(fKFs.size() > 1);
    const size_t lo = skia_rs_skottie_core_find_segment(
        reinterpret_cast<const SkiaRsKeyframeRec*>(fKFs.data()), fKFs.size(), t);
    return { &fKFs[lo], &fKFs[lo + 1] };
}

float KeyframeAnimator::compute_weight(const KFSegment& seg, float t) const {
    SkASSERT(seg.contains(t));
    return skia_rs_skottie_core_compute_weight(
        reinterpret_cast<const SkiaRsKeyframeRec*>(seg.kf0),
        reinterpret_cast<const SkiaRsKeyframeRec*>(seg.kf1),
        t,
        reinterpret_cast<const SkiaRsCubicMapRaw*>(fCMs.data()),
        fCMs.size());
}

AnimatorBuilder::~AnimatorBuilder() = default;

bool AnimatorBuilder::parseKeyframes(const AnimationBuilder& abuilder,
                                     const skjson::ArrayValue& jkfs) {
    const auto parse_value = [&](const skjson::ObjectValue& jkf, size_t i, Keyframe::Value* v) {
        auto parsed = this->parseKFValue(abuilder, jkf, jkf["s"], v);
        if (!parsed && i > 0 && i == jkfs.size() - 1) {
            const skjson::ObjectValue* prev_kf = jkfs[i - 1];
            SkASSERT(prev_kf);
            parsed = this->parseKFValue(abuilder, jkf, (*prev_kf)["e"], v);
        }
        return parsed;
    };

    const bool is_scalar = (keyframe_type == Keyframe::Value::Type::kScalar);
    bool constant_value = true;

    fKFs.reserve(jkfs.size());

    for (size_t i = 0; i < jkfs.size(); ++i) {
        const skjson::ObjectValue* jkf = jkfs[i];
        if (!jkf) {
            return false;
        }

        float t;
        if (!::skottie::Parse<float>((*jkf)["t"], &t)) {
            return false;
        }

        Keyframe::Value v;
        if (!parse_value(*jkf, i, &v)) {
            return false;
        }

        if (i > 0) {
            auto& prev_kf = fKFs.back();
            if (t < prev_kf.t) {
                return false;
            }
            if (skia_rs_skottie_core_kf_value_equals(v.idx, prev_kf.v.idx, is_scalar)) {
                prev_kf.mapping = Keyframe::kConstantMapping;
            }
        }

        fKFs.push_back({ t, v, this->parseMapping(*jkf) });

        constant_value = constant_value &&
            skia_rs_skottie_core_kf_value_equals(v.idx, fKFs.front().v.idx, is_scalar);
    }

    SkASSERT(fKFs.size() == jkfs.size());
    fCMs.shrink_to_fit();

    if (constant_value) {
        fKFs.resize(1);
    }

    return true;
}

uint32_t AnimatorBuilder::parseMapping(const skjson::ObjectValue& jkf) {
    const bool is_hold = ParseDefault(jkf["h"], false);
    SkPoint c0 = { 0, 0 }, c1 = { 0, 0 };
    const bool has_handles = !is_hold && ::skottie::Parse(jkf["o"], &c0)
                                      && ::skottie::Parse(jkf["i"], &c1);

    bool append_cubic = false;
    SkiaRsCubicMapRaw cm_raw = {};
    const uint32_t mapping = skia_rs_skottie_core_classify_mapping(
        is_hold, has_handles,
        c0.fX, c0.fY, c1.fX, c1.fY,
        prev_c0.fX, prev_c0.fY, prev_c1.fX, prev_c1.fY,
        fCMs.size(), &append_cubic, &cm_raw);

    if (append_cubic) {
        fCMs.emplace_back(c0, c1);
        prev_c0 = c0;
        prev_c1 = c1;
    }

    return mapping;
}

// ============================================================================
// 13. animator/ScalarKeyframeAnimator.cpp
// ============================================================================

namespace {

class ScalarKeyframeAnimator final : public KeyframeAnimator {
public:
    ScalarKeyframeAnimator(std::vector<Keyframe> kfs,
                           std::vector<SkCubicMap> cms,
                           ScalarValue* target_value)
        : INHERITED(std::move(kfs), std::move(cms))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        const auto lerp_info = this->getLERPInfo(t);
        return skia_rs_skottie_core_lerp_scalar(
            lerp_info.vrec0.flt, lerp_info.vrec1.flt, lerp_info.weight, fTarget);
    }

    ScalarValue* fTarget;
    using INHERITED = KeyframeAnimator;
};

class ScalarExpressionAnimator final : public Animator {
public:
    ScalarExpressionAnimator(sk_sp<ExpressionEvaluator<ScalarValue>> expression_evaluator,
                             ScalarValue* target_value)
        : fExpressionEvaluator(std::move(expression_evaluator))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        auto old_value = *fTarget;
        *fTarget = fExpressionEvaluator->evaluate(t);
        return *fTarget != old_value;
    }

    sk_sp<ExpressionEvaluator<ScalarValue>> fExpressionEvaluator;
    ScalarValue* fTarget;
};

class ScalarAnimatorBuilder final : public AnimatorBuilder {
public:
    explicit ScalarAnimatorBuilder(ScalarValue* target)
        : INHERITED(Keyframe::Value::Type::kScalar)
        , fTarget(target) {}

    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& abuilder,
                                              const skjson::ArrayValue& jkfs) override {
        SkASSERT(jkfs.size() > 0);
        if (!this->parseKeyframes(abuilder, jkfs)) {
            return nullptr;
        }
        return sk_sp<ScalarKeyframeAnimator>(
            new ScalarKeyframeAnimator(std::move(fKFs), std::move(fCMs), fTarget));
    }

    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        sk_sp<ExpressionEvaluator<ScalarValue>> expression_evaluator =
            em.createNumberExpressionEvaluator(expr);
        return sk_make_sp<ScalarExpressionAnimator>(expression_evaluator, fTarget);
    }

    bool parseValue(const AnimationBuilder&, const skjson::Value& jv) const override {
        return ::skottie::Parse(jv, fTarget);
    }

private:
    bool parseKFValue(const AnimationBuilder&,
                      const skjson::ObjectValue&,
                      const skjson::Value& jv,
                      Keyframe::Value* v) override {
        return ::skottie::Parse(jv, &v->flt);
    }

    ScalarValue* fTarget;
    using INHERITED = AnimatorBuilder;
};

} // namespace

template <>
bool AnimatablePropertyContainer::bind<ScalarValue>(const AnimationBuilder& abuilder,
                                                    const skjson::ObjectValue* jprop,
                                                    ScalarValue* v) {
    if (const auto* sid = ParseSlotID(jprop)) {
        fHasSlotID = true;
        abuilder.fSlotManager->trackScalarValue(SkString(sid->begin()), v, sk_ref_sp(this));
    }
    ScalarAnimatorBuilder builder(v);
    return this->bindImpl(abuilder, jprop, builder);
}

// ============================================================================
// 14. animator/TextKeyframeAnimator.cpp
// ============================================================================

namespace {

class TextKeyframeAnimator final : public KeyframeAnimator {
public:
    TextKeyframeAnimator(std::vector<Keyframe> kfs, std::vector<SkCubicMap> cms,
                         std::vector<TextValue> vs, TextValue* target_value)
        : INHERITED(std::move(kfs), std::move(cms))
        , fValues(std::move(vs))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        const auto& lerp_info = this->getLERPInfo(t);
        if (*fTarget != fValues[SkToSizeT(lerp_info.vrec0.idx)]) {
            *fTarget = fValues[SkToSizeT(lerp_info.vrec0.idx)];
            return true;
        }
        return false;
    }

    const std::vector<TextValue> fValues;
    TextValue*                   fTarget;
    using INHERITED = KeyframeAnimator;
};

class TextExpressionAnimator final : public Animator {
public:
    TextExpressionAnimator(sk_sp<ExpressionEvaluator<SkString>> expression_evaluator,
                           TextValue* target_value)
        : fExpressionEvaluator(std::move(expression_evaluator))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        SkString old_value = fTarget->fText;
        fTarget->fText = fExpressionEvaluator->evaluate(t);
        return fTarget->fText != old_value;
    }

    sk_sp<ExpressionEvaluator<SkString>> fExpressionEvaluator;
    TextValue* fTarget;
};

class TextAnimatorBuilder final : public AnimatorBuilder {
public:
    explicit TextAnimatorBuilder(TextValue* target)
        : INHERITED(Keyframe::Value::Type::kIndex)
        , fTarget(target) {}

    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& abuilder,
                                              const skjson::ArrayValue& jkfs) override {
        SkASSERT(jkfs.size() > 0);
        fValues.reserve(jkfs.size());
        if (!this->parseKeyframes(abuilder, jkfs)) {
            return nullptr;
        }
        fValues.shrink_to_fit();

        return sk_sp<TextKeyframeAnimator>(
            new TextKeyframeAnimator(std::move(fKFs),
                                     std::move(fCMs),
                                     std::move(fValues),
                                     fTarget));
    }

    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        sk_sp<ExpressionEvaluator<SkString>> expression_evaluator =
            em.createStringExpressionEvaluator(expr);
        return sk_make_sp<TextExpressionAnimator>(expression_evaluator, fTarget);
    }

    bool parseValue(const AnimationBuilder& abuilder, const skjson::Value& jv) const override {
        return Parse(jv, abuilder, fTarget);
    }

private:
    bool parseKFValue(const AnimationBuilder& abuilder,
                      const skjson::ObjectValue&,
                      const skjson::Value& jv,
                      Keyframe::Value* v) override {
        TextValue val;
        if (!Parse(jv, abuilder, &val)) {
            return false;
        }
        if (fValues.empty() || val != fValues.back()) {
            fValues.push_back(std::move(val));
        }
        v->idx = SkToU32(fValues.size() - 1);
        return true;
    }

    std::vector<TextValue> fValues;
    TextValue*             fTarget;
    using INHERITED = AnimatorBuilder;
};

} // namespace

template <>
bool AnimatablePropertyContainer::bind<TextValue>(const AnimationBuilder& abuilder,
                                                  const skjson::ObjectValue* jprop,
                                                  TextValue* v) {
    TextAnimatorBuilder builder(v);
    return this->bindImpl(abuilder, jprop, builder);
}

// ============================================================================
// 15. animator/Vec2KeyframeAnimator.cpp
// ============================================================================

namespace {

class Vec2KeyframeAnimator final : public KeyframeAnimator {
public:
    struct SpatialValue {
        Vec2Value               v2;
        sk_sp<SkContourMeasure> cmeasure;
    };

    Vec2KeyframeAnimator(std::vector<Keyframe> kfs, std::vector<SkCubicMap> cms,
                         std::vector<SpatialValue> vs, Vec2Value* vec_target, float* rot_target)
        : INHERITED(std::move(kfs), std::move(cms))
        , fValues(std::move(vs))
        , fVecTarget(vec_target)
        , fRotTarget(rot_target) {}

private:
    StateChanged update(const Vec2Value& new_vec_value, const Vec2Value& new_tan_value) {
        auto changed = (new_vec_value != *fVecTarget);
        *fVecTarget = new_vec_value;

        if (fRotTarget) {
            const float new_rot_value =
                skia_rs_skottie_core_vec2_tangent_to_degrees(new_tan_value.x, new_tan_value.y);
            changed |= (new_rot_value != *fRotTarget);
            *fRotTarget = new_rot_value;
        }

        return changed;
    }

    StateChanged onSeek(float t) override {
        const auto raw_lerp = this->getLERPInfo(t);
        const SkiaRsLerpInfo in_li = { raw_lerp.weight, raw_lerp.vrec0.idx, raw_lerp.vrec1.idx };
        const SkiaRsLerpInfo adj = skia_rs_skottie_core_vec2_adjust_for_rotation(
            in_li, fValues.size(), fRotTarget != nullptr);

        const auto& v0 = fValues[adj.v0_bits];
        if (v0.cmeasure) {
            SkPoint pos;
            SkVector tan;
            const float len = v0.cmeasure->length();
            const float distance = len * adj.weight;
            if (v0.cmeasure->getPosTan(distance, &pos, &tan)) {
                float p[2] = { pos.fX, pos.fY };
                const float tv[2] = { tan.fX, tan.fY };
                skia_rs_skottie_core_vec2_extrapolate_spatial(p, tv, len, adj.weight);
                return this->update({ p[0], p[1] }, { tan.fX, tan.fY });
            }
        }

        const auto& v1 = fValues[adj.v1_bits];
        const auto tan = v1.v2 - v0.v2;
        return this->update(Lerp(v0.v2, v1.v2, adj.weight), tan);
    }

    const std::vector<Vec2KeyframeAnimator::SpatialValue> fValues;
    Vec2Value* fVecTarget;
    float*     fRotTarget;
    using INHERITED = KeyframeAnimator;
};

class Vec2ExpressionAnimator final : public Animator {
public:
    Vec2ExpressionAnimator(sk_sp<ExpressionEvaluator<std::vector<float>>> expression_evaluator,
                           Vec2Value* target_value)
        : fExpressionEvaluator(std::move(expression_evaluator))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        auto old_value = *fTarget;
        std::vector<float> result = fExpressionEvaluator->evaluate(t);
        fTarget->x = result.size() > 0 ? result[0] : 0;
        fTarget->y = result.size() > 1 ? result[1] : 0;
        return *fTarget != old_value;
    }

    sk_sp<ExpressionEvaluator<std::vector<float>>> fExpressionEvaluator;
    Vec2Value* fTarget;
};

class Vec2AnimatorBuilder final : public AnimatorBuilder {
public:
    Vec2AnimatorBuilder(Vec2Value* vec_target, float* rot_target)
        : INHERITED(Keyframe::Value::Type::kIndex)
        , fVecTarget(vec_target)
        , fRotTarget(rot_target) {}

    sk_sp<KeyframeAnimator> makeFromKeyframes(const AnimationBuilder& abuilder,
                                              const skjson::ArrayValue& jkfs) override {
        SkASSERT(jkfs.size() > 0);
        fValues.reserve(jkfs.size());
        if (!this->parseKeyframes(abuilder, jkfs)) {
            return nullptr;
        }
        fValues.shrink_to_fit();

        return sk_sp<Vec2KeyframeAnimator>(
            new Vec2KeyframeAnimator(std::move(fKFs),
                                     std::move(fCMs),
                                     std::move(fValues),
                                     fVecTarget,
                                     fRotTarget));
    }

    sk_sp<Animator> makeFromExpression(ExpressionManager& em, const char* expr) override {
        sk_sp<ExpressionEvaluator<std::vector<SkScalar>>> expression_evaluator =
            em.createArrayExpressionEvaluator(expr);
        return sk_make_sp<Vec2ExpressionAnimator>(expression_evaluator, fVecTarget);
    }

    bool parseValue(const AnimationBuilder&, const skjson::Value& jv) const override {
        return ::skottie::Parse(jv, fVecTarget);
    }

private:
    void backfill_spatial(const Vec2KeyframeAnimator::SpatialValue& val) {
        SkASSERT(!fValues.empty());
        auto& prev_val = fValues.back();
        SkASSERT(!prev_val.cmeasure);

        if (!skia_rs_skottie_core_vec2_needs_spatial_curve(
                prev_val.v2.x, prev_val.v2.y,
                val.v2.x, val.v2.y,
                fTo.x, fTo.y,
                fTi.x, fTi.y)) {
            return;
        }

        SkPathBuilder p;
        p.moveTo(prev_val.v2.x, prev_val.v2.y);
        p.cubicTo(prev_val.v2.x + fTo.x, prev_val.v2.y + fTo.y,
                  val.v2.x + fTi.x,      val.v2.y + fTi.y,
                  val.v2.x,              val.v2.y);
        prev_val.cmeasure = SkContourMeasureIter(p.detach(), false).next();
    }

    bool parseKFValue(const AnimationBuilder&,
                      const skjson::ObjectValue& jkf,
                      const skjson::Value& jv,
                      Keyframe::Value* v) override {
        Vec2KeyframeAnimator::SpatialValue val;
        if (!::skottie::Parse(jv, &val.v2)) {
            return false;
        }

        if (fPendingSpatial) {
            this->backfill_spatial(val);
        }

        fTi             = ParseDefault<SkV2>(jkf["ti"], { 0, 0 });
        fTo             = ParseDefault<SkV2>(jkf["to"], { 0, 0 });
        fPendingSpatial = (fTi != SkV2{ 0, 0 } || fTo != SkV2{ 0, 0 });

        if (fValues.empty() || val.v2 != fValues.back().v2 || fPendingSpatial) {
            fValues.push_back(std::move(val));
        }

        v->idx = SkToU32(fValues.size() - 1);
        return true;
    }

    std::vector<Vec2KeyframeAnimator::SpatialValue> fValues;
    Vec2Value* fVecTarget;
    float*     fRotTarget;
    SkV2       fTi{ 0, 0 },
               fTo{ 0, 0 };
    bool       fPendingSpatial = false;
    using INHERITED = AnimatorBuilder;
};

} // namespace

bool AnimatablePropertyContainer::bindAutoOrientable(const AnimationBuilder& abuilder,
                                                     const skjson::ObjectValue* jprop,
                                                     Vec2Value* v, float* orientation) {
    if (!jprop) {
        return false;
    }

    if (const auto* sid = ParseSlotID(jprop)) {
        fHasSlotID = true;
        abuilder.fSlotManager->trackVec2Value(SkString(sid->begin()), v, sk_ref_sp(this));
    }

    if (!ParseDefault<bool>((*jprop)["s"], false)) {
        Vec2AnimatorBuilder builder(v, orientation);
        return this->bindImpl(abuilder, jprop, builder);
    }

    bool boundX = this->bind(abuilder, (*jprop)["x"], &v->x);
    bool boundY = this->bind(abuilder, (*jprop)["y"], &v->y);
    return boundX || boundY;
}

template <>
bool AnimatablePropertyContainer::bind<Vec2Value>(const AnimationBuilder& abuilder,
                                                  const skjson::ObjectValue* jprop,
                                                  Vec2Value* v) {
    return this->bindAutoOrientable(abuilder, jprop, v, nullptr);
}

} // namespace skottie::internal

// ============================================================================
// 16. animator/VectorKeyframeAnimator.cpp
// ============================================================================

namespace skottie {

static bool parse_array(const skjson::ArrayValue* ja, float* a, size_t count) {
    if (!ja || ja->size() != count) {
        return false;
    }

    for (size_t i = 0; i < count; ++i) {
        if (!Parse((*ja)[i], a + i)) {
            return false;
        }
    }

    return true;
}

VectorValue::operator SkV3() const {
    float out[3];
    skia_rs_skottie_core_vector_to_v3(this->data(), this->size(), out);
    return { out[0], out[1], out[2] };
}

ColorValue::operator SkColor() const {
    return static_cast<SkColor4f>(*this).toSkColor();
}

ColorValue::operator SkColor4f() const {
    float out[4];
    skia_rs_skottie_core_color_to_rgba4f(this->data(), this->size(), out);
    return { out[0], out[1], out[2], out[3] };
}

namespace internal {
namespace {

class VectorKeyframeAnimator final : public KeyframeAnimator {
public:
    VectorKeyframeAnimator(std::vector<Keyframe> kfs,
                           std::vector<SkCubicMap> cms,
                           std::vector<float> storage,
                           size_t vec_len,
                           std::vector<float>* target_value)
        : INHERITED(std::move(kfs), std::move(cms))
        , fStorage(std::move(storage))
        , fVecLen(vec_len)
        , fTarget(target_value) {
        fTarget->resize(fVecLen);
    }

private:
    StateChanged onSeek(float t) override {
        const auto lerp_info = this->getLERPInfo(t);
        SkASSERT(lerp_info.vrec0.idx + fVecLen <= fStorage.size());
        SkASSERT(lerp_info.vrec1.idx + fVecLen <= fStorage.size());
        SkASSERT(fTarget->size() == fVecLen);

        const bool is_constant = lerp_info.vrec0.equals(
            lerp_info.vrec1, Keyframe::Value::Type::kIndex);
        return skia_rs_skottie_core_lerp_vector(
            fStorage.data() + lerp_info.vrec0.idx,
            fStorage.data() + lerp_info.vrec1.idx,
            fVecLen,
            lerp_info.weight,
            is_constant,
            fTarget->data());
    }

    const std::vector<float> fStorage;
    const size_t             fVecLen;
    std::vector<float>*      fTarget;
    using INHERITED = KeyframeAnimator;
};

class VectorExpressionAnimator final : public Animator {
public:
    VectorExpressionAnimator(sk_sp<ExpressionEvaluator<std::vector<float>>> expression_evaluator,
                             std::vector<float>* target_value)
        : fExpressionEvaluator(std::move(expression_evaluator))
        , fTarget(target_value) {}

private:
    StateChanged onSeek(float t) override {
        std::vector<float> result = fExpressionEvaluator->evaluate(t);
        return skia_rs_skottie_core_apply_vector_expression(
            result.data(), result.size(), fTarget->data(), fTarget->size());
    }

    sk_sp<ExpressionEvaluator<std::vector<float>>> fExpressionEvaluator;
    std::vector<float>* fTarget;
};

} // namespace

VectorAnimatorBuilder::VectorAnimatorBuilder(std::vector<float>* target,
                                             VectorLenParser parse_len,
                                             VectorDataParser parse_data)
    : INHERITED(Keyframe::Value::Type::kIndex)
    , fParseLen(parse_len)
    , fParseData(parse_data)
    , fTarget(target) {}

sk_sp<KeyframeAnimator> VectorAnimatorBuilder::makeFromKeyframes(const AnimationBuilder& abuilder,
                                                                 const skjson::ArrayValue& jkfs) {
    SkASSERT(jkfs.size() > 0);

    const skjson::ObjectValue* jkf0 = jkfs[0];
    if (!jkf0 || !fParseLen((*jkf0)["s"], &fVecLen)) {
        return nullptr;
    }

    size_t total_size = 0;
    if (!skia_rs_skottie_core_validate_vector_storage(fVecLen, jkfs.size(), &total_size)) {
        return nullptr;
    }
    fStorage.resize(total_size);

    if (!this->parseKeyframes(abuilder, jkfs)) {
        return nullptr;
    }

    SkASSERT(fCurrentVec <= jkfs.size());
    fStorage.resize(fCurrentVec * fVecLen);
    fStorage.shrink_to_fit();

    return sk_sp<VectorKeyframeAnimator>(
        new VectorKeyframeAnimator(std::move(fKFs),
                                   std::move(fCMs),
                                   std::move(fStorage),
                                   fVecLen,
                                   fTarget));
}

sk_sp<Animator> VectorAnimatorBuilder::makeFromExpression(ExpressionManager& em,
                                                          const char* expr) {
    sk_sp<ExpressionEvaluator<std::vector<SkScalar>>> expression_evaluator =
        em.createArrayExpressionEvaluator(expr);
    return sk_make_sp<VectorExpressionAnimator>(expression_evaluator, fTarget);
}

bool VectorAnimatorBuilder::parseValue(const AnimationBuilder&,
                                       const skjson::Value& jv) const {
    size_t vec_len;
    if (!this->fParseLen(jv, &vec_len)) {
        return false;
    }

    fTarget->resize(vec_len);
    return fParseData(jv, vec_len, fTarget->data());
}

bool VectorAnimatorBuilder::parseKFValue(const AnimationBuilder&,
                                         const skjson::ObjectValue&,
                                         const skjson::Value& jv,
                                         Keyframe::Value* kfv) {
    auto offset = fCurrentVec * fVecLen;
    SkASSERT(offset + fVecLen <= fStorage.size());

    if (!fParseData(jv, fVecLen, fStorage.data() + offset)) {
        return false;
    }

    SkASSERT(!fCurrentVec || offset >= fVecLen);
    if (fCurrentVec > 0 && !std::memcmp(fStorage.data() + offset,
                                        fStorage.data() + offset - fVecLen,
                                        fVecLen * sizeof(float))) {
        offset -= fVecLen;
    } else {
        fCurrentVec += 1;
    }

    kfv->idx = SkToU32(offset);
    return true;
}

template <>
bool AnimatablePropertyContainer::bind<VectorValue>(const AnimationBuilder& abuilder,
                                                    const skjson::ObjectValue* jprop,
                                                    VectorValue* v) {
    if (!jprop) {
        return false;
    }

    if (!ParseDefault<bool>((*jprop)["s"], false)) {
        VectorAnimatorBuilder builder(
            v,
            [](const skjson::Value& jv, size_t* len) -> bool {
                if (const skjson::ArrayValue* ja = jv) {
                    *len = ja->size();
                    return true;
                }
                return false;
            },
            [](const skjson::Value& jv, size_t len, float* data) {
                return parse_array(jv, data, len);
            });

        return this->bindImpl(abuilder, jprop, builder);
    }

    *v = { 0, 0, 0 };
    bool boundX = this->bind(abuilder, (*jprop)["x"], v->data() + 0);
    bool boundY = this->bind(abuilder, (*jprop)["y"], v->data() + 1);
    bool boundZ = this->bind(abuilder, (*jprop)["z"], v->data() + 2);
    return boundX || boundY || boundZ;
}

template <>
bool AnimatablePropertyContainer::bind<ColorValue>(const AnimationBuilder& abuilder,
                                                   const skjson::ObjectValue* jprop,
                                                   ColorValue* v) {
    if (const auto* sid = ParseSlotID(jprop)) {
        fHasSlotID = true;
        abuilder.fSlotManager->trackColorValue(SkString(sid->begin()), v, sk_ref_sp(this));
    }
    return this->bind(abuilder, jprop, static_cast<VectorValue*>(v));
}

} // namespace internal

// ============================================================================
// 17. animator/ShapeKeyframeAnimator.cpp
// ============================================================================

enum ShapeEncodingInfo : size_t {
    kX_Index         = 0,
    kY_Index         = 1,
    kInX_Index       = 2,
    kInY_Index       = 3,
    kOutX_Index      = 4,
    kOutY_Index      = 5,
    kFloatsPerVertex = 6
};

static const skjson::ObjectValue* shape_root(const skjson::Value& jv) {
    if (const skjson::ArrayValue* av = jv) {
        if (av->size() == 1) {
            return (*av)[0];
        }
    }
    return jv;
}

static bool parse_encoding_len(const skjson::Value& jv, size_t* len) {
    if (const auto* jshape = shape_root(jv)) {
        if (const skjson::ArrayValue* jvs = (*jshape)["v"]) {
            *len = skia_rs_skottie_core_shape_encoding_len(jvs->size());
            return true;
        }
    }
    return false;
}

static bool parse_encoding_data(const skjson::Value& jv, size_t data_len, float data[]) {
    const auto* jshape = shape_root(jv);
    if (!jshape) {
        return false;
    }

    const skjson::ArrayValue* jvs = (*jshape)["v"];
    const skjson::ArrayValue* jis = (*jshape)["i"];
    const skjson::ArrayValue* jos = (*jshape)["o"];

    if (!jvs || data_len != skia_rs_skottie_core_shape_encoding_len(jvs->size())) {
        return false;
    }

    auto parse_point = [](const skjson::ArrayValue* ja, size_t i, float* x, float* y) {
        SkASSERT(ja);
        const skjson::ArrayValue* jpt = (*ja)[i];
        if (!jpt || jpt->size() != 2ul) {
            return false;
        }
        return Parse((*jpt)[0], x) && Parse((*jpt)[1], y);
    };

    auto parse_optional_point = [&parse_point](const skjson::ArrayValue* ja, size_t i,
                                               float* x, float* y) {
        if (!ja || i >= ja->size()) {
            *x = *y = 0;
            return true;
        }
        return parse_point(*ja, i, x, y);
    };

    for (size_t i = 0; i < jvs->size(); ++i) {
        float* dst = data + i * kFloatsPerVertex;
        SkASSERT(dst + kFloatsPerVertex <= data + data_len);

        if (!parse_point         (jvs, i, dst + kX_Index,    dst + kY_Index) ||
            !parse_optional_point(jis, i, dst + kInX_Index,  dst + kInY_Index) ||
            !parse_optional_point(jos, i, dst + kOutX_Index, dst + kOutY_Index)) {
            return false;
        }
    }

    data[data_len - 1] = ParseDefault<bool>((*jshape)["c"], false);
    return true;
}

ShapeValue::operator SkPath() const {
    const auto vertex_count = this->size() / kFloatsPerVertex;
    SkPathBuilder path;
    if (vertex_count) {
        path.incReserve(1 + SkToInt(vertex_count * 3));
    }

    auto emit = [](void* ctx, uint8_t kind,
                   float c0x, float c0y, float c1x, float c1y, float p1x, float p1y) {
        auto* pb = static_cast<SkPathBuilder*>(ctx);
        switch (kind) {
        case 0: pb->moveTo(p1x, p1y); break;
        case 1: pb->lineTo(p1x, p1y); break;
        case 2: pb->cubicTo({ c0x, c0y }, { c1x, c1y }, { p1x, p1y }); break;
        case 3: pb->close(); break;
        default: break;
        }
    };

    skia_rs_skottie_core_decode_shape(this->data(), this->size(), emit, &path);
    return path.detach();
}

namespace internal {

template <>
bool AnimatablePropertyContainer::bind<ShapeValue>(const AnimationBuilder& abuilder,
                                                   const skjson::ObjectValue* jprop,
                                                   ShapeValue* v) {
    VectorAnimatorBuilder builder(v, parse_encoding_len, parse_encoding_data);
    return this->bindImpl(abuilder, jprop, builder);
}

} // namespace internal

} // namespace skottie
