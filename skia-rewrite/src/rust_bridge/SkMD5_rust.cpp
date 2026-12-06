/*
 * Safe Rust bridge for SkMD5 (backed by skia-rs-math::md5 via skia-rs-ffi).
 */

#include "src/core/SkMD5.h"

#include "include/core/SkSpan.h"
#include "src/core/SkUtils.h"
#include "src/rust_bridge/gen/skia_rs_md5.h"

#include <cstdint>
#include <cstring>

namespace {
SkiaRsMd5 pack_md5(uint64_t byteCount, const uint32_t state[4], const uint8_t buf[64]) {
    SkiaRsMd5 raw{byteCount, {}, {}};
    std::memcpy(raw.state, state, sizeof(raw.state));
    std::memcpy(raw.buffer, buf, sizeof(raw.buffer));
    return raw;
}
void unpack_md5(const SkiaRsMd5& raw, uint64_t& byteCount, uint32_t state[4], uint8_t buf[64]) {
    byteCount = raw.byte_count;
    std::memcpy(state, raw.state, sizeof(raw.state));
    std::memcpy(buf, raw.buffer, sizeof(raw.buffer));
}
}  // namespace

SkMD5::SkMD5() : byteCount(0) {
    SkiaRsMd5 raw;
    skia_rs_md5_init(&raw);
    unpack_md5(raw, this->byteCount, this->state.data(), this->buffer.data());
}

bool SkMD5::write(const void* buf, size_t inputLength) {
    return this->write(SK_UNSAFE_TODO(SkSpan(static_cast<const uint8_t*>(buf), inputLength)));
}

bool SkMD5::write(SkSpan<const uint8_t> input) {
    SkiaRsMd5 raw = pack_md5(this->byteCount, this->state.data(), this->buffer.data());
    skia_rs_md5_update(&raw, input.data(), input.size());
    unpack_md5(raw, this->byteCount, this->state.data(), this->buffer.data());
    return true;
}

SkMD5::Digest SkMD5::finish() {
    SkiaRsMd5 raw = pack_md5(this->byteCount, this->state.data(), this->buffer.data());
    SkMD5::Digest digest;
    skia_rs_md5_finish(&raw, digest.data.data());
    unpack_md5(raw, this->byteCount, this->state.data(), this->buffer.data());
    return digest;
}

static SkString to_hex_string(SkSpan<const uint8_t, 16> data, SkSpan<const char, 16> hexDigits) {
    static_assert(data.size() == sizeof(SkMD5::Digest::data));
    SkString hexString(2 * data.size());
    for (size_t i = 0; i < data.size(); ++i) {
        uint8_t byte = data[i];
        hexString[2 * i + 0] = hexDigits[byte >> 4];
        hexString[2 * i + 1] = hexDigits[byte & 0xF];
    }
    return hexString;
}

SkString SkMD5::Digest::toHexString() const {
    return to_hex_string(data, SkHexadecimalDigits::gUpper);
}

SkString SkMD5::Digest::toLowercaseHexString() const {
    return to_hex_string(data, SkHexadecimalDigits::gLower);
}
