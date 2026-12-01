/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.5 C++/Rust FFI bridge (Part 3 of 3):
// Replaces 4 C++ files under `src/gpu/ganesh/mock/`:
//   GrMockBackendSurface.cpp, GrMockCaps.cpp, GrMockGpu.cpp, GrMockTypes.cpp

#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/mock/GrMockBackendSurface.h"
#include "include/gpu/ganesh/mock/GrMockTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"
#include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#include "src/gpu/ganesh/mock/GrMockAttachment.h"
#include "src/gpu/ganesh/mock/GrMockBuffer.h"
#include "src/gpu/ganesh/mock/GrMockCaps.h"
#include "src/gpu/ganesh/mock/GrMockGpu.h"
#include "src/gpu/ganesh/mock/GrMockOpsRenderPass.h"
#include "src/gpu/ganesh/mock/GrMockTexture.h"
#include "src/gpu/ganesh/mock/GrMockTypesPriv.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <vector>

using namespace skia_private;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);

struct FfiMockSurfaceInfo {
    uint32_t sample_count;
    uint32_t level_count;
    bool is_protected;
    uint32_t color_type;
    uint32_t compression;
};

extern "C" {

bool skia_rs_ganesh_core_mock_format_validate(
        uint32_t color_type, uint32_t compression, bool is_stencil);
size_t skia_rs_ganesh_core_mock_format_bpb(
        uint32_t color_type, uint32_t compression, bool is_stencil);
int32_t skia_rs_ganesh_core_mock_format_stencil_bits(bool is_stencil);
uint32_t skia_rs_ganesh_core_mock_format_channel_mask(uint32_t color_type);
void skia_rs_ganesh_core_mock_format_to_string(
        uint32_t color_type, uint32_t compression, bool is_stencil,
        BytesOutCb out_cb, void* ctx);

int32_t skia_rs_ganesh_core_mock_rt_sample_count(int32_t request_count, int32_t renderability);
uint64_t skia_rs_ganesh_core_mock_compute_format_key(uint32_t color_type);
size_t skia_rs_ganesh_core_mock_testing_combos_count();
bool skia_rs_ganesh_core_mock_testing_combo_at(
        size_t idx, uint32_t* out_color_type, uint32_t* out_compression);

int32_t skia_rs_ganesh_core_mock_next_internal_tex_id();
int32_t skia_rs_ganesh_core_mock_next_external_tex_id();
int32_t skia_rs_ganesh_core_mock_next_internal_rt_id();
int32_t skia_rs_ganesh_core_mock_next_external_rt_id();
uint32_t skia_rs_ganesh_core_mock_mipmap_status_for_create(int32_t mip_level_count);
uint32_t skia_rs_ganesh_core_mock_mipmap_status_for_flag(bool has_mips);
FfiMockSurfaceInfo skia_rs_ganesh_core_mock_spec_to_surface_info(
        uint32_t color_type, uint32_t compression, uint32_t sample_count,
        uint32_t level_count, bool is_protected);

}  // extern "C"

}  // namespace

// ============================================================================
// 1. GrMockBackendSurface.cpp
// ============================================================================

class GrMockBackendFormatData final : public GrBackendFormatData {
public:
    GrMockBackendFormatData(GrColorType colorType,
                            SkTextureCompressionType compression,
                            bool isStencilFormat)
            : fColorType(colorType)
            , fCompressionType(compression)
            , fIsStencilFormat(isStencilFormat) {
        SkASSERT(skia_rs_ganesh_core_mock_format_validate(
                static_cast<uint32_t>(fColorType),
                static_cast<uint32_t>(fCompressionType),
                fIsStencilFormat));
    }

    GrColorType colorType() const { return fColorType; }
    SkTextureCompressionType compressionType() const override { return fCompressionType; }
    bool isStencilFormat() const { return fIsStencilFormat; }

private:
    size_t bytesPerBlock() const override {
        return skia_rs_ganesh_core_mock_format_bpb(
                static_cast<uint32_t>(fColorType),
                static_cast<uint32_t>(fCompressionType),
                fIsStencilFormat);
    }

    int stencilBits() const override {
        return skia_rs_ganesh_core_mock_format_stencil_bits(fIsStencilFormat);
    }

    uint32_t channelMask() const override {
        return skia_rs_ganesh_core_mock_format_channel_mask(static_cast<uint32_t>(fColorType));
    }

