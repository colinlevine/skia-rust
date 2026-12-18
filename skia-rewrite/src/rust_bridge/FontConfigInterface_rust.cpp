/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/ports/SkFontConfigInterface.cpp
//   - src/ports/SkFontConfigInterface_direct.cpp
//   - src/ports/SkFontConfigInterface_direct_factory.cpp
//   - src/ports/SkFontMgr_FontConfigInterface.cpp

#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/ports/SkFontConfigInterface.h"
#include "include/ports/SkFontMgr_FontConfigInterface.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkTypefaceCache.h"
#include "src/ports/SkFontConfigInterface_direct.h"
#include "src/ports/SkFontConfigTypeface.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include <cstdint>
#include <cstring>
#include <fontconfig/fontconfig.h>
#include <memory>
#include <unistd.h>
#include <utility>

using namespace skia_private;

// Available since FontConfig 2.15.
#ifndef FC_FONT_WRAPPER
#define FC_FONT_WRAPPER "fontwrapper"
#endif

namespace {

SkMutex& font_config_interface_mutex() {
    static SkMutex& mutex = *(new SkMutex);
    return mutex;
}

SkFontConfigInterface* gFontConfigInterface = nullptr;

SkMutex& f_c_mutex() {
    static SkMutex& mutex = *(new SkMutex);
    return mutex;
}

struct FCLocker {
    FCLocker() {
        if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().acquire();
        }
    }

    ~FCLocker() {
        AssertHeld();
        if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().release();
        }
    }

    static void AssertHeld() {
        SkDEBUGCODE(if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().assertHeld();
        })
    }
};

using UniqueFCConfig = std::unique_ptr<FcConfig, SkFunctionObject<FcConfigDestroy>>;
using UniqueFcPattern = std::unique_ptr<FcPattern, SkFunctionObject<FcPatternDestroy>>;
using UniqueFcFontSet = std::unique_ptr<FcFontSet, SkFunctionObject<FcFontSetDestroy>>;

const char* get_string(FcPattern* pattern, const char field[], int index = 0) {
    char* name = nullptr;
    if (FcPatternGetString(pattern, field, index, reinterpret_cast<FcChar8**>(&name)) !=
        FcResultMatch) {
        return nullptr;
    }
    return name;
}

int get_int(FcPattern* pattern, const char object[], int missing) {
    int value = 0;
    if (FcPatternGetInteger(pattern, object, 0, &value) != FcResultMatch) {
        return missing;
    }
    return value;
}

FontconfigOptFontStyle to_ffi_style(const SkFontStyle& s) {
    return FontconfigOptFontStyle{
            static_cast<int32_t>(s.weight()),
            static_cast<int32_t>(s.width()),
            static_cast<uint8_t>(s.slant()),
    };
}

