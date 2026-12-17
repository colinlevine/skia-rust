/*
 * Safe Rust bridge for:
 *   src/ports/SkFontMgr_custom.cpp
 *   src/ports/SkFontMgr_custom_directory.cpp
 *   src/ports/SkFontMgr_custom_embedded.cpp
 *   src/ports/SkFontMgr_custom_empty.cpp
 * (Phase 6A P6A.9 skia-rs-fontmgr-linux).
 */

#include "include/core/SkData.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/ports/SkFontMgr_data.h"
#include "include/ports/SkFontMgr_directory.h"
#include "include/ports/SkFontMgr_empty.h"
#include "include/ports/SkFontScanner_FreeType.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkFontDescriptor.h"
#include "src/ports/SkFontMgr_custom.h"
#include "src/ports/SkTypeface_FreeType.h"
#include "src/rust_bridge/gen/skia_rs_fontmgr_linux.h"

#include <memory>
#include <utility>

using namespace skia_private;

struct SkEmbeddedResource {
    const uint8_t* data;
    size_t size;
};

struct SkEmbeddedResourceHeader {
    const SkEmbeddedResource* entries;
    int count;
};

namespace {

inline FontMgrLinuxStyle fm_custom_bridge_to_ffi_style(const SkFontStyle& s) {
    return FontMgrLinuxStyle{
        s.weight(),
        s.width(),
        static_cast<uint8_t>(s.slant()),
    };
}

struct FmCustomBridgeStringListDeleter {
    void operator()(FontMgrLinuxStringList* p) const {
        skia_rs_fontmgr_linux_string_list_destroy(p);
    }
};

int fm_custom_bridge_find_family_index(const SkFontMgr_Custom::Families& families,
                                       const char familyName[]) {
    if (families.empty()) {
        return -1;
    }
    TArray<SkString> ownedNames(families.size());
    TArray<FontMgrLinuxStrSlice> slices(families.size());
    for (int i = 0; i < families.size(); ++i) {
        ownedNames.push_back(families[i]->getFamilyName());
        slices.push_back(FontMgrLinuxStrSlice{
            reinterpret_cast<const uint8_t*>(ownedNames.back().data()),
            ownedNames.back().size(),
        });
    }
    return skia_rs_fontmgr_linux_find_custom_family(
        slices.data(), static_cast<size_t>(slices.size()), familyName);
}

SkFontStyleSet_Custom* fm_custom_bridge_find_family(SkFontMgr_Custom::Families& families,
                                                    const char familyName[]) {
    int idx = fm_custom_bridge_find_family_index(families, familyName);
    return idx >= 0 ? families[idx].get() : nullptr;
}

void fm_custom_bridge_ensure_non_empty(SkFontMgr_Custom::Families* families) {
    if (families->empty()) {
        SkFontStyleSet_Custom* family = new SkFontStyleSet_Custom(SkString());
        families->push_back().reset(family);
        family->appendTypeface(sk_make_sp<SkTypeface_Empty>());
    }
}

void fm_custom_bridge_load_font_from_data(const SkFontScanner* scanner,
                                          std::unique_ptr<SkMemoryStream> stream,
                                          int index,
                                          SkFontMgr_Custom::Families* families) {
    int numFaces = 0;
    if (!scanner->scanFile(stream.get(), &numFaces)) {
        SkDebugf("---- failed to open <%d> as a font\n", index);
        return;
    }
    for (int faceIndex = 0; faceIndex < numFaces; ++faceIndex) {
        int numInstances = 0;
        if (!scanner->scanFace(stream.get(), faceIndex, &numInstances)) {
            SkDebugf("---- failed to open <%d> <%d> as a face\n", index, faceIndex);
            continue;
        }
        for (int instanceIndex = 0; instanceIndex <= numInstances; ++instanceIndex) {
            bool isFixedPitch = false;
            SkString realname;
            SkFontStyle style = SkFontStyle();
            if (!scanner->scanInstance(stream.get(),
                                       faceIndex,
                                       instanceIndex,
                                       &realname,
                                       &style,
                                       &isFixedPitch,
                                       nullptr,
                                       nullptr)) {
                SkDebugf("---- failed to open <%d> <%d> <%d> as an instance\n",
                         index,
                         faceIndex,
                         instanceIndex);
                return;
            }
            SkFontStyleSet_Custom* addTo = fm_custom_bridge_find_family(*families, realname.c_str());
            if (nullptr == addTo) {
                addTo = new SkFontStyleSet_Custom(realname);
                families->push_back().reset(addTo);
            }
            const int packedIndex =
                skia_rs_fontmgr_linux_pack_face_instance(faceIndex, instanceIndex);
            auto data = std::make_unique<SkFontData>(
                stream->duplicate(), packedIndex, 0, nullptr, 0, nullptr, 0);
            addTo->appendTypeface(sk_make_sp<SkTypeface_FreeTypeStream>(
                std::move(data), realname, style, isFixedPitch));
        }
    }
}

class FmCustomBridgeDirectoryLoader final : public SkFontMgr_Custom::SystemFontLoader {
public:
    explicit FmCustomBridgeDirectoryLoader(const char* dir) : fBaseDirectory(dir) {}