    GrColorFormatDesc desc() const override { return GrGetColorTypeDesc(fColorType); }

    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMock);
        if (auto otherMock = static_cast<const GrMockBackendFormatData*>(that)) {
            return fColorType == otherMock->fColorType &&
                   fCompressionType == otherMock->fCompressionType &&
                   fIsStencilFormat == otherMock->fIsStencilFormat;
        }
        return false;
    }

    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        std::string out;
        skia_rs_ganesh_core_mock_format_to_string(
                static_cast<uint32_t>(fColorType),
                static_cast<uint32_t>(fCompressionType),
                fIsStencilFormat,
                [](const uint8_t* ptr, size_t len, void* ctx) {
                    static_cast<std::string*>(ctx)->assign(
                            reinterpret_cast<const char*>(ptr), len);
                },
                &out);
        return out;
#else
        return "";
#endif
    }

    void copyTo(AnyFormatData& formatData) const override {
        formatData.emplace<GrMockBackendFormatData>(fColorType, fCompressionType, fIsStencilFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMock; }
#endif

    GrColorType fColorType;
    SkTextureCompressionType fCompressionType;
    bool fIsStencilFormat;
};

static const GrMockBackendFormatData* get_and_cast_data(const GrBackendFormat& format) {
    auto data = GrBackendSurfacePriv::GetBackendData(format);
    SkASSERT(!data || data->type() == GrBackendApi::kMock);
    return static_cast<const GrMockBackendFormatData*>(data);
}

namespace GrBackendFormats {

GrBackendFormat MakeMockColorType(GrColorType colorType) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D,
            GrBackendApi::kMock,
            GrMockBackendFormatData(colorType, SkTextureCompressionType::kNone, false));
}

GrBackendFormat MakeMockCompressionType(SkTextureCompressionType compression) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D,
            GrBackendApi::kMock,
            GrMockBackendFormatData(GrColorType::kUnknown, compression, false));
}

GrBackendFormat MakeMockStencilFormat() {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D,
            GrBackendApi::kMock,
            GrMockBackendFormatData(GrColorType::kUnknown, SkTextureCompressionType::kNone, true));
}

GrColorType AsMockColorType(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kMock) {
        return get_and_cast_data(format)->colorType();
    }
    return GrColorType::kUnknown;
}

SkTextureCompressionType AsMockCompressionType(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kMock) {
        return get_and_cast_data(format)->compressionType();
    }
    return SkTextureCompressionType::kNone;
}

bool IsMockStencilFormat(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kMock) {
        return get_and_cast_data(format)->isStencilFormat();
    }
    return false;
}

}  // namespace GrBackendFormats

class GrMockBackendTextureData final : public GrBackendTextureData {
public:
    GrMockBackendTextureData(const GrMockTextureInfo& info) : fInfo(info) {}
    const GrMockTextureInfo& info() const { return fInfo; }

private:
    void copyTo(AnyTextureData& textureData) const override {
        textureData.emplace<GrMockBackendTextureData>(fInfo);
    }
    bool isProtected() const override { return fInfo.isProtected(); }
#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMock);
        if (auto otherMock = static_cast<const GrMockBackendTextureData*>(that)) {
            return fInfo == otherMock->fInfo;
        }
        return false;
    }
#endif
    bool isSameTexture(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMock);
        if (auto otherMock = static_cast<const GrMockBackendTextureData*>(that)) {
            return fInfo.id() == otherMock->fInfo.id();
        }
        return false;
    }
    GrBackendFormat getBackendFormat() const override { return fInfo.getBackendFormat(); }
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMock; }
#endif
    GrMockTextureInfo fInfo;
};

static const GrMockBackendTextureData* get_and_cast_data(const GrBackendTexture& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kMock);
    return static_cast<const GrMockBackendTextureData*>(data);
}

namespace GrBackendTextures {

GrBackendTexture MakeMock(int width,
                          int height,
                          skgpu::Mipmapped mipmapped,
                          const GrMockTextureInfo& mockInfo,
                          std::string_view label) {
    return GrBackendSurfacePriv::MakeGrBackendTexture(width,
                                                      height,
                                                      label,
                                                      mipmapped,
                                                      GrBackendApi::kMock,
                                                      GrTextureType::k2D,
                                                      GrMockBackendTextureData(mockInfo));
}

GrMockTextureInfo GetMockTextureInfo(const GrBackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kMock) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendTexture\n");
        return {};
    }
    return get_and_cast_data(tex)->info();
}

}  // namespace GrBackendTextures

