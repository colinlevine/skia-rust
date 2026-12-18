/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-d3d-core` (P6B.5: 16 Ganesh Direct3D 12 core files:
// GrD3DCaps, GrD3DBackendSurface, GrD3DBackendSemaphore, GrD3DAttachment, GrD3DBuffer,
// GrD3DTexture, GrD3DTextureRenderTarget, GrD3DTextureResource, GrD3DCpuDescriptorManager,
// GrD3DDescriptorHeap, GrD3DDescriptorTableManager, GrD3DRootSignature,
// GrD3DAMDMemoryAllocator, GrD3DTypesMinimal, GrD3DTypesPriv, GrD3DUtil).

#include "include/core/SkRefCnt.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/d3d/GrD3DBackendContext.h"
#include "include/gpu/ganesh/d3d/GrD3DBackendSemaphore.h"
#include "include/gpu/ganesh/d3d/GrD3DBackendSurface.h"
#include "include/gpu/ganesh/d3d/GrD3DTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "include/private/gpu/ganesh/GrD3DTypesMinimal.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrBackendSemaphorePriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrSPIRVUniformHandler.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#include "src/gpu/ganesh/d3d/GrD3DAMDMemoryAllocator.h"
#include "src/gpu/ganesh/d3d/GrD3DAttachment.h"
#include "src/gpu/ganesh/d3d/GrD3DBackendSurfacePriv.h"
#include "src/gpu/ganesh/d3d/GrD3DBuffer.h"
#include "src/gpu/ganesh/d3d/GrD3DCaps.h"
#include "src/gpu/ganesh/d3d/GrD3DCpuDescriptorManager.h"
#include "src/gpu/ganesh/d3d/GrD3DDescriptorHeap.h"
#include "src/gpu/ganesh/d3d/GrD3DDescriptorTableManager.h"
#include "src/gpu/ganesh/d3d/GrD3DGpu.h"
#include "src/gpu/ganesh/d3d/GrD3DRenderTarget.h"
#include "src/gpu/ganesh/d3d/GrD3DResourceState.h"
#include "src/gpu/ganesh/d3d/GrD3DRootSignature.h"
#include "src/gpu/ganesh/d3d/GrD3DTexture.h"
#include "src/gpu/ganesh/d3d/GrD3DTextureRenderTarget.h"
#include "src/gpu/ganesh/d3d/GrD3DTextureResource.h"
#include "src/gpu/ganesh/d3d/GrD3DTypesPriv.h"
#include "src/gpu/ganesh/d3d/GrD3DUtil.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_d3d_core.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <memory>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace {

// Compile-time ABI checks against Windows SDK D3D12/DXGI and Skia Ganesh constants.
static_assert(static_cast<uint32_t>(DXGI_FORMAT_UNKNOWN) == 0);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R32G32B32A32_FLOAT) == 2);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16G16B16A16_FLOAT) == 10);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16G16B16A16_UNORM) == 11);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_D32_FLOAT_S8X24_UINT) == 20);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R10G10B10A2_UNORM) == 24);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R8G8B8A8_UNORM) == 28);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB) == 29);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16G16_FLOAT) == 34);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16G16_UNORM) == 35);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_D24_UNORM_S8_UINT) == 45);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R8G8_UNORM) == 49);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16_FLOAT) == 54);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R16_UNORM) == 56);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_R8_UNORM) == 61);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_BC1_UNORM) == 71);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_B5G6R5_UNORM) == 85);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_B8G8R8A8_UNORM) == 87);
static_assert(static_cast<uint32_t>(DXGI_FORMAT_B4G4R4A4_UNORM) == 115);

static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE) == 0x200);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_RENDER_TARGET) == 0x4000);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_BLENDABLE) == 0x8000);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_DEPTH_STENCIL) == 0x10000);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE) == 0x40000);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET) == 0x200000);
static_assert(static_cast<uint32_t>(D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW) ==
              0x2000000);

static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_COMMON) == 0);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_RENDER_TARGET) == 0x4);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_DEPTH_WRITE) == 0x10);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_COPY_DEST) == 0x400);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_RESOLVE_DEST) == 0x1000);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_STATE_GENERIC_READ) == 0xAC3);
static_assert(static_cast<uint32_t>(D3D12_HEAP_TYPE_DEFAULT) == 1);
static_assert(static_cast<uint32_t>(D3D12_HEAP_TYPE_UPLOAD) == 2);
static_assert(static_cast<uint32_t>(D3D12_HEAP_TYPE_READBACK) == 3);
static_assert(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT == 256);
static_assert(D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT == 512);
static_assert(kGrColorTypeCnt == 37);
static_assert(GrD3DCaps::kNumDxgiFormats == 15);
static_assert(GrSPIRVUniformHandler::kUniformDescriptorSet == 0);
static_assert(GrSPIRVUniformHandler::kSamplerTextureDescriptorSet == 1);

inline skgpu::Swizzle swizzle_from_key(uint16_t k) {
    static constexpr char kC[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t idx) -> char { return idx < 6 ? kC[idx] : 'r'; };
    return skgpu::Swizzle(
            ch(k & 0xfu), ch((k >> 4) & 0xfu), ch((k >> 8) & 0xfu), ch((k >> 12) & 0xfu));
}

inline GrColorFormatDesc color_desc_from_ffi(const GaneshD3dCoreColorFormatDesc& d) {
    if (!d.is_valid) {
        return GrColorFormatDesc::MakeInvalid();
    }
    auto enc = static_cast<GrColorTypeEncoding>(d.encoding);
    if (d.a_bits > 0) {
        return GrColorFormatDesc::MakeRGBA(d.r_bits, d.a_bits, enc);
    }
    if (d.b_bits > 0) {
        return GrColorFormatDesc::MakeRGB(d.r_bits, d.g_bits, d.b_bits, enc);
    }
    if (d.g_bits > 0) {
        return GrColorFormatDesc::MakeRG(d.r_bits, enc);
    }
    return GrColorFormatDesc::MakeR(d.r_bits, enc);
}

inline std::wstring wstring_from_utf16_buf(GaneshD3dCoreUtf16Buf buf) {
    std::wstring out;
    if (buf.ptr && buf.len > 0) {
        out.resize(buf.len);
        for (size_t i = 0; i < buf.len; ++i) {
            out[i] = static_cast<wchar_t>(buf.ptr[i]);
        }
    }
    skia_rs_ganesh_d3d_core_free_utf16(buf);
    return out;
}

inline void set_d3d_resource_label(ID3D12Resource* resource, const std::string& label) {
    SkASSERT(resource);
    if (!label.empty()) {
        GaneshD3dCoreUtf16Buf buf = skia_rs_ganesh_d3d_core_format_skia_label_utf16(
                reinterpret_cast<const uint8_t*>(label.data()), label.size());
        std::wstring wide = wstring_from_utf16_buf(buf);
        resource->SetName(wide.c_str());
    }
}

inline D3D12_RESOURCE_DESC resource_desc_from_plan(const GaneshD3dCoreTexture2dPlan& plan) {
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = static_cast<D3D12_RESOURCE_DIMENSION>(plan.dimension);
    desc.Alignment = plan.alignment;
    desc.Width = plan.width;
    desc.Height = plan.height;
    desc.DepthOrArraySize = plan.depth_or_array_size;
    desc.MipLevels = plan.mip_levels;
    desc.Format = static_cast<DXGI_FORMAT>(plan.format);
    desc.SampleDesc.Count = plan.sample_count;
    desc.SampleDesc.Quality = plan.sample_quality;
    desc.Layout = static_cast<D3D12_TEXTURE_LAYOUT>(plan.layout);
    desc.Flags = static_cast<D3D12_RESOURCE_FLAGS>(plan.flags);
    return desc;
}

inline GaneshD3dCoreTextureResourceMeta to_ffi_meta(const GrD3DTextureResourceInfo& info) {
    GaneshD3dCoreTextureResourceMeta m;
    m.resource_ptr = reinterpret_cast<uintptr_t>(info.fResource.get());
    m.resource_state = static_cast<uint32_t>(info.fResourceState);
    m.format = static_cast<uint32_t>(info.fFormat);
    m.sample_count = info.fSampleCount;
    m.level_count = info.fLevelCount;
    m.sample_quality_pattern = info.fSampleQualityPattern;
    m.is_protected = (info.fProtected == skgpu::Protected::kYes);
    return m;
}

static bool stencil_format_supported(ID3D12Device* device, DXGI_FORMAT format) {
    D3D12_FEATURE_DATA_FORMAT_SUPPORT formatSupportDesc = {};
    formatSupportDesc.Format = format;
    GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT, &formatSupportDesc, sizeof(formatSupportDesc)));
    return skia_rs_ganesh_d3d_core_caps_format_supports_depth_stencil(
            static_cast<uint32_t>(formatSupportDesc.Support1));
}

static bool multisample_count_supported(ID3D12Device* device, DXGI_FORMAT format, int sampleCount) {
    D3D12_FEATURE_DATA_MULTISAMPLE_QUALITY_LEVELS msqLevels = {};
    msqLevels.Format = format;
    msqLevels.SampleCount = sampleCount;
    msqLevels.Flags = D3D12_MULTISAMPLE_QUALITY_LEVELS_FLAG_NONE;
    GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
            D3D12_FEATURE_MULTISAMPLE_QUALITY_LEVELS, &msqLevels, sizeof(msqLevels)));
    return msqLevels.NumQualityLevels > 0;
}

}  // namespace

// ============================================================================
// 1. GrD3DUtil (`GrD3DUtil.cpp`)
// ============================================================================

bool GrDxgiFormatIsCompressed(DXGI_FORMAT format) {
    return skia_rs_ganesh_d3d_core_dxgi_format_is_compressed(static_cast<uint32_t>(format));
}

std::wstring GrD3DMultiByteToWide(const std::string& str) {
    GaneshD3dCoreUtf16Buf buf = skia_rs_ganesh_d3d_core_utf8_to_utf16(
            reinterpret_cast<const uint8_t*>(str.data()), str.size());
    return wstring_from_utf16_buf(buf);
}

// ============================================================================
// 2. GrD3DTypesPriv (`GrD3DTypesPriv.cpp`)
// ============================================================================

GrD3DSurfaceInfo GrD3DTextureResourceSpecToSurfaceInfo(const GrD3DTextureResourceSpec& d3dSpec,
                                                       uint32_t sampleCount,
                                                       uint32_t levelCount,
                                                       skgpu::Protected isProtected) {
    GaneshD3dCoreTextureResourceSpec spec;
    spec.format = static_cast<uint32_t>(d3dSpec.fFormat);
    spec.sample_quality_pattern = d3dSpec.fSampleQualityPattern;

    GaneshD3dCoreSurfaceInfo out = skia_rs_ganesh_d3d_core_spec_to_surface_info(
            spec, sampleCount, levelCount, isProtected == skgpu::Protected::kYes);

    GrD3DSurfaceInfo info;
    info.fSampleCount = out.sample_count;
    info.fLevelCount = out.level_count;
    info.fProtected = out.is_protected ? skgpu::Protected::kYes : skgpu::Protected::kNo;
    info.fFormat = static_cast<DXGI_FORMAT>(out.format);
    info.fSampleQualityPattern = out.sample_quality_pattern;
    return info;
}

// ============================================================================
// 3. GrD3DTypesMinimal (`GrD3DTypesMinimal.cpp`)
// ============================================================================

GrD3DBackendSurfaceInfo::GrD3DBackendSurfaceInfo(const GrD3DTextureResourceInfo& info,
                                                 sk_sp<GrD3DResourceState> state)
        : fTextureResourceInfo(new GrD3DTextureResourceInfo(info))
        , fResourceState(std::move(state)) {}

GrD3DBackendSurfaceInfo::~GrD3DBackendSurfaceInfo() = default;

GrD3DBackendSurfaceInfo::GrD3DBackendSurfaceInfo(const GrD3DBackendSurfaceInfo& that)
        : fTextureResourceInfo(new GrD3DTextureResourceInfo(*that.fTextureResourceInfo))
        , fResourceState(that.fResourceState) {}

GrD3DBackendSurfaceInfo& GrD3DBackendSurfaceInfo::operator=(const GrD3DBackendSurfaceInfo& that) {
    if (this != &that) {
        fTextureResourceInfo.reset(new GrD3DTextureResourceInfo(*that.fTextureResourceInfo));
        fResourceState = that.fResourceState;
    }
    return *this;
}

GrD3DBackendSurfaceInfo::GrD3DBackendSurfaceInfo(GrD3DBackendSurfaceInfo&&) = default;
GrD3DBackendSurfaceInfo& GrD3DBackendSurfaceInfo::operator=(GrD3DBackendSurfaceInfo&&) = default;

void GrD3DBackendSurfaceInfo::setResourceState(GrD3DResourceStateEnum resourceState) {
    SkASSERT(fResourceState);
    fResourceState->setResourceState(static_cast<D3D12_RESOURCE_STATES>(resourceState));
}

sk_sp<GrD3DResourceState> GrD3DBackendSurfaceInfo::getResourceState() const {
    SkASSERT(fResourceState);
    return fResourceState;
}

GrD3DTextureResourceInfo GrD3DBackendSurfaceInfo::snapTextureResourceInfo() const {
    return GrD3DTextureResourceInfo(
            *fTextureResourceInfo,
            static_cast<D3D12_RESOURCE_STATES>(fResourceState->getResourceState()));
}

bool GrD3DBackendSurfaceInfo::isProtected() const {
    SkASSERT(fTextureResourceInfo);
    return fTextureResourceInfo->fProtected == GrProtected::kYes;
}

#if defined(GPU_TEST_UTILS)
bool GrD3DBackendSurfaceInfo::operator==(const GrD3DBackendSurfaceInfo& that) const {
    return skia_rs_ganesh_d3d_core_backend_surface_equals(
            to_ffi_meta(*fTextureResourceInfo),
            to_ffi_meta(*that.fTextureResourceInfo),
            fResourceState == that.fResourceState);
}
#endif

// ============================================================================
// 4. GrD3DBackendSemaphore (`GrD3DBackendSemaphore.cpp`)
// ============================================================================

class GrD3DBackendSemaphoreData final : public GrBackendSemaphoreData {
public:
    GrD3DBackendSemaphoreData(const GrD3DFenceInfo& info) : fFenceInfo(info) {}

    GrD3DFenceInfo fenceInfo() const { return fFenceInfo; }

private:
    void copyTo(AnySemaphoreData& data) const override {
        data.emplace<GrD3DBackendSemaphoreData>(fFenceInfo);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kDirect3D; }
#endif

    GrD3DFenceInfo fFenceInfo;
};

static const GrD3DBackendSemaphoreData* get_and_cast_sem_data(const GrBackendSemaphore& sem) {
    auto data = GrBackendSemaphorePriv::GetBackendData(sem);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<const GrD3DBackendSemaphoreData*>(data);
}

namespace GrBackendSemaphores {

GrBackendSemaphore MakeD3D(const GrD3DFenceInfo& info) {
    return GrBackendSemaphorePriv::MakeGrBackendSemaphore<GrD3DBackendSemaphoreData>(
            GrBackendApi::kDirect3D, {info});
}

GrD3DFenceInfo GetD3DFenceInfo(const GrBackendSemaphore& sem) {
    SkASSERT(sem.backend() == GrBackendApi::kDirect3D);
    const GrD3DBackendSemaphoreData* data = get_and_cast_sem_data(sem);
    SkASSERT(data);
    return data->fenceInfo();
}

}  // namespace GrBackendSemaphores

// ============================================================================
// 5. GrD3DBackendSurface (`GrD3DBackendSurface.cpp`)
// ============================================================================

class GrD3DBackendFormatData final : public GrBackendFormatData {
public:
    GrD3DBackendFormatData(DXGI_FORMAT format) : fFormat(format) {}

    DXGI_FORMAT asDxgiFormat() const { return fFormat; }

private:
    SkTextureCompressionType compressionType() const override {
        return static_cast<SkTextureCompressionType>(
                skia_rs_ganesh_d3d_core_dxgi_format_compression_type(
                        static_cast<uint32_t>(fFormat)));
    }

    size_t bytesPerBlock() const override {
        return skia_rs_ganesh_d3d_core_dxgi_format_bytes_per_block(static_cast<uint32_t>(fFormat));
    }

    int stencilBits() const override {
        return skia_rs_ganesh_d3d_core_dxgi_format_stencil_bits(static_cast<uint32_t>(fFormat));
    }

    uint32_t channelMask() const override {
        return skia_rs_ganesh_d3d_core_dxgi_format_channels(static_cast<uint32_t>(fFormat));
    }

    GrColorFormatDesc desc() const override {
        return color_desc_from_ffi(
                skia_rs_ganesh_d3d_core_dxgi_format_color_desc(static_cast<uint32_t>(fFormat)));
    }

    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kDirect3D);
        if (auto otherD3D = static_cast<const GrD3DBackendFormatData*>(that)) {
            return fFormat == otherD3D->fFormat;
        }
        return false;
    }

    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        size_t len = 0;
        const char* name =
                skia_rs_ganesh_d3d_core_dxgi_format_name(static_cast<uint32_t>(fFormat), &len);
        return std::string(name, len);
#else
        return "";
#endif
    }

    void copyTo(AnyFormatData& formatData) const override {
        formatData.emplace<GrD3DBackendFormatData>(fFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kDirect3D; }
#endif

    DXGI_FORMAT fFormat;
};

static const GrD3DBackendFormatData* get_and_cast_data(const GrBackendFormat& format) {
    auto data = GrBackendSurfacePriv::GetBackendData(format);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<const GrD3DBackendFormatData*>(data);
}

namespace GrBackendFormats {

GrBackendFormat MakeD3D(DXGI_FORMAT format) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D, GrBackendApi::kDirect3D, GrD3DBackendFormatData(format));
}

DXGI_FORMAT AsDxgiFormat(const GrBackendFormat& format) {
    if (!format.isValid() || format.backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendFormat\n");
        return DXGI_FORMAT_UNKNOWN;
    }
    const GrD3DBackendFormatData* data = get_and_cast_data(format);
    SkASSERT(data);
    return data->asDxgiFormat();
}

}  // namespace GrBackendFormats

class GrD3DBackendTextureData final : public GrBackendTextureData {
public:
    GrD3DBackendTextureData(const GrD3DTextureResourceInfo& info, sk_sp<GrD3DResourceState> state)
            : fInfo(info, std::move(state)) {}

    GrD3DTextureResourceInfo snapTextureResourceInfo() const {
        return fInfo.snapTextureResourceInfo();
    }

    void setResourceState(GrD3DResourceStateEnum state) { fInfo.setResourceState(state); }

    sk_sp<GrD3DResourceState> getResourceState() const { return fInfo.getResourceState(); }

private:
    void copyTo(AnyTextureData& textureData) const override {
        textureData.emplace<GrD3DBackendTextureData>(this->snapTextureResourceInfo(),
                                                     this->getResourceState());
    }

    bool isProtected() const override { return false; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kDirect3D);
        if (auto otherD3D = static_cast<const GrD3DBackendTextureData*>(that)) {
            return fInfo == otherD3D->fInfo;
        }
        return false;
    }
#endif

    bool isSameTexture(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kDirect3D);
        if (auto otherD3D = static_cast<const GrD3DBackendTextureData*>(that)) {
            return fInfo.snapTextureResourceInfo().fResource ==
                   otherD3D->snapTextureResourceInfo().fResource;
        }
        return false;
    }

    GrBackendFormat getBackendFormat() const override {
        auto d3dInfo = this->snapTextureResourceInfo();
        return GrBackendFormats::MakeD3D(d3dInfo.fFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kDirect3D; }
#endif

    GrD3DBackendSurfaceInfo fInfo;
};

static const GrD3DBackendTextureData* get_and_cast_data(const GrBackendTexture& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<const GrD3DBackendTextureData*>(data);
}

static GrD3DBackendTextureData* get_and_cast_data(GrBackendTexture* texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<GrD3DBackendTextureData*>(data);
}

namespace GrBackendTextures {

GrBackendTexture MakeD3D(int width,
                         int height,
                         const GrD3DTextureResourceInfo& d3dInfo,
                         std::string_view label) {
    GrD3DBackendTextureData data(
            d3dInfo,
            sk_sp<GrD3DResourceState>(new GrD3DResourceState(
                    static_cast<D3D12_RESOURCE_STATES>(d3dInfo.fResourceState))));
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            width,
            height,
            label,
            skgpu::Mipmapped(
                    skia_rs_ganesh_d3d_core_backend_texture_is_mipmapped(d3dInfo.fLevelCount)),
            GrBackendApi::kDirect3D,
            GrTextureType::k2D,
            data);
}

GrBackendTexture MakeD3D(int width,
                         int height,
                         const GrD3DTextureResourceInfo& d3dInfo,
                         sk_sp<GrD3DResourceState> state,
                         std::string_view label) {
    return GrBackendSurfacePriv::MakeGrBackendTexture(
            width,
            height,
            label,
            skgpu::Mipmapped(
                    skia_rs_ganesh_d3d_core_backend_texture_is_mipmapped(d3dInfo.fLevelCount)),
            GrBackendApi::kDirect3D,
            GrTextureType::k2D,
            GrD3DBackendTextureData(d3dInfo, std::move(state)));
}

GrD3DTextureResourceInfo GetD3DTextureResourceInfo(const GrBackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendTexture\n");
        return {};
    }
    const GrD3DBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    return data->snapTextureResourceInfo();
}

void SetD3DResourceState(GrBackendTexture* tex, GrD3DResourceStateEnum state) {
    SkASSERT(tex);
    if (!tex->isValid() || tex->backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendTexture\n");
        return;
    }
    GrD3DBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    data->setResourceState(state);
}

sk_sp<GrD3DResourceState> GetD3DResourceState(const GrBackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendTexture\n");
        return nullptr;
    }
    const GrD3DBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    return data->getResourceState();
}

}  // namespace GrBackendTextures

class GrD3DBackendRenderTargetData final : public GrBackendRenderTargetData {
public:
    GrD3DBackendRenderTargetData(const GrD3DTextureResourceInfo& info,
                                 sk_sp<GrD3DResourceState> state)
            : fInfo(info, std::move(state)) {}

    GrD3DTextureResourceInfo snapTextureResourceInfo() const {
        return fInfo.snapTextureResourceInfo();
    }

    void setResourceState(GrD3DResourceStateEnum state) { fInfo.setResourceState(state); }

    sk_sp<GrD3DResourceState> getResourceState() const { return fInfo.getResourceState(); }

private:
    void copyTo(AnyRenderTargetData& rtData) const override {
        rtData.emplace<GrD3DBackendRenderTargetData>(this->snapTextureResourceInfo(),
                                                     this->getResourceState());
    }

    bool isProtected() const override { return false; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendRenderTargetData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kDirect3D);
        if (auto otherD3D = static_cast<const GrD3DBackendRenderTargetData*>(that)) {
            return fInfo == otherD3D->fInfo;
        }
        return false;
    }
#endif

    GrBackendFormat getBackendFormat() const override {
        auto d3dInfo = this->snapTextureResourceInfo();
        return GrBackendFormats::MakeD3D(d3dInfo.fFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kDirect3D; }
#endif

    GrD3DBackendSurfaceInfo fInfo;
};

static const GrD3DBackendRenderTargetData* get_and_cast_data(
        const GrBackendRenderTarget& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<const GrD3DBackendRenderTargetData*>(data);
}

static GrD3DBackendRenderTargetData* get_and_cast_data(GrBackendRenderTarget* texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kDirect3D);
    return static_cast<GrD3DBackendRenderTargetData*>(data);
}

namespace GrBackendRenderTargets {

GrBackendRenderTarget MakeD3D(int width, int height, const GrD3DTextureResourceInfo& d3dInfo) {
    GrD3DBackendRenderTargetData data(
            d3dInfo,
            sk_sp<GrD3DResourceState>(new GrD3DResourceState(
                    static_cast<D3D12_RESOURCE_STATES>(d3dInfo.fResourceState))));
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            skia_rs_ganesh_d3d_core_backend_rt_sample_count(d3dInfo.fSampleCount),
            0, /*stencilBits*/
            GrBackendApi::kDirect3D,
            false, /*framebufferOnly*/
            data);
}

GrBackendRenderTarget MakeD3D(int width,
                              int height,
                              const GrD3DTextureResourceInfo& d3dInfo,
                              sk_sp<GrD3DResourceState> state) {
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            skia_rs_ganesh_d3d_core_backend_rt_sample_count(d3dInfo.fSampleCount),
            0, /*stencilBits*/
            GrBackendApi::kDirect3D,
            false, /*framebufferOnly*/
            GrD3DBackendRenderTargetData(d3dInfo, std::move(state)));
}

GrD3DTextureResourceInfo GetD3DTextureResourceInfo(const GrBackendRenderTarget& rt) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendRenderTarget\n");
        return {};
    }
    const GrD3DBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    return data->snapTextureResourceInfo();
}

void SetD3DResourceState(GrBackendRenderTarget* rt, GrD3DResourceStateEnum state) {
    SkASSERT(rt);
    if (!rt->isValid() || rt->backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendRenderTarget\n");
        return;
    }
    GrD3DBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    data->setResourceState(state);
}

sk_sp<GrD3DResourceState> GetD3DResourceState(const GrBackendRenderTarget& rt) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kDirect3D) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendRenderTarget\n");
        return nullptr;
    }
    const GrD3DBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    return data->getResourceState();
}

}  // namespace GrBackendRenderTargets

// ============================================================================
// 6. GrD3DCaps (`GrD3DCaps.cpp`)
// ============================================================================

GrD3DCaps::GrD3DCaps(const GrContextOptions& contextOptions,
                     IDXGIAdapter1* adapter,
                     ID3D12Device* device)
        : INHERITED(contextOptions) {
    fShaderCaps = std::make_unique<GrShaderCaps>();
    this->init(contextOptions, adapter, device);
}

bool GrD3DCaps::canCopyTexture(DXGI_FORMAT dstFormat,
                               int dstSampleCnt,
                               DXGI_FORMAT srcFormat,
                               int srcSampleCnt) const {
    return skia_rs_ganesh_d3d_core_caps_can_copy_texture(
            static_cast<uint32_t>(dstFormat), dstSampleCnt,
            static_cast<uint32_t>(srcFormat), srcSampleCnt);
}

bool GrD3DCaps::canCopyAsResolve(DXGI_FORMAT dstFormat,
                                 int dstSampleCnt,
                                 DXGI_FORMAT srcFormat,
                                 int srcSampleCnt) const {
    return skia_rs_ganesh_d3d_core_caps_can_copy_as_resolve(
            static_cast<uint32_t>(dstFormat), dstSampleCnt,
            static_cast<uint32_t>(srcFormat), srcSampleCnt);
}

bool GrD3DCaps::onCanCopySurface(const GrSurfaceProxy* dst,
                                 const SkIRect& dstRect,
                                 const GrSurfaceProxy* src,
                                 const SkIRect& srcRect) const {
    int dstSampleCnt = 0;
    int srcSampleCnt = 0;
    if (const GrRenderTargetProxy* rtProxy = dst->asRenderTargetProxy()) {
        dstSampleCnt = rtProxy->numSamples();
    }
    if (const GrRenderTargetProxy* rtProxy = src->asRenderTargetProxy()) {
        srcSampleCnt = rtProxy->numSamples();
    }
    SkASSERT((dstSampleCnt > 0) == SkToBool(dst->asRenderTargetProxy()));
    SkASSERT((srcSampleCnt > 0) == SkToBool(src->asRenderTargetProxy()));

    DXGI_FORMAT dstFormat = GrBackendFormats::AsDxgiFormat(dst->backendFormat());
    DXGI_FORMAT srcFormat = GrBackendFormats::AsDxgiFormat(src->backendFormat());

    return skia_rs_ganesh_d3d_core_caps_can_copy_surface(
            dstRect.width(), dstRect.height(),
            srcRect.width(), srcRect.height(),
            src->isProtected() == GrProtected::kYes,
            dst->isProtected() == GrProtected::kYes,
            static_cast<uint32_t>(dstFormat), dstSampleCnt,
            static_cast<uint32_t>(srcFormat), srcSampleCnt);
}

void GrD3DCaps::init(const GrContextOptions& contextOptions,
                     IDXGIAdapter1* adapter,
                     ID3D12Device* device) {
    D3D_FEATURE_LEVEL featureLevels[] = {
            D3D_FEATURE_LEVEL_11_0,
            D3D_FEATURE_LEVEL_11_1,
            D3D_FEATURE_LEVEL_12_0,
            D3D_FEATURE_LEVEL_12_1,
    };
    D3D12_FEATURE_DATA_FEATURE_LEVELS flDesc = {};
    flDesc.NumFeatureLevels = static_cast<UINT>(std::size(featureLevels));
    flDesc.pFeatureLevelsRequested = featureLevels;
    GR_D3D_CALL_ERRCHECK(
            device->CheckFeatureSupport(D3D12_FEATURE_FEATURE_LEVELS, &flDesc, sizeof(flDesc)));
    SkASSERT(flDesc.MaxSupportedFeatureLevel >= D3D_FEATURE_LEVEL_11_0);

    DXGI_ADAPTER_DESC adapterDesc = {};
    GR_D3D_CALL_ERRCHECK(adapter->GetDesc(&adapterDesc));

    D3D12_FEATURE_DATA_D3D12_OPTIONS optionsDesc = {};
    GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS, &optionsDesc, sizeof(optionsDesc)));

    D3D12_FEATURE_DATA_D3D12_OPTIONS2 optionsDesc2 = {};
    GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
            D3D12_FEATURE_D3D12_OPTIONS2, &optionsDesc2, sizeof(optionsDesc2)));

    GaneshD3dCoreCapsDeviceInput input;
    input.max_feature_level = static_cast<uint32_t>(flDesc.MaxSupportedFeatureLevel);
    input.vendor_id = adapterDesc.VendorId;
    input.resource_binding_tier = static_cast<uint32_t>(optionsDesc.ResourceBindingTier);
    input.conservative_rasterization_tier =
            static_cast<uint32_t>(optionsDesc.ConservativeRasterizationTier);
    input.min_precision_support = static_cast<uint32_t>(optionsDesc.MinPrecisionSupport);
    input.standard_swizzle_64kb_supported = (optionsDesc.StandardSwizzle64KBSupported != 0);
    input.programmable_sample_positions_tier =
            static_cast<uint32_t>(optionsDesc2.ProgrammableSamplePositionsTier);
    input.disable_driver_correctness_workarounds =
            contextOptions.fDisableDriverCorrectnessWorkarounds;

    GaneshD3dCoreCapsResolvedCore resolved = skia_rs_ganesh_d3d_core_caps_resolve_core(&input);

    fNPOTTextureTileSupport = resolved.npot_texture_tile_support;
    fMipmapSupport = resolved.mipmap_support;
    fAnisoSupport = resolved.aniso_support;
    fReuseScratchTextures = resolved.reuse_scratch_textures;
    fGpuTracingSupport = resolved.gpu_tracing_support;
    fDrawInstancedSupport = resolved.draw_instanced_support;
    fNativeDrawIndirectSupport = resolved.native_draw_indirect_support;
    fSemaphoreSupport = resolved.semaphore_support;
    fBackendSemaphoreSupport = resolved.backend_semaphore_support;
    fFinishedProcAsyncCallbackSupport = resolved.finished_proc_async_callback_support;
    fCrossContextTextureSupport = resolved.cross_context_texture_support;
    fHalfFloatVertexAttributeSupport = resolved.half_float_vertex_attribute_support;
    fReadPixelsRowBytesSupport = resolved.read_pixels_row_bytes_support;
    fWritePixelsRowBytesSupport = resolved.write_pixels_row_bytes_support;
    fTransferPixelsToRowBytesSupport = resolved.transfer_pixels_to_row_bytes_support;
    fTransferFromBufferToTextureSupport = resolved.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = resolved.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = resolved.transfer_from_buffer_to_buffer_support;
    fTransferBufferRowBytesAlignment = resolved.transfer_buffer_row_bytes_alignment;
    fDynamicStateArrayGeometryProcessorTextureSupport =
            resolved.dynamic_state_array_gp_texture_support;

    fMaxPerStageShaderResourceViews = resolved.max_per_stage_srv;
    fMaxPerStageUnorderedAccessViews = resolved.max_per_stage_uav;
    fStandardSwizzleLayoutSupport = resolved.standard_swizzle_layout_support;
    fResolveSubresourceRegionSupport = resolved.resolve_subresource_region_support;

    this->initGrCaps(optionsDesc, device);
    this->initShaderCaps(adapterDesc.VendorId, optionsDesc);
    this->initFormatTable(adapterDesc, device);
    this->initStencilFormat(device);

    if (!contextOptions.fDisableDriverCorrectnessWorkarounds) {
        this->applyDriverCorrectnessWorkarounds(adapterDesc.VendorId);
    }

    this->finishInitialization(contextOptions);
}

void GrD3DCaps::initGrCaps(const D3D12_FEATURE_DATA_D3D12_OPTIONS& optionsDesc,
                           ID3D12Device* /*device*/) {
    GaneshD3dCoreCapsDeviceInput input = {};
    input.conservative_rasterization_tier =
            static_cast<uint32_t>(optionsDesc.ConservativeRasterizationTier);
    GaneshD3dCoreCapsResolvedCore resolved = skia_rs_ganesh_d3d_core_caps_resolve_core(&input);

    fMaxVertexAttributes = resolved.max_vertex_attributes;
    fSampleLocationsSupport = resolved.sample_locations_support;
    if (resolved.conservative_raster_support) {
        fConservativeRasterSupport = true;
    }
    fWireframeSupport = resolved.wireframe_support;
    fMaxTextureSize = resolved.max_texture_size;
    fMaxRenderTargetSize = resolved.max_render_target_size;
    fMaxPreferredRenderTargetSize = resolved.max_preferred_render_target_size;
    fBufferMapThreshold = resolved.buffer_map_threshold;
    fMapBufferFlags = resolved.map_buffer_flags;
    fOversizedStencilSupport = resolved.oversized_stencil_support;
    fTwoSidedStencilRefsAndMasksMustMatch = resolved.two_sided_stencil_refs_and_masks_must_match;
}

void GrD3DCaps::initShaderCaps(int vendorID,
                               const D3D12_FEATURE_DATA_D3D12_OPTIONS& optionsDesc) {
    GaneshD3dCoreCapsDeviceInput input = {};
    input.vendor_id = static_cast<uint32_t>(vendorID);
    input.resource_binding_tier = static_cast<uint32_t>(optionsDesc.ResourceBindingTier);
    input.min_precision_support = static_cast<uint32_t>(optionsDesc.MinPrecisionSupport);
    GaneshD3dCoreCapsResolvedCore resolved = skia_rs_ganesh_d3d_core_caps_resolve_core(&input);

    GrShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fVersionDeclString = "#version 330\n";
    shaderCaps->fFlatInterpolationSupport = resolved.flat_interpolation_support;
    shaderCaps->fPreferFlatInterpolation = resolved.prefer_flat_interpolation;
    shaderCaps->fSampleMaskSupport = resolved.sample_mask_support;
    shaderCaps->fShaderDerivativeSupport = resolved.shader_derivative_support;
    shaderCaps->fExplicitTextureLodSupport = resolved.explicit_texture_lod_support;
    shaderCaps->fDualSourceBlendingSupport = resolved.dual_source_blending_support;
    shaderCaps->fIntegerSupport = resolved.integer_support;
    shaderCaps->fNonsquareMatrixSupport = resolved.nonsquare_matrix_support;
    shaderCaps->fInverseHyperbolicSupport = resolved.inverse_hyperbolic_support;
    shaderCaps->fVertexIDSupport = resolved.vertex_id_support;
    shaderCaps->fInfinitySupport = resolved.infinity_support;
    shaderCaps->fNonconstantArrayIndexSupport = resolved.nonconstant_array_index_support;
    shaderCaps->fBitManipulationSupport = resolved.bit_manipulation_support;
    shaderCaps->fFloatIs32Bits = resolved.float_is_32_bits;
    shaderCaps->fHalfIs32Bits = resolved.half_is_32_bits;
    shaderCaps->fMaxFragmentSamplers = resolved.max_fragment_samplers;
}

void GrD3DCaps::applyDriverCorrectnessWorkarounds(int /*vendorID*/) {
    // Nothing yet.
}

void GrD3DCaps::initStencilFormat(ID3D12Device* device) {
    bool d24s8 = stencil_format_supported(device, DXGI_FORMAT_D24_UNORM_S8_UINT);
    if (!d24s8) {
        SkASSERT(stencil_format_supported(device, DXGI_FORMAT_D32_FLOAT_S8X24_UINT));
    }
    fPreferredStencilFormat = static_cast<DXGI_FORMAT>(
            skia_rs_ganesh_d3d_core_caps_select_preferred_stencil(d24s8));
}

void GrD3DCaps::setColorType(GrColorType colorType, std::initializer_list<DXGI_FORMAT> formats) {
    int idx = static_cast<int>(colorType);
    for (DXGI_FORMAT fmt : formats) {
        const auto& info = this->getFormatInfo(fmt);
        for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
            if (info.fColorTypeInfos[i].fColorType == colorType) {
                fColorTypeToFormatTable[idx] = fmt;
                return;
            }
        }
    }
}

const GrD3DCaps::FormatInfo& GrD3DCaps::getFormatInfo(DXGI_FORMAT format) const {
    return const_cast<GrD3DCaps*>(this)->getFormatInfo(format);
}

GrD3DCaps::FormatInfo& GrD3DCaps::getFormatInfo(DXGI_FORMAT format) {
    int32_t idx = skia_rs_ganesh_d3d_core_dxgi_format_index(static_cast<uint32_t>(format));
    if (idx >= 0 && static_cast<size_t>(idx) < kNumDxgiFormats) {
        return fFormatTable[idx];
    }
    static FormatInfo kInvalidFormat;
    return kInvalidFormat;
}

void GrD3DCaps::initFormatTable(const DXGI_ADAPTER_DESC& adapterDesc, ID3D12Device* device) {
    std::fill_n(fColorTypeToFormatTable, kGrColorTypeCnt, DXGI_FORMAT_UNKNOWN);

    uint32_t support1Arr[kNumDxgiFormats] = {};
    uint8_t sampleMasks[kNumDxgiFormats] = {};

    for (size_t i = 0; i < kNumDxgiFormats; ++i) {
        uint32_t rawFmt = skia_rs_ganesh_d3d_core_dxgi_format_at(i);
        DXGI_FORMAT format = static_cast<DXGI_FORMAT>(rawFmt);
        auto& info = fFormatTable[i];

        D3D12_FEATURE_DATA_FORMAT_SUPPORT formatSupportDesc = {};
        formatSupportDesc.Format = format;
        GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
                D3D12_FEATURE_FORMAT_SUPPORT, &formatSupportDesc, sizeof(formatSupportDesc)));
        support1Arr[i] = static_cast<uint32_t>(formatSupportDesc.Support1);

        FormatInfo::InitFormatFlags(formatSupportDesc, &info.fFlags);
        if (info.fFlags & FormatInfo::kRenderable_Flag) {
            info.initSampleCounts(adapterDesc, device, format);
            static constexpr int kProbed[5] = {1, 2, 4, 8, 16};
            for (int bit = 0; bit < 5; ++bit) {
                for (int s : info.fColorSampleCounts) {
                    if (s == kProbed[bit]) {
                        sampleMasks[i] |= static_cast<uint8_t>(1u << bit);
                    }
                }
            }
        }

        bool isTexturable = SkToBool(info.fFlags & FormatInfo::kTexturable_Flag);
        GaneshD3dCoreFormatColorTypeQuery query =
                skia_rs_ganesh_d3d_core_caps_format_color_types(rawFmt, isTexturable);
        info.fFormatColorType = static_cast<GrColorType>(query.format_color_type);
        if (query.count > 0) {
            info.fColorTypeInfoCount = static_cast<int>(query.count);
            info.fColorTypeInfos.reset(new ColorTypeInfo[query.count]());
            for (uint32_t j = 0; j < query.count; ++j) {
                auto& dst = info.fColorTypeInfos[j];
                dst.fColorType = static_cast<GrColorType>(query.entries[j].color_type);
                dst.fFlags = query.entries[j].flags;
                dst.fReadSwizzle = swizzle_from_key(query.entries[j].read_swizzle);
                dst.fWriteSwizzle = swizzle_from_key(query.entries[j].write_swizzle);
            }
        }
    }

    GaneshD3dCoreCapsState* rustCaps =
            skia_rs_ganesh_d3d_core_caps_state_create(nullptr, support1Arr, sampleMasks, true);
    if (rustCaps) {
        uint32_t rawTable[kGrColorTypeCnt] = {};
        skia_rs_ganesh_d3d_core_caps_state_color_type_table(rustCaps, rawTable, kGrColorTypeCnt);
        for (int i = 0; i < kGrColorTypeCnt; ++i) {
            fColorTypeToFormatTable[i] = static_cast<DXGI_FORMAT>(rawTable[i]);
        }
        skia_rs_ganesh_d3d_core_caps_state_destroy(rustCaps);
    }
}

void GrD3DCaps::FormatInfo::InitFormatFlags(const D3D12_FEATURE_DATA_FORMAT_SUPPORT& formatSupport,
                                            uint16_t* flags) {
    *flags = *flags | skia_rs_ganesh_d3d_core_caps_init_format_flags(
                              static_cast<uint32_t>(formatSupport.Support1));
}

void GrD3DCaps::FormatInfo::initSampleCounts(const DXGI_ADAPTER_DESC& /*adapterDesc*/,
                                             ID3D12Device* device,
                                             DXGI_FORMAT format) {
    static constexpr int kCounts[5] = {1, 2, 4, 8, 16};
    for (int count : kCounts) {
        if (multisample_count_supported(device, format, count)) {
            fColorSampleCounts.push_back(count);
        }
    }
}

void GrD3DCaps::FormatInfo::init(const DXGI_ADAPTER_DESC& adapterDesc,
                                 ID3D12Device* device,
                                 DXGI_FORMAT format) {
    D3D12_FEATURE_DATA_FORMAT_SUPPORT formatSupportDesc = {};
    formatSupportDesc.Format = format;
    GR_D3D_CALL_ERRCHECK(device->CheckFeatureSupport(
            D3D12_FEATURE_FORMAT_SUPPORT, &formatSupportDesc, sizeof(formatSupportDesc)));

    InitFormatFlags(formatSupportDesc, &fFlags);
    if (fFlags & kRenderable_Flag) {
        this->initSampleCounts(adapterDesc, device, format);
    }
}

bool GrD3DCaps::isFormatSRGB(const GrBackendFormat& format) const {
    if (!format.isValid()) {
        return false;
    }
    return skia_rs_ganesh_d3d_core_dxgi_format_is_srgb(
            static_cast<uint32_t>(GrBackendFormats::AsDxgiFormat(format)));
}

bool GrD3DCaps::isFormatTexturable(const GrBackendFormat& format, GrTextureType) const {
    if (!format.isValid()) {
        return false;
    }
    return this->isFormatTexturable(GrBackendFormats::AsDxgiFormat(format));
}

bool GrD3DCaps::isFormatTexturable(DXGI_FORMAT format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return SkToBool(FormatInfo::kTexturable_Flag & info.fFlags);
}

bool GrD3DCaps::isFormatAsColorTypeRenderable(GrColorType ct,
                                              const GrBackendFormat& format,
                                              int sampleCount) const {
    if (!format.isValid()) {
        return false;
    }
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    if (!this->isFormatRenderable(dxgiFormat, sampleCount)) {
        return false;
    }
    const auto& info = this->getFormatInfo(dxgiFormat);
    return SkToBool(info.colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag);
}

bool GrD3DCaps::isFormatRenderable(const GrBackendFormat& format, int sampleCount) const {
    if (!format.isValid()) {
        return false;
    }
    return this->isFormatRenderable(GrBackendFormats::AsDxgiFormat(format), sampleCount);
}

bool GrD3DCaps::isFormatRenderable(DXGI_FORMAT format, int sampleCount) const {
    return sampleCount <= this->maxRenderTargetSampleCount(format);
}

bool GrD3DCaps::isFormatUnorderedAccessible(DXGI_FORMAT format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return SkToBool(FormatInfo::kUnorderedAccess_Flag & info.fFlags);
}

int GrD3DCaps::getRenderTargetSampleCount(int requestedCount,
                                          const GrBackendFormat& format) const {
    if (!format.isValid()) {
        return 0;
    }
    return this->getRenderTargetSampleCount(requestedCount, GrBackendFormats::AsDxgiFormat(format));
}

int GrD3DCaps::getRenderTargetSampleCount(int requestedCount, DXGI_FORMAT format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_d3d_core_caps_resolve_rt_sample_count(
            requestedCount, info.fColorSampleCounts.begin(), info.fColorSampleCounts.size());
}

int GrD3DCaps::maxRenderTargetSampleCount(const GrBackendFormat& format) const {
    if (!format.isValid()) {
        return 0;
    }
    return this->maxRenderTargetSampleCount(GrBackendFormats::AsDxgiFormat(format));
}

int GrD3DCaps::maxRenderTargetSampleCount(DXGI_FORMAT format) const {
    const FormatInfo& info = this->getFormatInfo(format);
    return skia_rs_ganesh_d3d_core_caps_max_rt_sample_count(
            info.fColorSampleCounts.begin(), info.fColorSampleCounts.size());
}

GrColorType GrD3DCaps::getFormatColorType(DXGI_FORMAT format) const {
    return this->getFormatInfo(format).fFormatColorType;
}

GrCaps::SupportedWrite GrD3DCaps::supportedWritePixelsColorType(
        GrColorType surfaceColorType,
        const GrBackendFormat& surfaceFormat,
        GrColorType /*srcColorType*/) const {
    if (!surfaceFormat.isValid()) {
        return {GrColorType::kUnknown, 0};
    }
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(surfaceFormat);
    bool compatible = this->onAreColorTypeAndFormatCompatible(surfaceColorType, surfaceFormat);
    GaneshD3dCoreSupportedTransfer res = skia_rs_ganesh_d3d_core_caps_supported_write_pixels(
            static_cast<int32_t>(surfaceColorType), static_cast<uint32_t>(dxgiFormat), compatible);
    return {static_cast<GrColorType>(res.color_type), res.offset_alignment};
}

GrCaps::SurfaceReadPixelsSupport GrD3DCaps::surfaceSupportsReadPixels(
        const GrSurface* surface) const {
    auto tex = static_cast<const GrD3DTexture*>(surface->asTexture());
    auto rt = static_cast<const GrD3DRenderTarget*>(surface->asRenderTarget());
    int32_t res = skia_rs_ganesh_d3d_core_caps_surface_supports_read_pixels(
            surface->isProtected(),
            tex != nullptr,
            tex ? static_cast<uint32_t>(tex->dxgiFormat()) : 0u,
            rt != nullptr,
            rt ? rt->numSamples() : 0);
    return static_cast<SurfaceReadPixelsSupport>(res);
}

bool GrD3DCaps::onSurfaceSupportsWritePixels(const GrSurface* surface) const {
    const GrRenderTarget* rt = surface->asRenderTarget();
    return skia_rs_ganesh_d3d_core_caps_surface_supports_write_pixels(
            rt != nullptr, rt ? rt->numSamples() : 0, surface->asTexture() != nullptr);
}

bool GrD3DCaps::onAreColorTypeAndFormatCompatible(GrColorType ct,
                                                  const GrBackendFormat& format) const {
    if (!format.isValid()) {
        return false;
    }
    const auto& info = this->getFormatInfo(GrBackendFormats::AsDxgiFormat(format));
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) {
            return true;
        }
    }
    return false;
}

GrBackendFormat GrD3DCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    DXGI_FORMAT format = this->getFormatFromColorType(ct);
    if (format == DXGI_FORMAT_UNKNOWN) {
        return {};
    }
    return GrBackendFormats::MakeD3D(format);
}

GrBackendFormat GrD3DCaps::getBackendFormatFromCompressionType(
        SkTextureCompressionType compressionType) const {
    uint32_t rawFmt = skia_rs_ganesh_d3d_core_caps_format_from_compression(
            static_cast<int32_t>(compressionType), this->isFormatTexturable(DXGI_FORMAT_BC1_UNORM));
    if (rawFmt == static_cast<uint32_t>(DXGI_FORMAT_UNKNOWN)) {
        return {};
    }
    return GrBackendFormats::MakeD3D(static_cast<DXGI_FORMAT>(rawFmt));
}

skgpu::Swizzle GrD3DCaps::onGetReadSwizzle(const GrBackendFormat& format,
                                           GrColorType colorType) const {
    SkASSERT(format.isValid());
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    const auto& info = this->getFormatInfo(dxgiFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == colorType) {
            return info.fColorTypeInfos[i].fReadSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 static_cast<int>(colorType), static_cast<int>(dxgiFormat));
    return {};
}

skgpu::Swizzle GrD3DCaps::getWriteSwizzle(const GrBackendFormat& format,
                                          GrColorType colorType) const {
    SkASSERT(format.isValid());
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    const auto& info = this->getFormatInfo(dxgiFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == colorType) {
            return info.fColorTypeInfos[i].fWriteSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.",
                 static_cast<int>(colorType), static_cast<int>(dxgiFormat));
    return {};
}

uint64_t GrD3DCaps::computeFormatKey(const GrBackendFormat& format) const {
    SkASSERT(format.isValid());
    return skia_rs_ganesh_d3d_core_caps_compute_format_key(
            static_cast<uint32_t>(GrBackendFormats::AsDxgiFormat(format)));
}

GrCaps::SupportedRead GrD3DCaps::onSupportedReadPixelsColorType(
        GrColorType srcColorType,
        const GrBackendFormat& srcBackendFormat,
        GrColorType /*dstColorType*/) const {
    if (!srcBackendFormat.isValid()) {
        return {GrColorType::kUnknown, 0};
    }
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(srcBackendFormat);
    bool compatible = this->onAreColorTypeAndFormatCompatible(srcColorType, srcBackendFormat);
    GaneshD3dCoreSupportedTransfer res = skia_rs_ganesh_d3d_core_caps_supported_read_pixels(
            static_cast<int32_t>(srcColorType), static_cast<uint32_t>(dxgiFormat), compatible);
    return {static_cast<GrColorType>(res.color_type), res.offset_alignment};
}

void GrD3DCaps::addExtraSamplerKey(skgpu::KeyBuilder* /*b*/,
                                   GrSamplerState /*samplerState*/,
                                   const GrBackendFormat& /*format*/) const {
    // TODO
}

GrProgramDesc GrD3DCaps::makeDesc(GrRenderTarget* rt,
                                  const GrProgramInfo& programInfo,
                                  ProgramDescOverrideFlags overrideFlags) const {
    SkASSERT(overrideFlags == ProgramDescOverrideFlags::kNone);
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);

    skgpu::KeyBuilder b(desc.key());

    GrD3DRenderTarget* d3dRT = static_cast<GrD3DRenderTarget*>(rt);
    d3dRT->genKey(&b);

    GrStencilSettings stencil = programInfo.nonGLStencilSettings();
    stencil.genKey(&b, false);

    programInfo.pipeline().genKey(&b, *this);
    b.add32(programInfo.primitiveTypeKey());

    b.flush();
    return desc;
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrD3DCaps::getTestingCombinations() const {
    size_t count = skia_rs_ganesh_d3d_core_caps_testing_combinations_count();
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        GaneshD3dCoreTestingCombination c =
                skia_rs_ganesh_d3d_core_caps_testing_combination_at(i);
        combos.push_back({static_cast<GrColorType>(c.color_type),
                          GrBackendFormats::MakeD3D(static_cast<DXGI_FORMAT>(c.dxgi_format))});
    }
    return combos;
}
#endif

// ============================================================================
// 7. GrD3DAMDMemoryAllocator (`GrD3DAMDMemoryAllocator.cpp`)
// ============================================================================

sk_sp<GrD3DMemoryAllocator> GrD3DAMDMemoryAllocator::Make(IDXGIAdapter* adapter,
                                                          ID3D12Device* device) {
    D3D12MA::ALLOCATOR_DESC allocatorDesc = {};
    allocatorDesc.pAdapter = adapter;
    allocatorDesc.pDevice = device;
    allocatorDesc.Flags = static_cast<D3D12MA::ALLOCATOR_FLAGS>(
            skia_rs_ganesh_d3d_core_d3d12ma_allocator_flags());

    D3D12MA::Allocator* allocator = nullptr;
    HRESULT hr = D3D12MA::CreateAllocator(&allocatorDesc, &allocator);
    if (!SUCCEEDED(hr)) {
        return nullptr;
    }

    return sk_sp<GrD3DMemoryAllocator>(new GrD3DAMDMemoryAllocator(allocator));
}

gr_cp<ID3D12Resource> GrD3DAMDMemoryAllocator::createResource(
        D3D12_HEAP_TYPE heapType,
        const D3D12_RESOURCE_DESC* resourceDesc,
        D3D12_RESOURCE_STATES initialResourceState,
        sk_sp<GrD3DAlloc>* allocation,
        const D3D12_CLEAR_VALUE* clearValue) {
    D3D12MA::ALLOCATION_DESC allocationDesc = {};
    allocationDesc.HeapType = heapType;

    gr_cp<ID3D12Resource> resource;
    D3D12MA::Allocation* d3d12maAllocation = nullptr;
    HRESULT hr = fAllocator->CreateResource(&allocationDesc, resourceDesc, initialResourceState,
                                            clearValue, &d3d12maAllocation,
                                            IID_PPV_ARGS(&resource));
    if (!SUCCEEDED(hr)) {
        return nullptr;
    }

    allocation->reset(new Alloc(d3d12maAllocation));
    return resource;
}

gr_cp<ID3D12Resource> GrD3DAMDMemoryAllocator::createAliasingResource(
        sk_sp<GrD3DAlloc>& allocation,
        uint64_t localOffset,
        const D3D12_RESOURCE_DESC* resourceDesc,
        D3D12_RESOURCE_STATES initialResourceState,
        const D3D12_CLEAR_VALUE* clearValue) {
    Alloc* alloc = static_cast<Alloc*>(allocation.get());
    gr_cp<ID3D12Resource> resource;
    HRESULT hr = fAllocator->CreateAliasingResource(alloc->fAllocation, localOffset, resourceDesc,
                                                    initialResourceState, clearValue,
                                                    IID_PPV_ARGS(&resource));
    if (!SUCCEEDED(hr)) {
        return nullptr;
    }

    return resource;
}

// ============================================================================
// 8. GrD3DTextureResource (`GrD3DTextureResource.cpp`)
// ============================================================================

void GrD3DTextureResource::setResourceState(const GrD3DGpu* gpu,
                                            D3D12_RESOURCE_STATES newResourceState,
                                            unsigned int subresource) {
    GaneshD3dCoreTransitionPlan plan = skia_rs_ganesh_d3d_core_plan_texture_transition(
            static_cast<uint32_t>(this->currentState()),
            static_cast<uint32_t>(newResourceState),
            subresource);
    if (!plan.needs_barrier) {
        return;
    }

    D3D12_RESOURCE_TRANSITION_BARRIER barrier = {};
    barrier.pResource = this->d3dResource();
    barrier.Subresource = plan.subresource;
    barrier.StateBefore = static_cast<D3D12_RESOURCE_STATES>(plan.state_before);
    barrier.StateAfter = static_cast<D3D12_RESOURCE_STATES>(plan.state_after);
    gpu->addResourceBarriers(this->resource(), 1, &barrier);

    this->updateResourceState(static_cast<D3D12_RESOURCE_STATES>(plan.state_after));
}

bool GrD3DTextureResource::InitTextureResourceInfo(GrD3DGpu* gpu,
                                                   const D3D12_RESOURCE_DESC& desc,
                                                   D3D12_RESOURCE_STATES initialState,
                                                   GrProtected isProtected,
                                                   D3D12_CLEAR_VALUE* clearValue,
                                                   GrD3DTextureResourceInfo* info) {
    if (!skia_rs_ganesh_d3d_core_validate_texture_init(
                desc.Width, desc.Height, desc.MipLevels, isProtected == GrProtected::kYes)) {
        return false;
    }

    info->fResource = gpu->memoryAllocator()->createResource(
            D3D12_HEAP_TYPE_DEFAULT, &desc, initialState, &info->fAlloc, clearValue);
    if (!info->fResource) {
        return false;
    }

    info->fResourceState = initialState;
    info->fFormat = desc.Format;
    info->fLevelCount = desc.MipLevels;
    info->fSampleCount = desc.SampleDesc.Count;
    info->fSampleQualityPattern = desc.SampleDesc.Quality;
    info->fProtected = isProtected;

    return true;
}

std::pair<GrD3DTextureResourceInfo, sk_sp<GrD3DResourceState>> GrD3DTextureResource::CreateMSAA(
        GrD3DGpu* gpu,
        SkISize dimensions,
        int sampleCnt,
        const GrD3DTextureResourceInfo& info,
        SkColor4f clearColor) {
    GaneshD3dCoreTexture2dPlan plan = skia_rs_ganesh_d3d_core_plan_msaa_texture(
            dimensions.fWidth, dimensions.fHeight, sampleCnt, static_cast<uint32_t>(info.fFormat),
            clearColor.fR, clearColor.fG, clearColor.fB, clearColor.fA);

    D3D12_RESOURCE_DESC msTextureDesc = resource_desc_from_plan(plan);
    D3D12_CLEAR_VALUE clearValue = {};
    clearValue.Format = static_cast<DXGI_FORMAT>(plan.format);
    std::memcpy(clearValue.Color, plan.clear_color, sizeof(clearValue.Color));

    GrD3DTextureResourceInfo msInfo;
    if (!InitTextureResourceInfo(gpu, msTextureDesc,
                                 static_cast<D3D12_RESOURCE_STATES>(plan.initial_state),
                                 info.fProtected, &clearValue, &msInfo)) {
        return {};
    }

    sk_sp<GrD3DResourceState> msState(
            new GrD3DResourceState(static_cast<D3D12_RESOURCE_STATES>(msInfo.fResourceState)));
    return std::make_pair(msInfo, msState);
}

GrD3DTextureResource::~GrD3DTextureResource() {
    SkASSERT(!fResource);
    SkASSERT(!fInfo.fResource);
}

void GrD3DTextureResource::prepareForPresent(GrD3DGpu* gpu) {
    this->setResourceState(gpu, D3D12_RESOURCE_STATE_PRESENT);
}

void GrD3DTextureResource::releaseResource(GrD3DGpu* /*gpu*/) {
    if (fResource) {
        fResource.reset();
    }
    fInfo.fResource.reset();
    fInfo.fAlloc.reset();
}

void GrD3DTextureResource::setResourceRelease(
        sk_sp<GrSurface::RefCntedReleaseProc> releaseHelper) {
    SkASSERT(fResource);
    fResource->setRelease(std::move(releaseHelper));
}

void GrD3DTextureResource::Resource::freeGPUData() const {
    this->invokeReleaseProc();
    fResource.reset();
    fAlloc.reset();
}

// ============================================================================
// 9. GrD3DAttachment (`GrD3DAttachment.cpp`)
// ============================================================================

GrD3DAttachment::GrD3DAttachment(GrD3DGpu* gpu,
                                 SkISize dimensions,
                                 UsageFlags supportedUsages,
                                 DXGI_FORMAT format,
                                 const D3D12_RESOURCE_DESC& desc,
                                 const GrD3DTextureResourceInfo& info,
                                 sk_sp<GrD3DResourceState> state,
                                 const GrD3DDescriptorHeap::CPUHandle& view,
                                 std::string_view label)
        : GrAttachment(gpu,
                       dimensions,
                       supportedUsages,
                       desc.SampleDesc.Count,
                       skgpu::Mipmapped::kNo,
                       GrProtected::kNo,
                       label)
        , GrD3DTextureResource(info, std::move(state))
        , fView(view)
        , fFormat(format) {
    this->registerWithCache(skgpu::Budgeted::kYes);
}

sk_sp<GrD3DAttachment> GrD3DAttachment::MakeStencil(GrD3DGpu* gpu,
                                                    SkISize dimensions,
                                                    int sampleCnt,
                                                    DXGI_FORMAT format) {
    GaneshD3dCoreTexture2dPlan plan = skia_rs_ganesh_d3d_core_plan_stencil_attachment(
            dimensions.width(), dimensions.height(), sampleCnt, static_cast<uint32_t>(format));

    D3D12_RESOURCE_DESC resourceDesc = resource_desc_from_plan(plan);
    D3D12_CLEAR_VALUE clearValue = {};
    clearValue.Format = static_cast<DXGI_FORMAT>(plan.format);
    clearValue.DepthStencil.Depth = plan.clear_depth;
    clearValue.DepthStencil.Stencil = plan.clear_stencil;

    GrD3DTextureResourceInfo info;
    if (!GrD3DTextureResource::InitTextureResourceInfo(
                gpu, resourceDesc, static_cast<D3D12_RESOURCE_STATES>(plan.initial_state),
                GrProtected::kNo, &clearValue, &info)) {
        return nullptr;
    }

    GrD3DDescriptorHeap::CPUHandle view =
            gpu->resourceProvider().createDepthStencilView(info.fResource.get());

    sk_sp<GrD3DResourceState> state(new GrD3DResourceState(info.fResourceState));
    return sk_sp<GrD3DAttachment>(new GrD3DAttachment(gpu,
                                                      dimensions,
                                                      UsageFlags::kStencilAttachment,
                                                      format,
                                                      resourceDesc,
                                                      info,
                                                      std::move(state),
                                                      view,
                                                      /*label=*/"D3DAttachment_MakeStencil"));
}

void GrD3DAttachment::onRelease() {
    GrD3DGpu* gpu = this->getD3DGpu();
    this->releaseResource(gpu);
    GrAttachment::onRelease();
}

void GrD3DAttachment::onAbandon() {
    GrD3DGpu* gpu = this->getD3DGpu();
    this->releaseResource(gpu);
    GrAttachment::onAbandon();
}

GrD3DGpu* GrD3DAttachment::getD3DGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrD3DGpu*>(this->getGpu());
}

void GrD3DAttachment::onSetLabel() {
    set_d3d_resource_label(this->d3dResource(), this->getLabel());
}

// ============================================================================
// 10. GrD3DBuffer (`GrD3DBuffer.cpp`)
// ============================================================================

#ifdef SK_DEBUG
#define GR_D3D_BUF_VALIDATE() this->validate()
#else
#define GR_D3D_BUF_VALIDATE() \
    do {                      \
    } while (false)
#endif

static gr_cp<ID3D12Resource> make_d3d_buffer(GrD3DGpu* gpu,
                                             size_t size,
                                             GrGpuBufferType intendedType,
                                             GrAccessPattern accessPattern,
                                             D3D12_RESOURCE_STATES* resourceState,
                                             sk_sp<GrD3DAlloc>* alloc) {
    if (accessPattern == kStatic_GrAccessPattern) {
        SkASSERT(intendedType != GrGpuBufferType::kXferCpuToGpu &&
                 intendedType != GrGpuBufferType::kXferGpuToCpu);
    }

    GaneshD3dCoreBufferCreationPlan plan = skia_rs_ganesh_d3d_core_plan_buffer_creation(
            static_cast<uint64_t>(size), static_cast<int32_t>(intendedType),
            static_cast<int32_t>(accessPattern));

    *resourceState = static_cast<D3D12_RESOURCE_STATES>(plan.initial_state);

    D3D12_RESOURCE_DESC bufferDesc = {};
    bufferDesc.Dimension = static_cast<D3D12_RESOURCE_DIMENSION>(plan.dimension);
    bufferDesc.Alignment = plan.alignment;
    bufferDesc.Width = plan.width;
    bufferDesc.Height = plan.height;
    bufferDesc.DepthOrArraySize = plan.depth_or_array_size;
    bufferDesc.MipLevels = plan.mip_levels;
    bufferDesc.Format = static_cast<DXGI_FORMAT>(plan.format);
    bufferDesc.SampleDesc.Count = plan.sample_count;
    bufferDesc.SampleDesc.Quality = plan.sample_quality;
    bufferDesc.Layout = static_cast<D3D12_TEXTURE_LAYOUT>(plan.layout);
    bufferDesc.Flags = static_cast<D3D12_RESOURCE_FLAGS>(plan.flags);

    return gpu->memoryAllocator()->createResource(
            static_cast<D3D12_HEAP_TYPE>(plan.heap_type), &bufferDesc, *resourceState, alloc,
            nullptr);
}

sk_sp<GrD3DBuffer> GrD3DBuffer::Make(GrD3DGpu* gpu,
                                     size_t size,
                                     GrGpuBufferType intendedType,
                                     GrAccessPattern accessPattern) {
    SkASSERT(!gpu->protectedContext() || (accessPattern != kStatic_GrAccessPattern));
    D3D12_RESOURCE_STATES resourceState = D3D12_RESOURCE_STATE_COMMON;
    sk_sp<GrD3DAlloc> alloc;
    gr_cp<ID3D12Resource> resource =
            make_d3d_buffer(gpu, size, intendedType, accessPattern, &resourceState, &alloc);
    if (!resource) {
        return nullptr;
    }

    return sk_sp<GrD3DBuffer>(new GrD3DBuffer(gpu, size, intendedType, accessPattern,
                                              std::move(resource), std::move(alloc), resourceState,
                                              /*label=*/"MakeD3DBuffer"));
}

GrD3DBuffer::GrD3DBuffer(GrD3DGpu* gpu,
                         size_t size,
                         GrGpuBufferType intendedType,
                         GrAccessPattern accessPattern,
                         gr_cp<ID3D12Resource> bufferResource,
                         sk_sp<GrD3DAlloc> alloc,
                         D3D12_RESOURCE_STATES resourceState,
                         std::string_view label)
        : INHERITED(gpu, size, intendedType, accessPattern, label)
        , fResourceState(resourceState)
        , fD3DResource(std::move(bufferResource))
        , fAlloc(std::move(alloc)) {
    this->registerWithCache(skgpu::Budgeted::kYes);
    GR_D3D_BUF_VALIDATE();
}

void GrD3DBuffer::setResourceState(const GrD3DGpu* gpu,
                                   D3D12_RESOURCE_STATES newResourceState) {
    GaneshD3dCoreTransitionPlan plan = skia_rs_ganesh_d3d_core_plan_buffer_transition(
            static_cast<uint32_t>(fResourceState), static_cast<uint32_t>(newResourceState));
    if (!plan.needs_barrier) {
        return;
    }

    D3D12_RESOURCE_TRANSITION_BARRIER barrier = {};
    barrier.pResource = this->d3dResource();
    barrier.Subresource = plan.subresource;
    barrier.StateBefore = static_cast<D3D12_RESOURCE_STATES>(plan.state_before);
    barrier.StateAfter = static_cast<D3D12_RESOURCE_STATES>(plan.state_after);

    gpu->addBufferResourceBarriers(this, 1, &barrier);
    fResourceState = static_cast<D3D12_RESOURCE_STATES>(plan.state_after);
}

void GrD3DBuffer::releaseResource() {
    if (this->wasDestroyed()) {
        return;
    }
    if (fMapPtr) {
        this->unmap();
    }
    SkASSERT(fD3DResource);
    SkASSERT(fAlloc);
    fD3DResource.reset();
    fAlloc.reset();
}

void GrD3DBuffer::onRelease() {
    this->releaseResource();
    this->INHERITED::onRelease();
}

void GrD3DBuffer::onAbandon() {
    this->releaseResource();
    this->INHERITED::onAbandon();
}

void GrD3DBuffer::onMap(MapType type) {
    fMapPtr = this->internalMap(type, 0, this->size());
}

void GrD3DBuffer::onUnmap(MapType type) {
    this->internalUnmap(type, 0, this->size());
}

bool GrD3DBuffer::onClearToZero() {
    if (!fD3DResource) {
        return false;
    }

    if (this->accessPattern() == kStatic_GrAccessPattern) {
        GrStagingBufferManager::Slice slice =
                this->getD3DGpu()->stagingBufferManager()->allocateStagingBufferSlice(this->size());
        if (!slice.fBuffer) {
            return false;
        }
        std::memset(slice.fOffsetMapPtr, 0, this->size());
        this->setResourceState(this->getD3DGpu(), D3D12_RESOURCE_STATE_COPY_DEST);
        this->getD3DGpu()->currentCommandList()->copyBufferToBuffer(
                sk_ref_sp<GrD3DBuffer>(this),
                0,
                static_cast<const GrD3DBuffer*>(slice.fBuffer)->d3dResource(),
                slice.fOffset,
                this->size());
        return true;
    }

    void* ptr = this->internalMap(MapType::kWriteDiscard, 0, this->size());
    if (!ptr) {
        return false;
    }
    std::memset(ptr, 0, this->size());
    this->internalUnmap(MapType::kWriteDiscard, 0, this->size());
    return true;
}

bool GrD3DBuffer::onUpdateData(const void* src, size_t offset, size_t size, bool /*preserve*/) {
    if (!fD3DResource) {
        return false;
    }

    void* ptr = this->internalMap(MapType::kWriteDiscard, offset, size);
    if (!ptr) {
        return false;
    }
    if (this->accessPattern() == kStatic_GrAccessPattern) {
        SkASSERT(!this->getD3DGpu()->protectedContext());
    }
    std::memcpy(ptr, src, size);
    this->internalUnmap(MapType::kWriteDiscard, offset, size);
    return true;
}

void* GrD3DBuffer::internalMap(MapType type, size_t offset, size_t size) {
    SkASSERT(fD3DResource);
    SkASSERT(!this->isMapped());
    SkASSERT(offset + size <= this->size());
    GR_D3D_BUF_VALIDATE();

    GaneshD3dCoreBufferMapPlan plan = skia_rs_ganesh_d3d_core_plan_buffer_map(
            static_cast<int32_t>(this->accessPattern()), static_cast<int32_t>(type), offset, size);
    if (!plan.allow_operation) {
        return nullptr;
    }

    if (plan.use_staging) {
        SkASSERT(!fStagingBuffer);
        GrStagingBufferManager::Slice slice =
                this->getD3DGpu()->stagingBufferManager()->allocateStagingBufferSlice(size);
        if (!slice.fBuffer) {
            return nullptr;
        }
        fStagingBuffer = static_cast<const GrD3DBuffer*>(slice.fBuffer)->d3dResource();
        fStagingOffset = slice.fOffset;
        GR_D3D_BUF_VALIDATE();
        return slice.fOffsetMapPtr;
    }

    D3D12_RANGE range;
    range.Begin = plan.range_begin;
    range.End = plan.range_end;
    void* result = nullptr;
    if (fD3DResource->Map(0, &range, &result) != S_OK) {
        return nullptr;
    }
    if (result) {
        result = SkTAddOffset<void>(result, offset);
    }
    GR_D3D_BUF_VALIDATE();
    return result;
}

void GrD3DBuffer::internalUnmap(MapType type, size_t offset, size_t size) {
    SkASSERT(fD3DResource);
    SkASSERT(offset + size <= this->size());
    GR_D3D_BUF_VALIDATE();

    GaneshD3dCoreBufferMapPlan plan = skia_rs_ganesh_d3d_core_plan_buffer_unmap(
            static_cast<int32_t>(this->accessPattern()), static_cast<int32_t>(type), offset, size);

    if (plan.use_staging) {
        SkASSERT(plan.allow_operation);
        SkASSERT(fStagingBuffer);
        this->setResourceState(this->getD3DGpu(), D3D12_RESOURCE_STATE_COPY_DEST);
        this->getD3DGpu()->currentCommandList()->copyBufferToBuffer(
                sk_ref_sp<GrD3DBuffer>(this), offset, fStagingBuffer, fStagingOffset, size);
        fStagingBuffer = nullptr;
    } else {
        D3D12_RANGE range;
        range.Begin = plan.range_begin;
        range.End = plan.range_end;
        SkASSERT(fResourceState != D3D12_RESOURCE_STATE_COPY_DEST || range.Begin == range.End);
        fD3DResource->Unmap(0, &range);
    }

    GR_D3D_BUF_VALIDATE();
}

void GrD3DBuffer::onSetLabel() {
    set_d3d_resource_label(this->d3dResource(), this->getLabel());
}

#ifdef SK_DEBUG
void GrD3DBuffer::validate() const {
    SkASSERT(skia_rs_ganesh_d3d_core_is_valid_buffer_type(
            static_cast<int32_t>(this->intendedType())));
}
#endif

// ============================================================================
// 11. GrD3DTexture (`GrD3DTexture.cpp`)
// ============================================================================

GrD3DTexture::GrD3DTexture(GrD3DGpu* gpu,
                           skgpu::Budgeted budgeted,
                           SkISize dimensions,
                           const GrD3DTextureResourceInfo& info,
                           sk_sp<GrD3DResourceState> state,
                           const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
                           GrMipmapStatus mipmapStatus,
                           std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , INHERITED(gpu, dimensions, info.fProtected, GrTextureType::k2D, mipmapStatus, label)
        , fShaderResourceView(shaderResourceView) {
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == info.fLevelCount));
    this->registerWithCache(budgeted);
    if (GrDxgiFormatIsCompressed(info.fFormat)) {
        this->setReadOnly();
    }
}

GrD3DTexture::GrD3DTexture(GrD3DGpu* gpu,
                           SkISize dimensions,
                           const GrD3DTextureResourceInfo& info,
                           sk_sp<GrD3DResourceState> state,
                           const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
                           GrMipmapStatus mipmapStatus,
                           GrWrapCacheable cacheable,
                           GrIOType ioType,
                           std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , INHERITED(gpu, dimensions, info.fProtected, GrTextureType::k2D, mipmapStatus, label)
        , fShaderResourceView(shaderResourceView) {
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == info.fLevelCount));
    if (ioType == kRead_GrIOType) {
        this->setReadOnly();
    }
    this->registerWithCacheWrapped(cacheable);
}

GrD3DTexture::GrD3DTexture(GrD3DGpu* gpu,
                           SkISize dimensions,
                           const GrD3DTextureResourceInfo& info,
                           sk_sp<GrD3DResourceState> state,
                           const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
                           GrMipmapStatus mipmapStatus,
                           std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , INHERITED(gpu, dimensions, info.fProtected, GrTextureType::k2D, mipmapStatus, label)
        , fShaderResourceView(shaderResourceView) {
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == info.fLevelCount));
}

sk_sp<GrD3DTexture> GrD3DTexture::MakeNewTexture(GrD3DGpu* gpu,
                                                 skgpu::Budgeted budgeted,
                                                 SkISize dimensions,
                                                 const D3D12_RESOURCE_DESC& desc,
                                                 GrProtected isProtected,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label) {
    GrD3DTextureResourceInfo info;
    if (!GrD3DTextureResource::InitTextureResourceInfo(
                gpu, desc, D3D12_RESOURCE_STATE_COPY_DEST, isProtected, nullptr, &info)) {
        return nullptr;
    }

    sk_sp<GrD3DResourceState> state(
            new GrD3DResourceState(static_cast<D3D12_RESOURCE_STATES>(info.fResourceState)));
    GrD3DDescriptorHeap::CPUHandle shaderResourceView =
            gpu->resourceProvider().createShaderResourceView(info.fResource.get());

    return sk_sp<GrD3DTexture>(new GrD3DTexture(
            gpu, budgeted, dimensions, info, std::move(state), shaderResourceView, mipmapStatus,
            label));
}

sk_sp<GrD3DTexture> GrD3DTexture::MakeWrappedTexture(GrD3DGpu* gpu,
                                                     SkISize dimensions,
                                                     GrWrapCacheable cacheable,
                                                     GrIOType ioType,
                                                     const GrD3DTextureResourceInfo& info,
                                                     sk_sp<GrD3DResourceState> state) {
    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_d3d_core_plan_wrapped_texture_mipmap(info.fLevelCount));

    GrD3DDescriptorHeap::CPUHandle shaderResourceView =
            gpu->resourceProvider().createShaderResourceView(info.fResource.get());

    return sk_sp<GrD3DTexture>(new GrD3DTexture(gpu,
                                                dimensions,
                                                info,
                                                std::move(state),
                                                shaderResourceView,
                                                mipmapStatus,
                                                cacheable,
                                                ioType,
                                                /*label=*/"D3DWrappedTexture"));
}

sk_sp<GrD3DTexture> GrD3DTexture::MakeAliasingTexture(GrD3DGpu* gpu,
                                                      sk_sp<GrD3DTexture> originalTexture,
                                                      const D3D12_RESOURCE_DESC& newDesc,
                                                      D3D12_RESOURCE_STATES resourceState) {
    GrD3DTextureResourceInfo info = originalTexture->fInfo;
    info.fResource = gpu->memoryAllocator()->createAliasingResource(
            info.fAlloc, 0, &newDesc, resourceState, nullptr);
    if (!info.fResource) {
        return nullptr;
    }
    info.fResourceState = resourceState;

    sk_sp<GrD3DResourceState> state(
            new GrD3DResourceState(static_cast<D3D12_RESOURCE_STATES>(resourceState)));
    GrD3DDescriptorHeap::CPUHandle shaderResourceView =
            gpu->resourceProvider().createShaderResourceView(info.fResource.get());

    return sk_sp<GrD3DTexture>(new GrD3DTexture(gpu,
                                                skgpu::Budgeted::kNo,
                                                originalTexture->dimensions(),
                                                info,
                                                std::move(state),
                                                shaderResourceView,
                                                originalTexture->mipmapStatus(),
                                                /*label=*/"AliasingTexture"));
}

void GrD3DTexture::onRelease() {
    GrD3DGpu* gpu = this->getD3DGpu();
    gpu->resourceProvider().recycleShaderView(fShaderResourceView);
    this->releaseResource(gpu);
    INHERITED::onRelease();
}

void GrD3DTexture::onAbandon() {
    GrD3DGpu* gpu = this->getD3DGpu();
    gpu->resourceProvider().recycleShaderView(fShaderResourceView);
    this->releaseResource(gpu);
    INHERITED::onAbandon();
}

GrBackendTexture GrD3DTexture::getBackendTexture() const {
    return GrBackendTextures::MakeD3D(
            this->width(), this->height(), fInfo, this->grD3DResourceState());
}

GrD3DGpu* GrD3DTexture::getD3DGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrD3DGpu*>(this->getGpu());
}

void GrD3DTexture::onSetLabel() {
    set_d3d_resource_label(this->d3dResource(), this->getLabel());
}

// ============================================================================
// 12. GrD3DTextureRenderTarget (`GrD3DTextureRenderTarget.cpp`)
// ============================================================================

GrD3DTextureRenderTarget::GrD3DTextureRenderTarget(
        GrD3DGpu* gpu,
        skgpu::Budgeted budgeted,
        SkISize dimensions,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state,
        const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
        const GrD3DTextureResourceInfo& msaaInfo,
        sk_sp<GrD3DResourceState> msaaState,
        const GrD3DDescriptorHeap::CPUHandle& colorRenderTargetView,
        const GrD3DDescriptorHeap::CPUHandle& resolveRenderTargetView,
        GrMipmapStatus mipmapStatus,
        std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, state)
        , GrD3DTexture(gpu, dimensions, info, state, shaderResourceView, mipmapStatus, label)
        , GrD3DRenderTarget(gpu,
                            dimensions,
                            info,
                            state,
                            msaaInfo,
                            std::move(msaaState),
                            colorRenderTargetView,
                            resolveRenderTargetView,
                            label) {
    SkASSERT(info.fProtected == msaaInfo.fProtected);
    this->registerWithCache(budgeted);
}

GrD3DTextureRenderTarget::GrD3DTextureRenderTarget(
        GrD3DGpu* gpu,
        skgpu::Budgeted budgeted,
        SkISize dimensions,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state,
        const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
        const GrD3DDescriptorHeap::CPUHandle& renderTargetView,
        GrMipmapStatus mipmapStatus,
        std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, state)
        , GrD3DTexture(gpu, dimensions, info, state, shaderResourceView, mipmapStatus, label)
        , GrD3DRenderTarget(gpu, dimensions, info, state, renderTargetView, label) {
    this->registerWithCache(budgeted);
}

GrD3DTextureRenderTarget::GrD3DTextureRenderTarget(
        GrD3DGpu* gpu,
        SkISize dimensions,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state,
        const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
        const GrD3DTextureResourceInfo& msaaInfo,
        sk_sp<GrD3DResourceState> msaaState,
        const GrD3DDescriptorHeap::CPUHandle& colorRenderTargetView,
        const GrD3DDescriptorHeap::CPUHandle& resolveRenderTargetView,
        GrMipmapStatus mipmapStatus,
        GrWrapCacheable cacheable,
        std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, state)
        , GrD3DTexture(gpu, dimensions, info, state, shaderResourceView, mipmapStatus, label)
        , GrD3DRenderTarget(gpu,
                            dimensions,
                            info,
                            state,
                            msaaInfo,
                            std::move(msaaState),
                            colorRenderTargetView,
                            resolveRenderTargetView,
                            label) {
    SkASSERT(info.fProtected == msaaInfo.fProtected);
    this->registerWithCacheWrapped(cacheable);
}

GrD3DTextureRenderTarget::GrD3DTextureRenderTarget(
        GrD3DGpu* gpu,
        SkISize dimensions,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state,
        const GrD3DDescriptorHeap::CPUHandle& shaderResourceView,
        const GrD3DDescriptorHeap::CPUHandle& renderTargetView,
        GrMipmapStatus mipmapStatus,
        GrWrapCacheable cacheable,
        std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, state)
        , GrD3DTexture(gpu, dimensions, info, state, shaderResourceView, mipmapStatus, label)
        , GrD3DRenderTarget(gpu, dimensions, info, state, renderTargetView, label) {
    this->registerWithCacheWrapped(cacheable);
}

sk_sp<GrD3DTextureRenderTarget> GrD3DTextureRenderTarget::MakeNewTextureRenderTarget(
        GrD3DGpu* gpu,
        skgpu::Budgeted budgeted,
        SkISize dimensions,
        int sampleCnt,
        const D3D12_RESOURCE_DESC& resourceDesc,
        GrProtected isProtected,
        GrMipmapStatus mipmapStatus,
        std::string_view label) {
    GaneshD3dCoreTextureRtPlan plan = skia_rs_ganesh_d3d_core_plan_new_texture_rt(
            sampleCnt, static_cast<int32_t>(mipmapStatus));

    D3D12_CLEAR_VALUE clearValue = {};
    clearValue.Format = resourceDesc.Format;
    std::memcpy(clearValue.Color, plan.clear_color, sizeof(clearValue.Color));

    GrD3DTextureResourceInfo info;
    if (!GrD3DTextureResource::InitTextureResourceInfo(
                gpu, resourceDesc, static_cast<D3D12_RESOURCE_STATES>(plan.initial_state),
                isProtected, &clearValue, &info)) {
        return nullptr;
    }

    sk_sp<GrD3DResourceState> state(
            new GrD3DResourceState(static_cast<D3D12_RESOURCE_STATES>(info.fResourceState)));
    const GrD3DDescriptorHeap::CPUHandle shaderResourceView =
            gpu->resourceProvider().createShaderResourceView(info.fResource.get());
    const GrD3DDescriptorHeap::CPUHandle renderTargetView =
            gpu->resourceProvider().createRenderTargetView(info.fResource.get());

    if (plan.needs_msaa) {
        GrD3DTextureResourceInfo msInfo;
        sk_sp<GrD3DResourceState> msState;
        SkColor4f clearColor = {plan.msaa_clear_color[0], plan.msaa_clear_color[1],
                                plan.msaa_clear_color[2], plan.msaa_clear_color[3]};
        std::tie(msInfo, msState) =
                GrD3DTextureResource::CreateMSAA(gpu, dimensions, sampleCnt, info, clearColor);
        if (!msInfo.fResource || !msState) {
            return nullptr;
        }
        const GrD3DDescriptorHeap::CPUHandle msaaRenderTargetView =
                gpu->resourceProvider().createRenderTargetView(msInfo.fResource.get());
        return sk_sp<GrD3DTextureRenderTarget>(new GrD3DTextureRenderTarget(
                gpu, budgeted, dimensions, info, std::move(state), shaderResourceView, msInfo,
                std::move(msState), msaaRenderTargetView, renderTargetView, mipmapStatus, label));
    }

    return sk_sp<GrD3DTextureRenderTarget>(new GrD3DTextureRenderTarget(
            gpu, budgeted, dimensions, info, std::move(state), shaderResourceView, renderTargetView,
            mipmapStatus, label));
}

sk_sp<GrD3DTextureRenderTarget> GrD3DTextureRenderTarget::MakeWrappedTextureRenderTarget(
        GrD3DGpu* gpu,
        SkISize dimensions,
        int sampleCnt,
        GrWrapCacheable cacheable,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state) {
    GaneshD3dCoreTextureRtPlan plan =
            skia_rs_ganesh_d3d_core_plan_wrapped_texture_rt(info.fLevelCount, sampleCnt);
    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(plan.mipmap_status);

    const GrD3DDescriptorHeap::CPUHandle shaderResourceView =
            gpu->resourceProvider().createShaderResourceView(info.fResource.get());
    const GrD3DDescriptorHeap::CPUHandle renderTargetView =
            gpu->resourceProvider().createRenderTargetView(info.fResource.get());

    if (plan.needs_msaa) {
        GrD3DTextureResourceInfo msInfo;
        sk_sp<GrD3DResourceState> msState;
        SkColor4f clearColor = {plan.msaa_clear_color[0], plan.msaa_clear_color[1],
                                plan.msaa_clear_color[2], plan.msaa_clear_color[3]};
        std::tie(msInfo, msState) =
                GrD3DTextureResource::CreateMSAA(gpu, dimensions, sampleCnt, info, clearColor);
        if (!msInfo.fResource || !msState) {
            return nullptr;
        }
        const GrD3DDescriptorHeap::CPUHandle msaaRenderTargetView =
                gpu->resourceProvider().createRenderTargetView(msInfo.fResource.get());
        return sk_sp<GrD3DTextureRenderTarget>(new GrD3DTextureRenderTarget(
                gpu, dimensions, info, std::move(state), shaderResourceView, msInfo,
                std::move(msState), msaaRenderTargetView, renderTargetView, mipmapStatus, cacheable,
                /*label=*/"MakeWrappedTextureRenderTargetWithMSAASurface"));
    }

    return sk_sp<GrD3DTextureRenderTarget>(new GrD3DTextureRenderTarget(
            gpu, dimensions, info, std::move(state), shaderResourceView, renderTargetView,
            mipmapStatus, cacheable, /*label=*/"MakeWrappedTextureRenderTarget"));
}

size_t GrD3DTextureRenderTarget::onGpuMemorySize() const {
    int numColorSamples = skia_rs_ganesh_d3d_core_texture_rt_memory_samples(this->numSamples());
    return GrSurface::ComputeSize(
            this->backendFormat(), this->dimensions(), numColorSamples, this->mipmapped());
}

void GrD3DTextureRenderTarget::onSetLabel() {
    GrD3DRenderTarget::onSetLabel();
}

// ============================================================================
// 13. GrD3DDescriptorHeap (`GrD3DDescriptorHeap.cpp`)
// ============================================================================

std::unique_ptr<GrD3DDescriptorHeap> GrD3DDescriptorHeap::Make(
        GrD3DGpu* gpu,
        D3D12_DESCRIPTOR_HEAP_TYPE type,
        unsigned int numDescriptors,
        D3D12_DESCRIPTOR_HEAP_FLAGS flags) {
    D3D12_DESCRIPTOR_HEAP_DESC heapDesc = {};
    heapDesc.Type = type;
    heapDesc.NumDescriptors = numDescriptors;
    heapDesc.Flags = flags;

    ID3D12DescriptorHeap* heap = nullptr;
    gpu->device()->CreateDescriptorHeap(&heapDesc, IID_PPV_ARGS(&heap));

    return std::unique_ptr<GrD3DDescriptorHeap>(
            new GrD3DDescriptorHeap(gr_cp<ID3D12DescriptorHeap>(heap),
                                    gpu->device()->GetDescriptorHandleIncrementSize(type)));
}

GrD3DDescriptorHeap::GrD3DDescriptorHeap(const gr_cp<ID3D12DescriptorHeap>& heap,
                                         unsigned int handleIncrementSize)
        : fHeap(heap)
        , fHandleIncrementSize(handleIncrementSize)
        , fUniqueID(skia_rs_ganesh_d3d_core_next_descriptor_heap_id()) {
    fCPUHeapStart = fHeap->GetCPUDescriptorHandleForHeapStart();
    fGPUHeapStart = fHeap->GetGPUDescriptorHandleForHeapStart();
}

GrD3DDescriptorHeap::CPUHandle GrD3DDescriptorHeap::getCPUHandle(unsigned int index) {
    SkASSERT(index < fHeap->GetDesc().NumDescriptors);
    D3D12_CPU_DESCRIPTOR_HANDLE handle;
    handle.ptr = skia_rs_ganesh_d3d_core_cpu_handle_ptr(
            fCPUHeapStart.ptr, index, fHandleIncrementSize);
    return {handle, fUniqueID};
}

GrD3DDescriptorHeap::GPUHandle GrD3DDescriptorHeap::getGPUHandle(unsigned int index) {
    SkASSERT(index < fHeap->GetDesc().NumDescriptors);
    D3D12_GPU_DESCRIPTOR_HANDLE handle;
    handle.ptr = skia_rs_ganesh_d3d_core_gpu_handle_ptr(
            fGPUHeapStart.ptr, index, fHandleIncrementSize);
    return {handle, fUniqueID};
}

// ============================================================================
// 14. GrD3DCpuDescriptorManager (`GrD3DCpuDescriptorManager.cpp`)
// ============================================================================

GrD3DCpuDescriptorManager::GrD3DCpuDescriptorManager(GrD3DGpu* gpu)
        : fRTVDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_RTV)
        , fDSVDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_DSV)
        , fShaderViewDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
        , fSamplerDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) {}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createRenderTargetView(
        GrD3DGpu* gpu, ID3D12Resource* textureResource) {
    const GrD3DDescriptorHeap::CPUHandle descriptor = fRTVDescriptorPool.allocateHandle(gpu);
    gpu->device()->CreateRenderTargetView(textureResource, nullptr, descriptor.fHandle);
    return descriptor;
}

void GrD3DCpuDescriptorManager::recycleRenderTargetView(
        const GrD3DDescriptorHeap::CPUHandle& rtvDescriptor) {
    fRTVDescriptorPool.releaseHandle(rtvDescriptor);
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createDepthStencilView(
        GrD3DGpu* gpu, ID3D12Resource* textureResource) {
    const GrD3DDescriptorHeap::CPUHandle descriptor = fDSVDescriptorPool.allocateHandle(gpu);
    gpu->device()->CreateDepthStencilView(textureResource, nullptr, descriptor.fHandle);
    return descriptor;
}

void GrD3DCpuDescriptorManager::recycleDepthStencilView(
        const GrD3DDescriptorHeap::CPUHandle& dsvDescriptor) {
    fDSVDescriptorPool.releaseHandle(dsvDescriptor);
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createConstantBufferView(
        GrD3DGpu* gpu, ID3D12Resource* bufferResource, size_t offset, size_t size) {
    const GrD3DDescriptorHeap::CPUHandle descriptor =
            fShaderViewDescriptorPool.allocateHandle(gpu);
    GaneshD3dCoreCbvDesc rustDesc = skia_rs_ganesh_d3d_core_build_cbv_desc(
            bufferResource->GetGPUVirtualAddress(), offset, size);
    D3D12_CONSTANT_BUFFER_VIEW_DESC desc = {};
    desc.BufferLocation = rustDesc.buffer_location;
    desc.SizeInBytes = rustDesc.size_in_bytes;
    gpu->device()->CreateConstantBufferView(&desc, descriptor.fHandle);
    return descriptor;
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createShaderResourceView(
        GrD3DGpu* gpu,
        ID3D12Resource* resource,
        unsigned int mostDetailedMip,
        unsigned int mipLevels) {
    const GrD3DDescriptorHeap::CPUHandle descriptor =
            fShaderViewDescriptorPool.allocateHandle(gpu);
    GaneshD3dCoreSrvTexture2dDesc rustDesc = skia_rs_ganesh_d3d_core_build_srv_texture2d_desc(
            static_cast<uint32_t>(resource->GetDesc().Format), mostDetailedMip, mipLevels);
    D3D12_SHADER_RESOURCE_VIEW_DESC desc = {};
    desc.Format = static_cast<DXGI_FORMAT>(rustDesc.format);
    desc.ViewDimension = static_cast<D3D12_SRV_DIMENSION>(rustDesc.view_dimension);
    desc.Texture2D.MostDetailedMip = rustDesc.most_detailed_mip;
    desc.Texture2D.MipLevels = rustDesc.mip_levels;
    desc.Shader4ComponentMapping = rustDesc.shader_4_component_mapping;
    gpu->device()->CreateShaderResourceView(resource, &desc, descriptor.fHandle);
    return descriptor;
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createUnorderedAccessView(
        GrD3DGpu* gpu, ID3D12Resource* resource, unsigned int mipSlice) {
    const GrD3DDescriptorHeap::CPUHandle descriptor =
            fShaderViewDescriptorPool.allocateHandle(gpu);
    D3D12_RESOURCE_DESC resDesc = resource->GetDesc();
    GaneshD3dCoreUavDescPlan plan = skia_rs_ganesh_d3d_core_build_uav_desc_plan(
            static_cast<uint32_t>(resDesc.Dimension), static_cast<uint32_t>(resDesc.Format),
            mipSlice);
    if (plan.use_null_desc) {
        gpu->device()->CreateUnorderedAccessView(resource, nullptr, nullptr, descriptor.fHandle);
    } else {
        D3D12_UNORDERED_ACCESS_VIEW_DESC desc = {};
        desc.Format = static_cast<DXGI_FORMAT>(plan.format);
        desc.ViewDimension = static_cast<D3D12_UAV_DIMENSION>(plan.view_dimension);
        desc.Texture2D.MipSlice = plan.mip_slice;
        gpu->device()->CreateUnorderedAccessView(resource, nullptr, &desc, descriptor.fHandle);
    }
    return descriptor;
}

void GrD3DCpuDescriptorManager::recycleShaderView(const GrD3DDescriptorHeap::CPUHandle& view) {
    fShaderViewDescriptorPool.releaseHandle(view);
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::createSampler(
        GrD3DGpu* gpu,
        D3D12_FILTER filter,
        float maxLOD,
        unsigned int maxAnisotropy,
        D3D12_TEXTURE_ADDRESS_MODE addressModeU,
        D3D12_TEXTURE_ADDRESS_MODE addressModeV) {
    const GrD3DDescriptorHeap::CPUHandle descriptor = fSamplerDescriptorPool.allocateHandle(gpu);
    GaneshD3dCoreSamplerDesc rustDesc = skia_rs_ganesh_d3d_core_build_sampler_desc(
            static_cast<uint32_t>(filter), maxLOD, maxAnisotropy,
            static_cast<uint32_t>(addressModeU), static_cast<uint32_t>(addressModeV));
    D3D12_SAMPLER_DESC desc = {};
    desc.Filter = static_cast<D3D12_FILTER>(rustDesc.filter);
    desc.AddressU = static_cast<D3D12_TEXTURE_ADDRESS_MODE>(rustDesc.address_u);
    desc.AddressV = static_cast<D3D12_TEXTURE_ADDRESS_MODE>(rustDesc.address_v);
    desc.AddressW = static_cast<D3D12_TEXTURE_ADDRESS_MODE>(rustDesc.address_w);
    desc.MipLODBias = rustDesc.mip_lod_bias;
    desc.MaxAnisotropy = rustDesc.max_anisotropy;
    desc.ComparisonFunc = static_cast<D3D12_COMPARISON_FUNC>(rustDesc.comparison_func);
    std::memcpy(desc.BorderColor, rustDesc.border_color, sizeof(desc.BorderColor));
    desc.MinLOD = rustDesc.min_lod;
    desc.MaxLOD = rustDesc.max_lod;
    gpu->device()->CreateSampler(&desc, descriptor.fHandle);
    return descriptor;
}

void GrD3DCpuDescriptorManager::recycleSampler(
        const GrD3DDescriptorHeap::CPUHandle& samplerDescriptor) {
    fSamplerDescriptorPool.releaseHandle(samplerDescriptor);
}

std::unique_ptr<GrD3DCpuDescriptorManager::Heap> GrD3DCpuDescriptorManager::Heap::Make(
        GrD3DGpu* gpu, D3D12_DESCRIPTOR_HEAP_TYPE type, unsigned int numDescriptors) {
    std::unique_ptr<GrD3DDescriptorHeap> heap = GrD3DDescriptorHeap::Make(
            gpu, type, numDescriptors, D3D12_DESCRIPTOR_HEAP_FLAG_NONE);
    if (!heap) {
        return nullptr;
    }
    return std::unique_ptr<Heap>(new Heap(heap, numDescriptors));
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::Heap::allocateCPUHandle() {
    SkBitSet::OptionalIndex freeBlock = fFreeBlocks.findFirst();
    SkASSERT(freeBlock.has_value());
    fFreeBlocks.reset(*freeBlock);
    --fFreeCount;
    return fHeap->getCPUHandle(*freeBlock);
}

void GrD3DCpuDescriptorManager::Heap::freeCPUHandle(const GrD3DDescriptorHeap::CPUHandle& handle) {
    SkASSERT(this->ownsHandle(handle));
    size_t index = fHeap->getIndex(handle);
    fFreeBlocks.set(index);
    ++fFreeCount;
}

GrD3DCpuDescriptorManager::HeapPool::HeapPool(GrD3DGpu* gpu, D3D12_DESCRIPTOR_HEAP_TYPE heapType)
        : fMaxAvailableDescriptors(
                  static_cast<int>(skia_rs_ganesh_d3d_core_cpu_pool_initial_descriptors()))
        , fHeapType(heapType) {
    std::unique_ptr<GrD3DCpuDescriptorManager::Heap> heap =
            GrD3DCpuDescriptorManager::Heap::Make(gpu, fHeapType, fMaxAvailableDescriptors);
    fDescriptorHeaps.push_back(std::move(heap));
}

GrD3DDescriptorHeap::CPUHandle GrD3DCpuDescriptorManager::HeapPool::allocateHandle(GrD3DGpu* gpu) {
    for (unsigned int i = 0; i < fDescriptorHeaps.size(); ++i) {
        if (fDescriptorHeaps[i]->canAllocate()) {
            return fDescriptorHeaps[i]->allocateCPUHandle();
        }
    }

    GaneshD3dCoreCpuPoolGrowth growth = skia_rs_ganesh_d3d_core_cpu_pool_next_growth(
            static_cast<uint32_t>(fMaxAvailableDescriptors));
    std::unique_ptr<GrD3DCpuDescriptorManager::Heap> heap =
            GrD3DCpuDescriptorManager::Heap::Make(gpu, fHeapType, growth.alloc_descriptors);
    SkASSERT(heap);

    fDescriptorHeaps.push_back(std::move(heap));
    fMaxAvailableDescriptors = static_cast<int>(growth.next_max_available);
    return fDescriptorHeaps.back()->allocateCPUHandle();
}

void GrD3DCpuDescriptorManager::HeapPool::releaseHandle(
        const GrD3DDescriptorHeap::CPUHandle& dsvDescriptor) {
    for (unsigned int i = 0; i < fDescriptorHeaps.size(); ++i) {
        if (fDescriptorHeaps[i]->ownsHandle(dsvDescriptor)) {
            fDescriptorHeaps[i]->freeCPUHandle(dsvDescriptor);
            return;
        }
    }
    SkASSERT(false);
}

// ============================================================================
// 15. GrD3DDescriptorTableManager (`GrD3DDescriptorTableManager.cpp`)
// ============================================================================

GrD3DDescriptorTableManager::GrD3DDescriptorTableManager(GrD3DGpu* gpu)
        : fShaderViewDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV)
        , fSamplerDescriptorPool(gpu, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER) {}

sk_sp<GrD3DDescriptorTable> GrD3DDescriptorTableManager::createShaderViewTable(GrD3DGpu* gpu,
                                                                               unsigned int size) {
    return fShaderViewDescriptorPool.allocateTable(gpu, size);
}

sk_sp<GrD3DDescriptorTable> GrD3DDescriptorTableManager::createSamplerTable(GrD3DGpu* gpu,
                                                                            unsigned int size) {
    return fSamplerDescriptorPool.allocateTable(gpu, size);
}

void GrD3DDescriptorTableManager::prepForSubmit(GrD3DGpu* gpu) {
    fShaderViewDescriptorPool.prepForSubmit(gpu);
    fSamplerDescriptorPool.prepForSubmit(gpu);
}

void GrD3DDescriptorTableManager::recycle(Heap* heap) {
    sk_sp<Heap> wrappedHeap(heap);
    SkASSERT(heap);
    switch (heap->type()) {
        case D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV:
            fShaderViewDescriptorPool.recycle(std::move(wrappedHeap));
            break;
        case D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER:
            fSamplerDescriptorPool.recycle(std::move(wrappedHeap));
            break;
        default:
            SkUNREACHABLE;
    }
}

sk_sp<GrD3DDescriptorTableManager::Heap> GrD3DDescriptorTableManager::Heap::Make(
        GrD3DGpu* gpu, D3D12_DESCRIPTOR_HEAP_TYPE type, unsigned int descriptorCount) {
    std::unique_ptr<GrD3DDescriptorHeap> heap = GrD3DDescriptorHeap::Make(
            gpu, type, descriptorCount, D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE);
    if (!heap) {
        return nullptr;
    }
    return sk_sp<GrD3DDescriptorTableManager::Heap>(new Heap(gpu, heap, type, descriptorCount));
}

sk_sp<GrD3DDescriptorTable> GrD3DDescriptorTableManager::Heap::allocateTable(unsigned int count) {
    SkASSERT(fDescriptorCount - fNextAvailable >= count);
    unsigned int startIndex = fNextAvailable;
    fNextAvailable += count;
    return sk_sp<GrD3DDescriptorTable>(new GrD3DDescriptorTable(
            fHeap->getCPUHandle(startIndex).fHandle, fHeap->getGPUHandle(startIndex).fHandle,
            fHeap->descriptorHeap(), fType));
}

void GrD3DDescriptorTableManager::Heap::onRecycle() const {
    fGpu->resourceProvider().descriptorTableMgr()->recycle(const_cast<Heap*>(this));
}

GrD3DDescriptorTableManager::HeapPool::HeapPool(GrD3DGpu* gpu, D3D12_DESCRIPTOR_HEAP_TYPE heapType)
        : fHeapType(heapType)
        , fCurrentHeapDescriptorCount(kInitialHeapDescriptorCount) {
    sk_sp<Heap> heap = Heap::Make(gpu, fHeapType, fCurrentHeapDescriptorCount);
    fDescriptorHeaps.push_back(std::move(heap));
}

sk_sp<GrD3DDescriptorTable> GrD3DDescriptorTableManager::HeapPool::allocateTable(
        GrD3DGpu* gpu, unsigned int count) {
    while (!fDescriptorHeaps.empty()) {
        auto& heap = fDescriptorHeaps.back();
        if (heap->canAllocate(count)) {
            if (!heap->used()) {
                gpu->currentCommandList()->addRecycledResource(heap);
            }
            return heap->allocateTable(count);
        }
        fDescriptorHeaps.pop_back();
    }

    fCurrentHeapDescriptorCount =
            skia_rs_ganesh_d3d_core_gpu_table_pool_grow_count(fCurrentHeapDescriptorCount);
    sk_sp<GrD3DDescriptorTableManager::Heap> heap =
            GrD3DDescriptorTableManager::Heap::Make(gpu, fHeapType, fCurrentHeapDescriptorCount);
    gpu->currentCommandList()->addRecycledResource(heap);
    fDescriptorHeaps.push_back(std::move(heap));
    return fDescriptorHeaps.back()->allocateTable(count);
}

sk_sp<GrD3DDescriptorTableManager::Heap>&
GrD3DDescriptorTableManager::HeapPool::currentDescriptorHeap() {
    SkASSERT(!fDescriptorHeaps.empty());
    return fDescriptorHeaps.back();
}

void GrD3DDescriptorTableManager::HeapPool::prepForSubmit(GrD3DGpu* gpu) {
    if (fDescriptorHeaps.back()->used()) {
        fDescriptorHeaps.pop_back();
    }
    if (fDescriptorHeaps.empty()) {
        fCurrentHeapDescriptorCount =
                skia_rs_ganesh_d3d_core_gpu_table_pool_clamp_count(fCurrentHeapDescriptorCount);
        sk_sp<GrD3DDescriptorTableManager::Heap> heap =
                GrD3DDescriptorTableManager::Heap::Make(gpu, fHeapType,
                                                        fCurrentHeapDescriptorCount);
        fDescriptorHeaps.push_back(std::move(heap));
    }
}

void GrD3DDescriptorTableManager::HeapPool::recycle(sk_sp<Heap> heap) {
    SkASSERT(heap);
    if (skia_rs_ganesh_d3d_core_gpu_table_pool_should_recycle(
                heap->descriptorCount(), fCurrentHeapDescriptorCount)) {
        heap->reset();
        fDescriptorHeaps.push_back(std::move(heap));
    }
}

// ============================================================================
// 16. GrD3DRootSignature (`GrD3DRootSignature.cpp`)
// ============================================================================

sk_sp<GrD3DRootSignature> GrD3DRootSignature::Make(GrD3DGpu* gpu,
                                                   int numTextureSamplers,
                                                   int numUAVs) {
    GaneshD3dCoreRootSignatureLayout* layout =
            skia_rs_ganesh_d3d_core_root_sig_layout_create(numTextureSamplers, numUAVs);
    if (!layout) {
        return nullptr;
    }

    size_t shaderViewCount =
            skia_rs_ganesh_d3d_core_root_sig_layout_shader_view_range_count(layout);
    size_t samplerCount = skia_rs_ganesh_d3d_core_root_sig_layout_sampler_range_count(layout);
    size_t paramCount = skia_rs_ganesh_d3d_core_root_sig_layout_param_count(layout);

    skia_private::AutoTArray<D3D12_DESCRIPTOR_RANGE> shaderViewRanges(shaderViewCount);
    for (size_t i = 0; i < shaderViewCount; ++i) {
        GaneshD3dCoreDescriptorRangeSpec r = {};
        skia_rs_ganesh_d3d_core_root_sig_layout_shader_view_range_at(layout, i, &r);
        shaderViewRanges[i].RangeType = static_cast<D3D12_DESCRIPTOR_RANGE_TYPE>(r.range_type);
        shaderViewRanges[i].NumDescriptors = r.num_descriptors;
        shaderViewRanges[i].BaseShaderRegister = r.base_shader_register;
        shaderViewRanges[i].RegisterSpace = r.register_space;
        shaderViewRanges[i].OffsetInDescriptorsFromTableStart =
                r.offset_in_descriptors_from_table_start;
    }

    skia_private::AutoTArray<D3D12_DESCRIPTOR_RANGE> samplerRanges(samplerCount);
    for (size_t i = 0; i < samplerCount; ++i) {
        GaneshD3dCoreDescriptorRangeSpec r = {};
        skia_rs_ganesh_d3d_core_root_sig_layout_sampler_range_at(layout, i, &r);
        samplerRanges[i].RangeType = static_cast<D3D12_DESCRIPTOR_RANGE_TYPE>(r.range_type);
        samplerRanges[i].NumDescriptors = r.num_descriptors;
        samplerRanges[i].BaseShaderRegister = r.base_shader_register;
        samplerRanges[i].RegisterSpace = r.register_space;
        samplerRanges[i].OffsetInDescriptorsFromTableStart =
                r.offset_in_descriptors_from_table_start;
    }

    D3D12_ROOT_PARAMETER parameters[kParamIndexCount] = {};
    SkASSERT(paramCount <= kParamIndexCount);
    for (size_t i = 0; i < paramCount; ++i) {
        GaneshD3dCoreRootParameterSpec p = {};
        skia_rs_ganesh_d3d_core_root_sig_layout_param_at(layout, i, &p);
        parameters[i].ParameterType = static_cast<D3D12_ROOT_PARAMETER_TYPE>(p.parameter_type);
        parameters[i].ShaderVisibility = static_cast<D3D12_SHADER_VISIBILITY>(p.shader_visibility);
        if (parameters[i].ParameterType == D3D12_ROOT_PARAMETER_TYPE_CBV) {
            parameters[i].Descriptor.ShaderRegister = p.cbv_shader_register;
            parameters[i].Descriptor.RegisterSpace = p.cbv_register_space;
        } else if (parameters[i].ParameterType == D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE) {
            parameters[i].DescriptorTable.NumDescriptorRanges = p.num_descriptor_ranges;
            parameters[i].DescriptorTable.pDescriptorRanges =
                    (p.table_kind == 0) ? shaderViewRanges.get() : samplerRanges.get();
        }
    }

    D3D12_ROOT_SIGNATURE_DESC rootDesc = {};
    rootDesc.NumParameters = static_cast<UINT>(paramCount);
    rootDesc.pParameters = parameters;
    rootDesc.NumStaticSamplers = 0;
    rootDesc.pStaticSamplers = nullptr;
    rootDesc.Flags = static_cast<D3D12_ROOT_SIGNATURE_FLAGS>(
            skia_rs_ganesh_d3d_core_root_sig_layout_flags(layout));

    skia_rs_ganesh_d3d_core_root_sig_layout_destroy(layout);

    gr_cp<ID3DBlob> rootSigBinary;
    gr_cp<ID3DBlob> error;
    HRESULT hr = D3D12SerializeRootSignature(
            &rootDesc, D3D_ROOT_SIGNATURE_VERSION_1_0, &rootSigBinary, &error);
    if (!SUCCEEDED(hr)) {
        SkDebugf("Failed to serialize root signature. Error: %s\n",
                 error ? reinterpret_cast<char*>(error->GetBufferPointer()) : "<none>");
        return nullptr;
    }

    gr_cp<ID3D12RootSignature> rootSig;
    hr = gpu->device()->CreateRootSignature(0, rootSigBinary->GetBufferPointer(),
                                            rootSigBinary->GetBufferSize(), IID_PPV_ARGS(&rootSig));
    if (!SUCCEEDED(hr)) {
        SkDebugf("Failed to create root signature.\n");
        return nullptr;
    }

    return sk_sp<GrD3DRootSignature>(
            new GrD3DRootSignature(std::move(rootSig), numTextureSamplers, numUAVs));
}

GrD3DRootSignature::GrD3DRootSignature(gr_cp<ID3D12RootSignature> rootSig,
                                       int numTextureSamplers,
                                       int numUAVs)
        : fRootSignature(std::move(rootSig))
        , fNumTextureSamplers(numTextureSamplers)
        , fNumUAVs(numUAVs) {}

bool GrD3DRootSignature::isCompatible(int numTextureSamplers, int numUAVs) const {
    return skia_rs_ganesh_d3d_core_root_sig_is_compatible(
            fNumTextureSamplers, fNumUAVs, numTextureSamplers, numUAVs);
}