    void loadSystemFonts(const SkFontScanner* scanner,
                         SkFontMgr_Custom::Families* families) const override {
        std::unique_ptr<FontMgrLinuxStringList, FmCustomBridgeStringListDeleter> files(
            skia_rs_fontmgr_linux_scan_directory(fBaseDirectory.c_str()));
        const size_t fileCount = skia_rs_fontmgr_linux_string_list_count(files.get());
        for (size_t i = 0; i < fileCount; ++i) {
            FontMgrLinuxStrSlice pathSlice =
                skia_rs_fontmgr_linux_string_list_get(files.get(), i);
            SkString filename(reinterpret_cast<const char*>(pathSlice.ptr), pathSlice.len);
            std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(filename.c_str());
            if (!stream) {
                continue;
            }
            int numFaces = 0;
            if (!scanner->scanFile(stream.get(), &numFaces)) {
                continue;
            }
            for (int faceIndex = 0; faceIndex < numFaces; ++faceIndex) {
                int numInstances = 0;
                if (!scanner->scanFace(stream.get(), faceIndex, &numInstances)) {
                    continue;
                }
                for (int instanceIndex = 0; instanceIndex <= numInstances; ++instanceIndex) {
                    bool isFixedPitch = false;
                    SkString realname;
                    SkFontStyle style = SkFontStyle();
                    if (!scanner->scanInstance(stream.get(),
                                               faceIndex,
                                               instanceIndex,
                                               &realname,
                                               &style,
                                               &isFixedPitch,
                                               nullptr,
                                               nullptr)) {
                        continue;
                    }
                    SkFontStyleSet_Custom* addTo =
                        fm_custom_bridge_find_family(*families, realname.c_str());
                    if (nullptr == addTo) {
                        addTo = new SkFontStyleSet_Custom(realname);
                        families->push_back().reset(addTo);
                    }
                    const int packedIndex =
                        skia_rs_fontmgr_linux_pack_face_instance(faceIndex, instanceIndex);
                    addTo->appendTypeface(sk_make_sp<SkTypeface_File>(
                        style, isFixedPitch, true, realname, filename.c_str(), packedIndex));
                }
            }
        }
        fm_custom_bridge_ensure_non_empty(families);
    }

private:
    SkString fBaseDirectory;
};

class FmCustomBridgeEmbeddedLoader final : public SkFontMgr_Custom::SystemFontLoader {
public:
    explicit FmCustomBridgeEmbeddedLoader(const SkEmbeddedResourceHeader* header)
        : fHeader(header) {}

    void loadSystemFonts(const SkFontScanner* scanner,
                         SkFontMgr_Custom::Families* families) const override {
        for (int i = 0; i < fHeader->count; ++i) {
            const SkEmbeddedResource& fontEntry = fHeader->entries[i];
            auto stream =
                std::make_unique<SkMemoryStream>(fontEntry.data, fontEntry.size, false);
            fm_custom_bridge_load_font_from_data(scanner, std::move(stream), i, families);
        }
        fm_custom_bridge_ensure_non_empty(families);
    }

private:
    const SkEmbeddedResourceHeader* fHeader;
};

class FmCustomBridgeDataLoader final : public SkFontMgr_Custom::SystemFontLoader {
public:
    FmCustomBridgeDataLoader(sk_sp<SkData>* datas, int n) : fDatas(datas), fNum(n) {}

    void loadSystemFonts(const SkFontScanner* scanner,
                         SkFontMgr_Custom::Families* families) const override {
        for (int i = 0; i < fNum; ++i) {
            auto stream = std::make_unique<SkMemoryStream>(fDatas[i]);
            fm_custom_bridge_load_font_from_data(scanner, std::move(stream), i, families);
        }
        fm_custom_bridge_ensure_non_empty(families);
    }

private:
    const sk_sp<SkData>* fDatas;
    const int fNum;
};

class FmCustomBridgeEmptyLoader final : public SkFontMgr_Custom::SystemFontLoader {
public:
    void loadSystemFonts(const SkFontScanner*,
                         SkFontMgr_Custom::Families* families) const override {
        fm_custom_bridge_ensure_non_empty(families);
    }
};

}  // namespace