class GrMockBackendRenderTargetData final : public GrBackendRenderTargetData {
public:
    GrMockBackendRenderTargetData(const GrMockRenderTargetInfo& info) : fInfo(info) {}
    const GrMockRenderTargetInfo& info() const { return fInfo; }

private:
    void copyTo(AnyRenderTargetData& rtData) const override {
        rtData.emplace<GrMockBackendRenderTargetData>(fInfo);
    }
    bool isProtected() const override { return fInfo.isProtected(); }
#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendRenderTargetData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMock);
        if (auto otherMock = static_cast<const GrMockBackendRenderTargetData*>(that)) {
            return fInfo == otherMock->fInfo;
        }
        return false;
    }
#endif
    GrBackendFormat getBackendFormat() const override { return fInfo.getBackendFormat(); }
#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMock; }
#endif
    GrMockRenderTargetInfo fInfo;
};

static const GrMockBackendRenderTargetData* get_and_cast_data(const GrBackendRenderTarget& rt) {
    auto data = GrBackendSurfacePriv::GetBackendData(rt);
    SkASSERT(!data || data->type() == GrBackendApi::kMock);
    return static_cast<const GrMockBackendRenderTargetData*>(data);
}

namespace GrBackendRenderTargets {

GrBackendRenderTarget MakeMock(int width,
                               int height,
                               int sampleCnt,
                               int stencilBits,
                               const GrMockRenderTargetInfo& mockInfo) {
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            std::max(1, sampleCnt),
            stencilBits,
            GrBackendApi::kMock,
            false,
            GrMockBackendRenderTargetData(mockInfo));
}

GrMockRenderTargetInfo GetMockRenderTargetInfo(const GrBackendRenderTarget& rt) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kMock) {
        SkDEBUGFAIL("Mismatching backend or uninitialized GrBackendRenderTarget\n");
        return {};
    }
    return get_and_cast_data(rt)->info();
}

}  // namespace GrBackendRenderTargets

// ============================================================================
// 2. GrMockCaps.cpp
// ============================================================================

int GrMockCaps::getRenderTargetSampleCount(int requestCount, GrColorType ct) const {
    return skia_rs_ganesh_core_mock_rt_sample_count(
            requestCount, static_cast<int32_t>(fOptions.fConfigOptions[(int)ct].fRenderability));
}

GrProgramDesc GrMockCaps::makeDesc(GrRenderTarget* /* rt */,
                                   const GrProgramInfo& programInfo,
                                   ProgramDescOverrideFlags overrideFlags) const {
    SkASSERT(overrideFlags == ProgramDescOverrideFlags::kNone);
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);
    return desc;
}

uint64_t GrMockCaps::computeFormatKey(const GrBackendFormat& format) const {
#ifdef SK_DEBUG
    SkTextureCompressionType compression = GrBackendFormats::AsMockCompressionType(format);
    SkASSERT(compression == SkTextureCompressionType::kNone);
#endif
    auto ct = GrBackendFormats::AsMockColorType(format);
    return skia_rs_ganesh_core_mock_compute_format_key(static_cast<uint32_t>(ct));
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrMockCaps::getTestingCombinations() const {
    size_t count = skia_rs_ganesh_core_mock_testing_combos_count();
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        uint32_t ctRaw = 0;
        uint32_t compRaw = 0;
        if (skia_rs_ganesh_core_mock_testing_combo_at(i, &ctRaw, &compRaw)) {
            auto ct = static_cast<GrColorType>(ctRaw);
            auto comp = static_cast<SkTextureCompressionType>(compRaw);
            GrBackendFormat fmt = (comp == SkTextureCompressionType::kNone)
                                          ? GrBackendFormats::MakeMockColorType(ct)
                                          : GrBackendFormats::MakeMockCompressionType(comp);
            combos.push_back({ct, fmt});
        }
    }
#ifdef SK_DEBUG
    for (const GrTest::TestFormatColorTypeCombination& combo : combos) {
        SkASSERT(this->onAreColorTypeAndFormatCompatible(combo.fColorType, combo.fFormat));
    }
#endif
    return combos;
}
#endif

// ============================================================================
// 3. GrMockGpu.cpp
// ============================================================================

int GrMockGpu::NextInternalTextureID() {
    return skia_rs_ganesh_core_mock_next_internal_tex_id();
}

