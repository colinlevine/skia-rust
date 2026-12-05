/*
 * Safe Rust bridge for `modules/jsonreader/SkJSONReader.cpp`
 * (Phase 5.3 / 5.5 `skia-rs-xml-json`, modules/jsonreader:jsonreader).
 *
 * Parsing, unescaping, number parsing, short-string packing, arena materialization,
 * and JSON serialization execute directly in Rust (`skia-rs-xml-json`).
 */

#include "modules/jsonreader/SkJSONReader.h"

#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/rust_bridge/gen/skia_rs_xml_json.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>

namespace skjson {

static_assert(sizeof(Value) == 8 && alignof(Value) == 8, "");
static constexpr size_t kRecAlign = alignof(Value);

void Value::init_tagged(Tag t) {
    memset(fData8, 0, sizeof(fData8));
    fData8[0] = SkTo<uint8_t>(t);
}

void Value::init_tagged_pointer(Tag t, void* p) {
    if (sizeof(Value) == sizeof(uintptr_t)) {
        *this->cast<uintptr_t>() = reinterpret_cast<uintptr_t>(p);
        SkASSERT(!(fData8[0] & kTagMask));
        fData8[0] |= SkTo<uint8_t>(t);
    } else {
        this->init_tagged(t);
        *this->cast<uintptr_t>() = reinterpret_cast<uintptr_t>(p);
    }
}

NullValue::NullValue() { this->init_tagged(Tag::kNull); }

BoolValue::BoolValue(bool b) {
    this->init_tagged(Tag::kBool);
    *this->cast<bool>() = b;
}

NumberValue::NumberValue(int32_t i) {
    this->init_tagged(Tag::kInt);
    *this->cast<int32_t>() = i;
}

NumberValue::NumberValue(float f) {
    this->init_tagged(Tag::kFloat);
    *this->cast<float>() = f;
}

template <typename T, size_t extra = 0>
static void* MakeVector(size_t vec_size, const void* src, size_t src_size, SkArenaAlloc& alloc) {
    static constexpr size_t kHeaderSize = std::max(sizeof(size_t), alignof(T));
    auto* sz = reinterpret_cast<size_t*>(
            alloc.makeBytesAlignedTo(kHeaderSize + vec_size * sizeof(T) + extra, kRecAlign));
    *sz = vec_size;
    sk_careful_memcpy(SkTAddOffset<void>(sz, kHeaderSize), src, src_size * sizeof(T));
    return sz;
}

ArrayValue::ArrayValue(const Value* src, size_t size, SkArenaAlloc& alloc) {
    this->init_tagged_pointer(Tag::kArray, MakeVector<Value>(size, src, size, alloc));
}

StringValue::StringValue() { this->init_tagged(Tag::kShortString); }

StringValue::StringValue(const char* src, SkArenaAlloc& alloc)
    : StringValue(src, strlen(src), alloc) {}

StringValue::StringValue(const char* src, size_t size, SkArenaAlloc& alloc) {
    uint8_t packed[8];
    if (skia_rs_json_pack_short_string(reinterpret_cast<const uint8_t*>(src), size, packed)) {
        memcpy(this, packed, sizeof(packed));
        return;
    }
    this->init_tagged_pointer(Tag::kString, MakeVector<char, 1>(size, src, size, alloc));
    const_cast<char*>(this->cast<VectorValue<char, Value::Type::kString>>()->begin())[size] = '\0';
}

ObjectValue::ObjectValue(const Member* src, size_t size, SkArenaAlloc& alloc) {
    this->init_tagged_pointer(Tag::kObject, MakeVector<Member>(size, src, size, alloc));
}

const Member* ObjectValue::find(const char* key) const {
    const auto* begin = this->begin();
    for (const auto* m = this->end(); m > begin; ) {
        --m;
        if (0 == std::strcmp(key, m->fKey.as<StringValue>().begin())) {
            return m;
        }
    }
    return nullptr;
}

Value& ObjectValue::writable(const char* key, SkArenaAlloc& alloc) const {
    Member* m = const_cast<Member*>(this->find(key));
    if (!m) {
        auto* obj = const_cast<ObjectValue*>(this);
        obj->init_tagged_pointer(
                Tag::kObject,
                MakeVector<Member>(this->size() + 1, this->begin(), this->size(), alloc));
        m = const_cast<Member*>(obj->end() - 1);
        m->fKey = StringValue(key, strlen(key), alloc);
        m->fValue = NullValue();
    }
    return m->fValue;
}

SkString Value::toString() const {
    SkiaRsXmlJsonBytes buf{};
    skia_rs_json_serialize_value(reinterpret_cast<const uint8_t*>(this), &buf);
    SkString result(reinterpret_cast<const char*>(buf.ptr), buf.len);
    skia_rs_xml_json_free_bytes(buf);
    return result;
}

DOM::DOM(const char* data, size_t size) : fAlloc(4096) {
    auto alloc_cb = [](void* ctx, size_t bytes) -> uint8_t* {
        return reinterpret_cast<uint8_t*>(
                static_cast<SkArenaAlloc*>(ctx)->makeBytesAlignedTo(bytes, kRecAlign));
    };
    skia_rs_json_parse_into_arena(
            reinterpret_cast<const uint8_t*>(data), size, alloc_cb, &fAlloc,
            reinterpret_cast<uint8_t*>(&fRoot));
}

void DOM::write(SkWStream* stream) const {
    SkiaRsXmlJsonBytes buf{};
    skia_rs_json_serialize_value(reinterpret_cast<const uint8_t*>(&fRoot), &buf);
    if (buf.len > 0) {
        stream->write(buf.ptr, buf.len);
    }
    skia_rs_xml_json_free_bytes(buf);
}

}  // namespace skjson
