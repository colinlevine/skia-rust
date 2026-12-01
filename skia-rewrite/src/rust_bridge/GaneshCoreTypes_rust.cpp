/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.5 C++/Rust FFI bridge (Part 1 of 3):
// Replaces 12 C++ files under `src/gpu/ganesh/`:
//   GrAuditTrail.cpp, GrBackendSemaphore.cpp, GrBackendSurface.cpp,
//   GrBackendUtils.cpp, GrColorInfo.cpp, GrColorSpaceXform.cpp,
//   GrImageInfo.cpp, GrMemoryPool.cpp, GrPersistentCacheUtils.cpp,
//   GrSurfaceCharacterization.cpp, GrUtil.cpp, GrYUVABackendTextures.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkFourByteTag.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/GrYUVABackendTextures.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/GrSurfaceCharacterization.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "modules/skcms/skcms.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkYUVAInfoLocation.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBackendSemaphorePriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrMemoryPool.h"
#include "src/gpu/ganesh/GrPersistentCacheUtils.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/glsl/GrGLSLColorSpaceXformHelper.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <new>
#include <string>
#include <utility>
#include <vector>

#ifdef SK_DEBUG
#include <atomic>
#endif

using namespace skia_private;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);
using EvalTfCb = float (*)(const skcms_TransferFunction*, float);
using UnpackShaderCb = void (*)(size_t, bool, const uint8_t*, size_t, void*);
using UnpackAttrCb = void (*)(const uint8_t*, size_t, void*);

struct FfiSurfaceCharMeta {
    bool is_valid;
    size_t cache_max_resource_bytes;
    int32_t origin;
    int32_t sample_cnt;
    bool is_textureable;
    bool is_mipmapped;
    bool uses_gl_fbo0;
    bool vk_rt_supports_input_attachment;
    bool vulkan_secondary_cb_compatible;
    bool is_protected;
    uint32_t backend;
};

struct FfiCachedShaderInput {
    bool is_binary;
    const uint8_t* ptr;
    size_t byte_len;
};

struct FfiCachedSettings {
    bool force_no_rt_flip;
    bool frag_color_is_in_out;
    bool force_high_precision;
    bool use_vulkan_push_constants_for_ganesh_rt_adjust;
};

struct FfiByteSlice {
    const uint8_t* ptr;
    size_t len;
};

struct FfiProgramInterface {
    uint8_t rt_flip_uniform;
    bool use_last_frag_color;
    bool output_secondary_color;
    bool use_subgroups;
};

extern "C" {

void skia_rs_ganesh_core_audit_trail_compute_combined_ids(
        int32_t consumer_ops_task_id,
        size_t consumer_existing_count,
        size_t consumed_child_count,
        int32_t* out_task_ids,
        int32_t* out_child_ids);
size_t skia_rs_ganesh_core_audit_trail_select_client_task_ids(
        const int32_t* in_ids, size_t count, int32_t* out_ids);

uint32_t skia_rs_ganesh_core_semaphore_copy_action(uint32_t src_backend);
bool skia_rs_ganesh_core_semaphore_backends_compat(uint32_t dst_backend, uint32_t src_backend);

bool skia_rs_ganesh_core_backend_format_eq_precheck(
        bool a_valid, uint32_t a_backend, bool b_valid, uint32_t b_backend);
void skia_rs_ganesh_core_backend_format_to_str(
        bool valid, uint32_t backend, const uint8_t* data_ptr, size_t data_len,
        BytesOutCb out_cb, void* ctx);
bool skia_rs_ganesh_core_backend_tex_same_precheck(
        bool a_valid, uint32_t a_backend, bool b_valid, uint32_t b_backend);
bool skia_rs_ganesh_core_backend_tex_testing_eq_precheck(
        bool a_valid, int32_t a_w, int32_t a_h, bool a_mipped, uint32_t a_backend,
        bool b_valid, int32_t b_w, int32_t b_h, bool b_mipped, uint32_t b_backend);
bool skia_rs_ganesh_core_backend_rt_testing_eq_precheck(
        bool a_valid, int32_t a_w, int32_t a_h, int32_t a_samples, int32_t a_stencil, uint32_t a_b,
        bool b_valid, int32_t b_w, int32_t b_h, int32_t b_samples, int32_t b_stencil, uint32_t b_b);

size_t skia_rs_ganesh_core_backend_format_bpp(uint32_t compression, size_t bytes_per_block);

bool skia_rs_ganesh_core_color_info_eq(
        uint32_t a_ct, int32_t a_at, uint32_t b_ct, int32_t b_at, bool cs_equal);
bool skia_rs_ganesh_core_color_info_is_linearly_blended(bool has_cs, bool gamma_is_linear);

bool skia_rs_ganesh_core_xform_is_noop(const SkColorSpaceXformSteps* steps);
uint32_t skia_rs_ganesh_core_xform_key(
        uint32_t flags_mask, bool linearize, int32_t src_tf_type,
        bool encode, int32_t dst_tf_inv_type);
bool skia_rs_ganesh_core_xform_equals(
        const SkColorSpaceXformSteps* a, const SkColorSpaceXformSteps* b);
void skia_rs_ganesh_core_xform_apply(
        const SkColorSpaceXformSteps* steps, float* rgba, EvalTfCb eval_tf);
uint32_t skia_rs_ganesh_core_xform_effect_opt_flags(uint32_t child_flags);
void skia_rs_ganesh_core_xform_constant_pm_color(
        const SkColorSpaceXformSteps* steps, const float* c0_premul,
        EvalTfCb eval_tf, float* out_pm);

void skia_rs_ganesh_core_memory_pool_pin_sizes(
        size_t prealloc, size_t min_alloc, size_t min_sz, size_t max_sz,
        size_t* out_prealloc, size_t* out_min_alloc);
size_t skia_rs_ganesh_core_memory_pool_head_inline_bytes(
        size_t prealloc, size_t alloc_offset, size_t alloc_size);
uint32_t skia_rs_ganesh_core_memory_pool_plan_release(int32_t alive, int32_t* out_new_alive);
bool skia_rs_ganesh_core_memory_pool_format_leaks(
        const int32_t* ids, size_t count, BytesOutCb out_cb, void* ctx);

int32_t skia_rs_ganesh_core_persistent_cache_version();
void skia_rs_ganesh_core_persistent_cache_pack(
        uint32_t shader_type,
        const FfiCachedShaderInput* shaders,
        const FfiProgramInterface* interfaces,
        size_t num_interfaces,
        bool has_meta,
        bool has_settings,
        const FfiCachedSettings* settings,
        const FfiByteSlice* attrs,
        size_t num_attrs,
        bool has_secondary_color_output,
        const uint8_t* platform_ptr,
        size_t platform_len,
        bool has_platform_data,
        BytesOutCb out_cb,
        void* ctx);
uint32_t skia_rs_ganesh_core_persistent_cache_get_type(
        const uint8_t* data, size_t len, size_t offset,
        size_t* out_new_offset, bool* out_valid);
bool skia_rs_ganesh_core_persistent_cache_unpack(
        const uint8_t* data, size_t len, size_t offset,
        bool are_shaders_binary,
        FfiProgramInterface* out_interfaces, size_t num_interfaces,
        bool want_meta,
        bool* out_has_meta, bool* out_has_settings,
        FfiCachedSettings* out_settings,
        bool* out_has_secondary_color,
        size_t* out_bytes_consumed,
        UnpackShaderCb shader_cb, UnpackAttrCb attr_cb, void* ctx);

bool skia_rs_ganesh_core_surface_char_validate_flags(const FfiSurfaceCharMeta* meta);
bool skia_rs_ganesh_core_surface_char_eq_scalars(
        const FfiSurfaceCharMeta* a, const FfiSurfaceCharMeta* b);
bool skia_rs_ganesh_core_surface_char_can_resize(int32_t w, int32_t h, int32_t max_rt_size);
bool skia_rs_ganesh_core_surface_char_can_create_fbo0(const FfiSurfaceCharMeta* meta);

int32_t skia_rs_ganesh_core_intel_gpu_family(uint32_t device_id);
bool skia_rs_ganesh_core_is_stroke_hairline_or_equiv(
        bool has_path_effect, int32_t stroke_style, float stroke_width,
        const float* matrix9, float* out_coverage);

bool skia_rs_ganesh_core_yuva_validate_info(
        bool yuva_valid, size_t num_planes,
        const bool* plane_valid, const uint32_t* plane_backends,
        const uint32_t* plane_channel_masks, const int32_t* required_channels);
bool skia_rs_ganesh_core_yuva_validate_textures(
        bool yuva_valid, size_t num_planes,
        const bool* tex_valid, const int32_t* tex_w, const int32_t* tex_h,
        const int32_t* exp_w, const int32_t* exp_h,
        const uint32_t* tex_backends, const uint32_t* tex_channel_masks,
        const int32_t* required_channels);

}  // extern "C"