int GrMockGpu::NextExternalTextureID() {
    return skia_rs_ganesh_core_mock_next_external_tex_id();
}

int GrMockGpu::NextInternalRenderTargetID() {
    return skia_rs_ganesh_core_mock_next_internal_rt_id();
}

int GrMockGpu::NextExternalRenderTargetID() {
    return skia_rs_ganesh_core_mock_next_external_rt_id();
}

std::unique_ptr<GrGpu> GrMockGpu::Make(const GrMockOptions* mockOptions,
                                       const GrContextOptions& contextOptions,
                                       GrDirectContext* direct) {
    static const GrMockOptions kDefaultOptions = GrMockOptions();
    if (!mockOptions) {
        mockOptions = &kDefaultOptions;
    }
    return std::unique_ptr<GrGpu>(new GrMockGpu(direct, *mockOptions, contextOptions));
}

GrOpsRenderPass* GrMockGpu::onGetOpsRenderPass(GrRenderTarget* rt,
                                               bool /*useMSAASurface*/,
                                               GrAttachment*,
                                               GrSurfaceOrigin origin,
                                               const SkIRect& bounds,
                                               const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
                                               const GrOpsRenderPass::StencilLoadAndStoreInfo&,
                                               const TArray<GrSurfaceProxy*, true>& sampledProxies,
                                               GrXferBarrierFlags renderPassXferBarriers) {
    return new GrMockOpsRenderPass(this, rt, origin, colorInfo);
}

void GrMockGpu::submit(GrOpsRenderPass* renderPass) {
    for (int i = 0; i < static_cast<GrMockOpsRenderPass*>(renderPass)->numDraws(); ++i) {
        fStats.incNumDraws();
    }
    delete renderPass;
}

GrMockGpu::GrMockGpu(GrDirectContext* direct, const GrMockOptions& options,
                     const GrContextOptions& contextOptions)
        : INHERITED(direct), fMockOptions(options) {
    this->initCaps(sk_make_sp<GrMockCaps>(contextOptions, options));
}

GrMockGpu::~GrMockGpu() {}

GrThreadSafePipelineBuilder* GrMockGpu::pipelineBuilder() { return nullptr; }
sk_sp<GrThreadSafePipelineBuilder> GrMockGpu::refPipelineBuilder() { return nullptr; }

sk_sp<GrTexture> GrMockGpu::onCreateTexture(SkISize dimensions,
                                            const GrBackendFormat& format,
                                            GrRenderable renderable,
                                            int renderTargetSampleCnt,
                                            skgpu::Budgeted budgeted,
                                            GrProtected isProtected,
                                            int mipLevelCount,
                                            uint32_t levelClearMask,
                                            std::string_view label) {
    if (fMockOptions.fFailTextureAllocations) {
        return nullptr;
    }
    SkASSERT(GrBackendFormats::AsMockCompressionType(format) == SkTextureCompressionType::kNone);
    GrColorType ct = GrBackendFormats::AsMockColorType(format);
    SkASSERT(ct != GrColorType::kUnknown);

    auto mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_core_mock_mipmap_status_for_create(mipLevelCount));
    GrMockTextureInfo texInfo(ct, SkTextureCompressionType::kNone, NextInternalTextureID(),
                              isProtected);
    if (renderable == GrRenderable::kYes) {
        GrMockRenderTargetInfo rtInfo(ct, NextInternalRenderTargetID(), isProtected);
        return sk_sp<GrTexture>(new GrMockTextureRenderTarget(this, budgeted, dimensions,
                                                              renderTargetSampleCnt,
                                                              mipmapStatus,
                                                              texInfo,
                                                              rtInfo,
                                                              label));
    }
    return sk_sp<GrTexture>(new GrMockTexture(
            this, budgeted, dimensions, mipmapStatus, texInfo, label));
}

