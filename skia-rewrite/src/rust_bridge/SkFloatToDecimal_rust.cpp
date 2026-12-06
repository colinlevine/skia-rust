/*
 * Safe Rust bridge for SkFloatToDecimal (backed by skia-rs-math::float_to_decimal).
 */

#include "src/utils/SkFloatToDecimal.h"
#include "src/rust_bridge/gen/skia_rs_math.h"

unsigned SkFloatToDecimal(float value, char output[kMaximumSkFloatToDecimalLength]) {
    static_assert(kMaximumSkFloatToDecimalLength == 49, "");
    return skia_rs_float_to_decimal(value, reinterpret_cast<uint8_t*>(output));
}