SkFontStyle from_ffi_style(FontconfigOptFontStyle s) {
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

SkFontStyle skfontstyle_from_fcpattern(FcPattern* pattern) {
    int fcWeight = get_int(pattern, FC_WEIGHT, FC_WEIGHT_REGULAR);
    int fcWidth = get_int(pattern, FC_WIDTH, FC_WIDTH_NORMAL);
    int fcSlant = get_int(pattern, FC_SLANT, FC_SLANT_ROMAN);
    return from_ffi_style(skia_rs_fontconfig_opt_style_from_fc(fcWeight, fcWidth, fcSlant));
}

void fcpattern_from_skfontstyle(SkFontStyle style, FcPattern* pattern) {
    FontconfigOptFcStyle fc = skia_rs_fontconfig_opt_fc_from_style(to_ffi_style(style));
    FcPatternAddInteger(pattern, FC_WEIGHT, fc.weight);
    FcPatternAddInteger(pattern, FC_WIDTH, fc.width);
    FcPatternAddInteger(pattern, FC_SLANT, fc.slant);
}

SkString resolve_sysroot_string(const char* sysroot, const char* filename) {
    FontconfigOptBytes bytes = skia_rs_fontconfig_opt_resolve_sysroot_path(sysroot, filename);
    SkString out(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
    skia_rs_fontconfig_opt_free_bytes(bytes);
    return out;
}

void release_cached_typeface(size_t handle) {
    SkSafeUnref(reinterpret_cast<SkTypeface*>(handle));
}

bool find_by_FontIdentity(SkTypeface* cachedTypeface, void* ctx) {
    using FontIdentity = SkFontConfigInterface::FontIdentity;
    auto* cachedFCTypeface = static_cast<SkTypeface_FCI*>(cachedTypeface);
    auto* identity = static_cast<FontIdentity*>(ctx);
    return cachedFCTypeface->getIdentity() == *identity;
}

class SkFontMgr_FCI : public SkFontMgr {
    sk_sp<SkFontConfigInterface> fFCI;
    std::unique_ptr<SkFontScanner> fScanner;

    mutable SkMutex fMutex;
    mutable SkTypefaceCache fTFCache;

    // The value of maxSize here is a compromise between cache hits and cache size.
    // See https://crbug.com/424082#63 for reason for current size.
    static constexpr size_t kMaxSize = 1 << 15;
    mutable FontconfigOptFciRequestCache* fCache;

public:
    SkFontMgr_FCI(sk_sp<SkFontConfigInterface> fci, std::unique_ptr<SkFontScanner> scanner)
            : fFCI(std::move(fci))
            , fScanner(std::move(scanner))
            , fCache(skia_rs_fontconfig_opt_fci_cache_create(kMaxSize)) {
        SkASSERT_RELEASE(fFCI);
    }

    ~SkFontMgr_FCI() override {
        skia_rs_fontconfig_opt_fci_cache_destroy(fCache, release_cached_typeface);
    }

protected:
    int onCountFamilies() const override { SK_ABORT("Not implemented."); }

    void onGetFamilyName(int /*index*/, SkString* /*familyName*/) const override {
        SK_ABORT("Not implemented.");
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int /*index*/) const override {
        SK_ABORT("Not implemented.");
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char /*familyName*/[]) const override {
        SK_ABORT("Not implemented.");
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char requestedFamilyName[],
                                         const SkFontStyle& requestedStyle) const override {
        SkAutoMutexExclusive ama(fMutex);

        FontconfigOptFontStyle ffiStyle = to_ffi_style(requestedStyle);
        size_t cachedHandle = 0;
        if (skia_rs_fontconfig_opt_fci_cache_find(
                    fCache, requestedFamilyName, ffiStyle, &cachedHandle) &&
            cachedHandle != 0) {
            return sk_ref_sp(reinterpret_cast<SkTypeface*>(cachedHandle));
        }

        SkFontConfigInterface::FontIdentity identity;
        SkString outFamilyName;
        SkFontStyle outStyle;
        if (!fFCI->matchFamilyName(
                    requestedFamilyName, requestedStyle, &identity, &outFamilyName, &outStyle)) {
            return nullptr;
        }

        sk_sp<SkTypeface> face = fTFCache.findByProcAndRef(find_by_FontIdentity, &identity);
        if (!face) {
            sk_sp<SkTypeface> realTypeface = fScanner->MakeFromStream(
                    std::unique_ptr<SkStreamAsset>(fFCI->openStream(identity)),
                    SkFontArguments().setCollectionIndex(identity.fTTCIndex));
            face.reset(SkTypeface_FCI::Create(std::move(realTypeface),
                                              fFCI,
                                              identity,
                                              std::move(outFamilyName),
                                              outStyle,
                                              false));
            if (face) {
                fTFCache.add(face);
            }
        }

        SkSafeRef(face.get());
        skia_rs_fontconfig_opt_fci_cache_insert(fCache,
                                                requestedFamilyName,
                                                ffiStyle,
                                                reinterpret_cast<size_t>(face.get()),
                                                release_cached_typeface);
        return face;
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char /*familyName*/[],
                                                  const SkFontStyle&,
                                                  const char* /*bcp47*/[],
                                                  int /*bcp47Count*/,
                                                  SkUnichar /*character*/) const override {
        SK_ABORT("Not implemented.");
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->onMakeFromStreamIndex(SkMemoryStream::Make(std::move(data)), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        const size_t length = stream->getLength();
        if (!skia_rs_fontconfig_opt_validate_stream_length(length, false)) {
            return nullptr;
        }
        return fScanner->MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(path);
        return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char requestedFamilyName[],
                                           SkFontStyle requestedStyle) const override {
        return this->onMatchFamilyStyle(requestedFamilyName, requestedStyle);
    }
};

}  // namespace

// ============================================================================
// SkFontConfigInterface (global registry & default makeTypeface)
// ============================================================================

sk_sp<SkFontConfigInterface> SkFontConfigInterface::RefGlobal() {
    SkAutoMutexExclusive ac(font_config_interface_mutex());
    if (gFontConfigInterface) {
        return sk_ref_sp(gFontConfigInterface);
    }
    return sk_ref_sp(SkFontConfigInterface::GetSingletonDirectInterface());
}

void SkFontConfigInterface::SetGlobal(sk_sp<SkFontConfigInterface> fc) {
    SkAutoMutexExclusive ac(font_config_interface_mutex());
    SkSafeUnref(gFontConfigInterface);
    gFontConfigInterface = fc.release();
}

sk_sp<SkTypeface> SkFontConfigInterface::makeTypeface(const FontIdentity& identity,
                                                      sk_sp<SkFontMgr> mgr) {
    return mgr->makeFromStream(std::unique_ptr<SkStreamAsset>(this->openStream(identity)),
                               identity.fTTCIndex);
}

// ============================================================================
// SkFontConfigInterface::FontIdentity serialization
// ============================================================================

size_t SkFontConfigInterface::FontIdentity::writeToMemory(void* addr) const {
    const size_t size = skia_rs_fontconfig_opt_fci_identity_serialized_size(fString.size());
    if (!addr) {
        return size;
    }
    FontconfigOptIdentityHeader header{fID, fTTCIndex, to_ffi_style(fStyle)};
    size_t written = skia_rs_fontconfig_opt_fci_identity_write(
            header,
            reinterpret_cast<const uint8_t*>(fString.c_str()),
            fString.size(),
            static_cast<uint8_t*>(addr),
            size);
    SkASSERT(written == size);
    return written;
}

size_t SkFontConfigInterface::FontIdentity::readFromMemory(const void* addr, size_t size) {
    FontconfigOptIdentityHeader header{};
    FontconfigOptBytes pathBytes{};
    size_t consumed = skia_rs_fontconfig_opt_fci_identity_read(
            static_cast<const uint8_t*>(addr), size, &header, &pathBytes);
    if (consumed > 0) {
        fID = header.id;
        fTTCIndex = header.ttc_index;
        fStyle = from_ffi_style(header.style);
        fString.set(reinterpret_cast<const char*>(pathBytes.ptr), pathBytes.len);
    }
    skia_rs_fontconfig_opt_free_bytes(pathBytes);
    return consumed;
}

// ============================================================================
// SkFontConfigInterfaceDirect
// ============================================================================

SkFontConfigInterfaceDirect::SkFontConfigInterfaceDirect(FcConfig* fc) : fFC(fc) {}

SkFontConfigInterfaceDirect::~SkFontConfigInterfaceDirect() = default;

bool SkFontConfigInterfaceDirect::isAccessible(const char* filename) {
    return access(filename, R_OK) == 0;
}

bool SkFontConfigInterfaceDirect::isValidPattern(FcPattern* pattern) {
#ifdef SK_FONT_CONFIG_INTERFACE_ONLY_ALLOW_SFNT_FONTS
    const char* font_format = get_string(pattern, FC_FONTFORMAT);
    if (!skia_rs_fontconfig_opt_fci_is_sfnt_format(font_format)) {
        return false;
    }
#endif

    const char* c_filename = get_string(pattern, FC_FILE);
    if (!c_filename) {
        return false;
    }

    FcConfig* fc = fFC;
    UniqueFCConfig fcStorage;
    if (!fc) {
        fcStorage.reset(FcConfigReference(nullptr));
        fc = fcStorage.get();
    }

    const char* sysroot = reinterpret_cast<const char*>(FcConfigGetSysRoot(fc));
    SkString resolvedFilename = resolve_sysroot_string(sysroot, c_filename);
    return this->isAccessible(resolvedFilename.c_str());
}

bool SkFontConfigInterfaceDirect::isAcceptableMatch(FcPattern* match,
                                                    const char* post_config_family,
                                                    const SkString& family) {
    if (skia_rs_fontconfig_opt_fci_is_fallback_allowed(family.c_str())) {
        return true;
    }

    for (int id = 0; id < 255; ++id) {
        const char* post_match_family = get_string(match, FC_FAMILY, id);
        if (!post_match_family) {
            break;
        }
        if (skia_rs_fontconfig_opt_fci_is_single_post_match_acceptable(
                    family.c_str(), post_config_family, post_match_family)) {
            return true;
        }
    }
    return false;
}

FcPattern* SkFontConfigInterfaceDirect::MatchFont(FcFontSet* font_set,
                                                  const char* post_config_family,
                                                  const SkString& family) {
    // Stage 1: Find ONLY the first technically valid (scalable/accessible) font in font_set.
    FcPattern* match = nullptr;
    for (int i = 0; i < font_set->nfont; ++i) {
        FcPattern* current = font_set->fonts[i];
        if (!this->isValidPattern(current)) {
            continue;
        }
        match = current;
        break;
    }

    // Stage 2: Check ONLY that single candidate for family-name acceptability.
    if (match && this->isAcceptableMatch(match, post_config_family, family)) {
        return match;
    }
    return nullptr;
}

bool SkFontConfigInterfaceDirect::matchFamilyName(const char familyName[],
                                                  SkFontStyle style,
                                                  FontIdentity* outIdentity,
                                                  SkString* outFamilyName,
                                                  SkFontStyle* outStyle) {
    SkString familyStr(familyName ? familyName : "");
    if (skia_rs_fontconfig_opt_fci_is_family_too_long(familyStr.size())) {
        return false;
    }

    FcConfig* fc = fFC;
    UniqueFCConfig fcStorage;
    if (!fc) {
        fcStorage.reset(FcConfigReference(nullptr));
        fc = fcStorage.get();
    }

    FCLocker lock;

    UniqueFcPattern pattern(FcPatternCreate());
    UniqueFcPattern direct_match;
    UniqueFcFontSet font_set;

    if (familyName) {
        FcPatternAddString(pattern.get(), FC_FAMILY, reinterpret_cast<const FcChar8*>(familyName));
    }
    fcpattern_from_skfontstyle(style, pattern.get());
    FcPatternAddBool(pattern.get(), FC_SCALABLE, FcTrue);
    FcPatternAddString(pattern.get(), FC_FONT_WRAPPER, reinterpret_cast<const FcChar8*>("SFNT"));

    FcConfigSubstitute(fc, pattern.get(), FcMatchPattern);
    FcDefaultSubstitute(pattern.get());

    const char* post_config_family = get_string(pattern.get(), FC_FAMILY);
    if (!post_config_family) {
        post_config_family = "";
    }

    FcResult result;
    FcPattern* match = nullptr;

    direct_match.reset(FcFontMatch(fc, pattern.get(), &result));
    if (direct_match &&
        this->isAcceptableMatch(direct_match.get(), post_config_family, familyStr)) {
        match = direct_match.get();
    }

    if (!match) {
        font_set.reset(FcFontSort(fc, pattern.get(), 0, nullptr, &result));
        if (!font_set) {
            return false;
        }
        match = this->MatchFont(font_set.get(), post_config_family, familyStr);
    }

    if (!match) {
        return false;
    }

    post_config_family = get_string(match, FC_FAMILY);
    if (!post_config_family) {
        return false;
    }

    const char* c_filename = get_string(match, FC_FILE);
    if (!c_filename) {
        return false;
    }

    const char* sysroot = reinterpret_cast<const char*>(FcConfigGetSysRoot(fc));
    SkString resolvedFilename = resolve_sysroot_string(sysroot, c_filename);
    int face_index = get_int(match, FC_INDEX, 0);

    if (outIdentity) {
        outIdentity->fTTCIndex = face_index;
        outIdentity->fString = std::move(resolvedFilename);
    }
    if (outFamilyName) {
        outFamilyName->set(post_config_family);
    }
    if (outStyle) {
        *outStyle = skfontstyle_from_fcpattern(match);
    }

    return true;
}

SkStreamAsset* SkFontConfigInterfaceDirect::openStream(const FontIdentity& identity) {
    return SkStream::MakeFromFile(identity.fString.c_str()).release();
}

SkFontConfigInterface* SkFontConfigInterface::GetSingletonDirectInterface() {
    static SkFontConfigInterface* singleton = new SkFontConfigInterfaceDirect(nullptr);
    return singleton;
}

// ============================================================================
// SkTypeface_FCI & SkFontMgr_New_FCI
// ============================================================================

std::unique_ptr<SkStreamAsset> SkTypeface_FCI::onOpenStream(int* ttcIndex) const {
    *ttcIndex = this->getIdentity().fTTCIndex;
    return std::unique_ptr<SkStreamAsset>(fFCI->openStream(this->getIdentity()));
}

void SkTypeface_FCI::onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const {
    SkTypeface_proxy::onGetFontDescriptor(desc, serialize);
    SkString name;
    this->getFamilyName(&name);
    desc->setFamilyName(name.c_str());
    desc->setStyle(this->fontStyle());
    *serialize = true;
}

SK_API sk_sp<SkFontMgr> SkFontMgr_New_FCI(sk_sp<SkFontConfigInterface> fci,
                                          std::unique_ptr<SkFontScanner> scanner) {
    SkASSERT(fci);
    return sk_make_sp<SkFontMgr_FCI>(std::move(fci), std::move(scanner));
}