static float eval_skcms_tf(const skcms_TransferFunction* tf, float x) {
    return skcms_TransferFunction_eval(tf, x);
}

static void copy_to_skstring(const uint8_t* ptr, size_t len, void* ctx) {
    auto* out = static_cast<SkString*>(ctx);
    out->set(reinterpret_cast<const char*>(ptr), len);
}

}  // namespace

// ============================================================================
// 1. GrAuditTrail.cpp
// ============================================================================

const int GrAuditTrail::kGrAuditTrailInvalidID = -1;

void GrAuditTrail::addOp(const GrOp* op, GrRenderTargetProxy::UniqueID proxyID) {
    SkASSERT(fEnabled);
    Op* auditOp = new Op;
    fOpPool.emplace_back(auditOp);
    auditOp->fName = op->name();
    auditOp->fBounds = op->bounds();
    auditOp->fClientID = kGrAuditTrailInvalidID;
    auditOp->fOpsTaskID = kGrAuditTrailInvalidID;
    auditOp->fChildID = kGrAuditTrailInvalidID;

    auditOp->fStackTrace = fCurrentStackTrace;
    fCurrentStackTrace.clear();

    if (fClientID != kGrAuditTrailInvalidID) {
        auditOp->fClientID = fClientID;
        Ops** opsLookup = fClientIDLookup.find(fClientID);
        Ops* ops = nullptr;
        if (!opsLookup) {
            ops = new Ops;
            fClientIDLookup.set(fClientID, ops);
        } else {
            ops = *opsLookup;
        }
        ops->push_back(auditOp);
    }

    auditOp->fOpsTaskID = fOpsTask.size();
    auditOp->fChildID = 0;

    fIDLookup.set(op->uniqueID(), auditOp->fOpsTaskID);
    OpNode* opNode = new OpNode(proxyID);
    opNode->fBounds = op->bounds();
    opNode->fChildren.push_back(auditOp);
    fOpsTask.emplace_back(opNode);
}

void GrAuditTrail::opsCombined(const GrOp* consumer, const GrOp* consumed) {
    int* indexPtr = fIDLookup.find(consumer->uniqueID());
    SkASSERT(indexPtr);
    int index = *indexPtr;
    SkASSERT(index < fOpsTask.size() && fOpsTask[index]);
    OpNode& consumerOp = *fOpsTask[index];

    int* consumedPtr = fIDLookup.find(consumed->uniqueID());
    SkASSERT(consumedPtr);
    int consumedIndex = *consumedPtr;
    SkASSERT(consumedIndex < fOpsTask.size() && fOpsTask[consumedIndex]);
    OpNode& consumedOp = *fOpsTask[consumedIndex];

    const size_t n = static_cast<size_t>(consumedOp.fChildren.size());
    std::vector<int32_t> taskIds(n);
    std::vector<int32_t> childIds(n);
    skia_rs_ganesh_core_audit_trail_compute_combined_ids(
            index, static_cast<size_t>(consumerOp.fChildren.size()), n,
            taskIds.data(), childIds.data());

    for (size_t i = 0; i < n; ++i) {
        Op* childOp = consumedOp.fChildren[static_cast<int>(i)];
        childOp->fOpsTaskID = taskIds[i];
        childOp->fChildID = childIds[i];
        consumerOp.fChildren.push_back(childOp);
    }

    consumerOp.fBounds = consumer->bounds();
    fOpsTask[consumedIndex].reset(nullptr);
    fIDLookup.remove(consumed->uniqueID());
}

void GrAuditTrail::copyOutFromOpsTask(OpInfo* outOpInfo, int opsTaskID) {
    SkASSERT(opsTaskID < fOpsTask.size());
    const OpNode* bn = fOpsTask[opsTaskID].get();
    SkASSERT(bn);
    outOpInfo->fBounds = bn->fBounds;
    outOpInfo->fProxyUniqueID = bn->fProxyUniqueID;
    for (int j = 0; j < bn->fChildren.size(); j++) {
        OpInfo::Op& outOp = outOpInfo->fOps.push_back();
        const Op* currentOp = bn->fChildren[j];
        outOp.fBounds = currentOp->fBounds;
        outOp.fClientID = currentOp->fClientID;
    }
}

void GrAuditTrail::getBoundsByClientID(TArray<OpInfo>* outInfo, int clientID) {
    Ops** opsLookup = fClientIDLookup.find(clientID);
    if (opsLookup) {
        const size_t n = static_cast<size_t>((*opsLookup)->size());
        std::vector<int32_t> inIds(n);
        for (size_t i = 0; i < n; ++i) {
            inIds[i] = (**opsLookup)[static_cast<int>(i)]->fOpsTaskID;
        }
        std::vector<int32_t> selected(n);
        size_t count = skia_rs_ganesh_core_audit_trail_select_client_task_ids(
                inIds.data(), n, selected.data());
        for (size_t i = 0; i < count; ++i) {
            OpInfo& outOpInfo = outInfo->push_back();
            this->copyOutFromOpsTask(&outOpInfo, selected[i]);
        }
    }
}

void GrAuditTrail::getBoundsByOpsTaskID(OpInfo* outInfo, int opsTaskID) {
    this->copyOutFromOpsTask(outInfo, opsTaskID);
}

void GrAuditTrail::fullReset() {
    SkASSERT(fEnabled);
    fOpsTask.clear();
    fIDLookup.reset();
    fClientIDLookup.foreach([](const int&, Ops** ops) { delete *ops; });
    fClientIDLookup.reset();
    fOpPool.clear();
}

#ifdef SK_ENABLE_DUMP_GPU
template <typename T>
void GrAuditTrail::JsonifyTArray(SkJSONWriter& writer, const char* name, const T& array) {
    if (array.size()) {
        writer.beginArray(name);
        for (int i = 0; i < array.size(); i++) {
            if (array[i]) {
                array[i]->toJson(writer);
            }
        }
        writer.endArray();
    }
}

void GrAuditTrail::toJson(SkJSONWriter& writer) const {
    writer.beginObject();
    JsonifyTArray(writer, "Ops", fOpsTask);
    writer.endObject();
}

void GrAuditTrail::toJson(SkJSONWriter& writer, int clientID) const {
    writer.beginObject();
    Ops** ops = fClientIDLookup.find(clientID);
    if (ops) {
        JsonifyTArray(writer, "Ops", **ops);
    }
    writer.endObject();
}

