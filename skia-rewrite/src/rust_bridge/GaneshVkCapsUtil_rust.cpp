/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-core` (BackendSemaphore, BackendSurface,
// TypesPriv, Util, Caps) with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/vk/GrVkBackendSemaphore.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrBackendSemaphorePriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkSampler.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkTypesPriv.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/codegen/SkSLNativeShader.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#ifdef SK_BUILD_FOR_ANDROID
#include <sys/system_properties.h>
#endif

namespace skgpu {
class ShaderErrorHandler;
}

namespace {

static_assert(sizeof(VkPhysicalDeviceProperties2) <= 1040);
static_assert(offsetof(VkPhysicalDeviceVulkan11Features, samplerYcbcrConversion) ==
              sizeof(VkBaseInStructure) + 10 * sizeof(VkBool32));
static_assert(offsetof(VkPhysicalDeviceVulkan13Features, pipelineCreationCacheControl) ==
              sizeof(VkBaseInStructure) + 3 * sizeof(VkBool32));

#ifndef SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
#define SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
template <typename H> inline H u64_to_vk(uint64_t v) {
    if constexpr (std::is_pointer_v<H>) { return reinterpret_cast<H>(static_cast<uintptr_t>(v)); }
    else { return static_cast<H>(v); }
}
#endif

#ifndef SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
#define SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
bool vk_check_result_cb(void* gpuCtx, int32_t res, const char* opName, bool logOnErr) {
    auto* gpu = static_cast<GrVkGpu*>(gpuCtx);
    VkResult vkRes = static_cast<VkResult>(res);
    if (logOnErr) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, vkRes, "%s", opName ? opName : "");
        SkASSERT(VK_SUCCESS == vkRes || VK_ERROR_DEVICE_LOST == vkRes);
    }
    return gpu->checkVkResult(vkRes);
}
#endif

#ifndef SKIA_RS_U_SkiaRsVkDeviceCtx_anonymous_make_vk_ctx_GrVkGpu_e0051e
#define SKIA_RS_U_SkiaRsVkDeviceCtx_anonymous_make_vk_ctx_GrVkGpu_e0051e
inline SkiaRsVkDeviceCtx make_vk_ctx(GrVkGpu* g) {
    return {&g->vkInterface()->fFunctions, g->device(), g, &vk_check_result_cb};
}
#endif

skgpu::Swizzle swizzle_from_key(uint16_t k) {
    static constexpr char kC[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto c = [](uint16_t i) -> char { return i < 6 ? kC[i] : 'r'; };
    return skgpu::Swizzle(c(k & 0xfu), c((k >> 4) & 0xfu), c((k >> 8) & 0xfu), c((k >> 12) & 0xfu));
}

}  // namespace

// ============================================================================
// 1. GrVkBackendSemaphore
// ============================================================================

class GrVkBackendSemaphoreData final : public GrBackendSemaphoreData {
public:
    GrVkBackendSemaphoreData(VkSemaphore sem) : fSemaphore(sem) {}
    VkSemaphore semaphore() const { return fSemaphore; }
private:
    void copyTo(AnySemaphoreData& data) const override {
        data.emplace<GrVkBackendSemaphoreData>(fSemaphore);
    }
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif
    VkSemaphore fSemaphore;
};

namespace GrBackendSemaphores {
GrBackendSemaphore MakeVk(VkSemaphore semaphore) {
    return GrBackendSemaphorePriv::MakeGrBackendSemaphore(
            GrBackendApi::kVulkan, GrVkBackendSemaphoreData(semaphore));
}
VkSemaphore GetVkSemaphore(const GrBackendSemaphore& sem) {
    SkASSERT(sem.backend() == GrBackendApi::kVulkan);
    auto* data = static_cast<const GrVkBackendSemaphoreData*>(
            GrBackendSemaphorePriv::GetBackendData(sem));
    SkASSERT(data);
    return data->semaphore();
}
}  // namespace GrBackendSemaphores

// ============================================================================
// 2. GrVkTypesPriv & GrVkUtil
// ============================================================================

GrVkImageInfo GrVkImageInfoWithMutableState(const GrVkImageInfo& info,
                                            const skgpu::MutableTextureState* mutableState) {
    SkASSERT(mutableState);
    GrVkImageInfo out = info;
    out.fImageLayout = skgpu::MutableTextureStates::GetVkImageLayout(mutableState);
    out.fCurrentQueueFamily = skgpu::MutableTextureStates::GetVkQueueFamilyIndex(mutableState);
    return out;
}

GrVkSurfaceInfo GrVkImageSpecToSurfaceInfo(const GrVkImageSpec& vkSpec, uint32_t sampleCount,
                                           uint32_t levelCount, skgpu::Protected isProtected) {
    SkiaRsVkSurfaceInfoFields o = skia_rs_ganesh_vk_core_image_spec_to_surface_info(
            {static_cast<uint32_t>(vkSpec.fImageTiling), static_cast<uint32_t>(vkSpec.fFormat),
             static_cast<uint32_t>(vkSpec.fImageUsageFlags),
             static_cast<uint32_t>(vkSpec.fSharingMode)},
            sampleCount, levelCount, isProtected == skgpu::Protected::kYes);
    GrVkSurfaceInfo info;
    info.fSampleCount = o.sample_count;
    info.fLevelCount = o.level_count;
    info.fProtected = o.is_protected ? skgpu::Protected::kYes : skgpu::Protected::kNo;
    info.fImageTiling = static_cast<VkImageTiling>(o.image_tiling);
    info.fFormat = static_cast<VkFormat>(o.format);
    info.fImageUsageFlags = static_cast<VkImageUsageFlags>(o.image_usage_flags);
    info.fYcbcrConversionInfo = vkSpec.fYcbcrConversionInfo;
    info.fSharingMode = static_cast<VkSharingMode>(o.sharing_mode);
    return info;
}

bool GrVkFormatIsSupported(VkFormat format) {
    return skia_rs_ganesh_vk_core_format_is_supported(static_cast<uint32_t>(format));
}

bool GrCompileVkShaderModule(GrVkGpu* gpu, const std::string& shaderString,
                             VkShaderStageFlagBits stage, VkShaderModule* shaderModule,
                             VkPipelineShaderStageCreateInfo* stageInfo,
                             const SkSL::ProgramSettings& settings,
                             SkSL::NativeShader* outSPIRV,
                             SkSL::Program::Interface* outInterface) {
    TRACE_EVENT0("skia.shaders", "CompileVkShaderModule");
    SkASSERT(VK_SHADER_STAGE_VERTEX_BIT == stage || VK_SHADER_STAGE_FRAGMENT_BIT == stage);
    auto kind = static_cast<SkSL::ProgramKind>(
            skia_rs_ganesh_vk_core_shader_stage_to_sksl_kind(static_cast<uint32_t>(stage)));
    if (!skgpu::SkSLToSPIRV(gpu->vkCaps().shaderCaps(), shaderString, kind, settings, outSPIRV,
                            outInterface, gpu->getContext()->priv().getShaderErrorHandler())) {
        return false;
    }
    return GrInstallVkShaderModule(gpu, *outSPIRV, stage, shaderModule, stageInfo);
}

bool GrInstallVkShaderModule(GrVkGpu* gpu, const SkSL::NativeShader& spirv,
                             VkShaderStageFlagBits stage, VkShaderModule* shaderModule,
                             VkPipelineShaderStageCreateInfo* stageInfo) {
    TRACE_EVENT0("skia.shaders", "InstallVkShaderModule");
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t mod = 0;
    if (!skia_rs_ganesh_vk_core_install_shader_module(
                &ctx, spirv.fBinary.data(), spirv.fBinary.size(),
                static_cast<uint32_t>(stage), &mod, stageInfo)) {
        return false;
    }
    *shaderModule = u64_to_vk<VkShaderModule>(mod);
    return true;
}

// ============================================================================
// 3. GrVkBackendSurface
// ============================================================================

class GrVkBackendFormatData final : public GrBackendFormatData {
public:
    GrVkBackendFormatData(VkFormat fmt, const skgpu::VulkanYcbcrConversionInfo& ycbcr)
            : fFormat(fmt), fYcbcrConversionInfo(ycbcr) {}
    VkFormat asVkFormat() const { return fFormat; }
    const skgpu::VulkanYcbcrConversionInfo* getYcbcrConversionInfo() const {
        return &fYcbcrConversionInfo;
    }
private:
    SkTextureCompressionType compressionType() const override {
        return static_cast<SkTextureCompressionType>(
                skia_rs_ganesh_vk_core_format_to_compression_type(static_cast<uint32_t>(fFormat)));
    }
    size_t bytesPerBlock() const override { return skgpu::VkFormatBytesPerBlock(fFormat); }
    int stencilBits() const override { return skgpu::VkFormatStencilBits(fFormat); }
    uint32_t channelMask() const override { return skgpu::VkFormatChannels(fFormat); }
    GrColorFormatDesc desc() const override { return GrVkFormatDesc(fFormat); }
    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        if (auto o = static_cast<const GrVkBackendFormatData*>(that)) {
            return fFormat == o->fFormat && fYcbcrConversionInfo == o->fYcbcrConversionInfo;
        }
        return false;
    }
    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        return skgpu::VkFormatToStr(fFormat);
#else
        return "";
#endif
    }
    void copyTo(AnyFormatData& d) const override {
        d.emplace<GrVkBackendFormatData>(fFormat, fYcbcrConversionInfo);
    }
    void makeTexture2D() override {
        SkiaRsVkMakeTexture2DResult r = skia_rs_ganesh_vk_core_backend_format_make_texture_2d(
                static_cast<uint32_t>(fFormat), fYcbcrConversionInfo.isValid());
        if (r.clear_ycbcr) {
            fYcbcrConversionInfo = skgpu::VulkanYcbcrConversionInfo();
        }
        fFormat = static_cast<VkFormat>(r.vk_format);
    }
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif
    VkFormat fFormat;
    skgpu::VulkanYcbcrConversionInfo fYcbcrConversionInfo;
};

static const GrVkBackendFormatData* cast_fmt(const GrBackendFormat& f) {
    auto d = GrBackendSurfacePriv::GetBackendData(f);
    SkASSERT(!d || d->type() == GrBackendApi::kVulkan);
    return static_cast<const GrVkBackendFormatData*>(d);
}

namespace GrBackendFormats {
GrBackendFormat MakeVk(VkFormat format, bool /*willUseDRMFormatModifiers*/) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D, GrBackendApi::kVulkan,
            GrVkBackendFormatData(format, skgpu::VulkanYcbcrConversionInfo{}));
}
GrBackendFormat MakeVk(const skgpu::VulkanYcbcrConversionInfo& ycbcr, bool willUseDRM) {
    SkASSERT(ycbcr.isValid());
    auto tt = static_cast<GrTextureType>(skia_rs_ganesh_vk_core_ycbcr_backend_format_texture_type(
            ycbcr.isValid(), ycbcr.hasExternalFormat(), willUseDRM));
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            tt, GrBackendApi::kVulkan, GrVkBackendFormatData(ycbcr.format(), ycbcr));
}
bool AsVkFormat(const GrBackendFormat& format, VkFormat* vkFormat) {
    SkASSERT(vkFormat);
    if (format.isValid() && format.backend() == GrBackendApi::kVulkan) {
        const auto* data = cast_fmt(format);
        SkASSERT(data);
        *vkFormat = data->asVkFormat();
        return true;
    }
    return false;
}
const skgpu::VulkanYcbcrConversionInfo* GetVkYcbcrConversionInfo(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kVulkan) {
        const auto* data = cast_fmt(format);
        SkASSERT(data);
        return data->getYcbcrConversionInfo();
    }
    return nullptr;
}
}  // namespace GrBackendFormats

static sk_sp<skgpu::MutableTextureState> make_or_keep_mts(
        const GrVkImageInfo& info, sk_sp<skgpu::MutableTextureState> mts) {
    return mts ? std::move(mts)
               : sk_make_sp<skgpu::MutableTextureState>(skgpu::MutableTextureStates::MakeVulkan(
                         info.fImageLayout, info.fCurrentQueueFamily));
}

template <typename Base, typename Derived>
class GrVkBackendSurfaceDataBase : public Base {
public:
    GrVkBackendSurfaceDataBase(const GrVkImageInfo& info, sk_sp<skgpu::MutableTextureState> mts = nullptr)
            : fVkInfo(info), fMutableState(make_or_keep_mts(info, std::move(mts))) {}
    const GrVkImageInfo& info() const { return fVkInfo; }
    sk_sp<skgpu::MutableTextureState> getMutableState() const override { return fMutableState; }
    void setMutableState(const skgpu::MutableTextureState& s) override { fMutableState->set(s); }
    skgpu::MutableTextureState* mutableState() { return fMutableState.get(); }
    const skgpu::MutableTextureState* mutableState() const { return fMutableState.get(); }
protected:
    bool isProtected() const override { return fVkInfo.fProtected == skgpu::Protected::kYes; }
#if defined(GPU_TEST_UTILS)
    bool equal(const Base* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        auto* o = static_cast<const Derived*>(that);
        return o && fMutableState == o->fMutableState &&
               GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get()) ==
                       GrVkImageInfoWithMutableState(o->fVkInfo, fMutableState.get());
    }
#endif
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kVulkan; }
#endif
    GrVkImageInfo fVkInfo;
    sk_sp<skgpu::MutableTextureState> fMutableState;
};

class GrVkBackendTextureData final
        : public GrVkBackendSurfaceDataBase<GrBackendTextureData, GrVkBackendTextureData> {
public:
    using GrVkBackendSurfaceDataBase::GrVkBackendSurfaceDataBase;
private:
    void copyTo(AnyTextureData& d) const override { d.emplace<GrVkBackendTextureData>(fVkInfo, fMutableState); }
    bool isSameTexture(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kVulkan);
        auto* o = static_cast<const GrVkBackendTextureData*>(that);
        return o && fVkInfo.fImage == o->fVkInfo.fImage;
    }
    GrBackendFormat getBackendFormat() const override {
        auto info = GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get());
        bool drm = skia_rs_ganesh_vk_core_image_tiling_uses_drm_modifier(static_cast<uint32_t>(info.fImageTiling));
        if (info.fYcbcrConversionInfo.isValid()) {
            SkASSERT(info.fFormat == info.fYcbcrConversionInfo.format());
            return GrBackendFormats::MakeVk(info.fYcbcrConversionInfo, drm);
        }
        return GrBackendFormats::MakeVk(info.fFormat, drm);
    }
};

namespace GrBackendTextures {
static GrBackendTexture make_vk_tex(
        int w, int h, const GrVkImageInfo& vkInfo, std::string_view label, sk_sp<skgpu::MutableTextureState> mts) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    auto tt = static_cast<GrTextureType>(skia_rs_ganesh_vk_core_image_info_to_texture_type(
            vkInfo.fYcbcrConversionInfo.isValid(), vkInfo.fYcbcrConversionInfo.hasExternalFormat(),
            static_cast<uint32_t>(vkInfo.fImageTiling)));
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            w, h, label, skgpu::Mipmapped(vkInfo.fLevelCount > 1), GrBackendApi::kVulkan, tt,
            GrVkBackendTextureData(resolved, std::move(mts)));
}
GrBackendTexture MakeVk(int w, int h, const GrVkImageInfo& info, std::string_view label) {
    return make_vk_tex(w, h, info, label, nullptr);
}
GrBackendTexture MakeVk(int w, int h, const GrVkImageInfo& info, sk_sp<skgpu::MutableTextureState> mts) {
    return make_vk_tex(w, h, info, {}, std::move(mts));
}
bool GetVkImageInfo(const GrBackendTexture& tex, GrVkImageInfo* outInfo) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kVulkan) { return false; }
    auto* data = static_cast<const GrVkBackendTextureData*>(GrBackendSurfacePriv::GetBackendData(tex));
    SkASSERT(data);
    *outInfo = GrVkImageInfoWithMutableState(data->info(), data->mutableState());
    return true;
}
void SetVkImageLayout(GrBackendTexture* tex, VkImageLayout layout) {
    if (tex && tex->isValid() && tex->backend() == GrBackendApi::kVulkan) {
        auto* data = static_cast<GrVkBackendTextureData*>(GrBackendSurfacePriv::GetBackendData(tex));
        SkASSERT(data);
        skgpu::MutableTextureStates::SetVkImageLayout(data->mutableState(), layout);
    }
}
}  // namespace GrBackendTextures

class GrVkBackendRenderTargetData final
        : public GrVkBackendSurfaceDataBase<GrBackendRenderTargetData, GrVkBackendRenderTargetData> {
public:
    using GrVkBackendSurfaceDataBase::GrVkBackendSurfaceDataBase;
private:
    GrBackendFormat getBackendFormat() const override {
        auto info = GrVkImageInfoWithMutableState(fVkInfo, fMutableState.get());
        if (info.fYcbcrConversionInfo.isValid()) {
            SkASSERT(info.fFormat == info.fYcbcrConversionInfo.format());
            return GrBackendFormats::MakeVk(info.fYcbcrConversionInfo);
        }
        return GrBackendFormats::MakeVk(info.fFormat);
    }
    void copyTo(AnyRenderTargetData& d) const override {
        d.emplace<GrVkBackendRenderTargetData>(fVkInfo, fMutableState);
    }
};

namespace GrBackendRenderTargets {
static GrBackendRenderTarget make_vk_rt(
        int w, int h, const GrVkImageInfo& vkInfo, sk_sp<skgpu::MutableTextureState> mts) {
    GrVkImageInfo resolved = vkInfo;
    resolved.fImageUsageFlags = skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(
            static_cast<uint32_t>(vkInfo.fImageUsageFlags));
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            w, h, skia_rs_ganesh_vk_core_backend_rt_sample_count(vkInfo.fSampleCount), 0,
            GrBackendApi::kVulkan, false, GrVkBackendRenderTargetData(resolved, std::move(mts)));
}
GrBackendRenderTarget MakeVk(int w, int h, const GrVkImageInfo& info) { return make_vk_rt(w, h, info, nullptr); }
GrBackendRenderTarget MakeVk(int w, int h, const GrVkImageInfo& info, sk_sp<skgpu::MutableTextureState> mts) {
    return make_vk_rt(w, h, info, std::move(mts));
}
bool GetVkImageInfo(const GrBackendRenderTarget& rt, GrVkImageInfo* outInfo) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kVulkan) { return false; }
    auto* data = static_cast<const GrVkBackendRenderTargetData*>(GrBackendSurfacePriv::GetBackendData(rt));
    SkASSERT(data);
    *outInfo = GrVkImageInfoWithMutableState(data->info(), data->mutableState());
    return true;
}
void SetVkImageLayout(GrBackendRenderTarget* rt, VkImageLayout layout) {
    if (rt && rt->isValid() && rt->backend() == GrBackendApi::kVulkan) {
        auto* data = static_cast<GrVkBackendRenderTargetData*>(GrBackendSurfacePriv::GetBackendData(rt));
        skgpu::MutableTextureStates::SetVkImageLayout(data->mutableState(), layout);
    }
}
}  // namespace GrBackendRenderTargets

// ============================================================================
// 4. GrVkCaps — Direct Vulkan format/stencil/property probing in Rust
// ============================================================================

GrVkCaps::GrVkCaps(const GrContextOptions& contextOptions,
                   const skgpu::VulkanInterface* vkInterface,
                   VkPhysicalDevice physDev,
                   const VkPhysicalDeviceFeatures2& features,
                   uint32_t /*instanceVersion*/,
                   uint32_t physicalDeviceVersion,
                   const skgpu::VulkanExtensions& extensions,
                   GrProtected isProtected)
        : INHERITED(contextOptions) {
    fShaderCaps = std::make_unique<GrShaderCaps>();
    this->init(contextOptions, vkInterface, physDev, features, physicalDeviceVersion, extensions,
               isProtected);
}

void GrVkCaps::init(const GrContextOptions& contextOptions,
                    const skgpu::VulkanInterface* vkInterface,
                    VkPhysicalDevice physDev,
                    const VkPhysicalDeviceFeatures2& features,
                    uint32_t physicalDeviceVersion,
                    const skgpu::VulkanExtensions& extensions,
                    GrProtected isProtected) {
    VkPhysicalDeviceProperties props;
    VkPhysicalDeviceMemoryProperties memProps;
    skia_rs_ganesh_vk_core_get_phys_dev_props(&vkInterface->fFunctions, physDev, &props, &memProps);
#if defined(GPU_TEST_UTILS)
    this->setDeviceName(props.deviceName);
#endif
    SkASSERT(physicalDeviceVersion <= props.apiVersion);
    fYcbcrInfos.push_back(skgpu::VulkanYcbcrConversionInfo());

    SkiaRsVkCapsInitInput inp{};
    inp.vendor_id = props.vendorID; inp.device_id = props.deviceID; inp.driver_version = props.driverVersion;
    inp.max_vertex_input_attributes = props.limits.maxVertexInputAttributes;
    inp.standard_sample_locations = SkToBool(props.limits.standardSampleLocations);
    inp.max_image_dimension_2d = props.limits.maxImageDimension2D;
    inp.max_push_constants_size = props.limits.maxPushConstantsSize;
    inp.optimal_buffer_copy_row_pitch_alignment = props.limits.optimalBufferCopyRowPitchAlignment;
    inp.max_descriptor_set_input_attachments = props.limits.maxDescriptorSetInputAttachments;
    inp.max_sampler_anisotropy = props.limits.maxSamplerAnisotropy;
    inp.max_draw_indirect_count = props.limits.maxDrawIndirectCount;
    inp.max_per_stage_descriptor_sampled_images = props.limits.maxPerStageDescriptorSampledImages;
    inp.max_per_stage_descriptor_samplers = props.limits.maxPerStageDescriptorSamplers;
    inp.feature_dual_src_blend = SkToBool(features.features.dualSrcBlend);
    inp.feature_draw_indirect_first_instance = SkToBool(features.features.drawIndirectFirstInstance);
    inp.feature_multi_draw_indirect = SkToBool(features.features.multiDrawIndirect);
    inp.has_swapchain_ext = extensions.hasExtension(VK_KHR_SWAPCHAIN_EXTENSION_NAME, 1);
#ifdef SK_BUILD_FOR_ANDROID
    inp.has_android_ahb_ext = extensions.hasExtension(
            VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2);
#endif
    inp.has_drm_format_modifier_ext = extensions.hasExtension(VK_EXT_IMAGE_DRM_FORMAT_MODIFIER_EXTENSION_NAME, 1);
    inp.has_conservative_raster_ext = extensions.hasExtension(VK_EXT_CONSERVATIVE_RASTERIZATION_EXTENSION_NAME, 1);
    inp.has_blend_op_advanced_ext = extensions.hasExtension(VK_EXT_BLEND_OPERATION_ADVANCED_EXTENSION_NAME, 2);
    inp.is_protected = (isProtected == GrProtected::kYes);
    inp.allow_msaa_on_imagination = contextOptions.fAllowMSAAOnImagination;
    inp.allow_discardable_msaa_on_imagination = contextOptions.fAllowDiscardableMSAAOnImagination;
    inp.max_cached_vulkan_secondary_command_buffers = contextOptions.fMaxCachedVulkanSecondaryCommandBuffers;
    inp.disable_driver_correctness_workarounds = contextOptions.fDisableDriverCorrectnessWorkarounds;
#if defined(SK_BUILD_FOR_WIN)
    inp.is_win = true;
#endif
#if defined(SK_BUILD_FOR_ANDROID)
    inp.is_android = true;
    char sdkStr[PROP_VALUE_MAX];
    inp.android_api_version = __system_property_get("ro.build.version.sdk", sdkStr) ? atoi(sdkStr) : 0;
#endif
#if defined(SK_BUILD_FOR_UNIX)
    inp.is_unix = true;
#endif

    std::array<uint32_t, VK_MAX_MEMORY_TYPES> memFlags{};
    uint32_t memCount = std::min<uint32_t>(memProps.memoryTypeCount, VK_MAX_MEMORY_TYPES);
    for (uint32_t i = 0; i < memCount; ++i) { memFlags[i] = memProps.memoryTypes[i].propertyFlags; }

    SkiaRsVkCapsResolved r{};
    std::array<SkiaRsVkFormatInitResult, kNumVkFormats> fmtResults{};
    std::array<uint32_t, kGrColorTypeCnt> ctTable{};
    uint32_t preferredStencil = 0;
    skia_rs_ganesh_vk_core_init_caps_all(
            &vkInterface->fFunctions, physDev, features.pNext, memFlags.data(), memCount, &inp,
            contextOptions.fAllowMSAAOnNewIntel, &r, fmtResults.data(), fmtResults.size(),
            ctTable.data(), ctTable.size(), &preferredStencil);

    // Apply GrCaps
    fMipmapSupport = r.mipmap_support; fAnisoSupport = r.aniso_support;
    fNPOTTextureTileSupport = r.npot_texture_tile_support;
    fReuseScratchTextures = r.reuse_scratch_textures; fReuseScratchBuffers = r.reuse_scratch_buffers;
    fGpuTracingSupport = r.gpu_tracing_support; fOversizedStencilSupport = r.oversized_stencil_support;
    fDrawInstancedSupport = r.draw_instanced_support; fSemaphoreSupport = r.semaphore_support;
    fBackendSemaphoreSupport = r.backend_semaphore_support;
    fFinishedProcAsyncCallbackSupport = r.finished_proc_async_callback_support;
    fCrossContextTextureSupport = r.cross_context_texture_support;
    fHalfFloatVertexAttributeSupport = r.half_float_vertex_attribute_support;
    fReadPixelsRowBytesSupport = r.read_pixels_row_bytes_support;
    fWritePixelsRowBytesSupport = r.write_pixels_row_bytes_support;
    fTransferFromBufferToTextureSupport = r.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = r.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = r.transfer_from_buffer_to_buffer_support;
    fDynamicStateArrayGeometryProcessorTextureSupport = r.dynamic_state_array_gp_texture_support;
    fTextureBarrierSupport = r.texture_barrier_support;
    fSupportsAHardwareBufferImages = r.supports_ahardware_buffer_images;
    fSupportsProtectedContent = r.supports_protected_content;
    fPreferDiscardableMSAAAttachment = r.prefer_discardable_msaa_attachment;
    fPreferFullscreenClears = r.prefer_fullscreen_clears;
    fDiscardStencilValuesAfterRenderPass = r.discard_stencil_values_after_render_pass;
    fClearsAreFasterThanLoads = r.clears_are_faster_than_loads;
    fNativeDrawIndirectSupport = r.native_draw_indirect_support;
    fMaxVertexAttributes = r.max_vertex_attributes; fSampleLocationsSupport = r.sample_locations_support;
    fConservativeRasterSupport = r.conservative_raster_support; fWireframeSupport = r.wireframe_support;
    fMaxRenderTargetSize = r.max_render_target_size; fMaxTextureSize = r.max_texture_size;
    fMaxPreferredRenderTargetSize = r.max_preferred_render_target_size;
    fMaxPushConstantsSize = r.max_push_constants_size;
    fTransferBufferRowBytesAlignment = r.transfer_buffer_row_bytes_alignment;
    fBufferMapThreshold = r.buffer_map_threshold; fMapBufferFlags = r.map_buffer_flags;
    fBlendEquationSupport = static_cast<BlendEquationSupport>(r.blend_equation_support);
    fShouldCollapseSrcOverToSrcWhenAble = r.should_collapse_src_over_to_src_when_able;
    fEnforceImageFootprintFitsIn32Bits = r.enforce_image_footprint_fits_in_32_bits;
    fAvoidWritePixelsFastPath = r.avoid_write_pixels_fast_path;

    // Apply GrShaderCaps
    GrShaderCaps* sc = fShaderCaps.get();
    sc->fVersionDeclString = "#version 330\n";
    sc->fMustDeclareFragmentFrontFacing = r.shader_must_declare_fragment_front_facing;
    sc->fFlatInterpolationSupport = r.shader_flat_interpolation_support;
    sc->fPreferFlatInterpolation = r.shader_prefer_flat_interpolation;
    sc->fSampleMaskSupport = r.shader_sample_mask_support;
    sc->fShaderDerivativeSupport = r.shader_derivative_support;
    sc->fExplicitTextureLodSupport = r.shader_explicit_texture_lod_support;
    sc->fDualSourceBlendingSupport = r.shader_dual_source_blending_support;
    sc->fIntegerSupport = r.shader_integer_support;
    sc->fNonsquareMatrixSupport = r.shader_nonsquare_matrix_support;
    sc->fInverseHyperbolicSupport = r.shader_inverse_hyperbolic_support;
    sc->fVertexIDSupport = r.shader_vertex_id_support; sc->fInfinitySupport = r.shader_infinity_support;
    sc->fNonconstantArrayIndexSupport = r.shader_nonconstant_array_index_support;
    sc->fBitManipulationSupport = r.shader_bit_manipulation_support;
    sc->fFloatIs32Bits = r.shader_float_is_32_bits; sc->fHalfIs32Bits = r.shader_half_is_32_bits;
    sc->fMaxFragmentSamplers = r.shader_max_fragment_samplers;
    sc->fAdvBlendEqInteraction = static_cast<GrShaderCaps::AdvBlendEqInteraction>(r.shader_adv_blend_eq_interaction);
    sc->fPerlinNoiseRoundingFix = r.shader_perlin_noise_rounding_fix;
    sc->fAtan2ImplementedAsAtanYOverX = r.shader_atan2_implemented_as_atan_y_over_x;
    sc->fRewriteMatrixVectorMultiply = r.shader_rewrite_matrix_vector_multiply;
    sc->fCannotUseRelaxedPrecisionOnImageSample = r.shader_cannot_use_relaxed_precision_on_image_sample;

    // Apply GrVkCaps
    fMustSyncCommandBuffersWithQueue = r.must_sync_command_buffers_with_queue;
    fSleepAfterLostDeviceWait = r.sleep_after_lost_device_wait;
    fShouldAlwaysUseDedicatedImageMemory = r.should_always_use_dedicated_image_memory;
    fAvoidUpdateBuffers = r.avoid_update_buffers; fSupportsSwapchain = r.supports_swapchain;
    fSupportsAndroidHWBExternalMemory = r.supports_android_hwb_external_memory;
    fSupportsYcbcrConversion = r.supports_ycbcr_conversion;
    fSupportsDRMFormatModifiers = r.supports_drm_format_modifiers;
    fSupportsDeviceFaultInfo = r.supports_device_fault_info;
    fSupportsFrameBoundary = r.supports_frame_boundary;
    fSupportsPipelineCreationCacheControl = r.supports_pipeline_creation_cache_control;
    fPreferPrimaryOverSecondaryCommandBuffers = r.prefer_primary_over_secondary_command_buffers;
    fMustInvalidatePrimaryCmdBufferStateAfterClearAttachments =
            r.must_invalidate_primary_cmd_buffer_state_after_clear_attachments;
    fGpuOnlyBuffersMorePerformant = r.gpu_only_buffers_more_performant;
    fShouldPersistentlyMapCpuToGpuBuffers = r.should_persistently_map_cpu_to_gpu_buffers;
    fMaxPerPoolCachedSecondaryCommandBuffers = r.max_per_pool_cached_secondary_command_buffers;
    fMaxInputAttachmentDescriptors = r.max_input_attachment_descriptors;
    fMaxSamplerAnisotropy = r.max_sampler_anisotropy;
    fMustLoadFullImageWithDiscardableMSAA = r.must_load_full_image_with_discardable_msaa;
    fSupportsDiscardableMSAAForDMSAA = r.supports_discardable_msaa_for_dmsaa;
    fSupportsMemorylessAttachments = r.supports_memoryless_attachments;
    fMustLeakDescriptorPoolOnError = r.must_leak_descriptor_pool_on_error;
    fMaxDrawIndirectDrawCount = r.max_draw_indirect_draw_count;
    SkASSERT(!fNativeDrawIndirectSupport || fMaxDrawIndirectDrawCount == 1 || features.features.multiDrawIndirect);

    // Populate FormatTable, ColorTypeToFormatTable, PreferredStencilFormat
    for (size_t i = 0; i < kNumVkFormats; ++i) {
        auto& dst = fFormatTable[i];
        const auto& src = fmtResults[i];
        dst.fOptimalFlags = src.optimal_flags;
        dst.fLinearFlags = src.linear_flags;
        for (uint32_t s = 0; s < src.sample_count_len; ++s) {
            dst.fColorSampleCounts.push_back(src.sample_counts[s]);
        }
        if (src.color_type_info_len > 0) {
            dst.fColorTypeInfoCount = static_cast<int>(src.color_type_info_len);
            dst.fColorTypeInfos = std::make_unique<ColorTypeInfo[]>(src.color_type_info_len);
            for (uint32_t j = 0; j < src.color_type_info_len; ++j) {
                const auto& sp = src.color_type_infos[j];
                dst.fColorTypeInfos[j] = {
                        static_cast<GrColorType>(sp.color_type),
                        static_cast<GrColorType>(sp.transfer_color_type),
                        sp.flags,
                        swizzle_from_key(sp.read_swizzle_key),
                        swizzle_from_key(sp.write_swizzle_key),
                };
            }
        }
    }
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        fColorTypeToFormatTable[i] = static_cast<VkFormat>(ctTable[i]);
    }
    fPreferredStencilFormat = static_cast<VkFormat>(preferredStencil);
    this->finishInitialization(contextOptions);
}

const GrVkCaps::FormatInfo& GrVkCaps::getFormatInfo(VkFormat format) const {
    return const_cast<GrVkCaps*>(this)->getFormatInfo(format);
}
GrVkCaps::FormatInfo& GrVkCaps::getFormatInfo(VkFormat format) {
    int32_t idx = skia_rs_ganesh_vk_core_vk_format_table_index(static_cast<uint32_t>(format));
    if (idx >= 0 && static_cast<size_t>(idx) < kNumVkFormats) {
        return fFormatTable[idx];
    }
    static FormatInfo kInvalidFormat;
    return kInvalidFormat;
}

bool GrVkCaps::canCopyImage(VkFormat df, int ds, bool dy, VkFormat sf, int ss, bool sy) const {
    return skia_rs_ganesh_vk_core_can_copy_image(
            static_cast<uint32_t>(df), ds, dy, static_cast<uint32_t>(sf), ss, sy);
}
bool GrVkCaps::canCopyAsBlit(VkFormat df, int ds, bool dl, bool dy,
                             VkFormat sf, int ss, bool sl, bool sy) const {
    return skia_rs_ganesh_vk_core_can_copy_as_blit(
            this->formatCanBeDstofBlit(df, dl), this->formatCanBeSrcofBlit(sf, sl), ds, dy, ss, sy);
}
bool GrVkCaps::canCopyAsResolve(VkFormat df, int ds, bool dy, VkFormat sf, int ss, bool sy) const {
    return skia_rs_ganesh_vk_core_can_copy_as_resolve(
            static_cast<uint32_t>(df), ds, dy, static_cast<uint32_t>(sf), ss, sy);
}

bool GrVkCaps::onCanCopySurface(const GrSurfaceProxy* dst, const SkIRect& dstRect,
                                const GrSurfaceProxy* src, const SkIRect& srcRect) const {
    SkiaRsVkCanCopySurfaceInput inp{};
    inp.dst_is_protected = (dst->isProtected() == GrProtected::kYes);
    inp.src_is_protected = (src->isProtected() == GrProtected::kYes);
    if (auto* rt = dst->asRenderTargetProxy()) {
        inp.dst_is_rt = true;
        inp.dst_wraps_secondary_cb = rt->wrapsVkSecondaryCB();
        inp.dst_is_texture = SkToBool(dst->asTextureProxy());
        inp.dst_supports_vk_input_attachment = rt->supportsVkInputAttachment();
        inp.dst_num_samples = rt->numSamples();
    }
    if (auto* rt = src->asRenderTargetProxy()) {
        inp.src_is_rt = true;
        inp.src_wraps_secondary_cb = rt->wrapsVkSecondaryCB();
        inp.src_is_texture = SkToBool(src->asTextureProxy());
        inp.src_supports_vk_input_attachment = rt->supportsVkInputAttachment();
        inp.src_num_samples = rt->numSamples();
    }
    if (auto y = GrBackendFormats::GetVkYcbcrConversionInfo(dst->backendFormat())) {
        inp.dst_has_ycbcr = y->isValid();
    }
    if (auto y = GrBackendFormats::GetVkYcbcrConversionInfo(src->backendFormat())) {
        inp.src_has_ycbcr = y->isValid();
    }
    VkFormat df = VK_FORMAT_UNDEFINED, sf = VK_FORMAT_UNDEFINED;
    SkAssertResult(GrBackendFormats::AsVkFormat(dst->backendFormat(), &df));
    SkAssertResult(GrBackendFormats::AsVkFormat(src->backendFormat(), &sf));
    inp.dst_format = static_cast<uint32_t>(df);
    inp.src_format = static_cast<uint32_t>(sf);
    inp.dst_can_be_blit_dst = this->formatCanBeDstofBlit(df, false);
    inp.src_can_be_blit_src = this->formatCanBeSrcofBlit(sf, false);
    inp.copy_scales = (srcRect.size() != dstRect.size());
    inp.prefer_discardable_msaa_attachment = this->preferDiscardableMSAAAttachment();
    return skia_rs_ganesh_vk_core_can_copy_surface(&inp);
}

static bool backend_format_is_external(const GrBackendFormat& format) {
    const auto* ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(format);
    SkASSERT(ycbcr);
    return ycbcr->isValid() && ycbcr->hasExternalFormat();
}

bool GrVkCaps::isFormatSRGB(const GrBackendFormat& f) const {
    VkFormat vf;
    return GrBackendFormats::AsVkFormat(f, &vf) && !backend_format_is_external(f) &&
           skia_rs_ganesh_vk_core_format_is_srgb(static_cast<uint32_t>(vf));
}
bool GrVkCaps::isFormatTexturable(const GrBackendFormat& f, GrTextureType) const {
    VkFormat vf;
    if (!GrBackendFormats::AsVkFormat(f, &vf)) return false;
    return backend_format_is_external(f) || this->isVkFormatTexturable(vf);
}
bool GrVkCaps::isVkFormatTexturable(VkFormat f) const {
    return SkToBool(FormatInfo::kTexturable_Flag & this->getFormatInfo(f).fOptimalFlags);
}
bool GrVkCaps::isFormatAsColorTypeRenderable(GrColorType ct, const GrBackendFormat& f, int sc) const {
    VkFormat vf;
    return this->isFormatRenderable(f, sc) && GrBackendFormats::AsVkFormat(f, &vf) &&
           SkToBool(this->getFormatInfo(vf).colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag);
}
bool GrVkCaps::isFormatRenderable(const GrBackendFormat& f, int sc) const {
    VkFormat vf;
    return GrBackendFormats::AsVkFormat(f, &vf) && this->isFormatRenderable(vf, sc);
}
bool GrVkCaps::isFormatRenderable(VkFormat f, int sc) const {
    return sc <= this->maxRenderTargetSampleCount(f);
}
int GrVkCaps::getRenderTargetSampleCount(int req, const GrBackendFormat& f) const {
    VkFormat vf;
    return GrBackendFormats::AsVkFormat(f, &vf) ? this->getRenderTargetSampleCount(req, vf) : 0;
}
int GrVkCaps::getRenderTargetSampleCount(int req, VkFormat f) const {
    const auto& c = this->getFormatInfo(f).fColorSampleCounts;
    return skia_rs_ganesh_vk_core_resolve_rt_sample_count(req, c.data(), c.size());
}
int GrVkCaps::maxRenderTargetSampleCount(const GrBackendFormat& f) const {
    VkFormat vf;
    return GrBackendFormats::AsVkFormat(f, &vf) ? this->maxRenderTargetSampleCount(vf) : 0;
}
int GrVkCaps::maxRenderTargetSampleCount(VkFormat f) const {
    const auto& c = this->getFormatInfo(f).fColorSampleCounts;
    return skia_rs_ganesh_vk_core_max_rt_sample_count(c.data(), c.size());
}

GrCaps::SupportedWrite GrVkCaps::supportedWritePixelsColorType(
        GrColorType surfaceCT, const GrBackendFormat& fmt, GrColorType) const {
    VkFormat vf;
    if (!GrBackendFormats::AsVkFormat(fmt, &vf)) return {GrColorType::kUnknown, 0};
    auto r = skia_rs_ganesh_vk_core_supported_write_pixels_color_type(
            static_cast<uint32_t>(surfaceCT), static_cast<uint32_t>(vf),
            backend_format_is_external(fmt), this->isVkFormatTexturable(vf));
    return {static_cast<GrColorType>(r.color_type), r.offset_alignment};
}

GrCaps::SurfaceReadPixelsSupport GrVkCaps::surfaceSupportsReadPixels(const GrSurface* s) const {
    auto tex = static_cast<const GrVkTexture*>(s->asTexture());
    auto img = tex ? tex->textureImage() : nullptr;
    auto rt = s->asRenderTarget();
    return static_cast<SurfaceReadPixelsSupport>(skia_rs_ganesh_vk_core_surface_supports_read_pixels(
            s->isProtected(), tex != nullptr, img != nullptr,
            img ? img->ycbcrConversionInfo().isValid() : false,
            img ? static_cast<uint32_t>(img->imageFormat()) : 0u,
            rt != nullptr, rt ? rt->numSamples() : 0));
}

GrColorType GrVkCaps::transferColorType(VkFormat vf, GrColorType surfaceCT) const {
    const auto& info = this->getFormatInfo(vf);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == surfaceCT) {
            return info.fColorTypeInfos[i].fTransferColorType;
        }
    }
    return GrColorType::kUnknown;
}

bool GrVkCaps::onSurfaceSupportsWritePixels(const GrSurface* s) const {
    auto rt = s->asRenderTarget();
    auto tex = static_cast<const GrVkTexture*>(s->asTexture());
    auto img = tex ? tex->textureImage() : nullptr;
    return skia_rs_ganesh_vk_core_surface_supports_write_pixels(
            rt != nullptr, rt ? rt->numSamples() : 0, tex != nullptr, img != nullptr,
            img ? img->ycbcrConversionInfo().isValid() : false);
}

bool GrVkCaps::onAreColorTypeAndFormatCompatible(GrColorType ct, const GrBackendFormat& f) const {
    VkFormat vf;
    if (!GrBackendFormats::AsVkFormat(f, &vf)) return false;
    const auto* ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(f);
    SkASSERT(ycbcr);
    return skia_rs_ganesh_vk_core_are_color_type_and_format_compatible(
            static_cast<uint32_t>(ct), static_cast<uint32_t>(vf),
            ycbcr->isValid(), ycbcr->hasExternalFormat(), this->isVkFormatTexturable(vf));
}

GrBackendFormat GrVkCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    VkFormat f = this->getFormatFromColorType(ct);
    return f == VK_FORMAT_UNDEFINED ? GrBackendFormat{} : GrBackendFormats::MakeVk(f);
}
bool GrVkCaps::onSupportsDynamicMSAA(const GrRenderTargetProxy* rt) const {
    return skia_rs_ganesh_vk_core_supports_dynamic_msaa(
            this->supportsDiscardableMSAAForDMSAA(), rt->supportsVkInputAttachment(), rt->numSamples());
}
size_t GrVkCaps::maxStencilBytesPerBlock() const {
    return skgpu::VkFormatBytesPerBlock(fPreferredStencilFormat);
}
bool GrVkCaps::renderTargetSupportsDiscardableMSAA(const GrVkRenderTarget* rt) const {
    auto* resolve = rt->resolveAttachment();
    return skia_rs_ganesh_vk_core_rt_supports_discardable_msaa(
            resolve != nullptr, resolve ? resolve->supportsInputAttachmentUsage() : false,
            rt->numSamples(), this->preferDiscardableMSAAAttachment(),
            this->supportsDiscardableMSAAForDMSAA());
}
bool GrVkCaps::programInfoWillUseDiscardableMSAA(const GrProgramInfo& pi) const {
    return skia_rs_ganesh_vk_core_program_info_uses_discardable_msaa(
            pi.targetHasVkResolveAttachmentWithInput(), pi.numSamples(), pi.targetsNumSamples(),
            this->preferDiscardableMSAAAttachment(), this->supportsDiscardableMSAAForDMSAA());
}

GrBackendFormat GrVkCaps::getBackendFormatFromCompressionType(SkTextureCompressionType comp) const {
    auto f = static_cast<VkFormat>(skia_rs_ganesh_vk_core_compression_type_to_vk_format(
            static_cast<uint32_t>(comp),
            this->isVkFormatTexturable(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK),
            this->isVkFormatTexturable(VK_FORMAT_BC1_RGB_UNORM_BLOCK),
            this->isVkFormatTexturable(VK_FORMAT_BC1_RGBA_UNORM_BLOCK)));
    return f == VK_FORMAT_UNDEFINED ? GrBackendFormat{} : GrBackendFormats::MakeVk(f);
}

skgpu::Swizzle GrVkCaps::onGetReadSwizzle(const GrBackendFormat& f, GrColorType ct) const {
    VkFormat vf;
    SkAssertResult(GrBackendFormats::AsVkFormat(f, &vf));
    if (backend_format_is_external(f)) return skgpu::Swizzle{"rgba"};
    const auto& info = this->getFormatInfo(vf);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) return info.fColorTypeInfos[i].fReadSwizzle;
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d).", (int)ct, (int)vf);
    return {};
}
skgpu::Swizzle GrVkCaps::getWriteSwizzle(const GrBackendFormat& f, GrColorType ct) const {
    VkFormat vf;
    SkAssertResult(GrBackendFormats::AsVkFormat(f, &vf));
    const auto& info = this->getFormatInfo(vf);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) return info.fColorTypeInfos[i].fWriteSwizzle;
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d).", (int)ct, (int)vf);
    return {};
}

GrDstSampleFlags GrVkCaps::onGetDstSampleFlagsForProxy(const GrRenderTargetProxy* rt) const {
    return static_cast<GrDstSampleFlags>(skia_rs_ganesh_vk_core_dst_sample_flags_for_proxy(
            rt->numSamples(), SkToBool(rt->asTextureProxy()), rt->supportsVkInputAttachment()));
}
uint64_t GrVkCaps::computeFormatKey(const GrBackendFormat& f) const {
    VkFormat vf;
    SkAssertResult(GrBackendFormats::AsVkFormat(f, &vf));
    return static_cast<uint64_t>(vf);
}
GrCaps::SupportedRead GrVkCaps::onSupportedReadPixelsColorType(
        GrColorType srcCT, const GrBackendFormat& srcFmt, GrColorType) const {
    VkFormat vf;
    if (!GrBackendFormats::AsVkFormat(srcFmt, &vf)) return {GrColorType::kUnknown, 0};
    auto r = skia_rs_ganesh_vk_core_supported_read_pixels_color_type(
            static_cast<uint32_t>(srcCT), static_cast<uint32_t>(vf),
            static_cast<uint32_t>(GrBackendFormatToCompressionType(srcFmt)),
            this->isVkFormatTexturable(vf));
    return {static_cast<GrColorType>(r.color_type), r.offset_alignment};
}

int GrVkCaps::getFragmentUniformBinding() const {
    return skia_rs_ganesh_vk_core_fragment_uniform_binding();
}
int GrVkCaps::getFragmentUniformSet() const {
    return skia_rs_ganesh_vk_core_fragment_uniform_set();
}

void GrVkCaps::addExtraSamplerKey(skgpu::KeyBuilder* b, GrSamplerState ss,
                                  const GrBackendFormat& fmt) const {
    const auto* ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(fmt);
    if (!ycbcr) return;
    GrVkSampler::Key key = GrVkSampler::GenerateKey(ss, *ycbcr);
    constexpr size_t n = (sizeof(key) + 3) / 4;
    uint32_t tmp[n];
    memcpy(tmp, &key, sizeof(key));
    for (size_t i = 0; i < n; ++i) b->add32(tmp[i]);
}

GrProgramDesc GrVkCaps::makeDesc(GrRenderTarget* rt, const GrProgramInfo& pi,
                                 ProgramDescOverrideFlags overrideFlags) const {
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, pi, *this);
    skgpu::KeyBuilder b(desc.key());
    b.add32(GrVkGpu::kShader_PersistentCacheKeyType);

    auto plan = skia_rs_ganesh_vk_core_plan_program_desc_rp(
            static_cast<uint32_t>(pi.renderPassBarriers()),
            pi.targetHasVkResolveAttachmentWithInput(), pi.numSamples(), pi.targetsNumSamples(),
            static_cast<uint32_t>(pi.colorLoadOp()), static_cast<uint32_t>(overrideFlags),
            this->preferDiscardableMSAAAttachment(), this->supportsDiscardableMSAAForDMSAA());
    auto selfDep = static_cast<GrVkRenderPass::SelfDependencyFlags>(plan.self_dep_flags);
    auto loadRes = static_cast<GrVkRenderPass::LoadFromResolve>(plan.load_from_resolve);
    if (rt) {
        auto* vkRT = static_cast<GrVkRenderTarget*>(rt);
        auto rp = vkRT->getSimpleRenderPass(
                plan.needs_resolve, pi.needsStencil() || pi.isStencilEnabled(), selfDep, loadRes);
        SkASSERT(rp);
        rp->genKey(&b);
    } else {
        GrVkRenderPass::AttachmentsDescriptor ad;
        GrVkRenderPass::AttachmentFlags af;
        GrVkRenderTarget::ReconstructAttachmentsDescriptor(*this, pi, &ad, &af);
        GrVkRenderPass::GenKey(&b, af, ad, selfDep, loadRes, 0);
    }
    pi.nonGLStencilSettings().genKey(&b, true);
    pi.pipeline().genKey(&b, *this);
    b.add32(pi.numSamples());
    b.add32(pi.primitiveTypeKey());
    b.flush();
    return desc;
}

GrInternalSurfaceFlags GrVkCaps::getExtraSurfaceFlagsForDeferredRT() const {
    return GrInternalSurfaceFlags::kVkRTSupportsInputAttachment;
}
VkShaderStageFlags GrVkCaps::getPushConstantStageFlags() const {
    return static_cast<VkShaderStageFlags>(skia_rs_ganesh_vk_core_push_constant_stage_flags());
}
GrVkCaps::IntelGPUType GrVkCaps::GetIntelGPUType(uint32_t deviceID) {
    return static_cast<IntelGPUType>(skia_rs_ganesh_vk_core_get_intel_gpu_type(deviceID));
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrVkCaps::getTestingCombinations() const {
    std::array<SkiaRsVkTestingCombination, 32> raw{};
    size_t n = skia_rs_ganesh_vk_core_testing_combinations(raw.data(), raw.size());
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(n);
    for (size_t i = 0; i < n; ++i) {
        combos.push_back({static_cast<GrColorType>(raw[i].color_type),
                          GrBackendFormats::MakeVk(static_cast<VkFormat>(raw[i].vk_format))});
    }
    return combos;
}
#endif
