/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.10 (`modules/skparagraph/utils/TestFontCollection.cpp`)
// delegating font path formatting to safe Rust (`skia-rs-paragraph-core`).

#include "modules/skparagraph/utils/TestFontCollection.h"

#include "include/core/SkStream.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "src/core/SkOSFile.h"
#include "src/core/SkUTF.h"
#include "tools/Resources.h"

#if defined(SK_TYPEFACE_FACTORY_FREETYPE)
#include "src/ports/SkTypeface_FreeType.h"
#elif defined(SK_TYPEFACE_FACTORY_CORETEXT)
#include "src/ports/SkTypeface_mac_ct.h"
#elif defined(SK_TYPEFACE_FACTORY_DIRECTWRITE)
#include "src/ports/SkTypeface_win_dw.h"
#endif

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <utility>

extern "C" {

struct SkiaRsParaBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

void skia_rs_para_core_join_font_path(const uint8_t* dir_ptr,
                                      size_t dir_len,
                                      const uint8_t* path_ptr,
                                      size_t path_len,
                                      SkiaRsParaBytes* out);
void skia_rs_para_core_free_bytes(SkiaRsParaBytes buf);

}  // extern "C"

namespace skia {
namespace textlayout {

TestFontCollection::TestFontCollection(const std::string& resourceDir,
                                       bool testOnly,
                                       bool loadFonts)
        : fResourceDir(resourceDir), fFontsFound(0) {
    if (fDirs == resourceDir) {
        return;
    }

    fFontProvider = sk_make_sp<TypefaceFontProvider>();

    if (loadFonts) {
        SkOSFile::Iter iter(fResourceDir.c_str());
        SkString path;
        while (iter.next(&path)) {
            addFontFromFile(path.c_str());
        }
    }

    fFontsFound = fFontProvider->countFamilies();
    if (testOnly) {
        this->setTestFontManager(fFontProvider);
    } else {
        this->setAssetFontManager(fFontProvider);
    }
    this->disableFontFallback();
    fDirs = resourceDir;
}

bool TestFontCollection::addFontFromFile(const std::string& path, const std::string& familyName) {
    SkiaRsParaBytes joined{};
    skia_rs_para_core_join_font_path(
            reinterpret_cast<const uint8_t*>(fResourceDir.data()),
            fResourceDir.size(),
            reinterpret_cast<const uint8_t*>(path.data()),
            path.size(),
            &joined);
    SkString file_path(reinterpret_cast<const char*>(joined.ptr), joined.len);
    skia_rs_para_core_free_bytes(joined);

    std::unique_ptr<SkStreamAsset> file = SkFILEStream::Make(file_path.c_str());
    if (!file) {
        return false;
    }
#if defined(SK_TYPEFACE_FACTORY_FREETYPE)
    sk_sp<SkTypeface> face =
            SkTypeface_FreeType::MakeFromStream(std::move(file), SkFontArguments());
#elif defined(SK_TYPEFACE_FACTORY_CORETEXT)
    sk_sp<SkTypeface> face = SkTypeface_Mac::MakeFromStream(std::move(file), SkFontArguments());
#elif defined(SK_TYPEFACE_FACTORY_DIRECTWRITE)
    sk_sp<SkTypeface> face = DWriteFontTypeface::MakeFromStream(std::move(file), SkFontArguments());
#else
    sk_sp<SkTypeface> face = nullptr;
#endif
    if (familyName.empty()) {
        fFontProvider->registerTypeface(std::move(face));
    } else {
        fFontProvider->registerTypeface(std::move(face), SkString(familyName.c_str()));
    }

    return true;
}

}  // namespace textlayout
}  // namespace skia