static void skrect_to_json(SkJSONWriter& writer, const char* name, const SkRect& rect) {
    writer.beginObject(name);
    writer.appendFloat("Left", rect.fLeft);
    writer.appendFloat("Right", rect.fRight);
    writer.appendFloat("Top", rect.fTop);
    writer.appendFloat("Bottom", rect.fBottom);
    writer.endObject();
}

void GrAuditTrail::Op::toJson(SkJSONWriter& writer) const {
    writer.beginObject();
    writer.appendString("Name", fName);
    writer.appendS32("ClientID", fClientID);
    writer.appendS32("OpsTaskID", fOpsTaskID);
    writer.appendS32("ChildID", fChildID);
    skrect_to_json(writer, "Bounds", fBounds);
    if (fStackTrace.size()) {
        writer.beginArray("Stack");
        for (int i = 0; i < fStackTrace.size(); i++) {
            writer.appendString(fStackTrace[i]);
        }
        writer.endArray();
    }
    writer.endObject();
}

void GrAuditTrail::OpNode::toJson(SkJSONWriter& writer) const {
    writer.beginObject();
    writer.appendU32("ProxyID", fProxyUniqueID.asUInt());
    skrect_to_json(writer, "Bounds", fBounds);
    JsonifyTArray(writer, "Ops", fChildren);
    writer.endObject();
}
#else
template <typename T>
void GrAuditTrail::JsonifyTArray(SkJSONWriter& writer, const char* name, const T& array) {}
void GrAuditTrail::toJson(SkJSONWriter& writer) const {}
void GrAuditTrail::toJson(SkJSONWriter& writer, int clientID) const {}
void GrAuditTrail::Op::toJson(SkJSONWriter& writer) const {}
void GrAuditTrail::OpNode::toJson(SkJSONWriter& writer) const {}
#endif

// ============================================================================
// 2. GrBackendSemaphore.cpp
// ============================================================================

GrBackendSemaphore::GrBackendSemaphore() = default;
GrBackendSemaphoreData::~GrBackendSemaphoreData() = default;
GrBackendSemaphore::~GrBackendSemaphore() = default;
GrBackendSemaphore::GrBackendSemaphore(const GrBackendSemaphore& that) { *this = that; }

GrBackendSemaphore& GrBackendSemaphore::operator=(const GrBackendSemaphore& that) {
    SkASSERT(skia_rs_ganesh_core_semaphore_backends_compat(
            static_cast<uint32_t>(fBackend), static_cast<uint32_t>(that.fBackend)));
    fBackend = that.fBackend;
    fSemaphoreData.reset();
    switch (skia_rs_ganesh_core_semaphore_copy_action(static_cast<uint32_t>(that.fBackend))) {
        case 0:
            that.fSemaphoreData->copyTo(fSemaphoreData);
            break;
        case 1:
            SK_ABORT("Unsupported");
            break;
        default:
            SK_ABORT("Unknown GrBackend");
            break;
    }
    return *this;
}

// ============================================================================
// 3. GrBackendSurface.cpp
// ============================================================================

GrBackendFormat::GrBackendFormat() : fValid(false) {}
GrBackendFormat::~GrBackendFormat() = default;

GrBackendFormat::GrBackendFormat(const GrBackendFormat& that)
        : fBackend(that.fBackend), fTextureType(that.fTextureType), fValid(that.fValid) {
    if (!fValid) {
        return;
    }
    fFormatData.reset();
    that.fFormatData->copyTo(fFormatData);
}

GrBackendFormat& GrBackendFormat::operator=(const GrBackendFormat& that) {
    if (this != &that) {
        this->~GrBackendFormat();
        new (this) GrBackendFormat(that);
    }
    return *this;
}

uint32_t GrBackendFormat::channelMask() const {
    if (!this->isValid()) {
        return 0;
    }
    return fFormatData->channelMask();
}

GrColorFormatDesc GrBackendFormat::desc() const {
    if (!this->isValid()) {
        return GrColorFormatDesc::MakeInvalid();
    }
    return fFormatData->desc();
}

GrBackendFormat GrBackendFormat::makeTexture2D() const {
    GrBackendFormat copy = *this;
    copy.fFormatData->makeTexture2D();
    copy.fTextureType = GrTextureType::k2D;
    return copy;
}

bool GrBackendFormat::operator==(const GrBackendFormat& that) const {
    if (!skia_rs_ganesh_core_backend_format_eq_precheck(
                fValid, static_cast<uint32_t>(fBackend),
                that.fValid, static_cast<uint32_t>(that.fBackend))) {
        return false;
    }
    return fFormatData->equal(that.fFormatData.get());
}

#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
SkString GrBackendFormat::toStr() const {
    SkString out;
    std::string dataStr = this->isValid() ? fFormatData->toString() : std::string();
    skia_rs_ganesh_core_backend_format_to_str(
            this->isValid(), static_cast<uint32_t>(fBackend),
            reinterpret_cast<const uint8_t*>(dataStr.data()), dataStr.size(),
            copy_to_skstring, &out);
    return out;
}
#endif

GrBackendTexture::GrBackendTexture() : fIsValid(false) {}
GrBackendTexture::~GrBackendTexture() = default;
GrBackendTexture::GrBackendTexture(const GrBackendTexture& that) : fIsValid(false) {
    *this = that;
}

GrBackendTexture& GrBackendTexture::operator=(const GrBackendTexture& that) {
    if (this == &that) {
        return *this;
    }
    fTextureData.reset();
    if (!that.isValid()) {
        fIsValid = false;
        return *this;
    }
    fWidth = that.fWidth;
    fHeight = that.fHeight;
    fMipmapped = that.fMipmapped;
    fBackend = that.fBackend;
    fTextureType = that.fTextureType;
    that.fTextureData->copyTo(fTextureData);
    fIsValid = true;
    return *this;
}

sk_sp<skgpu::MutableTextureState> GrBackendTexture::getMutableState() const {
    return fTextureData->getMutableState();
}

void GrBackendTexture::setMutableState(const skgpu::MutableTextureState& state) {
    fTextureData->setMutableState(state);
}

bool GrBackendTexture::isProtected() const {
    if (!this->isValid()) {
        return false;
    }
    return fTextureData->isProtected();
}

bool GrBackendTexture::isSameTexture(const GrBackendTexture& that) {
    if (!skia_rs_ganesh_core_backend_tex_same_precheck(
                this->isValid(), static_cast<uint32_t>(fBackend),
                that.isValid(), static_cast<uint32_t>(that.fBackend))) {
        return false;
    }
    return fTextureData->isSameTexture(that.fTextureData.get());
}

GrBackendFormat GrBackendTexture::getBackendFormat() const {
    if (!this->isValid()) {
        return GrBackendFormat();
    }
    return fTextureData->getBackendFormat();
}

#if defined(GPU_TEST_UTILS)
bool GrBackendTexture::TestingOnly_Equals(const GrBackendTexture& t0, const GrBackendTexture& t1) {
    if (!skia_rs_ganesh_core_backend_tex_testing_eq_precheck(
                t0.isValid(), t0.fWidth, t0.fHeight,
                t0.fMipmapped == skgpu::Mipmapped::kYes, static_cast<uint32_t>(t0.fBackend),
                t1.isValid(), t1.fWidth, t1.fHeight,
                t1.fMipmapped == skgpu::Mipmapped::kYes, static_cast<uint32_t>(t1.fBackend))) {
        return false;
    }
    return t0.fTextureData->equal(t1.fTextureData.get());
}
#endif

GrBackendRenderTarget::GrBackendRenderTarget() : fIsValid(false) {}
GrBackendRenderTarget::~GrBackendRenderTarget() = default;
GrBackendRenderTarget::GrBackendRenderTarget(const GrBackendRenderTarget& that) : fIsValid(false) {
    *this = that;
}