sk_sp<GrTexture> GrMockGpu::onCreateCompressedTexture(SkISize dimensions,
                                                      const GrBackendFormat& format,
                                                      skgpu::Budgeted budgeted,
                                                      skgpu::Mipmapped mipmapped,
                                                      GrProtected isProtected,
                                                      const void* data,
                                                      size_t dataSize) {
    if (fMockOptions.fFailTextureAllocations) {
        return nullptr;
    }
#ifdef SK_DEBUG
    SkTextureCompressionType compression = GrBackendFormats::AsMockCompressionType(format);
    SkASSERT(compression != SkTextureCompressionType::kNone);
#endif
    auto mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_core_mock_mipmap_status_for_flag(mipmapped == skgpu::Mipmapped::kYes));
    GrMockTextureInfo texInfo(GrColorType::kUnknown,
                              GrBackendFormats::AsMockCompressionType(format),
                              NextInternalTextureID(),
                              isProtected);
    return sk_sp<GrTexture>(new GrMockTexture(
            this, budgeted, dimensions, mipmapStatus, texInfo,
            "MockGpu_CreateCompressedTexture"));
}

sk_sp<GrTexture> GrMockGpu::onWrapBackendTexture(const GrBackendTexture& tex,
                                                 GrWrapOwnership ownership,
                                                 GrWrapCacheable wrapType,
                                                 GrIOType ioType) {
    SkASSERT(tex.backend() == GrBackendApi::kMock);
    GrMockTextureInfo texInfo = GrBackendTextures::GetMockTextureInfo(tex);
    if (texInfo.compressionType() != SkTextureCompressionType::kNone) {
        return nullptr;
    }
    auto mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_core_mock_mipmap_status_for_flag(tex.hasMipmaps()));
    return sk_sp<GrTexture>(new GrMockTexture(this,
                                              tex.dimensions(),
                                              mipmapStatus,
                                              texInfo,
                                              wrapType,
                                              ioType,
                                              "MockGpu_WrapBackendTexture"));
}

sk_sp<GrTexture> GrMockGpu::onWrapCompressedBackendTexture(const GrBackendTexture& tex,
                                                           GrWrapOwnership ownership,
                                                           GrWrapCacheable wrapType) {
    return nullptr;
}

sk_sp<GrTexture> GrMockGpu::onWrapRenderableBackendTexture(const GrBackendTexture& tex,
                                                           int sampleCnt,
                                                           GrWrapOwnership ownership,
                                                           GrWrapCacheable cacheable) {
    SkASSERT(tex.backend() == GrBackendApi::kMock);
    GrMockTextureInfo texInfo = GrBackendTextures::GetMockTextureInfo(tex);
    SkASSERT(texInfo.compressionType() == SkTextureCompressionType::kNone);

    auto mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_core_mock_mipmap_status_for_flag(tex.hasMipmaps()));
    GrMockRenderTargetInfo rtInfo(texInfo.colorType(), NextInternalRenderTargetID(),
                                  texInfo.getProtected());
    return sk_sp<GrTexture>(
            new GrMockTextureRenderTarget(this,
                                          tex.dimensions(),
                                          sampleCnt,
                                          mipmapStatus,
                                          texInfo,
                                          rtInfo,
                                          cacheable,
                                          "MockGpu_WrapRenderableBackendTexture"));
}

sk_sp<GrRenderTarget> GrMockGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& rt) {
    SkASSERT(rt.backend() == GrBackendApi::kMock);
    GrMockRenderTargetInfo info = GrBackendRenderTargets::GetMockRenderTargetInfo(rt);
    return sk_sp<GrRenderTarget>(
            new GrMockRenderTarget(this,
                                   GrMockRenderTarget::kWrapped,
                                   rt.dimensions(),
                                   rt.sampleCnt(),
                                   info,
                                   "MockGpu_WrapBackendRenderTarget"));
}

sk_sp<GrGpuBuffer> GrMockGpu::onCreateBuffer(size_t sizeInBytes,
                                             GrGpuBufferType type,
                                             GrAccessPattern accessPattern) {
    return sk_sp<GrGpuBuffer>(
            new GrMockBuffer(this, sizeInBytes, type, accessPattern, "MockGpu_CreateBuffer"));
}

sk_sp<GrAttachment> GrMockGpu::makeStencilAttachment(const GrBackendFormat& /*colorFormat*/,
                                                     SkISize dimensions, int numStencilSamples) {
    fStats.incStencilAttachmentCreates();
    return sk_sp<GrAttachment>(new GrMockAttachment(this,
                                                    dimensions,
                                                    GrAttachment::UsageFlags::kStencilAttachment,
                                                    numStencilSamples,
                                                    "MockGpu_MakeStencilAttachment"));
}

