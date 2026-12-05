/*
 * Safe Rust bridge for:
 *   modules/jsonreader/SkJSONReader.cpp
 * (Phase 5.3 skia-rs-xml-json, modules/jsonreader:jsonreader).
 *
 * All JSON lexing, parsing, string unescaping, number parsing, short-string
 * packing, and JSON serialization are executed in safe Rust (`skia-rs-xml-json`).
 * Parsed nodes (in strict post-order) are materialized linearly into Skia's
 * ABI-fixed 8-byte tagged `skjson::Value` records inside `SkArenaAlloc`.
 */

#include "modules/jsonreader/SkJSONReader.h"

#include "include/core/SkData.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <vector>

namespace {

struct SkiaRsJsonDom;
struct SkiaRsJsonWriter;

constexpr uint8_t kRsJsonNull = 0;
constexpr uint8_t kRsJsonBool = 1;
constexpr uint8_t kRsJsonInt = 2;
constexpr uint8_t kRsJsonFloat = 3;
constexpr uint8_t kRsJsonString = 4;
constexpr uint8_t kRsJsonArray = 5;
constexpr uint8_t kRsJsonObject = 6;

struct SkiaRsJsonNodeInfo {
    uint8_t kind;
    bool bool_val;
    int32_t int_val;
    float float_val;
    const uint8_t* ptr;
    uint32_t start;
    uint32_t len;
};

extern "C" {

SkiaRsJsonDom* skia_rs_json_parse(const uint8_t* data, size_t len);
void skia_rs_json_dom_destroy(SkiaRsJsonDom* dom);
size_t skia_rs_json_dom_node_count(const SkiaRsJsonDom* dom);
bool skia_rs_json_dom_get_node(const SkiaRsJsonDom* dom,
                               size_t idx,
                               SkiaRsJsonNodeInfo* out);
const uint32_t* skia_rs_json_dom_array_items(const SkiaRsJsonDom* dom,
                                             uint32_t start,
                                             uint32_t len);
bool skia_rs_json_dom_object_member(const SkiaRsJsonDom* dom,
                                    uint32_t start,
                                    uint32_t len,
                                    uint32_t offset_in_obj,
                                    const uint8_t** out_key_ptr,
                                    uint32_t* out_key_len,
                                    uint32_t* out_val_idx);

bool skia_rs_json_pack_short_string(const uint8_t* src, size_t len, uint8_t* out8);

SkiaRsJsonWriter* skia_rs_json_writer_new();
void skia_rs_json_writer_destroy(SkiaRsJsonWriter* w);
void skia_rs_json_writer_null(SkiaRsJsonWriter* w);
void skia_rs_json_writer_bool(SkiaRsJsonWriter* w, bool b);
void skia_rs_json_writer_number(SkiaRsJsonWriter* w, double v);
void skia_rs_json_writer_string(SkiaRsJsonWriter* w, const uint8_t* s, size_t len);
void skia_rs_json_writer_begin_array(SkiaRsJsonWriter* w);
void skia_rs_json_writer_end_array(SkiaRsJsonWriter* w);
void skia_rs_json_writer_begin_object(SkiaRsJsonWriter* w);
void skia_rs_json_writer_end_object(SkiaRsJsonWriter* w);
void skia_rs_json_writer_comma(SkiaRsJsonWriter* w);
void skia_rs_json_writer_colon(SkiaRsJsonWriter* w);
const uint8_t* skia_rs_json_writer_data(const SkiaRsJsonWriter* w, size_t* out_len);

}  // extern "C"

}  // anonymous namespace