GrBackendRenderTarget& GrBackendRenderTarget::operator=(const GrBackendRenderTarget& that) {
    if (this == &that) {
        return *this;
    }
    fRTData.reset();
    if (!that.isValid()) {
        fIsValid = false;
        return *this;
    }
    fWidth = that.fWidth;
    fHeight = that.fHeight;
    fSampleCnt = that.fSampleCnt;
    fStencilBits = that.fStencilBits;
    fBackend = that.fBackend;
    that.fRTData->copyTo(fRTData);
    fIsValid = true;
    return *this;
}

sk_sp<skgpu::MutableTextureState> GrBackendRenderTarget::getMutableState() const {
    return fRTData->getMutableState();
}

GrBackendFormat GrBackendRenderTarget::getBackendFormat() const {
    if (!this->isValid()) {
        return GrBackendFormat();
    }
    return fRTData->getBackendFormat();
}

void GrBackendRenderTarget::setMutableState(const skgpu::MutableTextureState& state) {
    fRTData->setMutableState(state);
}

bool GrBackendRenderTarget::isProtected() const {
    if (!this->isValid()) {
        return false;
    }
    return fRTData->isProtected();
}

#if defined(GPU_TEST_UTILS)
bool GrBackendRenderTarget::TestingOnly_Equals(const GrBackendRenderTarget& r0,
                                               const GrBackendRenderTarget& r1) {
    if (!skia_rs_ganesh_core_backend_rt_testing_eq_precheck(
                r0.isValid(), r0.fWidth, r0.fHeight, r0.fSampleCnt, r0.fStencilBits,
                static_cast<uint32_t>(r0.fBackend),
                r1.isValid(), r1.fWidth, r1.fHeight, r1.fSampleCnt, r1.fStencilBits,
                static_cast<uint32_t>(r1.fBackend))) {
        return false;
    }
    return r0.fRTData->equal(r1.fRTData.get());
}
#endif

GrBackendFormatData::~GrBackendFormatData() {}
GrBackendTextureData::~GrBackendTextureData() {}
GrBackendRenderTargetData::~GrBackendRenderTargetData() {}

// ============================================================================
// 4. GrBackendUtils.cpp
// ============================================================================

SkTextureCompressionType GrBackendFormatToCompressionType(const GrBackendFormat& format) {
    if (!format.isValid()) {
        return SkTextureCompressionType::kNone;
    }
    SkASSERT(format.backend() != GrBackendApi::kUnsupported);
    return GrBackendSurfacePriv::GetBackendData(format)->compressionType();
}

size_t GrBackendFormatBytesPerBlock(const GrBackendFormat& format) {
    if (!format.isValid()) {
        return 0;
    }
    SkASSERT(format.backend() != GrBackendApi::kUnsupported);
    return GrBackendSurfacePriv::GetBackendData(format)->bytesPerBlock();
}

size_t GrBackendFormatBytesPerPixel(const GrBackendFormat& format) {
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);
    size_t bpb = (compression == SkTextureCompressionType::kNone)
                         ? GrBackendFormatBytesPerBlock(format)
                         : 0;
    return skia_rs_ganesh_core_backend_format_bpp(static_cast<uint32_t>(compression), bpb);
}

int GrBackendFormatStencilBits(const GrBackendFormat& format) {
    if (!format.isValid()) {
        return 0;
    }
    SkASSERT(format.backend() != GrBackendApi::kUnsupported);
    return GrBackendSurfacePriv::GetBackendData(format)->stencilBits();
}

// ============================================================================
// 5. GrColorInfo.cpp & 6. GrImageInfo.cpp
// ============================================================================

GrColorInfo::GrColorInfo(
        GrColorType colorType, SkAlphaType alphaType, sk_sp<SkColorSpace> colorSpace)
        : fColorSpace(std::move(colorSpace)), fColorType(colorType), fAlphaType(alphaType) {
    fColorXformFromSRGB = GrColorSpaceXform::Make(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                                                  fColorSpace.get(), kUnpremul_SkAlphaType);
}

GrColorInfo::GrColorInfo(const SkColorInfo& ci)
        : GrColorInfo(SkColorTypeToGrColorType(ci.colorType()),
                      ci.alphaType(),
                      ci.refColorSpace()) {}

GrColorInfo::GrColorInfo() = default;
GrColorInfo::GrColorInfo(const GrColorInfo&) = default;
GrColorInfo& GrColorInfo::operator=(const GrColorInfo&) = default;
GrColorInfo::~GrColorInfo() = default;

bool GrColorInfo::operator==(const GrColorInfo& that) const {
    return skia_rs_ganesh_core_color_info_eq(
            static_cast<uint32_t>(fColorType), static_cast<int32_t>(fAlphaType),
            static_cast<uint32_t>(that.fColorType), static_cast<int32_t>(that.fAlphaType),
            SkColorSpace::Equals(fColorSpace.get(), that.fColorSpace.get()));
}

GrColorInfo GrColorInfo::makeColorType(GrColorType ct) const {
    return GrColorInfo(ct, fAlphaType, this->refColorSpace());
}

bool GrColorInfo::isLinearlyBlended() const {
    return skia_rs_ganesh_core_color_info_is_linearly_blended(
            fColorSpace != nullptr, fColorSpace ? fColorSpace->gammaIsLinear() : false);
}

SkColorSpace* GrColorInfo::colorSpace() const { return fColorSpace.get(); }
sk_sp<SkColorSpace> GrColorInfo::refColorSpace() const { return fColorSpace; }

GrImageInfo::GrImageInfo() = default;

GrImageInfo::GrImageInfo(const SkImageInfo& info)
        : fColorInfo(info.colorInfo()), fDimensions(info.dimensions()) {}

GrImageInfo::GrImageInfo(GrColorType ct, SkAlphaType at, sk_sp<SkColorSpace> cs, int w, int h)
        : fColorInfo(ct, at, std::move(cs)), fDimensions{w, h} {}

GrImageInfo::GrImageInfo(GrColorType ct, SkAlphaType at, sk_sp<SkColorSpace> cs,
                         const SkISize& dimensions)
        : fColorInfo(ct, at, std::move(cs)), fDimensions(dimensions) {}

GrImageInfo::GrImageInfo(const GrColorInfo& info, const SkISize& dimensions)
        : fColorInfo(info), fDimensions(dimensions) {}

GrImageInfo::GrImageInfo(GrColorInfo&& info, const SkISize& dimensions)
        : fColorInfo(std::move(info)), fDimensions(dimensions) {}

GrImageInfo::GrImageInfo(const GrImageInfo&) = default;
GrImageInfo::GrImageInfo(GrImageInfo&&) = default;
GrImageInfo& GrImageInfo::operator=(const GrImageInfo&) = default;
GrImageInfo& GrImageInfo::operator=(GrImageInfo&&) = default;

GrImageInfo GrImageInfo::makeColorType(GrColorType ct) const {
    return {this->colorInfo().makeColorType(ct), this->dimensions()};
}

GrImageInfo GrImageInfo::makeAlphaType(SkAlphaType at) const {
    return {this->colorType(), at, this->refColorSpace(), this->width(), this->height()};
}

GrImageInfo GrImageInfo::makeColorSpace(sk_sp<SkColorSpace> cs) const {
    return {this->colorType(), this->alphaType(), std::move(cs), this->width(), this->height()};
}

GrImageInfo GrImageInfo::makeDimensions(SkISize dimensions) const {
    return {this->colorType(), this->alphaType(), this->refColorSpace(), dimensions};
}

GrImageInfo GrImageInfo::makeWH(int width, int height) const {
    return {this->colorType(), this->alphaType(), this->refColorSpace(), width, height};
}

