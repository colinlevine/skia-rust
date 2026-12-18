/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/ports/SkFontMgr_fuchsia.cpp

#include "include/core/SkData.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypeface.h"
#include "include/ports/SkFontMgr_fuchsia.h"
#include "include/private/SkMutex.h"
#include "include/private/SkThreadAnnotations.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkTypefaceCache.h"
#include "src/ports/SkFontMgr_custom.h"
#include "src/ports/SkTypeface_proxy.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include <fuchsia/fonts/cpp/fidl.h>
#include <lib/zx/vmar.h>

#include <cstdint>
#include <memory>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

fuchsia::fonts::Slant fuchsia_slant_from_u8(uint8_t v) {
    switch (v) {
        case 2: return fuchsia::fonts::Slant::OBLIQUE;
        case 1: return fuchsia::fonts::Slant::ITALIC;
        case 0:
        default: return fuchsia::fonts::Slant::UPRIGHT;
    }
}

uint8_t fuchsia_slant_to_u8(fuchsia::fonts::Slant slant) {
    switch (slant) {
        case fuchsia::fonts::Slant::OBLIQUE: return 2;
        case fuchsia::fonts::Slant::ITALIC:  return 1;
        case fuchsia::fonts::Slant::UPRIGHT:
        default: return 0;
    }
}

fuchsia::fonts::Width fuchsia_width_from_u8(uint8_t v) {
    switch (v) {
        case 1: return fuchsia::fonts::Width::ULTRA_CONDENSED;
        case 2: return fuchsia::fonts::Width::EXTRA_CONDENSED;
        case 3: return fuchsia::fonts::Width::CONDENSED;
        case 4: return fuchsia::fonts::Width::SEMI_CONDENSED;
        case 6: return fuchsia::fonts::Width::SEMI_EXPANDED;
        case 7: return fuchsia::fonts::Width::EXPANDED;
        case 8: return fuchsia::fonts::Width::EXTRA_EXPANDED;
        case 9: return fuchsia::fonts::Width::ULTRA_EXPANDED;
        case 5:
        default: return fuchsia::fonts::Width::NORMAL;
    }
}

uint8_t fuchsia_width_to_u8(fuchsia::fonts::Width width) {
    switch (width) {
        case fuchsia::fonts::Width::ULTRA_CONDENSED: return 1;
        case fuchsia::fonts::Width::EXTRA_CONDENSED: return 2;
        case fuchsia::fonts::Width::CONDENSED:       return 3;
        case fuchsia::fonts::Width::SEMI_CONDENSED:  return 4;
        case fuchsia::fonts::Width::NORMAL:          return 5;
        case fuchsia::fonts::Width::SEMI_EXPANDED:   return 6;
        case fuchsia::fonts::Width::EXPANDED:        return 7;
        case fuchsia::fonts::Width::EXTRA_EXPANDED:  return 8;
        case fuchsia::fonts::Width::ULTRA_EXPANDED:  return 9;
    }
    return 5;
}

fuchsia::fonts::GenericFontFamily fuchsia_generic_family_from_u8(uint8_t v) {
    switch (v) {
        case 0: return fuchsia::fonts::GenericFontFamily::SERIF;
        case 1: return fuchsia::fonts::GenericFontFamily::SANS_SERIF;
        case 2: return fuchsia::fonts::GenericFontFamily::MONOSPACE;
        case 3: return fuchsia::fonts::GenericFontFamily::CURSIVE;
        case 4: return fuchsia::fonts::GenericFontFamily::FANTASY;
        case 5: return fuchsia::fonts::GenericFontFamily::SYSTEM_UI;
        case 6: return fuchsia::fonts::GenericFontFamily::EMOJI;
        case 7: return fuchsia::fonts::GenericFontFamily::MATH;
        case 8: return fuchsia::fonts::GenericFontFamily::FANGSONG;
        default: return fuchsia::fonts::GenericFontFamily::SANS_SERIF;
    }
}

SkFontStyle::Slant FuchsiaToSkSlant(fuchsia::fonts::Slant slant) {
    return static_cast<SkFontStyle::Slant>(
            skia_rs_fontconfig_opt_fuchsia_slant_to_sk(fuchsia_slant_to_u8(slant)));
}

SkFontStyle::Width FuchsiaToSkWidth(fuchsia::fonts::Width width) {
    return static_cast<SkFontStyle::Width>(
            skia_rs_fontconfig_opt_fuchsia_width_to_sk(fuchsia_width_to_u8(width)));
}