// ============================================================================
// SkTypeface_Custom / SkTypeface_Empty / SkTypeface_File
// ============================================================================

SkTypeface_Custom::SkTypeface_Custom(const SkFontStyle& style,
                                     bool isFixedPitch,
                                     bool sysFont,
                                     SkString familyName,
                                     int index)
    : INHERITED(style, isFixedPitch)
    , fIsSysFont(sysFont)
    , fFamilyName(std::move(familyName))
    , fIndex(index) {}

bool SkTypeface_Custom::isSysFont() const { return fIsSysFont; }

void SkTypeface_Custom::onGetFamilyName(SkString* familyName) const {
    *familyName = fFamilyName;
}

void SkTypeface_Custom::onGetFontDescriptor(SkFontDescriptor* desc, bool* isLocal) const {
    desc->setFamilyName(fFamilyName.c_str());
    desc->setStyle(this->fontStyle());
    desc->setFactoryId(SkTypeface_FreeType::FactoryId);
    *isLocal = !this->isSysFont();
}

int SkTypeface_Custom::getIndex() const { return fIndex; }

SkTypeface_Empty::SkTypeface_Empty()
    : INHERITED(SkFontStyle(), false, true, SkString(), 0) {}

std::unique_ptr<SkStreamAsset> SkTypeface_Empty::onOpenStream(int*) const { return nullptr; }

sk_sp<SkTypeface> SkTypeface_Empty::onMakeClone(const SkFontArguments&) const {
    return sk_ref_sp(this);
}

std::unique_ptr<SkFontData> SkTypeface_Empty::onMakeFontData() const { return nullptr; }

SkTypeface_File::SkTypeface_File(const SkFontStyle& style,
                                 bool isFixedPitch,
                                 bool sysFont,
                                 SkString familyName,
                                 const char path[],
                                 int index)
    : INHERITED(style, isFixedPitch, sysFont, std::move(familyName), index)
    , fPath(path) {}

std::unique_ptr<SkStreamAsset> SkTypeface_File::onOpenStream(int* ttcIndex) const {
    *ttcIndex = this->getIndex();
    return SkStream::MakeFromFile(fPath.c_str());
}

sk_sp<SkTypeface> SkTypeface_File::onMakeClone(const SkFontArguments& args) const {
    SkFontStyle style = this->fontStyle();
    std::unique_ptr<SkFontData> data = this->cloneFontData(args, &style);
    if (!data) {
        return nullptr;
    }
    SkString familyName;
    this->getFamilyName(&familyName);
    return sk_make_sp<SkTypeface_FreeTypeStream>(
        std::move(data), familyName, style, this->isFixedPitch());
}

std::unique_ptr<SkFontData> SkTypeface_File::onMakeFontData() const {
    int index = 0;
    std::unique_ptr<SkStreamAsset> stream(this->onOpenStream(&index));
    if (!stream) {
        return nullptr;
    }
    return std::make_unique<SkFontData>(std::move(stream), index, 0, nullptr, 0, nullptr, 0);
}

// ============================================================================
// SkFontStyleSet_Custom / SkFontMgr_Custom
// ============================================================================

SkFontStyleSet_Custom::SkFontStyleSet_Custom(SkString familyName)
    : fFamilyName(std::move(familyName)) {}

void SkFontStyleSet_Custom::appendTypeface(sk_sp<SkTypeface> typeface) {
    fStyles.emplace_back(std::move(typeface));
}

int SkFontStyleSet_Custom::count() { return fStyles.size(); }

void SkFontStyleSet_Custom::getStyle(int index, SkFontStyle* style, SkString* name) {
    SkASSERT(index < fStyles.size());
    if (style) {
        *style = fStyles[index]->fontStyle();
    }
    if (name) {
        name->reset();
    }
}

sk_sp<SkTypeface> SkFontStyleSet_Custom::createTypeface(int index) {
    SkASSERT(index < fStyles.size());
    return fStyles[index];
}

sk_sp<SkTypeface> SkFontStyleSet_Custom::matchStyle(const SkFontStyle& pattern) {
    if (fStyles.empty()) {
        return nullptr;
    }
    AutoSTArray<16, FontMgrLinuxStyle> candidates(fStyles.size());
    for (int i = 0; i < fStyles.size(); ++i) {
        candidates[i] = fm_custom_bridge_to_ffi_style(fStyles[i]->fontStyle());
    }
    const int best = skia_rs_fontmgr_linux_match_style_css3(
        fm_custom_bridge_to_ffi_style(pattern),
        candidates.data(),
        static_cast<size_t>(fStyles.size()));
    return best >= 0 ? fStyles[best] : nullptr;
}