sk_sp<SkColorSpace> GrImageInfo::refColorSpace() const { return fColorInfo.refColorSpace(); }

// ============================================================================
// 7. GrColorSpaceXform.cpp
// ============================================================================

sk_sp<GrColorSpaceXform> GrColorSpaceXform::Make(SkColorSpace* src, SkAlphaType srcAT,
                                                 SkColorSpace* dst, SkAlphaType dstAT) {
    SkColorSpaceXformSteps steps(src, srcAT, dst, dstAT);
    return skia_rs_ganesh_core_xform_is_noop(&steps) ? nullptr
                                                     : sk_make_sp<GrColorSpaceXform>(steps);
}

sk_sp<GrColorSpaceXform> GrColorSpaceXform::Make(const GrColorInfo& srcInfo,
                                                 const GrColorInfo& dstInfo) {
    return Make(srcInfo.colorSpace(), srcInfo.alphaType(),
                dstInfo.colorSpace(), dstInfo.alphaType());
}

uint32_t GrColorSpaceXform::XformKey(const GrColorSpaceXform* xform) {
    if (!xform) {
        return 0;
    }
    const SkColorSpaceXformSteps& steps(xform->fSteps);
    int32_t srcType = steps.fFlags.linearize
                              ? static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fSrcTF))
                              : 0;
    int32_t dstType = steps.fFlags.encode
                              ? static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fDstTFInv))
                              : 0;
    return skia_rs_ganesh_core_xform_key(
            steps.fFlags.mask(), steps.fFlags.linearize, srcType, steps.fFlags.encode, dstType);
}

bool GrColorSpaceXform::Equals(const GrColorSpaceXform* a, const GrColorSpaceXform* b) {
    if (a == b) {
        return true;
    }
    return skia_rs_ganesh_core_xform_equals(
            a ? &a->fSteps : nullptr, b ? &b->fSteps : nullptr);
}

SkColor4f GrColorSpaceXform::apply(const SkColor4f& srcColor) {
    SkColor4f result = srcColor;
    skia_rs_ganesh_core_xform_apply(&fSteps, result.vec(), eval_skcms_tf);
    return result;
}

GrColorSpaceXformEffect::GrColorSpaceXformEffect(std::unique_ptr<GrFragmentProcessor> child,
                                                 sk_sp<GrColorSpaceXform> colorXform)
        : INHERITED(kGrColorSpaceXformEffect_ClassID, OptFlags(child.get()))
        , fColorXform(std::move(colorXform)) {
    this->registerChild(std::move(child));
}

GrColorSpaceXformEffect::GrColorSpaceXformEffect(const GrColorSpaceXformEffect& that)
        : INHERITED(that), fColorXform(that.fColorXform) {}

std::unique_ptr<GrFragmentProcessor> GrColorSpaceXformEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new GrColorSpaceXformEffect(*this));
}

bool GrColorSpaceXformEffect::onIsEqual(const GrFragmentProcessor& s) const {
    const GrColorSpaceXformEffect& other = s.cast<GrColorSpaceXformEffect>();
    return GrColorSpaceXform::Equals(fColorXform.get(), other.fColorXform.get());
}

void GrColorSpaceXformEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(GrColorSpaceXform::XformKey(fColorXform.get()));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl>
GrColorSpaceXformEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            const GrColorSpaceXformEffect& proc = args.fFp.cast<GrColorSpaceXformEffect>();
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

            fColorSpaceHelper.emitCode(uniformHandler, proc.colorXform());

            SkString childColor = this->invokeChild(0, args);
            SkString xformedColor;
            fragBuilder->appendColorGamutXform(
                    &xformedColor, childColor.c_str(), &fColorSpaceHelper);
            fragBuilder->codeAppendf("return %s;", xformedColor.c_str());
        }

    private:
        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& fp) override {
            const GrColorSpaceXformEffect& proc = fp.cast<GrColorSpaceXformEffect>();
            fColorSpaceHelper.setData(pdman, proc.colorXform());
        }

        GrGLSLColorSpaceXformHelper fColorSpaceHelper;
    };

    return std::make_unique<Impl>();
}

GrFragmentProcessor::OptimizationFlags GrColorSpaceXformEffect::OptFlags(
        const GrFragmentProcessor* child) {
    return static_cast<OptimizationFlags>(skia_rs_ganesh_core_xform_effect_opt_flags(
            static_cast<uint32_t>(ProcessorOptimizationFlags(child))));
}

SkPMColor4f GrColorSpaceXformEffect::constantOutputForConstantInput(
        const SkPMColor4f& input) const {
    const auto c0 = ConstantOutputForConstantInput(this->childProcessor(0), input);
    SkPMColor4f out;
    skia_rs_ganesh_core_xform_constant_pm_color(
            &this->fColorXform->steps(), c0.vec(), eval_skcms_tf, out.vec());
    return out;
}

std::unique_ptr<GrFragmentProcessor> GrColorSpaceXformEffect::Make(
        std::unique_ptr<GrFragmentProcessor> child,
        SkColorSpace* src, SkAlphaType srcAT,
        SkColorSpace* dst, SkAlphaType dstAT) {
    return Make(std::move(child), GrColorSpaceXform::Make(src, srcAT, dst, dstAT));
}

std::unique_ptr<GrFragmentProcessor> GrColorSpaceXformEffect::Make(
        std::unique_ptr<GrFragmentProcessor> child,
        const GrColorInfo& srcInfo,
        const GrColorInfo& dstInfo) {
    return Make(std::move(child), GrColorSpaceXform::Make(srcInfo, dstInfo));
}

std::unique_ptr<GrFragmentProcessor> GrColorSpaceXformEffect::Make(
        std::unique_ptr<GrFragmentProcessor> child,
        sk_sp<GrColorSpaceXform> colorXform) {
    if (!colorXform) {
        return child;
    }
    return std::unique_ptr<GrFragmentProcessor>(
            new GrColorSpaceXformEffect(std::move(child), std::move(colorXform)));
}

// ============================================================================
// 8. GrMemoryPool.cpp
// ============================================================================

std::unique_ptr<GrMemoryPool> GrMemoryPool::Make(size_t preallocSize, size_t minAllocSize) {
    static_assert(sizeof(GrMemoryPool) < GrMemoryPool::kMinAllocationSize);

    skia_rs_ganesh_core_memory_pool_pin_sizes(
            preallocSize, minAllocSize, kMinAllocationSize,
            static_cast<size_t>(SkBlockAllocator::kMaxAllocationSize),
            &preallocSize, &minAllocSize);
    void* mem = operator new(preallocSize);
    return std::unique_ptr<GrMemoryPool>(new (mem) GrMemoryPool(preallocSize, minAllocSize));
}

GrMemoryPool::GrMemoryPool(size_t preallocSize, size_t minAllocSize)
        : fAllocator(SkBlockAllocator::GrowthPolicy::kFixed,
                     minAllocSize,
                     skia_rs_ganesh_core_memory_pool_head_inline_bytes(
                             preallocSize, offsetof(GrMemoryPool, fAllocator),
                             sizeof(SkBlockAllocator))) {
    SkDEBUGCODE(
        fDebug = new Debug;
        fDebug->fAllocationCount = 0;
    )
}

GrMemoryPool::~GrMemoryPool() {
    this->reportLeaks();
    SkASSERT(0 == fDebug->fAllocationCount);
    SkASSERT(this->isEmpty());
    SkDEBUGCODE(delete fDebug;)
}