// SkFuchsiaFontDataCache keeps track of SkData created from `fuchsia::mem::Buffer` where each
// buffer is identified with a unique identifier.
class SkFuchsiaFontDataCache : public SkRefCnt {
public:
    SkFuchsiaFontDataCache()
            : fRegistry(skia_rs_fontconfig_opt_fuchsia_bufreg_create()) {}

    ~SkFuchsiaFontDataCache() override {
        SkASSERT(skia_rs_fontconfig_opt_fuchsia_bufreg_is_empty(fRegistry));
        skia_rs_fontconfig_opt_fuchsia_bufreg_destroy(fRegistry);
    }

    sk_sp<SkData> GetOrCreateSkData(int bufferId, const fuchsia::mem::Buffer& buffer) {
        SkAutoMutexExclusive mutexLock(fMutex);

        size_t existing = skia_rs_fontconfig_opt_fuchsia_bufreg_get(fRegistry, bufferId);
        if (existing != 0) {
            return sk_ref_sp(reinterpret_cast<SkData*>(existing));
        }

        uint64_t size = buffer.size;
        uintptr_t mapped_addr = 0;
        zx_status_t status =
                zx::vmar::root_self()->map(ZX_VM_PERM_READ, 0, buffer.vmo, 0, size, &mapped_addr);
        if (status != ZX_OK) {
            return nullptr;
        }

        auto context = new ReleaseSkDataContext{sk_ref_sp(this), bufferId};
        auto data = SkData::MakeWithProc(
                reinterpret_cast<void*>(mapped_addr), size, ReleaseSkData, context);
        SkASSERT(data);

        skia_rs_fontconfig_opt_fuchsia_bufreg_insert(
                fRegistry, bufferId, reinterpret_cast<size_t>(data.get()));
        return data;
    }

private:
    struct ReleaseSkDataContext {
        sk_sp<SkFuchsiaFontDataCache> fCache;
        int fBufferId;
    };

    static void ReleaseSkData(const void* /*buffer*/, void* context) {
        auto* releaseSkDataContext = reinterpret_cast<ReleaseSkDataContext*>(context);
        releaseSkDataContext->fCache->OnBufferDeleted(releaseSkDataContext->fBufferId);
        delete releaseSkDataContext;
    }

    void OnBufferDeleted(int bufferId) {
        zx_vaddr_t unmap_addr = 0;
        size_t unmap_size = 0;
        {
            SkAutoMutexExclusive mutexLock(fMutex);
            size_t handle = skia_rs_fontconfig_opt_fuchsia_bufreg_remove(fRegistry, bufferId);
            SkASSERT(handle != 0);
            auto* data = reinterpret_cast<SkData*>(handle);
            unmap_addr = reinterpret_cast<zx_vaddr_t>(data->data());
            unmap_size = data->size();
        }
        zx::vmar::root_self()->unmap(unmap_addr, unmap_size);
    }

    SkMutex fMutex;
    FontconfigOptFuchsiaBufferRegistry* fRegistry SK_GUARDED_BY(fMutex);
};

struct TypefaceId {
    uint32_t bufferId;
    uint32_t ttcIndex;

    bool operator==(const TypefaceId& other) const {
        return std::tie(bufferId, ttcIndex) == std::tie(other.bufferId, other.ttcIndex);
    }
};

constexpr TypefaceId kNullTypefaceId = {0xFFFFFFFF, 0xFFFFFFFF};

class SkTypeface_Fuchsia : public SkTypeface_proxy {
public:
    static sk_sp<SkTypeface_Fuchsia> Make(sk_sp<SkTypeface> realTypeface, TypefaceId id) {
        SkASSERT(realTypeface);
        const SkFontStyle style = realTypeface->fontStyle();
        const bool isFixedPitch = realTypeface->isFixedPitch();
        return sk_sp(new SkTypeface_Fuchsia(std::move(realTypeface), style, isFixedPitch, id));
    }

    TypefaceId id() const { return fId; }

private:
    SkTypeface_Fuchsia(sk_sp<SkTypeface> realTypeface,
                       const SkFontStyle& style,
                       bool isFixedPitch,
                       TypefaceId id)
            : SkTypeface_proxy(std::move(realTypeface), style, isFixedPitch)
            , fId(id) {}

    TypefaceId fId;
};