namespace skjson {

static_assert(sizeof(Value) == 8, "");
static_assert(alignof(Value) == 8, "");

static constexpr size_t kRecAlign = alignof(Value);

void Value::init_tagged(Tag t) {
    memset(fData8, 0, sizeof(fData8));
    fData8[0] = SkTo<uint8_t>(t);
    SkASSERT(this->getTag() == t);
}

void Value::init_tagged_pointer(Tag t, void* p) {
    if (sizeof(Value) == sizeof(uintptr_t)) {
        *this->cast<uintptr_t>() = reinterpret_cast<uintptr_t>(p);
        SkASSERT(!(fData8[0] & kTagMask));
        fData8[0] |= SkTo<uint8_t>(t);
    } else {
        SkASSERT(sizeof(Value) == sizeof(uintptr_t) * 2);
        this->init_tagged(t);
        *this->cast<uintptr_t>() = reinterpret_cast<uintptr_t>(p);
    }

    SkASSERT(this->getTag() == t);
    SkASSERT(this->ptr<void>() == p);
}

NullValue::NullValue() {
    this->init_tagged(Tag::kNull);
    SkASSERT(this->getTag() == Tag::kNull);
}

BoolValue::BoolValue(bool b) {
    this->init_tagged(Tag::kBool);
    *this->cast<bool>() = b;
    SkASSERT(this->getTag() == Tag::kBool);
}

NumberValue::NumberValue(int32_t i) {
    this->init_tagged(Tag::kInt);
    *this->cast<int32_t>() = i;
    SkASSERT(this->getTag() == Tag::kInt);
}

NumberValue::NumberValue(float f) {
    this->init_tagged(Tag::kFloat);
    *this->cast<float>() = f;
    SkASSERT(this->getTag() == Tag::kFloat);
}

template <typename T, size_t extra_alloc_size = 0>
static void* MakeVector(size_t vec_size, const void* src, size_t src_size, SkArenaAlloc& alloc) {
    static constexpr size_t kHeaderSize = std::max(sizeof(size_t), alignof(T));
    const auto total_size = kHeaderSize + vec_size * sizeof(T) + extra_alloc_size;
    auto* size_ptr = reinterpret_cast<size_t*>(alloc.makeBytesAlignedTo(total_size, kRecAlign));

    *size_ptr = vec_size;
    sk_careful_memcpy(SkTAddOffset<void>(size_ptr, kHeaderSize), src, src_size * sizeof(T));

    return size_ptr;
}

template <typename T, size_t extra_alloc_size = 0>
static void* MakeVector(size_t vec_size, const void* src, SkArenaAlloc& alloc) {
    return MakeVector<T, extra_alloc_size>(vec_size, src, vec_size, alloc);
}

ArrayValue::ArrayValue(const Value* src, size_t size, SkArenaAlloc& alloc) {
    this->init_tagged_pointer(Tag::kArray, MakeVector<Value>(size, src, alloc));
    SkASSERT(this->getTag() == Tag::kArray);
}

StringValue::StringValue() {
    this->init_tagged(Tag::kShortString);
}

StringValue::StringValue(const char* src, SkArenaAlloc& alloc)
    : StringValue(src, strlen(src), alloc) {}

StringValue::StringValue(const char* src, size_t size, SkArenaAlloc& alloc) {
    uint8_t packed[8];
    if (skia_rs_json_pack_short_string(reinterpret_cast<const uint8_t*>(src), size, packed)) {
        memcpy(this, packed, sizeof(packed));
        SkASSERT(this->getTag() == Tag::kShortString);
        return;
    }

    this->init_tagged_pointer(Tag::kString, MakeVector<char, 1>(size, src, alloc));
    auto* data = this->cast<VectorValue<char, Value::Type::kString>>()->begin();
    const_cast<char*>(data)[size] = '\0';
    SkASSERT(this->getTag() == Tag::kString);
}

ObjectValue::ObjectValue(const Member* src, size_t size, SkArenaAlloc& alloc) {
    this->init_tagged_pointer(Tag::kObject, MakeVector<Member>(size, src, alloc));
    SkASSERT(this->getTag() == Tag::kObject);
}

static int inline_strcmp(const char a[], const char b[]) {
    for (;;) {
        char c = *a++;
        if (c == 0) {
            break;
        }
        if (c != *b++) {
            return 1;
        }
    }
    return *b != 0;
}

const Member* ObjectValue::find(const char* key) const {
    // Reverse search for duplicate key resolution (policy: return last).
    const auto* begin = this->begin();
    const auto* member = this->end();

    while (member > begin) {
        --member;
        if (0 == inline_strcmp(key, member->fKey.as<StringValue>().begin())) {
            return member;
        }
    }

    return nullptr;
}

Value& ObjectValue::writable(const char* key, SkArenaAlloc& alloc) const {
    Member* writable_member = const_cast<Member*>(this->find(key));

    if (!writable_member) {
        ObjectValue* writable_obj = const_cast<ObjectValue*>(this);
        writable_obj->init_tagged_pointer(
                Tag::kObject,
                MakeVector<Member>(this->size() + 1, this->begin(), this->size(), alloc));
        writable_member = const_cast<Member*>(writable_obj->end() - 1);
        writable_member->fKey = StringValue(key, strlen(key), alloc);
        writable_member->fValue = NullValue();
    }

    return writable_member->fValue;
}

namespace {

void SerializeToRustWriter(const Value& v, SkiaRsJsonWriter* writer) {
    static const NullValue kArrayCloseTag,
                           kObjectCloseTag,
                           kListSeparatorTag,
                           kKeySeparatorTag;

    std::vector<const Value*> pending{&v};

    do {
        const Value* val = pending.back();
        pending.pop_back();

        if (val == &kArrayCloseTag) {
            skia_rs_json_writer_end_array(writer);
            continue;
        }
        if (val == &kObjectCloseTag) {
            skia_rs_json_writer_end_object(writer);
            continue;
        }
        if (val == &kListSeparatorTag) {
            skia_rs_json_writer_comma(writer);
            continue;
        }
        if (val == &kKeySeparatorTag) {
            skia_rs_json_writer_colon(writer);
            continue;
        }

        switch (val->getType()) {
            case Value::Type::kNull:
                skia_rs_json_writer_null(writer);
                break;
            case Value::Type::kBool:
                skia_rs_json_writer_bool(writer, *val->as<BoolValue>());
                break;
            case Value::Type::kNumber:
                skia_rs_json_writer_number(writer, *val->as<NumberValue>());
                break;
            case Value::Type::kString: {
                const auto& str = val->as<StringValue>();
                skia_rs_json_writer_string(
                        writer,
                        reinterpret_cast<const uint8_t*>(str.begin()),
                        str.size());
                break;
            }
            case Value::Type::kArray: {
                const auto& array = val->as<ArrayValue>();
                skia_rs_json_writer_begin_array(writer);
                pending.push_back(&kArrayCloseTag);
                if (array.size() > 0) {
                    bool last_value = true;
                    for (const Value* it = array.end() - 1; it >= array.begin(); --it) {
                        if (!last_value) {
                            pending.push_back(&kListSeparatorTag);
                        }
                        pending.push_back(it);
                        last_value = false;
                    }
                }
                break;
            }
            case Value::Type::kObject: {
                const auto& object = val->as<ObjectValue>();
                skia_rs_json_writer_begin_object(writer);
                pending.push_back(&kObjectCloseTag);
                if (object.size() > 0) {
                    bool last_member = true;
                    for (const Member* it = object.end() - 1; it >= object.begin(); --it) {
                        if (!last_member) {
                            pending.push_back(&kListSeparatorTag);
                        }
                        pending.push_back(&it->fValue);
                        pending.push_back(&kKeySeparatorTag);
                        pending.push_back(&it->fKey);
                        last_member = false;
                    }
                }
                break;
            }
        }
    } while (!pending.empty());
}

void Write(const Value& v, SkWStream* stream) {
    SkiaRsJsonWriter* writer = skia_rs_json_writer_new();
    SerializeToRustWriter(v, writer);
    size_t len = 0;
    const uint8_t* data = skia_rs_json_writer_data(writer, &len);
    if (len > 0) {
        stream->write(data, len);
    }
    skia_rs_json_writer_destroy(writer);
}

}  // anonymous namespace

SkString Value::toString() const {
    SkiaRsJsonWriter* writer = skia_rs_json_writer_new();
    SerializeToRustWriter(*this, writer);
    size_t len = 0;
    const uint8_t* data = skia_rs_json_writer_data(writer, &len);
    SkString result(reinterpret_cast<const char*>(data), len);
    skia_rs_json_writer_destroy(writer);
    return result;
}

static constexpr size_t kMinChunkSize = 4096;

DOM::DOM(const char* data, size_t size) : fAlloc(kMinChunkSize) {
    SkiaRsJsonDom* rustDom = skia_rs_json_parse(reinterpret_cast<const uint8_t*>(data), size);
    if (!rustDom) {
        fRoot = NullValue();
        return;
    }

    const size_t nodeCount = skia_rs_json_dom_node_count(rustDom);
    if (nodeCount == 0) {
        skia_rs_json_dom_destroy(rustDom);
        fRoot = NullValue();
        return;
    }

    // Nodes are stored in strict post-order in Rust, so every child index is
    // strictly less than its parent's index — materialize in a single linear pass.
    std::vector<Value> values(nodeCount);
    std::vector<Value> arrScratch;
    std::vector<Member> objScratch;

    for (size_t i = 0; i < nodeCount; ++i) {
        SkiaRsJsonNodeInfo info{};
        skia_rs_json_dom_get_node(rustDom, i, &info);
        switch (info.kind) {
            case kRsJsonNull:
                values[i] = NullValue();
                break;
            case kRsJsonBool:
                values[i] = BoolValue(info.bool_val);
                break;
            case kRsJsonInt:
                values[i] = NumberValue(info.int_val);
                break;
            case kRsJsonFloat:
                values[i] = NumberValue(info.float_val);
                break;
            case kRsJsonString:
                values[i] = StringValue(
                        reinterpret_cast<const char*>(info.ptr), info.len, fAlloc);
                break;
            case kRsJsonArray: {
                arrScratch.clear();
                if (info.len > 0) {
                    arrScratch.reserve(info.len);
                    const uint32_t* items =
                            skia_rs_json_dom_array_items(rustDom, info.start, info.len);
                    for (uint32_t k = 0; k < info.len; ++k) {
                        arrScratch.push_back(values[items[k]]);
                    }
                }
                values[i] = ArrayValue(arrScratch.data(), info.len, fAlloc);
                break;
            }
            case kRsJsonObject: {
                objScratch.clear();
                if (info.len > 0) {
                    objScratch.reserve(info.len);
                    for (uint32_t k = 0; k < info.len; ++k) {
                        const uint8_t* keyPtr = nullptr;
                        uint32_t keyLen = 0;
                        uint32_t valIdx = 0;
                        skia_rs_json_dom_object_member(
                                rustDom, info.start, info.len, k, &keyPtr, &keyLen, &valIdx);
                        objScratch.push_back({
                            StringValue(reinterpret_cast<const char*>(keyPtr), keyLen, fAlloc),
                            values[valIdx]
                        });
                    }
                }
                values[i] = ObjectValue(objScratch.data(), info.len, fAlloc);
                break;
            }
            default:
                values[i] = NullValue();
                break;
        }
    }

    fRoot = values[nodeCount - 1];
    skia_rs_json_dom_destroy(rustDom);
}

void DOM::write(SkWStream* stream) const {
    Write(fRoot, stream);
}

}  // namespace skjson