void GrMemoryPool::reportLeaks() const {
#ifdef SK_DEBUG
    std::vector<int32_t> ids;
    ids.reserve(fDebug->fAllocatedIDs.count());
    for (int id : fDebug->fAllocatedIDs) {
        ids.push_back(id);
    }
    if (!ids.empty()) {
        std::string msg;
        skia_rs_ganesh_core_memory_pool_format_leaks(
                ids.data(), ids.size(),
                [](const uint8_t* ptr, size_t len, void* ctx) {
                    static_cast<std::string*>(ctx)->assign(
                            reinterpret_cast<const char*>(ptr), len);
                },
                &msg);
        SkDebugf("%s", msg.c_str());
    }
#endif
}

void* GrMemoryPool::allocate(size_t size) {
    static_assert(alignof(Header) <= kAlignment);
    SkDEBUGCODE(this->validate();)

    SkBlockAllocator::ByteRange alloc = fAllocator.allocate<kAlignment, sizeof(Header)>(size);

    Header* header = static_cast<Header*>(alloc.fBlock->ptr(alloc.fAlignedOffset - sizeof(Header)));
    header->fStart = alloc.fStart;
    header->fEnd = alloc.fEnd;
    alloc.fBlock->setMetadata(alloc.fBlock->metadata() + 1);

#if defined(SK_SANITIZE_ADDRESS)
    sk_asan_poison_memory_region(&header->fSentinel, sizeof(header->fSentinel));
#elif defined(SK_DEBUG)
    header->fSentinel = SkBlockAllocator::kAssignedMarker;
#endif

#if defined(SK_DEBUG)
    header->fID = [] {
        static std::atomic<int> nextID{1};
        return nextID.fetch_add(1, std::memory_order_relaxed);
    }();
    fDebug->fAllocatedIDs.add(header->fID);
    fDebug->fAllocationCount++;
#endif

    return alloc.fBlock->ptr(alloc.fAlignedOffset);
}

void GrMemoryPool::release(void* p) {
    Header* header = reinterpret_cast<Header*>(reinterpret_cast<intptr_t>(p) - sizeof(Header));

#if defined(SK_SANITIZE_ADDRESS)
    sk_asan_unpoison_memory_region(&header->fSentinel, sizeof(header->fSentinel));
#elif defined(SK_DEBUG)
    SkASSERT(SkBlockAllocator::kAssignedMarker == header->fSentinel);
    header->fSentinel = SkBlockAllocator::kFreedMarker;
#endif

#if defined(SK_DEBUG)
    fDebug->fAllocatedIDs.remove(header->fID);
    fDebug->fAllocationCount--;
#endif

    SkBlockAllocator::Block* block = fAllocator.owningBlock<kAlignment>(header, header->fStart);

#if defined(SK_DEBUG)
    intptr_t alignedOffset = (intptr_t)p - (intptr_t)block;
    SkASSERT(p == block->ptr(alignedOffset));
    memset(p, 0xDD, header->fEnd - alignedOffset);
#endif

    int32_t newAlive = 0;
    uint32_t action = skia_rs_ganesh_core_memory_pool_plan_release(block->metadata(), &newAlive);
    if (action == 0) {
        fAllocator.releaseBlock(block);
    } else {
        block->setMetadata(newAlive);
        block->release(header->fStart, header->fEnd);
    }
}

#ifdef SK_DEBUG
void GrMemoryPool::validate() const {
    fAllocator.validate();

    int allocCount = 0;
    for (const auto* b : fAllocator.blocks()) {
        allocCount += b->metadata();
    }
    SkASSERT(allocCount == fDebug->fAllocationCount);
    SkASSERT(fDebug->fAllocationCount == fDebug->fAllocatedIDs.count());
    SkASSERT(allocCount > 0 || this->isEmpty());
}
#endif

// ============================================================================
// 9. GrPersistentCacheUtils.cpp
// ============================================================================

namespace GrPersistentCacheUtils {

int GetCurrentVersion() {
    static_assert(sizeof(SkSL::Program::Interface) == sizeof(FfiProgramInterface));
    return skia_rs_ganesh_core_persistent_cache_version();
}

sk_sp<SkData> PackCachedShaders(SkFourByteTag shaderType,
                                const SkSL::NativeShader shaders[],
                                const SkSL::Program::Interface interfaces[],
                                int numInterfaces,
                                const ShaderMetadata* meta) {
    SkASSERT(numInterfaces >= 1 && numInterfaces <= kGrShaderTypeCount);

    FfiCachedShaderInput shIn[kGrShaderTypeCount];
    for (int i = 0; i < kGrShaderTypeCount; ++i) {
        if (shaders[i].isBinary()) {
            shIn[i].is_binary = true;
            shIn[i].ptr = reinterpret_cast<const uint8_t*>(shaders[i].fBinary.data());
            shIn[i].byte_len = shaders[i].fBinary.size() * sizeof(uint32_t);
        } else {
            shIn[i].is_binary = false;
            shIn[i].ptr = reinterpret_cast<const uint8_t*>(shaders[i].fText.data());
            shIn[i].byte_len = shaders[i].fText.size();
        }
    }

    FfiProgramInterface ifaces[kGrShaderTypeCount];
    for (int i = 0; i < numInterfaces; ++i) {
        ifaces[i].rt_flip_uniform = interfaces[i].fRTFlipUniform;
        ifaces[i].use_last_frag_color = interfaces[i].fUseLastFragColor;
        ifaces[i].output_secondary_color = interfaces[i].fOutputSecondaryColor;
        ifaces[i].use_subgroups = interfaces[i].fUseSubgroups;
    }

    FfiCachedSettings settings{};
    std::vector<FfiByteSlice> attrs;
    const uint8_t* platPtr = nullptr;
    size_t platLen = 0;
    bool hasSettings = false;
    bool hasSecondary = false;
    bool hasPlat = false;

    if (meta) {
        if (meta->fSettings) {
            hasSettings = true;
            settings.force_no_rt_flip = meta->fSettings->fForceNoRTFlip;
            settings.frag_color_is_in_out = meta->fSettings->fFragColorIsInOut;
            settings.force_high_precision = meta->fSettings->fForceHighPrecision;
            settings.use_vulkan_push_constants_for_ganesh_rt_adjust =
                    meta->fSettings->fUseVulkanPushConstantsForGaneshRTAdjust;
        }
        attrs.reserve(meta->fAttributeNames.size());
        for (const auto& a : meta->fAttributeNames) {
            attrs.push_back({reinterpret_cast<const uint8_t*>(a.data()), a.size()});
        }
        hasSecondary = meta->fHasSecondaryColorOutput;
        if (meta->fPlatformData) {
            hasPlat = true;
            platPtr = meta->fPlatformData->bytes();
            platLen = meta->fPlatformData->size();
        }
    }

    sk_sp<SkData> result;
    skia_rs_ganesh_core_persistent_cache_pack(
            shaderType,
            shIn,
            ifaces,
            static_cast<size_t>(numInterfaces),
            meta != nullptr,
            hasSettings,
            hasSettings ? &settings : nullptr,
            attrs.empty() ? nullptr : attrs.data(),
            attrs.size(),
            hasSecondary,
            platPtr,
            platLen,
            hasPlat,
            [](const uint8_t* ptr, size_t len, void* ctx) {
                *static_cast<sk_sp<SkData>*>(ctx) = SkData::MakeWithCopy(ptr, len);
            },
            &result);
    return result;
}

SkFourByteTag GetType(SkReadBuffer* reader) {
    const uint8_t* curr = static_cast<const uint8_t*>(reader->skip(0));
    size_t avail = reader->available();
    size_t newOff = 0;
    bool valid = false;
    uint32_t tag = skia_rs_ganesh_core_persistent_cache_get_type(curr, avail, 0, &newOff, &valid);
    if (newOff > 0) {
        reader->skip(newOff);
    }
    return reader->validate(valid) ? tag : ~static_cast<SkFourByteTag>(0);
}

bool UnpackCachedShaders(SkReadBuffer* reader,
                         SkSL::NativeShader shaders[],
                         bool areShadersBinary,
                         SkSL::Program::Interface interfaces[],
                         int numInterfaces,
                         ShaderMetadata* meta) {
    struct UnpackCtx {
        SkSL::NativeShader* shaders;
        ShaderMetadata* meta;
    } ctx{shaders, meta};

    const uint8_t* curr = static_cast<const uint8_t*>(reader->skip(0));
    size_t avail = reader->available();

    std::vector<FfiProgramInterface> ifaces(static_cast<size_t>(std::max(numInterfaces, 0)));
    bool hasMeta = false;
    bool hasSettings = false;
    FfiCachedSettings settings{};
    bool hasSecondary = false;
    size_t bytesConsumed = 0;

    if (meta) {
        meta->fAttributeNames.clear();
    }

    bool ok = skia_rs_ganesh_core_persistent_cache_unpack(
            curr,
            avail,
            0,
            areShadersBinary,
            ifaces.empty() ? nullptr : ifaces.data(),
            ifaces.size(),
            meta != nullptr,
            &hasMeta,
            &hasSettings,
            &settings,
            &hasSecondary,
            &bytesConsumed,
            [](size_t idx, bool isBinary, const uint8_t* ptr, size_t len, void* vctx) {
                auto* c = static_cast<UnpackCtx*>(vctx);
                if (isBinary) {
                    const uint32_t* words = reinterpret_cast<const uint32_t*>(ptr);
                    c->shaders[idx].fBinary.insert(
                            c->shaders[idx].fBinary.end(), words, words + len / sizeof(uint32_t));
                } else {
                    c->shaders[idx].fText.assign(reinterpret_cast<const char*>(ptr), len);
                }
            },
            [](const uint8_t* ptr, size_t len, void* vctx) {
                auto* c = static_cast<UnpackCtx*>(vctx);
                if (c->meta) {
                    c->meta->fAttributeNames.emplace_back(reinterpret_cast<const char*>(ptr), len);
                }
            },
            &ctx);

    if (!ok || !reader->validate(true)) {
        reader->validate(false);
        for (int i = 0; i < kGrShaderTypeCount; ++i) {
            shaders[i].fText.clear();
            shaders[i].fBinary.clear();
        }
        return false;
    }

    reader->skip(bytesConsumed);

    for (int i = 0; i < numInterfaces; ++i) {
        const auto& src = ifaces[static_cast<size_t>(i)];
        interfaces[i].fRTFlipUniform = src.rt_flip_uniform;
        interfaces[i].fUseLastFragColor = src.use_last_frag_color;
        interfaces[i].fOutputSecondaryColor = src.output_secondary_color;
        interfaces[i].fUseSubgroups = src.use_subgroups;
    }

    if (hasMeta && meta) {
        SkASSERT(meta->fSettings != nullptr);
        if (hasSettings) {
            meta->fSettings->fForceNoRTFlip = settings.force_no_rt_flip;
            meta->fSettings->fFragColorIsInOut = settings.frag_color_is_in_out;
            meta->fSettings->fForceHighPrecision = settings.force_high_precision;
            meta->fSettings->fUseVulkanPushConstantsForGaneshRTAdjust =
                    settings.use_vulkan_push_constants_for_ganesh_rt_adjust;
        }
        meta->fHasSecondaryColorOutput = hasSecondary;
    }

    if (!reader->isValid()) {
        for (int i = 0; i < kGrShaderTypeCount; ++i) {
            shaders[i].fText.clear();
            shaders[i].fBinary.clear();
        }
    }
    return reader->isValid();
}

}  // namespace GrPersistentCacheUtils