GrBackendTexture GrMockGpu::onCreateBackendTexture(SkISize dimensions,
                                                   const GrBackendFormat& format,
                                                   GrRenderable,
                                                   skgpu::Mipmapped mipmapped,
                                                   GrProtected isProtected,
                                                   std::string_view label) {
    SkTextureCompressionType compression = GrBackendFormats::AsMockCompressionType(format);
    if (compression != SkTextureCompressionType::kNone) {
        return {};
    }
    auto colorType = GrBackendFormats::AsMockColorType(format);
    if (!this->caps()->isFormatTexturable(format, GrTextureType::k2D)) {
        return GrBackendTexture();
    }
    GrMockTextureInfo info(colorType, SkTextureCompressionType::kNone, NextExternalTextureID(),
                           isProtected);
    fOutstandingTestingOnlyTextureIDs.add(info.id());
    return GrBackendTextures::MakeMock(dimensions.width(), dimensions.height(), mipmapped, info);
}

GrBackendTexture GrMockGpu::onCreateCompressedBackendTexture(SkISize dimensions,
                                                             const GrBackendFormat& format,
                                                             skgpu::Mipmapped mipmapped,
                                                             GrProtected isProtected) {
    SkTextureCompressionType compression = GrBackendFormats::AsMockCompressionType(format);
    if (compression == SkTextureCompressionType::kNone) {
        return {};
    }
    if (!this->caps()->isFormatTexturable(format, GrTextureType::k2D)) {
        return {};
    }
    GrMockTextureInfo info(GrColorType::kUnknown, compression, NextExternalTextureID(),
                           isProtected);
    fOutstandingTestingOnlyTextureIDs.add(info.id());
    return GrBackendTextures::MakeMock(dimensions.width(), dimensions.height(), mipmapped, info);
}

void GrMockGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    SkASSERT(tex.backend() == GrBackendApi::kMock);
    GrMockTextureInfo info = GrBackendTextures::GetMockTextureInfo(tex);
    fOutstandingTestingOnlyTextureIDs.remove(info.id());
}

#if defined(GPU_TEST_UTILS)
bool GrMockGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    SkASSERT(tex.backend() == GrBackendApi::kMock);
    GrMockTextureInfo info = GrBackendTextures::GetMockTextureInfo(tex);
    return fOutstandingTestingOnlyTextureIDs.contains(info.id());
}

GrBackendRenderTarget GrMockGpu::createTestingOnlyBackendRenderTarget(SkISize dimensions,
                                                                      GrColorType colorType,
                                                                      int sampleCnt,
                                                                      GrProtected isProtected) {
    GrMockRenderTargetInfo info(colorType, NextExternalRenderTargetID(), isProtected);
    static constexpr int kStencilBits = 8;
    return GrBackendRenderTargets::MakeMock(
            dimensions.width(), dimensions.height(), sampleCnt, kStencilBits, info);
}

void GrMockGpu::deleteTestingOnlyBackendRenderTarget(const GrBackendRenderTarget&) {}
#endif

// ============================================================================
// 4. GrMockTypes.cpp
// ============================================================================

GrBackendFormat GrMockRenderTargetInfo::getBackendFormat() const {
    return GrBackendFormats::MakeMockColorType(fColorType);
}

GrBackendFormat GrMockTextureInfo::getBackendFormat() const {
    if (fColorType != GrColorType::kUnknown) {
        return GrBackendFormats::MakeMockColorType(fColorType);
    }
    SkASSERT(fCompressionType != SkTextureCompressionType::kNone);
    return GrBackendFormats::MakeMockCompressionType(fCompressionType);
}

GrMockSurfaceInfo GrMockTextureSpecToSurfaceInfo(const GrMockTextureSpec& mockSpec,
                                                 uint32_t sampleCount,
                                                 uint32_t levelCount,
                                                 GrProtected isProtected) {
    FfiMockSurfaceInfo raw = skia_rs_ganesh_core_mock_spec_to_surface_info(
            static_cast<uint32_t>(mockSpec.fColorType),
            static_cast<uint32_t>(mockSpec.fCompressionType),
            sampleCount,
            levelCount,
            isProtected == GrProtected::kYes);
    GrMockSurfaceInfo info;
    info.fSampleCount = raw.sample_count;
    info.fLevelCount = raw.level_count;
    info.fProtected = raw.is_protected ? GrProtected::kYes : GrProtected::kNo;
    info.fColorType = static_cast<GrColorType>(raw.color_type);
    info.fCompressionType = static_cast<SkTextureCompressionType>(raw.compression);
    return info;
}
