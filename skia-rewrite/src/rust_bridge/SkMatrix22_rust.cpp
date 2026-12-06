/*
 * Safe Rust bridge for src/utils/SkMatrix22.cpp (Layer 1.2 skia-rs-geometry).
 */

#include "src/utils/SkMatrix22.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "src/rust_bridge/gen/skia_rs_geometry.h"

void SkComputeGivensRotation(const SkVector& h, SkMatrix* G) {
    float s = 0.0f, c = 0.0f;
    skia_rs_compute_givens_rotation(SkiaRsPoint{h.fX, h.fY}, &s, &c);
    G->setSinCos(s, c);
}