// ============================================================================
// 10. GrSurfaceCharacterization.cpp
// ============================================================================

static FfiSurfaceCharMeta make_char_meta(const GrSurfaceCharacterization& c) {
    return FfiSurfaceCharMeta{
            c.isValid(),
            c.cacheMaxResourceBytes(),
            static_cast<int32_t>(c.origin()),
            c.sampleCount(),
            c.isTextureable(),
            c.isMipMapped(),
            c.usesGLFBO0(),
            c.vkRTSupportsInputAttachment(),
            c.vulkanSecondaryCBCompatible(),
            c.isProtected() == GrProtected::kYes,
            static_cast<uint32_t>(c.backendFormat().backend()),
    };
}

#ifdef SK_DEBUG
void GrSurfaceCharacterization::validate() const {
    const GrCaps* caps = fContextInfo->priv().caps();
    GrColorType grCT = SkColorTypeToGrColorType(this->colorType());
    SkASSERT(fSampleCnt && caps->isFormatAsColorTypeRenderable(grCT, fBackendFormat, fSampleCnt));
    SkASSERT(caps->areColorTypeAndFormatCompatible(grCT, fBackendFormat));
    FfiSurfaceCharMeta meta = make_char_meta(*this);
    SkASSERT(skia_rs_ganesh_core_surface_char_validate_flags(&meta));
}
#endif

bool GrSurfaceCharacterization::operator==(const GrSurfaceCharacterization& other) const {
    if (!this->isValid() || !other.isValid()) {
        return false;
    }
    if (fContextInfo != other.fContextInfo) {
        return false;
    }
    FfiSurfaceCharMeta a = make_char_meta(*this);
    FfiSurfaceCharMeta b = make_char_meta(other);
    return skia_rs_ganesh_core_surface_char_eq_scalars(&a, &b) &&
           fImageInfo == other.fImageInfo &&
           fBackendFormat == other.fBackendFormat &&
           fSurfaceProps == other.fSurfaceProps;
}

GrSurfaceCharacterization GrSurfaceCharacterization::createResized(int width, int height) const {
    const GrCaps* caps = fContextInfo->priv().caps();
    if (!caps) {
        return GrSurfaceCharacterization();
    }
    if (!skia_rs_ganesh_core_surface_char_can_resize(width, height, caps->maxRenderTargetSize())) {
        return GrSurfaceCharacterization();
    }
    return GrSurfaceCharacterization(fContextInfo,
                                     fCacheMaxResourceBytes,
                                     fImageInfo.makeWH(width, height),
                                     fBackendFormat,
                                     fOrigin,
                                     fSampleCnt,
                                     fIsTextureable,
                                     fIsMipmapped,
                                     fUsesGLFBO0,
                                     fVkRTSupportsInputAttachment,
                                     fVulkanSecondaryCBCompatible,
                                     fIsProtected,
                                     fSurfaceProps);
}

GrSurfaceCharacterization GrSurfaceCharacterization::createColorSpace(
        sk_sp<SkColorSpace> cs) const {
    if (!this->isValid()) {
        return GrSurfaceCharacterization();
    }
    return GrSurfaceCharacterization(fContextInfo,
                                     fCacheMaxResourceBytes,
                                     fImageInfo.makeColorSpace(std::move(cs)),
                                     fBackendFormat,
                                     fOrigin,
                                     fSampleCnt,
                                     fIsTextureable,
                                     fIsMipmapped,
                                     fUsesGLFBO0,
                                     fVkRTSupportsInputAttachment,
                                     fVulkanSecondaryCBCompatible,
                                     fIsProtected,
                                     fSurfaceProps);
}

GrSurfaceCharacterization GrSurfaceCharacterization::createBackendFormat(
        SkColorType colorType, const GrBackendFormat& backendFormat) const {
    if (!this->isValid()) {
        return GrSurfaceCharacterization();
    }
    SkImageInfo newII = fImageInfo.makeColorType(colorType);
    return GrSurfaceCharacterization(fContextInfo,
                                     fCacheMaxResourceBytes,
                                     newII,
                                     backendFormat,
                                     fOrigin,
                                     fSampleCnt,
                                     fIsTextureable,
                                     fIsMipmapped,
                                     fUsesGLFBO0,
                                     fVkRTSupportsInputAttachment,
                                     fVulkanSecondaryCBCompatible,
                                     fIsProtected,
                                     fSurfaceProps);
}