SkString SkFontStyleSet_Custom::getFamilyName() { return fFamilyName; }

SkFontMgr_Custom::SkFontMgr_Custom(const SystemFontLoader& loader)
    : fDefaultFamily(nullptr)
    , fScanner(SkFontScanner_Make_FreeType()) {
    loader.loadSystemFonts(fScanner.get(), &fFamilies);

    if (!fFamilies.empty()) {
        TArray<SkString> ownedNames(fFamilies.size());
        TArray<FontMgrLinuxStrSlice> slices(fFamilies.size());
        TArray<size_t> counts(fFamilies.size());
        for (int i = 0; i < fFamilies.size(); ++i) {
            ownedNames.push_back(fFamilies[i]->getFamilyName());
            slices.push_back(FontMgrLinuxStrSlice{
                reinterpret_cast<const uint8_t*>(ownedNames.back().data()),
                ownedNames.back().size(),
            });
            counts.push_back(static_cast<size_t>(fFamilies[i]->count()));
        }
        const int defIdx = skia_rs_fontmgr_linux_pick_custom_default_family(
            slices.data(), counts.data(), static_cast<size_t>(fFamilies.size()));
        if (defIdx >= 0 && defIdx < fFamilies.size()) {
            fDefaultFamily = fFamilies[defIdx];
        } else {
            fDefaultFamily = fFamilies[0];
        }
    }
}

int SkFontMgr_Custom::onCountFamilies() const { return fFamilies.size(); }

void SkFontMgr_Custom::onGetFamilyName(int index, SkString* familyName) const {
    SkASSERT(index < fFamilies.size());
    familyName->set(fFamilies[index]->getFamilyName());
}

sk_sp<SkFontStyleSet> SkFontMgr_Custom::onCreateStyleSet(int index) const {
    SkASSERT(index < fFamilies.size());
    return fFamilies[index];
}

sk_sp<SkFontStyleSet> SkFontMgr_Custom::onMatchFamily(const char familyName[]) const {
    const int idx = fm_custom_bridge_find_family_index(fFamilies, familyName);
    return idx >= 0 ? fFamilies[idx] : nullptr;
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMatchFamilyStyle(const char familyName[],
                                                       const SkFontStyle& fontStyle) const {
    sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
    return sset->matchStyle(fontStyle);
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMatchFamilyStyleCharacter(const char[],
                                                                const SkFontStyle&,
                                                                const char*[],
                                                                int,
                                                                SkUnichar) const {
    return nullptr;
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMakeFromData(sk_sp<SkData> data, int ttcIndex) const {
    return this->makeFromStream(std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                                          int ttcIndex) const {
    return this->makeFromStream(std::move(stream),
                                SkFontArguments().setCollectionIndex(ttcIndex));
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                                         const SkFontArguments& args) const {
    return SkTypeface_FreeType::MakeFromStream(std::move(stream), args);
}

sk_sp<SkTypeface> SkFontMgr_Custom::onMakeFromFile(const char path[], int ttcIndex) const {
    std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(path);
    return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
}

sk_sp<SkTypeface> SkFontMgr_Custom::onLegacyMakeTypeface(const char familyName[],
                                                         SkFontStyle style) const {
    sk_sp<SkTypeface> tf;
    if (familyName) {
        tf = this->onMatchFamilyStyle(familyName, style);
    }
    if (!tf && fDefaultFamily) {
        tf = fDefaultFamily->matchStyle(style);
    }
    return tf;
}

// ============================================================================
// Factory Entry Points (`_directory`, `_embedded` / `_data`, `_empty`)
// ============================================================================

sk_sp<SkFontMgr> SkFontMgr_New_Custom_Directory(const char* dir) {
    return sk_make_sp<SkFontMgr_Custom>(FmCustomBridgeDirectoryLoader(dir));
}

sk_sp<SkFontMgr> SkFontMgr_New_Custom_Embedded(const SkEmbeddedResourceHeader* header) {
    return sk_make_sp<SkFontMgr_Custom>(FmCustomBridgeEmbeddedLoader(header));
}

sk_sp<SkFontMgr> SkFontMgr_New_Custom_Data(SkSpan<sk_sp<SkData>> datas) {
    SkASSERT(!datas.empty());
    return sk_make_sp<SkFontMgr_Custom>(FmCustomBridgeDataLoader(datas.data(), datas.size()));
}

sk_sp<SkFontMgr> SkFontMgr_New_Custom_Empty() {
    return sk_make_sp<SkFontMgr_Custom>(FmCustomBridgeEmptyLoader());
}
