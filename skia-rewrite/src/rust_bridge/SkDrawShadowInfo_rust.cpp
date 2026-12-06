/*
 * Safe Rust bridge for src/core/SkDrawShadowInfo.cpp (GN target :core).
 */

#include "src/core/SkDrawShadowInfo.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRect.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"

#include <bit>

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkPoint3) == sizeof(Point3));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkDrawShadowRec) == 40);

namespace SkDrawShadowMetrics {

bool GetSpotShadowTransform(const SkPoint3& lightPos, SkScalar lightRadius,
                            const SkMatrix& ctm, const SkPoint3& zPlaneParams,
                            const SkRect& pathBounds, bool directional,
                            SkMatrix* shadowTransform, SkScalar* radius) {
    return skia_rs_shadow_get_spot_transform(
            std::bit_cast<Point3>(lightPos), lightRadius,
            reinterpret_cast<const Matrix*>(&ctm), std::bit_cast<Point3>(zPlaneParams),
            std::bit_cast<Rect>(pathBounds), directional,
            reinterpret_cast<Matrix*>(shadowTransform), radius);
}

void GetLocalBounds(const SkPath& path, const SkDrawShadowRec& rec, const SkMatrix& ctm,
                    SkRect* bounds) {
    *bounds = std::bit_cast<SkRect>(skia_rs_shadow_get_local_bounds(
            std::bit_cast<Rect>(path.getBounds()),
            reinterpret_cast<const DrawShadowRec*>(&rec),
            reinterpret_cast<const Matrix*>(&ctm)));
}

}  // namespace SkDrawShadowMetrics