sk_sp<SkTypeface> CreateTypefaceFromSkStream(SkFontScanner* scanner,
                                             std::unique_ptr<SkStreamAsset> stream,
                                             const SkFontArguments& args,
                                             TypefaceId id) {
    sk_sp<SkTypeface> realTypeface = scanner->MakeFromStream(std::move(stream), args);
    if (realTypeface == nullptr) {
        return nullptr;
    }
    return SkTypeface_Fuchsia::Make(std::move(realTypeface), id);
}

sk_sp<SkTypeface> CreateTypefaceFromSkData(SkFontScanner* scanner,
                                           sk_sp<SkData> data,
                                           TypefaceId id) {
    return CreateTypefaceFromSkStream(scanner,
                                      std::make_unique<SkMemoryStream>(std::move(data)),
                                      SkFontArguments().setCollectionIndex(id.ttcIndex),
                                      id);
}

bool FindByTypefaceId(SkTypeface* cachedTypeface, void* ctx) {
    auto* cachedFuchsiaTypeface = static_cast<SkTypeface_Fuchsia*>(cachedTypeface);
    auto* id = static_cast<TypefaceId*>(ctx);
    return cachedFuchsiaTypeface->id() == *id;
}

class SkFontMgr_Fuchsia final : public SkFontMgr {
public:
    SkFontMgr_Fuchsia(fuchsia::fonts::ProviderSyncPtr provider,
                      std::unique_ptr<SkFontScanner> scanner)
            : fFontProvider(std::move(provider))
            , fBufferCache(sk_make_sp<SkFuchsiaFontDataCache>())
            , fScanner(std::move(scanner)) {}

    ~SkFontMgr_Fuchsia() override = default;

protected:
    int onCountFamilies() const override { return 0; }