GrSurfaceCharacterization GrSurfaceCharacterization::createFBO0(bool usesGLFBO0) const {
    FfiSurfaceCharMeta meta = make_char_meta(*this);
    if (!skia_rs_ganesh_core_surface_char_can_create_fbo0(&meta)) {
        return GrSurfaceCharacterization();
    }
    return GrSurfaceCharacterization(fContextInfo,
                                     fCacheMaxResourceBytes,
                                     fImageInfo,
                                     fBackendFormat,
                                     fOrigin,
                                     fSampleCnt,
                                     fIsTextureable,
                                     fIsMipmapped,
                                     usesGLFBO0 ? UsesGLFBO0::kYes : UsesGLFBO0::kNo,
                                     fVkRTSupportsInputAttachment,
                                     fVulkanSecondaryCBCompatible,
                                     fIsProtected,
                                     fSurfaceProps);
}

// ============================================================================
// 11. GrUtil.cpp
// ============================================================================

GrIntelGpuFamily GrGetIntelGpuFamily(uint32_t deviceID) {
    return static_cast<GrIntelGpuFamily>(skia_rs_ganesh_core_intel_gpu_family(deviceID));
}

bool GrIsStrokeHairlineOrEquivalent(const GrStyle& style,
                                    const SkMatrix& matrix,
                                    SkScalar* outCoverage) {
    float m9[9];
    matrix.get9(m9);
    const SkStrokeRec& stroke = style.strokeRec();
    return skia_rs_ganesh_core_is_stroke_hairline_or_equiv(
            style.pathEffect() != nullptr,
            static_cast<int32_t>(stroke.getStyle()),
            stroke.getWidth(),
            m9,
            outCoverage);
}

// ============================================================================
// 12. GrYUVABackendTextures.cpp
// ============================================================================

GrYUVABackendTextureInfo::GrYUVABackendTextureInfo(const SkYUVAInfo& yuvaInfo,
                                                   const GrBackendFormat formats[kMaxPlanes],
                                                   skgpu::Mipmapped mipmapped,
                                                   GrSurfaceOrigin origin)
        : fYUVAInfo(yuvaInfo), fMipmapped(mipmapped), fTextureOrigin(origin) {
    if (!yuvaInfo.isValid()) {
        *this = {};
        SkASSERT(!this->isValid());
        return;
    }
    int n = yuvaInfo.numPlanes();
    bool valid[kMaxPlanes] = {};
    uint32_t backends[kMaxPlanes] = {};
    uint32_t masks[kMaxPlanes] = {};
    int32_t req[kMaxPlanes] = {};
    for (int i = 0; i < n; ++i) {
        valid[i] = formats[i].isValid();
        backends[i] = static_cast<uint32_t>(formats[i].backend());
        masks[i] = formats[i].channelMask();
        req[i] = yuvaInfo.numChannelsInPlane(i);
        SkASSERT(req[i] > 0);
    }
    if (!skia_rs_ganesh_core_yuva_validate_info(
                true, static_cast<size_t>(n), valid, backends, masks, req)) {
        *this = {};
        SkASSERT(!this->isValid());
        return;
    }
    for (int i = 0; i < n; ++i) {
        fPlaneFormats[i] = formats[i];
    }
    SkASSERT(this->isValid());
}

bool GrYUVABackendTextureInfo::operator==(const GrYUVABackendTextureInfo& that) const {
    if (fYUVAInfo != that.fYUVAInfo ||
        fMipmapped != that.fMipmapped ||
        fTextureOrigin != that.fTextureOrigin) {
        return false;
    }
    int n = fYUVAInfo.numPlanes();
    return std::equal(fPlaneFormats, fPlaneFormats + n, that.fPlaneFormats);
}

SkYUVAInfo::YUVALocations GrYUVABackendTextureInfo::toYUVALocations() const {
    uint32_t channelFlags[] = {fPlaneFormats[0].channelMask(),
                               fPlaneFormats[1].channelMask(),
                               fPlaneFormats[2].channelMask(),
                               fPlaneFormats[3].channelMask()};
    auto result = fYUVAInfo.toYUVALocations(channelFlags);
    SkDEBUGCODE(int numPlanes;)
    SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(result, &numPlanes));
    SkASSERT(numPlanes == this->numPlanes());
    return result;
}

GrYUVABackendTextures::GrYUVABackendTextures(
        const SkYUVAInfo& yuvaInfo,
        SkSpan<const GrBackendTexture, SkYUVAInfo::kMaxPlanes> textures,
        GrSurfaceOrigin textureOrigin)
        : fYUVAInfo(yuvaInfo), fTextureOrigin(textureOrigin) {
    if (!fYUVAInfo.isValid()) {
        return;
    }
    SkISize planeDimensions[SkYUVAInfo::kMaxPlanes];
    int numPlanes = yuvaInfo.planeDimensions(planeDimensions);

    bool valid[SkYUVAInfo::kMaxPlanes] = {};
    int32_t tw[SkYUVAInfo::kMaxPlanes] = {};
    int32_t th[SkYUVAInfo::kMaxPlanes] = {};
    int32_t ew[SkYUVAInfo::kMaxPlanes] = {};
    int32_t eh[SkYUVAInfo::kMaxPlanes] = {};
    uint32_t backends[SkYUVAInfo::kMaxPlanes] = {};
    uint32_t masks[SkYUVAInfo::kMaxPlanes] = {};
    int32_t req[SkYUVAInfo::kMaxPlanes] = {};

    for (int i = 0; i < numPlanes; ++i) {
        valid[i] = textures[i].isValid();
        tw[i] = textures[i].dimensions().width();
        th[i] = textures[i].dimensions().height();
        ew[i] = planeDimensions[i].width();
        eh[i] = planeDimensions[i].height();
        backends[i] = static_cast<uint32_t>(textures[i].backend());
        masks[i] = textures[i].getBackendFormat().channelMask();
        req[i] = fYUVAInfo.numChannelsInPlane(i);
    }

    if (!skia_rs_ganesh_core_yuva_validate_textures(
                true, static_cast<size_t>(numPlanes),
                valid, tw, th, ew, eh, backends, masks, req)) {
        *this = {};
        return;
    }
    for (int i = 0; i < numPlanes; ++i) {
        fTextures[i] = textures[i];
    }
}

GrYUVABackendTextures::GrYUVABackendTextures(
        const SkYUVAInfo& yuvaInfo,
        const GrBackendTexture textures[SkYUVAInfo::kMaxPlanes],
        GrSurfaceOrigin textureOrigin)
        : GrYUVABackendTextures(
                  yuvaInfo,
                  SK_UNSAFE_TODO(SkSpan<const GrBackendTexture, SkYUVAInfo::kMaxPlanes>(
                          textures, SkYUVAInfo::kMaxPlanes)),
                  textureOrigin) {}

SkYUVAInfo::YUVALocations GrYUVABackendTextures::toYUVALocations() const {
    uint32_t channelFlags[] = {fTextures[0].getBackendFormat().channelMask(),
                               fTextures[1].getBackendFormat().channelMask(),
                               fTextures[2].getBackendFormat().channelMask(),
                               fTextures[3].getBackendFormat().channelMask()};
    auto result = fYUVAInfo.toYUVALocations(channelFlags);
    SkDEBUGCODE(int numPlanes;)
    SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(result, &numPlanes));
    SkASSERT(numPlanes == this->numPlanes());
    return result;
}