    void onGetFamilyName(int /*index*/, SkString* familyName) const override {
        familyName->reset();
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int /*index*/) const override { return nullptr; }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override;

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& style) const override {
        return FetchTypeface(familyName, style, nullptr, 0, 0, false, false);
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        return FetchTypeface(familyName, style, bcp47, bcp47Count, character, true, false);
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return makeFromStream(std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> asset,
                                            int ttcIndex) const override {
        return makeFromStream(std::move(asset), SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> asset,
                                           const SkFontArguments& args) const override {
        return CreateTypefaceFromSkStream(fScanner.get(), std::move(asset), args, kNullTypefaceId);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        return makeFromStream(std::make_unique<SkFILEStream>(path), ttcIndex);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        return sk_sp<SkTypeface>(matchFamilyStyle(familyName, style));
    }

private:
    friend class SkFontStyleSet_Fuchsia;

    sk_sp<SkTypeface> FetchTypeface(const char familyName[],
                                    const SkFontStyle& style,
                                    const char* bcp47[],
                                    int bcp47Count,
                                    SkUnichar character,
                                    bool allow_fallback,
                                    bool exact_style_match) const {
        FontconfigOptFontStyle ffiStyle{
                static_cast<int32_t>(style.weight()),
                static_cast<int32_t>(style.width()),
                static_cast<uint8_t>(style.slant()),
        };
        FontconfigOptFuchsiaQueryPlan plan = skia_rs_fontconfig_opt_fuchsia_plan_query(
                familyName, ffiStyle, character, allow_fallback, exact_style_match);

        fuchsia::fonts::Style2 fuchsiaStyle;
        fuchsiaStyle.set_slant(fuchsia_slant_from_u8(plan.slant)).set_weight(plan.weight);
        if (plan.has_width) {
            fuchsiaStyle.set_width(fuchsia_width_from_u8(plan.width));
        }

        fuchsia::fonts::TypefaceQuery query;
        query.set_style(std::move(fuchsiaStyle));

        if (bcp47Count > 0) {
            std::vector<fuchsia::intl::LocaleId> languages{};
            for (int i = 0; i < bcp47Count; i++) {
                fuchsia::intl::LocaleId localeId;
                localeId.id = bcp47[i];
                languages.push_back(localeId);
            }
            query.set_languages(std::move(languages));
        }

        if (plan.has_codepoint) {
            query.set_code_points({plan.codepoint});
        }

        if (plan.family_mode == 1) {
            query.set_fallback_family(fuchsia_generic_family_from_u8(plan.generic_family));
        } else if (plan.family_mode == 2 && familyName) {
            fuchsia::fonts::FamilyName typedFamilyName{};
            typedFamilyName.name = familyName;
            query.set_family(typedFamilyName);
        }

        fuchsia::fonts::TypefaceRequestFlags flags{};
        if (plan.exact_family) {
            flags |= fuchsia::fonts::TypefaceRequestFlags::EXACT_FAMILY;
        }
        if (plan.exact_style) {
            flags |= fuchsia::fonts::TypefaceRequestFlags::EXACT_STYLE;
        }

        fuchsia::fonts::TypefaceRequest request;
        request.set_query(std::move(query));
        request.set_flags(flags);

        fuchsia::fonts::TypefaceResponse response;
        int result = fFontProvider->GetTypeface(std::move(request), &response);
        if (result != ZX_OK || response.IsEmpty()) {
            return nullptr;
        }

        return GetOrCreateTypeface(
                TypefaceId{response.buffer_id(), response.font_index()}, response.buffer());
    }

    sk_sp<SkTypeface> GetOrCreateTypeface(TypefaceId id,
                                          const fuchsia::mem::Buffer& buffer) const {
        SkAutoMutexExclusive mutexLock(fCacheMutex);

        sk_sp<SkTypeface> cached = fTypefaceCache.findByProcAndRef(FindByTypefaceId, &id);
        if (cached) {
            return cached;
        }

        sk_sp<SkData> data = fBufferCache->GetOrCreateSkData(id.bufferId, buffer);
        if (!data) {
            return nullptr;
        }

        auto result = CreateTypefaceFromSkData(fScanner.get(), std::move(data), id);
        if (result) {
            fTypefaceCache.add(result);
        }
        return result;
    }

    mutable fuchsia::fonts::ProviderSyncPtr fFontProvider;
    sk_sp<SkFuchsiaFontDataCache> fBufferCache;
    std::unique_ptr<SkFontScanner> fScanner;
    mutable SkMutex fCacheMutex;
    mutable SkTypefaceCache fTypefaceCache SK_GUARDED_BY(fCacheMutex);
};

class SkFontStyleSet_Fuchsia : public SkFontStyleSet {
public:
    SkFontStyleSet_Fuchsia(sk_sp<SkFontMgr_Fuchsia> font_manager,
                           std::string familyName,
                           std::vector<SkFontStyle> styles)
            : fFontManager(std::move(font_manager))
            , fFamilyName(std::move(familyName))
            , fStyles(std::move(styles)) {}

    ~SkFontStyleSet_Fuchsia() override = default;

    int count() override { return static_cast<int>(fStyles.size()); }

    void getStyle(int index, SkFontStyle* style, SkString* styleName) override {
        SkASSERT(index >= 0 && index < static_cast<int>(fStyles.size()));
        if (style) {
            *style = fStyles[index];
        }
        if (styleName) {
            styleName->reset();
        }
    }

    sk_sp<SkTypeface> createTypeface(int index) override {
        SkASSERT(index >= 0 && index < static_cast<int>(fStyles.size()));
        if (fTypefaces.empty()) {
            fTypefaces.resize(fStyles.size());
        }
        if (!fTypefaces[index]) {
            fTypefaces[index] = fFontManager->FetchTypeface(
                    fFamilyName.c_str(), fStyles[index], nullptr, 0, 0, false, true);
        }
        return fTypefaces[index];
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        return matchStyleCSS3(pattern);
    }

private:
    sk_sp<SkFontMgr_Fuchsia> fFontManager;
    std::string fFamilyName;
    std::vector<SkFontStyle> fStyles;
    std::vector<sk_sp<SkTypeface>> fTypefaces;
};

sk_sp<SkFontStyleSet> SkFontMgr_Fuchsia::onMatchFamily(const char familyName[]) const {
    fuchsia::fonts::FamilyName typedFamilyName;
    typedFamilyName.name = familyName;

    fuchsia::fonts::FontFamilyInfo familyInfo;
    int result = fFontProvider->GetFontFamilyInfo(typedFamilyName, &familyInfo);
    if (result != ZX_OK || !familyInfo.has_styles() || familyInfo.styles().empty()) {
        return nullptr;
    }

    std::vector<SkFontStyle> styles;
    for (auto& style : familyInfo.styles()) {
        styles.push_back(SkFontStyle(
                style.weight(), FuchsiaToSkWidth(style.width()), FuchsiaToSkSlant(style.slant())));
    }

    return sk_sp<SkFontStyleSet>(new SkFontStyleSet_Fuchsia(
            sk_ref_sp(this), familyInfo.name().name, std::move(styles)));
}

}  // namespace

sk_sp<SkFontMgr> SkFontMgr_New_Fuchsia(fuchsia::fonts::ProviderSyncPtr provider,
                                       std::unique_ptr<SkFontScanner> scanner) {
    return sk_make_sp<SkFontMgr_Fuchsia>(std::move(provider), std::move(scanner));
}
